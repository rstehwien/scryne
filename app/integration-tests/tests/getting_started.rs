//! Spec 022's first start end to end: the built `scry tui` in a terminal
//! session of the sandbox's host daemon. A daemon's terminal answers Device
//! Attributes but no keyboard query, so `SCRY_TEST_KEYBOARD=present` plays a
//! terminal with the kitty keyboard protocol, and `SCRY_TEST_TERMINAL_LOG`
//! keeps the keyboard flags `scry tui` pushes and pops, which the daemon's
//! terminal does not.

use std::path::Path;

use scryne_integration_tests::{Key, Sandbox};
use scryne_protocol::screen::ScreenName;

/// Runs `scry tui` with `env` until its first screen, quits it, and
/// returns what it logged at `log`: nothing when no file was written.
fn logged_by_a_run(sandbox: &Sandbox, log: &Path, env: &[(&str, &str)]) -> String {
    let path = log.to_str().unwrap();
    let mut all = vec![("SCRY_TEST_TERMINAL_LOG", path)];
    all.extend_from_slice(env);
    let tty = sandbox.started_with(120, 32, "unicode", &all);
    tty.key(Key::Ctrl('q'));
    tty.wait_until("the shell's own screen", |shot| shot.screen.active == ScreenName::Primary);
    drop(tty);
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
