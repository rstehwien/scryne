//! Daemons for a world: one in this process, `scryned serve` as a child
//! process, and the detached daemon `scryned start` leaves behind.

use std::net::SocketAddr;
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

/// Waits up to ten seconds for a daemon to answer at `world`'s descriptor.
pub fn until_answering(world: &World) {
    for _ in 0..400 {
        if daemon::answering(&world.paths).is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("the daemon never answered");
}

/// `scryned serve` as a child process with a world's directories, as a
/// user's service manager or a host reached over SSH runs it. Dropped, it is
/// stopped as a service manager stops it: SIGTERM on Unix, then killed if it
/// has not exited within ten seconds.
pub struct ChildDaemon(Child);

impl ChildDaemon {
    /// The child, started; it may not answer yet.
    pub fn spawn(world: &World) -> Self {
        let mut command = Command::new(programs::scryned());
        command.arg("serve");
        world.env(&mut command);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        Self(command.spawn().unwrap())
    }

    /// The child, once it answers.
    pub fn serve(world: &World) -> Self {
        let daemon = Self::spawn(world);
        until_answering(world);
        daemon
    }

    pub fn id(&self) -> u32 {
        self.0.id()
    }

    /// Sends `signal` (`-TERM`, `-KILL`) with `kill`.
    #[cfg(unix)]
    pub fn signal(&self, signal: &str) {
        let status = Command::new("kill").args([signal, &self.0.id().to_string()]).status().unwrap();
        assert!(status.success());
    }

    /// Ends it at once, as SIGKILL or Task Manager does, and waits for it.
    pub fn kill(&mut self) {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
    }

    /// Whether it exits within ten seconds.
    pub fn exits(&mut self) -> bool {
        for _ in 0..400 {
            if self.0.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    pub fn running(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl Drop for ChildDaemon {
    fn drop(&mut self) {
        if !self.running() {
            return;
        }
        #[cfg(unix)]
        {
            let _ = Command::new("kill").args(["-TERM", &self.0.id().to_string()]).status();
            if self.exits() {
                return;
            }
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The daemon `scryned start` launched for a world, which outlives the
/// starter. Dropped, it is stopped with `scry daemon stop`; on Windows, where
/// the detached daemon is the starter's child, a daemon that refuses (it has
/// running sessions) ends with the starter's children.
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
        if running
            && !self.world.stop()
            && cfg!(windows)
            && let Some(starter) = self.starter
        {
            stop_children(starter);
        }
    }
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
