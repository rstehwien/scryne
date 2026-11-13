//! A blocking connection to a daemon's local socket, driving one
//! [`Client`] connection: for `scry` and tests.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use scryne_client::{Client, ConnId, Event, Identity, SendError};
use scryne_protocol::{ErrorBody, Refuse, Reply, Request, RequestId, Welcome};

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

pub struct Link {
    client: Client,
    conn: ConnId,
    stream: UnixStream,
    epoch: Instant,
    /// Events read while waiting for something else.
    events: VecDeque<Event>,
    welcome: Option<Welcome>,
}

impl Link {
    /// Connects to the socket at `path` and waits for `welcome`.
    pub fn connect(path: &Path, identity: Identity, timeout: Duration) -> Result<Self, LinkError> {
        let stream = UnixStream::connect(path)?;
        let mut client = Client::new(identity);
        let conn = client.connect();
        let mut link = Self { client, conn, stream, epoch: Instant::now(), events: VecDeque::new(), welcome: None };
        link.flush()?;
        let deadline = Instant::now() + timeout;
        loop {
            match link.wait_event(deadline)? {
                Event::Connected { welcome, .. } => {
                    link.welcome = Some(welcome);
                    return Ok(link);
                }
                Event::Refused { refuse, .. } => return Err(LinkError::Refused(Box::new(refuse))),
                Event::Disconnected { reason, .. } => return Err(LinkError::Disconnected(reason)),
                _ => {}
            }
        }
    }

    pub fn welcome(&self) -> &Welcome {
        self.welcome.as_ref().expect("a link is welcomed")
    }

    pub fn client(&mut self) -> &mut Client {
        &mut self.client
    }

    pub fn conn(&self) -> ConnId {
        self.conn
    }

    /// Writes bytes straight to the socket, bypassing the client.
    pub fn write_raw(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)
    }

    fn now(&self) -> Duration {
        self.epoch.elapsed()
    }

    /// Writes everything the client has to send.
    pub fn flush(&mut self) -> io::Result<()> {
        while let Some(bytes) = self.client.poll_transmit(self.conn) {
            self.stream.write_all(&bytes)?;
        }
        Ok(())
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

    fn wait_event(&mut self, deadline: Instant) -> Result<Event, LinkError> {
        loop {
            if let Some(event) = self.events.pop_front().or_else(|| self.client.poll_event()) {
                return Ok(event);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(LinkError::Timeout);
            }
            let wait = self
                .client
                .next_deadline()
                .map(|due| due.saturating_sub(self.now()))
                .unwrap_or(Duration::MAX)
                .min(deadline - now)
                .max(Duration::from_millis(1));
            self.stream.set_read_timeout(Some(wait))?;
            let mut buf = [0u8; 64 * 1024];
            match self.stream.read(&mut buf) {
                Ok(0) => self.client.closed(self.conn, self.now()),
                Ok(n) => self.client.receive(self.conn, &buf[..n], self.now()),
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => self.client.closed(self.conn, self.now()),
            }
            self.client.tick(self.now());
            // Replies the client makes itself, such as `unsupported`.
            if self.flush().is_err() {
                self.client.closed(self.conn, self.now());
            }
        }
    }
}
