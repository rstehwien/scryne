//! The UI's connection to the local scryned (spec 011 R9): every terminal
//! session runs there.
//!
//! One [`Client`] connection carries every session. A driver thread reads
//! the socket, feeds each session's output into its screen (a [`Screen`],
//! the session's `Term`), runs the client's timers (ping, reconnect) and
//! passes the rest to the session's own channel, where its foreground task
//! takes it, as the PTY thread's events were. A writer thread per
//! transport writes, so the UI never waits on the socket.
//!
//! At launch the UI connects, starting the daemon when none answers (R7.1),
//! and lists the sessions it holds, so a saved session it still runs
//! reattaches (R9.2). The other levels' sockets are tried too (R9.5).

use std::collections::HashMap;
use std::io::{self, Read as _, Write as _};
use std::net::Shutdown;
use std::os::fd::AsRawFd as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use alacritty_terminal::{sync::FairMutex, term::Config, vte::ansi::Processor};
use scryne_client::{Client, ConnId, Event, Identity, SendError};
use scryne_protocol::{
    AttachMode, ClientInfo, DaemonEvent, Level, PROTOCOL, Refuse, Reply, Request, RequestId, Role, SessionChanged,
    SessionCreate, SessionInfo, SessionSummary, Size, StatusAction, Welcome,
};
use scryne_transport::{Handshake, Link, launch as start, runtime_dir, socket_path};
use uuid::Uuid;

use super::terminal::{GridSize, Listener, SessionEvent, SessionTerm};

/// How long launch waits for the daemon to start, welcome and list.
const LAUNCH_WAIT: Duration = Duration::from_secs(10);
/// How long a socket of another level gets to answer at launch.
const PROBE_WAIT: Duration = Duration::from_secs(2);
/// The longest the driver sleeps without checking whether the app is gone.
const MAX_WAIT: Duration = Duration::from_millis(250);
const READ_CHUNK: usize = 64 * 1024;
/// How long Stop scryned… waits after hanging up a session before killing it.
const KILL_AFTER: Duration = Duration::from_secs(3);
/// The code `scryne-client` fails a request with when its connection is lost.
const DISCONNECTED: &str = "disconnected";

/// What the daemon says about one of the sessions attached here, delivered
/// to that session's channel.
pub enum Notice {
    /// The session as the daemon describes it (its PID).
    Info(Box<SessionInfo>),
    Changed(Box<SessionChanged>),
    /// A checkpoint of `size` arrived: the screen was rebuilt.
    Attached {
        size: Size,
    },
    /// The connection is lost; it reattaches once reconnected.
    Disconnected,
    /// A newer `control` attach took the session.
    ControlLost,
    /// The session could not start, or the daemon no longer has it.
    Ended(String),
}

/// The connection's state, as the workspace shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkState {
    Connected(Box<Welcome>),
    /// Lost; reconnecting on the client's schedule.
    Disconnected(String),
}

/// A daemon of another level that refused this UI at launch (R9.5).
#[derive(Clone, Debug)]
pub struct Refusal {
    pub socket: PathBuf,
    pub refuse: Refuse,
    /// R3.5's words.
    pub message: String,
}

/// The session's screen: its `Term`, and the parser that feeds it. The
/// driver thread writes the checkpoint and the output into it.
pub struct Screen {
    term: Arc<FairMutex<SessionTerm>>,
    parse: Mutex<Parse>,
    listener: Listener,
    /// Input typed before the first checkpoint, sent once it arrives;
    /// `None` once attached. Input is never kept across a lost connection.
    pending: Mutex<Option<Vec<u8>>>,
}

struct Parse {
    processor: Processor,
    /// The size of the checkpoint still arriving, while one is.
    rebuilding: Option<Size>,
}

impl Screen {
    pub fn new(listener: Listener, size: GridSize) -> Arc<Self> {
        let term = SessionTerm::new(term_config(), &size, listener.clone());
        Arc::new(Self {
            term: Arc::new(FairMutex::new(term)),
            parse: Mutex::new(Parse { processor: Processor::new(), rebuilding: None }),
            listener,
            pending: Mutex::new(Some(Vec::new())),
        })
    }

    pub fn term(&self) -> &Arc<FairMutex<SessionTerm>> {
        &self.term
    }

    /// Bytes for the screen: the checkpoint, then output.
    pub fn feed(&self, bytes: &[u8]) {
        self.listener.note_output();
        let mut parse = lock(&self.parse);
        parse.processor.advance(&mut *self.term.lock(), bytes);
        drop(parse);
        self.listener.wake();
    }

    /// Resizes the screen, unless a checkpoint is rebuilding it: the
    /// checkpoint is written at its own size, and [`Notice::Attached`]
    /// follows it. Returns whether it resized.
    pub fn resize(&self, size: GridSize) -> bool {
        let parse = lock(&self.parse);
        if parse.rebuilding.is_some() {
            return false;
        }
        self.term.lock().resize(size);
        true
    }

    /// A fresh screen of `size`, for a checkpoint to rebuild.
    fn reset(&self, size: Size) {
        let grid = GridSize { cols: usize::from(size.cols), rows: usize::from(size.rows) };
        let mut parse = lock(&self.parse);
        *parse = Parse { processor: Processor::new(), rebuilding: Some(size) };
        *self.term.lock() = SessionTerm::new(term_config(), &grid, self.listener.clone());
    }

    /// The checkpoint has all arrived: its size, the first time this is
    /// called after it.
    fn rebuilt(&self) -> Option<Size> {
        lock(&self.parse).rebuilding.take()
    }

    fn is_rebuilding(&self) -> bool {
        lock(&self.parse).rebuilding.is_some()
    }

    /// When a synchronized update in progress times out, if one is.
    fn sync_deadline(&self) -> Option<Instant> {
        lock(&self.parse).processor.sync_timeout().sync_timeout()
    }

    /// Applies a synchronized update whose time is up, as a terminal does.
    fn flush_sync(&self, now: Instant) {
        let mut parse = lock(&self.parse);
        if parse.processor.sync_timeout().sync_timeout().is_some_and(|deadline| now >= deadline) {
            parse.processor.stop_sync(&mut *self.term.lock());
            drop(parse);
            self.listener.wake();
        }
    }

    fn notify(&self, notice: Notice) {
        self.listener.send(SessionEvent::Daemon(notice));
    }
}

/// The terminal every screen is: 10,000 rows of scrollback, as the
/// daemon's (R5.1).
pub fn term_config() -> Config {
    Config { scrolling_history: 10_000, ..Config::default() }
}

/// The connection, shared by the sessions and the driver thread.
#[derive(Clone)]
pub struct Daemon {
    inner: Arc<Inner>,
}

struct Inner {
    core: Mutex<Core>,
    socket: PathBuf,
    scryned: PathBuf,
    /// Told whenever [`LinkState`] changes.
    watchers: Mutex<Vec<async_channel::Sender<()>>>,
}

struct Core {
    client: Client,
    conn: ConnId,
    epoch: Instant,
    transport: Option<Transport>,
    screens: HashMap<Uuid, Arc<Screen>>,
    /// Requests whose failure ends a session.
    pending: HashMap<RequestId, Uuid>,
    /// The sessions the daemon held when the UI connected at launch.
    held: HashMap<Uuid, SessionInfo>,
    state: LinkState,
}

struct Transport {
    /// To the writer thread.
    tx: mpsc::Sender<Vec<u8>>,
    /// Shut down to close the connection.
    stream: UnixStream,
}

impl Core {
    fn now(&self) -> Duration {
        self.epoch.elapsed()
    }

    /// Hands what the client has to send to the writer thread.
    fn flush(&mut self) {
        let mut out = Vec::new();
        while let Some(bytes) = self.client.poll_transmit(self.conn) {
            out.extend_from_slice(&bytes);
        }
        if let (false, Some(transport)) = (out.is_empty(), &self.transport) {
            let _ = transport.tx.send(out);
        }
    }

    fn set_transport(&mut self, stream: &UnixStream) -> io::Result<()> {
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let mut writer = stream.try_clone()?;
        std::thread::Builder::new().name("scryned-write".into()).spawn(move || {
            for bytes in rx {
                if writer.write_all(&bytes).is_err() {
                    let _ = writer.shutdown(Shutdown::Both);
                    break;
                }
            }
        })?;
        self.transport = Some(Transport { tx, stream: stream.try_clone()? });
        Ok(())
    }

    fn drop_transport(&mut self) {
        if let Some(transport) = self.transport.take() {
            let _ = transport.stream.shutdown(Shutdown::Both);
        }
    }

    fn request(&mut self, request: Request) -> Result<RequestId, SendError> {
        let id = self.client.request(self.conn, request)?;
        self.flush();
        Ok(id)
    }
}

/// Who this UI is, as its `hello` says.
fn identity() -> Identity {
    let client = ClientInfo { name: "Scryne".into(), version: env!("CARGO_PKG_VERSION").into() };
    Identity::new(client, client_id(), Role::Ui)
}

/// A UUID kept per UI install, in the state directory.
fn client_id() -> Uuid {
    let file = crate::paths::state_dir().join("client-id");
    if let Some(id) = std::fs::read_to_string(&file).ok().and_then(|text| text.trim().parse().ok()) {
        return id;
    }
    let id = Uuid::new_v4();
    let saved =
        file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, id.to_string()));
    if let Err(err) = saved {
        eprintln!("scryne: cannot keep the client id in {}: {err}", file.display());
    }
    id
}

/// The `scryned` beside this executable, else the one on `PATH`.
pub fn scryned_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("scryned")))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("scryned"))
}

/// Starts the daemon unless one answers, then connects to it.
fn open(socket: &Path, scryned: &Path) -> io::Result<UnixStream> {
    start::ensure_running(socket, scryned)?;
    UnixStream::connect(socket)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Daemon {
    /// Connects to the local daemon of this level, starting it when none
    /// answers, and lists the sessions it holds. Without a daemon the
    /// connection keeps retrying on the client's schedule.
    pub fn launch() -> Self {
        Self::launch_at(socket_path(&runtime_dir(), PROTOCOL.level()), scryned_path(), identity())
    }

    /// [`Self::launch`], on `socket`, starting `scryned` there when none
    /// answers.
    fn launch_at(socket: PathBuf, scryned: PathBuf, identity: Identity) -> Self {
        let mut client = Client::new(identity);
        let conn = client.connect();
        let core = Core {
            client,
            conn,
            epoch: Instant::now(),
            transport: None,
            screens: HashMap::new(),
            pending: HashMap::new(),
            held: HashMap::new(),
            state: LinkState::Disconnected("connecting".into()),
        };
        let inner = Arc::new(Inner { core: Mutex::new(core), socket, scryned, watchers: Mutex::new(Vec::new()) });
        let reader = inner.connect_at_launch();
        let weak = Arc::downgrade(&inner);
        let driver = std::thread::Builder::new().name("scryned-read".into()).spawn(move || drive(&weak, reader));
        if let Err(err) = driver {
            eprintln!("scryne: cannot start the scryned connection's thread: {err}");
        }
        Self { inner }
    }

    fn core(&self) -> MutexGuard<'_, Core> {
        self.inner.core()
    }

    /// The connection's state.
    pub fn state(&self) -> LinkState {
        self.core().state.clone()
    }

    /// A channel told whenever [`Self::state`] changes.
    pub fn watch(&self) -> async_channel::Receiver<()> {
        let (tx, rx) = async_channel::unbounded();
        lock(&self.inner.watchers).push(tx);
        rx
    }

    /// The daemon held `session_id` when the UI connected at launch.
    pub fn held(&self, session_id: &Uuid) -> Option<SessionInfo> {
        self.core().held.get(session_id).cloned()
    }

    /// Starts a session and attaches to it as its controller.
    pub fn create(&self, create: SessionCreate, screen: Arc<Screen>) -> Result<(), SendError> {
        let session_id = create.session_id;
        let mut core = self.core();
        let created = core.request(Request::SessionCreate(create))?;
        core.pending.insert(created, session_id);
        self.attach_locked(&mut core, session_id, screen)
    }

    /// Attaches as controller to a session the daemon holds.
    pub fn attach(&self, session_id: Uuid, screen: Arc<Screen>) -> Result<(), SendError> {
        let mut core = self.core();
        core.held.remove(&session_id);
        self.attach_locked(&mut core, session_id, screen)
    }

    fn attach_locked(&self, core: &mut Core, session_id: Uuid, screen: Arc<Screen>) -> Result<(), SendError> {
        let attach = core.request(Request::SessionAttach { session_id, mode: AttachMode::Control })?;
        core.pending.insert(attach, session_id);
        core.screens.insert(session_id, screen);
        Ok(())
    }

    /// Terminal input. Before the first checkpoint it waits for it; it is
    /// never kept across a lost connection (R5.6).
    pub fn input(&self, session_id: Uuid, bytes: &[u8]) -> Result<(), SendError> {
        let mut core = self.core();
        let conn = core.conn;
        match core.client.input(conn, session_id, bytes) {
            Ok(()) => {
                core.flush();
                Ok(())
            }
            Err(SendError::NotAttached | SendError::NotController) => {
                let screen = core.screens.get(&session_id).ok_or(SendError::NotAttached)?;
                match lock(&screen.pending).as_mut() {
                    Some(pending) => {
                        pending.extend_from_slice(bytes);
                        Ok(())
                    }
                    None => Err(SendError::NotController),
                }
            }
            Err(error) => Err(error),
        }
    }

    pub fn is_controller(&self, session_id: Uuid) -> bool {
        let core = self.core();
        core.client.is_controller(core.conn, session_id)
    }

    /// Attaches again as controller, after a newer attach took the
    /// session, and sends `input` once it is back.
    pub fn take_control(&self, session_id: Uuid, input: &[u8]) -> Result<(), SendError> {
        let mut core = self.core();
        let conn = core.conn;
        let stream = core.client.stream(conn, session_id).ok_or(SendError::NotAttached)?;
        let screen = core.screens.get(&session_id).cloned().ok_or(SendError::NotAttached)?;
        core.request(Request::SessionDetach { stream })?;
        *lock(&screen.pending) = Some(input.to_vec());
        self.attach_locked(&mut core, session_id, screen)
    }

    /// A request about a session whose reply needs no handling.
    pub fn send(&self, request: Request) -> Result<(), SendError> {
        self.core().request(request).map(|_| ())
    }

    pub fn resize(&self, session_id: Uuid, size: Size) -> Result<(), SendError> {
        self.send(Request::SessionResize { session_id, size })
    }

    pub fn status(&self, session_id: Uuid, action: StatusAction) -> Result<(), SendError> {
        self.send(Request::SessionStatus { session_id, action })
    }

    /// The UI no longer shows the session: detach, leaving it running.
    pub fn forget(&self, session_id: Uuid) {
        let mut core = self.core();
        core.screens.remove(&session_id);
        let conn = core.conn;
        if let Some(stream) = core.client.stream(conn, session_id) {
            let _ = core.request(Request::SessionDetach { stream });
        }
    }

    /// Closes the connection, as a lost one; it reconnects on the client's
    /// schedule. For the trial's Disconnected and reconnect checks.
    pub fn drop_connection(&self) {
        self.core().drop_transport();
    }

    /// The other levels' daemons in the runtime directory that refuse this
    /// UI, with R3.5's message for each (R9.5).
    pub fn refusals() -> Vec<Refusal> {
        let dir = runtime_dir();
        let mut sockets: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|entries| entries.filter_map(|entry| Some(entry.ok()?.path())).collect())
            .unwrap_or_default();
        sockets.sort();
        let identity = identity();
        let mut refusals = Vec::new();
        for socket in sockets {
            let level = socket.file_name().and_then(|name| Level::from_socket_name(&name.to_string_lossy()));
            if !level.is_some_and(|level| level != PROTOCOL.level()) {
                continue;
            }
            if let Ok(Handshake::Refused(_, refuse)) = Link::handshake_local(&socket, identity.clone(), PROBE_WAIT) {
                let message = scryne_client::refusal_message(
                    &identity.client,
                    PROTOCOL,
                    &refuse,
                    &scryned_path().display().to_string(),
                );
                refusals.push(Refusal { socket, refuse: *refuse, message });
            }
        }
        refusals
    }
}

/// Sends `daemon.retire` to the daemon of another level on `socket`.
/// Returns how many sessions it keeps running.
pub fn retire(socket: &Path) -> Result<u32, String> {
    match Link::handshake_local(socket, identity(), PROBE_WAIT).map_err(|err| err.to_string())? {
        Handshake::Refused(mut link, _) => match link.request(Request::DaemonRetire {}, PROBE_WAIT) {
            Ok(Reply::Retired { sessions }) => Ok(sessions),
            Ok(_) => Err("daemon.retire gave another reply".into()),
            Err(err) => Err(err.to_string()),
        },
        Handshake::Welcomed(_) => Err("it speaks this protocol level now".into()),
    }
}

/// Stops the daemon of another level on `socket` (R7.3): its connection
/// takes only `daemon.retire`, so each listed session's process group is
/// hung up, then killed after 3 s, and the retired daemon exits after the
/// last one ends.
pub fn stop_other(socket: &Path, sessions: &[SessionSummary]) -> Result<(), String> {
    retire(socket)?;
    let pids: Vec<u32> = sessions.iter().map(|session| session.pid).collect();
    for pid in &pids {
        crate::platform::signal_group(*pid, crate::platform::Signal::HangUp);
    }
    std::thread::spawn(move || {
        std::thread::sleep(KILL_AFTER);
        for pid in pids {
            crate::platform::signal_group(pid, crate::platform::Signal::Kill);
        }
    });
    Ok(())
}

impl Inner {
    fn core(&self) -> MutexGuard<'_, Core> {
        lock(&self.core)
    }

    fn state_changed(&self) {
        lock(&self.watchers).retain(|watcher| watcher.try_send(()).is_ok() || !watcher.is_closed());
    }

    /// Opens the connection, waits for `welcome`, and lists the sessions.
    /// Returns the socket for the driver to read.
    fn connect_at_launch(&self) -> Option<UnixStream> {
        let deadline = Instant::now() + LAUNCH_WAIT;
        let opened = open(&self.socket, &self.scryned).and_then(|stream| {
            self.core().set_transport(&stream)?;
            Ok(stream)
        });
        let mut reader = match opened {
            Ok(stream) => Some(stream),
            Err(err) => {
                eprintln!("scryne: cannot reach scryned at {}: {err}", self.socket.display());
                let mut core = self.core();
                let (conn, now) = (core.conn, core.now());
                core.client.closed(conn, now);
                None
            }
        };
        self.core().flush();
        let mut list = None;
        let mut buf = vec![0u8; READ_CHUNK];
        while reader.is_some() && Instant::now() < deadline {
            for event in self.step(&mut reader, &mut buf, deadline.saturating_duration_since(Instant::now())) {
                match event {
                    Event::Connected { welcome, .. } => {
                        let mut core = self.core();
                        core.state = LinkState::Connected(Box::new(welcome));
                        list = core.request(Request::SessionList {}).ok();
                    }
                    Event::Reply { id, result: Ok(Reply::Sessions(sessions)), .. } if Some(id) == list => {
                        self.core().held = sessions.into_iter().map(|info| (info.session_id, info)).collect();
                        return reader;
                    }
                    Event::Reply { id, result: Err(error), .. } if Some(id) == list => {
                        eprintln!("scryne: scryned did not list its sessions: {}", error.message);
                        return reader;
                    }
                    Event::Refused { refuse, .. } => {
                        eprintln!("scryne: scryned refused: {}", refuse.message);
                        return reader;
                    }
                    other => self.handle(other, &mut reader),
                }
            }
        }
        if reader.is_some() && list.is_none() {
            eprintln!("scryne: scryned did not answer within {} s", LAUNCH_WAIT.as_secs());
        }
        reader
    }

    /// Waits at most `wait` for the socket, reads what it has, runs the
    /// client's timers, and returns the events.
    fn step(&self, reader: &mut Option<UnixStream>, buf: &mut [u8], wait: Duration) -> Vec<Event> {
        let readable = if let Some(stream) = reader {
            poll_readable(stream, wait)
        } else {
            std::thread::sleep(wait);
            false
        };
        let read = match (readable, reader.as_mut()) {
            (true, Some(stream)) => match stream.read(buf) {
                Ok(0) => Err(()),
                Ok(n) => Ok(n),
                Err(err) if matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => Ok(0),
                Err(_) => Err(()),
            },
            _ => Ok(0),
        };
        let mut core = self.core();
        let (conn, now) = (core.conn, core.now());
        match read {
            Ok(0) => {}
            Ok(n) => core.client.receive(conn, &buf[..n], now),
            Err(()) => {
                *reader = None;
                core.drop_transport();
                core.client.closed(conn, now);
            }
        }
        core.client.tick(now);
        let mut events = Vec::new();
        while let Some(event) = core.client.poll_event() {
            events.push(event);
        }
        core.flush();
        events
    }

    /// How long the driver may wait: until the client's next timer or a
    /// screen's synchronized update times out, and never long.
    fn wait(&self) -> Duration {
        let core = self.core();
        let client = core.client.next_deadline().map(|due| due.saturating_sub(core.now()));
        let now = Instant::now();
        let sync = core.screens.values().filter_map(|screen| screen.sync_deadline()).min();
        let sync = sync.map(|deadline| deadline.saturating_duration_since(now));
        [Some(MAX_WAIT), client, sync].into_iter().flatten().min().unwrap_or(MAX_WAIT).max(Duration::from_millis(1))
    }

    fn screen(&self, session_id: Uuid) -> Option<Arc<Screen>> {
        self.core().screens.get(&session_id).cloned()
    }

    fn handle(&self, event: Event, reader: &mut Option<UnixStream>) {
        match event {
            Event::Output { session_id, bytes, .. } => {
                if let Some(screen) = self.screen(session_id) {
                    screen.feed(&bytes);
                    if screen.is_rebuilding() {
                        self.attached_once_rebuilt(session_id, &screen);
                    }
                }
            }
            Event::Checkpoint { session_id, size, .. } => {
                if let Some(screen) = self.screen(session_id) {
                    screen.reset(size);
                    self.attached_once_rebuilt(session_id, &screen);
                }
            }
            Event::Session { event, .. } => match event {
                DaemonEvent::SessionChanged(changed) => {
                    if let Some(screen) = self.screen(changed.session_id) {
                        screen.notify(Notice::Changed(Box::new(changed)));
                    }
                }
                DaemonEvent::SessionCreated(info) => {
                    if let Some(screen) = self.screen(info.session_id) {
                        screen.notify(Notice::Info(Box::new(info)));
                    }
                }
                DaemonEvent::SessionRemoved { .. } | DaemonEvent::SessionCheckpoint(_) => {}
            },
            Event::ControlLost { session_id, .. } => {
                if let Some(screen) = self.screen(session_id) {
                    screen.notify(Notice::ControlLost);
                }
            }
            Event::Detached { session_id, error, .. } => {
                if let Some(screen) = self.screen(session_id) {
                    screen.notify(Notice::Ended(format!("scryned no longer has this session ({})", error.message)));
                }
            }
            Event::Reply { id, result, .. } => {
                let Some(session_id) = self.core().pending.remove(&id) else { return };
                let Some(screen) = self.screen(session_id) else { return };
                match result {
                    Ok(Reply::Session(info)) => screen.notify(Notice::Info(info)),
                    // A lost connection reattaches the session once back.
                    Err(error) if error.code != DISCONNECTED => screen.notify(Notice::Ended(error.message)),
                    _ => {}
                }
            }
            Event::Connected { welcome, .. } => {
                self.core().state = LinkState::Connected(Box::new(welcome));
                self.state_changed();
            }
            Event::Disconnected { reason, .. } => {
                *reader = None;
                let screens: Vec<Arc<Screen>> = {
                    let mut core = self.core();
                    core.drop_transport();
                    core.pending.clear();
                    core.state = LinkState::Disconnected(reason);
                    core.screens.values().cloned().collect()
                };
                for screen in screens {
                    screen.notify(Notice::Disconnected);
                }
                self.state_changed();
            }
            Event::ReconnectDue { conn } => {
                let opened = open(&self.socket, &self.scryned);
                let mut core = self.core();
                if core.client.reconnect(conn).is_err() {
                    return;
                }
                let now = core.now();
                match opened.and_then(|stream| core.set_transport(&stream).map(|()| stream)) {
                    Ok(stream) => {
                        *reader = Some(stream);
                        core.flush();
                    }
                    Err(err) => {
                        eprintln!("scryne: cannot reach scryned at {}: {err}", self.socket.display());
                        core.client.closed(conn, now);
                    }
                }
            }
            Event::Refused { refuse, .. } => {
                self.core().state = LinkState::Disconnected(refuse.message);
                self.state_changed();
            }
            Event::Duplicate { .. } => {}
        }
    }

    /// Once the checkpoint has all arrived: tell the session, and send what
    /// was typed before the first one.
    fn attached_once_rebuilt(&self, session_id: Uuid, screen: &Screen) {
        let mut core = self.core();
        let conn = core.conn;
        if core.client.is_rebuilding(conn, session_id) {
            return;
        }
        let Some(size) = screen.rebuilt() else { return };
        let pending = lock(&screen.pending).take().filter(|pending| !pending.is_empty());
        if let Some(pending) = pending
            && core.client.input(conn, session_id, &pending).is_ok()
        {
            core.flush();
        }
        drop(core);
        screen.notify(Notice::Attached { size });
    }

    fn flush_syncs(&self) {
        let screens: Vec<Arc<Screen>> = self.core().screens.values().cloned().collect();
        let now = Instant::now();
        for screen in screens {
            screen.flush_sync(now);
        }
    }
}

/// The driver thread: reads, times and dispatches until the app drops the
/// connection.
fn drive(weak: &Weak<Inner>, mut reader: Option<UnixStream>) {
    let mut buf = vec![0u8; READ_CHUNK];
    loop {
        let Some(inner) = weak.upgrade() else { return };
        let wait = inner.wait();
        for event in inner.step(&mut reader, &mut buf, wait) {
            inner.handle(event, &mut reader);
        }
        inner.flush_syncs();
    }
}

/// Whether `stream` has something to read within `wait`.
fn poll_readable(stream: &UnixStream, wait: Duration) -> bool {
    let mut fds = [libc::pollfd { fd: stream.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
    let millis = libc::c_int::try_from(wait.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: fds is valid for one entry for the call.
    let ready = unsafe { libc::poll(fds.as_mut_ptr(), 1, millis) };
    ready > 0 && fds[0].revents != 0
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use scryne_client::Identity;
    use scryne_protocol::{ClientInfo, Role, SessionCreate, Size};
    use uuid::Uuid;

    use super::{Daemon, LinkState, Notice, Screen};
    use crate::sessions::terminal::{GridSize, Listener, SessionEvent};

    const WAIT: Duration = Duration::from_secs(10);

    /// A scryned in its own temporary directory, served in this process;
    /// dropping it ends its sessions and removes the directory.
    struct Served {
        socket: std::path::PathBuf,
        daemon: std::sync::Arc<scryned::Daemon>,
        dir: std::path::PathBuf,
    }

    impl Drop for Served {
        fn drop(&mut self) {
            self.daemon.stop();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn serve(name: &str) -> Served {
        let dir = std::env::temp_dir().join(format!("scryne-daemon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let config = scryned::Config::new(dir.join("run"), dir.join("state"));
        let socket = config.socket();
        let daemon = scryned::Daemon::new(config).unwrap();
        let listener = daemon.bind().unwrap();
        let serving = daemon.clone();
        std::thread::spawn(move || serving.serve(&listener));
        Served { socket, daemon, dir }
    }

    fn connect(socket: std::path::PathBuf) -> Daemon {
        let identity = Identity::new(ClientInfo { name: "test".into(), version: "0".into() }, Uuid::new_v4(), Role::Ui);
        // No scryned is started: the in-process one answers.
        Daemon::launch_at(socket, "/nonexistent/scryned".into(), identity)
    }

    /// A screen, and the notices that reach its session.
    fn screen() -> (std::sync::Arc<Screen>, async_channel::Receiver<SessionEvent>) {
        let (tx, rx) = async_channel::unbounded();
        (Screen::new(Listener::new(tx), GridSize { cols: 80, rows: 24 }), rx)
    }

    fn text(screen: &Screen) -> String {
        use alacritty_terminal::{
            grid::Dimensions as _,
            index::{Column, Line, Point},
        };
        let term = screen.term().lock();
        let end = Point::new(
            Line(i32::try_from(term.screen_lines()).expect("a test screen's lines fit") - 1),
            Column(term.columns() - 1),
        );
        term.bounds_to_string(Point::new(Line(0), Column(0)), end)
    }

    /// Waits for a notice `want` accepts, dropping the others.
    fn notice(rx: &async_channel::Receiver<SessionEvent>, want: impl Fn(&Notice) -> bool) -> bool {
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            match rx.try_recv() {
                Ok(SessionEvent::Daemon(notice)) if want(&notice) => return true,
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        false
    }

    fn until(what: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + WAIT;
        while !what() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    fn cat(session_id: Uuid) -> SessionCreate {
        SessionCreate {
            session_id,
            argv: vec!["cat".into()],
            cwd: None,
            env: std::collections::BTreeMap::new(),
            size: Size { cols: 80, rows: 24 },
            watch: Vec::new(),
            setup: scryne_protocol::Setup::default(),
            meta: scryne_protocol::Meta::new(),
        }
    }

    #[test]
    fn input_typed_before_the_first_checkpoint_is_sent_once_attached() {
        let scryned = serve("early");
        let daemon = connect(scryned.socket.clone());
        assert!(matches!(daemon.state(), LinkState::Connected(_)));
        let (screen, rx) = screen();
        let session_id = Uuid::new_v4();
        daemon.create(cat(session_id), screen.clone()).unwrap();
        daemon.input(session_id, b"early\r").unwrap();
        assert!(notice(&rx, |notice| matches!(notice, Notice::Attached { .. })));
        assert!(until(|| text(&screen).contains("early")), "{}", text(&screen));
        assert!(daemon.is_controller(session_id));
    }

    #[test]
    fn a_lost_connection_reattaches_and_never_resends_input() {
        let scryned = serve("lost");
        let daemon = connect(scryned.socket.clone());
        let (screen, rx) = screen();
        let session_id = Uuid::new_v4();
        daemon.create(cat(session_id), screen.clone()).unwrap();
        assert!(notice(&rx, |notice| matches!(notice, Notice::Attached { .. })));
        daemon.input(session_id, b"one\r").unwrap();
        assert!(until(|| text(&screen).contains("one")));

        daemon.drop_connection();
        assert!(notice(&rx, |notice| matches!(notice, Notice::Disconnected)));
        assert!(matches!(daemon.state(), LinkState::Disconnected(_)));
        assert!(daemon.input(session_id, b"lost\r").is_err(), "no input while disconnected");
        assert!(text(&screen).contains("one"), "the last screen stays");

        assert!(notice(&rx, |notice| matches!(notice, Notice::Attached { .. })), "reattached");
        assert!(matches!(daemon.state(), LinkState::Connected(_)));
        daemon.input(session_id, b"two\r").unwrap();
        assert!(until(|| text(&screen).contains("two")));
        let shown = text(&screen);
        assert!(shown.contains("one") && !shown.contains("lost"), "{shown}");

        // A second UI sees the session the daemon holds.
        let other = connect(scryned.socket.clone());
        assert!(other.held(&session_id).is_some());
    }

    #[test]
    fn a_session_that_cannot_start_ends() {
        let scryned = serve("ends");
        let daemon = connect(scryned.socket.clone());
        let (screen, rx) = screen();
        let mut create = cat(Uuid::new_v4());
        create.argv = vec!["/nonexistent/program".into()];
        daemon.create(create, screen).unwrap();
        assert!(notice(&rx, |notice| matches!(notice, Notice::Ended(_))));
    }
}
