//! Starting the daemon detached: its own session, no terminal, logging to
//! its file; on Linux inside a `systemd-run --user --scope` when logind
//! lingers for the user, otherwise under `setsid`. Clients run
//! `scryned start`, so the daemon is never the client's child.
//!
//! Starters take a lock in the runtime directory and check for a daemon
//! again under it, so concurrent starts make one daemon.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::log::LOG_FILE;
use crate::platform;

/// How long a started daemon has to answer.
pub const START_WAIT: Duration = Duration::from_secs(10);

/// What `scryned start` says when logging out would end every session.
pub const LOGOUT_WARNING: &str = "logging out ends every scryned session, because logind kills a user's \
     processes at logout (KillUserProcesses=yes) and lingering is off; run `loginctl enable-linger` to keep them";

/// Where a daemon keeps its lock and its log.
#[derive(Clone, Debug)]
pub struct Dirs {
    pub runtime_dir: PathBuf,
    pub state_dir: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Started {
    /// A daemon already answered.
    Running,
    Started,
}

/// An exclusive lock on `path`, held until the file is dropped.
fn lock(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    file.lock()?;
    Ok(file)
}

/// The detached daemon's log.
pub fn log_path(dirs: &Dirs) -> PathBuf {
    dirs.state_dir.join(LOG_FILE)
}

/// Starts `exe serve --detached` unless `answers` says a daemon is
/// running, and waits until it does.
pub fn start(dirs: &Dirs, exe: &Path, answers: &dyn Fn() -> bool) -> io::Result<Started> {
    if answers() {
        return Ok(Started::Running);
    }
    platform::private_dir(&dirs.runtime_dir)?;
    let _lock = lock(&dirs.runtime_dir.join("scryned-start.lock"))?;
    if answers() {
        return Ok(Started::Running);
    }
    for scope in [true, false].into_iter().filter(|scope| linger() || !scope) {
        let spawned = if scope {
            platform::spawn_in_scope(exe, &["serve", "--detached"])
        } else {
            platform::spawn_detached(exe, &["serve", "--detached"])
        };
        let Ok(mut child) = spawned else { continue };
        let deadline = Instant::now() + START_WAIT;
        loop {
            if answers() {
                // The child is not waited for: this process exits soon, and
                // the daemon outlives it.
                return Ok(Started::Started);
            }
            if child.has_exited()? {
                break;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "scryned did not answer within {} s; see {}",
                        START_WAIT.as_secs(),
                        log_path(dirs).display()
                    ),
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    Err(io::Error::other(format!("scryned exited as it started; see {}", log_path(dirs).display())))
}

/// Becomes a detached daemon: a new session, the home directory as the
/// working directory, and stderr on the log file.
pub fn detach(dirs: &Dirs) -> io::Result<()> {
    // `start`'s child is not a group leader, so this does not fail.
    if let Err(error) = platform::detach_self() {
        crate::log!("detaching failed: {error}");
    }
    if let Some(home) = std::env::home_dir() {
        let _ = std::env::set_current_dir(home);
    }
    // This user's alone, as the daemon requires: a plain new directory
    // would be the Administrators' under an elevated Windows token.
    platform::private_dir(&dirs.state_dir)?;
    crate::log::to_file(&log_path(dirs))
}

/// The value `loginctl` gives for a property, when it runs.
fn loginctl(args: &[&str]) -> Option<String> {
    let output = Command::new("loginctl").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// logind keeps this user's processes after they log out.
#[cfg(target_os = "linux")]
pub fn linger() -> bool {
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    linger_of(uid, &loginctl)
}

/// Whether logind keeps the processes of user `uid` after they log out,
/// asking through `loginctl`, a runner of `loginctl` with these arguments
/// that gives its output when it succeeds.
pub fn linger_of(uid: u32, loginctl: &dyn Fn(&[&str]) -> Option<String>) -> bool {
    loginctl(&["show-user", &uid.to_string(), "-p", "Linger", "--value"]).as_deref() == Some("yes")
}

/// Only logind lingers.
#[cfg(not(target_os = "linux"))]
pub fn linger() -> bool {
    false
}

/// [`LOGOUT_WARNING`] when it applies: on Linux, without linger, when
/// logind has `KillUserProcesses=yes`.
pub fn logout_warning() -> Option<&'static str> {
    let kills = || loginctl(&["show-session", "-p", "KillUserProcesses", "--value"]).as_deref() == Some("yes");
    (cfg!(target_os = "linux") && !linger() && kills()).then_some(LOGOUT_WARNING)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_that_answers_is_not_started_again() {
        let dir = std::env::temp_dir().join(format!("scryned-launch-{}", std::process::id()));
        let dirs = Dirs { runtime_dir: dir.join("run"), state_dir: dir.clone() };
        let started = start(&dirs, Path::new("/nonexistent/scryned"), &|| true).unwrap();
        assert_eq!(started, Started::Running);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_daemon_that_cannot_start_is_reported() {
        let dir = std::env::temp_dir().join(format!("scryned-launch-fail-{}", std::process::id()));
        let dirs = Dirs { runtime_dir: dir.join("run"), state_dir: dir.clone() };
        let error = start(&dirs, Path::new("/bin/false"), &|| false).unwrap_err();
        assert!(error.to_string().contains("exited as it started"), "{error}");
        assert!(dirs.runtime_dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
