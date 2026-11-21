//! The daemon (spec 011 R3–R6): its local socket, the handshake, and the
//! requests each connection makes of its sessions.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use scryne_protocol::{
    CHANGED, ClientInfo, DaemonEvent, DaemonInfo, Decoder, Encode as _, ErrorBody, Frame, INVALID, MAX_META, PREAMBLE,
    PROTOCOL, ProtocolVersion, Received, Refuse, Reply, Request, RequestId, SessionCreate, SessionInfo, SessionSummary,
    TOO_LARGE, ToClient, ToDaemon, UNSUPPORTED, Welcome, WorkspaceInfo, WorkspaceRef, agree_capabilities, meta_fits,
    negotiate,
};
use uuid::Uuid;

use crate::conn::{Conn, Peer};
use crate::log;
use crate::pty;
use crate::session::{CreateError, KILL_AFTER, Owner, Session, Started};

/// The capabilities this daemon offers.
const CAPABILITIES: [&str; 0] = [];
const WORKSPACE_FILE: &str = "workspace-id";
/// A daemon with no sessions and no connections for this long exits.
pub const IDLE_EXIT: Duration = Duration::from_mins(10);
/// How long an exiting daemon waits for its connections to take what is
/// queued for them.
const FLUSH: Duration = Duration::from_secs(2);

pub struct Config {
    pub runtime_dir: PathBuf,
    pub state_dir: PathBuf,
    /// Peers must run as this user.
    pub uid: u32,
    /// The one protocol version this daemon speaks: [`PROTOCOL`] except in
    /// tests of other levels.
    pub protocol: ProtocolVersion,
    pub idle_exit: Duration,
}

impl Config {
    /// A daemon in these directories, for the current user.
    pub fn new(runtime_dir: PathBuf, state_dir: PathBuf) -> Self {
        Self { runtime_dir, state_dir, uid: current_uid(), protocol: PROTOCOL, idle_exit: IDLE_EXIT }
    }

    /// The directories the environment names, for the current user.
    pub fn from_env() -> Self {
        Self::new(scryne_transport::runtime_dir(), scryne_transport::state_dir())
    }

    pub fn socket(&self) -> PathBuf {
        scryne_transport::socket_path(&self.runtime_dir, self.protocol.level())
    }
}

pub fn current_uid() -> u32 {
    // SAFETY: getuid cannot fail.
    unsafe { libc::getuid() }
}

pub struct Daemon {
    config: Config,
    workspace: WorkspaceInfo,
    sessions: Mutex<Sessions>,
    /// Welcomed connections, which every event goes to.
    conns: Mutex<BTreeMap<u64, Arc<Conn>>>,
    next_conn: AtomicU64,
    /// Stream IDs are unique across connections, so one names one attach.
    next_stream: AtomicU32,
    /// Takes no new sessions.
    retired: AtomicBool,
    /// Set under the sessions lock, so a session registers before a stop
    /// ends it or not at all.
    stopping: AtomicBool,
    /// Connections being served, welcomed or not.
    open: Mutex<usize>,
    /// Connection writer threads still running.
    writing: AtomicUsize,
    /// Process groups hung up less than [`KILL_AFTER`] ago, with when: an
    /// exit kills them first, since their kill threads end with it.
    hung_up: Mutex<Vec<(u32, Instant)>>,
    /// Signalled when connections or sessions come and go, or on stop.
    life: Condvar,
}

#[derive(Default)]
struct Sessions {
    live: BTreeMap<Uuid, Arc<Session>>,
    /// IDs whose processes are starting.
    starting: BTreeSet<Uuid>,
}

/// An ID held while its session's process starts, so that one ID makes one
/// session without holding the sessions lock across the start. Dropped
/// unregistered, it frees the ID.
pub struct Reservation<'a> {
    daemon: &'a Daemon,
    /// Taken when the session registers.
    id: Option<Uuid>,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id {
            lock(&self.daemon.sessions).starting.remove(&id);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn retired() -> ErrorBody {
    ErrorBody::new("retired", "this daemon takes no new sessions")
}

fn summaries(sessions: &[Arc<Session>]) -> Vec<SessionSummary> {
    sessions.iter().map(|session| session.summary()).collect()
}

/// At most the first 200 characters of `text`, which may quote what the
/// client sent, so that a message echoing it always fits in a frame.
fn brief(text: &str) -> String {
    text.chars().take(200).collect()
}

impl Daemon {
    /// A daemon for `config`, with the workspace ID its state directory
    /// keeps, made on first use.
    pub fn new(config: Config) -> io::Result<Arc<Self>> {
        let id = workspace_id(&config.state_dir)?;
        let workspace = WorkspaceInfo {
            id,
            host: hostname(),
            user: std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_default(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
        };
        Ok(Arc::new(Self {
            config,
            workspace,
            sessions: Mutex::new(Sessions::default()),
            conns: Mutex::new(BTreeMap::new()),
            next_conn: AtomicU64::new(1),
            next_stream: AtomicU32::new(1),
            retired: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            open: Mutex::new(0),
            writing: AtomicUsize::new(0),
            hung_up: Mutex::new(Vec::new()),
            life: Condvar::new(),
        }))
    }

    pub fn workspace(&self) -> &WorkspaceInfo {
        &self.workspace
    }

    fn info(&self) -> DaemonInfo {
        DaemonInfo {
            version: env!("CARGO_PKG_VERSION").into(),
            build: option_env!("SCRYNE_BUILD").unwrap_or("dev").into(),
            protocol: self.config.protocol,
        }
    }

    /// Makes the runtime directory (0700) and binds the socket (0600). A
    /// socket file nobody answers on is left from a daemon that is gone.
    pub fn bind(&self) -> io::Result<UnixListener> {
        private_dir(&self.config.runtime_dir)?;
        let path = self.config.socket();
        if path.exists() {
            if UnixStream::connect(&path).is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AddrInUse,
                    format!("a daemon answers on {}", path.display()),
                ));
            }
            fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        Ok(listener)
    }

    /// Accepts connections until the daemon is stopped, is idle for
    /// [`Config::idle_exit`], or is retired and its last session and
    /// connection are gone.
    pub fn serve(self: &Arc<Self>, listener: &UnixListener) -> io::Result<()> {
        log!("listening on {}", self.config.socket().display());
        let daemon = self.clone();
        std::thread::Builder::new()
            .name("lifecycle".into())
            .spawn(move || daemon.watch_idle())
            .expect("a thread starts");
        for stream in listener.incoming() {
            if self.stopping.load(Ordering::Acquire) {
                break;
            }
            match stream {
                Ok(stream) => {
                    let daemon = self.clone();
                    std::thread::Builder::new()
                        .name("conn-read".into())
                        .spawn(move || daemon.serve_stream(stream))
                        .expect("a thread starts");
                }
                Err(error) => log!("accept failed: {error}"),
            }
        }
        // The sessions were hung up; wait for them to go.
        let deadline = Instant::now() + KILL_AFTER + Duration::from_secs(2);
        while self.session_count() > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        self.kill_hung_up();
        // What is queued, such as the reply to `daemon.stop`, is written
        // before the process exits, unless a client stopped reading.
        for conn in lock(&self.conns).values() {
            conn.close();
        }
        let deadline = Instant::now() + FLUSH;
        while self.writing.load(Ordering::Acquire) > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = fs::remove_file(self.config.socket());
        log!("stopped");
        Ok(())
    }

    /// Serves one connection until it closes.
    pub fn serve_stream(self: &Arc<Self>, stream: UnixStream) {
        match peer_uid(&stream) {
            Ok(uid) if uid == self.config.uid => {}
            Ok(uid) => return log!("refused a connection from uid {uid}"),
            Err(error) => return log!("refused a connection whose user is unknown: {error}"),
        }
        *lock(&self.open) += 1;
        self.life.notify_all();
        let mut handler = Handler { daemon: self.clone(), stream, decoder: Decoder::new(), conn: None, refused: None };
        handler.run();
        if let Some(conn) = handler.conn.take() {
            self.drop_conn(&conn);
        }
        *lock(&self.open) -= 1;
        self.life.notify_all();
    }

    /// Exits the daemon once it is idle: at once when retired, otherwise
    /// after [`Config::idle_exit`].
    fn watch_idle(self: &Arc<Self>) {
        let mut open = lock(&self.open);
        let mut idle_since: Option<Instant> = None;
        loop {
            if self.stopping.load(Ordering::Acquire) {
                return;
            }
            if *open > 0 || self.session_count() > 0 {
                idle_since = None;
                open = self.life.wait(open).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let since = *idle_since.get_or_insert_with(Instant::now);
            if self.is_retired() {
                log!("retired, with no sessions or connections left: exiting");
                break;
            }
            let Some(left) = self.config.idle_exit.checked_sub(since.elapsed()).filter(|left| !left.is_zero()) else {
                log!("idle for {} s: exiting", self.config.idle_exit.as_secs());
                break;
            };
            open = self.life.wait_timeout(open, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        drop(open);
        self.stop();
    }

    pub fn is_retired(&self) -> bool {
        self.retired.load(Ordering::Acquire)
    }

    /// Takes no new sessions from now on; returns how many are running.
    fn retire(&self) -> u32 {
        self.retired.store(true, Ordering::Release);
        let sessions = self.session_count();
        log!("retired, with {sessions} sessions running");
        self.life.notify_all();
        u32::try_from(sessions).unwrap_or(u32::MAX)
    }

    fn session(&self, id: Uuid) -> Option<Arc<Session>> {
        lock(&self.sessions).live.get(&id).cloned()
    }

    fn sessions(&self) -> Vec<Arc<Session>> {
        lock(&self.sessions).live.values().cloned().collect()
    }

    /// Holds `id` for a session about to start.
    pub fn reserve(&self, id: Uuid) -> Result<Reservation<'_>, ErrorBody> {
        let mut sessions = lock(&self.sessions);
        if self.is_retired() || self.stopping.load(Ordering::Acquire) {
            return Err(retired());
        }
        if sessions.live.contains_key(&id) || !sessions.starting.insert(id) {
            return Err(ErrorBody::new("exists", format!("session {id} exists")));
        }
        Ok(Reservation { daemon: self, id: Some(id) })
    }

    /// Registers a session whose process started. A daemon retired or
    /// stopped meanwhile takes no new session: the process is ended.
    pub fn register(&self, mut reservation: Reservation<'_>, started: Started) -> Result<Started, ErrorBody> {
        let mut sessions = lock(&self.sessions);
        let id = reservation.id.take().expect("a reservation holds its ID until it registers");
        sessions.starting.remove(&id);
        if self.is_retired() || self.stopping.load(Ordering::Acquire) {
            drop(sessions);
            started.abandon();
            return Err(retired());
        }
        sessions.live.insert(id, started.session.clone());
        Ok(started)
    }

    fn drop_conn(&self, conn: &Arc<Conn>) {
        lock(&self.conns).remove(&conn.id);
        conn.close();
        let streams = conn.streams();
        for session in self.sessions() {
            if streams.iter().any(|(_, id)| *id == session.id) {
                session.conn_closed(self, conn);
            }
        }
    }

    pub fn session_count(&self) -> usize {
        lock(&self.sessions).live.len()
    }

    /// Ends every session and stops accepting connections.
    pub fn stop(&self) {
        self.end_all(None);
        self.wake();
    }

    /// Ends every session and takes no new ones; returns the sessions it
    /// ends. With `listed`, it does so only if every session is listed, and
    /// otherwise returns `None` and ends nothing. The daemon exits once
    /// [`Daemon::wake`] wakes its accept loop.
    fn end_all(&self, listed: Option<&[Uuid]>) -> Option<Vec<Arc<Session>>> {
        let sessions = {
            let sessions = lock(&self.sessions);
            if listed.is_some_and(|listed| sessions.live.keys().any(|id| !listed.contains(id))) {
                return None;
            }
            self.stopping.store(true, Ordering::Release);
            sessions.live.values().cloned().collect::<Vec<_>>()
        };
        self.life.notify_all();
        for session in &sessions {
            self.end(session);
        }
        Some(sessions)
    }

    /// Hangs up the session's group, which is killed after [`KILL_AFTER`]
    /// (R4.2).
    fn end(&self, session: &Arc<Session>) {
        let now = Instant::now();
        let mut hung_up = lock(&self.hung_up);
        hung_up.retain(|(_, at)| now.duration_since(*at) < KILL_AFTER);
        hung_up.push((session.pid, now));
        drop(hung_up);
        session.end();
    }

    /// Before an exit: kills each group hung up less than [`KILL_AFTER`]
    /// ago that has a member left, once its time is up. An older entry's
    /// own kill has run, and its ID may since name another group.
    fn kill_hung_up(&self) {
        let hung_up = std::mem::take(&mut *lock(&self.hung_up));
        for (pgid, at) in hung_up {
            if at.elapsed() < KILL_AFTER && pty::signal_group(pgid, 0).is_ok() {
                std::thread::sleep((at + KILL_AFTER).saturating_duration_since(Instant::now()));
                let _ = pty::signal_group(pgid, libc::SIGKILL);
            }
        }
    }

    /// Wakes the accept loop, which exits when the daemon is stopping.
    fn wake(&self) {
        let _ = UnixStream::connect(self.config.socket());
    }
}

impl Owner for Daemon {
    fn broadcast(&self, message: &ToClient) {
        let conns: Vec<Arc<Conn>> = lock(&self.conns).values().cloned().collect();
        for conn in conns {
            if let Err(error) = conn.send(message) {
                log!("dropped an event for every connection: {error}");
                return;
            }
        }
    }

    fn exited(&self, session: &Arc<Session>) {
        lock(&self.sessions).live.remove(&session.id);
        let removed = ToClient::Event(DaemonEvent::SessionRemoved { session_id: session.id });
        let conns: Vec<Arc<Conn>> = lock(&self.conns).values().cloned().collect();
        for conn in conns {
            conn.send_removed(session.id, &removed).expect("session.removed is one small field");
        }
        // Under the lock the idle watcher waits with, so it cannot miss this.
        let _open = lock(&self.open);
        self.life.notify_all();
    }
}

/// One connection's reader: the handshake, then its requests and input.
struct Handler {
    daemon: Arc<Daemon>,
    stream: UnixStream,
    decoder: Decoder,
    /// Set once the client is welcomed.
    conn: Option<Arc<Conn>>,
    /// Set once the client is refused: only `daemon.retire` may follow.
    refused: Option<Arc<Conn>>,
}

/// Why a connection ends.
enum End {
    Closed,
    /// The other side broke the protocol: say so, then close.
    Protocol(String),
}

impl Handler {
    fn run(&mut self) {
        let mut buf = vec![0u8; 64 * 1024];
        let end = loop {
            let n = match self.stream.read(&mut buf) {
                Ok(0) => break End::Closed,
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break End::Closed,
            };
            self.decoder.push(&buf[..n]);
            match self.frames() {
                Ok(()) => {}
                Err(end) => break end,
            }
        };
        let conn = self.conn.clone().or_else(|| self.refused.clone());
        let conn = match end {
            End::Protocol(message) => {
                log!("closing a connection: {message}");
                let conn = conn.unwrap_or_else(|| self.writer(None));
                conn.send(&ToClient::ProtocolError { message: brief(&message) })
                    .expect("a brief protocol error fits in a frame");
                Some(conn)
            }
            End::Closed => conn,
        };
        // What is queued is still written, then the socket closes.
        if let Some(conn) = conn {
            conn.close();
        }
    }

    /// Starts the connection's writer, with the preamble queued.
    fn writer(&self, peer: Option<Peer>) -> Arc<Conn> {
        let id = self.daemon.next_conn.fetch_add(1, Ordering::Relaxed);
        let unknown =
            || Peer { client_id: Uuid::nil(), client: ClientInfo { name: String::new(), version: String::new() } };
        let peer = peer.unwrap_or_else(unknown);
        let conn = Arc::new(Conn::new(id, peer));
        conn.raw(PREAMBLE.to_vec());
        let socket = self.stream.try_clone().expect("a socket clones");
        let daemon = self.daemon.clone();
        let writer = conn.clone();
        daemon.writing.fetch_add(1, Ordering::AcqRel);
        std::thread::Builder::new()
            .name("conn-write".into())
            .spawn(move || {
                let refresh = |stream: u32, session_id: Uuid| match daemon.session(session_id) {
                    Some(session) => session.refresh(&writer, stream),
                    None => {
                        writer.remove_stream(stream);
                    }
                };
                let _ = writer.write_loop(socket, refresh);
                daemon.writing.fetch_sub(1, Ordering::AcqRel);
            })
            .expect("a thread starts");
        conn
    }

    fn frames(&mut self) -> Result<(), End> {
        loop {
            let frame = match self.decoder.next_frame() {
                Ok(Some(frame)) => frame,
                Ok(None) => return Ok(()),
                Err(error) => return Err(End::Protocol(error.to_string())),
            };
            if let Some(conn) = self.refused.clone() {
                match self.after_refuse(&conn, frame) {
                    Some(end) => return Err(end),
                    None => continue,
                }
            }
            match (frame, self.conn.clone()) {
                (Frame::Control(map), conn) => match ToDaemon::decode(map) {
                    Ok(Received::Message(message)) => self.message(message, conn)?,
                    Ok(Received::Unsupported { id, t }) => match conn {
                        Some(conn) => {
                            let message = format!("{} is not a request this daemon knows", brief(&t));
                            conn.reply(id, Err(ErrorBody::new(UNSUPPORTED, message)));
                        }
                        None => return Err(End::Protocol(format!("{t} before hello"))),
                    },
                    Ok(Received::Ignored { .. }) => {}
                    Err(decode) => match (decode.id, conn) {
                        (Some(id), Some(conn)) if decode.t.is_some() => {
                            conn.reply(id, Err(ErrorBody::new(INVALID, brief(&decode.to_string()))));
                        }
                        _ => return Err(End::Protocol(decode.to_string())),
                    },
                },
                (Frame::Data { stream, payload }, Some(conn)) => {
                    if let Some(session) = conn.session_of(stream).and_then(|id| self.daemon.session(id)) {
                        session.input(&*self.daemon, stream, payload);
                    }
                }
                (Frame::Data { .. }, None) => return Err(End::Protocol("data before hello".into())),
            }
        }
    }

    /// A refused connection may send `daemon.retire`, after which it
    /// closes, or `daemon.stop`, after which it closes once the daemon is
    /// stopping. Anything else closes it. Returns how it ends, if it does.
    fn after_refuse(&self, conn: &Conn, frame: Frame) -> Option<End> {
        let Frame::Control(map) = frame else { return Some(End::Closed) };
        match ToDaemon::decode(map) {
            Ok(Received::Message(ToDaemon::Request { id, request: Request::DaemonRetire {} })) => {
                let sessions = self.daemon.retire();
                conn.reply(id, Ok(Reply::Retired { sessions }));
                Some(End::Closed)
            }
            Ok(Received::Message(ToDaemon::Request { id, request: Request::DaemonStop { confirm, sessions } })) => {
                self.stop(conn, id, confirm, sessions.as_deref()).then_some(End::Closed)
            }
            _ => Some(End::Closed),
        }
    }

    /// `daemon.stop`: lists the sessions, or with `confirm` ends them and
    /// stops, unless `listed` misses one. Returns whether it is stopping.
    fn stop(&self, conn: &Conn, id: RequestId, confirm: bool, listed: Option<&[Uuid]>) -> bool {
        if !confirm {
            conn.reply(id, Ok(Reply::Stopping(summaries(&self.daemon.sessions()))));
            return false;
        }
        if let Some(ended) = self.daemon.end_all(listed) {
            log!("stopping, as a client asked");
            // Queued before the daemon starts to exit, so the reply is sent.
            conn.reply(id, Ok(Reply::Stopping(summaries(&ended))));
            self.daemon.wake();
            true
        } else {
            let message = "sessions started since the list; nothing was stopped";
            conn.reply(id, Err(ErrorBody::new(CHANGED, message)));
            false
        }
    }

    fn message(&mut self, message: ToDaemon, conn: Option<Arc<Conn>>) -> Result<(), End> {
        match (message, conn) {
            (ToDaemon::Hello(hello), None) => {
                // Every listing and change of a session it controls names
                // the client, so the name and version are kept briefly.
                let client = ClientInfo { name: brief(&hello.client.name), version: brief(&hello.client.version) };
                let peer = Peer { client_id: hello.client_id, client };
                match negotiate(hello.protocol, self.daemon.config.protocol) {
                    Ok(protocol) => {
                        let conn = self.writer(Some(peer));
                        let offered: Vec<String> = CAPABILITIES.iter().map(|c| c.to_string()).collect();
                        let welcome = ToClient::Welcome(Welcome {
                            daemon: self.daemon.info(),
                            protocol,
                            workspace: self.daemon.workspace.clone(),
                            capabilities: agree_capabilities(&hello.capabilities, &offered),
                        });
                        conn.send(&welcome).expect("welcome agrees only capabilities this daemon offers");
                        lock(&self.daemon.conns).insert(conn.id, conn.clone());
                        self.conn = Some(conn);
                        Ok(())
                    }
                    Err(update) => {
                        let conn = self.writer(Some(peer));
                        let info = self.daemon.info();
                        let mut refuse = Refuse {
                            code: "version".into(),
                            message: format!(
                                "scryned {} speaks protocol {}; {} {} speaks {}",
                                info.version,
                                info.protocol,
                                brief(&hello.client.name),
                                brief(&hello.client.version),
                                hello.protocol
                            ),
                            daemon: info,
                            workspace: WorkspaceRef {
                                id: self.daemon.workspace.id,
                                host: self.daemon.workspace.host.clone(),
                            },
                            update,
                            sessions: summaries(&self.daemon.sessions()),
                        };
                        if conn.send(&ToClient::Refuse(refuse.clone())).is_err() {
                            log!(
                                "the refusal's {} sessions do not fit in a frame; refusing without them",
                                refuse.sessions.len()
                            );
                            refuse.sessions.clear();
                            if conn.send(&ToClient::Refuse(refuse)).is_err() {
                                log!("a refusal does not fit in a frame; closing the connection");
                                self.refused = Some(conn);
                                return Err(End::Closed);
                            }
                        }
                        self.refused = Some(conn);
                        Ok(())
                    }
                }
            }
            (ToDaemon::Hello(_), Some(_)) => Err(End::Protocol("a second hello".into())),
            (_, None) => Err(End::Protocol("a message before hello".into())),
            (ToDaemon::Request { id, request }, Some(conn)) => {
                self.request(&conn, id, request);
                Ok(())
            }
            // The daemon asks the client nothing, so no reply is awaited.
            (ToDaemon::Reply { .. }, Some(_)) => Ok(()),
            (ToDaemon::ProtocolError { message }, Some(_)) => {
                log!("the client reported a protocol error: {message}");
                Err(End::Closed)
            }
        }
    }

    fn request(&self, conn: &Arc<Conn>, id: RequestId, request: Request) {
        let daemon = &*self.daemon;
        let reply = |result: Result<Reply, ErrorBody>| conn.reply(id, result);
        let session = |session_id: Uuid| {
            daemon.session(session_id).ok_or_else(|| ErrorBody::new("not-found", format!("no session {session_id}")))
        };
        match request {
            Request::SessionCreate(create) => match self.create(id, create) {
                Ok(started) => {
                    let info = started.session.info();
                    log!("session {} started: pid {}", info.session_id, info.pid);
                    // The reply goes before `session.created`, which every
                    // connection gets, and both before any output or exit.
                    reply(Ok(Reply::Session(Box::new(info.clone()))));
                    daemon.broadcast(&ToClient::Event(DaemonEvent::SessionCreated(info)));
                    Session::run(started, self.daemon.clone());
                }
                Err(error) => reply(Err(error)),
            },
            Request::SessionList {} => {
                reply(Ok(Reply::Sessions(daemon.sessions().iter().map(|session| session.info()).collect())));
            }
            Request::SessionAttach { session_id, mode } => {
                let stream = daemon.next_stream.fetch_add(1, Ordering::Relaxed);
                let attached = session(session_id).map(|session| {
                    session.attach(daemon, conn, stream, mode, || reply(Ok(Reply::Attached { stream })))
                });
                match attached {
                    Ok(true) => {}
                    Ok(false) => reply(Err(ErrorBody::new("not-found", format!("session {session_id} has exited")))),
                    Err(error) => reply(Err(error)),
                }
            }
            Request::SessionDetach { stream } => {
                if let Some(session) = conn.session_of(stream).and_then(|id| daemon.session(id)) {
                    session.detach(daemon, conn, stream);
                    reply(Ok(Reply::Done));
                } else {
                    conn.remove_stream(stream);
                    reply(Err(ErrorBody::new("not-attached", format!("stream {stream} is not attached"))));
                }
            }
            Request::SessionResize { session_id, size } => reply(session(session_id).and_then(|session| {
                if !session.controlled_by(conn) {
                    return Err(ErrorBody::new("not-controller", "only the controller resizes"));
                }
                if !size.is_valid() {
                    return Err(ErrorBody::new(INVALID, crate::session::invalid_size(size)));
                }
                session.resize(size).map_err(|error| ErrorBody::new("resize", error.to_string()))?;
                Ok(Reply::Done)
            })),
            Request::SessionEnd { session_id } => reply(session(session_id).map(|session| {
                daemon.end(&session);
                Reply::Done
            })),
            Request::SessionStatus { session_id, action } => reply(session(session_id).map(|session| {
                session.status_action(daemon, action);
                Reply::Done
            })),
            Request::SessionClear { session_id } => reply(session(session_id).map(|session| {
                session.clear();
                Reply::Done
            })),
            Request::SessionMeta { session_id, meta } => reply(session(session_id).and_then(|session| {
                check_meta(&meta)?;
                session.set_meta(meta);
                Ok(Reply::Done)
            })),
            Request::DaemonStop { confirm, sessions } => {
                self.stop(conn, id, confirm, sessions.as_deref());
            }
            // Retiring is for a daemon of another level, after `refuse`.
            Request::DaemonRetire {} => {
                reply(Err(ErrorBody::new(INVALID, "daemon.retire follows a refusal; this client speaks this level")));
            }
            Request::Ping {} => reply(Ok(Reply::Done)),
        }
    }

    /// Starts a session's process and registers it, unless the reply to
    /// request `id` would not fit in a frame; its threads start once the
    /// client knows of it.
    fn create(&self, id: RequestId, create: SessionCreate) -> Result<Started, ErrorBody> {
        let host = self.daemon.workspace.host.clone();
        self.daemon.create_with(
            create,
            |create| Session::create(create, &host),
            |info| {
                ToClient::Reply { id, result: Ok(Reply::Session(Box::new(info.clone())).to_result()) }.frame().is_ok()
            },
        )
    }
}

impl Daemon {
    /// Checks a create, reserves its ID, starts its process with `spawn`
    /// holding no lock, then registers it if the client can be told of it:
    /// `fits` says whether its description fits in the reply.
    fn create_with(
        &self,
        create: SessionCreate,
        spawn: impl FnOnce(SessionCreate) -> Result<Started, CreateError>,
        fits: impl FnOnce(&SessionInfo) -> bool,
    ) -> Result<Started, ErrorBody> {
        if create.argv.is_empty() {
            return Err(ErrorBody::new(INVALID, "argv is empty"));
        }
        check_meta(&create.meta)?;
        let reservation = self.reserve(create.session_id)?;
        let started = spawn(create).map_err(|error| match error {
            CreateError::Invalid(message) => ErrorBody::new(INVALID, message),
            CreateError::Spawn(error) => ErrorBody::new("spawn", error.to_string()),
        })?;
        if !fits(&started.session.info()) {
            // Dropping the reservation frees the ID.
            started.abandon();
            return Err(ErrorBody::new(TOO_LARGE, "the session's description does not fit in a frame"));
        }
        self.register(reservation, started)
    }
}

fn check_meta(meta: &scryne_protocol::Meta) -> Result<(), ErrorBody> {
    if meta_fits(meta) { Ok(()) } else { Err(ErrorBody::new(INVALID, format!("meta is over {MAX_META} bytes"))) }
}

/// The user on the other end of a local socket.
#[cfg(target_os = "linux")]
fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = libc::socklen_t::try_from(std::mem::size_of::<libc::ucred>()).expect("a ucred is a few bytes");
    // SAFETY: cred and len are valid for getsockopt to fill.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast::<libc::c_void>(),
            &raw mut len,
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(cred.uid)
}

#[cfg(not(target_os = "linux"))]
fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    use std::os::fd::AsRawFd;
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: uid and gid are valid for getpeereid to fill.
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(uid)
}

/// The workspace ID in `state_dir`, made and kept on first use.
fn workspace_id(state_dir: &Path) -> io::Result<Uuid> {
    let path = state_dir.join(WORKSPACE_FILE);
    match fs::read_to_string(&path) {
        Ok(text) => match Uuid::parse_str(text.trim()) {
            Ok(id) => return Ok(id),
            Err(error) => {
                log!("replacing the unreadable {}: {error}", path.display());
                fs::remove_file(&path)?;
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::create_dir_all(state_dir)?;
    let id = Uuid::new_v4();
    let temp = state_dir.join(format!("{WORKSPACE_FILE}.{}", std::process::id()));
    fs::write(&temp, format!("{id}\n"))?;
    // A link, unlike a rename, never replaces an ID another daemon kept
    // first; that one is the workspace's.
    let linked = match fs::hard_link(&temp, &path) {
        Ok(()) => Ok(id),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Uuid::parse_str(fs::read_to_string(&path)?.trim()).map_err(io::Error::other)
        }
        Err(error) => Err(error),
    };
    let _ = fs::remove_file(&temp);
    linked
}

/// Makes `dir` and its parents, and makes `dir` private (0700).
pub fn private_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: buf is valid for its length.
    let result = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    let name = match result {
        0 => String::from_utf8_lossy(buf.split(|b| *b == 0).next().unwrap_or_default()).into_owned(),
        _ => String::new(),
    };
    if name.is_empty() { "localhost".into() } else { name }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::{SessionCreate, Setup, Size};

    use super::*;

    /// A daemon that never binds, and its directory, removed when dropped.
    fn daemon(name: &str) -> (Arc<Daemon>, TempDir) {
        let dir = TempDir(std::env::temp_dir().join(format!("scryned-unit-{name}-{}", std::process::id())));
        let _ = fs::remove_dir_all(&dir.0);
        (Daemon::new(Config::new(dir.0.join("run"), dir.0.join("state"))).unwrap(), dir)
    }

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn cat(session_id: Uuid) -> SessionCreate {
        SessionCreate {
            session_id,
            argv: vec!["cat".into()],
            cwd: None,
            env: BTreeMap::new(),
            size: Size { cols: 80, rows: 24 },
            watch: Vec::new(),
            setup: Setup::default(),
            meta: scryne_protocol::Meta::new(),
        }
    }

    #[test]
    fn a_create_holds_no_lock_while_its_process_starts() {
        let (daemon, _dir) = daemon("reserve");
        let id = Uuid::from_u128(1);
        // While the process starts: whether the sessions lock is free, and
        // if so whether the ID is reserved.
        let mut reserved = None;
        let started = daemon
            .create_with(
                cat(id),
                |create| {
                    reserved = daemon.sessions.try_lock().ok().map(|sessions| sessions.starting.contains(&id));
                    Session::create(create, "host")
                },
                |_| true,
            )
            .unwrap();
        assert_eq!(reserved, Some(true), "other requests go on while the process starts, its ID reserved");
        assert_eq!(daemon.session_count(), 1);
        daemon.end_all(None);
        drop(started);

        let (daemon, _dir) = self::daemon("abandoned");
        drop(daemon.reserve(id).unwrap());
        assert!(daemon.reserve(id).is_ok(), "an abandoned reservation frees its ID");
    }

    #[test]
    fn a_create_whose_reply_does_not_fit_is_never_registered() {
        let (daemon, _dir) = daemon("unfit");
        let id = Uuid::from_u128(3);
        let mut registered = None;
        let refused = daemon
            .create_with(
                cat(id),
                |create| Session::create(create, "host"),
                |_| {
                    registered = Some(daemon.session(id).is_some());
                    false
                },
            )
            .err()
            .map(|error| error.code);
        assert_eq!(registered, Some(false), "no other request finds a session the client never hears of");
        assert_eq!(refused.as_deref(), Some(TOO_LARGE));
        assert_eq!(daemon.session_count(), 0);
        assert!(daemon.reserve(id).is_ok(), "its ID is free again");
    }

    #[test]
    fn an_exit_spares_a_group_hung_up_longer_ago_than_the_kill() {
        use std::os::unix::process::CommandExt as _;
        let (daemon, _dir) = daemon("stale-hang-up");
        // A group whose ID was hung up long ago and has since been reused.
        let mut group = std::process::Command::new("sleep").arg("30").process_group(0).spawn().unwrap();
        let long_ago = Instant::now().checked_sub(KILL_AFTER + Duration::from_secs(1)).unwrap();
        lock(&daemon.hung_up).push((group.id(), long_ago));
        daemon.kill_hung_up();
        // A kill takes a moment to land.
        let deadline = Instant::now() + Duration::from_millis(500);
        while group.try_wait().unwrap().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let spared = group.try_wait().unwrap().is_none();
        let _ = group.kill();
        let _ = group.wait();
        assert!(spared, "the exit killed a group its own kill had already passed");
    }

    #[test]
    fn a_create_that_finishes_after_a_stop_is_ended() {
        let (daemon, _dir) = daemon("racing-stop");
        let id = Uuid::from_u128(2);
        let reservation = daemon.reserve(id).unwrap();
        let started = Session::create(cat(id), "host").unwrap();
        let pid = libc::pid_t::try_from(started.session.pid).unwrap();
        assert_eq!(daemon.end_all(None).map(|ended| ended.len()), Some(0));
        let Err(refused) = daemon.register(reservation, started) else { panic!("a stopped daemon took a session") };
        assert_eq!(refused.code, "retired");
        assert_eq!(daemon.session_count(), 0);
        // SAFETY: kill with signal 0 only checks that the process exists.
        assert!(unsafe { libc::kill(pid, 0) } < 0, "the process is gone");
    }
}
