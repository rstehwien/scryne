//! An unprivileged `sshd` on a free port of this machine, for the SSH route.

use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

use crate::{World, free_port};

/// Where `sshd` lives when it is not on `PATH`.
pub const SSHD_PLACES: &[&str] = &["/usr/sbin/sshd", "/usr/local/sbin/sshd", "/opt/homebrew/sbin/sshd"];

/// An unprivileged `sshd` with its own host key, an authorized user key, and
/// `ssh` wrappers that verify the host against a known key or another one,
/// or know no key and ask. Each wrapper notes its arguments ([`Sshd::calls`]).
/// Sessions get the world's directories and HOME ([`session_env`]), as the
/// daemon's host would have them, and run no `~/.ssh/rc`. Killed when
/// dropped.
pub struct Sshd {
    child: Child,
    /// An `ssh` that trusts the server's host key, for host `route-test`.
    pub trusting: PathBuf,
    /// An `ssh` that knows another key for the host.
    pub mistrusting: PathBuf,
    /// An `ssh` that knows no key for the host, not in `BatchMode` of its
    /// own: without `BatchMode` it asks whether to trust the key, on the
    /// terminal, and once answered `yes` knows it.
    pub asking: PathBuf,
    /// Where the wrappers note their arguments, a line a run.
    calls: PathBuf,
}

impl Sshd {
    pub fn start(world: &World, sshd: &Path) -> Self {
        let dir = world.root.join("ssh");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        for key in ["host", "user", "stranger"] {
            let made = Command::new("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(dir.join(key))
                .status()
                .unwrap();
            assert!(made.success());
        }
        std::fs::copy(dir.join("user.pub"), dir.join("authorized_keys")).unwrap();
        let port = free_port();
        let config = dir.join("sshd_config");
        std::fs::write(
            &config,
            format!(
                "ListenAddress 127.0.0.1\nPort {port}\nHostKey {host}\nAuthorizedKeysFile {keys}\nPidFile none\n\
                 StrictModes no\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\n\
                 PermitUserRC no\nSetEnv {env}\n",
                host = dir.join("host").display(),
                keys = dir.join("authorized_keys").display(),
                env = session_env(world)
                    .iter()
                    .map(|(name, value)| format!("{name}={}", value.display()))
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
        )
        .unwrap();
        let log = std::fs::File::create(dir.join("sshd.log")).unwrap();
        let child = Command::new(sshd).arg("-D").arg("-e").arg("-f").arg(&config).stderr(log).spawn().unwrap();
        let known = |name: &str, key: &str| {
            let public = std::fs::read_to_string(dir.join(format!("{key}.pub"))).unwrap();
            let path = dir.join(name);
            std::fs::write(&path, format!("[127.0.0.1]:{port} {public}")).unwrap();
            path
        };
        let calls = dir.join("calls");
        let wrapper = |name: &str, known_hosts: &Path, checking: &str| {
            let client = dir.join(format!("{name}.config"));
            std::fs::write(
                &client,
                format!(
                    "Host route-test\n  HostName 127.0.0.1\n  Port {port}\n  IdentityFile {key}\n  IdentitiesOnly yes\n  \
                     UserKnownHostsFile {known}\n  GlobalKnownHostsFile /dev/null\n  {checking}\n  LogLevel ERROR\n",
                    key = dir.join("user").display(),
                    known = known_hosts.display(),
                ),
            )
            .unwrap();
            let script = dir.join(name);
            std::fs::write(
                &script,
                format!(
                    "#!/bin/sh\nprintf '%s %s\\n' {name} \"$*\" >> '{calls}'\nexec ssh -F '{config}' \"$@\"\n",
                    calls = calls.display(),
                    config = client.display(),
                ),
            )
            .unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
            script
        };
        let strict = "StrictHostKeyChecking yes\n  BatchMode yes";
        let trusting = wrapper("ssh-trusting", &known("known_hosts", "host"), strict);
        let mistrusting = wrapper("ssh-mistrusting", &known("known_hosts_wrong", "stranger"), strict);
        let asking = wrapper("ssh-asking", &dir.join("known_hosts_asked"), "StrictHostKeyChecking ask");
        let mut sshd = Self { child, trusting, mistrusting, asking, calls };
        for _ in 0..200 {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return sshd;
            }
            if let Some(status) = sshd.child.try_wait().unwrap() {
                let log = std::fs::read_to_string(dir.join("sshd.log")).unwrap_or_default();
                panic!("sshd exited ({status}) without listening: {log}");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("sshd never listened on {port}");
    }
}

impl Sshd {
    /// Each wrapper run so far: the wrapper's name and its arguments.
    pub fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.calls).unwrap_or_default().lines().map(str::to_string).collect()
    }
}

/// The variables an SSH session gets on top of `sshd`'s own, overriding
/// them: the world's HOME, so the login shell reads no startup file of the
/// user's, and the world's daemon and client directories, Trash and opener
/// record.
pub fn session_env(world: &World) -> Vec<(&'static str, &Path)> {
    vec![
        ("HOME", &world.root),
        ("SCRYNED_STATE_DIR", &world.paths.state),
        ("SCRYNED_CONFIG", &world.paths.settings),
        ("SCRYNED_RUNTIME_DIR", &world.paths.runtime),
        ("SCRYNED_TEST_TRASH_DIR", world.trash()),
        ("SCRYNED_TEST_OPENER", world.opener_record()),
        ("SCRYNE_CLIENT_DIR", &world.client),
    ]
}

impl Drop for Sshd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_gets_home_and_every_scryne_directory_inside_the_world() {
        let world = World::new();
        let env = session_env(&world);
        let names: Vec<_> = env.iter().map(|(name, _)| *name).collect();
        let expected = [
            "HOME",
            "SCRYNED_STATE_DIR",
            "SCRYNED_CONFIG",
            "SCRYNED_RUNTIME_DIR",
            "SCRYNED_TEST_TRASH_DIR",
            "SCRYNED_TEST_OPENER",
            "SCRYNE_CLIENT_DIR",
        ];
        for name in expected {
            assert!(names.contains(&name), "{name} is not set: {names:?}");
        }
        for (name, value) in env {
            assert!(value.starts_with(&world.root), "{name}={} is outside the world", value.display());
        }
    }
}
