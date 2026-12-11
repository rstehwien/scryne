//! Unix adapters: PTYs and process groups, mode-protected storage, and
//! `setsid` launch. Linux and macOS share them.

pub mod fs;
pub mod launch;
pub mod pty;
pub mod storage;

/// This machine's name, as `gethostname` gives it; empty when it cannot be
/// read.
pub fn host_name() -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: gethostname writes at most `buffer.len()` bytes into it.
    if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } != 0 {
        return String::new();
    }
    let end = buffer.iter().position(|&byte| byte == 0).unwrap_or(buffer.len());
    String::from_utf8_lossy(&buffer[..end]).into_owned()
}

/// Whether the daemon's user is logged in at this Mac's screen: it owns
/// `/dev/console`, as the user of the GUI session on the console does.
#[cfg(target_os = "macos")]
pub fn desktop_session() -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    std::fs::metadata("/dev/console").is_ok_and(|meta| meta.uid() == uid)
}

/// Elsewhere on Unix the display variables decide, not this.
#[cfg(not(target_os = "macos"))]
pub fn desktop_session() -> bool {
    true
}
