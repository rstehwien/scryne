//! Starting the daemon detached (spec 011 R7.1): its own session, no
//! terminal, logging to its file; on Linux inside a `systemd-run --user
//! --scope` when logind lingers for the user, otherwise under `setsid`.
//!
//! Starters take a lock in the runtime directory and check for a daemon
//! again under it, so concurrent starts make one daemon.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use scryne_transport::launch::{answers, linger};

use crate::daemon::{Config, private_dir};
use crate::log::LOG_FILE;

/// How long a started daemon has to answer.
pub const START_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq, Eq)]
pub enum Started {
    /// A daemon already answered.
    Running,
    Started,
}

/// An exclusive lock, held until dropped.
struct Lock {
    _file: File,
}

impl Lock {
    fn take(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(path)?;
        loop {
            // SAFETY: the descriptor is open for the call.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
                return Ok(Self { _file: file });
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }
}

/// The detached daemon's log.
pub fn log_path(config: &Config) -> PathBuf {
    config.state_dir.join(LOG_FILE)
}

/// Starts `exe serve --detached` unless a daemon answers, and waits for it
/// to answer.
pub fn start(config: &Config, exe: &Path) -> io::Result<Started> {
    let socket = config.socket();
    if answers(&socket) {
        return Ok(Started::Running);
    }
    private_dir(&config.runtime_dir)?;
    let lock_path = config.runtime_dir.join(format!("scryned-p{}.lock", config.protocol.level()));
    let _lock = Lock::take(&lock_path)?;
    if answers(&socket) {
        return Ok(Started::Running);
    }
    let scoped = cfg!(target_os = "linux") && linger(config.uid);
    for scope in [true, false].into_iter().filter(|scope| scoped || !scope) {
        let mut command = if scope {
            let mut command = Command::new("systemd-run");
            command.args(["--user", "--scope", "--quiet", "--collect", "--"]).arg(exe);
            command
        } else {
            Command::new(exe)
        };
        command.args(["serve", "--detached"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let Ok(mut child) = command.spawn() else { continue };
        let deadline = Instant::now() + START_WAIT;
        loop {
            if answers(&socket) {
                // The child is not waited for: this process exits soon, and
                // the daemon outlives it.
                return Ok(Started::Started);
            }
            if child.try_wait()?.is_some() {
                break;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "scryned did not answer within {} s; see {}",
                        START_WAIT.as_secs(),
                        log_path(config).display()
                    ),
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    Err(io::Error::other(format!("scryned exited as it started; see {}", log_path(config).display())))
}

/// Becomes a detached daemon: a new session, the home directory as the
/// working directory, and stderr on the log file.
pub fn detach(config: &Config) -> io::Result<()> {
    // SAFETY: setsid takes no pointers; it fails only for a group leader,
    // which `start`'s child is not.
    if unsafe { libc::setsid() } < 0 {
        crate::log!("setsid failed: {}", io::Error::last_os_error());
    }
    if let Some(home) = std::env::home_dir() {
        let _ = std::env::set_current_dir(home);
    }
    std::fs::create_dir_all(&config.state_dir)?;
    crate::log::to_file(&log_path(config))
}
