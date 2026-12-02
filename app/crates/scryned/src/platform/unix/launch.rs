//! Detached launch on Unix: a new session, no terminal.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// A process `spawn_detached` started.
pub type Process = Child;

pub fn has_exited(process: &mut Process) -> io::Result<bool> {
    Ok(process.try_wait()?.is_some())
}

pub fn spawn_detached(exe: &Path, args: &[&str]) -> io::Result<Process> {
    standard_only(Command::new(exe).args(args)).spawn()
}

/// `exe` in a `systemd-run --user --scope`, so logind's linger keeps it.
pub fn spawn_in_scope(exe: &Path, args: &[&str]) -> io::Result<Process> {
    standard_only(
        Command::new("systemd-run").args(["--user", "--scope", "--quiet", "--collect", "--"]).arg(exe).args(args),
    )
    .spawn()
}

/// The null device as the child's standard descriptors, and no other
/// descriptor of this process. std opens its own close-on-exec, but one this
/// process inherited without the flag, such as a pipe a shell passed as
/// `9>&1` or a make jobserver's, would reach the daemon and stay open while
/// it runs: its reader would wait for the daemon to exit.
fn standard_only(command: &mut Command) -> &mut Command {
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: the closure runs between fork and exec and makes only
    // async-signal-safe calls (close_range, getdtablesize, fcntl).
    unsafe {
        command.pre_exec(|| {
            close_on_exec_above_standard();
            Ok(())
        })
    }
}

/// Marks every descriptor above 2 close-on-exec, in this (the forked)
/// process only: descriptor flags are not shared with the parent.
fn close_on_exec_above_standard() {
    #[cfg(target_os = "linux")]
    {
        let (first, last): (libc::c_uint, libc::c_uint) = (3, libc::c_uint::MAX);
        // SAFETY: close_range takes no pointers; with CLOSE_RANGE_CLOEXEC it
        // only sets flags. Kernels before 5.11 fail, and the loop runs.
        if unsafe { libc::syscall(libc::SYS_close_range, first, last, libc::CLOSE_RANGE_CLOEXEC) } == 0 {
            return;
        }
    }
    // SAFETY: getdtablesize takes no arguments.
    let limit = unsafe { libc::getdtablesize() };
    for fd in 3..limit {
        // SAFETY: fcntl with F_GETFD takes no pointers; a number that is not
        // an open descriptor fails with EBADF.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        if flags >= 0 && flags & libc::FD_CLOEXEC == 0 {
            // SAFETY: as above, on an open descriptor.
            unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) };
        }
    }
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
