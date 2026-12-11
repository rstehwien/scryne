//! Browsing and finding files: each project's Files tree listed as the
//! navigator shows it, its name filter's hits and Find file's matches from
//! the daemon's name index, Find file's beside the active project's
//! changes. A search answered before the workspace's files changed is
//! asked again.
//!
//! Nothing here does I/O. Listings and name searches are worker commands
//! ([`FileCommand::List`], [`FileCommand::Names`]) that
//! [`App::reconcile_files`] asks for after a draw: a folder a page at a
//! time up to [`LIST_MOST`] entries, and one name search in flight at a
//! time, the latest query waiting its turn. Rendering never waits on them.

use scryne_protocol::methods::{EntryKind, FileEntry, NameHits};
use scryne_protocol::types::{Id, Location, Name, NameEncoding};

use super::app::{App, Effect, Overlay, Pick};
use super::commands::Item;
use super::fetch::{FileCommand, Listed};
use super::link::Command;
use super::model::{Workspace, display, field};
use super::palette::Choice;

/// A folder under a root: the root and the names below it.
pub type Folder = (Id, Vec<String>);

/// The most entries one folder lists; Find file reaches the rest.
pub const LIST_MOST: usize = 2000;
/// The most name matches one search returns: the protocol's most.
pub const NAME_HITS: u32 = 200;
/// The file finder's title, which tells its picker from the others.
pub const FIND_FILE: &str = "Find file";

/// One entry of a listed folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    /// A link, opened as the file it names.
    pub link: bool,
    /// A dot name, or hidden by the host's own attribute.
    pub hidden: bool,
    /// Left out by the ignore rules the daemon's name index walks with.
    pub ignored: bool,
}

/// What the TUI knows of a folder's entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// Folders first, then files, each by name ignoring case.
    pub entries: Vec<Entry>,
    /// How many entries the folder holds, when the daemon says.
    pub total: Option<u32>,
    /// How many entries the pages so far held, shown or not.
    pub received: usize,
    /// The cursor of the next page, while there is one.
    pub next: Option<Id>,
    /// A page has been asked for and not answered.
    pub loading: bool,
    /// The first page arrived, or the listing failed.
    pub listed: bool,
    /// List again from the first page: expanded again, reconnected, or a
    /// file was created in it.
    pub stale: bool,
    pub error: Option<String>,
    /// Entries whose names are not UTF-8, which are not shown.
    pub unnamed: usize,
}

impl Listing {
    /// The page to ask for now: the first (`Some(None)`), the next, or none.
    pub fn wanted(&self) -> Option<Option<Id>> {
        if self.loading {
            return None;
        }
        if !self.listed || self.stale {
            return Some(None);
        }
        if self.error.is_some() || self.entries.len() >= LIST_MOST {
            return None;
        }
        self.next.clone().map(Some)
    }

    /// More entries exist than are listed.
    pub fn capped(&self) -> bool {
        self.next.is_some() && self.entries.len() >= LIST_MOST
    }

    /// How many entries past those listed the folder holds, when known.
    pub fn more(&self) -> Option<usize> {
        let total = usize::try_from(self.total?).ok()?;
        Some(total.saturating_sub(self.received))
    }

    /// The connection went: a page in flight never arrives, and the
    /// folder is listed again once connected.
    pub fn lost(&mut self) {
        self.loading = false;
        self.stale = true;
    }

    /// A page arrived.
    pub fn take(&mut self, first: bool, outcome: Result<Listed, String>) {
        self.loading = false;
        self.listed = true;
        if first {
            self.stale = false;
        }
        match outcome {
            Ok(page) => {
                if first {
                    self.entries.clear();
                    self.unnamed = 0;
                    self.received = 0;
                    self.total = None;
                }
                self.error = None;
                self.total = page.total.or(self.total);
                self.received += page.entries.len();
                for entry in page.entries {
                    self.push(entry);
                }
                // Folders first, then files, each by name ignoring case;
                // names equal but for case in the daemon's order.
                self.entries.sort_by_cached_key(|entry| (!entry.folder, entry.name.to_lowercase()));
                self.next = page.next;
            }
            Err(reason) => {
                if first {
                    self.entries.clear();
                }
                self.error = Some(reason);
                self.next = None;
            }
        }
    }

    fn push(&mut self, entry: FileEntry) {
        if entry.name.encoding != NameEncoding::Utf8 {
            self.unnamed += 1;
            return;
        }
        let folder = entry.kind == EntryKind::Directory;
        if folder && entry.name.value == ".git" {
            return;
        }
        self.entries.push(Entry {
            name: entry.name.value,
            folder,
            link: entry.kind == EntryKind::Symlink,
            hidden: entry.hidden,
            ignored: entry.ignored,
        });
    }
}

/// A location's folder: its root and the names below it.
pub fn folder_of(location: &Location) -> Folder {
    (location.root_id.clone(), location.segments.iter().map(|name| name.value.clone()).collect())
}

impl Workspace {
    /// A page of a folder's entries arrived.
    pub(super) fn listed(&mut self, folder: &Location, first: bool, outcome: Result<Listed, String>) {
        self.listings.entry(folder_of(folder)).or_default().take(first, outcome);
    }

    /// The location of a folder under a root.
    pub fn folder_location(&self, root: &Id, segments: &[String]) -> Location {
        Location {
            workspace_id: self.workspace_id.clone(),
            root_id: root.clone(),
            segments: segments.iter().map(Name::utf8).collect(),
        }
    }
}

/// A path under a root on its host: the root's path and the names, joined
/// by the host's separator.
pub fn host_path(root: &scryne_protocol::types::Row, segments: &[String]) -> Option<String> {
    let base = field(root, "displayPath")?;
    let separator = super::places::separator(root);
    let trimmed = base.trim_end_matches(['/', '\\']);
    let base = if trimmed.is_empty() { base } else { trimmed };
    if segments.is_empty() {
        return Some(base.to_string());
    }
    let joined = segments.join(&separator.to_string());
    Some(if base.ends_with(separator) { format!("{base}{joined}") } else { format!("{base}{separator}{joined}") })
}

/// A project's name filter search: the search in flight, the query and
/// file count it last answered, and its hits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameSearch {
    /// Request, query and the workspace's [`Workspace::files_seen`] when asked.
    pub asked: Option<(u64, String, u64)>,
    /// The query answered and the count it was asked at.
    pub answered: Option<(String, u64)>,
    /// Each hit's root and the names below it.
    pub hits: Vec<(Id, Vec<String>)>,
    /// More files matched than were returned.
    pub truncated: bool,
    pub error: Option<String>,
}

/// The file finder's state while it is open: the project it searches and
/// the name search in flight or waiting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finder {
    workspace: String,
    project: Id,
    /// Choices before the name matches: changed files and roots.
    fixed: usize,
    /// The scope label without the search's state.
    scope: String,
    /// The search in flight: request, query and the workspace's
    /// [`Workspace::files_seen`] when asked.
    asked: Option<(u64, String, u64)>,
    /// The query to search next.
    wanted: Option<String>,
    /// The query the matches shown answer, and the count it was asked at:
    /// once the workspace's files change, the same query is asked again.
    answered: Option<(String, u64)>,
}

impl Finder {
    /// A finder over a project's files, after `fixed` choices of its own.
    pub fn new(workspace: String, project: Id, fixed: usize, scope: String) -> Self {
        Self { workspace, project, fixed, scope, asked: None, wanted: None, answered: None }
    }
}

impl App {
    /// The open file finder's picker.
    fn finder_picker(&mut self) -> Option<&mut super::palette::Picker<Pick>> {
        let open = self.finder().is_some();
        match self.overlay_mut() {
            Some(Overlay::Picker(picker, _)) if picker.title == FIND_FILE && open => Some(picker),
            _ => None,
        }
    }

    /// The finder's query changed: matches for it are searched next.
    pub(super) fn find_typed(&mut self) {
        let Some(query) = self.finder_picker().map(|picker| picker.query.trim().to_string()) else { return };
        let Some(finder) = self.finder_mut() else { return };
        if query.is_empty() {
            finder.wanted = None;
            finder.answered = None;
            let fixed = finder.fixed;
            let scope = finder.scope.clone();
            if let Some(picker) = self.finder_picker() {
                picker.replace_from(fixed, Vec::new());
                picker.scope = scope;
            }
            return;
        }
        let answered = finder.answered.as_ref().is_some_and(|(answered, _)| *answered == query);
        if !answered && finder.asked.as_ref().is_none_or(|(_, asked, _)| *asked != query) {
            finder.wanted = Some(query);
        }
    }

    /// Name matches arrived: they join the finder's changed files, a file
    /// already listed there not twice.
    pub(super) fn names_done(&mut self, request: u64, outcome: Result<NameHits, String>) {
        if self.name_filter_done(request, &outcome) {
            return;
        }
        let Some(finder) = self.finder_mut() else { return };
        let Some((asked, query, seen)) = finder.asked.take() else { return };
        if asked != request {
            finder.asked = Some((asked, query, seen));
            return;
        }
        let (name, project, fixed, scope) =
            (finder.workspace.clone(), finder.project.clone(), finder.fixed, finder.scope.clone());
        finder.answered = Some((query.clone(), seen));
        let Some(space) = self.workspace(&name) else { return };
        let several = space.roots_of(&project).len() > 1;
        let (choices, note) = match outcome {
            Ok(hits) => {
                let mut choices = Vec::new();
                for hit in &hits.items {
                    let Some(root) = space.row("root", &hit.file.root_id) else { continue };
                    let segments: Vec<String> = hit.file.segments.iter().map(|name| name.value.clone()).collect();
                    let item = Item::Entry {
                        workspace: name.clone(),
                        project: project.clone(),
                        root: hit.file.root_id.clone(),
                        segments,
                        folder: false,
                    };
                    choices.push((display(&hit.file), root, item));
                }
                let note = if hits.truncated {
                    format!(" · first {NAME_HITS} matches; type more to narrow")
                } else {
                    String::new()
                };
                let choices: Vec<Choice<Pick>> = choices
                    .into_iter()
                    .map(|(label, root, item)| {
                        let icon = super::icons::file(self.glyphs(), &label).to_string();
                        let mut choice = Choice::new(label, Pick::Open(item));
                        choice.icon = icon;
                        choice.path = true;
                        choice.detail = if several {
                            let base = field(root, "displayPath").unwrap_or_default();
                            format!("file in {}", base.rsplit(['/', '\\']).next().unwrap_or(base))
                        } else {
                            "file".into()
                        };
                        choice
                    })
                    .collect();
                (choices, note)
            }
            Err(reason) => (Vec::new(), format!(" · names not searched: {reason}")),
        };
        // A changed file stays as its change, with its status.
        let changed: Vec<String> = self
            .finder_picker()
            .map(|picker| picker.choices.iter().take(fixed).map(|choice| choice.label.clone()).collect())
            .unwrap_or_default();
        let fresh = choices.into_iter().filter(|choice| !changed.contains(&choice.label)).collect();
        if let Some(picker) = self.finder_picker()
            && picker.query.trim() == query
        {
            picker.replace_from(fixed, fresh);
            picker.scope = format!("{scope}{note}");
        }
    }

    /// A name filter's search answered: its hits replace the project's.
    /// False when the request was not a name filter's.
    fn name_filter_done(&mut self, request: u64, outcome: &Result<NameHits, String>) -> bool {
        let found = self.workspaces().iter().find_map(|space| {
            space.names.iter().find_map(|(project, search)| {
                search
                    .asked
                    .as_ref()
                    .filter(|(asked, ..)| *asked == request)
                    .map(|_| (space.name.clone(), project.clone()))
            })
        });
        let Some((name, project)) = found else { return false };
        let Some(search) = self.workspace_mut(&name).and_then(|space| space.names.get_mut(&project)) else {
            return true;
        };
        let Some((_, query, seen)) = search.asked.take() else { return true };
        search.answered = Some((query, seen));
        match outcome {
            Ok(hits) => {
                search.hits = hits
                    .items
                    .iter()
                    .filter(|hit| hit.file.segments.iter().all(|name| name.encoding == NameEncoding::Utf8))
                    .map(|hit| {
                        let segments = hit.file.segments.iter().map(|name| name.value.clone()).collect();
                        (hit.file.root_id.clone(), segments)
                    })
                    .collect();
                search.truncated = hits.truncated;
                search.error = None;
            }
            Err(reason) => {
                search.hits.clear();
                search.truncated = false;
                search.error = Some(reason.clone());
            }
        }
        true
    }

    /// Each shown name filter's next search, one in flight per project:
    /// asked when its text or the workspace's files changed since it was
    /// last answered.
    fn reconcile_name_filters(&mut self, effects: &mut Vec<Effect>) {
        for (name, project, text) in self.nav().name_searches(self.workspaces()) {
            let Some(index) = self.workspaces().iter().position(|space| space.name == name) else { continue };
            let space = &self.workspaces()[index];
            if !space.live() {
                continue;
            }
            let seen = space.files_seen;
            let search = space.names.get(&project);
            let answered = search.and_then(|search| search.answered.as_ref()) == Some(&(text.clone(), seen));
            if answered || search.is_some_and(|search| search.asked.is_some()) {
                continue;
            }
            let request = self.new_request();
            let Some(space) = self.workspace_mut(&name) else { continue };
            space.names.entry(project.clone()).or_default().asked = Some((request, text.clone(), seen));
            let names = FileCommand::Names { request, project, query: text, limit: NAME_HITS };
            effects.push(Effect::Link(index, Command::Files(names)));
        }
    }

    /// This client changed files of a workspace: name searches answered
    /// before are asked again.
    pub(super) fn files_changed(&mut self, workspace: &str) {
        if let Some(space) = self.workspace_mut(workspace) {
            space.files_seen += 1;
        }
    }

    /// Folder listings for expanded folders shown in the navigator, the
    /// name filters' searches, and the file finder's next name search, as
    /// worker commands.
    pub(super) fn reconcile_files(&mut self, effects: &mut Vec<Effect>) {
        let shown = self.nav().shown_folders(self.workspaces());
        // Watched before they are listed, so no change falls between.
        self.reconcile_folder_watches(&shown, effects);
        for (name, _, root, segments) in shown {
            self.list_folder(&name, root, segments, effects);
        }
        self.reconcile_name_filters(effects);
        // The location browser's folder, listed as the navigator's are.
        let browser = match self.overlay() {
            Some(Overlay::Entry(dialog)) => dialog.browser.as_ref(),
            Some(Overlay::SaveAs(dialog)) => Some(&dialog.browser),
            _ => None,
        };
        let browsing = browser
            .and_then(super::location::Browser::listing)
            .map(|(name, root, segments)| (name.to_string(), root.clone(), segments.to_vec()));
        if let Some((name, root, segments)) = browsing {
            self.list_folder(&name, root, segments, effects);
        }
        // The folder a project dialog's path field completes in.
        self.reconcile_folders(effects);
        if self.finder_picker().is_none() {
            // The finder closed: its searches are no longer wanted.
            self.close_finder();
            return;
        }
        let Some(finder) = self.finder() else { return };
        let Some(index) = self.workspaces().iter().position(|space| space.name == finder.workspace) else { return };
        let seen = self.workspaces()[index].files_seen;
        // The project's files changed since the shown matches were found:
        // the same query is asked again.
        let query = self.finder_picker().map(|picker| picker.query.trim().to_string()).unwrap_or_default();
        if let Some(finder) = self.finder_mut()
            && finder.asked.is_none()
            && finder.wanted.is_none()
            && finder.answered.as_ref().is_some_and(|(answered, at)| *answered == query && *at != seen)
        {
            finder.wanted = Some(query);
        }
        let Some(finder) = self.finder() else { return };
        if finder.asked.is_some() || finder.wanted.is_none() {
            return;
        }
        if !self.workspaces()[index].live() {
            return;
        }
        let request = self.new_request();
        let Some(finder) = self.finder_mut() else { return };
        let Some(query) = finder.wanted.take() else { return };
        finder.asked = Some((request, query.clone(), seen));
        let project = finder.project.clone();
        let names = FileCommand::Names { request, project, query, limit: NAME_HITS };
        effects.push(Effect::Link(index, Command::Files(names)));
        let scope = format!("{} · searching names…", finder.scope);
        if let Some(picker) = self.finder_picker() {
            picker.scope = scope;
        }
    }

    /// Each live workspace's worker watches the folders its Files trees
    /// show expanded, and no others: told the whole set whenever it moves.
    fn reconcile_folder_watches(&mut self, shown: &[(String, Id, Id, Vec<String>)], effects: &mut Vec<Effect>) {
        for index in 0..self.workspaces().len() {
            let space = &self.workspaces()[index];
            if !space.live() {
                continue;
            }
            let wanted: std::collections::BTreeSet<Folder> = shown
                .iter()
                .filter(|(name, _, root, _)| *name == space.name && space.row("root", root).is_some())
                .map(|(_, _, root, segments)| (root.clone(), segments.clone()))
                .collect();
            if wanted == space.watched_folders {
                continue;
            }
            let folders = wanted.iter().map(|(root, segments)| space.folder_location(root, segments)).collect();
            effects.push(Effect::Link(index, Command::Files(FileCommand::WatchFolders(folders))));
            let name = space.name.clone();
            if let Some(space) = self.workspace_mut(&name) {
                space.unwatched_folders.retain(|folder| wanted.contains(folder));
                space.watched_folders = wanted;
            }
        }
    }

    /// Asks for a folder's next page, if it wants one.
    fn list_folder(&mut self, name: &str, root: Id, segments: Vec<String>, effects: &mut Vec<Effect>) {
        let Some(index) = self.workspaces().iter().position(|space| space.name == name) else { return };
        let Some(space) = self.workspace_mut(name) else { return };
        if !space.live() || space.row("root", &root).is_none() {
            return;
        }
        let folder = space.folder_location(&root, &segments);
        let listing = space.listings.entry((root, segments)).or_default();
        if let Some(cursor) = listing.wanted() {
            listing.loading = true;
            effects.push(Effect::Link(index, Command::Files(FileCommand::List { folder, cursor })));
        }
    }

    /// Lists a folder again when it is next shown.
    pub fn relist(&mut self, workspace: &str, root: &Id, segments: &[String]) {
        let Some(space) = self.workspace_mut(workspace) else { return };
        if let Some(listing) = space.listings.get_mut(&(root.clone(), segments.to_vec())) {
            listing.stale = true;
        }
    }

    /// Listings or a name search are under way: a snapshot waits for them.
    pub fn waiting_on_files(&self) -> bool {
        self.workspaces().iter().any(|space| space.listings.values().any(|listing| listing.loading))
            || self.finder().is_some_and(|finder| finder.asked.is_some())
            || self.workspaces().iter().any(|space| space.names.values().any(|search| search.asked.is_some()))
            || !self.probes().is_empty()
            || self.waiting_on_folders()
    }
}

#[cfg(test)]
mod tests;
