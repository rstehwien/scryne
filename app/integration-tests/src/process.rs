//! Small helpers around processes and their output.

use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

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
