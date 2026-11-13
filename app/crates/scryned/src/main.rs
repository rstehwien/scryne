use std::process::ExitCode;

use scryned::{Config, Daemon};

const USAGE: &str = "usage: scryned serve\n\n  serve   run the daemon in the foreground, logging to stderr";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["serve"] => serve(),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn serve() -> ExitCode {
    let started = Daemon::new(Config::from_env()).and_then(|daemon| Ok((daemon.bind()?, daemon)));
    match started.and_then(|(listener, daemon)| daemon.serve(listener)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("scryned: {error}");
            ExitCode::FAILURE
        }
    }
}
