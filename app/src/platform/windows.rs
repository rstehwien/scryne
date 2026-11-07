//! Windows. Not built or tested in Phase 0; kept compiling in principle so a
//! Windows build stays possible.

use std::path::PathBuf;

use alacritty_terminal::tty;
use gpui_kit::App;

/// Windows has no login shell; ConPTY runs PowerShell, as alacritty does.
pub fn login_shell() -> String {
    "powershell.exe".into()
}

/// This machine's name (see the Unix `hostname`).
pub fn hostname() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into()))
}

/// How the first run asks the shell which agents are installed. The probe
/// script is POSIX `command -v`, which PowerShell lacks, so on Windows it
/// finds nothing and the starter file has only the terminal profile.
pub const PROBE_ARGS: [&str; 2] = ["-NoProfile", "-Command"];

/// PowerShell takes no `-l`.
pub const LOGIN_FLAG: bool = false;

/// PTY options for `shell` in `cwd` with `env`. ConPTY needs the arguments
/// escaped.
pub fn pty_options(
    shell: tty::Shell,
    working_directory: Option<PathBuf>,
    env: std::collections::HashMap<String, String>,
) -> tty::Options {
    tty::Options { shell: Some(shell), working_directory, drain_on_exit: true, env, escape_args: true }
}

/// The child's process id.
pub fn child_pid(pty: &tty::Pty) -> Option<u32> {
    pty.child_watcher().pid().map(|pid| pid.get())
}

/// A path from raw bytes, such as `git status -z` output (UTF-8 on Windows).
pub fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// Windows has no POSIX signals; closing the console is not handled.
pub fn quit_on_signals(_: &mut App, _: fn(&mut App)) {}
