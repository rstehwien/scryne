//! A daemon's life (spec 011 R3, R7, R10): versions, retiring, idle exit,
//! stopping, starting itself, and the command transport.

use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use scryne_client::Event;
use scryne_protocol::{AttachMode, Encode, ProtocolVersion, Reply, Request, Update};
use scryne_transport::{Handshake, Link, LinkError, Route};
use scryned_test_support::*;

const SCRYNED: &str = env!("CARGO_BIN_EXE_scryned");

fn refused(daemon: &TestDaemon, protocol: ProtocolVersion) -> scryne_protocol::Refuse {
    match Link::connect(&daemon.socket, identity_at(5, protocol), WAIT) {
        Err(LinkError::Refused(refuse)) => *refuse,
        Err(error) => panic!("expected a refusal, got {error}"),
        Ok(_) => panic!("expected a refusal, was welcomed"),
    }
}

#[test]
fn a_daemon_a_minor_ahead_on_0_x_refuses_and_lists_its_sessions() {
    let newer = ProtocolVersion::new(0, 2);
    let daemon = TestDaemon::start_with("v-minor", |config| config.protocol = newer);
    assert!(daemon.socket.ends_with("scryned-p0.2.sock"));
    let mut own = Link::connect(&daemon.socket, identity_at(1, newer), WAIT).unwrap();
    let info = create(&mut own, &["cat"]);
    let refuse = refused(&daemon, ProtocolVersion::new(0, 1));
    assert_eq!(refuse.update, Update::Client);
    assert_eq!(refuse.daemon.protocol, newer);
    assert_eq!(refuse.sessions.iter().map(|s| s.session_id).collect::<Vec<_>>(), [info.session_id]);
    assert_eq!(refuse.sessions[0].argv, ["cat"]);
    // From the other side, the client is newer.
    let older = TestDaemon::start("v-older");
    assert_eq!(refused(&older, newer).update, Update::Daemon);
}

#[test]
fn a_daemon_a_major_ahead_refuses() {
    let daemon = TestDaemon::start_with("v-major", |config| config.protocol = ProtocolVersion::new(1, 0));
    assert!(daemon.socket.ends_with("scryned-p1.sock"));
    let refuse = refused(&daemon, ProtocolVersion::new(0, 1));
    assert_eq!(refuse.update, Update::Client);
    let daemon = TestDaemon::start_with("v-major2", |config| config.protocol = ProtocolVersion::new(2, 0));
    assert_eq!(refused(&daemon, ProtocolVersion::new(1, 4)).update, Update::Client);
}

#[test]
fn a_minor_ahead_from_1_0_agrees_on_the_lower_minor() {
    let daemon = TestDaemon::start_with("v-1x", |config| config.protocol = ProtocolVersion::new(1, 1));
    let link = Link::connect(&daemon.socket, identity_at(1, ProtocolVersion::new(1, 0)), WAIT).unwrap();
    assert_eq!(link.welcome().protocol, ProtocolVersion::new(1, 0));
    assert_eq!(link.welcome().daemon.protocol, ProtocolVersion::new(1, 1));
}

#[test]
fn a_patch_difference_connects() {
    let daemon = TestDaemon::start("v-patch");
    let mut identity = identity(1);
    identity.client.version = "0.0.7".into();
    let link = Link::connect(&daemon.socket, identity, WAIT).unwrap();
    assert_ne!(link.welcome().daemon.version, "0.0.7");
}

#[test]
fn a_refused_connection_accepts_only_retire() {
    let daemon = TestDaemon::start_with("v-only-retire", |config| config.protocol = ProtocolVersion::new(0, 2));
    let Ok(Handshake::Refused(mut link, _)) = Link::handshake_local(&daemon.socket, identity(1), WAIT) else {
        panic!("expected a refusal");
    };
    // A raw request other than retire closes the connection.
    link.write_raw(&scryne_protocol::ToDaemon::Request { id: 7, request: Request::SessionList {} }.frame().unwrap())
        .unwrap();
    assert!(matches!(link.next_event(WAIT), Err(LinkError::Disconnected(_))), "the daemon closes it");
    assert!(!daemon.daemon.is_retired());
}

#[test]
fn a_retired_daemon_keeps_its_sessions_takes_no_more_and_exits_after_the_last() {
    let old = ProtocolVersion::new(0, 2);
    let daemon = TestDaemon::start_with("retire", |config| config.protocol = old);
    let mut own = Link::connect(&daemon.socket, identity_at(1, old), WAIT).unwrap();
    let info = create(&mut own, &["cat"]);

    let Ok(Handshake::Refused(mut link, refuse)) = Link::handshake_local(&daemon.socket, identity(2), WAIT) else {
        panic!("expected a refusal");
    };
    assert_eq!(refuse.sessions.len(), 1);
    match link.request(Request::DaemonRetire {}, WAIT).unwrap() {
        Reply::Retired { sessions } => assert_eq!(sessions, 1),
        other => panic!("retire replied {other:?}"),
    }
    assert!(matches!(link.next_event(WAIT), Err(LinkError::Disconnected(_))), "retire closes the connection");

    match own.request(Request::SessionCreate(create_request(&["cat"])), WAIT) {
        Err(LinkError::Error(error)) => assert_eq!(error.code, "retired"),
        other => panic!("a retired daemon took a session: {other:?}"),
    }
    let mut screen = Screen::default();
    own.request(Request::SessionAttach { session_id: info.session_id, mode: AttachMode::Control }, WAIT).unwrap();
    own.input(info.session_id, b"still here\r").unwrap();
    screen.until(&mut own, |text| text.contains("still here\nstill here"));

    own.request(Request::SessionEnd { session_id: info.session_id }, WAIT).unwrap();
    wait_for(&mut own, |event| match event {
        Event::Session { event: scryne_protocol::DaemonEvent::SessionRemoved { .. }, .. } => Some(()),
        _ => None,
    });
    assert!(!daemon.exits_within(Duration::from_millis(500)), "a connection is still open");
    drop(own);
    assert!(daemon.exits_within(WAIT), "the retired daemon exits after its last session and connection");
    assert!(!daemon.socket.exists());
}

#[test]
fn an_idle_daemon_exits_and_a_busy_one_does_not() {
    let idle = Duration::from_millis(300);
    let daemon = TestDaemon::start_with("idle", |config| config.idle_exit = idle);
    let mut link = daemon.link();
    let info = create(&mut link, &["cat"]);
    drop(link);
    assert!(!daemon.exits_within(Duration::from_secs(1)), "a session keeps it running");

    let mut link = daemon.link();
    link.request(Request::SessionEnd { session_id: info.session_id }, WAIT).unwrap();
    wait_for(&mut link, |event| match event {
        Event::Session { event: scryne_protocol::DaemonEvent::SessionRemoved { .. }, .. } => Some(()),
        _ => None,
    });
    assert!(!daemon.exits_within(Duration::from_secs(1)), "a connection keeps it running");
    drop(link);
    assert!(daemon.exits_within(WAIT), "with neither, it exits");
}

#[test]
fn stop_lists_the_sessions_and_needs_a_typed_yes() {
    let daemon = TestDaemon::start("stop-flow");
    let mut link = daemon.link();
    let mut request = create_request(&["sleep", "60"]);
    request.meta.insert("label".into(), "builder".into());
    let info = create_with(&mut link, request);

    let mut out = Vec::new();
    let stopped = scryne_transport::stop(&mut link, false, &mut "no\n".as_bytes(), &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(!stopped);
    assert!(text.contains(&info.session_id.to_string()), "{text}");
    assert!(text.contains("sleep 60") && text.contains("builder"), "{text}");
    assert!(text.contains("Type yes"), "{text}");
    assert_eq!(daemon.daemon.session_count(), 1);

    let mut out = Vec::new();
    assert!(!scryne_transport::stop(&mut link, false, &mut "".as_bytes(), &mut out).unwrap(), "no answer is no");

    let mut out = Vec::new();
    assert!(scryne_transport::stop(&mut link, false, &mut "yes\n".as_bytes(), &mut out).unwrap());
    assert!(daemon.exits_within(WAIT));
}

#[test]
fn stop_with_yes_asks_nothing() {
    let daemon = TestDaemon::start("stop-yes");
    let mut link = daemon.link();
    create(&mut link, &["cat"]);
    let mut out = Vec::new();
    assert!(scryne_transport::stop(&mut link, true, &mut "".as_bytes(), &mut out).unwrap());
    assert!(!String::from_utf8(out).unwrap().contains("Type yes"));
    assert!(daemon.exits_within(WAIT));
}

#[test]
fn a_stopped_daemon_kills_a_group_member_that_outlives_its_leader() {
    let dirs = Dirs::new("stop-kills");
    assert!(dirs.run(&["start"]).status.success());
    let mut link = Link::connect(&dirs.socket(), identity(1), WAIT).unwrap();
    let pid_file = dirs.dir.join("child.pid");
    let argv = outliving_child(&pid_file);
    create(&mut link, &argv.iter().map(String::as_str).collect::<Vec<_>>());
    let pid = read_pid(&pid_file);
    drop(link);
    assert!(dirs.run(&["stop", "--yes"]).status.success());
    let deadline = Instant::now() + Duration::from_secs(6);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let survived = alive(pid);
    if survived {
        // SAFETY: kill has no memory effects; the PID is the session's child,
        // which this test started through the daemon.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    assert!(!survived, "the child outlived the daemon's stop");
}

/// A runtime and state directory for daemon processes, stopped when dropped.
struct Dirs {
    dir: std::path::PathBuf,
}

impl Dirs {
    fn new(name: &str) -> Self {
        Self { dir: temp_dir(name) }
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command
            .env("SCRYNE_RUNTIME_DIR", self.dir.join("run"))
            .env("SCRYNE_STATE_DIR", self.dir.join("state"))
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(SCRYNED).args(args).output().unwrap()
    }

    fn socket(&self) -> std::path::PathBuf {
        self.dir.join("run").join(scryne_protocol::PROTOCOL.level().socket_name())
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("state/scryned.log")).unwrap_or_default()
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = self.run(&["stop", "--yes"]);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn two_starters_make_one_daemon() {
    let dirs = Dirs::new("starters");
    let starters: Vec<_> = (0..4)
        .map(|_| dirs.command(SCRYNED).arg("start").stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap())
        .collect();
    for starter in starters {
        let output = starter.wait_with_output().unwrap();
        assert!(output.status.success(), "start failed: {}", String::from_utf8_lossy(&output.stderr));
    }
    assert!(std::os::unix::net::UnixStream::connect(dirs.socket()).is_ok());
    let log = dirs.log();
    assert_eq!(log.matches("listening on").count(), 1, "one daemon, so one listener:\n{log}");

    // Starting again finds it running.
    assert!(dirs.run(&["start"]).status.success());
    assert_eq!(dirs.log().matches("listening on").count(), 1);

    let stop = dirs.run(&["stop", "--yes"]);
    assert!(stop.status.success(), "{}", String::from_utf8_lossy(&stop.stderr));
    let deadline = Instant::now() + WAIT;
    while dirs.socket().exists() {
        assert!(Instant::now() < deadline, "the daemon did not stop");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn connect_stdio_starts_the_daemon_and_carries_the_protocol() {
    let dirs = Dirs::new("stdio");
    let route =
        Route::Command { argv: vec![SCRYNED.into(), "connect".into(), "--stdio".into()], scryned: SCRYNED.into() };
    let env = [
        ("SCRYNE_RUNTIME_DIR".to_string(), dirs.dir.join("run").into_os_string()),
        ("SCRYNE_STATE_DIR".to_string(), dirs.dir.join("state").into_os_string()),
    ];
    let mut link = Link::open(&route, &env, identity(1), WAIT).unwrap();
    let info = create(&mut link, &["cat"]);
    drop(link);

    // Losing the transport leaves the session running.
    let mut link = Link::open(&route, &env, identity(1), WAIT).unwrap();
    match link.request(Request::SessionList {}, WAIT).unwrap() {
        Reply::Sessions(sessions) => assert_eq!(sessions[0].session_id, info.session_id),
        other => panic!("list replied {other:?}"),
    }
}

#[test]
fn version_names_the_binary_protocol_and_envelope() {
    let output = Command::new(SCRYNED).arg("version").output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success());
    assert!(text.contains(&format!("protocol {}", scryne_protocol::PROTOCOL)), "{text}");
    assert!(text.contains("envelope 1"), "{text}");
    assert!(text.starts_with(&format!("scryned {}", env!("CARGO_PKG_VERSION"))), "{text}");
}

#[test]
fn a_refused_connection_can_list_and_stop_the_daemon() {
    let old = ProtocolVersion::new(0, 2);
    let daemon = TestDaemon::start_with("stop-refused", |config| config.protocol = old);
    let mut own = Link::connect(&daemon.socket, identity_at(1, old), WAIT).unwrap();
    let info = create(&mut own, &["cat"]);
    let Ok(Handshake::Refused(mut link, _)) = Link::handshake_local(&daemon.socket, identity(2), WAIT) else {
        panic!("expected a refusal");
    };
    let Reply::Stopping(listed) = link.request(Request::DaemonStop { confirm: false, sessions: None }, WAIT).unwrap()
    else {
        panic!("stop listed nothing")
    };
    assert_eq!(listed.iter().map(|s| s.session_id).collect::<Vec<_>>(), [info.session_id]);
    assert!(!daemon.exits_within(Duration::from_millis(200)), "listing stops nothing");
    let sessions = Some(vec![info.session_id]);
    link.request(Request::DaemonStop { confirm: true, sessions }, WAIT).unwrap();
    assert!(daemon.exits_within(WAIT));
}

#[test]
fn a_confirmed_stop_ends_only_the_sessions_it_listed() {
    let daemon = TestDaemon::start("stop-listed");
    let mut link = daemon.link();
    let first = create(&mut link, &["cat"]);
    let Reply::Stopping(listed) = link.request(Request::DaemonStop { confirm: false, sessions: None }, WAIT).unwrap()
    else {
        panic!("stop listed nothing")
    };
    let later = create(&mut link, &["cat"]);
    let sessions = Some(listed.iter().map(|s| s.session_id).collect());
    match link.request(Request::DaemonStop { confirm: true, sessions }, WAIT) {
        Err(LinkError::Error(error)) => assert_eq!(error.code, "changed"),
        other => panic!("a stop past its listing replied {other:?}"),
    }
    assert!(!daemon.exits_within(Duration::from_millis(500)));
    assert_eq!(daemon.daemon.session_count(), 2);
    // A session that ended since the listing is no reason to refuse.
    link.request(Request::SessionEnd { session_id: first.session_id }, WAIT).unwrap();
    let sessions = Some(vec![first.session_id, later.session_id]);
    let deadline = Instant::now() + WAIT;
    while daemon.daemon.session_count() > 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
    link.request(Request::DaemonStop { confirm: true, sessions }, WAIT).unwrap();
    assert!(daemon.exits_within(WAIT));
}

#[test]
fn stop_says_so_when_sessions_started_after_the_list() {
    let daemon = TestDaemon::start("stop-changed");
    let mut link = daemon.link();
    create(&mut link, &["cat"]);
    // A session another client starts while the person reads the list.
    let mut other = daemon.link_as(2);
    let answer = std::io::BufReader::new(Starter { link: Some(&mut other) });
    let mut out = Vec::new();
    let stopped = scryne_transport::stop(&mut link, false, &mut { answer }, &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(!stopped, "{text}");
    assert!(text.contains("started since"), "{text}");
    assert_eq!(daemon.daemon.session_count(), 2);
}

/// Answers `yes`, after creating a session on `link`.
struct Starter<'a> {
    link: Option<&'a mut Link>,
}

impl std::io::Read for Starter<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let Some(link) = self.link.take() else { return Ok(0) };
        create(link, &["cat"]);
        buf[..4].copy_from_slice(b"yes\n");
        Ok(4)
    }
}
