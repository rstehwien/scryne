//! Filesystem publication and identity on Windows.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FILE_CASE_SENSITIVE_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FileBasicInfo, FileCaseSensitiveInfo, GetFileInformationByHandle,
    GetFileInformationByHandleEx, GetFinalPathNameByHandleW, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows_sys::Win32::System::SystemServices::FILE_CS_FLAG_CASE_SENSITIVE_DIR;

use super::{check, wide};
use crate::platform::Stamp;

/// 100-nanosecond intervals from 1601 to 1970.
const EPOCH_TICKS: i128 = 116_444_736_000_000_000;

fn nanos(ticks: i64) -> i128 {
    (i128::from(ticks) - EPOCH_TICKS) * 100
}

fn info_ex<T>(file: &File, class: i32) -> io::Result<T> {
    // SAFETY: T is plain data the call fills.
    let mut info: T = unsafe { std::mem::zeroed() };
    let size = u32::try_from(size_of::<T>()).expect("the structure is small");
    // SAFETY: the pointer and size describe `info`.
    check(unsafe {
        GetFileInformationByHandleEx(file.as_raw_handle(), class, (&raw mut info).cast::<c_void>(), size)
    })?;
    Ok(info)
}

pub fn stamp(file: &File) -> io::Result<Stamp> {
    // SAFETY: the structure is plain data the call fills.
    let mut identity: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open and the out pointer valid.
    check(unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut identity) })?;
    let basic: FILE_BASIC_INFO = info_ex(file, FileBasicInfo)?;
    Ok(Stamp {
        length: u64::from(identity.nFileSizeHigh) << 32 | u64::from(identity.nFileSizeLow),
        modified: nanos(basic.LastWriteTime),
        changed: nanos(basic.ChangeTime),
        native_id: format!(
            "{:x}:{:x}",
            identity.dwVolumeSerialNumber,
            u64::from(identity.nFileIndexHigh) << 32 | u64::from(identity.nFileIndexLow)
        ),
    })
}

/// A move without `MOVEFILE_REPLACE_EXISTING` fails when any entry, even a
/// dangling link, has the target's name.
pub fn publish_create(staged: &Path, target: &Path) -> io::Result<()> {
    // SAFETY: both strings are NUL-terminated.
    check(unsafe {
        MoveFileExW(wide(staged.as_os_str()).as_ptr(), wide(target.as_os_str()).as_ptr(), MOVEFILE_WRITE_THROUGH)
    })
}

/// As [`publish_create`], for a file, a folder or a link: the move fails
/// when any entry has the name, and across volumes.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    // SAFETY: both strings are NUL-terminated.
    check(unsafe {
        MoveFileExW(wide(from.as_os_str()).as_ptr(), wide(to.as_os_str()).as_ptr(), MOVEFILE_WRITE_THROUGH)
    })
    .map_err(|error| match error.raw_os_error() {
        // ERROR_NOT_SAME_DEVICE
        Some(17) => io::Error::new(io::ErrorKind::CrossesDevices, error.to_string()),
        _ => error,
    })
}

/// A file, or a link removed as itself: a link to a folder is removed as a
/// directory entry.
pub fn remove_entry(path: &Path, meta: &std::fs::Metadata) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    // FILE_ATTRIBUTE_DIRECTORY
    if meta.file_type().is_symlink() && meta.file_attributes() & 0x10 != 0 {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// A link with the same target text, to a folder when the link is one.
/// Creating it needs the privilege or developer mode Windows asks for.
pub fn copy_link(link: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    let target = std::fs::read_link(link)?;
    // FILE_ATTRIBUTE_DIRECTORY
    if std::fs::symlink_metadata(link)?.file_attributes() & 0x10 != 0 {
        std::os::windows::fs::symlink_dir(target, to)
    } else {
        std::os::windows::fs::symlink_file(target, to)
    }
}

pub fn handle_path(file: &File) -> io::Result<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buffer = vec![0u16; 32_768];
    let size = u32::try_from(buffer.len()).expect("the buffer is small");
    // SAFETY: the handle is open and the buffer holds `size` code units.
    let written = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), buffer.as_mut_ptr(), size, 0) };
    let written = usize::try_from(written).expect("a u32 fits usize");
    if written == 0 || written >= buffer.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(std::ffi::OsString::from_wide(&buffer[..written]).into())
}

/// The identity of the entry itself: a reparse point is opened, not
/// followed.
pub fn entry_id(path: &Path) -> io::Result<String> {
    let handle = OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    Ok(stamp(&handle)?.native_id)
}

/// Keeps the read-only attribute; the replacement inherits the directory's
/// access control.
pub fn preserve(file: &File, like: &std::fs::Metadata) -> io::Result<()> {
    file.set_permissions(like.permissions())
}

/// NTFS directories are case-insensitive unless marked otherwise; a volume
/// that cannot say is treated as case-insensitive.
pub fn case_sensitive(dir: &Path) -> io::Result<bool> {
    let handle = OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(dir)?;
    Ok(info_ex::<FILE_CASE_SENSITIVE_INFO>(&handle, FileCaseSensitiveInfo)
        .is_ok_and(|info| info.Flags & FILE_CS_FLAG_CASE_SENSITIVE_DIR != 0))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::platform::{publish_create, publish_replace};

    #[test]
    fn create_never_replaces_and_replace_does() {
        let dir = std::env::temp_dir().join(format!("scryned-fs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (staged, target) = (dir.join("staged"), dir.join("target"));
        fs::write(&staged, b"new").unwrap();
        fs::write(&target, b"old").unwrap();
        assert_eq!(publish_create(&staged, &target).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        fs::remove_file(&target).unwrap();
        publish_create(&staged, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        fs::write(&staged, b"newer").unwrap();
        publish_replace(&staged, &target).unwrap();
        assert_eq!(stamp(&File::open(&target).unwrap()).unwrap().length, 5);
        assert!(!case_sensitive(&dir).unwrap());
        fs::create_dir(dir.join("folder")).unwrap();
        let error = crate::platform::rename_new(&dir.join("target"), &dir.join("folder")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        crate::platform::rename_new(&dir.join("folder"), &dir.join("renamed")).unwrap();
        crate::platform::rename_case(&dir.join("renamed"), &dir.join("Renamed")).unwrap();
        let names: Vec<_> = fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert!(names.contains(&"Renamed".into()), "{names:?}");
        crate::platform::remove(&dir.join("Renamed")).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
