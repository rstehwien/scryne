//! A project's own commands: New project…, Add folder…, Rename project…,
//! Remove project… and Remove from project. Activate project is the
//! registry's.
//!
//! New project… and Add folder… take a folder typed on the workspace's
//! host, `~` for its home. The path field completes it anywhere on that
//! host: before a separator is typed, from the roots the workspace has
//! registered, by prefix; after one, from the subfolders of the folder the
//! path is typed in, which the workspace's daemon lists with
//! `host.listFolders` ([`Host::candidates`], [`Subfolders`]). The daemon
//! expands `~` itself, when it lists a folder and when it registers one
//! (`root.add`), so `~` completes and works on every host. An answer for
//! a path no longer typed is dropped.
//!
//! Each change is a [`Call`] the workspace's connection worker carries
//! ([`carry`], the only I/O here): `root.add` then `project.put` for a
//! new project or folder, `project.put` with the revision the user saw for
//! a rename or a folder removed, and `project.remove` with the sessions'
//! fate. Its outcome comes back as [`Update::Project`]: a dialog under
//! way closes, or keeps its values and says why.
//!
//! [`Update::Project`]: super::model::Update::Project

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use scryne_client::pending::may_have_run;
use scryne_protocol::methods::Accepted;
use scryne_protocol::rows::NAME_BYTES;
use scryne_protocol::types::{Id, NameEncoding, Object, Operation, OperationState, Revision, Row};
use serde_json::{Value, json};

use super::app::{App, Effect, Hit, Overlay};
use super::attachments::Ended;
use super::browse::LIST_MOST;
use super::commands::{Cmd, Item, Target};
use super::editing::{Answer, Ask, choice_dialog};
use super::fetch::{FileCommand, Folders};
use super::glyphs::width;
use super::link::Command;
use super::model::{Workspace, field};
use super::navigator::Key;
use super::style::Role;
use crate::native::{Session, describe};

/// The most completions the path field lists.
const SHOWN: usize = 6;

/// What the dialog does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// New project…: a name and a first folder.
    New,
    /// Add folder… to a project.
    AddFolder(Id),
    /// Rename project….
    Rename(Id),
}

/// A row of the dialog that takes the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Folder,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Folder => "Folder",
        }
    }
}

/// New project…, Add folder… or Rename project…: the values, the field
/// with the keys, and the change under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub workspace: String,
    pub kind: Kind,
    pub name: String,
    /// A folder on the workspace's host, as typed.
    pub folder: String,
    pub focus: Field,
    /// Why the last attempt failed.
    pub reason: Option<String>,
    /// The change under way, by request number.
    pub running: Option<u64>,
    /// What the folder field completes from, as its host listed it.
    pub subfolders: Subfolders,
}

impl Dialog {
    pub fn new(workspace: &str, kind: Kind, name: &str) -> Self {
        let focus = if matches!(kind, Kind::AddFolder(_)) { Field::Folder } else { Field::Name };
        Self {
            workspace: workspace.to_string(),
            kind,
            name: name.to_string(),
            folder: String::new(),
            focus,
            reason: None,
            running: None,
            subfolders: Subfolders::default(),
        }
    }

    /// The rows that take the keys, top to bottom.
    pub fn fields(&self) -> &'static [Field] {
        match self.kind {
            Kind::New => &[Field::Name, Field::Folder],
            Kind::AddFolder(_) => &[Field::Folder],
            Kind::Rename(_) => &[Field::Name],
        }
    }

    pub fn title(&self) -> &'static str {
        match self.kind {
            Kind::New => "New project",
            Kind::AddFolder(_) => "Add folder",
            Kind::Rename(_) => "Rename project",
        }
    }

    fn text(&self, field: Field) -> &str {
        match field {
            Field::Name => &self.name,
            Field::Folder => &self.folder,
        }
    }

    fn text_mut(&mut self, field: Field) -> &mut String {
        match field {
            Field::Name => &mut self.name,
            Field::Folder => &mut self.folder,
        }
    }

    /// Pasted or typed text goes into the focused field.
    pub fn paste(&mut self, text: &str) {
        let field = self.focus;
        self.text_mut(field).extend(text.chars().filter(|c| !c.is_control()));
        self.reason = None;
    }

    fn backspace(&mut self) {
        let field = self.focus;
        self.text_mut(field).pop();
        self.reason = None;
    }

    fn step(&mut self, step: isize) {
        let fields = self.fields();
        let at = fields.iter().position(|field| *field == self.focus).unwrap_or(0);
        let count = fields.len();
        self.focus = fields[(at + count).saturating_add_signed(step) % count];
    }
}

/// A project name the daemon takes: 1 to [`NAME_BYTES`] bytes, trimmed.
fn project_name(typed: &str) -> Result<String, String> {
    let name = typed.trim();
    if name.is_empty() || name.len() > NAME_BYTES {
        return Err(format!("a project name is 1 to {NAME_BYTES} bytes"));
    }
    Ok(name.to_string())
}

/// A folder as typed, checked the way the daemon reads it: `~` or a path
/// starting `~/` (or `~\`) for the host's home, else an absolute path of
/// either platform, since only the daemon knows which it is.
pub fn folder_path(typed: &str, workspace: &str) -> Result<String, String> {
    let path = typed.trim();
    if path.is_empty() {
        return Err(format!("type a folder on {workspace}'s host, such as ~/src/project"));
    }
    if let Some(rest) = path.strip_prefix('~') {
        if rest.is_empty() || rest.starts_with(['/', '\\']) {
            return Ok(path.to_string());
        }
        return Err(format!("{path}: only ~ alone is the home; type another user's folder in full"));
    }
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && b"/\\".contains(&bytes[2]);
    if path.starts_with(['/', '\\']) || drive {
        Ok(path.to_string())
    } else {
        Err(format!("{path} is relative; type the whole path, or start it with ~ for the home"))
    }
}

/// What a typed folder completes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Completion {
    /// No folder is typed yet: the registered roots whose path starts
    /// with what is typed.
    Roots,
    /// The subfolders of `folder`, the typed path through its last
    /// separator (`~` alone stands for `~/`), whose names start with
    /// `prefix`.
    In { folder: String, prefix: String },
}

/// A completion: the text it puts in the field, and how it is listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub text: String,
    pub shown: String,
}

/// The subfolders of the folder a path is typed in, as the workspace's
/// daemon listed them a page at a time, and the page asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subfolders {
    /// The page asked for and not yet answered: its request and folder.
    /// An answer to any other request is for a path no longer typed.
    pub asked: Option<(u64, String)>,
    /// The folder the pages so far are of, as typed.
    pub folder: Option<String>,
    /// Its subfolders' names, each with whether it is hidden.
    pub names: Vec<(String, bool)>,
    /// The cursor of the next page, while there is one.
    pub next: Option<Id>,
    /// Why the folder was not listed.
    pub error: Option<String>,
}

/// A page of subfolders to ask for.
enum Wanted {
    First,
    After(Id),
}

impl Subfolders {
    /// The page of `folder` to ask for now, if any. A request for another
    /// folder is given up.
    fn wanted(&mut self, folder: &str) -> Option<Wanted> {
        if self.asked.as_ref().is_some_and(|(_, asked)| asked == folder) {
            return None;
        }
        self.asked = None;
        if self.folder.as_deref() != Some(folder) {
            return Some(Wanted::First);
        }
        if self.error.is_some() || self.names.len() >= LIST_MOST {
            return None;
        }
        self.next.clone().map(Wanted::After)
    }

    /// The answer to request `request`, unless a later path asked again.
    fn take(&mut self, request: u64, first: bool, outcome: Result<Folders, String>) {
        let Some((asked, folder)) = self.asked.take() else { return };
        if asked != request {
            self.asked = Some((asked, folder));
            return;
        }
        if first || self.folder.as_deref() != Some(folder.as_str()) {
            *self = Self { folder: Some(folder), ..Self::default() };
        }
        match outcome {
            Ok(page) => {
                let named = page.folders.into_iter().filter(|found| found.name.encoding == NameEncoding::Utf8);
                self.names.extend(named.map(|found| (found.name.value, found.hidden)));
                self.next = page.next;
            }
            // A later page lost to a changed folder: the first pages stay.
            Err(_) if !first => self.next = None,
            Err(reason) => self.error = Some(reason),
        }
    }
}

/// Where a folder is typed for: the workspace's registered roots and its
/// host's separators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    roots: Vec<String>,
    windows: bool,
}

impl Host {
    /// `workspace`'s.
    pub fn of(workspace: &Workspace) -> Self {
        let windows = workspace.rows_of("root").any(|root| field(root, "platform") == Some("windows"))
            || workspace.daemon.as_ref().is_some_and(|daemon| daemon.platform.contains("windows"));
        let roots =
            workspace.rows_of("root").filter_map(|root| Some(field(root, "displayPath")?.to_string())).collect();
        Self { roots, windows }
    }

    fn separators(&self) -> &'static [char] {
        if self.windows { &['/', '\\'] } else { &['/'] }
    }

    fn separator(&self) -> char {
        if self.windows { '\\' } else { '/' }
    }

    /// Whether `text` starts with `prefix` on this host: on Windows
    /// ignoring ASCII case and with either separator.
    fn starts(&self, text: &str, prefix: &str) -> bool {
        if !self.windows {
            return text.starts_with(prefix);
        }
        let fold = |c: char| if c == '/' { '\\' } else { c.to_ascii_lowercase() };
        let mut chars = text.chars();
        prefix.chars().all(|p| chars.next().is_some_and(|t| fold(t) == fold(p)))
    }

    /// What `typed` completes from: the folder it is typed in, once it is
    /// a whole path with a separator, or else the roots.
    pub fn complete(&self, typed: &str) -> Completion {
        if typed == "~" {
            return Completion::In { folder: format!("~{}", self.separator()), prefix: String::new() };
        }
        let Some(at) = typed.rfind(self.separators()).filter(|_| folder_path(typed, "").is_ok()) else {
            return Completion::Roots;
        };
        let (folder, prefix) = typed.split_at(at + 1);
        Completion::In { folder: folder.to_string(), prefix: prefix.to_string() }
    }

    /// The completions of `typed` from the subfolders `listed`, or why
    /// there are none to show yet. A hidden folder is offered once a
    /// prefix is typed.
    pub fn candidates(&self, listed: &Subfolders, typed: &str) -> Result<Vec<Candidate>, String> {
        match self.complete(typed) {
            Completion::Roots => {
                let mut found: Vec<Candidate> = self
                    .roots
                    .iter()
                    .filter(|path| self.starts(path, typed))
                    .map(|path| {
                        let text = path.trim_end_matches(self.separators()).to_string();
                        Candidate { shown: text.clone(), text }
                    })
                    .collect();
                found.sort_by(|a, b| a.text.cmp(&b.text));
                found.dedup();
                Ok(found)
            }
            Completion::In { folder, prefix } => {
                if listed.folder.as_deref() != Some(folder.as_str()) {
                    return Err("Listing…".into());
                }
                if let Some(error) = &listed.error {
                    return Err(format!("not listed: {error}"));
                }
                Ok(listed
                    .names
                    .iter()
                    .filter(|(name, hidden)| (!hidden || !prefix.is_empty()) && self.starts(name, &prefix))
                    .map(|(name, _)| Candidate {
                        text: format!("{folder}{name}"),
                        shown: format!("{name}{}", self.separator()),
                    })
                    .collect())
            }
        }
    }

    /// What Tab makes of `typed`: one candidate and a separator, or the
    /// longest start all of them share, when that is longer.
    pub fn completed(&self, typed: &str, candidates: &[Candidate]) -> Option<String> {
        let separator = typed.chars().rev().find(|c| self.separators().contains(c)).unwrap_or(self.separator());
        match candidates {
            [] => None,
            [one] if one.text.ends_with(self.separators()) => (one.text != typed).then(|| one.text.clone()),
            [one] => Some(format!("{}{separator}", one.text)),
            [first, rest @ ..] => {
                let mut shared = first.text.clone();
                for candidate in rest {
                    let length = shared
                        .char_indices()
                        .zip(candidate.text.chars())
                        .find(|((_, a), b)| a != b)
                        .map_or_else(|| shared.len().min(candidate.text.len()), |((at, _), _)| at);
                    shared.truncate(length);
                }
                (shared.chars().count() > typed.chars().count()).then_some(shared)
            }
        }
    }
}

/// What becomes of a removed project's agents and shells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sessions {
    /// It has none: the daemon refuses if one appeared since.
    None,
    /// Keep running, moved to `No project` (`orphan`).
    Keep,
    /// End these, confirmed (`end`).
    End(Vec<Id>),
}

/// A project change for the daemon, by the workspace's names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Work {
    /// Register the folder, then a new project with it.
    New {
        name: String,
        path: String,
    },
    /// Register the folder, then append it to the project as observed.
    AddFolder {
        project: Id,
        name: String,
        revision: Revision,
        value: Object,
        path: String,
    },
    /// The project as observed, renamed `value`'s name.
    Rename {
        project: Id,
        from: String,
        revision: Revision,
        value: Object,
    },
    /// The project as observed, without `folder`.
    RemoveFolder {
        project: Id,
        name: String,
        folder: String,
        revision: Revision,
        value: Object,
    },
    Remove {
        project: Id,
        name: String,
        revision: Revision,
        sessions: Sessions,
    },
}

impl Work {
    /// The command it carries out, for a failure's words.
    fn label(&self) -> &'static str {
        match self {
            Self::New { .. } => Cmd::NewProject.meta().label,
            Self::AddFolder { .. } => Cmd::AddFolder.meta().label,
            Self::Rename { .. } => Cmd::RenameProject.meta().label,
            Self::RemoveFolder { .. } => Cmd::RemoveFromProject.meta().label,
            Self::Remove { .. } => Cmd::RemoveProject.meta().label,
        }
    }
}

/// A change the TUI asked a worker for, by request number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub request: u64,
    pub work: Work,
}

/// What a finished change did: the project, and the folder registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub project: Id,
    pub folder: Option<String>,
}

/// How [`carry`] left a change: ended, or still running on the daemon,
/// whose `event.operation` ends it ([`ended`]).
pub enum Carried {
    Ended(Result<Done, String>),
    Running(Id),
}

/// The deadline of a project's ending sessions.
const END_DEADLINE_MS: u32 = 60_000;

/// A mutation with its operation fields: the operation, or why there is
/// none.
async fn mutation(
    session: &mut Session,
    method: &str,
    mut params: Value,
    deadline_ms: u32,
) -> Result<Result<Operation, String>, Ended> {
    params["operationId"] = json!(scryned::server::new_id());
    params["deadlineMs"] = json!(deadline_ms);
    let reply = session.call(method, params).await.map_err(|lost| Ended::Lost(describe(&lost)))?;
    Ok(match reply {
        Err(error) if may_have_run(&error) => {
            Err(format!("{}; whether it happened is unknown, so look in Projects before trying again", error.message))
        }
        Err(error) => Err(error.message),
        Ok(value) => serde_json::from_value::<Accepted>(value)
            .map(|accepted| accepted.operation)
            .map_err(|error| format!("an unreadable reply: {error}")),
    })
}

/// A finished operation's value, or why it has none.
fn value_of(operation: &Operation) -> Result<Value, String> {
    match operation.state {
        OperationState::Succeeded => Ok(operation.value.clone().unwrap_or_default()),
        OperationState::Accepted | OperationState::Running => {
            Err("it is still running on the daemon; look in Projects before trying again".into())
        }
        OperationState::Unknown => Err("the daemon does not know whether it happened".into()),
        OperationState::Failed | OperationState::Cancelled => {
            Err(operation.error.as_ref().map_or_else(|| "it failed".into(), |error| error.message.clone()))
        }
    }
}

/// A `project.remove` that ran on, ended: `project` is the one removed.
pub fn ended(operation: &Operation, project: Id) -> Result<Done, String> {
    value_of(operation).map(|_| Done { project, folder: None })
}

/// Registers `path` as a root: its ID and the path the daemon gave it.
async fn register(session: &mut Session, path: &str) -> Result<Result<(Id, String), String>, Ended> {
    let operation = match mutation(session, "root.add", json!({"nativePath": path}), 10_000).await? {
        Ok(operation) => operation,
        Err(why) => return Ok(Err(format!("{path} was not registered: {why}"))),
    };
    Ok(value_of(&operation).map_err(|why| format!("{path} was not registered: {why}")).and_then(|value| {
        let row: Row = serde_json::from_value(value["row"].clone()).map_err(|error| error.to_string())?;
        let shown = field(&row, "displayPath").unwrap_or(path).to_string();
        Ok((row.id, shown))
    }))
}

async fn put(
    session: &mut Session,
    project: &Id,
    revision: Option<&Revision>,
    value: &Object,
) -> Result<Result<(), String>, Ended> {
    let params = json!({"projectId": project, "expectedRevision": revision, "value": value});
    Ok(match mutation(session, "project.put", params, 10_000).await? {
        Ok(operation) => value_of(&operation).map(|_| ()),
        Err(why) => Err(why),
    })
}

/// Carries out a project change on the worker's session. A lost
/// connection ends the attempt, as every worker call does.
pub async fn carry(session: &mut Session, work: &Work) -> Result<Carried, Ended> {
    let done = |project: &Id, folder: Option<String>| Done { project: project.clone(), folder };
    let outcome = match work {
        Work::New { name, path } => {
            let (root, shown) = match register(session, path).await? {
                Ok(registered) => registered,
                Err(why) => return Ok(Carried::Ended(Err(why))),
            };
            let project = scryned::server::new_id();
            // The daemon sets `createdAt` when it creates the project.
            let value = json!({"name": name, "items": [{"kind": "root", "rootId": root}], "meta": {},
                "createdAt": "1970-01-01T00:00:00.000Z"});
            let Value::Object(value) = value else { unreachable!("a project value is an object") };
            put(session, &project, None, &value).await?.map(|()| done(&project, Some(shown)))
        }
        Work::AddFolder { project, name, revision, value, path } => {
            let (root, shown) = match register(session, path).await? {
                Ok(registered) => registered,
                Err(why) => return Ok(Carried::Ended(Err(why))),
            };
            let mut value = value.clone();
            let items = value.entry("items").or_insert_with(|| json!([]));
            let listed = items.as_array().is_some_and(|items| items.iter().any(|item| item["rootId"] == json!(root)));
            if listed {
                return Ok(Carried::Ended(Err(format!("{shown} is in {name} already"))));
            }
            if let Some(items) = items.as_array_mut() {
                items.push(json!({"kind": "root", "rootId": root}));
            }
            put(session, project, Some(revision), &value).await?.map(|()| done(project, Some(shown)))
        }
        Work::Rename { project, revision, value, .. } | Work::RemoveFolder { project, revision, value, .. } => {
            put(session, project, Some(revision), value).await?.map(|()| done(project, None))
        }
        Work::Remove { project, revision, sessions, .. } => {
            let mut params = json!({"projectId": project, "expectedRevision": revision});
            let deadline = match sessions {
                Sessions::None => {
                    params["sessions"] = json!("refuse");
                    10_000
                }
                Sessions::Keep => {
                    params["sessions"] = json!("orphan");
                    10_000
                }
                Sessions::End(ids) => {
                    params["sessions"] = json!("end");
                    params["sessionIds"] = json!(ids);
                    END_DEADLINE_MS.min(session.initialized().limits.job_deadline_max_ms)
                }
            };
            match mutation(session, "project.remove", params, deadline).await? {
                Ok(operation) if !operation.state.is_terminal() => {
                    return Ok(Carried::Running(operation.operation_id));
                }
                Ok(operation) => ended(&operation, project.clone()),
                Err(why) => Err(why),
            }
        }
    };
    Ok(Carried::Ended(outcome))
}

impl App {
    /// The workspace a project is made in: the target's, else the active
    /// project's, else the only one shown.
    fn project_workspace(&self, target: &Target) -> Option<String> {
        if let Some(workspace) = target.item.workspace() {
            return Some(workspace.to_string());
        }
        if let Some((workspace, _)) = &self.nav().active {
            return Some(workspace.clone());
        }
        match self.workspaces().iter().filter(|workspace| !workspace.hidden).collect::<Vec<_>>().as_slice() {
            [one] => Some(one.name.clone()),
            _ => None,
        }
    }

    fn connected(&self, workspace: &str) -> Result<(), String> {
        match self.workspace(workspace) {
            Some(space) if space.hidden => Err(format!("{workspace} is gone; choose the target again")),
            Some(space) if space.live() => Ok(()),
            Some(_) => Err(format!("{workspace} is not connected")),
            None => Err(format!("{workspace} is gone; choose the target again")),
        }
    }

    /// Why a project command cannot run on `target` now.
    pub(in crate::tui) fn check_project(&self, cmd: Cmd, target: &Target) -> Result<(), String> {
        match cmd {
            Cmd::NewProject => {
                let workspace = self.project_workspace(target).ok_or("select a workspace first")?;
                self.connected(&workspace)
            }
            Cmd::AddFolder | Cmd::RenameProject | Cmd::RemoveProject => {
                let (workspace, _) = self.resolve_project(target).ok_or("select a project first")?;
                self.connected(&workspace)
            }
            Cmd::RemoveFromProject => self.project_folder(target).map(|_| ()),
            _ => Ok(()),
        }
    }

    /// The project folder Remove from project acts on: a project folder
    /// row's, or a one-folder project's; refused for a project's last
    /// folder.
    fn project_folder(&self, target: &Target) -> Result<(String, Id, Id), String> {
        let (workspace, project, root) = match &target.item {
            Item::Root { workspace, project, root } => (workspace.clone(), project.clone(), root.clone()),
            Item::Project(workspace, project) => {
                let roots = self.workspace(workspace).map(|space| space.roots_of(project)).unwrap_or_default();
                match roots.as_slice() {
                    [] => return Err("the project has no folders".into()),
                    [root] => (workspace.clone(), project.clone(), root.id.clone()),
                    _ => return Err("select one of the project's folders in its Files".into()),
                }
            }
            _ => return Err("select a project's folder in its Files first".into()),
        };
        self.connected(&workspace)?;
        let space = self.workspace(&workspace).ok_or("the workspace is gone")?;
        let roots = space.roots_of(&project);
        let folder = roots.iter().find(|row| row.id == root).ok_or("that folder is not in the project any more")?;
        if roots.len() == 1 {
            // The folder's path last, where a status line too narrow for
            // it cuts it rather than the reason.
            return Err(format!(
                "this is {}'s last folder, and a project keeps one: Add folder… another first, or Remove project… \
                 removes the project: {}",
                space.project_name(&project),
                field(folder, "displayPath").unwrap_or(root.as_str())
            ));
        }
        Ok((workspace, project, root))
    }

    /// New project…, Add folder…, Rename project…, Remove project… or
    /// Remove from project on a checked target.
    pub(in crate::tui) fn project_command(&mut self, cmd: Cmd, target: &Target) -> Vec<Effect> {
        match cmd {
            Cmd::NewProject => {
                if let Some(workspace) = self.project_workspace(target) {
                    self.open_overlay(Overlay::Project(Box::new(Dialog::new(&workspace, Kind::New, ""))));
                }
            }
            Cmd::AddFolder | Cmd::RenameProject => {
                if let Some((workspace, project)) = self.resolve_project(target) {
                    let name = self.workspace(&workspace).map(|space| space.project_name(&project)).unwrap_or_default();
                    let kind = if cmd == Cmd::AddFolder { Kind::AddFolder(project) } else { Kind::Rename(project) };
                    self.open_overlay(Overlay::Project(Box::new(Dialog::new(&workspace, kind, &name))));
                }
            }
            Cmd::RemoveProject => {
                if let Some((workspace, project)) = self.resolve_project(target) {
                    self.ask_remove_project(&workspace, &project);
                }
            }
            Cmd::RemoveFromProject => match self.project_folder(target) {
                Ok((workspace, project, root)) => return self.remove_folder(&workspace, &project, &root),
                Err(reason) => self.notify(format!("{}: {reason}", cmd.meta().label)),
            },
            _ => {}
        }
        Vec::new()
    }

    fn workspace_index(&self, name: &str) -> Option<usize> {
        self.workspaces().iter().position(|space| space.name == name && !space.hidden)
    }

    /// A project's row as this client last saw it.
    fn project_row(&self, workspace: &str, project: &Id) -> Option<Row> {
        self.workspace(workspace).and_then(|space| space.row("project", project)).cloned()
    }

    fn remove_folder(&mut self, workspace: &str, project: &Id, root: &Id) -> Vec<Effect> {
        let (Some(index), Some(row)) = (self.workspace_index(workspace), self.project_row(workspace, project)) else {
            return Vec::new();
        };
        let space = &self.workspaces()[index];
        let folder = space.row("root", root).and_then(|row| field(row, "displayPath")).unwrap_or(root.as_str());
        let mut value = row.value.clone();
        if let Some(items) = value.get_mut("items").and_then(Value::as_array_mut) {
            items.retain(|item| item.get("rootId") != Some(&json!(root)));
        }
        let work = Work::RemoveFolder {
            project: project.clone(),
            name: space.project_name(project),
            folder: folder.to_string(),
            revision: row.revision,
            value,
        };
        let request = self.new_request();
        vec![Effect::Link(index, Command::Project(Call { request, work }))]
    }

    fn ask_remove_project(&mut self, workspace: &str, project: &Id) {
        let Some(space) = self.workspace(workspace) else { return };
        let Some(row) = space.row("project", project) else { return };
        let name = space.project_name(project);
        let sessions = space.sessions_of(Some(project));
        let mut lines = vec![format!(
            "{name} leaves every client of {workspace}. No file is deleted, and its folders stay registered."
        )];
        let (revision, project) = (row.revision.clone(), project.clone());
        let answer = |sessions| Answer::RemoveProject {
            workspace: workspace.to_string(),
            project: project.clone(),
            revision: revision.clone(),
            sessions,
        };
        let choices = if sessions.is_empty() {
            vec![('r', "Remove".to_string(), answer(Sessions::None)), ('c', "Cancel".into(), Answer::Cancel)]
        } else {
            let names: Vec<String> = sessions
                .iter()
                .map(|session| {
                    let state = field(session, "state").unwrap_or_default();
                    format!("{} ({state})", space.session_name(session))
                })
                .collect();
            lines.push(format!("Its agents and shells: {}.", names.join(", ")));
            lines.push(
                "Keep running moves them to No project, where Move to project… reaches them; End them ends them first."
                    .into(),
            );
            let ids = sessions.iter().map(|session| session.id.clone()).collect();
            vec![
                ('\n', "Keep running".to_string(), answer(Sessions::Keep)),
                ('e', "End them".to_string(), answer(Sessions::End(ids))),
                ('c', "Cancel".into(), Answer::Cancel),
            ]
        };
        self.open_overlay(Overlay::Ask(Box::new(Ask { title: format!("Remove project {name}?"), lines, choices })));
    }

    /// Remove project…, answered.
    pub(in crate::tui) fn remove_project(
        &mut self,
        workspace: &str,
        project: &Id,
        revision: Revision,
        sessions: Sessions,
    ) -> Vec<Effect> {
        let Some(index) = self.workspace_index(workspace) else {
            self.notify(format!("Remove project…: {workspace} is gone"));
            return Vec::new();
        };
        let name = self.workspaces()[index].project_name(project);
        if matches!(sessions, Sessions::End(_)) {
            self.notify(format!("Ending {name}'s agents and shells, then removing it…"));
        }
        let work = Work::Remove { project: project.clone(), name, revision, sessions };
        let request = self.new_request();
        vec![Effect::Link(index, Command::Project(Call { request, work }))]
    }

    fn keep_project_dialog(&mut self, dialog: Dialog) -> Vec<Effect> {
        self.open_overlay(Overlay::Project(Box::new(dialog)));
        Vec::new()
    }

    /// The host a dialog's folder is typed for.
    fn host_of(&self, dialog: &Dialog) -> Option<Host> {
        self.workspace(&dialog.workspace).map(Host::of)
    }

    /// Asks the workspace's daemon for the subfolders a project dialog's
    /// path field completes from, a page at a time, unless they are
    /// listed or asked for already.
    pub(in crate::tui) fn reconcile_folders(&mut self, effects: &mut Vec<Effect>) {
        let Some(Overlay::Project(dialog)) = self.overlay() else { return };
        if !dialog.fields().contains(&Field::Folder) {
            return;
        }
        let Some(Completion::In { folder, .. }) =
            self.host_of(dialog).map(|host| host.complete(dialog.folder.trim_start()))
        else {
            return;
        };
        let Some(index) = self.workspace_index(&dialog.workspace) else { return };
        if !self.workspaces()[index].live() {
            return;
        }
        let Some(Overlay::Project(dialog)) = self.overlay_mut() else { return };
        let cursor = match dialog.subfolders.wanted(&folder) {
            None => return,
            Some(Wanted::First) => None,
            Some(Wanted::After(cursor)) => Some(cursor),
        };
        let request = self.new_request();
        if let Some(Overlay::Project(dialog)) = self.overlay_mut() {
            dialog.subfolders.asked = Some((request, folder.clone()));
        }
        effects.push(Effect::Link(index, Command::Files(FileCommand::Folders { request, folder, cursor })));
    }

    /// A page of subfolders arrived: an open project dialog takes it if it
    /// still waits on that request.
    pub(in crate::tui) fn folders_done(&mut self, request: u64, first: bool, outcome: Result<Folders, String>) {
        if let Some(Overlay::Project(dialog)) = self.overlay_mut() {
            dialog.subfolders.take(request, first, outcome);
        }
    }

    /// `workspace`'s connection went: a page asked of it never arrives, so
    /// it is asked again once connected.
    pub(in crate::tui) fn folders_lost(&mut self, workspace: &str) {
        if let Some(Overlay::Project(dialog)) = self.overlay_mut()
            && dialog.workspace == workspace
        {
            dialog.subfolders.asked = None;
        }
    }

    /// A project dialog waits on its host's subfolders.
    pub(in crate::tui) fn waiting_on_folders(&self) -> bool {
        matches!(self.overlay(), Some(Overlay::Project(dialog)) if dialog.subfolders.asked.is_some())
    }

    /// Tab in the folder field: completes it, or else moves on.
    fn complete_folder(&self, dialog: &mut Dialog) {
        let typed = dialog.folder.trim_start().to_string();
        let completed = self.host_of(dialog).and_then(|host| {
            let candidates = host.candidates(&dialog.subfolders, &typed).ok()?;
            host.completed(&typed, &candidates)
        });
        match completed {
            Some(text) => {
                dialog.folder = text;
                dialog.reason = None;
            }
            None => dialog.step(1),
        }
    }

    pub(in crate::tui) fn project_key(&mut self, mut dialog: Dialog, key: KeyEvent) -> Vec<Effect> {
        let typing = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            // A change under way carries on; its outcome is told.
            KeyCode::Esc => return Vec::new(),
            KeyCode::Enter => return self.submit_project(dialog),
            KeyCode::Tab if dialog.focus == Field::Folder => self.complete_folder(&mut dialog),
            KeyCode::Tab | KeyCode::Down => dialog.step(1),
            KeyCode::BackTab | KeyCode::Up => dialog.step(-1),
            KeyCode::Backspace => dialog.backspace(),
            KeyCode::Char(c) if typing => dialog.paste(&c.to_string()),
            _ => {}
        }
        self.keep_project_dialog(dialog)
    }

    /// A click on a field focuses it; on a completion, takes it.
    pub(in crate::tui) fn project_click(&mut self, mut dialog: Dialog, n: usize) -> Vec<Effect> {
        if let Some(field) = dialog.fields().get(n) {
            dialog.focus = *field;
        } else if let Some(candidate) = self.folder_candidates(&dialog).ok().and_then(|found| {
            let index = n.checked_sub(dialog.fields().len())?;
            found.get(index).cloned()
        }) {
            let host = self.host_of(&dialog);
            dialog.folder = host
                .and_then(|host| host.completed(&candidate.text, std::slice::from_ref(&candidate)))
                .unwrap_or(candidate.text);
            dialog.focus = Field::Folder;
        }
        self.keep_project_dialog(dialog)
    }

    fn folder_candidates(&self, dialog: &Dialog) -> Result<Vec<Candidate>, String> {
        let host = self.host_of(dialog).ok_or("the workspace is gone")?;
        host.candidates(&dialog.subfolders, dialog.folder.trim_start())
    }

    /// The change the dialog's values ask for, or why they cannot.
    fn project_work(&self, dialog: &Dialog) -> Result<Option<Work>, String> {
        self.connected(&dialog.workspace)?;
        match &dialog.kind {
            Kind::New => {
                let name = project_name(&dialog.name)?;
                let path = folder_path(&dialog.folder, &dialog.workspace)?;
                Ok(Some(Work::New { name, path }))
            }
            Kind::AddFolder(project) => {
                let path = folder_path(&dialog.folder, &dialog.workspace)?;
                let row = self.project_row(&dialog.workspace, project).ok_or("the project is gone")?;
                let name = field(&row, "name").unwrap_or_default().to_string();
                Ok(Some(Work::AddFolder {
                    project: project.clone(),
                    name,
                    revision: row.revision,
                    value: row.value,
                    path,
                }))
            }
            Kind::Rename(project) => {
                let name = project_name(&dialog.name)?;
                let row = self.project_row(&dialog.workspace, project).ok_or("the project is gone")?;
                let from = field(&row, "name").unwrap_or_default().to_string();
                if from == name {
                    return Ok(None);
                }
                let mut value = row.value;
                value.insert("name".into(), json!(name));
                Ok(Some(Work::Rename { project: project.clone(), from, revision: row.revision, value }))
            }
        }
    }

    fn submit_project(&mut self, mut dialog: Dialog) -> Vec<Effect> {
        if dialog.running.is_some() {
            return self.keep_project_dialog(dialog);
        }
        let work = match self.project_work(&dialog) {
            Ok(Some(work)) => work,
            // The same name: nothing to change.
            Ok(None) => return Vec::new(),
            Err(reason) => {
                dialog.reason = Some(reason);
                return self.keep_project_dialog(dialog);
            }
        };
        let Some(index) = self.workspace_index(&dialog.workspace) else {
            dialog.reason = Some(format!("{} is gone", dialog.workspace));
            return self.keep_project_dialog(dialog);
        };
        let request = self.new_request();
        dialog.reason = None;
        dialog.running = Some(request);
        self.keep_project_dialog(dialog);
        vec![Effect::Link(index, Command::Project(Call { request, work }))]
    }

    /// A project change ended: a dialog waiting on it closes, or says why
    /// with its values kept; otherwise the status line tells.
    pub fn project_done(&mut self, workspace: usize, request: u64, work: &Work, outcome: Result<Done, String>) {
        let name = self.workspaces().get(workspace).map(|space| space.name.clone()).unwrap_or_default();
        let waiting = matches!(self.overlay(), Some(Overlay::Project(dialog)) if dialog.running == Some(request));
        let done = match outcome {
            Ok(done) => done,
            Err(reason) => {
                if let Some(Overlay::Project(dialog)) = self.overlay_mut()
                    && waiting
                {
                    dialog.running = None;
                    dialog.reason = Some(reason);
                } else {
                    self.notify(format!("{}: {reason}", work.label()));
                }
                return;
            }
        };
        if waiting {
            self.close_overlay();
        }
        let folder = done.folder.unwrap_or_default();
        let told = match work {
            Work::New { name: project, .. } => {
                self.activate_project(&name, &done.project);
                self.select_row(Key::Project(name.clone(), done.project.clone()));
                self.mark_dirty();
                format!("Created project {project} in {name} with {folder}")
            }
            Work::AddFolder { name: project, .. } => format!("Added {folder} to {project}"),
            Work::Rename { from, value, .. } => {
                let to = value.get("name").and_then(Value::as_str).unwrap_or_default();
                format!("Renamed project {from} to {to} for every client of {name}")
            }
            // The folder's path last, where a status line too narrow for
            // it cuts it rather than what the removal did.
            Work::RemoveFolder { name: project, folder, .. } => {
                format!("Removed from {project}; no file was deleted, and the folder stays registered: {folder}")
            }
            Work::Remove { name: project, sessions, .. } => match sessions {
                Sessions::None => format!("Removed project {project} for every client; no file was deleted"),
                Sessions::Keep => format!(
                    "Removed project {project} for every client; its agents and shells run on under No project, \
                     and no file was deleted"
                ),
                Sessions::End(_) => format!(
                    "Removed project {project} for every client; its agents and shells were ended, and no file \
                     was deleted"
                ),
            },
        };
        self.notify(told);
    }

    pub(in crate::tui) fn draw_project(&mut self, dialog: &Dialog, area: Rect, buf: &mut Buffer) {
        let styles = self.styles();
        let (dim, input, accent) = (styles.of(Role::TextMuted), styles.of(Role::Input), styles.of(Role::TextAccent));
        let fields = dialog.fields();
        let label_width = fields.iter().map(|field| width(field.label())).max().unwrap_or(0);
        let project = match &dialog.kind {
            Kind::New => None,
            Kind::AddFolder(project) | Kind::Rename(project) => {
                self.workspace(&dialog.workspace).map(|space| space.project_name(project))
            }
        };
        let mut lines = vec![Line::from(match &project {
            None => format!("In workspace {}, for every client", dialog.workspace),
            Some(project) => format!("Project {project} in workspace {}", dialog.workspace),
        })];
        for field in fields {
            let focused = dialog.focus == *field;
            let lead = format!("{} {:<label_width$}  ", if focused { '›' } else { ' ' }, field.label());
            let text = dialog.text(*field);
            let caret = if focused { "▏" } else { "" };
            let mut spans = vec![
                Span::styled(lead, if focused { accent } else { dim }),
                Span::styled(format!("{text}{caret}"), input),
            ];
            if text.is_empty() && *field == Field::Folder {
                spans.push(Span::styled(format!(" a folder on {}'s host; ~ is its home", dialog.workspace), dim));
            }
            lines.push(Line::from(spans));
        }
        let indent = " ".repeat(label_width + 4);
        let mut candidates = 0;
        if dialog.focus == Field::Folder {
            match self.folder_candidates(dialog) {
                Ok(found) => {
                    candidates = found.len().min(SHOWN);
                    for candidate in found.iter().take(SHOWN) {
                        lines.push(Line::styled(format!("{indent}{}", candidate.shown), dim));
                    }
                    if found.len() > SHOWN {
                        lines.push(Line::styled(
                            format!("{indent}and {} more; type to narrow", found.len() - SHOWN),
                            dim,
                        ));
                    }
                }
                Err(note) => lines.push(Line::styled(format!("{indent}{note}"), dim)),
            }
        }
        let (verb, busy, help) = match dialog.kind {
            Kind::New => ("created", "Creating", "Tab completes the folder · ↑↓ change fields · Enter creates it"),
            Kind::AddFolder(_) => ("added", "Adding", "Tab completes the folder · Enter adds it to the project"),
            Kind::Rename(_) => ("renamed", "Renaming", "Enter renames it for every client"),
        };
        lines.push(Line::styled(help, dim));
        if dialog.running.is_some() {
            let what =
                if matches!(dialog.kind, Kind::AddFolder(_)) { dialog.folder.trim() } else { dialog.name.trim() };
            lines.push(Line::from(format!("{busy} {what}…")));
        } else if let Some(reason) = &dialog.reason {
            lines.push(Line::from(format!("Not {verb}: {reason}")));
        }
        let fits = lines.iter().all(|line| line.width() + 4 <= usize::from(area.width.saturating_sub(4).min(100)));
        let button = match dialog.kind {
            Kind::New => "Create",
            Kind::AddFolder(_) => "Add folder",
            Kind::Rename(_) => "Rename",
        };
        let choices = [('\n', button.to_string()), ('\u{1b}', "Cancel".to_string())];
        let pointer = self.overlay_pointer();
        let (rect, buttons) =
            choice_dialog(area, buf, dialog.title(), lines, &choices, (self.styles(), self.glyphs().set()), pointer);
        self.record([(rect, Hit::Overlay)]);
        // Rows are clickable when none wraps: a field takes the keys, a
        // completion goes into the folder field.
        if fits {
            let (x, y) = (rect.x + 1, rect.y + 2);
            let cell = |at: usize| u16::try_from(at).unwrap_or(u16::MAX);
            for row in 0..fields.len() + candidates {
                let hit = Rect { x, y: y.saturating_add(cell(row)), width: rect.width.saturating_sub(2), height: 1 };
                self.record([(hit, Hit::Picker(row))]);
            }
        }
        self.record_buttons(buttons);
    }
}

#[cfg(test)]
mod tests;
