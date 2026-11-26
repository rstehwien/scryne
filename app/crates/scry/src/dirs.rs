//! The client's own directories, under `scryne`, separate from the daemon's
//! `scryned` directories. `SCRYNE_CLIENT_DIR` puts both in one directory.

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientDirs {
    /// Connection profiles.
    pub config: PathBuf,
    /// Secrets kept in a protected file, and pending-operation records.
    pub state: PathBuf,
}

impl ClientDirs {
    pub fn from_env() -> io::Result<Self> {
        Self::resolve(&|name| std::env::var_os(name))
    }

    pub fn resolve(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<Self> {
        match env("SCRYNE_CLIENT_DIR").filter(|value| !value.is_empty()).map(PathBuf::from) {
            Some(dir) if dir.is_relative() => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("SCRYNE_CLIENT_DIR must be an absolute path, not {}", dir.display()),
            )),
            Some(dir) => Ok(Self { config: dir.clone(), state: dir }),
            None => defaults(env),
        }
    }
}

fn absolute(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    env(name).map(PathBuf::from).filter(|path| path.is_absolute())
}

fn missing(name: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("{name} is not an absolute path"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn defaults(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<ClientDirs> {
    let home = || absolute(env, "HOME").ok_or_else(|| missing("HOME"));
    let config = match absolute(env, "XDG_CONFIG_HOME") {
        Some(config) => config,
        None => home()?.join(".config"),
    };
    let state = match absolute(env, "XDG_STATE_HOME") {
        Some(state) => state,
        None => home()?.join(".local").join("state"),
    };
    Ok(ClientDirs { config: config.join("scryne"), state: state.join("scryne") })
}

#[cfg(target_os = "macos")]
fn defaults(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<ClientDirs> {
    let dir = absolute(env, "HOME").ok_or_else(|| missing("HOME"))?.join("Library/Application Support/scryne");
    Ok(ClientDirs { config: dir.clone(), state: dir })
}

#[cfg(windows)]
fn defaults(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<ClientDirs> {
    let config = absolute(env, "APPDATA").ok_or_else(|| missing("APPDATA"))?.join("scryne");
    let state = absolute(env, "LOCALAPPDATA").ok_or_else(|| missing("LOCALAPPDATA"))?.join("scryne");
    Ok(ClientDirs { config, state })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| OsString::from(value))
    }

    /// An absolute path on the OS the test runs on.
    const ABSOLUTE: &str = if cfg!(windows) { r"C:\c" } else { "/c" };

    #[test]
    fn the_override_must_be_absolute() {
        let dirs = ClientDirs::resolve(&env(&[("SCRYNE_CLIENT_DIR", ABSOLUTE), ("HOME", "/h")])).unwrap();
        assert_eq!(dirs, ClientDirs { config: ABSOLUTE.into(), state: ABSOLUTE.into() });
        assert!(ClientDirs::resolve(&env(&[("SCRYNE_CLIENT_DIR", "c")])).is_err());
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn xdg_values_and_fallbacks() {
        let dirs = ClientDirs::resolve(&env(&[("HOME", "/h"), ("XDG_STATE_HOME", "relative")])).unwrap();
        assert_eq!(dirs.config, PathBuf::from("/h/.config/scryne"));
        assert_eq!(dirs.state, PathBuf::from("/h/.local/state/scryne"), "a relative XDG value is ignored");
    }
}
