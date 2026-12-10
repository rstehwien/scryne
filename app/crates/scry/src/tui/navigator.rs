//! The Projects navigator: a shallow accordion of workspaces, their
//! projects, and each expanded project's Agents and shells, Changes and Files.
//! Files lists each root; a root or folder expanded shows its entries as
//! they were last listed ([`super::browse`]), folders first.
//!
//! Several workspaces may be expanded at once. In Focus mode, on by
//! default, only the active project is expanded; activating another
//! collapses it, across workspaces. Moving the selection never activates a
//! project, and nothing a daemon sends expands, collapses or reselects
//! anything. The selection and the scroll anchor are kept by identity, so a
//! summary that wraps onto more rows keeps both.

use std::collections::BTreeSet;
use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use scryne_protocol::types::{Id, Row};
use serde_json::Value;

use super::glyphs::{Glyph, Glyphs};
use super::icons;
use super::model::{Link, Workspace, field};
use super::scrollbar::Extent;
use super::style::{Role, Styles};
use super::summary::{self, Need, Token, need};

/// A section of an expanded project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Sessions,
    Changes,
    Files,
}

impl Section {
    pub const ALL: [Self; 3] = [Self::Sessions, Self::Changes, Self::Files];

    /// The section a saved label names; "Sessions" is its earlier name.
    pub fn parse(label: &str) -> Option<Self> {
        if label == "Sessions" {
            return Some(Self::Sessions);
        }
        Self::ALL.into_iter().find(|section| section.label() == label)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sessions => "Agents and shells",
            Self::Changes => "Changes",
            Self::Files => "Files",
        }
    }
}

/// A navigator row's identity: workspace name, then project and item IDs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    /// The empty state, with no workspaces.
    Empty,
    Workspace(String),
    /// A note in place of a workspace's projects or a section's items.
    Note(String, Option<Id>, String),
    Project(String, Id),
    Section(String, Id, Section),
    Session(String, Id, Id),
    Repository(String, Id, Id),
    Change(String, Id, Id, String),
    Root(String, Id, Id),
    /// A folder under a root: workspace, project, root and the names below it.
    Folder(String, Id, Id, Vec<String>),
    /// A file under a root, named the same way.
    File(String, Id, Id, Vec<String>),
    /// The note under a root or folder: listing, empty, failed or capped.
    Listing(String, Id, Id, Vec<String>),
}

impl Key {
    /// The row this one sits under.
    pub fn parent(&self) -> Option<Key> {
        match self {
            Self::Empty | Self::Workspace(_) => None,
            Self::Project(workspace, _) | Self::Note(workspace, None, _) => Some(Self::Workspace(workspace.clone())),
            Self::Note(workspace, Some(project), _) | Self::Section(workspace, project, _) => {
                Some(Self::Project(workspace.clone(), project.clone()))
            }
            Self::Session(workspace, project, _) => {
                Some(Self::Section(workspace.clone(), project.clone(), Section::Sessions))
            }
            Self::Repository(workspace, project, _) => {
                Some(Self::Section(workspace.clone(), project.clone(), Section::Changes))
            }
            Self::Change(workspace, project, repository, _) => {
                Some(Self::Repository(workspace.clone(), project.clone(), repository.clone()))
            }
            Self::Root(workspace, project, _) => {
                Some(Self::Section(workspace.clone(), project.clone(), Section::Files))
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

    /// The workspace this row belongs to.
    pub fn workspace(&self) -> Option<&str> {
        match self {
            Self::Empty => None,
            Self::Workspace(workspace)
            | Self::Note(workspace, ..)
            | Self::Project(workspace, _)
            | Self::Section(workspace, ..)
            | Self::Session(workspace, ..)
            | Self::Repository(workspace, ..)
            | Self::Change(workspace, ..)
            | Self::Root(workspace, ..)
            | Self::Folder(workspace, ..)
            | Self::File(workspace, ..)
            | Self::Listing(workspace, ..) => Some(workspace),
        }
    }
}

/// Where listed entries are: the workspace, the project showing them and
/// the root they are under.
#[derive(Clone, Copy)]
struct Under<'a> {
    workspace: &'a Workspace,
    project: &'a Id,
    root: &'a Id,
}

/// One selectable row, which may take several screen lines.
#[derive(Clone, Debug)]
pub struct Entry {
    pub key: Key,
    pub lines: Vec<Line<'static>>,
}

/// How the navigator draws: the glyphs, styles and the time.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub glyphs: &'a Glyphs,
    pub styles: &'a Styles,
    pub now: Instant,
}

/// Disclosure, Focus mode, the active project and the selection.
#[derive(Clone, Debug)]
pub struct Navigator {
    pub focus_mode: bool,
    /// The active project: workspace name and project ID.
    pub active: Option<(String, Id)>,
    pub collapsed_workspaces: BTreeSet<String>,
    /// Projects expanded while Focus mode is off.
    pub expanded_projects: BTreeSet<(String, Id)>,
    pub collapsed_sections: BTreeSet<(String, Id, Section)>,
    /// Roots (no names) and folders shown expanded: workspace, project,
    /// root and the names below it.
    pub expanded_folders: BTreeSet<(String, Id, Id, Vec<String>)>,
    pub selected: Option<Key>,
    /// Where the selection was, for when its row goes away.
    selected_index: usize,
    /// The row drawn at the top.
    top: Option<Key>,
}

impl Default for Navigator {
    fn default() -> Self {
        Self {
            focus_mode: true,
            active: None,
            collapsed_workspaces: BTreeSet::new(),
            expanded_projects: BTreeSet::new(),
            collapsed_sections: BTreeSet::new(),
            expanded_folders: BTreeSet::new(),
            selected: None,
            selected_index: 0,
            top: None,
        }
    }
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

fn indent(depth: usize) -> String {
    "  ".repeat(depth)
}

fn marker(expanded: bool) -> &'static str {
    if expanded { "▾" } else { "▸" }
}

/// A root or folder's disclosure marker, then its glyph (`folder-open`
/// when expanded) unless the glyph is itself a triangle, `>` or `v`, as in
/// the Unicode and ASCII sets.
fn folder_mark(glyphs: &Glyphs, expanded: bool) -> String {
    let glyph = glyphs.get(if expanded { Glyph::FolderOpen } else { Glyph::Folder });
    if matches!(glyph, "▸" | "▾" | ">" | "v") {
        format!("{} ", marker(expanded))
    } else {
        format!("{} {glyph} ", marker(expanded))
    }
}

/// A token with no count: the glyph alone, or a word.
fn word(glyph: Glyph, wide: &str, short: &str) -> Token {
    Token { glyph, wide: wide.to_string(), short: short.to_string(), count: String::new() }
}

impl Navigator {
    /// Whether a project shows its sections.
    pub fn is_expanded(&self, workspace: &str, project: &Id) -> bool {
        let key = (workspace.to_string(), project.clone());
        if self.focus_mode { self.active.as_ref() == Some(&key) } else { self.expanded_projects.contains(&key) }
    }

    pub fn is_active(&self, workspace: &str, project: &Id) -> bool {
        self.active.as_ref().is_some_and(|(w, p)| w == workspace && p == project)
    }

    /// Whether a root (no names) or folder shows its entries.
    pub fn folder_expanded(&self, workspace: &str, project: &Id, root: &Id, segments: &[String]) -> bool {
        self.expanded_folders.contains(&(workspace.to_string(), project.clone(), root.clone(), segments.to_vec()))
    }

    /// Whether a root or folder's entries are on the navigator now: its
    /// workspace, project, Files section and every folder above it expanded.
    pub fn folder_shown(&self, workspace: &str, project: &Id, root: &Id, segments: &[String]) -> bool {
        !self.collapsed_workspaces.contains(workspace)
            && self.is_expanded(workspace, project)
            && !self.collapsed_sections.contains(&(workspace.to_string(), project.clone(), Section::Files))
            && (0..=segments.len()).all(|depth| self.folder_expanded(workspace, project, root, &segments[..depth]))
    }

    /// Expands, collapses (`Some`) or toggles the selected root or folder;
    /// true when it is now expanded.
    pub fn toggle_folder(&mut self, expand: Option<bool>) -> bool {
        let Some((workspace, project, root, segments)) = self.selected.as_ref().and_then(Key::folder) else {
            return false;
        };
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
        self.active = Some((workspace.to_string(), project.clone()));
        self.collapsed_workspaces.remove(workspace);
        if !self.focus_mode {
            self.expanded_projects.insert((workspace.to_string(), project.clone()));
        }
    }

    /// Focus mode on: only the active project stays expanded. Off: the
    /// active project stays expanded and others may join it.
    pub fn toggle_focus_mode(&mut self) {
        self.focus_mode = !self.focus_mode;
        self.expanded_projects.clear();
        if !self.focus_mode
            && let Some(active) = &self.active
        {
            self.expanded_projects.insert(active.clone());
        }
    }

    /// Every row, top to bottom, laid out for `width` cells.
    pub fn entries(&self, workspaces: &[Workspace], look: Look<'_>, width: usize) -> Vec<Entry> {
        if workspaces.is_empty() {
            let mut lines = vec![Line::from("No workspaces.")];
            for row in wrap("Add one with `scry login`, then start `scry tui` again.", width) {
                lines.push(Line::styled(row, look.styles.of(Role::TextMuted)));
            }
            return vec![Entry { key: Key::Empty, lines }];
        }
        let mut entries = Vec::new();
        for workspace in workspaces {
            self.workspace_entries(workspace, look, width, &mut entries);
        }
        entries
    }

    fn workspace_entries(&self, workspace: &Workspace, look: Look<'_>, width: usize, entries: &mut Vec<Entry>) {
        let name = &workspace.name;
        let expanded = !self.collapsed_workspaces.contains(name);
        let glyphs = look.glyphs;
        let mut title = Line::from(vec![
            Span::raw(format!("{} ", marker(expanded))),
            Span::styled(name.clone(), look.styles.of(Role::Title)),
        ]);
        let mut notes = Vec::new();
        match &workspace.link {
            Link::Connected => {}
            Link::Connecting => title.spans.push(Span::styled("  Connecting…", look.styles.of(Role::TextMuted))),
            Link::Refused(reason) => {
                title.spans.push(Span::raw("  "));
                title.spans.push(Span::styled(
                    format!("{} Refused", glyphs.get(Glyph::Error)),
                    look.styles.of(summary::role(Glyph::Error)),
                ));
                notes.push(reason.clone());
            }
            Link::Disconnected { reason, .. } => {
                title.spans.push(Span::raw("  "));
                let text = format!("{} Disconnected", glyphs.get(Glyph::Disconnected));
                title.spans.push(Span::styled(text, look.styles.of(summary::role(Glyph::Disconnected))));
                let retry = workspace.retry_at.map(|at| at.saturating_duration_since(look.now).as_secs());
                notes.push(match retry {
                    Some(seconds) => format!("{reason} · retry in {} s", seconds.max(1)),
                    None => reason.clone(),
                });
            }
        }
        let tokens = if !expanded || !workspace.live() {
            summary::tokens(&summary::for_workspace(workspace))
        } else {
            Vec::new()
        };
        let mut lines = summary::layout(title, &tokens, glyphs, width, look.styles);
        for note in notes {
            lines.extend(
                wrap(&note, width.saturating_sub(2))
                    .into_iter()
                    .map(|row| Line::styled(format!("  {row}"), look.styles.of(Role::TextMuted))),
            );
        }
        entries.push(Entry { key: Key::Workspace(name.clone()), lines });
        if !expanded {
            return;
        }
        let projects = workspace.projects();
        if projects.is_empty() {
            let text = if workspace.known() { "No projects" } else { "Projects not yet known" };
            let lines = vec![Line::styled(format!("{}{text}", indent(1)), look.styles.of(Role::TextMuted))];
            entries.push(Entry { key: Key::Note(name.clone(), None, text.into()), lines });
        }
        for project in projects {
            self.project_entries(workspace, project, look, width, entries);
        }
    }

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
        let mut style = look.styles.of(Role::Text);
        if self.is_active(name, id) {
            style = look.styles.of(Role::Title).add_modifier(Modifier::UNDERLINED);
        }
        let title = Line::from(vec![
            Span::raw(format!("{}{} ", indent(1), marker(expanded))),
            Span::styled(workspace.project_name(id), style),
        ]);
        let tokens = summary::tokens(&summary::for_project(workspace, id));
        let lines = summary::layout(title, &tokens, look.glyphs, width, look.styles);
        entries.push(Entry { key: Key::Project(name.clone(), id.clone()), lines });
        if !expanded {
            return;
        }
        for section in Section::ALL {
            self.section_entries(workspace, id, section, look, width, entries);
        }
    }

    fn section_entries(
        &self,
        workspace: &Workspace,
        project: &Id,
        section: Section,
        look: Look<'_>,
        width: usize,
        entries: &mut Vec<Entry>,
    ) {
        let name = &workspace.name;
        let glyphs = look.glyphs;
        let expanded = !self.collapsed_sections.contains(&(name.clone(), project.clone(), section));
        let title = Line::from(format!("{}{} {}", indent(2), marker(expanded), section.label()));
        let summary = summary::for_project(workspace, project);
        let tokens = match section {
            Section::Sessions if summary.running > 0 => {
                let n = summary.running;
                vec![Token {
                    glyph: Glyph::Running,
                    wide: format!("{n} running"),
                    short: format!("{n} run"),
                    count: n.to_string(),
                }]
            }
            Section::Changes => summary::tokens(&summary::Summary {
                changed: summary.changed,
                review: summary.review,
                stale: summary.stale,
                ..summary::Summary::default()
            }),
            _ => Vec::new(),
        };
        let lines = summary::layout(title, &tokens, glyphs, width, look.styles);
        entries.push(Entry { key: Key::Section(name.clone(), project.clone(), section), lines });
        if !expanded {
            return;
        }
        let before = entries.len();
        match section {
            Section::Sessions => {
                for session in workspace.sessions_of(Some(project)) {
                    let lines = session_lines(workspace, session, look, width);
                    entries.push(Entry { key: Key::Session(name.clone(), project.clone(), session.id.clone()), lines });
                }
            }
            Section::Changes => {
                for repository in workspace.repositories_of(project) {
                    repository_entries(workspace, project, &repository, look, width, entries);
                }
            }
            Section::Files => {
                for root in workspace.roots_of(project) {
                    let path = field(root, "displayPath").unwrap_or_default();
                    let expanded = self.folder_expanded(name, project, &root.id, &[]);
                    // A path too long keeps its end.
                    let lead = format!("{}{}", indent(3), folder_mark(glyphs, expanded));
                    let path = super::chrome::fit_path(path, width.saturating_sub(super::glyphs::width(&lead)));
                    let title = Line::from(format!("{lead}{path}"));
                    let tokens = if root.value.get("exists").and_then(Value::as_bool) == Some(false) {
                        vec![word(Glyph::Stale, "missing", "missing")]
                    } else {
                        Vec::new()
                    };
                    let lines = summary::layout(title, &tokens, glyphs, width, look.styles);
                    entries.push(Entry { key: Key::Root(name.clone(), project.clone(), root.id.clone()), lines });
                    if expanded {
                        let under = Under { workspace, project, root: &root.id };
                        self.folder_entries(under, &[], 4, look, entries);
                    }
                }
            }
        }
        if entries.len() == before {
            let text = match section {
                Section::Sessions => "No agents or shells",
                Section::Changes => "No repositories",
                Section::Files => "No folders",
            };
            let lines = vec![Line::styled(format!("{}{text}", indent(3)), look.styles.of(Role::TextMuted))];
            entries.push(Entry { key: Key::Note(name.clone(), Some(project.clone()), text.into()), lines });
        }
    }

    /// A listed root or folder's entries at `depth`, folders first, each
    /// expanded folder's entries under it, then at most one note.
    fn folder_entries(
        &self,
        under: Under<'_>,
        segments: &[String],
        depth: usize,
        look: Look<'_>,
        entries: &mut Vec<Entry>,
    ) {
        let Under { workspace, project, root } = under;
        let name = &workspace.name;
        let glyphs = look.glyphs;
        let listing = workspace.listings.get(&(root.clone(), segments.to_vec())).filter(|listing| listing.listed);
        let mut shown = 0;
        for entry in listing.map(|listing| listing.entries.as_slice()).unwrap_or_default() {
            let mut child = segments.to_vec();
            child.push(entry.name.clone());
            shown += 1;
            if entry.folder {
                let expanded = self.folder_expanded(name, project, root, &child);
                let title = format!("{}{}{}", indent(depth), folder_mark(glyphs, expanded), entry.name);
                let key = Key::Folder(name.clone(), project.clone(), root.clone(), child.clone());
                entries.push(Entry { key, lines: vec![Line::from(title)] });
                if expanded {
                    self.folder_entries(under, &child, depth + 1, look, entries);
                }
            } else {
                let link = if entry.link { " →" } else { "" };
                let title = format!("{}  {} {}{link}", indent(depth), icons::file(glyphs, &entry.name), entry.name);
                let key = Key::File(name.clone(), project.clone(), root.clone(), child);
                entries.push(Entry { key, lines: vec![Line::from(title)] });
            }
        }
        let note = match listing {
            None if workspace.live() => Some("Listing…".to_string()),
            None => Some("Not listed: the workspace is not connected".into()),
            Some(listing) => {
                let mut parts = Vec::new();
                if let Some(error) = &listing.error {
                    parts.push(format!("Could not be listed: {error}"));
                } else if listing.loading || (listing.stale && workspace.live() && shown == 0) {
                    parts.push(if shown == 0 { "Listing…".into() } else { "Listing more…".into() });
                } else if listing.capped() {
                    parts.push(format!("The first {shown} entries; Find file reaches the rest"));
                } else if shown == 0 && listing.unnamed == 0 {
                    parts.push("Empty folder".into());
                }
                if listing.unnamed > 0 {
                    parts.push(format!("{} with names that are not UTF-8, not shown", listing.unnamed));
                }
                (!parts.is_empty()).then(|| parts.join(" · "))
            }
        };
        if let Some(text) = note {
            let key = Key::Listing(name.clone(), project.clone(), root.clone(), segments.to_vec());
            entries.push(Entry {
                key,
                lines: vec![Line::styled(format!("{}  {text}", indent(depth)), look.styles.of(Role::TextMuted))],
            });
        }
    }

    /// The row selected now, fixing up a selection whose row went away:
    /// the row that took its place, or the last one.
    pub fn resolve(&mut self, entries: &[Entry]) -> usize {
        if entries.is_empty() {
            return 0;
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
            self.selected = Some(entry.key.clone());
            self.selected_index = next;
        }
    }

    pub fn select(&mut self, key: Key) {
        self.selected = Some(key);
    }

    /// Right: expand, or activate a project.
    pub fn expand(&mut self) {
        match self.selected.clone() {
            Some(Key::Workspace(name)) => {
                self.collapsed_workspaces.remove(&name);
            }
            Some(Key::Project(name, project)) => self.activate(&name, &project),
            Some(Key::Section(name, project, section)) => {
                self.collapsed_sections.remove(&(name, project, section));
            }
            Some(Key::Root(..) | Key::Folder(..)) => {
                self.toggle_folder(Some(true));
            }
            _ => {}
        }
    }

    /// Left: collapse an expanded workspace or section, else go to the parent.
    pub fn collapse(&mut self) {
        match self.selected.clone() {
            Some(Key::Workspace(name)) => {
                self.collapsed_workspaces.insert(name);
            }
            Some(Key::Section(name, project, section))
                if !self.collapsed_sections.contains(&(name.clone(), project.clone(), section)) =>
            {
                self.collapsed_sections.insert((name, project, section));
            }
            Some(Key::Project(name, project)) if !self.focus_mode && self.is_expanded(&name, &project) => {
                self.expanded_projects.remove(&(name, project));
            }
            Some(key @ (Key::Root(..) | Key::Folder(..)))
                if key.folder().is_some_and(|(w, p, r, s)| self.folder_expanded(w, p, r, s)) =>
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

    /// Enter: toggle a workspace or section, activate a project.
    pub fn enter(&mut self) {
        match self.selected.clone() {
            Some(Key::Workspace(name)) => {
                if !self.collapsed_workspaces.remove(&name) {
                    self.collapsed_workspaces.insert(name);
                }
            }
            Some(Key::Section(name, project, section)) => {
                let key = (name, project, section);
                if !self.collapsed_sections.remove(&key) {
                    self.collapsed_sections.insert(key);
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

    /// Reveals a session: activates its project, expands its workspace and
    /// Sessions section, and selects it.
    pub fn reveal(&mut self, workspace: &Workspace, session: &Id) {
        let Some(project) = workspace.project_of(session) else {
            self.collapsed_workspaces.remove(&workspace.name);
            self.selected = Some(Key::Workspace(workspace.name.clone()));
            return;
        };
        self.activate(&workspace.name, &project);
        self.collapsed_sections.remove(&(workspace.name.clone(), project.clone(), Section::Sessions));
        self.selected = Some(Key::Session(workspace.name.clone(), project, session.clone()));
    }

    /// The lines all entries take, `height` of them shown, from the first
    /// line of the entry last drawn at the top.
    pub fn extent(&self, entries: &[Entry], height: usize) -> Extent {
        let total = entries.iter().map(|entry| entry.lines.len()).sum();
        let first = self.top.as_ref().and_then(|key| entries.iter().position(|entry| &entry.key == key)).unwrap_or(0);
        let offset = entries.iter().take(first).map(|entry| entry.lines.len()).sum();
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
            if line < start + entry.lines.len() {
                first = index;
                break;
            }
            start += entry.lines.len();
        }
        // The last entry shown whole below it: at least the first.
        let mut last = first;
        let mut used = entries[first].lines.len();
        while let Some(next) = entries.get(last + 1) {
            if used + next.lines.len() > height {
                break;
            }
            used += next.lines.len();
            last += 1;
        }
        let selected = self.resolve(entries);
        let kept = selected.clamp(first, last);
        self.selected = Some(entries[kept].key.clone());
        self.selected_index = kept;
        self.top = Some(entries[first].key.clone());
    }

    /// Draws the rows into `area`, each cut to end in `…` when it does not
    /// fit, the selected one marked by a caret and
    /// on `surface.selected`, focused or not, keeping the scroll anchor;
    /// the entry with a line on row `hover` on `surface.hover` unless it is
    /// the selected one. Returns each drawn line's row and the entry it
    /// belongs to.
    pub fn render(
        &mut self,
        entries: &[Entry],
        area: Rect,
        buf: &mut Buffer,
        styles: &Styles,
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
                *line += entry.lines.len();
                Some(start)
            })
            .collect();
        let anchor = self.top.as_ref().and_then(|key| entries.iter().position(|entry| &entry.key == key)).unwrap_or(0);
        let mut first = anchor;
        if selected < first {
            first = selected;
        }
        let selected_end = starts[selected] + entries[selected].lines.len();
        while first < selected && selected_end - starts[first] > height {
            first += 1;
        }
        self.top = Some(entries[first].key.clone());
        let mut y = area.y;
        let bottom = area.y + area.height;
        // Each drawn line's row and its entry's index.
        let mut drawn = Vec::new();
        'entries: for (index, entry) in entries.iter().enumerate().skip(first) {
            for (n, line) in entry.lines.iter().enumerate() {
                if y >= bottom {
                    break 'entries;
                }
                rows.push((y, entry.key.clone()));
                drawn.push((y, index));
                let caret = if index == selected && n == 0 { "›" } else { " " };
                buf.set_string(area.x, y, caret, styles.of(Role::TextAccent));
                let row = Rect { x: area.x + 1, y, width: area.width.saturating_sub(1), height: 1 };
                // A row too long ends in `…`; hovering names it whole.
                buf.set_line(row.x, row.y, &super::chrome::fit_end(line, usize::from(row.width)), row.width);
                if index == selected {
                    buf.set_style(row, styles.of(Role::SurfaceSelected));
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

/// A session's row: its kind glyph and label, then its status.
fn session_lines(workspace: &Workspace, session: &Row, look: Look<'_>, width: usize) -> Vec<Line<'static>> {
    let glyphs = look.glyphs;
    let kind = if workspace.is_agent(session) { Glyph::Agent } else { Glyph::Shell };
    let icon = workspace.profile_icon(session).and_then(Glyph::by_name).unwrap_or(kind);
    let title = Line::from(format!("{}{} {}", indent(3), glyphs.get(icon), workspace.session_label(session)));
    let attention = workspace.attention(&session.id);
    let mut tokens = Vec::new();
    match attention.and_then(need) {
        Some(Need::Input) => tokens.push(word(Glyph::Input, "needs input", "input")),
        Some(Need::Error) => tokens.push(word(Glyph::Error, "error", "error")),
        Some(Need::FinishedUnread) => tokens.push(word(Glyph::Finished, "finished, unread", "done*")),
        Some(Need::FinishedRead) => tokens.push(word(Glyph::FinishedRead, "finished", "done")),
        None => {}
    }
    match field(session, "state") {
        Some("running") if tokens.is_empty() => tokens.push(word(Glyph::Running, "running", "run")),
        Some(state @ ("exited" | "lost")) if tokens.is_empty() => tokens.push(word(Glyph::FinishedRead, state, state)),
        _ => {}
    }
    if !workspace.live() {
        tokens.push(word(Glyph::Stale, "stale", "stale"));
    }
    summary::layout(title, &tokens, glyphs, width, look.styles)
}

fn repository_entries(
    workspace: &Workspace,
    project: &Id,
    repository: &Id,
    look: Look<'_>,
    width: usize,
    entries: &mut Vec<Entry>,
) {
    let glyphs = look.glyphs;
    let name = &workspace.name;
    let row = workspace.row("repository", repository);
    let number = |key: &str| row.and_then(|row| row.value.get(key)).and_then(Value::as_u64).unwrap_or(0);
    let head = row.and_then(|row| field(row, "head")).unwrap_or("(no branch)");
    let root = row
        .and_then(|row| field(row, "rootId"))
        .and_then(|root| Id::new(root).ok())
        .and_then(|root| workspace.row("root", &root).and_then(|root| field(root, "displayPath")).map(str::to_string))
        .unwrap_or_default();
    let base = root.rsplit(['/', '\\']).next().unwrap_or_default().to_string();
    let title = Line::from(format!("{}{base} on {head}", indent(3)));
    let mut tokens = Vec::new();
    let (ahead, behind) = (number("ahead"), number("behind"));
    if ahead > 0 {
        tokens.push(Token {
            glyph: Glyph::Ahead,
            wide: format!("{ahead} ahead"),
            short: format!("{ahead} ahead"),
            count: ahead.to_string(),
        });
    }
    if behind > 0 {
        tokens.push(Token {
            glyph: Glyph::Behind,
            wide: format!("{behind} behind"),
            short: format!("{behind} behind"),
            count: behind.to_string(),
        });
    }
    let changes = workspace.changes(repository);
    if changes.is_none() || !workspace.live() {
        tokens.push(word(Glyph::Stale, "stale", "stale"));
    }
    let lines = summary::layout(title, &tokens, glyphs, width, look.styles);
    entries.push(Entry { key: Key::Repository(name.clone(), project.clone(), repository.clone()), lines });
    for file in changes.map(|changes| changes.files).unwrap_or_default() {
        let state = match (file.staged, file.unstaged) {
            (true, true) => format!("{} · staged, unstaged", file.status),
            (true, false) => format!("{} · staged", file.status),
            (false, true) => format!("{} · unstaged", file.status),
            (false, false) => file.status.clone(),
        };
        let title = Line::from(vec![
            Span::raw(format!("{}{} {}", indent(4), icons::file(glyphs, &file.path), file.path)),
            Span::styled(format!("  {state}"), look.styles.of(Role::TextMuted)),
        ]);
        let width_used = title.width();
        let mut lines = vec![title];
        if width_used > width {
            // Without its state; a path still too long keeps its end.
            let lead = format!("{}{} ", indent(4), icons::file(glyphs, &file.path));
            let path = super::chrome::fit_path(&file.path, width.saturating_sub(super::glyphs::width(&lead)));
            lines = vec![Line::from(format!("{lead}{path}"))];
        }
        entries.push(Entry { key: Key::Change(name.clone(), project.clone(), repository.clone(), file.path), lines });
    }
}

/// The text of every line of `entries`, for tests.
pub fn texts(entries: &[Entry]) -> Vec<String> {
    entries.iter().flat_map(|entry| entry.lines.iter().map(summary::plain)).collect()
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

    use super::super::app::text;
    use super::super::glyphs::GlyphSet;
    use super::super::model::Update;
    use super::super::model::fixtures::*;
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
                session("s1", Some("p1"), "running", "fixture agent"),
                attention("s1", "needsInput", true, true),
            ]),
            now,
        );
        alpha.apply(Update::Link(Link::Connected), now);
        let mut beta = Workspace::new("beta", id("w2"), false);
        beta.apply(Update::Snapshot(vec![project("p9", "beacon", &[])]), now);
        beta.apply(Update::Link(Link::Connected), now);
        vec![alpha, beta]
    }

    fn glyphs() -> Glyphs {
        Glyphs::new(GlyphSet::Unicode, &BTreeMap::new()).0
    }

    static PLAIN: std::sync::LazyLock<Styles> = std::sync::LazyLock::new(|| Styles::terminal(false));

    fn look(glyphs: &Glyphs) -> Look<'_> {
        Look { glyphs, styles: &PLAIN, now: Instant::now() }
    }

    #[test]
    fn focus_mode_expands_only_the_active_project_across_workspaces() {
        let workspaces = workspaces();
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        assert!(nav.focus_mode, "Focus mode starts enabled");
        assert_eq!(
            texts(&nav.entries(&workspaces, look(&glyphs), 60)),
            ["▾ alpha", "  ▸ atlas   1 needs input · 1 to review", "  ▸ notes", "▾ beta", "  ▸ beacon"]
        );
        nav.activate("alpha", &id("p1"));
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 60));
        assert_eq!(
            shown,
            [
                "▾ alpha",
                "  ▾ atlas   1 needs input · 1 to review",
                "    ▾ Agents and shells   1 running",
                "      ◆ fixture agent   needs input",
                "    ▾ Changes   1 to review",
                "      atlas on main   1 ahead",
                "    ▾ Files",
                "      ▸ /s/atlas",
                "  ▸ notes",
                "▾ beta",
                "  ▸ beacon",
            ]
        );
        nav.activate("beta", &id("p9"));
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 60));
        assert!(shown.contains(&"  ▸ atlas   1 needs input · 1 to review".to_string()), "{shown:?}");
        assert!(shown.contains(&"  ▾ beacon".to_string()));
        nav.toggle_focus_mode();
        nav.activate("alpha", &id("p2"));
        let shown = texts(&nav.entries(&workspaces, look(&glyphs), 60));
        assert!(shown.contains(&"  ▾ beacon".to_string()) && shown.contains(&"  ▾ notes".to_string()), "{shown:?}");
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
        assert_eq!(nav.resolve(&entries), 3);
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
        assert_eq!(nav.selected, Some(Key::Section("alpha".into(), id("p1"), Section::Sessions)));
    }

    #[test]
    fn a_stopped_daemon_marks_its_workspace_stale_and_leaves_the_other_alone() {
        let mut workspaces = workspaces();
        let glyphs = glyphs();
        let now = Instant::now();
        let lost = Link::Disconnected { reason: "the connection was lost".into(), retry: Some(Duration::from_secs(4)) };
        workspaces[1].apply(Update::Link(lost), now);
        let nav = Navigator::default();
        let shown =
            texts(&nav.entries(&workspaces, Look { glyphs: &glyphs, styles: &Styles::terminal(false), now }, 60));
        assert_eq!(&shown[..3], ["▾ alpha", "  ▸ atlas   1 needs input · 1 to review", "  ▸ notes"]);
        assert_eq!(
            &shown[3..],
            ["▾ beta  ⊘ Disconnected   stale", "  the connection was lost · retry in 4 s", "  ▸ beacon   stale"]
        );
    }

    #[test]
    fn rendering_marks_the_selection_and_keeps_the_scroll_anchor() {
        let workspaces = workspaces();
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        nav.select(Key::Project("beta".into(), id("p9")));
        let mut terminal = Terminal::new(TestBackend::new(30, 4)).unwrap();
        let entries = nav.entries(&workspaces, look(&glyphs), 29);
        terminal
            .draw(|frame| {
                nav.render(&entries, frame.area(), frame.buffer_mut(), &PLAIN, None);
            })
            .unwrap();
        assert_eq!(text(terminal.backend().buffer()), ["       ▸ /s/atlas", "   ▸ notes", " ▾ beta", "›  ▸ beacon"]);
        // Moving up within view keeps the top row.
        nav.select(Key::Workspace("beta".into()));
        terminal
            .draw(|frame| {
                nav.render(&entries, frame.area(), frame.buffer_mut(), &PLAIN, None);
            })
            .unwrap();
        assert_eq!(text(terminal.backend().buffer()), ["       ▸ /s/atlas", "   ▸ notes", "›▾ beta", "   ▸ beacon"]);
    }

    #[test]
    fn scrolling_to_a_line_moves_the_top_and_keeps_the_selection_in_view() {
        let workspaces = workspaces();
        let glyphs = glyphs();
        let mut nav = Navigator::default();
        nav.activate("alpha", &id("p1"));
        let entries = nav.entries(&workspaces, look(&glyphs), 29);
        let total: usize = entries.iter().map(|entry| entry.lines.len()).sum();
        let draw = |nav: &mut Navigator| {
            let mut terminal = Terminal::new(TestBackend::new(30, 4)).unwrap();
            terminal
                .draw(|frame| {
                    nav.render(&entries, frame.area(), frame.buffer_mut(), &PLAIN, None);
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
        assert!(shown[0].starts_with('›'), "moved to the first row shown: {shown:?}");
        assert_eq!(shown.last().map(String::as_str), Some("   ▸ beacon"));
    }

    #[test]
    fn wrapping_measures_cells() {
        assert_eq!(wrap("the connection was lost", 10), ["the", "connection", "was lost"]);
        assert_eq!(wrap("東京大阪", 4), ["東京", "大阪"]);
        assert_eq!(wrap("", 4), [""]);
    }
}
