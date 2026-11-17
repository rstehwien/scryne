//! `scry` against daemon processes (spec 011 R8): over the local socket,
//! which it starts when none answers, and over a command transport.

mod support;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use scryne_protocol::ProtocolVersion;
use support::*;

const SCRY: &str = env!("CARGO_BIN_EXE_scry");
const SCRYNED: &str = env!("CARGO_BIN_EXE_scryned");

/// A runtime and state directory, its daemon stopped when dropped.
struct Dirs {
    dir: PathBuf,
}

impl Dirs {
    fn new(name: &str) -> Self {
        Self { dir: temp_dir(name) }
    }

    fn env(&self) -> [(&'static str, PathBuf); 2] {
        [("SCRYNE_RUNTIME_DIR", self.dir.join("run")), ("SCRYNE_STATE_DIR", self.dir.join("state"))]
    }

    fn scry(&self, args: &[&str]) -> Output {
        Command::new(SCRY).args(args).envs(self.env()).stdin(Stdio::null()).output().unwrap()
    }

    /// `scry`'s stdout, which must succeed.
    fn ok(&self, args: &[&str]) -> String {
        let output = self.scry(args);
        assert!(output.status.success(), "scry {args:?} failed: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = Command::new(SCRYNED).args(["stop", "--yes"]).envs(self.env()).output();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn new_ls_and_stop_over_the_local_socket() {
    let dirs = Dirs::new("scry-local");
    assert_eq!(dirs.ok(&["ls"]), "", "the daemon starts, with no sessions");
    let id = dirs.ok(&["new", "--", "sleep", "60"]);
    let id = id.trim();
    assert_eq!(id.len(), 36, "an ID: {id}");
    let listed = dirs.ok(&["ls"]);
    assert!(listed.contains(id) && listed.contains("sleep 60"), "{listed}");

    let version = dirs.ok(&["version"]);
    assert!(version.contains("scry ") && version.contains("scryned "), "{version}");

    let stopped = dirs.ok(&["stop", "--yes"]);
    assert!(stopped.contains(id) && stopped.contains("Stopped"), "{stopped}");
    let deadline = Instant::now() + WAIT;
    while dirs.dir.join("run").join(scryne_protocol::PROTOCOL.level().socket_name()).exists() {
        assert!(Instant::now() < deadline, "the daemon did not stop");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(dirs.ok(&["stop"]).trim(), "scryned is not running");
}

#[test]
fn new_and_ls_over_a_command() {
    let dirs = Dirs::new("scry-via");
    let id = dirs.ok(&["new", "--cwd", "/", "--via", SCRYNED, "connect", "--stdio", "--", "sh", "-c", "exec cat"]);
    let listed = dirs.ok(&["ls", "--via", SCRYNED, "connect", "--stdio"]);
    assert!(listed.contains(id.trim()), "{listed}");
    let retire = dirs.ok(&["retire", "--via", SCRYNED, "connect", "--stdio"]);
    assert!(retire.contains("nothing to retire"), "{retire}");
}

#[test]
fn retire_finds_daemons_of_other_levels() {
    let dirs = Dirs::new("scry-retire");
    let old = ProtocolVersion::new(0, 2);
    let run = dirs.dir.join("run");
    let daemon = TestDaemon::start_with("scry-retire-old", |config| {
        config.protocol = old;
        config.runtime_dir = run;
    });
    let mut own = scryne_transport::Link::connect(&daemon.socket, identity_at(1, old), WAIT).unwrap();
    let info = create(&mut own, &["cat"]);
    drop(own);
    let retired = dirs.ok(&["retire"]);
    assert!(retired.contains(&info.session_id.to_string()) && retired.contains("Retired"), "{retired}");
    assert!(daemon.daemon.is_retired());
    assert!(dirs.ok(&["retire"]).contains("Retired"), "a retired daemon still refuses, and is retired again");
}

/// Reads `master` into `seen` until it holds `want`.
fn read_until(master: &mut std::fs::File, seen: &mut String, want: &str) {
    let deadline = Instant::now() + WAIT;
    let mut buf = [0u8; 4096];
    while !seen.contains(want) {
        assert!(Instant::now() < deadline, "no {want:?} in {seen:?}");
        match master.read(&mut buf) {
            Ok(n) => seen.push_str(&String::from_utf8_lossy(&buf[..n])),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

#[test]
fn attach_types_into_the_session_and_ctrl_bracket_detaches() {
    let dirs = Dirs::new("scry-attach");
    let id = dirs.ok(&["new", "--", "cat"]);
    let id = id.trim();
    assert!(!dirs.scry(&["attach", id]).status.success(), "attach needs a terminal");

    let env = dirs.env().into_iter().map(|(name, value)| (name.to_string(), value.display().to_string())).collect();
    let argv = [SCRY, "attach", &id[..8]].map(String::from);
    let size = scryned::term::Size { cols: 80, rows: 24 };
    let mut spawned = scryned::pty::spawn(&argv, None, &env, size).unwrap();
    let mut seen = String::new();
    std::thread::sleep(Duration::from_millis(300));
    // This terminal's answer to a device-attributes query is not input: the
    // daemon's emulator answers that query.
    spawned.master.write_all(b"\x1b[?64;1c").unwrap();
    spawned.master.write_all(b"typed\r").unwrap();
    read_until(&mut spawned.master, &mut seen, "typed\r\ntyped");
    assert!(!seen.contains("64;1c"), "the answer reached the session: {seen:?}");
    spawned.master.write_all(&[0x1d]).unwrap();
    read_until(&mut spawned.master, &mut seen, "detached from");
    let reset = seen.rfind("\x1b[?1049l").expect("the terminal leaves the alternate screen");
    assert!(seen[reset..].contains("\x1b[?1000l") && seen[reset..].contains("\x1b[?2004l"), "{seen:?}");
    assert!(spawned.child.wait().unwrap().success());
    assert!(dirs.ok(&["ls"]).contains(id), "detaching leaves the session running");
}
