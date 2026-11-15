//! Starting a daemon when none answers (spec 011 R7.1). Clients run
//! `scryned start`, which starts the daemon detached and exits once it
//! answers, so the daemon is never the client's child.

use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};

/// What `scryned start` and the UI say when logging out would end every
/// session.
pub const LOGOUT_WARNING: &str = "logging out ends every scryned session, because logind kills a user's \
     processes at logout (KillUserProcesses=yes) and lingering is off; run `loginctl enable-linger` to keep them";

/// A daemon answers on `socket`.
pub fn answers(socket: &Path) -> bool {
    UnixStream::connect(socket).is_ok()
}

/// The value `loginctl` gives for a property, when it runs.
fn loginctl(args: &[&str]) -> Option<String> {
    let output = Command::new("loginctl").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// logind keeps this user's processes after they log out.
pub fn linger(uid: u32) -> bool {
    cfg!(target_os = "linux")
        && loginctl(&["show-user", &uid.to_string(), "-p", "Linger", "--value"]).as_deref() == Some("yes")
}

/// [`LOGOUT_WARNING`] when it applies: on Linux, without linger, when
/// logind has `KillUserProcesses=yes`.
pub fn logout_warning(uid: u32) -> Option<&'static str> {
    let kills = || loginctl(&["show-session", "-p", "KillUserProcesses", "--value"]).as_deref() == Some("yes");
    (cfg!(target_os = "linux") && !linger(uid) && kills()).then_some(LOGOUT_WARNING)
}

/// Runs `scryned start` unless a daemon answers on `socket`. What it
/// prints goes to this process's stderr, never its stdout, which may be a
/// protocol stream.
pub fn ensure_running(socket: &Path, scryned: &Path) -> io::Result<()> {
    if answers(socket) {
        return Ok(());
    }
    let stderr = io::stderr().as_fd().try_clone_to_owned()?;
    let status = Command::new(scryned)
        .arg("start")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stderr.try_clone()?))
        .stderr(Stdio::from(stderr))
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{} start failed ({status})", scryned.display())))
    }
}
