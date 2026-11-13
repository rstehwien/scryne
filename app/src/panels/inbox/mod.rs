//! The Inbox (spec 010): one place for every session that needs the owner,
//! grouped by project. It follows the global [`Sessions`] and each session
//! as the Projects panel does, builds its tree with [`model::Tree`], and
//! keeps the tree's order while the pointer is over it (R2.5). With no rows,
//! or minimized, it reports itself hidden; the workspace sets its height
//! (R5, see [`size`]).

pub mod model;
pub mod row;
pub mod size;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex,
    menu::{ContextMenuExt as _, PopupMenu},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::{
    Action, AnyElement, App, AppContext, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, Global, Hsla, InteractiveElement, IntoElement, KeyBinding, MouseButton, MouseDownEvent, ParentElement,
    Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Task, TestSupportExt,
    Window, div, prelude::FluentBuilder as _, px, transparent_black,
};
use serde::Deserialize;

use self::{
    model::{Counts, Entry, Group, Tree},
    row::Widths,
};
use super::{INBOX_KEY, INBOX_PANEL, PanelKind, ScrynePanel, projects};
use crate::{
    actions::MinimizeInbox,
    sessions::{Sessions, TerminalSession, identity, status},
    workspace::{
        self, badges,
        projects::{ProjectId, Projects},
        quit::shown_label,
    },
};

/// Key context of the Inbox; its bindings apply only while it has focus.
pub const KEY_CONTEXT: &str = "ScryneInbox";

/// A row is the height of a Projects panel row (R3.1).
pub const ROW_HEIGHT: Pixels = projects::ROW_HEIGHT;
const INDENT: Pixels = px(12.);
/// Horizontal inset of the rounded row highlight from the panel edges.
const ROW_INSET: Pixels = px(4.);
const ROW_PAD_LEFT: Pixels = px(3.);
const CHEVRON_WIDTH: Pixels = px(16.);
/// A session icon (Kit's xsmall) and its badge's overhang.
const ICON_WIDTH: Pixels = px(15.);
const GAP: Pixels = px(4.);
const LABEL_TEXT: Pixels = px(13.);
const DETAIL_TEXT: Pixels = px(12.);
const TIME_TEXT: Pixels = px(11.);
/// How often the times in state are drawn again (R3.1).
const REFRESH_EVERY: Duration = Duration::from_secs(30);

gpui_kit::actions!(
    scryne_inbox,
    [
        SelectPrev,
        SelectNext,
        /// Expand the selected header.
        Expand,
        /// Collapse the selected header.
        Collapse,
        /// Go to the selected row's session; toggle the selected header.
        Activate,
        /// Mark the selected row read; a Done row is also dismissed (R4.2).
        ReadSelected,
        /// Return focus to the panel focused before the Inbox.
        Back,
        /// Dismiss every Done row the Inbox shows (R4.3).
        DismissAllDone,
    ]
);

/// Dismiss a `done` or exit-0 session's row (R4.3).
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne_inbox, no_json)]
pub struct Dismiss {
    pub session: u64,
}

/// Set a needs-* or `error` session `idle` (R4.4).
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne_inbox, no_json)]
pub struct ClearStatus {
    pub session: u64,
}

/// Go where the session's Projects panel row goes (R4.1).
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne_inbox, no_json)]
pub struct GoTo {
    pub session: u64,
}

#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne_inbox, no_json)]
pub struct MarkRead {
    pub session: u64,
}

pub fn init(cx: &mut App) {
    let ctx = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", SelectPrev, ctx),
        KeyBinding::new("k", SelectPrev, ctx),
        KeyBinding::new("down", SelectNext, ctx),
        KeyBinding::new("j", SelectNext, ctx),
        KeyBinding::new("right", Expand, ctx),
        KeyBinding::new("left", Collapse, ctx),
        KeyBinding::new("enter", Activate, ctx),
        KeyBinding::new("space", ReadSelected, ctx),
        KeyBinding::new("escape", Back, ctx),
    ]);
}

/// Every session as the Inbox reads it, in the Projects panel's order:
/// projects in order, then each project's agents, then its other sessions.
/// A session with no project yet is left out.
pub fn entries(cx: &App) -> Vec<Entry> {
    let projects: Vec<ProjectId> = Projects::global(cx)
        .map(|projects| projects.read(cx).projects().iter().map(|project| project.id).collect())
        .unwrap_or_default();
    let mut entries: Vec<(usize, Entry)> = Sessions::global(cx)
        .read(cx)
        .all()
        .iter()
        .filter_map(|session| {
            let entry = entry(session.read(cx))?;
            Some((projects.iter().position(|project| *project == entry.project)?, entry))
        })
        .collect();
    entries.sort_by_key(|(at, entry)| (*at, !entry.agent, entry.session));
    entries.into_iter().map(|(_, entry)| entry).collect()
}

fn entry(session: &TerminalSession) -> Option<Entry> {
    let status = session.status();
    Some(Entry {
        session: session.id,
        project: session.spec.project?,
        status: status.status(),
        unread: status.unread(),
        agent: status.is_agent(),
        since: status.since(),
    })
}

/// How many rows the Inbox has now, wherever it is.
pub fn row_count(cx: &App) -> usize {
    entries(cx).iter().filter(|entry| model::group(entry.status, entry.unread).is_some()).count()
}

/// What the strip at the top of the Projects panel shows while the Inbox
/// is minimized with rows (R5.3): the totals. Set by the workspace.
#[derive(Default)]
struct Strip(Option<Counts>);

impl Global for Strip {}

/// The strip's totals, while it shows.
pub fn strip(cx: &App) -> Option<Counts> {
    cx.try_global::<Strip>().and_then(|strip| strip.0)
}

/// Show the strip with `counts`, or hide it. Returns whether that changed.
pub fn set_strip(counts: Option<Counts>, cx: &mut App) -> bool {
    if strip(cx) == counts {
        return false;
    }
    cx.set_global(Strip(counts));
    true
}

/// What a row shows that can change, to redraw only when it does.
#[derive(Clone, PartialEq)]
struct Mark {
    entry: Option<Entry>,
    label: SharedString,
    icon: identity::IconSource,
    msg: Option<String>,
    source: status::Source,
}

impl Mark {
    fn of(session: &Entity<TerminalSession>, cx: &App) -> Self {
        let read = session.read(cx);
        Self {
            entry: entry(read),
            label: shown_label(session, cx),
            icon: read.icon_source(),
            msg: read.status().msg().map(str::to_owned),
            source: read.status().source(),
        }
    }
}

/// What the layout keeps of the Inbox's view.
#[derive(Default)]
struct View {
    collapsed: HashSet<ProjectId>,
    minimized: bool,
    max_height: Option<Pixels>,
}

/// A line of the Inbox the owner can select.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    Header(ProjectId),
    Row(u64),
}

/// A line as drawn (R2, R3), for the trial as well as the render.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Header {
        project: ProjectId,
        name: SharedString,
        counts: Counts,
        collapsed: bool,
    },
    Row {
        session: u64,
        project: ProjectId,
        group: Group,
        label: SharedString,
        detail: SharedString,
        time: String,
        unread: bool,
    },
}

impl Line {
    pub fn item(&self) -> Item {
        match self {
            Self::Header { project, .. } => Item::Header(*project),
            Self::Row { session, .. } => Item::Row(*session),
        }
    }
}

pub struct InboxPanel {
    focus: FocusHandle,
    /// The tree drawn: built from the sessions, or while the pointer is
    /// over the Inbox, kept in its order (R2.5).
    shown: Tree,
    /// Projects whose headers are collapsed (all start expanded).
    collapsed: HashSet<ProjectId>,
    selected: Option<Item>,
    /// The pointer is over the Inbox.
    hovered: bool,
    /// The line count the Inbox was last laid out for: shown, with its
    /// height, when above zero (R5.1, R5.2). The workspace sets it.
    laid: usize,
    /// Minimized to the strip in the Projects panel (R5.3).
    minimized: bool,
    /// A height the owner dragged: the most the Inbox grows to (R5.2).
    max_height: Option<Pixels>,
    marks: HashMap<u64, Mark>,
    session_watch: HashMap<u64, Subscription>,
    scroll: ScrollHandle,
    _tasks: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl InboxPanel {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        Self::with_view(View::default(), window, cx)
    }

    /// Rebuild after a restart: the layout keeps which headers are
    /// collapsed, whether it is minimized and a height the owner dragged.
    pub fn restore(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let collapsed = info
            .get("collapsed")
            .and_then(|v| v.as_array())
            .map(|ids| ids.iter().filter_map(|id| id.as_u64()).collect())
            .unwrap_or_default();
        let minimized = info.get("minimized").and_then(|v| v.as_bool()).unwrap_or(false);
        let max_height =
            info.get("max_height").and_then(|v| v.as_f64()).filter(|h| *h > 0.).map(|h| px(crate::convert::to_f32(h)));
        Some(Self::with_view(View { collapsed, minimized, max_height }, window, cx))
    }

    fn with_view(view: View, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let View { collapsed, minimized, max_height } = view;
        cx.new(|cx| {
            let mut subscriptions = vec![
                cx.observe(&Sessions::global(cx), |this: &mut Self, _, cx| this.sync_sessions(cx)),
                // A pointer that leaves without a mouse-leave must not keep
                // the order for good: leaving the window lets it go too.
                cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                    if !window.is_window_active() {
                        this.set_hovered(false, cx);
                    }
                }),
            ];
            if let Some(projects) = Projects::global(cx) {
                subscriptions.push(cx.observe(&projects, |this, _, cx| this.refresh(cx)));
            }
            let mut this = Self {
                focus: cx.focus_handle(),
                shown: Tree::default(),
                collapsed,
                selected: None,
                hovered: false,
                laid: 0,
                minimized,
                max_height,
                marks: HashMap::new(),
                session_watch: HashMap::new(),
                scroll: ScrollHandle::new(),
                _tasks: vec![Self::tick_loop(cx)],
                _subscriptions: subscriptions,
            };
            this.sync_sessions(cx);
            this
        })
    }

    /// Draw again every [`REFRESH_EVERY`], for the times in state.
    fn tick_loop(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REFRESH_EVERY).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
    }

    /// Follow the sessions: watch each for a change to its row, and build
    /// the tree again for the ones that came or went.
    fn sync_sessions(&mut self, cx: &mut Context<Self>) {
        let sessions = Sessions::global(cx).read(cx).all();
        let ids: HashSet<u64> = sessions.iter().map(|session| session.read(cx).id).collect();
        self.session_watch.retain(|id, _| ids.contains(id));
        self.marks.retain(|id, _| ids.contains(id));
        for session in sessions {
            let id = session.read(cx).id;
            if self.session_watch.contains_key(&id) {
                continue;
            }
            self.marks.insert(id, Mark::of(&session, cx));
            let watch = cx.observe(&session, move |this, session, cx| {
                let mark = Mark::of(&session, cx);
                if this.marks.get(&id) != Some(&mark) {
                    this.marks.insert(id, mark);
                    this.refresh(cx);
                }
            });
            self.session_watch.insert(id, watch);
        }
        self.refresh(cx);
    }

    /// Build the tree from the sessions now; while the pointer is over the
    /// Inbox, keep what shows where it is (R2.5). A selected line that left
    /// passes the selection to the line now at its place.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let before = self.selected_ix();
        let computed = Tree::build(entries(cx));
        self.shown = if self.hovered { self.shown.kept(computed) } else { computed };
        if before.is_some() && self.selected_ix().is_none() {
            let items = self.items();
            self.selected = before.and_then(|ix| items.get(ix.min(items.len().saturating_sub(1))).copied());
        }
        cx.notify();
    }

    /// The pointer came over the Inbox or left it; leaving applies the
    /// moves that waited.
    fn set_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if self.hovered != hovered {
            self.hovered = hovered;
            if !hovered {
                self.refresh(cx);
            }
        }
    }

    /// Whether the order is kept because the pointer is over the Inbox.
    pub fn is_frozen(&self) -> bool {
        self.hovered
    }

    /// How many lines the Inbox draws for `tree`, built from the sessions
    /// now, with its headers collapsed as they are (R5.1, R5.2).
    pub fn line_count(&self, tree: &Tree) -> usize {
        tree.lines(&self.collapsed)
    }

    /// The line count the Inbox was last laid out for (R5.2).
    pub fn laid_lines(&self) -> usize {
        self.laid
    }

    /// Lay the Inbox out for `lines`: none hides it (R5.1).
    pub fn set_laid(&mut self, lines: usize, cx: &mut Context<Self>) {
        if self.laid != lines {
            self.laid = lines;
            cx.notify();
        }
    }

    /// Shown in its slot: it has rows laid out and is not minimized.
    pub fn is_shown(&self) -> bool {
        self.laid > 0 && !self.minimized
    }

    pub fn is_minimized(&self) -> bool {
        self.minimized
    }

    /// Minimize to the strip, or restore (R5.3). The layout keeps it.
    pub fn set_minimized(&mut self, minimized: bool, cx: &mut Context<Self>) {
        if self.minimized != minimized {
            self.minimized = minimized;
            cx.emit(PanelEvent::LayoutChanged);
            cx.notify();
        }
    }

    /// A height the owner dragged, the most the Inbox grows to (R5.2).
    pub fn max_height(&self) -> Option<Pixels> {
        self.max_height
    }

    pub fn set_max_height(&mut self, height: Option<Pixels>, cx: &mut Context<Self>) {
        if self.max_height != height {
            self.max_height = height;
            cx.emit(PanelEvent::LayoutChanged);
        }
    }

    /// The tree drawn.
    pub fn tree(&self) -> &Tree {
        &self.shown
    }

    /// How many rows the Inbox shows, collapsed or not.
    pub fn row_count(&self) -> usize {
        self.shown.row_count()
    }

    pub fn selected(&self) -> Option<Item> {
        self.selected
    }

    pub fn is_collapsed(&self, project: ProjectId) -> bool {
        self.collapsed.contains(&project)
    }

    /// Collapse or expand a project's header (R2.6).
    pub fn set_collapsed(&mut self, project: ProjectId, collapsed: bool, cx: &mut Context<Self>) {
        let changed = if collapsed { self.collapsed.insert(project) } else { self.collapsed.remove(&project) };
        if changed {
            if collapsed && matches!(self.selected, Some(Item::Row(id)) if self.row_project(id) == Some(project)) {
                self.selected = Some(Item::Header(project));
            }
            cx.emit(PanelEvent::LayoutChanged);
            cx.notify();
        }
    }

    fn row_project(&self, session: u64) -> Option<ProjectId> {
        let rows = self.shown.headers.iter().flat_map(|header| &header.rows);
        rows.into_iter().find(|row| row.entry.session == session).map(|row| row.entry.project)
    }

    /// The selectable lines, in order: headers unless hidden (R2.2), and
    /// the rows of the expanded ones.
    pub fn items(&self) -> Vec<Item> {
        let headers = self.shown.shows_headers();
        let mut items = Vec::new();
        for header in &self.shown.headers {
            if headers {
                items.push(Item::Header(header.project));
                if self.collapsed.contains(&header.project) {
                    continue;
                }
            }
            items.extend(header.rows.iter().map(|row| Item::Row(row.entry.session)));
        }
        items
    }

    fn selected_ix(&self) -> Option<usize> {
        let selected = self.selected?;
        self.items().iter().position(|item| *item == selected)
    }

    /// The lines drawn, in order.
    pub fn lines(&self, cx: &App) -> Vec<Line> {
        let headers = self.shown.shows_headers();
        let sessions = Sessions::global(cx).read(cx);
        let mut lines = Vec::new();
        for header in &self.shown.headers {
            let collapsed = headers && self.collapsed.contains(&header.project);
            if headers {
                let name = Projects::name(Some(header.project), cx).unwrap_or_default().into();
                lines.push(Line::Header { project: header.project, name, counts: header.counts(), collapsed });
            }
            if collapsed {
                continue;
            }
            for row in &header.rows {
                let session = row.entry.session;
                let mark =
                    self.marks.get(&session).cloned().or_else(|| sessions.get(session).map(|s| Mark::of(&s, cx)));
                let Some(mark) = mark else { continue };
                lines.push(Line::Row {
                    session,
                    project: header.project,
                    group: row.group,
                    label: mark.label.clone(),
                    detail: detail(row.entry.status, mark.msg.as_deref()),
                    time: row::elapsed(row.entry.since.elapsed()),
                    unread: row.entry.unread,
                });
            }
        }
        lines
    }

    // ---- actions ----

    fn select(&mut self, item: Item, cx: &mut Context<Self>) {
        self.selected = Some(item);
        if let Some(ix) = self.selected_ix() {
            self.scroll.scroll_to_item(ix);
        }
        cx.notify();
    }

    fn select_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let items = self.items();
        let Some(last) = items.len().checked_sub(1) else { return };
        let ix = match (self.selected_ix(), forward) {
            (None, true) => 0,
            (None, false) => last,
            (Some(ix), true) => (ix + 1).min(last),
            (Some(ix), false) => ix.saturating_sub(1),
        };
        self.select(items[ix], cx);
    }

    fn on_select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        self.select_step(false, cx);
    }

    fn on_select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.select_step(true, cx);
    }

    fn on_expand(&mut self, _: &Expand, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(Item::Header(project)) = self.selected {
            self.set_collapsed(project, false, cx);
        }
    }

    fn on_collapse(&mut self, _: &Collapse, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(Item::Header(project)) = self.selected {
            self.set_collapsed(project, true, cx);
        }
    }

    fn on_activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected {
            Some(Item::Row(session)) => self.go_to(session, window, cx),
            Some(Item::Header(project)) => self.toggle(project, window, cx),
            None => {}
        }
    }

    fn on_read_selected(&mut self, _: &ReadSelected, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected {
            Some(Item::Row(session)) => {
                self.mark_read(session, cx);
                if self.group_of(session) == Some(Group::Done) {
                    self.dismiss(session, cx);
                }
            }
            Some(Item::Header(project)) => self.toggle(project, window, cx),
            None => {}
        }
    }

    fn on_back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        // After this update: the workspace reads the panels, this one too.
        window.defer(cx, |window, cx| {
            workspace::update_workspace(window, cx, |ws, window, cx| ws.return_from_inbox(window, cx));
        });
    }

    fn on_dismiss(&mut self, action: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(action.session, cx);
    }

    fn on_clear_status(&mut self, action: &ClearStatus, _: &mut Window, cx: &mut Context<Self>) {
        with_session(action.session, cx, |session, cx| session.clear_status(cx));
    }

    fn on_go_to(&mut self, action: &GoTo, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(action.session, window, cx);
    }

    fn on_mark_read(&mut self, action: &MarkRead, _: &mut Window, cx: &mut Context<Self>) {
        self.mark_read(action.session, cx);
    }

    fn on_dismiss_all_done(&mut self, _: &DismissAllDone, _: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_all_done(cx);
    }

    /// Dismiss every Done row the Inbox shows (R4.3).
    pub fn dismiss_all_done(&mut self, cx: &mut Context<Self>) {
        let done: Vec<u64> = self
            .shown
            .headers
            .iter()
            .flat_map(|header| &header.rows)
            .filter(|row| row.group == Group::Done)
            .map(|row| row.entry.session)
            .collect();
        for session in done {
            self.dismiss(session, cx);
        }
    }

    fn group_of(&self, session: u64) -> Option<Group> {
        let rows = self.shown.headers.iter().flat_map(|header| &header.rows);
        rows.into_iter().find(|row| row.entry.session == session).map(|row| row.group)
    }

    fn dismiss(&mut self, session: u64, cx: &mut Context<Self>) {
        with_session(session, cx, |session, cx| session.dismiss(cx));
    }

    fn mark_read(&mut self, session: u64, cx: &mut Context<Self>) {
        with_session(session, cx, |session, cx| session.mark_read(cx));
    }

    /// Go where the session's Projects panel row goes (R4.1).
    fn go_to(&mut self, session: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Item::Row(session), cx);
        projects::go_to_session(session, true, &self.focus, window, cx);
    }

    fn toggle(&mut self, project: ProjectId, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Item::Header(project), cx);
        projects::make_current(Some(project), window, cx);
        let collapsed = self.is_collapsed(project);
        self.set_collapsed(project, !collapsed, cx);
    }

    /// Click line `item` as the mouse would.
    pub fn click(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        match item {
            Item::Row(session) => self.go_to(session, window, cx),
            Item::Header(project) => self.toggle(project, window, cx),
        }
    }

    /// Select a line before its menu opens; its project becomes current
    /// (spec 008 R4.3).
    fn on_line_menu(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.select(item, cx);
        let project = match item {
            Item::Header(project) => Some(project),
            Item::Row(session) => self.row_project(session),
        };
        projects::make_current(project, window, cx);
    }

    // ---- rendering ----

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let counts = self.shown.counts();
        let focus = self.focus.clone();
        h_flex()
            .id("inbox-header")
            .h(size::HEADER_HEIGHT)
            .flex_shrink_0()
            .pl_3()
            .pr_1()
            .gap_1()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .text_size(px(11.))
            .font_semibold()
            .text_color(theme.muted_foreground)
            .child(div().flex_1().min_w_0().truncate().child("INBOX"))
            .child(render_counts("inbox-total", counts, cx))
            .child(
                Button::new("inbox-minimize")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Minus)
                    .tooltip_with_action("Minimize", &MinimizeInbox, None)
                    .on_click(cx.listener(|this, _, window, cx| {
                        // After this update: the workspace updates the Inbox.
                        let focus = this.focus.clone();
                        window.defer(cx, move |window, cx| focus.dispatch_action(&MinimizeInbox, window, cx));
                    })),
            )
            .context_menu(move |menu: PopupMenu, _, _| {
                menu.action_context(focus.clone()).menu_with_disabled(
                    "Dismiss all done",
                    Box::new(DismissAllDone),
                    counts.done == 0,
                )
            })
    }

    fn render_line(
        &self,
        line: Line,
        indent: bool,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let item = line.item();
        let selected = self.selected == Some(item);
        let id: SharedString = match &line {
            Line::Header { project, .. } => format!("inbox-header:{project}").into(),
            Line::Row { session, .. } => format!("inbox-row:{}", crate::sessions::terminal::key_for(*session)).into(),
        };
        let pill = h_flex()
            .size_full()
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .pl(ROW_PAD_LEFT + if indent { INDENT } else { px(0.) })
            .pr_1()
            .gap(GAP)
            .text_size(LABEL_TEXT)
            .map(|this| match (selected, focused) {
                (true, true) => this.bg(theme.list_active).border_color(theme.list_active_border),
                (true, false) => this.bg(theme.list_active.opacity(0.5)),
                (false, _) => this.hover(|s| s.bg(theme.list_hover)),
            });
        let line_div = div()
            .id(ElementId::Name(id))
            .test_support()
            .h(ROW_HEIGHT)
            .w_full()
            .px(ROW_INSET)
            .py(px(1.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.click(item, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| this.on_line_menu(item, window, cx)),
            );
        match line {
            Line::Header { project, name, counts, collapsed } => {
                // A collapsed header shows its most urgent row's badge (R2.6).
                let urgent = collapsed
                    .then(|| self.shown.headers.iter().find(|header| header.project == project)?.most_urgent().copied())
                    .flatten();
                let badge = urgent.and_then(|row| {
                    let badge = badges::badge(row.entry.status, row.entry.unread)?;
                    Some(
                        badges::badge_alone(
                            "inbox-header",
                            &crate::sessions::terminal::key_for(row.entry.session),
                            badge,
                            cx,
                        )
                        .into_any_element(),
                    )
                });
                let chevron = Icon::new(if collapsed { IconName::ChevronRight } else { IconName::ChevronDown })
                    .size(px(14.))
                    .text_color(theme.muted_foreground);
                line_div
                    .child(
                        pill.child(div().w(CHEVRON_WIDTH).flex_shrink_0().flex().justify_center().child(chevron))
                            .child(div().flex_1().min_w_0().truncate().font_semibold().child(name))
                            .children(badge)
                            .child(render_counts(&format!("inbox-counts:{project}"), counts, cx)),
                    )
                    .into_any_element()
            }
            Line::Row { session, group, label, detail, time, unread, .. } => {
                let Some(entity) = Sessions::global(cx).read(cx).get(session) else {
                    return line_div.into_any_element();
                };
                let read = entity.read(cx);
                let (key, spec) = (read.key(), &read.spec);
                let status = read.status();
                let icon: Arc<[u8]> = read.icon_source().svg().into();
                let tint = identity::tint(spec);
                let badge = badges::badge(status.status(), status.unread());
                let tooltip: SharedString = [
                    Some(label.to_string()),
                    Projects::name(spec.project, cx),
                    status::describe(status.status(), status.source()),
                    Some(detail.to_string()),
                    spec.current_dir().map(|dir| dir.display().to_string()),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\n")
                .into();
                let fit = self.fit(&label, &detail, &time, unread, indent, window);
                let muted = theme.muted_foreground;
                let menu_focus = self.focus.clone();
                line_div
                    .child(
                        pill.child(badges::icon_with_badge("inbox", &key, &icon, tint, badge, cx))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(fit.label + px(1.))
                                    .min_w_0()
                                    .truncate()
                                    .when(unread, |this| this.font_weight(FontWeight::SEMIBOLD))
                                    .child(label),
                            )
                            .when(fit.detail > px(0.), |this| {
                                this.child(
                                    div()
                                        .flex_shrink_0()
                                        .max_w(fit.detail + px(1.))
                                        .min_w_0()
                                        .truncate()
                                        .text_size(DETAIL_TEXT)
                                        .text_color(muted)
                                        .child(detail),
                                )
                            })
                            .child(div().flex_1())
                            .child(div().flex_shrink_0().mr_1().text_size(TIME_TEXT).text_color(muted).child(time)),
                    )
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                    })
                    .context_menu(move |menu: PopupMenu, _, _| {
                        let menu = menu
                            .action_context(menu_focus.clone())
                            .menu("Go to", Box::new(GoTo { session }))
                            .menu("Mark read", Box::new(MarkRead { session }))
                            .separator();
                        match group {
                            Group::Done => menu.menu("Dismiss", Box::new(Dismiss { session })),
                            Group::NeedsYou => menu.menu("Clear status", Box::new(ClearStatus { session })),
                        }
                    })
                    .into_any_element()
            }
        }
    }

    /// The widths a row's label and detail get in the panel's width as
    /// last laid out (R3.2); before the first layout, room for everything.
    fn fit(&self, label: &str, detail: &str, time: &str, unread: bool, indent: bool, window: &mut Window) -> row::Fit {
        let style = window.text_style();
        let measure = |text: &str, size: Pixels, weight: FontWeight| {
            if text.is_empty() {
                return px(0.);
            }
            let mut run = style.to_run(text.len());
            run.font.weight = weight;
            window.text_system().layout_line(text, size, &[run], None).width
        };
        let label_weight = if unread { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
        let widths = Widths {
            label: measure(label, LABEL_TEXT, label_weight),
            detail: GAP + measure(detail, DETAIL_TEXT, FontWeight::NORMAL),
            fixed: GAP * 2. + measure(time, TIME_TEXT, FontWeight::NORMAL) + px(4.),
        };
        let width = self.scroll.bounds().size.width;
        let available = if width > px(0.) {
            width
                - ROW_INSET * 2.
                - px(2.)
                - ROW_PAD_LEFT
                - if indent { INDENT } else { px(0.) }
                - px(4.)
                - ICON_WIDTH
                - GAP
        } else {
            Pixels::MAX
        };
        let fit = row::fit(available, widths);
        row::Fit { label: fit.label, detail: (fit.detail - GAP).max(px(0.)) }
    }
}

/// A row's detail (R3.1): the shown record's `msg`, else the status.
fn detail(status: status::Status, msg: Option<&str>) -> SharedString {
    if let Some(msg) = msg {
        msg.to_string().into()
    } else {
        let label = status.label();
        let mut chars = label.chars();
        chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default().into()
    }
}

/// The amber count of Needs you rows and the green count of Done rows,
/// each hidden at zero (R2.1).
pub fn render_counts(id: &str, counts: Counts, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let count = |kind: &str, count: usize, color: Hsla| {
        (count > 0).then(|| {
            div()
                .id(SharedString::from(format!("{id}:{kind}")))
                .test_support()
                .flex_shrink_0()
                .px_1()
                .rounded(px(3.))
                .bg(color.opacity(0.16))
                .text_color(color)
                .text_size(px(11.))
                .font_semibold()
                .child(count.to_string())
        })
    };
    h_flex().flex_shrink_0().gap_1().children(count("needs", counts.needs, theme.warning)).children(count(
        "done",
        counts.done,
        theme.green,
    ))
}

fn with_session(id: u64, cx: &mut App, f: impl FnOnce(&mut TerminalSession, &mut Context<TerminalSession>)) {
    if let Some(session) = Sessions::global(cx).read(cx).get(id) {
        session.update(cx, f);
    }
}

impl ScrynePanel for InboxPanel {
    fn key(&self) -> SharedString {
        INBOX_KEY.into()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::Inbox
    }
    fn label(&self, _cx: &App) -> SharedString {
        "Inbox".into()
    }
    fn detail(&self, _cx: &App) -> SharedString {
        "what needs you".into()
    }
}

impl EventEmitter<PanelEvent> for InboxPanel {}

impl Focusable for InboxPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for InboxPanel {
    fn panel_name(&self) -> &'static str {
        INBOX_PANEL
    }

    /// The layout keeps the collapsed headers (R2.6), whether it is
    /// minimized (R5.3) and a height the owner dragged (R5.2).
    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self.panel_name());
        let mut collapsed: Vec<ProjectId> = self.collapsed.iter().copied().collect();
        collapsed.sort_unstable();
        let mut info = serde_json::json!({"collapsed": collapsed});
        if self.minimized {
            info["minimized"] = true.into();
        }
        if let Some(height) = self.max_height {
            info["max_height"] = f32::from(height).into();
        }
        state.info = PanelInfo::panel(info);
        state
    }

    /// Hidden with no rows laid out, and while minimized (R5.1, R5.3): the
    /// dock collapses its slot and the panels sharing its split take it.
    fn visible(&self, _: &App) -> bool {
        self.is_shown()
    }
}

impl Panel for InboxPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Kit's X stays: closing the Inbox asks nothing.
        let title = div().id("tab-inbox").child(self.label(cx));
        super::tab::chrome(self.key(), title, super::tab::TabFlags::default(), false, super::tab::no_items, cx)
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for InboxPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.contains_focused(window, cx);
        let indent = self.shown.shows_headers();
        let lines = self.lines(cx);
        let rows: Vec<AnyElement> = lines
            .into_iter()
            .map(|line| {
                let indent = indent && matches!(line, Line::Row { .. });
                self.render_line(line, indent, focused, window, cx)
            })
            .collect();
        v_flex()
            .id("inbox")
            .test_support()
            .size_full()
            .track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| this.set_hovered(*hovered, cx)))
            .on_action(cx.listener(Self::on_select_prev))
            .on_action(cx.listener(Self::on_select_next))
            .on_action(cx.listener(Self::on_expand))
            .on_action(cx.listener(Self::on_collapse))
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_read_selected))
            .on_action(cx.listener(Self::on_back))
            .on_action(cx.listener(Self::on_dismiss))
            .on_action(cx.listener(Self::on_clear_status))
            .on_action(cx.listener(Self::on_go_to))
            .on_action(cx.listener(Self::on_mark_read))
            .on_action(cx.listener(Self::on_dismiss_all_done))
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(self.render_header(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("inbox-rows")
                            .test_support()
                            .size_full()
                            .py(size::LIST_PADDING)
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(rows),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::detail;
    use crate::sessions::status::Status;

    #[test]
    fn the_detail_is_the_msg_else_the_status() {
        assert_eq!(detail(Status::NeedsPermission, Some("Edit main.rs?")), "Edit main.rs?");
        assert_eq!(detail(Status::NeedsPermission, None), "Needs permission");
        assert_eq!(detail(Status::Done, None), "Done");
        assert_eq!(detail(Status::Exited, None), "Exited");
    }
}
