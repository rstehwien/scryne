//! Running `git`: read-only commands without optional locks, fsmonitor,
//! pagers, prompts or colour (callers whose paths are pathspecs add
//! `--literal-pathspecs`, which `check-ignore` refuses), at most `gitConcurrency` at once, each killed
//! at its deadline. Output goes to a callback as it arrives, so a bound can
//! stop a command before its output is all read.

use std::ffi::{OsStr, OsString};
use std::ops::ControlFlow;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use scryne_protocol::rpc::{ErrorKind, RpcError};
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::sync::Semaphore;
use tokio::time::Instant;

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

pub struct Runner {
    permits: Arc<Semaphore>,
}

impl Runner {
    pub fn new(concurrency: u32) -> Self {
        let permits = usize::try_from(concurrency).unwrap_or(usize::MAX).clamp(1, Semaphore::MAX_PERMITS);
        Self { permits: Arc::new(Semaphore::new(permits)) }
    }

    /// Runs `git -C dir args` until it exits, `deadline` passes, or `out`
    /// breaks; `out` sees standard output in chunks.
    pub async fn run(
        &self,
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
        let mut command = tokio::process::Command::new("git");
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
                RpcError::app(ErrorKind::Unsupported, "git is not installed where the daemon runs")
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
    pub async fn text(&self, dir: &Path, args: &[&OsStr], deadline: Instant, max: usize) -> Result<Vec<u8>, RpcError> {
        let args: Vec<OsString> = args.iter().map(|arg| arg.to_os_string()).collect();
        let mut output = Vec::new();
        let ran = self
            .run(dir, &args, deadline, |chunk| {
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
