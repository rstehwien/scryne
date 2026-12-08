//! Small helpers around processes and their output.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A child a test spawned, killed and reaped when dropped unless it has
/// exited, so a test that fails leaves nothing of its own running. Its
/// grandchildren are its own to end.
pub struct Spawned(Option<Child>);

impl Spawned {
    pub fn new(child: Child) -> Self {
        Self(Some(child))
    }

    /// Its output once it exits, as [`Child::wait_with_output`] gives it.
    pub fn wait_with_output(mut self) -> std::io::Result<Output> {
        self.0.take().expect("a child until it is waited for").wait_with_output()
    }
}

impl Deref for Spawned {
    type Target = Child;

    fn deref(&self) -> &Child {
        self.0.as_ref().expect("a child until it is waited for")
    }
}

impl DerefMut for Spawned {
    fn deref_mut(&mut self) -> &mut Child {
        self.0.as_mut().expect("a child until it is waited for")
    }
}

impl Drop for Spawned {
    fn drop(&mut self) {
        let Some(mut child) = self.0.take() else { return };
        let ended = match child.try_wait() {
            Ok(Some(_)) => true,
            Ok(None) => child.kill().is_ok(),
            Err(_) => false,
        };
        if ended {
            let _ = child.wait();
        }
    }
}

/// `command`'s output, given `stdin`, with its standard streams piped. When
/// it runs past `limit` it is killed, and the error says so with what it had
/// written.
pub fn output_within(command: &mut Command, stdin: &[u8], limit: Duration) -> Result<Output, String> {
    let deadline = Instant::now() + limit;
    let args: Vec<_> = command.get_args().collect();
    let command_shown = format!("{} {args:?}", Path::new(command.get_program()).display());
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = Spawned::new(command.spawn().map_err(|error| format!("cannot start {command_shown}: {error}"))?);
    let mut input = child.stdin.take().expect("a piped stdin");
    let stdin = stdin.to_vec();
    // A child that never reads its input must not stall the wait.
    std::thread::spawn(move || {
        let _ = input.write_all(&stdin);
    });
    let (stdout, stdout_read) = kept(child.stdout.take().expect("a piped stdout"));
    let (stderr, stderr_read) = kept(child.stderr.take().expect("a piped stderr"));
    let past = |what: &str| {
        format!(
            "{command_shown} ran past {limit:?} ({what}); its stdout:\n{}\nits stderr:\n{}",
            String::from_utf8_lossy(&stdout.lock().unwrap()),
            String::from_utf8_lossy(&stderr.lock().unwrap())
        )
    };
    for read in [stdout_read, stderr_read] {
        let left = deadline.saturating_duration_since(Instant::now());
        if let Err(RecvTimeoutError::Timeout) = read.recv_timeout(left) {
            return Err(past("its output stayed open"));
        }
    }
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| format!("waiting for {command_shown}: {error}"))? {
            break status;
        }
        if Instant::now() >= deadline {
            return Err(past("it never exited"));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let stdout = std::mem::take(&mut *stdout.lock().unwrap());
    let stderr = std::mem::take(&mut *stderr.lock().unwrap());
    Ok(Output { status, stdout, stderr })
}

/// What `from` gives, kept as it arrives, and a channel that closes at its
/// end.
fn kept(mut from: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, Receiver<()>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let keep = Arc::clone(&seen);
    let (ended, end) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ended = ended;
        let mut buffer = [0; 8192];
        while let Ok(n) = from.read(&mut buffer) {
            if n == 0 {
                break;
            }
            keep.lock().unwrap().extend_from_slice(&buffer[..n]);
        }
    });
    (seen, end)
}

/// A program's exit code; -1 when a signal ended it.
pub fn code(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

pub fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Standard output's one line, split at tabs.
pub fn fields(output: &Output) -> Vec<String> {
    out(output).trim_end().split('\t').map(str::to_string).collect()
}

/// A port nothing listens on now.
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Waits up to ten seconds for `path` to exist.
pub fn appears(path: &Path) -> bool {
    within_ten_seconds(|| path.exists())
}

/// Waits up to ten seconds for `path` to be gone.
pub fn gone(path: &Path) -> bool {
    within_ten_seconds(|| !path.exists())
}

fn within_ten_seconds(done: impl Fn() -> bool) -> bool {
    for _ in 0..400 {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

/// Waits for a child to exit, killing it after `limit`; its exit code.
pub fn exit_within(child: &mut Child, limit: Duration) -> Option<i32> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    None
}

/// Whether process `pid` is alive.
#[cfg(unix)]
pub fn alive(pid: &str) -> bool {
    Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
}

/// Waits up to ten seconds for `pid` to end.
#[cfg(unix)]
pub fn ends(pid: &str) -> bool {
    within_ten_seconds(|| !alive(pid))
}

/// Ends a process that outlived its test.
#[cfg(unix)]
pub fn reap(pid: &str) {
    let _ = Command::new("kill").args(["-9", pid]).stderr(Stdio::null()).status();
}

/// Kills the route helper (`ssh`, `podman` or `docker`) a `scry` runs.
#[cfg(unix)]
pub fn kill_helper(scry: u32) {
    let children = Command::new("pgrep").args(["-P", &scry.to_string()]).output().unwrap();
    let pids = out(&children);
    assert!(!pids.trim().is_empty(), "scry {scry} runs a route helper");
    for pid in pids.split_whitespace() {
        Command::new("kill").args(["-9", pid]).status().unwrap();
    }
}

/// `git` in `dir` with a fixed identity and no user configuration.
pub fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join(".no-global-config"))
        .env("GIT_AUTHOR_NAME", "Ada")
        .env("GIT_AUTHOR_EMAIL", "ada@example.com")
        .env("GIT_COMMITTER_NAME", "Ada")
        .env("GIT_COMMITTER_EMAIL", "ada@example.com")
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that runs for a minute and reads no input.
    fn lingering() -> Command {
        if cfg!(windows) {
            let mut command = Command::new("ping");
            command.args(["-n", "60", "127.0.0.1"]);
            command
        } else {
            let mut command = Command::new("sleep");
            command.arg("60");
            command
        }
    }

    /// Whether process `pid` runs, as the host's own tools say.
    fn running(pid: u32) -> bool {
        if cfg!(windows) {
            let listed = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
            String::from_utf8_lossy(&listed.stdout).split_whitespace().any(|word| word == pid.to_string())
        } else {
            Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success()
        }
    }

    #[test]
    fn a_spawned_child_is_killed_when_dropped() {
        let child = Spawned::new(lingering().stdout(Stdio::null()).spawn().unwrap());
        let pid = child.id();
        assert!(running(pid));
        drop(child);
        assert!(!running(pid), "{pid} outlived its guard");
    }

    #[test]
    fn a_child_that_exited_is_only_reaped() {
        let mut child = Spawned::new(Command::new(if cfg!(windows) { "whoami" } else { "true" }).spawn().unwrap());
        assert!(child.wait().unwrap().success());
        drop(child);
    }

    #[test]
    fn output_past_its_limit_is_an_error_and_the_child_is_killed() {
        let started = Instant::now();
        let overran = output_within(&mut lingering(), b"", Duration::from_millis(500)).unwrap_err();
        assert!(overran.contains("ran past 500ms"), "{overran}");
        assert!(started.elapsed() < Duration::from_secs(30), "took {:?}", started.elapsed());
    }

    #[test]
    fn output_within_its_limit_is_the_programs_output() {
        let mut echo = Command::new(if cfg!(windows) { "findstr" } else { "grep" });
        echo.arg("x");
        let output = output_within(&mut echo, b"x marks\nnot this\n", Duration::from_secs(60)).unwrap();
        assert!(output.status.success());
        assert_eq!(out(&output).trim_end(), "x marks");
    }
}
