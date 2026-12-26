//! Daemons for a world: one in this process, `scryned serve` as a child
//! process, and the detached daemon `scryned start` leaves behind.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::Duration;

use scryned::settings::Settings;
use scryned::{daemon, ops};
use tokio::sync::oneshot;

use crate::{World, programs};

/// A real daemon in this process, until dropped.
pub struct InProcess {
    /// Its listeners' addresses, in the order of its settings.
    pub addresses: Vec<SocketAddr>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for InProcess {
    fn drop(&mut self) {
        let _ = self.stop.take().unwrap().send(());
        self.thread.take().unwrap().join().unwrap();
    }
}

/// A world's settings unless a test writes its own: [`crate::world::SETTINGS`].
pub fn settings() -> Settings {
    Settings::parse(crate::world::SETTINGS).expect("the test settings parse")
}

/// A daemon with `world`'s directories and `settings`, in this process, once
/// it has started.
pub fn serve(world: &World, settings: Settings) -> InProcess {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (stop, stopped) = oneshot::channel();
    let paths = world.paths.clone();
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let running = daemon::start(&paths, settings, ops::system_clock()).await.unwrap();
            ready_tx.send(running.addresses.clone()).unwrap();
            let _ = stopped.await;
            drop(running);
        });
    });
    let addresses = ready_rx.recv().unwrap();
    InProcess { addresses, stop: Some(stop), thread: Some(thread) }
}

/// `scryned serve` as a child process with a world's directories, as a
/// user's service manager or a host reached over SSH runs it. Its stderr
/// goes to `scryned-serve.log` in the world. Dropped, it is stopped as a
/// service manager stops it: SIGTERM on Unix, then killed if it has not
/// exited within ten seconds.
pub struct ChildDaemon {
    child: Child,
    log: PathBuf,
}

impl ChildDaemon {
    /// The child, started; it may not answer yet.
    pub fn spawn(world: &World) -> Self {
        Self::spawn_program(world, &programs::scryned())
    }

    /// [`Self::spawn`] with another `scryned`, such as an installed one.
    pub fn spawn_program(world: &World, program: &Path) -> Self {
        Self::spawn_command(world, Command::new(program))
    }

    /// [`Self::spawn`] with a command that runs `scryned` with the arguments
    /// added to it.
    fn spawn_command(world: &World, mut command: Command) -> Self {
        let log = world.root.join("scryned-serve.log");
        let stderr = std::fs::OpenOptions::new().create(true).append(true).open(&log).unwrap();
        command.arg("serve");
        world.env(&mut command);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(stderr);
        Self { child: command.spawn().unwrap(), log }
    }

    /// The child, once it answers within ten seconds; otherwise a panic
    /// with what it wrote to stderr.
    pub fn serve(world: &World) -> Self {
        let mut daemon = Self::spawn(world);
        daemon.until_answering(world);
        daemon
    }

    /// [`Self::serve`] with another `scryned`, such as an installed one.
    pub fn serve_program(world: &World, program: &Path) -> Self {
        Self::serve_command(world, Command::new(program))
    }

    /// [`Self::serve`] with a command that runs `scryned` with the arguments
    /// added to it, such as a shell that sets something up first.
    pub fn serve_command(world: &World, command: Command) -> Self {
        let mut daemon = Self::spawn_command(world, command);
        daemon.until_answering(world);
        daemon
    }

    /// Waits up to ten seconds for a daemon to answer at `world`'s
    /// descriptor; a panic with what this child wrote to stderr if none
    /// does, or if this child exits first.
    pub fn until_answering(&mut self, world: &World) {
        self.until_answering_unless(world, None);
    }

    /// Waits as [`Self::until_answering`] does, for a daemon of another
    /// incarnation than `before`: a daemon that has let go of the lock can
    /// still accept a connection at the descriptor it left while it shuts
    /// down, so an answer alone does not show that this child took over.
    pub fn until_replacing(&mut self, world: &World, before: &str) {
        self.until_answering_unless(world, Some(before));
    }

    fn until_answering_unless(&mut self, world: &World, before: Option<&str>) {
        for _ in 0..400 {
            if let Some(descriptor) = daemon::answering(&world.paths)
                && before.is_none_or(|before| descriptor.incarnation.as_str() != before)
            {
                return;
            }
            if !self.running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let state = match self.child.try_wait() {
            Ok(Some(status)) => format!("exited ({status})"),
            _ => "never answered".to_string(),
        };
        panic!("scryned serve {state}; its stderr:\n{}", self.stderr());
    }

    /// What it, and any `scryned serve` before it in the world, wrote to
    /// stderr.
    pub fn stderr(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// Whether its stderr comes to hold `text` within ten seconds, while
    /// it runs.
    pub fn logs(&mut self, text: &str) -> bool {
        for _ in 0..400 {
            if self.stderr().contains(text) {
                return true;
            }
            if !self.running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        self.stderr().contains(text)
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Sends `signal` (`-TERM`, `-KILL`) with `kill`.
    #[cfg(unix)]
    pub fn signal(&self, signal: &str) {
        let status = Command::new("kill").args([signal, &self.child.id().to_string()]).status().unwrap();
        assert!(status.success());
    }

    /// Ends it at once, as SIGKILL or Task Manager does, and waits for it.
    pub fn kill(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }

    /// Whether it exits within ten seconds.
    pub fn exits(&mut self) -> bool {
        for _ in 0..400 {
            if self.child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    pub fn running(&mut self) -> bool {
        self.child.try_wait().unwrap().is_none()
    }
}

impl ChildDaemon {
    /// Stops it as a service manager does, if it still runs: SIGTERM on
    /// Unix, then killed if it has not exited within ten seconds. On
    /// Windows it is killed at once, as a crash would end it.
    pub fn stop(&mut self) {
        if !self.running() {
            return;
        }
        #[cfg(unix)]
        {
            let _ = Command::new("kill").args(["-TERM", &self.child.id().to_string()]).status();
            if self.exits() {
                return;
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for ChildDaemon {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The daemon `scryned start` launched for a world, which outlives the
/// starter. Dropped, it is stopped with `scry daemon stop`. A daemon that
/// refuses (it has running sessions, or nobody logged in to it) ends with
/// the starter's children on Windows, where the detached daemon is the
/// starter's child. On Unix it ends by the process ID its log gives, or as
/// the starter when the starter is still a running `scryned`, as `serve
/// --detached` is.
pub struct Detached<'a> {
    world: &'a World,
    starter: Option<u32>,
}

impl<'a> Detached<'a> {
    /// `scryned start`, as a user runs it, once it has exited.
    pub fn start(world: &'a World) -> Self {
        let mut command = Command::new(programs::scryned());
        command.arg("start");
        world.env(&mut command);
        command.stdin(Stdio::null());
        let start = command.spawn().unwrap();
        let detached = Self { world, starter: Some(start.id()) };
        let started = start.wait_with_output().unwrap();
        assert!(started.status.success(), "{}", String::from_utf8_lossy(&started.stderr));
        detached
    }

    /// A daemon the test started another way, as a script does.
    pub fn started_by(world: &'a World, starter: Option<u32>) -> Self {
        Self { world, starter }
    }
}

impl Drop for Detached<'_> {
    fn drop(&mut self) {
        // The descriptor is there while a daemon runs.
        let running = self.world.paths.descriptor().exists();
        if !running || self.world.stop() {
            return;
        }
        #[cfg(unix)]
        if !stop_logged(&self.world.paths.state)
            && let Some(starter) = self.starter
        {
            end_scryned(starter);
            crate::gone(&self.world.paths.descriptor());
        }
        #[cfg(windows)]
        if let Some(starter) = self.starter {
            stop_children(starter);
        }
    }
}

/// Stops the daemon whose process ID the last line of `state`'s
/// `scryned.log` gives, if `scryned` still runs as it, and waits up to ten
/// seconds for its descriptor to go; whether it went.
#[cfg(unix)]
pub fn stop_logged(state: &std::path::Path) -> bool {
    let log = std::fs::read_to_string(state.join(scryned::log::LOG_FILE)).unwrap_or_default();
    if let Some(pid) = log.lines().rev().find_map(logged_pid) {
        end_scryned(pid);
    }
    crate::gone(&state.join("run").join("endpoint.json"))
}

/// Sends SIGTERM to process `pid` if it is a `scryned`.
#[cfg(unix)]
fn end_scryned(pid: u32) {
    let pid = pid.to_string();
    let command = Command::new("ps").args(["-o", "comm=", "-p", &pid]).output();
    if command.is_ok_and(|command| String::from_utf8_lossy(&command.stdout).contains("scryned")) {
        let _ = Command::new("kill").args(["-TERM", &pid]).status();
    }
}

/// The process ID in a `scryned.log` line: `<time> scryned[<pid>]: …`.
#[cfg(unix)]
fn logged_pid(line: &str) -> Option<u32> {
    let (_, rest) = line.split_once(" scryned[")?;
    let (pid, _) = rest.split_once("]: ")?;
    pid.parse().ok()
}

/// Ends the processes `parent` started, with Windows PowerShell: there, the
/// detached daemon is its starter's child.
pub fn stop_children(parent: u32) {
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            "Get-CimInstance Win32_Process -Filter 'ParentProcessId={parent}' | Invoke-CimMethod -MethodName Terminate | Out-Null"
        ))
        .stdin(Stdio::null())
        .status();
}

/// Stops the detached daemon serving `state`, found by its environment, and
/// waits up to ten seconds for its descriptor to go; whether it went.
#[cfg(target_os = "linux")]
pub fn stop_detached(state: &std::path::Path) -> bool {
    let needle = format!("SCRYNED_STATE_DIR={}", state.display());
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let Ok(environ) = std::fs::read(entry.path().join("environ")) else { continue };
        let pid = entry.file_name().to_string_lossy().into_owned();
        let daemon = std::fs::read(entry.path().join("comm")).is_ok_and(|comm| comm.starts_with(b"scryned"));
        if daemon && environ.split(|&b| b == 0).any(|var| var == needle.as_bytes()) {
            let _ = Command::new("kill").arg(&pid).status();
        }
    }
    crate::gone(&state.join("run").join("endpoint.json"))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_log_line_gives_the_daemons_process_id() {
        assert_eq!(logged_pid("2026-12-07T09:30:00Z scryned[4242]: serving wss://127.0.0.1:1/rpc"), Some(4242));
        assert_eq!(logged_pid("2026-12-07T09:30:00Z scryned[x]: stopped"), None);
        assert_eq!(logged_pid("a line some program wrote"), None);
    }
}
