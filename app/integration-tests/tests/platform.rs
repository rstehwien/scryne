//! The platform rows scripts in `platform/`: the steps no test reaches, run
//! by a person on a particular host, and the test bundle's scripts in
//! `bundle/`. Here they only have to parse: the shell scripts in `bash` and
//! `shellcheck`, and the PowerShell ones in Windows PowerShell on Windows, or
//! `pwsh` elsewhere. A host without `shellcheck` or `pwsh` skips that part,
//! unless `SCRYNE_TEST_REQUIRE` names it.

use std::path::{Path, PathBuf};
use std::process::Command;

use scryne_integration_tests::require::skip;
use scryne_integration_tests::{crate_dir, err, find, out};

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
