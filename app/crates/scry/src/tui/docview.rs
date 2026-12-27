//! Documents in the TUI: files open as Temporary or Kept tabs, shown as
//! Source, Preview or Diff; read and watched through the connection
//! workers; refreshed while Following file by the design's timings; laid
//! out and pictured by render jobs; scrolled and drawn here.
//!
//! [`App::reconcile_documents`] runs after each draw, beside the terminal
//! attachments: it opens and closes documents as views come and go,
//! watches their files, reads them when opened, reconnected, asked or due,
//! and asks for the renderings the views on screen need. Results come back
//! through [`App::read_done`], [`App::diff_done`], [`App::file_news`] and
//! [`App::rendered`]; none of them moves focus.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use ratatui_image::sliced::{SignedPosition, SlicedImage};
use scryne_protocol::types::{Id, Location, Name};

use super::app::{App, Effect, Hit, Point, Scrolls};
use super::browse::host_path;
use super::data;
use super::document::{
    self, Asset, Content, DocKey, Document, Format, Made, Patch, Presentation, Remote, Row, Showing, Slot, State,
    Timings, visual_key,
};
use super::editing::name_of;
use super::fallback::{self, Reason};
use super::fetch::{DiffText, Fetched, FileCommand, FileNews, Unviewed, View, Viewed};
use super::glyphs::{Glyph, GlyphSet};
use super::goto::Chip;
use super::layout::Role;
use super::link::Command;
use super::markdown::{Embed, Piece};
use super::media;
use super::model::field;
use super::panels::{ProjectRef, Resource, Tab};
use super::places;
use super::render::{Done, For, Job, Work};
use super::scrollbar::{self, Bar, Extent};
use super::style::{self, Styles};
use super::table;

/// The largest document read whole.
pub const TEXT_LIMIT: u64 = 16 * 1024 * 1024;
/// The largest image read for Preview.
pub const IMAGE_LIMIT: u64 = 16 * 1024 * 1024;
/// The largest diff read.
pub const DIFF_LIMIT: u64 = 16 * 1024 * 1024;
/// The most rows a picture takes.
const PICTURE_ROWS: u16 = 40;

/// How documents open, render and refresh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocSettings {
    pub temporary_tabs: bool,
    pub graphics: bool,
    /// `COLORTERM` reports truecolor. Without it, and with no graphics
    /// protocol, Preview draws no half blocks: their RGB would come out in
    /// the wrong colours, so images show their text as with graphics off.
    pub truecolor: bool,
    pub timings: Timings,
    /// Source draws line numbers in a gutter.
    pub line_numbers: bool,
    /// Source wraps a Markdown file's long lines at words.
    pub word_wrap: bool,
}

impl Default for DocSettings {
    fn default() -> Self {
        Self {
            temporary_tabs: true,
            graphics: true,
            truecolor: true,
            timings: Timings::default(),
            line_numbers: true,
            word_wrap: true,
        }
    }
}

/// Why Preview draws no pictures: inline graphics are off, or the terminal
/// has no graphics protocol and does not report truecolor. None when it
/// draws them.
fn pictures_off(settings: &DocSettings, protocol: ratatui_image::picker::ProtocolType) -> Option<&'static str> {
    if !settings.graphics {
        Some("inline graphics are off; Ctrl+K w i shows them")
    } else if protocol == ratatui_image::picker::ProtocolType::Halfblocks && !settings.truecolor {
        Some("the terminal has no graphics protocol and does not report truecolor (COLORTERM)")
    } else {
        None
    }
}

/// What a read in flight is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pending {
    Document(DocKey),
    /// An image a document embeds, by its path on the host.
    Asset(DocKey, String),
    Diff(DocKey),
    /// An archive's listing or a PDF's or media file's preview.
    View(DocKey),
}

impl Pending {
    pub(super) fn key(&self) -> &DocKey {
        match self {
            Self::Document(key) | Self::Asset(key, _) | Self::Diff(key) | Self::View(key) => key,
        }
    }
}

/// What only documents use: the open documents, one per file per
/// workspace, their settings, and the reads asked for and not answered, by
/// request number.
#[derive(Default)]
pub struct Documents {
    docs: BTreeMap<DocKey, Document>,
    settings: DocSettings,
    reads: BTreeMap<u64, Pending>,
    /// The document Paste ran on, which the clipboard's text goes to once
    /// the host has read it.
    pasting: Option<DocKey>,
    /// Languages chosen with Set language…, by workspace and path: the
    /// syntax's name. Kept in client state.
    languages: BTreeMap<DocKey, String>,
    /// The files each project opened, newest first, at most
    /// [`RECENT_FILES`], by workspace and project ID. Kept in client state.
    recent: BTreeMap<(String, String), Vec<String>>,
    /// Where a document opened from a Find in files hit goes once its
    /// text is read: a line and a byte column, counted from 1.
    hits: BTreeMap<DocKey, (usize, usize)>,
}

/// How many files a project's recent list keeps.
pub const RECENT_FILES: usize = 20;

impl Documents {
    pub(super) fn all(&self) -> &BTreeMap<DocKey, Document> {
        &self.docs
    }

    pub(super) fn get(&self, key: &DocKey) -> Option<&Document> {
        self.docs.get(key)
    }

    pub(super) fn get_mut(&mut self, key: &DocKey) -> Option<&mut Document> {
        self.docs.get_mut(key)
    }

    pub(super) fn iter_mut(&mut self) -> impl Iterator<Item = (&DocKey, &mut Document)> {
        self.docs.iter_mut()
    }

    /// Opens a document, handing back one it replaces.
    pub(super) fn insert(&mut self, key: DocKey, doc: Document) -> Option<Document> {
        self.docs.insert(key, doc)
    }

    /// Closes a document and forgets the reads asked for it.
    pub(super) fn remove(&mut self, key: &DocKey) -> Option<Document> {
        self.reads.retain(|_, pending| pending.key() != key);
        self.docs.remove(key)
    }

    /// Forgets the reads asked for the documents `which` names.
    pub(super) fn forget_reads(&mut self, which: impl Fn(&DocKey) -> bool) {
        self.reads.retain(|_, pending| !which(pending.key()));
    }

    /// A document's cursor goes to a hit's line and byte column once its
    /// text is read.
    pub(super) fn go_when_read(&mut self, key: DocKey, line: usize, column: usize) {
        self.hits.insert(key, (line, column));
    }

    /// Where a document waiting for its text goes, now no longer waiting.
    pub(super) fn take_hit(&mut self, key: &DocKey) -> Option<(usize, usize)> {
        self.hits.remove(key)
    }

    /// Paste ran on `key`: the clipboard's text goes there.
    pub(super) fn paste_into(&mut self, key: DocKey) {
        self.pasting = Some(key);
    }

    /// The document waiting for the clipboard's text, now no longer waiting.
    pub(super) fn take_pasting(&mut self) -> Option<DocKey> {
        self.pasting.take()
    }

    /// The language chosen for a file, if any.
    pub(super) fn language(&self, key: &DocKey) -> Option<&str> {
        self.languages.get(key).map(String::as_str)
    }

    /// Chooses a file's language, or with none, detection by its name.
    pub(super) fn set_language(&mut self, key: DocKey, syntax: Option<String>) {
        match syntax {
            Some(syntax) => self.languages.insert(key, syntax),
            None => self.languages.remove(&key),
        };
    }

    /// Every file's chosen language.
    pub(super) fn languages(&self) -> &BTreeMap<DocKey, String> {
        &self.languages
    }

    /// A project opened a file: it goes to the front of its recent list.
    pub(super) fn opened(&mut self, project: (String, String), path: &str) {
        let recent = self.recent.entry(project).or_default();
        recent.retain(|known| known != path);
        recent.insert(0, path.to_string());
        recent.truncate(RECENT_FILES);
    }

    /// The files a project opened, newest first.
    pub(super) fn recent_files(&self, workspace: &str, project: &str) -> &[String] {
        self.recent.get(&(workspace.to_string(), project.to_string())).map_or(&[], Vec::as_slice)
    }

    /// Every project's recent files.
    pub(super) fn all_recent(&self) -> &BTreeMap<(String, String), Vec<String>> {
        &self.recent
    }

    /// Languages and recent files from client state.
    pub(super) fn keep(
        &mut self,
        languages: BTreeMap<DocKey, String>,
        recent: BTreeMap<(String, String), Vec<String>>,
    ) {
        self.languages = languages;
        self.recent = recent;
        for files in self.recent.values_mut() {
            files.truncate(RECENT_FILES);
        }
    }

    pub(super) fn settings(&self) -> &DocSettings {
        &self.settings
    }

    pub(super) fn set_settings(&mut self, settings: DocSettings) {
        self.settings = settings;
    }

    /// Turns inline graphics on or off: pictures already made, and the
    /// renderings in flight for them, are dropped.
    pub(super) fn toggle_graphics(&mut self) -> bool {
        self.settings.graphics = !self.settings.graphics;
        for doc in self.docs.values_mut() {
            doc.clear_pictures();
            for (what, (_, cancel)) in &doc.jobs {
                if matches!(what, For::Visual(_)) {
                    cancel.cancel();
                }
            }
            doc.jobs.retain(|what, _| !matches!(what, For::Visual(_)));
        }
        self.settings.graphics
    }
}

/// A document view on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub key: DocKey,
    pub presentation: Presentation,
    pub tab: u64,
    /// The view's header row, with the Source, Preview and Diff switch.
    pub header: Rect,
    /// Below the header, less the scrollbar's column at its right.
    pub area: Rect,
}

fn key_of(resource: &Resource) -> Option<DocKey> {
    match resource {
        Resource::File { workspace, path } => Some((workspace.clone(), path.clone())),
        _ => None,
    }
}

/// Quiet text: notes, placeholders, reasons.
fn muted(styles: &Styles) -> Style {
    styles.of(style::Role::TextMuted)
}

fn draw_line(line: Line<'_>, x: u16, y: u16, width: u16, buf: &mut Buffer) {
    line.render(Rect { x, y, width, height: 1 }, buf);
}

/// The job that highlights a document's text, unless it is under way or
/// made, or there are no colors. A language set for the file highlights it
/// again.
fn highlight_job(
    doc: &mut Document,
    key: &DocKey,
    text: &std::sync::Arc<str>,
    hint: &str,
    styles: &Styles,
) -> Option<Job> {
    if !styles.color() {
        return None;
    }
    let stamp = format!("{} {hint} {}", doc.generation, styles.stamp());
    let made = doc.source.as_ref().map(|made| made.stamp.clone());
    doc.job(key, For::Source, &stamp, made.as_deref(), || Work::Highlight {
        text: text.clone(),
        hint: hint.to_string(),
        styles: styles.clone(),
    })
}

fn signed(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl App {
    /// Whether Preview draws pictures in this terminal, with these
    /// settings: only then does the glyph check draw its picture and ask
    /// whether it shows (spec 022, Terminal checks 5).
    pub(super) fn pictures_drawn(&self) -> bool {
        pictures_off(self.documents().settings(), self.graphics().protocol_type()).is_none()
    }

    /// The terminal draws no images: Preview's pictures are half blocks.
    fn half_blocks(&self) -> bool {
        self.graphics().protocol_type() == ratatui_image::picker::ProtocolType::Halfblocks
    }

    /// How a view presents its document: as chosen, else Preview for
    /// Markdown and images and Source for the rest, data files included.
    /// A binary file has no Source: it shows in Preview (spec 023, Binary
    /// files 2).
    pub fn presentation_of(&self, resource: &Resource) -> Presentation {
        let binary =
            key_of(resource).is_some_and(|key| self.documents().get(&key).is_some_and(|doc| doc.binary(&key.1)));
        match self.panels().presentation.get(&resource.key()) {
            Some(Presentation::Source) if binary => Presentation::Preview,
            Some(chosen) => *chosen,
            None => match resource {
                Resource::File { path, .. } if !document::format_of(path).opens_in_preview() && !binary => {
                    Presentation::Source
                }
                _ => Presentation::Preview,
            },
        }
    }

    /// Opens a file's document: reveals its tab, or replaces this project's
    /// Temporary document tab in the group it routes to, or opens a new
    /// Temporary tab. Never replaces another project's tab, a Kept one or one
    /// shown across projects.
    pub fn open_document(&mut self, resource: Resource, home: Option<ProjectRef>) {
        // Find file lists it first in its project from now on.
        if let (Some(home), Resource::File { workspace, path }) = (&home, &resource)
            && home.workspace == *workspace
        {
            self.documents_mut().opened((home.workspace.clone(), home.project.clone()), path);
            self.mark_dirty();
        }
        if let Some(id) = self.panels().find(&resource) {
            if let Some(tab) = self.panels_mut().tab_mut(id)
                && tab.temporary
                && home.is_some()
                && tab.home.is_some()
                && tab.home != home
            {
                // Opened from a second project: it stays.
                tab.temporary = false;
            }
            self.open_resource(resource, Role::Document, home, None);
            return;
        }
        if !self.documents().settings().temporary_tabs {
            self.open_resource(resource, Role::Document, home, None);
            return;
        }
        let probe = Tab {
            id: 0,
            group: String::new(),
            role: Role::Document,
            home: home.clone(),
            across: false,
            view: resource.clone(),
            temporary: true,
        };
        let remembered = if self.layouts().remember_placement {
            self.panels().placement.get(&resource.key()).cloned()
        } else {
            None
        };
        let group = self.route_tab(&probe, remembered.as_deref());
        let replace = self
            .panels()
            .tabs
            .iter()
            .find(|tab| {
                tab.group == group
                    && tab.temporary
                    && tab.home == home
                    && !tab.across
                    && matches!(tab.view, Resource::File { .. })
            })
            .map(|tab| tab.id);
        let id = if let Some(id) = replace {
            if let Some(tab) = self.panels_mut().tab_mut(id) {
                tab.view = resource;
            }
            id
        } else {
            let id = self.panels_mut().open(&group, Role::Document, home, resource);
            if let Some(tab) = self.panels_mut().tab_mut(id) {
                tab.temporary = true;
            }
            id
        };
        self.mark_dirty();
        self.set_focus(Point { group, tab: Some(id) });
    }

    /// A Temporary tab becomes Kept.
    pub fn keep(&mut self, tab: u64) {
        if let Some(found) = self.panels_mut().tab_mut(tab)
            && found.temporary
        {
            found.temporary = false;
            self.mark_dirty();
        }
    }

    /// Switches a document view to Edit, Source, Preview or Diff, keeping
    /// the reading position between Source and Edit or Preview by source
    /// offset. Source and Edit have one cursor; Preview's own is carried
    /// over.
    pub fn present(&mut self, tab: u64, presentation: Presentation) {
        let Some(resource) = self.panels().tab(tab).map(|found| found.view.clone()) else { return };
        let Some(key) = key_of(&resource) else { return };
        let before = Showing::of(self.presentation_of(&resource), &key.1);
        self.relaid(&key);
        if let Some(doc) = self.documents_mut().get_mut(&key) {
            match (before, Showing::of(presentation, &key.1)) {
                // Edit's top goes with it to Diff too, and on from there.
                (Showing::Edit, Showing::Source | Showing::Diff) => {
                    if let Some(offset) = edit::top(doc) {
                        doc.show_source_offset(offset);
                    }
                }
                (Showing::Preview, Showing::Source) => {
                    if let Some(offset) = preview_top(doc) {
                        doc.show_source_offset(offset);
                    }
                    // Open source here: the cursor goes where Preview's was,
                    // or to the top when it was scrolled above it.
                    let top = doc.scroll(Presentation::Preview);
                    let offset = match preview_cursor(doc) {
                        Some((row, offset)) if row >= top => Some(offset),
                        _ => preview_top(doc),
                    };
                    if let Some(offset) = offset
                        && let Some(buffer) = doc.buffer.as_mut()
                    {
                        buffer.set_cursor(offset);
                        doc.reveal = true;
                    }
                }
                (Showing::Source, to) if to != Showing::Source => {
                    let top = doc.source_offset();
                    if to == Showing::Preview {
                        doc.anchor = top;
                        doc.pick = doc.buffer.as_ref().map(super::buffer::Buffer::cursor);
                    } else if document::format_of(&key.1) == Format::Markdown {
                        doc.anchor = top;
                    }
                }
                _ => {}
            }
        }
        self.panels_mut().presentation.insert(resource.key(), presentation);
        self.mark_dirty();
    }

    /// Lays a document in Edit out again now if its text has changed since:
    /// before its rows are read, by a key, the mouse or drawing.
    pub(super) fn relaid(&mut self, key: &DocKey) {
        if document::format_of(&key.1) != Format::Markdown {
            return;
        }
        let styles = self.styles().clone();
        if let Some(doc) = self.documents_mut().get_mut(key) {
            edit::relay(doc, &styles);
        }
    }

    /// What a document's view shows its file as.
    pub(super) fn showing(&self, key: &DocKey) -> Showing {
        let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
        Showing::of(self.presentation_of(&resource), &key.1)
    }

    /// Document views on screen, as last laid out.
    pub fn shown_documents(&self) -> Vec<Shown> {
        let mut shown = Vec::new();
        for (group, rect) in &self.arranged().groups {
            let Some(tab) = self.selected_tab(group) else { continue };
            let body = super::chrome::content(*rect);
            let view = &tab.view;
            let Some(key) = key_of(view) else { continue };
            if body.width == 0 || body.height < 2 {
                continue;
            }
            // Below its find bar, when it has one.
            let bar = self.find_rows(&key).min(body.height - 2);
            shown.push(Shown {
                presentation: self.presentation_of(view),
                tab: tab.id,
                header: Rect { height: 1, ..body },
                // Less the column its scrollbar takes.
                area: scrollbar::beside(Rect { y: body.y + 1 + bar, height: body.height - 1 - bar, ..body }).0,
                key,
            });
        }
        shown
    }

    /// The document under the pointer: scrolling it moves no focus.
    pub(super) fn document_at(&self, hit: Option<Hit>) -> Option<DocKey> {
        let resource = match hit? {
            Hit::View { tab, .. } | Hit::Doc { tab, .. } | Hit::Presentation { tab, .. } | Hit::Chip { tab, .. } => {
                self.panels().tab(tab)?.view.clone()
            }
            Hit::Content { group } => self.selected_tab(&group)?.view.clone(),
            _ => return None,
        };
        key_of(&resource)
    }

    /// Scrolls a document's current presentation; drawing clamps it.
    pub(super) fn scroll_document(&mut self, key: &DocKey, delta: isize) {
        let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
        let presentation = self.presentation_of(&resource);
        if let Some(doc) = self.documents_mut().get_mut(key) {
            let top = doc.scroll(presentation).saturating_add_signed(delta);
            doc.set_scroll(presentation, top);
        }
    }

    /// Scrolls a document sideways by `delta` cells: Source or Diff whole,
    /// and in Edit and Preview the code block or table on `row` when it is wider
    /// than the view. Drawing keeps each within its widest line.
    pub(super) fn scroll_document_sideways(&mut self, key: &DocKey, row: Option<usize>, delta: isize) {
        let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
        let presentation = self.presentation_of(&resource);
        let editing = Showing::of(presentation, &key.1) == Showing::Edit;
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        match presentation {
            Presentation::Preview if editing => {
                if let Some((block, _)) = row.and_then(|row| edit::block(doc, row)) {
                    let left = doc.block_hscroll.entry(block).or_insert(0);
                    *left = left.saturating_add_signed(delta);
                }
            }
            Presentation::Source => doc.hscroll = doc.hscroll.saturating_add_signed(delta),
            Presentation::Diff => doc.diff_hscroll = doc.diff_hscroll.saturating_add_signed(delta),
            Presentation::Preview => {
                let Some(rendered) = doc.rendered() else { return };
                let block = row
                    .and_then(|row| doc.laid_rows().get(row))
                    .and_then(|shown| rendered.pieces.get(shown.piece()))
                    .and_then(Piece::block)
                    .filter(|block| doc.wide().contains_key(block));
                if let Some(block) = block {
                    let left = doc.block_hscroll.entry(block).or_insert(0);
                    *left = left.saturating_add_signed(delta);
                }
            }
        }
    }

    /// Documents are being read or rendered: a snapshot waits for them.
    pub fn waiting_on_documents(&self) -> bool {
        !self.documents().reads.is_empty() || self.docs().values().any(|doc| !doc.jobs.is_empty())
    }

    /// The earliest Following file refresh due.
    pub fn refresh_due(&self) -> Option<Instant> {
        self.docs()
            .values()
            .filter(|doc| doc.reading.is_none())
            .filter_map(|doc| doc.refresh.due(&self.documents().settings().timings))
            .min()
    }

    /// A file's location, repository and host separator, from the rows.
    fn locate(&self, key: &DocKey) -> Option<(Location, Option<Id>, char)> {
        let space = self.workspace(&key.0)?;
        let (root, segments) = places::locate(space, &key.1)?;
        let location = Location {
            workspace_id: space.workspace_id.clone(),
            root_id: root.id.clone(),
            segments: segments.iter().map(Name::utf8).collect(),
        };
        let repository = field(root, "repositoryId").and_then(|id| Id::new(id).ok());
        Some((location, repository, places::separator(root)))
    }

    fn request(&mut self, pending: Pending) -> u64 {
        let request = self.new_request();
        self.documents_mut().reads.insert(request, pending);
        request
    }

    /// Brings documents in line with the views, after a draw.
    pub(super) fn reconcile_documents(&mut self, effects: &mut Vec<Effect>) {
        let wanted: BTreeSet<DocKey> = self.panels().tabs.iter().filter_map(|tab| key_of(&tab.view)).collect();
        let index_of = |app: &Self, name: &str| app.workspaces().iter().position(|space| space.name == name);
        // A scratch outlives its tab, hidden in its Scratch group, until discarded.
        let gone: Vec<DocKey> = self
            .docs()
            .iter()
            .filter(|(key, doc)| !wanted.contains(*key) && (doc.scratch.is_none() || doc.discarded))
            .map(|(key, _)| key.clone())
            .collect();
        for key in gone {
            let Some(mut doc) = self.documents_mut().remove(&key) else { continue };
            doc.cancel_all();
            if doc.watched
                && let (Some(location), Some(index)) = (doc.location, index_of(self, &key.0))
            {
                effects.push(Effect::Link(index, Command::Files(FileCommand::Unwatch(location))));
            }
        }
        let shown = self.shown_documents();
        let read_only = self.recovery().read_only();
        for key in wanted {
            // A scratch is only ever what its record restored or New scratch made.
            if document::is_scratch(&key.1) && !self.docs().contains_key(&key) {
                continue;
            }
            let located = self.locate(&key);
            let known = self.workspace(&key.0).is_some_and(super::model::Workspace::known);
            let live = self.workspace(&key.0).is_some_and(super::model::Workspace::live);
            let Some(index) = index_of(self, &key.0) else { continue };
            let due_by = self.now();
            let timings = self.documents().settings().timings;
            let on_screen = shown.iter().any(|view| view.key == key);
            let doc = self.documents_mut().docs.entry(key.clone()).or_insert_with(|| {
                let mut doc = Document::new('/');
                doc.read_only.clone_from(&read_only);
                doc
            });
            // A daemon's settings file is read through its own method, again
            // on every connection and when the daemon says it changed.
            if document::is_settings(&key.1) {
                if !live {
                    continue;
                }
                if !doc.watched {
                    doc.watched = true;
                    doc.recheck = true;
                }
                if doc.reading.is_some() || !doc.recheck {
                    continue;
                }
                doc.recheck = false;
                let known = doc.content.as_ref().map(|content| content.version.sha256);
                let request = self.request(Pending::Document(key.clone()));
                if let Some(doc) = self.documents_mut().get_mut(&key) {
                    doc.reading = Some(request);
                }
                effects.push(Effect::Link(index, Command::ReadSettings { request, known }));
                continue;
            }
            // A draft with no location has no file to find.
            if doc.location.is_none() && doc.scratch.is_none() {
                match located {
                    Some((location, repository, separator)) => {
                        doc.location = Some(location);
                        doc.repository = repository;
                        doc.separator = separator;
                        doc.problem = None;
                        doc.unshown = None;
                    }
                    None if known => {
                        doc.problem = Some(format!("{} is not under a registered root of {}", key.1, key.0));
                        doc.unshown = None;
                    }
                    None => {}
                }
            }
            let Some(location) = doc.location.clone() else { continue };
            if !live {
                continue;
            }
            // A new file's draft has no file to watch until its save creates
            // it, nor a deleted one until Save restores it.
            if doc.deleted {
                continue;
            }
            if !doc.watched && !doc.new_file {
                doc.watched = true;
                doc.recheck = true;
                effects.push(Effect::Link(index, Command::Files(FileCommand::Watch(location.clone()))));
            }
            // An archive, PDF or media file is never read: the daemon lists
            // it or makes its preview once a view shows it, at its size.
            if doc.reading.is_some() || document::format_of(&key.1).remote() {
                continue;
            }
            // Hidden documents wait until they are shown.
            let due = on_screen && doc.refresh.due(&timings).is_some_and(|due| due <= due_by);
            if doc.recheck || due {
                // A refresh, or a read that takes in waiting changes, starts
                // the minimum interval; opening or rechecking alone does not.
                if due || doc.refresh.pending() {
                    doc.refresh.attempt(due_by);
                }
                doc.recheck = false;
                let known = doc.content.as_ref().map(|content| content.version.sha256);
                let request = self.request(Pending::Document(key.clone()));
                if let Some(doc) = self.documents_mut().get_mut(&key) {
                    doc.reading = Some(request);
                }
                let read = FileCommand::Read { request, file: location, known, limit: TEXT_LIMIT };
                effects.push(Effect::Link(index, Command::Files(read)));
            }
        }
        for view in shown {
            self.remote_read(&view, effects);
            self.render_jobs(&view, effects);
            if view.presentation == Presentation::Diff {
                self.diff_read(&view, effects);
            }
        }
    }

    /// The renderings a view on screen needs, and the images its Preview
    /// embeds.
    fn render_jobs(&mut self, view: &Shown, effects: &mut Vec<Effect>) {
        let styles = self.styles().clone();
        let off = pictures_off(self.documents().settings(), self.graphics().protocol_type());
        let picker = Box::new(self.graphics().clone());
        let protocol = format!("{:?} {:?}", self.graphics().protocol_type(), self.graphics().font_size());
        let format = document::format_of(&view.key.1);
        let hint = self.hint(&view.key);
        let ascii = self.glyphs().set() == GlyphSet::Ascii;
        let glyphs = self.glyphs().clone();
        let noted = off.is_none() && self.half_blocks();
        let (width, height) = (view.area.width, view.area.height);
        let cols = width.saturating_sub(2).max(1);
        let rows = height.saturating_sub(1).clamp(1, PICTURE_ROWS);
        // Where each embedded image is, worked out before the document is borrowed.
        let embeds: Vec<Embed> = self
            .docs()
            .get(&view.key)
            .and_then(Document::rendered)
            .map(|rendered| {
                rendered
                    .pieces
                    .iter()
                    .filter_map(|piece| match piece {
                        Piece::Visual(visual) => Some(visual.embed.clone()),
                        Piece::Line(_) => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let separator = self.documents().get(&view.key).map_or('/', |doc| doc.separator);
        let places: Vec<Result<(String, Location), String>> = embeds
            .iter()
            .map(|embed| match embed {
                Embed::Image { dest, .. } => self.asset_place(&view.key, dest, separator),
                Embed::Mermaid { .. } => Err(String::new()),
            })
            .collect();
        let Some(doc) = self.documents_mut().get_mut(&view.key) else { return };
        // A new file's draft has text and no content read yet; an archive,
        // PDF or media file has none, only what the daemon made of it.
        let content = doc.content.clone();
        let Some(text) = doc.text().cloned().or_else(|| format.remote().then(|| std::sync::Arc::from(""))) else {
            return;
        };
        let binary = doc.binary(&view.key.1);
        let generation = doc.generation;
        let key = &view.key;
        let mut jobs: Vec<Job> = Vec::new();
        let mut reads: Vec<(String, Location)> = Vec::new();
        match (view.presentation, format) {
            (Presentation::Preview, Format::Markdown) => {
                // What is open in Edit is highlighted as in Source.
                if !binary {
                    jobs.extend(highlight_job(doc, key, &text, &hint, &styles));
                }
                let stamp = edit::stamp(generation, width, &styles);
                let made = doc.preview().map(|made| made.stamp.clone());
                jobs.extend(doc.job(key, For::Preview, &stamp, made.as_deref(), || Work::Markdown {
                    text,
                    width,
                    styles: styles.clone(),
                }));
                let stamp = format!("{cols}x{rows} {protocol}");
                let typed = edit::typed_in(doc);
                for (embed, place) in embeds.into_iter().zip(places) {
                    let visual = visual_key(&embed);
                    if let Some(off) = off {
                        doc.set_picture(visual, "off".into(), Slot::Failed(off.to_string()));
                        continue;
                    }
                    // Drawn again once the cursor leaves it.
                    if typed.contains(&visual) {
                        continue;
                    }
                    doc.redrawing(&embed);
                    let made = doc.picture(&visual).map(|(stamp, _)| stamp.clone());
                    match embed {
                        Embed::Mermaid { source } => {
                            let picker = picker.clone();
                            jobs.extend(doc.job(key, For::Visual(visual), &stamp, made.as_deref(), || Work::Mermaid {
                                source,
                                cols,
                                rows,
                                picker,
                            }));
                        }
                        Embed::Image { .. } => match place {
                            Err(reason) => {
                                doc.set_picture(visual, "never".into(), Slot::Failed(reason));
                            }
                            Ok((host, location)) => match doc.assets.get(&host) {
                                None => reads.push((host, location)),
                                Some(Asset::Reading(_)) => {}
                                Some(Asset::Failed(reason)) => {
                                    let reason = reason.clone();
                                    doc.set_picture(visual, "never".into(), Slot::Failed(reason));
                                }
                                Some(Asset::Ready(bytes)) => {
                                    let (bytes, picker) = (bytes.clone(), picker.clone());
                                    let svg = document::format_of(&host) == Format::Image { svg: true };
                                    jobs.extend(doc.job(key, For::Visual(visual), &stamp, made.as_deref(), || {
                                        Work::Image { bytes, svg, cols, rows, picker }
                                    }));
                                }
                            },
                        },
                    }
                }
            }
            (Presentation::Preview, Format::Data) => {
                if let Some(syntax) = data::Syntax::of(&key.1)
                    && !binary
                    && text.len() <= data::FORMAT_LIMIT
                {
                    let folds = data::stamp(&doc.folded);
                    let stamp = format!("{generation} {width} {folds} {ascii} {}", styles.stamp());
                    let made = doc.preview().map(|made| made.stamp.clone());
                    let folded = doc.folded.clone();
                    jobs.extend(doc.job(key, For::Preview, &stamp, made.as_deref(), || Work::Data {
                        text,
                        syntax,
                        folded,
                        ascii,
                        width,
                        styles: styles.clone(),
                    }));
                }
            }
            (Presentation::Preview, Format::Table) => {
                if let Some(delimiter) = table::Delimiter::of(&key.1)
                    && !binary
                    && text.len() <= data::FORMAT_LIMIT
                {
                    let stamp = format!("{generation} {width} {ascii} {}", styles.stamp());
                    let made = doc.preview().map(|made| made.stamp.clone());
                    jobs.extend(doc.job(key, For::Preview, &stamp, made.as_deref(), || Work::Table {
                        text,
                        delimiter,
                        ascii,
                        width,
                        styles: styles.clone(),
                    }));
                }
            }
            (Presentation::Preview, Format::Archive) => {
                if let Some(Remote::Archive(listing)) = &doc.remote {
                    let folds = data::stamp(&doc.folded);
                    let set = glyphs.set();
                    let stamp = format!("{generation} {width} {folds} {set:?} {}", styles.stamp());
                    let made = doc.preview().map(|made| made.stamp.clone());
                    let (listing, folded) = (listing.clone(), doc.folded.clone());
                    jobs.extend(doc.job(key, For::Preview, &stamp, made.as_deref(), || Work::Archive {
                        listing,
                        folded,
                        glyphs,
                        width,
                        styles: styles.clone(),
                    }));
                }
            }
            (Presentation::Preview, format) if media::pictured(format) => {
                // The daemon's image, fitted to the rows above the details.
                let visual = "document".to_string();
                if let Some(off) = off {
                    doc.set_picture(visual, "off".into(), Slot::Failed(off.to_string()));
                } else if let Some(Remote::Preview(preview)) = &doc.remote
                    && let Some(png) = &preview.image
                {
                    let rows = media::picture_rows(height, noted);
                    let stamp = format!("{generation} {width}x{rows} {protocol}");
                    let made = doc.picture(&visual).map(|(stamp, _)| stamp.clone());
                    let bytes = png.clone();
                    jobs.extend(doc.job(key, For::Visual(visual), &stamp, made.as_deref(), || Work::Image {
                        bytes,
                        svg: false,
                        cols: width,
                        rows,
                        picker,
                    }));
                }
            }
            (Presentation::Preview, Format::Image { svg }) => {
                let visual = "document".to_string();
                if let Some(off) = off {
                    doc.set_picture(visual, "off".into(), Slot::Failed(off.to_string()));
                } else {
                    let stamp = format!("{generation} {width}x{height} {protocol}");
                    let made = doc.picture(&visual).map(|(stamp, _)| stamp.clone());
                    let bytes = content.map(|content| content.bytes).unwrap_or_default();
                    jobs.extend(doc.job(key, For::Visual(visual), &stamp, made.as_deref(), || Work::Image {
                        bytes,
                        svg,
                        cols: width,
                        rows: height,
                        picker,
                    }));
                }
            }
            (Presentation::Diff, _) => {
                if let Some(Made { stamp, value: Ok(patch) }) = &doc.patch {
                    let (stamp, text) = (diff_stamp(stamp, &styles, &hint), patch.text.clone());
                    let made = doc.diff.as_ref().map(|made| made.stamp.clone());
                    jobs.extend(doc.job(key, For::Diff, &stamp, made.as_deref(), || Work::Diff {
                        patch: text,
                        hint,
                        styles: styles.clone(),
                    }));
                }
            }
            _ => {
                if !binary {
                    jobs.extend(highlight_job(doc, key, &text, &hint, &styles));
                }
            }
        }
        effects.extend(jobs.into_iter().map(|job| Effect::Render(Box::new(job))));
        let Some(index) = self.workspaces().iter().position(|space| space.name == view.key.0) else { return };
        if !self.workspaces()[index].live() {
            return;
        }
        for (host, location) in reads {
            let request = self.request(Pending::Asset(view.key.clone(), host.clone()));
            if let Some(doc) = self.documents_mut().get_mut(&view.key) {
                doc.assets.insert(host, Asset::Reading(request));
            }
            let read = FileCommand::Read { request, file: location, known: None, limit: IMAGE_LIMIT };
            effects.push(Effect::Link(index, Command::Files(read)));
        }
    }

    /// Where an image a document embeds is: its host path and location in
    /// the document's workspace, or why it is not read.
    fn asset_place(&self, key: &DocKey, dest: &str, separator: char) -> Result<(String, Location), String> {
        if document::external(dest) {
            return Err("an external image; it is never fetched by itself".into());
        }
        let host =
            document::resolve(&key.1, dest, separator).ok_or_else(|| format!("{dest} points above the host's root"))?;
        let space = self.workspace(&key.0).ok_or("the workspace is gone")?;
        let (root, segments) = places::locate(space, &host)
            .ok_or_else(|| format!("{host} is not under a registered root of {}", key.0))?;
        let location = Location {
            workspace_id: space.workspace_id.clone(),
            root_id: root.id.clone(),
            segments: segments.iter().map(Name::utf8).collect(),
        };
        Ok((host, location))
    }

    /// Reads a shown Diff's patch when its target, the file or the
    /// repository moved.
    fn diff_read(&mut self, view: &Shown, effects: &mut Vec<Effect>) {
        let Some(index) = self.workspaces().iter().position(|space| space.name == view.key.0) else { return };
        let space = &self.workspaces()[index];
        if !space.live() {
            return;
        }
        let Some(doc) = self.documents().get(&view.key) else { return };
        let (Some(repository), Some(location)) = (doc.repository.clone(), doc.location.clone()) else { return };
        let revision = doc.version().map_or("-", |version| version.revision.as_str());
        let moved = space.row("repository", &repository).map_or("-", |row| row.revision.as_str());
        let stamp = format!("{} {revision} {moved}", doc.diff_target.param());
        let have = doc.patch.as_ref().is_some_and(|made| made.stamp == stamp);
        let asked = doc.diffing.as_ref().is_some_and(|(_, asked)| *asked == stamp);
        if have || asked {
            return;
        }
        let target = doc.diff_target.param();
        let request = self.request(Pending::Diff(view.key.clone()));
        if let Some(doc) = self.documents_mut().get_mut(&view.key) {
            doc.diffing = Some((request, stamp));
        }
        let read = FileCommand::Diff { request, repository, file: location, target, limit: DIFF_LIMIT };
        effects.push(Effect::Link(index, Command::Files(read)));
    }

    /// A file read came back.
    pub(super) fn read_done(&mut self, request: u64, outcome: Result<Fetched, String>) {
        match self.documents_mut().reads.remove(&request) {
            Some(Pending::Document(key)) => {
                let editing = self.showing(&key) == Showing::Edit;
                let (styles, height) = (self.styles().clone(), self.view_height(&key));
                let Some(doc) = self.documents_mut().get_mut(&key) else { return };
                if doc.reading != Some(request) {
                    return;
                }
                doc.reading = None;
                if doc.state == State::Editing {
                    candidate(doc, outcome);
                    self.read_for_save(&key);
                    return;
                }
                match outcome {
                    Ok(Fetched::Same(version)) => {
                        doc.stale = None;
                        if let Some(content) = &mut doc.content {
                            content.confirmed(version);
                        }
                    }
                    // Following file: the new text replaces the shown text.
                    Ok(Fetched::Bytes(version, bytes)) => {
                        if editing {
                            edit::relay(doc, &styles);
                        }
                        let held = if editing { edit::held(doc, height) } else { None };
                        let top = held.map(edit::Held::offset).or_else(|| top_of(doc, &key.1));
                        doc.publish(Content::new(version, bytes), top);
                        if let Some(held) = held {
                            let moved = doc.anchor.take();
                            edit::relay(doc, &styles);
                            held.keep(doc, moved);
                        }
                    }
                    Ok(Fetched::TooLarge(version)) => {
                        doc.content = None;
                        let reason = Reason::TooLarge { bytes: version.length.0, limit: TEXT_LIMIT };
                        doc.problem = Some(reason.text());
                        doc.unshown = Some(reason);
                    }
                    Err(reason) if doc.content.is_some() => doc.stale = Some(format!("not refreshed: {reason}")),
                    Err(reason) => {
                        doc.problem = Some(format!("it could not be read: {reason}"));
                        doc.unshown = Some(Reason::Unreadable(reason));
                    }
                }
                if self.docs().get(&key).is_some_and(|doc| doc.text().is_some())
                    && let Some((line, column)) = self.documents_mut().take_hit(&key)
                {
                    self.go_to_hit(&key, line, column);
                }
                self.read_for_save(&key);
            }
            Some(Pending::Asset(key, host)) => {
                let Some(doc) = self.documents_mut().get_mut(&key) else { return };
                let asset = match outcome {
                    Ok(Fetched::Bytes(_, bytes)) => Asset::Ready(std::sync::Arc::new(bytes)),
                    Ok(Fetched::TooLarge(version)) => Asset::Failed(format!(
                        "the image is {} bytes, past the {} MiB image limit",
                        version.length.0,
                        IMAGE_LIMIT / 1024 / 1024
                    )),
                    Ok(Fetched::Same(_)) => Asset::Failed("the image could not be read".into()),
                    Err(reason) => Asset::Failed(format!("{host} could not be read: {reason}")),
                };
                doc.assets.insert(host, asset);
            }
            Some(Pending::Diff(_) | Pending::View(_)) | None => {}
        }
    }

    /// Asks the daemon for what a shown archive, PDF or media file's
    /// Preview draws, never reading the file: when opened, reconnected,
    /// asked or due, and for a PDF or video when the view's size moved
    /// from the one last asked for. A refresh at the same size names the
    /// digest it has, so an unchanged file is not made again.
    fn remote_read(&mut self, view: &Shown, effects: &mut Vec<Effect>) {
        let format = document::format_of(&view.key.1);
        if !format.remote() || view.presentation != Presentation::Preview {
            return;
        }
        let Some(index) = self.workspaces().iter().position(|space| space.name == view.key.0) else { return };
        if !self.workspaces()[index].live() {
            return;
        }
        let noted =
            pictures_off(self.documents().settings(), self.graphics().protocol_type()).is_none() && self.half_blocks();
        let font = self.graphics().font_size();
        let rows = media::picture_rows(view.area.height, noted);
        let (width, height) = media::pixels(view.area.width, rows, (font.width, font.height));
        let size = media::pictured(format).then_some((width, height));
        let (now, timings) = (self.now(), self.documents().settings().timings);
        let Some(doc) = self.documents_mut().get_mut(&view.key) else { return };
        let Some(location) = doc.location.clone() else { return };
        if doc.reading.is_some() || doc.deleted || !doc.watched {
            return;
        }
        let due = doc.refresh.due(&timings).is_some_and(|due| due <= now);
        let resized = size.is_some() && doc.asked != size;
        if !(doc.recheck || due || resized) {
            return;
        }
        if due || doc.refresh.pending() {
            doc.refresh.attempt(now);
        }
        doc.recheck = false;
        let known = doc.remote.as_ref().filter(|_| !resized).map(|remote| remote.version().sha256);
        doc.asked = size;
        let what = if format == Format::Archive { View::Archive } else { View::Preview { width, height } };
        let request = self.request(Pending::View(view.key.clone()));
        if let Some(doc) = self.documents_mut().get_mut(&view.key) {
            doc.reading = Some(request);
        }
        effects.push(Effect::Link(index, Command::Files(FileCommand::View { request, file: location, known, what })));
    }

    /// What the daemon made of an archive, PDF or media file came back: a
    /// new listing or preview replaces the shown one; a missing tool or a
    /// failure draws the fallback saying so, or marks what is shown stale.
    pub(super) fn viewed(&mut self, request: u64, outcome: Result<Viewed, Unviewed>) {
        let Some(Pending::View(key)) = self.documents_mut().reads.remove(&request) else { return };
        let Some(doc) = self.documents_mut().get_mut(&key) else { return };
        if doc.reading != Some(request) {
            return;
        }
        doc.reading = None;
        let made = match outcome {
            Ok(Viewed::Same(version)) => {
                doc.stale = None;
                if let Some(remote) = &mut doc.remote {
                    remote.set_version(version);
                }
                return;
            }
            Ok(Viewed::Archive(listing)) => Remote::Archive(std::sync::Arc::new(listing)),
            Ok(Viewed::Preview(version, previewed)) => Remote::Preview(Box::new(document::Previewed {
                version,
                details: previewed.details,
                image: previewed.image.map(std::sync::Arc::new),
            })),
            Err(why) => {
                let reason = match why {
                    Unviewed::Missing(tool) => Reason::Missing { tool, workspace: key.0.clone() },
                    Unviewed::Failed(reason) => Reason::Unreadable(reason),
                };
                if doc.remote.is_some() {
                    doc.stale = Some(format!("not refreshed: {}", reason.text()));
                } else {
                    doc.problem = Some(reason.text());
                    doc.unshown = Some(reason);
                }
                return;
            }
        };
        doc.remote = Some(made);
        doc.generation += 1;
        doc.problem = None;
        doc.unshown = None;
        doc.stale = None;
    }

    /// A diff read came back.
    pub(super) fn diff_done(&mut self, request: u64, outcome: Result<DiffText, String>) {
        let Some(Pending::Diff(key)) = self.documents_mut().reads.remove(&request) else { return };
        let Some(doc) = self.documents_mut().get_mut(&key) else { return };
        let Some((asked, stamp)) = doc.diffing.take() else { return };
        if asked != request {
            doc.diffing = Some((asked, stamp));
            return;
        }
        let value =
            outcome.map(|diff| Patch { text: diff.text.into(), binary: diff.binary, untracked: diff.untracked });
        doc.patch = Some(Made { stamp, value });
    }

    /// A read for a queued Save came back. When it confirmed the base, the
    /// base has this connection's revision and the save is sent at the next
    /// reconcile; when the file changed, or could not be read, nothing is
    /// sent and the draft is kept.
    fn read_for_save(&mut self, key: &DocKey) {
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        if doc.queued.is_none() || doc.content.as_ref().is_some_and(|content| !content.outdated) {
            return;
        }
        doc.queued = None;
        let file = name_of(&key.1);
        let text = if doc.changed {
            format!("{file} changed on the server, so nothing was written; your draft is kept · Review changes")
        } else {
            let reason = doc.stale.clone().or_else(|| doc.problem.clone()).unwrap_or_default();
            format!("{file} was not saved: it could not be read again ({reason}); your draft is kept")
        };
        self.notify(text);
    }

    /// News of a watched file: a change starts the refresh timing; a
    /// resync watches again and rechecks. Focus never moves.
    pub(super) fn file_news(&mut self, workspace: &str, file: &Location, news: &FileNews) {
        let now = self.now();
        for ((name, _), doc) in &mut self.documents_mut().docs {
            if name != workspace || doc.location.as_ref() != Some(file) {
                continue;
            }
            match news {
                FileNews::Changed => doc.refresh.changed(now),
                // Handled below, once the loop lets go of the documents.
                FileNews::Renamed(_) | FileNews::Deleted => {}
                FileNews::Resync(reason) => {
                    doc.watched = false;
                    doc.stale = Some(format!("the watch ended ({reason}); checking again"));
                }
                FileNews::Failed(reason) => doc.stale = Some(format!("not watched ({reason}); Refresh now reads it")),
            }
        }
        let path = self
            .docs()
            .iter()
            .find(|((name, _), doc)| name == workspace && doc.location.as_ref() == Some(file))
            .map(|((_, path), doc)| (path.clone(), doc.separator));
        let Some((path, separator)) = path else { return };
        match news {
            FileNews::Renamed(to) => {
                let segments: Vec<String> = to.segments.iter().map(|name| name.value.clone()).collect();
                let moved =
                    self.workspace(workspace).and_then(|space| host_path(space.row("root", &to.root_id)?, &segments));
                match moved {
                    Some(moved) => {
                        self.follow((workspace, &path), (workspace, &moved), separator);
                        self.notify(format!("{} was renamed or moved on its host; its tab follows it", name_of(&path)));
                    }
                    None => self.mark_deleted(workspace, &path, separator),
                }
            }
            FileNews::Deleted => {
                self.mark_deleted(workspace, &path, separator);
                self.notify(format!("{} was deleted on its host; its text is kept · Save restores it", name_of(&path)));
            }
            _ => {}
        }
    }

    /// A workspace daemon's settings changed, or were read at connect: its
    /// settings file's document is read again. A draft meets the change as
    /// a file's draft does, the server's text kept for Review.
    pub(super) fn settings_changed(&mut self, workspace: &str) {
        if let Some(doc) = self.documents_mut().get_mut(&(workspace.to_string(), document::SETTINGS.to_string())) {
            doc.recheck = true;
        }
    }

    /// A workspace's connection went: its watches and reads went with it.
    /// Revisions read on it may not hold on the next one, and a Save
    /// waiting for a read is dropped, the draft kept.
    pub(super) fn documents_lost(&mut self, workspace: &str) {
        self.documents_mut().reads.retain(|_, pending| pending.key().0 != workspace);
        let mut dropped = None;
        for ((name, path), doc) in &mut self.documents_mut().docs {
            if name != workspace {
                continue;
            }
            doc.watched = false;
            doc.reading = None;
            doc.diffing = None;
            doc.assets.retain(|_, asset| !matches!(asset, Asset::Reading(_)));
            if doc.content.is_some() || doc.remote.is_some() {
                doc.stale = Some("the workspace is not connected".into());
            }
            for content in [&mut doc.content, &mut doc.server].into_iter().flatten() {
                content.outdated = true;
            }
            if doc.queued.take().is_some() {
                dropped = Some(name_of(path).to_string());
            }
        }
        if let Some(file) = dropped {
            self.notify(format!(
                "{file} was not saved: {workspace} went away before it was read again; your draft is kept"
            ));
        }
    }

    /// A render job finished.
    pub fn rendered(&mut self, done: Done) {
        let key = done.doc.clone();
        let editing = document::format_of(&key.1) == Format::Markdown;
        let height = self.view_height(&key);
        if let Some(doc) = self.documents_mut().get_mut(&key) {
            // Laid out at another width, Edit keeps its top; at the same, as
            // after typing, the cursor's row, and so when a picture takes
            // other rows than what stood in for it.
            let width = |doc: &Document| doc.rendered().map(|rendered| rendered.width);
            let (top, before) = (if editing { edit::top(doc) } else { None }, width(doc));
            let held = if editing && doc.anchor.is_none() { edit::held(doc, height) } else { None };
            let pictured = matches!(done.what, For::Visual(_));
            let laid_out = doc.finished(done);
            if (pictured || laid_out)
                && width(doc) == before
                && let Some(held) = held
            {
                held.keep(doc, None);
            } else if laid_out && doc.anchor.is_none() {
                doc.anchor = top;
            }
            settle(doc, editing);
            if laid_out {
                self.find_relaid(&key);
            }
        }
    }

    /// What a tab's switch calls a presentation of its document.
    pub(super) fn presentation_label(&self, tab: u64, presentation: Presentation) -> &'static str {
        let path = match self.panels().tab(tab).map(|found| &found.view) {
            Some(Resource::File { path, .. }) => path.as_str(),
            _ => "",
        };
        presentation.label(path)
    }

    /// Why a tab's document cannot be shown as `presentation` now, if it
    /// cannot: the reason its command would give.
    pub fn switch_unavailable(&self, tab: u64, presentation: Presentation) -> Option<String> {
        let Some(Resource::File { workspace, path }) = self.panels().tab(tab).map(|found| &found.view) else {
            return Some("not a document".into());
        };
        let cmd = match presentation {
            Presentation::Preview if document::format_of(path) == Format::Markdown => super::commands::Cmd::ShowEdit,
            Presentation::Source => super::commands::Cmd::ShowSource,
            Presentation::Preview => super::commands::Cmd::ShowPreview,
            Presentation::Diff => super::commands::Cmd::ShowDiff,
        };
        let item = super::commands::Item::File { workspace: workspace.clone(), path: path.clone() };
        self.check(cmd, &super::commands::Target { item, tab: Some(tab), group: None }).err()
    }

    /// Draws the presentation row's segmented control after a one-cell
    /// margin: ` icon Source │ icon Preview │ icon Diff `, for a Markdown
    /// file ` icon Edit │ icon Source │ icon Diff `, on
    /// `surface.selected`'s ground. The active segment is filled with the
    /// accent in the focused group and with `text.soft` in another; a
    /// hovered one lights up, an unavailable one is in `text.disabled` (its
    /// reason on hover). `compact`, it has no icons. Returns where it ends.
    fn draw_switch(&mut self, key: &DocKey, tab: u64, body: Rect, compact: bool, buf: &mut Buffer) -> u16 {
        let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
        let presentation = self.presentation_of(&resource);
        let group = self.panels().tab(tab).map(|found| found.group.clone()).unwrap_or_default();
        let focused = group == self.focus();
        let separator = if self.glyphs().set() == GlyphSet::Ascii { "|" } else { "│" };
        let end = body.right();
        let mut x = body.x.saturating_add(1).min(end);
        let put = |x: &mut u16, text: &str, style: Style, buf: &mut Buffer| -> Option<Rect> {
            let width = u16::try_from(super::glyphs::width(text)).unwrap_or(u16::MAX).min(end.saturating_sub(*x));
            if width == 0 {
                return None;
            }
            buf.set_stringn(*x, body.y, text, usize::from(width), style);
            let rect = Rect { x: *x, y: body.y, width, height: 1 };
            *x += width;
            Some(rect)
        };
        let styles = self.styles().clone();
        let ground = styles.ground(style::Role::SurfaceSelected);
        for (index, choice) in Presentation::segments(&key.1).into_iter().enumerate() {
            if index > 0 {
                put(&mut x, separator, ground.patch(muted(&styles)), buf);
            }
            let label = self.segment_label(&key.1, choice, compact);
            let width = u16::try_from(super::glyphs::width(&label)).unwrap_or(u16::MAX);
            let rect = Rect { x, y: body.y, width, height: 1 };
            let style = if choice == presentation && focused {
                styles.of(style::Role::TabActive)
            } else if choice == presentation {
                styles.filled(style::Role::TextSoft).add_modifier(Modifier::BOLD)
            } else if self.switch_unavailable(tab, choice).is_some() {
                ground.patch(styles.of(style::Role::TextDisabled))
            } else if self.hovering(rect) {
                ground.patch(styles.of(style::Role::SurfaceHover)).patch(styles.of(style::Role::Text))
            } else {
                ground.patch(styles.of(style::Role::Text))
            };
            let Some(rect) = put(&mut x, &label, style, buf) else { break };
            let hit = Hit::Presentation { group: group.clone(), tab, presentation: choice };
            self.record([(rect, hit)]);
        }
        x
    }

    /// A segment's text: ` icon Label `, or ` Label ` when `compact`.
    fn segment_label(&self, path: &str, choice: Presentation, compact: bool) -> String {
        if compact {
            return format!(" {} ", choice.label(path));
        }
        let icon = self.glyphs().get(match choice {
            Presentation::Source => Glyph::Source,
            Presentation::Preview => Glyph::Preview,
            Presentation::Diff => Glyph::Diff,
        });
        format!(" {icon} {} ", choice.label(path))
    }

    /// The cells the presentation control takes, its separators included.
    fn switch_width(&self, path: &str, compact: bool) -> usize {
        let segments = Presentation::segments(path);
        let labels: usize =
            segments.iter().map(|choice| super::glyphs::width(&self.segment_label(path, *choice, compact))).sum();
        labels + segments.len() - 1
    }

    /// What the presentation row shows at its right, in order: the
    /// language chip; the encoding and line ending, only when they are not
    /// UTF-8 and LF; and in Source and Edit the cursor's `line:column`.
    /// The language chip and the position open Set language… and Go to
    /// line….
    pub fn document_facts(&self, key: &DocKey, presentation: Presentation) -> Vec<(Option<Chip>, String)> {
        let Some(doc) = self.documents().get(key) else { return Vec::new() };
        let binary = doc.binary(&key.1);
        let language = match document::format_of(&key.1) {
            Format::Archive => "Archive".to_string(),
            Format::Pdf => "PDF".to_string(),
            Format::Video => "Video".to_string(),
            Format::Audio => "Audio".to_string(),
            _ if binary => "Binary".to_string(),
            Format::Image { svg: false } => "Image".to_string(),
            _ => super::highlight::syntax_for(&self.hint(key))
                .map_or_else(|| super::highlight::PLAIN.to_string(), |syntax| syntax.name.clone()),
        };
        let mut facts = vec![(Some(Chip::Language), language)];
        let lossy = doc.content.as_ref().is_some_and(|content| content.lossy);
        let crlf = match &doc.buffer {
            Some(buffer) => buffer.newline() == "\r\n",
            None => doc.text().is_some_and(|text| text.contains("\r\n")),
        };
        if (lossy || crlf) && !binary {
            let encoding =
                format!("{} · {}", if lossy { "not UTF-8" } else { "UTF-8" }, if crlf { "CRLF" } else { "LF" });
            facts.push((None, encoding));
        }
        if let Some(buffer) = &doc.buffer
            && Showing::of(presentation, &key.1).typed()
        {
            let (line, column) = buffer.position(buffer.cursor());
            facts.push((Some(Chip::Position), format!("{}:{}", line + 1, column + 1)));
        }
        facts
    }

    /// Draws the presentation row's right end: the language chip on
    /// `surface.selected`'s ground, then the other facts in `text.muted`,
    /// the last one cell from the edge. Facts that do not fit after
    /// `used` go, the last first. The chips answer the mouse, as `tab`'s
    /// in `group`. Returns where they start.
    fn draw_facts(
        &mut self,
        facts: &[(Option<Chip>, String)],
        (row, used): (Rect, u16),
        (group, tab): (&str, u64),
        buf: &mut Buffer,
    ) -> u16 {
        let styles = self.styles().clone();
        let pieces = |count: usize| -> Vec<String> {
            facts
                .iter()
                .take(count)
                .enumerate()
                .map(|(index, (_, fact))| match index {
                    0 => format!(" {fact} "),
                    1 => format!("  {fact}"),
                    _ => format!("   {fact}"),
                })
                .collect()
        };
        let mut count = facts.len();
        let width = |pieces: &[String]| pieces.iter().map(|piece| super::glyphs::width(piece)).sum::<usize>() + 1;
        while count > 0 && usize::from(used) + width(&pieces(count)) > usize::from(row.width) {
            count -= 1;
        }
        let shown = pieces(count);
        if shown.is_empty() {
            return row.right();
        }
        let start = row.right() - u16::try_from(width(&shown)).unwrap_or(row.width);
        let mut x = start;
        for (index, piece) in shown.iter().enumerate() {
            let width = u16::try_from(super::glyphs::width(piece)).unwrap_or(0);
            // A chip's own cells, without the gap before it.
            let gap = u16::try_from(piece.len() - piece.trim_start().len()).unwrap_or(0).min(width);
            let cells =
                if index == 0 { Rect::new(x, row.y, width, 1) } else { Rect::new(x + gap, row.y, width - gap, 1) };
            let chip = facts[index].0;
            let hovered = chip.is_some() && self.hovering(cells);
            let style = match (index, hovered) {
                (0, false) => styles.ground(style::Role::SurfaceSelected).patch(styles.of(style::Role::Text)),
                (0, true) => styles.ground(style::Role::SurfaceHover).patch(styles.of(style::Role::Text)),
                (_, true) => styles.of(style::Role::Text),
                _ => muted(&styles),
            };
            buf.set_string(x, row.y, piece, style);
            if let Some(chip) = chip {
                self.record([(cells, Hit::Chip { group: group.to_string(), tab, chip })]);
            }
            x += width;
        }
        start
    }

    /// What a document view's header says after its switch.
    fn document_status(&self, key: &DocKey, presentation: Presentation) -> String {
        let Some(doc) = self.documents().get(key) else { return String::new() };
        let mut parts = vec![doc.state.label().to_string()];
        if doc.restored && doc.state == State::Editing {
            parts.push("restored from the last run".into());
        }
        // Why is in the notice that said so, and in Quit's question.
        if self.recovery().impaired(doc.recovery.as_ref()).is_some() {
            parts.push("Recovery impaired · Save or Export draft".into());
        }
        if doc.scratch.is_some() {
            parts.push("no file yet".into());
        }
        if let Some(refused) = &doc.refused {
            parts.push(format!("not saved: {refused}"));
        }
        if doc.new_file {
            parts.push("new file: Save creates it if nothing has its name".into());
        }
        if doc.deleted {
            parts.push("Deleted on host · Save (Ctrl+S) restores it".into());
        }
        if let Some(saving) = &doc.saving {
            parts.push(match &saving.unknown {
                Some(_) => "save outcome unknown: looked up on connecting".into(),
                None => "saving…".into(),
            });
        }
        if doc.queued.is_some() {
            parts.push("Save waits for the file to be read again".into());
        }
        if doc.state == State::Editing {
            if doc.changed {
                parts.push("File changed on server · Review changes".into());
            } else if doc.reading.is_some() {
                parts.push("checking the server's file…".into());
            }
        } else if doc.refresh.pending() || doc.reading.is_some() && doc.version().is_some() {
            parts.push(if doc.reading.is_some() { "refreshing…".into() } else { "Newer version available".into() });
        }
        if doc.content.is_some()
            && let Err(reason) = doc.editable()
            && !doc.content.as_ref().is_some_and(document::Content::binary)
        {
            parts.push(format!("read only: {reason}"));
        }
        if let Some(stale) = &doc.stale {
            parts.push(format!("{} {stale}", self.glyphs().get(Glyph::Stale)));
        }
        if doc.content.as_ref().is_some_and(|content| content.lossy) {
            parts.push("shown with replacement characters".into());
        }
        let binary = doc.binary(&key.1);
        match (presentation, document::format_of(&key.1)) {
            (Presentation::Diff, _) => parts.push(doc.diff_target.label().into()),
            // Spec 023, Archives 2.
            (Presentation::Preview, Format::Archive) => parts.push("read only · entries do not open here".into()),
            (Presentation::Preview, format) if !format.previews() && !binary => {
                parts.push("Preview renders images and data files; this is Source".into());
            }
            // Spec 023, Data files 4.
            (Presentation::Preview, Format::Data | Format::Table) if !binary => {
                parts.push("formatted, read only · Source edits the file".into());
            }
            _ => {}
        }
        // Last, as it says only what the document is.
        if document::is_settings(&key.1) {
            let file = self.workspace(&key.0).and_then(|space| space.settings.file.clone());
            parts.push(format!(
                "{}'s daemon settings{}",
                key.0,
                file.map(|file| format!(": {file}")).unwrap_or_default()
            ));
        }
        parts.join(" · ")
    }

    /// Draws a document view: its header with the switch between its
    /// presentations and its state, then the presentation.
    pub(super) fn draw_document(&mut self, key: &DocKey, tab: u64, body: Rect, buf: &mut Buffer) {
        if body.height == 0 || body.width == 0 {
            return;
        }
        let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
        let presentation = self.presentation_of(&resource);
        // The state three cells after the control; the facts at the right
        // when they fit after it. Where the state would not fit, the
        // control drops its icons and the gap is two cells.
        let status = self.document_status(key, presentation);
        let compact =
            1 + self.switch_width(&key.1, false) + 3 + super::glyphs::width(&status) > usize::from(body.width);
        let x = self.draw_switch(key, tab, body, compact, buf);
        let state = x.saturating_add(if compact { 2 } else { 3 });
        let wanted = if status.is_empty() { 0 } else { super::glyphs::width(&status) + 2 };
        let used = u16::try_from(usize::from(state - body.x) + wanted).unwrap_or(u16::MAX);
        // The facts go before the icons: a compact row has none, even
        // where a short one would fit beside the narrower control.
        let facts = if compact { Vec::new() } else { self.document_facts(key, presentation) };
        let group = self.panels().tab(tab).map(|found| found.group.clone()).unwrap_or_default();
        let end = self.draw_facts(&facts, (Rect { height: 1, ..body }, used), (&group, tab), buf);
        if state < end {
            // A path in it, as a settings file's, keeps its end.
            let status = super::chrome::fit_words(&status, usize::from(end - state), self.glyphs().set());
            buf.set_stringn(state, body.y, status, usize::from(end - state), muted(self.styles()));
        }
        let point = self.point();
        let focused = self.overlay().is_none()
            && self.menu().is_none()
            && point.tab == Some(tab)
            && self.panels().tab(tab).is_some_and(|found| found.group == self.focus());
        // The find bar's rows, below the header, when the view has room.
        let showing = Showing::of(presentation, &key.1);
        if showing == Showing::Edit {
            self.relaid(key);
        }
        if let Some(doc) = self.documents_mut().get_mut(key) {
            settle(doc, document::format_of(&key.1) == Format::Markdown);
        }
        let bar = self.find_rows(key).min(body.height.saturating_sub(2));
        if bar > 0 {
            self.draw_find(key, tab, Rect { y: body.y + 1, height: bar, ..body }, focused, buf);
        }
        let below = Rect { y: body.y + 1 + bar, height: body.height.saturating_sub(1 + bar), ..body };
        let (area, column) = scrollbar::beside(below);
        if area.height == 0 {
            return;
        }
        let finding = self.finding(key);
        let styles = self.styles().clone();
        let live = self.workspace(&key.0).is_some_and(super::model::Workspace::live);
        let format = document::format_of(&key.1);
        let (numbers, wraps) = (self.documents().settings().line_numbers, self.documents().settings().word_wrap);
        let hint = self.hint(key);
        let Some(doc) = self.documents_mut().get_mut(key) else {
            Paragraph::new(Line::styled("Opening…", muted(&styles))).render(area, buf);
            return;
        };
        if let Some(reason) = fallback_of(doc, &key.1, presentation) {
            // A text file's Source; a binary file has none.
            let text = doc.text().is_some() && !doc.binary(&key.1);
            let source = presentation == Presentation::Preview && text;
            self.draw_fallback((key, tab), &reason, source, area, buf);
            return;
        }
        // A PDF's, video's or audio file's preview: its picture, then its
        // details.
        if presentation == Presentation::Preview && format.remote() && format != Format::Archive && doc.remote.is_some()
        {
            self.draw_media((key, tab), area, buf);
            return;
        }
        // Diff needs no text of the file: a deleted file shows its last
        // committed text there; an archive's Preview its listing.
        if doc.text().is_none() && presentation != Presentation::Diff && doc.remote.is_none() {
            let text = match &doc.problem {
                Some(problem) => problem.clone(),
                None if live => "Reading…".into(),
                None => format!("{} is not connected; the text appears once it is.", key.0),
            };
            Paragraph::new(Line::styled(text, muted(&styles))).wrap(Wrap { trim: false }).render(area, buf);
            return;
        }
        let mut hits = Vec::new();
        let matches = super::find::shown(doc, showing);
        let scrolled: Scrolled = match (presentation, format) {
            (Presentation::Diff, _) => {
                let (scrolled, shown) = draw_diff(doc, area, buf, (&styles, &matches), (focused, &hint));
                if let Some((rows, top)) = shown {
                    let left = doc.diff_hscroll;
                    hits = (0..rows.height)
                        .map(|y| {
                            let rect = Rect { y: rows.y + y, height: 1, ..rows };
                            (rect, Hit::Doc { tab, row: top + usize::from(y), source: Some((rows.x, left)) })
                        })
                        .collect();
                }
                scrolled
            }
            (Presentation::Preview, Format::Markdown) => {
                let drawn = edit::draw(doc, area, buf, (&styles, &matches));
                hits = drawn
                    .lefts
                    .iter()
                    .zip(area.y..)
                    .enumerate()
                    .map(|(at, (left, y))| {
                        let hit = Hit::Doc { tab, row: drawn.top + at, source: Some((area.x, *left)) };
                        (Rect { y, height: 1, ..area }, hit)
                    })
                    .collect();
                // Typing in the find bar, its field shows where.
                if focused && !finding {
                    self.set_cursor(drawn.cursor);
                }
                drawn.scrolled
            }
            (Presentation::Preview, Format::Data | Format::Table | Format::Archive) => {
                let scrolled = draw_preview(doc, area, buf, (&styles, &matches), focused);
                if let Some(rendered) = doc.rendered() {
                    let rows = doc.laid_rows();
                    let top = doc.scroll(Presentation::Preview);
                    // The rows above a pinned bar sideways, when there is one.
                    hits = (0..rows_area(doc, area).height)
                        .map(|y| {
                            let row = top + usize::from(y);
                            let source = Some((area.x, left_of(doc, rendered, rows, row)));
                            (Rect { y: area.y + y, height: 1, ..area }, Hit::Doc { tab, row, source })
                        })
                        .collect();
                }
                scrolled
            }
            (Presentation::Preview, Format::Image { .. }) => draw_picture(doc, area, buf, &styles),
            _ => {
                let wrap = doc.wraps(&key.1, wraps);
                let (cursor, gutter, scrolled) = draw_source(doc, area, buf, (&styles, &matches), (numbers, wrap));
                // Typing in the find bar, its field shows where.
                if focused && !finding {
                    self.set_cursor(cursor);
                }
                let doc = &self.docs()[key];
                if doc.buffer.is_some() {
                    let (top, scrolled_off) = (doc.scroll(Presentation::Source), doc.hscroll);
                    // The rows above the bar sideways, when there is one.
                    let shown = area.height - u16::from(!scrolled.sideways.is_empty());
                    hits = (0..shown)
                        .map(|y| {
                            let rect = Rect { y: area.y + y, height: 1, ..area };
                            let source = Some((area.x + gutter, scrolled_off));
                            (rect, Hit::Doc { tab, row: top + usize::from(y), source })
                        })
                        .collect();
                }
                scrolled
            }
        };
        self.record(hits);
        let group_focused = self.panels().tab(tab).is_some_and(|found| found.group == self.focus());
        if let Some((rows, extent)) = scrolled.rows
            && let Some(bar) = Bar::vertical(Rect { y: rows.y, height: rows.height, ..column }, extent)
        {
            self.draw_bar(buf, bar, Scrolls::Document(tab), (group_focused, style::Role::Surface));
        }
        for (bar, block) in scrolled.sideways {
            let scrolls = block.map_or(Scrolls::Document(tab), |block| Scrolls::Block(tab, block));
            self.draw_bar(buf, bar, scrolls, (group_focused, style::Role::Surface));
        }
    }
}

impl App {
    /// Why a tab's view draws the fallback, if it draws one.
    fn fallback_shown(&self, tab: u64) -> Option<Reason> {
        let resource = self.panels().tab(tab)?.view.clone();
        let key = key_of(&resource)?;
        let presentation = self.presentation_of(&resource);
        let doc = self.documents().get(&key)?;
        fallback_of(doc, &key.1, presentation)
            .or_else(|| self.noted(doc, &key.1, presentation).then_some(Reason::NoImages))
    }

    /// Whether a PDF's or video's Preview notes above its picture that the
    /// terminal draws no images, so the picture is half blocks (spec 023,
    /// Fallbacks 1).
    fn noted(&self, doc: &Document, path: &str, presentation: Presentation) -> bool {
        presentation == Presentation::Preview
            && media::pictured(document::format_of(path))
            && matches!(&doc.remote, Some(Remote::Preview(preview)) if preview.image.is_some())
            && pictures_off(self.documents().settings(), self.graphics().protocol_type()).is_none()
            && self.half_blocks()
    }

    /// Draws a PDF's, video's or audio file's Preview: for a PDF or video
    /// the daemon's image, after the note that it is half blocks when the
    /// terminal draws no images, or why it is not shown; then the details
    /// block in `text.muted`, cut at the view's bottom.
    fn draw_media(&mut self, (key, tab): (&DocKey, u64), area: Rect, buf: &mut Buffer) {
        let styles = self.styles().clone();
        let format = document::format_of(&key.1);
        let Some(doc) = self.documents().get(key) else { return };
        let Some(Remote::Preview(preview)) = doc.remote.clone() else { return };
        let document::Previewed { version, details, image } = *preview;
        let noted = self.noted(doc, &key.1, Presentation::Preview);
        let lines = media::details(format, &details, version.length.0);
        let mut y = area.y;
        if media::pictured(format) && image.is_some() {
            if noted {
                self.draw_fallback((key, tab), &Reason::NoImages, false, Rect { height: 1, ..area }, buf);
                y += 1;
            }
            let rows = media::picture_rows(area.height, noted).min(area.bottom().saturating_sub(y));
            let room = Rect { y, height: rows, ..area };
            let said = match self.docs().get(key).and_then(|doc| doc.picture("document")).map(|(_, slot)| slot) {
                Some(Slot::Ready(picture)) => {
                    SlicedImage::new(&picture.protocol, SignedPosition { x: 0, y: 0 }).render(room, buf);
                    y += picture.rows.min(rows);
                    None
                }
                Some(Slot::Failed(reason)) => Some(format!("The image is not shown: {reason}")),
                Some(Slot::Rendering) | None => Some("Rendering…".to_string()),
            };
            if let Some(said) = said
                && y < area.bottom()
            {
                buf.set_stringn(area.x, y, said, usize::from(area.width), muted(&styles));
                y += 1;
            }
            y += 1;
        }
        for line in lines {
            if y >= area.bottom() {
                break;
            }
            buf.set_stringn(area.x, y, line, usize::from(area.width), muted(&styles));
            y += 1;
        }
    }

    /// What hovering a part of a view's fallback says: the reason whole,
    /// or what a button does.
    pub(super) fn fallback_said(&self, tab: u64, part: fallback::Part) -> Option<String> {
        let reason = self.fallback_shown(tab)?;
        Some(match part {
            fallback::Part::Reason => reason.text(),
            fallback::Part::Source => "Click: show Source, the file's text".into(),
            fallback::Part::Open => {
                "Click: Open in default app, the application its host opens it with; also in the palette".into()
            }
        })
    }

    /// A click on a view's fallback: Source shows the text; Open in
    /// default app opens the file there.
    pub(super) fn fallback_click(&mut self, tab: u64, part: fallback::Part) -> Vec<Effect> {
        let Some(found) = self.panels().tab(tab).cloned() else { return Vec::new() };
        self.set_focus(Point { group: found.group.clone(), tab: Some(tab) });
        let Resource::File { workspace, path } = found.view else { return Vec::new() };
        let target = super::commands::Target {
            item: super::commands::Item::File { workspace, path },
            tab: Some(tab),
            group: Some(found.group),
        };
        match part {
            fallback::Part::Reason => Vec::new(),
            fallback::Part::Source => self.invoke(super::commands::Cmd::ShowSource, target),
            fallback::Part::Open => self.invoke(super::commands::Cmd::OpenDefaultApp, target),
        }
    }

    /// Draws the fallback on `area`'s first row: the file's icon and the
    /// reason in `text.muted`, cut to fit, then its buttons, `source`
    /// giving `[ Source ]`. Each part answers the mouse.
    fn draw_fallback(
        &mut self,
        (key, tab): (&DocKey, u64),
        reason: &Reason,
        source: bool,
        area: Rect,
        buf: &mut Buffer,
    ) {
        let styles = self.styles().clone();
        let icon = super::icons::file(self.glyphs(), &key.1).to_string();
        let parts = fallback::layout(&icon, &reason.text(), source, area.width, self.glyphs().set());
        let mut hits = Vec::new();
        for (part, text, x) in parts {
            let at = Rect { x: area.x + x, y: area.y, width: 0, height: 1 };
            let rect = if part == fallback::Part::Reason {
                let width = u16::try_from(super::glyphs::width(&text)).unwrap_or(area.width);
                buf.set_stringn(at.x, at.y, &text, usize::from(width), muted(&styles));
                Rect { width, ..at }
            } else {
                let hovered = self.hovering(Rect { width: super::chrome::button_width(part.label()), ..at });
                let state = super::chrome::Button { hovered, ..super::chrome::Button::default() };
                super::chrome::button(buf, (at.x, at.y), part.label(), None, state, &styles)
            };
            hits.push((rect.intersection(area), Hit::Fallback { tab, part }));
        }
        self.record(hits);
    }
}

/// Why a document shown as `presentation` draws the fallback, if it does:
/// a file too large or not read, binary bytes anywhere but an image's
/// Preview, or a data file's Preview past the size it is formatted at
/// (spec 023, Data files 5). Diff draws its own.
fn fallback_of(doc: &Document, path: &str, presentation: Presentation) -> Option<Reason> {
    if presentation == Presentation::Diff {
        return None;
    }
    let format = document::format_of(path);
    let data = presentation == Presentation::Preview && format.formatted();
    let Some(text) = doc.text() else {
        let reason = doc.problem.as_ref().and(doc.unshown.clone());
        return match reason {
            Some(Reason::TooLarge { bytes, limit }) if data => Some(Reason::TooLargeToFormat { bytes, limit }),
            reason => reason,
        };
    };
    let picture = presentation == Presentation::Preview && matches!(format, Format::Image { .. });
    if doc.content.as_ref().is_some_and(Content::binary) && !picture {
        return Some(Reason::Binary);
    }
    let limit = data::FORMAT_LIMIT;
    (data && text.len() > limit).then(|| Reason::TooLargeToFormat {
        bytes: u64::try_from(text.len()).unwrap_or(u64::MAX),
        limit: u64::try_from(limit).unwrap_or(u64::MAX),
    })
}

/// The source offset Preview shows at its top, or for a Markdown file Edit.
fn top_of(doc: &Document, path: &str) -> Option<usize> {
    if document::format_of(path) == Format::Markdown { edit::top(doc) } else { preview_top(doc) }
}

/// The source offset Preview shows at its top.
fn preview_top(doc: &Document) -> Option<usize> {
    let rendered = doc.rendered()?;
    Document::row_offset(rendered, doc.laid_rows(), doc.scroll(Presentation::Preview))
}

/// The view row of Preview's cursor and the source byte it is on.
fn preview_cursor(doc: &Document) -> Option<(usize, usize)> {
    let rendered = doc.rendered()?;
    let buffer = text::current(doc, Showing::Preview)?;
    let row = text::row_of(doc.laid_rows(), buffer.position(buffer.cursor()).0)?;
    Some((row, text::source_at(rendered, buffer, buffer.cursor())?))
}

/// Puts Preview back at a source position, and its cursor, and the
/// selection it was making, at theirs, once its layout is current; Edit,
/// `editing`, only its top, as its cursor is the text's.
fn settle(doc: &mut Document, editing: bool) {
    if editing {
        if edit::top(doc).is_some()
            && let Some(offset) = doc.anchor.take()
        {
            edit::show(doc, offset);
        }
        return;
    }
    if doc.anchor.is_none() && doc.pick.is_none() && doc.recaret.is_none() {
        return;
    }
    let current = format!("{} ", doc.generation);
    let Some(rendered) =
        doc.preview().filter(|made| made.stamp.starts_with(&current)).and_then(|made| made.value.as_ref().ok())
    else {
        return;
    };
    let top = doc.anchor.map(|anchor| Document::row_at(rendered, doc.laid_rows(), anchor));
    let pick = doc.pick.map(|pick| text::spot(rendered, pick));
    let kept = doc
        .recaret
        .map(|(cursor, anchor)| (text::spot(rendered, cursor), anchor.map(|anchor| text::spot(rendered, anchor))));
    if let Some(row) = top {
        doc.set_scroll(Presentation::Preview, row);
        doc.anchor = None;
    }
    let reveal = pick.is_some();
    if let Some(buffer) = text::preview(doc) {
        if let Some((line, column)) = pick {
            buffer.set_cursor(buffer.offset_at(line, column));
        } else if let Some(((line, column), anchor)) = kept {
            let cursor = buffer.offset_at(line, column);
            match anchor {
                Some((line, column)) => {
                    buffer.set_cursor(buffer.offset_at(line, column));
                    buffer.select_to(cursor);
                }
                None => buffer.set_cursor(cursor),
            }
        }
    }
    doc.reveal |= reveal;
    doc.pick = None;
    doc.recaret = None;
}

/// Puts the cells `from` to `to` of a line, in text columns, on `style`
/// where they are shown: `left` columns scrolled off, in `area`'s row `y`.
fn paint(buf: &mut Buffer, area: Rect, y: u16, (from, to): (usize, usize), left: usize, style: Style) {
    let room = usize::from(area.width);
    let (from, to) = (from.max(left) - left, to.min(left + room).saturating_sub(left));
    if from < to {
        let x = area.x + u16::try_from(from).unwrap_or(u16::MAX);
        let width = u16::try_from(to - from).unwrap_or(u16::MAX);
        buf.set_style(Rect { x, y, width, height: 1 }.intersection(area), style);
    }
}

/// A read that came back while editing: the server's text, when it is not
/// the base, becomes the candidate for Review; the draft never changes.
fn candidate(doc: &mut Document, outcome: Result<Fetched, String>) {
    let base = doc.content.as_ref().map(|content| content.version.sha256);
    match outcome {
        Ok(Fetched::Same(version)) => {
            // The server still has the base: its revision is the one to save against.
            if let Some(content) = &mut doc.content {
                content.confirmed(version);
            }
            doc.server = None;
            doc.changed = false;
            doc.stale = None;
        }
        Ok(Fetched::Bytes(version, bytes)) => {
            if base == Some(version.sha256) {
                if let Some(content) = &mut doc.content {
                    content.confirmed(version);
                }
                doc.server = None;
                doc.changed = false;
            } else {
                doc.server = Some(Content::new(version, bytes));
                doc.changed = true;
            }
            doc.stale = None;
        }
        Ok(Fetched::TooLarge(version)) => {
            doc.changed = true;
            doc.stale = Some(format!(
                "the server's file is {} bytes, past the {} MiB limit",
                version.length.0,
                TEXT_LIMIT / 1024 / 1024
            ));
        }
        Err(reason) => doc.stale = Some(format!("the server's file was not read: {reason}")),
    }
}

/// Clamps a presentation's top row to its content and returns it.
fn clamp(doc: &mut Document, presentation: Presentation, total: usize, height: u16) -> usize {
    let top = doc.scroll(presentation).min(total.saturating_sub(usize::from(height)));
    doc.set_scroll(presentation, top);
    top
}

fn styled(line: &Line<'static>, styles: &Styles) -> Line<'static> {
    Line::from(
        line.spans
            .iter()
            .map(|span| Span::styled(span.content.clone(), styles.content(span.style)))
            .collect::<Vec<_>>(),
    )
}

/// A line of Source as highlighted, or plain. Highlighting from an earlier
/// generation still fits a line whose text is unchanged.
fn source_line(highlighted: &[Line<'static>], number: usize, text: &str, styles: &Styles) -> Line<'static> {
    highlighted
        .get(number)
        .filter(|line| line.spans.iter().map(|span| span.content.as_ref()).collect::<String>() == text)
        .map_or_else(|| Line::from(text.to_string()), |line| styled(line, styles))
}

/// The bytes `kept` of a line, styled as they were.
fn slice(line: &Line<'static>, kept: &Range<usize>) -> Line<'static> {
    let mut start = 0;
    let mut spans = Vec::new();
    for span in &line.spans {
        let end = start + span.content.len();
        let (from, to) = (kept.start.max(start), kept.end.min(end));
        if from < to
            && let Some(text) = span.content.get(from - start..to - start)
        {
            spans.push(Span::styled(text.to_string(), span.style));
        }
        start = end;
    }
    Line::from(spans)
}

/// A line's text from the cells scrolled off on, tabs as spaces.
pub(super) fn shift(line: &Line<'static>, scrolled: usize) -> Line<'static> {
    let mut skip = scrolled;
    let mut spans = Vec::new();
    for span in &line.spans {
        let text = span.content.replace('\t', &" ".repeat(super::buffer::TAB));
        let mut kept = String::new();
        for c in text.chars() {
            let cells = super::glyphs::width(c.encode_utf8(&mut [0; 4]));
            if skip >= cells.max(1) && cells > 0 {
                skip -= cells;
            } else if skip > 0 {
                skip = 0;
            } else {
                kept.push(c);
            }
        }
        if !kept.is_empty() {
            spans.push(Span::styled(kept, span.style));
        }
    }
    Line::from(spans)
}

/// Where a presentation scrolled: the rows its bar runs beside and their
/// extent, and its bars sideways, each with the Preview block it scrolls
/// (none for Source and Diff, which scroll sideways whole).
#[derive(Default)]
struct Scrolled {
    rows: Option<(Rect, Extent)>,
    sideways: Vec<(Bar, Option<usize>)>,
}

impl Scrolled {
    fn rows(rows: Rect, extent: Extent) -> Self {
        Self { rows: Some((rows, extent)), sideways: Vec::new() }
    }
}

/// A line's width in cells, tabs as spaces.
fn line_width(line: &Line<'_>) -> usize {
    line.spans.iter().map(|span| super::buffer::columns(&span.content)).sum()
}

/// Draws Source: the buffer's lines, or the bytes as read when they are
/// not editable text, numbered in `gutter` unless `numbers` is off, the
/// cursor's line on `line.current`. With `wrap` a long line takes several
/// rows, the first numbered. Returns the cursor's screen position, the gutter's
/// width and where it scrolled.
fn draw_source(
    doc: &mut Document,
    area: Rect,
    buf: &mut Buffer,
    (styles, matches): (&Styles, &[Range<usize>]),
    (numbers, wrap): (bool, bool),
) -> (Option<(u16, u16)>, u16, Scrolled) {
    let Some(text) = doc.text().cloned() else { return (None, 0, Scrolled::default()) };
    let total = doc.buffer.as_ref().map_or_else(|| text.lines().count(), super::buffer::Buffer::lines).max(1);
    // `[documents] line-numbers = false` drops the gutter.
    let gutter = if numbers { u16::try_from(total.to_string().len() + 1).unwrap_or(8).min(area.width / 2) } else { 0 };
    let room = usize::from(area.width.saturating_sub(gutter)).max(1);
    doc.wrap_to(wrap.then_some(room));
    let current = doc.buffer.as_ref().map(|buffer| buffer.position(buffer.cursor()).0);
    // The cursor's row and its column there, and how many rows there are.
    let cursor = doc.buffer.as_ref().map(|buffer| match &doc.wrapped {
        Some(rows) => rows.cursor(buffer),
        None => buffer.position(buffer.cursor()),
    });
    let total = doc.wrapped.as_ref().map_or(total, |rows| rows.rows.len());
    // Without word wrap lines wider than the view scroll sideways, with a bar
    // on the bottom row. The cursor after a line's end counts.
    let widest = if wrap { 0 } else { doc.widest().max(cursor.map_or(0, |(_, column)| column + 1)) };
    let wide = widest > room && area.height > 1;
    let full = area;
    let area = Rect { height: area.height - u16::from(wide), ..area };
    if doc.reveal
        && let Some((row, column)) = cursor
    {
        let height = usize::from(area.height).max(1);
        let top = doc.scroll(Presentation::Source);
        if row < top {
            doc.set_scroll(Presentation::Source, row);
        } else if row >= top + height {
            doc.set_scroll(Presentation::Source, row + 1 - height);
        }
        if column < doc.hscroll {
            doc.hscroll = column;
        } else if column >= doc.hscroll + room {
            doc.hscroll = column + 1 - room;
        }
        doc.reveal = false;
    }
    let top = clamp(doc, Presentation::Source, total, area.height);
    doc.hscroll = doc.hscroll.min(widest.saturating_sub(room));
    let scrolled = doc.hscroll;
    let highlighted = doc.source.as_ref().and_then(|made| made.value.as_ref().ok());
    for row in 0..usize::from(area.height) {
        if top + row >= total {
            break;
        }
        // The line on this row, and the bytes of it when it wraps.
        let part = doc.wrapped.as_ref().map(|rows| rows.row(top + row));
        let number = part.map_or(top + row, |part| part.line);
        let line_text = match &doc.buffer {
            Some(buffer) => buffer.line(number),
            None => text.lines().nth(number).unwrap_or("").to_string(),
        };
        let y = area.y + u16::try_from(row).unwrap_or(0);
        let label = match part {
            Some(part) if part.bytes.start > 0 => String::new(),
            _ => format!("{:>width$} ", number + 1, width = usize::from(gutter.saturating_sub(1))),
        };
        // The cursor's line is on `line.current`, its number in `text`.
        let number_style = if current == Some(number) {
            buf.set_style(Rect { y, height: 1, ..area }, styles.of(style::Role::LineCurrent));
            styles.of(style::Role::Text)
        } else {
            styles.of(style::Role::Gutter)
        };
        if gutter > 0 {
            buf.set_stringn(area.x, y, label, usize::from(gutter), number_style);
        }
        let line = source_line(highlighted.map_or(&[], Vec::as_slice), number, &line_text, styles);
        // Where the row starts in its line, and where it ends when the line
        // goes on below, in cells.
        let line = part.map_or(line.clone(), |part| slice(&line, &part.bytes));
        let (left, end) = part.map_or((scrolled, None), |part| {
            let cells = |to: usize| super::buffer::columns(line_text.get(..to).unwrap_or_default());
            (cells(part.bytes.start), (!part.last).then(|| cells(part.bytes.end)))
        });
        let within = |(from, to): (usize, usize)| (from, end.map_or(to, |end| to.min(end)));
        draw_line(shift(&line, scrolled), area.x + gutter, y, area.width.saturating_sub(gutter), buf);
        let text_area = Rect { x: area.x + gutter, width: area.width.saturating_sub(gutter), ..area };
        if let Some(buffer) = &doc.buffer {
            for cells in super::find::line_cells(buffer, matches, number) {
                paint(buf, text_area, y, within(cells), left, styles.of(style::Role::SearchMatch));
            }
        }
        if let Some(buffer) = &doc.buffer
            && let Some(cells) = selected_cells(buffer, number)
        {
            paint(buf, text_area, y, within(cells), left, styles.of(style::Role::Selection));
        }
    }
    let shown = cursor.and_then(|(row, column)| {
        let row = row.checked_sub(top).filter(|row| *row < usize::from(area.height))?;
        let column = column.checked_sub(scrolled).filter(|column| *column < room)?;
        Some((area.x + gutter + u16::try_from(column).ok()?, area.y + u16::try_from(row).ok()?))
    });
    let mut bars = Scrolled::rows(full, Extent::new(total, usize::from(area.height), top));
    let text_area = Rect { x: full.x + gutter, width: full.width.saturating_sub(gutter), ..full };
    if let Some(bar) = Bar::horizontal(text_area, Extent::new(widest, room, scrolled)).filter(|_| wide) {
        bars.sideways.push((bar, None));
    }
    (shown, gutter, bars)
}

/// The columns of a line the buffer's selection covers, from and to; one
/// cell past the text when it takes the line's break.
fn selected_cells(buffer: &super::buffer::Buffer, line: usize) -> Option<(usize, usize)> {
    let range = buffer.selection()?;
    let start = buffer.line_start(line);
    let end = start + buffer.line(line).len();
    if range.end <= start || range.start > end {
        return None;
    }
    let from = buffer.position(range.start.max(start)).1;
    let to = buffer.position(range.end.min(end)).1 + usize::from(range.end > end);
    (from < to).then_some((from, to))
}

/// What a highlighted patch depends on: the patch, the styles and the
/// language, so a theme or a language change highlights it again.
fn diff_stamp(patch: &str, styles: &Styles, hint: &str) -> String {
    format!("{patch} {hint} {}", styles.stamp())
}

/// Draws Diff: a header line, then the patch's lines, its selection on
/// `selection` and, `focused`, its cursor on `cursor`. Returns where it
/// scrolled, and the rows its lines take with the first line shown.
fn draw_diff(
    doc: &mut Document,
    area: Rect,
    buf: &mut Buffer,
    (styles, matches): (&Styles, &[Range<usize>]),
    (focused, hint): (bool, &str),
) -> (Scrolled, Option<(Rect, usize)>) {
    let target = doc.diff_target.label();
    let patch = match &doc.patch {
        None => {
            let text = if doc.repository.is_some() {
                format!("Reading the diff: {target}…")
            } else {
                "Not in a Git repository the daemon found, so there is no diff.".to_string()
            };
            Paragraph::new(Line::styled(text, muted(styles))).render(area, buf);
            return (Scrolled::default(), None);
        }
        Some(Made { value: Err(reason), .. }) => {
            let text = format!("The diff could not be read: {reason}");
            Paragraph::new(Line::styled(text, muted(styles))).wrap(Wrap { trim: false }).render(area, buf);
            return (Scrolled::default(), None);
        }
        Some(Made { value: Ok(patch), stamp }) => (patch.clone(), stamp.clone()),
    };
    let (patch, stamp) = patch;
    let mut notes = vec![format!("Diff · {target} · read only")];
    if patch.binary || doc.content.as_ref().is_some_and(Content::binary) {
        notes.push("binary: no text to compare".into());
    }
    if patch.untracked {
        notes.push("untracked: all of it is new".into());
    }
    if patch.text.is_empty() {
        notes.push("no changes".into());
    }
    let header = Line::styled(notes.join(" · "), muted(styles).add_modifier(Modifier::ITALIC));
    draw_line(header, area.x, area.y, area.width, buf);
    let body = Rect { y: area.y + 1, height: area.height.saturating_sub(1), ..area };
    let stamp = diff_stamp(&stamp, styles, hint);
    let lines: Vec<Line<'static>> = match doc.diff.as_ref().filter(|made| made.stamp == stamp) {
        Some(Made { value: Ok(lines), .. }) => lines.iter().map(|line| styled(line, styles)).collect(),
        _ => patch.text.lines().map(|line| Line::from(line.to_string())).collect(),
    };
    // Lines do not wrap: wider than the view, they scroll sideways, with a
    // bar on the bottom row.
    let widest = lines.iter().map(line_width).max().unwrap_or(0);
    let wide = widest > usize::from(body.width) && body.height > 1;
    let rows = Rect { height: body.height - u16::from(wide), ..body };
    let cursor = text::diff(doc).map(|buffer| buffer.position(buffer.cursor()));
    if doc.reveal
        && let Some((line, column)) = cursor
    {
        let (height, room) = (usize::from(rows.height).max(1), usize::from(rows.width).max(1));
        let top = doc.scroll(Presentation::Diff);
        if line < top {
            doc.set_scroll(Presentation::Diff, line);
        } else if line >= top + height {
            doc.set_scroll(Presentation::Diff, line + 1 - height);
        }
        if column < doc.diff_hscroll {
            doc.diff_hscroll = column;
        } else if column >= doc.diff_hscroll + room {
            doc.diff_hscroll = column + 1 - room;
        }
    }
    doc.reveal = false;
    let (total, top) = (lines.len(), clamp(doc, Presentation::Diff, lines.len(), rows.height));
    doc.diff_hscroll = doc
        .diff_hscroll
        .min(widest.max(cursor.map_or(0, |(_, column)| column + 1)).saturating_sub(usize::from(body.width)));
    let left = doc.diff_hscroll;
    let caret = text::current(doc, Showing::Diff);
    for (row, line) in lines.into_iter().skip(top).take(usize::from(rows.height)).enumerate() {
        let y = rows.y + u16::try_from(row).unwrap_or(0);
        draw_line(shift(&line, left), rows.x, y, rows.width, buf);
        let Some(caret) = caret else { continue };
        for cells in super::find::line_cells(caret, matches, top + row) {
            paint(buf, rows, y, cells, left, styles.of(style::Role::SearchMatch));
        }
        if let Some(cells) = selected_cells(caret, top + row) {
            paint(buf, rows, y, cells, left, styles.of(style::Role::Selection));
        }
        if focused
            && let Some((line, column)) = cursor
            && line == top + row
        {
            paint(buf, rows, y, (column, column + 1), left, styles.of(style::Role::Cursor));
        }
    }
    let mut bars = Scrolled::rows(body, Extent::new(total, usize::from(rows.height), top));
    let across = Extent::new(widest, usize::from(body.width), left);
    if let Some(bar) = Bar::horizontal(body, across).filter(|_| wide) {
        bars.sideways.push((bar, None));
    }
    (bars, Some((rows, top)))
}

/// The rows Preview draws its lines on: all of `area`, less the bottom row
/// when a pinned block, a table, is wider than the view and has its bar
/// sideways there.
fn rows_area(doc: &Document, area: Rect) -> Rect {
    let pinned = doc.rendered().and_then(|rendered| rendered.pinned);
    let pinned = pinned.is_some_and(|block| doc.wide().contains_key(&block));
    if pinned && area.height > 1 { Rect { height: area.height - 1, ..area } } else { area }
}

/// The cells a Preview line is scrolled sideways by: its block's, when
/// that block is wider than the view.
fn left_of(doc: &Document, rendered: &super::markdown::Rendered, rows: &[Row], row: usize) -> usize {
    let block = rows.get(row).and_then(|shown| rendered.pieces.get(shown.piece())).and_then(Piece::block);
    block.and_then(|block| doc.block_hscroll.get(&block)).copied().unwrap_or(0)
}

/// Draws Preview's rows, its selection on `selection` and, `focused`,
/// its cursor on `cursor`.
fn draw_preview(
    doc: &mut Document,
    area: Rect,
    buf: &mut Buffer,
    (styles, matches): (&Styles, &[Range<usize>]),
    focused: bool,
) -> Scrolled {
    let rows = match doc.preview().map(|made| &made.value) {
        Some(Ok(_)) => doc.laid_rows().to_vec(),
        Some(Err(reason)) => {
            let text = format!("Preview could not lay it out ({reason}); Ctrl+K e s shows Source.");
            Paragraph::new(Line::styled(text, muted(styles))).wrap(Wrap { trim: false }).render(area, buf);
            return Scrolled::default();
        }
        None => {
            Paragraph::new(Line::styled("Laying out…", muted(styles))).render(area, buf);
            return Scrolled::default();
        }
    };
    // Code blocks and tables wider than the view scroll sideways, each on
    // its own, kept within its widest line. A pinned block's bar is on the
    // bottom row, as Source's is, and the lines are drawn above it.
    let wide = doc.wide().clone();
    let full = area;
    let area = rows_area(doc, area);
    let pinned = doc.rendered().and_then(|rendered| rendered.pinned).filter(|_| area.height < full.height);
    let cursor = text::preview(doc).map(|buffer| buffer.position(buffer.cursor()));
    let cursor_row = cursor.and_then(|(line, _)| text::row_of(&rows, line));
    if doc.reveal {
        let height = usize::from(area.height).max(1);
        let top = doc.scroll(Presentation::Preview);
        if let Some(row) = cursor_row {
            if row < top {
                doc.set_scroll(Presentation::Preview, row);
            } else if row >= top + height {
                doc.set_scroll(Presentation::Preview, row + 1 - height);
            }
        }
        // The cursor's column, in a block that scrolls sideways.
        let block = cursor
            .and_then(|(line, _)| doc.rendered()?.pieces.get(line)?.block())
            .filter(|block| wide.contains_key(block));
        if let (Some(block), Some((_, column))) = (block, cursor) {
            let room = usize::from(area.width).max(1);
            let left = doc.block_hscroll.entry(block).or_insert(0);
            if column < *left {
                *left = column;
            } else if column >= *left + room {
                *left = column + 1 - room;
            }
        }
        doc.reveal = false;
    }
    let most = |block: &usize| wide.get(block).map_or(0, |widest| widest.saturating_sub(usize::from(area.width)));
    doc.block_hscroll.retain(|block, left| {
        *left = (*left).min(most(block));
        *left > 0
    });
    let lefts = doc.block_hscroll.clone();
    let top = clamp(doc, Presentation::Preview, rows.len(), area.height);
    let mut scrolled = Scrolled::rows(area, Extent::new(rows.len(), usize::from(area.height), top));
    if let Some(block) = pinned {
        let left = lefts.get(&block).copied().unwrap_or(0);
        let across = Extent::new(wide.get(&block).copied().unwrap_or(0), usize::from(full.width), left);
        if let Some(bar) = Bar::horizontal(Rect { y: full.bottom() - 1, height: 1, ..full }, across) {
            scrolled.sideways.push((bar, Some(block)));
        }
    }
    let Some(Ok(rendered)) = doc.preview().map(|made| &made.value) else { return scrolled };
    let caret = text::current(doc, Showing::Preview);
    let mut layer = Layer::new(doc, rendered, styles, &wide, area);
    for (row, shown) in rows.iter().enumerate().skip(top).take(usize::from(area.height)) {
        let y = area.y + u16::try_from(row - top).unwrap_or(0);
        let left = layer.row(shown, y, signed(row) - signed(top), buf);
        let Some(caret) = caret else { continue };
        if let Row::Line(piece) = shown {
            for cells in super::find::line_cells(caret, matches, *piece) {
                paint(buf, area, y, cells, left, styles.of(style::Role::SearchMatch));
            }
            if let Some(cells) = text::selected_columns(rendered, caret, *piece) {
                paint(buf, area, y, cells, left, styles.of(style::Role::Selection));
            }
        }
        if focused
            && cursor_row == Some(row)
            && let Some((_, column)) = cursor
        {
            paint(buf, area, y, (column, column + 1), left, styles.of(style::Role::Cursor));
        }
    }
    scrolled.sideways.extend(layer.sideways);
    scrolled
}

/// Draws a layout's rows, for Edit and Preview.
struct Layer<'a> {
    doc: &'a Document,
    rendered: &'a super::markdown::Rendered,
    styles: &'a Styles,
    /// The blocks wider than the view, and their widths.
    wide: &'a BTreeMap<usize, usize>,
    area: Rect,
    /// The pictures drawn, by piece: each is drawn once, with its first row.
    pictured: BTreeSet<usize>,
    /// The bars under the blocks wider than the view.
    sideways: Vec<(Bar, Option<usize>)>,
}

impl<'a> Layer<'a> {
    fn new(
        doc: &'a Document,
        rendered: &'a super::markdown::Rendered,
        styles: &'a Styles,
        wide: &'a BTreeMap<usize, usize>,
        area: Rect,
    ) -> Self {
        Self { doc, rendered, styles, wide, area, pictured: BTreeSet::new(), sideways: Vec::new() }
    }

    fn left(&self, block: usize) -> usize {
        self.doc.block_hscroll.get(&block).copied().unwrap_or(0)
    }

    /// A line's text in its styles.
    fn content(&self, line: &super::markdown::Line) -> Line<'static> {
        let span = |span: &super::markdown::Span| Span::styled(span.text.clone(), self.styles.content(span.style));
        Line::from(line.spans.iter().map(span).collect::<Vec<_>>())
    }

    /// Draws a row at `y`, `at` rows from the area's top. Returns the cells
    /// it is scrolled sideways by.
    fn row(&mut self, shown: &Row, y: u16, at: i64, buf: &mut Buffer) -> usize {
        let (area, styles) = (self.area, self.styles);
        match (shown, self.rendered.pieces.get(shown.piece())) {
            (Row::Line(_), Some(Piece::Line(line))) => {
                let left = line.block.map_or(0, |block| self.left(block));
                draw_line(shift(&self.content(line), left), area.x, y, area.width, buf);
                return left;
            }
            (Row::Bar { block, .. }, _) => {
                let widest = self.wide.get(block).copied().unwrap_or(0);
                let across = Extent::new(widest, usize::from(area.width), self.left(*block));
                if let Some(bar) = Bar::horizontal(Rect { y, height: 1, ..area }, across) {
                    self.sideways.push((bar, Some(*block)));
                }
            }
            (Row::Picture { piece, row }, Some(Piece::Visual(visual))) => {
                if self.pictured.insert(*piece)
                    && let Some(Slot::Ready(picture)) = self.doc.picture_for(&visual.embed)
                {
                    // Where the picture's first row is, above the area when scrolled.
                    let position = SignedPosition { x: 1, y: i16::try_from(at - i64::from(*row)).unwrap_or(i16::MIN) };
                    SlicedImage::new(&picture.protocol, position).render(area, buf);
                }
            }
            (Row::Note { text, .. }, _) => {
                let note = styles.of(style::Role::AttentionInput).add_modifier(Modifier::ITALIC);
                draw_line(Line::from(Span::styled(format!("  ↳ {text}"), note)), area.x, y, area.width, buf);
            }
            (Row::Fallback { line, .. }, Some(Piece::Visual(visual))) => {
                if let Some(fallback) = visual.fallback.get(*line) {
                    draw_line(self.content(fallback), area.x, y, area.width, buf);
                }
            }
            _ => {}
        }
        0
    }
}

/// An image file's Preview: its picture, or why not.
fn draw_picture(doc: &mut Document, area: Rect, buf: &mut Buffer, styles: &Styles) -> Scrolled {
    match doc.picture("document").map(|(_, slot)| slot) {
        Some(Slot::Ready(picture)) => {
            let rows = usize::from(picture.rows);
            let top = clamp(doc, Presentation::Preview, rows, area.height);
            if let Some((_, Slot::Ready(picture))) = doc.picture("document") {
                let position = SignedPosition { x: 0, y: i16::try_from(-signed(top)).unwrap_or(i16::MIN) };
                SlicedImage::new(&picture.protocol, position).render(area, buf);
            }
            Scrolled::rows(area, Extent::new(rows, usize::from(area.height), top))
        }
        Some(Slot::Failed(reason)) => {
            let text = format!("The image is not shown: {reason}");
            Paragraph::new(Line::styled(text, muted(styles))).wrap(Wrap { trim: false }).render(area, buf);
            Scrolled::default()
        }
        Some(Slot::Rendering) | None => {
            Paragraph::new(Line::styled("Rendering…", muted(styles))).render(area, buf);
            Scrolled::default()
        }
    }
}

pub(super) mod cell;
pub(super) mod edit;
pub mod lists;
pub mod live;
pub(super) mod text;

#[cfg(test)]
pub(crate) mod tests;
