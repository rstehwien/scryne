//! Edit, a Markdown file's view: its layout with the cursor's line open as
//! source ([`live`](super::live)), drawn, moved through and typed in (024
//! The Edit view, Moving and scrolling).
//!
//! The cursor and selection are the text's own, those Source has. Nothing
//! is open before a key or a click places the cursor.
//!
//! A layout is read only while it is of the text as it is now. [`relay`]
//! makes it so when the text has changed, before anything reads it: it lays
//! out the blocks around the change and moves the rest
//! ([`Document::follow`]), so typing waits for no layout of the whole, which
//! a job makes meanwhile. What still finds an older one is given none.
//!
//! What opens takes more rows than it was drawn on, and what closes fewer.
//! Whoever moves the cursor or changes the text notes how it was
//! ([`before`]) and then scrolls so that the rows stay where they were:
//! after a motion, the first row of what opens ([`moved`]); after a change,
//! the row typed on ([`changed`]); after a click, the row under the pointer
//! ([`hold`]). While all of the document fits in the view it is not scrolled
//! at all, which drawing it sees to ([`draw`]).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use ratatui::buffer::Buffer as Cells;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Widget, Wrap};

use super::super::buffer::Buffer;
use super::super::change::Change;
use super::super::document::{self, Document, Made, Presentation, Showing};
use super::super::markdown::{self, Rendered};
use super::super::render::{For, Limits};
use super::super::scrollbar::Extent;
use super::super::style::{Role, Styles};
use super::super::wrap::Rows;
use super::live::cells::OpenCell;
use super::live::{Live, Opened, Row};
use super::{Layer, Scrolled, draw_line, muted, paint, shift, signed, text};

/// What a layout of a Markdown text is made for.
pub fn stamp(generation: u64, width: u16, styles: &Styles) -> String {
    format!("{generation} {width} {}", styles.stamp())
}

/// Makes the layout, at the width it was, that of the text when it has
/// changed since: every offset and row read from it is then of this text.
/// The first layout of a document is left to its job, as is the whole of one
/// that only followed a change.
pub fn relay(doc: &mut Document, styles: &Styles) {
    if doc.layout_generation() == Some(doc.generation) {
        return;
    }
    let Some(width) = doc.rendered().map(|rendered| rendered.width) else { return };
    if let Some((_, job)) = doc.jobs.remove(&For::Preview) {
        job.cancel();
    }
    let whole = stamp(doc.generation, width, styles);
    let partial = format!("{whole} partial");
    // Another theme's colours are not kept beside new ones.
    let themed = doc.preview().is_some_and(|made| made.stamp.contains(&format!(" {width} {}", styles.stamp())));
    if !themed && let Some(text) = doc.text().filter(|text| text.len() <= Limits::default().text_bytes) {
        let value = Ok(markdown::render(text, width, styles));
        doc.lay(Some(Made { stamp: whole, value }));
        return;
    }
    doc.follow(styles, &partial);
}

/// The document as Edit shows it, given to `read`; none without a layout
/// of the text as it is now.
pub fn with_live<R>(doc: &Document, read: impl FnOnce(&Live<'_>) -> R) -> Option<R> {
    let rendered = doc.rendered().filter(|_| doc.layout_generation() == Some(doc.generation))?;
    Some(read_live(doc, rendered, text::current(doc, Showing::Edit)?, doc.opens(), read))
}

fn read_live<R>(
    doc: &Document,
    rendered: &Rendered,
    buffer: &Buffer,
    opens: bool,
    read: impl FnOnce(&Live<'_>) -> R,
) -> R {
    let how = (usize::from(rendered.width), opens);
    match doc.kept() {
        Some(kept) => read(&Live::keeping(kept, rendered, doc.laid_rows(), buffer, how)),
        None => read(&Live::new(rendered, doc.laid_rows(), buffer, how.0, how.1)),
    }
}

/// A document before its cursor moves or its text changes.
#[derive(Debug)]
pub struct Before {
    buffer: Buffer,
    generation: u64,
    opens: bool,
    top: usize,
}

/// Notes how a document is shown; none without a layout of its text.
pub fn before(doc: &Document) -> Option<Before> {
    let current = doc.rendered().is_some() && doc.layout_generation() == Some(doc.generation);
    let buffer = text::current(doc, Showing::Edit).filter(|_| current)?.still();
    Some(Before { buffer, generation: doc.generation, opens: doc.opens(), top: doc.scroll(Presentation::Preview) })
}

/// The row of the view an offset was on, counted from its top, before; none
/// once the layout it was in is gone.
fn row_before(doc: &Document, before: &Before, offset: impl FnOnce(&Live<'_>) -> usize) -> Option<i64> {
    let rendered = doc.rendered().filter(|_| doc.layout_generation() == Some(before.generation))?;
    let row = read_live(doc, rendered, &before.buffer, before.opens, |live| live.place(offset(live)).0);
    Some(signed(row) - signed(before.top))
}

/// Scrolls so that an offset is on a row of the view, counted from its top,
/// as far as the text's start allows.
fn put(doc: &mut Document, offset: usize, row: i64) {
    let Some(at) = with_live(doc, |live| live.place(offset).0) else { return };
    let top = usize::try_from(signed(at) - row).unwrap_or(0);
    doc.set_scroll(Presentation::Preview, top);
    doc.over = top;
}

/// Scrolls so that the cursor is on a row of the view, as after a click
/// there.
pub fn hold(doc: &mut Document, row: usize) {
    if let Some(cursor) = text::current(doc, Showing::Edit).map(Buffer::cursor) {
        put(doc, cursor, signed(row));
    }
}

/// After the cursor or the selection moved: it is placed, and the text
/// above what opens stays where it was. False when neither moved.
pub fn moved(doc: &mut Document, before: Option<Before>) -> bool {
    let Some(buffer) = text::current(doc, Showing::Edit) else { return false };
    let cursor = buffer.cursor();
    if before.as_ref().is_some_and(|was| was.buffer.cursor() == cursor && was.buffer.anchor() == buffer.anchor()) {
        return false;
    }
    doc.placed = true;
    if let Some(before) = before {
        let mut lead = cursor;
        let row = row_before(doc, &before, |live| {
            lead = live.lead(cursor);
            lead
        });
        if let Some(row) = row {
            put(doc, lead, row);
        }
    }
    true
}

/// The cursor's row before a change that was to other blocks than the one
/// it is in, and left it on its text.
fn row_unchanged(doc: &Document, before: &Before) -> Option<i64> {
    let was = before.buffer.text();
    let change = Change::between(was, doc.text()?)?;
    let cursor = before.buffer.cursor();
    let region = &doc.rendered()?.regions[doc.rendered()?.place_at(cursor)?.region].lines;
    let line = |at: usize| before.buffer.position(at).0;
    let away = line(change.was.end) < region.start || line(change.was.start) >= region.end;
    let stays = change.after(cursor) == Some(doc.buffer.as_ref()?.cursor());
    (away && stays).then(|| row_before(doc, before, |_| cursor))?
}

/// After the text changed: laid out again, the lines changed stay where
/// they were, so the cursor is on the row it would be on had nothing around
/// it been formatted or opened. A change away from the cursor leaves the
/// cursor's row where it was.
pub fn changed(doc: &mut Document, before: Option<Before>, styles: &Styles) {
    doc.placed = true;
    if let Some(row) = before.as_ref().and_then(|before| row_unchanged(doc, before)) {
        relay(doc, styles);
        if let Some(cursor) = doc.buffer.as_ref().map(Buffer::cursor) {
            put(doc, cursor, row);
        }
        return;
    }
    let wanted = before.and_then(|before| {
        let (was, is) = (before.buffer.text(), doc.text()?);
        let same = Change::between(was, is).map_or(was.len(), |change| change.was.start);
        let first = before.buffer.position(same.min(doc.buffer.as_ref()?.cursor())).0;
        Some((first, row_before(doc, &before, |_| before.buffer.line_start(first))?))
    });
    relay(doc, styles);
    let Some((first, row)) = wanted else { return };
    // The rows from there to the cursor, one a line in a table.
    let cell = cell(doc);
    let (Some(buffer), Some(rendered)) = (&doc.buffer, doc.rendered()) else { return };
    let cursor = buffer.cursor();
    let into = if let Some(cell) = cell {
        cell.line.saturating_sub(first)
    } else {
        let last = buffer.position(cursor).0.max(first);
        Rows::part(buffer, first..last + 1, usize::from(rendered.width)).place(buffer, cursor).0
    };
    put(doc, cursor, row + signed(into));
}

/// The images and diagrams whose source is open and was typed in, by their
/// [`visual_key`](document::visual_key).
pub fn typed_in(doc: &Document) -> BTreeSet<String> {
    let keys = with_live(doc, |live| live.open_visuals().map(document::visual_key).collect::<Vec<_>>());
    keys.unwrap_or_default().into_iter().filter(|key| doc.typed(key)).collect()
}

/// The table's cell open at the cursor.
pub fn cell(doc: &Document) -> Option<OpenCell> {
    with_live(doc, |live| live.cell().cloned())?
}

/// What a double click at a byte of the source selects.
pub fn word_at(doc: &Document, offset: usize) -> Option<Range<usize>> {
    let in_cell = with_live(doc, |live| live.word_in_cell(offset)).flatten();
    in_cell.or_else(|| Some(text::current(doc, Showing::Edit)?.word_at(offset)))
}

/// Where Tab (`Some(true)`), Shift+Tab (`Some(false)`) and Enter go from the
/// open cell: the end of the text of the one there.
pub fn cell_towards(doc: &Document, along: Option<bool>) -> Option<usize> {
    let to = |live: &Live<'_>| {
        let next = along.map_or_else(|| live.cell_below(), |forward| live.next_cell(forward));
        next.map(|written| written.text.end)
    };
    with_live(doc, to)?
}

/// The blocks wider than the view, each with its widest line: a table as
/// wide as it is with a cell open.
fn wide(doc: &Document) -> Cow<'_, BTreeMap<usize, usize>> {
    let open = with_live(doc, |live| live.table_width()).flatten();
    let room = doc.rendered().map_or(0, |rendered| usize::from(rendered.width));
    match open.filter(|(_, widest)| *widest > room) {
        Some((block, widest)) => {
            let mut wide = doc.wide().clone();
            wide.insert(block, widest);
            Cow::Owned(wide)
        }
        None => Cow::Borrowed(doc.wide()),
    }
}

/// What keeps its row of the view while the layout under it is replaced.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    /// The cursor, else the byte at the top.
    cursor: bool,
    offset: usize,
    row: i64,
}

/// What a view `height` rows high holds on to: the cursor when it is in
/// view, else the text at the top.
pub fn held(doc: &Document, height: usize) -> Option<Held> {
    let top = doc.scroll(Presentation::Preview);
    let cursor = text::current(doc, Showing::Edit).filter(|_| doc.placed)?.cursor();
    with_live(doc, |live| {
        let row = live.place(cursor).0;
        if (top..top + height).contains(&row) {
            return Held { cursor: true, offset: cursor, row: signed(row) - signed(top) };
        }
        let offset = live.offset_at(top, 0);
        Held { cursor: false, offset, row: signed(live.place(offset).0) - signed(top) }
    })
}

impl Held {
    /// The byte held on to.
    pub fn offset(self) -> usize {
        self.offset
    }

    /// Scrolls the layout that is there now so that what was held is on its
    /// row again; `moved` is where the byte at the top is now.
    pub fn keep(self, doc: &mut Document, moved: Option<usize>) {
        let cursor = text::current(doc, Showing::Edit).map(Buffer::cursor).filter(|_| self.cursor);
        put(doc, cursor.or(moved).unwrap_or(self.offset), self.row);
    }
}

/// The byte of the source at the top of the view.
pub fn top(doc: &Document) -> Option<usize> {
    with_live(doc, |live| live.offset_at(doc.scroll(Presentation::Preview), 0))
}

/// Scrolls a source position to the top.
pub fn show(doc: &mut Document, offset: usize) {
    if let Some(row) = with_live(doc, |live| live.place(offset).0) {
        doc.set_scroll(Presentation::Preview, row);
    }
}

/// The byte of the source at a row and column of the view.
pub fn offset_at(doc: &Document, (row, column): (usize, usize)) -> Option<usize> {
    with_live(doc, |live| live.offset_at(row, column))
}

/// The block a row shows when it is wider than the view, and the cells it
/// is scrolled sideways by; none for an open row, which is wrapped.
pub fn block(doc: &Document, row: usize) -> Option<(usize, usize)> {
    let block = with_live(doc, |live| live.block(row))??;
    wide(doc).contains_key(&block).then(|| (block, doc.block_hscroll.get(&block).copied().unwrap_or(0)))
}

/// What drawing Edit found.
#[derive(Default)]
pub(super) struct Drawn {
    /// The cursor's cell, once it is placed.
    pub cursor: Option<(u16, u16)>,
    pub scrolled: Scrolled,
    /// The first row drawn, and the cells each is scrolled sideways by.
    pub top: usize,
    pub lefts: Vec<usize>,
}

/// Scrolls the cursor into view, sideways too in a block wider than it.
fn reveal(doc: &mut Document, area: Rect, wide: &BTreeMap<usize, usize>) {
    let place = with_live(doc, |live| {
        let (row, column) = live.place(text::current(doc, Showing::Edit).map_or(0, Buffer::cursor));
        (row, column, live.block(row).filter(|block| wide.contains_key(block)))
    });
    let Some((row, column, block)) = place else { return };
    let (height, room) = (usize::from(area.height).max(1), usize::from(area.width).max(1));
    let top = doc.scroll(Presentation::Preview);
    if row < top {
        doc.set_scroll(Presentation::Preview, row);
    } else if row >= top + height {
        doc.set_scroll(Presentation::Preview, row + 1 - height);
    }
    if let Some(block) = block {
        let left = doc.block_hscroll.entry(block).or_insert(0);
        *left = (*left).min(column).max((column + 1).saturating_sub(room));
    }
}

/// Draws Edit: the layout's rows, and in place of the open ones their
/// source, the cursor's line, or its cell in a table, on `line.current`
/// unless a whole block is open; matches and the selection over both.
pub(super) fn draw(
    doc: &mut Document,
    area: Rect,
    buf: &mut Cells,
    (styles, matches): (&Styles, &[Range<usize>]),
) -> Drawn {
    let wide = match doc.preview().map(|made| &made.value) {
        Some(Ok(_)) => wide(doc).into_owned(),
        Some(Err(reason)) => {
            let text = format!("Edit could not lay it out ({reason}); Ctrl+K e s shows Source.");
            Paragraph::new(Line::styled(text, muted(styles))).wrap(Wrap { trim: false }).render(area, buf);
            return Drawn::default();
        }
        None => {
            Paragraph::new(Line::styled("Laying out…", muted(styles))).render(area, buf);
            return Drawn::default();
        }
    };
    // Code edited is in its colours again once it no longer shows as source.
    let open = with_live(doc, |live| live.opened().and_then(|(_, lines)| live.region_block(lines.start))).flatten();
    doc.highlight(open, styles);
    if doc.reveal && doc.placed {
        reveal(doc, area, &wide);
    }
    doc.reveal = false;
    let height = usize::from(area.height);
    doc.block_hscroll.retain(|block, left| {
        let most = wide.get(block).map_or(0, |widest| widest.saturating_sub(usize::from(area.width)));
        *left = (*left).min(most);
        *left > 0
    });
    // Where all of the text fits, its first row is at the top. Otherwise
    // its end is at the bottom at the least, unless that would move the row
    // it was scrolled to keep.
    let total = with_live(doc, |live| live.total()).unwrap_or(0);
    let least = total.saturating_sub(height);
    let most = if least == 0 { 0 } else { least.max(doc.over).min(total - 1) };
    let top = doc.scroll(Presentation::Preview).min(most);
    doc.set_scroll(Presentation::Preview, top);
    doc.over = if top > least { top } else { 0 };
    let doc = &*doc;
    with_live(doc, |live| draw_rows(doc, live, top, (area, &wide), buf, (styles, matches))).unwrap_or_default()
}

fn draw_rows(
    doc: &Document,
    live: &Live<'_>,
    top: usize,
    (area, wide): (Rect, &BTreeMap<usize, usize>),
    buf: &mut Cells,
    (styles, matches): (&Styles, &[Range<usize>]),
) -> Drawn {
    let height = usize::from(area.height);
    let extent = Extent::new(live.total().max(top + height), height, top);
    let mut drawn = Drawn { scrolled: Scrolled::rows(area, extent), top, ..Drawn::default() };
    let (Some(rendered), Some(buffer)) = (doc.rendered(), text::current(doc, Showing::Edit)) else { return drawn };
    let highlighted = doc.source.as_ref().and_then(|made| made.value.as_ref().ok()).map_or(&[][..], Vec::as_slice);
    let selection = buffer.selection();
    let line = buffer.position(buffer.cursor()).0;
    let current = live.opened().filter(|(opened, _)| *opened != Opened::Block).map(|_| line);
    // The matches on the source lines the view shows.
    let last = (top + height).min(live.total()).saturating_sub(1);
    let (from, to) = (live.lines_of(top).start, live.lines_of(last).end);
    let first = matches.partition_point(|found| found.end <= from);
    let shown = &matches[first..matches.partition_point(|found| found.start < to).max(first)];
    let mut layer = Layer::new(doc, rendered, styles, wide, area);
    for (row, y) in (top..live.total()).zip(area.y..area.bottom()) {
        let left = match live.row(row) {
            Some(Row::Open(part)) => {
                if current == Some(part.line) {
                    buf.set_style(Rect { y, height: 1, ..area }, styles.of(Role::LineCurrent));
                }
                draw_line(shift(&live.source_line(part, highlighted, styles), 0), area.x, y, area.width, buf);
                0
            }
            Some(Row::Layout(shown)) => match live.line_shown(shown) {
                Some(line) if !line.cells.is_empty() => {
                    let left = line.block.map_or(0, |block| layer.left(block));
                    let open = live.open_cell(row);
                    if let Some(cells) = open {
                        paint(buf, area, y, cells, left, styles.of(Role::LineCurrent));
                    }
                    let shown = open.and_then(|_| live.cell_source(&line, highlighted, styles));
                    draw_line(shift(&shown.unwrap_or_else(|| layer.content(&line)), left), area.x, y, area.width, buf);
                    left
                }
                _ => layer.row(shown, y, signed(row) - signed(top), buf),
            },
            None => 0,
        };
        drawn.lefts.push(left);
        for found in shown {
            if let Some(cells) = live.cells(row, found) {
                paint(buf, area, y, cells, left, styles.of(Role::SearchMatch));
            }
        }
        if let Some(range) = &selection
            && let Some(cells) = live.cells(row, range).or_else(|| live.gap_in(row, range).then_some((0, 1)))
        {
            paint(buf, area, y, cells, left, styles.of(Role::Selection));
        }
    }
    drawn.scrolled.sideways = layer.sideways;
    if doc.placed {
        let (row, column) = live.place(buffer.cursor());
        drawn.cursor = row.checked_sub(top).filter(|row| *row < height).and_then(|row| {
            let column = column.checked_sub(drawn.lefts[row])?;
            // After a blank at the end of a full row.
            let column = if matches!(live.row(top + row), Some(Row::Open(_))) {
                column.min(usize::from(area.width).saturating_sub(1))
            } else {
                Some(column).filter(|column| *column < usize::from(area.width))?
            };
            Some((area.x + u16::try_from(column).ok()?, area.y + u16::try_from(row).ok()?))
        });
    }
    drawn
}
