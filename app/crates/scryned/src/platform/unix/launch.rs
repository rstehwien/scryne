//! Detached launch on Unix: a new session, no terminal.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// A process `spawn_detached` started.
pub type Process = Child;

pub fn process(child: Child) -> Process {
    child
}

pub fn has_exited(process: &mut Process) -> io::Result<bool> {
    Ok(process.try_wait()?.is_some())
}

pub fn spawn_detached(exe: &Path, args: &[&str]) -> io::Result<Process> {
    // Every descriptor std opens is close-on-exec, so the daemon gets only
    // these three.
    Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

pub fn detach_self() -> io::Result<()> {
    // SAFETY: setsid takes no pointers; it fails only for a group leader.
    if unsafe { libc::setsid() } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn redirect_stderr(file: &File) -> io::Result<()> {
    // SAFETY: both descriptors are open; dup2 replaces stderr atomically.
    if unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
