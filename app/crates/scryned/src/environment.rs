//! The launch environment: a login shell's environment, captured once per
//! daemon start, with settings `env` applied and `scrubEnv` removed. A
//! service-started daemon still gives agents `PATH`, `SSH_AUTH_SOCK` and
//! locale this way.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// How long the login shell may take.
const CAPTURE: Duration = Duration::from_secs(10);

/// How long stdout may stay quiet, once the program has exited, before what
/// it wrote counts as complete though another process holds the pipe.
const QUIET: Duration = Duration::from_millis(500);

pub type Variables = Vec<(OsString, OsString)>;

/// Runs `command` and returns its stdout, or `None` when it fails or takes
/// longer than [`CAPTURE`]. A process it leaves behind with its stdout, such
/// as an agent a shell profile starts, does not hold the result up.
pub fn output(mut command: Command) -> Option<Vec<u8>> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let (sender, chunks) = channel::<std::io::Result<Vec<u8>>>();
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            let chunk = match std::io::Read::read(&mut stdout, &mut buffer) {
                Ok(0) => return,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                read => read.map(|length| buffer[..length].to_vec()),
            };
            let failed = chunk.is_err();
            if sender.send(chunk).is_err() || failed {
                return;
            }
        }
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                let mut bytes = Vec::new();
                loop {
                    match chunks.recv_timeout(QUIET) {
                        Ok(chunk) => bytes.extend(chunk.ok()?),
                        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return Some(bytes),
                    }
                    if started.elapsed() > CAPTURE {
                        return Some(bytes);
                    }
                }
            }
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if started.elapsed() > CAPTURE => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// Printed between NULs before the environment, so what the shell's profile
/// printed is told apart from it.
#[cfg(unix)]
const MARK: &str = "scryne-environment";

/// `shell -l -c 'env -0'`, parsed: only what follows [`MARK`], and only
/// whole entries, since a logout script may print after them.
#[cfg(unix)]
pub fn login(shell: &Path) -> Option<Variables> {
    use std::os::unix::ffi::OsStringExt;
    let mut command = Command::new(shell);
    command.args(["-l", "-c", &format!("printf '\\0{MARK}\\0'; env -0")]);
    let bytes = output(command)?;
    let mut entries: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    entries.pop();
    let from = entries.iter().position(|entry| *entry == MARK.as_bytes()).map_or(0, |at| at + 1);
    let variables = entries[from..]
        .iter()
        .filter_map(|entry| {
            let split = entry.iter().position(|&b| b == b'=').filter(|&at| at > 0)?;
            Some((OsString::from_vec(entry[..split].to_vec()), OsString::from_vec(entry[split + 1..].to_vec())))
        })
        .collect();
    Some(variables)
}

/// `cmd /d /c set`, parsed.
#[cfg(windows)]
pub fn login(shell: &Path) -> Option<Variables> {
    let mut command = Command::new(shell);
    command.args(["/d", "/c", "set"]);
    let text = String::from_utf8(output(command)?).ok()?;
    let variables = text
        .lines()
        .filter_map(|line| {
            let (name, value) = line.split_once('=').filter(|(name, _)| !name.is_empty())?;
            Some((OsString::from(name), OsString::from(value)))
        })
        .collect();
    Some(variables)
}

/// The user's login shell.
pub fn shell() -> OsString {
    if cfg!(windows) {
        std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into())
    } else {
        std::env::var_os("SHELL").filter(|shell| !shell.is_empty()).unwrap_or_else(|| "/bin/sh".into())
    }
}

/// Whether two variable names are the same variable: Windows ignores case,
/// so `Path` is `PATH` there.
fn same_name(name: &OsStr, other: &str) -> bool {
    if cfg!(windows) { name.eq_ignore_ascii_case(other) } else { name == other }
}

/// The captured environment, or this process's when the shell fails,
/// with `env` applied and `scrub` removed.
pub fn capture(shell: &Path, env: &[(String, String)], scrub: &[String]) -> Variables {
    let mut variables = login(shell).unwrap_or_else(|| {
        crate::log!("login environment: {} failed; using the daemon's own environment", shell.display());
        std::env::vars_os().collect()
    });
    for (name, value) in env {
        variables.retain(|(existing, _)| !same_name(existing, name));
        variables.push((name.into(), value.into()));
    }
    variables.retain(|(name, _)| !scrub.iter().any(|scrubbed| same_name(name, scrubbed)));
    variables.sort();
    variables
}

/// The variable names, never their values.
pub fn names(variables: &Variables) -> Vec<String> {
    variables.iter().map(|(name, _)| name.to_string_lossy().into_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_login_shell_environment_with_settings_applied() {
        let env = [("SCRYNE_TEST_ADDED".to_string(), "yes".to_string())];
        let variables = capture(Path::new("/bin/sh"), &env, &["HOME".to_string()]);
        let names = names(&variables);
        assert!(names.contains(&"PATH".to_string()), "{names:?}");
        assert!(!names.contains(&"HOME".to_string()), "scrubbed");
        let added = variables.iter().find(|(name, _)| name == "SCRYNE_TEST_ADDED");
        assert_eq!(added.map(|(_, value)| value.clone()), Some("yes".into()));
    }

    #[test]
    fn settings_replace_and_scrub_by_the_platform_s_name_rules() {
        let env = [("Scryne_Case".to_string(), "a".to_string()), ("SCRYNE_CASE".to_string(), "b".to_string())];
        let variables = capture(Path::new("/no/such/shell"), &env, &["scryne_scrubbed".to_string()]);
        let named = |wanted: &str| variables.iter().filter(|(name, _)| name.eq_ignore_ascii_case(wanted)).count();
        assert_eq!(named("SCRYNE_CASE"), if cfg!(windows) { 1 } else { 2 }, "{variables:?}");
        let scrubbed = capture(
            Path::new("/no/such/shell"),
            &[("SCRYNE_SCRUBBED".into(), "x".into())],
            &["scryne_scrubbed".to_string()],
        );
        let left = scrubbed.iter().any(|(name, _)| name == "SCRYNE_SCRUBBED");
        assert_eq!(left, !cfg!(windows), "Windows scrubs regardless of case");
    }

    #[test]
    fn a_shell_that_fails_falls_back_to_this_process() {
        let variables = capture(Path::new("/no/such/shell"), &[], &[]);
        assert_ne!(variables.len(), 0);
    }

    /// A stand-in login shell that runs `profile`, then its `-c` command.
    /// Another process writes it: were it open for writing here, a program
    /// another test starts meanwhile would inherit that, and running it
    /// would fail with "text file busy".
    #[cfg(unix)]
    fn login_shell(name: &str, profile: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("scryned-login-{name}-{}", std::process::id()));
        let text = format!("#!/bin/sh\n{profile}\n/bin/sh -c \"$3\"\necho BYE=now\n");
        let write = "printf %s \"$1\" > \"$2\" && chmod 755 \"$2\"";
        let written = Command::new("/bin/sh").args(["-c", write, "sh", &text]).arg(&path).status().unwrap();
        assert!(written.success());
        path
    }

    #[cfg(unix)]
    #[test]
    fn what_a_profile_prints_is_not_part_of_the_environment() {
        let shell = login_shell("banner", "export SCRYNE_REAL=1; echo Welcome; echo LOAD=0.1");
        let variables = login(&shell);
        let _ = std::fs::remove_file(&shell);
        let names = names(&variables.unwrap());
        assert!(names.contains(&"PATH".to_string()) && names.contains(&"SCRYNE_REAL".to_string()), "{names:?}");
        let printed = |name: &String| name.contains("Welcome") || name.contains("LOAD") || name.contains("BYE");
        assert!(!names.iter().any(printed), "{names:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_background_program_of_the_profile_does_not_hold_the_capture() {
        let shell = login_shell("background", "sleep 15 &");
        let started = Instant::now();
        let variables = login(&shell);
        let took = started.elapsed();
        let _ = std::fs::remove_file(&shell);
        assert!(names(&variables.unwrap()).contains(&"PATH".to_string()));
        assert!(took < CAPTURE, "{took:?}");
    }
}
