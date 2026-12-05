//! The shared edit buffer: one per document, whichever views edit it.
//!
//! The text is a [`ropey::Rope`]; positions outside this module are byte
//! offsets on character boundaries, as Markdown source ranges are. Every
//! change is recorded as a step of replacements with the cursor before and
//! after, so undo and redo restore text and cursor together. Typing and
//! backspacing coalesce into one step until something else happens; any
//! other change, a cursor move or [`Buffer::seal`] ends the step.
//!
//! The buffer knows nothing of files, saves or generations: the document
//! that owns it bumps its generation for every change made here.

use std::cell::OnceCell;
use std::ops::Range;
use std::sync::Arc;

use ropey::Rope;

use super::glyphs::width as cells;

/// One replacement: `removed` was at `at`, `inserted` is there now.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Change {
    at: usize,
    removed: String,
    inserted: String,
}

/// What a step may still take in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    Typing,
    Deleting,
}

/// An undoable step: its changes in order, the cursor before and after.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    changes: Vec<Change>,
    before: usize,
    after: usize,
}

/// A document's text, cursor and undo history.
#[derive(Debug)]
pub struct Buffer {
    rope: Rope,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The last step takes more typing or deleting.
    open: Option<Open>,
    /// The text as one string, made when first asked for after a change.
    text: OnceCell<Arc<str>>,
    /// Byte offset of the cursor.
    cursor: usize,
    /// The column, in cells, that up and down keep to.
    goal: Option<usize>,
    /// Enter inserts `\r\n`: the text's lines end that way.
    crlf: bool,
}

impl Buffer {
    pub fn new(text: &str) -> Self {
        let cell = OnceCell::new();
        let _ = cell.set(Arc::from(text));
        Self {
            rope: Rope::from_str(text),
            undo: Vec::new(),
            redo: Vec::new(),
            open: None,
            text: cell,
            cursor: 0,
            goal: None,
            crlf: text.contains("\r\n"),
        }
    }

    /// The text, made once per change.
    pub fn text(&self) -> &Arc<str> {
        self.text.get_or_init(|| Arc::from(self.rope.to_string()))
    }

    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_bytes() == 0
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The line break Enter inserts.
    pub fn newline(&self) -> &'static str {
        if self.crlf { "\r\n" } else { "\n" }
    }

    /// Ends the open step: the next change starts a new one.
    pub fn seal(&mut self) {
        self.open = None;
    }

    /// A byte offset on a character boundary at or before `offset`.
    fn boundary(&self, offset: usize) -> usize {
        let offset = offset.min(self.len());
        self.rope.char_to_byte(self.rope.byte_to_char(offset))
    }

    fn valid(&self, range: &Range<usize>) -> bool {
        range.start <= range.end
            && range.end <= self.len()
            && self.boundary(range.start) == range.start
            && self.boundary(range.end) == range.end
    }

    /// Applies one change to the rope; returns what it replaced.
    fn apply(&mut self, at: usize, remove: usize, insert: &str) -> String {
        let start = self.rope.byte_to_char(at);
        let end = self.rope.byte_to_char(at + remove);
        let removed = self.rope.slice(start..end).to_string();
        self.rope.remove(start..end);
        self.rope.insert(start, insert);
        self.text = OnceCell::new();
        removed
    }

    /// Replaces `range` with `with` as one undoable step and puts the
    /// cursor at `cursor`, or after the inserted text. `None` when the
    /// range is not on character boundaries inside the text; nothing changes.
    pub fn replace(&mut self, range: Range<usize>, with: &str, cursor: Option<usize>) -> Option<()> {
        if !self.valid(&range) {
            return None;
        }
        let before = self.cursor;
        let removed = self.apply(range.start, range.len(), with);
        let after = cursor.unwrap_or(range.start + with.len()).min(self.len());
        self.cursor = self.boundary(after);
        self.goal = None;
        self.open = None;
        self.undo.push(Step {
            changes: vec![Change { at: range.start, removed, inserted: with.to_string() }],
            before,
            after: self.cursor,
        });
        self.redo.clear();
        Some(())
    }

    /// Replaces the whole text as one undoable step, cursor kept in bounds.
    pub fn replace_all(&mut self, with: &str) {
        let keep = self.cursor;
        let len = self.len();
        let _ = self.replace(0..len, with, Some(keep.min(with.len())));
    }

    /// Inserts typed text at the cursor; consecutive typing is one step.
    pub fn insert(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let at = self.cursor;
        let before = self.cursor;
        self.apply(at, 0, text);
        self.cursor = at + text.len();
        self.goal = None;
        self.redo.clear();
        if self.open == Some(Open::Typing)
            && let Some(step) = self.undo.last_mut()
            && let Some(last) = step.changes.last_mut()
            && last.at + last.inserted.len() == at
        {
            last.inserted.push_str(text);
            step.after = self.cursor;
            return;
        }
        self.undo.push(Step {
            changes: vec![Change { at, removed: String::new(), inserted: text.to_string() }],
            before,
            after: self.cursor,
        });
        self.open = Some(Open::Typing);
    }

    /// Deletes the character before the cursor, a CRLF as one; false at
    /// the start. Consecutive backspaces are one step.
    pub fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let char_index = self.rope.byte_to_char(self.cursor);
        let mut start = self.rope.char_to_byte(char_index - 1);
        if self.rope.char(char_index - 1) == '\n' && char_index >= 2 && self.rope.char(char_index - 2) == '\r' {
            start = self.rope.char_to_byte(char_index - 2);
        }
        self.delete_range(start..self.cursor, true);
        true
    }

    /// Deletes the character after the cursor; false at the end.
    pub fn delete(&mut self) -> bool {
        if self.cursor >= self.len() {
            return false;
        }
        let char_index = self.rope.byte_to_char(self.cursor);
        let mut end = self.rope.char_to_byte(char_index + 1);
        if self.rope.char(char_index) == '\r'
            && self.rope.len_chars() > char_index + 1
            && self.rope.char(char_index + 1) == '\n'
        {
            end = self.rope.char_to_byte(char_index + 2);
        }
        self.delete_range(self.cursor..end, false);
        true
    }

    fn delete_range(&mut self, range: Range<usize>, backwards: bool) {
        let before = self.cursor;
        let removed = self.apply(range.start, range.len(), "");
        self.cursor = range.start;
        self.goal = None;
        self.redo.clear();
        if backwards
            && self.open == Some(Open::Deleting)
            && let Some(step) = self.undo.last_mut()
            && let Some(last) = step.changes.last_mut()
            && last.inserted.is_empty()
            && last.at == range.end
        {
            last.at = range.start;
            last.removed.insert_str(0, &removed);
            step.after = self.cursor;
            return;
        }
        self.undo.push(Step {
            changes: vec![Change { at: range.start, removed, inserted: String::new() }],
            before,
            after: self.cursor,
        });
        self.open = if backwards { Some(Open::Deleting) } else { None };
    }

    /// Undoes the last step; false when there is none.
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else { return false };
        for change in step.changes.iter().rev() {
            self.apply(change.at, change.inserted.len(), &change.removed);
        }
        self.cursor = self.boundary(step.before);
        self.goal = None;
        self.open = None;
        self.redo.push(step);
        true
    }

    /// Redoes the last undone step; false when there is none.
    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else { return false };
        for change in &step.changes {
            self.apply(change.at, change.removed.len(), &change.inserted);
        }
        self.cursor = self.boundary(step.after);
        self.goal = None;
        self.open = None;
        self.undo.push(step);
        true
    }

    /// Lines, counting a last line after a final newline as Source shows it.
    pub fn lines(&self) -> usize {
        self.rope.len_lines()
    }

    /// A line's text without its line break.
    pub fn line(&self, index: usize) -> String {
        if index >= self.rope.len_lines() {
            return String::new();
        }
        let mut line = self.rope.line(index).to_string();
        while line.ends_with(['\n', '\r']) {
            line.pop();
        }
        line
    }

    /// The byte offset where a line starts.
    pub fn line_start(&self, index: usize) -> usize {
        self.rope.line_to_byte(index.min(self.rope.len_lines()))
    }

    /// The line holding a byte offset, and the offset's column in cells.
    pub fn position(&self, offset: usize) -> (usize, usize) {
        let offset = self.boundary(offset);
        let line = self.rope.byte_to_line(offset);
        let start = self.rope.line_to_byte(line);
        let before = self.rope.byte_slice(start..offset).to_string();
        (line, columns(&before))
    }

    /// The byte offset at a column (in cells) of a line, clamped to its end.
    pub fn offset_at(&self, line: usize, column: usize) -> usize {
        let line = line.min(self.rope.len_lines().saturating_sub(1));
        let start = self.rope.line_to_byte(line);
        let mut offset = start;
        let mut used = 0;
        for c in self.line(line).chars() {
            let width = columns(c.encode_utf8(&mut [0; 4]));
            if used + width > column {
                break;
            }
            used += width;
            offset += c.len_utf8();
        }
        offset
    }

    /// Moves the cursor to a byte offset, ending the open step.
    pub fn set_cursor(&mut self, offset: usize) {
        self.cursor = self.boundary(offset);
        self.goal = None;
        self.open = None;
    }

    /// Moves the cursor: a character left or right, a line up or down at
    /// the remembered column, or to the start or end of its line.
    pub fn step(&mut self, motion: Motion) {
        let (line, column) = self.position(self.cursor);
        let goal = self.goal.unwrap_or(column);
        let char_index = self.rope.byte_to_char(self.cursor);
        let target = match motion {
            Motion::Left if char_index > 0 => {
                let mut index = char_index - 1;
                if self.rope.char(index) == '\n' && index > 0 && self.rope.char(index - 1) == '\r' {
                    index -= 1;
                }
                self.rope.char_to_byte(index)
            }
            Motion::Right if char_index < self.rope.len_chars() => {
                let mut index = char_index + 1;
                if self.rope.char(char_index) == '\r' && index < self.rope.len_chars() && self.rope.char(index) == '\n'
                {
                    index += 1;
                }
                self.rope.char_to_byte(index)
            }
            Motion::Up(rows) => {
                let target = self.offset_at(line.saturating_sub(rows), goal);
                self.cursor = target;
                self.goal = Some(goal);
                self.open = None;
                return;
            }
            Motion::Down(rows) => {
                let last = self.rope.len_lines().saturating_sub(1);
                let target = self.offset_at((line + rows).min(last), goal);
                self.cursor = target;
                self.goal = Some(goal);
                self.open = None;
                return;
            }
            Motion::Home => self.line_start(line),
            Motion::End => self.line_start(line) + self.line(line).len(),
            Motion::Start => 0,
            Motion::Finish => self.len(),
            Motion::Left | Motion::Right => self.cursor,
        };
        self.set_cursor(target);
    }
}

/// How many cells a tab takes in Source.
pub const TAB: usize = 4;

/// Cells text takes in Source, a tab as [`TAB`].
pub fn columns(text: &str) -> usize {
    text.split('\t').map(cells).sum::<usize>() + text.matches('\t').count() * TAB
}

/// A cursor movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up(usize),
    Down(usize),
    Home,
    End,
    Start,
    Finish,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_coalesces_and_undo_restores_text_and_cursor() {
        let mut buffer = Buffer::new("hello\nworld\n");
        buffer.set_cursor(5);
        for c in [",", " ", "y", "o", "u"] {
            buffer.insert(c);
        }
        assert_eq!(&**buffer.text(), "hello, you\nworld\n");
        buffer.step(Motion::Down(1));
        buffer.insert("!");
        assert_eq!(&**buffer.text(), "hello, you\nworld!\n", "the column is kept, clamped to the line");
        assert!(buffer.undo());
        assert_eq!(&**buffer.text(), "hello, you\nworld\n");
        assert!(buffer.undo(), "the five keys typed are one step");
        assert_eq!((&**buffer.text(), buffer.cursor()), ("hello\nworld\n", 5));
        assert!(!buffer.undo());
        assert!(buffer.redo() && buffer.redo());
        assert_eq!(&**buffer.text(), "hello, you\nworld!\n");
        assert!(!buffer.redo());
        // A new change after undo drops what could be redone.
        buffer.undo();
        buffer.insert("?");
        assert!(!buffer.can_redo());
    }

    #[test]
    fn backspaces_coalesce_crlf_is_one_character_and_wide_text_counts_cells() {
        let mut buffer = Buffer::new("a\r\nb界c");
        assert_eq!(buffer.newline(), "\r\n");
        buffer.set_cursor(3);
        assert!(buffer.backspace());
        assert_eq!(&**buffer.text(), "ab界c", "a CRLF goes in one backspace");
        buffer.set_cursor(buffer.len());
        buffer.backspace();
        buffer.backspace();
        assert_eq!(&**buffer.text(), "ab");
        buffer.undo();
        assert_eq!(&**buffer.text(), "ab界c", "both backspaces were one step");
        buffer.undo();
        assert_eq!(&**buffer.text(), "a\r\nb界c");
        assert_eq!(buffer.position(buffer.len()), (1, 4), "界 is two cells wide");
        assert_eq!(buffer.offset_at(1, 2), 4, "a column inside a wide character stays before it");
        assert_eq!(buffer.line(0), "a");
    }

    #[test]
    fn replacements_check_their_range_and_are_one_step() {
        let mut buffer = Buffer::new("- [ ] task\n");
        assert!(buffer.replace(2..5, "[x]", None).is_some());
        assert_eq!(&**buffer.text(), "- [x] task\n");
        assert!(buffer.replace(3..99, "", None).is_none(), "out of bounds");
        let mut wide = Buffer::new("界");
        assert!(wide.replace(1..2, "", None).is_none(), "inside a character");
        buffer.replace_all("new\n");
        assert_eq!(&**buffer.text(), "new\n");
        buffer.undo();
        buffer.undo();
        assert_eq!(&**buffer.text(), "- [ ] task\n");
    }

    #[test]
    fn motions_move_by_character_and_line() {
        let mut buffer = Buffer::new("one\ntwo three\n");
        buffer.step(Motion::End);
        assert_eq!(buffer.cursor(), 3);
        buffer.step(Motion::Right);
        assert_eq!(buffer.position(buffer.cursor()), (1, 0));
        buffer.step(Motion::End);
        buffer.step(Motion::Up(1));
        assert_eq!(buffer.cursor(), 3, "clamped to the shorter line");
        buffer.step(Motion::Down(1));
        assert_eq!(buffer.position(buffer.cursor()), (1, 9), "the goal column came back");
        buffer.step(Motion::Finish);
        assert_eq!(buffer.position(buffer.cursor()), (2, 0));
        assert_eq!(buffer.lines(), 3);
        buffer.step(Motion::Start);
        buffer.step(Motion::Left);
        assert_eq!(buffer.cursor(), 0);
    }
}
