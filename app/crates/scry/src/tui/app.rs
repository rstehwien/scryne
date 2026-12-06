//! The TUI's model and update: workspaces, the navigator, the attention
//! panel, the active layout with its groups and tabs, focus, and the
//! command overlays. Keys, mouse events and connection updates change it;
//! [`super::screen`] draws it. Whatever needs I/O comes back as an
//! [`Effect`] for the event loop, so everything here is testable with a
//! `TestBackend`.
//!
//! Keys reach, in order: the progressive menu while it is open; Ctrl+K; an
//! open overlay; a focused running terminal, which takes every other key,
//! Ctrl+C, Ctrl+Q and Ctrl+] included; Ctrl+Q; the registry's direct
//! bindings; then the focused panel's own keys (arrows and Enter in
//! Projects and Attention).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use scryne_protocol::types::Id;

use scryne_protocol::types::{Location, Size};

use super::about::Stats;
use super::attention::{self, Panel};
use super::commands::{Cmd, Item, Target};
use super::document::{DocKey, Document, Presentation};
use super::docview::{DocSettings, Pending};
use super::editing::{Ask, Comment};
use super::glyphs::{GlyphSet, Glyphs};
use super::host::Action;
use super::layout::{Arranged, Definition, Divider, Layouts, Live, Request, Role};
use super::link::Command;
use super::menus::{ContextMenu, Direction, Menu, Outcome, Row};
use super::model::{Link, Message, Term as TermEvent, Update, Workspace, field};
use super::navigator::{Key, Look, Navigator, Section};
use super::palette::Picker;
use super::panels::{Filter, Panels, ProjectRef, Resource, Tab};
use super::persist::{Disclosure, State};
use super::render::Job;
use super::scripted::Script;
use super::summary::Need;
use super::terminal::{self, Attach, Term};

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
    /// Text to copy by hand, selected, when no clipboard took it.
    Copy {
        text: String,
        reason: String,
    },
    /// A host action that asks first, such as opening a program.
    Confirm {
        message: String,
        action: Action,
    },
    /// Review changes: base, draft and server texts, scrolled to `top`.
    Review {
        key: DocKey,
        top: usize,
    },
    /// The comment surface, typing into the document.
    Comment(Box<Comment>),
    /// A question, such as closing an unsaved draft.
    Ask(Box<Ask>),
    /// A scripted scenario's dialog.
    Scripted(Box<Script>),
    /// New file here's name prompt.
    Prompt(Box<super::newfile::Prompt>),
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
            Self::Copy { .. } => "Copy",
            Self::Confirm { .. } => "Confirm",
            Self::Review { .. } => "Review changes",
            Self::Comment(comment) if comment.reply => "Reply",
            Self::Comment(_) => "Add comment here",
            Self::Ask(_) => "Question",
            Self::Scripted(_) => "Scripted scenario",
            Self::Prompt(_) => "New file here",
        }
    }
}

/// What a picker's choice does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Command(Cmd),
    Focus(Point),
    Layout(String),
    MoveTo {
        tab: u64,
        group: String,
    },
    SplitInto {
        tab: u64,
        group: String,
        right: bool,
    },
    UseGroup {
        group: String,
        role: Role,
    },
    HideArea(String),
    Reveal(u64),
    Open(Item),
    Project(String, Id),
    Workspace(String),
    /// Context actions for an item, such as a folder in the file finder.
    Context(Item),
    Copy {
        text: String,
        local: bool,
        what: String,
    },
    /// Start a session with a profile.
    Create(Box<Creation>),
    /// Walk through a scripted scenario.
    Scripted(super::scripted::Scenario),
    /// Compare a document against another Git target.
    DiffTarget {
        workspace: String,
        path: String,
        target: super::document::DiffTarget,
    },
}

/// A session to start: where, with which profile, and how it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Creation {
    pub workspace: String,
    pub profile: scryne_protocol::types::Id,
    pub label: String,
    pub project: Option<Id>,
    pub cwd: Location,
    pub folder: String,
    pub role: Role,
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
    /// Ask a workspace's connection worker for something.
    Link(usize, Command),
    /// Copy, open or reveal on this machine.
    Host(Action),
    /// Render off the input path.
    Render(Box<Job>),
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
    /// A segment of a document view's Source, Preview and Diff control.
    Presentation {
        group: String,
        tab: u64,
        view: usize,
        presentation: Presentation,
    },
    Menu(Row),
    Picker(usize),
    Context(Cmd),
    /// Inside an overlay, on nothing that acts.
    Overlay,
    /// The status line's buttons.
    Commands,
    Palette,
    /// A dialog's choice button, by its key; `\n` is Enter, `\u{1b}` Escape.
    Choice(char),
    /// A row of a document: a Preview row, or a Source line with the
    /// screen column its first shown cell is at and the cells scrolled off.
    Doc {
        tab: u64,
        view: usize,
        row: usize,
        source: Option<(u16, usize)>,
    },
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
    /// Where the mouse pointer was last reported, for hover.
    pub(super) pointer: Option<(u16, u16)>,
    pub recent: Vec<Cmd>,
    pub(super) dirty: bool,
    /// Terminals of open session views, by workspace name and session ID.
    pub terms: BTreeMap<(String, String), Term>,
    /// The terminal whose focus the daemon was told of.
    pub(super) reported_focus: Option<(String, String)>,
    /// A deliberate resize happened: fit visible terminals after drawing.
    pub fit_pending: bool,
    /// Sessions asked for and not started yet, by request number.
    pub(super) creating: BTreeMap<u64, (String, Role, Option<ProjectRef>)>,
    pub(super) next_request: u64,
    /// Where the focused terminal's cursor is, from the last draw.
    pub(super) cursor: Option<(u16, u16)>,
    /// Open documents, one per file per workspace.
    pub docs: BTreeMap<DocKey, Document>,
    pub documents: DocSettings,
    /// The terminal's graphics, detected before the event loop starts.
    pub picker: ratatui_image::picker::Picker,
    /// File and diff reads asked for and not answered, by request number.
    pub(super) reads: BTreeMap<u64, Pending>,
    /// The file finder while it is open.
    pub(super) finder: Option<super::browse::Finder>,
    /// New files whose folder is being checked, by request number.
    pub(super) probes: BTreeMap<u64, super::newfile::Draft>,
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
            pointer: None,
            recent: Vec::new(),
            dirty: false,
            terms: BTreeMap::new(),
            reported_focus: None,
            fit_pending: false,
            creating: BTreeMap::new(),
            next_request: 0,
            cursor: None,
            docs: BTreeMap::new(),
            documents: DocSettings::default(),
            picker: ratatui_image::picker::Picker::halfblocks(),
            reads: BTreeMap::new(),
            finder: None,
            probes: BTreeMap::new(),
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
        // A tab holds one view; a tab split by an earlier version opens as one tab per view.
        self.panels.one_view_per_tab();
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
        let Some(name) = self.workspaces.get(message.workspace).map(|workspace| workspace.name.clone()) else {
            return;
        };
        match message.update {
            Update::Terminal { session, event } => self.terminal_event(&name, session.as_str(), event),
            Update::Created { request, outcome } => self.created(request, outcome),
            Update::Notice(text) => self.notice = Some(format!("{name}: {text}")),
            Update::Read { request, outcome } => self.read_done(request, outcome),
            Update::Diff { request, outcome } => self.diff_done(request, outcome),
            Update::File { file, news } => self.file_news(&name, &file, &news),
            Update::Saved { operation, outcome } => self.save_done(&name, &operation, outcome),
            Update::Earlier { operation, outcome, kept } => self.earlier(&name, &operation, outcome, kept),
            Update::Names { request, outcome } => self.names_done(request, outcome),
            Update::Probed { request, outcome } => self.probed(request, outcome),
            update => {
                let link = matches!(update, Update::Link(_));
                self.workspaces[message.workspace].apply(update, self.now);
                if link && self.workspaces[message.workspace].link != Link::Connected {
                    self.connection_lost(&name);
                }
            }
        }
    }

    /// A workspace's connection went: its attachments went with it.
    fn connection_lost(&mut self, name: &str) {
        for ((workspace, _), term) in &mut self.terms {
            if workspace == name && !matches!(term.attach, Attach::Ended) {
                term.attach = Attach::None;
                term.asked = None;
                term.fetching = None;
                if term.replica.is_some() {
                    term.stale = Some("the workspace is not connected".into());
                }
            }
        }
        if self.reported_focus.as_ref().is_some_and(|(workspace, _)| workspace == name) {
            self.reported_focus = None;
        }
        self.documents_lost(name);
        self.saves_lost(name);
        let lost: Vec<u64> = self
            .creating
            .iter()
            .filter(|(_, (workspace, ..))| workspace == name)
            .map(|(request, _)| *request)
            .collect();
        for request in lost {
            self.creating.remove(&request);
            self.notice = Some(format!(
                "{name} went away while an agent or shell was starting; look in Projects before starting another"
            ));
        }
    }

    fn terminal_event(&mut self, workspace: &str, session: &str, event: TermEvent) {
        let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) else { return };
        match event {
            TermEvent::Attached { limitations, .. } => {
                term.limitations = limitations;
                if term.attach == Attach::None {
                    term.attach = Attach::Requested;
                }
            }
            TermEvent::Checkpoint(replica) => {
                term.replica = Some(*replica);
                term.attach = Attach::Ready;
                term.stale = None;
                term.renewed();
            }
            TermEvent::Output(updates) => {
                if let Some(replica) = &mut term.replica {
                    for update in &updates {
                        if let Err(broken) = replica.apply(update) {
                            // The worker attaches again for a new checkpoint.
                            term.stale = Some(broken.to_string());
                            term.attach = Attach::None;
                            break;
                        }
                    }
                }
            }
            TermEvent::Reset(reason) => {
                term.stale = Some(reason);
                term.attach = Attach::Requested;
            }
            TermEvent::Ended => {
                term.attach = Attach::Ended;
                term.stale = None;
            }
            TermEvent::Failed(reason) => {
                self.notice = Some(format!(
                    "{}: {reason}",
                    self.view_label(&Resource::Session {
                        workspace: workspace.to_string(),
                        session: session.to_string(),
                    })
                ));
                if let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) {
                    term.attach = Attach::Failed(reason);
                }
            }
            TermEvent::Notice(text) => self.notice = Some(text),
            TermEvent::History { from, rows, base } => {
                term.fetching = None;
                for (index, row) in (from..).zip(rows) {
                    term.older.insert(index, row);
                }
                term.floor = term.floor.max(base);
            }
            TermEvent::Occupied(size) => {
                term.asked = None;
                term.desired = Some(size);
                self.notice = Some(format!(
                    "Another client has control, so the terminal stays its size; {}×{} applies when you type here, or Ctrl+K a c takes control",
                    size.cols, size.rows
                ));
            }
            TermEvent::ResizeFailed(reason) => {
                term.asked = None;
                self.notice = Some(reason);
            }
        }
    }

    /// A session asked for started, or did not.
    fn created(&mut self, request: u64, outcome: Result<scryne_protocol::types::Id, String>) {
        let Some((workspace, role, home)) = self.creating.remove(&request) else { return };
        match outcome {
            Ok(session) => {
                let resource = Resource::Session { workspace, session: session.as_str().to_string() };
                self.open_resource(resource, role, home, None);
                self.notice = Some("Started".into());
            }
            Err(reason) => {
                let kind = if role == Role::Agent { "agent" } else { "shell" };
                self.notice = Some(format!("Starting the {kind} failed: {reason}"));
            }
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

    /// Every focusable point on screen, with its rect: each group at its
    /// selected tab.
    fn points_on_screen(&self) -> Vec<(Point, Rect)> {
        self.arranged
            .groups
            .iter()
            .map(|(group, rect)| {
                let tab = self.selected_tab(group);
                let point =
                    Point { group: group.clone(), tab: tab.map(|tab| tab.id), view: tab.map_or(0, |tab| tab.focused) };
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
            temporary: false,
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
            Item::Entry { workspace, project, root, segments, folder: false } => {
                let path = super::browse::host_path(self.workspace(workspace)?.row("root", root)?, segments)?;
                Some((Resource::File { workspace: workspace.clone(), path }, Role::Document, home(workspace, project)))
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
            let root = space.row("root", &Id::new(field(repo, "rootId")?).ok()?)?;
            Some((field(root, "displayPath")?.to_string(), super::places::separator(root)))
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
        let view = self.panels.tab(tab).map_or(0, |tab| tab.focused);
        self.set_focus(Point { group: group.to_string(), tab: Some(tab), view });
        self.tidy(&from);
    }

    /// Splits a group and moves a tab into the new group.
    pub fn split_into(&mut self, tab: u64, group: &str, right: bool) {
        let Some(from) = self.panels.tab(tab).map(|tab| tab.group.clone()) else { return };
        self.keep(tab);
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

    /// When the next thing is due: the progressive menu's hints, or a
    /// Following file refresh.
    pub fn wake_at(&self) -> Option<Instant> {
        let hints = self.menu.as_ref().and_then(Menu::wake_at);
        let refresh = self.refresh_due();
        [hints, refresh].into_iter().flatten().filter(|at| *at > self.now).min()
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
        if ctrl && key.code == KeyCode::Char('q') && self.keys_to_terminal().is_none() {
            return self.quit();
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
        if let Some((index, workspace, session)) = self.keys_to_terminal() {
            return self.terminal_key(index, &workspace, &session, key);
        }
        // A session not running here keeps its history keys.
        if let Some(Resource::Session { workspace, session }) = self.focused_resource().cloned()
            && self.history_key(&workspace, &session, &key)
        {
            return Vec::new();
        }
        if let Some(cmd) = Cmd::bound_to(&key) {
            let target = self.capture();
            return self.invoke(cmd, target);
        }
        if ctrl && matches!(key.code, KeyCode::Char(']' | '5')) {
            // Ctrl+] detaches only standalone `scry attach`; here it is a
            // running terminal's input, and nothing else's.
            return Vec::new();
        }
        if key.code == KeyCode::Esc {
            self.notice = None;
            return Vec::new();
        }
        match self.focused_resource().cloned() {
            Some(Resource::Projects) => self.navigator_key(key.code),
            Some(Resource::Attention) => self.attention_key(key.code),
            Some(Resource::File { workspace, path }) => return self.document_key(&(workspace, path), key),
            Some(Resource::Session { .. }) if key.modifiers.difference(KeyModifiers::SHIFT).is_empty() => {
                self.notice = Some("It is not running here, so keys are not sent to it".into());
            }
            _ => {}
        }
        Vec::new()
    }

    /// The focused view's running terminal, which takes the keys: the
    /// workspace's index and name and the session. None while a menu or an
    /// overlay owns the keys.
    pub fn keys_to_terminal(&self) -> Option<(usize, String, String)> {
        if self.overlay.is_some() || self.menu.is_some() {
            return None;
        }
        let Some(Resource::Session { workspace, session }) = self.focused_resource() else { return None };
        let index = self.workspaces.iter().position(|space| space.name == *workspace)?;
        let space = &self.workspaces[index];
        let row = space.row("session", &Id::new(session).ok()?)?;
        let term = self.terms.get(&(workspace.clone(), session.clone()))?;
        let attached = matches!(term.attach, Attach::Requested | Attach::Ready);
        (space.live() && attached && field(row, "state") == Some("running"))
            .then(|| (index, workspace.clone(), session.clone()))
    }

    /// A terminal view's history keys; true when the key was one. Shift+PageUp
    /// enters the history view and Shift+PageDown scrolls back down. In the
    /// history view, PageUp/PageDown, the arrows and Ctrl+Home/End scroll
    /// and Escape returns to the live screen; any other key returns to it
    /// too, and is not used here, so it goes on to the program.
    fn history_key(&mut self, workspace: &str, session: &str, key: &KeyEvent) -> bool {
        let resource = Resource::Session { workspace: workspace.to_string(), session: session.to_string() };
        let height = self.pane(&resource).map_or(10, |rect| rect.height);
        let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) else { return false };
        let page = i64::from(height.saturating_sub(1).max(1));
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let delta = match key.code {
            KeyCode::PageUp if shift || term.history => -page,
            KeyCode::PageDown if shift || term.history => page,
            KeyCode::Up if term.history => -1,
            KeyCode::Down if term.history => 1,
            KeyCode::Home if ctrl && term.history => i64::MIN,
            KeyCode::End if ctrl && term.history => i64::MAX,
            KeyCode::Esc if term.history => {
                term.follow();
                return true;
            }
            _ => {
                if term.history {
                    term.follow();
                }
                return false;
            }
        };
        if delta < 0 {
            term.history = true;
        }
        term.scroll(delta, height);
        true
    }

    /// The Scroll history command: the session's view goes into its
    /// history view, where it stands, and takes focus.
    pub fn enter_history(&mut self, workspace: &str, session: &str) {
        let resource = Resource::Session { workspace: workspace.to_string(), session: session.to_string() };
        if let Some((tab, view)) = self.panels.find(&resource) {
            let group = self.panels.tab(tab).map(|tab| tab.group.clone()).unwrap_or_default();
            self.set_focus(Point { group, tab: Some(tab), view });
        }
        if let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) {
            term.history = true;
        }
    }

    /// A key for a running terminal: history scrolling, or the program's input.
    fn terminal_key(&mut self, index: usize, workspace: &str, session: &str, key: KeyEvent) -> Vec<Effect> {
        if self.history_key(workspace, session, &key) {
            return Vec::new();
        }
        let modes = self
            .terms
            .get(&(workspace.to_string(), session.to_string()))
            .and_then(|term| term.replica.as_ref())
            .map_or_else(terminal::default_modes, |replica| replica.screen.modes.clone());
        match terminal::encode_key(&key, &modes) {
            Some(bytes) => self.send_input(index, workspace, session, bytes),
            None => Vec::new(),
        }
    }

    /// Input for a session's program. A refused resize kept for it rides
    /// along, to apply once this client holds control.
    pub fn send_input(&mut self, index: usize, workspace: &str, session: &str, bytes: Vec<u8>) -> Vec<Effect> {
        let resource = Resource::Session { workspace: workspace.to_string(), session: session.to_string() };
        let pane = self.pane_size(&resource);
        let Ok(id) = Id::new(session) else { return Vec::new() };
        let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) else { return Vec::new() };
        term.follow();
        let fit = term.desired.take().and(pane).filter(|pane| Some(*pane) != term.size());
        if fit.is_some() {
            term.asked = fit;
        }
        vec![Effect::Link(index, Command::Input { session: id, bytes, fit })]
    }

    /// Pasted text: the focused terminal's, as one paste; a picker's query.
    pub fn paste(&mut self, text: &str) -> Vec<Effect> {
        if let Some(Overlay::Picker(picker, _)) = &mut self.overlay {
            for c in text.chars().filter(|c| !c.is_control()) {
                picker.push(c);
            }
            self.switch_palette();
            self.find_typed();
            return Vec::new();
        }
        if let Some(Overlay::Prompt(prompt)) = &mut self.overlay {
            prompt.name.extend(text.chars().filter(|c| !c.is_control()));
            prompt.reason = None;
            return Vec::new();
        }
        if self.paste_document(text) {
            return Vec::new();
        }
        let Some((index, workspace, session)) = self.keys_to_terminal() else {
            self.notice = Some("Nothing focused takes a paste".into());
            return Vec::new();
        };
        let modes = self
            .terms
            .get(&(workspace.clone(), session.clone()))
            .and_then(|term| term.replica.as_ref())
            .map_or_else(terminal::default_modes, |replica| replica.screen.modes.clone());
        self.send_input(index, &workspace, &session, terminal::encode_paste(text, &modes))
    }

    /// The terminal window was resized: a deliberate resize, so the
    /// terminals shown fit their views after the next draw.
    pub fn resized(&mut self) {
        self.fit_pending = true;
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
                if let Some((index, workspace, session)) = self.keys_to_terminal() {
                    return self.send_input(index, &workspace, &session, vec![terminal::CTRL_K]);
                }
                self.notice =
                    Some("Ctrl+K Ctrl+K sends a literal Ctrl+K to a focused running terminal; none has focus".into());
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
                        // A deliberate resize: terminals fit their new views.
                        self.fit_pending = true;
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
            Overlay::Copy { text, reason } => {
                if !matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
                    self.overlay = Some(Overlay::Copy { text, reason });
                }
                Vec::new()
            }
            Overlay::Review { key: doc, top } => self.review_key(doc, top, key.code),
            Overlay::Comment(comment) => self.comment_key(*comment, key),
            Overlay::Ask(ask) => self.ask_key(*ask, key.code),
            Overlay::Scripted(script) => self.scripted_key(*script, key.code),
            Overlay::Prompt(prompt) => self.prompt_key(*prompt, key),
            Overlay::Confirm { message, action } => match key.code {
                KeyCode::Enter | KeyCode::Char('y') => vec![Effect::Host(action)],
                KeyCode::Esc | KeyCode::Char('n') => Vec::new(),
                _ => {
                    self.overlay = Some(Overlay::Confirm { message, action });
                    Vec::new()
                }
            },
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
                self.switch_palette();
                self.find_typed();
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
            KeyCode::Right => {
                self.nav.expand();
                self.folder_opened();
            }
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
            (Some(Key::Session(..) | Key::Change(..) | Key::File(..)), _) => {
                self.open_item(&item);
            }
            (Some(Key::Listing(..)), _) => {}
            _ => {
                self.nav.enter();
                self.folder_opened();
            }
        }
    }

    /// The selected root or folder was just expanded, or not: expanded, it
    /// is listed again, so expanding shows what is there now.
    fn folder_opened(&mut self) {
        let Some((workspace, project, root, segments)) = self.nav.selected.as_ref().and_then(Key::folder) else {
            return;
        };
        if self.nav.folder_expanded(workspace, project, root, segments) {
            let (workspace, root, segments) = (workspace.to_string(), root.clone(), segments.to_vec());
            self.relist(&workspace, &root, &segments);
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
        self.pointer = Some((x, y));
        let hit = self.hit_at(x, y);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left)
                if self.overlay.is_none()
                    && self.menu.is_none()
                    && let Some(Hit::Doc { tab, view, row, source }) = hit.clone() =>
            {
                let column = source.map(|(start, scrolled)| usize::from(x.saturating_sub(start)) + scrolled);
                self.document_click(tab, view, row, column);
                Vec::new()
            }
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
                    Some(Drag::Divider(_)) => {
                        self.dirty = true;
                        // A deliberate resize: terminals fit their new views.
                        self.fit_pending = true;
                    }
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
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
                if let Some((key, rect)) = self.terminal_at(hit) {
                    let delta = if event.kind == MouseEventKind::ScrollLeft { -4 } else { 4 };
                    if let Some(term) = self.terms.get_mut(&key) {
                        term.pan(delta, rect.width);
                    }
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn left_click(&mut self, hit: Option<Hit>, double: bool) -> Vec<Effect> {
        if let Some(menu) = self.menu {
            self.menu = None;
            return match hit {
                Some(Hit::Menu(Row::Palette)) => {
                    let target = self.capture();
                    self.open_palette(target, None);
                    Vec::new()
                }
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
                (Overlay::Context(menu), Some(Hit::Context(cmd))) => {
                    if let Err(reason) = self.check(cmd, &menu.target) {
                        // Refused: the menu stays, its reason beside the entry.
                        self.notice = Some(format!("{}: {reason}", cmd.meta().label));
                        self.overlay = Some(Overlay::Context(menu));
                        return Vec::new();
                    }
                    self.invoke(cmd, menu.target)
                }
                (overlay, Some(Hit::Choice(key))) => {
                    let code = match key {
                        '\n' => KeyCode::Enter,
                        '\u{1b}' => KeyCode::Esc,
                        key => KeyCode::Char(key),
                    };
                    self.overlay_key(overlay, plain(code))
                }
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
                    // A double-click opens a file to keep.
                    if let Some(tab) =
                        self.point().tab.filter(|_| matches!(self.focused_resource(), Some(Resource::File { .. })))
                    {
                        self.keep(tab);
                    }
                }
            }
            Some(Hit::Presentation { group, tab, view, presentation }) => {
                self.set_focus(Point { group, tab: Some(tab), view });
                match self.switch_unavailable(tab, presentation) {
                    Some(reason) => self.notice = Some(format!("{}: {reason}", presentation.label())),
                    None => self.present(tab, view, presentation),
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

    /// Right-click: selects the row or block under the pointer, as a click
    /// would, then opens context actions for it, so they act on what was
    /// clicked. Elsewhere, context actions for the tab or group.
    fn right_click(&mut self, hit: Option<Hit>, x: u16, y: u16) {
        let target = match hit {
            Some(Hit::NavRow { group, key }) => {
                self.focus_group(&group);
                self.nav.select(key.clone());
                let item = nav_item(&key);
                let tab =
                    self.openable(&item).and_then(|(resource, ..)| self.panels.find(&resource)).map(|(tab, _)| tab);
                Target { item, tab, group: Some(group) }
            }
            Some(Hit::AttentionRow { group, index }) => {
                let items = attention::items(&self.workspaces);
                let Some(item) = items.get(index).cloned() else { return };
                self.focus_group(&group);
                self.panel.choose(&items, index);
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
            Some(Hit::Doc { tab, view, row, source }) => {
                let column = source.map(|(start, scrolled)| usize::from(x.saturating_sub(start)) + scrolled);
                self.document_click(tab, view, row, column);
                let group = self.panels.tab(tab).map(|found| found.group.clone()).unwrap_or_default();
                self.tab_target(tab, Some(view), group)
            }
            Some(Hit::Tab { group, tab }) => self.tab_target(tab, None, group),
            Some(Hit::View { group, tab, view } | Hit::Presentation { tab, view, group, .. }) => {
                self.tab_target(tab, Some(view), group)
            }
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
            (None, hit @ Some(Hit::View { .. } | Hit::Content { .. } | Hit::Doc { .. } | Hit::Presentation { .. })) => {
                if let Some(key) = self.document_at(hit.clone()) {
                    self.scroll_document(&key, delta);
                } else if let Some((key, rect)) = self.terminal_at(hit)
                    && let Some(term) = self.terms.get_mut(&key)
                {
                    // Wheel-up enters the history view; wheel-down past its
                    // end leaves it.
                    if delta < 0 {
                        term.history = true;
                    }
                    term.scroll(i64::try_from(delta).unwrap_or_default(), rect.height);
                    if delta > 0 && term.top.is_none() {
                        term.history = false;
                    }
                }
            }
            _ => {}
        }
    }

    /// The terminal under the pointer and its view: scrolling it moves no focus.
    fn terminal_at(&self, hit: Option<Hit>) -> Option<((String, String), Rect)> {
        let resource = match hit? {
            Hit::View { tab, view, .. } => self.panels.tab(tab)?.views.get(view)?.clone(),
            Hit::Content { group } => self.selected_tab(&group)?.focused_view()?.clone(),
            _ => return None,
        };
        let rect = self.pane(&resource)?;
        match resource {
            Resource::Session { workspace, session } => Some(((workspace, session), rect)),
            _ => None,
        }
    }

    /// The session views on screen now, with the body each one's terminal
    /// has, as last laid out.
    pub fn shown_terminals(&self) -> Vec<(Resource, Rect)> {
        let mut shown = Vec::new();
        for (group, rect) in &self.arranged.groups {
            let Some(tab) = self.selected_tab(group) else { continue };
            let body = Rect {
                x: rect.x + 1,
                y: rect.y + 1,
                width: rect.width.saturating_sub(2),
                height: rect.height.saturating_sub(2),
            };
            if let Some(view @ Resource::Session { .. }) = tab.focused_view()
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

    /// The terminal size a resource's view has room for.
    pub fn pane_size(&self, resource: &Resource) -> Option<Size> {
        self.pane(resource).and_then(|rect| Size::new(u32::from(rect.width), u32::from(rect.height)))
    }

    /// A resize of a shown terminal to its view, when its screen is another
    /// size and no resize to that size is in flight.
    pub fn fit(&mut self, workspace: &str, session: &str) -> Option<Effect> {
        let resource = Resource::Session { workspace: workspace.to_string(), session: session.to_string() };
        let size = self.pane_size(&resource)?;
        let index = self.workspaces.iter().position(|space| space.name == workspace)?;
        let id = Id::new(session).ok()?;
        let term = self.terms.get_mut(&(workspace.to_string(), session.to_string()))?;
        if term.attach != Attach::Ready || term.size() == Some(size) || term.asked == Some(size) {
            return None;
        }
        term.asked = Some(size);
        term.desired = None;
        Some(Effect::Link(index, Command::Resize { session: id, size }))
    }

    /// Brings connections in line with the views, after a draw: attaches
    /// session views of live workspaces, detaches closed ones, reports
    /// which terminal has focus, fits terminals after a deliberate resize
    /// and fetches history scrolled into. Nothing else resizes: focus,
    /// attaching, reconnecting, server sizes and automatic collapse never do.
    pub fn reconcile(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        let wanted: BTreeSet<(String, String)> = self
            .panels
            .tabs
            .iter()
            .flat_map(|tab| tab.views.iter())
            .filter_map(|view| match view {
                Resource::Session { workspace, session } => Some((workspace.clone(), session.clone())),
                _ => None,
            })
            .collect();
        let index_of = |workspaces: &[Workspace], name: &str| workspaces.iter().position(|space| space.name == name);
        let gone: Vec<(String, String)> = self.terms.keys().filter(|key| !wanted.contains(*key)).cloned().collect();
        for key in gone {
            let Some(term) = self.terms.remove(&key) else { continue };
            if self.reported_focus.as_ref() == Some(&key) {
                self.reported_focus = None;
            }
            if matches!(term.attach, Attach::Requested | Attach::Ready)
                && let Some(index) = index_of(&self.workspaces, &key.0)
                && let Ok(id) = Id::new(&key.1)
            {
                effects.push(Effect::Link(index, Command::Detach(id)));
            }
        }
        for key in wanted {
            let Some(index) = index_of(&self.workspaces, &key.0) else { continue };
            let Ok(id) = Id::new(&key.1) else { continue };
            let space = &self.workspaces[index];
            if !space.live() || space.row("session", &id).is_none() {
                continue;
            }
            let term = self.terms.entry(key).or_default();
            if term.attach == Attach::None {
                term.attach = Attach::Requested;
                effects.push(Effect::Link(index, Command::Attach(id)));
            }
        }
        let focused = match self.focused_resource() {
            Some(Resource::Session { workspace, session }) => Some((workspace.clone(), session.clone())),
            _ => None,
        }
        .filter(|key| self.terms.get(key).is_some_and(|term| term.attach == Attach::Ready));
        if focused != self.reported_focus {
            for (key, now) in [(self.reported_focus.clone(), false), (focused.clone(), true)] {
                if let Some((workspace, session)) = key
                    && let Some(index) = index_of(&self.workspaces, &workspace)
                    && let Ok(id) = Id::new(&session)
                {
                    effects.push(Effect::Link(index, Command::Focus { session: id, focused: now }));
                }
            }
            self.reported_focus = focused;
        }
        let shown = self.shown_terminals();
        if std::mem::take(&mut self.fit_pending) {
            for (resource, _) in &shown {
                if let Resource::Session { workspace, session } = resource
                    && let Some(effect) = self.fit(workspace, session)
                {
                    effects.push(effect);
                }
            }
        }
        for (resource, body) in &shown {
            let Resource::Session { workspace, session } = resource else { continue };
            let Some(index) = index_of(&self.workspaces, workspace) else { continue };
            let Ok(id) = Id::new(session) else { continue };
            let Some(term) = self.terms.get_mut(&(workspace.clone(), session.clone())) else { continue };
            if term.attach != Attach::Ready {
                continue;
            }
            if let Some((from, limit)) = term.wanted(body.height) {
                term.fetching = Some(from);
                effects.push(Effect::Link(index, Command::Scrollback { session: id, from, limit }));
            }
        }
        self.reconcile_documents(&mut effects);
        self.reconcile_saves(&mut effects);
        self.reconcile_files(&mut effects);
        effects
    }

    /// What became of a host action.
    pub fn hosted(&mut self, outcome: super::host::Outcome) {
        match outcome {
            super::host::Outcome::Done(text) | super::host::Outcome::Failed(text) => self.notice = Some(text),
            super::host::Outcome::Dialog { text, reason } => self.overlay = Some(Overlay::Copy { text, reason }),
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
        Key::Folder(workspace, project, root, segments) | Key::File(workspace, project, root, segments) => {
            Item::Entry {
                workspace: workspace.clone(),
                project: project.clone(),
                root: root.clone(),
                segments: segments.clone(),
                folder: matches!(key, Key::Folder(..)),
            }
        }
        // The note under a folder stands for the folder: New file here works there.
        Key::Listing(workspace, project, root, segments) if segments.is_empty() => {
            Item::Root { workspace: workspace.clone(), project: project.clone(), root: root.clone() }
        }
        Key::Listing(workspace, project, root, segments) => Item::Entry {
            workspace: workspace.clone(),
            project: project.clone(),
            root: root.clone(),
            segments: segments.clone(),
            folder: true,
        },
    }
}

#[cfg(test)]
mod tests;
