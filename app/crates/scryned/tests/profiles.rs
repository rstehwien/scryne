//! Detected launch profiles: the catalog's agents and shells found on the
//! login `PATH`, listed beside the settings file's profiles. Every daemon
//! here starts in a temporary folder whose settings set `env.PATH` to a
//! temporary `bin` of fixtures (empty executable files) and `env.SHELL`
//! inside it, so no program of the developer's is ever detected.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::Time;
use scryned::credentials::Store;
use scryned::daemon::{self, Running};
use scryned::paths::Paths;
use scryned::server::{self, new_id};
use scryned::settings::to_toml;
use scryned::{ops, platform};
use serde_json::{Value, json};
use tokio::io::DuplexStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

static DIRS: AtomicUsize = AtomicUsize::new(0);

/// How long detection at start, or after a reload, may take: the login
/// shell is captured first.
const DETECTED: Duration = Duration::from_secs(10);

struct Daemon {
    running: Running,
    secret: String,
    paths: Paths,
    /// The fixtures' folder, the only one on the login `PATH`.
    bin: PathBuf,
    dir: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `name` as a fixture is called on this platform.
fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

/// An empty executable file `name` in `bin`.
fn fixture(bin: &Path, name: &str) -> PathBuf {
    let path = bin.join(name);
    std::fs::write(&path, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

/// The settings a daemon here reads: `settings` with `env.PATH` the
/// fixtures' folder and `env.SHELL` a name in it (`login-shell`, which is
/// not there, unless `settings` names another), as TOML.
fn settings_text(bin: &Path, settings: &Value) -> String {
    let mut settings = settings.clone();
    let env = settings.as_object_mut().unwrap().entry("env").or_insert(json!({}));
    env["PATH"] = json!(bin.display().to_string());
    let shell = env.get("SHELL").and_then(Value::as_str).unwrap_or("login-shell").to_string();
    env["SHELL"] = json!(bin.join(shell).display().to_string());
    to_toml(&settings)
}

/// A daemon started from `settings` with the fixtures `programs` in its
/// `bin`.
async fn start(programs: &[&str], settings: &Value) -> Daemon {
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("scryned-profiles-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for program in programs {
        fixture(&bin, program);
    }
    let state = dir.join("state");
    let paths = Paths {
        settings: dir.join("config").join("settings.toml"),
        runtime: state.join("run"),
        state,
        test_trash: None,
        test_version: None,
        test_program_version: None,
        test_opener: None,
        test_no_desktop: false,
        test_hide_tools: Vec::new(),
        test_reads: None,
    };
    std::fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
    std::fs::write(&paths.settings, settings_text(&bin, settings)).unwrap();
    platform::private_dir(&paths.state).unwrap();
    let mut store = Store::open(&paths.state, 64).unwrap();
    let now = Time::from_unix_millis(ops::system_clock()());
    let secret = store.issue(new_id(), "test", CredentialSource::Cli, now, server::random32()).unwrap();
    let running = daemon::start_from_file(&paths, ops::system_clock()).await.unwrap();
    Daemon { running, secret, paths, bin, dir }
}

type Ws = WebSocketStream<DuplexStream>;

struct Client {
    ws: Ws,
    events: Vec<Value>,
    next_id: u32,
}

async fn connect(daemon: &Daemon) -> Client {
    let (client, server_side) = tokio::io::duplex(1 << 20);
    let shared = Arc::clone(&daemon.running.shared);
    tokio::spawn(server::upgrade(shared, server_side, Some("127.0.0.1:40000".parse().unwrap())));
    let mut request = "ws://localhost/rpc".into_client_request().unwrap();
    request.headers_mut().insert("sec-websocket-protocol", "scryne.rpc".parse().unwrap());
    let (ws, _) = tokio_tungstenite::client_async(request, client).await.unwrap();
    let mut client = Client { ws, events: Vec::new(), next_id: 0 };
    let workspace = daemon.running.shared.workspace_id.clone();
    let init = client
        .call(
            "connection.initialize",
            json!({"version":{"major":0,"minor":4},"workspaceId":workspace,"client":{"installationId":"i1",
                "instanceId":"r1","name":"test","version":"0","kind":"cli","profile":"light"},
                "auth":{"kind":"token","secret":daemon.secret}}),
        )
        .await;
    assert!(init.get("result").is_some(), "{init}");
    client
}

impl Client {
    async fn next(&mut self) -> Value {
        loop {
            match self.ws.next().await {
                Some(Ok(Message::Text(text))) => return serde_json::from_str(text.as_str()).unwrap(),
                Some(Ok(Message::Close(frame))) => panic!("closed: {frame:?}"),
                Some(Ok(_)) => {}
                other => panic!("transport ended: {other:?}"),
            }
        }
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = format!("q{}", self.next_id);
        let request = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        self.ws.send(Message::Text(request.to_string().into())).await.unwrap();
        loop {
            let message = self.next().await;
            if message.get("method").is_some() {
                self.events.push(message);
            } else {
                assert_eq!(message["id"], id.as_str(), "{message}");
                return message;
            }
        }
    }

    async fn result(&mut self, method: &str, params: Value) -> Value {
        let reply = self.call(method, params).await;
        reply.get("result").cloned().unwrap_or_else(|| panic!("{method}: {reply}"))
    }

    /// The listed profile rows, in order.
    async fn profiles(&mut self) -> Vec<Value> {
        self.result("profile.list", json!({})).await["items"].as_array().unwrap().clone()
    }

    async fn ids(&mut self) -> Vec<String> {
        self.profiles().await.iter().map(|row| row["id"].as_str().unwrap().to_string()).collect()
    }

    /// The listed IDs once they are `expected`, which they must become
    /// within [`DETECTED`].
    async fn until_listed(&mut self, expected: &[&str]) {
        let by = tokio::time::Instant::now() + DETECTED;
        loop {
            let ids = self.ids().await;
            if ids == expected {
                return;
            }
            assert!(tokio::time::Instant::now() < by, "listed {ids:?}, never {expected:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// `profile.detect`'s `(added, removed)`.
    async fn detect(&mut self) -> (Value, Value) {
        let detected = self.result("profile.detect", json!({})).await;
        (detected["added"].clone(), detected["removed"].clone())
    }
}

/// The row of `id` among `rows`.
fn row<'a>(rows: &'a [Value], id: &str) -> &'a Value {
    rows.iter().find(|row| row["id"] == id).unwrap_or_else(|| panic!("no {id}: {rows:?}"))
}

#[tokio::test]
async fn detection_is_by_command_and_cursor_cli_needs_both_commands() {
    let daemon = start(&[&exe("claude"), &exe("agent"), &exe("not-an-agent")], &json!({})).await;
    let mut client = connect(&daemon).await;
    client.until_listed(&["claude"]).await;
    let rows = client.profiles().await;
    let claude = &row(&rows, "claude")["value"];
    assert_eq!(
        (&claude["origin"], &claude["kind"], &claude["agent"]),
        (&json!("detected"), &json!("agent"), &json!(true))
    );
    assert_eq!(claude["path"], json!(daemon.bin.join(exe("claude")).display().to_string()));
    assert_eq!(claude["command"], "claude --session-id {agent_session}", "typed by its command, as the catalog gives");
    assert_eq!(claude["resume"], "claude --resume {agent_session}");

    fixture(&daemon.bin, &exe("cursor-agent"));
    assert_eq!(client.detect().await, (json!(["agent"]), json!([])), "with cursor-agent, Cursor CLI's agent is found");
    let rows = client.profiles().await;
    assert_eq!(row(&rows, "agent")["value"]["name"], "Cursor CLI");
}

#[tokio::test]
async fn a_settings_profile_is_listed_while_its_program_is_missing() {
    let settings = json!({"profiles": {"deploy": {"name": "Deploy", "kind": "command", "command": "make deploy"},
        "aider": {"name": "Aider here", "kind": "agent", "command": "aider", "agent": true}}});
    let daemon = start(&[&exe("codex")], &settings).await;
    let mut client = connect(&daemon).await;
    client.until_listed(&["deploy", "aider", "codex"]).await;
    let rows = client.profiles().await;
    let aider = &row(&rows, "aider")["value"];
    assert_eq!((&aider["origin"], &aider["path"]), (&json!("settings"), &Value::Null), "aider is not installed");
    assert_eq!(row(&rows, "codex")["value"]["origin"], "detected", "settings first, then detected");
}

#[tokio::test]
async fn an_override_replaces_a_catalog_entry_whole() {
    let settings =
        json!({"profiles": {"claude": {"name": "My Claude", "kind": "program", "program": ["/opt/claude"]}}});
    let daemon = start(&[&exe("claude"), &exe("codex")], &settings).await;
    let mut client = connect(&daemon).await;
    client.until_listed(&["claude", "codex"]).await;
    let rows = client.profiles().await;
    let claude = &row(&rows, "claude")["value"];
    assert_eq!(claude["origin"], "settings");
    assert_eq!(claude["name"], "My Claude");
    for field in ["command", "path", "icon", "resumeLatest"] {
        assert_eq!(claude[field], Value::Null, "{field} is not merged from the catalog: {claude}");
    }
    assert_eq!(claude["agent"], false, "not merged either");
}

#[tokio::test]
async fn an_excluded_id_is_not_listed_and_detection_can_be_turned_off() {
    let settings = json!({"profileDetection": {"exclude": ["codex"]}});
    let daemon = start(&[&exe("claude"), &exe("codex")], &settings).await;
    let mut client = connect(&daemon).await;
    client.until_listed(&["claude"]).await;
    assert_eq!(client.detect().await, (json!([]), json!([])), "codex stays excluded");

    // A reload turns detection off: the detected rows go.
    let off = json!({"profileDetection": {"enabled": false}, "profiles": {"zsh": {"name": "Zsh", "kind": "shell"}}});
    std::fs::write(&daemon.paths.settings, settings_text(&daemon.bin, &off)).unwrap();
    client.until_listed(&["zsh"]).await;
    assert_eq!(client.detect().await, (json!([]), json!([])));
    assert_eq!(client.ids().await, ["zsh"]);
}

#[tokio::test]
async fn profile_detect_reports_programs_added_and_removed() {
    let daemon = start(&[&exe("claude")], &json!({})).await;
    let mut client = connect(&daemon).await;
    client.until_listed(&["claude"]).await;
    let before = row(&client.profiles().await, "claude")["revision"].clone();
    assert_eq!(client.detect().await, (json!([]), json!([])), "nothing changed");
    assert_eq!(row(&client.profiles().await, "claude")["revision"], before, "an unchanged row keeps its revision");

    fixture(&daemon.bin, &exe("codex"));
    assert_eq!(client.detect().await, (json!(["codex"]), json!([])));
    assert_eq!(client.ids().await, ["claude", "codex"]);
    std::fs::remove_file(daemon.bin.join(exe("claude"))).unwrap();
    assert_eq!(client.detect().await, (json!([]), json!(["claude"])));
    assert_eq!(client.ids().await, ["codex"]);
}

#[tokio::test]
async fn the_login_shell_is_listed_as_shell_and_the_settings_file_is_unchanged() {
    // The login shell: `$SHELL` on Unix, PowerShell on Windows. The catalog
    // shell it is listed once, as `shell`.
    let (login, other) = if cfg!(windows) { ("pwsh.exe", "cmd.exe") } else { ("bash", "zsh") };
    let daemon = start(&[login, other], &json!({"env": {"SHELL": login}})).await;
    let shell = daemon.bin.join(login);
    let text = std::fs::read_to_string(&daemon.paths.settings).unwrap();
    let mut client = connect(&daemon).await;
    let other_id = other.trim_end_matches(".exe");
    client.until_listed(&["shell", other_id]).await;
    let rows = client.profiles().await;
    let value = &row(&rows, "shell")["value"];
    assert_eq!((&value["kind"], &value["origin"]), (&json!("shell"), &json!("detected")));
    assert_eq!(value["path"], json!(shell.display().to_string()));
    assert_eq!(value["shell"], value["path"], "the shell launched is the one found");

    assert_eq!(client.detect().await, (json!([]), json!([])));
    assert_eq!(std::fs::read_to_string(&daemon.paths.settings).unwrap(), text, "detection never writes settings");
    let config: Vec<_> = std::fs::read_dir(daemon.paths.settings.parent().unwrap()).unwrap().collect();
    assert_eq!(config.len(), 1, "nothing beside it either");
}

/// On Windows a name is found through `PATHEXT`: a `.cmd` shim, as npm
/// installs, or an `.exe`.
#[cfg(windows)]
#[tokio::test]
async fn windows_finds_cmd_and_exe_fixtures_through_pathext() {
    let daemon = start(&["codex.cmd", "claude.exe", "aider"], &json!({})).await;
    let mut client = connect(&daemon).await;
    client.until_listed(&["claude", "codex"]).await;
    let rows = client.profiles().await;
    assert_eq!(row(&rows, "codex")["value"]["path"], json!(daemon.bin.join("codex.cmd").display().to_string()));
    assert_eq!(row(&rows, "claude")["value"]["path"], json!(daemon.bin.join("claude.exe").display().to_string()));
}
