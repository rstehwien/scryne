//! Spec 011 R10's slow client: one client stops reading while a session
//! prints continuously. The daemon's memory stays bounded, another
//! session's keystroke echo stays under 20 ms, and the slow client gets a
//! fresh checkpoint once it reads again.

mod support;

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use scryne_protocol::{AttachMode, DaemonEvent, Reply, Request, ToClient};
use support::*;

/// `scryned serve` in its own runtime directory, stopped when dropped.
struct Process {
    child: Child,
    dir: std::path::PathBuf,
    socket: std::path::PathBuf,
}

impl Process {
    fn start() -> Self {
        let dir = temp_dir("slow");
        let child = Command::new(env!("CARGO_BIN_EXE_scryned"))
            .arg("serve")
            .env("SCRYNE_RUNTIME_DIR", dir.join("run"))
            .env("SCRYNE_STATE_DIR", dir.join("state"))
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let socket = dir.join("run").join(scryne_protocol::PROTOCOL.level().socket_name());
        let deadline = Instant::now() + WAIT;
        while std::os::unix::net::UnixStream::connect(&socket).is_err() {
            assert!(Instant::now() < deadline, "scryned did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        Self { child, dir, socket }
    }

    /// Resident memory in KiB.
    fn rss(&self) -> u64 {
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.child.id())).unwrap();
        let line = status.lines().find(|line| line.starts_with("VmRSS:")).unwrap();
        line.split_whitespace().nth(1).unwrap().parse().unwrap()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if let Ok(mut link) = scryne_transport::Link::connect(&self.socket, identity(9), WAIT) {
            let _ = link.request(Request::DaemonStop { confirm: true, sessions: None }, WAIT);
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.child.try_wait().unwrap().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn slow_client(period: Duration) {
    let daemon = Process::start();
    let mut control = link(&daemon.socket, 1);
    let line = "flood ".repeat(12);
    let flood = create(&mut control, &["yes", &line]);
    let echo = create(&mut control, &["cat"]);
    match control.request(Request::SessionAttach { session_id: echo.session_id, mode: AttachMode::Control }, WAIT) {
        Ok(Reply::Attached { .. }) => {}
        other => panic!("attach replied {other:?}"),
    }

    // Attaches to the flood, then stops reading.
    let mut slow = Raw::connect(&daemon.socket);
    slow.keep_data = false;
    slow.request(1, Request::SessionAttach { session_id: flood.session_id, mode: AttachMode::View }).unwrap();

    // The flood's scrollback fills before the baseline is taken.
    let mut screen = Screen::default();
    screen.read_for(&mut control, Duration::from_secs(2));
    let baseline = daemon.rss();
    let (mut peak, mut worst) = (baseline, Duration::ZERO);
    let start = Instant::now();
    let mut typed = 0;
    while start.elapsed() < period {
        typed += 1;
        let sent = Instant::now();
        control.input(echo.session_id, b"k").unwrap();
        screen.until(&mut control, |text| text.matches('k').count() == typed);
        worst = worst.max(sent.elapsed());
        peak = peak.max(daemon.rss());
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("slow client: {typed} keystrokes, worst echo {worst:?}; rss {baseline} KiB, peak {peak} KiB");
    assert!(worst < Duration::from_millis(20), "worst echo {worst:?}");
    assert!(peak - baseline < 32 * 1024, "rss grew from {baseline} KiB to {peak} KiB");

    // Reading again, the slow client gets the attach's checkpoint, then,
    // its dropped output, a fresh one.
    let mut checkpoints = 0;
    while checkpoints < 2 {
        match slow.message() {
            Some(ToClient::Event(DaemonEvent::SessionCheckpoint(checkpoint))) => {
                assert_eq!(checkpoint.session_id, flood.session_id);
                checkpoints += 1;
            }
            Some(_) => {}
            None => panic!("the slow client was disconnected"),
        }
    }
}

#[test]
fn a_slow_client_leaves_memory_bounded_and_echo_fast() {
    slow_client(Duration::from_secs(5));
}

/// R10's full minute; run with `--ignored`.
#[test]
#[ignore = "takes a minute"]
fn a_slow_client_for_a_minute() {
    slow_client(Duration::from_secs(60));
}
