//! Spec 022's first start end to end: the built `scry tui` in a terminal
//! session of the sandbox's host daemon. A daemon's terminal answers Device
//! Attributes but no keyboard query, so `SCRY_TEST_KEYBOARD=present` plays a
//! terminal with the kitty keyboard protocol, and `SCRY_TEST_TERMINAL_LOG`
//! keeps the keyboard flags `scry tui` pushes and pops, which the daemon's
//! terminal does not. The harness marks the daemon's terminal program,
//! `scryne`, as told about the keyboard; the notice's own test clears it.

use std::path::Path;
use std::time::{Duration, Instant};

use scryne_integration_tests::{Detached, Key, Sandbox, Shot, Tty, World, code, err, out};
use scryne_protocol::screen::ScreenName;

/// Quits `scry tui` and waits for the shell's own screen.
fn quit(tty: &Tty) {
    tty.key(Key::Ctrl('q'));
    tty.wait_until("the shell's own screen", |shot| shot.screen.active == ScreenName::Primary);
}

/// Runs `scry tui` with `env` until its first screen, quits it, and
/// returns what it logged at `log`: nothing when no file was written.
fn logged_by_a_run(sandbox: &Sandbox, log: &Path, env: &[(&str, &str)]) -> String {
    let path = log.to_str().unwrap();
    let mut all = vec![("SCRY_TEST_TERMINAL_LOG", path)];
    all.extend_from_slice(env);
    let tty = sandbox.started_with(120, 32, "unicode", &all);
    quit(&tty);
    std::fs::read_to_string(log).unwrap_or_default()
}

/// Spec acceptance 3: with the protocol, the push and its pop at quit
/// carry `DISAMBIGUATE_ESCAPE_CODES` and `REPORT_ALTERNATE_KEYS` (1 + 4).
/// Without it (the daemon's terminal answers Device Attributes alone), or
/// with `[keyboard] disambiguate = false`, nothing is pushed. Windows asks
/// nothing and pushes nothing (022 questions 03, 2).
#[test]
fn the_keyboard_flags_are_pushed_only_with_the_protocol_and_the_setting() {
    let sandbox = Sandbox::new();
    let logs = sandbox.alpha.root.join("terminal-logs");
    std::fs::create_dir_all(&logs).unwrap();
    let present = [("SCRY_TEST_KEYBOARD", "present")];

    let pushed = logged_by_a_run(&sandbox, &logs.join("present.log"), &present);
    let expected = if cfg!(windows) { "" } else { "\x1b[>5u\x1b[<1u" };
    assert_eq!(pushed, expected, "the push, then its pop at quit");

    let missing = logged_by_a_run(&sandbox, &logs.join("missing.log"), &[]);
    assert_eq!(missing, "", "no protocol, no flags");

    sandbox.append_setting("[keyboard]\ndisambiguate = false");
    let off = logged_by_a_run(&sandbox, &logs.join("off.log"), &present);
    assert_eq!(off, "", "the setting turns both flags off");
}

/// Spec acceptance 3 and Terminal checks 2: a terminal without the keyboard
/// protocol, the daemon's (`TERM_PROGRAM=scryne`), gets the keyboard notice
/// at its first start with a fresh client state, and not at the next;
/// another terminal program gets it again. Windows asks nothing and shows
/// none (022 questions 03, 2).
#[test]
fn the_keyboard_notice_shows_once_per_terminal_program() {
    let sandbox = Sandbox::new();
    sandbox.alpha.fresh_client_state();
    // Whole at 120 columns (022 questions 03, 9).
    let notice = "This terminal cannot send Ctrl+Shift+P/Z/F or Shift+Enter · see About";
    // Whether the first screen shows the notice. It is raised before the
    // first frame, so a screen drawn without it never shows it.
    let shows = |env: &[(&str, &str)], expected: bool| {
        let tty = sandbox.started_with(120, 32, "unicode", env);
        if expected {
            tty.wait_for(notice);
        }
        let shown = tty.shot().contains(notice);
        quit(&tty);
        shown
    };
    let state = || std::fs::read_to_string(sandbox.alpha.client.join("tui-state.toml")).unwrap_or_default();
    let unix = cfg!(unix);

    assert_eq!(shows(&[], unix), unix, "the first start");
    assert_eq!(state().contains("told_terminals = [\"scryne\"]"), unix, "{}", state());
    assert!(!shows(&[], false), "not at the next start");
    assert_eq!(shows(&[("TERM_PROGRAM", "another-terminal")], unix), unix, "another terminal program");
    assert_eq!(state().contains("another-terminal"), unix, "{}", state());
}

/// Spec acceptance 3 and Terminal checks 5: `scry tui` with no glyph set
/// chosen asks, beside the glyph samples, whether a picture shows; Does not
/// show writes `inline-graphics = false` to `tui.toml`. The next start
/// draws no picture: Help › Glyph check asks only for the glyph set, and
/// About says images are off and turns them on again. The daemon's
/// terminal has no graphics protocol, so the picture is in half blocks,
/// drawn only with truecolor, as Preview's are.
#[test]
fn the_image_checks_no_turns_images_off_until_about_turns_them_on() {
    let sandbox = Sandbox::new();
    let settings = sandbox.alpha.client.join("tui.toml");
    let question = "Does a picture show at the left?";
    let truecolor = [("COLORTERM", "truecolor")];
    let first = sandbox.tui_with(120, 32, &[], &truecolor);
    let shot = first.wait_for(question);
    assert!(shot.contains("› Shows") && shot.contains("▀▀▀▀▀▀▀▀▀▀"), "the picture, Shows chosen: {}", shot.text());
    first.key(Key::Right);
    first.wait_for("› Does not show");
    first.key(Key::Enter);
    let shot = first.wait_gone("Glyph check");
    assert!(shot.contains("Inline images off"), "{}", shot.text());
    let text = std::fs::read_to_string(&settings).expect("the answers are recorded");
    assert!(text.contains("glyphs = \"nerd\"") && text.contains("[documents]\ninline-graphics = false"), "{text}");
    quit(&first);

    let again = sandbox.started_with(120, 32, "unicode", &truecolor);
    again.keys(&[Key::Ctrl('k'), Key::Char('?'), Key::Char('g')]);
    let shot = again.wait_for("Esc cancels");
    assert!(!shot.contains(question) && !shot.contains("▀"), "no picture: {}", shot.text());
    again.key(Key::Esc);
    again.wait_gone("Glyph check");
    again.keys(&[Key::Ctrl('k'), Key::Char('?'), Key::Char('a')]);
    let shot = again.wait_for("Images: off");
    assert!(shot.contains("Turn on images"), "{}", shot.text());
    again.key(Key::Char('t'));
    again.wait_for("the next start detects the terminal's graphics again");
    let text = std::fs::read_to_string(&settings).unwrap();
    assert!(text.contains("inline-graphics = true"), "{text}");
    quit(&again);
}

/// What the status line says when `scry tui` started the local daemon.
const STARTED: &str = "Started scryned on this machine";

/// The navigator's band of `name`: right of the caret's column, left of
/// the divider, its trailing blanks trimmed; empty when it is not shown.
fn band(shot: &Shot, name: &str) -> String {
    let line = shot.lines().into_iter().find(|line| line.contains(&format!("▣ {name}"))).unwrap_or_default();
    let inside: String = line.chars().skip(1).take_while(|c| !('│'..='\u{257f}').contains(c)).collect();
    inside.trim_end().to_string()
}

/// Whether a daemon answers at `world`'s descriptor.
fn answers(world: &World) -> bool {
    scryned::daemon::answering(&world.paths).is_some()
}

/// Spec acceptance 3 and Starting the daemon 3 (022 questions 03, 3):
/// with both workspaces' daemons stopped, `scry tui` starts alpha's, the
/// local route's, says so and connects; beta's, a WSS route's, stays
/// stopped. `scry daemon stop` with the TUI open then stops alpha for
/// good: the backoff's retries do not start it, and Reconnect does.
#[test]
fn scry_tui_starts_the_local_daemon_but_no_retry_and_never_a_remote_one() {
    let mut sandbox = Sandbox::new();
    sandbox.stop_daemon("alpha");
    sandbox.stop_daemon("beta");
    // Stops the daemon `scry tui` starts, however the test ends.
    let _started = Detached::started_by(&sandbox.alpha, None);
    let scryned = scryne_integration_tests::scryned().to_string_lossy().into_owned();
    let tty = sandbox.tui_with(120, 32, &["--glyphs", "unicode"], &[("SCRYNED_BIN", &scryned)]);
    let shot = tty.wait_until("alpha connected with its projects", |shot| {
        band(shot, "alpha").ends_with("local ●") && shot.contains("atlas")
    });
    assert!(shot.contains(STARTED), "the status line says so:\n{}", shot.text());
    assert!(answers(&sandbox.alpha), "alpha's daemon runs");
    assert!(!answers(&sandbox.beta), "beta's daemon stays stopped");
    assert!(!band(&shot, "beta").ends_with('●'), "{}", shot.text());
    tty.key(Key::Esc);
    tty.wait_gone(STARTED);

    assert!(sandbox.alpha.stop(), "scry daemon stop");
    // A retry after the backoff reads the descriptor and starts nothing.
    tty.wait_for("no local daemon is running");
    let watched = Instant::now() + Duration::from_secs(4);
    while Instant::now() < watched {
        assert!(!answers(&sandbox.alpha), "a retry started alpha's daemon:\n{}", tty.shot().text());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(!tty.shot().contains(STARTED));

    // Reconnect all workspaces: alpha's starts again, beta's does not.
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('c')]);
    let shot = tty
        .wait_until("alpha connected again", |shot| band(shot, "alpha").ends_with("local ●") && shot.contains(STARTED));
    assert!(answers(&sandbox.alpha) && !answers(&sandbox.beta), "{}", shot.text());
    quit(&tty);
}

/// Spec acceptance 3 and Starting the daemon 4: `scry` with no command on
/// a terminal opens the TUI; with piped streams it prints the help and
/// exits 2; `scry help` prints it and exits 0.
#[test]
fn scry_alone_opens_the_tui_on_a_terminal_and_otherwise_prints_the_help() {
    let sandbox = Sandbox::new();
    // No first-start glyph check over the navigator.
    sandbox.append_setting("glyphs = \"unicode\"");
    let tty = sandbox.scry_in_tty(120, 32, &[], &[]);
    tty.wait_until("the navigator with both workspaces", |shot| {
        ["atlas", "notes", "beacon"].iter().all(|name| shot.contains(name))
    });
    quit(&tty);

    let piped = sandbox.alpha.scry(&[], "");
    assert_eq!(code(&piped), 2, "{}", err(&piped));
    assert!(err(&piped).contains("Usage: scry [OPTIONS] [COMMAND]") && out(&piped).is_empty(), "{}", err(&piped));
    let help = sandbox.alpha.scry(&["help"], "");
    assert_eq!(code(&help), 0, "{}", err(&help));
    assert!(out(&help).contains("Usage: scry [OPTIONS] [COMMAND]"), "{}", out(&help));
}

/// 022 Phase 13, from walkthrough 17.4: on a first start that starts the
/// local daemon, the started line waits behind the Glyph check. Answered
/// Does not show, the image check's own line shows, and the started line
/// at the next key, never lost behind it.
#[test]
fn the_started_line_waits_behind_the_image_checks_answer() {
    let mut sandbox = Sandbox::new();
    sandbox.stop_daemon("alpha");
    sandbox.alpha.fresh_client_state();
    let _started = Detached::started_by(&sandbox.alpha, None);
    let scryned = scryne_integration_tests::scryned().to_string_lossy().into_owned();
    let env = [("SCRYNED_BIN", scryned.as_str()), ("COLORTERM", "truecolor")];
    let tty = sandbox.tui_with(120, 32, &[], &env);
    tty.wait_for("Does a picture show at the left?");
    let deadline = Instant::now() + Duration::from_secs(20);
    while !answers(&sandbox.alpha) {
        assert!(Instant::now() < deadline, "alpha's daemon never started:\n{}", tty.shot().text());
        std::thread::sleep(Duration::from_millis(50));
    }
    // The worker says it started the daemon once it answers.
    std::thread::sleep(Duration::from_millis(500));
    tty.key(Key::Right);
    tty.wait_for("› Does not show");
    tty.key(Key::Enter);
    let shot = tty.wait_gone("Glyph check");
    assert!(shot.contains("Inline images off"), "{}", shot.text());
    // On Linux and macOS the keyboard notice showed first; it is gone now.
    tty.key(Key::Down);
    tty.wait_for(STARTED);
    quit(&tty);
}

/// 022 Phase 13, from walkthrough 17.7 step 8: with a shell's tab open and
/// alpha's daemon stopped under it, Reconnect starts alpha and the status
/// line says so; the tab's attachment to the lost session failing does not
/// take the started line's place.
#[test]
fn reconnect_says_it_started_the_daemon_over_a_lost_sessions_tab() {
    let mut sandbox = Sandbox::new();
    let scryned = scryne_integration_tests::scryned().to_string_lossy().into_owned();
    let tty = sandbox.started_with(120, 32, "unicode", &[("SCRYNED_BIN", &scryned)]);
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('t')]);
    tty.wait_for("Input → shell Shell · atlas");
    tty.wait_for("control free");

    sandbox.stop_daemon("alpha");
    // Stops the daemon Reconnect starts, however the test ends.
    let _started = Detached::started_by(&sandbox.alpha, None);
    tty.wait_for("no local daemon is running");
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('c')]);
    tty.wait_until("alpha connected again", |shot| band(shot, "alpha").ends_with("local ●"));
    // The tab attaches again, to a session the new daemon does not run.
    std::thread::sleep(Duration::from_secs(2));
    let shot = tty.shot();
    assert!(shot.contains(STARTED), "the started line:\n{}", shot.text());
    quit(&tty);
}
