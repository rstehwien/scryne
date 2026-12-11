//! Shared state over the wire: synchronization before shared mutations,
//! snapshots then contiguous events, stale revisions between clients,
//! roots, projects and session membership, profiles, settings and inspect,
//! and two daemons whose rows share names.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::{Id, Row, Time};
use scryned::credentials::Store;
use scryned::journal::{Bounds, Journal};
use scryned::ops::Operations;
use scryned::server::{self, Shared, new_id};
use scryned::settings::{Settings, to_toml};
use scryned::state::put;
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
    workspace: String,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fresh_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-shared-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A daemon over `dir`, as a restart would open it.
fn daemon_at(dir: PathBuf, workspace: &str, settings: &Value) -> Daemon {
    let settings = Settings::parse(&to_toml(settings)).unwrap();
    let limits = settings.limits.clone();
    let mut store = Store::open(&dir, 64).unwrap();
    let now = Time::from_unix_millis(T0);
    let secret = store.issue(new_id(), "test", CredentialSource::Cli, now, scryned::server::random32()).unwrap();
    let bounds = Bounds {
        retention_ms: u64::from(limits.operation_retention_ms),
        active: usize::try_from(limits.active_operations).unwrap(),
        records: usize::try_from(limits.operation_records).unwrap(),
    };
    let journal = Journal::open(&dir.join("operations"), bounds, T0).unwrap();
    let ops = Operations::new(journal, Arc::new(|| T0));
    let id = Id::new(workspace).unwrap();
    let opened = Workspace::open(id.clone(), &dir, &settings).unwrap();
    let shared = Shared::new(id, limits, Vec::new(), store, ops, opened);
    Daemon { shared, secret, dir, workspace: workspace.to_string() }
}

fn daemon() -> Daemon {
    daemon_at(fresh_dir(), "w1", &json!({}))
}

type Ws = WebSocketStream<DuplexStream>;

/// A ready connection, keeping events that arrive between replies.
struct Client {
    ws: Ws,
    events: Vec<Value>,
    next_id: u32,
}

async fn connect(daemon: &Daemon) -> Client {
    let (client, server_side) = tokio::io::duplex(1 << 20);
    tokio::spawn(server::upgrade(Arc::clone(&daemon.shared), server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let mut client = Client { ws, events: Vec::new(), next_id: 0 };
    let init = client
        .call("connection.initialize", json!({"version":{"major":0,"minor":3},
            "workspaceId":daemon.workspace,"client":{"installationId":"i1","instanceId":"r1",
            "name":"test","version":"0","kind":"cli","profile":"light"},"auth":{"kind":"token","secret":daemon.secret}}))
        .await;
    assert!(init.get("result").is_some(), "{init}");
    client
}

impl Client {
    async fn next(&mut self) -> Value {
        loop {
            match self.ws.next().await {
                Some(Ok(Message::Text(text))) => return serde_json::from_str(text.as_str()).unwrap(),
                Some(Ok(Message::Close(frame))) => panic!("closed: {frame:?}"),
                Some(Ok(_)) => {}
                other => panic!("transport ended: {other:?}"),
            }
        }
    }

    /// Sends a request and returns its reply; events received meanwhile are kept.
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

    /// A mutation's committed value.
    async fn mutate(&mut self, method: &str, mut params: Value) -> Value {
        params["operationId"] = json!(new_id());
        params["deadlineMs"] = json!(10_000);
        let operation = self.result(method, params).await["operation"].clone();
        assert_eq!(operation["state"], "succeeded", "{method}: {operation}");
        operation["value"].clone()
    }

    /// A mutation's error.
    async fn refused(&mut self, method: &str, mut params: Value) -> Value {
        params["operationId"] = json!(new_id());
        params["deadlineMs"] = json!(10_000);
        let reply = self.call(method, params).await;
        match reply.get("error") {
            Some(error) => error.clone(),
            None => reply["result"]["operation"]["error"].clone(),
        }
    }

    /// Snapshot, every page, ready: the rows by kind and id, and the sequence.
    async fn sync(&mut self, kinds: &[&str]) -> (HashMap<(String, String), Row>, String) {
        let subscribed = self.result("state.subscribe", json!({"kinds": kinds})).await;
        let snapshot = subscribed["snapshotId"].clone();
        let mut rows = HashMap::new();
        let mut cursor = Value::Null;
        loop {
            let params = if cursor.is_null() {
                json!({"snapshotId": snapshot, "limit": 2})
            } else {
                json!({"snapshotId": snapshot, "cursor": cursor, "limit": 2})
            };
            let page = self.result("state.page", params).await;
            for row in page["rows"].as_array().unwrap() {
                let row: Row = serde_json::from_value(row.clone()).unwrap();
                rows.insert((row.kind.clone(), row.id.as_str().to_string()), row);
            }
            cursor = page["nextCursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        let sequence = subscribed["sequence"].as_str().unwrap().to_string();
        let ready = self
            .result("state.ready", json!({"subscriptionId": subscribed["subscriptionId"], "sequence": sequence}))
            .await;
        assert_eq!(ready, json!({"ready": true}));
        (rows, sequence)
    }

    /// Waits for an event of `method`.
    async fn event(&mut self, method: &str) -> Value {
        if let Some(at) = self.events.iter().position(|event| event["method"] == method) {
            return self.events.remove(at);
        }
        loop {
            let message = tokio::time::timeout(std::time::Duration::from_secs(5), self.next()).await.unwrap();
            if message["method"] == method {
                return message;
            }
            self.events.push(message);
        }
    }
}

const CORE: &[&str] = &["project", "root", "session", "attention"];

/// A path as roots display it: without the `\\?\` prefix Windows
/// canonical paths carry.
fn shown(path: &Path) -> String {
    path.display().to_string().trim_start_matches(r"\\?\").to_string()
}

fn temp_root(name: &str) -> PathBuf {
    let dir = fresh_dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(&dir).unwrap()
}

#[tokio::test]
async fn shared_mutations_need_sync_and_publish_events_in_order() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    let root = temp_root("work");
    let early = a.refused("root.add", json!({"nativePath": root})).await;
    assert_eq!(early["code"], -32003, "sync first: {early}");

    a.sync(CORE).await;
    let added = a.mutate("root.add", json!({"nativePath": root})).await;
    let root_id = added["row"]["id"].clone();
    assert_eq!(added["row"]["value"]["displayPath"], shown(&root));
    assert_eq!(added["row"]["value"]["exists"], true);
    let event = a.event("event.state").await;
    assert_eq!(event["params"]["changes"][0]["id"], root_id);
    let again = a.mutate("root.add", json!({"nativePath": root.join(".")})).await;
    assert_eq!(again["row"]["id"], root_id, "the same directory is the same root");

    assert_eq!(a.refused("root.add", json!({"nativePath": "relative"})).await["code"], -32602);
    assert_eq!(a.refused("root.add", json!({"nativePath": root.join("missing")})).await["code"], -32004);
    let nested = std::fs::create_dir(root.join("sub")).map(|()| root.join("sub")).unwrap();
    let by_location = a
        .mutate(
            "root.add",
            json!({"location": {"workspaceId": "w1", "rootId": root_id,
            "segments": [{"encoding": "utf8", "value": "sub"}]}}),
        )
        .await;
    assert_eq!(by_location["row"]["value"]["displayPath"], shown(&nested));

    let project = a
        .mutate("project.put", json!({"projectId": "p1", "expectedRevision": null,
            "value": {"name": "scryne", "items": [{"kind": "root", "rootId": root_id}], "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"}}))
        .await;
    let removal =
        a.refused("root.remove", json!({"rootId": root_id, "expectedRevision": added["row"]["revision"]})).await;
    assert_eq!(
        (removal["code"].clone(), removal["data"]["details"]["projectIds"].clone()),
        (json!(-32005), json!(["p1"]))
    );
    assert!(root.exists(), "removing a root never touches disk");
    let missing_root = a
        .refused("project.put", json!({"projectId": "p2", "expectedRevision": null,
            "value": {"name": "x", "items": [{"kind": "root", "rootId": "nope"}], "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"}}))
        .await;
    assert_eq!(missing_root["code"], -32004);
    assert!(project["row"]["revision"].is_string());

    // The events so far are contiguous.
    let sequences: Vec<u64> = a
        .events
        .iter()
        .filter(|event| event["method"] == "event.state")
        .map(|event| event["params"]["sequence"].as_str().unwrap().parse().unwrap())
        .collect();
    assert!(sequences.windows(2).all(|pair| pair[1] == pair[0] + 1), "{sequences:?}");
}

#[tokio::test]
async fn concurrent_clients_conflict_on_stale_revisions_and_state_survives_restart() {
    let dir = fresh_dir();
    let daemon = daemon_at(dir.clone(), "w1", &json!({}));
    let mut a = connect(&daemon).await;
    let mut b = connect(&daemon).await;
    a.sync(CORE).await;
    b.sync(CORE).await;
    let value = |name: &str| json!({"name": name, "items": [], "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"});
    let created =
        a.mutate("project.put", json!({"projectId": "p1", "expectedRevision": null, "value": value("one")})).await;
    let first = created["row"]["revision"].clone();
    let seen = b.event("event.state").await;
    assert_eq!(seen["params"]["changes"][0]["row"]["revision"], first, "B sees A's change");
    let twice =
        b.refused("project.put", json!({"projectId": "p1", "expectedRevision": null, "value": value("dup")})).await;
    assert_eq!(twice["code"], -32005, "null creates only if absent");

    let renamed =
        a.mutate("project.put", json!({"projectId": "p1", "expectedRevision": first, "value": value("two")})).await;
    let second = renamed["row"]["revision"].clone();
    assert_eq!(renamed["row"]["value"]["createdAt"], created["row"]["value"]["createdAt"]);
    let stale =
        b.refused("project.put", json!({"projectId": "p1", "expectedRevision": first, "value": value("three")})).await;
    assert_eq!((stale["code"].clone(), stale["data"]["details"]["revision"].clone()), (json!(-32005), second.clone()));

    let incarnation = daemon.shared.incarnation.clone();
    let sequence = daemon.shared.state.sequence();
    drop((a, b));
    let restarted = daemon_at(dir, "w1", &json!({}));
    assert_ne!(restarted.shared.incarnation, incarnation);
    let mut c = connect(&restarted).await;
    let resumed = c
        .result(
            "state.subscribe",
            json!({"kinds": CORE, "resume": {"incarnation": incarnation, "sequence": sequence.to_string()}}),
        )
        .await;
    assert_eq!(resumed["mode"], "snapshot", "another incarnation's cursor needs a snapshot");
    let (rows, _) = c.sync(CORE).await;
    let project = &rows[&("project".to_string(), "p1".to_string())];
    assert_eq!((project.revision.as_str(), project.value["name"].clone()), (second.as_str().unwrap(), json!("two")));
}

/// A session row as Phase 07 terminals will publish them.
fn session(id: &str, project: Option<&str>) -> Row {
    let value = json!({"projectId": project, "profileId": "shell", "argv": ["/bin/sh"],
        "cwd": {"workspaceId": "w1", "rootId": "r", "segments": []}, "liveCwd": null, "label": null, "title": null,
        "agentConversationId": null, "meta": {}, "state": "running", "size": {"cols": 80, "rows": 24},
        "control": {"generation": "0", "holder": null, "leaseRemainingMs": 0}, "exit": null, "history": "available",
        "startedAt": "2026-11-25T00:00:00.000Z"});
    let Value::Object(value) = value else { unreachable!() };
    Row { kind: "session".into(), id: Id::new(id).unwrap(), revision: new_id(), value }
}

#[tokio::test]
async fn projects_refuse_or_orphan_their_sessions_and_sessions_move() {
    let daemon = daemon();
    let mut a = connect(&daemon).await;
    a.sync(CORE).await;
    let value = json!({"name": "p", "items": [], "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"});
    let project = a.mutate("project.put", json!({"projectId": "p1", "expectedRevision": null, "value": value})).await;
    a.mutate("project.put", json!({"projectId": "p2", "expectedRevision": null, "value": value})).await;
    daemon
        .shared
        .state
        .commit(T0, |_| Ok((vec![put(session("s1", Some("p1"))), put(session("s2", Some("p1")))], ())))
        .unwrap();
    let revision = project["row"]["revision"].clone();

    let refused = a
        .refused("project.remove", json!({"projectId": "p1", "expectedRevision": revision, "sessions": "refuse"}))
        .await;
    assert_eq!(refused["code"], -32005);
    assert_eq!(refused["data"]["details"]["sessionIds"], json!(["s1", "s2"]));
    let unconfirmed = a
        .refused(
            "project.remove",
            json!({"projectId": "p1", "expectedRevision": revision, "sessions": "end", "sessionIds": ["s1"]}),
        )
        .await;
    assert_eq!(unconfirmed["code"], -32005, "end needs the exact confirmed list");

    a.events.clear();
    a.mutate("project.remove", json!({"projectId": "p1", "expectedRevision": revision, "sessions": "orphan"})).await;
    let event = a.event("event.state").await;
    let changes = event["params"]["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 3, "both sessions and the project in one event: {changes:?}");
    assert!(
        changes
            .iter()
            .filter(|change| change["kind"] == "session")
            .all(|change| change["row"]["value"]["projectId"].is_null())
    );
    assert_eq!(changes[2], json!({"action": "remove", "kind": "project", "id": "p1"}));

    let orphan = daemon.shared.state.get("session", &Id::new("s1").unwrap()).unwrap();
    let moved = a
        .mutate("session.move", json!({"sessionId": "s1", "expectedRevision": orphan.revision, "projectId": "p2"}))
        .await;
    assert_eq!(moved["row"]["value"]["projectId"], "p2");
    let stale = a
        .refused("session.move", json!({"sessionId": "s1", "expectedRevision": orphan.revision, "projectId": null}))
        .await;
    assert_eq!(stale["code"], -32005);
    let tagged = a
        .mutate(
            "session.metadata",
            json!({"sessionId": "s1", "expectedRevision": moved["row"]["revision"], "meta": {"tag": "x"}}),
        )
        .await;
    assert_eq!(
        (tagged["row"]["value"]["meta"].clone(), tagged["row"]["value"]["projectId"].clone()),
        (json!({"tag": "x"}), json!("p2"))
    );
    let nowhere = a
        .refused(
            "session.move",
            json!({"sessionId": "s1", "expectedRevision": tagged["row"]["revision"], "projectId": "p9"}),
        )
        .await;
    assert_eq!(nowhere["code"], -32004);
}

#[tokio::test]
async fn profiles_settings_environment_and_inspect() {
    let settings = json!({"profiles": {"zsh": {"name": "Zsh", "kind": "shell", "shell": "/bin/zsh"},
        "claude": {"name": "Claude", "kind": "agent", "command": "claude", "agent": true}},
        "env": {"SCRYNE_SECRET_SETTING": "do-not-show"}});
    let daemon = daemon_at(fresh_dir(), "w1", &settings);
    let mut a = connect(&daemon).await;
    let profiles = a.result("profile.list", json!({"limit": 1})).await;
    assert_eq!(profiles["items"][0]["id"], "zsh", "the file's order");
    let rest = a.result("profile.list", json!({"cursor": profiles["nextCursor"]})).await;
    assert_eq!(rest["items"][0]["value"]["command"], "claude");
    assert_eq!(rest["nextCursor"], Value::Null);

    let view = a.result("daemon.settings", json!({})).await;
    assert_eq!(view["settings"]["env"], json!(["SCRYNE_SECRET_SETTING"]));
    assert!(!view.to_string().contains("do-not-show"), "values never leave the daemon");
    assert_eq!(view["settings"]["limits"]["streamsPerConnection"], 128);
    let names = a.result("daemon.environment", json!({})).await;
    let names: Vec<&str> = names["variables"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    // Windows spells it `Path`.
    let path = names.iter().any(|name| name.eq_ignore_ascii_case("PATH"));
    assert!(path && names.contains(&"SCRYNE_SECRET_SETTING"), "{names:?}");
    assert!(!names.contains(&"CLAUDECODE"));

    let before = a.result("daemon.inspect", json!({})).await;
    assert_eq!((before["state"].clone(), before["sessions"].clone()), (json!("running"), json!(0)));
    a.sync(CORE).await;
    a.mutate(
        "project.put",
        json!({"projectId": "p1", "expectedRevision": null,
        "value": {"name": "p", "items": [], "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"}}),
    )
    .await;
    let after = a.result("daemon.inspect", json!({})).await;
    assert_ne!(after["revision"], before["revision"], "an accepted operation changes the revision");
}

#[tokio::test]
async fn two_daemons_with_equal_names_stay_separate() {
    let one = daemon_at(fresh_dir(), "wOne", &json!({}));
    let two = daemon_at(fresh_dir(), "wTwo", &json!({}));
    let mut a = connect(&one).await;
    let mut b = connect(&two).await;
    a.sync(CORE).await;
    b.sync(CORE).await;
    let value = json!({"name": "same", "items": [], "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"});
    let in_one = a.mutate("project.put", json!({"projectId": "p1", "expectedRevision": null, "value": value})).await;
    let in_two = b.mutate("project.put", json!({"projectId": "p1", "expectedRevision": null, "value": value})).await;
    assert_ne!(in_one["row"]["revision"], in_two["row"]["revision"]);
    assert_eq!(one.shared.state.rows("project").len(), 1);
    assert_eq!(two.shared.state.rows("project").len(), 1);
    let crossed = b
        .refused(
            "project.put",
            json!({"projectId": "p1", "expectedRevision": in_one["row"]["revision"], "value": value}),
        )
        .await;
    assert_eq!(crossed["code"], -32005, "one daemon's revision means nothing to the other");
    let file = json!({"workspaceId": "wOne", "rootId": "r", "segments": []});
    let foreign = b
        .refused("project.put", json!({"projectId": "p2", "expectedRevision": null,
            "value": {"name": "f", "items": [{"kind": "file", "file": file}], "meta": {}, "createdAt": "2026-11-25T00:00:00.000Z"}}))
        .await;
    assert_eq!(foreign["code"], -32004, "a location of another workspace");
}
