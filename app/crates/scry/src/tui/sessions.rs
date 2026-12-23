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
//! New agent here and New shell here list a workspace's launch profiles,
//! the settings file's first, then the detected ones with the program each
//! resolved to ([`App::profile_choices`]); changed profile rows update an
//! open list. A profile row's menu (right-click, or Shift+F10) offers Copy
//! settings entry, its whole `[profiles.ID]` table ([`settings_entry`]).
//! Detect profiles asks the daemon to look on its login `PATH` again
//! (`profile.detect`), so an agent installed since it started is listed;
//! the status line names what appeared and went ([`detected_text`]). The
//! no-profile dialog offers it beside Edit workspace settings….
//!
//! Each change is a [`Call`] the workspace's connection worker carries
//! ([`carry`], the only I/O here); its outcome comes back as
//! [`Update::Session`].
//!
//! [`Update::Session`]: super::model::Update::Session

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget, Wrap};
use scryne_protocol::rows::NAME_BYTES;
use scryne_protocol::types::{Id, Revision, Row};
use serde_json::{Value, json};

use super::app::{App, Creation, Effect, Hit, Overlay, Pick};
use super::attachments::{Ended, mutate};
use super::chrome;
use super::commands::{Cmd, Item, Target};
use super::editing::{Answer, Ask, choice_dialog};
use super::glyphs::Glyph;
use super::host::Action;
use super::layout::Role as Routed;
use super::link::Command;
use super::model::{Workspace, field};
use super::palette::Choice;
use super::panels::{ProjectRef, Resource};
use super::places::Place;
use super::style::Role;
use crate::native::Session;

/// New agent here's picker.
pub const NEW_AGENT: &str = "New agent here";
/// New shell here's picker.
pub const NEW_SHELL: &str = "New shell here";
/// How New agent here's and New shell here's rows open a profile's menu,
/// as their hint line says.
pub const PROFILE_MENU: &str = "Shift+F10 or right-click: profile menu";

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
    /// Clears a session with nothing to attach to once its resume started
    /// another, so it is not resumed twice. Says nothing.
    Replaced {
        session: Id,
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
            Self::Remove { .. } | Self::Replaced { .. } => Cmd::RemoveSession,
        }
    }

    pub fn session(&self) -> &Id {
        match self {
            Self::Rename { session, .. }
            | Self::Move { session, .. }
            | Self::End { session, .. }
            | Self::Resume { session, .. }
            | Self::Remove { session, .. }
            | Self::Replaced { session, .. } => session,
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
            Self::Remove { session, revision, .. } | Self::Replaced { session, revision } => {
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

/// The resumes asked for and not answered yet.
#[derive(Debug, Default)]
pub struct Resumes {
    /// The workspace and session of each, by request number.
    asked: BTreeMap<u64, (String, Id)>,
    /// Resume all lost agents and shells, while it runs.
    all: Option<All>,
}

/// How Resume all lost agents and shells is going.
#[derive(Debug, Default)]
struct All {
    waiting: BTreeSet<u64>,
    resumed: usize,
    failed: Vec<String>,
    /// Lost agents left alone (see [`App::lost_sessions`]).
    left: usize,
}

impl All {
    /// What the status line says at the end.
    fn text(&self) -> String {
        let mut text = format!("Resumed {}", counted(self.resumed));
        if let Some(first) = self.failed.first() {
            let _ = write!(text, "; {} not resumed: {first}", self.failed.len());
        }
        if self.left > 0 {
            let _ = write!(text, "; {} left lost: the conversation it would continue is open already", self.left);
        }
        text
    }
}

fn counted(count: usize) -> String {
    if count == 1 { "1 agent or shell".into() } else { format!("{count} agents and shells") }
}

/// The conversation resuming an agent would continue, as far as its row
/// tells: the one it recorded, else the latest of its profile in its folder.
/// None for a shell, or an agent whose profile continues none.
fn conversation(space: &Workspace, row: &Row) -> Option<String> {
    if let Some(id) = field(row, "agentConversationId") {
        return Some(id.to_string());
    }
    let profile = Id::new(field(row, "profileId")?).ok()?;
    let rule = space.row("profile", &profile).and_then(|profile| field(profile, "restore"));
    (space.is_agent(row) && rule == Some("resume"))
        .then(|| format!("{} {}", profile.as_str(), row.value.get("cwd").unwrap_or(&Value::Null)))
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

/// Whether the daemon has nothing to attach to for a session: it is lost,
/// or it exited and its last screen was not kept.
pub fn gone(row: &Row) -> bool {
    match field(row, "state") {
        Some("lost") => true,
        Some("exited") => field(row, "history") == Some("unavailable"),
        _ => false,
    }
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
            Cmd::ResumeSession if self.resuming(&workspace, &session) => Err("it is resuming already".into()),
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
            self.resumes_mut().asked.insert(call.request, (workspace.to_string(), session.clone()));
            self.notify(format!("Resuming {name}…"));
        }
        effects
    }

    /// Whether a workspace's session has nothing to attach to.
    fn gone_session(&self, workspace: &str, session: &Id) -> bool {
        self.workspace(workspace).and_then(|space| space.row("session", session)).is_some_and(gone)
    }

    fn close_session_views(&mut self, workspace: &str, session: &Id) {
        let resource = Resource::Session { workspace: workspace.to_string(), session: session.as_str().to_string() };
        while let Some(tab) = self.panels().find(&resource) {
            self.close_tab(tab);
        }
        self.mark_dirty();
    }

    /// Resume or Remove from the view of a session with nothing to attach
    /// to, by its button or, for Resume, Enter. A resume still in flight is
    /// not asked for again.
    pub(in crate::tui) fn gone_view_command(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        let target = self.capture();
        let Item::Session { workspace, session, .. } = &target.item else { return None };
        if !self.gone_session(workspace, session) {
            return None;
        }
        if self.resuming(workspace, session) {
            return Some(Vec::new());
        }
        Some(self.invoke(cmd, target))
    }

    fn resuming(&self, workspace: &str, session: &Id) -> bool {
        self.resumes().asked.values().any(|(name, asked)| name == workspace && asked == session)
    }

    /// The lost sessions of the connected workspaces that Resume all
    /// starts, and how many it leaves: an agent that would continue a
    /// conversation a running session, or a later lost one, has.
    fn lost_sessions(&self) -> (Vec<(String, Id, String)>, usize) {
        let (mut lost, mut left) = (Vec::new(), 0);
        for space in self.workspaces().iter().filter(|space| !space.hidden && space.live()) {
            let mut rows: Vec<&Row> = space.rows_of("session").collect();
            rows.sort_by_key(|row| std::cmp::Reverse(field(row, "startedAt")));
            let mut open: BTreeSet<String> = rows
                .iter()
                .filter(|row| !field(row, "state").is_some_and(ended) || self.resuming(&space.name, &row.id))
                .filter_map(|row| conversation(space, row))
                .collect();
            for row in rows {
                if field(row, "state") != Some("lost") || self.resuming(&space.name, &row.id) {
                    continue;
                }
                if conversation(space, row).is_none_or(|conversation| open.insert(conversation)) {
                    lost.push((space.name.clone(), row.id.clone(), space.session_name(row)));
                } else {
                    left += 1;
                }
            }
        }
        (lost, left)
    }

    /// Why Resume all lost agents and shells cannot run now.
    pub(in crate::tui) fn check_resume_lost(&self) -> Result<(), String> {
        if self.resumes().all.is_some() {
            return Err("they are resuming already".into());
        }
        match self.lost_sessions() {
            (lost, 0) if lost.is_empty() => Err("no agent or shell is lost in a connected workspace".into()),
            (lost, _) if lost.is_empty() => {
                Err("the conversation each lost agent would continue is open already; resume one by itself".into())
            }
            _ => Ok(()),
        }
    }

    /// Resume all lost agents and shells: each one's tab shows its new
    /// session in place; one with no tab gets none. The focus stays.
    pub(in crate::tui) fn resume_lost(&mut self) -> Vec<Effect> {
        let (lost, left) = self.lost_sessions();
        let mut all = All { left, ..All::default() };
        let mut effects = Vec::new();
        self.notify(format!("Resuming {}…", counted(lost.len())));
        for (workspace, session, name) in lost {
            let sent = self.send_session(&workspace, Work::Resume { session: session.clone(), name });
            if let Some(Effect::Link(_, Command::Session(call))) = sent.first() {
                all.waiting.insert(call.request);
                self.resumes_mut().asked.insert(call.request, (workspace, session));
            }
            effects.extend(sent);
        }
        if !all.waiting.is_empty() {
            self.resumes_mut().all = Some(all);
        }
        effects
    }

    /// A resume was answered: whether it was one of Resume all's, which
    /// says how all of them went after the last.
    fn resume_answered(&mut self, request: u64, failed: Option<String>) -> bool {
        self.resumes_mut().asked.remove(&request);
        let Some(all) = self.resumes_mut().all.as_mut() else { return false };
        if !all.waiting.remove(&request) {
            return false;
        }
        match failed {
            Some(why) => all.failed.push(why),
            None => all.resumed += 1,
        }
        if all.waiting.is_empty() {
            let text = all.text();
            self.resumes_mut().all = None;
            self.notify(text);
        }
        true
    }

    /// A workspace's connection went, and the answers to its resumes.
    pub(in crate::tui) fn resumes_lost(&mut self, workspace: &str) {
        let gone: Vec<u64> = self
            .resumes()
            .asked
            .iter()
            .filter(|(_, (name, _))| name == workspace)
            .map(|(request, _)| *request)
            .collect();
        for request in gone {
            self.resume_answered(request, Some(format!("{workspace} went away; look in Projects before trying again")));
        }
    }

    /// The session a resume started takes the place of one with nothing
    /// left to attach to, whose row goes.
    fn replace_session(&mut self, workspace: &str, old: &Id, new: &Id) {
        if !self.gone_session(workspace, old) {
            return;
        }
        let resource =
            |id: &Id| Resource::Session { workspace: workspace.to_string(), session: id.as_str().to_string() };
        self.panels_mut().replace(&resource(old), &resource(new));
        self.mark_dirty();
        if let Some(revision) = self.revision_of(workspace, old) {
            let effects = self.send_session(workspace, Work::Replaced { session: old.clone(), revision });
            for effect in effects {
                self.queue(effect);
            }
        }
    }

    /// The view of a session with nothing to attach to and no screen from
    /// before: what became of it, and Resume and Remove.
    pub(in crate::tui) fn draw_gone(
        &mut self,
        (group, tab): (&str, u64),
        view: &Resource,
        area: Rect,
        buf: &mut Buffer,
    ) {
        let Resource::Session { workspace, session } = view else { return };
        let Ok(session) = Id::new(session) else { return };
        let Some(space) = self.workspace(workspace) else { return };
        let Some(row) = space.row("session", &session) else { return };
        let styles = self.styles().clone();
        let agent = space.is_agent(row);
        let glyph = self.glyphs().get(if agent { Glyph::Agent } else { Glyph::Shell });
        let lost = field(row, "state") == Some("lost");
        let project = space.project_of(&row.id).map_or_else(|| "no project".into(), |id| space.project_name(&id));
        let mut lines = vec![
            Line::styled(format!("{glyph} {}", self.view_label(view)), styles.of(Role::Title)),
            Line::from(format!("{workspace} › {project} · {}", if lost { "lost" } else { "exited" })),
        ];
        lines.truncate(usize::from(area.height));
        for (line, y) in lines.iter().zip(area.y..) {
            buf.set_line(area.x, y, line, area.width);
        }
        let live = space.live();
        let resuming = self.resuming(workspace, &session);
        let (mut x, y) = (area.x, area.y.saturating_add(3));
        if y < area.bottom() {
            let mut hits = Vec::new();
            let mut buttons = vec![("Resume".to_string(), Cmd::ResumeSession), ("Remove".into(), Cmd::RemoveSession)];
            let lost = self.lost_sessions().0.len();
            if lost > 1 {
                buttons.push((format!("Resume all {lost} lost"), Cmd::ResumeLost));
            }
            for (label, cmd) in buttons {
                let at = Rect { x, y, width: chrome::button_width(&label), height: 1 };
                if at.right() > area.right() {
                    break;
                }
                let state = chrome::Button {
                    default: cmd == Cmd::ResumeSession,
                    hovered: self.hovering(at),
                    disabled: !live || resuming,
                    ..chrome::Button::default()
                };
                let drawn = chrome::button(buf, (x, y), &label, None, state, &styles);
                hits.push((drawn, Hit::Gone { group: group.to_string(), tab, cmd }));
                x = at.right().saturating_add(1);
            }
            self.record(hits);
        }
        let what = match (resuming, lost) {
            (true, _) => "Resuming…",
            (false, true) => "Its process ended when the daemon or the machine stopped, and its screen was not kept.",
            (false, false) => "It exited, and its last screen is no longer kept.",
        };
        let how = if agent {
            "Enter resumes it: a new session in the same folder, by its profile's resume rule, which continues the conversation where the agent's CLI can."
        } else {
            "Enter resumes it: a new shell in the same folder."
        };
        let below = Rect { y: area.y.saturating_add(5), height: area.height.saturating_sub(5), ..area };
        let text = vec![Line::from(what), Line::styled(how, styles.of(Role::TextMuted))];
        Paragraph::new(text).wrap(Wrap { trim: false }).render(below, buf);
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
                if let Work::Resume { name: of, .. } = work {
                    self.created(request, Err(why.clone()));
                    if self.resume_answered(request, Some(format!("{of}: {why}"))) {
                        return;
                    }
                }
                // The lost row stays, and Remove agent or shell clears it.
                if let Work::Replaced { .. } = work {
                    return;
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
            Work::Resume { session, name: resumed } => {
                if let Some(started) = outcome {
                    self.replace_session(&name, session, &started);
                    self.created(request, Ok(started));
                }
                if !self.resume_answered(request, None) {
                    self.notify(format!("Resumed {resumed}"));
                }
            }
            Work::Replaced { session, .. } => self.close_session_views(&name, session),
            Work::Remove { session, name: removed, .. } => {
                self.close_session_views(&name, session);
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

/// What the how-to dialog says, before its example entry and after it:
/// `file` is the settings file's path as `daemon.settingsFile` gave it;
/// unknown, the host's `platform` names where it usually is.
fn how_to_lines(
    workspace: &str,
    file: Option<&str>,
    platform: Option<&str>,
    agent: bool,
) -> (Vec<String>, Vec<String>) {
    let (kind, command) = if agent { ("agent", "New agent here") } else { ("shell", "New shell here") };
    let file = match (file, platform) {
        (Some(file), _) => file.to_string(),
        (None, Some(platform)) => settings_file(platform).to_string(),
        (None, None) => {
            format!("{} on Linux and macOS, {} on Windows", settings_file("linux"), settings_file("windows"))
        }
    };
    let before = vec![
        format!("{workspace} has no {kind} launch profile, so {command} has nothing to start."),
        format!("Add a table like this one to scryned's settings file on {workspace}'s host, {file}:"),
        String::new(),
    ];
    // The daemon's defaults define no profiles, so a new table replaces none.
    let after = vec![
        String::new(),
        "Edit workspace settings… opens that file here; once saved, the daemon applies it.".to_string(),
        format!("Detect profiles looks again for {kind}s installed since the daemon started."),
    ];
    (before, after)
}

impl App {
    /// With no launch profile of a kind on `workspace`, New agent here or
    /// New shell here says how to add one: the settings file's path on its
    /// host and an example entry, which Enter copies.
    pub(in crate::tui) fn how_to_add_profile(&mut self, workspace: &str, agent: bool) {
        let Some(space) = self.workspace(workspace) else { return };
        let platform = space.daemon.as_ref().map(|daemon| daemon.platform.as_str());
        let (before, after) = how_to_lines(workspace, space.settings.file.as_deref(), platform, agent);
        let example = example_profile(agent);
        let lines = [before, example.lines().map(String::from).collect(), after].concat();
        let copy = Answer::Copy { text: example.to_string(), what: "the example entry".into() };
        let edit = Answer::EditSettings(workspace.to_string());
        let detect = Answer::DetectProfiles(workspace.to_string());
        self.open_overlay(Overlay::Ask(Box::new(Ask {
            title: if agent { "Add an agent profile" } else { "Add a shell profile" }.into(),
            lines,
            choices: vec![
                ('\n', "Edit workspace settings…".into(), edit),
                ('d', Cmd::DetectProfiles.meta().label.into(), detect),
                ('y', "Copy example".into(), copy),
                ('c', "Close".into(), Answer::Cancel),
            ],
        })));
    }
}

/// What a Detect profiles found: the names of the profiles that appeared
/// and went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub appeared: Vec<String>,
    pub went: Vec<String>,
}

/// The status line after Detect profiles on `workspace`.
pub fn detected_text(workspace: &str, outcome: &Result<Found, String>) -> String {
    let label = Cmd::DetectProfiles.meta().label;
    match outcome {
        Err(why) => format!("{label} on {workspace}: {why}"),
        Ok(found) if found.appeared.is_empty() && found.went.is_empty() => {
            format!("{label} on {workspace}: nothing changed")
        }
        Ok(found) => {
            let mut parts = Vec::new();
            if !found.appeared.is_empty() {
                parts.push(format!("{} appeared", found.appeared.join(", ")));
            }
            if !found.went.is_empty() {
                parts.push(format!("{} went", found.went.join(", ")));
            }
            format!("{label} on {workspace}: {}", parts.join("; "))
        }
    }
}

impl App {
    /// Detect profiles: asks `workspace`'s daemon to look for its agents
    /// and shells again (`profile.detect`); the status line says what
    /// appeared and went once it replies ([`App::detected`]).
    pub(in crate::tui) fn detect_profiles(&mut self, workspace: &str) -> Vec<Effect> {
        let label = Cmd::DetectProfiles.meta().label;
        let Some(index) = self.workspaces().iter().position(|space| space.name == workspace && !space.hidden) else {
            return Vec::new();
        };
        if !self.workspaces()[index].live() {
            self.notify(format!("{label}: {workspace} is not connected"));
            return Vec::new();
        }
        self.notify(format!("{label} on {workspace}…"));
        vec![Effect::Link(index, Command::DetectProfiles)]
    }

    /// How a Detect profiles on `workspace` ended; the rows came first.
    pub(in crate::tui) fn detected(&mut self, workspace: &str, outcome: &Result<Found, String>) {
        self.notify(detected_text(workspace, outcome));
    }
}

/// A profile row's whole entry for the daemon's settings file: its
/// `[profiles.ID]` table with every field the row has but `origin` and
/// `path`, nulls left out, which the daemon's settings read back as the
/// same profile. A detected profile's entry starts with a comment naming
/// the program it resolved to.
pub fn settings_entry(row: &Row) -> String {
    let mut value = row.value.clone();
    let path = value.remove("path").and_then(|path| path.as_str().map(str::to_string));
    value.remove("origin");
    let mut profiles = serde_json::Map::new();
    profiles.insert(row.id.as_str().to_string(), Value::Object(value));
    let table = scryned::settings::to_toml(&json!({"profiles": profiles}));
    let table = table.trim_start_matches('\n');
    match path {
        Some(path) => format!("# Detected at {path}; in settings.toml this entry replaces the detected one\n{table}"),
        None => table.to_string(),
    }
}

/// The launch profile a picker's choice starts, as a command's item.
pub fn profile_item(pick: &Pick) -> Option<Item> {
    match pick {
        Pick::Create(creation) => {
            Some(Item::Profile { workspace: creation.workspace.clone(), profile: creation.profile.clone() })
        }
        _ => None,
    }
}

impl App {
    /// New agent here's or New shell here's rows for `place`: the
    /// workspace's profiles of the kind, settings first; New agent here's
    /// last row says how to add one.
    pub(in crate::tui) fn profile_choices(&self, place: &Place, agent: bool) -> Vec<Choice<Pick>> {
        let Some(space) = self.workspace(&place.workspace) else { return Vec::new() };
        let cwd = place.cwd(&space.workspace_id);
        let folder = place.folder_path();
        let role = if agent { Routed::Agent } else { Routed::Terminal };
        let mut choices: Vec<Choice<Pick>> = self
            .profiles(&place.workspace, agent)
            .into_iter()
            .map(|(profile, name, detail, detail_path)| {
                let creation = Creation {
                    workspace: place.workspace.clone(),
                    profile,
                    label: name.clone(),
                    project: place.project.clone(),
                    cwd: cwd.clone(),
                    folder: folder.clone(),
                    role,
                };
                let mut choice = Choice::new(name, Pick::Create(Box::new(creation)));
                choice.detail = detail;
                choice.detail_path = detail_path;
                choice
            })
            .collect();
        if agent {
            let platform = space.daemon.as_ref().map(|daemon| daemon.platform.as_str());
            choices.push(add_agent_choice(&place.workspace, space.settings.file.as_deref(), platform));
        }
        choices
    }

    /// The launch profile rows of `workspace` changed: an open New agent
    /// here or New shell here on it lists them again, its query kept and
    /// the same profile still selected.
    pub(in crate::tui) fn profiles_changed(&mut self, workspace: &str) {
        let Some(Overlay::Picker(picker, target)) = self.overlay() else { return };
        let agent = match picker.title.as_str() {
            NEW_AGENT => true,
            NEW_SHELL => false,
            _ => return,
        };
        let Some(place) = self.place_of(&target.clone()).filter(|place| place.workspace == workspace) else { return };
        let choices = self.profile_choices(&place, agent);
        if let Some(Overlay::Picker(picker, _)) = self.overlay_mut() {
            picker.replace_all(choices, |a, b| match (profile_item(a), profile_item(b)) {
                (Some(a), Some(b)) => a == b,
                (None, None) => a == b,
                _ => false,
            });
        }
        self.mark_dirty();
    }

    /// Context actions for the profile of an open picker's row: the
    /// selected one, or shown row `n` (selected first), at `at` or by the
    /// focused group. False, with nothing changed, when the row starts no
    /// profile.
    pub(in crate::tui) fn picker_profile_menu(&mut self, n: Option<usize>, at: Option<(u16, u16)>) -> bool {
        let Some(Overlay::Picker(picker, target)) = self.overlay_mut() else { return false };
        if let Some(n) = n {
            picker.select(n);
        }
        let Some(item) = picker.current().and_then(|choice| profile_item(&choice.value)) else { return false };
        let target = Target { item, tab: None, group: target.group.clone() };
        self.open_context(target, at);
        true
    }

    /// Copy settings entry: the profile's whole settings entry, copied by
    /// this machine's clipboard or the terminal.
    pub(in crate::tui) fn copy_settings_entry(&mut self, target: &Target) -> Vec<Effect> {
        let Item::Profile { workspace, profile } = &target.item else { return Vec::new() };
        let Some(row) = self.workspace(workspace).and_then(|space| space.row("profile", profile)) else {
            return Vec::new();
        };
        vec![Effect::Host(Action::Copy { text: settings_entry(row), what: "the settings entry".into() })]
    }
}

/// New agent here's last row: Edit workspace settings… on `workspace`, to
/// add an agent profile to its daemon's settings file, `file` as
/// `daemon.settingsFile` gave it; unknown, where it usually is on a host
/// of `platform`. The file comes last, so a narrow row keeps its end.
pub fn add_agent_choice(workspace: &str, file: Option<&str>, platform: Option<&str>) -> Choice<Pick> {
    let file = file.map_or_else(
        || platform.map_or_else(|| format!("{workspace}'s settings.toml"), |platform| settings_file(platform).into()),
        str::to_string,
    );
    let mut choice = Choice::new("Add an agent", Pick::Command(Cmd::WorkspaceSettings));
    let before = "Edit workspace settings…: a profile with agent = true in ";
    choice.detail = format!("{before}{file}");
    choice.detail_path = Some(before.len());
    choice
}

#[cfg(test)]
mod tests;
