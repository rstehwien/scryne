//! Git reads and search over the wire (Phase 11, A46): repository discovery
//! and rows, status pages, diffs, log and worktrees against throwaway
//! repositories; the name index; and text search jobs with their output
//! stream, its credit, cancellation, disconnection and large output.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::{Digest, Id, Time, VERSION};
use scryned::credentials::Store;
use scryned::journal::{Bounds, Journal};
use scryned::opener::Recorder;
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
const WINDOW: u64 = 1_048_576;
static DIRS: AtomicUsize = AtomicUsize::new(0);

// ----- repositories ------------------------------------------------------------

/// Runs `git` in `dir` as a developer would, with a fixed identity and no
/// user or system configuration.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join(".no-global-config"))
        .env("GIT_AUTHOR_NAME", "Ada")
        .env("GIT_AUTHOR_EMAIL", "ada@example.com")
        .env("GIT_COMMITTER_NAME", "Ada")
        .env("GIT_COMMITTER_EMAIL", "ada@example.com")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Whether `git` succeeded, for commands expected to fail.
fn git_ok(dir: &Path, args: &[&str]) -> bool {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(args).env("GIT_CONFIG_NOSYSTEM", "1");
    command.env("GIT_CONFIG_GLOBAL", dir.join(".no-global-config"));
    for (name, value) in [("GIT_AUTHOR_NAME", "Ada"), ("GIT_AUTHOR_EMAIL", "a@e"), ("GIT_COMMITTER_NAME", "Ada")] {
        command.env(name, value);
    }
    command.env("GIT_COMMITTER_EMAIL", "a@e").output().unwrap().status.success()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A repository at `dir` with one commit of `files`.
fn repository(dir: &Path, files: &[(&str, &str)]) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q"]);
    for (name, text) in files {
        write(&dir.join(name), text);
    }
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "first"]);
}

// ----- a daemon and a client -----------------------------------------------------

struct Daemon {
    shared: Arc<Shared>,
    secret: String,
    dir: PathBuf,
    work: PathBuf,
    git: tokio::task::JoinHandle<()>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.git.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn daemon(settings: &Value) -> Daemon {
    daemon_with(settings, std::env::var_os("PATH"))
}

/// A daemon whose own `PATH`, where it looks for Git last, is `own_path`.
fn daemon_with(settings: &Value, own_path: Option<std::ffi::OsString>) -> Daemon {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-git-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    scryned::platform::private_dir(&dir).unwrap();
    std::fs::create_dir_all(dir.join("work")).unwrap();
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
    let adapters = Adapters {
        spawner: Arc::new(NativeTerminals),
        disk: Arc::new(NativeDisk),
        version: VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
        own_path,
        opener: Arc::new(Recorder { file: std::env::temp_dir().join("scryned-unused-opener.jsonl"), desktop: false }),
        home: None,
        hidden_tools: Vec::new(),
    };
    let shared = Shared::with_adapters(id, limits, Vec::new(), store, ops, workspace, adapters);
    let task = scryned::git::start(&shared);
    let work = std::fs::canonicalize(dir.join("work")).unwrap();
    Daemon { shared, secret, dir, work, git: task }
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

const WAIT: Duration = Duration::from_secs(20);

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
    client.sync(&["project", "root", "session", "attention", "repository"]).await;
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
            if let Some(message) = self.one().await {
                return message;
            }
        }
    }

    /// One message: a text message's JSON, or `None` for anything else,
    /// such as a stream frame, which is kept.
    async fn one(&mut self) -> Option<Value> {
        let message = tokio::time::timeout(WAIT, self.ws.next()).await.expect("a message in time");
        match message {
            Some(Ok(Message::Text(text))) => return Some(self.text(text.as_str())),
            Some(Ok(Message::Binary(bytes))) => {
                let frame = Frame::decode(&bytes, 65_536).unwrap();
                assert!(self.announced.contains(&frame.stream), "data on stream {} before its response", frame.stream);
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
        None
    }

    /// Reads messages for `time`, keeping them.
    async fn idle(&mut self, time: Duration) {
        let until = tokio::time::Instant::now() + time;
        while let Ok(message) = tokio::time::timeout_at(until, self.one()).await {
            self.events.extend(message);
        }
    }

    async fn sync(&mut self, kinds: &[&str]) {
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

    /// A job or mutation's operation as its reply gives it.
    async fn start(&mut self, method: &str, mut params: Value) -> Value {
        params["operationId"] = json!(new_id());
        params["deadlineMs"] =
            json!(if method == "search.text" || method == "git.discover" { 600_000 } else { 10_000 });
        self.result(method, params).await["operation"].clone()
    }

    async fn mutate(&mut self, method: &str, params: Value) -> Value {
        let operation = self.start(method, params).await;
        assert_eq!(operation["state"], "succeeded", "{method}: {operation}");
        operation["value"].clone()
    }

    async fn root(&mut self, path: &Path) -> Value {
        let row = self.mutate("root.add", json!({"nativePath": path.to_str().unwrap()})).await;
        json!({"workspaceId": "w1", "rootId": row["row"]["id"], "segments": []})
    }

    /// The `event.operation` for `operation`.
    async fn outcome(&mut self, operation: &Value) -> Value {
        let id = operation["operationId"].clone();
        if let Some(at) = self
            .events
            .iter()
            .position(|e| e["method"] == "event.operation" && e["params"]["operation"]["operationId"] == id)
        {
            return self.events.remove(at)["params"]["operation"].clone();
        }
        loop {
            let message = self.next().await;
            if message["method"] == "event.operation" && message["params"]["operation"]["operationId"] == id {
                return message["params"]["operation"].clone();
            }
            self.events.push(message);
        }
    }

    /// The current repository rows, from the journal events seen so far
    /// and a fresh snapshot.
    async fn repositories(&mut self) -> Vec<Value> {
        let subscribed = self.result("state.subscribe", json!({"kinds": ["repository"]})).await;
        let page = self.result("state.page", json!({"snapshotId": subscribed["snapshotId"]})).await;
        self.result("state.close", json!({"subscriptionId": subscribed["subscriptionId"]})).await;
        page["rows"].as_array().unwrap().clone()
    }

    async fn root_row(&mut self, root: &Value) -> Value {
        let rows = self.result("state.subscribe", json!({"kinds": ["root"]})).await;
        let page = self.result("state.page", json!({"snapshotId": rows["snapshotId"]})).await;
        self.result("state.close", json!({"subscriptionId": rows["subscriptionId"]})).await;
        page["rows"].as_array().unwrap().iter().find(|row| row["id"] == root["rootId"]).unwrap().clone()
    }

    async fn repository(&mut self, top: &Path) -> Value {
        let name = top.file_name().unwrap().to_str().unwrap();
        for _ in 0..100 {
            let rows = self.repositories().await;
            if let Some(row) = rows.into_iter().find(|row| {
                row["value"]["location"]["segments"].as_array().unwrap().last().map(|name| name["value"].clone())
                    == Some(json!(name))
            }) {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("no repository row for {}", top.display());
    }

    /// The row of `id` once `ready` holds for it.
    async fn row_until(&mut self, id: &Value, ready: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..200 {
            if let Some(row) = self.repositories().await.into_iter().find(|row| row["id"] == *id)
                && ready(&row["value"])
            {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("repository {id} never got there");
    }

    /// Credits `stream` until its final frame and returns its bytes.
    async fn drain(&mut self, stream: u32) -> Vec<u8> {
        let mut credited = 0;
        loop {
            let have = u64::try_from(self.streams.get(&stream).map_or(0, Vec::len)).unwrap();
            if self.finals.contains(&stream) {
                return self.streams.remove(&stream).unwrap_or_default();
            }
            if have + WINDOW / 2 >= credited {
                credited = have + WINDOW;
                self.send("stream.credit", &json!({"stream": stream, "through": credited.to_string()})).await;
            }
            if let Some(message) = self.one().await {
                self.events.push(message);
            }
        }
    }

    /// A patch, checked against its descriptor and finished.
    async fn diff(&mut self, repository: &Value, path: &Value, target: Value) -> (Value, String) {
        let result = self.result("git.diff", json!({"repositoryId": repository, "path": path, "target": target})).await;
        let stream = u32::try_from(result["patch"]["stream"].as_u64().unwrap()).unwrap();
        let bytes = self.drain(stream).await;
        assert_eq!(json!(Digest::of(&bytes)), result["patch"]["sha256"]);
        assert_eq!(json!(bytes.len().to_string()), result["patch"]["length"]);
        self.result("stream.finish", json!({"stream": stream, "sha256": Digest::of(&bytes)})).await;
        (result, String::from_utf8(bytes).unwrap())
    }

    async fn search(&mut self, params: Value) -> (Value, Vec<Value>) {
        let operation = self.start("search.text", params).await;
        assert_eq!(operation["state"], "running", "{operation}");
        let stream = u32::try_from(operation["output"]["stream"].as_u64().unwrap()).unwrap();
        assert_eq!(operation["output"]["kind"], "job");
        assert_eq!(operation["output"]["length"], Value::Null);
        let bytes = self.drain(stream).await;
        let done = self.outcome(&operation).await;
        let hits = String::from_utf8(bytes).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        (done, hits)
    }
}

fn under(root: &Value, path: &str) -> Value {
    let mut location = root.clone();
    location["segments"] = path.split('/').map(|name| json!({"encoding": "utf8", "value": name})).collect();
    location
}

fn names(location: &Value) -> String {
    let parts: Vec<&str> =
        location["segments"].as_array().unwrap().iter().map(|name| name["value"].as_str().unwrap()).collect();
    parts.join("/")
}

// ----- discovery -------------------------------------------------------------------

#[tokio::test]
async fn discovery_walks_a_root_within_its_bounds_and_roots_know_their_repository() {
    let daemon = daemon(&json!({"discovery": {"depth": 3, "excludes": ["skip*"]}}));
    let work = daemon.work.clone();
    repository(&work.join("a"), &[("README", "a\n")]);
    repository(&work.join("b/c"), &[("x", "x\n")]);
    repository(&work.join("b/c/inner"), &[("y", "y\n")]);
    repository(&work.join("skipped/d"), &[("z", "z\n")]);
    repository(&work.join("deep/1/2/e"), &[("w", "w\n")]);
    std::fs::create_dir_all(work.join("a/sub")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(work.join("a"), work.join("link")).unwrap();
    let mut client = connect(&daemon).await;
    let root = client.root(&work).await;

    let found = client.mutate("git.discover", json!({"rootId": root["rootId"]})).await;
    assert_eq!(found, json!({"found": 2, "stoppedIn": null}), "a and b/c; not inside c, excluded, too deep or linked");
    let rows = client.repositories().await;
    let mut tops: Vec<String> = rows.iter().map(|row| names(&row["value"]["location"])).collect();
    tops.sort();
    assert_eq!(tops, ["a", "b/c"]);
    let a = client.repository(&work.join("a")).await;
    assert_eq!(a["value"]["head"], "main");
    assert_eq!(a["value"]["detached"], false);
    assert_eq!(a["value"]["localOnly"], true);
    assert_eq!(a["value"]["operation"], "none");
    assert_eq!(a["value"]["counts"], json!({"staged": 0, "unstaged": 0, "untracked": 0, "conflicts": 0}));

    // A root inside a repository belongs to it; a root that is one names
    // the repository at its top.
    let inner = client.root(&work.join("a/sub")).await;
    client.mutate("git.discover", json!({"rootId": inner["rootId"]})).await;
    assert_eq!(client.root_row(&inner).await["value"]["repositoryId"], a["id"]);
    let top = client.root(&work.join("b/c")).await;
    client.mutate("git.discover", json!({"rootId": top["rootId"]})).await;
    let own = client.root_row(&top).await["value"]["repositoryId"].clone();
    let rows = client.repositories().await;
    let row = rows.iter().find(|row| row["id"] == own).expect("the root's repository has a row");
    assert_eq!(row["value"]["location"], top);

    // A budget of two directories stops in the next one.
    drop(client);
    let small = self::daemon(&json!({"discovery": {"directories": 2}}));
    repository(&small.work.join("a"), &[("f", "f\n")]);
    std::fs::create_dir_all(small.work.join("b")).unwrap();
    std::fs::create_dir_all(small.work.join("c")).unwrap();
    let mut client = connect(&small).await;
    let root = client.root(&small.work).await;
    let found = client.mutate("git.discover", json!({"rootId": root["rootId"]})).await;
    assert_eq!(found["found"], 1);
    assert_eq!(names(&found["stoppedIn"]), "b");

    // Removing the root removes its repositories.
    let roots = client.result("state.subscribe", json!({"kinds": ["root"]})).await;
    let page = client.result("state.page", json!({"snapshotId": roots["snapshotId"]})).await;
    let revision = page["rows"][0]["revision"].clone();
    client.mutate("root.remove", json!({"rootId": root["rootId"], "expectedRevision": revision})).await;
    assert_eq!(client.repositories().await, Vec::<Value>::new());
    let missing = client.error("git.status", json!({"repositoryId": "gnone"})).await;
    assert_eq!(missing["data"]["kind"], "notFound");
}

#[tokio::test]
async fn an_observation_running_across_root_removal_does_not_bring_its_row_back() {
    let daemon = daemon(&json!({}));
    repository(&daemon.work.join("a"), &[("f", "f\n")]);
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    client.mutate("git.discover", json!({"rootId": root["rootId"]})).await;
    let id = client.repository(&daemon.work.join("a")).await["id"].clone();
    let revision = client.root_row(&root).await["revision"].clone();

    // The root goes while an observation of its repository is under way:
    // the observation took the repository before `root.remove` forgot it.
    let shared = &daemon.shared;
    let params = serde_json::from_value(json!({"operationId": "opGone", "deadlineMs": 1000,
        "rootId": root["rootId"], "expectedRevision": revision}))
    .unwrap();
    shared.workspace.root_remove(&shared.state, &params, T0).unwrap();
    assert_eq!(client.repositories().await, Vec::<Value>::new());
    let id = Id::new(id.as_str().unwrap()).unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let program = scryned::git::program(shared).await.unwrap();
    let observed = scryned::git::observe(shared, &id, &program.path, deadline).await;
    assert_eq!(observed.unwrap_err().kind(), Some(scryne_protocol::rpc::ErrorKind::NotFound));
    assert_eq!(client.repositories().await, Vec::<Value>::new(), "the row stays removed");
    assert!(shared.git.place(&id).is_err(), "and the repository is forgotten, so polling never brings it back");
}

/// A change reported while `git status` runs may come too late for that
/// run to see: the repository is still due once it ends.
#[cfg(unix)]
#[tokio::test]
async fn a_change_during_an_observation_is_observed_after_it() {
    // A Git that has its answer, then holds it back while `hold` exists.
    let tools = std::env::temp_dir().join(format!("scryned-slow-git-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tools);
    std::fs::create_dir_all(&tools).unwrap();
    let (slow, hold, asked) = (tools.join("git"), tools.join("hold"), tools.join("asked"));
    let script = format!(
        "#!/bin/sh\ncase \" $* \" in *\" status \"*)\n  out=$(mktemp '{0}/out.XXXXXX')\n  git \"$@\" > \"$out\"\n  \
         if [ -e '{0}/hold' ]; then touch '{0}/asked'; fi\n  while [ -e '{0}/hold' ]; do sleep 0.02; done\n  \
         cat \"$out\";;\n*) exec git \"$@\";;\nesac\n",
        tools.display()
    );
    // Written by a child, so that no other test's child holds it open for
    // writing when it is run.
    let write_it = "printf %s \"$1\" > \"$0\" && chmod 755 \"$0\"";
    assert!(Command::new("sh").args(["-c", write_it]).arg(&slow).arg(&script).status().unwrap().success());

    let daemon = daemon(&json!({"git": {"path": slow}}));
    let top = daemon.work.join("a");
    repository(&top, &[("f", "f\n")]);
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    client.mutate("git.discover", json!({"rootId": root["rootId"]})).await;
    let id = client.repository(&top).await["id"].clone();

    write(&hold, "");
    let by = tokio::time::Instant::now() + Duration::from_secs(10);
    while !asked.exists() {
        assert!(tokio::time::Instant::now() < by, "the held Git never ran");
        daemon.shared.git.touched(&top);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    // Only the daemon is told: nothing under `.git` changes.
    write(&top.join("new"), "new\n");
    daemon.shared.git.touched(&top.join("new"));
    std::fs::remove_file(&hold).unwrap();
    client.row_until(&id, |value| value["counts"]["untracked"] == 1).await;
    std::fs::remove_dir_all(&tools).unwrap();
}

// ----- status ------------------------------------------------------------------------

#[tokio::test]
async fn status_pages_filters_and_rows_follow_the_work_tree() {
    let daemon = daemon(&json!({"limits": {"gitStatusEntries": 5}}));
    let repo = daemon.work.join("r");
    repository(&repo, &[("keep", "1\n"), ("edit", "1\n"), ("gone", "1\n"), ("old name", "same\n")]);
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    client.mutate("git.discover", json!({"rootId": root["rootId"]})).await;
    let row = client.repository(&repo).await;
    let id = row["id"].clone();

    write(&repo.join("edit"), "2\n");
    git(&repo, &["add", "edit"]);
    write(&repo.join("edit"), "3\n");
    std::fs::remove_file(repo.join("gone")).unwrap();
    git(&repo, &["mv", "old name", "new name"]);
    write(&repo.join("loose"), "?\n");
    let status = client.result("git.status", json!({"repositoryId": id, "limit": 2})).await;
    assert_eq!(status["items"].as_array().unwrap().len(), 2);
    let rest = client.result("git.status", json!({"repositoryId": id, "cursor": status["nextCursor"]})).await;
    let mut items: Vec<Value> = status["items"].as_array().unwrap().clone();
    items.extend(rest["items"].as_array().unwrap().iter().cloned());
    let by_path: HashMap<String, Value> = items.iter().map(|item| (names(&item["path"]), item.clone())).collect();
    assert_eq!(by_path.len(), 4, "{items:?}");
    assert_eq!(
        (&by_path["r/edit"]["status"], &by_path["r/edit"]["staged"], &by_path["r/edit"]["unstaged"]),
        (&json!("modified"), &json!(true), &json!(true))
    );
    assert_eq!(by_path["r/gone"]["status"], "deleted");
    assert_eq!(by_path["r/new name"]["status"], "renamed");
    assert_eq!(names(&by_path["r/new name"]["from"]), "r/old name");
    assert_eq!(by_path["r/loose"]["status"], "untracked");
    let row = client.row_until(&id, |value| value["counts"]["untracked"] == 1).await;
    assert_eq!(row["value"]["counts"], json!({"staged": 2, "unstaged": 2, "untracked": 1, "conflicts": 0}));
    assert_eq!(row["value"]["truncated"], false);

    let staged = client.result("git.status", json!({"repositoryId": id, "filter": "staged"})).await;
    let mut paths: Vec<String> = staged["items"].as_array().unwrap().iter().map(|item| names(&item["path"])).collect();
    paths.sort();
    assert_eq!(paths, ["r/edit", "r/new name"]);

    // A page after the observation changed is refused, never mixed.
    let first = client.result("git.status", json!({"repositoryId": id, "limit": 1})).await;
    write(&repo.join("another"), "?\n");
    client.result("git.status", json!({"repositoryId": id})).await;
    let lost = client.error("git.status", json!({"repositoryId": id, "cursor": first["nextCursor"]})).await;
    assert_eq!(lost["data"]["kind"], "historyLost");

    // Past gitStatusEntries the row says it is truncated.
    for n in 0..4 {
        write(&repo.join(format!("more{n}")), "?\n");
    }
    client.result("git.refresh", json!({"repositoryId": id})).await;
    let row = client.row_until(&id, |value| value["truncated"] == true).await;
    assert_eq!(client.result("git.status", json!({"repositoryId": id})).await["items"].as_array().unwrap().len(), 5);
    assert!(row["value"]["counts"]["untracked"].as_u64().unwrap() <= 5);

    // A commit moves HEAD; polling the Git directory notices without a
    // refresh.
    for n in 0..4 {
        std::fs::remove_file(repo.join(format!("more{n}"))).unwrap();
    }
    std::fs::remove_file(repo.join("another")).unwrap();
    std::fs::remove_file(repo.join("loose")).unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "second"]);
    let row = client.row_until(&id, |value| value["counts"]["staged"] == 0 && value["counts"]["unstaged"] == 0).await;
    assert_eq!(row["value"]["truncated"], false);

    // A conflicted merge is an operation with conflicts.
    git(&repo, &["checkout", "-q", "-b", "topic"]);
    write(&repo.join("keep"), "topic\n");
    git(&repo, &["commit", "-q", "-am", "topic"]);
    git(&repo, &["checkout", "-q", "main"]);
    write(&repo.join("keep"), "main\n");
    git(&repo, &["commit", "-q", "-am", "main"]);
    assert!(!git_ok(&repo, &["merge", "-q", "topic"]), "the merge conflicts");
    let row = client.row_until(&id, |value| value["operation"] == "merge").await;
    assert_eq!(row["value"]["counts"]["conflicts"], 1);
    let conflicts = client.result("git.status", json!({"repositoryId": id, "filter": "conflicts"})).await;
    assert_eq!(names(&conflicts["items"][0]["path"]), "r/keep");
    assert_eq!(conflicts["items"][0]["status"], "conflict");
}

// ----- diff --------------------------------------------------------------------------

#[tokio::test]
async fn diffs_against_head_index_worktree_and_a_range_with_large_patches_in_credit() {
    let daemon = daemon(&json!({}));
    let repo = daemon.work.join("r");
    let big: String = (0..60_000).map(|n| ["line ", &n.to_string(), " of a long file\n"].concat()).collect();
    repository(
        &repo,
        &[("file", "one\n"), ("gone", "bye\n"), ("from", "moving\n"), ("big", &big), (".gitignore", "*.log\n")],
    );
    write(&repo.join("file"), "two\n");
    git(&repo, &["commit", "-q", "-am", "second"]);
    write(&repo.join("file"), "three\n");
    git(&repo, &["add", "file"]);
    write(&repo.join("file"), "four\n");
    git(&repo, &["rm", "-q", "gone"]);
    git(&repo, &["mv", "from", "to"]);
    std::fs::write(repo.join("blob"), [0_u8, 1, 2, 3]).unwrap();
    git(&repo, &["add", "blob"]);
    write(&repo.join("new"), "fresh\n");
    write(&repo.join("debug.log"), "noise\n");
    write(&repo.join("big"), &big.replace("line 1 ", "LINE 1 ").replace("line 39999", "LINE 39999"));
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    client.mutate("git.discover", json!({"rootId": root["rootId"]})).await;
    let id = client.repository(&repo).await["id"].clone();
    client.result("git.status", json!({"repositoryId": id})).await;
    let at = |path: &str| under(&root, &format!("r/{path}"));

    let (_, head) = client.diff(&id, &at("file"), json!("head")).await;
    assert!(head.contains("-two\n+four\n"), "{head}");
    let (_, index) = client.diff(&id, &at("file"), json!("index")).await;
    assert!(index.contains("-two\n+three\n"), "{index}");
    let (_, worktree) = client.diff(&id, &at("file"), json!("worktree")).await;
    assert!(worktree.contains("-three\n+four\n"), "{worktree}");
    let range = json!({"range": {"from": "HEAD~1", "to": "HEAD"}});
    let (_, ranged) = client.diff(&id, &at("file"), range).await;
    assert!(ranged.contains("-one\n+two\n"), "{ranged}");
    let (_, deleted) = client.diff(&id, &at("gone"), json!("head")).await;
    assert!(deleted.contains("deleted file mode") && deleted.contains("-bye"), "{deleted}");
    let (_, renamed) = client.diff(&id, &at("to"), json!("index")).await;
    assert!(renamed.contains("rename from from") && renamed.contains("rename to to"), "{renamed}");
    let (result, _) = client.diff(&id, &at("blob"), json!("index")).await;
    assert_eq!(result["binary"], true);
    let (result, untracked) = client.diff(&id, &at("new"), json!("head")).await;
    assert_eq!((&result["untracked"], &result["ignored"]), (&json!(true), &json!(false)));
    assert!(untracked.contains("+fresh"), "{untracked}");
    let (result, _) = client.diff(&id, &at("debug.log"), json!("worktree")).await;
    assert_eq!((&result["untracked"], &result["ignored"]), (&json!(true), &json!(true)));

    // Whole-file context by default: a patch larger than the window comes
    // in credit; with three lines of context it is small.
    let (result, whole) = client.diff(&id, &at("big"), json!("worktree")).await;
    let length: u64 = result["patch"]["length"].as_str().unwrap().parse().unwrap();
    assert!(length > WINDOW, "{length}");
    assert!(whole.contains("+LINE 1 of") && whole.contains("+LINE 39999"));
    let narrow = client
        .result("git.diff", json!({"repositoryId": id, "path": at("big"), "target": "worktree", "context": 3}))
        .await;
    let narrow: u64 = narrow["patch"]["length"].as_str().unwrap().parse().unwrap();
    assert!(narrow < 2000, "{narrow}");

    let outside = client
        .error("git.diff", json!({"repositoryId": id, "path": under(&root, "elsewhere"), "target": "head"}))
        .await;
    assert_eq!(outside["code"], -32602);
    let option = json!({"range": {"from": "--output=/tmp/x", "to": "HEAD"}});
    let refused = client.error("git.diff", json!({"repositoryId": id, "path": at("file"), "target": option})).await;
    assert_eq!(refused["code"], -32602);
}

// ----- log and worktrees -------------------------------------------------------------

#[tokio::test]
async fn log_pages_ranges_paths_and_worktrees() {
    let daemon = daemon(&json!({}));
    let repo = daemon.work.join("r");
    repository(&repo, &[("a", "1\n"), ("b", "1\n")]);
    for n in 2..=4 {
        write(&repo.join(if n % 2 == 0 { "b" } else { "a" }), &format!("{n}\n"));
        git(&repo, &["commit", "-q", "-am", &format!("commit {n}")]);
    }
    git(&repo, &["worktree", "add", "-q", "-b", "side", "../side"]);
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon.work).await;
    client.mutate("git.discover", json!({"rootId": root["rootId"]})).await;
    let id = client.repository(&repo).await["id"].clone();

    let first = client.result("git.log", json!({"repositoryId": id, "limit": 3})).await;
    let subjects: Vec<&str> =
        first["items"].as_array().unwrap().iter().map(|c| c["subject"].as_str().unwrap()).collect();
    assert_eq!(subjects, ["commit 4", "commit 3", "commit 2"]);
    let commit = &first["items"][0];
    assert_eq!(commit["author"], "Ada <ada@example.com>");
    assert_eq!(commit["parents"].as_array().unwrap().len(), 1);
    assert!(Time::parse(commit["date"].as_str().unwrap()).is_some());
    let rest = client.result("git.log", json!({"repositoryId": id, "limit": 3, "cursor": first["nextCursor"]})).await;
    assert_eq!(rest["items"][0]["subject"], "first");
    assert_eq!(rest["nextCursor"], Value::Null);

    let unpushed = client.result("git.log", json!({"repositoryId": id, "range": "HEAD --not --remotes"})).await;
    assert_eq!(unpushed["items"].as_array().unwrap().len(), 4, "no remotes: every commit is unpushed");
    let only_b = client.result("git.log", json!({"repositoryId": id, "path": under(&root, "r/b")})).await;
    let subjects: Vec<&str> =
        only_b["items"].as_array().unwrap().iter().map(|c| c["subject"].as_str().unwrap()).collect();
    assert_eq!(subjects, ["commit 4", "commit 2", "first"]);
    let refused = client.error("git.log", json!({"repositoryId": id, "range": "HEAD --output=x"})).await;
    assert_eq!(refused["code"], -32602);

    // A cursor this daemon never gave is refused, however far it points.
    let snapshot = first["nextCursor"].as_str().unwrap().rsplit_once('-').unwrap().0;
    for offset in ["5", "3000000000", "18446744073709551615"] {
        let params = json!({"repositoryId": id, "limit": 3, "cursor": format!("{snapshot}-{offset}")});
        let lost = client.error("git.log", params).await;
        assert_eq!(lost["data"]["kind"], "historyLost", "{offset}: {lost}");
    }

    // A new commit between pages makes the cursor stale.
    let page = client.result("git.log", json!({"repositoryId": id, "limit": 1})).await;
    write(&repo.join("a"), "5\n");
    git(&repo, &["commit", "-q", "-am", "commit 5"]);
    let lost = client.error("git.log", json!({"repositoryId": id, "limit": 1, "cursor": page["nextCursor"]})).await;
    assert_eq!(lost["data"]["kind"], "historyLost");

    let worktrees = client.result("git.worktrees", json!({"repositoryId": id})).await;
    let worktrees = worktrees["worktrees"].as_array().unwrap();
    assert_eq!(worktrees.len(), 2, "{worktrees:?}");
    assert_eq!((names(&worktrees[0]["location"]), &worktrees[0]["branch"]), ("r".to_string(), &json!("main")));
    assert_eq!((names(&worktrees[1]["location"]), &worktrees[1]["branch"]), ("side".to_string(), &json!("side")));
    assert_eq!(worktrees[1]["bare"], false);
}

// ----- name search --------------------------------------------------------------------

#[tokio::test]
async fn name_search_ranks_follows_ignore_rules_and_refuses_an_unindexed_root() {
    let daemon = daemon(&json!({"limits": {"searchNamesIndexEntries": 6}}));
    let work = daemon.work.clone();
    repository(&work, &[(".gitignore", "target/\n"), ("src/main.rs", ""), ("src/lib.rs", ""), ("docs/domain.md", "")]);
    write(&work.join("target/main.rs"), "");
    write(&work.join(".github/ci.yml"), "");
    let mut client = connect(&daemon).await;
    let root = client.root(&work).await;
    let hits = client.result("search.names", json!({"query": "main"})).await;
    let files: Vec<String> = hits["items"].as_array().unwrap().iter().map(|hit| names(&hit["file"])).collect();
    assert_eq!(files, ["src/main.rs", "docs/domain.md"], "ignored target/ is not indexed");
    assert_eq!(hits["truncated"], false);
    let one = client.result("search.names", json!({"query": "main", "limit": 1, "rootIds": [root["rootId"]]})).await;
    assert_eq!(one["truncated"], true);
    assert_eq!(one["items"].as_array().unwrap().len(), 1);
    let hidden = client.result("search.names", json!({"query": "ci.yml"})).await;
    assert_eq!(names(&hidden["items"][0]["file"]), ".github/ci.yml", "hidden files are indexed; .git is not");

    // A second root that does not fit is refused, not searched in part.
    let other = daemon.dir.join("other");
    for n in 0..4 {
        write(&other.join(format!("file{n}")), "");
    }
    let other = client.root(&std::fs::canonicalize(other).unwrap()).await;
    let refused = client.error("search.names", json!({"query": "file"})).await;
    assert_eq!(refused["data"]["kind"], "limit");
    assert_eq!(refused["data"]["details"]["resource"], "searchNamesIndexEntries");
    assert_eq!(refused["data"]["details"]["rootIds"], json!([other["rootId"]]));
    let alone = client.result("search.names", json!({"query": "main", "rootIds": [root["rootId"]]})).await;
    assert_eq!(alone["items"].as_array().unwrap().len(), 2);
}

/// A removed root's files no longer count against the index limit.
#[tokio::test]
async fn removing_a_root_frees_its_share_of_the_name_index() {
    let daemon = daemon(&json!({"limits": {"searchNamesIndexEntries": 5}}));
    let (one, two) = (daemon.work.join("one"), daemon.work.join("two"));
    for n in 0..4 {
        write(&one.join(format!("file{n}")), "");
        write(&two.join(format!("file{n}")), "");
    }
    let mut client = connect(&daemon).await;
    let first = client.root(&one).await;
    assert_eq!(client.result("search.names", json!({"query": "file"})).await["items"].as_array().unwrap().len(), 4);
    let revision = client.root_row(&first).await["revision"].clone();
    client.mutate("root.remove", json!({"rootId": first["rootId"], "expectedRevision": revision})).await;
    client.root(&two).await;
    let found = client.result("search.names", json!({"query": "file"})).await;
    assert_eq!(found["items"].as_array().unwrap().len(), 4, "the second root has the whole limit");
}

/// 018 Phase 06 (017 Phase 14's finding): a file the daemon itself makes,
/// renames, copies or deletes under a root is found, or no longer found, by
/// the next name search, though the root's index is younger than
/// `INDEX_AGE`.
#[tokio::test]
async fn name_search_sees_the_daemons_own_file_changes_at_once() {
    let daemon = daemon(&json!({}));
    let work = daemon.work.clone();
    repository(&work, &[("src/main.rs", ""), ("src/lib.rs", "")]);
    let mut client = connect(&daemon).await;
    let root = client.root(&work).await;
    let found = |hits: &Value| -> Vec<String> {
        hits["items"].as_array().unwrap().iter().map(|hit| names(&hit["file"])).collect()
    };
    let main = json!({"query": "main.rs"});
    assert_eq!(found(&client.result("search.names", main.clone()).await), ["src/main.rs"]);
    client.mutate("file.rename", json!({"location": under(&root, "src"), "to": under(&root, "lib")})).await;
    assert_eq!(found(&client.result("search.names", main.clone()).await), ["lib/main.rs"]);
    client.mutate("file.copy", json!({"location": under(&root, "lib"), "to": under(&root, "app")})).await;
    let mut both = found(&client.result("search.names", main.clone()).await);
    both.sort();
    assert_eq!(both, ["app/main.rs", "lib/main.rs"]);
    client.mutate("file.delete", json!({"location": under(&root, "lib"), "permanent": true})).await;
    assert_eq!(found(&client.result("search.names", main).await), ["app/main.rs"]);
}

/// `file.list` (018, questions 03 1–2): each entry says whether the rules
/// the name index walks with leave it out, an entry inside an ignored
/// folder included and `.git` never, and every page says how many entries
/// the folder holds.
#[tokio::test]
async fn file_list_says_which_entries_are_ignored_and_how_many_a_folder_holds() {
    let daemon = daemon(&json!({}));
    let work = daemon.work.clone();
    repository(&work, &[(".gitignore", "target/\n*.log\n"), ("src/main.rs", ""), ("README.md", "")]);
    write(&work.join("target/debug/app"), "");
    write(&work.join("build.log"), "");
    write(&work.join(".env"), "");
    let mut client = connect(&daemon).await;
    let root = client.root(&work).await;
    let flags = |page: &Value| -> Vec<(String, bool)> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| (item["name"]["value"].as_str().unwrap().to_string(), item["ignored"].as_bool().unwrap()))
            .collect()
    };
    let first = client.result("file.list", json!({"location": root, "limit": 4})).await;
    assert_eq!(first["total"], 7, "{first}");
    let rest = client.result("file.list", json!({"location": root, "cursor": first["nextCursor"]})).await;
    assert_eq!(rest["total"], 7, "every page counts the folder");
    let mut all = flags(&first);
    all.extend(flags(&rest));
    let expected = [
        (".env", false),
        (".git", false),
        (".gitignore", false),
        ("README.md", false),
        ("build.log", true),
        ("src", false),
        ("target", true),
    ];
    assert_eq!(all, expected.map(|(name, ignored)| (name.to_string(), ignored)));
    let inside = client.result("file.list", json!({"location": under(&root, "target/debug")})).await;
    assert_eq!(flags(&inside), [("app".to_string(), true)], "inside an ignored folder");
    assert_eq!(inside["total"], 1);
    let src = client.result("file.list", json!({"location": under(&root, "src")})).await;
    assert_eq!(flags(&src), [("main.rs".to_string(), false)]);
}

// ----- text search --------------------------------------------------------------------

#[tokio::test]
async fn text_search_streams_hits_with_globs_and_ends_partial_at_its_cap() {
    let daemon = daemon(&json!({"limits": {"searchResults": 50}}));
    let work = daemon.work.clone();
    repository(&work, &[(".gitignore", "*.log\n")]);
    write(&work.join("src/a.rs"), "fn main() {\n    let Needle = 1;\n}\n");
    write(&work.join("src/b.txt"), "needle in a text file\r\nno match\n");
    write(&work.join("skip.log"), "needle ignored\n");
    std::fs::write(work.join("blob.bin"), b"needle\0binary").unwrap();
    let mut client = connect(&daemon).await;
    client.root(&work).await;

    let (done, hits) = client.search(json!({"query": "needle", "regex": false, "caseSensitive": false})).await;
    assert_eq!((&done["state"], &done["disposition"]), (&json!("succeeded"), &json!("committed")), "{done}");
    assert_eq!(done["value"]["results"], 2);
    let mut found: Vec<(String, u64, u64, String)> = hits
        .iter()
        .map(|hit| {
            let text = hit["text"].as_str().unwrap().to_string();
            (names(&hit["file"]), hit["line"].as_u64().unwrap(), hit["column"].as_u64().unwrap(), text)
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            ("src/a.rs".to_string(), 2, 9, "    let Needle = 1;".to_string()),
            ("src/b.txt".to_string(), 1, 1, "needle in a text file".to_string())
        ]
    );

    let (_, hits) = client.search(json!({"query": "Needle", "regex": false, "caseSensitive": true})).await;
    assert_eq!(hits.len(), 1);
    let (_, hits) = client
        .search(json!({"query": "n[e]+dle", "regex": true, "caseSensitive": false,
        "includeGlobs": ["*.txt"]}))
        .await;
    assert_eq!(names(&hits[0]["file"]), "src/b.txt");
    assert_eq!(hits.len(), 1);
    let (_, hits) = client
        .search(json!({"query": "needle", "regex": false, "caseSensitive": false,
        "excludeGlobs": ["src/*.txt"]}))
        .await;
    assert_eq!(hits.len(), 1);

    for n in 0..10 {
        write(&work.join(format!("many/{n}")), "needle\nneedle\n");
    }
    let (done, hits) = client
        .search(json!({"query": "needle", "regex": false, "caseSensitive": false,
        "maxResults": 5}))
        .await;
    assert_eq!((&done["state"], &done["disposition"]), (&json!("succeeded"), &json!("partial")), "{done}");
    assert_eq!((hits.len(), &done["value"]["results"]), (5, &json!(5)));

    // Admission errors, with no record: over the daemon's bound, a bad
    // pattern.
    let id = new_id();
    let refused = client
        .error(
            "search.text",
            json!({"operationId": id, "deadlineMs": 1000, "query": "x", "regex": false,
            "caseSensitive": false, "maxResults": 51}),
        )
        .await;
    assert_eq!(
        (&refused["data"]["kind"], &refused["data"]["details"]["resource"]),
        (&json!("limit"), &json!("searchResults"))
    );
    assert_eq!(client.result("operation.get", json!({"operationId": id})).await["operation"], Value::Null);
    let refused = client
        .error(
            "search.text",
            json!({"operationId": new_id(), "deadlineMs": 1000, "query": "(", "regex": true,
            "caseSensitive": false}),
        )
        .await;
    assert_eq!(refused["code"], -32602);
}

/// A repository of `files` files of `lines` matching lines each.
fn haystack(work: &Path, files: usize, lines: usize) {
    let line = format!("needle {}\n", "x".repeat(200));
    for n in 0..files {
        write(&work.join(format!("hay/{n:03}")), &line.repeat(lines));
    }
}

#[tokio::test]
async fn text_search_output_waits_for_credit_and_arrives_whole() {
    let daemon = daemon(&json!({}));
    haystack(&daemon.work, 90, 100);
    let mut client = connect(&daemon).await;
    client.root(&daemon.work).await;
    let operation =
        client.start("search.text", json!({"query": "needle", "regex": false, "caseSensitive": true})).await;
    let stream = u32::try_from(operation["output"]["stream"].as_u64().unwrap()).unwrap();

    // Without credit nothing arrives and the search waits, holding no more
    // than its window.
    client.idle(Duration::from_millis(500)).await;
    assert!(!client.streams.contains_key(&stream));
    let now = client.result("operation.get", json!({"operationId": operation["operationId"]})).await;
    assert_eq!(now["operation"]["state"], "running");
    client.send("stream.credit", &json!({"stream": stream, "through": "65536"})).await;
    client.idle(Duration::from_millis(500)).await;
    assert_eq!(client.streams[&stream].len(), 65_536, "exactly the credit");

    let bytes = client.drain(stream).await;
    let done = client.outcome(&operation).await;
    assert_eq!((&done["state"], &done["value"]["results"]), (&json!("succeeded"), &json!(9000)), "{done}");
    let lines: Vec<&str> = std::str::from_utf8(&bytes).unwrap().lines().collect();
    assert_eq!(lines.len(), 9000);
    assert!(bytes.len() > 2 * usize::try_from(WINDOW).unwrap(), "{} bytes", bytes.len());
    for line in lines {
        let hit: Value = serde_json::from_str(line).unwrap();
        assert_eq!(hit["column"], 1);
    }
}

#[tokio::test]
async fn text_search_stops_on_cancel_stream_cancel_and_disconnect() {
    let daemon = daemon(&json!({}));
    haystack(&daemon.work, 90, 100);
    let mut client = connect(&daemon).await;
    client.root(&daemon.work).await;
    let params = json!({"query": "needle", "regex": false, "caseSensitive": true});

    // operation.cancel while it waits for credit.
    let operation = client.start("search.text", params.clone()).await;
    let stream = u32::try_from(operation["output"]["stream"].as_u64().unwrap()).unwrap();
    client.send("stream.credit", &json!({"stream": stream, "through": "4096"})).await;
    client.idle(Duration::from_millis(300)).await;
    let cancel = client.result("operation.cancel", json!({"operationId": operation["operationId"]})).await;
    assert_eq!(cancel["requested"], true);
    let done = client.outcome(&operation).await;
    assert_eq!((&done["state"], &done["disposition"]), (&json!("cancelled"), &json!("partial")), "{done}");
    assert!(done["value"]["results"].as_u64().unwrap() > 0);
    assert_eq!(done["error"]["data"]["kind"], "cancelled");

    // stream.cancel: nobody reads, so the search stops.
    let operation = client.start("search.text", params.clone()).await;
    let stream = u32::try_from(operation["output"]["stream"].as_u64().unwrap()).unwrap();
    assert_eq!(client.result("stream.cancel", json!({"stream": stream})).await["cancelled"], true);
    let done = client.outcome(&operation).await;
    assert_eq!(done["state"], "cancelled", "{done}");

    // Closing the connection stops it; another connection sees the outcome.
    let operation = client.start("search.text", params).await;
    let id = operation["operationId"].clone();
    client.ws.close(None).await.unwrap();
    drop(client);
    let mut other = connect(&daemon).await;
    let mut state = Value::Null;
    for _ in 0..100 {
        state = other.result("operation.get", json!({"operationId": id})).await["operation"].clone();
        if state["state"] != "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(state["state"], "cancelled", "{state}");
}

// ----- the Git program --------------------------------------------------------------

/// Folders of programs for one test: `git` wrappers that note each run in
/// a log and run the `git` this test process runs, which every test here
/// already needs.
struct Programs {
    dir: PathBuf,
}

impl Drop for Programs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Programs {
    fn new() -> Self {
        let n = DIRS.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("scryned-git-programs-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir: std::fs::canonicalize(dir).unwrap() }
    }

    /// The folder `name`, empty unless [`Self::git`] put a program in it.
    fn folder(&self, name: &str) -> PathBuf {
        let dir = self.dir.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A `git` in the folder `name`: a script on Unix, `git.cmd` on Windows,
    /// since a link there needs privileges.
    fn git(&self, name: &str) -> PathBuf {
        let real = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|dir| dir.join(if cfg!(windows) { "git.exe" } else { "git" }))
            .find(|candidate| candidate.is_file())
            .expect("git on this process's PATH");
        let dir = self.folder(name);
        let log = dir.join("runs.log");
        if cfg!(windows) {
            let path = dir.join("git.cmd");
            std::fs::write(&path, format!("@echo run>>\"{}\"\r\n@\"{}\" %*\r\n", log.display(), real.display()))
                .unwrap();
            path
        } else {
            let path = dir.join("git");
            std::fs::write(
                &path,
                format!("#!/bin/sh\necho run >> '{}'\nexec '{}' \"$@\"\n", log.display(), real.display()),
            )
            .unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            path
        }
    }

    /// How many times the `git` in folder `name` ran.
    fn runs(&self, name: &str) -> usize {
        std::fs::read_to_string(self.dir.join(name).join("runs.log")).map_or(0, |log| log.lines().count())
    }
}

fn shown(path: &Path) -> Value {
    json!(path.display().to_string())
}

/// Gives `daemon` a settings file, as a started daemon has, and reloads it
/// from `settings`, detection off.
fn reload(daemon: &Daemon, settings: &Value) {
    let path = daemon.dir.join("settings.toml");
    let _ = daemon.shared.settings_file.set(scryned::server::reload::SettingsFile::new(path.clone(), Vec::new()));
    let mut settings = settings.clone();
    settings["profileDetection"] = json!({"enabled": false});
    std::fs::write(&path, to_toml(&settings)).unwrap();
    scryned::server::reload::check(&daemon.shared);
}

/// A discovered repository `a` under the root, and its row's ID.
async fn discovered(client: &mut Client, daemon: &Daemon) -> Value {
    let root = client.root(&daemon.work).await;
    let found = client.mutate("git.discover", json!({"rootId": root["rootId"]})).await;
    assert_eq!(found["found"], 1, "{found}");
    client.repository(&daemon.work.join("a")).await["id"].clone()
}

#[tokio::test]
async fn git_only_on_the_login_path_is_run_and_named() {
    let programs = Programs::new();
    let git = programs.git("login");
    let own = programs.folder("own");
    let daemon = daemon_with(&json!({"env": {"PATH": shown(git.parent().unwrap())}}), Some(own.into_os_string()));
    repository(&daemon.work.join("a"), &[("f", "f\n")]);
    let mut client = connect(&daemon).await;
    let view = client.result("daemon.settings", json!({})).await;
    assert_eq!(view["git"]["path"], shown(&git), "{view}");
    assert!(view["git"]["version"].as_str().unwrap().starts_with("git version"), "{view}");
    assert_eq!(view["settings"]["git"], json!({}), "git.path is unset");

    let id = discovered(&mut client, &daemon).await;
    let before = programs.runs("login");
    let status = client.result("git.status", json!({"repositoryId": id})).await;
    assert_eq!(status["items"], json!([]), "{status}");
    assert!(programs.runs("login") > before, "reads run the login PATH's git");
}

#[tokio::test]
async fn the_git_path_setting_comes_before_any_path() {
    let programs = Programs::new();
    let (login, set) = (programs.git("login"), programs.git("set"));
    let settings = json!({"env": {"PATH": shown(login.parent().unwrap())}, "git": {"path": shown(&set)}});
    let daemon = daemon_with(&settings, std::env::var_os("PATH"));
    repository(&daemon.work.join("a"), &[("f", "f\n")]);
    let mut client = connect(&daemon).await;
    let view = client.result("daemon.settings", json!({})).await;
    assert_eq!(view["git"]["path"], shown(&set), "{view}");
    assert_eq!(view["settings"]["git"], json!({"path": shown(&set)}));
    let id = discovered(&mut client, &daemon).await;
    client.result("git.status", json!({"repositoryId": id})).await;
    assert!(programs.runs("set") > 1, "the version, discovery and the status ran the setting's git");
    assert_eq!(programs.runs("login"), 0, "the login PATH's git never ran");
}

#[tokio::test]
async fn with_no_git_requests_name_the_places_searched_and_discovery_waits_for_one() {
    let programs = Programs::new();
    let (login, own) = (programs.folder("login"), programs.folder("own"));
    let settings = json!({"env": {"PATH": shown(&login)}});
    let daemon = daemon_with(&settings, Some(own.clone().into_os_string()));
    repository(&daemon.work.join("a"), &[("f", "f\n")]);
    let mut client = connect(&daemon).await;
    assert_eq!(client.result("daemon.settings", json!({})).await["git"], Value::Null);

    let refused = client.error("git.status", json!({"repositoryId": "gnone"})).await;
    assert_eq!(refused["data"]["kind"], "unsupported", "{refused}");
    let message = refused["message"].as_str().unwrap();
    for place in [login.display().to_string(), own.display().to_string()] {
        assert!(message.contains(&place), "{message} names {place}");
    }
    assert!(message.contains("login PATH") && message.contains("daemon's PATH"), "{message}");
    assert_eq!(client.error("git.refresh", json!({})).await["data"]["kind"], "unsupported");
    let root = client.root(&daemon.work).await;
    let mut operation = client.start("git.discover", json!({"rootId": root["rootId"]})).await;
    if operation["state"] == "running" {
        operation = client.outcome(&operation).await;
    }
    assert_eq!(operation["state"], "failed", "{operation}");
    assert_eq!(operation["error"]["data"]["kind"], "unsupported", "{operation}");
    client.idle(Duration::from_millis(500)).await;
    assert_eq!(client.repositories().await, Vec::<Value>::new(), "nothing is discovered without Git");

    // A reload that names a Git: the discovery that waited runs.
    let git = programs.git("set");
    reload(&daemon, &json!({"env": {"PATH": shown(&login)}, "git": {"path": shown(&git)}}));
    let row = client.repository(&daemon.work.join("a")).await;
    assert_eq!(client.result("daemon.settings", json!({})).await["git"]["path"], shown(&git));
    client.result("git.status", json!({"repositoryId": row["id"]})).await;
}

#[tokio::test]
async fn a_reload_changes_the_program_used() {
    let programs = Programs::new();
    let (first, second, own) = (programs.git("first"), programs.git("second"), programs.folder("own"));
    let settings = |git: &Path| json!({"env": {"PATH": shown(&own)}, "git": {"path": shown(git)}});
    let daemon = daemon_with(&settings(&first), Some(own.clone().into_os_string()));
    repository(&daemon.work.join("a"), &[("f", "f\n")]);
    let mut client = connect(&daemon).await;
    let id = discovered(&mut client, &daemon).await;
    assert!(programs.runs("first") > 0);
    assert_eq!(programs.runs("second"), 0);

    reload(&daemon, &settings(&second));
    assert_eq!(client.result("daemon.settings", json!({})).await["git"]["path"], shown(&second));
    let before = programs.runs("second");
    client.result("git.status", json!({"repositoryId": id})).await;
    assert!(programs.runs("second") > before, "reads run the reloaded program");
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
