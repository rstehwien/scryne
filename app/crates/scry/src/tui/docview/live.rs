//! What Edit shows of a Markdown document: its layout's rows, and where the
//! cursor is, the source it is edited as (024 What opens).
//!
//! A [`Live`] is made from a text, the layout of that text and the rows the
//! layout takes, and knows nothing of the screen. The cursor's [`Region`]
//! is open: the line it is on, or the whole paragraph or block that line is
//! part of. Its rows are its source's, wrapped as Source wraps them, in
//! place of the rows the layout draws it at; a picture stays, below them.
//! Several blank lines are drawn as one gap, or as none in a list. While
//! the cursor is on one of them each has a row, so that it moves on screen
//! as it moves through them. In a table only the cursor's cell is open, in
//! the row the layout draws it on ([`cells`]). Every other row is the
//! layout's.
//!
//! Offsets are bytes of the source, columns are cells from a row's start.
//!
//! [`Region`]: super::super::markdown::Region

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use ratatui::text::Line;

use super::super::buffer::{Buffer, Motion, columns};
use super::super::document;
use super::super::markdown::{self, Embed, Kind, Piece, Rendered, Span};
use super::super::style::Styles;
use super::super::wrap::{self, Rows};

pub mod cells;

use cells::OpenCell;

/// The cells before the text of a picture's note, an arrow and blanks.
const NOTE: usize = 4;

/// How much is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// One source line.
    Line,
    /// A paragraph, or other text, written over several lines.
    Paragraph,
    /// A code block, front matter, HTML or a diagram.
    Block,
    /// A table's cell, on its row.
    Cell,
}

/// A row Edit shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row<'a> {
    /// Source: a line and the bytes of it on the row.
    Open(&'a wrap::Row),
    /// A row of the layout.
    Layout(&'a document::Row),
}

/// The open part of a document.
#[derive(Debug)]
struct Open {
    opened: Opened,
    /// The source lines open.
    lines: Range<usize>,
    /// The source lines that have rows, more than those open when they are
    /// blank, and the rows.
    written: Range<usize>,
    rows: Rows,
    /// The layout's rows they take the place of, and those of them that
    /// stay, below.
    replaced: Range<usize>,
    kept: Vec<usize>,
}

/// What was last open of a layout, kept as wrapping a long block takes time
/// and each key and draw read it several times.
#[derive(Debug, Default)]
pub struct Kept(RefCell<Option<(usize, Arc<Open>)>>);

/// A document as Edit shows it, for one place of the cursor.
#[derive(Debug)]
pub struct Live<'a> {
    rendered: &'a Rendered,
    layout: &'a [document::Row],
    buffer: &'a Buffer,
    width: usize,
    open: Option<Arc<Open>>,
    /// The table's cell open, in place of `open`.
    cell: Option<OpenCell>,
}

impl<'a> Live<'a> {
    /// `buffer`'s text as Edit shows it: `rendered` is its layout and
    /// `layout` that layout's rows. What is open is wrapped at `width`.
    /// Nothing `opens` before the cursor is placed, or in a text that
    /// cannot be edited.
    pub fn new(
        rendered: &'a Rendered,
        layout: &'a [document::Row],
        buffer: &'a Buffer,
        width: usize,
        opens: bool,
    ) -> Self {
        Self::keeping(&Kept::default(), rendered, layout, buffer, (width, opens))
    }

    /// The same, with what was last open of the same layout, rows and width.
    pub fn keeping(
        kept: &Kept,
        rendered: &'a Rendered,
        layout: &'a [document::Row],
        buffer: &'a Buffer,
        (width, opens): (usize, bool),
    ) -> Self {
        let mut live = Self { rendered, layout, buffer, width, open: None, cell: None };
        if opens && let Some(place) = rendered.place_at(buffer.cursor()) {
            live.cell = live.opening_cell(live.line(buffer.cursor()));
            if live.cell.is_some() {
                return live;
            }
            let mut kept = kept.0.borrow_mut();
            let open = match kept.take() {
                Some((region, open)) if region == place.region => open,
                _ => Arc::new(live.opening(place.region)),
            };
            *kept = Some((place.region, open.clone()));
            live.open = Some(open);
        }
        live
    }

    /// What opens for the cursor in a region.
    fn opening(&self, region: usize) -> Open {
        let written = self.written(region);
        let region = &self.rendered.regions[region];
        let replaced = self.rows_of(&region.pieces);
        let kept = replaced
            .clone()
            .filter(|row| matches!(self.layout[*row], document::Row::Picture { .. } | document::Row::Note { .. }))
            .collect();
        let opened = match region.block.map(|block| &self.rendered.blocks[block].kind) {
            Some(Kind::Code(_) | Kind::FrontMatter | Kind::Html | Kind::Diagram | Kind::Table) => Opened::Block,
            _ if region.lines.len() > 1 => Opened::Paragraph,
            _ => Opened::Line,
        };
        // Of several blank lines the cursor's alone is open.
        let lines = region.lines.clone();
        let rows = Rows::part(self.buffer, written.clone(), self.width);
        Open { opened, lines, written, rows, replaced, kept }
    }

    /// Whether a source line is blank, and not a line of a block.
    fn blank(&self, line: usize) -> bool {
        let region = self.rendered.lines.get(line).map(|place| &self.rendered.regions[place.region]);
        region.is_some_and(|region| region.block.is_none()) && self.buffer.line(line).trim().is_empty()
    }

    /// The source lines that have rows while a region is open: its own, and
    /// the blank ones around a blank one.
    fn written(&self, region: usize) -> Range<usize> {
        let mut lines = self.rendered.regions[region].lines.clone();
        if self.blank(lines.start) {
            while lines.start > 0 && self.blank(lines.start - 1) {
                lines.start -= 1;
            }
            while self.blank(lines.end) {
                lines.end += 1;
            }
        }
        lines
    }

    /// The layout's rows that show some pieces; for no pieces, where rows
    /// for them would go.
    fn rows_of(&self, pieces: &Range<usize>) -> Range<usize> {
        let row = |piece: usize| self.layout.partition_point(|row| row.piece() < piece);
        row(pieces.start)..row(pieces.end)
    }

    /// How much is open, and its source lines; none when nothing is.
    pub fn opened(&self) -> Option<(Opened, Range<usize>)> {
        let cell = self.cell.as_ref().map(|cell| (Opened::Cell, cell.line..cell.line + 1));
        cell.or_else(|| self.open.as_ref().map(|open| (open.opened, open.lines.clone())))
    }

    /// The images and diagrams whose source is in what is open.
    pub fn open_visuals(&self) -> impl Iterator<Item = &'a Embed> {
        let open = self.opened().map(|(_, lines)| {
            let bytes = self.buffer.line_start(lines.start)..self.buffer.line_start(lines.end);
            let region = &self.rendered.regions[self.rendered.lines[lines.start].region];
            (region.pieces.clone(), self.cell.as_ref().map_or(bytes, |cell| cell.written.within.clone()))
        });
        let (pieces, bytes) = open.unwrap_or((0..0, 0..0));
        self.rendered.pieces[pieces].iter().filter_map(move |piece| match piece {
            Piece::Visual(visual) => {
                let source = &self.rendered.blocks[visual.block].source;
                (source.start < bytes.end && source.end > bytes.start).then_some(&visual.embed)
            }
            Piece::Line(_) => None,
        })
    }

    /// The block of the layout that a source line is of.
    pub fn region_block(&self, line: usize) -> Option<usize> {
        self.rendered.regions[self.rendered.lines.get(line)?.region].block
    }

    /// How many rows there are.
    pub fn total(&self) -> usize {
        let open = self.open.as_ref();
        let (more, fewer) = open.map_or((0, 0), |open| (open.rows.rows.len() + open.kept.len(), open.replaced.len()));
        self.layout.len() - fewer + more
    }

    /// A row, from the first.
    pub fn row(&self, row: usize) -> Option<Row<'_>> {
        let Some(open) = &self.open else { return self.layout.get(row).map(Row::Layout) };
        if let Some(shown) = row.checked_sub(open.replaced.start).and_then(|at| open.rows.rows.get(at)) {
            return Some(Row::Open(shown));
        }
        self.layout.get(self.layout_row(row)?).map(Row::Layout)
    }

    /// The layout's row that a row is, which an open one is not. It may be
    /// past the last.
    fn layout_row(&self, row: usize) -> Option<usize> {
        let Some(open) = &self.open else { return Some(row) };
        let Some(past) = row.checked_sub(open.replaced.start) else { return Some(row) };
        let past = past.checked_sub(open.rows.rows.len())?;
        Some(match open.kept.get(past) {
            Some(kept) => *kept,
            None => open.replaced.end + past - open.kept.len(),
        })
    }

    /// An open row's text, highlighted as Source is, from `highlighted`:
    /// Source's lines, as far as they are made.
    pub fn source_line(&self, row: &wrap::Row, highlighted: &[Line<'static>], styles: &Styles) -> Line<'static> {
        let line = super::source_line(highlighted, row.line, &self.buffer.line(row.line), styles);
        super::slice(&line, &row.bytes)
    }

    /// The line of a layout's row, with the open cell in it where it is in
    /// that table; none for a row that is no line.
    pub fn line_shown(&self, row: &document::Row) -> Option<Cow<'a, markdown::Line>> {
        match (row, &self.rendered.pieces[row.piece()]) {
            (document::Row::Line(piece), Piece::Line(line)) => Some(self.with_cell(*piece, line)),
            (document::Row::Fallback { line, .. }, Piece::Visual(visual)) => {
                visual.fallback.get(*line).map(Cow::Borrowed)
            }
            _ => None,
        }
    }

    /// The text of a layout's row.
    fn spans(&self, row: &document::Row) -> Cow<'a, [Span]> {
        match self.line_shown(row) {
            Some(Cow::Borrowed(line)) => Cow::Borrowed(&line.spans),
            Some(Cow::Owned(line)) => Cow::Owned(line.spans),
            None => Cow::Borrowed(&[]),
        }
    }

    /// The source line `at` is on.
    fn line(&self, at: usize) -> usize {
        self.rendered.lines.partition_point(|place| place.source.start <= at).saturating_sub(1)
    }

    /// The row a byte of the source is on, and its column there. A mark
    /// that is not drawn is at the text beside it, and a line that is not
    /// drawn where it would be.
    pub fn place(&self, offset: usize) -> (usize, usize) {
        let line = self.line(offset);
        let Some(open) = &self.open else {
            let (row, column) = self.layout_place(line, offset);
            return (row.min(self.layout.len().saturating_sub(1)), column);
        };
        if open.written.contains(&line) {
            let (row, column) = open.rows.place(self.buffer, offset);
            return (open.replaced.start + row, column);
        }
        let (row, column) = self.layout_place(line, offset);
        let row = if line < open.written.start {
            row.min(open.replaced.start.saturating_sub(1))
        } else {
            let past = row.saturating_sub(open.replaced.end) + open.kept.len();
            open.replaced.start + open.rows.rows.len() + past
        };
        (row.min(self.total() - 1), column)
    }

    /// The layout's row and the column that show a byte of a source line.
    fn layout_place(&self, line: usize, offset: usize) -> (usize, usize) {
        let Some(place) = self.rendered.lines.get(line) else { return (0, 0) };
        let rows = self.rows_of(&place.pieces);
        // The picture it is part of; the text that ends there, comes after
        // it, or is the last before it.
        let (mut picture, mut ends, mut after, mut last) = (None, None, None, None);
        for row in rows.clone() {
            let shown = &self.layout[row];
            if let Some(line) = self.line_shown(shown).filter(|line| !line.cells.is_empty()) {
                return (row, self.cell_place(&line, offset));
            }
            if let Piece::Visual(visual) = &self.rendered.pieces[shown.piece()]
                && self.rendered.blocks[visual.block].source.contains(&offset)
            {
                picture = picture.or(Some((row, 0)));
            }
            let mut at = 0;
            let mut first = true;
            for span in &*self.spans(shown) {
                let width = columns(&span.text);
                if let Some(source) = &span.source {
                    if source.contains(&offset) || source.start == offset {
                        if span.exact {
                            return (row, at + columns(span.text.get(..offset - source.start).unwrap_or("")));
                        }
                        // The end of a link's text, not its address, drawn
                        // for the marks after it.
                        return ends.filter(|(ended, _)| *ended == row).unwrap_or((row, at));
                    }
                    if source.end == offset {
                        ends = Some((row, at + width));
                    } else if source.end < offset {
                        last = Some((row, at + width));
                    } else if after.is_none() {
                        // A mark such as `-` is where the layout draws its own.
                        let own = first && shown.piece() == place.pieces.start;
                        let mark = if own { self.buffer.position(offset).1 } else { at };
                        after = Some((row, mark.min(at)));
                    }
                    first = false;
                }
                at += width;
            }
        }
        picture.or(ends).or(after).or(last).unwrap_or((rows.start, 0))
    }

    /// Where the lines that open with `offset`, or have rows with it, start.
    pub fn lead(&self, offset: usize) -> usize {
        let region = self.rendered.place_at(offset).map(|place| place.region);
        region.map_or(offset, |region| self.buffer.line_start(self.written(region).start))
    }

    /// The columns of a row that show any of a range of the source, from
    /// and to: one past the text of an open line whose break is in it, and
    /// all that stands for a picture. None where the row shows none of it.
    pub fn cells(&self, row: usize, range: &Range<usize>) -> Option<(usize, usize)> {
        let shown = match self.row(row)? {
            Row::Open(part) => {
                let start = self.buffer.line_start(part.line);
                let text = self.buffer.line(part.line);
                let (first, end) = (start + part.bytes.start, start + part.bytes.end);
                let column = |at: usize| columns(text.get(part.bytes.start..at - start).unwrap_or_default());
                let (from, to) = (range.start.max(first), range.end.min(end));
                let past = part.last && range.end > end;
                let cells = (from <= to).then(|| (column(from), column(to) + usize::from(past)))?;
                return (cells.0 < cells.1).then_some(cells);
            }
            Row::Layout(shown) => shown,
        };
        let mut found: Option<(usize, usize)> = None;
        let mut at = 0;
        for span in &*self.spans(shown) {
            let width = columns(&span.text);
            if let Some(source) = &span.source {
                let (from, to) = (range.start.max(source.start), range.end.min(source.end));
                if from < to {
                    let column = |to: usize| at + columns(span.text.get(..to - source.start).unwrap_or(&span.text));
                    let cells = if span.exact { (column(from), column(to)) } else { (at, at + width) };
                    found = Some(found.map_or(cells, |(first, _)| (first, cells.1)));
                }
            }
            at += width;
        }
        if let Piece::Visual(visual) = &self.rendered.pieces[shown.piece()] {
            let source = &self.rendered.blocks[visual.block].source;
            let whole = range.start < source.end && range.end > source.start;
            return found.or(match shown {
                document::Row::Note { text, .. } if whole => Some((0, NOTE + columns(text))),
                _ if whole => Some((0, at.max(1))),
                _ => None,
            });
        }
        found.filter(|(from, to)| from < to)
    }

    /// The source lines a row is drawn for, as bytes.
    pub fn lines_of(&self, row: usize) -> Range<usize> {
        let (first, last) = match self.row(row) {
            Some(Row::Open(part)) => (part.line, part.line),
            Some(Row::Layout(shown)) => (self.line_of(shown.piece(), true), self.line_of(shown.piece(), false)),
            None => return 0..0,
        };
        let source = |line: usize| self.rendered.lines.get(line).map_or(0..0, |place| place.source.clone());
        source(first).start..source(last).end.max(source(first).end)
    }

    /// Whether a row is a gap of the layout whose blank line is in a range
    /// of the source.
    pub fn gap_in(&self, row: usize, range: &Range<usize>) -> bool {
        let Some(Row::Layout(shown @ document::Row::Line(piece))) = self.row(row) else { return false };
        self.spans(shown).iter().all(|span| span.text.is_empty())
            && range.contains(&self.buffer.line_start(self.line_of(*piece, true)))
    }

    /// The block of the layout that a row shows; none for an open row.
    pub fn block(&self, row: usize) -> Option<usize> {
        match self.row(row)? {
            Row::Open(_) => None,
            Row::Layout(shown) => self.rendered.pieces[shown.piece()].block(),
        }
    }

    /// The byte of the source at a column of a row: that of the character
    /// there, or right of the text the end of what the row shows. It is
    /// always on the row, where the row shows any.
    pub fn offset_at(&self, row: usize, column: usize) -> usize {
        let row = row.min(self.total().saturating_sub(1));
        if let Some(Row::Open(_)) = self.row(row)
            && let Some(open) = &self.open
        {
            return open.rows.offset_at(self.buffer, row - open.replaced.start, column);
        }
        self.layout_row(row).map_or(0, |row| self.layout_offset(row, column))
    }

    fn layout_offset(&self, row: usize, column: usize) -> usize {
        let Some(shown) = self.layout.get(row) else { return 0 };
        let piece = shown.piece();
        if let (document::Row::Picture { .. } | document::Row::Note { .. }, Piece::Visual(visual)) =
            (shown, &self.rendered.pieces[piece])
        {
            return self.rendered.blocks[visual.block].source.start;
        }
        let table = self.line_shown(shown).filter(|line| !line.cells.is_empty());
        if let Some(offset) = table.and_then(|line| self.cell_offset(&line, column)) {
            return offset;
        }
        let mut at = 0;
        // The last text with a source so far, and where that text ends.
        let mut before: Option<&Span> = None;
        let spans = self.spans(shown);
        for span in &*spans {
            let width = columns(&span.text);
            if let Some(source) = &span.source {
                if column < at {
                    // On what the layout adds, a mark before the text.
                    return before.and_then(|span| span.source.as_ref()).map_or_else(
                        || {
                            let line = self.line(source.start);
                            let own = self.rendered.lines[line].pieces.start == piece;
                            let mark = if own { self.buffer.offset_at(line, column) } else { source.start };
                            mark.min(source.start)
                        },
                        |source| source.end,
                    );
                }
                if column < at + width {
                    let into = if span.exact { byte_at(&span.text, column - at) } else { 0 };
                    return source.start + into;
                }
                before = Some(span);
            }
            at += width;
        }
        let Some((last, source)) = before.and_then(|span| Some((span, span.source.as_ref()?))) else {
            // A gap, or a mark alone: its line's column.
            return self.buffer.offset_at(self.line_of(piece, true), column);
        };
        if column < at {
            return source.end;
        }
        // The source line's end, with the marks not drawn, where the row is
        // the last to show any of the line.
        let line = self.line(source.end.saturating_sub(1).max(source.start));
        let place = &self.rendered.lines[line];
        let end = if place.pieces.end == piece + 1 {
            source.end.max(place.source.start + self.buffer.line(line).len())
        } else {
            source.end
        };
        if self.layout_place(self.line(end), end).0 == row {
            return end;
        }
        // The next row starts there, as in a word cut in two.
        let cut = last.text.char_indices().next_back().map_or(0, |(at, _)| at);
        if last.exact { source.start + cut } else { source.start }
    }

    /// The source line a piece is drawn for, the first or the last of
    /// them; for a gap that has none, the next line that way.
    fn line_of(&self, piece: usize, first: bool) -> usize {
        let lines = &self.rendered.lines;
        let next = lines.partition_point(|place| place.pieces.end <= piece).min(lines.len().saturating_sub(1));
        if first {
            return next;
        }
        let last = lines.partition_point(|place| place.pieces.start <= piece).saturating_sub(1);
        // A picture from a table's cell is drawn before the table's lines.
        let region = &self.rendered.regions[lines[next].region];
        if region.pieces.contains(&piece) { last.max(next) } else { last }
    }

    /// Where a motion that goes by rows takes the cursor, and the column
    /// that up and down keep to; none for a motion that does not, as
    /// [`Rows::motion`]. One row up or down from what is open goes to the
    /// source line next to it, drawn or not, so every line can be reached.
    /// In a table's cell left and right go by its text too.
    pub fn motion(&self, motion: Motion) -> Option<(usize, Option<usize>)> {
        if let Some(cell) = &self.cell {
            return self.cell_motion(cell, motion);
        }
        let cursor = self.buffer.cursor();
        let (row, column) = self.place(cursor);
        let goal = self.buffer.goal().unwrap_or(column);
        let (count, down) = match (motion, &self.open) {
            (Motion::Up(count), _) => (count, false),
            (Motion::Down(count), _) => (count, true),
            (Motion::Home | Motion::End, Some(open)) => return open.rows.motion(self.buffer, motion),
            (Motion::Home | Motion::End, None) => {
                let edge = if matches!(motion, Motion::Home) { 0 } else { usize::MAX };
                let offset = self.offset_at(row, edge);
                return (offset != cursor).then_some((offset, None));
            }
            _ => return None,
        };
        let offset = match &self.open {
            Some(open) => self.leave(open, count, goal, down),
            None => self.pass(row, count, goal, down),
        };
        Some((offset, Some(goal)))
    }

    /// Up or down with nothing open: over the layout's rows, past those
    /// that show no more than one before them, such as a picture's.
    fn pass(&self, row: usize, count: usize, goal: usize, down: bool) -> usize {
        let further = |to: &usize| {
            let at = self.place(self.offset_at(*to, goal)).0;
            if down { at > row } else { at < row }
        };
        let to = if down {
            (row.saturating_add(count)..self.total()).find(further)
        } else {
            (0..=row.saturating_sub(count)).rev().find(further)
        };
        // Fewer rows than that are left: to the last one, or the first.
        let edge = if down { self.total().saturating_sub(1) } else { 0 };
        self.offset_at(to.unwrap_or(edge), goal)
    }

    /// Up or down from the open rows: over them, and then to what opens.
    fn leave(&self, open: &Open, count: usize, goal: usize, down: bool) -> usize {
        let (at, _) = open.rows.place(self.buffer, self.buffer.cursor());
        let last = open.rows.rows.len() - 1;
        let room = if down { last - at } else { at };
        if count <= room {
            return open.rows.offset_at(self.buffer, if down { at + count } else { at - count }, goal);
        }
        let next = if down {
            Some(open.written.end).filter(|line| *line < self.rendered.lines.len())
        } else {
            open.written.start.checked_sub(1)
        };
        let Some(next) = next else {
            return open.rows.offset_at(self.buffer, if down { last } else { 0 }, goal);
        };
        self.beyond((next, count - room - 1), open.kept.len(), open.replaced.clone(), (goal, down))
    }

    /// Up or down out of what is open: to the source line `next` to it, or
    /// with rows `between` them that many further. `kept` rows are below
    /// what is open and part of it, as a picture's; `around` are all it has
    /// in the layout.
    fn beyond(
        &self,
        (next, between): (usize, usize),
        kept: usize,
        around: Range<usize>,
        (goal, down): (usize, bool),
    ) -> usize {
        if between == 0 || down && between < kept {
            return self.enter(next, goal, down);
        }
        let row = if down {
            Some(around.end + between - kept).filter(|row| *row < self.layout.len())
        } else {
            around.start.checked_sub(between + 1)
        };
        match row {
            Some(row) => self.land(row, goal, down),
            None if down => self.enter(self.rendered.lines.len() - 1, goal, false),
            None => self.enter(0, goal, true),
        }
    }

    /// The offset at a column of the first or the last row that a source
    /// line's region has once it is open.
    fn enter(&self, line: usize, goal: usize, first: bool) -> usize {
        if let Some(offset) = self.enter_cell(line, goal) {
            return offset;
        }
        let rows = Rows::part(self.buffer, self.written(self.rendered.lines[line].region), self.width);
        rows.offset_at(self.buffer, if first { 0 } else { rows.rows.len() - 1 }, goal)
    }

    /// The offset a motion of several rows takes from a row of the layout:
    /// the first or last of what opens there, or a character inside it.
    fn land(&self, row: usize, goal: usize, down: bool) -> usize {
        let line = self.line_of(self.layout[row].piece(), down);
        let rows = self.rows_of(&self.rendered.regions[self.rendered.lines[line].region].pieces);
        let edge = if down { row == rows.start } else { row + 1 == rows.end };
        if edge || !rows.contains(&row) { self.enter(line, goal, down) } else { self.layout_offset(row, goal) }
    }
}

/// The byte of the character at a column of a text.
fn byte_at(text: &str, column: usize) -> usize {
    text.char_indices().map(|(at, _)| at).take_while(|at| columns(&text[..*at]) <= column).last().unwrap_or(0)
}

#[cfg(test)]
mod tests;
