//! The daemon (spec 011 R3–R6): its local socket, the handshake, and the
//! requests each connection makes of its sessions.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use scryne_protocol::{
    ClientInfo, DaemonEvent, DaemonInfo, Decoder, ErrorBody, Frame, INVALID, PREAMBLE, PROTOCOL, ProtocolVersion,
    Received, Refuse, Reply, Request, RequestId, ToClient, ToDaemon, UNSUPPORTED, Welcome, WorkspaceInfo, WorkspaceRef,
    agree_capabilities, negotiate,
};
use uuid::Uuid;

use crate::conn::{Conn, Peer};
use crate::log;
use crate::session::{CreateError, Owner, Session, Started};

/// The capabilities this daemon offers.
const CAPABILITIES: [&str; 0] = [];
const WORKSPACE_FILE: &str = "workspace-id";
/// A daemon with no sessions and no connections for this long exits.
pub const IDLE_EXIT: Duration = Duration::from_mins(10);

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
    sessions: Mutex<BTreeMap<Uuid, Arc<Session>>>,
    /// Welcomed connections, which every event goes to.
    conns: Mutex<BTreeMap<u64, Arc<Conn>>>,
    next_conn: AtomicU64,
    /// Stream IDs are unique across connections, so one names one attach.
    next_stream: AtomicU32,
    /// Takes no new sessions.
    retired: AtomicBool,
    stopping: AtomicBool,
    /// Connections being served, welcomed or not.
    open: Mutex<usize>,
    /// Signalled when connections or sessions come and go, or on stop.
    life: Condvar,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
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
            sessions: Mutex::new(BTreeMap::new()),
            conns: Mutex::new(BTreeMap::new()),
            next_conn: AtomicU64::new(1),
            next_stream: AtomicU32::new(1),
            retired: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            open: Mutex::new(0),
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
        let deadline = Instant::now() + crate::session::KILL_AFTER + Duration::from_secs(2);
        while !lock(&self.sessions).is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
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
        lock(&self.sessions).get(&id).cloned()
    }

    fn sessions(&self) -> Vec<Arc<Session>> {
        lock(&self.sessions).values().cloned().collect()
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
        lock(&self.sessions).len()
    }

    /// Ends every session and stops accepting connections.
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.life.notify_all();
        for session in self.sessions() {
            session.end();
        }
        // Wakes the accept loop.
        let _ = UnixStream::connect(self.config.socket());
    }
}

impl Owner for Daemon {
    fn broadcast(&self, message: &ToClient) {
        let conns: Vec<Arc<Conn>> = lock(&self.conns).values().cloned().collect();
        for conn in conns {
            conn.send(message);
        }
    }

    fn exited(&self, session: &Arc<Session>) {
        lock(&self.sessions).remove(&session.id);
        self.broadcast(&ToClient::Event(DaemonEvent::SessionRemoved { session_id: session.id }));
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
                conn.send(&ToClient::ProtocolError { message });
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
        std::thread::Builder::new()
            .name("conn-write".into())
            .spawn(move || {
                let refresh = |stream: u32, session_id: Uuid| match daemon.session(session_id) {
                    Some(session) => session.refresh(&writer, stream),
                    None => {
                        writer.remove_stream(stream, true);
                    }
                };
                let _ = writer.write_loop(socket, refresh);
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
            if let Some(conn) = &self.refused {
                return Err(self.after_refuse(conn, frame));
            }
            match (frame, self.conn.clone()) {
                (Frame::Control(map), conn) => match ToDaemon::decode(map) {
                    Ok(Received::Message(message)) => self.message(message, conn)?,
                    Ok(Received::Unsupported { id, t }) => match conn {
                        Some(conn) => {
                            conn.send(&error(id, UNSUPPORTED, format!("{t} is not a request this daemon knows")));
                        }
                        None => return Err(End::Protocol(format!("{t} before hello"))),
                    },
                    Ok(Received::Ignored { .. }) => {}
                    Err(decode) => match (decode.id, conn) {
                        (Some(id), Some(conn)) if decode.t.is_some() => {
                            conn.send(&error(id, INVALID, decode.to_string()));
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

    /// A refused connection may send `daemon.retire`, which is answered;
    /// either way, it then closes.
    fn after_refuse(&self, conn: &Conn, frame: Frame) -> End {
        if let Frame::Control(map) = frame
            && let Ok(Received::Message(ToDaemon::Request { id, request: Request::DaemonRetire {} })) =
                ToDaemon::decode(map)
        {
            let sessions = self.daemon.retire();
            conn.send(&ToClient::Reply { id, result: Ok(Reply::Retired { sessions }.to_result()) });
        }
        End::Closed
    }

    fn message(&mut self, message: ToDaemon, conn: Option<Arc<Conn>>) -> Result<(), End> {
        match (message, conn) {
            (ToDaemon::Hello(hello), None) => {
                let peer = Peer { client_id: hello.client_id, client: hello.client.clone() };
                match negotiate(hello.protocol, self.daemon.config.protocol) {
                    Ok(protocol) => {
                        let conn = self.writer(Some(peer));
                        let offered: Vec<String> = CAPABILITIES.iter().map(|c| c.to_string()).collect();
                        conn.send(&ToClient::Welcome(Welcome {
                            daemon: self.daemon.info(),
                            protocol,
                            workspace: self.daemon.workspace.clone(),
                            capabilities: agree_capabilities(&hello.capabilities, &offered),
                        }));
                        lock(&self.daemon.conns).insert(conn.id, conn.clone());
                        self.conn = Some(conn);
                        Ok(())
                    }
                    Err(update) => {
                        let conn = self.writer(Some(peer));
                        let info = self.daemon.info();
                        conn.send(&ToClient::Refuse(Refuse {
                            code: "version".into(),
                            message: format!(
                                "scryned {} speaks protocol {}; {} {} speaks {}",
                                info.version, info.protocol, hello.client.name, hello.client.version, hello.protocol
                            ),
                            daemon: info,
                            workspace: WorkspaceRef {
                                id: self.daemon.workspace.id,
                                host: self.daemon.workspace.host.clone(),
                            },
                            update,
                            sessions: self.daemon.sessions().iter().map(|session| session.summary()).collect(),
                        }));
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
        let reply = |result: Result<Reply, ErrorBody>| {
            conn.send(&ToClient::Reply { id, result: result.map(|reply| reply.to_result()) });
        };
        let session = |session_id: Uuid| {
            daemon.session(session_id).ok_or_else(|| ErrorBody::new("not-found", format!("no session {session_id}")))
        };
        match request {
            Request::SessionCreate(create) => match self.create(create) {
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
                    conn.remove_stream(stream, true);
                    reply(Err(ErrorBody::new("not-attached", format!("stream {stream} is not attached"))));
                }
            }
            Request::SessionResize { session_id, size } => reply(session(session_id).and_then(|session| {
                if !session.controlled_by(conn) {
                    return Err(ErrorBody::new("not-controller", "only the controller resizes"));
                }
                if size.cols == 0 || size.rows == 0 {
                    return Err(ErrorBody::new(INVALID, "the size has no cells"));
                }
                session.resize(size).map_err(|error| ErrorBody::new("resize", error.to_string()))?;
                Ok(Reply::Done)
            })),
            Request::SessionEnd { session_id } => reply(session(session_id).map(|session| {
                session.end();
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
            Request::SessionMeta { session_id, meta } => reply(session(session_id).map(|session| {
                session.set_meta(meta);
                Reply::Done
            })),
            Request::DaemonStop { confirm } => {
                let sessions = daemon.sessions().iter().map(|session| session.summary()).collect();
                reply(Ok(Reply::Stopping(sessions)));
                if confirm {
                    log!("stopping, as a client asked");
                    daemon.stop();
                }
            }
            // Retiring is for a daemon of another level, after `refuse`.
            Request::DaemonRetire {} => {
                reply(Err(ErrorBody::new(INVALID, "daemon.retire follows a refusal; this client speaks this level")));
            }
            Request::Ping {} => reply(Ok(Reply::Done)),
        }
    }

    /// Starts a session's process and registers it; its threads start once
    /// the client knows of it.
    fn create(&self, create: scryne_protocol::SessionCreate) -> Result<Started, ErrorBody> {
        let daemon = &self.daemon;
        if daemon.is_retired() || daemon.stopping.load(Ordering::Acquire) {
            return Err(ErrorBody::new("retired", "this daemon takes no new sessions"));
        }
        if create.argv.is_empty() {
            return Err(ErrorBody::new(INVALID, "argv is empty"));
        }
        let session_id = create.session_id;
        // Held while the process starts, so one ID makes one session.
        let mut sessions = lock(&daemon.sessions);
        if sessions.contains_key(&session_id) {
            return Err(ErrorBody::new("exists", format!("session {session_id} exists")));
        }
        let started = Session::create(create, &daemon.workspace.host).map_err(|error| match error {
            CreateError::Invalid(message) => ErrorBody::new(INVALID, message),
            CreateError::Spawn(error) => ErrorBody::new("spawn", error.to_string()),
        })?;
        sessions.insert(session_id, started.session.clone());
        Ok(started)
    }
}

fn error(id: RequestId, code: &str, message: String) -> ToClient {
    ToClient::Reply { id, result: Err(ErrorBody::new(code, message)) }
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
