//! The platform rows scripts in `platform/`: the steps no test reaches, run
//! by a person on a particular host, and the test bundle's scripts in
//! `bundle/`. Here they only have to parse: the shell scripts in `bash` and
//! `shellcheck`, and the PowerShell ones in Windows PowerShell on Windows, or
//! `pwsh` elsewhere; the install scripts in `scripts/` too, which
//! `tests/install.rs` runs. A host without `shellcheck` or `pwsh` skips that part,
//! unless `SCRYNE_TEST_REQUIRE` names it. The TUI sandbox script runs:
//! `scripts/tui-sandbox.sh` on macOS and Linux, `tui-sandbox.ps1` on Windows.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use scryne_integration_tests::require::skip;
use scryne_integration_tests::{World, bin_dir, crate_dir, err, find, out, repo_root};

fn script(name: &str) -> PathBuf {
    crate_dir().join("platform").join(name)
}

/// The test bundle's scripts (`bundle/`).
fn bundle(name: &str) -> PathBuf {
    crate_dir().join("bundle").join(name)
}

fn passes(command: &mut Command, what: &str) {
    let output = command.output().unwrap_or_else(|error| panic!("{what}: {error}"));
    assert!(output.status.success(), "{what} failed:\n{}{}", out(&output), err(&output));
}

/// `bash -n` and, where the host has it, `shellcheck` over `scripts`.
#[cfg(unix)]
fn shell_scripts_pass(test: &str, scripts: &[PathBuf]) {
    for script in scripts {
        passes(Command::new("bash").arg("-n").arg(script), &format!("bash -n {}", script.display()));
    }
    match find("shellcheck", &[]) {
        Some(shellcheck) => passes(Command::new(shellcheck).args(scripts), "shellcheck"),
        None => skip(test, "shellcheck", "no shellcheck on this host; bash -n only"),
    }
}

#[cfg(unix)]
#[test]
fn rows_sh_parses_and_passes_shellcheck() {
    shell_scripts_pass("rows_sh_parses_and_passes_shellcheck", &[script("rows.sh")]);
}

#[cfg(unix)]
#[test]
fn the_bundle_scripts_parse_and_pass_shellcheck() {
    shell_scripts_pass("the_bundle_scripts_parse_and_pass_shellcheck", &[bundle("make.sh"), bundle("run-suite.sh")]);
}

/// PowerShell's own parser over `$env:PS1`: each error with its line.
const PARSE: &str = "$errors = $null; \
    [void][System.Management.Automation.Language.Parser]::ParseFile($env:PS1, [ref]$null, [ref]$errors); \
    foreach ($e in $errors) { '{0}: {1}' -f $e.Extent.StartLineNumber, $e.Message }; \
    if ($errors) { exit 1 }";

/// `script` through PowerShell's parser: Windows PowerShell on Windows,
/// `pwsh` elsewhere.
fn parses_in_powershell(test: &str, script: &Path) {
    let shell = if cfg!(windows) {
        Some(find("powershell", &[]).expect("Windows has Windows PowerShell on PATH"))
    } else {
        find("pwsh", &[])
    };
    let Some(shell) = shell else {
        skip(test, "pwsh", "no pwsh on this host");
        return;
    };
    passes(
        Command::new(shell).args(["-NoProfile", "-NonInteractive", "-Command", PARSE]).env("PS1", script),
        &format!("parsing {}", script.display()),
    );
}

/// The install scripts (spec 022, Install), which `tests/install.rs` runs.
fn install_script(name: &str) -> PathBuf {
    repo_root().join("scripts").join(name)
}

#[cfg(unix)]
#[test]
fn the_install_script_parses_and_passes_shellcheck() {
    shell_scripts_pass("the_install_script_parses_and_passes_shellcheck", &[install_script("install.sh")]);
}

#[test]
fn install_ps1_parses_in_powershell() {
    parses_in_powershell("install_ps1_parses_in_powershell", &install_script("install.ps1"));
}

#[test]
fn rows_ps1_parses_in_powershell() {
    parses_in_powershell("rows_ps1_parses_in_powershell", &script("rows.ps1"));
}

#[test]
fn the_bundle_runner_parses_in_powershell() {
    parses_in_powershell("the_bundle_runner_parses_in_powershell", &bundle("run-suite.ps1"));
}

/// Every protocol version `line` names after `protocol `, a backslash
/// before the dot (a PowerShell pattern's) and a pattern's `.*` after it
/// removed.
fn protocols_named(line: &str) -> Vec<String> {
    let line = line.replace("\\.", ".");
    line.match_indices("protocol ")
        .map(|(at, word)| {
            let version: String =
                line[at + word.len()..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            version.trim_end_matches('.').to_string()
        })
        .filter(|version| !version.is_empty())
        .collect()
}

#[test]
fn the_rows_scripts_expect_the_protocol_version_scry_prints() {
    let expected = scryne_protocol::types::VERSION.to_string();
    for name in ["rows.sh", "rows.ps1"] {
        let text = std::fs::read_to_string(script(name)).unwrap();
        let checks: Vec<&str> = text.lines().filter(|line| line.contains("version: protocol")).collect();
        assert!(!checks.is_empty(), "{name} checks scry version's protocol");
        for line in checks {
            let named = protocols_named(line);
            assert!(named.len() >= 2, "{name}: the check's label and pattern name a version: {line}");
            assert!(named.iter().all(|version| *version == expected), "{name} expects protocol {expected}: {line}");
        }
    }
}

/// The TUI sandbox script in `dir`, run as a developer runs it, in a world
/// whose home is temporary: `bash` on macOS and Linux, Windows PowerShell on
/// Windows.
struct TuiSandbox {
    world: World,
    dir: PathBuf,
    shell: PathBuf,
}

impl TuiSandbox {
    /// A sandbox at `sandbox` in a new world, or `None`, the test skipped,
    /// on a host without the script's shell.
    fn open(test: &str) -> Option<Self> {
        let shell = if cfg!(windows) { find("powershell", &[]) } else { find("bash", &[]) };
        let Some(shell) = shell else {
            skip(test, "bash", "no bash on this host");
            return None;
        };
        let world = World::new();
        let dir = world.root.join("sandbox");
        Some(Self { world, dir, shell })
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(&self.shell);
        if cfg!(windows) {
            command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]);
            command.arg(repo_root().join("scripts").join("tui-sandbox.ps1"));
        } else {
            command.arg(repo_root().join("scripts").join("tui-sandbox.sh"));
        }
        self.world.env(&mut command);
        command.args(args).output().unwrap()
    }

    /// `scry` against the sandbox's alpha, as the script prints how to run it.
    fn scry(&self, args: &[&str]) -> Output {
        let mut command = Command::new(scryne_integration_tests::scry());
        self.world.env(&mut command);
        command
            .env("SCRYNE_CLIENT_DIR", self.dir.join("client"))
            .env("SCRYNED_STATE_DIR", self.dir.join("alpha").join("state"))
            .env("SCRYNED_CONFIG", self.dir.join("alpha").join("settings.toml"))
            .env("SCRYNED_BIN", scryne_integration_tests::scryned())
            .args(args)
            .output()
            .unwrap()
    }

    /// `program` with `args` and `stdin` against the sandbox's `daemon`,
    /// alpha or beta, with the world's own client directory: a look from
    /// outside that leaves the sandbox's client directory as it was.
    fn outside(&self, daemon: &str, program: &Path, args: &[&str], stdin: &str) -> Output {
        let mut command = Command::new(program);
        self.world.env(&mut command);
        let daemon = self.dir.join(daemon);
        command
            .env("SCRYNED_STATE_DIR", daemon.join("state"))
            .env("SCRYNED_CONFIG", daemon.join("settings.toml"))
            .env("SCRYNED_TEST_TRASH_DIR", daemon.join("trash"))
            .args(args);
        let mut child = command.spawn().unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{} {args:?}:\n{}{}", program.display(), out(&output), err(&output));
        output
    }

    /// Logs in to the sandbox's `daemon` from outside as `name`, with a
    /// token minted there: alpha on the local route, beta on its WSS one.
    fn log_in_from_outside(&self, daemon: &str, name: &str) {
        let minted =
            self.outside(daemon, &scryne_integration_tests::scryned(), &["token", "new", "--label", "check"], "");
        let secret = format!("{}\n", out(&minted).lines().last().unwrap());
        let scry = scryne_integration_tests::scry();
        if daemon == "alpha" {
            self.outside(daemon, &scry, &["login", name], &secret);
            return;
        }
        let descriptor = self.dir.join(daemon).join("state").join("run").join("endpoint.json");
        let descriptor: serde_json::Value = serde_json::from_slice(&std::fs::read(descriptor).unwrap()).unwrap();
        let field = |key: &str| descriptor[key].as_str().unwrap().to_string();
        let pin = format!("sha256:{}", field("spkiSha256"));
        let login = ["login", name, "--url", &field("url"), "--workspace", &field("workspaceId"), "--pin", &pin];
        self.outside(daemon, &scry, &login, &secret);
    }
}

impl Drop for TuiSandbox {
    /// Stops both daemons however the test ends.
    fn drop(&mut self) {
        let dir = self.dir.to_str().unwrap().to_string();
        let _ = if cfg!(windows) { self.run(&["-Stop", "-Dir", &dir]) } else { self.run(&["--stop", "--dir", &dir]) };
    }
}

/// 014 Phase 01, Scenario 1, on macOS and Linux, and Scenarios 1 and 4.1 on
/// Windows: the TUI sandbox script builds both workspaces in a directory of
/// its own, the fixture agent asks its question there, options after the
/// script's own reach `scry tui`, and both daemons stop when it exits.
#[test]
fn the_tui_sandbox_script_sets_up_both_workspaces_and_passes_scry_tui_options_on() {
    const TEST: &str = "the_tui_sandbox_script_sets_up_both_workspaces_and_passes_scry_tui_options_on";
    let Some(sandbox) = TuiSandbox::open(TEST) else { return };
    let dir = sandbox.dir.clone();
    let (dir_arg, bin) = (dir.to_str().unwrap().to_string(), bin_dir().to_str().unwrap().to_string());
    let setup: Vec<&str> = if cfg!(windows) {
        vec!["-NoTui", "-Dir", &dir_arg, "-Bin", &bin]
    } else {
        vec!["--no-tui", "--dir", &dir_arg, "--bin", &bin]
    };
    let set_up = sandbox.run(&setup);
    assert!(set_up.status.success(), "the sandbox did not start:\n{}{}", out(&set_up), err(&set_up));
    assert!(out(&set_up).contains("tui-sandbox: ready"), "{}", out(&set_up));

    // The fixture agent, from alpha's launch profile, asks its question.
    let atlas = dir.join("work").join("alpha").join("atlas");
    let agent =
        sandbox.scry(&["--connection", "alpha", "new", "--profile", "fixture-agent", "--cwd", atlas.to_str().unwrap()]);
    assert!(agent.status.success(), "{}", err(&agent));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let inbox = out(&sandbox.scry(&["--connection", "alpha", "inbox"]));
        if inbox.contains("needsInput") && inbox.contains("fixture") {
            break;
        }
        assert!(Instant::now() < deadline, "the fixture agent never asked; the inbox:\n{inbox}");
        std::thread::sleep(Duration::from_millis(200));
    }

    // Options after the script's own go to `scry tui`; the daemons stop
    // when it exits.
    let snapshot: Vec<&str> = if cfg!(windows) {
        vec!["-Dir", &dir_arg, "-Bin", &bin, "--snapshot", "120x32"]
    } else {
        vec!["--dir", &dir_arg, "--bin", &bin, "--", "--snapshot", "120x32"]
    };
    let shown = sandbox.run(&snapshot);
    assert!(shown.status.success(), "{}{}", out(&shown), err(&shown));
    for name in
        ["alpha", "atlas", "notes", "No project", "Fixture agent", "beta", "beacon", "Input → Projects navigator"]
    {
        assert!(out(&shown).contains(name), "{name:?} in the snapshot:\n{}", out(&shown));
    }
    for daemon in ["alpha", "beta"] {
        assert!(!dir.join(daemon).join("pid").exists(), "{daemon} was stopped");
    }
}

/// Spec 018 Empty states 4: `--empty` (`-Empty` on Windows) starts both
/// daemons with their launch profiles and the fixture folders, but no
/// connection profiles, projects or roots, so `scry tui` opens on its first
/// empty state and offers Connect to this machine, alpha answering. Run
/// without it, the sandbox is rebuilt with both workspaces.
#[test]
fn the_tui_sandbox_script_starts_empty_with_no_profiles_projects_or_roots() {
    const TEST: &str = "the_tui_sandbox_script_starts_empty_with_no_profiles_projects_or_roots";
    let Some(sandbox) = TuiSandbox::open(TEST) else { return };
    let dir = sandbox.dir.clone();
    let (dir_arg, bin) = (dir.to_str().unwrap().to_string(), bin_dir().to_str().unwrap().to_string());
    let (empty, no_tui, dir_flag, bin_flag) =
        if cfg!(windows) { ("-Empty", "-NoTui", "-Dir", "-Bin") } else { ("--empty", "--no-tui", "--dir", "--bin") };
    let set_up = sandbox.run(&[empty, no_tui, dir_flag, &dir_arg, bin_flag, &bin]);
    assert!(set_up.status.success(), "the sandbox did not start:\n{}{}", out(&set_up), err(&set_up));
    for said in ["no connection profiles, projects or roots", "tui-sandbox: ready", "token new"] {
        assert!(out(&set_up).contains(said), "{said:?}:\n{}", out(&set_up));
    }
    assert!(!dir.join("client").join("profiles.json").exists(), "no connection profiles");
    for folder in [["alpha", "atlas"], ["alpha", "notes"], ["beta", "beacon"]] {
        assert!(dir.join("work").join(folder[0]).join(folder[1]).is_dir(), "{folder:?} to add");
    }

    // Both daemons run with no roots or projects, seen from a client
    // directory of the test's own.
    let scry = scryne_integration_tests::scry();
    for daemon in ["alpha", "beta"] {
        sandbox.log_in_from_outside(daemon, daemon);
        for list in ["root", "project"] {
            let listed = sandbox.outside(daemon, &scry, &["--connection", daemon, list, "list"], "");
            assert_eq!(out(&listed).trim(), "", "{daemon}'s {list}s");
        }
    }
    assert!(!dir.join("client").join("profiles.json").exists(), "the sandbox's client is untouched");

    let snapshot: Vec<&str> = if cfg!(windows) {
        vec![empty, dir_flag, &dir_arg, bin_flag, &bin, "--snapshot", "120x32"]
    } else {
        vec![empty, dir_flag, &dir_arg, bin_flag, &bin, "--", "--snapshot", "120x32"]
    };
    let shown = sandbox.run(&snapshot);
    assert!(shown.status.success(), "{}{}", out(&shown), err(&shown));
    for text in ["No workspaces.", "Add workspace…", "Connect to this machine"] {
        assert!(out(&shown).contains(text), "{text:?} in the snapshot:\n{}", out(&shown));
    }
    for daemon in ["alpha", "beta"] {
        assert!(!dir.join(daemon).join("pid").exists(), "{daemon} was stopped");
    }

    // Without --empty, the empty sandbox is rebuilt with both workspaces.
    let full = sandbox.run(&[no_tui, dir_flag, &dir_arg, bin_flag, &bin]);
    assert!(full.status.success(), "{}{}", out(&full), err(&full));
    assert!(out(&full).contains("was set up empty; rebuilding it full"), "{}", out(&full));
    let profiles = std::fs::read_to_string(dir.join("client").join("profiles.json")).unwrap();
    assert!(profiles.contains("\"alpha\"") && profiles.contains("\"beta\""), "{profiles}");
}

/// 022 Phase 13, from walkthrough 17.4, 17.5 and 17.7: a daemon the script
/// did not start, as `scry tui` and Reconnect start one, has no PID file.
/// `--stop alpha` (`-Stop -Only alpha`) finds it by its log and stops it,
/// and `--no-tui` then starts alpha again: it never deletes a running
/// daemon's descriptor.
#[test]
fn the_tui_sandbox_script_stops_a_daemon_it_did_not_start() {
    const TEST: &str = "the_tui_sandbox_script_stops_a_daemon_it_did_not_start";
    let Some(sandbox) = TuiSandbox::open(TEST) else { return };
    let dir = sandbox.dir.clone();
    let (dir_arg, bin) = (dir.to_str().unwrap().to_string(), bin_dir().to_str().unwrap().to_string());
    let (no_tui, dir_flag, bin_flag) =
        if cfg!(windows) { ("-NoTui", "-Dir", "-Bin") } else { ("--no-tui", "--dir", "--bin") };
    let stop: Vec<&str> = if cfg!(windows) {
        vec!["-Stop", "-Only", "alpha", "-Dir", &dir_arg]
    } else {
        vec!["--stop", "alpha", "--dir", &dir_arg]
    };
    let set_up = sandbox.run(&[no_tui, dir_flag, &dir_arg, bin_flag, &bin]);
    assert!(set_up.status.success(), "the sandbox did not start:\n{}{}", out(&set_up), err(&set_up));
    // Its hints stop this sandbox's daemons, with the directory it was given.
    let hint = if cfg!(windows) {
        format!("-Dir '{dir_arg}' -Stop -Only beta")
    } else {
        // The script names its directory with every link resolved.
        format!("--dir '{}' --stop beta", std::fs::canonicalize(&dir).unwrap().display())
    };
    assert!(out(&set_up).contains(&hint), "{hint:?}:\n{}", out(&set_up));
    let stopped = sandbox.run(&stop);
    assert!(out(&stopped).contains("stopped alpha"), "{}{}", out(&stopped), err(&stopped));

    // alpha's daemon started as `scry tui` starts it, with no PID file.
    sandbox.outside("alpha", &scryne_integration_tests::scryned(), &["start"], "");
    let descriptor = dir.join("alpha").join("state").join("run").join("endpoint.json");
    assert!(descriptor.exists() && !dir.join("alpha").join("pid").exists());
    let stopped = sandbox.run(&stop);
    assert!(out(&stopped).contains("stopped alpha"), "found by its log:\n{}{}", out(&stopped), err(&stopped));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !cfg!(windows) && descriptor.exists() {
        assert!(Instant::now() < deadline, "alpha's daemon still has its descriptor");
        std::thread::sleep(Duration::from_millis(50));
    }

    let again = sandbox.run(&[no_tui, dir_flag, &dir_arg, bin_flag, &bin]);
    assert!(again.status.success(), "{}{}", out(&again), err(&again));
    assert!(out(&again).contains("started alpha"), "{}", out(&again));
}
