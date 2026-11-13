//! Starting a session from a launch profile: the [`ShellSpec`] a profile
//! resolves to, the command line typed into its shell and when, and the
//! environment every session gets.

use std::{borrow::Cow, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::ShellSpec;
use crate::config::{self, Profile};

/// The profile a session started from, as it was then. Later edits to
/// `settings.jsonc` apply to new sessions only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionProfile {
    pub name: String,
    pub profile: Profile,
}

/// A profile's `command` is typed once the shell has printed something (its
/// prompt) and then been quiet this long...
pub const QUIET: Duration = Duration::from_secs(1);
/// ...and in any case this long after launch.
pub const MAX_WAIT: Duration = Duration::from_secs(5);
/// How often to look again while the shell has printed nothing.
const POLL: Duration = Duration::from_millis(50);

/// The spec for a new session started from the profile `name` in `cwd`. The
/// session gets a fresh id, and a fresh agent session id when its `command`
/// uses `{agent_session}`.
pub fn spec_for(name: &str, profile: &Profile, cwd: PathBuf) -> ShellSpec {
    let mut spec = ShellSpec { cwd: Some(cwd), ..Default::default() };
    // `program` replaces the shell; `shell` is the program and its arguments.
    if let Some(program) = &profile.program {
        spec.program = Some(program.clone());
    } else if let Some((program, args)) = profile.shell.as_deref().and_then(<[String]>::split_first) {
        spec.program = Some(program.clone());
        spec.args = args.to_vec();
    }
    spec.watch.clone_from(&profile.watch);
    if let Some(command) = &profile.command {
        if config::placeholders(command).contains(&"agent_session") {
            spec.agent_session = Some(Uuid::new_v4().to_string());
        }
        spec.command = fill(command, |placeholder| spec.placeholder(placeholder));
    }
    spec.profile = Some(SessionProfile { name: name.to_string(), profile: profile.clone() });
    spec
}

/// What New terminal and the default layout start in `cwd`: the
/// `default_profile`, else the first Terminal-kind profile, else a built-in
/// `$SHELL` session with no profile.
pub fn default_spec(settings: &config::Settings, cwd: PathBuf) -> ShellSpec {
    let named = settings.default_profile.as_deref().and_then(|name| settings.profiles.get_key_value(name));
    let chosen =
        named.or_else(|| settings.profiles.iter().find(|(_, profile)| profile.kind() == config::ProfileKind::Terminal));
    match chosen {
        Some((name, profile)) => spec_for(name, profile, cwd),
        None => ShellSpec { cwd: Some(cwd), ..Default::default() },
    }
}

impl ShellSpec {
    /// A placeholder's value for this session, if it has one.
    pub(crate) fn placeholder(&self, name: &str) -> Option<String> {
        match name {
            "agent_session" => self.agent_session.clone(),
            "cwd" => Some(self.current_dir()?.to_string_lossy().into_owned()),
            "session" => Some(self.session_id.to_string()),
            _ => None,
        }
    }
}

/// `template` with each `{name}` placeholder replaced by `value(name)`,
/// shell-quoted. `None` when a placeholder has no value.
pub fn fill(template: &str, value: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut copied = 0;
    for (span, name) in config::placeholder_spans(template) {
        out.push_str(&template[copied..span.start]);
        out.push_str(&shell_quote(&value(name)?));
        copied = span.end;
    }
    out.push_str(&template[copied..]);
    Some(out)
}

/// `text` as one word for sh, bash, zsh and fish: as it is when every
/// character is safe, else in single quotes. Quotes and backslashes are
/// written outside the quotes (`\'` and `\\`), since fish reads both as
/// escapes inside them. PowerShell (Windows) quotes differently and is not
/// handled.
pub fn shell_quote(text: &str) -> Cow<'_, str> {
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if !text.is_empty() && text.chars().all(safe) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        match c {
            // Close the quotes, write the character escaped, reopen them.
            '\'' => out.push_str(r"'\''"),
            '\\' => out.push_str(r"'\\'"),
            c => out.push(c),
        }
    }
    out.push('\'');
    Cow::Owned(out)
}

/// What every session adds to its environment.
pub fn session_env(spec: &ShellSpec) -> Vec<(String, String)> {
    [
        ("SCRYNE_SESSION_ID", spec.session_id.to_string()),
        ("SCRYNE_PROTOCOL", "1".to_string()),
        ("TERM_PROGRAM", "scryne".to_string()),
        ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION").to_string()),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect()
}

/// The variables to remove from Scryne's own environment: those of `names`
/// that are set, when Scryne was started from inside Claude Code
/// (`CLAUDECODE` is set), else none. A name that cannot be a variable (empty,
/// or with `=` or NUL) is skipped: removing it would panic.
pub fn to_scrub(names: &[String], is_set: impl Fn(&str) -> bool) -> Vec<&str> {
    if !is_set("CLAUDECODE") {
        return Vec::new();
    }
    let valid = |name: &&str| !name.is_empty() && !name.contains(['=', '\0']);
    names.iter().map(String::as_str).filter(valid).filter(|name| is_set(name)).collect()
}

/// How much longer to wait before typing a profile's command, `elapsed`
/// after launch with the last output at `last_output` after launch; `None`
/// when it is time.
pub fn wait_before_typing(elapsed: Duration, last_output: Option<Duration>) -> Option<Duration> {
    let deadline = MAX_WAIT.checked_sub(elapsed).filter(|left| !left.is_zero())?;
    let wait = match last_output {
        Some(output) => QUIET.checked_sub(elapsed.saturating_sub(output)).filter(|left| !left.is_zero())?,
        None => POLL,
    };
    Some(wait.min(deadline))
}

/// What Shift+Enter sends: the profile's `shift_enter`, else `default`
/// (`terminal.shift_enter`).
pub fn shift_enter<'a>(profile: Option<&'a SessionProfile>, default: &'a str) -> &'a str {
    profile.and_then(|p| p.profile.shift_enter.as_deref()).unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::config::{self, ProfileKind};

    fn profiles(text: &str) -> config::Settings {
        let vars = |name: &str| (name == "HOME").then(|| "/home/me".to_string());
        config::parse(text, Path::new("settings.jsonc"), &vars).unwrap()
    }

    #[test]
    fn the_default_session_follows_default_profile_then_the_first_terminal() {
        let name = |text: &str| default_spec(&profiles(text), "/w".into()).profile.map(|p| p.name);
        let both = r#"{ "profiles": { "a": { "command": "agent", "agent": true }, "t": {}, "u": {} } }"#;
        assert_eq!(name(both).as_deref(), Some("t"));
        let named = r#"{ "default_profile": "u", "profiles": { "t": {}, "u": {} } }"#;
        assert_eq!(name(named).as_deref(), Some("u"));
        let agents_only = r#"{ "profiles": { "a": { "command": "agent", "agent": true } } }"#;
        let spec = default_spec(&profiles(agents_only), "/w".into());
        assert_eq!((spec.profile, spec.program, spec.title.as_ref()), (None, None, ""));
        assert_eq!(spec.cwd, Some(PathBuf::from("/w")));
    }

    fn spec(text: &str, name: &str, cwd: &str) -> ShellSpec {
        let settings = profiles(text);
        spec_for(name, &settings.profiles[name], PathBuf::from(cwd))
    }

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("/home/me/src/repo-1"), "/home/me/src/repo-1");
        assert_eq!(shell_quote("a-b_c.d:e,f=g+h@i%j"), "a-b_c.d:e,f=g+h@i%j");
        assert_eq!(shell_quote("dir with space"), "'dir with space'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
        assert_eq!(shell_quote("$HOME;rm -rf ~`x`"), "'$HOME;rm -rf ~`x`'");
        assert_eq!(shell_quote("a\nb"), "'a\nb'");
        assert_eq!(shell_quote("é"), "'é'");
        assert_eq!(shell_quote(""), "''");
        // fish reads `\\` and `\'` inside single quotes as escapes, so a
        // backslash goes outside them too.
        assert_eq!(shell_quote(r"/tmp/odd\"), r"'/tmp/odd'\\''");
        assert_eq!(shell_quote(r"a\\b c"), r"'a'\\''\\'b c'");
    }

    #[test]
    fn placeholders_are_filled_and_quoted() {
        let value = |name: &str| match name {
            "cwd" => Some("/src/my repo".to_string()),
            "session" => Some("0b5e…".to_string()),
            "agent_session" => Some("7c9e6679-7425-40de-944b-e07fc1f90ae7".to_string()),
            _ => None,
        };
        assert_eq!(
            fill("tool --id {agent_session} --dir {cwd}", value).as_deref(),
            Some("tool --id 7c9e6679-7425-40de-944b-e07fc1f90ae7 --dir '/src/my repo'")
        );
        // The shell's `${VAR}`, other braces, and text without placeholders stay.
        assert_eq!(
            fill("echo ${HOME} {print $1} {session}{cwd}", value).as_deref(),
            Some("echo ${HOME} {print $1} '0b5e…''/src/my repo'")
        );
        assert_eq!(fill("plain", value).as_deref(), Some("plain"));
        // A placeholder without a value cannot be filled.
        assert_eq!(fill("x {agent_session}", |_| None), None);
    }

    #[test]
    fn a_terminal_profile_runs_the_login_shell() {
        let s = spec(r#"{ "profiles": { "t": {} } }"#, "t", "/w");
        assert_eq!(s.program, None);
        assert!(s.args.is_empty(), "{:?}", s.args);
        assert_eq!(s.cwd.as_deref(), Some(Path::new("/w")));
        assert_eq!(s.command, None);
        assert_eq!(s.agent_session, None);
        let p = s.profile.unwrap();
        assert_eq!(p.name, "t");
        assert_eq!(p.profile.kind(), ProfileKind::Terminal);
    }

    #[test]
    fn a_given_shell_is_used_as_it_is() {
        let s = spec(r#"{ "profiles": { "f": { "shell": ["~/bin/fish", "-l"] } } }"#, "f", "/w");
        assert_eq!(s.program.as_deref(), Some("/home/me/bin/fish"));
        assert_eq!(s.args, ["-l"]);
    }

    #[test]
    fn a_program_replaces_the_shell() {
        let s = spec(
            r#"{ "profiles": { "tunnel": { "program": "~/bin/tunnel.sh", "watch": [{ "pattern": "Password:" }] } } }"#,
            "tunnel",
            "/w",
        );
        assert_eq!(s.program.as_deref(), Some("/home/me/bin/tunnel.sh"));
        assert!(s.args.is_empty(), "{:?}", s.args);
        assert_eq!(s.command, None);
        assert_eq!(s.watch, [config::WatchRule::new("Password:")]);
    }

    #[test]
    fn a_command_is_filled_for_typing() {
        let s = spec(
            r#"{ "profiles": { "a": { "command": "agent --session-id {agent_session} --tag {session} {cwd}", "agent": true } } }"#,
            "a",
            "/src/my repo",
        );
        let agent = s.agent_session.clone().expect("an agent session id");
        assert!(Uuid::parse_str(&agent).is_ok());
        assert_ne!(agent, s.session_id.to_string());
        assert_eq!(
            s.command.as_deref(),
            Some(format!("agent --session-id {agent} --tag {} '/src/my repo'", s.session_id).as_str())
        );
        // The profile is kept as written, templates and all.
        let kept = s.profile.unwrap().profile.command.unwrap();
        assert!(kept.contains("{agent_session}"));
    }

    #[test]
    fn agent_session_ids_are_made_only_when_used() {
        let s = spec(
            r#"{ "profiles": { "c": { "command": "codex", "resume": "codex resume {agent_session}" } } }"#,
            "c",
            "/w",
        );
        assert_eq!(s.agent_session, None);
        assert_eq!(s.command.as_deref(), Some("codex"));
    }

    #[test]
    fn every_session_is_new() {
        let text = r#"{ "profiles": { "a": { "command": "x {agent_session}" } } }"#;
        let (one, two) = (spec(text, "a", "/w"), spec(text, "a", "/w"));
        assert_ne!(one.session_id, two.session_id);
        assert_ne!(one.agent_session, two.agent_session);
        assert_eq!(one.session_id.get_version_num(), 4);
        assert_ne!(ShellSpec::default().session_id, ShellSpec::default().session_id);
    }

    #[test]
    fn the_environment_names_the_session() {
        let s = ShellSpec::default();
        let env = session_env(&s);
        let get = |name: &str| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        assert_eq!(get("SCRYNE_SESSION_ID"), Some(s.session_id.to_string().as_str()));
        assert_eq!(get("SCRYNE_PROTOCOL"), Some("1"));
        assert_eq!(get("TERM_PROGRAM"), Some("scryne"));
        assert_eq!(get("TERM_PROGRAM_VERSION"), Some(env!("CARGO_PKG_VERSION")));
        assert_eq!(env.len(), 4);
    }

    #[test]
    fn the_scrub_list_applies_only_inside_claude_code() {
        let defaults = config::Settings::default().scrub_parent_agent_env;
        assert_eq!(defaults, config::DEFAULT_SCRUB);
        assert_eq!(to_scrub(&defaults, |_| true), defaults);
        let found = to_scrub(&defaults, |name| name == "CLAUDE_CODE_ENTRYPOINT");
        assert!(found.is_empty(), "{found:?}");
        // Only the variables that are set.
        let set = ["CLAUDECODE", "CLAUDE_CODE_CHILD_SESSION"];
        assert_eq!(to_scrub(&defaults, |name| set.contains(&name)), set);
        let own = profiles(r#"{ "scrub_parent_agent_env": ["CLAUDECODE", "MY_VAR"] }"#).scrub_parent_agent_env;
        assert_eq!(to_scrub(&own, |_| true), ["CLAUDECODE", "MY_VAR"]);
        let found = to_scrub(&[], |_| true);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn names_that_cannot_be_variables_are_not_scrubbed() {
        let names = ["", "A=B", "NUL\0", "OK"].map(String::from);
        assert_eq!(to_scrub(&names, |_| true), ["OK"]);
        // The real environment lookup does not choke on them either.
        assert_eq!(
            to_scrub(&names, |name| name == "CLAUDECODE" || std::env::var_os(name).is_some()),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn typing_waits_for_output_then_a_quiet_second() {
        // Nothing printed yet: look again soon.
        assert_eq!(wait_before_typing(secs(0.0), None), Some(POLL));
        assert_eq!(wait_before_typing(secs(4.99), None), Some(secs(0.01)));
        // A prompt at 0.2 s: type at 1.2 s.
        assert_eq!(wait_before_typing(secs(0.5), Some(secs(0.2))), Some(secs(0.7)));
        assert_eq!(wait_before_typing(secs(1.2), Some(secs(0.2))), None);
        // More output moves it on.
        assert_eq!(wait_before_typing(secs(1.0), Some(secs(0.9))), Some(secs(0.9)));
    }

    #[test]
    fn typing_happens_by_five_seconds_whatever_the_output() {
        assert_eq!(wait_before_typing(secs(5.0), None), None);
        assert_eq!(wait_before_typing(secs(4.6), Some(secs(4.5))), Some(secs(0.4)));
        assert_eq!(wait_before_typing(secs(5.0), Some(secs(4.99))), None);
    }

    #[test]
    fn shift_enter_comes_from_the_profile_else_the_default() {
        let settings = profiles(r#"{ "profiles": { "a": { "shift_enter": "\n" }, "b": {} } }"#);
        let session = |name: &str| SessionProfile { name: name.into(), profile: settings.profiles[name].clone() };
        assert_eq!(shift_enter(Some(&session("a")), "\x1b\r"), "\n");
        assert_eq!(shift_enter(Some(&session("b")), "\x1b\r"), "\x1b\r");
        assert_eq!(shift_enter(None, "\x1b\r"), "\x1b\r");
    }
}
