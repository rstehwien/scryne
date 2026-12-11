//! Save as… (spec 020, New file and scratches 5 and 6): the [location
//! browser](super::location) steps through a workspace, a project and a
//! folder of its Files tree, then a name step whose name may hold new
//! folders. It starts at the document's folder, or at a scratch's project.
//!
//! The save creates the file only if nothing has its name, making missing
//! folders first, in any connected workspace; the original file is kept.
//! Until the save is confirmed nothing changes. Once it is (questions 04,
//! 2, the draft in use), the tab, with its text and undo history, is the
//! new file's, in its project, which becomes the active one so Focus mode
//! keeps showing it: a scratch leaves its Scratch group, and an edited
//! original's draft and recovery record go with it, leaving the original
//! file as it is on its host.
//!
//! A name in use, for Save as and for New file's first save alike, is
//! looked at ([`FileCommand::Probe`]) and then offers Another name…, back
//! to the name step, or Replace, which saves over the file at the revision
//! it has now.

use std::collections::BTreeMap;
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use scryne_protocol::types::{FileVersion, Id, Location, Name, Revision};
use serde::{Deserialize, Serialize};

use super::app::{App, Effect, Hit, Overlay, Scrolls};
use super::browse::host_path;
use super::commands::Item;
use super::document::{DocKey, Saving};
use super::editing::{SAVE_DEADLINE_MS, choice_dialog, key_resource, name_of};
use super::fetch::{FileCommand, Probed};
use super::layout::Role as Routing;
use super::link::Command;
use super::location::{Browser, Chosen, Level, Row, Step};
use super::model::field;
use super::panels::ProjectRef;
use super::save::{SaveOutcome, SaveRequest};
use super::style::Role;
use crate::run::wall_ms;

/// Where Save as writes: a file under a root of a workspace. A draft's
/// recovery record keeps it with a Save as in flight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub workspace: String,
    /// The project whose folder was chosen, which the tab then belongs to.
    pub project: Option<Id>,
    pub root: Id,
    /// The file's names below the root.
    pub segments: Vec<String>,
    /// The name held folders: the save makes the file's folder first, with
    /// any missing above it.
    pub folders: bool,
    /// The file's path on its host.
    pub path: String,
    pub separator: char,
}

impl Target {
    /// The document it becomes.
    pub fn key(&self) -> DocKey {
        (self.workspace.clone(), self.path.clone())
    }

    fn name(&self) -> &str {
        self.segments.last().map_or("", String::as_str)
    }

    /// The folder it is in, as the browser chooses one.
    fn folder(&self) -> Option<Chosen> {
        Some(Chosen {
            workspace: self.workspace.clone(),
            project: self.project.clone()?,
            root: self.root.clone(),
            segments: self.segments[..self.segments.len().saturating_sub(1)].to_vec(),
        })
    }

    /// The browser at its name step, or at its workspace's projects when
    /// its project is not known.
    fn name_step(&self) -> Browser {
        match self.folder() {
            Some(chosen) => Browser::named(chosen, self.name()),
            None => Browser::in_workspace(&self.workspace).naming(self.name()),
        }
    }
}

/// Where the dialog stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Choosing the folder and the name.
    Ask,
    /// The name is in use: Replace, at `revision` (a file's, when it is
    /// one), or another name.
    Conflict { target: Target, revision: Option<Revision> },
}

/// Save as's dialog, for the document `key`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub key: DocKey,
    pub browser: Browser,
    /// Why the last name was refused.
    pub reason: Option<String>,
    pub stage: Stage,
}

impl Dialog {
    pub fn title(&self) -> &'static str {
        match self.stage {
            Stage::Ask => "Save as…",
            Stage::Conflict { .. } => "Name in use",
        }
    }

    /// Pasted text goes into the name at the name step.
    pub fn paste(&mut self, text: &str) {
        if self.stage == Stage::Ask
            && let Some(name) = self.browser.typing()
        {
            name.extend(text.chars().filter(|c| !c.is_control()));
            self.reason = None;
        }
    }
}

/// What only Save as uses: the names in use being looked at, by request
/// number, before the conflict dialog opens.
#[derive(Default)]
pub struct Checks {
    waiting: BTreeMap<u64, (DocKey, Target)>,
}

impl App {
    /// Why Save as cannot run on a document now.
    pub(super) fn check_save_as(&self, key: &DocKey) -> Result<(), String> {
        let doc = self.documents().get(key).ok_or("the document is not open")?;
        doc.editable()?;
        if doc.saving.as_ref().is_some_and(|saving| saving.unknown.is_some()) {
            return Err("the last save's outcome is being looked up".into());
        }
        if doc.saving.is_some() {
            return Err("a save is under way".into());
        }
        if doc.queued.is_some() {
            return Err("a save is waiting for the file to be read again".into());
        }
        Ok(())
    }

    /// Save as…: the location browser at the document's folder, or at a
    /// scratch's project, its name to start the name step with.
    pub(super) fn save_as(&mut self, key: &DocKey) {
        if let Err(reason) = self.check_save_as(key) {
            self.notify(format!("Save as: {reason}"));
            return;
        }
        let Some(doc) = self.documents().get(key) else { return };
        let browser = if let Some(scratch) = &doc.scratch {
            match Id::new(&scratch.project) {
                Ok(project) => Browser::in_project(&key.0, project),
                Err(_) => Browser::in_workspace(&key.0),
            }
            .naming(&scratch.name)
        } else {
            let item = Item::File { workspace: key.0.clone(), path: key.1.clone() };
            let browser = match self.place(&item) {
                Some(place) => {
                    let parent = place.segments[..place.segments.len().saturating_sub(1)].to_vec();
                    match place.project {
                        Some(project) => Browser::at(&place.workspace, project, place.root, parent),
                        None => Browser::in_workspace(&place.workspace),
                    }
                }
                None => Browser::in_workspace(&key.0),
            };
            browser.naming(name_of(&key.1))
        };
        self.open_overlay(Overlay::SaveAs(Box::new(Dialog {
            key: key.clone(),
            browser,
            reason: None,
            stage: Stage::Ask,
        })));
    }

    /// The browser's rows.
    pub(super) fn save_as_rows(&self, dialog: &Dialog) -> Vec<Row> {
        match dialog.stage {
            Stage::Ask => dialog.browser.rows(self.workspaces(), "Save"),
            Stage::Conflict { .. } => Vec::new(),
        }
    }

    fn keep_save_as(&mut self, dialog: Dialog) -> Vec<Effect> {
        self.open_overlay(Overlay::SaveAs(Box::new(dialog)));
        Vec::new()
    }

    fn refuse_save_as(&mut self, mut dialog: Dialog, reason: String) -> Vec<Effect> {
        dialog.reason = Some(reason);
        self.keep_save_as(dialog)
    }

    pub(super) fn save_as_key(&mut self, mut dialog: Dialog, key: KeyEvent) -> Vec<Effect> {
        let typing = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let naming = matches!(dialog.browser.level, Level::Name(_));
        match (&dialog.stage, key.code) {
            (_, KeyCode::Esc) => Vec::new(),
            (Stage::Conflict { target, revision }, KeyCode::Char('r')) => {
                let (target, revision) = (target.clone(), revision.clone());
                self.send_save_as(&dialog.key, target, revision)
            }
            (Stage::Conflict { target, .. }, KeyCode::Char('n')) => {
                let reason = format!("{} is taken; type another name", target.path);
                dialog.browser = target.name_step();
                dialog.stage = Stage::Ask;
                self.refuse_save_as(dialog, reason)
            }
            (Stage::Ask, KeyCode::Enter) if naming => self.submit_save_as(dialog),
            (Stage::Ask, KeyCode::Up | KeyCode::Down) => {
                let count = self.save_as_rows(&dialog).len();
                dialog.browser.step(if key.code == KeyCode::Up { -1 } else { 1 }, count);
                self.keep_save_as(dialog)
            }
            (Stage::Ask, KeyCode::Left) => {
                dialog.browser.up();
                dialog.reason = None;
                self.keep_save_as(dialog)
            }
            (Stage::Ask, KeyCode::Right | KeyCode::Enter) => {
                let rows = self.save_as_rows(&dialog);
                let step = if key.code == KeyCode::Enter {
                    dialog.browser.activate(&rows)
                } else {
                    dialog.browser.open(&rows)
                };
                dialog.reason = None;
                match step {
                    Step::Refused(reason) => self.refuse_save_as(dialog, reason),
                    Step::Stay | Step::Chosen(_) => self.keep_save_as(dialog),
                }
            }
            (Stage::Ask, KeyCode::Backspace) => {
                if let Some(name) = dialog.browser.typing() {
                    name.pop();
                    dialog.reason = None;
                }
                self.keep_save_as(dialog)
            }
            (Stage::Ask, KeyCode::Char(c)) if typing => {
                if let Some(name) = dialog.browser.typing() {
                    name.push(c);
                    dialog.reason = None;
                }
                self.keep_save_as(dialog)
            }
            _ => self.keep_save_as(dialog),
        }
    }

    /// A click on a browser row selects it and steps into it; at the name
    /// step, its one row goes back to the folders.
    pub(super) fn save_as_click(&mut self, mut dialog: Dialog, row: usize) -> Vec<Effect> {
        if matches!(dialog.browser.level, Level::Name(_)) {
            dialog.browser.up();
            return self.keep_save_as(dialog);
        }
        dialog.browser.selected = row;
        self.save_as_key(dialog, super::app::plain(KeyCode::Enter))
    }

    /// The name entered: checked, then saved, creating the file only if
    /// nothing has its name.
    fn submit_save_as(&mut self, dialog: Dialog) -> Vec<Effect> {
        let Some(chosen) = dialog.browser.chosen() else { return self.keep_save_as(dialog) };
        let Some(root) = self.workspace(&chosen.workspace).and_then(|space| space.row("root", &chosen.root)).cloned()
        else {
            let reason = format!("{}'s folders are not known yet", chosen.workspace);
            return self.refuse_save_as(dialog, reason);
        };
        let separator = super::places::separator(&root);
        let (chosen, names) = match dialog.browser.entered(separator) {
            Ok(entered) => entered,
            Err(reason) => return self.refuse_save_as(dialog, reason),
        };
        let mut segments = chosen.segments.clone();
        segments.extend(names.iter().cloned());
        let Some(path) = host_path(&root, &segments) else {
            return self.refuse_save_as(dialog, "where that is on its host is not known".into());
        };
        let target = Target {
            workspace: chosen.workspace.clone(),
            project: Some(chosen.project),
            root: chosen.root,
            segments,
            folders: names.len() > 1,
            path,
            separator,
        };
        if target.key() == dialog.key {
            return self.refuse_save_as(dialog, "that is this document's own file; Save (Ctrl+S) saves it".into());
        }
        if self.documents().get(&target.key()).is_some_and(|doc| doc.state == super::document::State::Editing) {
            let reason = format!("{} is open here with a draft; save or close it first", target.path);
            return self.refuse_save_as(dialog, reason);
        }
        if !self.workspace(&target.workspace).is_some_and(super::model::Workspace::live) {
            let reason = format!("{} is not connected; try again once it is", target.workspace);
            return self.refuse_save_as(dialog, reason);
        }
        self.send_save_as(&dialog.key, target, None)
    }

    /// Sends the document's text to `target`: created only if absent, or
    /// with `expected`, saved over the file at that revision.
    pub(super) fn send_save_as(&mut self, key: &DocKey, target: Target, expected: Option<Revision>) -> Vec<Effect> {
        let Some(index) = self.workspaces().iter().position(|space| space.name == target.workspace) else {
            return Vec::new();
        };
        if !self.workspaces()[index].live() {
            self.notify(format!("Save as: {} is not connected; try again once it is", target.workspace));
            return Vec::new();
        }
        let workspace_id = self.workspaces()[index].workspace_id.clone();
        let Some(doc) = self.documents_mut().get_mut(key) else { return Vec::new() };
        if doc.saving.is_some() {
            self.notify("Save as: a save is under way");
            return Vec::new();
        }
        let Some(buffer) = &doc.buffer else { return Vec::new() };
        let bytes = Arc::new(buffer.text().as_bytes().to_vec());
        let file = Location {
            workspace_id,
            root_id: target.root.clone(),
            segments: target.segments.iter().map(Name::utf8).collect(),
        };
        let folder = target.folders.then(|| {
            let mut folder = file.clone();
            folder.segments.pop();
            folder
        });
        let operation = scryned::server::new_id();
        let replacing = expected.is_some();
        let request = SaveRequest {
            operation: operation.clone(),
            file,
            folder,
            expected,
            bytes: bytes.clone(),
            deadline_ms: SAVE_DEADLINE_MS,
        };
        let path = target.path.clone();
        doc.saving = Some(Saving {
            operation,
            generation: doc.generation,
            bytes,
            sent_ms: wall_ms(),
            unknown: None,
            looking: false,
            close: None,
            to: Some(Box::new(target)),
        });
        let name = name_of(&key.1).to_string();
        self.notify(if replacing {
            format!("Saving {name} over {path}…")
        } else {
            format!("Saving {name} as {path}…")
        });
        vec![Effect::Link(index, Command::Save(request))]
    }

    /// Save as's outcome: the document becomes the new file once it is
    /// confirmed; otherwise it stays as it was.
    pub(super) fn saved_as(&mut self, key: DocKey, mut saving: Saving, target: Target, outcome: SaveOutcome) {
        let path = target.path.clone();
        let text = match outcome {
            SaveOutcome::Saved(version) => {
                self.become_file(&key, &saving, &target, *version);
                return;
            }
            SaveOutcome::Conflict(_) => {
                self.notify(format!("{path} already exists, so nothing was written; it is looked at…"));
                self.check_conflict(key, target);
                return;
            }
            SaveOutcome::Failed(reason) | SaveOutcome::NotRun(reason) => {
                format!("Not saved as {path}: {reason}; nothing changed")
            }
            SaveOutcome::Invalid(error) => format!("Not saved as {path}: {error}; nothing changed"),
            SaveOutcome::Unknown { lookup: true, message } => {
                // Looked up on reconnecting, where it was sent.
                let workspace = target.workspace.clone();
                saving.unknown = Some(message.clone());
                saving.to = Some(Box::new(target));
                if let Some(doc) = self.documents_mut().get_mut(&key) {
                    doc.saving = Some(saving);
                }
                format!(
                    "Whether it was saved as {path} is not known yet ({message}); it is looked up when {workspace} is connected"
                )
            }
            SaveOutcome::Unknown { lookup: false, message } => {
                format!("Whether it was saved as {path} is unknown ({message}); look at it before trying again")
            }
        };
        self.notify(text);
    }

    /// The document at `key`, its text confirmed saved at `target`,
    /// becomes that file's: its tabs show it, in the target's project; a
    /// scratch leaves its group; its record and any later typing go with
    /// it, and the original file is left as it is.
    fn become_file(&mut self, key: &DocKey, saving: &Saving, target: &Target, version: FileVersion) {
        let to = target.key();
        let index_of = |app: &Self, name: &str| app.workspaces().iter().position(|space| space.name == name);
        let repository = self
            .workspace(&target.workspace)
            .and_then(|space| space.row("root", &target.root))
            .and_then(|root| field(root, "repositoryId"))
            .and_then(|id| Id::new(id).ok());
        let Some(mut doc) = self.documents_mut().remove(key) else { return };
        doc.cancel_all();
        if doc.watched
            && let (Some(location), Some(index)) = (doc.location.take(), index_of(self, &key.0))
        {
            self.queue(Effect::Link(index, Command::Files(FileCommand::Unwatch(location))));
        }
        let was_scratch = doc.scratch.take().is_some();
        doc.location = Some(version.file.clone());
        doc.repository = repository;
        doc.separator = target.separator;
        doc.watched = false;
        doc.reading = None;
        doc.recheck = false;
        doc.problem = None;
        doc.stale = None;
        doc.server = None;
        doc.changed = false;
        doc.patch = None;
        doc.diffing = None;
        doc.saved(version, &saving.bytes, saving.generation);
        let following = doc.state == super::document::State::Following;
        if let Some(mut old) = self.documents_mut().insert(to.clone(), doc) {
            // A document open at the file, with no draft, gives way.
            old.cancel_all();
            if old.watched
                && let (Some(location), Some(index)) = (old.location, index_of(self, &to.0))
            {
                self.queue(Effect::Link(index, Command::Files(FileCommand::Unwatch(location))));
            }
        }
        let before = key_resource(key);
        let after = key_resource(&to);
        let home = target
            .project
            .as_ref()
            .map(|project| ProjectRef { workspace: target.workspace.clone(), project: project.as_str().to_string() });
        if before != after {
            // A tab already showing the file closes: the one saved shows it.
            let shown: Vec<u64> = self.panels().tabs.iter().filter(|tab| tab.view == after).map(|tab| tab.id).collect();
            for tab in shown {
                self.close_tab(tab);
            }
            for tab in &mut self.panels_mut().tabs {
                if tab.view == before {
                    tab.view = after.clone();
                    tab.role = Routing::Document;
                    tab.temporary = false;
                    if home.is_some() {
                        tab.home.clone_from(&home);
                    }
                }
            }
            if let Some(presentation) = self.panels_mut().presentation.remove(&before.key()) {
                self.panels_mut().presentation.insert(after.key(), presentation);
            }
            if let Some(group) = self.panels_mut().placement.remove(&before.key()) {
                self.panels_mut().placement.insert(after.key(), group);
            }
        }
        // The file's project becomes the active one, so Focus mode keeps
        // showing the tab.
        if let Some(project) = &target.project
            && self.nav().active.as_ref() != Some(&(target.workspace.clone(), project.clone()))
        {
            self.activate_project(&target.workspace, project);
        }
        let name = name_of(&key.1).to_string();
        let mut text =
            if before == after { format!("Saved {name}") } else { format!("Saved {name} as {}", target.path) };
        if was_scratch {
            text.push_str("; the scratch is that file now");
        }
        if !following {
            text.push_str("; your later edits stay in Editing draft");
        }
        self.notify(text);
        self.files_changed(&target.workspace);
        let above = &target.segments[..target.segments.len().saturating_sub(1)];
        for depth in 0..=above.len() {
            self.relist(&target.workspace, &target.root, &above[..depth]);
        }
        self.mark_dirty();
    }

    /// New file's first save found its name in use: the file is looked
    /// at, then the conflict dialog opens.
    pub(super) fn check_taken(&mut self, key: &DocKey) {
        let Some(doc) = self.documents().get(key) else { return };
        let Some(location) = doc.location.clone() else { return };
        let Some(space) = self.workspace(&key.0) else { return };
        let Some(root) = space.row("root", &location.root_id) else { return };
        let item = Item::File { workspace: key.0.clone(), path: key.1.clone() };
        let target = Target {
            workspace: key.0.clone(),
            project: self.place(&item).and_then(|place| place.project),
            root: location.root_id.clone(),
            segments: location.segments.iter().map(|name| name.value.clone()).collect(),
            folders: doc.folder.is_some(),
            path: key.1.clone(),
            separator: super::places::separator(root),
        };
        self.check_conflict(key.clone(), target);
    }

    /// Looks at the file in the way of a save to `target`; the conflict
    /// dialog opens once its revision is known.
    fn check_conflict(&mut self, key: DocKey, target: Target) {
        let Some(index) = self.workspaces().iter().position(|space| space.name == target.workspace) else { return };
        let file = Location {
            workspace_id: self.workspaces()[index].workspace_id.clone(),
            root_id: target.root.clone(),
            segments: target.segments.iter().map(Name::utf8).collect(),
        };
        let mut folder = file.clone();
        folder.segments.pop();
        let request = self.new_request();
        self.checks_mut().waiting.insert(request, (key, target));
        self.queue(Effect::Link(index, Command::Files(FileCommand::Probe { request, folder, file })));
    }

    /// The file in the way was looked at: the conflict dialog opens, with
    /// its revision for Replace. False when the request is not one of
    /// these.
    pub(super) fn conflict_checked(&mut self, request: u64, outcome: Probed) -> bool {
        let Some((key, target)) = self.checks_mut().waiting.remove(&request) else { return false };
        let revision = match outcome {
            Probed::Taken(revision) => revision,
            // Gone since: Replace creates it only if still absent.
            Probed::Free => None,
            Probed::Missing(reason) => {
                self.notify(format!("{}: its folder could not be listed ({reason}); nothing was written", target.path));
                return true;
            }
        };
        let name = target.name().to_string();
        if self.overlay().is_some() {
            self.notify(format!("{name} is taken, so nothing was written; Save as… saves it under another name"));
            return true;
        }
        self.notify(format!("{name} is taken, so nothing was written: Replace or Another name…"));
        let browser = target.name_step();
        self.open_overlay(Overlay::SaveAs(Box::new(Dialog {
            key,
            browser,
            reason: None,
            stage: Stage::Conflict { target, revision },
        })));
        true
    }

    pub(super) fn draw_save_as(&mut self, dialog: &Dialog, area: Rect, buf: &mut Buffer) {
        let (dim, bold, input) =
            (self.styles().of(Role::TextMuted), self.styles().of(Role::Title), self.styles().of(Role::Input));
        let name = match self.documents().get(&dialog.key).and_then(|doc| doc.scratch.as_ref()) {
            Some(scratch) => scratch.name.clone(),
            None => dialog.key.1.clone(),
        };
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        let naming = matches!(dialog.browser.level, Level::Name(_));
        let choices: Vec<(char, String)> = match &dialog.stage {
            Stage::Ask => {
                lines.push(Line::from(format!("Save {name} · {} as a new file", dialog.key.0)));
                lines.push(Line::styled(format!("To: {}", dialog.browser.crumb(self.workspaces())), bold));
                rows = self.save_as_rows(dialog);
                let typed = dialog.browser.name.clone().unwrap_or_default();
                if naming {
                    lines.push(Line::styled(format!("Name: {typed}▏"), input));
                    lines.push(Line::styled(
                        "Use / for new folders; any that are missing are made. It is created only if nothing has its name. ← back to the folders",
                        dim,
                    ));
                    vec![('\n', "Save".into()), ('\u{1b}', "Cancel".into())]
                } else {
                    lines.push(Line::styled(format!("Name: {typed}"), dim));
                    lines.push(Line::styled(
                        "↑↓ select · → or Enter opens · ← up · Enter on ✓ goes on to the name",
                        dim,
                    ));
                    vec![('\n', "Open or choose".into()), ('\u{1b}', "Cancel".into())]
                }
            }
            Stage::Conflict { target, revision } => {
                lines.push(Line::styled(format!("{} already exists at {}.", target.name(), target.path), bold));
                lines.push(Line::from(if revision.is_some() {
                    "Replace saves this text over it, as it is now; Another name… goes back to the name."
                } else {
                    "It is not a file Scry read; Replace creates the file only if it has gone by then. Another name… goes back to the name."
                }));
                lines.push(Line::styled("Nothing was written; the original is kept either way.", dim));
                vec![('r', "Replace".into()), ('n', "Another name…".into()), ('\u{1b}', "Cancel".into())]
            }
        };
        if let Some(reason) = &dialog.reason {
            lines.push(Line::from(format!("Not saved: {reason}")));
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
        if !rows.is_empty() {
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
                dialog.browser.render(&rows, list, buf, (self.styles(), self.glyphs().set()), self.overlay_pointer());
            for (rect, index) in hits {
                self.record([(rect, Hit::Picker(index))]);
            }
            if let Some(bar) = bar.filter(|bar| bar.track.x < rect.right()) {
                self.draw_bar(buf, bar, Scrolls::Browser, (true, Role::SurfaceRaised));
            }
        }
        self.record_buttons(buttons);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_steps_back_to_its_name_in_its_folder() {
        let target = Target {
            workspace: "alpha".into(),
            project: Some(Id::new("p1").unwrap()),
            root: Id::new("r1").unwrap(),
            segments: vec!["docs".into(), "notes.md".into()],
            folders: false,
            path: "/s/atlas/docs/notes.md".into(),
            separator: '/',
        };
        assert_eq!(target.key(), ("alpha".to_string(), "/s/atlas/docs/notes.md".to_string()));
        let browser = target.name_step();
        assert_eq!(browser.name.as_deref(), Some("notes.md"));
        assert!(matches!(&browser.level, Level::Name(chosen) if chosen.segments == ["docs"]));
        let unknown = Target { project: None, ..target };
        assert_eq!(unknown.name_step().level, Level::Projects { workspace: "alpha".into() });
    }
}
