//! Where the daemon keeps its settings, state and endpoint descriptor, by
//! platform, with the `SCRYNED_*` overrides.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use scryne_protocol::types::Version;

use crate::launch::Dirs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub settings: PathBuf,
    pub state: PathBuf,
    pub runtime: PathBuf,
    /// For tests only: a plain folder the daemon uses as its Trash instead
    /// of the platform's, from `SCRYNED_TEST_TRASH_DIR`. A daemon a test
    /// starts never reaches the user's Trash.
    pub test_trash: Option<PathBuf>,
    /// For tests only: another protocol version the daemon claims to speak,
    /// from `SCRYNED_TEST_PROTOCOL_VERSION` (`MAJOR.MINOR`), so a test sees
    /// a mismatch without another build.
    pub test_version: Option<Version>,
    /// For tests only: a file where the daemon records each `host.open`
    /// request as a JSON line instead of opening anything, from
    /// `SCRYNED_TEST_OPENER`. A daemon a test starts never opens a window
    /// on the developer's desktop.
    pub test_opener: Option<PathBuf>,
    /// For tests only: with [`Self::test_opener`], the recorder reports no
    /// desktop session (`no-desktop`), from `SCRYNED_TEST_NO_DESKTOP` set
    /// to anything but empty, as a daemon started outside a desktop session
    /// does.
    pub test_no_desktop: bool,
}

impl Paths {
    /// The paths for this process's environment.
    pub fn from_env() -> io::Result<Self> {
        Self::resolve(&|name| std::env::var_os(name))
    }

    /// The paths given an environment lookup.
    pub fn resolve(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<Self> {
        let state = match overridden(env, "SCRYNED_STATE_DIR")? {
            Some(path) => path,
            None => default_state(env)?,
        };
        let settings = match overridden(env, "SCRYNED_CONFIG")? {
            Some(path) => path,
            None => default_settings(env)?,
        };
        let runtime = overridden(env, "SCRYNED_RUNTIME_DIR")?.unwrap_or_else(|| state.join("run"));
        let test_trash = overridden(env, "SCRYNED_TEST_TRASH_DIR")?;
        let test_version = claimed(env, "SCRYNED_TEST_PROTOCOL_VERSION")?;
        let test_opener = overridden(env, "SCRYNED_TEST_OPENER")?;
        let test_no_desktop = env("SCRYNED_TEST_NO_DESKTOP").is_some_and(|value| !value.is_empty());
        Ok(Self { settings, state, runtime, test_trash, test_version, test_opener, test_no_desktop })
    }

    pub fn descriptor(&self) -> PathBuf {
        self.runtime.join("endpoint.json")
    }

    pub fn dirs(&self) -> Dirs {
        Dirs { runtime_dir: self.runtime.clone(), state_dir: self.state.clone() }
    }
}

/// An override: unset or empty is no override; relative is an error.
fn overridden(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> io::Result<Option<PathBuf>> {
    match env(name).filter(|value| !value.is_empty()).map(PathBuf::from) {
        Some(path) if path.is_relative() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} must be an absolute path, not {}", path.display()),
        )),
        other => Ok(other),
    }
}

/// A protocol version a test names, `MAJOR.MINOR`: unset or empty is none.
fn claimed(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> io::Result<Option<Version>> {
    let Some(value) = env(name).filter(|value| !value.is_empty()) else { return Ok(None) };
    let text = value.to_string_lossy();
    let parsed = text.split_once('.').and_then(|(major, minor)| Some((major.parse().ok()?, minor.parse().ok()?)));
    match parsed {
        Some((major, minor)) => Ok(Some(Version { major, minor })),
        None => Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{name} must be MAJOR.MINOR, not {text}"))),
    }
}

/// An absolute directory from `name`, ignoring relative values as the XDG
/// base-directory rules say.
fn absolute(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    env(name).map(PathBuf::from).filter(|path| path.is_absolute())
}

#[cfg(not(windows))]
fn home(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    absolute(env, "HOME").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not an absolute path"))
}

#[cfg(not(windows))]
fn default_settings(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    let config = match absolute(env, "XDG_CONFIG_HOME") {
        Some(config) => config,
        None => home(env)?.join(".config"),
    };
    Ok(config.join("scryned").join("settings.toml"))
}

#[cfg(target_os = "macos")]
fn default_state(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    Ok(home(env)?.join("Library").join("Application Support").join("scryned"))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn default_state(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    let state = match absolute(env, "XDG_STATE_HOME") {
        Some(state) => state,
        None => home(env)?.join(".local").join("state"),
    };
    Ok(state.join("scryned"))
}

#[cfg(windows)]
fn known(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> io::Result<PathBuf> {
    absolute(env, name).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} is not set")))
}

#[cfg(windows)]
fn default_settings(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    Ok(known(env, "APPDATA")?.join("scryned").join("settings.toml"))
}

#[cfg(windows)]
fn default_state(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<PathBuf> {
    Ok(known(env, "LOCALAPPDATA")?.join("scryned"))
}

#[cfg(all(test, unix))]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn paths(vars: &[(&str, &str)]) -> io::Result<Paths> {
        let vars: HashMap<String, OsString> = vars.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        Paths::resolve(&|name| vars.get(name).cloned())
    }

    #[test]
    fn overrides_win_empty_ones_are_ignored_and_relative_ones_fail() {
        let p =
            paths(&[("HOME", "/h"), ("SCRYNED_STATE_DIR", "/s"), ("SCRYNED_CONFIG", ""), ("XDG_CONFIG_HOME", "rel")])
                .unwrap();
        assert_eq!(p.state, PathBuf::from("/s"));
        assert_eq!(p.runtime, PathBuf::from("/s/run"));
        assert_eq!(p.settings, PathBuf::from("/h/.config/scryned/settings.toml"));
        assert_eq!(p.descriptor(), PathBuf::from("/s/run/endpoint.json"));
        assert!(paths(&[("HOME", "/h"), ("SCRYNED_RUNTIME_DIR", "run")]).is_err());
        assert_eq!(paths(&[("HOME", "/h"), ("SCRYNED_RUNTIME_DIR", "/r")]).unwrap().runtime, PathBuf::from("/r"));
        assert_eq!(p.test_trash, None, "the platform Trash unless a test names one");
        let trash = paths(&[("HOME", "/h"), ("SCRYNED_TEST_TRASH_DIR", "/t")]).unwrap().test_trash;
        assert_eq!(trash, Some(PathBuf::from("/t")));
        assert!(paths(&[("HOME", "/h"), ("SCRYNED_TEST_TRASH_DIR", "t")]).is_err());
        assert_eq!(p.test_version, None, "this build's protocol version unless a test names another");
        let claimed = paths(&[("HOME", "/h"), ("SCRYNED_TEST_PROTOCOL_VERSION", "0.4")]).unwrap().test_version;
        assert_eq!(claimed, Some(Version { major: 0, minor: 4 }));
        assert!(paths(&[("HOME", "/h"), ("SCRYNED_TEST_PROTOCOL_VERSION", "4")]).is_err());
        assert_eq!(p.test_opener, None, "the host's own opener unless a test names a record file");
        let opener = paths(&[("HOME", "/h"), ("SCRYNED_TEST_OPENER", "/o.jsonl")]).unwrap().test_opener;
        assert_eq!(opener, Some(PathBuf::from("/o.jsonl")));
        assert!(paths(&[("HOME", "/h"), ("SCRYNED_TEST_OPENER", "o.jsonl")]).is_err());
        assert!(!p.test_no_desktop, "the recorder has a desktop unless a test says it has none");
        assert!(paths(&[("HOME", "/h"), ("SCRYNED_TEST_NO_DESKTOP", "1")]).unwrap().test_no_desktop);
        assert!(!paths(&[("HOME", "/h"), ("SCRYNED_TEST_NO_DESKTOP", "")]).unwrap().test_no_desktop);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_defaults_follow_xdg() {
        let p = paths(&[("HOME", "/h"), ("XDG_STATE_HOME", "/x")]).unwrap();
        assert_eq!(p.state, PathBuf::from("/x/scryned"));
        assert_eq!(paths(&[("HOME", "/h")]).unwrap().state, PathBuf::from("/h/.local/state/scryned"));
    }
}
