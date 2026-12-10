//! Protocol names and locations to native paths, and back.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

use scryne_protocol::types::{Name, NameEncoding, base64url, base64url_decode};

/// The native component a name encodes, refusing empty, NUL, separators,
/// `.` and `..`, and encodings of the other platform.
pub fn native(name: &Name) -> Result<OsString, String> {
    let component = match name.encoding {
        NameEncoding::Utf8 => OsString::from(&name.value),
        NameEncoding::UnixBytes => unix_bytes(&name.value)?,
        NameEncoding::WindowsUtf16le => windows_utf16(&name.value)?,
    };
    let text = component.to_string_lossy();
    if text.is_empty()
        || text == "."
        || text == ".."
        || text.contains(['\0', '/'])
        || (cfg!(windows) && text.contains('\\'))
    {
        return Err(format!("{:?} is not a single path component", name.value));
    }
    Ok(component)
}

#[cfg(unix)]
fn unix_bytes(value: &str) -> Result<OsString, String> {
    use std::os::unix::ffi::OsStringExt;
    base64url_decode(value).map(OsString::from_vec).ok_or_else(|| "a unix-bytes name is not base64url".into())
}

#[cfg(not(unix))]
fn unix_bytes(_: &str) -> Result<OsString, String> {
    Err("unix-bytes names are not native on this daemon".into())
}

#[cfg(windows)]
fn windows_utf16(value: &str) -> Result<OsString, String> {
    use std::os::windows::ffi::OsStringExt;
    let bytes = base64url_decode(value)
        .filter(|bytes| bytes.len() % 2 == 0)
        .ok_or("a windows-utf16le name is not base64url")?;
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    Ok(OsString::from_wide(&units))
}

#[cfg(not(windows))]
fn windows_utf16(_: &str) -> Result<OsString, String> {
    Err("windows-utf16le names are not native on this daemon".into())
}

/// The name of a native component: UTF-8 when it is, raw bytes otherwise.
pub fn name(component: &OsStr) -> Name {
    match component.to_str() {
        Some(text) => Name::utf8(text),
        None => raw(component),
    }
}

#[cfg(unix)]
fn raw(component: &OsStr) -> Name {
    use std::os::unix::ffi::OsStrExt;
    Name { encoding: NameEncoding::UnixBytes, value: base64url(component.as_bytes()) }
}

#[cfg(windows)]
fn raw(component: &OsStr) -> Name {
    use std::os::windows::ffi::OsStrExt;
    let bytes: Vec<u8> = component.encode_wide().flat_map(u16::to_le_bytes).collect();
    Name { encoding: NameEncoding::WindowsUtf16le, value: base64url(&bytes) }
}

/// `root` joined with each segment.
pub fn join(root: &Path, segments: &[Name]) -> Result<PathBuf, String> {
    let mut path = root.to_path_buf();
    for segment in segments {
        let component = native(segment)?;
        // A component that parses as anything but a plain name (a drive
        // prefix, say) would leave the root.
        if !matches!(Path::new(&component).components().next(), Some(Component::Normal(_))) {
            return Err(format!("{:?} is not a single path component", segment.value));
        }
        path.push(component);
    }
    Ok(path)
}

/// A native path as text for daemon state: base64url of its raw bytes, or
/// of its UTF-16LE code units on Windows.
#[cfg(unix)]
pub fn encode_path(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    base64url(path.as_os_str().as_bytes())
}

#[cfg(windows)]
pub fn encode_path(path: &Path) -> String {
    use std::os::windows::ffi::OsStrExt;
    let bytes: Vec<u8> = path.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect();
    base64url(&bytes)
}

#[cfg(unix)]
pub fn decode_path(text: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    base64url_decode(text).map(|bytes| PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(windows)]
pub fn decode_path(text: &str) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let bytes = base64url_decode(text).filter(|bytes| bytes.len() % 2 == 0)?;
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    Some(PathBuf::from(OsString::from_wide(&units)))
}

/// How a path reads to a person: without Windows' `\\?\` prefix.
pub fn display(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text.strip_prefix(r"\\?\").map_or(text.clone(), str::to_string),
    }
}

/// The daemon user's home: `HOME`, else `USERPROFILE`, else the
/// system's answer, as launch profiles expand `~`.
pub fn home() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
}

/// A user-typed native path with a leading `~`, `~/` or, on Windows,
/// `~\` turned into `home`; any other path, `~user` among them, as typed.
/// With no home a `~` path stays as typed, which is not absolute.
pub fn home_expanded(path: &str, home: Option<&Path>) -> PathBuf {
    let Some(home) = home else { return PathBuf::from(path) };
    if path == "~" {
        return home.to_path_buf();
    }
    let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    match path.strip_prefix('~') {
        Some(rest) if rest.starts_with(separators) => home.join(rest.trim_start_matches(separators)),
        _ => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_are_single_and_round_trip() {
        assert_eq!(native(&Name::utf8("notes.md")).unwrap(), OsString::from("notes.md"));
        for bad in ["", ".", "..", "a/b", "a\0b"] {
            assert!(native(&Name::utf8(bad)).is_err(), "{bad:?}");
        }
        let joined = join(Path::new("/r"), &[Name::utf8("a"), Name::utf8("b.txt")]).unwrap();
        assert_eq!(joined, PathBuf::from("/r/a/b.txt"));
        assert_eq!(name(OsStr::new("plain")), Name::utf8("plain"));
    }

    #[test]
    fn a_leading_tilde_is_the_home() {
        let home = Path::new("/home/u");
        assert_eq!(home_expanded("~", Some(home)), PathBuf::from("/home/u"));
        assert_eq!(home_expanded("~/src/scryne", Some(home)), Path::new("/home/u").join("src/scryne"));
        assert_eq!(home_expanded("~//src", Some(home)), Path::new("/home/u").join("src"));
        for kept in ["/srv/~/x", "~user/src", "~src", "/abs"] {
            assert_eq!(home_expanded(kept, Some(home)), PathBuf::from(kept), "{kept}");
        }
        assert_eq!(home_expanded("~/src", None), PathBuf::from("~/src"));
        assert_eq!(home_expanded(r"~\src", Some(home)) == Path::new("/home/u").join("src"), cfg!(windows));
    }

    #[cfg(unix)]
    #[test]
    fn raw_unix_bytes_survive() {
        use std::os::unix::ffi::OsStrExt;
        let component = OsStr::from_bytes(b"caf\xe9");
        let named = name(component);
        assert_eq!(named.encoding, NameEncoding::UnixBytes);
        assert_eq!(native(&named).unwrap(), component);
    }
}
