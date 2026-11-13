//! Where a daemon keeps its files (spec 011 R6.1).
//!
//! | Directory | Linux | macOS |
//! | --- | --- | --- |
//! | state | `$XDG_STATE_HOME/scryne/`, default `~/.local/state/scryne/` | `~/Library/Application Support/scryne/` |
//! | runtime | `$XDG_RUNTIME_DIR/scryne`, else `<state>/run` | `<state>/run` |
//!
//! `$SCRYNE_STATE_DIR` and `$SCRYNE_RUNTIME_DIR` override them.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use scryne_protocol::Level;

const APP_DIR: &str = "scryne";

/// An environment lookup, so tests can supply their own variables.
pub type Vars<'a> = &'a dyn Fn(&str) -> Option<OsString>;

fn process_var(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

/// The directory for the state Scryne and scryned write themselves.
pub fn state_dir() -> PathBuf {
    state_dir_in(&process_var, cfg!(target_os = "macos"))
}

/// The directory that holds the daemons' sockets.
pub fn runtime_dir() -> PathBuf {
    runtime_dir_in(&process_var, cfg!(target_os = "macos"))
}

/// The local socket of the daemon that speaks `level`.
pub fn socket_path(runtime_dir: &Path, level: Level) -> PathBuf {
    runtime_dir.join(level.socket_name())
}

pub fn state_dir_in(vars: Vars, macos: bool) -> PathBuf {
    override_path(vars, "SCRYNE_STATE_DIR").unwrap_or_else(|| {
        if macos {
            home_in(vars).join("Library/Application Support").join(APP_DIR)
        } else {
            xdg_dir(vars, "XDG_STATE_HOME").unwrap_or_else(|| home_in(vars).join(".local/state")).join(APP_DIR)
        }
    })
}

pub fn runtime_dir_in(vars: Vars, macos: bool) -> PathBuf {
    override_path(vars, "SCRYNE_RUNTIME_DIR")
        .or_else(|| xdg_dir(vars, "XDG_RUNTIME_DIR").filter(|_| !macos).map(|dir| dir.join(APP_DIR)))
        .unwrap_or_else(|| state_dir_in(vars, macos).join("run"))
}

/// A Scryne override, when set to something.
fn override_path(vars: Vars, name: &str) -> Option<PathBuf> {
    vars(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// An XDG base directory, when the variable is absolute (the XDG spec says
/// to ignore a relative one).
fn xdg_dir(vars: Vars, name: &str) -> Option<PathBuf> {
    vars(name).map(PathBuf::from).filter(|dir| dir.is_absolute())
}

fn home_in(vars: Vars) -> PathBuf {
    vars("HOME").filter(|home| !home.is_empty()).map(PathBuf::from).or_else(std::env::home_dir).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + use<> {
        let pairs: Vec<(String, OsString)> = pairs.iter().map(|(k, v)| (k.to_string(), (*v).into())).collect();
        move |name| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    #[test]
    fn runtime_dir_is_scryne_under_xdg_runtime_dir_on_linux() {
        let v = vars(&[("HOME", "/home/u"), ("XDG_RUNTIME_DIR", "/run/user/1000")]);
        assert_eq!(runtime_dir_in(&v, false), PathBuf::from("/run/user/1000/scryne"));
        assert_eq!(runtime_dir_in(&v, true), PathBuf::from("/home/u/Library/Application Support/scryne/run"));
    }

    #[test]
    fn runtime_dir_falls_back_to_the_state_dir() {
        let v = vars(&[("HOME", "/home/u"), ("XDG_RUNTIME_DIR", "relative")]);
        assert_eq!(runtime_dir_in(&v, false), PathBuf::from("/home/u/.local/state/scryne/run"));
        let v = vars(&[("HOME", "/home/u"), ("SCRYNE_STATE_DIR", "/s")]);
        assert_eq!(runtime_dir_in(&v, false), PathBuf::from("/s/run"));
    }

    #[test]
    fn scryne_runtime_dir_wins() {
        let v = vars(&[("HOME", "/home/u"), ("XDG_RUNTIME_DIR", "/run/user/1000"), ("SCRYNE_RUNTIME_DIR", "/dev-run")]);
        assert_eq!(runtime_dir_in(&v, false), PathBuf::from("/dev-run"));
        assert_eq!(runtime_dir_in(&v, true), PathBuf::from("/dev-run"));
        let v = vars(&[("HOME", "/home/u"), ("SCRYNE_RUNTIME_DIR", "")]);
        assert_eq!(runtime_dir_in(&v, false), PathBuf::from("/home/u/.local/state/scryne/run"), "empty is unset");
    }

    #[test]
    fn state_dir_matches_the_ui() {
        let v = vars(&[("HOME", "/home/u"), ("XDG_STATE_HOME", "/st")]);
        assert_eq!(state_dir_in(&v, false), PathBuf::from("/st/scryne"));
        assert_eq!(state_dir_in(&vars(&[("HOME", "/home/u")]), false), PathBuf::from("/home/u/.local/state/scryne"));
    }

    #[test]
    fn the_socket_is_named_by_level() {
        let path = socket_path(Path::new("/r"), scryne_protocol::PROTOCOL.level());
        assert_eq!(path, PathBuf::from("/r/scryned-p0.1.sock"));
    }
}
