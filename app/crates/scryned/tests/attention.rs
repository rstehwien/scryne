//! Attention over the wire (Phase 09): rows from the status model fed by
//! OSC 7501 reports, desktop notifications, progress, bells, watch rules,
//! typing and exits; focus aggregated across clients; actions bound to the
//! observed revision or journal sequence; persistence across restart. A
//! fake terminal prints exactly what each test needs.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_client::terminal::Replica;
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::{Digest, Id, Time};
use scryned::credentials::Store;
use scryned::journal::{Bounds, Journal};
use scryned::ops::Operations;
use scryned::platform::{Ender, ExitStatus, Launch, Process, Spawned, Terminal, Terminals};
use scryned::server::{self, Shared, new_id};
use scryned::settings::{Settings, to_toml};
use scryned::term::Size;
use scryned::workspace::Workspace;
use serde_json::{Value, json};
use tokio::io::DuplexStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const T0: u64 = 1_795_341_600_000;
static DIRS: AtomicUsize = AtomicUsize::new(0);

// ----- a fake terminal that echoes ------------------------------------------

struct Fake {
    output: Mutex<Option<Sender<Vec<u8>>>>,
    exit: Mutex<Option<Sender<ExitStatus>>>,
    written: Mutex<Vec<u8>>,
}

impl Fake {
    fn print(&self, bytes: &[u8]) {
        if let Some(output) = &*self.output.lock().unwrap() {
            let _ = output.send(bytes.to_vec());
        }
    }

    fn exit(&self, code: i32) {
        self.output.lock().unwrap().take();
        if let Some(exit) = self.exit.lock().unwrap().take() {
            let _ = exit.send(ExitStatus { code: Some(code), signal: None });
        }
    }

    fn written(&self) -> Vec<u8> {
        self.written.lock().unwrap().clone()
    }
}

struct FakeReader {
    output: Receiver<Vec<u8>>,
    pending: Vec<u8>,
}

impl Read for FakeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pending.is_empty() {
            match self.output.recv() {
                Ok(bytes) => self.pending = bytes,
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.pending.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Ok(n)
    }
}

struct FakeWriter(Arc<Fake>);

impl Write for FakeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.written.lock().unwrap().extend_from_slice(buf);
        self.0.print(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct FakeTerminal;

impl Terminal for FakeTerminal {
    fn resize(&self, _: Size) -> io::Result<()> {
        Ok(())
    }
}

struct FakeProcess(Receiver<ExitStatus>);

impl Process for FakeProcess {
    fn id(&self) -> u32 {
        1
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        Ok(self.0.recv().unwrap_or(ExitStatus { code: None, signal: Some("SIGKILL".into()) }))
    }
}

struct FakeEnder(Arc<Fake>);

impl Ender for FakeEnder {
    fn end(&self, _: bool) -> io::Result<()> {
        self.0.output.lock().unwrap().take();
        if let Some(exit) = self.0.exit.lock().unwrap().take() {
            let _ = exit.send(ExitStatus { code: None, signal: Some("SIGHUP".into()) });
        }
        Ok(())
    }
}

#[derive(Default)]
struct FakeTerminals {
    made: Mutex<Vec<Arc<Fake>>>,
}

impl FakeTerminals {
    fn last(&self) -> Arc<Fake> {
        Arc::clone(self.made.lock().unwrap().last().unwrap())
    }
}

impl Terminals for FakeTerminals {
    fn spawn(&self, _: &Launch) -> io::Result<Spawned> {
        let (output, output_rx) = channel();
        let (exit, exit_rx) = channel();
        let fake = Arc::new(Fake {
            output: Mutex::new(Some(output)),
            exit: Mutex::new(Some(exit)),
            written: Mutex::new(Vec::new()),
        });
        fake.print(b"$ ");
        self.made.lock().unwrap().push(Arc::clone(&fake));
        Ok(Spawned {
            reader: Box::new(FakeReader { output: output_rx, pending: Vec::new() }),
            writer: Box::new(FakeWriter(Arc::clone(&fake))),
            terminal: Box::new(FakeTerminal),
            process: Box::new(FakeProcess(exit_rx)),
            ender: Arc::new(FakeEnder(fake)),
        })
    }
}

// ----- a daemon and its clients -------------------------------------------

struct Daemon {
    shared: Arc<Shared>,
    secret: String,
    dir: PathBuf,
    root: PathBuf,
    fakes: Arc<FakeTerminals>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shared.terminals.end_all();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fresh_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-attention-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    scryned::platform::private_dir(&dir).unwrap();
    std::fs::create_dir_all(dir.join("work")).unwrap();
    dir
}

fn daemon_at(dir: PathBuf, settings: &Value) -> Daemon {
    let settings = Settings::parse(&to_toml(settings)).unwrap();
    let limits = settings.limits.clone();
    let mut store = Store::open(&dir, 64).unwrap();
    let now = Time::from_unix_millis(T0);
    let secret = store.issue(new_id(), "test", CredentialSource::Cli, now, server::random32()).unwrap();
    let bounds = Bounds {
        retention_ms: u64::from(limits.operation_retention_ms),
        active: usize::try_from(limits.active_operations).unwrap(),
        records: usize::try_from(limits.operation_records).unwrap(),
    };
    let journal = Journal::open(&dir.join("operations"), bounds, T0).unwrap();
    let ops = Operations::new(journal, Arc::new(|| T0));
    let id = Id::new("w1").unwrap();
    let opened = Workspace::open(id.clone(), &dir, &settings).unwrap();
    let fakes = Arc::new(FakeTerminals::default());
    let spawner = Arc::clone(&fakes) as Arc<dyn Terminals>;
    let shared = Shared::with_spawner(id, limits, Vec::new(), store, ops, opened, spawner);
    let root = std::fs::canonicalize(dir.join("work")).unwrap();
    Daemon { shared, secret, dir, root, fakes }
}

fn daemon() -> Daemon {
    daemon_at(fresh_dir(), &json!({}))
}

/// Stops a daemon's sessions and keeps its directory for the next one.
fn stop_keeping_state(daemon: Daemon) {
    daemon.shared.terminals.end_all();
    std::mem::forget(daemon);
}

type Ws = WebSocketStream<DuplexStream>;

struct Client {
    ws: Ws,
    events: Vec<Value>,
    streams: std::collections::HashMap<u32, Vec<u8>>,
    announced: std::collections::HashSet<u32>,
    next_id: u32,
    incarnation: String,
}

/// An attachment: its ID and the next input offset.
struct Attached {
    id: String,
    input: u32,
    sent: u64,
}

const WAIT: Duration = Duration::from_secs(10);

async fn connect(daemon: &Daemon) -> Client {
    let (client, server_side) = tokio::io::duplex(1 << 22);
    tokio::spawn(server::upgrade(Arc::clone(&daemon.shared), server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let mut client = Client {
        ws,
        events: Vec::new(),
        streams: std::collections::HashMap::new(),
        announced: std::collections::HashSet::new(),
        next_id: 0,
        incarnation: String::new(),
    };
    let init = client
        .result("connection.initialize", json!({"version":{"major":0,"minor":3},
            "workspaceId":"w1","client":{"installationId":"i1","instanceId":"r1",
            "name":"test","version":"0","kind":"cli","profile":"light"},"auth":{"kind":"token","secret":daemon.secret}}))
        .await;
    client.incarnation = init["incarnation"].as_str().unwrap().to_string();
    client.sync().await;
    client
}

impl Client {
    /// The next text message; binary frames on the way are kept by stream.
    async fn next(&mut self) -> Value {
        loop {
            if let Some(value) = self.one().await {
                return value;
            }
        }
    }

    /// One message: a text message, or `None` for a binary frame, kept.
    async fn one(&mut self) -> Option<Value> {
        let message = tokio::time::timeout(WAIT, self.ws.next()).await.expect("a message in time");
        match message {
            Some(Ok(Message::Text(text))) => {
                let value = serde_json::from_str(text.as_str()).unwrap();
                introduced(&value, &mut self.announced);
                Some(value)
            }
            Some(Ok(Message::Binary(bytes))) => {
                let frame = Frame::decode(&bytes, 65_536).unwrap();
                assert!(self.announced.contains(&frame.stream), "data on stream {} before its response", frame.stream);
                self.streams.entry(frame.stream).or_default().extend_from_slice(frame.payload);
                None
            }
            Some(Ok(Message::Close(frame))) => panic!("closed: {frame:?}"),
            Some(Ok(_)) => None,
            other => panic!("transport ended: {other:?}"),
        }
    }

    async fn sync(&mut self) {
        let kinds = ["project", "root", "session", "attention"];
        let subscribed = self.result("state.subscribe", json!({"kinds": kinds})).await;
        let mut cursor = Value::Null;
        loop {
            let mut params = json!({"snapshotId": subscribed["snapshotId"]});
            if !cursor.is_null() {
                params["cursor"] = cursor;
            }
            cursor = self.result("state.page", params).await["nextCursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        let ready = json!({"subscriptionId": subscribed["subscriptionId"], "sequence": subscribed["sequence"]});
        self.result("state.ready", ready).await;
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = format!("q{}", self.next_id);
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        self.ws.send(Message::Text(request.to_string().into())).await.unwrap();
        loop {
            let message = self.next().await;
            if message.get("method").is_some() {
                self.events.push(message);
            } else {
                assert_eq!(message["id"], id.as_str(), "{message}");
                return message;
            }
        }
    }

    async fn result(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params).await;
        reply.get("result").cloned().unwrap_or_else(|| panic!("{method}: {reply}"))
    }

    async fn operation(&mut self, method: &str, mut params: Value) -> Value {
        params["operationId"] = json!(new_id());
        params["deadlineMs"] = json!(10_000);
        self.result(method, params).await["operation"].clone()
    }

    async fn mutate(&mut self, method: &str, params: Value) -> Value {
        let operation = self.operation(method, params).await;
        assert_eq!(operation["state"], "succeeded", "{method}: {operation}");
        operation["value"].clone()
    }

    async fn refused(&mut self, method: &str, params: Value) -> Value {
        let operation = self.operation(method, params).await;
        assert_eq!(operation["state"], "failed", "{method}: {operation}");
        operation["error"].clone()
    }

    async fn create(&mut self, daemon: &Daemon, extra: Value) -> String {
        let root = self.mutate("root.add", json!({"nativePath": daemon.root.to_str().unwrap()})).await;
        let mut params = json!({"projectId": null, "cwd": {"workspaceId": "w1", "rootId": root["row"]["id"],
            "segments": []}, "size": {"cols": 40, "rows": 6}, "meta": {}, "argv": ["fake-agent"]});
        for (key, value) in extra.as_object().unwrap() {
            params[key] = value.clone();
        }
        self.mutate("terminal.create", params).await["sessionId"].as_str().unwrap().to_string()
    }

    /// Attaches, takes the verified checkpoint and says ready.
    async fn attach(&mut self, session: &str) -> Attached {
        let attachment = self.result("terminal.attach", json!({"sessionId": session, "credit": "16777216"})).await;
        let checkpoint = &attachment["checkpoint"];
        let stream = u32::try_from(checkpoint["stream"].as_u64().unwrap()).unwrap();
        let length: u64 = checkpoint["length"].as_str().unwrap().parse().unwrap();
        while self.streams.get(&stream).map_or(0, Vec::len) < usize::try_from(length).unwrap() {
            if let Some(message) = self.one().await {
                self.events.push(message);
            }
        }
        let bytes = self.streams.remove(&stream).unwrap_or_default();
        let digest: Digest = serde_json::from_value(checkpoint["sha256"].clone()).unwrap();
        let sequence: u64 = attachment["sequence"].as_str().unwrap().parse().unwrap();
        Replica::from_checkpoint(&bytes, length, &digest, sequence).unwrap();
        self.result("stream.finish", json!({"stream": stream, "sha256": digest})).await;
        let ready = json!({"attachmentId": attachment["attachmentId"], "checkpointId": attachment["checkpointId"],
            "sequence": attachment["sequence"]});
        self.result("terminal.ready", ready).await;
        let output = attachment["output"]["stream"].clone();
        self.result("stream.credit", json!({"stream": output, "through": "1048576"})).await;
        Attached {
            id: attachment["attachmentId"].as_str().unwrap().to_string(),
            input: u32::try_from(attachment["input"]["stream"].as_u64().unwrap()).unwrap(),
            sent: 0,
        }
    }

    /// Sends input and waits until the terminal took it.
    async fn type_bytes(&mut self, attached: &mut Attached, bytes: &[u8]) {
        let frame = Frame { stream: attached.input, offset: attached.sent, last: false, payload: bytes };
        self.ws.send(Message::Binary(frame.encode().into())).await.unwrap();
        attached.sent += u64::try_from(bytes.len()).unwrap();
        loop {
            let message = self.next().await;
            if message["method"] == "event.inputDelivered" {
                return;
            }
            assert_ne!(message["method"], "event.inputRefused", "{message}");
            self.events.push(message);
        }
    }

    async fn focus(&mut self, attached: &Attached, focused: bool) {
        let reply = self.result("terminal.focus", json!({"attachmentId": attached.id, "focused": focused})).await;
        assert_eq!(reply, json!({"ok": true}));
    }

    async fn report(&mut self, session: &str, state: &str) -> Value {
        self.mutate("session.report", json!({"sessionId": session, "state": state})).await["row"].clone()
    }

    /// A fresh snapshot's attention row for `session`, or null.
    async fn attention(&mut self, session: &str) -> Value {
        let subscribed = self.result("state.subscribe", json!({"kinds": ["attention"]})).await;
        let page = self.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
        self.result("state.close", json!({"subscriptionId": subscribed["subscriptionId"]})).await;
        page["rows"].as_array().unwrap().iter().find(|row| row["id"] == session).cloned().unwrap_or(Value::Null)
    }

    async fn until(&mut self, session: &str, done: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..200 {
            let row = self.attention(session).await;
            if done(&row["value"]) {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the attention row never got there: {}", self.attention(session).await);
    }

    /// The journal sequence a new snapshot would start at.
    async fn sequence(&mut self) -> String {
        let subscribed = self.result("state.subscribe", json!({"kinds": ["attention"]})).await;
        self.result("state.close", json!({"subscriptionId": subscribed["subscriptionId"]})).await;
        subscribed["sequence"].as_str().unwrap().to_string()
    }
}

fn is(status: &str) -> impl Fn(&Value) -> bool + '_ {
    move |value| value["status"] == status
}

// ----- tests ---------------------------------------------------------------

/// A22 client-free monitoring: no client attaches, and the daemon still
/// follows reports, notifications, progress and the bell.
#[tokio::test]
async fn the_daemon_follows_reports_notifications_and_progress_with_no_client_attached() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let session = client.create(&daemon, json!({})).await;
    let row = client.attention(&session).await;
    assert_eq!(row["id"], session.as_str());
    assert_eq!(
        row["value"],
        json!({"sessionId": session, "status": "unknown", "source": "shell", "unread": false, "isAgent": false,
            "app": null, "message": null, "since": Time::from_unix_millis(T0), "exit": null})
    );
    let fake = daemon.fakes.last();
    fake.print(b"\x1b]7501;state=working:app=claude\x1b\\");
    let value = client.until(&session, is("working")).await["value"].clone();
    assert_eq!(
        (&value["source"], &value["isAgent"], &value["app"]),
        (&json!("report"), &json!(true), &json!("claude"))
    );
    fake.print(b"\x1b]9;Claude needs your permission\x07");
    let value = client.until(&session, is("needsInput")).await["value"].clone();
    assert_eq!((&value["message"], &value["unread"]), (&json!("Claude needs your permission"), &json!(true)));
    fake.print(b"\x1b]9;4;1;40\x07");
    client.until(&session, is("working")).await;
    fake.print(b"\x1b]777;notify;Ghostty;Proceed?\x07");
    let value = client.until(&session, is("needsInput")).await["value"].clone();
    assert_eq!(value["message"], "Ghostty: Proceed?");
    fake.print(b"\x1b]9;4;3\x07\x1b]99;i=k:d=0;kitty\x1b\\\x1b]99;i=k:p=body;asks\x1b\\");
    let value = client.until(&session, |value| value["message"] == "kitty: asks").await["value"].clone();
    assert_eq!(value["status"], "needsInput");
    // A bell in a shell is unread with no status.
    let mut client2 = connect(&daemon).await;
    let shell = client2.create(&daemon, json!({})).await;
    daemon.fakes.last().print(b"\x07");
    let value = client2.until(&shell, |value| value["unread"] == true).await["value"].clone();
    assert_eq!((&value["status"], &value["source"]), (&json!("unknown"), &json!("shell")));
}

/// The `watch-rule` fixture: a partial prompt matches while the status is
/// unknown, another rule cannot replace a held status, the rule's `until`
/// restores what it replaced, typed lines are never tested, a line break
/// typed ends a held status, and a pattern that does not compile is refused.
#[tokio::test]
async fn watch_rules_hold_a_status_until_their_until_or_a_typed_line_break() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let watch = json!([
        {"label": "Password", "pattern": "[Pp]assword: ?$", "status": "needsAuth", "until": null},
        {"label": null, "pattern": "Proceed\\? \\(y/n\\)", "status": "needsInput", "until": "^(yes|no)$"}
    ]);
    let session = client.create(&daemon, json!({"watch": watch})).await;
    let fake = daemon.fakes.last();
    fake.print(b"\r\nProceed? (y/n) ");
    let value = client.until(&session, is("needsInput")).await["value"].clone();
    assert_eq!((&value["source"], &value["unread"]), (&json!("pattern"), &json!(true)));
    fake.print(b"\r\nPassword: ");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(client.attention(&session).await["value"]["status"], "needsInput", "the first rule holds");
    fake.print(b"\r\nyes\r\n");
    let value = client.until(&session, is("unknown")).await["value"].clone();
    assert_eq!((&value["source"], &value["unread"]), (&json!("shell"), &json!(true)), "the replaced status returns");

    // A line typed on is the shell's echo and is never tested.
    let mut attached = client.attach(&session).await;
    client.type_bytes(&mut attached, b"echo Password: ").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let value = client.attention(&session).await["value"].clone();
    assert_eq!((&value["status"], &value["unread"]), (&json!("unknown"), &json!(false)), "typing read it");
    client.type_bytes(&mut attached, b"\r").await;
    fake.print(b"\nPassword: ");
    client.until(&session, is("needsAuth")).await;
    client.type_bytes(&mut attached, b"secret\r").await;
    client.until(&session, is("unknown")).await;

    let bad = json!([{"label": null, "pattern": "(unclosed", "status": "needsInput", "until": null}]);
    let root = client.mutate("root.add", json!({"nativePath": daemon.root.to_str().unwrap()})).await;
    let params = json!({"operationId": new_id(), "deadlineMs": 10_000, "projectId": null,
        "cwd": {"workspaceId": "w1", "rootId": root["row"]["id"], "segments": []},
        "size": {"cols": 40, "rows": 6}, "meta": {}, "argv": ["/bin/sh"], "watch": bad});
    let reply = client.call("terminal.create", params).await;
    assert_eq!(reply["error"]["code"], -32602, "{reply}");
    assert_eq!(reply["error"]["message"], "watch pattern (unclosed does not compile");
}

/// The `focus-two-clients` fixture: a session is focused while either
/// client's attachment last said so; detach and disconnect clear a report,
/// and continuous focus reads a session after a second.
#[tokio::test]
async fn focus_from_either_of_two_clients_suppresses_unread_until_detach_or_disconnect() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let session = a.create(&daemon, json!({})).await;
    let at_a = a.attach(&session).await;
    let at_b = b.attach(&session).await;
    b.focus(&at_b, true).await;
    a.focus(&at_a, false).await;
    let row = a.report(&session, "done").await;
    assert_eq!((&row["value"]["status"], &row["value"]["unread"]), (&json!("done"), &json!(false)), "B's focus");
    // Another connection cannot report focus for B's attachment.
    let other = a.call("terminal.focus", json!({"attachmentId": at_b.id, "focused": false})).await;
    assert_eq!(other["error"]["data"]["kind"], "notFound", "{other}");
    // B detaches: its report goes with the attachment.
    b.result("terminal.detach", json!({"attachmentId": at_b.id})).await;
    a.report(&session, "working").await;
    let params = json!({"sessionId": session, "state": "blocked", "kind": "question", "message": "Continue?"});
    let row = a.mutate("session.report", params).await["row"].clone();
    assert_eq!(
        (&row["value"]["status"], &row["value"]["message"], &row["value"]["unread"]),
        (&json!("needsInput"), &json!("Continue?"), &json!(true)),
        "no attachment is focused"
    );

    // A's continuous focus reads the session after one second.
    a.focus(&at_a, true).await;
    a.until(&session, |value| value["unread"] == false).await;
    // A's connection closes: the session is no longer focused.
    drop(a);
    let mut c = connect(&daemon).await;
    for _ in 0..200 {
        c.report(&session, "working").await;
        if c.report(&session, "done").await["value"]["unread"] == true {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("a closed connection left the session focused");
}

/// Focus in and out reach a program that asked for them, from the
/// attachment that holds control.
#[tokio::test]
async fn the_controlling_attachment_sends_focus_events_to_a_program_that_wants_them() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let session = client.create(&daemon, json!({})).await;
    let fake = daemon.fakes.last();
    let mut attached = client.attach(&session).await;
    client.focus(&attached, true).await;
    assert!(!fake.written().ends_with(b"\x1b[I"), "focus events are off");
    fake.print(b"\x1b[?1004h");
    tokio::time::sleep(Duration::from_millis(100)).await;
    client.type_bytes(&mut attached, b"x").await;
    client.focus(&attached, false).await;
    client.focus(&attached, false).await;
    client.focus(&attached, true).await;
    for _ in 0..200 {
        if fake.written() == b"x\x1b[O\x1b[I" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{:?}", String::from_utf8_lossy(&fake.written()));
}

/// A02/A22: acknowledgments are bound to the observed revision, a stale
/// click never hides newer attention, and every client sees the outcome.
#[tokio::test]
async fn acknowledgments_are_bound_to_revisions_and_reach_every_client() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let session = a.create(&daemon, json!({})).await;
    let done = a.report(&session, "done").await;
    assert_eq!((&done["value"]["status"], &done["value"]["unread"]), (&json!("done"), &json!(true)));
    let at = json!({"sessionId": session, "expectedRevision": done["revision"]});
    let read = a.mutate("attention.markRead", at.clone()).await["row"].clone();
    assert_eq!((&read["value"]["status"], &read["value"]["unread"]), (&json!("done"), &json!(false)));
    let stale = b.refused("attention.markRead", at).await;
    assert_eq!(stale["code"], -32005);
    assert_eq!(stale["data"]["details"], json!({"revision": read["revision"], "status": "done"}));
    let dismissed =
        a.mutate("attention.dismiss", json!({"sessionId": session, "expectedRevision": read["revision"]})).await["row"]
            .clone();
    assert_eq!((&dismissed["value"]["status"], &dismissed["value"]["source"]), (&json!("idle"), &json!("manual")));
    // B hears it through its subscription.
    let heard = loop {
        let event = if let Some(at) = b.events.iter().position(|e| e["method"] == "event.state") {
            b.events.remove(at)
        } else {
            b.next().await
        };
        let changes = event["params"]["changes"].as_array().cloned().unwrap_or_default();
        if let Some(change) = changes.iter().find(|change| change["row"]["revision"] == dismissed["revision"]) {
            break change.clone();
        }
    };
    assert_eq!(heard["kind"], "attention");

    // The agent asks for permission between B's glance and B's click.
    let glanced = dismissed["revision"].clone();
    a.mutate(
        "session.report",
        json!({"sessionId": session, "state": "blocked", "kind": "permission",
        "message": "Run tests?"}),
    )
    .await;
    let stale = b.refused("attention.clear", json!({"sessionId": session, "expectedRevision": glanced})).await;
    assert_eq!((&stale["code"], &stale["data"]["details"]["status"]), (&json!(-32005), &json!("needsPermission")));
    let row = b.attention(&session).await;
    assert_eq!((&row["value"]["status"], &row["value"]["message"]), (&json!("needsPermission"), &json!("Run tests?")));
    // Dismiss is for finished sessions; clear is for the ones that need you.
    let at = json!({"sessionId": session, "expectedRevision": row["revision"]});
    let wrong = b.refused("attention.dismiss", at.clone()).await;
    assert_eq!(wrong["code"], -32005);
    let cleared = b.mutate("attention.clear", at).await["row"].clone();
    assert_eq!((&cleared["value"]["status"], &cleared["value"]["source"]), (&json!("idle"), &json!("manual")));
    let wrong =
        b.refused("attention.clear", json!({"sessionId": session, "expectedRevision": cleared["revision"]})).await;
    assert_eq!(wrong["code"], -32005);
}

/// `attention.dismissAll` acts on the client's journal sequence: any
/// attention change after it conflicts; a project limits it.
#[tokio::test]
async fn dismiss_all_is_bound_to_the_observed_sequence() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let first = client.create(&daemon, json!({})).await;
    let second = client.create(&daemon, json!({})).await;
    let quiet = client.create(&daemon, json!({})).await;
    client.report(&first, "done").await;
    client.mutate("session.report", json!({"sessionId": second, "state": "blocked", "kind": "auth"})).await;
    client.report(&quiet, "working").await;
    let all = ["done", "exited", "needsPermission", "needsInput", "needsAuth", "error"];
    let observed = client.sequence().await;
    client.report(&first, "working").await;
    client.report(&first, "done").await;
    let stale = client.refused("attention.dismissAll", json!({"statuses": all, "expectedSequence": observed})).await;
    assert_eq!(stale["code"], -32005, "{stale}");
    let observed = client.sequence().await;
    let done = client.mutate("attention.dismissAll", json!({"statuses": all, "expectedSequence": observed})).await;
    assert_eq!(done, json!({"rows": 2}));
    for session in [&first, &second] {
        let value = client.attention(session).await["value"].clone();
        assert_eq!((&value["status"], &value["source"]), (&json!("idle"), &json!("manual")));
    }
    assert_eq!(client.attention(&quiet).await["value"]["status"], "working");

    // Only the project's sessions.
    let project = new_id();
    let root =
        client.mutate("root.add", json!({"nativePath": daemon.root.to_str().unwrap()})).await["row"]["id"].clone();
    client
        .mutate(
            "project.put",
            json!({"projectId": project, "expectedRevision": null, "value": {"name": "p",
            "items": [{"kind": "root", "rootId": root}], "meta": {}, "createdAt": Time::from_unix_millis(T0)}}),
        )
        .await;
    let inside = client.create(&daemon, json!({"projectId": project})).await;
    client.report(&inside, "done").await;
    client.report(&first, "working").await;
    client.report(&first, "done").await;
    let observed = client.sequence().await;
    let params = json!({"projectId": project, "statuses": ["done"], "expectedSequence": observed});
    assert_eq!(client.mutate("attention.dismissAll", params).await, json!({"rows": 1}));
    assert_eq!(client.attention(&inside).await["value"]["status"], "idle");
    assert_eq!(client.attention(&first).await["value"]["status"], "done");
    let reply = client
        .call(
            "attention.dismissAll",
            json!({"operationId": new_id(), "deadlineMs": 10_000,
            "statuses": ["working"], "expectedSequence": observed}),
        )
        .await;
    assert_eq!(reply["error"]["code"], -32602, "only finished and blocked statuses: {reply}");
}

/// A20 and A02: exits are attention that outlives the client and the
/// daemon; acknowledgment and removal are deliberate.
#[tokio::test]
async fn exit_attention_survives_reconnect_and_restart_and_goes_with_remove() {
    let dir = fresh_dir();
    let daemon = daemon_at(dir.clone(), &json!({}));
    let mut client = connect(&daemon).await;
    let ok = client.create(&daemon, json!({})).await;
    let ok_fake = daemon.fakes.last();
    let failed = client.create(&daemon, json!({})).await;
    let failed_fake = daemon.fakes.last();
    let running = client.create(&daemon, json!({})).await;
    drop(client);
    ok_fake.exit(0);
    failed_fake.exit(3);
    let mut client = connect(&daemon).await;
    let exited = client.until(&ok, is("exited")).await;
    assert_eq!((&exited["value"]["source"], &exited["value"]["unread"]), (&json!("exit"), &json!(true)));
    assert_eq!((&exited["value"]["exit"]["code"], &exited["value"]["exit"]["reason"]), (&json!(0), &json!("exited")));
    let error = client.until(&failed, is("error")).await;
    assert_eq!(error["value"]["exit"]["code"], 3);
    let refused = client.refused("session.report", json!({"sessionId": ok, "state": "working"})).await;
    assert_eq!(refused["data"]["kind"], "invalidState", "{refused}");
    let dismissed = client
        .mutate("attention.dismiss", json!({"sessionId": ok, "expectedRevision": exited["revision"]}))
        .await["row"]
        .clone();
    assert_eq!((&dismissed["value"]["status"], &dismissed["value"]["unread"]), (&json!("idle"), &json!(false)));
    let incarnation = client.incarnation.clone();
    drop(client);

    stop_keeping_state(daemon);
    let restarted = daemon_at(dir, &json!({}));
    let mut client = connect(&restarted).await;
    assert_ne!(client.incarnation, incarnation);
    assert_eq!(client.attention(&ok).await, dismissed, "the acknowledgment is kept");
    let error = client.attention(&failed).await;
    assert_eq!((&error["value"]["status"], &error["value"]["unread"]), (&json!("error"), &json!(true)));
    assert_eq!(client.attention(&running).await["value"]["status"], "unknown");
    let stale =
        client.refused("attention.clear", json!({"sessionId": failed, "expectedRevision": exited["revision"]})).await;
    assert_eq!(stale["code"], -32005);
    let read = client
        .mutate("attention.markRead", json!({"sessionId": failed, "expectedRevision": error["revision"]}))
        .await["row"]
        .clone();
    let cleared = client
        .mutate("attention.clear", json!({"sessionId": failed, "expectedRevision": read["revision"]}))
        .await["row"]
        .clone();
    assert_eq!((&cleared["value"]["status"], &cleared["value"]["source"]), (&json!("idle"), &json!("manual")));
    let subscribed = client.result("state.subscribe", json!({"kinds": ["session"]})).await;
    let page = client.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
    let row = page["rows"].as_array().unwrap().iter().find(|row| row["id"] == failed).cloned().unwrap();
    client.mutate("terminal.remove", json!({"sessionId": failed, "expectedRevision": row["revision"]})).await;
    assert_eq!(client.attention(&failed).await, Value::Null, "removal takes the attention row");
}

/// A session the last daemon ran is lost to the next one, and so is what
/// it was doing: an agent that asked a question no longer needs input,
/// working is no longer known, while a completion, an error and idle,
/// which happened, are kept as they were. `since` is kept throughout.
#[tokio::test]
async fn a_lost_sessions_attention_no_longer_needs_input() {
    let dir = fresh_dir();
    let daemon = daemon_at(dir.clone(), &json!({}));
    let mut client = connect(&daemon).await;
    let asking = client.create(&daemon, json!({})).await;
    let working = client.create(&daemon, json!({})).await;
    let finished = client.create(&daemon, json!({})).await;
    let failing = client.create(&daemon, json!({})).await;
    let resting = client.create(&daemon, json!({})).await;
    let blocked = client
        .mutate(
            "session.report",
            json!({"sessionId": asking, "state": "blocked", "kind": "question",
            "message": "Proceed?"}),
        )
        .await["row"]
        .clone();
    assert_eq!((&blocked["value"]["status"], &blocked["value"]["unread"]), (&json!("needsInput"), &json!(true)));
    assert_eq!(client.report(&working, "working").await["value"]["status"], "working");
    let done = client.report(&finished, "done").await;
    assert_eq!(done["value"]["status"], "done");
    let failed = client.report(&failing, "error").await;
    assert_eq!(failed["value"]["status"], "error");
    client.report(&resting, "working").await;
    let idle = client.report(&resting, "idle").await;
    assert_eq!(idle["value"]["status"], "idle");
    drop(client);

    stop_keeping_state(daemon);
    let restarted = daemon_at(dir, &json!({}));
    let mut client = connect(&restarted).await;
    let lost = client.attention(&asking).await;
    let value = &lost["value"];
    assert_eq!(
        (&value["status"], &value["unread"], &value["message"], &value["source"]),
        (&json!("unknown"), &json!(false), &Value::Null, &json!("exit")),
        "{lost}"
    );
    assert_ne!(lost["revision"], blocked["revision"], "a changed row has a new revision");
    assert_eq!(value["since"], blocked["value"]["since"], "when the process was lost is not known");
    assert_eq!(client.attention(&working).await["value"]["status"], "unknown");
    assert_eq!(client.attention(&finished).await, done, "a completion is kept");
    assert_eq!(client.attention(&failing).await, failed, "an error is kept");
    assert_eq!(client.attention(&resting).await, idle, "idle is kept");
    let subscribed = client.result("state.subscribe", json!({"kinds": ["session"]})).await;
    let page = client.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
    let state =
        page["rows"].as_array().unwrap().iter().find(|row| row["id"] == asking).unwrap()["value"]["state"].clone();
    assert_eq!(state, "lost");
}

/// A session a client ends on purpose (`terminal.end`) exits: its
/// attention is `exited` and read, never an error, though the process
/// died of a hang-up before anyone typed.
#[tokio::test]
async fn ending_a_session_on_purpose_is_an_exit_not_an_error() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let session = client.create(&daemon, json!({})).await;
    let subscribed = client.result("state.subscribe", json!({"kinds": ["session"]})).await;
    let page = client.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
    client.result("state.close", json!({"subscriptionId": subscribed["subscriptionId"]})).await;
    let row = page["rows"].as_array().unwrap().iter().find(|row| row["id"] == session).cloned().unwrap();
    client
        .mutate("terminal.end", json!({"sessionId": session, "expectedRevision": row["revision"], "force": false}))
        .await;
    let ended = client.until(&session, |value| value["exit"].is_object()).await;
    let value = &ended["value"];
    assert_eq!(
        (&value["status"], &value["source"], &value["unread"], &value["exit"]["reason"]),
        (&json!("exited"), &json!("exit"), &json!(false), &json!("ended")),
        "{ended}"
    );
}

/// `session.report` takes the OSC 7501 bounds.
#[tokio::test]
async fn reports_are_checked_like_osc_7501() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let session = client.create(&daemon, json!({})).await;
    let long = "x".repeat(250);
    let row = client
        .mutate(
            "session.report",
            json!({"sessionId": session, "state": "working", "app": "codex", "id": "a1",
            "message": long}),
        )
        .await["row"]
        .clone();
    assert_eq!((&row["value"]["app"], &row["value"]["isAgent"]), (&json!("codex"), &json!(true)));
    assert_eq!(row["value"]["message"].as_str().unwrap().len(), 200);
    for bad in [json!({"app": "a".repeat(33)}), json!({"message": "bell\u{7}"}), json!({"title": "line\nbreak"})] {
        let mut params = json!({"operationId": new_id(), "deadlineMs": 10_000, "sessionId": session, "state": "idle"});
        for (key, value) in bad.as_object().unwrap() {
            params[key] = value.clone();
        }
        let reply = client.call("session.report", params).await;
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
    let missing = client.refused("session.report", json!({"sessionId": "nope", "state": "idle"})).await;
    assert_eq!(missing["data"]["kind"], "notFound");
}

/// Records the download streams a text message introduces: the daemon
/// sends no data on a stream before the response that introduces it.
fn introduced(value: &Value, into: &mut std::collections::HashSet<u32>) {
    match value {
        Value::Object(map) => {
            if map.get("direction").and_then(Value::as_str) == Some("download")
                && let Some(stream) = map.get("stream").and_then(Value::as_u64)
            {
                into.insert(u32::try_from(stream).unwrap());
            }
            map.values().for_each(|value| introduced(value, into));
        }
        Value::Array(items) => items.iter().for_each(|value| introduced(value, into)),
        _ => {}
    }
}
