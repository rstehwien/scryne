//! `scry` against an in-process daemon, a fake daemon that drops a reply,
//! and (on Linux) a daemon it starts itself.

use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_integration_tests::watch::bare;
use scryne_integration_tests::{
    Forwarder, Spawned, Watched, World, appears, code, err, fields, git, out, scryned, serve, settings,
};
#[cfg(unix)]
use scryne_integration_tests::{find, require::skip, scry};
use scryne_protocol::descriptor::Descriptor;
use scryne_protocol::types::{Id, Time, VERSION};
use scryned::{daemon, ops, platform, tls};
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Callback, ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::HeaderValue;

#[test]
fn login_tokens_and_operations() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    let workspace = world.descriptor().workspace_id;

    let login = world.scry(&["login"], &format!("{secret}\n"));
    assert_eq!(code(&login), 0, "{}", err(&login));
    assert_eq!(out(&login), format!("local\t{}\n", workspace.as_str()));
    let profiles = std::fs::read_to_string(world.client.join("profiles.json")).unwrap();
    assert!(!profiles.contains(&secret), "profiles never hold a secret");

    let issued = world.scry(&["token", "issue", "--label", "laptop"], "");
    assert_eq!(code(&issued), 0, "{}", err(&issued));
    let issued = out(&issued);
    let [laptop_id, laptop_secret] = issued.lines().collect::<Vec<_>>()[..] else { panic!("{issued}") };

    let list = world.scry(&["token", "list"], "");
    assert_eq!(code(&list), 0, "{}", err(&list));
    let list = out(&list);
    assert!(list.lines().any(|line| line.starts_with(laptop_id) && line.ends_with("laptop\tissued\tlive")), "{list}");
    assert!(!list.contains(laptop_secret) && !list.contains(&secret));

    // As Windows PowerShell pipes it on a UTF-8 console: a byte-order mark
    // first and CRLF last.
    let piped = world.scry(&["login", "laptop"], &format!("\u{feff}{laptop_secret}\r\n"));
    assert_eq!(code(&piped), 0, "{}", err(&piped));
    assert_eq!(code(&world.scry(&["use", "local"], "")), 0);
    let revoked = world.scry(&["token", "revoke", laptop_id], "");
    assert_eq!((code(&revoked), out(&revoked)), (0, format!("{laptop_id}\n")), "{}", err(&revoked));
    let version = world.scry(&["--connection", "laptop", "version"], "");
    assert_eq!(code(&version), 0);
    assert!(out(&version).contains("scryned\tunreachable: Authentication failed"), "{}", out(&version));
    let version = world.scry(&["version"], "");
    assert!(out(&version).contains(&format!("protocol 0.4\tworkspace {}", workspace.as_str())), "{}", out(&version));

    // Revoking the token a profile connects with succeeds; the connection
    // closes after the reply.
    let issued = world.scry(&["token", "issue", "--label", "self"], "");
    let issued = out(&issued);
    let [self_id, self_secret] = issued.lines().collect::<Vec<_>>()[..] else { panic!("{issued}") };
    assert_eq!(code(&world.scry(&["login", "self"], &format!("{self_secret}\n"))), 0);
    assert_eq!(code(&world.scry(&["use", "local"], "")), 0);
    let revoked = world.scry(&["--connection", "self", "token", "revoke", self_id], "");
    assert_eq!((code(&revoked), out(&revoked)), (0, format!("{self_id}\n")), "{}", err(&revoked));
    let version = world.scry(&["--connection", "self", "version"], "");
    assert!(out(&version).contains("scryned\tunreachable: Authentication failed"), "{}", out(&version));

    let missing = world.scry(&["op", "get", "opNever"], "");
    assert_eq!((code(&missing), out(&missing)), (3, "opNever\n".to_string()));
    assert_eq!(code(&world.scry(&["use", "nobody"], "")), 1);
    assert_eq!(code(&world.scry(&["token", "frobnicate"], "")), 2);
    assert_eq!(code(&world.scry(&["login", "bad/name"], "")), 2);
}

/// A settings file that does not parse never keeps a token from being
/// revoked. It refuses a new one, whose limit the file sets.
#[test]
fn tokens_are_listed_and_revoked_whatever_the_settings_file_says() {
    let world = World::new();
    world.mint();
    let second = world.mint();
    std::fs::write(&world.paths.settings, "broken = = 1\n").unwrap();
    let token = |args: &[&str]| {
        let mut command = std::process::Command::new(scryned());
        command.arg("token").args(args);
        world.env(&mut command);
        command.output().unwrap()
    };
    let list = token(&["list"]);
    assert_eq!(code(&list), 0, "{}", err(&list));
    let listed = out(&list);
    let ids: Vec<&str> = listed.lines().map(|line| line.split('\t').next().unwrap()).collect();
    assert_eq!(ids.len(), 2, "{listed}");
    assert!(!listed.contains(&second));
    let revoked = token(&["revoke", ids[0]]);
    assert_eq!((code(&revoked), out(&revoked)), (0, format!("revoked {}\n", ids[0])), "{}", err(&revoked));
    let all = token(&["revoke", "--all"]);
    assert_eq!((code(&all), out(&all)), (0, "revoked 1\n".to_string()), "{}", err(&all));
    let list = token(&["list"]);
    assert!(out(&list).lines().all(|line| line.ends_with("revoked")), "{}", out(&list));
    let new = token(&["new", "--label", "x"]);
    assert_eq!((code(&new), out(&new)), (1, String::new()));
    assert!(err(&new).contains("settings.toml"), "{}", err(&new));
}

/// `scry version` names the Git program the daemon runs, here the one its
/// `git.path` setting gives.
#[test]
fn version_prints_the_daemons_git_path_and_version() {
    let world = World::new();
    let git = scryne_integration_tests::find("git", &[]).expect("git on PATH, as the Git tests need");
    let path = Value::String(git.display().to_string());
    let text = format!("{}\n[git]\npath = {path}\n", scryne_integration_tests::world::SETTINGS);
    let _daemon = serve(&world, scryned::settings::Settings::parse(&text).unwrap());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let version = world.scry(&["version"], "");
    assert_eq!(code(&version), 0, "{}", err(&version));
    let line = out(&version).lines().find(|line| line.starts_with("git\t")).map(str::to_string);
    let line = line.unwrap_or_else(|| panic!("no git line: {}", out(&version)));
    let fields: Vec<&str> = line.split('\t').collect();
    assert_eq!(fields[1], git.display().to_string(), "{line}");
    assert!(fields[2].starts_with("git version"), "{line}");
}

/// Each version command prints the protocol it speaks: `scry --version`,
/// `scryned version` and `scry version`, whose daemon line gives the
/// daemon's version and protocol.
#[test]
fn the_version_commands_print_the_protocol() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    assert_eq!(code(&world.scry(&["login"], &format!("{}\n", world.mint()))), 0);
    let flag = world.scry(&["--version"], "");
    assert_eq!(code(&flag), 0, "{}", err(&flag));
    assert!(out(&flag).starts_with(&format!("scry 0.1.0 (protocol {VERSION}, build ")), "{}", out(&flag));
    let mut command = std::process::Command::new(scryned());
    world.env(&mut command);
    let daemon = command.arg("version").output().unwrap();
    assert_eq!(code(&daemon), 0, "{}", err(&daemon));
    assert!(out(&daemon).starts_with(&format!("scryned 0.4.0 (protocol {VERSION}, build ")), "{}", out(&daemon));
    let version = world.scry_ok(&["version"], "");
    let lines: Vec<String> = out(&version).lines().map(str::to_string).collect();
    assert_eq!(lines[0], format!("scry\t0.1.0\tprotocol {VERSION}"), "{lines:?}");
    let workspace = world.descriptor().workspace_id;
    assert_eq!(lines[1], format!("scryned\t0.4.0\tprotocol {VERSION}\tworkspace {}", workspace.as_str()), "{lines:?}");
    assert!(!out(&version).contains("note\t"), "SCRYNED_BIN names no program: {lines:?}");
}

/// Install 2 for `scry version`: through the local route, a `scryned`
/// beside `scry` newer than the running daemon, of its protocol, names
/// `scry daemon retire`; the same version names nothing. Through a remote
/// route it compares nothing. `SCRYNED_TEST_VERSION` reaches only the
/// `scryned version` that `scry` runs; the daemon stays 0.4.0.
#[test]
fn version_names_retire_when_a_newer_scryned_is_installed() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    assert_eq!(code(&world.scry(&["login"], &format!("{}\n", world.mint()))), 0);
    let built = scryned();
    let newer = [("SCRYNED_BIN", built.as_os_str()), ("SCRYNED_TEST_VERSION", std::ffi::OsStr::new("0.4.9"))];
    let version = world.scry_with(&["version"], "", &newer);
    assert_eq!(code(&version), 0, "{}", err(&version));
    let said = out(&version);
    let notes: Vec<&str> = said.lines().filter(|line| line.starts_with("note\t")).collect();
    assert_eq!(notes.len(), 1, "{}", out(&version));
    assert!(notes[0].contains("scryned 0.4.9 is installed and the running daemon is 0.4.0"), "{}", notes[0]);
    assert!(notes[0].contains("`scry daemon retire --rev REV`") && !notes[0].contains("stop"), "{}", notes[0]);

    let same = world.scry_with(&["version"], "", &[("SCRYNED_BIN", built.as_os_str())]);
    assert_eq!(code(&same), 0, "{}", err(&same));
    assert!(!out(&same).contains("note\t"), "{}", out(&same));

    let descriptor = world.descriptor();
    let pin = serde_json::to_value(descriptor.spki_sha256).unwrap();
    let pin = format!("sha256:{}", pin.as_str().unwrap());
    let workspace = descriptor.workspace_id.as_str().to_string();
    let login = ["login", "remote", "--url", &descriptor.url, "--workspace", &workspace, "--pin", &pin];
    let remote = world.scry(&login, &format!("{}\n", world.mint()));
    assert_eq!(code(&remote), 0, "{}", err(&remote));
    let version = world.scry_with(&["--connection", "remote", "version"], "", &newer);
    assert_eq!(code(&version), 0, "{}", err(&version));
    assert!(out(&version).contains(&format!("protocol {VERSION}\tworkspace {workspace}")), "{}", out(&version));
    assert!(!out(&version).contains("note\t"), "a remote route compares nothing: {}", out(&version));
}

/// Install 3 for `scry version`: a running daemon of another protocol is
/// unreachable, and a note names `scry daemon retire` and
/// `scry daemon stop`.
#[test]
fn version_names_retire_and_stop_when_the_daemon_speaks_another_protocol() {
    let mut world = World::new();
    let daemon = serve(&world, settings());
    assert_eq!(code(&world.scry(&["login"], &format!("{}\n", world.mint()))), 0);
    drop(daemon);
    world.paths.test_version = Some(scryne_protocol::types::Version { major: 0, minor: 2 });
    let _older = serve(&world, settings());
    let built = scryned();
    let version = world.scry_with(&["version"], "", &[("SCRYNED_BIN", built.as_os_str())]);
    assert_eq!(code(&version), 0, "{}", err(&version));
    let said = out(&version);
    assert!(said.contains("scryned\tunreachable: this scry speaks protocol 0.4 and the daemon protocol 0.2"), "{said}");
    let note = said.lines().find(|line| line.starts_with("note\t")).unwrap_or_else(|| panic!("no note: {said}"));
    assert!(note.contains("the running scryned speaks protocol 0.2 and this scry 0.4"), "{note}");
    assert!(note.contains("`scry daemon retire --rev REV`") && note.contains("`scry daemon stop --rev REV"), "{note}");
}

/// Versions 1 (022 questions 03, 4): with no profile, `scry version` reads
/// only this machine's daemon descriptor. An older daemon of this protocol
/// is not named, though a newer `scryned` is beside `scry`; a daemon of
/// another protocol is.
#[test]
fn version_with_no_profile_names_only_a_daemon_of_another_protocol() {
    let mut world = World::new();
    let daemon = serve(&world, settings());
    let built = scryned();
    let newer = [("SCRYNED_BIN", built.as_os_str()), ("SCRYNED_TEST_VERSION", std::ffi::OsStr::new("0.4.9"))];
    let version = world.scry_with(&["version"], "", &newer);
    assert_eq!(code(&version), 0, "{}", err(&version));
    assert!(out(&version).contains("scryned\tunreachable"), "no profile: {}", out(&version));
    assert!(!out(&version).contains("note\t"), "an older daemon of this protocol is not named: {}", out(&version));

    drop(daemon);
    world.paths.test_version = Some(scryne_protocol::types::Version { major: 0, minor: 2 });
    let _older = serve(&world, settings());
    let version = world.scry_with(&["version"], "", &[("SCRYNED_BIN", built.as_os_str())]);
    assert_eq!(code(&version), 0, "{}", err(&version));
    let note = out(&version).lines().find(|line| line.starts_with("note\t")).map(str::to_string);
    let note = note.unwrap_or_else(|| panic!("no note: {}", out(&version)));
    assert!(note.contains("the running scryned speaks protocol 0.2 and this scry 0.4"), "{note}");
}

/// Versions 1 (022 questions 03, 4): through a remote route `scry version`
/// reads nothing on this machine, so a daemon of another protocol here,
/// which the remote route cannot reach either, is not named.
#[test]
fn version_through_a_remote_route_reads_nothing_on_this_machine() {
    let mut world = World::new();
    let daemon = serve(&world, settings());
    assert_eq!(code(&world.scry(&["login"], &format!("{}\n", world.mint()))), 0);
    let descriptor = world.descriptor();
    let pin = serde_json::to_value(descriptor.spki_sha256).unwrap();
    let pin = format!("sha256:{}", pin.as_str().unwrap());
    let workspace = descriptor.workspace_id.as_str().to_string();
    let login = ["login", "remote", "--url", &descriptor.url, "--workspace", &workspace, "--pin", &pin];
    let remote = world.scry(&login, &format!("{}\n", world.mint()));
    assert_eq!(code(&remote), 0, "{}", err(&remote));

    drop(daemon);
    world.paths.test_version = Some(scryne_protocol::types::Version { major: 0, minor: 2 });
    let _other = serve(&world, settings());
    let built = scryned();
    let local = world.scry_with(&["--connection", "local", "version"], "", &[("SCRYNED_BIN", built.as_os_str())]);
    assert!(out(&local).contains("note\t"), "the local route names it: {}", out(&local));
    let version = world.scry_with(&["--connection", "remote", "version"], "", &[("SCRYNED_BIN", built.as_os_str())]);
    assert_eq!(code(&version), 0, "{}", err(&version));
    assert!(out(&version).contains("scryned\tunreachable"), "{}", out(&version));
    assert!(!out(&version).contains("note\t"), "a remote route reads nothing here: {}", out(&version));
}

/// The `scry` command lines a `note` line of `said` names in backquotes.
fn noted_commands(said: &str) -> Vec<String> {
    let notes = said.lines().filter(|line| line.starts_with("note\t"));
    let quoted = notes.flat_map(|note| note.split('`').skip(1).step_by(2).map(str::to_string).collect::<Vec<_>>());
    quoted.filter(|quoted| quoted.starts_with("scry ")).collect()
}

/// 022 Phase 13, from walkthrough 17.2: every `scry` command a `scry
/// version` note names, for an older daemon and for one of another
/// protocol, runs as written: `scry daemon retire` and `stop` with the
/// `--rev` they require, after the `scry daemon inspect` that shows it.
#[test]
fn the_commands_version_notes_name_parse_as_written() {
    let mut world = World::new();
    let daemon = serve(&world, settings());
    assert_eq!(code(&world.scry(&["login"], &format!("{}\n", world.mint()))), 0);
    let built = scryned();
    let newer = [("SCRYNED_BIN", built.as_os_str()), ("SCRYNED_TEST_VERSION", std::ffi::OsStr::new("0.4.9"))];
    let older = out(&world.scry_with(&["version"], "", &newer));
    drop(daemon);
    world.paths.test_version = Some(scryne_protocol::types::Version { major: 0, minor: 2 });
    let _other = serve(&world, settings());
    let other = out(&world.scry_with(&["version"], "", &[("SCRYNED_BIN", built.as_os_str())]));
    for said in [older, other] {
        let commands = noted_commands(&said);
        assert!(commands.iter().any(|command| command.starts_with("scry daemon retire")), "{said}");
        for command in commands {
            let args: Vec<&str> = command.split_whitespace().skip(1).collect();
            assert_eq!(scry::cli::parses(&args), Ok(()), "{command}");
        }
    }
}

#[test]
fn roots_projects_and_inspect() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = world.root.join("work");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();

    let added = world.scry(&["root", "add", dir.to_str().unwrap()], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    let root = fields(&added);
    // Shown without the `\\?\` prefix Windows canonical paths carry.
    let shown = dir.to_str().unwrap().trim_start_matches(r"\\?\");
    assert_eq!((root[2].as_str(), root[3].as_str()), (shown, "present"));
    assert_eq!(out(&world.scry(&["root", "list"], "")), out(&added));

    let project = world.scry(&["project", "add", "scryne", "--root", &root[0]], "");
    assert_eq!(code(&project), 0, "{}", err(&project));
    let project = fields(&project);
    assert_eq!((project[2].as_str(), project[3].clone()), ("scryne", format!("root:{}", root[0])));

    let stale = world.scry(&["project", "set", &project[0], "--rev", "-rvOld", "--name", "x"], "");
    assert_eq!(code(&stale), 1, "a revision the user did not observe: {}", err(&stale));
    let renamed = world.scry(&["project", "set", &project[0], "--rev", &project[1], "--name", "renamed"], "");
    assert_eq!(code(&renamed), 0, "{}", err(&renamed));
    let renamed = fields(&renamed);
    assert_eq!((renamed[2].as_str(), renamed[3].as_str()), ("renamed", project[3].as_str()), "items kept");

    let used = world.scry(&["root", "remove", &root[0], "--rev", &root[1]], "");
    assert_eq!(code(&used), 1);
    assert!(err(&used).contains("project uses this root"), "{}", err(&used));
    assert_eq!(code(&world.scry(&["project", "remove", &project[0], "--rev", &renamed[1]], "")), 0);
    assert_eq!(out(&world.scry(&["project", "list"], "")), "");
    assert_eq!(code(&world.scry(&["root", "remove", &root[0], "--rev", &root[1]], "")), 0);
    assert!(dir.exists());

    let inspected = world.scry(&["daemon", "inspect"], "");
    assert_eq!(code(&inspected), 0, "{}", err(&inspected));
    let inspect = out(&inspected);
    let keys: Vec<&str> = inspect.lines().map(|line| line.split('\t').next().unwrap()).collect();
    assert_eq!(keys, ["state", "revision", "sessions", "operations"]);
    assert!(inspect.starts_with("state\trunning\n"));
}

#[test]
fn untrusted_descriptors_fail_before_any_secret_is_sent() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let good = world.descriptor();

    let mut wrong_key = good.clone();
    wrong_key.spki_sha256 = scryne_protocol::types::Digest::of(b"another key");
    world.write_descriptor(&wrong_key);
    let refused = world.scry(&["token", "list"], "");
    assert_eq!(code(&refused), 1);
    assert!(err(&refused).contains("TLS"), "{}", err(&refused));

    let mut elsewhere = good.clone();
    elsewhere.workspace_id = Id::new("wOther").unwrap();
    world.write_descriptor(&elsewhere);
    let refused = world.scry(&["token", "list"], "");
    assert_eq!(code(&refused), 1);
    assert!(err(&refused).contains("nothing was sent"), "{}", err(&refused));

    world.write_descriptor(&good);
    assert_eq!(code(&world.scry(&["token", "list"], "")), 0);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(world.paths.descriptor(), std::fs::Permissions::from_mode(0o644)).unwrap();
        let refused = world.scry(&["token", "list"], "");
        assert_eq!(code(&refused), 1);
        assert!(err(&refused).contains("not trusted"), "{}", err(&refused));
        assert!(!err(&refused).contains("cannot start"), "an untrusted descriptor starts nothing");
    }
}

/// The fake daemon's upgrade: it always speaks `scryne.rpc`.
struct Subprotocol;

impl Callback for Subprotocol {
    fn on_request(self, _: &Request, mut response: Response) -> Result<Response, ErrorResponse> {
        response.headers_mut().insert("sec-websocket-protocol", HeaderValue::from_static("scryne.rpc"));
        Ok(response)
    }
}

/// A daemon that answers initialize and lookups, and with `root` a
/// snapshot holding that one root, and drops the connection on any other
/// request.
fn fake(world: &World, root: Option<&Path>) -> std::thread::JoinHandle<()> {
    let root = root.map(|root| root.to_str().unwrap().trim_start_matches(r"\\?\").to_string());
    platform::private_dir(&world.paths.state).unwrap();
    platform::private_dir(&world.paths.runtime).unwrap();
    let now = Time::from_unix_millis(ops::system_clock()());
    let identity = tls::generated(&world.paths.state, &["127.0.0.1".to_string()], &now).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    world.write_descriptor(&Descriptor {
        workspace_id: Id::new("wFake").unwrap(),
        incarnation: Id::new("iFake").unwrap(),
        version: VERSION,
        url: daemon::url(address),
        spki_sha256: identity.pin(),
    });
    let acceptor = tokio_rustls::TlsAcceptor::from(identity.server_config().unwrap());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async move {
            listener.set_nonblocking(true).unwrap();
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            loop {
                let Ok(Ok((tcp, _))) = tokio::time::timeout(Duration::from_secs(20), listener.accept()).await else {
                    return;
                };
                let Ok(tls) = acceptor.accept(tcp).await else { continue };
                let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tls, Subprotocol).await else { continue };
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let request: Value = serde_json::from_str(text.as_str()).unwrap();
                    let result = match request["method"].as_str().unwrap() {
                        "connection.initialize" => json!({"version":VERSION,
                            "workspaceId":"wFake","incarnation":"iFake","connectionId":"c1","credentialId":"cr",
                            "daemonVersion":"0","platform":"linux","state":"running",
                            "limits":scryne_protocol::Limits::default()}),
                        "operation.get" => json!({"operation": null}),
                        "state.subscribe" if root.is_some() => json!({"subscriptionId":"s1","mode":"snapshot",
                            "sequence":"1","snapshotId":"snap1"}),
                        "state.page" if root.is_some() => json!({"rows":[{"kind":"root","id":"rFake",
                            "revision":"v1","value":{"displayPath":root}}],"nextCursor":null,"sequence":"1"}),
                        "state.ready" if root.is_some() => json!({"ready": true}),
                        _ => break,
                    };
                    let reply = json!({"jsonrpc":"2.0","id":request["id"],"result":result});
                    ws.send(Message::Text(reply.to_string().into())).await.unwrap();
                }
            }
        });
    })
}

fn pending(world: &World) -> Vec<Value> {
    match platform::read_private(&world.client.join("pending.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap(),
        Err(_) => Vec::new(),
    }
}

#[test]
fn a_lost_reply_is_an_unknown_outcome_looked_up_and_never_replayed() {
    let world = World::new();
    let _fake = fake(&world, None);
    assert_eq!(code(&world.scry(&["login"], "any\n")), 0);
    let issued = world.scry(&["token", "issue", "--label", "x"], "");
    assert_eq!(code(&issued), 3, "{}", err(&issued));
    let operation_id = out(&issued).trim().to_string();
    assert!(err(&issued).contains(&format!("scry op get {operation_id}")), "{}", err(&issued));
    let records = pending(&world);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["operationId"], operation_id.as_str());
    assert_eq!(records[0]["method"], "credential.issue");

    // The next command looks the record up first; the fake has no record,
    // so it never arrived, and it is reported rather than resent.
    let looked_up = world.scry(&["op", "get", "opOther"], "");
    assert!(err(&looked_up).contains(&format!("{operation_id} (credential.issue) never reached the daemon")));
    assert_eq!(pending(&world), Vec::<Value>::new());
}

/// Launching through the real `scryned` binary; Linux finds the detached
/// daemon by its environment to stop it.
#[cfg(target_os = "linux")]
mod launcher {
    use scryne_integration_tests::{scryned, stop_detached};

    use super::*;

    #[test]
    fn login_starts_a_missing_daemon() {
        let world = World::new();
        let scryned = scryned();
        let secret = world.mint();
        let login = world.scry_with(&["login"], &format!("{secret}\n"), &[("SCRYNED_BIN", scryned.as_os_str())]);
        let started = world.paths.descriptor().exists();
        let listed = world.scry(&["token", "list"], "");
        assert!(stop_detached(&world.paths.state), "the daemon removes its descriptor at SIGTERM");
        assert_eq!(code(&login), 0, "{}", err(&login));
        assert!(started);
        assert_eq!(code(&listed), 0, "{}", err(&listed));
    }
}

/// `--profile` on `new` names a launch profile; the connection profile is
/// `--connection`, so the two never take each other's value.
#[cfg(unix)]
#[test]
fn new_by_launch_profile_beside_a_connection_profile() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize(&world.root).unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let created =
        world.scry(&["--connection", "local", "new", "--profile", "shell", "--cwd", dir.to_str().unwrap()], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!((listed[0].as_str(), listed[2].as_str()), (session.as_str(), "running"));
}

/// `scry profiles` lists every launch profile, the settings file's first:
/// ID, name, kind, origin and the program a detected one resolved to. The
/// daemon detects only in a folder of fixtures, the login `PATH` its
/// settings give.
#[test]
fn profiles_prints_each_profiles_origin_and_path() {
    let world = World::new();
    let bin = world.root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let codex = bin.join(if cfg!(windows) { "codex.exe" } else { "codex" });
    std::fs::write(&codex, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let text = scryned::settings::to_toml(&json!({
        "env": {"PATH": bin.display().to_string(), "SHELL": bin.join("no-login-shell").display().to_string()},
        "profiles": {"shell": {"name": "Shell", "kind": "shell"}},
    }));
    let _daemon = serve(&world, scryned::settings::Settings::parse(&text).unwrap());
    world.login();
    let expected =
        ["shell\tShell\tshell\tsettings\t-".to_string(), format!("codex\tCodex\tagent\tdetected\t{}", codex.display())];
    // Detection follows the login environment's capture.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let listed = out(&world.scry_ok(&["profiles"], ""));
        let lines: Vec<&str> = listed.lines().collect();
        if lines == expected {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{listed}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// An empty executable file `name` (`name.exe` on Windows) in `bin`.
fn fixture_program(bin: &Path, name: &str) -> PathBuf {
    let path = bin.join(if cfg!(windows) { format!("{name}.exe") } else { name.to_string() });
    std::fs::write(&path, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

/// 022 Phase 09: `scry profiles --detect` asks the daemon to detect again,
/// so an agent put on its login `PATH` after it started is printed as
/// `added`, then listed; one taken away is `removed`. The daemon detects
/// only in a folder of fixtures.
#[test]
fn profiles_detect_prints_what_appeared_and_went_then_lists() {
    let world = World::new();
    let bin = world.root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let codex = fixture_program(&bin, "codex");
    let text = scryned::settings::to_toml(&json!({
        "env": {"PATH": bin.display().to_string(), "SHELL": bin.join("no-login-shell").display().to_string()},
        "profiles": {"shell": {"name": "Shell", "kind": "shell"}},
    }));
    let _daemon = serve(&world, scryned::settings::Settings::parse(&text).unwrap());
    world.login();
    let shell = "shell\tShell\tshell\tsettings\t-".to_string();
    let codex_line = format!("codex\tCodex\tagent\tdetected\t{}", codex.display());
    // Detection at start follows the login environment's capture.
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let listed = out(&world.scry_ok(&["profiles"], ""));
        if listed.lines().collect::<Vec<_>>() == [shell.as_str(), codex_line.as_str()] {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{listed}");
        std::thread::sleep(Duration::from_millis(100));
    }

    let claude = fixture_program(&bin, "claude");
    let listed = out(&world.scry_ok(&["profiles"], ""));
    assert!(!listed.contains("claude"), "not before it detects again:\n{listed}");
    let claude_line = format!("claude\tClaude Code\tagent\tdetected\t{}", claude.display());
    let detected = out(&world.scry_ok(&["profiles", "--detect"], ""));
    assert_eq!(detected.lines().collect::<Vec<_>>(), ["added\tclaude", &shell, &claude_line, &codex_line]);

    std::fs::remove_file(&codex).unwrap();
    let detected = out(&world.scry_ok(&["profiles", "--detect"], ""));
    assert_eq!(detected.lines().collect::<Vec<_>>(), ["removed\tcodex", &shell, &claude_line]);
    let detected = out(&world.scry_ok(&["profiles", "--detect"], ""));
    assert_eq!(detected.lines().collect::<Vec<_>>(), [&shell, &claude_line], "nothing changed");
}

/// Another spelling of a root's directory: on Unix a link to it, as macOS's
/// `/tmp` is to `/private/tmp`; on Windows the path in other case, as an
/// 8.3 short name is another spelling of a long one.
fn alias_of(world: &World, dir: &Path) -> PathBuf {
    #[cfg(unix)]
    {
        let alias = world.root.join("alias");
        std::os::unix::fs::symlink(dir, &alias).unwrap();
        alias
    }
    #[cfg(windows)]
    {
        let _ = world;
        PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\").to_uppercase())
    }
}

#[test]
fn new_finds_the_root_of_another_spelling_of_its_directory() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        dir
    })
    .unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let alias = alias_of(&world, &dir).join("sub");
    let program: &[&str] = if cfg!(windows) { &["cmd.exe", "/d", "/k"] } else { &["/bin/sh", "-c", "exec cat"] };
    let mut args = vec!["new", "--cwd", alias.to_str().unwrap(), "--"];
    args.extend(program);
    let created = world.scry(&args, "");
    assert_eq!(code(&created), 0, "{}", err(&created));
}

#[cfg(unix)]
#[test]
fn terminal_sessions_from_new_to_remove() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        dir
    })
    .unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let outside = world.scry(&["new", "--cwd", "/", "--", "/bin/sh"], "");
    assert_eq!(code(&outside), 1);
    assert!(err(&outside).contains("no root contains"), "{}", err(&outside));
    let usage = world.scry(&["new", "--cwd", dir.to_str().unwrap()], "");
    assert_eq!(code(&usage), 2, "a profile or a command: {}", err(&usage));

    let sub = dir.join("sub");
    let created = world.scry(&["new", "--cwd", sub.to_str().unwrap(), "--", "/bin/sh", "-c", "pwd; exec cat"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!((listed[0].as_str(), listed[2].as_str(), listed[3].as_str()), (session.as_str(), "running", "free"));
    assert_eq!(listed[4], "/bin/sh");

    // Attach through pipes: the screen arrives, typed input reaches the
    // program, and Ctrl+] detaches without ending the session.
    let mut attach = world.spawn(&["attach", &session]);
    let screen = Watched::new(attach.stdout.take().unwrap());
    screen.wait_for(sub.to_str().unwrap());
    let mut keys = attach.stdin.take().unwrap();
    std::io::Write::write_all(&mut keys, b"typed-through\r").unwrap();
    screen.wait_for("typed-through");
    std::io::Write::write_all(&mut keys, b"\x1d").unwrap();
    let detached = attach.wait_with_output().unwrap();
    assert_eq!(detached.status.code(), Some(0), "{}", err(&detached));
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!((listed[2].as_str(), listed[3].as_str()), ("running", "free"), "detaching released control");

    let renamed = world.scry(&["rename", &session, "--rev", &listed[1], "builds"], "");
    assert_eq!(code(&renamed), 0, "{}", err(&renamed));
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!(listed[4], "builds");
    let stale = world.scry(&["end", &session, "--rev", "-rvOld"], "");
    assert_eq!(code(&stale), 1, "{}", err(&stale));
    let ended = world.scry(&["end", &session, "--rev", &listed[1]], "");
    assert_eq!(code(&ended), 0, "{}", err(&ended));
    let listed = fields(&world.scry(&["ls"], ""));
    assert!(listed[2].starts_with("exited:"), "{listed:?}");

    let resumed = world.scry(&["resume", &session, "--mode", "restart"], "");
    assert_eq!(code(&resumed), 0, "{}", err(&resumed));
    let again = out(&resumed).trim().to_string();
    assert_ne!(again, session);
    let removed = world.scry(&["remove", &session, "--rev", &listed[1]], "");
    assert_eq!(code(&removed), 0, "{}", err(&removed));
    let listed = out(&world.scry(&["ls"], ""));
    assert_eq!(listed.lines().count(), 1, "{listed}");
    assert!(listed.starts_with(&again));
}

/// The inbox, its actions bound to the revision or sequence shown, and
/// reports from a hook.
#[cfg(unix)]
#[test]
fn attention_inbox_read_dismiss_clear_and_report() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let created = world.scry(&["new", "--cwd", dir.to_str().unwrap(), "--", "/bin/sh", "-c", "exec cat"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let inbox = |world: &World| {
        let output = world.scry(&["inbox"], "");
        assert_eq!(code(&output), 0, "{}", err(&output));
        let text = out(&output);
        let mut lines = text.lines();
        let sequence = lines.next().unwrap().strip_prefix("sequence\t").unwrap().to_string();
        let rows: Vec<Vec<String>> =
            lines.map(|line| line.trim_end().split('\t').map(str::to_string).collect()).collect();
        (sequence, rows)
    };
    assert_eq!(inbox(&world).1, Vec::<Vec<String>>::new(), "nothing needs you yet");
    let missing = world.scry(&["report", "done"], "");
    assert_eq!(code(&missing), 2, "no session and no SCRYNE_SESSION_ID: {}", err(&missing));

    let reported = world.scry(&["report", "done", "--session", &session, "--app", "hook"], "");
    assert_eq!(code(&reported), 0, "{}", err(&reported));
    let row = fields(&reported);
    assert_eq!(
        (row[0].as_str(), row[2].as_str(), row[3].as_str(), row[4].as_str()),
        (session.as_str(), "done", "unread", "report")
    );
    assert_eq!(row[5], "hook");
    let (_, rows) = inbox(&world);
    assert_eq!(rows, std::slice::from_ref(&row));
    let read = world.scry(&["read", &session, "--rev", &row[1]], "");
    assert_eq!(code(&read), 0, "{}", err(&read));
    let read = fields(&read);
    assert_eq!((read[2].as_str(), read[3].as_str()), ("done", "read"));
    let stale = world.scry(&["dismiss", &session, "--rev", &row[1]], "");
    assert_eq!(code(&stale), 1, "the revision the user saw is gone: {}", err(&stale));
    let dismissed = world.scry(&["dismiss", &session, "--rev", &read[1]], "");
    assert_eq!(code(&dismissed), 0, "{}", err(&dismissed));
    assert_eq!(fields(&dismissed)[2..5], ["idle", "read", "manual"]);
    assert_eq!(inbox(&world).1, Vec::<Vec<String>>::new());
    let all = out(&world.scry(&["inbox", "--all"], ""));
    assert!(all.lines().any(|line| line.starts_with(&session)), "{all}");

    let blocked = ["report", "blocked", "--kind", "permission", "--message", "Run tests?", "--session", &session];
    assert_eq!(code(&world.scry(&blocked, "")), 0);
    let (observed, rows) = inbox(&world);
    assert_eq!((rows[0][2].as_str(), rows[0][6].as_str()), ("needsPermission", "Run tests?"));
    let usage = world.scry(&["clear", "--all"], "");
    assert_eq!(code(&usage), 2, "--all takes the sequence shown: {}", err(&usage));
    assert_eq!(code(&world.scry(&["report", "blocked", "--kind", "auth", "--session", &session], "")), 0);
    let stale = world.scry(&["clear", "--all", "--seq", &observed], "");
    assert_eq!(code(&stale), 1, "attention changed after the sequence shown: {}", err(&stale));
    let (observed, rows) = inbox(&world);
    assert_eq!(rows[0][2], "needsAuth");
    let cleared = world.scry(&["clear", "--all", "--seq", &observed], "");
    assert_eq!((code(&cleared), out(&cleared).trim()), (0, "1"), "{}", err(&cleared));
    assert_eq!(inbox(&world).1, Vec::<Vec<String>>::new());
    let done = world.scry(&["dismiss", "--all", "--seq", &inbox(&world).0], "");
    assert_eq!((code(&done), out(&done).trim()), (0, "0"));
}

/// A session created without a terminal starts at 80x24; attaching on a
/// real one must give it the window, or a full-screen program draws into a
/// corner of it. The same path serves a window resized later: control is
/// free once input has been idle five seconds, and taking it carries the
/// size.
#[cfg(unix)]
#[test]
fn attaching_on_a_terminal_resizes_the_session_to_the_window() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let created = world.scry(&["new", "--cwd", dir.to_str().unwrap(), "--", "/bin/sh"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();

    // `scry attach` on a 100x30 terminal of this test's own.
    let env = [
        ("HOME", world.root.clone()),
        ("SCRYNED_STATE_DIR", world.paths.state.clone()),
        ("SCRYNED_CONFIG", world.paths.settings.clone()),
        ("SCRYNE_CLIENT_DIR", world.client.clone()),
        ("SCRYNE_CREDENTIAL_STORE", PathBuf::from("file")),
        ("SCRYNED_BIN", world.root.join("no-such-scryned")),
        ("TERM", PathBuf::from("xterm-256color")),
    ];
    let launch = platform::Launch {
        argv: vec![scry().to_string_lossy().into_owned(), "attach".into(), session],
        cwd: Some(world.root.clone()),
        env: env.into_iter().map(|(name, value)| (name.into(), value.to_string_lossy().into_owned())).collect(),
        size: scryned::term::Size { cols: 100, rows: 30 },
    };
    let mut attached = platform::Terminals::spawn(&platform::NativeTerminals, &launch).unwrap();
    let screen = Watched::new(attached.reader);
    // The thirtieth row is only drawn once the session has thirty rows, and
    // nothing has been typed, so only the attach can have resized it.
    screen.wait_for("$");
    screen.wait_for_raw("\x1b[30;1H");
    std::io::Write::write_all(&mut attached.writer, b"stty size\r").unwrap();
    screen.wait_for("30 100");
    std::io::Write::write_all(&mut attached.writer, b"\x1d").unwrap();
    assert_eq!(attached.process.wait().unwrap().code, Some(0));
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!(listed[2], "running", "{listed:?}");
}

/// A scripted editor: it runs `body` with the copy as its one argument
/// (`$1` on Unix, `%1` on Windows), never anything interactive.
fn editor(world: &World, name: &str, unix: &str, windows: &str) -> PathBuf {
    editor_in(&world.root, name, unix, windows)
}

fn editor_in(dir: &Path, name: &str, unix: &str, windows: &str) -> PathBuf {
    if cfg!(windows) {
        let path = dir.join(format!("{name}.cmd"));
        std::fs::write(&path, format!("@echo off\r\n{windows}\r\n")).unwrap();
        path
    } else {
        let path = dir.join(format!("{name}.sh"));
        std::fs::write(&path, format!("#!/bin/sh\n{unix}\n")).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        path
    }
}

/// An editor left open past the daemon's 30-second ping deadline lost the
/// connection that read the file, and the save with it. Here a proxy ends
/// that connection while the editor is open: the save goes over a new one.
#[test]
fn an_edit_saves_over_a_new_connection_once_the_editor_quits() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let mut descriptor = world.descriptor();
    let address = descriptor.url.trim_start_matches("wss://").trim_end_matches("/rpc").parse().unwrap();
    let proxy = Forwarder::to(address);
    descriptor.url = format!("wss://127.0.0.1:{}/rpc", proxy.port);
    world.write_descriptor(&descriptor);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = world.root.join("work");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    let shown = PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    assert_eq!(code(&world.scry(&["root", "add", shown.to_str().unwrap()], "")), 0);
    let notes = shown.join("notes.md");
    std::fs::write(&notes, "one\n").unwrap();

    let (opened, go) = (world.root.join("opened"), world.root.join("go"));
    let waits = editor(
        &world,
        "waits",
        // It gives up after two minutes, so a failed test leaves no editor
        // waiting.
        &format!(
            r#"touch '{}'; n=0; while [ ! -e '{}' ]; do n=$((n + 1)); [ "$n" -gt 2400 ] && exit 1; sleep 0.05; done; printf 'edited\n' >> "$1""#,
            opened.display(),
            go.display()
        ),
        &format!(
            "echo.> \"{}\"\r\nset n=0\r\n:wait\r\nif exist \"{}\" goto done\r\nset /a n+=1\r\nif %n% gtr 120 exit /b 1\r\nping -n 2 127.0.0.1 >nul\r\ngoto wait\r\n:done\r\necho edited>> %1",
            opened.display(),
            go.display()
        ),
    );
    let edit = world.spawn_with(&["edit", notes.to_str().unwrap()], &[("VISUAL", waits.as_os_str())]);
    assert!(appears(&opened), "the editor never started");
    proxy.cut();
    std::fs::write(&go, "").unwrap();
    let edited = edit.wait_with_output().unwrap();
    assert_eq!(code(&edited), 0, "{}", err(&edited));
    assert_eq!(fields(&edited)[1], "written");
    let expected = if cfg!(windows) { "one\nedited\r\n" } else { "one\nedited\n" };
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), expected);
}

/// A save larger than one credit window spends each credit as it arrives
/// rather than waiting out the pump before sending the last window.
#[test]
fn a_save_past_the_credit_window_does_not_stall() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    let shown = PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    assert_eq!(code(&world.scry(&["root", "add", shown.to_str().unwrap()], "")), 0);
    let big = shown.join("big.md");
    let text = "a line of text for a large save\n".repeat(100_000);
    let started = std::time::Instant::now();
    let created = world.scry(&["put", big.to_str().unwrap(), "--create"], &text);
    assert_eq!(code(&created), 0, "{}", err(&created));
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "took {:?}", started.elapsed());
    assert_eq!(std::fs::read(&big).unwrap(), text.as_bytes());
}

#[test]
fn files_stat_list_read_put_watch_and_edit() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        dir
    })
    .unwrap();
    let shown = PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    assert_eq!(code(&world.scry(&["root", "add", shown.to_str().unwrap()], "")), 0);
    let notes = shown.join("notes.md");
    let path = notes.to_str().unwrap();
    std::fs::write(&notes, "one\r\ntwo\r\n").unwrap();

    let stat = world.scry(&["stat", path, "--sha256", &digest(b"one\r\ntwo\r\n")], "");
    assert_eq!(code(&stat), 0, "{}", err(&stat));
    let stat = out(&stat);
    let lines: Vec<&str> = stat.lines().collect();
    let version: Vec<&str> = lines[0].split('\t').collect();
    assert_eq!(&version[1..], ["10", &digest(b"one\r\ntwo\r\n"), "text", "text/markdown", "utf8", "crlf"]);
    assert_eq!(lines[1], "matches");
    let revision = version[0].to_string();

    let listed = world.scry(&["ls-files", shown.to_str().unwrap()], "");
    assert_eq!(out(&listed), "file\tnotes.md\ndirectory\tsub\n", "{}", err(&listed));
    let cat = world.scry(&["cat", path], "");
    assert_eq!((code(&cat), out(&cat)), (0, "one\r\ntwo\r\n".to_string()), "{}", err(&cat));
    let copy = world.root.join("copy.md");
    let got = world.scry(&["get", path, copy.to_str().unwrap()], "");
    assert_eq!(out(&got).trim(), revision);
    assert_eq!(std::fs::read(&copy).unwrap(), b"one\r\ntwo\r\n");
    let stale = world.scry(&["cat", path, "--rev", "rOther"], "");
    assert_eq!(code(&stale), 1);

    // put: conditional on the observed revision, or create-if-absent.
    let saved = world.scry(&["put", path, "--rev", &revision], "three\n");
    assert_eq!(code(&saved), 0, "{}", err(&saved));
    let saved = fields(&saved);
    assert_eq!(saved[1], "written");
    assert_eq!(std::fs::read(&notes).unwrap(), b"three\n");
    let conflict = world.scry(&["put", path, "--rev", &revision], "four\n");
    assert_eq!(code(&conflict), 1);
    assert!(err(&conflict).contains(&format!("it is now at {}", saved[0])), "{}", err(&conflict));
    assert_eq!(std::fs::read(&notes).unwrap(), b"three\n");
    let created = world.scry(&["put", shown.join("sub").join("new.md").to_str().unwrap(), "--create"], "new\n");
    assert_eq!((code(&created), fields(&created)[1].as_str()), (0, "created"), "{}", err(&created));
    let exists = world.scry(&["put", path, "--create"], "x");
    assert_eq!(code(&exists), 1, "{}", err(&exists));
    let usage = world.scry(&["put", path], "x");
    assert_eq!(code(&usage), 2, "--rev or --create");
    assert_eq!(pending(&world), Vec::<Value>::new(), "settled saves leave no record");

    // watch: the subscription, then a change.
    let mut watch = world.spawn(&["watch", path, "--count", "1"]);
    let mut stdout = std::io::BufReader::new(watch.stdout.take().unwrap());
    let mut first = String::new();
    std::io::BufRead::read_line(&mut stdout, &mut first).unwrap();
    assert!(first.starts_with("watching\t"), "{first}");
    std::fs::write(&notes, "changed by an agent\n").unwrap();
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut stdout, &mut rest).unwrap();
    assert!(watch.wait().unwrap().success());
    assert!(rest.starts_with("changed\t") || rest.starts_with("replaced\t"), "{rest}");

    // edit: the copy is saved at the revision it was read at.
    let append = editor(&world, "append", r#"printf 'edited\n' >> "$1""#, "echo edited>> %1");
    let env = [("VISUAL", append.as_os_str())];
    let edited = world.scry_with(&["edit", path], "", &env);
    assert_eq!(code(&edited), 0, "{}", err(&edited));
    let expected = if cfg!(windows) { "changed by an agent\nedited\r\n" } else { "changed by an agent\nedited\n" };
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), expected);
    assert_eq!(fields(&edited)[1], "written");

    // An agent writes while the editor is open: the save conflicts, both
    // revisions are printed, and the edited copy is kept.
    let race = editor(
        &world,
        "race",
        &format!(r#"printf 'mine\n' >> "$1"; printf 'agent\n' > '{}'"#, notes.display()),
        &format!("echo mine>> %1\r\necho agent> \"{}\"", notes.display()),
    );
    let before = world.scry(&["stat", path], "");
    assert_eq!(code(&before), 0, "{}", err(&before));
    let before = fields(&before)[0].clone();
    let raced = world.scry_with(&["edit", path], "", &[("EDITOR", race.as_os_str())]);
    assert_eq!(code(&raced), 1, "{}", err(&raced));
    let revisions = fields(&raced);
    let now = fields(&world.scry(&["stat", path], ""))[0].clone();
    assert_eq!(revisions, [before, now]);
    let kept = err(&raced);
    let kept = kept.lines().last().unwrap();
    let copy = kept.rsplit_once("kept at ").unwrap().1;
    assert!(std::fs::read_to_string(copy).unwrap().ends_with(if cfg!(windows) { "mine\r\n" } else { "mine\n" }));
    assert!(err(&raced).contains("mine"), "the two texts side by side: {}", err(&raced));
    assert!(std::fs::read_to_string(&notes).unwrap().starts_with("agent"), "never overwritten");
    let no_editor = world.scry(&["edit", path], "");
    assert_eq!(code(&no_editor), 2, "{}", err(&no_editor));

    // An editor in a directory with a space: its path alone, or quoted and
    // followed by arguments.
    let spaced = world.root.join("my editors");
    std::fs::create_dir_all(&spaced).unwrap();
    let whole = editor_in(&spaced, "whole", r#"printf 'whole\n' >> "$1""#, "echo whole>> %1");
    let edited = world.scry_with(&["edit", path], "", &[("VISUAL", whole.as_os_str())]);
    assert_eq!(code(&edited), 0, "{}", err(&edited));
    let tagged = editor_in(&spaced, "tagged", r#"printf '%s\n' "$1" >> "$2""#, "echo %1>> %2");
    let quoted = std::ffi::OsString::from(format!("\"{}\" --tag", tagged.display()));
    let edited = world.scry_with(&["edit", path], "", &[("VISUAL", quoted.as_os_str())]);
    assert_eq!(code(&edited), 0, "{}", err(&edited));
    let expected = if cfg!(windows) { "whole\r\n--tag\r\n" } else { "whole\n--tag\n" };
    assert!(std::fs::read_to_string(&notes).unwrap().ends_with(expected), "both editors ran");

    // A pending save left by a client killed before sending it: the next
    // command looks it up first, reports it, and keeps its bytes for the
    // user without saving them.
    let workspace = world.descriptor().workspace_id;
    let location: Value = serde_json::from_str(r#"{"workspaceId":"w","rootId":"r","segments":[]}"#).unwrap();
    let save = scryne_client::files::LightSave::new(
        Id::new("opKilled").unwrap(),
        serde_json::from_value(location).unwrap(),
        Some(Id::new("rOld").unwrap()),
        b"unsent".to_vec(),
    );
    let record = serde_json::to_vec(&[save.record(&workspace, ops::system_clock()())]).unwrap();
    platform::write_private(&world.client.join("pending.json"), &record).unwrap();
    let next = world.scry(&["stat", path], "");
    assert_eq!(code(&next), 0, "{}", err(&next));
    assert!(err(&next).contains("opKilled (file.save) never reached the daemon"), "{}", err(&next));
    let kept = world.client.join("saves").join("opKilled.submitted");
    assert_eq!(platform::read_private(&kept).unwrap(), b"unsent");
    assert_eq!(pending(&world), Vec::<Value>::new());
    assert!(std::fs::read_to_string(&notes).unwrap().starts_with("agent"), "never saved by itself");
}

fn digest(bytes: &[u8]) -> String {
    scryne_protocol::types::Digest::of(bytes).hex()
}

#[test]
fn git_repos_status_diff_log_worktrees_and_search() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work").join("repo");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    let shown = PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    git(&dir, &["init", "-q"]);
    std::fs::write(dir.join("notes.md"), "one\nneedle here\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "first"]);
    std::fs::write(dir.join("notes.md"), "two\nneedle here\n").unwrap();
    std::fs::write(dir.join("loose.txt"), "a needle\n").unwrap();
    let work = shown.parent().unwrap().to_str().unwrap().to_string();
    let added = world.scry(&["root", "add", &work], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    let root_id = fields(&world.scry(&["root", "list"], ""))[0].clone();

    let discovered = world.scry(&["git", "discover", &root_id], "");
    assert_eq!(out(&discovered), "found\t1\n", "{}", err(&discovered));
    let repos = world.scry(&["git", "repos"], "");
    let line = out(&repos);
    let columns: Vec<&str> = line.trim_end().split('\t').collect();
    assert_eq!(&columns[2..], [shown.to_str().unwrap(), "main", "+- --", "0 1 1 0", "none", "local"], "{line}");
    let repository = columns[0];

    let status = world.scry(&["git", "status", repository], "");
    let mut lines: Vec<String> = out(&status).lines().map(str::to_string).collect();
    lines.sort();
    let at = |name: &str| shown.join(name).to_str().unwrap().to_string();
    assert_eq!(lines, [format!("modified\t.U\t{}", at("notes.md")), format!("untracked\t..\t{}", at("loose.txt"))]);
    let diff = world.scry(&["git", "diff", repository, &at("notes.md")], "");
    assert_eq!(code(&diff), 0, "{}", err(&diff));
    assert!(out(&diff).contains("-one\n+two\n needle here\n"), "{}", out(&diff));
    let log = world.scry(&["git", "log", repository, "--range", "HEAD --not --remotes"], "");
    let commit: Vec<String> = fields(&log);
    assert_eq!((commit[2].as_str(), commit[3].as_str()), ("Ada <ada@example.com>", "first"), "{}", err(&log));
    let worktrees = world.scry(&["git", "worktrees", repository], "");
    assert_eq!(fields(&worktrees)[..2], [shown.to_str().unwrap().to_string(), "main".to_string()]);
    let refused = world.scry(&["git", "log", repository, "--range", "--output=x"], "");
    assert_eq!(code(&refused), 1);

    let names = world.scry(&["search", "names", "notes"], "");
    assert_eq!(fields(&names)[1], at("notes.md"), "{}", err(&names));
    let text = world.scry(&["search", "text", "needle"], "");
    assert_eq!(code(&text), 0, "{}", err(&text));
    let mut hits: Vec<String> = out(&text).lines().map(str::to_string).collect();
    hits.sort();
    assert_eq!(hits, [format!("{}:1:3:a needle", at("loose.txt")), format!("{}:2:1:needle here", at("notes.md"))]);
    assert!(err(&text).starts_with("operation\t"), "{}", err(&text));
    let capped = world.scry(&["search", "text", "needle", "--max", "1"], "");
    assert_eq!((code(&capped), out(&capped).lines().count()), (0, 1), "{}", err(&capped));
    assert!(err(&capped).contains("stopped at 1 results"), "{}", err(&capped));
    let bad = world.scry(&["search", "text", "(", "--regex"], "");
    assert_eq!(code(&bad), 1, "{}", err(&bad));
}

/// A path as `scry` is given it: without the `\\?\` prefix a canonical
/// Windows path carries.
fn shown(path: &Path) -> String {
    path.to_str().unwrap().trim_start_matches(r"\\?\").to_string()
}

/// `session`'s line of `scry ls`, split at tabs: ID, revision, state,
/// control, name; empty when it is not listed.
fn listed(world: &World, session: &str) -> Vec<String> {
    let listed = world.scry(&["ls"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    out(&listed)
        .lines()
        .find(|line| line.split('\t').next() == Some(session))
        .map(|line| line.trim_end().split('\t').map(str::to_string).collect())
        .unwrap_or_default()
}

/// `scry attach` through pipes: the process, its screen and its keys.
fn attached(world: &World, session: &str) -> (Spawned, Watched, std::process::ChildStdin) {
    let mut attach = world.spawn(&["attach", session]);
    let screen = Watched::new(attach.stdout.take().unwrap());
    let keys = attach.stdin.take().unwrap();
    (attach, screen, keys)
}

fn typed(keys: &mut std::process::ChildStdin, text: &str) {
    std::io::Write::write_all(keys, text.as_bytes()).unwrap();
    std::io::Write::flush(keys).unwrap();
}

/// Ctrl+] detaches; `scry attach` once it has exited.
fn detach(attach: Spawned, mut keys: std::process::ChildStdin) -> Output {
    typed(&mut keys, "\x1d");
    attach.wait_with_output().unwrap()
}

/// Waits up to twenty seconds for `done` to hold for what the screen shows.
fn until(screen: &Watched, what: &str, done: impl Fn(&str) -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while std::time::Instant::now() < deadline {
        if done(&screen.text()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("never saw {what} in {:?}", screen.text());
}

/// Whether `word` is drawn red on the screen: right after SGR 31 or 91, or
/// 256-colour 1 or 9, as the Windows pseudoconsole sends it.
fn red(screen: &str, word: &str) -> bool {
    screen.match_indices(word).any(|(at, _)| {
        let Some(sgr) = screen[..at].strip_suffix('m') else { return false };
        let Some(start) = sgr.rfind("\x1b[") else { return false };
        let params = &sgr[start + 2..];
        params.chars().all(|c| c.is_ascii_digit() || c == ';')
            && ["31", "91", "38;5;1", "38;5;9"].iter().any(|red| params == *red || params.ends_with(&format!(";{red}")))
    })
}

/// The different values the screen shows after `prefix`, made of `chars`.
/// A value that is the start of another is the same one drawn while it was
/// still being written.
fn values(screen: &str, prefix: &str, chars: fn(char) -> bool) -> std::collections::BTreeSet<String> {
    let screen = bare(screen);
    let all: std::collections::BTreeSet<String> = screen
        .match_indices(prefix)
        .map(|(at, _)| screen[at + prefix.len()..].chars().take_while(|&c| chars(c)).collect::<String>())
        .filter(|value| !value.is_empty())
        .collect();
    all.iter()
        .filter(|value| !all.iter().any(|other| other != *value && other.starts_with(value.as_str())))
        .cloned()
        .collect()
}

/// What the tests type into a shell, by system: bash on Unix, Windows
/// PowerShell on Windows.
struct Shell {
    program: Vec<String>,
    prompt: &'static str,
    echo: &'static str,
    cwd: &'static str,
    colour: &'static str,
    unicode: &'static str,
    up: &'static str,
    up_chars: fn(char) -> bool,
    back: &'static str,
}

#[cfg(unix)]
fn shell(bash: &Path) -> Shell {
    Shell {
        program: vec![bash.to_str().unwrap().to_string(), "--norc".into(), "--noprofile".into()],
        prompt: "bash-",
        echo: "echo rows-$((6*7))",
        cwd: "echo cwd=$PWD",
        colour: r"printf '\033[31mrows-red\033[0m\n'",
        unicode: r"printf 'u-\303\251 \342\234\223 \346\227\245\346\234\254\n'",
        up: "echo up-$RANDOM$RANDOM",
        up_chars: |c| c.is_ascii_digit(),
        back: "sleep 2; echo back-$((1+1))",
    }
}

#[cfg(windows)]
fn shell() -> Shell {
    Shell {
        program: vec!["powershell.exe".into(), "-NoLogo".into(), "-NoProfile".into()],
        prompt: "PS",
        echo: r#"echo "rows-$(6*7)""#,
        cwd: r#""cwd=" + (Get-Location).Path"#,
        colour: "Write-Host rows-red -ForegroundColor Red",
        unicode: r#""u-$([char]0xe9) $([char]0x2713) $([char]0x65e5)$([char]0x672c)""#,
        up: r#""up-" + [guid]::NewGuid().ToString("N").Substring(0, 8)"#,
        up_chars: |c| c.is_ascii_digit() || ('a'..='f').contains(&c),
        back: r#"Start-Sleep 2; echo "back-$(1+1)""#,
    }
}

/// A shell attached through pipes, as a script or another program attaches:
/// it runs typed commands in the session's directory, colour and Unicode
/// reach the screen, Unicode typed reaches the program intact, the Up arrow
/// recalls the last command, Ctrl+C stops a program (Unix; Windows in
/// `lifecycle`), Ctrl+] detaches, output made while nobody is attached is
/// there on reattach, and the session ends and is removed.
#[test]
fn a_shell_attached_through_pipes_runs_what_is_typed_and_keeps_running_while_away() {
    #[cfg(unix)]
    let Some(bash) = find("bash", &[]) else {
        skip(
            "a_shell_attached_through_pipes_runs_what_is_typed_and_keeps_running_while_away",
            "bash",
            "no bash on this host",
        );
        return;
    };
    #[cfg(unix)]
    let shell = shell(&bash);
    #[cfg(windows)]
    let shell = shell();
    let world = World::new();
    let _daemon = serve(&world, settings());
    world.login();
    let work = shown(&world.work);
    assert_eq!(code(&world.scry(&["root", "add", &work], "")), 0);
    let mut args = vec!["new", "--cwd", work.as_str(), "--"];
    args.extend(shell.program.iter().map(String::as_str));
    let created = world.scry(&args, "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    assert_eq!(listed(&world, &session)[2..4], ["running", "free"]);

    let (attach, screen, mut keys) = attached(&world, &session);
    screen.wait_for(shell.prompt);
    std::thread::sleep(Duration::from_secs(1));
    typed(&mut keys, &format!("{}\r", shell.echo));
    screen.wait_for("rows-42");
    typed(&mut keys, &format!("{}\r", shell.cwd));
    screen.wait_for(&format!("cwd={work}"));
    typed(&mut keys, &format!("{}\r", shell.colour));
    until(&screen, "rows-red drawn red", |text| red(text, "rows-red"));
    typed(&mut keys, &format!("{}\r", shell.unicode));
    screen.wait_for("u-é ✓ 日本");

    // Unicode typed reaches the program as its UTF-8 bytes.
    #[cfg(unix)]
    {
        typed(&mut keys, "head -n1 | od -An -tx1 | tr -d ' \\n'; echo\r");
        std::thread::sleep(Duration::from_millis(500));
        typed(&mut keys, "é✓日\r");
        screen.wait_for("c3a9e29c93e697a50a");
    }
    // The line is read by the console's own line input, not PSReadLine,
    // as on Unix it is read by the terminal's line discipline.
    #[cfg(windows)]
    {
        typed(&mut keys, "([int[]][char[]]$Host.UI.ReadLine()) -join \"-\"\r");
        std::thread::sleep(Duration::from_millis(500));
        typed(&mut keys, "é✓日\r");
        screen.wait_for("233-10003-26085");
    }

    // The command prints a new value each time it runs.
    typed(&mut keys, &format!("{}\r", shell.up));
    until(&screen, "one up- value", |text| !values(text, "up-", shell.up_chars).is_empty());
    assert_eq!(values(&screen.text(), "up-", shell.up_chars).len(), 1);
    typed(&mut keys, "\x1b[A");
    std::thread::sleep(Duration::from_millis(700));
    typed(&mut keys, "\r");
    until(&screen, "a second up- value", |text| values(text, "up-", shell.up_chars).len() == 2);

    #[cfg(unix)]
    {
        // One program that runs until interrupted. (A loop in the
        // interactive shell itself can miss a Ctrl+C that lands while it
        // starts the next command; that race is bash's.)
        typed(&mut keys, "sh -c 'while :; do echo tick-$((1+1)); sleep 1; done'\r");
        screen.wait_for("tick-2");
        typed(&mut keys, "\x03");
        std::thread::sleep(Duration::from_secs(1));
        typed(&mut keys, "echo after-$((3+4))\r");
        screen.wait_for("after-7");
    }
    let detached = detach(attach, keys);
    assert_eq!(code(&detached), 0, "Ctrl+] detaches with exit 0: {}", err(&detached));
    assert_eq!(listed(&world, &session)[2..4], ["running", "free"], "still running, control released");

    // A command left running while nobody is attached.
    let (attach, screen, mut keys) = attached(&world, &session);
    screen.wait_for("rows-42");
    typed(&mut keys, &format!("{}\r", shell.back));
    std::thread::sleep(Duration::from_millis(500));
    let detached = detach(attach, keys);
    assert_eq!(code(&detached), 0, "{}", err(&detached));
    assert_eq!(listed(&world, &session)[2], "running", "running while nobody is attached");
    std::thread::sleep(Duration::from_secs(3));
    let (attach, screen, keys) = attached(&world, &session);
    screen.wait_for("back-2");
    let detached = detach(attach, keys);
    assert_eq!(code(&detached), 0, "{}", err(&detached));

    let ended = world.scry(&["end", &session, "--rev", &listed(&world, &session)[1]], "");
    assert_eq!(code(&ended), 0, "end returns once the shell is gone: {}", err(&ended));
    let row = listed(&world, &session);
    assert!(row[2].starts_with("exited:"), "{row:?}");
    let removed = world.scry(&["remove", &session, "--rev", &row[1]], "");
    assert_eq!(code(&removed), 0, "{}", err(&removed));
    assert!(listed(&world, &session).is_empty(), "ls no longer lists it");
    let inspect = world.inspect();
    assert!(inspect.contains(&("state".into(), "running".into())), "{inspect:?}");
    assert!(inspect.contains(&("sessions".into(), "0".into())), "{inspect:?}");
}

/// `cmd.exe` in a session: its prompt is the session's directory, typed
/// commands run, and no UNC path error shows.
#[cfg(windows)]
#[test]
fn cmd_exe_prompts_in_its_directory_and_runs_typed_commands() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    world.login();
    let work = shown(&world.work);
    assert_eq!(code(&world.scry(&["root", "add", &work], "")), 0);
    let created = world.scry(&["new", "--cwd", &work, "--", "cmd.exe"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let (attach, screen, mut keys) = attached(&world, &session);
    screen.wait_for(&format!("{work}>"));
    typed(&mut keys, "cd\r");
    typed(&mut keys, "echo cmd-%PROCESSOR_ARCHITECTURE%\r");
    let architecture = std::env::var("PROCESSOR_ARCHITECTURE").unwrap();
    screen.wait_for(&format!("cmd-{architecture}"));
    assert!(!bare(&screen.text()).contains("UNC"), "{}", screen.text());
    let detached = detach(attach, keys);
    assert_eq!(code(&detached), 0, "{}", err(&detached));
    let ended = world.scry(&["end", &session, "--rev", &listed(&world, &session)[1]], "");
    assert_eq!(code(&ended), 0, "{}", err(&ended));
    assert!(listed(&world, &session)[2].starts_with("exited:"));
}

/// The secret `scryned token new` prints logs `scry` in; a token issued and
/// revoked is listed revoked, by `scry` and by `scryned`, and the profile's
/// own token still works.
#[test]
fn a_token_from_scryned_token_new_logs_in_and_a_revoked_token_is_listed_revoked() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let mut minted = std::process::Command::new(scryned());
    minted.args(["token", "new", "--label", "smoke"]);
    world.env(&mut minted);
    let minted = minted.output().unwrap();
    assert_eq!(code(&minted), 0, "{}", err(&minted));
    let minted = out(&minted);
    let [_, secret] = minted.lines().collect::<Vec<_>>()[..] else { panic!("an ID, then a secret: {minted}") };
    let login = world.scry(&["login", "smoke"], &format!("{secret}\n"));
    assert_eq!(code(&login), 0, "{}", err(&login));
    let workspace = world.descriptor().workspace_id;
    assert_eq!(out(&login), format!("smoke\t{}\n", workspace.as_str()));

    let issued = world.scry(&["token", "issue", "--label", "extra"], "");
    assert_eq!(code(&issued), 0, "{}", err(&issued));
    let issued = out(&issued);
    let [extra, _] = issued.lines().collect::<Vec<_>>()[..] else { panic!("{issued}") };
    let state = |listing: &str| {
        listing
            .lines()
            .find(|line| line.starts_with(extra))
            .map(|line| line.trim_end().rsplit('\t').next().unwrap().to_string())
    };
    assert_eq!(state(&out(&world.scry(&["token", "list"], ""))).as_deref(), Some("live"));
    let revoked = world.scry(&["token", "revoke", extra], "");
    assert_eq!(code(&revoked), 0, "{}", err(&revoked));
    let listed = world.scry(&["token", "list"], "");
    assert_eq!(code(&listed), 0, "this profile's own token still works: {}", err(&listed));
    assert_eq!(state(&out(&listed)).as_deref(), Some("revoked"));
    let mut on_host = std::process::Command::new(scryned());
    on_host.args(["token", "list"]);
    world.env(&mut on_host);
    let on_host = on_host.output().unwrap();
    assert_eq!(state(&out(&on_host)).as_deref(), Some("revoked"), "{}", err(&on_host));
}

/// A notification a program sends with nobody attached (OSC 9) waits in
/// the inbox unread, with its text; reading it is bound to the revision
/// shown, and clearing it leaves the session idle.
#[test]
fn a_notification_sent_with_nobody_attached_waits_in_the_inbox() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    world.login();
    let work = shown(&world.work);
    assert_eq!(code(&world.scry(&["root", "add", &work], "")), 0);
    let notifier: &[&str] = if cfg!(windows) {
        &[
            "powershell.exe",
            "-NoLogo",
            "-NoProfile",
            "-Command",
            "Start-Sleep 1; Write-Host -NoNewline ([char]27 + ']9;rows-note' + [char]7); Start-Sleep 600",
        ]
    } else {
        &["/bin/sh", "-c", r"sleep 1; printf '\033]9;rows-note\007'; exec cat"]
    };
    let mut args = vec!["new", "--cwd", work.as_str(), "--"];
    args.extend_from_slice(notifier);
    let created = world.scry(&args, "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let row = |world: &World| {
        let inbox = world.scry(&["inbox"], "");
        assert_eq!(code(&inbox), 0, "{}", err(&inbox));
        out(&inbox)
            .lines()
            .find(|line| line.starts_with(&session))
            .map(|line| line.trim_end().split('\t').map(str::to_string).collect::<Vec<_>>())
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let mut noted = row(&world);
    while noted.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        noted = row(&world);
    }
    let noted = noted.expect("the notification never reached the inbox");
    assert_eq!((noted[3].as_str(), noted[6].as_str()), ("unread", "rows-note"), "{noted:?}");

    let read = world.scry(&["read", &session, "--rev", &noted[1]], "");
    assert_eq!(code(&read), 0, "{}", err(&read));
    let read = fields(&read);
    assert_eq!(read[3], "read");
    let stale = world.scry(&["read", &session, "--rev", &noted[1]], "");
    assert_eq!(code(&stale), 1, "a revision no longer current: {}", err(&stale));
    let cleared = world.scry(&["clear", &session, "--rev", &read[1]], "");
    assert_eq!(code(&cleared), 0, "{}", err(&cleared));
    assert_eq!(fields(&cleared)[2], "idle");
    assert_eq!(row(&world), None, "the inbox no longer lists it");
    let ended = world.scry(&["end", &session, "--rev", &listed(&world, &session)[1]], "");
    assert_eq!(code(&ended), 0, "{}", err(&ended));
}

/// The daemon's state and runtime directories and its descriptor are this
/// user's alone; a descriptor others can read is refused and starts
/// nothing, and works again once it is private.
#[test]
fn the_descriptor_and_its_directories_are_this_users_alone() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    world.login();
    let descriptor = world.paths.descriptor();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let me = std::fs::metadata(&world.root).unwrap().uid();
        for (path, mode) in [(&world.paths.state, 0o700), (&world.paths.runtime, 0o700), (&descriptor, 0o600)] {
            let metadata = std::fs::metadata(path).unwrap();
            assert_eq!((metadata.uid(), metadata.permissions().mode() & 0o777), (me, mode), "{}", path.display());
        }
    }
    #[cfg(windows)]
    {
        let icacls = |args: &[&str]| {
            let output = std::process::Command::new("icacls").arg(&descriptor).args(args).output().unwrap();
            assert!(output.status.success(), "icacls {args:?}: {}", err(&output));
            out(&output)
        };
        let whoami = std::process::Command::new("whoami").output().unwrap();
        let me = out(&whoami).trim().to_lowercase();
        let listing = icacls(&[]).replace(descriptor.to_str().unwrap(), "");
        let entries: Vec<String> =
            listing.lines().map(|line| line.trim().to_lowercase()).filter(|line| line.contains(":(")).collect();
        assert_eq!(entries, [format!("{me}:(f)")], "only this user, full control, nothing inherited: {listing}");
        icacls(&["/grant", "*S-1-1-0:(R)"]);
        let refused = world.scry(&["ls"], "");
        assert_eq!(code(&refused), 1);
        assert!(err(&refused).contains("not trusted"), "{}", err(&refused));
        assert!(!err(&refused).contains("cannot start"), "an untrusted descriptor starts nothing");
        icacls(&["/remove", "*S-1-1-0"]);
        let works = world.scry(&["ls"], "");
        assert_eq!(code(&works), 0, "{}", err(&works));
    }
}

/// Saves on this machine's own volume: through a link (Unix) or junction
/// (Windows) inside the root, never through one out of every root, and
/// never creating through a dangling one; case aliases as the volume
/// treats them; a directory this user may not write; and, on Windows, a
/// file another program holds open without sharing.
#[test]
fn saves_through_links_case_aliases_and_places_this_user_cannot_write() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    world.login();
    let work = world.work.clone();
    let added = world.scry(&["root", "add", &shown(&work)], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    let root = fields(&added)[0].clone();
    let outside = std::fs::canonicalize({
        let dir = world.root.join("outside");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    std::fs::write(outside.join("secret.md"), "secret").unwrap();
    let at = |path: &Path| shown(path);
    let stat = |path: &Path| {
        let stat = world.scry(&["stat", &at(path)], "");
        fields(&stat).first().cloned().filter(|_| code(&stat) == 0).unwrap_or_else(|| "rvNone".into())
    };

    // Links: on Windows, junctions, which any user can make.
    #[cfg(unix)]
    let (inside, out_of_roots, dangling) = {
        std::fs::write(work.join("real.md"), "real").unwrap();
        std::os::unix::fs::symlink("real.md", work.join("link.md")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.md"), work.join("out.md")).unwrap();
        std::os::unix::fs::symlink("nowhere.md", work.join("dangling.md")).unwrap();
        (work.join("link.md"), work.join("out.md"), Some(work.join("dangling.md")))
    };
    #[cfg(windows)]
    let (inside, out_of_roots, dangling) = {
        std::fs::create_dir_all(work.join("sub")).unwrap();
        std::fs::write(work.join("sub").join("real.md"), "real").unwrap();
        for (link, target) in [(work.join("in-link"), work.join("sub")), (work.join("out-link"), outside.clone())] {
            let made = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J", &at(&link), &at(&target)])
                .output()
                .unwrap();
            assert!(made.status.success(), "{}", err(&made));
        }
        (work.join("in-link").join("real.md"), work.join("out-link").join("secret.md"), None::<PathBuf>)
    };
    let real = if cfg!(windows) { work.join("sub").join("real.md") } else { work.join("real.md") };
    let saved = world.scry(&["put", &at(&inside), "--rev", &stat(&inside)], "real 2");
    assert_eq!((code(&saved), fields(&saved)[1].as_str()), (0, "written"), "{}", err(&saved));
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "real 2", "the link's target is written");
    let link = if cfg!(windows) { work.join("in-link") } else { work.join("link.md") };
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(), "and the link is kept");
    let escaped = world.scry(&["put", &at(&out_of_roots), "--rev", &stat(&out_of_roots)], "mine");
    assert_ne!(code(&escaped), 0, "a link out of every root is never written through");
    assert_eq!(std::fs::read_to_string(outside.join("secret.md")).unwrap(), "secret");
    if let Some(dangling) = dangling {
        let created = world.scry(&["put", &at(&dangling), "--create"], "mine");
        assert_eq!(code(&created), 1, "create never follows a dangling link");
        assert!(!work.join("nowhere.md").exists());
    } else {
        let created = world.scry(&["put", &at(&work.join("out-link").join("new.md")), "--create"], "mine");
        assert_ne!(code(&created), 0, "create through a junction out of every root is refused");
        assert!(!outside.join("new.md").exists());
    }

    // Case aliases: one file on a volume that ignores case (APFS, NTFS),
    // another file on one that does not (ext4).
    std::fs::write(work.join("ReadMe.md"), "one").unwrap();
    if work.join("README.MD").exists() {
        let spelled = stat(&work.join("ReadMe.md"));
        let located = world.scry(&["locate", &at(&work.join("README.MD"))], "");
        assert_eq!(fields(&located), [format!("{root}:/ReadMe.md"), spelled.clone()], "{}", err(&located));
        let saved = world.scry(&["put", &at(&work.join("readme.md")), "--rev", &spelled], "three");
        assert_eq!((code(&saved), fields(&saved)[1].as_str()), (0, "written"), "{}", err(&saved));
        let names: Vec<String> = std::fs::read_dir(&work)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.eq_ignore_ascii_case("readme.md"))
            .collect();
        assert_eq!(names, ["ReadMe.md"], "the one file, keeping its spelling");
        let created = world.scry(&["put", &at(&work.join("README.md")), "--create"], "mine");
        assert_eq!(code(&created), 1, "create through an alias of an existing file is refused");
    } else {
        let located = world.scry(&["locate", &at(&work.join("README.MD"))], "");
        assert_eq!(fields(&located)[1], "absent", "another spelling is another file");
        let created = world.scry(&["put", &at(&work.join("Readme.md")), "--create"], "three");
        assert_eq!((code(&created), fields(&created)[1].as_str()), (0, "created"), "{}", err(&created));
        let files = out(&world.scry(&["ls-files", &at(&work)], ""));
        assert!(files.contains("\tReadMe.md\n") && files.contains("\tReadme.md\n"), "{files}");
    }

    // A directory this user may not write.
    let locked = work.join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    #[cfg(unix)]
    let lock = |locked: bool| {
        use std::os::unix::fs::PermissionsExt;
        let mode = if locked { 0o555 } else { 0o755 };
        std::fs::set_permissions(work.join("locked"), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    #[cfg(windows)]
    let lock = |locked: bool| {
        let args: &[&str] = if locked { &["/deny", "*S-1-1-0:(W)"] } else { &["/remove:d", "*S-1-1-0"] };
        let done = std::process::Command::new("icacls").arg(work.join("locked")).args(args).output().unwrap();
        assert!(done.status.success(), "{}", err(&done));
    };
    lock(true);
    // Root writes anywhere, so the check means nothing for it.
    if std::fs::write(locked.join("probe"), "").is_ok() {
        println!("skipped the unwritable directory: this user writes anywhere");
        lock(false);
    } else {
        let refused = world.scry(&["put", &at(&locked.join("new.md")), "--create"], "mine");
        lock(false);
        assert_eq!(code(&refused), 1, "a save into a directory this user may not write fails");
        assert_eq!(std::fs::read_dir(&locked).unwrap().count(), 0, "and leaves nothing behind");
    }

    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = work.join("held.md");
        std::fs::write(&held, "held").unwrap();
        let revision = stat(&held);
        let holder = std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&held).unwrap();
        let refused = world.scry(&["put", &at(&held), "--rev", &revision], "mine");
        drop(holder);
        assert_eq!(code(&refused), 1, "a file held open without sharing is not replaced");
        assert_eq!(std::fs::read_to_string(&held).unwrap(), "held");
    }
}

// ----- folders, moves, copies and deletes -------------------------------------

/// `world` logged in to its daemon, with its work folder a root; that
/// folder as roots show it.
fn rooted(world: &World) -> PathBuf {
    world.login();
    let shown = PathBuf::from(world.work.to_str().unwrap().trim_start_matches(r"\\?\"));
    let added = world.scry(&["root", "add", shown.to_str().unwrap()], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    shown
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Every entry under `dir`, by its path below it with `/` between names:
/// a folder's as `None`, a file's bytes.
fn tree(dir: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut entries = Vec::new();
    let mut folders = vec![(dir.to_path_buf(), String::new())];
    while let Some((folder, below)) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let name = format!("{below}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                folders.push((entry.path(), format!("{name}/")));
                entries.push((name, None));
            } else {
                entries.push((name, Some(std::fs::read(entry.path()).unwrap())));
            }
        }
    }
    entries.sort();
    entries
}

#[test]
fn mkdir_mv_cp_and_rm_within_a_workspace() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let work = rooted(&world);
    let at = |name: &str| work.join(name);

    // mkdir: missing parents too; an existing folder is unchanged.
    let made = world.scry(&["mkdir", text(&at("a").join("b"))], "");
    assert_eq!((code(&made), fields(&made)[1].as_str()), (0, "created"), "{}", err(&made));
    assert!(at("a").join("b").is_dir());
    let again = world.scry(&["mkdir", text(&at("a"))], "");
    assert_eq!((code(&again), fields(&again)[1].as_str()), (0, "unchanged"), "{}", err(&again));
    std::fs::write(at("notes.md"), "notes\n").unwrap();
    let blocked = world.scry(&["mkdir", text(&at("notes.md"))], "");
    assert_eq!(code(&blocked), 1, "{}", err(&blocked));
    assert!(err(&blocked).contains("a file is in the way"), "{}", err(&blocked));

    // mv: into an existing folder under its own name; a TO ending in a
    // separator that is not a folder is refused; then a rename.
    let into = world.scry(&["mv", text(&at("notes.md")), text(&at("a"))], "");
    assert_eq!((code(&into), fields(&into)[1].as_str()), (0, "renamed"), "{}", err(&into));
    assert!(fields(&into)[0].ends_with(":/a/notes.md"), "{}", out(&into));
    assert_eq!(std::fs::read_to_string(at("a").join("notes.md")).unwrap(), "notes\n");
    let missing = format!("{}{}", text(&at("missing")), std::path::MAIN_SEPARATOR);
    let refused = world.scry(&["mv", text(&at("a").join("notes.md")), &missing], "");
    assert_eq!(code(&refused), 1, "{}", err(&refused));
    assert!(err(&refused).contains("is not an existing folder"), "{}", err(&refused));
    assert!(at("a").join("notes.md").exists() && !at("missing").exists());
    let renamed = world.scry(&["mv", text(&at("a").join("notes.md")), text(&at("a").join("kept.md"))], "");
    assert_eq!(code(&renamed), 0, "{}", err(&renamed));
    assert!(at("a").join("kept.md").exists() && !at("a").join("notes.md").exists());
    // A stale --rev changes nothing.
    let stale = world.scry(&["mv", text(&at("a").join("kept.md")), text(&at("x.md")), "--rev", "rStale"], "");
    assert_eq!(code(&stale), 1, "{}", err(&stale));
    assert!(err(&stale).contains("conflict"), "{}", err(&stale));
    assert!(at("a").join("kept.md").exists() && !at("x.md").exists());

    // cp: a file, and a folder with or without -r.
    let copied = world.scry(&["cp", text(&at("a").join("kept.md")), text(&at("copy.md"))], "");
    assert_eq!((code(&copied), fields(&copied)[1].as_str()), (0, "copied"), "{}", err(&copied));
    assert_eq!(std::fs::read_to_string(at("copy.md")).unwrap(), "notes\n");
    for (args, name) in [(&["cp", "-r"][..], "a2"), (&["cp"][..], "a3")] {
        let (from, to) = (at("a"), at(name));
        let mut args = args.to_vec();
        args.extend([text(&from), text(&to)]);
        let folder = world.scry(&args, "");
        assert_eq!(code(&folder), 0, "{args:?}: {}", err(&folder));
        assert_eq!(tree(&at(name)), tree(&at("a")), "{args:?}");
    }

    // An existing destination fails and names it; --replace sends it to
    // the Trash, here the world's own.
    std::fs::write(at("copy.md"), "older\n").unwrap();
    let exists = world.scry(&["cp", text(&at("a").join("kept.md")), text(&at("copy.md"))], "");
    assert_eq!(code(&exists), 1, "{}", err(&exists));
    assert!(err(&exists).contains(&format!("{} exists (file)", text(&at("copy.md")))), "{}", err(&exists));
    assert_eq!(std::fs::read_to_string(at("copy.md")).unwrap(), "older\n");
    let replaced = world.scry(&["cp", text(&at("a").join("kept.md")), text(&at("copy.md")), "--replace"], "");
    assert_eq!(code(&replaced), 0, "{}", err(&replaced));
    assert_eq!(fields(&replaced)[1..], ["copied", "replaced"]);
    assert_eq!(std::fs::read_to_string(at("copy.md")).unwrap(), "notes\n");
    assert_eq!(std::fs::read_to_string(world.trash().join("copy.md")).unwrap(), "older\n");
    let moved = world.scry(&["mv", text(&at("copy.md")), text(&at("a3")), "--replace"], "");
    assert_eq!(code(&moved), 0, "into a folder, nothing in the way: {}", err(&moved));
    let onto = world.scry(&["mv", text(&at("a3").join("copy.md")), text(&at("a3").join("kept.md"))], "");
    assert_eq!(code(&onto), 1, "{}", err(&onto));
    assert!(err(&onto).contains("kept.md exists (file); --replace"), "{}", err(&onto));

    // rm: to Trash, or permanently; --rev is a file's.
    let usage = world.scry(&["rm", text(&at("a2")), "--rev", "r1"], "");
    assert_eq!(code(&usage), 2, "{}", err(&usage));
    let trashed = world.scry(&["rm", text(&at("a2"))], "");
    assert_eq!((code(&trashed), fields(&trashed)[1].as_str()), (0, "trashed"), "{}", err(&trashed));
    assert!(!at("a2").exists());
    assert_eq!(tree(&world.trash().join("a2")), tree(&at("a")));
    let deleted = world.scry(&["rm", "--permanent", text(&at("a3"))], "");
    assert_eq!((code(&deleted), fields(&deleted)[1].as_str()), (0, "deleted"), "{}", err(&deleted));
    assert!(!at("a3").exists() && !world.trash().join("a3").exists());
    let file = world.scry(&["rm", text(&at("a").join("kept.md"))], "");
    assert_eq!(code(&file), 0, "a file's revision is observed: {}", err(&file));
    let gone = world.scry(&["rm", text(&at("a").join("kept.md"))], "");
    assert_eq!(code(&gone), 1, "{}", err(&gone));
    assert!(err(&gone).contains("no such file or folder"), "{}", err(&gone));
    assert_eq!(pending(&world), Vec::<Value>::new(), "settled changes leave no record");
}

#[test]
fn an_entry_change_whose_reply_is_lost_is_an_unknown_outcome() {
    let world = World::new();
    let _fake = fake(&world, Some(&world.work));
    assert_eq!(code(&world.scry(&["login"], "any\n")), 0);
    let shown = PathBuf::from(world.work.to_str().unwrap().trim_start_matches(r"\\?\"));
    let made = world.scry(&["mkdir", text(&shown.join("new"))], "");
    assert_eq!(code(&made), 3, "{}", err(&made));
    let operation_id = out(&made).trim().to_string();
    assert!(err(&made).contains(&format!("scry op get {operation_id}")), "{}", err(&made));
    let records = pending(&world);
    assert_eq!(records.len(), 1);
    assert_eq!(
        (records[0]["operationId"].as_str(), records[0]["method"].as_str()),
        (Some(&*operation_id), Some("file.mkdir"))
    );
    assert_eq!(records[0]["params"]["location"]["segments"][0]["value"], "new");
}

/// An editor that appends a line to the copy and then fails, so the copy
/// is kept.
fn failing_editor(world: &World) -> PathBuf {
    editor(world, "fails", r#"printf 'kept\n' >> "$1"; exit 1"#, "echo kept>> %1\r\nexit /b 1")
}

#[test]
fn kept_edit_copies_are_listed_and_resumed() {
    let world = World::new();
    let _daemon = serve(&world, settings());
    let work = rooted(&world);
    let notes = work.join("notes.md");
    std::fs::write(&notes, "one\n").unwrap();
    let fails = failing_editor(&world);
    let env = [("VISUAL", fails.as_os_str())];

    assert_eq!(out(&world.scry(&["edit"], "")), "", "nothing kept yet");
    let failed = world.scry_with(&["edit", text(&notes)], "", &env);
    assert_eq!(code(&failed), 1, "{}", err(&failed));
    assert!(err(&failed).contains("nothing was saved"), "{}", err(&failed));
    let listed = world.scry(&["edit"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    let kept = fields(&listed);
    assert_eq!(&kept[1], text(&notes));
    assert!(kept[2].ends_with('s'), "seconds old: {}", kept[2]);
    assert!(err(&failed).contains(&format!("scry edit --resume {}", kept[0])), "{}", err(&failed));

    // Resumed: saved at the revision it was read at, and forgotten.
    let resumed = world.scry(&["edit", "--resume", &kept[0]], "");
    assert_eq!(code(&resumed), 0, "{}", err(&resumed));
    assert_eq!(fields(&resumed)[1], "written");
    let expected = if cfg!(windows) { "one\nkept\r\n" } else { "one\nkept\n" };
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), expected);
    assert_eq!(out(&world.scry(&["edit"], "")), "");

    // A copy whose file changed since stays kept: resuming conflicts.
    let failed = world.scry_with(&["edit", text(&notes)], "", &env);
    assert_eq!(code(&failed), 1, "{}", err(&failed));
    std::fs::write(&notes, "an agent's\n").unwrap();
    let id = fields(&world.scry(&["edit"], ""))[0].clone();
    let conflict = world.scry(&["edit", "--resume", &id], "");
    assert_eq!(code(&conflict), 1, "{}", err(&conflict));
    assert!(err(&conflict).contains("conflict"), "{}", err(&conflict));
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "an agent's\n");
    assert_eq!(fields(&world.scry(&["edit"], ""))[0], id, "still kept");

    let unknown = world.scry(&["edit", "--resume", "nosuch"], "");
    assert_eq!(code(&unknown), 1, "{}", err(&unknown));
    let usage = world.scry(&["edit", "--resume", "not an id"], "");
    assert_eq!(code(&usage), 2, "{}", err(&usage));
    let both = world.scry(&["edit", text(&notes), "--resume", &id], "");
    assert_eq!(code(&both), 2, "{}", err(&both));
}

/// Logs `client` in to `server`'s daemon as profile `name`, over its
/// private WSS listener, pinned; the current profile stays.
fn login_to(client: &World, name: &str, server: &World) {
    let descriptor = server.descriptor();
    let pin = serde_json::to_value(descriptor.spki_sha256).unwrap();
    let workspace = serde_json::to_value(&descriptor.workspace_id).unwrap();
    let pin = format!("sha256:{}", pin.as_str().unwrap());
    let args = ["login", name, "--url", &descriptor.url, "--workspace", workspace.as_str().unwrap(), "--pin", &pin];
    let login = client.scry(&args, &format!("{}\n", server.mint()));
    assert_eq!(code(&login), 0, "{}", err(&login));
    assert_eq!(code(&client.scry(&["use", "local"], "")), 0);
}

#[test]
fn folders_copy_and_move_between_two_workspaces() {
    let (here, there) = (World::new(), World::new());
    // Files over 64 KiB cannot be read from this daemon: a transfer that
    // meets one stops there.
    let mut limited = settings();
    limited.limits.file_observation_bytes = 65_536;
    let _here_daemon = serve(&here, limited);
    let _there_daemon = serve(&there, settings());
    let source = rooted(&here);
    login_to(&here, "there", &there);
    let dest = PathBuf::from(there.work.to_str().unwrap().trim_start_matches(r"\\?\"));
    let added = here.scry(&["--connection", "there", "root", "add", text(&dest)], "");
    assert_eq!(code(&added), 0, "{}", err(&added));

    let tree_dir = source.join("tree");
    std::fs::create_dir_all(tree_dir.join("sub").join("deep")).unwrap();
    std::fs::create_dir_all(tree_dir.join("empty")).unwrap();
    std::fs::write(tree_dir.join("a.txt"), "a\n").unwrap();
    std::fs::write(tree_dir.join("sub").join("b.md"), "# b\n").unwrap();
    std::fs::write(tree_dir.join("sub").join("deep").join("c.bin"), [0u8, 159, 146, 150, 255]).unwrap();
    let whole = tree(&tree_dir);

    // A copy into an existing folder keeps the name; the source stays.
    let copied = here.scry(&["cp", text(&tree_dir), text(&dest), "--to-connection", "there"], "");
    assert_eq!(code(&copied), 0, "{}", err(&copied));
    assert_eq!(fields(&copied)[1], "copied");
    assert_eq!(tree(&dest.join("tree")), whole);
    assert_eq!(tree(&tree_dir), whole);
    // Again: the destination exists; --replace sends it to that host's Trash.
    std::fs::write(dest.join("tree").join("a.txt"), "theirs\n").unwrap();
    let exists = here.scry(&["cp", "-r", text(&tree_dir), text(&dest), "--to-connection", "there"], "");
    assert_eq!(code(&exists), 1, "{}", err(&exists));
    assert!(err(&exists).contains("exists (directory)"), "{}", err(&exists));
    let replaced = here.scry(&["cp", text(&tree_dir), text(&dest), "--to-connection", "there", "--replace"], "");
    assert_eq!(code(&replaced), 0, "{}", err(&replaced));
    assert_eq!(fields(&replaced)[1..], ["copied", "replaced"]);
    assert_eq!(tree(&dest.join("tree")), whole);
    assert_eq!(std::fs::read_to_string(there.trash().join("tree").join("a.txt")).unwrap(), "theirs\n");

    // A move: everything arrives and is checked, then the source goes.
    let moved = here.scry(&["mv", text(&tree_dir), text(&dest.join("moved")), "--to-connection", "there"], "");
    assert_eq!(code(&moved), 0, "{}", err(&moved));
    assert_eq!(fields(&moved)[1], "moved");
    assert_eq!(tree(&dest.join("moved")), whole);
    assert!(!tree_dir.exists(), "the source is deleted");
    assert!(!here.trash().exists(), "permanently, not to Trash");

    // A single file, at a revision that is not its own: nothing moves.
    std::fs::write(source.join("one.txt"), "one\n").unwrap();
    let stale =
        here.scry(&["mv", text(&source.join("one.txt")), text(&dest), "--to-connection", "there", "--rev", "rOld"], "");
    assert_eq!(code(&stale), 1, "{}", err(&stale));
    assert!(!dest.join("one.txt").exists() && source.join("one.txt").exists());
    let one = here.scry(&["mv", text(&source.join("one.txt")), text(&dest), "--to-connection", "there"], "");
    assert_eq!(code(&one), 0, "{}", err(&one));
    assert_eq!(std::fs::read_to_string(dest.join("one.txt")).unwrap(), "one\n");
    assert!(!source.join("one.txt").exists());

    // Interrupted: the third file cannot be read. What arrived is reported
    // and stays; the source is untouched.
    let big = source.join("big");
    std::fs::create_dir_all(&big).unwrap();
    std::fs::write(big.join("a.txt"), "a\n").unwrap();
    std::fs::write(big.join("b.txt"), "b\n").unwrap();
    std::fs::write(big.join("z.bin"), vec![7u8; 100_000]).unwrap();
    let before = tree(&big);
    let stopped = here.scry(&["mv", text(&big), text(&dest), "--to-connection", "there"], "");
    assert_eq!(code(&stopped), 1, "{}", err(&stopped));
    assert!(err(&stopped).contains("the source is untouched, and 2 of its files arrived"), "{}", err(&stopped));
    let printed = out(&stopped);
    let arrived: Vec<&str> = printed.lines().map(|line| line.split('\t').next().unwrap()).collect();
    assert_eq!(arrived, ["arrived", "arrived"], "{}", out(&stopped));
    assert_eq!(tree(&big), before);
    let landed: Vec<String> = tree(&dest.join("big")).into_iter().map(|(name, _)| name).collect();
    assert_eq!(landed, ["a.txt", "b.txt"]);
    assert_eq!(pending(&here), Vec::<Value>::new(), "settled changes leave no record");
    assert!(
        !here.client.join("transfers").read_dir().is_ok_and(|mut dir| dir.next().is_some()),
        "temporary storage is emptied"
    );

    // Links are neither files nor folders: listed as skipped; a move that
    // skipped any keeps its source.
    #[cfg(unix)]
    {
        let linked = source.join("linked");
        std::fs::create_dir_all(&linked).unwrap();
        std::fs::write(linked.join("f.txt"), "f\n").unwrap();
        std::os::unix::fs::symlink("f.txt", linked.join("link")).unwrap();
        let kept = here.scry(&["mv", text(&linked), text(&dest), "--to-connection", "there"], "");
        assert_eq!(code(&kept), 1, "{}", err(&kept));
        assert!(
            out(&kept).lines().any(|line| line.starts_with("skipped\t") && line.ends_with("/linked/link")),
            "{}",
            out(&kept)
        );
        assert!(err(&kept).contains("the source was kept"), "{}", err(&kept));
        assert!(linked.join("link").exists() && linked.join("f.txt").exists());
        assert_eq!(std::fs::read_to_string(dest.join("linked").join("f.txt")).unwrap(), "f\n");
    }
}
