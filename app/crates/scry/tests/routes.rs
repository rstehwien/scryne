//! Routes: the same messages reach a daemon through its local descriptor,
//! SSH, a container's exec bridge or published port, and private WSS. Each
//! route bootstraps, issues and lists tokens, creates, lists, attaches to
//! and ends a session, and loses its transport under an attachment without
//! the session ending. A test that needs `sshd` or a container engine the
//! host lacks prints why it skips.

use std::ffi::OsString;
#[cfg(unix)]
use std::io::Read;
use std::io::Write;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Child;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use scryne_protocol::descriptor::{self, Descriptor};
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::Time;
use scryned::credentials::Store;
use scryned::paths::Paths;
use scryned::settings::Settings;
use scryned::{daemon, ops, platform};
use tokio::sync::oneshot;

static WORLDS: AtomicUsize = AtomicUsize::new(0);

/// A client's directories, a daemon's directories, and environment every
/// `scry` of the test gets.
struct World {
    root: PathBuf,
    paths: Paths,
    client: PathBuf,
    env: Vec<(String, OsString)>,
}

impl World {
    fn new() -> Self {
        let n = WORLDS.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("scry-routes-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let state = root.join("daemon");
        let paths = Paths { settings: root.join("settings.jsonc"), runtime: state.join("run"), state };
        let client = root.join("client");
        Self { root, paths, client, env: Vec::new() }
    }

    fn mint(&self) -> String {
        let mut store = Store::open(&self.paths.state, 64).unwrap();
        let now = Time::from_unix_millis(ops::system_clock()());
        store.issue(scryned::server::new_id(), "test", CredentialSource::Cli, now, scryned::server::random32()).unwrap()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_scry"));
        command
            .args(args)
            .env("HOME", &self.root)
            .env("SCRYNED_STATE_DIR", &self.paths.state)
            .env("SCRYNED_CONFIG", &self.paths.settings)
            .env_remove("SCRYNED_RUNTIME_DIR")
            .env("SCRYNE_CLIENT_DIR", &self.client)
            .env("SCRYNE_CREDENTIAL_STORE", "file")
            .env("SCRYNED_BIN", self.root.join("no-such-scryned"))
            .env_remove("SCRY_SSH")
            .env_remove("SCRYNE_SESSION_ID")
            .envs(self.env.iter().map(|(key, value)| (key, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn scry(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self.command(args).spawn().unwrap();
        child.stdin.as_mut().unwrap().write_all(stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    fn descriptor(&self) -> Descriptor {
        daemon::read_descriptor(&self.paths).unwrap()
    }

    fn profiles(&self) -> String {
        std::fs::read_to_string(self.client.join("profiles.json")).unwrap_or_default()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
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

fn fields(output: &Output) -> Vec<String> {
    out(output).trim_end().split('\t').map(str::to_string).collect()
}

/// The directory `cargo test --workspace` builds `scry` and `scryned` in.
fn bin_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_BIN_EXE_scry")).parent().unwrap().to_path_buf();
    let scryned = dir.join(format!("scryned{}", std::env::consts::EXE_SUFFIX));
    assert!(scryned.exists(), "run through `cargo test --workspace`, which builds scryned");
    dir
}

/// A program on `PATH`, or at one of `also`.
fn find(program: &str, also: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .chain(also.iter().map(PathBuf::from))
        .find(|candidate| candidate.is_file())
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// A real daemon in this process, until dropped.
struct InProcess {
    addresses: Vec<SocketAddr>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for InProcess {
    fn drop(&mut self) {
        let _ = self.stop.take().unwrap().send(());
        self.thread.take().unwrap().join().unwrap();
    }
}

fn serve(world: &World, settings: Settings) -> InProcess {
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

/// A TCP forwarder whose connections the test can cut, as a network that
/// drops does.
struct Proxy {
    port: u16,
    live: Arc<Mutex<Vec<TcpStream>>>,
}

impl Proxy {
    fn to(target: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let live = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&live);
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let Ok(server) = TcpStream::connect(target) else { continue };
                kept.lock().unwrap().extend([client.try_clone().unwrap(), server.try_clone().unwrap()]);
                let (mut from, mut to) = (client.try_clone().unwrap(), server.try_clone().unwrap());
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut from, &mut to);
                    let _ = to.shutdown(Shutdown::Write);
                });
                let (mut from, mut to) = (server, client);
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut from, &mut to);
                    let _ = to.shutdown(Shutdown::Write);
                });
            }
        });
        Self { port, live }
    }

    fn cut(&self) {
        for stream in self.live.lock().unwrap().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// Reads a child's standard output on a thread, so a test can wait for text.
#[cfg(unix)]
struct Watched {
    seen: Arc<Mutex<Vec<u8>>>,
}

#[cfg(unix)]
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

    /// Waits until `needle` is on the screen, escape sequences and
    /// whitespace dropped from both.
    fn wait_for(&self, needle: &str) {
        let needle = bare(needle);
        for _ in 0..400 {
            if bare(&String::from_utf8_lossy(&self.seen.lock().unwrap())).contains(&needle) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{needle:?} never appeared in {:?}", String::from_utf8_lossy(&self.seen.lock().unwrap()));
    }
}

#[cfg(unix)]
fn bare(text: &str) -> String {
    let mut bare = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.next() == Some('[') {
                chars.by_ref().find(|c| ('@'..='~').contains(c));
            }
        } else if !c.is_whitespace() {
            bare.push(c);
        }
    }
    bare
}

/// Waits for a child to exit, killing it after `limit`.
#[cfg(unix)]
fn exit_within(child: &mut Child, limit: Duration) -> Option<i32> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    None
}

/// Kills the route helper (`ssh`, `podman` or `docker`) a `scry` runs.
#[cfg(unix)]
fn kill_helper(scry: u32) {
    let children = Command::new("pgrep").args(["-P", &scry.to_string()]).output().unwrap();
    let pids = out(&children);
    assert!(!pids.trim().is_empty(), "scry {scry} runs a route helper");
    for pid in pids.split_whitespace() {
        Command::new("kill").args(["-9", pid]).status().unwrap();
    }
}

/// Over profile `name`: a token issued and listed, a session created in
/// `dir`, listed and attached to, the route cut under the attachment by
/// `cut` (given the attached `scry`'s process ID), the session still
/// running on a new connection, then ended.
#[cfg(unix)]
fn session_flow(world: &World, name: &str, dir: &str, cut: &dyn Fn(u32)) {
    let used = world.scry(&["use", name], "");
    assert_eq!(code(&used), 0, "{}", err(&used));
    let issued = world.scry(&["token", "issue", "--label", "second"], "");
    assert_eq!(code(&issued), 0, "{}", err(&issued));
    assert_eq!(out(&issued).lines().count(), 2, "an ID, then a secret");
    let listed = world.scry(&["token", "list"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    assert!(out(&listed).lines().any(|line| line.ends_with("second\tissued\tlive")), "{}", out(&listed));

    let added = world.scry(&["root", "add", dir], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    let created = world.scry(&["new", "--cwd", dir, "--", "/bin/sh", "-c", "echo route-ready; exec cat"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!((listed[0].as_str(), listed[2].as_str()), (session.as_str(), "running"), "{listed:?}");

    let mut attach = world.command(&["attach", &session]).spawn().unwrap();
    let screen = Watched::new(attach.stdout.take().unwrap());
    screen.wait_for("route-ready");
    let mut keys = attach.stdin.take().unwrap();
    keys.write_all(b"typed-over-route\r").unwrap();
    screen.wait_for("typed-over-route");
    cut(attach.id());
    // The heartbeat bound: a ping every 10 s, its reply within 10 s.
    let lost = exit_within(&mut attach, Duration::from_secs(25));
    let mut stderr = String::new();
    attach.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
    assert_eq!(lost, Some(1), "losing the route ends the attachment: {stderr}");
    assert!(stderr.contains("lost") || stderr.contains("closed"), "{stderr}");

    let listed = world.scry(&["ls"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    let listed = fields(&listed);
    assert_eq!(
        (listed[0].as_str(), listed[2].as_str()),
        (session.as_str(), "running"),
        "the session outlived the route"
    );
    let ended = world.scry(&["end", &session, "--rev", &listed[1]], "");
    assert_eq!(code(&ended), 0, "{}", err(&ended));
    let listed = fields(&world.scry(&["ls"], ""));
    assert!(listed[2].starts_with("exited:"), "{listed:?}");
}

#[cfg(unix)]
#[test]
fn the_local_route_survives_losing_its_connection() {
    let world = World::new();
    let daemon = serve(&world, Settings::default());
    let secret = world.mint();
    let login = world.scry(&["login"], &format!("{secret}\n"));
    assert_eq!(code(&login), 0, "{}", err(&login));
    // The descriptor names the route; a forwarder on it can be cut.
    let proxy = Proxy::to(daemon.addresses[0]);
    let mut descriptor = world.descriptor();
    descriptor.url = format!("wss://127.0.0.1:{}/rpc", proxy.port);
    platform::write_private(&world.paths.descriptor(), &serde_json::to_vec(&descriptor).unwrap()).unwrap();
    let dir = std::fs::canonicalize(&world.root).unwrap();
    session_flow(&world, "local", dir.to_str().unwrap(), &|_| proxy.cut());
}

/// A throwaway CA and a node certificate it issued for `localhost`.
struct Authority {
    ca: String,
    chain: PathBuf,
    key: PathBuf,
    leaf_pin: String,
}

fn authority(dir: &Path) -> Authority {
    let ca_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut ca_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    ca_params.distinguished_name.push(rcgen::DnType::CommonName, "scry routes test CA");
    ca_params.key_usages = vec![rcgen::KeyUsagePurpose::KeyCertSign, rcgen::KeyUsagePurpose::CrlSign];
    let ca = ca_params.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(ca_params, ca_key);
    let node_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut node_params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap();
    node_params.distinguished_name.push(rcgen::DnType::CommonName, "localhost");
    let node = node_params.signed_by(&node_key, &issuer).unwrap();
    platform::private_dir(dir).unwrap();
    let (chain, key) = (dir.join("node.crt"), dir.join("node.key"));
    std::fs::write(&chain, format!("{}{}", node.pem(), ca.pem())).unwrap();
    platform::write_private(&key, node_key.serialize_pem().as_bytes()).unwrap();
    let leaf_pin = descriptor::pin(node.der()).unwrap().hex();
    Authority { ca: ca.pem(), chain, key, leaf_pin }
}

#[test]
fn private_wss_trusts_a_local_ca_or_a_provisioned_pin() {
    let world = World::new();
    let issued = authority(&world.root.join("tls"));
    let other = authority(&world.root.join("other"));
    let settings = Settings::parse(
        &serde_json::json!({"listeners": [
            {"address": "127.0.0.1:0"},
            {"address": "127.0.0.1:0", "certificateFile": issued.chain, "keyFile": issued.key},
        ]})
        .to_string(),
    )
    .unwrap();
    let daemon = serve(&world, settings);
    let private = daemon.addresses[1];
    let proxy = Proxy::to(private);
    let url = format!("wss://localhost:{}/rpc", proxy.port);
    let workspace = world.descriptor().workspace_id.as_str().to_string();
    let secret = world.mint();
    let ca = world.root.join("ca.pem");
    std::fs::write(&ca, &issued.ca).unwrap();
    let other_ca = world.root.join("other-ca.pem");
    std::fs::write(&other_ca, &other.ca).unwrap();
    let ca = ca.to_str().unwrap();
    let stdin = format!("{secret}\n");

    // Nothing is sent before the certificate checks out.
    let login = |name: &str, args: &[&str]| {
        let mut all = vec!["login", name];
        all.extend_from_slice(args);
        world.scry(&all, &stdin)
    };
    let refused = login("wrong", &["--url", &url, "--workspace", &workspace, "--ca", other_ca.to_str().unwrap()]);
    assert_eq!(code(&refused), 1, "another CA's chain: {}", err(&refused));
    assert!(err(&refused).contains("TLS"), "{}", err(&refused));
    let by_address = format!("wss://127.0.0.1:{}/rpc", private.port());
    let refused = login("wrong", &["--url", &by_address, "--workspace", &workspace, "--ca", ca]);
    assert_eq!(code(&refused), 1, "a name the certificate does not cover: {}", err(&refused));
    let refused = login("wrong", &["--url", &url, "--workspace", "wsElsewhere", "--ca", ca]);
    assert_eq!(code(&refused), 1, "{}", err(&refused));
    assert!(err(&refused).contains(&format!("serves workspace {workspace}")), "{}", err(&refused));
    let refused = login("wrong", &["--url", &by_address, "--workspace", &workspace, "--pin", &other.leaf_pin]);
    assert_eq!(code(&refused), 1, "another key: {}", err(&refused));
    assert!(!world.profiles().contains("wrong"), "{}", world.profiles());
    let usage = login("wrong", &["--url", &url]);
    assert_eq!(code(&usage), 2, "a private WSS profile names its workspace: {}", err(&usage));

    let trusted = login("tailnet", &["--url", &url, "--workspace", &workspace, "--ca", ca]);
    assert_eq!(code(&trusted), 0, "{}", err(&trusted));
    assert_eq!(out(&trusted), format!("tailnet\t{workspace}\n"));
    let pinned = login("pinned", &["--url", &by_address, "--workspace", &workspace, "--pin", &issued.leaf_pin]);
    assert_eq!(code(&pinned), 0, "{}", err(&pinned));
    let listed = world.scry(&["--connection", "pinned", "token", "list"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    // A cut route leaves the profile working on the next connection.
    proxy.cut();
    let listed = world.scry(&["--connection", "tailnet", "token", "list"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    assert!(!world.profiles().contains(&secret), "profiles never hold a secret");

    #[cfg(unix)]
    {
        let dir = std::fs::canonicalize(&world.root).unwrap();
        session_flow(&world, "tailnet", dir.to_str().unwrap(), &|_| proxy.cut());
    }
}

/// A `scryned serve` child with a world's daemon directories, as a host
/// reached over SSH runs it; stopped with SIGTERM when dropped.
#[cfg(unix)]
struct Remote {
    child: Child,
}

#[cfg(unix)]
impl Remote {
    fn serve(world: &World) -> Self {
        let child = Command::new(bin_dir().join("scryned"))
            .arg("serve")
            .env("HOME", &world.root)
            .env("SCRYNED_STATE_DIR", &world.paths.state)
            .env("SCRYNED_CONFIG", &world.paths.settings)
            .env_remove("SCRYNED_RUNTIME_DIR")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // Stopped by its drop, should it never answer.
        let remote = Self { child };
        for _ in 0..200 {
            if daemon::answering(&world.paths).is_some() {
                return remote;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("scryned serve never answered");
    }
}

#[cfg(unix)]
impl Drop for Remote {
    fn drop(&mut self) {
        let _ = Command::new("kill").args(["-TERM", &self.child.id().to_string()]).status();
        if exit_within(&mut self.child, Duration::from_secs(10)).is_none() {
            let _ = self.child.wait();
        }
    }
}

/// An unprivileged `sshd` on a free port of this machine, with its own host
/// key, an authorized user key, and `ssh` wrappers that verify the host
/// against a known key or another one. Sessions get the world's daemon
/// directories, as the daemon's host would have them.
#[cfg(unix)]
struct Sshd {
    child: Child,
    trusting: PathBuf,
    mistrusting: PathBuf,
}

#[cfg(unix)]
impl Sshd {
    fn start(world: &World, sshd: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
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
                 SetEnv SCRYNED_STATE_DIR={state} SCRYNED_CONFIG={settings}\n",
                host = dir.join("host").display(),
                keys = dir.join("authorized_keys").display(),
                state = world.paths.state.display(),
                settings = world.paths.settings.display(),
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
        let wrapper = |name: &str, known_hosts: &Path| {
            let client = dir.join(format!("{name}.config"));
            std::fs::write(
                &client,
                format!(
                    "Host route-test\n  HostName 127.0.0.1\n  Port {port}\n  IdentityFile {key}\n  IdentitiesOnly yes\n  \
                     UserKnownHostsFile {known}\n  GlobalKnownHostsFile /dev/null\n  StrictHostKeyChecking yes\n  \
                     BatchMode yes\n  LogLevel ERROR\n",
                    key = dir.join("user").display(),
                    known = known_hosts.display(),
                ),
            )
            .unwrap();
            let script = dir.join(name);
            std::fs::write(&script, format!("#!/bin/sh\nexec ssh -F {} \"$@\"\n", client.display())).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
            script
        };
        let trusting = wrapper("ssh-trusting", &known("known_hosts", "host"));
        let mistrusting = wrapper("ssh-mistrusting", &known("known_hosts_wrong", "stranger"));
        let mut sshd = Self { child, trusting, mistrusting };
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

#[cfg(unix)]
impl Drop for Sshd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(unix)]
#[test]
fn ssh_route_to_this_machine() {
    let Some(sshd) = find("sshd", &["/usr/sbin/sshd", "/usr/local/sbin/sshd", "/opt/homebrew/sbin/sshd"]) else {
        println!("skipped ssh_route_to_this_machine: no sshd on this host");
        eprintln!("skipped ssh_route_to_this_machine: no sshd on this host");
        return;
    };
    for program in ["ssh", "ssh-keygen", "pgrep"] {
        if find(program, &[]).is_none() {
            eprintln!("skipped ssh_route_to_this_machine: no {program} on this host");
            return;
        }
    }
    let mut world = World::new();
    let remote = Remote::serve(&world);
    let server = Sshd::start(&world, &sshd);
    let workspace = world.descriptor().workspace_id.as_str().to_string();
    let pin = world.descriptor().spki_sha256.hex();
    let scry = bin_dir().join("scry");
    let scry = scry.to_str().unwrap();

    // A host whose key is not the known one: ssh refuses it, nothing is
    // minted and no profile is made.
    world.env = vec![("SCRY_SSH".into(), server.mistrusting.clone().into())];
    let refused = world.scry(&["login", "box", "--ssh", "route-test", "--remote-scry", scry], "");
    assert_eq!(code(&refused), 1, "{}", err(&refused));
    assert!(!world.profiles().contains("box"));
    assert!(Store::open(&world.paths.state, 64).unwrap().rows().is_empty(), "nothing was minted");

    // One ssh run reads the descriptor and mints a token.
    world.env = vec![("SCRY_SSH".into(), server.trusting.clone().into())];
    let login = world.scry(&["login", "box", "--ssh", "route-test", "--remote-scry", scry], "");
    assert_eq!(code(&login), 0, "{}", err(&login));
    assert_eq!(out(&login), format!("box\t{workspace}\n"));
    let rows = Store::open(&world.paths.state, 64).unwrap().rows();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].label.as_str(), rows[0].source), ("scry box", CredentialSource::Cli));
    let secrets = platform::read_private(&world.client.join("secrets.json")).unwrap();
    let secrets: serde_json::Value = serde_json::from_slice(&secrets).unwrap();
    assert!(!world.profiles().contains(secrets["box"].as_str().unwrap()), "profiles never hold a secret");

    let dir = std::fs::canonicalize(&world.root).unwrap();
    session_flow(&world, "box", dir.to_str().unwrap(), &kill_helper);

    // A key that is not the pinned one fails before the token is sent.
    let path = world.client.join("profiles.json");
    let profiles = String::from_utf8(platform::read_private(&path).unwrap()).unwrap();
    platform::write_private(&path, profiles.replace(&pin, &"0".repeat(64)).as_bytes()).unwrap();
    let refused = world.scry(&["--connection", "box", "ls"], "");
    assert_eq!(code(&refused), 1, "{}", err(&refused));
    assert!(err(&refused).contains("TLS"), "{}", err(&refused));
    platform::write_private(&path, profiles.as_bytes()).unwrap();

    // The bridge starts a daemon that is not running, as the local route
    // does, and `version` never does.
    drop(remote);
    #[cfg(target_os = "linux")]
    {
        let version = world.scry(&["--connection", "box", "version"], "");
        assert!(out(&version).contains("scryned\tunreachable"), "{}", out(&version));
        let listed = world.scry(&["--connection", "box", "ls"], "");
        let started = daemon::answering(&world.paths).is_some();
        stop_detached(&world.paths.state);
        assert_eq!(code(&listed), 0, "{}", err(&listed));
        assert!(started);
    }
}

/// Stops the detached daemon serving `state`, found by its environment,
/// and waits for its descriptor to go.
#[cfg(target_os = "linux")]
fn stop_detached(state: &Path) {
    let needle = format!("SCRYNED_STATE_DIR={}", state.display());
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let Ok(environ) = std::fs::read(entry.path().join("environ")) else { continue };
        let pid = entry.file_name().to_string_lossy().into_owned();
        let daemon = std::fs::read(entry.path().join("comm")).is_ok_and(|comm| comm.starts_with(b"scryned"));
        if daemon && environ.split(|&b| b == 0).any(|var| var == needle.as_bytes()) {
            let _ = Command::new("kill").arg(&pid).status();
        }
    }
    let descriptor = state.join("run").join("endpoint.json");
    for _ in 0..200 {
        if !descriptor.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the started daemon never stopped");
}

/// A container `scripts/scryned-container.sh` started, removed with its
/// state volume when dropped.
struct Container {
    engine: String,
    name: String,
}

impl Drop for Container {
    fn drop(&mut self) {
        let volume = format!("{}-state", self.name);
        for args in [["rm", "-f", self.name.as_str()], ["volume", "rm", volume.as_str()]] {
            let _ = Command::new(&self.engine).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    }
}

/// The container runs this build's `scry`, linked against the host's glibc.
/// `scry`'s SVG rendering uses glibc 2.43's `atan2f` and `acosf` when built
/// on a 2.43 host, so the image's glibc must be at least that new; an older
/// host's build runs on it too.
const IMAGE: &str = "docker.io/library/ubuntu:26.04";

/// The script's container for `engine`, or why this host cannot run one.
fn container(engine: &str, publish: u16) -> Result<Container, String> {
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
    let n = WORLDS.fetch_add(1, Ordering::SeqCst);
    let name = format!("scry-routes-{engine}-{}-{n}", std::process::id());
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/scryned-container.sh");
    let container = Container { engine: engine.to_string(), name: name.clone() };
    let started = Command::new(&script)
        .args(["--engine", engine, "--image", &image, "--bin"])
        .arg(bin_dir())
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

/// Login with `--podman` or `--docker` through the exec bridge and through
/// the published port; the whole flow over the bridge, killing it.
fn container_route(engine: &str) {
    let port = free_port();
    let container = match container(engine, port) {
        Ok(container) => container,
        Err(why) => {
            println!("skipped the {engine} route: {why}");
            eprintln!("skipped the {engine} route: {why}");
            return;
        }
    };
    let mut world = World::new();
    // The engine finds its containers under the user's own home.
    if let Some(home) = std::env::var_os("HOME") {
        world.env.push(("HOME".into(), home));
    }
    let flag = format!("--{engine}");
    let scry = "/opt/scryne/scry";
    let login = world.scry(&["login", "box", &flag, &container.name, "--remote-scry", scry], "");
    assert_eq!(code(&login), 0, "{}", err(&login));
    let login = fields(&login);
    let [name, workspace] = &login[..] else { panic!("{login:?}") };
    assert_eq!(name, "box");
    let published = format!("127.0.0.1:{port}");
    let direct =
        world.scry(&["login", "direct", &flag, &container.name, "--remote-scry", scry, "--published", &published], "");
    assert_eq!(code(&direct), 0, "{}", err(&direct));
    assert_eq!(fields(&direct), ["direct", workspace.as_str()], "one workspace on both");
    let listed = world.scry(&["--connection", "direct", "token", "list"], "");
    assert_eq!(code(&listed), 0, "{}", err(&listed));
    let labels: Vec<_> = out(&listed).lines().map(|line| line.split('\t').nth(2).unwrap().to_string()).collect();
    assert_eq!(labels, ["scry box", "scry direct"], "one exec minted each");
    #[cfg(unix)]
    session_flow(&world, "box", "/root", &kill_helper);
    let profiles = world.profiles();
    assert!(!profiles.contains("ssh"), "no container route uses SSH: {profiles}");
}

#[test]
fn podman_route_through_exec_and_the_published_port() {
    container_route("podman");
}

#[test]
fn docker_route_through_the_docker_command() {
    container_route("docker");
}

#[test]
fn profiles_from_before_remote_routes_still_load() {
    let world = World::new();
    platform::private_dir(&world.client).unwrap();
    let old = r#"{"installationId": "inst1", "current": "local", "profiles": {"local": {"route": {"kind": "local"}, "workspaceId": "w1"}}}"#;
    platform::write_private(&world.client.join("profiles.json"), old.as_bytes()).unwrap();
    let used = world.scry(&["use", "local"], "");
    assert_eq!(code(&used), 0, "{}", err(&used));
}
