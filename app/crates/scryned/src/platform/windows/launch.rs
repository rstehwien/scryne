//! Detached launch on Windows: no console, its own process group, and out
//! of the launcher's job when the job allows it, so closing the terminal or
//! the IDE that ran `scryned start` does not end the daemon.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle};
use std::path::Path;

use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Console::{FreeConsole, STD_ERROR_HANDLE, SetConsoleCtrlHandler, SetStdHandle};
use windows_sys::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::{check, pty, wide};

/// A process `spawn_detached` started.
pub type Process = OwnedHandle;

/// Only logind lingers, so nothing on Windows starts the daemon in a scope.
pub fn spawn_in_scope(_exe: &Path, _args: &[&str]) -> io::Result<Process> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "systemd scopes are Linux-only"))
}

pub fn has_exited(process: &mut Process) -> io::Result<bool> {
    // SAFETY: the handle is an open process handle; a zero wait only polls.
    match unsafe { WaitForSingleObject(process.as_raw_handle(), 0) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Starts the daemon with the null device as its standard handles and no
/// other handle of this process. `Command` would pass on every inheritable
/// handle, and a pipe this process only holds, such as a script's output
/// when `powershell -File script.ps1 | ...` or `> file` runs `scryned
/// start`, would stay open while the daemon runs: the script's reader
/// would wait for the daemon to exit.
pub fn spawn_detached(exe: &Path, args: &[&str]) -> io::Result<Process> {
    let exe_text =
        exe.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the daemon's path is not Unicode"))?;
    let mut argv = vec![exe_text.to_string()];
    argv.extend(args.iter().map(|arg| (*arg).to_string()));
    let null = OpenOptions::new().read(true).write(true).open("NUL")?;
    let null_handle: HANDLE = null.as_raw_handle();
    // SAFETY: the handle is open; only this process's copy is changed.
    check(unsafe { SetHandleInformation(null_handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    let detached = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    // A job that forbids breakaway refuses the flag; the daemon then stays
    // in it, and the launcher must not kill its job on exit.
    create(exe.as_os_str(), &argv, null_handle, detached | CREATE_BREAKAWAY_FROM_JOB)
        .or_else(|_| create(exe.as_os_str(), &argv, null_handle, detached))
}

/// `CreateProcessW` with `null` as the standard handles and the only handle
/// inherited.
fn create(exe: &OsStr, argv: &[String], null: HANDLE, flags: PROCESS_CREATION_FLAGS) -> io::Result<Process> {
    let handles = [null];
    let list = AttributeList::with_handles(&handles)?;
    let application = wide(exe);
    let mut command_line = wide(OsStr::new(&pty::command_line(argv)));
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = u32::try_from(size_of::<STARTUPINFOEXW>()).expect("STARTUPINFOEXW is a few dozen bytes");
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = null;
    startup.StartupInfo.hStdOutput = null;
    startup.StartupInfo.hStdError = null;
    startup.lpAttributeList = list.as_ptr();
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid for the call: the strings are
    // NUL-terminated and the command line writable, the attribute list
    // lives until `list` drops, and `info` receives the handles.
    check(unsafe {
        CreateProcessW(
            application.as_ptr(),
            command_line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            flags | EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            std::ptr::null(),
            std::ptr::null(),
            (&raw const startup).cast(),
            &raw mut info,
        )
    })?;
    // SAFETY: CreateProcessW returned both handles open and owned by us.
    let thread = unsafe { OwnedHandle::from_raw_handle(info.hThread) };
    drop(thread);
    // SAFETY: as above.
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}

/// A `PROC_THREAD_ATTRIBUTE_LIST` that names the handles a child inherits.
/// It borrows the handle array, which must outlive it.
struct AttributeList<'a> {
    buffer: Vec<usize>,
    _handles: &'a [HANDLE],
}

impl<'a> AttributeList<'a> {
    fn with_handles(handles: &'a [HANDLE]) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: a null list asks only for the size; this call fails with
        // ERROR_INSUFFICIENT_BUFFER by design.
        let _ = unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &raw mut size) };
        // usize elements, so the list is pointer-aligned.
        let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: the buffer holds at least `size` bytes.
        check(unsafe { InitializeProcThreadAttributeList(buffer.as_mut_ptr().cast(), 1, 0, &raw mut size) })?;
        let list = Self { buffer, _handles: handles };
        let attribute = usize::try_from(PROC_THREAD_ATTRIBUTE_HANDLE_LIST).expect("an attribute ID fits in usize");
        // SAFETY: the list is initialised, and the handle array outlives it.
        check(unsafe {
            UpdateProcThreadAttribute(
                list.as_ptr(),
                0,
                attribute,
                handles.as_ptr().cast(),
                size_of_val(handles),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        })?;
        Ok(list)
    }

    fn as_ptr(&self) -> *mut core::ffi::c_void {
        self.buffer.as_ptr().cast_mut().cast()
    }
}

impl Drop for AttributeList<'_> {
    fn drop(&mut self) {
        // SAFETY: the list was initialised and is deleted once.
        unsafe { DeleteProcThreadAttributeList(self.as_ptr()) };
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
