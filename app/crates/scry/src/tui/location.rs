//! Scry's own location browser: it steps through a connected workspace,
//! one of its projects, then a folder in that project's Files tree, and
//! chooses that folder. Move to… and Copy to… use it, and it is the one
//! component a later Save as reuses: it knows nothing of what the folder
//! is chosen for beyond the verb its "here" row shows.
//!
//! It holds only where it stands. Its rows come from the workspaces' rows
//! and the folder listings the navigator's Files tree uses, which the
//! model asks for while the browser shows a folder ([`Browser::listing`]).
//! Nothing here does I/O.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use scryne_protocol::types::Id;

use super::browse::host_path;
use super::chrome::{Pointer, fit_end_text};
use super::glyphs::GlyphSet;
use super::menus::mark_row;
use super::model::{Workspace, field};
use super::scrollbar::{Bar, Extent};
use super::style::{Role, Styles};

/// Where the browser stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Level {
    Workspaces,
    Projects {
        workspace: String,
    },
    /// A project's Files tree: its roots, or a folder under one of them.
    Files {
        workspace: String,
        project: Id,
        at: Option<(Id, Vec<String>)>,
    },
}

/// One row the browser shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// Up one level.
    Up(String),
    /// Choose the folder shown: the verb's row, with its path.
    Here(String),
    Workspace {
        name: String,
        live: bool,
    },
    Project {
        id: Id,
        name: String,
    },
    Root {
        id: Id,
        path: String,
    },
    Folder(String),
    /// Not a choice: the listing's state, or why there is nothing.
    Note(String),
}

/// A folder chosen: a workspace, a project, and a folder under one of its
/// roots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub workspace: String,
    pub project: Id,
    pub root: Id,
    pub segments: Vec<String>,
}

/// What a key or click in the browser did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Stay,
    Chosen(Chosen),
    /// Nothing changed, for this reason.
    Refused(String),
}

/// The browser: its level and selected row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browser {
    pub level: Level,
    pub selected: usize,
}

impl Browser {
    /// At the list of workspaces.
    pub fn new() -> Self {
        Self { level: Level::Workspaces, selected: 0 }
    }

    /// At a folder of a project's Files tree, its "here" row selected.
    pub fn at(workspace: &str, project: Id, root: Id, segments: Vec<String>) -> Self {
        Self {
            level: Level::Files { workspace: workspace.to_string(), project, at: Some((root, segments)) },
            selected: 1,
        }
    }

    /// The folder shown, whose listing the rows need: workspace, root and
    /// the names below it.
    pub fn listing(&self) -> Option<(&str, &Id, &[String])> {
        match &self.level {
            Level::Files { workspace, at: Some((root, segments)), .. } => Some((workspace, root, segments)),
            _ => None,
        }
    }

    /// Where it stands, for display: workspace › project › folder path.
    pub fn crumb(&self, workspaces: &[Workspace]) -> String {
        let space = |name: &str| workspaces.iter().find(|space| space.name == name);
        match &self.level {
            Level::Workspaces => "choose a workspace".into(),
            Level::Projects { workspace } => format!("{workspace} › choose a project"),
            Level::Files { workspace, project, at } => {
                let name = space(workspace).map_or_else(|| project.as_str().to_string(), |s| s.project_name(project));
                match at {
                    None => format!("{workspace} › {name} › choose a folder"),
                    Some((root, segments)) => {
                        let path = space(workspace)
                            .and_then(|s| host_path(s.row("root", root)?, segments))
                            .unwrap_or_else(|| segments.join("/"));
                        format!("{workspace} › {name} › {path}")
                    }
                }
            }
        }
    }

    /// The rows at this level. `verb` names the choice, as `Move`.
    pub fn rows(&self, workspaces: &[Workspace], verb: &str) -> Vec<Row> {
        let space = |name: &str| workspaces.iter().find(|space| space.name == name);
        match &self.level {
            Level::Workspaces => workspaces
                .iter()
                .filter(|space| !space.hidden)
                .map(|space| Row::Workspace { name: space.name.clone(), live: space.live() })
                .collect(),
            Level::Projects { workspace } => {
                let mut rows = vec![Row::Up("‹ Workspaces".into())];
                let projects: Vec<Row> = space(workspace)
                    .map(|s| {
                        s.projects()
                            .into_iter()
                            .map(|project| Row::Project { id: project.id.clone(), name: s.project_name(&project.id) })
                            .collect()
                    })
                    .unwrap_or_default();
                if projects.is_empty() {
                    rows.push(Row::Note(format!("{workspace} has no projects")));
                }
                rows.extend(projects);
                rows
            }
            Level::Files { workspace, project, at: None } => {
                let mut rows = vec![Row::Up(format!("‹ Projects of {workspace}"))];
                if let Some(s) = space(workspace) {
                    for root in s.roots_of(project) {
                        let path = field(root, "displayPath").unwrap_or_default().to_string();
                        rows.push(Row::Root { id: root.id.clone(), path });
                    }
                }
                if rows.len() == 1 {
                    rows.push(Row::Note("the project has no folders".into()));
                }
                rows
            }
            Level::Files { workspace, at: Some((root, segments)), .. } => {
                let up = match segments.split_last() {
                    None => "‹ The project's folders".to_string(),
                    Some((_, [])) => "‹ Up".to_string(),
                    Some((_, above)) => format!("‹ Up to {}", above.last().map_or("", String::as_str)),
                };
                let Some(s) = space(workspace) else { return vec![Row::Up(up)] };
                let path = s.row("root", root).and_then(|row| host_path(row, segments)).unwrap_or_default();
                let mut rows = vec![Row::Up(up), Row::Here(format!("{verb} here: {path}"))];
                if !s.live() {
                    rows.push(Row::Note(format!("{workspace} is not connected")));
                    return rows;
                }
                match s.listings.get(&(root.clone(), segments.clone())) {
                    Some(listing) if listing.listed => {
                        if let Some(error) = &listing.error {
                            rows.push(Row::Note(format!("not listed: {error}")));
                        }
                        rows.extend(
                            listing.entries.iter().filter(|entry| entry.folder).map(|e| Row::Folder(e.name.clone())),
                        );
                        if listing.capped() {
                            rows.push(Row::Note(format!("only the first {} entries", super::browse::LIST_MOST)));
                        }
                    }
                    _ => rows.push(Row::Note("Listing…".into())),
                }
                rows
            }
        }
    }

    /// Moves the selection by `delta`, within `count` rows.
    pub fn step(&mut self, delta: isize, count: usize) {
        self.selected = self.selected.saturating_add_signed(delta).min(count.saturating_sub(1));
    }

    /// Up one level, its first choice selected.
    pub fn up(&mut self) {
        self.level = match std::mem::replace(&mut self.level, Level::Workspaces) {
            Level::Workspaces | Level::Projects { .. } => Level::Workspaces,
            Level::Files { workspace, at: None, .. } => Level::Projects { workspace },
            Level::Files { workspace, project, at: Some((_, segments)) } if segments.is_empty() => {
                Level::Files { workspace, project, at: None }
            }
            Level::Files { workspace, project, at: Some((root, mut segments)) } => {
                segments.pop();
                Level::Files { workspace, project, at: Some((root, segments)) }
            }
        };
        self.selected = usize::from(self.level != Level::Workspaces);
    }

    /// Enter on the selected row: steps into it, goes up, or chooses the
    /// folder shown.
    pub fn activate(&mut self, rows: &[Row]) -> Step {
        match rows.get(self.selected) {
            Some(Row::Here(_)) => self.chosen().map_or(Step::Stay, Step::Chosen),
            _ => self.open(rows),
        }
    }

    /// → on the selected row: steps into it, never chooses.
    pub fn open(&mut self, rows: &[Row]) -> Step {
        let next = match (rows.get(self.selected), &self.level) {
            (Some(Row::Up(_)), _) => {
                self.up();
                return Step::Stay;
            }
            (Some(Row::Workspace { name, live: false }), _) => {
                return Step::Refused(format!("{name} is not connected; its folders are not known"));
            }
            (Some(Row::Workspace { name, .. }), _) => Level::Projects { workspace: name.clone() },
            (Some(Row::Project { id, .. }), Level::Projects { workspace }) => {
                Level::Files { workspace: workspace.clone(), project: id.clone(), at: None }
            }
            (Some(Row::Root { id, .. }), Level::Files { workspace, project, .. }) => Level::Files {
                workspace: workspace.clone(),
                project: project.clone(),
                at: Some((id.clone(), Vec::new())),
            },
            (Some(Row::Folder(name)), Level::Files { workspace, project, at: Some((root, segments)) }) => {
                let mut segments = segments.clone();
                segments.push(name.clone());
                Level::Files {
                    workspace: workspace.clone(),
                    project: project.clone(),
                    at: Some((root.clone(), segments)),
                }
            }
            _ => return Step::Stay,
        };
        self.level = next;
        self.selected = 1;
        Step::Stay
    }

    /// The folder shown, as a choice.
    pub fn chosen(&self) -> Option<Chosen> {
        match &self.level {
            Level::Files { workspace, project, at: Some((root, segments)) } => Some(Chosen {
                workspace: workspace.clone(),
                project: project.clone(),
                root: root.clone(),
                segments: segments.clone(),
            }),
            _ => None,
        }
    }

    /// The first of `count` rows a list `height` rows high shows: as few
    /// as keep the selection in view, so the selection sits at the bottom
    /// once the list scrolls.
    fn top(&self, height: usize) -> usize {
        self.selected.saturating_sub(height.saturating_sub(1))
    }

    /// Scrolls a list `height` rows high to start at row `offset`. The
    /// selection keeps the list's start, so it moves to the last row
    /// shown, or stays when the list is back at its first row.
    pub fn scroll_to(&mut self, offset: usize, height: usize, count: usize) {
        if count == 0 || height == 0 {
            return;
        }
        let offset = offset.min(count.saturating_sub(height));
        self.selected = if offset == 0 { self.selected.min(height - 1) } else { offset + height - 1 }.min(count - 1);
    }

    /// Draws the rows in `area`, the selected one on `surface.selected`
    /// and kept in view, the one under the pointer on `surface.hover`, a
    /// row too long ending in `…`; returns each drawn row's rect and index,
    /// and a scrollbar for the column right of `area` when the rows
    /// overflow it.
    pub fn render(
        &self,
        rows: &[Row],
        area: Rect,
        buf: &mut Buffer,
        (styles, set): (&Styles, GlyphSet),
        pointer: Pointer,
    ) -> (Vec<(Rect, usize)>, Option<Bar>) {
        let height = usize::from(area.height);
        if height == 0 {
            return (Vec::new(), None);
        }
        let top = self.top(height);
        let mut hits = Vec::new();
        for (offset, (index, row)) in rows.iter().enumerate().skip(top).take(height).enumerate() {
            let Ok(offset) = u16::try_from(offset) else { break };
            let rect = Rect { y: area.y + offset, height: 1, ..area };
            let (text, role) = match row {
                Row::Up(text) => (text.clone(), Role::TextMuted),
                Row::Here(text) => (format!("✓ {text}"), Role::Title),
                Row::Workspace { name, live: true } | Row::Project { name, .. } => (format!("▸ {name}"), Role::Text),
                Row::Workspace { name, live: false } => (format!("▸ {name}  not connected"), Role::TextMuted),
                Row::Root { path, .. } | Row::Folder(path) => (format!("▸ {path}"), Role::Text),
                Row::Note(text) => (format!("  {text}"), Role::TextMuted),
            };
            let text = fit_end_text(&format!(" {text}"), usize::from(rect.width), set);
            buf.set_stringn(rect.x, rect.y, text, usize::from(rect.width), styles.of(role));
            mark_row(buf, rect, index == self.selected, pointer.on(rect), styles);
            hits.push((rect, index));
        }
        let column = Rect { x: area.right(), width: 1, ..area };
        (hits, Bar::vertical(column, Extent::new(rows.len(), height, top)))
    }
}

impl Default for Browser {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::tui::fetch::Listed;
    use crate::tui::model::fixtures::*;
    use crate::tui::model::{Link, Update};

    fn workspaces() -> Vec<Workspace> {
        let now = Instant::now();
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(Update::Snapshot(vec![project("p1", "atlas", &["r1"]), root("r1", "/s/atlas", None)]), now);
        alpha.apply(Update::Link(Link::Connected), now);
        let mut beta = Workspace::new("beta", id("w2"), false);
        beta.apply(Update::Snapshot(vec![project("p9", "beacon", &["r9"]), root("r9", "/b/beacon", None)]), now);
        vec![alpha, beta]
    }

    fn entry(name: &str, kind: scryne_protocol::methods::EntryKind) -> scryne_protocol::methods::FileEntry {
        scryne_protocol::methods::FileEntry {
            name: scryne_protocol::types::Name::utf8(name),
            kind,
            hidden: false,
            ignored: false,
            repository_id: None,
            symlink_target: None,
            version: None,
        }
    }

    /// Workspace, project, then a folder in its Files tree; folders only,
    /// up one level at a time, and a workspace not connected refused.
    #[test]
    fn it_steps_through_workspace_project_and_folder_and_chooses_the_folder_shown() {
        use scryne_protocol::methods::EntryKind;
        let mut spaces = workspaces();
        let mut browser = Browser::new();
        let rows = browser.rows(&spaces, "Move");
        assert_eq!(
            rows,
            [Row::Workspace { name: "alpha".into(), live: true }, Row::Workspace { name: "beta".into(), live: false }]
        );
        browser.step(1, rows.len());
        assert!(matches!(browser.activate(&rows), Step::Refused(why) if why.contains("beta is not connected")));
        browser.step(-1, rows.len());
        assert_eq!(browser.activate(&rows), Step::Stay);
        let rows = browser.rows(&spaces, "Move");
        assert_eq!(rows[1], Row::Project { id: id("p1"), name: "atlas".into() });
        assert_eq!(browser.activate(&rows), Step::Stay);
        let rows = browser.rows(&spaces, "Move");
        assert_eq!(rows[1], Row::Root { id: id("r1"), path: "/s/atlas".into() });
        browser.open(&rows);
        assert_eq!(browser.listing(), Some(("alpha", &id("r1"), &[][..])));
        assert_eq!(browser.rows(&spaces, "Move")[2], Row::Note("Listing…".into()));
        let folder = spaces[0].folder_location(&id("r1"), &[]);
        let page = Listed {
            entries: vec![entry("README.md", EntryKind::File), entry("docs", EntryKind::Directory)],
            next: None,
            total: None,
        };
        spaces[0].apply(Update::Listed { folder, first: true, outcome: Ok(page) }, Instant::now());
        let rows = browser.rows(&spaces, "Move");
        assert_eq!(
            rows,
            [
                Row::Up("‹ The project's folders".into()),
                Row::Here("Move here: /s/atlas".into()),
                Row::Folder("docs".into())
            ]
        );
        assert_eq!(browser.crumb(&spaces), "alpha › atlas › /s/atlas");
        browser.step(1, rows.len());
        browser.activate(&rows);
        let rows = browser.rows(&spaces, "Copy");
        assert_eq!(rows[..2], [Row::Up("‹ Up".into()), Row::Here("Copy here: /s/atlas/docs".into())]);
        let chosen =
            Chosen { workspace: "alpha".into(), project: id("p1"), root: id("r1"), segments: vec!["docs".into()] };
        assert_eq!(browser.activate(&rows), Step::Chosen(chosen));
        browser.up();
        assert_eq!(browser.listing(), Some(("alpha", &id("r1"), &[][..])));
        browser.up();
        browser.up();
        assert_eq!(browser.level, Level::Projects { workspace: "alpha".into() });
        browser.up();
        assert_eq!((browser.level.clone(), browser.selected), (Level::Workspaces, 0));
    }

    #[test]
    fn a_long_list_shows_a_bar_beside_it_and_scrolling_keeps_the_selection_shown() {
        let rows: Vec<Row> = (0..30).map(|n| Row::Folder(format!("folder {n}"))).collect();
        let mut browser = Browser::new();
        let area = Rect::new(1, 1, 20, 10);
        let mut buf = Buffer::empty(Rect::new(0, 0, 30, 12));
        let styles = Styles::terminal(true);
        let (hits, bar) = browser.render(&rows, area, &mut buf, (&styles, GlyphSet::Unicode), Pointer::default());
        assert_eq!(hits.len(), 10);
        let bar = bar.expect("thirty rows overflow ten");
        assert_eq!((bar.track, bar.extent), (Rect::new(21, 1, 1, 10), Extent::new(30, 10, 0)), "right of the rows");
        browser.scroll_to(10, 10, rows.len());
        let (hits, bar) = browser.render(&rows, area, &mut buf, (&styles, GlyphSet::Unicode), Pointer::default());
        assert_eq!((hits[0].1, bar.unwrap().extent.offset), (10, 10), "the list starts where it was scrolled to");
        assert_eq!(browser.selected, 19, "the selection, scrolled out, is the last row shown");
        browser.scroll_to(0, 10, rows.len());
        assert_eq!(browser.selected, 9);
        let few = &rows[..5];
        assert_eq!(
            browser.render(few, area, &mut buf, (&styles, GlyphSet::Unicode), Pointer::default()).1,
            None,
            "rows that fit"
        );
    }
}
