use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::process::ExitCode;

use scryne_protocol::PROTOCOL;
use scryne_protocol::envelope::ENVELOPE_VERSION;
use scryne_transport::launch::{answers, ensure_running, logout_warning};
use scryne_transport::{Handshake, Link, Route, parse_route};
use scryned::cli::{self, VERSION};
use scryned::start::{Started, detach, start};
use scryned::{Config, Daemon};

const USAGE: &str = "usage: scryned <command>

  start                 start the daemon unless one is running
  stop [--yes] [ROUTE]  list the sessions stopping ends, then stop
  version               this binary's version, protocol and envelope
  connect --stdio       carry the protocol over stdin and stdout
  serve [--detached]    run the daemon (start runs it detached)

ROUTE reaches another daemon: --via ARGV... (up to a --), --ssh HOST,
--docker NAME or --podman NAME, with --scryned PATH for the far side.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["start"] => start_command(),
        ["stop", ..] => stop_command(args[1..].to_vec()),
        ["version"] => {
            println!("scryned {VERSION} (build {}), protocol {PROTOCOL}, envelope {ENVELOPE_VERSION}", cli::build());
            Ok(())
        }
        ["connect", "--stdio"] => connect_stdio(),
        ["serve"] => serve(false),
        ["serve", "--detached"] => serve(true),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("scryned: {error}");
            ExitCode::FAILURE
        }
    }
}

fn start_command() -> io::Result<()> {
    let config = Config::from_env();
    match start(&config, &std::env::current_exe()?)? {
        Started::Running => println!("scryned is running on {}", config.socket().display()),
        Started::Started => println!("scryned started on {}", config.socket().display()),
    }
    if let Some(warning) = logout_warning(config.uid) {
        eprintln!("scryned: warning: {warning}");
    }
    Ok(())
}

fn stop_command(args: Vec<String>) -> io::Result<()> {
    let (route, rest) = parse_route(args).map_err(io::Error::other)?;
    let yes = match rest.as_slice() {
        [] => false,
        [yes] if yes == "--yes" => true,
        _ => return Err(io::Error::other(format!("unexpected arguments: {}\n\n{USAGE}", rest.join(" ")))),
    };
    if route == Route::Local && !answers(&Config::from_env().socket()) {
        println!("scryned is not running");
        return Ok(());
    }
    let identity = cli::identity("scryned");
    let mut link = match Link::handshake(&route, &[], identity.clone(), cli::WAIT).map_err(io::Error::other)? {
        Handshake::Welcomed(link) => link,
        Handshake::Refused(_, refuse) => return Err(io::Error::other(cli::refusal(&identity, &refuse, &route))),
    };
    scryne_transport::stop(&mut link, yes, &mut io::stdin().lock(), &mut io::stdout()).map_err(io::Error::other)?;
    Ok(())
}

/// The far end of a command transport (spec 011 R6.2): starts the daemon if
/// none answers, then copies bytes between stdio and its socket.
fn connect_stdio() -> io::Result<()> {
    let socket = Config::from_env().socket();
    ensure_running(&socket, &std::env::current_exe()?)?;
    let stream = UnixStream::connect(&socket)?;
    // Unbuffered, so each read is passed on at once.
    let mut stdin = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let mut stdout = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    let mut to_daemon = stream.try_clone()?;
    std::thread::spawn(move || {
        let _ = pass_on(&mut stdin, &mut to_daemon);
        let _ = to_daemon.shutdown(std::net::Shutdown::Write);
    });
    let mut from_daemon = stream;
    pass_on(&mut from_daemon, &mut stdout)
}

/// Copies until `from` ends, writing each read as it arrives. Not
/// `io::copy`: on Linux it splices between a pipe and a socket, which can
/// hold the pipe while it waits for more, and a protocol stream never
/// fills a buffer.
fn pass_on(from: &mut impl io::Read, to: &mut impl io::Write) -> io::Result<()> {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match from.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => to.write_all(&buf[..n])?,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

fn serve(detached: bool) -> io::Result<()> {
    let config = Config::from_env();
    if detached {
        detach(&config)?;
    }
    let daemon = Daemon::new(config)?;
    let listener = daemon.bind()?;
    daemon.serve(&listener)
}
