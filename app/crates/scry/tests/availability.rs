//! Availability with real processes (Phase 13): `scryned serve` as a
//! child, killed with SIGTERM and SIGKILL, a killed client, `scry daemon
//! stop` bound to the inspected revision, and a retiring daemon holding
//! the writer lock until it has drained. Unix only: the tests send
//! signals.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::Time;
use scryned::credentials::Store;
use scryned::paths::Paths;
use scryned::{daemon, ops};

static WORLDS: AtomicUsize = AtomicUsize::new(0);

/// Separate daemon and client directories for one test.
struct World {
    root: PathBuf,
    paths: Paths,
    client: PathBuf,
    work: PathBuf,
}

impl World {
    fn new() -> Self {
        let n = WORLDS.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("scry-availability-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let state = root.join("daemon");
        let paths = Paths { settings: root.join("settings.jsonc"), runtime: state.join("run"), state };
        std::fs::create_dir_all(root.join("work")).unwrap();
        let work = std::fs::canonicalize(root.join("work")).unwrap();
        Self { client: root.join("client"), root, paths, work }
    }

    fn env(&self, command: &mut Command) {
        command
            .env("HOME", &self.root)
            .env("SCRYNED_STATE_DIR", &self.paths.state)
            .env("SCRYNED_CONFIG", &self.paths.settings)
            .env_remove("SCRYNED_RUNTIME_DIR")
            .env("SCRYNE_CLIENT_DIR", &self.client)
            .env("SCRYNE_CREDENTIAL_STORE", "file")
            .env("SCRYNED_BIN", self.root.join("no-such-scryned"))
            .env_remove("SCRYNE_SESSION_ID")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    }

    /// `scryned serve` as a child process, once it answers.
    fn serve(&self) -> Daemon {
        let daemon = self.spawn_daemon();
        self.until_answering();
        daemon
    }

    fn spawn_daemon(&self) -> Daemon {
        let scryned = PathBuf::from(env!("CARGO_BIN_EXE_scry")).with_file_name("scryned");
        assert!(scryned.exists(), "run through `cargo test --workspace`, which builds scryned");
        let mut command = Command::new(scryned);
        command.arg("serve");
        self.env(&mut command);
        command.stdout(Stdio::null()).stderr(Stdio::null());
        Daemon(command.spawn().unwrap())
    }

    fn until_answering(&self) {
        for _ in 0..200 {
            if daemon::answering(&self.paths).is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("the daemon never answered");
    }

    fn login(&self) {
        let mut store = Store::open(&self.paths.state, 64).unwrap();
        let now = Time::from_unix_millis(ops::system_clock()());
        let secret = store
            .issue(scryned::server::new_id(), "test", CredentialSource::Cli, now, scryned::server::random32())
            .unwrap();
        let login = self.scry(&["login"], &format!("{secret}\n"));
        assert_eq!(code(&login), 0, "{}", err(&login));
        assert_eq!(code(&self.scry(&["root", "add", self.work.to_str().unwrap()], "")), 0);
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_scry"));
        command.args(args);
        self.env(&mut command);
        command
    }

    fn scry(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self.command(args).spawn().unwrap();
        std::io::Write::write_all(child.stdin.as_mut().unwrap(), stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    /// A session whose program writes its process ID to `pid` and then
    /// echoes what it is sent.
    fn session(&self, pid: &str) -> String {
        let script = format!("echo $$ > {}; exec cat", self.root.join(pid).display());
        let cwd = self.work.to_str().unwrap();
        let created = self.scry(&["new", "--cwd", cwd, "--", "/bin/sh", "-c", &script], "");
        assert_eq!(code(&created), 0, "{}", err(&created));
        out(&created).trim().to_string()
    }

    /// The process ID a session's program wrote.
    fn pid(&self, name: &str) -> String {
        for _ in 0..200 {
            if let Ok(pid) = std::fs::read_to_string(self.root.join(name))
                && !pid.trim().is_empty()
            {
                return pid.trim().to_string();
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("{name} was never written");
    }

    /// `scry daemon inspect` as name and value pairs.
    fn inspect(&self) -> Vec<(String, String)> {
        let inspected = self.scry(&["daemon", "inspect"], "");
        assert_eq!(code(&inspected), 0, "{}", err(&inspected));
        out(&inspected)
            .lines()
            .map(|line| {
                let (name, value) = line.split_once('\t').unwrap();
                (name.to_string(), value.to_string())
            })
            .collect()
    }

    fn revision(&self) -> String {
        self.inspect().into_iter().find(|(name, _)| name == "revision").unwrap().1
    }

    /// The state column of `scry ls` for `session`.
    fn state_of(&self, session: &str) -> String {
        let listed = self.scry(&["ls"], "");
        assert_eq!(code(&listed), 0, "{}", err(&listed));
        let line = out(&listed).lines().find(|line| line.starts_with(session)).map(str::to_string);
        line.map(|line| line.split('\t').nth(2).unwrap_or_default().to_string()).unwrap_or_default()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A child process, killed when dropped.
struct Daemon(Child);

impl Daemon {
    fn signal(&self, signal: &str) {
        let status = Command::new("kill").args([signal, &self.0.id().to_string()]).status().unwrap();
        assert!(status.success());
    }

    /// Whether it exits within ten seconds.
    fn exits(&mut self) -> bool {
        for _ in 0..400 {
            if self.0.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    fn running(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn alive(pid: &str) -> bool {
    Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success()
}

/// Waits up to ten seconds for `pid` to end.
fn ends(pid: &str) -> bool {
    for _ in 0..400 {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

/// Ends a process that outlived its test.
fn reap(pid: &str) {
    let _ = Command::new("kill").args(["-9", pid]).stderr(Stdio::null()).status();
}

fn gone(path: &Path) -> bool {
    for _ in 0..400 {
        if !path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

/// Reads a child's output on a thread, so a test can wait for text.
struct Watched(Arc<Mutex<Vec<u8>>>);

impl Watched {
    fn new(mut stdout: impl std::io::Read + Send + 'static) -> Self {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n) = std::io::Read::read(&mut stdout, &mut buffer) {
                if n == 0 {
                    break;
                }
                kept.lock().unwrap().extend_from_slice(&buffer[..n]);
            }
        });
        Self(seen)
    }

    fn wait_for(&self, needle: &str) {
        for _ in 0..400 {
            if String::from_utf8_lossy(&self.0.lock().unwrap()).contains(needle) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("{needle:?} never appeared in {:?}", String::from_utf8_lossy(&self.0.lock().unwrap()));
    }
}

#[test]
fn sigterm_ends_the_daemon_and_its_sessions_are_lost_at_the_next_start() {
    let world = World::new();
    let mut first = world.serve();
    world.login();
    let session = world.session("sigterm.pid");
    let shell = world.pid("sigterm.pid");
    first.signal("-TERM");
    let exited = first.exits();
    let descriptor_gone = gone(&world.paths.descriptor());
    let shell_ended = ends(&shell);
    reap(&shell);
    assert!(exited, "SIGTERM ends the daemon");
    assert!(descriptor_gone, "it removes its descriptor");
    assert!(shell_ended, "its sessions' programs end with it");

    let _second = world.serve();
    assert_eq!(world.state_of(&session), "lost", "a session the daemon did not see end is lost");
}

#[test]
fn a_killed_daemon_leaves_a_stale_descriptor_and_the_next_start_recovers() {
    let world = World::new();
    let mut first = world.serve();
    world.login();
    let session = world.session("kill.pid");
    let shell = world.pid("kill.pid");
    let before = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    first.signal("-KILL");
    assert!(first.exits());
    let shell_ended = ends(&shell);
    reap(&shell);
    assert!(shell_ended, "the program loses its terminal with the daemon");
    assert!(world.paths.descriptor().exists(), "nothing removed the descriptor");
    assert!(daemon::answering(&world.paths).is_none(), "and nothing answers it");
    let refused = world.scry(&["ls"], "");
    assert_ne!(code(&refused), 0, "a client cannot reach the killed daemon");

    let _second = world.serve();
    let after = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    assert_ne!(before, after, "a new incarnation took over the stale descriptor");
    assert_eq!(world.state_of(&session), "lost");
}

#[test]
fn a_killed_client_leaves_its_session_running_and_attachable() {
    let world = World::new();
    let _daemon = world.serve();
    world.login();
    let session = world.session("client.pid");
    let shell = world.pid("client.pid");
    let mut attach = world.command(&["attach", &session]).spawn().unwrap();
    let screen = Watched::new(attach.stdout.take().unwrap());
    let mut keys = attach.stdin.take().unwrap();
    std::io::Write::write_all(&mut keys, b"before-kill\r").unwrap();
    screen.wait_for("before-kill");
    attach.kill().unwrap();
    attach.wait().unwrap();
    assert_eq!(world.state_of(&session), "running", "the session outlives its client");
    assert!(alive(&shell));

    let mut again = world.command(&["attach", &session]).spawn().unwrap();
    let screen = Watched::new(again.stdout.take().unwrap());
    screen.wait_for("before-kill");
    let mut keys = again.stdin.take().unwrap();
    std::io::Write::write_all(&mut keys, b"after-kill\r").unwrap();
    screen.wait_for("after-kill");
    std::io::Write::write_all(&mut keys, b"\x1d").unwrap();
    let detached = again.wait_with_output().unwrap();
    reap(&shell);
    assert_eq!(code(&detached), 0, "{}", err(&detached));
}

#[test]
fn daemon_stop_needs_the_current_revision_and_its_outcome_survives_the_exit() {
    let world = World::new();
    let mut daemon = world.serve();
    world.login();
    let session = world.session("stop.pid");
    let shell = world.pid("stop.pid");
    let stale = world.revision();
    let _later = world.session("stop-later.pid");
    let later_shell = world.pid("stop-later.pid");
    let refused = world.scry(&["daemon", "stop", "--rev", &stale, "--session", &session], "");
    assert_eq!(code(&refused), 1, "a stale revision is refused: {}", err(&refused));
    assert!(daemon.running() && alive(&shell) && alive(&later_shell), "nothing stopped");

    let listed = world.scry(&["ls"], "");
    let sessions: Vec<String> = out(&listed).lines().map(|line| line.split('\t').next().unwrap().to_string()).collect();
    let mut args = vec!["daemon", "stop", "--rev"];
    let revision = world.revision();
    args.push(&revision);
    for session in &sessions {
        args.extend(["--session", session.as_str()]);
    }
    let stopped = world.scry(&args, "");
    assert_eq!(code(&stopped), 0, "{}", err(&stopped));
    let operation = out(&stopped).trim().strip_prefix("stopped\t").unwrap().to_string();
    let exited = daemon.exits();
    let shells_ended = ends(&shell) && ends(&later_shell);
    reap(&shell);
    reap(&later_shell);
    assert!(exited, "the stopped daemon exits");
    assert!(shells_ended, "the confirmed sessions ended");
    assert!(gone(&world.paths.descriptor()));

    let _next = world.serve();
    let got = world.scry(&["op", "get", &operation], "");
    assert_eq!(code(&got), 0, "{}", err(&got));
    assert!(out(&got).contains("daemon.stop"), "{}", out(&got));
    assert!(out(&got).contains("succeeded"), "{}", out(&got));
    assert!(world.state_of(&session).starts_with("exited"), "an ended session is not lost");
}

#[test]
fn a_retiring_daemon_keeps_the_lock_until_its_sessions_end() {
    let world = World::new();
    let mut old = world.serve();
    world.login();
    let session = world.session("retire.pid");
    let shell = world.pid("retire.pid");
    let before = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    let retired = world.scry(&["daemon", "retire", "--rev", &world.revision()], "");
    assert_eq!(code(&retired), 0, "{}", err(&retired));
    assert_eq!(out(&retired).trim(), "draining");
    let refused = world.scry(&["new", "--cwd", world.work.to_str().unwrap(), "--", "/bin/sh"], "");
    assert_eq!(code(&refused), 1, "no new sessions while draining: {}", err(&refused));

    // The replacement waits on the lock while the old daemon drains.
    let mut replacement = world.spawn_daemon();
    std::thread::sleep(Duration::from_millis(500));
    assert!(replacement.running());
    assert!(old.running(), "a running session keeps the retiring daemon");
    assert_eq!(daemon::read_descriptor(&world.paths).unwrap().incarnation, before, "the old daemon still serves");

    // The session ends; the old daemon exits; the replacement takes over.
    let listed = world.scry(&["ls"], "");
    let revision = out(&listed).lines().next().unwrap().split('\t').nth(1).unwrap().to_string();
    let ended = world.scry(&["end", &session, "--rev", &revision], "");
    assert_eq!(code(&ended), 0, "termination continues while draining: {}", err(&ended));
    let exited = old.exits();
    reap(&shell);
    assert!(exited, "the drained daemon exits");
    world.until_answering();
    let after = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    assert_ne!(before, after, "the replacement took the lock");
    assert!(replacement.running());
    assert!(world.inspect().iter().any(|(name, value)| name == "state" && value == "running"));
}
