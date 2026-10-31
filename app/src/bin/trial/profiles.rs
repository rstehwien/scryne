//! Sessions started from launch profiles: a program that replaces the shell,
//! a command typed into the shell once it is quiet, and the profile's
//! Shift+Enter.

use std::{
    os::unix::fs::PermissionsExt as _,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use gpui_kit::component::dock::DockPlacement;
use scryne::{config::ProfileKind, sessions::launch};
use serde_json::json;

use crate::harness::*;

pub fn profiles(t: &mut Trial) -> anyhow::Result<()> {
    let dir = t.out.join("profiles");
    std::fs::create_dir_all(&dir)?;
    let script = dir.join("hello.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\nprintf 'hello id=%s protocol=%s term=%s version=%s\\n' \
         \"$SCRYNE_SESSION_ID\" \"$SCRYNE_PROTOCOL\" \"$TERM_PROGRAM\" \"$TERM_PROGRAM_VERSION\"\nread answer\n",
    )?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    // `{cwd}` is quoted when substituted, which this directory needs.
    let spaced = dir.join("dir with space");
    std::fs::create_dir_all(&spaced)?;

    let text = json!({
        "profiles": {
            "hello": { "program": script },
            "typed": {
                "command": "printf 'typed %s %s\\n' {session} {cwd}",
                "shell": ["bash", "--norc", "--noprofile"],
                "shift_enter": "from-profile\r",
            },
        },
    })
    .to_string();
    let settings = scryne::config::parse(&text, &dir.join("settings.jsonc"), &|_: &str| None)?;
    let profile = |name: &str| settings.profiles.get(name).with_context(|| format!("profile {name}"));

    // A Program-kind profile whose program replaces the shell.
    let hello = profile("hello")?;
    let spec = launch::spec_for("hello", hello, t.root.clone());
    let id = spec.session_id.to_string();
    let (key, _) = t.new_terminal(spec, DockPlacement::Bottom)?;
    let s = t.terminal_session(&key)?;
    let want = format!("hello id={id} protocol=1 term=scryne version={}", env!("CARGO_PKG_VERSION"));
    let w = want.clone();
    let seen = t.wait_text(&s, Duration::from_secs(5), move |x| x.lines().any(|l| l.trim() == w));
    let screen = t.screen(&s);
    t.check(
        "profile.program-output",
        "profiles",
        "A Program-kind profile (`program`, no shell) starts its program in a new session, which prints the session's SCRYNE_SESSION_ID, SCRYNE_PROTOCOL, TERM_PROGRAM and TERM_PROGRAM_VERSION",
        Some(hello.kind() == ProfileKind::Program && seen.is_some()),
        json!({"kind": format!("{:?}", hello.kind()), "output_ms": ms_opt(seen), "want": want,
               "screen": screen.lines().filter(|l| !l.trim().is_empty()).collect::<Vec<_>>()}),
    );
    crate::workspace::close_terminal(t, &key)?;

    // A command typed into the shell once it has printed its prompt and been
    // quiet for a second, with `{session}` and `{cwd}` filled and quoted.
    let typed = profile("typed")?;
    let mut spec = launch::spec_for("typed", typed, spaced.clone());
    spec.env = vec![("HISTFILE".into(), "/dev/null".into()), ("PS1".into(), "$ ".into())];
    let id = spec.session_id.to_string();
    let command = spec.command.clone();
    let started = Instant::now();
    let (key, _) = t.new_terminal(spec, DockPlacement::Bottom)?;
    let s = t.terminal_session(&key)?;
    let prompt = t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end() == "$");
    let prompt_ms = prompt.map(|_| ms(started.elapsed()));
    let want = format!("typed {id} {}", spaced.display());
    let w = want.clone();
    let seen = t.wait_text(&s, Duration::from_secs(8), move |x| x.lines().any(|l| l.trim() == w));
    let typed_ms = seen.map(|_| ms(started.elapsed()));
    // The line is typed a quiet second after the prompt (less the polling
    // granularity of these waits).
    // The 5 s cap runs on real time from launch, so a line typed by the cap
    // rather than the quiet second shows at 5 s or later. (The trial's
    // simulated clock fires the 1 s timer late, at about 3 s real.)
    let after_quiet = matches!((prompt_ms, typed_ms), (Some(p), Some(o)) if o - p >= 900.0 && o < 5000.0);
    let shot = t.shot("profile-command-typed");
    let screen = t.screen(&s);
    let tail: Vec<&str> = screen.lines().filter(|l| !l.trim().is_empty()).rev().take(4).collect();
    t.check_shot(
        "profile.command-typed",
        "profiles",
        "A Program-kind profile's `command` is typed into its shell after the prompt and a quiet second (before the 5 s cap), with {session} and a {cwd} containing a space filled in and quoted",
        Some(typed.kind() == ProfileKind::Program && after_quiet),
        json!({"command": command, "want": want, "prompt_after_launch_ms": prompt_ms,
               "output_after_launch_ms": typed_ms, "screen_tail": tail}),
        shot,
    );

    // The profile's Shift+Enter, from a focused terminal panel.
    t.focus_key(&key);
    t.write(&s, "printf 'READ''Y\\n'; read -r line; printf 'got[%s]\\n' \"$line\"\n");
    // Once READY shows, `read` is the one reading the terminal, not readline.
    t.wait_text(&s, Duration::from_secs(5), |x| x.lines().any(|l| l.trim() == "READY"));
    t.settle(100);
    t.key("shift-enter")?;
    let got = t.wait_text(&s, Duration::from_secs(5), |x| x.lines().any(|l| l.trim() == "got[from-profile]"));
    let screen = t.screen(&s);
    let tail: Vec<&str> = screen.lines().filter(|l| !l.trim().is_empty()).rev().take(3).collect();
    t.check(
        "profile.shift-enter",
        "profiles",
        "Shift+Enter in a focused terminal sends its profile's `shift_enter` (here `from-profile` CR, which `read` receives as a line)",
        Some(got.is_some()),
        json!({"output_ms": ms_opt(got), "screen_tail": tail}),
    );
    crate::workspace::close_terminal(t, &key)
}
