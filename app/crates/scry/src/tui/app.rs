//! The TUI's model and update: workspaces, the navigator, the attention
//! panel, the active layout with its groups and tabs, focus, and the
//! command overlays. Keys, mouse events and connection updates change it;
//! [`super::screen`] draws it. Whatever needs I/O comes back as an
//! [`Effect`] for the event loop, so everything here is testable with a
//! `TestBackend`.
//!
//! Keys reach, in order: Ctrl+Q; Ctrl+K and the progressive menu; an open
//! overlay; the registry's direct bindings; then the focused panel's own
//! keys (arrows and Enter in Projects and Attention).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Layout, Rect};
use scryne_protocol::types::Id;

use super::about::Stats;
use super::attention::{self, Panel};
use super::commands::{Cmd, Item, Target};
use super::glyphs::{GlyphSet, Glyphs};
use super::layout::{Arranged, Definition, Divider, Layouts, Live, Request, Role};
use super::menus::{ContextMenu, Direction, Menu, Outcome, Row};
use super::model::{Message, Workspace, field};
use super::navigator::{Key, Look, Navigator, Section};
use super::palette::Picker;
use super::panels::{Filter, Panels, ProjectRef, Resource, Tab};
use super::persist::{Disclosure, State};
use super::summary::Need;

pub use super::screen::text;

/// A dialog over the panels; it owns the keys while open.
#[derive(Clone, Debug)]
pub enum Overlay {
    About,
    /// The glyph check, `first` on first start, with the highlighted set.
    GlyphCheck {
        choice: usize,
        first: bool,
    },
    /// A picker and the target it was opened on.
    Picker(Box<Picker<Pick>>, Target),
    Context(ContextMenu),
    /// Keyboard shortcuts, scrolled to `top`.
    Help {
        top: usize,
    },
    /// Resizing the focused group's boundaries; Escape restores `before`.
    Resize {
        before: Box<Definition>,
    },
}

impl Overlay {
    pub fn name(&self) -> &'static str {
        match self {
            Self::About => "About",
            Self::GlyphCheck { .. } => "Glyph check",
            Self::Picker(..) => "Picker",
            Self::Context(_) => "Context actions",
            Self::Help { .. } => "Keyboard shortcuts",
            Self::Resize { .. } => "Resize split",
        }
    }
}

/// What a picker's choice does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Command(Cmd),
    Focus(Point),
    Layout(String),
    MoveTo { tab: u64, group: String },
    SplitInto { tab: u64, group: String, right: bool },
    UseGroup { group: String, role: Role },
    TreatAs { tab: u64, role: Role },
    HideArea(String),
    Reveal(u64),
    Open(Item),
    Project(String, Id),
    Workspace(String),
    SplitDirection { tab: u64, stacked: bool },
    AddView { tab: u64, item: Item, stacked: bool },
}

/// A focusable place: a group, its selected tab and a view of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub group: String,
    pub tab: Option<u64>,
    pub view: usize,
}

/// What the event loop does for the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Quit,
    /// Retry one workspace now, or every one.
    Reconnect(Option<usize>),
    /// Record the chosen glyph set in the client settings.
    SaveGlyphs(GlyphSet),
    /// Write the client state.
    Persist,
}

/// What a screen cell holds for the mouse, recorded while drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab {
        group: String,
        tab: u64,
    },
    Content {
        group: String,
    },
    View {
        group: String,
        tab: u64,
        view: usize,
    },
    NavRow {
        group: String,
        key: Key,
    },
    AttentionRow {
        group: String,
        index: usize,
    },
    Divider(Divider),
    Menu(Row),
    Picker(usize),
    Context(Cmd),
    /// Inside an overlay, on nothing that acts.
    Overlay,
    /// The status line's buttons.
    Commands,
    Palette,
}

/// A mouse drag in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    Tab { tab: u64, moved: bool },
    Divider(Divider),
}

/// Where a dragged tab would go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drop {
    Move(String),
    Split { group: String, right: bool },
}

pub struct App {
    pub workspaces: Vec<Workspace>,
    pub nav: Navigator,
    pub panel: Panel,
    pub glyphs: Glyphs,
    pub(super) overrides: BTreeMap<String, String>,
    pub overlay: Option<Overlay>,
    pub menu: Option<Menu>,
    pub stats: Stats,
    pub color: bool,
    pub now: Instant,
    /// A message for the status line, such as a settings problem.
    pub notice: Option<String>,
    /// The navigator's content width at the last draw.
    pub(super) width: usize,
    pub layouts: Layouts,
    pub live: Live,
    pub panels: Panels,
    /// The focused group.
    pub focus: String,
    pub(super) previous: Option<Point>,
    /// Areas hidden for space.
    pub(super) auto: BTreeSet<String>,
    pub arranged: Arranged,
    /// The panels' area at the last draw.
    pub(super) area: Rect,
    pub(super) hits: Vec<(Rect, Hit)>,
    pub drag: Option<Drag>,
    pub(super) drop: Option<Drop>,
    click: Option<(Instant, u16, u16)>,
    pub recent: Vec<Cmd>,
    pub(super) dirty: bool,
}

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// A plain key, for tests and `--keys`.
pub fn plain(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

impl App {
    pub fn new(
        workspaces: Vec<Workspace>,
        set: GlyphSet,
        overrides: BTreeMap<String, String>,
        glyph_check: bool,
    ) -> Self {
        let (glyphs, warnings) = Glyphs::new(set, &overrides);
        let index = GlyphSet::ALL.iter().position(|candidate| *candidate == set).unwrap_or(0);
        let layouts = Layouts::built_in();
        let live = Live::new(&layouts.default_layout, layouts.layouts[&layouts.default_layout].clone());
        let mut app = Self {
            workspaces,
            nav: Navigator::default(),
            panel: Panel::default(),
            glyphs,
            overrides,
            overlay: glyph_check.then_some(Overlay::GlyphCheck { choice: index, first: true }),
            menu: None,
            stats: Stats::default(),
            color: std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty()),
            now: Instant::now(),
            notice: (!warnings.is_empty()).then(|| warnings.join("; ")),
            width: 40,
            layouts,
            live,
            panels: Panels::default(),
            focus: String::new(),
            previous: None,
            auto: BTreeSet::new(),
            arranged: Arranged::default(),
            area: Rect::default(),
            hits: Vec::new(),
            drag: None,
            drop: None,
            click: None,
            recent: Vec::new(),
            dirty: false,
        };
        app.fresh();
        app
    }

    /// The layout's default arrangement: Projects and Attention open, Focus
    /// mode as configured, Projects focused.
    fn fresh(&mut self) {
        self.nav.focus_mode = self.layouts.focus_mode;
        self.ensure_fixed();
        self.focus = self.home_group();
    }

    /// The group holding Projects, or the first group.
    fn home_group(&self) -> String {
        self.panels
            .find(&Resource::Projects)
            .and_then(|(tab, _)| self.panels.tab(tab))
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
                    Err(error) => self.notice = Some(format!("the saved arrangement was reset: {error}")),
                }
            }
            live.hidden = state.hidden_areas.iter().filter(|id| live.node(id).is_some()).cloned().collect();
            live.splits = state.splits;
        }
        self.live = live;
        self.apply_disclosure(&state.navigator);
        self.recent = state.recent.iter().filter_map(|id| Cmd::by_id(id)).collect();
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
        self.nav.collapsed_workspaces = disclosure.collapsed_workspaces.iter().cloned().collect();
        self.nav.expanded_projects = disclosure
            .expanded_projects
            .iter()
            .filter_map(|(workspace, project)| Some((workspace.clone(), id(project)?)))
            .collect();
        self.nav.collapsed_sections = disclosure
            .collapsed_sections
            .iter()
            .filter_map(|(workspace, project, section)| {
                Some((workspace.clone(), id(project)?, Section::parse(section)?))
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
            splits: self.live.splits,
            panels: self.panels.clone(),
            focus: Some(self.focus.clone()),
            navigator: Disclosure {
                focus_mode: Some(nav.focus_mode),
                active: nav
                    .active
                    .as_ref()
                    .map(|(workspace, project)| (workspace.clone(), project.as_str().to_string())),
                collapsed_workspaces: nav.collapsed_workspaces.iter().cloned().collect(),
                expanded_projects: nav
                    .expanded_projects
                    .iter()
                    .map(|(workspace, project)| (workspace.clone(), project.as_str().to_string()))
                    .collect(),
                collapsed_sections: nav
                    .collapsed_sections
                    .iter()
                    .map(|(workspace, project, section)| {
                        (workspace.clone(), project.as_str().to_string(), section.label().to_string())
                    })
                    .collect(),
            },
            recent: self.recent.iter().map(|cmd| cmd.meta().id.to_string()).collect(),
        }
    }

    /// Applies one connection update.
    pub fn apply(&mut self, message: Message) {
        if let Some(workspace) = self.workspaces.get_mut(message.workspace) {
            workspace.apply(message.update, self.now);
        }
    }

    pub fn set_glyphs(&mut self, set: GlyphSet) {
        let (glyphs, warnings) = Glyphs::new(set, &self.overrides);
        self.glyphs = glyphs;
        if !warnings.is_empty() {
            self.notice = Some(warnings.join("; "));
        }
    }

    pub(super) fn look(&self) -> Look<'_> {
        Look { glyphs: &self.glyphs, color: self.color, now: self.now }
    }

    pub fn workspace(&self, name: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|workspace| workspace.name == name)
    }

    pub fn filter(&self) -> Filter {
        Filter {
            focus_mode: self.nav.focus_mode,
            active: self.nav.active.as_ref().map(|(workspace, project)| ProjectRef {
                workspace: workspace.clone(),
                project: project.as_str().to_string(),
            }),
        }
    }

    /// The selected tab of a group as Focus mode shows it.
    pub fn selected_tab(&self, group: &str) -> Option<&Tab> {
        self.panels.selected(group, &self.filter()).and_then(|id| self.panels.tab(id))
    }

    /// The focused group, tab and view.
    pub fn point(&self) -> Point {
        let tab = self.selected_tab(&self.focus);
        Point { group: self.focus.clone(), tab: tab.map(|tab| tab.id), view: tab.map_or(0, |tab| tab.focused) }
    }

    /// The resource of the focused view.
    pub fn focused_resource(&self) -> Option<&Resource> {
        self.selected_tab(&self.focus).and_then(Tab::focused_view)
    }

    /// Focuses a point, remembering the one before; a group in an area the
    /// user hid is shown again.
    pub fn set_focus(&mut self, point: Point) {
        let current = self.point();
        if current != point {
            self.previous = Some(current);
        }
        let filter = self.filter();
        if let Some(id) = point.tab {
            self.panels.select(&point.group, &filter, id);
            if let Some(tab) = self.panels.tab_mut(id) {
                tab.focused = point.view.min(tab.views.len().saturating_sub(1));
            }
        }
        if let Some(area) = self.live.area_of(&point.group) {
            self.live.hidden.remove(&area);
        }
        let live = &self.live;
        let hidden: BTreeSet<String> =
            live.hidden.iter().filter(|id| !live.contains(id, &point.group)).cloned().collect();
        self.live.hidden = hidden;
        self.focus = point.group;
        self.dirty = true;
        self.rearrange();
    }

    /// Focuses a group at its selected tab and that tab's last view.
    pub fn focus_group(&mut self, group: &str) {
        let tab = self.selected_tab(group);
        let point =
            Point { group: group.to_string(), tab: tab.map(|tab| tab.id), view: tab.map_or(0, |tab| tab.focused) };
        self.set_focus(point);
    }

    /// Lays the groups out again in the last drawn area.
    pub(super) fn rearrange(&mut self) {
        if self.area.width == 0 {
            return;
        }
        let mut auto = std::mem::take(&mut self.auto);
        self.arranged = self.live.arrange(self.area, &self.focus, &mut auto);
        self.auto = auto;
    }

    /// The rects of a tab's views inside `inner`.
    pub fn view_rects(tab: &Tab, inner: Rect) -> Vec<Rect> {
        let constraints = vec![Constraint::Fill(1); tab.views.len().max(1)];
        let layout = if tab.stacked { Layout::vertical(constraints) } else { Layout::horizontal(constraints) };
        layout.split(inner).to_vec()
    }

    /// Every focusable point on screen, with its rect: each view of a
    /// composite with several, else the group.
    fn points_on_screen(&self) -> Vec<(Point, Rect)> {
        let mut points = Vec::new();
        for (group, rect) in &self.arranged.groups {
            let tab = self.selected_tab(group);
            match tab {
                Some(tab) if tab.views.len() > 1 => {
                    let inner = Rect {
                        x: rect.x + 1,
                        y: rect.y + 1,
                        width: rect.width.saturating_sub(2),
                        height: rect.height.saturating_sub(2),
                    };
                    for (view, area) in Self::view_rects(tab, inner).into_iter().enumerate() {
                        points.push((Point { group: group.clone(), tab: Some(tab.id), view }, area));
                    }
                }
                _ => points.push((
                    Point { group: group.clone(), tab: tab.map(|tab| tab.id), view: tab.map_or(0, |tab| tab.focused) },
                    *rect,
                )),
            }
        }
        points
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
        let view = self.panels.tab(tabs[next]).map_or(0, |tab| tab.focused);
        self.set_focus(Point { group: self.focus.clone(), tab: Some(tabs[next]), view });
    }

    /// What a tab is routed by.
    fn request_parts(&self, tab: &Tab) -> (Role, Option<String>, Option<String>, Option<String>) {
        let workspace = tab.views.first().and_then(Resource::workspace).map(str::to_string);
        let project = tab.home.as_ref().and_then(|home| {
            let id = Id::new(&home.project).ok()?;
            Some(self.workspace(&home.workspace)?.project_name(&id))
        });
        let profile = match tab.views.first() {
            Some(Resource::Session { workspace, session }) => self.workspace(workspace).and_then(|workspace| {
                let row = workspace.row("session", &Id::new(session).ok()?)?;
                let profile = Id::new(field(row, "profileId")?).ok()?;
                field(workspace.row("profile", &profile)?, "name").map(str::to_string)
            }),
            _ => None,
        };
        (tab.role, workspace, project, profile)
    }

    /// The group a tab routes to now, ignoring where it is.
    pub(super) fn route_tab(&mut self, tab: &Tab, remembered: Option<&str>) -> String {
        let (role, workspace, project, profile) = self.request_parts(tab);
        let request =
            Request { role, workspace: workspace.as_deref(), project: project.as_deref(), profile: profile.as_deref() };
        let (group, notice) = self.live.route(&request, None, remembered);
        if notice.is_some() {
            self.notice = notice;
        }
        group
    }

    /// Ordinary open: reveal the resource's panel where it is, or open one
    /// where routing puts it, and focus it.
    pub fn open_resource(&mut self, resource: Resource, role: Role, home: Option<ProjectRef>, explicit: Option<&str>) {
        if let Some((id, view)) = self.panels.find(&resource) {
            let group = self.panels.tab(id).map(|tab| tab.group.clone()).unwrap_or_default();
            self.set_focus(Point { group, tab: Some(id), view });
            return;
        }
        let probe = Tab {
            id: 0,
            group: String::new(),
            role,
            home: home.clone(),
            across: false,
            views: vec![resource.clone()],
            stacked: false,
            focused: 0,
        };
        let remembered =
            if self.layouts.remember_placement { self.panels.placement.get(&resource.key()).cloned() } else { None };
        let group = match explicit {
            Some(group) if self.live.is_group(group) => group.to_string(),
            _ => self.route_tab(&probe, remembered.as_deref()),
        };
        let id = self.panels.open(&group, role, home, resource);
        if explicit.is_some() && self.layouts.remember_placement {
            self.panels.remember(id);
        }
        self.set_focus(Point { group, tab: Some(id), view: 0 });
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
            Item::File { workspace, path } => {
                let resource = Resource::File { workspace: workspace.clone(), path: path.clone() };
                let home = self
                    .panels
                    .find(&resource)
                    .and_then(|(tab, _)| self.panels.tab(tab))
                    .and_then(|tab| tab.home.clone());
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
            let root = Id::new(field(repo, "rootId")?).ok()?;
            field(space.row("root", &root)?, "displayPath").map(str::to_string)
        });
        match root {
            Some(root) => format!("{}/{path}", root.trim_end_matches(['/', '\\'])),
            None => path.to_string(),
        }
    }

    /// Opens an item's panel; true when it could.
    pub fn open_item(&mut self, item: &Item) -> bool {
        match self.openable(item) {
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
        self.panels.move_tab(tab, group, self.layouts.remember_placement);
        let view = self.panels.tab(tab).map_or(0, |tab| tab.focused);
        self.set_focus(Point { group: group.to_string(), tab: Some(tab), view });
        self.tidy(&from);
    }

    /// Splits a group and moves a tab into the new group.
    pub fn split_into(&mut self, tab: u64, group: &str, right: bool) {
        let Some(from) = self.panels.tab(tab).map(|tab| tab.group.clone()) else { return };
        let new = self.live.split(group, right);
        self.panels.move_tab(tab, &new, self.layouts.remember_placement);
        let view = self.panels.tab(tab).map_or(0, |tab| tab.focused);
        self.set_focus(Point { group: new, tab: Some(tab), view });
        self.tidy(&from);
    }

    /// Removes a split group left with no tabs.
    fn tidy(&mut self, group: &str) {
        if group != self.focus
            && !self.panels.tabs.iter().any(|tab| tab.group == group)
            && self.live.remove_split(group)
        {
            self.rearrange();
        }
    }

    /// Closes the focused view of a tab; sessions keep running.
    pub fn close_view(&mut self, tab: u64, whole: bool) {
        let Some(found) = self.panels.tab(tab).cloned() else { return };
        if whole {
            self.panels.close_tab(tab);
        } else {
            self.panels.close_view(tab, found.focused);
        }
        let group = found.group;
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
    /// forgotten, every tab routed by its role. Nothing opens or ends.
    pub fn switch_layout(&mut self, name: &str) {
        let Some(def) = self.layouts.layouts.get(name).cloned() else { return };
        let focused_tab = self.point().tab;
        self.live = Live::new(name, def);
        self.auto.clear();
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
        self.previous = None;
        self.notice = Some(format!("Layout: {}", self.live.def.label));
        self.dirty = true;
        self.rearrange();
    }

    /// The divider beside the focused group in a direction: its far edge
    /// (right or bottom) when it has one, else its near edge.
    pub(super) fn edge(&self, row: bool) -> Option<Divider> {
        let rect = self.arranged.rect(&self.focus)?;
        let touches = |divider: &Divider, far: bool| {
            if divider.row != row {
                return false;
            }
            let d = divider.rect;
            if row {
                let at = if far { rect.right().saturating_sub(1) == d.x } else { rect.x == d.x + 1 };
                at && rect.y >= d.y && rect.bottom() <= d.bottom()
            } else {
                let at = if far { rect.bottom().saturating_sub(1) == d.y } else { rect.y == d.y + 1 };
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

    /// When the progressive menu's hints are due, if not shown yet.
    pub fn wake_at(&self) -> Option<Instant> {
        self.menu.as_ref().and_then(Menu::wake_at).filter(|at| *at > self.now)
    }

    fn remember_recent(&mut self, cmd: Cmd) {
        self.recent.retain(|recent| *recent != cmd);
        self.recent.insert(0, cmd);
        self.recent.truncate(8);
    }

    /// Runs a command if its target still checks out; otherwise says why,
    /// never falling back to another target.
    pub fn invoke(&mut self, cmd: Cmd, target: Target) -> Vec<Effect> {
        if let Err(reason) = self.check(cmd, &target) {
            self.notice = Some(format!("{}: {reason}", cmd.meta().label));
            return Vec::new();
        }
        if !matches!(cmd, Cmd::Palette | Cmd::ContextActions) {
            self.remember_recent(cmd);
            self.dirty = true;
        }
        self.run(cmd, target)
    }

    /// Handles a key; what needs I/O comes back as effects.
    pub fn key(&mut self, key: KeyEvent) -> Vec<Effect> {
        if key.kind == KeyEventKind::Release {
            return Vec::new();
        }
        let mut effects = self.key_inner(key);
        if std::mem::take(&mut self.dirty) {
            effects.push(Effect::Persist);
        }
        effects
    }

    fn key_inner(&mut self, key: KeyEvent) -> Vec<Effect> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('q') {
            return vec![Effect::Quit];
        }
        if let Some(mut menu) = self.menu {
            return self.menu_key(&mut menu, key);
        }
        if ctrl && key.code == KeyCode::Char('k') {
            if !matches!(self.overlay, Some(Overlay::GlyphCheck { first: true, .. })) {
                self.close_overlay();
            }
            self.menu = Some(Menu::Pending { since: self.now });
            return Vec::new();
        }
        if let Some(overlay) = self.overlay.take() {
            return self.overlay_key(overlay, key);
        }
        if let Some(cmd) = Cmd::bound_to(&key) {
            let target = self.capture();
            return self.invoke(cmd, target);
        }
        if ctrl && matches!(key.code, KeyCode::Char(']' | '5')) {
            // Ctrl+] detaches only standalone `scry attach`; here it is a
            // terminal's input, and terminal panels arrive in Phase 03.
            return Vec::new();
        }
        if key.code == KeyCode::Esc {
            self.notice = None;
            return Vec::new();
        }
        match self.focused_resource().cloned() {
            Some(Resource::Projects) => self.navigator_key(key.code),
            Some(Resource::Attention) => self.attention_key(key.code),
            _ => {}
        }
        Vec::new()
    }

    fn close_overlay(&mut self) {
        if let Some(Overlay::Resize { .. }) = self.overlay {
            self.dirty = true;
        }
        self.overlay = None;
    }

    fn menu_key(&mut self, menu: &mut Menu, key: KeyEvent) -> Vec<Effect> {
        let outcome = menu.key(key);
        self.menu = Some(*menu);
        match outcome {
            Outcome::Stay => {}
            Outcome::Close => self.menu = None,
            Outcome::Invalid(feedback) => self.notice = Some(feedback),
            Outcome::Run(cmd) => {
                let target = self.capture();
                if let Err(reason) = self.check(cmd, &target) {
                    // Stays in the menu, with the reason.
                    self.notice = Some(format!("{}: {reason}", cmd.meta().label));
                    return Vec::new();
                }
                self.menu = None;
                return self.invoke(cmd, target);
            }
            Outcome::Focus(direction) => {
                self.menu = None;
                self.focus_toward(direction);
            }
            Outcome::Cycle(forward) => {
                self.menu = None;
                self.cycle_group(forward);
            }
            Outcome::Search(category) => {
                self.menu = None;
                let target = self.capture();
                self.open_palette(target, category);
            }
            Outcome::Context => {
                self.menu = None;
                let target = self.capture();
                self.open_context(target, None);
            }
            Outcome::PassThrough => {
                self.menu = None;
                self.notice = Some(match self.focused_resource() {
                    Some(Resource::Session { .. }) => {
                        "Ctrl+K Ctrl+K sends a literal Ctrl+K once terminal panels arrive in Phase 03".into()
                    }
                    _ => "Ctrl+K Ctrl+K sends a literal Ctrl+K to a focused terminal; none has focus".into(),
                });
            }
        }
        Vec::new()
    }

    fn overlay_key(&mut self, overlay: Overlay, key: KeyEvent) -> Vec<Effect> {
        match overlay {
            Overlay::About => {
                if !matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
                    self.overlay = Some(Overlay::About);
                }
                Vec::new()
            }
            Overlay::Help { top } => {
                let top = match key.code {
                    KeyCode::Esc | KeyCode::Enter => return Vec::new(),
                    KeyCode::Up => top.saturating_sub(1),
                    KeyCode::Down => top + 1,
                    KeyCode::PageUp => top.saturating_sub(10),
                    KeyCode::PageDown => top + 10,
                    KeyCode::Home => 0,
                    _ => top,
                };
                self.overlay = Some(Overlay::Help { top });
                Vec::new()
            }
            Overlay::GlyphCheck { choice, first } => {
                let last = GlyphSet::ALL.len() - 1;
                let choice = match key.code {
                    KeyCode::Up => choice.saturating_sub(1),
                    KeyCode::Down => (choice + 1).min(last),
                    KeyCode::Char(c @ '1'..='3') => usize::from(u8::try_from(c).expect("an ASCII digit") - b'1'),
                    KeyCode::Enter => {
                        let set = GlyphSet::ALL[choice];
                        self.set_glyphs(set);
                        return vec![Effect::SaveGlyphs(set)];
                    }
                    KeyCode::Esc => {
                        // Answering the first check, even by keeping the default, records it.
                        return if first { vec![Effect::SaveGlyphs(self.glyphs.set())] } else { Vec::new() };
                    }
                    _ => choice,
                };
                self.overlay = Some(Overlay::GlyphCheck { choice, first });
                Vec::new()
            }
            Overlay::Resize { before } => {
                match key.code {
                    KeyCode::Esc => {
                        self.live.def = *before;
                        self.rearrange();
                        return Vec::new();
                    }
                    KeyCode::Enter => {
                        self.dirty = true;
                        return Vec::new();
                    }
                    KeyCode::Left => self.nudge(true, -2),
                    KeyCode::Right => self.nudge(true, 2),
                    KeyCode::Up => self.nudge(false, -1),
                    KeyCode::Down => self.nudge(false, 1),
                    _ => {}
                }
                // Saved when the resize ends.
                self.dirty = false;
                self.overlay = Some(Overlay::Resize { before });
                Vec::new()
            }
            Overlay::Context(mut menu) => {
                match key.code {
                    KeyCode::Esc => return Vec::new(),
                    KeyCode::Up => menu.step(-1),
                    KeyCode::Down => menu.step(1),
                    KeyCode::Enter => {
                        if let Some(cmd) = menu.commands.get(menu.selected).copied() {
                            if let Err(reason) = self.check(cmd, &menu.target) {
                                self.notice = Some(format!("{}: {reason}", cmd.meta().label));
                            } else {
                                return self.invoke(cmd, menu.target);
                            }
                        }
                    }
                    _ => {}
                }
                self.overlay = Some(Overlay::Context(menu));
                Vec::new()
            }
            Overlay::Picker(mut picker, target) => {
                match key.code {
                    KeyCode::Esc => return Vec::new(),
                    KeyCode::Up => picker.step(-1),
                    KeyCode::Down => picker.step(1),
                    KeyCode::PageUp => picker.step(-10),
                    KeyCode::PageDown => picker.step(10),
                    KeyCode::Backspace => picker.backspace(),
                    KeyCode::Enter => return self.choose(*picker, target),
                    KeyCode::Char(c) if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                        picker.push(c);
                    }
                    _ => {}
                }
                self.overlay = Some(Overlay::Picker(picker, target));
                Vec::new()
            }
        }
    }

    /// Carries out the picker's current choice; an unavailable one keeps
    /// the picker open with its reason.
    fn choose(&mut self, picker: Picker<Pick>, target: Target) -> Vec<Effect> {
        let Some(choice) = picker.current() else {
            self.overlay = Some(Overlay::Picker(Box::new(picker), target));
            return Vec::new();
        };
        if let Some(reason) = &choice.disabled {
            self.notice = Some(format!("{}: {reason}", choice.label));
            self.overlay = Some(Overlay::Picker(Box::new(picker), target));
            return Vec::new();
        }
        let pick = choice.value.clone();
        self.pick(pick, target)
    }

    fn navigator_key(&mut self, code: KeyCode) {
        let entries = self.nav.entries(&self.workspaces, self.look(), self.width);
        match code {
            KeyCode::Up => self.nav.step(&entries, -1),
            KeyCode::Down => self.nav.step(&entries, 1),
            KeyCode::PageUp => self.nav.step(&entries, -10),
            KeyCode::PageDown => self.nav.step(&entries, 10),
            KeyCode::Home => self.nav.step(&entries, isize::MIN),
            KeyCode::End => self.nav.step(&entries, isize::MAX),
            KeyCode::Right => self.nav.expand(),
            KeyCode::Left => self.nav.collapse(),
            KeyCode::Enter => self.navigator_enter(),
            _ => return,
        }
        if matches!(code, KeyCode::Right | KeyCode::Left | KeyCode::Enter) {
            self.dirty = true;
        }
    }

    /// Enter on a navigator row: open a session or changed file, otherwise
    /// toggle or activate.
    fn navigator_enter(&mut self) {
        let item = self.nav.selected.as_ref().map_or(Item::None, nav_item);
        match (&self.nav.selected, &item) {
            (Some(Key::Session(..) | Key::Change(..)), _) => {
                self.open_item(&item);
            }
            (Some(Key::Root(..)), _) => self.notice = Some("Folders open with file actions in Phase 03".into()),
            _ => self.nav.enter(),
        }
    }

    fn attention_key(&mut self, code: KeyCode) {
        let items = attention::items(&self.workspaces);
        match code {
            KeyCode::Up => self.panel.step(&items, -1),
            KeyCode::Down => self.panel.step(&items, 1),
            KeyCode::Enter => {
                if let Some(item) = self.panel.current(&items).cloned() {
                    self.open_attention(&item);
                }
            }
            _ => {}
        }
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

    /// The first item needing input.
    pub fn next_input(&self) -> Option<attention::Item> {
        attention::items(&self.workspaces).into_iter().find(|item| item.need == Need::Input)
    }

    /// The topmost recorded hit at a cell.
    pub fn hit_at(&self, x: u16, y: u16) -> Option<Hit> {
        self.hits.iter().rev().find(|(rect, _)| rect.contains((x, y).into())).map(|(_, hit)| hit.clone())
    }

    /// Where a tab dropped at a cell would go: a group's right or bottom
    /// quarter splits it; elsewhere the tab moves into it.
    pub fn drop_at(&self, tab: u64, x: u16, y: u16) -> Option<Drop> {
        let (group, rect) = self.arranged.groups.iter().find(|(_, rect)| rect.contains((x, y).into()))?;
        let from = self.panels.tab(tab)?.group.clone();
        if x >= rect.x + rect.width * 3 / 4 {
            Some(Drop::Split { group: group.clone(), right: true })
        } else if y >= rect.y + rect.height * 3 / 4 {
            Some(Drop::Split { group: group.clone(), right: false })
        } else if *group == from {
            None
        } else {
            Some(Drop::Move(group.clone()))
        }
    }

    /// Handles a mouse event.
    pub fn mouse(&mut self, event: MouseEvent) -> Vec<Effect> {
        let mut effects = self.mouse_inner(event);
        if std::mem::take(&mut self.dirty) {
            effects.push(Effect::Persist);
        }
        effects
    }

    fn mouse_inner(&mut self, event: MouseEvent) -> Vec<Effect> {
        let (x, y) = (event.column, event.row);
        let hit = self.hit_at(x, y);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let double = self.click.is_some_and(|(at, cx, cy)| {
                    (cx, cy) == (x, y) && self.now.saturating_duration_since(at) <= DOUBLE_CLICK
                });
                self.click = Some((self.now, x, y));
                self.left_click(hit, double)
            }
            MouseEventKind::Down(MouseButton::Right) => {
                self.menu = None;
                self.right_click(hit, x, y);
                Vec::new()
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                match self.drag.clone() {
                    Some(Drag::Tab { tab, .. }) => {
                        self.drag = Some(Drag::Tab { tab, moved: true });
                        self.drop = self.drop_at(tab, x, y);
                    }
                    Some(Drag::Divider(divider)) => {
                        let at = if divider.row { x } else { y };
                        self.live.resize(&divider, (at + 1).saturating_sub(divider.start));
                        self.rearrange();
                    }
                    None => {}
                }
                Vec::new()
            }
            MouseEventKind::Up(MouseButton::Left) => {
                match self.drag.take() {
                    Some(Drag::Tab { tab, moved: true }) => match self.drop.take() {
                        Some(Drop::Move(group)) => self.move_tab(tab, &group),
                        Some(Drop::Split { group, right }) => self.split_into(tab, &group, right),
                        None => {}
                    },
                    Some(Drag::Divider(_)) => self.dirty = true,
                    _ => {}
                }
                self.drop = None;
                Vec::new()
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let delta = if event.kind == MouseEventKind::ScrollUp { -3 } else { 3 };
                self.scroll(hit, delta);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn left_click(&mut self, hit: Option<Hit>, double: bool) -> Vec<Effect> {
        if let Some(menu) = self.menu {
            self.menu = None;
            return match hit {
                Some(Hit::Menu(Row::Category(index))) => {
                    self.menu = Some(Menu::Category { category: super::commands::Category::ALL[index], selected: 0 });
                    Vec::new()
                }
                Some(Hit::Menu(Row::Command(cmd))) => {
                    let mut menu = menu;
                    self.menu_key(&mut menu, plain(KeyCode::Char(cmd.meta().key)))
                }
                _ => Vec::new(),
            };
        }
        if let Some(overlay) = self.overlay.take() {
            return match (overlay, hit) {
                (Overlay::Picker(mut picker, target), Some(Hit::Picker(n))) => {
                    picker.select(n);
                    self.choose(*picker, target)
                }
                (Overlay::Context(menu), Some(Hit::Context(cmd))) => self.invoke(cmd, menu.target),
                (overlay @ (Overlay::Resize { .. } | Overlay::GlyphCheck { first: true, .. }), _)
                | (overlay, Some(Hit::Overlay | Hit::Picker(_) | Hit::Context(_))) => {
                    self.overlay = Some(overlay);
                    Vec::new()
                }
                _ => Vec::new(),
            };
        }
        match hit {
            Some(Hit::Commands) => self.menu = Some(Menu::Root { selected: 0 }),
            Some(Hit::Palette) => {
                let target = self.capture();
                self.open_palette(target, None);
            }
            Some(Hit::Tab { group, tab }) => {
                let view = self.panels.tab(tab).map_or(0, |tab| tab.focused);
                self.set_focus(Point { group, tab: Some(tab), view });
                self.drag = Some(Drag::Tab { tab, moved: false });
            }
            Some(Hit::Divider(divider)) => self.drag = Some(Drag::Divider(divider)),
            Some(Hit::View { group, tab, view }) => self.set_focus(Point { group, tab: Some(tab), view }),
            Some(Hit::Content { group }) => self.focus_group(&group),
            Some(Hit::NavRow { group, key }) => {
                self.focus_group(&group);
                self.nav.select(key);
                if double {
                    self.navigator_enter();
                }
            }
            Some(Hit::AttentionRow { group, index }) => {
                self.focus_group(&group);
                let items = attention::items(&self.workspaces);
                self.panel.choose(&items, index);
                if double && let Some(item) = items.get(index) {
                    self.open_attention(&item.clone());
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Right-click: context actions for what is under the pointer, without
    /// moving focus or the selection.
    fn right_click(&mut self, hit: Option<Hit>, x: u16, y: u16) {
        let target = match hit {
            Some(Hit::NavRow { group, key }) => {
                let item = nav_item(&key);
                let tab =
                    self.openable(&item).and_then(|(resource, ..)| self.panels.find(&resource)).map(|(tab, _)| tab);
                Target { item, tab, group: Some(group) }
            }
            Some(Hit::AttentionRow { group, index }) => {
                let Some(item) = attention::items(&self.workspaces).get(index).cloned() else { return };
                let Some(workspace) = self.workspaces.get(item.workspace) else { return };
                let item = Item::Session {
                    workspace: workspace.name.clone(),
                    project: workspace.project_of(&item.session),
                    session: item.session,
                };
                let tab =
                    self.openable(&item).and_then(|(resource, ..)| self.panels.find(&resource)).map(|(tab, _)| tab);
                Target { item, tab, group: Some(group) }
            }
            Some(Hit::Tab { group, tab }) => self.tab_target(tab, None, group),
            Some(Hit::View { group, tab, view }) => self.tab_target(tab, Some(view), group),
            Some(Hit::Content { group }) => match self.selected_tab(&group).map(|tab| tab.id) {
                Some(tab) => self.tab_target(tab, None, group),
                None => Target { item: Item::None, tab: None, group: Some(group) },
            },
            _ => return,
        };
        self.open_context(target, Some((x, y)));
    }

    /// The target of a tab, or one of its views.
    pub fn tab_target(&self, tab: u64, view: Option<usize>, group: String) -> Target {
        let resource = self.panels.tab(tab).and_then(|found| match view {
            Some(view) => found.views.get(view),
            None => found.focused_view(),
        });
        let item = match resource {
            Some(Resource::Session { workspace, session }) => match Id::new(session) {
                Ok(session) => Item::Session {
                    workspace: workspace.clone(),
                    project: self.workspace(workspace).and_then(|space| space.project_of(&session)),
                    session,
                },
                Err(_) => Item::None,
            },
            Some(Resource::File { workspace, path }) => Item::File { workspace: workspace.clone(), path: path.clone() },
            _ => Item::None,
        };
        Target { item, tab: Some(tab), group: Some(group) }
    }

    fn scroll(&mut self, hit: Option<Hit>, delta: isize) {
        match (&mut self.overlay, hit) {
            (Some(Overlay::Picker(picker, _)), _) => picker.step(delta),
            (Some(Overlay::Help { top }), _) => *top = top.saturating_add_signed(delta),
            (None, Some(Hit::NavRow { .. })) => {
                let entries = self.nav.entries(&self.workspaces, self.look(), self.width);
                self.nav.step(&entries, delta);
            }
            (None, Some(Hit::AttentionRow { .. })) => {
                let items = attention::items(&self.workspaces);
                self.panel.step(&items, delta.signum());
            }
            _ => {}
        }
    }
}

/// The item a navigator row stands for.
pub fn nav_item(key: &Key) -> Item {
    match key {
        Key::Empty => Item::None,
        Key::Workspace(workspace) | Key::Note(workspace, None, _) => Item::Workspace(workspace.clone()),
        Key::Project(workspace, project)
        | Key::Section(workspace, project, _)
        | Key::Note(workspace, Some(project), _)
        | Key::Repository(workspace, project, _) => Item::Project(workspace.clone(), project.clone()),
        Key::Session(workspace, project, session) => {
            Item::Session { workspace: workspace.clone(), project: Some(project.clone()), session: session.clone() }
        }
        Key::Change(workspace, project, repository, path) => Item::Change {
            workspace: workspace.clone(),
            project: project.clone(),
            repository: repository.clone(),
            path: path.clone(),
        },
        Key::Root(workspace, project, root) => {
            Item::Root { workspace: workspace.clone(), project: project.clone(), root: root.clone() }
        }
    }
}

#[cfg(test)]
mod tests;
