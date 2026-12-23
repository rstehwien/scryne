//! One session's task: it reads the PTY into the emulator, publishes
//! `screen-v1` updates to ready attachments, admits input under the
//! control lease, and keeps the final screen after exit.

use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind as IoKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use alacritty_terminal::event::{Event, WindowSize};
use alacritty_terminal::term::TermMode;
use scryne_protocol::methods::{
    AttachMode, AttachResume, Attachment, Release, Resize, ScrollbackParams, ScrollbackRows, SizeResult, TakeControl,
    TerminalReady,
};
use scryne_protocol::rows::AttentionValue;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::screen::{Change, Update, encode_record};
use scryne_protocol::types::{
    Control, Digest, Direction, Exit, Id, Revision, Row, Size, StreamDescriptor, StreamKind, Time, U64,
};
use scryne_status::osc;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::{Handle, evicted};
use crate::attention::{Action, Attention};
use crate::files::Files;
use crate::memory::{Charge, Kind};
use crate::platform::{Ender, ExitStatus, Spawned, Terminal};
use crate::server::streams::{Overflow, Streams};
use crate::server::{Command, Shared, new_id};
use crate::state::{Outlet, event};
use crate::term::{self, Emulator};

pub type Reply<T> = oneshot::Sender<Result<T, RpcError>>;

/// The control lease's length.
pub const LEASE: Duration = Duration::from_secs(5);
/// How long after the process exits its remaining output may arrive.
const DRAIN: Duration = Duration::from_secs(1);
/// A command is typed after this much quiet following the first output.
const QUIET: Duration = Duration::from_secs(1);
/// A command is typed at the latest this long after launch.
const TYPE_BY: Duration = Duration::from_secs(5);

/// What a terminal offers beyond its cells.
pub const FEATURES: &[&str] = &[
    "cells",
    "scrollback",
    "alternate-screen",
    "cursor",
    "palette",
    "title",
    "links",
    "input-modes",
    "color-queries",
    "focus-events",
];

/// A connection, as a session sends to it.
#[derive(Clone)]
pub struct Conn {
    pub id: Id,
    pub commands: mpsc::UnboundedSender<Command>,
    pub outlet: Outlet,
    pub streams: Arc<Mutex<Streams>>,
    /// Notified when queued stream bytes went out, credit arrived, or
    /// streams closed: producers waiting for room look again.
    pub drained: Arc<tokio::sync::Notify>,
}

impl Conn {
    fn event(&self, method: &str, params: &Value) {
        self.outlet.force(event(method, params));
    }

    fn wake(&self) {
        let _ = self.commands.send(Command::Wake);
    }
}

pub enum Msg {
    Attach {
        conn: Conn,
        resume: Option<AttachResume>,
        credit: u64,
        reply: Reply<Attachment>,
    },
    Ready {
        connection: Id,
        params: TerminalReady,
        reply: Reply<()>,
    },
    Scrollback {
        connection: Id,
        params: ScrollbackParams,
        reply: Reply<ScrollbackRows>,
    },
    Detach {
        connection: Id,
        attachment: Id,
        reply: Reply<bool>,
    },
    TakeControl {
        connection: Id,
        params: TakeControl,
        reply: Reply<Control>,
    },
    Resize {
        connection: Id,
        params: Resize,
        reply: Reply<SizeResult>,
    },
    Release {
        connection: Id,
        params: Release,
        reply: Reply<Control>,
    },
    Input {
        connection: Id,
        attachment: Id,
        stream: u32,
        offset: u64,
        bytes: Vec<u8>,
    },
    /// A connection dropped an attachment's bytes: it needs a new checkpoint.
    Slow {
        attachment: Id,
        reason: &'static str,
    },
    Clear {
        reply: Reply<()>,
    },
    End {
        force: bool,
        reply: Reply<()>,
    },
    Disconnect(Id),
    /// An attachment's focus report.
    Focus {
        connection: Id,
        attachment: Id,
        focused: bool,
        reply: Reply<()>,
    },
    /// A client's attention action at the revision it observed.
    Attention {
        action: Action,
        expected: Revision,
        reply: Reply<Row>,
    },
    /// `session.report`.
    Report {
        report: osc::Report,
        reply: Reply<Row>,
    },
    Exited(ExitStatus),
    Written(Written),
    /// The final screen was evicted.
    Evicted,
    /// The daemon is stopping: end the process now.
    Shutdown,
}

/// A frame the writer thread finished.
pub struct Written {
    attachment: Id,
    connection: Id,
    stream: u32,
    offset: u64,
    length: usize,
    accepted: usize,
}

struct Job {
    bytes: Vec<u8>,
    /// Input frames report what was written; query replies do not.
    report: Option<(Id, Id, u32, u64)>,
}

struct Record {
    sequence: u64,
    bytes: Arc<Vec<u8>>,
    at: Instant,
}

struct Attached {
    conn: Conn,
    checkpoint_id: Id,
    sequence: u64,
    checkpoint: Option<u32>,
    output: u32,
    ready: bool,
    /// Input bytes written or refused: credit returns from here.
    consumed: u64,
}

struct Lease {
    generation: u64,
    holder: Option<Id>,
    until: Instant,
}

impl Lease {
    /// Applies expiry first, as every check must.
    fn expire(&mut self, now: Instant) -> bool {
        if self.holder.is_some() && now >= self.until {
            self.holder = None;
            self.generation += 1;
            return true;
        }
        false
    }

    fn control(&self, now: Instant) -> Control {
        let remaining = self.holder.as_ref().map_or(0, |_| self.until.saturating_duration_since(now).as_millis());
        Control {
            generation: U64(self.generation),
            holder: self.holder.clone(),
            lease_remaining_ms: u32::try_from(remaining).unwrap_or(u32::MAX),
        }
    }
}

struct Typing {
    command: String,
    started: Instant,
    last_output: Option<Instant>,
}

impl Typing {
    fn due(&self) -> Instant {
        let latest = self.started + TYPE_BY;
        self.last_output.map_or(latest, |last| (last + QUIET).min(latest))
    }
}

/// A live session's terminal state in daemon memory: its screen and the
/// history rows granted so far. History grows only as far as the grant,
/// which grows only as daemon memory admits it; past it, the oldest
/// history goes as new lines scroll in.
pub struct State {
    charge: Charge,
    /// History rows charged, and the emulator's cap.
    granted: usize,
    /// History rows `terminalStateBytes` and `terminalScrollbackRows` allow.
    max: usize,
    cols: usize,
}

impl State {
    /// The screen of `size`, charged to daemon memory as new work.
    pub fn admit(shared: &Shared, limits: &scryne_protocol::Limits, size: term::Size) -> Result<Self, RpcError> {
        let max = history(limits, size).ok_or_else(|| state_limit(limits))?;
        let charge = shared.memory.admit(u64_of(screen_bytes(size)))?;
        Ok(Self { charge, granted: 0, max, cols: size.cols.max(1) })
    }

    fn row(&self) -> usize {
        self.cols * term::CELL_BYTES
    }

    /// Grows the grant before `bytes` are parsed, by the lines they can
    /// scroll in as text: line feeds and wrapped rows.
    fn grow(&mut self, emulator: &mut Emulator, bytes: &[u8]) {
        if self.granted >= self.max {
            return;
        }
        let feeds = bytes.split(|&b| b == b'\n').count() - 1;
        let lines = feeds + bytes.len() / self.cols + 1;
        let want = (emulator.history_rows() + lines).min(self.max);
        if want <= self.granted {
            return;
        }
        let row = self.row();
        let added = self.charge.grow_up_to(u64_of((want - self.granted) * row), Kind::Admit);
        let rows = usize::try_from(added).expect("a grant fits usize") / row;
        self.charge.shrink(added - u64_of(rows * row));
        if rows > 0 {
            self.granted += rows;
            emulator.set_history_cap(self.granted);
        }
    }

    /// The charge for a new size, keeping as much of the grant as fits;
    /// the history rows kept, or a refusal when the screen alone does not.
    fn resize(&mut self, limits: &scryne_protocol::Limits, size: term::Size) -> Result<(usize, usize), RpcError> {
        let max = history(limits, size).ok_or_else(|| state_limit(limits))?;
        let screen = u64_of(screen_bytes(size));
        let row = u64_of(size.cols.max(1) * term::CELL_BYTES);
        let mut keep = u64_of(self.granted.min(max));
        if !self.charge.resize(screen + keep * row, Kind::Admit) {
            // Shrinking to the bare screen first frees what this session held.
            if !self.charge.resize(screen, Kind::Admit) {
                return Err(self.charge.refusal());
            }
            keep = self.charge.grow_up_to(keep * row, Kind::Admit) / row;
            self.charge.resize(screen + keep * row, Kind::Admit);
        }
        let keep = usize::try_from(keep).expect("history rows fit usize");
        (self.granted, self.max, self.cols) = (keep, max, size.cols.max(1));
        Ok((max, keep))
    }

    /// History was cleared: the grant goes back to what is kept.
    fn cleared(&mut self, emulator: &mut Emulator) {
        let row = self.row();
        let kept = emulator.history_rows().min(self.granted);
        self.charge.shrink(u64_of((self.granted - kept) * row));
        self.granted = kept;
        emulator.set_history_cap(kept);
    }
}

/// The memory a screen of `size` takes: both screens and the one screen of
/// slack the model trims back, as [`term::history_for`] counts it.
fn screen_bytes(size: term::Size) -> usize {
    (2 * size.rows + 1) * size.cols.max(1) * term::CELL_BYTES
}

struct Live {
    emulator: Emulator,
    state: State,
    writer: std::sync::mpsc::Sender<Job>,
    terminal: Box<dyn Terminal>,
    ender: Arc<dyn Ender>,
    typing: Option<Typing>,
    exit: Option<(ExitStatus, Instant)>,
    eof: bool,
    ended_by_request: bool,
}

pub struct Session {
    id: Id,
    shared: Weak<Shared>,
    limits: scryne_protocol::Limits,
    incarnation: Id,
    handle: Handle,
    live: Option<Live>,
    /// Whether an exited session's final screen is retained on disk.
    kept: bool,
    sequence: u64,
    history: VecDeque<Record>,
    history_bytes: usize,
    /// The delta ring's bytes, charged to daemon memory.
    ring: Charge,
    /// Checkpoints issued, for resume.
    issued: VecDeque<Id>,
    attachments: HashMap<Id, Attached>,
    lease: Lease,
    size: term::Size,
    pixels: Option<(u32, u32)>,
    ending: Vec<Reply<()>>,
    /// The status model; none for a session the last daemon ran.
    attention: Option<Attention>,
    /// The last attention value published.
    published: Option<AttentionValue>,
    exit: Option<Exit>,
    /// The directory the program last reported, so a repeated report does
    /// not resolve it again.
    reported_cwd: Option<PathBuf>,
}

/// The model's clock: the runtime's, so that paused test time holds.
fn model_now() -> std::time::Instant {
    Instant::now().into_std()
}

fn usize_of(count: u32) -> usize {
    usize::try_from(count).expect("a u32 fits usize")
}

fn u64_of(n: usize) -> u64 {
    u64::try_from(n).expect("usize fits u64")
}

fn invalid_state(message: &str) -> RpcError {
    RpcError::app(ErrorKind::InvalidState, message)
}

fn no_attachment() -> RpcError {
    RpcError::app(ErrorKind::NotFound, "No such attachment on this connection")
}

fn conflict(control: &Control) -> RpcError {
    RpcError::app(ErrorKind::Conflict, "Control changed").with_details(json!({"control": control}))
}

/// What a new session's attention starts from: its model, and the row
/// value its creation published.
pub struct Watched {
    pub attention: Attention,
    pub published: AttentionValue,
}

/// Starts a live session's task and threads.
pub fn start(
    shared: &Arc<Shared>,
    id: &Id,
    spawned: Spawned,
    size: term::Size,
    command: Option<String>,
    watched: Watched,
    state: State,
) -> Handle {
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = Handle(tx.clone());
    let Spawned { mut reader, mut writer, terminal, mut process, ender } = spawned;
    let (output, output_rx) = mpsc::channel::<Vec<u8>>(4);
    std::thread::spawn(move || {
        let mut buffer = vec![0; 65_536];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if output.blocking_send(buffer[..n].to_vec()).is_err() {
                        break;
                    }
                }
                Err(error) if error.kind() == IoKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
    let exited = tx.clone();
    std::thread::spawn(move || {
        let status = process.wait().unwrap_or_default();
        let _ = exited.send(Msg::Exited(status));
    });
    let (jobs, jobs_rx) = std::sync::mpsc::channel::<Job>();
    let written = tx;
    std::thread::spawn(move || {
        while let Ok(job) = jobs_rx.recv() {
            let done = write_once(&mut *writer, &job.bytes);
            if let Some((attachment, connection, stream, offset)) = job.report {
                let report =
                    Written { attachment, connection, stream, offset, length: job.bytes.len(), accepted: done };
                let _ = written.send(Msg::Written(report));
            } else if done < job.bytes.len() {
                // A query reply or typed command that did not fit is
                // finished the ordinary way.
                let _ = writer.write_all(&job.bytes[done..]);
            }
        }
    });
    let typing = command.map(|command| Typing { command, started: Instant::now(), last_output: None });
    let mut emulator = Emulator::with_history(size, state.max);
    emulator.set_history_cap(state.granted);
    let live = Live {
        emulator,
        state,
        writer: jobs,
        terminal,
        ender,
        typing,
        exit: None,
        eof: false,
        ended_by_request: false,
    };
    let mut session = Session::new(shared, id, handle.clone(), Some(live), false, size);
    session.attention = Some(watched.attention);
    session.published = Some(watched.published);
    tokio::spawn(session.run(rx, Some(output_rx)));
    handle
}

/// Starts the task of an exited session whose final screen is retained on
/// disk.
pub fn retained(shared: &Arc<Shared>, id: &Id, size: term::Size) -> Handle {
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = Handle(tx);
    let session = Session::new(shared, id, handle.clone(), None, true, size);
    tokio::spawn(session.run(rx, None));
    handle
}

/// One write call, retried only when interrupted; the count may be short.
fn write_once(writer: &mut dyn Write, bytes: &[u8]) -> usize {
    loop {
        match writer.write(bytes) {
            Ok(n) => return n,
            Err(error) if error.kind() == IoKind::Interrupted => {}
            Err(_) => return 0,
        }
    }
}

async fn next_output(output: &mut Option<mpsc::Receiver<Vec<u8>>>) -> Option<Vec<u8>> {
    match output {
        Some(receiver) => receiver.recv().await,
        None => std::future::pending().await,
    }
}

async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

impl Session {
    fn new(shared: &Arc<Shared>, id: &Id, handle: Handle, live: Option<Live>, kept: bool, size: term::Size) -> Self {
        Self {
            id: id.clone(),
            shared: Arc::downgrade(shared),
            limits: shared.limits.clone(),
            incarnation: shared.incarnation.clone(),
            handle,
            live,
            kept,
            sequence: 0,
            history: VecDeque::new(),
            history_bytes: 0,
            ring: shared.memory.empty(),
            issued: VecDeque::new(),
            attachments: HashMap::new(),
            lease: Lease { generation: 0, holder: None, until: Instant::now() },
            size,
            pixels: None,
            ending: Vec::new(),
            attention: None,
            published: None,
            exit: None,
            reported_cwd: None,
        }
    }

    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Msg>, mut output: Option<mpsc::Receiver<Vec<u8>>>) {
        while self.live.is_some() || self.kept {
            let deadline = self.deadline();
            tokio::select! {
                msg = rx.recv() => {
                    let Some(msg) = msg else { break };
                    if !self.message(msg) {
                        break;
                    }
                }
                bytes = next_output(&mut output) => {
                    if let Some(bytes) = bytes {
                        self.output(&bytes);
                        // The PTY has nothing more for now: a prompt is waiting.
                        if output.as_ref().is_some_and(mpsc::Receiver::is_empty)
                            && let Some(attention) = &mut self.attention
                        {
                            attention.idle(model_now());
                        }
                        self.publish_attention();
                    } else {
                        output = None;
                        self.eof();
                    }
                }
                () = until(deadline) => self.timers(),
            }
        }
        if let Some(shared) = self.shared.upgrade() {
            shared.terminals.forget(&self.id);
        }
    }

    /// The next time-driven action: lease expiry, a synchronized update's
    /// timeout, typing a command, or the end of the exit drain.
    fn deadline(&self) -> Option<Instant> {
        let lease = self.lease.holder.as_ref().map(|_| self.lease.until);
        let live = self.live.as_ref();
        let sync = live.and_then(|live| live.emulator.sync_deadline()).map(Instant::from_std);
        let typing = live.and_then(|live| live.typing.as_ref()).map(Typing::due);
        let drain = live.and_then(|live| live.exit.as_ref()).map(|(_, at)| *at + DRAIN);
        let read = self
            .attention
            .as_ref()
            .and_then(|attention| attention.read_due(model_now()))
            .map(|due| Instant::now() + due);
        [lease, sync, typing, drain, read].into_iter().flatten().min()
    }

    fn timers(&mut self) {
        let now = Instant::now();
        if self.lease.expire(now) {
            self.publish_control();
        }
        let mut publish = false;
        let mut drained = false;
        if let Some(live) = &mut self.live {
            if live.emulator.sync_deadline().is_some_and(|deadline| Instant::from_std(deadline) <= now) {
                live.emulator.flush_sync(now.into_std());
                publish = true;
            }
            if live.typing.as_ref().is_some_and(|typing| typing.due() <= now) {
                let typing = live.typing.take().expect("checked above");
                let mut bytes = typing.command.into_bytes();
                bytes.push(b'\r');
                let _ = live.writer.send(Job { bytes, report: None });
            }
            drained = live.exit.as_ref().is_some_and(|(_, at)| *at + DRAIN <= now);
        }
        if publish {
            self.publish(false);
        }
        if drained {
            self.finish();
        }
        if let Some(attention) = &mut self.attention {
            attention.tick(model_now());
        }
        self.publish_attention();
    }

    /// Handles one message; false stops the task.
    fn message(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Attach { conn, resume, credit, reply } => {
                let _ = reply.send(self.attach(conn, resume.as_ref(), credit));
            }
            Msg::Ready { connection, params, reply } => {
                let _ = reply.send(self.ready(&connection, &params));
            }
            Msg::Scrollback { connection, params, reply } => {
                let _ = reply.send(self.scrollback(&connection, &params));
            }
            Msg::Detach { connection, attachment, reply } => {
                let detached = self.detach(&connection, &attachment);
                let _ = reply.send(Ok(detached));
            }
            Msg::TakeControl { connection, params, reply } => {
                let _ = reply.send(self.take_control(&connection, &params));
            }
            Msg::Resize { connection, params, reply } => {
                let _ = reply.send(self.resize(&connection, &params));
            }
            Msg::Release { connection, params, reply } => {
                let _ = reply.send(self.release(&connection, &params));
            }
            Msg::Input { connection, attachment, stream, offset, bytes } => {
                self.input(&connection, &attachment, stream, offset, bytes);
            }
            Msg::Slow { attachment, reason } => self.reset(&attachment, reason),
            Msg::Clear { reply } => {
                let result = match &mut self.live {
                    Some(live) => {
                        live.emulator.clear();
                        live.state.cleared(&mut live.emulator);
                        Ok(())
                    }
                    None => Err(invalid_state("The session has exited")),
                };
                if result.is_ok() {
                    self.reset_all("clear");
                }
                let _ = reply.send(result);
            }
            Msg::End { force, reply } => self.end(force, reply),
            Msg::Disconnect(connection) => self.disconnect(&connection),
            Msg::Focus { connection, attachment, focused, reply } => {
                let _ = reply.send(self.focus(&connection, &attachment, focused));
            }
            Msg::Attention { action, expected, reply } => {
                let _ = reply.send(self.act(action, &expected));
            }
            Msg::Report { report, reply } => {
                let _ = reply.send(self.report(&report));
            }
            Msg::Exited(status) => {
                if let Some(live) = &mut self.live {
                    live.exit = Some((status, Instant::now()));
                    if live.eof {
                        self.finish();
                    } else {
                        self.set_state("ending");
                    }
                }
            }
            Msg::Written(written) => self.written(&written),
            Msg::Evicted => {
                self.kept = false;
                if self.live.is_none() {
                    return false;
                }
            }
            Msg::Shutdown => {
                if let Some(live) = &self.live {
                    let _ = live.ender.end(true);
                }
                return false;
            }
        }
        true
    }

    // ----- output ------------------------------------------------------

    fn output(&mut self, bytes: &[u8]) {
        let Some(live) = &mut self.live else { return };
        if live.exit.is_some() && live.eof {
            return;
        }
        live.state.grow(&mut live.emulator, bytes);
        live.emulator.feed(bytes);
        if let Some(typing) = &mut live.typing {
            typing.last_output = Some(Instant::now());
        }
        let mut bell = false;
        let mut replies = Vec::new();
        if let Some(attention) = &mut self.attention {
            let reply = attention.output(bytes, model_now());
            if !reply.is_empty() {
                replies.push(reply);
            }
        }
        for event in live.emulator.take_events() {
            match event {
                Event::PtyWrite(text) => replies.push(text.into_bytes()),
                Event::ColorRequest(index, format) => replies.push(format(live.emulator.color(index)).into_bytes()),
                Event::TextAreaSizeRequest(format) => {
                    replies.push(format(window_size(self.size, self.pixels)).into_bytes());
                }
                Event::Bell => bell = true,
                _ => {}
            }
        }
        for bytes in replies {
            let _ = live.writer.send(Job { bytes, report: None });
        }
        if bell && let Some(attention) = &mut self.attention {
            attention.bell(model_now());
        }
        if let Some(dir) = self.attention.as_mut().and_then(Attention::take_cwd) {
            self.live_cwd(&dir);
        }
        self.publish(bell);
    }

    /// Sets `liveCwd` to the directory the program reported: its location
    /// under the closest root, or null when no root holds it. A report that
    /// repeats the last one changes nothing and is not resolved again: the
    /// resolution blocks, and a stale mount would stall the session's
    /// output at every prompt.
    fn live_cwd(&mut self, dir: &Path) {
        if self.reported_cwd.as_deref() == Some(dir) {
            return;
        }
        self.reported_cwd = Some(dir.to_path_buf());
        let Some(shared) = self.shared.upgrade() else { return };
        let location = shared.files.disk.resolve(dir).ok().and_then(|dir| Files::location_of(&shared, &dir));
        let location = json!(location);
        self.update_row(|value| {
            value.insert("liveCwd".into(), location);
        });
    }

    fn eof(&mut self) {
        if let Some(live) = &mut self.live {
            live.eof = true;
            if live.exit.is_some() {
                self.finish();
            }
        }
    }

    /// Sends the emulator's changes as the next update.
    fn publish(&mut self, bell: bool) {
        let Some(live) = &mut self.live else { return };
        let title_before = live.emulator.title().map(str::to_string);
        let Some(mut changes) = live.emulator.update() else {
            self.sequence += 1;
            self.clear_history();
            self.reset_all("historyLost");
            return;
        };
        let title = live.emulator.title().map(str::to_string);
        if bell {
            changes.push(Change::Bell);
        }
        if changes.is_empty() {
            return;
        }
        self.sequence += 1;
        let record = encode_record(&Update { sequence: U64(self.sequence), changes });
        if record.len() - 4 > usize_of(self.limits.terminal_update_bytes) {
            self.clear_history();
            self.reset_all("tooLarge");
            return;
        }
        let record = Arc::new(record);
        self.remember(Arc::clone(&record));
        let mut slow = Vec::new();
        let mut woken: Vec<Conn> = Vec::new();
        for (id, attached) in &self.attachments {
            if !attached.ready {
                continue;
            }
            let pushed = attached.conn.streams.lock().expect("streams lock").push(attached.output, &record, false);
            if let Err(Overflow::Slow { .. }) = pushed {
                slow.push(id.clone());
            } else if !woken.iter().any(|conn| conn.id == attached.conn.id) {
                woken.push(attached.conn.clone());
            }
        }
        for conn in woken {
            conn.wake();
        }
        for id in slow {
            self.reset(&id, "slow");
        }
        if title != title_before || title.is_some() {
            self.update_row(|value| {
                let title = json!(title);
                if value.get("title") != Some(&title) {
                    value.insert("title".into(), title);
                }
            });
        }
    }

    /// Keeps an update in the delta ring, within its bounds and daemon
    /// memory: the oldest records make room, and a record that still does
    /// not fit is not kept, so resuming before it needs a checkpoint.
    fn remember(&mut self, record: Arc<Vec<u8>>) {
        let now = Instant::now();
        let length = u64_of(record.len());
        while !self.ring.grow(length, Kind::Admit) {
            if !self.drop_oldest() {
                return;
            }
        }
        self.history_bytes += record.len();
        self.history.push_back(Record { sequence: self.sequence, bytes: record, at: now });
        let max_bytes = usize_of(self.limits.terminal_history_bytes);
        let max_age = Duration::from_millis(u64::from(self.limits.terminal_history_ms));
        while let Some(oldest) = self.history.front() {
            if self.history_bytes <= max_bytes && now.duration_since(oldest.at) <= max_age {
                break;
            }
            self.drop_oldest();
        }
    }

    fn drop_oldest(&mut self) -> bool {
        let Some(oldest) = self.history.pop_front() else { return false };
        self.history_bytes -= oldest.bytes.len();
        self.ring.shrink(u64_of(oldest.bytes.len()));
        true
    }

    fn clear_history(&mut self) {
        self.history.clear();
        self.history_bytes = 0;
        self.ring.shrink(self.ring.bytes());
    }

    /// Records after `sequence`, if history still bridges the gap.
    fn since(&self, sequence: u64) -> Option<Vec<Arc<Vec<u8>>>> {
        if sequence == self.sequence {
            return Some(Vec::new());
        }
        let first = self.history.iter().position(|record| record.sequence == sequence + 1)?;
        Some(self.history.iter().skip(first).map(|record| Arc::clone(&record.bytes)).collect())
    }

    // ----- attachments -------------------------------------------------

    fn checkpoint(&mut self) -> Result<Arc<Vec<u8>>, RpcError> {
        if let Some(live) = &mut self.live {
            let rows = usize_of(self.limits.checkpoint_scrollback_rows);
            let screen = live.emulator.screen(rows);
            let bytes = serde_json::to_vec(&screen).expect("screens serialize");
            if bytes.len() > usize_of(self.limits.checkpoint_bytes) {
                return Err(RpcError::app(ErrorKind::Limit, "checkpointBytes exceeded")
                    .with_details(json!({"resource": "checkpointBytes", "limit": self.limits.checkpoint_bytes})));
            }
            return Ok(Arc::new(bytes));
        }
        let gone = || invalid_state("The session's final screen is no longer available");
        if !self.kept {
            return Err(gone());
        }
        let shared = self.shared.upgrade().ok_or_else(gone)?;
        let bytes = crate::platform::read_private(&shared.terminals.history_file(&self.id)).map_err(|_| gone())?;
        Ok(Arc::new(bytes))
    }

    fn limitations(&self) -> Vec<String> {
        let mut limitations = vec!["clipboard".to_string(), "images".to_string(), "kitty-keyboard".to_string()];
        if self.live.as_ref().is_some_and(|live| live.emulator.limited()) {
            limitations.push("oversized-cells".into());
        }
        limitations
    }

    fn attach(&mut self, conn: Conn, resume: Option<&AttachResume>, credit: u64) -> Result<Attachment, RpcError> {
        let replaced: Vec<Id> =
            self.attachments.iter().filter(|(_, a)| a.conn.id == conn.id).map(|(id, _)| id.clone()).collect();
        for id in replaced {
            self.drop_attachment(&id);
        }
        let now = Instant::now();
        if self.lease.expire(now) {
            self.publish_control();
        }
        let resumable = resume.filter(|resume| {
            self.live.is_some()
                && resume.incarnation == self.incarnation
                && self.issued.contains(&resume.checkpoint_id)
                && resume.sequence.0 <= self.sequence
                && self.since(resume.sequence.0).is_some()
        });
        let pending = self.attachments.values().filter(|a| !a.ready && a.checkpoint.is_some()).count();
        let (mode, checkpoint_id, sequence, bytes) = if let Some(resume) = resumable {
            (AttachMode::Resume, resume.checkpoint_id.clone(), resume.sequence.0, None)
        } else {
            if pending >= usize_of(self.limits.checkpoints_per_session) {
                return Err(RpcError::app(ErrorKind::Limit, "checkpointsPerSession exceeded").with_details(
                    json!({"resource": "checkpointsPerSession", "limit": self.limits.checkpoints_per_session}),
                ));
            }
            (AttachMode::Checkpoint, new_id(), self.sequence, Some(self.checkpoint()?))
        };
        // A checkpoint copy is charged to daemon memory and to the global
        // checkpoint budget until its stream closes.
        let charges = match &bytes {
            Some(bytes) => {
                let shared = self.shared.upgrade().ok_or_else(|| invalid_state("The daemon is stopping"))?;
                let length = u64_of(bytes.len());
                Some((shared.memory.admit(length)?, shared.checkpoints.admit(length)?))
            }
            None => None,
        };
        let attachment_id = new_id();
        let count = if bytes.is_some() { 3 } else { 2 };
        let input_window = u64::from(self.limits.terminal_input_queue_bytes);
        let mut streams = conn.streams.lock().expect("streams lock");
        streams.fits(bytes.as_ref().map_or(0, |bytes| bytes.len()))?;
        let numbers = streams.reserve(count, self.limits.streams_per_connection, self.limits.streams_global)?;
        let (checkpoint, output, input) =
            if count == 3 { (Some(numbers[0]), numbers[1], numbers[2]) } else { (None, numbers[0], numbers[1]) };
        let owner = attachment_id.clone();
        let descriptor =
            |stream: u32, kind: StreamKind, length: Option<U64>, sha256: Option<Digest>| StreamDescriptor {
                stream,
                direction: crate::server::streams::direction(kind),
                kind,
                length,
                sha256,
                owner: owner.clone(),
            };
        let mut checkpoint_descriptor = None;
        if let (Some(stream), Some(bytes), Some((charge, held))) = (checkpoint, &bytes, charges) {
            let digest = Digest::of(bytes);
            streams.open_out(stream, StreamKind::Checkpoint, (&attachment_id, &self.id), credit, Some(digest));
            streams.push_charged(stream, bytes, charge, Some(held))?;
            checkpoint_descriptor =
                Some(descriptor(stream, StreamKind::Checkpoint, Some(U64(u64_of(bytes.len()))), Some(digest)));
        }
        streams.open_out(output, StreamKind::Terminal, (&attachment_id, &self.id), 0, None);
        streams.open_in(input, &attachment_id, self.handle.clone(), input_window);
        drop(streams);
        conn.wake();
        if mode == AttachMode::Checkpoint {
            self.issued.push_back(checkpoint_id.clone());
            if self.issued.len() > 16 {
                self.issued.pop_front();
            }
        }
        let attached = Attached {
            conn,
            checkpoint_id: checkpoint_id.clone(),
            sequence,
            checkpoint,
            output,

            ready: false,
            consumed: 0,
        };
        self.attachments.insert(attachment_id.clone(), attached);
        Ok(Attachment {
            attachment_id,
            checkpoint_id,
            sequence: U64(sequence),
            mode,
            history_gap: resume.is_some() && mode == AttachMode::Checkpoint,
            control: self.lease.control(now),
            checkpoint: checkpoint_descriptor,
            output: descriptor(output, StreamKind::Terminal, None, None),
            input: StreamDescriptor {
                direction: Direction::Upload,
                ..descriptor(input, StreamKind::Input, None, None)
            },
            features: FEATURES.iter().map(|feature| (*feature).to_string()).collect(),
            limitations: self.limitations(),
        })
    }

    fn mine(&self, connection: &Id, attachment: &Id) -> Result<(), RpcError> {
        match self.attachments.get(attachment) {
            Some(attached) if &attached.conn.id == connection => Ok(()),
            _ => Err(no_attachment()),
        }
    }

    fn ready(&mut self, connection: &Id, params: &TerminalReady) -> Result<(), RpcError> {
        self.mine(connection, &params.attachment_id)?;
        let attached = &self.attachments[&params.attachment_id];
        if attached.checkpoint_id != params.checkpoint_id || attached.sequence != params.sequence.0 {
            return Err(RpcError::invalid_params("The checkpoint or sequence is not this attachment's"));
        }
        if attached.ready {
            return Ok(());
        }
        let Some(records) = self.since(attached.sequence) else {
            self.reset(&params.attachment_id, "historyLost");
            return Ok(());
        };
        let attached = self.attachments.get_mut(&params.attachment_id).expect("checked above");
        attached.ready = true;
        let mut streams = attached.conn.streams.lock().expect("streams lock");
        let mut overflow = false;
        for record in records {
            overflow |= streams.push(attached.output, &record, false).is_err();
        }
        if self.live.is_none() {
            let _ = streams.push(attached.output, &[], true);
        }
        drop(streams);
        attached.conn.wake();
        if overflow {
            self.reset(&params.attachment_id, "slow");
        }
        Ok(())
    }

    fn scrollback(&mut self, connection: &Id, params: &ScrollbackParams) -> Result<ScrollbackRows, RpcError> {
        self.mine(connection, &params.attachment_id)?;
        let Some(live) = &mut self.live else {
            return Err(invalid_state("An exited session's history is its final screen"));
        };
        let lost = || RpcError::app(ErrorKind::HistoryLost, "Those rows are no longer kept");
        let (rows, base, total) = live.emulator.scrollback(params.from.0, usize_of(params.limit)).ok_or_else(lost)?;
        Ok(ScrollbackRows {
            from: params.from,
            rows,
            base: U64(base),
            total: u32::try_from(total).expect("history fits a Count"),
        })
    }

    /// Removes an attachment and closes its streams.
    fn drop_attachment(&mut self, attachment: &Id) -> Option<Attached> {
        let attached = self.attachments.remove(attachment)?;
        if let Some(attention) = &mut self.attention {
            attention.forget(attachment, model_now());
        }
        attached.conn.streams.lock().expect("streams lock").close_attachment(attachment);
        Some(attached)
    }

    fn detach(&mut self, connection: &Id, attachment: &Id) -> bool {
        if self.mine(connection, attachment).is_err() {
            return false;
        }
        self.drop_attachment(attachment);
        self.release_if_gone(connection);
        true
    }

    /// Releases control when its holder has no attachment left here.
    fn release_if_gone(&mut self, connection: &Id) {
        let attached = self.attachments.values().any(|a| &a.conn.id == connection);
        if !attached && self.lease.holder.as_ref() == Some(connection) {
            self.lease.holder = None;
            self.lease.generation += 1;
            self.publish_control();
        }
    }

    fn disconnect(&mut self, connection: &Id) {
        let gone: Vec<Id> =
            self.attachments.iter().filter(|(_, a)| &a.conn.id == connection).map(|(id, _)| id.clone()).collect();
        for id in gone {
            self.attachments.remove(&id);
            if let Some(attention) = &mut self.attention {
                attention.forget(&id, model_now());
            }
        }
        self.release_if_gone(connection);
    }

    /// Replaces an attachment's state: the client attaches again.
    fn reset(&mut self, attachment: &Id, reason: &str) {
        if let Some(attached) = self.drop_attachment(attachment) {
            attached.conn.event("event.terminalReset", &json!({"attachmentId": attachment, "reason": reason}));
        }
    }

    fn reset_all(&mut self, reason: &str) {
        let all: Vec<Id> = self.attachments.keys().cloned().collect();
        for id in all {
            self.reset(&id, reason);
        }
    }

    // ----- control -----------------------------------------------------

    /// An explicit takeover. Its resize goes first, so that a refusal
    /// leaves control as it was.
    fn take_control(&mut self, connection: &Id, params: &TakeControl) -> Result<Control, RpcError> {
        self.mine(connection, &params.attachment_id)?;
        let now = Instant::now();
        if self.lease.expire(now) {
            self.publish_control();
        }
        if self.lease.generation != params.expected_generation.0 {
            return Err(conflict(&self.lease.control(now)));
        }
        if self.live.as_ref().is_none_or(|live| live.exit.is_some()) {
            return Err(invalid_state("The session has exited"));
        }
        if let Some(size) = params.size {
            self.apply_size(size, None)?;
        }
        self.lease.generation += 1;
        self.lease.holder = Some(connection.clone());
        self.lease.until = now + LEASE;
        self.publish_control();
        Ok(self.lease.control(now))
    }

    fn holds(&mut self, connection: &Id, expected: u64) -> Result<Instant, RpcError> {
        let now = Instant::now();
        if self.lease.expire(now) {
            self.publish_control();
        }
        if self.lease.holder.as_ref() != Some(connection) || self.lease.generation != expected {
            return Err(conflict(&self.lease.control(now)));
        }
        Ok(now)
    }

    /// A deliberate resize, admitted on the daemon's clock: with `null`
    /// only a free terminal, which this connection then holds; with a
    /// generation only the holder's own. Readiness and the size are
    /// checked before anything is acquired, and a refusal leaves both
    /// size and control as they were. An accepted resize renews the lease.
    fn resize(&mut self, connection: &Id, params: &Resize) -> Result<SizeResult, RpcError> {
        self.mine(connection, &params.attachment_id)?;
        let now = Instant::now();
        if self.lease.expire(now) {
            self.publish_control();
        }
        if !self.attachments[&params.attachment_id].ready {
            return Err(invalid_state("The attachment is not ready"));
        }
        if self.live.as_ref().is_none_or(|live| live.exit.is_some()) {
            return Err(invalid_state("The session has exited"));
        }
        // A free terminal goes only to a synchronized connection.
        if params.expected_generation.is_none() && !self.synced(connection) {
            return Err(invalid_state("The connection has not synchronized its state"));
        }
        let size = term::Size { cols: usize_of(params.size.cols), rows: usize_of(params.size.rows) };
        history(&self.limits, size).ok_or_else(|| state_limit(&self.limits))?;
        let acquire = match params.expected_generation {
            None if self.lease.holder.is_none() => true,
            Some(U64(expected))
                if self.lease.holder.as_ref() == Some(connection) && self.lease.generation == expected =>
            {
                false
            }
            _ => return Err(conflict(&self.lease.control(now))),
        };
        let pixels = params.pixels.as_ref().map(|pixels| (pixels.width, pixels.height));
        self.apply_size(params.size, pixels)?;
        self.lease.until = now + LEASE;
        if acquire {
            self.lease.generation += 1;
            self.lease.holder = Some(connection.clone());
            self.publish_control();
        }
        Ok(SizeResult { size: params.size, control: self.lease.control(now) })
    }

    fn apply_size(&mut self, size: Size, pixels: Option<(u32, u32)>) -> Result<(), RpcError> {
        let Some(live) = &mut self.live else { return Err(invalid_state("The session has exited")) };
        if pixels.is_some() {
            self.pixels = pixels;
        }
        let size = term::Size { cols: usize_of(size.cols), rows: usize_of(size.rows) };
        if size == self.size {
            return Ok(());
        }
        history(&self.limits, size).ok_or_else(|| state_limit(&self.limits))?;
        let (max, keep) = live.state.resize(&self.limits, size)?;
        live.terminal.resize(size).map_err(|error| RpcError::app(ErrorKind::Io, error.to_string()))?;
        live.emulator.resize_within(size, max, keep);
        self.size = size;
        self.sequence += 1;
        self.clear_history();
        self.reset_all("resize");
        self.update_row(|value| {
            value.insert("size".into(), json!({"cols": size.cols, "rows": size.rows}));
        });
        Ok(())
    }

    fn release(&mut self, connection: &Id, params: &Release) -> Result<Control, RpcError> {
        self.mine(connection, &params.attachment_id)?;
        let now = self.holds(connection, params.expected_generation.0)?;
        self.lease.holder = None;
        self.lease.generation += 1;
        self.publish_control();
        Ok(self.lease.control(now))
    }

    fn publish_control(&mut self) {
        let control = self.lease.control(Instant::now());
        self.update_row(|value| {
            value.insert("control".into(), json!(control));
        });
    }

    // ----- input -------------------------------------------------------

    fn synced(&self, connection: &Id) -> bool {
        self.shared.upgrade().is_some_and(|shared| shared.state.synced(connection))
    }

    fn input(&mut self, connection: &Id, attachment: &Id, stream: u32, offset: u64, bytes: Vec<u8>) {
        let length = bytes.len();
        let Some(attached) = self.attachments.get(attachment) else { return };
        if &attached.conn.id != connection {
            return;
        }
        let ready = attached.ready;
        let now = Instant::now();
        if self.lease.expire(now) {
            self.publish_control();
        }
        let refusal = if !ready {
            Some("notReady")
        } else if length > usize_of(self.limits.terminal_input_bytes) {
            Some("limit")
        } else if self.live.as_ref().is_none_or(|live| live.exit.is_some()) {
            Some("io")
        } else {
            match &self.lease.holder {
                Some(holder) if holder == connection => {
                    self.lease.until = now + LEASE;
                    None
                }
                Some(_) => Some("held"),
                None if length == 0 => None,
                // A free terminal goes only to a synchronized connection.
                None if !self.synced(connection) => Some("notReady"),
                None => {
                    self.lease.generation += 1;
                    self.lease.holder = Some(connection.clone());
                    self.lease.until = now + LEASE;
                    self.publish_control();
                    None
                }
            }
        };
        if let Some(reason) = refusal {
            let attached = self.attachments.get_mut(attachment).expect("checked above");
            let mut params =
                json!({"attachmentId": attachment, "offset": U64(offset), "length": length, "reason": reason});
            if reason == "held" {
                params["control"] = json!(self.lease.control(now));
            }
            attached.conn.event("event.inputRefused", &params);
            attached.consumed = offset + u64_of(length);
            Self::credit(attached, stream, u64::from(self.limits.terminal_input_queue_bytes));
            return;
        }
        if length > 0
            && let Some(attention) = &mut self.attention
        {
            attention.typed(bytes.iter().any(|b| matches!(b, b'\r' | b'\n')), model_now());
        }
        let live = self.live.as_ref().expect("checked above");
        let job = Job { bytes, report: Some((attachment.clone(), connection.clone(), stream, offset)) };
        let _ = live.writer.send(job);
        self.publish_attention();
    }

    fn credit(attached: &Attached, stream: u32, window: u64) {
        let through = attached.consumed + window;
        if attached.conn.streams.lock().expect("streams lock").input_credit(stream, through) {
            attached.conn.event("event.streamCredit", &json!({"stream": stream, "through": U64(through)}));
        }
    }

    fn written(&mut self, written: &Written) {
        let Some(attached) = self.attachments.get_mut(&written.attachment) else { return };
        if attached.conn.id != written.connection {
            return;
        }
        let window = u64::from(self.limits.terminal_input_queue_bytes);
        if written.accepted > 0 {
            let params =
                json!({"attachmentId": written.attachment, "offset": U64(written.offset), "length": written.accepted});
            attached.conn.event("event.inputDelivered", &params);
        }
        let short = written.accepted < written.length;
        if short {
            let rest = written.length - written.accepted;
            let at = written.offset + u64_of(written.accepted);
            let params = json!({"attachmentId": written.attachment, "offset": U64(at), "length": rest, "reason": "io"});
            attached.conn.event("event.inputRefused", &params);
        }
        attached.consumed = written.offset + u64_of(written.length);
        if short {
            let error = RpcError::app(ErrorKind::Io, "The terminal stopped taking input");
            attached.conn.event("event.streamFailed", &json!({"stream": written.stream, "error": error}));
            attached.conn.streams.lock().expect("streams lock").close(written.stream);
            if let Some(live) = &self.live {
                let _ = live.ender.end(true);
            }
        } else {
            Self::credit(attached, written.stream, window);
        }
    }

    // ----- lifecycle ---------------------------------------------------

    fn end(&mut self, force: bool, reply: Reply<()>) {
        let Some(live) = &mut self.live else {
            let _ = reply.send(Ok(()));
            return;
        };
        if let Err(error) = live.ender.end(force) {
            let _ = reply.send(Err(RpcError::app(ErrorKind::Io, error.to_string())));
            return;
        }
        live.ended_by_request = true;
        self.ending.push(reply);
        self.set_state("ending");
    }

    /// The process exited and its output drained: publish the last update,
    /// end live output and keep the final screen.
    fn finish(&mut self) {
        let Some(mut live) = self.live.take() else { return };
        live.emulator.flush_sync(std::time::Instant::now() + Duration::from_secs(3600));
        let changes = live.emulator.update();
        let status = live.exit.as_ref().map(|(status, _)| status.clone()).unwrap_or_default();
        let ended_by_request = live.ended_by_request;
        let rows = usize_of(self.limits.checkpoint_scrollback_rows);
        let screen = serde_json::to_vec(&live.emulator.screen(rows)).expect("screens serialize");
        self.live = Some(live);
        match changes {
            Some(changes) if !changes.is_empty() => {
                self.sequence += 1;
                let record = encode_record(&Update { sequence: U64(self.sequence), changes });
                for attached in self.attachments.values().filter(|a| a.ready) {
                    let _ = attached.conn.streams.lock().expect("streams lock").push(attached.output, &record, false);
                }
            }
            Some(_) => {}
            None => self.reset_all("historyLost"),
        }
        self.live = None;
        // An exited session cannot resume from the delta ring.
        self.clear_history();
        for attached in self.attachments.values().filter(|a| a.ready) {
            let _ = attached.conn.streams.lock().expect("streams lock").push(attached.output, &[], true);
            attached.conn.wake();
        }
        if self.lease.holder.take().is_some() {
            self.lease.generation += 1;
        }
        let Some(shared) = self.shared.upgrade() else { return };
        let ended_ms = shared.ops.now_ms();
        let reason = if ended_by_request {
            "ended"
        } else if status.signal.is_some() {
            "signal"
        } else {
            "exited"
        };
        let exit = Exit {
            code: status.code.map(i64::from),
            signal: status.signal.clone(),
            ended_at: Time::from_unix_millis(ended_ms),
            reason: reason.to_string(),
        };
        if let Some(attention) = &mut self.attention {
            attention.exited(status.code, status.signal.as_deref(), ended_by_request, model_now());
        }
        self.exit = Some(exit.clone());
        let file = shared.terminals.history_file(&self.id);
        let kept = crate::platform::private_dir(&shared.terminals.dir)
            .and_then(|()| crate::platform::write_private(&file, &screen))
            .is_ok();
        let control = self.lease.control(Instant::now());
        self.update_row(|value| {
            value.insert("state".into(), json!("exited"));
            value.insert("exit".into(), json!(exit));
            value.insert("control".into(), json!(control));
            value.insert("history".into(), json!(if kept { "available" } else { "unavailable" }));
        });
        if kept {
            self.kept = true;
            let ids = shared.terminals.retain(&self.id, ended_ms, u64_of(screen.len()), &shared);
            evicted(&shared, ids);
        }
        self.publish_attention();
        for reply in self.ending.drain(..) {
            let _ = reply.send(Ok(()));
        }
    }

    // ----- attention ---------------------------------------------------

    /// Publishes the attention row when the model's value changed.
    fn publish_attention(&mut self) {
        let Some(attention) = &mut self.attention else { return };
        let Some(shared) = self.shared.upgrade() else { return };
        let now_ms = shared.ops.now_ms();
        let value = attention.value(&self.id, self.exit.as_ref(), now_ms);
        if self.published.as_ref() == Some(&value) {
            return;
        }
        if let Ok(Some(_)) = shared.workspace.attention_put(&shared.state, &self.id, &value, now_ms) {
            self.published = Some(value);
        }
    }

    fn attention_row(&self, shared: &Shared) -> Result<Row, RpcError> {
        shared.state.get("attention", &self.id).ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such session"))
    }

    /// A focus report. When the attachment holds control and the program
    /// asked for focus events, the change reaches the program too.
    fn focus(&mut self, connection: &Id, attachment: &Id, focused: bool) -> Result<(), RpcError> {
        self.mine(connection, attachment)?;
        let Some(attention) = &mut self.attention else { return Ok(()) };
        if !attention.focus(attachment, focused, model_now()) {
            return Ok(());
        }
        let now = Instant::now();
        if self.lease.expire(now) {
            self.publish_control();
        }
        if self.lease.holder.as_ref() == Some(connection)
            && let Some(live) = &self.live
            && live.exit.is_none()
            && live.emulator.mode().contains(TermMode::FOCUS_IN_OUT)
        {
            let bytes = if focused { b"\x1b[I" } else { b"\x1b[O" };
            let _ = live.writer.send(Job { bytes: bytes.to_vec(), report: None });
        }
        self.publish_attention();
        Ok(())
    }

    /// An attention action at the revision the client observed. A session
    /// the last daemon ran has no model: its stored row is changed.
    fn act(&mut self, action: Action, expected: &Revision) -> Result<Row, RpcError> {
        let shared = self.shared.upgrade().ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such session"))?;
        let Some(attention) = &mut self.attention else {
            return shared.workspace.attention_act(&shared.state, &self.id, expected, action, shared.ops.now_ms());
        };
        let row = shared.state.get("attention", &self.id);
        let row = row.ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such session"))?;
        if &row.revision != expected || !attention.act(action, model_now()) {
            return Err(crate::workspace::attention_changed(&row));
        }
        self.publish_attention();
        self.attention_row(&shared)
    }

    fn report(&mut self, report: &osc::Report) -> Result<Row, RpcError> {
        let shared = self.shared.upgrade().ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such session"))?;
        let (Some(attention), Some(_)) = (&mut self.attention, &self.live) else {
            return Err(invalid_state("The session has exited"));
        };
        attention.report(report, model_now());
        self.publish_attention();
        self.attention_row(&shared)
    }

    fn set_state(&mut self, state: &str) {
        self.update_row(|value| {
            value.insert("state".into(), json!(state));
        });
    }

    fn update_row(&mut self, edit: impl FnOnce(&mut serde_json::Map<String, Value>)) {
        if let Some(shared) = self.shared.upgrade() {
            let _ = shared.workspace.session_update(&shared.state, &self.id, shared.ops.now_ms(), edit);
        }
    }
}

impl Drop for Session {
    /// A session task that panicked takes nothing with it: its process is
    /// ended, its viewers are reset, its row says `lost`, and it leaves the
    /// session table, so the session limit and its memory are released.
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        if let Some(live) = &self.live {
            let _ = live.ender.end(true);
        }
        for (id, attached) in &self.attachments {
            if let Ok(mut streams) = attached.conn.streams.lock() {
                streams.close_attachment(id);
            }
            attached.conn.event("event.terminalReset", &json!({"attachmentId": id, "reason": "lost"}));
        }
        if let Some(shared) = self.shared.upgrade() {
            shared.terminals.forget(&self.id);
            let _ = shared.workspace.session_update(&shared.state, &self.id, shared.ops.now_ms(), |value| {
                value.insert("state".into(), json!("lost"));
            });
            crate::log!("session {} failed inside the daemon; marked lost", self.id.as_str());
        }
    }
}

fn window_size(size: term::Size, pixels: Option<(u32, u32)>) -> WindowSize {
    let cells = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    let (width, height) = pixels.unwrap_or((0, 0));
    let cell = |total: u32, n: usize| u16::try_from(total / u32::try_from(n.max(1)).unwrap_or(1)).unwrap_or(0);
    WindowSize {
        num_lines: cells(size.rows),
        num_cols: cells(size.cols),
        cell_width: cell(width, size.cols),
        cell_height: cell(height, size.rows),
    }
}

/// The history rows a session of `size` keeps: `terminalScrollbackRows`,
/// fewer when wide rows would pass `terminalStateBytes`. `None` when the
/// screen alone does not fit.
pub fn history(limits: &scryne_protocol::Limits, size: term::Size) -> Option<usize> {
    term::history_for(size, usize_of(limits.terminal_scrollback_rows), usize_of(limits.terminal_state_bytes))
}

/// The refusal of a size whose screen does not fit `terminalStateBytes`.
pub fn state_limit(limits: &scryne_protocol::Limits) -> RpcError {
    RpcError::app(ErrorKind::Limit, "The terminal size does not fit terminalStateBytes")
        .with_details(json!({"resource": "terminalStateBytes", "limit": limits.terminal_state_bytes}))
}
