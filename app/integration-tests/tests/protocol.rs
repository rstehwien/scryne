//! Spec 021's protocol 0.3 end to end: a daemon that claims another
//! protocol version (`SCRYNED_TEST_PROTOCOL_VERSION`) is refused with both
//! versions by `scry` and on its workspace's band in `scry tui`, while every
//! other workspace, the local configuration and drafts stay usable. Every
//! daemon here is a test's own.

use scryne_integration_tests::{ChildDaemon, Key, Sandbox, World, err};
use scryne_protocol::types::VERSION;

/// What `scry` says, given a daemon speaking 0.4 and this client 0.3.
fn names_both_versions(said: &str) {
    let expected = format!(
        "this scry speaks protocol {VERSION} and the daemon protocol 0.4: install a scry and scryned that speak the \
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
    world.env.push(("SCRYNED_TEST_PROTOCOL_VERSION".into(), "0.4".into()));
    let _daemon = ChildDaemon::serve(&world);
    let local = world.scry(&["login"], &format!("{}\n", world.mint()));
    assert!(!local.status.success());
    names_both_versions(&err(&local));

    let descriptor = world.descriptor();
    assert_eq!((descriptor.version.major, descriptor.version.minor), (0, 4));
    let pin = serde_json::to_value(descriptor.spki_sha256).unwrap();
    let workspace = serde_json::to_value(&descriptor.workspace_id).unwrap();
    let pin = format!("sha256:{}", pin.as_str().unwrap());
    let login =
        ["login", "remote", "--url", &descriptor.url, "--workspace", workspace.as_str().unwrap(), "--pin", &pin];
    let pinned = world.scry(&login, &format!("{}\n", world.mint()));
    assert!(!pinned.status.success());
    names_both_versions(&err(&pinned));
}

/// Exact version 2 for `scry tui`: beta's daemon speaks 0.4, and beta's
/// band says so with both versions, while alpha's project opens and a
/// draft edits.
#[test]
fn a_mismatched_workspace_shows_both_versions_on_its_band_while_another_works() {
    let sandbox = Sandbox::with_beta_speaking("0.4");
    let tty = sandbox.tui(120, 32, &["--glyphs", "unicode"]);
    tty.wait_for("atlas");
    let shot = tty.wait_for("the daemon protocol 0.4");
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
    tty.wait_for("the daemon protocol 0.4");
}
