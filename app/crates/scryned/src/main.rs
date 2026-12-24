use std::io;
use std::process::ExitCode;

use scryne_protocol::methods::CredentialSource;
use scryne_protocol::types::Time;
use scryned::cli::{self, Command, Token};
use scryned::credentials::Store;
use scryned::launch::{self, Started};
use scryned::paths::{self, Paths};
use scryned::server::{new_id, random32};
use scryned::settings::Settings;
use scryned::{daemon, ops, service};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let Ok(command) = cli::parse(&args) else {
        eprintln!("{}", cli::USAGE);
        return ExitCode::from(2);
    };
    let result = match command {
        Command::Version => paths::program_version(&|name| std::env::var_os(name)).map(|version| {
            println!("{}", cli::version_line(&version));
        }),
        Command::Serve { detached } => match serve(detached) {
            Err(error) if daemon::AnotherServes::is(&error) => return another_serves(&error),
            other => other,
        },
        Command::Start => start(),
        Command::Service(command) => service(command),
        Command::Token(command) => token(command),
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

/// When another daemon serves the workspace: `scryned serve` exits with
/// its own status, except that a daemon a service manager runs exits
/// successfully, so the manager does not restart it into the same
/// refusal. The manager's definition names the service in
/// `SCRYNED_SERVICE` ([`service::SERVICE_VARIABLE`]).
fn another_serves(error: &io::Error) -> ExitCode {
    if let Some(name) = std::env::var_os(service::SERVICE_VARIABLE).filter(|name| !name.is_empty()) {
        eprintln!("scryned: {error}; the service {} leaves it be", name.to_string_lossy());
        ExitCode::SUCCESS
    } else {
        eprintln!("scryned: {error}");
        ExitCode::from(cli::ANOTHER_SERVES)
    }
}

/// `scryned service`: the systemd user unit, launchd agent or Windows
/// logon task, its commands run, or recorded through the test seam
/// `SCRYNED_TEST_SERVICE`.
fn service(command: cli::Service) -> io::Result<()> {
    use scryned::service::{Manager, Native, Runner, Service};

    let Some(manager) = Manager::native() else {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "scryned service knows no service manager here"));
    };
    let env = |name: &str| std::env::var_os(name);
    let paths = Paths::from_env()?;
    let recorder = service::recorder(&env)?;
    let runner: &dyn Runner = match &recorder {
        Some(recorder) => recorder,
        None => &Native,
    };
    let answering = || daemon::answering(&paths).map(|descriptor| descriptor.url);
    let exe = std::env::current_exe()?;
    let service = Service::from_env(manager, &env, &paths, exe, uid(), runner, &answering)?;
    let lines = match command {
        cli::Service::Install => service.install()?,
        cli::Service::Uninstall => service.uninstall()?,
        cli::Service::Status => service.status()?,
    };
    for line in lines {
        println!("{line}");
    }
    Ok(())
}

/// This user's ID, which launchd's domain names.
#[cfg(unix)]
fn uid() -> u32 {
    service::current_uid()
}

/// Windows has no user ID; the logon task names the account instead.
#[cfg(not(unix))]
fn uid() -> u32 {
    0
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

/// The credential store. Only a new token needs the settings, for the
/// limit: a settings file with an error must not keep a token from being
/// revoked.
fn store(paths: &Paths, command: &Token) -> io::Result<Store> {
    let limit = match command {
        Token::New { .. } => Settings::load(&paths.settings)?.limits.credentials,
        Token::List | Token::Revoke(_) | Token::RevokeAll => Settings::default().limits.credentials,
    };
    Store::open(&paths.state, usize::try_from(limit).unwrap_or(usize::MAX))
}

fn token(command: Token) -> io::Result<()> {
    let paths = Paths::from_env()?;
    let mut store = store(&paths, &command)?;
    match command {
        Token::New { label } => {
            let id = new_id();
            let now = Time::from_unix_millis((ops::system_clock())());
            let secret = store.issue(id.clone(), &label, CredentialSource::Cli, now, random32())?;
            println!("{}\n{secret}", id.as_str());
        }
        Token::List => {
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
        Token::RevokeAll => println!("revoked {}", store.revoke_all()?),
        Token::Revoke(id) => {
            let id = scryne_protocol::types::Id::new(id)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "not a credential ID"))?;
            store.revoke(&id)?.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such credential"))?;
            println!("revoked {}", id.as_str());
        }
    }
    Ok(())
}
