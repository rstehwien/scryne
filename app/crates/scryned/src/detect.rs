//! Detected launch profiles: the catalog's agents and shells found on the
//! captured login environment's `PATH`, and the login shell as `shell`.
//! Programs are found by name, with `PATHEXT` on Windows; none is ever run.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use scryne_protocol::rows::{ProfileKind, ProfileOrigin, ProfileValue, Restore};
use scryne_protocol::types::Id;

use crate::catalog::{self, Entry};
use crate::environment::Variables;

/// The ID of the login shell's profile.
pub const LOGIN_SHELL: &str = "shell";

/// The extensions Windows runs a name with when `PATHEXT` is unset.
const PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// A variable of `variables`, by the platform's name rules.
fn variable<'a>(variables: &'a Variables, name: &str) -> Option<&'a OsString> {
    variables
        .iter()
        .find(|(existing, _)| if cfg!(windows) { existing.eq_ignore_ascii_case(name) } else { existing == name })
        .map(|(_, value)| value)
}

/// Whether `path` is a file this user may run: an execute bit on Unix.
#[cfg(unix)]
pub fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// Whether `path` is a file; on Windows its name's extension decides.
#[cfg(not(unix))]
pub fn runnable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

/// The names `name` is run by in a folder: itself on Unix, itself with
/// each `PATHEXT` extension on Windows.
fn candidates(name: &str, variables: &Variables) -> Vec<OsString> {
    if !cfg!(windows) {
        return vec![name.into()];
    }
    let extensions = variable(variables, "PATHEXT").map_or_else(|| PATHEXT.into(), |value| value.to_string_lossy());
    extensions
        .split(';')
        .filter(|extension| extension.starts_with('.') && extension.len() > 1)
        .map(|extension| OsString::from(format!("{name}{}", extension.to_ascii_lowercase())))
        .collect()
}

/// The first program called `name` on `variables`' `PATH`. Folders that are
/// not absolute are skipped: the daemon's working directory is no one's
/// choice.
pub fn lookup(name: &str, variables: &Variables) -> Option<PathBuf> {
    lookup_where(name, variables, |_| true)
}

/// As [`lookup`], skipping programs `accept` refuses.
pub fn lookup_where(name: &str, variables: &Variables, mut accept: impl FnMut(&Path) -> bool) -> Option<PathBuf> {
    let path = variable(variables, "PATH")?;
    let names = candidates(name, variables);
    std::env::split_paths(path).filter(|dir| dir.is_absolute()).find_map(|dir| {
        names.iter().map(|name| dir.join(name)).find(|candidate| runnable(candidate) && accept(candidate))
    })
}

/// The `PATH` of `variables`, as it was given; empty when unset.
pub fn path_of(variables: &Variables) -> String {
    variable(variables, "PATH").map(|path| path.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The login shell: the environment's `$SHELL`, else `fallback`, absolute
/// or a name on `PATH`, on Unix; PowerShell (`pwsh`, else Windows
/// PowerShell) on Windows. The catalog shell it is, by name, is listed as
/// it and not again.
fn login_shell(variables: &Variables, fallback: Option<&OsStr>) -> Option<(PathBuf, String)> {
    if cfg!(windows) {
        ["pwsh", "powershell"].into_iter().find_map(|name| lookup(name, variables).map(|path| (path, name.to_string())))
    } else {
        let shell =
            variable(variables, "SHELL").map(OsString::as_os_str).or(fallback).filter(|shell| !shell.is_empty())?;
        let path = PathBuf::from(shell);
        let path = if path.is_absolute() {
            Some(path).filter(|path| runnable(path))
        } else {
            lookup(&shell.to_string_lossy(), variables)
        };
        path.map(|path| {
            let name = path.file_name().map(OsStr::to_string_lossy).unwrap_or_default().into_owned();
            (path, name)
        })
    }
}

/// A detected profile's value: the catalog entry's, with the program found.
fn value(entry: &Entry, path: &Path) -> ProfileValue {
    let shell = entry.kind == ProfileKind::Shell;
    let text = |text: Option<&str>| text.map(str::to_string);
    ProfileValue {
        name: entry.name.to_string(),
        kind: entry.kind,
        command: text(entry.command),
        program: None,
        shell: shell.then(|| path.display().to_string()),
        agent: entry.kind == ProfileKind::Agent,
        resume: text(entry.resume),
        resume_fallback: text(entry.resume_fallback),
        resume_pick: text(entry.resume_pick),
        resume_latest: text(entry.resume_latest),
        restore: entry.restore,
        monitor: false,
        watch: Vec::new(),
        icon: Some(if shell { "shell" } else { "agent" }.to_string()),
        label: None,
        color: None,
        area: None,
        shift_enter: false,
        origin: ProfileOrigin::Detected,
        path: Some(path.display().to_string()),
    }
}

/// Every catalog entry found in `variables`, the login shell first as
/// `shell` (on Unix `fallback` when the environment names none), then the
/// agents and shells in the catalog's order. An entry is found when its
/// command is and, where it names one, the command it also requires.
pub fn detect(variables: &Variables, fallback: Option<&OsStr>) -> Vec<(Id, ProfileValue)> {
    let mut found = Vec::new();
    let login = login_shell(variables, fallback);
    if let Some((path, _)) = &login {
        let entry = Entry {
            id: LOGIN_SHELL,
            also: None,
            name: "Shell",
            kind: ProfileKind::Shell,
            command: None,
            resume: None,
            resume_fallback: None,
            resume_pick: None,
            resume_latest: None,
            restore: Restore::Ask,
        };
        found.push((Id::new(LOGIN_SHELL).expect("an Id"), value(&entry, path)));
    }
    let same = |a: &str, b: &str| if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b };
    for entry in catalog::ENTRIES {
        let is_login = entry.kind == ProfileKind::Shell
            && login.as_ref().is_some_and(|(_, name)| {
                same(name, entry.id)
                    || Path::new(name).file_stem().is_some_and(|stem| same(&stem.to_string_lossy(), entry.id))
            });
        if is_login {
            continue;
        }
        let Some(path) = lookup(entry.id, variables) else { continue };
        if entry.also.is_some_and(|also| lookup(also, variables).is_none()) {
            continue;
        }
        found.push((Id::new(entry.id).expect("catalog IDs are Ids"), value(entry, &path)));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temporary folder of empty programs.
    struct Bin(PathBuf);

    impl Bin {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("scryned-detect-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn program(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            path
        }

        fn variables(&self, extra: &[(&str, &OsStr)]) -> Variables {
            let mut variables: Variables = vec![("PATH".into(), self.0.clone().into_os_string())];
            variables.extend(extra.iter().map(|(name, value)| (OsString::from(*name), value.to_os_string())));
            variables
        }
    }

    impl Drop for Bin {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ids(found: &[(Id, ProfileValue)]) -> Vec<&str> {
        found.iter().map(|(id, _)| id.as_str()).collect()
    }

    fn exe(name: &str) -> String {
        if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
    }

    #[test]
    fn programs_are_found_by_name_in_path_order_and_never_in_relative_folders() {
        let first = Bin::new("first");
        let second = Bin::new("second");
        second.program(&exe("codex"));
        let near = first.program(&exe("codex"));
        let path = std::env::join_paths(["relative".into(), first.0.clone(), second.0.clone()]).unwrap();
        let variables: Variables = vec![("PATH".into(), path)];
        assert_eq!(lookup("codex", &variables), Some(near));
        assert_eq!(lookup("claude", &variables), None);
        assert_eq!(lookup("codex", &Vec::new()), None, "no PATH finds nothing");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_without_an_execute_bit_is_not_a_program() {
        use std::os::unix::fs::PermissionsExt;
        let bin = Bin::new("bits");
        let path = bin.program("claude");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(lookup("claude", &bin.variables(&[])), None);
        std::fs::create_dir(bin.0.join("codex")).unwrap();
        assert_eq!(lookup("codex", &bin.variables(&[])), None, "a folder is not a program");
    }

    #[cfg(windows)]
    #[test]
    fn windows_finds_a_name_through_pathext() {
        let bin = Bin::new("pathext");
        let cmd = bin.program("codex.cmd");
        bin.program("claude");
        assert_eq!(lookup("codex", &bin.variables(&[])), Some(cmd.clone()), "the default PATHEXT");
        assert_eq!(lookup("claude", &bin.variables(&[])), None, "no extension, nothing to run");
        let exe = bin.program("codex.exe");
        let found = lookup("codex", &bin.variables(&[("PathExt", OsStr::new(".EXE;.CMD"))]));
        assert_eq!(found, Some(exe), "PATHEXT's order, its name in any case");
    }

    #[test]
    fn an_entry_that_needs_a_second_command_is_found_only_with_both() {
        let bin = Bin::new("cursor");
        bin.program(&exe("agent"));
        assert_eq!(ids(&detect(&bin.variables(&[]), None)), Vec::<&str>::new());
        bin.program(&exe("cursor-agent"));
        let found = detect(&bin.variables(&[]), None);
        assert_eq!(ids(&found), ["agent"]);
        let (_, value) = &found[0];
        assert_eq!((value.kind, value.agent, value.origin), (ProfileKind::Agent, true, ProfileOrigin::Detected));
        assert_eq!(value.path.as_deref(), Some(bin.0.join(exe("agent")).display().to_string().as_str()));
    }

    #[cfg(unix)]
    #[test]
    fn the_login_shell_is_listed_once_as_shell() {
        let bin = Bin::new("login");
        let bash = bin.program("bash");
        bin.program("zsh");
        let found = detect(&bin.variables(&[("SHELL", bash.as_os_str())]), None);
        assert_eq!(ids(&found), ["shell", "zsh"], "bash is the login shell");
        let shell = &found[0].1;
        assert_eq!((shell.kind, shell.shell.as_deref()), (ProfileKind::Shell, Some(bash.to_str().unwrap())));
        assert_eq!(shell.path, shell.shell);
        let named = detect(&bin.variables(&[("SHELL", OsStr::new("zsh"))]), None);
        assert_eq!(ids(&named), ["shell", "bash"], "a bare name is looked up");
        let missing = detect(&bin.variables(&[("SHELL", OsStr::new("/no/such/shell"))]), Some(bash.as_os_str()));
        assert_eq!(ids(&missing), ["bash", "zsh"], "a missing login shell is not replaced");
        let unset = detect(&bin.variables(&[]), Some(OsStr::new("zsh")));
        assert_eq!(ids(&unset), ["shell", "bash"], "no SHELL: the daemon's own");
    }

    #[cfg(windows)]
    #[test]
    fn the_login_shell_is_powershell() {
        let bin = Bin::new("login");
        let powershell = bin.program("powershell.exe");
        bin.program("cmd.exe");
        let found = detect(&bin.variables(&[]), None);
        assert_eq!(ids(&found), ["shell", "cmd"], "Windows PowerShell is the login shell");
        assert_eq!(found[0].1.path.as_deref(), Some(powershell.to_str().unwrap()));
        let pwsh = bin.program("pwsh.exe");
        let found = detect(&bin.variables(&[]), None);
        assert_eq!(ids(&found), ["shell", "powershell", "cmd"], "PowerShell 7 first");
        assert_eq!(found[0].1.path.as_deref(), Some(pwsh.to_str().unwrap()));
    }
}
