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
