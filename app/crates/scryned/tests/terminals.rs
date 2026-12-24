//! Terminals over the wire (Phase 07): launch, attach with a verified
//! checkpoint then contiguous updates, input under the control lease,
//! refusal and takeover, short PTY writes, slow viewers, many attachments
//! on one connection, resize, exit retention and eviction, restart, and
//! deduplicated creation. A fake terminal makes PTY behaviour exact; a real
//! PTY checks the shell and query replies on Unix.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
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
use scryned::platform::{Ender, ExitStatus, Launch, Process, Spawned, Terminal, Terminals};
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

// ----- a fake terminal ------------------------------------------------------

/// One fake PTY: what the program printed, what it was sent, its sizes.
struct Fake {
    output: Mutex<Option<Sender<Vec<u8>>>>,
    exit: Mutex<Option<Sender<ExitStatus>>>,
    written: Mutex<Vec<u8>>,
    sizes: Mutex<Vec<Size>>,
    /// Echo input back as output, as a terminal in echo mode does.
    echo: bool,
    /// Writes take half of what they are given.
    short: bool,
    launch: Launch,
    /// Resizes fail, as a console that is going away refuses them.
    stiff: AtomicBool,
}

impl Fake {
    /// The program ends while something else still holds its terminal open.
    fn exit_alone(&self, code: i32) {
        if let Some(exit) = self.exit.lock().unwrap().take() {
            let _ = exit.send(ExitStatus { code: Some(code), signal: None });
        }
    }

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
        let n = if self.0.short && buf.len() > 1 { buf.len() / 2 } else { buf.len() };
        self.0.written.lock().unwrap().extend_from_slice(&buf[..n]);
        if self.0.echo {
            self.0.print(&buf[..n]);
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct FakeTerminal(Arc<Fake>);

impl Terminal for FakeTerminal {
    fn resize(&self, size: Size) -> io::Result<()> {
        if self.0.stiff.load(Ordering::SeqCst) {
            return Err(io::Error::other("injected resize failure"));
        }
        self.0.sizes.lock().unwrap().push(size);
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
    short: AtomicBool,
    quiet: AtomicBool,
}

impl FakeTerminals {
    fn last(&self) -> Arc<Fake> {
        Arc::clone(self.made.lock().unwrap().last().unwrap())
    }

    fn all(&self) -> Vec<Arc<Fake>> {
        self.made.lock().unwrap().clone()
    }
}

impl Terminals for FakeTerminals {
    fn spawn(&self, launch: &Launch) -> io::Result<Spawned> {
        let (output, output_rx) = channel();
        let (exit, exit_rx) = channel();
        let fake = Arc::new(Fake {
            output: Mutex::new(Some(output)),
            exit: Mutex::new(Some(exit)),
            written: Mutex::new(Vec::new()),
            sizes: Mutex::new(Vec::new()),
            echo: !self.quiet.load(Ordering::SeqCst),
            short: self.short.load(Ordering::SeqCst),
            launch: launch.clone(),
            stiff: AtomicBool::new(false),
        });
        fake.print(b"$ ");
        self.made.lock().unwrap().push(Arc::clone(&fake));
        Ok(Spawned {
            reader: Box::new(FakeReader { output: output_rx, pending: Vec::new() }),
            writer: Box::new(FakeWriter(Arc::clone(&fake))),
            terminal: Box::new(FakeTerminal(Arc::clone(&fake))),
            process: Box::new(FakeProcess(exit_rx)),
            ender: Arc::new(FakeEnder(fake)),
        })
    }
}

/// The native disk, recording each path it resolves.
#[derive(Default)]
struct CountingDisk(Mutex<Vec<PathBuf>>);

impl scryned::platform::Disk for CountingDisk {
    fn resolve(&self, path: &Path) -> io::Result<PathBuf> {
        self.0.lock().unwrap().push(path.to_path_buf());
        scryned::platform::resolve(path)
    }
}

// ----- a daemon and a client ------------------------------------------------

struct Daemon {
    shared: Arc<Shared>,
    secret: String,
    dir: PathBuf,
    root: PathBuf,
    fakes: Arc<FakeTerminals>,
    disk: Arc<CountingDisk>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shared.terminals.end_all();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fresh_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-terminals-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Created as the daemon creates its state, so this user owns it even
    // where an elevated process's new directories belong to Administrators.
    scryned::platform::private_dir(&dir).unwrap();
    std::fs::create_dir_all(dir.join("work")).unwrap();
    dir
}

/// A daemon over `dir` with `spawner`: the fake one unless `native`.
fn daemon_at(dir: PathBuf, settings: &Value, native: bool) -> Daemon {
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
    let spawner: Arc<dyn Terminals> =
        if native { Arc::new(scryned::platform::NativeTerminals) } else { Arc::clone(&fakes) as Arc<dyn Terminals> };
    let disk = Arc::new(CountingDisk::default());
    let adapters = Adapters {
        spawner,
        disk: Arc::clone(&disk) as Arc<dyn scryned::platform::Disk>,
        version: VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
        own_path: std::env::var_os("PATH"),
        opener: Arc::new(Recorder { file: std::env::temp_dir().join("scryned-unused-opener.jsonl"), desktop: false }),
        home: None,
        hidden_tools: Vec::new(),
    };
    let shared = Shared::with_adapters(id, limits, Vec::new(), store, ops, opened, adapters);
    let root = std::fs::canonicalize(dir.join("work")).unwrap();
    Daemon { shared, secret, dir, root, fakes, disk }
}

fn daemon() -> Daemon {
    daemon_at(fresh_dir(), &json!({}), false)
}

type Ws = WebSocketStream<DuplexStream>;

/// A ready connection that keeps events and stream bytes as they arrive.
struct Client {
    ws: Ws,
    events: Vec<Value>,
    streams: HashMap<u32, Vec<u8>>,
    finals: Vec<u32>,
    next_id: u32,
    /// Streams a response has introduced.
    announced: HashSet<u32>,
}

/// An attachment as the client core rebuilds it.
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

async fn connect(daemon: &Daemon) -> Client {
    let (client, server_side) = tokio::io::duplex(1 << 22);
    tokio::spawn(server::upgrade(Arc::clone(&daemon.shared), server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let mut client = Client {
        ws,
        events: Vec::new(),
        streams: HashMap::new(),
        finals: Vec::new(),
        next_id: 0,
        announced: HashSet::new(),
    };
    let init = client
        .call("connection.initialize", json!({"version":{"major":0,"minor":4},
            "workspaceId":"w1","client":{"installationId":"i1","instanceId":"r1",
            "name":"test","version":"0","kind":"cli","profile":"light"},"auth":{"kind":"token","secret":daemon.secret}}))
        .await;
    assert!(init.get("result").is_some(), "{init}");
    client.sync().await;
    client
}

const WAIT: Duration = Duration::from_secs(10);
/// A screen wait gives up just before a single read would.
const SHOW_WAIT: Duration = Duration::from_secs(9);

impl Client {
    fn text(&mut self, text: &str) -> Value {
        let value: Value = serde_json::from_str(text).unwrap();
        introduced(&value, &mut self.announced);
        value
    }

    /// The next text message; binary frames are filed by stream on the way.
    async fn next(&mut self) -> Value {
        loop {
            if let Some(text) = self.read().await {
                return text;
            }
        }
    }

    /// Reads one message: text is returned, a binary frame is filed.
    async fn read(&mut self) -> Option<Value> {
        let message = tokio::time::timeout(WAIT, self.ws.next()).await.expect("a message in time");
        match message {
            Some(Ok(Message::Text(text))) => Some(self.text(text.as_str())),
            Some(Ok(Message::Binary(bytes))) => {
                self.file(&bytes);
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
                Some(Ok(_)) => {}
                other => panic!("no close frame: {other:?}"),
            }
        }
    }

    /// Reads one message of either kind, keeping events.
    async fn pump(&mut self) {
        if let Some(message) = self.read().await {
            self.events.push(message);
        }
    }

    fn file(&mut self, bytes: &[u8]) {
        let frame = Frame::decode(bytes, 65_536).unwrap();
        assert!(self.announced.contains(&frame.stream), "data on stream {} before its response", frame.stream);
        let buffer = self.streams.entry(frame.stream).or_default();
        assert_eq!(u64::try_from(buffer.len()).unwrap(), frame.offset, "contiguous offsets on {}", frame.stream);
        buffer.extend_from_slice(frame.payload);
        if frame.last {
            self.finals.push(frame.stream);
        }
    }

    /// Subscribes to the shared kinds, reads every page and says ready.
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
        self.next_id += 1;
        let id = format!("q{}", self.next_id);
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        self.ws.send(Message::Text(request.to_string().into())).await.unwrap();
        id
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, &params).await;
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
        if params.get("operationId").is_none() {
            params["operationId"] = json!(new_id());
        }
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

    /// Reads until `stream` has at least `length` bytes or its final frame.
    async fn fill(&mut self, stream: u32, length: usize) {
        while self.streams.get(&stream).map_or(0, Vec::len) < length && !self.finals.contains(&stream) {
            self.pump().await;
        }
    }

    async fn location(&mut self, daemon: &Daemon) -> Value {
        let row = self.mutate("root.add", json!({"nativePath": daemon.root.to_str().unwrap()})).await;
        json!({"workspaceId": "w1", "rootId": row["row"]["id"], "segments": []})
    }

    async fn create(&mut self, cwd: &Value, argv: &[&str]) -> String {
        let value = self
            .mutate(
                "terminal.create",
                json!({"projectId": null, "cwd": cwd, "size": {"cols": 40, "rows": 6},
                "meta": {}, "argv": argv}),
            )
            .await;
        value["sessionId"].as_str().unwrap().to_string()
    }

    /// A fresh snapshot's attention row for `session`, or null.
    async fn attention(&mut self, session: &str) -> Value {
        let subscribed = self.result("state.subscribe", json!({"kinds": ["attention"]})).await;
        let page = self.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
        self.result("state.close", json!({"subscriptionId": subscribed["subscriptionId"]})).await;
        page["rows"].as_array().unwrap().iter().find(|row| row["id"] == session).cloned().unwrap_or(Value::Null)
    }

    /// Attaches, reads and verifies the checkpoint, finishes it, says
    /// ready and grants output credit.
    async fn attach(&mut self, session: &str) -> Attached {
        let attachment = self.result("terminal.attach", json!({"sessionId": session, "credit": "16777216"})).await;
        self.ready(&attachment).await
    }

    async fn ready(&mut self, attachment: &Value) -> Attached {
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
        assert_eq!(self.result("terminal.ready", ready).await, json!({"ready": true}));
        let output = u32::try_from(attachment["output"]["stream"].as_u64().unwrap()).unwrap();
        let input = u32::try_from(attachment["input"]["stream"].as_u64().unwrap()).unwrap();
        self.result("stream.credit", json!({"stream": output, "through": "1048576"})).await;
        Attached {
            id: attachment["attachmentId"].as_str().unwrap().to_string(),
            output,
            input,
            replica,
            records: Output::new(1 << 20),
            consumed: 0,
            credited: 1_048_576,
            sent: 0,
        }
    }

    /// Sends input bytes as the next frame of the attachment's input stream.
    async fn type_bytes(&mut self, attached: &mut Attached, bytes: &[u8]) {
        let frame = Frame { stream: attached.input, offset: attached.sent, last: false, payload: bytes };
        self.ws.send(Message::Binary(frame.encode().into())).await.unwrap();
        attached.sent += u64::try_from(bytes.len()).unwrap();
    }

    /// Applies output that arrived, crediting as it is consumed.
    async fn apply(&mut self, attached: &mut Attached) {
        let bytes = self.streams.get(&attached.output).map(|b| b[attached.consumed..].to_vec()).unwrap_or_default();
        attached.consumed += bytes.len();
        for update in attached.records.push(&bytes).unwrap() {
            attached.replica.apply(&update).unwrap();
        }
        let consumed = u64::try_from(attached.consumed).unwrap();
        if consumed + 524_288 > attached.credited {
            attached.credited = consumed + 1_048_576;
            let credit = json!({"stream": attached.output, "through": attached.credited.to_string()});
            self.send("stream.credit", &credit).await;
        }
    }

    /// Waits until the attachment's screen shows `needle`, ignoring
    /// whitespace so text wrapped across rows still matches.
    async fn shows(&mut self, attached: &mut Attached, needle: &str) {
        let bare = |text: &str| text.split_whitespace().collect::<String>();
        let wanted = bare(needle);
        for _ in 0..5000 {
            self.apply(attached).await;
            if bare(&screen_text(&attached.replica)).contains(&wanted) {
                return;
            }
            if tokio::time::timeout(SHOW_WAIT, self.pump()).await.is_err() {
                break;
            }
        }
        panic!("{needle:?} never appeared:\n{}", screen_text(&attached.replica));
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

async fn session_row(client: &mut Client, session: &str) -> Value {
    let subscribed = client.result("state.subscribe", json!({"kinds": ["session"]})).await;
    let page = client.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
    client.result("state.close", json!({"subscriptionId": subscribed["subscriptionId"]})).await;
    page["rows"].as_array().unwrap().iter().find(|row| row["id"] == session).cloned().unwrap_or(Value::Null)
}

async fn until_row(client: &mut Client, session: &str, done: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..100 {
        let row = session_row(client, session).await;
        if done(&row) {
            return row;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the session row never reached the state: {}", session_row(client, session).await);
}

// ----- tests ---------------------------------------------------------------

/// Protocol 0.3: a session is an agent exactly when its launch profile is
/// marked as one, and a launch by `argv` is a shell. `terminal.create`
/// takes no `agent` flag, and `terminal.startAgent` is gone.
#[tokio::test]
async fn a_session_is_an_agent_only_by_its_profile() {
    let settings = json!({"profiles": {"helper": {"name": "Helper", "kind": "program", "program": ["fake-agent"],
        "agent": true}}});
    let daemon = daemon_at(fresh_dir(), &settings, false);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let params = |launch: Value| {
        let mut params = json!({"operationId": new_id(), "deadlineMs": 10_000, "projectId": null, "cwd": cwd,
            "size": {"cols": 40, "rows": 6}, "meta": {}});
        for (key, value) in launch.as_object().unwrap() {
            params[key] = value.clone();
        }
        params
    };
    let flagged = client.call("terminal.create", params(json!({"argv": ["fake-agent"], "agent": true}))).await;
    assert_eq!(flagged["error"]["code"], -32602, "an agent flag is an unknown field: {flagged}");
    let shell = client.create(&cwd, &["fake-agent"]).await;
    let started = client.call("terminal.startAgent", json!({"sessionId": shell, "expectedRevision": "r"})).await;
    assert_eq!(started["error"]["code"], -32601, "{started}");
    let agent = client.mutate("terminal.create", params(json!({"profileId": "helper"}))).await;
    let agent = agent["sessionId"].as_str().unwrap().to_string();
    assert_eq!(client.attention(&agent).await["value"]["isAgent"], true, "the agent profile makes an agent");
    assert_eq!(client.attention(&shell).await["value"]["isAgent"], false, "an argv launch is a shell");
}

#[tokio::test]
async fn create_attach_type_and_see_it_through_updates() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd, &["fake-shell"]).await;
    let fake = daemon.fakes.last();
    assert_eq!(fake.launch.argv, ["fake-shell"]);
    assert_eq!(fake.launch.env["SCRYNE_SESSION_ID"], session);
    assert_eq!(fake.launch.env["TERM"], "xterm-256color");
    assert_eq!(fake.launch.cwd.as_deref(), Some(daemon.root.as_path()));
    let mut attached = client.attach(&session).await;
    client.shows(&mut attached, "$ ").await;
    client.type_bytes(&mut attached, b"hello").await;
    let delivered = client.event("event.inputDelivered").await;
    assert_eq!(delivered["params"], json!({"attachmentId": attached.id, "offset": "0", "length": 5}));
    let credit = client.event("event.streamCredit").await;
    assert_eq!(credit["params"]["through"], "65541", "credit returns as bytes are consumed");
    client.shows(&mut attached, "$ hello").await;
    assert_eq!(fake.written(), b"hello");
    let row = session_row(&mut client, &session).await;
    assert_eq!(row["value"]["state"], "running");
    let control = &row["value"]["control"];
    assert!(control["holder"].is_string(), "the first input acquired control: {control}");
    assert_eq!(control["generation"], "1");
}

/// The OSC 7 report a program on `host` prints for `dir`, as a shell does.
fn osc_7(host: &str, dir: &std::path::Path) -> Vec<u8> {
    let path = dir.to_str().unwrap();
    // A Windows path is spelled in the URL as `/C:/Users`.
    let path =
        if cfg!(windows) { format!("/{}", path.trim_start_matches(r"\\?\").replace('\\', "/")) } else { path.into() };
    format!("\x1b]7;file://{host}{path}\x07").into_bytes()
}

/// A session's `liveCwd` is the directory the program last reported with
/// OSC 7 on this machine, and every subscriber sees it change; a report
/// from another host is not this machine's directory.
#[tokio::test]
async fn a_programs_osc_7_report_is_the_sessions_live_cwd() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    std::fs::create_dir_all(daemon.root.join("docs").join("notes")).unwrap();
    let session = client.create(&cwd, &["fake-shell"]).await;
    let fake = daemon.fakes.last();
    assert_eq!(session_row(&mut client, &session).await["value"]["liveCwd"], Value::Null);
    let at = |segments: &[&str]| {
        let segments: Vec<Value> = segments.iter().map(|name| json!({"encoding": "utf8", "value": name})).collect();
        json!({"workspaceId": "w1", "rootId": cwd["rootId"], "segments": segments})
    };

    fake.print(&osc_7("localhost", &daemon.root.join("docs")));
    let row = until_row(&mut client, &session, |row| !row["value"]["liveCwd"].is_null()).await;
    assert_eq!(row["value"]["liveCwd"], at(&["docs"]));
    assert_eq!(row["value"]["cwd"], cwd, "where it started stays");

    // A later report, named for this machine as shells name it, moves it
    // and is pushed to subscribers; one from elsewhere before it is not.
    fake.print(&osc_7("elsewhere.example", &daemon.root));
    fake.print(&osc_7(&scryned::platform::host_name(), &daemon.root.join("docs").join("notes")));
    let notes = at(&["docs", "notes"]);
    // Each value the subscription saw, once per change.
    let mut seen: Vec<Value> = Vec::new();
    while seen.last() != Some(&notes) {
        let event = client.event("event.state").await;
        for change in event["params"]["changes"].as_array().unwrap() {
            let live = &change["row"]["value"]["liveCwd"];
            if change["id"] == session.as_str() && seen.last() != Some(live) {
                seen.push(live.clone());
            }
        }
    }
    assert!(seen.ends_with(&[at(&["docs"]), notes]), "{seen:?}");
    assert!(!seen.contains(&at(&[])), "the other host's report: {seen:?}");
}

/// 015 debt T2: resolving a reported directory blocks the session, so a
/// report that repeats the last one is not resolved again.
#[tokio::test]
async fn a_repeated_directory_report_is_resolved_once() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    std::fs::create_dir_all(daemon.root.join("docs")).unwrap();
    std::fs::create_dir_all(daemon.root.join("notes")).unwrap();
    let session = client.create(&cwd, &["fake-shell"]).await;
    let fake = daemon.fakes.last();
    let named = |row: &Value, name: &str| row["value"]["liveCwd"]["segments"][0]["value"] == name;
    fake.print(&osc_7("localhost", &daemon.root.join("docs")));
    until_row(&mut client, &session, |row| named(row, "docs")).await;
    // The same report at the next prompt, read on its own, then another.
    tokio::time::sleep(Duration::from_millis(200)).await;
    fake.print(&osc_7("localhost", &daemon.root.join("docs")));
    tokio::time::sleep(Duration::from_millis(200)).await;
    fake.print(&osc_7("localhost", &daemon.root.join("notes")));
    until_row(&mut client, &session, |row| named(row, "notes")).await;
    let resolved = daemon.disk.0.lock().unwrap().clone();
    let of = |name: &str| resolved.iter().filter(|path| path.file_name().is_some_and(|last| last == name)).count();
    assert_eq!((of("docs"), of("notes")), (1, 1), "{resolved:?}");
}

#[tokio::test]
async fn refusal_then_takeover_then_new_input() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let cwd = a.location(&daemon).await;
    let session = a.create(&cwd, &["fake-shell"]).await;
    let mut at_a = a.attach(&session).await;
    let mut at_b = b.attach(&session).await;
    a.type_bytes(&mut at_a, b"a1").await;
    a.event("event.inputDelivered").await;
    b.type_bytes(&mut at_b, b"b1").await;
    let refused = b.event("event.inputRefused").await["params"].clone();
    assert_eq!(refused["reason"], "held");
    assert_eq!(refused["length"], 2);
    let generation = refused["control"]["generation"].clone();
    assert!(refused["control"]["holder"].is_string());
    // A stale generation conflicts; the current one takes control.
    let stale = b.refused("terminal.takeControl", json!({"attachmentId": at_b.id, "expectedGeneration": "0"})).await;
    assert_eq!(stale["data"]["kind"], "conflict");
    let taken =
        b.mutate("terminal.takeControl", json!({"attachmentId": at_b.id, "expectedGeneration": generation})).await;
    b.type_bytes(&mut at_b, b"b2").await;
    let delivered = b.event("event.inputDelivered").await["params"].clone();
    assert_eq!((delivered["offset"].clone(), delivered["length"].clone()), (json!("2"), json!(2)));
    a.type_bytes(&mut at_a, b"a2").await;
    assert_eq!(a.event("event.inputRefused").await["params"]["reason"], "held");
    assert_eq!(daemon.fakes.last().written(), b"a1b2", "refused bytes never reach the program");
    // Passive actions neither acquire nor extend; release frees it.
    let generation = taken["control"]["generation"].clone();
    let stale = a.refused("terminal.release", json!({"attachmentId": at_a.id, "expectedGeneration": generation})).await;
    assert_eq!(stale["data"]["kind"], "conflict", "only the holder releases");
    let released =
        b.mutate("terminal.release", json!({"attachmentId": at_b.id, "expectedGeneration": generation})).await;
    assert_eq!(released["control"]["holder"], Value::Null);
    a.type_bytes(&mut at_a, b"a3").await;
    assert_eq!(a.event("event.inputDelivered").await["params"]["length"], 2, "a free terminal is acquired by input");
}

#[tokio::test]
async fn a_takeover_that_cannot_be_done_leaves_control_as_it_was() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let cwd = a.location(&daemon).await;
    let session = a.create(&cwd, &["fake-shell"]).await;
    let mut at_a = a.attach(&session).await;
    let at_b = b.attach(&session).await;
    a.type_bytes(&mut at_a, b"a1").await;
    a.event("event.inputDelivered").await;
    let held = control_of(&mut b, &session).await;
    let take = json!({"attachmentId": at_b.id, "expectedGeneration": held["generation"],
        "size": {"cols": 60, "rows": 10}});

    let fake = daemon.fakes.last();
    fake.stiff.store(true, Ordering::SeqCst);
    let refused = b.refused("terminal.takeControl", take.clone()).await;
    assert_eq!(refused["data"]["kind"], "io", "{refused}");
    let after = control_of(&mut b, &session).await;
    assert_eq!((&after["holder"], &after["generation"]), (&held["holder"], &held["generation"]));

    // The program is gone, though its output is still open.
    fake.stiff.store(false, Ordering::SeqCst);
    fake.exit_alone(0);
    let mut kind = Value::Null;
    for _ in 0..200 {
        // A generation nobody has: a conflict until the exit is seen.
        let probe = resize(&mut b, &at_b.id, json!("99"), (60, 10), None).await;
        kind = probe["error"]["data"]["kind"].clone();
        if kind == "invalidState" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(kind, "invalidState", "the exit was seen");
    let refused = b.refused("terminal.takeControl", take).await;
    assert_eq!(refused["data"]["kind"], "invalidState", "{refused}");
}

#[tokio::test]
async fn more_than_a_window_of_refused_bytes_never_stalls() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let cwd = a.location(&daemon).await;
    let session = a.create(&cwd, &["fake-shell"]).await;
    let mut at_a = a.attach(&session).await;
    let mut at_b = b.attach(&session).await;
    a.type_bytes(&mut at_a, b"x").await;
    a.event("event.inputDelivered").await;
    let chunk = vec![b'y'; 4096];
    let mut refused = 0;
    let mut through = 65_536;
    while refused < 3 * 65_536 {
        while at_b.sent + 4096 <= through {
            b.type_bytes(&mut at_b, &chunk).await;
        }
        let event = b.event("event.inputRefused").await["params"].clone();
        assert_eq!(event["reason"], "held");
        refused += 4096;
        let credit = b.event("event.streamCredit").await["params"].clone();
        through = credit["through"].as_str().unwrap().parse().unwrap();
    }
    assert_eq!(daemon.fakes.last().written(), b"x");
    let oversized = vec![b'z'; 4097];
    a.type_bytes(&mut at_a, &oversized).await;
    assert_eq!(a.event("event.inputRefused").await["params"]["reason"], "limit");
}

#[tokio::test]
async fn a_short_pty_write_reports_the_written_prefix_and_fails_the_stream() {
    let daemon = daemon();
    daemon.fakes.short.store(true, Ordering::SeqCst);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd, &["fake-shell"]).await;
    let mut attached = client.attach(&session).await;
    client.type_bytes(&mut attached, b"abcdefgh").await;
    let delivered = client.event("event.inputDelivered").await["params"].clone();
    assert_eq!((delivered["offset"].clone(), delivered["length"].clone()), (json!("0"), json!(4)));
    let refused = client.event("event.inputRefused").await["params"].clone();
    assert_eq!(
        (refused["offset"].clone(), refused["length"].clone(), refused["reason"].clone()),
        (json!("4"), json!(4), json!("io"))
    );
    let failed = client.event("event.streamFailed").await["params"].clone();
    assert_eq!(failed["stream"], attached.input);
    let row = until_row(&mut client, &session, |row| row["value"]["state"] == "exited").await;
    assert_eq!(row["value"]["exit"]["signal"], "SIGKILL");
}

#[tokio::test]
async fn forty_live_attachments_on_one_connection_and_again_after_reconnect() {
    let daemon = daemon();
    daemon.fakes.quiet.store(true, Ordering::SeqCst);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let mut sessions = Vec::new();
    for _ in 0..40 {
        sessions.push(client.create(&cwd, &["fake-agent"]).await);
    }
    for round in 0..2 {
        let mut attachments = Vec::new();
        for session in &sessions {
            attachments.push(client.attach(session).await);
        }
        for (i, fake) in daemon.fakes.all().iter().enumerate() {
            fake.print(format!("\r\nround {round} session {i}").as_bytes());
        }
        for (i, attached) in attachments.iter_mut().enumerate() {
            client.shows(attached, &format!("round {round} session {i}")).await;
        }
        drop(client);
        client = connect(&daemon).await;
    }
}

#[tokio::test]
async fn a_slow_viewer_is_reset_and_never_holds_the_daemon() {
    let daemon = daemon();
    daemon.fakes.quiet.store(true, Ordering::SeqCst);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd, &["fake-flood"]).await;
    let attachment = client.result("terminal.attach", json!({"sessionId": session, "credit": "16777216"})).await;
    let attached = client.ready(&attachment).await;
    // Take back the credit's effect: stop reading output and flood.
    let fake = daemon.fakes.last();
    let line = format!("{}\r\n", "x".repeat(38));
    for i in 0..20_000 {
        fake.print(format!("{i:06}{line}").as_bytes());
    }
    let reset = client.event("event.terminalReset").await["params"].clone();
    assert_eq!(reset["attachmentId"], attached.id);
    assert_eq!(reset["reason"], "slow");
    // A fresh checkpoint attaches again.
    let mut again = client.attach(&session).await;
    fake.print(b"\r\nafter");
    client.shows(&mut again, "after").await;
}

#[tokio::test]
async fn resize_by_the_holder_replaces_checkpoints() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd, &["fake-shell"]).await;
    let mut attached = client.attach(&session).await;
    let stale = client
        .refused(
            "terminal.resize",
            json!({"attachmentId": attached.id, "expectedGeneration": "0",
            "size": {"cols": 60, "rows": 10}}),
        )
        .await;
    assert_eq!(stale["data"]["kind"], "conflict", "resize needs control");
    client.type_bytes(&mut attached, b"x").await;
    client.event("event.inputDelivered").await;
    let row = session_row(&mut client, &session).await;
    let generation = row["value"]["control"]["generation"].clone();
    client
        .mutate(
            "terminal.resize",
            json!({"attachmentId": attached.id, "expectedGeneration": generation,
            "size": {"cols": 60, "rows": 10}, "pixels": {"width": 600, "height": 200}}),
        )
        .await;
    assert_eq!(client.event("event.terminalReset").await["params"]["reason"], "resize");
    assert_eq!(daemon.fakes.last().sizes.lock().unwrap().clone(), [Size { cols: 60, rows: 10 }]);
    let again = client.attach(&session).await;
    assert_eq!((again.replica.screen.size.cols, again.replica.screen.size.rows), (60, 10));
    let row = session_row(&mut client, &session).await;
    assert_eq!(row["value"]["size"], json!({"cols": 60, "rows": 10}));
}

// ----- resize admission (021 Phase 07) ---------------------------------------

/// A deliberate resize of `attached` to `cols`×`rows`, as operation `id`
/// when one is given: its operation, settled.
async fn resize(client: &mut Client, attached: &str, generation: Value, size: (u32, u32), id: Option<&str>) -> Value {
    let mut params = json!({"attachmentId": attached, "expectedGeneration": generation,
        "size": {"cols": size.0, "rows": size.1}});
    if let Some(id) = id {
        params["operationId"] = json!(id);
    }
    client.operation("terminal.resize", params).await
}

/// The session row's control, read fresh.
async fn control_of(client: &mut Client, session: &str) -> Value {
    session_row(client, session).await["value"]["control"].clone()
}

/// The sizes the fake PTY was given.
fn pty_sizes(daemon: &Daemon) -> Vec<(usize, usize)> {
    daemon.fakes.last().sizes.lock().unwrap().iter().map(|size| (size.cols, size.rows)).collect()
}

#[tokio::test(start_paused = true)]
async fn a_null_resize_acquires_a_free_terminal_and_is_refused_on_an_occupied_one() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let cwd = a.location(&daemon).await;
    let session = a.create(&cwd, &["fake-shell"]).await;
    let at_a = a.attach(&session).await;
    b.attach(&session).await;
    let free = control_of(&mut a, &session).await;
    assert_eq!(free["holder"], Value::Null, "{free}");

    let resized = resize(&mut a, &at_a.id, Value::Null, (50, 8), None).await;
    assert_eq!(resized["state"], "succeeded", "{resized}");
    let control = &resized["value"]["control"];
    assert!(control["holder"].is_string(), "{control}");
    assert_eq!(control["generation"], "1");
    assert_eq!(control["leaseRemainingMs"], 5000);
    assert_eq!(resized["value"]["size"], json!({"cols": 50, "rows": 8}));
    assert_eq!(pty_sizes(&daemon), [(50, 8)]);
    assert_eq!(control_of(&mut a, &session).await, *control, "the row holds what the reply said");

    // B's own attachment was replaced by the resize; on its new one, a
    // null resize meets A's control and changes nothing.
    b.event("event.terminalReset").await;
    let at_b = b.attach(&session).await;
    let refused = resize(&mut b, &at_b.id, Value::Null, (60, 10), None).await;
    assert_eq!(refused["state"], "failed", "{refused}");
    assert_eq!(refused["error"]["data"]["kind"], "conflict");
    assert_eq!(refused["error"]["data"]["details"]["control"]["holder"], control["holder"]);
    assert_eq!(pty_sizes(&daemon), [(50, 8)], "the size is unchanged");
    let row = session_row(&mut b, &session).await;
    assert_eq!(row["value"]["size"], json!({"cols": 50, "rows": 8}));
    assert_eq!(row["value"]["control"]["holder"], control["holder"], "control is unchanged");
    assert_eq!(row["value"]["control"]["generation"], "1");
}

#[tokio::test(start_paused = true)]
async fn the_holder_renews_its_lease_by_resizing_and_an_old_generation_is_refused_after_takeover() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let cwd = a.location(&daemon).await;
    let session = a.create(&cwd, &["fake-shell"]).await;
    let at_a = a.attach(&session).await;
    let acquired = resize(&mut a, &at_a.id, Value::Null, (50, 8), None).await;
    let generation = acquired["value"]["control"]["generation"].clone();
    a.event("event.terminalReset").await;

    // Three seconds on, the holder's resize with its generation renews
    // the lease: three more seconds on, past the first five, it still holds.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let at_a = a.attach(&session).await;
    let renewed = resize(&mut a, &at_a.id, generation.clone(), (52, 8), None).await;
    assert_eq!(renewed["state"], "succeeded", "{renewed}");
    assert_eq!(renewed["value"]["control"]["generation"], generation, "no new generation for the holder");
    assert_eq!(renewed["value"]["control"]["leaseRemainingMs"], 5000);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let held = control_of(&mut a, &session).await;
    assert_eq!(held["generation"], generation, "{held}");
    assert_eq!(held["holder"], acquired["value"]["control"]["holder"]);

    // B takes control; A's resize with its old generation is refused.
    a.event("event.terminalReset").await;
    let at_a = a.attach(&session).await;
    let at_b = b.attach(&session).await;
    let taken =
        b.mutate("terminal.takeControl", json!({"attachmentId": at_b.id, "expectedGeneration": generation})).await;
    let stale = resize(&mut a, &at_a.id, generation, (70, 12), None).await;
    assert_eq!(stale["state"], "failed", "{stale}");
    assert_eq!(stale["error"]["data"]["kind"], "conflict");
    assert_eq!(stale["error"]["data"]["details"]["control"]["generation"], taken["control"]["generation"]);
    assert_eq!(pty_sizes(&daemon), [(50, 8), (52, 8)], "the old holder resized nothing");
    let refused = resize(&mut a, &at_a.id, Value::Null, (70, 12), None).await;
    assert_eq!(refused["error"]["data"]["kind"], "conflict", "nor does null take it from B");
    assert_eq!(control_of(&mut a, &session).await["holder"], taken["control"]["holder"]);
}

#[tokio::test(start_paused = true)]
async fn after_expiry_a_null_resize_acquires_and_a_repeated_operation_does_not_renew() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let cwd = a.location(&daemon).await;
    let session = a.create(&cwd, &["fake-shell"]).await;
    let at_a = a.attach(&session).await;
    let acquired = resize(&mut a, &at_a.id, Value::Null, (50, 8), None).await;
    assert_eq!(acquired["value"]["control"]["generation"], "1");
    a.event("event.terminalReset").await;

    // A's lease lapses after five seconds; B's null resize then acquires.
    tokio::time::sleep(Duration::from_millis(5100)).await;
    let lapsed = control_of(&mut b, &session).await;
    assert_eq!((lapsed["holder"].clone(), lapsed["generation"].clone()), (Value::Null, json!("2")), "{lapsed}");
    let at_b = b.attach(&session).await;
    let taken = resize(&mut b, &at_b.id, Value::Null, (60, 10), None).await;
    assert_eq!(taken["state"], "succeeded", "{taken}");
    assert_eq!(taken["value"]["control"]["generation"], "3");
    let holder = taken["value"]["control"]["holder"].clone();
    assert!(holder.is_string() && holder != acquired["value"]["control"]["holder"], "{taken}");

    // One second on, B resizes as holder; three seconds after that the
    // same operation again returns its stored outcome and renews nothing,
    // so the lease still ends five seconds after the first.
    b.event("event.terminalReset").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let at_b = b.attach(&session).await;
    let first = resize(&mut b, &at_b.id, json!("3"), (62, 10), Some("opRenew")).await;
    assert_eq!(first["state"], "succeeded", "{first}");
    tokio::time::sleep(Duration::from_secs(3)).await;
    let again = resize(&mut b, &at_b.id, json!("3"), (62, 10), Some("opRenew")).await;
    assert_eq!(again["value"], first["value"], "the stored outcome");
    assert_eq!(pty_sizes(&daemon), [(50, 8), (60, 10), (62, 10)], "resized once");
    tokio::time::sleep(Duration::from_millis(2100)).await;
    let ended = control_of(&mut b, &session).await;
    assert_eq!((ended["holder"].clone(), ended["generation"].clone()), (Value::Null, json!("4")), "{ended}");
}

#[tokio::test(start_paused = true)]
async fn a_resize_before_the_attachment_is_ready_acquires_nothing() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd, &["fake-shell"]).await;
    let attachment = client.result("terminal.attach", json!({"sessionId": session, "credit": "16777216"})).await;
    let id = attachment["attachmentId"].as_str().unwrap().to_string();
    let refused = resize(&mut client, &id, Value::Null, (50, 8), None).await;
    assert_eq!(refused["state"], "failed", "{refused}");
    assert_eq!(refused["error"]["data"]["kind"], "invalidState");
    let control = control_of(&mut client, &session).await;
    assert_eq!((control["holder"].clone(), control["generation"].clone()), (Value::Null, json!("0")), "{control}");
    assert!(pty_sizes(&daemon).is_empty(), "nothing resized");
    // Ready, the same resize acquires.
    let attached = client.ready(&attachment).await;
    let resized = resize(&mut client, &attached.id, Value::Null, (50, 8), None).await;
    assert_eq!(resized["value"]["control"]["generation"], "1", "{resized}");
}

#[tokio::test]
async fn interrupted_checkpoints_leave_nothing_and_a_third_attach_completes() {
    let daemon = daemon();
    let mut first = connect(&daemon).await;
    let cwd = first.location(&daemon).await;
    let session = first.create(&cwd, &["fake-shell"]).await;
    daemon.fakes.last().print(b"\r\nkept on screen");
    for _ in 0..2 {
        let mut client = connect(&daemon).await;
        let attachment = client.result("terminal.attach", json!({"sessionId": session, "credit": "10"})).await;
        let stream = u32::try_from(attachment["checkpoint"]["stream"].as_u64().unwrap()).unwrap();
        client.fill(stream, 10).await;
        assert_eq!(client.streams[&stream].len(), 10, "no byte beyond credit");
        drop(client);
    }
    let mut client = connect(&daemon).await;
    let mut attached = client.attach(&session).await;
    client.shows(&mut attached, "kept on screen").await;
}

#[tokio::test]
async fn creation_deduplicates_by_operation_and_refuses_changed_arguments() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let operation = new_id();
    let params = json!({"operationId": operation, "projectId": null, "cwd": cwd, "size": {"cols": 40, "rows": 6},
        "meta": {}, "argv": ["fake-shell"]});
    let first = client.operation("terminal.create", params.clone()).await;
    let second = client.operation("terminal.create", params.clone()).await;
    assert_eq!(first["value"]["sessionId"], second["value"]["sessionId"]);
    assert_eq!(daemon.fakes.all().len(), 1, "one launch");
    let mut changed = params;
    changed["argv"] = json!(["other"]);
    changed["deadlineMs"] = json!(10_000);
    let reply = client.call("terminal.create", changed).await;
    assert_eq!(reply["error"]["data"]["kind"], "operationMismatch", "{reply}");
}

#[tokio::test]
async fn exits_are_kept_evicted_oldest_first_and_survive_restart() {
    let dir = fresh_dir();
    // Room for one 40x6 final screen (about 3.3 kB) but not two.
    let settings = &json!({"limits": {"exitHistoryBytes": 5000}});
    let daemon = daemon_at(dir.clone(), settings, false);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let first = client.create(&cwd, &["fake-one"]).await;
    let second = client.create(&cwd, &["fake-two"]).await;
    let running = client.create(&cwd, &["fake-three"]).await;
    let fakes = daemon.fakes.all();
    fakes[0].print(b"\r\nfirst done");
    fakes[0].exit(0);
    let row = until_row(&mut client, &first, |row| row["value"]["state"] == "exited").await;
    assert_eq!(row["value"]["exit"]["code"], 0);
    assert_eq!(row["value"]["exit"]["reason"], "exited");
    assert_eq!(row["value"]["history"], "available");
    let mut kept = client.attach(&first).await;
    client.shows(&mut kept, "first done").await;
    fakes[1].print(b"\r\nsecond done");
    fakes[1].exit(3);
    until_row(&mut client, &first, |row| row["value"]["history"] == "unavailable").await;
    let gone = client.call("terminal.attach", json!({"sessionId": first})).await;
    assert!(gone.get("error").is_some(), "the oldest exited screen went first: {gone}");
    let row = until_row(&mut client, &second, |row| row["value"]["state"] == "exited").await;
    assert_eq!(row["value"]["exit"]["code"], 3);
    drop(client);
    // A restart finds the running session lost and the kept screen intact.
    let shared = Arc::clone(&daemon.shared);
    shared.terminals.end_all();
    drop(shared);
    std::mem::forget(daemon);
    let restarted = daemon_at(dir, settings, false);
    let mut client = connect(&restarted).await;
    let row = session_row(&mut client, &running).await;
    assert_eq!(row["value"]["state"], "lost");
    assert_eq!(row["value"]["history"], "unavailable");
    let mut kept = client.attach(&second).await;
    client.shows(&mut kept, "second done").await;
    // Removal is for exited or lost sessions only, and takes the history.
    let revision = session_row(&mut client, &second).await["revision"].clone();
    client.mutate("terminal.remove", json!({"sessionId": second, "expectedRevision": revision})).await;
    assert_eq!(session_row(&mut client, &second).await, Value::Null);
}

/// A profile with `resumeLatest` alone, as the guide's example has it,
/// continues the latest conversation when its session recorded no
/// conversation ID; `resumeFallback` goes first where there is one.
#[tokio::test]
async fn a_lost_agent_resumes_by_its_profiles_latest_rule() {
    let dir = fresh_dir();
    let agent = |more: Value| {
        let mut profile = json!({"name": "Agent", "kind": "agent", "command": "fake", "agent": true,
            "restore": "resume", "resumeLatest": "fake --latest"});
        profile.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        profile
    };
    let settings = &json!({"profiles": {"latest": agent(json!({})),
        "fallback": agent(json!({"resumeFallback": "fake --fallback"}))}});
    let daemon = daemon_at(dir.clone(), settings, false);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let mut lost = Vec::new();
    for (profile, typed) in [("latest", "fake --latest"), ("fallback", "fake --fallback")] {
        let params = json!({"projectId": null, "profileId": profile, "cwd": cwd,
            "size": {"cols": 40, "rows": 6}, "meta": {}});
        let started = client.mutate("terminal.create", params).await;
        lost.push((started["sessionId"].as_str().unwrap().to_string(), typed));
    }
    drop(client);
    let shared = Arc::clone(&daemon.shared);
    shared.terminals.end_all();
    drop(shared);
    std::mem::forget(daemon);

    let restarted = daemon_at(dir, settings, false);
    let mut client = connect(&restarted).await;
    for (session, typed) in lost {
        assert_eq!(session_row(&mut client, &session).await["value"]["state"], "lost");
        let resumed = client.mutate("terminal.resume", json!({"sessionId": session, "mode": "auto"})).await;
        assert_eq!(resumed["typed"], typed, "{resumed}");
    }
}

#[tokio::test]
async fn end_waits_for_the_process_and_a_lease_lapses_after_five_seconds() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let cwd = a.location(&daemon).await;
    let session = a.create(&cwd, &["fake-shell"]).await;
    let mut at_a = a.attach(&session).await;
    let mut at_b = b.attach(&session).await;
    a.type_bytes(&mut at_a, b"1").await;
    a.event("event.inputDelivered").await;
    let held = session_row(&mut b, &session).await["value"]["control"].clone();
    assert!(held["holder"].is_string());
    tokio::time::sleep(Duration::from_millis(5300)).await;
    let free = session_row(&mut b, &session).await["value"]["control"].clone();
    assert_eq!(free["holder"], Value::Null, "the lease lapsed: {free}");
    b.type_bytes(&mut at_b, b"2").await;
    b.event("event.inputDelivered").await;
    // A detach releases the holder's control; ending waits for the exit.
    b.result("terminal.detach", json!({"attachmentId": at_b.id})).await;
    let control = session_row(&mut a, &session).await["value"]["control"].clone();
    assert_eq!(control["holder"], Value::Null);
    let revision = session_row(&mut a, &session).await["revision"].clone();
    let ended =
        a.mutate("terminal.end", json!({"sessionId": session, "expectedRevision": revision, "force": false})).await;
    assert_eq!(ended["sessionId"], session);
    let row = session_row(&mut a, &session).await;
    assert_eq!(
        (row["value"]["state"].clone(), row["value"]["exit"]["reason"].clone()),
        (json!("exited"), json!("ended"))
    );
    assert_eq!(daemon.fakes.last().written(), b"12");
}

#[cfg(unix)]
mod native {
    use super::*;

    #[tokio::test]
    async fn a_real_shell_runs_and_answers_queries_from_the_daemon() {
        let daemon = daemon_at(fresh_dir(), &json!({}), true);
        let mut client = connect(&daemon).await;
        let cwd = client.location(&daemon).await;
        // The OSC 11 reply is ESC ] 11;rgb:RRRR/GGGG/BBBB ESC \\, 25 bytes;
        // the size reply ESC [ 8 ; 6 ; 40 t is 9.
        let script = "stty -icanon -echo; printf 'ready\\n'; printf '\\033]11;?\\033\\\\'; \
            head -c 25 | od -An -c; printf '\\033[18t'; head -c 9 | od -An -c; sleep 30";
        let session = client.create(&cwd, &["/bin/sh", "-c", script]).await;
        let mut attached = client.attach(&session).await;
        client.shows(&mut attached, "ready").await;
        client.shows(&mut attached, "1   1   ;   r   g   b").await;
        // The default background, #000000 (its reply ends 0000 ESC \\), not
        // the #e5e5e5 foreground. GNU and BSD od wrap it differently at 40
        // columns; `shows` matches across the wrap.
        client.shows(&mut attached, "/   0   0   0   0 033   \\").await;
        client.shows(&mut attached, "[   8   ;   6   ;   4   0").await;
        let revision = session_row(&mut client, &session).await["revision"].clone();
        client
            .mutate("terminal.end", json!({"sessionId": session, "expectedRevision": revision, "force": false}))
            .await;
        let row = session_row(&mut client, &session).await;
        assert_eq!(row["value"]["state"], "exited");
    }

    #[tokio::test]
    async fn a_shell_echoes_typed_input() {
        let daemon = daemon_at(fresh_dir(), &json!({}), true);
        let mut client = connect(&daemon).await;
        let cwd = client.location(&daemon).await;
        let session = client.create(&cwd, &["/bin/sh"]).await;
        let mut attached = client.attach(&session).await;
        client.type_bytes(&mut attached, b"echo scry$((40+2))\r").await;
        client.shows(&mut attached, "scry42").await;
        client.type_bytes(&mut attached, b"exit 7\r").await;
        let row = until_row(&mut client, &session, |row| row["value"]["state"] == "exited").await;
        assert_eq!(row["value"]["exit"]["code"], 7);
    }
}

#[tokio::test]
async fn input_out_of_order_or_beyond_credit_closes_the_connection() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd, &["fake-shell"]).await;
    let mut attached = client.attach(&session).await;
    attached.sent = 3;
    client.type_bytes(&mut attached, b"skipped ahead").await;
    assert_eq!(client.closed().await, 1002);
    let mut client = connect(&daemon).await;
    let mut attached = client.attach(&session).await;
    let flood = vec![b'q'; 4096];
    for _ in 0..17 {
        client.type_bytes(&mut attached, &flood).await;
    }
    assert_eq!(client.closed().await, 1002, "more than the 64 KiB granted");
}

#[tokio::test]
async fn simultaneous_first_input_has_one_winner_and_a_holder_disconnect_frees_control() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    let cwd = a.location(&daemon).await;
    let session = a.create(&cwd, &["fake-shell"]).await;
    let mut at_a = a.attach(&session).await;
    let mut at_b = b.attach(&session).await;
    a.type_bytes(&mut at_a, b"A").await;
    b.type_bytes(&mut at_b, b"B").await;
    let mut outcomes = Vec::new();
    for (client, _) in [(&mut a, 0), (&mut b, 1)] {
        loop {
            let message = client.next().await;
            match message["method"].as_str() {
                Some("event.inputDelivered") => break outcomes.push("delivered"),
                Some("event.inputRefused") => {
                    assert_eq!(message["params"]["reason"], "held");
                    break outcomes.push("held");
                }
                _ => client.events.push(message),
            }
        }
    }
    outcomes.sort_unstable();
    assert_eq!(outcomes, ["delivered", "held"], "one atomic winner");
    let written = daemon.fakes.last().written();
    assert!(written == b"A" || written == b"B", "{written:?}");
    let (mut holder, mut other, mut at_other) = if written == b"A" { (a, b, at_b) } else { (b, a, at_a) };
    // A passive attach does not acquire; the holder's disconnect frees control.
    let mut third = connect(&daemon).await;
    third.attach(&session).await;
    let control = session_row(&mut third, &session).await["value"]["control"].clone();
    assert!(control["holder"].is_string() && control["generation"] == "1", "{control}");
    holder.ws.close(None).await.unwrap();
    let free = until_row(&mut other, &session, |row| row["value"]["control"]["holder"].is_null()).await;
    assert_ne!(free["value"]["control"]["generation"], "0");
    other.type_bytes(&mut at_other, b"!").await;
    other.event("event.inputDelivered").await;
}

#[tokio::test]
async fn session_and_stream_limits_are_enforced() {
    let daemon = daemon_at(fresh_dir(), &json!({"limits": {"sessions": 2, "streamsPerConnection": 4}}), false);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let first = client.create(&cwd, &["fake-shell"]).await;
    let second = client.create(&cwd, &["fake-shell"]).await;
    let refused = client
        .refused(
            "terminal.create",
            json!({"projectId": null, "cwd": cwd, "size": {"cols": 40, "rows": 6},
            "meta": {}, "argv": ["fake-shell"]}),
        )
        .await;
    assert_eq!(refused["data"]["kind"], "limit", "{refused}");
    assert_eq!(refused["data"]["details"]["resource"], "sessions");
    // An attachment holds an output and an input stream; attaching takes a
    // checkpoint stream as well.
    client.attach(&first).await;
    let reply = client.call("terminal.attach", json!({"sessionId": second})).await;
    assert_eq!(reply["error"]["data"]["kind"], "limit", "{reply}");
    assert_eq!(reply["error"]["data"]["details"]["resource"], "streamsPerConnection");
}

#[tokio::test]
async fn removing_a_project_ends_exactly_its_confirmed_sessions() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let value = json!({"name": "p", "items": [{"kind": "root", "rootId": cwd["rootId"]}], "meta": {},
        "createdAt": "1970-01-01T00:00:00.000Z"});
    let project =
        client.mutate("project.put", json!({"projectId": "p1", "expectedRevision": null, "value": value})).await;
    let revision = project["row"]["revision"].clone();
    let mut sessions = Vec::new();
    for _ in 0..2 {
        let created = client
            .mutate(
                "terminal.create",
                json!({"projectId": "p1", "cwd": cwd, "size": {"cols": 40, "rows": 6},
                "meta": {}, "argv": ["fake-agent"]}),
            )
            .await;
        sessions.push(created["sessionId"].as_str().unwrap().to_string());
    }
    let other = client.create(&cwd, &["fake-shell"]).await;
    let partial = client
        .refused(
            "project.remove",
            json!({"projectId": "p1", "expectedRevision": revision, "sessions": "end",
            "sessionIds": [sessions[0]]}),
        )
        .await;
    assert_eq!(partial["data"]["kind"], "conflict", "{partial}");
    assert!(daemon.fakes.all().iter().all(|fake| fake.exit.lock().unwrap().is_some()), "nothing ended");
    client
        .mutate(
            "project.remove",
            json!({"projectId": "p1", "expectedRevision": revision, "sessions": "end",
            "sessionIds": sessions}),
        )
        .await;
    for session in &sessions {
        let row = session_row(&mut client, session).await;
        assert_eq!((row["value"]["state"].clone(), row["value"]["projectId"].clone()), (json!("exited"), Value::Null));
    }
    assert_eq!(session_row(&mut client, &other).await["value"]["state"], "running", "only the confirmed ones");
}

#[tokio::test]
async fn older_scrollback_pages_by_absolute_index_and_evicted_rows_are_lost() {
    let settings = &json!({"limits": {"terminalScrollbackRows": 100, "checkpointScrollbackRows": 5}});
    let daemon = daemon_at(fresh_dir(), settings, false);
    daemon.fakes.quiet.store(true, Ordering::SeqCst);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let session = client.create(&cwd, &["fake-log"]).await;
    let fake = daemon.fakes.last();
    for line in 0..300 {
        fake.print(format!("\r\nline {line:03}").as_bytes());
    }
    let mut probe = client.attach(&session).await;
    client.shows(&mut probe, "line 299").await;
    let mut attached = client.attach(&session).await;
    let kept = &attached.replica.screen.scrollback;
    assert_eq!(kept.rows.len(), 5, "a checkpoint carries the newest rows only");
    let (base, total) = (kept.base.0, u64::from(kept.total));
    assert_eq!(total, 100, "history is capped");
    let page = client
        .result("terminal.scrollback", json!({"attachmentId": attached.id, "from": base.to_string(), "limit": 3}))
        .await;
    assert_eq!(page["from"], base.to_string());
    let text: Vec<String> = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["runs"].as_array().unwrap().iter().filter_map(|run| run["text"].as_str()).collect())
        .collect();
    assert_eq!(text.len(), 3);
    assert!(text[0].starts_with("line "), "{text:?}");
    let first: u64 = text[0][5..8].parse().unwrap();
    assert_eq!(text[1], format!("line {:03}", first + 1), "consecutive rows");
    let lost = client
        .call("terminal.scrollback", json!({"attachmentId": attached.id, "from": (base - 1).to_string(), "limit": 3}))
        .await;
    assert_eq!(lost["error"]["data"]["kind"], "historyLost", "{lost}");
    client.shows(&mut attached, "line 299").await;
}

#[tokio::test]
async fn the_state_budget_trims_history_and_refuses_sizes_that_cannot_fit() {
    let row = 40 * scryned::term::CELL_BYTES;
    // A 40x6 screen with its slack, and ten rows of history.
    let budget = 13 * row + 10 * row;
    let settings = json!({"limits": {"terminalStateBytes": budget}});
    let daemon = daemon_at(fresh_dir(), &settings, false);
    daemon.fakes.quiet.store(true, Ordering::SeqCst);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let too_big = client
        .refused(
            "terminal.create",
            json!({"projectId": null, "cwd": cwd, "size": {"cols": 200, "rows": 60},
            "meta": {}, "argv": ["fake-shell"]}),
        )
        .await;
    assert_eq!(too_big["data"]["details"]["resource"], "terminalStateBytes", "{too_big}");
    assert!(daemon.fakes.all().is_empty(), "nothing started");
    let session = client.create(&cwd, &["fake-log"]).await;
    let fake = daemon.fakes.last();
    for line in 0..50 {
        fake.print(format!("\r\nline {line:03}").as_bytes());
    }
    let mut probe = client.attach(&session).await;
    client.shows(&mut probe, "line 049").await;
    let attached = client.attach(&session).await;
    assert_eq!(attached.replica.screen.scrollback.total, 10, "history trimmed to the budget");
    let mut attached = attached;
    client.type_bytes(&mut attached, b"x").await;
    client.event("event.inputDelivered").await;
    let generation = session_row(&mut client, &session).await["value"]["control"]["generation"].clone();
    let wide = client
        .refused(
            "terminal.resize",
            json!({"attachmentId": attached.id, "expectedGeneration": generation,
            "size": {"cols": 80, "rows": 6}}),
        )
        .await;
    assert_eq!(wide["data"]["details"]["resource"], "terminalStateBytes", "{wide}");
    assert!(fake.sizes.lock().unwrap().is_empty(), "the PTY kept its size");
}

/// Records the download streams a text message introduces: the daemon
/// sends no data on a stream before the response that introduces it.
fn introduced(value: &Value, into: &mut HashSet<u32>) {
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

#[tokio::test]
async fn a_restarted_session_keeps_its_profile() {
    let settings = json!({"profiles": {"agent": {"name": "Agent", "kind": "agent", "program": ["fake-agent"],
        "restore": "restart", "watch": [{"label": null, "pattern": "READY", "status": "needsInput", "until": null}]}}});
    let daemon = daemon_at(fresh_dir(), &settings, false);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let params = json!({"projectId": null, "profileId": "agent", "cwd": cwd,
        "size": {"cols": 40, "rows": 6}, "meta": {}});
    let started = client.mutate("terminal.create", params).await;
    let old = started["sessionId"].as_str().unwrap().to_string();
    daemon.fakes.last().exit(0);
    until_row(&mut client, &old, |row| row["value"]["state"] == "exited").await;
    let resumed = client.mutate("terminal.resume", json!({"sessionId": old, "mode": "restart"})).await;
    let new = resumed["sessionId"].as_str().unwrap().to_string();
    let row = session_row(&mut client, &new).await;
    assert_eq!(row["value"]["profileId"], "agent", "{row}");
    assert_eq!(row["value"]["argv"], json!(["fake-agent"]));

    // An agent still, with the profile's watch rules.
    daemon.fakes.last().print(b"READY\r\n");
    let mut attention = Value::Null;
    for _ in 0..100 {
        let subscribed = client.result("state.subscribe", json!({"kinds": ["attention"]})).await;
        let page = client.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
        client.result("state.close", json!({"subscriptionId": subscribed["subscriptionId"]})).await;
        let rows = page["rows"].as_array().unwrap();
        attention = rows.iter().find(|row| row["id"] == *new).map(|row| row["value"].clone()).unwrap_or_default();
        if attention["status"] == "needsInput" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!((&attention["isAgent"], &attention["status"]), (&json!(true), &json!("needsInput")), "{attention}");
}

#[tokio::test]
async fn a_session_whose_profile_is_gone_still_restarts() {
    let dir = fresh_dir();
    let settings = json!({"profiles": {"agent": {"name": "Agent", "kind": "agent", "program": ["fake-agent"]}}});
    let daemon = daemon_at(dir.clone(), &settings, false);
    let mut client = connect(&daemon).await;
    let cwd = client.location(&daemon).await;
    let params = json!({"projectId": null, "profileId": "agent", "cwd": cwd,
        "size": {"cols": 40, "rows": 6}, "meta": {}});
    let started = client.mutate("terminal.create", params).await;
    let old = started["sessionId"].as_str().unwrap().to_string();
    drop(client);
    daemon.shared.terminals.end_all();
    std::mem::forget(daemon);

    let daemon = daemon_at(dir, &json!({}), false);
    let mut client = connect(&daemon).await;
    let resumed = client.mutate("terminal.resume", json!({"sessionId": old, "mode": "restart"})).await;
    let new = resumed["sessionId"].as_str().unwrap().to_string();
    let row = session_row(&mut client, &new).await;
    assert_eq!((&row["value"]["profileId"], &row["value"]["argv"]), (&Value::Null, &json!(["fake-agent"])));
}
