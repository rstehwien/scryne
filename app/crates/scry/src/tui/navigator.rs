//! The Projects navigator: a band for each workspace, a sub-header for each
//! of its projects and, under an expanded project, its labelled groups:
//! Agents, Shells, Scratch and Files. An Agents or Shells group of one row
//! draws that row in its label's place, and a group with nothing in it is
//! not drawn. Scratch lists the project's scratches, open or hidden, each
//! by its name and first line.
//! Sessions outside every project sit under the workspace's `No project`.
//! Files is one tree: a project of one folder shows that folder's entries
//! at its top, its branch on the project's row; a project of several shows
//! a row for each folder, with its branch. A folder expanded shows its
//! entries as they were last listed ([`super::browse`]), folders first,
//! each changed file with its Git status letter and each folder holding a
//! change with a mark. A filter bar under `FILES` picks All or Changed and
//! takes a name filter; Changed and the name filter draw only the files
//! they keep and the folders above them, expanded, from the changes and
//! the daemon's name index rather than listings. Each project's filter and
//! Show hidden files are its own.
//!
//! Several workspaces may be expanded at once. In Focus mode, on by
//! default, only the active project is expanded; activating another
//! collapses it, across workspaces. Moving the selection never activates a
//! project, and nothing a daemon sends expands, collapses or reselects
//! anything. The selection and the scroll anchor are kept by identity, so a
//! row that wraps onto more lines keeps both.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use scryne_protocol::types::{Id, Row};
use serde_json::Value;

use super::commands::Cmd;
use super::glyphs::{Glyph, GlyphSet, Glyphs};
use super::icons;
use super::model::{Branch, DaemonSettings, Link, Workspace, field};
use super::scratch::{Listed, Scratches};
use super::scrollbar::Extent;
use super::style::{Role, Styles};
use super::summary::{self, need};
use crate::native::incompatible;

/// A labelled group under a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Group {
    Agents,
    Shells,
    Scratch,
    Files,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct GroupKey {
    workspace: String,
    project: Option<Id>,
    group: Group,
}

impl GroupKey {
    fn new(workspace: &str, project: Option<&Id>, group: Group) -> Self {
        Self { workspace: workspace.into(), project: project.cloned(), group }
    }
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Self::Agents => "AGENTS",
            Self::Shells => "SHELLS",
            Self::Scratch => "SCRATCH",
            Self::Files => "FILES",
        }
    }

    /// What the label's `+` runs in its project.
    pub fn command(self) -> Cmd {
        match self {
            Self::Agents => Cmd::NewAgentHere,
            Self::Shells => Cmd::NewShellHere,
            Self::Scratch => Cmd::NewScratch,
            Self::Files => Cmd::NewFileHere,
        }
    }
}

/// A navigator row's identity: workspace name, then project and item IDs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    /// The empty state, with no workspaces.
    Empty,
    /// A row of an empty state that runs a command, such as Add workspace….
    Offer(Cmd),
    /// A row that runs a command in a workspace or one of its projects:
    /// an empty state's New project…, Add folder…, New agent here or New
    /// shell here, and `+ Add folder…` at the end of Files.
    Action(String, Option<Id>, Cmd),
    Workspace(String),
    /// A note in place of a workspace's projects or a project's groups.
    Note(String, Option<Id>, String),
    Project(String, Id),
    /// The workspace's sessions outside every project.
    NoProject(String),
    /// A group's label: workspace, project (none under `No project`) and group.
    Group(String, Option<Id>, Group),
    /// An agent or shell: workspace, project (none under `No project`) and session.
    Session(String, Option<Id>, Id),
    /// A scratch under its project's Scratch label: workspace, project and name.
    Scratch(String, Id, String),
    /// A project's filter bar under its `FILES` label: workspace and project.
    Filter(String, Id),
    Root(String, Id, Id),
    /// A folder under a root: workspace, project, root and the names below it.
    Folder(String, Id, Id, Vec<String>),
    /// A file under a root, named the same way.
    File(String, Id, Id, Vec<String>),
    /// The note under a root or folder: listing, empty, failed or capped.
    Listing(String, Id, Id, Vec<String>),
}

impl Key {
    /// The same row, its workspace `from` called `to`.
    pub fn rename_workspace(&mut self, from: &str, to: &str) {
        match self {
            Self::Empty | Self::Offer(_) => {}
            Self::Workspace(workspace)
            | Self::Action(workspace, ..)
            | Self::Note(workspace, ..)
            | Self::Project(workspace, _)
            | Self::NoProject(workspace)
            | Self::Group(workspace, ..)
            | Self::Session(workspace, ..)
            | Self::Scratch(workspace, ..)
            | Self::Filter(workspace, _)
            | Self::Root(workspace, ..)
            | Self::Folder(workspace, ..)
            | Self::File(workspace, ..)
            | Self::Listing(workspace, ..) => {
                if workspace == from {
                    to.clone_into(workspace);
                }
            }
        }
    }

    /// The row this one sits under.
    pub fn parent(&self) -> Option<Key> {
        match self {
            Self::Empty | Self::Offer(_) | Self::Workspace(_) => None,
            Self::Project(workspace, _)
            | Self::Note(workspace, None, _)
            | Self::Action(workspace, None, _)
            | Self::NoProject(workspace) => Some(Self::Workspace(workspace.clone())),
            Self::Note(workspace, Some(project), _)
            | Self::Action(workspace, Some(project), _)
            | Self::Group(workspace, Some(project), _)
            | Self::Session(workspace, Some(project), _) => Some(Self::Project(workspace.clone(), project.clone())),
            Self::Group(workspace, None, _) | Self::Session(workspace, None, _) => {
                Some(Self::NoProject(workspace.clone()))
            }
            Self::Root(workspace, project, _) | Self::Filter(workspace, project) => {
                Some(Self::Group(workspace.clone(), Some(project.clone()), Group::Files))
            }
            Self::Scratch(workspace, project, _) => {
                Some(Self::Group(workspace.clone(), Some(project.clone()), Group::Scratch))
            }
            Self::Folder(workspace, project, root, segments) | Self::File(workspace, project, root, segments) => {
                Some(Self::holder(workspace, project, root, &segments[..segments.len().saturating_sub(1)]))
            }
            Self::Listing(workspace, project, root, segments) => Some(Self::holder(workspace, project, root, segments)),
        }
    }

    /// The row of a root, or of a folder under it.
    fn holder(workspace: &str, project: &Id, root: &Id, segments: &[String]) -> Key {
        if segments.is_empty() {
            Self::Root(workspace.to_string(), project.clone(), root.clone())
        } else {
            Self::Folder(workspace.to_string(), project.clone(), root.clone(), segments.to_vec())
        }
    }

    /// A root or folder row: workspace, project, root and the names below it.
    pub fn folder(&self) -> Option<(&str, &Id, &Id, &[String])> {
        match self {
            Self::Root(workspace, project, root) => Some((workspace, project, root, &[])),
            Self::Folder(workspace, project, root, segments) => Some((workspace, project, root, segments)),
            _ => None,
        }
    }

    /// A project's group label whose `+` runs a command: workspace, project
    /// and group. `No project`'s labels have none.
    pub fn plus(&self) -> Option<(&str, &Id, Group)> {
        match self {
            Self::Group(workspace, Some(project), group) => Some((workspace, project, *group)),
            _ => None,
        }
    }

    /// The workspace this row belongs to.
    pub fn workspace(&self) -> Option<&str> {
        match self {
            Self::Empty | Self::Offer(_) => None,
            Self::Workspace(workspace)
            | Self::Action(workspace, ..)
            | Self::Note(workspace, ..)
            | Self::Project(workspace, _)
            | Self::NoProject(workspace)
            | Self::Group(workspace, ..)
            | Self::Session(workspace, ..)
            | Self::Scratch(workspace, ..)
            | Self::Filter(workspace, _)
            | Self::Root(workspace, ..)
            | Self::Folder(workspace, ..)
            | Self::File(workspace, ..)
            | Self::Listing(workspace, ..) => Some(workspace),
        }
    }
}

/// Where listed entries are: the workspace, the project showing them and
/// the root they are under, with the changed files below that root.
#[derive(Clone, Copy)]
struct Under<'a> {
    workspace: &'a Workspace,
    project: &'a Id,
    root: &'a Id,
    changes: &'a BTreeMap<Vec<String>, String>,
    /// Hidden entries are drawn: the project's Show hidden files.
    hidden: bool,
}

/// One selectable row, which may take several screen lines.
#[derive(Clone, Debug)]
pub struct Entry {
    pub key: Key,
    pub lines: Vec<Line<'static>>,
    /// The row's own ground under its first line, the caret's column
    /// included: a workspace band's `surface.strip`, a project's
    /// `surface.raised`.
    pub ground: Option<Role>,
    /// A blank line above the row, apart from it: between workspaces.
    pub gap: bool,
    /// The span of the first line holding the row's name, drawn in
    /// `text.accent` while the row is selected.
    pub name: Option<usize>,
    /// The row's whole text, when it was cut to fit.
    pub whole: Option<String>,
}

impl Entry {
    fn new(key: Key, lines: Vec<Line<'static>>) -> Self {
        Self { key, lines, ground: None, gap: false, name: None, whole: None }
    }

    /// A one-line row whose name is span `name`, cut to fit when `whole`
    /// is its whole text.
    fn row(key: Key, (line, whole): (Line<'static>, Option<String>), name: usize) -> Self {
        Self { name: Some(name), whole, ..Self::new(key, vec![line]) }
    }

    /// The screen lines it takes, its gap included.
    pub fn height(&self) -> usize {
        self.lines.len() + usize::from(self.gap)
    }
}

/// How the navigator draws: the glyphs, styles and the time, and whether
/// its group has the focus.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub glyphs: &'a Glyphs,
    pub styles: &'a Styles,
    pub now: Instant,
    pub focused: bool,
}

/// A project's Files filter: All or Changed, the name filter's text, and
/// Show hidden files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilesFilter {
    /// Changed: only changed files and the folders above them.
    pub changed: bool,
    /// The name filter's text, as typed.
    pub text: String,
    /// Show hidden files: on by default.
    pub hidden: bool,
}

impl Default for FilesFilter {
    fn default() -> Self {
        Self { changed: false, text: String::new(), hidden: true }
    }
}

impl FilesFilter {
    /// The name filter's text, trimmed; none while it is empty.
    pub fn name(&self) -> Option<&str> {
        let text = self.text.trim();
        (!text.is_empty()).then_some(text)
    }

    /// Files shows only what the filter keeps, all expanded: Changed, or a
    /// name typed.
    pub fn narrowed(&self) -> bool {
        self.changed || self.name().is_some()
    }

    /// Whether a file named `name` passes the name filter.
    fn keeps(&self, name: &str) -> bool {
        self.name().is_none_or(|text| name.to_lowercase().contains(&text.to_lowercase()))
    }
}

/// A part of the filter bar a click picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterPart {
    /// All: every file; clears Changed and the name filter.
    All,
    Changed,
    /// The name field, which takes what is typed while the bar is selected.
    Name,
}

/// The filter bar's cells before `All`.
const FILTER_LEAD: usize = 4;

/// The filter bar's parts and the columns each takes, from its row's first
/// cell: `All │ Changed   ⌕ filter`, the name field from its icon to the
/// row's end.
pub fn filter_parts() -> [(FilterPart, usize, usize); 3] {
    let all = FILTER_LEAD;
    let changed = all + "All".len() + 3;
    let name = changed + "Changed".len() + 3;
    [(FilterPart::All, all, all + 3), (FilterPart::Changed, changed, changed + 7), (FilterPart::Name, name, usize::MAX)]
}

/// Disclosure, Focus mode, the active project and the selection.
#[derive(Clone, Debug)]
pub struct Navigator {
    pub focus_mode: bool,
    /// The active project: workspace name and project ID.
    pub active: Option<(String, Id)>,
    /// Folding the active project in Focus mode keeps its tabs visible.
    pub focus_collapsed: bool,
    pub collapsed_groups: BTreeSet<GroupKey>,
    pub collapsed_workspaces: BTreeSet<String>,
    /// Projects expanded while Focus mode is off.
    pub expanded_projects: BTreeSet<(String, Id)>,
    /// Roots (no names) and folders shown expanded: workspace, project,
    /// root and the names below it.
    pub expanded_folders: BTreeSet<(String, Id, Id, Vec<String>)>,
    /// Each project's Files filter, by workspace and project; a project not
    /// here has the default.
    pub filters: BTreeMap<(String, Id), FilesFilter>,
    pub selected: Option<Key>,
    /// Where the selection was, for when its row goes away.
    selected_index: usize,
    /// A row Reveal in Files selected that is not listed yet: selected
    /// once it is, while the selection stays on it or a row above it.
    revealing: Option<Key>,
    /// The row drawn at the top.
    top: Option<Key>,
    /// A daemon on this machine answers, or `scryned` is installed to
    /// start one: the empty state offers Connect to this machine.
    pub local_daemon: bool,
    /// Each project's scratches, as the model last listed them.
    pub scratches: Scratches,
}

impl Default for Navigator {
    fn default() -> Self {
        Self {
            focus_mode: true,
            active: None,
            focus_collapsed: false,
            collapsed_groups: BTreeSet::new(),
            collapsed_workspaces: BTreeSet::new(),
            expanded_projects: BTreeSet::new(),
            expanded_folders: BTreeSet::new(),
            filters: BTreeMap::new(),
            selected: None,
            selected_index: 0,
            revealing: None,
            top: None,
            local_daemon: false,
            scratches: Scratches::new(),
        }
    }
}

/// Whether `key` is `row` or a row above it.
fn is_at_or_above(key: &Key, row: &Key) -> bool {
    let mut at = Some(row.clone());
    while let Some(here) = at {
        if here == *key {
            return true;
        }
        at = here.parent();
    }
    false
}

/// Words of `text` in rows of at most `width` cells; a longer word is cut.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut row = String::new();
    for word in text.split_whitespace() {
        let joined = if row.is_empty() { word.to_string() } else { format!("{row} {word}") };
        if super::glyphs::width(&joined) <= width {
            row = joined;
            continue;
        }
        if !row.is_empty() {
            rows.push(std::mem::take(&mut row));
        }
        for c in word.chars() {
            let mut next = row.clone();
            next.push(c);
            if super::glyphs::width(&next) > width && !row.is_empty() {
                rows.push(std::mem::take(&mut row));
                row.push(c);
            } else {
                row = next;
            }
        }
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows
}

/// Cells between a right-aligned part and the row's end.
const MARGIN: usize = 1;

/// Where a label's `+` is in a row `width` cells wide.
pub fn plus_column(width: usize) -> usize {
    width.saturating_sub(MARGIN + 1)
}

fn spaces(cells: usize) -> String {
    " ".repeat(cells)
}

/// The disclosure marker: `▸` or `▾`, and in `ascii`, which draws no East
/// Asian ambiguous-width character, `>` or `v`.
pub(super) fn marker(glyphs: &Glyphs, expanded: bool) -> &'static str {
    match (glyphs.is_ascii(), expanded) {
        (false, false) => "▸",
        (false, true) => "▾",
        (true, false) => ">",
        (true, true) => "v",
    }
}

/// The selected row's mark in the first column: `›`, and `>` in `ascii`.
fn caret(set: GlyphSet) -> &'static str {
    if set == GlyphSet::Ascii { ">" } else { "›" }
}

/// A root or folder's disclosure marker, then its glyph (`folder-open`
/// when expanded) unless the glyph is itself a triangle, `>` or `v`, as in
/// the Unicode and ASCII sets.
pub(super) fn folder_mark(glyphs: &Glyphs, expanded: bool) -> String {
    let glyph = glyphs.get(if expanded { Glyph::FolderOpen } else { Glyph::Folder });
    if matches!(glyph, "▸" | "▾" | ">" | "v") {
        format!("{} ", marker(glyphs, expanded))
    } else {
        format!("{} {glyph} ", marker(glyphs, expanded))
    }
}

/// A mark with an optional word: the glyph and the word, or in `ascii`,
/// whose glyphs are words already, the word alone.
fn mark(glyphs: &Glyphs, glyph: Glyph, word: &str) -> String {
    match (glyphs.is_ascii(), word.is_empty()) {
        (true, false) => word.to_string(),
        (_, true) => glyphs.get(glyph).to_string(),
        (false, false) => format!("{} {word}", glyphs.get(glyph)),
    }
}

/// A row in `width` cells: `left`, then `right` ending [`MARGIN`] cells
/// short of the end. When both do not fit, `left` is cut to end in `…` and
/// its whole text comes back too.
fn aligned(
    left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    width: usize,
    set: GlyphSet,
) -> (Line<'static>, Option<String>) {
    let left = Line::from(left);
    let right_width: usize = right.iter().map(Span::width).sum();
    let end = width.saturating_sub(MARGIN);
    let room = if right.is_empty() { width } else { end.saturating_sub(right_width + 1) };
    let mut whole = None;
    let mut line = if left.width() > room {
        whole = Some(summary::plain(&left).trim().to_string());
        super::chrome::fit_end(&left, room, set)
    } else {
        left
    };
    if !right.is_empty() {
        let pad = end.saturating_sub(line.width() + right_width).max(1);
        line.spans.push(Span::raw(spaces(pad)));
        line.spans.extend(right);
    }
    (line, whole)
}

impl Navigator {
    /// Whether a project shows its groups.
    pub fn is_expanded(&self, workspace: &str, project: &Id) -> bool {
        let key = (workspace.to_string(), project.clone());
        if self.focus_mode {
            !self.focus_collapsed && self.active.as_ref() == Some(&key)
        } else {
            self.expanded_projects.contains(&key)
        }
    }

    pub fn is_active(&self, workspace: &str, project: &Id) -> bool {
        self.active.as_ref().is_some_and(|(w, p)| w == workspace && p == project)
    }

    /// Whether a root (no names) or folder shows its entries.
    pub fn folder_expanded(&self, workspace: &str, project: &Id, root: &Id, segments: &[String]) -> bool {
        self.expanded_folders.contains(&(workspace.to_string(), project.clone(), root.clone(), segments.to_vec()))
    }

    /// A project's Files filter.
    pub fn files_filter(&self, workspace: &str, project: &Id) -> FilesFilter {
        self.filters.get(&(workspace.to_string(), project.clone())).cloned().unwrap_or_default()
    }

    /// Changes a project's Files filter; the default is not kept.
    pub fn change_filter(&mut self, workspace: &str, project: &Id, change: impl FnOnce(&mut FilesFilter)) {
        let key = (workspace.to_string(), project.clone());
        let mut filter = self.filters.remove(&key).unwrap_or_default();
        change(&mut filter);
        if filter != FilesFilter::default() {
            self.filters.insert(key, filter);
        }
    }

    /// A filter bar part chosen: All clears Changed and the name filter,
    /// Changed sets Changed; the name field changes nothing until typed in.
    pub fn choose_filter(&mut self, workspace: &str, project: &Id, part: FilterPart) {
        self.change_filter(workspace, project, |filter| match part {
            FilterPart::All => {
                filter.changed = false;
                filter.text.clear();
            }
            FilterPart::Changed => filter.changed = true,
            FilterPart::Name => {}
        });
    }

    /// Whether a project's Files shows only what its filter keeps.
    fn narrowed(&self, workspace: &str, project: &Id) -> bool {
        self.filters.get(&(workspace.to_string(), project.clone())).is_some_and(FilesFilter::narrowed)
    }

    pub fn files_visible(&self, workspace: &str, project: &Id) -> bool {
        self.is_expanded(workspace, project)
            && !self.collapsed_groups.contains(&GroupKey::new(workspace, Some(project), Group::Files))
    }

    pub fn expand_files(&mut self, workspace: &str, project: &Id) {
        self.collapsed_groups.remove(&GroupKey::new(workspace, Some(project), Group::Files));
    }

    /// The projects on the navigator now whose name filter has text and
    /// is not Changed, which asks the daemon's name index: workspace,
    /// project and the text.
    pub fn name_searches(&self, workspaces: &[Workspace]) -> Vec<(String, Id, String)> {
        let mut searches = Vec::new();
        for ((workspace, project), filter) in &self.filters {
            let shown = workspaces.iter().any(|space| &space.name == workspace && !space.hidden);
            if !shown || filter.changed || self.collapsed_workspaces.contains(workspace) {
                continue;
            }
            if let Some(text) = filter.name()
                && self.files_visible(workspace, project)
            {
                searches.push((workspace.clone(), project.clone(), text.to_string()));
            }
        }
        searches
    }

    /// The roots and folders whose entries are on the navigator now, as
    /// workspace, project, root and the names below it: under an expanded
    /// project of a shown workspace, a project's one root always, another
    /// root when its row is expanded, and a folder when it and every folder
    /// above it are. Under Changed, the folders that tell its untracked
    /// folders apart from files and hold their files.
    pub fn shown_folders(&self, workspaces: &[Workspace]) -> Vec<(String, Id, Id, Vec<String>)> {
        let mut shown = Vec::new();
        for workspace in workspaces.iter().filter(|workspace| !workspace.hidden) {
            let name = &workspace.name;
            if self.collapsed_workspaces.contains(name) {
                continue;
            }
            for project in workspace.projects() {
                if !self.files_visible(name, &project.id) {
                    continue;
                }
                let roots = workspace.roots_of(&project.id);
                // A filtered tree is drawn from changes and name hits, and
                // Changed lists only what tells its untracked folders.
                if self.narrowed(name, &project.id) {
                    if self.files_filter(name, &project.id).changed {
                        for root in &roots {
                            let changed = Filtered::changed(workspace, &root.id, &workspace.changes_under(root));
                            for segments in changed.wanted {
                                shown.push((name.clone(), project.id.clone(), root.id.clone(), segments));
                            }
                        }
                    }
                    continue;
                }
                for root in &roots {
                    if roots.len() > 1 && !self.folder_expanded(name, &project.id, &root.id, &[]) {
                        continue;
                    }
                    shown.push((name.clone(), project.id.clone(), root.id.clone(), Vec::new()));
                    let open = |segments: &[String]| self.folder_expanded(name, &project.id, &root.id, segments);
                    for (_, _, _, segments) in self.expanded_folders.iter().filter(|(w, p, r, segments)| {
                        w == name && *p == project.id && r == &root.id && !segments.is_empty()
                    }) {
                        if (1..segments.len()).all(|depth| open(&segments[..depth])) {
                            shown.push((name.clone(), project.id.clone(), root.id.clone(), segments.clone()));
                        }
                    }
                }
            }
        }
        shown
    }

    /// Expands, collapses (`Some`) or toggles the selected root or folder;
    /// true when it is now expanded. A filtered tree's folders stay
    /// expanded, and what All shows is left as it was.
    pub fn toggle_folder(&mut self, expand: Option<bool>) -> bool {
        let Some((workspace, project, root, segments)) = self.selected.as_ref().and_then(Key::folder) else {
            return false;
        };
        if self.narrowed(workspace, project) {
            return true;
        }
        let key = (workspace.to_string(), project.clone(), root.clone(), segments.to_vec());
        let now = expand.unwrap_or(!self.expanded_folders.contains(&key));
        if now {
            self.expanded_folders.insert(key);
        } else {
            self.expanded_folders.remove(&key);
        }
        now
    }

    /// Makes a project active and expanded; in Focus mode the previous one
    /// collapses.
    pub fn activate(&mut self, workspace: &str, project: &Id) {
        self.focus_collapsed = false;
        self.active = Some((workspace.to_string(), project.clone()));
        self.collapsed_workspaces.remove(workspace);
        if !self.focus_mode {
            self.expanded_projects.insert((workspace.to_string(), project.clone()));
        }
    }

    /// Focus mode on: only the active project stays expanded. Off: the
    /// active project stays expanded and others may join it.
    pub fn toggle_focus_mode(&mut self) {
        self.focus_collapsed = false;
        self.focus_mode = !self.focus_mode;
        self.expanded_projects.clear();
        if !self.focus_mode
            && let Some(active) = &self.active
        {
            self.expanded_projects.insert(active.clone());
        }
    }

    /// Every row, top to bottom, laid out for `width` cells.
    /// Workspaces removed from the navigator are not drawn; with none
    /// left, the empty state is.
    pub fn entries(&self, workspaces: &[Workspace], look: Look<'_>, width: usize) -> Vec<Entry> {
        let shown: Vec<&Workspace> = workspaces.iter().filter(|workspace| !workspace.hidden).collect();
        if shown.is_empty() {
            return self.empty_entries(look, width);
        }
        let mut entries = Vec::new();
        for (index, workspace) in shown.into_iter().enumerate() {
            self.workspace_entries(workspace, index > 0, look, width, &mut entries);
        }
        entries
    }

    /// The workspace `from` is called `to` now: what is expanded, active
    /// and selected in it follows.
    pub fn rename_workspace(&mut self, from: &str, to: &str) {
        let rename = |name: &mut String| {
            if name == from {
                to.clone_into(name);
            }
        };
        if let Some((workspace, _)) = &mut self.active {
            rename(workspace);
        }
        if self.collapsed_workspaces.remove(from) {
            self.collapsed_workspaces.insert(to.to_string());
        }
        self.collapsed_groups = std::mem::take(&mut self.collapsed_groups)
            .into_iter()
            .map(|mut key| {
                rename(&mut key.workspace);
                key
            })
            .collect();
        self.expanded_projects = std::mem::take(&mut self.expanded_projects)
            .into_iter()
            .map(|(mut workspace, project)| {
                rename(&mut workspace);
                (workspace, project)
            })
            .collect();
        self.expanded_folders = std::mem::take(&mut self.expanded_folders)
            .into_iter()
            .map(|(mut workspace, project, root, segments)| {
                rename(&mut workspace);
                (workspace, project, root, segments)
            })
            .collect();
        self.filters = std::mem::take(&mut self.filters)
            .into_iter()
            .map(|((mut workspace, project), filter)| {
                rename(&mut workspace);
                ((workspace, project), filter)
            })
            .collect();
        for key in [&mut self.selected, &mut self.top].into_iter().flatten() {
            key.rename_workspace(from, to);
        }
    }

    /// Forgets what was expanded, active and selected in a workspace
    /// removed from the navigator or forgotten.
    pub fn forget_workspace(&mut self, name: &str) {
        if self.active.as_ref().is_some_and(|(workspace, _)| workspace == name) {
            self.active = None;
        }
        self.collapsed_groups.retain(|key| key.workspace != name);
        self.expanded_folders.retain(|(workspace, ..)| workspace != name);
        self.filters.retain(|(workspace, _), _| workspace != name);
        for key in [&mut self.selected, &mut self.top] {
            if key.as_ref().and_then(Key::workspace).is_some_and(|workspace| workspace == name) {
                *key = None;
            }
        }
    }

    /// The empty state with no connection profiles: what a workspace is,
    /// then Add workspace…, and Connect to this machine when a daemon here
    /// answers or `scryned` is installed to start one.
    fn empty_entries(&self, look: Look<'_>, width: usize) -> Vec<Entry> {
        let mut lines = vec![Line::from("No workspaces.")];
        let about = "A workspace is a scryned daemon on this machine, in a container or on a remote host.";
        for row in wrap(about, width) {
            lines.push(Line::styled(row, look.styles.of(Role::TextMuted)));
        }
        let mut entries = vec![Entry::new(Key::Empty, lines)];
        let offers = [Cmd::AddWorkspace].into_iter().chain(self.local_daemon.then_some(Cmd::ConnectThisMachine));
        for (index, cmd) in offers.enumerate() {
            let line = Line::from(vec![
                Span::styled(format!("{} ", look.glyphs.get(Glyph::Plus)), look.styles.of(Role::TextAccent)),
                Span::styled(cmd.meta().label, look.styles.of(Role::Text)),
            ]);
            let mut entry = Entry::new(Key::Offer(cmd), vec![line]);
            entry.gap = index == 0;
            entries.push(entry);
        }
        entries
    }

    /// A workspace's band: route icon and name, and at the right its route
    /// word and connection mark; a note under it says why it is not
    /// connected. Then, expanded, its projects and `No project`.
    fn workspace_entries(
        &self,
        workspace: &Workspace,
        gap: bool,
        look: Look<'_>,
        width: usize,
        entries: &mut Vec<Entry>,
    ) {
        let name = &workspace.name;
        let expanded = !self.collapsed_workspaces.contains(name);
        let styles = look.styles;
        let left = vec![
            Span::styled(look.glyphs.get(workspace.route.glyph()).to_string(), styles.of(Role::WorkspaceRoute)),
            Span::raw(" "),
            Span::styled(name.clone(), styles.of(Role::Title)),
        ];
        let mut entry = Entry::row(
            Key::Workspace(name.clone()),
            aligned(left, connection(workspace, look.glyphs, styles), width, look.glyphs.set()),
            2,
        );
        entry.ground = Some(Role::SurfaceStrip);
        entry.gap = gap;
        let notes = match &workspace.link {
            Link::Connected | Link::Connecting => settings_notes(&workspace.settings),
            Link::Refused(reason) => vec![format!("Refused: {reason}")],
            Link::Incompatible { client, server } => vec![incompatible(*client, *server)],
            Link::Asks(said) => asks(said),
            Link::Disconnected { reason, .. } => {
                let retry = workspace.retry_at.map(|at| at.saturating_duration_since(look.now).as_secs());
                vec![match retry {
                    Some(seconds) => format!("{reason} · retry in {} s", seconds.max(1)),
                    None => reason.clone(),
                }]
            }
        };
        for row in notes.iter().flat_map(|note| wrap(note, width.saturating_sub(2))) {
            entry.lines.push(Line::styled(format!("  {row}"), styles.of(Role::TextMuted)));
        }
        entries.push(entry);
        if !expanded {
            return;
        }
        let projects = workspace.projects();
        if projects.is_empty() {
            let text = if workspace.known() { "No projects" } else { "Projects not yet known" };
            entries.push(note_entry(Key::Note(name.clone(), None, text.into()), text, 2, look));
            if workspace.known() {
                entries.push(offer_entry(Key::Action(name.clone(), None, Cmd::NewProject), 2, look));
            }
        }
        for project in projects {
            self.project_entries(workspace, project, look, width, entries);
        }
        if !workspace.sessions_of(None).is_empty() {
            let left = vec![Span::raw("  "), Span::styled("No project", styles.of(Role::TextMuted))];
            let mut entry =
                Entry::row(Key::NoProject(name.clone()), aligned(left, Vec::new(), width, look.glyphs.set()), 1);
            entry.ground = Some(Role::SurfaceRaised);
            entries.push(entry);
            self.session_groups(workspace, None, look, width, entries);
        }
    }

    /// A project's sub-header: marker, icon, name, its one folder's branch
    /// when it fits, and at the right its badges. Expanded, its Agents,
    /// Shells and Files.
    fn project_entries(
        &self,
        workspace: &Workspace,
        project: &Row,
        look: Look<'_>,
        width: usize,
        entries: &mut Vec<Entry>,
    ) {
        let name = &workspace.name;
        let id = &project.id;
        let expanded = self.is_expanded(name, id);
        let styles = look.styles;
        let role = if self.is_active(name, id) { Role::TextAccent } else { Role::Text };
        let roots = workspace.roots_of(id);
        let mut left = vec![
            Span::styled(format!("{} ", marker(look.glyphs, expanded)), styles.of(Role::TextMuted)),
            Span::styled(format!("{} ", look.glyphs.get(Glyph::Project)), styles.of(Role::TextAccent)),
            Span::styled(workspace.project_name(id), styles.of(role)),
        ];
        let right = badges(workspace, id, look.glyphs, styles);
        if let [root] = roots.as_slice()
            && let Some(branch) = workspace.branch(root)
        {
            let branch = Span::styled(format!("  {}", branch_text(look.glyphs, &branch)), styles.of(Role::TextMuted));
            if fits(&left, &branch, &right, width) {
                left.push(branch);
            }
        }
        let mut entry =
            Entry::row(Key::Project(name.clone(), id.clone()), aligned(left, right, width, look.glyphs.set()), 2);
        entry.ground = Some(Role::SurfaceRaised);
        entries.push(entry);
        if !expanded {
            return;
        }
        let before = entries.len();
        self.session_groups(workspace, Some(id), look, width, entries);
        // Without sessions, a project with folders offers to start one in
        // its first folder where Agents and Shells would be.
        if entries.len() == before && !roots.is_empty() {
            for cmd in [Cmd::NewAgentHere, Cmd::NewShellHere] {
                entries.push(offer_entry(Key::Action(name.clone(), Some(id.clone()), cmd), 2, look));
            }
        }
        if let Some(scratches) = self.scratches.get(&(name.clone(), id.clone())).filter(|listed| !listed.is_empty())
            && self.push_group_label(name, Some(id), Group::Scratch, look, width, entries)
        {
            for listed in scratches {
                entries.push(scratch_entry(name, id, listed, look, width));
            }
        }
        if !roots.is_empty() && self.push_group_label(name, Some(id), Group::Files, look, width, entries) {
            let filter = self.files_filter(name, id);
            entries.push(filter_bar(name, id, &filter, look));
            if filter.narrowed() {
                filtered_entries(workspace, id, &roots, &filter, (look, width), entries);
            } else if let [root] = roots.as_slice() {
                let changes = workspace.changes_under(root);
                let under = Under { workspace, project: id, root: &root.id, changes: &changes, hidden: filter.hidden };
                self.folder_entries(under, &[], ROOT_LEAD, (look, width), entries);
            } else {
                let names: Vec<String> = roots.iter().map(|root| folder_name(root)).collect();
                for (root, own) in roots.iter().zip(&names) {
                    let shared = names.iter().filter(|name| *name == own).count() > 1;
                    self.root_entries(workspace, id, root, (shared, filter.hidden), (look, width), entries);
                }
            }
            let key = Key::Action(name.clone(), Some(id.clone()), Cmd::AddFolder);
            let line = Line::styled(
                format!("{}{} {}", spaces(ROOT_LEAD), look.glyphs.get(Glyph::Plus), Cmd::AddFolder.meta().label),
                styles.of(Role::TextMuted),
            );
            entries.push(Entry::new(key, vec![line]));
        }
        if entries.len() == before {
            let text = "No folders, agents or shells";
            entries.push(note_entry(Key::Note(name.clone(), Some(id.clone()), text.into()), text, 2, look));
            for cmd in [Cmd::AddFolder, Cmd::NewAgentHere, Cmd::NewShellHere] {
                entries.push(offer_entry(Key::Action(name.clone(), Some(id.clone()), cmd), 2, look));
            }
        }
    }

    /// A project folder's row under Files and, expanded, its entries.
    /// `shared`: another folder of the project has its name; `hidden`:
    /// hidden entries are drawn.
    fn root_entries(
        &self,
        workspace: &Workspace,
        project: &Id,
        root: &Row,
        (shared, hidden): (bool, bool),
        (look, width): (Look<'_>, usize),
        entries: &mut Vec<Entry>,
    ) {
        let expanded = self.folder_expanded(&workspace.name, project, &root.id, &[]);
        entries.push(root_row(workspace, project, root, (shared, expanded), (look, width)));
        if expanded {
            let changes = workspace.changes_under(root);
            let under = Under { workspace, project, root: &root.id, changes: &changes, hidden };
            self.folder_entries(under, &[], ROOT_LEAD + 2, (look, width), entries);
        }
    }

    /// A listed root or folder's entries at `lead` cells, folders first,
    /// each expanded folder's entries under it, then at most one note. A
    /// changed file shows its status letter at the right and an ignored one
    /// `!`; a folder holding a change shows a mark there. Ignored names draw
    /// in `git.ignored`, hidden ones in `text.muted`.
    fn folder_entries(
        &self,
        under: Under<'_>,
        segments: &[String],
        lead: usize,
        (look, width): (Look<'_>, usize),
        entries: &mut Vec<Entry>,
    ) {
        let Under { workspace, project, root, changes, hidden } = under;
        let name = &workspace.name;
        let glyphs = look.glyphs;
        let styles = look.styles;
        let listing = workspace.listings.get(&(root.clone(), segments.to_vec())).filter(|listing| listing.listed);
        let mut shown = 0;
        for entry in listing.map(|listing| listing.entries.as_slice()).unwrap_or_default() {
            if entry.hidden && !hidden {
                continue;
            }
            let mut child = segments.to_vec();
            child.push(entry.name.clone());
            shown += 1;
            let role = if entry.ignored {
                Role::GitIgnored
            } else if entry.hidden {
                Role::TextMuted
            } else {
                Role::Text
            };
            if entry.folder {
                let expanded = self.folder_expanded(name, project, root, &child);
                let left = vec![
                    Span::raw(format!("{}{}", spaces(lead), folder_mark(glyphs, expanded))),
                    Span::styled(entry.name.clone(), styles.of(role)),
                ];
                let right = if holds_change(changes, &child) || untracked_above(changes, &child) {
                    vec![Span::styled(glyphs.get(Glyph::Changed).to_string(), styles.of(summary::role(Glyph::Changed)))]
                } else {
                    Vec::new()
                };
                let key = Key::Folder(name.clone(), project.clone(), root.clone(), child.clone());
                entries.push(Entry::row(key, aligned(left, right, width, look.glyphs.set()), 1));
                if expanded {
                    self.folder_entries(under, &child, lead + 2, (look, width), entries);
                }
            } else {
                let link = if entry.link { " →" } else { "" };
                let left = vec![
                    Span::raw(format!("{}  {} ", spaces(lead), icons::file(glyphs, &entry.name))),
                    Span::styled(entry.name.clone(), styles.of(role)),
                    Span::raw(link),
                ];
                // A file in an untracked folder is untracked, unless ignored.
                let inherited = (!entry.ignored && untracked_above(changes, segments)).then_some("untracked");
                let status = changes.get(&child).map(String::as_str).or(inherited).and_then(status_letter);
                let right = match status {
                    Some((letter, role)) => vec![Span::styled(letter, styles.of(role))],
                    None if entry.ignored => vec![Span::styled("!", styles.of(Role::GitIgnored))],
                    None => Vec::new(),
                };
                let key = Key::File(name.clone(), project.clone(), root.clone(), child);
                entries.push(Entry::row(key, aligned(left, right, width, look.glyphs.set()), 1));
            }
        }
        let text = match listing {
            None if workspace.live() => Some("Listing…".to_string()),
            None => Some("Not listed: the workspace is not connected".into()),
            Some(listing) => {
                let mut parts = Vec::new();
                if let Some(error) = &listing.error {
                    parts.push(format!("Could not be listed: {error}"));
                } else if listing.loading || (listing.stale && workspace.live() && shown == 0) {
                    parts.push(if shown == 0 { "Listing…".into() } else { "Listing more…".into() });
                } else if listing.capped() {
                    parts.push(match listing.more() {
                        Some(more) => format!("{more} more entries; Find file reaches them"),
                        None => format!("The first {shown} entries; Find file reaches the rest"),
                    });
                } else if shown == 0 && listing.unnamed == 0 {
                    parts.push("Empty folder".into());
                }
                if listing.unnamed > 0 {
                    parts.push(format!("{} with names that are not UTF-8, not shown", listing.unnamed));
                }
                if workspace.live() && workspace.unwatched_folders.contains(&(root.clone(), segments.to_vec())) {
                    parts.push(UNWATCHED.into());
                }
                (!parts.is_empty()).then(|| parts.join(" · "))
            }
        };
        if let Some(text) = text {
            let key = Key::Listing(name.clone(), project.clone(), root.clone(), segments.to_vec());
            entries.push(note_entry(key, &text, lead + 2, look));
        }
    }

    /// The row selected now, fixing up a selection whose row went away:
    /// the row that took its place, or the last one.
    pub fn resolve(&mut self, entries: &[Entry]) -> usize {
        if entries.is_empty() {
            return 0;
        }
        if let Some(revealing) = self.revealing.clone() {
            if let Some(index) = entries.iter().position(|entry| entry.key == revealing) {
                self.revealing = None;
                self.selected = Some(revealing);
                self.selected_index = index;
                return index;
            }
            // Moved elsewhere meanwhile: the reveal is over.
            if !self.selected.as_ref().is_some_and(|selected| is_at_or_above(selected, &revealing)) {
                self.revealing = None;
            }
        }
        let found = self.selected.as_ref().and_then(|key| entries.iter().position(|entry| &entry.key == key));
        let index = found.unwrap_or_else(|| {
            // A row that went away gives way to its nearest ancestor still shown.
            let mut key = self.selected.clone();
            while let Some(parent) = key.as_ref().and_then(Key::parent) {
                if let Some(index) = entries.iter().position(|entry| entry.key == parent) {
                    return index;
                }
                key = Some(parent);
            }
            self.selected_index.min(entries.len() - 1)
        });
        self.selected = Some(entries[index].key.clone());
        self.selected_index = index;
        index
    }

    /// Moves the selection by `delta` rows.
    pub fn step(&mut self, entries: &[Entry], delta: isize) {
        let index = self.resolve(entries);
        let last = entries.len().saturating_sub(1);
        let next = index.saturating_add_signed(delta).min(last);
        if let Some(entry) = entries.get(next) {
            self.revealing = None;
            self.selected = Some(entry.key.clone());
            self.selected_index = next;
        }
    }

    pub fn select(&mut self, key: Key) {
        self.revealing = None;
        self.selected = Some(key);
    }

    /// Double-click changes disclosure without invoking a label's plus
    /// or switching to an already expanded project.
    pub fn toggle_heading(&mut self) {
        match self.selected.clone() {
            Some(Key::Project(name, project)) if self.focus_mode && self.is_expanded(&name, &project) => {
                self.focus_collapsed = true;
            }
            Some(Key::Project(name, project)) if self.is_expanded(&name, &project) => self.collapse(),
            Some(Key::Group(name, project, group)) => {
                let key = GroupKey::new(&name, project.as_ref(), group);
                if !self.collapsed_groups.remove(&key) {
                    self.collapsed_groups.insert(key);
                }
            }
            _ => self.expand(),
        }
    }

    /// Right: expand, or activate a project.
    pub fn expand(&mut self) {
        match self.selected.clone() {
            Some(Key::Workspace(name)) => {
                self.collapsed_workspaces.remove(&name);
            }
            Some(Key::Group(name, project, group)) => {
                self.collapsed_groups.remove(&GroupKey::new(&name, project.as_ref(), group));
            }
            Some(Key::Project(name, project)) => self.activate(&name, &project),
            Some(Key::Root(..) | Key::Folder(..)) => {
                self.toggle_folder(Some(true));
            }
            _ => {}
        }
    }

    /// Left: collapse an expanded workspace, project or folder, else go to
    /// the parent.
    pub fn collapse(&mut self) {
        match self.selected.clone() {
            Some(Key::Workspace(name)) => {
                self.collapsed_workspaces.insert(name);
            }
            Some(Key::Project(name, project)) if !self.focus_mode && self.is_expanded(&name, &project) => {
                self.expanded_projects.remove(&(name, project));
            }
            Some(Key::Group(name, project, group)) => {
                if !self.collapsed_groups.insert(GroupKey::new(&name, project.as_ref(), group)) {
                    self.selected = self.selected.as_ref().and_then(Key::parent);
                }
            }
            Some(key @ (Key::Root(..) | Key::Folder(..)))
                if key
                    .folder()
                    .is_some_and(|(w, p, r, s)| !self.narrowed(w, p) && self.folder_expanded(w, p, r, s)) =>
            {
                self.toggle_folder(Some(false));
            }
            Some(key) => {
                if let Some(parent) = key.parent() {
                    self.selected = Some(parent);
                }
            }
            None => {}
        }
    }

    /// Enter: toggle a workspace or folder, activate a project. A group
    /// label's Enter runs its `+`, which the app does.
    pub fn enter(&mut self) {
        match self.selected.clone() {
            Some(Key::Workspace(name)) => {
                if !self.collapsed_workspaces.remove(&name) {
                    self.collapsed_workspaces.insert(name);
                }
            }
            Some(Key::Root(..) | Key::Folder(..)) => {
                self.toggle_folder(None);
            }
            Some(Key::Project(name, project)) => {
                if !self.focus_mode && self.is_active(&name, &project) && self.is_expanded(&name, &project) {
                    self.expanded_projects.remove(&(name, project));
                } else {
                    self.activate(&name, &project);
                }
            }
            _ => self.expand(),
        }
    }

    /// Reveals a file or folder of a project's Files: the project active,
    /// its root and every folder above the entry expanded, a filter that
    /// narrows the tree cleared, and the entry's row selected, once it is
    /// listed if it is not yet.
    pub fn reveal_entry(&mut self, workspace: &str, project: &Id, root: &Id, segments: &[String], folder: bool) {
        self.activate(workspace, project);
        self.expand_files(workspace, project);
        if self.narrowed(workspace, project) {
            self.choose_filter(workspace, project, FilterPart::All);
        }
        for depth in 0..segments.len() {
            self.expanded_folders.insert((
                workspace.to_string(),
                project.clone(),
                root.clone(),
                segments[..depth].to_vec(),
            ));
        }
        let (workspace, project, root) = (workspace.to_string(), project.clone(), root.clone());
        let key = match (segments.is_empty(), folder) {
            (true, _) => Key::Root(workspace, project, root),
            (false, true) => Key::Folder(workspace, project, root, segments.to_vec()),
            (false, false) => Key::File(workspace, project, root, segments.to_vec()),
        };
        self.selected = Some(key.clone());
        self.revealing = Some(key);
    }

    /// Reveals a session: activates its project and expands its workspace,
    /// and selects it.
    pub fn reveal(&mut self, workspace: &Workspace, session: &Id) {
        let project = workspace.project_of(session);
        match &project {
            Some(project) => self.activate(&workspace.name, project),
            None => {
                self.collapsed_workspaces.remove(&workspace.name);
            }
        }
        self.selected = Some(Key::Session(workspace.name.clone(), project, session.clone()));
    }

    /// The lines all entries take, `height` of them shown, from the first
    /// line of the entry last drawn at the top.
    pub fn extent(&self, entries: &[Entry], height: usize) -> Extent {
        let total = entries.iter().map(Entry::height).sum();
        let first = self.top.as_ref().and_then(|key| entries.iter().position(|entry| &entry.key == key)).unwrap_or(0);
        let offset = entries.iter().take(first).map(Entry::height).sum();
        Extent::new(total, height, offset)
    }

    /// Scrolls so that the entry holding line `line` is at the top of a
    /// view `height` lines high. A selection scrolled out moves to the
    /// nearest entry shown whole, as the view keeps it in sight.
    pub fn scroll_to(&mut self, entries: &[Entry], line: usize, height: usize) {
        if entries.is_empty() {
            return;
        }
        let mut start = 0;
        let mut first = entries.len() - 1;
        for (index, entry) in entries.iter().enumerate() {
            if line < start + entry.height() {
                first = index;
                break;
            }
            start += entry.height();
        }
        // The last entry shown whole below it: at least the first.
        let mut last = first;
        let mut used = entries[first].height();
        while let Some(next) = entries.get(last + 1) {
            if used + next.height() > height {
                break;
            }
            used += next.height();
            last += 1;
        }
        let selected = self.resolve(entries);
        let kept = selected.clamp(first, last);
        self.selected = Some(entries[kept].key.clone());
        self.selected_index = kept;
        self.top = Some(entries[first].key.clone());
    }

    /// Draws the rows into `area`, each cut to end in `…` when it does not
    /// fit, keeping the scroll anchor. A row with a ground has it across
    /// the area, the caret's column included. The selected row is marked by
    /// a caret and on `surface.selected`, focused or not, its name in
    /// `text.accent`; the entry with a line on row `hover` is on
    /// `surface.hover` unless it is the selected one. Returns each drawn
    /// line's row and the entry it belongs to; a gap belongs to none.
    pub fn render(
        &mut self,
        entries: &[Entry],
        area: Rect,
        buf: &mut Buffer,
        (styles, set): (&Styles, GlyphSet),
        hover: Option<u16>,
    ) -> Vec<(u16, Key)> {
        let mut rows = Vec::new();
        if area.height == 0 || area.width == 0 || entries.is_empty() {
            return rows;
        }
        let selected = self.resolve(entries);
        let height = usize::from(area.height);
        let starts: Vec<usize> = entries
            .iter()
            .scan(0, |line, entry| {
                let start = *line;
                *line += entry.height();
                Some(start)
            })
            .collect();
        let anchor = self.top.as_ref().and_then(|key| entries.iter().position(|entry| &entry.key == key)).unwrap_or(0);
        let mut first = anchor;
        if selected < first {
            first = selected;
        }
        let selected_end = starts[selected] + entries[selected].height();
        while first < selected && selected_end - starts[first] > height {
            first += 1;
        }
        self.top = Some(entries[first].key.clone());
        let mut y = area.y;
        let bottom = area.y + area.height;
        // Each drawn line's row and its entry's index.
        let mut drawn = Vec::new();
        'entries: for (index, entry) in entries.iter().enumerate().skip(first) {
            // The first entry drawn shows no gap above it.
            if entry.gap && index > first {
                y += 1;
            }
            for (n, line) in entry.lines.iter().enumerate() {
                if y >= bottom {
                    break 'entries;
                }
                rows.push((y, entry.key.clone()));
                drawn.push((y, index));
                if let (0, Some(ground)) = (n, entry.ground) {
                    buf.set_style(Rect { y, height: 1, ..area }, styles.ground(ground));
                }
                let caret = if index == selected && n == 0 { caret(set) } else { " " };
                buf.set_string(area.x, y, caret, styles.of(Role::TextAccent));
                let row = Rect { x: area.x + 1, y, width: area.width.saturating_sub(1), height: 1 };
                // A row too long ends in `…`; hovering names it whole.
                let fitted = super::chrome::fit_end(line, usize::from(row.width), set);
                buf.set_line(row.x, row.y, &fitted, row.width);
                if index == selected {
                    buf.set_style(row, styles.of(Role::SurfaceSelected));
                    if let (0, Some(name)) = (n, entry.name) {
                        accent_name(&fitted, name, row, buf, styles.of(Role::TextAccent));
                    }
                }
                y += 1;
            }
        }
        let hovered = drawn.iter().find(|(y, _)| Some(*y) == hover).map(|&(_, index)| index);
        if let Some(hovered) = hovered.filter(|&index| index != selected) {
            for &(y, _) in drawn.iter().filter(|(_, index)| *index == hovered) {
                let row = Rect { x: area.x + 1, y, width: area.width.saturating_sub(1), height: 1 };
                super::menus::mark_row(buf, row, false, true, styles);
            }
        }
        rows
    }
}

/// Paints span `name` of `line`, drawn at `row`, in `accent`.
fn accent_name(line: &Line<'_>, name: usize, row: Rect, buf: &mut Buffer, accent: Style) {
    let Some(span) = line.spans.get(name) else { return };
    let before: usize = line.spans.iter().take(name).map(Span::width).sum();
    let (Ok(x), Ok(width)) = (u16::try_from(before), u16::try_from(span.width())) else { return };
    let x = row.x.saturating_add(x);
    let width = width.min(row.right().saturating_sub(x));
    buf.set_style(Rect { x, width, ..row }, accent);
}

/// What a connected workspace's band says of its daemon's settings: why
/// the file on disk is not applied, with its line and column, and the
/// settings that wait for the daemon's next start.
pub fn settings_notes(settings: &DaemonSettings) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(error) = &settings.error {
        notes.push(format!("Settings not applied: {error} · Edit workspace settings…"));
    }
    if !settings.pending_restart.is_empty() {
        notes.push(format!("Waiting for scryned's next start: {}", settings.pending_restart.join(", ")));
    }
    notes
}

/// What a workspace's band says when its `ssh` in `BatchMode` failed for
/// want of an answer: that it needs one, what `ssh` said, and that
/// Reconnect asks in this terminal.
pub fn asks(said: &str) -> Vec<String> {
    let said = said.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" ");
    let said = if said.is_empty() { String::new() } else { format!(": {said}") };
    vec![format!("ssh needs an answer{said}"), "Reconnect to answer it in this terminal".into()]
}

/// A note row at `lead` cells, in `text.muted`.
fn note_entry(key: Key, text: &str, lead: usize, look: Look<'_>) -> Entry {
    Entry::new(key, vec![Line::styled(format!("{}{text}", spaces(lead)), look.styles.of(Role::TextMuted))])
}

/// An empty state's row that runs its key's command: `+` and the
/// command's label at `lead` cells.
fn offer_entry(key: Key, lead: usize, look: Look<'_>) -> Entry {
    let label = match &key {
        Key::Action(.., cmd) | Key::Offer(cmd) => cmd.meta().label,
        _ => "",
    };
    let line = Line::from(vec![
        Span::raw(spaces(lead)),
        Span::styled(format!("{} ", look.glyphs.get(Glyph::Plus)), look.styles.of(Role::TextAccent)),
        Span::styled(label, look.styles.of(Role::Text)),
    ]);
    Entry::new(key, vec![line])
}

/// The cells before a group's marker, or the row standing in its label's
/// place: under the project's icon.
const GROUP_LEAD: usize = 2;

/// The cells before a row in a group, such as a session or a project
/// folder: under the group's label, itself under the project's name.
const ROOT_LEAD: usize = 4;

/// A project folder's row: marker, icon and the folder's name, its
/// parent's too when another folder of the project has the name
/// (`shared`), and at the right its branch, or that it is missing.
fn root_row(
    workspace: &Workspace,
    project: &Id,
    root: &Row,
    (shared, expanded): (bool, bool),
    (look, width): (Look<'_>, usize),
) -> Entry {
    let styles = look.styles;
    let right = if root.value.get("exists").and_then(Value::as_bool) == Some(false) {
        vec![Span::styled(mark(look.glyphs, Glyph::Stale, "missing"), styles.of(Role::AttentionStale))]
    } else if let Some(branch) = workspace.branch(root) {
        vec![Span::styled(branch_text(look.glyphs, &branch), styles.of(Role::TextMuted))]
    } else {
        Vec::new()
    };
    let mut left = vec![
        Span::raw(format!("{}{}", spaces(ROOT_LEAD), folder_mark(look.glyphs, expanded))),
        Span::styled(folder_name(root), styles.of(Role::Text)),
    ];
    if shared && let Some(parent) = parent_name(root) {
        left.push(Span::styled(format!("  {parent}"), styles.of(Role::TextMuted)));
    }
    Entry::row(
        Key::Root(workspace.name.clone(), project.clone(), root.id.clone()),
        aligned(left, right, width, look.glyphs.set()),
        1,
    )
}

/// A project's filter bar: `All │ Changed` as a segmented control on
/// `surface.selected`, its chosen segment filled with `border.focused`
/// while the navigator has the focus and `text.soft` otherwise, then the
/// name field: what was typed, or `filter` in `text.muted`.
fn filter_bar(workspace: &str, project: &Id, filter: &FilesFilter, look: Look<'_>) -> Entry {
    let styles = look.styles;
    let ground = styles.ground(Role::SurfaceSelected);
    let chosen = if look.focused { styles.filled(Role::BorderFocused) } else { styles.filled(Role::TextSoft) }
        .add_modifier(Modifier::BOLD);
    let other = ground.patch(styles.of(Role::Text));
    let separator = if look.glyphs.is_ascii() { " | " } else { " │ " };
    let field = match filter.name() {
        Some(_) => Span::styled(filter.text.clone(), styles.of(Role::Text)),
        None => Span::styled("filter", styles.of(Role::TextMuted)),
    };
    let line = Line::from(vec![
        Span::raw(spaces(FILTER_LEAD)),
        Span::styled("All", if filter.changed { other } else { chosen }),
        Span::styled(separator, ground.patch(styles.of(Role::TextMuted))),
        Span::styled("Changed", if filter.changed { chosen } else { other }),
        Span::raw("   "),
        Span::styled(format!("{} ", look.glyphs.get(Glyph::Filter)), styles.of(Role::TextMuted)),
        field,
    ]);
    Entry::new(Key::Filter(workspace.to_string(), project.clone()), vec![line])
}

/// What a filtered tree shows under one of a project's roots: Changed's
/// changed files (an untracked folder's files among them) and its untracked
/// folders not listed yet, else the name index's hits, each with its
/// status, kept when their name holds the name filter's text, and without
/// hidden ones when Show hidden files is off.
fn filtered_files(workspace: &Workspace, project: &Id, root: &Row, filter: &FilesFilter) -> Filtered {
    let changes = workspace.changes_under(root);
    let shown = |segments: &Vec<String>| filter.hidden || !segments.iter().any(|name| name.starts_with('.'));
    let found = if filter.changed {
        Filtered::changed(workspace, &root.id, &changes)
    } else {
        let hits = workspace.names.get(project).map(|search| search.hits.as_slice()).unwrap_or_default();
        let files = hits
            .iter()
            .filter(|(at, _)| *at == root.id)
            .map(|(_, segments)| (segments.clone(), changes.get(segments).cloned()))
            .collect();
        Filtered { files, ..Filtered::default() }
    };
    Filtered {
        files: found
            .files
            .into_iter()
            .filter(|(segments, _)| segments.last().is_some_and(|name| filter.keeps(name)))
            .filter(|(segments, _)| shown(segments))
            .collect(),
        pending: found.pending.into_iter().filter(shown).collect(),
        wanted: found.wanted,
    }
}

/// What a filtered tree draws under a root: files with their status, and
/// untracked folders not listed yet (`pending`); `wanted` is what to list
/// to learn more.
#[derive(Default)]
struct Filtered {
    files: BTreeMap<Vec<String>, Option<String>>,
    pending: BTreeSet<Vec<String>>,
    wanted: BTreeSet<Vec<String>>,
}

impl Filtered {
    /// A root's changes as Changed draws them. Git names an untracked
    /// folder, not the files in it, so each untracked path the listings
    /// say is a folder comes in as the files its listings hold, untracked,
    /// ignored ones left out, and its folders not listed yet as pending.
    /// Wanted: each untracked path's parent, to tell a folder from a file,
    /// and each untracked folder and folder in it.
    fn changed(workspace: &Workspace, root: &Id, changes: &BTreeMap<Vec<String>, String>) -> Self {
        let mut found = Self::default();
        for (path, status) in changes {
            if status != "untracked" {
                found.files.insert(path.clone(), Some(status.clone()));
                continue;
            }
            let Some((name, parent)) = path.split_last() else { continue };
            found.wanted.insert(parent.to_vec());
            let folder = listed(workspace, root, parent)
                .is_some_and(|listing| listing.entries.iter().any(|entry| entry.folder && entry.name == *name));
            if folder {
                found.walk(workspace, root, path);
            } else {
                found.files.insert(path.clone(), Some(status.clone()));
            }
        }
        found
    }

    fn walk(&mut self, workspace: &Workspace, root: &Id, folder: &[String]) {
        self.wanted.insert(folder.to_vec());
        let Some(listing) = listed(workspace, root, folder) else {
            self.pending.insert(folder.to_vec());
            return;
        };
        for entry in listing.entries.iter().filter(|entry| !entry.ignored) {
            let mut child = folder.to_vec();
            child.push(entry.name.clone());
            if entry.folder {
                self.walk(workspace, root, &child);
            } else {
                self.files.insert(child, Some("untracked".into()));
            }
        }
    }
}

/// A folder's listing once its first page came.
fn listed<'a>(workspace: &'a Workspace, root: &Id, segments: &[String]) -> Option<&'a super::browse::Listing> {
    workspace.listings.get(&(root.clone(), segments.to_vec())).filter(|listing| listing.listed)
}

/// A filtered Files tree: the files the filter keeps and the folders above
/// them, all expanded, under each project folder holding any when the
/// project has several, then a note: none kept, the name search under way,
/// failed or cut.
fn filtered_entries(
    workspace: &Workspace,
    project: &Id,
    roots: &[&Row],
    filter: &FilesFilter,
    (look, width): (Look<'_>, usize),
    entries: &mut Vec<Entry>,
) {
    let name = &workspace.name;
    let names: Vec<String> = roots.iter().map(|root| folder_name(root)).collect();
    let mut kept = 0;
    for (root, own) in roots.iter().zip(&names) {
        let filtered = filtered_files(workspace, project, root, filter);
        if filtered.files.is_empty() && filtered.pending.is_empty() {
            continue;
        }
        kept += filtered.files.len() + filtered.pending.len();
        let lead = if roots.len() > 1 {
            let shared = names.iter().filter(|other| *other == own).count() > 1;
            entries.push(root_row(workspace, project, root, (shared, true), (look, width)));
            ROOT_LEAD + 2
        } else {
            ROOT_LEAD
        };
        let under = (name.as_str(), project, &root.id);
        tree_entries(under, &filtered, &[], lead, (look, width), entries);
    }
    let search = workspace.names.get(project);
    let mut notes = Vec::new();
    if !filter.changed {
        match search {
            Some(search) if search.asked.is_some() => notes.push("Searching names…".to_string()),
            Some(search) if search.error.is_some() => {
                notes.push(format!("Names not searched: {}", search.error.clone().unwrap_or_default()));
            }
            Some(search) if search.truncated => {
                notes.push(format!("Only the first {} matches came; type more to narrow", super::browse::NAME_HITS));
            }
            None if !workspace.live() => notes.push("Not searched: the workspace is not connected".into()),
            None => notes.push("Searching names…".into()),
            Some(_) => {}
        }
    }
    let quiet = notes.iter().any(|note| note.starts_with("Searching") || note.starts_with("Not searched"));
    if kept == 0 && !quiet {
        notes.push(match (filter.changed, filter.name()) {
            (true, None) => "No changed files".to_string(),
            (true, Some(text)) => format!("No changed file's name contains “{text}”"),
            (false, text) => format!("No file's name contains “{}”", text.unwrap_or_default()),
        });
    }
    let muted = look.styles.of(Role::TextMuted);
    for note in notes {
        let lines = wrap(&note, width.saturating_sub(ROOT_LEAD))
            .into_iter()
            .map(|row| Line::styled(format!("{}{row}", spaces(ROOT_LEAD)), muted))
            .collect();
        entries.push(Entry::new(Key::Note(name.clone(), Some(project.clone()), note), lines));
    }
}

/// A filtered tree's rows below folder `segments` at `lead` cells: its
/// folders, expanded, then its files, each by name ignoring case. A file
/// shows its status letter, a folder holding a change the change mark. A
/// `pending` folder, untracked and not listed yet, says so.
fn tree_entries(
    (workspace, project, root): (&str, &Id, &Id),
    filtered: &Filtered,
    segments: &[String],
    lead: usize,
    (look, width): (Look<'_>, usize),
    entries: &mut Vec<Entry>,
) {
    let glyphs = look.glyphs;
    let styles = look.styles;
    let Filtered { files, pending, .. } = filtered;
    let mut folders: BTreeSet<(String, String)> = BTreeSet::new();
    let mut here: Vec<(String, Option<&str>)> = Vec::new();
    for (path, status) in files {
        let Some(rest) = path.strip_prefix(segments) else { continue };
        match rest {
            [name] => here.push((name.clone(), status.as_deref())),
            [name, ..] => {
                folders.insert((name.to_lowercase(), name.clone()));
            }
            [] => {}
        }
    }
    for path in pending {
        if let Some([name, ..]) = path.strip_prefix(segments) {
            folders.insert((name.to_lowercase(), name.clone()));
        }
    }
    let role = |name: &str| if name.starts_with('.') { Role::TextMuted } else { Role::Text };
    for (_, folder) in folders {
        let mut child = segments.to_vec();
        child.push(folder.clone());
        let changed = files.iter().any(|(path, status)| status.is_some() && path.starts_with(&child))
            || pending.iter().any(|path| path.starts_with(&child));
        let left = vec![
            Span::raw(format!("{}{}", spaces(lead), folder_mark(glyphs, true))),
            Span::styled(folder.clone(), styles.of(role(&folder))),
        ];
        let right = if changed {
            vec![Span::styled(glyphs.get(Glyph::Changed).to_string(), styles.of(summary::role(Glyph::Changed)))]
        } else {
            Vec::new()
        };
        let key = Key::Folder(workspace.to_string(), project.clone(), root.clone(), child.clone());
        entries.push(Entry::row(key, aligned(left, right, width, look.glyphs.set()), 1));
        tree_entries((workspace, project, root), filtered, &child, lead + 2, (look, width), entries);
    }
    if pending.contains(segments) {
        let key = Key::Listing(workspace.to_string(), project.clone(), root.clone(), segments.to_vec());
        entries.push(note_entry(key, "Listing…", lead + 2, look));
    }
    here.sort_by_cached_key(|(name, _)| name.to_lowercase());
    for (name, status) in here {
        let mut child = segments.to_vec();
        child.push(name.clone());
        let left = vec![
            Span::raw(format!("{}  {} ", spaces(lead), icons::file(glyphs, &name))),
            Span::styled(name.clone(), styles.of(role(&name))),
        ];
        let right = match status.and_then(status_letter) {
            Some((letter, role)) => vec![Span::styled(letter, styles.of(role))],
            None => Vec::new(),
        };
        let key = Key::File(workspace.to_string(), project.clone(), root.clone(), child);
        entries.push(Entry::row(key, aligned(left, right, width, look.glyphs.set()), 1));
    }
}

/// Whether `extra` fits on a row after `left`, with `right` at its end.
fn fits(left: &[Span<'_>], extra: &Span<'_>, right: &[Span<'_>], width: usize) -> bool {
    let used: usize = left.iter().map(Span::width).sum::<usize>() + extra.width();
    let right_width: usize = right.iter().map(Span::width).sum();
    used <= width.saturating_sub(MARGIN + if right.is_empty() { 0 } else { right_width + 1 })
}

/// A branch as a row shows it: `main ↑1 ↓2`, counts of none left out;
/// in the nerd set after the branch icon, as the v3.1 mockup draws it
/// there (its unicode screens draw none).
fn branch_text(glyphs: &Glyphs, branch: &Branch) -> String {
    let mut parts = Vec::new();
    if glyphs.set() == GlyphSet::Nerd {
        parts.push(glyphs.get(Glyph::Branch).to_string());
    }
    parts.push(branch.head.clone());
    for (glyph, count) in [(Glyph::Ahead, branch.ahead), (Glyph::Behind, branch.behind)] {
        if count > 0 {
            let sign = glyphs.get(glyph);
            parts.push(if glyphs.is_ascii() { format!("{sign} {count}") } else { format!("{sign}{count}") });
        }
    }
    parts.join(" ")
}

/// A project folder's name: the last folder of its host path.
fn folder_name(root: &Row) -> String {
    let path = field(root, "displayPath").unwrap_or_default();
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().filter(|name| !name.is_empty()).unwrap_or(path).to_string()
}

/// The folder a project folder sits in, by name.
fn parent_name(root: &Row) -> Option<String> {
    let path = field(root, "displayPath")?.trim_end_matches(['/', '\\']);
    let mut names = path.rsplit(['/', '\\']).filter(|name| !name.is_empty());
    names.next()?;
    names.next().map(str::to_string)
}

/// Whether a changed file sits somewhere below the folder `segments`.
fn holds_change(changes: &BTreeMap<Vec<String>, String>, segments: &[String]) -> bool {
    use std::ops::Bound;
    changes
        .range::<[String], _>((Bound::Excluded(segments), Bound::Unbounded))
        .next()
        .is_some_and(|(path, _)| path.len() > segments.len() && path.starts_with(segments))
}

/// Whether `segments` is, or is in, a folder Git names untracked: every
/// file below such a folder is untracked.
fn untracked_above(changes: &BTreeMap<Vec<String>, String>, segments: &[String]) -> bool {
    (1..=segments.len()).any(|depth| changes.get(&segments[..depth]).is_some_and(|status| status == "untracked"))
}

/// The note under an expanded folder that no watch holds: changes made
/// elsewhere show when it is listed again, expanded anew.
pub const UNWATCHED: &str = "Not watched for changes made elsewhere";

/// A Git status word's letter and the role it draws in: A, M, D, R, `?`
/// for untracked and `U` for a conflict, as `git status` prints them.
pub fn status_letter(status: &str) -> Option<(&'static str, Role)> {
    Some(match status {
        "added" => ("A", Role::GitAdded),
        "modified" => ("M", Role::GitModified),
        "deleted" => ("D", Role::GitDeleted),
        "renamed" => ("R", Role::GitRenamed),
        "untracked" => ("?", Role::GitUntracked),
        "conflict" => ("U", Role::GitConflict),
        _ => return None,
    })
}

/// A workspace band's right part: its route word and connection mark:
/// `●` connected, `◌` connecting, and once it is lost, `◌ stale` while it
/// keeps rows, then `⊘` unreachable, or `✗` when it refused.
fn connection(workspace: &Workspace, glyphs: &Glyphs, styles: &Styles) -> Vec<Span<'static>> {
    let mut spans = vec![Span::styled(workspace.route.word(), styles.of(Role::TextMuted)), Span::raw(" ")];
    let stale = |word: &str| Span::styled(mark(glyphs, Glyph::Stale, word), styles.of(Role::AttentionStale));
    match workspace.link {
        Link::Connected => {
            let connected = if glyphs.is_ascii() { "on" } else { "●" };
            spans.push(Span::styled(connected, styles.of(Role::WorkspaceConnected)));
        }
        Link::Connecting => spans.push(stale("")),
        Link::Refused(_) | Link::Incompatible { .. } | Link::Asks(_) | Link::Disconnected { .. } => {
            if workspace.known() {
                spans.push(stale("stale"));
                spans.push(Span::raw(" "));
            }
            let (glyph, role) = match workspace.link {
                Link::Refused(_) | Link::Incompatible { .. } | Link::Asks(_) => (Glyph::Error, Role::AttentionError),
                _ => (Glyph::Disconnected, Role::WorkspaceDisconnected),
            };
            spans.push(Span::styled(glyphs.get(glyph).to_string(), styles.of(role)));
        }
    }
    spans
}

/// A project's badges: how many of its sessions need the user, each need
/// after its own glyph and counting only its own sessions, the most
/// pressing first (`? 1 ✗ 1 ● 1`); then `± N` changed files, and `◌` while
/// any of it is stale. Read completions need nothing and count for none.
fn badges(workspace: &Workspace, project: &Id, glyphs: &Glyphs, styles: &Styles) -> Vec<Span<'static>> {
    let counts = summary::for_project(workspace, project);
    let mut badges: Vec<(Glyph, String)> = Vec::new();
    for (glyph, count) in
        [(Glyph::Input, counts.input), (Glyph::Error, counts.error), (Glyph::Finished, counts.finished_unread)]
    {
        if count > 0 {
            badges.push((glyph, format!("{} {count}", glyphs.get(glyph))));
        }
    }
    if counts.changed > 0 {
        badges.push((Glyph::Changed, format!("{} {}", glyphs.get(Glyph::Changed), counts.changed)));
    }
    if counts.stale {
        badges.push((Glyph::Stale, glyphs.get(Glyph::Stale).to_string()));
    }
    let mut spans = Vec::new();
    for (glyph, text) in badges {
        if !spans.is_empty() {
            spans.push(Span::raw(" "));
        }
        spans.push(Span::styled(text, styles.of(summary::role(glyph))));
    }
    spans
}

impl Navigator {
    /// Adds the heading and its project-specific plus. Returns whether to draw the children.
    fn push_group_label(
        &self,
        workspace: &str,
        project: Option<&Id>,
        group: Group,
        look: Look<'_>,
        width: usize,
        entries: &mut Vec<Entry>,
    ) -> bool {
        let expanded = !self.collapsed_groups.contains(&GroupKey::new(workspace, project, group));
        let muted = look.styles.of(Role::TextMuted);
        let left = vec![
            Span::styled(format!("{}{} ", spaces(GROUP_LEAD), marker(look.glyphs, expanded)), muted),
            Span::styled(group.label(), muted.add_modifier(Modifier::BOLD)),
        ];
        let right = if project.is_some() {
            vec![Span::styled(look.glyphs.get(Glyph::Plus).to_string(), muted)]
        } else {
            Vec::new()
        };
        entries.push(Entry::row(
            Key::Group(workspace.to_string(), project.cloned(), group),
            aligned(left, right, width, look.glyphs.set()),
            1,
        ));
        expanded
    }

    /// The Agents and Shells of a project, or of `No project`: each group
    /// labelled with its rows under it, its one row in the label's place, or
    /// nothing.
    fn session_groups(
        &self,
        workspace: &Workspace,
        project: Option<&Id>,
        look: Look<'_>,
        width: usize,
        entries: &mut Vec<Entry>,
    ) {
        let (agents, shells): (Vec<&Row>, Vec<&Row>) =
            workspace.sessions_of(project).into_iter().partition(|session| workspace.is_agent(session));
        for (group, sessions) in [(Group::Agents, agents), (Group::Shells, shells)] {
            if let [session] = sessions.as_slice() {
                entries.push(session_entry(workspace, project, session, (GROUP_LEAD, false), look, width));
                continue;
            }
            if sessions.is_empty() {
                continue;
            }
            if !self.push_group_label(&workspace.name, project, group, look, width, entries) {
                continue;
            }
            let mut names: BTreeMap<String, usize> = BTreeMap::new();
            for session in &sessions {
                *names.entry(workspace.session_name(session)).or_default() += 1;
            }
            for session in sessions {
                let shared = names.get(&workspace.session_name(session)).is_some_and(|count| *count > 1);
                entries.push(session_entry(workspace, project, session, (ROOT_LEAD, shared), look, width));
            }
        }
    }
}

/// A session's state at the right of its row: what it needs (`? input`,
/// `✗ error`, `● done`), else `↻` while it runs or how it ended, then `◌`
/// while its workspace is not live.
fn state(workspace: &Workspace, session: &Row, glyphs: &Glyphs, styles: &Styles) -> (Vec<Span<'static>>, Role) {
    let shown = match workspace.attention(&session.id).and_then(need) {
        Some(need) => Some((summary::need_glyph(need), summary::word(need, Some(session)))),
        None => match field(session, "state") {
            Some("running") => Some((Glyph::Running, "")),
            Some("exited") => Some((Glyph::FinishedRead, if summary::ended(session) { "ended" } else { "exited" })),
            Some("lost") => Some((Glyph::FinishedRead, "lost")),
            _ => None,
        },
    };
    let mut spans = Vec::new();
    let mut role = Role::Text;
    if let Some((glyph, word)) = shown {
        role = summary::role(glyph);
        spans.push(Span::styled(mark(glyphs, glyph, word), styles.of(role)));
    }
    if !workspace.live() {
        if !spans.is_empty() {
            spans.push(Span::raw(" "));
        }
        spans.push(Span::styled(glyphs.get(Glyph::Stale).to_string(), styles.of(Role::AttentionStale)));
    }
    (spans, role)
}

/// An agent's or shell's row at `lead` cells: its icon, name, last folder
/// when it fits, and its state at the right. A row whose name another in
/// its list shares (`shared`) always names its folder.
fn session_entry(
    workspace: &Workspace,
    project: Option<&Id>,
    session: &Row,
    (lead, shared): (usize, bool),
    look: Look<'_>,
    width: usize,
) -> Entry {
    let glyphs = look.glyphs;
    let styles = look.styles;
    let kind = if workspace.is_agent(session) { Glyph::Agent } else { Glyph::Shell };
    let icon = workspace.profile_icon(session).and_then(Glyph::by_name).unwrap_or(kind);
    let (right, role) = state(workspace, session, glyphs, styles);
    let icon_role = if role == Role::Text { Role::Text } else { role };
    let mut left = vec![
        Span::raw(spaces(lead)),
        Span::styled(format!("{} ", glyphs.get(icon)), styles.of(icon_role)),
        Span::styled(workspace.session_name(session), styles.of(Role::Text)),
    ];
    if let Some(folder) = workspace.session_folder(session) {
        let folder = Span::styled(format!("  {folder}"), styles.of(Role::TextMuted));
        let used: usize = left.iter().map(Span::width).sum::<usize>() + folder.width();
        let right_width: usize = right.iter().map(Span::width).sum();
        let room = width.saturating_sub(MARGIN + if right.is_empty() { 0 } else { right_width + 1 });
        if shared || used <= room {
            left.push(folder);
        }
    }
    let key = Key::Session(workspace.name.clone(), project.cloned(), session.id.clone());
    Entry::row(key, aligned(left, right, width, look.glyphs.set()), 2)
}

/// A scratch's row under its project's Scratch label: its name on `text`,
/// then its first line on `text.muted`, cut to fit.
fn scratch_entry(workspace: &str, project: &Id, listed: &Listed, look: Look<'_>, width: usize) -> Entry {
    let styles = look.styles;
    let mut left = vec![Span::raw(spaces(ROOT_LEAD)), Span::styled(listed.name.clone(), styles.of(Role::Text))];
    if !listed.first.is_empty() {
        left.push(Span::styled(format!("  {}", listed.first), styles.of(Role::TextMuted)));
    }
    let key = Key::Scratch(workspace.to_string(), project.clone(), listed.name.clone());
    Entry::row(key, aligned(left, Vec::new(), width, look.glyphs.set()), 1)
}

/// The text of every line of `entries`, a gap as an empty line, for tests.
pub fn texts(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|entry| entry.gap.then(String::new).into_iter().chain(entry.lines.iter().map(summary::plain)))
        .collect()
}

/// Cells a navigator line needs, caret included.
pub fn needed(entries: &[Entry]) -> usize {
    entries.iter().flat_map(|entry| entry.lines.iter()).map(|line| line.width() + 1).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use serde_json::json;

    use super::super::app::text;
    use super::super::model::fixtures::*;
    use super::super::model::{Branch, ChangedFile, Changes, RouteKind, Update};
    use super::super::style;
    use super::*;

    fn workspaces() -> Vec<Workspace> {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &["r1"]),
                project("p2", "notes", &["r2"]),
                root("r1", "/s/atlas", Some("g1")),
                root("r2", "/s/notes", None),
                repository("g1", "r1", [0; 4], 1),
                profile("fa", "fixture agent", true),
                launched(session("s1", Some("p1"), "running", "fixture agent"), "fa"),
                attention("s1", "needsInput", true, true),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let mut beta = Workspace::new("beta", id("w2"), false).with_route(RouteKind::Wss);
        beta.apply(Update::Snapshot(vec![project("p9", "beacon", &[])]), now);
        beta.apply(Update::Link(Link::Connected), now);
        vec![alpha, beta]
    }

    fn glyphs() -> Glyphs {
        Glyphs::new(GlyphSet::Unicode, &BTreeMap::new()).0
    }

    static PLAIN: std::sync::LazyLock<Styles> = std::sync::LazyLock::new(|| Styles::terminal(false));

    fn look(glyphs: &Glyphs) -> Look<'_> {
        Look { glyphs, styles: &PLAIN, now: Instant::now(), focused: false }
    }

    /// The rows drawn in a navigator `width` columns wide, its last column
    /// kept for the scrollbar as the screen keeps it.
    fn drawn(nav: &mut Navigator, workspaces: &[Workspace], styles: &Styles, (width, height): (u16, u16)) -> Buffer {
        let glyphs = glyphs();
        let look = Look { glyphs: &glyphs, styles, now: Instant::now(), focused: false };
        let entries = nav.entries(workspaces, look, usize::from(width - 2));
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                let area = Rect { width: width - 1, ..frame.area() };
                nav.render(&entries, area, frame.buffer_mut(), (styles, glyphs.set()), None);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    /// Each need counts only its own sessions: one agent needing input and
    /// one done, unread, read `? 1 ● 1`, never `? 2`; a read completion
    /// counts for none.
    #[test]
    fn a_project_rows_input_count_holds_only_the_sessions_that_need_input() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &[]),
                profile("fa", "fixture agent", true),
                launched(session("s1", Some("p1"), "running", "asker"), "fa"),
                attention("s1", "needsInput", true, true),
                launched(session("s2", Some("p1"), "exited", "finisher"), "fa"),
                attention("s2", "done", true, true),
                launched(session("s3", Some("p1"), "exited", "failer"), "fa"),
                attention("s3", "error", true, true),
                launched(session("s4", Some("p1"), "exited", "reader"), "fa"),
                attention("s4", "done", false, true),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let glyphs = glyphs();
        let shown = texts(&Navigator::default().entries(&[alpha], look(&glyphs), 40));
        assert_eq!(shown[1], "▸ ◇ atlas                   ? 1 ✗ 1 ● 1", "{shown:?}");
    }

    #[test]
    fn focus_mode_expands_only_the_active_project_across_workspaces() {
        let workspaces = workspaces();
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        assert!(nav.focus_mode, "Focus mode starts enabled");
        assert_eq!(
            texts(&nav.entries(&workspaces, look(&glyphs), 40)),
            [
                "▣ alpha                         local ●",
                "▸ ◇ atlas  main ↑1                  ? 1",
                "▸ ◇ notes",
                "",
                "▣ beta                            wss ●",
                "▸ ◇ beacon",
            ]
        );
        nav.activate("alpha", &id("p1"));
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(
            shown,
            [
                "▣ alpha                         local ●",
                "▾ ◇ atlas  main ↑1                  ? 1",
                "  ◆ fixture agent               ? input",
                "  ▾ FILES                             +",
                "    All │ Changed   ⌕ filter",
                "      Listing…",
                "    + Add folder…",
                "▸ ◇ notes",
                "",
                "▣ beta                            wss ●",
                "▸ ◇ beacon",
            ]
        );
        nav.activate("beta", &id("p9"));
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert!(shown.contains(&"▸ ◇ atlas  main ↑1                  ? 1".to_string()), "{shown:?}");
        assert!(shown.contains(&"▾ ◇ beacon".to_string()));
        assert!(shown.contains(&"  No folders, agents or shells".to_string()), "{shown:?}");
        nav.toggle_focus_mode();
        nav.activate("alpha", &id("p2"));
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert!(shown.contains(&"▾ ◇ beacon".to_string()) && shown.contains(&"▾ ◇ notes".to_string()), "{shown:?}");
    }

    /// The mockup's navigator, 34 columns wide: one workspace with a
    /// project of two agents, two shells and a folder, and another of one.
    fn mockup() -> Vec<Workspace> {
        let now = Instant::now();
        let mut archology = Workspace::new("archology", id("w1"), true);
        archology.apply(
            Update::Snapshot(vec![
                project("p1", "tab-strip", &["r1", "r3"]),
                project("p2", "theme-roles", &["r2"]),
                root("r1", "/s/scryne", Some("g1")),
                root("r2", "/s/protocol", None),
                root("r3", "/s/fresh", None),
                repository("g1", "r1", [1, 2, 0, 0], 1),
                profile("cc", "Claude Code", true),
                profile("fa", "Fixture agent", true),
                launched(session("s1", Some("p1"), "running", "Claude Code"), "cc"),
                launched(session("s22", Some("p1"), "running", "Fixture agent"), "fa"),
                attention("s22", "needsInput", true, true),
                session("s333", Some("p1"), "running", "zsh"),
                session("s4444", Some("p1"), "running", "cargo watch"),
                session("s55555", Some("p2"), "running", "reviewer"),
                attention("s55555", "done", true, false),
            ]),
            now,
        );
        let file =
            |path: &str| ChangedFile { path: path.into(), status: "modified".into(), staged: false, unstaged: true };
        let changes = Changes { files: vec![file("a.rs"), file("b.rs"), file("c.md")], truncated: false };
        archology.apply(Update::Repository { id: id("g1"), changes: Some(changes) }, now);
        archology.apply(Update::Link(Link::Connected), now);
        let mut host = Workspace::new("build-host", id("w2"), false);
        host.apply(Update::Snapshot(vec![project("p9", "nightly-ci", &[])]), now);
        host.apply(Update::Link(Link::Connected), now);
        let mut devbox = Workspace::new("devbox", id("w3"), false).with_route(RouteKind::Docker);
        devbox.apply(Update::Snapshot(vec![project("p8", "kernel", &[])]), now);
        devbox.apply(Update::Link(Link::Disconnected { reason: "unreachable".into(), retry: None }), now);
        vec![archology, host, devbox]
    }

    #[test]
    fn folding_files_preserves_root_expansion_and_pauses_filtered_searches_until_reopened() {
        let workspaces = mockup();
        let mut nav = Navigator::default();
        let project = id("p1");
        nav.activate("archology", &project);
        nav.select(Key::Root("archology".into(), project.clone(), id("r1")));
        nav.expand();
        let folders = nav.shown_folders(&workspaces);
        assert_eq!(folders.len(), 1);
        nav.select(Key::Group("archology".into(), Some(project.clone()), Group::Files));
        nav.collapse();
        assert_eq!(nav.shown_folders(&workspaces), []);
        nav.expand();
        assert_eq!(nav.shown_folders(&workspaces), folders);
        nav.change_filter("archology", &project, |filter| filter.text.push('a'));
        nav.toggle_heading();
        assert_eq!(nav.name_searches(&workspaces), []);
        nav.toggle_heading();
        assert_eq!(nav.name_searches(&workspaces).len(), 1);
        nav.collapse();
        nav.reveal_entry("archology", &project, &id("r1"), &["a.rs".into()], false);
        assert!(nav.files_visible("archology", &project));
        assert_eq!(nav.shown_folders(&workspaces), folders);
    }

    /// The nerd set draws Nerd Font icons where the v3.1 mockup's nerd
    /// screens do: `nf-md-plus` for a label's `+` and Add folder…,
    /// `nf-md-filter` in the filter bar, and `nf-dev-git_branch` before a
    /// branch.
    #[test]
    fn the_nerd_set_draws_the_mockups_plus_filter_and_branch_icons() {
        let workspaces = mockup();
        let mut nav = Navigator::default();
        nav.activate("archology", &id("p1"));
        let nerd = Glyphs::new(GlyphSet::Nerd, &BTreeMap::new()).0;
        let shown = texts(&nav.entries(&workspaces, look(&nerd), 34));
        let row =
            |start: &str| shown.iter().find(|row| row.trim_start().starts_with(start)).cloned().unwrap_or_default();
        assert_eq!(row("▾ AGENTS"), "  ▾ AGENTS                      \u{f0415}");
        assert_eq!(row("▾ FILES"), "  ▾ FILES                       \u{f0415}");
        assert_eq!(row("All"), "    All │ Changed   \u{f0232} filter");
        assert_eq!(row("\u{f0415} Add folder…"), "    \u{f0415} Add folder…");
        assert!(row("▸ \u{f024b} scryne").ends_with("\u{e725} main \u{f005d}1"), "{shown:#?}");
        let unicode = texts(&nav.entries(&workspaces, look(&glyphs()), 34));
        assert!(unicode.contains(&"    ▸ scryne              main ↑1".to_string()), "{unicode:#?}");
        assert!(unicode.contains(&"    All │ Changed   ⌕ filter".to_string()), "{unicode:#?}");
        assert!(unicode.contains(&"    + Add folder…".to_string()), "{unicode:#?}");
    }

    /// The `ascii` set, for terminals that draw East Asian ambiguous-width
    /// characters double-wide, marks disclosure with `>` and `v` and the
    /// selection with `>`; the others keep `▸`, `▾` and `›`.
    #[test]
    fn the_ascii_set_draws_no_triangles_or_chevron() {
        let workspaces = mockup();
        let mut nav = Navigator::default();
        nav.activate("archology", &id("p1"));
        nav.expanded_folders.insert(("archology".into(), id("p1"), id("r1"), Vec::new()));
        nav.select(Key::Project("archology".into(), id("p2")));
        let ascii = Glyphs::new(GlyphSet::Ascii, &BTreeMap::new()).0;
        let draw = |nav: &mut Navigator, glyphs: &Glyphs| {
            let look = Look { glyphs, styles: &PLAIN, now: Instant::now(), focused: false };
            let entries = nav.entries(&workspaces, look, 40);
            let mut terminal = Terminal::new(TestBackend::new(42, 30)).unwrap();
            terminal
                .draw(|frame| {
                    nav.render(&entries, frame.area(), frame.buffer_mut(), (&PLAIN, glyphs.set()), None);
                })
                .unwrap();
            text(terminal.backend().buffer())
        };
        let shown = draw(&mut nav, &ascii);
        let all = shown.join("\n");
        assert!(!all.contains(['▸', '▾', '›']), "{all}");
        assert!(shown.iter().any(|row| row.starts_with(" v * tab-strip")), "{all}");
        assert!(shown.iter().any(|row| row.starts_with(">> * theme-roles")), "the selection:\n{all}");
        assert!(shown.iter().any(|row| row.starts_with("     v scryne")), "an expanded folder:\n{all}");
        assert!(shown.iter().any(|row| row.starts_with("     > fresh")), "a collapsed one:\n{all}");
        let unicode = draw(&mut nav, &glyphs()).join("\n");
        assert!(unicode.contains("›▸ ◇ theme-roles") && unicode.contains("▾ scryne"), "{unicode}");
    }

    #[test]
    fn rows_draw_as_the_mockup_does_at_34_columns() {
        let workspaces = mockup();
        let mut nav = Navigator::default();
        nav.activate("archology", &id("p1"));
        nav.collapsed_workspaces.insert("devbox".into());
        nav.select(Key::Session("archology".into(), Some(id("p1")), id("s4444")));
        let tokyo = Styles::new(style::built_in("tokyo-night").unwrap(), true);
        let buffer = drawn(&mut nav, &workspaces, &tokyo, (34, 19));
        assert_eq!(
            text(&buffer),
            [
                " ▣ archology             local ●",
                " ▾ ◇ tab-strip           ? 1 ± 3",
                "   ▾ AGENTS                    +",
                "     ◆ Claude Code             ↻",
                "     ◆ Fixture agent     ? input",
                "   ▾ SHELLS                    +",
                "     ❯ zsh                     ↻",
                "›    ❯ cargo watch             ↻",
                "   ▾ FILES                     +",
                "     All │ Changed   ⌕ filter",
                "     ▸ scryne            main ↑1",
                "     ▸ fresh",
                "     + Add folder…",
                " ▸ ◇ theme-roles             ● 1",
                "",
                " ▣ build-host              ssh ●",
                " ▸ ◇ nightly-ci",
                "",
                " ▣ devbox       docker ◌ stale ⊘",
            ]
        );
        let at = |x: u16, y: u16| buffer.cell((x, y)).unwrap().style();
        let bg = |role: Role| tokyo.of(role).bg;
        // Bands on surface.strip and sub-headers on surface.raised, the caret's column too.
        assert_eq!(at(0, 0).bg, bg(Role::SurfaceStrip));
        assert_eq!(at(20, 0).bg, bg(Role::SurfaceStrip));
        assert_eq!(at(0, 1).bg, bg(Role::SurfaceRaised));
        assert_eq!(at(1, 0).fg, tokyo.of(Role::WorkspaceRoute).fg, "the route icon");
        assert_eq!(at(31, 0).fg, tokyo.of(Role::WorkspaceConnected).fg, "the connection mark");
        assert_eq!(at(25, 0).fg, tokyo.of(Role::TextMuted).fg, "the route word");
        assert_eq!(at(23, 18).fg, tokyo.of(Role::AttentionStale).fg, "stale");
        assert_eq!(at(31, 18).fg, tokyo.of(Role::WorkspaceDisconnected).fg, "unreachable");
        // The active project's name in text.accent; its badges in their roles.
        assert_eq!(at(5, 1).fg, tokyo.of(Role::TextAccent).fg);
        assert_eq!(at(5, 13).fg, tokyo.of(Role::Text).fg, "another project's name");
        // Add folder… ends Files in text.muted.
        assert_eq!(at(6, 12).fg, tokyo.of(Role::TextMuted).fg, "Add folder…");
        // A project folder's branch in text.muted.
        assert_eq!(at(26, 10).fg, tokyo.of(Role::TextMuted).fg);
        assert_eq!(at(25, 1).fg, tokyo.of(Role::AttentionInput).fg);
        assert_eq!(at(29, 1).fg, tokyo.of(Role::GitModified).fg);
        // Labels and their `+` in text.muted.
        assert_eq!(at(3, 2).fg, tokyo.of(Role::TextMuted).fg);
        assert_eq!(at(31, 2).fg, tokyo.of(Role::TextMuted).fg);
        // A session's state in its attention role.
        assert_eq!(at(27, 4).fg, tokyo.of(Role::AttentionInput).fg);
        assert_eq!(at(31, 3).fg, tokyo.of(Role::AttentionRunning).fg);
        // The selected row on surface.selected, its name in text.accent.
        assert_eq!(at(7, 7).bg, bg(Role::SurfaceSelected));
        assert_eq!(at(7, 7).fg, tokyo.of(Role::TextAccent).fg);
        assert_eq!(at(0, 7).fg, tokyo.of(Role::TextAccent).fg, "the caret");
        assert_eq!(at(7, 6).fg, tokyo.of(Role::Text).fg, "a row not selected");
        // The filter bar: All chosen, filled with text.soft while Projects
        // is not focused; Changed on surface.selected; the field's word muted.
        let soft = tokyo.filled(Role::TextSoft);
        assert_eq!((at(5, 9).fg, at(5, 9).bg), (soft.fg, soft.bg), "All");
        assert!(at(5, 9).add_modifier.contains(Modifier::BOLD));
        assert_eq!(at(11, 9).bg, bg(Role::SurfaceSelected), "Changed");
        assert_eq!(at(11, 9).fg, tokyo.of(Role::Text).fg);
        assert_eq!(at(25, 9).fg, tokyo.of(Role::TextMuted).fg, "filter");
        // The bar's column is left alone.
        assert_eq!(at(33, 0).bg, Some(ratatui::style::Color::Reset));
    }

    #[test]
    fn a_group_of_one_takes_its_labels_place_each_group_on_its_own() {
        let now = Instant::now();
        let mut workspaces = mockup();
        let archology = &mut workspaces[0];
        let remove = |kind: &str, id: &str| scryne_protocol::events::RowChange {
            action: scryne_protocol::events::Action::Remove,
            kind: kind.into(),
            id: super::super::model::fixtures::id(id),
            row: None,
        };
        // One agent: no AGENTS label; the shells keep theirs.
        archology.apply(Update::Changes(vec![remove("session", "s1")]), now);
        let mut nav = Navigator::default();
        nav.activate("archology", &id("p1"));
        let glyphs = glyphs();
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 32));
        assert_eq!(
            &shown[1..9],
            [
                "▾ ◇ tab-strip           ? 1 ± 3",
                "  ◆ Fixture agent       ? input",
                "  ▾ SHELLS                    +",
                "    ❯ zsh                     ↻",
                "    ❯ cargo watch             ↻",
                "  ▾ FILES                     +",
                "    All │ Changed   ⌕ filter",
                "    ▸ scryne            main ↑1",
            ]
        );
        // One shell too: neither group has a label.
        workspaces[0].apply(Update::Changes(vec![remove("session", "s333")]), now);
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 32));
        assert_eq!(&shown[2..4], ["  ◆ Fixture agent       ? input", "  ❯ cargo watch               ↻"]);
        // No sessions: neither group is drawn, and the project offers to
        // start an agent or a shell in its place.
        workspaces[0].apply(Update::Changes(vec![remove("session", "s22"), remove("session", "s4444")]), now);
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 32));
        assert_eq!(
            &shown[1..7],
            [
                "▾ ◇ tab-strip               ± 3",
                "  + New agent here",
                "  + New shell here",
                "  ▾ FILES                     +",
                "    All │ Changed   ⌕ filter",
                "    ▸ scryne            main ↑1"
            ]
        );
    }

    #[test]
    fn no_project_is_drawn_only_when_it_has_sessions() {
        let now = Instant::now();
        let mut workspaces = workspaces();
        let glyphs = glyphs();
        let nav = Navigator::default();
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert!(!shown.iter().any(|row| row.contains("No project")), "{shown:?}");
        let put = |row: Row| scryne_protocol::events::RowChange {
            action: scryne_protocol::events::Action::Put,
            kind: row.kind.clone(),
            id: row.id.clone(),
            row: Some(row),
        };
        workspaces[0].apply(
            Update::Changes(vec![
                put(session("s7", None, "running", "loose shell")),
                put(launched(session("s8", None, "exited", "loose agent"), "fa")),
                put(session("s99", None, "running", "other shell")),
            ]),
            now,
        );
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(
            &shown[..8],
            [
                "▣ alpha                         local ●",
                "▸ ◇ atlas  main ↑1                  ? 1",
                "▸ ◇ notes",
                "  No project",
                "  ◆ loose agent                ○ exited",
                "  ▾ SHELLS",
                "    ❯ loose shell                     ↻",
                "    ❯ other shell                     ↻",
            ],
            "No project's labels have no `+`"
        );
        let entries = nav.entries(&workspaces, look(&glyphs), 40);
        let keys: Vec<&Key> = entries.iter().map(|entry| &entry.key).collect();
        assert!(keys.contains(&&Key::NoProject("alpha".into())));
        assert!(keys.contains(&&Key::Session("alpha".into(), None, id("s7"))));
        assert_eq!(Key::Session("alpha".into(), None, id("s7")).parent(), Some(Key::NoProject("alpha".into())));
        assert_eq!(Key::Group("alpha".into(), None, Group::Shells).plus(), None);
    }

    #[test]
    fn two_rows_of_one_name_add_their_folder_and_others_name_it_when_it_fits() {
        let now = Instant::now();
        let in_folder = |id: &str, label: &str, segments: &[&str]| {
            let mut row = session(id, Some("p1"), "running", label);
            let segments: Vec<_> = segments.iter().map(|name| json!({"encoding": "utf8", "value": name})).collect();
            row.value.insert("cwd".into(), json!({"workspaceId": "w1", "rootId": "r1", "segments": segments}));
            row
        };
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &["r1"]),
                root("r1", "/s/atlas", None),
                in_folder("s1", "zsh", &["app"]),
                in_folder("s22", "zsh", &["docs"]),
                in_folder("s333", "a shell with a long name", &["crates"]),
                in_folder("s4444", "cargo", &[]),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let workspaces = vec![alpha];
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let glyphs = glyphs();
        let entries = nav.entries(&workspaces, look(&glyphs), 33);
        assert_eq!(
            &texts(&entries)[2..7],
            [
                "  ▾ SHELLS                     +",
                "    ❯ zsh  app                 ↻",
                "    ❯ zsh  docs                ↻",
                "    ❯ a shell with a long name ↻",
                "    ❯ cargo  atlas             ↻",
            ]
        );
        // Too narrow for the folder: a shared name keeps it and is cut.
        let entries = nav.entries(&workspaces, look(&glyphs), 16);
        let rows = texts(&entries);
        assert_eq!(&rows[3..5], ["    ❯ zsh  a… ↻", "    ❯ zsh  d… ↻"]);
        assert_eq!(rows[6], "    ❯ cargo   ↻", "a name of its own drops the folder");
        assert_eq!(entries[3].whole.as_deref(), Some("❯ zsh  app"));
        // The full path is where the status line finds it.
        let row = workspaces[0].row("session", &id("s22")).unwrap();
        assert_eq!(workspaces[0].session_path(row).as_deref(), Some("/s/atlas/docs"));
    }

    /// A session ended on purpose reads `○ ended`, its attention an exit
    /// the daemon keeps read: no error mark on its row or its project.
    #[test]
    fn a_session_ended_on_purpose_reads_ended_with_no_error_mark() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        let mut ended = session("s1", Some("p1"), "exited", "reviewer");
        ended.value.insert("exit".into(), json!({"code": null, "signal": "SIGHUP", "reason": "ended"}));
        let mut quit = session("s22", Some("p1"), "exited", "quit");
        quit.value.insert("exit".into(), json!({"code": 0, "signal": null, "reason": "exited"}));
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &[]),
                ended,
                quit,
                attention("s1", "exited", false, false),
                attention("s22", "exited", false, false),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let workspaces = vec![alpha];
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let glyphs = glyphs();
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(shown[1], "▾ ◇ atlas", "no attention badge: {shown:#?}");
        assert!(shown.contains(&"    ❯ reviewer                  ○ ended".to_string()), "{shown:#?}");
        assert!(shown.contains(&"    ❯ quit                       ○ done".to_string()), "{shown:#?}");
        assert!(super::super::attention::items(&workspaces).iter().all(|item| item.need != summary::Need::Error));
    }

    /// Spec Attention 2: after a restart, a lost session's attention that
    /// asked a question is `unknown` and read. Its row reads `○ lost`, its
    /// project shows no badge, and Attention lists nothing for it.
    #[test]
    fn a_lost_sessions_unknown_attention_reads_lost_and_is_listed_nowhere() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        let mut lost = attention("s1", "unknown", false, true);
        lost.value.insert("source".into(), json!("exit"));
        lost.value.insert("message".into(), serde_json::Value::Null);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &[]),
                profile("fa", "fixture agent", true),
                launched(session("s1", Some("p1"), "lost", "asker"), "fa"),
                lost,
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let workspaces = vec![alpha];
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let glyphs = glyphs();
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(shown[1], "▾ ◇ atlas", "no attention badge: {shown:#?}");
        assert!(shown.iter().any(|line| line.contains("asker") && line.ends_with("○ lost")), "{shown:#?}");
        assert!(super::super::attention::items(&workspaces).is_empty(), "Attention lists nothing for it");
    }

    #[test]
    fn a_shell_running_an_agent_cli_stays_a_shell() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &[]),
                profile("sh", "bash", false),
                launched(session("s1", Some("p1"), "running", "claude in bash"), "sh"),
                // The daemon detected an agent in it; the row stays a shell.
                attention("s1", "needsInput", true, true),
            ]),
            now,
        );
        let row = alpha.row("session", &id("s1")).unwrap();
        assert!(!alpha.is_agent(row));
        alpha.apply(Update::Link(Link::Connected), now);
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let glyphs = glyphs();
        let shown = texts(&nav.entries(&[alpha], look(&glyphs), 40));
        assert_eq!(shown[2], "  ❯ claude in bash              ? input");
    }

    #[test]
    fn moving_the_selection_never_activates_a_project() {
        let workspaces = workspaces();
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        let entries = nav.entries(&workspaces, look(&glyphs), 60);
        nav.step(&entries, 1);
        nav.step(&entries, 1);
        assert_eq!(nav.selected, Some(Key::Project("alpha".into(), id("p2"))));
        assert_eq!(nav.active, None);
        nav.enter();
        assert_eq!(nav.active, Some(("alpha".into(), id("p2"))));
    }

    #[test]
    fn a_background_update_keeps_the_selection_and_expands_nothing() {
        let mut workspaces = workspaces();
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        nav.select(Key::Project("beta".into(), id("p9")));
        let before = texts(&nav.entries(&workspaces, look(&glyphs), 30));
        workspaces[0].apply(
            Update::Changes(vec![scryne_protocol::events::RowChange {
                action: scryne_protocol::events::Action::Put,
                kind: "attention".into(),
                id: id("s1"),
                row: Some(attention("s1", "error", true, true)),
            }]),
            Instant::now(),
        );
        let entries = nav.entries(&workspaces, look(&glyphs), 30);
        assert_eq!(entries.len(), 5, "nothing expanded");
        assert_ne!(before, texts(&entries));
        assert_eq!(nav.resolve(&entries), 4);
        assert_eq!(nav.selected, Some(Key::Project("beta".into(), id("p9"))));
    }

    #[test]
    fn a_selected_row_that_goes_away_gives_way_to_its_parent() {
        let mut workspaces = workspaces();
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        nav.reveal(&workspaces[0], &id("s1"));
        let entries = nav.entries(&workspaces, look(&glyphs), 60);
        assert_eq!(nav.resolve(&entries), 2);
        workspaces[0].apply(
            Update::Changes(vec![scryne_protocol::events::RowChange {
                action: scryne_protocol::events::Action::Remove,
                kind: "session".into(),
                id: id("s1"),
                row: None,
            }]),
            Instant::now(),
        );
        let entries = nav.entries(&workspaces, look(&glyphs), 60);
        nav.resolve(&entries);
        assert_eq!(nav.selected, Some(Key::Project("alpha".into(), id("p1"))));
    }

    #[test]
    fn a_stopped_daemon_marks_its_workspace_stale_and_leaves_the_other_alone() {
        let mut workspaces = workspaces();
        let glyphs = glyphs();
        let now = Instant::now();
        let lost = Link::Disconnected { reason: "the connection was lost".into(), retry: Some(Duration::from_secs(4)) };
        workspaces[1].apply(Update::Link(lost), now);
        let nav = Navigator::default();
        let shown = texts(&nav.entries(
            &workspaces,
            Look { glyphs: &glyphs, styles: &Styles::terminal(false), now, focused: false },
            40,
        ));
        assert_eq!(
            &shown[..3],
            ["▣ alpha                         local ●", "▸ ◇ atlas  main ↑1                  ? 1", "▸ ◇ notes"]
        );
        assert_eq!(
            &shown[3..],
            [
                "",
                "▣ beta                    wss ◌ stale ⊘",
                "  the connection was lost · retry in 4 s",
                "▸ ◇ beacon                            ◌"
            ]
        );
    }

    #[test]
    fn a_daemon_of_another_protocol_version_names_both_on_its_band_and_leaves_the_other_alone() {
        let mut workspaces = workspaces();
        let glyphs = glyphs();
        let now = Instant::now();
        let server = scryne_protocol::types::Version { major: 0, minor: 5 };
        let client = scryne_protocol::types::VERSION;
        workspaces[1].apply(Update::Link(Link::Incompatible { client, server }), now);
        let nav = Navigator::default();
        let shown = texts(&nav.entries(
            &workspaces,
            Look { glyphs: &glyphs, styles: &Styles::terminal(false), now, focused: false },
            60,
        ));
        assert!(shown[0].ends_with("local ●"), "{shown:?}");
        assert!(shown[4].starts_with("▣ beta") && shown[4].ends_with("◌ stale ✗"), "{shown:?}");
        let note =
            shown[5..].iter().take_while(|line| line.starts_with("  ")).map(|line| line.trim()).collect::<Vec<_>>();
        assert_eq!(
            note.join(" "),
            "this scry speaks protocol 0.4 and the daemon protocol 0.5: install a scry and scryned that speak the \
             same protocol version"
        );
    }

    /// Spec Settings file 3 and 4: a connected workspace's band shows its
    /// daemon's settings error with line and column, and names the
    /// settings waiting for the next start.
    #[test]
    fn a_band_shows_the_settings_error_and_what_waits_for_a_restart() {
        let mut workspaces = workspaces();
        let now = Instant::now();
        let error = scryne_protocol::methods::SettingsError { message: "expected `=`".into(), line: 3, column: 7 };
        let settings = DaemonSettings {
            error: Some(error),
            pending_restart: vec!["listeners".into(), "limits".into()],
            ..DaemonSettings::default()
        };
        workspaces[0].apply(Update::Settings(Box::new(settings)), now);
        let glyphs = glyphs();
        let shown = texts(&Navigator::default().entries(
            &workspaces,
            Look { glyphs: &glyphs, styles: &Styles::terminal(false), now, focused: false },
            60,
        ));
        let note =
            shown[1..].iter().take_while(|line| line.starts_with("  ")).map(|line| line.trim()).collect::<Vec<_>>();
        assert_eq!(
            note.join(" "),
            "Settings not applied: line 3, column 7: expected `=` · Edit workspace settings… Waiting for scryned's \
             next start: listeners, limits"
        );
        assert_eq!(settings_notes(&DaemonSettings::default()), Vec::<String>::new(), "nothing to say");
    }

    #[test]
    fn rendering_marks_the_selection_and_keeps_the_scroll_anchor() {
        let workspaces = workspaces();
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        nav.select(Key::Project("beta".into(), id("p9")));
        let shown = text(&drawn(&mut nav, &workspaces, &PLAIN, (30, 4)));
        assert_eq!(shown, [" ▸ ◇ notes", "", " ▣ beta                wss ●", "›▸ ◇ beacon"]);
        // Moving up within view keeps the top row.
        nav.select(Key::Workspace("beta".into()));
        let shown = text(&drawn(&mut nav, &workspaces, &PLAIN, (30, 4)));
        assert_eq!(shown, [" ▸ ◇ notes", "", "›▣ beta                wss ●", " ▸ ◇ beacon"]);
    }

    #[test]
    fn scrolling_to_a_line_moves_the_top_and_keeps_the_selection_in_view() {
        let workspaces = workspaces();
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let entries = nav.entries(&workspaces, look(&glyphs), 28);
        let total: usize = entries.iter().map(Entry::height).sum();
        let draw = |nav: &mut Navigator| {
            let mut terminal = Terminal::new(TestBackend::new(30, 4)).unwrap();
            terminal
                .draw(|frame| {
                    nav.render(&entries, frame.area(), frame.buffer_mut(), (&PLAIN, GlyphSet::Unicode), None);
                })
                .unwrap();
            text(terminal.backend().buffer())
        };
        nav.select(entries[0].key.clone());
        draw(&mut nav);
        assert_eq!(nav.extent(&entries, 4), Extent::new(total, 4, 0));
        // To the last page: the top moves and the selection comes along.
        nav.scroll_to(&entries, total - 4, 4);
        let shown = draw(&mut nav);
        assert_eq!(nav.extent(&entries, 4).offset, total - 4, "the view starts where it was scrolled to");
        assert_eq!(shown.iter().filter(|row| row.starts_with('›')).count(), 1, "the selection is shown: {shown:?}");
        assert!(shown.last().is_some_and(|row| row.starts_with(" ▸ ◇ beacon")), "{shown:?}");
    }

    /// A folder's entries as the daemon lists them: name, folder, hidden
    /// and ignored.
    fn list(workspace: &mut Workspace, root: &str, segments: &[&str], entries: &[(&str, bool, bool, bool)]) {
        use scryne_protocol::methods::{EntryKind, FileEntry};
        use scryne_protocol::types::{Location, Name};
        let entries = entries
            .iter()
            .map(|&(name, folder, hidden, ignored)| FileEntry {
                name: Name::utf8(name),
                kind: if folder { EntryKind::Directory } else { EntryKind::File },
                hidden,
                ignored,
                repository_id: None,
                symlink_target: None,
                version: None,
            })
            .collect();
        let folder = Location {
            workspace_id: workspace.workspace_id.clone(),
            root_id: id(root),
            segments: segments.iter().map(|name| Name::utf8(*name)).collect(),
        };
        let outcome = Ok(super::super::fetch::Listed { entries, next: None, total: None });
        workspace.apply(Update::Listed { folder, first: true, outcome }, Instant::now());
    }

    fn changed(path: &str, status: &str) -> ChangedFile {
        ChangedFile { path: path.into(), status: status.into(), staged: false, unstaged: true }
    }

    /// One folder's project shows its entries at the top of Files and its
    /// branch on the project's row; a project of several shows a row for
    /// each, by name (its parent's too when two share one), its branch with
    /// ahead and behind at the right, and lists a folder's entries only
    /// once it is expanded.
    #[test]
    fn one_folder_shows_its_entries_at_the_top_and_several_show_a_row_each_with_its_branch() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        let mut behind = repository("g2", "r2", [0; 4], 0);
        behind.value.insert("behind".into(), json!(2));
        let mut detached = repository("g3", "r3", [0; 4], 0);
        detached.value.insert("head".into(), json!("0123456789abcdef"));
        detached.value.insert("detached".into(), json!(true));
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &["r1"]),
                project("p2", "notes", &["r2", "r3", "r4"]),
                root("r1", "/s/atlas", Some("g1")),
                root("r2", "/s/one/notes", Some("g2")),
                root("r3", "/s/two/notes", Some("g3")),
                root("r4", "/s/plain", None),
                repository("g1", "r1", [0; 4], 1),
                behind,
                detached,
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        list(&mut alpha, "r1", &[], &[("README.md", false, false, false), ("docs", true, false, false)]);
        let mut workspaces = vec![alpha];
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(
            &shown[1..8],
            [
                "▾ ◇ atlas  main ↑1",
                "  + New agent here",
                "  + New shell here",
                "  ▾ FILES                             +",
                "    All │ Changed   ⌕ filter",
                "    ▸ docs",
                "      · README.md"
            ]
        );
        assert_eq!(nav.shown_folders(&workspaces), [("alpha".into(), id("p1"), id("r1"), Vec::new())]);
        // Too narrow for the branch: the name keeps its room.
        assert_eq!(texts(&nav.entries(&workspaces, look(&glyphs), 14))[1], "▾ ◇ atlas");

        nav.activate("alpha", &id("p2"));
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(
            &shown[2..],
            [
                "▾ ◇ notes",
                "  + New agent here",
                "  + New shell here",
                "  ▾ FILES                             +",
                "    All │ Changed   ⌕ filter",
                "    ▸ notes  one                main ↓2",
                "    ▸ notes  two                0123456",
                "    ▸ plain",
                "    + Add folder…",
            ]
        );
        assert!(nav.shown_folders(&workspaces).is_empty(), "nothing listed while collapsed");
        nav.select(Key::Root("alpha".into(), id("p2"), id("r4")));
        assert!(nav.toggle_folder(None));
        assert_eq!(nav.shown_folders(&workspaces), [("alpha".into(), id("p2"), id("r4"), Vec::new())]);
        list(&mut workspaces[0], "r4", &[], &[("todo.md", false, false, false)]);
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(&shown[9..], ["    ▾ plain", "        · todo.md", "    + Add folder…"]);

        // Ahead and behind in ASCII are words.
        let ascii = Glyphs::new(GlyphSet::Ascii, &BTreeMap::new()).0;
        let branch = Branch { head: "main".into(), ahead: 1, behind: 2 };
        assert_eq!(branch_text(&ascii, &branch), "main ahead 1 behind 2");
        assert_eq!(branch_text(&glyphs, &branch), "main ↑1 ↓2");
    }

    /// Folders first and files after, each by name ignoring case; each
    /// changed file's letter in its `git.*` role, a mark on each folder
    /// holding a change, `!` on an ignored file, ignored names in
    /// `git.ignored` and hidden ones in `text.muted`.
    #[test]
    fn status_letters_change_marks_and_hidden_and_ignored_entries_draw_in_their_roles() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &["r1"]),
                root("r1", "/s/atlas", Some("g1")),
                repository("g1", "r1", [1, 1, 1, 0], 0),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let files = vec![
            changed("README.md", "modified"),
            changed("added.rs", "added"),
            changed("c.md", "conflict"),
            changed("gone.md", "deleted"),
            changed("renamed.md", "renamed"),
            changed("src/deep/new.rs", "untracked"),
        ];
        alpha.apply(Update::Repository { id: id("g1"), changes: Some(Changes { files, truncated: false }) }, now);
        list(
            &mut alpha,
            "r1",
            &[],
            &[
                (".env", false, true, false),
                (".github", true, true, false),
                ("README.md", false, false, false),
                ("Zed.md", false, false, false),
                ("added.rs", false, false, false),
                ("c.md", false, false, false),
                ("debug.log", false, false, true),
                ("renamed.md", false, false, false),
                ("src", true, false, false),
                ("target", true, false, true),
            ],
        );
        let workspaces = vec![alpha];
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let tokyo = Styles::new(style::built_in("tokyo-night").unwrap(), true);
        let buffer = drawn(&mut nav, &workspaces, &tokyo, (34, 19));
        assert_eq!(&text(&buffer)[2..4], ["   + New agent here", "   + New shell here"]);
        assert_eq!(
            &text(&buffer)[4..16],
            [
                "   ▾ FILES                     +",
                "     All │ Changed   ⌕ filter",
                "     ▸ .github",
                "     ▸ src                     ±",
                "     ▸ target",
                "       · .env",
                "       · added.rs              A",
                "       · c.md                  U",
                "       · debug.log             !",
                "       · README.md             M",
                "       · renamed.md            R",
                "       · Zed.md",
            ]
        );
        let at = |x: u16, y: u16| buffer.cell((x, y)).unwrap().style().fg;
        assert_eq!(at(31, 7), tokyo.of(Role::GitModified).fg, "a folder holding a change");
        assert_eq!(at(31, 10), tokyo.of(Role::GitAdded).fg);
        assert_eq!(at(31, 11), tokyo.of(Role::GitConflict).fg);
        assert_eq!(at(31, 12), tokyo.of(Role::GitIgnored).fg);
        assert_eq!(at(31, 13), tokyo.of(Role::GitModified).fg);
        assert_eq!(at(31, 14), tokyo.of(Role::GitRenamed).fg);
        assert_eq!(at(9, 12), tokyo.of(Role::GitIgnored).fg, "an ignored file's name");
        assert_eq!(at(7, 8), tokyo.of(Role::GitIgnored).fg, "an ignored folder's name");
        assert_eq!(at(7, 6), tokyo.of(Role::TextMuted).fg, "a hidden folder's name");
        assert_eq!(at(9, 9), tokyo.of(Role::TextMuted).fg, "a hidden file's name");
        assert_eq!(at(9, 15), tokyo.of(Role::Text).fg, "an unchanged file's name");
        // Untracked deep below: each folder above it marked, the file `?`.
        let mut workspaces = workspaces;
        list(&mut workspaces[0], "r1", &["src"], &[("deep", true, false, false)]);
        list(&mut workspaces[0], "r1", &["src", "deep"], &[("new.rs", false, false, false)]);
        for segments in [vec!["src".to_string()], vec!["src".to_string(), "deep".to_string()]] {
            nav.expanded_folders.insert(("alpha".into(), id("p1"), id("r1"), segments));
        }
        let glyphs = glyphs();
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 32));
        let at = |name: &str| shown.iter().find(|row| row.contains(name)).unwrap().clone();
        assert_eq!(at("deep"), "      ▾ deep                  ±");
        assert_eq!(at("new.rs"), "          · new.rs            ?");
    }

    /// Git names an untracked folder (`bulk/`), not the files in it: All
    /// marks the folder `±` and each file in it `?`, an ignored one `!`;
    /// Changed draws it as a folder, expanded, with its files from its
    /// listing, and lists it and its parent to learn what it holds.
    #[test]
    fn an_untracked_folder_is_a_changed_folder_in_all_and_in_changed() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(
            Update::Snapshot(vec![
                project("p1", "atlas", &["r1"]),
                root("r1", "/s/atlas", Some("g1")),
                repository("g1", "r1", [0, 1, 1, 0], 0),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let files = vec![changed("README.md", "modified"), changed("bulk", "untracked")];
        alpha.apply(Update::Repository { id: id("g1"), changes: Some(Changes { files, truncated: false }) }, now);
        list(&mut alpha, "r1", &[], &[("bulk", true, false, false), ("README.md", false, false, false)]);
        list(&mut alpha, "r1", &["bulk"], &[("deep", true, false, false), ("f1.bin", false, false, false)]);
        let mut workspaces = vec![alpha];
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        nav.expanded_folders.insert(("alpha".into(), id("p1"), id("r1"), vec!["bulk".into()]));
        let glyphs = glyphs();
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 32));
        let files = shown.iter().position(|row| row.contains("All │ Changed")).unwrap();
        assert_eq!(
            &shown[files + 1..files + 5],
            [
                "    ▾ bulk                    ±",
                "      ▸ deep                  ±",
                "        · f1.bin              ?",
                "      · README.md             M",
            ]
        );

        nav.choose_filter("alpha", &id("p1"), FilterPart::Changed);
        let folder = |segments: &[&str]| -> (String, Id, Id, Vec<String>) {
            ("alpha".into(), id("p1"), id("r1"), segments.iter().map(|name| (*name).to_string()).collect())
        };
        let wanted = nav.shown_folders(&workspaces);
        for segments in [&[][..], &["bulk"], &["bulk", "deep"]] {
            assert!(wanted.contains(&folder(segments)), "{segments:?} in {wanted:?}");
        }
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 32));
        assert_eq!(
            &shown[files + 1..files + 6],
            [
                "    ▾ bulk                    ±",
                "      ▾ deep                  ±",
                "          Listing…",
                "        · f1.bin              ?",
                "      · README.md             M",
            ]
        );
        list(
            &mut workspaces[0],
            "r1",
            &["bulk", "deep"],
            &[("x.log", false, false, true), ("y.md", false, false, false)],
        );
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 32));
        assert_eq!(
            &shown[files + 1..files + 6],
            [
                "    ▾ bulk                    ±",
                "      ▾ deep                  ±",
                "          · y.md              ?",
                "        · f1.bin              ?",
                "      · README.md             M",
            ],
            "an ignored file is no change"
        );
        assert_eq!(shown.get(files + 6).map(String::as_str), Some("    + Add folder…"));
    }

    /// The filter bar's chosen segment is filled with `border.focused`
    /// while the navigator has the focus; Changed under a project of several
    /// folders shows only those holding a change, expanded, and asks no
    /// listing; a name filter is searched only while its project shows and
    /// is not Changed.
    #[test]
    fn the_filter_bar_marks_its_segment_by_focus_and_changed_shows_folders_holding_changes() {
        let workspaces = mockup();
        let mut nav = Navigator::default();
        nav.activate("archology", &id("p1"));
        nav.choose_filter("archology", &id("p1"), FilterPart::Changed);
        let glyphs = glyphs();
        let tokyo = Styles::new(style::built_in("tokyo-night").unwrap(), true);
        let look = Look { glyphs: &glyphs, styles: &tokyo, now: Instant::now(), focused: true };
        let entries = nav.entries(&workspaces, look, 32);
        let shown = texts(&entries);
        let files = shown.iter().position(|row| row.starts_with("  ▾ FILES")).unwrap();
        assert_eq!(
            &shown[files + 1..files + 6],
            [
                "    All │ Changed   ⌕ filter",
                "    ▾ scryne            main ↑1",
                "        · a.rs                M",
                "        · b.rs                M",
                "        · c.md                M",
            ]
        );
        assert!(!shown.iter().any(|row| row.contains("fresh")), "{shown:?}");
        let bar = &entries[files + 1].lines[0];
        let changed = bar.spans.iter().find(|span| span.content == "Changed").unwrap();
        let focused = tokyo.filled(Role::BorderFocused);
        assert_eq!((changed.style.fg, changed.style.bg), (focused.fg, focused.bg));
        let all = bar.spans.iter().find(|span| span.content == "All").unwrap();
        assert_eq!(all.style.bg, tokyo.of(Role::SurfaceSelected).bg);
        assert!(nav.shown_folders(&workspaces).is_empty(), "a filtered tree is not listed");
        // Its folders stay expanded and All's expansion is left alone.
        nav.select(Key::Root("archology".into(), id("p1"), id("r1")));
        assert!(nav.toggle_folder(None));
        assert!(nav.expanded_folders.is_empty());

        // Names are searched for a shown project that is not Changed.
        nav.change_filter("archology", &id("p1"), |filter| filter.text = " tab ".into());
        assert!(nav.name_searches(&workspaces).is_empty(), "Changed narrows changes by name");
        nav.change_filter("archology", &id("p1"), |filter| filter.changed = false);
        assert_eq!(nav.name_searches(&workspaces), [("archology".into(), id("p1"), "tab".into())]);
        nav.activate("archology", &id("p2"));
        assert!(nav.name_searches(&workspaces).is_empty(), "collapsed");
        assert_eq!(nav.files_filter("archology", &id("p1")).text, " tab ", "kept while collapsed");
        nav.rename_workspace("archology", "home");
        assert_eq!(nav.files_filter("home", &id("p1")).name(), Some("tab"));
        nav.forget_workspace("home");
        assert!(nav.filters.is_empty());
    }

    /// Show hidden files off leaves a project's hidden entries out of All,
    /// and on, the default, draws them.
    #[test]
    fn show_hidden_files_off_leaves_hidden_entries_out() {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(Update::Snapshot(vec![project("p1", "atlas", &["r1"]), root("r1", "/s/atlas", None)]), now);
        alpha.apply(Update::Link(Link::Connected), now);
        list(
            &mut alpha,
            "r1",
            &[],
            &[(".github", true, true, false), (".env", false, true, false), ("README.md", false, false, false)],
        );
        let workspaces = vec![alpha];
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let glyphs = glyphs();
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(&shown[2..4], ["  + New agent here", "  + New shell here"]);
        assert_eq!(&shown[6..], ["    ▸ .github", "      · .env", "      · README.md", "    + Add folder…"]);
        nav.change_filter("alpha", &id("p1"), |filter| filter.hidden = false);
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 40));
        assert_eq!(&shown[6..], ["      · README.md", "    + Add folder…"]);
    }

    /// A folder lists its first 2000 entries, then says how many more the
    /// daemon counts and that Find file reaches them.
    #[test]
    fn a_folder_past_2000_entries_says_how_many_more_find_file_reaches() {
        use scryne_protocol::methods::{EntryKind, FileEntry};
        use scryne_protocol::types::{Location, Name};
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(Update::Snapshot(vec![project("p1", "atlas", &["r1"]), root("r1", "/s/atlas", None)]), now);
        alpha.apply(Update::Link(Link::Connected), now);
        let folder = Location { workspace_id: id("w1"), root_id: id("r1"), segments: Vec::new() };
        let mut total = 0;
        for page in 0..10 {
            let entries: Vec<FileEntry> = (0..200)
                .map(|n| FileEntry {
                    name: Name::utf8(format!("f{:04}.md", page * 200 + n)),
                    kind: EntryKind::File,
                    hidden: false,
                    ignored: false,
                    repository_id: None,
                    symlink_target: None,
                    version: None,
                })
                .collect();
            total += entries.len();
            let outcome = Ok(super::super::fetch::Listed { entries, next: Some(id("c1")), total: Some(2005) });
            alpha.apply(Update::Listed { folder: folder.clone(), first: page == 0, outcome }, now);
        }
        assert_eq!(total, 2000);
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let glyphs = glyphs();
        let shown = texts(&nav.entries(&[alpha], look(&glyphs), 60));
        assert_eq!(shown[shown.len() - 2], "      5 more entries; Find file reaches them");
        assert_eq!(shown.last().map(String::as_str), Some("    + Add folder…"));
        assert_eq!(shown.len(), 2 + 2 + 2 + 2000 + 2);
    }

    #[test]
    fn wrapping_measures_cells() {
        assert_eq!(wrap("the connection was lost", 10), ["the", "connection", "was lost"]);
        assert_eq!(wrap("東京大阪", 4), ["東京", "大阪"]);
        assert_eq!(wrap("", 4), [""]);
    }
}
