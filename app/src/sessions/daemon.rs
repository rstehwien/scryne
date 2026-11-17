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
use scryne_client::{Client, ConnId, DISCONNECTED, Event, Identity, SendError};
use scryne_protocol::{
    AttachMode, CHANGED, ClientInfo, DaemonEvent, Level, PROTOCOL, Refuse, Reply, Request, RequestId, Role,
    SessionChanged, SessionCreate, SessionInfo, SessionSummary, Size, StatusAction, Welcome,
};
use scryne_transport::{Handshake, Link, LinkError, launch as start, runtime_dir, socket_path};
use uuid::Uuid;

use super::terminal::{GridSize, Listener, SessionEvent, SessionTerm};

/// How long launch waits for the daemon to start, welcome and list.
const LAUNCH_WAIT: Duration = Duration::from_secs(10);
/// How long a socket of another level gets to answer at launch.
const PROBE_WAIT: Duration = Duration::from_secs(2);
/// The longest the driver sleeps without checking whether the app is gone.
const MAX_WAIT: Duration = Duration::from_millis(250);
const READ_CHUNK: usize = 64 * 1024;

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
    /// `None` once attached. A lost connection clears it, so input is never
    /// kept across one (R5.6).
    pending: Mutex<Option<Vec<u8>>>,
}

struct Parse {
    processor: Processor,
    /// The size of the checkpoint rebuilding the screen, until all its
    /// bytes have been fed.
    rebuilding: Option<Size>,
    /// The checkpoint's bytes not yet fed.
    checkpoint_left: u64,
}

impl Screen {
    pub fn new(listener: Listener, size: GridSize) -> Arc<Self> {
        let term = SessionTerm::new(term_config(), &size, listener.clone());
        Arc::new(Self {
            term: Arc::new(FairMutex::new(term)),
            parse: Mutex::new(Parse { processor: Processor::new(), rebuilding: None, checkpoint_left: 0 }),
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
        let fed = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        parse.checkpoint_left = parse.checkpoint_left.saturating_sub(fed);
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

    /// A fresh screen of `size`, for a checkpoint of `length` bytes to
    /// rebuild.
    fn reset(&self, size: Size, length: u64) {
        let grid = GridSize { cols: usize::from(size.cols), rows: usize::from(size.rows) };
        let mut parse = lock(&self.parse);
        *parse = Parse { processor: Processor::new(), rebuilding: Some(size), checkpoint_left: length };
        *self.term.lock() = SessionTerm::new(term_config(), &grid, self.listener.clone());
    }

    /// The checkpoint has all been fed to the screen: its size, the first
    /// time this is called after it.
    fn rebuilt(&self) -> Option<Size> {
        let mut parse = lock(&self.parse);
        if parse.checkpoint_left > 0 {
            return None;
        }
        parse.rebuilding.take()
    }

    /// Drops input held for the first checkpoint.
    fn drop_pending(&self) {
        if let Some(pending) = lock(&self.pending).as_mut() {
            pending.clear();
        }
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
    /// `session.end` requests awaiting their reply.
    ends: HashMap<RequestId, Uuid>,
    /// Sessions whose end was lost with the connection, ended again once
    /// it is back.
    ending: Vec<Uuid>,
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

    fn end(&mut self, session_id: Uuid) -> Result<(), SendError> {
        let id = self.request(Request::SessionEnd { session_id })?;
        self.ends.insert(id, session_id);
        Ok(())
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
            ends: HashMap::new(),
            ending: Vec::new(),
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

    /// The socket of the daemon this UI runs its sessions on.
    pub fn socket(&self) -> &Path {
        &self.inner.socket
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
    /// While input is held, later input joins it, so that none overtakes it.
    pub fn input(&self, session_id: Uuid, bytes: &[u8]) -> Result<(), SendError> {
        let mut core = self.core();
        let conn = core.conn;
        if core.client.welcome(conn).is_none() {
            return Err(SendError::NotConnected);
        }
        let screen = core.screens.get(&session_id).cloned();
        if let Some(screen) = &screen
            && let Some(pending) = lock(&screen.pending).as_mut()
        {
            pending.extend_from_slice(bytes);
            return Ok(());
        }
        match core.client.input(conn, session_id, bytes) {
            Ok(()) => {
                core.flush();
                Ok(())
            }
            Err(SendError::NotAttached) if screen.is_some() => Err(SendError::NotController),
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

    /// Ends the session: hang up, then kill (R4.2). An end lost with the
    /// connection is sent again once it is back.
    pub fn end(&self, session_id: Uuid) -> Result<(), SendError> {
        self.core().end(session_id)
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

    /// The UI no longer shows the session: detach, leaving it running. In
    /// any state of the connection, the session is never reattached.
    pub fn forget(&self, session_id: Uuid) {
        let mut core = self.core();
        core.screens.remove(&session_id);
        let conn = core.conn;
        core.client.forget(conn, session_id);
        core.flush();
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
        let client = identity().client;
        let mut refusals = Vec::new();
        for socket in sockets {
            let level = socket.file_name().and_then(|name| Level::from_socket_name(&name.to_string_lossy()));
            if !level.is_some_and(|level| level != PROTOCOL.level()) {
                continue;
            }
            if let Ok(Handshake::Refused(_, refuse)) = handshake(&socket) {
                let message =
                    scryne_client::refusal_message(&client, PROTOCOL, &refuse, &scryned_path().display().to_string());
                refusals.push(Refusal { socket, refuse: *refuse, message });
            }
        }
        refusals
    }
}

/// Sends `daemon.retire` to the daemon of another level on `socket`.
/// Returns how many sessions it keeps running.
pub fn retire(socket: &Path) -> Result<u32, String> {
    match handshake(socket)? {
        Handshake::Refused(mut link, _) => match link.request(Request::DaemonRetire {}, PROBE_WAIT) {
            Ok(Reply::Retired { sessions }) => Ok(sessions),
            Ok(_) => Err("daemon.retire gave another reply".into()),
            Err(err) => Err(err.to_string()),
        },
        Handshake::Welcomed(_) => Err("it speaks this protocol level now".into()),
    }
}

/// R7.1's warning, when logging out would end every session: on Linux,
/// without linger, when logind kills a user's processes at logout.
pub fn logout_warning() -> Option<&'static str> {
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    start::logout_warning(uid)
}

/// What **Stop scryned…** ends (R7.3), as the daemon on `socket` lists it
/// now: this level's own, or one of another level that refuses this UI.
#[derive(Clone, Debug)]
pub struct StopPlan {
    pub socket: PathBuf,
    pub host: String,
    pub sessions: Vec<SessionSummary>,
}

/// A fresh connection to the daemon on `socket`, as this UI, for one
/// request: welcomed, or refused by a daemon of another level.
fn handshake(socket: &Path) -> Result<Handshake, String> {
    Link::handshake_local(socket, identity(), PROBE_WAIT).map_err(|err| err.to_string())
}

/// [`handshake`] for `daemon.stop`, which a daemon takes either way, and
/// the daemon's host.
fn stop_link(socket: &Path) -> Result<(Link, String), String> {
    match handshake(socket)? {
        Handshake::Welcomed(link) => {
            let host = link.welcome().workspace.host.clone();
            Ok((link, host))
        }
        Handshake::Refused(link, refuse) => Ok((link, refuse.workspace.host)),
    }
}

/// Asks the daemon on `socket` which sessions stopping it ends.
pub fn stop_plan(socket: &Path) -> Result<StopPlan, String> {
    let (mut link, host) = stop_link(socket)?;
    match link.request(Request::DaemonStop { confirm: false, sessions: None }, PROBE_WAIT) {
        Ok(Reply::Stopping(sessions)) => Ok(StopPlan { socket: socket.to_path_buf(), host, sessions }),
        Ok(_) => Err("daemon.stop gave another reply".into()),
        Err(err) => Err(err.to_string()),
    }
}

/// Stops the daemon `plan` names, ending the sessions it lists. A daemon
/// that has started another session since stops nothing.
pub fn stop(plan: &StopPlan) -> Result<(), String> {
    let (mut link, _) = stop_link(&plan.socket)?;
    let listed = plan.sessions.iter().map(|session| session.session_id).collect();
    match link.request(Request::DaemonStop { confirm: true, sessions: Some(listed) }, PROBE_WAIT) {
        Ok(_) => Ok(()),
        Err(LinkError::Error(error)) if error.code == CHANGED => {
            Err("sessions started since the list; choose Stop scryned… again to see them".into())
        }
        Err(err) => Err(err.to_string()),
    }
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
            Event::Checkpoint { session_id, size, length, .. } => {
                if let Some(screen) = self.screen(session_id) {
                    screen.reset(size, length);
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
                // The client has dropped its attachment; the tab keeps the
                // last screen.
                DaemonEvent::SessionRemoved { session_id } => {
                    if let Some(screen) = self.core().screens.remove(&session_id) {
                        screen.notify(Notice::Ended("scryned ended this session".into()));
                    }
                }
                DaemonEvent::SessionCheckpoint(_) => {}
            },
            Event::Detached { session_id, error, .. } => {
                if let Some(screen) = self.screen(session_id) {
                    screen.notify(Notice::Ended(format!("scryned no longer has this session ({})", error.message)));
                }
            }
            Event::Reply { id, result, .. } => {
                let mut core = self.core();
                if let Some(session_id) = core.ends.remove(&id) {
                    if result.is_err_and(|error| error.code == DISCONNECTED) {
                        core.ending.push(session_id);
                    }
                    return;
                }
                let Some(session_id) = core.pending.remove(&id) else { return };
                drop(core);
                let Some(screen) = self.screen(session_id) else { return };
                match result {
                    Ok(Reply::Session(info)) => screen.notify(Notice::Info(info)),
                    // A lost connection reattaches the session once back.
                    Err(error) if error.code != DISCONNECTED => screen.notify(Notice::Ended(error.message)),
                    _ => {}
                }
            }
            Event::Connected { welcome, .. } => {
                let mut core = self.core();
                core.state = LinkState::Connected(Box::new(welcome));
                for session_id in std::mem::take(&mut core.ending) {
                    if core.end(session_id).is_err() {
                        core.ending.push(session_id);
                    }
                }
                drop(core);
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
                    screen.drop_pending();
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
            // Typing takes control back (`take_control`); one connection
            // never meets a duplicate.
            Event::ControlLost { .. } | Event::Duplicate { .. } => {}
        }
    }

    /// Once the checkpoint has all been fed to the screen: tell the
    /// session, and send what was typed before the first one.
    fn attached_once_rebuilt(&self, session_id: Uuid, screen: &Screen) {
        let mut core = self.core();
        let conn = core.conn;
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
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use scryne_client::Identity;
    use scryne_protocol::{
        Checkpoint, ClientInfo, DaemonEvent, DaemonInfo, Decoder, Encode as _, Frame, PREAMBLE, PROTOCOL, Received,
        Reply, Request, Role, SessionCreate, SessionInfo, Size, StatusSnapshot, ToClient, ToDaemon, Welcome,
        WorkspaceInfo,
    };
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
        serving: std::thread::JoinHandle<std::io::Result<()>>,
    }

    impl Drop for Served {
        fn drop(&mut self) {
            self.daemon.stop();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn serve(name: &str) -> Served {
        serve_at(name, scryne_protocol::PROTOCOL)
    }

    /// [`serve`], speaking `protocol`.
    fn serve_at(name: &str, protocol: scryne_protocol::ProtocolVersion) -> Served {
        let dir = std::env::temp_dir().join(format!("scryne-daemon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut config = scryned::Config::new(dir.join("run"), dir.join("state"));
        config.protocol = protocol;
        let socket = config.socket();
        let daemon = scryned::Daemon::new(config).unwrap();
        let listener = daemon.bind().unwrap();
        let served = daemon.clone();
        let serving = std::thread::spawn(move || served.serve(&listener));
        Served { socket, daemon, dir, serving }
    }

    /// A daemon the test plays by hand, on a socket in its own temporary
    /// directory, so that what arrives in one read is the test's choice.
    struct Fake {
        listener: UnixListener,
        dir: PathBuf,
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// The fake daemon's end of one connection.
    struct Peer {
        stream: UnixStream,
        decoder: Decoder,
    }

    const STREAM: u32 = 5;

    impl Fake {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("scryne-fake-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let listener = UnixListener::bind(dir.join("scryned.sock")).unwrap();
            Self { listener, dir }
        }

        fn socket(&self) -> PathBuf {
            self.dir.join("scryned.sock")
        }

        /// The next connection that says `hello`, welcomed; the UI's checks
        /// that a daemon answers connect and close, and are skipped.
        fn accept(&self) -> Peer {
            loop {
                let (stream, _) = self.listener.accept().unwrap();
                stream.set_read_timeout(Some(WAIT)).unwrap();
                let mut peer = Peer { stream, decoder: Decoder::new() };
                if let Some(Frame::Control(_)) = peer.frame() {
                    let welcome = Welcome {
                        daemon: DaemonInfo { version: "0".into(), build: "fake".into(), protocol: PROTOCOL },
                        protocol: PROTOCOL,
                        workspace: WorkspaceInfo {
                            id: Uuid::from_u128(7),
                            host: "fake".into(),
                            user: "me".into(),
                            os: "linux".into(),
                            arch: "x86_64".into(),
                        },
                        capabilities: Vec::new(),
                    };
                    let mut bytes = PREAMBLE.to_vec();
                    bytes.extend(ToClient::Welcome(welcome).frame().unwrap());
                    peer.write(&bytes);
                    return peer;
                }
            }
        }

        /// [`Self::accept`], then the launch's `session.list`, answered with
        /// `sessions`.
        fn launch(&self, sessions: Vec<SessionInfo>) -> Peer {
            let mut peer = self.accept();
            let (id, request) = peer.request();
            assert_eq!(request, Request::SessionList {});
            peer.write(&reply(id, &Reply::Sessions(sessions)));
            peer
        }
    }

    impl Peer {
        /// The next frame; `None` once the UI closes the connection.
        fn frame(&mut self) -> Option<Frame> {
            loop {
                if let Some(frame) = self.decoder.next_frame().unwrap() {
                    return Some(frame);
                }
                let mut buf = vec![0u8; 65536];
                match self.stream.read(&mut buf) {
                    Ok(0) | Err(_) => return None,
                    Ok(n) => self.decoder.push(&buf[..n]),
                }
            }
        }

        /// The next request, skipping data frames.
        fn request(&mut self) -> (u64, Request) {
            loop {
                match self.frame().expect("the UI closed the connection") {
                    Frame::Control(map) => match ToDaemon::decode(map).unwrap() {
                        Received::Message(ToDaemon::Request { id, request }) => return (id, request),
                        other => panic!("the UI sent {other:?}"),
                    },
                    Frame::Data { .. } => {}
                }
            }
        }

        /// The next input, skipping control frames.
        fn input(&mut self) -> Vec<u8> {
            loop {
                if let Frame::Data { payload, .. } = self.frame().expect("the UI closed the connection") {
                    return payload;
                }
            }
        }

        /// One write, so the UI reads it all at once.
        fn write(&mut self, bytes: &[u8]) {
            self.stream.write_all(bytes).unwrap();
        }

        /// Answers the next request, an attach, with [`STREAM`] and a
        /// checkpoint of `screen`, all in one write.
        fn attach_with(&mut self, session_id: Uuid, screen: &[u8]) {
            let (id, request) = self.request();
            assert!(matches!(request, Request::SessionAttach { session_id: got, .. } if got == session_id));
            let mut bytes = reply(id, &Reply::Attached { stream: STREAM });
            let checkpoint = Checkpoint {
                session_id,
                stream: STREAM,
                offset: 0,
                length: u64::try_from(screen.len()).unwrap(),
                size: Size { cols: 80, rows: 24 },
            };
            bytes.extend(ToClient::Event(DaemonEvent::SessionCheckpoint(checkpoint)).frame().unwrap());
            if !screen.is_empty() {
                bytes.extend(scryne_protocol::envelope::encode_data(STREAM, screen).unwrap());
            }
            self.write(&bytes);
        }

        /// Closes the connection, as a lost one.
        fn close(self) {
            let _ = self.stream.shutdown(std::net::Shutdown::Both);
        }
    }

    fn reply(id: u64, reply: &Reply) -> Vec<u8> {
        ToClient::Reply { id, result: Ok(reply.to_result()) }.frame().unwrap()
    }

    /// `session_id` as the fake daemon lists it, controlled by no one.
    fn info(session_id: Uuid) -> SessionInfo {
        SessionInfo {
            session_id,
            argv: vec!["sh".into()],
            cwd: None,
            pid: 1,
            size: Size { cols: 80, rows: 24 },
            status: StatusSnapshot {
                state: scryne_protocol::Status::Idle,
                source: scryne_protocol::Source::Inferred,
                msg: None,
                app: None,
                agent: false,
                unread: false,
                title: None,
                age_ms: 0,
            },
            exit: None,
            meta: scryne_protocol::Meta::new(),
            controller: None,
        }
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

    /// The notices up to the first `want` accepts, with each output wakeup
    /// as `None`.
    fn notices_until(
        rx: &async_channel::Receiver<SessionEvent>,
        want: impl Fn(&Notice) -> bool,
    ) -> Vec<Option<Notice>> {
        let deadline = Instant::now() + WAIT;
        let mut seen = Vec::new();
        while Instant::now() < deadline {
            match rx.try_recv() {
                Ok(SessionEvent::Daemon(notice)) => {
                    let done = want(&notice);
                    seen.push(Some(notice));
                    if done {
                        return seen;
                    }
                }
                Ok(SessionEvent::Wakeup) => seen.push(None),
                Ok(SessionEvent::Term(_)) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        panic!("no such notice");
    }

    #[test]
    fn a_screen_is_rebuilt_only_once_its_whole_checkpoint_is_fed() {
        let fake = Fake::new("rebuilt");
        let session_id = Uuid::new_v4();
        let launched = std::thread::scope(|scope| {
            let peer = scope.spawn(|| fake.launch(vec![info(session_id)]));
            let daemon = connect(fake.socket());
            (daemon, peer.join().unwrap())
        });
        let (daemon, mut peer) = launched;
        let (screen, rx) = screen();
        daemon.attach(session_id, screen.clone()).unwrap();
        // Reply, checkpoint and its bytes in one read: the client has
        // decoded the whole checkpoint before the screen is fed any of it.
        peer.attach_with(session_id, b"CHECKPOINT");
        let seen = notices_until(&rx, |notice| matches!(notice, Notice::Attached { .. }));
        assert!(matches!(seen[..], [None, Some(Notice::Attached { .. })]), "fed before attached");
        assert!(text(&screen).contains("CHECKPOINT"));
        assert!(screen.resize(GridSize { cols: 100, rows: 30 }), "a rebuilt screen resizes");
    }

    #[test]
    fn a_screen_refuses_a_resize_until_its_checkpoint_has_all_been_fed() {
        let (screen, _rx) = screen();
        screen.reset(Size { cols: 80, rows: 24 }, 4);
        screen.feed(b"AB");
        assert!(!screen.resize(GridSize { cols: 100, rows: 30 }));
        assert_eq!(screen.rebuilt(), None);
        screen.feed(b"CD");
        assert_eq!(screen.rebuilt(), Some(Size { cols: 80, rows: 24 }));
        assert!(screen.resize(GridSize { cols: 100, rows: 30 }));
    }

    #[test]
    fn input_held_for_the_first_checkpoint_is_dropped_when_the_connection_is_lost() {
        let fake = Fake::new("held");
        let session_id = Uuid::new_v4();
        let (daemon, mut peer) = std::thread::scope(|scope| {
            let peer = scope.spawn(|| fake.launch(vec![info(session_id)]));
            let daemon = connect(fake.socket());
            (daemon, peer.join().unwrap())
        });
        let (screen, rx) = screen();
        daemon.attach(session_id, screen).unwrap();
        let (_, attach) = peer.request();
        assert!(matches!(attach, Request::SessionAttach { .. }));
        daemon.input(session_id, b"early").unwrap();
        peer.close();
        assert!(notice(&rx, |notice| matches!(notice, Notice::Disconnected)));

        let mut peer = fake.accept();
        let (id, list) = peer.request();
        assert_eq!(list, Request::SessionList {});
        peer.write(&reply(id, &Reply::Sessions(vec![info(session_id)])));
        peer.attach_with(session_id, b"");
        assert!(notice(&rx, |notice| matches!(notice, Notice::Attached { .. })));
        daemon.input(session_id, b"after").unwrap();
        assert_eq!(peer.input(), b"after", "nothing held from before the loss is sent");
    }

    #[test]
    fn input_typed_while_held_input_waits_for_the_checkpoint_follows_it() {
        let fake = Fake::new("order");
        let session_id = Uuid::new_v4();
        let (daemon, mut peer) = std::thread::scope(|scope| {
            let peer = scope.spawn(|| fake.launch(vec![info(session_id)]));
            let daemon = connect(fake.socket());
            (daemon, peer.join().unwrap())
        });
        let (screen, _rx) = screen();
        daemon.attach(session_id, screen).unwrap();
        let (id, attach) = peer.request();
        assert!(matches!(attach, Request::SessionAttach { .. }));
        daemon.input(session_id, b"ab").unwrap();
        // The reply and half the checkpoint: the client takes input again
        // before the screen has been rebuilt.
        let mut bytes = reply(id, &Reply::Attached { stream: STREAM });
        let checkpoint =
            Checkpoint { session_id, stream: STREAM, offset: 0, length: 4, size: Size { cols: 80, rows: 24 } };
        bytes.extend(ToClient::Event(DaemonEvent::SessionCheckpoint(checkpoint)).frame().unwrap());
        bytes.extend(scryne_protocol::envelope::encode_data(STREAM, b"XY").unwrap());
        peer.write(&bytes);
        assert!(until(|| daemon.is_controller(session_id)));
        daemon.input(session_id, b"c").unwrap();
        peer.write(&scryne_protocol::envelope::encode_data(STREAM, b"ZW").unwrap());
        let mut got = Vec::new();
        while got.len() < 3 {
            got.extend(peer.input());
        }
        assert_eq!(got, b"abc");
    }

    #[test]
    fn an_end_lost_with_the_connection_is_sent_again_once_reconnected() {
        let fake = Fake::new("end-lost");
        let session_id = Uuid::new_v4();
        let (daemon, peer, rx) = attached(&fake, session_id);
        daemon.end(session_id).unwrap();
        // Lost before the daemon read it.
        peer.close();
        assert!(notice(&rx, |notice| matches!(notice, Notice::Disconnected)));
        let mut peer = fake.accept();
        assert!(until(|| matches!(daemon.state(), LinkState::Connected(_))));
        daemon.send(Request::Ping {}).unwrap();
        let mut ended = false;
        loop {
            match peer.request() {
                (id, Request::SessionList {}) => peer.write(&reply(id, &Reply::Sessions(vec![info(session_id)]))),
                (_, Request::SessionEnd { session_id: got }) => ended = got == session_id,
                (_, Request::Ping {}) => break,
                _ => {}
            }
        }
        assert!(ended, "the end reaches the daemon after the reconnect");
    }

    /// The fake daemon, launched and with `session_id` attached; the
    /// session's notices.
    fn attached(fake: &Fake, session_id: Uuid) -> (Daemon, Peer, async_channel::Receiver<SessionEvent>) {
        let (daemon, mut peer) = std::thread::scope(|scope| {
            let peer = scope.spawn(|| fake.launch(vec![info(session_id)]));
            let daemon = connect(fake.socket());
            (daemon, peer.join().unwrap())
        });
        let (screen, rx) = screen();
        daemon.attach(session_id, screen).unwrap();
        peer.attach_with(session_id, b"A");
        assert!(notice(&rx, |notice| matches!(notice, Notice::Attached { .. })));
        (daemon, peer, rx)
    }

    /// Reconnects to the fake daemon and returns the UI's first request:
    /// a ping the test sends once the UI is connected again, unless the UI
    /// reattached something first.
    fn first_request_after_reconnect(fake: &Fake, daemon: &Daemon) -> Request {
        let mut peer = fake.accept();
        assert!(until(|| matches!(daemon.state(), LinkState::Connected(_))));
        daemon.send(Request::Ping {}).unwrap();
        peer.request().1
    }

    #[test]
    fn a_session_forgotten_while_disconnected_is_not_reattached() {
        let fake = Fake::new("forgotten");
        let session_id = Uuid::new_v4();
        let (daemon, peer, rx) = attached(&fake, session_id);
        peer.close();
        assert!(notice(&rx, |notice| matches!(notice, Notice::Disconnected)));
        daemon.forget(session_id);
        assert_eq!(first_request_after_reconnect(&fake, &daemon), Request::Ping {});
    }

    #[test]
    fn a_removed_session_ends_and_is_not_reattached() {
        let fake = Fake::new("removed");
        let session_id = Uuid::new_v4();
        let (daemon, mut peer, rx) = attached(&fake, session_id);
        peer.write(&ToClient::Event(DaemonEvent::SessionRemoved { session_id }).frame().unwrap());
        assert!(notice(&rx, |notice| matches!(notice, Notice::Ended(_))));
        peer.close();
        assert_eq!(first_request_after_reconnect(&fake, &daemon), Request::Ping {});
    }

    #[test]
    fn stop_lists_afresh_and_ends_only_the_listed_sessions() {
        let scryned = serve("stop");
        let daemon = connect(scryned.socket.clone());
        let (first, _rx) = screen();
        daemon.create(cat(Uuid::new_v4()), first).unwrap();
        assert!(until(|| super::stop_plan(&scryned.socket).is_ok_and(|plan| plan.sessions.len() == 1)));
        let plan = super::stop_plan(&scryned.socket).unwrap();

        let (second, _rx) = screen();
        daemon.create(cat(Uuid::new_v4()), second).unwrap();
        assert!(until(|| super::stop_plan(&scryned.socket).is_ok_and(|plan| plan.sessions.len() == 2)));
        let changed = super::stop(&plan).unwrap_err();
        assert!(changed.contains("started since"), "{changed}");
        assert!(!scryned.serving.is_finished());

        let plan = super::stop_plan(&scryned.socket).unwrap();
        super::stop(&plan).unwrap();
        assert!(until(|| scryned.serving.is_finished()), "the daemon exits");
    }

    #[test]
    fn a_daemon_of_another_level_is_stopped_through_daemon_stop() {
        let level = scryne_protocol::ProtocolVersion::new(0, PROTOCOL.minor + 1);
        let scryned = serve_at("stop-other", level);
        let identity = Identity {
            protocol: level,
            ..Identity::new(ClientInfo { name: "t".into(), version: "0".into() }, Uuid::new_v4(), Role::Cli)
        };
        let mut link = scryne_transport::Link::connect(&scryned.socket, identity, WAIT).unwrap();
        let session_id = Uuid::new_v4();
        let mut create = cat(session_id);
        create.argv = vec!["sleep".into(), "600".into()];
        link.request(Request::SessionCreate(create), WAIT).unwrap();
        drop(link);

        let plan = super::stop_plan(&scryned.socket).unwrap();
        assert_eq!(plan.sessions.iter().map(|s| s.session_id).collect::<Vec<_>>(), [session_id]);
        super::stop(&plan).unwrap();
        assert!(until(|| scryned.serving.is_finished()), "the daemon exits");
    }
}
