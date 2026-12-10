//! Where the daemon keeps its settings, state and endpoint descriptor, by
//! platform, with the `SCRYNED_*` overrides.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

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
        Ok(Self { settings, state, runtime, test_trash })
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
    Ok(config.join("scryned").join("settings.jsonc"))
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
    Ok(known(env, "APPDATA")?.join("scryned").join("settings.jsonc"))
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
        assert_eq!(p.settings, PathBuf::from("/h/.config/scryned/settings.jsonc"));
        assert_eq!(p.descriptor(), PathBuf::from("/s/run/endpoint.json"));
        assert!(paths(&[("HOME", "/h"), ("SCRYNED_RUNTIME_DIR", "run")]).is_err());
        assert_eq!(paths(&[("HOME", "/h"), ("SCRYNED_RUNTIME_DIR", "/r")]).unwrap().runtime, PathBuf::from("/r"));
        assert_eq!(p.test_trash, None, "the platform Trash unless a test names one");
        let trash = paths(&[("HOME", "/h"), ("SCRYNED_TEST_TRASH_DIR", "/t")]).unwrap().test_trash;
        assert_eq!(trash, Some(PathBuf::from("/t")));
        assert!(paths(&[("HOME", "/h"), ("SCRYNED_TEST_TRASH_DIR", "t")]).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_defaults_follow_xdg() {
        let p = paths(&[("HOME", "/h"), ("XDG_STATE_HOME", "/x")]).unwrap();
        assert_eq!(p.state, PathBuf::from("/x/scryned"));
        assert_eq!(paths(&[("HOME", "/h")]).unwrap().state, PathBuf::from("/h/.local/state/scryned"));
    }
}
