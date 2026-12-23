//! The programs previews run on the daemon's host: `pdftoppm` and
//! `pdfinfo` (poppler), `ffmpeg` and `ffprobe`. Each is found by name, as
//! Git is, on the captured login `PATH`, else on the daemon's own; a name
//! a test hides (`SCRYNED_TEST_HIDE_TOOLS`) is never found. Nothing is
//! ever installed. A run has no input, keeps a bounded part of its
//! output, and is killed when it outlives its timeout.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use scryne_protocol::rpc::{ErrorKind, RpcError};
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::detect;
use crate::environment::Variables;

/// How long one run of a tool may take before it is killed.
pub const TIMEOUT: Duration = Duration::from_secs(60);

/// Bytes of standard error kept for a failure's message.
const STDERR_BYTES: usize = 4096;

/// A program a preview runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pdftoppm,
    Pdfinfo,
    Ffmpeg,
    Ffprobe,
}

impl Tool {
    /// The name the program is found by, and the name a client is told to
    /// install.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pdftoppm => "pdftoppm",
            Self::Pdfinfo => "pdfinfo",
            Self::Ffmpeg => "ffmpeg",
            Self::Ffprobe => "ffprobe",
        }
    }
}

/// `unsupported`, naming the tool the host lacks in `details.tool`.
pub fn missing(tool: Tool) -> RpcError {
    let name = tool.name();
    RpcError::app(ErrorKind::Unsupported, format!("{name} is not installed on the workspace's host"))
        .with_details(json!({"tool": name}))
}

/// Where tools are looked for: the login environment a call passes, then
/// the daemon's own; with the names a test hides.
pub struct Finder {
    hidden: Vec<String>,
    own: Variables,
}

impl Finder {
    /// A finder that looks last on `own_path` (the daemon's own `PATH`, or
    /// a test's) and never finds a name in `hidden`.
    pub fn new(hidden: Vec<String>, own_path: Option<OsString>) -> Self {
        let is_path =
            |name: &OsStr| if cfg!(windows) { name.eq_ignore_ascii_case("PATH") } else { name == OsStr::new("PATH") };
        let mut own: Variables = std::env::vars_os().filter(|(name, _)| !is_path(name)).collect();
        own.extend(own_path.map(|path| (OsString::from("PATH"), path)));
        Self { hidden, own }
    }

    /// Whether a test hides `tool`.
    pub fn hides(&self, tool: Tool) -> bool {
        self.hidden.iter().any(|hidden| hidden == tool.name())
    }

    /// The program `tool` runs as, on `login`'s `PATH` or the daemon's.
    pub fn find(&self, tool: Tool, login: &Variables) -> Option<PathBuf> {
        if self.hides(tool) {
            return None;
        }
        detect::lookup(tool.name(), login).or_else(|| detect::lookup(tool.name(), &self.own))
    }
}

/// The names `SCRYNED_TEST_HIDE_TOOLS` gives: separated by commas, spaces
/// around each ignored, empty ones dropped.
pub fn hidden_names(list: &str) -> Vec<String> {
    list.split(',').map(str::trim).filter(|name| !name.is_empty()).map(str::to_string).collect()
}

/// A path as the tools take it: on Windows without the `\\?\` prefix a
/// canonical path carries, which not every tool reads.
pub fn plain(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let mut components = path.components();
        let Some(Component::Prefix(prefix)) = components.next() else { return path.to_path_buf() };
        let start = match prefix.kind() {
            Prefix::VerbatimDisk(letter) => PathBuf::from(format!("{}:\\", char::from(letter))),
            Prefix::VerbatimUNC(server, share) => {
                let mut start = OsString::from(r"\\");
                start.push(server);
                start.push(r"\");
                start.push(share);
                start.push(r"\");
                PathBuf::from(start)
            }
            _ => return path.to_path_buf(),
        };
        components.filter(|component| !matches!(component, Component::RootDir)).fold(start, |mut plain, part| {
            plain.push(part);
            plain
        })
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// How a run ended.
#[derive(Debug)]
pub struct Ran {
    /// Standard output, at most the bound the run was given.
    pub stdout: Vec<u8>,
    /// Standard output went past its bound, and the run was killed.
    pub overflowed: bool,
    pub code: Option<i32>,
    pub stderr: String,
}

impl Ran {
    /// The run as an `io` error unless it exited 0.
    pub fn check(&self, tool: Tool) -> Result<(), RpcError> {
        if self.code == Some(0) { Ok(()) } else { Err(failed(tool, self.code, &self.stderr)) }
    }
}

/// A tool that exited with `code` (none when a signal ended it).
pub fn failed(tool: Tool, code: Option<i32>, stderr: &str) -> RpcError {
    let message = stderr.lines().find(|line| !line.trim().is_empty()).unwrap_or("no message");
    RpcError::app(ErrorKind::Io, format!("{} failed: {message}", tool.name()))
        .with_details(json!({"reason": "tool", "tool": tool.name(), "exitCode": code, "native": stderr}))
}

/// Reads `from` to its end, keeping at most `max` bytes; whether there
/// were more.
async fn bounded(mut from: impl AsyncRead + Unpin, max: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let mut kept = Vec::new();
    let mut buffer = vec![0; 65_536];
    loop {
        let read = from.read(&mut buffer).await?;
        if read == 0 {
            return Ok((kept, false));
        }
        let room = max - kept.len();
        if read > room {
            kept.extend_from_slice(&buffer[..room]);
            return Ok((kept, true));
        }
        kept.extend_from_slice(&buffer[..read]);
    }
}

/// The first `max` bytes of `from`, read to its end: a tool whose stderr
/// closed early would be killed by its next warning.
async fn drained(mut from: impl AsyncRead + Unpin, max: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buffer = vec![0; 4096];
    while let Ok(read) = from.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        let room = max - kept.len();
        kept.extend_from_slice(&buffer[..read.min(room)]);
    }
    kept
}

/// Runs `program` with `args` until it exits, keeping at most `max` bytes
/// of its output: past them, or past `timeout`, it is killed. A program
/// gone since it was found is missing.
pub async fn run(
    tool: Tool,
    program: &Path,
    args: &[OsString],
    timeout: Duration,
    max: usize,
) -> Result<Ran, RpcError> {
    let mut command = tokio::process::Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: a daemon without a console opens none.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => missing(tool),
        _ => RpcError::app(ErrorKind::Io, format!("Starting {}: {error}", tool.name())),
    })?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let errors =
        tokio::spawn(async move { String::from_utf8_lossy(&drained(stderr, STDERR_BYTES).await).into_owned() });
    let work = async {
        let (stdout, overflowed) = bounded(stdout, max)
            .await
            .map_err(|error| RpcError::app(ErrorKind::Io, format!("Reading {}: {error}", tool.name())))?;
        if overflowed {
            let _ = child.kill().await;
            return Ok((stdout, true, None));
        }
        let status = child
            .wait()
            .await
            .map_err(|error| RpcError::app(ErrorKind::Io, format!("Waiting for {}: {error}", tool.name())))?;
        Ok((stdout, false, status.code()))
    };
    let Ok(finished) = tokio::time::timeout(timeout, work).await else {
        // The child is killed when it is dropped, here.
        let seconds = timeout.as_secs();
        let message = format!("{} did not finish within {seconds} s and was stopped", tool.name());
        return Err(RpcError::app(ErrorKind::Deadline, message).with_details(json!({"tool": tool.name()})));
    };
    let (stdout, overflowed, code) = finished?;
    let stderr = errors.await.unwrap_or_default();
    Ok(Ran { stdout, overflowed, code, stderr })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_names_are_a_comma_list() {
        assert_eq!(hidden_names("pdftoppm, ffmpeg,,"), ["pdftoppm", "ffmpeg"]);
        assert_eq!(hidden_names(""), Vec::<String>::new());
        let finder = Finder::new(hidden_names("ffprobe"), None);
        assert!(finder.hides(Tool::Ffprobe) && !finder.hides(Tool::Ffmpeg));
        let path: Variables = vec![("PATH".into(), std::env::temp_dir().into_os_string())];
        assert_eq!(finder.find(Tool::Ffprobe, &path), None, "a hidden tool is never found");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_tool_that_warns_at_length_still_finishes() {
        let script = "i=0; while [ $i -lt 20000 ]; do echo warning $i >&2; i=$((i+1)); done; printf done";
        let args = [OsString::from("-c"), OsString::from(script)];
        let ran = run(Tool::Ffmpeg, Path::new("/bin/sh"), &args, TIMEOUT, 64).await.unwrap();
        assert_eq!((ran.stdout.as_slice(), ran.code), (&b"done"[..], Some(0)));
        assert_eq!(ran.stderr.len(), STDERR_BYTES, "only its first bytes are kept");
        assert!(ran.stderr.starts_with("warning 0\n"), "{}", ran.stderr);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_run_is_bounded_in_output_and_time() {
        let sh = Path::new("/bin/sh");
        let args = |script: &str| vec![OsString::from("-c"), OsString::from(script)];
        let ran = run(Tool::Ffprobe, sh, &args("printf hello; exit 3"), TIMEOUT, 64).await.unwrap();
        assert_eq!((ran.stdout.as_slice(), ran.overflowed, ran.code), (&b"hello"[..], false, Some(3)));
        let error = ran.check(Tool::Ffprobe).unwrap_err();
        assert_eq!(error.kind(), Some(ErrorKind::Io));
        let long = run(Tool::Ffmpeg, sh, &args("yes"), TIMEOUT, 1000).await.unwrap();
        assert_eq!((long.stdout.len(), long.overflowed), (1000, true), "output past its bound stops the run");
        let started = std::time::Instant::now();
        let hung = run(Tool::Pdftoppm, sh, &args("sleep 30"), Duration::from_millis(200), 64).await.unwrap_err();
        assert_eq!(hung.kind(), Some(ErrorKind::Deadline));
        assert_eq!(hung.data.unwrap().details.unwrap()["tool"], "pdftoppm");
        assert!(started.elapsed() < Duration::from_secs(10), "a tool that hangs is stopped at its timeout");
        let gone = run(Tool::Ffmpeg, Path::new("/no/such/ffmpeg"), &[], TIMEOUT, 64).await.unwrap_err();
        assert_eq!(gone.kind(), Some(ErrorKind::Unsupported));
    }
}
