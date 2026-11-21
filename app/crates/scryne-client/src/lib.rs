//! Client state for connections to one or more scryned daemons (spec 011
//! R1.1), keyed by workspace ID. It owns no sockets, threads or clocks: the
//! caller feeds it received bytes and the time, writes what
//! [`Client::poll_transmit`] returns, and acts on [`Client::poll_event`].
//!
//! Times are [`Duration`]s since any fixed point the caller chooses, so the
//! crate builds for `wasm32-unknown-unknown`.
//!
//! On [`Event::Disconnected`], write what `poll_transmit` still returns
//! (best effort) and close the transport. On [`Event::ReconnectDue`], call
//! [`Client::reconnect`] and open a new transport; report a transport that
//! fails to open, or closes, with [`Client::closed`].

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::time::Duration;

use scryne_protocol::{
    AttachMode, ClientInfo, DaemonEvent, Decoder, Encode, ErrorBody, Frame, Hello, PREAMBLE, PROTOCOL, ProtocolVersion,
    Received, Refuse, Reply, Request, RequestId, Role, SessionChanged, Size, ToClient, ToDaemon, UNSUPPORTED, Update,
    Welcome, Writer, negotiate,
};
use uuid::Uuid;

/// The code of the error a request fails with when its connection is lost.
pub const DISCONNECTED: &str = "disconnected";

/// A connection is pinged after this long with nothing received.
pub const PING_AFTER: Duration = Duration::from_secs(15);

/// How long after a loss, or a failed reconnect, the next attempt starts.
pub fn reconnect_delay(attempt: u32) -> Duration {
    const SCHEDULE: [u64; 5] = [1, 2, 5, 10, 30];
    let step = usize::try_from(attempt).unwrap_or(usize::MAX).min(SCHEDULE.len() - 1);
    Duration::from_secs(SCHEDULE[step])
}

/// Who this client is, as its `hello` says.
#[derive(Clone, Debug)]
pub struct Identity {
    pub client: ClientInfo,
    /// Kept per UI install.
    pub client_id: Uuid,
    pub role: Role,
    /// The protocol to offer; [`PROTOCOL`] except in tests of other levels.
    pub protocol: ProtocolVersion,
    pub capabilities: Vec<String>,
}

impl Identity {
    pub fn new(client: ClientInfo, client_id: Uuid, role: Role) -> Self {
        Self { client, client_id, role, protocol: PROTOCOL, capabilities: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConnId(u64);

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The daemon welcomed this connection.
    Connected {
        conn: ConnId,
        welcome: Welcome,
    },
    /// The daemon speaks another level. Only `daemon.retire` and
    /// `daemon.stop` may follow, and the connection is never retried.
    Refused {
        conn: ConnId,
        refuse: Refuse,
    },
    /// The connection reached a workspace `existing` already serves. It is
    /// closed and never retried.
    Duplicate {
        conn: ConnId,
        existing: ConnId,
    },
    /// The connection is lost: close the transport. With `retry_in`, a
    /// [`Event::ReconnectDue`] follows after it.
    Disconnected {
        conn: ConnId,
        reason: String,
        retry_in: Option<Duration>,
    },
    ReconnectDue {
        conn: ConnId,
    },
    /// The one reply to a request the caller made.
    Reply {
        conn: ConnId,
        id: RequestId,
        result: Result<Reply, ErrorBody>,
    },
    /// `session.changed`, `session.created` or `session.removed`.
    Session {
        conn: ConnId,
        event: DaemonEvent,
    },
    /// Start a fresh screen of `size`: the first `length` bytes of
    /// [`Event::Output`] that follow rebuild it as of output offset
    /// `offset`.
    Checkpoint {
        conn: ConnId,
        session_id: Uuid,
        offset: u64,
        length: u64,
        size: Size,
    },
    /// Bytes to write to the session's screen.
    Output {
        conn: ConnId,
        session_id: Uuid,
        bytes: Vec<u8>,
    },
    /// A newer `control` attach took the session; this one is a viewer.
    ControlLost {
        conn: ConnId,
        session_id: Uuid,
    },
    /// Reattaching after a reconnect failed, so the session is detached.
    Detached {
        conn: ConnId,
        session_id: Uuid,
        error: ErrorBody,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendError {
    UnknownConnection,
    /// Not welcomed yet, lost, or closed. Nothing is queued for later.
    NotConnected,
    /// Refused: only `daemon.retire` and `daemon.stop` may be sent.
    Refused,
    NotAttached,
    AlreadyAttached,
    /// Viewers send neither input nor resizes.
    NotController,
    /// The request is newer than the agreed minor.
    Unsupported {
        minor: u16,
    },
    /// The request does not fit in a frame.
    TooLarge {
        bytes: usize,
    },
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownConnection => write!(f, "no such connection"),
            Self::NotConnected => write!(f, "not connected"),
            Self::Refused => write!(f, "the daemon refused this client"),
            Self::NotAttached => write!(f, "not attached to the session"),
            Self::AlreadyAttached => write!(f, "already attached to the session"),
            Self::NotController => write!(f, "not the session's controller"),
            Self::Unsupported { minor } => write!(f, "the daemon does not speak minor {minor}"),
            Self::TooLarge { bytes } => write!(f, "a request of {bytes} bytes does not fit in a frame"),
        }
    }
}

impl std::error::Error for SendError {}

#[derive(Debug)]
enum State {
    Handshaking,
    Connected {
        welcome: Box<Welcome>,
        last_rx: Duration,
        last_ping: Option<Duration>,
    },
    Refused,
    Disconnected {
        due: Duration,
        signalled: bool,
    },
    /// Never retried.
    Closed,
}

/// One session this connection is attached to, kept across reconnects.
#[derive(Debug)]
struct Attachment {
    mode: AttachMode,
    /// `None` until the daemon names the stream.
    stream: Option<u32>,
    controller: bool,
    /// The output offset the screen holds.
    held: u64,
    /// Checkpoint bytes still to come on the stream.
    checkpoint_left: u64,
}

#[derive(Debug)]
struct Pending {
    request: Request,
    /// A ping, listing or reattach the caller did not make: its reply is
    /// not an event.
    internal: bool,
}

struct Connection {
    state: State,
    decoder: Decoder,
    writer: Writer,
    /// Failed attempts since the last welcome.
    attempt: u32,
    next_id: RequestId,
    pending: HashMap<RequestId, Pending>,
    attachments: BTreeMap<Uuid, Attachment>,
    /// The attachments held at the last loss, which reattach once a
    /// listing says who controls them; an attach made meanwhile is not
    /// among them.
    reattaching: Vec<Uuid>,
}

impl Connection {
    fn session_on(&self, stream: u32) -> Option<Uuid> {
        self.attachments.iter().find(|(_, attachment)| attachment.stream == Some(stream)).map(|(id, _)| *id)
    }

    /// Sends a message this client built, which always fits in a frame.
    fn send(&mut self, message: &ToDaemon) {
        self.writer.push_control(message.frame().expect("the client's own messages fit in a frame"));
    }

    fn send_request(&mut self, request: Request, internal: bool) -> Result<RequestId, SendError> {
        let id = self.next_id;
        let frame = ToDaemon::Request { id, request: request.clone() }
            .frame()
            .map_err(|_| SendError::TooLarge { bytes: request_size(&request) })?;
        self.next_id += 1;
        self.writer.push_control(frame);
        self.pending.insert(id, Pending { request, internal });
        Ok(id)
    }

    /// Reattaches every attachment once welcomed again: each one held as
    /// controller attaches as controller only if no other client has taken
    /// the session meanwhile, which a listing tells.
    fn reattach(&mut self) {
        self.reattaching = self.attachments.keys().copied().collect();
        if self.attachments.values().any(|attachment| attachment.mode == AttachMode::Control) {
            self.send_internal(Request::SessionList {});
        } else {
            self.reattach_as(None, Uuid::nil());
        }
    }

    /// Sends the attach of each session held at the loss. `holders`, from a listing, maps each session to
    /// the client controlling it, and `own` is this client's ID: a session
    /// held as controller attaches as controller only when it is listed and
    /// free or still this client's. Returns the sessions that reattach as
    /// viewers though they were held as controller.
    fn reattach_as(&mut self, holders: Option<&HashMap<Uuid, Option<Uuid>>>, own: Uuid) -> Vec<Uuid> {
        let mut demoted = Vec::new();
        let mut attaches = Vec::new();
        for session_id in std::mem::take(&mut self.reattaching) {
            // Forgotten, detached or removed while the listing was on its
            // way.
            let Some(attachment) = self.attachments.get_mut(&session_id) else { continue };
            let free = holders
                .and_then(|holders| holders.get(&session_id))
                .is_some_and(|holder| holder.is_none_or(|holder| holder == own));
            if attachment.mode == AttachMode::Control && !free {
                attachment.mode = AttachMode::View;
                demoted.push(session_id);
            }
            attaches.push(Request::SessionAttach { session_id, mode: attachment.mode });
        }
        for attach in attaches {
            self.send_internal(attach);
        }
        demoted
    }

    fn send_internal(&mut self, request: Request) {
        self.send_request(request, true).expect("internal requests fit in a frame");
    }
}

pub struct Client {
    identity: Identity,
    next_conn: u64,
    connections: BTreeMap<ConnId, Connection>,
    workspaces: HashMap<Uuid, ConnId>,
    events: VecDeque<Event>,
}

impl Client {
    pub fn new(identity: Identity) -> Self {
        Self {
            identity,
            next_conn: 1,
            connections: BTreeMap::new(),
            workspaces: HashMap::new(),
            events: VecDeque::new(),
        }
    }

    fn hello(&self) -> Hello {
        Hello {
            protocol: self.identity.protocol,
            client: self.identity.client.clone(),
            client_id: self.identity.client_id,
            role: self.identity.role,
            capabilities: self.identity.capabilities.clone(),
        }
    }

    fn handshake_writer(&self) -> Writer {
        let mut writer = Writer::new();
        writer.push_control(PREAMBLE.to_vec());
        writer.push_control(ToDaemon::Hello(self.hello()).frame().expect("hello fits in a frame"));
        writer
    }

    /// A new connection, with its preamble and `hello` queued. Open its
    /// transport next.
    pub fn connect(&mut self) -> ConnId {
        let conn = ConnId(self.next_conn);
        self.next_conn += 1;
        let connection = Connection {
            state: State::Handshaking,
            decoder: Decoder::new(),
            writer: self.handshake_writer(),
            attempt: 0,
            next_id: 1,
            pending: HashMap::new(),
            attachments: BTreeMap::new(),
            reattaching: Vec::new(),
        };
        self.connections.insert(conn, connection);
        conn
    }

    /// Starts again on a lost connection, with a fresh preamble and `hello`.
    /// Its attachments reattach once the daemon welcomes it.
    pub fn reconnect(&mut self, conn: ConnId) -> Result<(), SendError> {
        let writer = self.handshake_writer();
        let connection = self.connections.get_mut(&conn).ok_or(SendError::UnknownConnection)?;
        if !matches!(connection.state, State::Disconnected { .. }) {
            return Err(SendError::NotConnected);
        }
        connection.state = State::Handshaking;
        connection.decoder = Decoder::new();
        connection.writer = writer;
        Ok(())
    }

    /// The owner closed the connection: it is forgotten and never retried.
    pub fn close(&mut self, conn: ConnId) {
        if self.connections.contains_key(&conn) {
            self.fail_pending(conn, "connection closed");
            self.connections.remove(&conn);
            self.workspaces.retain(|_, owner| *owner != conn);
        }
    }

    /// The transport closed, or failed to open.
    pub fn closed(&mut self, conn: ConnId, now: Duration) {
        let Some(connection) = self.connections.get_mut(&conn) else { return };
        match connection.state {
            State::Handshaking | State::Connected { .. } => self.lose(conn, now, "connection closed".into()),
            State::Refused => connection.state = State::Closed,
            State::Disconnected { .. } | State::Closed => {}
        }
    }

    pub fn poll_transmit(&mut self, conn: ConnId) -> Option<Vec<u8>> {
        self.connections.get_mut(&conn)?.writer.next_frame()
    }

    pub fn poll_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }

    pub fn workspace(&self, conn: ConnId) -> Option<Uuid> {
        self.workspaces.iter().find(|(_, owner)| **owner == conn).map(|(workspace, _)| *workspace)
    }

    pub fn connection(&self, workspace: Uuid) -> Option<ConnId> {
        self.workspaces.get(&workspace).copied()
    }

    pub fn welcome(&self, conn: ConnId) -> Option<&Welcome> {
        match &self.connections.get(&conn)?.state {
            State::Connected { welcome, .. } => Some(welcome),
            _ => None,
        }
    }

    pub fn is_controller(&self, conn: ConnId, session_id: Uuid) -> bool {
        self.connections
            .get(&conn)
            .and_then(|connection| connection.attachments.get(&session_id))
            .is_some_and(|attachment| attachment.controller)
    }

    /// The stream the session is attached on, once the daemon has named it.
    pub fn stream(&self, conn: ConnId, session_id: Uuid) -> Option<u32> {
        self.connections.get(&conn)?.attachments.get(&session_id)?.stream
    }

    /// The output offset the session's screen holds.
    pub fn offset(&self, conn: ConnId, session_id: Uuid) -> Option<u64> {
        Some(self.connections.get(&conn)?.attachments.get(&session_id)?.held)
    }

    /// Sends a request; its reply arrives as [`Event::Reply`] with the
    /// returned id. `session.attach` and `session.detach` also start and
    /// end the session's screen.
    pub fn request(&mut self, conn: ConnId, request: Request) -> Result<RequestId, SendError> {
        let connection = self.connections.get_mut(&conn).ok_or(SendError::UnknownConnection)?;
        match &connection.state {
            State::Connected { welcome, .. } => {
                if request.minor() > welcome.protocol.minor {
                    return Err(SendError::Unsupported { minor: request.minor() });
                }
            }
            State::Refused if matches!(request, Request::DaemonRetire {} | Request::DaemonStop { .. }) => {}
            State::Refused => return Err(SendError::Refused),
            _ => return Err(SendError::NotConnected),
        }
        match &request {
            Request::SessionAttach { session_id, mode } => {
                if connection.attachments.contains_key(session_id) {
                    return Err(SendError::AlreadyAttached);
                }
                // A reattach still waiting on the listing is replaced by
                // this one: the session was forgotten or detached meanwhile.
                connection.reattaching.retain(|id| id != session_id);
                connection.attachments.insert(
                    *session_id,
                    Attachment { mode: *mode, stream: None, controller: false, held: 0, checkpoint_left: 0 },
                );
            }
            Request::SessionDetach { stream } => {
                let session = connection.session_on(*stream).ok_or(SendError::NotAttached)?;
                connection.attachments.remove(&session);
            }
            Request::SessionResize { session_id, .. } => {
                let attachment = connection.attachments.get(session_id).ok_or(SendError::NotAttached)?;
                if !attachment.controller {
                    return Err(SendError::NotController);
                }
            }
            _ => {}
        }
        connection.send_request(request, false)
    }

    /// The caller no longer shows the session: forget its attachment in
    /// any state, so it is never reattached, and detach it when connected
    /// and attached. An attach still on its way is detached once its reply
    /// names the stream. The session keeps running.
    pub fn forget(&mut self, conn: ConnId, session_id: Uuid) {
        let Some(connection) = self.connections.get_mut(&conn) else { return };
        let Some(attachment) = connection.attachments.remove(&session_id) else { return };
        if let (State::Connected { .. }, Some(stream)) = (&connection.state, attachment.stream) {
            connection.send_internal(Request::SessionDetach { stream });
        }
    }

    /// Terminal input for a session this connection controls. Input is
    /// never queued while disconnected, so it is never resent.
    pub fn input(&mut self, conn: ConnId, session_id: Uuid, bytes: &[u8]) -> Result<(), SendError> {
        let connection = self.connections.get_mut(&conn).ok_or(SendError::UnknownConnection)?;
        if !matches!(connection.state, State::Connected { .. }) {
            return Err(SendError::NotConnected);
        }
        let attachment = connection.attachments.get(&session_id).ok_or(SendError::NotAttached)?;
        let (true, Some(stream)) = (attachment.controller, attachment.stream) else {
            return Err(SendError::NotController);
        };
        connection.writer.push_data(stream, None, bytes.to_vec()).expect("attach streams are not 0");
        Ok(())
    }

    /// When [`Client::tick`] next has something to do.
    pub fn next_deadline(&self) -> Option<Duration> {
        self.connections
            .values()
            .filter_map(|connection| match connection.state {
                State::Connected { last_rx, last_ping, .. } => {
                    Some(last_rx.max(last_ping.unwrap_or_default()) + PING_AFTER)
                }
                State::Disconnected { due, signalled: false } => Some(due),
                _ => None,
            })
            .min()
    }

    /// Pings idle connections and reports reconnects that are due.
    pub fn tick(&mut self, now: Duration) {
        for (conn, connection) in &mut self.connections {
            match &mut connection.state {
                State::Connected { last_rx, last_ping, .. } => {
                    if now >= (*last_rx).max(last_ping.unwrap_or_default()) + PING_AFTER {
                        *last_ping = Some(now);
                        connection.send_internal(Request::Ping {});
                    }
                }
                State::Disconnected { due, signalled } if !*signalled && now >= *due => {
                    *signalled = true;
                    self.events.push_back(Event::ReconnectDue { conn: *conn });
                }
                _ => {}
            }
        }
    }

    /// Bytes received on the connection's transport.
    pub fn receive(&mut self, conn: ConnId, bytes: &[u8], now: Duration) {
        let Some(connection) = self.connections.get_mut(&conn) else { return };
        if !matches!(connection.state, State::Handshaking | State::Connected { .. } | State::Refused) {
            return;
        }
        connection.decoder.push(bytes);
        loop {
            let Some(connection) = self.connections.get_mut(&conn) else { return };
            if !matches!(connection.state, State::Handshaking | State::Connected { .. } | State::Refused) {
                return;
            }
            let frame = match connection.decoder.next_frame() {
                Ok(Some(frame)) => frame,
                Ok(None) => return,
                Err(error) => return self.protocol_error(conn, now, error.to_string()),
            };
            if let State::Connected { last_rx, .. } = &mut connection.state {
                *last_rx = now;
            }
            let result = match frame {
                Frame::Control(map) => match ToClient::decode(map) {
                    Ok(Received::Message(message)) => self.on_message(conn, message, now),
                    // R3.1: nothing but welcome or refuse comes first.
                    Ok(Received::Unsupported { t, .. } | Received::Ignored { t })
                        if matches!(self.conn_mut(conn).state, State::Handshaking) =>
                    {
                        Err(format!("{t} before welcome"))
                    }
                    Ok(Received::Unsupported { id, t }) => {
                        let error = ErrorBody::new(UNSUPPORTED, brief(&t));
                        self.conn_mut(conn).send(&ToDaemon::Reply { id, result: Err(error) });
                        Ok(())
                    }
                    Ok(Received::Ignored { .. }) => Ok(()),
                    Err(error) => Err(error.to_string()),
                },
                Frame::Data { stream, payload } => self.on_data(conn, stream, payload),
            };
            if let Err(message) = result {
                return self.protocol_error(conn, now, message);
            }
        }
    }

    fn conn_mut(&mut self, conn: ConnId) -> &mut Connection {
        self.connections.get_mut(&conn).expect("the connection exists")
    }

    fn on_message(&mut self, conn: ConnId, message: ToClient, now: Duration) -> Result<(), String> {
        let handshaking = matches!(self.conn_mut(conn).state, State::Handshaking);
        match message {
            ToClient::ProtocolError { message } => {
                self.lose(conn, now, format!("the daemon reported a protocol error: {message}"));
                Ok(())
            }
            ToClient::Welcome(welcome) if handshaking => self.on_welcome(conn, welcome, now),
            ToClient::Refuse(refuse) if handshaking => {
                self.conn_mut(conn).state = State::Refused;
                self.events.push_back(Event::Refused { conn, refuse });
                Ok(())
            }
            _ if handshaking => Err("a message before welcome".into()),
            ToClient::Welcome(_) | ToClient::Refuse(_) => Err("a second welcome or refuse".into()),
            ToClient::Reply { id, result } => {
                self.on_reply(conn, id, result);
                Ok(())
            }
            ToClient::Event(DaemonEvent::SessionCheckpoint(checkpoint)) => {
                let connection = self.conn_mut(conn);
                let Some(attachment) = connection.attachments.get_mut(&checkpoint.session_id) else {
                    return Ok(());
                };
                attachment.stream = Some(checkpoint.stream);
                attachment.held = checkpoint.offset;
                attachment.checkpoint_left = checkpoint.length;
                self.events.push_back(Event::Checkpoint {
                    conn,
                    session_id: checkpoint.session_id,
                    offset: checkpoint.offset,
                    length: checkpoint.length,
                    size: checkpoint.size,
                });
                Ok(())
            }
            ToClient::Event(event) => {
                match &event {
                    DaemonEvent::SessionChanged(changed) => self.on_changed(conn, changed),
                    // The daemon has ended the session: nothing reattaches it.
                    DaemonEvent::SessionRemoved { session_id } => {
                        self.conn_mut(conn).attachments.remove(session_id);
                    }
                    _ => {}
                }
                self.events.push_back(Event::Session { conn, event });
                Ok(())
            }
        }
    }

    fn on_welcome(&mut self, conn: ConnId, welcome: Welcome, now: Duration) -> Result<(), String> {
        let expected = negotiate(self.identity.protocol, welcome.daemon.protocol);
        if expected != Ok(welcome.protocol) {
            return Err(format!(
                "welcome agrees protocol {} with a daemon at {}",
                welcome.protocol, welcome.daemon.protocol
            ));
        }
        if let Some(extra) =
            welcome.capabilities.iter().find(|capability| !self.identity.capabilities.contains(capability))
        {
            return Err(format!("welcome agrees capability {extra}, which was not offered"));
        }
        let workspace = welcome.workspace.id;
        if let Some(&existing) = self.workspaces.get(&workspace).filter(|owner| **owner != conn) {
            self.close(conn);
            self.events.push_back(Event::Duplicate { conn, existing });
            return Ok(());
        }
        // The route may now reach another daemon than before.
        self.workspaces.retain(|_, owner| *owner != conn);
        self.workspaces.insert(workspace, conn);
        let connection = self.conn_mut(conn);
        connection.attempt = 0;
        connection.state = State::Connected { welcome: Box::new(welcome.clone()), last_rx: now, last_ping: None };
        connection.reattach();
        self.events.push_back(Event::Connected { conn, welcome });
        Ok(())
    }

    fn on_reply(&mut self, conn: ConnId, id: RequestId, result: Result<serde_json::Value, ErrorBody>) {
        let own = self.identity.client_id;
        let connection = self.conn_mut(conn);
        let Some(Pending { request, internal }) = connection.pending.remove(&id) else { return };
        let result = result.and_then(|value| {
            Reply::parse(&request, value).map_err(|error| ErrorBody::new("invalid-reply", error.to_string()))
        });
        if internal && matches!(request, Request::SessionList {}) {
            let holders: Option<HashMap<Uuid, Option<Uuid>>> = match &result {
                Ok(Reply::Sessions(sessions)) => Some(
                    sessions
                        .iter()
                        .map(|session| (session.session_id, session.controller.as_ref().map(|c| c.client_id)))
                        .collect(),
                ),
                _ => None,
            };
            for session_id in connection.reattach_as(holders.as_ref(), own) {
                self.events.push_back(Event::ControlLost { conn, session_id });
            }
            return;
        }
        if let Request::SessionAttach { session_id, mode } = request {
            match &result {
                Ok(Reply::Attached { stream }) => match connection.attachments.get_mut(&session_id) {
                    Some(attachment) => {
                        attachment.stream = Some(*stream);
                        // The newest control attach is the controller.
                        attachment.controller = mode == AttachMode::Control;
                    }
                    // Forgotten while the attach was on its way.
                    None => connection.send_internal(Request::SessionDetach { stream: *stream }),
                },
                Ok(_) => {}
                Err(error) => {
                    connection.attachments.remove(&session_id);
                    if internal {
                        self.events.push_back(Event::Detached { conn, session_id, error: error.clone() });
                    }
                }
            }
        }
        if !internal {
            self.events.push_back(Event::Reply { conn, id, result });
        }
    }

    fn on_changed(&mut self, conn: ConnId, changed: &SessionChanged) {
        let connection = self.conn_mut(conn);
        let Some(attachment) = connection.attachments.get_mut(&changed.session_id) else { return };
        let controls = attachment.stream.is_some()
            && changed.controller.as_ref().map(|controller| controller.stream) == attachment.stream;
        if attachment.controller && !controls {
            attachment.controller = false;
            // A reconnect must not take control back from the newer attach.
            attachment.mode = AttachMode::View;
            self.events.push_back(Event::ControlLost { conn, session_id: changed.session_id });
        } else if controls {
            attachment.controller = true;
        }
    }

    fn on_data(&mut self, conn: ConnId, stream: u32, payload: Vec<u8>) -> Result<(), String> {
        let connection = self.conn_mut(conn);
        // Output for a stream detached a moment ago is dropped.
        let Some(session_id) = connection.session_on(stream) else { return Ok(()) };
        let attachment = connection.attachments.get_mut(&session_id).expect("found by stream");
        if attachment.checkpoint_left > 0 {
            let length = u64::try_from(payload.len()).expect("a frame's length fits in u64");
            if length > attachment.checkpoint_left {
                return Err(format!("a data frame on stream {stream} runs past its checkpoint"));
            }
            attachment.checkpoint_left -= length;
            self.events.push_back(Event::Output { conn, session_id, bytes: payload });
            return Ok(());
        }
        let Some((offset, bytes)) = payload.split_first_chunk::<8>() else {
            return Err(format!("an output frame on stream {stream} has no offset"));
        };
        let offset = u64::from_be_bytes(*offset);
        let end = u64::try_from(bytes.len())
            .ok()
            .and_then(|length| offset.checked_add(length))
            .ok_or_else(|| format!("an output frame on stream {stream} has an offset past the largest"))?;
        if end <= attachment.held {
            return Ok(());
        }
        let skip = usize::try_from(attachment.held.saturating_sub(offset)).expect("the overlap is inside this chunk");
        attachment.held = end;
        self.events.push_back(Event::Output { conn, session_id, bytes: bytes[skip..].to_vec() });
        Ok(())
    }

    fn protocol_error(&mut self, conn: ConnId, now: Duration, message: String) {
        let brief = brief(&message);
        self.lose(conn, now, message);
        // After `lose`, so this is all that is left to write.
        self.conn_mut(conn).send(&ToDaemon::ProtocolError { message: brief });
    }

    fn fail_pending(&mut self, conn: ConnId, reason: &str) {
        let connection = self.conn_mut(conn);
        let mut pending: Vec<_> = connection.pending.drain().collect();
        pending.sort_by_key(|(id, _)| *id);
        for (id, pending) in pending {
            if !pending.internal {
                self.events.push_back(Event::Reply { conn, id, result: Err(ErrorBody::new(DISCONNECTED, reason)) });
            }
        }
    }

    fn lose(&mut self, conn: ConnId, now: Duration, reason: String) {
        self.fail_pending(conn, &reason);
        let connection = self.conn_mut(conn);
        connection.writer = Writer::new();
        if matches!(connection.state, State::Refused) {
            connection.state = State::Closed;
            self.events.push_back(Event::Disconnected { conn, reason, retry_in: None });
            return;
        }
        for attachment in connection.attachments.values_mut() {
            attachment.stream = None;
            attachment.controller = false;
            attachment.checkpoint_left = 0;
        }
        let retry_in = reconnect_delay(connection.attempt);
        connection.attempt += 1;
        connection.state = State::Disconnected { due: now + retry_in, signalled: false };
        self.events.push_back(Event::Disconnected { conn, reason, retry_in: Some(retry_in) });
    }
}

/// At most the first 200 characters of `text`, which may quote what the
/// daemon sent, so that a message echoing it always fits in a frame.
fn brief(text: &str) -> String {
    text.chars().take(200).collect()
}

/// Roughly how many bytes `request` takes as JSON, for [`SendError::TooLarge`].
fn request_size(request: &Request) -> usize {
    serde_json::to_vec(request).map_or(0, |json| json.len())
}

/// A refusal in the words the person reads (spec 011 R3.5). `client` and
/// `protocol` are this client's own; `scryned` is the path of the daemon's
/// binary on its machine, which the person updates when the daemon is the
/// older side.
pub fn refusal_message(client: &ClientInfo, protocol: ProtocolVersion, refuse: &Refuse, scryned: &str) -> String {
    let daemon = &refuse.daemon;
    let host = &refuse.workspace.host;
    let versions = format!(
        "This {} {} speaks scryned protocol {protocol}; {host} runs scryned {} (protocol {}).",
        client.name, client.version, daemon.version, daemon.protocol
    );
    let update = match refuse.update {
        Update::Daemon => format!(" Update {scryned} on {host}."),
        Update::Client => format!(" Update {}.", client.name),
    };
    let sessions = match refuse.sessions.len() {
        0 => String::new(),
        1 => format!(" 1 session is still running on scryned {}.", daemon.version),
        n => format!(" {n} sessions are still running on scryned {}.", daemon.version),
    };
    versions + &update + &sessions
}
