//! A blocking connection to one daemon, driving one [`Client`] connection:
//! for `scry`, `scryned stop` and tests. It runs over the local socket or
//! over a command whose stdin and stdout carry the protocol (spec 011 R6).

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fmt;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use scryne_client::{Client, ConnId, Event, Identity, SendError};
use scryne_protocol::{ErrorBody, PROTOCOL, Refuse, Reply, Request, RequestId, Welcome};

use crate::paths::{runtime_dir, socket_path};
use crate::route::Route;

#[derive(Debug)]
pub enum LinkError {
    Io(io::Error),
    /// Nothing arrived in time.
    Timeout,
    /// The daemon speaks another level.
    Refused(Box<Refuse>),
    /// The connection is lost.
    Disconnected(String),
    /// The request could not be sent.
    Send(SendError),
    /// The daemon answered with an error.
    Error(ErrorBody),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Timeout => write!(f, "timed out"),
            Self::Refused(refuse) => write!(f, "refused: {}", refuse.message),
            Self::Disconnected(reason) => write!(f, "disconnected: {reason}"),
            Self::Send(error) => write!(f, "{error}"),
            Self::Error(error) => write!(f, "{}: {}", error.code, error.message),
        }
    }
}

impl std::error::Error for LinkError {}

impl From<io::Error> for LinkError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// The readable side of a transport, which can be polled.
trait Source: Read + AsRawFd + Send {}

impl<T: Read + AsRawFd + Send> Source for T {}

/// How a handshake ended.
pub enum Handshake {
    Welcomed(Link),
    /// The daemon speaks another level; the link may still send
    /// `daemon.retire`.
    Refused(Link, Box<Refuse>),
}

pub struct Link {
    client: Client,
    conn: ConnId,
    reader: Box<dyn Source>,
    writer: Box<dyn Write + Send>,
    /// The transport's command, ended with the link.
    child: Option<Child>,
    epoch: Instant,
    /// Events read while waiting for something else.
    events: VecDeque<Event>,
    welcome: Option<Welcome>,
    /// The transport closed.
    eof: bool,
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Link {
    /// Connects to the socket at `path` and waits for `welcome`.
    pub fn connect(path: &Path, identity: Identity, timeout: Duration) -> Result<Self, LinkError> {
        welcomed(Self::handshake_local(path, identity, timeout)?)
    }

    /// Connects to the socket at `path` and waits for `welcome` or `refuse`.
    pub fn handshake_local(path: &Path, identity: Identity, timeout: Duration) -> Result<Handshake, LinkError> {
        let stream = UnixStream::connect(path)?;
        let writer = stream.try_clone()?;
        Self::handshake_over(Box::new(stream), Box::new(writer), None, identity, timeout)
    }

    /// Opens `route`, with `env` added to a command's environment, and
    /// waits for `welcome`. [`Route::Local`] is the local socket of this
    /// protocol's level.
    pub fn open(
        route: &Route,
        env: &[(String, OsString)],
        identity: Identity,
        timeout: Duration,
    ) -> Result<Self, LinkError> {
        welcomed(Self::handshake(route, env, identity, timeout)?)
    }

    /// Opens `route` and waits for `welcome` or `refuse`.
    pub fn handshake(
        route: &Route,
        env: &[(String, OsString)],
        identity: Identity,
        timeout: Duration,
    ) -> Result<Handshake, LinkError> {
        match route {
            Route::Local => Self::handshake_local(&socket_path(&runtime_dir(), PROTOCOL.level()), identity, timeout),
            Route::Command { argv, .. } => {
                let (program, args) = argv
                    .split_first()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the transport command is empty"))?;
                // stderr stays the caller's: it carries the far side's
                // diagnostics.
                let mut child = Command::new(program)
                    .args(args)
                    .envs(env.iter().map(|(name, value)| (name, value)))
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()?;
                let reader = child.stdout.take().expect("stdout is piped");
                let writer = child.stdin.take().expect("stdin is piped");
                Self::handshake_over(Box::new(reader), Box::new(writer), Some(child), identity, timeout)
            }
        }
    }

    fn handshake_over(
        reader: Box<dyn Source>,
        writer: Box<dyn Write + Send>,
        child: Option<Child>,
        identity: Identity,
        timeout: Duration,
    ) -> Result<Handshake, LinkError> {
        let mut client = Client::new(identity);
        let conn = client.connect();
        let mut link = Self {
            client,
            conn,
            reader,
            writer,
            child,
            epoch: Instant::now(),
            events: VecDeque::new(),
            welcome: None,
            eof: false,
        };
        link.flush()?;
        let deadline = Instant::now() + timeout;
        loop {
            match link.wait_event(deadline)? {
                Event::Connected { welcome, .. } => {
                    link.welcome = Some(welcome);
                    return Ok(Handshake::Welcomed(link));
                }
                Event::Refused { refuse, .. } => return Ok(Handshake::Refused(link, Box::new(refuse))),
                Event::Disconnected { reason, .. } => return Err(LinkError::Disconnected(reason)),
                _ => {}
            }
        }
    }

    /// The daemon's `welcome`; `None` on a refused link.
    pub fn welcome_info(&self) -> Option<&Welcome> {
        self.welcome.as_ref()
    }

    /// The daemon's `welcome`.
    ///
    /// # Panics
    /// On a refused link.
    pub fn welcome(&self) -> &Welcome {
        self.welcome.as_ref().expect("a link is welcomed")
    }

    pub fn client(&mut self) -> &mut Client {
        &mut self.client
    }

    pub fn conn(&self) -> ConnId {
        self.conn
    }

    /// Writes bytes straight to the transport, bypassing the client.
    pub fn write_raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.writer.write_all(bytes)?;
        self.writer.flush()
    }

    fn now(&self) -> Duration {
        self.epoch.elapsed()
    }

    /// Writes everything the client has to send.
    pub fn flush(&mut self) -> io::Result<()> {
        while let Some(bytes) = self.client.poll_transmit(self.conn) {
            self.writer.write_all(&bytes)?;
        }
        self.writer.flush()
    }

    /// Sends a request and waits for its reply, keeping the events that
    /// arrive meanwhile.
    pub fn request(&mut self, request: Request, timeout: Duration) -> Result<Reply, LinkError> {
        let id = self.client.request(self.conn, request).map_err(LinkError::Send)?;
        self.flush()?;
        self.reply(id, timeout)
    }

    /// Waits for the reply to request `id`.
    pub fn reply(&mut self, id: RequestId, timeout: Duration) -> Result<Reply, LinkError> {
        let deadline = Instant::now() + timeout;
        let mut kept = VecDeque::new();
        let result = loop {
            match self.wait_event(deadline) {
                Ok(Event::Reply { id: got, result, .. }) if got == id => break result.map_err(LinkError::Error),
                Ok(Event::Disconnected { reason, .. }) => break Err(LinkError::Disconnected(reason)),
                Ok(event) => kept.push_back(event),
                Err(error) => break Err(error),
            }
        };
        kept.append(&mut self.events);
        self.events = kept;
        result
    }

    /// Terminal input for a session this link controls.
    pub fn input(&mut self, session_id: uuid::Uuid, bytes: &[u8]) -> Result<(), LinkError> {
        self.client.input(self.conn, session_id, bytes).map_err(LinkError::Send)?;
        Ok(self.flush()?)
    }

    /// The next event, waiting at most `timeout`; `None` when none came.
    pub fn next_event(&mut self, timeout: Duration) -> Result<Option<Event>, LinkError> {
        match self.wait_event(Instant::now() + timeout) {
            Ok(event) => Ok(Some(event)),
            Err(LinkError::Timeout) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// An event already received, without waiting.
    pub fn try_event(&mut self) -> Option<Event> {
        self.events.pop_front().or_else(|| self.client.poll_event())
    }

    /// The transport closed.
    pub fn is_closed(&self) -> bool {
        self.eof
    }

    fn wait_event(&mut self, deadline: Instant) -> Result<Event, LinkError> {
        loop {
            if let Some(event) = self.try_event() {
                return Ok(event);
            }
            if self.eof {
                return Err(LinkError::Disconnected("the connection closed".into()));
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(LinkError::Timeout);
            }
            let wait = self
                .client
                .next_deadline()
                .map_or(Duration::MAX, |due| due.saturating_sub(self.now()))
                .min(deadline - now)
                .max(Duration::from_millis(1));
            self.poll_with(&[], wait)?;
        }
    }

    /// Waits at most `timeout` for the transport or one of `others` to be
    /// readable, reads what the transport has into the client, and says
    /// which of `others` are readable. Events it produces wait in
    /// [`Link::try_event`].
    pub fn poll_with(&mut self, others: &[RawFd], timeout: Duration) -> Result<Vec<bool>, LinkError> {
        // A negative descriptor is skipped by poll.
        let own = if self.eof { -1 } else { self.reader.as_raw_fd() };
        let mut fds: Vec<libc::pollfd> = std::iter::once(own)
            .chain(others.iter().copied())
            .map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 })
            .collect();
        let count = libc::nfds_t::try_from(fds.len()).expect("a few descriptors fit in nfds_t");
        let millis = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
        // SAFETY: fds is valid for `count` entries for the call.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), count, millis) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error.into());
            }
            return Ok(vec![false; others.len()]);
        }
        if fds[0].revents != 0 {
            self.read_once();
        }
        self.client.tick(self.now());
        // Replies the client makes itself, such as `unsupported`.
        if self.flush().is_err() {
            self.close_transport();
        }
        Ok(fds[1..].iter().map(|fd| fd.revents != 0).collect())
    }

    fn read_once(&mut self) {
        let mut buf = vec![0u8; 64 * 1024];
        match self.reader.read(&mut buf) {
            Ok(0) => self.close_transport(),
            Ok(n) => self.client.receive(self.conn, &buf[..n], self.now()),
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
            Err(_) => self.close_transport(),
        }
    }

    fn close_transport(&mut self) {
        if !self.eof {
            self.eof = true;
            self.client.closed(self.conn, self.now());
        }
    }
}

fn welcomed(handshake: Handshake) -> Result<Link, LinkError> {
    match handshake {
        Handshake::Welcomed(link) => Ok(link),
        Handshake::Refused(_, refuse) => Err(LinkError::Refused(refuse)),
    }
}
