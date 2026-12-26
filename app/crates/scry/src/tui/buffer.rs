//! The shared edit buffer: one per document, whichever views edit it.
//!
//! The text is a [`ropey::Rope`]; positions outside this module are byte
//! offsets on character boundaries, as Markdown source ranges are. Every
//! change is recorded as a step of replacements with the cursor and
//! selection before and the cursor after, so undo and redo restore text,
//! cursor and selection together. Typing and
//! backspacing coalesce into one step until something else happens; any
//! other change, a cursor move or [`Buffer::seal`] ends the step.
//!
//! A selection runs from an anchor to the cursor. A motion with Shift
//! ([`Buffer::extend`]) sets the anchor where the cursor was, if none is
//! set, and moves the cursor; a motion without it clears the anchor.
//! Typing, a paste, Backspace and Delete replace or remove a selection as
//! one step.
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

/// An undoable step: its changes in order, the cursor and anchor before,
/// and the cursor after.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    changes: Vec<Change>,
    before: usize,
    anchor: Option<usize>,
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
    /// Where the selection started; it runs to the cursor.
    anchor: Option<usize>,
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
            anchor: None,
            goal: None,
            crlf: text.contains("\r\n"),
        }
    }

    /// The text, cursor and selection as they are, without the undo history.
    #[must_use]
    pub fn still(&self) -> Self {
        Self {
            rope: self.rope.clone(),
            undo: Vec::new(),
            redo: Vec::new(),
            open: None,
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
            goal: self.goal,
            crlf: self.crlf,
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

    /// Where the selection started, if one is being made.
    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    /// The selected bytes, on character boundaries; none when nothing is
    /// selected or the anchor is at the cursor.
    pub fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.boundary(self.anchor?);
        (anchor != self.cursor).then(|| anchor.min(self.cursor)..anchor.max(self.cursor))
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
        let (before, anchor) = (self.cursor, self.anchor.take());
        let removed = self.apply(range.start, range.len(), with);
        let after = cursor.unwrap_or(range.start + with.len()).min(self.len());
        self.cursor = self.boundary(after);
        self.goal = None;
        self.open = None;
        self.undo.push(Step {
            changes: vec![Change { at: range.start, removed, inserted: with.to_string() }],
            before,
            anchor,
            after: self.cursor,
        });
        self.redo.clear();
        Some(())
    }

    /// Replaces each of `ranges`, in order and not overlapping, with its
    /// text, as one undoable step; the cursor goes after the last
    /// replacement. `None` when a range is out of order or not on
    /// character boundaries inside the text; nothing changes.
    pub fn replace_each(&mut self, ranges: &[(Range<usize>, String)]) -> Option<()> {
        let ordered = ranges.windows(2).all(|pair| pair[0].0.end <= pair[1].0.start);
        if ranges.is_empty() || !ordered || !ranges.iter().all(|(range, _)| self.valid(range)) {
            return None;
        }
        // The last replacement's end, moved by every change before it.
        let inserted: usize = ranges.iter().map(|(_, with)| with.len()).sum();
        let removed: usize = ranges.iter().map(|(range, _)| range.len()).sum();
        let last = &ranges.last()?.0;
        let end = (last.start + last.len() + inserted).saturating_sub(removed);
        let (before, anchor) = (self.cursor, self.anchor.take());
        // From the last, so each change's offset is still the original's,
        // and undo, taking them in reverse, restores each where it was.
        let mut changes = Vec::with_capacity(ranges.len());
        for (range, with) in ranges.iter().rev() {
            let removed = self.apply(range.start, range.len(), with);
            changes.push(Change { at: range.start, removed, inserted: with.clone() });
        }
        self.cursor = self.boundary(end);
        self.goal = None;
        self.open = None;
        self.undo.push(Step { changes, before, anchor, after: self.cursor });
        self.redo.clear();
        Some(())
    }

    /// One level of indentation in the text's own style: a tab when more
    /// indented lines start with one than with spaces; else the width its
    /// space-indented lines most often step in by, the narrower on a tie;
    /// else four spaces. Only the first [`INDENT_SCAN`] lines are read.
    pub fn indent_unit(&self) -> String {
        let (mut tabs, mut spaced) = (0usize, 0usize);
        let mut steps: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
        let mut previous = 0;
        for line in self.rope.lines().take(INDENT_SCAN) {
            // Blank lines say nothing of the style.
            if line.chars().all(char::is_whitespace) {
                continue;
            }
            if line.chars().next() == Some('\t') {
                tabs += 1;
                continue;
            }
            let spaces = line.chars().take_while(|c| *c == ' ').count();
            if spaces > 0 {
                spaced += 1;
            }
            if spaces > previous {
                *steps.entry(spaces - previous).or_default() += 1;
            }
            previous = spaces;
        }
        if tabs > spaced {
            return "\t".into();
        }
        // The most frequent step; on a tie the narrower, which comes first.
        let width = steps.iter().fold(None, |best: Option<(usize, usize)>, (width, count)| match best {
            Some((_, most)) if most >= *count => best,
            _ => Some((*width, *count)),
        });
        " ".repeat(width.map_or(TAB, |(width, _)| width))
    }

    /// The spaces and tabs a line starts with, up to `offset` when it is
    /// among them: what Enter carries to the next line.
    pub fn indentation(&self, offset: usize) -> String {
        let offset = self.boundary(offset);
        let line = self.rope.byte_to_line(offset);
        let start = self.line_start(line);
        self.line(line)
            .chars()
            .take_while(|c| matches!(c, ' ' | '\t'))
            .scan(start, |at, c| {
                *at += c.len_utf8();
                (*at <= offset).then_some(c)
            })
            .collect()
    }

    /// The lines a selection touches, or the cursor's line: a selection
    /// ending at a line's start leaves that line out.
    fn touched_lines(&self) -> Range<usize> {
        let range = self.selection().unwrap_or(self.cursor..self.cursor);
        let first = self.rope.byte_to_line(range.start);
        let mut last = self.rope.byte_to_line(range.end);
        if last > first && self.line_start(last) == range.end {
            last -= 1;
        }
        first..last + 1
    }

    /// Whether the selection runs over a line break: Tab indents its lines
    /// rather than replacing it.
    pub fn spans_lines(&self) -> bool {
        self.selection().is_some_and(|range| self.rope.byte_to_line(range.start) != self.rope.byte_to_line(range.end))
    }

    /// Indents each line the selection touches by `unit`, empty lines
    /// left alone, as one step; the selection grows with its lines.
    pub fn indent(&mut self, unit: &str) -> bool {
        let changes: Vec<(Range<usize>, String)> = self
            .touched_lines()
            .filter(|line| !self.line(*line).is_empty())
            .map(|line| {
                let start = self.line_start(line);
                (start..start, unit.to_string())
            })
            .collect();
        self.reshape(&changes)
    }

    /// Outdents each line the selection touches by one level: a leading
    /// tab, or up to `unit`'s width of leading spaces (a tab's, [`TAB`],
    /// when `unit` is a tab); a line already at its start stays. One step.
    pub fn outdent(&mut self, unit: &str) -> bool {
        let width = if unit == "\t" { TAB } else { unit.len() };
        let changes: Vec<(Range<usize>, String)> = self
            .touched_lines()
            .filter_map(|line| {
                let text = self.line(line);
                let take = if text.starts_with('\t') {
                    1
                } else {
                    text.bytes().take(width).take_while(|byte| *byte == b' ').count()
                };
                let start = self.line_start(line);
                (take > 0).then(|| (start..start + take, String::new()))
            })
            .collect();
        self.reshape(&changes)
    }

    /// Makes changes, in order and not overlapping, as one step, the cursor
    /// and anchor moved with the text around them; false when there are none.
    pub fn reshape(&mut self, changes: &[(Range<usize>, String)]) -> bool {
        if changes.is_empty() {
            return false;
        }
        let moved = |offset: usize| {
            let mut shift = 0isize;
            for (range, with) in changes {
                if range.start >= offset {
                    break;
                }
                if range.end > offset {
                    // Inside text taken out: to where it was.
                    return range.start.saturating_add_signed(shift);
                }
                let grown = isize::try_from(with.len()).unwrap_or(0) - isize::try_from(range.len()).unwrap_or(0);
                shift += grown;
            }
            offset.saturating_add_signed(shift)
        };
        let (cursor, anchor) = (moved(self.cursor), self.anchor.map(moved));
        if self.replace_each(changes).is_none() {
            return false;
        }
        self.cursor = self.boundary(cursor);
        self.anchor = anchor.map(|anchor| self.boundary(anchor));
        if let Some(step) = self.undo.last_mut() {
            step.after = self.cursor;
        }
        true
    }

    /// Replaces the whole text as one undoable step, cursor kept in bounds.
    pub fn replace_all(&mut self, with: &str) {
        let keep = self.cursor;
        let len = self.len();
        let _ = self.replace(0..len, with, Some(keep.min(with.len())));
    }

    /// Inserts typed text at the cursor, in place of the selection when
    /// there is one; consecutive typing is one step, the selection it
    /// replaced included.
    pub fn insert(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(range) = self.selection() {
            let (before, anchor) = (self.cursor, self.anchor.take());
            let removed = self.apply(range.start, range.len(), text);
            self.cursor = range.start + text.len();
            self.goal = None;
            self.redo.clear();
            self.undo.push(Step {
                changes: vec![Change { at: range.start, removed, inserted: text.to_string() }],
                before,
                anchor,
                after: self.cursor,
            });
            self.open = Some(Open::Typing);
            return;
        }
        self.anchor = None;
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
            anchor: None,
            after: self.cursor,
        });
        self.open = Some(Open::Typing);
    }

    /// Deletes the selection, or else the character before the cursor, a
    /// CRLF as one; false at the start. Consecutive backspaces are one step.
    pub fn backspace(&mut self) -> bool {
        if self.remove_selection() {
            return true;
        }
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

    /// Deletes the selection, or else the character after the cursor;
    /// false at the end.
    pub fn delete(&mut self) -> bool {
        if self.remove_selection() {
            return true;
        }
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

    /// Removes the selection as one step; false when there is none.
    fn remove_selection(&mut self) -> bool {
        let Some(range) = self.selection() else { return false };
        self.open = None;
        self.delete_range(range, false);
        true
    }

    fn delete_range(&mut self, range: Range<usize>, backwards: bool) {
        let (before, anchor) = (self.cursor, self.anchor.take());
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
            anchor,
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
        self.anchor = step.anchor.map(|anchor| self.boundary(anchor));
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
        self.anchor = None;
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

    /// Moves the cursor to a byte offset, clearing the selection and
    /// ending the open step.
    pub fn set_cursor(&mut self, offset: usize) {
        self.anchor = None;
        self.place(offset);
    }

    fn place(&mut self, offset: usize) {
        self.cursor = self.boundary(offset);
        self.goal = None;
        self.open = None;
    }

    /// Moves the cursor to a byte offset, extending the selection from
    /// where it started, or from the cursor when there is none.
    pub fn select_to(&mut self, offset: usize) {
        self.anchor = Some(self.anchor.unwrap_or(self.cursor));
        self.place(offset);
    }

    /// The column, in cells, that up and down keep to, once either moved
    /// the cursor.
    pub fn goal(&self) -> Option<usize> {
        self.goal
    }

    /// Moves the cursor to an offset that a motion by rows found, with the
    /// column the next one keeps to; with `extend`, extends the selection.
    pub fn go(&mut self, offset: usize, goal: Option<usize>, extend: bool) {
        if extend {
            self.select_to(offset);
        } else {
            self.set_cursor(offset);
        }
        self.goal = goal;
    }

    /// Selects a range, the cursor at its end.
    pub fn select(&mut self, range: Range<usize>) {
        self.anchor = Some(self.boundary(range.start));
        self.place(range.end);
    }

    /// Selects the whole text, the cursor at its end.
    pub fn select_all(&mut self) {
        self.select(0..self.len());
    }

    /// Moves the cursor as [`Buffer::step`] does, extending the selection
    /// from where it started, or from the cursor when there is none.
    pub fn extend(&mut self, motion: Motion) {
        let anchor = self.anchor.unwrap_or(self.cursor);
        self.motion(motion);
        self.anchor = Some(anchor);
    }

    /// Moves the cursor, clearing the selection: a character left or right
    /// (with a selection, to its start or end), a word, a line up or down
    /// at the remembered column, or to the start or end of its line or of
    /// the text.
    pub fn step(&mut self, motion: Motion) {
        if let Some(range) = self.selection() {
            match motion {
                Motion::Left => return self.set_cursor(range.start),
                Motion::Right => return self.set_cursor(range.end),
                _ => {}
            }
        }
        self.motion(motion);
        self.anchor = None;
    }

    /// The character at a char index, if any.
    fn char_at(&self, index: usize) -> Option<char> {
        (index < self.rope.len_chars()).then(|| self.rope.char(index))
    }

    /// The char index a word motion from `from` lands on: over spaces and
    /// tabs, then a run of word characters or of other characters, never
    /// past a line break; at a line break, over it to the next line.
    fn word(&self, from: usize, forward: bool) -> usize {
        let next = |index: usize| {
            if forward { self.char_at(index) } else { index.checked_sub(1).and_then(|i| self.char_at(i)) }
        };
        let advance = |index: usize| if forward { index + 1 } else { index - 1 };
        let mut index = from;
        while next(index).is_some_and(|c| c == ' ' || c == '\t') {
            index = advance(index);
        }
        let Some(first) = next(index) else { return index };
        if matches!(first, '\n' | '\r') {
            if index != from {
                return index;
            }
            index = advance(index);
            // A CRLF is one line break.
            let pair = if forward { ('\r', '\n') } else { ('\n', '\r') };
            if first == pair.0 && next(index) == Some(pair.1) {
                index = advance(index);
            }
            return index;
        }
        let class = Class::of(first);
        while next(index).is_some_and(|c| !matches!(c, '\n' | '\r') && Class::of(c) == class) {
            index = advance(index);
        }
        index
    }

    /// The run of word characters, other characters or spaces at a byte
    /// offset (the character after it, or before it at a line's end), for
    /// a double-click; empty on an empty line.
    pub fn word_at(&self, offset: usize) -> Range<usize> {
        let offset = self.boundary(offset);
        let mut index = self.rope.byte_to_char(offset);
        let breaks = |c: char| matches!(c, '\n' | '\r');
        if self.char_at(index).is_none_or(breaks) {
            match index.checked_sub(1).and_then(|i| self.char_at(i)) {
                Some(c) if !breaks(c) => index -= 1,
                _ => return offset..offset,
            }
        }
        let Some(at) = self.char_at(index) else { return offset..offset };
        let class = Class::of(at);
        let mut start = index;
        while start > 0 && self.char_at(start - 1).is_some_and(|c| !breaks(c) && Class::of(c) == class) {
            start -= 1;
        }
        let mut end = index + 1;
        while self.char_at(end).is_some_and(|c| !breaks(c) && Class::of(c) == class) {
            end += 1;
        }
        self.rope.char_to_byte(start)..self.rope.char_to_byte(end)
    }

    /// A line with its line break, for a triple-click.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let line = line.min(self.rope.len_lines().saturating_sub(1));
        self.line_start(line)..self.line_start(line + 1)
    }

    fn motion(&mut self, motion: Motion) {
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
            Motion::Up(rows) | Motion::Down(rows) => {
                let last = self.rope.len_lines().saturating_sub(1);
                let line =
                    if matches!(motion, Motion::Up(_)) { line.saturating_sub(rows) } else { (line + rows).min(last) };
                self.cursor = self.offset_at(line, goal);
                self.goal = Some(goal);
                self.open = None;
                return;
            }
            Motion::Home => self.line_start(line),
            Motion::End => self.line_start(line) + self.line(line).len(),
            Motion::Start => 0,
            Motion::Finish => self.len(),
            Motion::WordLeft => self.rope.char_to_byte(self.word(char_index, false)),
            Motion::WordRight => self.rope.char_to_byte(self.word(char_index, true)),
            Motion::Left | Motion::Right => self.cursor,
        };
        self.place(target);
    }
}

/// How many cells a tab takes in Source.
pub const TAB: usize = 4;

/// How many lines [`Buffer::indent_unit`] reads for the text's style.
const INDENT_SCAN: usize = 1000;

/// Cells text takes in Source, a tab as [`TAB`].
pub fn columns(text: &str) -> usize {
    text.split('\t').map(cells).sum::<usize>() + text.matches('\t').count() * TAB
}

/// What a word motion or a double-click keeps together: letters, digits
/// and `_`; spaces and tabs; anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Other,
}

impl Class {
    fn of(c: char) -> Self {
        if c.is_alphanumeric() || c == '_' {
            Self::Word
        } else if c == ' ' || c == '\t' {
            Self::Space
        } else {
            Self::Other
        }
    }
}

/// A cursor movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    /// To the start of the word before the cursor.
    WordLeft,
    /// To the end of the word after the cursor.
    WordRight,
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

    #[test]
    fn each_motion_with_shift_extends_the_selection_and_without_it_clears_it() {
        let text = "one\ntwo three\nfour\n";
        let cases = [
            (4, Motion::Right, 4..5),
            (5, Motion::Left, 4..5),
            (5, Motion::Up(1), 1..5),
            (5, Motion::Down(1), 5..15),
            (6, Motion::Home, 4..6),
            (6, Motion::End, 6..13),
            (6, Motion::Start, 0..6),
            (6, Motion::Finish, 6..19),
            (6, Motion::WordLeft, 4..6),
            (4, Motion::WordRight, 4..7),
        ];
        for (from, motion, selected) in cases {
            let mut buffer = Buffer::new(text);
            buffer.set_cursor(from);
            assert_eq!(buffer.selection(), None);
            buffer.extend(motion);
            assert_eq!(buffer.selection(), Some(selected), "{motion:?} from {from}");
        }
        let mut buffer = Buffer::new(text);
        buffer.set_cursor(4);
        buffer.extend(Motion::End);
        buffer.extend(Motion::Down(1));
        assert_eq!(buffer.selection(), Some(4..18), "a second Shift motion keeps the anchor");
        buffer.extend(Motion::Start);
        assert_eq!(buffer.selection(), Some(0..4), "and can cross it");
        buffer.step(Motion::Down(1));
        assert_eq!(buffer.selection(), None, "a motion without Shift clears it");

        // Left and Right without Shift go to the selection's start or end.
        buffer.select(4..7);
        buffer.step(Motion::Left);
        assert_eq!((buffer.cursor(), buffer.selection()), (4, None));
        buffer.select(4..7);
        buffer.step(Motion::Right);
        assert_eq!((buffer.cursor(), buffer.selection()), (7, None));
        buffer.select_to(9);
        buffer.select_to(2);
        assert_eq!(buffer.selection(), Some(2..7), "select_to extends from where it started");
        buffer.set_cursor(3);
        assert_eq!(buffer.selection(), None);
    }

    #[test]
    fn word_motion_stops_at_punctuation_and_crosses_a_crlf_as_one_break() {
        let mut buffer = Buffer::new("let x_1 = a.b();\r\n  next");
        let mut stops = Vec::new();
        for _ in 0..9 {
            buffer.step(Motion::WordRight);
            stops.push(buffer.cursor());
        }
        assert_eq!(stops, [3, 7, 9, 11, 12, 13, 16, 18, 24], "words, punctuation runs, the break, then `next`");
        let mut back = Vec::new();
        for _ in 0..10 {
            buffer.step(Motion::WordLeft);
            back.push(buffer.cursor());
        }
        assert_eq!(back, [20, 18, 16, 13, 12, 11, 10, 8, 4, 0], "the indent, the break, then each run back");
        buffer.set_cursor(17);
        buffer.step(Motion::WordLeft);
        assert_eq!(buffer.cursor(), 16, "never inside a CRLF");
    }

    #[test]
    fn select_all_a_word_and_a_line() {
        let mut buffer = Buffer::new("alpha, beta_2\n\nlast");
        buffer.select_all();
        assert_eq!((buffer.selection(), buffer.cursor()), (Some(0..19), 19));
        assert_eq!(buffer.word_at(2), 0..5);
        assert_eq!(buffer.word_at(5), 5..6, "punctuation is its own run");
        assert_eq!(buffer.word_at(6), 6..7, "so are spaces");
        assert_eq!(buffer.word_at(13), 7..13, "at a line's end, the word before it");
        assert_eq!(buffer.word_at(14), 14..14, "an empty line has none");
        assert_eq!(buffer.line_range(0), 0..14, "a line with its break");
        assert_eq!(buffer.line_range(2), 15..19);
        assert_eq!(buffer.line_range(9), 15..19, "past the end, the last line");
    }

    #[test]
    fn typing_and_pasting_replace_a_selection_as_one_step() {
        let mut buffer = Buffer::new("hello world\n");
        buffer.select(6..11);
        for c in ["t", "h", "e", "r", "e"] {
            buffer.insert(c);
        }
        assert_eq!((&**buffer.text(), buffer.cursor(), buffer.selection()), ("hello there\n", 11, None));
        assert!(buffer.undo(), "the selection replaced and the typing after it are one step");
        assert_eq!(&**buffer.text(), "hello world\n");
        assert_eq!((buffer.cursor(), buffer.selection()), (11, Some(6..11)), "the selection is back");
        assert!(!buffer.can_undo());
        assert!(buffer.redo());
        assert_eq!((&**buffer.text(), buffer.selection()), ("hello there\n", None));

        // A paste, as `paste_document` makes it.
        buffer.set_cursor(0);
        buffer.extend(Motion::WordRight);
        buffer.seal();
        buffer.insert("goodbye,\nmy");
        buffer.seal();
        assert_eq!(&**buffer.text(), "goodbye,\nmy there\n");
        buffer.undo();
        assert_eq!((&**buffer.text(), buffer.selection()), ("hello there\n", Some(0..5)));
    }

    #[test]
    fn backspace_and_delete_remove_a_selection_as_one_step() {
        let mut buffer = Buffer::new("a\r\nb界c");
        buffer.select(1..7);
        assert!(buffer.backspace());
        assert_eq!((&**buffer.text(), buffer.cursor(), buffer.selection()), ("ac", 1, None));
        buffer.backspace();
        assert_eq!(&**buffer.text(), "c", "the next backspace is a character");
        buffer.undo();
        assert_eq!(&**buffer.text(), "ac");
        buffer.undo();
        assert_eq!((&**buffer.text(), buffer.cursor(), buffer.selection()), ("a\r\nb界c", 7, Some(1..7)));

        // Selected backwards, Delete removes it the same, and undo puts the
        // cursor back at the selection's start.
        buffer.set_cursor(8);
        buffer.extend(Motion::Left);
        buffer.extend(Motion::Left);
        assert_eq!(buffer.selection(), Some(4..8));
        assert!(buffer.delete());
        assert_eq!(&**buffer.text(), "a\r\nb");
        buffer.undo();
        assert_eq!((buffer.cursor(), buffer.selection()), (4, Some(4..8)));
    }

    /// Indentation 2: a level in the text's own style.
    #[test]
    fn a_level_of_indentation_follows_the_texts_style() {
        assert_eq!(Buffer::new("fn a() {\n\tb();\n\tif c {\n\t\td();\n\t}\n}\n").indent_unit(), "\t");
        assert_eq!(Buffer::new("a:\n  b:\n    c: 1\n  d: 2\n").indent_unit(), "  ");
        assert_eq!(Buffer::new("plain\ntext\n\n").indent_unit(), "    ", "nothing indented: four spaces");
        // A comment's one-space step loses to the code's four.
        let code = "/*\n * note\n */\nfn a() {\n    b();\n}\nfn c() {\n    d();\n}\n";
        assert_eq!(Buffer::new(code).indent_unit(), "    ");
        assert_eq!(Buffer::new("a\n  b\nc\n    d\n").indent_unit(), "  ", "a tie goes to the narrower");
    }

    /// Indentation 1: what Enter carries over.
    #[test]
    fn indentation_is_the_lines_leading_blanks_up_to_the_cursor() {
        let buffer = Buffer::new("    let x;\n\t\ty\nz\n");
        assert_eq!(buffer.indentation(10), "    ");
        assert_eq!(buffer.indentation(2), "  ", "the cursor inside them takes those before it");
        assert_eq!(buffer.indentation(12), "\t", "a tab is kept as a tab");
        assert_eq!(buffer.indentation(15), "");
    }

    /// Indentation 2: Tab and Shift+Tab on selected lines, as one step.
    #[test]
    fn selected_lines_indent_and_outdent_as_one_step_keeping_the_selection() {
        let text = "one\n  two\n\nthree\nfour\n";
        let mut buffer = Buffer::new(text);
        assert!(!buffer.spans_lines());
        // From inside `one` to the start of `four`, which is left out.
        let four = text.find("four").unwrap();
        buffer.select(1..four);
        assert!(buffer.spans_lines());
        assert!(buffer.indent("  "));
        assert_eq!(&**buffer.text(), "  one\n    two\n\n  three\nfour\n", "the empty line stays empty");
        let four = buffer.text().find("four").unwrap();
        assert_eq!(buffer.selection(), Some(3..four), "the selection grows with its lines");
        assert!(buffer.undo(), "one step");
        assert_eq!((&**buffer.text(), buffer.selection()), (text, Some(1..text.find("four").unwrap())));
        assert!(buffer.redo());
        assert_eq!(&**buffer.text(), "  one\n    two\n\n  three\nfour\n");

        // Outdent: a level, then past column 0 the line stays.
        buffer.select(0..buffer.text().find("four").unwrap());
        assert!(buffer.outdent("  "));
        assert_eq!(&**buffer.text(), text);
        assert!(buffer.outdent("  "));
        assert_eq!(&**buffer.text(), "one\ntwo\n\nthree\nfour\n");
        assert!(!buffer.outdent("  "), "every line at its start: nothing changes, no step");
        buffer.undo();
        assert_eq!(&**buffer.text(), text);

        // A line short of a level goes to its start; a tab goes whole;
        // without a selection, the cursor's line.
        let mut buffer = Buffer::new(" a\n\t\tb\n");
        buffer.select(1..5);
        assert!(buffer.outdent("    "));
        assert_eq!(&**buffer.text(), "a\n\tb\n");
        buffer.set_cursor(3);
        assert!(buffer.outdent("\t"));
        assert_eq!((&**buffer.text(), buffer.cursor()), ("a\nb\n", 2));
        buffer.set_cursor(2);
        assert!(buffer.indent("\t") && &**buffer.text() == "a\n\tb\n");
        assert_eq!(buffer.cursor(), 2, "a cursor at the line's start stays there");
    }
}
