//! The workspace window: title bar, dock area, status bar, and the actions
//! that move between panels.
//!
//! The dock area is the only record of which panels exist and where.
//! [`Workspace::panels`] walks it on demand instead of mirroring it in a
//! second registry, so closing a tab, dragging it to another dock, or loading
//! a layout can never leave a stale entry behind.

pub mod badges;
mod browser;
mod chrome;
pub mod daemon;
pub mod focus;
pub mod folders;
mod inbox;
mod layout;
pub mod new_project;
pub mod new_session;
pub mod preview;
pub mod projects;
pub mod quit;
mod routing;
mod skin;
pub mod splits;
pub mod tabs;
pub mod window_state;

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::component::{
    ActiveTheme as _, Placement, WindowExt as _,
    dock::{
        BasePanelView, DockArea, DockEvent, DockLayout, DockPlacement, DockSkin, InsertTarget, NodeId, PaneNode,
        PaneRef, PanelEvent, PanelId, ToggleZoom, panel_handle,
    },
};
use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext, BorrowAppContext, Context, Entity, EntityId, FocusHandle, Focusable,
    Global, InteractiveElement, IntoElement, KeyBinding, ParentElement, PathPromptOptions, PromptLevel, Render,
    SharedString, Styled, Subscription, Task, WeakEntity, Window, div, px,
};

use self::{
    folders::display_path,
    projects::{ProjectId, Projects, ProjectsFile},
    window_state::SavedWindow,
};
use crate::{
    actions::{
        CloseTab, EditProfiles, FocusInbox, MinimizeInbox, NewProject, NewSession, NewTerminal, NextAttention,
        OpenFile, OpenPicker, Quit, ReloadSettings, RemoveProject, ResetLayout, SaveLayout, ShowSession, StepFile,
        ToggleExplorer, ToggleFocusMode, ToggleTheme, ToggleUtilities,
    },
    attention::{self, Attention, AttentionEntry},
    config::ConfigError,
    panels::{
        AssetPanel, BrowserPanel, EXPLORER_KEY, FilePanel, ImagePanel, InboxPanel, PanelKind, ProjectsPanel,
        ScrynePanel, TerminalPanel,
        file::FileMode,
        route::Intent,
        tab::{TabFilter, TabFlags},
    },
    picker::Picker,
    platform::{self, primary},
    sessions::{Sessions, ShellSpec, TerminalSession, launch},
};

pub use layout::{LAYOUT_VERSION, default_layout_path};

/// Key context of the workspace root element; every workspace binding is
/// scoped to it.
pub const KEY_CONTEXT: &str = "Workspace";

/// Workspace key bindings.
///
/// GPUI picks among the bindings for a keystroke by the depth of the context
/// that matched, deepest first (`Keymap::resolve_bindings_for_input` in
/// gpui-pre 0.3.10). A binding with no context counts as the deepest, so it
/// beats every panel; that is why these are scoped to "Workspace", which
/// sits above every panel. At equal depth the binding added later wins. A
/// `NoAction` binding hides every binding it out-ranks for that keystroke, so
/// the terminal's `NoAction` overrides for ctrl-w, ctrl-k, ctrl-b and ctrl-q
/// in "`ScryneTerminal`" (deeper than "Workspace") hand those keys to the shell
/// whatever the registration order. Actions are dispatched before
/// `on_key_down`, so without them the terminal would never see the keys.
///
/// On Linux and Windows each ctrl-letter shortcut that a shell or TUI needs
/// has a ctrl-shift alternate that works in terminals too. On macOS the
/// shortcuts use cmd, which terminals do not take, so no alternates. The
/// plain shortcut is added last so that it is the one hints show wherever it
/// works (see `chrome::title_bar`).
pub fn init(cx: &mut App) {
    layout::register_panels(cx);
    let ctx = Some(KEY_CONTEXT);
    if !platform::MACOS {
        cx.bind_keys([
            KeyBinding::new("ctrl-shift-k", OpenPicker, ctx),
            KeyBinding::new("ctrl-shift-b", ToggleExplorer, ctx),
            KeyBinding::new("ctrl-shift-q", Quit, ctx),
        ]);
    }
    cx.bind_keys([
        KeyBinding::new(primary!("k"), OpenPicker, ctx),
        KeyBinding::new("ctrl-`", ToggleUtilities, ctx),
        KeyBinding::new(primary!("b"), ToggleExplorer, ctx),
        KeyBinding::new(primary!("shift-a"), NextAttention, ctx),
        KeyBinding::new(primary!("shift-t"), NewTerminal, ctx),
        KeyBinding::new(primary!("shift-n"), NewSession, ctx),
        KeyBinding::new(primary!("q"), Quit, ctx),
        KeyBinding::new(primary!("shift-w"), CloseTab, ctx),
        KeyBinding::new(primary!("shift-o"), ToggleFocusMode, ctx),
        KeyBinding::new(primary!("shift-i"), FocusInbox, ctx),
        KeyBinding::new(primary!("w"), CloseTab, ctx),
        KeyBinding::new("shift-escape", ToggleZoom, ctx),
    ]);
    // Kit's inspector (debug builds) binds ctrl-shift-i with no context,
    // which beats every context; the same binding added later takes the
    // key back for the Inbox (spec 010 R4.7).
    if !platform::MACOS {
        cx.bind_keys([KeyBinding::new("ctrl-shift-i", FocusInbox, None)]);
    }
    // Reached when Quit is dispatched where no workspace handles it (from an
    // element outside the workspace, or with nothing focused): route it to a
    // workspace so dirty documents are confirmed. Deferred, because the
    // window that dispatched it is still being updated.
    cx.on_action(|_: &Quit, cx| {
        cx.defer(|cx| match workspaces(cx).into_iter().next() {
            Some((window, workspace)) => {
                let quit = window.update(cx, |_, window, cx| {
                    workspace.update(cx, |workspace, cx| workspace.request_quit(window, cx))
                });
                if quit.is_err() {
                    cx.quit();
                }
            }
            None => cx.quit(),
        });
    });
}

/// Run `f` on the workspace in `window`, if it holds one: for a panel's tab
/// chrome, which has no handle on its workspace.
pub fn update_workspace<R>(
    window: &mut Window,
    cx: &mut App,
    f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
) -> Option<R> {
    let workspace = workspace_in(window, cx)?;
    Some(workspace.update(cx, |workspace, cx| f(workspace, window, cx)))
}

/// The workspace in `window`, if it holds one.
pub fn workspace_in(window: &Window, cx: &mut App) -> Option<Entity<Workspace>> {
    let handle = window.window_handle();
    workspaces(cx).into_iter().find(|(window, _)| *window == handle).map(|(_, workspace)| workspace)
}

/// Every workspace still open, with its window.
struct OpenWorkspaces(Vec<(AnyWindowHandle, WeakEntity<Workspace>)>);
impl Global for OpenWorkspaces {}

/// The open workspaces, oldest first, with their windows.
pub fn workspaces(cx: &mut App) -> Vec<(AnyWindowHandle, Entity<Workspace>)> {
    let Some(open) = cx.try_global::<OpenWorkspaces>() else {
        return Vec::new();
    };
    let live: Vec<_> = open.0.iter().filter_map(|(window, workspace)| Some((*window, workspace.upgrade()?))).collect();
    cx.set_global(OpenWorkspaces(live.iter().map(|(w, e)| (*w, e.downgrade())).collect()));
    live
}

/// Save every workspace's layout and quit without asking: for SIGTERM and
/// SIGINT, where nobody may be there to answer. The app-quit hook names any
/// unsaved documents on stderr.
pub fn quit_without_prompt(cx: &mut App) {
    for (_, workspace) in workspaces(cx) {
        workspace.update(cx, |workspace, cx| workspace.quit_cleanup(cx));
    }
    cx.quit();
}

/// Width of the left dock in the default layout.
pub const LEFT_DOCK_WIDTH: f32 = 340.;

/// Human name of a dock region, as the picker and status bar show it: by
/// position, since any panel can move to any region.
pub fn area_name(placement: DockPlacement) -> &'static str {
    match placement {
        DockPlacement::Center => "Main",
        DockPlacement::Left => "Left",
        DockPlacement::Bottom => "Bottom",
        DockPlacement::Right => "Right",
    }
}

/// `detail` relative to its workspace folder when it is a path in one.
pub fn relative_to_folders(detail: &str, folders: &[PathBuf]) -> SharedString {
    skin::relative_detail(detail, folders)
}

/// A typed handle to one of the Scryne panels the dock holds.
#[derive(Clone)]
pub enum PanelEntity {
    Terminal(Entity<TerminalPanel>),
    File(Entity<FilePanel>),
    Image(Entity<ImagePanel>),
    Asset(Entity<AssetPanel>),
    Explorer(Entity<ProjectsPanel>),
    Inbox(Entity<InboxPanel>),
    Browser(Entity<BrowserPanel>),
}

impl std::fmt::Debug for PanelEntity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, id) = match self {
            Self::Terminal(e) => ("Terminal", e.entity_id()),
            Self::File(e) => ("File", e.entity_id()),
            Self::Image(e) => ("Image", e.entity_id()),
            Self::Asset(e) => ("Asset", e.entity_id()),
            Self::Explorer(e) => ("Explorer", e.entity_id()),
            Self::Inbox(e) => ("Inbox", e.entity_id()),
            Self::Browser(e) => ("Browser", e.entity_id()),
        };
        write!(f, "{kind}({id:?})")
    }
}

impl PanelEntity {
    /// Recover the typed panel behind a dock view, or `None` for a view that
    /// is not one of ours (a placeholder, say).
    pub fn from_view(view: AnyView) -> Option<Self> {
        let view = match view.downcast::<TerminalPanel>() {
            Ok(panel) => return Some(Self::Terminal(panel)),
            Err(view) => view,
        };
        let view = match view.downcast::<FilePanel>() {
            Ok(panel) => return Some(Self::File(panel)),
            Err(view) => view,
        };
        let view = match view.downcast::<ImagePanel>() {
            Ok(panel) => return Some(Self::Image(panel)),
            Err(view) => view,
        };
        let view = match view.downcast::<AssetPanel>() {
            Ok(panel) => return Some(Self::Asset(panel)),
            Err(view) => view,
        };
        let view = match view.downcast::<ProjectsPanel>() {
            Ok(panel) => return Some(Self::Explorer(panel)),
            Err(view) => view,
        };
        let view = match view.downcast::<InboxPanel>() {
            Ok(panel) => return Some(Self::Inbox(panel)),
            Err(view) => view,
        };
        view.downcast::<BrowserPanel>().ok().map(Self::Browser)
    }

    fn with<R>(&self, cx: &App, f: impl FnOnce(&dyn ScrynePanel) -> R) -> R {
        match self {
            Self::Terminal(panel) => f(panel.read(cx)),
            Self::File(panel) => f(panel.read(cx)),
            Self::Image(panel) => f(panel.read(cx)),
            Self::Asset(panel) => f(panel.read(cx)),
            Self::Explorer(panel) => f(panel.read(cx)),
            Self::Inbox(panel) => f(panel.read(cx)),
            Self::Browser(panel) => f(panel.read(cx)),
        }
    }

    pub fn key(&self, cx: &App) -> SharedString {
        self.with(cx, |panel| panel.key())
    }

    /// What the panel's session needs of the owner, if it is a session that
    /// does.
    pub fn attention(&self, cx: &App) -> Option<AttentionEntry> {
        match self {
            Self::Terminal(panel) => panel.read(cx).session().read(cx).attention(),
            _ => None,
        }
    }

    pub fn kind(&self) -> PanelKind {
        match self {
            Self::Terminal(_) => PanelKind::Terminal,
            Self::File(_) | Self::Image(_) | Self::Asset(_) => PanelKind::File,
            Self::Explorer(_) => PanelKind::Explorer,
            Self::Inbox(_) => PanelKind::Inbox,
            Self::Browser(_) => PanelKind::Browser,
        }
    }

    /// The name the workspace shows for the panel.
    pub fn label(&self, cx: &App) -> SharedString {
        self.with(cx, |panel| panel.label(cx))
    }

    /// The panel's detail. A named terminal whose program set a title shows
    /// that title (usually `user@host: cwd`), which says more than the spec.
    pub fn detail(&self, cx: &App) -> SharedString {
        if let Self::Terminal(panel) = self {
            let session = panel.read(cx).session().read(cx);
            let named = !session.spec.title.is_empty();
            if let Some(title) = session.program_title().filter(|title| named && *title != session.spec.title) {
                return title;
            }
        }
        self.with(cx, |panel| panel.detail(cx))
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self {
            Self::Terminal(panel) => panel.read(cx).focus_handle(cx),
            Self::File(panel) => panel.read(cx).focus_handle(cx),
            Self::Image(panel) => panel.read(cx).focus_handle(cx),
            Self::Asset(panel) => panel.read(cx).focus_handle(cx),
            Self::Explorer(panel) => panel.read(cx).focus_handle(cx),
            Self::Inbox(panel) => panel.read(cx).focus_handle(cx),
            Self::Browser(panel) => panel.read(cx).focus_handle(cx),
        }
    }

    /// The dock handle for this panel, as the dock area stores it.
    pub fn dock_handle(&self) -> Arc<dyn BasePanelView> {
        match self {
            Self::Terminal(panel) => panel_handle(panel.clone()),
            Self::File(panel) => panel_handle(panel.clone()),
            Self::Image(panel) => panel_handle(panel.clone()),
            Self::Asset(panel) => panel_handle(panel.clone()),
            Self::Explorer(panel) => panel_handle(panel.clone()),
            Self::Inbox(panel) => panel_handle(panel.clone()),
            Self::Browser(panel) => panel_handle(panel.clone()),
        }
    }

    /// The dock's id for the panel.
    pub fn panel_id(&self) -> PanelId {
        PanelId::from(match self {
            Self::Terminal(p) => p.entity_id(),
            Self::File(p) => p.entity_id(),
            Self::Image(p) => p.entity_id(),
            Self::Asset(p) => p.entity_id(),
            Self::Explorer(p) => p.entity_id(),
            Self::Inbox(p) => p.entity_id(),
            Self::Browser(p) => p.entity_id(),
        })
    }

    /// The tab's flags; the Projects panel, the Inbox and the browser have none.
    pub fn flags(&self, cx: &App) -> TabFlags {
        match self {
            Self::Terminal(panel) => panel.read(cx).flags(),
            Self::File(panel) => panel.read(cx).flags(),
            Self::Image(panel) => panel.read(cx).flags(),
            Self::Asset(panel) => panel.read(cx).flags(),
            Self::Explorer(_) | Self::Inbox(_) | Self::Browser(_) => TabFlags::default(),
        }
    }

    /// Make the tab the preview, or an ordinary tab.
    pub fn set_preview(&self, preview: bool, cx: &mut App) {
        match self {
            Self::Terminal(panel) => panel.update(cx, |panel, cx| panel.set_preview(preview, cx)),
            Self::File(panel) => panel.update(cx, |panel, cx| panel.set_preview(preview, cx)),
            Self::Image(panel) => panel.update(cx, |panel, cx| panel.set_preview(preview, cx)),
            Self::Asset(panel) => panel.update(cx, |panel, cx| panel.set_preview(preview, cx)),
            Self::Explorer(_) | Self::Inbox(_) | Self::Browser(_) => {}
        }
    }

    /// Pin the tab, or unpin it.
    pub fn set_pinned(&self, pinned: bool, cx: &mut App) {
        match self {
            Self::Terminal(panel) => panel.update(cx, |panel, cx| panel.set_pinned(pinned, cx)),
            Self::File(panel) => panel.update(cx, |panel, cx| panel.set_pinned(pinned, cx)),
            Self::Image(panel) => panel.update(cx, |panel, cx| panel.set_pinned(pinned, cx)),
            Self::Asset(panel) => panel.update(cx, |panel, cx| panel.set_pinned(pinned, cx)),
            Self::Explorer(_) | Self::Inbox(_) | Self::Browser(_) => {}
        }
    }

    /// The file a file or image panel shows.
    pub fn file_path(&self, cx: &App) -> Option<PathBuf> {
        match self {
            Self::File(panel) => Some(panel.read(cx).path().clone()),
            Self::Image(panel) => Some(panel.read(cx).path().clone()),
            Self::Asset(panel) => Some(panel.read(cx).path().clone()),
            _ => None,
        }
    }
}

/// One panel as the workspace sees it: identity, where it lives, and whether
/// the person can currently see it.
#[derive(Clone, Debug)]
pub struct PanelInfo {
    pub key: SharedString,
    pub kind: PanelKind,
    pub label: SharedString,
    pub detail: SharedString,
    pub placement: DockPlacement,
    pub panel_id: PanelId,
    /// The tab group holding the panel.
    pub group: NodeId,
    /// The displayed tab of its group.
    pub selected: bool,
    /// Selected, and its region is open.
    pub visible: bool,
    pub attention: Option<AttentionEntry>,
    pub entity: PanelEntity,
}

/// Where [`Workspace::move_panel_to`] puts a panel.
#[derive(Clone, Debug, PartialEq)]
pub enum MoveTarget {
    /// The first tab group of a region (created if the region is empty).
    Region(DockPlacement),
    /// A new tab group to the right of the group holding this panel key.
    SplitRightOf(SharedString),
    /// A new tab group below the group holding this panel key.
    SplitBelow(SharedString),
}

/// Where a workspace keeps its state, and the folder named on the command
/// line.
pub struct WorkspaceOptions {
    /// Selected in the first project holding it, else in a new project of
    /// its own (see [`Projects::open_path`]).
    pub folder: Option<PathBuf>,
    /// The layout file; `None` neither loads nor saves a layout.
    pub layout_path: Option<PathBuf>,
    /// `workspace.json`; `None` neither loads nor saves the projects.
    pub folders_path: Option<PathBuf>,
}

pub struct Workspace {
    projects: Entity<Projects>,
    dock_area: Entity<DockArea>,
    skin: Rc<DockSkin>,
    focus_handle: FocusHandle,
    picker: Entity<Picker>,
    /// Where the layout is persisted; `None` disables persistence.
    layout_path: Option<PathBuf>,
    last_saved: Option<String>,
    save_task: Option<Task<()>>,
    /// The Explorer whose view changes (expansion) are saved, and that
    /// subscription.
    explorer_watch: Option<(EntityId, Subscription)>,
    /// The window's bounds and mode, saved with the layout.
    window: Option<SavedWindow>,
    /// The last panel that held focus, for the status bar and for choosing
    /// the tab group a newly opened file joins.
    last_active: Option<SharedString>,
    /// The New project dialog, while it may be open.
    new_project: Option<WeakEntity<new_project::NewProjectDialog>>,
    /// The session the default layout started, reused by
    /// [`Self::reset_layout`] so resetting never orphans a running shell.
    default_session: Option<Entity<TerminalSession>>,
    /// The center tab group that last held a focused agent session, where
    /// new agent sessions open.
    last_agent_group: Option<NodeId>,
    /// Sessions some panel showed after the last layout change, to notice a
    /// closed tab (see [`Self::on_layout_changed`]).
    shown_sessions: BTreeSet<u64>,
    /// The "quit with unsaved changes?" prompt, while it is open.
    /// The terminal that last got a focus count, so that it gets one only
    /// when focus arrives.
    focus_counted: Option<SharedString>,
    /// The open quit prompt, cleared when it closes.
    quit_prompt: Option<quit::QuitPrompt>,
    /// The open prompt about unsaved files that closing tabs raised.
    close_prompt: Option<tabs::ClosePrompt>,
    /// The session the open End session prompt asks about.
    end_prompt: Option<SharedString>,
    /// The center group that last held a focused session or file, where a
    /// file or a preview opens.
    last_center_group: Option<NodeId>,
    /// Each preview tab's group at the last layout change, to notice a
    /// preview dragged to another group (see [`preview::dragged`]).
    preview_groups: HashMap<SharedString, NodeId>,
    /// Focus mode and the current project (spec 008 R4).
    focus: focus::FocusState,
    /// The focused element when the browser was last presented (see
    /// [`Self::present_browser`]).
    browser_focus_seen: Option<FocusHandle>,
    /// Whether the window has drawn a frame: before its first one there is
    /// no focus path to read overlays from (see [`Self::present_browser`]).
    frame_drawn: bool,
    /// The last focused panel other than the Inbox, where leaving the Inbox
    /// returns (spec 010 R4.6, R4.7).
    before_inbox: Option<SharedString>,
    /// The status bar's message, and the task that clears it.
    message: Option<(SharedString, Task<()>)>,
    /// The Inbox whose rows and view changes are followed, and those
    /// subscriptions (spec 010 R5).
    inbox_watch: Option<(EntityId, Vec<Subscription>)>,
    /// The Inbox's slot as last seen or set, to tell the owner's drag
    /// (spec 010 R5.2).
    inbox_slot: crate::panels::inbox::size::Slot,
    /// Daemons of other levels that refused this UI (spec 011 R9.5).
    refusals: Vec<crate::sessions::daemon::Refusal>,
    /// The open Stop scryned… prompt, with what it lists.
    stop_prompt: Option<crate::sessions::daemon::StopPlan>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    /// The workspace of the saved projects, with `folder` (from the command
    /// line) selected. The layout is restored from [`default_layout_path`],
    /// else the default layout is built.
    pub fn new(folder: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let options = WorkspaceOptions {
            folder,
            layout_path: Some(default_layout_path()),
            folders_path: Some(crate::paths::folders_file()),
        };
        Self::open(options, window, cx)
    }

    /// A workspace whose one project holds `root`, saving no projects;
    /// `layout_path` `None` neither loads nor saves a layout. For the trial.
    pub fn with_layout_path(
        root: PathBuf,
        layout_path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::open(WorkspaceOptions { folder: Some(root), layout_path, folders_path: None }, window, cx)
    }

    pub fn open(options: WorkspaceOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let WorkspaceOptions { folder, layout_path, folders_path } = options;
        let folder = folder.map(|folder| folder.canonicalize().unwrap_or(folder));
        let saved = folders_path.as_deref().and_then(ProjectsFile::load);
        let first_run = saved.is_none();
        let migrated = saved.as_ref().is_some_and(|file| !file.is_current());
        // The config's `folders` seed only a first run.
        let seed = if first_run && folders_path.is_some() {
            existing_dirs(crate::config::settings(cx).folders.iter().cloned())
        } else {
            Vec::new()
        };
        let mut projects = Projects::new(saved, seed, folders_path);
        let opened = folder.map(|folder| (projects.open_path(&folder), folder));
        if (first_run || migrated || opened.is_some())
            && let Err(err) = projects.save()
        {
            eprintln!("scryne: could not save the projects: {err:#}");
        }
        let projects = Projects::set_global(projects, cx);
        let (dock_area, skin) = skin::dock_area(window, cx);
        let picker = {
            let workspace = cx.weak_entity();
            cx.new(|cx| Picker::new(workspace, window, cx))
        };

        let subscriptions = vec![
            cx.subscribe_in(&dock_area, window, |this, _, event: &DockEvent, window, cx| {
                if let DockEvent::LayoutChanged = event {
                    this.watch_explorer(window, cx);
                    this.on_inbox_layout(window, cx);
                    this.on_layout_changed(cx);
                    this.keep_dragged_previews(cx);
                    this.keep_browser_docked(window, cx);
                    this.refresh_filter(cx);
                    this.schedule_save(cx);
                    cx.notify();
                }
            }),
            cx.observe(&Attention::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&crate::sessions::terminal::daemon_state(cx), |_, _, cx| cx.notify()),
            // A file's project follows the projects' items.
            cx.observe(&projects, |this, _, cx| {
                this.refresh_filter(cx);
                cx.notify();
            }),
            // A session renamed (see `TerminalSession::rename`) changes what
            // the layout saves.
            cx.observe(&Sessions::global(cx), |this, _, cx| this.schedule_save(cx)),
            cx.observe_window_bounds(window, |this, window, cx| {
                let saved = Some(SavedWindow::from_bounds(window.window_bounds()));
                if this.window != saved {
                    this.window = saved;
                    this.schedule_save(cx);
                }
            }),
        ];

        let mut this = Self {
            projects,
            dock_area,
            skin,
            focus_handle: cx.focus_handle(),
            picker,
            layout_path,
            last_saved: None,
            save_task: None,
            explorer_watch: None,
            window: Some(SavedWindow::from_bounds(window.window_bounds())),
            last_active: None,
            new_project: None,
            default_session: None,
            last_agent_group: None,
            shown_sessions: BTreeSet::new(),
            focus_counted: None,
            quit_prompt: None,
            close_prompt: None,
            end_prompt: None,
            last_center_group: None,
            preview_groups: HashMap::new(),
            focus: focus::FocusState::default(),
            browser_focus_seen: None,
            frame_drawn: false,
            before_inbox: None,
            message: None,
            inbox_watch: None,
            inbox_slot: crate::panels::inbox::size::Slot::default(),
            refusals: Vec::new(),
            stop_prompt: None,
            _subscriptions: subscriptions,
        };

        let restored = match this.layout_path.clone() {
            Some(path) if path.exists() => match std::fs::read_to_string(&path)
                .map_err(anyhow::Error::from)
                .and_then(|json| this.load_layout_json(&json, window, cx))
            {
                Ok(()) => true,
                Err(err) => {
                    eprintln!("scryne: ignoring saved layout {}: {err:#}", path.display());
                    false
                }
            },
            _ => false,
        };
        if !restored {
            this.build_default_layout(window, cx);
        }

        this.shown_sessions = this.shown_session_ids(cx);
        this.watch_explorer(window, cx);
        this.probe_scryned_once(window, cx);

        // Quitting cannot be refused from here; the Quit action and closing
        // the window ask about unsaved documents before it gets this far.
        cx.on_app_quit(|this, cx| {
            this.quit_cleanup(cx);
            let dirty = crate::documents::Documents::global(cx).read(cx).dirty_paths(cx);
            for path in dirty {
                eprintln!("scryne: quitting with unsaved changes to {}", path.display());
            }
            async {}
        })
        .detach();
        let workspace = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            workspace.update(cx, |workspace, cx| workspace.should_close_window(window, cx)).unwrap_or(true)
        });
        let entry = (window.window_handle(), cx.weak_entity());
        match cx.try_global::<OpenWorkspaces>() {
            Some(_) => cx.global_mut::<OpenWorkspaces>().0.push(entry),
            None => cx.set_global(OpenWorkspaces(vec![entry])),
        }
        cx.defer_in(window, move |this, window, cx| {
            this.focus_initial(window, cx);
            if let Some((project, folder)) = &opened {
                this.reveal_in_project(*project, folder, cx);
            }
            if let Some(err) = crate::config::take_startup_error(cx) {
                show_settings_error(&err, "Scryne started with no profiles.", window, cx);
            }
        });
        this
    }

    /// Every project's items, once each, in order.
    pub fn folders(&self, cx: &App) -> Vec<PathBuf> {
        self.projects.read(cx).items()
    }

    /// The projects.
    pub fn projects(&self) -> &Entity<Projects> {
        &self.projects
    }

    /// The Explorer, wherever it is.
    fn explorer(&self, cx: &App) -> Option<Entity<ProjectsPanel>> {
        self.panels(cx).into_iter().find_map(|info| match info.entity {
            PanelEntity::Explorer(explorer) => Some(explorer),
            _ => None,
        })
    }

    /// Select and reveal `path` in the Explorer, under `project`.
    pub fn reveal_in_project(&mut self, project: ProjectId, path: &Path, cx: &mut Context<Self>) {
        if let Some(explorer) = self.explorer(cx) {
            explorer.update(cx, |explorer, cx| {
                // The Explorer follows the projects on its next update; take
                // them now, so a project just made is there to reveal in.
                explorer.sync_projects(cx);
                explorer.reveal_for(path, Some(project), cx);
            });
        }
    }

    /// Reveal `path` in the Projects panel (spec R2.9): in the focused
    /// session's project when it holds the path, else in the first project
    /// that does. A path in no project gets a notice.
    pub fn reveal_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.active_panel(window, cx).and_then(|info| match &info.entity {
            PanelEntity::Terminal(panel) => panel.read(cx).session().read(cx).spec.project,
            _ => None,
        });
        let Some(explorer) = self.explorer(cx) else { return };
        if !explorer.update(cx, |explorer, cx| explorer.reveal_for(path, focused, cx)) {
            window.push_notification(format!("{} is in no project.", display_path(path, &self.folders(cx))), cx);
        }
    }

    /// The project `id`'s sessions.
    fn project_sessions(&self, id: ProjectId, cx: &App) -> Vec<Entity<TerminalSession>> {
        let sessions = Sessions::global(cx).read(cx).all();
        sessions.into_iter().filter(|session| session.read(cx).spec.project == Some(id)).collect()
    }

    /// Remove a project while none of its sessions runs (spec R2.5): close
    /// its exited sessions' tabs and forget them; open files stay. False,
    /// with nothing changed, while one runs.
    pub fn remove_project(&mut self, id: ProjectId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let sessions = self.project_sessions(id, cx);
        if sessions.iter().any(|session| session.read(cx).is_alive()) {
            return false;
        }
        let ids: BTreeSet<u64> = sessions.iter().map(|session| session.read(cx).id).collect();
        let tabs: Vec<Entity<TerminalPanel>> = self
            .panels(cx)
            .into_iter()
            .filter_map(|info| match info.entity {
                PanelEntity::Terminal(panel) if ids.contains(&panel.read(cx).session().read(cx).id) => Some(panel),
                _ => None,
            })
            .collect();
        self.dock_area.update(cx, |area, cx| {
            for tab in tabs {
                area.remove_panel(tab, window, cx);
            }
        });
        for session in ids {
            if let Err(err) = Sessions::close(session, cx) {
                window.push_notification(err, cx);
            }
        }
        self.projects.update(cx, |projects, cx| {
            projects.remove(id);
            projects.changed(cx);
        });
        true
    }

    /// What `scryne PATH` does (spec R1.9): select it in the first project
    /// holding it, else in a new project of its own. Returns the project.
    pub fn open_path_arg(&mut self, path: &Path, cx: &mut Context<Self>) -> ProjectId {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let project = self.projects.update(cx, |projects, cx| {
            let project = projects.open_path(&path);
            projects.changed(cx);
            project
        });
        self.reveal_in_project(project, &path, cx);
        project
    }

    /// Where a session starts when nothing says otherwise: the first folder,
    /// else the home directory.
    pub fn start_dir(&self, cx: &App) -> PathBuf {
        layout::start_dir(cx)
    }

    pub fn dock_area(&self) -> &Entity<DockArea> {
        &self.dock_area
    }

    /// The Kit skin, for changing dock appearance settings.
    pub fn skin(&self) -> &Rc<DockSkin> {
        &self.skin
    }

    pub fn picker(&self) -> &Entity<Picker> {
        &self.picker
    }

    // MARK: Panel enumeration

    /// Every Scryne panel in the dock, in layout order (center, left, bottom,
    /// right; depth-first within a region).
    pub fn panels(&self, cx: &App) -> Vec<PanelInfo> {
        let area = self.dock_area.read(cx);
        let mut out = Vec::new();
        for placement in [DockPlacement::Center, DockPlacement::Left, DockPlacement::Bottom, DockPlacement::Right] {
            let Some(tree) = area.layout(placement) else {
                continue;
            };
            let open = placement == DockPlacement::Center || area.is_dock_open(placement);
            tree.root().walk(&mut |node: &PaneNode| {
                let PaneRef::Tabs { panels, active_ix } = node.kind() else {
                    return;
                };
                for (ix, panel_id) in panels.iter().enumerate() {
                    let Some(view) = area.panel(*panel_id) else {
                        continue;
                    };
                    let Some(entity) = PanelEntity::from_view(view.view()) else {
                        continue;
                    };
                    let key = entity.key(cx);
                    let selected = ix == active_ix;
                    out.push(PanelInfo {
                        attention: entity.attention(cx),
                        key,
                        kind: entity.kind(),
                        label: entity.label(cx),
                        detail: entity.detail(cx),
                        placement,
                        panel_id: *panel_id,
                        group: node.id(),
                        selected,
                        visible: selected && open,
                        entity,
                    });
                }
            });
        }
        out
    }

    pub fn panel(&self, key: &str, cx: &App) -> Option<PanelInfo> {
        self.panels(cx).into_iter().find(|info| info.key == key)
    }

    /// The panel that holds keyboard focus, if any.
    pub fn focused_panel(&self, window: &Window, cx: &App) -> Option<PanelInfo> {
        self.panels(cx).into_iter().find(|info| info.entity.focus_handle(cx).contains_focused(window, cx))
    }

    /// The focused panel, or the one that last had focus.
    pub fn active_panel(&self, window: &Window, cx: &App) -> Option<PanelInfo> {
        self.focused_panel(window, cx).or_else(|| {
            let key = self.last_active.as_ref()?;
            self.panel(key, cx)
        })
    }

    // MARK: Docks

    pub fn is_dock_open(&self, placement: DockPlacement, cx: &App) -> bool {
        placement == DockPlacement::Center || self.dock_area.read(cx).is_dock_open(placement)
    }

    pub fn toggle_dock(&mut self, placement: DockPlacement, window: &mut Window, cx: &mut Context<Self>) {
        let had_focus = self.focused_panel(window, cx).is_some_and(|info| info.placement == placement);
        self.dock_area.update(cx, |area, cx| area.toggle_dock(placement, window, cx));
        if self.is_dock_open(placement, cx) {
            // Opening a dock is a request to work in it.
            // Not a tab focus mode hides.
            if let Some(info) = self
                .panels(cx)
                .into_iter()
                .find(|i| i.placement == placement && i.selected && TabFilter::shows(&i.key, cx))
            {
                info.entity.focus_handle(cx).focus(window, cx);
            }
        } else if had_focus {
            self.focus_center(window, cx);
        }
        cx.notify();
    }

    fn set_dock_open(&mut self, placement: DockPlacement, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if placement != DockPlacement::Center && self.is_dock_open(placement, cx) != open {
            self.dock_area.update(cx, |area, cx| area.toggle_dock(placement, window, cx));
        }
    }

    fn focus_center(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .panels(cx)
            .into_iter()
            // Not a tab focus mode hides, which would make its project current.
            .find(|info| info.placement == DockPlacement::Center && info.selected && TabFilter::shows(&info.key, cx));
        match target {
            Some(info) => info.entity.focus_handle(cx).focus(window, cx),
            None => self.focus_handle.focus(window, cx),
        }
    }

    /// The agent terminal if there is one, else the first visible panel.
    fn focus_initial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.focused(cx).is_some() {
            return;
        }
        let panels = self.panels(cx);
        let target = panels
            .iter()
            .find(|info| info.kind == PanelKind::Terminal && info.placement == DockPlacement::Center && info.selected)
            .or_else(|| panels.iter().find(|info| info.visible));
        match target {
            Some(info) => {
                info.entity.focus_handle(cx).focus(window, cx);
                self.last_active = Some(info.key.clone());
                // Focus Scryne gives on its own gets no focus count.
                self.focus_counted = Some(info.key.clone());
            }
            None => self.focus_handle.focus(window, cx),
        }
    }

    // MARK: Navigation

    /// Show the panel with this key and give it focus: reveal its dock if
    /// collapsed, leave a zoom that hides it, select its tab. Focus changes
    /// no status; a second of it reads the session.
    pub fn focus_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(info) = self.panel(key, cx) else {
            return false;
        };
        // A hidden tab shows by making its project current (spec 008 R4.6).
        if !TabFilter::shows(key, cx) {
            self.show_hidden_tab(&info.entity, cx);
        }
        if let PanelEntity::Browser(browser) = &info.entity {
            self.show_browser_owner(browser, cx);
        }
        self.set_dock_open(info.placement, true, window, cx);
        self.dock_area.update(cx, |area, cx| {
            if area.zoomed_group().is_some_and(|group| group != info.group) {
                area.set_zoomed_out(window, cx);
            }
            area.select_panel(info.panel_id, window, cx);
        });
        info.entity.focus_handle(cx).focus(window, cx);
        self.last_active = Some(info.key.clone());
        cx.notify();
        true
    }

    /// Next attention (R4.3): show the session after the focused one in the
    /// order of [`attention::next`], revealing its area. A session whose tab
    /// was closed is shown again in Utilities. Changes no status.
    pub fn next_attention(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let entries = self.session_entries(cx);
        let focused = self.focused_panel(window, cx).map(|info| info.key);
        let Some(key) = attention::next(&entries, focused.as_ref()) else { return false };
        if self.focus_key(&key, window, cx) {
            return true;
        }
        let session = self.detached_sessions(cx).into_iter().find(|session| session.read(cx).key() == key);
        match session {
            Some(session) => {
                let id = session.read(cx).id;
                self.reattach_session(id, window, cx)
            }
            None => false,
        }
    }

    /// The status and unread mark of every session the person can get to:
    /// one with a panel in the dock, or one no panel shows (which
    /// [`Self::next_attention`] and the picker show again).
    pub fn session_entries(&self, cx: &App) -> Vec<(SharedString, AttentionEntry)> {
        let mut sessions: Vec<Entity<TerminalSession>> = self
            .panels(cx)
            .into_iter()
            .filter_map(|info| match info.entity {
                PanelEntity::Terminal(panel) => Some(panel.read(cx).session().clone()),
                _ => None,
            })
            .collect();
        sessions.extend(self.detached_sessions(cx));
        sessions
            .iter()
            .map(|session| {
                let session = session.read(cx);
                (session.key(), AttentionEntry::of(session.status()))
            })
            .collect()
    }

    /// The title bar's two counts (R5.3).
    pub fn attention_counts(&self, cx: &App) -> attention::Counts {
        attention::Counts::of(self.session_entries(cx).into_iter().map(|(_, entry)| entry))
    }

    fn shown_session_ids(&self, cx: &App) -> BTreeSet<u64> {
        self.panels(cx)
            .into_iter()
            .filter_map(|info| match &info.entity {
                PanelEntity::Terminal(panel) => Some(panel.read(cx).session().read(cx).id),
                _ => None,
            })
            .collect()
    }

    /// A tab closed on a session whose process has exited: nothing can show
    /// that session again, so forget it (and its scrollback and attention).
    /// A running session keeps running without a panel; see
    /// [`Self::detached_sessions`].
    fn on_layout_changed(&mut self, cx: &mut Context<Self>) {
        let shown = self.shown_session_ids(cx);
        let gone: Vec<u64> = self.shown_sessions.difference(&shown).copied().collect();
        self.shown_sessions = shown;
        for id in gone {
            let exited = Sessions::global(cx).read(cx).get(id).is_some_and(|session| !session.read(cx).is_alive());
            if exited && let Err(err) = Sessions::close(id, cx) {
                eprintln!("scryne: {err}");
            }
        }
    }

    /// Open `path` in a file panel, or focus the panel that already shows it.
    /// A new panel joins the center tab group that last had focus.
    pub fn open_file(
        &mut self,
        path: impl AsRef<Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<FilePanel>> {
        match self.open_any_file(path, window, cx)? {
            PanelEntity::File(panel) => Some(panel),
            _ => None,
        }
    }

    /// Open `path` in the surface its routing picks (spec 009 R2.2): a file
    /// panel, an image panel, the asset panel, or for an HTML page the
    /// Browser Preview. Focus the panel already showing it instead.
    pub fn open_any_file(
        &mut self,
        path: impl AsRef<Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PanelEntity> {
        let path = self.absolute(path.as_ref(), cx);
        // A page opens in the browser, beside its source if that is open.
        if Self::opens_page(&path, Intent::Open) {
            return self.open_page_or_say(&path, window, cx);
        }
        let existing = self.panels(cx).into_iter().find(|info| info.entity.file_path(cx).as_ref() == Some(&path));
        if let Some(info) = existing {
            self.focus_key(&info.key, window, cx);
            return Some(info.entity);
        }
        let panel = self.file_panel(path, Intent::Open, window, cx);
        let target = self.center_target_group(window, cx);
        self.place(&panel.clone(), DockPlacement::Center, target, window, cx);
        Some(panel)
    }

    /// Open a file in Diff, or focus its panel and switch it to Diff (spec
    /// 007 R3.1). A text file not on disk opens as a Diff-only panel (R3.2);
    /// binary data opens in its own surface, never a text diff.
    pub fn open_diff(
        &mut self,
        path: impl AsRef<Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PanelEntity> {
        Some(self.open_diff_in(path.as_ref(), None, window, cx))
    }

    /// [`Self::open_diff`], a new panel joining `group` when given.
    fn open_diff_in(
        &mut self,
        path: &Path,
        group: Option<(DockPlacement, NodeId)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PanelEntity {
        let path = self.absolute(path, cx);
        let open = self.panels(cx).into_iter().find(|info| info.entity.file_path(cx).as_ref() == Some(&path));
        let panel = if let Some(info) = open {
            self.focus_key(&info.key, window, cx);
            info.entity
        } else {
            let panel = self.file_panel(path, Intent::Diff, window, cx);
            let (placement, target) = match group {
                Some((placement, group)) => (placement, Some(group)),
                None => (DockPlacement::Center, self.center_target_group(window, cx)),
            };
            self.place(&panel.clone(), placement, target, window, cx);
            panel
        };
        if let PanelEntity::File(file) = &panel {
            file.update(cx, |file, cx| file.set_mode(FileMode::Diff, window, cx));
        }
        panel
    }

    /// Next or Previous file (spec 007 R4.3, spec 008 R1.4): `to` in Diff
    /// in the preview tab of `from`'s group, or focused where it is open.
    fn on_step_file(&mut self, action: &StepFile, window: &mut Window, cx: &mut Context<Self>) {
        let group = self
            .panels(cx)
            .into_iter()
            .find(|info| {
                info.placement == DockPlacement::Center
                    && info.entity.file_path(cx).as_deref() == Some(action.from.as_path())
            })
            .map(|info| info.group);
        self.preview_file(&action.to, true, group, window, cx);
    }

    fn absolute(&self, path: &Path, cx: &App) -> PathBuf {
        let path = if path.is_absolute() { path.to_path_buf() } else { self.start_dir(cx).join(path) };
        path.canonicalize().unwrap_or(path)
    }

    /// The center group holding the focused (or last active) panel. An
    /// Explorer or Inbox dropped into the center is not a target: a file
    /// opened from it joins a center group of sessions and files instead.
    fn center_target_group(&self, window: &Window, cx: &App) -> Option<NodeId> {
        let holds_work = |info: &PanelInfo| {
            info.placement == DockPlacement::Center && matches!(info.kind, PanelKind::Terminal | PanelKind::File)
        };
        let panels = self.panels(cx);
        let last =
            self.last_center_group.filter(|group| panels.iter().any(|info| info.group == *group && holds_work(info)));
        self.active_panel(window, cx)
            .filter(holds_work)
            .map(|info| info.group)
            .or(last)
            .or_else(|| panels.into_iter().find(holds_work).map(|info| info.group))
    }

    /// Add a new panel to a region (into `group` when given), select and
    /// focus it.
    fn place(
        &mut self,
        panel: &PanelEntity,
        placement: DockPlacement,
        group: Option<NodeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = panel.dock_handle();
        let panel_id = panel.panel_id();
        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(handle, placement, None, window, cx);
            // `add_panel_view` joins the region's first group; move it to the
            // requested one when that is a different group.
            if let Some(group) = group {
                let current = area.layout(placement).and_then(|tree| tree.find_panel_node(panel_id));
                if current != Some(group) {
                    area.move_panel(panel_id, InsertTarget::Tabs { node: group, ix: None, activate: true }, window, cx);
                }
            }
            area.select_panel(panel_id, window, cx);
        });
        self.reveal_placed(panel, placement, window, cx);
    }

    /// After a panel joined `placement`: let that dock collapse, open it and
    /// focus the panel.
    fn reveal_placed(
        &mut self,
        panel: &PanelEntity,
        placement: DockPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if placement != DockPlacement::Center {
            self.dock_area.update(cx, |area, cx| area.set_dock_collapsible(placement, true, window, cx));
        }
        self.set_dock_open(placement, true, window, cx);
        panel.focus_handle(cx).focus(window, cx);
        self.last_active = Some(panel.key(cx));
        cx.notify();
    }

    /// Start a session and show it in a new terminal panel in `placement`.
    pub fn try_new_terminal(
        &mut self,
        spec: ShellSpec,
        placement: DockPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<Entity<TerminalPanel>> {
        let session = Sessions::spawn(spec, cx)?;
        let panel = TerminalPanel::new(session, window, cx);
        self.place(&PanelEntity::Terminal(panel.clone()), placement, None, window, cx);
        Ok(panel)
    }

    /// [`Self::try_new_terminal`] for the automated trial. Panics if the PTY
    /// cannot be started.
    pub fn new_terminal(
        &mut self,
        spec: ShellSpec,
        placement: DockPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TerminalPanel> {
        self.try_new_terminal(spec, placement, window, cx).expect("start terminal session")
    }

    /// Show a session that no panel shows any more (its tab was closed; the
    /// process kept running) in the Utilities area.
    pub fn reattach_session(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(session) = Sessions::global(cx).read(cx).get(id) else {
            return false;
        };
        let key = session.read(cx).key();
        if self.focus_key(&key, window, cx) {
            return true;
        }
        let panel = TerminalPanel::new(session, window, cx);
        self.place(&PanelEntity::Terminal(panel), DockPlacement::Bottom, None, window, cx);
        true
    }

    /// Sessions that no panel in the dock shows: running ones, and exited
    /// ones that still need attention (they exited after their tab closed).
    pub fn detached_sessions(&self, cx: &App) -> Vec<Entity<TerminalSession>> {
        let shown: Vec<SharedString> = self.panels(cx).into_iter().map(|info| info.key).collect();
        Sessions::global(cx)
            .read(cx)
            .all()
            .into_iter()
            .filter(|session| {
                let session = session.read(cx);
                (session.is_alive() || session.attention().is_some()) && !shown.contains(&session.key())
            })
            .collect()
    }

    /// Move a panel without rebuilding it. Returns whether it ended up there.
    pub fn move_panel_to(
        &mut self,
        key: &str,
        target: &MoveTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(info) = self.panel(key, cx) else {
            return false;
        };
        let (insert, placement) = match &target {
            MoveTarget::Region(placement) => {
                let area = self.dock_area.read(cx);
                let Some(tree) = area.layout(*placement) else {
                    return self.move_into_new_dock(&info, *placement, window, cx);
                };
                let insert = match first_tab_group(tree.root()) {
                    Some(node) => InsertTarget::Tabs { node, ix: None, activate: true },
                    // An empty region has no group to join; a split beside its
                    // root makes one, the same way `add_panel` does.
                    None => InsertTarget::Split { node: tree.root().id(), placement: Placement::Right, size: None },
                };
                (insert, *placement)
            }
            MoveTarget::SplitRightOf(other) | MoveTarget::SplitBelow(other) => {
                let Some(other) = self.panel(other, cx) else {
                    return false;
                };
                let side = match target {
                    MoveTarget::SplitBelow(_) => Placement::Bottom,
                    _ => Placement::Right,
                };
                (InsertTarget::Split { node: other.group, placement: side, size: None }, other.placement)
            }
        };
        self.dock_area.update(cx, |area, cx| {
            area.move_panel(info.panel_id, insert, window, cx);
            area.select_panel(info.panel_id, window, cx);
        });
        self.set_dock_open(placement, true, window, cx);
        info.entity.focus_handle(cx).focus(window, cx);
        cx.notify();
        let moved = self.panel(key, cx);
        match target {
            MoveTarget::Region(placement) => moved.is_some_and(|m| m.placement == *placement),
            _ => moved.is_some_and(|m| m.group != info.group && m.placement == placement),
        }
    }

    /// A move into a dock the area does not have yet. Base can only move a
    /// panel to an existing node, so this removes and re-adds it; the panel
    /// entity (and whatever it borrows) is the same afterwards.
    fn move_into_new_dock(
        &mut self,
        info: &PanelInfo,
        placement: DockPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let handle = info.entity.dock_handle();
        self.dock_area.update(cx, |area, cx| {
            match &info.entity {
                PanelEntity::Terminal(p) => area.remove_panel(p.clone(), window, cx),
                PanelEntity::File(p) => area.remove_panel(p.clone(), window, cx),
                PanelEntity::Image(p) => area.remove_panel(p.clone(), window, cx),
                PanelEntity::Asset(p) => area.remove_panel(p.clone(), window, cx),
                PanelEntity::Explorer(p) => area.remove_panel(p.clone(), window, cx),
                PanelEntity::Inbox(p) => area.remove_panel(p.clone(), window, cx),
                PanelEntity::Browser(p) => area.remove_panel(p.clone(), window, cx),
            }
            area.add_panel_view(handle, placement, Some(px(280.)), window, cx);
        });
        self.place(&info.entity, placement, None, window, cx);
        self.panel(&info.key, cx).is_some_and(|m| m.placement == placement)
    }

    // MARK: Layout

    /// The current layout as versioned JSON (see [`LAYOUT_VERSION`]).
    pub fn layout_json(&self, cx: &App) -> String {
        layout::to_json(&self.dock_area.read(cx).dump(cx), self.window, self.focus)
    }

    /// Replace the layout with one from [`Self::layout_json`]. Panels are
    /// rebuilt through their `restore` constructors; terminals reattach to
    /// their sessions, so no process is restarted.
    pub fn load_layout_json(&mut self, json: &str, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let (state, focus) = layout::from_json(json)?;
        // Restored agents need the whole layout to tell which resumes with
        // a `resume_latest` command (spec R5.3).
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(json) {
            let start = layout::start_dir(cx).to_string_lossy().into_owned();
            let cwd = |cwd: &str| if Path::new(cwd).is_dir() { cwd.to_string() } else { start.clone() };
            Sessions::global(cx).update(cx, |sessions, _| sessions.note_layout(&value, cwd));
        }
        self.dock_area.update(cx, |area, cx| {
            area.load(state, window, cx)?;
            for placement in [DockPlacement::Left, DockPlacement::Bottom, DockPlacement::Right] {
                area.set_dock_collapsible(placement, true, window, cx);
            }
            anyhow::Ok(())
        })?;
        // A load gives every group a new id: that is not a drag.
        self.preview_groups = self.previews(cx).into_iter().collect();
        self.focus = focus;
        self.refresh_filter(cx);
        self.last_saved = Some(self.layout_json(cx));
        cx.notify();
        Ok(())
    }

    /// Rebuild the default layout. Sessions the previous default layout
    /// started are reused, so no shell is restarted.
    pub fn reset_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dock_area.update(cx, |area, cx| area.set_zoomed_out(window, cx));
        self.build_default_layout(window, cx);
        self.focus_initial_forced(window, cx);
    }

    fn focus_initial_forced(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
        self.focus_initial(window, cx);
    }

    /// The default layout: the Inbox above the Explorer in a 340 px left
    /// dock, a session from `default_profile` in the center, and an empty
    /// Utilities area at the bottom, collapsed.
    fn build_default_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let spec = launch::default_spec(&crate::config::settings(cx), self.start_dir(cx));
        let session = self.default_session(spec, cx);
        let main = session.map(|session| panel_handle(TerminalPanel::new(session, window, cx)));
        let inbox = InboxPanel::new(window, cx);
        let explorer = ProjectsPanel::new(window, cx);

        let left = DockLayout::v_split()
            .child(layout::tabs([panel_handle(inbox)], cx), None)
            .child(layout::tabs([panel_handle(explorer)], cx), None);
        self.dock_area.update(cx, |area, cx| {
            area.set_center(DockLayout::v_split().child(layout::tabs(main, cx), None), window, cx);
            area.set_dock(DockPlacement::Left, left, window, cx);
            area.set_dock(DockPlacement::Bottom, DockLayout::tabs(), window, cx);
            area.remove_dock(DockPlacement::Right, window, cx);
            area.set_dock_size(DockPlacement::Left, px(LEFT_DOCK_WIDTH), window, cx);
            area.set_dock_size(DockPlacement::Bottom, px(248.), window, cx);
            for placement in [DockPlacement::Left, DockPlacement::Bottom] {
                area.set_dock_collapsible(placement, true, window, cx);
                let open = placement == DockPlacement::Left;
                if area.is_dock_open(placement) != open {
                    area.toggle_dock(placement, window, cx);
                }
            }
        });
        cx.notify();
    }

    /// The session the default layout last started, while it runs the same
    /// profile in the same directory as `spec`; else a new one.
    fn default_session(&mut self, spec: ShellSpec, cx: &mut App) -> Option<Entity<TerminalSession>> {
        if let Some(session) = &self.default_session {
            let running = session.read(cx);
            if running.is_alive() && running.spec.profile == spec.profile && running.spec.cwd == spec.cwd {
                return Some(session.clone());
            }
        }
        match Sessions::spawn(spec, cx) {
            Ok(session) => {
                self.default_session = Some(session.clone());
                Some(session)
            }
            Err(err) => {
                eprintln!("scryne: cannot start the default session: {err:#}");
                None
            }
        }
    }

    /// Write the layout now if it changed since the last write.
    pub fn save_layout(&mut self, cx: &App) -> anyhow::Result<()> {
        let Some(path) = self.layout_path.clone() else {
            return Ok(());
        };
        let json = self.layout_json(cx);
        if self.last_saved.as_deref() == Some(json.as_str()) {
            return Ok(());
        }
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, &json)?;
        self.last_saved = Some(json);
        Ok(())
    }

    /// Save when the Explorer's view changes: the dock does not pass a
    /// panel's `LayoutChanged` on.
    fn watch_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(explorer) = self.explorer(cx) else {
            self.explorer_watch = None;
            return;
        };
        if self.explorer_watch.as_ref().is_some_and(|(id, _)| *id == explorer.entity_id()) {
            return;
        }
        let subscription = cx.subscribe_in(&explorer, window, |this, _, event: &PanelEvent, _, cx| {
            if let PanelEvent::LayoutChanged = event {
                this.schedule_save(cx);
            }
        });
        self.explorer_watch = Some((explorer.entity_id(), subscription));
    }

    /// `LayoutChanged` fires on every tab switch and drag step, so writes
    /// are debounced.
    pub(crate) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.layout_path.is_none() {
            return;
        }
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            _ = this.update(cx, |this, cx| {
                if let Err(err) = this.save_layout(cx) {
                    eprintln!("scryne: could not save layout: {err:#}");
                }
            });
        }));
    }

    // MARK: Actions

    pub fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(info) = self.focused_panel(window, cx) {
            if info.placement == DockPlacement::Center && matches!(info.kind, PanelKind::Terminal | PanelKind::File) {
                self.last_center_group = Some(info.group);
            }
            self.last_active = Some(info.key);
        }
        let panels = self.panels(cx);
        let detached = self.detached_sessions(cx);
        let folders = self.folders(cx);
        self.picker.update(cx, |picker, cx| picker.open(&panels, &detached, folders, window, cx));
    }

    fn on_open_file(&mut self, action: &OpenFile, window: &mut Window, cx: &mut Context<Self>) {
        let panel = match (action.preview, action.diff) {
            (true, diff) => {
                self.preview_file(&action.path, diff, None, window, cx);
                return;
            }
            (false, true) => self.open_diff(&action.path, window, cx),
            (false, false) => self.open_any_file(&action.path, window, cx),
        };
        // Opening it on purpose keeps a preview (spec 008 R1.5).
        if let Some(panel) = panel {
            panel.set_preview(false, cx);
        }
    }

    fn on_new_project(&mut self, _: &NewProject, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            self.open_new_project(window, cx);
        }
    }

    fn on_show_session(&mut self, action: &ShowSession, window: &mut Window, cx: &mut Context<Self>) {
        if action.preview {
            self.preview_session(action.id, window, cx);
            return;
        }
        self.reattach_session(action.id, window, cx);
        // Showing it on purpose keeps a preview (spec 008 R1.5).
        if let Some(session) = Sessions::global(cx).read(cx).get(action.id) {
            let key = session.read(cx).key();
            self.keep_open(&key, cx);
        }
    }

    fn on_remove_project(&mut self, action: &RemoveProject, window: &mut Window, cx: &mut Context<Self>) {
        self.remove_project(action.project, window, cx);
    }

    fn on_open_picker(&mut self, _: &OpenPicker, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            self.open_picker(window, cx);
        }
    }

    fn on_toggle_utilities(&mut self, _: &ToggleUtilities, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_dock(DockPlacement::Bottom, window, cx);
    }

    fn on_toggle_explorer(&mut self, _: &ToggleExplorer, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_explorer(window, cx);
    }

    /// Collapse the area that shows the Explorer, or reveal that area and
    /// focus the Explorer. A closed Explorer opens again in the left dock.
    pub fn toggle_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.panels(cx).into_iter().find(|info| info.kind == PanelKind::Explorer) {
            None => {
                let explorer = ProjectsPanel::new(window, cx);
                self.place(&PanelEntity::Explorer(explorer), DockPlacement::Left, None, window, cx);
                self.focus_key(EXPLORER_KEY, window, cx);
            }
            // On screen: selected in an open dock, and no other group zoomed.
            Some(info)
                if info.visible
                    && info.placement != DockPlacement::Center
                    && self.dock_area.read(cx).zoomed_group().is_none_or(|group| group == info.group) =>
            {
                self.toggle_dock(info.placement, window, cx);
            }
            Some(info) => {
                self.focus_key(&info.key, window, cx);
            }
        }
    }

    /// Where the Explorer is, or the left dock where it opens again.
    pub fn explorer_area(&self, cx: &App) -> DockPlacement {
        self.panels(cx)
            .into_iter()
            .find(|info| info.kind == PanelKind::Explorer)
            .map_or(DockPlacement::Left, |info| info.placement)
    }

    fn on_next_attention(&mut self, _: &NextAttention, window: &mut Window, cx: &mut Context<Self>) {
        self.next_attention(window, cx);
    }

    fn on_new_terminal(&mut self, _: &NewTerminal, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_terminal(window, cx);
    }

    /// New terminal: a session from `default_profile` (see
    /// [`launch::default_spec`]) in the New session default directory.
    pub fn open_new_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<TerminalPanel>> {
        let dir = self.new_session_dir(window, cx);
        let spec = launch::default_spec(&crate::config::settings(cx), dir);
        self.start_or_say(spec, window, cx)
    }

    fn on_new_session(&mut self, _: &NewSession, window: &mut Window, cx: &mut Context<Self>) {
        if !window.has_active_dialog(cx) {
            self.new_session(window, cx);
        }
    }

    /// New session: the picker lists the profiles, then asks for a directory
    /// (see [`Picker::open_new_session`]). The project and the directory it
    /// offers are decided now, before the picker takes the focus.
    pub fn new_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(info) = self.focused_panel(window, cx) {
            self.last_active = Some(info.key);
        }
        let settings = crate::config::settings(cx);
        let target = self.session_target(window, cx);
        let target = crate::picker::SessionTarget {
            name: Projects::name(target.project, cx).map(SharedString::from),
            folder: self.single_folder(target.project, cx),
            project: target.project,
            dir: target.dir,
        };
        self.picker.update(cx, |picker, cx| picker.open_new_session(&settings.profiles, target, window, cx));
    }

    /// The folder an agent of `project` starts in without asking, read now
    /// (see [`new_session::single_folder`]).
    pub fn single_folder(&self, project: Option<ProjectId>, cx: &App) -> Option<PathBuf> {
        let project = self.projects.read(cx).get(project?)?;
        new_session::single_folder(&project.items)
    }

    /// The directory New session offers first for `project` when the one it
    /// offered has gone: its first folder that exists, else home.
    pub fn project_dir(&self, project: Option<ProjectId>, cx: &App) -> PathBuf {
        let projects = self.projects.read(cx);
        let items = |id| projects.get(id).map(|project| project.items.clone()).unwrap_or_default();
        let origin = new_session::Origin { row: project.map(|id| (id, None)), ..Default::default() };
        new_session::target(origin, None, items, &crate::paths::home()).dir
    }

    /// The directory New session offers first (see [`Self::session_target`]).
    pub fn new_session_dir(&self, window: &Window, cx: &App) -> PathBuf {
        self.session_target(window, cx).dir
    }

    /// The project a session started now joins, and the directory it
    /// offers first (see [`new_session::target`]).
    pub fn session_target(&self, window: &Window, cx: &App) -> new_session::Target {
        let active = self.active_panel(window, cx);
        let explorer = self.explorer(cx);
        let explorer = explorer.as_ref().map(|explorer| explorer.read(cx));
        let row = explorer.and_then(|explorer| Some((explorer.selected_project()?, explorer.selected_path())));
        // The session's live directory, else the one it started in.
        let session = active.as_ref().and_then(|info| match &info.entity {
            PanelEntity::Terminal(panel) => {
                let spec = &panel.read(cx).session().read(cx).spec;
                Some((spec.project?, spec.current_dir()))
            }
            _ => None,
        });
        let origin = new_session::Origin {
            from_panel: active.as_ref().is_some_and(|info| info.kind == PanelKind::Explorer),
            row,
            session: session.as_ref().map(|(project, dir)| (*project, dir.as_deref())),
        };
        let projects = self.projects.read(cx);
        let first = projects.projects().first().map(|project| project.id);
        let items = |id| projects.get(id).map(|project| project.items.clone()).unwrap_or_default();
        new_session::target(origin, first, items, &crate::paths::home())
    }

    /// Start the profile `name` in `dir`, where [`Self::start_session`]
    /// places it.
    pub fn start_profile(
        &mut self,
        name: &str,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPanel>> {
        self.start_profile_in(name, dir, None, window, cx)
    }

    /// [`Self::start_profile`] in `project` (`None`: R4.1's project).
    pub fn start_profile_in(
        &mut self,
        name: &str,
        dir: PathBuf,
        project: Option<ProjectId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPanel>> {
        let settings = crate::config::settings(cx);
        let Some(profile) = settings.profiles.get(name) else {
            window.push_notification(format!("No profile named {name} in settings.jsonc."), cx);
            return None;
        };
        let mut spec = launch::spec_for(name, profile, dir);
        spec.project = project;
        self.start_or_say(spec, window, cx)
    }

    /// New project… (spec R3): open the dialog.
    pub fn open_new_project(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<new_project::NewProjectDialog> {
        let dialog = new_project::NewProjectDialog::open(cx.weak_entity(), window, cx);
        self.new_project = Some(dialog.downgrade());
        dialog
    }

    /// The New project dialog, while it is open.
    pub fn new_project_dialog(&self) -> Option<Entity<new_project::NewProjectDialog>> {
        self.new_project.as_ref()?.upgrade()
    }

    /// Make a project of `items`, select it, make it current (spec 009
    /// R5.1: focus mode shows its tabs), and start `profile` in R4.2's
    /// directory for it (its first folder, else home).
    pub fn create_project(
        &mut self,
        name: &str,
        items: Vec<PathBuf>,
        profile: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ProjectId {
        let id = self.projects.update(cx, |projects, cx| {
            let id = projects.create(name, items);
            projects.changed(cx);
            id
        });
        if let Some(explorer) = self.explorer(cx) {
            explorer.update(cx, |explorer, cx| {
                explorer.sync_projects(cx);
                explorer.select_project(id, cx);
            });
        }
        self.set_current_project(Some(id), cx);
        if let Some(profile) = profile {
            let items = self.projects.read(cx).get(id).map(|project| project.items.clone()).unwrap_or_default();
            let origin = new_session::Origin { from_panel: true, row: Some((id, None)), session: None };
            let dir = new_session::target(origin, Some(id), |_| items.clone(), &crate::paths::home()).dir;
            self.start_profile_in(profile, dir, Some(id), window, cx);
        }
        id
    }

    /// Add folder… from the palette: the native picker, then the folders
    /// join the project a new session would (spec R2.8).
    pub fn add_folder_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.session_target(window, cx).project;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Add".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let paths = match chosen.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(err)) => {
                    eprintln!("scryne: the folder picker failed: {err:#}");
                    return;
                }
            };
            _ = this.update(cx, |this, cx| this.add_folders(project, paths, cx));
        })
        .detach();
    }

    /// Add `folders` to `project`; with none (or a gone one), to a new
    /// project named after the first folder. Returns the project.
    pub fn add_folders(
        &mut self,
        project: Option<ProjectId>,
        folders: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Option<ProjectId> {
        let folders: Vec<PathBuf> = folders.into_iter().map(|path| path.canonicalize().unwrap_or(path)).collect();
        let first = folders.first()?.clone();
        Some(self.projects.update(cx, |projects, cx| {
            let id = match project.filter(|&id| projects.get(id).is_some()) {
                Some(id) => {
                    projects.add_items(id, folders);
                    id
                }
                None => projects.create(&projects::name_of(&first), folders),
            };
            projects.changed(cx);
            id
        }))
    }

    /// [`Self::start_session`], saying why when the session cannot start.
    fn start_or_say(
        &mut self,
        spec: ShellSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalPanel>> {
        match self.start_session(spec, window, cx) {
            Ok(panel) => Some(panel),
            Err(err) => {
                eprintln!("scryne: cannot start a session: {err:#}");
                window.push_notification(format!("Cannot start a session: {err}"), cx);
                None
            }
        }
    }

    /// Start a session in its profile's area (see [`new_session::placement`]).
    /// An agent in the center joins the group that last held a focused agent,
    /// anything else in the center joins the active center group. Unless its
    /// spec names a project, it joins R4.1's (see [`Self::session_target`]).
    pub fn start_session(
        &mut self,
        spec: ShellSpec,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<Entity<TerminalPanel>> {
        let profile = spec.profile.as_ref().map(|p| &p.profile);
        let placement = new_session::placement(profile);
        let agent = profile.is_some_and(|profile| profile.kind() == crate::config::ProfileKind::Agent);
        let group = match placement {
            DockPlacement::Center if agent => self.agent_group(cx).or_else(|| self.center_target_group(window, cx)),
            DockPlacement::Center => self.center_target_group(window, cx),
            _ => None,
        };
        let mut spec = spec;
        if spec.project.is_none() {
            spec.project = self.session_target(window, cx).project;
        }
        let session = Sessions::spawn(spec, cx)?;
        let panel = TerminalPanel::new(session, window, cx);
        self.place(&PanelEntity::Terminal(panel.clone()), placement, group, window, cx);
        Ok(panel)
    }

    /// [`Self::last_agent_group`] while it is still a center group.
    fn agent_group(&self, cx: &App) -> Option<NodeId> {
        let group = self.last_agent_group?;
        self.panels(cx)
            .iter()
            .any(|info| info.group == group && info.placement == DockPlacement::Center)
            .then_some(group)
    }

    /// The center group that last held a focused agent session.
    pub fn last_agent_group(&self) -> Option<NodeId> {
        self.last_agent_group
    }

    fn on_edit_profiles(&mut self, _: &EditProfiles, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_profiles(window, cx);
    }

    /// Open `settings.jsonc` in a file panel, first writing the starter file
    /// (with only the `terminal` profile) when there is none. Saving it from
    /// the panel reloads the settings.
    pub fn edit_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<FilePanel>> {
        let file = cx.global::<crate::config::Config>().file().to_path_buf();
        if let Err(err) = crate::config::starter::write_starter(&file, &crate::config::starter::NoPrograms) {
            window.push_notification(format!("Cannot write {}: {err}", file.display()), cx);
            return None;
        }
        self.open_file(file, window, cx)
    }

    fn on_save_layout(&mut self, _: &SaveLayout, window: &mut Window, cx: &mut Context<Self>) {
        self.last_saved = None;
        if let Err(err) = self.save_layout(cx) {
            window.push_notification(format!("Could not save the layout: {err}"), cx);
        }
    }

    fn on_reset_layout(&mut self, _: &ResetLayout, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_layout(window, cx);
    }

    fn on_reload_settings(&mut self, _: &ReloadSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_settings(window, cx);
    }

    /// Read `settings.jsonc` again; on failure keep the settings in use and
    /// say why in a prompt.
    pub fn reload_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        reload_settings(window, cx);
    }

    fn on_toggle_theme(&mut self, _: &ToggleTheme, _: &mut Window, cx: &mut Context<Self>) {
        crate::theme::toggle(cx);
    }

    fn on_quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        self.request_quit(window, cx);
    }

    /// Quit, first asking when documents have unsaved changes. Returns
    /// whether the app is quitting now (false while the prompt is open).
    pub fn request_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.ask_before_quitting(window, cx) {
            return false;
        }
        self.quit_now(cx);
        true
    }

    /// Closing the window quits the app (see `main.rs`), so it asks first in
    /// the same way. Returns whether the window may close now.
    fn should_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        !self.ask_before_quitting(window, cx)
    }

    /// When documents are dirty, ask before quitting (Quit then quits).
    /// Returns false when there is nothing to ask about.
    fn ask_before_quitting(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let prompt = self.quit_prompt_for(cx);
        if prompt.is_empty() {
            return false;
        }
        // Asking again replaces the prompt and any dialog over it, so a
        // prompt closed without its callback (by another dialog's Escape)
        // cannot leave Quit doing nothing.
        if self.quit_prompt.is_some() {
            window.close_all_dialogs(cx);
        }
        quit::open(&prompt, cx.entity().downgrade(), window, cx);
        self.quit_prompt = Some(prompt);
        true
    }

    /// What quitting now would ask about: the unsaved documents. Sessions
    /// keep running on scryned (spec 011 R7.2), so none is listed.
    pub fn quit_prompt_for(&self, cx: &App) -> quit::QuitPrompt {
        let dirty = crate::documents::Documents::global(cx).read(cx).dirty_paths(cx);
        let folders = self.folders(cx);
        quit::QuitPrompt { files: dirty.iter().map(|path| display_path(path, &folders)).collect() }
    }

    /// Whether the quit prompt is open.
    pub fn is_quit_prompt_open(&self) -> bool {
        self.quit_prompt.is_some()
    }

    /// What the open quit prompt lists.
    pub fn quit_prompt(&self) -> Option<&quit::QuitPrompt> {
        self.quit_prompt.as_ref()
    }

    pub(super) fn quit_now(&mut self, cx: &mut Context<Self>) {
        self.quit_cleanup(cx);
        cx.quit();
    }

    /// What every way of quitting does first: save the layout. (The
    /// app-quit hook runs it again, which writes nothing when unchanged.)
    pub fn quit_cleanup(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.save_layout(cx) {
            eprintln!("scryne: could not save layout: {err:#}");
        }
    }

    /// Per-dock attention: entries whose panel sits in `placement` and is not
    /// on screen (dock collapsed, or a background tab).
    pub fn hidden_attention(&self, placement: DockPlacement, cx: &App) -> usize {
        self.panels(cx)
            .iter()
            .filter(|info| info.placement == placement && info.attention.is_some() && !info.visible)
            .count()
    }
}

/// Read `settings.jsonc` again and say how it went. A failure keeps the
/// settings in use.
pub fn reload_settings(window: &mut Window, cx: &mut App) {
    match crate::config::reload(cx) {
        Ok(()) => window.push_notification("Settings reloaded.".to_string(), cx),
        Err(err) => show_settings_error(&err, "The settings in use are unchanged.", window, cx),
    }
}

/// The prompt for settings that did not load: the file, line, column and
/// message, then `outcome` (what Scryne did instead).
fn show_settings_error(err: &ConfigError, outcome: &str, window: &mut Window, cx: &mut App) {
    eprintln!("scryne: {err}");
    let detail = format!("{err}\n\n{outcome}");
    let answer = window.prompt(PromptLevel::Critical, "Settings not loaded", Some(&detail), &["OK"], cx);
    cx.spawn(async move |_| _ = answer.await).detach();
}

/// The directories among `paths`, canonical, in order.
fn existing_dirs(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    paths.into_iter().filter(|path| path.is_dir()).map(|path| path.canonicalize().unwrap_or(path)).collect()
}

fn first_tab_group(node: &PaneNode) -> Option<NodeId> {
    match node.kind() {
        PaneRef::Tabs { .. } => Some(node.id()),
        PaneRef::Split { children, .. } => children.iter().find_map(first_tab_group),
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(info) = self.focused_panel(window, cx) {
            if info.placement == DockPlacement::Center
                && let PanelEntity::Terminal(panel) = &info.entity
                && panel
                    .read(cx)
                    .session()
                    .read(cx)
                    .spec
                    .profile
                    .as_ref()
                    .is_some_and(|p| p.profile.kind() == crate::config::ProfileKind::Agent)
            {
                self.last_agent_group = Some(info.group);
            }
            // A terminal newly focused gets the next focus count (spec R5.3).
            if let PanelEntity::Terminal(panel) = &info.entity
                && self.focus_counted.as_ref() != Some(&info.key)
            {
                self.focus_counted = Some(info.key.clone());
                let session = panel.read(cx).session().clone();
                let count = Sessions::global(cx).update(cx, |sessions, _| sessions.next_focus());
                session.update(cx, |session, _| session.spec.last_focused = count);
            }
            if info.placement == DockPlacement::Center && matches!(info.kind, PanelKind::Terminal | PanelKind::File) {
                self.last_center_group = Some(info.group);
            }
            if info.kind != PanelKind::Inbox {
                self.before_inbox = Some(info.key.clone());
            }
            self.last_active = Some(info.key);
        }
        let panels = self.panels(cx);
        self.present_browser(&panels, window, cx);
        self.frame_drawn = true;

        div()
            .id("scryne-workspace")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_open_file))
            .on_action(cx.listener(Self::on_step_file))
            .on_action(cx.listener(Self::on_new_project))
            .on_action(cx.listener(Self::on_show_session))
            .on_action(cx.listener(Self::on_remove_project))
            .on_action(cx.listener(Self::on_open_picker))
            .on_action(cx.listener(Self::on_toggle_utilities))
            .on_action(cx.listener(Self::on_toggle_explorer))
            .on_action(cx.listener(Self::on_next_attention))
            .on_action(cx.listener(Self::on_new_terminal))
            .on_action(cx.listener(Self::on_new_session))
            .on_action(cx.listener(Self::on_edit_profiles))
            .on_action(cx.listener(Self::on_save_layout))
            .on_action(cx.listener(Self::on_reset_layout))
            .on_action(cx.listener(Self::on_reload_settings))
            .on_action(cx.listener(Self::on_toggle_theme))
            .on_action(cx.listener(Self::on_quit))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(|this, _: &ToggleFocusMode, _, cx| this.toggle_focus_mode(cx)))
            .on_action(cx.listener(|this, _: &FocusInbox, window, cx| this.focus_inbox(window, cx)))
            .on_action(cx.listener(|this, _: &MinimizeInbox, window, cx| this.minimize_inbox(window, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(chrome::title_bar(self, &panels, window, cx))
            .child(div().flex_1().min_h_0().child(self.dock_area.clone()))
            .child(chrome::status_bar(self, &panels, window, cx))
    }
}
