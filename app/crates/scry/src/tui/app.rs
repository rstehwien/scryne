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

use std::collections::{BTreeMap, VecDeque};
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use scryne_protocol::types::Id;

use super::about::Stats;
use super::attention::{self, Panel};
use super::browse::Finder;
use super::commands::{Cmd, Item};
use super::document::{DocKey, Document};
use super::docview::{DocSettings, Documents};
use super::entries::Operations;
use super::glyphs::{GlyphSet, Glyphs};
use super::host::Action;
use super::layout::{Arranged, Layouts, Live, Role};
use super::link::Command;
use super::menus::Menu;
use super::model::Workspace;
use super::navigator::{Key, Look, Navigator};
use super::newfile::Probes;
use super::panels::{Filter, Panels, ProjectRef};
use super::recovery::Recovery;
use super::render::Job;
use super::style::{Catalogue, Styles, Theme};
use super::summary::Need;
use super::tabstrip::Strips;
use super::terminal::Term;
use super::theming::Theming;

mod connection;
mod focus;
mod keys;
mod mouse;

pub(in crate::tui) use self::keys::NOTHING_SELECTED;
pub use self::keys::{Creation, Overlay, Pick};
pub use self::mouse::{Drag, Drop, Hit, Scrolls};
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
    /// Retry the workspace at this index with `ssh` asking in the terminal,
    /// `scry tui` suspended meanwhile: its `ssh` in `BatchMode` failed for
    /// want of an answer ([`Link::Asks`](super::model::Link::Asks)).
    ReconnectAsking(usize),
    /// Record the chosen glyph set in the client settings.
    SaveGlyphs(GlyphSet),
    /// Record the chosen theme in the client settings.
    SaveTheme(String),
    /// Record whether inline images are drawn, `[documents]
    /// inline-graphics`, in the client settings.
    SaveInlineGraphics(bool),
    /// Write the client state.
    Persist,
    /// Ask a workspace's connection worker for something.
    Link(usize, Command),
    /// Copy or paste on this machine.
    Host(Action),
    /// Render off the input path.
    Render(Box<Job>),
    /// A file operation, run off the connection workers.
    File(Box<super::jobs::Job>),
    /// Log in to a new workspace, off the event loop.
    AddWorkspace(Box<super::workspaces::Login>),
    /// Rename a workspace's connection profile and its token's key on this
    /// machine; the model follows once both are renamed.
    RenameWorkspace {
        index: usize,
        from: String,
        to: String,
    },
    /// Stop the worker of a workspace removed from the navigator.
    HideWorkspace(usize),
    /// Start the worker of a removed workspace shown again.
    ShowWorkspace(usize),
    /// Delete a forgotten workspace's connection profile and token on this
    /// machine, and stop its worker.
    ForgetWorkspace {
        index: usize,
        name: String,
    },
}

/// The model. Its fields are what more than one concern reads; each
/// concern's own state is in its module's part (`focusing`, `pointing`,
/// `syncing`, `documents`, `operations`, `probes`, `checks`, `recovery`, `finder`,
/// `theming`, `strips`),
/// whose fields only that module sees. Every field is private: other
/// modules read through the accessors below and change the shared fields
/// through named methods.
pub struct App {
    workspaces: Vec<Workspace>,
    nav: Navigator,
    panel: Panel,
    glyphs: Glyphs,
    overrides: BTreeMap<String, String>,
    overlay: Option<Overlay>,
    menu: Option<Menu>,
    stats: Stats,
    /// The active theme and `NO_COLOR`.
    styles: Styles,
    /// The themes there are, and Theme…'s preview.
    theming: Theming,
    now: Instant,
    /// A message for the status line, such as a settings problem.
    notice: Option<String>,
    /// A notice an open list gave about one of its rows, such as why a
    /// click on it was refused, with the row named then: it shows while
    /// that row is named and clears when the list closes.
    list_notice: Option<(String, Option<Hit>)>,
    /// Notices raised before the first frame, and the terminal programs
    /// told about the keyboard.
    startup: Startup,
    /// The navigator's content width at the last draw.
    width: usize,
    layouts: Layouts,
    live: Live,
    panels: Panels,
    /// The focused group.
    focus: String,
    arranged: Arranged,
    /// What each screen cell holds for the mouse, recorded while drawing.
    hits: Vec<(Rect, Hit)>,
    /// What a dialog's buttons are called, by their rects, recorded with
    /// their hits: what hovering one names.
    tips: Vec<(Rect, String)>,
    recent: Vec<Cmd>,
    dirty: bool,
    /// Terminals of open session views, by workspace name and session ID.
    terms: BTreeMap<(String, String), Term>,
    /// Sessions asked for and not started yet, by request number.
    creating: BTreeMap<u64, (String, Role, Option<ProjectRef>)>,
    /// Resumes asked for and not answered yet.
    resumes: super::sessions::Resumes,
    next_request: u64,
    /// Where the focused terminal's cursor is, from the last draw.
    cursor: Option<(u16, u16)>,
    /// The terminal's graphics, detected before the event loop starts.
    graphics: ratatui_image::picker::Picker,
    /// The image check's picture, made for `graphics` when first drawn, or
    /// why it could not be.
    sample: Option<Result<super::render::Picture, String>>,
    /// Whether the terminal has the kitty keyboard protocol, from the same
    /// startup query.
    keyboard: super::probe::Keyboard,
    /// Effects found outside a reconcile, such as a watch to end after a
    /// document followed its file; the next reconcile sends them.
    queued: Vec<Effect>,
    /// Open documents and the reads in flight for them.
    documents: Documents,
    /// File operations under way.
    operations: Operations,
    /// New files whose folder is being checked.
    probes: Probes,
    /// Names in use that Save as or New file is looking at.
    checks: super::saveas::Checks,
    /// The recovery store of drafts, and what was committed to it.
    recovery: Recovery,
    /// The file finder while it is open.
    finder: Option<Finder>,
    /// Find in files: each project's results and the searches running.
    searches: super::infiles::Searches,
    /// Where each group's tab strip is scrolled to.
    strips: Strips,
    focusing: focus::Focusing,
    pointing: mouse::Pointing,
    syncing: connection::Syncing,
}

/// Notices raised before the first frame, such as a glyph override's
/// fallback, settings ignored or the keyboard notice: shown one after
/// another, the next at the next key, rather than the last replacing the
/// rest; About lists them (022, from 018 Phase 11).
#[derive(Debug, Default)]
struct Startup {
    /// Every one raised, in order.
    raised: Vec<String>,
    /// Those not shown yet, each with the terminal program it tells about
    /// the keyboard, recorded once it is shown.
    waiting: VecDeque<(String, Option<String>)>,
    /// The terminal programs told about the keyboard, from the client state.
    told: Vec<String>,
    /// What the first-start Glyph check's answer said: while the status
    /// line still says it, the started line waits behind it too.
    answer: Option<String>,
}

/// What the status line says when `scry tui` started the local daemon.
pub const STARTED: &str = "Started scryned on this machine";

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
            overlay: glyph_check.then_some(Overlay::GlyphCheck { choice: index, first: true, shows: true }),
            menu: None,
            stats: Stats::default(),
            styles: Styles::terminal(color),
            theming: Theming::default(),
            now: Instant::now(),
            notice: None,
            list_notice: None,
            startup: Startup::default(),
            width: 40,
            layouts,
            live,
            panels: Panels::default(),
            focus: String::new(),
            arranged: Arranged::default(),
            hits: Vec::new(),
            tips: Vec::new(),
            recent: Vec::new(),
            dirty: false,
            terms: BTreeMap::new(),
            creating: BTreeMap::new(),
            resumes: super::sessions::Resumes::default(),
            next_request: 0,
            cursor: None,
            graphics: ratatui_image::picker::Picker::halfblocks(),
            sample: None,
            keyboard: super::probe::Keyboard::NotAsked,
            queued: Vec::new(),
            documents: Documents::default(),
            operations: Operations::default(),
            probes: Probes::default(),
            checks: super::saveas::Checks::default(),
            recovery: Recovery::default(),
            finder: None,
            searches: super::infiles::Searches::default(),
            strips: Strips::default(),
            focusing: focus::Focusing::default(),
            pointing: mouse::Pointing::default(),
            syncing: connection::Syncing::default(),
        };
        app.fresh();
        for warning in warnings {
            app.startup_notice(warning);
        }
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

    /// The open list's own notice and the row it was about.
    pub(in crate::tui) fn list_notice(&self) -> Option<&(String, Option<Hit>)> {
        self.list_notice.as_ref()
    }

    /// Terminals of open session views, by workspace name and session ID.
    pub fn terms(&self) -> &BTreeMap<(String, String), Term> {
        &self.terms
    }

    /// Open documents, one per file per workspace.
    pub fn docs(&self) -> &BTreeMap<DocKey, Document> {
        self.documents.all()
    }

    /// The document settings, from the client settings.
    pub fn set_documents(&mut self, documents: DocSettings) {
        self.documents.set_settings(documents);
    }

    /// The recovery store and what was committed to it.
    pub fn recovery(&self) -> &Recovery {
        &self.recovery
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
        let focused = self.focused_resource() == Some(&super::panels::Resource::Projects);
        Look { glyphs: &self.glyphs, styles: &self.styles, now: self.now, focused }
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

    /// What became of a host action: a notice, the copy dialog, or the
    /// clipboard's text pasted into the document Paste ran on.
    pub fn hosted(&mut self, outcome: super::host::Outcome) {
        let pasting = self.documents.take_pasting();
        match outcome {
            super::host::Outcome::Done(text) | super::host::Outcome::Failed(text) => self.notify(text),
            super::host::Outcome::Dialog { text, reason } => self.overlay = Some(Overlay::Copy { text, reason }),
            super::host::Outcome::Pasted(text) => {
                if let Some(key) = pasting
                    && !self.paste_source(&key, &text)
                {
                    self.notify("Paste: the document is no longer shown as Source; nothing was pasted");
                }
            }
        }
    }
}

/// Reading the shared state, for the modules beside `app`.
impl App {
    pub(in crate::tui) fn nav(&self) -> &Navigator {
        &self.nav
    }

    /// The navigator, changed through its own methods.
    pub(in crate::tui) fn nav_mut(&mut self) -> &mut Navigator {
        &mut self.nav
    }

    /// The attention panel's selection.
    pub(in crate::tui) fn panel(&self) -> &Panel {
        &self.panel
    }

    /// The attention panel, changed through its own methods.
    pub(in crate::tui) fn panel_mut(&mut self) -> &mut Panel {
        &mut self.panel
    }

    /// The tab strips' scrolling, changed through its own methods.
    pub(in crate::tui) fn strips_mut(&mut self) -> &mut Strips {
        &mut self.strips
    }

    pub(in crate::tui) fn glyphs(&self) -> &Glyphs {
        &self.glyphs
    }

    /// The progressive Ctrl+K menu or a context menu, while one is open.
    pub(in crate::tui) fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    pub(in crate::tui) fn stats(&self) -> &Stats {
        &self.stats
    }

    /// The styles every cell is drawn with.
    pub fn styles(&self) -> &Styles {
        &self.styles
    }

    /// Draws with `theme` from now on, keeping whether colour is drawn.
    pub fn set_theme(&mut self, theme: Theme) {
        self.styles = Styles::new(theme, self.styles.color());
    }

    /// The themes Theme… offers: the built-in ones, the user's and the
    /// overrides.
    pub fn set_themes(&mut self, catalogue: Catalogue) {
        self.theming = Theming::new(catalogue);
    }

    pub(in crate::tui) fn theming(&self) -> &Theming {
        &self.theming
    }

    pub(in crate::tui) fn theming_mut(&mut self) -> &mut Theming {
        &mut self.theming
    }

    /// The time the model reads, as the event loop last set it.
    pub(in crate::tui) fn now(&self) -> Instant {
        self.now
    }

    /// The navigator's content width at the last draw.
    pub(in crate::tui) fn nav_width(&self) -> usize {
        self.width
    }

    pub(in crate::tui) fn layouts(&self) -> &Layouts {
        &self.layouts
    }

    /// The active layout as it is now, with its splits and hidden areas.
    pub(in crate::tui) fn live(&self) -> &Live {
        &self.live
    }

    pub(in crate::tui) fn resumes(&self) -> &super::sessions::Resumes {
        &self.resumes
    }

    pub(in crate::tui) fn resumes_mut(&mut self) -> &mut super::sessions::Resumes {
        &mut self.resumes
    }

    /// The open tabs, changed through their own methods.
    pub(in crate::tui) fn panels_mut(&mut self) -> &mut Panels {
        &mut self.panels
    }

    /// The groups' places on screen at the last arrangement.
    pub(in crate::tui) fn arranged(&self) -> &Arranged {
        &self.arranged
    }

    /// What each screen cell holds for the mouse, as recorded while drawing.
    #[cfg(test)]
    pub(in crate::tui) fn hits(&self) -> &[(Rect, Hit)] {
        &self.hits
    }

    /// Commands run lately, most recent first.
    pub(in crate::tui) fn recent(&self) -> &[Cmd] {
        &self.recent
    }

    /// Sessions asked for and not started yet, by request number.
    pub(in crate::tui) fn creating(&self) -> &BTreeMap<u64, (String, Role, Option<ProjectRef>)> {
        &self.creating
    }

    /// Where the focused terminal's cursor is, from the last draw.
    pub(in crate::tui) fn cursor(&self) -> Option<(u16, u16)> {
        self.cursor
    }

    /// The terminal's graphics.
    pub(in crate::tui) fn graphics(&self) -> &ratatui_image::picker::Picker {
        &self.graphics
    }

    /// Open documents and their reads, changed through `docview`'s methods.
    pub(in crate::tui) fn documents(&self) -> &Documents {
        &self.documents
    }

    pub(in crate::tui) fn documents_mut(&mut self) -> &mut Documents {
        &mut self.documents
    }

    /// File operations under way, changed through `entries`' methods.
    pub(in crate::tui) fn operations(&self) -> &Operations {
        &self.operations
    }

    pub(in crate::tui) fn operations_mut(&mut self) -> &mut Operations {
        &mut self.operations
    }

    /// New files whose folder is being checked, changed through `newfile`'s
    /// methods.
    pub(in crate::tui) fn probes(&self) -> &Probes {
        &self.probes
    }

    pub(in crate::tui) fn probes_mut(&mut self) -> &mut Probes {
        &mut self.probes
    }

    /// Names in use being looked at, changed through `saveas`' methods.
    pub(in crate::tui) fn checks_mut(&mut self) -> &mut super::saveas::Checks {
        &mut self.checks
    }

    /// The recovery store, changed through its own methods.
    pub(in crate::tui) fn recovery_mut(&mut self) -> &mut Recovery {
        &mut self.recovery
    }

    /// The open file finder, changed through `browse`'s methods.
    pub(in crate::tui) fn finder(&self) -> Option<&Finder> {
        self.finder.as_ref()
    }

    pub(in crate::tui) fn finder_mut(&mut self) -> Option<&mut Finder> {
        self.finder.as_mut()
    }

    /// Find in files' results and searches, changed through `infiles`'
    /// methods.
    pub(in crate::tui) fn searches(&self) -> &super::infiles::Searches {
        &self.searches
    }

    pub(in crate::tui) fn searches_mut(&mut self) -> &mut super::infiles::Searches {
        &mut self.searches
    }
}

/// Changing the shared state, for the modules beside `app`.
impl App {
    /// Shows a message in the status line.
    pub(in crate::tui) fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some(text.into());
    }

    /// Shows a message about the row an open list names, such as why a
    /// click on it was refused: it gives way when another row is named and
    /// clears when the list closes (spec Menus 4).
    pub(in crate::tui) fn notify_in_list(&mut self, text: String) {
        self.list_notice = Some((text.clone(), self.named_row()));
        self.notice = Some(text);
    }

    /// After a key or mouse event: once no list is open, its own notice
    /// goes with it.
    fn settle_list_notice(&mut self) {
        let open = self.menu.is_some() || matches!(self.overlay, Some(Overlay::Picker(..) | Overlay::Context(_)));
        if !open
            && let Some((text, _)) = self.list_notice.take()
            && self.notice.as_deref() == Some(text.as_str())
        {
            self.notice = None;
        }
    }

    /// Opens a dialog, which owns the keys, in place of any open one.
    pub(in crate::tui) fn open_overlay(&mut self, overlay: Overlay) {
        self.overlay = Some(overlay);
    }

    /// Closes the open dialog.
    pub(in crate::tui) fn close_overlay(&mut self) {
        self.overlay = None;
    }

    /// Closes the open dialog and hands it back.
    pub(in crate::tui) fn take_overlay(&mut self) -> Option<Overlay> {
        self.overlay.take()
    }

    /// The open dialog, to change in place.
    pub(in crate::tui) fn overlay_mut(&mut self) -> Option<&mut Overlay> {
        self.overlay.as_mut()
    }

    /// The layout or the panels changed: the client state is written.
    pub(in crate::tui) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Whether the layout or the panels changed since this was last asked,
    /// when the client state is to be written.
    pub(in crate::tui) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// Forgets what the screen held for the mouse, before a draw.
    pub(in crate::tui) fn clear_hits(&mut self) {
        self.hits.clear();
        self.tips.clear();
    }

    /// Records a dialog's buttons, by key and label: a click chooses one,
    /// and hovering one names it.
    pub(in crate::tui) fn record_buttons(&mut self, buttons: impl IntoIterator<Item = (Rect, char, String)>) {
        for (rect, key, label) in buttons {
            self.hits.push((rect, Hit::Choice(key)));
            self.tips.push((rect, format!("Click: {label}")));
        }
    }

    /// What the button under the pointer does, as last drawn.
    pub(in crate::tui) fn tip(&self) -> Option<String> {
        let (x, y) = self.pointer()?;
        self.tips.iter().rev().find(|(rect, _)| rect.contains((x, y).into())).map(|(_, tip)| tip.clone())
    }

    /// Records what screen cells hold for the mouse; a later record is on
    /// top of an earlier one.
    pub(in crate::tui) fn record(&mut self, hits: impl IntoIterator<Item = (Rect, Hit)>) {
        self.hits.extend(hits);
    }

    /// Where the focused terminal's cursor is drawn.
    pub(in crate::tui) fn set_cursor(&mut self, cursor: Option<(u16, u16)>) {
        self.cursor = cursor;
    }

    /// Records the navigator's content width at this draw.
    pub(in crate::tui) fn set_nav_width(&mut self, width: usize) {
        self.width = width;
    }

    /// A new request number for a worker.
    pub(in crate::tui) fn new_request(&mut self) -> u64 {
        self.next_request += 1;
        self.next_request
    }

    /// An effect for the next reconcile to send.
    pub(in crate::tui) fn queue(&mut self, effect: Effect) {
        self.queued.push(effect);
    }

    /// A workspace, changed through its own methods.
    pub(in crate::tui) fn workspace_mut(&mut self, name: &str) -> Option<&mut Workspace> {
        self.workspaces.iter_mut().find(|workspace| workspace.name == name)
    }

    /// The workspace at `index`, which its worker's messages name.
    pub(in crate::tui) fn workspace_at_mut(&mut self, index: usize) -> Option<&mut Workspace> {
        self.workspaces.get_mut(index)
    }

    /// Adds a workspace at the end, where its connection worker's index
    /// names it.
    pub(in crate::tui) fn add_workspace(&mut self, workspace: Workspace) {
        self.workspaces.push(workspace);
    }

    /// Whether a daemon on this machine answers, or `scryned` is installed
    /// to start one, which the empty state's Connect to this machine needs.
    pub fn set_local_daemon(&mut self, answers: bool) {
        self.nav.local_daemon = answers;
    }

    /// The navigator shows no workspace, so the empty state asks whether a
    /// daemon on this machine answers.
    pub fn wants_local_daemon(&self) -> bool {
        self.workspaces.iter().all(|workspace| workspace.hidden)
    }

    /// The terminal's graphics, detected before the event loop starts.
    pub(in crate::tui) fn set_graphics(&mut self, graphics: ratatui_image::picker::Picker) {
        self.graphics = graphics;
        self.sample = None;
    }

    /// The image check's picture in the terminal's graphics, made the
    /// first time it is asked for, or why it could not be.
    pub(in crate::tui) fn sample(&mut self) -> Result<&super::render::Picture, &str> {
        let graphics = &self.graphics;
        self.sample.get_or_insert_with(|| super::render::sample(graphics)).as_ref().map_err(String::as_str)
    }

    /// Whether the terminal has the kitty keyboard protocol: `NotAsked`
    /// until the startup query runs, and on Windows.
    pub fn keyboard(&self) -> super::probe::Keyboard {
        self.keyboard
    }

    /// The startup query's answer about the keyboard.
    pub(in crate::tui) fn set_keyboard(&mut self, keyboard: super::probe::Keyboard) {
        self.keyboard = keyboard;
    }

    /// Raises the keyboard notice when the startup query found no keyboard
    /// protocol and `program`, the terminal program, has not been told
    /// yet; it is recorded in the client state once shown (spec 022,
    /// Terminal checks 2).
    pub fn tell_keyboard(&mut self, program: &str) {
        if self.keyboard == super::probe::Keyboard::Missing && !self.startup.told.iter().any(|told| told == program) {
            self.raise(super::keyboard::notice(), Some(program.to_string()));
        }
    }

    /// A notice raised before the first frame: shown now when no other is
    /// waiting, else at a later key.
    pub fn startup_notice(&mut self, text: impl Into<String>) {
        self.raise(text.into(), None);
    }

    /// A connection worker started the local daemon (spec 022, Starting
    /// the daemon 3): the status line says so, after a startup notice
    /// still showing or waiting, which it does not replace, and after the
    /// first-start Glyph check, whose answer may say something of its own.
    pub(in crate::tui) fn daemon_started(&mut self) {
        let showing = self
            .notice
            .as_ref()
            .is_some_and(|notice| self.startup.raised.contains(notice) || self.startup.answer.as_ref() == Some(notice));
        if showing || !self.startup.waiting.is_empty() || self.first_check_open() {
            self.startup.waiting.push_back((STARTED.to_string(), None));
        } else {
            self.notify(STARTED);
        }
    }

    /// A notice that gives way to the started line while it shows: it
    /// waits for the next key that says nothing of its own instead, as a
    /// lost session's tab failing to attach after Reconnect does (022
    /// Phase 13).
    pub(in crate::tui) fn notify_after_started(&mut self, text: String) {
        if self.notice.as_deref() == Some(STARTED) {
            self.startup.waiting.push_back((text, None));
        } else {
            self.notice = Some(text);
        }
    }

    fn raise(&mut self, text: String, tells: Option<String>) {
        self.startup.raised.push(text.clone());
        if self.notice.is_none() && self.startup.waiting.is_empty() {
            self.show_startup(text, tells);
        } else {
            self.startup.waiting.push_back((text, tells));
        }
    }

    fn show_startup(&mut self, text: String, tells: Option<String>) {
        self.notice = Some(text);
        if let Some(program) = tells {
            self.startup.told.push(program);
            self.dirty = true;
        }
    }

    /// Whether the first-start Glyph check is open.
    fn first_check_open(&self) -> bool {
        matches!(self.overlay, Some(Overlay::GlyphCheck { first: true, .. }))
    }

    /// At a key that said nothing of its own: the next startup notice
    /// waiting, shown. The started line waits for the first-start Glyph
    /// check to close, so its answer does not hide it (022 Phase 13).
    fn next_startup(&mut self) {
        let started_next = self.startup.waiting.front().is_some_and(|(text, _)| text == STARTED);
        if started_next && self.first_check_open() {
            return;
        }
        if let Some((text, tells)) = self.startup.waiting.pop_front() {
            self.show_startup(text, tells);
        }
    }

    /// The notices raised before the first frame, in order, for About.
    pub(in crate::tui) fn startup_notices(&self) -> &[String] {
        &self.startup.raised
    }

    /// The terminal programs told about the keyboard, as the client state
    /// keeps them.
    pub(in crate::tui) fn told_terminals(&self) -> &[String] {
        &self.startup.told
    }

    /// Measurements for About, changed through their own methods.
    pub(in crate::tui) fn stats_mut(&mut self) -> &mut Stats {
        &mut self.stats
    }

    /// Opens the file finder in place of any open one.
    pub(in crate::tui) fn start_finder(&mut self, finder: Finder) {
        self.finder = Some(finder);
    }

    /// Closes the file finder.
    pub(in crate::tui) fn close_finder(&mut self) {
        self.finder = None;
    }
}

/// The item a navigator row stands for.
pub fn nav_item(key: &Key) -> Item {
    match key {
        Key::Empty | Key::Offer(_) => Item::None,
        Key::Workspace(workspace)
        | Key::Action(workspace, None, _)
        | Key::Note(workspace, None, _)
        | Key::NoProject(workspace)
        | Key::Group(workspace, None, _) => Item::Workspace(workspace.clone()),
        Key::Project(workspace, project)
        | Key::Action(workspace, Some(project), _)
        | Key::Group(workspace, Some(project), _)
        | Key::Note(workspace, Some(project), _) => Item::Project(workspace.clone(), project.clone()),
        Key::Session(workspace, project, session) => {
            Item::Session { workspace: workspace.clone(), project: project.clone(), session: session.clone() }
        }
        // A scratch's row stands for its document, open or hidden.
        Key::Scratch(workspace, project, name) => Item::File {
            workspace: workspace.clone(),
            path: crate::tui::document::scratch_path(project.as_str(), name),
        },
        Key::Filter(workspace, project) => Item::Files { workspace: workspace.clone(), project: project.clone() },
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
