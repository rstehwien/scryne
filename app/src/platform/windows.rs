//! Windows. Not built or tested in Phase 0; kept compiling in principle so a
//! Windows build stays possible.

use std::path::PathBuf;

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

/// A signal sent to a session's process group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    HangUp,
    Kill,
}

/// Windows has no process-group signals; sessions run in scryned, which
/// is Unix only.
pub fn signal_group(_: u32, _: Signal) {}

/// A path from raw bytes, such as `git status -z` output (UTF-8 on Windows).
pub fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// Windows has no POSIX signals; closing the console is not handled.
pub fn quit_on_signals(_: &mut App, _: fn(&mut App)) {}
