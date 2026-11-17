//! A session (spec 011 R5): its PTY and process group, a headless emulator
//! with its scrollback, OSC parsing, watch rules and status, and the
//! clients attached to it.
//!
//! Each session has a thread that reads its PTY, one that writes to it and
//! one that waits for its process. The reader parses output under the
//! session's lock and queues it on each attached connection, whose own
//! thread writes it, so reading never waits on a client.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event as TermEvent;
use scryne_protocol::{
    AttachMode, Checkpoint, Controller, DaemonEvent, Exit, Meta, SessionChanged, SessionCreate, SessionInfo,
    SessionSummary, Setup, Size, Source, Status, StatusAction, StatusSnapshot, ToClient, WatchRule, WatchState,
};
use scryne_status::osc;
use scryne_status::status::{self, Model};
use scryne_status::watch::{self, LineWatcher, WatchHit};
use uuid::Uuid;

use crate::conn::Conn;
use crate::pty;
use crate::term::{self, Emulator};

/// How long `session.end` waits after hanging up before it kills.
pub const KILL_AFTER: Duration = Duration::from_secs(3);
/// How long, after its process exits, a session waits for the last of its
/// output before it is removed.
const DRAIN: Duration = Duration::from_millis(500);
/// How often a reader with nothing to read checks whether its session is
/// gone (a background process can hold the PTY open after it).
const READER_CHECK: Duration = Duration::from_secs(1);

/// What a session needs from the daemon that owns it.
pub trait Owner: Send + Sync + 'static {
    /// Sends `message` to every welcomed connection.
    fn broadcast(&self, message: &ToClient);
    /// The session's process exited and the session is gone.
    fn exited(&self, session: &Arc<Session>);
}

#[derive(Debug)]
pub enum CreateError {
    Invalid(String),
    Spawn(io::Error),
}

pub struct Session {
    pub id: Uuid,
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub pid: u32,
    master: Arc<File>,
    input: Mutex<Sender<Vec<u8>>>,
    /// Set, under the state lock, once the process has exited.
    removed: AtomicBool,
    state: Mutex<State>,
}

/// A session whose threads have not started.
pub struct Started {
    pub session: Arc<Session>,
    child: Child,
    inputs: Receiver<Vec<u8>>,
}

impl Started {
    /// Kills the process group of a session that will never run.
    pub fn abandon(mut self) {
        let _ = pty::signal_group(self.session.pid, libc::SIGKILL);
        let _ = self.child.wait();
    }
}

struct State {
    emulator: Emulator,
    /// Output bytes read so far.
    offset: u64,
    /// The output from the emulator's settled offset up to `offset`, which
    /// a checkpoint does not cover.
    tail: Vec<u8>,
    host: String,
    scanner: osc::Scanner,
    watch: Vec<watch::WatchRule>,
    watcher: Option<LineWatcher>,
    /// Writes from the controller so far, for the watcher.
    typed: u64,
    status: Model,
    size: Size,
    meta: Meta,
    /// Where the shell last said it was.
    live_cwd: Option<String>,
    exit: Option<Exit>,
    attaches: Vec<Attach>,
    controller: Option<Controller>,
    /// The last `session.changed` sent, with its age zeroed.
    sent: Option<SessionChanged>,
}

struct Attach {
    stream: u32,
    conn: Arc<Conn>,
}

impl Session {
    /// Starts the session's process; [`Session::run`] starts its threads.
    pub fn create(request: SessionCreate, host: &str) -> Result<Started, CreateError> {
        if !request.size.is_valid() {
            return Err(CreateError::Invalid(invalid_size(request.size)));
        }
        let rules: Vec<watch::WatchRule> = request.watch.iter().map(rule).collect();
        let watcher = if rules.is_empty() {
            None
        } else {
            Some(LineWatcher::new(&rules, 0).map_err(|error| CreateError::Invalid(error.to_string()))?)
        };
        let mut env = BTreeMap::from([
            ("TERM".to_string(), "xterm-256color".to_string()),
            ("COLORTERM".to_string(), "truecolor".to_string()),
        ]);
        env.extend(request.env.clone());
        // The session's identity comes last, so `env` cannot change it.
        env.insert("SCRYNE_SESSION_ID".into(), request.session_id.to_string());
        let size = term_size(request.size);
        let cwd = request.cwd.as_deref().map(PathBuf::from).filter(|dir| dir.is_dir());
        let spawned = pty::spawn(&request.argv, cwd.as_deref(), &env, size).map_err(CreateError::Spawn)?;
        let (input, inputs) = mpsc::channel();
        let state = State {
            emulator: Emulator::new(size),
            offset: 0,
            tail: Vec::new(),
            host: host.to_string(),
            scanner: osc::Scanner::new(host),
            watch: rules,
            watcher,
            typed: 0,
            status: Model::new(setup(request.setup), Instant::now()),
            size: request.size,
            meta: request.meta,
            live_cwd: None,
            exit: None,
            attaches: Vec::new(),
            controller: None,
            sent: None,
        };
        let session = Arc::new(Self {
            id: request.session_id,
            argv: request.argv,
            cwd: request.cwd,
            pid: spawned.child.id(),
            master: Arc::new(spawned.master),
            input: Mutex::new(input),
            removed: AtomicBool::new(false),
            state: Mutex::new(state),
        });
        Ok(Started { session, child: spawned.child, inputs })
    }

    /// Starts the session's reader, writer and waiter threads.
    pub fn run(started: Started, owner: Arc<dyn Owner>) {
        let Started { session, mut child, inputs } = started;
        let (done, drained) = mpsc::channel();
        let master = session.master.clone();
        let name = |what: &str| format!("session-{what}-{}", session.pid);
        std::thread::Builder::new()
            .name(name("write"))
            .spawn(move || {
                for bytes in inputs {
                    if pty::write_all(&master, &bytes).is_err() {
                        break;
                    }
                }
            })
            .expect("a thread starts");
        let reader = session.clone();
        let reader_owner = owner.clone();
        std::thread::Builder::new()
            .name(name("read"))
            .spawn(move || {
                reader.read_loop(&*reader_owner);
                let _ = done.send(());
            })
            .expect("a thread starts");
        std::thread::Builder::new()
            .name(name("wait"))
            .spawn(move || {
                let status = child.wait();
                let _ = drained.recv_timeout(DRAIN);
                let exit = match status {
                    Ok(status) => Exit { code: status.code(), signal: status.signal() },
                    Err(_) => Exit { code: None, signal: None },
                };
                session.on_exit(&*owner, exit);
                owner.exited(&session);
            })
            .expect("a thread starts");
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self, bytes: Vec<u8>) {
        let _ = self.input.lock().unwrap_or_else(|e| e.into_inner()).send(bytes);
    }

    fn read_loop(&self, owner: &dyn Owner) {
        let mut buf = vec![0u8; 64 * 1024];
        let fd = self.master.as_raw_fd();
        loop {
            // A background process can keep the PTY open, and printing,
            // after the session's own process exits.
            if self.removed.load(Ordering::Acquire) {
                return;
            }
            match (&*self.master).read(&mut buf) {
                Ok(0) => return,
                Ok(n) => self.output(owner, &buf[..n]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    // The PTY is drained: a partial line may be a prompt.
                    let deadline = self.idle(owner);
                    loop {
                        let wait = deadline.map_or(READER_CHECK, |at| at.saturating_duration_since(Instant::now()));
                        match pty::wait(fd, false, wait.min(READER_CHECK)) {
                            Ok(true) => break,
                            Ok(false) if deadline.is_some() || self.removed.load(Ordering::Acquire) => break,
                            Ok(false) => {}
                            Err(_) => return,
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                // EIO once every process holding the PTY is gone.
                Err(_) => return,
            }
        }
    }

    /// Output read from the PTY.
    fn output(&self, owner: &dyn Owner, bytes: &[u8]) {
        let now = Instant::now();
        let mut guard = self.state();
        let st = &mut *guard;
        let mut events = Vec::new();
        st.scanner.feed(bytes, &mut events);
        if let Some(watcher) = &mut st.watcher {
            let mut hits = Vec::new();
            watcher.feed(bytes, st.typed, &mut hits);
            st.hits(hits, now);
        }
        st.emulator.feed(bytes);
        for event in events {
            match event {
                osc::Event::Query => self.write(osc::QUERY_REPLY.to_vec()),
                osc::Event::Report(report) => st.status.report(&report, now),
                osc::Event::CommandStart { id } => st.status.command_start(&id, now),
                osc::Event::CommandEnd { id, exit } => st.status.command_end(&id, exit.code, now),
                osc::Event::Cwd(dir) => {
                    st.emulator.set_cwd(file_url(&st.host, &dir));
                    st.live_cwd = Some(dir.to_string_lossy().into_owned());
                }
            }
        }
        self.emulator_events(st, now);
        let start = st.offset;
        st.offset += u64::try_from(bytes.len()).expect("a read's length fits in u64");
        let keep = usize::try_from(st.offset - st.emulator.settled()).expect("the unsettled tail is in memory");
        st.tail.extend_from_slice(bytes);
        let excess = st.tail.len().saturating_sub(keep);
        st.tail.drain(..excess);
        for attach in &st.attaches {
            attach.conn.output(attach.stream, start, bytes);
        }
        st.announce(self.id, owner);
    }

    fn emulator_events(&self, st: &mut State, now: Instant) {
        for event in st.emulator.take_events() {
            match event {
                // Device attributes, cursor position and the other queries
                // the emulator models. Colour, clipboard and pixel-size
                // queries are the controller's to answer.
                TermEvent::PtyWrite(text) => self.write(text.into_bytes()),
                TermEvent::Bell => st.status.bell(now),
                _ => {}
            }
        }
    }

    /// The PTY has nothing more to read for now. Returns when a
    /// synchronized update in progress times out.
    fn idle(&self, owner: &dyn Owner) -> Option<Instant> {
        let now = Instant::now();
        let mut guard = self.state();
        let st = &mut *guard;
        st.emulator.flush_sync(now);
        self.emulator_events(st, now);
        if let Some(watcher) = &mut st.watcher {
            let mut hits = Vec::new();
            watcher.idle(st.typed, &mut hits);
            st.hits(hits, now);
        }
        st.announce(self.id, owner);
        st.emulator.sync_deadline()
    }

    fn on_exit(&self, owner: &dyn Owner, exit: Exit) {
        let mut st = self.state();
        self.removed.store(true, Ordering::Release);
        st.exit = Some(exit);
        st.status.exited(exit.code, exit.signal, Instant::now());
        st.announce(self.id, owner);
        // The streams end with `session.removed`, after what is queued on them.
        st.attaches.clear();
        st.controller = None;
    }

    pub fn info(&self) -> SessionInfo {
        let st = self.state();
        SessionInfo {
            session_id: self.id,
            argv: self.argv.clone(),
            cwd: self.cwd.clone(),
            pid: self.pid,
            size: st.size,
            status: st.snapshot(),
            exit: st.exit,
            meta: st.meta.clone(),
            controller: st.controller.clone(),
        }
    }

    pub fn summary(&self) -> SessionSummary {
        SessionSummary { session_id: self.id, meta: self.state().meta.clone(), argv: self.argv.clone(), pid: self.pid }
    }

    /// Attaches `conn` on `stream`, calling `reply` before the checkpoint
    /// goes out. Fails once the session has exited.
    pub fn attach(
        &self,
        owner: &dyn Owner,
        conn: &Arc<Conn>,
        stream: u32,
        mode: AttachMode,
        reply: impl FnOnce(),
    ) -> bool {
        let mut st = self.state();
        if self.removed.load(Ordering::Acquire) {
            return false;
        }
        conn.add_stream(stream, self.id);
        st.attaches.push(Attach { stream, conn: conn.clone() });
        reply();
        st.checkpoint(self.id, conn, stream);
        if mode == AttachMode::Control {
            // The newest control attach is the controller.
            st.controller =
                Some(Controller { stream, client_id: conn.peer.client_id, client: conn.peer.client.clone() });
        }
        st.announce(self.id, owner);
        true
    }

    /// Ends the attach on `stream`, dropping what it has queued.
    pub fn detach(&self, owner: &dyn Owner, conn: &Conn, stream: u32) {
        let mut st = self.state();
        conn.remove_stream(stream);
        st.attaches.retain(|attach| attach.stream != stream);
        if st.controller.as_ref().is_some_and(|controller| controller.stream == stream) {
            st.controller = None;
        }
        st.announce(self.id, owner);
    }

    /// Terminal input on `stream`, written only when it is the controller's.
    pub fn input(&self, owner: &dyn Owner, stream: u32, bytes: Vec<u8>) {
        let mut st = self.state();
        if st.controller.as_ref().is_none_or(|controller| controller.stream != stream) || bytes.is_empty() {
            return;
        }
        let enter = bytes.iter().any(|b| matches!(b, b'\r' | b'\n'));
        st.typed += 1;
        st.status.typed(enter, Instant::now());
        self.write(bytes);
        st.announce(self.id, owner);
    }

    /// Whether `conn` holds the controller's stream.
    pub fn controlled_by(&self, conn: &Conn) -> bool {
        let st = self.state();
        st.controller.as_ref().is_some_and(|controller| conn.session_of(controller.stream) == Some(self.id))
    }

    /// The controller resized: viewers get a fresh checkpoint of the new size.
    pub fn resize(&self, size: Size) -> io::Result<()> {
        let mut guard = self.state();
        let st = &mut *guard;
        if st.size == size {
            return Ok(());
        }
        pty::resize(&self.master, term_size(size))?;
        st.emulator.resize(term_size(size));
        st.size = size;
        let controller = st.controller.as_ref().map(|controller| controller.stream);
        let viewers: Vec<(u32, Arc<Conn>)> = st
            .attaches
            .iter()
            .filter(|attach| Some(attach.stream) != controller)
            .map(|attach| (attach.stream, attach.conn.clone()))
            .collect();
        for (stream, conn) in viewers {
            st.checkpoint(self.id, &conn, stream);
        }
        Ok(())
    }

    /// Hangs up the process group, then kills it after [`KILL_AFTER`],
    /// whether or not its leader has exited: a member that ignores the
    /// hang-up keeps the group. Once every member is gone the kill finds
    /// no group (`ESRCH`); the kernel reuses a group's ID only after that,
    /// and only after cycling through every other free ID.
    pub fn end(self: &Arc<Self>) {
        let _ = pty::signal_group(self.pid, libc::SIGHUP);
        let pid = self.pid;
        std::thread::spawn(move || {
            std::thread::sleep(KILL_AFTER);
            let _ = pty::signal_group(pid, libc::SIGKILL);
        });
    }

    pub fn status_action(&self, owner: &dyn Owner, action: StatusAction) {
        let now = Instant::now();
        let mut st = self.state();
        match action {
            StatusAction::MarkRead => st.status.mark_read(),
            StatusAction::Dismiss => st.status.dismiss(now),
            StatusAction::Clear => st.status.clear(now),
            StatusAction::StartAgent => st.status.start_agent(),
        }
        st.announce(self.id, owner);
    }

    /// Clear Terminal: every attached client gets a fresh checkpoint.
    pub fn clear(&self) {
        let mut guard = self.state();
        let st = &mut *guard;
        st.emulator.clear();
        let attaches: Vec<(u32, Arc<Conn>)> = st.attaches.iter().map(|a| (a.stream, a.conn.clone())).collect();
        for (stream, conn) in attaches {
            st.checkpoint(self.id, &conn, stream);
        }
    }

    pub fn set_meta(&self, meta: Meta) {
        self.state().meta = meta;
    }

    /// A fresh checkpoint for a stream whose output was dropped.
    pub fn refresh(&self, conn: &Arc<Conn>, stream: u32) {
        let mut st = self.state();
        if st.attaches.iter().any(|attach| attach.stream == stream) {
            st.checkpoint(self.id, conn, stream);
        } else {
            conn.remove_stream(stream);
        }
    }

    /// The connection closed: its attaches end.
    pub fn conn_closed(&self, owner: &dyn Owner, conn: &Conn) {
        let mut st = self.state();
        let streams: Vec<u32> = st.attaches.iter().filter(|a| a.conn.id == conn.id).map(|a| a.stream).collect();
        st.attaches.retain(|attach| attach.conn.id != conn.id);
        if st.controller.as_ref().is_some_and(|controller| streams.contains(&controller.stream)) {
            st.controller = None;
        }
        st.announce(self.id, owner);
    }
}

impl State {
    fn hits(&mut self, hits: Vec<WatchHit>, now: Instant) {
        for hit in hits {
            match hit {
                WatchHit::Match { rule } => {
                    if let Some(state) = self.watch.get(rule).map(watch::WatchRule::status) {
                        self.status.pattern(rule, state, now);
                    }
                }
                WatchHit::Until { rule } => self.status.until(rule, now),
            }
        }
    }

    fn checkpoint(&mut self, session_id: Uuid, conn: &Conn, stream: u32) {
        let checkpoint = self.emulator.checkpoint();
        let tail = u64::try_from(self.tail.len()).expect("the tail's length fits in u64");
        debug_assert_eq!(checkpoint.offset + tail, self.offset);
        let event = ToClient::Event(DaemonEvent::SessionCheckpoint(Checkpoint {
            session_id,
            stream,
            offset: checkpoint.offset,
            length: u64::try_from(checkpoint.bytes.len()).expect("a checkpoint's length fits in u64"),
            size: self.size,
        }));
        conn.checkpoint(stream, &event, checkpoint.bytes, checkpoint.offset, &self.tail);
    }

    fn snapshot(&self) -> StatusSnapshot {
        let model = &self.status;
        StatusSnapshot {
            state: status_of(model.status()),
            source: source_of(model.source()),
            msg: model.msg().map(str::to_owned),
            app: model.app().map(str::to_owned),
            agent: model.is_agent(),
            unread: model.unread(),
            title: model.title().map(str::to_owned),
            age_ms: u64::try_from(model.since().elapsed().as_millis()).unwrap_or(u64::MAX),
        }
    }

    fn changed(&self, session_id: Uuid) -> SessionChanged {
        SessionChanged {
            session_id,
            status: self.snapshot(),
            title: self.emulator.title().map(str::to_owned),
            cwd: self.live_cwd.clone(),
            controller: self.controller.clone(),
            exit: self.exit,
        }
    }

    /// Sends `session.changed` when anything in it but the age changed.
    fn announce(&mut self, session_id: Uuid, owner: &dyn Owner) {
        let changed = self.changed(session_id);
        let mut aged = changed.clone();
        aged.status.age_ms = 0;
        if self.sent.as_ref() != Some(&aged) {
            self.sent = Some(aged);
            owner.broadcast(&ToClient::Event(DaemonEvent::SessionChanged(changed)));
        }
    }
}

fn term_size(size: Size) -> term::Size {
    term::Size { cols: usize::from(size.cols), rows: usize::from(size.rows) }
}

fn rule(rule: &WatchRule) -> watch::WatchRule {
    let state = rule.state.map(|state| match state {
        WatchState::NeedsPermission => watch::WatchState::NeedsPermission,
        WatchState::NeedsInput => watch::WatchState::NeedsInput,
        WatchState::NeedsAuth => watch::WatchState::NeedsAuth,
    });
    watch::WatchRule { pattern: rule.pattern.clone(), state, until: rule.until.clone() }
}

fn setup(setup: Setup) -> status::Setup {
    status::Setup { agent: setup.agent, command: setup.command, monitor: setup.monitor }
}

fn status_of(status: status::Status) -> Status {
    match status {
        status::Status::Unknown => Status::Unknown,
        status::Status::Working => Status::Working,
        status::Status::NeedsPermission => Status::NeedsPermission,
        status::Status::NeedsInput => Status::NeedsInput,
        status::Status::NeedsAuth => Status::NeedsAuth,
        status::Status::Done => Status::Done,
        status::Status::Error => Status::Error,
        status::Status::Idle => Status::Idle,
        status::Status::Exited => Status::Exited,
    }
}

fn source_of(source: status::Source) -> Source {
    match source {
        status::Source::Shell => Source::Shell,
        status::Source::Report => Source::Report,
        status::Source::Inferred => Source::Inferred,
        status::Source::Pattern => Source::Pattern,
        status::Source::Bell => Source::Bell,
        status::Source::Command => Source::Command,
        status::Source::Typing => Source::Typing,
        status::Source::Exit => Source::Exit,
        status::Source::Manual => Source::Manual,
    }
}

/// `dir` as the OSC 7 URL a checkpoint carries.
fn file_url(host: &str, dir: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut url = format!("file://{host}").into_bytes();
    for &b in dir.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            url.push(b);
        } else {
            url.extend(format!("%{b:02X}").bytes());
        }
    }
    url
}

/// Why `size` is not a session's size.
pub fn invalid_size(size: Size) -> String {
    let max = Size::MAX;
    format!("size {}x{} is outside 1x1 to {}x{}", size.cols, size.rows, max.cols, max.rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_becomes_a_file_url() {
        assert_eq!(file_url("box", Path::new("/home/u/my dir")), b"file://box/home/u/my%20dir");
    }

    #[test]
    fn protocol_watch_rules_keep_their_state_and_until() {
        let wire = WatchRule { pattern: "x".into(), state: Some(WatchState::NeedsAuth), until: Some("y".into()) };
        let rule = rule(&wire);
        assert_eq!(rule.status(), status::Status::NeedsAuth);
        assert_eq!(rule.until.as_deref(), Some("y"));
    }
}
