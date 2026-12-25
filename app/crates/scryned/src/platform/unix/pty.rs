//! A session's pseudo-terminal: the child in its own session and process
//! group with the PTY as its controlling terminal; the master side read and
//! written by blocking calls on their own threads.

use std::fs::File;
use std::io;
#[cfg(target_os = "linux")]
use std::os::fd::RawFd;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

use crate::platform::{Ender, ExitStatus, Launch, Process, Spawned, Terminal};
use crate::term::Size;

pub fn spawn(launch: &Launch) -> io::Result<Spawned> {
    let (program, args) = launch.argv.split_first().expect("argv was checked to be nonempty");
    let (master, slave) = open(launch.size)?;
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(&launch.env)
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    if let Some(cwd) = &launch.cwd {
        command.current_dir(cwd);
    }
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe {
        command.pre_exec(|| {
            // Its own session and process group, so ending the session
            // reaches every process it started, with the PTY (stdin) as
            // its controlling terminal.
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::ioctl(0, request(libc::TIOCSCTTY), 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            // A signal ignored here, as `nohup` or a script's `&` leaves
            // them for the daemon, would stay ignored in every program.
            for signal in [libc::SIGINT, libc::SIGQUIT, libc::SIGHUP, libc::SIGTERM] {
                if libc::signal(signal, libc::SIG_DFL) == libc::SIG_ERR {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    // `command` holds the parent's copies of the slave side; closing them
    // lets a read of the master end once the session's processes are gone.
    drop(command);
    let master = Arc::new(File::from(master));
    let reader = master.try_clone()?;
    let writer = master.try_clone()?;
    let pgid = child.id();
    Ok(Spawned {
        reader: Box::new(Eof(reader)),
        writer: Box::new(writer),
        terminal: Box::new(Pty(master)),
        process: Box::new(UnixProcess(child)),
        ender: Arc::new(Group(pgid)),
    })
}

/// The master side reports EIO once every slave descriptor is closed; that
/// is the end of output, not an error.
struct Eof(File);

impl io::Read for Eof {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.0.read(buf) {
                Err(error) if error.raw_os_error() == Some(libc::EIO) => return Ok(0),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                other => return other,
            }
        }
    }
}

struct Pty(Arc<File>);

impl Terminal for Pty {
    fn resize(&self, size: Size) -> io::Result<()> {
        let winsize = winsize(size);
        // SAFETY: the master is open; winsize is valid for the call.
        if unsafe { libc::ioctl(self.0.as_raw_fd(), request(libc::TIOCSWINSZ), &winsize) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

struct UnixProcess(Child);

impl Process for UnixProcess {
    fn id(&self) -> u32 {
        self.0.id()
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        let status = self.0.wait()?;
        Ok(ExitStatus { code: status.code(), signal: status.signal().map(signal_name) })
    }
}

/// The process group a session leads.
struct Group(u32);

impl Ender for Group {
    fn end(&self, force: bool) -> io::Result<()> {
        signal_group(self.0, if force { libc::SIGKILL } else { libc::SIGHUP })
    }
}

/// Sends `signal` to the process group `pgid`. A group that is already gone
/// is not an error.
fn signal_group(pgid: u32, signal: i32) -> io::Result<()> {
    // A PID too large for pid_t names no process.
    let Ok(pgid) = libc::pid_t::try_from(pgid) else { return Ok(()) };
    // SAFETY: killpg takes any values and reports errors.
    if unsafe { libc::killpg(pgid, signal) } < 0 {
        let error = io::Error::last_os_error();
        return match error.raw_os_error() {
            Some(libc::ESRCH) => Ok(()),
            // macOS refuses a group none of whose processes can take the
            // signal, and counts exited processes not yet reaped among them
            // (Linux signals those). With none alive, it has ended.
            Some(libc::EPERM) if !any_alive(pgid) => Ok(()),
            _ => Err(error),
        };
    }
    Ok(())
}

/// Whether a process of group `pgid` is alive, not exited and unreaped.
/// Unsure counts as alive.
#[cfg(target_os = "macos")]
fn any_alive(pgid: libc::pid_t) -> bool {
    const CAPACITY: usize = 1024;
    let mut pids: Vec<libc::pid_t> = vec![0; CAPACITY];
    let Ok(bytes) = libc::c_int::try_from(size_of_val(pids.as_slice())) else { return true };
    // SAFETY: the buffer holds `bytes` bytes; the call writes at most that.
    let written = unsafe { libc::proc_listpgrppids(pgid, pids.as_mut_ptr().cast(), bytes) };
    // A failed listing, or a full buffer that may have left some out.
    let Ok(written) = usize::try_from(written) else { return true };
    let count = written / size_of::<libc::pid_t>();
    if count >= CAPACITY {
        return true;
    }
    pids[..count].iter().any(|&pid| {
        // SAFETY: proc_bsdshortinfo is plain data, filled by the call.
        let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
        let size = libc::c_int::try_from(size_of_val(&info)).expect("proc_bsdshortinfo is small");
        // SAFETY: `info` is valid for `size` bytes.
        let filled = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDT_SHORTBSDINFO, 0, (&raw mut info).cast(), size) };
        // A process it cannot describe is gone; one it can is alive unless
        // it has exited.
        filled == size && info.pbsi_status != libc::SZOMB
    })
}

/// Elsewhere a refusal means a process the daemon may not signal.
#[cfg(not(target_os = "macos"))]
fn any_alive(_pgid: libc::pid_t) -> bool {
    true
}

pub fn signal_name(signal: i32) -> String {
    let name = match signal {
        libc::SIGHUP => "SIGHUP",
        libc::SIGINT => "SIGINT",
        libc::SIGQUIT => "SIGQUIT",
        libc::SIGABRT => "SIGABRT",
        libc::SIGKILL => "SIGKILL",
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGPIPE => "SIGPIPE",
        libc::SIGTERM => "SIGTERM",
        other => return format!("SIG{other}"),
    };
    name.to_string()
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

/// An `ioctl` request number in the type `ioctl` takes: Linux defines them
/// in it, macOS as `c_uint` or `c_ulong` depending on the request.
#[cfg(target_os = "linux")]
fn request(request: libc::Ioctl) -> libc::Ioctl {
    request
}

#[cfg(not(target_os = "linux"))]
fn request(request: impl Into<libc::c_ulong>) -> libc::c_ulong {
    request.into()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    use super::*;

    fn launch(script: &str) -> Launch {
        Launch {
            argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
            cwd: Some("/".into()),
            env: BTreeMap::from([("MARK".into(), "ok".into()), ("PATH".into(), "/usr/bin:/bin".into())]),
            size: Size { cols: 80, rows: 24 },
        }
    }

    fn read_all(mut reader: Box<dyn io::Read + Send>) -> String {
        let mut output = Vec::new();
        reader.read_to_end(&mut output).unwrap();
        String::from_utf8_lossy(&output).into_owned()
    }

    #[test]
    fn a_program_sees_its_terminal_environment_and_directory() {
        let mut spawned = spawn(&launch("stty size; echo \"$MARK $(pwd)\"; [ -t 0 ] && echo tty")).unwrap();
        let output = read_all(spawned.reader);
        assert_eq!(spawned.process.wait().unwrap(), ExitStatus { code: Some(0), signal: None });
        assert!(output.contains("24 80"), "{output:?}");
        assert!(output.contains("ok /"), "{output:?}");
        assert!(output.contains("tty"), "{output:?}");
    }

    #[test]
    fn input_reaches_the_program_and_resize_reaches_its_terminal() {
        let mut spawned = spawn(&launch("read line; stty size; echo \"got $line\"")).unwrap();
        spawned.terminal.resize(Size { cols: 100, rows: 30 }).unwrap();
        spawned.writer.write_all(b"hello\r").unwrap();
        let output = read_all(spawned.reader);
        spawned.process.wait().unwrap();
        assert!(output.contains("30 100"), "{output:?}");
        assert!(output.contains("got hello"), "{output:?}");
    }

    #[test]
    fn ending_reaches_every_process_the_session_started() {
        let mut spawned = spawn(&launch("sleep 60 & sleep 60; wait")).unwrap();
        let started = Instant::now();
        spawned.ender.end(false).unwrap();
        let status = spawned.process.wait().unwrap();
        assert_eq!(status.signal.as_deref(), Some("SIGHUP"));
        // The background sleep held the terminal open too; output ends only
        // once it is gone.
        read_all(spawned.reader);
        assert!(started.elapsed() < Duration::from_secs(10));
        spawned.ender.end(true).unwrap();
    }

    #[test]
    fn ending_a_group_whose_processes_have_all_exited_succeeds() {
        // The leader exits and is left unreaped, so its group holds only an
        // exited process: macOS refuses to signal that group (EPERM).
        let spawned = spawn(&launch("exit 0")).unwrap();
        read_all(spawned.reader);
        let pid = libc::id_t::from(spawned.process.id());
        // SAFETY: siginfo_t is plain data; waitid fills it and, with
        // WNOWAIT, leaves the child unreaped.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: as above; `info` is valid for the call.
        assert_eq!(unsafe { libc::waitid(libc::P_PID, pid, &raw mut info, libc::WEXITED | libc::WNOWAIT) }, 0);
        spawned.ender.end(false).unwrap();
        spawned.ender.end(true).unwrap();
    }

    #[test]
    fn an_empty_argv_is_refused() {
        use crate::platform::{NativeTerminals, Terminals};
        let mut empty = launch("");
        empty.argv.clear();
        assert_eq!(NativeTerminals.spawn(&empty).err().unwrap().kind(), io::ErrorKind::InvalidInput);
    }
}
