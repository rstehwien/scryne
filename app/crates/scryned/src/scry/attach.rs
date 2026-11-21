//! `scry attach` (spec 011 R8): this terminal as a session's controller,
//! in raw mode, until `Ctrl+]`, the session's exit or the connection's
//! loss.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use scryne_client::Event;
use scryne_protocol::{AttachMode, DaemonEvent, Reply, Request, Size};
use scryne_transport::{Link, LinkError};
use scryned::cli::WAIT;
use uuid::Uuid;

/// `Ctrl+]`, which detaches.
const DETACH: u8 = 0x1d;
/// Before a checkpoint, the terminal leaves the alternate screen, resets
/// its modes (DECSTR) and clears its screen and scrollback, as a fresh
/// emulator starts.
const FRESH_SCREEN: &[u8] = b"\x1b[?1049l\x1b[!p\x1b[H\x1b[2J\x1b[3J";
/// On the way out, the modes a session's program may have left set are
/// reset: the alternate screen, cursor and keypad keys, mouse reports,
/// focus reports, bracketed paste, kitty keyboard flags, a hidden cursor
/// and colours (DECSTR resets the rest).
const RESET_MODES: &[u8] = b"\x1b[?1049l\x1b[!p\x1b[?1l\x1b>\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?1004l\x1b[?2004l\x1b[=0;1u\x1b[?25h\x1b[0m";

/// This terminal's size, when stdin is one.
pub fn terminal_size() -> Option<Size> {
    let mut size = libc::winsize { ws_row: 0, ws_col: 0, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: size is valid for TIOCGWINSZ to fill.
    let ok = unsafe { libc::ioctl(libc::STDIN_FILENO, libc::TIOCGWINSZ, &raw mut size) } == 0;
    if ok { session_size(size.ws_col, size.ws_row) } else { None }
}

/// The size a session takes in a terminal of `cols` × `rows`, at most
/// [`Size::MAX`]: none for a terminal without cells.
fn session_size(cols: u16, rows: u16) -> Option<Size> {
    (cols > 0 && rows > 0).then_some(Size { cols, rows }.clamped())
}

/// The terminal in raw mode, restored when dropped.
struct RawMode {
    saved: libc::termios,
}

impl RawMode {
    fn enter() -> io::Result<Self> {
        // SAFETY: an all-zero termios is a valid value for tcgetattr to fill.
        let mut saved: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: saved is valid for tcgetattr to fill.
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &raw mut saved) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut raw = saved;
        // SAFETY: raw is a valid termios.
        unsafe { libc::cfmakeraw(&raw mut raw) };
        // SAFETY: raw is a valid termios.
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const raw) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { saved })
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        // SAFETY: saved is the termios tcgetattr gave.
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const self.saved) };
    }
}

fn unbuffered(fd: impl AsFd) -> io::Result<File> {
    Ok(File::from(fd.as_fd().try_clone_to_owned()?))
}

/// Attaches as controller until the session ends or the person detaches,
/// and says which.
pub fn attach(link: &mut Link, session_id: Uuid) -> Result<String, LinkError> {
    // SAFETY: isatty takes a descriptor number only.
    if unsafe { libc::isatty(libc::STDIN_FILENO) } != 1 {
        return Err(LinkError::Io(io::Error::other("scry attach needs a terminal")));
    }
    let Reply::Attached { stream } =
        link.request(Request::SessionAttach { session_id, mode: AttachMode::Control }, WAIT)?
    else {
        return Err(LinkError::Disconnected("session.attach gave another reply".into()));
    };
    let mut stdin = unbuffered(io::stdin())?;
    let mut stdout = unbuffered(io::stdout())?;
    let (winch, winch_writer) = UnixStream::pair()?;
    winch.set_nonblocking(true)?;
    let signal = signal_hook::low_level::pipe::register(signal_hook::consts::SIGWINCH, winch_writer)?;
    let raw = RawMode::enter()?;
    resize(link, session_id);
    let ended = run(link, session_id, &mut stdin, &mut stdout, &winch);
    let _ = stdout.write_all(RESET_MODES);
    drop(raw);
    signal_hook::low_level::unregister(signal);
    let detach = matches!(ended, Ok(Ended::Detached | Ended::ControlLost));
    if detach {
        let _ = link.request(Request::SessionDetach { stream }, Duration::from_secs(2));
    }
    Ok(match ended? {
        Ended::Detached => format!("detached from {session_id}"),
        Ended::ControlLost => format!("another client took control of {session_id}; detached"),
        Ended::Exited => format!("session {session_id} ended"),
        Ended::Lost(reason) => format!("lost the connection: {reason}"),
    })
}

enum Ended {
    Detached,
    ControlLost,
    Exited,
    Lost(String),
}

fn resize(link: &mut Link, session_id: Uuid) {
    if let Some(size) = terminal_size() {
        let _ = link.request(Request::SessionResize { session_id, size }, WAIT);
    }
}

fn run(
    link: &mut Link,
    session_id: Uuid,
    stdin: &mut File,
    stdout: &mut File,
    winch: &UnixStream,
) -> Result<Ended, LinkError> {
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        while let Some(event) = link.try_event() {
            match event {
                Event::Checkpoint { session_id: id, .. } if id == session_id => stdout.write_all(FRESH_SCREEN)?,
                Event::Output { session_id: id, bytes, .. } if id == session_id => stdout.write_all(&bytes)?,
                Event::ControlLost { session_id: id, .. } if id == session_id => return Ok(Ended::ControlLost),
                Event::Session { event: DaemonEvent::SessionRemoved { session_id: id }, .. } if id == session_id => {
                    return Ok(Ended::Exited);
                }
                Event::Disconnected { reason, .. } => return Ok(Ended::Lost(reason)),
                _ => {}
            }
        }
        if link.is_closed() {
            return Ok(Ended::Lost("the connection closed".into()));
        }
        let ready = link.poll_with(&[stdin.as_raw_fd(), winch.as_raw_fd()], Duration::from_secs(1))?;
        if ready[0] {
            let n = match stdin.read(&mut buf) {
                Ok(0) => return Ok(Ended::Detached),
                Ok(n) => n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            };
            let typed = crate::replies::keep_input(&buf[..n]);
            let (before, detach) = match typed.iter().position(|byte| *byte == DETACH) {
                Some(at) => (&typed[..at], true),
                None => (&typed[..], false),
            };
            if !before.is_empty() {
                link.input(session_id, before)?;
            }
            if detach {
                return Ok(Ended::Detached);
            }
        }
        if ready[1] {
            let mut drain = [0u8; 64];
            while matches!((&*winch).read(&mut drain), Ok(n) if n > 0) {}
            resize(link, session_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_over_the_largest_session_gives_the_largest() {
        assert_eq!(session_size(80, 24), Some(Size { cols: 80, rows: 24 }));
        assert_eq!(session_size(0, 24), None);
        assert_eq!(session_size(u16::MAX, 24), Some(Size { cols: Size::MAX.cols, rows: 24 }));
        assert_eq!(session_size(80, Size::MAX.rows + 1), Some(Size { cols: 80, rows: Size::MAX.rows }));
    }
}
