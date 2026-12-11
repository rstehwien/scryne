//! JSON-RPC 2.0 as the protocol profiles it: string request IDs, object
//! parameters, bounded batches, server events and the error object.

use std::collections::{HashSet, VecDeque};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::json::{self, Object, ParseError};
use crate::types::{Id, optional};

/// Application error kinds, each with its code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    Unauthenticated,
    Incompatible,
    InvalidState,
    NotFound,
    Conflict,
    Limit,
    Deadline,
    Cancelled,
    UnknownOutcome,
    Unstable,
    HistoryLost,
    Unsupported,
    PermissionDenied,
    Io,
    Draining,
    OperationMismatch,
    /// Parameters a method refuses with a reason it describes: the one
    /// -32602 error that carries `data` (`daemon.saveSettings`' invalid
    /// text, its `details` a `SettingsError`).
    Invalid,
}

impl ErrorKind {
    pub fn code(self) -> i64 {
        match self {
            Self::Unauthenticated => -32001,
            Self::Incompatible => -32002,
            Self::InvalidState => -32003,
            Self::NotFound => -32004,
            Self::Conflict => -32005,
            Self::Limit => -32006,
            Self::Deadline => -32007,
            Self::Cancelled => -32008,
            Self::UnknownOutcome => -32009,
            Self::Unstable => -32010,
            Self::HistoryLost => -32011,
            Self::Unsupported => -32012,
            Self::PermissionDenied => -32013,
            Self::Io => -32014,
            Self::Draining => -32015,
            Self::OperationMismatch => -32016,
            Self::Invalid => INVALID_PARAMS,
        }
    }

    /// The retry rule an error of this kind carries unless a method says
    /// otherwise.
    pub fn retry(self) -> Retry {
        match self {
            Self::Conflict | Self::HistoryLost | Self::InvalidState => Retry::Resync,
            Self::Deadline | Self::UnknownOutcome => Retry::QueryOperation,
            Self::Limit | Self::Unstable | Self::Io => Retry::Backoff,
            _ => Retry::Never,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Retry {
    Never,
    QueryOperation,
    Resync,
    Backoff,
}

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

/// The most bytes of an error message.
pub const MESSAGE_BYTES: usize = 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorData {
    pub kind: ErrorKind,
    pub retry: Retry,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub operation_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub details: Option<Object>,
}

/// A JSON-RPC error object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub data: Option<Box<ErrorData>>,
}

impl RpcError {
    /// A standard error, which carries no data.
    pub fn standard(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: bounded(message.into()), data: None }
    }

    /// An application error with its kind's default retry rule.
    pub fn app(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            code: kind.code(),
            message: bounded(message.into()),
            data: Some(Box::new(ErrorData { kind, retry: kind.retry(), operation_id: None, details: None })),
        }
    }

    #[must_use]
    pub fn with_details(mut self, details: Value) -> Self {
        if let (Some(data), Value::Object(details)) = (&mut self.data, details) {
            data.details = Some(details);
        }
        self
    }

    #[must_use]
    pub fn with_retry(mut self, retry: Retry) -> Self {
        if let Some(data) = &mut self.data {
            data.retry = retry;
        }
        self
    }

    #[must_use]
    pub fn with_operation(mut self, operation_id: &Id) -> Self {
        if let Some(data) = &mut self.data {
            data.operation_id = Some(operation_id.clone());
        }
        self
    }

    pub fn kind(&self) -> Option<ErrorKind> {
        self.data.as_ref().map(|data| data.kind)
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::standard(INVALID_PARAMS, message)
    }

    pub fn method_not_found() -> Self {
        Self::standard(METHOD_NOT_FOUND, "Method not found")
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for RpcError {}

/// `message` cut to [`MESSAGE_BYTES`] at a character boundary.
fn bounded(mut message: String) -> String {
    if message.len() > MESSAGE_BYTES {
        let mut end = MESSAGE_BYTES;
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        message.truncate(end);
    }
    message
}

/// A WebSocket close code the protocol uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CloseCode {
    Normal = 1000,
    Protocol = 1002,
    InvalidData = 1007,
    Policy = 1008,
    TooBig = 1009,
    ServerFault = 1011,
}

impl CloseCode {
    pub fn code(self) -> u16 {
        self as u16
    }
}

/// A close the receiver must perform, with a descriptive reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Close {
    pub code: CloseCode,
    pub reason: String,
}

impl Close {
    pub fn new(code: CloseCode, reason: impl Into<String>) -> Self {
        Self { code, reason: reason.into() }
    }
}

/// A request from a client.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: Id,
    pub method: String,
    pub params: Object,
}

impl Request {
    pub fn to_value(&self) -> Value {
        json!({"jsonrpc": "2.0", "id": self.id, "method": self.method, "params": self.params})
    }
}

/// A response to one request.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// `None` answers a message whose request could not be identified.
    pub id: Option<Id>,
    pub outcome: Result<Value, RpcError>,
}

impl Response {
    pub fn ok(id: Id, result: Value) -> Self {
        Self { id: Some(id), outcome: Ok(result) }
    }

    pub fn error(id: Option<Id>, error: RpcError) -> Self {
        Self { id, outcome: Err(error) }
    }

    pub fn to_value(&self) -> Value {
        match &self.outcome {
            Ok(result) => json!({"jsonrpc": "2.0", "id": self.id, "result": result}),
            Err(error) => json!({"jsonrpc": "2.0", "id": self.id, "error": error}),
        }
    }
}

/// A server notification: an `event.*` method.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub method: String,
    pub params: Object,
}

impl Event {
    pub fn to_value(&self) -> Value {
        json!({"jsonrpc": "2.0", "method": self.method, "params": self.params})
    }
}

/// One member of a client message.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Request(Request),
    /// A notification from a client: no reply and no effect.
    Notification(String),
    /// A member that is not a valid request; its error is the reply.
    Invalid(Response),
}

/// What a text message from a client asks of the daemon.
#[derive(Clone, Debug, PartialEq)]
pub enum Inbound {
    /// One request or notification, or a batch of them; replies to a batch
    /// go in one array, after every member's admission.
    Items { batch: bool, items: Vec<Item> },
    /// The message was rejected as a whole; send this reply.
    Reply(Response),
    /// Close the connection without dispatching anything.
    Close(Close),
}

/// The wire bounds a message is checked against before dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireBounds {
    pub text_message_bytes: usize,
    pub json_depth: usize,
    pub batch_items: usize,
}

impl Default for WireBounds {
    fn default() -> Self {
        Self { text_message_bytes: 1_048_576, json_depth: 32, batch_items: 16 }
    }
}

/// Classifies a client's text message. Duplicate keys and excess nesting are
/// parse errors; a batch's duplicate request IDs close the connection.
pub fn decode_inbound(text: &str, bounds: WireBounds) -> Inbound {
    if text.len() > bounds.text_message_bytes {
        return Inbound::Close(Close::new(CloseCode::TooBig, "text message exceeds textMessageBytes"));
    }
    let value = match json::parse(text, bounds.json_depth) {
        Ok(value) => value,
        Err(error) => {
            let message = match error {
                ParseError::Syntax(_) => "Invalid JSON".to_string(),
                other => format!("Invalid JSON: {other}"),
            };
            return Inbound::Reply(Response::error(None, RpcError::standard(PARSE_ERROR, message)));
        }
    };
    let (batch, members) = match value {
        Value::Array(members) => (true, members),
        other => (false, vec![other]),
    };
    if batch && members.is_empty() {
        return Inbound::Reply(Response::error(None, RpcError::standard(INVALID_REQUEST, "Empty batch")));
    }
    if batch && members.len() > bounds.batch_items {
        return Inbound::Reply(Response::error(None, RpcError::standard(INVALID_REQUEST, "Batch exceeds batchItems")));
    }
    let items: Vec<Item> = members.into_iter().map(|member| member_item(member, batch)).collect();
    let mut seen = HashSet::new();
    for item in &items {
        if let Item::Request(request) = item
            && !seen.insert(&request.id)
        {
            return Inbound::Close(Close::new(CloseCode::Policy, "duplicate request ID in a batch"));
        }
    }
    Inbound::Items { batch, items }
}

fn member_item(member: Value, batch: bool) -> Item {
    let invalid = |id: Option<Id>, message: &str| {
        Item::Invalid(Response::error(id, RpcError::standard(INVALID_REQUEST, message)))
    };
    let Value::Object(mut object) = member else {
        return invalid(None, "Invalid request: not an object");
    };
    let id = match object.remove("id") {
        None => None,
        Some(Value::String(id)) => match Id::new(id) {
            Ok(id) => Some(id),
            Err(_) => return invalid(None, "Invalid request: id is not an Id"),
        },
        Some(_) => return invalid(None, "Invalid request: id is not a string"),
    };
    if object.get("jsonrpc") != Some(&Value::String("2.0".into())) {
        return invalid(id, "Invalid request: jsonrpc must be \"2.0\"");
    }
    let Some(Value::String(method)) = object.remove("method") else {
        return invalid(id, "Invalid request: method must be a string");
    };
    let Some(id) = id else {
        return Item::Notification(method);
    };
    let Some(Value::Object(params)) = object.remove("params") else {
        return invalid(Some(id), "Invalid request: params must be an object");
    };
    if let Some(key) = object.keys().find(|key| *key != "jsonrpc") {
        return invalid(Some(id), &format!("Invalid request: unknown member {key:?}"));
    }
    if batch && method == "connection.initialize" {
        return invalid(Some(id), "Invalid request: connection.initialize cannot be batched");
    }
    Item::Request(Request { id, method, params })
}

/// A daemon message as a client reads it.
#[derive(Clone, Debug, PartialEq)]
pub enum Outbound {
    Response(Response),
    Batch(Vec<Response>),
    Event(Event),
}

/// Decodes a daemon's text message. Unknown members are ignored, as for
/// every response and event.
pub fn decode_outbound(text: &str, bounds: WireBounds) -> Result<Outbound, String> {
    let value = json::parse(text, bounds.json_depth).map_err(|error| error.to_string())?;
    match value {
        Value::Array(members) => members.into_iter().map(response).collect::<Result<_, _>>().map(Outbound::Batch),
        Value::Object(object) if object.contains_key("method") => {
            let method = object.get("method").and_then(Value::as_str).ok_or("event method is not a string")?;
            let params = match object.get("params") {
                Some(Value::Object(params)) => params.clone(),
                _ => return Err("event params is not an object".into()),
            };
            Ok(Outbound::Event(Event { method: method.to_string(), params }))
        }
        other => response(other).map(Outbound::Response),
    }
}

fn response(value: Value) -> Result<Response, String> {
    let Value::Object(mut object) = value else {
        return Err("a response is not an object".into());
    };
    if object.get("jsonrpc") != Some(&Value::String("2.0".into())) {
        return Err("jsonrpc is not \"2.0\"".into());
    }
    let id = match object.remove("id") {
        Some(Value::Null) => None,
        Some(id) => Some(serde_json::from_value::<Id>(id).map_err(|error| error.to_string())?),
        None => return Err("a response has no id".into()),
    };
    let outcome = match (object.remove("result"), object.remove("error")) {
        (Some(result), None) => Ok(result),
        (None, Some(error)) => Err(serde_json::from_value::<RpcError>(error).map_err(|error| error.to_string())?),
        _ => return Err("a response has neither or both of result and error".into()),
    };
    Ok(Response { id, outcome })
}

/// The request IDs a connection has used, for duplicate detection: those in
/// flight and the most recent `history` completed ones.
#[derive(Debug, Default)]
pub struct RequestIds {
    history: usize,
    in_flight: HashSet<Id>,
    completed: VecDeque<Id>,
    remembered: HashSet<Id>,
}

impl RequestIds {
    pub fn new(history: usize) -> Self {
        Self { history, ..Self::default() }
    }

    /// Records `id` as in flight; `false` when it is a duplicate.
    pub fn begin(&mut self, id: &Id) -> bool {
        if self.in_flight.contains(id) || self.remembered.contains(id) {
            return false;
        }
        self.in_flight.insert(id.clone());
        true
    }

    /// Moves `id` from in flight to the remembered history.
    pub fn complete(&mut self, id: &Id) {
        if !self.in_flight.remove(id) || self.history == 0 {
            return;
        }
        if self.completed.len() == self.history
            && let Some(old) = self.completed.pop_front()
        {
            self.remembered.remove(&old);
        }
        self.remembered.insert(id.clone());
        self.completed.push_back(id.clone());
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(text: &str) -> Vec<Item> {
        match decode_inbound(text, WireBounds::default()) {
            Inbound::Items { items, .. } => items,
            other => panic!("{other:?}"),
        }
    }

    fn reply(text: &str) -> Value {
        match decode_inbound(text, WireBounds::default()) {
            Inbound::Reply(response) => response.to_value(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn malformed_json_is_a_parse_error_with_null_id() {
        assert_eq!(reply("{"), json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON"}}));
        assert_eq!(reply(r#"{"a":1,"a":1}"#)["error"]["code"], -32700);
        let deep = format!("{}{}", "[".repeat(33), "]".repeat(33));
        assert_eq!(reply(&deep)["error"]["code"], -32700);
    }

    #[test]
    fn batches_are_bounded_and_never_empty() {
        assert_eq!(reply("[]")["error"]["code"], -32600);
        let member = r#"{"jsonrpc":"2.0","id":"x","method":"connection.ping","params":{"nonce":"n"}}"#;
        let many = format!(
            "[{}]",
            (0..17).map(|i| member.replace("\"x\"", &format!("\"x{i}\""))).collect::<Vec<_>>().join(",")
        );
        assert_eq!(reply(&many)["error"]["code"], -32600);
    }

    #[test]
    fn duplicate_ids_in_a_batch_close() {
        let member = r#"{"jsonrpc":"2.0","id":"x","method":"connection.ping","params":{"nonce":"n"}}"#;
        let text = format!("[{member},{member}]");
        assert!(matches!(
            decode_inbound(&text, WireBounds::default()),
            Inbound::Close(Close { code: CloseCode::Policy, .. })
        ));
    }

    #[test]
    fn oversized_messages_close_before_parsing() {
        let bounds = WireBounds { text_message_bytes: 10, ..WireBounds::default() };
        assert!(matches!(
            decode_inbound("[1,2,3,4,5,6]", bounds),
            Inbound::Close(Close { code: CloseCode::TooBig, .. })
        ));
    }

    #[test]
    fn notifications_and_invalid_members() {
        let got = items(
            r#"[{"jsonrpc":"2.0","method":"terminal.frobnicate","params":{}},7,{"jsonrpc":"2.0","id":5,"method":"m","params":{}},{"jsonrpc":"2.0","id":"a","method":"m"},{"jsonrpc":"2.0","id":"i","method":"connection.initialize","params":{}}]"#,
        );
        assert_eq!(got[0], Item::Notification("terminal.frobnicate".into()));
        let codes: Vec<_> = got[1..]
            .iter()
            .map(|item| match item {
                Item::Invalid(response) => (response.id.clone(), response.outcome.clone().unwrap_err().code),
                other => panic!("{other:?}"),
            })
            .collect();
        let id = |s: &str| Some(Id::new(s).unwrap());
        assert_eq!(codes, vec![(None, -32600), (None, -32600), (id("a"), -32600), (id("i"), -32600)]);
    }

    #[test]
    fn request_ids_are_remembered_within_the_history() {
        let id = |s: &str| Id::new(s).unwrap();
        let mut ids = RequestIds::new(2);
        assert!(ids.begin(&id("a")));
        assert!(!ids.begin(&id("a")), "in flight");
        ids.complete(&id("a"));
        assert!(!ids.begin(&id("a")), "remembered");
        for next in ["b", "c"] {
            assert!(ids.begin(&id(next)));
            ids.complete(&id(next));
        }
        assert!(ids.begin(&id("a")), "fell out of a two-entry history");
    }

    #[test]
    fn errors_round_trip_and_bound_their_message() {
        let error = RpcError::app(ErrorKind::Conflict, "x".repeat(2000)).with_details(json!({"revision": "rev3"}));
        assert_eq!(error.message.len(), MESSAGE_BYTES);
        let back: RpcError = serde_json::from_value(serde_json::to_value(&error).unwrap()).unwrap();
        assert_eq!(back, error);
        assert_eq!(back.kind(), Some(ErrorKind::Conflict));
    }
}
