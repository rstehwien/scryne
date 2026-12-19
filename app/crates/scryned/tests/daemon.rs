//! Starting a daemon: listeners from settings, the descriptor, the writer
//! lock, and identity across restarts.

use scryned::paths::Paths;
use scryned::settings::{Settings, to_toml};
use scryned::{daemon, ops};
use serde_json::{Value, json};

/// Settings from their JSON object, written as TOML and read back, with
/// profile detection off: no program of the developer's is listed.
fn settings(value: &Value) -> Settings {
    let mut value = value.clone();
    value["profileDetection"] = json!({"enabled": false});
    Settings::parse(&to_toml(&value)).unwrap()
}

fn paths(name: &str) -> Paths {
    let root = std::env::temp_dir().join(format!("scryned-daemon-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let state = root.join("state");
    Paths {
        settings: root.join("settings.toml"),
        runtime: state.join("run"),
        state,
        test_trash: None,
        test_version: None,
        test_program_version: None,
        test_opener: None,
        test_no_desktop: false,
        test_hide_tools: Vec::new(),
        test_reads: None,
    }
}

#[tokio::test]
async fn listeners_descriptor_lock_and_identity() {
    let paths = paths("start");
    let settings = settings(&json!({"listeners": [{"address": "127.0.0.1:0"}, {"address": "127.0.0.1:0"}]}));
    let first = daemon::start(&paths, settings.clone(), ops::system_clock()).await.unwrap();
    assert_eq!(first.addresses.len(), 2, "every listener in settings is bound");
    let descriptor = daemon::read_descriptor(&paths).unwrap();
    assert_eq!(Some(&descriptor), first.descriptor.as_ref());
    assert_eq!(daemon::url_address(&descriptor.url), Some(first.addresses[0]), "the first loopback listener");
    assert_eq!(daemon::answering(&paths), Some(descriptor.clone()));

    let second = daemon::start(&paths, settings.clone(), ops::system_clock()).await;
    assert_eq!(
        second.err().map(|error| error.kind()),
        Some(std::io::ErrorKind::AlreadyExists),
        "one daemon per workspace"
    );

    drop(first);
    let again = daemon::start(&paths, settings, ops::system_clock()).await.unwrap();
    let restarted = again.descriptor.clone().unwrap();
    assert_eq!(restarted.workspace_id, descriptor.workspace_id, "the workspace outlives a restart");
    assert_ne!(restarted.incarnation, descriptor.incarnation, "each start is a new incarnation");
    assert_eq!(restarted.spki_sha256, descriptor.spki_sha256, "the key outlives a restart");
    drop(again);
    std::fs::remove_dir_all(paths.state.parent().unwrap()).unwrap();
}

#[tokio::test]
async fn a_listener_that_cannot_bind_is_skipped_but_none_is_an_error() {
    let paths = paths("bind");
    let settings = settings(&json!({"listeners": [{"address": "192.0.2.1:0"}, {"address": "127.0.0.1:0"}]}));
    let running = daemon::start(&paths, settings, ops::system_clock()).await.unwrap();
    assert_eq!(running.addresses.len(), 1);
    drop(running);
    let settings = self::settings(&json!({"listeners": [{"address": "192.0.2.1:0"}]}));
    let refused = daemon::start(&paths, settings, ops::system_clock()).await;
    assert_eq!(refused.err().map(|error| error.kind()), Some(std::io::ErrorKind::AddrNotAvailable));
    std::fs::remove_dir_all(paths.state.parent().unwrap()).unwrap();
}

/// A daemon reads `settings.toml` at start; a file it refuses stops the
/// start, and the error names the file, line and column.
#[tokio::test]
async fn a_daemon_starts_from_settings_toml_and_an_invalid_one_stops_the_start() {
    let paths = paths("toml");
    std::fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
    assert!(paths.settings.ends_with("settings.toml"));
    std::fs::write(&paths.settings, "# two loopback listeners\nprofileDetection.enabled = false\n\n[[listeners]]\naddress = \"127.0.0.1:0\"\n\n[[listeners]]\naddress = \"127.0.0.1:0\"\n").unwrap();
    let running = daemon::start_from_file(&paths, ops::system_clock()).await.unwrap();
    assert_eq!(running.addresses.len(), 2, "both listeners in the file are bound");
    drop(running);

    std::fs::write(&paths.settings, "[[listeners]]\naddress = \"127.0.0.1:0\"\n\n[limits]\nsessions = -1\n").unwrap();
    let refused =
        daemon::start_from_file(&paths, ops::system_clock()).await.err().expect("an invalid file stops the start");
    assert_eq!(refused.kind(), std::io::ErrorKind::InvalidData);
    let message = refused.to_string();
    let at = format!("{}:5:1: ", paths.settings.display());
    assert!(message.starts_with(&at) && message.contains("sessions"), "{message}");
    std::fs::remove_dir_all(paths.state.parent().unwrap()).unwrap();
}

/// `daemonVersion` in `connection.initialize`'s result, for a daemon
/// started with `paths`.
async fn daemon_version(paths: &Paths) -> String {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    scryned::platform::private_dir(&paths.state).unwrap();
    let mut store = scryned::credentials::Store::open(&paths.state, 64).unwrap();
    let now = scryne_protocol::types::Time::from_unix_millis(ops::system_clock()());
    let secret = store
        .issue(
            scryned::server::new_id(),
            "test",
            scryne_protocol::methods::CredentialSource::Cli,
            now,
            scryned::server::random32(),
        )
        .unwrap();
    drop(store);
    let running = daemon::start(paths, settings(&json!({})), ops::system_clock()).await.unwrap();
    let (client, server_side) = tokio::io::duplex(1 << 20);
    let shared = std::sync::Arc::clone(&running.shared);
    tokio::spawn(scryned::server::upgrade(shared, server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let initialize = json!({"jsonrpc":"2.0","id":"q1","method":"connection.initialize","params":{
        "version":{"major":0,"minor":4},"workspaceId":running.shared.workspace_id,
        "client":{"installationId":"i1","instanceId":"r1","name":"test","version":"0","kind":"cli","profile":"light"},
        "auth":{"kind":"token","secret":secret}}});
    ws.send(Message::Text(initialize.to_string().into())).await.unwrap();
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => {
                let reply: Value = serde_json::from_str(text.as_str()).unwrap();
                if reply["id"] == "q1" {
                    drop(running);
                    return reply["result"]["daemonVersion"].as_str().unwrap_or_else(|| panic!("{reply}")).to_string();
                }
            }
            Some(Ok(_)) => {}
            other => panic!("transport ended: {other:?}"),
        }
    }
}

/// `daemonVersion` is this build's version, or the one
/// `SCRYNED_TEST_VERSION` names, so a test sees an older daemon beside a
/// newer `scryned` without another build.
#[tokio::test]
async fn daemon_version_is_this_builds_unless_the_seam_names_another() {
    let own = paths("version");
    assert_eq!(daemon_version(&own).await, env!("CARGO_PKG_VERSION"));
    let claimed = Paths { test_program_version: Some("0.3.9".into()), ..paths("claimed") };
    assert_eq!(daemon_version(&claimed).await, "0.3.9");
    std::fs::remove_dir_all(own.state.parent().unwrap()).unwrap();
    std::fs::remove_dir_all(claimed.state.parent().unwrap()).unwrap();
}
