//! Routes: the same messages reach a daemon through its local descriptor,
//! SSH, a container's exec bridge or published port, and private WSS. Each
//! route bootstraps, issues and lists tokens, creates, lists, attaches to
//! and ends a session, and loses its transport under an attachment without
//! the session ending. A test that needs `sshd` or a container engine the
//! host lacks prints why it skips.

#[cfg(unix)]
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use scryne_integration_tests::require::skip;
#[cfg(unix)]
use scryne_integration_tests::sshd::{SSHD_PLACES, Sshd, session_env};
#[cfg(unix)]
use scryne_integration_tests::{ChildDaemon, Key, Watched, exit_within, fields, find, kill_helper, scry};
use scryne_integration_tests::{Forwarder, World, code, err, out, serve};
#[cfg(target_os = "linux")]
use scryne_integration_tests::{container, free_port};
use scryne_protocol::descriptor;
#[cfg(unix)]
use scryne_protocol::methods::CredentialSource;
#[cfg(unix)]
use scryned::credentials::Store;
#[cfg(target_os = "linux")]
use scryned::daemon;
use scryned::platform;
use scryned::settings::{Settings, to_toml};

/// Over profile `name`: a token issued and listed, a session created in
/// `dir`, listed and attached to, the route cut under the attachment by
/// `cut` (given the attached `scry`'s process ID), the session still
/// running on a new connection, then ended.
#[cfg(unix)]
fn session_flow(world: &World, name: &str, dir: &str, cut: &dyn Fn(u32)) {
    let used = world.scry(&["use", name], "");
    assert_eq!(code(&used), 0, "{}", err(&used));
    let issued = world.scry(&["token", "issue", "--label", "second"], "");
    assert_eq!(code(&issued), 0, "{}", err(&issued));
    assert_eq!(out(&issued).lines().count(), 2, "an ID, then a secret");
    let listed = world.scry(&["token", "list"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    assert!(out(&listed).lines().any(|line| line.ends_with("second\tissued\tlive")), "{}", out(&listed));

    let added = world.scry(&["root", "add", dir], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    let created = world.scry(&["new", "--cwd", dir, "--", "/bin/sh", "-c", "echo route-ready; exec cat"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!((listed[0].as_str(), listed[2].as_str()), (session.as_str(), "running"), "{listed:?}");

    let mut attach = world.spawn(&["attach", &session]);
    let screen = Watched::new(attach.stdout.take().unwrap());
    screen.wait_for("route-ready");
    let mut keys = attach.stdin.take().unwrap();
    keys.write_all(b"typed-over-route\r").unwrap();
    screen.wait_for("typed-over-route");
    cut(attach.id());
    // The heartbeat bound: a ping every 10 s, its reply within 10 s.
    let lost = exit_within(&mut attach, Duration::from_secs(25));
    let mut stderr = String::new();
    attach.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
    assert_eq!(lost, Some(1), "losing the route ends the attachment: {stderr}");
    assert!(stderr.contains("lost") || stderr.contains("closed"), "{stderr}");

    let listed = world.scry(&["ls"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    let listed = fields(&listed);
    assert_eq!(
        (listed[0].as_str(), listed[2].as_str()),
        (session.as_str(), "running"),
        "the session outlived the route"
    );
    // A new attach over a new route (a new helper, for a remote route).
    let mut again = world.spawn(&["attach", &session]);
    let screen = Watched::new(again.stdout.take().unwrap());
    screen.wait_for("typed-over-route");
    let mut keys = again.stdin.take().unwrap();
    keys.write_all(b"after-the-cut\r").unwrap();
    screen.wait_for("after-the-cut");
    keys.write_all(b"\x1d").unwrap();
    let detached = again.wait_with_output().unwrap();
    assert_eq!(code(&detached), 0, "{}", err(&detached));
    let listed = fields(&world.scry(&["ls"], ""));
    let ended = world.scry(&["end", &session, "--rev", &listed[1]], "");
    assert_eq!(code(&ended), 0, "{}", err(&ended));
    let listed = fields(&world.scry(&["ls"], ""));
    assert!(listed[2].starts_with("exited:"), "{listed:?}");
}

#[cfg(unix)]
#[test]
fn the_local_route_survives_losing_its_connection() {
    let world = World::new();
    let daemon = serve(&world, scryne_integration_tests::settings());
    let secret = world.mint();
    let login = world.scry(&["login"], &format!("{secret}\n"));
    assert_eq!(code(&login), 0, "{}", err(&login));
    // The descriptor names the route; a forwarder on it can be cut.
    let proxy = Forwarder::to(daemon.addresses[0]);
    let mut descriptor = world.descriptor();
    descriptor.url = format!("wss://127.0.0.1:{}/rpc", proxy.port);
    platform::write_private(&world.paths.descriptor(), &serde_json::to_vec(&descriptor).unwrap()).unwrap();
    let dir = std::fs::canonicalize(&world.root).unwrap();
    session_flow(&world, "local", dir.to_str().unwrap(), &|_| proxy.cut());
}

/// A throwaway CA and a node certificate it issued for `localhost`.
struct Authority {
    ca: String,
    chain: PathBuf,
    key: PathBuf,
    leaf_pin: String,
}

fn authority(dir: &Path) -> Authority {
    let ca_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut ca_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca_params.distinguished_name.push(rcgen::DnType::CommonName, "scry routes test CA");
    ca_params.key_usages = vec![rcgen::KeyUsagePurpose::KeyCertSign, rcgen::KeyUsagePurpose::CrlSign];
    let ca = ca_params.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(ca_params, ca_key);
    let node_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut node_params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap();
    node_params.distinguished_name.push(rcgen::DnType::CommonName, "localhost");
    let node = node_params.signed_by(&node_key, &issuer).unwrap();
    platform::private_dir(dir).unwrap();
    let (chain, key) = (dir.join("node.crt"), dir.join("node.key"));
    std::fs::write(&chain, format!("{}{}", node.pem(), ca.pem())).unwrap();
    platform::write_private(&key, node_key.serialize_pem().as_bytes()).unwrap();
    let leaf_pin = descriptor::pin(node.der()).unwrap().hex();
    Authority { ca: ca.pem(), chain, key, leaf_pin }
}

#[test]
fn private_wss_trusts_a_local_ca_or_a_provisioned_pin() {
    let world = World::new();
    let issued = authority(&world.root.join("tls"));
    let other = authority(&world.root.join("other"));
    let settings = Settings::parse(&to_toml(&serde_json::json!({"listeners": [
        {"address": "127.0.0.1:0"},
        {"address": "127.0.0.1:0", "certificateFile": issued.chain, "keyFile": issued.key},
    ], "profileDetection": {"enabled": false}, "profiles": {"shell": {"name": "Shell", "kind": "shell"}}})))
    .unwrap();
    let daemon = serve(&world, settings);
    let private = daemon.addresses[1];
    let proxy = Forwarder::to(private);
    let url = format!("wss://localhost:{}/rpc", proxy.port);
    let workspace = world.descriptor().workspace_id.as_str().to_string();
    let secret = world.mint();
    let ca = world.root.join("ca.pem");
    std::fs::write(&ca, &issued.ca).unwrap();
    let other_ca = world.root.join("other-ca.pem");
    std::fs::write(&other_ca, &other.ca).unwrap();
    let ca = ca.to_str().unwrap();
    let stdin = format!("{secret}\n");

    // Nothing is sent before the certificate checks out.
    let login = |name: &str, args: &[&str]| {
        let mut all = vec!["login", name];
        all.extend_from_slice(args);
        world.scry(&all, &stdin)
    };
    let refused = login("wrong", &["--url", &url, "--workspace", &workspace, "--ca", other_ca.to_str().unwrap()]);
    assert_eq!(code(&refused), 1, "another CA's chain: {}", err(&refused));
    assert!(err(&refused).contains("TLS"), "{}", err(&refused));
    let by_address = format!("wss://127.0.0.1:{}/rpc", private.port());
    let refused = login("wrong", &["--url", &by_address, "--workspace", &workspace, "--ca", ca]);
    assert_eq!(code(&refused), 1, "a name the certificate does not cover: {}", err(&refused));
    let refused = login("wrong", &["--url", &url, "--workspace", "wsElsewhere", "--ca", ca]);
    assert_eq!(code(&refused), 1, "{}", err(&refused));
    assert!(err(&refused).contains(&format!("serves workspace {workspace}")), "{}", err(&refused));
    let refused = login("wrong", &["--url", &by_address, "--workspace", &workspace, "--pin", &other.leaf_pin]);
    assert_eq!(code(&refused), 1, "another key: {}", err(&refused));
    assert!(!world.profiles().contains("wrong"), "{}", world.profiles());
    let usage = login("wrong", &["--url", &url]);
    assert_eq!(code(&usage), 2, "a private WSS profile names its workspace: {}", err(&usage));

    let trusted = login("tailnet", &["--url", &url, "--workspace", &workspace, "--ca", ca]);
    assert_eq!(code(&trusted), 0, "{}", err(&trusted));
    assert_eq!(out(&trusted), format!("tailnet\t{workspace}\n"));
    let pinned = login("pinned", &["--url", &by_address, "--workspace", &workspace, "--pin", &issued.leaf_pin]);
    assert_eq!(code(&pinned), 0, "{}", err(&pinned));
    let listed = world.scry(&["--connection", "pinned", "token", "list"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    // A cut route leaves the profile working on the next connection.
    proxy.cut();
    let listed = world.scry(&["--connection", "tailnet", "token", "list"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    assert!(!world.profiles().contains(&secret), "profiles never hold a secret");
    // A remote daemon is given absolute paths in its host's syntax.
    let relative = world.scry(&["--connection", "tailnet", "root", "add", "work"], "");
    assert_eq!(code(&relative), 2, "{}", err(&relative));
    assert!(err(&relative).contains("relative"), "{}", err(&relative));

    #[cfg(unix)]
    {
        let dir = std::fs::canonicalize(&world.root).unwrap();
        session_flow(&world, "tailnet", dir.to_str().unwrap(), &|_| proxy.cut());
    }
}

#[cfg(unix)]
#[test]
fn ssh_route_to_this_machine() {
    let Some(sshd) = find("sshd", SSHD_PLACES) else {
        skip("ssh_route_to_this_machine", "sshd", "no sshd on this host");
        return;
    };
    for program in ["ssh", "ssh-keygen", "pgrep"] {
        if find(program, &[]).is_none() {
            skip("ssh_route_to_this_machine", "sshd", &format!("no {program} on this host"));
            return;
        }
    }
    let mut world = World::new();
    let remote = ChildDaemon::serve(&world);
    let server = Sshd::start(&world, &sshd);
    let workspace = world.descriptor().workspace_id.as_str().to_string();
    let pin = world.descriptor().spki_sha256.hex();
    let scry = scry();
    let scry = scry.to_str().unwrap();

    // A host whose key is not the known one: ssh refuses it, nothing is
    // minted and no profile is made.
    world.env = vec![("SCRY_SSH".into(), server.mistrusting.clone().into())];
    let refused = world.scry(&["login", "box", "--ssh", "route-test", "--remote-scry", scry], "");
    assert_eq!(code(&refused), 1, "{}", err(&refused));
    assert!(!world.profiles().contains("box"));
    assert!(Store::open(&world.paths.state, 64).unwrap().rows().is_empty(), "nothing was minted");

    // One ssh run reads the descriptor and mints a token.
    world.env = vec![("SCRY_SSH".into(), server.trusting.clone().into())];
    let login = world.scry(&["login", "box", "--ssh", "route-test", "--remote-scry", scry], "");
    assert_eq!(code(&login), 0, "{}", err(&login));
    assert_eq!(out(&login), format!("box\t{workspace}\n"));
    let rows = Store::open(&world.paths.state, 64).unwrap().rows();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].label.as_str(), rows[0].source), ("scry box", CredentialSource::Cli));
    let secrets = platform::read_private(&world.client.join("secrets.json")).unwrap();
    let secrets: serde_json::Value = serde_json::from_slice(&secrets).unwrap();
    assert!(!world.profiles().contains(secrets["box"].as_str().unwrap()), "profiles never hold a secret");

    let dir = std::fs::canonicalize(&world.root).unwrap();
    session_flow(&world, "box", dir.to_str().unwrap(), &kill_helper);

    // A key that is not the pinned one fails before the token is sent.
    let path = world.client.join("profiles.json");
    let profiles = String::from_utf8(platform::read_private(&path).unwrap()).unwrap();
    platform::write_private(&path, profiles.replace(&pin, &"0".repeat(64)).as_bytes()).unwrap();
    let refused = world.scry(&["--connection", "box", "ls"], "");
    assert_eq!(code(&refused), 1, "{}", err(&refused));
    assert!(err(&refused).contains("TLS"), "{}", err(&refused));
    platform::write_private(&path, profiles.as_bytes()).unwrap();

    // The bridge starts a daemon that is not running, as the local route
    // does, and `version` never does.
    drop(remote);
    #[cfg(target_os = "linux")]
    {
        let version = world.scry(&["--connection", "box", "version"], "");
        assert!(out(&version).contains("scryned\tunreachable"), "{}", out(&version));
        let listed = world.scry(&["--connection", "box", "ls"], "");
        let started = daemon::answering(&world.paths).is_some();
        assert!(scryne_integration_tests::stop_detached(&world.paths.state), "the started daemon never stopped");
        assert_eq!(code(&listed), 0, "{}", err(&listed));
        assert!(started);
    }
}

/// A session over the test `sshd` runs with the world's HOME and
/// directories, never the user's own.
#[cfg(unix)]
#[test]
fn ssh_sessions_run_with_the_worlds_home_and_directories() {
    let test = "ssh_sessions_run_with_the_worlds_home_and_directories";
    let Some(sshd) = find("sshd", SSHD_PLACES) else {
        skip(test, "sshd", "no sshd on this host");
        return;
    };
    for program in ["ssh", "ssh-keygen"] {
        if find(program, &[]).is_none() {
            skip(test, "sshd", &format!("no {program} on this host"));
            return;
        }
    }
    let world = World::new();
    let server = Sshd::start(&world, &sshd);
    let printed = std::process::Command::new(&server.trusting).args(["route-test", "env"]).output().unwrap();
    assert_eq!(code(&printed), 0, "{}", err(&printed));
    let printed = out(&printed);
    for (name, value) in session_env(&world) {
        let line = format!("{name}={}", value.display());
        assert!(printed.lines().any(|set| set == line), "no {line} in the session's environment:\n{printed}");
    }
}

/// Login with `--podman` or `--docker` through the exec bridge and through
/// the published port; the whole flow over the bridge, killing it. Linux
/// only: the container runs this build's binaries.
#[cfg(target_os = "linux")]
fn container_route(engine: &str) {
    let port = free_port();
    let container = match container(engine, port) {
        Ok(container) => container,
        Err(why) => {
            skip(&format!("the {engine} route"), engine, &why);
            return;
        }
    };
    let mut world = World::new();
    // The engine finds its containers under the user's own home.
    if let Some(home) = std::env::var_os("HOME") {
        world.env.push(("HOME".into(), home));
    }
    let flag = format!("--{engine}");
    let scry = "/opt/scryne/scry";
    let login = world.scry(&["login", "box", &flag, &container.name, "--remote-scry", scry], "");
    assert_eq!(code(&login), 0, "{}", err(&login));
    let login = fields(&login);
    let [name, workspace] = &login[..] else { panic!("{login:?}") };
    assert_eq!(name, "box");
    let published = format!("127.0.0.1:{port}");
    let direct =
        world.scry(&["login", "direct", &flag, &container.name, "--remote-scry", scry, "--published", &published], "");
    assert_eq!(code(&direct), 0, "{}", err(&direct));
    assert_eq!(fields(&direct), ["direct", workspace.as_str()], "one workspace on both");
    let listed = world.scry(&["--connection", "direct", "token", "list"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    let labels: Vec<_> = out(&listed).lines().map(|line| line.split('\t').nth(2).unwrap().to_string()).collect();
    assert_eq!(labels, ["scry box", "scry direct"], "one exec minted each");
    #[cfg(unix)]
    session_flow(&world, "box", "/root", &kill_helper);
    let profiles = world.profiles();
    assert!(!profiles.contains("ssh"), "no container route uses SSH: {profiles}");
}

#[cfg(target_os = "linux")]
#[test]
fn podman_route_through_exec_and_the_published_port() {
    container_route("podman");
}

#[cfg(target_os = "linux")]
#[test]
fn docker_route_through_the_docker_command() {
    container_route("docker");
}

#[test]
fn profiles_from_before_remote_routes_still_load() {
    let world = World::new();
    platform::private_dir(&world.client).unwrap();
    let old = r#"{"installationId": "inst1", "current": "local", "profiles": {"local": {"route": {"kind": "local"}, "workspaceId": "w1"}}}"#;
    platform::write_private(&world.client.join("profiles.json"), old.as_bytes()).unwrap();
    let used = world.scry(&["use", "local"], "");
    assert_eq!(code(&used), 0, "{}", err(&used));
}

/// The harness's `sshd` on beta's world of an empty sandbox, and alpha's
/// connection profile `box` for it, logged in over `ssh` that trusts the
/// host; or why `test` skips.
#[cfg(unix)]
fn ssh_workspace(test: &str) -> Option<(scryne_integration_tests::Sandbox, Sshd)> {
    let Some(sshd) = find("sshd", SSHD_PLACES) else {
        skip(test, "sshd", "no sshd on this host");
        return None;
    };
    for program in ["ssh", "ssh-keygen"] {
        if find(program, &[]).is_none() {
            skip(test, "sshd", &format!("no {program} on this host"));
            return None;
        }
    }
    let sandbox = scryne_integration_tests::Sandbox::empty();
    let server = Sshd::start(&sandbox.beta, &sshd);
    let scry = scry();
    let args = ["login", "box", "--ssh", "route-test", "--remote-scry", scry.to_str().unwrap()];
    let login = sandbox.alpha.scry_with(&args, "", &[("SCRY_SSH", server.trusting.as_os_str())]);
    assert_eq!(code(&login), 0, "{}", err(&login));
    Some((sandbox, server))
}

/// `scry tui` on alpha's profiles with `ssh` as `wrapper`.
#[cfg(unix)]
fn tui_over(sandbox: &scryne_integration_tests::Sandbox, wrapper: &Path) -> scryne_integration_tests::Tty {
    sandbox.tui_with(140, 32, &["--glyphs", "unicode"], &[("SCRY_SSH", wrapper.to_str().unwrap())])
}

/// The runs of `wrapper` that carried a connection (`scry remote bridge`),
/// each true when it ran in `BatchMode`; the login's own are another
/// wrapper's.
#[cfg(unix)]
fn bridges(server: &Sshd, wrapper: &Path) -> Vec<bool> {
    let name = format!("{} ", wrapper.file_name().unwrap().to_str().unwrap());
    let calls = server.calls();
    let bridged = calls.iter().filter(|call| call.starts_with(&name) && call.contains("remote bridge"));
    bridged.map(|call| call.contains("BatchMode=yes")).collect()
}

/// A workspace's connection over SSH runs `ssh` in `BatchMode`: to a host
/// that would ask for a password, its band says `ssh` needs an answer, and
/// no prompt is drawn over the screen, then or a moment later.
#[cfg(unix)]
#[test]
fn a_password_only_hosts_band_says_it_needs_an_answer_and_nothing_is_drawn_over_the_screen() {
    let test = "a_password_only_hosts_band_says_it_needs_an_answer_and_nothing_is_drawn_over_the_screen";
    let Some((sandbox, server)) = ssh_workspace(test) else { return };
    let tty = tui_over(&sandbox, &server.password_only);
    let shot = tty.wait_for("ssh needs an answer");
    for words in ["(publickey,password)", "Reconnect to answer it", "ssh ✗"] {
        assert!(shot.contains(words), "{words}:\n{}", shot.text());
    }
    assert_eq!(bridges(&server, &server.password_only), [true], "one run, in BatchMode: {:?}", server.calls());
    std::thread::sleep(Duration::from_secs(2));
    let shot = tty.shot();
    assert!(!shot.text().to_lowercase().contains("password:"), "a prompt over the screen:\n{}", shot.text());
    assert!(shot.contains("ssh needs an answer"), "not retried by itself:\n{}", shot.text());
    assert_eq!(bridges(&server, &server.password_only), [true], "{:?}", server.calls());
}

/// Reconnect of a workspace whose `ssh` needs an answer hands `ssh` the
/// terminal, suspending `scry tui` as Add workspace… does: a host key `ssh`
/// does not know fails in `BatchMode`; Reconnect asks in the terminal,
/// answered `yes` the workspace connects, and `scry tui` is back.
#[cfg(unix)]
#[test]
fn reconnect_hands_ssh_the_terminal_when_the_connection_needs_an_answer() {
    let test = "reconnect_hands_ssh_the_terminal_when_the_connection_needs_an_answer";
    let Some((sandbox, server)) = ssh_workspace(test) else { return };
    let tty = tui_over(&sandbox, &server.asking);
    let shot = tty.wait_for("ssh needs an answer");
    assert!(shot.contains("Host key") && shot.contains("verification failed"), "{}", shot.text());
    assert!(!shot.contains("continue connecting"), "nothing asks over the screen:\n{}", shot.text());
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('r')]);
    let shot = tty.wait_for("continue connecting");
    assert!(shot.contains("asks before workspace box reconnects"), "{}", shot.text());
    tty.type_text("yes");
    tty.key(Key::Enter);
    tty.wait_until("box connected over ssh", |shot| shot.lines().iter().any(|line| line.contains("ssh ●")));
    assert_eq!(bridges(&server, &server.asking), [true, false], "BatchMode, then the terminal: {:?}", server.calls());
}

/// Ctrl+C at `ssh`'s password prompt after Reconnect ends `ssh`, not
/// `scry tui`: it comes back, and the band says `ssh` needs an answer again.
#[cfg(unix)]
#[test]
fn ctrl_c_at_a_reconnects_password_prompt_returns_to_scry_tui() {
    let test = "ctrl_c_at_a_reconnects_password_prompt_returns_to_scry_tui";
    let Some((sandbox, server)) = ssh_workspace(test) else { return };
    let tty = tui_over(&sandbox, &server.password_only);
    tty.wait_for("ssh needs an answer");
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('r')]);
    let shot = tty.wait_until("ssh's password prompt", |shot| shot.text().to_lowercase().contains("password:"));
    assert!(shot.contains("asks before workspace box reconnects"), "{}", shot.text());
    tty.key(Key::Ctrl('c'));
    tty.wait_for("Projects");
    tty.wait_for("ssh needs an answer");
    assert_eq!(&bridges(&server, &server.password_only)[..2], [true, false], "{:?}", server.calls());
}
