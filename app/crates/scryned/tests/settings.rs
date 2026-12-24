//! The settings file at run time: a change on disk applied within five
//! seconds, or refused with its line and column while the running settings
//! stay; keys that wait for the next start; `daemon.settingsFile` and
//! `daemon.saveSettings`; listener certificates read again; a leftover
//! `settings.jsonc` named. Every daemon here starts in a temporary folder
//! from its own `settings.toml`, with profile detection off, so no program
//! of the developer's is ever listed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::Time;
use scryned::credentials::Store;
use scryned::daemon::{self, Running};
use scryned::paths::Paths;
use scryned::server::{self, new_id};
use scryned::settings::{EXAMPLE, Settings};
use scryned::{ops, platform};
use serde_json::{Value, json};
use tokio::io::DuplexStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

static DIRS: AtomicUsize = AtomicUsize::new(0);

/// How long a change on disk may take to apply.
const RELOAD: Duration = Duration::from_secs(5);

struct Daemon {
    running: Running,
    secret: String,
    paths: Paths,
    dir: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Turns profile detection off, after any settings text.
const QUIET: &str = "\n[profileDetection]\nenabled = false\n";

/// `text` with profile detection off.
fn quiet(text: &str) -> String {
    format!("{text}{QUIET}")
}

/// Writes `text`, detection off, as an editor that saves atomically does.
fn put(path: &Path, text: &str) {
    let staged = path.with_extension("staged");
    std::fs::write(&staged, quiet(text)).unwrap();
    std::fs::rename(&staged, path).unwrap();
}

/// A daemon started from `text` as its `settings.toml`, detection off; or
/// with no file, running with detection off.
async fn start(text: Option<&str>) -> Daemon {
    start_beside(text, None).await
}

/// [`start`], with `old` as a `settings.jsonc` beside the settings file.
async fn start_beside(text: Option<&str>, old: Option<&str>) -> Daemon {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-settings-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let state = dir.join("state");
    let paths = Paths {
        settings: dir.join("config").join("settings.toml"),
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
    std::fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
    if let Some(text) = text {
        put(&paths.settings, text);
    }
    if let Some(old) = old {
        std::fs::write(paths.settings.with_file_name("settings.jsonc"), old).unwrap();
    }
    platform::private_dir(&paths.state).unwrap();
    let mut store = Store::open(&paths.state, 64).unwrap();
    let now = Time::from_unix_millis(ops::system_clock()());
    let secret = store.issue(new_id(), "test", CredentialSource::Cli, now, server::random32()).unwrap();
    let running = match text {
        Some(_) => daemon::start_from_file(&paths, ops::system_clock()).await.unwrap(),
        None => daemon::start(&paths, Settings::parse(QUIET).unwrap(), ops::system_clock()).await.unwrap(),
    };
    Daemon { running, secret, paths, dir }
}

const PROFILES: &str = "[profiles.zsh]\nname = \"Zsh\"\nkind = \"shell\"\n";

type Ws = WebSocketStream<DuplexStream>;

struct Client {
    ws: Ws,
    events: Vec<Value>,
    next_id: u32,
}

async fn connect(daemon: &Daemon) -> Client {
    let (client, server_side) = tokio::io::duplex(1 << 20);
    let shared = Arc::clone(&daemon.running.shared);
    tokio::spawn(server::upgrade(shared, server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let mut client = Client { ws, events: Vec::new(), next_id: 0 };
    let workspace = daemon.running.shared.workspace_id.clone();
    let init = client
        .call(
            "connection.initialize",
            json!({"version":{"major":0,"minor":4},"workspaceId":workspace,"client":{"installationId":"i1",
                "instanceId":"r1","name":"test","version":"0","kind":"cli","profile":"light"},
                "auth":{"kind":"token","secret":daemon.secret}}),
        )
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

    /// `daemon.saveSettings` under `operation`: its reply.
    async fn save(&mut self, operation: &str, text: &str, expected: &Value) -> Value {
        let params =
            json!({"operationId": operation, "deadlineMs": 10_000, "text": text, "expectedRevision": expected});
        self.call("daemon.saveSettings", params).await
    }

    /// Subscribes to profile rows and synchronizes.
    async fn sync_profiles(&mut self) {
        let subscribed = self.result("state.subscribe", json!({"kinds": ["profile"]})).await;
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
        let params = json!({"subscriptionId": subscribed["subscriptionId"], "sequence": subscribed["sequence"]});
        assert_eq!(self.result("state.ready", params).await, json!({"ready": true}));
    }

    /// Every event up to and including the next `event.settingsChanged`,
    /// which must come within [`RELOAD`].
    async fn until_settings_changed(&mut self) -> Vec<Value> {
        let mut seen = std::mem::take(&mut self.events);
        if seen.iter().any(|event| event["method"] == "event.settingsChanged") {
            return seen;
        }
        let by = tokio::time::Instant::now() + RELOAD;
        loop {
            let message = tokio::time::timeout_at(by, self.next())
                .await
                .unwrap_or_else(|_| panic!("no event.settingsChanged within {RELOAD:?}: {seen:?}"));
            let done = message["method"] == "event.settingsChanged";
            seen.push(message);
            if done {
                return seen;
            }
        }
    }

    async fn profile_ids(&mut self) -> Vec<String> {
        let page = self.result("profile.list", json!({})).await;
        page["items"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap().to_string()).collect()
    }
}

#[tokio::test]
async fn a_valid_change_on_disk_is_applied_then_announced() {
    let daemon = start(Some(PROFILES)).await;
    let mut client = connect(&daemon).await;
    client.sync_profiles().await;
    let before = client.result("daemon.settings", json!({})).await;
    assert_eq!((before["error"].clone(), before["pendingRestart"].clone()), (Value::Null, json!([])));

    let text = format!("{PROFILES}\n[profiles.aider]\nname = \"Aider\"\nkind = \"agent\"\ncommand = \"aider\"\n");
    put(&daemon.paths.settings, &text);
    let events = client.until_settings_changed().await;
    let added = events.iter().position(|event| {
        event["method"] == "event.state"
            && event["params"]["changes"].as_array().unwrap().iter().any(|change| change["id"] == "aider")
    });
    assert!(added.is_some_and(|at| at + 1 < events.len()), "the new profile row comes first: {events:?}");
    let after = client.result("daemon.settings", json!({})).await;
    assert_eq!(events.last().unwrap()["params"]["revision"], after["revision"]);
    assert_ne!(after["revision"], before["revision"]);
    assert_eq!(after["settings"]["profiles"]["aider"]["command"], "aider");
    assert_eq!(client.profile_ids().await, ["zsh", "aider"], "the file's order");

    // A profile left out of the file goes, through the journal.
    put(&daemon.paths.settings, "[profiles.aider]\nname = \"Aider\"\nkind = \"agent\"\n");
    let events = client.until_settings_changed().await;
    let removed = events.iter().any(|event| {
        event["params"]["changes"]
            .as_array()
            .is_some_and(|changes| changes.iter().any(|change| change["id"] == "zsh" && change["action"] == "remove"))
    });
    assert!(removed, "{events:?}");
    assert_eq!(client.profile_ids().await, ["aider"]);
}

#[tokio::test]
async fn a_changed_environment_is_captured_again() {
    let daemon = start(Some("[env]\nSCRYNE_TEST_BEFORE = \"1\"\n")).await;
    let mut client = connect(&daemon).await;
    let names = |result: &Value| -> Vec<String> {
        result["variables"].as_array().unwrap().iter().map(|name| name.as_str().unwrap().to_string()).collect()
    };
    let before = names(&client.result("daemon.environment", json!({})).await);
    assert!(before.contains(&"SCRYNE_TEST_BEFORE".to_string()));
    put(&daemon.paths.settings, "[env]\nSCRYNE_TEST_AFTER = \"1\"\n");
    client.until_settings_changed().await;
    let after = names(&client.result("daemon.environment", json!({})).await);
    assert!(after.contains(&"SCRYNE_TEST_AFTER".to_string()), "{after:?}");
    assert!(!after.contains(&"SCRYNE_TEST_BEFORE".to_string()), "{after:?}");
}

#[tokio::test]
async fn an_invalid_change_keeps_the_running_settings_and_says_where() {
    let daemon = start(Some(PROFILES)).await;
    let mut client = connect(&daemon).await;
    let before = client.result("daemon.settings", json!({})).await;

    put(&daemon.paths.settings, "[profiles.zsh]\nname = \"Zsh\"\nkind = \"shell\"\ncolour = \"red\"\n");
    client.until_settings_changed().await;
    let refused = client.result("daemon.settings", json!({})).await;
    assert_eq!(refused["error"]["line"], 1, "{refused}");
    assert_eq!(refused["error"]["column"], 11, "{refused}");
    assert!(refused["error"]["message"].as_str().unwrap().contains("colour"), "{refused}");
    assert_eq!(refused["settings"], before["settings"], "the running settings stay");
    assert_ne!(refused["revision"], before["revision"], "the error is part of the revision");
    assert_eq!(client.profile_ids().await, ["zsh"]);

    put(&daemon.paths.settings, "[profiles.fish]\nname = \"Fish\"\nkind = \"shell\"\n");
    client.until_settings_changed().await;
    let fixed = client.result("daemon.settings", json!({})).await;
    assert_eq!(fixed["error"], Value::Null, "a valid file clears the error");
    assert_eq!(client.profile_ids().await, ["fish"]);
}

#[tokio::test]
async fn listeners_origins_and_limits_wait_for_the_next_start() {
    let daemon = start(Some("[[listeners]]\naddress = \"127.0.0.1:0\"\n")).await;
    let mut client = connect(&daemon).await;
    let text = "allowedOrigins = [\"https://desk.example:8443\"]\n\n[[listeners]]\naddress = \"127.0.0.1:0\"\n\n\
                [[listeners]]\naddress = \"127.0.0.1:0\"\n\n[limits]\nsessions = 3\n\n[discovery]\ndepth = 1\n";
    put(&daemon.paths.settings, text);
    client.until_settings_changed().await;
    let view = client.result("daemon.settings", json!({})).await;
    assert_eq!(view["pendingRestart"], json!(["listeners", "allowedOrigins", "limits"]), "{view}");
    assert_eq!(view["settings"]["listeners"].as_array().unwrap().len(), 1, "the running listeners");
    assert_eq!(view["settings"]["allowedOrigins"], json!([]));
    assert_ne!(view["settings"]["limits"]["sessions"], 3, "the running limits");
    assert_eq!(view["settings"]["discovery"], json!({"depth": 1}), "discovery applies now");
    assert_eq!(daemon.running.shared.workspace.discovery().depth, 1);

    put(&daemon.paths.settings, "[[listeners]]\naddress = \"127.0.0.1:0\"\n");
    client.until_settings_changed().await;
    let view = client.result("daemon.settings", json!({})).await;
    assert_eq!(view["pendingRestart"], json!([]), "the file matches the running settings again");
}

#[tokio::test]
async fn a_listener_pinned_to_the_port_it_was_bound_to_is_unchanged() {
    let daemon = start(Some("[[listeners]]\naddress = \"127.0.0.1:0\"\n")).await;
    let mut client = connect(&daemon).await;
    let port = daemon.running.addresses[0].port();
    put(&daemon.paths.settings, &format!("[[listeners]]\naddress = \"127.0.0.1:{port}\"\n"));
    client.until_settings_changed().await;
    let view = client.result("daemon.settings", json!({})).await;
    assert_eq!(view["pendingRestart"], json!([]), "the file names the port already bound: {view}");

    let other = if port == 1 { 2 } else { 1 };
    put(&daemon.paths.settings, &format!("[[listeners]]\naddress = \"127.0.0.1:{other}\"\n"));
    client.until_settings_changed().await;
    let view = client.result("daemon.settings", json!({})).await;
    assert_eq!(view["pendingRestart"], json!(["listeners"]), "another port waits for the next start: {view}");
}

#[tokio::test]
async fn a_missing_file_reads_as_the_commented_example() {
    let daemon = start(None).await;
    let mut client = connect(&daemon).await;
    let file = client.result("daemon.settingsFile", json!({})).await;
    assert_eq!(file["path"], daemon.paths.settings.display().to_string());
    assert_eq!(file["revision"], Value::Null);
    let text = file["text"].as_str().unwrap();
    assert_eq!(text, EXAMPLE);
    assert_eq!(Settings::parse(text).unwrap(), Settings::default(), "the example parses as the defaults");
    assert!(!daemon.paths.settings.exists(), "reading writes nothing");
}

#[tokio::test]
async fn saving_refuses_invalid_text_and_a_stale_revision_and_applies_valid_text() {
    let daemon = start(Some(PROFILES)).await;
    let mut client = connect(&daemon).await;
    let file = client.result("daemon.settingsFile", json!({})).await;
    assert_eq!(file["text"], quiet(PROFILES));
    let revision = file["revision"].clone();
    assert!(revision.is_string());

    // Invalid text: -32602 with its line and column; nothing changes.
    let invalid = client.save(&new_id().to_string(), "[limits]\nsessions = 0\n", &revision).await;
    let error = &invalid["error"];
    assert_eq!(error["code"], -32602, "{invalid}");
    assert_eq!(error["data"]["kind"], "invalid");
    assert_eq!(error["data"]["retry"], "never");
    assert_eq!(error["data"]["details"]["line"], 2);
    assert_eq!(error["data"]["details"]["column"], 1);
    assert!(error["data"]["details"]["message"].as_str().unwrap().contains("sessions"), "{invalid}");
    assert_eq!(std::fs::read_to_string(&daemon.paths.settings).unwrap(), quiet(PROFILES));

    // A stale revision: conflict with the current one; nothing changes.
    let text = quiet(&format!("{PROFILES}\n[profiles.aider]\nname = \"Aider\"\nkind = \"agent\"\n"));
    let stale = client.save(&new_id().to_string(), &text, &json!("sf0")).await;
    let operation = &stale["result"]["operation"];
    assert_eq!(operation["state"], "failed", "{stale}");
    assert_eq!(operation["error"]["data"]["kind"], "conflict");
    assert_eq!(operation["error"]["data"]["details"]["revision"], revision);
    let absent = client.save(&new_id().to_string(), &text, &Value::Null).await;
    assert_eq!(absent["result"]["operation"]["error"]["data"]["details"]["revision"], revision, "null: only if absent");
    assert_eq!(std::fs::read_to_string(&daemon.paths.settings).unwrap(), quiet(PROFILES));
    assert_eq!(client.profile_ids().await, ["zsh"]);

    // Valid text at the current revision: written, applied, announced.
    let operation_id = new_id().to_string();
    let saved = client.save(&operation_id, &text, &revision).await;
    let operation = saved["result"]["operation"].clone();
    assert_eq!(operation["state"], "succeeded", "{saved}");
    let written = operation["value"]["revision"].clone();
    assert_eq!(std::fs::read_to_string(&daemon.paths.settings).unwrap(), text);
    assert_eq!(client.profile_ids().await, ["zsh", "aider"]);
    let events = client.until_settings_changed().await;
    assert_eq!(events.iter().filter(|event| event["method"] == "event.settingsChanged").count(), 1, "{events:?}");
    let file = client.result("daemon.settingsFile", json!({})).await;
    assert_eq!((file["text"].as_str(), &file["revision"]), (Some(text.as_str()), &written));

    // The same operation again: its stored outcome, nothing written.
    let again = client.save(&operation_id, &text, &revision).await;
    assert_eq!(again["result"]["operation"], operation, "the stored outcome");
    // The watcher saw the save as its own write: no second reload.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let late = client.call("connection.ping", json!({"nonce": "n"})).await;
    assert!(late.get("result").is_some());
    assert!(client.events.iter().all(|event| event["method"] != "event.settingsChanged"), "{:?}", client.events);
}

#[tokio::test]
async fn saving_a_missing_file_creates_it() {
    let daemon = start(None).await;
    let mut client = connect(&daemon).await;
    let saved = client.save(&new_id().to_string(), &quiet(PROFILES), &Value::Null).await;
    assert_eq!(saved["result"]["operation"]["state"], "succeeded", "{saved}");
    assert_eq!(std::fs::read_to_string(&daemon.paths.settings).unwrap(), quiet(PROFILES));
    assert_eq!(client.profile_ids().await, ["zsh"]);
    // Its `[env]` may hold secrets.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&daemon.paths.settings).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    }
}

/// A `settings.jsonc` left with no `settings.toml` is named, by its full
/// path, as the settings error, never read; a `settings.toml` written
/// later clears it.
#[tokio::test]
async fn a_leftover_settings_jsonc_is_reported_until_settings_toml_exists() {
    let daemon = start_beside(None, Some("{\"profiles\": {\"old\": {\"name\": \"Old\", \"kind\": \"shell\"}}}")).await;
    let mut client = connect(&daemon).await;
    let view = client.result("daemon.settings", json!({})).await;
    let message = view["error"]["message"].as_str().unwrap_or_else(|| panic!("{view}"));
    let old = daemon.paths.settings.with_file_name("settings.jsonc");
    let expected = format!("{} is no longer read; move its settings to settings.toml", old.display());
    assert_eq!(message, expected, "the old file named by its full path");
    assert_eq!((view["error"]["line"].clone(), view["error"]["column"].clone()), (json!(1), json!(1)));
    assert_eq!(client.profile_ids().await, Vec::<String>::new(), "the old file's profiles are not read");

    put(&daemon.paths.settings, PROFILES);
    client.until_settings_changed().await;
    let view = client.result("daemon.settings", json!({})).await;
    assert_eq!(view["error"], Value::Null, "{view}");
    assert_eq!(client.profile_ids().await, ["zsh"]);
}

/// A test certificate authority and a `localhost` certificate it issued,
/// written as the listener's files.
fn issue(certificate: &Path, key: &Path, name: &str) -> rustls::RootCertStore {
    let ca_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut ca = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca.distinguished_name.push(rcgen::DnType::CommonName, name);
    ca.key_usages = vec![rcgen::KeyUsagePurpose::KeyCertSign];
    let ca_certificate = ca.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(ca, ca_key);
    let node_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let node = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap().signed_by(&node_key, &issuer);
    std::fs::write(certificate, node.unwrap().pem()).unwrap();
    platform::write_private(key, node_key.serialize_pem().as_bytes()).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca_certificate.der().clone()).unwrap();
    roots
}

/// Whether a TLS client trusting only `roots` completes a handshake with
/// the listener at `address`.
async fn trusted(address: std::net::SocketAddr, roots: rustls::RootCertStore) -> bool {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let tcp = tokio::net::TcpStream::connect(address).await.unwrap();
    let name = rustls_pki_types::ServerName::try_from("localhost").unwrap();
    connector.connect(name, tcp).await.is_ok()
}

#[tokio::test]
async fn a_reload_reads_listener_certificates_again() {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let tls = std::env::temp_dir().join(format!("scryned-settings-tls-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tls);
    platform::private_dir(&tls).unwrap();
    let (certificate, key) = (tls.join("node.crt"), tls.join("node.key"));
    let first = issue(&certificate, &key, "first test CA");
    let listener = format!(
        "[[listeners]]\naddress = \"127.0.0.1:0\"\ncertificateFile = {}\nkeyFile = {}\n",
        json!(certificate.display().to_string()),
        json!(key.display().to_string())
    );
    let daemon = start(Some(&listener)).await;
    let address = daemon.running.addresses[0];
    assert!(trusted(address, first.clone()).await, "the files' certificate is served");

    // New files, then a settings change: the listener serves the new ones.
    let second = issue(&certificate, &key, "second test CA");
    let mut client = connect(&daemon).await;
    put(&daemon.paths.settings, &format!("# renewed\n{listener}"));
    client.until_settings_changed().await;
    assert!(trusted(address, second).await, "the renewed certificate is served");
    assert!(!trusted(address, first).await);
    let view = client.result("daemon.settings", json!({})).await;
    assert_eq!(view["pendingRestart"], json!([]));
    let _ = std::fs::remove_dir_all(&tls);
}

#[tokio::test]
async fn renewed_certificate_files_are_served_without_a_settings_change() {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let tls = std::env::temp_dir().join(format!("scryned-settings-tls-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tls);
    platform::private_dir(&tls).unwrap();
    let (certificate, key) = (tls.join("node.crt"), tls.join("node.key"));
    let first = issue(&certificate, &key, "first test CA");
    let listener = format!(
        "[[listeners]]\naddress = \"127.0.0.1:0\"\ncertificateFile = {}\nkeyFile = {}\n",
        json!(certificate.display().to_string()),
        json!(key.display().to_string())
    );
    let daemon = start(Some(&listener)).await;
    let address = daemon.running.addresses[0];
    assert!(trusted(address, first.clone()).await);

    // The certificate arrives before its key: the pair does not match, so
    // the old one is served until the key is there too.
    let (new_certificate, new_key) = (tls.join("new.crt"), tls.join("new.key"));
    let second = issue(&new_certificate, &new_key, "second test CA");
    std::fs::write(&certificate, std::fs::read(&new_certificate).unwrap()).unwrap();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(trusted(address, first.clone()).await, "half a renewal changes nothing");
    platform::write_private(&key, &std::fs::read(&new_key).unwrap()).unwrap();
    let started = std::time::Instant::now();
    while !trusted(address, second.clone()).await {
        assert!(started.elapsed() < RELOAD, "the renewed certificate is not served");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!trusted(address, first).await);
    let _ = std::fs::remove_dir_all(&tls);
}
