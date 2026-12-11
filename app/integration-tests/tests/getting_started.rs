//! Spec 022's first start end to end: the built `scry tui` in a terminal
//! session of the sandbox's host daemon. A daemon's terminal answers Device
//! Attributes but no keyboard query, so `SCRY_TEST_KEYBOARD=present` plays a
//! terminal with the kitty keyboard protocol, and `SCRY_TEST_TERMINAL_LOG`
//! keeps the keyboard flags `scry tui` pushes and pops, which the daemon's
//! terminal does not. The harness marks the daemon's terminal program,
//! `scryne`, as told about the keyboard; the notice's own test clears it.

use std::path::Path;

use scryne_integration_tests::{Key, Sandbox, Tty};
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
    let notice = "Keys this terminal cannot send: Ctrl+Shift+P (Command palette: F1 or Ctrl+P)";
    // Whether the first screen shows the notice. It is raised before the
    // first frame, so a screen drawn without it never shows it.
    let shows = |env: &[(&str, &str)], expected: bool| {
        let tty = sandbox.started_with(160, 32, "unicode", env);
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
