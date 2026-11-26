//! `scryned start` with its output on pipes, as a script that reads it has:
//! the detached daemon must not hold the starter's output open.
#![cfg(windows)]

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Ends the processes `parent` started: here, the detached daemon.
fn stop_children(parent: u32) {
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            "Get-CimInstance Win32_Process -Filter 'ParentProcessId={parent}' | Invoke-CimMethod -MethodName Terminate | Out-Null"
        ))
        .stdin(Stdio::null())
        .status();
}

#[test]
fn a_piped_start_closes_its_output_when_it_exits() {
    let root = std::env::temp_dir().join(format!("scryned-launch-pipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut start = Command::new(env!("CARGO_BIN_EXE_scryned"))
        .arg("start")
        .env("SCRYNED_STATE_DIR", root.join("state"))
        .env("SCRYNED_CONFIG", root.join("settings.jsonc"))
        .env_remove("SCRYNED_RUNTIME_DIR")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let starter = start.id();
    let mut stdout = start.stdout.take().unwrap();
    let (sender, receiver) = mpsc::channel();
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
    let log = std::fs::read_to_string(root.join("state").join("scryned.log")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&root);

    let errors = if output.is_ok() { errors.join().unwrap() } else { String::from("(stderr held open)") };
    assert!(status.success(), "scryned start failed: {status}\nstderr: {errors}\ndaemon log: {log}");
    let output = output.expect("stdout stays open after scryned start exits: the daemon holds it").unwrap();
    assert_eq!(output.trim(), "scryned started");
}
