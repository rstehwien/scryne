//! Finding and running Git. [`resolve`] chooses the program: the
//! `git.path` setting, else `git` on the login `PATH`, else on the daemon's
//! own `PATH`. Runs are read-only commands without optional locks, fsmonitor,
//! pagers, prompts or colour (callers whose paths are pathspecs add
//! `--literal-pathspecs`, which `check-ignore` refuses), at most `gitConcurrency` at once, each killed
//! at its deadline. Output goes to a callback as it arrives, so a bound can
//! stop a command before its output is all read.

use std::cell::OnceCell;
use std::ffi::{OsStr, OsString};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use scryne_protocol::rpc::{ErrorKind, RpcError};
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::sync::Semaphore;
use tokio::time::Instant;

use crate::detect;
use crate::environment::Variables;

/// Bytes of standard error kept for a failure's message.
const STDERR_BYTES: usize = 4096;

/// Variables of the daemon's own environment that would point `git` at
/// another repository.
const SCRUBBED: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_PREFIX",
    "GIT_NAMESPACE",
    "GIT_OBJECT_DIRECTORY",
];

/// How a run ended.
#[derive(Debug)]
pub struct Ran {
    pub elapsed: Duration,
    /// The exit code; `None` when the callback stopped the run early.
    pub code: Option<i32>,
    pub stderr: String,
}

impl Ran {
    /// The run as an error unless it exited 0 or was stopped on purpose.
    pub fn check(&self, what: &str) -> Result<(), RpcError> {
        match self.code {
            None | Some(0) => Ok(()),
            Some(code) => Err(failed(what, code, &self.stderr)),
        }
    }
}

/// A `git` command that exited with `code`.
pub fn failed(what: &str, code: i32, stderr: &str) -> RpcError {
    let message = stderr.lines().find(|line| !line.trim().is_empty()).unwrap_or("no message");
    RpcError::app(ErrorKind::Io, format!("{what}: {message}"))
        .with_details(json!({"reason": "git", "exitCode": code, "native": stderr}))
}

/// Where Git is looked for, in order.
pub struct Search<'a> {
    /// `git.path`: an absolute path to the program.
    pub setting: Option<&'a Path>,
    /// The captured login environment; asked for only when the setting
    /// gives no program.
    pub login: &'a dyn Fn() -> Arc<Variables>,
    /// The daemon's own environment.
    pub own: &'a Variables,
    /// On macOS: `/usr/bin/git`, which counts only when the command-line
    /// tools are installed, and the check that says whether they are. It is
    /// asked only when that program is found, so a daemon never raises the
    /// tools' installation dialog.
    pub shim: Option<(&'a Path, &'a dyn Fn() -> bool)>,
}

/// The Git program to run: the setting's when it names one, else the first
/// `git` (`git.exe` and the rest of `PATHEXT` on Windows) on the login
/// `PATH`, else on the daemon's. With none, why: the places searched.
pub fn resolve(search: &Search<'_>) -> Result<PathBuf, String> {
    let mut searched = Vec::new();
    if let Some(path) = search.setting {
        if detect::runnable(path) {
            return Ok(path.to_path_buf());
        }
        searched.push(format!("git.path {}", path.display()));
    }
    let tools = OnceCell::new();
    let accept = |candidate: &Path| match search.shim {
        Some((shim, installed)) if candidate == shim => *tools.get_or_init(installed),
        _ => true,
    };
    let login = (search.login)();
    if let Some(found) = detect::lookup_where("git", &login, &accept) {
        return Ok(found);
    }
    searched.push(format!("the login PATH ({})", detect::path_of(&login)));
    if let Some(found) = detect::lookup_where("git", search.own, &accept) {
        return Ok(found);
    }
    searched.push(format!("the daemon's PATH ({})", detect::path_of(search.own)));
    if let (Some((shim, _)), Some(false)) = (search.shim, tools.get()) {
        searched.push(format!("{} without the command-line tools (xcode-select -p failed)", shim.display()));
    }
    Err(format!("No Git program was found; searched {}", searched.join("; ")))
}

/// Whether macOS's command-line tools are installed: `xcode-select -p`
/// succeeds. It never offers to install them.
pub fn tools_installed() -> bool {
    std::process::Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The first line `git --version` prints; empty when it prints none.
pub fn version_of(program: &Path) -> String {
    let mut command = std::process::Command::new(program);
    command.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: a daemon without a console opens none.
        command.creation_flags(0x0800_0000);
    }
    crate::environment::output(command)
        .map(|bytes| String::from_utf8_lossy(&bytes).lines().next().unwrap_or_default().trim().to_string())
        .unwrap_or_default()
}

pub struct Runner {
    permits: Arc<Semaphore>,
}

impl Runner {
    pub fn new(concurrency: u32) -> Self {
        let permits = usize::try_from(concurrency).unwrap_or(usize::MAX).clamp(1, Semaphore::MAX_PERMITS);
        Self { permits: Arc::new(Semaphore::new(permits)) }
    }

    /// Runs `git -C dir args`, the program at `git`, until it exits,
    /// `deadline` passes, or `out` breaks; `out` sees standard output in
    /// chunks.
    pub async fn run(
        &self,
        git: &Path,
        dir: &Path,
        args: &[OsString],
        deadline: Instant,
        mut out: impl FnMut(&[u8]) -> Result<ControlFlow<()>, RpcError>,
    ) -> Result<Ran, RpcError> {
        let late = || RpcError::app(ErrorKind::Deadline, "Git did not finish before the deadline");
        let _permit = tokio::time::timeout_at(deadline, self.permits.acquire())
            .await
            .map_err(|_| late())?
            .map_err(|_| RpcError::app(ErrorKind::Io, "Git runs are closed"))?;
        let started = Instant::now();
        let mut command = tokio::process::Command::new(git);
        command
            .arg("-C")
            .arg(dir)
            .args(["--no-pager", "--no-optional-locks"])
            .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false", "-c", "color.ui=never"])
            .args(args)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_PAGER", "cat")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for name in SCRUBBED {
            command.env_remove(name);
        }
        #[cfg(windows)]
        {
            // CREATE_NO_WINDOW: a daemon without a console opens none.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => {
                RpcError::app(ErrorKind::Unsupported, format!("Git is no longer at {}", git.display()))
            }
            _ => RpcError::app(ErrorKind::Io, format!("Starting git: {error}")),
        })?;
        let mut stdout = child.stdout.take().expect("stdout is piped");
        let mut stderr = child.stderr.take().expect("stderr is piped");
        let errors = tokio::spawn(async move {
            let mut kept = Vec::new();
            let mut buffer = [0; 4096];
            while let Ok(read) = stderr.read(&mut buffer).await {
                if read == 0 {
                    break;
                }
                let room = STDERR_BYTES.saturating_sub(kept.len());
                kept.extend_from_slice(&buffer[..read.min(room)]);
            }
            String::from_utf8_lossy(&kept).into_owned()
        });
        let mut buffer = vec![0; 65_536];
        let mut stopped = false;
        loop {
            let read = match tokio::time::timeout_at(deadline, stdout.read(&mut buffer)).await {
                Err(_) => {
                    let _ = child.kill().await;
                    return Err(late());
                }
                Ok(Err(error)) => {
                    let _ = child.kill().await;
                    return Err(RpcError::app(ErrorKind::Io, format!("Reading git: {error}")));
                }
                Ok(Ok(0)) => break,
                Ok(Ok(read)) => read,
            };
            match out(&buffer[..read]) {
                Ok(ControlFlow::Continue(())) => {}
                Ok(ControlFlow::Break(())) => {
                    stopped = true;
                    let _ = child.kill().await;
                    break;
                }
                Err(error) => {
                    let _ = child.kill().await;
                    return Err(error);
                }
            }
        }
        let status = match tokio::time::timeout_at(deadline, child.wait()).await {
            Ok(Ok(status)) => status,
            Ok(Err(error)) => return Err(RpcError::app(ErrorKind::Io, format!("Waiting for git: {error}"))),
            Err(_) => {
                let _ = child.kill().await;
                return Err(late());
            }
        };
        let stderr = errors.await.unwrap_or_default();
        let code = if stopped { None } else { Some(status.code().unwrap_or(-1)) };
        Ok(Ran { elapsed: started.elapsed(), code, stderr })
    }

    /// Runs a command whose whole output is small: at most `max` bytes.
    pub async fn text(
        &self,
        git: &Path,
        dir: &Path,
        args: &[&OsStr],
        deadline: Instant,
        max: usize,
    ) -> Result<Vec<u8>, RpcError> {
        let args: Vec<OsString> = args.iter().map(|arg| arg.to_os_string()).collect();
        let mut output = Vec::new();
        let ran = self
            .run(git, dir, &args, deadline, |chunk| {
                output.extend_from_slice(chunk);
                if output.len() > max {
                    return Err(RpcError::app(ErrorKind::Io, "Git printed more than expected"));
                }
                Ok(ControlFlow::Continue(()))
            })
            .await?;
        let name = args.iter().find(|arg| !arg.to_string_lossy().starts_with('-'));
        ran.check(&format!("git {}", name.map(|arg| arg.to_string_lossy()).unwrap_or_default()))?;
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static DIRS: AtomicUsize = AtomicUsize::new(0);

    /// A fresh folder of the test's.
    fn folder() -> PathBuf {
        let n = DIRS.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("scryned-resolve-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// An empty program called `git` in a new folder.
    fn program() -> PathBuf {
        let path = folder().join(if cfg!(windows) { "git.exe" } else { "git" });
        std::fs::write(&path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    /// An environment whose `PATH` is `dirs`.
    fn path(dirs: &[&Path]) -> Variables {
        vec![("PATH".into(), std::env::join_paths(dirs).unwrap())]
    }

    fn dir(program: &Path) -> &Path {
        program.parent().unwrap()
    }

    #[test]
    fn the_setting_then_the_login_path_then_the_daemons_own() {
        let (setting, login, own) = (program(), program(), program());
        let asked = Cell::new(0);
        let login_path = path(&[dir(&login)]);
        let capture = || {
            asked.set(asked.get() + 1);
            Arc::new(login_path.clone())
        };
        let own_path = path(&[dir(&own)]);
        let mut search = Search { setting: Some(&setting), login: &capture, own: &own_path, shim: None };
        assert_eq!(resolve(&search).unwrap(), setting);
        assert_eq!(asked.get(), 0, "the login environment is not captured for a setting");
        search.setting = None;
        assert_eq!(resolve(&search).unwrap(), login);
        let empty = Arc::new(path(&[&folder()]));
        let nothing = || Arc::clone(&empty);
        search.login = &nothing;
        assert_eq!(resolve(&search).unwrap(), own);
        // A setting whose program went is searched past.
        let gone = folder().join("git");
        search.setting = Some(&gone);
        assert_eq!(resolve(&search).unwrap(), own);
    }

    #[test]
    fn with_no_git_the_places_searched_are_named() {
        let (login, own, gone) = (folder(), folder(), folder().join("git"));
        let login_path = Arc::new(path(&[&login]));
        let capture = || Arc::clone(&login_path);
        let own_path = path(&[&own]);
        let search = Search { setting: Some(&gone), login: &capture, own: &own_path, shim: None };
        let why = resolve(&search).unwrap_err();
        for place in [gone.display().to_string(), login.display().to_string(), own.display().to_string()] {
            assert!(why.contains(&place), "{why}");
        }
        assert!(why.contains("login PATH") && why.contains("daemon's PATH"), "{why}");
    }

    /// macOS's `/usr/bin/git` counts only with the command-line tools; the
    /// check runs only when that program is found.
    #[test]
    fn the_macos_shim_counts_only_with_the_command_line_tools() {
        let (shim, own) = (program(), program());
        let login_path = Arc::new(path(&[dir(&shim)]));
        let capture = || Arc::clone(&login_path);
        let own_path = path(&[dir(&own)]);
        let checked = Cell::new(0);
        let missing = || {
            checked.set(checked.get() + 1);
            false
        };
        let search = Search { setting: None, login: &capture, own: &own_path, shim: Some((&shim, &missing)) };
        assert_eq!(resolve(&search).unwrap(), own, "the shim without the tools is passed over");
        assert_eq!(checked.get(), 1);
        let installed = || true;
        let search = Search { setting: None, login: &capture, own: &own_path, shim: Some((&shim, &installed)) };
        assert_eq!(resolve(&search).unwrap(), shim);

        let nowhere = path(&[&folder()]);
        let search = Search { setting: None, login: &capture, own: &nowhere, shim: Some((&shim, &missing)) };
        let why = resolve(&search).unwrap_err();
        assert!(why.contains("without the command-line tools"), "{why}");

        let elsewhere = Arc::new(path(&[dir(&own)]));
        let capture = || Arc::clone(&elsewhere);
        checked.set(0);
        let search = Search { setting: None, login: &capture, own: &nowhere, shim: Some((&shim, &missing)) };
        assert_eq!(resolve(&search).unwrap(), own);
        assert_eq!(checked.get(), 0, "no check without the shim found");
    }
}
