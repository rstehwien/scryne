//! The daemon's connection rules over in-memory `WebSocket` streams: initialize and
//! authentication, dispatch and close rules, heartbeat bounds on a paused
//! clock, Origin and subprotocol checks, credentials and the journal.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::limits::Limits;
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::{Id, Time};
use scryned::credentials::Store;
use scryned::journal::{Bounds, Journal};
use scryned::ops::Operations;
use scryned::server::{self, Shared};
use scryned::settings::Settings;
use scryned::workspace::Workspace;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::time::Instant;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};

const T0: u64 = 1_795_341_600_000;
static DIRS: AtomicUsize = AtomicUsize::new(0);

struct Daemon {
    shared: Arc<Shared>,
    secret: String,
    dir: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn daemon_with(limits: Limits, origins: &[&str]) -> Daemon {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-connection-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut store = Store::open(&dir, 64).unwrap();
    let now = Time::from_unix_millis(T0);
    let secret = store.issue(Id::new("cRoot").unwrap(), "root", CredentialSource::Cli, now, [7; 32]).unwrap();
    let bounds = Bounds {
        retention_ms: u64::from(limits.operation_retention_ms),
        active: usize::try_from(limits.active_operations).unwrap(),
        records: usize::try_from(limits.operation_records).unwrap(),
    };
    let journal = Journal::open(&dir.join("operations"), bounds, T0).unwrap();
    let ops = Operations::new(journal, Arc::new(|| T0));
    let origins = origins.iter().map(|origin| (*origin).to_string()).collect();
    let settings = Settings { limits: limits.clone(), ..Settings::default() };
    let workspace = Workspace::open(Id::new("w1").unwrap(), &dir, &settings).unwrap();
    let shared = Shared::new(Id::new("w1").unwrap(), limits, origins, store, ops, workspace);
    Daemon { shared, secret, dir }
}

fn daemon() -> Daemon {
    daemon_with(Limits::default(), &[])
}

type Ws = WebSocketStream<DuplexStream>;

async fn upgrade(daemon: &Daemon, path: &str, headers: &[(&str, &str)]) -> Result<Ws, tungstenite::Error> {
    let (client, server_side) = tokio::io::duplex(1 << 20);
    tokio::spawn(server::upgrade(Arc::clone(&daemon.shared), server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = format!("ws://localhost{path}").into_client_request().unwrap();
    for (name, value) in headers {
        let name = tungstenite::http::HeaderName::from_bytes(name.as_bytes()).unwrap();
        request.headers_mut().insert(name, value.parse().unwrap());
    }
    tokio_tungstenite::client_async(request, client).await.map(|(ws, _)| ws)
}

async fn open(daemon: &Daemon) -> Ws {
    upgrade(daemon, "/rpc", &[("sec-websocket-protocol", "scryne.rpc")]).await.unwrap()
}

fn initialize(id: &str, secret: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"connection.initialize","params":{
        "version":{"major":0,"minor":4},
        "workspaceId":"w1","client":{"installationId":"i1","instanceId":"r1","name":"test","version":"0",
        "kind":"cli","profile":"light"},"auth":{"kind":"token","secret":secret}}})
}

async fn send(ws: &mut Ws, value: &Value) {
    ws.send(Message::Text(value.to_string().into())).await.unwrap();
}

async fn send_text(ws: &mut Ws, text: &str) {
    ws.send(Message::Text(text.to_string().into())).await.unwrap();
}

/// The next text message as JSON, or the close code.
async fn next(ws: &mut Ws) -> Result<Value, Option<u16>> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => return Ok(serde_json::from_str(text.as_str()).unwrap()),
            Some(Ok(Message::Close(frame))) => return Err(frame.map(|frame| u16::from(frame.code))),
            Some(Ok(_)) => {}
            None | Some(Err(_)) => return Err(None),
        }
    }
}

async fn call(ws: &mut Ws, id: &str, method: &str, params: Value) -> Value {
    send(ws, &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).await;
    next(ws).await.unwrap()
}

async fn ready(daemon: &Daemon, secret: &str) -> Ws {
    let mut ws = open(daemon).await;
    send(&mut ws, &initialize("init", secret)).await;
    let reply = next(&mut ws).await.unwrap();
    assert!(reply.get("result").is_some(), "{reply}");
    ws
}

fn code(reply: &Value) -> i64 {
    reply["error"]["code"].as_i64().unwrap_or_else(|| panic!("not an error: {reply}"))
}

#[tokio::test]
async fn initialize_reports_identity_and_every_limit() {
    let daemon = daemon();
    let mut ws = open(&daemon).await;
    send(&mut ws, &initialize("r1", &daemon.secret)).await;
    let result = next(&mut ws).await.unwrap()["result"].clone();
    assert_eq!(result["workspaceId"], "w1");
    assert_eq!(result["credentialId"], "cRoot");
    assert_eq!(result["version"], json!({"major":0,"minor":4}));
    assert!(result.get("capabilities").is_none(), "0.4 negotiates no capabilities");
    assert_eq!(result["limits"].as_object().unwrap().len(), scryne_protocol::limits::KEYS.len());
    assert_eq!(result["limits"]["streamsPerConnection"], 128);
    let again = call(&mut ws, "r2", "connection.initialize", initialize("x", &daemon.secret)["params"].clone()).await;
    assert_eq!(code(&again), -32003, "a second initialize is invalid state");
}

#[tokio::test]
async fn unauthenticated_connections_may_only_initialize() {
    let daemon = daemon();
    for (message, reply_code) in [
        (json!({"jsonrpc":"2.0","id":"r1","method":"connection.ping","params":{"nonce":"n"}}), Some(-32003)),
        (initialize("r1", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"), Some(-32001)),
        (json!([initialize("r1", &daemon.secret)]), None),
    ] {
        let mut ws = open(&daemon).await;
        send(&mut ws, &message).await;
        if let Some(expected) = reply_code {
            assert_eq!(code(&next(&mut ws).await.unwrap()), expected, "{message}");
        }
        assert_eq!(next(&mut ws).await, Err(Some(1008)), "{message}");
    }
    let mut elsewhere = initialize("r1", &daemon.secret);
    elsewhere["params"]["workspaceId"] = json!("w2");
    let mut ws = open(&daemon).await;
    send(&mut ws, &elsewhere).await;
    assert_eq!(code(&next(&mut ws).await.unwrap()), -32004);
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
}

/// Protocol 0.4: one exact version. A mismatch names both versions, then
/// closes 1008, whatever else the initialize holds, so a client of a later
/// shape still learns them; an unauthenticated one learns nothing. A 0.3
/// client, of the shape 0.4 keeps, is refused the same way.
#[tokio::test]
async fn a_version_mismatch_names_both_versions_after_authentication() {
    let daemon = daemon();
    let ours = json!({"major":0,"minor":4});
    let mut previous = initialize("r1", &daemon.secret);
    previous["params"]["version"] = json!({"major":0,"minor":3});
    let mut ws = open(&daemon).await;
    send(&mut ws, &previous).await;
    let reply = next(&mut ws).await.unwrap();
    assert_eq!(code(&reply), -32002, "{reply}");
    assert_eq!(reply["error"]["data"]["kind"], "incompatible");
    assert_eq!(reply["error"]["message"], "This daemon speaks protocol 0.4; the client speaks 0.3", "{reply}");
    let details = &reply["error"]["data"]["details"];
    assert_eq!((&details["clientVersion"], &details["serverVersion"]), (&json!({"major":0,"minor":3}), &ours));
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
    let mut later = initialize("r1", &daemon.secret);
    later["params"]["version"] = json!({"major":0,"minor":5});
    later["params"]["somethingNew"] = json!(true);
    let mut ws = open(&daemon).await;
    send(&mut ws, &later).await;
    let reply = next(&mut ws).await.unwrap();
    assert_eq!(code(&reply), -32002, "{reply}");
    let details = &reply["error"]["data"]["details"];
    assert_eq!((&details["clientVersion"], &details["serverVersion"]), (&json!({"major":0,"minor":5}), &ours));
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
    // A 0.2 client's shape reads as 0.2.
    let mut older = initialize("r1", &daemon.secret);
    let params = older["params"].as_object_mut().unwrap();
    params.remove("version");
    params.insert("versions".into(), json!([{"major":0,"minor":2}]));
    params.insert("requiredCapabilities".into(), json!([]));
    let mut ws = open(&daemon).await;
    send(&mut ws, &older).await;
    let reply = next(&mut ws).await.unwrap();
    assert_eq!(code(&reply), -32002, "{reply}");
    assert_eq!(reply["error"]["data"]["details"]["clientVersion"], json!({"major":0,"minor":2}));
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
    // A bad token is refused before any version is compared or shown.
    let mut stranger = later.clone();
    stranger["params"]["auth"]["secret"] = json!("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    let mut ws = open(&daemon).await;
    send(&mut ws, &stranger).await;
    let reply = next(&mut ws).await.unwrap();
    assert_eq!(code(&reply), -32001, "{reply}");
    assert!(!reply.to_string().contains("Version"), "no version revealed: {reply}");
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
    // A matching version with a field 0.4 does not know is still refused.
    let mut unknown = initialize("r1", &daemon.secret);
    unknown["params"]["somethingNew"] = json!(true);
    let mut ws = open(&daemon).await;
    send(&mut ws, &unknown).await;
    assert_eq!(code(&next(&mut ws).await.unwrap()), -32602);
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
    // So are the 0.2 fields it removed.
    for removed in ["requiredCapabilities", "optionalCapabilities", "versions"] {
        let mut old = initialize("r1", &daemon.secret);
        old["params"][removed] = json!([]);
        let mut ws = open(&daemon).await;
        send(&mut ws, &old).await;
        assert_eq!(code(&next(&mut ws).await.unwrap()), -32602, "{removed}");
    }
}

#[tokio::test]
async fn dispatch_and_close_rules() {
    let daemon = daemon();
    let mut ws = ready(&daemon, &daemon.secret).await;
    assert_eq!(call(&mut ws, "r1", "connection.ping", json!({"nonce":"n1"})).await["result"], json!({"nonce":"n1"}));
    assert_eq!(code(&call(&mut ws, "r2", "terminal.frobnicate", json!({})).await), -32601);
    assert_eq!(code(&call(&mut ws, "r3", "file.read", json!({"expectedRevision":7})).await), -32602);
    assert_eq!(code(&call(&mut ws, "r3b", "connection.ping", json!({"nonce":"n","extra":1})).await), -32602);
    send_text(&mut ws, "{").await;
    assert_eq!(
        next(&mut ws).await.unwrap(),
        json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON"}})
    );
    send_text(
        &mut ws,
        r#"{"jsonrpc":"2.0","jsonrpc":"2.0","id":"r4","method":"connection.ping","params":{"nonce":"n"}}"#,
    )
    .await;
    assert_eq!(code(&next(&mut ws).await.unwrap()), -32700, "duplicate keys");
    send(&mut ws, &json!([])).await;
    assert_eq!(code(&next(&mut ws).await.unwrap()), -32600);
    let seventeen: Vec<Value> = (0..17)
        .map(|i| json!({"jsonrpc":"2.0","id":format!("b{i}"),"method":"connection.ping","params":{"nonce":"n"}}))
        .collect();
    send(&mut ws, &Value::Array(seventeen)).await;
    let reply = next(&mut ws).await.unwrap();
    assert_eq!((code(&reply), reply["id"].clone()), (-32600, Value::Null), "an oversized batch runs nothing");
    // A batch answers once, after every member, and notifications get nothing.
    send(
        &mut ws,
        &json!([
            {"jsonrpc":"2.0","id":"r5","method":"connection.ping","params":{"nonce":"n5"}},
            {"jsonrpc":"2.0","method":"terminal.frobnicate","params":{}},
            {"jsonrpc":"2.0","id":"r6","method":"no.such","params":{}}
        ]),
    )
    .await;
    let batch = next(&mut ws).await.unwrap();
    let batch = batch.as_array().unwrap();
    assert_eq!(batch.len(), 2);
    assert!(batch.iter().any(|reply| reply["id"] == "r5" && reply["result"]["nonce"] == "n5"));
    assert!(batch.iter().any(|reply| reply["id"] == "r6" && reply["error"]["code"] == -32601));
    // A method of a later phase is known but unavailable.
    let reply = call(&mut ws, "r7", "profile.probe", json!({})).await;
    assert_eq!(reply["error"]["data"]["kind"], "unsupported");
    // Reusing a request ID closes before that message runs.
    send(&mut ws, &json!({"jsonrpc":"2.0","id":"r1","method":"connection.ping","params":{"nonce":"again"}})).await;
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
}

#[tokio::test]
async fn oversized_text_and_bad_frames_close() {
    let daemon = daemon();
    let mut ws = ready(&daemon, &daemon.secret).await;
    send_text(&mut ws, &" ".repeat(1_048_577)).await;
    assert_eq!(next(&mut ws).await, Err(Some(1009)));
    let mut ws = ready(&daemon, &daemon.secret).await;
    ws.send(Message::Binary(vec![2u8; 16].into())).await.unwrap();
    assert_eq!(next(&mut ws).await, Err(Some(1002)), "unknown frame version");
    let mut ws = ready(&daemon, &daemon.secret).await;
    let frame = [&[1u8, 0, 0, 0, 0, 0, 0, 9][..], &[0; 8], b"x"].concat();
    ws.send(Message::Binary(frame.into())).await.unwrap();
    assert_eq!(next(&mut ws).await, Err(Some(1002)), "a wrong stream is a protocol error");
}

#[tokio::test(start_paused = true)]
async fn initialize_and_heartbeat_bounds() {
    let daemon = daemon();
    let started = Instant::now();
    let mut ws = open(&daemon).await;
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
    assert_eq!(started.elapsed().as_secs(), 5, "no initialize within 5 seconds");

    let mut ws = ready(&daemon, &daemon.secret).await;
    for i in 0..6 {
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert!(call(&mut ws, &format!("p{i}"), "connection.ping", json!({"nonce":"n"})).await.get("result").is_some());
    }
    let quiet = Instant::now();
    // Other requests do not count as pings.
    tokio::time::sleep(Duration::from_secs(20)).await;
    call(&mut ws, "other", "operation.get", json!({"operationId":"none"})).await;
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
    assert_eq!(quiet.elapsed().as_secs(), 30, "closed 30 seconds after the last ping");
}

#[tokio::test]
async fn origins_paths_and_subprotocols() {
    let daemon = daemon_with(Limits::default(), &["https://desk.example:8443"]);
    let protocol = ("sec-websocket-protocol", "scryne.rpc");
    let status = |result: Result<Ws, tungstenite::Error>| match result {
        Ok(_) => 101,
        Err(tungstenite::Error::Http(response)) => response.status().as_u16(),
        Err(other) => panic!("{other}"),
    };
    assert_eq!(status(upgrade(&daemon, "/rpc", &[protocol, ("origin", "https://desk.example:8443")]).await), 101);
    assert_eq!(status(upgrade(&daemon, "/rpc", &[protocol, ("origin", "https://evil.example")]).await), 403);
    assert_eq!(status(upgrade(&daemon, "/rpc", &[protocol, ("origin", "null")]).await), 403);
    assert_eq!(status(upgrade(&daemon, "/rpc", &[("sec-websocket-protocol", "other")]).await), 400);
    assert_eq!(status(upgrade(&daemon, "/", &[protocol]).await), 404);
    // An allowed browser still needs a token.
    let mut ws = upgrade(&daemon, "/rpc", &[protocol, ("origin", "https://desk.example:8443")]).await.unwrap();
    send(&mut ws, &initialize("r1", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")).await;
    assert_eq!(code(&next(&mut ws).await.unwrap()), -32001);
}

#[tokio::test]
async fn connection_and_authentication_limits() {
    let limits =
        Limits { connections: 2, unauthenticated_connections: 1, auth_attempts_per_minute: 2, ..Limits::default() };
    let daemon = daemon_with(limits, &[]);
    let waiting = open(&daemon).await;
    let refused = upgrade(&daemon, "/rpc", &[("sec-websocket-protocol", "scryne.rpc")]).await;
    assert!(matches!(refused, Err(tungstenite::Error::Http(r)) if r.status() == 503), "one unauthenticated at a time");
    drop(waiting);
    tokio::time::sleep(Duration::from_millis(50)).await;
    let a = ready(&daemon, &daemon.secret).await;
    let b = ready(&daemon, &daemon.secret).await;
    let refused = upgrade(&daemon, "/rpc", &[("sec-websocket-protocol", "scryne.rpc")]).await;
    assert!(matches!(refused, Err(tungstenite::Error::Http(r)) if r.status() == 503), "two connections in all");
    drop((a, b));
    tokio::time::sleep(Duration::from_millis(50)).await;
    // Two attempts a minute from this peer: the third upgrade is refused 429.
    let refused = upgrade(&daemon, "/rpc", &[("sec-websocket-protocol", "scryne.rpc")]).await;
    assert!(matches!(refused, Err(tungstenite::Error::Http(r)) if r.status() == 429));
}

/// A stream call's request ID is forgotten with the rest of the history,
/// not held for as long as the connection is open.
#[tokio::test]
async fn a_stream_calls_request_id_leaves_the_history() {
    let daemon = daemon_with(Limits { request_id_history: 4, ..Limits::default() }, &[]);
    let mut ws = ready(&daemon, &daemon.secret).await;
    let cancelled = call(&mut ws, "s1", "stream.cancel", json!({"stream": 7})).await;
    assert_eq!(cancelled["result"], json!({"cancelled": false}), "{cancelled}");
    for i in 0..5 {
        call(&mut ws, &format!("p{i}"), "connection.ping", json!({"nonce": "n"})).await;
    }
    send(&mut ws, &json!({"jsonrpc":"2.0","id":"s1","method":"connection.ping","params":{"nonce":"n"}})).await;
    let reply = next(&mut ws).await.expect("the ID may be used again");
    assert_eq!(reply["result"]["nonce"], "n");
}

/// Sockets that never finish TLS count: past the connection limit the next
/// waits until one ends, so they cannot pile up.
#[tokio::test]
async fn stalled_handshakes_are_bounded() {
    let daemon = daemon_with(Limits { connections: 1, unauthenticated_connections: 1, ..Limits::default() }, &[]);
    let now = Time::from_unix_millis(T0);
    let identity = scryned::tls::generate(&["localhost".to_string()], &now).unwrap();
    let tls = tokio_rustls::TlsAcceptor::from(identity.server_config().unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let acceptor = Arc::new(std::sync::Mutex::new(tls));
    let serving = tokio::spawn(server::accept(Arc::clone(&daemon.shared), listener, acceptor));

    let stalled = tokio::net::TcpStream::connect(address).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Not TLS: the daemon answers with an alert, or closes, once it reads it.
    let mut next = tokio::net::TcpStream::connect(address).await.unwrap();
    next.write_all(b"this is no TLS client hello\r\n").await.unwrap();
    let mut answer = [0; 16];
    let early = tokio::time::timeout(Duration::from_millis(500), next.read(&mut answer)).await;
    assert!(early.is_err(), "served beside a stalled handshake: {early:?}");
    drop(stalled);
    let served = tokio::time::timeout(Duration::from_secs(5), next.read(&mut answer)).await;
    assert!(served.is_ok(), "served once the stalled one ended");
    serving.abort();
}

#[tokio::test]
async fn request_and_control_rates() {
    let limits = Limits { requests_per_second: 2, control_per_second: 3, ..Limits::default() };
    let daemon = daemon_with(limits, &[]);
    let mut ws = ready(&daemon, &daemon.secret).await;
    let replies: Vec<Value> = {
        let mut replies = Vec::new();
        for i in 0..5 {
            replies.push(call(&mut ws, &format!("g{i}"), "operation.get", json!({"operationId":"x"})).await);
        }
        replies
    };
    let refused = replies.iter().find(|reply| reply.get("error").is_some()).expect("the fifth exceeds a burst of 4");
    assert_eq!(refused["error"]["data"]["details"]["resource"], "requestsPerSecond");
    assert!(refused["error"]["data"]["details"]["retryAfterMs"].as_u64().unwrap() > 0);
    // Pings are control; past a burst of 6 the connection closes.
    for i in 0..6 {
        call(&mut ws, &format!("c{i}"), "connection.ping", json!({"nonce":"n"})).await;
    }
    send(&mut ws, &json!({"jsonrpc":"2.0","id":"c6","method":"connection.ping","params":{"nonce":"n"}})).await;
    assert_eq!(next(&mut ws).await, Err(Some(1008)));
}

fn issue(op: &str, label: &str) -> Value {
    json!({"operationId": op, "deadlineMs": 10000, "label": label})
}

#[tokio::test]
async fn tokens_issue_once_revoke_one_and_close_only_its_connections() {
    let daemon = daemon();
    let mut a = ready(&daemon, &daemon.secret).await;
    let issued = call(&mut a, "i1", "credential.issue", issue("opB", "laptop")).await;
    let operation = &issued["result"]["operation"];
    assert_eq!(operation["state"], "succeeded");
    let secret_b = operation["value"]["secret"].as_str().unwrap().to_string();
    let id_b = operation["value"]["credentialId"].as_str().unwrap().to_string();
    let issued_c = call(&mut a, "i2", "credential.issue", issue("opC", "phone")).await;
    let secret_c = issued_c["result"]["operation"]["value"]["secret"].as_str().unwrap().to_string();

    // A lost response is looked up, never answered with the secret again.
    let looked_up = call(&mut a, "g1", "operation.get", json!({"operationId":"opB"})).await;
    assert_eq!(looked_up["result"]["operation"]["value"]["secretUnavailable"], true);
    assert!(looked_up["result"]["operation"]["value"].get("secret").is_none());
    let again = call(&mut a, "i3", "credential.issue", issue("opB", "laptop")).await;
    assert_eq!(again["result"]["operation"]["value"]["credentialId"], id_b.as_str(), "one effect");
    assert!(again["result"]["operation"]["value"].get("secret").is_none());
    let changed = call(&mut a, "i4", "credential.issue", issue("opB", "desktop")).await;
    assert_eq!(changed["error"]["data"]["kind"], "operationMismatch");
    let list = call(&mut a, "l1", "credential.list", json!({})).await;
    assert_eq!(list["result"]["items"].as_array().unwrap().len(), 3);
    assert!(!list.to_string().contains(&secret_b), "no secret in a list");

    let mut b = ready(&daemon, &secret_b).await;
    let mut c = ready(&daemon, &secret_c).await;
    let revoked =
        call(&mut a, "v1", "credential.revoke", json!({"operationId":"opRevB","deadlineMs":10000,"credentialId":id_b}))
            .await;
    assert_eq!(revoked["result"]["operation"]["value"]["revoked"], id_b.as_str());
    assert_eq!(next(&mut b).await, Err(Some(1008)), "B's connection closes");
    assert!(call(&mut a, "p1", "connection.ping", json!({"nonce":"a"})).await.get("result").is_some());
    assert!(call(&mut c, "p1", "connection.ping", json!({"nonce":"c"})).await.get("result").is_some());
    let mut retry = open(&daemon).await;
    send(&mut retry, &initialize("r1", &secret_b)).await;
    assert_eq!(code(&next(&mut retry).await.unwrap()), -32001, "B no longer authenticates");
}

#[tokio::test]
async fn revoking_the_token_in_use_answers_before_closing() {
    let daemon = daemon();
    let mut root = ready(&daemon, &daemon.secret).await;
    // A few tries, within the burst of authentications: the close used to
    // race the reply, and usually won.
    for round in 0..4 {
        let issued =
            call(&mut root, &format!("i{round}"), "credential.issue", issue(&format!("opSelf{round}"), "self")).await;
        let secret = issued["result"]["operation"]["value"]["secret"].as_str().unwrap().to_string();
        let id = issued["result"]["operation"]["value"]["credentialId"].as_str().unwrap().to_string();
        let mut own = ready(&daemon, &secret).await;
        let mut other = ready(&daemon, &secret).await;
        let params = json!({"operationId": format!("opRevSelf{round}"), "deadlineMs": 10000, "credentialId": id});
        let revoked = call(&mut own, "v1", "credential.revoke", params).await;
        assert_eq!(revoked["result"]["operation"]["value"]["revoked"], id.as_str(), "round {round}");
        assert_eq!(next(&mut own).await, Err(Some(1008)), "then the revoking connection closes");
        assert_eq!(next(&mut other).await, Err(Some(1008)), "and the token's other connection");
    }
}

#[tokio::test]
async fn a_revocation_at_the_command_line_closes_connections_within_seconds() {
    let daemon = daemon();
    tokio::spawn(server::watch_credentials(Arc::clone(&daemon.shared)));
    let mut ws = ready(&daemon, &daemon.secret).await;
    let mut command = Store::open(&daemon.dir, 64).unwrap();
    command.revoke(&Id::new("cRoot").unwrap()).unwrap();
    let closed = tokio::time::timeout(Duration::from_secs(5), next(&mut ws)).await.unwrap();
    assert_eq!(closed, Err(Some(1008)));
}

#[tokio::test]
async fn a_full_journal_refuses_before_any_effect() {
    let limits = Limits { operation_records: 1, ..Limits::default() };
    let daemon = daemon_with(limits, &[]);
    let mut ws = ready(&daemon, &daemon.secret).await;
    assert_eq!(
        call(&mut ws, "i1", "credential.issue", issue("op1", "one")).await["result"]["operation"]["state"],
        "succeeded"
    );
    let refused = call(&mut ws, "i2", "credential.issue", issue("op2", "two")).await;
    assert_eq!(refused["error"]["data"]["details"]["resource"], "operationRecords");
    let list = call(&mut ws, "l1", "credential.list", json!({})).await;
    assert_eq!(list["result"]["items"].as_array().unwrap().len(), 2, "the refused issue made no token");
    let missing = call(&mut ws, "g1", "operation.get", json!({"operationId":"op2"})).await;
    assert_eq!(missing["result"]["operation"], Value::Null);
    let deadline =
        call(&mut ws, "i3", "credential.issue", json!({"operationId":"op3","deadlineMs":120001,"label":"x"})).await;
    assert_eq!(code(&deadline), -32602, "a deadline past deadlineMaxMs");
}
