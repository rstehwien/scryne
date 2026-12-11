//! The launchd agent: `<label>.plist` in `~/Library/LaunchAgents`, which
//! launchd loads at each login. It runs at load and is kept alive while it
//! exits unsuccessfully, so a failed daemon restarts and a stopped one
//! stays stopped. Its standard error goes to the daemon's log file.

use std::fmt::Write as _;
use std::io;
use std::path::PathBuf;

use super::{Service, remove, write};
use crate::launch::{Dirs, log_path};
use crate::platform;

/// The agent's file.
pub fn path(service: &Service<'_>) -> PathBuf {
    service.home.join("Library").join("LaunchAgents").join(format!("{}.plist", service.name))
}

/// The agent's text.
pub fn plist(service: &Service<'_>) -> String {
    let mut environment = vec![(super::SERVICE_VARIABLE, service.name.clone())];
    environment.extend(service.variables.iter().map(|(name, value)| (*name, value.display().to_string())));
    let environment = environment.iter().fold(String::new(), |mut text, (name, value)| {
        let _ = write!(text, "    <key>{name}</key>\n    <string>{}</string>\n", escaped(value));
        text
    });
    let log = log_path(&Dirs { runtime_dir: PathBuf::new(), state_dir: service.state.clone() });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<!-- Written by `scryned service install`; `scryned service uninstall` removes it. -->
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>serve</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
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
        label = escaped(&service.name),
        exe = escaped(&service.exe.display().to_string()),
        home = escaped(&service.home.display().to_string()),
        log = escaped(&log.display().to_string()),
    )
}

/// The user's GUI domain, where login agents load.
fn domain(service: &Service<'_>) -> String {
    format!("gui/{}", service.uid)
}

/// The agent in its domain.
fn target(service: &Service<'_>) -> String {
    format!("{}/{}", domain(service), service.name)
}

/// What `launchctl print` gives when the agent is loaded.
fn loaded(service: &Service<'_>) -> io::Result<Option<String>> {
    let ran = service.query("launchctl", &["print", &target(service)])?;
    Ok(ran.success.then_some(ran.stdout))
}

pub fn install(service: &Service<'_>) -> io::Result<Vec<String>> {
    let label = &service.name;
    let path = path(service);
    // launchd opens the log before the daemon makes its state directory.
    platform::private_dir(&service.state)?;
    write(&path, &plist(service))?;
    let mut lines = vec![format!("wrote {}", path.display())];
    if let Some(line) = service.already_answering() {
        lines.push(line);
        lines.push(format!("launchd loads {label} at each login and restarts scryned when it fails"));
    } else {
        if loaded(service)?.is_some() {
            service.change("launchctl", &["bootout", &target(service)])?;
        }
        service.change("launchctl", &["bootstrap", &domain(service), &path.to_string_lossy()])?;
        lines.push(format!(
            "loaded {label}: launchd starts scryned now and at each login, and restarts it when it fails"
        ));
    }
    Ok(lines)
}

pub fn uninstall(service: &Service<'_>) -> io::Result<Vec<String>> {
    let label = &service.name;
    let path = path(service);
    let loaded = loaded(service)?.is_some();
    if !loaded && !path.exists() {
        return Ok(vec![format!("{label} is not installed")]);
    }
    let mut lines = Vec::new();
    if loaded {
        service.change("launchctl", &["bootout", &target(service)])?;
        lines.push(format!("stopped and unloaded {label}"));
    }
    if path.exists() {
        remove(&path)?;
        lines.push(format!("removed {}", path.display()));
    }
    Ok(lines)
}

/// What launchd says of the agent: its state when loaded.
pub fn state(service: &Service<'_>) -> io::Result<String> {
    Ok(match loaded(service)? {
        None => "launchd: not loaded".to_string(),
        Some(printed) => {
            let state = printed.lines().find_map(|line| line.trim().strip_prefix("state = ").map(str::trim));
            format!("launchd: {}", state.unwrap_or("loaded"))
        }
    })
}

/// Text as XML character data.
pub(super) fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
