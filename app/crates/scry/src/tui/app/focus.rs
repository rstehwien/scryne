//! Focus and layout: the focused group and the one before, routing and
//! opening views into groups, moving and splitting tabs, switching layouts,
//! moving boundaries, and the arrangement of groups on screen.

use std::collections::BTreeSet;

use ratatui::layout::Rect;
use scryne_protocol::types::{Id, Size};

use super::{App, Point};
use crate::tui::attention;
use crate::tui::chrome;
use crate::tui::commands::{Cmd, Item};
use crate::tui::layout::{Divider, Layouts, Live, ProjectKey, Request, Role};
use crate::tui::menus::Direction;
use crate::tui::model::field;
use crate::tui::navigator::FilesFilter;
use crate::tui::panels::{Panels, ProjectRef, Resource, Tab};
use crate::tui::persist::{ClosedAreas, Disclosure, SavedFilter, State};

/// What only focus and layout use.
#[derive(Default)]
pub(super) struct Focusing {
    /// The point focused before the current one.
    previous: Option<Point>,
    /// Areas hidden for space.
    auto: BTreeSet<String>,
    /// The panels' area at the last draw.
    area: Rect,
    /// The group the user maximized; never saved.
    maximized: Option<String>,
}

impl App {
    /// The point focused before the current one.
    pub(in crate::tui) fn previous(&self) -> Option<&Point> {
        self.focusing.previous.as_ref()
    }

    /// The panels' area at the last draw.
    pub(in crate::tui) fn panels_area(&self) -> Rect {
        self.focusing.area
    }

    /// Lays the groups out in the panels' area of this draw.
    pub(in crate::tui) fn arrange_in(&mut self, area: Rect) {
        self.focusing.area = area;
        self.rearrange();
    }

    /// The active project, which closed areas are kept under.
    fn active_key(&self) -> Option<ProjectKey> {
        self.nav.active.as_ref().map(|(workspace, project)| (workspace.clone(), project.as_str().to_string()))
    }

    /// The areas closed in the active project, or with none active.
    pub(in crate::tui) fn hidden_areas(&self) -> &BTreeSet<String> {
        self.live.hidden_in(self.active_key().as_ref())
    }

    /// Shows every area closed in the active project again.
    pub(in crate::tui) fn show_areas(&mut self) {
        let key = self.active_key();
        self.live.hidden_in_mut(key.as_ref()).clear();
        self.rearrange();
    }

    /// Closes an area in the active project; focus leaves it for a group
    /// still shown.
    pub(in crate::tui) fn hide_area(&mut self, id: &str) {
        let key = self.active_key();
        self.live.hidden_in_mut(key.as_ref()).insert(id.to_string());
        if self.live.contains(id, &self.focus)
            && let Some(group) = self.live.groups().into_iter().find(|group| !self.live.contains(id, group))
        {
            self.focus = group;
        }
        self.rearrange();
    }

    /// New views of a role open in a group from now on.
    pub(in crate::tui) fn use_group_for(&mut self, role: Role, group: &str) {
        self.live.def.destinations.insert(role.name().to_string(), group.to_string());
    }

    /// The layout's default arrangement: Projects and Attention open, Focus
    /// mode as configured, Projects focused.
    pub(super) fn fresh(&mut self) {
        self.nav.focus_mode = self.layouts.focus_mode;
        self.ensure_fixed();
        self.focus = self.home_group();
    }

    /// The group holding Projects, or the first group.
    fn home_group(&self) -> String {
        self.panels
            .find(&Resource::Projects)
            .and_then(|tab| self.panels.tab(tab))
            .map(|tab| tab.group.clone())
            .or_else(|| self.live.groups().into_iter().next())
            .unwrap_or_default()
    }

    /// Projects and Attention are always open somewhere.
    fn ensure_fixed(&mut self) {
        for (resource, role) in [(Resource::Attention, Role::Attention), (Resource::Projects, Role::Projects)] {
            if self.panels.find(&resource).is_none() {
                let request = Request { role, workspace: None, project: None, profile: None };
                let (group, _) =
                    self.live.route(&request, None, self.panels.placement.get(&resource.key()).map(String::as_str));
                self.panels.open(&group, role, None, resource);
            }
        }
    }

    /// Uses `layouts` and restores `state`, when given and wanted. A saved
    /// layout that no longer exists or validates starts from its definition.
    pub fn configure(&mut self, layouts: Layouts, state: Option<State>) {
        self.layouts = layouts;
        let state = state.unwrap_or_default();
        let name = state
            .layout
            .clone()
            .filter(|name| self.layouts.layouts.contains_key(name))
            .unwrap_or_else(|| self.layouts.default_layout.clone());
        let mut live = Live::new(&name, self.layouts.layouts[&name].clone());
        let restore = self.layouts.restore_layout;
        if restore && state.layout.as_deref() == Some(name.as_str()) {
            if let Some(def) = state.definition.clone() {
                match def.validate() {
                    Ok(_) => live.def = def,
                    Err(error) => self.startup_notice(format!("the saved arrangement was reset: {error}")),
                }
            }
            live.hidden = state.hidden_areas.iter().filter(|id| live.node(id).is_some()).cloned().collect();
            for closed in &state.closed_areas {
                let areas: BTreeSet<String> =
                    closed.areas.iter().filter(|id| live.node(id).is_some()).cloned().collect();
                if !areas.is_empty() {
                    live.closed.insert((closed.workspace.clone(), closed.project.clone()), areas);
                }
            }
            live.splits = state.splits;
        }
        self.live = live;
        for workspace in &mut self.workspaces {
            workspace.hidden = state.hidden_workspaces.contains(&workspace.name);
        }
        self.apply_disclosure(&state.navigator);
        self.startup.told.clone_from(&state.told_terminals);
        self.documents.keep(
            state
                .languages
                .iter()
                .map(|(workspace, path, syntax)| ((workspace.clone(), path.clone()), syntax.clone()))
                .collect(),
            state
                .recent_files
                .iter()
                .map(|(workspace, project, paths)| ((workspace.clone(), project.clone()), paths.clone()))
                .collect(),
        );
        // A retired ID reads as its successor, which is listed once.
        self.recent.clear();
        for cmd in state.recent.iter().filter_map(|id| Cmd::by_id(id)) {
            if !self.recent.contains(&cmd) {
                self.recent.push(cmd);
            }
        }
        self.panels =
            if restore { state.panels } else { Panels { placement: state.panels.placement, ..Panels::default() } };
        // Tabs in groups that no longer exist go where they would route now.
        let groups = self.live.groups();
        for id in self.panels.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>() {
            if let Some(tab) = self.panels.tab(id)
                && !groups.contains(&tab.group)
            {
                let tab = tab.clone();
                let group = self.route_tab(&tab, None);
                if let Some(tab) = self.panels.tab_mut(id) {
                    tab.group = group;
                }
            }
        }
        self.ensure_fixed();
        self.focus =
            state.focus.filter(|group| restore && self.live.is_group(group)).unwrap_or_else(|| self.home_group());
    }

    fn apply_disclosure(&mut self, disclosure: &Disclosure) {
        let id = |text: &str| Id::new(text).ok();
        self.nav.focus_mode = disclosure.focus_mode.unwrap_or(self.layouts.focus_mode);
        self.nav.active =
            disclosure.active.as_ref().and_then(|(workspace, project)| Some((workspace.clone(), id(project)?)));
        self.nav.focus_collapsed = disclosure.focus_collapsed;
        self.nav.collapsed_groups = disclosure.collapsed_groups.iter().cloned().collect();
        self.nav.collapsed_workspaces = disclosure.collapsed_workspaces.iter().cloned().collect();
        self.nav.expanded_projects = disclosure
            .expanded_projects
            .iter()
            .filter_map(|(workspace, project)| Some((workspace.clone(), id(project)?)))
            .collect();
        self.nav.expanded_folders = disclosure
            .expanded_folders
            .iter()
            .filter_map(|(workspace, project, root, segments)| {
                Some((workspace.clone(), id(project)?, id(root)?, segments.clone()))
            })
            .collect();
        self.nav.filters = disclosure
            .files_filters
            .iter()
            .filter_map(|saved| {
                let filter = FilesFilter { changed: saved.changed, text: saved.text.clone(), hidden: saved.hidden };
                Some(((saved.workspace.clone(), id(&saved.project)?), filter))
            })
            .collect();
    }

    /// The client state to save.
    pub fn state(&self) -> State {
        let nav = &self.nav;
        State {
            version: 1,
            layout: Some(self.live.name.clone()),
            definition: Some(self.live.def.clone()),
            hidden_areas: self.live.hidden.iter().cloned().collect(),
            closed_areas: self
                .live
                .closed
                .iter()
                .filter(|(_, areas)| !areas.is_empty())
                .map(|((workspace, project), areas)| ClosedAreas {
                    workspace: workspace.clone(),
                    project: project.clone(),
                    areas: areas.iter().cloned().collect(),
                })
                .collect(),
            splits: self.live.splits,
            panels: self.panels.clone(),
            focus: Some(self.focus.clone()),
            navigator: Disclosure {
                focus_mode: Some(nav.focus_mode),
                active: nav
                    .active
                    .as_ref()
                    .map(|(workspace, project)| (workspace.clone(), project.as_str().to_string())),
                focus_collapsed: nav.focus_collapsed,
                collapsed_groups: nav.collapsed_groups.iter().cloned().collect(),
                collapsed_workspaces: nav.collapsed_workspaces.iter().cloned().collect(),
                expanded_projects: nav
                    .expanded_projects
                    .iter()
                    .map(|(workspace, project)| (workspace.clone(), project.as_str().to_string()))
                    .collect(),
                expanded_folders: nav
                    .expanded_folders
                    .iter()
                    .map(|(workspace, project, root, segments)| {
                        (workspace.clone(), project.as_str().to_string(), root.as_str().to_string(), segments.clone())
                    })
                    .collect(),
                files_filters: nav
                    .filters
                    .iter()
                    .map(|((workspace, project), filter)| SavedFilter {
                        workspace: workspace.clone(),
                        project: project.as_str().to_string(),
                        changed: filter.changed,
                        text: filter.text.clone(),
                        hidden: filter.hidden,
                    })
                    .collect(),
                collapsed_sections: Vec::new(),
            },
            recent: self.recent.iter().map(|cmd| cmd.meta().id.to_string()).collect(),
            hidden_workspaces: self
                .workspaces
                .iter()
                .filter(|workspace| workspace.hidden && !workspace.name.is_empty())
                .map(|workspace| workspace.name.clone())
                .collect(),
            languages: self
                .documents
                .languages()
                .iter()
                .map(|((workspace, path), syntax)| (workspace.clone(), path.clone(), syntax.clone()))
                .collect(),
            recent_files: self
                .documents
                .all_recent()
                .iter()
                .filter(|(_, paths)| !paths.is_empty())
                .map(|((workspace, project), paths)| (workspace.clone(), project.clone(), paths.clone()))
                .collect(),
            told_terminals: self.told_terminals().to_vec(),
        }
    }

    /// The selected tab of a group as Focus mode shows it.
    pub fn selected_tab(&self, group: &str) -> Option<&Tab> {
        self.panels.selected(group, &self.filter()).and_then(|id| self.panels.tab(id))
    }

    /// The focused group and tab.
    pub fn point(&self) -> Point {
        let tab = self.selected_tab(&self.focus);
        Point { group: self.focus.clone(), tab: tab.map(|tab| tab.id) }
    }

    /// The resource of the focused view.
    pub fn focused_resource(&self) -> Option<&Resource> {
        self.selected_tab(&self.focus).map(|tab| &tab.view)
    }

    /// Focuses a point, remembering the one before; a group in an area
    /// closed in the active project is shown again, and focusing another
    /// group than the maximized one restores the arrangement.
    pub fn set_focus(&mut self, point: Point) {
        let current = self.point();
        if current != point {
            self.focusing.previous = Some(current);
        }
        let filter = self.filter();
        if let Some(id) = point.tab {
            self.panels.select(&point.group, &filter, id);
        }
        let key = self.active_key();
        let live = &self.live;
        let hidden: BTreeSet<String> =
            live.hidden_in(key.as_ref()).iter().filter(|id| !live.contains(id, &point.group)).cloned().collect();
        *self.live.hidden_in_mut(key.as_ref()) = hidden;
        if self.focusing.maximized.as_ref().is_some_and(|group| *group != point.group) {
            self.focusing.maximized = None;
        }
        self.focus = point.group;
        self.dirty = true;
        self.rearrange();
    }

    /// Puts focus back on a group after opening views moved it, changing
    /// nothing else.
    pub(in crate::tui) fn return_focus(&mut self, group: String) {
        self.focus = group;
    }

    /// Focuses a group at its selected tab.
    pub fn focus_group(&mut self, group: &str) {
        let tab = self.selected_tab(group);
        let point = Point { group: group.to_string(), tab: tab.map(|tab| tab.id) };
        self.set_focus(point);
    }

    /// Lays the groups out again in the last drawn area.
    pub(in crate::tui) fn rearrange(&mut self) {
        if self.focusing.area.width == 0 {
            return;
        }
        let mut auto = std::mem::take(&mut self.focusing.auto);
        let key = self.active_key();
        let maximized = self.focusing.maximized.as_ref() == Some(&self.focus);
        self.arranged = self.live.arrange(self.focusing.area, &self.focus, key.as_ref(), maximized, &mut auto);
        self.focusing.auto = auto;
    }

    /// The group the user maximized.
    pub(in crate::tui) fn maximized(&self) -> Option<&str> {
        self.focusing.maximized.as_deref()
    }

    /// Maximize: the focused group fills everything but the navigator, or,
    /// maximized already, the arrangement returns. Nothing is resized on
    /// the daemon until a deliberate resize; the navigator's groups are not
    /// maximized.
    pub fn toggle_maximize(&mut self) {
        if self.focusing.maximized.as_ref() == Some(&self.focus) {
            self.focusing.maximized = None;
        } else if self.live.is_navigator(&self.focus) {
            self.notice = Some("the navigator is not maximized; it stays beside a maximized group".into());
            return;
        } else {
            self.focusing.maximized = Some(self.focus.clone());
        }
        self.dirty = true;
        self.rearrange();
    }

    /// Join: the focused group joins its neighbour, its tabs after the
    /// neighbour's, and focus moves there with the same tab selected.
    pub fn join(&mut self) {
        let group = self.focus.clone();
        let tab = self.point().tab;
        if self.live.is_navigator(&group) {
            self.notice = Some("the navigator stays; Close area hides it".into());
            return;
        }
        let Some(neighbour) = self.join_group(&group) else {
            self.notice = Some(format!("{} has no group beside it to join", self.live.label(&group)));
            return;
        };
        let tab = tab.or_else(|| self.selected_tab(&neighbour).map(|tab| tab.id));
        self.set_focus(Point { group: neighbour, tab });
        if self.focusing.previous.as_ref().is_some_and(|point| point.group == group) {
            self.focusing.previous = None;
        }
        self.dirty = true;
        self.rearrange();
    }

    /// Joins a group into its neighbour, which is returned: its tabs go in
    /// order after the neighbour's, and what was remembered there is
    /// remembered in the neighbour.
    fn join_group(&mut self, group: &str) -> Option<String> {
        let neighbour = self.live.join(group)?;
        let (moving, staying): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut self.panels.tabs).into_iter().partition(|tab| tab.group == group);
        self.panels.tabs = staying;
        self.panels.tabs.extend(moving.into_iter().map(|tab| Tab { group: neighbour.clone(), ..tab }));
        for target in self.panels.placement.values_mut() {
            if target == group {
                target.clone_from(&neighbour);
            }
        }
        let prefix = format!("{group} ");
        self.panels.selected.retain(|key, _| key != group && !key.starts_with(&prefix));
        if self.focusing.maximized.as_deref() == Some(group) {
            self.focusing.maximized = None;
        }
        Some(neighbour)
    }

    /// Every focusable point on screen, with its rect: each group at its
    /// selected tab.
    fn points_on_screen(&self) -> Vec<(Point, Rect)> {
        self.arranged
            .groups
            .iter()
            .map(|(group, rect)| {
                let tab = self.selected_tab(group);
                let point = Point { group: group.clone(), tab: tab.map(|tab| tab.id) };
                (point, *rect)
            })
            .collect()
    }

    /// Focuses the nearest view in a direction, preferring one that
    /// overlaps along the shared edge; at the outer edge focus stays.
    pub fn focus_toward(&mut self, direction: Direction) {
        let points = self.points_on_screen();
        let current = self.point();
        let Some(from) = points
            .iter()
            .find(|(point, _)| *point == current)
            .or_else(|| points.iter().find(|(point, _)| point.group == current.group))
            .map(|(_, rect)| *rect)
        else {
            return;
        };
        let overlap = |a: (u16, u16), b: (u16, u16)| a.1.min(b.1).saturating_sub(a.0.max(b.0));
        let best = points
            .iter()
            .filter(|(point, _)| *point != current)
            .filter_map(|(point, rect)| {
                let (gap, shared, cross) = match direction {
                    Direction::Right if rect.x >= from.right() => (
                        rect.x - from.right(),
                        overlap((rect.y, rect.bottom()), (from.y, from.bottom())),
                        rect.y.abs_diff(from.y),
                    ),
                    Direction::Left if rect.right() <= from.x => (
                        from.x - rect.right(),
                        overlap((rect.y, rect.bottom()), (from.y, from.bottom())),
                        rect.y.abs_diff(from.y),
                    ),
                    Direction::Down if rect.y >= from.bottom() => (
                        rect.y - from.bottom(),
                        overlap((rect.x, rect.right()), (from.x, from.right())),
                        rect.x.abs_diff(from.x),
                    ),
                    Direction::Up if rect.bottom() <= from.y => (
                        from.y - rect.bottom(),
                        overlap((rect.x, rect.right()), (from.x, from.right())),
                        rect.x.abs_diff(from.x),
                    ),
                    _ => return None,
                };
                Some(((shared == 0, gap, std::cmp::Reverse(shared), cross), point.clone()))
            })
            .min_by(|a, b| a.0.cmp(&b.0));
        if let Some((_, point)) = best {
            self.set_focus(point);
        }
    }

    /// Focuses the next or previous shown group in layout order, wrapping.
    pub fn cycle_group(&mut self, forward: bool) {
        let order: Vec<String> =
            self.live.groups().into_iter().filter(|group| self.arranged.rect(group).is_some()).collect();
        if order.is_empty() {
            return;
        }
        let index = order.iter().position(|group| *group == self.focus).unwrap_or(0);
        let next = if forward { (index + 1) % order.len() } else { (index + order.len() - 1) % order.len() };
        let group = order[next].clone();
        self.focus_group(&group);
    }

    /// Selects the next or previous tab of the focused group.
    pub fn cycle_tab(&mut self, forward: bool) {
        let filter = self.filter();
        let tabs: Vec<u64> = self.panels.shown(&self.focus, &filter).map(|tab| tab.id).collect();
        let Some(current) = self.panels.selected(&self.focus, &filter) else { return };
        let index = tabs.iter().position(|id| *id == current).unwrap_or(0);
        let next = if forward { (index + 1) % tabs.len() } else { (index + tabs.len() - 1) % tabs.len() };
        self.set_focus(Point { group: self.focus.clone(), tab: Some(tabs[next]) });
    }

    /// What a tab is routed by.
    fn request_parts(&self, tab: &Tab) -> (Role, Option<String>, Option<String>, Option<String>) {
        let workspace = tab.view.workspace().map(str::to_string);
        let project = tab.home.as_ref().and_then(|home| {
            let id = Id::new(&home.project).ok()?;
            Some(self.workspace(&home.workspace)?.project_name(&id))
        });
        let profile = match &tab.view {
            Resource::Session { workspace, session } => self.workspace(workspace).and_then(|workspace| {
                let row = workspace.row("session", &Id::new(session).ok()?)?;
                let profile = Id::new(field(row, "profileId")?).ok()?;
                field(workspace.row("profile", &profile)?, "name").map(str::to_string)
            }),
            _ => None,
        };
        (tab.role, workspace, project, profile)
    }

    /// The group a tab routes to now, ignoring where it is.
    pub(in crate::tui) fn route_tab(&mut self, tab: &Tab, remembered: Option<&str>) -> String {
        let (role, workspace, project, profile) = self.request_parts(tab);
        let request =
            Request { role, workspace: workspace.as_deref(), project: project.as_deref(), profile: profile.as_deref() };
        let (group, notice) = self.live.route(&request, None, remembered);
        if notice.is_some() {
            self.notice = notice;
        }
        group
    }

    /// The group a resource with no tab yet opens in: where it was placed,
    /// or where routing puts it.
    fn route_new(&mut self, resource: &Resource, role: Role, home: Option<&ProjectRef>) -> String {
        let probe = Tab {
            id: 0,
            group: String::new(),
            role,
            home: home.cloned(),
            across: false,
            view: resource.clone(),
            temporary: false,
        };
        let remembered =
            if self.layouts.remember_placement { self.panels.placement.get(&resource.key()).cloned() } else { None };
        self.route_tab(&probe, remembered.as_deref())
    }

    /// Ordinary open: reveal the resource's panel where it is, or open one
    /// where routing puts it, and focus it.
    pub fn open_resource(&mut self, resource: Resource, role: Role, home: Option<ProjectRef>, explicit: Option<&str>) {
        if let Some(id) = self.panels.find(&resource) {
            let group = self.panels.tab(id).map(|tab| tab.group.clone()).unwrap_or_default();
            self.set_focus(Point { group, tab: Some(id) });
            return;
        }
        let group = match explicit {
            Some(group) if self.live.is_group(group) => group.to_string(),
            _ => self.route_new(&resource, role, home.as_ref()),
        };
        let id = self.panels.open(&group, role, home, resource);
        if explicit.is_some() && self.layouts.remember_placement {
            self.panels.remember(id);
        }
        self.set_focus(Point { group, tab: Some(id) });
    }

    /// The resource, role and home project an item opens as.
    pub fn openable(&self, item: &Item) -> Option<(Resource, Role, Option<ProjectRef>)> {
        let home = |workspace: &str, project: &Id| {
            Some(ProjectRef { workspace: workspace.to_string(), project: project.as_str().to_string() })
        };
        match item {
            Item::Session { workspace, project, session } => {
                let space = self.workspace(workspace)?;
                let row = space.row("session", session)?;
                let role = if space.is_agent(row) { Role::Agent } else { Role::Terminal };
                let project = project.clone().or_else(|| space.project_of(session));
                let home = project.and_then(|project| home(workspace, &project));
                Some((
                    Resource::Session { workspace: workspace.clone(), session: session.as_str().to_string() },
                    role,
                    home,
                ))
            }
            Item::Change { workspace, project, repository, path } => {
                let full = self.change_path(workspace, repository, path);
                Some((
                    Resource::File { workspace: workspace.clone(), path: full },
                    Role::Document,
                    home(workspace, project),
                ))
            }
            Item::Entry { workspace, project, root, segments, folder: false } => {
                let path = crate::tui::browse::host_path(self.workspace(workspace)?.row("root", root)?, segments)?;
                Some((Resource::File { workspace: workspace.clone(), path }, Role::Document, home(workspace, project)))
            }
            // A scratch opens in its own project, open or hidden.
            Item::File { workspace, path } if let Some((project, _)) = crate::tui::document::scratch_of(path) => {
                Some((
                    Resource::File { workspace: workspace.clone(), path: path.clone() },
                    Role::Scratch,
                    home(workspace, &Id::new(project).ok()?),
                ))
            }
            Item::File { workspace, path } => {
                let resource = Resource::File { workspace: workspace.clone(), path: path.clone() };
                let home =
                    self.panels.find(&resource).and_then(|tab| self.panels.tab(tab)).and_then(|tab| tab.home.clone());
                Some((resource, Role::Document, home))
            }
            _ => None,
        }
    }

    /// A changed file's path on the workspace's host: its repository root
    /// and the path Git reports.
    pub fn change_path(&self, workspace: &str, repository: &Id, path: &str) -> String {
        let root = self.workspace(workspace).and_then(|space| {
            let repo = space.row("repository", repository)?;
            let root = space.row("root", &Id::new(field(repo, "rootId")?).ok()?)?;
            Some((field(root, "displayPath")?.to_string(), crate::tui::places::separator(root)))
        });
        match root {
            Some((root, '/')) => format!("{}/{path}", root.trim_end_matches(['/', '\\'])),
            Some((root, separator)) => {
                format!(
                    "{}{separator}{}",
                    root.trim_end_matches(['/', '\\']),
                    path.replace('/', &separator.to_string())
                )
            }
            None => path.to_string(),
        }
    }

    /// Opens an item's panel; true when it could. A file opens as a
    /// Temporary tab when it has none yet.
    pub fn open_item(&mut self, item: &Item) -> bool {
        match self.openable(item) {
            Some((Resource::File { workspace, path }, Role::Scratch, _)) => self.open_scratch(&(workspace, path)),
            Some((resource @ Resource::File { .. }, _, home)) => {
                self.open_document(resource, home);
                true
            }
            Some((resource, role, home)) => {
                self.open_resource(resource, role, home, None);
                true
            }
            None => false,
        }
    }

    /// Moves a tab to a group, remembering it there, and focuses it.
    pub fn move_tab(&mut self, tab: u64, group: &str) {
        let Some(from) = self.panels.tab(tab).map(|tab| tab.group.clone()) else { return };
        self.keep(tab);
        self.panels.move_tab(tab, group, self.layouts.remember_placement);
        self.set_focus(Point { group: group.to_string(), tab: Some(tab) });
        self.tidy(&from);
    }

    /// Moves a tab in among a group's tabs, before `before` or last: a
    /// tab dropped on a strip.
    pub fn insert_tab(&mut self, tab: u64, group: &str, before: Option<u64>) {
        let Some(from) = self.panels.tab(tab).map(|tab| tab.group.clone()) else { return };
        self.keep(tab);
        self.panels.insert_tab(tab, group, before, self.layouts.remember_placement);
        self.set_focus(Point { group: group.to_string(), tab: Some(tab) });
        self.tidy(&from);
        self.dirty = true;
    }

    /// Splits a group and moves a tab into the new group. A group whose
    /// last tab splits off another group joins away; one that splits off
    /// its own last tab stays, unless it is itself a split.
    pub fn split_into(&mut self, tab: u64, group: &str, right: bool) {
        let Some(from) = self.panels.tab(tab).map(|tab| tab.group.clone()) else { return };
        self.keep(tab);
        let new = self.live.split(group, right);
        self.panels.move_tab(tab, &new, self.layouts.remember_placement);
        self.set_focus(Point { group: new, tab: Some(tab) });
        if from == group {
            if !self.panels.tabs.iter().any(|tab| tab.group == from) && self.live.remove_split(&from) {
                self.rearrange();
            }
        } else {
            self.tidy(&from);
        }
    }

    /// Joins away a group left with no tabs, as when its last tab is
    /// dragged out; the navigator's groups stay.
    fn tidy(&mut self, group: &str) {
        if group != self.focus
            && !self.panels.tabs.iter().any(|tab| tab.group == group)
            && self.join_group(group).is_some()
        {
            self.rearrange();
        }
    }

    /// Open to the side: an item's view in the group to the right of where
    /// it opens, kept there, or with no group there, in one split off to
    /// the right, as Split right does with its tab.
    pub fn open_to_side(&mut self, item: &Item) {
        let Some((resource, role, home)) = self.openable(item) else { return };
        let existing = self.panels.find(&resource);
        let from = match existing.and_then(|id| self.panels.tab(id)) {
            Some(tab) => tab.group.clone(),
            None => self.route_new(&resource, role, home.as_ref()),
        };
        let side = self.live.right_of(&from);
        let tab = match (existing, &side) {
            (Some(tab), _) => tab,
            (None, Some(group)) => {
                self.open_resource(resource, role, home, Some(group));
                return;
            }
            (None, None) => {
                self.open_resource(resource.clone(), role, home, None);
                let Some(tab) = self.panels.find(&resource) else { return };
                tab
            }
        };
        match side {
            Some(group) if group != from => self.move_tab(tab, &group),
            _ => self.split_into(tab, &from, true),
        }
    }

    /// The tabs Close others closes: the other tabs a tab's group shows,
    /// less Projects and Attention, which stay open.
    pub(in crate::tui) fn others(&self, tab: u64) -> Vec<u64> {
        let Some(group) = self.panels.tab(tab).map(|found| found.group.clone()) else { return Vec::new() };
        let filter = self.filter();
        self.panels
            .shown(&group, &filter)
            .filter(|other| other.id != tab && !other.view.is_fixed())
            .map(|other| other.id)
            .collect()
    }

    /// Close others: focuses a tab and closes its group's other tabs,
    /// asking about unsaved drafts; sessions keep running.
    pub fn close_others(&mut self, tab: u64) {
        let others = self.others(tab);
        let Some(group) = self.panels.tab(tab).map(|found| found.group.clone()) else { return };
        self.set_focus(Point { group, tab: Some(tab) });
        self.close_tabs(&others);
    }

    /// Closes a tab; sessions keep running.
    pub fn close_tab(&mut self, tab: u64) {
        let Some(group) = self.panels.tab(tab).map(|found| found.group.clone()) else { return };
        // A Find in files tab's search ends with it.
        if let Some(Resource::Results { workspace, project }) = self.panels.tab(tab).map(|found| &found.view) {
            self.searches.forget(workspace, project);
        }
        self.panels.close_tab(tab);
        if self.focus == group
            && !self.panels.tabs.iter().any(|tab| tab.group == group)
            && self.live.remove_split(&group)
        {
            self.focus = self.home_group();
        }
        self.dirty = true;
        self.rearrange();
    }

    /// Switches the named layout: its geometry and destinations, placement
    /// forgotten, every tab routed by its role, the active project's closed
    /// areas shown and nothing maximized. Other projects keep their closed
    /// areas. Nothing opens or ends.
    pub fn switch_layout(&mut self, name: &str) {
        let Some(def) = self.layouts.layouts.get(name).cloned() else { return };
        let focused_tab = self.point().tab;
        let key = self.active_key();
        let mut live = Live::new(name, def);
        live.hidden = std::mem::take(&mut self.live.hidden);
        live.closed = std::mem::take(&mut self.live.closed);
        live.hidden_in_mut(key.as_ref()).clear();
        self.live = live;
        self.focusing.auto.clear();
        self.focusing.maximized = None;
        self.panels.placement.clear();
        for id in self.panels.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>() {
            let Some(tab) = self.panels.tab(id).cloned() else { continue };
            let group = self.route_tab(&tab, None);
            if let Some(tab) = self.panels.tab_mut(id) {
                tab.group = group;
            }
        }
        self.focus =
            focused_tab.and_then(|id| self.panels.tab(id)).map_or_else(|| self.home_group(), |tab| tab.group.clone());
        self.focusing.previous = None;
        self.notice = Some(format!("Layout: {}", self.live.def.label));
        self.dirty = true;
        self.rearrange();
    }

    /// Reset layout: the current layout as configured, as switching to it
    /// does.
    pub fn reset_layout(&mut self) {
        let name = self.live.name.clone();
        self.switch_layout(&name);
        self.notice = Some(format!("Layout reset: {}", self.live.def.label));
    }

    /// The divider beside the focused group in a direction: its far edge
    /// (right or bottom) when it has one, else its near edge.
    pub(in crate::tui) fn edge(&self, row: bool) -> Option<Divider> {
        let rect = self.arranged.rect(&self.focus)?;
        let touches = |divider: &Divider, far: bool| {
            if divider.row != row {
                return false;
            }
            let d = divider.rect;
            if row {
                let at = if far { rect.right() == d.x } else { rect.x == d.x + 1 };
                at && rect.y >= d.y && rect.bottom() <= d.bottom()
            } else {
                let at = if far { rect.bottom() == d.y } else { rect.y == d.y + 1 };
                at && rect.x >= d.x && rect.right() <= d.right()
            }
        };
        let dividers = &self.arranged.dividers;
        dividers.iter().find(|d| touches(d, true)).or_else(|| dividers.iter().find(|d| touches(d, false))).cloned()
    }

    /// Moves the focused group's boundary by `delta` cells.
    pub fn nudge(&mut self, row: bool, delta: i32) {
        let Some(divider) = self.edge(row) else {
            self.notice = Some(format!(
                "{} has no {} boundary to move",
                self.live.label(&self.focus),
                if row { "side" } else { "top or bottom" }
            ));
            return;
        };
        let first = i32::from(divider.first_len).saturating_add(delta).max(0);
        // Clamped to zero above, and a group is never wider than u16 cells.
        let first = u16::try_from(first).unwrap_or(u16::MAX);
        self.live.resize(&divider, first);
        self.dirty = true;
        self.rearrange();
    }

    /// Opening an attention item activates its project, reveals the session
    /// in Projects and opens its panel.
    pub fn open_attention(&mut self, item: &attention::Item) {
        let Some(workspace) = self.workspaces.get(item.workspace) else { return };
        let name = workspace.name.clone();
        let project = workspace.project_of(&item.session);
        self.nav.reveal(workspace, &item.session);
        self.open_item(&Item::Session { workspace: name, project, session: item.session.clone() });
    }

    /// The session views on screen now, with the body each one's terminal
    /// has, as last laid out.
    pub fn shown_terminals(&self) -> Vec<(Resource, Rect)> {
        let mut shown = Vec::new();
        for (group, rect) in &self.arranged.groups {
            let Some(tab) = self.selected_tab(group) else { continue };
            let body = chrome::screen(*rect);
            if let view @ Resource::Session { .. } = &tab.view
                && body.width > 0
                && body.height > 0
            {
                shown.push((view.clone(), body));
            }
        }
        shown
    }

    /// The body a resource's view has on screen.
    pub fn pane(&self, resource: &Resource) -> Option<Rect> {
        self.shown_terminals().into_iter().find(|(view, _)| view == resource).map(|(_, rect)| rect)
    }

    /// The cells a terminal's screen is drawn in within its view: the view
    /// less the bars over its last column or row, when it shows them.
    pub(in crate::tui) fn terminal_view(&self, resource: &Resource) -> Option<Rect> {
        let rect = self.pane(resource)?;
        let Resource::Session { workspace, session } = resource else { return Some(rect) };
        Some(match self.terms.get(&(workspace.clone(), session.clone())) {
            Some(term) => crate::tui::terminal::clip(term, rect).view,
            None => rect,
        })
    }

    /// The terminal size a resource's view has room for.
    pub fn pane_size(&self, resource: &Resource) -> Option<Size> {
        self.pane(resource).and_then(|rect| Size::new(u32::from(rect.width), u32::from(rect.height)))
    }
}
