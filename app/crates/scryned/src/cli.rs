//! `scryned`'s command line, parsed apart from running it, so a test can
//! check that every command line the documentation names exists.

use std::fmt;

use scryne_protocol::types::VERSION;

/// What `scryned` prints for a command line it does not take.
pub const USAGE: &str = "usage: scryned <command>

  serve [--detached]            serve this workspace until stopped; exits 3
                                when another daemon serves it
  start                         start a detached daemon unless one answers
  service install               start scryned at login, now too unless one
                                answers: a systemd user unit, a launchd agent
                                or a Windows logon task
  service uninstall             remove that service; on Linux and macOS,
                                stop its daemon too
  service status                whether it is installed and a daemon answers
  token new --label <text>      mint a token; prints its ID, then its secret
  token list                    list tokens, never their secrets
  token revoke <credentialId>   revoke one token
  token revoke --all            revoke every token
  version                       this binary's version and protocol";

/// The status `scryned serve` exits with when another daemon already
/// serves the workspace, unless a service manager runs it
/// ([`crate::service::SERVICE_VARIABLE`]).
pub const ANOTHER_SERVES: u8 = 3;

/// A command `scryned` runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Serve this workspace until stopped, detached from the terminal or
    /// not.
    Serve {
        detached: bool,
    },
    /// Start a detached daemon unless one answers.
    Start,
    Service(Service),
    Token(Token),
    Version,
}

/// The `service` commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    Install,
    Uninstall,
    Status,
}

/// The `token` commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token {
    /// Mint a token with this label, 1 to 128 bytes.
    New {
        label: String,
    },
    List,
    /// Revoke the token with this credential ID, as typed.
    Revoke(String),
    RevokeAll,
}

/// A command line `scryned` does not take; [`USAGE`] says what it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage;

impl fmt::Display for Usage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(USAGE)
    }
}

impl std::error::Error for Usage {}

/// The command `args` name, the program's own name left out.
pub fn parse(args: &[&str]) -> Result<Command, Usage> {
    match args {
        ["version"] => Ok(Command::Version),
        ["serve"] => Ok(Command::Serve { detached: false }),
        ["serve", "--detached"] => Ok(Command::Serve { detached: true }),
        ["start"] => Ok(Command::Start),
        ["service", "install"] => Ok(Command::Service(Service::Install)),
        ["service", "uninstall"] => Ok(Command::Service(Service::Uninstall)),
        ["service", "status"] => Ok(Command::Service(Service::Status)),
        ["token", "new", "--label", label] if (1..=128).contains(&label.len()) => {
            Ok(Command::Token(Token::New { label: (*label).to_string() }))
        }
        ["token", "list"] => Ok(Command::Token(Token::List)),
        ["token", "revoke", "--all"] => Ok(Command::Token(Token::RevokeAll)),
        ["token", "revoke", id] => Ok(Command::Token(Token::Revoke((*id).to_string()))),
        _ => Err(Usage),
    }
}

/// What `scryned version` prints: the program's version, the protocol
/// version it speaks and its build.
pub fn version_line(program_version: &str) -> String {
    let build = option_env!("SCRYNE_BUILD").unwrap_or("dev");
    format!("scryned {program_version} (protocol {VERSION}, build {build})")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `scryned`'s `MAJOR.MINOR` is the protocol version it speaks; only
    /// its `PATCH` is its own.
    #[test]
    fn the_programs_major_and_minor_are_the_protocol_version() {
        let version = env!("CARGO_PKG_VERSION");
        let (major_minor, patch) = version.rsplit_once('.').expect("MAJOR.MINOR.PATCH");
        assert_eq!(major_minor, VERSION.to_string(), "scryned {version} speaks protocol {VERSION}");
        assert!(patch.parse::<u64>().is_ok(), "{version}");
    }

    #[test]
    fn every_command_parses_and_anything_else_is_usage() {
        assert_eq!(parse(&["version"]), Ok(Command::Version));
        assert_eq!(parse(&["serve"]), Ok(Command::Serve { detached: false }));
        assert_eq!(parse(&["serve", "--detached"]), Ok(Command::Serve { detached: true }));
        assert_eq!(parse(&["start"]), Ok(Command::Start));
        assert_eq!(parse(&["service", "install"]), Ok(Command::Service(Service::Install)));
        assert_eq!(parse(&["service", "uninstall"]), Ok(Command::Service(Service::Uninstall)));
        assert_eq!(parse(&["service", "status"]), Ok(Command::Service(Service::Status)));
        assert_eq!(
            parse(&["token", "new", "--label", "laptop"]),
            Ok(Command::Token(Token::New { label: "laptop".into() }))
        );
        assert_eq!(parse(&["token", "list"]), Ok(Command::Token(Token::List)));
        assert_eq!(parse(&["token", "revoke", "--all"]), Ok(Command::Token(Token::RevokeAll)));
        assert_eq!(parse(&["token", "revoke", "cred1"]), Ok(Command::Token(Token::Revoke("cred1".into()))));
        for wrong in [
            &[][..],
            &["serve", "--now"],
            &["token", "new", "--label", ""],
            &["token"],
            &["versions"],
            &["service"],
            &["service", "start"],
        ] {
            assert_eq!(parse(wrong), Err(Usage), "{wrong:?}");
        }
        assert_eq!(parse(&["token", "new", "--label", &"x".repeat(129)]), Err(Usage));
    }

    #[test]
    fn the_version_line_names_the_protocol() {
        let line = version_line("0.3.9");
        assert!(line.starts_with(&format!("scryned 0.3.9 (protocol {VERSION}, build ")), "{line}");
    }
}
