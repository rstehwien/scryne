//! One daemon connection's state machine: open within 10 seconds,
//! initialize within 5, ping every 10 and close when a ping goes unanswered
//! for 10. The host performs [`Output`]s and calls back with what happened.

use std::collections::{HashMap, VecDeque};

use scryne_protocol::events::DaemonEvent;
use scryne_protocol::methods::{Auth, AuthKind, ClientInfo, DaemonState, InitializeParams, InitializeResult};
use scryne_protocol::rpc::{Close, CloseCode, Outbound, Request, Response, RpcError, WireBounds, decode_outbound};
use scryne_protocol::types::{Id, Object, VERSION};
use serde_json::{Value, json};

/// How long opening a connection may take.
pub const CONNECT_MS: u64 = 10_000;
/// How long initialize may take.
pub const INITIALIZE_MS: u64 = 5_000;
/// The longest gap between pings, and the longest wait for a reply.
pub const PING_MS: u64 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connecting,
    Unauthenticated,
    Initialized,
    Ready,
    Stale,
    Draining,
    Disconnected,
}

/// What this client presents.
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub workspace_id: Id,
    pub client: ClientInfo,
    pub secret: String,
    pub required_capabilities: Vec<String>,
    pub optional_capabilities: Vec<String>,
}

/// Leaves the secret out of logs and panics.
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("workspace_id", &self.workspace_id)
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

/// Why a connection ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Lost {
    /// A bound passed: opening, initialize or a ping reply.
    Timeout(&'static str),
    /// Initialize was refused; trust, token or version needs attention.
    Refused(RpcError),
    /// The daemon serves another workspace than the profile expects.
    WrongWorkspace(Id),
    /// The transport closed, with its close code when there was one.
    Closed(Option<u16>),
    /// The daemon sent something this client cannot read.
    Protocol(String),
}

impl Lost {
    /// Whether reconnecting can help without the user's intervention.
    pub fn retryable(&self) -> bool {
        matches!(self, Self::Timeout(_) | Self::Closed(_))
    }
}

/// What the host must do or know.
#[derive(Debug, PartialEq)]
pub enum Output {
    /// Send this text message.
    Send(String),
    /// Close the transport with this code and reason.
    Close(Close),
    /// Initialize succeeded.
    Ready(Box<InitializeResult>),
    /// A reply to [`Connection::request`].
    Reply { id: Id, method: String, outcome: Result<Value, RpcError> },
    /// A daemon event, or the error of one this client cannot read.
    Event(Result<Box<DaemonEvent>, String>),
    /// The connection ended; every reply still awaited is lost with it.
    Lost(Lost),
}

/// A request refused because the connection is not ready for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotReady(pub State);

pub struct Connection {
    config: Config,
    state: State,
    deadline: Option<u64>,
    next_id: u64,
    awaiting: HashMap<Id, String>,
    initialize_id: Option<Id>,
    ping: Option<(Id, u64)>,
    last_ping: u64,
    result: Option<InitializeResult>,
    outputs: VecDeque<Output>,
}

impl Connection {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            state: State::Disconnected,
            deadline: None,
            next_id: 0,
            awaiting: HashMap::new(),
            initialize_id: None,
            ping: None,
            last_ping: 0,
            result: None,
            outputs: VecDeque::new(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The initialize result of the current connection.
    pub fn session(&self) -> Option<&InitializeResult> {
        self.result.as_ref()
    }

    /// The next output for the host to act on.
    pub fn poll(&mut self) -> Option<Output> {
        self.outputs.pop_front()
    }

    /// When the host should call [`Connection::tick`] next.
    pub fn next_wake(&self) -> Option<u64> {
        let ping = match self.state {
            State::Ready | State::Draining | State::Stale => match &self.ping {
                Some((_, sent)) => Some(sent + PING_MS),
                None => Some(self.last_ping + PING_MS),
            },
            _ => None,
        };
        match (self.deadline, ping) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn id(&mut self, prefix: &str) -> Id {
        self.next_id += 1;
        Id::new(format!("{prefix}{}", self.next_id)).expect("a counter makes an Id")
    }

    fn send(&mut self, request: &Request) {
        self.outputs.push_back(Output::Send(request.to_value().to_string()));
    }

    /// The host is opening a transport.
    pub fn connect(&mut self, now: u64) {
        self.reset();
        self.state = State::Connecting;
        self.deadline = Some(now + CONNECT_MS);
    }

    /// The transport is open (TLS and upgrade done): initialize.
    pub fn opened(&mut self, now: u64) {
        self.state = State::Unauthenticated;
        self.deadline = Some(now + INITIALIZE_MS);
        let params = InitializeParams {
            versions: vec![VERSION],
            required_capabilities: self.config.required_capabilities.clone(),
            optional_capabilities: self.config.optional_capabilities.clone(),
            workspace_id: self.config.workspace_id.clone(),
            client: self.config.client.clone(),
            auth: Auth { kind: AuthKind::Token, secret: self.config.secret.clone() },
        };
        let Value::Object(params) = serde_json::to_value(params).expect("initialize serializes") else {
            unreachable!("initialize params are an object")
        };
        let id = self.id("i");
        self.initialize_id = Some(id.clone());
        self.send(&Request { id, method: "connection.initialize".into(), params });
    }

    /// Sends a request; its reply arrives as [`Output::Reply`].
    pub fn request(&mut self, method: &str, params: Object) -> Result<Id, NotReady> {
        if !matches!(self.state, State::Ready | State::Draining) {
            return Err(NotReady(self.state));
        }
        let id = self.id("r");
        self.awaiting.insert(id.clone(), method.to_string());
        self.send(&Request { id: id.clone(), method: method.to_string(), params });
        Ok(id)
    }

    /// The transport closed or failed.
    pub fn closed(&mut self, code: Option<u16>) {
        if self.state != State::Disconnected {
            self.lose(Lost::Closed(code));
        }
    }

    fn lose(&mut self, lost: Lost) {
        self.reset();
        self.outputs.push_back(Output::Lost(lost));
    }

    fn reset(&mut self) {
        self.state = State::Disconnected;
        self.deadline = None;
        self.awaiting.clear();
        self.initialize_id = None;
        self.ping = None;
        self.result = None;
    }

    fn close(&mut self, code: CloseCode, lost: Lost) {
        let reason = match &lost {
            Lost::Timeout(what) => (*what).to_string(),
            other => format!("{other:?}"),
        };
        self.outputs.push_back(Output::Close(Close::new(code, reason)));
        self.lose(lost);
    }

    /// Time passed: deadlines and heartbeat.
    pub fn tick(&mut self, now: u64) {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            let what = if self.state == State::Connecting { "Connect timed out" } else { "Initialize timed out" };
            self.close(CloseCode::Policy, Lost::Timeout(what));
            return;
        }
        if !matches!(self.state, State::Ready | State::Draining | State::Stale) {
            return;
        }
        match &self.ping {
            Some((_, sent)) if now >= sent + PING_MS => {
                self.close(CloseCode::Normal, Lost::Timeout("Ping unanswered"));
            }
            None if now >= self.last_ping + PING_MS => {
                let nonce = self.id("n");
                let id = self.id("p");
                self.ping = Some((id.clone(), now));
                self.last_ping = now;
                let mut params = Object::new();
                params.insert("nonce".into(), json!(nonce));
                self.send(&Request { id, method: "connection.ping".into(), params });
            }
            _ => {}
        }
    }

    /// A text message from the daemon.
    pub fn received(&mut self, text: &str, now: u64) {
        match decode_outbound(text, WireBounds::default()) {
            Err(error) => self.close(CloseCode::Protocol, Lost::Protocol(error)),
            Ok(Outbound::Event(event)) => {
                let decoded = DaemonEvent::decode(&event.method, event.params).map(Box::new);
                self.outputs.push_back(Output::Event(decoded));
            }
            Ok(Outbound::Response(response)) => self.response(response, now),
            Ok(Outbound::Batch(responses)) => {
                for response in responses {
                    self.response(response, now);
                }
            }
        }
    }

    fn response(&mut self, response: Response, now: u64) {
        let Some(id) = response.id else {
            let error = response.outcome.err().map_or_else(|| "a reply without an id".into(), |e| e.message);
            self.close(CloseCode::Protocol, Lost::Protocol(error));
            return;
        };
        if self.initialize_id.as_ref() == Some(&id) {
            self.initialize_id = None;
            return self.initialized(response.outcome, now);
        }
        if self.ping.as_ref().is_some_and(|(ping, _)| ping == &id) {
            self.ping = None;
            return;
        }
        match self.awaiting.remove(&id) {
            Some(method) => self.outputs.push_back(Output::Reply { id, method, outcome: response.outcome }),
            None => {
                self.close(CloseCode::Protocol, Lost::Protocol(format!("a reply to unknown request {}", id.as_str())));
            }
        }
    }

    fn initialized(&mut self, outcome: Result<Value, RpcError>, now: u64) {
        let result = match outcome {
            Err(error) => return self.close(CloseCode::Normal, Lost::Refused(error)),
            Ok(result) => match serde_json::from_value::<InitializeResult>(result) {
                Ok(result) => result,
                Err(error) => return self.close(CloseCode::Protocol, Lost::Protocol(error.to_string())),
            },
        };
        if result.workspace_id != self.config.workspace_id {
            return self.close(CloseCode::Policy, Lost::WrongWorkspace(result.workspace_id));
        }
        if !result.version.compatible(VERSION) {
            return self.close(CloseCode::Policy, Lost::Protocol("the daemon chose an unknown version".into()));
        }
        self.deadline = None;
        self.last_ping = now;
        self.state = State::Initialized;
        // Shared-state synchronization runs between Initialized and Ready
        // once there is shared state to synchronize.
        self.state = if result.state == DaemonState::Draining { State::Draining } else { State::Ready };
        self.result = Some(result.clone());
        self.outputs.push_back(Output::Ready(Box::new(result)));
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::methods::{ClientKind, ClientProfile};

    use super::*;

    fn config() -> Config {
        Config {
            workspace_id: Id::new("w1").unwrap(),
            client: ClientInfo {
                installation_id: Id::new("inst").unwrap(),
                instance_id: Id::new("run").unwrap(),
                name: "test".into(),
                version: "0".into(),
                kind: ClientKind::Cli,
                profile: ClientProfile::Light,
            },
            secret: "s".into(),
            required_capabilities: Vec::new(),
            optional_capabilities: Vec::new(),
        }
    }

    fn drain(connection: &mut Connection) -> Vec<Output> {
        std::iter::from_fn(|| connection.poll()).collect()
    }

    fn sent(outputs: &[Output]) -> Vec<Value> {
        outputs
            .iter()
            .filter_map(|output| match output {
                Output::Send(text) => Some(serde_json::from_str(text).unwrap()),
                _ => None,
            })
            .collect()
    }

    fn result(workspace: &str) -> Value {
        let limits = serde_json::to_value(scryne_protocol::Limits::default()).unwrap();
        json!({"version":{"major":0,"minor":2},"capabilities":[],"workspaceId":workspace,"incarnation":"inc",
            "connectionId":"c1","credentialId":"cr","daemonVersion":"0","platform":"linux","state":"running",
            "limits":limits})
    }

    fn ready(now: u64) -> Connection {
        let mut connection = Connection::new(config());
        connection.connect(now);
        connection.opened(now);
        let init = sent(&drain(&mut connection)).remove(0);
        assert_eq!(init["method"], "connection.initialize");
        assert_eq!(init["params"]["auth"]["secret"], "s");
        let reply = json!({"jsonrpc":"2.0","id":init["id"],"result":result("w1")});
        connection.received(&reply.to_string(), now);
        assert!(matches!(drain(&mut connection).as_slice(), [Output::Ready(_)]));
        connection
    }

    #[test]
    fn connect_and_initialize_bounds() {
        let mut connection = Connection::new(config());
        connection.connect(0);
        assert_eq!(connection.next_wake(), Some(CONNECT_MS));
        connection.tick(CONNECT_MS);
        assert!(matches!(drain(&mut connection).as_slice(), [Output::Close(_), Output::Lost(Lost::Timeout(_))]));
        connection.connect(0);
        connection.opened(100);
        drain(&mut connection);
        connection.tick(100 + INITIALIZE_MS);
        assert_eq!(connection.state(), State::Disconnected);
    }

    #[test]
    fn pings_every_ten_seconds_and_closes_on_silence() {
        let mut connection = ready(0);
        assert_eq!(connection.next_wake(), Some(PING_MS));
        connection.tick(PING_MS);
        let ping = sent(&drain(&mut connection)).remove(0);
        assert_eq!(ping["method"], "connection.ping");
        connection.received(
            &json!({"jsonrpc":"2.0","id":ping["id"],"result":{"nonce":ping["params"]["nonce"]}}).to_string(),
            12_000,
        );
        connection.tick(2 * PING_MS);
        assert_eq!(sent(&drain(&mut connection)).len(), 1, "the next ping");
        connection.tick(3 * PING_MS);
        let outputs = drain(&mut connection);
        assert!(matches!(outputs.last(), Some(Output::Lost(Lost::Timeout("Ping unanswered")))));
        assert_eq!(connection.state(), State::Disconnected);
    }

    #[test]
    fn requests_need_ready_and_replies_find_their_method() {
        let mut connection = Connection::new(config());
        assert_eq!(connection.request("operation.get", Object::new()), Err(NotReady(State::Disconnected)));
        let mut connection = ready(0);
        let id = connection.request("operation.get", Object::new()).unwrap();
        drain(&mut connection);
        connection.received(&json!({"jsonrpc":"2.0","id":id,"result":{"operation":null}}).to_string(), 1);
        match drain(&mut connection).as_slice() {
            [Output::Reply { method, outcome: Ok(_), .. }] => assert_eq!(method, "operation.get"),
            other => panic!("{other:?}"),
        }
        connection.closed(Some(1006));
        assert!(matches!(drain(&mut connection).as_slice(), [Output::Lost(Lost::Closed(Some(1006)))]));
    }

    #[test]
    fn refusals_and_the_wrong_workspace_need_intervention() {
        let mut connection = Connection::new(config());
        connection.connect(0);
        connection.opened(0);
        let init = sent(&drain(&mut connection)).remove(0);
        let refusal = json!({"jsonrpc":"2.0","id":init["id"],"error":{"code":-32001,"message":"no","data":{"kind":"unauthenticated","retry":"never"}}});
        connection.received(&refusal.to_string(), 1);
        let lost = drain(&mut connection).pop().unwrap();
        assert!(matches!(&lost, Output::Lost(lost) if !lost.retryable()));
        connection.connect(0);
        connection.opened(0);
        let init = sent(&drain(&mut connection)).remove(0);
        connection.received(&json!({"jsonrpc":"2.0","id":init["id"],"result":result("w2")}).to_string(), 1);
        assert!(matches!(drain(&mut connection).pop(), Some(Output::Lost(Lost::WrongWorkspace(_)))));
    }
}
