//! The platform rows scripts in `platform/`: the steps no test reaches, run
//! by a person on a particular host, and the test bundle's scripts in
//! `bundle/`. Here they only have to parse: the shell scripts in `bash` and
//! `shellcheck`, and the PowerShell ones in Windows PowerShell on Windows, or
//! `pwsh` elsewhere. A host without `shellcheck` or `pwsh` skips that part,
//! unless `SCRYNE_TEST_REQUIRE` names it. The TUI sandbox script runs:
//! `scripts/tui-sandbox.sh` on macOS and Linux, `tui-sandbox.ps1` on Windows.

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

#[test]
fn rows_ps1_parses_in_powershell() {
    parses_in_powershell("rows_ps1_parses_in_powershell", &script("rows.ps1"));
}

#[test]
fn the_bundle_runner_parses_in_powershell() {
    parses_in_powershell("the_bundle_runner_parses_in_powershell", &bundle("run-suite.ps1"));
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
            .env("SCRYNED_CONFIG", self.dir.join("alpha").join("settings.jsonc"))
            .env("SCRYNED_BIN", scryne_integration_tests::scryned())
            .args(args)
            .output()
            .unwrap()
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
    let shell = if cfg!(windows) { find("powershell", &[]) } else { find("bash", &[]) };
    let Some(shell) = shell else {
        skip(TEST, "bash", "no bash on this host");
        return;
    };
    let world = World::new();
    let dir = world.root.join("sandbox");
    let sandbox = TuiSandbox { dir: dir.clone(), world, shell };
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
