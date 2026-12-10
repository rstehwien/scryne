//! Filesystem publication and identity on Unix.

use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::platform::Stamp;

pub fn stamp(file: &File) -> io::Result<Stamp> {
    let meta = file.metadata()?;
    let nanos = |secs: i64, nsec: i64| i128::from(secs) * 1_000_000_000 + i128::from(nsec);
    Ok(Stamp {
        length: meta.len(),
        modified: nanos(meta.mtime(), meta.mtime_nsec()),
        changed: nanos(meta.ctime(), meta.ctime_nsec()),
        native_id: format!("{:x}:{:x}", meta.dev(), meta.ino()),
    })
}

/// A hard link fails when anything, even a dangling link, has the name; the
/// staged name is then removed.
pub fn publish_create(staged: &Path, target: &Path) -> io::Result<()> {
    match std::fs::hard_link(staged, target) {
        Ok(()) => std::fs::remove_file(staged),
        Err(error) if matches!(error.raw_os_error(), Some(libc::EPERM | libc::EOPNOTSUPP)) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("{} cannot publish without replacing: {error}", target.display()),
        )),
        Err(error) => Err(error),
    }
}

fn c_path(path: &Path) -> io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))
}

/// A filesystem that cannot rename without replacing refuses the flag.
fn no_replace_refused(to: &Path, error: &io::Error) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, format!("{} cannot be renamed without replacing: {error}", to.display()))
}

/// `renameat2` with `RENAME_NOREPLACE`: `EEXIST` for any entry at `to`,
/// even a dangling link, and `EXDEV` across filesystems.
#[cfg(target_os = "linux")]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (source, target) = (c_path(from)?, c_path(to)?);
    // SAFETY: both paths are NUL-terminated and relative to no descriptor.
    let answer = unsafe {
        libc::renameat2(libc::AT_FDCWD, source.as_ptr(), libc::AT_FDCWD, target.as_ptr(), libc::RENAME_NOREPLACE)
    };
    if answer == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP) => Err(no_replace_refused(to, &error)),
        _ => Err(error),
    }
}

/// `renamex_np` with `RENAME_EXCL`: `EEXIST` for any entry at `to` and
/// `EXDEV` across filesystems.
#[cfg(target_os = "macos")]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (source, target) = (c_path(from)?, c_path(to)?);
    // SAFETY: both paths are NUL-terminated.
    let answer = unsafe { libc::renamex_np(source.as_ptr(), target.as_ptr(), libc::RENAME_EXCL) };
    if answer == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ENOTSUP | libc::EINVAL) => Err(no_replace_refused(to, &error)),
        _ => Err(error),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn rename_new(_: &Path, to: &Path) -> io::Result<()> {
    Err(no_replace_refused(to, &io::Error::from(io::ErrorKind::Unsupported)))
}

/// A file or a link, which is removed as itself.
pub fn remove_entry(path: &Path, _: &std::fs::Metadata) -> io::Result<()> {
    std::fs::remove_file(path)
}

/// A link with the same target text.
pub fn copy_link(link: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(link)?, to)
}

#[cfg(target_os = "linux")]
pub fn handle_path(file: &File) -> io::Result<std::path::PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

#[cfg(target_os = "macos")]
pub fn handle_path(file: &File) -> io::Result<std::path::PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    let mut buffer = vec![0u8; usize::try_from(libc::PATH_MAX).expect("PATH_MAX is positive")];
    // SAFETY: F_GETPATH writes at most PATH_MAX bytes, NUL-terminated.
    let answer = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buffer.as_mut_ptr()) };
    if answer < 0 {
        return Err(io::Error::last_os_error());
    }
    let end = buffer.iter().position(|&byte| byte == 0).unwrap_or(buffer.len());
    Ok(std::ffi::OsStr::from_bytes(&buffer[..end]).into())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn handle_path(_: &File) -> io::Result<std::path::PathBuf> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "this system cannot name an open file"))
}

pub fn entry_id(path: &Path) -> io::Result<String> {
    let meta = std::fs::symlink_metadata(path)?;
    Ok(format!("{:x}:{:x}", meta.dev(), meta.ino()))
}

/// Gives a staged file the mode and owner of the file it replaces.
pub fn preserve(file: &File, like: &std::fs::Metadata) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::PermissionsExt;
    let mine = file.metadata()?;
    if (mine.uid(), mine.gid()) != (like.uid(), like.gid()) {
        // SAFETY: the descriptor is open; ownership changes need privilege
        // or a group this user is in, and refusal is reported.
        if unsafe { libc::fchown(file.as_raw_fd(), like.uid(), like.gid()) } != 0 {
            let error = io::Error::last_os_error();
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("the file's owner {}:{} cannot be kept: {error}", like.uid(), like.gid()),
            ));
        }
    }
    file.set_permissions(std::fs::Permissions::from_mode(like.mode() & 0o7777))
}

#[cfg(target_os = "macos")]
pub fn case_sensitive(dir: &Path) -> io::Result<bool> {
    let path = c_path(dir)?;
    // SAFETY: path is a valid NUL-terminated string.
    let answer = unsafe { libc::pathconf(path.as_ptr(), libc::_PC_CASE_SENSITIVE) };
    if answer < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(answer == 1)
}

#[cfg(not(target_os = "macos"))]
pub fn case_sensitive(dir: &Path) -> io::Result<bool> {
    std::fs::metadata(dir).map(|_| true)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::platform::{publish_create, publish_replace};

    #[test]
    fn create_never_replaces_anything_even_a_dangling_link() {
        let dir = std::env::temp_dir().join(format!("scryned-fs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (staged, target) = (dir.join("staged"), dir.join("target"));
        fs::write(&staged, b"new").unwrap();
        symlink(dir.join("nowhere"), &target).unwrap();
        assert_eq!(publish_create(&staged, &target).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert!(!dir.join("nowhere").exists(), "the link was not followed");
        fs::remove_file(&target).unwrap();
        publish_create(&staged, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert!(!staged.exists());
        fs::write(&staged, b"newer").unwrap();
        let before = stamp(&File::open(&target).unwrap()).unwrap();
        publish_replace(&staged, &target).unwrap();
        let after = stamp(&File::open(&target).unwrap()).unwrap();
        assert_ne!(before.native_id, after.native_id, "replacement is a new file");
        assert_eq!(after.length, 5);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rename_new_never_replaces_and_moves_links_as_links() {
        let dir = std::env::temp_dir().join(format!("scryned-rename-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("folder")).unwrap();
        fs::write(dir.join("a"), b"a").unwrap();
        fs::write(dir.join("b"), b"b").unwrap();
        symlink(dir.join("nowhere"), dir.join("dangling")).unwrap();
        for taken in ["b", "dangling", "folder"] {
            let error = crate::platform::rename_new(&dir.join("a"), &dir.join(taken)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{taken}");
        }
        assert_eq!(fs::read(dir.join("b")).unwrap(), b"b");
        crate::platform::rename_new(&dir.join("dangling"), &dir.join("moved")).unwrap();
        assert!(fs::symlink_metadata(dir.join("moved")).unwrap().file_type().is_symlink());
        crate::platform::rename_new(&dir.join("folder"), &dir.join("renamed")).unwrap();
        assert!(dir.join("renamed").is_dir());
        crate::platform::remove(&dir.join("moved")).unwrap();
        fs::write(dir.join("renamed").join("inner"), b"x").unwrap();
        symlink(dir.join("a"), dir.join("renamed").join("link")).unwrap();
        crate::platform::remove(&dir.join("renamed")).unwrap();
        assert_eq!(fs::read(dir.join("a")).unwrap(), b"a", "a link inside is not followed");
        fs::remove_dir_all(&dir).unwrap();
    }
}
