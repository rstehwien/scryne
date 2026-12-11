use std::process::ExitCode;

use clap::Parser;
use scry::cli::{self, Cli};
use scry::run::Error;

/// The stack `scry` runs on. Unoptimized builds give `dispatch`, one arm per
/// command, a frame over 1 MiB, which is all of a Windows main thread's stack.
const STACK_BYTES: usize = 8 * 1024 * 1024;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let worker = std::thread::Builder::new().name("scry".into()).stack_size(STACK_BYTES).spawn(move || cli::run(cli));
    match worker.map(std::thread::JoinHandle::join) {
        Ok(Ok(code)) => code,
        // The panic has already printed its message.
        Ok(Err(_)) => ExitCode::FAILURE,
        Err(error) => Error::Failed(error.to_string()).exit(),
    }
}
