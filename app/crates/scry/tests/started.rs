//! A daemon `scryned start` launched, as a user's is: it keeps no pipe its
//! launcher was given, and on Windows Ctrl+C typed into a session reaches
//! the program it runs.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Child;
use std::process::{Command, Output, Stdio};
#[cfg(windows)]
use std::sync::{Arc, Mutex};
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::Time;
use scryned::credentials::Store;
use scryned::ops;
use scryned::paths::Paths;

/// `scryned`, built beside `scry` by `cargo test --workspace`.
fn scryned() -> PathBuf {
    let scryned =
        PathBuf::from(env!("CARGO_BIN_EXE_scry")).with_file_name(format!("scryned{}", std::env::consts::EXE_SUFFIX));
    assert!(scryned.exists(), "run through `cargo test --workspace`, which builds scryned");
    scryned
}

/// Separate daemon and client directories, and the daemon `scryned start`
/// launched, stopped when dropped.
struct World {
    root: PathBuf,
    paths: Paths,
    starter: Option<u32>,
}

impl World {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("scry-started-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("work")).unwrap();
        let state = root.join("daemon");
        let paths = Paths { settings: root.join("settings.jsonc"), runtime: state.join("run"), state };
        Self { root, paths, starter: None }
    }

    fn env(&self, command: &mut Command) {
        command
            .env("SCRYNED_STATE_DIR", &self.paths.state)
            .env("SCRYNED_CONFIG", &self.paths.settings)
            .env_remove("SCRYNED_RUNTIME_DIR")
            .env("SCRYNE_CLIENT_DIR", self.root.join("client"))
            .env("SCRYNE_CREDENTIAL_STORE", "file")
            .env_remove("SCRYNE_SESSION_ID")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    }

    /// `scryned start`, as a user runs it.
    #[cfg(windows)]
    fn start(&mut self) {
        let mut command = Command::new(scryned());
        command.arg("start");
        self.env(&mut command);
        command.stdin(Stdio::null());
        let start = command.spawn().unwrap();
        self.starter = Some(start.id());
        let started = start.wait_with_output().unwrap();
        assert!(started.status.success(), "{}", String::from_utf8_lossy(&started.stderr));
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_scry"));
        command.args(args);
        self.env(&mut command);
        command
    }

    fn scry(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self.command(args).spawn().unwrap();
        child.stdin.as_mut().unwrap().write_all(stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    fn login(&self) {
        let mut store = Store::open(&self.paths.state, 64).unwrap();
        let now = Time::from_unix_millis(ops::system_clock()());
        let secret = store
            .issue(scryned::server::new_id(), "test", CredentialSource::Cli, now, scryned::server::random32())
            .unwrap();
        let login = self.scry(&["login"], &format!("{secret}\n"));
        assert!(login.status.success(), "{}", String::from_utf8_lossy(&login.stderr));
    }

    /// `scry daemon stop` at the revision `scry daemon inspect` gives, for a
    /// daemon with no sessions running; whether it stopped.
    fn stop(&self) -> bool {
        let inspected = self.scry(&["daemon", "inspect"], "");
        let inspected = String::from_utf8_lossy(&inspected.stdout).into_owned();
        let Some(revision) = inspected.lines().find_map(|line| line.strip_prefix("revision\t")) else {
            return false;
        };
        self.scry(&["daemon", "stop", "--rev", revision], "").status.success()
    }

    /// The session's state column in `scry ls`.
    #[cfg(windows)]
    fn state_of(&self, session: &str) -> String {
        let listed = self.scry(&["ls"], "");
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        let line = listed.lines().find(|line| line.starts_with(session)).unwrap_or_default();
        line.split('\t').nth(2).unwrap_or_default().to_string()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // The descriptor is there while a daemon runs; `scry` would start
        // one if none did. A daemon with a running session refuses `stop`;
        // on Windows the detached daemon is the starter's child, and ends
        // with it.
        let running = self.paths.runtime.join("endpoint.json").exists();
        if running
            && !self.stop()
            && cfg!(windows)
            && let Some(starter) = self.starter
        {
            let _ = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command"])
                .arg(format!(
                    "Get-CimInstance Win32_Process -Filter 'ParentProcessId={starter}' | Invoke-CimMethod -MethodName Terminate | Out-Null"
                ))
                .stdin(Stdio::null())
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Reads a child's standard output on a thread, so a test can wait for text.
#[cfg(windows)]
struct Watched {
    seen: Arc<Mutex<Vec<u8>>>,
}

#[cfg(windows)]
impl Watched {
    fn new(mut stdout: impl Read + Send + 'static) -> Self {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n) = stdout.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                kept.lock().unwrap().extend_from_slice(&buffer[..n]);
            }
        });
        Self { seen }
    }

    fn wait_for(&self, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if String::from_utf8_lossy(&self.seen.lock().unwrap()).contains(text) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("never saw {text:?} in {:?}", String::from_utf8_lossy(&self.seen.lock().unwrap()));
    }
}

/// Ends the attach if the test fails before it does.
#[cfg(windows)]
struct Attached(Child);

#[cfg(windows)]
impl Drop for Attached {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(windows)]
#[test]
fn ctrl_c_stops_a_program_in_a_session_of_a_started_daemon() {
    let mut world = World::new("ctrl-c");
    world.start();
    world.login();
    let work = world.root.join("work");
    let added = world.scry(&["root", "add", work.to_str().unwrap()], "");
    assert!(added.status.success(), "{}", String::from_utf8_lossy(&added.stderr));
    let created = world.scry(&["new", "--cwd", work.to_str().unwrap(), "--", "ping.exe", "-t", "127.0.0.1"], "");
    assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
    let session = String::from_utf8_lossy(&created.stdout).trim().to_string();

    let mut attach = Attached(world.command(&["attach", &session]).spawn().unwrap());
    let screen = Watched::new(attach.0.stdout.take().unwrap());
    screen.wait_for("127.0.0.1");
    let mut keys = attach.0.stdin.take().unwrap();
    keys.write_all(b"\x03").unwrap();
    keys.flush().unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut state = world.state_of(&session);
    while !state.starts_with("exited") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        state = world.state_of(&session);
    }
    assert!(state.starts_with("exited"), "Ctrl+C did not stop ping: the session is {state:?}");
}

/// A script whose output is read through a pipe runs `scryned start` with
/// its own output in a file, so the pipe reaches `scryned start` as an
/// inherited handle or descriptor that is not one of its standard ones.
#[cfg(windows)]
fn script_starting(scryned: &Path, output: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new("cmd.exe");
    command.raw_arg(format!("/d /c \"\"{}\" start > \"{}\" 2>&1\"", scryned.display(), output.display()));
    command
}

/// As on Windows; on Unix a shell passes a descriptor it opened, here 9,
/// without close-on-exec.
#[cfg(unix)]
fn script_starting(scryned: &Path, output: &Path) -> Command {
    let mut command = Command::new("sh");
    command.args(["-c", r#"exec "$0" start 9>&1 >"$1" 2>&1"#]).arg(scryned).arg(output);
    command
}

#[test]
fn the_daemon_keeps_no_pipe_its_launcher_was_given() {
    let world = World::new("handles");
    let started = world.root.join("start.out");
    let mut command = script_starting(&scryned(), &started);
    world.env(&mut command);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    let mut script = command.spawn().unwrap();
    let mut output = script.stdout.take().unwrap();
    assert!(script.wait().unwrap().success(), "{}", std::fs::read_to_string(&started).unwrap_or_default());
    world.login();

    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut rest = Vec::new();
        let _ = done.send(output.read_to_end(&mut rest).map(|_| rest));
    });
    let closed = ended.recv_timeout(Duration::from_secs(10));
    assert!(world.stop(), "the daemon stops");
    assert!(closed.is_ok(), "the script's output stays open while the daemon runs");
}
