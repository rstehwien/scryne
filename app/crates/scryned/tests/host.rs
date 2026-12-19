//! `host.open` over the wire (spec 021, Host open): a file or folder of a
//! root opened with the host's default application or shown in its file
//! manager. Every daemon here opens through the test seam, which records
//! each request and opens nothing; the host's own opener runs only in
//! `the_real_opener_shows_and_opens_a_text_file`, when
//! `SCRYNE_TEST_REAL_OPENER=1` (CI sets it on its macOS and Windows
//! runners).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::{Id, Time, VERSION};
use scryned::credentials::Store;
use scryned::journal::{Bounds, Journal};
use scryned::opener::{NativeOpener, Opener, Recorder};
use scryned::ops::Operations;
use scryned::platform::{NativeDisk, NativeTerminals};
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

struct Daemon {
    shared: Arc<Shared>,
    secret: String,
    dir: PathBuf,
    /// `dir/work`, canonical: where roots are registered.
    work: PathBuf,
    /// The seam's record file.
    record: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A daemon in a fresh folder whose `host.open` goes to `opener`, given
/// the seam's record file.
fn daemon_with(opener: impl FnOnce(PathBuf) -> Arc<dyn Opener>) -> Daemon {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-host-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    scryned::platform::private_dir(&dir).unwrap();
    std::fs::create_dir_all(dir.join("work")).unwrap();
    let settings = Settings::parse(&to_toml(&json!({"profileDetection": {"enabled": false}}))).unwrap();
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
    let record = dir.join("opener.jsonl");
    let adapters = Adapters {
        spawner: Arc::new(NativeTerminals),
        disk: Arc::new(NativeDisk),
        version: VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
        own_path: std::env::var_os("PATH"),
        opener: opener(record.clone()),
        home: None,
        hidden_tools: Vec::new(),
    };
    let shared = Shared::with_adapters(id, limits, Vec::new(), store, ops, workspace, adapters);
    let work = std::fs::canonicalize(dir.join("work")).unwrap();
    Daemon { shared, secret, dir, work, record }
}

/// A daemon whose opener is the seam; `desktop: false` reports no desktop
/// session.
fn daemon(desktop: bool) -> Daemon {
    daemon_with(|file| Arc::new(Recorder { file, desktop }))
}

impl Daemon {
    /// The requests the seam recorded, in order.
    fn opened(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.record)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

type Ws = WebSocketStream<DuplexStream>;

struct Client {
    ws: Ws,
    next_id: u32,
}

async fn connect(daemon: &Daemon) -> Client {
    let (client, server_side) = tokio::io::duplex(1 << 20);
    tokio::spawn(server::upgrade(Arc::clone(&daemon.shared), server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let mut client = Client { ws, next_id: 0 };
    let init = client
        .call(
            "connection.initialize",
            json!({"version":{"major":0,"minor":4},"workspaceId":"w1","client":{"installationId":"i1",
                "instanceId":"r1","name":"test","version":"0","kind":"cli","profile":"light"},
                "auth":{"kind":"token","secret":daemon.secret}}),
        )
        .await;
    assert!(init.get("result").is_some(), "{init}");
    client.sync().await;
    client
}

impl Client {
    async fn call(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = format!("q{}", self.next_id);
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        self.ws.send(Message::Text(request.to_string().into())).await.unwrap();
        loop {
            let message = match self.ws.next().await {
                Some(Ok(Message::Text(text))) => serde_json::from_str::<Value>(text.as_str()).unwrap(),
                Some(Ok(Message::Close(frame))) => panic!("closed: {frame:?}"),
                Some(Ok(_)) => continue,
                other => panic!("transport ended: {other:?}"),
            };
            if message.get("method").is_none() {
                assert_eq!(message["id"], id.as_str(), "{message}");
                return message;
            }
        }
    }

    async fn result(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params).await;
        reply.get("result").cloned().unwrap_or_else(|| panic!("{method}: {reply}"))
    }

    async fn sync(&mut self) {
        let subscribed =
            self.result("state.subscribe", json!({"kinds": ["project", "root", "session", "attention"]})).await;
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

    /// A mutation as `operation`; the operation as it ended.
    async fn op_as(&mut self, method: &str, operation: &str, mut params: Value) -> Value {
        params["operationId"] = json!(operation);
        params["deadlineMs"] = json!(10_000);
        self.result(method, params).await["operation"].clone()
    }

    /// A mutation with a fresh operation ID; the operation as it ended.
    async fn op(&mut self, method: &str, params: Value) -> Value {
        self.op_as(method, new_id().as_str(), params).await
    }

    /// The root registered for `path`, as a location of its own.
    async fn root(&mut self, path: &Path) -> Value {
        let operation = self.op("root.add", json!({"nativePath": path.to_str().unwrap()})).await;
        assert_eq!(operation["state"], "succeeded", "{operation}");
        json!({"workspaceId": "w1", "rootId": operation["value"]["row"]["id"], "segments": []})
    }

    /// `host.open` of `location`.
    async fn open(&mut self, location: &Value, mode: &str, allow_executable: bool) -> Value {
        let params = json!({"location": location, "mode": mode, "allowExecutable": allow_executable});
        self.op("host.open", params).await
    }
}

/// `root` with `names` below it.
fn at(root: &Value, names: &[&str]) -> Value {
    let mut location = root.clone();
    location["segments"] = names.iter().map(|name| json!({"encoding": "utf8", "value": name})).collect();
    location
}

/// A failed operation's error kind and its `details.reason`.
fn refused(operation: &Value) -> (String, String) {
    assert_eq!(operation["state"], "failed", "{operation}");
    let data = &operation["error"]["data"];
    (data["kind"].as_str().unwrap().to_string(), data["details"]["reason"].as_str().unwrap_or_default().to_string())
}

/// A path as the seam records it: without Windows' `\\?\` prefix.
fn native(path: &Path) -> String {
    scryned::names::display(path)
}

/// A file the host would run: an execute bit on Unix, a `.bat` on Windows.
fn program(dir: &Path) -> PathBuf {
    let path = dir.join(if cfg!(windows) { "build.bat" } else { "build.sh" });
    std::fs::write(&path, "echo built\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

#[tokio::test]
async fn default_and_show_reach_the_opener_with_the_native_path() {
    let daemon = daemon(true);
    let mut client = connect(&daemon).await;
    std::fs::create_dir(daemon.work.join("docs")).unwrap();
    std::fs::write(daemon.work.join("docs").join("my notes.txt"), "notes").unwrap();
    let root = client.root(&daemon.work).await;

    let opened = client.open(&at(&root, &["docs", "my notes.txt"]), "default", false).await;
    assert_eq!(opened["state"], "succeeded", "{opened}");
    assert_eq!(opened["value"], json!({}));
    let shown = client.open(&at(&root, &["docs"]), "show", false).await;
    assert_eq!(shown["state"], "succeeded", "{shown}");
    let root_shown = client.open(&root, "show", false).await;
    assert_eq!(root_shown["state"], "succeeded", "{root_shown}");

    let file = native(&daemon.work.join("docs").join("my notes.txt"));
    let folder = native(&daemon.work.join("docs"));
    assert_eq!(
        daemon.opened(),
        [
            json!({"mode": "default", "path": file}),
            json!({"mode": "show", "path": folder}),
            json!({"mode": "show", "path": native(&daemon.work)}),
        ]
    );
}

#[tokio::test]
async fn an_executable_opens_only_when_allowed_and_show_never_asks() {
    let daemon = daemon(true);
    let mut client = connect(&daemon).await;
    let path = program(&daemon.work);
    let name = path.file_name().unwrap().to_str().unwrap().to_string();
    let root = client.root(&daemon.work).await;
    let location = at(&root, &[&name]);

    let asked = client.open(&location, "default", false).await;
    assert_eq!(refused(&asked), ("conflict".into(), "executable".into()));
    let message = asked["error"]["message"].as_str().unwrap();
    assert!(message.contains(&name) && message.contains("opening it may run it"), "{message}");
    assert_eq!(daemon.opened(), Vec::<Value>::new(), "nothing opened");

    let shown = client.open(&location, "show", false).await;
    assert_eq!(shown["state"], "succeeded", "{shown}");
    let allowed = client.open(&location, "default", true).await;
    assert_eq!(allowed["state"], "succeeded", "{allowed}");
    assert_eq!(
        daemon.opened(),
        [json!({"mode": "show", "path": native(&path)}), json!({"mode": "default", "path": native(&path)})]
    );
}

#[tokio::test]
async fn without_a_desktop_session_nothing_opens_and_no_desktop_is_the_reason() {
    let daemon = daemon(false);
    let mut client = connect(&daemon).await;
    std::fs::write(daemon.work.join("a.txt"), "a").unwrap();
    let root = client.root(&daemon.work).await;
    for mode in ["default", "show"] {
        let operation = client.open(&at(&root, &["a.txt"]), mode, false).await;
        assert_eq!(refused(&operation), ("unsupported".into(), "no-desktop".into()));
        assert!(operation["error"]["message"].as_str().unwrap().contains("no desktop session"), "{operation}");
    }
    // No desktop comes before the executable question.
    let path = program(&daemon.work);
    let name = path.file_name().unwrap().to_str().unwrap();
    let operation = client.open(&at(&root, &[name]), "default", false).await;
    assert_eq!(refused(&operation), ("unsupported".into(), "no-desktop".into()));
    assert_eq!(daemon.opened(), Vec::<Value>::new());
}

#[tokio::test]
async fn a_repeated_operation_opens_once_and_a_location_outside_the_roots_is_refused() {
    let daemon = daemon(true);
    let mut client = connect(&daemon).await;
    std::fs::create_dir(daemon.work.join("inside")).unwrap();
    std::fs::write(daemon.work.join("inside").join("a.txt"), "a").unwrap();
    std::fs::write(daemon.work.join("outside.txt"), "o").unwrap();
    let root = client.root(&daemon.work.join("inside")).await;

    let params = json!({"location": at(&root, &["a.txt"]), "mode": "default", "allowExecutable": false});
    let first = client.op_as("host.open", "repeated", params.clone()).await;
    let again = client.op_as("host.open", "repeated", params).await;
    assert_eq!(first["state"], "succeeded", "{first}");
    assert_eq!(again, first, "the stored outcome");
    assert_eq!(daemon.opened().len(), 1, "opened once");

    // Another workspace's location, an unknown root, a missing item.
    let mut elsewhere = at(&root, &["a.txt"]);
    elsewhere["workspaceId"] = json!("w2");
    assert_eq!(refused(&client.open(&elsewhere, "show", false).await).0, "notFound");
    let mut unknown = at(&root, &["a.txt"]);
    unknown["rootId"] = json!("r-none");
    assert_eq!(refused(&client.open(&unknown, "show", false).await).0, "notFound");
    assert_eq!(refused(&client.open(&at(&root, &["missing.txt"]), "show", false).await).0, "notFound");
    // A name that climbs out of the root.
    let climb = client.open(&at(&root, &["..", "outside.txt"]), "show", false).await;
    assert_eq!(climb["state"], "failed", "{climb}");
    #[cfg(unix)]
    {
        // A link inside the root that reaches outside it.
        std::os::unix::fs::symlink(daemon.work.join("outside.txt"), daemon.work.join("inside").join("out")).unwrap();
        let operation = client.open(&at(&root, &["out"]), "default", false).await;
        assert_eq!(refused(&operation).0, "unsupported");
        assert!(operation["error"]["message"].as_str().unwrap().contains("outside every registered root"));
    }
    assert_eq!(daemon.opened().len(), 1, "nothing outside the roots opened");
}

/// The host's own opener, only where CI sets `SCRYNE_TEST_REAL_OPENER=1`
/// (its macOS and Windows runners, whose windows nobody keeps): Show in
/// file manager, then Open of a `.txt` file, are accepted.
#[tokio::test]
async fn the_real_opener_shows_and_opens_a_text_file() {
    if std::env::var_os("SCRYNE_TEST_REAL_OPENER").is_none_or(|value| value != "1") {
        return;
    }
    let daemon = daemon_with(|_| Arc::new(NativeOpener));
    let mut client = connect(&daemon).await;
    std::fs::write(daemon.work.join("opened by scryned.txt"), "Opened by the scryned host.open test.\n").unwrap();
    let root = client.root(&daemon.work).await;
    let location = at(&root, &["opened by scryned.txt"]);
    let shown = client.open(&location, "show", false).await;
    assert_eq!(shown["state"], "succeeded", "{shown}");
    let opened = client.open(&location, "default", false).await;
    assert_eq!(opened["state"], "succeeded", "{opened}");
}
