//! Projects panel: each project's row, its sessions, then a lazy,
//! virtualized file tree per item (a place). It follows the global
//! [`Projects`] and [`Sessions`]: an item that goes drops the listings and
//! watches no other place needs.
//!
//! Why not Kit's `Tree`/`TreeState`: it takes the whole item tree up front,
//! treats "has children" as "is a folder" (an unlisted directory would need a
//! fake child), clears the selection on every `set_items`, and rebuilds by
//! cloning; it also has no Home/End/PageUp/PageDown or "left goes to parent".
//! Lazy listing, watcher refreshes that keep selection and scroll, and
//! `reveal` are all easier over our own model: an arena of listed nodes
//! ([`model::TreeModel`]) flattened to visible rows and drawn with GPUI's
//! `uniform_list`, which only lays out the rows on screen.
//!
//! Directory listings run on the background executor. Each listed directory
//! is watched ([`watch::DirWatcher`]); changes re-list only those
//! directories and merge the result, so expansion, selection, and scroll
//! position survive.
//!
//! Every repository under a project's folders is tracked, listed or not: a
//! bounded search ([`discover`]) finds them when a folder joins and on
//! every full sweep, and a listing notices those directly inside a listed
//! directory, such as submodules, which the search does not enter. Each tracked repository gets a bounded `git status` in
//! the background ([`git`]) for subtle name colors and its row's values. A
//! listed repository's status re-runs (debounced) when a file in it is
//! written and when its watched `index` or `HEAD` changes; any tracked
//! repository's when a poll of its Git directory sees a change. A full
//! sweep re-runs the search and every status: every 60 s while the window
//! is focused, every 5 min while it is not, and on regaining focus when the
//! last is over 60 s old.

mod changes;
mod discover;
mod git;
pub mod indicator;
pub mod model;
mod row;
mod watch;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Selectable as _, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{ContextMenuExt as _, PopupMenu},
    scroll::ScrollableElement,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    Action, AnyElement, App, AppContext, ClickEvent, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, Global, Hsla, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, PathPromptOptions, Pixels, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, TestSupportExt, UniformListScrollHandle, WeakEntity,
    Window, div, point, prelude::FluentBuilder as _, px, transparent_black, uniform_list,
};
use serde::Deserialize;

pub use self::git::{Ahead, Count, Dot, Operation, RepoSummary};
use self::{
    changes::{ChangedExpansion, Node},
    discover::Discovered,
    git::GitState,
    indicator::Indicator,
    model::{PlaceId, PlaceSpec, PlaceholderKind, Row, RowKey, SavedPlace, TreeModel},
    row::Widths,
    watch::{Changes, DirWatcher},
};
use super::{EXPLORER_PANEL, PanelKind, ScrynePanel, inbox, tab};
use crate::{
    actions::{FocusInbox, NewProject, NewSession, NewTerminal, OpenFile, RemoveProject, ShowSession, ToggleFocusMode},
    sessions::{Sessions, TerminalSession, identity},
    workspace::{
        self, badges,
        projects::{ProjectId, Projects},
        quit::shown_label,
    },
};

/// The live Projects panels, for the file panels' Next and Previous file
/// (spec 007 R4): the first one answers.
#[derive(Default)]
struct OpenPanels(Vec<WeakEntity<ProjectsPanel>>);

impl Global for OpenPanels {}

/// What a session row shows that can change.
#[derive(Clone, PartialEq)]
struct Mark {
    label: SharedString,
    alive: bool,
    agent: bool,
    icon: identity::IconSource,
    badge: Option<badges::Badge>,
    style: badges::TitleStyle,
    /// The status as the tooltip words it.
    status: Option<String>,
}

/// Key context of the explorer; its bindings apply only while it has focus.
pub const KEY_CONTEXT: &str = "ScryneExplorer";

pub const ROW_HEIGHT: Pixels = px(24.);
const INDENT: Pixels = px(12.);
/// Horizontal inset of the rounded row highlight from the panel edges.
const ROW_INSET: Pixels = px(4.);
/// Left padding inside the row highlight, before indentation.
const ROW_PAD_LEFT: Pixels = px(3.);
const CHEVRON_WIDTH: Pixels = px(16.);
const ICON_SIZE: Pixels = px(15.);
/// Space between a row's parts.
const GAP: Pixels = px(4.);
const NAME_TEXT: Pixels = px(13.);
/// A repository row's branch, counts, operation and `slow`.
const BADGE_TEXT: Pixels = px(11.);
const DOT_SIZE: Pixels = px(6.);
/// How long watcher events are gathered before re-listing.
const WATCH_DEBOUNCE: Duration = Duration::from_millis(60);
/// How often the tracked repositories' Git directories are polled (spec R2.2).
const POLL_EVERY: Duration = Duration::from_secs(2);
/// How often a full sweep runs while the window is focused, and while it
/// is not (spec R2.4).
const SWEEP_FOCUSED: Duration = Duration::from_secs(60);
const SWEEP_UNFOCUSED: Duration = Duration::from_mins(5);
/// How often the changed-only view reads every status again while the
/// window is focused, so an edit shows within 5 s (spec 007 R1.3).
const CHANGED_READ_EVERY: Duration = Duration::from_secs(4);
/// How long one folder's search may take (spec R1.4).
const WALK_TIME: Duration = Duration::from_secs(2);

gpui_kit::actions!(
    scryne_explorer,
    [
        SelectPrev,
        SelectNext,
        SelectFirst,
        SelectLast,
        SelectPageUp,
        SelectPageDown,
        /// Expand the selected directory, or move to its first child.
        ExpandOrDescend,
        /// Collapse the selected directory, or move to its parent.
        CollapseOrAscend,
        /// Open the selected file, or toggle the selected directory.
        Activate,
        CollapseAll,
        Refresh,
    ]
);

/// What a directory row shows after its name (spec R3): a repository's
/// branch, `↑` and counts, operation, `slow` and dot; any other
/// directory's dot. Empty for a repository with nothing to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowBadges {
    pub branch: Option<String>,
    pub counts: Vec<(Count, String)>,
    /// The counts in words, for their tooltip.
    pub words: String,
    pub operation: Option<Operation>,
    pub slow: bool,
    pub dot: Option<Dot>,
}

/// What a directory row drew after its name in the last frame (for the
/// trial): the branch and whether it was shortened, the `↑` and counts
/// (none when the row was too narrow), the operation's label and colour,
/// and the dot's colour.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawnRow {
    pub branch: Option<(String, bool)>,
    pub counts: Vec<String>,
    pub operation: Option<(&'static str, Hsla)>,
    pub dot: Option<Hsla>,
}

/// Add folders (or files) to a project through the native picker.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne_explorer, no_json)]
pub struct AddItems {
    pub project: u64,
    pub folders: bool,
}

/// Edit a project's name in its row.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne_explorer, no_json)]
pub struct RenameProject {
    pub project: u64,
}

/// Take an item out of its project; its open files and sessions stay.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne_explorer, no_json)]
pub struct RemoveItem {
    pub project: u64,
    pub item: PathBuf,
}

/// Put `path` on the clipboard (spec 003 R2.6).
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne_explorer, no_json)]
pub struct CopyPath {
    pub path: PathBuf,
}

/// `path` relative to its item `root`; None for the item's own row.
pub fn relative_path(root: &Path, path: &Path) -> Option<PathBuf> {
    path.strip_prefix(root).ok().filter(|rel| !rel.as_os_str().is_empty()).map(Path::to_path_buf)
}

pub fn init(cx: &mut App) {
    let ctx = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", SelectPrev, ctx),
        KeyBinding::new("down", SelectNext, ctx),
        KeyBinding::new("home", SelectFirst, ctx),
        KeyBinding::new("end", SelectLast, ctx),
        KeyBinding::new("pageup", SelectPageUp, ctx),
        KeyBinding::new("pagedown", SelectPageDown, ctx),
        KeyBinding::new("right", ExpandOrDescend, ctx),
        KeyBinding::new("left", CollapseOrAscend, ctx),
        KeyBinding::new("enter", Activate, ctx),
        KeyBinding::new("space", Activate, ctx),
    ]);
}

pub struct ProjectsPanel {
    focus: FocusHandle,
    model: TreeModel,
    /// The visible rows, in order.
    rows: Vec<Row>,
    /// The selected row, by key: a path can show in several places, and a
    /// key outlives the rows built from it.
    selected: Option<RowKey>,
    /// Projects whose rows are collapsed (all start expanded).
    collapsed: HashSet<ProjectId>,
    /// Only the changed files show (spec 007 R2).
    changed_only: bool,
    /// Which directories the changed-only view shows open.
    changed_open: ChangedExpansion,
    /// The untracked directories the changed-only view shows, as last
    /// built: they and the directories below them list from disk.
    untracked: HashSet<(PlaceId, PathBuf)>,
    /// Ticks since one last read every status for the changed-only view
    /// (R1.3). Counted in ticks, so a read at another moment (turning the
    /// view on) does not push the next one past the limit.
    changed_ticks: u32,
    /// The projects this panel has shown, to notice a new one; `None`
    /// before the first sync.
    known_projects: Option<HashSet<ProjectId>>,
    /// Projects made while the changed-only view is on: they show in it,
    /// changes or not, until it goes off (spec 007 R2.3).
    new_in_view: HashSet<ProjectId>,
    /// What the layout saves of this panel, as last saved: a change asks
    /// the workspace to save again.
    view: serde_json::Value,
    /// The project whose name is being edited in its row.
    renaming: Option<Rename>,
    /// Each session's label and whether it runs, as last drawn, to redraw
    /// only when one changes.
    marks: HashMap<u64, Mark>,
    session_watch: HashMap<u64, Subscription>,
    scroll: UniformListScrollHandle,
    /// First listings of directories (the laziness measure).
    listings: usize,
    /// Re-listings caused by watcher events or Refresh.
    refreshes: usize,
    /// Listings (first or re-listings) whose results have not arrived yet.
    in_flight: usize,
    /// Target of a `reveal` still waiting for ancestor listings.
    pending_reveal: Option<(PlaceId, PathBuf)>,
    /// Rows the virtual list rendered in its last frame (instrumentation).
    rendered_rows: usize,
    /// What each directory row on screen drew after its name (instrumentation).
    #[cfg(feature = "trial")]
    drawn: std::cell::RefCell<HashMap<PathBuf, DrawnRow>>,
    watcher: Option<DirWatcher>,
    git: GitState,
    /// The repository holding each place's root, looked up once per root.
    root_repos: HashMap<PathBuf, Option<PathBuf>>,
    /// What the searches of the project folders found.
    discovered: Discovered,
    /// When the last full sweep started.
    last_sweep: Instant,
    window_active: bool,
    /// A poll of the Git directories is in flight.
    polling: bool,
    _tasks: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ProjectsPanel {
    /// An explorer over the global [`Projects`].
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        Self::with_view(HashSet::new(), Vec::new(), false, window, cx)
    }

    /// An explorer whose projects in `collapsed` start collapsed, whose
    /// places take `expansion`'s expanded directories, and that shows only
    /// changed files when `changed_only`.
    fn with_view(
        collapsed: HashSet<ProjectId>,
        expansion: Vec<SavedPlace>,
        changed_only: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let panel = cx.new(|cx| {
            let mut tasks = vec![Self::tick_loop(cx)];
            let watcher = match DirWatcher::new() {
                Ok((watcher, events)) => {
                    tasks.push(Self::watch_loop(events, cx));
                    Some(watcher)
                }
                Err(err) => {
                    eprintln!("explorer: file watching unavailable: {err}");
                    None
                }
            };
            let mut subscriptions = vec![
                cx.observe(&Sessions::global(cx), |this, _, cx| this.sync_sessions(cx)),
                cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                    this.window_active = window.is_window_active();
                    if this.window_active && this.last_sweep.elapsed() > SWEEP_FOCUSED {
                        this.sweep(cx);
                    }
                }),
            ];
            if let Some(projects) = Projects::global(cx) {
                subscriptions.push(cx.observe(&projects, |this, _, cx| this.sync_projects(cx)));
            }
            let mut this = Self {
                focus: cx.focus_handle(),
                model: TreeModel::new(),
                rows: Vec::new(),
                selected: None,
                collapsed,
                changed_only,
                changed_open: ChangedExpansion::default(),
                untracked: HashSet::new(),
                changed_ticks: 0,
                known_projects: None,
                new_in_view: HashSet::new(),
                view: serde_json::Value::Null,
                renaming: None,
                marks: HashMap::new(),
                session_watch: HashMap::new(),
                scroll: UniformListScrollHandle::new(),
                listings: 0,
                refreshes: 0,
                in_flight: 0,
                pending_reveal: None,
                rendered_rows: 0,
                #[cfg(feature = "trial")]
                drawn: std::cell::RefCell::default(),
                watcher,
                git: GitState::default(),
                root_repos: HashMap::new(),
                discovered: Discovered::default(),
                // The folders' first searches are the startup sweep.
                last_sweep: Instant::now(),
                window_active: window.is_window_active(),
                polling: false,
                _tasks: tasks,
                _subscriptions: subscriptions,
            };
            this.model.restore_expansion(expansion);
            this.sync_sessions(cx);
            this.sync_projects(cx);
            this.view = this.view_state();
            this
        });
        let open = &mut cx.default_global::<OpenPanels>().0;
        open.retain(|panel| panel.upgrade().is_some());
        open.push(panel.downgrade());
        panel
    }

    /// The changed file after `path` (before it when not `forward`) in its
    /// project, in the order the changed-only view lists them (spec 007
    /// R4.2). `None` at either end, or with no Projects panel open.
    pub fn changed_neighbour(path: &Path, forward: bool, cx: &App) -> Option<PathBuf> {
        let (previous, next) = Self::changed_neighbours(path, cx);
        if forward { next } else { previous }
    }

    /// Whether the file `path` has Git changes, as Projects marks them: a
    /// diff of it shows something. False with no Projects panel open.
    pub fn has_changes(path: &Path, cx: &App) -> bool {
        let panel = cx.try_global::<OpenPanels>().and_then(|panels| panels.0.iter().find_map(WeakEntity::upgrade));
        panel.is_some_and(|panel| panel.read(cx).git.status(path, false).is_some())
    }

    /// [`Self::changed_neighbour`] both ways, from one listing.
    pub fn changed_neighbours(path: &Path, cx: &App) -> (Option<PathBuf>, Option<PathBuf>) {
        let panel = cx.try_global::<OpenPanels>().and_then(|panels| panels.0.iter().find_map(WeakEntity::upgrade));
        let Some(panel) = panel else { return (None, None) };
        let files = panel.read(cx).changed_files_for(path);
        (changes::neighbour(&files, path, false), changes::neighbour(&files, path, true))
    }

    /// Rebuild after a restart. The projects come from `workspace.json`;
    /// the layout keeps which projects are collapsed and which directories
    /// are expanded (see [`Self::view_state`]). A saved directory that is
    /// gone is dropped.
    pub fn restore(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let collapsed = info
            .get("collapsed")
            .and_then(|v| v.as_array())
            .map(|ids| ids.iter().filter_map(|id| id.as_u64()).collect())
            .unwrap_or_default();
        let expansion = info
            .get("places")
            .and_then(|v| v.as_array())
            .map(|places| {
                places
                    .iter()
                    .filter_map(|place| {
                        let path = PathBuf::from(place.get("item")?.as_str()?);
                        let expanded = place
                            .get("expanded")?
                            .as_array()?
                            .iter()
                            .filter_map(|dir| dir.as_str().map(PathBuf::from))
                            .filter(|dir| *dir == path || dir.is_dir())
                            .collect();
                        Some(SavedPlace { owner: place.get("project")?.as_u64()?, path, expanded })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let changed_only = info.get("changed_only").and_then(|v| v.as_bool()).unwrap_or(false);
        Some(Self::with_view(collapsed, expansion, changed_only, window, cx))
    }

    /// What the layout saves: the collapsed projects, each folder item's
    /// expanded directories (its own path when it is expanded), and the
    /// Changed only toggle.
    /// Paths that are not UTF-8 are left out.
    fn view_state(&self) -> serde_json::Value {
        let mut collapsed: Vec<ProjectId> = self.collapsed.iter().copied().collect();
        collapsed.sort_unstable();
        let places: Vec<serde_json::Value> = self
            .model
            .expansion()
            .into_iter()
            .filter_map(|place| {
                let expanded: Vec<&str> = place.expanded.iter().filter_map(|dir| dir.to_str()).collect();
                Some(serde_json::json!({"project": place.owner, "item": place.path.to_str()?, "expanded": expanded}))
            })
            .collect();
        serde_json::json!({"collapsed": collapsed, "places": places, "changed_only": self.changed_only})
    }

    /// The items shown, in order.
    pub fn folders(&self) -> Vec<PathBuf> {
        self.model.places().iter().map(|place| place.path.clone()).collect()
    }

    /// Show every project's items: list new folders, and drop the
    /// listings, watches and Git state no place needs any more.
    pub(crate) fn sync_projects(&mut self, cx: &mut Context<Self>) {
        let Some(projects) = Projects::global(cx) else { return };
        let ids: HashSet<ProjectId> = projects.read(cx).projects().iter().map(|project| project.id).collect();
        if let Some(known) = &self.known_projects
            && self.changed_only
        {
            self.new_in_view.extend(ids.difference(known));
        }
        self.new_in_view.retain(|id| ids.contains(id));
        self.known_projects = Some(ids);
        let specs: Vec<PlaceSpec> = projects
            .read(cx)
            .projects()
            .iter()
            .flat_map(|project| {
                project.items.iter().map(|path| PlaceSpec {
                    owner: project.id,
                    path: path.clone(),
                    is_dir: path.is_dir(),
                })
            })
            .collect();
        self.set_places(&specs, cx);
    }

    /// Show `specs` as the top-level rows, opening and searching the new
    /// folders.
    fn set_places(&mut self, specs: &[PlaceSpec], cx: &mut Context<Self>) {
        for id in self.model.set_places(specs) {
            // The root is listed even when collapsed, so its changes and Git
            // status are followed; then each expanded directory.
            if let Some(root) = self.model.place(id).filter(|place| place.is_dir).map(|place| place.path.clone()) {
                // Also seed restored panels whose Changed only toggle is on.
                self.changed_open.set_open(id, &root, false, self.model.is_expanded(id, &root));
                self.open_dir(id, &root, cx);
                self.walk(root, cx);
            }
            for dir in self.model.expanded_dirs(id) {
                self.open_dir(id, &dir, cx);
            }
        }
        // A reveal waiting on a listing in a place that just went would
        // otherwise wait for good.
        if self.pending_reveal.as_ref().is_some_and(|(place, _)| self.model.place(*place).is_none()) {
            self.pending_reveal = None;
        }
        if matches!(self.selected, Some(RowKey::Node(..))) && self.selected_node().is_none() {
            self.selected = None;
        }
        self.sync(cx);
        self.rebuild_rows(cx);
        cx.notify();
    }

    /// Follow the sessions: watch each for a new label or an exit, and
    /// list the ones that came or went.
    fn sync_sessions(&mut self, cx: &mut Context<Self>) {
        let sessions = Sessions::global(cx).read(cx).all();
        let ids: HashSet<u64> = sessions.iter().map(|session| session.read(cx).id).collect();
        self.git.set_session_dirs(sessions.iter().filter_map(|session| session.read(cx).spec.cwd.clone()).collect());
        self.session_watch.retain(|id, _| ids.contains(id));
        self.marks.retain(|id, _| ids.contains(id));
        for session in sessions {
            let id = session.read(cx).id;
            if self.session_watch.contains_key(&id) {
                continue;
            }
            self.marks.insert(id, Self::mark(&session, cx));
            let watch = cx.observe(&session, move |this, session, cx| {
                let mark = Self::mark(&session, cx);
                if this.marks.get(&id) != Some(&mark) {
                    // An agent sorts ahead of the terminals.
                    let order_changed = this.marks.get(&id).is_some_and(|old| old.agent != mark.agent);
                    this.marks.insert(id, mark);
                    if order_changed {
                        this.rebuild_rows(cx);
                    }
                    cx.notify();
                }
            });
            self.session_watch.insert(id, watch);
        }
        self.rebuild_rows(cx);
        cx.notify();
    }

    /// What a session row shows that can change: its label, whether it
    /// runs, whether it is an agent, and its icon.
    fn mark(session: &Entity<TerminalSession>, cx: &App) -> Mark {
        let read = session.read(cx);
        let (status, unread) = (read.status().status(), read.status().unread());
        Mark {
            label: shown_label(session, cx),
            alive: read.is_alive(),
            agent: read.status().is_agent(),
            icon: read.icon_source(),
            badge: badges::badge(status, unread),
            style: badges::title_style(status, unread),
            status: crate::sessions::status::describe(status, read.status().source()),
        }
    }

    /// How many directories have been listed for the first time (folders included).
    pub fn listing_count(&self) -> usize {
        self.listings
    }

    /// How many directory re-listings watcher events (or Refresh) caused.
    pub fn refresh_count(&self) -> usize {
        self.refreshes
    }

    /// Visible rows, placeholders included.
    pub fn visible_row_count(&self) -> usize {
        self.rows.len()
    }

    /// Directories currently watched for changes.
    pub fn watched_count(&self) -> usize {
        self.watcher.as_ref().map_or(0, DirWatcher::watched_count)
    }

    /// Distinct directories listed, and Git directories of watched
    /// repositories: what [`Self::watched_count`] should be.
    pub fn watch_needs(&self) -> (usize, usize) {
        (self.model.listed_dirs().count(), self.git.git_dirs().count())
    }

    /// True while any listing (first load or reveal) is in flight.
    pub fn is_loading(&self) -> bool {
        self.in_flight > 0 || self.pending_reveal.is_some()
    }

    /// The selected node, while it is still in its place.
    fn selected_node(&self) -> Option<(PlaceId, PathBuf)> {
        match &self.selected {
            Some(RowKey::Node(place, path)) if self.node_is_dir(*place, path).is_some() => Some((*place, path.clone())),
            _ => None,
        }
    }

    /// The selected node's project and path.
    pub fn selected(&self) -> Option<(ProjectId, &Path)> {
        let Some(RowKey::Node(place, path)) = &self.selected else { return None };
        self.node_is_dir(*place, path)?;
        Some((self.model.place(*place)?.owner, path.as_path()))
    }

    pub fn selected_path(&self) -> Option<&Path> {
        self.selected().map(|(_, path)| path)
    }

    /// The selected row's key.
    pub fn selected_key(&self) -> Option<&RowKey> {
        self.selected.as_ref()
    }

    /// The project of the selected row, whichever kind it is.
    pub fn selected_project(&self) -> Option<ProjectId> {
        match self.selected.as_ref()? {
            RowKey::Project(project) => Some(*project),
            RowKey::Session(id) => self.rows.iter().find_map(|row| match row {
                Row::Session { project, session } if session == id => Some(*project),
                _ => None,
            }),
            RowKey::Node(..) => self.selected().map(|(project, _)| project),
        }
    }

    /// Visible row index of the selection.
    pub fn selected_row(&self) -> Option<usize> {
        let key = self.selected.as_ref()?;
        self.rows.iter().position(|row| row_is(row, key))
    }

    /// Each visible session row's project and session, in order.
    pub fn session_rows(&self) -> Vec<(ProjectId, u64)> {
        self.rows
            .iter()
            .filter_map(|row| match row {
                Row::Session { project, session } => Some((*project, *session)),
                _ => None,
            })
            .collect()
    }

    /// The visible project rows, in order.
    pub fn project_rows(&self) -> Vec<ProjectId> {
        self.rows
            .iter()
            .filter_map(|row| match row {
                Row::Project { project } => Some(*project),
                _ => None,
            })
            .collect()
    }

    /// The visible row of session `id`.
    pub fn session_row(&self, id: u64) -> Option<usize> {
        self.rows.iter().position(|row| matches!(row, Row::Session { session, .. } if *session == id))
    }

    /// The first visible row showing `path`.
    pub fn first_row_showing(&self, path: &Path) -> Option<usize> {
        self.rows.iter().position(|row| row.node().is_some_and(|(_, p)| p == path))
    }

    /// How many visible rows show `path`, in any place.
    pub fn rows_showing(&self, path: &Path) -> usize {
        self.rows.iter().filter(|row| row.node().is_some_and(|(_, p)| p == path)).count()
    }

    /// The places holding `path`, as `(project, item)`, in order.
    pub fn places_holding(&self, path: &Path) -> Vec<(ProjectId, PathBuf)> {
        self.model
            .places()
            .iter()
            .filter(|place| path.starts_with(&place.path))
            .map(|place| (place.owner, place.path.clone()))
            .collect()
    }

    /// The place of `project` holding `path`.
    fn place_in(&self, project: ProjectId, path: &Path) -> Option<PlaceId> {
        self.model
            .places()
            .iter()
            .filter(|place| place.owner == project)
            .map(|place| place.id)
            .find(|&place| self.node_is_dir(place, path).is_some())
    }

    /// Whether directory `path` is expanded under `project`.
    pub fn is_expanded_in(&self, project: ProjectId, path: &Path) -> bool {
        self.place_in(project, path).is_some_and(|place| self.model.is_expanded(place, path))
    }

    /// Expand or collapse directory `path` under `project`, as a click on
    /// its row does.
    pub fn set_expanded_in(&mut self, project: ProjectId, path: &Path, expanded: bool, cx: &mut Context<Self>) {
        if let Some(place) = self.place_in(project, path) {
            self.set_expanded(place, path, expanded, cx);
        }
    }

    /// The first place holding `path`, in the view shown.
    fn place_of(&self, path: &Path) -> Option<PlaceId> {
        self.model.places().iter().map(|place| place.id).find(|&place| self.node_is_dir(place, path).is_some())
    }

    /// How many rows the virtual list rendered in its last frame: about a
    /// viewport's worth, however many rows are visible in total.
    pub fn last_rendered_rows(&self) -> usize {
        self.rendered_rows
    }

    /// The row values of the repository at `repo`, once its status has
    /// been read.
    pub fn repo_summary(&self, repo: &Path) -> Option<&RepoSummary> {
        self.git.summary(repo)
    }

    /// Whether `repo`'s status has been running for over 10 s.
    pub fn is_repo_slow(&self, repo: &Path) -> bool {
        self.git.is_slow(repo)
    }

    /// The tracked repositories whose statuses start first (spec R2.7):
    /// those with a row on screen, or holding a session's directory.
    #[cfg(feature = "trial")]
    pub fn first_repos(&self) -> Vec<PathBuf> {
        self.git.first_repos()
    }

    /// The id of the latest status started for `repo`; ids increase (for
    /// the trial's check of the order, spec R2.7).
    #[cfg(feature = "trial")]
    pub fn status_run(&self, repo: &Path) -> Option<u64> {
        self.git.status_run(repo)
    }

    /// The places of `project` with changes, in order, each with its tree
    /// of changes (spec 007 R2.2). A file item shows when it has changed,
    /// with an empty tree.
    fn changed_places(&self, project: ProjectId) -> Vec<(PlaceId, Vec<Node>)> {
        self.model
            .places()
            .iter()
            .filter(|place| place.owner == project)
            .filter_map(|place| {
                let changes = self.git.changes_under(&place.path);
                if place.is_dir {
                    let nodes = changes::tree(&place.path, &changes);
                    (!nodes.is_empty()).then_some((place.id, nodes))
                } else {
                    changes.iter().any(|change| change.path == place.path).then(|| (place.id, Vec::new()))
                }
            })
            .collect()
    }

    /// The changed files of the first project holding `path`, in the order
    /// the changed-only view lists them (spec 007 R4.2).
    pub fn changed_files_for(&self, path: &Path) -> Vec<PathBuf> {
        let Some(&(project, _)) = self.places_holding(path).first() else { return Vec::new() };
        let trees: Vec<Vec<Node>> = self
            .changed_places(project)
            .into_iter()
            .map(|(place, nodes)| match self.model.place(place) {
                // A changed file item walks as a tree of itself.
                Some(item) if !item.is_dir => vec![Node {
                    path: item.path.clone(),
                    name: std::ffi::OsString::default(),
                    is_dir: false,
                    changed: true,
                    children: Vec::new(),
                }],
                _ => nodes,
            })
            .collect();
        changes::files_in_order(trees.iter().map(Vec::as_slice))
    }

    /// A place's row in the changed-only view, then its tree of changes,
    /// noting the untracked directories shown in `untracked`.
    fn push_changed(
        &self,
        place: PlaceId,
        nodes: &[Node],
        rows: &mut Vec<Row>,
        untracked: &mut HashSet<(PlaceId, PathBuf)>,
    ) {
        let Some(item) = self.model.place(place) else { return };
        rows.push(Row::Node { place, path: item.path.clone(), name: item.name.clone(), is_dir: item.is_dir, depth: 1 });
        if item.is_dir && self.changed_open.is_open(place, &item.path, false) {
            self.push_changed_nodes(place, nodes, 2, rows, untracked);
        }
    }

    fn push_changed_nodes(
        &self,
        place: PlaceId,
        nodes: &[Node],
        depth: usize,
        rows: &mut Vec<Row>,
        untracked: &mut HashSet<(PlaceId, PathBuf)>,
    ) {
        for node in nodes {
            let name = node.name.to_string_lossy().into_owned().into();
            rows.push(Row::Node { place, path: node.path.clone(), name, is_dir: node.is_dir, depth });
            if !node.is_dir {
                continue;
            }
            if node.changed {
                // Spec 007 R2.4: an untracked directory lists from disk.
                untracked.insert((place, node.path.clone()));
                if self.changed_open.is_open(place, &node.path, true) {
                    let open = |dir: &Path| self.changed_open.is_open(place, dir, true);
                    self.model.push_listing(place, &node.path, depth + 1, rows, &open);
                }
            } else if self.changed_open.is_open(place, &node.path, false) {
                self.push_changed_nodes(place, &node.children, depth + 1, rows, untracked);
            }
        }
    }

    /// Whether `path` in `place` is an untracked directory of the changed
    /// view, or below one: then it lists from disk.
    fn lists_from_disk(&self, place: PlaceId, path: &Path) -> bool {
        path.ancestors().any(|dir| self.untracked.contains(&(place, dir.to_path_buf())))
    }

    /// Whether `path` in `place` is a directory, as the rows show it
    /// (`None` when no row shows it): the changed view's rows include
    /// deleted files no listing has.
    fn node_is_dir(&self, place: PlaceId, path: &Path) -> Option<bool> {
        if !self.changed_only {
            return self.model.is_dir_in(place, path);
        }
        self.rows.iter().find_map(|row| match row {
            Row::Node { place: p, path: q, is_dir, .. } if *p == place && q == path => Some(*is_dir),
            _ => None,
        })
    }

    /// Whether directory `path` in `place` is open in the view shown.
    fn node_expanded(&self, place: PlaceId, path: &Path) -> bool {
        if self.changed_only {
            self.changed_open.is_open(place, path, self.lists_from_disk(place, path))
        } else {
            self.model.is_expanded(place, path)
        }
    }

    /// What the layout saves of this panel (for the trial).
    #[cfg(feature = "trial")]
    pub fn saved_view(&self) -> serde_json::Value {
        self.view_state()
    }

    /// Whether only changed files show (spec 007 R2.1).
    pub fn is_changed_only(&self) -> bool {
        self.changed_only
    }

    /// Show only changed files, or the normal tree again. Turning it on
    /// keeps each root's normal expansion, opens paths leading to changes
    /// beneath it, and reads every status.
    pub fn set_changed_only(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.changed_only == on {
            return;
        }
        self.changed_only = on;
        if on {
            self.changed_open.reset();
            for place in self.model.places().iter().filter(|place| place.is_dir) {
                self.changed_open.set_open(place.id, &place.path, false, self.model.is_expanded(place.id, &place.path));
            }
            self.read_changes(cx);
        } else {
            self.new_in_view.clear();
        }
        self.rebuild_rows(cx);
        cx.notify();
    }

    /// Read every tracked repository's status again (spec 007 R1.3).
    fn read_changes(&mut self, cx: &mut Context<Self>) {
        self.git.request_all(cx);
    }

    /// Every tracked repository, sorted.
    pub fn tracked_repos(&self) -> Vec<PathBuf> {
        self.git.tracked()
    }

    /// True while a search or a status is waiting or running.
    pub fn is_git_busy(&self) -> bool {
        self.discovered.is_walking() || !self.git.is_idle()
    }

    /// What the row of the directory `path` shows after its name, in the
    /// first place holding it.
    pub fn row_badges(&self, path: &Path) -> RowBadges {
        self.place_of(path).map(|place| self.badges(place, path, self.git.status(path, true))).unwrap_or_default()
    }

    /// What the directory row of `path` drew after its name in the last
    /// frame, when it is on screen.
    #[cfg(feature = "trial")]
    pub fn drawn_row(&self, path: &Path) -> Option<DrawnRow> {
        self.drawn.borrow().get(path).cloned()
    }

    /// Keep what `path`'s row drew, for [`Self::drawn_row`].
    #[cfg(feature = "trial")]
    fn note_drawn(&self, path: &Path, drawn: DrawnRow) {
        self.drawn.borrow_mut().insert(path.to_path_buf(), drawn);
    }

    #[cfg(not(feature = "trial"))]
    fn note_drawn(&self, _: &Path, _: DrawnRow) {}

    /// The text of the budget notice under `folder`'s row, when one shows.
    pub fn budget_notice(&self, folder: &Path) -> Option<SharedString> {
        self.rows
            .iter()
            .any(
                |row| matches!(row, Row::Placeholder { parent, kind: PlaceholderKind::Budget, .. } if parent == folder),
            )
            .then(|| self.budget_text(folder))
    }

    /// What the directory row of `path` in `place`, whose own status is
    /// `own`, shows: a repository's values, else its own status's dot and,
    /// collapsed, the strongest repository below it (spec R3.6).
    fn badges(&self, place: PlaceId, path: &Path, own: Option<git::Status>) -> RowBadges {
        let slow = self.git.is_slow(path);
        if let Some(summary) = self.git.summary(path) {
            let Some(dot) = summary.dot() else { return RowBadges { slow, ..RowBadges::default() } };
            return RowBadges {
                branch: Some(summary.branch.clone()),
                counts: summary.counts(),
                words: summary.counts_words(),
                operation: summary.operation,
                slow,
                dot: Some(dot),
            };
        }
        let own = own.map(Dot::File);
        let below = if self.node_expanded(place, path) { None } else { self.git.strongest_below(path) };
        RowBadges { slow, dot: own.max(below), ..RowBadges::default() }
    }

    /// What `project`'s header shows at its right edge, and its tooltip
    /// (spec 010 R6): from its sessions and its items' repositories as
    /// they are now, so a change shows in the render it causes.
    pub fn project_indicator(&self, project: ProjectId, cx: &App) -> Option<(Indicator, String)> {
        let sessions = Sessions::global(cx).read(cx).all();
        let statuses =
            sessions.iter().map(|session| session.read(cx)).filter(|session| session.spec.project == Some(project));
        let statuses = statuses.map(|session| (session.status().status(), session.status().unread()));
        let places = self.model.places().iter().filter(|place| place.owner == project);
        let repos: Vec<(PathBuf, Vec<Dot>)> =
            places.flat_map(|place| self.git.item_dots(&place.path, place.is_dir)).collect();
        let (indicator, counts) = indicator::of_project(statuses, &repos);
        indicator.map(|indicator| (indicator, indicator::tooltip(indicator, &counts)))
    }

    /// The budget notice under `folder`'s row (spec R1.4).
    fn budget_text(&self, folder: &Path) -> SharedString {
        match self.discovered.stopped_in(folder).filter(|child| *child != folder).and_then(Path::file_name) {
            Some(child) => format!("{}/ is too big to search for repositories", child.to_string_lossy()).into(),
            None => "Too big to search for repositories".into(),
        }
    }

    /// Git status letter shown for a listed file (`M`, `U`, ...), if any.
    pub fn git_status_letter(&self, path: &Path) -> Option<&'static str> {
        self.git.status(path, false).map(git::Status::letter)
    }

    /// Visible paths in display order (for tests and the trial).
    pub fn visible_paths(&self) -> Vec<PathBuf> {
        self.rows.iter().filter_map(|row| row.node().map(|(_, path)| path.to_path_buf())).collect()
    }

    /// Whether `path` is expanded in the first place holding it.
    pub fn is_expanded(&self, path: &Path) -> bool {
        self.place_of(path).is_some_and(|place| self.model.is_expanded(place, path))
    }

    /// Activate `path`'s row, in the first place holding it, as Enter
    /// would (false if no row shows it).
    pub fn activate_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.place_of(path) else { return false };
        let key = RowKey::Node(place, path.to_path_buf());
        self.select(key.clone(), None, cx);
        self.activate(key, window, cx);
        true
    }

    /// Select a listed path, in the first place holding it, without
    /// expanding anything (false if not listed).
    pub fn select_path(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.place_of(path) else { return false };
        self.select(RowKey::Node(place, path.to_path_buf()), None, cx);
        true
    }

    /// Expand a listed directory, in the first place holding it, listing it
    /// if needed (false if not listed).
    pub fn expand_path(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.place_of(path).filter(|&place| self.model.is_dir_in(place, path) == Some(true)) else {
            return false;
        };
        self.set_expanded(place, path, true, cx);
        true
    }

    /// Scroll the list by `rows` rows (positive is down), as a wheel would.
    pub fn scroll_by_rows(&mut self, rows: isize, cx: &mut Context<Self>) {
        let handle = self.scroll.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let max = (self.rows.len() as f32 * ROW_HEIGHT - handle.bounds().size.height).max(px(0.));
        let y = (offset.y - ROW_HEIGHT * rows as f32).clamp(-max, px(0.));
        handle.set_offset(point(offset.x, y));
        cx.notify();
    }

    /// Index of the first visible row.
    pub fn scroll_top_row(&self) -> usize {
        let offset = self.scroll.0.borrow().base_handle.offset();
        crate::convert::to_usize(((-offset.y) / ROW_HEIGHT).floor())
    }

    /// Expand ancestors of `path` (loading them as needed: exactly one listing
    /// per unlisted ancestor), select it, and scroll it into view. Completes
    /// asynchronously when ancestors must be listed first. A relative path
    /// is taken under the first item. See [`Self::reveal_for`].
    pub fn reveal(&mut self, path: &Path, _window: &mut Window, cx: &mut Context<Self>) {
        let path = match (path.is_absolute(), self.model.places().first()) {
            (false, Some(first)) => first.path.join(path),
            _ => path.to_path_buf(),
        };
        if !self.reveal_for(&path, None, cx) {
            eprintln!("explorer: {} is in no project", path.display());
        }
    }

    /// Reveal `path` (spec R2.9) in `preferred` when that project holds it,
    /// else in the first project that does, under the deepest item holding
    /// it. False when no project holds it.
    pub fn reveal_for(&mut self, path: &Path, preferred: Option<ProjectId>, cx: &mut Context<Self>) -> bool {
        let holds = |project: ProjectId| move |place: &model::Place| place.owner == project;
        let project = preferred.filter(|&project| self.deepest_place(path, holds(project)).is_some()).or_else(|| {
            self.model.places().iter().find(|place| path.starts_with(&place.path)).map(|place| place.owner)
        });
        let Some(place) = project.and_then(|project| self.deepest_place(path, holds(project))) else {
            return false;
        };
        self.pending_reveal = Some((place, path.to_path_buf()));
        self.advance_reveal(cx);
        true
    }

    /// Reveal `path` under `project`'s item `item` (false if it has no such
    /// item holding the path).
    pub fn reveal_in_item(&mut self, project: ProjectId, item: &Path, path: &Path, cx: &mut Context<Self>) -> bool {
        let place = self.model.places().iter().find(|place| place.owner == project && place.path == item);
        let Some(place) = place.filter(|_| path.starts_with(item)).map(|place| place.id) else { return false };
        self.pending_reveal = Some((place, path.to_path_buf()));
        self.advance_reveal(cx);
        true
    }

    /// The deepest of the places `keep` allows that hold `path`, the first
    /// of equals.
    fn deepest_place(&self, path: &Path, keep: impl Fn(&model::Place) -> bool) -> Option<PlaceId> {
        self.model
            .places()
            .iter()
            .rev()
            .filter(|place| keep(place) && path.starts_with(&place.path))
            .max_by_key(|place| place.path.components().count())
            .map(|place| place.id)
    }

    /// Walk from the target's place towards the pending reveal target,
    /// expanding listed ancestors; stops at the first unlisted one and lists
    /// it (the listing's completion calls back here).
    fn advance_reveal(&mut self, cx: &mut Context<Self>) {
        let Some((place, target)) = self.pending_reveal.clone() else { return };
        let Some(rel) =
            self.model.place(place).and_then(|p| Some((p.path.clone(), target.strip_prefix(&p.path).ok()?)))
        else {
            self.pending_reveal = None;
            return;
        };
        let (mut current, rel) = (rel.0, rel.1.to_path_buf());
        for component in rel.components() {
            if self.model.is_dir_in(place, &current) != Some(true) {
                eprintln!("explorer: reveal target {} is under a file", target.display());
                self.pending_reveal = None;
                return;
            }
            if self.model.listing(&current).is_none() {
                if self.model.error(&current).is_some() && !self.model.is_loading(&current) {
                    self.pending_reveal = None;
                    return;
                }
                // Lists it unless a listing is in flight already.
                self.set_expanded(place, &current, true, cx);
                return;
            }
            self.model.set_expanded(place, &current, true);
            let next = current.join(component);
            if self.model.is_dir_in(place, &next).is_none() {
                eprintln!("explorer: reveal target {} not found", target.display());
                self.pending_reveal = None;
                self.rebuild_rows(cx);
                cx.notify();
                return;
            }
            current = next;
        }
        self.pending_reveal = None;
        self.rebuild_rows(cx);
        self.select(RowKey::Node(place, current), Some(ScrollStrategy::Center), cx);
    }

    // ---- loading and refreshing ----

    /// Open directory `dir` in `place`, listing it if nothing has yet.
    fn open_dir(&mut self, place: PlaceId, dir: &Path, cx: &mut Context<Self>) {
        if self.model.open(place, dir) {
            self.list(dir.to_path_buf(), cx);
        }
    }

    /// List a directory for the first time, off the UI thread.
    fn list(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.listings += 1;
        self.in_flight += 1;
        let listing = cx.background_spawn({
            let dir = dir.clone();
            async move { model::list_dir(&dir) }
        });
        cx.spawn(async move |this, cx| {
            let listing = listing.await;
            let _ = this.update(cx, |this, cx| {
                this.in_flight -= 1;
                // No place may keep the directory any more; then the listing
                // is dropped, and a reveal waiting on it moves on.
                match listing {
                    Ok(listing) => _ = this.model.apply_listing(&dir, listing),
                    Err(err) => {
                        eprintln!("explorer: cannot list {}: {err}", dir.display());
                        this.model.set_error(&dir, err.to_string());
                    }
                }
                this.sync(cx);
                this.rebuild_rows(cx);
                this.advance_reveal(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Watch every listed directory, and track every repository the places
    /// need, once each: repositories listed and those holding a place's
    /// root, whose Git directories are watched, and those the searches
    /// found or a listing shows, which get no watches (spec R1.1, R2.5);
    /// none under an `exclude` entry (R1.5). A newly tracked repository
    /// has its status read.
    fn sync(&mut self, cx: &mut Context<Self>) {
        self.sync_with(Vec::new(), cx);
    }

    /// [`Self::sync`], first recording `stamps` of the repositories it may
    /// start tracking, so their order knows how recently each was active.
    fn sync_with(&mut self, stamps: Vec<(PathBuf, git::Stamp)>, cx: &mut Context<Self>) {
        let roots: Vec<PathBuf> = self.model.places().iter().map(|place| place.path.clone()).collect();
        self.root_repos.retain(|root, _| roots.contains(root));
        self.discovered.retain(&roots.iter().cloned().collect());
        let mut watched: BTreeSet<PathBuf> = self.model.repo_dirs().cloned().collect();
        for root in roots {
            watched.extend(self.root_repos.entry(root).or_insert_with_key(|root| git::repo_root(root)).clone());
        }
        let mut found = self.discovered.repos();
        found.extend(self.model.child_repos());
        let exclude = &crate::config::settings(cx).discovery.exclude;
        let kept = |repo: &PathBuf| !discover::excluded(repo, exclude);
        watched.retain(kept);
        found.retain(kept);
        let added = self.git.sync(&watched, &found);
        if let Some(watcher) = self.watcher.as_mut() {
            let wanted: HashSet<PathBuf> = self.model.listed_dirs().chain(self.git.git_dirs()).cloned().collect();
            watcher.sync(&wanted);
        }
        self.git.apply_stamps(stamps, cx);
        self.git.request_many(added, cx);
    }

    /// Search `folder` for repositories off the UI thread, with the
    /// `discovery` settings in force now.
    fn walk(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let settings = crate::config::settings(cx).discovery.clone();
        let walk = self.discovered.start(&folder);
        let found = cx.background_spawn({
            let folder = folder.clone();
            async move {
                let found = discover::discover(&folder, &settings, Instant::now() + WALK_TIME);
                let stamps =
                    found.repos.iter().filter_map(|repo| Some((repo.clone(), git::repo_stamp(repo)?))).collect();
                (found, stamps)
            }
        });
        cx.spawn(async move |this, cx| {
            let (found, stamps) = found.await;
            let _ = this.update(cx, |this, cx| {
                if this.discovered.finish(&folder, walk, found) {
                    this.sync_with(stamps, cx);
                    this.rebuild_rows(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A full sweep (spec R2.4): search every project folder again, and
    /// read every tracked repository's status.
    pub fn sweep(&mut self, cx: &mut Context<Self>) {
        self.last_sweep = Instant::now();
        let folders: BTreeSet<PathBuf> =
            self.model.places().iter().filter(|place| place.is_dir).map(|place| place.path.clone()).collect();
        for folder in folders {
            self.walk(folder, cx);
        }
        self.read_changes(cx);
    }

    /// Every [`POLL_EVERY`]: a full sweep when one is due, else a poll.
    fn tick_loop(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_EVERY).await;
                let tick = this.update(cx, |this, cx| {
                    let every = if this.window_active { SWEEP_FOCUSED } else { SWEEP_UNFOCUSED };
                    this.changed_ticks += 1;
                    if this.last_sweep.elapsed() >= every {
                        this.changed_ticks = 0;
                        this.sweep(cx);
                        return;
                    }
                    this.poll(cx);
                    if this.changed_only && this.window_active && POLL_EVERY * this.changed_ticks >= CHANGED_READ_EVERY
                    {
                        this.changed_ticks = 0;
                        this.read_changes(cx);
                    }
                });
                if tick.is_err() {
                    break;
                }
            }
        })
    }

    /// Stamp every tracked repository's Git directory off the UI thread;
    /// a change queues its status.
    fn poll(&mut self, cx: &mut Context<Self>) {
        if self.polling {
            return;
        }
        self.polling = true;
        let targets = self.git.poll_targets();
        let stamps = cx.background_spawn(async move {
            targets.into_iter().map(|(repo, git_dir)| (repo, git::stamp(&git_dir))).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let stamps = stamps.await;
            let _ = this.update(cx, |this, cx| {
                this.polling = false;
                this.git.apply_stamps(stamps, cx);
            });
        })
        .detach();
    }

    fn watch_loop(events: async_channel::Receiver<notify::Event>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                cx.background_executor().timer(WATCH_DEBOUNCE).await;
                let mut batch = vec![first];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                let changes = Changes::from_events(batch);
                if this.update(cx, |this, cx| this.apply_changes(changes, cx)).is_err() {
                    break;
                }
            }
        })
    }

    fn apply_changes(&mut self, changes: Changes, cx: &mut Context<Self>) {
        if changes.rescan {
            // Events were dropped: re-list everything (which also re-reads
            // the status of every repository with a listed directory).
            self.refresh_all(cx);
            return;
        }
        // Writes (and staging or commits, via `index` and `HEAD`) change Git
        // status without changing any listing.
        let repos: BTreeSet<PathBuf> = changes.paths.iter().filter_map(|path| self.git.repo_for_change(path)).collect();
        for repo in repos {
            self.git.schedule(repo, cx);
        }
        let dirs: Vec<PathBuf> = changes.dirs.into_iter().filter(|dir| self.model.listing(dir).is_some()).collect();
        if !dirs.is_empty() {
            self.relist(dirs, changes.renames, cx);
        }
    }

    /// Re-list already-listed directories and merge the results, keeping
    /// expansion, selection (following a rename), and scroll position.
    fn relist(&mut self, dirs: Vec<PathBuf>, renames: Vec<(PathBuf, PathBuf)>, cx: &mut Context<Self>) {
        self.in_flight += 1;
        let listings = cx.background_spawn(async move {
            dirs.into_iter()
                .map(|dir| {
                    let listing = model::list_dir(&dir);
                    (dir, listing)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let listings = listings.await;
            let _ = this.update(cx, |this, cx| {
                this.in_flight -= 1;
                let selected = this.selected_node();
                let selected_row = this.selected_row();
                // Where the selection sits among its siblings, to pick a
                // neighbour if it is deleted.
                let slot = selected.as_ref().and_then(|(_, path)| {
                    let parent = path.parent()?;
                    let entries = &this.model.listing(parent)?.entries;
                    let ix = entries.iter().position(|entry| Some(entry.name.as_os_str()) == path.file_name())?;
                    Some((parent.to_path_buf(), ix))
                });
                let mut repos = BTreeSet::new();
                for (dir, listing) in listings {
                    match listing {
                        Ok(listing) => {
                            if this.model.apply_listing(&dir, listing) {
                                this.refreshes += 1;
                                repos.extend(this.git.repo_containing(&dir).map(Path::to_path_buf));
                            }
                        }
                        // Removed directories are dropped by their parent's re-listing.
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                        Err(err) => eprintln!("explorer: cannot re-list {}: {err}", dir.display()),
                    }
                }
                this.sync(cx);
                for repo in repos {
                    this.git.schedule(repo, cx);
                }

                // Keep the selection: same row, else the renamed entry, else
                // the sibling now in its place, else its parent, else
                // whatever now sits at its old row.
                let Some((place, old)) = selected.filter(|(place, path)| this.model.is_dir_in(*place, path).is_none())
                else {
                    this.rebuild_rows(cx);
                    cx.notify();
                    return;
                };
                let renamed = renames
                    .iter()
                    .find(|(from, _)| *from == old)
                    .map(|(_, to)| to.clone())
                    .filter(|to| this.model.is_dir_in(place, to).is_some());
                let neighbour = slot.and_then(|(parent, ix)| {
                    let entries = &this.model.listing(&parent)?.entries;
                    match entries.get(ix.min(entries.len().saturating_sub(1))) {
                        Some(entry) => Some(parent.join(&entry.name)),
                        None => this.model.is_dir_in(place, &parent).map(|_| parent),
                    }
                });
                this.rebuild_rows(cx);
                this.selected = match renamed.or(neighbour) {
                    Some(path) => Some(RowKey::Node(place, path)),
                    None => selected_row.and_then(|row| this.nearest_row(row, true)),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Re-list every listed directory.
    fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let dirs = self.model.listed_dirs().cloned().collect();
        self.relist(dirs, Vec::new(), cx);
    }

    /// Rebuild visible rows, keeping the top visible row in place when rows
    /// are inserted or removed above it: each project's row, then (unless
    /// collapsed) its sessions, agents first, then its items.
    fn rebuild_rows(&mut self, cx: &mut Context<Self>) {
        let view = self.view_state();
        if view != self.view {
            self.view = view;
            cx.emit(PanelEvent::LayoutChanged);
        }
        let handle = self.scroll.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let top = crate::convert::to_usize(((-offset.y) / ROW_HEIGHT).floor());
        let anchor = self.rows.get(top).cloned();
        let projects: Vec<ProjectId> = Projects::global(cx)
            .map(|projects| projects.read(cx).projects().iter().map(|project| project.id).collect())
            .unwrap_or_default();
        let mut sessions: Vec<(ProjectId, bool, u64)> = Sessions::global(cx)
            .read(cx)
            .all()
            .iter()
            .filter_map(|session| {
                let session = session.read(cx);
                Some((session.spec.project?, !session.status().is_agent(), session.id))
            })
            .collect();
        sessions.sort_unstable();
        let mut rows = Vec::with_capacity(self.rows.len());
        let mut untracked = HashSet::new();
        for project in projects {
            let mine: Vec<u64> =
                sessions.iter().filter(|(owner, ..)| *owner == project).map(|&(_, _, session)| session).collect();
            let changed = self.changed_only.then(|| self.changed_places(project));
            // Spec 007 R2.3: a project with no sessions and no changes is
            // hidden, unless it was made while the view is on.
            if changed.as_ref().is_some_and(Vec::is_empty) && mine.is_empty() && !self.new_in_view.contains(&project) {
                continue;
            }
            rows.push(Row::Project { project });
            if self.collapsed.contains(&project) {
                continue;
            }
            rows.extend(mine.iter().map(|&session| Row::Session { project, session }));
            if let Some(places) = changed {
                for (place, nodes) in places {
                    self.push_changed(place, &nodes, &mut rows, &mut untracked);
                }
                continue;
            }
            for place in self.model.places().iter().filter(|place| place.owner == project) {
                let at = rows.len() + 1;
                self.model.push_rows(place.id, 1, &mut rows);
                if place.is_dir && self.discovered.stopped_in(&place.path).is_some() {
                    let parent = place.path.clone();
                    rows.insert(
                        at,
                        Row::Placeholder { place: place.id, parent, depth: 2, kind: PlaceholderKind::Budget },
                    );
                }
            }
        }
        self.rows = rows;
        self.untracked = untracked;
        if let Some(RowKey::Project(id) | RowKey::Session(id)) = &self.selected {
            let gone = match &self.selected {
                Some(RowKey::Project(_)) => !self.rows.contains(&Row::Project { project: *id }),
                _ => Sessions::global(cx).read(cx).get(*id).is_none(),
            };
            if gone {
                self.selected = None;
            }
        }
        let Some(anchor) = anchor else { return };
        if let Some(new_top) = self.rows.iter().position(|r| *r == anchor)
            && new_top != top
        {
            let delta = ROW_HEIGHT * (new_top as f32 - top as f32);
            handle.set_offset(point(offset.x, offset.y - delta));
        }
    }

    // ---- selection and expansion ----

    fn select(&mut self, key: RowKey, scroll: Option<ScrollStrategy>, cx: &mut Context<Self>) {
        if let Some(strategy) = scroll
            && let Some(row) = self.rows.iter().position(|row| row_is(row, &key))
        {
            self.scroll.scroll_to_item(row, strategy);
        }
        self.selected = Some(key);
        cx.notify();
    }

    /// The nearest selectable row to `row`, searching forward first when
    /// `forward`.
    fn nearest_row(&self, row: usize, forward: bool) -> Option<RowKey> {
        let rows = &self.rows;
        if rows.is_empty() {
            return None;
        }
        let row = row.min(rows.len() - 1);
        let key_at = |ix: usize| rows[ix].key();
        let fwd = || (row..rows.len()).find_map(key_at);
        let back = || (0..=row).rev().find_map(key_at);
        if forward { fwd().or_else(back) } else { back().or_else(fwd) }
    }

    fn select_row(&mut self, row: usize, forward: bool, cx: &mut Context<Self>) {
        if let Some(key) = self.nearest_row(row, forward) {
            self.select(key, Some(ScrollStrategy::Nearest), cx);
        }
    }

    fn set_expanded(&mut self, place: PlaceId, dir: &Path, expanded: bool, cx: &mut Context<Self>) {
        if self.node_is_dir(place, dir) != Some(true) || self.node_expanded(place, dir) == expanded {
            return;
        }
        if self.changed_only {
            // Spec 007 R2.6: the normal tree's expansion stays as it was.
            let from_disk = self.lists_from_disk(place, dir);
            self.changed_open.set_open(place, dir, from_disk, expanded);
            if from_disk && expanded {
                self.open_dir(place, dir, cx);
            }
        } else if self.model.set_expanded(place, dir, expanded) {
            self.list(dir.to_path_buf(), cx);
        }
        self.rebuild_rows(cx);
        cx.notify();
    }

    fn toggle(&mut self, place: PlaceId, dir: &Path, cx: &mut Context<Self>) {
        let expanded = self.node_expanded(place, dir);
        self.set_expanded(place, dir, !expanded, cx);
    }

    /// Select `project`'s row.
    pub fn select_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        self.select(RowKey::Project(project), Some(ScrollStrategy::Nearest), cx);
    }

    /// Whether `project`'s row shows its sessions and items.
    pub fn is_project_expanded(&self, project: ProjectId) -> bool {
        !self.collapsed.contains(&project)
    }

    pub fn set_project_expanded(&mut self, project: ProjectId, expanded: bool, cx: &mut Context<Self>) {
        let changed = if expanded { self.collapsed.remove(&project) } else { self.collapsed.insert(project) };
        if changed {
            self.rebuild_rows(cx);
            cx.notify();
        }
    }

    fn open(&mut self, place: PlaceId, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.node_is_dir(place, path) == Some(true) {
            self.toggle(place, path, cx);
            return;
        }
        self.open_file(path, false, window, cx);
    }

    /// Open a file row's file, in the preview tab when `preview` (spec 008
    /// R1.2). Spec 007 R3.1: the changed-only view opens it in Diff.
    fn open_file(&mut self, path: &Path, preview: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.dispatch(OpenFile { path: path.to_path_buf(), diff: self.changed_only, preview }, window, cx);
    }

    /// Focus a session's tab, or show the session again (spec R2.3).
    pub fn show_session(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.select(RowKey::Session(id), None, cx);
        self.dispatch(ShowSession { id, preview: false }, window, cx);
    }

    /// Dispatch `action` from the panel, after this update: a handler that
    /// touches the panel would otherwise re-enter it.
    fn dispatch(&self, action: impl Action, window: &mut Window, cx: &mut Context<Self>) {
        dispatch_from(&self.focus, action, window, cx);
    }

    /// Activate a row as Enter would: toggle a project or directory, show a
    /// session, open a file.
    fn activate(&mut self, key: RowKey, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            RowKey::Project(project) => {
                let expanded = self.is_project_expanded(project);
                self.set_project_expanded(project, !expanded, cx);
            }
            RowKey::Session(id) => self.show_session(id, window, cx),
            RowKey::Node(place, path) => self.open(place, &path, window, cx),
        }
    }

    fn page_rows(&self) -> usize {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        crate::convert::to_usize((height / ROW_HEIGHT).floor()).saturating_sub(1).max(1)
    }

    fn current_row(&self) -> Option<usize> {
        self.selected_row()
    }

    fn on_select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.current_row().map_or(0, |r| r.saturating_sub(1));
        self.select_row(row, false, cx);
    }

    fn on_select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.current_row().map_or(0, |r| r + 1);
        self.select_row(row, true, cx);
    }

    fn on_select_first(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        self.select_row(0, true, cx);
    }

    fn on_select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        self.select_row(usize::MAX, false, cx);
    }

    fn on_page_up(&mut self, _: &SelectPageUp, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.current_row().unwrap_or(0).saturating_sub(self.page_rows());
        self.select_row(row, false, cx);
    }

    fn on_page_down(&mut self, _: &SelectPageDown, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.current_row().unwrap_or(0) + self.page_rows();
        self.select_row(row, false, cx);
    }

    fn on_expand(&mut self, _: &ExpandOrDescend, _: &mut Window, cx: &mut Context<Self>) {
        match self.selected.clone() {
            Some(RowKey::Project(project)) if !self.is_project_expanded(project) => {
                self.set_project_expanded(project, true, cx);
            }
            Some(RowKey::Project(_)) => {
                if let Some(row) =
                    self.selected_row().filter(|&row| self.rows.get(row + 1).is_some_and(|r| r.depth() > 0))
                {
                    self.select_row(row + 1, true, cx);
                }
            }
            Some(RowKey::Session(_)) => {}
            _ => {
                let Some((place, path)) = self.selected_node() else { return self.select_row(0, true, cx) };
                if self.node_is_dir(place, &path) != Some(true) {
                    return;
                }
                if !self.node_expanded(place, &path) {
                    self.set_expanded(place, &path, true, cx);
                } else if self.changed_only {
                    // The changed view's children are the rows below, not a listing.
                    if let Some(row) = self.selected_row()
                        && self
                            .rows
                            .get(row + 1)
                            .is_some_and(|next| next.depth() > self.rows[row].depth() && next.key().is_some())
                    {
                        self.select_row(row + 1, true, cx);
                    }
                } else if let Some(first) = self.model.listing(&path).and_then(|listing| listing.entries.first()) {
                    let child = path.join(&first.name);
                    self.select(RowKey::Node(place, child), Some(ScrollStrategy::Nearest), cx);
                }
            }
        }
    }

    fn on_collapse(&mut self, _: &CollapseOrAscend, _: &mut Window, cx: &mut Context<Self>) {
        let project = self.selected_project();
        match self.selected.clone() {
            Some(RowKey::Project(project)) => self.set_project_expanded(project, false, cx),
            Some(RowKey::Session(_)) => {
                if let Some(project) = project {
                    self.select(RowKey::Project(project), Some(ScrollStrategy::Nearest), cx);
                }
            }
            _ => {
                let Some((place, path)) = self.selected_node() else { return self.select_row(0, true, cx) };
                let root = self.model.place(place).is_some_and(|p| p.path == path);
                if self.node_is_dir(place, &path) == Some(true) && self.node_expanded(place, &path) {
                    self.set_expanded(place, &path, false, cx);
                } else if root {
                    if let Some(project) = project {
                        self.select(RowKey::Project(project), Some(ScrollStrategy::Nearest), cx);
                    }
                } else if let Some(parent) = path.parent() {
                    self.select(RowKey::Node(place, parent.to_path_buf()), Some(ScrollStrategy::Nearest), cx);
                }
            }
        }
    }

    fn on_activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        let key = match self.selected.clone() {
            Some(RowKey::Node(..)) => self.selected_node().map(|(place, path)| RowKey::Node(place, path)),
            other => other,
        };
        if let Some(key) = key {
            self.make_current(&key, window, cx);
            self.activate(key, window, cx);
        }
    }

    fn on_collapse_all(&mut self, _: &CollapseAll, _: &mut Window, cx: &mut Context<Self>) {
        if self.changed_only {
            // Spec 007 R2.6: the normal tree keeps its expansion.
            let dirs: Vec<(PlaceId, PathBuf)> = self
                .rows
                .iter()
                .filter_map(|row| match row {
                    Row::Node { place, path, is_dir: true, .. } => Some((*place, path.clone())),
                    _ => None,
                })
                .collect();
            for (place, dir) in dirs {
                let from_disk = self.lists_from_disk(place, &dir);
                self.changed_open.set_open(place, &dir, from_disk, false);
            }
        } else {
            self.model.collapse_all();
        }
        self.rebuild_rows(cx);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        if let Some(RowKey::Node(place, _)) = self.selected.clone()
            && self.selected_row().is_none()
            && let Some(root) = self.model.place(place).map(|p| p.path.clone())
        {
            // Move the selection to its place's root, which stays visible.
            self.selected = Some(RowKey::Node(place, root));
        }
        cx.notify();
    }

    fn on_refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        self.refresh_all(cx);
    }

    /// Click visible row `ix`, `clicks` times in a row (2 is a double
    /// click), as the mouse would.
    pub fn click_row(&mut self, ix: usize, clicks: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(key) = self.rows.get(ix).and_then(Row::key) else { return false };
        self.on_row_click(&key, clicks, window, cx);
        true
    }

    fn on_row_click(&mut self, key: &RowKey, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        match key {
            RowKey::Project(project) => {
                self.make_current(key, window, cx);
                self.select(key.clone(), None, cx);
                let expanded = self.is_project_expanded(*project);
                self.set_project_expanded(*project, !expanded, cx);
            }
            // A single click previews; the second of a double click keeps
            // the preview it made (spec 008 R1.2, R1.5).
            RowKey::Session(id) => {
                self.select(key.clone(), None, cx);
                go_to_session(*id, clicks == 1, &self.focus, window, cx);
            }
            RowKey::Node(place, path) => {
                self.make_current(key, window, cx);
                // A stale row's path may be gone by now.
                let Some(is_dir) = self.node_is_dir(*place, path) else { return };
                self.select(key.clone(), None, cx);
                match (is_dir, clicks) {
                    (true, 1) => self.toggle(*place, path, cx),
                    (false, n) => self.open_file(path, n == 1, window, cx),
                    _ => {}
                }
            }
        }
    }

    /// The project a row belongs to.
    fn row_project(&self, key: &RowKey, cx: &App) -> Option<ProjectId> {
        match key {
            RowKey::Project(project) => Some(*project),
            RowKey::Session(id) => Sessions::global(cx).read(cx).get(*id)?.read(cx).spec.project,
            RowKey::Node(place, _) => self.model.place(*place).map(|place| place.owner),
        }
    }

    /// Select a row before its menu opens, so the menu's commands act on
    /// its project (spec R4.1).
    fn on_row_menu(&mut self, key: &RowKey, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.select(key.clone(), None, cx);
        self.make_current(key, window, cx);
    }

    /// Make a clicked row's project the current one (spec 008 R4.3).
    fn make_current(&self, key: &RowKey, window: &mut Window, cx: &mut Context<Self>) {
        make_current(self.row_project(key, cx), window, cx);
    }

    // ---- project commands ----

    /// Whether any of `project`'s sessions runs: then it cannot be removed.
    pub fn project_runs(project: ProjectId, cx: &App) -> bool {
        Sessions::global(cx)
            .read(cx)
            .all()
            .iter()
            .any(|session| session.read(cx).spec.project == Some(project) && session.read(cx).is_alive())
    }

    fn on_add_items(&mut self, action: &AddItems, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: !action.folders,
            directories: action.folders,
            multiple: true,
            prompt: Some("Add".into()),
        });
        let project = action.project;
        cx.spawn_in(window, async move |this, cx| {
            let paths = match chosen.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(err)) => {
                    eprintln!("explorer: the picker failed: {err:#}");
                    return;
                }
            };
            _ = this.update(cx, |this, cx| this.add_items(project, paths, cx));
        })
        .detach();
    }

    /// Add `paths` to `project` (what Add folder… and Add file… do once
    /// the picker returns).
    pub fn add_items(&mut self, project: ProjectId, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let paths = paths.into_iter().map(|path| path.canonicalize().unwrap_or(path));
        if let Some(projects) = Projects::global(cx) {
            projects.update(cx, |projects, cx| {
                if projects.add_items(project, paths) {
                    projects.changed(cx);
                }
            });
        }
    }

    fn on_copy_path(&mut self, action: &CopyPath, _: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(action.path.display().to_string()));
    }

    /// What a node row's Copy path and Copy relative path copy.
    pub fn row_paths(&self, place: PlaceId, path: &Path) -> (PathBuf, Option<PathBuf>) {
        let relative = self.model.place(place).and_then(|item| relative_path(&item.path, path));
        (path.to_path_buf(), relative)
    }

    fn on_remove_item(&mut self, action: &RemoveItem, _: &mut Window, cx: &mut Context<Self>) {
        self.remove_item(action.project, &action.item, cx);
    }

    /// Remove from project (spec R2.6): the item's open files and running
    /// sessions stay.
    pub fn remove_item(&mut self, project: ProjectId, item: &Path, cx: &mut Context<Self>) {
        if let Some(projects) = Projects::global(cx) {
            projects.update(cx, |projects, cx| {
                if projects.take_item(project, item) {
                    projects.changed(cx);
                }
            });
        }
    }

    fn on_rename_project(&mut self, action: &RenameProject, window: &mut Window, cx: &mut Context<Self>) {
        self.start_rename(action.project, window, cx);
    }

    /// Edit `project`'s name in its row: Enter or leaving the field keeps a
    /// name that is not empty; Escape keeps the old one.
    pub fn start_rename(&mut self, project: ProjectId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = Projects::global(cx).and_then(|p| p.read(cx).get(project).map(|p| p.name.clone())) else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        input.update(cx, |input, cx| input.select_all(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => this.finish_rename(true, window, cx),
            _ => {}
        });
        let focus = input.read(cx).focus_handle(cx);
        window.defer(cx, move |window, cx| focus.focus(window, cx));
        self.renaming = Some(Rename { project, input, _subscription: subscription });
        self.select(RowKey::Project(project), Some(ScrollStrategy::Nearest), cx);
    }

    /// End the rename, applying the typed name when `keep` and it is not
    /// empty.
    pub fn finish_rename(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.renaming.take() else { return };
        let name = rename.input.read(cx).value();
        if keep && let Some(projects) = Projects::global(cx) {
            projects.update(cx, |projects, cx| {
                if projects.rename(rename.project, &name) {
                    projects.changed(cx);
                }
            });
        }
        if rename.input.read(cx).focus_handle(cx).contains_focused(window, cx) {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// The name field of the project being renamed (for the trial).
    pub fn rename_input(&self) -> Option<(ProjectId, Entity<InputState>)> {
        self.renaming.as_ref().map(|rename| (rename.project, rename.input.clone()))
    }

    // ---- rendering ----

    fn render_rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let focused = self.focus.contains_focused(window, cx);
        #[cfg(feature = "trial")]
        self.drawn.get_mut().clear();
        let rows: Vec<AnyElement> = range
            .filter_map(|ix| self.rows.get(ix).cloned().map(|row| (ix, row)))
            .map(|(ix, row)| self.render_row(ix, row, focused, window, cx))
            .collect();
        // uniform_list measures with a one-row call before rendering the
        // visible range, so the last call of a frame is the visible range.
        self.rendered_rows = rows.len();
        self.note_on_screen();
        rows
    }

    /// Tell the status queue which rows are on screen (spec R2.7). From
    /// the scroll position, not the range drawn, which includes
    /// `uniform_list`'s one-row measuring call.
    fn note_on_screen(&mut self) {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        let top = self.scroll_top_row();
        let shown = crate::convert::to_usize((height / ROW_HEIGHT).ceil()) + 1;
        let paths =
            self.rows.iter().skip(top).take(shown).filter_map(|row| row.node().map(|(_, path)| path.to_path_buf()));
        self.git.set_on_screen(paths.collect());
    }

    fn render_row(
        &self,
        ix: usize,
        row: Row,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let indent = row.depth();
        // Rows are a full-width hit target holding an inset, rounded "pill"
        // that carries hover and selection; indentation guides sit on the
        // row so they join up across rows.
        let guides = (0..indent).map(|level| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(ROW_INSET + px(1.) + ROW_PAD_LEFT + INDENT * level as f32 + CHEVRON_WIDTH / 2.)
                .w(px(1.))
                .bg(theme.border.opacity(0.7))
        });
        let row_div =
            div().id(("explorer-row", ix)).relative().h(ROW_HEIGHT).w_full().px(ROW_INSET).py(px(1.)).children(guides);
        let pill = h_flex()
            .size_full()
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .pl(ROW_PAD_LEFT + INDENT * indent as f32)
            .pr_1()
            .gap(GAP)
            .text_size(NAME_TEXT);

        let Some(key) = row.key() else {
            let Row::Placeholder { parent, kind, .. } = row else { unreachable!("only placeholders have no key") };
            let muted = theme.muted_foreground;
            let (icon, label): (AnyElement, SharedString) = match kind {
                PlaceholderKind::Loading => (
                    Spinner::new().icon(IconName::LoaderCircle).xsmall().color(muted).into_any_element(),
                    "Loading…".into(),
                ),
                PlaceholderKind::Empty => (div().into_any_element(), "Empty folder".into()),
                PlaceholderKind::Error => (
                    Icon::new(IconName::CircleAlert).xsmall().text_color(theme.danger).into_any_element(),
                    self.model.error(&parent).cloned().unwrap_or_else(|| "Cannot read folder".into()),
                ),
                PlaceholderKind::Budget => (
                    Icon::new(IconName::TriangleAlert).xsmall().text_color(theme.warning).into_any_element(),
                    self.budget_text(&parent),
                ),
            };
            return row_div
                .child(
                    pill.child(div().w(CHEVRON_WIDTH).flex().justify_center().child(icon))
                        .child(div().italic().text_color(muted).truncate().child(label)),
                )
                .into_any_element();
        };

        let selected = self.selected.as_ref() == Some(&key);
        let pill = pill.map(|this| match (selected, focused) {
            (true, true) => this.bg(theme.list_active).border_color(theme.list_active_border),
            (true, false) => this.bg(theme.list_active.opacity(0.5)),
            (false, _) => this.hover(|s| s.bg(theme.list_hover)),
        });
        let chevron = |expanded: Option<bool>| {
            div().w(CHEVRON_WIDTH).flex_shrink_0().flex().justify_center().when_some(expanded, |this, expanded| {
                this.child(
                    Icon::new(if expanded { IconName::ChevronDown } else { IconName::ChevronRight })
                        .size(px(14.))
                        .text_color(theme.muted_foreground),
                )
            })
        };
        let row_div = row_div
            .cursor_pointer()
            .on_click(cx.listener({
                let key = key.clone();
                move |this, event: &ClickEvent, window, cx| this.on_row_click(&key, event.click_count(), window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener({
                    let key = key.clone();
                    move |this, _: &MouseDownEvent, window, cx| this.on_row_menu(&key, window, cx)
                }),
            );
        let focus = self.focus.clone();

        match row {
            Row::Project { project } => {
                let name = Projects::global(cx)
                    .and_then(|projects| projects.read(cx).get(project).map(|p| SharedString::from(p.name.clone())))
                    .unwrap_or_default();
                let title: AnyElement = match &self.renaming {
                    Some(rename) if rename.project == project => div()
                        .flex_1()
                        .min_w_0()
                        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "escape" {
                                this.finish_rename(false, window, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .child(Input::new(&rename.input).xsmall())
                        .into_any_element(),
                    _ => div().flex_1().min_w_0().truncate().font_semibold().child(name).into_any_element(),
                };
                // The current project (spec 008 R4.3), stronger in focus mode.
                let current = tab::TabFilter::get(cx).filter(|filter| filter.current == Some(project)).map(|filter| {
                    let color = if filter.on { theme.primary } else { theme.muted_foreground };
                    Icon::default().data(tab::FOCUS_SVG).xsmall().text_color(color).mr_1()
                });
                let indicator = self.render_indicator(project, current.is_none(), cx);
                row_div
                    .child(
                        pill.child(chevron(Some(self.is_project_expanded(project))))
                            .child(title)
                            .children(indicator)
                            .children(current),
                    )
                    .context_menu(move |menu: PopupMenu, _, cx| {
                        let runs = Self::project_runs(project, cx);
                        menu.action_context(focus.clone())
                            .menu("New session…", Box::new(NewSession))
                            .menu("New terminal", Box::new(NewTerminal))
                            .separator()
                            .menu("Add folder…", Box::new(AddItems { project, folders: true }))
                            .menu("Add file…", Box::new(AddItems { project, folders: false }))
                            .separator()
                            .menu("Rename", Box::new(RenameProject { project }))
                            .menu_with_disabled("Remove project", Box::new(RemoveProject { project }), runs)
                    })
                    .into_any_element()
            }
            Row::Session { session, .. } => {
                let Some(entity) = Sessions::global(cx).read(cx).get(session) else {
                    return row_div.into_any_element();
                };
                let Mark { label, alive, icon, badge, style, status, .. } =
                    self.marks.get(&session).cloned().unwrap_or_else(|| Self::mark(&entity, cx));
                let key = entity.read(cx).key();
                let spec = &entity.read(cx).spec;
                let icon: Arc<[u8]> = icon.svg().into();
                let tint = identity::tint(spec);
                let tooltip: SharedString =
                    identity::tooltip(spec, Projects::name(spec.project, cx).as_deref(), status.as_deref()).into();
                row_div
                    .child(
                        pill.child(chevron(None))
                            .child(badges::icon_with_badge("row", &key, &icon, tint, badge, cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(!alive || style.dimmed, |this| this.text_color(theme.muted_foreground))
                                    .when(style.semibold, |this| this.font_weight(FontWeight::SEMIBOLD))
                                    .child(label),
                            )
                            .when(!alive, |this| {
                                this.child(div().text_xs().text_color(theme.muted_foreground).mr_1().child("exited"))
                            }),
                    )
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                    })
                    .into_any_element()
            }
            Row::Node { place, path, name, is_dir, .. } => {
                let expanded = is_dir && self.node_expanded(place, &path);
                let status = self.git.status(&path, is_dir);
                let name_color = status.map_or(theme.foreground, |s| s.color(theme));
                let icon_color = if is_dir { theme.blue.opacity(0.85) } else { theme.muted_foreground };
                let item = self.model.place(place).filter(|p| p.path == path).map(|p| p.owner);
                let pill = pill
                    .child(chevron(is_dir.then_some(expanded)))
                    .child(file_icon(&name, is_dir, expanded).size(ICON_SIZE).text_color(icon_color));
                let pill = pill.child(div().flex_1().min_w_0().truncate().text_color(name_color).child(name.clone()));
                let pill = if is_dir {
                    let (pill, drawn) =
                        self.render_badges(pill, &name, self.badges(place, &path, status), indent, window, cx);
                    self.note_drawn(&path, drawn);
                    pill
                } else {
                    pill.when_some(status, |this, s| {
                        this.child(div().text_xs().text_color(s.color(theme)).mr_1().child(s.letter()))
                    })
                };
                let (full, relative) = self.row_paths(place, &path);
                let menu = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                    let menu = menu
                        .action_context(focus.clone())
                        .when(!is_dir, |menu| {
                            menu.item(crate::panels::asset::open_externally_item(full.clone())).separator()
                        })
                        .menu("Copy path", Box::new(CopyPath { path: full.clone() }))
                        .when_some(relative.clone(), |menu, path| {
                            menu.menu("Copy relative path", Box::new(CopyPath { path }))
                        });
                    match item {
                        Some(project) => menu
                            .separator()
                            .menu("Remove from project", Box::new(RemoveItem { project, item: full.clone() })),
                        None => menu,
                    }
                };
                let row = row_div.child(pill);
                // An item's own row: its full path.
                let row = match item {
                    Some(_) => {
                        let text: SharedString = path.display().to_string().into();
                        row.tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                        })
                    }
                    None => row,
                };
                row.context_menu(menu).into_any_element()
            }
            Row::Placeholder { .. } => unreachable!("placeholders have no key"),
        }
    }

    /// A directory row's badges after its `name`, in the table's order:
    /// branch, `↑` and counts, operation, `slow`, dot. Fitted to the list's
    /// width as last laid out ([`row::fit`]).
    fn render_badges(
        &self,
        pill: Div,
        name: &str,
        badges: RowBadges,
        depth: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Div, DrawnRow) {
        let theme = cx.theme();
        let style = window.text_style();
        let measure = |text: &str, size: Pixels| {
            if text.is_empty() {
                return px(0.);
            }
            window.text_system().layout_line(text, size, &[style.to_run(text.len())], None).width
        };
        let counts = &badges.counts;
        let counts_width = if counts.is_empty() {
            px(0.)
        } else {
            counts.iter().map(|(_, text)| GAP + measure(text, BADGE_TEXT)).fold(px(0.), |a, b| a + b)
        };
        let fixed = badges.operation.map_or(px(0.), |op| GAP + measure(op.label(), BADGE_TEXT))
            + if badges.slow { GAP + measure("slow", BADGE_TEXT) } else { px(0.) }
            + if badges.dot.is_some() { GAP + DOT_SIZE + GAP } else { px(0.) };
        let widths = Widths {
            name: measure(name, NAME_TEXT),
            branch: badges.branch.as_deref().map_or(px(0.), |branch| GAP + measure(branch, BADGE_TEXT)),
            counts: counts_width,
            fixed,
        };
        // The pill's insets, chevron, icon and their gaps; before the
        // list's first layout, room for everything.
        let width = self.scroll.0.borrow().base_handle.bounds().size.width;
        let available = if width > px(0.) {
            width
                - ROW_INSET * 2.
                - px(2.)
                - ROW_PAD_LEFT
                - INDENT * depth as f32
                - px(4.)
                - CHEVRON_WIDTH
                - ICON_SIZE
                - GAP * 2.
        } else {
            Pixels::MAX
        };
        let fit = row::fit(available, widths);
        let badge = || div().flex_shrink_0().text_size(BADGE_TEXT);
        let drawn = DrawnRow {
            branch: badges.branch.clone().map(|branch| (branch, fit.branch < widths.branch)),
            counts: if fit.counts { counts.iter().map(|(_, text)| text.clone()).collect() } else { Vec::new() },
            operation: badges.operation.map(|op| (op.label(), theme.danger)),
            dot: badges.dot.map(|dot| dot.color(theme)),
        };
        let words: SharedString = badges.words.into();
        let pill = pill
            .when_some(badges.branch, |this, branch| {
                // The measured width, plus a pixel against rounding.
                this.child(
                    badge()
                        .min_w_0()
                        .max_w(fit.branch - GAP + px(1.))
                        .truncate()
                        .text_color(theme.muted_foreground)
                        .child(branch),
                )
            })
            .when(fit.counts && !counts.is_empty(), |this| {
                this.child(
                    h_flex()
                        .id("counts")
                        .flex_shrink_0()
                        .gap(GAP)
                        .text_size(BADGE_TEXT)
                        .children(
                            counts.iter().map(|(count, text)| div().text_color(count.color(theme)).child(text.clone())),
                        )
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(words.clone()).build(window, cx)
                        }),
                )
            })
            .when_some(badges.operation, |this, op| this.child(badge().text_color(theme.danger).child(op.label())))
            .when(badges.slow, |this| this.child(badge().italic().text_color(theme.muted_foreground).child("slow")))
            .when_some(badges.dot, |this, dot| this.child(git_dot(dot, cx).mr_1()));
        (pill, drawn)
    }

    /// `project`'s indicator at its header's right edge (spec 010 R6): a
    /// session badge with its glyph, or a Git dot as a folder row draws
    /// it, with the counts in its tooltip. Its id, `project-indicator:<id>`,
    /// holds the badge's (`badge-project:<id>:<name>`) or `dot-project:<id>`.
    /// `last` on the row, it lines up with the folder rows' dots.
    fn render_indicator(&self, project: ProjectId, last: bool, cx: &App) -> Option<AnyElement> {
        let (indicator, tooltip) = self.project_indicator(project, cx)?;
        let key = project.to_string();
        let shown = match indicator {
            Indicator::Badge(badge) => badges::badge_alone("project", &key, badge, cx).into_any_element(),
            Indicator::Dot(dot) => git_dot(dot, cx)
                .id(SharedString::from(format!("dot-project:{key}")))
                .role(Role::Image)
                .aria_label("Repository changed")
                .test_support()
                .into_any_element(),
        };
        let tooltip = SharedString::from(tooltip);
        Some(
            div()
                .id(SharedString::from(format!("project-indicator:{key}")))
                .flex_none()
                .flex()
                .items_center()
                .when(last, |this| this.mr_1())
                .child(shown)
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                })
                .test_support()
                .into_any_element(),
        )
    }

    /// The minimized Inbox's strip, while it has rows (spec 010 R5.3):
    /// `INBOX`, its totals and `▸`. A click brings the Inbox back and
    /// focuses it.
    fn render_inbox_strip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let counts = inbox::strip(cx)?;
        let theme = cx.theme();
        Some(
            h_flex()
                .id("inbox-strip")
                .test_support()
                .h(ROW_HEIGHT)
                .flex_shrink_0()
                .pl_3()
                .pr_2()
                .gap_1()
                .border_b_1()
                .border_color(theme.border.opacity(0.6))
                .text_size(px(11.))
                .font_semibold()
                .text_color(theme.muted_foreground)
                .cursor_pointer()
                .hover(|this| this.bg(theme.list_hover))
                .child(div().flex_shrink_0().child("INBOX"))
                .child(inbox::render_counts("inbox-strip", counts, cx))
                .child(div().flex_1())
                .child(div().flex_shrink_0().child("▸"))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.dispatch(FocusInbox, window, cx))),
        )
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_on = tab::TabFilter::get(cx).is_some_and(|filter| filter.on);
        let theme = cx.theme();
        h_flex()
            .h(px(30.))
            .flex_shrink_0()
            .pl_3()
            .pr_1()
            .gap_1()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .text_size(px(11.))
                    .font_semibold()
                    .text_color(theme.muted_foreground)
                    .child(div().flex_shrink_0().child("PROJECTS"))
                    // Focus mode, in words as well as by its button (spec 008 R4.1).
                    .when(focus_on, |this| {
                        this.child(div().min_w_0().truncate().text_color(theme.primary).child("· FOCUS"))
                    }),
            )
            .child(
                Button::new("explorer-new-project")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .tooltip("New project…")
                    .on_click(cx.listener(|this, _, window, cx| this.dispatch(NewProject, window, cx))),
            )
            .child(
                Button::new("explorer-focus")
                    .ghost()
                    .xsmall()
                    .icon(Icon::default().data(tab::FOCUS_SVG))
                    .selected(focus_on)
                    .toggled(focus_on)
                    .tooltip_with_action("Focus", &ToggleFocusMode, None)
                    .on_click(cx.listener(|this, _, window, cx| this.dispatch(ToggleFocusMode, window, cx))),
            )
            .child(
                Button::new("explorer-changed-only")
                    .ghost()
                    .xsmall()
                    .icon(Icon::default().data(FILE_DIFF_SVG))
                    .selected(self.changed_only)
                    .toggled(self.changed_only)
                    .tooltip("Changed only")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let on = !this.changed_only;
                        this.set_changed_only(on, cx);
                    })),
            )
            .child(
                Button::new("explorer-collapse-all")
                    .ghost()
                    .xsmall()
                    .icon(Icon::default().data(CHEVRONS_DOWN_UP_SVG))
                    .tooltip("Collapse All")
                    .on_click(cx.listener(|this, _, window, cx| this.on_collapse_all(&CollapseAll, window, cx))),
            )
            .child(
                Button::new("explorer-refresh")
                    .ghost()
                    .xsmall()
                    .icon(IconName::RefreshCw)
                    .tooltip("Refresh")
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_all(cx))),
            )
    }
}

impl ProjectsPanel {
    /// With no project: a line of text and New project…. With projects
    /// and Changed only on, nothing has changed (spec 007 R2.3).
    fn render_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let any_project = Projects::global(cx).is_some_and(|projects| !projects.read(cx).projects().is_empty());
        if self.changed_only && any_project {
            return v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .px_4()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("No changes")
                .into_any_element();
        }
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .px_4()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("No project yet")
            .child(
                Button::new("explorer-empty-new-project")
                    .small()
                    .label("New project…")
                    .on_click(cx.listener(|this, _, window, cx| this.dispatch(NewProject, window, cx))),
            )
            .into_any_element()
    }
}

/// A project's name being edited in its row.
struct Rename {
    project: ProjectId,
    input: Entity<InputState>,
    _subscription: Subscription,
}

/// Make `project` the current one (spec 008 R4.3), after this update.
pub fn make_current(project: Option<ProjectId>, window: &mut Window, cx: &mut App) {
    if let Some(project) = project {
        window.defer(cx, move |window, cx| {
            workspace::update_workspace(window, cx, |ws, _, cx| ws.set_current_project(Some(project), cx));
        });
    }
}

/// Dispatch `action` from `focus`, after this update: a handler that
/// touches the dispatching panel would otherwise re-enter it.
fn dispatch_from(focus: &FocusHandle, action: impl Action, window: &mut Window, cx: &mut App) {
    let focus = focus.clone();
    window.defer(cx, move |window, cx| focus.dispatch_action(&action, window, cx));
}

/// Go where a click on session `id`'s row goes, from the Projects panel or
/// the Inbox (spec 008 R4.3, R1.2; spec 010 R4.1): make its project
/// current, then focus its tab, else show it in the preview tab when
/// `preview` (else in Utilities). Dispatched from `focus`. Changes no
/// status.
pub fn go_to_session(id: u64, preview: bool, focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    make_current(Sessions::global(cx).read(cx).get(id).and_then(|session| session.read(cx).spec.project), window, cx);
    dispatch_from(focus, ShowSession { id, preview }, window, cx);
}

/// A Git dot, as a directory row draws it.
fn git_dot(dot: Dot, cx: &App) -> Div {
    div().size(DOT_SIZE).rounded_full().flex_shrink_0().bg(dot.color(cx.theme()).opacity(0.8))
}

/// Whether `row` is the one `key` names.
fn row_is(row: &Row, key: &RowKey) -> bool {
    match (row, key) {
        (Row::Project { project }, RowKey::Project(id)) => project == id,
        (Row::Session { session, .. }, RowKey::Session(id)) => session == id,
        (Row::Node { place, path, .. }, RowKey::Node(id, p)) => place == id && path == p,
        _ => false,
    }
}

/// Icon for a row. Directories use Kit's folder icons; a few file kinds
/// get Lucide icons embedded below (Kit's default asset bundle has only
/// `File` and `FileText`).
fn file_icon(name: &str, is_dir: bool, expanded: bool) -> Icon {
    if is_dir {
        return Icon::new(if expanded { IconName::FolderOpen } else { IconName::Folder });
    }
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" | "txt" | "rst" => Icon::new(IconName::FileText),
        "rs" | "java" | "kt" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "h" | "cpp" | "cs" | "rb"
        | "sh" | "toml" | "json" | "yaml" | "yml" | "xml" | "html" | "css" => Icon::default().data(FILE_CODE_SVG),
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" => Icon::default().data(FILE_IMAGE_SVG),
        _ => Icon::new(IconName::File),
    }
}

// Lucide icons, embedded because Kit's default asset bundle does not
// include them. Copyright (c) Lucide Icons and Contributors; ISC License,
// https://lucide.dev.
const FILE_CODE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10 12.5 8 15l2 2.5"/><path d="m14 12.5 2 2.5-2 2.5"/></svg>"#;
const FILE_IMAGE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><circle cx="10" cy="12" r="2"/><path d="m20 17-1.296-1.296a2.41 2.41 0 0 0-3.408 0L9 22"/></svg>"#;
/// Lucide's `file-diff`, for Changed only.
const FILE_DIFF_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M9 10h6"/><path d="M12 13V7"/><path d="M9 17h6"/></svg>"#;
const CHEVRONS_DOWN_UP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 20 5-5 5 5"/><path d="m7 4 5 5 5-5"/></svg>"#;

impl ScrynePanel for ProjectsPanel {
    fn key(&self) -> SharedString {
        super::EXPLORER_KEY.into()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::Explorer
    }
    fn label(&self, _cx: &App) -> SharedString {
        "Projects".into()
    }
    fn detail(&self, cx: &App) -> SharedString {
        let count = Projects::global(cx).map_or(0, |projects| projects.read(cx).projects().len());
        match count {
            0 => "no project".into(),
            1 => "1 project".into(),
            n => format!("{n} projects").into(),
        }
    }
}

impl EventEmitter<PanelEvent> for ProjectsPanel {}

impl Focusable for ProjectsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for ProjectsPanel {
    fn panel_name(&self) -> &'static str {
        EXPLORER_PANEL
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self.panel_name());
        // The projects live in `workspace.json`; the layout keeps the view.
        state.info = PanelInfo::panel(self.view_state());
        state
    }
}

impl Panel for ProjectsPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Kit's X stays: closing the Projects panel asks nothing.
        let title = h_flex().id("tab-explorer").gap_1p5().child(self.label(cx));
        super::tab::chrome(self.key(), title, super::tab::TabFlags::default(), false, super::tab::no_items, cx)
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for ProjectsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows.len();
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::on_select_prev))
            .on_action(cx.listener(Self::on_select_next))
            .on_action(cx.listener(Self::on_select_first))
            .on_action(cx.listener(Self::on_select_last))
            .on_action(cx.listener(Self::on_page_up))
            .on_action(cx.listener(Self::on_page_down))
            .on_action(cx.listener(Self::on_expand))
            .on_action(cx.listener(Self::on_collapse))
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_collapse_all))
            .on_action(cx.listener(Self::on_refresh))
            .on_action(cx.listener(Self::on_add_items))
            .on_action(cx.listener(Self::on_rename_project))
            .on_action(cx.listener(Self::on_remove_item))
            .on_action(cx.listener(Self::on_copy_path))
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .children(self.render_inbox_strip(cx))
            .child(self.render_header(cx))
            .when(self.rows.is_empty(), |this| this.child(self.render_empty(cx)))
            .when(!self.rows.is_empty(), |this| {
                this.child(
                    div()
                        .id("explorer-rows")
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .py_1()
                        .child(
                            uniform_list("explorer-list", rows, cx.processor(Self::render_rows))
                                .size_full()
                                .track_scroll(&self.scroll),
                        )
                        .vertical_scrollbar(&self.scroll),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::relative_path;

    #[test]
    fn a_rows_relative_path_is_from_its_item() {
        let root = Path::new("/w/scryne");
        assert_eq!(relative_path(root, Path::new("/w/scryne/app/src/main.rs")), Some(PathBuf::from("app/src/main.rs")));
        assert_eq!(relative_path(root, root), None, "the item's own row");
        assert_eq!(relative_path(root, Path::new("/w/other/a.rs")), None);
    }
}
