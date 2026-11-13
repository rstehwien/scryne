//! What a relaunch does with a restored session (spec R5): type a line into
//! its shell, show the "agent not running" banner, or leave a plain shell.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use indexmap::IndexMap;

use crate::config::{self, Profile, ProfileKind, Restore};

use super::{ShellSpec, identity, launch};

/// What the restored session does once its shell is ready.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restored {
    /// A plain shell.
    Shell,
    /// Type this line.
    Type(String),
    /// A plain shell with the "agent not running" banner.
    Banner(Banner),
}

/// The banner at the top of a restored agent session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub button: Button,
    /// What the button types; `None` when nothing can be filled in.
    pub line: Option<String>,
}

/// The banner's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Runs `resume_pick`.
    Resume,
    /// Runs the profile's `command` again.
    Restart,
}

impl Button {
    pub fn label(self) -> &'static str {
        match self {
            Button::Resume => "Resume",
            Button::Restart => "Restart",
        }
    }
}

/// What `spec` does on relaunch, knowing no profiles (see [`decide_with`]). `latest` says whether the session was the
/// most recently focused of those with its cwd and profile, for
/// `resume_latest`. A line that starts the agent afresh from `command` gets
/// `new_id` as its `{agent_session}`, which is also stored in `spec`.
pub fn decide(spec: &mut ShellSpec, latest: bool, new_id: &str) -> Restored {
    decide_with(spec, latest, new_id, &IndexMap::new())
}

/// What `spec` does on relaunch (see [`decide`]). An agent whose session
/// had returned to the shell before quit is not resumed: it gets the
/// banner. A session that was an agent only through its reports, in a
/// shell that is no agent profile's, gets the banner of the first agent
/// profile in `profiles` whose icon is the glyph of the agent's last `app`.
pub fn decide_with(spec: &mut ShellSpec, latest: bool, new_id: &str, profiles: &IndexMap<String, Profile>) -> Restored {
    let Some(profile) = spec.profile.as_ref().map(|p| p.profile.clone()) else {
        return report_only(spec, new_id, profiles);
    };
    match profile.kind() {
        ProfileKind::Terminal => report_only(spec, new_id, profiles),
        // `program`, an agent's included, restarts on its own: there is no
        // shell to type into.
        _ if profile.program.is_some() => Restored::Shell,
        // A typed command is typed again.
        ProfileKind::Program => fill(spec, profile.command.as_deref()).map_or(Restored::Shell, Restored::Type),
        ProfileKind::Agent if profile.resume.is_none() => {
            let line = start(spec, &profile, new_id);
            Restored::Banner(Banner { button: Button::Restart, line })
        }
        ProfileKind::Agent => match profile.restore.unwrap_or(Restore::Resume) {
            Restore::Shell => Restored::Shell,
            _ if spec.was_agent == Some(false) => ask(spec, &profile, new_id),
            Restore::Ask => ask(spec, &profile, new_id),
            Restore::Resume if profile.resume_latest && !latest => ask(spec, &profile, new_id),
            Restore::Resume => {
                let resume = fill(spec, profile.resume.as_deref());
                match (resume, fill(spec, profile.resume_fallback.as_deref())) {
                    (Some(resume), Some(fallback)) if or_works(&spec.resolved_program()) => {
                        Restored::Type(format!("{resume} || {fallback}"))
                    }
                    (Some(resume), _) => Restored::Type(resume),
                    (None, Some(fallback)) => Restored::Type(fallback),
                    (None, None) => ask(spec, &profile, new_id),
                }
            }
        },
    }
}

/// `decide`, applied: a typed line becomes the spec's `command`; the banner
/// is returned for the session to show. Unless a line starts the agent,
/// the spec is marked as no agent (`was_agent`), so the session is none
/// until its banner's button starts one.
pub fn apply(spec: &mut ShellSpec, latest: bool, profiles: &IndexMap<String, Profile>) -> Option<Banner> {
    match decide_with(spec, latest, &Uuid::new_v4().to_string(), profiles) {
        Restored::Shell => {
            spec.was_agent = Some(false);
            None
        }
        Restored::Type(line) => {
            spec.command = Some(line);
            None
        }
        Restored::Banner(banner) => {
            spec.was_agent = Some(false);
            Some(banner)
        }
    }
}

/// A shell that was an agent only through its reports: the banner of the
/// agent profile that has the agent's glyph, else a plain shell.
fn report_only(spec: &mut ShellSpec, new_id: &str, profiles: &IndexMap<String, Profile>) -> Restored {
    let Some(app) = spec.last_app.clone().filter(|_| spec.was_agent == Some(true)) else {
        return Restored::Shell;
    };
    let matching = profiles
        .values()
        .find(|profile| profile.kind() == ProfileKind::Agent && identity::icon_matches_app(profile, &app));
    match matching {
        Some(profile) => ask(spec, &profile.clone(), new_id),
        None => Restored::Shell,
    }
}

/// The banner with Resume: `resume_pick`, else `resume` when it can be
/// filled, else a fresh `command`.
fn ask(spec: &mut ShellSpec, profile: &Profile, new_id: &str) -> Restored {
    let pick = profile.resume_pick.as_deref().or(profile.resume.as_deref());
    let line = fill(spec, pick).or_else(|| start(spec, profile, new_id));
    Restored::Banner(Banner { button: Button::Resume, line })
}

/// The profile's `command`, with `new_id` as a fresh `{agent_session}`.
fn start(spec: &mut ShellSpec, profile: &Profile, new_id: &str) -> Option<String> {
    let command = profile.command.as_deref()?;
    if config::placeholders(command).contains(&"agent_session") {
        spec.agent_session = Some(new_id.to_string());
    }
    fill(spec, Some(command))
}

fn fill(spec: &ShellSpec, template: Option<&str>) -> Option<String> {
    launch::fill(template?, |name| spec.placeholder(name))
}

/// Whether the shell runs `a || b`: bash, zsh and fish.
fn or_works(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    matches!(name.trim_start_matches('-'), "bash" | "zsh" | "fish")
}

/// The sessions in a saved layout that were focused last among those with
/// the same cwd and profile. Ties go to the one saved first. `cwd` maps a
/// saved directory to the one the session restores in.
pub fn latest_sessions(layout: &serde_json::Value, cwd: impl Fn(&str) -> String) -> HashSet<Uuid> {
    let mut best: HashMap<(String, String), (u64, Uuid)> = HashMap::new();
    for_each_spec(layout, |info| {
        let id = info.get("session_id").and_then(|v| serde_json::from_value::<Uuid>(v.clone()).ok());
        let profile = info.get("profile").and_then(|p| p.get("name")).and_then(|n| n.as_str());
        let (Some(id), Some(profile)) = (id, profile) else { return };
        let cwd = cwd(info.get("cwd").and_then(|v| v.as_str()).unwrap_or_default());
        let focused = info.get("last_focused").and_then(|v| v.as_u64()).unwrap_or(0);
        let entry = best.entry((cwd, profile.to_string())).or_insert((focused, id));
        if focused > entry.0 {
            *entry = (focused, id);
        }
    });
    best.into_values().map(|(_, id)| id).collect()
}

/// Calls `visit` with each saved terminal in a layout: every object with a
/// `session_id`.
pub fn for_each_spec(layout: &serde_json::Value, mut visit: impl FnMut(&serde_json::Map<String, serde_json::Value>)) {
    fn walk(value: &serde_json::Value, visit: &mut dyn FnMut(&serde_json::Map<String, serde_json::Value>)) {
        match value {
            serde_json::Value::Object(map) => {
                if map.contains_key("session_id") {
                    visit(map);
                }
                map.values().for_each(|v| walk(v, visit));
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| walk(v, visit)),
            _ => {}
        }
    }
    walk(layout, &mut visit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::SessionProfile;

    fn agent(profile: Profile, agent_session: Option<&str>, shell: &str) -> ShellSpec {
        ShellSpec {
            program: Some(shell.into()),
            cwd: Some("/w".into()),
            agent_session: agent_session.map(str::to_string),
            profile: Some(SessionProfile {
                name: "a".into(),
                profile: Profile { agent: true, command: Some("agent --id {agent_session}".into()), ..profile },
            }),
            ..Default::default()
        }
    }

    fn claude() -> Profile {
        Profile {
            resume: Some("agent --resume {agent_session}".into()),
            resume_fallback: Some("agent --continue".into()),
            ..Default::default()
        }
    }

    fn banner(button: Button, line: &str) -> Restored {
        Restored::Banner(Banner { button, line: Some(line.into()) })
    }

    #[test]
    fn resume_types_the_resume_or_the_fallback() {
        let mut spec = agent(claude(), Some("id1"), "/bin/zsh");
        assert_eq!(decide(&mut spec, true, "new"), Restored::Type("agent --resume id1 || agent --continue".into()));
        // Another shell gets the resume alone.
        let mut spec = agent(claude(), Some("id1"), "/usr/bin/nu");
        assert_eq!(decide(&mut spec, true, "new"), Restored::Type("agent --resume id1".into()));
        assert_eq!(spec.agent_session.as_deref(), Some("id1"));
    }

    #[test]
    fn an_unknown_agent_session_runs_the_fallback_or_asks() {
        let mut spec = agent(claude(), None, "/bin/bash");
        assert_eq!(decide(&mut spec, true, "new"), Restored::Type("agent --continue".into()));
        let no_fallback = Profile { resume_fallback: None, ..claude() };
        let mut spec = agent(no_fallback, None, "/bin/bash");
        // `resume_pick` defaults to `resume`, which cannot be filled: a fresh `command`.
        assert_eq!(decide(&mut spec, true, "new"), banner(Button::Resume, "agent --id new"));
        assert_eq!(spec.agent_session.as_deref(), Some("new"));
    }

    #[test]
    fn ask_shows_the_banner_with_resume_pick() {
        let ask = Profile { restore: Some(Restore::Ask), ..claude() };
        let mut spec = agent(ask.clone(), Some("id1"), "/bin/bash");
        assert_eq!(decide(&mut spec, true, "new"), banner(Button::Resume, "agent --resume id1"));
        let picked = Profile { resume_pick: Some("agent pick".into()), ..ask };
        let mut spec = agent(picked, Some("id1"), "/bin/bash");
        assert_eq!(decide(&mut spec, true, "new"), banner(Button::Resume, "agent pick"));
    }

    #[test]
    fn shell_restores_a_plain_shell() {
        let shell = Profile { restore: Some(Restore::Shell), ..claude() };
        assert_eq!(decide(&mut agent(shell, Some("id1"), "/bin/bash"), true, "new"), Restored::Shell);
    }

    #[test]
    fn resume_latest_resumes_only_the_latest() {
        let codex = Profile {
            resume: Some("codex resume --last".into()),
            resume_latest: true,
            resume_pick: Some("codex resume".into()),
            ..Default::default()
        };
        let mut spec = agent(codex, None, "/bin/bash");
        assert_eq!(decide(&mut spec, true, "new"), Restored::Type("codex resume --last".into()));
        assert_eq!(decide(&mut spec, false, "new"), banner(Button::Resume, "codex resume"));
    }

    #[test]
    fn an_agent_without_resume_offers_restart_with_a_fresh_id() {
        let mut spec = agent(Profile::default(), Some("id1"), "/bin/bash");
        assert_eq!(decide(&mut spec, true, "new"), banner(Button::Restart, "agent --id new"));
        assert_eq!(spec.agent_session.as_deref(), Some("new"));
        // `restore` does not matter without `resume`.
        let mut spec = agent(Profile { restore: Some(Restore::Shell), ..Default::default() }, None, "/bin/bash");
        assert_eq!(decide(&mut spec, true, "new"), banner(Button::Restart, "agent --id new"));
    }

    #[test]
    fn terminal_and_program_sessions_start_again() {
        let mut spec = agent(Profile::default(), None, "/bin/bash");
        let profile = &mut spec.profile.as_mut().unwrap().profile;
        profile.agent = false;
        profile.command = Some("tail -f {cwd}/log".into());
        assert_eq!(decide(&mut spec, true, "new"), Restored::Type("tail -f /w/log".into()));
        spec.profile.as_mut().unwrap().profile.command = None;
        assert_eq!(decide(&mut spec, true, "new"), Restored::Shell);
        spec.profile = None;
        assert_eq!(decide(&mut spec, true, "new"), Restored::Shell);
    }

    #[test]
    fn an_agent_that_returned_to_the_shell_before_quit_gets_the_banner_not_a_resume() {
        let returned = |profile: Profile, was_agent: Option<bool>| {
            let mut spec = ShellSpec { was_agent, ..agent(profile, Some("id1"), "/bin/bash") };
            decide(&mut spec, true, "new")
        };
        let resume = Restored::Type("agent --resume id1 || agent --continue".into());
        assert_eq!(returned(claude(), Some(false)), banner(Button::Resume, "agent --resume id1"));
        assert_eq!(returned(claude(), Some(true)), resume);
        assert_eq!(returned(claude(), None), resume, "a layout from before agents were tracked still resumes");
        let pick = Profile { resume_pick: Some("agent pick".into()), ..claude() };
        assert_eq!(returned(pick, Some(false)), banner(Button::Resume, "agent pick"));
        let plain = Profile { restore: Some(Restore::Shell), ..claude() };
        assert_eq!(returned(plain, Some(false)), Restored::Shell, "a plain shell is what the profile asked for");
        let no_resume = Profile::default();
        assert_eq!(returned(no_resume, Some(false)), banner(Button::Restart, "agent --id new"));
    }

    fn profiles() -> IndexMap<String, Profile> {
        let mut profiles = IndexMap::new();
        let mut add = |name: &str, icon: &str, pick: &str, agent: bool| {
            let profile = Profile {
                agent,
                command: Some(format!("{name} start")),
                icon: Some(icon.into()),
                resume_pick: Some(pick.into()),
                ..Default::default()
            };
            profiles.insert(name.to_string(), profile);
        };
        add("shell-with-claude-icon", "claude", "not an agent", false);
        add("work-claude", "claude", "claude --resume-pick work", true);
        add("other-claude", "claude", "claude --resume-pick other", true);
        add("codex", "codex", "codex resume", true);
        profiles
    }

    #[test]
    fn a_shell_that_was_an_agent_through_its_reports_gets_the_banner_of_the_profile_with_its_glyph() {
        let reported = |profile: Option<Profile>, was_agent: Option<bool>, app: Option<&str>| {
            let mut spec = ShellSpec {
                cwd: Some("/w".into()),
                was_agent,
                last_app: app.map(str::to_string),
                profile: profile.map(|profile| SessionProfile { name: "t".into(), profile }),
                ..Default::default()
            };
            decide_with(&mut spec, true, "new", &profiles())
        };
        let first_claude = banner(Button::Resume, "claude --resume-pick work");
        assert_eq!(reported(None, Some(true), Some("claude")), first_claude, "the first agent profile with the glyph");
        assert_eq!(
            reported(Some(Profile::default()), Some(true), Some("claude")),
            first_claude,
            "in a terminal profile's shell"
        );
        assert_eq!(reported(None, Some(true), Some("codex")), banner(Button::Resume, "codex resume"));
        assert_eq!(reported(None, Some(true), Some("pi")), Restored::Shell, "no profile has that glyph");
        assert_eq!(reported(None, Some(true), None), Restored::Shell, "no app was reported");
        assert_eq!(reported(None, Some(false), Some("claude")), Restored::Shell, "it had returned to the shell");
        assert_eq!(reported(None, None, Some("claude")), Restored::Shell, "an older layout");
        // Applied: the banner shows, and nothing is typed.
        let mut spec = ShellSpec { was_agent: Some(true), last_app: Some("claude".into()), ..Default::default() };
        assert_eq!(apply(&mut spec, true, &profiles()).map(|b| b.button), Some(Button::Resume));
        assert_eq!(spec.command, None);
        assert_eq!(spec.profile, None, "it stays the shell it was");
    }

    #[test]
    fn apply_types_the_line_or_returns_the_banner() {
        let mut spec = agent(claude(), Some("id1"), "/bin/bash");
        assert_eq!(apply(&mut spec, true, &IndexMap::new()), None);
        assert_eq!(spec.command.as_deref(), Some("agent --resume id1 || agent --continue"));
        assert_ne!(spec.was_agent, Some(false), "a typed resume starts the agent");
        let mut spec = agent(Profile { restore: Some(Restore::Ask), ..claude() }, Some("id1"), "/bin/bash");
        assert_eq!(apply(&mut spec, true, &IndexMap::new()).map(|b| b.button), Some(Button::Resume));
        assert_eq!(spec.command, None);
        assert_eq!(spec.was_agent, Some(false), "a banner is no running agent");
        let mut plain = agent(Profile { restore: Some(Restore::Shell), ..claude() }, Some("id1"), "/bin/bash");
        assert_eq!(apply(&mut plain, true, &IndexMap::new()), None);
        assert_eq!(plain.was_agent, Some(false), "nor is a plain shell");
    }

    #[test]
    fn the_latest_session_is_the_last_focused_per_cwd_and_profile() {
        let (a, b, c, d) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let panel = |id: Uuid, cwd: &str, profile: &str, focused: u64| {
            serde_json::json!({ "info": { "session_id": id, "cwd": cwd, "last_focused": focused,
                                          "profile": { "name": profile, "profile": {} } } })
        };
        let (e, f) = (Uuid::new_v4(), Uuid::new_v4());
        // The higher count is saved first, so the order of saving cannot pick it.
        let layout = serde_json::json!({ "dock": { "center": { "children": [
            panel(a, "/w", "codex", 7),
            { "children": [panel(b, "/w", "codex", 3), panel(c, "/x", "codex", 1)] },
            panel(d, "/w", "claude", 0),
            panel(e, "/w", "pi", 2),
            panel(f, "/w", "pi", 2),
            { "info": { "session_id": Uuid::new_v4(), "cwd": "/w" } },
        ] } } });
        let same = |cwd: &str| cwd.to_string();
        assert_eq!(latest_sessions(&layout, same), HashSet::from([a, c, d, e]));
        // A gone directory restores in another: `/x` joins `/w`, where `a` wins.
        let gone = |cwd: &str| if cwd == "/x" { "/w".to_string() } else { cwd.to_string() };
        assert_eq!(latest_sessions(&layout, gone), HashSet::from([a, d, e]));
    }

    #[test]
    fn an_agent_run_as_the_program_restarts_on_its_own() {
        let mut spec = agent(Profile { program: Some("agent".into()), ..claude() }, Some("id1"), "agent");
        spec.profile.as_mut().unwrap().profile.command = None;
        assert_eq!(decide(&mut spec, true, "new"), Restored::Shell);
    }
}
