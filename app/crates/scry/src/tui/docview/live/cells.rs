//! A table in Edit: the cursor's cell is open, its raw text in place in the
//! drawn table, whose rows stay as they are (024 What opens 4).
//!
//! Its column widens when the text is longer than what the column draws, and
//! what is right of it moves along. The cursor is in some cell wherever it is
//! on a table's lines: past the pipes at either end it is in the first or
//! the last, and [`OpenCell::caret`] is its place there.
//!
//! Left and Right go from a cell's edge to the next cell, and Tab goes there
//! too. They pass over the line under the head, whose cells say how columns
//! are aligned; Up and Down reach it, as they go by the rows drawn.

use std::borrow::Cow;
use std::ops::Range;

use ratatui::style::Style;
use ratatui::text::Line;

use super::super::super::buffer::{Buffer, Motion, columns};
use super::super::super::document;
use super::super::super::markdown::{self, Cell, Kind, Piece, Span, Written};
use super::super::super::style::Styles;
use super::{Live, byte_at};

/// The cell the cursor is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCell {
    /// Its source line, its column among the table's, and where it is
    /// written.
    pub line: usize,
    pub column: usize,
    /// It is in the head, whose cells say how many columns there are.
    pub head: bool,
    pub written: Written,
    /// Where the cursor is in it.
    pub caret: usize,
    /// The source shown: its text, and the blanks up to the cursor.
    pub shown: Range<usize>,
}

/// Whether a byte is between the `\` and the `|` of an escaped pipe, which
/// the cursor passes, and an edit takes, as one.
pub fn in_pipe(text: &str, at: usize) -> bool {
    at > 0 && text.as_bytes()[at - 1] == b'\\' && text.as_bytes().get(at) == Some(&b'|')
}

/// A place in a cell's text as one the cursor may be at.
fn settled(text: &str, at: usize) -> usize {
    if in_pipe(text, at) { at - 1 } else { at }
}

/// The cell a byte of a table's line is in, with its column: the first or
/// the last for one past the pipes at the line's ends.
fn cell_of(line: &markdown::Line, offset: usize) -> Option<(usize, &Written)> {
    let mut written = line.cells.iter().enumerate().filter_map(|(at, cell)| Some((at, cell.written.as_ref()?)));
    written.clone().find(|(_, written)| written.within.end >= offset).or_else(|| written.next_back())
}

/// The cell written in a column, or the last before it.
fn up_to(line: &markdown::Line, column: usize) -> Option<(&Cell, &Written)> {
    let cells = &line.cells[..line.cells.len().min(column + 1)];
    cells.iter().rev().find_map(|cell| Some((cell, cell.written.as_ref()?)))
}

/// The column of a table drawn at a column of the view.
fn column_at(line: &markdown::Line, at: usize) -> usize {
    line.cells.partition_point(|cell| cell.at <= at).saturating_sub(1)
}

impl<'a> Live<'a> {
    /// The cell the cursor is in, when a table's is open.
    pub fn cell(&self) -> Option<&OpenCell> {
        self.cell.as_ref()
    }

    /// The layout's line of a table's source line; none for other lines, and
    /// in a table whose rows are not each a line of the text, as when a rare
    /// line break is in one: that opens whole.
    fn table_line(&self, line: usize) -> Option<&'a markdown::Line> {
        let place = self.rendered.lines.get(line)?;
        let region = &self.rendered.regions[place.region];
        if self.rendered.blocks[region.block?].kind != Kind::Table || place.pieces.len() != 1 {
            return None;
        }
        // Its pictures are before it.
        let pieces = &self.rendered.pieces[region.pieces.clone()];
        let pictures = pieces.iter().take_while(|piece| matches!(piece, Piece::Visual(_))).count();
        match &self.rendered.pieces[place.pieces.start] {
            Piece::Line(found) if !found.cells.is_empty() && pieces.len() - pictures == region.lines.len() => {
                Some(found)
            }
            _ => None,
        }
    }

    /// What a double click at a byte selects in a table's cell: the word
    /// there, without the pipes around the cell; right of the cell's text its
    /// last. None where no cell is.
    pub fn word_in_cell(&self, offset: usize) -> Option<Range<usize>> {
        let (_, written) = cell_of(self.table_line(self.line(offset))?, offset)?;
        let text = &written.text;
        let last = self.buffer.text()[text.clone()].chars().next_back();
        let Some(last) = last else { return Some(offset..offset) };
        let word = self.buffer.word_at(offset.clamp(text.start, text.end - last.len_utf8()));
        Some(word.start.max(text.start)..word.end.min(text.end))
    }

    /// The source lines of the table an open cell is in.
    fn table_lines(&self, cell: &OpenCell) -> Range<usize> {
        self.rendered.regions[self.rendered.lines[cell.line].region].lines.clone()
    }

    /// The cell to open for the cursor on a source line.
    pub(super) fn opening_cell(&self, line: usize) -> Option<OpenCell> {
        let cursor = self.buffer.cursor();
        let (column, written) = cell_of(self.table_line(line)?, cursor)?;
        let caret = if cursor < written.within.start {
            written.text.start
        } else if cursor > written.within.end {
            written.text.end
        } else {
            settled(self.buffer.text(), cursor)
        };
        let mut written = written.clone();
        if written.text.is_empty() {
            // Between any of a blank cell's blanks there is as good a place.
            written.text = caret..caret;
        }
        let shown = written.text.start.min(caret)..written.text.end.max(caret);
        let head = self.rendered.regions[self.rendered.lines[line].region].lines.start == line;
        Some(OpenCell { line, column, head, written, caret, shown })
    }

    /// How wide the open cell's column is, and how much wider than drawn
    /// without it.
    fn open_width(&self, cell: &OpenCell) -> (usize, usize) {
        let drawn = self.table_line(cell.line).map_or(0, |line| line.cells[cell.column].width);
        let width = drawn.max(columns(&self.buffer.text()[cell.shown.clone()]));
        (width, width - drawn)
    }

    /// The block of the table a cell is open in and how wide it is with it,
    /// room for the cursor at its end too.
    pub fn table_width(&self) -> Option<(usize, usize)> {
        let cell = self.cell.as_ref()?;
        let line = self.table_line(cell.line)?;
        let last = line.cells.last()?;
        let (width, more) = self.open_width(cell);
        let full = cell.column + 1 == line.cells.len() && columns(&self.buffer.text()[cell.shown.clone()]) == width;
        Some((line.block?, last.at + last.width + more + usize::from(full)))
    }

    /// The columns of the view the open cell takes on a row; none on others.
    pub fn open_cell(&self, row: usize) -> Option<(usize, usize)> {
        let cell = self.cell.as_ref()?;
        let place = &self.rendered.lines[cell.line];
        let shown = self.layout.get(row).filter(|shown| matches!(shown, document::Row::Line(_)))?;
        let found = &self.table_line(cell.line)?.cells[cell.column];
        // A column with nothing in it has the cursor's cell.
        place.pieces.contains(&shown.piece()).then(|| (found.at, found.at + self.open_width(cell).0.max(1)))
    }

    /// The open cell's row, its text highlighted as in Source from
    /// `highlighted`, Source's lines as far as they are made.
    pub fn cell_source(
        &self,
        line: &markdown::Line,
        highlighted: &[Line<'static>],
        styles: &Styles,
    ) -> Option<Line<'static>> {
        let cell = self.cell.as_ref()?;
        let whole = super::super::source_line(highlighted, cell.line, &self.buffer.line(cell.line), styles);
        let start = self.buffer.line_start(cell.line);
        let raw = super::super::slice(&whole, &(cell.shown.start - start..cell.shown.end - start));
        let drawn = |spans: &[Span]| -> Vec<ratatui::text::Span<'static>> {
            let drawn = |span: &Span| ratatui::text::Span::styled(span.text.clone(), styles.content(span.style));
            spans.iter().map(drawn).collect()
        };
        let open = line.cells[cell.column].spans.clone();
        let mut spans = drawn(&line.spans[..open.start]);
        spans.extend(raw.spans);
        spans.extend(drawn(&line.spans[open.end..]));
        Some(Line::from(spans))
    }

    /// A line of the layout as it is with a cell open: in the open cell's
    /// table with that column as wide as it is now, and its text in it.
    pub(super) fn with_cell(&self, piece: usize, line: &'a markdown::Line) -> Cow<'a, markdown::Line> {
        let Some(cell) = self.cell.as_ref().filter(|cell| {
            let region = &self.rendered.regions[self.rendered.lines[cell.line].region];
            region.pieces.contains(&piece) && line.cells.len() > cell.column
        }) else {
            return Cow::Borrowed(line);
        };
        let (width, more) = self.open_width(cell);
        let mut line = line.clone();
        let spans = line.cells[cell.column].spans.clone();
        let open = self.rendered.lines[cell.line].pieces.contains(&piece);
        if open {
            let text = self.buffer.text();
            let raw = Span::shown(&text[cell.shown.clone()], Style::new(), cell.shown.clone(), text);
            line.spans[spans.end].text = " ".repeat(width - columns(&raw.text));
            line.spans.splice(spans.clone(), [raw]);
            line.cells[cell.column].spans = spans.start..spans.start + 1;
        } else {
            let rule = self.table_lines(cell).start + 1;
            let rule = self.rendered.lines[rule].pieces.contains(&piece);
            if rule {
                line.spans[spans.end].style = line.spans[spans.start].style;
            }
            line.spans[spans.end].text.push_str(&if rule { "─" } else { " " }.repeat(more));
        }
        line.cells[cell.column].width = width;
        for right in &mut line.cells[cell.column + 1..] {
            right.at += more;
            if open {
                right.spans = right.spans.start + 1 - spans.len()..right.spans.end + 1 - spans.len();
            }
        }
        Cow::Owned(line)
    }

    /// The column of the view that shows a byte of a table's line.
    pub(super) fn cell_place(&self, line: &markdown::Line, offset: usize) -> usize {
        let Some((column, written)) = cell_of(line, offset) else { return 0 };
        let cell = &line.cells[column];
        let mut at = cell.at;
        // The end of the text before it.
        let mut before = None;
        let mut sourced = false;
        for span in &line.spans[cell.spans.clone()] {
            let width = columns(&span.text);
            if let Some(source) = &span.source {
                sourced = true;
                if offset < source.start {
                    return before.unwrap_or(at);
                }
                if source.contains(&offset) || source.start == offset {
                    let into = |into: usize| at + columns(span.text.get(..into).unwrap_or(""));
                    return if span.exact { into(offset - source.start) } else { before.unwrap_or(at) };
                }
                before = Some(at + width);
            }
            at += width;
        }
        if sourced {
            return before.unwrap_or(at);
        }
        // Under the head a line is drawn, not what is written.
        let into = self.buffer.text().get(written.text.start..offset).unwrap_or_default();
        cell.at + columns(into).min(cell.width)
    }

    /// The byte shown at a column of the view on a table's line: right of a
    /// cell's text its end.
    pub(super) fn cell_offset(&self, line: &markdown::Line, column: usize) -> Option<usize> {
        let index = column_at(line, column);
        let (cell, written) = up_to(line, index)?;
        if line.cells[index].written.is_none() {
            return Some(written.text.end);
        }
        let mut at = cell.at;
        // The end of the text before it.
        let mut before = None;
        for span in &line.spans[cell.spans.clone()] {
            let width = columns(&span.text);
            if let Some(source) = &span.source {
                if column < at
                    && let Some(before) = before
                {
                    return Some(before);
                }
                if column < at + width {
                    let into = if span.exact { byte_at(&span.text, column.saturating_sub(at)) } else { 0 };
                    return Some(settled(self.buffer.text(), source.start + into));
                }
                before = Some(source.end);
            }
            at += width;
        }
        Some(if before.is_some() { written.text.end } else { self.raw_offset(cell, written, column) })
    }

    /// The byte at a column of the view on a cell once it is open.
    fn raw_offset(&self, cell: &Cell, written: &Written, column: usize) -> usize {
        let text = self.buffer.text();
        let raw = &text[written.text.clone()];
        let into = column.saturating_sub(cell.at);
        settled(text, written.text.start + if into >= columns(raw) { raw.len() } else { byte_at(raw, into) })
    }

    /// The offset at a column of the view on a table's line, in the cell
    /// that opens there; none for another line.
    pub(super) fn enter_cell(&self, line: usize, column: usize) -> Option<usize> {
        let found = self.table_line(line)?;
        let (cell, written) = up_to(found, column_at(found, column))?;
        Some(self.raw_offset(cell, written, column))
    }

    /// The nearest line of an open cell's table that way, past the one under
    /// the head.
    fn next_row(&self, cell: &OpenCell, forward: bool) -> Option<&'a markdown::Line> {
        let lines = self.table_lines(cell);
        let rule = lines.start + 1;
        let next = if forward {
            (cell.line + 1..lines.end).find(|line| *line != rule)
        } else {
            (lines.start..cell.line).rev().find(|line| *line != rule)
        };
        self.table_line(next?)
    }

    /// The cell after the open one, or the one before it; none at the
    /// table's end.
    pub fn next_cell(&self, forward: bool) -> Option<&'a Written> {
        let cell = self.cell.as_ref()?;
        let line = self.table_line(cell.line)?;
        let written = |cells: &'a [Cell]| {
            let mut written = cells.iter().filter_map(|cell| cell.written.as_ref());
            if forward { written.next() } else { written.next_back() }
        };
        let beside = if forward { &line.cells[cell.column + 1..] } else { &line.cells[..cell.column] };
        written(beside).or_else(|| written(&self.next_row(cell, forward)?.cells))
    }

    /// The cell below the open one, in its column where the row has it.
    pub fn cell_below(&self) -> Option<&'a Written> {
        let cell = self.cell.as_ref()?;
        up_to(self.next_row(cell, true)?, cell.column).map(|(_, written)| written)
    }

    /// Where a motion takes the cursor from the open cell; none for one to
    /// the text's start or end.
    pub(super) fn cell_motion(&self, cell: &OpenCell, motion: Motion) -> Option<(usize, Option<usize>)> {
        let text = &cell.written.text;
        let to = match motion {
            Motion::Home => text.start,
            Motion::End => text.end,
            Motion::Right | Motion::WordRight if cell.caret >= text.end => self.cross(cell, true),
            Motion::Left | Motion::WordLeft if cell.caret <= text.start => self.cross(cell, false),
            Motion::Left | Motion::Right | Motion::WordLeft | Motion::WordRight => {
                let mut still: Buffer = self.buffer.still();
                still.set_cursor(cell.caret);
                still.step(motion);
                let forward = matches!(motion, Motion::Right | Motion::WordRight);
                // Over an escaped pipe whole.
                let whole = |at: usize| if in_pipe(self.buffer.text(), at) { at + 1 } else { at };
                if forward { whole(still.cursor()).min(text.end) } else { settled(still.text(), still.cursor()) }
            }
            Motion::Up(_) | Motion::Down(_) => {
                let goal = self.buffer.goal().unwrap_or_else(|| self.place(cell.caret).1);
                return Some((self.over_rows(cell, motion, goal), Some(goal)));
            }
            Motion::Start | Motion::Finish => return None,
        };
        Some((to, None))
    }

    /// Past a cell's edge: to the cell there, or out of the table.
    fn cross(&self, cell: &OpenCell, forward: bool) -> usize {
        if let Some(next) = self.next_cell(forward) {
            return if forward { next.text.start } else { next.text.end };
        }
        let lines = self.table_lines(cell);
        let out = if forward {
            Some(lines.end).filter(|line| *line < self.buffer.lines()).map(|line| self.buffer.line_start(line))
        } else {
            let before = lines.start.checked_sub(1);
            before.map(|line| self.buffer.line_start(line) + self.buffer.line(line).len())
        };
        out.unwrap_or(cell.caret)
    }

    /// Up or down from the open cell: in its column, then to what opens
    /// beyond the table.
    fn over_rows(&self, cell: &OpenCell, motion: Motion, goal: usize) -> usize {
        let (count, down) = match motion {
            Motion::Up(count) => (count, false),
            Motion::Down(count) => (count, true),
            _ => return cell.caret,
        };
        let lines = self.table_lines(cell);
        let room = if down { lines.end - 1 - cell.line } else { cell.line - lines.start };
        if count <= room {
            let to = if down { cell.line + count } else { cell.line - count };
            return self.in_column(cell, to, goal);
        }
        let next = if down {
            Some(lines.end).filter(|line| *line < self.rendered.lines.len())
        } else {
            lines.start.checked_sub(1)
        };
        let Some(next) = next else {
            return self.in_column(cell, if down { lines.end - 1 } else { lines.start }, goal);
        };
        let row = |line: usize| self.rows_of(&self.rendered.lines[line].pieces).start;
        // Below the last row is the bar of a wide table.
        let whole = self.rows_of(&self.rendered.regions[self.rendered.lines[cell.line].region].pieces);
        let last = row(lines.end - 1) + 1;
        self.beyond((next, count - room - 1), whole.end - last, row(lines.start)..whole.end, (goal, down))
    }

    /// The offset at a column of the view on another line of an open cell's
    /// table: in the same column, wider though it may be now. From a row
    /// that ends short of the head's columns, in the one the cursor kept to.
    fn in_column(&self, cell: &OpenCell, line: usize, goal: usize) -> usize {
        let (Some(from), Some(to)) = (self.table_line(cell.line), self.table_line(line)) else { return cell.caret };
        let last = from.cells[cell.column + 1..].iter().all(|cell| cell.written.is_none());
        let kept = if last { column_at(to, goal).max(cell.column) } else { cell.column };
        up_to(to, kept).map_or(cell.caret, |(found, written)| self.raw_offset(found, written, goal))
    }
}
