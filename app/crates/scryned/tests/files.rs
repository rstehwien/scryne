//! Files and read scopes over the wire (Phase 10): exact-byte observations,
//! ranged reads that hash once, watches, verified uploads, conditional saves
//! through links, nested roots and case aliases, failures injected at each
//! boundary of the filesystem adapter, retained recovery, and scopes; and
//! (016) folders created, entries renamed, copied, moved across
//! filesystems and deleted, with a Trash inside each test's directory.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{CredentialSource, RootAdd};
use scryne_protocol::rpc::ErrorKind;
use scryne_protocol::types::{Digest, Id, Location, Name, Time, VERSION};
use scryned::credentials::Store;
use scryned::files::read_whole;
use scryned::journal::{Bounds, Journal};
use scryned::opener::Recorder;
use scryned::ops::Operations;
use scryned::platform::{Disk, NativeTerminals};
use scryned::server::{self, Adapters, Shared, new_id};
use scryned::settings::{Settings, to_toml};
use scryned::workspace::Workspace;
use serde_json::{Value, json};
use tokio::io::DuplexStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const T0: u64 = 1_795_341_600_000;
static DIRS: AtomicUsize = AtomicUsize::new(0);
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

// ----- a filesystem adapter with hooks ---------------------------------------

type Hook = Box<dyn FnMut() + Send>;

/// Where `trash` sends an entry. Tests never reach the user's Trash: the
/// real one is used only when `SCRYNE_TEST_REAL_TRASH=1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TrashMode {
    /// A `Trash` folder in the test's own directory.
    #[default]
    Local,
    /// A host with no Trash.
    Unavailable,
    /// The entry goes, and the Trash reports a failure anyway.
    GoneThenFail,
    /// The platform's own Trash.
    Real,
}

/// The native disk, with a hook or a failure at one boundary at a time, and
/// optionally the case rules of a volume that ignores case.
#[derive(Default)]
struct Hooks {
    trash: Mutex<(TrashMode, PathBuf)>,
    trashed: AtomicUsize,
    /// A rename that fails with this kind and moves nothing.
    fail_rename: Mutex<Option<io::ErrorKind>>,
    /// A rename that happens and then reports a failure.
    rename_then_fail: AtomicBool,
    before_stage: Mutex<Option<Hook>>,
    after_publish: Mutex<Option<Hook>>,
    while_reading: Mutex<Option<Hook>>,
    fail_stage: Mutex<Option<io::ErrorKind>>,
    fail_publish: Mutex<Option<io::ErrorKind>>,
    unsupported_create: AtomicBool,
    fold_case: AtomicBool,
    /// Paths under this folder are on another filesystem: a rename into or
    /// out of it crosses devices.
    other_device: Mutex<Option<PathBuf>>,
    /// Across devices, an existing destination is reported first, as
    /// Windows may.
    exists_first: AtomicBool,
    /// Runs before each file a copy writes.
    before_write: Mutex<Option<Hook>>,
    /// Files a copy wrote.
    writes: AtomicUsize,
    /// The write, counting from 1, that leaves part of a file and fails.
    fail_write: Mutex<Option<(usize, io::ErrorKind)>>,
    /// A permanent removal that fails with this kind and removes nothing.
    fail_remove: Mutex<Option<io::ErrorKind>>,
}

struct TestDisk(Arc<Hooks>);

fn run(hook: &Mutex<Option<Hook>>) {
    if let Some(hook) = hook.lock().unwrap().as_mut() {
        hook();
    }
}

/// `path` with each name matched as a case-insensitive volume would.
fn fold_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        let next = out.join(part);
        if next.exists() || out.as_os_str().is_empty() {
            out = next;
            continue;
        }
        let wanted = part.as_os_str().to_string_lossy().to_lowercase();
        let found = std::fs::read_dir(&out).ok().and_then(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name())
                .find(|name| name.to_string_lossy().to_lowercase() == wanted)
        });
        out = out.join(found.unwrap_or_else(|| part.as_os_str().to_os_string()));
    }
    out
}

impl Disk for TestDisk {
    fn resolve(&self, path: &Path) -> io::Result<PathBuf> {
        if self.0.fold_case.load(Ordering::SeqCst) {
            return std::fs::canonicalize(fold_path(path));
        }
        std::fs::canonicalize(path)
    }

    fn case_sensitive(&self, dir: &Path) -> io::Result<bool> {
        if self.0.fold_case.load(Ordering::SeqCst) {
            return Ok(false);
        }
        scryned::platform::case_sensitive(dir)
    }

    fn reading(&self, _: &Path) {
        run(&self.0.while_reading);
    }

    fn stage(&self, dir: &Path, source: &mut dyn Read, like: Option<&std::fs::Metadata>) -> io::Result<PathBuf> {
        run(&self.0.before_stage);
        if let Some(kind) = *self.0.fail_stage.lock().unwrap() {
            return Err(io::Error::new(kind, "injected staging failure"));
        }
        scryned::platform::stage(dir, source, like)
    }

    fn publish_replace(&self, staged: &Path, target: &Path) -> io::Result<()> {
        if let Some(kind) = *self.0.fail_publish.lock().unwrap() {
            return Err(io::Error::new(kind, "injected publication failure"));
        }
        scryned::platform::publish_replace(staged, target)?;
        run(&self.0.after_publish);
        Ok(())
    }

    fn publish_create(&self, staged: &Path, target: &Path) -> io::Result<()> {
        if self.0.unsupported_create.load(Ordering::SeqCst) {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "this filesystem cannot create without replacing"));
        }
        scryned::platform::publish_create(staged, target)
    }

    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        if let Some(kind) = *self.0.fail_rename.lock().unwrap() {
            return Err(io::Error::new(kind, "injected rename failure"));
        }
        let other = self.0.other_device.lock().unwrap().clone();
        if let Some(other) = other
            && from.starts_with(&other) != to.starts_with(&other)
        {
            if self.0.exists_first.load(Ordering::SeqCst) && std::fs::symlink_metadata(to).is_ok() {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, "the destination exists"));
            }
            return Err(io::Error::new(io::ErrorKind::CrossesDevices, "another filesystem"));
        }
        scryned::platform::rename_new(from, to)?;
        if self.0.rename_then_fail.load(Ordering::SeqCst) {
            return Err(io::Error::other("injected failure after the rename"));
        }
        Ok(())
    }

    fn write_new(
        &self,
        to: &Path,
        source: &mut dyn Read,
        like: &std::fs::Metadata,
        modified: Option<std::time::SystemTime>,
    ) -> io::Result<()> {
        run(&self.0.before_write);
        let n = self.0.writes.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some((at, kind)) = *self.0.fail_write.lock().unwrap()
            && at == n
        {
            std::fs::write(to, b"part of a file")?;
            return Err(io::Error::new(kind, "injected write failure"));
        }
        scryned::platform::write_new(to, source, like, modified)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        if let Some(kind) = *self.0.fail_remove.lock().unwrap() {
            return Err(io::Error::new(kind, "injected removal failure"));
        }
        scryned::platform::remove(path)
    }

    fn trash(&self, path: &Path) -> io::Result<()> {
        let (mode, dir) = self.0.trash.lock().unwrap().clone();
        let n = self.0.trashed.fetch_add(1, Ordering::SeqCst);
        let into = dir.join(format!("{n}-{}", path.file_name().unwrap().to_string_lossy()));
        match mode {
            TrashMode::Local => std::fs::rename(path, into),
            TrashMode::Unavailable => Err(io::Error::new(io::ErrorKind::Unsupported, "this host has no Trash")),
            TrashMode::GoneThenFail => {
                std::fs::rename(path, into)?;
                Err(io::Error::other("injected Trash failure"))
            }
            TrashMode::Real => scryned::platform::trash(path),
        }
    }
}

// ----- a daemon and a client -------------------------------------------------

struct Daemon {
    shared: Arc<Shared>,
    secret: String,
    dir: PathBuf,
    /// The canonical work directory, registered as a root by `location`.
    work: PathBuf,
    hooks: Arc<Hooks>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fresh_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-files-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    scryned::platform::private_dir(&dir).unwrap();
    std::fs::create_dir_all(dir.join("work")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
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
    let workspace = Workspace::open(id.clone(), &dir, &settings).unwrap();
    let hooks = Arc::new(Hooks::default());
    std::fs::create_dir_all(dir.join("Trash")).unwrap();
    hooks.trash.lock().unwrap().1 = dir.join("Trash");
    let adapters = Adapters {
        spawner: Arc::new(NativeTerminals),
        disk: Arc::new(TestDisk(Arc::clone(&hooks))),
        version: VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
        own_path: std::env::var_os("PATH"),
        opener: Arc::new(Recorder { file: std::env::temp_dir().join("scryned-unused-opener.jsonl"), desktop: false }),
        // A `~` names the test's own folder, never the developer's home.
        home: Some(dir.join("home")),
        hidden_tools: Vec::new(),
    };
    let shared = Shared::with_adapters(id, limits, Vec::new(), store, ops, workspace, adapters);
    let work = std::fs::canonicalize(dir.join("work")).unwrap();
    Daemon { shared, secret, dir, work, hooks }
}

fn daemon() -> Daemon {
    daemon_at(fresh_dir(), &json!({}))
}

type Ws = WebSocketStream<DuplexStream>;

struct Client {
    ws: Ws,
    events: Vec<Value>,
    streams: HashMap<u32, Vec<u8>>,
    finals: Vec<u32>,
    next_id: u32,
    /// Streams a response has introduced.
    announced: HashSet<u32>,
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

impl Client {
    fn text(&mut self, text: &str) -> Value {
        let value: Value = serde_json::from_str(text).unwrap();
        introduced(&value, &mut self.announced);
        value
    }

    async fn next(&mut self) -> Value {
        loop {
            let message = tokio::time::timeout(WAIT, self.ws.next()).await.expect("a message in time");
            match message {
                Some(Ok(Message::Text(text))) => return self.text(text.as_str()),
                Some(Ok(Message::Binary(bytes))) => {
                    let frame = Frame::decode(&bytes, 65_536).unwrap();
                    assert!(
                        self.announced.contains(&frame.stream),
                        "data on stream {} before its response",
                        frame.stream
                    );
                    let buffer = self.streams.entry(frame.stream).or_default();
                    assert_eq!(u64::try_from(buffer.len()).unwrap(), frame.offset, "contiguous offsets");
                    buffer.extend_from_slice(frame.payload);
                    if frame.last {
                        self.finals.push(frame.stream);
                    }
                }
                Some(Ok(Message::Close(frame))) => panic!("closed: {frame:?}"),
                Some(Ok(_)) => {}
                other => panic!("transport ended: {other:?}"),
            }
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
        self.next_id += 1;
        let id = format!("q{}", self.next_id);
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        self.ws.send(Message::Text(request.to_string().into())).await.unwrap();
        id
    }

    /// The reply to request `id`, keeping events that come first.
    async fn reply(&mut self, id: &str) -> Value {
        if let Some(at) = self.events.iter().position(|message| message["id"] == id) {
            // A reply that arrived while waiting for another.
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

    async fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send(method, &params).await;
        self.reply(&id).await
    }

    async fn result(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params).await;
        reply.get("result").cloned().unwrap_or_else(|| panic!("{method}: {reply}"))
    }

    async fn error(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params).await;
        reply.get("error").cloned().unwrap_or_else(|| panic!("{method} should fail: {reply}"))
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

    async fn mutate(&mut self, method: &str, mut params: Value) -> Value {
        params["operationId"] = json!(new_id());
        params["deadlineMs"] = json!(10_000);
        let operation = self.result(method, params).await["operation"].clone();
        assert_eq!(operation["state"], "succeeded", "{method}: {operation}");
        operation["value"].clone()
    }

    /// A mutation with a fresh operation ID; the operation as it ended,
    /// whatever its state.
    async fn op(&mut self, method: &str, mut params: Value) -> Value {
        params["operationId"] = json!(new_id());
        params["deadlineMs"] = json!(10_000);
        self.result(method, params).await["operation"].clone()
    }

    /// File changes from `event.file`, gathered until `done` holds for them.
    async fn changes_until(&mut self, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let mut changes = Vec::new();
        while !done(&changes) {
            let event = self.event("event.file").await;
            changes.extend(event["params"]["changes"].as_array().unwrap().iter().cloned());
        }
        changes
    }

    /// Registers `path` as a root; its location.
    async fn root(&mut self, path: &Path) -> Value {
        let row = self.mutate("root.add", json!({"nativePath": path.to_str().unwrap()})).await;
        json!({"workspaceId": "w1", "rootId": row["row"]["id"], "segments": []})
    }

    /// Uploads `bytes` whole; the ready upload's ID.
    async fn upload(&mut self, bytes: &[u8]) -> String {
        self.upload_as(bytes, &Digest::of(bytes), bytes.len()).await.expect("the upload completes")
    }

    /// Uploads `bytes` declared as `length` bytes with `digest`; the upload
    /// ID, or the `event.streamFailed` error.
    async fn upload_as(&mut self, bytes: &[u8], digest: &Digest, length: usize) -> Result<String, Value> {
        let opened = self
            .result("upload.open", json!({"purpose": "file", "length": length.to_string(), "sha256": digest}))
            .await;
        let stream = u32::try_from(opened["stream"]["stream"].as_u64().unwrap()).unwrap();
        let mut through: u64 = opened["through"].as_str().unwrap().parse().unwrap();
        let mut sent = 0;
        loop {
            let available = usize::try_from(through).unwrap().saturating_sub(sent);
            let take = (bytes.len() - sent).min(65_536).min(available);
            if take == 0 && sent < bytes.len() {
                let credit = self.event("event.streamCredit").await;
                through = credit["params"]["through"].as_str().unwrap().parse().unwrap();
                continue;
            }
            let last = sent + take == bytes.len();
            let offset = u64::try_from(sent).unwrap();
            let frame = Frame { stream, offset, last, payload: &bytes[sent..sent + take] };
            self.ws.send(Message::Binary(frame.encode().into())).await.unwrap();
            sent += take;
            if last {
                break;
            }
        }
        loop {
            let event = self.next().await;
            match event["method"].as_str() {
                Some("event.streamComplete") => return Ok(opened["uploadId"].as_str().unwrap().to_string()),
                Some("event.streamFailed") => return Err(event["params"]["error"].clone()),
                _ => self.events.push(event),
            }
        }
    }

    /// A `file.save` with a fresh operation ID; the final operation.
    async fn save(&mut self, target: &Value, expected: Option<&Value>, bytes: &[u8]) -> Value {
        let upload = self.upload(bytes).await;
        self.save_upload(&new_id().to_string(), target, expected, &upload, bytes).await
    }

    async fn save_upload(
        &mut self,
        op: &str,
        target: &Value,
        expected: Option<&Value>,
        upload: &str,
        bytes: &[u8],
    ) -> Value {
        let mode = if expected.is_some() { "replace" } else { "create" };
        let params = json!({"operationId": op, "deadlineMs": 10_000, "target": target, "mode": mode,
            "expectedRevision": expected, "uploadId": upload, "sha256": Digest::of(bytes),
            "length": bytes.len().to_string()});
        self.result("file.save", params).await["operation"].clone()
    }

    /// Two replace saves sent before either reply; the final operation of
    /// the one that succeeded, then the other's.
    async fn race(&mut self, first: &Value, second: &Value, expected: &Value, bytes: (&[u8], &[u8])) -> (Value, Value) {
        let (a, b) = (self.upload(bytes.0).await, self.upload(bytes.1).await);
        let mut ids = Vec::new();
        for (target, upload, bytes) in [(first, a, bytes.0), (second, b, bytes.1)] {
            let params = json!({"operationId": new_id(), "deadlineMs": 10_000, "target": target, "mode": "replace",
                "expectedRevision": expected, "uploadId": upload, "sha256": Digest::of(bytes),
                "length": bytes.len().to_string()});
            ids.push(self.send("file.save", &params).await);
        }
        let first = self.reply(&ids[0]).await["result"]["operation"].clone();
        let second = self.reply(&ids[1]).await["result"]["operation"].clone();
        if second["state"] == "succeeded" { (second, first) } else { (first, second) }
    }

    async fn stat(&mut self, file: &Value) -> Value {
        self.result("file.stat", json!({"file": file})).await["version"].clone()
    }

    /// Reads one range; its result and bytes, after `stream.finish`.
    async fn read(
        &mut self,
        file: &Value,
        revision: &Value,
        offset: u64,
        length: u64,
    ) -> Result<(Value, Vec<u8>), Value> {
        self.read_in(file, revision, offset, length, None).await
    }

    async fn read_in(
        &mut self,
        file: &Value,
        revision: &Value,
        offset: u64,
        length: u64,
        scope: Option<&Value>,
    ) -> Result<(Value, Vec<u8>), Value> {
        let mut params = json!({"file": file, "expectedRevision": revision, "offset": offset.to_string(),
            "length": length, "credit": "1048576"});
        if let Some(scope) = scope {
            params["scopeId"] = scope.clone();
        }
        let reply = self.call("file.read", params).await;
        let Some(result) = reply.get("result").cloned() else { return Err(reply["error"].clone()) };
        let stream = u32::try_from(result["stream"]["stream"].as_u64().unwrap()).unwrap();
        let mut credited = 1_048_576;
        while !self.finals.contains(&stream) {
            let have = u64::try_from(self.streams.get(&stream).map_or(0, Vec::len)).unwrap();
            if have + 524_288 > credited {
                credited = have + 1_048_576;
                self.send("stream.credit", &json!({"stream": stream, "through": credited.to_string()})).await;
            }
            let message = self.next_or_frame().await;
            if let Some(message) = message {
                self.events.push(message);
            }
        }
        let bytes = self.streams.remove(&stream).unwrap_or_default();
        assert_eq!(Digest::of(&bytes), serde_json::from_value(result["stream"]["sha256"].clone()).unwrap());
        self.result("stream.finish", json!({"stream": stream, "sha256": Digest::of(&bytes)})).await;
        Ok((result, bytes))
    }

    /// One message: text is returned, a frame is filed.
    async fn next_or_frame(&mut self) -> Option<Value> {
        let message = tokio::time::timeout(WAIT, self.ws.next()).await.expect("a message in time");
        match message {
            Some(Ok(Message::Text(text))) => Some(self.text(text.as_str())),
            Some(Ok(Message::Binary(bytes))) => {
                let frame = Frame::decode(&bytes, 65_536).unwrap();
                assert!(self.announced.contains(&frame.stream), "data on stream {} before its response", frame.stream);
                let buffer = self.streams.entry(frame.stream).or_default();
                buffer.extend_from_slice(frame.payload);
                if frame.last {
                    self.finals.push(frame.stream);
                }
                None
            }
            other => panic!("transport: {other:?}"),
        }
    }
}

fn at(root: &Value, names: &[&str]) -> Value {
    let mut location = root.clone();
    location["segments"] = names.iter().map(|name| json!({"encoding": "utf8", "value": name})).collect();
    location
}

fn kind(error: &Value) -> &str {
    error["data"]["kind"].as_str().unwrap_or_default()
}

fn failed(operation: &Value) -> (&str, &str) {
    assert_eq!(operation["state"], "failed", "{operation}");
    (kind(&operation["error"]), operation["disposition"].as_str().unwrap())
}

/// A symbolic link. Link tests run on Unix: creating one on Windows needs
/// a privilege CI runners and most accounts lack.
#[cfg(unix)]
fn link(target: &Path, at: &Path) {
    std::os::unix::fs::symlink(target, at).unwrap();
}

// ----- observations and reads ------------------------------------------------

/// A connection that closes while its watch is being set up leaves neither
/// the watch, which would poll for good, nor its subscription.
#[tokio::test]
async fn a_watch_whose_connection_closed_meanwhile_is_not_kept() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let locations: Vec<Location> = vec![serde_json::from_value(root).unwrap()];
    let gone = new_id();
    for _ in 0..100 {
        let (commands, _events) = tokio::sync::mpsc::unbounded_channel();
        let outlet = scryned::state::Outlet::new(commands, Arc::default(), 1 << 20);
        let refused = scryned::files::watch::watch(&daemon.shared, &gone, outlet, locations.clone()).await;
        assert_eq!(refused.unwrap_err().kind(), Some(ErrorKind::NotFound), "never over the subscription limit");
    }
}

#[tokio::test]
async fn a23_stat_hashes_the_exact_bytes_and_lists_names() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let bytes = b"\xef\xbb\xbfone\r\ntwo\r\nno final newline";
    std::fs::write(daemon.work.join("crlf.txt"), bytes).unwrap();
    let file = at(&root, &["crlf.txt"]);
    let digest = Digest::of(bytes);
    let stat = client.result("file.stat", json!({"file": file, "knownSha256": digest})).await;
    assert_eq!(stat["hashMatches"], true);
    let version = &stat["version"];
    assert_eq!(version["sha256"], json!(digest), "SHA-256 of the stored bytes, BOM and CRLF included");
    assert_eq!(version["length"], bytes.len().to_string());
    assert_eq!((version["encodingHint"].as_str(), version["lineEndings"].as_str()), (Some("utf8-bom"), Some("crlf")));
    assert_eq!(version["file"], file);
    let other = client.result("file.stat", json!({"file": file, "knownSha256": ABC})).await;
    assert_eq!(other["hashMatches"], false);
    assert_eq!(other["version"]["revision"], version["revision"], "a stable file keeps its revision");
    let none = client.result("file.stat", json!({"file": file})).await;
    assert_eq!(none["hashMatches"], Value::Null);

    // Equal bytes are not the same file: another file, its own revision.
    std::fs::write(daemon.work.join("copy.txt"), bytes).unwrap();
    let copy = client.stat(&at(&root, &["copy.txt"])).await;
    assert_eq!(copy["sha256"], version["sha256"]);
    assert_ne!(copy["revision"], version["revision"]);
    assert_ne!(copy["nativeId"], version["nativeId"]);

    let missing = client.error("file.stat", json!({"file": at(&root, &["absent.txt"])})).await;
    assert_eq!(kind(&missing), "notFound");
    let directory = client.error("file.stat", json!({"file": root})).await;
    assert_eq!(directory["data"]["details"]["reason"], "notRegular");

    std::fs::create_dir(daemon.work.join("sub")).unwrap();
    std::fs::write(daemon.work.join(".hidden"), b"").unwrap();
    let listing = client.result("file.list", json!({"location": root, "limit": 2})).await;
    let names: Vec<&str> =
        listing["items"].as_array().unwrap().iter().map(|item| item["name"]["value"].as_str().unwrap()).collect();
    assert_eq!(names, [".hidden", "copy.txt"]);
    assert_eq!(listing["items"][0]["hidden"], true);
    let rest = client.result("file.list", json!({"location": root, "cursor": listing["nextCursor"]})).await;
    let kinds: Vec<(&str, &str)> = rest["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["name"]["value"].as_str().unwrap(), item["kind"].as_str().unwrap()))
        .collect();
    assert_eq!(kinds, [("crlf.txt", "file"), ("sub", "directory")]);

    // A raw name that is not UTF-8 round-trips as unix-bytes. APFS refuses
    // such a name (EILSEQ), so macOS has none to list.
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::ffi::OsStrExt;
        std::fs::write(daemon.work.join("sub").join(std::ffi::OsStr::from_bytes(b"caf\xe9")), b"x").unwrap();
        let listing = client.result("file.list", json!({"location": at(&root, &["sub"])})).await;
        let name = listing["items"][0]["name"].clone();
        assert_eq!(name["encoding"], "unix-bytes");
        let mut raw = at(&root, &["sub"]);
        raw["segments"].as_array_mut().unwrap().push(name);
        assert_eq!(client.stat(&raw).await["length"], "1");
    }

    // A native path under a root, and one under none, which adds a root.
    let located = client.result("file.locate", json!({"nativePath": daemon.work.join("crlf.txt")})).await;
    assert_eq!((located["file"].clone(), located["rootAdded"].clone()), (file.clone(), json!(false)));
    assert_eq!(located["version"]["revision"], version["revision"]);
    let elsewhere = daemon.dir.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let located = client.result("file.locate", json!({"nativePath": elsewhere.join("new.md")})).await;
    assert_eq!(located["rootAdded"], true);
    assert_eq!(located["version"], Value::Null, "absent, not an error");
}

#[tokio::test]
async fn a25_ranged_reads_hash_the_file_once_and_conflict_on_change() {
    // Fixture `read-ranges-one-hash`, with a 10 MiB file read in 4 MiB ranges.
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let bytes: Vec<u8> = (0..10_485_760u32).map(|i| u8::try_from(i % 251).unwrap()).collect();
    std::fs::write(daemon.work.join("video.mp4"), &bytes).unwrap();
    let file = at(&root, &["video.mp4"]);
    let before = daemon.shared.files.hashed_bytes();
    let version = client.stat(&file).await;
    assert_eq!(version["kind"], "media");
    let revision = version["revision"].clone();
    let mut assembled = Vec::new();
    for offset in [0, 4_194_304] {
        let (result, range) = client.read(&file, &revision, offset, 4_194_304).await.unwrap();
        assert_eq!(result["version"]["revision"], revision);
        assert_eq!(result["version"]["sha256"], version["sha256"], "the version digest is the whole file's");
        assembled.extend(range);
    }
    let hashed = daemon.shared.files.hashed_bytes() - before;
    assert_eq!(hashed, 10_485_760, "the stat hashed the file once; the ranges did not hash it again");

    // An in-place write that keeps the length changes the change time; the
    // third range conflicts and names the new revision.
    std::thread::sleep(Duration::from_millis(20));
    let mut changed = bytes.clone();
    changed[1_000_000] ^= 1;
    std::fs::write(daemon.work.join("video.mp4"), &changed).unwrap();
    let error = client.read(&file, &revision, 8_388_608, 2_097_152).await.unwrap_err();
    assert_eq!(kind(&error), "conflict");
    let now = error["data"]["details"]["revision"].clone();
    assert!(now.is_string() && now != revision, "{error}");
    let hashed = daemon.shared.files.hashed_bytes() - before;
    assert_eq!(hashed, 2 * 10_485_760, "the conflict hashed once, to name the current revision");

    // The client's assembly of the earlier ranges does not match the new
    // file; read again at the current revision, it does.
    let (_, tail) = client.read(&file, &now, 8_388_608, 2_097_152).await.unwrap();
    assembled.extend(tail);
    assert_ne!(Digest::of(&assembled), Digest::of(&changed), "mixed ranges are discarded by the digest check");

    // A revision this incarnation did not mint is observed and compared.
    let error = client.read(&file, &json!("rUnknown"), 0, 3).await.unwrap_err();
    assert_eq!((kind(&error), &error["data"]["details"]["revision"]), ("conflict", &now));
    let (_, first) = client.read(&file, &now, 0, 0).await.unwrap();
    assert_eq!(first, Vec::<u8>::new());
    let error = client.read(&file, &now, 10_485_760, 1).await.unwrap_err();
    assert_eq!(error["code"], -32602, "beyond the end of the file");
    let error = client.read(&file, &now, 0, 4_194_305).await.unwrap_err();
    assert_eq!(error["data"]["details"]["resource"], "fileChunkBytes");
}

#[tokio::test]
async fn a_read_at_the_size_limit_hashes_the_file_once() {
    // A file of exactly `fileObservationBytes` (1 GiB by default), sparse so
    // it costs no disk, read whole in `fileChunkBytes` ranges bound to one
    // revision. Per-range hashing would hash 256 GiB.
    let daemon = daemon();
    let shared = &daemon.shared;
    let limit = u64::from(shared.limits.file_observation_bytes);
    let chunk = u64::from(shared.limits.file_chunk_bytes);
    let path = daemon.work.join("big.bin");
    std::fs::File::create(&path).unwrap().set_len(limit).unwrap();
    let add = RootAdd {
        operation_id: new_id(),
        deadline_ms: 1,
        native_path: Some(daemon.work.display().to_string()),
        location: None,
    };
    let row = shared.workspace.root_add(&shared.state, &add, T0).unwrap();
    let root: Id = serde_json::from_value(row["row"]["id"].clone()).unwrap();
    let location =
        Location { workspace_id: shared.workspace_id.clone(), root_id: root, segments: vec![Name::utf8("big.bin")] };
    let started = std::time::Instant::now();
    let before = shared.files.hashed_bytes();
    let (revision, ranges) = read_whole(shared, &location, chunk).unwrap();
    let hashed = shared.files.hashed_bytes() - before;
    let elapsed = started.elapsed();
    eprintln!("read {limit} bytes as {ranges} ranges of {chunk}: hashed {hashed} bytes in {elapsed:?} at {revision}");
    assert_eq!(ranges, limit / chunk);
    assert_eq!(hashed, limit, "one whole-file hash for the read");
    // One byte more is refused before any hashing.
    std::fs::File::options().write(true).open(&path).unwrap().set_len(limit + 1).unwrap();
    let error = read_whole(shared, &location, chunk).unwrap_err();
    assert_eq!(error.data.unwrap().details.unwrap()["resource"], json!("fileObservationBytes"));
    assert_eq!(shared.files.hashed_bytes() - before, limit);
}

#[tokio::test]
async fn a25_a_file_changing_while_it_is_hashed_is_unstable() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let path = daemon.work.join("busy.log");
    std::fs::write(&path, b"one").unwrap();
    let writes = Arc::new(AtomicUsize::new(0));
    let (writer, counted) = (path.clone(), Arc::clone(&writes));
    *daemon.hooks.while_reading.lock().unwrap() = Some(Box::new(move || {
        if counted.fetch_add(1, Ordering::SeqCst) < 2 {
            let mut bytes = std::fs::read(&writer).unwrap();
            bytes.extend_from_slice(b"+more");
            std::fs::write(&writer, bytes).unwrap();
        }
    }));
    let error = client.error("file.stat", json!({"file": at(&root, &["busy.log"])})).await;
    assert_eq!((error["code"].as_i64(), kind(&error)), (Some(-32010), "unstable"), "after two attempts");
    assert_eq!(writes.load(Ordering::SeqCst), 2);
    // A writer that stops after one attempt: the second one is stable.
    writes.store(1, Ordering::SeqCst);
    let version = client.stat(&at(&root, &["busy.log"])).await;
    assert_eq!(version["length"], "18", "one+more+more+more");
}

// ----- uploads and saves -----------------------------------------------------

/// The names in `dir`, for checking no staged file was left behind.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a09_an_upload_that_does_not_match_its_declaration_fails() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let wrong = client.upload_as(b"abd", &Digest::of(b"abc"), 3).await.unwrap_err();
    assert_eq!(wrong["code"], -32602, "{wrong}");
    assert!(wrong["message"].as_str().unwrap().contains("digest"), "{wrong}");
    let short = client.upload_as(b"ab", &Digest::of(b"abc"), 3).await.unwrap_err();
    assert_eq!(short["code"], -32602, "{short}");
    assert!(short["message"].as_str().unwrap().contains("2 of 3 bytes"), "{short}");
    // A save naming a failed, unknown or differently declared upload is
    // refused with no record.
    let root = client.root(&daemon.work).await;
    let target = at(&root, &["new.txt"]);
    let op = new_id().to_string();
    let params = json!({"operationId": op, "deadlineMs": 10_000, "target": target, "mode": "create", "expectedRevision": null,
        "uploadId": "uNone", "sha256": Digest::of(b"abc"), "length": "3"});
    let error = client.error("file.save", params.clone()).await;
    assert_eq!(kind(&error), "notFound");
    let upload = client.upload(b"abc").await;
    let mut other = params.clone();
    other["uploadId"] = json!(upload);
    other["sha256"] = json!(ABC.replace('b', "c"));
    assert_eq!(client.error("file.save", other).await["code"], -32602);
    assert_eq!(client.result("operation.get", json!({"operationId": op})).await["operation"], Value::Null);
    assert!(!daemon.work.join("new.txt").exists());
    // The upload refused above is still usable, once.
    assert_eq!(client.save_upload(&op, &target, None, &upload, b"abc").await["value"]["effect"], "created");
    let reused = client
        .error(
            "file.save",
            json!({"operationId": new_id(), "deadlineMs": 10_000, "target": at(&root, &["b.txt"]),
        "mode": "create", "expectedRevision": null, "uploadId": upload, "sha256": Digest::of(b"abc"), "length": "3"}),
        )
        .await;
    assert_eq!(kind(&reused), "notFound", "an upload is consumed by its save");
    assert_eq!(daemon.shared.files.uploads.staged(), 0);
    // Uploads beyond `saveBytes` are refused before any byte arrives.
    let limit = daemon.shared.limits.save_bytes;
    let error = client
        .error(
            "upload.open",
            json!({"purpose": "file", "length": (u64::from(limit) + 1).to_string(),
        "sha256": ABC}),
        )
        .await;
    assert_eq!(error["data"]["details"]["resource"], "saveBytes");
}

#[tokio::test]
async fn a24_saves_are_conditional_on_the_checked_revision() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let path = daemon.work.join("notes.md");
    std::fs::write(&path, b"base\n").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o640)).unwrap();
    let file = at(&root, &["notes.md"]);
    let base = client.stat(&file).await;
    // An external agent writes; the client's save on the base conflicts,
    // names the current revision and changes nothing.
    std::fs::write(&path, b"agent\n").unwrap();
    let operation = client.save(&file, Some(&base["revision"]), b"mine\n").await;
    assert_eq!(failed(&operation), ("conflict", "none"));
    let current = client.stat(&file).await;
    assert_eq!(operation["error"]["data"]["details"]["revision"], current["revision"]);
    assert_eq!(std::fs::read(&path).unwrap(), b"agent\n");
    // On the current revision it is written, atomically in place.
    let operation = client.save(&file, Some(&current["revision"]), b"mine\n").await;
    assert_eq!(operation["state"], "succeeded", "{operation}");
    assert_eq!(
        (operation["disposition"].as_str(), operation["value"]["effect"].as_str()),
        (Some("committed"), Some("written"))
    );
    let saved = &operation["value"]["version"];
    assert_eq!(saved["sha256"], json!(Digest::of(b"mine\n")));
    assert_eq!(client.stat(&file).await["revision"], saved["revision"]);
    assert_eq!(std::fs::read(&path).unwrap(), b"mine\n");
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777,
        0o640
    );
    assert_eq!(names_in(&daemon.work), ["notes.md"], "no staged file is left");
    // A later write does not undo the recorded success.
    std::fs::write(&path, b"later\n").unwrap();
    let recorded = client.result("operation.get", json!({"operationId": operation["operationId"]})).await;
    assert_eq!(recorded["operation"]["state"], "succeeded");
    // Replace needs an existing file; create needs no entry at all.
    let absent = client.save(&at(&root, &["gone.md"]), Some(&saved["revision"]), b"x").await;
    assert_eq!(failed(&absent), ("conflict", "none"));
    let exists = client.save(&file, None, b"x").await;
    assert_eq!(failed(&exists), ("conflict", "none"));
    let created = client.save(&at(&root, &["fresh.md"]), None, b"fresh").await;
    assert_eq!(created["value"]["effect"], "created");
    assert_eq!(std::fs::read(daemon.work.join("fresh.md")).unwrap(), b"fresh");
}

#[tokio::test]
async fn a28_identical_bytes_are_unchanged_only_after_a_byte_compare() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let path = daemon.work.join("same.txt");
    std::fs::write(&path, b"identical").unwrap();
    let file = at(&root, &["same.txt"]);
    let base = client.stat(&file).await;
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let identity = base["nativeId"].clone();
    let operation = client.save(&file, Some(&base["revision"]), b"identical").await;
    assert_eq!(operation["value"]["effect"], "unchanged", "{operation}");
    assert_eq!(operation["value"]["version"]["revision"], base["revision"]);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified, "not rewritten");
    assert_eq!(client.stat(&file).await["nativeId"], identity);
    // The no-op still checks the revision: equal bytes from another
    // file at the location conflict.
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"identical").unwrap();
    let operation = client.save(&file, Some(&base["revision"]), b"identical").await;
    assert_eq!(failed(&operation), ("conflict", "none"));
}

#[tokio::test]
async fn a11_a_save_is_deduplicated_by_its_retained_record() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let file = at(&root, &["once.txt"]);
    let op = new_id().to_string();
    let upload = client.upload(b"first").await;
    let saved = client.save_upload(&op, &file, None, &upload, b"first").await;
    assert_eq!(saved["value"]["effect"], "created");
    // A lost response: the retry on a new connection, with a handle that
    // no longer exists, finds the retained record and writes nothing.
    std::fs::write(daemon.work.join("once.txt"), b"agent").unwrap();
    drop(client);
    let mut client = connect(&daemon).await;
    let retried = client.save_upload(&op, &file, None, "uGone", b"first").await;
    assert_eq!(retried, saved);
    assert_eq!(std::fs::read(daemon.work.join("once.txt")).unwrap(), b"agent");
    // Different arguments under the same ID are a mismatch.
    let params = json!({"operationId": op, "deadlineMs": 10_000, "target": file, "mode": "create", "expectedRevision": null,
        "uploadId": "uGone", "sha256": Digest::of(b"other"), "length": "5"});
    let error = client.error("file.save", params).await;
    assert_eq!(kind(&error), "operationMismatch", "{error}");
}

#[tokio::test]
async fn a24_two_roots_addressing_one_file_share_its_revision_and_lock() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    std::fs::create_dir(daemon.work.join("inner")).unwrap();
    let outer = client.root(&daemon.work).await;
    let inner = client.root(&daemon.work.join("inner")).await;
    std::fs::write(daemon.work.join("inner").join("doc.md"), b"v1").unwrap();
    let (by_outer, by_inner) = (at(&outer, &["inner", "doc.md"]), at(&inner, &["doc.md"]));
    let seen_outer = client.stat(&by_outer).await;
    let seen_inner = client.stat(&by_inner).await;
    assert_eq!(seen_outer["revision"], seen_inner["revision"], "one file, one revision");
    assert_ne!(seen_outer["file"], seen_inner["file"]);
    // Saves through both, sent together on one expected revision: they
    // serialize on the native target and the second conflicts.
    let (saved, stale) = client.race(&by_outer, &by_inner, &seen_outer["revision"], (b"v2", b"v3")).await;
    assert_eq!(saved["value"]["effect"], "written", "{saved}");
    assert_eq!(failed(&stale), ("conflict", "none"), "a write through either root moves both");
    assert_eq!(stale["error"]["data"]["details"]["revision"], saved["value"]["version"]["revision"]);
    let on_disk = std::fs::read(daemon.work.join("inner").join("doc.md")).unwrap();
    assert_eq!(saved["value"]["version"]["sha256"], json!(Digest::of(&on_disk)), "the winner's bytes, once");
    // Ranged reads bound to the revision through one root read through
    // the other.
    let revision = saved["value"]["version"]["revision"].clone();
    let (result, bytes) = client.read(&by_inner, &revision, 0, 2).await.unwrap();
    assert_eq!((bytes, &result["version"]["file"]), (on_disk, &by_inner));
    // The file listed under the outer root names its nested root's file.
    let located = client.result("file.locate", json!({"nativePath": daemon.work.join("inner").join("doc.md")})).await;
    assert_eq!(located["file"], by_inner, "the closest root");
}

#[tokio::test]
async fn a24_case_aliases_name_one_file_on_a_volume_that_ignores_case() {
    let daemon = daemon();
    daemon.hooks.fold_case.store(true, Ordering::SeqCst);
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::write(daemon.work.join("ReadMe.md"), b"one").unwrap();
    let spelled = client.stat(&at(&root, &["ReadMe.md"])).await;
    let alias = client.stat(&at(&root, &["README.MD"])).await;
    assert_eq!(alias["revision"], spelled["revision"]);
    assert_eq!(alias["file"], at(&root, &["ReadMe.md"]), "the volume's own spelling");
    let (saved, stale) = client
        .race(&at(&root, &["readme.md"]), &at(&root, &["ReadMe.md"]), &alias["revision"], (b"two", b"three"))
        .await;
    assert_eq!(saved["value"]["effect"], "written", "{saved}");
    assert_eq!(failed(&stale), ("conflict", "none"));
    assert_eq!(stale["error"]["message"], "Target changed before publication");
    assert_eq!(names_in(&daemon.work), ["ReadMe.md"], "the alias wrote the one file");
    let on_disk = std::fs::read(daemon.work.join("ReadMe.md")).unwrap();
    assert_eq!(saved["value"]["version"]["sha256"], json!(Digest::of(&on_disk)));
    let created = client.save(&at(&root, &["README.md"]), None, b"x").await;
    assert_eq!(failed(&created), ("conflict", "none"), "an alias of an existing entry exists");
}

#[cfg(unix)]
#[tokio::test]
async fn a35_links_are_followed_only_inside_the_roots_and_rechecked_before_publication() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let (real, other) = (daemon.work.join("real.md"), daemon.work.join("other.md"));
    std::fs::write(&real, b"real").unwrap();
    std::fs::write(&other, b"other").unwrap();
    link(&real, &daemon.work.join("link.md"));
    let through = at(&root, &["link.md"]);
    let seen = client.stat(&through).await;
    // Replace through a link writes its target and keeps the link.
    let saved = client.save(&through, Some(&seen["revision"]), b"real 2").await;
    assert_eq!(saved["value"]["effect"], "written", "{saved}");
    assert_eq!(std::fs::read(&real).unwrap(), b"real 2");
    assert!(std::fs::symlink_metadata(daemon.work.join("link.md")).unwrap().file_type().is_symlink());
    // The link is retargeted between the check and publication.
    let seen = client.stat(&through).await;
    let (at_link, to) = (daemon.work.join("link.md"), other.clone());
    *daemon.hooks.before_stage.lock().unwrap() = Some(Box::new(move || {
        std::fs::remove_file(&at_link).unwrap();
        std::os::unix::fs::symlink(&to, &at_link).unwrap();
    }));
    let raced = client.save(&through, Some(&seen["revision"]), b"real 3").await;
    assert_eq!(failed(&raced), ("conflict", "none"));
    assert_eq!(raced["error"]["message"], "Target changed before publication");
    assert_eq!(
        (std::fs::read(&real).unwrap(), std::fs::read(&other).unwrap()),
        (b"real 2".to_vec(), b"other".to_vec())
    );
    *daemon.hooks.before_stage.lock().unwrap() = None;
    assert_eq!(names_in(&daemon.work), ["link.md", "other.md", "real.md"]);
    // A link out of every root is never written through.
    let outside = daemon.dir.join("outside.md");
    std::fs::write(&outside, b"secret").unwrap();
    link(&outside, &daemon.work.join("out.md"));
    let seen = client.stat(&at(&root, &["out.md"])).await;
    let escaped = client.save(&at(&root, &["out.md"]), Some(&seen["revision"]), b"pwned").await;
    assert_eq!(failed(&escaped), ("unsupported", "none"));
    assert_eq!(std::fs::read(&outside).unwrap(), b"secret");
    // Create never follows a link, even a dangling one, and never replaces.
    link(&daemon.work.join("nowhere.md"), &daemon.work.join("dangling.md"));
    let dangling = client.save(&at(&root, &["dangling.md"]), None, b"x").await;
    assert_eq!(failed(&dangling), ("conflict", "none"));
    assert!(!daemon.work.join("nowhere.md").exists());
    // A deleted file recreated by an agent while the restore runs.
    let restored = daemon.work.join("restored.md");
    let racer = restored.clone();
    *daemon.hooks.before_stage.lock().unwrap() = Some(Box::new(move || std::fs::write(&racer, b"agent").unwrap()));
    let lost = client.save(&at(&root, &["restored.md"]), None, b"restore").await;
    assert_eq!(failed(&lost), ("conflict", "none"));
    assert_eq!(std::fs::read(&restored).unwrap(), b"agent", "never overwritten");
    let kept = client
        .result(
            "operation.recovery",
            json!({"operationId": lost["operationId"], "part": "submitted",
        "credit": "1048576"}),
        )
        .await;
    assert_eq!(kept["stream"]["length"], "7", "the submitted bytes are retained");
}

#[tokio::test]
async fn a26_writers_during_and_after_publication() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let path = daemon.work.join("race.txt");
    std::fs::write(&path, b"base").unwrap();
    let file = at(&root, &["race.txt"]);
    // A writer before the final check: no effect.
    let seen = client.stat(&file).await;
    let writer = path.clone();
    *daemon.hooks.before_stage.lock().unwrap() = Some(Box::new(move || std::fs::write(&writer, b"agent 1").unwrap()));
    let operation = client.save(&file, Some(&seen["revision"]), b"mine").await;
    assert_eq!(failed(&operation), ("conflict", "none"));
    assert_eq!(std::fs::read(&path).unwrap(), b"agent 1");
    *daemon.hooks.before_stage.lock().unwrap() = None;
    // A writer right after publication: the outcome is unknown, committed.
    let seen = client.stat(&file).await;
    let writer = path.clone();
    *daemon.hooks.after_publish.lock().unwrap() = Some(Box::new(move || std::fs::write(&writer, b"agent 2").unwrap()));
    let operation = client.save(&file, Some(&seen["revision"]), b"mine").await;
    assert_eq!(operation["state"], "unknown", "{operation}");
    assert_eq!((kind(&operation["error"]), operation["disposition"].as_str()), ("unknownOutcome", Some("committed")));
    assert!(operation["error"]["data"]["details"]["revision"].is_string());
    *daemon.hooks.after_publish.lock().unwrap() = None;
    // A filesystem without atomic create-if-absent: unsupported, no effect.
    daemon.hooks.unsupported_create.store(true, Ordering::SeqCst);
    let operation = client.save(&at(&root, &["new.txt"]), None, b"x").await;
    assert_eq!(failed(&operation), ("unsupported", "none"));
    assert_eq!(names_in(&daemon.work), ["race.txt"]);
}

#[tokio::test]
async fn a30_failures_at_each_stage_keep_the_file_and_the_recovery() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let path = daemon.work.join("keep.txt");
    std::fs::write(&path, b"original").unwrap();
    let file = at(&root, &["keep.txt"]);
    let cases = [
        ("stage", io::ErrorKind::StorageFull, ("io", "full")),
        ("stage", io::ErrorKind::PermissionDenied, ("permissionDenied", "")),
        ("publish", io::ErrorKind::ResourceBusy, ("io", "sharingViolation")),
        ("publish", io::ErrorKind::PermissionDenied, ("permissionDenied", "")),
    ];
    for (stage, error, (expected, reason)) in cases {
        let slot = if stage == "stage" { &daemon.hooks.fail_stage } else { &daemon.hooks.fail_publish };
        *slot.lock().unwrap() = Some(error);
        let seen = client.stat(&file).await;
        let operation = client.save(&file, Some(&seen["revision"]), b"replacement").await;
        assert_eq!(failed(&operation), (expected, "none"), "{stage} {error:?}");
        if !reason.is_empty() {
            assert_eq!(operation["error"]["data"]["details"]["reason"], reason);
        }
        *slot.lock().unwrap() = None;
        assert_eq!(std::fs::read(&path).unwrap(), b"original", "never truncated");
        assert_eq!(names_in(&daemon.work), ["keep.txt"], "no fallback path, no staged file");
        // The preimage and the submitted bytes are retained.
        for (part, length) in [("preimage", "8"), ("submitted", "11")] {
            let kept = client
                .result(
                    "operation.recovery",
                    json!({"operationId": operation["operationId"],
                "part": part, "credit": "1048576"}),
                )
                .await;
            assert_eq!(kept["stream"]["length"], length);
        }
    }
    // Cancelled after staging: nothing is published.
    let op = new_id();
    let (cancel, weak) = (op.clone(), Arc::downgrade(&daemon.shared));
    *daemon.hooks.before_stage.lock().unwrap() = Some(Box::new(move || {
        weak.upgrade().unwrap().ops.cancel(&cancel);
    }));
    let seen = client.stat(&file).await;
    let upload = client.upload(b"replacement").await;
    let operation = client.save_upload(op.as_str(), &file, Some(&seen["revision"]), &upload, b"replacement").await;
    assert_eq!((operation["state"].as_str(), operation["disposition"].as_str()), (Some("cancelled"), Some("none")));
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    assert_eq!(names_in(&daemon.work), ["keep.txt"]);
    // An acknowledgement releases the retained bytes.
    let used = daemon.shared.files.recovery.used();
    client.result("operation.ack", json!({"operationId": op})).await;
    assert_eq!(daemon.shared.files.recovery.used(), used - 8 - 11);
    let gone = client.error("operation.recovery", json!({"operationId": op, "part": "submitted"})).await;
    assert_eq!(kind(&gone), "notFound");
}

#[tokio::test]
async fn a30_recovery_capacity_is_reserved_before_admission() {
    let daemon = daemon_at(fresh_dir(), &json!({"limits": {"operationRecoveryBytes": 20}}));
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::write(daemon.work.join("a.txt"), b"0123456789").unwrap();
    let file = at(&root, &["a.txt"]);
    let seen = client.stat(&file).await;
    // Preimage 10 and submitted 11 do not fit in 20: refused, no record.
    let op = new_id().to_string();
    let upload = client.upload(b"01234567890").await;
    let params = json!({"operationId": op, "deadlineMs": 10_000, "target": file, "mode": "replace",
        "expectedRevision": seen["revision"], "uploadId": upload, "sha256": Digest::of(b"01234567890"), "length": "11"});
    let error = client.error("file.save", params).await;
    assert_eq!(error["data"]["details"]["resource"], "operationRecoveryBytes");
    assert_eq!(client.result("operation.get", json!({"operationId": op})).await["operation"], Value::Null);
    // Ten bytes fit; the next save waits for an acknowledgement.
    let saved = client.save(&file, Some(&seen["revision"]), b"9876543210").await;
    assert_eq!(saved["value"]["effect"], "written");
    let seen = client.stat(&file).await;
    let upload = client.upload(b"x").await;
    let params = json!({"operationId": new_id(), "deadlineMs": 10_000, "target": file, "mode": "replace",
        "expectedRevision": seen["revision"], "uploadId": upload, "sha256": Digest::of(b"x"), "length": "1"});
    let error = client.error("file.save", params.clone()).await;
    assert_eq!(error["data"]["details"]["resource"], "operationRecoveryBytes");
    client.result("operation.ack", json!({"operationId": saved["operationId"]})).await;
    let operation = client.result("file.save", params).await["operation"].clone();
    assert_eq!(operation["state"], "succeeded", "{operation}");
}

#[tokio::test]
async fn an_acknowledgement_of_a_running_save_releases_nothing() {
    let daemon = daemon();
    let (mut client, mut other) = (connect(&daemon).await, connect(&daemon).await);
    let root = client.root(&daemon.work).await;
    std::fs::write(daemon.work.join("a.txt"), b"original").unwrap();
    let file = at(&root, &["a.txt"]);
    let seen = client.stat(&file).await;
    let upload = client.upload(b"replacement").await;
    let (reached_tx, reached) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    *daemon.hooks.before_stage.lock().unwrap() = Some(Box::new(move || {
        let _ = reached_tx.send(());
        let _ = wait.recv_timeout(Duration::from_secs(10));
    }));
    let op = new_id();
    let revision = seen["revision"].clone();
    let saving = client.save_upload(op.as_str(), &file, Some(&revision), &upload, b"replacement");
    let acking = async {
        tokio::task::spawn_blocking(move || reached.recv_timeout(Duration::from_secs(10))).await.unwrap().unwrap();
        let answer = other.result("operation.ack", json!({"operationId": op})).await;
        go.send(()).unwrap();
        answer
    };
    let (saved, early) = tokio::join!(saving, acking);
    assert_eq!(early["acknowledged"], false, "it is not finished");
    assert_eq!(saved["state"], "succeeded", "{saved}");
    assert_eq!(daemon.shared.files.recovery.used(), 8 + 11, "the preimage and the submitted bytes");
    assert_eq!(client.result("operation.ack", json!({"operationId": op})).await["acknowledged"], true);
    assert_eq!(daemon.shared.files.recovery.used(), 0);
}

#[tokio::test]
async fn a_range_past_every_offset_is_refused() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::write(daemon.work.join("a.txt"), b"abc").unwrap();
    // A revision this daemon did not mint is checked by reading the file.
    let read = client.read(&at(&root, &["a.txt"]), &json!("unminted"), u64::MAX, 1).await;
    assert_eq!(kind(&read.unwrap_err()), "conflict");
}

// ----- watches ---------------------------------------------------------------

#[tokio::test]
async fn a25_watches_report_changes_as_hints() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let path = daemon.work.join("w.txt");
    std::fs::write(&path, b"1").unwrap();
    let watching = client.result("file.watch", json!({"locations": [at(&root, &["w.txt"]), root]})).await;
    let subscription = watching["subscriptionId"].clone();
    std::fs::write(&path, b"22").unwrap();
    let event = client.event("event.file").await;
    assert_eq!(event["params"]["subscriptionId"], subscription);
    assert_eq!(event["params"]["changes"][0]["kind"], "changed");
    // Replaced by a file with equal bytes: a new file, not the same one.
    let staged = daemon.work.join("w.new");
    std::fs::write(&staged, b"22").unwrap();
    std::fs::rename(&staged, &path).unwrap();
    let mut kinds = Vec::new();
    while !kinds.contains(&"replaced".to_string()) {
        let event = client.event("event.file").await;
        kinds.extend(
            event["params"]["changes"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap().to_string()),
        );
    }
    std::fs::rename(&path, daemon.work.join("moved.txt")).unwrap();
    let mut seen = Vec::new();
    while !seen.iter().any(|kind: &String| kind == "deleted") {
        let event = client.event("event.file").await;
        seen.extend(
            event["params"]["changes"].as_array().unwrap().iter().map(|c| c["kind"].as_str().unwrap().to_string()),
        );
    }
    assert!(seen.contains(&"childRenamed".to_string()), "{seen:?}");
    let closed = client.result("file.unwatch", json!({"subscriptionId": subscription})).await;
    assert_eq!(closed["closed"], true);
}

#[tokio::test]
async fn a25_a_directory_too_large_to_follow_overflows() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let big = daemon.work.join("big");
    std::fs::create_dir(&big).unwrap();
    for n in 0..10_000 {
        std::fs::write(big.join(n.to_string()), b"").unwrap();
    }
    let root = client.root(&big).await;
    let watching = client.result("file.watch", json!({"locations": [root]})).await;
    std::fs::write(big.join("one-more"), b"").unwrap();
    let resync = client.event("event.resyncRequired").await;
    assert_eq!(resync["params"]["subscriptionId"], watching["subscriptionId"]);
    let closed = client.result("file.unwatch", json!({"subscriptionId": watching["subscriptionId"]})).await;
    assert_eq!(closed["closed"], false, "the subscription ended");
}

// ----- folders, renames and deletes (016) ------------------------------------

/// The value of an operation that succeeded.
fn succeeded(operation: &Value) -> &Value {
    assert_eq!(operation["state"], "succeeded", "{operation}");
    assert_eq!(operation["disposition"], "committed", "{operation}");
    &operation["value"]
}

/// The final segment of a location.
fn last(location: &Value) -> &str {
    location["segments"].as_array().unwrap().last().unwrap()["value"].as_str().unwrap()
}

#[tokio::test]
async fn mkdir_creates_missing_folders_and_an_existing_one_is_unchanged() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let watching = client.result("file.watch", json!({"locations": [root]})).await;
    let made = client.op("file.mkdir", json!({"location": at(&root, &["a", "b", "c"])})).await;
    assert_eq!(succeeded(&made)["effect"], "created");
    assert_eq!(made["value"]["location"], at(&root, &["a", "b", "c"]));
    assert!(daemon.work.join("a").join("b").join("c").is_dir());
    let changes = client.changes_until(|changes| changes.iter().any(|c| c["kind"] == "childAdded")).await;
    assert_eq!(changes[0]["location"], at(&root, &["a"]));
    let again = client.op("file.mkdir", json!({"location": at(&root, &["a", "b"])})).await;
    assert_eq!(succeeded(&again)["effect"], "unchanged");
    // An existing file, at the location or on the way to it, conflicts.
    std::fs::write(daemon.work.join("a").join("file.txt"), b"x").unwrap();
    for names in [&["a", "file.txt"][..], &["a", "file.txt", "inner"][..]] {
        let refused = client.op("file.mkdir", json!({"location": at(&root, names)})).await;
        assert_eq!(failed(&refused), ("conflict", "none"));
        let details = &refused["error"]["data"]["details"];
        assert_eq!((&details["location"], details["kind"].as_str()), (&at(&root, &["a", "file.txt"]), Some("file")));
    }
    assert_eq!(std::fs::read(daemon.work.join("a").join("file.txt")).unwrap(), b"x");
    let root_itself = client.op("file.mkdir", json!({"location": root})).await;
    assert_eq!(succeeded(&root_itself)["effect"], "unchanged");
    client.result("file.unwatch", json!({"subscriptionId": watching["subscriptionId"]})).await;
}

#[tokio::test]
async fn rename_needs_the_revision_of_a_file_and_never_replaces() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::create_dir(daemon.work.join("sub")).unwrap();
    std::fs::write(daemon.work.join("a.txt"), b"a").unwrap();
    let file = at(&root, &["a.txt"]);
    let rename = |to: &[&str], revision: Option<&Value>| {
        let mut params = json!({"location": file, "to": at(&root, to)});
        if let Some(revision) = revision {
            params["expectedRevision"] = revision.clone();
        }
        params
    };
    // A file without its revision, or at another one, changes nothing.
    let bare = client.op("file.rename", rename(&["b.txt"], None)).await;
    assert_eq!(failed(&bare), ("conflict", "none"));
    let seen = client.stat(&file).await;
    assert_eq!(bare["error"]["data"]["details"]["revision"], seen["revision"], "it names the current revision");
    std::fs::write(daemon.work.join("a.txt"), b"agent").unwrap();
    let stale = client.op("file.rename", rename(&["b.txt"], Some(&seen["revision"]))).await;
    assert_eq!(failed(&stale), ("conflict", "none"));
    assert_eq!(names_in(&daemon.work), ["a.txt", "sub"]);
    // At its revision it moves into a folder under a new name.
    let seen = client.stat(&file).await;
    let moved = client.op("file.rename", rename(&["sub", "b.txt"], Some(&seen["revision"]))).await;
    let value = succeeded(&moved);
    assert_eq!((&value["location"], value["effect"].as_str()), (&at(&root, &["sub", "b.txt"]), Some("renamed")));
    assert_eq!(value["replaced"], false);
    assert_eq!(std::fs::read(daemon.work.join("sub").join("b.txt")).unwrap(), b"agent");
    assert_eq!(names_in(&daemon.work), ["sub"]);
    // An existing destination, even a dangling link, conflicts and names it.
    std::fs::write(daemon.work.join("c.txt"), b"c").unwrap();
    let moved_file = at(&root, &["sub", "b.txt"]);
    let seen = client.stat(&moved_file).await;
    let params = json!({"location": moved_file, "to": at(&root, &["c.txt"]), "expectedRevision": seen["revision"]});
    let taken = client.op("file.rename", params).await;
    assert_eq!(failed(&taken), ("conflict", "none"));
    let details = &taken["error"]["data"]["details"];
    assert_eq!((&details["location"], details["kind"].as_str()), (&at(&root, &["c.txt"]), Some("file")));
    #[cfg(unix)]
    {
        link(&daemon.work.join("nowhere"), &daemon.work.join("dangling"));
        let params =
            json!({"location": moved_file, "to": at(&root, &["dangling"]), "expectedRevision": seen["revision"]});
        let taken = client.op("file.rename", params).await;
        assert_eq!(failed(&taken), ("conflict", "none"));
        assert_eq!(taken["error"]["data"]["details"]["kind"], "symlink");
        std::fs::remove_file(daemon.work.join("dangling")).unwrap();
    }
    assert_eq!(std::fs::read(daemon.work.join("c.txt")).unwrap(), b"c");
    assert_eq!(std::fs::read(daemon.work.join("sub").join("b.txt")).unwrap(), b"agent");
    // A folder moves with what it holds and has no revision.
    let folder = at(&root, &["sub"]);
    let with_revision = client
        .op("file.rename", json!({"location": folder, "to": at(&root, &["s2"]), "expectedRevision": seen["revision"]}))
        .await;
    assert_eq!(failed(&with_revision), ("conflict", "none"));
    let renamed = client.op("file.rename", json!({"location": folder, "to": at(&root, &["s2"])})).await;
    assert_eq!(succeeded(&renamed)["location"], at(&root, &["s2"]));
    assert_eq!(std::fs::read(daemon.work.join("s2").join("b.txt")).unwrap(), b"agent");
    // Never into itself, and never a root.
    let into = client.op("file.rename", json!({"location": at(&root, &["s2"]), "to": at(&root, &["s2", "x"])})).await;
    assert_eq!((into["state"].as_str(), into["error"]["code"].as_i64()), (Some("failed"), Some(-32602)));
    let root_itself = client.op("file.rename", json!({"location": root, "to": at(&root, &["r"])})).await;
    assert_eq!(root_itself["error"]["code"], -32602);
    assert_eq!(names_in(&daemon.work), ["c.txt", "s2"]);
}

#[tokio::test]
async fn replace_sends_the_checked_destination_to_trash_first() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::write(daemon.work.join("new.txt"), b"new").unwrap();
    std::fs::write(daemon.work.join("old.txt"), b"old").unwrap();
    let (new, old) = (at(&root, &["new.txt"]), at(&root, &["old.txt"]));
    let seen = client.stat(&new).await;
    // A file being replaced is checked against its own revision.
    let bare = json!({"location": new, "to": old, "expectedRevision": seen["revision"], "replace": true});
    let refused = client.op("file.rename", bare.clone()).await;
    assert_eq!(failed(&refused), ("conflict", "none"));
    let replaced_seen = client.stat(&old).await;
    let mut params = bare;
    params["replaceRevision"] = replaced_seen["revision"].clone();
    std::fs::write(daemon.work.join("old.txt"), b"changed").unwrap();
    let stale = client.op("file.rename", params.clone()).await;
    assert_eq!(failed(&stale), ("conflict", "none"));
    assert_eq!(names_in(&daemon.dir.join("Trash")), Vec::<String>::new());
    params["replaceRevision"] = client.stat(&old).await["revision"].clone();
    let replaced = client.op("file.rename", params).await;
    assert_eq!(succeeded(&replaced)["replaced"], true);
    assert_eq!(std::fs::read(daemon.work.join("old.txt")).unwrap(), b"new");
    assert_eq!(names_in(&daemon.work), ["old.txt"]);
    let trash = daemon.dir.join("Trash");
    assert_eq!(names_in(&trash), ["0-old.txt"]);
    assert_eq!(std::fs::read(trash.join("0-old.txt")).unwrap(), b"changed", "the replaced file is in Trash");
    // A folder in the way goes whole; a folder holding the source cannot.
    std::fs::create_dir_all(daemon.work.join("dir").join("deep")).unwrap();
    std::fs::write(daemon.work.join("dir").join("deep").join("f"), b"f").unwrap();
    let seen = client.stat(&old).await;
    let params =
        json!({"location": old, "to": at(&root, &["dir"]), "expectedRevision": seen["revision"], "replace": true});
    let replaced = client.op("file.rename", params).await;
    assert_eq!(succeeded(&replaced)["replaced"], true);
    assert_eq!(std::fs::read(trash.join("1-dir").join("deep").join("f")).unwrap(), b"f");
    std::fs::create_dir(daemon.work.join("outer")).unwrap();
    std::fs::write(daemon.work.join("outer").join("inner"), b"i").unwrap();
    let inner = at(&root, &["outer", "inner"]);
    let seen = client.stat(&inner).await;
    let params =
        json!({"location": inner, "to": at(&root, &["outer"]), "expectedRevision": seen["revision"], "replace": true});
    let holding = client.op("file.rename", params).await;
    assert_eq!(holding["error"]["code"], -32602);
    assert_eq!(std::fs::read(daemon.work.join("outer").join("inner")).unwrap(), b"i");
}

#[tokio::test]
async fn a_case_only_rename_changes_only_the_spelling() {
    let daemon = daemon();
    daemon.hooks.fold_case.store(true, Ordering::SeqCst);
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::write(daemon.work.join("ReadMe.md"), b"one").unwrap();
    std::fs::write(daemon.work.join("Other.md"), b"two").unwrap();
    let seen = client.stat(&at(&root, &["ReadMe.md"])).await;
    let params = json!({"location": at(&root, &["readme.md"]), "to": at(&root, &["README.md"]),
        "expectedRevision": seen["revision"]});
    let renamed = client.op("file.rename", params).await;
    assert_eq!(succeeded(&renamed)["location"], at(&root, &["README.md"]));
    assert_eq!(renamed["value"]["replaced"], false, "the same entry is not replaced");
    assert_eq!(names_in(&daemon.work), ["Other.md", "README.md"]);
    // The same spelling changes nothing; another entry's alias conflicts.
    let seen = client.stat(&at(&root, &["README.md"])).await;
    let same = json!({"location": at(&root, &["README.md"]), "to": at(&root, &["readme.MD"]),
        "expectedRevision": seen["revision"]});
    assert_eq!(succeeded(&client.op("file.rename", same).await)["effect"], "renamed");
    let seen = client.stat(&at(&root, &["readme.MD"])).await;
    let unchanged = json!({"location": at(&root, &["readme.MD"]), "to": at(&root, &["readme.MD"]),
        "expectedRevision": seen["revision"]});
    let unchanged = client.op("file.rename", unchanged).await;
    assert_eq!(unchanged["value"]["effect"], "unchanged");
    let alias = json!({"location": at(&root, &["readme.MD"]), "to": at(&root, &["other.md"]),
        "expectedRevision": seen["revision"]});
    let alias = client.op("file.rename", alias).await;
    assert_eq!(failed(&alias), ("conflict", "none"));
    assert_eq!(alias["error"]["data"]["details"]["location"], at(&root, &["Other.md"]), "the volume's spelling");
    assert_eq!(names_in(&daemon.work), ["Other.md", "readme.MD"]);
}

/// On the macOS and Windows runners the volume ignores case, so this is a
/// case-only rename there and an ordinary one on Linux.
#[tokio::test]
async fn a_case_only_rename_works_on_this_volume() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::write(daemon.work.join("case.txt"), b"c").unwrap();
    std::fs::create_dir(daemon.work.join("folder")).unwrap();
    let seen = client.stat(&at(&root, &["case.txt"])).await;
    let params = json!({"location": at(&root, &["case.txt"]), "to": at(&root, &["CASE.txt"]),
        "expectedRevision": seen["revision"]});
    succeeded(&client.op("file.rename", params).await);
    let folder = json!({"location": at(&root, &["folder"]), "to": at(&root, &["Folder"])});
    succeeded(&client.op("file.rename", folder).await);
    assert_eq!(names_in(&daemon.work), ["CASE.txt", "Folder"]);
    assert_eq!(std::fs::read(daemon.work.join("CASE.txt")).unwrap(), b"c");
}

#[tokio::test]
async fn delete_goes_to_trash_or_permanently() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let trash = daemon.dir.join("Trash");
    std::fs::write(daemon.work.join("a.txt"), b"a").unwrap();
    std::fs::create_dir_all(daemon.work.join("dir").join("deep")).unwrap();
    std::fs::write(daemon.work.join("dir").join("deep").join("f"), b"f").unwrap();
    let file = at(&root, &["a.txt"]);
    let bare = client.op("file.delete", json!({"location": file})).await;
    assert_eq!(failed(&bare), ("conflict", "none"));
    let seen = client.stat(&file).await;
    let deleted = client.op("file.delete", json!({"location": file, "expectedRevision": seen["revision"]})).await;
    let value = succeeded(&deleted);
    assert_eq!((&value["location"], value["effect"].as_str()), (&file, Some("trashed")));
    assert_eq!(std::fs::read(trash.join("0-a.txt")).unwrap(), b"a");
    let folder = client.op("file.delete", json!({"location": at(&root, &["dir"])})).await;
    assert_eq!(succeeded(&folder)["effect"], "trashed");
    assert!(trash.join("1-dir").join("deep").join("f").is_file());
    assert_eq!(names_in(&daemon.work), Vec::<String>::new());
    // Permanently: a file, and a folder with what it holds.
    std::fs::write(daemon.work.join("b.txt"), b"b").unwrap();
    std::fs::create_dir_all(daemon.work.join("gone").join("deep")).unwrap();
    std::fs::write(daemon.work.join("gone").join("deep").join("f"), b"f").unwrap();
    let seen = client.stat(&at(&root, &["b.txt"])).await;
    let params = json!({"location": at(&root, &["b.txt"]), "expectedRevision": seen["revision"], "permanent": true});
    assert_eq!(succeeded(&client.op("file.delete", params).await)["effect"], "deleted");
    let params = json!({"location": at(&root, &["gone"]), "permanent": true});
    assert_eq!(succeeded(&client.op("file.delete", params).await)["effect"], "deleted");
    assert_eq!(names_in(&daemon.work), Vec::<String>::new());
    assert_eq!(names_in(&trash), ["0-a.txt", "1-dir"], "nothing more went to Trash");
    let missing = client.op("file.delete", json!({"location": at(&root, &["b.txt"])})).await;
    assert_eq!(failed(&missing), ("notFound", "none"));
    let root_itself = client.op("file.delete", json!({"location": root, "permanent": true})).await;
    assert_eq!(root_itself["error"]["code"], -32602);
    assert!(daemon.work.is_dir());
}

#[tokio::test]
async fn without_a_trash_delete_and_replace_are_unsupported_and_permanent_still_works() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    daemon.hooks.trash.lock().unwrap().0 = TrashMode::Unavailable;
    std::fs::write(daemon.work.join("a.txt"), b"a").unwrap();
    std::fs::write(daemon.work.join("b.txt"), b"b").unwrap();
    let (a, b) = (at(&root, &["a.txt"]), at(&root, &["b.txt"]));
    let seen = client.stat(&a).await;
    let refused = client.op("file.delete", json!({"location": a, "expectedRevision": seen["revision"]})).await;
    assert_eq!(failed(&refused), ("unsupported", "none"));
    let theirs = client.stat(&b).await;
    let params = json!({"location": a, "to": b, "expectedRevision": seen["revision"], "replace": true,
        "replaceRevision": theirs["revision"]});
    let refused = client.op("file.rename", params).await;
    assert_eq!(failed(&refused), ("unsupported", "none"));
    assert_eq!(
        (std::fs::read(daemon.work.join("a.txt")).unwrap(), std::fs::read(daemon.work.join("b.txt")).unwrap()),
        (b"a".to_vec(), b"b".to_vec())
    );
    let params = json!({"location": a, "expectedRevision": seen["revision"], "permanent": true});
    assert_eq!(succeeded(&client.op("file.delete", params).await)["effect"], "deleted");
    assert_eq!(names_in(&daemon.work), ["b.txt"]);
}

#[tokio::test]
async fn an_effect_without_proof_is_unknown_and_found_after_a_dropped_reply() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::create_dir(daemon.work.join("d1")).unwrap();
    // The reply is lost: the rename is found by its operation ID on a new
    // connection, and sending it again changes nothing.
    let op = new_id().to_string();
    let params =
        json!({"operationId": op, "deadlineMs": 10_000, "location": at(&root, &["d1"]), "to": at(&root, &["d2"])});
    client.send("file.rename", &params).await;
    drop(client);
    let mut client = connect(&daemon).await;
    let mut found = Value::Null;
    for _ in 0..100 {
        found = client.result("operation.get", json!({"operationId": op})).await["operation"].clone();
        if found["state"] == "succeeded" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(succeeded(&found)["location"], at(&root, &["d2"]));
    std::fs::create_dir(daemon.work.join("d1")).unwrap();
    let again = client.result("file.rename", params.clone()).await["operation"].clone();
    assert_eq!(again, found, "the retained record, not a second rename");
    assert_eq!(names_in(&daemon.work), ["d1", "d2"]);
    let mut other = params;
    other["to"] = at(&root, &["d3"]);
    assert_eq!(kind(&client.error("file.rename", other).await), "operationMismatch");
    // A rename or a Trash that reports failure after the entry went.
    daemon.hooks.rename_then_fail.store(true, Ordering::SeqCst);
    let renamed = client.op("file.rename", json!({"location": at(&root, &["d1"]), "to": at(&root, &["d4"])})).await;
    assert_eq!((renamed["state"].as_str(), kind(&renamed["error"])), (Some("unknown"), "unknownOutcome"));
    daemon.hooks.rename_then_fail.store(false, Ordering::SeqCst);
    daemon.hooks.trash.lock().unwrap().0 = TrashMode::GoneThenFail;
    let trashed = client.op("file.delete", json!({"location": at(&root, &["d2"])})).await;
    assert_eq!((trashed["state"].as_str(), kind(&trashed["error"])), (Some("unknown"), "unknownOutcome"));
    let recorded = client.result("operation.get", json!({"operationId": trashed["operationId"]})).await;
    assert_eq!(recorded["operation"]["state"], "unknown");
}

/// No staged copy is left in `dir`.
fn nothing_staged(dir: &Path) {
    let names = names_in(dir);
    assert!(names.iter().all(|name| !name.starts_with(".scryne-")), "{names:?}");
}

/// Waits on a blocking thread for a hook's signal.
async fn reached(signal: std::sync::mpsc::Receiver<()>) {
    tokio::task::spawn_blocking(move || signal.recv_timeout(WAIT).expect("the hook ran")).await.unwrap();
}

/// A hook that runs `then` the `nth` time it is called.
fn on_call(nth: usize, then: impl FnMut() + Send + 'static) -> Hook {
    let (mut calls, mut then) = (0, then);
    Box::new(move || {
        calls += 1;
        if calls == nth {
            then();
        }
    })
}

#[tokio::test]
async fn copy_copies_a_file_and_a_folder_with_what_it_holds() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let tree = daemon.work.join("tree");
    std::fs::create_dir_all(tree.join("deep").join("empty")).unwrap();
    std::fs::write(tree.join("a.txt"), vec![b'a'; 3000]).unwrap();
    std::fs::write(tree.join("deep").join("b.txt"), vec![b'b'; 5000]).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(tree.join("a.txt"), std::fs::Permissions::from_mode(0o751)).unwrap();
        link(Path::new("deep/b.txt"), &tree.join("b.lnk"));
        link(&daemon.dir.join("outside"), &tree.join("out.lnk"));
    }
    // A file carries its revision.
    let file = at(&root, &["tree", "a.txt"]);
    let bare = client.op("file.copy", json!({"location": file, "to": at(&root, &["a2.txt"])})).await;
    assert_eq!(failed(&bare), ("conflict", "none"));
    let seen = client.stat(&file).await;
    let op = new_id().to_string();
    let params = json!({"operationId": op, "deadlineMs": 10_000, "location": file, "to": at(&root, &["a2.txt"]),
        "expectedRevision": seen["revision"]});
    let copied = client.result("file.copy", params.clone()).await["operation"].clone();
    let value = succeeded(&copied);
    assert_eq!(
        (&value["location"], &value["replaced"], &value["skipped"]),
        (&at(&root, &["a2.txt"]), &json!(false), &json!([]))
    );
    assert_eq!(std::fs::read(daemon.work.join("a2.txt")).unwrap(), vec![b'a'; 3000]);
    assert_eq!((&copied["progress"]["done"], &copied["progress"]["total"]), (&json!(3), &json!(3)), "kibibytes");
    let again = client.result("file.copy", params).await["operation"].clone();
    assert_eq!(again, copied, "the retained record, not a second copy");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(daemon.work.join("a2.txt")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o751, "the permissions are copied");
    }
    // A folder with everything in it; links stay links and are not followed.
    let folder = client.op("file.copy", json!({"location": at(&root, &["tree"]), "to": at(&root, &["copy"])})).await;
    succeeded(&folder);
    let copy = daemon.work.join("copy");
    assert_eq!(std::fs::read(copy.join("a.txt")).unwrap(), vec![b'a'; 3000]);
    assert_eq!(std::fs::read(copy.join("deep").join("b.txt")).unwrap(), vec![b'b'; 5000]);
    assert!(copy.join("deep").join("empty").is_dir());
    #[cfg(unix)]
    {
        assert_eq!(std::fs::read_link(copy.join("b.lnk")).unwrap(), Path::new("deep/b.txt"));
        assert_eq!(std::fs::read_link(copy.join("out.lnk")).unwrap(), daemon.dir.join("outside"));
    }
    let progress = &folder["progress"];
    assert_eq!((&progress["done"], &progress["total"]), (&json!(8), &json!(8)), "{progress}");
    assert!(progress["message"].as_str().unwrap().contains("8000 of 8000 bytes"), "{progress}");
    assert_eq!(names_in(&daemon.work), ["a2.txt", "copy", "tree"]);
    assert_eq!(std::fs::read(tree.join("a.txt")).unwrap(), vec![b'a'; 3000], "the source stays");
    // Never into itself; an existing destination conflicts and names it.
    let into = json!({"location": at(&root, &["tree"]), "to": at(&root, &["tree", "deep", "x"])});
    assert_eq!(client.op("file.copy", into).await["error"]["code"], -32602);
    let taken = client.op("file.copy", json!({"location": at(&root, &["tree"]), "to": at(&root, &["copy"])})).await;
    assert_eq!(failed(&taken), ("conflict", "none"));
    let details = &taken["error"]["data"]["details"];
    assert_eq!((&details["location"], details["kind"].as_str()), (&at(&root, &["copy"]), Some("directory")));
    nothing_staged(&daemon.work);
}

#[tokio::test]
async fn copy_with_replace_sends_the_checked_destination_to_trash_first() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let trash = daemon.dir.join("Trash");
    std::fs::write(daemon.work.join("new.txt"), b"new").unwrap();
    std::fs::write(daemon.work.join("old.txt"), b"old").unwrap();
    let (new, old) = (at(&root, &["new.txt"]), at(&root, &["old.txt"]));
    let seen = client.stat(&new).await;
    let mut params = json!({"location": new, "to": old, "expectedRevision": seen["revision"], "replace": true});
    let refused = client.op("file.copy", params.clone()).await;
    assert_eq!(failed(&refused), ("conflict", "none"), "a replaced file needs its revision");
    params["replaceRevision"] = client.stat(&old).await["revision"].clone();
    let replaced = client.op("file.copy", params).await;
    assert_eq!(succeeded(&replaced)["replaced"], true);
    assert_eq!(std::fs::read(daemon.work.join("old.txt")).unwrap(), b"new");
    assert_eq!(std::fs::read(daemon.work.join("new.txt")).unwrap(), b"new");
    assert_eq!(std::fs::read(trash.join("0-old.txt")).unwrap(), b"old");
    // A folder in the way goes whole; a folder holding the source cannot.
    std::fs::create_dir_all(daemon.work.join("dir").join("deep")).unwrap();
    std::fs::write(daemon.work.join("dir").join("deep").join("f"), b"f").unwrap();
    let params = json!({"location": new, "to": at(&root, &["dir"]), "expectedRevision": seen["revision"],
        "replace": true});
    assert_eq!(succeeded(&client.op("file.copy", params).await)["replaced"], true);
    assert_eq!(std::fs::read(daemon.work.join("dir")).unwrap(), b"new");
    assert_eq!(std::fs::read(trash.join("1-dir").join("deep").join("f")).unwrap(), b"f");
    std::fs::create_dir(daemon.work.join("outer")).unwrap();
    std::fs::write(daemon.work.join("outer").join("inner"), b"i").unwrap();
    let inner = at(&root, &["outer", "inner"]);
    let seen_inner = client.stat(&inner).await;
    let params = json!({"location": inner, "to": at(&root, &["outer"]), "expectedRevision": seen_inner["revision"],
        "replace": true});
    assert_eq!(client.op("file.copy", params).await["error"]["code"], -32602);
    // Without a Trash, a replace is unsupported and the copy is removed.
    daemon.hooks.trash.lock().unwrap().0 = TrashMode::Unavailable;
    let params = json!({"location": new, "to": at(&root, &["outer"]), "expectedRevision": seen["revision"],
        "replace": true});
    assert_eq!(failed(&client.op("file.copy", params).await), ("unsupported", "none"));
    assert_eq!(std::fs::read(daemon.work.join("outer").join("inner")).unwrap(), b"i");
    nothing_staged(&daemon.work);
}

#[tokio::test]
async fn a_copy_reports_progress_and_a_cancel_removes_what_it_copied() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let tree = daemon.work.join("tree");
    std::fs::create_dir(&tree).unwrap();
    for name in ["f1", "f2", "f3"] {
        std::fs::write(tree.join(name), vec![b'x'; 4096]).unwrap();
    }
    // The copy waits before its second file until the test lets it go.
    let (signal, wait) = std::sync::mpsc::channel();
    let (go, gate) = std::sync::mpsc::channel::<()>();
    *daemon.hooks.before_write.lock().unwrap() = Some(on_call(2, move || {
        signal.send(()).unwrap();
        gate.recv().unwrap();
    }));
    let op = new_id().to_string();
    let params = json!({"operationId": op, "deadlineMs": 60_000, "location": at(&root, &["tree"]),
        "to": at(&root, &["copy"])});
    let request = client.send("file.copy", &params).await;
    reached(wait).await;
    let running = client.result("operation.get", json!({"operationId": op})).await["operation"].clone();
    assert_eq!(running["state"], "running");
    assert_eq!((&running["progress"]["done"], &running["progress"]["total"]), (&json!(4), &json!(12)), "{running}");
    let cancel = client.result("operation.cancel", json!({"operationId": op})).await;
    assert_eq!(cancel["requested"], true);
    go.send(()).unwrap();
    let done = client.reply(&request).await["result"]["operation"].clone();
    assert_eq!((done["state"].as_str(), done["disposition"].as_str()), (Some("cancelled"), Some("none")), "{done}");
    assert_eq!(kind(&done["error"]), "cancelled");
    assert_eq!(done["progress"]["total"], 12);
    assert_eq!(names_in(&daemon.work), ["tree"], "the partial copy is gone");
    assert_eq!(names_in(&tree), ["f1", "f2", "f3"]);
}

#[tokio::test]
async fn a_failed_copy_removes_what_it_copied() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let tree = daemon.work.join("tree");
    std::fs::create_dir(&tree).unwrap();
    for name in ["f1", "f2", "f3"] {
        std::fs::write(tree.join(name), name).unwrap();
    }
    let params = json!({"location": at(&root, &["tree"]), "to": at(&root, &["copy"])});
    *daemon.hooks.fail_write.lock().unwrap() = Some((2, io::ErrorKind::StorageFull));
    let full = client.op("file.copy", params.clone()).await;
    assert_eq!(failed(&full), ("io", "none"));
    assert_eq!(full["error"]["data"]["details"]["location"], at(&root, &["tree", "f2"]));
    assert_eq!(names_in(&daemon.work), ["tree"]);
    *daemon.hooks.fail_write.lock().unwrap() = None;
    // A file that changes while it is read fails the copy.
    let source = tree.join("f1");
    *daemon.hooks.before_write.lock().unwrap() = Some(on_call(1, move || {
        std::fs::write(&source, b"changed while copied").unwrap();
    }));
    let changed = client.op("file.copy", params.clone()).await;
    assert_eq!(failed(&changed), ("conflict", "none"));
    assert_eq!(changed["error"]["data"]["details"]["location"], at(&root, &["tree", "f1"]));
    assert_eq!(names_in(&daemon.work), ["tree"]);
    *daemon.hooks.before_write.lock().unwrap() = None;
    // A publication that reports failure after it happened is unknown.
    daemon.hooks.rename_then_fail.store(true, Ordering::SeqCst);
    let unproved = client.op("file.copy", params).await;
    assert_eq!((unproved["state"].as_str(), kind(&unproved["error"])), (Some("unknown"), "unknownOutcome"));
    daemon.hooks.rename_then_fail.store(false, Ordering::SeqCst);
    nothing_staged(&daemon.work);
}

/// A socket is neither a file, a folder nor a link.
#[cfg(unix)]
#[tokio::test]
async fn entries_that_are_not_files_folders_or_links_are_skipped_and_never_moved_across() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let tree = daemon.work.join("tree");
    std::fs::create_dir(&tree).unwrap();
    std::fs::write(tree.join("a.txt"), b"a").unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(tree.join("sock")).unwrap();
    let copied = client.op("file.copy", json!({"location": at(&root, &["tree"]), "to": at(&root, &["copy"])})).await;
    assert_eq!(succeeded(&copied)["skipped"], json!([at(&root, &["tree", "sock"])]));
    assert_eq!(names_in(&daemon.work.join("copy")), ["a.txt"]);
    let alone =
        client.op("file.copy", json!({"location": at(&root, &["tree", "sock"]), "to": at(&root, &["s2"])})).await;
    assert_eq!(failed(&alone), ("unsupported", "none"));
    // A move across filesystems would leave it behind, so it keeps its source.
    std::fs::create_dir(daemon.work.join("other")).unwrap();
    *daemon.hooks.other_device.lock().unwrap() = Some(daemon.work.join("other"));
    let params = json!({"location": at(&root, &["tree"]), "to": at(&root, &["other", "tree"])});
    let refused = client.op("file.rename", params).await;
    assert_eq!(failed(&refused), ("unsupported", "none"));
    assert_eq!(refused["error"]["data"]["details"]["location"], at(&root, &["tree", "sock"]));
    assert_eq!(names_in(&tree), ["a.txt", "sock"]);
    assert_eq!(names_in(&daemon.work.join("other")), Vec::<String>::new());
}

#[tokio::test]
async fn a_rename_across_filesystems_copies_then_deletes_the_source() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let other = daemon.work.join("other");
    std::fs::create_dir(&other).unwrap();
    *daemon.hooks.other_device.lock().unwrap() = Some(other.clone());
    let src = daemon.work.join("src");
    std::fs::create_dir_all(src.join("deep")).unwrap();
    std::fs::write(src.join("a.txt"), vec![b'a'; 3000]).unwrap();
    std::fs::write(src.join("deep").join("b.txt"), b"b").unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    std::fs::File::options().write(true).open(src.join("a.txt")).unwrap().set_modified(old).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(src.join("a.txt"), std::fs::Permissions::from_mode(0o640)).unwrap();
        link(Path::new("a.txt"), &src.join("a.lnk"));
    }
    std::fs::write(daemon.work.join("f.txt"), b"f").unwrap();
    let (watched, moved_to) = (at(&root, &["src", "a.txt"]), at(&root, &["other", "src", "a.txt"]));
    client.result("file.watch", json!({"locations": [watched]})).await;
    // A file needs its revision.
    let file = at(&root, &["f.txt"]);
    let bare = client.op("file.rename", json!({"location": file, "to": at(&root, &["other", "f.txt"])})).await;
    assert_eq!(failed(&bare), ("conflict", "none"));
    let seen = client.stat(&file).await;
    let params = json!({"location": file, "to": at(&root, &["other", "f.txt"]), "expectedRevision": seen["revision"]});
    let moved = client.op("file.rename", params).await;
    let value = succeeded(&moved);
    assert_eq!((&value["location"], &value["effect"]), (&at(&root, &["other", "f.txt"]), &json!("renamed")));
    assert_eq!(std::fs::read(other.join("f.txt")).unwrap(), b"f");
    // A folder with what it holds: times, permissions and links kept.
    let moved =
        client.op("file.rename", json!({"location": at(&root, &["src"]), "to": at(&root, &["other", "src"])})).await;
    assert_eq!(succeeded(&moved)["location"], at(&root, &["other", "src"]));
    assert_eq!(moved["progress"]["total"], 3, "{moved}");
    let dst = other.join("src");
    assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), vec![b'a'; 3000]);
    assert_eq!(std::fs::read(dst.join("deep").join("b.txt")).unwrap(), b"b");
    assert_eq!(std::fs::metadata(dst.join("a.txt")).unwrap().modified().unwrap(), old);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(dst.join("a.txt")).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(std::fs::read_link(dst.join("a.lnk")).unwrap(), Path::new("a.txt"));
    }
    assert_eq!(names_in(&daemon.work), ["other"], "the sources are gone");
    assert_eq!(names_in(&other), ["f.txt", "src"]);
    // A watched file inside follows the move.
    let changes = client.changes_until(|changes| changes.iter().any(|c| c["location"] == watched)).await;
    let change = changes.iter().find(|c| c["location"] == watched).unwrap();
    assert_eq!((&change["kind"], &change["to"]), (&json!("renamed"), &moved_to), "{changes:?}");
}

/// The case Phase 01 left: a destination already in Trash when the
/// rename reports crossing filesystems, as Windows may, and the probe
/// order where the crossing is reported first and the copy comes before
/// the Trash.
#[tokio::test]
async fn a_move_across_filesystems_replaces_through_trash() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let other = daemon.work.join("other");
    std::fs::create_dir(&other).unwrap();
    *daemon.hooks.other_device.lock().unwrap() = Some(other.clone());
    let trash = daemon.dir.join("Trash");
    for (n, exists_first) in [false, true].into_iter().enumerate() {
        daemon.hooks.exists_first.store(exists_first, Ordering::SeqCst);
        std::fs::write(daemon.work.join("new.txt"), b"new").unwrap();
        std::fs::write(other.join("old.txt"), b"old").unwrap();
        let (new, old) = (at(&root, &["new.txt"]), at(&root, &["other", "old.txt"]));
        let params = json!({"location": new, "to": old, "expectedRevision": client.stat(&new).await["revision"],
            "replace": true, "replaceRevision": client.stat(&old).await["revision"]});
        let moved = client.op("file.rename", params).await;
        assert_eq!(succeeded(&moved)["replaced"], true, "exists first: {exists_first}");
        assert_eq!(std::fs::read(other.join("old.txt")).unwrap(), b"new");
        assert_eq!(std::fs::read(trash.join(format!("{n}-old.txt"))).unwrap(), b"old");
        assert_eq!(names_in(&daemon.work), ["other"]);
        nothing_staged(&other);
    }
}

#[tokio::test]
async fn a_failed_move_across_filesystems_keeps_the_source() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let other = daemon.work.join("other");
    std::fs::create_dir(&other).unwrap();
    *daemon.hooks.other_device.lock().unwrap() = Some(other.clone());
    let src = daemon.work.join("src");
    std::fs::create_dir(&src).unwrap();
    for name in ["f1", "f2", "f3"] {
        std::fs::write(src.join(name), name).unwrap();
    }
    let params = json!({"location": at(&root, &["src"]), "to": at(&root, &["other", "src"])});
    // A write that fails removes the copy.
    *daemon.hooks.fail_write.lock().unwrap() = Some((2, io::ErrorKind::StorageFull));
    assert_eq!(failed(&client.op("file.rename", params.clone()).await), ("io", "none"));
    *daemon.hooks.fail_write.lock().unwrap() = None;
    assert_eq!(names_in(&src), ["f1", "f2", "f3"]);
    assert_eq!(names_in(&other), Vec::<String>::new());
    // A file already copied that changes before the copy is published.
    let first = src.join("f1");
    *daemon.hooks.before_write.lock().unwrap() = Some(on_call(2, move || {
        std::fs::write(&first, b"changed after it was copied").unwrap();
    }));
    let changed = client.op("file.rename", params.clone()).await;
    assert_eq!(failed(&changed), ("conflict", "none"));
    *daemon.hooks.before_write.lock().unwrap() = None;
    assert_eq!(std::fs::read(src.join("f1")).unwrap(), b"changed after it was copied");
    assert_eq!(names_in(&other), Vec::<String>::new());
    // Deleting the source after the copy is published fails: partial.
    *daemon.hooks.fail_remove.lock().unwrap() = Some(io::ErrorKind::PermissionDenied);
    let stuck = client.op("file.rename", params).await;
    assert_eq!(failed(&stuck), ("permissionDenied", "partial"));
    *daemon.hooks.fail_remove.lock().unwrap() = None;
    assert_eq!(names_in(&other.join("src")), ["f1", "f2", "f3"]);
    assert_eq!(names_in(&src), ["f1", "f2", "f3"]);
    nothing_staged(&other);
}

/// A real move across filesystems, into a root on the host's tmpfs when it
/// has one on another device; skipped otherwise.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_rename_to_a_tmpfs_root_moves_across_filesystems() {
    use std::os::unix::fs::MetadataExt;
    struct Gone(PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let daemon = daemon();
    let shm = Path::new("/dev/shm");
    let work_device = std::fs::metadata(&daemon.work).unwrap().dev();
    if !std::fs::metadata(shm).is_ok_and(|meta| meta.is_dir() && meta.dev() != work_device) {
        return;
    }
    let target = shm.join(format!("scryned-files-{}-{}", std::process::id(), DIRS.fetch_add(1, Ordering::SeqCst)));
    if std::fs::create_dir(&target).is_err() {
        return;
    }
    let _gone = Gone(target.clone());
    let target = std::fs::canonicalize(&target).unwrap();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let elsewhere = client.root(&target).await;
    std::fs::create_dir_all(daemon.work.join("src").join("deep")).unwrap();
    std::fs::write(daemon.work.join("src").join("a.txt"), b"a").unwrap();
    std::fs::write(daemon.work.join("src").join("deep").join("b.txt"), b"b").unwrap();
    let moved =
        client.op("file.rename", json!({"location": at(&root, &["src"]), "to": at(&elsewhere, &["src"])})).await;
    assert_eq!(succeeded(&moved)["location"], at(&elsewhere, &["src"]));
    assert_eq!(std::fs::read(target.join("src").join("a.txt")).unwrap(), b"a");
    assert_eq!(std::fs::read(target.join("src").join("deep").join("b.txt")).unwrap(), b"b");
    assert_eq!(names_in(&daemon.work), Vec::<String>::new());
    nothing_staged(&target);
}

#[tokio::test]
async fn locations_outside_every_root_are_refused() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    std::fs::create_dir(daemon.work.join("inside")).unwrap();
    let root = client.root(&daemon.work.join("inside")).await;
    std::fs::write(daemon.work.join("inside").join("a.txt"), b"a").unwrap();
    let seen = client.stat(&at(&root, &["a.txt"])).await;
    // Another workspace's location is not this one's.
    let mut elsewhere = at(&root, &["b.txt"]);
    elsewhere["workspaceId"] = json!("w2");
    let params = json!({"location": at(&root, &["a.txt"]), "to": elsewhere, "expectedRevision": seen["revision"]});
    assert_eq!(failed(&client.op("file.rename", params).await), ("notFound", "none"));
    #[cfg(unix)]
    {
        // A folder link inside the root that reaches outside it.
        link(&daemon.dir, &daemon.work.join("inside").join("out"));
        let params = json!({"location": at(&root, &["a.txt"]), "to": at(&root, &["out", "a.txt"]),
            "expectedRevision": seen["revision"]});
        assert_eq!(failed(&client.op("file.rename", params).await), ("unsupported", "none"));
        let made = client.op("file.mkdir", json!({"location": at(&root, &["out", "new"])})).await;
        assert_eq!(failed(&made), ("unsupported", "none"));
        std::fs::write(daemon.dir.join("victim.txt"), b"v").unwrap();
        let params = json!({"location": at(&root, &["out", "victim.txt"]), "permanent": true});
        assert_eq!(failed(&client.op("file.delete", params).await), ("unsupported", "none"));
        assert!(!daemon.dir.join("new").exists());
        assert_eq!(std::fs::read(daemon.dir.join("victim.txt")).unwrap(), b"v");
    }
    assert_eq!(std::fs::read(daemon.work.join("inside").join("a.txt")).unwrap(), b"a");
}

/// A final link is renamed and deleted as a link, never through it.
#[cfg(unix)]
#[tokio::test]
async fn a_link_moves_and_goes_as_a_link() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let outside = daemon.dir.join("outside.txt");
    std::fs::write(&outside, b"o").unwrap();
    std::fs::write(daemon.work.join("real.txt"), b"r").unwrap();
    link(&outside, &daemon.work.join("out.lnk"));
    link(&daemon.work.join("real.txt"), &daemon.work.join("in.lnk"));
    let renamed =
        client.op("file.rename", json!({"location": at(&root, &["out.lnk"]), "to": at(&root, &["moved.lnk"])})).await;
    succeeded(&renamed);
    assert!(std::fs::symlink_metadata(daemon.work.join("moved.lnk")).unwrap().file_type().is_symlink());
    // A link to a file may carry the file's revision as it reads there.
    let seen = client.stat(&at(&root, &["in.lnk"])).await;
    let params = json!({"location": at(&root, &["in.lnk"]), "to": at(&root, &["in2.lnk"]), "expectedRevision": seen["revision"]});
    succeeded(&client.op("file.rename", params).await);
    let trashed = client.op("file.delete", json!({"location": at(&root, &["moved.lnk"])})).await;
    assert_eq!(succeeded(&trashed)["effect"], "trashed");
    assert!(std::fs::symlink_metadata(daemon.dir.join("Trash").join("0-moved.lnk")).unwrap().file_type().is_symlink());
    let gone = client.op("file.delete", json!({"location": at(&root, &["in2.lnk"]), "permanent": true})).await;
    assert_eq!(succeeded(&gone)["effect"], "deleted");
    assert_eq!(
        (std::fs::read(&outside).unwrap(), std::fs::read(daemon.work.join("real.txt")).unwrap()),
        (b"o".to_vec(), b"r".to_vec())
    );
    assert_eq!(names_in(&daemon.work), ["real.txt"]);
}

#[tokio::test]
async fn watches_follow_a_rename_and_report_a_delete() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    std::fs::create_dir(daemon.work.join("dir")).unwrap();
    std::fs::write(daemon.work.join("dir").join("inner.txt"), b"i").unwrap();
    std::fs::write(daemon.work.join("f.txt"), b"f").unwrap();
    let (file, dir, inner) = (at(&root, &["f.txt"]), at(&root, &["dir"]), at(&root, &["dir", "inner.txt"]));
    client.result("file.watch", json!({"locations": [file, dir, inner, root]})).await;
    let seen = client.stat(&file).await;
    let params = json!({"location": file, "to": at(&root, &["g.txt"]), "expectedRevision": seen["revision"]});
    succeeded(&client.op("file.rename", params).await);
    let changes = client
        .changes_until(|changes| {
            changes.iter().any(|c| c["kind"] == "renamed") && changes.iter().any(|c| c["kind"] == "childRenamed")
        })
        .await;
    let renamed = changes.iter().find(|c| c["kind"] == "renamed").unwrap();
    assert_eq!((&renamed["location"], &renamed["to"]), (&file, &at(&root, &["g.txt"])), "{changes:?}");
    assert_eq!(renamed["nativeId"], seen["nativeId"]);
    // A folder renamed: the folder and what it holds follow.
    succeeded(&client.op("file.rename", json!({"location": dir, "to": at(&root, &["dir2"])})).await);
    let changes = client.changes_until(|changes| changes.iter().filter(|c| c["kind"] == "renamed").count() == 2).await;
    let to = |location: &Value| changes.iter().find(|c| &c["location"] == location).map(|c| c["to"].clone());
    assert_eq!(to(&dir), Some(at(&root, &["dir2"])), "{changes:?}");
    assert_eq!(to(&inner), Some(at(&root, &["dir2", "inner.txt"])), "{changes:?}");
    // A file deleted outside the daemon is deleted, not followed.
    let moved = at(&root, &["g.txt"]);
    client.result("file.watch", json!({"locations": [moved]})).await;
    let seen = client.stat(&moved).await;
    succeeded(&client.op("file.delete", json!({"location": moved, "expectedRevision": seen["revision"]})).await);
    let changes = client
        .changes_until(|changes| changes.iter().any(|c| c["location"] == moved && c["kind"] != "childRemoved"))
        .await;
    let gone = changes.iter().find(|c| c["location"] == moved && c["kind"] != "childRemoved").unwrap();
    assert_eq!(gone["kind"], "deleted", "{changes:?}");
    assert_eq!(last(&moved), "g.txt");
}

/// The platform's own Trash, which CI's disposable runners provide; a
/// developer's machine runs it only with `SCRYNE_TEST_REAL_TRASH=1`.
#[tokio::test]
async fn the_real_trash_takes_a_deleted_file() {
    if std::env::var_os("SCRYNE_TEST_REAL_TRASH").is_none_or(|value| value != "1") {
        return;
    }
    let daemon = daemon();
    daemon.hooks.trash.lock().unwrap().0 = TrashMode::Real;
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let name = format!("scryne-trash-test-{}", new_id());
    std::fs::write(daemon.work.join(&name), b"to the trash").unwrap();
    let file = at(&root, &[&name]);
    let seen = client.stat(&file).await;
    let trashed = client.op("file.delete", json!({"location": file, "expectedRevision": seen["revision"]})).await;
    assert_eq!(succeeded(&trashed)["effect"], "trashed");
    assert_eq!(names_in(&daemon.work), Vec::<String>::new());
    in_real_trash(&name);
}

/// Finds `name` in the platform Trash and purges it.
#[cfg(not(target_os = "macos"))]
fn in_real_trash(name: &str) {
    let items: Vec<_> =
        trash::os_limited::list().unwrap().into_iter().filter(|item| item.name.to_string_lossy() == name).collect();
    assert_eq!(items.len(), 1, "{name} is in the Trash");
    trash::os_limited::purge_all(items).unwrap();
}

/// The macOS Trash may be unreadable without Full Disk Access; when it can
/// be read, the file is there and is removed.
#[cfg(target_os = "macos")]
fn in_real_trash(name: &str) {
    let trashed = PathBuf::from(std::env::var_os("HOME").unwrap()).join(".Trash").join(name);
    match std::fs::symlink_metadata(&trashed) {
        Ok(_) => std::fs::remove_file(&trashed).unwrap(),
        Err(error) => assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{name} is in the Trash"),
    }
}

// ----- folders anywhere on the host (021) ------------------------------------

/// The names a `host.listFolders` page lists.
fn folder_names(page: &Value) -> Vec<&str> {
    page["items"].as_array().unwrap().iter().map(|item| item["name"]["value"].as_str().unwrap()).collect()
}

/// Spec Folder completion 1: a folder outside every root lists its
/// subfolders, a page at a time with `total`, hidden ones flagged and a
/// link to a folder counted as one; files and dangling links never are,
/// and no root is registered.
#[tokio::test]
async fn host_list_folders_pages_subfolders_outside_the_roots_and_registers_nothing() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let outside = daemon.dir.join("outside");
    for name in ["beta", "alpha", ".config", "gamma"] {
        std::fs::create_dir_all(outside.join(name).join("inner")).unwrap();
    }
    std::fs::write(outside.join("notes.txt"), b"x").unwrap();
    std::fs::write(outside.join(".profile"), b"x").unwrap();
    #[cfg(unix)]
    {
        link(&outside.join("alpha"), &outside.join("linked"));
        link(&outside.join("gone"), &outside.join("dangling"));
        link(&outside.join("notes.txt"), &outside.join("to-a-file"));
    }
    let path = outside.to_str().unwrap();
    let first = client.result("host.listFolders", json!({"nativePath": path, "limit": 2})).await;
    assert_eq!(folder_names(&first), [".config", "alpha"]);
    assert_eq!((first["items"][0]["hidden"].clone(), first["items"][1]["hidden"].clone()), (json!(true), json!(false)));
    let all: &[&str] = if cfg!(unix) { &["beta", "gamma", "linked"] } else { &["beta", "gamma"] };
    assert_eq!(first["total"], 2 + all.len(), "every page says how many there are");
    let rest = client.result("host.listFolders", json!({"nativePath": path, "cursor": first["nextCursor"]})).await;
    assert_eq!(folder_names(&rest), all, "no file, and no link to one or to nothing");
    assert_eq!((rest["nextCursor"].clone(), rest["total"].clone()), (Value::Null, first["total"].clone()));

    // A changed folder is paged again from the start.
    std::fs::create_dir(outside.join("delta")).unwrap();
    let stale = client.error("host.listFolders", json!({"nativePath": path, "cursor": first["nextCursor"]})).await;
    assert_eq!(kind(&stale), "historyLost");

    assert_eq!(daemon.shared.state.rows("root"), [], "listing registers no root");
}

/// A file, and a missing path, are refused with their reasons; a relative
/// path is not a folder on the host.
#[tokio::test]
async fn host_list_folders_refuses_a_file_and_a_missing_path() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let file = daemon.dir.join("plain.txt");
    std::fs::write(&file, b"x").unwrap();
    let error = client.error("host.listFolders", json!({"nativePath": file.to_str().unwrap()})).await;
    assert_eq!((kind(&error), error["data"]["details"]["reason"].as_str()), ("notFound", Some("notAFolder")));
    for missing in [daemon.dir.join("absent"), file.join("below")] {
        let error = client.error("host.listFolders", json!({"nativePath": missing.to_str().unwrap()})).await;
        assert_eq!((kind(&error), error["data"]["details"]["reason"].as_str()), ("notFound", Some("missing")));
    }
    let relative = client.error("host.listFolders", json!({"nativePath": "work"})).await;
    assert_eq!(relative["code"], -32602);
    assert_eq!(daemon.shared.state.rows("root"), []);
}

/// On Unix, an unreadable folder is `permissionDenied`, and an unreadable
/// subfolder is left out. A user whose reads ignore modes (root) has
/// nothing to refuse, so the check is skipped for it.
#[cfg(unix)]
#[tokio::test]
async fn host_list_folders_refuses_an_unreadable_folder_and_leaves_out_unreadable_ones() {
    use std::os::unix::fs::PermissionsExt;
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let outer = daemon.dir.join("outer");
    let locked = outer.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::create_dir(outer.join("open")).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&locked).is_ok() {
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let error = client.error("host.listFolders", json!({"nativePath": locked.to_str().unwrap()})).await;
    let listed = client.result("host.listFolders", json!({"nativePath": outer.to_str().unwrap()})).await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(kind(&error), "permissionDenied", "{error}");
    assert_eq!(folder_names(&listed), ["open"]);
}

/// A leading `~` is the daemon user's home (here the test's own folder),
/// and listing it adds no root.
#[tokio::test]
async fn host_list_folders_expands_a_leading_tilde_to_the_home() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let home = daemon.dir.join("home");
    std::fs::create_dir_all(home.join("src").join("project")).unwrap();
    std::fs::create_dir(home.join("Documents")).unwrap();
    let at_home = client.result("host.listFolders", json!({"nativePath": "~"})).await;
    assert_eq!(folder_names(&at_home), ["Documents", "src"]);
    let below = client.result("host.listFolders", json!({"nativePath": "~/src"})).await;
    assert_eq!(folder_names(&below), ["project"]);
    let other = client.error("host.listFolders", json!({"nativePath": "~nobody/src"})).await;
    assert_eq!(other["code"], -32602, "another user's home is typed in full");
    assert_eq!(daemon.shared.state.rows("root"), [], "no root row is added");
}

// ----- scopes ----------------------------------------------------------------

#[tokio::test]
async fn a37_scopes_resolve_references_and_confine_reads_on_the_handle() {
    let daemon = daemon();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let docs = daemon.work.join("docs");
    std::fs::create_dir_all(docs.join("img")).unwrap();
    std::fs::write(docs.join("readme.md"), b"# Intro\n![a](img/a.png)").unwrap();
    std::fs::write(docs.join("img").join("a.png"), b"\x89PNG").unwrap();
    std::fs::write(docs.join("my file.md"), b"spaced").unwrap();
    std::fs::write(daemon.work.join("secret.md"), b"outside the docs").unwrap();
    let source = at(&root, &["docs", "readme.md"]);
    let directory = at(&root, &["docs"]);
    // The source must be inside the scope it opens.
    let outside =
        client.error("scope.open", json!({"source": at(&root, &["secret.md"]), "directory": directory})).await;
    assert_eq!(kind(&outside), "permissionDenied");
    let both = client.error("scope.open", json!({"source": source, "directory": directory, "projectId": "p1"})).await;
    assert_eq!(both["code"], -32602);
    let opened = client.result("scope.open", json!({"source": source, "directory": directory})).await;
    assert_eq!((opened["roots"].clone(), opened["expiresInMs"].clone()), (json!([directory]), json!(600_000)));
    let scope = opened["scopeId"].clone();
    let resolve =
        |reference: &str| json!({"scopeId": scope, "source": source, "reference": reference, "purpose": "asset"});
    let cases: [(&str, Value); 7] = [
        ("img/a.png", json!({"kind": "workspace", "file": at(&root, &["docs", "img", "a.png"]), "fragment": null})),
        (
            "./img/../my%20file.md#Intro",
            json!({"kind": "workspace", "file": at(&root, &["docs", "my file.md"]), "fragment": "Intro"}),
        ),
        (
            "/docs/img/a.png",
            json!({"kind": "workspace", "file": at(&root, &["docs", "img", "a.png"]), "fragment": null}),
        ),
        ("#top", json!({"kind": "fragment", "fragment": "top"})),
        ("", json!({"kind": "workspace", "file": source, "fragment": null})),
        ("https://example.com/x.png", json!({"kind": "external", "url": "https://example.com/x.png"})),
        ("HTTP://example.com/", json!({"kind": "external", "url": "HTTP://example.com/"})),
    ];
    for (reference, expected) in cases {
        assert_eq!(client.result("scope.resolve", resolve(reference)).await, expected, "{reference}");
    }
    let refused: [(&str, i64, &str); 8] = [
        ("../secret.md", -32013, "permissionDenied"),
        ("../../../../etc/passwd", -32013, "permissionDenied"),
        ("/secret.md", -32013, "permissionDenied"),
        ("img%2Fa.png", -32602, ""),
        ("a%00b", -32602, ""),
        ("%zz", -32602, ""),
        ("mailto:dev@example.com", -32012, "unsupported"),
        ("img/a.png?v=2", -32012, "unsupported"),
    ];
    for (reference, code, expected) in refused {
        let error = client.error("scope.resolve", resolve(reference)).await;
        assert_eq!((error["code"].as_i64(), kind(&error)), (Some(code), expected), "{reference}: {error}");
    }
    // Reads through the scope: inside works; a link escaping it is refused
    // on the opened handle, though its path string looks inside.
    let png = at(&root, &["docs", "img", "a.png"]);
    let revision = client.stat(&png).await["revision"].clone();
    let (_, bytes) = client.read_in(&png, &revision, 0, 4, Some(&scope)).await.unwrap();
    assert_eq!(bytes, b"\x89PNG");
    #[cfg(unix)]
    {
        link(&daemon.work.join("secret.md"), &docs.join("escape.md"));
        let escape = at(&root, &["docs", "escape.md"]);
        let error = client.error("scope.resolve", resolve("escape.md")).await;
        assert_eq!(kind(&error), "permissionDenied");
        let revision = client.stat(&escape).await["revision"].clone();
        let error = client.read_in(&escape, &revision, 0, 3, Some(&scope)).await.unwrap_err();
        assert_eq!(kind(&error), "permissionDenied", "checked on the handle: {error}");
        let (_, bytes) = client.read_in(&escape, &revision, 0, 3, None).await.unwrap();
        assert_eq!(bytes, b"out", "the developer's own read is not confined");
        // A link inside the scope that is retargeted outside after it
        // resolved: the next read is refused.
        link(&docs.join("img").join("a.png"), &docs.join("swap.png"));
        let swap = at(&root, &["docs", "swap.png"]);
        assert_eq!(client.result("scope.resolve", resolve("swap.png")).await["kind"], "workspace");
        std::fs::remove_file(docs.join("swap.png")).unwrap();
        link(&daemon.work.join("secret.md"), &docs.join("swap.png"));
        let revision = client.stat(&swap).await["revision"].clone();
        let error = client.read_in(&swap, &revision, 0, 3, Some(&scope)).await.unwrap_err();
        assert_eq!(kind(&error), "permissionDenied");
    }
    // A renamed source resolves from its new location.
    std::fs::create_dir(docs.join("moved")).unwrap();
    std::fs::rename(docs.join("readme.md"), docs.join("moved").join("readme.md")).unwrap();
    let moved = json!({"scopeId": scope, "source": at(&root, &["docs", "moved", "readme.md"]), "reference": "../img/a.png",
        "purpose": "asset"});
    assert_eq!(client.result("scope.resolve", moved).await["file"], png);
    // Another workspace's source is refused; a closed scope is gone, and
    // scopes are connection-local.
    let mut foreign = source.clone();
    foreign["workspaceId"] = json!("w2");
    let error = client
        .error("scope.resolve", json!({"scopeId": scope, "source": foreign, "reference": "a", "purpose": "asset"}))
        .await;
    assert_eq!(kind(&error), "permissionDenied");
    let mut other = connect(&daemon).await;
    let error = other.error("scope.resolve", resolve("img/a.png")).await;
    assert_eq!(kind(&error), "notFound");
    assert_eq!(client.result("scope.close", json!({"scopeId": scope})).await["closed"], true);
    let error = client.read_in(&png, &revision, 0, 4, Some(&scope)).await.unwrap_err();
    assert_eq!(kind(&error), "notFound");
}

#[tokio::test]
async fn a37_a_project_scope_covers_its_roots_and_scopes_are_bounded() {
    let daemon = daemon_at(fresh_dir(), &json!({"limits": {"scopesPerConnection": 2}}));
    let mut client = connect(&daemon).await;
    std::fs::create_dir_all(daemon.work.join("a")).unwrap();
    std::fs::create_dir_all(daemon.work.join("b")).unwrap();
    std::fs::write(daemon.work.join("a").join("x.md"), b"x").unwrap();
    std::fs::write(daemon.work.join("b").join("y.md"), b"y").unwrap();
    let a = client.root(&daemon.work.join("a")).await;
    let b = client.root(&daemon.work.join("b")).await;
    let items = json!([{"kind": "root", "rootId": a["rootId"]}, {"kind": "root", "rootId": b["rootId"]}]);
    let value = json!({"name": "p", "items": items, "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"});
    client.mutate("project.put", json!({"projectId": "p1", "expectedRevision": null, "value": value})).await;
    let project_id = json!("p1");
    let source = at(&a, &["x.md"]);
    let opened = client.result("scope.open", json!({"source": source, "projectId": project_id})).await;
    assert_eq!(opened["roots"], json!([a, b]));
    let y = at(&b, &["y.md"]);
    let revision = client.stat(&y).await["revision"].clone();
    let (_, bytes) = client.read_in(&y, &revision, 0, 1, Some(&opened["scopeId"])).await.unwrap();
    assert_eq!(bytes, b"y", "another root of the project");
    client.result("scope.open", json!({"source": source, "projectId": project_id})).await;
    let error = client.error("scope.open", json!({"source": source, "projectId": project_id})).await;
    assert_eq!(error["data"]["details"]["resource"], "scopesPerConnection");
}

#[tokio::test]
async fn a29_outcomes_and_recovery_survive_a_restart() {
    let dir = fresh_dir();
    let daemon = daemon_at(dir.clone(), &json!({}));
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    let path = daemon.work.join("lost.txt");
    std::fs::write(&path, b"base").unwrap();
    let file = at(&root, &["lost.txt"]);
    let seen = client.stat(&file).await;
    let saved = client.save(&file, Some(&seen["revision"]), b"saved").await;
    assert_eq!(saved["state"], "succeeded");
    let seen = client.stat(&file).await;
    let writer = path.clone();
    *daemon.hooks.after_publish.lock().unwrap() = Some(Box::new(move || std::fs::write(&writer, b"agent").unwrap()));
    let unknown = client.save(&file, Some(&seen["revision"]), b"mine").await;
    assert_eq!(unknown["state"], "unknown");
    // An upload in progress at the restart is gone with it.
    client.result("upload.open", json!({"purpose": "file", "length": "3", "sha256": ABC})).await;
    drop(client);
    let work = daemon.work.clone();
    std::mem::forget(daemon);
    let restarted = daemon_at(dir, &json!({}));
    let mut client = connect(&restarted).await;
    for (operation, state) in [(&saved, "succeeded"), (&unknown, "unknown")] {
        let found = client.result("operation.get", json!({"operationId": operation["operationId"]})).await;
        assert_eq!(found["operation"]["state"], state);
        let kept = client
            .result(
                "operation.recovery",
                json!({"operationId": operation["operationId"],
            "part": "submitted", "credit": "1048576"}),
            )
            .await;
        let stream = u32::try_from(kept["stream"]["stream"].as_u64().unwrap()).unwrap();
        while !client.finals.contains(&stream) {
            client.next_or_frame().await;
        }
        let bytes = client.streams.remove(&stream).unwrap();
        assert_eq!(Digest::of(&bytes), serde_json::from_value(kept["stream"]["sha256"].clone()).unwrap());
    }
    // The preimage of the unknown save holds the checked bytes.
    let kept = client
        .result(
            "operation.recovery",
            json!({"operationId": unknown["operationId"], "part": "preimage",
        "credit": "1048576"}),
        )
        .await;
    assert_eq!(kept["stream"]["length"], "5");
    assert_eq!(std::fs::read(work.join("lost.txt")).unwrap(), b"agent", "a matching hash would prove nothing anyway");
    assert_eq!(restarted.shared.files.uploads.staged(), 0);
    let never = client.result("operation.get", json!({"operationId": "opNever"})).await;
    assert_eq!(never["operation"], Value::Null, "unknown, not unexecuted");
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
