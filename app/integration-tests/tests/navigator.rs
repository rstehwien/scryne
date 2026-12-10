//! Spec 018's navigator end to end: the built `scry tui` in a terminal
//! session of the sandbox's host daemon, against its temporary workspaces.

use scryne_integration_tests::{Key, Sandbox, Shot, out};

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
