//! How a client reaches a daemon (spec 011 R6.2, R8): its local socket, or
//! a command whose stdin and stdout carry the protocol, given whole with
//! `--via` or as a shorthand.

use std::fmt;

/// The far side's `scryned` when `--ssh` names none; the remote shell
/// expands `~`.
pub const SSH_SCRYNED: &str = "~/.local/bin/scryned";
/// The far side's `scryned` in a container when `--scryned` names none.
pub const CONTAINER_SCRYNED: &str = "scryned";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// This machine's daemon, on its local socket.
    Local,
    /// A command whose stdin and stdout carry the protocol.
    Command {
        argv: Vec<String>,
        /// The far side's `scryned`, for messages that name it.
        scryned: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteError(pub String);

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RouteError {}

/// The command a shorthand stands for.
fn shorthand(flag: &str, target: &str, scryned: Option<&str>) -> Route {
    // `--ssh`, or else `--docker` or `--podman`.
    let (argv, scryned): (Vec<&str>, &str) = if flag == "--ssh" {
        let scryned = scryned.unwrap_or(SSH_SCRYNED);
        (vec!["ssh", "-T", target, scryned], scryned)
    } else {
        let scryned = scryned.unwrap_or(CONTAINER_SCRYNED);
        (vec![flag.trim_start_matches('-'), "exec", "-i", target, scryned], scryned)
    };
    let argv = argv.into_iter().chain(["connect", "--stdio"]).map(String::from).collect();
    Route::Command { argv, scryned: scryned.into() }
}

/// Takes the route options out of `args`: `--via ARGV…` (every argument up
/// to a `--` or the end), `--ssh HOST`, `--docker NAME`, `--podman NAME`
/// and `--scryned PATH`. Returns the route and the other arguments, in
/// order. Nothing after a `--` that `--via` did not end is an option.
pub fn parse_route(args: impl IntoIterator<Item = String>) -> Result<(Route, Vec<String>), RouteError> {
    let mut args = args.into_iter().peekable();
    let mut rest = Vec::new();
    let mut via: Option<Vec<String>> = None;
    let mut short: Option<(String, String)> = None;
    let mut scryned: Option<String> = None;
    let mut routes = 0;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--" => {
                rest.push(arg);
                rest.extend(args.by_ref());
            }
            "--via" => {
                let mut argv = Vec::new();
                while let Some(next) = args.next_if(|next| next != "--") {
                    argv.push(next);
                }
                if argv.is_empty() {
                    return Err(RouteError("--via needs a command".into()));
                }
                via = Some(argv);
                routes += 1;
            }
            "--ssh" | "--docker" | "--podman" => {
                let target = args.next().ok_or_else(|| RouteError(format!("{arg} needs a name")))?;
                short = Some((arg, target));
                routes += 1;
            }
            "--scryned" => {
                scryned = Some(args.next().ok_or_else(|| RouteError("--scryned needs a path".into()))?);
            }
            _ => rest.push(arg),
        }
    }
    if routes > 1 {
        return Err(RouteError("give one of --via, --ssh, --docker and --podman".into()));
    }
    let route = match (via, short, scryned) {
        (Some(_), _, Some(_)) | (None, None, Some(_)) => {
            return Err(RouteError("--scryned goes with --ssh, --docker or --podman".into()));
        }
        (Some(argv), _, None) => Route::Command { argv, scryned: CONTAINER_SCRYNED.into() },
        (None, Some((flag, target)), scryned) => shorthand(&flag, &target, scryned.as_deref()),
        (None, None, None) => Route::Local,
    };
    Ok((route, rest))
}
