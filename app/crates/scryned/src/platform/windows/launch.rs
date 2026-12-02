//! Detached launch on Windows: no console, its own process group, and out
//! of the launcher's job when the job allows it, so closing the terminal or
//! the IDE that ran `scryned start` does not end the daemon.

use std::fs::File;
use std::io;
use std::os::windows::io::IntoRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation};
use windows_sys::Win32::System::Console::{
    FreeConsole, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
    SetStdHandle,
};
use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};

use super::check;

pub fn spawn_detached(exe: &Path, args: &[&str]) -> io::Result<Child> {
    keep_standard_handles();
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

/// Makes this process's standard handles non-inheritable. `Command` starts
/// a child with every inheritable handle, so without this the daemon would
/// hold the launcher's stdout and stderr: when they are pipes, a reader
/// such as `$x = scryned start` or `scry ls | ...` would wait for the
/// daemon to exit. Children this process starts later still get them where
/// asked, because `Command` passes an inheritable copy of each standard
/// handle it hands on.
fn keep_standard_handles() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: GetStdHandle takes one of the standard handle constants.
        let handle = unsafe { GetStdHandle(which) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            continue;
        }
        // SAFETY: the handle is this process's open standard handle. A
        // handle that refuses the change is passed on as before.
        let _ = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    }
}

pub fn detach_self() -> io::Result<()> {
    // `CREATE_NEW_PROCESS_GROUP` turned Ctrl+C off in this process, and the
    // programs its sessions run would inherit that: Ctrl+C typed into a
    // session would not stop them. Turned back on, it reaches only them,
    // since this process has no console.
    // SAFETY: a null handler with FALSE only sets this process's flag.
    let ctrl_c = check(unsafe { SetConsoleCtrlHandler(None, 0) });
    // SAFETY: FreeConsole takes no arguments.
    let freed = match check(unsafe { FreeConsole() }) {
        // A process started without a console has nothing to detach from.
        Err(error) if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER_CODE) => Ok(()),
        other => other,
    };
    ctrl_c.and(freed)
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
