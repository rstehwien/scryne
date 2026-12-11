//! File commands: New folder, Rename, Move to…, Copy to…, Duplicate and
//! Move to Trash. Each asks for what it needs in one dialog: a name, a
//! folder from the [location browser](super::location), or a confirmation.
//! The change itself is a [job](super::jobs) the event loop runs off the
//! connection workers; its news comes back here.
//!
//! An entry in the way reopens the dialog naming it, with Replace (which
//! sends it to Trash first) or another name. A host with no Trash offers
//! Delete permanently, which asks again naming the item. Copies and moves
//! show their progress and can be cancelled. When an entry is renamed or
//! moved, open documents at or under it follow it; one moved to Trash is
//! marked Deleted on host and keeps its text, which Save restores.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use scryne_protocol::methods::EntryKind;
use scryne_protocol::types::{Id, Location, Name};

use super::app::{App, Effect, Hit, Overlay, Scrolls};
use super::browse::host_path;
use super::commands::{Cmd, Target};
use super::document::DocKey;
use super::editing::choice_dialog;
use super::fetch::FileCommand;
use super::jobs::{Done, Job, News, Outcome, Work};
use super::link::Command;
use super::location::{Browser, Row, Step};
use super::newfile::parts;
use super::panels::{ProjectRef, Resource};
use super::render::Cancel;
use super::style::Role;

/// Which command a dialog is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    NewFolder,
    Rename,
    MoveTo,
    CopyTo,
    Duplicate,
    Trash,
}

impl Op {
    fn title(self) -> &'static str {
        match self {
            Self::NewFolder => "New folder",
            Self::Rename => "Rename",
            Self::MoveTo => "Move to…",
            Self::CopyTo => "Copy to…",
            Self::Duplicate => "Duplicate",
            Self::Trash => "Move to Trash",
        }
    }

    /// Whether it may take long: it shows progress and can be cancelled.
    fn long(self) -> bool {
        matches!(self, Self::MoveTo | Self::CopyTo | Self::Duplicate)
    }
}

/// The file or folder a command changes; for New folder, the folder the
/// new one goes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub workspace: String,
    pub project: Option<Id>,
    pub root: Id,
    /// Its names below the root.
    pub segments: Vec<String>,
    /// Its path on its host.
    pub path: String,
    pub folder: bool,
    pub separator: char,
}

impl Subject {
    /// Its own name, the last of its segments.
    fn name(&self) -> &str {
        self.segments.last().map_or("", String::as_str)
    }

    /// What it is, for messages: `file notes/a.md`.
    fn what(&self) -> String {
        format!("{} {}", if self.folder { "folder" } else { "file" }, self.name())
    }
}

/// Where an entry goes: a workspace, a root and its names below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub workspace: String,
    pub root: Id,
    pub segments: Vec<String>,
    /// Its path on its host.
    pub path: String,
}

/// Where a dialog stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Asking for a name, a folder, or (Move to Trash) a confirmation.
    Ask,
    /// Something is in the way at the destination: Replace or another name.
    Conflict { at: String, kind: EntryKind, work: Box<Work>, destination: Destination },
    /// The host has no Trash: Delete permanently is offered.
    NoTrash(String),
    /// Delete permanently, asked again naming the item.
    Permanent,
}

/// A file command's dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub op: Op,
    pub subject: Subject,
    pub name: String,
    /// Why the last attempt was refused.
    pub reason: Option<String>,
    /// Move to… and Copy to…: the location browser.
    pub browser: Option<Browser>,
    pub stage: Stage,
}

impl Dialog {
    pub fn title(&self) -> &'static str {
        match self.stage {
            Stage::Ask => self.op.title(),
            Stage::Conflict { .. } => "Name in use",
            Stage::NoTrash(_) => "No Trash",
            Stage::Permanent => "Delete permanently",
        }
    }

    /// Pasted text goes into the name.
    pub fn paste(&mut self, text: &str) {
        if self.stage == Stage::Ask && self.op != Op::Trash {
            self.name.extend(text.chars().filter(|c| !c.is_control()));
            self.reason = None;
        }
    }
}

/// A file operation under way.
#[derive(Clone, Debug)]
pub struct Running {
    /// The dialog it came from, reopened on a conflict.
    pub dialog: Dialog,
    pub work: Work,
    pub destination: Option<Destination>,
    /// What it does, for its progress: `Copying a.md to /w/b`.
    pub label: String,
    pub cancel: Cancel,
    pub progress: Option<String>,
}

/// What only file operations use: the operations under way, by number.
#[derive(Default)]
pub struct Operations {
    running: BTreeMap<u64, Running>,
}

impl Operations {
    /// No file operation is under way.
    pub(super) fn is_empty(&self) -> bool {
        self.running.is_empty()
    }
}

/// What a kind is called in a dialog: a directory is a folder here.
fn kind_name(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Directory => "folder",
        kind => crate::files::kind_name(kind),
    }
}

/// A duplicate's suggested name: `a copy.md`, `docs copy`.
fn duplicate_name(name: &str, folder: bool) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !folder && !stem.is_empty() => format!("{stem} copy.{ext}"),
        _ => format!("{name} copy"),
    }
}

/// A new name in the same folder: one part.
fn one_name(name: &str, separator: char) -> Result<String, String> {
    let parts = parts(name, separator).map_err(|reason| reason.replace("for the file", ""))?;
    match &parts[..] {
        [one] => Ok(one.clone()),
        _ => Err("a name only, no folders; Move to… moves it to another folder".into()),
    }
}

impl App {
    /// Opens the dialog of a file command on its target.
    pub(super) fn entry_dialog(&mut self, cmd: Cmd, target: &Target) {
        let op = match cmd {
            Cmd::NewFolder => Op::NewFolder,
            Cmd::Rename => Op::Rename,
            Cmd::MoveTo => Op::MoveTo,
            Cmd::CopyTo => Op::CopyTo,
            Cmd::Duplicate => Op::Duplicate,
            _ => Op::Trash,
        };
        let place = if op == Op::NewFolder { self.place_of(target) } else { self.place(&target.item) };
        let Some(place) = place else { return };
        let subject = if op == Op::NewFolder {
            let take = if place.folder { place.segments.len() } else { place.segments.len().saturating_sub(1) };
            Subject {
                path: place.folder_path(),
                segments: place.segments[..take].to_vec(),
                folder: true,
                workspace: place.workspace,
                project: place.project,
                root: place.root,
                separator: place.separator,
            }
        } else {
            Subject {
                workspace: place.workspace,
                project: place.project,
                root: place.root,
                segments: place.segments,
                path: place.path,
                folder: place.folder,
                separator: place.separator,
            }
        };
        let name = match op {
            Op::NewFolder | Op::Trash => String::new(),
            Op::Duplicate => duplicate_name(subject.name(), subject.folder),
            Op::Rename | Op::MoveTo | Op::CopyTo => subject.name().to_string(),
        };
        let browser = matches!(op, Op::MoveTo | Op::CopyTo).then(|| {
            let parent = subject.segments[..subject.segments.len().saturating_sub(1)].to_vec();
            match &subject.project {
                Some(project) => Browser::at(&subject.workspace, project.clone(), subject.root.clone(), parent),
                None => Browser::in_workspace(&subject.workspace),
            }
        });
        self.open_overlay(Overlay::Entry(Box::new(Dialog {
            op,
            subject,
            name,
            reason: None,
            browser,
            stage: Stage::Ask,
        })));
    }

    /// Shows the file operations in progress, if any.
    pub(super) fn show_progress(&mut self) {
        if self.operations().is_empty() {
            self.notify("No file operations are running");
        } else {
            self.open_overlay(Overlay::Progress { selected: 0 });
        }
    }

    fn keep_dialog(&mut self, dialog: Dialog) -> Vec<Effect> {
        self.open_overlay(Overlay::Entry(Box::new(dialog)));
        Vec::new()
    }

    fn refuse_entry(&mut self, mut dialog: Dialog, reason: String) -> Vec<Effect> {
        dialog.reason = Some(reason);
        self.keep_dialog(dialog)
    }

    /// The browser's rows, for the dialog's verb.
    pub(super) fn browser_rows(&self, dialog: &Dialog) -> Vec<Row> {
        let verb = if dialog.op == Op::MoveTo { "Move" } else { "Copy" };
        dialog.browser.as_ref().map(|browser| browser.rows(self.workspaces(), verb)).unwrap_or_default()
    }

    pub(super) fn entry_key(&mut self, mut dialog: Dialog, key: KeyEvent) -> Vec<Effect> {
        let typing = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match (&dialog.stage, key.code) {
            (_, KeyCode::Esc) => Vec::new(),
            (Stage::Conflict { work, destination, .. }, KeyCode::Char('r')) => {
                let mut work = (**work).clone();
                if let Work::Within { replace, .. } | Work::Transfer { replace, .. } = &mut work {
                    *replace = true;
                } else {
                    return self.keep_dialog(dialog);
                }
                let destination = destination.clone();
                dialog.stage = Stage::Ask;
                self.start(dialog, work, Some(destination))
            }
            (Stage::Conflict { at, .. }, KeyCode::Char('n')) => {
                let reason = format!("{at} is taken; type another name");
                dialog.stage = Stage::Ask;
                self.refuse_entry(dialog, reason)
            }
            (Stage::NoTrash(_), KeyCode::Char('d')) => {
                dialog.stage = Stage::Permanent;
                self.keep_dialog(dialog)
            }
            (Stage::Permanent, KeyCode::Char('d')) => self.delete(dialog, true),
            (Stage::Ask, KeyCode::Enter) if dialog.op == Op::Trash => self.delete(dialog, false),
            (Stage::Ask, code) if dialog.op != Op::Trash => match code {
                KeyCode::Up | KeyCode::Down if dialog.browser.is_some() => {
                    let count = self.browser_rows(&dialog).len();
                    if let Some(browser) = &mut dialog.browser {
                        browser.step(if code == KeyCode::Up { -1 } else { 1 }, count);
                    }
                    self.keep_dialog(dialog)
                }
                KeyCode::Left if dialog.browser.is_some() => {
                    if let Some(browser) = &mut dialog.browser {
                        browser.up();
                    }
                    self.keep_dialog(dialog)
                }
                KeyCode::Right | KeyCode::Enter if dialog.browser.is_some() => {
                    let rows = self.browser_rows(&dialog);
                    let Some(browser) = &mut dialog.browser else { return Vec::new() };
                    let step = if code == KeyCode::Enter { browser.activate(&rows) } else { browser.open(&rows) };
                    dialog.reason = None;
                    match step {
                        Step::Stay => self.keep_dialog(dialog),
                        Step::Refused(reason) => self.refuse_entry(dialog, reason),
                        Step::Chosen(_) => self.submit_entry(dialog),
                    }
                }
                KeyCode::Enter => self.submit_entry(dialog),
                KeyCode::Backspace => {
                    dialog.name.pop();
                    dialog.reason = None;
                    self.keep_dialog(dialog)
                }
                KeyCode::Char(c) if typing => {
                    dialog.name.push(c);
                    dialog.reason = None;
                    self.keep_dialog(dialog)
                }
                _ => self.keep_dialog(dialog),
            },
            _ => self.keep_dialog(dialog),
        }
    }

    /// A click on a browser row selects it and steps into it, or chooses it.
    pub(super) fn entry_click(&mut self, mut dialog: Dialog, row: usize) -> Vec<Effect> {
        if let Some(browser) = &mut dialog.browser {
            browser.selected = row;
        }
        self.entry_key(dialog, super::app::plain(KeyCode::Enter))
    }

    /// The workspace's index, if it is connected; or why not.
    fn live_index(&self, name: &str) -> Result<usize, String> {
        let index = self.workspaces().iter().position(|space| space.name == name).ok_or(format!("{name} is gone"))?;
        if self.workspaces()[index].live() {
            Ok(index)
        } else {
            Err(format!("{name} is not connected; try again once it is"))
        }
    }

    fn location(&self, index: usize, root: &Id, segments: &[String]) -> Location {
        Location {
            workspace_id: self.workspaces()[index].workspace_id.clone(),
            root_id: root.clone(),
            segments: segments.iter().map(Name::utf8).collect(),
        }
    }

    fn destination_of(&self, workspace: &str, root: &Id, segments: Vec<String>) -> Destination {
        let path = self
            .workspace(workspace)
            .and_then(|space| host_path(space.row("root", root)?, &segments))
            .unwrap_or_else(|| segments.join("/"));
        Destination { workspace: workspace.to_string(), root: root.clone(), segments, path }
    }

    /// The dialog's name and folder become a job, or a reason it is refused.
    fn submit_entry(&mut self, dialog: Dialog) -> Vec<Effect> {
        match self.entry_work(&dialog) {
            Ok((work, destination)) => self.start(dialog, work, Some(destination)),
            Err(reason) => self.refuse_entry(dialog, reason),
        }
    }

    fn entry_work(&self, dialog: &Dialog) -> Result<(Work, Destination), String> {
        let subject = &dialog.subject;
        let index = self.live_index(&subject.workspace)?;
        let source = self.location(index, &subject.root, &subject.segments);
        let parent = &subject.segments[..subject.segments.len().saturating_sub(1)];
        match dialog.op {
            Op::NewFolder => {
                let names = parts(&dialog.name, subject.separator)
                    .map_err(|reason| reason.replace("for the file", "for the folder"))?;
                let mut segments = subject.segments.clone();
                segments.extend(names);
                let location = self.location(index, &subject.root, &segments);
                Ok((
                    Work::Mkdir { workspace: index, location },
                    self.destination_of(&subject.workspace, &subject.root, segments),
                ))
            }
            Op::Rename | Op::Duplicate => {
                let name = one_name(&dialog.name, subject.separator)?;
                if name == subject.name() {
                    return Err(if dialog.op == Op::Rename {
                        "that is its name now".into()
                    } else {
                        "a duplicate beside it needs another name".into()
                    });
                }
                let mut segments = parent.to_vec();
                segments.push(name);
                let to = self.location(index, &subject.root, &segments);
                let moving = dialog.op == Op::Rename;
                let work = Work::Within { workspace: index, from: source, to, moving, replace: false };
                Ok((work, self.destination_of(&subject.workspace, &subject.root, segments)))
            }
            Op::MoveTo | Op::CopyTo => {
                let chosen = dialog
                    .browser
                    .as_ref()
                    .and_then(Browser::chosen)
                    .ok_or("choose a folder: open a workspace, a project and a folder, then its ✓ row")?;
                let name = one_name(&dialog.name, subject.separator)?;
                let mut segments = chosen.segments.clone();
                segments.push(name);
                let moving = dialog.op == Op::MoveTo;
                let to_index = self.live_index(&chosen.workspace)?;
                let to = self.location(to_index, &chosen.root, &segments);
                if to_index == index {
                    if chosen.root == subject.root && segments == subject.segments {
                        return Err("it is there already; choose another folder or name".into());
                    }
                    if subject.folder && chosen.root == subject.root && segments.starts_with(&subject.segments) {
                        return Err("a folder cannot go inside itself".into());
                    }
                }
                let work = if to_index == index {
                    Work::Within { workspace: index, from: source, to, moving, replace: false }
                } else {
                    Work::Transfer { from: index, to: to_index, source, destination: to, moving, replace: false }
                };
                Ok((work, self.destination_of(&chosen.workspace, &chosen.root, segments)))
            }
            Op::Trash => Err("nothing to name".into()),
        }
    }

    fn delete(&mut self, dialog: Dialog, permanent: bool) -> Vec<Effect> {
        let index = match self.live_index(&dialog.subject.workspace) {
            Ok(index) => index,
            Err(reason) => {
                self.notify(format!("{}: {reason}", dialog.op.title()));
                return Vec::new();
            }
        };
        let location = self.location(index, &dialog.subject.root, &dialog.subject.segments);
        self.start(dialog, Work::Delete { workspace: index, location, permanent }, None)
    }

    /// Starts a job for the dialog: a long one shows its progress.
    fn start(&mut self, dialog: Dialog, work: Work, destination: Option<Destination>) -> Vec<Effect> {
        let id = self.new_request();
        let name = dialog.subject.name().to_string();
        let to = destination.as_ref().map(|destination| destination.path.clone()).unwrap_or_default();
        let label = match (&dialog.op, &work) {
            (Op::NewFolder, _) => format!("Making folder {to}"),
            (Op::Rename, _) => format!("Renaming {} to {}", dialog.subject.path, to),
            (Op::Duplicate, _) => format!("Duplicating {name} as {to}"),
            (Op::MoveTo, Work::Transfer { .. }) => format!("Moving {name} to {to} in another workspace"),
            (Op::CopyTo, Work::Transfer { .. }) => format!("Copying {name} to {to} in another workspace"),
            (Op::MoveTo, _) => format!("Moving {name} to {to}"),
            (Op::CopyTo, _) => format!("Copying {name} to {to}"),
            (Op::Trash, Work::Delete { permanent: true, .. }) => {
                format!("Deleting {} permanently", dialog.subject.path)
            }
            (Op::Trash, _) => format!("Moving {} to Trash", dialog.subject.path),
        };
        let cancel = Cancel::default();
        let long = dialog.op.long();
        self.notify(format!("{label}…"));
        let job = Job { id, cancel: cancel.clone(), work: work.clone() };
        self.operations_mut().running.insert(id, Running { dialog, work, destination, label, cancel, progress: None });
        if long {
            self.open_overlay(Overlay::Progress { selected: self.operations().running.len() - 1 });
        } else {
            self.close_overlay();
        }
        vec![Effect::File(Box::new(job))]
    }

    pub(super) fn progress_key(&mut self, selected: usize, code: KeyCode) -> Vec<Effect> {
        let count = self.operations().running.len();
        let selected = match code {
            KeyCode::Esc | KeyCode::Enter => return Vec::new(),
            KeyCode::Up => selected.saturating_sub(1),
            KeyCode::Down => (selected + 1).min(count.saturating_sub(1)),
            KeyCode::Char('c') => {
                if let Some(running) = self.operations_mut().running.values_mut().nth(selected) {
                    running.cancel.cancel();
                    running.progress = Some("cancelling…".into());
                    let text = format!("{}: cancelling…", running.label);
                    self.notify(text);
                }
                selected
            }
            _ => selected,
        };
        self.open_overlay(Overlay::Progress { selected });
        Vec::new()
    }

    /// News of a job: its progress, or how it ended.
    pub(super) fn job_news(&mut self, id: u64, news: News) {
        if self.searches().running(id) {
            self.search_news(id, news);
            return;
        }
        match news {
            News::Progress(progress) => {
                if let Some(running) = self.operations_mut().running.get_mut(&id)
                    && !running.cancel.cancelled()
                {
                    running.progress = Some(progress);
                }
            }
            News::Notice(text) => self.notify(text),
            News::Ended(outcome) => {
                let Some(running) = self.operations_mut().running.remove(&id) else { return };
                if matches!(self.overlay(), Some(Overlay::Progress { .. })) && self.operations().running.is_empty() {
                    self.close_overlay();
                }
                self.ended(running, outcome);
            }
            // A search's news, for a search no longer kept.
            News::Hits(_) | News::Searched(_) => {}
        }
    }

    /// A job ended: told in the notice, with the dialog again on a conflict
    /// or a host with no Trash.
    fn ended(&mut self, running: Running, outcome: Outcome) {
        let Running { mut dialog, work, destination, label, .. } = running;
        let free = matches!(self.overlay(), None | Some(Overlay::Progress { .. }));
        match outcome {
            Outcome::Done(done) => self.done(&dialog, &work, destination.as_ref(), &done),
            Outcome::Exists { location, kind } => {
                let at = self
                    .workspaces()
                    .iter()
                    .find(|space| space.workspace_id == location.workspace_id)
                    .and_then(|space| {
                        let segments: Vec<String> = location.segments.iter().map(|name| name.value.clone()).collect();
                        host_path(space.row("root", &location.root_id)?, &segments)
                    })
                    .unwrap_or_else(|| crate::files::display(&location));
                let text = format!("{label}: a {} is in the way at {at}; nothing changed", kind_name(kind));
                match (free, destination) {
                    (true, Some(destination)) if !matches!(work, Work::Mkdir { .. }) => {
                        dialog.stage = Stage::Conflict { at, kind, work: Box::new(work), destination };
                        self.open_overlay(Overlay::Entry(Box::new(dialog)));
                        self.notify(text);
                    }
                    (true, _) => {
                        // The status line says it ended, not that it runs.
                        self.notify(format!(
                            "{}: a {} is in the way at {at}; nothing changed",
                            dialog.op.title(),
                            kind_name(kind)
                        ));
                        dialog.stage = Stage::Ask;
                        dialog.reason = Some(format!("a {} is in the way at {at}; type another name", kind_name(kind)));
                        self.open_overlay(Overlay::Entry(Box::new(dialog)));
                    }
                    (false, _) => self.notify(text),
                }
            }
            Outcome::NoTrash(reason) if free => {
                dialog.stage = Stage::NoTrash(reason);
                self.open_overlay(Overlay::Entry(Box::new(dialog)));
            }
            Outcome::NoTrash(reason) => self.notify(format!("{label}: {reason}; nothing was deleted")),
            Outcome::Changed(reason) | Outcome::Stopped(reason) | Outcome::Failed(reason) => {
                self.notify(format!("{label}: {reason}"));
            }
            Outcome::Unknown(reason) => {
                self.notify(format!("{label}: the outcome is unknown ({reason}); look before trying again"));
            }
        }
    }

    /// A job that finished: open documents follow or are marked deleted,
    /// and the folders it touched are listed again.
    fn done(&mut self, dialog: &Dialog, work: &Work, destination: Option<&Destination>, done: &Done) {
        let subject = &dialog.subject;
        self.files_changed(&subject.workspace);
        if let Some(destination) = destination {
            self.files_changed(&destination.workspace);
        }
        let parent = subject.segments[..subject.segments.len().saturating_sub(1)].to_vec();
        let mut extra = String::new();
        if done.replaced {
            extra.push_str("; what was there went to Trash");
        }
        if done.skipped > 0 {
            let _ = write!(extra, "; {} entries that are neither files nor folders were skipped", done.skipped);
        }
        if done.kept {
            extra.push_str("; the source is kept, since not everything was moved");
        }
        let to = destination.map(|destination| destination.path.clone()).unwrap_or_default();
        let text = match (dialog.op, work) {
            (Op::NewFolder, _) if done.unchanged => format!("{to} is a folder already"),
            (Op::NewFolder, _) => format!("Made folder {to}"),
            (Op::Rename, _) => format!(
                "Renamed {} to {}",
                subject.name(),
                destination.map_or("", |d| d.segments.last().map_or("", String::as_str))
            ),
            (Op::Duplicate, _) => format!("Duplicated {} as {to}", subject.name()),
            (Op::MoveTo, _) => format!("Moved {} to {to}", subject.name()),
            (Op::CopyTo, _) => format!("Copied {} to {to}", subject.name()),
            (Op::Trash, Work::Delete { permanent: true, .. }) => format!("Deleted {} permanently", subject.what()),
            (Op::Trash, _) => format!("Moved {} to Trash", subject.what()),
        };
        self.notify(format!("{text}{extra}"));
        match work {
            Work::Mkdir { .. } => {
                if let Some(destination) = destination {
                    for depth in subject.segments.len()..destination.segments.len() {
                        self.relist(&destination.workspace, &destination.root, &destination.segments[..depth]);
                    }
                }
                return;
            }
            Work::Delete { .. } => self.mark_deleted(&subject.workspace, &subject.path, subject.separator),
            Work::Within { moving: true, .. } | Work::Transfer { moving: true, .. } if !done.kept => {
                if let Some(destination) = destination {
                    self.follow(
                        (&subject.workspace, &subject.path),
                        (&destination.workspace, &destination.path),
                        subject.separator,
                    );
                    self.rehome(&destination.workspace, &destination.path, &destination.root, subject.separator);
                }
            }
            _ => {}
        }
        self.relist(&subject.workspace, &subject.root, &parent);
        if let Some(destination) = destination {
            let above = &destination.segments[..destination.segments.len().saturating_sub(1)];
            self.relist(&destination.workspace, &destination.root, above);
        }
    }

    /// Documents at or under `path`: their keys and what follows the path.
    fn documents_under(&self, workspace: &str, path: &str, separator: char) -> Vec<(DocKey, String)> {
        self.docs()
            .keys()
            .filter(|(name, _)| name == workspace)
            .filter_map(|key| {
                let rest = key.1.strip_prefix(path)?;
                (rest.is_empty() || rest.starts_with(separator)).then(|| (key.clone(), rest.to_string()))
            })
            .collect()
    }

    /// Open documents at or under a moved entry follow it: their tabs show
    /// the new path, their text and drafts are kept, and they are watched
    /// and read there. A draft's revision is checked again before it saves.
    pub(super) fn follow(&mut self, from: (&str, &str), to: (&str, &str), separator: char) {
        let index_of = |app: &Self, name: &str| app.workspaces().iter().position(|space| space.name == name);
        for (key, rest) in self.documents_under(from.0, from.1, separator) {
            let Some(mut doc) = self.documents_mut().remove(&key) else { continue };
            let new_key: DocKey = (to.0.to_string(), format!("{}{rest}", to.1));
            doc.cancel_all();
            if doc.watched
                && let (Some(location), Some(index)) = (doc.location.take(), index_of(self, &key.0))
            {
                self.queue(Effect::Link(index, Command::Files(FileCommand::Unwatch(location))));
            }
            doc.location = None;
            doc.watched = false;
            doc.reading = None;
            doc.recheck = true;
            doc.deleted = false;
            doc.stale = None;
            doc.problem = None;
            for content in [&mut doc.content, &mut doc.server].into_iter().flatten() {
                content.outdated = true;
            }
            if let Some(mut old) = self.documents_mut().insert(new_key.clone(), doc) {
                // A document open at the destination was replaced; its tabs
                // show the arriving one.
                old.cancel_all();
                if old.watched
                    && let (Some(location), Some(index)) = (old.location, index_of(self, &new_key.0))
                {
                    self.queue(Effect::Link(index, Command::Files(FileCommand::Unwatch(location))));
                }
            }
            let before = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
            let after = Resource::File { workspace: new_key.0.clone(), path: new_key.1.clone() };
            for tab in &mut self.panels_mut().tabs {
                if tab.view == before {
                    tab.view = after.clone();
                }
            }
            if let Some(presentation) = self.panels_mut().presentation.remove(&before.key()) {
                self.panels_mut().presentation.insert(after.key(), presentation);
            }
            if let Some(group) = self.panels_mut().placement.remove(&before.key()) {
                self.panels_mut().placement.insert(after.key(), group);
            }
        }
        self.mark_dirty();
    }

    /// Tabs of documents at or under a moved entry's new place take the
    /// project of that place: the one they had when it lists the root, else
    /// the first project of the workspace listing it, else none. Focus mode
    /// then shows them with that project.
    fn rehome(&mut self, workspace: &str, path: &str, root: &Id, separator: char) {
        let projects: Vec<String> = self
            .workspace(workspace)
            .map(|space| {
                space
                    .projects()
                    .into_iter()
                    .filter(|project| space.roots_of(&project.id).iter().any(|row| row.id == *root))
                    .map(|project| project.id.as_str().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let under: Vec<String> =
            self.documents_under(workspace, path, separator).into_iter().map(|(key, _)| key.1).collect();
        for tab in &mut self.panels_mut().tabs {
            let Resource::File { workspace: at, path } = &tab.view else { continue };
            if at != workspace || !under.contains(path) {
                continue;
            }
            let kept = tab.home.as_ref().filter(|home| home.workspace == workspace && projects.contains(&home.project));
            tab.home = kept.cloned().or_else(|| {
                projects
                    .first()
                    .map(|project| ProjectRef { workspace: workspace.to_string(), project: project.clone() })
            });
        }
    }

    /// Open documents at or under a deleted entry are marked Deleted on
    /// host; they keep their text, and Save restores the file.
    pub(super) fn mark_deleted(&mut self, workspace: &str, path: &str, separator: char) {
        let index = self.workspaces().iter().position(|space| space.name == workspace);
        for (key, _) in self.documents_under(workspace, path, separator) {
            let Some(doc) = self.documents_mut().get_mut(&key) else { continue };
            if doc.new_file || doc.deleted {
                continue;
            }
            doc.deleted = true;
            doc.reading = None;
            doc.recheck = false;
            doc.refresh = super::document::Refresh::default();
            if doc.watched
                && let (Some(location), Some(index)) = (doc.location.clone(), index)
            {
                doc.watched = false;
                self.queue(Effect::Link(index, Command::Files(FileCommand::Unwatch(location))));
            }
        }
        self.documents_mut().forget_reads(|key| key.0 == workspace && key.1.starts_with(path));
    }

    pub(super) fn draw_entry(&mut self, dialog: &Dialog, area: Rect, buf: &mut Buffer) {
        let (dim, bold, input) =
            (self.styles().of(Role::TextMuted), self.styles().of(Role::Title), self.styles().of(Role::Input));
        let subject = &dialog.subject;
        let project = subject
            .project
            .as_ref()
            .and_then(|project| Some(self.workspace(&subject.workspace)?.project_name(project)))
            .map(|name| format!(" › {name}"))
            .unwrap_or_default();
        let place = format!("{}{project}", subject.workspace);
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        let choices: Vec<(char, String)> = match &dialog.stage {
            Stage::Ask => match dialog.op {
                Op::Trash => {
                    lines.push(Line::styled(format!("Move {} to Trash?", subject.what()), bold));
                    lines.push(Line::from(format!("{} · {place}", subject.path)));
                    lines.push(Line::styled("The host's Trash keeps it; Scry does not restore from Trash.", dim));
                    vec![('\n', "Move to Trash".into()), ('\u{1b}', "Cancel".into())]
                }
                Op::NewFolder => {
                    lines.push(Line::from(format!("In {} · {place}", subject.path)));
                    lines.push(Line::styled(format!("Name: {}▏", dialog.name), input));
                    lines.push(Line::styled("Use / for folders inside it; any that are missing are made.", dim));
                    vec![('\n', "Make folder".into()), ('\u{1b}', "Cancel".into())]
                }
                Op::Rename | Op::Duplicate => {
                    let verb = if dialog.op == Op::Rename { "Rename" } else { "Duplicate" };
                    lines.push(Line::from(format!("{verb} {} · {place}", subject.path)));
                    lines.push(Line::styled(format!("Name: {}▏", dialog.name), input));
                    let what =
                        if dialog.op == Op::Rename { "Open documents follow it." } else { "The copy goes beside it." };
                    lines.push(Line::styled(what, dim));
                    vec![('\n', verb.into()), ('\u{1b}', "Cancel".into())]
                }
                Op::MoveTo | Op::CopyTo => {
                    let verb = if dialog.op == Op::MoveTo { "Move" } else { "Copy" };
                    lines.push(Line::from(format!("{verb} {} · {place}", subject.path)));
                    if let Some(browser) = &dialog.browser {
                        lines.push(Line::styled(format!("To: {}", browser.crumb(self.workspaces())), bold));
                    }
                    rows = self.browser_rows(dialog);
                    lines.push(Line::styled(format!("Name: {}▏", dialog.name), input));
                    lines.push(Line::styled("↑↓ select · → or Enter opens · ← up · Enter on ✓ chooses", dim));
                    vec![('\n', "Open or choose".into()), ('\u{1b}', "Cancel".into())]
                }
            },
            Stage::Conflict { at, kind, work, .. } => {
                lines.push(Line::styled(format!("A {} is already at {at}.", kind_name(*kind)), bold));
                lines.push(Line::from(format!(
                    "Replace sends that {} to Trash first, then {}; or type another name.",
                    kind_name(*kind),
                    match **work {
                        Work::Within { moving: true, .. } | Work::Transfer { moving: true, .. } => "moves this here",
                        _ => "copies this here",
                    }
                )));
                vec![('r', "Replace".into()), ('n', "Another name".into()), ('\u{1b}', "Cancel".into())]
            }
            Stage::NoTrash(reason) => {
                lines.push(Line::styled(format!("{} has no Trash: {reason}", subject.workspace), bold));
                lines.push(Line::from(format!(
                    "Nothing was deleted. {} can be deleted permanently instead.",
                    subject.path
                )));
                vec![('d', "Delete permanently…".into()), ('\u{1b}', "Cancel".into())]
            }
            Stage::Permanent => {
                lines.push(Line::styled(format!("Delete {} permanently?", subject.what()), bold));
                lines.push(Line::from(format!("{} · {place}", subject.path)));
                lines.push(Line::from("It cannot be restored: it does not go to a Trash."));
                vec![('d', "Delete permanently".into()), ('\u{1b}', "Cancel".into())]
            }
        };
        if let Some(reason) = &dialog.reason {
            lines.push(Line::from(format!("Not done: {reason}")));
        }
        // The browser's rows go between the "To" line and the name.
        let header = if rows.is_empty() { 0 } else { 2 };
        let shown = rows.len().clamp(usize::from(!rows.is_empty()), 10);
        let mut all: Vec<Line<'static>> = lines[..header].to_vec();
        all.extend(std::iter::repeat_n(Line::from(""), shown));
        all.extend(lines[header..].iter().cloned());
        let (rect, buttons) = choice_dialog(
            area,
            buf,
            dialog.title(),
            all,
            &choices,
            (self.styles(), self.glyphs().set()),
            self.overlay_pointer(),
        );
        self.record([(rect, Hit::Overlay)]);
        if let Some(browser) = &dialog.browser
            && !rows.is_empty()
        {
            let inner = Rect {
                x: rect.x + 1,
                y: rect.y + 1,
                width: rect.width.saturating_sub(2),
                height: rect.height.saturating_sub(2),
            };
            let wide = usize::from(inner.width).max(1);
            let above: usize = lines[..header].iter().map(|line| line.width().max(1).div_ceil(wide)).sum();
            let top = inner.y + u16::try_from(above).unwrap_or(u16::MAX);
            let height = u16::try_from(shown).unwrap_or(u16::MAX).min(inner.bottom().saturating_sub(top));
            let list = Rect { x: inner.x, y: top, width: inner.width, height };
            let (hits, bar) =
                browser.render(&rows, list, buf, (self.styles(), self.glyphs().set()), self.overlay_pointer());
            for (rect, index) in hits {
                self.record([(rect, Hit::Picker(index))]);
            }
            if let Some(bar) = bar.filter(|bar| bar.track.x < rect.right()) {
                self.draw_bar(buf, bar, Scrolls::Browser, (true, Role::SurfaceRaised));
            }
        }
        self.record_buttons(buttons);
    }

    pub(super) fn draw_progress(&mut self, selected: usize, area: Rect, buf: &mut Buffer) {
        let mut lines = Vec::new();
        for (index, running) in self.operations().running.values().enumerate() {
            let style = self.styles().of(if index == selected { Role::SurfaceSelected } else { Role::Text });
            lines.push(Line::styled(running.label.clone(), style));
            let progress = running.progress.clone().unwrap_or_else(|| "starting…".into());
            lines.push(Line::styled(format!("  {progress}"), self.styles().of(Role::TextMuted)));
        }
        if lines.is_empty() {
            lines.push(Line::from("Nothing is running."));
        }
        let choices = [('c', "Cancel".to_string()), ('\u{1b}', "Hide".to_string())];
        let (rect, buttons) = choice_dialog(
            area,
            buf,
            "File operations",
            lines,
            &choices,
            (self.styles(), self.glyphs().set()),
            self.overlay_pointer(),
        );
        self.record([(rect, Hit::Overlay)]);
        self.record_buttons(buttons);
    }
}

#[cfg(test)]
mod tests;
