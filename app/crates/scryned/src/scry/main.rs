//! `scry`, the command-line client (spec 011 R8).

mod attach;
mod replies;

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use scryne_protocol::{Level, Meta, PROTOCOL, Reply, Request, SessionCreate, SessionInfo, Setup, Size, Status};
use scryne_transport::launch::{answers, ensure_running};
use scryne_transport::{Handshake, Link, Route, list_sessions, parse_route, runtime_dir, session_line, socket_path};
use scryned::cli::{self, VERSION, WAIT};
use uuid::Uuid;

const USAGE: &str = "usage: scry <command> [ROUTE]

  ls                          list sessions
  new [--cwd DIR] -- ARGV     create a session and print its ID
  attach ID                   attach this terminal as controller; Ctrl+] detaches
  stop [--yes]                list the sessions stopping ends, then stop scryned
  version                     this scry's version and its daemon's
  retire                      retire a scryned of another protocol level

ROUTE reaches another daemon: --via ARGV... (up to a --), --ssh HOST,
--docker NAME or --podman NAME, with --scryned PATH for the far side.
Without one, scry uses this machine's scryned, starting it if needed.";

/// A failure to report, or a usage error.
enum Failure {
    Usage(String),
    Error(String),
}

impl<E: std::error::Error> From<E> for Failure {
    fn from(error: E) -> Self {
        Self::Error(error.to_string())
    }
}

type Result<T> = std::result::Result<T, Failure>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("scry: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Error(message)) => {
            eprintln!("scry: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<()> {
    let (route, rest) = parse_route(args).map_err(|error| Failure::Usage(error.to_string()))?;
    let words: Vec<&str> = rest.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["ls"] => ls(&route),
        ["new", options @ ..] => new(&route, options),
        ["attach", id] => attach_command(&route, id),
        ["stop"] => stop(&route, false),
        ["stop", "--yes"] => stop(&route, true),
        ["version"] => version(&route),
        ["retire"] => retire(&route),
        [] => Err(Failure::Usage("no command".into())),
        _ => Err(Failure::Usage(format!("unknown command: {}", rest.join(" ")))),
    }
}

fn local_socket() -> std::path::PathBuf {
    socket_path(&runtime_dir(), PROTOCOL.level())
}

/// A welcomed link over `route`; locally, the daemon is started first.
fn connect(route: &Route) -> Result<Link> {
    if *route == Route::Local {
        ensure_running(&local_socket(), &cli::sibling_scryned())?;
    }
    let identity = cli::identity("scry");
    match Link::handshake(route, &[], identity.clone(), WAIT)? {
        Handshake::Welcomed(link) => Ok(link),
        Handshake::Refused(_, refuse) => Err(Failure::Error(cli::refusal(&identity, &refuse, route))),
    }
}

fn sessions(link: &mut Link) -> Result<Vec<SessionInfo>> {
    match link.request(Request::SessionList {}, WAIT)? {
        Reply::Sessions(sessions) => Ok(sessions),
        _ => Err(Failure::Error("session.list gave another reply".into())),
    }
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Unknown => "unknown",
        Status::Working => "working",
        Status::NeedsPermission => "needs-permission",
        Status::NeedsInput => "needs-input",
        Status::NeedsAuth => "needs-auth",
        Status::Done => "done",
        Status::Error => "error",
        Status::Idle => "idle",
        Status::Exited => "exited",
    }
}

fn ls(route: &Route) -> Result<()> {
    let mut link = connect(route)?;
    let mut out = io::stdout().lock();
    for session in sessions(&mut link)? {
        let line = session_line(session.session_id, session.pid, &session.argv, &session.meta);
        writeln!(out, "{line}  {}", status_name(session.status.state))?;
    }
    Ok(())
}

fn new(route: &Route, options: &[&str]) -> Result<()> {
    let (cwd, argv) = match options {
        ["--cwd", dir, "--", argv @ ..] => (Some((*dir).to_string()), argv),
        ["--", argv @ ..] => (None, argv),
        _ => return Err(Failure::Usage("new takes [--cwd DIR] -- ARGV".into())),
    };
    if argv.is_empty() {
        return Err(Failure::Usage("new needs a command after --".into()));
    }
    // A local session starts where scry runs; a remote one where its
    // daemon does, unless --cwd says otherwise.
    let cwd = cwd.or_else(|| {
        (*route == Route::Local).then(|| std::env::current_dir().ok().map(|dir| dir.display().to_string())).flatten()
    });
    let size = attach::terminal_size().unwrap_or(Size { cols: 80, rows: 24 });
    let request = SessionCreate {
        session_id: Uuid::new_v4(),
        argv: argv.iter().map(|arg| (*arg).to_string()).collect(),
        cwd,
        env: std::collections::BTreeMap::new(),
        size,
        watch: Vec::new(),
        setup: Setup::default(),
        meta: Meta::new(),
    };
    let mut link = connect(route)?;
    match link.request(Request::SessionCreate(request), WAIT)? {
        Reply::Session(info) => println!("{}", info.session_id),
        _ => return Err(Failure::Error("session.create gave another reply".into())),
    }
    Ok(())
}

fn attach_command(route: &Route, id: &str) -> Result<()> {
    let mut link = connect(route)?;
    // A unique prefix of an ID will do.
    let session_id = if let Ok(id) = Uuid::parse_str(id) {
        id
    } else {
        let matching: Vec<Uuid> = sessions(&mut link)?
            .iter()
            .map(|session| session.session_id)
            .filter(|session_id| session_id.to_string().starts_with(id))
            .collect();
        match matching.as_slice() {
            [one] => *one,
            [] => return Err(Failure::Error(format!("no session {id}"))),
            _ => return Err(Failure::Error(format!("{id} names more than one session"))),
        }
    };
    let ended = attach::attach(&mut link, session_id)?;
    eprintln!("scry: {ended}");
    Ok(())
}

fn stop(route: &Route, yes: bool) -> Result<()> {
    if *route == Route::Local && !answers(&local_socket()) {
        println!("scryned is not running");
        return Ok(());
    }
    let identity = cli::identity("scry");
    let mut link = match Link::handshake(route, &[], identity.clone(), WAIT)? {
        Handshake::Welcomed(link) => link,
        Handshake::Refused(_, refuse) => return Err(Failure::Error(cli::refusal(&identity, &refuse, route))),
    };
    scryne_transport::stop(&mut link, yes, &mut io::stdin().lock(), &mut io::stdout())?;
    Ok(())
}

fn version(route: &Route) -> Result<()> {
    println!("scry {VERSION} (build {}), protocol {PROTOCOL}", cli::build());
    if *route == Route::Local && !answers(&local_socket()) {
        println!("scryned is not running");
        return Ok(());
    }
    let identity = cli::identity("scry");
    match Link::handshake(route, &[], identity.clone(), WAIT)? {
        Handshake::Welcomed(link) => {
            let welcome = link.welcome();
            let daemon = &welcome.daemon;
            println!(
                "scryned {} (build {}), protocol {}, on {}; agreed protocol {}",
                daemon.version, daemon.build, daemon.protocol, welcome.workspace.host, welcome.protocol
            );
        }
        Handshake::Refused(_, refuse) => {
            let daemon = &refuse.daemon;
            println!(
                "scryned {} (build {}), protocol {}, on {}",
                daemon.version, daemon.build, daemon.protocol, refuse.workspace.host
            );
            println!("{}", cli::refusal(&identity, &refuse, route));
        }
    }
    Ok(())
}

/// Retires the daemons of other levels `route` reaches: locally, every
/// other level's socket in the runtime directory.
fn retire(route: &Route) -> Result<()> {
    let mut retired = 0;
    match route {
        Route::Local => {
            let dir = runtime_dir();
            let mut sockets: Vec<_> = std::fs::read_dir(&dir)
                .map(|entries| entries.filter_map(|entry| Some(entry.ok()?.path())).collect())
                .unwrap_or_default();
            sockets.sort();
            for socket in sockets {
                let level = socket.file_name().and_then(|name| Level::from_socket_name(&name.to_string_lossy()));
                if level.is_some_and(|level| level != PROTOCOL.level())
                    && let Ok(Handshake::Refused(link, refuse)) =
                        Link::handshake_local(&socket, cli::identity("scry"), WAIT)
                {
                    retire_one(link, &refuse, Some(&socket))?;
                    retired += 1;
                }
            }
            if retired == 0 {
                println!("No scryned of another protocol level is running here.");
            }
        }
        Route::Command { .. } => match Link::handshake(route, &[], cli::identity("scry"), WAIT)? {
            Handshake::Refused(link, refuse) => retire_one(link, &refuse, None)?,
            Handshake::Welcomed(link) => {
                let welcome = link.welcome();
                println!(
                    "scryned on {} speaks protocol {}, as this scry does: there is nothing to retire.",
                    welcome.workspace.host, welcome.daemon.protocol
                );
            }
        },
    }
    Ok(())
}

fn retire_one(mut link: Link, refuse: &scryne_protocol::Refuse, socket: Option<&Path>) -> Result<()> {
    let daemon = &refuse.daemon;
    let host = &refuse.workspace.host;
    let at = socket.map(|socket| format!(" ({})", socket.display())).unwrap_or_default();
    let mut out = io::stdout().lock();
    if refuse.sessions.is_empty() {
        writeln!(out, "scryned {} (protocol {}) on {host}{at} has no sessions.", daemon.version, daemon.protocol)?;
    } else {
        let heading = format!("scryned {} (protocol {}) on {host}{at} runs:", daemon.version, daemon.protocol);
        list_sessions(&mut out, &heading, &refuse.sessions)?;
    }
    match link.request(Request::DaemonRetire {}, WAIT)? {
        Reply::Retired { sessions } => writeln!(
            out,
            "Retired it: it takes no new sessions, keeps {sessions} running, and exits after the last ends."
        )?,
        _ => return Err(Failure::Error("daemon.retire gave another reply".into())),
    }
    Ok(())
}
