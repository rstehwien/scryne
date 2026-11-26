//! The local terminal for `scry attach`: raw mode for as long as a guard
//! lives, and the window size.

use std::io;

/// A terminal size in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cells {
    pub cols: u16,
    pub rows: u16,
}

pub use imp::{Raw, raw, size};

#[cfg(unix)]
mod imp {
    use super::{Cells, io};

    /// Restores the saved terminal mode when dropped.
    pub struct Raw {
        saved: libc::termios,
    }

    /// Puts standard input in raw mode: no echo, no line editing, no
    /// signals from keys, so every byte goes to the remote program.
    pub fn raw() -> io::Result<Raw> {
        // SAFETY: an all-zero termios is valid storage for tcgetattr to fill.
        let mut mode: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: standard input and a valid termios pointer.
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &raw mut mode) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let saved = mode;
        // SAFETY: a valid termios pointer.
        unsafe { libc::cfmakeraw(&raw mut mode) };
        // SAFETY: standard input and a valid termios pointer.
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const mode) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Raw { saved })
    }

    impl Drop for Raw {
        fn drop(&mut self) {
            // SAFETY: standard input and the mode tcgetattr returned.
            unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const self.saved) };
        }
    }

    /// The window size of standard output, when it is a terminal.
    pub fn size() -> Option<Cells> {
        // SAFETY: an all-zero winsize is valid storage for the ioctl.
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        // SAFETY: standard output and a valid winsize pointer.
        let status = unsafe { libc::ioctl(libc::STDOUT_FILENO, request(libc::TIOCGWINSZ), &raw mut size) };
        (status == 0 && size.ws_col > 0 && size.ws_row > 0).then_some(Cells { cols: size.ws_col, rows: size.ws_row })
    }

    /// An `ioctl` request number in the type `ioctl` takes: Linux defines
    /// them in it, macOS as `c_uint` or `c_ulong` depending on the request.
    #[cfg(target_os = "linux")]
    fn request(request: libc::Ioctl) -> libc::Ioctl {
        request
    }

    #[cfg(not(target_os = "linux"))]
    fn request(request: impl Into<libc::c_ulong>) -> libc::c_ulong {
        request.into()
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Console::{
        CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, DISABLE_NEWLINE_AUTO_RETURN, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT,
        ENABLE_PROCESSED_INPUT, ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode,
        GetConsoleScreenBufferInfo, GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
    };

    use super::{Cells, io};

    /// Restores the saved console modes when dropped.
    pub struct Raw {
        input: HANDLE,
        output: HANDLE,
        input_mode: CONSOLE_MODE,
        output_mode: CONSOLE_MODE,
    }

    fn mode(handle: HANDLE) -> io::Result<CONSOLE_MODE> {
        let mut mode = 0;
        // SAFETY: a standard handle and a valid mode pointer.
        if unsafe { GetConsoleMode(handle, &raw mut mode) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(mode)
    }

    fn set(handle: HANDLE, mode: CONSOLE_MODE) -> io::Result<()> {
        // SAFETY: a standard handle.
        if unsafe { SetConsoleMode(handle, mode) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Raw console input as VT sequences, and VT processing for output.
    pub fn raw() -> io::Result<Raw> {
        // SAFETY: GetStdHandle has no preconditions.
        let (input, output) = unsafe { (GetStdHandle(STD_INPUT_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE)) };
        let (input_mode, output_mode) = (mode(input)?, mode(output)?);
        let cooked = ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT;
        set(input, (input_mode & !cooked) | ENABLE_VIRTUAL_TERMINAL_INPUT)?;
        let vt = ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN;
        if let Err(error) = set(output, output_mode | vt) {
            let _ = set(input, input_mode);
            return Err(error);
        }
        Ok(Raw { input, output, input_mode, output_mode })
    }

    impl Drop for Raw {
        fn drop(&mut self) {
            let _ = set(self.input, self.input_mode);
            let _ = set(self.output, self.output_mode);
        }
    }

    /// The visible window of the console screen buffer.
    pub fn size() -> Option<Cells> {
        // SAFETY: GetStdHandle has no preconditions; an all-zero info is
        // valid storage for the call to fill.
        let (output, mut info) =
            unsafe { (GetStdHandle(STD_OUTPUT_HANDLE), std::mem::zeroed::<CONSOLE_SCREEN_BUFFER_INFO>()) };
        // SAFETY: a standard handle and a valid info pointer.
        if unsafe { GetConsoleScreenBufferInfo(output, &raw mut info) } == 0 {
            return None;
        }
        let window = info.srWindow;
        let cols = u16::try_from(i32::from(window.Right) - i32::from(window.Left) + 1).ok()?;
        let rows = u16::try_from(i32::from(window.Bottom) - i32::from(window.Top) + 1).ok()?;
        (cols > 0 && rows > 0).then_some(Cells { cols, rows })
    }
}
