use std::io;
use std::process::ExitCode;

use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::Time;
use scryned::credentials::Store;
use scryned::launch::{self, Started};
use scryned::paths::Paths;
use scryned::server::{new_id, random32};
use scryned::settings::Settings;
use scryned::{daemon, ops};

const USAGE: &str = "usage: scryned <command>

  serve [--detached]            serve this workspace until stopped
  start                         start a detached daemon unless one answers
  token new --label <text>      mint a token; prints its ID, then its secret
  token list                    list tokens, never their secrets
  token revoke <credentialId>   revoke one token
  token revoke --all            revoke every token
  version                       this binary's version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["version"] => {
            println!("scryned {} (build {})", env!("CARGO_PKG_VERSION"), option_env!("SCRYNE_BUILD").unwrap_or("dev"));
            Ok(())
        }
        ["serve"] => serve(false),
        ["serve", "--detached"] => serve(true),
        ["start"] => start(),
        ["token", rest @ ..] => token(rest),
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

fn serve(detached: bool) -> io::Result<()> {
    let paths = Paths::from_env()?;
    if detached {
        launch::detach(&paths.dirs())?;
    }
    tokio::runtime::Runtime::new()?.block_on(daemon::serve(&paths))
}

fn start() -> io::Result<()> {
    let paths = Paths::from_env()?;
    let exe = std::env::current_exe()?;
    match launch::start(&paths.dirs(), &exe, &|| daemon::answering(&paths).is_some())? {
        Started::Running => println!("scryned is already running"),
        Started::Started => println!("scryned started"),
    }
    if let Some(warning) = launch::logout_warning() {
        eprintln!("scryned: {warning}");
    }
    Ok(())
}

fn store(paths: &Paths) -> io::Result<Store> {
    let settings = Settings::load(&paths.settings)?;
    Store::open(&paths.state, usize::try_from(settings.limits.credentials).unwrap_or(usize::MAX))
}

fn token(args: &[&str]) -> io::Result<()> {
    let paths = Paths::from_env()?;
    let mut store = store(&paths)?;
    match args {
        ["new", "--label", label] if (1..=128).contains(&label.len()) => {
            let id = new_id();
            let now = Time::from_unix_millis((ops::system_clock())());
            let secret = store.issue(id.clone(), label, CredentialSource::Cli, now, random32())?;
            println!("{}\n{secret}", id.as_str());
        }
        ["list"] => {
            for row in store.rows() {
                let state = if row.revoked { "revoked" } else { "live" };
                let source = match row.source {
                    CredentialSource::Cli => "cli",
                    CredentialSource::Issued => "issued",
                };
                println!(
                    "{}\t{}\t{}\t{source}\t{state}",
                    row.credential_id.as_str(),
                    row.created_at.as_str(),
                    row.label
                );
            }
        }
        ["revoke", "--all"] => println!("revoked {}", store.revoke_all()?),
        ["revoke", id] => {
            let id = scryne_protocol::types::Id::new(*id)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not a credential ID"))?;
            store.revoke(&id)?.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such credential"))?;
            println!("revoked {}", id.as_str());
        }
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE)),
    }
    Ok(())
}
