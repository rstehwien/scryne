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
        assert!(row.starts_with("   ") && !row.starts_with("    "), "one step under the label: {row:?}");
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
    assert!(shot.contains("A workspace is a scryned daemon on"), "{}", shot.text());
    assert!(!shot.contains("Connect to this machine"), "no daemon answers:\n{}", shot.text());
    tty.click(shot.locate("Add workspace…"));
    tty.wait_for("asks nothing");
    tty.key(Key::Enter);
    connected(&tty, "local", "local");
    let profiles = sandbox.alpha.profiles();
    assert!(profiles.contains("\"local\"") && profiles.contains("\"current\": \"local\""), "{profiles}");
    assert!(sandbox.alpha.descriptor().url.starts_with("wss://"), "alpha's daemon runs");
}

/// Spec acceptance 3's other half: Connect to this machine appears once a
/// daemon here answers, and connects without asking.
#[test]
fn connect_to_this_machine_once_a_daemon_answers() {
    let sandbox = Sandbox::empty();
    let tty = sandbox.started_empty(120, 32, &[]);
    assert!(!tty.shot().contains("Connect to this machine"));
    let _alpha = ChildDaemon::serve(&sandbox.alpha);
    let shot = tty.wait_for("Connect to this machine");
    tty.click(shot.locate("Connect to this machine"));
    connected(&tty, "local", "local");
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
    assert!(shot.contains("Host key verification failed") && shot.contains("route-test"), "{}", shot.text());
    assert_eq!(logins(&server), [true, false], "{:?}", server.calls());

    tty.key(Key::Enter);
    tty.wait_for("continue connecting");
    tty.type_text("yes");
    tty.key(Key::Enter);
    connected(&tty, "route-test", "ssh");
    assert_eq!(logins(&server), [true, false, true, false], "{:?}", server.calls());
    assert!(sandbox.alpha.profiles().contains("\"route-test\""), "{}", sandbox.alpha.profiles());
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
