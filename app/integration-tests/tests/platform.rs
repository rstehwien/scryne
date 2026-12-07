//! The platform rows scripts in `platform/`: the steps no test reaches, run
//! by a person on a particular host. Here they only have to parse: `rows.sh`
//! in `bash` (and `shellcheck`, where the host has it), and `rows.ps1` in
//! Windows PowerShell on Windows, or `pwsh` where the host has it.

use std::path::{Path, PathBuf};
use std::process::Command;

use scryne_integration_tests::{err, find, out};

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("platform").join(name)
}

fn passes(command: &mut Command, what: &str) {
    let output = command.output().unwrap_or_else(|error| panic!("{what}: {error}"));
    assert!(output.status.success(), "{what} failed:\n{}{}", out(&output), err(&output));
}

#[cfg(unix)]
#[test]
fn rows_sh_parses_and_passes_shellcheck() {
    let rows = script("rows.sh");
    passes(Command::new("bash").arg("-n").arg(&rows), "bash -n rows.sh");
    match find("shellcheck", &[]) {
        Some(shellcheck) => passes(Command::new(shellcheck).arg(&rows), "shellcheck rows.sh"),
        None => println!("rows_sh_parses_and_passes_shellcheck: no shellcheck on this host; bash -n only"),
    }
}

/// PowerShell's own parser over `rows.ps1`: each error with its line.
const PARSE: &str = "$errors = $null; \
    [void][System.Management.Automation.Language.Parser]::ParseFile($env:ROWS_PS1, [ref]$null, [ref]$errors); \
    foreach ($e in $errors) { '{0}: {1}' -f $e.Extent.StartLineNumber, $e.Message }; \
    if ($errors) { exit 1 }";

#[test]
fn rows_ps1_parses_in_powershell() {
    let shell = if cfg!(windows) {
        Some(find("powershell", &[]).expect("Windows has Windows PowerShell on PATH"))
    } else {
        find("pwsh", &[])
    };
    let Some(shell) = shell else {
        println!("rows_ps1_parses_in_powershell: no pwsh on this host");
        return;
    };
    passes(
        Command::new(shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", PARSE])
            .env("ROWS_PS1", script("rows.ps1")),
        "parsing rows.ps1",
    );
}
