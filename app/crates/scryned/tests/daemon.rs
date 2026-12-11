//! Starting a daemon: listeners from settings, the descriptor, the writer
//! lock, and identity across restarts.

use scryned::paths::Paths;
use scryned::settings::Settings;
use scryned::{daemon, ops};

fn paths(name: &str) -> Paths {
    let root = std::env::temp_dir().join(format!("scryned-daemon-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let state = root.join("state");
    Paths {
        settings: root.join("settings.jsonc"),
        runtime: state.join("run"),
        state,
        test_trash: None,
        test_version: None,
    }
}

#[tokio::test]
async fn listeners_descriptor_lock_and_identity() {
    let paths = paths("start");
    let settings =
        Settings::parse(r#"{"listeners": [{"address": "127.0.0.1:0"}, {"address": "127.0.0.1:0"}]}"#).unwrap();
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
    let settings =
        Settings::parse(r#"{"listeners": [{"address": "192.0.2.1:0"}, {"address": "127.0.0.1:0"}]}"#).unwrap();
    let running = daemon::start(&paths, settings, ops::system_clock()).await.unwrap();
    assert_eq!(running.addresses.len(), 1);
    drop(running);
    let settings = Settings::parse(r#"{"listeners": [{"address": "192.0.2.1:0"}]}"#).unwrap();
    let refused = daemon::start(&paths, settings, ops::system_clock()).await;
    assert_eq!(refused.err().map(|error| error.kind()), Some(std::io::ErrorKind::AddrNotAvailable));
    std::fs::remove_dir_all(paths.state.parent().unwrap()).unwrap();
}
