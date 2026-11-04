//! Terminal sessions: a PTY plus an alacritty_terminal `Term`, owned by [`Sessions`].
//!
//! A session lives as long as the app (or until [`Sessions::close`]), never as
//! long as a panel. The PTY reader thread (alacritty's `EventLoop`) parses
//! output into the shared `Term`; events cross to the GPUI side through a
//! channel and a foreground task coalesces redraw wakeups, so an output flood
//! costs at most one `cx.notify()` per few milliseconds whether or not any
//! panel is showing the session. Bells and watch-pattern matches are
//! coalesced the same way (at most one of each queued), so a flood of BEL
//! bytes or matching lines cannot grow the queue; exits are never dropped.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{self, Read},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use alacritty_terminal::{
    event::{Event as TermEvent, EventListener, OnResize, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point},
    sync::FairMutex,
    term::{Config, Term, TermMode},
    tty::{self, EventedPty, EventedReadWrite},
    vte::ansi::Rgb,
};
use gpui_kit::component::{ActiveTheme as _, Theme};
use gpui_kit::*;
use uuid::Uuid;

use super::{
    identity,
    launch::{self, SessionProfile},
    restore,
};
use crate::attention::{Attention, AttentionKind};
use crate::platform::{self, child_pid, login_shell};
use crate::panels::terminal::TerminalPalette;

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
    /// Extra environment variables. The session's own (see
    /// [`launch::session_env`]) are set after these and win.
    pub env: Vec<(String, String)>,
    /// Regex patterns matched against output lines; a match raises
    /// `AttentionKind::NeedsInput` for this session. Lines are tested when
    /// complete and, for prompts that end without a newline, whenever output
    /// pauses (see `LineWatcher`).
    pub watch: Vec<String>,
    /// The profile the session started from, if any.
    pub profile: Option<SessionProfile>,
    /// The agent's conversation id, made at launch when the profile's
    /// `command` uses `{agent_session}`.
    pub agent_session: Option<String>,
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
            env: Vec::new(),
            watch: Vec::new(),
            profile: None,
            agent_session: None,
            command: None,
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

    /// What the layout keeps of this spec, as a terminal panel's saved state.
    pub fn to_layout(&self) -> serde_json::Value {
        serde_json::json!({
            "session_id": self.session_id,
            "title": self.title,
            "icon": self.icon,
            "program": self.program,
            "args": self.args,
            "cwd": self.cwd,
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
            watch: field(info, "watch").unwrap_or_default(),
            profile: field(info, "profile"),
            agent_session: field(info, "agent_session"),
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

/// The concrete `Term` a session drives. Exposed so the panel's element can
/// lock and render it.
pub type SessionTerm = Term<Listener>;

/// How the process ended, once it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExitInfo {
    /// Exit code, or `None` when killed by a signal or unknown.
    pub code: Option<i32>,
}

pub struct TerminalSession {
    pub id: u64,
    pub spec: ShellSpec,
    term: Arc<FairMutex<SessionTerm>>,
    pty_tx: EventLoopSender,
    pid: Option<u32>,
    /// Title set by the program (OSC 0/2), if any.
    osc_title: Option<SharedString>,
    repo: Option<String>,
    /// "agent not running", shown until used or typed over (spec R5).
    banner: Option<restore::Banner>,
    exit: Option<ExitInfo>,
    size: WindowSize,
    /// Colors answered to OSC 4/10/11 queries: from the theme at spawn and
    /// on theme changes, then from whoever renders.
    palette: Option<Arc<[Rgb; 269]>>,
    shut_down: bool,
    /// State shared with the PTY thread (coalescing flags, typed input).
    shared: Arc<Shared>,
    _events: Task<()>,
    /// Types the profile's command once the shell is ready.
    _typing: Option<Task<()>>,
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
        identity::label(&self.spec, self.osc_title.as_deref())
    }

    /// The repository the session started in, which tells apart sessions
    /// with the same label.
    pub fn repo(&self) -> Option<&str> {
        self.repo.as_deref()
    }

    /// Name the session; an empty name brings back the automatic label.
    /// The registry is notified too, so workspaces save the layout.
    pub fn rename(&mut self, name: &str, cx: &mut Context<Self>) {
        self.spec.title = name.trim().to_string().into();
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

    /// Send bytes to the PTY as if typed. The watch-pattern scanner treats
    /// the current output line as the person's own (echo) from here on.
    pub fn write(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.shared.typed.fetch_add(1, Ordering::AcqRel);
        self.reply(bytes);
    }

    /// Send bytes the terminal itself answers with (color and size reports).
    fn reply(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let _ = self.pty_tx.send(Msg::Input(bytes.to_vec().into()));
    }

    /// Paste text (bracketed when the application enabled bracketed paste).
    pub fn paste(&self, text: &str) {
        let bracketed = self.mode().contains(TermMode::BRACKETED_PASTE);
        // Terminals send line breaks as CR, like the Enter key.
        let body = text.replace("\r\n", "\r").replace('\n', "\r");
        if bracketed {
            // Strip a nested end marker so pasted text cannot end the paste early.
            let body = body.replace("\x1b[201~", "");
            self.write(format!("\x1b[200~{body}\x1b[201~").as_bytes());
        } else {
            self.write(body.as_bytes());
        }
    }

    /// Visible screen plus scrollback as plain text, for tests and the trial.
    pub fn text_snapshot(&self) -> String {
        let term = self.term.lock();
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
        let term = self.term.lock();
        let grid = term.grid();
        let start = Point::new(Line(0), Column(0));
        let end = Point::new(grid.bottommost_line(), grid.last_column());
        term.bounds_to_string(start, end).trim_end_matches(['\n', ' ']).to_string()
    }

    /// Resize the grid and the PTY. Ignores degenerate sizes (hidden or
    /// collapsing panels) and unchanged grids, so layout churn never makes the
    /// shell redraw. Returns whether a resize happened.
    pub fn resize(&mut self, cols: u16, rows: u16, cell_w: u16, cell_h: u16) -> bool {
        if cols < MIN_COLS || rows < MIN_ROWS {
            return false;
        }
        if self.size.num_cols == cols && self.size.num_lines == rows {
            return false;
        }
        let size = WindowSize { num_lines: rows, num_cols: cols, cell_width: cell_w, cell_height: cell_h };
        self.term.lock().resize(GridSize { cols: cols as usize, rows: rows as usize });
        let _ = self.pty_tx.send(Msg::Resize(size));
        self.size = size;
        true
    }

    /// Current grid size in cells.
    pub fn grid_size(&self) -> (u16, u16) {
        (self.size.num_cols, self.size.num_lines)
    }

    /// Terminal modes (application cursor, bracketed paste, mouse, ...).
    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    /// The shared terminal state. Hold the lock briefly: the PTY thread
    /// parses output under it.
    pub fn term(&self) -> &Arc<FairMutex<SessionTerm>> {
        &self.term
    }

    /// Scroll the viewport through scrollback.
    pub fn scroll(&self, scroll: Scroll) {
        self.term.lock().scroll_display(scroll);
    }

    /// Colors to answer OSC 4/10/11 color queries with (indexed like
    /// `alacritty_terminal::term::color::Colors`).
    pub fn set_palette(&mut self, palette: Arc<[Rgb; 269]>) {
        self.palette = Some(palette);
    }

    /// Stop the process (SIGHUP via PTY teardown). Output stays readable.
    pub fn shutdown(&mut self) {
        if !self.shut_down {
            self.shut_down = true;
            let _ = self.pty_tx.send(Msg::Shutdown);
        }
    }

    fn handle_events(&mut self, events: Vec<SessionEvent>, cx: &mut Context<Self>) {
        // Clear before reading the grid: output parsed after this point sends
        // a fresh wakeup instead of being lost. Bell and Watch likewise clear
        // their flag before acting, so a later one queues a new event.
        self.shared.wakeup.store(false, Ordering::Release);
        for event in events {
            match event {
                SessionEvent::Wakeup => {}
                SessionEvent::Bell => {
                    self.shared.bell.store(false, Ordering::Release);
                    self.raise(AttentionKind::Bell, "Bell", cx);
                }
                SessionEvent::Watch => {
                    let line = self.shared.watch.lock().unwrap_or_else(|e| e.into_inner()).take();
                    if let Some(line) = line {
                        self.raise(AttentionKind::NeedsInput, line, cx);
                    }
                }
                SessionEvent::Term(event) => self.handle_term_event(event, cx),
            }
        }
        cx.notify();
    }

    fn handle_term_event(&mut self, event: TermEvent, cx: &mut Context<Self>) {
        match event {
            TermEvent::Title(title) => self.osc_title = Some(title.into()),
            TermEvent::ResetTitle => self.osc_title = None,
            // Sent as `SessionEvent::Bell` by the listener; kept for completeness.
            TermEvent::Bell => self.raise(AttentionKind::Bell, "Bell", cx),
            TermEvent::ChildExit(status) => {
                self.exit = Some(ExitInfo { code: status.code() });
                let detail = match status.code() {
                    Some(code) => format!("Exited with status {code}"),
                    None => "Terminated by signal".to_string(),
                };
                self.raise(AttentionKind::Exited, detail, cx);
            }
            TermEvent::Exit => {
                if self.exit.is_none() {
                    self.exit = Some(ExitInfo { code: None });
                    if !self.shut_down {
                        self.raise(AttentionKind::Exited, "Exited", cx);
                    }
                }
            }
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
            // Handled on the PTY thread or irrelevant here.
            TermEvent::PtyWrite(_)
            | TermEvent::Wakeup
            | TermEvent::MouseCursorDirty
            | TermEvent::CursorBlinkingChange => {}
        }
    }

    fn raise(&self, kind: AttentionKind, detail: impl Into<SharedString>, cx: &mut Context<Self>) {
        let key = self.key();
        let detail = detail.into();
        Attention::global(cx).update(cx, |a, cx| a.raise(key, kind, detail, cx));
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn key_for(id: u64) -> SharedString {
    format!("terminal:{id}").into()
}

/// Events delivered from the PTY thread to the session's foreground task.
/// The channel is unbounded, so every event that can repeat at output speed
/// is coalesced through a flag in [`Shared`]; the rest (exit, title,
/// clipboard, reports) arrive at most once per escape sequence the program
/// sends, and `ChildExit` / `Exit` are never dropped.
enum SessionEvent {
    /// New output was parsed; redraw. Sent at most once until handled.
    Wakeup,
    /// The bell rang. Sent at most once until handled.
    Bell,
    /// A watch pattern matched; the line is in `Shared::watch`. Sent at most
    /// once until handled (a newer match replaces the stored line).
    Watch,
    Term(TermEvent),
}

/// State the PTY thread and the session's foreground task share.
#[derive(Default)]
struct Shared {
    wakeup: AtomicBool,
    bell: AtomicBool,
    /// Latest watch match not yet raised.
    watch: Mutex<Option<String>>,
    /// Bumped on every [`TerminalSession::write`]: lets the watcher tell a
    /// line the person typed on (shell echo) from program output.
    typed: AtomicU64,
    /// When the PTY last gave output, for typing a profile's command once
    /// the shell is quiet: nanoseconds after [`clock_base`], plus one, so
    /// that 0 means never. Atomic, since every read of the PTY stores it.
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

/// alacritty's event sink. Runs on the PTY thread, so it only forwards.
#[derive(Clone)]
pub struct Listener {
    tx: async_channel::Sender<SessionEvent>,
    shared: Arc<Shared>,
    /// Set right after the event loop exists, so terminal replies (cursor
    /// position, device attributes) go straight back to the PTY without a UI
    /// round trip.
    pty: Arc<OnceLock<EventLoopSender>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        match event {
            TermEvent::Wakeup => {
                if !self.shared.wakeup.swap(true, Ordering::AcqRel) {
                    let _ = self.tx.try_send(SessionEvent::Wakeup);
                }
            }
            TermEvent::Bell => {
                if !self.shared.bell.swap(true, Ordering::AcqRel) {
                    let _ = self.tx.try_send(SessionEvent::Bell);
                }
            }
            TermEvent::PtyWrite(text) => {
                if let Some(pty) = self.pty.get() {
                    let _ = pty.send(Msg::Input(text.into_bytes().into()));
                }
            }
            TermEvent::MouseCursorDirty | TermEvent::CursorBlinkingChange => {}
            other => {
                let _ = self.tx.try_send(SessionEvent::Term(other));
            }
        }
    }
}

/// Grid size handed to `Term::new` / `Term::resize`.
struct GridSize {
    cols: usize,
    rows: usize,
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

/// The PTY with a reader that also feeds the watch-pattern line scanner and
/// notes when output arrived. alacritty's `EventLoop` only exposes parsed
/// state, so scanning raw output for lines needs this tee at the reader. It
/// wraps alacritty's own reader (a `File` on unix, a ConPTY pipe on
/// Windows), so it is platform neutral.
struct WatchedPty(WatchReader);

struct WatchReader {
    pty: tty::Pty,
    watcher: Option<LineWatcher>,
    shared: Arc<Shared>,
}

impl Read for WatchReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let result = self.pty.reader().read(buf);
        if matches!(result, Ok(n) if n > 0) {
            self.shared.note_output();
        }
        if let Some(watcher) = &mut self.watcher {
            match &result {
                // The reader is non-blocking: WouldBlock (Ok(0) on macOS and
                // Windows) means the program has paused, which is when a
                // prompt without a trailing newline is waiting.
                Ok(0) => watcher.idle(),
                Ok(n) => watcher.feed(&buf[..*n]),
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => watcher.idle(),
                Err(_) => {}
            }
        }
        result
    }
}

type PtyWriter = <tty::Pty as EventedReadWrite>::Writer;

impl EventedReadWrite for WatchedPty {
    type Reader = WatchReader;
    type Writer = PtyWriter;

    unsafe fn register(
        &mut self,
        poll: &Arc<polling::Poller>,
        interest: polling::Event,
        mode: polling::PollMode,
    ) -> io::Result<()> {
        // SAFETY: forwarded unchanged; the PTY outlives its registration as in alacritty.
        unsafe { self.0.pty.register(poll, interest, mode) }
    }

    fn reregister(
        &mut self,
        poll: &Arc<polling::Poller>,
        interest: polling::Event,
        mode: polling::PollMode,
    ) -> io::Result<()> {
        self.0.pty.reregister(poll, interest, mode)
    }

    fn deregister(&mut self, poll: &Arc<polling::Poller>) -> io::Result<()> {
        self.0.pty.deregister(poll)
    }

    fn reader(&mut self) -> &mut WatchReader {
        &mut self.0
    }

    fn writer(&mut self) -> &mut PtyWriter {
        self.0.pty.writer()
    }
}

impl EventedPty for WatchedPty {
    fn next_child_event(&mut self) -> Option<tty::ChildEvent> {
        self.0.pty.next_child_event()
    }
}

impl OnResize for WatchedPty {
    fn on_resize(&mut self, size: WindowSize) {
        self.0.pty.on_resize(size)
    }
}

/// Assembles lines from raw PTY output (escape sequences dropped, `\r`
/// without `\n` treated as an overwrite) and matches watch patterns.
///
/// A line is tested when its `\n` arrives and also, while still partial,
/// whenever output pauses (the reader drained the PTY), because real prompts
/// end without a newline: `user@host's password: `, `Proceed? (y/n) `. Each
/// line raises at most once, until the next newline.
///
/// Lines the person typed on are not tested: once [`TerminalSession::write`]
/// has sent input after a line started, that line is the shell's echo of a
/// command (or the person answering a prompt that already raised), and the
/// person is evidently present. This is a heuristic: typing ahead while a
/// program is still printing also marks the line being printed as typed.
struct LineWatcher {
    patterns: regex::RegexSet,
    line: Vec<u8>,
    pending_cr: bool,
    state: EscState,
    /// `Shared::typed` when the current line started.
    typed_at_start: u64,
    /// The current line already raised.
    fired: bool,
    /// Output arrived since the partial line was last tested.
    dirty: bool,
    shared: Arc<Shared>,
    tx: async_channel::Sender<SessionEvent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EscState {
    Ground,
    Esc,
    /// ESC followed by intermediates (0x20-0x2F), as in `ESC ( B`; ends at
    /// the final byte (0x30-0x7E).
    EscIntermediate,
    Csi,
    /// OSC/DCS/APC/PM/SOS string, ended by BEL or ST.
    Str,
    StrEsc,
}

const MAX_WATCH_LINE: usize = 4096;

impl LineWatcher {
    fn new(patterns: regex::RegexSet, shared: Arc<Shared>, tx: async_channel::Sender<SessionEvent>) -> Self {
        let typed_at_start = shared.typed.load(Ordering::Acquire);
        Self {
            patterns,
            line: Vec::new(),
            pending_cr: false,
            state: EscState::Ground,
            typed_at_start,
            fired: false,
            dirty: false,
            shared,
            tx,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.state = match self.state {
                EscState::Ground => match b {
                    0x1b => EscState::Esc,
                    b'\n' => {
                        self.finish_line();
                        EscState::Ground
                    }
                    b'\r' => {
                        self.pending_cr = true;
                        EscState::Ground
                    }
                    0x08 => {
                        self.line.pop();
                        self.dirty = true;
                        EscState::Ground
                    }
                    0x00..=0x1f | 0x7f => EscState::Ground,
                    _ => {
                        if self.pending_cr {
                            self.line.clear();
                            self.pending_cr = false;
                        }
                        if self.line.len() < MAX_WATCH_LINE {
                            self.line.push(b);
                            self.dirty = true;
                        }
                        EscState::Ground
                    }
                },
                EscState::Esc => match b {
                    b'[' => EscState::Csi,
                    b']' | b'P' | b'_' | b'^' | b'X' => EscState::Str,
                    0x20..=0x2f => EscState::EscIntermediate,
                    0x1b => EscState::Esc,
                    _ => EscState::Ground,
                },
                EscState::EscIntermediate => match b {
                    0x30..=0x7e => EscState::Ground,
                    0x1b => EscState::Esc,
                    // CAN and SUB abort a sequence.
                    0x18 | 0x1a => EscState::Ground,
                    _ => EscState::EscIntermediate,
                },
                EscState::Csi => match b {
                    0x40..=0x7e => EscState::Ground,
                    0x1b => EscState::Esc,
                    _ => EscState::Csi,
                },
                EscState::Str => match b {
                    0x07 => EscState::Ground,
                    0x1b => EscState::StrEsc,
                    _ => EscState::Str,
                },
                EscState::StrEsc => EscState::Ground,
            };
        }
    }

    /// Output paused: test the partial line (a prompt waiting for input).
    fn idle(&mut self) {
        if std::mem::take(&mut self.dirty) && !self.pending_cr {
            self.test_line();
        }
    }

    fn finish_line(&mut self) {
        self.test_line();
        self.pending_cr = false;
        self.line.clear();
        self.fired = false;
        self.dirty = false;
        self.typed_at_start = self.shared.typed.load(Ordering::Acquire);
    }

    fn test_line(&mut self) {
        if self.fired || self.line.is_empty() || self.shared.typed.load(Ordering::Acquire) != self.typed_at_start {
            return;
        }
        let text = String::from_utf8_lossy(&self.line);
        if self.patterns.is_match(&text) {
            self.fired = true;
            let text = text.trim().to_string();
            let mut slot = self.shared.watch.lock().unwrap_or_else(|e| e.into_inner());
            if slot.replace(text).is_none() {
                let _ = self.tx.try_send(SessionEvent::Watch);
            }
        }
    }
}

#[derive(Default)]
pub struct Sessions {
    next_id: u64,
    sessions: BTreeMap<u64, Entity<TerminalSession>>,
    /// The last value [`Self::next_focus`] gave out.
    focus_count: u64,
    /// The sessions of the layout being restored that resume with a
    /// `resume_latest` command (see [`restore::latest_sessions`]).
    latest: HashSet<Uuid>,
}

struct GlobalSessions(Entity<Sessions>);
impl Global for GlobalSessions {}

pub fn init(cx: &mut App) {
    let sessions = cx.new(|_| Sessions::default());
    cx.set_global(GlobalSessions(sessions));
}

impl Sessions {
    pub fn global(cx: &App) -> Entity<Sessions> {
        cx.global::<GlobalSessions>().0.clone()
    }

    /// Start a session and register it. The session outlives any panel.
    pub fn spawn(spec: ShellSpec, cx: &mut App) -> anyhow::Result<Entity<TerminalSession>> {
        let sessions = Self::global(cx);
        let id = sessions.update(cx, |s, _| {
            s.next_id += 1;
            s.next_id
        });
        Self::spawn_with_id(id, spec, cx)
    }

    fn spawn_with_id(id: u64, spec: ShellSpec, cx: &mut App) -> anyhow::Result<Entity<TerminalSession>> {
        let patterns = regex::RegexSet::new(&spec.watch)?;
        let (tx, rx) = async_channel::unbounded();
        let shared = Arc::new(Shared::default());
        let pty_slot = Arc::new(OnceLock::new());
        let listener = Listener { tx: tx.clone(), shared: shared.clone(), pty: pty_slot.clone() };

        // Placeholder size until the first layout; the element resizes on paint.
        let size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 };
        let config = Config { scrolling_history: 10_000, ..Config::default() };
        let term = Term::new(config, &GridSize { cols: 80, rows: 24 }, listener.clone());
        let term = Arc::new(FairMutex::new(term));

        let program = spec.resolved_program();
        let login = spec.program.is_none() && spec.args.is_empty() && platform::LOGIN_FLAG;
        let args = if login { vec!["-l".to_string()] } else { spec.args.clone() };
        let mut env: HashMap<String, String> = HashMap::new();
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        // The session's identity comes last, so that `spec.env` cannot change it.
        for (k, v) in spec.env.iter().cloned().chain(launch::session_env(&spec)) {
            env.insert(k, v);
        }
        let options = platform::pty_options(tty::Shell::new(program, args), spec.cwd.clone(), env);
        let launched = Instant::now();
        let pty = tty::new(&options, size, id)?;
        let pid = child_pid(&pty);
        let watcher = (!patterns.is_empty()).then(|| LineWatcher::new(patterns, shared.clone(), tx.clone()));
        let pty = WatchedPty(WatchReader { pty, watcher, shared: shared.clone() });
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let pty_tx = event_loop.channel();
        let _ = pty_slot.set(pty_tx.clone());
        // Detached: the thread ends on Shutdown or child exit and drops the PTY.
        let _ = event_loop.spawn();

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
            let typing = spec.command.clone().map(|line| {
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
            TerminalSession {
                id,
                repo: spec.cwd.as_deref().and_then(identity::repo_name),
                spec,
                term,
                pty_tx,
                pid,
                osc_title: None,
                banner: None,
                exit: None,
                size,
                palette: initial_palette,
                shut_down: false,
                shared,
                _events: events,
                _typing: typing,
                _theme: theme,
            }
        });
        Self::global(cx).update(cx, |s, cx| {
            s.sessions.insert(id, session.clone());
            cx.notify();
        });
        Ok(session)
    }

    /// Start a session under a specific id (restoring a layout whose session
    /// is gone). Fails if the id is taken.
    pub fn spawn_as(id: u64, spec: ShellSpec, cx: &mut App) -> anyhow::Result<Entity<TerminalSession>> {
        let sessions = Self::global(cx);
        if sessions.read(cx).sessions.contains_key(&id) {
            anyhow::bail!("terminal session {id} already exists");
        }
        sessions.update(cx, |s, _| s.next_id = s.next_id.max(id));
        Self::spawn_with_id(id, spec, cx)
    }

    /// Note a saved layout about to be restored: which of its sessions are
    /// the latest per cwd and profile (`cwd` maps a saved directory to the
    /// one it restores in), and focus counts to continue from.
    pub fn note_layout(&mut self, layout: &serde_json::Value, cwd: impl Fn(&str) -> String) {
        self.latest = restore::latest_sessions(layout, cwd);
        let mut max = 0;
        restore::for_each_spec(layout, |info| max = max.max(info.get("last_focused").and_then(|v| v.as_u64()).unwrap_or(0)));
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
        self.sessions.get(&id).cloned()
    }

    pub fn all(&self) -> Vec<Entity<TerminalSession>> {
        self.sessions.values().cloned().collect()
    }

    /// Stop a session's process and forget it. Panels still holding the
    /// entity keep showing its final output.
    pub fn close(id: u64, cx: &mut App) {
        let removed = Self::global(cx).update(cx, |s, cx| {
            cx.notify();
            s.sessions.remove(&id)
        });
        if let Some(session) = removed {
            session.update(cx, |s, _| s.shutdown());
            let key = key_for(id);
            Attention::global(cx).update(cx, |a, cx| a.clear(&key, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::Ordering};

    use super::{LineWatcher, SessionEvent, Shared, ShellSpec};

    struct Probe {
        watcher: LineWatcher,
        shared: Arc<Shared>,
        rx: async_channel::Receiver<SessionEvent>,
    }

    impl Probe {
        fn new(patterns: &[&str]) -> Self {
            let shared = Arc::new(Shared::default());
            let (tx, rx) = async_channel::unbounded();
            let watcher = LineWatcher::new(regex::RegexSet::new(patterns).unwrap(), shared.clone(), tx);
            Self { watcher, shared, rx }
        }

        /// Matches raised so far (draining the coalesced slot like the UI does).
        fn take(&self) -> Vec<String> {
            let mut out = Vec::new();
            while let Ok(event) = self.rx.try_recv() {
                assert!(matches!(event, SessionEvent::Watch));
                out.extend(self.shared.watch.lock().unwrap().take());
            }
            out
        }

        fn typed(&self) {
            self.shared.typed.fetch_add(1, Ordering::AcqRel);
        }
    }

    #[test]
    fn complete_lines_match() {
        let mut p = Probe::new(&["NEEDS_INPUT"]);
        p.watcher.feed(b"hello\r\nagent NEEDS_INPUT now\r\nbye\n");
        assert_eq!(p.take(), vec!["agent NEEDS_INPUT now"]);
    }

    #[test]
    fn partial_prompt_matches_when_output_pauses_once_per_line() {
        let mut p = Probe::new(&["[Pp]assword:"]);
        p.watcher.feed(b"user@host's pass");
        p.watcher.idle();
        assert!(p.take().is_empty());
        p.watcher.feed(b"word: ");
        p.watcher.idle();
        assert_eq!(p.take(), vec!["user@host's password:"]);
        // Further pauses and the eventual newline do not raise it again.
        p.watcher.idle();
        p.watcher.feed(b"\x1b[0m");
        p.watcher.idle();
        p.watcher.feed(b"\r\n");
        assert!(p.take().is_empty());
        // The next line can raise again.
        p.watcher.feed(b"Password: ");
        p.watcher.idle();
        assert_eq!(p.take(), vec!["Password:"]);
    }

    #[test]
    fn typed_lines_are_not_tested() {
        let mut p = Probe::new(&["[Pp]assword:"]);
        // Prompt, then the person types a command containing the pattern.
        p.watcher.feed(b"$ ");
        p.watcher.idle();
        p.typed();
        p.watcher.feed(b"echo Password:");
        p.watcher.idle();
        p.watcher.feed(b"\r\n");
        assert!(p.take().is_empty(), "the shell's echo does not raise");
        // Program output on the next line does.
        p.watcher.feed(b"Password:\r\n");
        assert_eq!(p.take(), vec!["Password:"]);
    }

    #[test]
    fn floods_coalesce_into_one_event() {
        let mut p = Probe::new(&["NEEDS_INPUT"]);
        for i in 0..10_000 {
            p.watcher.feed(format!("NEEDS_INPUT {i}\n").as_bytes());
        }
        assert_eq!(p.rx.len(), 1, "one queued event however many matches");
        assert_eq!(p.take(), vec!["NEEDS_INPUT 9999"], "the latest match wins");
    }

    #[test]
    fn escape_intermediates_are_skipped() {
        let mut p = Probe::new(&["^ready$"]);
        // `tput sgr0` emits ESC ( B; a charset designation must not leave a `B`.
        p.watcher.feed(b"\x1b(Bready\x1b(B\x1b[m\n");
        assert_eq!(p.take(), vec!["ready"]);
        p.watcher.feed(b"\x1b)0\x1b#8ready\x1b%G\n");
        assert_eq!(p.take(), vec!["ready"]);
    }

    #[test]
    fn carriage_return_overwrites() {
        let mut p = Probe::new(&["^done$"]);
        p.watcher.feed(b"50%\r");
        p.watcher.idle();
        p.watcher.feed(b"done\n");
        assert_eq!(p.take(), vec!["done"]);
    }

    #[test]
    fn a_layout_without_session_ids_still_restores() {
        let old = serde_json::json!({ "session": 3, "title": "tunnel", "program": null, "args": [],
                                      "cwd": "/w", "watch": ["Password:"] });
        let spec = ShellSpec::from_layout(&old);
        assert_eq!(spec.title.as_ref(), "tunnel");
        assert_eq!(spec.watch, ["Password:"]);
        assert_eq!(spec.profile, None);
        assert_eq!(spec.session_id.get_version_num(), 4);
        // A profile this Scryne cannot read is dropped, not fatal.
        let odd = serde_json::json!({ "session_id": "not a uuid", "profile": { "name": "x", "profile": { "nope": 1 } } });
        let spec = ShellSpec::from_layout(&odd);
        assert_eq!(spec.profile, None);
        assert_eq!(spec.session_id.get_version_num(), 4);
    }
}
