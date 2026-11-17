//! A daemon in a temporary runtime directory, and clients for it, shared by
//! scryned's integration tests.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use scryne_client::{Event, Identity};
use scryne_protocol::{
    ClientInfo, Decoder, Encode, ErrorBody, Frame, Hello, PREAMBLE, PROTOCOL, Received, Reply, Request, RequestId,
    Role, SessionCreate, SessionInfo, Size, ToClient, ToDaemon,
};
use scryne_transport::Link;
use scryned::term::{self, Emulator};
use scryned::{Config, Daemon};
use uuid::Uuid;

pub const WAIT: Duration = Duration::from_secs(10);
pub const SIZE: Size = Size { cols: 80, rows: 24 };

/// A fresh directory under the system's temporary one.
pub fn temp_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("scryned-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn own_uid() -> u32 {
    // SAFETY: getuid cannot fail.
    unsafe { libc::getuid() }
}

/// A daemon serving on its own thread, its sessions ended when dropped.
pub struct TestDaemon {
    pub dir: PathBuf,
    pub daemon: Arc<Daemon>,
    pub socket: PathBuf,
    /// The thread `serve` runs on, which ends when the daemon exits.
    pub serving: std::thread::JoinHandle<std::io::Result<()>>,
}

impl TestDaemon {
    pub fn start(name: &str) -> Self {
        Self::start_as(name, own_uid())
    }

    /// A daemon that takes only peers running as `uid`.
    pub fn start_as(name: &str, uid: u32) -> Self {
        Self::start_with(name, |config| config.uid = uid)
    }

    /// A daemon whose configuration `configure` changes first.
    pub fn start_with(name: &str, configure: impl FnOnce(&mut Config)) -> Self {
        let dir = temp_dir(name);
        let mut config = Config::new(dir.join("run"), dir.join("state"));
        configure(&mut config);
        let socket = config.socket();
        let daemon = Daemon::new(config).unwrap();
        let listener = daemon.bind().unwrap();
        let daemon_ = daemon.clone();
        let serving = std::thread::spawn(move || daemon_.serve(&listener));
        Self { dir, daemon, socket, serving }
    }

    /// Waits up to `timeout` for the daemon to exit by itself.
    pub fn exits_within(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while !self.serving.is_finished() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    pub fn link(&self) -> Link {
        link(&self.socket, 1)
    }

    pub fn link_as(&self, n: u128) -> Link {
        link(&self.socket, n)
    }
}

impl Drop for TestDaemon {
    fn drop(&mut self) {
        self.daemon.stop();
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.daemon.session_count() > 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn identity(n: u128) -> Identity {
    Identity::new(ClientInfo { name: "test".into(), version: "0.0.0".into() }, Uuid::from_u128(n), Role::Cli)
}

/// An identity that offers `protocol`.
pub fn identity_at(n: u128, protocol: scryne_protocol::ProtocolVersion) -> Identity {
    Identity { protocol, ..identity(n) }
}

pub fn link(socket: &Path, n: u128) -> Link {
    Link::connect(socket, identity(n), WAIT).unwrap()
}

pub fn create_request(argv: &[&str]) -> SessionCreate {
    SessionCreate {
        session_id: Uuid::new_v4(),
        argv: argv.iter().map(|arg| arg.to_string()).collect(),
        cwd: None,
        env: std::collections::BTreeMap::default(),
        size: SIZE,
        watch: Vec::new(),
        setup: scryne_protocol::Setup::default(),
        meta: serde_json::Map::default(),
    }
}

pub fn create(link: &mut Link, argv: &[&str]) -> SessionInfo {
    create_with(link, create_request(argv))
}

pub fn create_with(link: &mut Link, create: SessionCreate) -> SessionInfo {
    match link.request(Request::SessionCreate(create), WAIT).unwrap() {
        Reply::Session(info) => *info,
        other => panic!("create replied {other:?}"),
    }
}

/// Waits for an event `pick` accepts, skipping others.
pub fn wait_for<T>(link: &mut Link, mut pick: impl FnMut(&Event) -> Option<T>) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "timed out waiting for an event");
        if let Some(event) = link.next_event(left).unwrap()
            && let Some(found) = pick(&event)
        {
            return found;
        }
    }
}

/// A session's screen as a client rebuilds it from checkpoints and output.
#[derive(Default)]
pub struct Screen {
    pub emulator: Option<Emulator>,
    pub checkpoints: usize,
    pub size: Option<Size>,
}

impl Screen {
    /// Applies a checkpoint or output event; other events are ignored.
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Checkpoint { size, .. } => {
                self.emulator =
                    Some(Emulator::new(term::Size { cols: usize::from(size.cols), rows: usize::from(size.rows) }));
                self.checkpoints += 1;
                self.size = Some(*size);
            }
            Event::Output { bytes, .. } => self.emulator.as_mut().expect("a checkpoint first").feed(bytes),
            _ => {}
        }
    }

    pub fn text(&self) -> String {
        self.emulator.as_ref().map(Emulator::text).unwrap_or_default()
    }

    /// Reads events into the screen until `done` holds for its text.
    pub fn until(&mut self, link: &mut Link, done: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + WAIT;
        while !done(&self.text()) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out; the screen is:\n{}", self.text());
            if let Some(event) = link.next_event(left.min(Duration::from_millis(100))).unwrap() {
                self.apply(&event);
            }
        }
    }

    /// Reads events into the screen for `period`.
    pub fn read_for(&mut self, link: &mut Link, period: Duration) {
        let deadline = Instant::now() + period;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            if let Some(event) = link.next_event(left).unwrap() {
                self.apply(&event);
            }
        }
    }
}

/// A connection that speaks the protocol by hand, for what a well-behaved
/// client never sends.
pub struct Raw {
    pub stream: UnixStream,
    decoder: Decoder,
    pub data: Vec<(u32, Vec<u8>)>,
    /// Data frames are kept in `data` unless this is cleared.
    pub keep_data: bool,
}

impl Raw {
    /// Connects without a handshake.
    pub fn open(socket: &Path) -> Self {
        let stream = UnixStream::connect(socket).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        Self { stream, decoder: Decoder::new(), data: Vec::new(), keep_data: true }
    }

    /// Connects and is welcomed.
    pub fn connect(socket: &Path) -> Self {
        let mut raw = Self::open(socket);
        raw.write(&PREAMBLE);
        raw.send(&ToDaemon::Hello(Hello {
            protocol: PROTOCOL,
            client: ClientInfo { name: "raw".into(), version: "0".into() },
            client_id: Uuid::from_u128(99),
            role: Role::Cli,
            capabilities: Vec::new(),
        }));
        match raw.message() {
            Some(ToClient::Welcome(_)) => raw,
            other => panic!("expected welcome, got {other:?}"),
        }
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    pub fn send(&mut self, message: &ToDaemon) {
        self.write(&message.frame().unwrap());
    }

    /// The next control message, keeping data frames; `None` once the
    /// daemon closes the connection.
    pub fn message(&mut self) -> Option<ToClient> {
        loop {
            match self.decoder.next_frame().unwrap() {
                Some(Frame::Control(map)) => match ToClient::decode(map).unwrap() {
                    Received::Message(message) => return Some(message),
                    other => panic!("unexpected {other:?}"),
                },
                Some(Frame::Data { stream, payload }) if self.keep_data => self.data.push((stream, payload)),
                Some(Frame::Data { .. }) => {}
                None => {
                    let mut buf = vec![0u8; 65536];
                    match self.stream.read(&mut buf) {
                        Ok(0) => return None,
                        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => return None,
                        Ok(n) => self.decoder.push(&buf[..n]),
                        Err(error) => panic!("read failed: {error}"),
                    }
                }
            }
        }
    }

    /// Sends a request and waits for its reply.
    pub fn request(&mut self, id: RequestId, request: Request) -> Result<serde_json::Value, ErrorBody> {
        self.send(&ToDaemon::Request { id, request });
        self.reply(id)
    }

    pub fn reply(&mut self, id: RequestId) -> Result<serde_json::Value, ErrorBody> {
        loop {
            match self.message() {
                Some(ToClient::Reply { id: got, result }) if got == id => return result,
                Some(_) => {}
                None => panic!("closed before reply {id}"),
            }
        }
    }
}

/// `pid` is a process that has not exited.
pub fn alive(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| stat.rsplit(')').next().is_some_and(|rest| !rest.trim_start().starts_with('Z')))
}

/// A session's argv whose leader exits on the hang-up, leaving a child that
/// ignores it and writes its PID to `pid_file`.
pub fn outliving_child(pid_file: &Path) -> Vec<String> {
    let child = format!("trap \"\" HUP; echo $$ > {}; while :; do sleep 0.1; done", pid_file.display());
    vec!["sh".into(), "-c".into(), format!("sh -c '{child}' & wait")]
}

/// The PID [`outliving_child`]'s child writes, once it has.
pub fn read_pid(pid_file: &Path) -> i32 {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(pid) = std::fs::read_to_string(pid_file).ok().and_then(|text| text.trim().parse::<i32>().ok()) {
            return pid;
        }
        assert!(Instant::now() < deadline, "the child never started");
        std::thread::sleep(Duration::from_millis(20));
    }
}
