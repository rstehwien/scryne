//! The TUI's model: workspaces, the navigator, the attention panel, the
//! active layout with its groups and tabs, focus, and the command overlays.
//! `App` holds what every part reads and coordinates; each concern that
//! changes it lives in its own module with the state only it uses:
//!
//! - [`connection`]: connection updates, and bringing attachments in line
//!   with the views after a draw;
//! - [`keys`]: key dispatch and the overlays that own the keys;
//! - [`mouse`]: mouse handling: clicks, drags, the wheel and hover;
//! - [`focus`]: focus and layout: routing, opening, moving and resizing.
//!
//! [`super::screen`] draws it. Whatever needs I/O comes back as an
//! [`Effect`] for the event loop, so everything here is testable with a
//! `TestBackend`.

use std::collections::BTreeMap;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use scryne_protocol::types::Id;

use super::about::Stats;
use super::attention::{self, Panel};
use super::commands::{Cmd, Item};
use super::document::{DocKey, Document};
use super::docview::{DocSettings, Pending};
use super::glyphs::{GlyphSet, Glyphs};
use super::host::Action;
use super::layout::{Arranged, Layouts, Live, Role};
use super::link::Command;
use super::menus::Menu;
use super::model::Workspace;
use super::navigator::{Key, Look, Navigator};
use super::panels::{Filter, Panels, ProjectRef};
use super::render::Job;
use super::summary::Need;
use super::terminal::Term;

mod connection;
mod focus;
mod keys;
mod mouse;

pub use self::keys::{Creation, Overlay, Pick};
pub use self::mouse::{Drag, Drop, Hit};
pub use super::screen::text;

/// A focusable place: a group and its selected tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub group: String,
    pub tab: Option<u64>,
}

/// What the event loop does for the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Quit,
    /// Retry one workspace now, or every one.
    Reconnect(Option<usize>),
    /// Record the chosen glyph set in the client settings.
    SaveGlyphs(GlyphSet),
    /// Write the client state.
    Persist,
    /// Ask a workspace's connection worker for something.
    Link(usize, Command),
    /// Copy, open or reveal on this machine.
    Host(Action),
    /// Render off the input path.
    Render(Box<Job>),
    /// A file operation, run off the connection workers.
    File(Box<super::jobs::Job>),
}

/// The model. Its fields are what more than one concern reads; each
/// concern's own state is in its module's part (`focusing`, `pointing`,
/// `syncing`).
pub struct App {
    pub(super) workspaces: Vec<Workspace>,
    pub(super) nav: Navigator,
    pub(super) panel: Panel,
    pub(super) glyphs: Glyphs,
    overrides: BTreeMap<String, String>,
    pub(super) overlay: Option<Overlay>,
    pub(super) menu: Option<Menu>,
    pub(super) stats: Stats,
    pub(super) color: bool,
    pub(super) now: Instant,
    /// A message for the status line, such as a settings problem.
    pub(super) notice: Option<String>,
    /// The navigator's content width at the last draw.
    pub(super) width: usize,
    pub(super) layouts: Layouts,
    pub(super) live: Live,
    pub(super) panels: Panels,
    /// The focused group.
    pub(super) focus: String,
    pub(super) arranged: Arranged,
    /// What each screen cell holds for the mouse, recorded while drawing.
    pub(super) hits: Vec<(Rect, Hit)>,
    pub(super) recent: Vec<Cmd>,
    pub(super) dirty: bool,
    /// Terminals of open session views, by workspace name and session ID.
    pub(super) terms: BTreeMap<(String, String), Term>,
    /// Sessions asked for and not started yet, by request number.
    pub(super) creating: BTreeMap<u64, (String, Role, Option<ProjectRef>)>,
    pub(super) next_request: u64,
    /// Where the focused terminal's cursor is, from the last draw.
    pub(super) cursor: Option<(u16, u16)>,
    /// Open documents, one per file per workspace.
    pub(super) docs: BTreeMap<DocKey, Document>,
    pub(super) documents: DocSettings,
    /// The terminal's graphics, detected before the event loop starts.
    pub(super) picker: ratatui_image::picker::Picker,
    /// File and diff reads asked for and not answered, by request number.
    pub(super) reads: BTreeMap<u64, Pending>,
    /// The file finder while it is open.
    pub(super) finder: Option<super::browse::Finder>,
    /// New files whose folder is being checked, by request number.
    pub(super) probes: BTreeMap<u64, super::newfile::Draft>,
    /// File operations under way, by number.
    pub(super) jobs: BTreeMap<u64, super::entries::Running>,
    /// Effects found outside a reconcile, such as a watch to end after a
    /// document followed its file; the next reconcile sends them.
    pub(super) queued: Vec<Effect>,
    /// The recovery store of drafts, and what was committed to it.
    pub(super) recovery: super::recovery::Recovery,
    focusing: focus::Focusing,
    pointing: mouse::Pointing,
    syncing: connection::Syncing,
}

/// A plain key, for tests and `--keys`.
pub fn plain(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

impl App {
    /// A model with the built-in layouts. `color` is false when `NO_COLOR`
    /// is set; `glyph_check` opens the first-start glyph check.
    pub fn new(
        workspaces: Vec<Workspace>,
        set: GlyphSet,
        overrides: BTreeMap<String, String>,
        glyph_check: bool,
        color: bool,
    ) -> Self {
        let (glyphs, warnings) = Glyphs::new(set, &overrides);
        let index = GlyphSet::ALL.iter().position(|candidate| *candidate == set).unwrap_or(0);
        let layouts = Layouts::built_in();
        let live = Live::new(&layouts.default_layout, layouts.layouts[&layouts.default_layout].clone());
        let mut app = Self {
            workspaces,
            nav: Navigator::default(),
            panel: Panel::default(),
            glyphs,
            overrides,
            overlay: glyph_check.then_some(Overlay::GlyphCheck { choice: index, first: true }),
            menu: None,
            stats: Stats::default(),
            color,
            now: Instant::now(),
            notice: (!warnings.is_empty()).then(|| warnings.join("; ")),
            width: 40,
            layouts,
            live,
            panels: Panels::default(),
            focus: String::new(),
            arranged: Arranged::default(),
            hits: Vec::new(),
            recent: Vec::new(),
            dirty: false,
            terms: BTreeMap::new(),
            creating: BTreeMap::new(),
            next_request: 0,
            cursor: None,
            docs: BTreeMap::new(),
            documents: DocSettings::default(),
            picker: ratatui_image::picker::Picker::halfblocks(),
            reads: BTreeMap::new(),
            finder: None,
            probes: BTreeMap::new(),
            jobs: BTreeMap::new(),
            queued: Vec::new(),
            recovery: super::recovery::Recovery::default(),
            focusing: focus::Focusing::default(),
            pointing: mouse::Pointing::default(),
            syncing: connection::Syncing::default(),
        };
        app.fresh();
        app
    }

    /// The workspaces, in the order connection updates name them.
    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    /// Makes a project the navigator's active one, expanded, without moving
    /// the selection.
    pub fn activate_project(&mut self, workspace: &str, project: &Id) {
        self.nav.activate(workspace, project);
    }

    /// Selects a navigator row, as clicking it does.
    pub fn select_row(&mut self, key: Key) {
        self.nav.select(key);
    }

    /// The open tabs and the groups they are in.
    pub fn panels(&self) -> &Panels {
        &self.panels
    }

    /// The focused group.
    pub fn focus(&self) -> &str {
        &self.focus
    }

    /// The open dialog, which owns the keys.
    pub fn overlay(&self) -> Option<&Overlay> {
        self.overlay.as_ref()
    }

    /// The status line's message.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Terminals of open session views, by workspace name and session ID.
    pub fn terms(&self) -> &BTreeMap<(String, String), Term> {
        &self.terms
    }

    /// Open documents, one per file per workspace.
    pub fn docs(&self) -> &BTreeMap<DocKey, Document> {
        &self.docs
    }

    /// The document settings, from the client settings.
    pub fn set_documents(&mut self, documents: DocSettings) {
        self.documents = documents;
    }

    /// The time the model reads, as the event loop sets it before each event.
    pub fn set_now(&mut self, now: Instant) {
        self.now = now;
    }

    pub fn set_glyphs(&mut self, set: GlyphSet) {
        let (glyphs, warnings) = Glyphs::new(set, &self.overrides);
        self.glyphs = glyphs;
        if !warnings.is_empty() {
            self.notice = Some(warnings.join("; "));
        }
    }

    pub(super) fn look(&self) -> Look<'_> {
        Look { glyphs: &self.glyphs, color: self.color, now: self.now }
    }

    pub fn workspace(&self, name: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|workspace| workspace.name == name)
    }

    pub fn filter(&self) -> Filter {
        Filter {
            focus_mode: self.nav.focus_mode,
            active: self.nav.active.as_ref().map(|(workspace, project)| ProjectRef {
                workspace: workspace.clone(),
                project: project.as_str().to_string(),
            }),
        }
    }

    /// When the next thing is due: the progressive menu's hints, a
    /// Following file refresh, or a recovery checkpoint.
    pub fn wake_at(&self) -> Option<Instant> {
        let hints = self.menu.as_ref().and_then(Menu::wake_at);
        let refresh = self.refresh_due();
        let checkpoint = self.recovery.due();
        [hints, refresh, checkpoint].into_iter().flatten().filter(|at| *at > self.now).min()
    }

    /// The first item needing input.
    pub fn next_input(&self) -> Option<attention::Item> {
        attention::items(&self.workspaces).into_iter().find(|item| item.need == Need::Input)
    }

    /// What became of a host action.
    pub fn hosted(&mut self, outcome: super::host::Outcome) {
        match outcome {
            super::host::Outcome::Done(text) | super::host::Outcome::Failed(text) => self.notice = Some(text),
            super::host::Outcome::Dialog { text, reason } => self.overlay = Some(Overlay::Copy { text, reason }),
        }
    }
}

/// The item a navigator row stands for.
pub fn nav_item(key: &Key) -> Item {
    match key {
        Key::Empty => Item::None,
        Key::Workspace(workspace) | Key::Note(workspace, None, _) => Item::Workspace(workspace.clone()),
        Key::Project(workspace, project)
        | Key::Section(workspace, project, _)
        | Key::Note(workspace, Some(project), _)
        | Key::Repository(workspace, project, _) => Item::Project(workspace.clone(), project.clone()),
        Key::Session(workspace, project, session) => {
            Item::Session { workspace: workspace.clone(), project: Some(project.clone()), session: session.clone() }
        }
        Key::Change(workspace, project, repository, path) => Item::Change {
            workspace: workspace.clone(),
            project: project.clone(),
            repository: repository.clone(),
            path: path.clone(),
        },
        Key::Root(workspace, project, root) => {
            Item::Root { workspace: workspace.clone(), project: project.clone(), root: root.clone() }
        }
        Key::Folder(workspace, project, root, segments) | Key::File(workspace, project, root, segments) => {
            Item::Entry {
                workspace: workspace.clone(),
                project: project.clone(),
                root: root.clone(),
                segments: segments.clone(),
                folder: matches!(key, Key::Folder(..)),
            }
        }
        // The note under a folder stands for the folder: New file here works there.
        Key::Listing(workspace, project, root, segments) if segments.is_empty() => {
            Item::Root { workspace: workspace.clone(), project: project.clone(), root: root.clone() }
        }
        Key::Listing(workspace, project, root, segments) => Item::Entry {
            workspace: workspace.clone(),
            project: project.clone(),
            root: root.clone(),
            segments: segments.clone(),
            folder: true,
        },
    }
}

#[cfg(test)]
mod tests;
