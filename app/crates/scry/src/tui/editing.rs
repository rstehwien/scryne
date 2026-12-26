//! Editing in the TUI: typing in Source and Edit, checkbox toggles,
//! comments and replies in Edit, undo and redo on the shared buffer, Save with the
//! revision the draft started from, save outcomes and their lookups,
//! Review changes, and the Save, Discard or Cancel asked before an
//! unsaved draft's last view closes or the TUI quits.
//!
//! Source and Edit edit one [`super::buffer::Buffer`] per document, with
//! one cursor and one undo history; [`super::docview::edit`] keeps Edit's
//! layout and rows in step with it.
//! Rendered edits act on a [`Target`] taken from the layout and
//! checked against the document's generation before anything changes; a
//! stale one is refused and the view catches up, so an edit never lands on
//! another block. Comments and replies are ordinary Markdown blockquotes,
//! typed straight into the buffer: the first character enters Editing
//! draft, and closing the comment surface leaves the text where it is.

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use scryne_protocol::types::Id;

use super::app::{App, Effect, Hit, Overlay, Scrolls};
use super::buffer::{self, Motion};
use super::chrome::{self, Pointer};
use super::commands::{Cmd, Item, Target as CmdTarget};
use super::document::{self, DocKey, Document, Format, Queued, Saving, Showing, State, Target};
use super::docview::live::cells::OpenCell;
use super::docview::{self, cell, edit, text};
use super::glyphs::GlyphSet;
use super::host::Action;
use super::link::Command;
use super::markdown::{Kind, Rendered};
use super::panels::Resource;
use super::save::{SaveOutcome, SaveRequest, SettingsRequest};
use super::scrollbar::{Bar, Extent};
use super::style::{Role, Styles};
use crate::run::wall_ms;

/// How long the daemon may take over a save before it stops.
pub const SAVE_DEADLINE_MS: u32 = 60_000;

/// The labels a comment can start with; Tab cycles them before typing.
pub const LABELS: [&str; 5] = ["", "Note", "Question", "Decision", "Reply"];

/// A comment or reply being typed from Edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub key: DocKey,
    /// The block it goes after, as of the layout it was opened on.
    pub target: Target,
    /// Quote depth of the new text: 1 for a comment, one deeper than the
    /// quote replied to for a reply.
    pub depth: usize,
    pub reply: bool,
    pub label: usize,
    /// Once typing began: where its text starts, the cursor, and the
    /// generation after its last keystroke.
    pub typed: Option<(usize, usize, u64)>,
}

/// What an answer to a question does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Cancel,
    Quit,
    /// Close the tab, dropping its draft.
    Discard {
        tab: u64,
    },
    /// Save the draft, and close the tab once it is confirmed saved.
    SaveClose {
        key: DocKey,
        tab: u64,
    },
    /// Close tabs, dropping their drafts.
    DiscardAll(Vec<u64>),
    /// Save each draft, and close its tab once it is confirmed saved.
    SaveCloseAll(Vec<(DocKey, u64)>),
    /// Remove a workspace from the navigator.
    RemoveWorkspace(String),
    /// Forget a workspace, revoking its token first when connected.
    Forget {
        workspace: String,
        revoke: bool,
    },
    /// Remove a project at the revision seen, its sessions kept or ended.
    RemoveProject {
        workspace: String,
        project: scryne_protocol::types::Id,
        revision: scryne_protocol::types::Revision,
        sessions: super::projects::Sessions,
    },
    /// End an agent or shell at the revision seen.
    EndSession {
        workspace: String,
        session: scryne_protocol::types::Id,
        revision: scryne_protocol::types::Revision,
    },
    /// Copy text, as Copy path does.
    Copy {
        text: String,
        what: String,
    },
    /// Delete a scratch for good.
    DiscardScratch(DocKey),
    /// Edit workspace settings… on the workspace.
    EditSettings(String),
    /// Detect profiles on the workspace.
    DetectProfiles(String),
}

/// A question with choices, such as closing an unsaved draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub title: String,
    pub lines: Vec<String>,
    pub choices: Vec<(char, String, Answer)>,
}

pub(super) fn key_resource(key: &DocKey) -> Resource {
    Resource::File { workspace: key.0.clone(), path: key.1.clone() }
}

pub(super) fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Where a press or a drag is in a document's text: the row and the column
/// of it, and how many rows below the view's top the pointer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Spot {
    pub row: usize,
    pub column: usize,
    pub below: usize,
}

/// The cursor motion a key makes in a document's text: by
/// character, by word with Ctrl, by line, by `page` lines, to the line's
/// start or end, or to the text's with Ctrl.
fn motion_of(event: &KeyEvent, page: usize) -> Option<Motion> {
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    Some(match event.code {
        KeyCode::Left if ctrl => Motion::WordLeft,
        KeyCode::Right if ctrl => Motion::WordRight,
        KeyCode::Left => Motion::Left,
        KeyCode::Right => Motion::Right,
        KeyCode::Up => Motion::Up(1),
        KeyCode::Down => Motion::Down(1),
        KeyCode::PageUp => Motion::Up(page),
        KeyCode::PageDown => Motion::Down(page),
        KeyCode::Home if ctrl => Motion::Start,
        KeyCode::End if ctrl => Motion::Finish,
        KeyCode::Home => Motion::Home,
        KeyCode::End => Motion::End,
        _ => return None,
    })
}

/// The block's nearest enclosing block of a kind, itself included.
fn enclosing(rendered: &Rendered, block: usize, wanted: impl Fn(&Kind) -> bool) -> Option<usize> {
    let mut at = Some(block);
    while let Some(index) = at {
        let found = rendered.blocks.get(index)?;
        if wanted(&found.kind) {
            return Some(index);
        }
        at = found.parent;
    }
    None
}

/// The block's outermost enclosing block.
fn outermost(rendered: &Rendered, block: usize) -> usize {
    let mut at = block;
    while let Some(parent) = rendered.blocks.get(at).and_then(|found| found.parent) {
        at = parent;
    }
    at
}

/// How many quotes enclose a block, itself included.
fn quote_depth(rendered: &Rendered, block: usize) -> usize {
    let mut depth = 0;
    let mut at = Some(block);
    while let Some(index) = at {
        let Some(found) = rendered.blocks.get(index) else { break };
        if found.kind == Kind::Quote {
            depth += 1;
        }
        at = found.parent;
    }
    depth
}

/// The prefix of a quoted line `depth` deep: `> `, `> > `.
fn quote(depth: usize) -> String {
    "> ".repeat(depth)
}

/// Where text after a block goes: the end of the block's last line.
fn line_end(text: &str, after: usize) -> usize {
    let from = after.saturating_sub(1).min(text.len());
    text.get(from..).and_then(|rest| rest.find('\n')).map_or(text.len(), |at| from + at)
}

/// A dialog with lines and a row of choice buttons, raised over a dimmed
/// screen; the dialog's area and each button's, with its key and label.
/// The Enter choice is the default button.
pub fn choice_dialog(
    area: Rect,
    buf: &mut Buffer,
    title: &str,
    mut lines: Vec<Line<'static>>,
    choices: &[(char, String)],
    (styles, set): (&Styles, GlyphSet),
    pointer: Pointer,
) -> (Rect, Vec<(Rect, char, String)>) {
    lines.push(Line::from(""));
    let wide = area.width.saturating_sub(4).min(100);
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: false });
    // The rows the text takes word-wrapped, which can be more than its
    // cells over the width when long words move to the next row.
    let wrapped = paragraph.line_count(wide.saturating_sub(2).max(1));
    let height = u16::try_from(wrapped + 3).unwrap_or(u16::MAX).min(area.height.saturating_sub(2));
    let rect = Rect {
        x: area.x + (area.width - wide) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width: wide,
        height,
    };
    let inner = chrome::raised(buf, rect, area, (title, ""), styles, set);
    // The buttons' row is theirs alone, even when the text is cut short.
    paragraph.render(Rect { height: inner.height.saturating_sub(1), ..inner }, buf);
    let y = inner.bottom().saturating_sub(1);
    let buttons = choice_buttons(buf, (inner.x, y), inner.right(), choices, styles, pointer);
    (rect, buttons)
}

/// The rows `lines` take in a [`choice_dialog`] whose text is `width`
/// cells wide, word-wrapped as it draws them: a long path moves to a row
/// of its own.
pub fn dialog_rows(lines: &[Line<'static>], width: u16) -> usize {
    Paragraph::new(lines.to_vec()).wrap(Wrap { trim: false }).line_count(width.max(1))
}

/// A row of buttons from `(x, y)` up to column `right`, two cells apart:
/// each choice's label, its key's letter underlined (or put before the
/// label when the label has none); the Enter choice is the default.
pub fn choice_buttons(
    buf: &mut Buffer,
    (mut x, y): (u16, u16),
    right: u16,
    choices: &[(char, String)],
    styles: &Styles,
    pointer: Pointer,
) -> Vec<(Rect, char, String)> {
    let mut buttons = Vec::new();
    for (key, label) in choices {
        let letter = (!matches!(key, '\n' | '\u{1b}')).then_some(*key);
        let shown = match letter {
            Some(letter) if !label.chars().any(|c| c.eq_ignore_ascii_case(&letter)) => format!("{letter} {label}"),
            _ => label.clone(),
        };
        let cells = chrome::button_width(&shown);
        if x + cells > right {
            break;
        }
        let at = Rect { x, y, width: cells, height: 1 };
        let state = chrome::Button {
            default: *key == '\n',
            hovered: pointer.on(at),
            pressed: pointer.pressed == Some(*key) && pointer.on(at),
            disabled: false,
        };
        let rect = chrome::button(buf, (x, y), &shown, letter, state, styles);
        let name = match key {
            '\n' => format!("{label} (Enter)"),
            '\u{1b}' => format!("{label} (Esc)"),
            key => format!("{label} ({key})"),
        };
        buttons.push((rect, *key, name));
        x += cells + 2;
    }
    buttons
}

impl App {
    fn doc_index(&self, key: &DocKey) -> Option<usize> {
        self.workspaces().iter().position(|space| space.name == key.0)
    }

    /// Every tab showing an edited document becomes Kept.
    fn edited(&mut self, key: &DocKey) {
        let resource = key_resource(key);
        let tabs: Vec<u64> = self.panels().tabs.iter().filter(|tab| tab.view == resource).map(|tab| tab.id).collect();
        for tab in tabs {
            self.keep(tab);
        }
    }

    /// Changes a document's buffer; a refusal is the notice.
    pub(super) fn change(&mut self, key: &DocKey, change: impl FnOnce(&mut super::buffer::Buffer) -> bool) -> bool {
        let editing = self.showing(key) == Showing::Edit;
        if editing {
            self.relaid(key);
        }
        let styles = self.styles().clone();
        let Some(doc) = self.documents_mut().get_mut(key) else { return false };
        let before = if editing { edit::before(doc) } else { None };
        match doc.edit(change) {
            Ok(true) => {
                if editing {
                    edit::changed(doc, before, &styles);
                }
                self.edited(key);
                true
            }
            Ok(false) => false,
            Err(reason) => {
                self.notify(format!("Not edited: {reason}"));
                false
            }
        }
    }

    /// Keys for a focused document: typing and cursor keys in Source and
    /// Edit, the cursor and selection in Preview and Diff, scrolling
    /// elsewhere.
    pub(super) fn document_key(&mut self, key: &DocKey, event: KeyEvent) -> Vec<Effect> {
        let showing = self.showing(key);
        let format = document::format_of(&key.1);
        let Some(doc) = self.documents().get(key) else { return Vec::new() };
        let laid_out = doc.rendered().is_some();
        match showing {
            Showing::Source if doc.buffer.is_some() => self.source_key(key, event),
            Showing::Edit if doc.preview().is_some_and(|made| made.value.is_err()) => {
                // The view says why it shows no text; none is typed unseen.
                if matches!(event.code, KeyCode::Char(_) | KeyCode::Enter | KeyCode::Backspace | KeyCode::Delete) {
                    self.notify("Not edited: Edit could not lay it out; Source edits it");
                }
            }
            Showing::Edit if text::current(doc, showing).is_some() => self.source_key(key, event),
            // Read only: the cursor, selection, and Enter folding a data
            // file; a table does not fold.
            Showing::Preview if format.formatted() && laid_out => {
                if !self.caret_key(key, showing, &event)
                    && format.folds()
                    && event.code == KeyCode::Enter
                    && !event.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                {
                    self.fold_at_cursor(key);
                }
            }
            Showing::Diff if doc.patch.as_ref().is_some_and(|made| made.value.is_ok()) => {
                self.caret_key(key, showing, &event);
            }
            _ => self.scroll_key_document(key, event.code),
        }
        Vec::new()
    }

    /// A cursor key in a document's text: a motion, with Shift extending the
    /// selection, or Ctrl+A selecting all. False when the key is none of
    /// them.
    fn caret_key(&mut self, key: &DocKey, showing: Showing, event: &KeyEvent) -> bool {
        let page = self.view_height(key).saturating_sub(1).max(1);
        let motion = motion_of(event, page);
        let all = event.modifiers.contains(KeyModifiers::CONTROL) && matches!(event.code, KeyCode::Char('a' | 'A'));
        if motion.is_none() && !all {
            return false;
        }
        if showing == Showing::Edit {
            self.edit_motion(key, motion, event.modifiers.contains(KeyModifiers::SHIFT));
            return true;
        }
        let Some(doc) = self.documents_mut().get_mut(key) else { return true };
        // Word wrap: up, down, Home and End go by the rows shown.
        if showing == Showing::Source {
            doc.placed = true;
            doc.wrapped_now();
            if let (Some(motion), Some(rows), Some(buffer)) = (motion, &doc.wrapped, &mut doc.buffer)
                && let Some((offset, goal)) = rows.motion(buffer, motion)
            {
                buffer.go(offset, goal, event.modifiers.contains(KeyModifiers::SHIFT));
                doc.reveal = true;
                return true;
            }
        }
        let Some(buffer) = text::caret(doc, showing) else { return true };
        match motion {
            Some(motion) if event.modifiers.contains(KeyModifiers::SHIFT) => buffer.extend(motion),
            Some(motion) => buffer.step(motion),
            None => buffer.select_all(),
        }
        doc.reveal = true;
        true
    }

    /// Moves Edit's cursor by a key's motion, or selects all without one:
    /// up, down, Home and End go by the rows shown, and in a table left and
    /// right by its cells. The first places it.
    fn edit_motion(&mut self, key: &DocKey, motion: Option<Motion>, extend: bool) {
        self.relaid(key);
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        let before = edit::before(doc);
        doc.placed = true;
        // Left and right first go to a selection's ends.
        let selected = !extend && text::current(doc, Showing::Edit).is_some_and(|buffer| buffer.selection().is_some());
        let by_rows = motion
            .filter(|motion| !(selected && matches!(motion, Motion::Left | Motion::Right)))
            .and_then(|motion| edit::with_live(doc, |live| live.motion(motion)).flatten());
        let Some(buffer) = text::caret(doc, Showing::Edit) else { return };
        match (by_rows, motion) {
            (Some((offset, goal)), _) => buffer.go(offset, goal, extend),
            (None, Some(motion)) if extend => buffer.extend(motion),
            (None, Some(motion)) => buffer.step(motion),
            (None, None) => buffer.select_all(),
        }
        edit::moved(doc, before);
        doc.reveal = true;
    }

    pub(super) fn view_height(&self, key: &DocKey) -> usize {
        self.shown_documents()
            .into_iter()
            .find(|shown| shown.key == *key)
            .map_or(10, |shown| usize::from(shown.area.height))
    }

    fn scroll_key_document(&mut self, key: &DocKey, code: KeyCode) {
        let page = isize::try_from(self.view_height(key)).unwrap_or(10).saturating_sub(1).max(1);
        let delta = match code {
            KeyCode::Up => -1,
            KeyCode::Down => 1,
            KeyCode::PageUp => -page,
            KeyCode::PageDown => page,
            KeyCode::Home => isize::MIN / 2,
            KeyCode::End => isize::MAX / 2,
            _ => return,
        };
        self.scroll_document(key, delta);
    }

    /// Source and Edit: typed text goes in at the cursor, in place of a selection;
    /// the cursor keys move it, by word with Ctrl, and with Shift extend
    /// the selection; Ctrl+A selects all.
    fn source_key(&mut self, key: &DocKey, event: KeyEvent) {
        if self.caret_key(key, self.showing(key), &event) {
            return;
        }
        if event.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) || self.cell_key(key, event.code) {
            return;
        }
        match event.code {
            KeyCode::Char(c) => {
                let text = c.to_string();
                self.change(key, |buffer| {
                    buffer.insert(&text);
                    true
                });
            }
            // The new line starts with the current one's indentation.
            KeyCode::Enter => {
                self.change(key, |buffer| {
                    let from = buffer.selection().map_or(buffer.cursor(), |range| range.start);
                    let line = format!("{}{}", buffer.newline(), buffer.indentation(from));
                    buffer.insert(&line);
                    true
                });
            }
            // Selected lines indent by a level in the file's own style;
            // otherwise a tab goes in.
            KeyCode::Tab => {
                self.change(key, |buffer| {
                    if buffer.spans_lines() {
                        buffer.seal();
                        let unit = buffer.indent_unit();
                        return buffer.indent(&unit);
                    }
                    buffer.insert("\t");
                    true
                });
            }
            KeyCode::BackTab => {
                self.change(key, |buffer| {
                    buffer.seal();
                    let unit = buffer.indent_unit();
                    buffer.outdent(&unit)
                });
            }
            KeyCode::Backspace => {
                self.change(key, super::buffer::Buffer::backspace);
            }
            KeyCode::Delete => {
                self.change(key, super::buffer::Buffer::delete);
            }
            _ => {}
        }
    }

    /// The table's cell open at Edit's cursor, in the text as it is now.
    fn open_cell(&mut self, key: &DocKey) -> Option<OpenCell> {
        if self.showing(key) != Showing::Edit {
            return None;
        }
        self.relaid(key);
        self.documents().get(key).and_then(edit::cell)
    }

    /// A key in an open cell of a table: what is typed or deleted stays in
    /// the cell, Tab and Shift+Tab go to the next and the one before, and
    /// Enter to the one below. False when no cell is open.
    fn cell_key(&mut self, key: &DocKey, code: KeyCode) -> bool {
        let Some(open) = self.open_cell(key) else { return false };
        let along = match code {
            KeyCode::Char(c) => {
                self.change(key, |buffer| cell::insert(&open, buffer, &c.to_string()));
                return true;
            }
            KeyCode::Backspace | KeyCode::Delete => {
                self.change(key, |buffer| cell::remove(&open, buffer, code == KeyCode::Delete));
                return true;
            }
            KeyCode::Tab => Some(true),
            KeyCode::BackTab => Some(false),
            KeyCode::Enter => None,
            _ => return false,
        };
        let Some(doc) = self.documents_mut().get_mut(key) else { return true };
        if let Some(to) = edit::cell_towards(doc, along) {
            let before = edit::before(doc);
            if let Some(buffer) = text::caret(doc, Showing::Edit) {
                buffer.set_cursor(to);
            }
            edit::moved(doc, before);
            doc.reveal = true;
        } else if along != Some(false) {
            self.notify("This is the table's last row; rows are added in Source");
        }
        true
    }

    /// Folds or unfolds the object or array on the line of a data file's
    /// Preview cursor (spec 023, Data files 1); says so when the line has
    /// no marker.
    pub fn fold_at_cursor(&mut self, key: &DocKey) {
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        let line = text::preview(doc).map(|buffer| buffer.position(buffer.cursor()).0);
        if !line.is_some_and(|line| fold_line(doc, line)) {
            self.notify(if document::format_of(&key.1) == Format::Archive {
                "Fold: the cursor is not on a folder"
            } else {
                "Fold: the cursor is not on an object or array"
            });
        }
    }

    /// The block at Edit's cursor, as a target of the text's layout.
    fn selected_target(&mut self, key: &DocKey) -> Result<(Target, Rendered), String> {
        self.relaid(key);
        let doc = self.documents().get(key).ok_or("the document is not open")?;
        let rendered = doc.rendered().ok_or("Edit is still laying it out")?;
        let target = edit::target(doc).ok_or("the cursor is not in a block")?;
        Ok((target, rendered.clone()))
    }

    /// Toggles the selected task's checkbox, checked against the text it
    /// was shown from; a stale one is refused, never applied elsewhere.
    pub fn toggle_checkbox(&mut self, key: &DocKey) {
        let found = self.selected_target(key).and_then(|(target, rendered)| {
            let task = enclosing(&rendered, target.block, |kind| matches!(kind, Kind::Task { .. }))
                .ok_or("the cursor is not on a task with a checkbox")?;
            document::target_of(&rendered, task, target.generation).ok_or_else(|| "the task is gone".to_string())
        });
        let target = match found {
            Ok(target) => target,
            Err(reason) => {
                self.notify(format!("Toggle checkbox: {reason}"));
                return;
            }
        };
        let Some(doc) = self.documents().get(key) else { return };
        let range = match doc.check(&target) {
            Ok(range) => range,
            Err(reason) => {
                self.notify(format!("Toggle checkbox: {reason}"));
                return;
            }
        };
        let checked = matches!(target.kind, Kind::Task { checked: true, .. });
        let mark = if checked { "[ ]" } else { "[x]" };
        if self.change(key, |buffer| {
            let cursor = buffer.cursor();
            buffer.replace(range, mark, Some(cursor)).is_some()
        }) {
            self.notify(if checked { "Unchecked" } else { "Checked" });
        }
    }

    /// Opens the comment surface on the selected block: a reply to its
    /// quote, or a comment after its outermost block. Nothing changes
    /// until the first character is typed.
    pub fn open_comment(&mut self, key: &DocKey, reply: bool) {
        let (target, rendered) = match self.selected_target(key) {
            Ok(found) => found,
            Err(reason) => {
                self.notify(format!("Comment: {reason}"));
                return;
            }
        };
        let (anchor, depth) = if reply {
            let Some(quote) = enclosing(&rendered, target.block, |kind| *kind == Kind::Quote) else {
                self.notify("Reply: select a quoted comment to reply to");
                return;
            };
            (quote, quote_depth(&rendered, quote) + 1)
        } else {
            (outermost(&rendered, target.block), 1)
        };
        let Some(target) = document::target_of(&rendered, anchor, target.generation) else { return };
        let label = if reply { 4 } else { 0 };
        self.open_overlay(Overlay::Comment(Box::new(Comment {
            key: key.clone(),
            target,
            depth,
            reply,
            label,
            typed: None,
        })));
    }

    /// Text typed into the comment surface; false when it closed.
    fn comment_type(&mut self, comment: &mut Comment, text: &str) -> bool {
        let Some(doc) = self.documents().get(&comment.key) else { return false };
        let (at, insert) = match comment.typed {
            None => {
                // The first character: the block must still be where it was shown.
                if let Err(reason) = doc.check(&comment.target) {
                    self.notify(format!("Comment not added: {reason}"));
                    return false;
                }
                let current = doc.text().cloned().unwrap_or_else(|| Arc::from(""));
                let at = line_end(&current, comment.target.source.end);
                let label = match LABELS[comment.label] {
                    "" => String::new(),
                    label => format!("**{label}:** "),
                };
                let head = if comment.reply {
                    format!("\n{}\n{}{label}", quote(comment.depth - 1).trim_end(), quote(comment.depth))
                } else {
                    format!("\n\n{}{label}", quote(comment.depth))
                };
                (at, format!("{head}{text}"))
            }
            Some((_, cursor, generation)) => {
                if doc.generation != generation {
                    self.notify("The document changed under the comment; it is kept as typed");
                    return false;
                }
                (cursor, text.to_string())
            }
        };
        let started = comment.typed.is_none();
        let changed = self.change(&comment.key, |buffer| {
            buffer.set_cursor(at);
            buffer.insert(&insert);
            true
        });
        if !changed {
            return false;
        }
        let Some(doc) = self.documents_mut().get_mut(&comment.key) else { return false };
        let cursor = doc.buffer.as_ref().map_or(at, super::buffer::Buffer::cursor);
        let start = if started { cursor - text.len() } else { comment.typed.map_or(at, |(start, ..)| start) };
        comment.typed = Some((start, cursor, doc.generation));
        true
    }

    /// Backspace in the comment surface: within the typed text only, a
    /// continued line's quote prefix with its line break.
    fn comment_backspace(&mut self, comment: &mut Comment) -> bool {
        let Some((start, cursor, generation)) = comment.typed else { return true };
        let Some(doc) = self.documents().get(&comment.key) else { return false };
        if doc.generation != generation {
            self.notify("The document changed under the comment; it is kept as typed");
            return false;
        }
        if cursor <= start {
            return true;
        }
        let text = doc.text().cloned().unwrap_or_else(|| Arc::from(""));
        let continued = format!("\n{}", quote(comment.depth));
        let before = text.get(..cursor).unwrap_or("");
        let from = if before.ends_with(&continued) && cursor - continued.len() >= start {
            cursor - continued.len()
        } else {
            before.char_indices().next_back().map_or(start, |(index, _)| index).max(start)
        };
        self.change(&comment.key, |buffer| buffer.replace(from..cursor, "", None).is_some());
        if let Some(doc) = self.documents_mut().get_mut(&comment.key) {
            comment.typed = Some((start, from, doc.generation));
        }
        true
    }

    /// A key for the comment surface. Control keys close it and act as
    /// they would anywhere, so Ctrl+Z undoes and Ctrl+S saves.
    pub(super) fn comment_key(&mut self, mut comment: Comment, event: KeyEvent) -> Vec<Effect> {
        if event.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return self.key(event);
        }
        let open = match event.code {
            KeyCode::Esc => {
                if comment.typed.is_some() {
                    self.notify("The comment stays in the document; Ctrl+Z undoes it");
                }
                false
            }
            KeyCode::Tab if comment.typed.is_none() => {
                comment.label = (comment.label + 1) % LABELS.len();
                true
            }
            KeyCode::Char(c) => self.comment_type(&mut comment, &c.to_string()),
            KeyCode::Enter if comment.typed.is_some() => {
                let newline = format!("\n{}", quote(comment.depth));
                self.comment_type(&mut comment, &newline)
            }
            KeyCode::Backspace => self.comment_backspace(&mut comment),
            _ => true,
        };
        if open {
            self.open_overlay(Overlay::Comment(Box::new(comment)));
        }
        Vec::new()
    }

    /// Pasted text for the comment surface or a focused Source or Edit, where it
    /// replaces a selection; true when one took it. Terminals send a pasted line break as CR (xterm, VTE,
    /// Windows Terminal) or as it was copied, so CR, LF and CR LF each
    /// break a line.
    pub(super) fn paste_document(&mut self, text: &str) -> bool {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if let Some(Overlay::Comment(comment)) = self.take_overlay() {
            let mut comment = *comment;
            let flat = text.replace('\n', &format!("\n{}", quote(comment.depth)));
            if self.comment_type(&mut comment, &flat) {
                self.open_overlay(Overlay::Comment(Box::new(comment)));
            }
            return true;
        }
        let Some(Resource::File { workspace, path }) = self.focused_resource().cloned() else { return false };
        self.paste_source(&(workspace, path), &text)
    }

    /// Pasted text for a document shown as Source or Edit, in place of its
    /// selection, in the file's own line breaks, as one undo step; in a
    /// table's cell without them. False when it is shown otherwise.
    pub(super) fn paste_source(&mut self, key: &DocKey, text: &str) -> bool {
        if self.paste_find(key, text) {
            return true;
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if !self.showing(key).typed() {
            return false;
        }
        let open = self.open_cell(key);
        self.change(key, |buffer| {
            if let Some(open) = &open {
                buffer.seal();
                let changed = cell::insert(open, buffer, &text);
                buffer.seal();
                return changed;
            }
            let pasted = if buffer.newline() == "\r\n" { text.replace('\n', "\r\n") } else { text.clone() };
            // A paste is its own step, never part of the typing before it.
            buffer.seal();
            buffer.insert(&pasted);
            buffer.seal();
            true
        });
        true
    }

    /// Copy: the selected text out through the host: Source's and Edit's
    /// as written, Preview's as rendered, Diff's lines as shown; or with
    /// `as_text`, what Edit shows for its selection, without the Markdown.
    fn copy_selection(&mut self, key: &DocKey, as_text: bool) -> Vec<Effect> {
        let showing = self.showing(key);
        if as_text {
            self.relaid(key);
        }
        let Some(doc) = self.documents().get(key) else { return Vec::new() };
        let Some(buffer) = text::current(doc, showing) else { return Vec::new() };
        let copied = match (showing, doc.rendered()) {
            (Showing::Edit, Some(rendered)) if as_text => {
                buffer.selection().and_then(|range| text::text_copy(rendered, &range))
            }
            (Showing::Source | Showing::Edit, _) => buffer.selection().map(|range| buffer.text()[range].to_string()),
            (Showing::Preview, Some(rendered)) => text::preview_copy(rendered, buffer),
            (Showing::Diff, _) => text::diff_copy(buffer),
            (Showing::Preview, None) => None,
        };
        if as_text && copied.is_none() {
            self.notify("Copy as text: no text is shown for the selection; Copy copies it as written");
        }
        let what = if as_text { "the selection as text" } else { "the selection" };
        copied.map(|text| Effect::Host(Action::Copy { text, what: what.into() })).into_iter().collect()
    }

    pub fn undo(&mut self, key: &DocKey, redo: bool) {
        let done = self.change(key, |buffer| {
            buffer.seal();
            if redo { buffer.redo() } else { buffer.undo() }
        });
        if !done && self.notice().is_none() {
            self.notify(if redo { "Nothing to redo" } else { "Nothing to undo" });
        }
    }

    /// Saves a document's text with the revision its draft started from.
    /// `close`: the tab to close once confirmed.
    pub fn save_document(&mut self, key: &DocKey, close: Option<u64>) -> Vec<Effect> {
        // A scratch has no file yet: Save asks where it goes.
        if self.documents().get(key).is_some_and(|doc| doc.scratch.is_some()) {
            self.save_as(key);
            return Vec::new();
        }
        let Some(index) = self.doc_index(key) else { return Vec::new() };
        if !self.workspaces()[index].live() {
            self.notify(format!("{} is not connected; Save when it is. The draft is kept.", key.0));
            return Vec::new();
        }
        let Some(doc) = self.documents_mut().get_mut(key) else { return Vec::new() };
        if let Err(reason) = doc.editable() {
            self.notify(format!("Save: {reason}"));
            return Vec::new();
        }
        if let Some(saving) = &doc.saving {
            let text = match &saving.unknown {
                Some(_) => format!(
                    "Save: the last save's outcome is not known yet; it is looked up when {} is connected, and Save waits for that",
                    key.0
                ),
                None => "Save: a save is under way".into(),
            };
            self.notify(text);
            return Vec::new();
        }
        if let Some(queued) = &mut doc.queued {
            queued.close = close.or(queued.close);
            self.notify(format!("Save: it is sent once {} has been read again", name_of(&key.1)));
            return Vec::new();
        }
        if doc.state == State::Following && close.is_none() && !doc.deleted {
            self.notify("Nothing to save: it follows the file");
            return Vec::new();
        }
        // A revision from an earlier connection may belong to a daemon since
        // restarted, which would refuse it although the file is unchanged:
        // the file is read again first, and the save goes only if it still
        // has the base's bytes.
        if !doc.new_file && !doc.deleted && doc.content.as_ref().is_some_and(|content| content.outdated) {
            doc.queued = Some(Queued { close });
            if doc.reading.is_none() {
                doc.recheck = true;
            }
            self.notify(format!("Saving {}: reading it again first…", name_of(&key.1)));
            return Vec::new();
        }
        // A daemon's settings file is saved through its own method, checked
        // against the revision its draft started from.
        if document::is_settings(&key.1) {
            let (Some(content), Some(buffer)) = (&doc.content, &doc.buffer) else { return Vec::new() };
            let expected = document::settings_revision(&content.version);
            let text = buffer.text().clone();
            let operation = scryned::server::new_id();
            doc.refused = None;
            doc.saving = Some(Saving {
                operation: operation.clone(),
                generation: doc.generation,
                bytes: Arc::new(text.as_bytes().to_vec()),
                sent_ms: wall_ms(),
                unknown: None,
                looking: false,
                close,
                to: None,
            });
            self.notify(format!("Saving {}'s {}…", key.0, name_of(&key.1)));
            let request = SettingsRequest { operation, text, expected, deadline_ms: SAVE_DEADLINE_MS };
            return vec![Effect::Link(index, Command::SaveSettings(request))];
        }
        let (Some(location), Some(buffer)) = (&doc.location, &doc.buffer) else {
            return Vec::new();
        };
        // A new file's first save, or the restore of a deleted one, creates
        // it only if absent: no revision.
        let expected = if doc.new_file || doc.deleted {
            None
        } else {
            let Some(content) = &doc.content else { return Vec::new() };
            Some(content.version.revision.clone())
        };
        let bytes = Arc::new(buffer.text().as_bytes().to_vec());
        let operation = scryned::server::new_id();
        let request = SaveRequest {
            operation: operation.clone(),
            file: location.clone(),
            // A restore makes its folder again too, in case it went with it.
            folder: if doc.new_file {
                doc.folder.clone()
            } else if doc.deleted && location.segments.len() > 1 {
                let mut folder = location.clone();
                folder.segments.pop();
                Some(folder)
            } else {
                None
            },
            expected,
            bytes: bytes.clone(),
            deadline_ms: SAVE_DEADLINE_MS,
        };
        doc.saving = Some(Saving {
            operation,
            generation: doc.generation,
            bytes,
            sent_ms: wall_ms(),
            unknown: None,
            looking: false,
            close,
            to: None,
        });
        let verb = if doc.new_file {
            "Creating"
        } else if doc.deleted {
            "Restoring"
        } else {
            "Saving"
        };
        self.notify(format!("{verb} {}…", name_of(&key.1)));
        vec![Effect::Link(index, Command::Save(request))]
    }

    /// A save's outcome, as sent or looked up.
    pub(super) fn save_done(&mut self, workspace: &str, operation: &Id, outcome: SaveOutcome) {
        let found = self.docs().iter().find(|((name, _), doc)| {
            doc.saving
                .as_ref()
                .is_some_and(|saving| saving.operation == *operation && saving.workspace(name) == workspace)
        });
        let Some(key) = found.map(|(key, _)| key.clone()) else { return };
        let Some(doc) = self.documents_mut().get_mut(&key) else { return };
        let Some(mut saving) = doc.saving.take() else { return };
        if let Some(to) = saving.to.take() {
            self.saved_as(key, saving, *to, outcome);
            return;
        }
        let file = name_of(&key.1).to_string();
        let mut close = None;
        let created = doc.new_file;
        let restored = doc.deleted;
        let mut listed = None;
        let mut taken = false;
        let text = match outcome {
            SaveOutcome::Saved(version) => {
                let saved = if created {
                    "Created"
                } else if restored {
                    "Restored"
                } else {
                    "Saved"
                };
                if created || restored {
                    // The folders it went into show it, and any folders made
                    // for it, when listed again.
                    let mut segments: Vec<String> = version.file.segments.iter().map(|n| n.value.clone()).collect();
                    segments.pop();
                    listed = Some((version.file.root_id.clone(), segments));
                }
                doc.saved(*version, &saving.bytes, saving.generation);
                // A looked-up save's revision may be from a daemon since
                // restarted: the next save reads the file again first.
                if saving.unknown.is_some()
                    && let Some(content) = &mut doc.content
                {
                    content.outdated = true;
                }
                if doc.state == State::Following {
                    close = saving.close;
                    format!("{saved} {file}")
                } else {
                    format!("{saved} {file} as it was when you saved; your later edits stay in Editing draft")
                }
            }
            SaveOutcome::Conflict(_) if restored => {
                // On its host again, so it is read and watched. The text
                // here may be the only copy of what was deleted: it is a
                // draft, which the read does not replace.
                doc.deleted = false;
                doc.state = State::Editing;
                doc.changed = true;
                doc.recheck = true;
                format!(
                    "{file} is back on its host already, so nothing was written; your text is kept · Review changes"
                )
            }
            SaveOutcome::Conflict(_) if created => {
                // Something has the name: nothing was written, and once it
                // is looked at, a dialog offers another name or Replace.
                taken = true;
                format!("{file} already exists, so nothing was written and it is unchanged; your draft is kept")
            }
            SaveOutcome::Unknown { lookup: false, message } if created => format!(
                "{file}: whether it was created is unknown ({message}); your draft is kept, and Save creates it only if absent"
            ),
            SaveOutcome::Conflict(_) => {
                doc.changed = true;
                doc.recheck = true;
                format!("{file} changed on the server, so nothing was written; your draft is kept · Review changes")
            }
            SaveOutcome::Invalid(error) => {
                let reason = error.to_string();
                doc.refused = Some(reason.clone());
                format!("{file} was not saved: {reason}; your draft is kept")
            }
            SaveOutcome::Failed(reason) => format!("{file} was not saved: {reason}; your draft is kept"),
            SaveOutcome::NotRun(reason) => format!("{file}: {reason}; your draft is kept, and Save sends it again"),
            SaveOutcome::Unknown { lookup: true, message } => {
                // A lookup's answer waits for the next connection; a save's is looked up now.
                saving.unknown = Some(message.clone());
                doc.saving = Some(saving);
                format!("{file}: whether it was saved is not known yet ({message}); your draft is kept")
            }
            SaveOutcome::Unknown { lookup: false, message } => {
                doc.changed = true;
                doc.recheck = true;
                format!("{file}: whether it was saved is unknown ({message}); your draft is kept · Review changes")
            }
        };
        self.notify(text);
        if taken {
            self.check_taken(&key);
        }
        if let Some((root, segments)) = listed {
            self.files_changed(workspace);
            for depth in 0..=segments.len() {
                self.relist(workspace, &root, &segments[..depth]);
            }
        }
        if let Some(tab) = close {
            self.close_tab(tab);
        }
    }

    /// An earlier save looked up at connect.
    pub(super) fn earlier(
        &mut self,
        workspace: &str,
        operation: &Id,
        outcome: SaveOutcome,
        kept: Option<std::path::PathBuf>,
    ) {
        let ours = self.docs().iter().any(|((name, _), doc)| {
            doc.saving
                .as_ref()
                .is_some_and(|saving| saving.operation == *operation && saving.workspace(name) == workspace)
        });
        if ours {
            self.save_done(workspace, operation, outcome);
            return;
        }
        let ended = match &outcome {
            SaveOutcome::Saved(_) => "it was saved".to_string(),
            SaveOutcome::Conflict(_) => "it conflicted; nothing was written".to_string(),
            SaveOutcome::Invalid(error) => format!("nothing was written ({error})"),
            SaveOutcome::Failed(reason) | SaveOutcome::NotRun(reason) => format!("nothing was written ({reason})"),
            SaveOutcome::Unknown { message, .. } => format!("its outcome is unknown ({message})"),
        };
        let kept = kept.map(|path| format!("; its bytes are kept at {}", path.display())).unwrap_or_default();
        self.notify(format!("{workspace}: an earlier save {}: {ended}{kept}", operation.as_str()));
    }

    /// Lookups for saves whose outcome went unknown, once connected, and
    /// queued saves whose file has been read again.
    pub(super) fn reconcile_saves(&mut self, effects: &mut Vec<Effect>) {
        let live: Vec<bool> = self.workspaces().iter().map(super::model::Workspace::live).collect();
        let names: Vec<String> = self.workspaces().iter().map(|space| space.name.clone()).collect();
        let ready: Vec<(DocKey, Queued)> = self
            .docs()
            .iter()
            .filter(|((workspace, _), doc)| {
                names.iter().position(|name| name == workspace).is_some_and(|index| live[index])
                    && doc.reading.is_none()
                    && doc.content.as_ref().is_some_and(|content| !content.outdated)
            })
            .filter_map(|(key, doc)| doc.queued.map(|queued| (key.clone(), queued)))
            .collect();
        for (key, queued) in ready {
            if let Some(doc) = self.documents_mut().get_mut(&key) {
                doc.queued = None;
            }
            effects.extend(self.save_document(&key, queued.close));
        }
        for ((workspace, path), doc) in self.documents_mut().iter_mut() {
            let Some(saving) = doc.saving.as_mut() else { continue };
            // Save as's is looked up where it was sent.
            let Some(index) = names.iter().position(|name| name == saving.workspace(workspace)) else { continue };
            if !live[index] {
                continue;
            }
            if saving.unknown.is_some() && !saving.looking {
                saving.looking = true;
                effects.push(Effect::Link(
                    index,
                    Command::Lookup {
                        operation: saving.operation.clone(),
                        sent_ms: saving.sent_ms,
                        settings: document::is_settings(path),
                    },
                ));
            }
        }
    }

    /// The connection went: a save sent on it has an unknown outcome.
    pub(super) fn saves_lost(&mut self, workspace: &str) {
        for ((name, _), doc) in self.documents_mut().iter_mut() {
            if let Some(saving) = doc.saving.as_mut()
                && saving.workspace(name) == workspace
            {
                saving.looking = false;
                if saving.unknown.is_none() {
                    saving.unknown =
                        Some("the connection went during the save; it is looked up on reconnecting".into());
                }
            }
        }
    }

    /// Review changes: the base, your draft and the server's text.
    pub fn review(&mut self, key: &DocKey) {
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        if doc.server.is_none() {
            doc.recheck = true;
        }
        self.open_overlay(Overlay::Review { key: key.clone(), top: 0, left: 0 });
    }

    pub(super) fn review_key(&mut self, key: DocKey, (top, left): (usize, usize), code: KeyCode) -> Vec<Effect> {
        let mut top = top;
        match code {
            KeyCode::Esc => return Vec::new(),
            KeyCode::Up => top = top.saturating_sub(1),
            KeyCode::Down => top += 1,
            KeyCode::PageUp => top = top.saturating_sub(10),
            KeyCode::PageDown => top += 10,
            KeyCode::Char('k') => {
                if self.documents_mut().get_mut(&key).is_some_and(Document::keep_draft) {
                    self.notify(
                        "Draft kept: Save now replaces the server text you reviewed, checked against its revision",
                    );
                    return Vec::new();
                }
                self.notify("Keep my draft: the server's text has not arrived yet");
            }
            KeyCode::Char('t') => {
                if self.documents_mut().get_mut(&key).is_some_and(Document::take_server) {
                    self.edited(&key);
                    self.notify("Took the server text; Ctrl+Z brings your draft back");
                    return Vec::new();
                }
                self.notify("Take server text: it has not arrived yet");
            }
            KeyCode::Char('c') => {
                if let Some(text) = self.documents().get(&key).and_then(Document::text) {
                    let action = Action::Copy { text: text.to_string(), what: "the draft".into() };
                    self.open_overlay(Overlay::Review { key, top, left });
                    return vec![Effect::Host(action)];
                }
            }
            _ => {}
        }
        self.open_overlay(Overlay::Review { key, top, left });
        Vec::new()
    }

    /// Draws Review changes: base, draft and server side by side, a mark
    /// where a line differs from the base. No merge is computed. The
    /// columns scroll together, up and down and, when a line is wider
    /// than a column, sideways.
    pub(super) fn draw_review(
        &mut self,
        key: &DocKey,
        (top, left): (&mut usize, &mut usize),
        area: Rect,
        buf: &mut Buffer,
    ) {
        let rect = Rect {
            x: area.x + 1,
            y: area.y + 1,
            width: area.width.saturating_sub(2),
            height: area.height.saturating_sub(2),
        };
        let title = format!("Review changes · {} · nothing is merged", name_of(&key.1));
        let inner = chrome::raised(buf, rect, area, (&title, ""), &self.styles().clone(), self.glyphs().set());
        self.record([(rect, Hit::Overlay)]);
        if inner.height < 4 || inner.width < 12 {
            return;
        }
        let Some(doc) = self.documents().get(key) else { return };
        let base = doc.content.as_ref().map(|content| content.text.clone());
        let draft = doc.text().cloned();
        let server = doc.server.as_ref().map(|content| content.text.clone());
        let revision = |content: Option<&document::Content>| {
            content.map_or_else(|| "-".to_string(), |content| content.version.revision.as_str().to_string())
        };
        let explain = if server.is_some() && doc.new_file {
            "A file with this name already exists. Keep your draft to replace it on the next Save, checked against the revision shown; take its text; or copy your draft. Nothing is merged."
        } else if server.is_some() {
            "The file changed on the server after your draft started. Keep your draft, take the server's text, or copy your draft; nothing is merged."
        } else {
            "Reading the server's text…"
        };
        buf.set_stringn(inner.x, inner.y, explain, usize::from(inner.width), self.styles().of(Role::Text));
        let column = inner.width / 3;
        let base_header = if doc.new_file {
            "Base · none: a new file".to_string()
        } else {
            format!("Base · {}", revision(doc.content.as_ref()))
        };
        let headers = [
            base_header,
            format!("Your draft · generation {}", doc.generation),
            format!("Server · {}", revision(doc.server.as_ref())),
        ];
        let bold = self.styles().of(Role::Title);
        for (index, header) in headers.iter().enumerate() {
            let x = inner.x + column * u16::try_from(index).unwrap_or(0);
            buf.set_stringn(x, inner.y + 1, header, usize::from(column.saturating_sub(1)), bold);
        }
        let lines = |text: &Option<Arc<str>>| -> Vec<String> {
            text.as_ref().map(|text| text.lines().map(str::to_string).collect()).unwrap_or_default()
        };
        let (base, draft, server) = (lines(&base), lines(&draft), lines(&server));
        let total = base.len().max(draft.len()).max(server.len());
        // Each column's text runs from after its mark to before its bar.
        let room = column.saturating_sub(2);
        let widest =
            [&base, &draft, &server].iter().flat_map(|side| side.iter()).map(|line| buffer::columns(line)).max();
        let wide = widest.unwrap_or(0) > usize::from(room);
        let track = inner.height.saturating_sub(3);
        // A row at the bottom holds the bars sideways when a line is wider.
        let body = track.saturating_sub(u16::from(wide && track > 1));
        *top = (*top).min(total.saturating_sub(usize::from(body)));
        *left = (*left).min(widest.unwrap_or(0).saturating_sub(usize::from(room)));
        let (differs, plain) = (self.styles().of(Role::GitModified), self.styles().of(Role::Text));
        for row in 0..usize::from(body) {
            let index = *top + row;
            if index >= total {
                break;
            }
            let y = inner.y + 2 + u16::try_from(row).unwrap_or(0);
            let base_line = base.get(index).map_or("", String::as_str);
            for (column_index, side) in [&base, &draft, &server].into_iter().enumerate() {
                let line = side.get(index).map_or("", String::as_str);
                let x = inner.x + column * u16::try_from(column_index).unwrap_or(0);
                let mark = if column_index > 0 && line != base_line { "▌" } else { " " };
                buf.set_stringn(x, y, mark, 1, differs);
                let shown = docview::shift(&Line::styled(line.to_string(), plain), *left);
                shown.render(Rect { x: x + 1, y, width: room, height: 1 }, buf);
            }
        }
        // Each column's last cell holds its bar, and its bottom row its
        // bar sideways; the three scroll together.
        let extent = Extent::new(total, usize::from(body), *top);
        let across = Extent::new(widest.unwrap_or(0), usize::from(room), *left);
        for index in 0..3 {
            let x = inner.x + column * index;
            let rows = Rect { x, y: inner.y + 2, width: column, height: track };
            if let Some(bar) = Bar::vertical(rows, extent) {
                self.draw_bar(buf, bar, Scrolls::Review, (true, Role::SurfaceRaised));
            }
            let text = Rect { x: x + 1, width: room, ..rows };
            if let Some(bar) = Bar::horizontal(text, across).filter(|_| wide) {
                self.draw_bar(buf, bar, Scrolls::Review, (true, Role::SurfaceRaised));
            }
        }
        let choices: Vec<(char, String)> =
            [('k', "Keep my draft"), ('t', "Take server text"), ('c', "Copy draft"), ('\u{1b}', "Close")]
                .map(|(key, label)| (key, label.to_string()))
                .into();
        let y = inner.bottom().saturating_sub(1);
        let styles = self.styles().clone();
        let buttons = choice_buttons(buf, (inner.x, y), inner.right(), &choices, &styles, self.overlay_pointer());
        self.record_buttons(buttons);
    }

    /// Draws the comment surface at the bottom of the panels.
    pub(super) fn draw_comment(&mut self, comment: &Comment, area: Rect, buf: &mut Buffer) {
        let height = 7.min(area.height);
        let rect = Rect {
            x: area.x + 1,
            y: area.bottom().saturating_sub(height),
            width: area.width.saturating_sub(2),
            height,
        };
        let what = if comment.reply { "Reply" } else { "Add comment here" };
        let title = format!("{what} · {}", name_of(&comment.key.1));
        let inner = chrome::raised(buf, rect, area, (&title, ""), &self.styles().clone(), self.glyphs().set());
        self.record([(rect, Hit::Overlay)]);
        let typed = comment.typed.and_then(|(start, cursor, _)| {
            let text = self.documents().get(&comment.key)?.text()?.clone();
            text.get(start..cursor).map(|typed| typed.replace(&format!("\n{}", quote(comment.depth)), " ⏎ "))
        });
        let label = match LABELS[comment.label] {
            "" => "none".to_string(),
            label => label.to_string(),
        };
        let mut lines = Vec::new();
        if comment.typed.is_none() {
            lines
                .push(Line::from(format!("Label: {label} (Tab changes it) · type to add it after the selected block")));
        }
        lines.push(Line::from(vec![
            Span::raw("› "),
            Span::raw(typed.unwrap_or_default()),
            Span::styled("▏", self.styles().of(Role::Text).add_modifier(Modifier::SLOW_BLINK)),
        ]));
        lines.push(Line::styled(
            "It goes into the document as you type · Enter new line · Esc closes, keeping it · Ctrl+Z undoes",
            self.styles().of(Role::TextMuted),
        ));
        Paragraph::new(lines).wrap(Wrap { trim: false }).render(inner, buf);
    }

    pub(super) fn ask_key(&mut self, ask: Ask, code: KeyCode) -> Vec<Effect> {
        let key = match code {
            KeyCode::Char(c) => c.to_ascii_lowercase(),
            // The default choice, where a question has one.
            KeyCode::Enter => '\n',
            KeyCode::Esc => 'c',
            _ => {
                self.open_overlay(Overlay::Ask(Box::new(ask)));
                return Vec::new();
            }
        };
        let Some((_, _, answer)) = ask.choices.iter().find(|(choice, ..)| *choice == key).cloned() else {
            self.open_overlay(Overlay::Ask(Box::new(ask)));
            return Vec::new();
        };
        match answer {
            Answer::Cancel => Vec::new(),
            Answer::Quit => vec![Effect::Quit],
            Answer::Discard { tab } => {
                self.notify("Closed; the draft was discarded");
                self.discard_close(tab);
                Vec::new()
            }
            Answer::DiscardAll(tabs) => {
                self.notify("Closed; the drafts were discarded");
                for tab in tabs {
                    self.discard_close(tab);
                }
                Vec::new()
            }
            Answer::SaveClose { key, tab } => self.save_document(&key, Some(tab)),
            Answer::SaveCloseAll(drafts) => {
                drafts.into_iter().flat_map(|(key, tab)| self.save_document(&key, Some(tab))).collect()
            }
            Answer::RemoveWorkspace(workspace) => self.remove_workspace(&workspace),
            Answer::Forget { workspace, revoke } => self.forget(&workspace, revoke),
            Answer::RemoveProject { workspace, project, revision, sessions } => {
                self.remove_project(&workspace, &project, revision, sessions)
            }
            Answer::EndSession { workspace, session, revision } => self.end_session(&workspace, &session, revision),
            Answer::Copy { text, what } => vec![Effect::Host(Action::Copy { text, what })],
            Answer::DiscardScratch(key) => {
                self.discard_scratch(&key);
                Vec::new()
            }
            Answer::EditSettings(workspace) => {
                self.edit_settings(&workspace);
                Vec::new()
            }
            Answer::DetectProfiles(workspace) => self.detect_profiles(&workspace),
        }
    }

    pub(super) fn draw_ask(&mut self, ask: &Ask, area: Rect, buf: &mut Buffer) {
        let lines = ask.lines.iter().map(|line| Line::from(line.clone())).collect();
        let choices: Vec<(char, String)> = ask.choices.iter().map(|(key, label, _)| (*key, label.clone())).collect();
        let (rect, buttons) = choice_dialog(
            area,
            buf,
            &ask.title,
            lines,
            &choices,
            (self.styles(), self.glyphs().set()),
            self.overlay_pointer(),
        );
        self.record([(rect, Hit::Overlay)]);
        self.record_buttons(buttons);
    }

    /// Whether a document has changes not yet saved: its tab shows the
    /// modified mark in place of its close button. A scratch has no file
    /// to save to and closes without asking, so it never shows it.
    pub fn modified(&self, key: &DocKey) -> bool {
        self.docs().get(key).is_some_and(|doc| {
            doc.scratch.is_none() && (doc.state == State::Editing || doc.saving.is_some() || doc.queued.is_some())
        })
    }

    /// Documents with a draft or a save not settled yet.
    pub(super) fn unsettled(&self) -> Vec<DocKey> {
        self.docs()
            .iter()
            .filter(|(_, doc)| doc.state == State::Editing || doc.saving.is_some() || doc.queued.is_some())
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Quits, keeping every draft in the recovery store for the next
    /// launch; asks first when drafts would be lost because it cannot.
    pub fn quit(&mut self) -> Vec<Effect> {
        // A scratch is never asked about: it is kept, or not, as a draft is.
        let drafts: Vec<DocKey> = self.unsettled().into_iter().filter(|key| !document::is_scratch(&key.1)).collect();
        if drafts.is_empty() {
            return vec![Effect::Quit];
        }
        self.checkpoint(true);
        let Err(reason) = self.recovery().keeps_drafts() else { return vec![Effect::Quit] };
        let names: Vec<&str> = drafts.iter().map(|key| name_of(&key.1)).collect();
        self.open_overlay(Overlay::Ask(Box::new(Ask {
            title: "Unsaved drafts".into(),
            lines: vec![
                format!("Not saved: {}.", names.join(", ")),
                format!("They are lost if you quit now: {reason}."),
            ],
            choices: vec![('q', "Quit, losing them".into(), Answer::Quit), ('c', "Cancel".into(), Answer::Cancel)],
        })));
        Vec::new()
    }

    /// The document with an unsaved draft a tab shows, if any; a scratch's
    /// tab closes without asking, hiding it.
    fn draft_in(&self, tab: u64) -> Option<DocKey> {
        let Some(Resource::File { workspace, path }) = self.panels().tab(tab).map(|found| &found.view) else {
            return None;
        };
        if document::is_scratch(path) {
            return None;
        }
        let key = (workspace.clone(), path.clone());
        self.unsettled().contains(&key).then_some(key)
    }

    /// Before closing a tab: asks Save, Discard or Cancel when it shows a
    /// document with an unsaved draft. True when it asked.
    pub fn guard_close(&mut self, tab: u64) -> bool {
        let Some(key) = self.draft_in(tab) else { return false };
        let choices = vec![
            ('s', "Save and close".into(), Answer::SaveClose { key: key.clone(), tab }),
            ('d', "Discard and close".into(), Answer::Discard { tab }),
            ('c', "Cancel".into(), Answer::Cancel),
        ];
        self.open_overlay(Overlay::Ask(Box::new(Ask {
            title: "Close an unsaved draft?".into(),
            lines: vec![
                format!("{} has changes in Editing draft.", name_of(&key.1)),
                "Save closes it only once the save is confirmed; a conflict or failure keeps it open.".into(),
            ],
            choices,
        })));
        true
    }

    /// Closes tabs, such as Close others does: those with no unsaved draft
    /// at once, then asks about the drafts, one as Close asks, several
    /// together. Sessions keep running.
    pub fn close_tabs(&mut self, tabs: &[u64]) {
        let mut drafts = Vec::new();
        for &tab in tabs {
            match self.draft_in(tab) {
                Some(key) => drafts.push((key, tab)),
                None => self.close_tab(tab),
            }
        }
        if let [(_, tab)] = drafts.as_slice() {
            self.guard_close(*tab);
            return;
        }
        if drafts.is_empty() {
            return;
        }
        let names: Vec<&str> = drafts.iter().map(|(key, _)| name_of(&key.1)).collect();
        let tabs = drafts.iter().map(|(_, tab)| *tab).collect();
        let choices = vec![
            ('s', "Save and close them".into(), Answer::SaveCloseAll(drafts.clone())),
            ('d', "Discard and close them".into(), Answer::DiscardAll(tabs)),
            ('c', "Cancel".into(), Answer::Cancel),
        ];
        self.open_overlay(Overlay::Ask(Box::new(Ask {
            title: "Close unsaved drafts?".into(),
            lines: vec![
                format!("{} have changes in Editing draft.", names.join(", ")),
                "Save closes each only once its save is confirmed; a conflict or failure keeps it open. Cancel keeps them open.".into(),
            ],
            choices,
        })));
    }

    /// Closes a tab, dropping its draft unless another view keeps it.
    fn discard_close(&mut self, tab: u64) {
        let shown = self.panels().tab(tab).map(|found| found.view.clone());
        self.close_tab(tab);
        // The draft goes with its last view; another keeps it.
        if let Some(Resource::File { workspace, path }) = shown {
            let key = (workspace, path);
            if self.panels().find(&key_resource(&key)).is_none() {
                self.discard_draft(&key);
            }
        }
    }

    /// Why an editing command cannot run on a document now.
    pub(super) fn check_editing(&self, cmd: Cmd, key: &DocKey) -> Result<(), String> {
        let doc = self.documents().get(key).ok_or("the document is not open")?;
        let showing = self.showing(key);
        match cmd {
            Cmd::SaveAs if document::is_settings(&key.1) => {
                return Err("a daemon's settings file is saved in place, through its daemon".into());
            }
            // A scratch's Save is Save as.
            Cmd::Save | Cmd::SaveAs if cmd == Cmd::SaveAs || doc.scratch.is_some() => self.check_save_as(key)?,
            Cmd::Save => {
                doc.editable()?;
                if !self.workspace(&key.0).is_some_and(super::model::Workspace::live) {
                    return Err(format!("{} is not connected; the draft is kept", key.0));
                }
                if doc.saving.as_ref().is_some_and(|saving| saving.unknown.is_some()) {
                    return Err("the last save's outcome is being looked up".into());
                }
                if doc.saving.is_some() {
                    return Err("a save is under way".into());
                }
                if doc.queued.is_some() {
                    return Err("a save is waiting for the file to be read again".into());
                }
                if doc.state == State::Following && !doc.deleted {
                    return Err("nothing to save: it follows the file".into());
                }
            }
            Cmd::Undo if !doc.buffer.as_ref().is_some_and(super::buffer::Buffer::can_undo) => {
                return Err("nothing to undo".into());
            }
            Cmd::Redo if !doc.buffer.as_ref().is_some_and(super::buffer::Buffer::can_redo) => {
                return Err("nothing to redo".into());
            }
            Cmd::CopyAsText => {
                if showing != Showing::Edit {
                    return Err("Copy as text copies from Edit of a Markdown file; Copy copies the text here".into());
                }
                let buffer = text::current(doc, showing).ok_or("select text first")?;
                buffer.selection().ok_or("select text first")?;
                doc.rendered().ok_or("Edit is still laying it out")?;
            }
            Cmd::FindInDocument => self.findable(key)?,
            Cmd::GoToLine | Cmd::SetLanguage => self.check_goto(cmd, key)?,
            Cmd::ReplaceInDocument => self.replaceable(key)?,
            // A paste while typing goes to the find bar lands there.
            Cmd::Paste if doc.find.as_ref().is_some_and(|find| find.active) => {}
            Cmd::Cut | Cmd::Copy | Cmd::Paste if !showing.typed() => {
                if cmd != Cmd::Copy {
                    return Err("Preview and Diff are not edited as text; use Source".into());
                }
                if showing == Showing::Preview && !document::format_of(&key.1).formatted() {
                    return Err("an image has no text to copy; Copy path copies where it is".into());
                }
                let buffer = text::current(doc, showing).ok_or("select text first")?;
                buffer.selection().ok_or("select text first")?;
            }
            Cmd::Cut | Cmd::Copy | Cmd::Paste => {
                let buffer = text::current(doc, showing).ok_or("the document has no text yet")?;
                if cmd != Cmd::Paste && buffer.selection().is_none() {
                    return Err("select text first".into());
                }
                if cmd != Cmd::Copy {
                    doc.editable()?;
                }
            }
            Cmd::ToggleCheckbox | Cmd::AddComment | Cmd::Reply => {
                if showing != Showing::Edit {
                    return Err("checkboxes and comments are for Edit of a Markdown file".into());
                }
                doc.editable()?;
            }
            Cmd::ReviewChanges if !doc.changed && doc.server.is_none() => {
                return Err("the file has not changed on the server under a draft".into());
            }
            Cmd::ExportDraft if doc.state != State::Editing => {
                return Err("only a document in Editing draft has a draft to export".into());
            }
            _ => {}
        }
        Ok(())
    }

    /// Runs an editing command on a checked target.
    pub(super) fn run_editing(&mut self, cmd: Cmd, target: &CmdTarget) -> Vec<Effect> {
        let Item::File { workspace, path } = &target.item else { return Vec::new() };
        let key = (workspace.clone(), path.clone());
        match cmd {
            Cmd::Save => return self.save_document(&key, None),
            Cmd::SaveAs => self.save_as(&key),
            Cmd::Undo => self.undo(&key, false),
            Cmd::Redo => self.undo(&key, true),
            Cmd::Copy => return self.copy_selection(&key, false),
            Cmd::CopyAsText => return self.copy_selection(&key, true),
            Cmd::Cut => {
                let copied = self.copy_selection(&key, false);
                let open = self.open_cell(&key);
                // Taken out as one step of its own.
                self.change(&key, |buffer| {
                    buffer.seal();
                    let cut = match &open {
                        Some(open) => cell::remove(open, buffer, false),
                        None => buffer.backspace(),
                    };
                    buffer.seal();
                    cut
                });
                return copied;
            }
            Cmd::Paste => {
                self.documents_mut().paste_into(key);
                return vec![Effect::Host(Action::Paste)];
            }
            Cmd::ToggleCheckbox => self.toggle_checkbox(&key),
            Cmd::AddComment => self.open_comment(&key, false),
            Cmd::Reply => self.open_comment(&key, true),
            Cmd::ReviewChanges => self.review(&key),
            Cmd::ExportDraft => return self.export_draft(&key),
            Cmd::FindInDocument => self.open_find(&key, false),
            Cmd::ReplaceInDocument => self.open_find(&key, true),
            _ => {}
        }
        Vec::new()
    }

    /// A click in a document at a place in its text, as a right-click
    /// makes it: the cursor goes there, a selection the click is inside
    /// kept so the menu acts on it.
    pub(super) fn document_click(&mut self, tab: u64, spot: Option<Spot>) {
        let Some((key, showing)) = self.clicked_document(tab) else { return };
        let Some(spot) = spot else { return };
        let Some(doc) = self.documents_mut().get_mut(&key) else { return };
        doc.pressed = None;
        if let Some((_, offset)) = caret_offset(doc, showing, (spot.row, spot.column))
            && let Some(buffer) = text::caret(doc, showing)
            && !buffer.selection().is_some_and(|range| range.contains(&offset) || range.end == offset)
        {
            buffer.set_cursor(offset);
            placed(doc, showing, spot.below);
        }
    }

    /// Focuses a document's tab; its document, laid out as its text is now,
    /// and what its view shows.
    fn clicked_document(&mut self, tab: u64) -> Option<(DocKey, Showing)> {
        let found = self.panels().tab(tab).cloned()?;
        self.set_focus(super::app::Point { group: found.group, tab: Some(tab) });
        let Resource::File { workspace, path } = found.view else { return None };
        let key = (workspace, path);
        self.relaid(&key);
        let showing = self.showing(&key);
        Some((key, showing))
    }

    /// A left press in a document's text: the `clicks`-th in a row puts
    /// the cursor there, selects the word, or selects the line, and the
    /// next after a line starts again; with Shift it extends the selection
    /// to there. Every view alike (Selection 2 and 5).
    pub(super) fn source_press(&mut self, tab: u64, spot: Spot, clicks: u8, shift: bool) {
        let Some((key, showing)) = self.clicked_document(tab) else { return };
        let folds = document::format_of(&key.1).folds();
        let Some(doc) = self.documents_mut().get_mut(&key) else { return };
        super::find::release(doc);
        let Some((mut line, mut offset)) = caret_offset(doc, showing, (spot.row, spot.column)) else { return };
        // A data file's or archive's fold marker: a click folds or
        // unfolds, the cursor going to its line.
        let marker = folds && showing == Showing::Preview && on_marker(doc, line, spot.column) && !shift && clicks == 1;
        if marker && fold_line(doc, line) {
            if let Some(buffer) = text::caret(doc, showing) {
                buffer.set_cursor(buffer.line_start(line));
            }
            return;
        }
        let pressed = doc.pressed.take();
        let Some(buffer) = text::caret(doc, showing) else { return };
        let click = clicks.saturating_sub(1) % 3;
        if shift {
            buffer.select_to(offset);
        } else {
            // In Edit the first press may have opened the line, and so moved
            // the text under the pointer: the next act on what it pressed.
            if showing == Showing::Edit
                && click > 0
                && let Some(at) = pressed
                && (buffer.cursor() == at || buffer.selection() == Some(buffer.word_at(at)))
            {
                (line, offset) = (buffer.position(at).0, at);
            }
            match click {
                0 => buffer.set_cursor(offset),
                1 => buffer.select(buffer.word_at(offset)),
                // The cursor stays on the line in Edit, which keeps it open.
                _ if showing == Showing::Edit => {
                    let range = buffer.line_range(line);
                    buffer.set_cursor(range.end);
                    buffer.select_to(range.start);
                }
                _ => buffer.select(buffer.line_range(line)),
            }
            doc.pressed = Some(offset);
        }
        placed(doc, showing, spot.below);
    }

    /// A drag in a document's text to a cell, its text area being `area`:
    /// the selection extends to the row and column there; past an edge of
    /// the area, to the row or column beyond it, which scrolls into view.
    pub(super) fn source_drag(&mut self, tab: u64, area: Rect, (x, y): (u16, u16)) {
        let Some(Resource::File { workspace, path }) = self.panels().tab(tab).map(|found| found.view.clone()) else {
            return;
        };
        let key = (workspace, path);
        self.relaid(&key);
        let showing = self.showing(&key);
        let Some(doc) = self.documents_mut().get_mut(&key) else { return };
        let top = doc.scroll(showing.presentation());
        let row = if y < area.y {
            top.saturating_sub(1)
        } else if y >= area.bottom() {
            top + usize::from(area.height)
        } else {
            top + usize::from(y - area.y)
        };
        let left = match (showing, doc.rendered()) {
            (Showing::Source, _) => doc.hscroll,
            (Showing::Edit, _) => edit::block(doc, row).map_or(0, |(_, left)| left),
            (Showing::Diff, _) => doc.diff_hscroll,
            (Showing::Preview, Some(rendered)) => {
                let block = doc
                    .laid_rows()
                    .get(row)
                    .and_then(|shown| rendered.pieces.get(shown.piece()))
                    .and_then(|piece| piece.block());
                block.and_then(|block| doc.block_hscroll.get(&block)).copied().unwrap_or(0)
            }
            (Showing::Preview, None) => 0,
        };
        let column = if x < area.x {
            left.saturating_sub(1)
        } else if x >= area.right() {
            left + usize::from(area.width)
        } else {
            left + usize::from(x - area.x)
        };
        let Some((_, offset)) = caret_offset(doc, showing, (row, column)) else { return };
        let Some(buffer) = text::caret(doc, showing) else { return };
        if showing == Showing::Edit && buffer.cursor() == offset {
            return;
        }
        buffer.select_to(offset);
        placed(doc, showing, usize::from(y.clamp(area.y, area.bottom().saturating_sub(1)) - area.y));
        doc.reveal = true;
    }
}

/// After the mouse put the cursor in a text that is typed in: it is placed,
/// and in Edit its row stays under the pointer, `below` the view's top,
/// whatever opened and closed.
fn placed(doc: &mut Document, showing: Showing, below: usize) {
    doc.placed |= showing.typed();
    if showing == Showing::Edit {
        edit::hold(doc, below);
    }
}

/// Folds or unfolds the object or array a data file's Preview line opens;
/// false when the line has no marker.
fn fold_line(doc: &mut Document, line: usize) -> bool {
    let Some(path) = doc.rendered().and_then(|rendered| super::data::fold_at(rendered, line)).map(str::to_string)
    else {
        return false;
    };
    super::data::toggle(&mut doc.folded, &path);
    true
}

/// The cells a fold marker takes: at a data file's Preview line's start,
/// after an archive's row's indent.
const MARKER: usize = 2;

/// Whether `column` of a Preview line is on its fold marker: the two
/// cells after the line's indent.
fn on_marker(doc: &mut Document, line: usize, column: usize) -> bool {
    let Some(buffer) = text::preview(doc) else { return false };
    let text = buffer.line(line);
    let lead = text.len() - text.trim_start_matches(' ').len();
    (lead..lead + MARKER).contains(&column)
}

/// The line, and the offset in a presentation's text, that a view row and
/// a column of it show.
fn caret_offset(doc: &mut Document, showing: Showing, (row, column): (usize, usize)) -> Option<(usize, usize)> {
    if showing == Showing::Edit {
        let offset = edit::offset_at(doc, (row, column))?;
        return Some((text::current(doc, showing)?.position(offset).0, offset));
    }
    if showing == Showing::Source {
        doc.wrapped_now();
        if let (Some(rows), Some(buffer)) = (&doc.wrapped, &doc.buffer) {
            return Some((rows.row(row).line, rows.offset_at(buffer, row, column)));
        }
    }
    let line = caret_line(doc, showing, row);
    let buffer = text::caret(doc, showing)?;
    Some((line, buffer.offset_at(line, column)))
}

/// The line of a presentation's text a view row shows: Diff's rows, and
/// Source's without word wrap, are their lines; Preview's show its pieces.
fn caret_line(doc: &Document, showing: Showing, row: usize) -> usize {
    match (showing, doc.rendered()) {
        (Showing::Preview, Some(_)) => text::line_of(doc.laid_rows(), row),
        _ => row,
    }
}

#[cfg(test)]
mod tests;
