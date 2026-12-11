//! `scryned service` (spec 022, Starting the daemon 1; Acceptance 2): the
//! systemd user unit and the launchd agent, written under a temporary home
//! with their commands answered by a script, and `scryned serve`'s own
//! status when another daemon serves.
//!
//! No test here touches the developer's services: the definitions are
//! written under a temporary home, the commands go to a script, to the
//! recorder seam `SCRYNED_TEST_SERVICE`, or to fake `systemctl`,
//! `launchctl` and `loginctl` on a `PATH` of their own. The real service is
//! installed only by `the_real_service_serves_until_it_is_uninstalled`,
//! when `SCRYNE_TEST_REAL_SERVICE=1` (CI sets it on its runners), under a
//! test name and temporary daemon directories.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use scryned::paths::Paths;
use scryned::service::{Kind, Manager, Ran, Runner, Service};
use scryned::settings::Settings;
use scryned::{daemon, ops};

const SCRYNED: &str = env!("CARGO_BIN_EXE_scryned");
const UID: u32 = 1000;

/// A test's own directory, empty.
fn temp(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("scryned-service-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

/// The service programs, scripted: each command is kept, and the queries
/// answer as the fields say.
#[derive(Default)]
struct Script {
    commands: RefCell<Vec<String>>,
    linger: bool,
    /// `launchctl print` finds the agent.
    loaded: bool,
    /// What `systemctl --user is-active` prints.
    active: &'static str,
}

impl Script {
    fn commands(&self) -> Vec<String> {
        self.commands.borrow().clone()
    }
}

impl Runner for Script {
    fn run(&self, kind: Kind, program: &str, args: &[&str]) -> io::Result<Ran> {
        let line: Vec<&str> = std::iter::once(program).chain(args.iter().copied()).collect();
        self.commands.borrow_mut().push(line.join(" "));
        let answer = |success: bool, stdout: &str| -> io::Result<Ran> {
            Ok(Ran { success, stdout: stdout.into(), stderr: String::new() })
        };
        match (program, args.first().copied(), args.get(1).copied()) {
            ("loginctl", Some("show-user"), _) => answer(true, if self.linger { "yes\n" } else { "no\n" }),
            ("launchctl", Some("print"), _) if self.loaded => answer(true, "gui/1000/x = {\n\tstate = running\n}\n"),
            ("launchctl", Some("print"), _) => answer(false, ""),
            ("systemctl", Some("--user"), Some("is-active")) => {
                answer(self.active == "active", &format!("{}\n", self.active))
            }
            _ => {
                assert_eq!(kind, Kind::Change, "{program} {args:?} is a change");
                answer(true, "")
            }
        }
    }
}

/// The paths of a daemon whose directories are under `root`.
fn paths(root: &Path) -> Paths {
    let state = root.join("state");
    Paths {
        settings: root.join("settings.toml"),
        runtime: state.join("run"),
        state,
        test_trash: None,
        test_version: None,
        test_program_version: None,
        test_opener: None,
        test_no_desktop: false,
    }
}

/// A service under `root/home`, its daemon's state in `root/state`, with no
/// directory variable set.
fn service<'a>(
    manager: Manager,
    root: &Path,
    runner: &'a dyn Runner,
    answering: &'a dyn Fn() -> Option<String>,
) -> Service<'a> {
    Service {
        manager,
        name: manager.default_name().to_string(),
        home: root.join("home"),
        config_home: root.join("home").join(".config"),
        uid: UID,
        exe: PathBuf::from("/opt/scryne/bin/scryned"),
        variables: Vec::new(),
        state: root.join("state"),
        runner,
        answering,
    }
}

/// No daemon answers.
const NOBODY: fn() -> Option<String> = || None;

/// A daemon answers.
const SOMEONE: fn() -> Option<String> = || Some("wss://127.0.0.1:7501/rpc".to_string());

fn unit_text(environment: &str) -> String {
    format!(
        "# Written by `scryned service install`; `scryned service uninstall` removes it.
[Unit]
Description=scryned, the Scryne daemon

[Service]
ExecStart=/opt/scryne/bin/scryned serve
Environment=SCRYNED_SERVICE=scryned
{environment}WorkingDirectory=~
Restart=on-failure

[Install]
WantedBy=default.target
"
    )
}

fn plist_text(root: &Path, environment: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by `scryned service install`; `scryned service uninstall` removes it. -->
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.scryne.scryned</string>
  <key>ProgramArguments</key>
  <array>
    <string>/opt/scryne/bin/scryned</string>
    <string>serve</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>SCRYNED_SERVICE</key>
    <string>com.scryne.scryned</string>
{environment}  </dict>
  <key>WorkingDirectory</key>
  <string>{home}</string>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
        home = root.join("home").display(),
        log = root.join("state").join("scryned.log").display(),
    )
}

#[test]
fn systemd_install_writes_the_unit_enables_and_starts_it() {
    let root = temp("systemd-install");
    let script = Script::default();
    let service = service(Manager::Systemd, &root, &script, &NOBODY);
    let lines = service.install().unwrap();
    let unit = service.definition();
    assert_eq!(unit, root.join("home/.config/systemd/user/scryned.service"));
    assert_eq!(std::fs::read_to_string(&unit).unwrap(), unit_text(""));
    assert_eq!(
        script.commands(),
        [
            "systemctl --user daemon-reload",
            "systemctl --user enable scryned.service",
            "systemctl --user start scryned.service",
            &format!("loginctl show-user {UID} -p Linger --value"),
        ]
    );
    assert_eq!(lines[0], format!("wrote {}", unit.display()));
    assert!(lines.contains(&"started scryned.service".to_string()), "{lines:?}");
    std::fs::remove_dir_all(&root).unwrap();
}

/// With linger off `install` suggests `loginctl enable-linger` and never
/// runs it; with linger on it says nothing of it.
#[test]
fn the_linger_suggestion_appears_only_with_linger_off() {
    for linger in [false, true] {
        let root = temp(&format!("linger-{linger}"));
        let script = Script { linger, ..Script::default() };
        let lines = service(Manager::Systemd, &root, &script, &NOBODY).install().unwrap();
        let suggested = lines.iter().any(|line| line.contains("`loginctl enable-linger`"));
        assert_eq!(suggested, !linger, "linger {linger}: {lines:?}");
        assert_eq!(lines.iter().any(|line| line.contains("does not run it")), !linger, "{lines:?}");
        assert!(!script.commands().iter().any(|command| command.contains("enable-linger")), "never run");
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn launchd_install_writes_the_agent_and_bootstraps_it() {
    let root = temp("launchd-install");
    let script = Script::default();
    let service = service(Manager::Launchd, &root, &script, &NOBODY);
    let lines = service.install().unwrap();
    let plist = service.definition();
    assert_eq!(plist, root.join("home/Library/LaunchAgents/com.scryne.scryned.plist"));
    assert_eq!(std::fs::read_to_string(&plist).unwrap(), plist_text(&root, ""));
    assert!(root.join("state").is_dir(), "the log's directory exists before launchd opens the log");
    assert_eq!(
        script.commands(),
        [
            format!("launchctl print gui/{UID}/com.scryne.scryned"),
            format!("launchctl bootstrap gui/{UID} {}", plist.display()),
        ]
    );
    assert!(lines[1].starts_with("loaded com.scryne.scryned: launchd starts scryned now"), "{lines:?}");

    // Installed again while loaded and stopped: unloaded, then loaded anew.
    let script = Script { loaded: true, ..Script::default() };
    let service = self::service(Manager::Launchd, &root, &script, &NOBODY);
    service.install().unwrap();
    assert_eq!(
        script.commands(),
        [
            format!("launchctl print gui/{UID}/com.scryne.scryned"),
            format!("launchctl bootout gui/{UID}/com.scryne.scryned"),
            format!("launchctl bootstrap gui/{UID} {}", plist.display()),
        ]
    );
    std::fs::remove_dir_all(&root).unwrap();
}

/// A daemon that already answers keeps running: the service is set up for
/// the next login and nothing starts now (questions 03, 6).
#[test]
fn install_starts_nothing_when_a_daemon_answers() {
    for manager in [Manager::Systemd, Manager::Launchd] {
        let root = temp(&format!("answering-{manager:?}"));
        let script = Script { linger: true, ..Script::default() };
        let service = service(manager, &root, &script, &SOMEONE);
        let lines = service.install().unwrap();
        assert!(service.definition().is_file());
        let said = format!(
            "a scryned already answers at wss://127.0.0.1:7501/rpc, so {} starts at the next login instead of now",
            service.unit_name()
        );
        assert!(lines.contains(&said), "{manager:?}: {lines:?}");
        let commands = script.commands();
        let started = commands.iter().any(|command| command.contains(" start ") || command.contains("bootstrap"));
        assert!(!started, "{manager:?}: {commands:?}");
        if manager == Manager::Systemd {
            assert!(commands.contains(&"systemctl --user enable scryned.service".to_string()), "{commands:?}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn uninstall_stops_the_service_and_removes_its_definition() {
    let root = temp("uninstall");

    let script = Script::default();
    let systemd = service(Manager::Systemd, &root, &script, &NOBODY);
    systemd.install().unwrap();
    let script = Script::default();
    let systemd = service(Manager::Systemd, &root, &script, &NOBODY);
    let lines = systemd.uninstall().unwrap();
    assert!(!systemd.definition().exists());
    assert_eq!(script.commands(), ["systemctl --user disable --now scryned.service", "systemctl --user daemon-reload"]);
    assert_eq!(
        lines,
        ["stopped and disabled scryned.service".to_string(), format!("removed {}", systemd.definition().display())]
    );
    assert_eq!(systemd.uninstall().unwrap(), ["scryned.service is not installed"]);

    let script = Script::default();
    let launchd = service(Manager::Launchd, &root, &script, &NOBODY);
    launchd.install().unwrap();
    let script = Script { loaded: true, ..Script::default() };
    let launchd = service(Manager::Launchd, &root, &script, &NOBODY);
    let lines = launchd.uninstall().unwrap();
    assert!(!launchd.definition().exists());
    assert_eq!(
        script.commands(),
        [
            format!("launchctl print gui/{UID}/com.scryne.scryned"),
            format!("launchctl bootout gui/{UID}/com.scryne.scryned")
        ]
    );
    assert_eq!(lines[0], "stopped and unloaded com.scryne.scryned");
    let script = Script::default();
    let launchd = service(Manager::Launchd, &root, &script, &NOBODY);
    assert_eq!(launchd.uninstall().unwrap(), ["com.scryne.scryned is not installed"]);
    std::fs::remove_dir_all(&root).unwrap();
}

/// `status` tells an installed service, a running daemon, and neither
/// apart.
#[test]
fn status_reports_installed_running_and_neither() {
    let root = temp("status");

    let script = Script { active: "inactive", ..Script::default() };
    let systemd = service(Manager::Systemd, &root, &script, &NOBODY);
    assert_eq!(systemd.status().unwrap(), ["scryned.service: not installed", "daemon: not running"]);
    systemd.install().unwrap();
    let installed = format!("scryned.service: installed at {}", systemd.definition().display());
    assert_eq!(systemd.status().unwrap(), [installed.as_str(), "systemd: inactive", "daemon: not running"]);
    let script = Script { active: "active", ..Script::default() };
    let systemd = service(Manager::Systemd, &root, &script, &SOMEONE);
    assert_eq!(
        systemd.status().unwrap(),
        [installed.as_str(), "systemd: active", "daemon: running at wss://127.0.0.1:7501/rpc"]
    );

    let script = Script::default();
    let launchd = service(Manager::Launchd, &root, &script, &NOBODY);
    assert_eq!(launchd.status().unwrap(), ["com.scryne.scryned: not installed", "daemon: not running"]);
    launchd.install().unwrap();
    let installed = format!("com.scryne.scryned: installed at {}", launchd.definition().display());
    assert_eq!(launchd.status().unwrap(), [installed.as_str(), "launchd: not loaded", "daemon: not running"]);
    let script = Script { loaded: true, ..Script::default() };
    let launchd = service(Manager::Launchd, &root, &script, &SOMEONE);
    assert_eq!(
        launchd.status().unwrap(),
        [installed.as_str(), "launchd: running", "daemon: running at wss://127.0.0.1:7501/rpc"]
    );
    std::fs::remove_dir_all(&root).unwrap();
}

/// A definition carries the `SCRYNED_*` directories set at install, and
/// only those; `SCRYNED_TEST_SERVICE_NAME` names it.
#[test]
fn definitions_carry_the_directories_set_at_install() {
    let root = temp("variables");
    let home = root.join("home");
    let state = root.join("state");
    let config = root.join("conf").join("settings.toml");
    let mut vars: HashMap<&str, OsString> = HashMap::new();
    vars.insert("HOME", home.clone().into());
    vars.insert("APPDATA", root.join("appdata").into());
    vars.insert("LOCALAPPDATA", root.join("localappdata").into());
    vars.insert("SCRYNED_STATE_DIR", state.clone().into());
    vars.insert("SCRYNED_CONFIG", config.clone().into());
    vars.insert("SCRYNED_RUNTIME_DIR", "".into());
    vars.insert("XDG_CONFIG_HOME", root.join("xdg").into());
    let env = |name: &str| vars.get(name).cloned();
    let paths = Paths::resolve(&env).unwrap();
    let script = Script::default();
    let exe = PathBuf::from("/opt/scryne/bin/scryned");

    let systemd = Service::from_env(Manager::Systemd, &env, &paths, exe.clone(), UID, &script, &NOBODY).unwrap();
    assert_eq!(systemd.definition(), root.join("xdg/systemd/user/scryned.service"), "XDG_CONFIG_HOME");
    let environment =
        format!("Environment=SCRYNED_STATE_DIR={}\nEnvironment=SCRYNED_CONFIG={}\n", state.display(), config.display());
    assert_eq!(systemd.text().unwrap(), unit_text(&environment), "the runtime directory, empty, is not carried");

    let launchd = Service::from_env(Manager::Launchd, &env, &paths, exe.clone(), UID, &script, &NOBODY).unwrap();
    assert_eq!(launchd.definition(), home.join("Library/LaunchAgents/com.scryne.scryned.plist"));
    let environment = format!(
        "    <key>SCRYNED_STATE_DIR</key>\n    <string>{}</string>\n    <key>SCRYNED_CONFIG</key>\n    <string>{}</string>\n",
        state.display(),
        config.display()
    );
    assert_eq!(launchd.text().unwrap(), plist_text(&root, &environment));

    vars.insert("SCRYNED_TEST_SERVICE_NAME", "scryned-test".into());
    vars.remove("XDG_CONFIG_HOME");
    let env = |name: &str| vars.get(name).cloned();
    let named = Service::from_env(Manager::Systemd, &env, &paths, exe.clone(), UID, &script, &NOBODY).unwrap();
    assert_eq!(named.definition(), home.join(".config/systemd/user/scryned-test.service"), "HOME/.config");
    assert!(named.text().unwrap().contains("Environment=SCRYNED_SERVICE=scryned-test\n"));
    let named = Service::from_env(Manager::Launchd, &env, &paths, exe.clone(), UID, &script, &NOBODY).unwrap();
    assert_eq!(named.unit_name(), "scryned-test");
    vars.insert("SCRYNED_TEST_SERVICE_NAME", "../x".into());
    let env = |name: &str| vars.get(name).cloned();
    assert!(Service::from_env(Manager::Systemd, &env, &paths, exe, UID, &script, &NOBODY).is_err());
    std::fs::remove_dir_all(&root).unwrap();
}

/// Paths with spaces, quotes and `%` reach systemd and launchd intact.
#[test]
fn definitions_quote_and_escape_paths() {
    let root = temp("quoting");
    let script = Script::default();
    let mut systemd = service(Manager::Systemd, &root, &script, &NOBODY);
    systemd.exe = PathBuf::from("/opt/my apps/100%/scryned");
    systemd.variables = vec![("SCRYNED_STATE_DIR", PathBuf::from("/s/a \"b\""))];
    let unit = systemd.text().unwrap();
    assert!(unit.contains("ExecStart=\"/opt/my apps/100%%/scryned\" serve\n"), "{unit}");
    assert!(unit.contains("Environment=\"SCRYNED_STATE_DIR=/s/a \\\"b\\\"\"\n"), "{unit}");
    systemd.exe = PathBuf::from("/opt/a\nb/scryned");
    assert!(systemd.text().is_err(), "no unit line holds a newline");

    let mut launchd = service(Manager::Launchd, &root, &script, &NOBODY);
    launchd.exe = PathBuf::from("/opt/R&D <1>/scryned");
    let plist = launchd.text().unwrap();
    assert!(plist.contains("<string>/opt/R&amp;D &lt;1&gt;/scryned</string>"), "{plist}");
    std::fs::remove_dir_all(&root).unwrap();
}

/// Runs `command` to its end, killed after `limit`.
fn output_within(mut command: Command, limit: Duration) -> Output {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let deadline = Instant::now() + limit;
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

/// `scryned` under `root` alone: its home, configuration, daemon
/// directories and `PATH` all temporary, nothing else from this process's
/// environment.
#[cfg(unix)]
fn sandboxed(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(SCRYNED);
    command
        .args(args)
        .env_clear()
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("home/.config"))
        .env("PATH", root.join("bin"))
        .env("SCRYNED_STATE_DIR", root.join("state"))
        .env("SCRYNED_CONFIG", root.join("settings.toml"));
    command
}

/// Fake `systemctl`, `launchctl` and `loginctl` in `root/bin`, each
/// appending its name and arguments to `root/ran.log`. Linger is on, the
/// unit is active, and the agent is not loaded.
#[cfg(unix)]
fn fake_programs(root: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let log = root.join("ran.log");
    for program in ["systemctl", "launchctl", "loginctl"] {
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"{program} $*\" >> '{}'\ncase \"$*\" in\n  show-user*) echo yes ;;\n  '--user is-active'*) echo active ;;\n  print*) exit 113 ;;\nesac\nexit 0\n",
            log.display()
        );
        let path = bin.join(program);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    log
}

/// The binary, with `SCRYNED_TEST_SERVICE`, writes under its temporary
/// home and records the commands it would run; the fake programs on its
/// `PATH` never run.
#[cfg(unix)]
#[test]
fn the_binary_records_its_service_commands_through_the_seam() {
    let Some(manager) = Manager::native() else { return };
    let root = temp("seam");
    let ran = fake_programs(&root);
    let record = root.join("service.jsonl");
    let run = |action: &str| {
        let mut command = sandboxed(&root, &["service", action]);
        command.env("SCRYNED_TEST_SERVICE", &record);
        let output = output_within(command, Duration::from_secs(30));
        assert!(output.status.success(), "{action}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let installed = run("install");
    let definition = match manager {
        Manager::Systemd => root.join("home/.config/systemd/user/scryned.service"),
        Manager::Launchd => root.join("home/Library/LaunchAgents/com.scryne.scryned.plist"),
    };
    assert!(installed.starts_with(&format!("wrote {}\n", definition.display())), "{installed}");
    let text = std::fs::read_to_string(&definition).unwrap();
    assert!(text.contains(SCRYNED), "the definition runs this scryned: {text}");
    assert!(text.contains(&root.join("state").display().to_string()), "{text}");
    let status = run("status");
    assert!(status.contains(" installed at ") && status.contains("daemon: not running"), "{status}");
    run("uninstall");
    assert!(!definition.exists());
    let recorded: Vec<Vec<String>> =
        std::fs::read_to_string(&record).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    let recorded: Vec<String> = recorded.iter().map(|line| line.join(" ")).collect();
    let uid = scryned::service::current_uid();
    let expected = match manager {
        Manager::Systemd => vec![
            "systemctl --user daemon-reload".to_string(),
            "systemctl --user enable scryned.service".to_string(),
            "systemctl --user start scryned.service".to_string(),
            format!("loginctl show-user {uid} -p Linger --value"),
            "systemctl --user is-active scryned.service".to_string(),
            "systemctl --user disable --now scryned.service".to_string(),
            "systemctl --user daemon-reload".to_string(),
        ],
        Manager::Launchd => vec![
            format!("launchctl print gui/{uid}/com.scryne.scryned"),
            format!("launchctl bootstrap gui/{uid} {}", definition.display()),
            format!("launchctl print gui/{uid}/com.scryne.scryned"),
            format!("launchctl print gui/{uid}/com.scryne.scryned"),
        ],
    };
    assert_eq!(recorded, expected);
    assert!(installed.contains("`loginctl enable-linger`") == (manager == Manager::Systemd), "{installed}");
    assert!(!ran.exists(), "nothing ran: {:?}", std::fs::read_to_string(&ran));
    std::fs::remove_dir_all(&root).unwrap();
}

/// Without the seam the binary runs the service programs it finds on its
/// `PATH`: here fakes that record their arguments.
#[cfg(unix)]
#[test]
fn the_binary_runs_the_service_programs_on_its_path() {
    let Some(manager) = Manager::native() else { return };
    let root = temp("programs");
    let ran = fake_programs(&root);
    let run = |action: &str| {
        let output = output_within(sandboxed(&root, &["service", action]), Duration::from_secs(30));
        assert!(output.status.success(), "{action}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let installed = run("install");
    assert!(!installed.contains("enable-linger"), "the fake loginctl says linger is on: {installed}");
    let status = run("status");
    run("uninstall");
    let uid = scryned::service::current_uid();
    let (expected, state) = match manager {
        Manager::Systemd => (
            vec![
                "systemctl --user daemon-reload".to_string(),
                "systemctl --user enable scryned.service".to_string(),
                "systemctl --user start scryned.service".to_string(),
                format!("loginctl show-user {uid} -p Linger --value"),
                "systemctl --user is-active scryned.service".to_string(),
                "systemctl --user disable --now scryned.service".to_string(),
                "systemctl --user daemon-reload".to_string(),
            ],
            "systemd: active",
        ),
        Manager::Launchd => {
            let plist = root.join("home/Library/LaunchAgents/com.scryne.scryned.plist");
            (
                vec![
                    format!("launchctl print gui/{uid}/com.scryne.scryned"),
                    format!("launchctl bootstrap gui/{uid} {}", plist.display()),
                    format!("launchctl print gui/{uid}/com.scryne.scryned"),
                    format!("launchctl print gui/{uid}/com.scryne.scryned"),
                ],
                "launchd: not loaded",
            )
        }
    };
    assert!(status.contains(state), "{status}");
    let ran: Vec<String> = std::fs::read_to_string(&ran).unwrap().lines().map(str::to_string).collect();
    assert_eq!(ran, expected);
    std::fs::remove_dir_all(&root).unwrap();
}

/// `scryned serve` exits with its own status when another daemon serves
/// the workspace, and successfully under a service manager, which then
/// does not restart it.
#[tokio::test]
async fn serve_exits_with_its_own_status_when_another_daemon_serves() {
    let root = temp("another");
    let paths = paths(&root);
    let settings = Settings::parse("profileDetection.enabled = false\n\n[[listeners]]\naddress = \"127.0.0.1:0\"\n");
    let running = daemon::start(&paths, settings.unwrap(), ops::system_clock()).await.unwrap();
    let serve = |service: Option<&str>| {
        let mut command = Command::new(SCRYNED);
        command
            .arg("serve")
            .env("SCRYNED_STATE_DIR", &paths.state)
            .env("SCRYNED_CONFIG", &paths.settings)
            .env("SCRYNED_RUNTIME_DIR", &paths.runtime)
            .env_remove("SCRYNED_SERVICE");
        if let Some(name) = service {
            command.env("SCRYNED_SERVICE", name);
        }
        output_within(command, Duration::from_secs(30))
    };
    let alone = serve(None);
    let stderr = String::from_utf8_lossy(&alone.stderr);
    assert_eq!(alone.status.code(), Some(i32::from(scryned::cli::ANOTHER_SERVES)), "{stderr}");
    assert!(stderr.contains("another scryned already serves this workspace"), "{stderr}");
    let managed = serve(Some("scryned"));
    let stderr = String::from_utf8_lossy(&managed.stderr);
    assert_eq!(managed.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("the service scryned leaves it be"), "{stderr}");
    drop(running);
    std::fs::remove_dir_all(&root).unwrap();
}

/// Uninstalls the real test's service however the test ends.
#[cfg(any(target_os = "linux", target_os = "macos"))]
struct Uninstall<'a>(&'a dyn Fn(&str) -> (bool, String));

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl Drop for Uninstall<'_> {
    fn drop(&mut self) {
        let _ = (self.0)("uninstall");
    }
}

/// A CI step's shell may lack the user manager's runtime directory, which
/// `systemctl --user` needs; it is `/run/user/<uid>`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn with_runtime_dir(command: &mut Command, uid: u32) {
    let runtime = PathBuf::from(format!("/run/user/{uid}"));
    if cfg!(target_os = "linux") && std::env::var_os("XDG_RUNTIME_DIR").is_none() && runtime.is_dir() {
        command.env("XDG_RUNTIME_DIR", runtime);
    }
}

/// The real service, only where CI sets `SCRYNE_TEST_REAL_SERVICE=1`: a
/// unit or agent under a test name, with temporary daemon directories,
/// serves a daemon that answers; uninstalled, it and its daemon are gone.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn the_real_service_serves_until_it_is_uninstalled() {
    if std::env::var_os("SCRYNE_TEST_REAL_SERVICE").is_none_or(|value| value != "1") {
        return;
    }
    let root = temp("real");
    let paths = paths(&root);
    std::fs::write(&paths.settings, "profileDetection.enabled = false\n\n[[listeners]]\naddress = \"127.0.0.1:0\"\n")
        .unwrap();
    let name = format!("scryned-test-{}", std::process::id());
    let uid = scryned::service::current_uid();
    let scryned = |action: &str| {
        let mut command = Command::new(SCRYNED);
        command
            .args(["service", action])
            .env("SCRYNED_STATE_DIR", &paths.state)
            .env("SCRYNED_CONFIG", &paths.settings)
            .env("SCRYNED_RUNTIME_DIR", &paths.runtime)
            .env("SCRYNED_TEST_SERVICE_NAME", &name)
            .env_remove("SCRYNED_TEST_SERVICE");
        with_runtime_dir(&mut command, uid);
        let output = output_within(command, Duration::from_secs(60));
        let said = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        (output.status.success(), said)
    };
    let until = |limit: Duration, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + limit;
        while !done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        done()
    };

    let (installed, said) = scryned("install");
    let guard = Uninstall(&scryned);
    assert!(installed, "install: {said}");
    assert!(said.contains("wrote "), "{said}");
    assert!(until(Duration::from_secs(30), &|| daemon::answering(&paths).is_some()), "the daemon answers: {said}");
    let (_, status) = scryned("status");
    assert!(status.contains(" installed at ") && status.contains("daemon: running at wss://"), "{status}");

    let (uninstalled, said) = scryned("uninstall");
    assert!(uninstalled, "uninstall: {said}");
    drop(guard);
    let definition = if cfg!(target_os = "linux") {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| std::env::home_dir().unwrap().join(".config"));
        config.join(format!("systemd/user/{name}.service"))
    } else {
        std::env::home_dir().unwrap().join(format!("Library/LaunchAgents/{name}.plist"))
    };
    assert!(!definition.exists(), "{} is removed", definition.display());
    assert!(until(Duration::from_secs(30), &|| daemon::answering(&paths).is_none()), "the daemon is gone");
    let (_, status) = scryned("status");
    assert!(status.contains(&name) && status.contains(": not installed"), "{status}");
    let known = if cfg!(target_os = "linux") {
        let mut systemctl = Command::new("systemctl");
        systemctl.args(["--user", "is-active", &format!("{name}.service")]);
        with_runtime_dir(&mut systemctl, uid);
        systemctl.output()
    } else {
        Command::new("launchctl").args(["print", &format!("gui/{uid}/{name}")]).output()
    };
    let known = known.unwrap();
    let gone = if cfg!(target_os = "linux") {
        String::from_utf8_lossy(&known.stdout).trim() != "active"
    } else {
        !known.status.success()
    };
    assert!(gone, "the manager has let it go: {known:?}");
    std::fs::remove_dir_all(&root).unwrap();
}
