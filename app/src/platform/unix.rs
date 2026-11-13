//! Linux and macOS.

use std::path::PathBuf;

use alacritty_terminal::tty;
use gpui_kit::App;

/// The user's login shell: `$SHELL`, else `/bin/sh`.
pub fn login_shell() -> String {
    std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into())
}

/// This machine's name, which tells a session's own directory reports from
/// a remote shell's. Read once.
pub fn hostname() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let read = std::fs::read_to_string("/proc/sys/kernel/hostname").ok();
        let ran = || {
            let output = std::process::Command::new("hostname").output().ok()?;
            String::from_utf8(output.stdout).ok()
        };
        read.or_else(ran)
            .or_else(|| std::env::var("HOSTNAME").ok())
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "localhost".into())
    })
}

/// How the first run asks the login shell which agents are installed: an
/// interactive login shell, so that PATH is what the owner's terminals see,
/// even when Scryne was started from a desktop launcher.
pub const PROBE_ARGS: [&str; 3] = ["-l", "-i", "-c"];

/// Whether the login shell takes `-l` for a login shell. (All Unix shells
/// Scryne meets do; `ConPTY`'s PowerShell does not.)
pub const LOGIN_FLAG: bool = true;

/// PTY options for `shell` in `cwd` with `env`.
pub fn pty_options(
    shell: tty::Shell,
    working_directory: Option<PathBuf>,
    env: impl IntoIterator<Item = (String, String)>,
) -> tty::Options {
    tty::Options { shell: Some(shell), working_directory, drain_on_exit: true, env: env.into_iter().collect() }
}

/// The child's process id.
pub fn child_pid(pty: &tty::Pty) -> Option<u32> {
    Some(pty.child().id())
}

/// A path from raw bytes, such as `git status -z` output: Unix paths need
/// not be UTF-8.
pub fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt as _;
    PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
}

/// SIGTERM, SIGINT and SIGHUP run `quit` (which saves the layout and quits
/// without the unsaved-documents prompt: nobody may be there to answer it).
/// A second signal exits at once, in case quitting hangs.
pub fn quit_on_signals(cx: &mut App, quit: fn(&mut App)) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

    let mut signals = match signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP]) {
        Ok(signals) => signals,
        Err(err) => {
            eprintln!("scryne: cannot install signal handlers: {err}");
            return;
        }
    };
    let (tx, rx) = async_channel::bounded::<i32>(1);
    std::thread::Builder::new()
        .name("scryne-signals".into())
        .spawn(move || {
            let mut forever = signals.forever();
            if let Some(signal) = forever.next() {
                _ = tx.try_send(signal);
            }
            if let Some(signal) = forever.next() {
                eprintln!("scryne: signal {signal} again; exiting without saving");
                std::process::exit(128 + signal);
            }
        })
        .expect("spawn the signal thread");
    cx.spawn(async move |cx| {
        if let Ok(signal) = rx.recv().await {
            eprintln!("scryne: signal {signal}; saving the layout and quitting");
            cx.update(quit);
        }
    })
    .detach();
}
