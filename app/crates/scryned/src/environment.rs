//! The launch environment: a login shell's environment, captured once per
//! daemon start, with settings `env` applied and `scrubEnv` removed. A
//! service-started daemon still gives agents `PATH`, `SSH_AUTH_SOCK` and
//! locale this way.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long the login shell may take.
const CAPTURE: Duration = Duration::from_secs(10);

pub type Variables = Vec<(OsString, OsString)>;

/// Runs `command` and returns its stdout, or `None` when it fails or takes
/// longer than [`CAPTURE`].
pub fn output(mut command: Command) -> Option<Vec<u8>> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut stdout, &mut bytes).map(|_| bytes)
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return reader.join().ok()?.ok(),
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

/// `shell -l -c 'env -0'`, parsed.
#[cfg(unix)]
pub fn login(shell: &Path) -> Option<Variables> {
    use std::os::unix::ffi::OsStringExt;
    let mut command = Command::new(shell);
    command.args(["-l", "-c", "env -0"]);
    let bytes = output(command)?;
    let variables = bytes
        .split(|&b| b == 0)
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
}
