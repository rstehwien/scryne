//! The desktop session `host.open` needs: whether the daemon runs on a
//! visible window station, as an interactive logon's processes do and a
//! service's or an SSH session's do not, and `ShellExecuteW`'s `open`.

use std::io;
use std::path::Path;

use windows_sys::Win32::System::StationsAndDesktops::{
    GetProcessWindowStation, GetUserObjectInformationW, UOI_FLAGS, USEROBJECTFLAGS,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWNORMAL, WSF_VISIBLE};

use super::wide;

/// Whether this process's window station is visible: an interactive
/// desktop its windows appear on.
pub fn desktop_session() -> bool {
    // SAFETY: no arguments; the handle returned is not to be closed.
    let station = unsafe { GetProcessWindowStation() };
    if station.is_null() {
        return false;
    }
    let mut flags = USEROBJECTFLAGS { fInherit: 0, fReserved: 0, dwFlags: 0 };
    let Ok(size) = u32::try_from(std::mem::size_of::<USEROBJECTFLAGS>()) else { return false };
    let mut needed = 0u32;
    // SAFETY: `flags` is a USEROBJECTFLAGS of `size` bytes, which UOI_FLAGS
    // fills; `needed` takes the size the call wanted.
    let ok = unsafe { GetUserObjectInformationW(station, UOI_FLAGS, (&raw mut flags).cast(), size, &raw mut needed) };
    ok != 0 && flags.dwFlags & WSF_VISIBLE.unsigned_abs() != 0
}

/// `ShellExecuteW(NULL, "open", path, NULL, NULL, SW_SHOWNORMAL)`: the
/// item opens with its default application, a folder in Explorer.
pub fn shell_open(path: &Path) -> io::Result<()> {
    let verb = wide("open".as_ref());
    let file = wide(path.as_os_str());
    // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call;
    // the window, parameters and directory may be null.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // A value above 32 is success; at or below it, an error code.
    let code = result.addr();
    if code > 32 { Ok(()) } else { Err(io::Error::other(format!("ShellExecuteW failed with code {code}"))) }
}
