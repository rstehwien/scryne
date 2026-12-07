//! Windows adapters: pseudoconsole terminals in job objects, DACL-protected
//! storage, handle-based file identity and detached launch.

pub mod fs;
pub mod launch;
pub mod pty;
pub mod storage;

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;

/// `text` as a NUL-terminated UTF-16 string.
pub fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// The last OS error when a Win32 call returned `FALSE`.
pub fn check(ok: windows_sys::core::BOOL) -> io::Result<()> {
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// This machine's name, as Windows sets it for every process; empty when
/// it is not set.
pub fn host_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}
