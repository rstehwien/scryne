//! `scry` against an in-process daemon, a fake daemon that drops a reply,
//! and (on Linux) a daemon it starts itself.

use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::descriptor::Descriptor;
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::{Id, Time, VERSION};
use scryned::credentials::Store;
use scryned::paths::Paths;
use scryned::settings::Settings;
use scryned::{daemon, ops, platform, tls};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Callback, ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::HeaderValue;

static WORLDS: AtomicUsize = AtomicUsize::new(0);

/// Separate daemon and client directories for one test.
struct World {
    root: PathBuf,
    paths: Paths,
    client: PathBuf,
}

impl World {
    fn new() -> Self {
        let n = WORLDS.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("scry-cli-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let state = root.join("daemon");
        let paths = Paths { settings: root.join("settings.jsonc"), runtime: state.join("run"), state };
        let client = root.join("client");
        Self { root, paths, client }
    }

    fn mint(&self) -> String {
        let mut store = Store::open(&self.paths.state, 64).unwrap();
        let now = Time::from_unix_millis(ops::system_clock()());
        store.issue(scryned::server::new_id(), "test", CredentialSource::Cli, now, scryned::server::random32()).unwrap()
    }

    fn scry(&self, args: &[&str], stdin: &str) -> Output {
        self.scry_with(args, stdin, &[])
    }

    /// `scry` with this world's directories, and `env` on top.
    fn command(&self, args: &[&str], env: &[(&str, &std::ffi::OsStr)]) -> Command {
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
            .env_remove("SCRYNE_SESSION_ID")
            .env_remove("VISUAL")
            .env_remove("EDITOR")
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn scry_with(&self, args: &[&str], stdin: &str, env: &[(&str, &std::ffi::OsStr)]) -> Output {
        let mut child = self.command(args, env).spawn().unwrap();
        std::io::Write::write_all(child.stdin.as_mut().unwrap(), stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    fn descriptor(&self) -> Descriptor {
        daemon::read_descriptor(&self.paths).unwrap()
    }

    fn write_descriptor(&self, descriptor: &Descriptor) {
        platform::write_private(&self.paths.descriptor(), &serde_json::to_vec(descriptor).unwrap()).unwrap();
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A real daemon in this process, until dropped.
struct InProcess {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for InProcess {
    fn drop(&mut self) {
        let _ = self.stop.take().unwrap().send(());
        self.thread.take().unwrap().join().unwrap();
    }
}

fn serve(world: &World) -> InProcess {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (stop, stopped) = oneshot::channel();
    let paths = world.paths.clone();
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async move {
            let running = daemon::start(&paths, Settings::default(), ops::system_clock()).await.unwrap();
            ready_tx.send(()).unwrap();
            let _ = stopped.await;
            drop(running);
        });
    });
    ready_rx.recv().unwrap();
    InProcess { stop: Some(stop), thread: Some(thread) }
}

#[test]
fn login_tokens_and_operations() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    let workspace = world.descriptor().workspace_id;

    let login = world.scry(&["login"], &format!("{secret}\n"));
    assert_eq!(code(&login), 0, "{}", err(&login));
    assert_eq!(out(&login), format!("local\t{}\n", workspace.as_str()));
    let profiles = std::fs::read_to_string(world.client.join("profiles.json")).unwrap();
    assert!(!profiles.contains(&secret), "profiles never hold a secret");

    let issued = world.scry(&["token", "issue", "--label", "laptop"], "");
    assert_eq!(code(&issued), 0, "{}", err(&issued));
    let issued = out(&issued);
    let [laptop_id, laptop_secret] = issued.lines().collect::<Vec<_>>()[..] else { panic!("{issued}") };

    let list = world.scry(&["token", "list"], "");
    assert_eq!(code(&list), 0, "{}", err(&list));
    let list = out(&list);
    assert!(list.lines().any(|line| line.starts_with(laptop_id) && line.ends_with("laptop\tissued\tlive")), "{list}");
    assert!(!list.contains(laptop_secret) && !list.contains(&secret));

    // As Windows PowerShell pipes it on a UTF-8 console: a byte-order mark
    // first and CRLF last.
    let piped = world.scry(&["login", "laptop"], &format!("\u{feff}{laptop_secret}\r\n"));
    assert_eq!(code(&piped), 0, "{}", err(&piped));
    assert_eq!(code(&world.scry(&["use", "local"], "")), 0);
    let revoked = world.scry(&["token", "revoke", laptop_id], "");
    assert_eq!((code(&revoked), out(&revoked)), (0, format!("{laptop_id}\n")), "{}", err(&revoked));
    let version = world.scry(&["--connection", "laptop", "version"], "");
    assert_eq!(code(&version), 0);
    assert!(out(&version).contains("scryned\tunreachable: Authentication failed"), "{}", out(&version));
    let version = world.scry(&["version"], "");
    assert!(out(&version).contains(&format!("protocol 0.2\tworkspace {}", workspace.as_str())), "{}", out(&version));

    // Revoking the token a profile connects with succeeds; the connection
    // closes after the reply.
    let issued = world.scry(&["token", "issue", "--label", "self"], "");
    let issued = out(&issued);
    let [self_id, self_secret] = issued.lines().collect::<Vec<_>>()[..] else { panic!("{issued}") };
    assert_eq!(code(&world.scry(&["login", "self"], &format!("{self_secret}\n"))), 0);
    assert_eq!(code(&world.scry(&["use", "local"], "")), 0);
    let revoked = world.scry(&["--connection", "self", "token", "revoke", self_id], "");
    assert_eq!((code(&revoked), out(&revoked)), (0, format!("{self_id}\n")), "{}", err(&revoked));
    let version = world.scry(&["--connection", "self", "version"], "");
    assert!(out(&version).contains("scryned\tunreachable: Authentication failed"), "{}", out(&version));

    let missing = world.scry(&["op", "get", "opNever"], "");
    assert_eq!((code(&missing), out(&missing)), (3, "opNever\n".to_string()));
    assert_eq!(code(&world.scry(&["use", "nobody"], "")), 1);
    assert_eq!(code(&world.scry(&["token", "frobnicate"], "")), 2);
    assert_eq!(code(&world.scry(&["login", "bad/name"], "")), 2);
}

fn fields(output: &Output) -> Vec<String> {
    out(output).trim_end().split('\t').map(str::to_string).collect()
}

#[test]
fn roots_projects_and_inspect() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = world.root.join("work");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();

    let added = world.scry(&["root", "add", dir.to_str().unwrap()], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    let root = fields(&added);
    // Shown without the `\\?\` prefix Windows canonical paths carry.
    let shown = dir.to_str().unwrap().trim_start_matches(r"\\?\");
    assert_eq!((root[2].as_str(), root[3].as_str()), (shown, "present"));
    assert_eq!(out(&world.scry(&["root", "list"], "")), out(&added));

    let project = world.scry(&["project", "add", "scryne", "--root", &root[0]], "");
    assert_eq!(code(&project), 0, "{}", err(&project));
    let project = fields(&project);
    assert_eq!((project[2].as_str(), project[3].clone()), ("scryne", format!("root:{}", root[0])));

    let stale = world.scry(&["project", "set", &project[0], "--rev", "-rvOld", "--name", "x"], "");
    assert_eq!(code(&stale), 1, "a revision the user did not observe: {}", err(&stale));
    let renamed = world.scry(&["project", "set", &project[0], "--rev", &project[1], "--name", "renamed"], "");
    assert_eq!(code(&renamed), 0, "{}", err(&renamed));
    let renamed = fields(&renamed);
    assert_eq!((renamed[2].as_str(), renamed[3].as_str()), ("renamed", project[3].as_str()), "items kept");

    let used = world.scry(&["root", "remove", &root[0], "--rev", &root[1]], "");
    assert_eq!(code(&used), 1);
    assert!(err(&used).contains("project uses this root"), "{}", err(&used));
    assert_eq!(code(&world.scry(&["project", "remove", &project[0], "--rev", &renamed[1]], "")), 0);
    assert_eq!(out(&world.scry(&["project", "list"], "")), "");
    assert_eq!(code(&world.scry(&["root", "remove", &root[0], "--rev", &root[1]], "")), 0);
    assert!(dir.exists());

    let inspected = world.scry(&["daemon", "inspect"], "");
    assert_eq!(code(&inspected), 0, "{}", err(&inspected));
    let inspect = out(&inspected);
    let keys: Vec<&str> = inspect.lines().map(|line| line.split('\t').next().unwrap()).collect();
    assert_eq!(keys, ["state", "revision", "sessions", "operations"]);
    assert!(inspect.starts_with("state\trunning\n"));
}

#[test]
fn untrusted_descriptors_fail_before_any_secret_is_sent() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let good = world.descriptor();

    let mut wrong_key = good.clone();
    wrong_key.spki_sha256 = scryne_protocol::types::Digest::of(b"another key");
    world.write_descriptor(&wrong_key);
    let refused = world.scry(&["token", "list"], "");
    assert_eq!(code(&refused), 1);
    assert!(err(&refused).contains("TLS"), "{}", err(&refused));

    let mut elsewhere = good.clone();
    elsewhere.workspace_id = Id::new("wOther").unwrap();
    world.write_descriptor(&elsewhere);
    let refused = world.scry(&["token", "list"], "");
    assert_eq!(code(&refused), 1);
    assert!(err(&refused).contains("nothing was sent"), "{}", err(&refused));

    world.write_descriptor(&good);
    assert_eq!(code(&world.scry(&["token", "list"], "")), 0);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(world.paths.descriptor(), std::fs::Permissions::from_mode(0o644)).unwrap();
        let refused = world.scry(&["token", "list"], "");
        assert_eq!(code(&refused), 1);
        assert!(err(&refused).contains("not trusted"), "{}", err(&refused));
        assert!(!err(&refused).contains("cannot start"), "an untrusted descriptor starts nothing");
    }
}

/// The fake daemon's upgrade: it always speaks `scryne.rpc`.
struct Subprotocol;

impl Callback for Subprotocol {
    fn on_request(self, _: &Request, mut response: Response) -> Result<Response, ErrorResponse> {
        response.headers_mut().insert("sec-websocket-protocol", HeaderValue::from_static("scryne.rpc"));
        Ok(response)
    }
}

/// A daemon that answers initialize and lookups, and drops the connection
/// on any other request.
fn fake(world: &World) -> std::thread::JoinHandle<()> {
    platform::private_dir(&world.paths.state).unwrap();
    platform::private_dir(&world.paths.runtime).unwrap();
    let now = Time::from_unix_millis(ops::system_clock()());
    let identity = tls::generated(&world.paths.state, &["127.0.0.1".to_string()], &now).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    world.write_descriptor(&Descriptor {
        workspace_id: Id::new("wFake").unwrap(),
        incarnation: Id::new("iFake").unwrap(),
        versions: vec![VERSION],
        url: daemon::url(address),
        spki_sha256: identity.pin(),
    });
    let acceptor = tokio_rustls::TlsAcceptor::from(identity.server_config().unwrap());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async move {
            listener.set_nonblocking(true).unwrap();
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            loop {
                let Ok(Ok((tcp, _))) = tokio::time::timeout(Duration::from_secs(20), listener.accept()).await else {
                    return;
                };
                let Ok(tls) = acceptor.accept(tcp).await else { continue };
                let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(tls, Subprotocol).await else { continue };
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let request: Value = serde_json::from_str(text.as_str()).unwrap();
                    let result = match request["method"].as_str().unwrap() {
                        "connection.initialize" => json!({"version":{"major":0,"minor":2},"capabilities":[],
                            "workspaceId":"wFake","incarnation":"iFake","connectionId":"c1","credentialId":"cr",
                            "daemonVersion":"0","platform":"linux","state":"running",
                            "limits":scryne_protocol::Limits::default()}),
                        "operation.get" => json!({"operation": null}),
                        _ => break,
                    };
                    let reply = json!({"jsonrpc":"2.0","id":request["id"],"result":result});
                    ws.send(Message::Text(reply.to_string().into())).await.unwrap();
                }
            }
        });
    })
}

fn pending(world: &World) -> Vec<Value> {
    match platform::read_private(&world.client.join("pending.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap(),
        Err(_) => Vec::new(),
    }
}

#[test]
fn a_lost_reply_is_an_unknown_outcome_looked_up_and_never_replayed() {
    let world = World::new();
    let _fake = fake(&world);
    assert_eq!(code(&world.scry(&["login"], "any\n")), 0);
    let issued = world.scry(&["token", "issue", "--label", "x"], "");
    assert_eq!(code(&issued), 3, "{}", err(&issued));
    let operation_id = out(&issued).trim().to_string();
    assert!(err(&issued).contains(&format!("scry op get {operation_id}")), "{}", err(&issued));
    let records = pending(&world);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["operationId"], operation_id.as_str());
    assert_eq!(records[0]["method"], "credential.issue");

    // The next command looks the record up first; the fake has no record,
    // so it never arrived, and it is reported rather than resent.
    let looked_up = world.scry(&["op", "get", "opOther"], "");
    assert!(err(&looked_up).contains(&format!("{operation_id} (credential.issue) never reached the daemon")));
    assert_eq!(pending(&world), Vec::<Value>::new());
}

/// Launching through the real `scryned` binary; Linux finds the detached
/// daemon by its environment to stop it.
#[cfg(target_os = "linux")]
mod launcher {
    use std::path::Path;

    use super::*;

    fn gone_within_five_seconds(path: &Path) -> bool {
        for _ in 0..100 {
            if !path.exists() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// Stops the detached daemon serving `state`, found by its environment.
    fn stop_daemon(state: &Path) {
        let needle = format!("SCRYNED_STATE_DIR={}", state.display());
        for entry in std::fs::read_dir("/proc").unwrap().flatten() {
            let Ok(environ) = std::fs::read(entry.path().join("environ")) else { continue };
            if environ.split(|&b| b == 0).any(|var| var == needle.as_bytes()) {
                let pid = entry.file_name().to_string_lossy().into_owned();
                if pid.parse::<u32>().is_ok_and(|pid| pid != std::process::id()) {
                    let _ = Command::new("kill").arg(&pid).status();
                }
            }
        }
    }

    #[test]
    fn login_starts_a_missing_daemon() {
        let world = World::new();
        let scryned = PathBuf::from(env!("CARGO_BIN_EXE_scry")).with_file_name("scryned");
        assert!(scryned.exists(), "run through `cargo test --workspace`, which builds scryned");
        let secret = world.mint();
        let mut command = Command::new(env!("CARGO_BIN_EXE_scry"));
        command
            .arg("login")
            .env("HOME", &world.root)
            .env("SCRYNED_STATE_DIR", &world.paths.state)
            .env("SCRYNED_CONFIG", &world.paths.settings)
            .env("SCRYNE_CLIENT_DIR", &world.client)
            .env("SCRYNE_CREDENTIAL_STORE", "file")
            .env("SCRYNED_BIN", &scryned)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        std::io::Write::write_all(child.stdin.as_mut().unwrap(), format!("{secret}\n").as_bytes()).unwrap();
        let login = child.wait_with_output().unwrap();
        let started = world.paths.descriptor().exists();
        let listed = world.scry(&["token", "list"], "");
        stop_daemon(&world.paths.state);
        assert!(gone_within_five_seconds(&world.paths.descriptor()), "the daemon removes its descriptor at SIGTERM");
        assert_eq!(code(&login), 0, "{}", err(&login));
        assert!(started);
        assert_eq!(code(&listed), 0, "{}", err(&listed));
    }
}

/// Reads a child's standard output on a thread, so a test can wait for text.
#[cfg(unix)]
struct Watched {
    seen: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

#[cfg(unix)]
impl Watched {
    fn new(mut stdout: impl std::io::Read + Send + 'static) -> Self {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = std::sync::Arc::clone(&seen);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n) = std::io::Read::read(&mut stdout, &mut buffer) {
                if n == 0 {
                    break;
                }
                kept.lock().unwrap().extend_from_slice(&buffer[..n]);
            }
        });
        Self { seen }
    }

    /// Waits until `needle` is on the screen, even wrapped across rows:
    /// escape sequences and whitespace are dropped from both before
    /// comparing.
    fn wait_for(&self, needle: &str) {
        let needle = Self::bare(needle);
        for _ in 0..200 {
            if Self::bare(&String::from_utf8_lossy(&self.seen.lock().unwrap())).contains(&needle) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{needle:?} never appeared in {:?}", String::from_utf8_lossy(&self.seen.lock().unwrap()));
    }

    /// Waits until the raw bytes hold `needle`, escape sequences and all.
    fn wait_for_raw(&self, needle: &str) {
        for _ in 0..200 {
            if String::from_utf8_lossy(&self.seen.lock().unwrap()).contains(needle) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{needle:?} never appeared in {:?}", String::from_utf8_lossy(&self.seen.lock().unwrap()));
    }

    /// The text without CSI sequences and whitespace.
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
}

/// `--profile` on `new` names a launch profile; the connection profile is
/// `--connection`, so the two never take each other's value.
#[cfg(unix)]
#[test]
fn new_by_launch_profile_beside_a_connection_profile() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize(&world.root).unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let created =
        world.scry(&["--connection", "local", "new", "--profile", "shell", "--cwd", dir.to_str().unwrap()], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!((listed[0].as_str(), listed[2].as_str()), (session.as_str(), "running"));
}

/// Another spelling of a root's directory: on Unix a link to it, as macOS's
/// `/tmp` is to `/private/tmp`; on Windows the path in other case, as an
/// 8.3 short name is another spelling of a long one.
fn alias_of(world: &World, dir: &Path) -> PathBuf {
    #[cfg(unix)]
    {
        let alias = world.root.join("alias");
        std::os::unix::fs::symlink(dir, &alias).unwrap();
        alias
    }
    #[cfg(windows)]
    {
        let _ = world;
        PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\").to_uppercase())
    }
}

#[test]
fn new_finds_the_root_of_another_spelling_of_its_directory() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        dir
    })
    .unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let alias = alias_of(&world, &dir).join("sub");
    let program: &[&str] = if cfg!(windows) { &["cmd.exe", "/d", "/k"] } else { &["/bin/sh", "-c", "exec cat"] };
    let mut args = vec!["new", "--cwd", alias.to_str().unwrap(), "--"];
    args.extend(program);
    let created = world.scry(&args, "");
    assert_eq!(code(&created), 0, "{}", err(&created));
}

#[cfg(unix)]
#[test]
fn terminal_sessions_from_new_to_remove() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        dir
    })
    .unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let outside = world.scry(&["new", "--cwd", "/", "--", "/bin/sh"], "");
    assert_eq!(code(&outside), 1);
    assert!(err(&outside).contains("no root contains"), "{}", err(&outside));
    let usage = world.scry(&["new", "--cwd", dir.to_str().unwrap()], "");
    assert_eq!(code(&usage), 2, "a profile or a command: {}", err(&usage));

    let sub = dir.join("sub");
    let created = world.scry(&["new", "--cwd", sub.to_str().unwrap(), "--", "/bin/sh", "-c", "pwd; exec cat"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!((listed[0].as_str(), listed[2].as_str(), listed[3].as_str()), (session.as_str(), "running", "free"));
    assert_eq!(listed[4], "/bin/sh");

    // Attach through pipes: the screen arrives, typed input reaches the
    // program, and Ctrl+] detaches without ending the session.
    let mut attach = Command::new(env!("CARGO_BIN_EXE_scry"))
        .args(["attach", &session])
        .env("HOME", &world.root)
        .env("SCRYNED_STATE_DIR", &world.paths.state)
        .env("SCRYNED_CONFIG", &world.paths.settings)
        .env_remove("SCRYNED_RUNTIME_DIR")
        .env("SCRYNE_CLIENT_DIR", &world.client)
        .env("SCRYNE_CREDENTIAL_STORE", "file")
        .env("SCRYNED_BIN", world.root.join("no-such-scryned"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let screen = Watched::new(attach.stdout.take().unwrap());
    screen.wait_for(sub.to_str().unwrap());
    let mut keys = attach.stdin.take().unwrap();
    std::io::Write::write_all(&mut keys, b"typed-through\r").unwrap();
    screen.wait_for("typed-through");
    std::io::Write::write_all(&mut keys, b"\x1d").unwrap();
    let detached = attach.wait_with_output().unwrap();
    assert_eq!(detached.status.code(), Some(0), "{}", err(&detached));
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!((listed[2].as_str(), listed[3].as_str()), ("running", "free"), "detaching released control");

    let renamed = world.scry(&["rename", &session, "--rev", &listed[1], "builds"], "");
    assert_eq!(code(&renamed), 0, "{}", err(&renamed));
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!(listed[4], "builds");
    let stale = world.scry(&["end", &session, "--rev", "-rvOld"], "");
    assert_eq!(code(&stale), 1, "{}", err(&stale));
    let ended = world.scry(&["end", &session, "--rev", &listed[1]], "");
    assert_eq!(code(&ended), 0, "{}", err(&ended));
    let listed = fields(&world.scry(&["ls"], ""));
    assert!(listed[2].starts_with("exited:"), "{listed:?}");

    let resumed = world.scry(&["resume", &session, "--mode", "restart"], "");
    assert_eq!(code(&resumed), 0, "{}", err(&resumed));
    let again = out(&resumed).trim().to_string();
    assert_ne!(again, session);
    let removed = world.scry(&["remove", &session, "--rev", &listed[1]], "");
    assert_eq!(code(&removed), 0, "{}", err(&removed));
    let listed = out(&world.scry(&["ls"], ""));
    assert_eq!(listed.lines().count(), 1, "{listed}");
    assert!(listed.starts_with(&again));
}

/// The inbox, its actions bound to the revision or sequence shown, and
/// reports from a hook.
#[cfg(unix)]
#[test]
fn attention_inbox_read_dismiss_clear_and_report() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let created = world.scry(&["new", "--cwd", dir.to_str().unwrap(), "--", "/bin/sh", "-c", "exec cat"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();
    let inbox = |world: &World| {
        let output = world.scry(&["inbox"], "");
        assert_eq!(code(&output), 0, "{}", err(&output));
        let text = out(&output);
        let mut lines = text.lines();
        let sequence = lines.next().unwrap().strip_prefix("sequence\t").unwrap().to_string();
        let rows: Vec<Vec<String>> =
            lines.map(|line| line.trim_end().split('\t').map(str::to_string).collect()).collect();
        (sequence, rows)
    };
    assert_eq!(inbox(&world).1, Vec::<Vec<String>>::new(), "nothing needs you yet");
    let missing = world.scry(&["report", "done"], "");
    assert_eq!(code(&missing), 2, "no session and no SCRYNE_SESSION_ID: {}", err(&missing));

    let reported = world.scry(&["report", "done", "--session", &session, "--app", "hook"], "");
    assert_eq!(code(&reported), 0, "{}", err(&reported));
    let row = fields(&reported);
    assert_eq!(
        (row[0].as_str(), row[2].as_str(), row[3].as_str(), row[4].as_str()),
        (session.as_str(), "done", "unread", "report")
    );
    assert_eq!(row[5], "hook");
    let (_, rows) = inbox(&world);
    assert_eq!(rows, std::slice::from_ref(&row));
    let read = world.scry(&["read", &session, "--rev", &row[1]], "");
    assert_eq!(code(&read), 0, "{}", err(&read));
    let read = fields(&read);
    assert_eq!((read[2].as_str(), read[3].as_str()), ("done", "read"));
    let stale = world.scry(&["dismiss", &session, "--rev", &row[1]], "");
    assert_eq!(code(&stale), 1, "the revision the user saw is gone: {}", err(&stale));
    let dismissed = world.scry(&["dismiss", &session, "--rev", &read[1]], "");
    assert_eq!(code(&dismissed), 0, "{}", err(&dismissed));
    assert_eq!(fields(&dismissed)[2..5], ["idle", "read", "manual"]);
    assert_eq!(inbox(&world).1, Vec::<Vec<String>>::new());
    let all = out(&world.scry(&["inbox", "--all"], ""));
    assert!(all.lines().any(|line| line.starts_with(&session)), "{all}");

    let blocked = ["report", "blocked", "--kind", "permission", "--message", "Run tests?", "--session", &session];
    assert_eq!(code(&world.scry(&blocked, "")), 0);
    let (observed, rows) = inbox(&world);
    assert_eq!((rows[0][2].as_str(), rows[0][6].as_str()), ("needsPermission", "Run tests?"));
    let usage = world.scry(&["clear", "--all"], "");
    assert_eq!(code(&usage), 2, "--all takes the sequence shown: {}", err(&usage));
    assert_eq!(code(&world.scry(&["report", "blocked", "--kind", "auth", "--session", &session], "")), 0);
    let stale = world.scry(&["clear", "--all", "--seq", &observed], "");
    assert_eq!(code(&stale), 1, "attention changed after the sequence shown: {}", err(&stale));
    let (observed, rows) = inbox(&world);
    assert_eq!(rows[0][2], "needsAuth");
    let cleared = world.scry(&["clear", "--all", "--seq", &observed], "");
    assert_eq!((code(&cleared), out(&cleared).trim()), (0, "1"), "{}", err(&cleared));
    assert_eq!(inbox(&world).1, Vec::<Vec<String>>::new());
    let done = world.scry(&["dismiss", "--all", "--seq", &inbox(&world).0], "");
    assert_eq!((code(&done), out(&done).trim()), (0, "0"));
}

/// A session created without a terminal starts at 80x24; attaching on a
/// real one must give it the window, or a full-screen program draws into a
/// corner of it. The same path serves a window resized later: control is
/// free once input has been idle five seconds, and taking it carries the
/// size.
#[cfg(unix)]
#[test]
fn attaching_on_a_terminal_resizes_the_session_to_the_window() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    assert_eq!(code(&world.scry(&["root", "add", dir.to_str().unwrap()], "")), 0);
    let created = world.scry(&["new", "--cwd", dir.to_str().unwrap(), "--", "/bin/sh"], "");
    assert_eq!(code(&created), 0, "{}", err(&created));
    let session = out(&created).trim().to_string();

    // `scry attach` on a 100x30 terminal of this test's own.
    let env = [
        ("HOME", world.root.clone()),
        ("SCRYNED_STATE_DIR", world.paths.state.clone()),
        ("SCRYNED_CONFIG", world.paths.settings.clone()),
        ("SCRYNE_CLIENT_DIR", world.client.clone()),
        ("SCRYNE_CREDENTIAL_STORE", PathBuf::from("file")),
        ("SCRYNED_BIN", world.root.join("no-such-scryned")),
        ("TERM", PathBuf::from("xterm-256color")),
    ];
    let launch = platform::Launch {
        argv: vec![env!("CARGO_BIN_EXE_scry").into(), "attach".into(), session],
        cwd: Some(world.root.clone()),
        env: env.into_iter().map(|(name, value)| (name.into(), value.to_string_lossy().into_owned())).collect(),
        size: scryned::term::Size { cols: 100, rows: 30 },
    };
    let mut attached = platform::Terminals::spawn(&platform::NativeTerminals, &launch).unwrap();
    let screen = Watched::new(attached.reader);
    // The thirtieth row is only drawn once the session has thirty rows, and
    // nothing has been typed, so only the attach can have resized it.
    screen.wait_for("$");
    screen.wait_for_raw("\x1b[30;1H");
    std::io::Write::write_all(&mut attached.writer, b"stty size\r").unwrap();
    screen.wait_for("30 100");
    std::io::Write::write_all(&mut attached.writer, b"\x1d").unwrap();
    assert_eq!(attached.process.wait().unwrap().code, Some(0));
    let listed = fields(&world.scry(&["ls"], ""));
    assert_eq!(listed[2], "running", "{listed:?}");
}

/// A scripted editor: it runs `body` with the copy as its one argument
/// (`$1` on Unix, `%1` on Windows), never anything interactive.
fn editor(world: &World, name: &str, unix: &str, windows: &str) -> PathBuf {
    editor_in(&world.root, name, unix, windows)
}

fn editor_in(dir: &Path, name: &str, unix: &str, windows: &str) -> PathBuf {
    if cfg!(windows) {
        let path = dir.join(format!("{name}.cmd"));
        std::fs::write(&path, format!("@echo off\r\n{windows}\r\n")).unwrap();
        path
    } else {
        let path = dir.join(format!("{name}.sh"));
        std::fs::write(&path, format!("#!/bin/sh\n{unix}\n")).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        path
    }
}

/// Waits up to ten seconds for `path` to exist.
fn appears(path: &Path) -> bool {
    for _ in 0..400 {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

/// Forwards TCP connections to `target` until `cut` ends the open ones.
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
                for (mut from, mut to) in [(client.try_clone().unwrap(), server.try_clone().unwrap()), (server, client)]
                {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut to);
                        let _ = to.shutdown(Shutdown::Write);
                    });
                }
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

/// An editor left open past the daemon's 30-second ping deadline lost the
/// connection that read the file, and the save with it. Here a proxy ends
/// that connection while the editor is open: the save goes over a new one.
#[test]
fn an_edit_saves_over_a_new_connection_once_the_editor_quits() {
    let world = World::new();
    let _daemon = serve(&world);
    let mut descriptor = world.descriptor();
    let address = descriptor.url.trim_start_matches("wss://").trim_end_matches("/rpc").parse().unwrap();
    let proxy = Proxy::to(address);
    descriptor.url = format!("wss://127.0.0.1:{}/rpc", proxy.port);
    world.write_descriptor(&descriptor);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = world.root.join("work");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();
    let shown = PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    assert_eq!(code(&world.scry(&["root", "add", shown.to_str().unwrap()], "")), 0);
    let notes = shown.join("notes.md");
    std::fs::write(&notes, "one\n").unwrap();

    let (opened, go) = (world.root.join("opened"), world.root.join("go"));
    let waits = editor(
        &world,
        "waits",
        &format!(
            r#"touch '{}'; while [ ! -e '{}' ]; do sleep 0.05; done; printf 'edited\n' >> "$1""#,
            opened.display(),
            go.display()
        ),
        &format!(
            "echo.> \"{}\"\r\n:wait\r\nif not exist \"{}\" (ping -n 2 127.0.0.1 >nul & goto wait)\r\necho edited>> %1",
            opened.display(),
            go.display()
        ),
    );
    let edit = world.command(&["edit", notes.to_str().unwrap()], &[("VISUAL", waits.as_os_str())]).spawn().unwrap();
    assert!(appears(&opened), "the editor never started");
    proxy.cut();
    std::fs::write(&go, "").unwrap();
    let edited = edit.wait_with_output().unwrap();
    assert_eq!(code(&edited), 0, "{}", err(&edited));
    assert_eq!(fields(&edited)[1], "written");
    let expected = if cfg!(windows) { "one\nedited\r\n" } else { "one\nedited\n" };
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), expected);
}

/// A save larger than one credit window spends each credit as it arrives
/// rather than waiting out the pump before sending the last window.
#[test]
fn a_save_past_the_credit_window_does_not_stall() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    let shown = PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    assert_eq!(code(&world.scry(&["root", "add", shown.to_str().unwrap()], "")), 0);
    let big = shown.join("big.md");
    let text = "a line of text for a large save\n".repeat(100_000);
    let started = std::time::Instant::now();
    let created = world.scry(&["put", big.to_str().unwrap(), "--create"], &text);
    assert_eq!(code(&created), 0, "{}", err(&created));
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "took {:?}", started.elapsed());
    assert_eq!(std::fs::read(&big).unwrap(), text.as_bytes());
}

#[test]
fn files_stat_list_read_put_watch_and_edit() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        dir
    })
    .unwrap();
    let shown = PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    assert_eq!(code(&world.scry(&["root", "add", shown.to_str().unwrap()], "")), 0);
    let notes = shown.join("notes.md");
    let path = notes.to_str().unwrap();
    std::fs::write(&notes, "one\r\ntwo\r\n").unwrap();

    let stat = world.scry(&["stat", path, "--sha256", &digest(b"one\r\ntwo\r\n")], "");
    assert_eq!(code(&stat), 0, "{}", err(&stat));
    let stat = out(&stat);
    let lines: Vec<&str> = stat.lines().collect();
    let version: Vec<&str> = lines[0].split('\t').collect();
    assert_eq!(&version[1..], ["10", &digest(b"one\r\ntwo\r\n"), "text", "text/markdown", "utf8", "crlf"]);
    assert_eq!(lines[1], "matches");
    let revision = version[0].to_string();

    let listed = world.scry(&["ls-files", shown.to_str().unwrap()], "");
    assert_eq!(out(&listed), "file\tnotes.md\ndirectory\tsub\n", "{}", err(&listed));
    let cat = world.scry(&["cat", path], "");
    assert_eq!((code(&cat), out(&cat)), (0, "one\r\ntwo\r\n".to_string()), "{}", err(&cat));
    let copy = world.root.join("copy.md");
    let got = world.scry(&["get", path, copy.to_str().unwrap()], "");
    assert_eq!(out(&got).trim(), revision);
    assert_eq!(std::fs::read(&copy).unwrap(), b"one\r\ntwo\r\n");
    let stale = world.scry(&["cat", path, "--rev", "rOther"], "");
    assert_eq!(code(&stale), 1);

    // put: conditional on the observed revision, or create-if-absent.
    let saved = world.scry(&["put", path, "--rev", &revision], "three\n");
    assert_eq!(code(&saved), 0, "{}", err(&saved));
    let saved = fields(&saved);
    assert_eq!(saved[1], "written");
    assert_eq!(std::fs::read(&notes).unwrap(), b"three\n");
    let conflict = world.scry(&["put", path, "--rev", &revision], "four\n");
    assert_eq!(code(&conflict), 1);
    assert!(err(&conflict).contains(&format!("it is now at {}", saved[0])), "{}", err(&conflict));
    assert_eq!(std::fs::read(&notes).unwrap(), b"three\n");
    let created = world.scry(&["put", shown.join("sub").join("new.md").to_str().unwrap(), "--create"], "new\n");
    assert_eq!((code(&created), fields(&created)[1].as_str()), (0, "created"), "{}", err(&created));
    let exists = world.scry(&["put", path, "--create"], "x");
    assert_eq!(code(&exists), 1, "{}", err(&exists));
    let usage = world.scry(&["put", path], "x");
    assert_eq!(code(&usage), 2, "--rev or --create");
    assert_eq!(pending(&world), Vec::<Value>::new(), "settled saves leave no record");

    // watch: the subscription, then a change.
    let mut watch = world.command(&["watch", path, "--count", "1"], &[]).spawn().unwrap();
    let mut stdout = std::io::BufReader::new(watch.stdout.take().unwrap());
    let mut first = String::new();
    std::io::BufRead::read_line(&mut stdout, &mut first).unwrap();
    assert!(first.starts_with("watching\t"), "{first}");
    std::fs::write(&notes, "changed by an agent\n").unwrap();
    let mut rest = String::new();
    std::io::Read::read_to_string(&mut stdout, &mut rest).unwrap();
    assert!(watch.wait().unwrap().success());
    assert!(rest.starts_with("changed\t") || rest.starts_with("replaced\t"), "{rest}");

    // edit: the copy is saved at the revision it was read at.
    let append = editor(&world, "append", r#"printf 'edited\n' >> "$1""#, "echo edited>> %1");
    let env = [("VISUAL", append.as_os_str())];
    let edited = world.scry_with(&["edit", path], "", &env);
    assert_eq!(code(&edited), 0, "{}", err(&edited));
    let expected = if cfg!(windows) { "changed by an agent\nedited\r\n" } else { "changed by an agent\nedited\n" };
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), expected);
    assert_eq!(fields(&edited)[1], "written");

    // An agent writes while the editor is open: the save conflicts, both
    // revisions are printed, and the edited copy is kept.
    let race = editor(
        &world,
        "race",
        &format!(r#"printf 'mine\n' >> "$1"; printf 'agent\n' > '{}'"#, notes.display()),
        &format!("echo mine>> %1\r\necho agent> \"{}\"", notes.display()),
    );
    let before = world.scry(&["stat", path], "");
    assert_eq!(code(&before), 0, "{}", err(&before));
    let before = fields(&before)[0].clone();
    let raced = world.scry_with(&["edit", path], "", &[("EDITOR", race.as_os_str())]);
    assert_eq!(code(&raced), 1, "{}", err(&raced));
    let revisions = fields(&raced);
    let now = fields(&world.scry(&["stat", path], ""))[0].clone();
    assert_eq!(revisions, [before, now]);
    let kept = err(&raced);
    let kept = kept.lines().last().unwrap();
    let copy = kept.rsplit_once("kept at ").unwrap().1;
    assert!(std::fs::read_to_string(copy).unwrap().ends_with(if cfg!(windows) { "mine\r\n" } else { "mine\n" }));
    assert!(err(&raced).contains("mine"), "the two texts side by side: {}", err(&raced));
    assert!(std::fs::read_to_string(&notes).unwrap().starts_with("agent"), "never overwritten");
    let no_editor = world.scry(&["edit", path], "");
    assert_eq!(code(&no_editor), 2, "{}", err(&no_editor));

    // An editor in a directory with a space: its path alone, or quoted and
    // followed by arguments.
    let spaced = world.root.join("my editors");
    std::fs::create_dir_all(&spaced).unwrap();
    let whole = editor_in(&spaced, "whole", r#"printf 'whole\n' >> "$1""#, "echo whole>> %1");
    let edited = world.scry_with(&["edit", path], "", &[("VISUAL", whole.as_os_str())]);
    assert_eq!(code(&edited), 0, "{}", err(&edited));
    let tagged = editor_in(&spaced, "tagged", r#"printf '%s\n' "$1" >> "$2""#, "echo %1>> %2");
    let quoted = std::ffi::OsString::from(format!("\"{}\" --tag", tagged.display()));
    let edited = world.scry_with(&["edit", path], "", &[("VISUAL", quoted.as_os_str())]);
    assert_eq!(code(&edited), 0, "{}", err(&edited));
    let expected = if cfg!(windows) { "whole\r\n--tag\r\n" } else { "whole\n--tag\n" };
    assert!(std::fs::read_to_string(&notes).unwrap().ends_with(expected), "both editors ran");

    // A pending save left by a client killed before sending it: the next
    // command looks it up first, reports it, and keeps its bytes for the
    // user without saving them.
    let workspace = world.descriptor().workspace_id;
    let location: Value = serde_json::from_str(r#"{"workspaceId":"w","rootId":"r","segments":[]}"#).unwrap();
    let save = scryne_client::files::LightSave::new(
        Id::new("opKilled").unwrap(),
        serde_json::from_value(location).unwrap(),
        Some(Id::new("rOld").unwrap()),
        b"unsent".to_vec(),
    );
    let record = serde_json::to_vec(&[save.record(&workspace, ops::system_clock()())]).unwrap();
    platform::write_private(&world.client.join("pending.json"), &record).unwrap();
    let next = world.scry(&["stat", path], "");
    assert_eq!(code(&next), 0, "{}", err(&next));
    assert!(err(&next).contains("opKilled (file.save) never reached the daemon"), "{}", err(&next));
    let kept = world.client.join("saves").join("opKilled.submitted");
    assert_eq!(platform::read_private(&kept).unwrap(), b"unsent");
    assert_eq!(pending(&world), Vec::<Value>::new());
    assert!(std::fs::read_to_string(&notes).unwrap().starts_with("agent"), "never saved by itself");
}

fn digest(bytes: &[u8]) -> String {
    scryne_protocol::types::Digest::of(bytes).hex()
}

/// `git` in `dir` with a fixed identity and no user configuration.
fn git(dir: &std::path::Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", dir.join(".no-global-config"))
        .env("GIT_AUTHOR_NAME", "Ada")
        .env("GIT_AUTHOR_EMAIL", "ada@example.com")
        .env("GIT_COMMITTER_NAME", "Ada")
        .env("GIT_COMMITTER_EMAIL", "ada@example.com")
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

#[test]
fn git_repos_status_diff_log_worktrees_and_search() {
    let world = World::new();
    let _daemon = serve(&world);
    let secret = world.mint();
    assert_eq!(code(&world.scry(&["login"], &format!("{secret}\n"))), 0);
    let dir = std::fs::canonicalize({
        let dir = world.root.join("work").join("repo");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
    .unwrap();
    let shown = PathBuf::from(dir.to_str().unwrap().trim_start_matches(r"\\?\"));
    git(&dir, &["init", "-q"]);
    std::fs::write(dir.join("notes.md"), "one\nneedle here\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "first"]);
    std::fs::write(dir.join("notes.md"), "two\nneedle here\n").unwrap();
    std::fs::write(dir.join("loose.txt"), "a needle\n").unwrap();
    let work = shown.parent().unwrap().to_str().unwrap().to_string();
    let added = world.scry(&["root", "add", &work], "");
    assert_eq!(code(&added), 0, "{}", err(&added));
    let root_id = fields(&world.scry(&["root", "list"], ""))[0].clone();

    let discovered = world.scry(&["git", "discover", &root_id], "");
    assert_eq!(out(&discovered), "found\t1\n", "{}", err(&discovered));
    let repos = world.scry(&["git", "repos"], "");
    let line = out(&repos);
    let columns: Vec<&str> = line.trim_end().split('\t').collect();
    assert_eq!(&columns[2..], [shown.to_str().unwrap(), "main", "+- --", "0 1 1 0", "none", "local"], "{line}");
    let repository = columns[0];

    let status = world.scry(&["git", "status", repository], "");
    let mut lines: Vec<String> = out(&status).lines().map(str::to_string).collect();
    lines.sort();
    let at = |name: &str| shown.join(name).to_str().unwrap().to_string();
    assert_eq!(lines, [format!("modified\t.U\t{}", at("notes.md")), format!("untracked\t..\t{}", at("loose.txt"))]);
    let diff = world.scry(&["git", "diff", repository, &at("notes.md")], "");
    assert_eq!(code(&diff), 0, "{}", err(&diff));
    assert!(out(&diff).contains("-one\n+two\n needle here\n"), "{}", out(&diff));
    let log = world.scry(&["git", "log", repository, "--range", "HEAD --not --remotes"], "");
    let commit: Vec<String> = fields(&log);
    assert_eq!((commit[2].as_str(), commit[3].as_str()), ("Ada <ada@example.com>", "first"), "{}", err(&log));
    let worktrees = world.scry(&["git", "worktrees", repository], "");
    assert_eq!(fields(&worktrees)[..2], [shown.to_str().unwrap().to_string(), "main".to_string()]);
    let refused = world.scry(&["git", "log", repository, "--range", "--output=x"], "");
    assert_eq!(code(&refused), 1);

    let names = world.scry(&["search", "names", "notes"], "");
    assert_eq!(fields(&names)[1], at("notes.md"), "{}", err(&names));
    let text = world.scry(&["search", "text", "needle"], "");
    assert_eq!(code(&text), 0, "{}", err(&text));
    let mut hits: Vec<String> = out(&text).lines().map(str::to_string).collect();
    hits.sort();
    assert_eq!(hits, [format!("{}:1:3:a needle", at("loose.txt")), format!("{}:2:1:needle here", at("notes.md"))]);
    assert!(err(&text).starts_with("operation\t"), "{}", err(&text));
    let capped = world.scry(&["search", "text", "needle", "--max", "1"], "");
    assert_eq!((code(&capped), out(&capped).lines().count()), (0, 1), "{}", err(&capped));
    assert!(err(&capped).contains("stopped at 1 results"), "{}", err(&capped));
    let bad = world.scry(&["search", "text", "(", "--regex"], "");
    assert_eq!(code(&bad), 1, "{}", err(&bad));
}
