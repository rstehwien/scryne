//! A daemon's life as real processes: `scryned serve` as a child, killed
//! with SIGTERM and SIGKILL, a killed client, `scry daemon stop` bound to the
//! inspected revision, and a retiring daemon holding the writer lock until it
//! has drained (Unix: the tests send signals); a daemon `scryned start`
//! launched, as a user's is, which keeps no pipe its launcher was given and,
//! on Windows, lets Ctrl+C typed into a session reach the program it runs;
//! and, on every system, a second start, a killed attach, a crash and the
//! next command, stop and retire bound to what the user confirmed, and a
//! replacement waiting for a stopped daemon to exit. On Windows, where CI
//! sets `SCRYNE_TEST_REAL_SERVICE=1`, the real logon task starts a daemon.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use scryne_integration_tests::stop_children;
use scryne_integration_tests::{
    ChildDaemon, Detached, Watched, World, code, err, fields, gone, out, scryned, serve, settings,
};
#[cfg(unix)]
use scryne_integration_tests::{alive, ends, reap};
use scryned::daemon;

/// Logs in and registers the work directory as a root.
#[cfg(unix)]
fn login(world: &World) {
    world.login();
    assert_eq!(code(&world.scry(&["root", "add", world.work.to_str().unwrap()], "")), 0);
}

/// A session whose program writes its process ID to `pid` and then
/// echoes what it is sent.
#[cfg(unix)]
fn start_session(world: &World, pid: &str) -> String {
    let script = format!("echo $$ > {}; exec cat", world.root.join(pid).display());
    let cwd = world.work.to_str().unwrap();
    let created = world.scry(&["new", "--cwd", cwd, "--", "/bin/sh", "-c", &script], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    out(&created).trim().to_string()
}

/// The process ID a session's program wrote.
#[cfg(unix)]
fn pid_of(world: &World, name: &str) -> String {
    for _ in 0..200 {
        if let Ok(pid) = std::fs::read_to_string(world.root.join(name))
            && !pid.trim().is_empty()
        {
            return pid.trim().to_string();
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("{name} was never written");
}

#[cfg(unix)]
#[test]
fn sigterm_ends_the_daemon_and_its_sessions_are_lost_at_the_next_start() {
    let world = World::new();
    let mut first = ChildDaemon::serve(&world);
    login(&world);
    let session = start_session(&world, "sigterm.pid");
    let shell = pid_of(&world, "sigterm.pid");
    first.signal("-TERM");
    let exited = first.exits();
    let descriptor_gone = gone(&world.paths.descriptor());
    let shell_ended = ends(&shell);
    reap(&shell);
    assert!(exited, "SIGTERM ends the daemon");
    assert!(descriptor_gone, "it removes its descriptor");
    assert!(shell_ended, "its sessions' programs end with it");

    let _second = ChildDaemon::serve(&world);
    assert_eq!(world.state_of(&session), "lost", "a session the daemon did not see end is lost");
}

/// A program that ignores the hangup its closing terminal sends would
/// outlive a daemon that only closed the terminal.
#[cfg(unix)]
#[test]
fn sigterm_ends_programs_that_ignore_the_hangup() {
    let world = World::new();
    let mut daemon = ChildDaemon::serve(&world);
    login(&world);
    let programs: Vec<String> = (0..8)
        .map(|n| {
            let file = world.root.join(format!("stubborn{n}.pid"));
            let script = format!("trap '' HUP; echo $$ > '{}'; while :; do sleep 1; done", file.display());
            let cwd = world.work.to_str().unwrap();
            let created = world.scry(&["new", "--cwd", cwd, "--", "/bin/sh", "-c", &script], "");
            assert_eq!(code(&created), 0, "{}", err(&created));
            pid_of(&world, &format!("stubborn{n}.pid"))
        })
        .collect();
    let signalled = std::time::Instant::now();
    daemon.signal("-TERM");
    let exited = daemon.exits();
    let took = signalled.elapsed();
    let ended: Vec<bool> = programs.iter().map(|pid| ends(pid)).collect();
    for pid in &programs {
        reap(pid);
    }
    assert!(exited, "SIGTERM ends the daemon");
    assert!(took < Duration::from_secs(4), "it waited {took:?}, not only for its sessions");
    assert!(ended.iter().all(|ended| *ended), "every program ends with the daemon: {ended:?}");
}

/// A script that starts the daemon with `&` or `nohup` makes it ignore
/// Ctrl+C, Ctrl+\ or a hangup; the programs in its sessions still end on them.
#[cfg(unix)]
#[test]
fn sessions_take_signals_that_the_daemon_was_started_ignoring() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    let started = world.root.join("in-background");
    let scryned = scryne_integration_tests::bin_dir().join("scryned");
    std::fs::write(&started, format!("#!/bin/sh\ntrap '' INT QUIT HUP\nexec '{}' \"$@\"\n", scryned.display()))
        .unwrap();
    std::fs::set_permissions(&started, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _daemon = ChildDaemon::serve_program(&world, &started);
    login(&world);
    for signal in ["INT", "QUIT", "HUP"] {
        let survived = world.root.join(signal);
        let script = format!("kill -{signal} $$; echo survived > '{}'", survived.display());
        let created = world.scry(&["new", "--cwd", world.work.to_str().unwrap(), "--", "/bin/sh", "-c", &script], "");
        assert_eq!(code(&created), 0, "{}", err(&created));
        let session = out(&created).trim().to_string();
        let ended = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            world.state_of(&session).starts_with("exited")
        });
        assert!(ended, "{signal}: {}", world.state_of(&session));
        assert!(!survived.exists(), "SIG{signal} ended the program");
    }
}

#[cfg(unix)]
#[test]
fn a_killed_daemon_leaves_a_stale_descriptor_and_the_next_start_recovers() {
    let world = World::new();
    let mut first = ChildDaemon::serve(&world);
    login(&world);
    let session = start_session(&world, "kill.pid");
    let shell = pid_of(&world, "kill.pid");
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

    let _second = ChildDaemon::serve(&world);
    let after = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    assert_ne!(before, after, "a new incarnation took over the stale descriptor");
    assert_eq!(world.state_of(&session), "lost");
}

#[cfg(unix)]
#[test]
fn a_killed_client_leaves_its_session_running_and_attachable() {
    let world = World::new();
    let _daemon = ChildDaemon::serve(&world);
    login(&world);
    let session = start_session(&world, "client.pid");
    let shell = pid_of(&world, "client.pid");
    let mut attach = world.spawn(&["attach", &session]);
    let screen = Watched::new(attach.stdout.take().unwrap());
    let mut keys = attach.stdin.take().unwrap();
    std::io::Write::write_all(&mut keys, b"before-kill\r").unwrap();
    screen.wait_for("before-kill");
    attach.kill().unwrap();
    attach.wait().unwrap();
    assert_eq!(world.state_of(&session), "running", "the session outlives its client");
    assert!(alive(&shell));

    let mut again = world.spawn(&["attach", &session]);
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

#[cfg(unix)]
#[test]
fn daemon_stop_needs_the_current_revision_and_its_outcome_survives_the_exit() {
    let world = World::new();
    let mut daemon = ChildDaemon::serve(&world);
    login(&world);
    let session = start_session(&world, "stop.pid");
    let shell = pid_of(&world, "stop.pid");
    let stale = world.revision();
    let _later = start_session(&world, "stop-later.pid");
    let later_shell = pid_of(&world, "stop-later.pid");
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

    let _next = ChildDaemon::serve(&world);
    let got = world.scry(&["op", "get", &operation], "");
    assert_eq!(code(&got), 0, "{}", err(&got));
    assert!(out(&got).contains("daemon.stop"), "{}", out(&got));
    assert!(out(&got).contains("succeeded"), "{}", out(&got));
    assert!(world.state_of(&session).starts_with("exited"), "an ended session is not lost");
}

#[cfg(unix)]
#[test]
fn a_retiring_daemon_keeps_the_lock_until_its_sessions_end() {
    let world = World::new();
    let mut old = ChildDaemon::serve(&world);
    login(&world);
    let session = start_session(&world, "retire.pid");
    let shell = pid_of(&world, "retire.pid");
    let before = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    let retired = world.scry(&["daemon", "retire", "--rev", &world.revision()], "");
    assert_eq!(code(&retired), 0, "{}", err(&retired));
    assert_eq!(out(&retired).trim(), "draining");
    let refused = world.scry(&["new", "--cwd", world.work.to_str().unwrap(), "--", "/bin/sh"], "");
    assert_eq!(code(&refused), 1, "no new sessions while draining: {}", err(&refused));

    // The replacement waits on the lock while the old daemon drains, past
    // the moment in which a refusal is retried.
    let mut replacement = ChildDaemon::spawn(&world);
    assert!(replacement.logs("waiting for the leaving scryned to exit"), "{}", replacement.stderr());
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
    replacement.until_replacing(&world, before.as_str());
    let after = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    assert_ne!(before, after, "the replacement took the lock");
    assert!(replacement.running());
    assert!(world.inspect().iter().any(|(name, value)| name == "state" && value == "running"));
}

/// A replacement started once `scry daemon stop` has succeeded waits for
/// the stopped daemon to let go of the writer lock, however long its
/// connections take to close. A daemon in this process stands for one slow
/// to exit: it holds the lock until the test drops it.
#[test]
fn a_replacement_waits_for_a_stopped_daemon_to_exit() {
    let world = World::new();
    let old = serve(&world, settings());
    world.login();
    let before = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    assert!(world.stop(), "the daemon stops");

    // The replacement waits on the lock, past the moment in which a refusal
    // is retried.
    let mut replacement = ChildDaemon::spawn(&world);
    assert!(replacement.logs("waiting for the leaving scryned to exit"), "{}", replacement.stderr());
    assert!(replacement.running());

    // The old daemon exits; the replacement takes over.
    drop(old);
    replacement.until_replacing(&world, before.as_str());
    let after = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    assert_ne!(before, after, "the replacement took the lock");
}

#[cfg(windows)]
#[test]
fn ctrl_c_stops_a_program_in_a_session_of_a_started_daemon() {
    let world = World::new();
    let _daemon = Detached::start(&world);
    world.login();
    let work = world.root.join("work");
    let added = world.scry(&["root", "add", work.to_str().unwrap()], "");
    assert!(added.status.success(), "{}", String::from_utf8_lossy(&added.stderr));
    let created = world.scry(&["new", "--cwd", work.to_str().unwrap(), "--", "ping.exe", "-t", "127.0.0.1"], "");
    assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
    let session = String::from_utf8_lossy(&created.stdout).trim().to_string();

    let mut attach = world.spawn(&["attach", &session]);
    let screen = Watched::new(attach.stdout.take().unwrap());
    screen.wait_for("127.0.0.1");
    let mut keys = attach.stdin.take().unwrap();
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

/// `scryned serve --detached` run straight, as the TUI sandbox scripts run
/// it, makes its missing state directory this user's alone: a plain new
/// directory is the Administrators' under an elevated Windows token (CI's),
/// and the daemon refuses that.
#[test]
fn a_detached_serve_makes_its_missing_state_directory_and_answers() {
    let world = World::new();
    assert!(!world.paths.state.exists());
    let mut command = Command::new(scryned());
    command.args(["serve", "--detached"]);
    world.env(&mut command);
    let mut serve = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let daemon = Detached::started_by(&world, Some(serve.id()));
    let deadline = Instant::now() + Duration::from_secs(10);
    let answered = loop {
        if daemon::answering(&world.paths).is_some() {
            break true;
        }
        if serve.try_wait().unwrap().is_some() || Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let log = std::fs::read_to_string(world.paths.state.join("scryned.log")).unwrap_or_default();
    drop(daemon);
    let _ = serve.kill();
    let status = serve.wait().unwrap();
    assert!(answered, "scryned serve --detached never answered ({status}); its log:\n{log}");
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
    let world = World::new();
    let started = world.root.join("start.out");
    let mut command = script_starting(&scryned(), &started);
    world.env(&mut command);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    let mut script = command.spawn().unwrap();
    let _daemon = Detached::started_by(&world, None);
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

/// `scryned start` with its output on pipes, as a script that reads it has:
/// the detached daemon must not hold the starter's output open.
#[cfg(windows)]
#[test]
fn a_piped_start_closes_its_output_when_it_exits() {
    let world = World::new();
    let mut command = Command::new(scryned());
    command.arg("start");
    world.env(&mut command);
    let mut start = command.stdin(Stdio::null()).spawn().unwrap();
    let starter = start.id();
    let mut stdout = start.stdout.take().unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let read = stdout.read_to_string(&mut text);
        let _ = sender.send(read.map(|_| text));
    });
    let mut stderr = start.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let status = start.wait().unwrap();
    let output = receiver.recv_timeout(Duration::from_secs(5));
    stop_children(starter);
    let log = std::fs::read_to_string(world.paths.state.join("scryned.log")).unwrap_or_default();

    let errors = if output.is_ok() { errors.join().unwrap() } else { String::from("(stderr held open)") };
    assert!(status.success(), "scryned start failed: {status}\nstderr: {errors}\ndaemon log: {log}");
    let output = output.expect("stdout stays open after scryned start exits: the daemon holds it").unwrap();
    assert_eq!(output.trim(), "scryned started");
}

/// The work directory as `scry` is given it (without the `\\?\` prefix a
/// canonical Windows path carries), once the world is logged in and has it
/// as a root.
fn registered(world: &World) -> String {
    world.login();
    let work = world.work.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let added = world.scry(&["root", "add", &work], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    work
}

/// A program that waits for what is typed and shows it, and the text its
/// first screen shows: `cat` under `sh`, or `cmd.exe` at its prompt.
fn waiting() -> (&'static [&'static str], &'static str) {
    if cfg!(windows) {
        (&["cmd.exe", "/d", "/k"], "work>")
    } else {
        (&["/bin/sh", "-c", "echo ready; exec cat"], "ready")
    }
}

/// A new session in `work` running `program`.
fn new_session(world: &World, work: &str, program: &[&str]) -> String {
    let mut args = vec!["new", "--cwd", work, "--"];
    args.extend_from_slice(program);
    let created = world.scry(&args, "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    out(&created).trim().to_string()
}

/// `session`'s line of `scry ls`, split at tabs: ID, revision, state,
/// control, name; empty when it is not listed.
fn listed(world: &World, session: &str) -> Vec<String> {
    let listed = world.scry(&["ls"], "");
    out(&listed)
        .lines()
        .find(|line| line.split('\t').next() == Some(session))
        .map(|line| line.trim_end().split('\t').map(str::to_string).collect())
        .unwrap_or_default()
}

/// `scryned start` with the world's directories, once it has exited, and
/// the process ID it ran as.
fn start(world: &World) -> (Output, u32) {
    let mut command = Command::new(scryned());
    command.arg("start");
    world.env(&mut command);
    command.stdin(Stdio::null());
    let started = command.spawn().unwrap();
    let id = started.id();
    (started.wait_with_output().unwrap(), id)
}

#[test]
fn scryned_start_starts_a_daemon_once_and_a_second_start_finds_it_running() {
    let world = World::new();
    let (first, starter) = start(&world);
    let _daemon = Detached::started_by(&world, Some(starter));
    // Stopping it when the test ends needs a profile.
    world.login();
    assert_eq!(code(&first), 0, "{}", err(&first));
    assert_eq!(out(&first).trim(), "scryned started");
    let before = daemon::read_descriptor(&world.paths).unwrap().incarnation;

    let (second, _) = start(&world);
    assert_eq!(code(&second), 0, "{}", err(&second));
    assert_eq!(out(&second).trim(), "scryned is already running");
    assert_eq!(daemon::read_descriptor(&world.paths).unwrap().incarnation, before, "the first daemon still serves");
    assert_eq!(code(&world.scry(&["ls"], "")), 0);
}

/// A started daemon nobody logged in to refuses `scry daemon stop`; its
/// guard still ends it, so a failed test leaves no daemon behind.
#[test]
fn a_started_daemon_that_refuses_to_stop_ends_with_its_guard() {
    let world = World::new();
    let daemon = Detached::start(&world);
    assert!(daemon::answering(&world.paths).is_some());
    assert!(!world.stop(), "nobody logged in, so the stop is refused");
    drop(daemon);
    let deadline = Instant::now() + Duration::from_secs(10);
    while daemon::answering(&world.paths).is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(daemon::answering(&world.paths).is_none(), "the daemon outlived its guard");
}

/// A `scryned serve` that cannot start fails its test with the reason it
/// wrote to stderr.
#[test]
fn a_child_daemon_that_cannot_start_shows_its_stderr() {
    let world = World::new();
    std::fs::write(&world.paths.settings, "[limits]\nsessions = 0\n").unwrap();
    let failed = std::panic::catch_unwind(|| ChildDaemon::serve(&world)).map(drop).unwrap_err();
    let message = failed.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(message.contains("exited") && message.contains("settings.toml:2:1: limit sessions"), "{message}");
}

/// A client ended at once (SIGKILL; on Windows as Task Manager ends it)
/// leaves the session running, and control free for the next client within
/// five seconds.
#[test]
fn a_killed_attach_leaves_its_session_running_and_control_free_within_five_seconds() {
    let world = World::new();
    let _daemon = ChildDaemon::serve(&world);
    let work = registered(&world);
    let (program, ready) = waiting();
    let session = new_session(&world, &work, program);

    let mut attach = world.spawn(&["attach", &session]);
    let screen = Watched::new(attach.stdout.take().unwrap());
    screen.wait_for(ready);
    let mut keys = attach.stdin.take().unwrap();
    keys.write_all(b"echo killed-client\r").unwrap();
    screen.wait_for("killed-client");
    attach.kill().unwrap();
    attach.wait().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut row = listed(&world, &session);
    while row.get(2..4) != Some(&["running".to_string(), "free".to_string()][..]) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        row = listed(&world, &session);
    }
    assert_eq!(row.get(2..4), Some(&["running".to_string(), "free".to_string()][..]), "{row:?}");

    let mut again = world.spawn(&["attach", &session]);
    let screen = Watched::new(again.stdout.take().unwrap());
    screen.wait_for("killed-client");
    let mut keys = again.stdin.take().unwrap();
    keys.write_all(b"echo again-8\r").unwrap();
    screen.wait_for("again-8");
    keys.write_all(b"\x1d").unwrap();
    let detached = again.wait_with_output().unwrap();
    assert_eq!(code(&detached), 0, "{}", err(&detached));
    let ended = world.scry(&["end", &session, "--rev", &listed(&world, &session)[1]], "");
    assert_eq!(code(&ended), 0, "{}", err(&ended));
}

/// A daemon ended at once leaves its descriptor behind; the next command
/// starts a daemon over it, which finds the session lost and resumes it.
#[test]
fn a_command_after_a_crash_starts_a_daemon_over_the_stale_descriptor() {
    let world = World::new();
    let mut crashed = ChildDaemon::serve(&world);
    let work = registered(&world);
    let (program, _) = waiting();
    let session = new_session(&world, &work, program);
    let before = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    crashed.kill();
    assert!(world.paths.descriptor().exists(), "nothing removed the descriptor");

    let _started = Detached::started_by(&world, None);
    let scryned = scryned();
    let listed_after = world.scry_with(&["ls"], "", &[("SCRYNED_BIN", scryned.as_os_str())]);
    assert_eq!(code(&listed_after), 0, "{}", err(&listed_after));
    let after = daemon::read_descriptor(&world.paths).unwrap().incarnation;
    assert_ne!(before, after, "a new daemon took over the stale descriptor");
    assert_eq!(listed(&world, &session)[2], "lost", "not running again");
    assert_eq!(daemon::read_descriptor(&world.paths).unwrap().incarnation, after, "one daemon serves");

    let resumed = world.scry(&["resume", &session], "");
    assert_eq!(code(&resumed), 0, "{}", err(&resumed));
    let again = fields(&resumed)[0].clone();
    assert_ne!(again, session);
    assert_eq!(listed(&world, &again)[2], "running");
    let ended = world.scry(&["end", &again, "--rev", &listed(&world, &again)[1]], "");
    assert_eq!(code(&ended), 0, "{}", err(&ended));
}

/// `daemon stop` acts only at the revision the user saw and on the running
/// sessions they confirmed; a retiring daemon refuses new sessions, keeps
/// its running one, and exits once nothing runs.
#[test]
fn stop_and_retire_act_only_on_what_the_user_confirmed() {
    let world = World::new();
    let mut first = ChildDaemon::serve(&world);
    let work = registered(&world);
    let (program, _) = waiting();
    let session = new_session(&world, &work, program);
    let revision = world.revision();
    let stale = world.scry(&["daemon", "stop", "--rev", "rvStale", "--session", &session], "");
    assert_eq!(code(&stale), 1, "a revision the user did not observe: {}", err(&stale));
    let unconfirmed = world.scry(&["daemon", "stop", "--rev", &revision], "");
    assert_eq!(code(&unconfirmed), 1, "a running session the user did not confirm: {}", err(&unconfirmed));
    assert!(first.running());
    assert_eq!(listed(&world, &session)[2], "running", "the session still runs");
    let stopped = world.scry(&["daemon", "stop", "--rev", &revision, "--session", &session], "");
    assert_eq!(code(&stopped), 0, "{}", err(&stopped));
    assert!(out(&stopped).starts_with("stopped\t"), "{}", out(&stopped));
    assert!(first.exits(), "the stopped daemon exits");
    assert!(gone(&world.paths.descriptor()), "and removes its descriptor");

    let mut next = ChildDaemon::serve(&world);
    let running = new_session(&world, &work, program);
    let retired = world.scry(&["daemon", "retire", "--rev", &world.revision()], "");
    assert_eq!(code(&retired), 0, "{}", err(&retired));
    let mut args = vec!["new", "--cwd", work.as_str(), "--"];
    args.extend_from_slice(program);
    let refused = world.scry(&args, "");
    assert_eq!(code(&refused), 1, "a retiring daemon refuses new sessions: {}", err(&refused));
    assert_eq!(listed(&world, &running)[2], "running", "and keeps its running one");
    assert!(next.running(), "the daemon runs while its session does");
    let ended = world.scry(&["end", &running, "--rev", &listed(&world, &running)[1]], "");
    assert_eq!(code(&ended), 0, "end works while retiring: {}", err(&ended));
    assert!(next.exits(), "the daemon exits once nothing runs");
}

/// Removes the real test's logon task and stops its daemon however the test
/// ends.
#[cfg(windows)]
struct Uninstall<'a> {
    world: &'a World,
    service: &'a dyn Fn(&str) -> (bool, String),
}

#[cfg(windows)]
impl Drop for Uninstall<'_> {
    fn drop(&mut self) {
        let _ = (self.service)("uninstall");
        if daemon::answering(&self.world.paths).is_some() {
            let _ = self.world.stop();
        }
    }
}

/// Spec 022 Acceptance 2 on Windows, only where CI sets
/// `SCRYNE_TEST_REAL_SERVICE=1` (never on your own machine): `scryned
/// service install` registers the logon task under a test name and starts
/// a daemon; stopped, the daemon comes back when `schtasks /Run` runs the
/// task; uninstalled, the task is gone. A task passes no environment, so
/// its daemon uses this account's default directories, which no other test
/// uses; `scry daemon stop` stops it.
#[cfg(windows)]
#[test]
fn the_logon_task_starts_a_daemon_until_it_is_uninstalled() {
    use scryned::paths::Paths;

    if std::env::var_os("SCRYNE_TEST_REAL_SERVICE").is_none_or(|value| value != "1") {
        return;
    }
    let mut world = World::new();
    let defaults = Paths::resolve(&|name| if name.starts_with("SCRYNED_") { None } else { std::env::var_os(name) });
    let defaults = defaults.unwrap();
    world.paths =
        Paths { test_trash: world.paths.test_trash.clone(), test_opener: world.paths.test_opener.clone(), ..defaults };
    assert!(daemon::answering(&world.paths).is_none(), "no daemon of the default directories runs before the test");
    let name = format!("scryned-test-{}", std::process::id());
    let service = |action: &str| {
        let mut command = Command::new(scryned());
        command
            .args(["service", action])
            .env("SCRYNED_TEST_SERVICE_NAME", &name)
            .env_remove("SCRYNED_STATE_DIR")
            .env_remove("SCRYNED_CONFIG")
            .env_remove("SCRYNED_RUNTIME_DIR")
            .env_remove("SCRYNED_TEST_SERVICE");
        let output = scryne_integration_tests::output_within(&mut command, b"", Duration::from_secs(60))
            .unwrap_or_else(|overran| panic!("{overran}"));
        (output.status.success(), format!("{}{}", out(&output), err(&output)))
    };
    let schtasks = |args: &[&str]| Command::new("schtasks").args(args).output().unwrap().status.success();
    let until = |limit: Duration, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + limit;
        while !done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        done()
    };

    let (installed, said) = service("install");
    let guard = Uninstall { world: &world, service: &service };
    assert!(installed, "install: {said}");
    assert!(said.contains(&format!("registered the task {name}")), "{said}");
    assert!(schtasks(&["/Query", "/TN", &name]), "Task Scheduler knows the task: {said}");
    assert!(until(Duration::from_secs(30), &|| daemon::answering(&world.paths).is_some()), "install starts it: {said}");
    let (_, status) = service("status");
    assert!(status.contains("installed as a Task Scheduler task") && status.contains("daemon: running at"), "{status}");

    world.login();
    assert!(world.stop(), "scry daemon stop stops install's daemon");
    assert!(until(Duration::from_secs(30), &|| daemon::answering(&world.paths).is_none()), "stopped");
    assert!(schtasks(&["/Run", "/TN", &name]), "schtasks /Run");
    assert!(until(Duration::from_secs(60), &|| daemon::answering(&world.paths).is_some()), "the task starts scryned");
    assert!(world.stop(), "scry daemon stop stops the task's daemon");
    assert!(until(Duration::from_secs(30), &|| daemon::answering(&world.paths).is_none()), "stopped");

    let (uninstalled, said) = service("uninstall");
    assert!(uninstalled, "uninstall: {said}");
    drop(guard);
    assert!(said.contains(&format!("removed the task {name}")), "{said}");
    assert!(!schtasks(&["/Query", "/TN", &name]), "the task is gone");
    let (_, status) = service("status");
    assert!(status.contains(&format!("{name}: not installed")), "{status}");
}
