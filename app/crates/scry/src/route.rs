//! Remote routes: SSH, a container's exec bridge or published port, and
//! private WSS. Every route carries the same messages and the same token
//! kind; only how the bytes travel and whom TLS trusts differ.
//!
//! On the daemon's side, `scry remote login` reads the protected descriptor
//! and mints an ordinary token with `scryned token new`, printing both as one
//! JSON line over the administration channel (`ssh` or `exec`). `scry
//! remote bridge` then carries one connection's bytes between its standard
//! streams and the daemon's loopback listener; TLS runs end to end through
//! it, checked against the pin read at login.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::Stdio;
use std::time::Duration;

use scryne_client::connection::descriptor_version;
use scryne_protocol::descriptor::Descriptor;
use scryne_protocol::types::{Id, VERSION};
use scryned::daemon;
use scryned::paths::Paths;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;

use crate::native::{self, Dial, Endpoint};
use crate::profiles::{Engine, Route, Trust};
use crate::run::{Error, Result, failed, local, mint};

/// What `scry remote login` prints: the descriptor and a token minted for
/// this login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub descriptor: Descriptor,
    pub credential_id: Id,
    pub secret: String,
}

/// The URL a bridged connection's upgrade names. The bridge, not the URL,
/// decides where the bytes go, and the pin decides whom TLS trusts.
const BRIDGED: &str = "wss://localhost:0/rpc";

/// The `ssh` program: `SCRY_SSH`, as `GIT_SSH` names Git's, or `ssh`.
fn ssh_program() -> OsString {
    std::env::var_os("SCRY_SSH").filter(|program| !program.is_empty()).unwrap_or_else(|| "ssh".into())
}

/// One word for a POSIX shell, which `ssh` hands the remote command to.
fn quote(word: &str) -> String {
    if !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-=:@".contains(&b)) {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// `ssh` without a PTY, escape character, agent, X11 or port forwarding,
/// running `command` on `destination`. Host verification is `ssh`'s own.
/// `batch` adds `BatchMode`: `ssh` asks nothing and fails instead.
fn ssh_args(destination: &str, command: &[&str], batch: bool) -> Vec<OsString> {
    let command = command.iter().map(|word| quote(word)).collect::<Vec<_>>().join(" ");
    let batch: &[&str] = if batch { &["-o", "BatchMode=yes"] } else { &[] };
    ["-T", "-a", "-x", "-e", "none", "-o", "ClearAllForwardings=yes"]
        .iter()
        .chain(batch)
        .chain(&[destination, command.as_str()])
        .map(OsString::from)
        .collect()
}

/// How the administration channel may ask the user anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asking {
    /// `scry login`: its prompts and standard error are the terminal's.
    Terminal,
    /// `scry tui`: `ssh` runs in `BatchMode` and its standard error is
    /// captured; a failure only an answer would avoid says so
    /// ([`Refused::asks`]).
    Never,
    /// `scry tui`, suspended: `ssh` asks in the terminal, which is its
    /// standard input; its standard error passes through to the terminal
    /// and is kept for a failure's message.
    Suspended,
}

/// Why a bootstrap brought no token.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused {
    pub message: String,
    /// A `BatchMode` `ssh` failed for want of an answer: a host key not yet
    /// known, a password or a key's passphrase.
    pub asks: bool,
}

impl From<Refused> for Error {
    fn from(refused: Refused) -> Self {
        failed(refused.message)
    }
}

/// Whether `ssh`, run in `BatchMode`, failed where it would have asked:
/// for a host key it does not know yet, or for a password or a key's
/// passphrase (`BatchMode` skips a protected key, so its refusal reads as
/// any key's). Only `ssh`'s own failures count, which exit with 255; a
/// changed or revoked host key, which no answer accepts under strict
/// checking, and an unreachable host do not.
pub fn asks(code: Option<i32>, said: &str) -> bool {
    if code != Some(255) {
        return false;
    }
    let host_key = said.contains("Host key verification failed")
        && !said.contains("requested strict checking")
        && !said.contains("HAS CHANGED")
        && !said.contains("REVOKED");
    host_key || said.contains("Permission denied")
}

/// `<engine> exec`, without a PTY, of `command` in `container`; `-i` gives it
/// standard input.
fn exec_args(user: Option<&str>, container: &str, interactive: bool, command: &[&str]) -> Vec<OsString> {
    let mut args = vec!["exec"];
    if interactive {
        args.push("-i");
    }
    if let Some(user) = user {
        args.extend(["--user", user]);
    }
    args.push(container);
    args.extend_from_slice(command);
    args.into_iter().map(OsString::from).collect()
}

/// A destination, container or user that a program would read as an
/// option is refused rather than passed on.
pub fn operand(what: &str, value: &str) -> Result<()> {
    if value.is_empty() || value.starts_with('-') {
        return Err(Error::Usage(format!("{value:?} is not a {what}")));
    }
    Ok(())
}

/// The TLS configuration a remote profile's trust gives.
fn tls(trust: Option<&Trust>) -> Result<std::sync::Arc<rustls::ClientConfig>> {
    match trust {
        Some(Trust::Pin { spki_sha256 }) => Ok(native::pinned(*spki_sha256)),
        Some(Trust::Ca { pem }) => native::pem_roots(pem).map(native::rooted).map_err(failed),
        Some(Trust::System) => native::system_roots().map(native::rooted).map_err(failed),
        None => Err(failed("the profile names no endpoint trust; log in again")),
    }
}

/// How to reach a remote profile's daemon. `start` lets the SSH bridge
/// start a daemon that is not running, as the local route does; a
/// container's daemon is the container's own. `batch` runs the SSH
/// bridge's `ssh` in `BatchMode`, as `scry tui` does except while it has
/// handed `ssh` the terminal: `ssh` asks nothing and fails instead, and
/// [`asks`] tells whether an answer would have avoided the failure.
pub fn endpoint(route: &Route, trust: Option<&Trust>, start: bool, batch: bool) -> Result<Endpoint> {
    let tls = tls(trust)?;
    Ok(match route {
        Route::Local => unreachable!("the local route reads its descriptor"),
        Route::Ssh { destination, scry } => {
            let mut command = vec![scry.as_str(), "remote", "bridge"];
            if start {
                command.push("--start");
            }
            let dial = Dial::Helper { program: ssh_program(), args: ssh_args(destination, &command, batch) };
            Endpoint { url: BRIDGED.into(), dial, tls }
        }
        Route::Container { published: Some(address), .. } => {
            Endpoint { url: format!("wss://{address}{}", scryne_protocol::PATH), dial: Dial::Tcp, tls }
        }
        Route::Container { engine, container, user, scry, published: None } => {
            let args = exec_args(user.as_deref(), container, true, &[scry, "remote", "bridge"]);
            Endpoint { url: BRIDGED.into(), dial: Dial::Helper { program: engine.program().into(), args }, tls }
        }
        Route::Wss { url } => Endpoint { url: url.clone(), dial: Dial::Tcp, tls },
    })
}

/// Runs `scry remote login` over the administration channel once: `ssh`
/// for an SSH route, `exec` for a container. `asking` says whether its
/// prompts and standard error are the terminal's ([`Asking`]).
pub async fn bootstrap(
    route: &Route,
    label: &str,
    start: bool,
    asking: Asking,
) -> std::result::Result<Bootstrap, Refused> {
    let (program, args) = match route {
        Route::Ssh { destination, scry } => {
            let mut command = vec![scry.as_str(), "remote", "login", "--label", label];
            if start {
                command.push("--start");
            }
            (ssh_program(), ssh_args(destination, &command, asking == Asking::Never))
        }
        Route::Container { engine, container, user, scry, .. } => {
            let command = [scry.as_str(), "remote", "login", "--label", label];
            (engine.program().into(), exec_args(user.as_deref(), container, false, &command))
        }
        Route::Local | Route::Wss { .. } => unreachable!("only SSH and container routes bootstrap"),
    };
    let name = program.to_string_lossy().into_owned();
    let refused = |message: String| Refused { message, asks: false };
    let mut command = tokio::process::Command::new(&program);
    command.args(&args).stdout(Stdio::piped());
    match asking {
        Asking::Terminal => command.stdin(Stdio::null()).stderr(Stdio::inherit()),
        Asking::Never => command.stdin(Stdio::null()).stderr(Stdio::piped()),
        Asking::Suspended => command.stdin(Stdio::inherit()).stderr(Stdio::piped()),
    };
    let mut child = command.spawn().map_err(|error| refused(format!("cannot run {name}: {error}")))?;
    let (Some(mut stdout), stderr) = (child.stdout.take(), child.stderr.take()) else {
        unreachable!("standard output is piped")
    };
    let echo = asking == Asking::Suspended;
    let said = tokio::spawn(async move {
        let Some(mut stderr) = stderr else { return Vec::new() };
        let mut kept = Vec::new();
        let mut buffer = [0; 1024];
        while let Ok(n @ 1..) = stderr.read(&mut buffer).await {
            if echo {
                let mut terminal = std::io::stderr();
                let _ = terminal.write_all(&buffer[..n]).and_then(|()| terminal.flush());
            }
            kept.extend_from_slice(&buffer[..n]);
        }
        kept
    });
    let mut printed = Vec::new();
    let read = stdout.read_to_end(&mut printed).await;
    let status = child.wait().await.map_err(|error| refused(format!("{name} did not finish: {error}")))?;
    let said = said.await.unwrap_or_default();
    read.map_err(|error| refused(format!("cannot read {name}'s output: {error}")))?;
    if !status.success() {
        let said = String::from_utf8_lossy(&said);
        let said = said.trim();
        let asks = asking == Asking::Never && matches!(route, Route::Ssh { .. }) && asks(status.code(), said);
        let said = if said.is_empty() { String::new() } else { format!(": {said}") };
        let message = format!("{name} could not read the daemon's descriptor ({status}); no token was received{said}");
        return Err(Refused { message, asks });
    }
    serde_json::from_slice(&printed).map_err(|error| {
        // A host of another protocol's shape, such as 0.2's `versions`,
        // still says which version its daemon speaks.
        let declared = serde_json::from_slice::<serde_json::Value>(&printed)
            .ok()
            .and_then(|printed| descriptor_version(printed.get("descriptor")?))
            .filter(|server| !server.compatible(VERSION));
        match declared {
            Some(server) => refused(native::incompatible(VERSION, server)),
            None => refused(format!("an unreadable answer from the daemon's host: {error}")),
        }
    })
}

/// The engine a `--podman` or `--docker` login names.
pub fn engine(podman: bool) -> Engine {
    if podman { Engine::Podman } else { Engine::Docker }
}

/// `scry remote login`: on the daemon's host, the descriptor and a new token
/// as one JSON line on standard output, nothing else.
pub fn remote_login(paths: &Paths, label: &str, start: bool) -> Result<()> {
    if !(1..=128).contains(&label.len()) {
        return Err(Error::Usage("a label is 1 to 128 bytes".into()));
    }
    let descriptor = local(paths, start)?;
    let (credential_id, secret) = mint(label)?;
    let bootstrap = Bootstrap { descriptor, credential_id, secret };
    println!("{}", serde_json::to_string(&bootstrap).expect("a bootstrap serializes"));
    Ok(())
}

/// `scry remote bridge`: one connection's bytes between standard input and
/// output and the daemon's loopback listener, until either side closes.
pub fn remote_bridge(paths: &Paths, start: bool) -> Result<()> {
    let descriptor = local(paths, start)?;
    let address = daemon::url_address(&descriptor.url).ok_or_else(|| failed("the descriptor names no address"))?;
    let tcp = TcpStream::connect_timeout(&address, Duration::from_secs(10))
        .map_err(|error| failed(format!("cannot reach the daemon at {address}: {error}")))?;
    let _ = tcp.set_nodelay(true);
    let mut up = tcp.try_clone().map_err(failed)?;
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut up);
        let _ = up.shutdown(Shutdown::Write);
    });
    let mut down = tcp;
    let mut stdout = std::io::stdout().lock();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let n = match down.read(&mut buffer) {
            Ok(0) | Err(_) => return Ok(()),
            Ok(n) => n,
        };
        if stdout.write_all(&buffer[..n]).and_then(|()| stdout.flush()).is_err() {
            return Ok(());
        }
    }
}

/// A profile name from a destination, container or host: its letters,
/// digits, `.`, `_` and `-`, the rest as `-`.
pub fn default_name(from: &str) -> String {
    let name: String =
        from.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '-' }).take(64).collect();
    let name = name.trim_matches('-').to_string();
    if name.is_empty() { "remote".into() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_commands_are_quoted_for_the_remote_shell() {
        assert_eq!(quote("/opt/scryne/scry"), "/opt/scryne/scry");
        assert_eq!(quote("scry box"), "'scry box'");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote(""), "''");
        let args = ssh_args("box", &["/x y/scry", "remote", "login", "--label", "scry box"], false);
        assert_eq!(args.last().unwrap(), "'/x y/scry' remote login --label 'scry box'");
        assert!(args.contains(&OsString::from("-T")), "no PTY");
        assert!(!args.contains(&OsString::from("BatchMode=yes")));
        let batch = ssh_args("box", &["scry", "remote", "login"], true);
        let at = batch.iter().position(|arg| arg == "BatchMode=yes").expect("BatchMode");
        assert_eq!(batch[at - 1], "-o");
        assert!(at < batch.iter().position(|arg| arg == "box").unwrap(), "an option, before the destination");
    }

    /// What OpenSSH prints when `BatchMode` stops it, and other failures.
    #[test]
    fn a_batch_mode_failure_that_an_answer_would_avoid_asks() {
        let changed = "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\n\
            @    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n\
            Host key for [127.0.0.1]:42517 has changed and you have requested strict checking.\n\
            Host key verification failed.";
        let strict = "No ED25519 host key is known for [127.0.0.1]:42517 and you have requested strict checking.\n\
            Host key verification failed.";
        let revoked = "@       WARNING: REVOKED HOST KEY DETECTED!               @\nHost key verification failed.";
        let asking = [
            "Host key verification failed.",
            "dev@box: Permission denied (publickey).",
            "dev@box: Permission denied (publickey,password).",
            "dev@box: Permission denied (keyboard-interactive).",
        ];
        for said in asking {
            assert!(asks(Some(255), said), "{said}");
            assert!(!asks(Some(1), said), "the remote command's own failure: {said}");
            assert!(!asks(None, said), "a signal: {said}");
        }
        let other = [
            changed,
            strict,
            revoked,
            "ssh: connect to host 127.0.0.1 port 1: Connection refused",
            "ssh: Could not resolve hostname nonexistent.invalid: Name or service not known",
            "kex_exchange_identification: read: Connection reset by peer",
            "Received disconnect from 127.0.0.1 port 22:2: Too many authentication failures",
            "",
        ];
        for said in other {
            assert!(!asks(Some(255), said), "{said}");
        }
    }

    /// `scry tui`'s connection runs the bridge's `ssh` in `BatchMode`, so
    /// it never asks over the screen; `scry` commands' asks in the terminal.
    #[test]
    fn the_bridge_runs_ssh_in_batch_mode_when_asked_to() {
        let route = Route::Ssh { destination: "box".into(), scry: "scry".into() };
        let trust = Trust::Pin { spki_sha256: scryne_protocol::types::Digest([7; 32]) };
        let args = |batch: bool| match endpoint(&route, Some(&trust), false, batch).unwrap().dial {
            Dial::Helper { args, .. } => args,
            Dial::Tcp => panic!("the SSH route dials through ssh"),
        };
        let batch = args(true);
        let at = batch.iter().position(|arg| arg == "BatchMode=yes").expect("BatchMode");
        assert_eq!(batch[at - 1], "-o");
        assert!(at < batch.iter().position(|arg| arg == "box").unwrap(), "an option, before the destination");
        assert_eq!(batch.last().unwrap(), "scry remote bridge");
        assert!(!args(false).contains(&OsString::from("BatchMode=yes")));
    }

    #[test]
    fn exec_runs_without_a_pty_and_only_the_bridge_reads_stdin() {
        let login = exec_args(None, "c1", false, &["scry", "remote", "login"]);
        assert_eq!(login, ["exec", "c1", "scry", "remote", "login"].map(OsString::from));
        let bridge = exec_args(Some("dev"), "c1", true, &["scry", "remote", "bridge"]);
        assert_eq!(bridge, ["exec", "-i", "--user", "dev", "c1", "scry", "remote", "bridge"].map(OsString::from));
    }

    #[test]
    fn options_are_refused_where_a_name_belongs() {
        assert!(operand("container", "-v").is_err());
        assert!(operand("container", "").is_err());
        assert!(operand("container", "scryned").is_ok());
    }

    #[test]
    fn default_names() {
        assert_eq!(default_name("dev@box.lan"), "dev-box.lan");
        assert_eq!(default_name("@@"), "remote");
        assert_eq!(default_name(&"x".repeat(80)).len(), 64);
    }
}
