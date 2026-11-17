//! Terminal sessions, owned by [`Sessions`]: each runs on the local
//! scryned (spec 011 R9), and the UI keeps its screen, a `Term` the
//! daemon's checkpoint and output are written to (see [`super::daemon`]).
//!
//! A session lives as long as the app (or until [`Sessions::close`]), never as
//! long as a panel, and its process outlives the app. Events cross from the
//! connection's thread to the GPUI side through a channel, and a foreground
//! task coalesces redraw wakeups, so an output flood costs at most one
//! `cx.notify()` per few milliseconds whether or not any panel is showing
//! the session.

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::{Event as TermEvent, EventListener, WindowSize},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point},
    sync::FairMutex,
    term::{Term, TermMode},
    vte::ansi::Rgb,
};
use gpui_kit::component::{ActiveTheme as _, Theme};
use gpui_kit::{
    App, AppContext, AsyncApp, ClipboardItem, Context, Entity, Global, SharedString, Subscription, Task, WeakEntity,
};
use scryne_client::SendError;
use scryne_protocol::{self as protocol, Request, SessionCreate, Size, StatusAction};
use scryne_status::{status::READ_AFTER, watch::LineWatcher};
use uuid::Uuid;

use super::{
    daemon::{Daemon, LinkState, Notice, Screen},
    identity,
    launch::{self, SessionProfile},
    restore, status,
    status_view::StatusView,
};
use crate::attention::{Attention, AttentionEntry};
use crate::config::{WatchRule, WatchState};
use crate::panels::terminal::TerminalPalette;
use crate::platform::{self, login_shell};

/// How long the UI waits after the first wakeup before redrawing, so a burst
/// of output becomes one frame.
const WAKEUP_COALESCE: Duration = Duration::from_millis(6);

/// Sizes below this are layout transients (a collapsing dock, a panel being
/// dragged), not something worth making the shell redraw for.
const MIN_COLS: u16 = 8;
const MIN_ROWS: u16 = 2;

/// How to start a terminal session.
#[derive(Clone, Debug)]
pub struct ShellSpec {
    /// The session's identity, kept across restarts in the layout and given
    /// to the child as `SCRYNE_SESSION_ID`. A new spec gets a fresh one.
    pub session_id: Uuid,
    /// The name the owner gave the session; empty for the automatic label
    /// (see [`super::identity::label`]).
    pub title: SharedString,
    /// The session's own icon, a bundled name or an SVG path; `None` uses
    /// the profile's (see [`super::identity::icon`]).
    pub icon: Option<String>,
    /// `None` uses the user's login shell (`$SHELL`, falling back to `/bin/sh`;
    /// PowerShell on Windows).
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// Where the session's shell last said it was (OSC 3008 or 7), if it has
    /// said so. A session restores here, and `{cwd}` and New session use it.
    pub live_cwd: Option<PathBuf>,
    /// Extra environment variables. The session's own (see
    /// [`launch::session_env`]) are set after these and win.
    pub env: Vec<(String, String)>,
    /// Rules matched against output lines; a match sets the rule's status
    /// on the session. Lines are tested when complete and, for prompts that
    /// end without a newline, whenever output pauses (see `LineWatcher`).
    pub watch: Vec<WatchRule>,
    /// The profile the session started from, if any.
    pub profile: Option<SessionProfile>,
    /// The agent's conversation id, made at launch when the profile's
    /// `command` uses `{agent_session}`.
    pub agent_session: Option<String>,
    /// Whether the session was an agent when the layout it was restored from
    /// was saved, and the `app` it had reported. Hints for what a relaunch
    /// does (see [`restore::decide_with`]); not saved with the spec.
    pub was_agent: Option<bool>,
    pub last_app: Option<String>,
    /// Typed into the shell once it is ready (see
    /// [`launch::wait_before_typing`]). Not persisted: what a restored
    /// session types is decided when it is restored.
    pub command: Option<String>,
    /// When the session was last focused, as a count shared by all
    /// sessions (see [`Sessions::next_focus`]); 0 if never.
    pub last_focused: u64,
    /// The project the session belongs to (see
    /// [`crate::workspace::projects`]); `None` until it joins one.
    pub project: Option<u64>,
}

impl Default for ShellSpec {
    fn default() -> Self {
        Self {
            session_id: Uuid::new_v4(),
            title: SharedString::default(),
            icon: None,
            program: None,
            args: Vec::new(),
            cwd: None,
            live_cwd: None,
            env: Vec::new(),
            watch: Vec::new(),
            profile: None,
            agent_session: None,
            command: None,
            was_agent: None,
            last_app: None,
            last_focused: 0,
            project: None,
        }
    }
}

impl ShellSpec {
    /// The program actually run: `program`, or the login shell.
    pub fn resolved_program(&self) -> String {
        self.program.clone().unwrap_or_else(login_shell)
    }

    /// The directory the session is in: where its shell last said it was,
    /// while that exists, else the one it started in.
    pub fn current_dir(&self) -> Option<PathBuf> {
        self.live_cwd.clone().filter(|dir| dir.is_dir()).or_else(|| self.cwd.clone())
    }

    /// What the layout keeps of this spec, as a terminal panel's saved state.
    pub fn to_layout(&self) -> serde_json::Value {
        serde_json::json!({
            "session_id": self.session_id,
            "title": self.title,
            "icon": self.icon,
            "program": self.program,
            "args": self.args,
            "cwd": self.cwd,
            "live_cwd": self.live_cwd,
            "watch": self.watch,
            "profile": self.profile,
            "agent_session": self.agent_session,
            "last_focused": self.last_focused,
            "project": self.project,
        })
    }

    /// A spec from a terminal panel's saved state. Missing or unreadable
    /// fields get their defaults, so a layout from an older Scryne still
    /// restores (with a fresh session id).
    pub fn from_layout(info: &serde_json::Value) -> Self {
        fn field<T: serde::de::DeserializeOwned>(info: &serde_json::Value, name: &str) -> Option<T> {
            let value = info.get(name).filter(|value| !value.is_null())?;
            serde_json::from_value(value.clone())
                .map_err(|err| eprintln!("scryne: ignoring the saved terminal's {name}: {err}"))
                .ok()
        }
        let mut spec = Self {
            title: field::<String>(info, "title").unwrap_or_default().into(),
            icon: field(info, "icon"),
            program: field(info, "program"),
            args: field(info, "args").unwrap_or_default(),
            cwd: field(info, "cwd"),
            live_cwd: field(info, "live_cwd"),
            watch: saved_watch(info),
            profile: field(info, "profile"),
            agent_session: field(info, "agent_session"),
            was_agent: field(info, "agent"),
            last_app: field(info, "app"),
            last_focused: field(info, "last_focused").unwrap_or_default(),
            project: field(info, "project"),
            ..Self::default()
        };
        if let Some(id) = field(info, "session_id") {
            spec.session_id = id;
        }
        spec
    }
}

/// A layout's watch rules: objects, or the plain patterns an older Scryne
/// saved.
fn saved_watch(info: &serde_json::Value) -> Vec<WatchRule> {
    let Some(rules) = info.get("watch").and_then(|watch| watch.as_array()) else { return Vec::new() };
    rules
        .iter()
        .filter_map(|rule| match rule.as_str() {
            Some(pattern) => Some(WatchRule::new(pattern)),
            None => serde_json::from_value(rule.clone())
                .map_err(|err| eprintln!("scryne: ignoring a saved watch rule: {err}"))
                .ok(),
        })
        .collect()
}

/// The concrete `Term` a session drives. Exposed so the panel's element can
/// lock and render it.
pub type SessionTerm = Term<Listener>;

/// How the process ended, once it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    /// Exit code, or `None` when killed by a signal or unknown.
    pub code: Option<i32>,
    /// The signal that ended it, if one did.
    pub signal: Option<i32>,
}

/// Where the session's screen stands with the daemon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attach {
    /// Waiting for the first checkpoint.
    Attaching,
    Attached,
    /// The connection is lost; the last screen stays and takes no input
    /// until the session reattaches (R9.3).
    Disconnected,
    /// The daemon has no such session, or could not start it.
    Ended,
}

pub struct TerminalSession {
    pub id: u64,
    pub spec: ShellSpec,
    screen: Arc<Screen>,
    daemon: Daemon,
    pid: Option<u32>,
    /// Title set by the program (OSC 0/2), if any.
    osc_title: Option<SharedString>,
    repo: Option<String>,
    /// "agent not running", shown until used or typed over (spec R5).
    banner: Option<restore::Banner>,
    exit: Option<ExitInfo>,
    /// What the daemon says the session is doing.
    status: StatusView,
    attach: Attach,
    /// The size the panel wants; the screen takes it while this UI controls
    /// the session.
    size: WindowSize,
    /// Colors answered to OSC 4/10/11 queries: from the theme at spawn and
    /// on theme changes, then from whoever renders.
    palette: Option<Arc<[Rgb; 269]>>,
    shut_down: bool,
    /// Since when the session has had keyboard focus in the active window,
    /// while it has.
    focused_since: Option<Instant>,
    /// State shared with the connection's thread (coalescing, output time).
    shared: Arc<Shared>,
    _events: Task<()>,
    /// Types the profile's command once the shell is ready.
    _typing: Option<Task<()>>,
    /// Reads the session after a second of keyboard focus.
    _read_timer: Option<Task<()>>,
    _theme: Subscription,
}

impl TerminalSession {
    /// Attention and panel key: `terminal:<id>`.
    pub fn key(&self) -> SharedString {
        key_for(self.id)
    }

    /// The relaunch banner, while it shows.
    pub fn banner(&self) -> Option<&restore::Banner> {
        self.banner.as_ref()
    }

    pub fn set_banner(&mut self, banner: Option<restore::Banner>, cx: &mut Context<Self>) {
        if self.banner != banner {
            self.banner = banner;
            cx.notify();
        }
    }

    /// The tab label (see [`identity::label`]).
    pub fn label(&self) -> SharedString {
        let report_title = self.status.title().filter(|_| self.status.is_agent());
        identity::label(&self.spec, self.osc_title.as_deref(), report_title)
    }

    /// The repository the session started in, which tells apart sessions
    /// with the same label.
    pub fn repo(&self) -> Option<&str> {
        self.repo.as_deref()
    }

    /// Name the session; an empty name brings back the automatic label.
    /// The daemon keeps it in the session's `meta`, and the registry is
    /// notified, so workspaces save the layout.
    pub fn rename(&mut self, name: &str, cx: &mut Context<Self>) {
        self.spec.title = name.trim().to_string().into();
        let meta = meta(&self.spec, &self.label());
        self.request(Request::SessionMeta { session_id: self.spec.session_id, meta });
        cx.notify();
        Sessions::global(cx).update(cx, |_, cx| cx.notify());
    }

    /// The title the program set (OSC 0/2), if any.
    pub fn program_title(&self) -> Option<SharedString> {
        self.osc_title.clone()
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn is_alive(&self) -> bool {
        self.exit.is_none() && !self.shut_down
    }

    /// How the process ended, or `None` while it runs.
    pub fn exit_info(&self) -> Option<ExitInfo> {
        self.exit
    }

    /// Where the screen stands with the daemon.
    pub fn attach_state(&self) -> Attach {
        self.attach
    }

    /// The connection is lost: the tab shows "Disconnected: reconnecting".
    pub fn is_disconnected(&self) -> bool {
        self.attach == Attach::Disconnected
    }

    /// What the daemon says the session is doing.
    pub fn status(&self) -> &StatusView {
        &self.status
    }

    /// The owner typed (key, IME or paste input from the panel): send it.
    /// The daemon's status model sees it arrive.
    pub fn type_input(&mut self, bytes: &[u8], _cx: &mut Context<Self>) {
        self.write(bytes);
    }

    /// The session has, or has lost, keyboard focus in the active window.
    /// Focus for a second reads it.
    pub fn set_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if !focused {
            self.focused_since = None;
        } else if self.focused_since.is_none() {
            self.focused_since = Some(Instant::now());
        }
        self.schedule_read(cx);
    }

    /// Wait out what is left of the second of focus that reads the session.
    fn schedule_read(&mut self, cx: &mut Context<Self>) {
        self._read_timer = None;
        let Some(since) = self.focused_since.filter(|_| self.status.unread()) else { return };
        let wait = (since + READ_AFTER).saturating_duration_since(Instant::now());
        self._read_timer = Some(cx.spawn(async move |this: WeakEntity<TerminalSession>, cx: &mut AsyncApp| {
            cx.background_executor().timer(wait).await;
            _ = this.update(cx, |session, cx| {
                if session.focused_since.is_some() && session.status.unread() {
                    session.mark_read(cx);
                }
            });
        }));
    }

    /// The owner looked, from the Inbox or by focus (spec 010 R4.2, R4.5).
    pub fn mark_read(&mut self, cx: &mut Context<Self>) {
        self.status_action(StatusAction::MarkRead, cx, |status, _| status.mark_read());
    }

    /// The owner dismissed a `done` or exit-0 session (spec 010 R4.3).
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.status_action(StatusAction::Dismiss, cx, StatusView::dismiss);
    }

    /// The owner cleared a needs-* or `error` session (spec 010 R4.4).
    pub fn clear_status(&mut self, cx: &mut Context<Self>) {
        self.status_action(StatusAction::Clear, cx, StatusView::clear);
    }

    /// The banner's button typed the line that starts the agent again.
    pub fn start_agent(&mut self, cx: &mut Context<Self>) {
        self.status_action(StatusAction::StartAgent, cx, |status, _| status.start_agent());
    }

    /// Ask the daemon, and show the owner's action at once.
    fn status_action(
        &mut self,
        action: StatusAction,
        cx: &mut Context<Self>,
        local: impl FnOnce(&mut StatusView, Instant),
    ) {
        self.changing_status(cx, |this, _| local(&mut this.status, Instant::now()));
        if let Err(err) = self.daemon.status(self.spec.session_id, action) {
            eprintln!("scryne: cannot send a status action to scryned: {err}");
        }
    }

    /// The session's status and unread mark, if it needs the owner.
    pub fn attention(&self) -> Option<AttentionEntry> {
        crate::attention::entry(self)
    }

    /// The icon to draw: the session's own, its profile's, the glyph of the
    /// agent that reported itself, else the terminal's.
    pub fn icon_source(&self) -> identity::IconSource {
        identity::icon_for(&self.spec, self.agent_app())
    }

    /// The `app` a reporting agent named, while the session is an agent.
    fn agent_app(&self) -> Option<&str> {
        self.status.app().filter(|_| self.status.is_agent())
    }

    /// Send bytes to the session as if typed. Disconnected or ended, it
    /// takes no input. After a newer attach took the session (`scry
    /// attach`), typing takes it back.
    pub fn write(&self, bytes: &[u8]) {
        if bytes.is_empty() || !self.takes_input() {
            return;
        }
        let session_id = self.spec.session_id;
        let sent = match self.daemon.input(session_id, bytes) {
            Err(SendError::NotController) => self.daemon.take_control(session_id, bytes),
            sent => sent,
        };
        if let Err(err) = sent {
            eprintln!("scryne: input for session {session_id} was not sent: {err}");
        }
    }

    fn takes_input(&self) -> bool {
        matches!(self.attach, Attach::Attaching | Attach::Attached) && self.is_alive()
    }

    /// Send bytes the terminal itself answers with (color, clipboard and
    /// size reports), while this UI controls the session (R5.9).
    fn reply(&self, bytes: &[u8]) {
        if !bytes.is_empty() && self.daemon.is_controller(self.spec.session_id) {
            let _ = self.daemon.input(self.spec.session_id, bytes);
        }
    }

    fn request(&self, request: Request) {
        if let Err(err) = self.daemon.send(request) {
            eprintln!("scryne: cannot send a request to scryned: {err}");
        }
    }

    /// Paste text (bracketed when the application enabled bracketed paste).
    /// Pasting is typing.
    pub fn paste(&mut self, text: &str, cx: &mut Context<Self>) {
        let bracketed = self.mode().contains(TermMode::BRACKETED_PASTE);
        // Terminals send line breaks as CR, like the Enter key.
        let body = text.replace("\r\n", "\r").replace('\n', "\r");
        if bracketed {
            // Strip a nested end marker so pasted text cannot end the paste early.
            let body = body.replace("\x1b[201~", "");
            self.type_input(format!("\x1b[200~{body}\x1b[201~").as_bytes(), cx);
        } else {
            self.type_input(body.as_bytes(), cx);
        }
    }

    /// Visible screen plus scrollback as plain text, for tests and the trial.
    pub fn text_snapshot(&self) -> String {
        let term = self.screen.term().lock();
        let grid = term.grid();
        let start = Point::new(grid.topmost_line(), Column(0));
        let end = Point::new(grid.bottommost_line(), grid.last_column());
        let mut text = term.bounds_to_string(start, end);
        drop(term);
        let trimmed = text.trim_end_matches(['\n', ' ']).len();
        text.truncate(trimmed);
        text
    }

    /// Just the visible screen (scrolled to the live bottom) as text. Cheaper
    /// than [`Self::text_snapshot`] for polling.
    pub fn screen_text(&self) -> String {
        let term = self.screen.term().lock();
        let grid = term.grid();
        let start = Point::new(Line(0), Column(0));
        let end = Point::new(grid.bottommost_line(), grid.last_column());
        term.bounds_to_string(start, end).trim_end_matches(['\n', ' ']).to_string()
    }

    /// Resize the screen and the session. Ignores degenerate sizes (hidden
    /// or collapsing panels) and unchanged grids, so layout churn never
    /// makes the shell redraw. Only the controller resizes the session;
    /// the size is kept for when this UI is. A size over [`Size::MAX`]
    /// is cut to it. Returns whether the wanted size changed.
    pub fn resize(&mut self, cols: u16, rows: u16, cell_w: u16, cell_h: u16) -> bool {
        if cols < MIN_COLS || rows < MIN_ROWS {
            return false;
        }
        let Size { cols, rows } = Size { cols, rows }.clamped();
        if self.size.num_cols == cols && self.size.num_lines == rows {
            return false;
        }
        self.size = WindowSize { num_lines: rows, num_cols: cols, cell_width: cell_w, cell_height: cell_h };
        self.apply_size();
        true
    }

    /// Give the screen and the session the wanted size, while this UI
    /// controls it and no checkpoint is rebuilding the screen.
    fn apply_size(&self) {
        let session_id = self.spec.session_id;
        if self.attach != Attach::Attached || !self.daemon.is_controller(session_id) {
            return;
        }
        let (cols, rows) = (self.size.num_cols, self.size.num_lines);
        if self.grid_size() == (cols, rows) {
            return;
        }
        if self.screen.resize(GridSize { cols: usize::from(cols), rows: usize::from(rows) }) {
            let _ = self.daemon.resize(session_id, Size { cols, rows });
        }
    }

    /// The screen's size in cells.
    pub fn grid_size(&self) -> (u16, u16) {
        let term = self.screen.term().lock();
        let cell = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        (cell(term.columns()), cell(term.screen_lines()))
    }

    /// Terminal modes (application cursor, bracketed paste, mouse, ...).
    pub fn mode(&self) -> TermMode {
        *self.screen.term().lock().mode()
    }

    /// The shared terminal state. Hold the lock briefly: the connection's
    /// thread writes output under it.
    pub fn term(&self) -> &Arc<FairMutex<SessionTerm>> {
        self.screen.term()
    }

    /// Scroll the viewport through scrollback.
    pub fn scroll(&self, scroll: Scroll) {
        self.screen.term().lock().scroll_display(scroll);
    }

    /// Clear Terminal (spec 009 R5.4): the daemon clears the session's
    /// screen and scrollback and sends a fresh checkpoint. The view returns
    /// to the live bottom at once.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        {
            let mut term = self.screen.term().lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        self.request(Request::SessionClear { session_id: self.spec.session_id });
        cx.notify();
    }

    /// Colors to answer OSC 4/10/11 color queries with (indexed like
    /// `alacritty_terminal::term::color::Colors`).
    pub fn set_palette(&mut self, palette: Arc<[Rgb; 269]>) {
        self.palette = Some(palette);
    }

    /// End the session: the daemon hangs up its process group, then kills
    /// it after 3 s. Output stays readable. Fails, and may be tried again,
    /// when the request cannot reach the daemon, so the session still runs;
    /// an end lost with the connection is sent again once it is back.
    pub fn shutdown(&mut self) -> Result<(), SendError> {
        if self.shut_down || self.attach == Attach::Ended || self.exit.is_some() {
            return Ok(());
        }
        self.daemon.end(self.spec.session_id)?;
        self.shut_down = true;
        Ok(())
    }

    /// What the indicators, the Inbox and the layout show of the status.
    fn shown(&self) -> (status::Status, status::Source, bool, bool, u64, Option<String>) {
        let m = &self.status;
        (m.status(), m.source(), m.unread(), m.is_agent(), m.identity_revision(), m.msg().map(str::to_owned))
    }

    /// Run `change`; when what is shown of the status changed, redraw, tell
    /// the registry (which saves the layout) and the observers of attention.
    fn changing_status<R>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self, &mut Context<Self>) -> R,
    ) -> R {
        let before = self.shown();
        let result = change(self, cx);
        if self.shown() != before {
            cx.notify();
            Sessions::global(cx).update(cx, |_, cx| cx.notify());
            Attention::changed(cx);
        }
        result
    }

    fn handle_events(&mut self, events: Vec<SessionEvent>, cx: &mut Context<Self>) {
        // Clear before reading the grid: output written after this point
        // sends a fresh wakeup instead of being lost.
        self.shared.wakeup.store(false, Ordering::Release);
        self.changing_status(cx, |this, cx| {
            for event in events {
                match event {
                    SessionEvent::Wakeup => {}
                    SessionEvent::Term(event) => this.handle_term_event(event, cx),
                    SessionEvent::Daemon(notice) => this.handle_notice(notice, cx),
                }
            }
        });
        cx.notify();
    }

    fn handle_notice(&mut self, notice: Notice, cx: &mut Context<Self>) {
        let now = Instant::now();
        match notice {
            Notice::Info(info) => {
                self.pid = Some(info.pid);
                self.status.apply(&info.status, now);
            }
            Notice::Changed(changed) => {
                let was_unread = self.status.unread();
                self.status.apply(&changed.status, now);
                let cwd = changed.cwd.map(PathBuf::from);
                if cwd.is_some() && self.spec.live_cwd != cwd {
                    self.spec.live_cwd = cwd;
                    // The registry is notified so that workspaces save the layout.
                    Sessions::global(cx).update(cx, |_, cx| cx.notify());
                }
                if let Some(exit) = changed.exit {
                    self.exit = Some(ExitInfo { code: exit.code, signal: exit.signal });
                }
                // A session with keyboard focus is read as it happens, as
                // the status model did before it moved to the daemon.
                if self.status.unread() && !was_unread && self.focused_since.is_some() {
                    self.mark_read(cx);
                }
                self.schedule_read(cx);
            }
            Notice::Attached { size } => {
                self.attach = Attach::Attached;
                if !self.daemon.is_controller(self.spec.session_id) {
                    self.size.num_cols = size.cols;
                    self.size.num_lines = size.rows;
                }
                self.apply_size();
            }
            Notice::Disconnected => {
                if self.attach != Attach::Ended {
                    self.attach = Attach::Disconnected;
                }
            }
            Notice::Ended(reason) => {
                self.attach = Attach::Ended;
                if self.exit.is_none() {
                    self.exit = Some(ExitInfo { code: None, signal: None });
                    self.status.ended(now);
                    self.screen.feed(format!("\r\n[{reason}]\r\n").as_bytes());
                }
            }
        }
    }

    fn handle_term_event(&mut self, event: TermEvent, cx: &mut Context<Self>) {
        match event {
            TermEvent::Title(title) => self.osc_title = Some(title.into()),
            TermEvent::ResetTitle => self.osc_title = None,
            TermEvent::ClipboardStore(_, text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            TermEvent::ClipboardLoad(_, format) => {
                let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                self.reply(format(&text).as_bytes());
            }
            TermEvent::ColorRequest(index, format) => {
                if let Some(rgb) = self.palette.as_ref().and_then(|p| p.get(index).copied()) {
                    self.reply(format(rgb).as_bytes());
                }
            }
            TermEvent::TextAreaSizeRequest(format) => self.reply(format(self.size).as_bytes()),
            // The daemon answers the other queries and keeps the status
            // (R5.1, R5.9); the rest are irrelevant here.
            _ => {}
        }
    }
}

/// What a session started as, for its status model.
fn status_setup(spec: &ShellSpec) -> status::Setup {
    let profile = spec.profile.as_ref().map(|p| &p.profile);
    // A restored session whose agent is not started again (it shows the
    // banner, or is a plain shell) runs no agent yet.
    status::Setup {
        agent: profile.is_some_and(|p| p.agent) && spec.was_agent != Some(false),
        command: spec.command.is_some(),
        monitor: profile.is_some_and(|p| p.monitor),
    }
}

/// What the daemon keeps of a session for other clients (R4.3): the
/// layout's fields, and the label `scry ls` shows.
fn meta(spec: &ShellSpec, label: &str) -> protocol::Meta {
    let mut meta = match spec.to_layout() {
        serde_json::Value::Object(map) => map,
        _ => protocol::Meta::new(),
    };
    meta.insert("label".into(), label.into());
    meta
}

/// The session `spec` describes, as `session.create` asks for it.
fn create_request(spec: &ShellSpec, size: Size) -> SessionCreate {
    let program = spec.resolved_program();
    let login = spec.program.is_none() && spec.args.is_empty() && platform::LOGIN_FLAG;
    let args = if login { vec!["-l".to_string()] } else { spec.args.clone() };
    // The session's identity comes last, so that `spec.env` cannot change it.
    let env = spec.env.iter().cloned().chain(launch::session_env(spec)).collect();
    SessionCreate {
        session_id: spec.session_id,
        argv: std::iter::once(program).chain(args).collect(),
        cwd: spec.current_dir().map(|dir| dir.to_string_lossy().into_owned()),
        env,
        size,
        watch: spec.watch.iter().map(watch_rule).collect(),
        setup: setup(status_setup(spec)),
        meta: meta(spec, &identity::label(spec, None, None)),
    }
}

fn watch_rule(rule: &WatchRule) -> protocol::WatchRule {
    let state = rule.state.map(|state| match state {
        WatchState::NeedsPermission => protocol::WatchState::NeedsPermission,
        WatchState::NeedsInput => protocol::WatchState::NeedsInput,
        WatchState::NeedsAuth => protocol::WatchState::NeedsAuth,
    });
    protocol::WatchRule { pattern: rule.pattern.clone(), state, until: rule.until.clone() }
}

fn setup(setup: status::Setup) -> protocol::Setup {
    protocol::Setup { agent: setup.agent, command: setup.command, monitor: setup.monitor }
}

impl Drop for TerminalSession {
    /// The UI no longer shows the session; it keeps running in the daemon
    /// unless it was ended (R7.2).
    fn drop(&mut self) {
        self.daemon.forget(self.spec.session_id);
    }
}

/// What the person reads when ending `session` did not reach scryned.
pub fn end_failed(session: &TerminalSession, err: &SendError) -> String {
    format!("{} was not ended: {err}; it is still running on scryned", session.label())
}

/// A session's attention and panel key.
pub fn key_for(id: u64) -> SharedString {
    format!("terminal:{id}").into()
}

/// Events delivered from the connection's thread to the session's
/// foreground task. The channel is unbounded, so output wakeups are
/// coalesced through a flag in [`Shared`]; the rest arrive at most once per
/// escape sequence the program sends or message the daemon sends.
pub enum SessionEvent {
    /// New output was written to the screen; redraw. Sent at most once
    /// until handled.
    Wakeup,
    Term(TermEvent),
    Daemon(Notice),
}

/// State the connection's thread and the session's foreground task share.
#[derive(Default)]
pub struct Shared {
    wakeup: AtomicBool,
    /// When output last arrived, for typing a profile's command once the
    /// shell is quiet: nanoseconds after [`clock_base`], plus one, so that 0
    /// means never. Atomic, since every output stores it.
    output_at: AtomicU64,
}

impl Shared {
    fn output_at(&self) -> Option<Instant> {
        let nanos = self.output_at.load(Ordering::Relaxed).checked_sub(1)?;
        Some(clock_base() + Duration::from_nanos(nanos))
    }

    fn note_output(&self) {
        let nanos = u64::try_from(clock_base().elapsed().as_nanos()).unwrap_or(u64::MAX - 1);
        self.output_at.store(nanos + 1, Ordering::Relaxed);
    }
}

/// The instant [`Shared::output_at`] counts from.
fn clock_base() -> Instant {
    static BASE: OnceLock<Instant> = OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

/// The screen's event sink, called on the connection's thread, so it only
/// forwards.
#[derive(Clone)]
pub struct Listener {
    tx: async_channel::Sender<SessionEvent>,
    shared: Arc<Shared>,
}

impl Listener {
    #[cfg(test)]
    pub(super) fn new(tx: async_channel::Sender<SessionEvent>) -> Self {
        Self { tx, shared: Arc::default() }
    }

    pub(super) fn note_output(&self) {
        self.shared.note_output();
    }

    /// New output: wake the session, unless a wakeup is already queued.
    pub(super) fn wake(&self) {
        if !self.shared.wakeup.swap(true, Ordering::AcqRel) {
            let _ = self.tx.try_send(SessionEvent::Wakeup);
        }
    }

    pub(super) fn send(&self, event: SessionEvent) {
        let _ = self.tx.try_send(event);
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        match event {
            // The daemon's emulator answers the queries it models (R5.9),
            // and the bell is its status model's.
            TermEvent::PtyWrite(_)
            | TermEvent::Bell
            | TermEvent::Wakeup
            | TermEvent::MouseCursorDirty
            | TermEvent::CursorBlinkingChange => {}
            other => self.send(SessionEvent::Term(other)),
        }
    }
}

/// Grid size handed to `Term::new` / `Term::resize`.
#[derive(Clone, Copy)]
pub struct GridSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Default)]
pub struct Sessions {
    next_id: u64,
    by_id: BTreeMap<u64, Entity<TerminalSession>>,
    /// The last value [`Self::next_focus`] gave out.
    focus_count: u64,
    /// The sessions of the layout being restored that resume with a
    /// `resume_latest` command (see [`restore::latest_sessions`]).
    latest: HashSet<Uuid>,
}

struct GlobalSessions(Entity<Sessions>);
impl Global for GlobalSessions {}

/// The app's connection to its daemon.
struct GlobalDaemon(Daemon);
impl Global for GlobalDaemon {}

/// The connection's state, kept current for the workspace to show.
pub struct DaemonState {
    pub state: LinkState,
}

struct GlobalDaemonState(Entity<DaemonState>);
impl Global for GlobalDaemonState {}

pub fn init(cx: &mut App) {
    let sessions = cx.new(|_| Sessions::default());
    cx.set_global(GlobalSessions(sessions));
    let daemon = Daemon::launch();
    let watch = daemon.watch();
    let state = cx.new(|_| DaemonState { state: daemon.state() });
    cx.set_global(GlobalDaemonState(state.clone()));
    cx.set_global(GlobalDaemon(daemon.clone()));
    cx.spawn(async move |cx: &mut AsyncApp| {
        while watch.recv().await.is_ok() {
            let current = daemon.state();
            state.update(cx, |s, cx| {
                if s.state != current {
                    s.state = current;
                    cx.notify();
                }
            });
        }
    })
    .detach();
}

/// The app's connection to the local daemon.
pub fn daemon(cx: &App) -> Daemon {
    cx.global::<GlobalDaemon>().0.clone()
}

/// The connection's state, which notifies when it changes.
pub fn daemon_state(cx: &App) -> Entity<DaemonState> {
    cx.global::<GlobalDaemonState>().0.clone()
}

impl Sessions {
    pub fn global(cx: &App) -> Entity<Sessions> {
        cx.global::<GlobalSessions>().0.clone()
    }

    /// Start a session in the daemon and register it. The session outlives
    /// any panel, and the app.
    pub fn spawn(spec: ShellSpec, cx: &mut App) -> anyhow::Result<Entity<TerminalSession>> {
        let sessions = Self::global(cx);
        let id = sessions.update(cx, |s, _| {
            s.next_id += 1;
            s.next_id
        });
        Self::spawn_with_id(id, spec, cx)
    }

    fn spawn_with_id(id: u64, spec: ShellSpec, cx: &mut App) -> anyhow::Result<Entity<TerminalSession>> {
        // Checked first, so that a pattern that is not a regex fails before
        // the daemon starts a process.
        LineWatcher::new(&spec.watch, 0)?;
        Self::register(id, spec, None, cx)
    }

    /// Start a session under a specific id (restoring a layout): reattach
    /// to it when the daemon still holds its session, else start it anew.
    /// Fails if the id is taken.
    pub fn spawn_as(id: u64, spec: ShellSpec, cx: &mut App) -> anyhow::Result<Entity<TerminalSession>> {
        let sessions = Self::global(cx);
        if sessions.read(cx).by_id.contains_key(&id) {
            anyhow::bail!("terminal session {id} already exists");
        }
        sessions.update(cx, |s, _| s.next_id = s.next_id.max(id));
        match daemon(cx).held(&spec.session_id) {
            Some(info) => Self::register(id, spec, Some(&info), cx),
            None => Self::spawn_with_id(id, spec, cx),
        }
    }

    /// Whether the daemon held the session `session_id` at launch, so a
    /// restored panel reattaches to it rather than relaunching it.
    pub fn is_held(session_id: &Uuid, cx: &App) -> bool {
        daemon(cx).held(session_id).is_some()
    }

    /// Make the session's entity and screen, then create the session in
    /// the daemon, or attach to `held`, the daemon's own.
    fn register(
        id: u64,
        spec: ShellSpec,
        held: Option<&protocol::SessionInfo>,
        cx: &mut App,
    ) -> anyhow::Result<Entity<TerminalSession>> {
        let daemon = daemon(cx);
        let (tx, rx) = async_channel::unbounded();
        let shared = Arc::new(Shared::default());
        let listener = Listener { tx, shared: shared.clone() };
        // Placeholder size until the first layout; the element resizes on paint.
        let size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 };
        let grid = held.map_or(Size { cols: 80, rows: 24 }, |info| info.size);
        let screen = Screen::new(listener, GridSize { cols: usize::from(grid.cols), rows: usize::from(grid.rows) });
        let session_id = spec.session_id;
        let sent = match held {
            Some(_) => daemon.attach(session_id, screen.clone()),
            None => daemon.create(create_request(&spec, Size { cols: 80, rows: 24 }), screen.clone()),
        };
        sent.map_err(|err| anyhow::anyhow!("scryned: {err}"))?;
        let launched = Instant::now();

        // Answer color queries before any panel paints (a background tab
        // that was never shown), and follow theme changes while hidden.
        let palette = |cx: &App| Some(Arc::new(TerminalPalette::from_theme(cx.theme()).rgb_table()));
        let initial_palette = palette(cx);
        let session = cx.new(|cx: &mut Context<TerminalSession>| {
            let theme = cx.observe_global::<Theme>(move |session, cx| session.palette = palette(cx));
            let events = cx.spawn(async move |this: WeakEntity<TerminalSession>, cx: &mut AsyncApp| {
                while let Ok(first) = rx.recv().await {
                    let coalesce = matches!(first, SessionEvent::Wakeup);
                    let mut batch = vec![first];
                    if coalesce {
                        cx.background_executor().timer(WAKEUP_COALESCE).await;
                    }
                    while batch.len() < 4096 {
                        match rx.try_recv() {
                            Ok(event) => batch.push(event),
                            Err(_) => break,
                        }
                    }
                    let ok = this.update(cx, |session, cx| session.handle_events(batch, cx));
                    if ok.is_err() {
                        break;
                    }
                }
            });
            // A reattached session is past its command.
            let command = spec.command.clone().filter(|_| held.is_none());
            let typing = command.map(|line| {
                let shared = shared.clone();
                cx.spawn(async move |this: WeakEntity<TerminalSession>, cx: &mut AsyncApp| {
                    loop {
                        let output = shared.output_at().map(|at| at.saturating_duration_since(launched));
                        match launch::wait_before_typing(launched.elapsed(), output) {
                            Some(wait) => cx.background_executor().timer(wait).await,
                            None => break,
                        }
                    }
                    _ = this.update(cx, |session, _| {
                        if session.is_alive() {
                            session.write(format!("{line}\r").as_bytes());
                        }
                    });
                })
            });
            let mut status = StatusView::new(status_setup(&spec), Instant::now());
            if let Some(info) = held {
                status.apply(&info.status, Instant::now());
            }
            TerminalSession {
                id,
                repo: spec.cwd.as_deref().and_then(identity::repo_name),
                spec,
                screen,
                daemon,
                pid: held.map(|info| info.pid),
                osc_title: None,
                banner: None,
                exit: None,
                status,
                attach: Attach::Attaching,
                size,
                palette: initial_palette,
                shut_down: false,
                focused_since: None,
                shared,
                _events: events,
                _typing: typing,
                _read_timer: None,
                _theme: theme,
            }
        });
        Self::global(cx).update(cx, |s, cx| {
            s.by_id.insert(id, session.clone());
            cx.notify();
        });
        Ok(session)
    }

    /// Note a saved layout about to be restored: which of its sessions are
    /// the latest per cwd and profile (`cwd` maps a saved directory to the
    /// one it restores in), and focus counts to continue from.
    pub fn note_layout(&mut self, layout: &serde_json::Value, cwd: impl Fn(&str) -> String) {
        self.latest = restore::latest_sessions(layout, cwd);
        let mut max = 0;
        restore::for_each_spec(layout, |info| {
            max = max.max(info.get("last_focused").and_then(|v| v.as_u64()).unwrap_or(0));
        });
        self.focus_count = self.focus_count.max(max);
    }

    /// Whether a restored session is the latest of its cwd and profile.
    pub fn is_latest(&self, session_id: &Uuid) -> bool {
        self.latest.contains(session_id)
    }

    /// A focus count higher than any given before.
    pub fn next_focus(&mut self) -> u64 {
        self.focus_count += 1;
        self.focus_count
    }

    pub fn get(&self, id: u64) -> Option<Entity<TerminalSession>> {
        self.by_id.get(&id).cloned()
    }

    pub fn all(&self) -> Vec<Entity<TerminalSession>> {
        self.by_id.values().cloned().collect()
    }

    /// End a session's process and forget it. Panels still holding the
    /// entity keep showing its final output. Fails when the end cannot
    /// reach scryned: the session is forgotten here but keeps running there.
    pub fn close(id: u64, cx: &mut App) -> Result<(), String> {
        let removed = Self::global(cx).update(cx, |s, cx| {
            cx.notify();
            s.by_id.remove(&id)
        });
        let Some(session) = removed else { return Ok(()) };
        let ended = session.update(cx, |s, _| s.shutdown().map_err(|err| end_failed(s, &err)));
        Attention::changed(cx);
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::{ShellSpec, WatchRule, WatchState, create_request, protocol};

    #[test]
    fn a_layout_without_session_ids_still_restores() {
        let old = serde_json::json!({ "session": 3, "title": "tunnel", "program": null, "args": [],
                                      "cwd": "/w", "watch": ["Password:"] });
        let spec = ShellSpec::from_layout(&old);
        assert_eq!(spec.title.as_ref(), "tunnel");
        assert_eq!(spec.watch, [WatchRule::new("Password:")]);
        assert_eq!(spec.profile, None);
        assert_eq!(spec.session_id.get_version_num(), 4);
        // A profile this Scryne cannot read is dropped, not fatal.
        let odd =
            serde_json::json!({ "session_id": "not a uuid", "profile": { "name": "x", "profile": { "nope": 1 } } });
        let spec = ShellSpec::from_layout(&odd);
        assert_eq!(spec.profile, None);
        assert_eq!(spec.session_id.get_version_num(), 4);
    }

    #[test]
    fn the_live_directory_is_saved_and_restored_and_used_while_it_exists() {
        let dir = std::env::temp_dir().join(format!("scryne-live-cwd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut spec = ShellSpec { cwd: Some("/start".into()), ..Default::default() };
        assert_eq!(spec.current_dir(), Some("/start".into()), "no live directory yet");
        spec.live_cwd = Some(dir.clone());
        assert_eq!(spec.current_dir(), Some(dir.clone()));
        assert_eq!(spec.placeholder("cwd"), Some(dir.display().to_string()));
        let saved = ShellSpec::from_layout(&spec.to_layout());
        assert_eq!((saved.cwd.clone(), saved.live_cwd.clone()), (Some("/start".into()), Some(dir.clone())));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(spec.current_dir(), Some("/start".into()), "a live directory that is gone falls back to the start");
        // A layout from before live directories has none.
        assert_eq!(ShellSpec::from_layout(&serde_json::json!({ "cwd": "/w" })).live_cwd, None);
    }

    #[test]
    fn a_layout_from_before_watch_rules_keeps_its_patterns() {
        let old = serde_json::json!({ "watch": ["Password:", { "pattern": "ok", "state": "needs-auth", "until": "^done" }, 7] });
        let spec = ShellSpec::from_layout(&old);
        assert_eq!(spec.watch.len(), 2, "a rule that is neither is dropped");
        assert_eq!(spec.watch[0], WatchRule::new("Password:"));
        assert_eq!(spec.watch[1].until.as_deref(), Some("^done"));
        assert_eq!(ShellSpec::from_layout(&spec.to_layout()).watch, spec.watch);
    }

    #[test]
    fn a_session_starts_as_an_agent_only_from_an_agent_profile_that_runs() {
        use super::{SessionProfile, status_setup};
        use crate::config::Profile;
        let with = |profile: Profile, was_agent: Option<bool>, command: Option<&str>| ShellSpec {
            profile: Some(SessionProfile { name: "p".into(), profile }),
            was_agent,
            command: command.map(str::to_string),
            ..Default::default()
        };
        let agent = Profile { agent: true, monitor: true, command: Some("agent".into()), ..Default::default() };
        let setup = status_setup(&with(agent.clone(), None, Some("agent")));
        assert!(setup.agent && setup.command && setup.monitor);
        assert!(
            !status_setup(&with(agent.clone(), Some(false), None)).agent,
            "a banner or plain shell after a relaunch"
        );
        let resumed = status_setup(&with(agent, Some(true), Some("agent --resume")));
        assert!(resumed.agent && resumed.command);
        assert!(!status_setup(&with(Profile::default(), None, None)).agent);
        assert!(!status_setup(&ShellSpec::default()).agent);
    }

    #[test]
    fn a_session_is_created_as_its_spec_says() {
        let spec = ShellSpec {
            program: Some("/bin/bash".into()),
            args: vec!["--norc".into()],
            cwd: Some("/".into()),
            env: vec![("SCRYNE_SESSION_ID".into(), "spoofed".into()), ("A".into(), "1".into())],
            watch: vec![WatchRule { pattern: "Password:".into(), state: Some(WatchState::NeedsAuth), until: None }],
            title: "build".into(),
            ..Default::default()
        };
        let create = create_request(&spec, protocol::Size { cols: 80, rows: 24 });
        assert_eq!(create.session_id, spec.session_id);
        assert_eq!(create.argv, ["/bin/bash", "--norc"]);
        assert_eq!(create.cwd.as_deref(), Some("/"));
        assert_eq!(create.env.get("A").map(String::as_str), Some("1"));
        let id = spec.session_id.to_string();
        assert_eq!(create.env.get("SCRYNE_SESSION_ID"), Some(&id), "the session's identity wins");
        assert_eq!(create.watch[0].state, Some(protocol::WatchState::NeedsAuth));
        assert_eq!(create.meta.get("label").and_then(|label| label.as_str()), Some("build"));
        assert_eq!(create.meta.get("title").and_then(|title| title.as_str()), Some("build"));
    }

    #[test]
    fn the_login_shell_starts_as_a_login_shell() {
        let create = create_request(&ShellSpec::default(), protocol::Size { cols: 80, rows: 24 });
        assert_eq!(create.argv.len(), if crate::platform::LOGIN_FLAG { 2 } else { 1 });
        assert_eq!(create.argv[0], crate::platform::login_shell());
    }
}
