//! Container engines: `scryned` in a container `scripts/scryned-container.sh`
//! starts with this build's binaries.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::{err, find, out, programs};

static CONTAINERS: AtomicUsize = AtomicUsize::new(0);

/// The container runs this build's `scry`, linked against the host's glibc.
/// `scry`'s SVG rendering uses glibc 2.43's `atan2f` and `acosf` when built
/// on a 2.43 host, so the image's glibc must be at least that new; an older
/// host's build runs on it too. `SCRYNE_TEST_IMAGE` names another.
pub const IMAGE: &str = "docker.io/library/ubuntu:26.04";

/// A container `scripts/scryned-container.sh` started, removed with its
/// state volume when dropped.
pub struct Container {
    pub engine: String,
    pub name: String,
}

impl Drop for Container {
    fn drop(&mut self) {
        let volume = format!("{}-state", self.name);
        for args in [["rm", "-f", self.name.as_str()], ["volume", "rm", volume.as_str()]] {
            let _ = Command::new(&self.engine).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    }
}

/// The script's container for `engine` (`podman` or `docker`), publishing
/// the daemon's port at `publish`, once its daemon has written its
/// descriptor; or why this host cannot run one.
pub fn container(engine: &str, publish: u16) -> Result<Container, String> {
    if !cfg!(target_os = "linux") {
        return Err(format!(
            "the container holds this build's binaries, which are not Linux ones on {}",
            std::env::consts::OS
        ));
    }
    if find(engine, &[]).is_none() || find("pgrep", &[]).is_none() {
        return Err(format!("no {engine} or pgrep on this host"));
    }
    let image = std::env::var("SCRYNE_TEST_IMAGE").unwrap_or_else(|_| IMAGE.to_string());
    let present = Command::new(engine).args(["image", "inspect", &image]).output().map_err(|e| e.to_string())?;
    if !present.status.success() {
        let pulled = Command::new(engine).args(["pull", &image]).output().map_err(|e| e.to_string())?;
        if !pulled.status.success() {
            return Err(format!("{engine} cannot pull {image}: {}", err(&pulled)));
        }
    }
    let n = CONTAINERS.fetch_add(1, Ordering::SeqCst);
    let name = format!("scry-routes-{engine}-{}-{n}", std::process::id());
    let script = programs::repo_root().join("scripts").join("scryned-container.sh");
    let container = Container { engine: engine.to_string(), name: name.clone() };
    let started = Command::new(&script)
        .args(["--engine", engine, "--image", &image, "--bin"])
        .arg(programs::bin_dir())
        .args(["--publish", &format!("127.0.0.1:{publish}"), &name])
        .output()
        .unwrap();
    assert!(started.status.success(), "{}{}", out(&started), err(&started));
    for _ in 0..400 {
        let ready = Command::new(engine)
            .args(["exec", &name, "test", "-e", "/var/lib/scryned/state/run/endpoint.json"])
            .stderr(Stdio::null())
            .status()
            .unwrap();
        if ready.success() {
            return Ok(container);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let logs = Command::new(engine).args(["logs", &name]).output().unwrap();
    panic!("scryned never started in {name}: {}{}", out(&logs), err(&logs));
}
