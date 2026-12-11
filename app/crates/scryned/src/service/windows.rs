//! The Windows logon task: a Task Scheduler task for the current user,
//! triggered at their logon, running `scryned.exe start` with their
//! interactive token at normal rights, only while they are logged on, with
//! no restart and no time limit. Its definition is written as XML to
//! `<name>-task.xml` in the daemon's state directory, in UTF-16 as Task
//! Scheduler itself writes it, and registered from there with `schtasks
//! /Create /XML /F`.
//!
//! Registering a logon task can need administrator rights. When `schtasks`
//! refuses the task, `install` says why and writes the `Run` value
//! `<name>` = `"<scryned.exe>" start` under [`RUN_KEY`] with `reg add`
//! instead. Neither restarts a failed daemon: the next `scry` starts it.
//! Neither passes an environment either, so the daemon started at logon
//! sees only the variables of the user's Windows environment.
//!
//! `install` then runs `scryned start` once, unless a daemon answers.
//! `uninstall` removes the task, the value and the definition; the daemon
//! is not the task's, so it keeps running until `scry daemon stop`.

use std::io;
use std::path::PathBuf;

use super::launchd::escaped;
use super::{Kind, Service, remove, said};
use crate::platform;

/// The key whose values Windows runs at each logon of this user.
pub const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// The task's definition, as registered.
pub fn path(service: &Service<'_>) -> PathBuf {
    service.state.join(format!("{}-task.xml", service.name))
}

/// The account a task for this user runs as: `USERDOMAIN\USERNAME`, or
/// `USERNAME` alone without a domain.
pub fn account(env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> io::Result<String> {
    let value = |name: &str| env(name).map(|value| value.to_string_lossy().into_owned()).filter(|v| !v.is_empty());
    let user = value("USERNAME")
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "USERNAME is not set, so the logon task has no user"))?;
    Ok(match value("USERDOMAIN") {
        Some(domain) => format!("{domain}\\{user}"),
        None => user,
    })
}

/// The task's XML.
pub fn task(service: &Service<'_>) -> io::Result<String> {
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>scryned, the Scryne daemon, started at logon. Written by `scryned service install`; `scryned service uninstall` removes it.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>start</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        user = escaped(&service.user),
        exe = escaped(exe(service)?),
    ))
}

/// `text` as the definition's file holds it: UTF-16, little-endian, after
/// a byte order mark.
pub fn encoded(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

/// The `Run` value's data: the quoted `scryned.exe`, then `start`.
pub fn run_command(service: &Service<'_>) -> io::Result<String> {
    Ok(format!("\"{}\" start", exe(service)?))
}

pub fn install(service: &Service<'_>) -> io::Result<Vec<String>> {
    let name = service.name.as_str();
    let exe = exe(service)?;
    let path = path(service);
    let text = task(service)?;
    platform::private_dir(&service.state)?;
    std::fs::write(&path, encoded(&text))?;
    let mut lines = vec![format!("wrote {}", path.display())];
    let file = path.to_string_lossy();
    let created = service.runner.run(Kind::Change, "schtasks", &["/Create", "/TN", name, "/XML", &file, "/F"])?;
    if created.success {
        lines.push(format!(
            "registered the task {name}: Task Scheduler runs `scryned start` at each logon, at normal rights; \
             it does not restart a failed scryned"
        ));
        if run_value(service)? {
            service.change("reg", &["delete", RUN_KEY, "/v", name, "/f"])?;
            lines.push(format!("removed the Run value {name}, which the task replaces"));
        }
    } else {
        remove(&path)?;
        let why = said(&created);
        let why = if why.is_empty() { "it gave no reason" } else { why };
        lines.push(format!("Task Scheduler refused the task: {why}"));
        let command = run_command(service)?;
        service.change("reg", &["add", RUN_KEY, "/v", name, "/t", "REG_SZ", "/d", &command, "/f"])?;
        lines.push(format!(
            "wrote the Run value {name} under {RUN_KEY} instead: Windows runs `scryned start` at each logon; \
             it does not restart a failed scryned"
        ));
    }
    if !service.variables.is_empty() {
        let names: Vec<&str> = service.variables.iter().map(|(name, _)| *name).collect();
        lines.push(format!(
            "a logon start passes no environment: {} reach scryned then only from your Windows user environment",
            names.join(", ")
        ));
    }
    if let Some(line) = service.already_answering() {
        lines.push(line);
    } else {
        let ran = service.change(exe, &["start"])?;
        let printed: Vec<String> =
            ran.stdout.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect();
        if printed.is_empty() {
            lines.push("ran `scryned start`".to_string());
        } else {
            lines.extend(printed);
        }
    }
    Ok(lines)
}

pub fn uninstall(service: &Service<'_>) -> io::Result<Vec<String>> {
    let name = service.name.as_str();
    let path = path(service);
    let task = task_registered(service)?;
    let value = run_value(service)?;
    if !task && !value && !path.exists() {
        return Ok(vec![format!("{name} is not installed")]);
    }
    let mut lines = Vec::new();
    if task {
        service.change("schtasks", &["/Delete", "/TN", name, "/F"])?;
        lines.push(format!("removed the task {name}"));
    }
    if value {
        service.change("reg", &["delete", RUN_KEY, "/v", name, "/f"])?;
        lines.push(format!("removed the Run value {name} under {RUN_KEY}"));
    }
    if path.exists() {
        remove(&path)?;
        lines.push(format!("removed {}", path.display()));
    }
    if let Some(url) = (service.answering)() {
        lines.push(format!("scryned keeps running at {url}; `scry daemon stop` stops it"));
    }
    Ok(lines)
}

/// Whether the task, the `Run` value, both or neither are there.
pub fn status(service: &Service<'_>) -> io::Result<Vec<String>> {
    let name = service.name.as_str();
    let mut lines = Vec::new();
    if task_registered(service)? {
        lines.push(format!("{name}: installed as a Task Scheduler task, run at each logon"));
    }
    if run_value(service)? {
        lines.push(format!("{name}: installed as the Run value {name} under {RUN_KEY}"));
    }
    if lines.is_empty() {
        lines.push(format!("{name}: not installed"));
    }
    Ok(lines)
}

/// Whether Task Scheduler knows the task.
fn task_registered(service: &Service<'_>) -> io::Result<bool> {
    Ok(service.query("schtasks", &["/Query", "/TN", &service.name])?.success)
}

/// Whether the `Run` value is there.
fn run_value(service: &Service<'_>) -> io::Result<bool> {
    Ok(service.query("reg", &["query", RUN_KEY, "/v", &service.name])?.success)
}

/// The `scryned.exe` the task runs, as text; a path that is not Unicode
/// cannot be written in the task or the value.
fn exe<'s>(service: &'s Service<'_>) -> io::Result<&'s str> {
    service.exe.to_str().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, format!("{} is not a Unicode path", service.exe.display()))
    })
}
