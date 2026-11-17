//! Stopping a daemon (spec 011 R7.3): list the sessions it will end, then
//! stop it only on `--yes` or a typed confirmation.

use std::io::{self, BufRead, Write};

use scryne_protocol::{CHANGED, Meta, Reply, Request, SessionSummary};
use uuid::Uuid;

use crate::link::{Link, LinkError};

const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// One session as the command line lists it: ID, PID, argv and label.
pub fn session_line(session_id: Uuid, pid: u32, argv: &[String], meta: &Meta) -> String {
    let mut line = format!("{session_id}  pid {pid}  {}", argv.join(" "));
    if let Some(label) = meta.get("label").and_then(|label| label.as_str()).filter(|label| !label.is_empty()) {
        line.push_str("  [");
        line.push_str(label);
        line.push(']');
    }
    line
}

/// Writes `sessions`, one per line, under `heading`.
pub fn list_sessions(out: &mut dyn Write, heading: &str, sessions: &[SessionSummary]) -> io::Result<()> {
    writeln!(out, "{heading}")?;
    for session in sessions {
        writeln!(out, "  {}", session_line(session.session_id, session.pid, &session.argv, &session.meta))?;
    }
    Ok(())
}

/// Lists the sessions stopping the daemon on `link` ends, then stops it
/// when `yes` is set or the line read from `answer` is `yes`. Returns
/// whether it stopped.
pub fn stop(link: &mut Link, yes: bool, answer: &mut dyn BufRead, out: &mut dyn Write) -> Result<bool, LinkError> {
    let host = link.welcome().workspace.host.clone();
    let Reply::Stopping(sessions) = link.request(Request::DaemonStop { confirm: false, sessions: None }, WAIT)? else {
        return Err(LinkError::Disconnected("daemon.stop gave another reply".into()));
    };
    match sessions.len() {
        0 => writeln!(out, "scryned on {host} has no sessions.")?,
        1 => list_sessions(out, &format!("Stopping scryned on {host} ends 1 session:"), &sessions)?,
        n => list_sessions(out, &format!("Stopping scryned on {host} ends {n} sessions:"), &sessions)?,
    }
    if !yes {
        write!(out, "Type yes to stop scryned on {host}: ")?;
        out.flush()?;
        let mut line = String::new();
        answer.read_line(&mut line)?;
        if !line.trim().eq_ignore_ascii_case("yes") {
            writeln!(out, "Not stopped.")?;
            return Ok(false);
        }
    }
    let listed = sessions.iter().map(|session| session.session_id).collect();
    match link.request(Request::DaemonStop { confirm: true, sessions: Some(listed) }, WAIT) {
        Ok(_) => {}
        Err(LinkError::Error(error)) if error.code == CHANGED => {
            writeln!(out, "Not stopped: sessions started since the list. Run stop again to see them.")?;
            return Ok(false);
        }
        Err(error) => return Err(error),
    }
    writeln!(out, "Stopped scryned on {host}.")?;
    Ok(true)
}
