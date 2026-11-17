//! The words a refusal reaches the person in (spec 011 R3.5).

use scryne_client::refusal_message;
use scryne_protocol::{ClientInfo, DaemonInfo, ProtocolVersion, Refuse, SessionSummary, Update, WorkspaceRef};
use uuid::Uuid;

fn refuse(daemon_version: &str, protocol: ProtocolVersion, update: Update, sessions: usize) -> Refuse {
    Refuse {
        code: "version".into(),
        message: String::new(),
        daemon: DaemonInfo { version: daemon_version.into(), build: "b".into(), protocol },
        workspace: WorkspaceRef { id: Uuid::from_u128(1), host: "ubuntu".into() },
        update,
        sessions: (0..sessions)
            .map(|n| SessionSummary {
                session_id: Uuid::from_u128(u128::try_from(n).unwrap()),
                meta: serde_json::Map::new(),
                argv: vec!["bash".into()],
                pid: 100,
            })
            .collect(),
    }
}

fn scryne(version: &str) -> ClientInfo {
    ClientInfo { name: "Scryne".into(), version: version.into() }
}

#[test]
fn an_older_daemon_names_the_file_to_update_and_its_sessions() {
    let refuse = refuse("0.8.3", ProtocolVersion::new(0, 8), Update::Daemon, 3);
    let message = refusal_message(&scryne("0.9.0"), ProtocolVersion::new(0, 9), &refuse, "~/.local/bin/scryned");
    assert_eq!(
        message,
        "This Scryne 0.9.0 speaks scryned protocol 0.9; ubuntu runs scryned 0.8.3 (protocol 0.8). \
         Update ~/.local/bin/scryned on ubuntu. 3 sessions are still running on scryned 0.8.3."
    );
}

#[test]
fn one_session_is_singular_and_none_is_not_mentioned() {
    let one = refuse("0.8.3", ProtocolVersion::new(0, 8), Update::Daemon, 1);
    let message = refusal_message(&scryne("0.9.0"), ProtocolVersion::new(0, 9), &one, "scryned");
    assert!(message.ends_with("Update scryned on ubuntu. 1 session is still running on scryned 0.8.3."), "{message}");
    let none = refuse("0.8.3", ProtocolVersion::new(0, 8), Update::Daemon, 0);
    let message = refusal_message(&scryne("0.9.0"), ProtocolVersion::new(0, 9), &none, "scryned");
    assert!(message.ends_with("Update scryned on ubuntu."), "{message}");
}

#[test]
fn a_newer_daemon_asks_the_client_to_update() {
    let refuse = refuse("1.0.0", ProtocolVersion::new(1, 0), Update::Client, 0);
    let client = ClientInfo { name: "scry".into(), version: "0.9.0".into() };
    let message = refusal_message(&client, ProtocolVersion::new(0, 9), &refuse, "scryned");
    assert_eq!(
        message,
        "This scry 0.9.0 speaks scryned protocol 0.9; ubuntu runs scryned 1.0.0 (protocol 1.0). Update scry."
    );
}
