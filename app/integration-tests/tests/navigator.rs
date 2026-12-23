//! Spec 018's navigator end to end: the built `scry tui` in a terminal
//! session of the sandbox's host daemon, against its temporary workspaces.

use scryne_integration_tests::{ChildDaemon, Detached, Key, Sandbox, Shot, Tty, out};

/// Atlas's project ID on alpha.
fn atlas(sandbox: &Sandbox) -> String {
    let projects = out(&sandbox.alpha.scry_ok(&["--connection", "alpha", "project", "list"], ""));
    let line = projects.lines().find(|line| line.contains("\tatlas")).expect("atlas is a project");
    line.split('\t').next().unwrap().to_string()
}

/// Starts a session of atlas from a launch profile of alpha's daemon.
fn launch(sandbox: &Sandbox, project: &str, profile: &str) {
    let cwd = sandbox.alpha.work.join("atlas");
    let cwd = cwd.to_str().unwrap().trim_start_matches(r"\\?\");
    let args = ["--connection", "alpha", "new", "--project", project, "--cwd", cwd, "--profile", profile];
    sandbox.alpha.scry_ok(&args, "");
}

/// The navigator's text on a row: right of the caret's column, left of the
/// divider, its trailing blanks trimmed.
fn row(line: &str) -> String {
    let inside: String = line.chars().skip(1).take_while(|c| !('│'..='\u{257f}').contains(c)).collect();
    inside.trim_end().to_string()
}

/// The rows of the navigator, top to bottom, that hold `text`.
fn rows_with(shot: &Shot, text: &str) -> Vec<(usize, String)> {
    shot.lines().iter().enumerate().filter(|(_, line)| line.contains(text)).map(|(at, line)| (at, row(line))).collect()
}

/// Spec acceptance 4: the fixture agent, from a launch profile marked as an
/// agent, and Fixture shell, the same program from one that is not, each
/// sit in their group's place with no label, the shell a shell though the
/// daemon sees an agent asking in it; with a second of each, both sit under
/// AGENTS and SHELLS.
#[test]
fn agents_and_shells_are_told_apart_by_launch_profile_alone() {
    let sandbox = Sandbox::with_agent_and_its_twin();
    let project = atlas(&sandbox);
    launch(&sandbox, &project, "fixture-agent");
    launch(&sandbox, &project, "fixture-shell");
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    let shot = tty.wait_until("one agent and one shell, both asking", |shot| {
        let asking = |text: &str| rows_with(shot, text).first().is_some_and(|(_, row)| row.ends_with("? input"));
        asking("◆ Fixture agent") && asking("❯ Fixture shell")
    });
    assert!(!shot.contains("AGENTS") && !shot.contains("SHELLS"), "no labels:\n{}", shot.text());
    for text in ["◆ Fixture agent", "❯ Fixture shell"] {
        let (_, row) = &rows_with(&shot, text)[0];
        assert!(row.starts_with(&format!("  {text}")), "in the label's place: {row:?}\n{}", shot.text());
    }

    launch(&sandbox, &project, "fixture-agent");
    launch(&sandbox, &project, "fixture-shell");
    let shot = tty.wait_until("two of each, labelled", |shot| {
        rows_with(shot, "◆ Fixture agent").len() == 2 && rows_with(shot, "❯ Fixture shell").len() == 2
    });
    let at = |text: &str| rows_with(&shot, text).iter().map(|(at, _)| *at).collect::<Vec<_>>();
    let (agents, shells) = (at("AGENTS"), at("SHELLS"));
    assert_eq!((agents.len(), shells.len()), (1, 1), "{}", shot.text());
    let order = [agents[0], at("◆ Fixture agent")[0], at("◆ Fixture agent")[1], shells[0], at("❯ Fixture shell")[0]];
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}\n{}", shot.text());
    assert_eq!(at("❯ Fixture shell")[1], order[4] + 1, "{}", shot.text());
    for (_, row) in rows_with(&shot, "◆ Fixture agent").into_iter().chain(rows_with(&shot, "❯ Fixture shell")) {
        assert!(row.starts_with("    ") && !row.starts_with("     "), "under the label's text: {row:?}");
    }
}

/// The band of the workspace `name` shows `route ●`: connected.
fn connected(tty: &Tty, name: &str, route: &str) -> Shot {
    tty.wait_until(&format!("{name} connected over {route}"), |shot| {
        rows_with(shot, name).iter().any(|(_, row)| row.ends_with(&format!("{route} ●")))
    })
}

/// Spec acceptance 3, this machine: from no profiles and no daemon, Add
/// workspace… for this machine asks nothing, starts alpha's daemon, mints
/// its token, and the band shows `local ●`; the profile is stored and
/// current.
#[test]
fn add_workspace_for_this_machine_asks_nothing_and_connects() {
    let sandbox = Sandbox::empty();
    // Stops the daemon this test starts through the TUI, however it ends.
    let _started = Detached::started_by(&sandbox.alpha, None);
    let tty = sandbox.started_empty(120, 32, &[]);
    let shot = tty.shot();
    assert!(shot.contains("A workspace is a scryned daemon"), "{}", shot.text());
    assert!(shot.contains("Connect to this machine"), "scryned is there to start:\n{}", shot.text());
    tty.click(shot.locate("Add workspace…"));
    tty.wait_for("asks nothing");
    tty.key(Key::Enter);
    connected(&tty, "local", "local");
    let profiles = sandbox.alpha.profiles();
    assert!(profiles.contains("\"local\"") && profiles.contains("\"current\": \"local\""), "{profiles}");
    assert!(sandbox.alpha.descriptor().url.starts_with("wss://"), "alpha's daemon runs");
}

/// Spec acceptance 3's other half: with no `scryned` to start
/// (`SCRYNED_BIN` names no program), Connect to this machine appears once a
/// daemon here answers. It connects without asking (with `scryned` there,
/// which mints the token).
#[test]
fn connect_to_this_machine_once_a_daemon_answers() {
    let sandbox = Sandbox::empty();
    let tty = sandbox.tui_with(120, 32, &["--glyphs", "unicode"], &[]);
    tty.wait_for("No workspaces.");
    assert!(!tty.shot().contains("Connect to this machine"));
    let _alpha = ChildDaemon::serve(&sandbox.alpha);
    tty.wait_for("Connect to this machine");
    tty.key(Key::Ctrl('q'));
    tty.wait_gone("No workspaces.");
    let tty = sandbox.started_empty(120, 32, &[]);
    let shot = tty.wait_for("Connect to this machine");
    tty.click(shot.locate("Connect to this machine"));
    connected(&tty, "local", "local");
}

/// Spec 022, First start (022 questions 03, 5): with no profiles and no
/// daemon running, but `scryned` installed beside `scry`, the empty state
/// offers Connect to this machine, which starts the daemon and connects.
#[test]
fn connect_to_this_machine_is_offered_when_scryned_is_beside_scry() {
    let sandbox = Sandbox::empty();
    // Stops the daemon this test starts through the TUI, however it ends.
    let _started = Detached::started_by(&sandbox.alpha, None);
    // An empty `SCRYNED_BIN` is unset: `scry` starts the `scryned` beside it.
    let tty = sandbox.tui_with(120, 32, &["--glyphs", "unicode"], &[("SCRYNED_BIN", "")]);
    let shot = tty.wait_for("Connect to this machine");
    assert!(shot.contains("No workspaces.") && shot.contains("Add workspace…"), "{}", shot.text());
    assert!(!sandbox.alpha.paths.descriptor().exists(), "no daemon runs yet");
    tty.click(shot.locate("Connect to this machine"));
    connected(&tty, "local", "local");
    assert!(sandbox.alpha.descriptor().url.starts_with("wss://"), "alpha's daemon runs");
}

/// WSS with beta's URL, workspace ID and pin: a wrong secret returns to
/// the dialog with the daemon's message and every value kept; the minted
/// secret then connects.
#[test]
fn add_workspace_over_wss_says_why_a_wrong_secret_fails_and_keeps_the_values() {
    let sandbox = Sandbox::empty();
    let tty = sandbox.started_empty(140, 32, &[]);
    tty.click(tty.shot().locate("Add workspace…"));
    tty.wait_for("asks nothing");
    let descriptor = sandbox.beta.descriptor();
    let pin = serde_json::to_value(descriptor.spki_sha256).unwrap();
    tty.key(Key::Left);
    tty.wait_for("Workspace ID");
    tty.key(Key::Tab);
    tty.paste(&descriptor.url);
    tty.key(Key::Tab);
    tty.paste(descriptor.workspace_id.as_str());
    tty.key(Key::Tab);
    tty.paste(&format!("sha256:{}", pin.as_str().unwrap()));
    tty.key(Key::Tab);
    tty.type_text("wrong");
    tty.key(Key::Enter);
    let shot = tty.wait_for("Not added:");
    assert!(shot.contains(&descriptor.url) && shot.contains(descriptor.workspace_id.as_str()), "{}", shot.text());
    assert!(shot.contains("•••••") && !shot.contains("wrong"), "{}", shot.text());
    assert!(!sandbox.alpha.profiles().contains("127.0.0.1"), "nothing stored: {}", sandbox.alpha.profiles());
    for _ in 0.."wrong".len() {
        tty.key(Key::Backspace);
    }
    tty.paste(&sandbox.beta.mint());
    tty.key(Key::Enter);
    connected(&tty, "127.0.0.1", "wss");
    assert!(sandbox.alpha.profiles().contains("\"127.0.0.1\""), "{}", sandbox.alpha.profiles());
}

/// Podman or Docker, when this host has it: the container's `scry` mints
/// the token over exec, asking nothing. Linux only: the container runs
/// this build's binaries.
#[cfg(target_os = "linux")]
fn add_container(engine: &str) {
    use scryne_integration_tests::{container, free_port, require::skip};
    let container = match container(engine, free_port()) {
        Ok(container) => container,
        Err(why) => {
            skip(&format!("Add workspace… for {engine}"), engine, &why);
            return;
        }
    };
    let sandbox = Sandbox::empty();
    // The engine finds its containers under the user's own home.
    let home = std::env::var("HOME").unwrap_or_default();
    let tty = sandbox.started_empty(140, 32, &[("HOME", &home)]);
    tty.click(tty.shot().locate("Add workspace…"));
    tty.wait_for("asks nothing");
    tty.keys(&if engine == "podman" { vec![Key::Right, Key::Right] } else { vec![Key::Right, Key::Right, Key::Right] });
    tty.wait_for("Remote scry");
    tty.key(Key::Down);
    tty.paste(&container.name);
    tty.key(Key::Down);
    tty.keys(&[Key::Backspace; 4]);
    tty.paste("/opt/scryne/scry");
    tty.key(Key::Enter);
    tty.wait_until(&format!("the {engine} band connected"), |shot| {
        shot.lines().iter().any(|line| row(line).ends_with(&format!("{engine} ●")))
    });
    let profiles = sandbox.alpha.profiles();
    assert!(
        profiles.contains(&format!("\"engine\": \"{engine}\"")) && profiles.contains(&container.name),
        "{profiles}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn add_workspace_for_a_podman_container() {
    add_container("podman");
}

#[cfg(target_os = "linux")]
#[test]
fn add_workspace_for_a_docker_container() {
    add_container("docker");
}

/// Opens the context menu of the band of `name` and chooses `command`.
fn band_command(tty: &Tty, name: &str, command: &str) {
    let before = tty.wait_for(&format!("▣ {name}"));
    tty.right_click(before.locate(&format!("▣ {name}")));
    tty.click(tty.menu_entry(&before, command));
}

/// The secret alpha's client stores for the profile `name`.
fn stored_secret(sandbox: &Sandbox, name: &str) -> Option<String> {
    let text = std::fs::read_to_string(sandbox.alpha.client.join("secrets.json")).unwrap_or_default();
    let secrets: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    secrets.get(name).and_then(serde_json::Value::as_str).map(str::to_string)
}

/// Logs the host's client in to beta with `secret`, as another client with
/// a copy of the token would; whether beta took it.
fn copy_logs_in(sandbox: &Sandbox, name: &str, secret: &str) -> bool {
    let descriptor = sandbox.beta.descriptor();
    let pin = serde_json::to_value(descriptor.spki_sha256).unwrap();
    let login = [
        "login",
        name,
        "--url",
        &descriptor.url,
        "--workspace",
        descriptor.workspace_id.as_str(),
        "--pin",
        &format!("sha256:{}", pin.as_str().unwrap()),
    ];
    sandbox.host.scry(&login, &format!("{secret}\n")).status.success()
}

/// The sessions alpha's daemon lists, by ID.
fn session_ids(sandbox: &Sandbox) -> Vec<String> {
    let listed = out(&sandbox.alpha.scry_ok(&["--connection", "alpha", "ls"], ""));
    listed.lines().filter_map(|line| line.split('\t').next()).map(str::to_string).collect()
}

/// The tokens alpha's daemon has issued, as `scry token list` lists them.
fn tokens(sandbox: &Sandbox) -> usize {
    out(&sandbox.alpha.scry_ok(&["--connection", "alpha", "token", "list"], "")).lines().count()
}

/// Spec Management 2 and acceptance 2: Remove says what stays and hides
/// alpha, whose daemon keeps its running shell; its profile and token stay
/// and the client state lists it hidden. Add workspace… for this machine
/// then shows it again with its stored token: no token is minted.
#[test]
fn a_removed_workspace_keeps_its_sessions_and_add_workspace_shows_it_again_without_a_login() {
    let sandbox = Sandbox::new();
    let project = atlas(&sandbox);
    launch(&sandbox, &project, "shell");
    let sessions = session_ids(&sandbox);
    assert_eq!(sessions.len(), 1, "the shell runs");
    let minted = tokens(&sandbox);
    let tty = sandbox.started(120, 32);
    band_command(&tty, "alpha", "Remove workspace…");
    let shot = tty.wait_for("Remove workspace alpha?");
    assert!(shot.contains("untouched and keep running"), "{}", shot.text());
    tty.key(Key::Char('r'));
    let shot = tty.wait_gone("▣ alpha");
    assert!(shot.contains("▣ beta") && shot.contains("Removed alpha from the navigator"), "{}", shot.text());
    let state = std::fs::read_to_string(sandbox.alpha.client.join("tui-state.toml")).unwrap();
    assert!(state.contains("hidden_workspaces = [\"alpha\"]"), "{state}");
    assert!(sandbox.alpha.profiles().contains("\"alpha\"") && stored_secret(&sandbox, "alpha").is_some());
    assert_eq!(session_ids(&sandbox), sessions, "its shell runs on");
    assert_eq!(sandbox.alpha.state_of(&sessions[0]), "running");

    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('n')]);
    tty.wait_for("asks nothing");
    tty.key(Key::Enter);
    let shot = connected(&tty, "alpha", "local");
    assert!(shot.contains("no login was needed"), "{}", shot.text());
    assert_eq!(tokens(&sandbox), minted, "no token was minted");
    assert!(
        !std::fs::read_to_string(sandbox.alpha.client.join("tui-state.toml")).unwrap().contains("hidden_workspaces")
    );
}

/// Spec Management 3 and acceptance 2, connected: Forget and revoke…
/// revokes the connection's token on beta's daemon, so a client with a
/// copy of it is refused, then deletes beta's profile and token here.
#[test]
fn forget_and_revoke_revokes_the_token_so_a_copy_of_it_is_refused() {
    let sandbox = Sandbox::new();
    let secret = stored_secret(&sandbox, "beta").expect("beta's token is stored");
    assert!(copy_logs_in(&sandbox, "copy", &secret), "the copy works before");
    let tty = sandbox.started(120, 32);
    band_command(&tty, "beta", "Forget and revoke…");
    let shot = tty.wait_for("Forget and revoke beta?");
    assert!(shot.contains("Revokes this connection's token"), "{}", shot.text());
    tty.key(Key::Char('f'));
    let shot = tty.wait_for("Revoked beta's token");
    assert!(!shot.contains("▣ beta") && shot.contains("▣ alpha"), "{}", shot.text());
    assert!(!sandbox.alpha.profiles().contains("\"beta\""), "{}", sandbox.alpha.profiles());
    assert_eq!(stored_secret(&sandbox, "beta"), None);
    let refused = sandbox.host.scry(&["--connection", "copy", "project", "list"], "");
    assert!(!refused.status.success(), "the daemon refuses the revoked token");
    assert!(!copy_logs_in(&sandbox, "again", &secret), "and every login with it");
}

/// Spec Management 3 and acceptance 2, not connected: with beta's daemon
/// stopped, Forget and revoke… says the token stays valid until revoked on
/// its host, deletes beta's profile and token here, and the daemon, once
/// running again, still accepts the token.
#[test]
fn forget_while_disconnected_deletes_here_and_the_daemon_still_accepts_the_token() {
    let mut sandbox = Sandbox::new();
    let secret = stored_secret(&sandbox, "beta").expect("beta's token is stored");
    let tty = sandbox.started(120, 32);
    drop(sandbox.daemons.remove(1));
    tty.wait_until("beta unreachable", |shot| rows_with(shot, "▣ beta").iter().any(|(_, row)| !row.ends_with('●')));
    band_command(&tty, "beta", "Forget and revoke…");
    let shot = tty.wait_for("Forget and revoke beta?");
    assert!(shot.contains("beta is not connected") && shot.contains("token stays valid until it"), "{}", shot.text());
    tty.key(Key::Char('f'));
    let shot = tty.wait_gone("▣ beta");
    assert!(shot.contains("Forgot beta"), "{}", shot.text());
    assert!(!sandbox.alpha.profiles().contains("\"beta\""), "{}", sandbox.alpha.profiles());
    assert_eq!(stored_secret(&sandbox, "beta"), None);
    sandbox.daemons.push(ChildDaemon::serve(&sandbox.beta));
    assert!(copy_logs_in(&sandbox, "copy", &secret), "the daemon still accepts the token");
}

/// Spec Management 2: Rename changes the profile's name, its token's key
/// and the client state's keys together; after a restart the band has the
/// new name and atlas is still expanded under it.
#[test]
fn a_renamed_workspace_keeps_its_name_and_expansion_after_a_restart() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("▾ ◇ atlas");
    band_command(&tty, "alpha", "Rename workspace…");
    tty.wait_for("Name: alpha");
    tty.keys(&[Key::Backspace; 5]);
    tty.type_text("home");
    tty.key(Key::Enter);
    let shot = tty.wait_for("▣ home");
    assert!(shot.contains("▾ ◇ atlas") && !shot.contains("▣ alpha"), "{}", shot.text());
    let profiles = sandbox.alpha.profiles();
    assert!(profiles.contains("\"home\"") && !profiles.contains("\"alpha\""), "{profiles}");
    assert!(stored_secret(&sandbox, "home").is_some() && stored_secret(&sandbox, "alpha").is_none());
    assert!(out(&sandbox.alpha.scry_ok(&["--connection", "home", "project", "list"], "")).contains("atlas"));
    tty.key(Key::Ctrl('q'));
    tty.wait_until("the shell's own screen", |shot| shot.screen.active == scryne_protocol::screen::ScreenName::Primary);

    let again = sandbox.started(120, 32);
    let shot = again.wait_for("▣ home");
    assert!(shot.contains("▾ ◇ atlas") && !shot.contains("▣ alpha"), "{}", shot.text());
    let state = std::fs::read_to_string(sandbox.alpha.client.join("tui-state.toml")).unwrap();
    assert!(state.contains("home") && !state.contains("alpha"), "{state}");
}

/// The harness's `sshd` on beta's world, whose daemon a session there
/// reaches, or why the test skips.
#[cfg(unix)]
fn ssh_server(test: &str) -> Option<(Sandbox, scryne_integration_tests::Sshd)> {
    use scryne_integration_tests::require::skip;
    use scryne_integration_tests::sshd::SSHD_PLACES;
    use scryne_integration_tests::{Sshd, find};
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
    let sandbox = Sandbox::empty();
    let server = Sshd::start(&sandbox.beta, &sshd);
    Some((sandbox, server))
}

/// `scry tui` from no profiles with `ssh` as `wrapper`, Add workspace… for
/// the SSH host `route-test` with this build's `scry` on it, submitted.
#[cfg(unix)]
fn add_over_ssh(sandbox: &Sandbox, wrapper: &std::path::Path) -> Tty {
    let tty = sandbox.started_empty(140, 32, &[("SCRY_SSH", wrapper.to_str().unwrap())]);
    tty.click(tty.shot().locate("Add workspace…"));
    tty.wait_for("asks nothing");
    tty.key(Key::Right);
    tty.wait_for("user@host");
    tty.key(Key::Down);
    tty.type_text("route-test");
    tty.key(Key::Down);
    tty.keys(&[Key::Backspace; 4]);
    tty.paste(scryne_integration_tests::scry().to_str().unwrap());
    tty.key(Key::Enter);
    tty
}

/// The wrapper runs that minted a token (`scry remote login`), each true
/// when it ran in `BatchMode`.
#[cfg(unix)]
fn logins(server: &scryne_integration_tests::Sshd) -> Vec<bool> {
    let calls = server.calls();
    calls.iter().filter(|call| call.contains("remote login")).map(|call| call.contains("BatchMode=yes")).collect()
}

/// Spec acceptance 3, SSH: with the host key known, the `BatchMode` run
/// mints the token and the workspace connects; `scry tui` never suspends.
#[cfg(unix)]
#[test]
fn add_workspace_over_ssh_asks_nothing_when_ssh_needs_no_answer() {
    let Some((sandbox, server)) = ssh_server("add_workspace_over_ssh_asks_nothing_when_ssh_needs_no_answer") else {
        return;
    };
    let tty = add_over_ssh(&sandbox, &server.trusting);
    connected(&tty, "route-test", "ssh");
    assert_eq!(logins(&server), [true], "one run, in BatchMode: {:?}", server.calls());
    let profiles = sandbox.alpha.profiles();
    assert!(profiles.contains("\"route-test\"") && profiles.contains("\"destination\": \"route-test\""), "{profiles}");
}

/// Spec acceptance 3, SSH: a host whose key is not the known one fails in
/// `BatchMode` for a reason no answer changes, so the dialog says why at
/// once, its values kept, and nothing is stored.
#[cfg(unix)]
#[test]
fn add_workspace_over_ssh_to_a_mistrusted_host_says_why() {
    let Some((sandbox, server)) = ssh_server("add_workspace_over_ssh_to_a_mistrusted_host_says_why") else {
        return;
    };
    let tty = add_over_ssh(&sandbox, &server.mistrusting);
    let shot = tty.wait_for("Not added:");
    assert!(shot.contains("Host key") && shot.contains("route-test"), "{}", shot.text());
    assert_eq!(logins(&server), [true], "no run in the terminal: {:?}", server.calls());
    assert!(!sandbox.alpha.profiles().contains("route-test"), "{}", sandbox.alpha.profiles());
}

/// Spec acceptance 3, SSH: a host key `ssh` does not know fails in
/// `BatchMode`, so `scry tui` hands `ssh` the terminal to ask. Answered
/// `no`, the TUI returns to the dialog with `ssh`'s reason; tried again
/// and answered `yes`, it returns and the workspace connects.
#[cfg(unix)]
#[test]
fn add_workspace_over_ssh_suspends_while_ssh_asks() {
    let Some((sandbox, server)) = ssh_server("add_workspace_over_ssh_suspends_while_ssh_asks") else {
        return;
    };
    let tty = add_over_ssh(&sandbox, &server.asking);
    let shot = tty.wait_for("continue connecting");
    assert!(shot.contains("asks before workspace route-test is added"), "{}", shot.text());
    tty.type_text("no");
    tty.key(Key::Enter);
    let shot = tty.wait_for("Not added:");
    // The reason wraps where the dialog's width ends it, which a long
    // temporary path moves: macOS's put `Host key` and `verification
    // failed` on two rows.
    let reason = shot.contains("Host key") && shot.contains("verification failed");
    assert!(reason && shot.contains("route-test"), "{}", shot.text());
    assert_eq!(logins(&server), [true, false], "{:?}", server.calls());

    tty.key(Key::Enter);
    tty.wait_for("continue connecting");
    tty.type_text("yes");
    tty.key(Key::Enter);
    connected(&tty, "route-test", "ssh");
    assert_eq!(logins(&server), [true, false, true, false], "{:?}", server.calls());
    assert!(sandbox.alpha.profiles().contains("\"route-test\""), "{}", sandbox.alpha.profiles());
}

/// Finding (021 Phase 11): Add workspace…'s check of the new token runs
/// `ssh` in `BatchMode` too. A host whose login took a key but whose next
/// connection asks for a password draws no prompt over the screen: the
/// workspace is added with the token the login minted, and its band says
/// `ssh` needs an answer.
#[cfg(unix)]
#[test]
fn add_workspace_over_ssh_checks_the_new_token_in_batch_mode() {
    let test = "add_workspace_over_ssh_checks_the_new_token_in_batch_mode";
    let Some((sandbox, server)) = ssh_server(test) else {
        return;
    };
    let tty = add_over_ssh(&sandbox, &server.password_after_login);
    let shot = tty.wait_for("ssh needs an answer");
    assert!(shot.contains("Reconnect to answer it"), "{}", shot.text());
    assert!(!shot.text().to_lowercase().contains("password:"), "a prompt over the screen:\n{}", shot.text());
    assert_eq!(logins(&server), [true], "{:?}", server.calls());
    let calls = server.calls();
    let bridged: Vec<&String> = calls.iter().filter(|call| call.contains("remote bridge")).collect();
    assert!(bridged.len() >= 2, "the check, then the workspace's connection: {calls:?}");
    assert!(bridged.iter().all(|call| call.contains("BatchMode=yes")), "{calls:?}");
    let profiles = sandbox.alpha.profiles();
    assert!(profiles.contains("\"route-test\""), "{profiles}");
    std::thread::sleep(std::time::Duration::from_secs(2));
    let shot = tty.shot();
    assert!(!shot.text().to_lowercase().contains("password:"), "a prompt over the screen:\n{}", shot.text());
}

/// Ctrl+C at `ssh`'s question ends `ssh`, not `scry tui`: the TUI comes
/// back with the dialog saying why, its values kept.
#[cfg(unix)]
#[test]
fn ctrl_c_at_ssh_s_question_returns_to_the_dialog() {
    let Some((sandbox, server)) = ssh_server("ctrl_c_at_ssh_s_question_returns_to_the_dialog") else {
        return;
    };
    let tty = add_over_ssh(&sandbox, &server.asking);
    tty.wait_for("continue connecting");
    tty.key(Key::Ctrl('c'));
    let shot = tty.wait_for("Not added:");
    assert!(shot.contains("route-test"), "{}", shot.text());
    assert!(!sandbox.alpha.profiles().contains("route-test"), "{}", sandbox.alpha.profiles());
}

/// Spec acceptance 1, the tree: atlas's one folder at the top of Files,
/// folders first with `▸`, each changed file's letter and a mark on the
/// folder holding a change; a changed and an unchanged file open from it;
/// a folder expanded shows `▾` and stays expanded after a restart.
#[test]
fn the_files_tree_opens_changed_and_unchanged_files_and_keeps_expansion_after_a_restart() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 40);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    let ends =
        |shot: &Shot, text: &str, end: char| rows_with(shot, text).first().is_some_and(|(_, row)| row.ends_with(end));
    let shot = tty.wait_until("atlas's files with their changes", |shot| {
        ends(shot, "· TODO.md", '?') && ends(shot, "· README.md", 'M') && ends(shot, "▸ docs", '±')
    });
    let (files, _) = rows_with(&shot, "FILES")[0].clone();
    let tree: Vec<String> = shot.lines()[files + 2..files + 9].iter().map(|line| row(line)).collect();
    let starts = [
        "    ▸ docs",
        "    ▸ images",
        "    ▸ src",
        "    ▸ tools",
        "      · CHANGELOG.md",
        "      · README.md",
        "      · TODO.md",
    ];
    for (row, start) in tree.iter().zip(starts) {
        assert!(row.starts_with(start), "{row:?} is {start:?}…:\n{}", shot.text());
    }
    assert_eq!(tree[4], "      · CHANGELOG.md", "committed, so no letter");

    // An unchanged file and a changed one open from the tree.
    tty.click(shot.locate("CHANGELOG.md"));
    tty.key(Key::Enter);
    tty.wait_for("Unpushed: the sandbox fixtures.");
    tty.click(tty.shot().locate("· README.md"));
    tty.key(Key::Enter);
    tty.wait_for("A fixture repository for the Scry TUI");

    // A folder expanded, its staged change lettered, kept across a restart.
    tty.click(tty.shot().locate("▸ docs"));
    tty.key(Key::Right);
    tty.wait_until("docs expanded", |shot| ends(shot, "▾ docs", '±') && ends(shot, "· design.md", 'M'));
    tty.key(Key::Ctrl('q'));
    tty.wait_until("the shell's own screen", |shot| shot.screen.active == scryne_protocol::screen::ScreenName::Primary);
    let again = sandbox.started(120, 40);
    again.wait_until("docs still expanded", |shot| ends(shot, "▾ docs", '±') && ends(shot, "· design.md", 'M'));
    let state = std::fs::read_to_string(sandbox.alpha.client.join("tui-state.toml")).unwrap();
    assert!(state.contains("expanded_folders") && state.contains("\"docs\""), "{state}");
}

/// Spec acceptance 1: a folder of 2005 files lists its first 2000, then a
/// row saying how many more there are and that Find file reaches them.
#[test]
fn a_folder_of_2005_files_lists_2000_and_says_how_many_more_find_file_reaches() {
    let sandbox = Sandbox::new();
    let many = sandbox.alpha.work.join("notes").join("many");
    std::fs::create_dir_all(&many).unwrap();
    for n in 0..2005 {
        std::fs::write(many.join(format!("entry-{n:04}.md")), "").unwrap();
    }
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("▸ ◇ notes"));
    tty.key(Key::Right);
    tty.click(tty.wait_for("▸ many").locate("many"));
    tty.key(Key::Right);
    tty.wait_for("entry-0000.md");
    tty.key(Key::End);
    let shot = tty.wait_for("5 more entries; Find");
    assert!(shot.contains("entry-1999.md") && !shot.contains("entry-2000.md"), "{}", shot.text());
}

/// Finding (020 Phase 12): the Files tree watches its expanded folders, so
/// a folder a shell makes in atlas's expanded `docs` appears in the tree
/// with no user action.
#[test]
fn a_folder_a_shell_makes_in_an_expanded_folder_appears_with_no_user_action() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 40);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.click(tty.wait_for("▸ docs").locate("▸ docs"));
    tty.key(Key::Right);
    tty.wait_for("design.md");
    tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('t')]);
    // New shell here on the selected folder starts the shell in it.
    tty.wait_for("Input → shell Shell · docs");
    tty.wait_for("control free");
    tty.type_text("mkdir made-by-shell\r");
    let shot = tty.wait_until("the shell's folder in the tree", |shot| !rows_with(shot, "▸ made-by-shell").is_empty());
    assert!(sandbox.alpha.work.join("atlas").join("docs").join("made-by-shell").is_dir(), "{}", shot.text());
}

/// Whether the first navigator row holding `text` ends in `end`.
fn ends(shot: &Shot, text: &str, end: char) -> bool {
    rows_with(shot, text).first().is_some_and(|(_, row)| row.ends_with(end))
}

/// Spec acceptance 1, filter part: Changed shows the changes and the
/// folders above them, a deleted file lettered `D` that opens as its last
/// committed text in Diff; All shows every entry again; Show hidden files
/// off, from the filter bar's menu, leaves hidden entries out; the name
/// filter finds a file in a folder never expanded; Changed, the text and
/// Show hidden files are as they were after a restart.
#[test]
fn the_filter_bar_shows_changes_and_names_and_keeps_them_after_a_restart() {
    let sandbox = Sandbox::new();
    let repo = sandbox.alpha.work.join("atlas");
    scryne_integration_tests::git(&repo, &["rm", "-q", "src/routes.rs"]);
    std::fs::write(repo.join(".draft.md"), "A hidden draft.\n").unwrap();
    let tty = sandbox.started(120, 40);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    let shot = tty.wait_until("atlas's files", |shot| ends(shot, "· .draft.md", '?') && shot.contains("All │ Changed"));
    assert!(shot.contains("⌕ filter"), "{}", shot.text());

    // Changed: only the changes, under their folders, expanded.
    let bar = shot.locate("All │ Changed");
    tty.click((bar.0 + 6, bar.1));
    let shot = tty.wait_until("Changed", |shot| ends(shot, "· routes.rs", 'D') && ends(shot, "· design.md", 'M'));
    for row in ["▾ src", "▾ docs", "· README.md", "· TODO.md"] {
        assert!(shot.contains(row), "{row}:\n{}", shot.text());
    }
    assert!(!shot.contains("images") && !shot.contains("CHANGELOG"), "{}", shot.text());
    tty.click(shot.locate("· routes.rs"));
    tty.key(Key::Enter);
    tty.wait_for("Where a new panel opens");

    // All again; then Show hidden files off from the bar's menu.
    tty.click(tty.shot().locate("All │ Changed"));
    let shot = tty.wait_until("All", |shot| shot.contains("▸ images") && shot.contains("· .draft.md"));
    tty.right_click(shot.locate("All │ Changed"));
    tty.click(tty.menu_entry(&shot, "Show hidden files"));
    let shot = tty.wait_gone("· .draft.md");
    assert!(shot.contains("▸ images"), "{}", shot.text());

    // The name filter finds design.md in docs, never expanded.
    let field = shot.locate("⌕ filter");
    tty.click((field.0 + 2, field.1));
    tty.type_text("design");
    let shot = tty.wait_until("the name filter", |shot| ends(shot, "· design.md", 'M') && shot.contains("▾ docs"));
    assert!(
        shot.contains("⌕ design") && !shot.contains("▸ images") && !shot.contains("· README.md"),
        "{}",
        shot.text()
    );
    let bar = shot.locate("All │ Changed");
    tty.click((bar.0 + 6, bar.1));
    tty.wait_until("Changed and the name", |shot| ends(shot, "· design.md", 'M') && !shot.contains("· TODO.md"));
    tty.key(Key::Ctrl('q'));
    tty.wait_until("the shell's own screen", |shot| shot.screen.active == scryne_protocol::screen::ScreenName::Primary);

    let again = sandbox.started(120, 40);
    let shot =
        again.wait_until("the filter as it was", |shot| shot.contains("⌕ design") && ends(shot, "· design.md", 'M'));
    assert!(!shot.contains("· TODO.md") && !shot.contains("· README.md"), "{}", shot.text());
    let state = std::fs::read_to_string(sandbox.alpha.client.join("tui-state.toml")).unwrap();
    for text in ["files_filters", "changed = true", "text = \"design\"", "hidden = false"] {
        assert!(state.contains(text), "{text}: {state}");
    }
    // Esc on the bar clears the text; Changed stays, hidden files still off.
    again.click(shot.locate("⌕ design"));
    again.key(Key::Esc);
    again.wait_until("Changed alone", |shot| ends(shot, "· TODO.md", '?') && !shot.contains("· .draft.md"));
}

/// 017 Phase 14's finding, end to end: a file New file here creates is
/// found by Find file at once, well inside the daemon's ten seconds of
/// name index, by the same query asked again. Notes is no repository, so
/// no change lists the file first.
#[test]
fn a_new_file_is_found_by_find_file_at_once_with_the_same_query() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("▸ ◇ notes"));
    tty.key(Key::Right);
    tty.wait_for("▾ ◇ notes");
    let find = |tty: &Tty| {
        tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('o')]);
        tty.wait_for("type to search names");
        tty.type_text("idea");
    };
    // The first search builds the root's name index.
    find(&tty);
    let shot = tty.wait_for("ideas.md");
    let searched = std::time::Instant::now();
    assert!(!shot.contains(" drafts/idea-two.md"), "{}", shot.text());
    tty.key(Key::Esc);
    tty.wait_gone("type to search names");

    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('h')]);
    tty.wait_for("Save makes any that are missing");
    tty.type_text("drafts/idea-two.md");
    tty.key(Key::Enter);
    tty.wait_until("the new file's tab", |shot| shot.line(0).contains("idea-two.md"));
    tty.type_text("# Another idea");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Created idea-two.md");

    find(&tty);
    // The picker's row, not the status line's full path.
    tty.wait_for(" drafts/idea-two.md");
    assert!(searched.elapsed() < std::time::Duration::from_secs(10), "found only once the index aged");
}

/// Opens the context menu of the first row holding `row` and chooses
/// `command`.
fn row_command(tty: &Tty, row: &str, command: &str) {
    let before = tty.wait_for(row);
    tty.right_click(before.locate(row));
    tty.click(tty.menu_entry(&before, command));
}

/// Alpha's projects as `scry project list` prints them.
fn projects(sandbox: &Sandbox) -> String {
    out(&sandbox.alpha.scry_ok(&["--connection", "alpha", "project", "list"], ""))
}

/// Spec Management 4 and 6 and acceptance 2: New project… with a `~/`
/// path, which alpha's daemon expands to its home; Add folder… from the
/// `+ Add folder…` row gives two project folder rows; Remove from project
/// takes one away again, leaving it registered; the last folder's removal
/// is refused with its reason; Rename project… renames it for the daemon.
#[test]
fn new_project_with_a_home_path_then_add_remove_and_rename_its_folders() {
    let sandbox = Sandbox::new();
    for folder in ["fresh", "extra"] {
        std::fs::create_dir_all(sandbox.alpha.work.join(folder)).unwrap();
    }
    std::fs::write(sandbox.alpha.work.join("fresh").join("plan.md"), "# Plan\n").unwrap();
    let tty = sandbox.started(160, 40);
    tty.click(tty.shot().locate("▣ alpha"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('p')]);
    tty.wait_for("In workspace alpha, for every client");
    tty.type_text("fresh");
    tty.key(Key::Tab);
    tty.type_text("~/work/");
    // Completion from the folder typed so far, which alpha's daemon lists
    // with `~` as its home, each shown with the host's separator.
    let shown = |name: &str| if cfg!(windows) { format!(r"{name}\") } else { format!("{name}/") };
    let shot = tty.wait_for(&shown("atlas"));
    assert!(shot.contains(&shown("notes")), "{}", shot.text());
    tty.type_text("fresh");
    tty.key(Key::Enter);
    let shot = tty.wait_for("Created project fresh in alpha");
    assert!(shot.contains("▾ ◇ fresh") && shot.contains("· plan.md"), "{}", shot.text());
    let listed = projects(&sandbox);
    assert!(listed.lines().any(|line| line.contains("\tfresh\troot:")), "{listed}");
    let roots = out(&sandbox.alpha.scry_ok(&["--connection", "alpha", "root", "list"], ""));
    assert!(roots.lines().any(|line| line.contains("work") && line.ends_with("fresh\tpresent")), "{roots}");

    tty.click(tty.shot().locate("+ Add folder…"));
    tty.wait_for("Project fresh in workspace alpha");
    tty.type_text("~/work/extra");
    tty.key(Key::Enter);
    let shot = tty.wait_until("two project folder rows", |shot| {
        !rows_with(shot, "   ▸ fresh").is_empty() && !rows_with(shot, "   ▸ extra").is_empty()
    });
    assert!(shot.contains("Added "), "{}", shot.text());

    row_command(&tty, "   ▸ extra", "Remove from project");
    // Its notice, not the row's going: the menu covers the row until the
    // click closes it.
    let shot = tty.wait_for("the folder stays registered");
    assert!(!shot.contains("▸ extra") && shot.contains("· plan.md"), "{}", shot.text());
    let roots = out(&sandbox.alpha.scry_ok(&["--connection", "alpha", "root", "list"], ""));
    assert!(roots.lines().any(|line| line.ends_with("extra\tpresent")), "still registered: {roots}");

    tty.click(tty.shot().locate("◇ fresh"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('u')]);
    let shot = tty.wait_for("is fresh's last folder");
    assert!(shot.contains("Remove from project:"), "{}", shot.text());
    assert!(projects(&sandbox).lines().any(|line| line.contains("\tfresh\troot:")), "nothing changed");

    row_command(&tty, "◇ fresh", "Rename project…");
    tty.wait_for("Project fresh in workspace alpha");
    tty.keys(&[Key::Backspace; 5]);
    tty.type_text("seedling");
    tty.key(Key::Enter);
    tty.wait_for("▾ ◇ seedling");
    let listed = projects(&sandbox);
    assert!(listed.contains("\tseedling\t") && !listed.contains("\tfresh\t"), "{listed}");
}

/// Spec Folder completion 2 (021 Phase 08): New project… on beta
/// completes a folder outside its roots, with `~` for its host's home,
/// which beta's daemon expands and lists, and creates the project there.
#[test]
fn new_project_on_beta_completes_a_folder_outside_its_roots() {
    let sandbox = Sandbox::new();
    for folder in ["far", "near"] {
        std::fs::create_dir_all(sandbox.beta.root.join("outer").join(folder)).unwrap();
    }
    let shown = |name: &str| if cfg!(windows) { format!(r"{name}\") } else { format!("{name}/") };
    let tty = sandbox.started(160, 40);
    tty.click(tty.shot().locate("▣ beta"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('p')]);
    tty.wait_for("In workspace beta, for every client");
    tty.type_text("far");
    tty.key(Key::Tab);
    tty.type_text("~/ou");
    tty.wait_for(&shown("outer"));
    tty.key(Key::Tab);
    let shot = tty.wait_for("~/outer/▏");
    assert!(shot.contains(&shown("far")) && shot.contains(&shown("near")), "{}", shot.text());
    tty.type_text("f");
    tty.key(Key::Tab);
    tty.wait_for("~/outer/far/▏");
    tty.key(Key::Enter);
    tty.wait_for("Created project far in beta");
    let roots = out(&sandbox.alpha.scry_ok(&["--connection", "beta", "root", "list"], ""));
    let far = if cfg!(windows) { r"outer\far" } else { "outer/far" };
    assert!(roots.lines().any(|line| line.contains(far)), "registered outside beacon: {roots}");
}

/// Starts a session of `project` in `folder` of alpha's work from the
/// Shell launch profile; its ID.
fn shell_in(sandbox: &Sandbox, project: &str, folder: &str) -> String {
    let before = session_ids(sandbox);
    let cwd = sandbox.alpha.work.join(folder);
    let cwd = cwd.to_str().unwrap().trim_start_matches(r"\\?\");
    let args = ["--connection", "alpha", "new", "--project", project, "--cwd", cwd, "--profile", "shell"];
    sandbox.alpha.scry_ok(&args, "");
    session_ids(sandbox).into_iter().find(|id| !before.contains(id)).expect("a new session")
}

/// Spec Management 5 and acceptance 2: Remove project… lists the
/// project's shells; Keep running, the default, leaves atlas's running
/// under `No project`; End them ends notes's before the project goes.
#[test]
fn remove_project_keeps_its_shells_running_or_ends_them() {
    let sandbox = Sandbox::new();
    let atlas = atlas(&sandbox);
    let notes_line = projects(&sandbox);
    let notes = notes_line.lines().find(|line| line.contains("\tnotes\t")).unwrap().split('\t').next().unwrap();
    let kept = shell_in(&sandbox, &atlas, "atlas");
    let ended = shell_in(&sandbox, notes, "notes");
    let tty = sandbox.started(140, 40);

    row_command(&tty, "◇ atlas", "Remove project…");
    let shot = tty.wait_for("Remove project atlas?");
    assert!(shot.contains("No file is deleted") && shot.contains("(running)"), "{}", shot.text());
    assert!(shot.contains("Keep running") && shot.contains("End them"), "{}", shot.text());
    tty.key(Key::Enter);
    let shot = tty.wait_for("run on under No project");
    assert!(!shot.contains("◇ atlas") && shot.contains("No project"), "{}", shot.text());
    assert!(!projects(&sandbox).contains("\tatlas\t"));
    assert_eq!(sandbox.alpha.state_of(&kept), "running", "it keeps running");

    row_command(&tty, "◇ notes", "Remove project…");
    tty.wait_for("Remove project notes?");
    tty.key(Key::Char('e'));
    let shot = tty.wait_for("were ended");
    assert!(!shot.contains("◇ notes"), "{}", shot.text());
    assert!(!projects(&sandbox).contains("\tnotes\t"));
    assert_ne!(sandbox.alpha.state_of(&ended), "running", "it was ended");
    assert_eq!(sandbox.alpha.state_of(&kept), "running");
}

/// The navigator's rows holding `text`, by screen line, with the first
/// cell of each to click.
fn nav_rows(shot: &Shot, text: &str) -> Vec<(u16, u16)> {
    shot.lines()
        .iter()
        .enumerate()
        .filter(|(_, line)| row(line).contains(text))
        .map(|(at, _)| (3, u16::try_from(at).unwrap()))
        .collect()
}

/// Whether a line right of the navigator, the status line apart, holds
/// `text`: a tab or a view names the session.
fn shown_right(shot: &Shot, text: &str) -> bool {
    let lines = shot.lines();
    lines[..lines.len() - 1].iter().any(|line| {
        let right: String = line.chars().skip_while(|c| !('│'..='\u{257f}').contains(c)).collect();
        right.contains(text)
    })
}

/// The `scry ls` line of `session` on alpha: ID, revision, state,
/// control, name, project.
fn listed(sandbox: &Sandbox, session: &str) -> Option<Vec<String>> {
    let listed = out(&sandbox.alpha.scry_ok(&["--connection", "alpha", "ls"], ""));
    listed.lines().find(|line| line.starts_with(session)).map(|line| line.split('\t').map(str::to_string).collect())
}

/// Spec Management 7 and 8 and acceptance 2: a shell started with no
/// project sits under `No project`; Rename agent or shell… names it in its
/// row and its tab, for the daemon too; Move to project… moves it to
/// notes, and `No project` goes.
#[test]
fn rename_a_shell_in_its_row_and_tab_then_move_it_from_no_project() {
    let sandbox = Sandbox::new();
    let before = session_ids(&sandbox);
    let cwd = sandbox.alpha.work.join("notes");
    let cwd = cwd.to_str().unwrap().trim_start_matches(r"\\?\");
    sandbox.alpha.scry_ok(&["--connection", "alpha", "new", "--cwd", cwd, "--profile", "shell"], "");
    let shell = session_ids(&sandbox).into_iter().find(|id| !before.contains(id)).expect("a new session");
    let notes = projects(&sandbox);
    let notes = notes.lines().find(|line| line.contains("\tnotes\t")).unwrap().split('\t').next().unwrap().to_string();
    let tty = sandbox.started(140, 40);
    let shot = tty.wait_for("No project");
    let at = nav_rows(&shot, "❯ Shell")[0];
    tty.click(at);
    tty.key(Key::Enter);
    tty.wait_until("its tab", |shot| shown_right(shot, "Shell"));

    let before = tty.shot();
    tty.right_click(at);
    tty.click(tty.menu_entry(&before, "Rename agent or shell…"));
    tty.wait_for("Empty restores the automatic name");
    tty.keys(&[Key::Backspace; 5]);
    tty.type_text("scratch");
    tty.key(Key::Enter);
    let shot = tty.wait_until("the new name in its row and tab", |shot| {
        !nav_rows(shot, "❯ scratch").is_empty() && shown_right(shot, "scratch") && !shown_right(shot, "Shell ")
    });
    assert!(shot.contains("Renamed Shell to scratch"), "{}", shot.text());
    assert_eq!(listed(&sandbox, &shell).unwrap()[4], "scratch", "the daemon's label");

    let before = tty.shot();
    tty.right_click(nav_rows(&shot, "❯ scratch")[0]);
    tty.click(tty.menu_entry(&before, "Move to project…"));
    tty.wait_for("scratch is in No project");
    tty.type_text("notes");
    tty.key(Key::Enter);
    let shot = tty.wait_for("Moved scratch to notes");
    assert!(!shot.contains("No project"), "{}", shot.text());
    assert_eq!(listed(&sandbox, &shell).unwrap()[5], notes, "in notes for the daemon");
    assert_eq!(sandbox.alpha.state_of(&shell), "running", "it kept running");
}

/// Spec Management 8 and acceptance 2: End agent or shell… asks, then ends
/// the fixture agent; Resume agent or shell starts a new session by its
/// profile's resume rule, which types `resumed` as its answer, and opens
/// it; Remove agent or shell clears the exited one's row.
#[test]
fn end_resume_and_remove_the_fixture_agent() {
    let sandbox = Sandbox::with_agent();
    let project = atlas(&sandbox);
    launch(&sandbox, &project, "fixture-agent");
    let first = session_ids(&sandbox)[0].clone();
    let tty = sandbox.started(140, 40);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    let shot = tty.wait_for("◆ Fixture agent");

    let before = tty.shot();
    tty.right_click(nav_rows(&shot, "◆ Fixture agent")[0]);
    tty.click(tty.menu_entry(&before, "End agent or shell…"));
    let shot = tty.wait_for("End Fixture agent?");
    assert!(shot.contains("Its last screen stays"), "{}", shot.text());
    assert_eq!(sandbox.alpha.state_of(&first), "running", "nothing ends before the answer");
    tty.key(Key::Char('e'));
    tty.wait_for("Ended Fixture agent");
    assert!(sandbox.alpha.state_of(&first).starts_with("exited"), "{}", sandbox.alpha.state_of(&first));
    // Ended on purpose: no error on its row, its project or Attention.
    let shot = tty.wait_for("○ ended");
    assert!(!shot.contains("✗"), "{}", shot.text());

    let before = tty.shot();
    tty.right_click(nav_rows(&before, "◆ Fixture agent")[0]);
    tty.click(tty.menu_entry(&before, "Resume agent or shell"));
    tty.wait_for("Resumed Fixture agent");
    let shot = tty.wait_until("the resumed agent's answer in its view", |shot| {
        // Typed by the rule, then the answer it gave; a narrow view wraps it.
        shown_right(shot, "resumed")
            && shown_right(shot, "you answered")
            && nav_rows(shot, "◆ Fixture agent").len() == 2
    });
    assert!(shot.contains("AGENTS"), "two agents, labelled:\n{}", shot.text());
    let ids = session_ids(&sandbox);
    let second = ids.iter().find(|id| **id != first).expect("a new session").clone();
    assert_eq!(listed(&sandbox, &second).unwrap()[5], project, "in its project");

    // The exited one is listed first, as it started first.
    let before = tty.shot();
    tty.right_click(nav_rows(&shot, "◆ Fixture agent")[0]);
    tty.click(tty.menu_entry(&before, "Remove agent or shell"));
    let shot = tty.wait_until("one agent row", |shot| nav_rows(shot, "◆ Fixture agent").len() == 1);
    assert!(shot.contains("Removed Fixture agent"), "{}", shot.text());
    assert_eq!(session_ids(&sandbox), [second], "the daemon cleared it");
}

/// After a crash or reboot: the TUI comes back to an agent's view whose
/// daemon went, which says so and offers Resume and Remove rather than a
/// failed attachment; Enter resumes it, and the new session's view takes
/// the lost one's place.
#[test]
fn an_agents_view_restored_after_its_daemon_went_resumes_with_enter() {
    let mut sandbox = Sandbox::with_agent();
    let project = atlas(&sandbox);
    launch(&sandbox, &project, "fixture-agent");
    let first = session_ids(&sandbox)[0].clone();
    let tty = sandbox.started(140, 40);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    let shot = tty.wait_for("◆ Fixture agent");
    tty.click(nav_rows(&shot, "◆ Fixture agent")[0]);
    tty.key(Key::Enter);
    tty.wait_until("the agent's screen", |shot| shown_right(shot, "control"));
    let state = sandbox.alpha.client.join("tui-state.toml");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !std::fs::read_to_string(&state).is_ok_and(|text| text.contains(&first)) {
        assert!(std::time::Instant::now() < deadline, "the open view is not saved");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    sandbox.crash(&tty);

    sandbox.restart_with("alpha", &[]);
    assert_eq!(sandbox.alpha.state_of(&first), "lost");
    let tty = sandbox.started(140, 40);
    let shot = tty.wait_for("[ Resume ]");
    assert!(shot.contains("[ Remove ]") && shot.contains("lost · Enter resumes it"), "{}", shot.text());
    assert!(!shot.contains("No such session") && !shot.contains("would not attach"), "{}", shot.text());
    tty.click(shot.locate("Its process ended"));
    tty.key(Key::Enter);
    let shot = tty.wait_until("the resumed agent's answer in its view", |shot| shown_right(shot, "you answered"));
    assert!(!shot.contains("[ Resume ]"), "the lost one's view closed:\n{}", shot.text());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while session_ids(&sandbox).contains(&first) {
        assert!(std::time::Instant::now() < deadline, "the lost one's row goes");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(session_ids(&sandbox).len(), 1, "one resume");
}

/// A command line whose output, `one-two`, is not in its own text.
const ECHO: &str = if cfg!(windows) { "echo one^-two\r" } else { "echo one''-two\r" };

/// Spec acceptance 5 and Empty states 1–3, with Empty states 3:
/// from no profiles, projects or roots, the empty states' rows alone lead
/// to a running shell. Add workspace… for this machine, then New project…
/// from the workspace's empty state, then New shell here from the new
/// project's, which starts in its folder and runs a command; with a shell
/// running, the project offers neither.
#[test]
fn from_nothing_to_a_running_shell_through_the_empty_states_alone() {
    let sandbox = Sandbox::empty();
    // Stops the daemon this test starts through the TUI, however it ends.
    let _started = Detached::started_by(&sandbox.alpha, None);
    let first = sandbox.alpha.work.join("first");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::write(first.join("plan.md"), "# Plan\n").unwrap();
    let first = first.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let tty = sandbox.started_empty(120, 32, &[]);

    tty.click(tty.shot().locate("Add workspace…"));
    tty.wait_for("asks nothing");
    tty.key(Key::Enter);
    connected(&tty, "local", "local");
    let shot = tty.wait_for("+ New project…");
    assert!(shot.contains("No projects"), "{}", shot.text());

    tty.click(shot.locate("+ New project…"));
    tty.wait_for("In workspace local, for every client");
    tty.type_text("first");
    tty.key(Key::Tab);
    tty.type_text(&first);
    tty.key(Key::Enter);
    tty.wait_for("Created project first in local");
    let shot = tty.wait_for("+ New shell here");
    let at = |text: &str| rows_with(&shot, text).first().map(|(at, _)| *at);
    let rows = ["◇ first", "+ New agent here", "+ New shell here", "FILES"].map(at);
    assert!(rows.iter().all(Option::is_some), "{rows:?}\n{}", shot.text());
    assert!(rows.windows(2).all(|pair| pair[0] < pair[1]), "{rows:?}\n{}", shot.text());

    tty.click(shot.locate("+ New shell here"));
    tty.wait_for("Input → shell Shell · first");
    tty.type_text(ECHO);
    tty.wait_until("the shell's output, one-two", |shot| {
        shot.lines()
            .iter()
            .any(|line| line.trim_matches(|c: char| c == '┃' || c == '│' || c.is_whitespace()) == "one-two")
    });
    let shot = tty.wait_gone("+ New shell here");
    assert!(!shot.contains("+ New agent here"), "a project with a shell offers neither:\n{}", shot.text());
    let listed = out(&sandbox.alpha.scry_ok(&["--connection", "local", "ls"], ""));
    assert!(listed.lines().any(|line| line.contains("\trunning\t")), "{listed}");
}

/// Finding (019 Phase 09): a shell started here from alpha's Shell profile
/// keeps that name on its navigator row once alpha's settings no longer
/// list the profile, reloaded by its daemon; it never reads `❯ sh`.
#[test]
fn a_shell_keeps_its_name_after_its_profile_leaves_the_settings() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(140, 40);
    row_command(&tty, "◇ atlas", "New shell here");
    tty.wait_for("Input → shell Shell · atlas");
    tty.wait_until("the shell's row", |shot| !rows_with(shot, "❯ Shell").is_empty());

    let settings = scryned::settings::to_toml(&serde_json::json!({"profileDetection": {"enabled": false}}));
    std::fs::write(&sandbox.alpha.paths.settings, settings).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while out(&sandbox.alpha.scry_ok(&["profiles"], "")).contains("shell") {
        assert!(std::time::Instant::now() < deadline, "alpha never reloaded its settings");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    // With no shell profile left, New shell here says how to add one: the
    // client has the change.
    row_command(&tty, "◇ atlas", "New shell here");
    tty.wait_for("Add a shell profile");
    tty.key(Key::Esc);
    let shot = tty.wait_gone("Add a shell profile");
    assert_eq!(rows_with(&shot, "❯ Shell").len(), 1, "it keeps its name:\n{}", shot.text());
    assert!(rows_with(&shot, "❯ sh").is_empty(), "never its program's name:\n{}", shot.text());
}
