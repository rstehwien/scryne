//! Availability and limits under load (Phase 13): `daemon.stop` and
//! `daemon.retire` bound to the inspected revision, draining, the drain
//! race, a daemon that never idles out, the `daemonMemoryBytes` account,
//! every limit at once with a worker panicking, and every limit key
//! advertised as configured. A fake terminal makes PTY behaviour exact and
//! a gated disk makes file requests slow or panic on demand.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_client::terminal::{Output, Replica};
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::{Digest, Id, Time, VERSION};
use scryned::credentials::Store;
use scryned::journal::{Bounds, Journal};
use scryned::opener::Recorder;
use scryned::ops::Operations;
use scryned::platform::{Disk, Ender, ExitStatus, Launch, Process, Spawned, Terminal, Terminals};
use scryned::server::{self, Adapters, Shared, new_id};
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
/// A resize to this many columns panics the session's task.
const PANIC_COLS: u32 = 13;

// ----- a fake terminal ------------------------------------------------------

struct Fake {
    output: Mutex<Option<Sender<Vec<u8>>>>,
    exit: Mutex<Option<Sender<ExitStatus>>>,
}

impl Fake {
    fn print(&self, bytes: &[u8]) {
        if let Some(output) = &*self.output.lock().unwrap() {
            let _ = output.send(bytes.to_vec());
        }
    }

    fn running(&self) -> bool {
        self.exit.lock().unwrap().is_some()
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

/// Echoes what it is sent, as a terminal in echo mode does.
struct FakeWriter(Arc<Fake>);

impl Write for FakeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.print(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct FakeTerminal;

impl Terminal for FakeTerminal {
    fn resize(&self, size: Size) -> io::Result<()> {
        assert_ne!(size.cols, usize::try_from(PANIC_COLS).unwrap(), "a worker panics, as a bug would");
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
    fn end(&self, force: bool) -> io::Result<()> {
        self.0.output.lock().unwrap().take();
        if let Some(exit) = self.0.exit.lock().unwrap().take() {
            let signal = if force { "SIGKILL" } else { "SIGHUP" };
            let _ = exit.send(ExitStatus { code: None, signal: Some(signal.into()) });
        }
        Ok(())
    }
}

#[derive(Default)]
struct FakeTerminals {
    made: Mutex<Vec<Arc<Fake>>>,
}

impl FakeTerminals {
    fn all(&self) -> Vec<Arc<Fake>> {
        self.made.lock().unwrap().clone()
    }
}

impl Terminals for FakeTerminals {
    fn spawn(&self, _launch: &Launch) -> io::Result<Spawned> {
        let (output, output_rx) = channel();
        let (exit, exit_rx) = channel();
        let fake = Arc::new(Fake { output: Mutex::new(Some(output)), exit: Mutex::new(Some(exit)) });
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

// ----- a gated disk ----------------------------------------------------------

/// Opening a file named `slow*` waits until the gate opens; opening one
/// named `panic*` panics on the blocking worker.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
}

impl Gate {
    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

struct GatedDisk(Arc<Gate>);

impl Disk for GatedDisk {
    fn open(&self, path: &Path) -> io::Result<std::fs::File> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        assert!(!name.starts_with("panic"), "a file worker panics, as a bug would");
        if name.starts_with("slow") {
            let open = self.0.open.lock().unwrap();
            let _open = self.0.changed.wait_timeout_while(open, WAIT, |open| !*open).unwrap();
        }
        std::fs::File::open(path)
    }
}

// ----- a daemon and a client ------------------------------------------------

struct Daemon {
    shared: Arc<Shared>,
    secret: String,
    dir: PathBuf,
    root: PathBuf,
    fakes: Arc<FakeTerminals>,
    gate: Arc<Gate>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.gate.release();
        self.shared.terminals.end_all();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fresh_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-availability-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    scryned::platform::private_dir(&dir).unwrap();
    std::fs::create_dir_all(dir.join("work")).unwrap();
    dir
}

fn bounds(limits: &scryne_protocol::Limits) -> Bounds {
    Bounds {
        retention_ms: u64::from(limits.operation_retention_ms),
        active: usize::try_from(limits.active_operations).unwrap(),
        records: usize::try_from(limits.operation_records).unwrap(),
    }
}

fn daemon_with(settings: &Value) -> Daemon {
    let dir = fresh_dir();
    let settings = Settings::parse(&to_toml(settings)).unwrap();
    let limits = settings.limits.clone();
    let mut store = Store::open(&dir, 64).unwrap();
    let now = Time::from_unix_millis(T0);
    let secret = store.issue(new_id(), "test", CredentialSource::Cli, now, server::random32()).unwrap();
    let journal = Journal::open(&dir.join("operations"), bounds(&limits), T0).unwrap();
    let ops = Operations::new(journal, Arc::new(|| T0));
    let id = Id::new("w1").unwrap();
    let opened = Workspace::open(id.clone(), &dir, &settings).unwrap();
    let fakes = Arc::new(FakeTerminals::default());
    let gate = Arc::new(Gate::default());
    let adapters = Adapters {
        spawner: Arc::clone(&fakes) as Arc<dyn Terminals>,
        disk: Arc::new(GatedDisk(Arc::clone(&gate))),
        version: VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
        own_path: std::env::var_os("PATH"),
        opener: Arc::new(Recorder { file: std::env::temp_dir().join("scryned-unused-opener.jsonl"), desktop: false }),
        home: None,
        hidden_tools: Vec::new(),
    };
    let shared = Shared::with_adapters(id, limits, Vec::new(), store, ops, opened, adapters);
    let root = std::fs::canonicalize(dir.join("work")).unwrap();
    Daemon { shared, secret, dir, root, fakes, gate }
}

fn daemon() -> Daemon {
    daemon_with(&json!({}))
}

type Ws = WebSocketStream<DuplexStream>;

struct Client {
    ws: Ws,
    events: Vec<Value>,
    streams: HashMap<u32, Vec<u8>>,
    finals: Vec<u32>,
    next_id: u32,
    /// The stream window credit is granted in.
    window: u64,
}

struct Attached {
    id: String,
    output: u32,
    input: u32,
    replica: Replica,
    records: Output,
    consumed: usize,
    credited: u64,
    sent: u64,
}

const WAIT: Duration = Duration::from_secs(10);

fn initialize(secret: &str) -> Value {
    json!({"version":{"major":0,"minor":4},
        "workspaceId":"w1","client":{"installationId":"i1","instanceId":"r1",
        "name":"test","version":"0","kind":"cli","profile":"light"},"auth":{"kind":"token","secret":secret}})
}

/// A connection that has only upgraded.
async fn open(daemon: &Daemon) -> Client {
    let (client, server_side) = tokio::io::duplex(1 << 22);
    tokio::spawn(server::upgrade(Arc::clone(&daemon.shared), server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let window = u64::from(daemon.shared.limits.stream_window_bytes);
    Client { ws, events: Vec::new(), streams: HashMap::new(), finals: Vec::new(), next_id: 0, window }
}

/// An initialized, synchronized connection; the initialize result too.
async fn connect_initialized(daemon: &Daemon) -> (Client, Value) {
    let mut client = open(daemon).await;
    let init = client.result("connection.initialize", initialize(&daemon.secret)).await;
    client.sync().await;
    (client, init)
}

async fn connect(daemon: &Daemon) -> Client {
    connect_initialized(daemon).await.0
}

impl Client {
    async fn next(&mut self) -> Value {
        loop {
            if let Some(text) = self.read().await {
                return text;
            }
        }
    }

    async fn read(&mut self) -> Option<Value> {
        let message = tokio::time::timeout(WAIT, self.ws.next()).await.expect("a message in time");
        match message {
            Some(Ok(Message::Text(text))) => Some(serde_json::from_str(text.as_str()).unwrap()),
            Some(Ok(Message::Binary(bytes))) => {
                let frame = Frame::decode(&bytes, 65_536).unwrap();
                let buffer = self.streams.entry(frame.stream).or_default();
                assert_eq!(u64::try_from(buffer.len()).unwrap(), frame.offset, "contiguous offsets");
                buffer.extend_from_slice(frame.payload);
                if frame.last {
                    self.finals.push(frame.stream);
                }
                None
            }
            Some(Ok(Message::Close(frame))) => panic!("closed: {frame:?}"),
            Some(Ok(_)) => None,
            other => panic!("transport ended: {other:?}"),
        }
    }

    /// Reads until the daemon closes the connection; its close code.
    async fn closed(&mut self) -> u16 {
        loop {
            match tokio::time::timeout(WAIT, self.ws.next()).await.expect("a close in time") {
                Some(Ok(Message::Close(Some(frame)))) => return u16::from(frame.code),
                Some(Ok(Message::Text(text))) => self.events.push(serde_json::from_str(text.as_str()).unwrap()),
                Some(Ok(_)) => {}
                other => panic!("no close frame: {other:?}"),
            }
        }
    }

    async fn pump(&mut self) {
        if let Some(message) = self.read().await {
            self.events.push(message);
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

    async fn send(&mut self, method: &str, params: &Value) -> String {
        self.send_or_closed(method, params).await.expect("the connection is open")
    }

    /// Sends a request, or `None` when the daemon closed the connection
    /// before all of it was sent.
    async fn send_or_closed(&mut self, method: &str, params: &Value) -> Option<String> {
        self.next_id += 1;
        let id = format!("q{}", self.next_id);
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        self.ws.send(Message::Text(request.to_string().into())).await.ok().map(|()| id)
    }

    /// The reply to request `id`, keeping events and other replies.
    async fn reply(&mut self, id: &str) -> Value {
        if let Some(at) = self.events.iter().position(|message| message["id"] == id) {
            return self.events.remove(at);
        }
        loop {
            let message = self.next().await;
            if message["id"] == id {
                return message;
            }
            self.events.push(message);
        }
    }

    /// The reply to request `id`, or `None` when the daemon closed the
    /// connection before it read the request.
    async fn reply_or_closed(&mut self, id: &str) -> Option<Value> {
        loop {
            match tokio::time::timeout(WAIT, self.ws.next()).await.expect("a reply or a close in time") {
                Some(Ok(Message::Text(text))) => {
                    let message: Value = serde_json::from_str(text.as_str()).unwrap();
                    if message["id"] == id {
                        return Some(message);
                    }
                    self.events.push(message);
                }
                Some(Ok(Message::Close(_))) | None => return None,
                Some(Ok(_)) => {}
                Some(Err(error)) => panic!("transport failed: {error}"),
            }
        }
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, &params).await;
        self.reply(&id).await
    }

    async fn result(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params).await;
        reply.get("result").cloned().unwrap_or_else(|| panic!("{method}: {reply}"))
    }

    /// The error a request was refused with.
    async fn error(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params).await;
        reply.get("error").cloned().unwrap_or_else(|| panic!("{method} was not refused: {reply}"))
    }

    fn mutation(params: &mut Value) {
        if params.get("operationId").is_none() {
            params["operationId"] = json!(new_id());
        }
        params["deadlineMs"] = json!(10_000);
    }

    async fn operation(&mut self, method: &str, mut params: Value) -> Value {
        Self::mutation(&mut params);
        self.result(method, params).await["operation"].clone()
    }

    async fn mutate(&mut self, method: &str, params: Value) -> Value {
        let operation = self.operation(method, params).await;
        assert_eq!(operation["state"], "succeeded", "{method}: {operation}");
        operation["value"].clone()
    }

    /// The error of a mutation refused before admission, or of one that
    /// was admitted and failed.
    async fn refused(&mut self, method: &str, mut params: Value) -> Value {
        Self::mutation(&mut params);
        let reply = self.call(method, params).await;
        if let Some(error) = reply.get("error") {
            return error.clone();
        }
        let operation = &reply["result"]["operation"];
        assert_eq!(operation["state"], "failed", "{method}: {reply}");
        operation["error"].clone()
    }

    /// A mutation's value on success, its error otherwise.
    async fn attempt(&mut self, method: &str, mut params: Value) -> Result<Value, Value> {
        Self::mutation(&mut params);
        let reply = self.call(method, params).await;
        if let Some(error) = reply.get("error") {
            return Err(error.clone());
        }
        let operation = &reply["result"]["operation"];
        if operation["state"] == "succeeded" { Ok(operation["value"].clone()) } else { Err(operation["error"].clone()) }
    }

    /// The next reply that is an error with a null ID.
    async fn null_error(&mut self) -> Value {
        loop {
            let message = self.next().await;
            if message["id"].is_null() && message.get("error").is_some() {
                return message["error"].clone();
            }
            self.events.push(message);
        }
    }

    async fn event(&mut self, method: &str) -> Value {
        if let Some(at) = self.events.iter().position(|event| event["method"] == method) {
            return self.events.remove(at);
        }
        loop {
            let message = self.next().await;
            if message["method"] == method {
                return message;
            }
            self.events.push(message);
        }
    }

    async fn fill(&mut self, stream: u32, length: usize) {
        while self.streams.get(&stream).map_or(0, Vec::len) < length && !self.finals.contains(&stream) {
            self.pump().await;
        }
    }

    async fn location(&mut self, daemon: &Daemon) -> Value {
        let row = self.mutate("root.add", json!({"nativePath": daemon.root.to_str().unwrap()})).await;
        json!({"workspaceId": "w1", "rootId": row["row"]["id"], "segments": []})
    }

    fn create_params(cwd: &Value) -> Value {
        json!({"projectId": null, "cwd": cwd, "size": {"cols": 40, "rows": 6}, "meta": {}, "argv": ["fake-shell"]})
    }

    async fn create(&mut self, cwd: &Value) -> String {
        let value = self.mutate("terminal.create", Self::create_params(cwd)).await;
        value["sessionId"].as_str().unwrap().to_string()
    }

    async fn attach(&mut self, session: &str) -> Attached {
        let credit = self.window.to_string();
        let attachment = self.result("terminal.attach", json!({"sessionId": session, "credit": credit})).await;
        let checkpoint = &attachment["checkpoint"];
        let stream = u32::try_from(checkpoint["stream"].as_u64().unwrap()).unwrap();
        let length: u64 = checkpoint["length"].as_str().unwrap().parse().unwrap();
        self.fill(stream, usize::try_from(length).unwrap()).await;
        let bytes = self.streams.remove(&stream).unwrap_or_default();
        let digest: Digest = serde_json::from_value(checkpoint["sha256"].clone()).unwrap();
        let sequence: u64 = attachment["sequence"].as_str().unwrap().parse().unwrap();
        let replica = Replica::from_checkpoint(&bytes, length, &digest, sequence).unwrap();
        self.result("stream.finish", json!({"stream": stream, "sha256": digest})).await;
        let ready = json!({"attachmentId": attachment["attachmentId"], "checkpointId": attachment["checkpointId"],
            "sequence": attachment["sequence"]});
        self.result("terminal.ready", ready).await;
        let output = u32::try_from(attachment["output"]["stream"].as_u64().unwrap()).unwrap();
        let input = u32::try_from(attachment["input"]["stream"].as_u64().unwrap()).unwrap();
        self.result("stream.credit", json!({"stream": output, "through": self.window.to_string()})).await;
        Attached {
            id: attachment["attachmentId"].as_str().unwrap().to_string(),
            output,
            input,
            replica,
            records: Output::new(1 << 20),
            consumed: 0,
            credited: self.window,
            sent: 0,
        }
    }

    async fn type_bytes(&mut self, attached: &mut Attached, bytes: &[u8]) {
        let frame = Frame { stream: attached.input, offset: attached.sent, last: false, payload: bytes };
        self.ws.send(Message::Binary(frame.encode().into())).await.unwrap();
        attached.sent += u64::try_from(bytes.len()).unwrap();
    }

    async fn apply(&mut self, attached: &mut Attached) {
        let bytes = self.streams.get(&attached.output).map(|b| b[attached.consumed..].to_vec()).unwrap_or_default();
        attached.consumed += bytes.len();
        for update in attached.records.push(&bytes).unwrap() {
            attached.replica.apply(&update).unwrap();
        }
        let consumed = u64::try_from(attached.consumed).unwrap();
        if consumed + self.window / 2 > attached.credited {
            attached.credited = consumed + self.window;
            let credit = json!({"stream": attached.output, "through": attached.credited.to_string()});
            self.send("stream.credit", &credit).await;
        }
    }

    /// Waits until the attachment's screen shows `needle`.
    async fn shows(&mut self, attached: &mut Attached, needle: &str) {
        for _ in 0..5000 {
            self.apply(attached).await;
            if screen_text(&attached.replica).contains(needle) {
                return;
            }
            if tokio::time::timeout(Duration::from_secs(9), self.pump()).await.is_err() {
                break;
            }
        }
        panic!("{needle:?} never appeared:\n{}", screen_text(&attached.replica));
    }

    async fn inspect(&mut self) -> Value {
        self.result("daemon.inspect", json!({})).await
    }
}

fn screen_text(replica: &Replica) -> String {
    let row_text = |row: &scryne_protocol::screen::RowData| -> String {
        row.runs
            .iter()
            .map(|run| run.text.clone().unwrap_or_else(|| " ".repeat(usize::try_from(run.n).unwrap())))
            .collect()
    };
    let history = replica.screen.scrollback.rows.iter().map(row_text);
    history.chain(replica.active().iter().map(row_text)).collect::<Vec<_>>().join("\n")
}

async fn session_state(client: &mut Client, session: &str) -> Value {
    let subscribed = client.result("state.subscribe", json!({"kinds": ["session"]})).await;
    let page = client.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
    client.result("state.close", json!({"subscriptionId": subscribed["subscriptionId"]})).await;
    let rows = page["rows"].as_array().unwrap();
    rows.iter().find(|row| row["id"] == session).map_or(Value::Null, |row| row["value"]["state"].clone())
}

async fn until_state(client: &mut Client, session: &str, state: &str) {
    for _ in 0..200 {
        if session_state(client, session).await == state {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("{session} never became {state}: {}", session_state(client, session).await);
}

fn kind(error: &Value) -> &str {
    error["data"]["kind"].as_str().unwrap_or_default()
}

fn resource(error: &Value) -> &str {
    error["data"]["details"]["resource"].as_str().unwrap_or_default()
}

/// Whether the daemon was told to exit within `wait`.
async fn exits_within(shared: &Shared, wait: Duration) -> Option<&'static str> {
    tokio::time::timeout(wait, shared.exited()).await.ok()
}

// ----- stop, retire and drain ------------------------------------------------

#[tokio::test]
async fn stop_is_bound_to_the_inspected_revision_and_the_confirmed_sessions() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let first = client.create(&cwd).await;
    let inspected = client.inspect().await;
    assert_eq!((&inspected["state"], &inspected["sessions"]), (&json!("running"), &json!(1)));

    // A new session after inspect: the confirmation is stale, nothing ends.
    let second = client.create(&cwd).await;
    let stale_op = new_id();
    let stale = client
        .refused(
            "daemon.stop",
            json!({"operationId": stale_op, "expectedRevision": inspected["revision"], "sessionIds": [first]}),
        )
        .await;
    assert_eq!((stale["code"].as_i64(), kind(&stale)), (Some(-32005), "conflict"), "{stale}");
    let current = client.inspect().await;
    assert_eq!(stale["data"]["details"]["revision"], current["revision"]);
    assert!(daemon.shared.ops.get(&stale_op).is_none(), "refused before admission: no record");

    // Every running session must be confirmed.
    let partial =
        client.refused("daemon.stop", json!({"expectedRevision": current["revision"], "sessionIds": [first]})).await;
    assert_eq!(kind(&partial), "conflict");
    let mut running = vec![first.clone(), second.clone()];
    running.sort();
    assert_eq!(partial["data"]["details"]["sessionIds"], json!(running));
    assert!(daemon.fakes.all().iter().all(|fake| fake.running()), "nothing ended");
    assert_eq!(exits_within(&daemon.shared, Duration::from_millis(50)).await, None);

    // Confirmed: both end, the outcome is recorded, then the daemon exits
    // and closes the connection after the reply.
    let stop_op = new_id();
    let stop = json!({"operationId": stop_op, "expectedRevision": current["revision"], "sessionIds": running});
    let stopped = client.mutate("daemon.stop", stop.clone()).await;
    assert_eq!(stopped, json!({"stopped": true}));
    assert!(daemon.fakes.all().iter().all(|fake| !fake.running()), "the confirmed sessions ended");
    assert_eq!(exits_within(&daemon.shared, WAIT).await, Some("stopped"));
    assert_eq!(client.closed().await, 1000);
    let recorded = daemon.shared.ops.get(&stop_op).unwrap();
    assert_eq!(recorded.state, scryne_protocol::types::OperationState::Succeeded);
    let limits = scryne_protocol::Limits::default();
    let journal = Journal::open(&daemon.dir.join("operations"), bounds(&limits), T0).unwrap();
    let next_start = journal.get(&stop_op).cloned().unwrap();
    assert_eq!(next_start.state, scryne_protocol::types::OperationState::Succeeded, "queryable on the next start");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_drain_race_never_starts_an_unconfirmed_session() {
    for round in 0..12 {
        let daemon = daemon();
        let mut creator = connect(&daemon).await;
        let mut stopper = connect(&daemon).await;
        let cwd = creator.location(&daemon).await;
        let inspected = stopper.inspect().await;
        // A create and a stop of what inspect showed, from two connections
        // at once: whichever is admitted first wins, and the other never
        // takes effect.
        let mut create = Client::create_params(&cwd);
        Client::mutation(&mut create);
        let stop = json!({"operationId": new_id(), "deadlineMs": 10_000,
            "expectedRevision": inspected["revision"], "sessionIds": []});
        let (created, stopped) = if round % 2 == 0 {
            let create_id = creator.send("terminal.create", &create).await;
            let stop_id = stopper.send("daemon.stop", &stop).await;
            tokio::join!(creator.reply_or_closed(&create_id), stopper.reply(&stop_id))
        } else {
            let stop_id = stopper.send("daemon.stop", &stop).await;
            // Admitted first, the stop may close even before the create is
            // sent.
            let create_id = creator.send_or_closed("terminal.create", &create).await;
            let created = async {
                match &create_id {
                    Some(id) => creator.reply_or_closed(id).await,
                    None => None,
                }
            };
            tokio::join!(created, stopper.reply(&stop_id))
        };
        // A stopping daemon may close before it reads the create at all.
        let created = created.unwrap_or_else(|| json!({"error": {"data": {"kind": "draining"}}}));
        let stop_won = stopped["result"]["operation"]["state"] == "succeeded";
        let create_won = created["result"]["operation"]["state"] == "succeeded";
        assert!(stop_won != create_won, "round {round}: exactly one wins: {created} {stopped}");
        if stop_won {
            let error =
                created.get("error").cloned().unwrap_or_else(|| created["result"]["operation"]["error"].clone());
            assert_eq!(kind(&error), "draining", "round {round}: {created}");
            assert!(daemon.fakes.all().iter().all(|fake| !fake.running()), "no session outlives the stop");
            assert_eq!(exits_within(&daemon.shared, WAIT).await, Some("stopped"));
        } else {
            assert_eq!(kind(&stopped["error"]), "conflict", "round {round}: {stopped}");
            assert!(daemon.fakes.all().iter().all(|fake| fake.running()));
            assert_eq!(exits_within(&daemon.shared, Duration::from_millis(20)).await, None);
        }
    }
}

#[tokio::test]
async fn retire_drains_existing_work_refuses_new_work_and_exits_when_drained() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd).await;
    let mut attached = client.attach(&session).await;
    client.shows(&mut attached, "$ ").await;
    let inspected = client.inspect().await;
    let retired = client.mutate("daemon.retire", json!({"expectedRevision": inspected["revision"]})).await;
    assert_eq!(retired, json!({"state": "draining"}));
    assert_eq!(client.inspect().await["state"], "draining");
    let (mut other, init) = connect_initialized(&daemon).await;
    assert_eq!(init["state"], "draining", "initialize reports draining");

    // New processes, jobs, saves, folder, rename and delete changes,
    // metadata and token issuance are refused.
    let refusals = [
        ("terminal.create", Client::create_params(&cwd)),
        ("terminal.resume", json!({"sessionId": session, "mode": "restart"})),
        ("root.add", json!({"nativePath": daemon.root.to_str().unwrap()})),
        (
            "project.put",
            json!({"projectId": "p1", "expectedRevision": null,
            "value": {"name": "p", "items": [], "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"}}),
        ),
        ("search.text", json!({"rootIds": [cwd["rootId"]], "query": "x", "regex": false, "caseSensitive": false})),
        ("git.discover", json!({"rootId": cwd["rootId"]})),
        ("credential.issue", json!({"label": "late"})),
        ("file.mkdir", json!({"location": at(&cwd, &["new"])})),
        ("file.rename", json!({"location": at(&cwd, &["a"]), "to": at(&cwd, &["b"])})),
        ("file.copy", json!({"location": at(&cwd, &["a"]), "to": at(&cwd, &["b"])})),
        ("file.delete", json!({"location": at(&cwd, &["a"]), "permanent": true})),
    ];
    for (method, params) in refusals {
        let error = other.refused(method, params).await;
        assert_eq!(kind(&error), "draining", "{method}: {error}");
    }
    let upload =
        other.error("upload.open", json!({"purpose": "file", "length": "1", "sha256": Digest::of(b"x")})).await;
    assert_eq!(kind(&upload), "draining");

    // Existing work goes on: input, reads, attention actions.
    client.type_bytes(&mut attached, b"still here").await;
    client.shows(&mut attached, "still here").await;
    let reported = other.mutate("session.report", json!({"sessionId": session, "state": "done"})).await;
    let read = other
        .mutate("attention.markRead", json!({"sessionId": session, "expectedRevision": reported["row"]["revision"]}))
        .await;
    assert_eq!(read["row"]["value"]["unread"], false, "attention actions continue while draining");
    assert!(other.result("file.list", json!({"location": cwd})).await["items"].is_array(), "reads continue");
    assert_eq!(exits_within(&daemon.shared, Duration::from_millis(300)).await, None, "a session still runs");

    // Termination is allowed; once nothing runs, the retired daemon exits.
    let row = other.result("state.subscribe", json!({"kinds": ["session"]})).await;
    let page = other.result("state.page", json!({"snapshotId": row["snapshotId"]})).await;
    let revision = page["rows"][0]["revision"].clone();
    other.mutate("terminal.end", json!({"sessionId": session, "expectedRevision": revision, "force": false})).await;
    assert_eq!(exits_within(&daemon.shared, WAIT).await, Some("retired"));
    assert_eq!(other.closed().await, 1000);
    assert_eq!(client.closed().await, 1000);
}

#[tokio::test(start_paused = true)]
async fn an_idle_daemon_never_exits() {
    let dir = fresh_dir();
    let state = dir.join("state");
    let paths = scryned::paths::Paths {
        settings: dir.join("settings.toml"),
        runtime: state.join("run"),
        state,
        test_trash: None,
        test_version: None,
        test_program_version: None,
        test_opener: None,
        test_no_desktop: false,
        test_hide_tools: Vec::new(),
        test_reads: None,
    };
    scryned::platform::private_dir(&paths.state).unwrap();
    let mut store = Store::open(&paths.state, 64).unwrap();
    let secret = store.issue(new_id(), "test", CredentialSource::Cli, Time::from_unix_millis(T0), server::random32());
    let secret = secret.unwrap();
    let settings = json!({"listeners": [{"address": "127.0.0.1:0"}], "profileDetection": {"enabled": false}});
    let settings = Settings::parse(&to_toml(&settings)).unwrap();
    let running = scryned::daemon::start(&paths, settings, scryned::ops::system_clock()).await.unwrap();
    // Eleven minutes with no client and no session, its periodic work and
    // all: it is still serving.
    tokio::time::sleep(Duration::from_mins(11)).await;
    assert_eq!(exits_within(&running.shared, Duration::ZERO).await, None, "eleven idle minutes later");
    assert!(paths.descriptor().exists());
    let workspace = running.shared.workspace_id.clone();
    let (client, server_side) = tokio::io::duplex(1 << 16);
    tokio::spawn(server::upgrade(Arc::clone(&running.shared), server_side, None));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let mut client =
        Client { ws, events: Vec::new(), streams: HashMap::new(), finals: Vec::new(), next_id: 0, window: 0 };
    let mut params = initialize(&secret);
    params["workspaceId"] = json!(workspace);
    let init = client.result("connection.initialize", params).await;
    assert_eq!(init["state"], "running");
    drop(running);
    let _ = std::fs::remove_dir_all(&dir);
}

// ----- daemon memory ---------------------------------------------------------

/// The memory a 40×6 session with `rows` of history takes.
fn full_session(rows: usize) -> usize {
    (2 * 6 + 1 + rows) * 40 * scryned::term::CELL_BYTES
}

#[tokio::test]
async fn daemon_memory_refuses_new_sessions_and_attaches_and_frees_with_a_session() {
    const HISTORY: usize = 50;
    let full = full_session(HISTORY);
    // New work may use seven full sessions' worth; an eighth is reserved
    // for running traffic.
    let budget = 8 * full;
    let settings = json!({"limits": {"daemonMemoryBytes": budget, "terminalScrollbackRows": HISTORY,
        "terminalHistoryBytes": 4096}});
    let daemon = daemon_with(&settings);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let first = client.create(&cwd).await;
    let mut viewer = client.attach(&first).await;
    // Connected before the account fills: a snapshot to sync is new work.
    let mut other = connect(&daemon).await;
    let lines = (0..2 * HISTORY).fold(String::new(), |lines, n| lines + &format!("line {n}\r\n"));

    // Sessions with full history fill the account; the next create fails.
    let refusal = loop {
        let fake = daemon.fakes.all().last().cloned().unwrap();
        fake.print(lines.as_bytes());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(daemon.shared.memory.used() <= u64::try_from(budget).unwrap(), "never past the budget");
        match client.attempt("terminal.create", Client::create_params(&cwd)).await {
            Ok(_) => assert!(daemon.shared.terminals.live() < 12, "the account never filled"),
            Err(error) => break error,
        }
    };
    assert_eq!(resource(&refusal), "daemonMemoryBytes", "{refusal}");
    assert_eq!(refusal["data"]["details"]["limit"], budget);
    let live = daemon.shared.terminals.live();
    assert!(live >= 5, "about seven sessions fit: {live}");

    // Attaching needs a checkpoint copy: refused with the same resource.
    let attach = other.error("terminal.attach", json!({"sessionId": first})).await;
    assert_eq!(resource(&attach), "daemonMemoryBytes", "{attach}");

    // Running sessions keep working: typing reaches the viewer attached
    // before the account filled.
    let resets: Vec<&Value> = client.events.iter().filter(|e| e["method"] == "event.terminalReset").collect();
    assert!(resets.is_empty(), "the viewer was not reset: {resets:?}");
    client.type_bytes(&mut viewer, b"echo works").await;
    client.shows(&mut viewer, "echo works").await;
    assert!(daemon.shared.memory.used() <= u64::try_from(budget).unwrap());

    // Freeing a session admits a new one.
    let first_row = daemon.shared.state.get("session", &Id::new(&first).unwrap()).unwrap();
    let end = json!({"sessionId": first, "expectedRevision": first_row.revision, "force": false});
    client.mutate("terminal.end", end).await;
    for _ in 0..200 {
        if daemon.shared.terminals.live() < live {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(daemon.shared.terminals.live() < live, "the ended session is gone");
    client.create(&cwd).await;
}

#[tokio::test]
async fn reads_and_checkpoints_are_charged_before_they_are_made() {
    let daemon = daemon_with(&json!({"limits": {"daemonMemoryBytes": 400000, "checkpointBytesGlobal": 1}}));
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    std::fs::write(daemon.root.join("big"), vec![b'x'; 300_000]).unwrap();
    let file =
        json!({"workspaceId": "w1", "rootId": cwd["rootId"], "segments": [{"encoding": "utf8", "value": "big"}]});
    let stat = client.result("file.stat", json!({"file": file})).await;
    let revision = stat["version"]["revision"].clone();
    // Admission leaves an eighth (50,000 bytes) for running traffic: a
    // 360,000-byte range does not fit, a 300,000-byte one does.
    let refused = client
        .error("file.read", json!({"file": file, "expectedRevision": revision, "offset": "0", "length": 360_000}))
        .await;
    assert_eq!(resource(&refused), "daemonMemoryBytes", "{refused}");
    let read = client
        .result("file.read", json!({"file": file, "expectedRevision": revision, "offset": "0", "length": 300_000}))
        .await;
    assert!(daemon.shared.memory.used() >= 300_000, "the bytes waiting for credit are charged");
    let stream = u32::try_from(read["stream"]["stream"].as_u64().unwrap()).unwrap();
    client.result("stream.credit", json!({"stream": stream, "through": "1048576"})).await;
    client.fill(stream, 300_000).await;
    client.result("stream.finish", json!({"stream": stream, "sha256": read["stream"]["sha256"]})).await;
    assert!(daemon.shared.memory.used() < 100_000, "sent bytes are released");

    // A checkpoint copy is charged to the global checkpoint budget too.
    let session = client.create(&cwd).await;
    let refused = client.error("terminal.attach", json!({"sessionId": session})).await;
    assert_eq!(resource(&refused), "checkpointBytesGlobal", "{refused}");
    assert_eq!(daemon.shared.checkpoints.used(), 0);
}

// ----- every limit at once ---------------------------------------------------

#[tokio::test]
async fn every_bound_at_once_keeps_healthy_clients_working_and_leaks_nothing() {
    let settings = &json!({"limits": {"connections": 4, "unauthenticatedConnections": 2, "sessions": 3,
        "requestsPerConnection": 4, "requestsGlobal": 6, "streamsPerConnection": 8, "streamsGlobal": 16,
        "subscriptionsPerConnection": 3, "subscriptionsGlobal": 6, "checkpointsPerSession": 1,
        "connectionQueueBytes": 65536, "controlReserveBytes": 16384, "streamWindowBytes": 65536,
        "batchItems": 4, "jsonDepth": 8, "textMessageBytes": 65536, "daemonMemoryBytes": 4194304,
        "terminalScrollbackRows": 100}});
    let daemon = daemon_with(settings);
    let mut healthy = connect(&daemon).await;
    let cwd = healthy.location(&daemon).await;
    let session = healthy.create(&cwd).await;
    let mut viewer = healthy.attach(&session).await;
    std::fs::write(daemon.root.join("slow"), b"slow").unwrap();
    std::fs::write(daemon.root.join("panic"), b"panic").unwrap();
    let named = |name: &str| json!({"workspaceId": "w1", "rootId": cwd["rootId"], "segments": [{"encoding": "utf8", "value": name}]});

    // Sessions and checkpoints.
    let mut busy = connect(&daemon).await;
    let middle = busy.create(&cwd).await;
    let third = busy.create(&cwd).await;
    let sessions = busy.refused("terminal.create", Client::create_params(&cwd)).await;
    assert_eq!(resource(&sessions), "sessions", "{sessions}");
    let pending = busy.result("terminal.attach", json!({"sessionId": third})).await;
    let checkpoints = healthy.error("terminal.attach", json!({"sessionId": third})).await;
    assert_eq!(resource(&checkpoints), "checkpointsPerSession", "{checkpoints}");
    busy.result("stream.cancel", json!({"stream": pending["checkpoint"]["stream"]})).await;

    // Streams: three per attaching session, eight on a connection.
    let mut streams = connect(&daemon).await;
    let mut held = Vec::new();
    for _ in 0..2 {
        held.push(streams.result("terminal.attach", json!({"sessionId": session})).await);
        streams.result("terminal.detach", json!({"attachmentId": held.last().unwrap()["attachmentId"]})).await;
    }
    let first = streams.result("terminal.attach", json!({"sessionId": session})).await;
    let second = streams.result("terminal.attach", json!({"sessionId": third})).await;
    let more = streams.error("terminal.attach", json!({"sessionId": middle})).await;
    assert_eq!(resource(&more), "streamsPerConnection", "{more}");
    for attachment in [&first, &second] {
        streams.result("terminal.detach", json!({"attachmentId": attachment["attachmentId"]})).await;
    }

    // A slow viewer is shed; the healthy viewer is not.
    let slow_viewer = busy.attach(&third).await;
    let flood = b"flood ".repeat(4096);
    let fakes = daemon.fakes.all();
    for _ in 0..20 {
        fakes[2].print(&flood);
    }
    // The checkpoint cancelled above reset that attachment first.
    let mut reset = busy.event("event.terminalReset").await;
    while reset["params"]["reason"] == "cancelled" {
        reset = busy.event("event.terminalReset").await;
    }
    assert_eq!(reset["params"]["attachmentId"].as_str(), Some(slow_viewer.id.as_str()));
    assert_eq!(reset["params"]["reason"], "slow");

    // Subscriptions, wire bounds, connections.
    let mut subscriber = connect(&daemon).await;
    for _ in 0..2 {
        subscriber.result("state.subscribe", json!({"kinds": ["root"]})).await;
    }
    let subscriptions = subscriber.error("state.subscribe", json!({"kinds": ["root"]})).await;
    assert_eq!(resource(&subscriptions), "subscriptionsPerConnection");
    let batch: Vec<Value> = (0..5)
        .map(
            |n| json!({"jsonrpc": "2.0", "id": format!("b{n}"), "method": "connection.ping", "params": {"nonce": "n"}}),
        )
        .collect();
    subscriber.ws.send(Message::Text(Value::Array(batch).to_string().into())).await.unwrap();
    assert_eq!(subscriber.null_error().await["code"], -32600, "a batch past batchItems");
    let deep = format!("{}1{}", "[".repeat(9), "]".repeat(9));
    let request = format!(r#"{{"jsonrpc":"2.0","id":"d","method":"connection.ping","params":{{"nonce":{deep}}}}}"#);
    subscriber.ws.send(Message::Text(request.into())).await.unwrap();
    assert_eq!(subscriber.null_error().await["code"], -32700, "nesting past jsonDepth");
    let global = streams.error("state.subscribe", json!({"kinds": ["root"]})).await;
    assert_eq!(resource(&global), "subscriptionsGlobal", "{global}");
    let refused = tokio::io::duplex(1 << 16);
    tokio::spawn(server::upgrade(Arc::clone(&daemon.shared), refused.1, None));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let upgrade = tokio_tungstenite::client_async(request, refused.0).await;
    assert!(upgrade.is_err(), "a fifth connection is refused at upgrade");
    subscriber.ws.send(Message::Text("x".repeat(65_537).into())).await.unwrap();
    assert_eq!(subscriber.closed().await, 1009, "text past textMessageBytes");

    // A worker panics; the healthy client goes on.
    let panicked = healthy.error("file.stat", json!({"file": named("panic")})).await;
    assert_eq!(kind(&panicked), "io", "a panicking file worker is an error reply: {panicked}");

    // Requests in flight on a slow worker, per connection and in all.
    let mut waiting = Vec::new();
    for _ in 0..4 {
        waiting.push(streams.send("file.stat", &json!({"file": named("slow")})).await);
    }
    let per_connection = streams.error("operation.get", json!({"operationId": "x"})).await;
    assert_eq!(resource(&per_connection), "requestsPerConnection");
    let mut busy_waiting = Vec::new();
    for _ in 0..2 {
        busy_waiting.push(busy.send("file.stat", &json!({"file": named("slow")})).await);
    }
    let mut in_all = Value::Null;
    for _ in 0..100 {
        in_all = healthy.call("operation.get", json!({"operationId": "x"})).await;
        if resource(&in_all["error"]) == "requestsGlobal" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(resource(&in_all["error"]), "requestsGlobal", "{in_all}");
    daemon.gate.release();
    for id in &waiting {
        assert!(streams.reply(id).await.get("result").is_some());
    }
    for id in &busy_waiting {
        assert!(busy.reply(id).await.get("result").is_some());
    }
    for _ in 0..40 {
        healthy.result("connection.ping", json!({"nonce": "n"})).await;
    }

    healthy.type_bytes(&mut viewer, b"healthy").await;
    healthy.shows(&mut viewer, "healthy").await;
    assert!(daemon.shared.memory.used() <= 4_194_304);

    // Everyone leaves and every session ends: nothing stays charged.
    drop((busy, streams, subscriber, healthy));
    daemon.shared.terminals.end_all();
    for _ in 0..200 {
        let settled = daemon.shared.connection_count() == 0
            && daemon.shared.streams.load(Ordering::SeqCst) == 0
            && daemon.shared.terminals.live() == 0
            && daemon.shared.memory.used() == 0
            && daemon.shared.checkpoints.used() == 0;
        if settled {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!(
        "accounting leaked: {} connections, {} streams, {} sessions, {} memory bytes, {} checkpoint bytes",
        daemon.shared.connection_count(),
        daemon.shared.streams.load(Ordering::SeqCst),
        daemon.shared.terminals.live(),
        daemon.shared.memory.used(),
        daemon.shared.checkpoints.used(),
    );
}

#[tokio::test]
async fn a_panicking_session_task_takes_nothing_with_it() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd).await;
    let attached = client.attach(&session).await;
    let control =
        client.mutate("terminal.takeControl", json!({"attachmentId": attached.id, "expectedGeneration": "0"})).await;
    let generation = control["control"]["generation"].clone();
    let resize = json!({"attachmentId": attached.id, "expectedGeneration": generation,
        "size": {"cols": PANIC_COLS, "rows": 6}});
    let failed = client.refused("terminal.resize", resize).await;
    assert_eq!(kind(&failed), "notFound", "the session's task is gone: {failed}");
    let reset = client.event("event.terminalReset").await;
    assert_eq!(reset["params"], json!({"attachmentId": attached.id, "reason": "lost"}));
    until_state(&mut client, &session, "lost").await;
    assert!(daemon.fakes.all().iter().all(|fake| !fake.running()), "its process was ended");
    assert_eq!(daemon.shared.terminals.live(), 0, "the session limit is released");
    assert_eq!(daemon.shared.streams.load(Ordering::SeqCst), 0, "its streams are closed");
    assert_eq!(daemon.shared.checkpoints.used(), 0);
    // The daemon and the connection carry on.
    let again = client.create(&cwd).await;
    let mut attached = client.attach(&again).await;
    client.type_bytes(&mut attached, b"alive").await;
    client.shows(&mut attached, "alive").await;
}

// ----- advertised limits -----------------------------------------------------

#[tokio::test]
async fn every_limit_key_is_advertised_as_configured() {
    // Each key set off its default: hard wire bounds and retention only
    // move the way they may.
    let defaults = serde_json::to_value(scryne_protocol::Limits::default()).unwrap();
    let mut configured = serde_json::Map::new();
    for key in scryne_protocol::limits::KEYS {
        let value = defaults[key].as_u64().unwrap();
        let lower = matches!(*key, "textMessageBytes" | "binaryPayloadBytes" | "jsonDepth" | "batchItems");
        configured.insert((*key).to_string(), json!(if lower { value - 1 } else { value + 1 }));
    }
    let settings = json!({"limits": configured});
    let daemon = daemon_with(&settings);
    let (_client, init) = connect_initialized(&daemon).await;
    assert_eq!(init["limits"], Value::Object(configured), "every key, exactly as configured");
}

/// `location` with `names` below it.
fn at(location: &Value, names: &[&str]) -> Value {
    let mut location = location.clone();
    location["segments"] = names.iter().map(|name| json!({"encoding": "utf8", "value": name})).collect();
    location
}
