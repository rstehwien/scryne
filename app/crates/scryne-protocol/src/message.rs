//! Control messages (spec 011 R3, R4). Each is a JSON object naming itself
//! in `"t"`. Requests carry an `id`, unique per connection, and get exactly
//! one reply with it: `ok` with a `result`, or `error` with a `code` and
//! `message`. Events carry no `id`. A receiver ignores fields it does not
//! know; a message it does not know is answered `unsupported` when it has
//! an `id` and ignored when it has none.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::envelope::{FrameError, encode_control};
use crate::version::{ProtocolVersion, Update};

/// A JSON object the daemon stores and returns without reading it.
pub type Meta = Map<String, Value>;
/// The most bytes a session's `meta` takes as JSON. It bounds `meta` only:
/// argv, cwd and the number of sessions are not bounded, so a listing can
/// still be too large for a frame, and its reply is then `too-large`.
pub const MAX_META: usize = 4096;

/// `meta` is within [`MAX_META`].
pub fn meta_fits(meta: &Meta) -> bool {
    serde_json::to_vec(meta).is_ok_and(|json| json.len() <= MAX_META)
}
pub type RequestId = u64;

/// The error code for a request the receiver does not know.
pub const UNSUPPORTED: &str = "unsupported";
/// The error code for a known request whose fields do not parse.
pub const INVALID: &str = "invalid";
/// The error code for a confirmed `daemon.stop` when the daemon holds a
/// session the confirmation did not list.
pub const CHANGED: &str = "changed";
/// The error code for a reply that does not fit in a frame.
pub const TOO_LARGE: &str = "too-large";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Ui,
    Cli,
}

/// The client's first message. Its fields and meaning never change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: ProtocolVersion,
    pub client: ClientInfo,
    /// Kept per UI install.
    pub client_id: Uuid,
    pub role: Role,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonInfo {
    pub version: String,
    pub build: String,
    pub protocol: ProtocolVersion,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    pub id: Uuid,
    pub host: String,
    pub user: String,
    pub os: String,
    pub arch: String,
}

/// The daemon's answer when the levels match. Its fields and meaning never
/// change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub daemon: DaemonInfo,
    /// The agreed protocol.
    pub protocol: ProtocolVersion,
    pub workspace: WorkspaceInfo,
    /// The agreed capabilities.
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRef {
    pub id: Uuid,
    pub host: String,
}

/// A session as a refusal or `daemon.stop` lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub session_id: Uuid,
    #[serde(default)]
    pub meta: Meta,
    pub argv: Vec<String>,
    pub pid: u32,
}

/// The daemon's answer when the levels differ. Its fields and meaning never
/// change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Refuse {
    pub code: String,
    pub message: String,
    pub daemon: DaemonInfo,
    pub workspace: WorkspaceRef,
    pub update: Update,
    #[serde(default)]
    pub sessions: Vec<SessionSummary>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Size {
    /// The largest size a session takes (R4.2): its screen and scrollback
    /// are allocated at this width.
    pub const MAX: Size = Size { cols: 2000, rows: 1000 };

    /// Has cells, and is within [`Size::MAX`].
    pub fn is_valid(self) -> bool {
        (1..=Self::MAX.cols).contains(&self.cols) && (1..=Self::MAX.rows).contains(&self.rows)
    }

    /// Within [`Size::MAX`], and at least one cell each way.
    #[must_use]
    pub fn clamped(self) -> Size {
        Size { cols: self.cols.clamp(1, Self::MAX.cols), rows: self.rows.clamp(1, Self::MAX.rows) }
    }
}

/// What a watch rule's match says the session needs (spec 006).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WatchState {
    NeedsPermission,
    NeedsInput,
    NeedsAuth,
}

/// An output pattern that marks the session as needing attention (spec 006).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchRule {
    pub pattern: String,
    /// `needs-input` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<WatchState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

/// What the session was started as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    /// Started from an agent profile.
    pub agent: bool,
    /// The profile types a command into the shell.
    pub command: bool,
    /// The profile sets `monitor`.
    pub monitor: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionCreate {
    pub session_id: Uuid,
    pub argv: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub size: Size,
    #[serde(default)]
    pub watch: Vec<WatchRule>,
    #[serde(default)]
    pub setup: Setup,
    #[serde(default)]
    pub meta: Meta,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttachMode {
    Control,
    View,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatusAction {
    MarkRead,
    Dismiss,
    Clear,
    StartAgent,
}

/// A session's status (spec 006 R2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Unknown,
    Working,
    NeedsPermission,
    NeedsInput,
    NeedsAuth,
    Done,
    Error,
    Idle,
    Exited,
}

/// Where a status came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Shell,
    Report,
    Inferred,
    Pattern,
    Bell,
    Command,
    Typing,
    Exit,
    Manual,
}

/// What the Inbox and tooltips show of a session's status.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusSnapshot {
    pub state: Status,
    pub source: Source,
    /// The agent's message with its report.
    #[serde(default)]
    pub msg: Option<String>,
    /// The program the session runs, as identified.
    #[serde(default)]
    pub app: Option<String>,
    pub agent: bool,
    pub unread: bool,
    /// The `title` of the agent's latest report that gave one.
    #[serde(default)]
    pub title: Option<String>,
    /// Milliseconds since the status was entered.
    pub age_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exit {
    #[serde(default)]
    pub code: Option<i32>,
    #[serde(default)]
    pub signal: Option<i32>,
}

/// The attach a session takes input from. Stream IDs are unique across the
/// daemon's connections, so `stream` names one attach.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Controller {
    pub stream: u32,
    pub client_id: Uuid,
    pub client: ClientInfo,
}

/// A session as `session.list` and `session.created` describe it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub session_id: Uuid,
    pub argv: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    pub pid: u32,
    pub size: Size,
    pub status: StatusSnapshot,
    #[serde(default)]
    pub exit: Option<Exit>,
    #[serde(default)]
    pub meta: Meta,
    #[serde(default)]
    pub controller: Option<Controller>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionChanged {
    pub session_id: Uuid,
    pub status: StatusSnapshot,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub controller: Option<Controller>,
    #[serde(default)]
    pub exit: Option<Exit>,
}

/// A checkpoint follows on `stream`: the next `length` bytes of its data
/// frames, carried raw with no offset, written to a fresh emulator of
/// `size` reproduce the screen as of output offset `offset`. Output
/// from `offset` follows them. The daemon drops output still queued for the
/// stream before sending this, so no older output follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub session_id: Uuid,
    pub stream: u32,
    pub offset: u64,
    pub length: u64,
    /// The session's size: the emulator to write the checkpoint to.
    pub size: Size,
}

/// A request a client makes of a daemon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum Request {
    #[serde(rename = "session.create")]
    SessionCreate(SessionCreate),
    #[serde(rename = "session.list")]
    SessionList {},
    #[serde(rename = "session.attach")]
    SessionAttach { session_id: Uuid, mode: AttachMode },
    #[serde(rename = "session.detach")]
    SessionDetach { stream: u32 },
    /// Controller only.
    #[serde(rename = "session.resize")]
    SessionResize { session_id: Uuid, size: Size },
    /// Hang up the process group, then kill it after 3 s.
    #[serde(rename = "session.end")]
    SessionEnd { session_id: Uuid },
    #[serde(rename = "session.status")]
    SessionStatus { session_id: Uuid, action: StatusAction },
    #[serde(rename = "session.clear")]
    SessionClear { session_id: Uuid },
    #[serde(rename = "session.meta")]
    SessionMeta { session_id: Uuid, meta: Meta },
    /// Without `confirm`, the sessions it would end; with it, ends them
    /// and exits. With `confirm` and `sessions`, the IDs the person was
    /// shown, a daemon holding any other session replies `changed` and
    /// stops nothing. Its fields and meaning never change.
    #[serde(rename = "daemon.stop")]
    DaemonStop {
        #[serde(default)]
        confirm: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sessions: Option<Vec<Uuid>>,
    },
    /// After `refuse`: take no new sessions and exit once the last ends.
    /// Its fields and meaning never change.
    #[serde(rename = "daemon.retire")]
    DaemonRetire {},
    #[serde(rename = "ping")]
    Ping {},
}

/// The name of every request in this protocol.
pub const REQUEST_NAMES: [&str; 12] = [
    "session.create",
    "session.list",
    "session.attach",
    "session.detach",
    "session.resize",
    "session.end",
    "session.status",
    "session.clear",
    "session.meta",
    "daemon.stop",
    "daemon.retire",
    "ping",
];

impl Request {
    pub fn name(&self) -> &'static str {
        match self {
            Self::SessionCreate(_) => "session.create",
            Self::SessionList {} => "session.list",
            Self::SessionAttach { .. } => "session.attach",
            Self::SessionDetach { .. } => "session.detach",
            Self::SessionResize { .. } => "session.resize",
            Self::SessionEnd { .. } => "session.end",
            Self::SessionStatus { .. } => "session.status",
            Self::SessionClear { .. } => "session.clear",
            Self::SessionMeta { .. } => "session.meta",
            Self::DaemonStop { .. } => "daemon.stop",
            Self::DaemonRetire {} => "daemon.retire",
            Self::Ping {} => "ping",
        }
    }

    /// The minor of the current major that introduced this request. Neither
    /// side sends a message newer than the agreed minor.
    pub fn minor(&self) -> u16 {
        1
    }
}

/// An event the daemon sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum DaemonEvent {
    #[serde(rename = "session.changed")]
    SessionChanged(SessionChanged),
    #[serde(rename = "session.created")]
    SessionCreated(SessionInfo),
    #[serde(rename = "session.removed")]
    SessionRemoved { session_id: Uuid },
    #[serde(rename = "session.checkpoint")]
    SessionCheckpoint(Checkpoint),
}

/// The name of every event in this protocol.
pub const EVENT_NAMES: [&str; 4] = ["session.changed", "session.created", "session.removed", "session.checkpoint"];

/// A reply's result, typed by the request it answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// `session.create`.
    Session(Box<SessionInfo>),
    /// `session.list`.
    Sessions(Vec<SessionInfo>),
    /// `session.attach`.
    Attached { stream: u32 },
    /// `daemon.stop`: the sessions it ends, or would end.
    Stopping(Vec<SessionSummary>),
    /// `daemon.retire`: how many sessions the daemon still runs.
    Retired { sessions: u32 },
    /// Every other request.
    Done,
}

#[derive(Deserialize, Serialize)]
struct Sessions<T> {
    sessions: T,
}

#[derive(Deserialize, Serialize)]
struct Attached {
    stream: u32,
}

impl Reply {
    pub fn parse(request: &Request, result: Value) -> Result<Self, serde_json::Error> {
        Ok(match request {
            Request::SessionCreate(_) => Self::Session(Box::new(serde_json::from_value(result)?)),
            Request::SessionList {} => Self::Sessions(serde_json::from_value::<Sessions<_>>(result)?.sessions),
            Request::SessionAttach { .. } => {
                Self::Attached { stream: serde_json::from_value::<Attached>(result)?.stream }
            }
            Request::DaemonStop { .. } => Self::Stopping(serde_json::from_value::<Sessions<_>>(result)?.sessions),
            Request::DaemonRetire {} => {
                Self::Retired { sessions: serde_json::from_value::<Sessions<_>>(result)?.sessions }
            }
            _ => Self::Done,
        })
    }

    /// The `result` that carries this reply.
    pub fn to_result(&self) -> Value {
        let value = match self {
            Self::Session(info) => serde_json::to_value(info),
            Self::Sessions(sessions) => serde_json::to_value(Sessions { sessions }),
            Self::Attached { stream } => serde_json::to_value(Attached { stream: *stream }),
            Self::Stopping(sessions) => serde_json::to_value(Sessions { sessions }),
            Self::Retired { sessions } => serde_json::to_value(Sessions { sessions }),
            Self::Done => Ok(Value::Object(Map::new())),
        };
        value.expect("replies always serialize")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: String,
    #[serde(default)]
    pub message: String,
}

impl ErrorBody {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

/// What a client sends.
#[derive(Clone, Debug, PartialEq)]
pub enum ToDaemon {
    Hello(Hello),
    Request {
        id: RequestId,
        request: Request,
    },
    /// The reply to a message from the daemon that had an `id`.
    Reply {
        id: RequestId,
        result: Result<Value, ErrorBody>,
    },
    /// Sent before closing a connection the other side broke.
    ProtocolError {
        message: String,
    },
}

/// What a daemon sends.
#[derive(Clone, Debug, PartialEq)]
pub enum ToClient {
    Welcome(Welcome),
    Refuse(Refuse),
    Reply { id: RequestId, result: Result<Value, ErrorBody> },
    Event(DaemonEvent),
    ProtocolError { message: String },
}

/// A decoded control message.
#[derive(Clone, Debug, PartialEq)]
pub enum Received<T> {
    Message(T),
    /// A message this side does not know, with an `id`: reply `unsupported`.
    Unsupported {
        id: RequestId,
        t: String,
    },
    /// A message this side does not know, with no `id`.
    Ignored {
        t: String,
    },
}

/// A control message that is not one this side can act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    pub t: Option<String>,
    /// The message's `id`, when it had one: a known request that fails to
    /// parse is answered `invalid` with it.
    pub id: Option<RequestId>,
    pub message: String,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.t {
            Some(t) => write!(f, "bad {t} message: {}", self.message),
            None => write!(f, "bad message: {}", self.message),
        }
    }
}

impl std::error::Error for DecodeError {}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => unreachable!("messages serialize as objects"),
    }
}

fn tagged<T: Serialize>(t: &str, body: &T) -> Map<String, Value> {
    let mut map = object(serde_json::to_value(body).expect("messages always serialize"));
    map.insert("t".into(), t.into());
    map
}

fn reply(id: RequestId, result: &Result<Value, ErrorBody>) -> Map<String, Value> {
    let mut map = match result {
        Ok(value) => {
            let mut map = Map::new();
            map.insert("t".into(), "ok".into());
            map.insert("result".into(), value.clone());
            map
        }
        Err(error) => tagged("error", error),
    };
    map.insert("id".into(), id.into());
    map
}

fn protocol_error(message: &str) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("t".into(), "protocol-error".into());
    map.insert("message".into(), message.into());
    map
}

/// The `t` and `id` of a message.
struct Head {
    t: String,
    id: Option<RequestId>,
}

impl Head {
    fn read(map: &Map<String, Value>) -> Result<Self, DecodeError> {
        let id = match map.get("id") {
            None => None,
            Some(id) => Some(id.as_u64().ok_or_else(|| DecodeError {
                t: None,
                id: None,
                message: "id is not an unsigned integer".into(),
            })?),
        };
        let t = map.get("t").and_then(Value::as_str).ok_or_else(|| DecodeError {
            t: None,
            id,
            message: "no \"t\" string".into(),
        })?;
        Ok(Self { t: t.to_owned(), id })
    }

    fn error(&self, message: String) -> DecodeError {
        DecodeError { t: Some(self.t.clone()), id: self.id, message }
    }

    fn parse<T: DeserializeOwned>(&self, map: Map<String, Value>) -> Result<T, DecodeError> {
        serde_json::from_value(Value::Object(map)).map_err(|error| self.error(error.to_string()))
    }

    fn id(&self) -> Result<RequestId, DecodeError> {
        self.id.ok_or_else(|| self.error("no id".into()))
    }

    /// `ok`, `error` and `protocol-error`, which both sides send.
    fn common(&self, mut map: Map<String, Value>) -> Result<Option<Common>, DecodeError> {
        Ok(Some(match self.t.as_str() {
            "ok" => Common::Reply {
                id: self.id()?,
                result: Ok(map.remove("result").unwrap_or_else(|| Value::Object(Map::new()))),
            },
            "error" => Common::Reply { id: self.id()?, result: Err(self.parse(map)?) },
            "protocol-error" => Common::ProtocolError {
                message: map.get("message").and_then(Value::as_str).unwrap_or_default().to_owned(),
            },
            _ => return Ok(None),
        }))
    }

    fn unknown<T>(self) -> Received<T> {
        match self.id {
            Some(id) => Received::Unsupported { id, t: self.t },
            None => Received::Ignored { t: self.t },
        }
    }
}

enum Common {
    Reply { id: RequestId, result: Result<Value, ErrorBody> },
    ProtocolError { message: String },
}

/// A control message either side sends.
pub trait Encode {
    fn encode(&self) -> Map<String, Value>;

    /// The control frame that carries the message.
    fn frame(&self) -> Result<Vec<u8>, FrameError> {
        encode_control(&self.encode())
    }
}

impl Encode for ToDaemon {
    fn encode(&self) -> Map<String, Value> {
        match self {
            Self::Hello(hello) => tagged("hello", hello),
            Self::Request { id, request } => {
                let mut map = object(serde_json::to_value(request).expect("requests always serialize"));
                map.insert("id".into(), (*id).into());
                map
            }
            Self::Reply { id, result } => reply(*id, result),
            Self::ProtocolError { message } => protocol_error(message),
        }
    }
}

impl ToDaemon {
    pub fn decode(map: Map<String, Value>) -> Result<Received<Self>, DecodeError> {
        let head = Head::read(&map)?;
        if head.t == "hello" {
            return Ok(Received::Message(Self::Hello(head.parse(map)?)));
        }
        if REQUEST_NAMES.contains(&head.t.as_str()) {
            let id = head.id()?;
            return Ok(Received::Message(Self::Request { id, request: head.parse(map)? }));
        }
        Ok(match head.common(map)? {
            Some(Common::Reply { id, result }) => Received::Message(Self::Reply { id, result }),
            Some(Common::ProtocolError { message }) => Received::Message(Self::ProtocolError { message }),
            None => head.unknown(),
        })
    }
}

impl Encode for ToClient {
    fn encode(&self) -> Map<String, Value> {
        match self {
            Self::Welcome(welcome) => tagged("welcome", welcome),
            Self::Refuse(refuse) => tagged("refuse", refuse),
            Self::Reply { id, result } => reply(*id, result),
            Self::Event(event) => object(serde_json::to_value(event).expect("events always serialize")),
            Self::ProtocolError { message } => protocol_error(message),
        }
    }
}

impl ToClient {
    pub fn decode(map: Map<String, Value>) -> Result<Received<Self>, DecodeError> {
        let head = Head::read(&map)?;
        let message = match head.t.as_str() {
            "welcome" => Self::Welcome(head.parse(map)?),
            "refuse" => Self::Refuse(head.parse(map)?),
            t if EVENT_NAMES.contains(&t) => Self::Event(head.parse(map)?),
            _ => match head.common(map)? {
                Some(Common::Reply { id, result }) => Self::Reply { id, result },
                Some(Common::ProtocolError { message }) => Self::ProtocolError { message },
                None => return Ok(head.unknown()),
            },
        };
        Ok(Received::Message(message))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::version::PROTOCOL;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn map(value: Value) -> Map<String, Value> {
        object(value)
    }

    #[test]
    fn a_size_is_valid_with_cells_up_to_the_largest_and_clamps_to_it() {
        let max = Size::MAX;
        assert!(Size { cols: 1, rows: 1 }.is_valid() && max.is_valid());
        for size in
            [Size { cols: 0, rows: 5 }, Size { cols: max.cols + 1, rows: 5 }, Size { cols: 5, rows: max.rows + 1 }]
        {
            assert!(!size.is_valid(), "{size:?}");
            assert!(size.clamped().is_valid(), "{size:?}");
        }
        assert_eq!(Size { cols: u16::MAX, rows: 30 }.clamped(), Size { cols: max.cols, rows: 30 });
    }

    fn snapshot() -> StatusSnapshot {
        StatusSnapshot {
            state: Status::NeedsPermission,
            source: Source::Report,
            msg: Some("Allow edit?".into()),
            app: Some("claude".into()),
            agent: true,
            unread: true,
            title: Some("Fix the parser".into()),
            age_ms: 1500,
        }
    }

    fn info() -> SessionInfo {
        SessionInfo {
            session_id: id(1),
            argv: vec!["bash".into()],
            cwd: Some("/tmp".into()),
            pid: 42,
            size: Size { cols: 80, rows: 24 },
            status: snapshot(),
            exit: None,
            meta: map(json!({"label": "shell"})),
            controller: Some(Controller {
                stream: 3,
                client_id: id(9),
                client: ClientInfo { name: "scryne".into(), version: "0.1.0".into() },
            }),
        }
    }

    fn every_request() -> Vec<Request> {
        vec![
            Request::SessionCreate(SessionCreate {
                session_id: id(1),
                argv: vec!["claude".into()],
                cwd: Some("/src".into()),
                env: BTreeMap::from([("A".into(), "1".into())]),
                size: Size { cols: 100, rows: 30 },
                watch: vec![WatchRule {
                    pattern: "\\? $".into(),
                    state: Some(WatchState::NeedsAuth),
                    until: Some("ok".into()),
                }],
                setup: Setup { agent: true, command: false, monitor: true },
                meta: map(json!({"icon": "robot"})),
            }),
            Request::SessionList {},
            Request::SessionAttach { session_id: id(1), mode: AttachMode::View },
            Request::SessionDetach { stream: 4 },
            Request::SessionResize { session_id: id(1), size: Size { cols: 1, rows: 2 } },
            Request::SessionEnd { session_id: id(1) },
            Request::SessionStatus { session_id: id(1), action: StatusAction::StartAgent },
            Request::SessionClear { session_id: id(1) },
            Request::SessionMeta { session_id: id(1), meta: map(json!({"label": "x"})) },
            Request::DaemonStop { confirm: true, sessions: Some(vec![id(1)]) },
            Request::DaemonRetire {},
            Request::Ping {},
        ]
    }

    fn every_event() -> Vec<DaemonEvent> {
        vec![
            DaemonEvent::SessionChanged(SessionChanged {
                session_id: id(1),
                status: snapshot(),
                title: Some("vim".into()),
                cwd: Some("/src".into()),
                controller: None,
                exit: Some(Exit { code: Some(1), signal: None }),
            }),
            DaemonEvent::SessionCreated(info()),
            DaemonEvent::SessionRemoved { session_id: id(1) },
            DaemonEvent::SessionCheckpoint(Checkpoint {
                session_id: id(1),
                stream: 2,
                offset: 77,
                length: 900,
                size: Size { cols: 80, rows: 24 },
            }),
        ]
    }

    fn hello() -> Hello {
        Hello {
            protocol: PROTOCOL,
            client: ClientInfo { name: "scry".into(), version: "0.1.0".into() },
            client_id: id(5),
            role: Role::Cli,
            capabilities: vec!["x".into()],
        }
    }

    fn daemon() -> DaemonInfo {
        DaemonInfo { version: "0.1.3".into(), build: "abc".into(), protocol: PROTOCOL }
    }

    fn welcome() -> Welcome {
        Welcome {
            daemon: daemon(),
            protocol: PROTOCOL,
            workspace: WorkspaceInfo {
                id: id(7),
                host: "ubuntu".into(),
                user: "me".into(),
                os: "linux".into(),
                arch: "x86_64".into(),
            },
            capabilities: vec![],
        }
    }

    fn refuse() -> Refuse {
        Refuse {
            code: "version".into(),
            message: "levels differ".into(),
            daemon: daemon(),
            workspace: WorkspaceRef { id: id(7), host: "ubuntu".into() },
            update: Update::Daemon,
            sessions: vec![SessionSummary { session_id: id(1), meta: Meta::new(), argv: vec!["bash".into()], pid: 9 }],
        }
    }

    fn round_trip_daemon(message: ToDaemon) {
        let encoded = message.encode();
        assert_eq!(ToDaemon::decode(encoded.clone()), Ok(Received::Message(message)), "{encoded:?}");
    }

    fn round_trip_client(message: ToClient) {
        let encoded = message.encode();
        assert_eq!(ToClient::decode(encoded.clone()), Ok(Received::Message(message)), "{encoded:?}");
    }

    #[test]
    fn every_message_round_trips() {
        round_trip_daemon(ToDaemon::Hello(hello()));
        for (n, request) in every_request().into_iter().enumerate() {
            round_trip_daemon(ToDaemon::Request { id: u64::try_from(n).unwrap(), request });
        }
        round_trip_daemon(ToDaemon::Reply { id: 3, result: Err(ErrorBody::new(UNSUPPORTED, "no")) });
        round_trip_daemon(ToDaemon::ProtocolError { message: "bad".into() });
        round_trip_client(ToClient::Welcome(welcome()));
        round_trip_client(ToClient::Refuse(refuse()));
        round_trip_client(ToClient::Reply { id: 1, result: Ok(json!({"stream": 2})) });
        round_trip_client(ToClient::Reply { id: 1, result: Err(ErrorBody::new("gone", "no session")) });
        round_trip_client(ToClient::ProtocolError { message: "bad".into() });
        for event in every_event() {
            round_trip_client(ToClient::Event(event));
        }
    }

    #[test]
    fn names_are_the_wire_names() {
        let requests = every_request();
        assert_eq!(requests.len(), REQUEST_NAMES.len());
        for (request, name) in requests.iter().zip(REQUEST_NAMES) {
            assert_eq!(request.name(), name);
            assert_eq!(ToDaemon::Request { id: 1, request: request.clone() }.encode()["t"], name);
        }
        let events = every_event();
        assert_eq!(events.len(), EVENT_NAMES.len());
        for (event, name) in events.into_iter().zip(EVENT_NAMES) {
            assert_eq!(ToClient::Event(event).encode()["t"], name);
        }
    }

    #[test]
    fn wire_shapes() {
        assert_eq!(
            Value::Object(ToDaemon::Request { id: 4, request: Request::SessionEnd { session_id: id(1) } }.encode()),
            json!({"t": "session.end", "id": 4, "session_id": "00000000-0000-0000-0000-000000000001"})
        );
        assert_eq!(
            Value::Object(ToClient::Reply { id: 4, result: Err(ErrorBody::new("unsupported", "x")) }.encode()),
            json!({"t": "error", "id": 4, "code": "unsupported", "message": "x"})
        );
        assert_eq!(
            Value::Object(ToClient::Reply { id: 4, result: Ok(json!({})) }.encode()),
            json!({"t": "ok", "id": 4, "result": {}})
        );
        let hello = Value::Object(ToDaemon::Hello(hello()).encode());
        assert_eq!(hello["protocol"], json!({"major": 0, "minor": 1}));
        assert_eq!(hello["role"], "cli");
        let status = serde_json::to_value(snapshot()).unwrap();
        assert_eq!(status["state"], "needs-permission");
        assert_eq!(status["source"], "report");
    }

    #[test]
    fn stop_names_the_sessions_it_confirms_only_when_given() {
        let listing = ToDaemon::Request { id: 1, request: Request::DaemonStop { confirm: false, sessions: None } };
        assert_eq!(Value::Object(listing.encode()), json!({"t": "daemon.stop", "id": 1, "confirm": false}));
        let old = json!({"t": "daemon.stop", "id": 2, "confirm": true});
        assert_eq!(
            ToDaemon::decode(old.as_object().unwrap().clone()),
            Ok(Received::Message(ToDaemon::Request {
                id: 2,
                request: Request::DaemonStop { confirm: true, sessions: None }
            }))
        );
    }

    #[test]
    fn meta_is_at_most_4_kib_of_json() {
        let fits = map(json!({"label": "x".repeat(MAX_META - 20)}));
        assert!(meta_fits(&fits), "{}", serde_json::to_vec(&fits).unwrap().len());
        let over = map(json!({"label": "x".repeat(MAX_META)}));
        assert!(!meta_fits(&over));
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let mut hello = ToDaemon::Hello(hello()).encode();
        hello.insert("future".into(), json!({"x": 1}));
        assert_eq!(ToDaemon::decode(hello), Ok(Received::Message(ToDaemon::Hello(self::hello()))));
        let mut welcome = ToClient::Welcome(welcome()).encode();
        welcome.insert("future".into(), json!(1));
        welcome["workspace"].as_object_mut().unwrap().insert("zone".into(), json!("z"));
        assert_eq!(ToClient::decode(welcome), Ok(Received::Message(ToClient::Welcome(self::welcome()))));
        let list = map(json!({"t": "session.list", "id": 2, "filter": "all"}));
        assert_eq!(
            ToDaemon::decode(list),
            Ok(Received::Message(ToDaemon::Request { id: 2, request: Request::SessionList {} }))
        );
    }

    #[test]
    fn unknown_messages_with_an_id_are_unsupported_and_without_are_ignored() {
        assert_eq!(
            ToDaemon::decode(map(json!({"t": "session.fly", "id": 9}))),
            Ok(Received::Unsupported { id: 9, t: "session.fly".into() })
        );
        assert_eq!(
            ToClient::decode(map(json!({"t": "daemon.reboot", "id": 1}))),
            Ok(Received::Unsupported { id: 1, t: "daemon.reboot".into() })
        );
        assert_eq!(
            ToClient::decode(map(json!({"t": "session.moved"}))),
            Ok(Received::Ignored { t: "session.moved".into() })
        );
    }

    #[test]
    fn a_known_request_that_does_not_parse_keeps_its_id() {
        let error = ToDaemon::decode(map(json!({"t": "session.end", "id": 3}))).unwrap_err();
        assert_eq!((error.t.as_deref(), error.id), (Some("session.end"), Some(3)));
        let error = ToDaemon::decode(map(json!({"t": "session.list"}))).unwrap_err();
        assert_eq!(error.id, None, "a request needs an id");
        assert!(ToDaemon::decode(map(json!({"id": 3}))).is_err(), "a message needs a t");
    }

    #[test]
    fn replies_parse_by_request() {
        for request in every_request() {
            let reply = match &request {
                Request::SessionCreate(_) => Reply::Session(Box::new(info())),
                Request::SessionList {} => Reply::Sessions(vec![info()]),
                Request::SessionAttach { .. } => Reply::Attached { stream: 6 },
                Request::DaemonStop { .. } => Reply::Stopping(refuse().sessions),
                Request::DaemonRetire {} => Reply::Retired { sessions: 2 },
                _ => Reply::Done,
            };
            assert_eq!(Reply::parse(&request, reply.to_result()).unwrap(), reply, "{}", request.name());
        }
        assert!(
            Reply::parse(&Request::SessionAttach { session_id: id(1), mode: AttachMode::View }, json!({})).is_err()
        );
    }
}
