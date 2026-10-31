//! Where Scryne's files live: the user's settings, and the state Scryne
//! writes itself (the layout, and later the folder list).
//!
//! | File | Linux | macOS |
//! | --- | --- | --- |
//! | settings | `$XDG_CONFIG_HOME/scryne/settings.jsonc`, default `~/.config/…` | same as Linux |
//! | state | `$XDG_STATE_HOME/scryne/`, default `~/.local/state/scryne/` | `~/Library/Application Support/scryne/` |
//!
//! `$SCRYNE_CONFIG` (the settings file), `$SCRYNE_STATE_DIR` and
//! `$SCRYNE_LAYOUT` (the layout file) override them.

use std::{ffi::OsString, path::PathBuf};

use crate::platform::MACOS;

const APP_DIR: &str = "scryne";
const SETTINGS_FILE: &str = "settings.jsonc";
const LAYOUT_FILE: &str = "layout.json";

/// The user's settings file.
pub fn config_file() -> PathBuf {
    config_file_in(&process_var)
}

/// The directory for state Scryne writes itself.
pub fn state_dir() -> PathBuf {
    state_dir_in(&process_var, MACOS)
}

/// The saved layout.
pub fn layout_file() -> PathBuf {
    layout_file_in(&process_var, MACOS)
}

/// The home directory: `$HOME`, else the system's record.
pub fn home() -> PathBuf {
    home_in(&process_var)
}

/// The folder to open when none is named: `cwd`, unless it is the filesystem
/// root, which is where the Dock, Finder and desktop launchers start an app.
/// Then the home directory.
pub fn default_root(cwd: PathBuf) -> PathBuf {
    default_root_in(cwd, home())
}

fn default_root_in(cwd: PathBuf, home: PathBuf) -> PathBuf {
    if cwd.parent().is_none() { home } else { cwd }
}

/// An environment lookup, so tests can supply their own variables.
type Vars<'a> = &'a dyn Fn(&str) -> Option<OsString>;

fn process_var(name: &str) -> Option<OsString> {
    std::env::var_os(name)
}

fn config_file_in(vars: Vars) -> PathBuf {
    override_path(vars, "SCRYNE_CONFIG")
        .unwrap_or_else(|| xdg_dir(vars, "XDG_CONFIG_HOME", ".config").join(APP_DIR).join(SETTINGS_FILE))
}

fn state_dir_in(vars: Vars, macos: bool) -> PathBuf {
    override_path(vars, "SCRYNE_STATE_DIR").unwrap_or_else(|| match macos {
        true => home_in(vars).join("Library/Application Support").join(APP_DIR),
        false => xdg_dir(vars, "XDG_STATE_HOME", ".local/state").join(APP_DIR),
    })
}

fn layout_file_in(vars: Vars, macos: bool) -> PathBuf {
    override_path(vars, "SCRYNE_LAYOUT").unwrap_or_else(|| state_dir_in(vars, macos).join(LAYOUT_FILE))
}

/// A Scryne override, when set to something.
fn override_path(vars: Vars, name: &str) -> Option<PathBuf> {
    vars(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// An XDG base directory: the variable when it is absolute (the spec says to
/// ignore a relative one), else `fallback` under the home directory.
fn xdg_dir(vars: Vars, name: &str, fallback: &str) -> PathBuf {
    vars(name).map(PathBuf::from).filter(|dir| dir.is_absolute()).unwrap_or_else(|| home_in(vars).join(fallback))
}

fn home_in(vars: Vars) -> PathBuf {
    vars("HOME").filter(|home| !home.is_empty()).map(PathBuf::from).or_else(std::env::home_dir).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_launcher_start_opens_home() {
        use std::path::PathBuf;
        let home = PathBuf::from("/home/me");
        assert_eq!(super::default_root_in("/".into(), home.clone()), home);
        assert_eq!(super::default_root_in("/srv/repo".into(), home.clone()), PathBuf::from("/srv/repo"));
    }

    use std::{ffi::OsString, path::PathBuf};

    use super::{config_file_in, layout_file_in, state_dir_in};

    /// A lookup over `pairs` only, as if nothing else were set.
    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + use<> {
        let pairs: Vec<(String, OsString)> = pairs.iter().map(|(k, v)| (k.to_string(), (*v).into())).collect();
        move |name| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }

    #[test]
    fn config_defaults_to_dot_config_on_both_systems() {
        let v = vars(&[("HOME", "/home/u")]);
        assert_eq!(config_file_in(&v), PathBuf::from("/home/u/.config/scryne/settings.jsonc"));
    }

    #[test]
    fn config_follows_xdg_config_home() {
        let v = vars(&[("HOME", "/home/u"), ("XDG_CONFIG_HOME", "/cfg")]);
        assert_eq!(config_file_in(&v), PathBuf::from("/cfg/scryne/settings.jsonc"));
    }

    #[test]
    fn empty_or_relative_xdg_values_are_ignored() {
        // The XDG spec says to ignore a relative path.
        for value in ["", "relative/dir"] {
            let v = vars(&[("HOME", "/home/u"), ("XDG_CONFIG_HOME", value), ("XDG_STATE_HOME", value)]);
            assert_eq!(config_file_in(&v), PathBuf::from("/home/u/.config/scryne/settings.jsonc"));
            assert_eq!(state_dir_in(&v, false), PathBuf::from("/home/u/.local/state/scryne"));
        }
    }

    #[test]
    fn scryne_config_overrides_the_file() {
        let v = vars(&[("HOME", "/home/u"), ("XDG_CONFIG_HOME", "/cfg"), ("SCRYNE_CONFIG", "/tmp/s.jsonc")]);
        assert_eq!(config_file_in(&v), PathBuf::from("/tmp/s.jsonc"));
    }

    #[test]
    fn state_dir_per_system() {
        let v = vars(&[("HOME", "/home/u")]);
        assert_eq!(state_dir_in(&v, false), PathBuf::from("/home/u/.local/state/scryne"));
        assert_eq!(state_dir_in(&v, true), PathBuf::from("/home/u/Library/Application Support/scryne"));

        let v = vars(&[("HOME", "/home/u"), ("XDG_STATE_HOME", "/st")]);
        assert_eq!(state_dir_in(&v, false), PathBuf::from("/st/scryne"));
        // macOS has no XDG state directory.
        assert_eq!(state_dir_in(&v, true), PathBuf::from("/home/u/Library/Application Support/scryne"));
    }

    #[test]
    fn scryne_state_dir_overrides_both_systems() {
        let v = vars(&[("HOME", "/home/u"), ("SCRYNE_STATE_DIR", "/s")]);
        assert_eq!(state_dir_in(&v, false), PathBuf::from("/s"));
        assert_eq!(state_dir_in(&v, true), PathBuf::from("/s"));
    }

    #[test]
    fn layout_lives_in_the_state_dir_unless_overridden() {
        let v = vars(&[("HOME", "/home/u"), ("SCRYNE_STATE_DIR", "/s")]);
        assert_eq!(layout_file_in(&v, false), PathBuf::from("/s/layout.json"));
        let v = vars(&[("HOME", "/home/u"), ("SCRYNE_STATE_DIR", "/s"), ("SCRYNE_LAYOUT", "/l.json")]);
        assert_eq!(layout_file_in(&v, false), PathBuf::from("/l.json"));
    }

    #[test]
    fn empty_overrides_are_ignored() {
        let v = vars(&[("HOME", "/home/u"), ("SCRYNE_CONFIG", ""), ("SCRYNE_STATE_DIR", ""), ("SCRYNE_LAYOUT", "")]);
        assert_eq!(config_file_in(&v), PathBuf::from("/home/u/.config/scryne/settings.jsonc"));
        assert_eq!(layout_file_in(&v, false), PathBuf::from("/home/u/.local/state/scryne/layout.json"));
    }
}
