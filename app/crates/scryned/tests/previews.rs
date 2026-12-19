//! Spec 023's daemon previews over the wire. Phase 01: `file.archive`
//! lists each archive format's entries with their sizes and dates, pages
//! them bound to the archive's revision, stops at its bound with
//! `truncated`, and refuses a file of no known format as `unsupported`.
//! Every fixture is built here with the crates the daemon reads it with.
//! Phase 02: `file.preview` names the tool a host lacks, through the seam
//! that hides it, and its cache hits by content and size and evicts the
//! least recently used past its budget. Previews the tools make are tested
//! end to end in `integration-tests/tests/previews.rs`.

use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::methods::PreviewDetails;
use scryne_protocol::types::{Digest, Id, Time, VERSION};
use scryned::credentials::Store;
use scryned::journal::{Bounds, Journal};
use scryned::opener::Recorder;
use scryned::ops::Operations;
use scryned::platform::{NativeDisk, NativeTerminals};
use scryned::previews::cache::{Cache, Cached, Key};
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

/// Every fixture entry's time: 2026-12-19 10:30:02 UTC.
const MTIME: u64 = 1_797_676_202;
const WHEN: &str = "2026-12-19T10:30:02.000Z";

struct Daemon {
    shared: Arc<Shared>,
    secret: String,
    dir: PathBuf,
    /// `dir/work`, canonical: the root the archives are in.
    work: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A daemon in a fresh folder of the system's temporary directory.
fn daemon() -> Daemon {
    daemon_hiding(&[])
}

/// A daemon whose `file.preview` treats the tools in `hidden` as missing.
fn daemon_hiding(hidden: &[&str]) -> Daemon {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-previews-{}-{n}", std::process::id()));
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
    let adapters = Adapters {
        spawner: Arc::new(NativeTerminals),
        disk: Arc::new(NativeDisk),
        version: VERSION,
        daemon_version: env!("CARGO_PKG_VERSION").to_string(),
        own_path: std::env::var_os("PATH"),
        opener: Arc::new(Recorder { file: dir.join("opener.jsonl"), desktop: false }),
        home: None,
        hidden_tools: hidden.iter().map(ToString::to_string).collect(),
    };
    let shared = Shared::with_adapters(id, limits, Vec::new(), store, ops, workspace, adapters);
    let work = std::fs::canonicalize(dir.join("work")).unwrap();
    Daemon { shared, secret, dir, work }
}

struct Client {
    ws: WebSocketStream<DuplexStream>,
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
            json!({"version":VERSION,"workspaceId":"w1","client":{"installationId":"i1",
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

    /// The root registered for the daemon's work folder.
    async fn root(&mut self, daemon: &Daemon) -> Value {
        let params = json!({"operationId": new_id().as_str(), "deadlineMs": 10_000,
            "nativePath": daemon.work.to_str().unwrap()});
        let operation = self.result("root.add", params).await["operation"].clone();
        assert_eq!(operation["state"], "succeeded", "{operation}");
        json!({"workspaceId": "w1", "rootId": operation["value"]["row"]["id"], "segments": []})
    }

    /// `file.archive` of `name` in `root`, with `extra` parameters.
    async fn archive(&mut self, root: &Value, name: &str, extra: Value) -> Value {
        let mut params = json!({"file": at(root, name)});
        for (key, value) in extra.as_object().unwrap() {
            params[key] = value.clone();
        }
        self.call("file.archive", params).await
    }
}

fn at(root: &Value, name: &str) -> Value {
    let mut location = root.clone();
    location["segments"] = json!([{"encoding": "utf8", "value": name}]);
    location
}

/// An error reply's `data.kind`.
fn kind(reply: &Value) -> &str {
    reply["error"]["data"]["kind"].as_str().unwrap_or_else(|| panic!("not an error: {reply}"))
}

/// Each entry as `path kind length time`, the path `/`-joined.
fn rows(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let path: Vec<&str> =
                item["segments"].as_array().unwrap().iter().map(|name| name["value"].as_str().unwrap()).collect();
            let time = item["modifiedAt"].as_str().unwrap_or("-");
            format!("{} {} {} {time}", path.join("/"), item["kind"].as_str().unwrap(), item["length"].as_str().unwrap())
        })
        .collect()
}

/// A tar of a folder, two files in it and one beside it, and a link.
fn tar_bytes() -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut folder = tar::Header::new_ustar();
    folder.set_entry_type(tar::EntryType::Directory);
    folder.set_mtime(MTIME);
    folder.set_size(0);
    folder.set_mode(0o755);
    folder.set_cksum();
    builder.append_data(&mut folder, "docs/", std::io::empty()).unwrap();
    for (path, body) in [("docs/a.md", "# A\n\n"), ("docs/b.md", "b"), ("top.txt", "top")] {
        let mut header = tar::Header::new_ustar();
        header.set_mtime(MTIME);
        header.set_size(u64::try_from(body.len()).unwrap());
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, path, body.as_bytes()).unwrap();
    }
    let mut link = tar::Header::new_ustar();
    link.set_entry_type(tar::EntryType::Symlink);
    link.set_mtime(MTIME);
    link.set_size(0);
    link.set_cksum();
    builder.append_link(&mut link, "latest", "top.txt").unwrap();
    builder.into_inner().unwrap()
}

/// What every tar fixture lists.
fn tar_rows() -> Vec<String> {
    ["docs directory 0", "docs/a.md file 5", "docs/b.md file 1", "top.txt file 3", "latest symlink 0"]
        .iter()
        .map(|row| format!("{row} {WHEN}"))
        .collect()
}

/// A zip of the same folder and files, deflated.
fn zip_bytes() -> Vec<u8> {
    let at = zip::DateTime::from_date_and_time(2026, 12, 19, 10, 30, 2).unwrap();
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(at);
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    writer.add_directory("docs/", options).unwrap();
    for (path, body) in [("docs/a.md", "# A\n\n"), ("docs/b.md", "b"), ("top.txt", "top")] {
        writer.start_file(path, options).unwrap();
        writer.write_all(body.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn xz(bytes: &[u8]) -> Vec<u8> {
    let mut writer = lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(6)).unwrap();
    writer.write_all(bytes).unwrap();
    writer.finish().unwrap()
}

fn zstd(bytes: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(bytes, ruzstd::encoding::CompressionLevel::Fastest)
}

/// Spec Archives 1 for the daemon: each format lists its entries in
/// archive order with sizes and dates, by its name, or by its first bytes
/// when its name gives none. Each page carries the archive's version.
#[tokio::test]
async fn each_format_lists_its_entries_with_sizes_and_dates() {
    let daemon = daemon();
    let tar = tar_bytes();
    let fixtures = [
        ("a.zip", zip_bytes()),
        ("a.tar", tar.clone()),
        ("a.tar.gz", gzip(&tar)),
        ("a.tgz", gzip(&tar)),
        ("a.tar.xz", xz(&tar)),
        ("a.tar.zst", zstd(&tar)),
        ("bundle", gzip(&tar)),
        ("bundle.data", tar.clone()),
    ];
    for (name, bytes) in &fixtures {
        std::fs::write(daemon.work.join(name), bytes).unwrap();
    }
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon).await;
    for (name, bytes) in &fixtures {
        let reply = client.archive(&root, name, json!({})).await;
        let page = reply.get("result").unwrap_or_else(|| panic!("{name}: {reply}"));
        let expected: Vec<String> = if *name == "a.zip" {
            tar_rows().into_iter().filter(|row| !row.starts_with("latest")).collect()
        } else {
            tar_rows()
        };
        assert_eq!(rows(page), expected, "{name}");
        assert_eq!(
            (page["total"].as_u64(), &page["truncated"]),
            (Some(u64::try_from(expected.len()).unwrap()), &json!(false)),
            "{name}"
        );
        assert_eq!(page["nextCursor"], Value::Null, "{name}");
        assert_eq!(page["version"]["length"], bytes.len().to_string(), "{name}");
        assert_eq!(page["version"]["file"]["segments"][0]["value"], *name, "{name}");
    }
}

/// Pages are bound to the archive's revision: a later page with the
/// revision reads on, a stale revision conflicts naming the current one,
/// and a cursor from before the archive changed is `historyLost`.
#[tokio::test]
async fn pages_follow_the_revision_and_a_change_conflicts() {
    let daemon = daemon();
    std::fs::write(daemon.work.join("a.tar"), tar_bytes()).unwrap();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon).await;
    let first = client.archive(&root, "a.tar", json!({"limit": 2})).await["result"].clone();
    assert_eq!(rows(&first).len(), 2);
    assert_eq!(first["total"], 5);
    let revision = first["version"]["revision"].clone();
    let rest = json!({"cursor": first["nextCursor"], "expectedRevision": revision});
    let second = client.archive(&root, "a.tar", rest.clone()).await["result"].clone();
    assert_eq!(rows(&second), tar_rows()[2..].to_vec());
    assert_eq!(second["version"]["revision"], revision);
    assert_eq!(second["nextCursor"], Value::Null);

    let mut other = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_ustar();
    header.set_size(3);
    header.set_cksum();
    other.append_data(&mut header, "new.txt", &b"new"[..]).unwrap();
    std::fs::write(daemon.work.join("a.tar"), other.into_inner().unwrap()).unwrap();
    let stale = client.archive(&root, "a.tar", rest).await;
    assert_eq!(kind(&stale), "conflict", "{stale}");
    let current = stale["error"]["data"]["details"]["revision"].clone();
    assert!(current.is_string() && current != revision, "{stale}");
    let lost = client.archive(&root, "a.tar", json!({"cursor": first["nextCursor"]})).await;
    assert_eq!(kind(&lost), "historyLost", "{lost}");
}

/// The bound under "Availability and resource limits": a listing stops at
/// 100,000 entries and says it was cut short on every page.
#[tokio::test]
async fn a_listing_stops_at_its_bound_and_says_so() {
    let daemon = daemon();
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut writer = zip::ZipWriter::new(std::fs::File::create(daemon.work.join("many.zip")).unwrap());
    for n in 0..=scryned::files::archive::ENTRIES {
        writer.start_file(format!("f{n}"), options).unwrap();
    }
    writer.finish().unwrap();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon).await;
    let page = client.archive(&root, "many.zip", json!({})).await["result"].clone();
    assert_eq!((page["total"].as_u64(), &page["truncated"]), (Some(100_000), &json!(true)));
    assert_eq!(page["items"].as_array().unwrap().len(), 200, "one page of pageItems");
    assert!(page["nextCursor"].is_string());
}

/// A file no name or first bytes make an archive is `unsupported`; one
/// whose name says archive but whose bytes do not read is an `io` error
/// with `details.reason` `corrupt`.
#[tokio::test]
async fn an_unknown_format_is_unsupported_and_a_broken_archive_corrupt() {
    let daemon = daemon();
    std::fs::write(daemon.work.join("notes.txt"), "just text\n").unwrap();
    std::fs::write(daemon.work.join("log.gz"), gzip(b"a log line that is not a tar\n")).unwrap();
    std::fs::write(daemon.work.join("broken.zip"), b"PK\x03\x04 and nothing a zip needs").unwrap();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon).await;
    for name in ["notes.txt", "log.gz"] {
        let reply = client.archive(&root, name, json!({})).await;
        assert_eq!(kind(&reply), "unsupported", "{name}: {reply}");
    }
    let broken = client.archive(&root, "broken.zip", json!({})).await;
    assert_eq!(kind(&broken), "io", "{broken}");
    assert_eq!(broken["error"]["data"]["details"]["reason"], "corrupt", "{broken}");
    let missing = client.archive(&root, "gone.zip", json!({})).await;
    assert_eq!(kind(&missing), "notFound", "{missing}");
}

#[tokio::test]
async fn a_tool_the_host_lacks_is_unsupported_naming_it() {
    let daemon = daemon_hiding(&["pdftoppm", "ffprobe"]);
    std::fs::write(daemon.work.join("paper.pdf"), b"%PDF-1.4\n%%EOF\n").unwrap();
    std::fs::write(daemon.work.join("clip.mp4"), b"not really a video").unwrap();
    // Named by no extension, a PDF is known by its first bytes.
    std::fs::write(daemon.work.join("scan"), b"%PDF-1.7\n%%EOF\n").unwrap();
    let mut client = connect(&daemon).await;
    let root = client.root(&daemon).await;
    for (name, tool) in [("paper.pdf", "pdftoppm"), ("scan", "pdftoppm"), ("clip.mp4", "ffprobe")] {
        let reply = client.call("file.preview", json!({"file": at(&root, name), "width": 640, "height": 480})).await;
        assert_eq!(kind(&reply), "unsupported", "{name}: {reply}");
        assert_eq!(reply["error"]["data"]["details"]["tool"], tool, "{name}: {reply}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains(tool), "{name}: the message names the tool: {message}");
    }
    let stale = json!({"file": at(&root, "paper.pdf"), "expectedRevision": "r0", "width": 64, "height": 64});
    assert_eq!(kind(&client.call("file.preview", stale).await), "conflict", "a stale revision before any tool");
    let empty = json!({"file": at(&root, "paper.pdf"), "width": 0, "height": 64});
    assert_eq!(client.call("file.preview", empty).await["error"]["code"], -32602);
    let huge = json!({"file": at(&root, "paper.pdf"), "width": 64, "height": 4097});
    assert_eq!(client.call("file.preview", huge).await["error"]["code"], -32602);
}

/// A kept preview of `bytes` image bytes.
fn kept(pages: u32, bytes: usize) -> Cached {
    Cached { details: PreviewDetails { pages: Some(pages), ..PreviewDetails::default() }, image: Some(vec![7; bytes]) }
}

#[test]
fn the_cache_hits_by_content_and_size_and_evicts_the_least_recently_used() {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-preview-cache-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cache = Cache::new(dir.clone(), 1000);
    let key = |content: &[u8], width: u32| Key { content: Digest::of(content), width, height: 480 };
    let (a, b, c) = (key(b"a", 640), key(b"b", 640), key(b"c", 640));
    assert_eq!(cache.get(&a), None, "an empty cache");
    cache.put(&a, &kept(1, 350)).unwrap();
    cache.put(&b, &kept(2, 350)).unwrap();
    assert_eq!(cache.get(&a), Some(kept(1, 350)), "the same content at the same size");
    assert_eq!(cache.get(&key(b"a", 320)), None, "another size is another preview");
    assert_eq!(cache.get(&key(b"a2", 640)), None, "other content is another preview");
    cache.put(&c, &kept(3, 350)).unwrap();
    assert!(cache.total() <= 1000, "{}", cache.total());
    assert!(cache.holds(&a) && cache.holds(&c), "the most recently used are kept");
    assert!(!cache.holds(&b), "the least recently used goes first");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "an evicted entry's file is removed");
    cache.put(&key(b"d", 640), &kept(4, 2000)).unwrap();
    assert!(!cache.holds(&key(b"d", 640)), "an entry larger than the budget is not kept");
    assert!(cache.holds(&a) && cache.holds(&c), "and evicts nothing");
    let again = Cache::new(dir.clone(), 1000);
    assert_eq!(again.get(&c), Some(kept(3, 350)), "the cache outlives the daemon");
    assert_eq!(again.total(), cache.total());
    std::fs::remove_dir_all(&dir).unwrap();
}
