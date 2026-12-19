//! Spec 021's exact protocol version end to end: a daemon that claims another
//! protocol version (`SCRYNED_TEST_PROTOCOL_VERSION`) is refused with both
//! versions by `scry` and on its workspace's band in `scry tui`, while every
//! other workspace, the local configuration and drafts stay usable; and
//! Show in file manager and Open in default app asked of a workspace's own
//! daemon (`host.open`), whose opener seam (`SCRYNED_TEST_OPENER`) records
//! them and opens nothing; and Edit workspace settings… on beta, whose
//! saves go through `daemon.saveSettings` and whose errors show with their
//! line and column. Every daemon here is a test's own, its settings file in
//! the test's temporary world.

use scryne_integration_tests::{ChildDaemon, Key, Sandbox, Shot, Tty, World, err};
use scryne_protocol::types::VERSION;

/// What `scry` says, given a daemon speaking 0.5 and this client 0.4.
fn names_both_versions(said: &str) {
    let expected = format!(
        "this scry speaks protocol {VERSION} and the daemon protocol 0.5: install a scry and scryned that speak the \
         same protocol version"
    );
    assert!(said.contains(&expected), "{said}");
}

/// Exact version 2 for `scry`: the local route reads the version in the
/// daemon's descriptor, and a pinned WSS route has initialize refused with
/// `-32002`; both print both versions and what to install.
#[test]
fn a_cli_command_against_a_daemon_of_another_version_prints_both_versions() {
    let mut world = World::new();
    world.env.push(("SCRYNED_TEST_PROTOCOL_VERSION".into(), "0.5".into()));
    let _daemon = ChildDaemon::serve(&world);
    let local = world.scry(&["login"], &format!("{}\n", world.mint()));
    assert!(!local.status.success());
    names_both_versions(&err(&local));

    let descriptor = world.descriptor();
    assert_eq!((descriptor.version.major, descriptor.version.minor), (0, 5));
    let pin = serde_json::to_value(descriptor.spki_sha256).unwrap();
    let workspace = serde_json::to_value(&descriptor.workspace_id).unwrap();
    let pin = format!("sha256:{}", pin.as_str().unwrap());
    let login =
        ["login", "remote", "--url", &descriptor.url, "--workspace", workspace.as_str().unwrap(), "--pin", &pin];
    let pinned = world.scry(&login, &format!("{}\n", world.mint()));
    assert!(!pinned.status.success());
    names_both_versions(&err(&pinned));
}

/// Exact version 2 for `scry tui`: beta's daemon speaks 0.5, and beta's
/// band says so with both versions, while alpha's project opens and a
/// draft edits.
#[test]
fn a_mismatched_workspace_shows_both_versions_on_its_band_while_another_works() {
    let sandbox = Sandbox::with_beta_speaking("0.5");
    let tty = sandbox.tui(120, 32, &["--glyphs", "unicode"]);
    tty.wait_for("atlas");
    let shot = tty.wait_for("the daemon protocol 0.5");
    // The navigator's column of the rows under beta's band, up to the
    // line that ends its note.
    let lines = shot.lines();
    let band = lines.iter().position(|line| line.contains("▣ beta")).expect("beta's band");
    let note: Vec<&str> = lines[band + 1..]
        .iter()
        .map(|line| line.split(['┃', '│', '┠']).next().unwrap_or_default().trim())
        .take_while(|line| *line != "Projects not yet known")
        .collect();
    names_both_versions(&note.join(" "));

    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    tty.wait_for("A fixture repository for the Scry TUI");
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    tty.wait_for(" 1 # Atlas");
    tty.type_text("Edited beside a mismatch. ");
    tty.wait_for("Edited beside a mismatch. ");
    sandbox.wait_for_draft("Edited beside a mismatch. ");
    tty.wait_for("the daemon protocol 0.5");
}

/// `path` as a daemon's opener seam records it: without Windows' `\\?\`.
fn native(path: &std::path::Path) -> String {
    scryned::names::display(path)
}

/// Host open (spec 021): Show in file manager on beta's README.md reaches
/// beta's daemon, whose opener seam records it, and alpha's opens nothing;
/// Open in default app on a program asks first, and Enter opens it on beta.
#[test]
fn show_in_file_manager_on_beta_reaches_betas_opener_and_open_on_a_program_asks_first() {
    let sandbox = Sandbox::new();
    let beacon = sandbox.beta.work.join("beacon");
    let program = if cfg!(windows) { "build.bat" } else { "build.sh" };
    std::fs::write(beacon.join(program), "echo built\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(beacon.join(program), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("beacon"));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('m')]);
    tty.wait_for("Showed README.md in the file manager");
    let shown = serde_json::json!({"mode": "show", "path": native(&beacon.join("README.md"))});
    assert_eq!(sandbox.beta.opened(), std::slice::from_ref(&shown));
    assert_eq!(sandbox.alpha.opened(), Vec::<serde_json::Value>::new(), "alpha's daemon opened nothing");

    tty.click(tty.wait_for(program).locate(program));
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('a')]);
    tty.wait_for("opening it may run it. Enter opens it");
    assert_eq!(sandbox.beta.opened(), std::slice::from_ref(&shown), "nothing opened before the answer");
    tty.key(Key::Enter);
    tty.wait_for(&format!("Opened {program}"));
    let opened = serde_json::json!({"mode": "default", "path": native(&beacon.join(program))});
    assert_eq!(sandbox.beta.opened(), [shown, opened]);
}

/// The navigator's column of the rows under `workspace`'s band, up to its
/// project `project`, joined: the band's note.
fn band_note(shot: &Shot, workspace: &str, project: &str) -> String {
    let lines = shot.lines();
    let band = lines.iter().position(|line| line.contains(&format!("▣ {workspace}"))).expect("the band");
    lines[band + 1..]
        .iter()
        .map(|line| line.split(['┃', '│', '┠']).next().unwrap_or_default().trim().to_string())
        .take_while(|line| !line.contains(project))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Edit workspace settings… from beta's band: its daemon's settings file in
/// Source, the cursor at its start.
fn edit_betas_settings(sandbox: &Sandbox) -> Tty {
    let tty = sandbox.started(140, 32);
    let before = tty.shot();
    tty.right_click(before.locate("▣ beta"));
    tty.click(tty.menu_entry(&before, "Edit workspace settings…"));
    let shot = tty.wait_for("[profiles.shell]");
    // Cut where it does not fit, it ends in `…` (017 Phase 18).
    assert!(shot.contains("Following file · beta's daemo"), "beta's settings file:\n{}", shot.text());
    tty
}

/// Types `lines`, each ended by Enter.
fn type_lines(tty: &Tty, lines: &[&str]) {
    for line in lines {
        tty.type_text(line);
        tty.key(Key::Enter);
    }
}

/// Spec Settings file 6 and acceptance 2: Edit workspace settings… on beta
/// opens beta's daemon's settings file; a new agent profile typed into it
/// and saved is written by beta's daemon, which applies it, and New agent
/// here in beacon lists it.
#[test]
fn edit_workspace_settings_on_beta_saves_a_profile_that_new_agent_then_lists() {
    let sandbox = Sandbox::new();
    let tty = edit_betas_settings(&sandbox);
    type_lines(
        &tty,
        &[
            "[profiles.helper]",
            "name = \"Helper agent\"",
            "kind = \"program\"",
            "program = [\"helper\"]",
            "agent = true",
            "",
        ],
    );
    tty.wait_for("Editing draft");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Saved settings.toml");
    let written = std::fs::read_to_string(&sandbox.beta.paths.settings).unwrap();
    assert!(written.starts_with("[profiles.helper]\nname = \"Helper agent\""), "{written}");
    assert!(written.contains("[profiles.shell]"), "the rest is kept: {written}");

    let before = tty.shot();
    tty.right_click(before.locate("beacon"));
    tty.click(tty.menu_entry(&before, "New agent here"));
    let shot = tty.wait_for("Helper agent");
    assert!(shot.contains("› beacon"), "the picker is beacon's:\n{}", shot.text());
}

/// Spec Settings file 5 and 6, acceptance 2: an invalid save to beta's
/// settings file keeps the draft and shows the daemon's reason with its
/// line and column; the file on disk is unchanged.
#[test]
fn an_invalid_save_of_betas_settings_keeps_the_draft_and_shows_line_and_column() {
    let sandbox = Sandbox::new();
    let before = std::fs::read_to_string(&sandbox.beta.paths.settings).unwrap();
    let tty = edit_betas_settings(&sandbox);
    type_lines(&tty, &["= broken"]);
    tty.key(Key::Ctrl('s'));
    let shot = tty.wait_for("not saved: line 1, column 1");
    assert!(shot.contains("= broken") && shot.contains("Editing draft"), "the draft is kept:\n{}", shot.text());
    assert_eq!(std::fs::read_to_string(&sandbox.beta.paths.settings).unwrap(), before, "nothing was written");
    sandbox.wait_for_draft("= broken");
}

/// Spec Settings file 3, acceptance 2: an invalid settings file written
/// outside `scry tui` shows its error, with line and column, on beta's band
/// within five seconds; a valid one clears it.
#[test]
fn an_invalid_settings_file_written_outside_shows_its_error_on_betas_band() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(140, 32);
    let valid = std::fs::read_to_string(&sandbox.beta.paths.settings).unwrap();
    let written = std::time::Instant::now();
    std::fs::write(&sandbox.beta.paths.settings, format!("{valid}\n[profiles\n")).unwrap();
    let shot = tty.wait_until("beta's band to show the settings error", |shot| {
        band_note(shot, "beta", "beacon").contains("Settings not applied: line")
    });
    assert!(written.elapsed() < std::time::Duration::from_secs(5), "shown after {:?}", written.elapsed());
    let note = band_note(&shot, "beta", "beacon");
    let line = valid.lines().count() + 2;
    assert!(note.contains(&format!("Settings not applied: line {line}, column ")), "{note}");
    assert!(band_note(&shot, "alpha", "atlas").is_empty(), "alpha's band says nothing");

    std::fs::write(&sandbox.beta.paths.settings, valid).unwrap();
    tty.wait_until("beta's band to clear", |shot| band_note(shot, "beta", "beacon").is_empty());
}
