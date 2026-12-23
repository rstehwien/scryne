//! Protected daemon state on Windows: this user owns every directory and
//! file, and a protected DACL grants access to this user's SID alone.
//! Checks run on opened handles, and a reparse point fails closed.

use std::ffi::{OsStr, OsString, c_void};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_FILE_OBJECT, SetSecurityInfo,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetSecurityDescriptorDacl,
    GetTokenInformation, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    READ_CONTROL, WRITE_DAC, WRITE_OWNER,
};
use windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use super::{check, wide};

fn unsafe_storage(path: &Path, why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, format!("{} is not safe storage: {why}", path.display()))
}

/// This process's user SID, in a buffer that owns it.
struct User(Vec<u64>);

impl User {
    fn current() -> io::Result<Self> {
        let mut token: HANDLE = null_mut();
        // SAFETY: the out pointer is valid; the token is owned below.
        check(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) })?;
        // SAFETY: OpenProcessToken returned an open handle.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut bytes = 0u32;
        // SAFETY: a null buffer asks for the size; this call fails by design.
        unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &raw mut bytes) };
        let mut buffer = vec![0u64; usize::try_from(bytes).expect("a u32 fits usize").div_ceil(8)];
        // SAFETY: the buffer holds `bytes` bytes, aligned for TOKEN_USER.
        check(unsafe {
            GetTokenInformation(token.as_raw_handle(), TokenUser, buffer.as_mut_ptr().cast(), bytes, &raw mut bytes)
        })?;
        Ok(Self(buffer))
    }

    fn sid(&self) -> PSID {
        // SAFETY: GetTokenInformation filled the buffer with a TOKEN_USER
        // whose SID points inside it.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }

    fn sid_string(&self) -> io::Result<String> {
        let mut text = null_mut();
        // SAFETY: the SID is valid; the string is freed below.
        check(unsafe { ConvertSidToStringSidW(self.sid(), &raw mut text) })?;
        // SAFETY: ConvertSidToStringSidW returned a NUL-terminated string.
        let string = unsafe {
            let mut length = 0;
            while *text.add(length) != 0 {
                length += 1;
            }
            OsString::from_wide(std::slice::from_raw_parts(text, length))
        };
        // SAFETY: the string came from LocalAlloc.
        unsafe { LocalFree(text.cast()) };
        Ok(string.to_string_lossy().into_owned())
    }

    fn is(&self, sid: PSID) -> bool {
        // SAFETY: both SIDs are valid.
        !sid.is_null() && unsafe { EqualSid(self.sid(), sid) } != 0
    }
}

/// A security descriptor from SDDL, freed on drop.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn from_sddl(sddl: &str) -> io::Result<Self> {
        let mut descriptor = null_mut();
        // SAFETY: the string is NUL-terminated; the descriptor is freed on drop.
        check(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(OsStr::new(sddl)).as_ptr(),
                SDDL_REVISION_1,
                &raw mut descriptor,
                null_mut(),
            )
        })?;
        Ok(Self(descriptor))
    }

    fn dacl(&self) -> io::Result<*mut ACL> {
        let (mut present, mut defaulted, mut dacl) = (0, 0, null_mut());
        // SAFETY: the descriptor is valid; the DACL points inside it.
        check(unsafe { GetSecurityDescriptorDacl(self.0, &raw mut present, &raw mut dacl, &raw mut defaulted) })?;
        Ok(dacl)
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: the descriptor came from LocalAlloc.
        unsafe { LocalFree(self.0) };
    }
}

/// Makes this user the owner of `handle` and its only grantee.
fn protect(handle: HANDLE, user: &User, directory: bool) -> io::Result<()> {
    let inherit = if directory { "OICI" } else { "" };
    let descriptor = Descriptor::from_sddl(&format!("D:P(A;{inherit};FA;;;{})", user.sid_string()?))?;
    // SAFETY: the handle was opened with WRITE_DAC and WRITE_OWNER; the SID
    // and DACL are valid for the call.
    let error = unsafe {
        SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            user.sid(),
            null_mut(),
            descriptor.dacl()?,
            null(),
        )
    };
    if error == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(i32::try_from(error).unwrap_or(i32::MAX))) }
}

/// Makes the directory `path`, this user its owner and only grantee from
/// the moment it exists. Set afterwards, another starter making the same
/// directory at once could find it the Administrators' first, as an
/// elevated token makes a new directory, and refuse it.
fn create_private_dir(path: &Path, user: &User) -> io::Result<()> {
    let sid = user.sid_string()?;
    let descriptor = Descriptor::from_sddl(&format!("O:{sid}D:P(A;OICI;FA;;;{sid})"))?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).expect("SECURITY_ATTRIBUTES is a few bytes"),
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    // SAFETY: the path is NUL-terminated and the descriptor lives through
    // the call.
    check(unsafe { CreateDirectoryW(wide(path.as_os_str()).as_ptr(), &raw const attributes) })
}

/// Fails unless this user owns `handle` and every grant names only them.
fn check_private(path: &Path, handle: HANDLE, user: &User) -> io::Result<()> {
    let (mut owner, mut dacl, mut descriptor) = (null_mut(), null_mut(), null_mut());
    // SAFETY: the handle was opened with READ_CONTROL; the descriptor is
    // freed below and owner and DACL point inside it.
    let error = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &raw mut owner,
            null_mut(),
            &raw mut dacl,
            null_mut(),
            &raw mut descriptor,
        )
    };
    if error != 0 {
        return Err(io::Error::from_raw_os_error(i32::try_from(error).unwrap_or(i32::MAX)));
    }
    let descriptor = Descriptor(descriptor);
    let verdict = if !user.is(owner) {
        Err(unsafe_storage(path, "another user owns it"))
    } else if dacl.is_null() {
        Err(unsafe_storage(path, "it has no access control list"))
    } else {
        grants_only(path, dacl, user)
    };
    drop(descriptor);
    verdict
}

fn grants_only(path: &Path, dacl: *mut ACL, user: &User) -> io::Result<()> {
    // SAFETY: the DACL is valid while its descriptor lives.
    let count = unsafe { (*dacl).AceCount };
    for index in 0..u32::from(count) {
        let mut ace: *mut c_void = null_mut();
        // SAFETY: the index is below the ACE count.
        check(unsafe { GetAce(dacl, index, &raw mut ace) })?;
        let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
        // SAFETY: every ACE starts with its header; an allowed ACE's SID
        // starts at SidStart.
        let (kind, sid) = unsafe { ((*ace).Header.AceType, (&raw mut (*ace).SidStart).cast::<c_void>()) };
        if u32::from(kind) == ACCESS_ALLOWED_ACE_TYPE && !user.is(sid) {
            return Err(unsafe_storage(path, "other users can use it"));
        }
        if u32::from(kind) > 1 {
            return Err(unsafe_storage(path, "its access control list has entries this check cannot read"));
        }
    }
    Ok(())
}

fn open_dir(dir: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(READ_CONTROL | WRITE_DAC | WRITE_OWNER)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)
}

fn not_a_link(path: &Path, file: &File) -> io::Result<()> {
    if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(unsafe_storage(path, "it is a link or reparse point"));
    }
    Ok(())
}

/// `dir` and those of its ancestors that do not exist yet, innermost first.
fn missing_dirs(dir: &Path) -> io::Result<Vec<&Path>> {
    let mut missing = Vec::new();
    for path in dir.ancestors().filter(|path| !path.as_os_str().is_empty()) {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => missing.push(path),
            Err(error) => return Err(error),
            Ok(_) => break,
        }
    }
    Ok(missing)
}

pub fn private_dir(dir: &Path) -> io::Result<()> {
    let user = User::current()?;
    // Every directory made here is made this user's: an elevated token
    // makes a new directory the Administrators', and the daemon refuses a
    // state directory another owner has. One made meanwhile by another
    // starter is checked below like any existing one.
    let mut created = false;
    for path in missing_dirs(dir)?.into_iter().rev() {
        match create_private_dir(path, &user) {
            Ok(()) => created |= path == dir,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    let handle = open_dir(dir)?;
    not_a_link(dir, &handle)?;
    // Opening for backup semantics opens files as well.
    if !handle.metadata()?.is_dir() {
        return Err(unsafe_storage(dir, "it is not a directory"));
    }
    if !created {
        // An existing directory must already be this user's; its DACL is
        // then tightened, like a Unix mode.
        let (mut owner, mut descriptor) = (null_mut(), null_mut());
        // SAFETY: the handle has READ_CONTROL; the descriptor is freed below.
        let error = unsafe {
            GetSecurityInfo(
                handle.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &raw mut owner,
                null_mut(),
                null_mut(),
                null_mut(),
                &raw mut descriptor,
            )
        };
        if error != 0 {
            return Err(io::Error::from_raw_os_error(i32::try_from(error).unwrap_or(i32::MAX)));
        }
        let descriptor = Descriptor(descriptor);
        let mine = user.is(owner);
        drop(descriptor);
        if !mine {
            return Err(unsafe_storage(dir, "another user owns it"));
        }
    }
    protect(handle.as_raw_handle(), &user, true)
}

pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| unsafe_storage(path, "it has no parent directory"))?;
    private_dir(dir)?;
    let user = User::current()?;
    let name = path.file_name().ok_or_else(|| unsafe_storage(path, "it has no file name"))?;
    let mut temp_name = name.to_os_string();
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp = dir.join(temp_name);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .access_mode(GENERIC_WRITE | READ_CONTROL | WRITE_DAC | WRITE_OWNER)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&temp)?;
        protect(file.as_raw_handle(), &user, false)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

pub fn read_private(path: &Path) -> io::Result<Vec<u8>> {
    let user = User::current()?;
    let mut file = OpenOptions::new()
        .access_mode(GENERIC_READ | READ_CONTROL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    not_a_link(path, &file)?;
    if !file.metadata()?.is_file() {
        return Err(unsafe_storage(path, "it is not a regular file"));
    }
    check_private(path, file.as_raw_handle(), &user)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_files_round_trip_and_grant_only_this_user() {
        let dir = std::env::temp_dir().join(format!("scryned-storage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("state").join("store.json");
        write_private(&path, b"{}").unwrap();
        assert_eq!(read_private(&path).unwrap(), b"{}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_directory_private_dir_makes_is_this_users() {
        // As `scryned start` makes the runtime directory, then the daemon
        // checks the state directory above it. Under an elevated token the
        // middle one was the Administrators'.
        let dir = std::env::temp_dir().join(format!("scryned-private-dir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let user = User::current().unwrap();
        private_dir(&dir.join("state").join("run")).unwrap();
        for made in [dir.clone(), dir.join("state"), dir.join("state").join("run")] {
            let handle = open_dir(&made).unwrap();
            check_private(&made, handle.as_raw_handle(), &user).unwrap();
        }
        private_dir(&dir.join("state")).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_is_not_a_private_directory() {
        let dir = std::env::temp_dir().join(format!("scryned-private-file-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        private_dir(&dir).unwrap();
        let file = dir.join("state");
        fs::write(&file, b"kept").unwrap();
        assert!(private_dir(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"kept");
        fs::remove_dir_all(&dir).unwrap();
    }
}
