//! Scratches (spec 020, New file and scratches 2–4): documents with no
//! file, `Scratch-N` in a project, kept only in the recovery store as
//! records with no location. New scratch opens one at once and sends
//! nothing to the host. Closing its tab asks nothing and hides it; it stays
//! hidden across restarts, listed in its project's Scratch group, where
//! choosing it, or Find file, opens it again. Discard scratch… deletes it
//! for good after one question.
//!
//! A scratch's [`DocKey`] holds [`document::scratch_path`], which no host
//! path can be, so a scratch never meets a file.

use std::collections::{BTreeMap, BTreeSet};

use scryne_protocol::types::Id;

use super::app::{App, Overlay};
use super::buffer::Buffer;
use super::commands::{Item, Target};
use super::document::{self, DocKey, Document, Scratch, State};
use super::editing::{Answer, Ask, key_resource};
use super::layout::Role;
use super::panels::{ProjectRef, Resource};
use super::recovery::HELD_ELSEWHERE;

/// What a new scratch's name starts with; its number follows.
pub const PREFIX: &str = "Scratch-";

/// The first `Scratch-N` none of `taken` is, N counting from 1.
pub fn next_name<'a>(taken: impl IntoIterator<Item = &'a str>) -> String {
    let used: BTreeSet<u64> = taken.into_iter().filter_map(|name| name.strip_prefix(PREFIX)?.parse().ok()).collect();
    // Of the first `used.len() + 1` numbers one is free.
    let most = u64::try_from(used.len()).map_or(u64::MAX, |count| count.saturating_add(1));
    let number = (1..=most).find(|number| !used.contains(number)).unwrap_or(most);
    format!("{PREFIX}{number}")
}

/// How scratches are ordered in their group: `Scratch-N` by N, then any
/// other name.
fn order(name: &str) -> (bool, u64, &str) {
    match name.strip_prefix(PREFIX).and_then(|number| number.parse().ok()) {
        Some(number) => (false, number, name),
        None => (true, 0, name),
    }
}

/// A scratch's row in its project's Scratch group: its name and first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub first: String,
}

/// Every project's scratches, by workspace name and project.
pub type Scratches = BTreeMap<(String, Id), Vec<Listed>>;

impl App {
    /// The scratches open or hidden, by project, in their group's order.
    pub(super) fn scratches(&self) -> Scratches {
        let mut found: Scratches = BTreeMap::new();
        for ((workspace, _), doc) in self.docs() {
            let Some(scratch) = doc.scratch.as_ref().filter(|_| !doc.discarded) else { continue };
            let Ok(project) = Id::new(&scratch.project) else { continue };
            let first = doc.text().and_then(|text| text.lines().next()).unwrap_or_default().trim().to_string();
            found.entry((workspace.clone(), project)).or_default().push(Listed { name: scratch.name.clone(), first });
        }
        for listed in found.values_mut() {
            listed.sort_by(|a, b| order(&a.name).cmp(&order(&b.name)));
        }
        found
    }

    /// The scratches of one project, in their group's order.
    pub(super) fn scratches_of(&self, workspace: &str, project: &Id) -> Vec<Listed> {
        self.scratches().remove(&(workspace.to_string(), project.clone())).unwrap_or_default()
    }

    /// New scratch: `Scratch-N` in the target's project (its row's, or its
    /// tab's), else the active one, with the next unused N. It opens at
    /// once in Editing draft; its record is committed at the next
    /// checkpoint and nothing goes to the host.
    pub(super) fn new_scratch(&mut self, target: &Target) {
        let Some((workspace, project)) = self.resolve_project(target).or_else(|| self.nav().active.clone()) else {
            self.notify("New scratch: activate a project first; a scratch belongs to a project");
            return;
        };
        if self.recovery().read_only().is_some() {
            self.notify(format!("New scratch: {HELD_ELSEWHERE}, so a scratch would not be kept"));
            return;
        }
        let taken: Vec<String> =
            self.scratches_of(&workspace, &project).into_iter().map(|listed| listed.name).collect();
        let name = next_name(taken.iter().map(String::as_str));
        let scratch = Scratch { name: name.clone(), project: project.as_str().to_string() };
        let key = (workspace.clone(), scratch.path());
        let mut doc = Document::new('/');
        doc.state = State::Editing;
        doc.buffer = Some(Buffer::new(""));
        doc.recheck = false;
        doc.scratch = Some(scratch);
        self.documents_mut().insert(key.clone(), doc);
        self.open_scratch(&key);
        let label = self.project_label(&workspace, &project);
        self.notify(format!("{name} in {label}: no file; kept until you discard it, closed or not"));
    }

    /// Opens a scratch's tab, or focuses the one open: an ordinary tab,
    /// never Temporary, in its project.
    pub(super) fn open_scratch(&mut self, key: &DocKey) -> bool {
        let Some(scratch) = self.documents().get(key).and_then(|doc| doc.scratch.clone()) else { return false };
        let home = ProjectRef { workspace: key.0.clone(), project: scratch.project };
        self.open_resource(key_resource(key), Role::Scratch, Some(home), None);
        true
    }

    /// The scratch a command's target names: its row or its tab.
    pub(super) fn scratch_target(&self, target: &Target) -> Option<DocKey> {
        let Item::File { workspace, path } = &target.item else { return None };
        let key = (workspace.clone(), path.clone());
        self.documents().get(&key).is_some_and(|doc| doc.scratch.is_some()).then_some(key)
    }

    /// Discard scratch…: one question naming it and its line count.
    pub(super) fn ask_discard_scratch(&mut self, key: &DocKey) {
        let Some(doc) = self.documents().get(key) else { return };
        let Some(scratch) = &doc.scratch else { return };
        let lines = doc.text().map_or(0, |text| text.lines().count());
        let project = Id::new(&scratch.project)
            .map_or_else(|_| scratch.project.clone(), |project| self.project_label(&key.0, &project));
        let ask = Ask {
            title: "Discard scratch?".into(),
            lines: vec![
                format!("{} in {project} has {lines} line{}.", scratch.name, if lines == 1 { "" } else { "s" }),
                "Discarding deletes it for good: it has no file, and no copy is kept.".into(),
            ],
            choices: vec![
                ('d', "Discard".into(), Answer::DiscardScratch(key.clone())),
                ('c', "Cancel".into(), Answer::Cancel),
            ],
        };
        self.open_overlay(Overlay::Ask(Box::new(ask)));
    }

    /// Deletes a scratch for good: its tab closes and its record goes.
    pub(super) fn discard_scratch(&mut self, key: &DocKey) {
        let Some(name) = self.documents().get(key).and_then(|doc| doc.scratch.as_ref()).map(|s| s.name.clone()) else {
            return;
        };
        let resource: Resource = key_resource(key);
        let tabs: Vec<u64> = self.panels().tabs.iter().filter(|tab| tab.view == resource).map(|tab| tab.id).collect();
        for tab in tabs {
            self.close_tab(tab);
        }
        self.notify(format!("Discarded {name}"));
        // Says so in its place when the record could not be removed.
        self.discard_draft(key);
        self.documents_mut().remove(key);
        self.mark_dirty();
    }

    /// The navigator's Scratch groups, brought in line with the documents.
    pub(super) fn list_scratches(&mut self) {
        let scratches = self.scratches();
        self.nav_mut().scratches = scratches;
    }
}

/// Whether a tab's view is a scratch, whose name its strip draws in italic.
pub fn is_scratch_view(view: &Resource) -> bool {
    matches!(view, Resource::File { path, .. } if document::is_scratch(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_name_takes_the_first_number_unused() {
        assert_eq!(next_name([]), "Scratch-1");
        assert_eq!(next_name(["Scratch-1", "Scratch-2"]), "Scratch-3");
        assert_eq!(next_name(["Scratch-2", "Meeting notes"]), "Scratch-1");
        let mut names = ["Scratch-10", "Notes", "Scratch-2"];
        names.sort_by_key(|name| order(name));
        assert_eq!(names, ["Scratch-2", "Scratch-10", "Notes"]);
    }
}
