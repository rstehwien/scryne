//! Detached launch on Windows: no console, its own process group, and out
//! of the launcher's job when the job allows it, so closing the terminal or
//! the IDE that ran `scryned start` does not end the daemon.

use std::fs::File;
use std::io;
use std::os::windows::io::IntoRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use windows_sys::Win32::System::Console::{FreeConsole, STD_ERROR_HANDLE, SetStdHandle};
use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};

use super::check;

pub fn spawn_detached(exe: &Path, args: &[&str]) -> io::Result<Child> {
    let spawn = |flags| {
        Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    let detached = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    // A job that forbids breakaway refuses the flag; the daemon then stays
    // in it, and the launcher must not kill its job on exit.
    spawn(detached | CREATE_BREAKAWAY_FROM_JOB).or_else(|_| spawn(detached))
}

pub fn detach_self() -> io::Result<()> {
    // SAFETY: FreeConsole takes no arguments.
    match check(unsafe { FreeConsole() }) {
        // A process started without a console has nothing to detach from.
        Err(error) if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER_CODE) => Ok(()),
        other => other,
    }
}

/// `ERROR_INVALID_PARAMETER`, as `io::Error` reports it.
const ERROR_INVALID_PARAMETER_CODE: i32 = 87;

pub fn redirect_stderr(file: &File) -> io::Result<()> {
    // The standard handle must outlive `file`, so it gets its own copy,
    // kept for the life of the process.
    let handle = file.try_clone()?.into_raw_handle();
    // SAFETY: the handle is open and is never closed.
    check(unsafe { SetStdHandle(STD_ERROR_HANDLE, handle) })
}
