//! What a new session runs: argv, working directory, environment and the
//! command typed once the program is ready, from a launch profile or an
//! explicit argv, resolved in the daemon's environment.

use std::collections::BTreeMap;
use std::path::PathBuf;

use scryne_protocol::rows::ProfileValue;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Id, Location, Object};
use serde_json::Value;

use crate::names;
use crate::server::{Shared, new_id};

/// A resolved launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    /// Typed, then a carriage return, once the program settles.
    pub command: Option<String>,
    pub agent_conversation_id: Option<String>,
}

/// The command a launch types once the program settles.
#[derive(Clone, Debug)]
pub enum Typed {
    /// The profile's, if it has one.
    Profile,
    /// This one, or nothing.
    Explicit(Option<String>),
}

/// What to launch, before resolution.
pub struct Request<'a> {
    pub session_id: &'a Id,
    pub cwd: &'a Location,
    pub profile: Option<&'a ProfileValue>,
    pub argv: Option<&'a [String]>,
    pub command: &'a Typed,
    pub env: Option<&'a Object>,
}

/// Resolves a launch. Blocking: the environment may still be captured.
pub fn plan(shared: &Shared, request: &Request<'_>) -> Result<Plan, RpcError> {
    let workspace = &shared.workspace;
    if request.cwd.workspace_id != shared.workspace_id {
        return Err(RpcError::app(ErrorKind::NotFound, "The location is in another workspace"));
    }
    let root =
        workspace.root_path(&request.cwd.root_id).ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such root"))?;
    let cwd = names::join(&root, &request.cwd.segments).map_err(RpcError::invalid_params)?;
    if !cwd.is_dir() {
        return Err(RpcError::app(ErrorKind::NotFound, format!("{} is not a directory", names::display(&cwd))));
    }
    let mut env: BTreeMap<String, String> = workspace
        .environment()
        .iter()
        .filter_map(|(name, value)| Some((name.clone().into_string().ok()?, value.clone().into_string().ok()?)))
        .collect();
    env.insert("TERM".into(), "xterm-256color".into());
    env.insert("COLORTERM".into(), "truecolor".into());
    env.insert("TERM_PROGRAM".into(), "scryne".into());
    env.insert("TERM_PROGRAM_VERSION".into(), env!("CARGO_PKG_VERSION").into());
    env.insert("SCRYNE_SESSION_ID".into(), request.session_id.as_str().into());
    let version = scryne_protocol::types::VERSION;
    env.insert("SCRYNE_PROTOCOL".into(), format!("{}.{}", version.major, version.minor));
    for (name, value) in request.env.into_iter().flatten() {
        if let Value::String(value) = value {
            env.insert(name.clone(), value.clone());
        }
    }
    let default_shell = || {
        env.get(if cfg!(windows) { "COMSPEC" } else { "SHELL" })
            .filter(|shell| !shell.is_empty())
            .cloned()
            .unwrap_or_else(|| crate::environment::shell().to_string_lossy().into_owned())
    };
    let mut agent_conversation_id = None;
    let cwd_text = names::display(&cwd);
    let mut substitute = |text: &str| -> String {
        let mut text = text.replace("{cwd}", &cwd_text).replace("{session}", request.session_id.as_str());
        if text.contains("{agent_session}") {
            let id = agent_conversation_id.get_or_insert_with(|| uuid_like(new_id().as_str()));
            text = text.replace("{agent_session}", id);
        }
        text
    };
    let (argv, command) = match (request.profile, request.argv) {
        (_, Some(argv)) => {
            let command = match request.command {
                Typed::Profile => None,
                Typed::Explicit(command) => command.clone(),
            };
            (argv.to_vec(), command)
        }
        (Some(profile), None) => {
            let argv = match &profile.program {
                Some(program) => program.iter().map(|arg| substitute(&expand(arg, &env))).collect(),
                None => vec![profile.shell.as_deref().map_or_else(default_shell, |shell| expand(shell, &env))],
            };
            let command = match request.command {
                Typed::Explicit(command) => command.clone(),
                Typed::Profile => profile.command.clone(),
            };
            (argv, command.map(|command| substitute(&command)))
        }
        (None, None) => return Err(RpcError::invalid_params("exactly one of profileId or argv is required")),
    };
    if argv.is_empty() || argv[0].is_empty() {
        return Err(RpcError::invalid_params("the profile resolves to no program"));
    }
    Ok(Plan { argv, cwd, env, command, agent_conversation_id })
}

/// A UUID-shaped conversation ID from random hex, for agent CLIs that want
/// one.
fn uuid_like(seed: &str) -> String {
    let hex = scryne_protocol::types::Digest::of(seed.as_bytes()).hex();
    format!("{}-{}-4{}-a{}-{}", &hex[..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..32])
}

/// Expands a leading `~` and `$VAR` or `${VAR}` from `env`.
pub fn expand(text: &str, env: &BTreeMap<String, String>) -> String {
    let home = env.get("HOME").or_else(|| env.get("USERPROFILE")).cloned().unwrap_or_default();
    let text = if text == "~" {
        home.clone()
    } else if let Some(rest) = text.strip_prefix("~/") {
        format!("{home}/{rest}")
    } else {
        text.to_string()
    };
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        let braced = chars.peek() == Some(&'{');
        if braced {
            chars.next();
        }
        let mut name = String::new();
        while let Some(&next) = chars.peek() {
            if next.is_ascii_alphanumeric() || next == '_' {
                name.push(next);
                chars.next();
            } else {
                break;
            }
        }
        if braced && chars.peek() == Some(&'}') {
            chars.next();
        }
        if name.is_empty() {
            out.push('$');
        } else {
            out.push_str(env.get(&name).map_or("", String::as_str));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_home_and_variables_from_the_daemon_environment() {
        let env: BTreeMap<String, String> =
            [("HOME", "/home/u"), ("TOOL", "codex")].iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        assert_eq!(expand("~/bin/$TOOL", &env), "/home/u/bin/codex");
        assert_eq!(expand("${TOOL}x $MISSING$", &env), "codexx $");
        assert_eq!(expand("~", &env), "/home/u");
    }

    #[test]
    fn conversation_ids_look_like_uuids() {
        let id = uuid_like("seed");
        assert_eq!(id.len(), 36);
        assert_eq!(id.split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
    }
}
