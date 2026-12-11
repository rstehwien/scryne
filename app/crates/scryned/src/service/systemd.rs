//! The systemd user unit: `<name>.service` in `$XDG_CONFIG_HOME/systemd/user`,
//! enabled for `default.target`, so the user's manager starts it at their
//! first login (at boot with linger), restarting it when it fails.
//! `install` never runs `loginctl enable-linger`; it suggests it when
//! linger is off.

use std::io;
use std::path::{Path, PathBuf};

use super::{Service, remove, write};

/// The unit file.
pub fn path(service: &Service<'_>) -> PathBuf {
    service.config_home.join("systemd").join("user").join(format!("{}.service", service.name))
}

/// The unit's text. A path with a control character cannot be written in
/// a unit.
pub fn unit(service: &Service<'_>) -> io::Result<String> {
    let mut environment = vec![environment(super::SERVICE_VARIABLE, &service.name)];
    for (name, value) in &service.variables {
        environment.push(environment_path(name, value)?);
    }
    let environment = environment.iter().fold(String::new(), |text, line| text + line + "\n");
    Ok(format!(
        "# Written by `scryned service install`; `scryned service uninstall` removes it.
[Unit]
Description=scryned, the Scryne daemon

[Service]
ExecStart={} serve
{environment}WorkingDirectory=~
Restart=on-failure

[Install]
WantedBy=default.target
",
        exec_word(&text(&service.exe)?)
    ))
}

/// The suggestion `install` makes when linger is off.
pub fn linger_suggestion(unit: &str) -> [String; 2] {
    [
        format!("linger is off: systemd starts {unit} at your first login and stops it after your last logout"),
        "to start it at boot and keep it running, run `loginctl enable-linger` (scryned does not run it)".to_string(),
    ]
}

pub fn install(service: &Service<'_>) -> io::Result<Vec<String>> {
    let unit = service.unit_name();
    let path = path(service);
    write(&path, &self::unit(service)?)?;
    let mut lines = vec![format!("wrote {}", path.display())];
    service.change("systemctl", &["--user", "daemon-reload"])?;
    service.change("systemctl", &["--user", "enable", &unit])?;
    lines.push(format!("enabled {unit}: systemd starts scryned at login and restarts it when it fails"));
    if let Some(line) = service.already_answering() {
        lines.push(line);
    } else {
        service.change("systemctl", &["--user", "start", &unit])?;
        lines.push(format!("started {unit}"));
    }
    if !service.linger() {
        lines.extend(linger_suggestion(&unit));
    }
    Ok(lines)
}

pub fn uninstall(service: &Service<'_>) -> io::Result<Vec<String>> {
    let unit = service.unit_name();
    let path = path(service);
    if !path.exists() {
        return Ok(vec![format!("{unit} is not installed")]);
    }
    service.change("systemctl", &["--user", "disable", "--now", &unit])?;
    remove(&path)?;
    service.change("systemctl", &["--user", "daemon-reload"])?;
    Ok(vec![format!("stopped and disabled {unit}"), format!("removed {}", path.display())])
}

/// What systemd says of the unit: `active`, `inactive`, `failed` and so on.
pub fn state(service: &Service<'_>) -> io::Result<String> {
    let ran = service.query("systemctl", &["--user", "is-active", &service.unit_name()])?;
    let state = ran.stdout.trim();
    Ok(format!("systemd: {}", if state.is_empty() { "unknown" } else { state }))
}

/// A path as text, refused with a control character, which no unit line
/// can hold.
fn text(path: &Path) -> io::Result<String> {
    let text = path.to_string_lossy().into_owned();
    if text.chars().any(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} has a control character, which a systemd unit cannot hold", path.display()),
        ));
    }
    Ok(text)
}

/// Whether a word must be quoted.
fn needs_quotes(word: &str) -> bool {
    word.is_empty() || word.chars().any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | ';'))
}

/// A double-quoted word, its backslashes and quotes escaped.
fn quoted(word: &str) -> String {
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A word of `ExecStart=`: specifiers (`%`) and variables (`$`) doubled,
/// quoted when it must be.
fn exec_word(word: &str) -> String {
    let word = word.replace('%', "%%").replace('$', "$$");
    if needs_quotes(&word) { quoted(&word) } else { word }
}

/// An `Environment=` line; it expands specifiers but not variables.
fn environment(name: &str, value: &str) -> String {
    let assignment = format!("{name}={}", value.replace('%', "%%"));
    format!("Environment={}", if needs_quotes(&assignment) { quoted(&assignment) } else { assignment })
}

fn environment_path(name: &str, value: &Path) -> io::Result<String> {
    Ok(environment(name, &text(value)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_quoted_and_escaped_as_systemd_reads_them() {
        assert_eq!(exec_word("/usr/bin/scryned"), "/usr/bin/scryned");
        assert_eq!(exec_word("/home/a b/scryned"), "\"/home/a b/scryned\"");
        assert_eq!(exec_word("/x/100%/$HOME"), "/x/100%%/$$HOME");
        assert_eq!(exec_word("/x/\"q\"\\"), "\"/x/\\\"q\\\"\\\\\"");
        assert_eq!(environment("A", "/s"), "Environment=A=/s");
        assert_eq!(environment("A", "/a b/$x%"), "Environment=\"A=/a b/$x%%\"");
        assert!(text(Path::new("/a\nb")).is_err());
    }
}
