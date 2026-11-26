//! Protected daemon state on Unix: directories mode 0700 and files mode
//! 0600, owned by this user, checked on opened handles, never through a
//! symbolic link.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

fn uid() -> u32 {
    // SAFETY: getuid cannot fail.
    unsafe { libc::getuid() }
}

fn unsafe_storage(path: &Path, why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, format!("{} is not safe storage: {why}", path.display()))
}

pub fn private_dir(dir: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        }
        Err(error) => return Err(error),
        Ok(meta) if meta.file_type().is_symlink() => return Err(unsafe_storage(dir, "it is a symbolic link")),
        Ok(_) => {}
    }
    // Checked and tightened through a handle on the directory itself.
    let handle = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(dir)?;
    let meta = handle.metadata()?;
    if meta.uid() != uid() {
        return Err(unsafe_storage(dir, "another user owns it"));
    }
    if meta.mode() & 0o777 != 0o700 {
        handle.set_permissions(fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| unsafe_storage(path, "it has no parent directory"))?;
    private_dir(dir)?;
    let name = path.file_name().ok_or_else(|| unsafe_storage(path, "it has no file name"))?;
    let mut temp_name = name.to_os_string();
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp = dir.join(temp_name);
    let result = (|| {
        let mut file =
            OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub fn read_private(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path).map_err(|error| {
        if error.raw_os_error() == Some(libc::ELOOP) { unsafe_storage(path, "it is a symbolic link") } else { error }
    })?;
    check_file(path, &file)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn check_file(path: &Path, file: &File) -> io::Result<()> {
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(unsafe_storage(path, "it is not a regular file"));
    }
    if meta.uid() != uid() {
        return Err(unsafe_storage(path, "another user owns it"));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(unsafe_storage(path, "other users can read or write it"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("scryned-storage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn private_files_round_trip_with_0600_in_a_0700_directory() {
        let dir = scratch("round");
        let path = dir.join("state").join("store.json");
        write_private(&path, b"{}").unwrap();
        assert_eq!(read_private(&path).unwrap(), b"{}");
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(path.parent().unwrap()).unwrap().mode() & 0o777, 0o700);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn open_modes_and_links_fail_closed() {
        let dir = scratch("unsafe");
        let path = dir.join("store.json");
        write_private(&path, b"x").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(read_private(&path).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        let link = dir.join("link.json");
        symlink(&path, &link).unwrap();
        assert_eq!(read_private(&link).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        let linked_dir = scratch("unsafe-dir");
        symlink(&dir, &linked_dir).unwrap();
        assert_eq!(private_dir(&linked_dir).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        fs::remove_file(&linked_dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_loose_directory_is_tightened() {
        let dir = scratch("loose");
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&dir).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
        fs::remove_dir_all(&dir).unwrap();
    }
}
