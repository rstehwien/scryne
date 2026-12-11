//! `scryned service install|uninstall|status`: a per-user start of
//! `scryned serve` at login, restarted when it fails: a systemd user unit
//! on Linux ([`systemd`]) and a launchd agent on macOS ([`launchd`]).
//!
//! A definition runs `scryned serve` in the foreground, so the service
//! manager sees the daemon and restarts it. It carries the
//! `SCRYNED_STATE_DIR`, `SCRYNED_CONFIG` and `SCRYNED_RUNTIME_DIR` set when
//! it was installed, and [`SERVICE_VARIABLE`] naming it: a daemon run with
//! that variable exits successfully when another daemon already serves the
//! workspace, so neither manager restarts it into the same refusal
//! (`scryned serve` alone exits with [`crate::cli::ANOTHER_SERVES`]).
//! `install` starts the service now unless a daemon already answers, in
//! which case the service starts at the next login.
//!
//! The definitions are built as text from a [`Service`], so tests check
//! them on every platform. The service programs (`systemctl`, `loginctl`,
//! `launchctl`) run through a [`Runner`]: [`Native`] runs them, and
//! [`Recorder`], the test seam `SCRYNED_TEST_SERVICE`, records each command
//! line in a file and runs nothing. `SCRYNED_TEST_SERVICE_NAME` names the
//! unit or agent instead of `scryned` and `com.scryne.scryned`, so a test
//! of the real service never meets the user's own.

pub mod launchd;
pub mod systemd;

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::launch;
use crate::paths::Paths;

/// The variable a definition sets to its own name, so the daemon knows a
/// service manager runs it.
pub const SERVICE_VARIABLE: &str = "SCRYNED_SERVICE";

/// The directory variables a definition carries when they are set at
/// install.
const DIRECTORY_VARIABLES: [&str; 3] = ["SCRYNED_STATE_DIR", "SCRYNED_CONFIG", "SCRYNED_RUNTIME_DIR"];

/// The per-user service manager a definition is written for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    /// A systemd user unit.
    Systemd,
    /// A launchd agent.
    Launchd,
}

impl Manager {
    /// This system's: systemd on Linux, launchd on macOS, none elsewhere.
    pub fn native() -> Option<Self> {
        if cfg!(target_os = "linux") {
            Some(Self::Systemd)
        } else if cfg!(target_os = "macos") {
            Some(Self::Launchd)
        } else {
            None
        }
    }

    /// The unit's name without `.service`, or the agent's label.
    pub fn default_name(self) -> &'static str {
        match self {
            Self::Systemd => "scryned",
            Self::Launchd => "com.scryne.scryned",
        }
    }
}

/// Whether a command asks or changes something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Asks the service manager or logind; changes nothing.
    Query,
    /// Changes what the service manager runs.
    Change,
}

/// What a command printed and whether it succeeded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Runs the service programs.
pub trait Runner {
    /// Runs `program` with `args`; an error means it did not run.
    fn run(&self, kind: Kind, program: &str, args: &[&str]) -> io::Result<Ran>;
}

/// Runs the programs themselves, found on `PATH`.
pub struct Native;

impl Runner for Native {
    fn run(&self, _: Kind, program: &str, args: &[&str]) -> io::Result<Ran> {
        let output = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| io::Error::new(error.kind(), format!("could not run {program}: {error}")))?;
        Ok(Ran {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// The test seam `SCRYNED_TEST_SERVICE`: each command line is appended to
/// `file` as a JSON array of the program and its arguments, and nothing
/// runs. A query answers as on a system where nothing is loaded and linger
/// is off: it fails with no output. A change succeeds.
pub struct Recorder {
    pub file: PathBuf,
}

impl Runner for Recorder {
    fn run(&self, kind: Kind, program: &str, args: &[&str]) -> io::Result<Ran> {
        let mut line: Vec<&str> = vec![program];
        line.extend_from_slice(args);
        let mut file = OpenOptions::new().create(true).append(true).open(&self.file)?;
        file.write_all(format!("{}\n", serde_json::json!(line)).as_bytes())?;
        Ok(Ran { success: kind == Kind::Change, ..Ran::default() })
    }
}

/// The recorder `SCRYNED_TEST_SERVICE` names, an absolute file; unset or
/// empty is none, and the programs run.
pub fn recorder(env: &dyn Fn(&str) -> Option<OsString>) -> io::Result<Option<Recorder>> {
    const NAME: &str = "SCRYNED_TEST_SERVICE";
    match env(NAME).filter(|value| !value.is_empty()).map(PathBuf::from) {
        Some(file) if file.is_relative() => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{NAME} must be an absolute path, not {}", file.display()),
        )),
        other => Ok(other.map(|file| Recorder { file })),
    }
}

/// This process's user ID.
#[cfg(unix)]
pub fn current_uid() -> u32 {
    // SAFETY: getuid cannot fail.
    unsafe { libc::getuid() }
}

/// One user's service, with what installing, removing and reporting it
/// needs.
pub struct Service<'a> {
    pub manager: Manager,
    /// The unit's name without `.service`, or the agent's label.
    pub name: String,
    /// The user's home directory: launchd agents live under it.
    pub home: PathBuf,
    /// `XDG_CONFIG_HOME`, or `.config` in the home: systemd user units
    /// live under it.
    pub config_home: PathBuf,
    pub uid: u32,
    /// The `scryned` the definition runs: the one installing it.
    pub exe: PathBuf,
    /// The directory variables set at install, with their values.
    pub variables: Vec<(&'static str, PathBuf)>,
    /// The daemon's state directory, where the agent's log goes.
    pub state: PathBuf,
    pub runner: &'a dyn Runner,
    /// The URL of a daemon that answers for this workspace, if one does.
    pub answering: &'a dyn Fn() -> Option<String>,
}

impl<'a> Service<'a> {
    /// The service for this environment, `paths` resolved from it, and the
    /// `scryned` at `exe`. `SCRYNED_TEST_SERVICE_NAME` names it instead of
    /// the manager's default (letters, digits, `.`, `_` and `-`).
    pub fn from_env(
        manager: Manager,
        env: &dyn Fn(&str) -> Option<OsString>,
        paths: &Paths,
        exe: PathBuf,
        uid: u32,
        runner: &'a dyn Runner,
        answering: &'a dyn Fn() -> Option<String>,
    ) -> io::Result<Self> {
        let absolute = |name: &str| env(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let home =
            absolute("HOME").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not an absolute path"))?;
        let config_home = absolute("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let name = match env("SCRYNED_TEST_SERVICE_NAME").filter(|value| !value.is_empty()) {
            None => manager.default_name().to_string(),
            Some(value) => {
                let name = value.to_string_lossy().into_owned();
                let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
                if !name.chars().all(allowed) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("SCRYNED_TEST_SERVICE_NAME may hold letters, digits, ., _ and -, not {name}"),
                    ));
                }
                name
            }
        };
        let resolved = [paths.state.clone(), paths.settings.clone(), paths.runtime.clone()];
        let variables = DIRECTORY_VARIABLES
            .into_iter()
            .zip(resolved)
            .filter(|(name, _)| env(name).is_some_and(|value| !value.is_empty()))
            .collect();
        Ok(Self {
            manager,
            name,
            home,
            config_home,
            uid,
            exe,
            variables,
            state: paths.state.clone(),
            runner,
            answering,
        })
    }

    /// The definition's file.
    pub fn definition(&self) -> PathBuf {
        match self.manager {
            Manager::Systemd => systemd::path(self),
            Manager::Launchd => launchd::path(self),
        }
    }

    /// The definition's text.
    pub fn text(&self) -> io::Result<String> {
        match self.manager {
            Manager::Systemd => systemd::unit(self),
            Manager::Launchd => Ok(launchd::plist(self)),
        }
    }

    /// Writes the definition, has the manager start it at each login, and
    /// starts it now unless a daemon answers. Gives what it did, line by
    /// line.
    pub fn install(&self) -> io::Result<Vec<String>> {
        match self.manager {
            Manager::Systemd => systemd::install(self),
            Manager::Launchd => launchd::install(self),
        }
    }

    /// Stops the service, if it runs, and removes its definition.
    pub fn uninstall(&self) -> io::Result<Vec<String>> {
        match self.manager {
            Manager::Systemd => systemd::uninstall(self),
            Manager::Launchd => launchd::uninstall(self),
        }
    }

    /// Whether the definition is installed, what the manager says of it,
    /// and whether a daemon answers.
    pub fn status(&self) -> io::Result<Vec<String>> {
        let definition = self.definition();
        let unit = self.unit_name();
        let mut lines = Vec::new();
        if definition.exists() {
            lines.push(format!("{unit}: installed at {}", definition.display()));
            lines.push(match self.manager {
                Manager::Systemd => systemd::state(self)?,
                Manager::Launchd => launchd::state(self)?,
            });
        } else {
            lines.push(format!("{unit}: not installed"));
        }
        lines.push(match (self.answering)() {
            Some(url) => format!("daemon: running at {url}"),
            None => "daemon: not running".to_string(),
        });
        Ok(lines)
    }

    /// The name the manager knows it by: the unit's file name, or the
    /// agent's label.
    pub fn unit_name(&self) -> String {
        match self.manager {
            Manager::Systemd => format!("{}.service", self.name),
            Manager::Launchd => self.name.clone(),
        }
    }

    /// What install says when a daemon already answers, else `None` and
    /// the service may start now.
    fn already_answering(&self) -> Option<String> {
        (self.answering)().map(|url| {
            format!(
                "a scryned already answers at {url}, so {} starts at the next login instead of now",
                self.unit_name()
            )
        })
    }

    /// Runs a change, failing with its error output when it fails.
    fn change(&self, program: &str, args: &[&str]) -> io::Result<Ran> {
        let ran = self.runner.run(Kind::Change, program, args)?;
        if ran.success {
            Ok(ran)
        } else {
            let said = ran.stderr.trim();
            let said = if said.is_empty() { ran.stdout.trim() } else { said };
            Err(io::Error::other(format!("`{program} {}` failed: {said}", args.join(" "))))
        }
    }

    /// Runs a query.
    fn query(&self, program: &str, args: &[&str]) -> io::Result<Ran> {
        self.runner.run(Kind::Query, program, args)
    }

    /// Whether logind keeps this user's processes after they log out,
    /// asked as [`launch::linger`] asks.
    fn linger(&self) -> bool {
        launch::linger_of(self.uid, &|args| {
            self.query("loginctl", args).ok().filter(|ran| ran.success).map(|ran| ran.stdout.trim().to_string())
        })
    }
}

/// Writes `text` to `path`, making its directory.
fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

/// Removes `path`, gone already or not.
fn remove(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
