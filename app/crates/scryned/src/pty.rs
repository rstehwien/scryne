//! A session's pseudo-terminal: the child in its own session and process
//! group with the PTY as its controlling terminal, and the master side
//! read and written without blocking.

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use crate::term::Size;

pub struct Spawned {
    /// The master side, in non-blocking mode.
    pub master: File,
    pub child: Child,
}

/// Starts `argv` on a new PTY of `size`.
pub fn spawn(argv: &[String], cwd: Option<&Path>, env: &BTreeMap<String, String>, size: Size) -> io::Result<Spawned> {
    let (program, args) =
        argv.split_first().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "argv is empty"))?;
    let (master, slave) = open(size)?;
    let mut command = Command::new(program);
    command
        .args(args)
        .envs(env)
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        command.pre_exec(|| {
            // Its own session and process group, so `session.end` reaches
            // every process the session started, with the PTY (stdin) as
            // its controlling terminal.
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::ioctl(0, request(libc::TIOCSCTTY), 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    // `command` holds the parent's copies of the slave side; closing them
    // lets a read of the master end once the session's processes are gone.
    drop(command);
    set_nonblocking(master.as_raw_fd())?;
    Ok(Spawned { master: File::from(master), child })
}

fn open(size: Size) -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut master, mut slave) = (-1, -1);
    let mut winsize = winsize(size);
    // SAFETY: the out pointers are valid; a null name and termios are allowed.
    let result = unsafe {
        libc::openpty(&raw mut master, &raw mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut winsize)
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openpty returned two open descriptors this function now owns.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    for fd in [master.as_raw_fd(), slave.as_raw_fd()] {
        // SAFETY: fd is open.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    #[cfg(target_os = "linux")]
    utf8_input(master.as_raw_fd())?;
    Ok((master, slave))
}

/// Line editing that treats input as UTF-8, as alacritty sets it.
#[cfg(target_os = "linux")]
fn utf8_input(fd: RawFd) -> io::Result<()> {
    // SAFETY: termios is plain data, filled by tcgetattr before use.
    unsafe {
        let mut termios: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &raw mut termios) < 0 {
            return Err(io::Error::last_os_error());
        }
        termios.c_iflag |= libc::IUTF8;
        if libc::tcsetattr(fd, libc::TCSANOW, &raw const termios) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn winsize(size: Size) -> libc::winsize {
    // A terminal past 65535 rows or columns gets the largest the kernel holds.
    let fit = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
    libc::winsize { ws_row: fit(size.rows), ws_col: fit(size.cols), ws_xpixel: 0, ws_ypixel: 0 }
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: fd is open.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Tells the PTY, and so the program, its new size.
pub fn resize(master: &File, size: Size) -> io::Result<()> {
    let winsize = winsize(size);
    // SAFETY: master is an open PTY master; winsize is valid.
    if unsafe { libc::ioctl(master.as_raw_fd(), request(libc::TIOCSWINSZ), &winsize) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// An `ioctl` request number in the type `ioctl` takes: Linux defines them
/// in it, macOS as `c_uint`.
#[cfg(target_os = "linux")]
fn request(request: libc::Ioctl) -> libc::Ioctl {
    request
}

#[cfg(not(target_os = "linux"))]
fn request(request: libc::c_uint) -> libc::c_ulong {
    libc::c_ulong::from(request)
}

/// Sends `signal` to the process group `pgid`.
pub fn signal_group(pgid: u32, signal: i32) -> io::Result<()> {
    // A PID too large for pid_t names no process.
    let pgid = libc::pid_t::try_from(pgid).map_err(|_| io::Error::from_raw_os_error(libc::ESRCH))?;
    // SAFETY: killpg takes any values and reports errors.
    if unsafe { libc::killpg(pgid, signal) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Waits until `fd` is readable (`out` false) or writable, or `timeout`
/// passes. Returns whether it is ready, counting hangup and errors as
/// ready, so the following read or write reports them.
pub fn wait(fd: RawFd, out: bool, timeout: Duration) -> io::Result<bool> {
    let events = if out { libc::POLLOUT } else { libc::POLLIN };
    let mut poll = libc::pollfd { fd, events, revents: 0 };
    let millis = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: one valid pollfd.
    let result = unsafe { libc::poll(&raw mut poll, 1, millis) };
    if result < 0 {
        let error = io::Error::last_os_error();
        return if error.kind() == io::ErrorKind::Interrupted { Ok(false) } else { Err(error) };
    }
    Ok(result > 0)
}

/// Writes all of `bytes` to the non-blocking master, waiting while the
/// program's input is full.
pub fn write_all(master: &File, mut bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut file = master;
    while !bytes.is_empty() {
        match file.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                wait(master.as_raw_fd(), true, Duration::from_secs(1))?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
