//! Windows adapters: pseudoconsole terminals in job objects, DACL-protected
//! storage, handle-based file identity and detached launch.

pub mod desktop;
pub mod fs;
pub mod launch;
pub mod pty;
pub mod storage;

pub use desktop::desktop_session;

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

/// This machine's DNS host name, the one shells put in their directory
/// reports; `COMPUTERNAME` when Windows cannot give it, and empty when
/// neither is there.
pub fn host_name() -> String {
    dns_host_name().unwrap_or_else(|_| std::env::var("COMPUTERNAME").unwrap_or_default())
}

/// `GetComputerNameExW(ComputerNameDnsHostname)`: asked once for the size,
/// then for the name.
fn dns_host_name() -> io::Result<String> {
    use windows_sys::Win32::System::SystemInformation::{ComputerNameDnsHostname, GetComputerNameExW};
    let mut size = 0u32;
    // SAFETY: with a null buffer and a size of 0 the call writes nothing but
    // the size the name needs, NUL included, to `size`.
    let _ = unsafe { GetComputerNameExW(ComputerNameDnsHostname, std::ptr::null_mut(), &raw mut size) };
    let units = usize::try_from(size).map_err(|_| io::Error::other("the host name's size does not fit in memory"))?;
    if units == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0u16; units];
    // SAFETY: `buffer` holds `size` UTF-16 units, the most the call writes;
    // on success it sets `size` to the name's length without the NUL.
    check(unsafe { GetComputerNameExW(ComputerNameDnsHostname, buffer.as_mut_ptr(), &raw mut size) })?;
    let length =
        usize::try_from(size).map_err(|_| io::Error::other("the host name's length does not fit in memory"))?;
    buffer.truncate(length);
    if buffer.is_empty() {
        return Err(io::Error::other("Windows gave an empty DNS host name"));
    }
    Ok(String::from_utf16_lossy(&buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `hostname.exe` prints the DNS host name, which shells report; it is
    /// neither the `NetBIOS` name `COMPUTERNAME` holds nor capped at 15
    /// characters.
    #[test]
    fn the_host_name_is_the_one_hostname_prints() {
        let printed = std::process::Command::new("hostname.exe").output().unwrap();
        assert!(printed.status.success());
        let printed = String::from_utf8_lossy(&printed.stdout).trim().to_string();
        assert_ne!(printed, "");
        assert_eq!(dns_host_name().unwrap(), printed);
        assert_eq!(host_name(), printed);
    }
}
