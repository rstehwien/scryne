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

#[cfg(target_os = "macos")]
pub fn case_sensitive(dir: &Path) -> io::Result<bool> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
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
}
