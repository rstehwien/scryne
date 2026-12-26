//! Carrying commands out: capturing the target where a command is opened,
//! naming it in a breadcrumb, checking it again when the command runs, and
//! each command's handler and pickers. A target that changed or vanished is
//! explained and never replaced by another.

use scryne_protocol::methods::OpenMode;
use scryne_protocol::types::{Id, Location, Name, Size};
use serde_json::json;

use super::app::{App, Creation, Effect, Hit, Overlay, Pick, Point, nav_item};
use super::attention;
use super::commands::{Category, Cmd, Item, Kind, LAYOUT, Needs, Target, context, context_more};
use super::document::{DiffTarget, Presentation, Showing};
use super::glyphs::{Glyph, GlyphSet};
use super::host::{Action, Open};
use super::layout::{Request, Role};
use super::link::{Command, Create};
use super::menus::ContextMenu;
use super::model::{Link, field};
use super::navigator::{FilterPart, Key};
use super::palette::{Choice, Picker};
use super::panels::{ProjectRef, Resource};
use super::places::Place;
use super::terminal::Attach;

/// Roles a user can route a group's new tabs by.
const ROLES: [Role; 4] = [Role::Agent, Role::Document, Role::Terminal, Role::Scratch];
/// The command palette's title.
pub const PALETTE: &str = "Command palette";

/// Whether an item is a file, not a folder, project or session.
fn is_file(item: &Item) -> bool {
    matches!(item, Item::Change { .. } | Item::File { .. } | Item::Entry { folder: false, .. })
}

impl App {
    /// Open in default app (`Default`) or Show in file manager (`Show`) of
    /// the target's file or folder, asked of its workspace's daemon, which
    /// opens it on its own host.
    fn host_open(&self, target: &Target, mode: OpenMode) -> Vec<Effect> {
        let Some(place) = self.place(&target.item) else { return Vec::new() };
        let Some(index) = self.workspaces().iter().position(|space| space.name == place.workspace) else {
            return Vec::new();
        };
        let location = Location {
            workspace_id: self.workspaces()[index].workspace_id.clone(),
            root_id: place.root.clone(),
            segments: place.segments.iter().map(Name::utf8).collect(),
        };
        let open = Open { location, path: place.path, mode, allow_executable: false };
        vec![Effect::Link(index, Command::Open(Box::new(open)))]
    }

    /// The target of a command opened from the focused panel: the selected
    /// navigator row or attention item, or the focused view.
    pub fn capture(&self) -> Target {
        let point = self.point();
        let group = Some(point.group.clone());
        let item = match self.focused_resource() {
            Some(Resource::Projects) => self.nav().selected.as_ref().map_or(Item::None, nav_item),
            Some(Resource::Attention) => {
                let items = attention::items(self.workspaces());
                self.panel()
                    .current(&items)
                    .and_then(|item| {
                        let workspace = self.workspaces().get(item.workspace)?;
                        Some(Item::Session {
                            workspace: workspace.name.clone(),
                            project: workspace.project_of(&item.session),
                            session: item.session.clone(),
                        })
                    })
                    .unwrap_or(Item::None)
            }
            // A Find in files tab's selected result.
            Some(Resource::Results { workspace, project }) => {
                let row = self.searches().get(workspace, project).map_or(0, |results| results.selected);
                return Target { item: self.result_item(workspace, project, row), tab: point.tab, group };
            }
            Some(_) => {
                return point.tab.map_or_else(Target::none, |tab| self.tab_target(tab, point.group));
            }
            None => return Target { item: Item::None, tab: None, group },
        };
        // A row with a panel of its own targets that panel; other rows, the
        // panel they are listed in.
        let tab = match self.openable(&item) {
            Some((resource, ..)) => self.panels().find(&resource),
            None => point.tab,
        };
        Target { item, tab, group }
    }

    pub(in crate::tui) fn project_label(&self, workspace: &str, project: &Id) -> String {
        self.workspace(workspace).map_or_else(|| project.as_str().to_string(), |space| space.project_name(project))
    }

    /// The target named for display: workspace › project › resource.
    pub fn breadcrumb(&self, target: &Target) -> String {
        let parts = match &target.item {
            Item::None => match target.tab.and_then(|id| self.panels().tab(id)) {
                Some(tab) => vec![self.live().label(&tab.group), self.tab_label(tab)],
                None => {
                    return match &self.nav().active {
                        Some((workspace, project)) => {
                            format!("{workspace} › {} (active project)", self.project_label(workspace, project))
                        }
                        None => "nothing selected".into(),
                    };
                }
            },
            Item::Workspace(workspace) => vec![workspace.clone()],
            Item::Project(workspace, project) => vec![workspace.clone(), self.project_label(workspace, project)],
            Item::Files { workspace, project } => {
                vec![workspace.clone(), self.project_label(workspace, project), "Files filter".into()]
            }
            Item::Session { workspace, project, session } => {
                let label = self
                    .workspace(workspace)
                    .and_then(|space| space.row("session", session).map(|row| space.session_name(row)))
                    .unwrap_or_else(|| session.as_str().to_string());
                let project = project
                    .as_ref()
                    .map_or_else(|| "no project".to_string(), |project| self.project_label(workspace, project));
                vec![workspace.clone(), project, label]
            }
            Item::Change { workspace, project, path, .. } => {
                vec![workspace.clone(), self.project_label(workspace, project), path.clone()]
            }
            Item::Root { workspace, project, root } => {
                let path = self
                    .workspace(workspace)
                    .and_then(|space| {
                        space.row("root", root).and_then(|row| field(row, "displayPath")).map(str::to_string)
                    })
                    .unwrap_or_else(|| root.as_str().to_string());
                vec![workspace.clone(), self.project_label(workspace, project), path]
            }
            Item::Entry { workspace, project, segments, .. } => {
                vec![workspace.clone(), self.project_label(workspace, project), segments.join("/")]
            }
            // A scratch under its project, by its name.
            Item::File { workspace, path } if let Some((project, name)) = super::document::scratch_of(path) => {
                let project = Id::new(project)
                    .map_or_else(|_| project.to_string(), |project| self.project_label(workspace, &project));
                vec![workspace.clone(), project, name.to_string()]
            }
            // A daemon's settings file, by its file's name.
            Item::File { workspace, path } if super::document::is_settings(path) => {
                vec![workspace.clone(), super::editing::name_of(path).to_string()]
            }
            // An open file under its project, as a file row names it; under
            // no root, by its path.
            Item::File { workspace, path } => match self.place(&target.item) {
                Some(place) if !place.segments.is_empty() => {
                    let mut parts = vec![workspace.clone()];
                    parts.extend(place.project.map(|project| self.project_label(workspace, &project)));
                    parts.push(place.segments.join("/"));
                    parts
                }
                _ => vec![workspace.clone(), path.clone()],
            },
            Item::Profile { workspace, profile } => {
                let name = self
                    .workspace(workspace)
                    .and_then(|space| space.row("profile", profile))
                    .and_then(|row| field(row, "name"))
                    .unwrap_or(profile.as_str());
                vec![workspace.clone(), name.to_string()]
            }
        };
        parts.join(" › ")
    }

    /// The project a project-scoped command acts on: the item's, the tab's
    /// home, or with nothing selected the active project.
    pub fn resolve_project(&self, target: &Target) -> Option<(String, Id)> {
        if let Some((workspace, project)) = target.item.project() {
            return Some((workspace.to_string(), project.clone()));
        }
        if let Some(home) = target.tab.and_then(|id| self.panels().tab(id)).and_then(|tab| tab.home.as_ref())
            && let Ok(project) = Id::new(&home.project)
        {
            return Some((home.workspace.clone(), project));
        }
        if target.item == Item::None {
            return self.nav().active.clone();
        }
        None
    }

    fn session_exists(&self, workspace: &str, session: &Id) -> bool {
        self.workspace(workspace).and_then(|space| space.row("session", session)).is_some()
    }

    /// Whether a command can run on a target now, and if not, why. Whether
    /// it applies to the target at all is the registry's
    /// ([`super::commands::applies`]): context menus leave out what does
    /// not apply and show what cannot run now disabled.
    pub fn check(&self, cmd: Cmd, target: &Target) -> Result<(), String> {
        let gone = || format!("{} is gone; choose the target again", self.breadcrumb(target));
        match cmd.meta().needs {
            Needs::Later(reason) => return Err(reason.to_string()),
            Needs::Nothing => {}
            Needs::Workspace => {
                let workspace = target.item.workspace().ok_or("select a workspace first")?;
                if self.workspace(workspace).is_none_or(|space| space.hidden) {
                    return Err(gone());
                }
                self.check_workspace(cmd, workspace)?;
            }
            Needs::Project => {
                if let Some((workspace, project)) = self.resolve_project(target)
                    && self.workspace(&workspace).and_then(|space| space.row("project", &project)).is_none()
                {
                    return Err(gone());
                }
            }
            Needs::Session => match &target.item {
                Item::Session { workspace, session, .. } if self.session_exists(workspace, session) => {}
                Item::Session { .. } => return Err(gone()),
                _ => return Err("select an agent or shell first".into()),
            },
            Needs::Openable => match &target.item {
                Item::Session { workspace, session, .. } if !self.session_exists(workspace, session) => {
                    return Err(gone());
                }
                Item::Change { workspace, repository, .. }
                    if self.workspace(workspace).and_then(|space| space.row("repository", repository)).is_none() =>
                {
                    return Err(gone());
                }
                Item::Entry { folder: true, .. } => {
                    return Err("a folder opens in Projects: Enter or → shows what is in it".into());
                }
                Item::Session { .. } | Item::Change { .. } | Item::File { .. } | Item::Entry { .. } => {}
                _ => return Err("select an agent, a shell or a file first".into()),
            },
            Needs::Path => {
                if let Item::File { path, .. } = &target.item
                    && super::document::is_scratch(path)
                {
                    return Err("a scratch has no file yet, so no path".into());
                }
                if let Item::File { path, .. } = &target.item
                    && super::document::is_settings(path)
                {
                    return Err("a daemon's settings file is outside every root; it is reached only here".into());
                }
                if !matches!(
                    target.item,
                    Item::Change { .. } | Item::Root { .. } | Item::Entry { .. } | Item::File { .. }
                ) {
                    return Err("select a file or folder first".into());
                }
                let place = self.place(&target.item).ok_or_else(|| {
                    format!(
                        "where {} is on its host is not known yet; wait for it to synchronize",
                        self.breadcrumb(target)
                    )
                })?;
                if matches!(cmd, Cmd::OpenDefaultApp | Cmd::ShowInFileManager) {
                    let space = self.workspace(&place.workspace);
                    if !space.is_some_and(super::model::Workspace::live) {
                        return Err(format!("{} is not connected", place.workspace));
                    }
                    if let Some(why) = space.and_then(|space| space.no_desktop.as_ref()) {
                        return Err(format!("{} opens nothing on its host: {why}", place.workspace));
                    }
                }
                if cmd == Cmd::CopyRelativePath && self.relative_paths(&place).is_empty() {
                    return Err("a project root has no path relative to itself".into());
                }
            }
            // With no launch profile of its kind, New agent or New shell
            // still runs: it says how to add one.
            Needs::Place => {
                let place = self.place_of(target).ok_or_else(|| self.no_place(target))?;
                if !self.workspace(&place.workspace).is_some_and(super::model::Workspace::live) {
                    return Err(format!("{} is not connected", place.workspace));
                }
            }
            Needs::Folder => {
                let place = self.place_of(target).ok_or_else(|| self.no_place(target))?;
                if !self.workspace(&place.workspace).is_some_and(super::model::Workspace::live) {
                    return Err(format!("{} is not connected", place.workspace));
                }
            }
            Needs::Entry => {
                let place = self.place(&target.item).ok_or("select a file or folder first")?;
                if place.segments.is_empty() {
                    return Err("a project's root folder is changed in its project settings, not here".into());
                }
                if !self.workspace(&place.workspace).is_some_and(super::model::Workspace::live) {
                    return Err(format!("{} is not connected", place.workspace));
                }
            }
            Needs::Terminal => {
                let Item::Session { workspace, session, .. } = &target.item else {
                    return Err("select a terminal first".into());
                };
                if !self.session_exists(workspace, session) {
                    return Err(gone());
                }
                let key = (workspace.clone(), session.as_str().to_string());
                let term = self.terms().get(&key);
                let resource =
                    Resource::Session { workspace: workspace.clone(), session: session.as_str().to_string() };
                if cmd == Cmd::ScrollHistory {
                    // An exited program's last screen and history stay readable.
                    if term.is_none_or(|term| term.replica.is_none()) {
                        return Err("its terminal is not open in this client".into());
                    }
                    if self.pane(&resource).is_none() {
                        return Err("its view is not on screen".into());
                    }
                    return Ok(());
                }
                let attached = term.is_some_and(|term| term.attach == Attach::Ready);
                if !attached || !self.workspace(workspace).is_some_and(super::model::Workspace::live) {
                    return Err("its terminal is not open and attached in this client".into());
                }
                if cmd == Cmd::FitTerminal && self.pane_size(&resource).is_none() {
                    return Err("its view is not on screen, so there is nothing to fit it to".into());
                }
            }
            Needs::Text if let Item::Session { workspace, session, .. } = &target.item => {
                let term = self.terms().get(&(workspace.clone(), session.as_str().to_string()));
                let term =
                    term.filter(|term| term.replica.is_some()).ok_or("its terminal is not open in this client")?;
                if term.selected().is_none() {
                    return Err(super::app::NOTHING_SELECTED.into());
                }
            }
            Needs::Document | Needs::Text => {
                let Item::File { workspace, path } = &target.item else {
                    return Err("select an open document first".into());
                };
                let doc = self.documents().get(&(workspace.clone(), path.clone())).ok_or_else(gone)?;
                let binary = doc.binary(path);
                let markdown = super::document::format_of(path) == super::document::Format::Markdown;
                if cmd == Cmd::ShowPreview && markdown {
                    return Err("a Markdown file shows formatted in Edit".into());
                }
                if cmd == Cmd::ShowEdit && !markdown {
                    return Err("Edit is for Markdown files; Source edits this one".into());
                }
                if cmd == Cmd::ShowPreview && !super::document::format_of(path).previews() && !binary {
                    return Err("Preview renders images and data files; this file shows as Source".into());
                }
                // Spec 023, Binary files 2: the reason the switch names on hover.
                if cmd == Cmd::ShowSource && binary {
                    return Err("binary file".into());
                }
                if matches!(cmd, Cmd::ShowDiff | Cmd::ChooseDiffTarget) && doc.repository.is_none() {
                    return Err(if doc.location.is_some() {
                        "the file is not in a Git repository the daemon found".into()
                    } else {
                        format!("where it is in {workspace} is not known yet")
                    });
                }
                if cmd == Cmd::RefreshNow && !self.workspace(workspace).is_some_and(super::model::Workspace::live) {
                    return Err(format!("{workspace} is not connected; it refreshes when it is"));
                }
                self.check_editing(cmd, &(workspace.clone(), path.clone()))?;
            }
            Needs::ProjectFolder => self.check_project(cmd, target)?,
            Needs::Scratch => match &target.item {
                Item::File { path, .. } if super::document::is_scratch(path) => {
                    self.scratch_target(target).ok_or_else(gone)?;
                }
                _ => return Err("select a scratch first: its row in a project's Scratch group, or its tab".into()),
            },
            Needs::Profile => match &target.item {
                Item::Profile { workspace, profile }
                    if self
                        .workspace(workspace)
                        .filter(|space| !space.hidden)
                        .and_then(|space| space.row("profile", profile))
                        .is_some() => {}
                Item::Profile { .. } => return Err(gone()),
                _ => {
                    return Err("choose a profile first: right-click it in New agent here or New shell here".into());
                }
            },
            needs @ (Needs::Tab | Needs::ResourceTab) => {
                let id = target.tab.ok_or("select a panel first")?;
                let tab = self.panels().tab(id).ok_or("that panel was closed; choose again")?;
                let fixed = tab.view.is_fixed();
                if needs == Needs::ResourceTab && fixed {
                    return Err("Projects and Attention are not views of a resource".into());
                }
                if fixed && cmd == Cmd::CloseView {
                    return Err("Projects and Attention stay open; hide their area instead".into());
                }
            }
        }
        match cmd {
            Cmd::NewProject | Cmd::AddFolder | Cmd::RenameProject | Cmd::RemoveProject => {
                self.check_project(cmd, target)
            }
            Cmd::RenameSession | Cmd::MoveSession | Cmd::EndSession | Cmd::ResumeSession | Cmd::RemoveSession => {
                self.check_session(cmd, target)
            }
            Cmd::ResumeLost => self.check_resume_lost(),
            Cmd::OpenToSide if matches!(target.item, Item::Session { .. }) => {
                Err("Open to the side opens a file; Open opens an agent or shell".into())
            }
            Cmd::ShowChanges if is_file(&target.item) => self.file_changed(&target.item),
            Cmd::FindInFiles => self.search_project(target).map(|_| ()),
            Cmd::RevealInFiles if self.place(&target.item).is_some_and(|place| place.project.is_none()) => {
                Err(format!("{} is in no project's Files", self.breadcrumb(target)))
            }
            Cmd::CloseOthers if target.tab.is_some_and(|tab| self.others(tab).is_empty()) => {
                let group = target.tab.and_then(|tab| self.panels().tab(tab)).map(|tab| tab.group.clone());
                Err(format!("{} has no other tab to close", self.live().label(&group.unwrap_or_default())))
            }
            Cmd::DismissAttention if self.dismissal(&target.item).is_none() => {
                Err("nothing to dismiss: it needs no attention".into())
            }
            Cmd::ShowAreas if self.hidden_areas().is_empty() => Err("no area is hidden".into()),
            Cmd::Join => {
                let group = self.arranged_group(target);
                if self.live().is_navigator(&group) {
                    Err("the navigator stays; Close area hides it".into())
                } else if self.live().neighbour(&group).is_none() {
                    Err(format!("{} has no group beside it to join", self.live().label(&group)))
                } else {
                    Ok(())
                }
            }
            Cmd::Maximize if self.live().is_navigator(&self.arranged_group(target)) => {
                Err("the navigator is not maximized; it stays beside a maximized group".into())
            }
            Cmd::KeepOpen if !target.tab.and_then(|tab| self.panels().tab(tab)).is_some_and(|tab| tab.temporary) => {
                Err("it is not a Temporary tab".into())
            }
            Cmd::PreviousView if self.previous().is_none() => Err("no view was focused before".into()),
            Cmd::NextInput if self.next_input().is_none() => Err("nothing needs input".into()),
            _ => Ok(()),
        }
    }

    /// Whether a file's Show changes has a diff to show: a changed file, or
    /// a file Git reports changes for under its root.
    fn file_changed(&self, item: &Item) -> Result<(), String> {
        if matches!(item, Item::Change { .. }) {
            return Ok(());
        }
        let place = self.place(item).ok_or("where it is on its host is not known yet")?;
        let changed = self
            .workspace(&place.workspace)
            .and_then(|space| Some(space.changes_under(space.row("root", &place.root)?)))
            .is_some_and(|changes| changes.contains_key(&place.segments));
        if changed { Ok(()) } else { Err("no changes: Git reports none for it".into()) }
    }

    /// Show changes on a file: it opens, showing Diff.
    fn show_file_changes(&mut self, item: &Item) {
        let Some((resource, ..)) = self.openable(item) else { return };
        self.open_item(item);
        if let Some(tab) = self.panels().find(&resource) {
            self.present(tab, Presentation::Diff);
        }
    }

    /// Reveal in Files: selects a file or folder in its project's Files,
    /// the project active and the folders above it expanded and listed
    /// again, and focuses Projects.
    fn reveal_in_files(&mut self, item: &Item) {
        let Some(place) = self.place(item) else { return };
        let Some(project) = place.project.clone() else { return };
        self.activate_project(&place.workspace, &project);
        self.nav_mut().reveal_entry(&place.workspace, &project, &place.root, &place.segments, place.folder);
        // The folders above it are listed again, as expanding one does, so
        // a folder made on the host since shows.
        for depth in 0..place.segments.len() {
            self.relist(&place.workspace, &place.root, &place.segments[..depth]);
        }
        self.reveal(&Resource::Projects);
        self.mark_dirty();
    }

    /// The group an arrangement command acts on: the one it came from, or
    /// the focused group.
    fn arranged_group(&self, target: &Target) -> String {
        target.group.clone().filter(|group| self.live().is_group(group)).unwrap_or_else(|| self.focus().to_string())
    }

    fn activate(&mut self, workspace: &str, project: &Id) {
        self.activate_project(workspace, project);
        self.select_row(Key::Project(workspace.to_string(), project.clone()));
        self.mark_dirty();
    }

    /// Focuses the panel showing a resource, such as Projects.
    fn reveal(&mut self, resource: &Resource) {
        if let Some(tab) = self.panels().find(resource) {
            let group = self.panels().tab(tab).map(|tab| tab.group.clone()).unwrap_or_default();
            self.set_focus(Point { group, tab: Some(tab) });
        }
    }

    fn picker(&mut self, title: &str, scope: &str, choices: Vec<Choice<Pick>>, target: Target) {
        self.open_overlay(Overlay::Picker(Box::new(Picker::new(title, scope, choices)), target));
    }

    /// Carries out a command whose target has been checked.
    pub(super) fn run(&mut self, cmd: Cmd, target: Target) -> Vec<Effect> {
        let tab = target.tab.unwrap_or_default();
        match cmd {
            Cmd::Quit => return self.quit(),
            Cmd::FindFile => self.file_finder(target),
            Cmd::FindInFiles => self.open_find_in_files(&target),
            // Open on a Find in files result opens it at its hit.
            Cmd::Open if let Some((workspace, project, row)) = self.results_target(&target) => {
                return self.open_result(&workspace, &project, row);
            }
            Cmd::NewFileHere => self.new_file_prompt(&target),
            Cmd::NewFolder | Cmd::Rename | Cmd::MoveTo | Cmd::CopyTo | Cmd::Duplicate | Cmd::MoveToTrash => {
                self.entry_dialog(cmd, &target);
            }
            Cmd::FileOperations => self.show_progress(),
            Cmd::Open => {
                self.open_item(&target.item);
            }
            Cmd::ToggleFocusMode => {
                self.nav_mut().toggle_focus_mode();
                self.notify(if self.nav().focus_mode { "Focus mode on" } else { "Focus mode off" });
            }
            Cmd::ShowChanges if is_file(&target.item) => self.show_file_changes(&target.item),
            Cmd::OpenToSide => self.open_to_side(&target.item),
            Cmd::RevealInFiles => self.reveal_in_files(&target.item),
            Cmd::ActivateProject | Cmd::ShowChanges | Cmd::ShowAllFiles => match self.resolve_project(&target) {
                Some((workspace, project)) => {
                    self.activate(&workspace, &project);
                    if cmd != Cmd::ActivateProject {
                        // Files holds the changes: its filter bar shows Changed, or All.
                        let part = if cmd == Cmd::ShowChanges { FilterPart::Changed } else { FilterPart::All };
                        self.nav_mut().expand_files(&workspace, &project);
                        self.nav_mut().choose_filter(&workspace, &project, part);
                        self.nav_mut().select(Key::Filter(workspace, project));
                        self.reveal(&Resource::Projects);
                        self.mark_dirty();
                    }
                }
                None => self.project_picker(target),
            },
            Cmd::ShowHiddenFiles => match self.resolve_project(&target) {
                Some((workspace, project)) => {
                    let mut shown = true;
                    self.nav_mut().change_filter(&workspace, &project, |filter| {
                        filter.hidden = !filter.hidden;
                        shown = filter.hidden;
                    });
                    let label = self.project_label(&workspace, &project);
                    self.notify(if shown {
                        format!("Hidden files shown in {label}'s Files")
                    } else {
                        format!("Hidden files not shown in {label}'s Files")
                    });
                    self.mark_dirty();
                }
                None => self.project_picker(target),
            },
            Cmd::GoToWorkspace => {
                let choices = self
                    .workspaces()
                    .iter()
                    .filter(|workspace| !workspace.hidden)
                    .map(|workspace| {
                        let mut choice = Choice::new(workspace.name.clone(), Pick::Workspace(workspace.name.clone()));
                        choice.detail = if workspace.live() { "live" } else { "not live" }.into();
                        choice
                    })
                    .collect();
                self.picker("Go to workspace", "Workspaces", choices, target);
            }
            Cmd::Reconnect => {
                let index =
                    target.item.workspace().and_then(|name| self.workspaces().iter().position(|w| w.name == name));
                // Only an answer gets past `ssh` now: it asks in the terminal.
                if let Some(index) = index.filter(|index| matches!(self.workspaces()[*index].link, Link::Asks(_))) {
                    return vec![Effect::ReconnectAsking(index)];
                }
                return vec![Effect::Reconnect(index)];
            }
            Cmd::ReconnectAll => return vec![Effect::Reconnect(None)],
            Cmd::ResumeLost => return self.resume_lost(),
            Cmd::AddWorkspace => self.add_workspace_dialog(),
            Cmd::RenameWorkspace | Cmd::RemoveWorkspace | Cmd::ForgetWorkspace => {
                if let Some(workspace) = target.item.workspace() {
                    let workspace = workspace.to_string();
                    return self.workspace_command(cmd, &workspace);
                }
            }
            Cmd::ConnectThisMachine => return self.connect_this_machine(),
            Cmd::RenameSession | Cmd::MoveSession | Cmd::EndSession | Cmd::ResumeSession | Cmd::RemoveSession => {
                return self.session_command(cmd, target);
            }
            Cmd::NewProject | Cmd::AddFolder | Cmd::RenameProject | Cmd::RemoveProject | Cmd::RemoveFromProject => {
                return self.project_command(cmd, &target);
            }
            Cmd::SwitchLayout => {
                let choices = self
                    .layouts()
                    .names()
                    .into_iter()
                    .map(|name| {
                        let mut choice =
                            Choice::new(self.layouts().layouts[&name].label.clone(), Pick::Layout(name.clone()));
                        choice.detail = if name == self.live().name { format!("{name} · current") } else { name };
                        choice
                    })
                    .collect();
                self.picker("Switch layout", "Named layouts", choices, target);
            }
            Cmd::SplitRight | Cmd::SplitDown => {
                if let Some(group) = self.panels().tab(tab).map(|found| found.group.clone()) {
                    self.split_into(tab, &group, cmd == Cmd::SplitRight);
                }
            }
            Cmd::MovePanel => self.move_picker(tab, target),
            Cmd::CloseView => {
                if !self.guard_close(tab) {
                    self.close_tab(tab);
                }
            }
            Cmd::CloseOthers => self.close_others(tab),
            Cmd::NextTab => self.cycle_tab(true),
            Cmd::PreviousTab => self.cycle_tab(false),
            Cmd::FocusPicker => self.focus_picker(target),
            Cmd::PreviousView => {
                if let Some(point) = self.previous().cloned() {
                    if point.tab.is_some_and(|id| self.panels().tab(id).is_none()) {
                        self.focus_group(&point.group);
                    } else if self.live().is_group(&point.group) {
                        self.set_focus(point);
                    }
                }
            }
            Cmd::NextGroup => self.cycle_group(true),
            Cmd::PreviousGroup => self.cycle_group(false),
            Cmd::ResizeSplit => self.open_overlay(Overlay::Resize { before: Box::new(self.live().def.clone()) }),
            Cmd::OpenPanel => self.panel_picker(target),
            Cmd::UseGroup => {
                let group = target.group.clone().unwrap_or_else(|| self.focus().to_string());
                let label = self.live().label(&group);
                let choices = ROLES
                    .iter()
                    .map(|role| {
                        let mut choice = Choice::new(
                            format!("New {} open in {label}", role.plural()),
                            Pick::UseGroup { group: group.clone(), role: *role },
                        );
                        let now = self
                            .live()
                            .def
                            .destinations
                            .get(role.name())
                            .map_or_else(|| self.live().def.fallback_group.clone(), Clone::clone);
                        choice.detail = format!("now {}", self.live().label(&now));
                        choice
                    })
                    .collect();
                self.picker("Use this group for new…", &label, choices, target);
            }
            Cmd::AcrossProjects => {
                if let Some(found) = self.panels_mut().tab_mut(tab) {
                    found.across = !found.across;
                    let across = found.across;
                    self.notify(if across { "Shown across projects" } else { "Shown with its project only" });
                }
            }
            Cmd::HideArea => {
                let choices = self
                    .live()
                    .areas()
                    .into_iter()
                    .filter(|(id, _)| !self.hidden_areas().contains(id))
                    .map(|(id, label)| Choice::new(label, Pick::HideArea(id)))
                    .collect();
                self.picker("Close area", "Areas", choices, target);
            }
            Cmd::ShowAreas => {
                self.show_areas();
            }
            Cmd::Join | Cmd::Maximize => {
                let group = self.arranged_group(&target);
                if group != self.focus() {
                    self.focus_group(&group);
                }
                if cmd == Cmd::Join {
                    self.join();
                } else {
                    self.toggle_maximize();
                }
            }
            Cmd::ResetLayout => self.reset_layout(),
            Cmd::LayoutMenu => self.open_layout_menu(target),
            Cmd::ResetPlacement => {
                if let Some(found) = self.panels().tab(tab).cloned() {
                    self.panels_mut().placement.remove(&found.view.key());
                    let group = self.route_tab(&found, None);
                    self.panels_mut().move_tab(tab, &group, false);
                    self.set_focus(Point { group, tab: Some(tab) });
                }
            }
            Cmd::NextInput => {
                if let Some(item) = self.next_input() {
                    self.open_attention(&item);
                }
            }
            Cmd::GoToAttention => {
                self.reveal(&Resource::Attention);
                let items = attention::items(self.workspaces());
                self.panel_mut().select_first(&items);
            }
            Cmd::Palette => self.open_palette(target, None),
            Cmd::ContextActions => self.open_context(target, None),
            Cmd::ShortcutHelp => self.open_overlay(Overlay::Help { top: 0 }),
            Cmd::About => self.open_overlay(Overlay::About),
            Cmd::GlyphCheck => {
                let choice = GlyphSet::ALL.iter().position(|set| *set == self.glyphs().set()).unwrap_or(0);
                self.open_overlay(Overlay::GlyphCheck { choice, first: false, shows: true });
            }
            Cmd::CopyPath => {
                if let Some(place) = self.place(&target.item) {
                    return vec![Effect::Host(Action::Copy { text: place.path, what: "the path".into() })];
                }
            }
            Cmd::CopyRelativePath => {
                if let Some(place) = self.place(&target.item) {
                    let mut paths = self.relative_paths(&place);
                    if paths.len() == 1 {
                        let (_, text) = paths.remove(0);
                        return vec![Effect::Host(Action::Copy { text, what: "the relative path".into() })];
                    }
                    let choices = paths
                        .into_iter()
                        .map(|(root, text)| {
                            let mut choice =
                                Choice::new(text.clone(), Pick::Copy { text, what: "the relative path".into() });
                            choice.detail = format!("relative to {root}");
                            choice.path = true;
                            choice
                        })
                        .collect();
                    self.picker("Copy relative path", "Roots holding it", choices, target);
                }
            }
            Cmd::OpenDefaultApp => return self.host_open(&target, OpenMode::Default),
            Cmd::ShowInFileManager => return self.host_open(&target, OpenMode::Show),
            Cmd::NewAgentHere | Cmd::NewShellHere => return self.profile_picker(cmd == Cmd::NewAgentHere, target),
            Cmd::CopySettingsEntry => return self.copy_settings_entry(&target),
            Cmd::DetectProfiles => {
                if let Some(workspace) = target.item.workspace().map(str::to_string) {
                    return self.detect_profiles(&workspace);
                }
            }
            Cmd::TakeControl => {
                if let Item::Session { workspace, session, .. } = &target.item
                    && let Some(index) = self.workspaces().iter().position(|space| space.name == *workspace)
                {
                    return vec![Effect::Link(index, Command::TakeControl(session.clone()))];
                }
            }
            Cmd::ScrollHistory => {
                if let Item::Session { workspace, session, .. } = &target.item {
                    self.enter_history(workspace, session.as_str());
                }
            }
            Cmd::FitTerminal => {
                if let Item::Session { workspace, session, .. } = &target.item {
                    match self.fit(workspace, session.as_str()) {
                        Some(effect) => return vec![effect],
                        None => self.notify("It already fits its view, or a resize is under way"),
                    }
                }
            }
            Cmd::DismissAttention => {
                if let Some((index, method, params)) = self.dismissal(&target.item) {
                    return vec![Effect::Link(index, Command::Mutate { method: method.into(), params })];
                }
            }
            Cmd::ShowEdit | Cmd::ShowSource | Cmd::ShowPreview | Cmd::ShowDiff => {
                if let Item::File { workspace, path } = &target.item {
                    let resource = Resource::File { workspace: workspace.clone(), path: path.clone() };
                    if let Some(tab) = self.panels().find(&resource) {
                        let presentation = match cmd {
                            Cmd::ShowSource => Presentation::Source,
                            Cmd::ShowEdit | Cmd::ShowPreview => Presentation::Preview,
                            _ => Presentation::Diff,
                        };
                        self.present(tab, presentation);
                    }
                }
            }
            Cmd::ChooseDiffTarget => {
                if let Item::File { workspace, path } = &target.item {
                    let current = self.documents().get(&(workspace.clone(), path.clone())).map(|doc| doc.diff_target);
                    let choices = DiffTarget::ALL
                        .into_iter()
                        .map(|choice| {
                            let pick =
                                Pick::DiffTarget { workspace: workspace.clone(), path: path.clone(), target: choice };
                            let mut entry = Choice::new(choice.label(), pick);
                            if current == Some(choice) {
                                entry.detail = "current".into();
                            }
                            entry
                        })
                        .collect();
                    self.picker("Diff against", "Git comparison targets; read only", choices, target);
                }
            }
            Cmd::KeepOpen => {
                self.keep(tab);
                self.notify("Kept open");
            }
            Cmd::RefreshNow => {
                if let Item::File { workspace, path } = &target.item
                    && let Some(doc) = self.documents_mut().get_mut(&(workspace.clone(), path.clone()))
                {
                    doc.recheck = true;
                    self.notify("Refreshing");
                }
            }
            Cmd::ToggleGraphics => {
                let on = self.documents_mut().toggle_graphics();
                self.notify(if on { "Inline graphics on" } else { "Inline graphics off: their text shows" });
            }
            Cmd::ToggleWrap => {
                if let Item::File { workspace, path } = &target.item {
                    let (path, wraps) = (path.clone(), self.documents().settings().word_wrap);
                    if let Some(doc) = self.documents_mut().get_mut(&(workspace.clone(), path.clone())) {
                        let on = !doc.wraps(&path, wraps);
                        doc.wrap = Some(on);
                        doc.reveal = true;
                        self.notify(if on { "Word wrap on in Source" } else { "Word wrap off in Source" });
                    }
                }
            }
            Cmd::Theme => self.theme_picker(target),
            Cmd::ReviewChanges => {
                // Its project's Files shows Changed beside the review.
                if let Some((workspace, project)) = self.resolve_project(&target) {
                    self.nav_mut().choose_filter(&workspace, &project, FilterPart::Changed);
                    self.mark_dirty();
                }
                return self.run_editing(cmd, &target);
            }
            Cmd::Copy if let Item::Session { workspace, session, .. } = &target.item => {
                return self.copy_terminal(workspace, session.as_str());
            }
            Cmd::Save
            | Cmd::SaveAs
            | Cmd::Undo
            | Cmd::Redo
            | Cmd::Cut
            | Cmd::Copy
            | Cmd::CopyAsText
            | Cmd::Paste
            | Cmd::ToggleCheckbox
            | Cmd::AddComment
            | Cmd::Reply
            | Cmd::ExportDraft
            | Cmd::FindInDocument
            | Cmd::ReplaceInDocument => return self.run_editing(cmd, &target),
            Cmd::GoToLine => self.open_go_to_line(target, ":"),
            Cmd::SetLanguage => self.open_languages(target),
            Cmd::Scripted => {
                let choices = super::scripted::Scenario::ALL
                    .into_iter()
                    .map(|scenario| Choice::new(scenario.label(), Pick::Scripted(scenario)))
                    .collect();
                self.picker("Scripted scenarios", "Labeled walk-throughs; nothing is written", choices, target);
            }
            Cmd::NewScratch => self.new_scratch(&target),
            Cmd::DiscardScratch => {
                if let Some(key) = self.scratch_target(&target) {
                    self.ask_discard_scratch(&key);
                }
            }
            Cmd::WorkspaceSettings => {
                if let Some(workspace) = target.item.workspace().map(str::to_string) {
                    self.edit_settings(&workspace);
                }
            }
        }
        Vec::new()
    }

    /// The attention action for a session: dismissing a completion, or
    /// clearing a request or an error by hand.
    fn dismissal(&self, item: &Item) -> Option<(usize, &'static str, serde_json::Value)> {
        let Item::Session { workspace, session, .. } = item else { return None };
        let index = self.workspaces().iter().position(|space| space.name == *workspace)?;
        let row = self.workspaces()[index].attention(session)?;
        let method = match field(row, "status")? {
            "done" | "exited" => "attention.dismiss",
            "needsPermission" | "needsInput" | "needsAuth" | "error" => "attention.clear",
            _ => return None,
        };
        Some((index, method, json!({"sessionId": session, "expectedRevision": row.revision})))
    }

    /// Where New file, New agent or New shell acts for a target: a file's
    /// or document's folder, a folder, a project's first folder, the folder
    /// an agent or shell runs in, each in that item's project; with nothing
    /// selected (an empty panel area), the active project's first folder.
    pub fn place_of(&self, target: &Target) -> Option<Place> {
        match &target.item {
            Item::None => {
                let (workspace, project) = self.resolve_project(target)?;
                self.place(&Item::Project(workspace, project))
            }
            Item::Session { workspace, project, session } => self.session_place(workspace, project.as_ref(), session),
            // A scratch starts things in its project, having no folder.
            Item::File { workspace, path } if let Some((project, _)) = super::document::scratch_of(path) => {
                self.place(&Item::Project(workspace.clone(), Id::new(project).ok()?))
            }
            item => self.place(item),
        }
    }

    /// Why a target has no place for New file, New agent or New shell.
    fn no_place(&self, target: &Target) -> String {
        match &target.item {
            Item::None => "activate a project first: an empty area starts things in the active project".into(),
            Item::Session { .. } => {
                format!("where {} runs is not under a folder its workspace knows", self.breadcrumb(target))
            }
            Item::Workspace(_) => "select a project, a folder or a file first".into(),
            _ => {
                format!("where {} is on its host is not known yet; wait for it to synchronize", self.breadcrumb(target))
            }
        }
    }

    /// The workspace's profiles of a kind, to start one in the target's
    /// folder. A shell profile alone starts without asking; New agent here
    /// always lists its profiles, its last row saying how to add one. With
    /// no profile of the kind, a dialog says how to add one.
    fn profile_picker(&mut self, agent: bool, target: Target) -> Vec<Effect> {
        let Some(place) = self.place_of(&target) else { return Vec::new() };
        if self.profiles(&place.workspace, agent).is_empty() {
            self.how_to_add_profile(&place.workspace, agent);
            return Vec::new();
        }
        let mut choices = self.profile_choices(&place, agent);
        if !agent
            && choices.len() == 1
            && let Some(Choice { value: Pick::Create(creation), .. }) = choices.pop()
        {
            self.mark_dirty();
            return self.create(*creation);
        }
        let project =
            place.project.as_ref().map_or_else(|| "no project".into(), |id| self.project_label(&place.workspace, id));
        let title = if agent { super::sessions::NEW_AGENT } else { super::sessions::NEW_SHELL };
        let mut picker =
            Picker::new(title, format!("{} › {project} › {}", place.workspace, place.folder_path()), choices);
        picker.note = super::sessions::PROFILE_MENU.into();
        self.open_overlay(Overlay::Picker(Box::new(picker), target));
        Vec::new()
    }

    /// The size a new session's view would have where its role routes.
    fn size_for(&mut self, role: Role, workspace: &str) -> Size {
        let request = Request { role, workspace: Some(workspace), project: None, profile: None };
        let (group, _) = self.live().route(&request, None, None);
        self.arranged()
            .rect(&group)
            .map(super::chrome::screen)
            .and_then(|rect| Size::new(u32::from(rect.width), u32::from(rect.height)))
            .unwrap_or(Size { cols: 80, rows: 24 })
    }

    /// Asks the workspace to start a session; it opens once started.
    fn create(&mut self, creation: Creation) -> Vec<Effect> {
        let Some(index) = self.workspaces().iter().position(|space| space.name == creation.workspace) else {
            return Vec::new();
        };
        let request = self.new_request();
        let size = self.size_for(creation.role, &creation.workspace);
        let home = creation
            .project
            .as_ref()
            .map(|project| ProjectRef { workspace: creation.workspace.clone(), project: project.as_str().to_string() });
        self.expect_session(request, creation.workspace.clone(), creation.role, home);
        self.notify(format!("Starting {} in {}…", creation.label, creation.folder));
        let create = Create {
            request,
            profile: creation.profile,
            name: creation.label,
            project: creation.project,
            cwd: creation.cwd,
            size,
        };
        vec![Effect::Link(index, Command::Create(create))]
    }

    /// Carries out a picker's choice.
    pub(super) fn pick(&mut self, pick: Pick, target: Target) -> Vec<Effect> {
        let closed = |app: &mut Self, tab: u64| {
            let gone = app.panels().tab(tab).is_none();
            if gone {
                app.notify("that panel was closed; choose again");
            }
            gone
        };
        match pick {
            Pick::Command(cmd) => return self.invoke(cmd, target),
            Pick::Focus(point) => {
                if point.tab.is_none_or(|tab| !closed(self, tab)) {
                    self.set_focus(point);
                }
            }
            Pick::Layout(name) => self.switch_layout(&name),
            Pick::Theme(name) => return self.keep_theme(&name),
            Pick::Scripted(scenario) => {
                self.open_overlay(Overlay::Scripted(Box::new(super::scripted::Script::new(scenario))));
            }
            Pick::DiffTarget { workspace, path, target: choice } => {
                let resource = Resource::File { workspace: workspace.clone(), path: path.clone() };
                if let Some(doc) = self.documents_mut().get_mut(&(workspace, path)) {
                    doc.diff_target = choice;
                }
                if let Some(tab) = self.panels().find(&resource) {
                    self.present(tab, Presentation::Diff);
                }
            }
            Pick::MoveTo { tab, group } => {
                if !closed(self, tab) {
                    self.move_tab(tab, &group);
                }
            }
            Pick::SplitInto { tab, group, right } => {
                if !closed(self, tab) {
                    self.split_into(tab, &group, right);
                }
            }
            Pick::UseGroup { group, role } => {
                self.use_group_for(role, &group);
                self.notify(format!("New {} open in {}", role.plural(), self.live().label(&group)));
            }
            Pick::HideArea(id) => {
                self.hide_area(&id);
            }
            Pick::Reveal(tab) => {
                if let Some(found) = self.panels().tab(tab).cloned() {
                    if !self.filter().shows(&found)
                        && let Some(home) = &found.home
                        && let Ok(project) = Id::new(&home.project)
                    {
                        self.activate(&home.workspace, &project);
                    }
                    // Chosen again, a tab the caps scrolled out comes back into view.
                    self.strips_mut().reveal(&found.group);
                    self.set_focus(Point { group: found.group, tab: Some(tab) });
                }
            }
            Pick::Open(item) => {
                self.open_item(&item);
            }
            Pick::Context(item) => {
                let target = Target { item, tab: None, group: target.group };
                self.open_context(target, None);
            }
            Pick::Copy { text, what } => return vec![Effect::Host(Action::Copy { text, what })],
            Pick::Create(creation) => {
                self.mark_dirty();
                return self.create(*creation);
            }
            Pick::Project(workspace, project) => self.activate(&workspace, &project),
            Pick::MoveSession { workspace, session, project } => {
                return self.move_session(&workspace, &session, &project);
            }
            Pick::GoToLine { workspace, path, line, column } => self.go_to_line(&(workspace, path), line, column),
            Pick::Language { workspace, path, syntax } => self.choose_language((workspace, path), syntax),
            Pick::Workspace(workspace) => {
                self.nav_mut().select(Key::Workspace(workspace));
                self.reveal(&Resource::Projects);
            }
        }
        self.mark_dirty();
        Vec::new()
    }

    /// The command palette, over every command or one category.
    pub fn open_palette(&mut self, target: Target, category: Option<Category>) {
        let commands: Vec<Cmd> = match category {
            Some(category) => Cmd::in_category(category),
            None => Cmd::ALL.to_vec(),
        };
        let scope =
            category.map_or_else(|| "Commands".to_string(), |category| format!("Commands › {}", category.label()));
        self.open_commands(target, commands, scope, category.is_none());
    }

    /// The command palette over `commands`; over all of them, its `>`
    /// prompt, which deleted finds files.
    fn open_commands(&mut self, target: Target, commands: Vec<Cmd>, scope: String, all: bool) {
        let recent = self.recent().to_vec();
        let choices = commands
            .into_iter()
            .map(|cmd| {
                let meta = cmd.meta();
                // The row is the label and its keys; the category is
                // matched, never drawn, and the description is the status
                // line's.
                let mut choice = Choice::new(meta.label, Pick::Command(cmd));
                choice.hint = cmd.keys();
                choice.aliases = format!("{} {}", meta.aliases, meta.category.label());
                choice.about = meta.about.into();
                choice.disabled = self.check(cmd, &target).err();
                // Recent commands rank a little higher; a stronger match still wins.
                choice.bonus = recent
                    .iter()
                    .position(|recent| *recent == cmd)
                    .map_or(0, |index| u16::try_from(8usize.saturating_sub(index)).unwrap_or(0));
                choice
            })
            .collect();
        let mut picker = Picker::new(PALETTE, scope, choices);
        if all {
            // As in Fresh: `>` for commands; deleting it finds files.
            picker.prefix = Some('>');
            picker.set_query(">");
            picker.note = "Backspace past > finds files".into();
        }
        self.open_overlay(Overlay::Picker(Box::new(picker), target));
    }

    /// The palette's query changed: deleting its `>` turns it into Find
    /// file, and `>` typed into Find file turns it back, the target kept.
    pub(super) fn switch_palette(&mut self) {
        let Some(Overlay::Picker(picker, target)) = self.overlay() else { return };
        let (query, target) = (picker.query.clone(), target.clone());
        let palette = picker.title == PALETTE && picker.prefix == Some('>');
        let finder = picker.title == super::browse::FIND_FILE && self.finder().is_some();
        let go_to = picker.title == super::goto::GO_TO_LINE;
        // `:` after `>`, or first in Find file, goes to a line; Backspace
        // past it lists commands again.
        if palette && let Some(line) = query.strip_prefix('>').filter(|rest| rest.starts_with(':')) {
            self.open_go_to_line(target, line);
            return;
        }
        if finder && query.starts_with(':') {
            self.close_finder();
            self.open_go_to_line(target, &query);
            return;
        }
        if go_to {
            if query.starts_with(':') {
                self.refresh_go_to_line();
            } else {
                self.open_palette(target, None);
                if let Some(Overlay::Picker(picker, _)) = self.overlay_mut() {
                    picker.set_query(&format!(">{query}"));
                }
            }
            return;
        }
        if palette && !query.starts_with('>') {
            if self.nav().active.is_none() {
                self.notify("Activate a project first: Find file searches the active project");
                if let Some(Overlay::Picker(picker, _)) = self.overlay_mut() {
                    picker.set_query(&format!(">{query}"));
                }
                return;
            }
            self.file_finder(target);
            if let Some(Overlay::Picker(picker, _)) = self.overlay_mut() {
                picker.set_query(&query);
            }
        } else if finder && query.starts_with('>') {
            self.close_finder();
            self.open_palette(target, None);
            if let Some(Overlay::Picker(picker, _)) = self.overlay_mut() {
                picker.set_query(&query);
            }
        }
    }

    /// What a context menu opened on a target, not on a tab's strip, is
    /// for: its item's kind, an open file's text by how its view shows it.
    pub fn context_kind(&self, target: &Target) -> Kind {
        // A scratch's row in the navigator, open or not.
        let navigator = target
            .group
            .as_ref()
            .and_then(|group| self.selected_tab(group))
            .is_some_and(|tab| tab.view == Resource::Projects);
        match &target.item {
            Item::File { path, .. } if navigator && super::document::is_scratch(path) => Kind::Scratch,
            Item::File { workspace, path } => match self.showing(&(workspace.clone(), path.clone())) {
                Showing::Source => Kind::Source,
                Showing::Edit => Kind::Edit,
                Showing::Preview => Kind::Preview,
                Showing::Diff => Kind::Diff,
            },
            item => Kind::of(item),
        }
    }

    /// Context actions for a target, at a cell or by the focused group.
    pub fn open_context(&mut self, target: Target, at: Option<(u16, u16)>) {
        let kind = self.context_kind(&target);
        self.open_context_as(target, kind, at);
    }

    /// Context actions for a target of `kind`: its entries in groups, then
    /// More….
    pub fn open_context_as(&mut self, target: Target, kind: Kind, at: Option<(u16, u16)>) {
        let mut groups = context(kind, &target.item);
        // In a comment a reply is what is wanted, in the one place there is.
        if kind == Kind::Edit && self.in_quote(&target.item) {
            for cmd in groups.iter_mut().flatten().filter(|cmd| **cmd == Cmd::AddComment) {
                *cmd = Cmd::Reply;
            }
        }
        let at = at.unwrap_or_else(|| {
            let rect = self.arranged().rect(self.focus()).unwrap_or(self.panels_area());
            (rect.x + 2, rect.y + 2)
        });
        let mut menu = ContextMenu::new(target, None, Some(kind), groups, at);
        menu.selected = menu.first_available(&|cmd| self.check(cmd, &menu.target));
        self.open_overlay(Overlay::Context(menu));
    }

    /// More…: the palette over every command on the menu's target.
    pub(super) fn open_more(&mut self, target: Target, kind: Kind) {
        let commands = context_more(kind, &target.item);
        self.open_commands(target, commands, format!("Commands › {}", kind.label()), false);
    }

    /// The Layout button's menu, raised over the button, or by the focused
    /// group when the status line has no room for it.
    pub fn open_layout_menu(&mut self, target: Target) {
        let at = self.hit_rect(&Hit::Layout).map_or_else(
            || {
                let rect = self.arranged().rect(self.focus()).unwrap_or(self.panels_area());
                (rect.x + 2, rect.y + 2)
            },
            |rect| (rect.x, rect.y),
        );
        let mut menu = ContextMenu::new(target, Some("Layout".into()), None, vec![LAYOUT.to_vec()], at);
        menu.selected = menu.first_available(&|cmd| self.check(cmd, &menu.target));
        self.open_overlay(Overlay::Context(menu));
    }

    fn project_picker(&mut self, target: Target) {
        let mut choices = Vec::new();
        for workspace in self.workspaces() {
            for project in workspace.projects() {
                let mut choice = Choice::new(
                    workspace.project_name(&project.id),
                    Pick::Project(workspace.name.clone(), project.id.clone()),
                );
                choice.detail.clone_from(&workspace.name);
                choices.push(choice);
            }
        }
        self.picker("Choose a project", "Projects in every workspace", choices, target);
    }

    fn move_picker(&mut self, tab: u64, target: Target) {
        let from = self.panels().tab(tab).map(|found| found.group.clone()).unwrap_or_default();
        let groups = self.live().groups();
        let mut choices: Vec<Choice<Pick>> = groups
            .iter()
            .filter(|group| **group != from)
            .map(|group| {
                Choice::new(format!("Move to {}", self.live().label(group)), Pick::MoveTo { tab, group: group.clone() })
            })
            .collect();
        for group in &groups {
            for (right, side) in [(true, "right"), (false, "down")] {
                let mut choice = Choice::new(
                    format!("Split {} {side}", self.live().label(group)),
                    Pick::SplitInto { tab, group: group.clone(), right },
                );
                choice.detail = "a new group".into();
                choices.push(choice);
            }
        }
        self.picker("Move panel to group", "Groups", choices, target);
    }

    fn focus_picker(&mut self, target: Target) {
        let filter = self.filter();
        let mut choices = Vec::new();
        for group in self.live().groups() {
            let label = self.live().label(&group);
            let hidden = if self.arranged().rect(&group).is_some() {
                ""
            } else if self.hidden_areas().iter().any(|area| self.live().contains(area, &group)) {
                "hidden area"
            } else {
                "hidden for space"
            };
            let tabs: Vec<_> = self.panels().shown(&group, &filter).cloned().collect();
            if tabs.is_empty() {
                let mut choice = Choice::new(label.clone(), Pick::Focus(Point { group: group.clone(), tab: None }));
                choice.detail =
                    ["empty", hidden].iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                choices.push(choice);
            }
            for tab in tabs {
                let name = format!("{label} › {}", self.tab_label(&tab));
                let mut choice = Choice::new(name, Pick::Focus(Point { group: group.clone(), tab: Some(tab.id) }));
                choice.detail = hidden.into();
                choices.push(choice);
            }
        }
        self.picker("Focus view", "Groups and views", choices, target);
    }

    fn panel_picker(&mut self, target: Target) {
        let filter = self.filter();
        let choices = self
            .panels()
            .tabs
            .iter()
            .map(|tab| {
                let mut choice = Choice::new(self.tab_label(tab), Pick::Reveal(tab.id));
                let mut detail = vec![self.live().label(&tab.group)];
                if let Some(home) = &tab.home
                    && let Ok(project) = Id::new(&home.project)
                {
                    detail.push(format!("{} › {}", home.workspace, self.project_label(&home.workspace, &project)));
                }
                if !filter.shows(tab) {
                    detail.push("hidden by Focus mode".into());
                }
                choice.detail = detail.join(" · ");
                choice
            })
            .collect();
        self.picker("Go to tab", "Open tabs", choices, target);
    }

    /// The active project's changed files and folders: label, detail, item.
    fn files_of_active(&self) -> Vec<(String, String, Item)> {
        let Some((name, project)) = self.nav().active.clone() else { return Vec::new() };
        let Some(workspace) = self.workspace(&name) else { return Vec::new() };
        let mut files = Vec::new();
        for repository in workspace.repositories_of(&project) {
            for file in workspace.changes(&repository).map(|changes| changes.files).unwrap_or_default() {
                let item = Item::Change {
                    workspace: name.clone(),
                    project: project.clone(),
                    repository: repository.clone(),
                    path: file.path.clone(),
                };
                files.push((file.path, format!("{} · changed", file.status), item));
            }
        }
        for root in workspace.roots_of(&project) {
            let path = field(root, "displayPath").unwrap_or_default().to_string();
            files.push((
                path,
                "folder".into(),
                Item::Root { workspace: name.clone(), project: project.clone(), root: root.id.clone() },
            ));
        }
        files
    }

    /// The files the active project opened lately and are not among its
    /// changes, newest first, each with how recent it is (0 the newest):
    /// label, detail, item.
    fn recent_of_active(&self, changed: &[String]) -> Vec<(String, String, Item, usize)> {
        let Some((name, project)) = self.nav().active.clone() else { return Vec::new() };
        let Some(workspace) = self.workspace(&name) else { return Vec::new() };
        let roots = workspace.roots_of(&project);
        let several = roots.len() > 1;
        let mut files = Vec::new();
        for (index, path) in self.documents().recent_files(&name, project.as_str()).iter().enumerate() {
            if changed.contains(path) {
                continue;
            }
            let Some((root, segments)) = roots.iter().find_map(|root| Some((*root, super::places::under(root, path)?)))
            else {
                continue;
            };
            if segments.is_empty() {
                continue;
            }
            let detail = if several {
                let base = field(root, "displayPath").unwrap_or_default();
                format!("file in {} · recent", base.rsplit(['/', '\\']).next().unwrap_or(base))
            } else {
                "file · recent".into()
            };
            let item = Item::Entry {
                workspace: name.clone(),
                project: project.clone(),
                root: root.id.clone(),
                segments: segments.clone(),
                folder: false,
            };
            files.push((segments.join("/"), detail, item, index));
        }
        files
    }

    /// The file finder: the active project's recently opened files, its
    /// changed files, roots and scratches, and as you type every file under its roots
    /// whose name matches, from the daemon's name index. With nothing
    /// typed, the files it opened most recently come first. It never
    /// searches other projects or workspaces.
    fn file_finder(&mut self, target: Target) {
        let Some((workspace, project)) = self.nav().active.clone() else {
            self.notify("Activate a project first: the file finder searches the active project");
            return;
        };
        let recent = self.documents().recent_files(&workspace, project.as_str()).to_vec();
        // How recent a file is ranks it: the newest highest.
        let bonus = |index: usize| u16::try_from(super::docview::RECENT_FILES.saturating_sub(index)).unwrap_or(0);
        let fixed = self.files_of_active();
        let changed: Vec<String> = fixed
            .iter()
            .filter_map(|(_, _, item)| match item {
                Item::Change { workspace, repository, path, .. } => Some(self.change_path(workspace, repository, path)),
                _ => None,
            })
            .collect();
        let lately = self.recent_of_active(&changed);
        let files = lately.into_iter().map(|(label, detail, item, index)| (label, detail, item, Some(index))).chain(
            fixed.into_iter().map(|(label, detail, item)| {
                // A changed file opened lately ranks as recent.
                let index = match &item {
                    Item::Change { workspace, repository, path, .. } => {
                        let full = self.change_path(workspace, repository, path);
                        recent.iter().position(|known| *known == full)
                    }
                    _ => None,
                };
                (label, detail, item, index)
            }),
        );
        // The project's scratches, by name: they have no file to search for.
        let scratches = self.scratches_of(&workspace, &project).into_iter().map(|listed| {
            let path = super::document::scratch_path(project.as_str(), &listed.name);
            let item = Item::File { workspace: workspace.clone(), path };
            (listed.name, "scratch".to_string(), item, None)
        });
        let choices: Vec<Choice<Pick>> = files
            .chain(scratches)
            .map(|(label, detail, item, index)| {
                let (icon, pick) = if matches!(item, Item::Root { .. }) {
                    (self.glyphs().get(Glyph::Folder), Pick::Context(item))
                } else {
                    (super::icons::file(self.glyphs(), &label), Pick::Open(item))
                };
                let mut choice = Choice::new(label, pick);
                choice.icon = icon.to_string();
                choice.detail = detail;
                choice.path = true;
                choice.bonus = index.map_or(0, bonus);
                choice
            })
            .collect();
        let scope =
            format!("Files of {} in {workspace} · type to search names", self.project_label(&workspace, &project));
        self.start_finder(super::browse::Finder::new(workspace, project, choices.len(), scope.clone()));
        let mut picker = Picker::new(super::browse::FIND_FILE, scope, choices);
        picker.note = "> lists commands".into();
        self.open_overlay(Overlay::Picker(Box::new(picker), target));
    }
}
