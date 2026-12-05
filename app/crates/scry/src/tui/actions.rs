//! Carrying commands out: capturing the target where a command is opened,
//! naming it in a breadcrumb, checking it again when the command runs, and
//! each command's handler and pickers. A target that changed or vanished is
//! explained and never replaced by another.

use scryne_protocol::types::Id;

use super::app::{App, Effect, Overlay, Pick, Point, nav_item};
use super::attention;
use super::commands::{Category, Cmd, Item, Needs, Target, context};
use super::glyphs::GlyphSet;
use super::layout::Role;
use super::menus::ContextMenu;
use super::model::field;
use super::navigator::{Key, Section};
use super::palette::{Choice, Picker};
use super::panels::Resource;

/// Roles a user can route or treat a tab as.
const ROLES: [Role; 4] = [Role::Agent, Role::Document, Role::Terminal, Role::Scratch];

impl App {
    /// The target of a command opened from the focused panel: the selected
    /// navigator row or attention item, or the focused view.
    pub fn capture(&self) -> Target {
        let point = self.point();
        let group = Some(point.group.clone());
        let item = match self.focused_resource() {
            Some(Resource::Projects) => self.nav.selected.as_ref().map_or(Item::None, nav_item),
            Some(Resource::Attention) => {
                let items = attention::items(&self.workspaces);
                self.panel
                    .current(&items)
                    .and_then(|item| {
                        let workspace = self.workspaces.get(item.workspace)?;
                        Some(Item::Session {
                            workspace: workspace.name.clone(),
                            project: workspace.project_of(&item.session),
                            session: item.session.clone(),
                        })
                    })
                    .unwrap_or(Item::None)
            }
            Some(_) => {
                return point.tab.map_or_else(Target::none, |tab| self.tab_target(tab, Some(point.view), point.group));
            }
            None => return Target { item: Item::None, tab: None, group },
        };
        // A row with a panel of its own targets that panel; other rows, the
        // panel they are listed in.
        let tab = match self.openable(&item) {
            Some((resource, ..)) => self.panels.find(&resource).map(|(tab, _)| tab),
            None => point.tab,
        };
        Target { item, tab, group }
    }

    fn project_label(&self, workspace: &str, project: &Id) -> String {
        self.workspace(workspace).map_or_else(|| project.as_str().to_string(), |space| space.project_name(project))
    }

    /// The target named for display: workspace › project › resource.
    pub fn breadcrumb(&self, target: &Target) -> String {
        let parts = match &target.item {
            Item::None => match target.tab.and_then(|id| self.panels.tab(id)) {
                Some(tab) => vec![self.live.label(&tab.group), self.tab_label(tab)],
                None => {
                    return match &self.nav.active {
                        Some((workspace, project)) => {
                            format!("{workspace} › {} (active project)", self.project_label(workspace, project))
                        }
                        None => "nothing selected".into(),
                    };
                }
            },
            Item::Workspace(workspace) => vec![workspace.clone()],
            Item::Project(workspace, project) => vec![workspace.clone(), self.project_label(workspace, project)],
            Item::Session { workspace, project, session } => {
                let label = self
                    .workspace(workspace)
                    .and_then(|space| space.row("session", session).map(|row| space.session_label(row)))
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
            Item::File { workspace, path } => vec![workspace.clone(), path.clone()],
        };
        parts.join(" › ")
    }

    /// The project a project-scoped command acts on: the item's, the tab's
    /// home, or with nothing selected the active project.
    pub fn resolve_project(&self, target: &Target) -> Option<(String, Id)> {
        if let Some((workspace, project)) = target.item.project() {
            return Some((workspace.to_string(), project.clone()));
        }
        if let Some(home) = target.tab.and_then(|id| self.panels.tab(id)).and_then(|tab| tab.home.as_ref())
            && let Ok(project) = Id::new(&home.project)
        {
            return Some((home.workspace.clone(), project));
        }
        if target.item == Item::None {
            return self.nav.active.clone();
        }
        None
    }

    fn session_exists(&self, workspace: &str, session: &Id) -> bool {
        self.workspace(workspace).and_then(|space| space.row("session", session)).is_some()
    }

    /// Whether a command can run on a target now, and if not, why.
    pub fn check(&self, cmd: Cmd, target: &Target) -> Result<(), String> {
        let gone = || format!("{} is gone; choose the target again", self.breadcrumb(target));
        match cmd.meta().needs {
            Needs::Later(reason) => return Err(reason.to_string()),
            Needs::Nothing => {}
            Needs::Workspace => {
                let workspace = target.item.workspace().ok_or("select a workspace first")?;
                if self.workspace(workspace).is_none() {
                    return Err(gone());
                }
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
                _ => return Err("select a session first".into()),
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
                Item::Session { .. } | Item::Change { .. } | Item::File { .. } => {}
                _ => return Err("select a session or a changed file first".into()),
            },
            Needs::Path => {
                if !matches!(target.item, Item::Change { .. } | Item::Root { .. } | Item::File { .. }) {
                    return Err("select a file or folder first".into());
                }
            }
            needs @ (Needs::Tab | Needs::Composite) => {
                let id = target.tab.ok_or("select a panel first")?;
                let tab = self.panels.tab(id).ok_or("that panel was closed; choose again")?;
                let fixed = tab.views.iter().any(Resource::is_fixed);
                if needs == Needs::Composite && fixed {
                    return Err("Projects and Attention are not views of a resource".into());
                }
                if fixed && matches!(cmd, Cmd::CloseView | Cmd::CloseTab) {
                    return Err("Projects and Attention stay open; hide their area instead".into());
                }
            }
        }
        match cmd {
            Cmd::ShowAreas if self.live.hidden.is_empty() => Err("no area is hidden".into()),
            Cmd::PreviousView if self.previous.is_none() => Err("no view was focused before".into()),
            Cmd::NextInput if self.next_input().is_none() => Err("nothing needs input".into()),
            _ => Ok(()),
        }
    }

    fn activate(&mut self, workspace: &str, project: &Id) {
        self.nav.activate(workspace, project);
        self.nav.select(Key::Project(workspace.to_string(), project.clone()));
        self.dirty = true;
    }

    /// Focuses the panel showing a resource, such as Projects.
    fn reveal(&mut self, resource: &Resource) {
        if let Some((tab, view)) = self.panels.find(resource) {
            let group = self.panels.tab(tab).map(|tab| tab.group.clone()).unwrap_or_default();
            self.set_focus(Point { group, tab: Some(tab), view });
        }
    }

    fn picker(&mut self, title: &str, scope: &str, choices: Vec<Choice<Pick>>, target: Target) {
        self.overlay = Some(Overlay::Picker(Box::new(Picker::new(title, scope, choices)), target));
    }

    /// Carries out a command whose target has been checked.
    pub(super) fn run(&mut self, cmd: Cmd, target: Target) -> Vec<Effect> {
        let tab = target.tab.unwrap_or_default();
        match cmd {
            Cmd::Quit => return vec![Effect::Quit],
            Cmd::FindFile => self.file_finder(target),
            Cmd::Open => {
                self.open_item(&target.item);
            }
            Cmd::ToggleFocusMode => {
                self.nav.toggle_focus_mode();
                self.notice = Some(if self.nav.focus_mode { "Focus mode on" } else { "Focus mode off" }.into());
            }
            Cmd::ActivateProject | Cmd::ShowChanges => match self.resolve_project(&target) {
                Some((workspace, project)) => {
                    self.activate(&workspace, &project);
                    if cmd == Cmd::ShowChanges {
                        self.nav.collapsed_sections.remove(&(workspace.clone(), project.clone(), Section::Changes));
                        self.nav.select(Key::Section(workspace, project, Section::Changes));
                        self.reveal(&Resource::Projects);
                    }
                }
                None => self.project_picker(target),
            },
            Cmd::GoToWorkspace => {
                let choices = self
                    .workspaces
                    .iter()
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
                    target.item.workspace().and_then(|name| self.workspaces.iter().position(|w| w.name == name));
                return vec![Effect::Reconnect(index)];
            }
            Cmd::ReconnectAll => return vec![Effect::Reconnect(None)],
            Cmd::SwitchLayout => {
                let choices = self
                    .layouts
                    .names()
                    .into_iter()
                    .map(|name| {
                        let mut choice =
                            Choice::new(self.layouts.layouts[&name].label.clone(), Pick::Layout(name.clone()));
                        choice.detail = if name == self.live.name { format!("{name} · current") } else { name };
                        choice
                    })
                    .collect();
                self.picker("Switch layout", "Named layouts", choices, target);
            }
            Cmd::SplitRight | Cmd::SplitDown => {
                if let Some(group) = self.panels.tab(tab).map(|found| found.group.clone()) {
                    self.split_into(tab, &group, cmd == Cmd::SplitRight);
                }
            }
            Cmd::MovePanel => self.move_picker(tab, target),
            Cmd::SplitTab => {
                let choices = vec![
                    Choice::new("Beside: views side by side", Pick::SplitDirection { tab, stacked: false }),
                    Choice::new("Below: views stacked", Pick::SplitDirection { tab, stacked: true }),
                ];
                self.picker("Split tab", "Inside this tab", choices, target);
            }
            Cmd::CloseView => self.close_view(tab, false),
            Cmd::CloseTab => self.close_view(tab, true),
            Cmd::NextTab => self.cycle_tab(true),
            Cmd::PreviousTab => self.cycle_tab(false),
            Cmd::FocusPicker => self.focus_picker(target),
            Cmd::PreviousView => {
                if let Some(point) = self.previous.clone() {
                    if point.tab.is_some_and(|id| self.panels.tab(id).is_none()) {
                        self.focus_group(&point.group);
                    } else if self.live.is_group(&point.group) {
                        self.set_focus(point);
                    }
                }
            }
            Cmd::NextGroup => self.cycle_group(true),
            Cmd::PreviousGroup => self.cycle_group(false),
            Cmd::ResizeSplit => self.overlay = Some(Overlay::Resize { before: Box::new(self.live.def.clone()) }),
            Cmd::OpenPanel => self.panel_picker(target),
            Cmd::UseGroup => {
                let group = target.group.clone().unwrap_or_else(|| self.focus.clone());
                let label = self.live.label(&group);
                let choices = ROLES
                    .iter()
                    .map(|role| {
                        let mut choice = Choice::new(
                            format!("New {} open in {label}", role.plural()),
                            Pick::UseGroup { group: group.clone(), role: *role },
                        );
                        let now = self
                            .live
                            .def
                            .destinations
                            .get(role.name())
                            .map_or_else(|| self.live.def.fallback_group.clone(), Clone::clone);
                        choice.detail = format!("now {}", self.live.label(&now));
                        choice
                    })
                    .collect();
                self.picker("Use this group for new…", &label, choices, target);
            }
            Cmd::TreatAs => {
                let current = self.panels.tab(tab).map(|found| found.role);
                let choices = ROLES
                    .iter()
                    .map(|role| {
                        let mut choice =
                            Choice::new(format!("Treat as {}", role.name()), Pick::TreatAs { tab, role: *role });
                        if current == Some(*role) {
                            choice.detail = "current".into();
                        }
                        choice
                    })
                    .collect();
                self.picker("Treat tab as", "Routing role", choices, target);
            }
            Cmd::AcrossProjects => {
                if let Some(found) = self.panels.tab_mut(tab) {
                    found.across = !found.across;
                    let across = found.across;
                    self.notice =
                        Some(if across { "Shown across projects" } else { "Shown with its project only" }.into());
                }
            }
            Cmd::HideArea => {
                let choices = self
                    .live
                    .areas()
                    .into_iter()
                    .filter(|(id, _)| !self.live.hidden.contains(id))
                    .map(|(id, label)| Choice::new(label, Pick::HideArea(id)))
                    .collect();
                self.picker("Hide area", "Areas", choices, target);
            }
            Cmd::ShowAreas => {
                self.live.hidden.clear();
                self.rearrange();
            }
            Cmd::ResetPlacement => {
                if let Some(found) = self.panels.tab(tab).cloned() {
                    for view in &found.views {
                        self.panels.placement.remove(&view.key());
                    }
                    let group = self.route_tab(&found, None);
                    self.panels.move_tab(tab, &group, false);
                    self.set_focus(Point { group, tab: Some(tab), view: found.focused });
                }
            }
            Cmd::NextInput => {
                if let Some(item) = self.next_input() {
                    self.open_attention(&item);
                }
            }
            Cmd::GoToAttention => self.reveal(&Resource::Attention),
            Cmd::Palette => self.open_palette(target, None),
            Cmd::ContextActions => self.open_context(target, None),
            Cmd::ShortcutHelp => self.overlay = Some(Overlay::Help { top: 0 }),
            Cmd::About => self.overlay = Some(Overlay::About),
            Cmd::GlyphCheck => {
                let choice = GlyphSet::ALL.iter().position(|set| *set == self.glyphs.set()).unwrap_or(0);
                self.overlay = Some(Overlay::GlyphCheck { choice, first: false });
            }
            Cmd::Save
            | Cmd::NewScratch
            | Cmd::CopyPath
            | Cmd::CopyRelativePath
            | Cmd::OpenDefaultApp
            | Cmd::ShowInFileManager
            | Cmd::Undo
            | Cmd::Redo
            | Cmd::FindInDocument
            | Cmd::NewAgentHere
            | Cmd::NewShellHere
            | Cmd::EndSession => {}
        }
        Vec::new()
    }

    /// Carries out a picker's choice.
    pub(super) fn pick(&mut self, pick: Pick, target: Target) -> Vec<Effect> {
        let closed = |app: &mut Self, tab: u64| {
            let gone = app.panels.tab(tab).is_none();
            if gone {
                app.notice = Some("that panel was closed; choose again".into());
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
                self.live.def.destinations.insert(role.name().to_string(), group.clone());
                self.notice = Some(format!("New {} open in {}", role.plural(), self.live.label(&group)));
            }
            Pick::TreatAs { tab, role } => {
                if !closed(self, tab)
                    && let Some(found) = self.panels.tab_mut(tab)
                {
                    found.role = role;
                }
            }
            Pick::HideArea(id) => {
                self.live.hidden.insert(id.clone());
                if self.live.contains(&id, &self.focus)
                    && let Some(group) = self.live.groups().into_iter().find(|group| !self.live.contains(&id, group))
                {
                    self.focus = group;
                }
                self.rearrange();
            }
            Pick::Reveal(tab) => {
                if let Some(found) = self.panels.tab(tab).cloned() {
                    if !self.filter().shows(&found)
                        && let Some(home) = &found.home
                        && let Ok(project) = Id::new(&home.project)
                    {
                        self.activate(&home.workspace, &project);
                    }
                    self.set_focus(Point { group: found.group, tab: Some(tab), view: found.focused });
                }
            }
            Pick::Open(item) => {
                self.open_item(&item);
            }
            Pick::Project(workspace, project) => self.activate(&workspace, &project),
            Pick::Workspace(workspace) => {
                self.nav.select(Key::Workspace(workspace));
                self.reveal(&Resource::Projects);
            }
            Pick::SplitDirection { tab, stacked } => {
                if !closed(self, tab) {
                    self.view_picker(tab, stacked, target);
                }
            }
            Pick::AddView { tab, item, stacked } => {
                if !closed(self, tab)
                    && let Some((resource, ..)) = self.openable(&item)
                {
                    if self.panels.find(&resource).is_some() {
                        self.notice = Some("that is already shown; one view per session in this client".into());
                    } else {
                        self.panels.add_view(tab, resource, stacked);
                        let view = self.panels.tab(tab).map_or(0, |found| found.focused);
                        let group = self.panels.tab(tab).map(|found| found.group.clone()).unwrap_or_default();
                        self.set_focus(Point { group, tab: Some(tab), view });
                    }
                }
            }
        }
        self.dirty = true;
        Vec::new()
    }

    /// The command palette, over every command or one category.
    pub fn open_palette(&mut self, target: Target, category: Option<Category>) {
        let commands: Vec<Cmd> = match category {
            Some(category) => Cmd::in_category(category),
            None => Cmd::ALL.to_vec(),
        };
        let recent = self.recent.clone();
        let choices = commands
            .into_iter()
            .map(|cmd| {
                let meta = cmd.meta();
                let mut choice = Choice::new(meta.label, Pick::Command(cmd));
                choice.detail = meta.category.label().into();
                choice.hint = cmd.keys();
                choice.aliases = meta.aliases.into();
                choice.disabled = self.check(cmd, &target).err();
                // Recent commands rank a little higher; a stronger match still wins.
                choice.bonus = recent
                    .iter()
                    .position(|recent| *recent == cmd)
                    .map_or(0, |index| u16::try_from(8usize.saturating_sub(index)).unwrap_or(0));
                choice
            })
            .collect();
        let scope =
            category.map_or_else(|| "Commands".to_string(), |category| format!("Commands › {}", category.label()));
        self.picker("Command palette", &scope, choices, target);
    }

    /// Context actions for a target, at a cell or by the focused group.
    pub fn open_context(&mut self, target: Target, at: Option<(u16, u16)>) {
        let commands = context(&target);
        if commands.is_empty() {
            self.notice = Some(format!("No context actions for {}", self.breadcrumb(&target)));
            return;
        }
        let at = at.unwrap_or_else(|| {
            let rect = self.arranged.rect(&self.focus).unwrap_or(self.area);
            (rect.x + 2, rect.y + 2)
        });
        let selected = commands.iter().position(|cmd| self.check(*cmd, &target).is_ok()).unwrap_or(0);
        self.overlay = Some(Overlay::Context(ContextMenu { target, commands, selected, at }));
    }

    fn project_picker(&mut self, target: Target) {
        let mut choices = Vec::new();
        for workspace in &self.workspaces {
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
        let from = self.panels.tab(tab).map(|found| found.group.clone()).unwrap_or_default();
        let groups = self.live.groups();
        let mut choices: Vec<Choice<Pick>> = groups
            .iter()
            .filter(|group| **group != from)
            .map(|group| {
                Choice::new(format!("Move to {}", self.live.label(group)), Pick::MoveTo { tab, group: group.clone() })
            })
            .collect();
        for group in &groups {
            for (right, side) in [(true, "right"), (false, "down")] {
                let mut choice = Choice::new(
                    format!("Split {} {side}", self.live.label(group)),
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
        for group in self.live.groups() {
            let label = self.live.label(&group);
            let hidden = if self.arranged.rect(&group).is_some() {
                ""
            } else if self.live.hidden.iter().any(|area| self.live.contains(area, &group)) {
                "hidden area"
            } else {
                "hidden for space"
            };
            let tabs: Vec<_> = self.panels.shown(&group, &filter).cloned().collect();
            if tabs.is_empty() {
                let mut choice =
                    Choice::new(label.clone(), Pick::Focus(Point { group: group.clone(), tab: None, view: 0 }));
                choice.detail =
                    ["empty", hidden].iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                choices.push(choice);
            }
            for tab in tabs {
                for (view, resource) in tab.views.iter().enumerate() {
                    let mut name = format!("{label} › {}", self.tab_label(&tab));
                    if tab.views.len() > 1 {
                        name = format!("{name} › {}", self.view_label(resource));
                    }
                    let mut choice =
                        Choice::new(name, Pick::Focus(Point { group: group.clone(), tab: Some(tab.id), view }));
                    choice.detail = hidden.into();
                    choices.push(choice);
                }
            }
        }
        self.picker("Focus view", "Groups and views", choices, target);
    }

    fn panel_picker(&mut self, target: Target) {
        let filter = self.filter();
        let choices = self
            .panels
            .tabs
            .iter()
            .map(|tab| {
                let mut choice = Choice::new(self.tab_label(tab), Pick::Reveal(tab.id));
                let mut detail = vec![self.live.label(&tab.group)];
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
        self.picker("Open panel", "Open panels", choices, target);
    }

    /// Sessions and changed files not shown anywhere yet, for a new view.
    fn view_picker(&mut self, tab: u64, stacked: bool, target: Target) {
        let mut choices = Vec::new();
        for workspace in &self.workspaces {
            for project in workspace.projects() {
                for session in workspace.sessions_of(Some(&project.id)) {
                    let item = Item::Session {
                        workspace: workspace.name.clone(),
                        project: Some(project.id.clone()),
                        session: session.id.clone(),
                    };
                    let shown =
                        self.openable(&item).is_some_and(|(resource, ..)| self.panels.find(&resource).is_some());
                    if !shown {
                        let mut choice =
                            Choice::new(workspace.session_label(session), Pick::AddView { tab, item, stacked });
                        choice.detail = format!("{} › {}", workspace.name, workspace.project_name(&project.id));
                        choices.push(choice);
                    }
                }
            }
        }
        let files = self.files_of_active();
        for (label, detail, item) in files {
            let shown = self.openable(&item).is_some_and(|(resource, ..)| self.panels.find(&resource).is_some());
            if !shown && matches!(item, Item::Change { .. }) {
                let mut choice = Choice::new(label, Pick::AddView { tab, item, stacked });
                choice.detail = detail;
                choices.push(choice);
            }
        }
        let side = if stacked { "below" } else { "beside" };
        self.picker(&format!("Add a view {side}"), "Sessions and changed files not shown", choices, target);
    }

    /// The active project's changed files and folders: label, detail, item.
    fn files_of_active(&self) -> Vec<(String, String, Item)> {
        let Some((name, project)) = self.nav.active.clone() else { return Vec::new() };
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

    /// The file finder: the active project's changed files and folders; it
    /// never searches other projects or workspaces.
    fn file_finder(&mut self, target: Target) {
        let Some((workspace, project)) = self.nav.active.clone() else {
            self.notice = Some("Activate a project first: the file finder searches the active project".into());
            return;
        };
        let choices = self
            .files_of_active()
            .into_iter()
            .map(|(label, detail, item)| {
                let folder = matches!(item, Item::Root { .. });
                let mut choice = Choice::new(label, Pick::Open(item));
                choice.detail = detail;
                if folder {
                    choice.disabled = Some("folders open with file actions in Phase 03".into());
                }
                choice
            })
            .collect();
        let scope = format!("Files of {} in {workspace}", self.project_label(&workspace, &project));
        self.picker("Find file", &scope, choices, target);
    }
}
