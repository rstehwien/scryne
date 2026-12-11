//! An agent's or shell's own commands: Rename agent or shell…, Move to
//! project…, End agent or shell…, Resume agent or shell and Remove agent or
//! shell, on a navigator row, `No project`'s included, an attention item or
//! a focused terminal.
//!
//! What each session state offers ([`App::check_session`]): a running one
//! is renamed, moved and ended, after a question; an exited or lost one is
//! renamed, moved, resumed and removed. Rename sets the name rows and tabs
//! show (`terminal.rename`); an empty name restores the automatic one.
//! Move to project… picks another project of the workspace
//! (`session.move`). Resume starts a new session with its profile's resume
//! rule (`terminal.resume`, `auto`), whose view opens as a new agent's or
//! shell's does. Remove clears the session and its kept screen
//! (`terminal.remove`), closing its views here.
//!
//! Each change is a [`Call`] the workspace's connection worker carries
//! ([`carry`], the only I/O here); its outcome comes back as
//! [`Update::Session`].
//!
//! [`Update::Session`]: super::model::Update::Session

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use scryne_protocol::rows::NAME_BYTES;
use scryne_protocol::types::{Id, Revision};
use serde_json::{Value, json};

use super::app::{App, Effect, Hit, Overlay, Pick};
use super::attachments::{Ended, mutate};
use super::commands::{Cmd, Item, Target};
use super::editing::{Answer, Ask, choice_dialog};
use super::layout::Role as Routed;
use super::link::Command;
use super::model::field;
use super::palette::Choice;
use super::panels::{ProjectRef, Resource};
use super::style::Role;
use crate::native::Session;

/// Rename agent or shell…'s prompt: the session and the name typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renaming {
    pub workspace: String,
    pub session: Id,
    /// The name shown when the prompt opened.
    pub was: String,
    pub name: String,
    /// Why the name was refused.
    pub reason: Option<String>,
}

impl Renaming {
    pub fn paste(&mut self, text: &str) {
        self.name.extend(text.chars().filter(|c| !c.is_control()));
        self.reason = None;
    }
}

/// A session change for the daemon; `name` is the session's shown name,
/// for the outcome's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Work {
    /// A pinned name, or `None` for the automatic one.
    Rename {
        session: Id,
        name: String,
        revision: Revision,
        label: Option<String>,
    },
    /// To `project`, called `to`.
    Move {
        session: Id,
        name: String,
        revision: Revision,
        project: Id,
        to: String,
    },
    End {
        session: Id,
        name: String,
        revision: Revision,
    },
    Resume {
        session: Id,
        name: String,
    },
    Remove {
        session: Id,
        name: String,
        revision: Revision,
    },
}

impl Work {
    /// The command it carries out, for a failure's words.
    fn command(&self) -> Cmd {
        match self {
            Self::Rename { .. } => Cmd::RenameSession,
            Self::Move { .. } => Cmd::MoveSession,
            Self::End { .. } => Cmd::EndSession,
            Self::Resume { .. } => Cmd::ResumeSession,
            Self::Remove { .. } => Cmd::RemoveSession,
        }
    }

    pub fn session(&self) -> &Id {
        match self {
            Self::Rename { session, .. }
            | Self::Move { session, .. }
            | Self::End { session, .. }
            | Self::Resume { session, .. }
            | Self::Remove { session, .. } => session,
        }
    }

    /// The method and its parameters, without the operation fields.
    pub fn call(&self) -> (&'static str, Value) {
        match self {
            Self::Rename { session, revision, label, .. } => {
                ("terminal.rename", json!({"sessionId": session, "expectedRevision": revision, "label": label}))
            }
            Self::Move { session, revision, project, .. } => {
                ("session.move", json!({"sessionId": session, "expectedRevision": revision, "projectId": project}))
            }
            Self::End { session, revision, .. } => {
                ("terminal.end", json!({"sessionId": session, "expectedRevision": revision, "force": false}))
            }
            Self::Resume { session, .. } => ("terminal.resume", json!({"sessionId": session, "mode": "auto"})),
            Self::Remove { session, revision, .. } => {
                ("terminal.remove", json!({"sessionId": session, "expectedRevision": revision}))
            }
        }
    }
}

/// A change the TUI asked a worker for, by request number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub request: u64,
    pub work: Work,
}

/// Carries out a session change on the worker's session: the session a
/// resume started, or why it failed. A lost connection ends the attempt,
/// as every worker call does.
pub async fn carry(session: &mut Session, work: &Work) -> Result<Result<Option<Id>, String>, Ended> {
    let (method, params) = work.call();
    let outcome = mutate(session, method, params).await?;
    Ok(outcome.and_then(|value| match work {
        Work::Resume { .. } => value
            .as_ref()
            .and_then(|value| value.get("sessionId"))
            .and_then(Value::as_str)
            .and_then(|id| Id::new(id).ok())
            .map(Some)
            .ok_or_else(|| "the daemon's reply named nothing it started".into()),
        _ => Ok(None),
    }))
}

/// Whether a session's state has ended: exited or lost.
fn ended(state: &str) -> bool {
    matches!(state, "exited" | "lost")
}

impl App {
    /// The session a command targets, and its shown name and state.
    fn targeted(&self, target: &Target) -> Option<(String, Id, String, String)> {
        let Item::Session { workspace, session, .. } = &target.item else { return None };
        let space = self.workspace(workspace)?;
        let row = space.row("session", session)?;
        let state = field(row, "state").unwrap_or("unknown").to_string();
        Some((workspace.clone(), session.clone(), space.session_name(row), state))
    }

    /// Why a session command cannot run on `target` now. `Needs::Session`
    /// has found the session.
    pub(in crate::tui) fn check_session(&self, cmd: Cmd, target: &Target) -> Result<(), String> {
        let Some((workspace, session, _, state)) = self.targeted(target) else {
            return Err("select an agent or shell first".into());
        };
        let space = self.workspace(&workspace).ok_or("the workspace is gone")?;
        if space.hidden {
            return Err(format!("{workspace} is gone; choose the target again"));
        }
        if !space.live() {
            return Err(format!("{workspace} is not connected"));
        }
        match cmd {
            Cmd::EndSession if ended(&state) => Err(format!("it is not running: it {state}")),
            Cmd::EndSession if state == "ending" => Err("it is ending already".into()),
            Cmd::ResumeSession | Cmd::RemoveSession if !ended(&state) => {
                Err(format!("it is still running; {} first", Cmd::EndSession.meta().label))
            }
            Cmd::MoveSession => {
                let from = space.project_of(&session);
                if space.projects().iter().any(|project| Some(&project.id) != from.as_ref()) {
                    Ok(())
                } else {
                    Err(format!("{workspace} has no other project to move it to"))
                }
            }
            _ => Ok(()),
        }
    }

    /// Rename agent or shell…, Move to project…, End agent or shell…,
    /// Resume agent or shell or Remove agent or shell on a checked target.
    pub(in crate::tui) fn session_command(&mut self, cmd: Cmd, target: Target) -> Vec<Effect> {
        let Some((workspace, session, name, _)) = self.targeted(&target) else { return Vec::new() };
        match cmd {
            Cmd::RenameSession => {
                let renaming = Renaming { workspace, session, was: name.clone(), name, reason: None };
                self.open_overlay(Overlay::RenameSession(Box::new(renaming)));
            }
            Cmd::MoveSession => self.move_picker_for(&workspace, &session, &name, target),
            Cmd::EndSession => self.ask_end(&workspace, &session, &name),
            Cmd::ResumeSession => return self.resume(&workspace, &session, &name),
            Cmd::RemoveSession => {
                let revision = self.revision_of(&workspace, &session);
                if let Some(revision) = revision {
                    return self.send_session(&workspace, Work::Remove { session, name, revision });
                }
            }
            _ => {}
        }
        Vec::new()
    }

    fn revision_of(&self, workspace: &str, session: &Id) -> Option<Revision> {
        self.workspace(workspace).and_then(|space| space.row("session", session)).map(|row| row.revision.clone())
    }

    fn send_session(&mut self, workspace: &str, work: Work) -> Vec<Effect> {
        let Some(index) = self.workspaces().iter().position(|space| space.name == workspace && !space.hidden) else {
            self.notify(format!("{}: {workspace} is gone", work.command().meta().label));
            return Vec::new();
        };
        let request = self.new_request();
        vec![Effect::Link(index, Command::Session(Call { request, work }))]
    }

    /// The workspace's other projects, to move the session to.
    fn move_picker_for(&mut self, workspace: &str, session: &Id, name: &str, target: Target) {
        let Some(space) = self.workspace(workspace) else { return };
        let from = space.project_of(session);
        let choices = space
            .projects()
            .into_iter()
            .filter(|project| Some(&project.id) != from.as_ref())
            .map(|project| {
                let pick = Pick::MoveSession {
                    workspace: workspace.to_string(),
                    session: session.clone(),
                    project: project.id.clone(),
                };
                Choice::new(space.project_name(&project.id), pick)
            })
            .collect();
        let now = from.map_or_else(|| "No project".to_string(), |project| space.project_name(&project));
        let scope = format!("Projects of {workspace} · {name} is in {now}");
        self.open_overlay(Overlay::Picker(
            Box::new(super::palette::Picker::new(Cmd::MoveSession.meta().label, scope, choices)),
            target,
        ));
    }

    /// Move to project…, chosen.
    pub(in crate::tui) fn move_session(&mut self, workspace: &str, session: &Id, project: &Id) -> Vec<Effect> {
        let Some(space) = self.workspace(workspace) else { return Vec::new() };
        let Some(row) = space.row("session", session) else {
            self.notify(format!("{}: it is gone", Cmd::MoveSession.meta().label));
            return Vec::new();
        };
        let work = Work::Move {
            session: session.clone(),
            name: space.session_name(row),
            revision: row.revision.clone(),
            project: project.clone(),
            to: space.project_name(project),
        };
        self.send_session(workspace, work)
    }

    fn ask_end(&mut self, workspace: &str, session: &Id, name: &str) {
        let Some(revision) = self.revision_of(workspace, session) else { return };
        let answer = Answer::EndSession { workspace: workspace.to_string(), session: session.clone(), revision };
        self.open_overlay(Overlay::Ask(Box::new(Ask {
            title: format!("End {name}?"),
            lines: vec![
                format!("Its process in {workspace} is ended, as closing its terminal would end it."),
                "Its last screen stays: Resume agent or shell starts it again, and Remove agent or shell clears it."
                    .into(),
            ],
            choices: vec![('e', "End".into(), answer), ('c', "Cancel".into(), Answer::Cancel)],
        })));
    }

    /// End agent or shell…, confirmed.
    pub(in crate::tui) fn end_session(&mut self, workspace: &str, session: &Id, revision: Revision) -> Vec<Effect> {
        let name = self
            .workspace(workspace)
            .and_then(|space| space.row("session", session).map(|row| space.session_name(row)))
            .unwrap_or_else(|| session.as_str().to_string());
        self.notify(format!("Ending {name}…"));
        self.send_session(workspace, Work::End { session: session.clone(), name, revision })
    }

    /// Resume agent or shell: its view opens where a new one of its kind
    /// would, once the workspace starts it.
    fn resume(&mut self, workspace: &str, session: &Id, name: &str) -> Vec<Effect> {
        let Some(space) = self.workspace(workspace) else { return Vec::new() };
        let Some(row) = space.row("session", session) else { return Vec::new() };
        let role = if space.is_agent(row) { Routed::Agent } else { Routed::Terminal };
        let home = space
            .project_of(session)
            .map(|project| ProjectRef { workspace: workspace.to_string(), project: project.as_str().to_string() });
        let effects = self.send_session(workspace, Work::Resume { session: session.clone(), name: name.to_string() });
        if let Some(Effect::Link(_, Command::Session(call))) = effects.first() {
            self.expect_session(call.request, workspace.to_string(), role, home);
            self.notify(format!("Resuming {name}…"));
        }
        effects
    }

    /// Rename agent or shell…'s keys.
    pub(in crate::tui) fn rename_session_key(&mut self, mut renaming: Renaming, key: KeyEvent) -> Vec<Effect> {
        match key.code {
            KeyCode::Esc => return Vec::new(),
            KeyCode::Enter => return self.submit_session_name(renaming),
            KeyCode::Backspace => {
                renaming.name.pop();
                renaming.reason = None;
            }
            KeyCode::Char(c) if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                renaming.paste(&c.to_string());
            }
            _ => {}
        }
        self.open_overlay(Overlay::RenameSession(Box::new(renaming)));
        Vec::new()
    }

    fn submit_session_name(&mut self, mut renaming: Renaming) -> Vec<Effect> {
        let typed = renaming.name.trim().to_string();
        let Some(space) = self.workspace(&renaming.workspace) else { return Vec::new() };
        let Some(row) = space.row("session", &renaming.session) else {
            self.notify(format!("{}: it is gone", Cmd::RenameSession.meta().label));
            return Vec::new();
        };
        let pinned = field(row, "label").filter(|label| !label.is_empty());
        let label = (!typed.is_empty()).then_some(typed);
        // The name it shows already, pinned or not: nothing to change.
        if label.as_deref() == pinned || (pinned.is_none() && label.as_deref() == Some(renaming.was.as_str())) {
            return Vec::new();
        }
        if label.as_ref().is_some_and(|label| label.len() > NAME_BYTES) {
            renaming.reason = Some(format!("a name is at most {NAME_BYTES} bytes"));
            self.open_overlay(Overlay::RenameSession(Box::new(renaming)));
            return Vec::new();
        }
        let work = Work::Rename {
            session: renaming.session.clone(),
            name: renaming.was.clone(),
            revision: row.revision.clone(),
            label,
        };
        self.send_session(&renaming.workspace, work)
    }

    /// How a session change the TUI asked for ended.
    pub fn session_done(&mut self, workspace: usize, request: u64, work: &Work, outcome: Result<Option<Id>, String>) {
        let Some(space) = self.workspaces().get(workspace) else { return };
        let name = space.name.clone();
        let outcome = match outcome {
            Ok(started) => started,
            Err(why) => {
                if let Work::Resume { .. } = work {
                    self.created(request, Err(why.clone()));
                }
                self.notify(format!("{}: {why}", work.command().meta().label));
                return;
            }
        };
        match work {
            Work::Rename { name: was, label: Some(label), .. } => self.notify(format!("Renamed {was} to {label}")),
            Work::Rename { name: was, label: None, .. } => {
                // The row this client has may not show the change yet.
                self.notify(format!("{was} has its automatic name again"));
            }
            Work::Move { name: moved, to, .. } => self.notify(format!("Moved {moved} to {to}")),
            Work::End { name: gone, .. } => self.notify(format!("Ended {gone}; Resume agent or shell starts it again")),
            Work::Resume { name: resumed, .. } => {
                if let Some(started) = outcome {
                    self.created(request, Ok(started));
                }
                self.notify(format!("Resumed {resumed}"));
            }
            Work::Remove { session, name: removed, .. } => {
                let resource = Resource::Session { workspace: name, session: session.as_str().to_string() };
                while let Some(tab) = self.panels().find(&resource) {
                    self.close_tab(tab);
                }
                self.mark_dirty();
                self.notify(format!("Removed {removed} and its kept screen"));
            }
        }
    }

    pub(in crate::tui) fn draw_rename_session(&mut self, renaming: &Renaming, area: Rect, buf: &mut Buffer) {
        let styles = self.styles();
        let dim = styles.of(Role::TextMuted);
        let mut lines = vec![
            Line::from(format!("{} in workspace {}", renaming.was, renaming.workspace)),
            Line::styled(format!("Name: {}▏", renaming.name), styles.of(Role::Input)),
        ];
        if let Some(reason) = &renaming.reason {
            lines.push(Line::from(format!("Not renamed: {reason}")));
        }
        lines.push(Line::styled(
            "Its rows and tabs show it, in every client of the workspace. Empty restores the automatic name.",
            dim,
        ));
        let choices = [('\n', "Rename".to_string()), ('\u{1b}', "Cancel".to_string())];
        let pointer = self.overlay_pointer();
        let title = "Rename agent or shell";
        let (rect, buttons) =
            choice_dialog(area, buf, title, lines, &choices, (self.styles(), self.glyphs().set()), pointer);
        self.record([(rect, Hit::Overlay)]);
        self.record_buttons(buttons);
    }
}

/// The settings file of `scryned` on a host of `platform`, as its user
/// would find it.
pub fn settings_file(platform: &str) -> &'static str {
    if platform.eq_ignore_ascii_case("windows") {
        r"%APPDATA%\scryned\settings.toml"
    } else {
        "~/.config/scryned/settings.toml"
    }
}

/// The launch profile New shell here or New agent here suggests adding:
/// a `[profiles.ID]` table of the settings file.
pub fn example_profile(agent: bool) -> &'static str {
    if agent {
        "[profiles.claude]\nname = \"Claude\"\nkind = \"agent\"\ncommand = \"claude\"\nagent = true"
    } else {
        "[profiles.shell]\nname = \"Shell\"\nkind = \"shell\""
    }
}

/// What the how-to dialog says, before its example entry and after it.
fn how_to_lines(workspace: &str, platform: Option<&str>, agent: bool) -> (Vec<String>, Vec<String>) {
    let (kind, command) = if agent { ("agent", "New agent here") } else { ("shell", "New shell here") };
    let file = platform.map_or_else(
        || format!("{} on Linux and macOS, {} on Windows", settings_file("linux"), settings_file("windows")),
        |platform| settings_file(platform).to_string(),
    );
    let before = vec![
        format!("{workspace} has no {kind} launch profile, so {command} has nothing to start."),
        format!(
            "Add a table like this one to scryned's settings file on {workspace}'s host, \
             {file} (or the file SCRYNED_CONFIG names there), then restart scryned there:"
        ),
        String::new(),
    ];
    let mut after = vec![String::new()];
    if agent {
        after.push(
            "A file with no profiles yet starts with only the default Shell; add it beside the new table to \
             keep it:"
                .to_string(),
        );
        after.extend(example_profile(false).lines().map(String::from));
    }
    (before, after)
}

impl App {
    /// With no launch profile of a kind on `workspace`, New agent here or
    /// New shell here says how to add one: the settings file's path on its
    /// host and an example entry, which Enter copies.
    pub(in crate::tui) fn how_to_add_profile(&mut self, workspace: &str, agent: bool) {
        let Some(space) = self.workspace(workspace) else { return };
        let platform = space.daemon.as_ref().map(|daemon| daemon.platform.as_str());
        let (before, after) = how_to_lines(workspace, platform, agent);
        let example = example_profile(agent);
        let lines = [before, example.lines().map(String::from).collect(), after].concat();
        let copy = Answer::Copy { text: example.to_string(), what: "the example entry".into() };
        self.open_overlay(Overlay::Ask(Box::new(Ask {
            title: if agent { "Add an agent profile" } else { "Add a shell profile" }.into(),
            lines,
            choices: vec![('\n', "Copy example".into(), copy), ('c', "Close".into(), Answer::Cancel)],
        })));
    }
}

/// New agent here's last row: how to add an agent profile on `workspace`'s
/// host, whose daemon runs on `platform` when known.
pub fn add_agent_choice(workspace: &str, platform: Option<&str>) -> Choice<Pick> {
    let file = platform.map_or("its settings.toml", settings_file);
    let mut choice = Choice::new("Add an agent", Pick::Command(Cmd::WorkspaceSettings));
    choice.disabled = Some(format!(
        "add a launch profile with agent = true to scryned's settings file on {workspace}'s host ({file})"
    ));
    choice
}

#[cfg(test)]
mod tests;
