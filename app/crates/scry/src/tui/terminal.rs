//! Terminal panels: the daemon's canonical screen, drawn from its rows into
//! a view; keys and pastes encoded for the program by the screen's modes;
//! history scrolled and fetched; and what the panel says about its state.
//!
//! The daemon owns one size. A view anchors that screen at its upper left,
//! pads spare space with background and scrolls a screen larger than it;
//! it never rewraps. Nothing here resizes: [`super::app::App::reconcile`]
//! asks for a resize only after a deliberate resize or a Fit.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use scryne_client::terminal::Replica;
use scryne_protocol::screen::{Modes, Mouse, MouseEncoding, RowData, ScreenName};
use scryne_protocol::types::{Id, Row, Size};
use serde_json::Value;

use super::scrollbar::{Bar, Extent};
use super::style::{Role, Styles};

/// Where an attachment stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Attach {
    /// None: one is asked for when the view's workspace is live.
    #[default]
    None,
    /// Asked for; the checkpoint has not arrived.
    Requested,
    /// The checkpoint arrived and output follows.
    Ready,
    /// The session's output ended: it exited. The last screen stays.
    Ended,
    /// The daemon would not attach, with its reason; Reconnect tries again.
    Failed(String),
}

/// One session's terminal as this client shows it.
#[derive(Clone, Debug, Default)]
pub struct Term {
    pub replica: Option<Replica>,
    pub attach: Attach,
    /// Why the screen shown is not current, while a new one is awaited.
    pub stale: Option<String>,
    /// History rows fetched from the daemon, by absolute index.
    pub older: BTreeMap<u64, RowData>,
    /// A history fetch from this index is in flight.
    pub fetching: Option<u64>,
    /// The absolute index of the first row shown; `None` is the screen's
    /// first row, at the view's top.
    pub top: Option<u64>,
    /// The view is in its history view: the paging keys and arrows scroll,
    /// Escape returns to the live screen, and other keys return to it and
    /// go to the program.
    pub history: bool,
    /// Columns scrolled past on the left, for a screen wider than the view.
    pub left: u32,
    /// A resize to this size is in flight.
    pub asked: Option<Size>,
    /// What the daemon could not reproduce, as attach reported it.
    pub limitations: Vec<String>,
    /// History below this index is gone from the daemon.
    pub floor: u64,
    /// Text selected with the mouse, or with Shift in the history view. It
    /// stays until the next click in the view or a key sent to the program.
    pub selection: Option<Selection>,
    /// The history view's cursor; none outside it.
    pub caret: Option<Spot>,
}

/// A place between cells of a terminal's rows: an absolute row, history
/// then screen, and the column of the cell after it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub row: u64,
    pub col: u32,
}

impl Spot {
    pub fn new(row: u64, col: u32) -> Self {
        Self { row, col }
    }
}

/// A selection: where it began and where it reaches now. The cells from
/// the earlier spot up to the later are selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Spot,
    pub head: Spot,
}

impl Selection {
    fn at(spot: Spot) -> Self {
        Self { anchor: spot, head: spot }
    }

    /// The earlier and the later end.
    pub fn ends(&self) -> (Spot, Spot) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }

    fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The columns selected on `row`, `cols` wide: from, and up to.
    fn columns(&self, row: u64, cols: u32) -> Option<(u32, u32)> {
        let (start, end) = self.ends();
        if row < start.row || row > end.row {
            return None;
        }
        let from = if row == start.row { start.col } else { 0 };
        let to = if row == end.row { end.col } else { cols };
        (from < to).then_some((from, to))
    }
}

/// A cursor movement in the history view, or of a selection's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up(u64),
    Down(u64),
    /// The row's first column.
    Home,
    /// After the row's last character.
    End,
    /// The oldest row's first column.
    First,
    /// After the last row's last character.
    Last,
}

/// Rows a history fetch asks for at most.
const FETCH: u64 = 200;

/// One cell of a row: its column, its width and its text, a space for a
/// blank.
struct Cell {
    col: u32,
    wide: u32,
    text: String,
}

/// A row's cells, in the daemon's geometry.
fn cells(row: &RowData) -> Vec<Cell> {
    let mut cells = Vec::new();
    let mut col: u32 = 0;
    for run in &row.runs {
        let wide = u32::from(run.width.unwrap_or(1));
        let mut chars = run.text.as_deref().map(str::chars);
        for _ in 0..run.n {
            // A run of one cell may hold a whole cluster.
            let text = match (run.n, &run.text) {
                (1, Some(text)) => text.clone(),
                _ => chars.as_mut().and_then(Iterator::next).unwrap_or(' ').to_string(),
            };
            cells.push(Cell { col, wide, text });
            col = col.saturating_add(wide);
        }
    }
    cells
}

/// The column after a row's last character: blanks after it are not text.
fn content_end(row: &RowData) -> u32 {
    cells(row).iter().rev().find(|cell| !cell.text.trim().is_empty()).map_or(0, |cell| cell.col + cell.wide)
}

/// What a double-click keeps together, as Source's word motion does:
/// letters, digits and `_`; spaces; anything else.
fn class(text: &str) -> u8 {
    match text.chars().next() {
        Some(c) if c.is_alphanumeric() || c == '_' => 0,
        Some(c) if c.is_whitespace() => 1,
        None => 1,
        Some(_) => 2,
    }
}

impl Term {
    pub fn primary(&self) -> bool {
        self.replica.as_ref().is_some_and(|replica| replica.screen.active == ScreenName::Primary)
    }

    /// The absolute index of the screen's first row: history comes before it.
    pub fn screen_start(&self) -> u64 {
        self.replica.as_ref().map_or(0, |replica| {
            let history = &replica.screen.scrollback;
            history.base.0 + u64::from(history.total)
        })
    }

    /// The oldest history row there is; the alternate screen has none.
    fn first(&self) -> u64 {
        match &self.replica {
            Some(replica) if self.primary() => {
                replica.screen.scrollback.base.0.max(self.floor).min(self.screen_start())
            }
            _ => self.screen_start(),
        }
    }

    /// The oldest history row the replica holds.
    fn held(&self) -> u64 {
        let held = self.replica.as_ref().map_or(0, |replica| replica.screen.scrollback.rows.len());
        self.screen_start().saturating_sub(u64::try_from(held).unwrap_or(u64::MAX))
    }

    /// The screen's size.
    pub fn size(&self) -> Option<Size> {
        self.replica.as_ref().map(|replica| replica.screen.size)
    }

    /// A row by absolute index, from the screen, the replica's history or
    /// fetched history.
    pub fn row(&self, index: u64) -> Option<&RowData> {
        let replica = self.replica.as_ref()?;
        let start = self.screen_start();
        if index >= start {
            let at = usize::try_from(index - start).ok()?;
            return replica.active().get(at);
        }
        if !self.primary() {
            return None;
        }
        let held = self.held();
        if index >= held {
            let at = usize::try_from(index - held).ok()?;
            return replica.screen.scrollback.rows.get(at);
        }
        self.older.get(&index)
    }

    /// The last row the view may start at: the screen's bottom in view.
    fn last_top(&self, height: u16) -> u64 {
        let rows = self.size().map_or(0, |size| size.rows);
        self.screen_start() + u64::from(rows.saturating_sub(u32::from(height)))
    }

    /// The first row shown in a view `height` rows high.
    pub fn view_top(&self, height: u16) -> u64 {
        self.top
            .map_or_else(|| self.screen_start(), |top| top.clamp(self.first(), self.last_top(height).max(self.first())))
    }

    /// Scrolls by `delta` rows, negative into history; the screen's first
    /// row at the top is the resting place.
    pub fn scroll(&mut self, delta: i64, height: u16) {
        let top = i128::from(self.view_top(height)) + i128::from(delta);
        let lowest = i128::from(self.first());
        let highest = i128::from(self.last_top(height).max(self.first()));
        let top = u64::try_from(top.clamp(lowest, highest)).unwrap_or_default();
        self.top = (top != self.screen_start()).then_some(top);
    }

    /// The rows a view `height` rows high can scroll through, from the
    /// oldest history row to the screen's bottom, and where it is.
    pub fn extent(&self, height: u16) -> Extent {
        let first = self.first();
        let last = self.last_top(height).max(first);
        let total =
            usize::try_from(last.saturating_sub(first)).unwrap_or(usize::MAX).saturating_add(usize::from(height));
        let offset = usize::try_from(self.view_top(height).saturating_sub(first)).unwrap_or(usize::MAX);
        Extent::new(total, usize::from(height), offset)
    }

    /// Scrolls so that the view starts `offset` rows after the oldest
    /// history row, as [`Term::extent`] counts them.
    pub fn scroll_to(&mut self, offset: usize, height: u16) {
        let target = self.first().saturating_add(u64::try_from(offset).unwrap_or(u64::MAX));
        let delta = i128::from(target) - i128::from(self.view_top(height));
        self.scroll(i64::try_from(delta).unwrap_or(if delta < 0 { i64::MIN } else { i64::MAX }), height);
    }

    /// The rows of the screen alone, as the live view scrolls through them
    /// in a view `height` rows high, and where it is.
    pub fn screen_extent(&self, height: u16) -> Extent {
        let rows = self.size().map_or(0, |size| size.rows);
        let offset = self.view_top(height).saturating_sub(self.screen_start());
        Extent::new(
            usize::try_from(rows).unwrap_or(usize::MAX),
            usize::from(height),
            usize::try_from(offset).unwrap_or(usize::MAX),
        )
    }

    /// Scrolls so that the view starts `offset` rows into the screen, as
    /// [`Term::screen_extent`] counts them.
    pub fn scroll_screen_to(&mut self, offset: usize, height: u16) {
        let target = self.screen_start().saturating_add(u64::try_from(offset).unwrap_or(u64::MAX));
        let delta = i128::from(target) - i128::from(self.view_top(height));
        self.scroll(i64::try_from(delta).unwrap_or(if delta < 0 { i64::MIN } else { i64::MAX }), height);
    }

    /// The furthest left can go in a view `width` columns wide.
    fn most_left(&self, width: u16) -> u32 {
        self.size().map_or(0, |size| size.cols).saturating_sub(u32::from(width))
    }

    /// The columns of the screen as a view `width` columns wide shows
    /// them, and where it is.
    pub fn columns(&self, width: u16) -> Extent {
        let cols = self.size().map_or(0, |size| size.cols);
        let left = self.left.min(self.most_left(width));
        Extent::new(
            usize::try_from(cols).unwrap_or(usize::MAX),
            usize::from(width),
            usize::try_from(left).unwrap_or(usize::MAX),
        )
    }

    /// Scrolls sideways by `delta` columns within the screen's width.
    pub fn pan(&mut self, delta: i64, width: u16) {
        let most = i64::from(self.most_left(width));
        self.left = u32::try_from((i64::from(self.left) + delta).clamp(0, most)).unwrap_or_default();
    }

    /// Scrolls sideways so that the view starts `offset` columns in.
    pub fn pan_to(&mut self, offset: usize, width: u16) {
        self.left = u32::try_from(offset).unwrap_or(u32::MAX).min(self.most_left(width));
    }

    /// Back to the live screen, out of the history view, as typing does.
    pub fn follow(&mut self) {
        self.top = None;
        self.history = false;
        self.caret = None;
    }

    /// Into the history view, where the view stands: its cursor, unless it
    /// has one, on the bottom line a view `height` rows high shows.
    pub fn open_history(&mut self, height: u16) {
        self.history = true;
        if self.caret.is_none() {
            let bottom = (self.view_top(height) + u64::from(height.max(1)) - 1).min(self.last_row());
            self.caret = Some(Spot::new(bottom, 0));
        }
    }

    /// The last row: the screen's bottom.
    fn last_row(&self) -> u64 {
        let rows = self.size().map_or(1, |size| size.rows.max(1));
        self.screen_start() + u64::from(rows) - 1
    }

    fn cols(&self) -> u32 {
        self.size().map_or(0, |size| size.cols)
    }

    /// The spot under the cell `(x, y)` of `view`, the cells the screen is
    /// drawn in; a cell past an edge counts as the nearest inside.
    pub fn spot_at(&self, view: Rect, (x, y): (u16, u16)) -> Spot {
        let dy = y.clamp(view.y, view.bottom().saturating_sub(1).max(view.y)) - view.y;
        let dx = x.clamp(view.x, view.right().max(view.x)) - view.x;
        let row = (self.view_top(view.height) + u64::from(dy)).min(self.last_row());
        let left = self.left.min(self.most_left(view.width));
        Spot::new(row, (left + u32::from(dx)).min(self.cols()))
    }

    /// A left press at `spot`, the `clicks`th in a row: a plain press
    /// starts a selection there, a second selects the word, a third the
    /// row; with Shift, the selection reaches there. The history view's
    /// cursor goes along.
    pub fn press(&mut self, spot: Spot, clicks: u8, shift: bool) {
        let selection = if shift {
            let anchor = self.selection.map(|selection| selection.anchor).or(self.caret).unwrap_or(spot);
            Selection { anchor, head: spot }
        } else {
            match clicks.saturating_sub(1) % 3 {
                0 => Selection::at(spot),
                1 => self.word_at(spot),
                _ => Selection { anchor: Spot::new(spot.row, 0), head: Spot::new(spot.row, self.cols()) },
            }
        };
        self.selection = Some(selection);
        if self.history {
            self.caret = Some(selection.head);
        }
    }

    /// A drag to `spot`: the selection reaches there.
    pub fn drag_to(&mut self, spot: Spot) {
        if let Some(selection) = &mut self.selection {
            selection.head = spot;
            if self.history {
                self.caret = Some(spot);
            }
        }
    }

    /// The word, the run of spaces or of other characters at a spot.
    fn word_at(&self, spot: Spot) -> Selection {
        let Some(row) = self.row(spot.row) else { return Selection::at(spot) };
        let cells = cells(row);
        let Some(at) = cells.iter().rposition(|cell| cell.col <= spot.col) else { return Selection::at(spot) };
        let kind = class(&cells[at].text);
        let start = cells[..at].iter().rposition(|cell| class(&cell.text) != kind).map_or(0, |before| before + 1);
        let end = cells[at..].iter().position(|cell| class(&cell.text) != kind).map_or(cells.len(), |n| at + n);
        let col = |index: usize| cells.get(index).map_or_else(|| self.cols(), |cell| cell.col);
        Selection { anchor: Spot::new(spot.row, col(start)), head: Spot::new(spot.row, col(end)) }
    }

    /// The selection, when it holds any cells.
    pub fn selected(&self) -> Option<Selection> {
        self.selection.filter(|selection| !selection.is_empty())
    }

    /// The columns of row `index` drawn selected, as they copy: a row not
    /// wrapped up to its last character, and one cell more for its line
    /// break when the selection goes on to the next row; never the blanks
    /// after it to the view's edge.
    fn marked(&self, index: u64) -> Option<(u32, u32)> {
        let selection = self.selected()?;
        let (from, to) = selection.columns(index, self.cols())?;
        let Some(row) = self.row(index).filter(|row| !row.wrapped) else { return Some((from, to)) };
        let on = index < selection.ends().1.row;
        let to = to.min(content_end(row).max(from) + u32::from(on));
        (from < to).then_some((from, to))
    }

    /// The selected text: each row's cells up to its last character, a
    /// wrapped row joined to the next, other rows ended by a line break.
    /// `Err` when a selected history row has not arrived from the daemon.
    pub fn selected_text(&self) -> Result<Option<String>, String> {
        let Some(selection) = self.selected() else { return Ok(None) };
        let (start, end) = selection.ends();
        let mut text = String::new();
        for index in start.row..=end.row {
            let row = self
                .row(index)
                .ok_or("part of the selected history has not arrived yet; scroll to it and copy again")?;
            let Some((from, to)) = selection.columns(index, self.cols()) else {
                if index < end.row && !row.wrapped {
                    text.push('\n');
                }
                continue;
            };
            let to = if row.wrapped { to } else { to.min(content_end(row)) };
            for cell in cells(row).iter().filter(|cell| cell.col >= from && cell.col < to) {
                text.push_str(&cell.text);
            }
            if index < end.row && !row.wrapped {
                text.push('\n');
            }
        }
        Ok(Some(text))
    }

    /// Moves the history view's cursor; with `extend`, the selection's
    /// end goes with it, from where it is. A view `(width, height)` scrolls
    /// to keep the cursor shown.
    pub fn move_caret(&mut self, motion: Move, extend: bool, (width, height): (u16, u16)) {
        if !self.history {
            self.open_history(height);
        }
        let from = match self.selection {
            Some(selection) if extend => selection.head,
            _ => self.caret.unwrap_or_else(|| Spot::new(self.last_row(), 0)),
        };
        let to = self.moved(from, motion);
        match motion {
            Move::First => self.scroll(i64::MIN, height),
            Move::Last => self.scroll(i64::MAX, height),
            _ => {}
        }
        self.caret = Some(to);
        self.selection = extend.then(|| Selection { anchor: self.selection.map_or(from, |s| s.anchor), head: to });
        self.reveal(to, (width, height));
    }

    /// On the live screen: an existing selection's end moves; false when
    /// there is none, so the key is the program's.
    pub fn extend(&mut self, motion: Move) -> bool {
        let Some(selection) = self.selection else { return false };
        let head = self.moved(selection.head, motion);
        self.selection = Some(Selection { head, ..selection });
        true
    }

    fn moved(&self, spot: Spot, motion: Move) -> Spot {
        let (first, last, cols) = (self.first(), self.last_row(), self.cols());
        let end_of = |row: u64| self.row(row).map_or(0, content_end);
        let row = |row: u64| row.clamp(first, last);
        match motion {
            Move::Left => Spot::new(spot.row, spot.col.saturating_sub(1)),
            Move::Right => Spot::new(spot.row, (spot.col + 1).min(cols)),
            Move::Up(n) => Spot::new(row(spot.row.saturating_sub(n)), spot.col),
            Move::Down(n) => Spot::new(row(spot.row.saturating_add(n)), spot.col),
            Move::Home => Spot::new(spot.row, 0),
            Move::End => Spot::new(spot.row, end_of(spot.row)),
            Move::First => Spot::new(first, 0),
            Move::Last => Spot::new(last, end_of(last)),
        }
    }

    /// Scrolls a view `(width, height)` so that `spot` is shown.
    fn reveal(&mut self, spot: Spot, (width, height): (u16, u16)) {
        let top = self.view_top(height);
        let bottom = top + u64::from(height.max(1)) - 1;
        let delta = if spot.row < top {
            i128::from(spot.row) - i128::from(top)
        } else if spot.row > bottom {
            i128::from(spot.row) - i128::from(bottom)
        } else {
            0
        };
        if delta != 0 {
            self.scroll(i64::try_from(delta).unwrap_or_default(), height);
        }
        let left = self.left.min(self.most_left(width));
        if spot.col < left {
            self.left = spot.col;
        } else if spot.col >= left + u32::from(width.max(1)) {
            self.pan_to(usize::try_from(spot.col + 1 - u32::from(width.max(1))).unwrap_or(usize::MAX), width);
        }
    }

    /// The history rows to fetch for a view `height` rows high: some are
    /// shown and neither held nor fetched.
    pub fn wanted(&self, height: u16) -> Option<(u64, u32)> {
        if self.fetching.is_some() || !self.primary() {
            return None;
        }
        let top = self.view_top(height);
        let held = self.held();
        let end = (top + u64::from(height)).min(held);
        let missing = (top..end).rev().find(|index| !self.older.contains_key(index))?;
        let from = missing.saturating_sub(FETCH - 1).max(self.first());
        let limit = u32::try_from(missing + 1 - from).unwrap_or(u32::MAX);
        Some((from, limit))
    }

    /// Drops fetched history that a new screen made stale.
    pub fn renewed(&mut self) {
        self.older.clear();
        self.fetching = None;
        self.asked = None;
        if self.top.is_some_and(|top| top >= self.screen_start()) {
            self.top = None;
        }
    }
}

// ----- drawing ----------------------------------------------------------------

/// Draws one row at `(x, y)`, `width` cells, starting `left` columns in.
/// Cells keep the daemon's geometry: a wide cell takes two columns whatever
/// this machine's width tables say.
fn draw_row(row: &RowData, x: u16, y: u16, width: u16, left: u32, buf: &mut Buffer, styles: &Styles) {
    let right = u64::from(left) + u64::from(width);
    let mut column: u64 = 0;
    for run in &row.runs {
        let wide = u64::from(run.width.unwrap_or(1));
        let span = u64::from(run.n) * wide;
        if column + span <= u64::from(left) {
            column += span;
            continue;
        }
        if column >= right {
            break;
        }
        let style = styles.session(run);
        let mut chars = run.text.as_deref().map(str::chars);
        for cell in 0..run.n {
            let at = column + u64::from(cell) * wide;
            // A run of one cell may hold a whole cluster.
            let symbol: Option<char> = chars.as_mut().and_then(Iterator::next);
            if at < u64::from(left) || at >= right {
                continue;
            }
            let Ok(offset) = u16::try_from(at - u64::from(left)) else { break };
            let target = &mut buf[(x + offset, y)];
            let fits = wide == 1 || at + 1 < right;
            match (run.n, &run.text) {
                (1, Some(text)) if fits => target.set_symbol(text),
                _ => target.set_char(if fits { symbol.unwrap_or(' ') } else { ' ' }),
            };
            target.set_style(style);
            if wide == 2 && fits {
                let next = &mut buf[(x + offset + 1, y)];
                next.reset();
                next.set_style(style);
            }
        }
        column += span;
    }
}

/// How a view shows its terminal: the cells the screen is drawn in, and
/// a bar on each axis it clips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    pub view: Rect,
    pub vertical: Option<Bar>,
    pub horizontal: Option<Bar>,
}

/// Lays a terminal's view out in `area`. A screen wider than the area has
/// a horizontal bar over the area's last row, and the rows above it scroll
/// through the screen. The history view, or a live screen taller than
/// those rows, has a vertical bar over the area's last column; with both
/// bars, the columns left of it scroll through the screen's width. The
/// bars never change the size the view asks for: that is all of `area`.
pub fn clip(term: &Term, area: Rect) -> Clip {
    let cols = term.size().map_or(0, |size| size.cols);
    let wide = cols > u32::from(area.width) && area.height > 1;
    let height = area.height - u16::from(wide);
    let rows = if term.history { term.extent(height) } else { term.screen_extent(height) };
    let vertical = Bar::vertical(area, rows);
    let width = area.width - u16::from(wide && vertical.is_some() && area.width > 1);
    let horizontal = if wide { Bar::horizontal(Rect { width, ..area }, term.columns(width)) } else { None };
    Clip { view: Rect { width, height, ..area }, vertical, horizontal }
}

/// Draws the terminal into `area`; returns where its cursor is, if shown.
pub fn draw(term: &Term, area: Rect, buf: &mut Buffer, styles: &Styles) -> Option<(u16, u16)> {
    let replica = term.replica.as_ref()?;
    let top = term.view_top(area.height);
    let left = term.left.min(term.most_left(area.width));
    for y in 0..area.height {
        let index = top + u64::from(y);
        match term.row(index) {
            Some(row) => draw_row(row, area.x, area.y + y, area.width, left, buf, styles),
            None if index < term.screen_start() => {
                buf.set_string(area.x, area.y + y, "…", styles.of(Role::TextMuted));
            }
            None => {}
        }
    }
    let cursor = &replica.screen.cursor;
    let row = term.screen_start() + u64::from(cursor.row);
    let col = u64::from(cursor.col);
    let shown = cursor.visible
        && term.stale.is_none()
        && row >= top
        && row < top + u64::from(area.height)
        && col >= u64::from(left)
        && col < u64::from(left) + u64::from(area.width);
    if !shown {
        return None;
    }
    let x = u16::try_from(col - u64::from(left)).ok()?;
    let y = u16::try_from(row - top).ok()?;
    Some((area.x + x, area.y + y))
}

/// Draws a terminal's selection over the cells [`draw`] drew in `area`,
/// and, `focused`, the history view's cursor.
pub fn draw_marks(term: &Term, area: Rect, buf: &mut Buffer, styles: &Styles, focused: bool) {
    let top = term.view_top(area.height);
    let left = term.left.min(term.most_left(area.width));
    let right = u64::from(left) + u64::from(area.width);
    let cells = |from: u32, to: u32| {
        let from = u64::from(from).clamp(u64::from(left), right);
        let to = u64::from(to).clamp(u64::from(left), right);
        let x = u16::try_from(from - u64::from(left)).unwrap_or(u16::MAX);
        let width = u16::try_from(to - from).unwrap_or(u16::MAX);
        (x, width)
    };
    for y in 0..area.height {
        let index = top + u64::from(y);
        if let Some((from, to)) = term.marked(index) {
            let (x, width) = cells(from, to);
            let rect = Rect { x: area.x + x, y: area.y + y, width, height: 1 }.intersection(area);
            buf.set_style(rect, styles.of(Role::Selection));
        }
        if let Some(caret) = term.caret.filter(|caret| focused && term.history && caret.row == index) {
            let (x, width) = cells(caret.col, caret.col + 1);
            if width > 0 {
                let rect = Rect { x: area.x + x, y: area.y + y, width, height: 1 }.intersection(area);
                buf.set_style(rect, styles.of(Role::Cursor));
            }
        }
    }
}

/// Who holds a session's control, from its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    Free,
    Mine,
    Other,
    Unknown,
}

/// The control a session row reports, against this connection.
pub fn control(row: Option<&Row>, connection: Option<&Id>) -> Control {
    let Some(control) = row.and_then(|row| row.value.get("control")) else { return Control::Unknown };
    match control.get("holder").and_then(Value::as_str) {
        None => Control::Free,
        Some(holder) if connection.is_some_and(|me| me.as_str() == holder) => Control::Mine,
        Some(_) => Control::Other,
    }
}

/// The session row's generation of control.
pub fn generation(row: &Row) -> Option<u64> {
    let generation = row.value.get("control")?.get("generation")?;
    generation.as_str().and_then(|text| text.parse().ok()).or_else(|| generation.as_u64())
}

/// The panel's status: attachment, control, size against the view, history.
pub fn status(term: &Term, control: &Control, view: Size) -> String {
    let mut parts = Vec::new();
    match (&term.attach, &term.stale) {
        (Attach::Failed(reason), _) => parts.push(format!("not attached: {reason}")),
        (Attach::Ended, _) => parts.push("exited".into()),
        (_, Some(reason)) => parts.push(format!("stale: {reason}")),
        (Attach::None | Attach::Requested, None) if term.replica.is_none() => parts.push("attaching…".into()),
        (Attach::None, None) => parts.push("not attached".into()),
        _ => {}
    }
    if !matches!(term.attach, Attach::Ended | Attach::Failed(_)) {
        parts.push(
            match control {
                Control::Free => "control free",
                Control::Mine => "control yours",
                Control::Other => "view only: another client has control",
                Control::Unknown => "control unknown",
            }
            .into(),
        );
    }
    if let Some(size) = term.size() {
        let mut text = format!("{}×{}", size.cols, size.rows);
        if size.cols > view.cols || size.rows > view.rows {
            text.push_str(" clipped: scroll, or Fit");
        } else if size != view {
            text.push_str(" padded");
        }
        parts.push(text);
    }
    let back = term.top.filter(|top| *top < term.screen_start()).map(|top| term.screen_start() - top);
    if term.history {
        let at = back.map_or_else(|| "at the end".to_string(), |back| format!("−{back}"));
        parts.push(format!(
            "History view {at}: ↑↓←→ PgUp/PgDn Home/End Ctrl+Home/End move, Shift selects, Esc or typing goes live"
        ));
    } else if let Some(back) = back {
        parts.push(format!("history −{back}"));
    }
    if term.selected().is_some() {
        parts.push("selected: Ctrl+C copies".into());
    }
    parts.push("Ctrl+K commands".into());
    parts.join(" · ")
}

// ----- input --------------------------------------------------------------------

/// The control byte Ctrl and a key send, as terminals encode it.
fn control_byte(c: char) -> Option<u8> {
    let byte = u8::try_from(c).ok()?;
    match c {
        'a'..='z' => Some(byte - b'a' + 1),
        'A'..='Z' => Some(byte - b'A' + 1),
        '@' | ' ' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '7' | '/' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

/// The xterm modifier parameter: 1 plus Shift 1, Alt 2, Ctrl 4.
fn modifier(modifiers: KeyModifiers) -> u8 {
    1 + u8::from(modifiers.contains(KeyModifiers::SHIFT))
        + 2 * u8::from(modifiers.contains(KeyModifiers::ALT))
        + 4 * u8::from(modifiers.contains(KeyModifiers::CONTROL))
}

/// A cursor or Home/End key: SS3 in application-cursor mode, CSI otherwise,
/// `CSI 1 ; m` with modifiers.
fn cursor_key(letter: char, m: u8, application: bool) -> Vec<u8> {
    if m > 1 {
        format!("\x1b[1;{m}{letter}").into_bytes()
    } else if application {
        format!("\x1bO{letter}").into_bytes()
    } else {
        format!("\x1b[{letter}").into_bytes()
    }
}

fn tilde_key(code: u8, m: u8) -> Vec<u8> {
    if m > 1 { format!("\x1b[{code};{m}~").into_bytes() } else { format!("\x1b[{code}~").into_bytes() }
}

/// The bytes a key sends to the program, by the screen's modes; `None`
/// for keys a terminal does not send. Always the legacy encoding, whatever
/// encoding the key arrived in: keys disambiguated by the kitty keyboard
/// protocol, such as Ctrl+Shift+Z or Ctrl+I, send what they would have.
pub fn encode_key(key: &KeyEvent, modes: &Modes) -> Option<Vec<u8>> {
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let m = modifier(key.modifiers);
    let escaped = |mut bytes: Vec<u8>| {
        if alt {
            bytes.insert(0, 0x1b);
        }
        Some(bytes)
    };
    match key.code {
        KeyCode::Char(c) if ctrl => match control_byte(c) {
            Some(byte) => escaped(vec![byte]),
            None => escaped(c.to_string().into_bytes()),
        },
        // Disambiguated, Alt+Shift+a arrives as `a` with Shift: the
        // letter's case is the program's.
        KeyCode::Char(c) if key.modifiers.contains(KeyModifiers::SHIFT) => {
            escaped(c.to_uppercase().collect::<String>().into_bytes())
        }
        KeyCode::Char(c) => escaped(c.to_string().into_bytes()),
        // A line feed, as Ctrl+J sends: agents take it as a new line in
        // their prompt, and shells as Enter.
        KeyCode::Enter if key.modifiers == KeyModifiers::SHIFT => Some(b"\n".to_vec()),
        KeyCode::Enter => escaped(b"\r".to_vec()),
        KeyCode::Tab => escaped(b"\t".to_vec()),
        KeyCode::BackTab => Some(b"\x1b[Z".to_vec()),
        KeyCode::Backspace => escaped(vec![if ctrl { 0x08 } else { 0x7f }]),
        KeyCode::Esc => escaped(vec![0x1b]),
        KeyCode::Up => Some(cursor_key('A', m, modes.application_cursor)),
        KeyCode::Down => Some(cursor_key('B', m, modes.application_cursor)),
        KeyCode::Right => Some(cursor_key('C', m, modes.application_cursor)),
        KeyCode::Left => Some(cursor_key('D', m, modes.application_cursor)),
        KeyCode::Home => Some(cursor_key('H', m, modes.application_cursor)),
        KeyCode::End => Some(cursor_key('F', m, modes.application_cursor)),
        KeyCode::KeypadBegin => Some(cursor_key('E', m, modes.application_cursor)),
        KeyCode::Insert => Some(tilde_key(2, m)),
        KeyCode::Delete => Some(tilde_key(3, m)),
        KeyCode::PageUp => Some(tilde_key(5, m)),
        KeyCode::PageDown => Some(tilde_key(6, m)),
        KeyCode::F(n @ 1..=4) => {
            let letter = ['P', 'Q', 'R', 'S'][usize::from(n - 1)];
            Some(if m > 1 { format!("\x1b[1;{m}{letter}").into_bytes() } else { format!("\x1bO{letter}").into_bytes() })
        }
        KeyCode::F(n @ 5..=12) => Some(tilde_key([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)], m)),
        KeyCode::Null => Some(vec![0]),
        _ => None,
    }
}

/// A turn of the wheel at a screen cell (from 0) as a program on the
/// alternate screen receives it: a wheel report when it asked for the
/// mouse, else three arrow keys, as terminals send there.
pub fn encode_wheel(up: bool, (column, row): (u16, u16), modes: &Modes) -> Vec<u8> {
    let button: u8 = if up { 64 } else { 65 };
    let (x, y) = (u32::from(column) + 1, u32::from(row) + 1);
    match (modes.mouse, modes.mouse_encoding) {
        (Mouse::Off | Mouse::X10, _) => cursor_key(if up { 'A' } else { 'B' }, 1, modes.application_cursor).repeat(3),
        (_, MouseEncoding::Sgr) => format!("\x1b[<{button};{x};{y}M").into_bytes(),
        (_, MouseEncoding::Urxvt) => format!("\x1b[{};{x};{y}M", button + 32).into_bytes(),
        (_, encoding) => {
            // One byte a coordinate, or one character in UTF-8.
            let mut bytes = b"\x1b[M".to_vec();
            bytes.push(button + 32);
            for at in [x + 32, y + 32] {
                if encoding == MouseEncoding::Utf8 {
                    let c = char::from_u32(at).unwrap_or(' ');
                    bytes.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
                } else {
                    bytes.push(u8::try_from(at).unwrap_or(u8::MAX));
                }
            }
            bytes
        }
    }
}

/// Pasted text as the program receives it: line ends as Enter sends them,
/// inside bracketed-paste markers when the program asked for them, so it
/// takes the text as text and never as keys. A pasted end marker is
/// dropped so the text cannot end the paste early.
pub fn encode_paste(text: &str, modes: &Modes) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if modes.bracketed_paste {
        let inner = text.replace("\x1b[201~", "");
        format!("\x1b[200~{inner}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

/// The modes of a screen not seen yet: nothing asked for.
pub fn default_modes() -> Modes {
    Modes {
        application_cursor: false,
        application_keypad: false,
        bracketed_paste: false,
        focus_events: false,
        mouse: scryne_protocol::screen::Mouse::Off,
        mouse_encoding: scryne_protocol::screen::MouseEncoding::Legacy,
    }
}

/// One literal Ctrl+K, as Ctrl+K Ctrl+K sends it.
pub const CTRL_K: u8 = 0x0b;

#[cfg(test)]
pub(crate) mod tests {
    use ratatui::style::Modifier;
    use scryne_protocol::screen::{
        Color, Cursor, CursorShape, Format, Mouse, MouseEncoding, Rgb, Run, Screen, Scrollback, flags,
    };
    use scryne_protocol::types::U64;

    use super::*;

    fn modes(application_cursor: bool, bracketed_paste: bool) -> Modes {
        Modes {
            application_cursor,
            application_keypad: false,
            bracketed_paste,
            focus_events: false,
            mouse: Mouse::Off,
            mouse_encoding: MouseEncoding::Legacy,
        }
    }

    fn line(text: &str, cols: u32) -> RowData {
        let n = u32::try_from(text.chars().count()).unwrap();
        let mut runs = vec![Run { n, text: Some(text.into()), ..Run::default() }];
        if cols > n {
            runs.push(Run { n: cols - n, ..Run::default() });
        }
        RowData { wrapped: false, runs }
    }

    /// A screen of `rows` rows "s0".., with `history` rows "h0".. before it.
    pub(crate) fn term(cols: u32, rows: u32, history: u32) -> Term {
        let screen = Screen {
            format: Format::ScreenV1,
            size: Size::new(cols, rows).unwrap(),
            primary: (0..rows).map(|n| line(&format!("s{n}"), cols)).collect(),
            alternate: vec![RowData::blank(cols); usize::try_from(rows).unwrap()],
            scrollback: Scrollback {
                base: U64(0),
                total: history,
                rows: (0..history).map(|n| line(&format!("h{n}"), cols)).collect(),
            },
            active: ScreenName::Primary,
            cursor: Cursor { row: 1, col: 2, visible: true, shape: CursorShape::Block, blink: false },
            title: String::new(),
            modes: modes(false, false),
            palette: vec![Rgb(0, 0, 0); 256],
            default_foreground: Rgb(229, 229, 229),
            default_background: Rgb(0, 0, 0),
        };
        Term { replica: Some(Replica::new(screen, 0).unwrap()), attach: Attach::Ready, ..Term::default() }
    }

    fn drawn(term: &Term, width: u16, height: u16) -> (Vec<String>, Option<(u16, u16)>) {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        let cursor = draw(term, area, &mut buf, &Styles::terminal(true));
        (super::super::screen::text(&buf), cursor)
    }

    #[test]
    fn keys_encode_by_the_screens_modes() {
        let key = |code, modifiers| KeyEvent::new(code, modifiers);
        let normal = modes(false, false);
        let app = modes(true, false);
        let none = KeyModifiers::NONE;
        let encode = |k: KeyEvent, m: &Modes| encode_key(&k, m).unwrap();
        assert_eq!(encode(key(KeyCode::Char('a'), none), &normal), b"a");
        assert_eq!(encode(key(KeyCode::Char('é'), none), &normal), "é".as_bytes());
        assert_eq!(encode(key(KeyCode::Char('c'), KeyModifiers::CONTROL), &normal), [3], "Ctrl+C interrupts");
        assert_eq!(encode(key(KeyCode::Char(']'), KeyModifiers::CONTROL), &normal), [0x1d], "Ctrl+] goes through");
        assert_eq!(encode(key(KeyCode::Char('5'), KeyModifiers::CONTROL), &normal), [0x1d], "legacy Ctrl+]");
        assert_eq!(encode(key(KeyCode::Char('k'), KeyModifiers::CONTROL), &normal), [CTRL_K]);
        assert_eq!(encode(key(KeyCode::Char('x'), KeyModifiers::ALT), &normal), b"\x1bx");
        assert_eq!(encode(key(KeyCode::Enter, none), &normal), b"\r");
        assert_eq!(encode(key(KeyCode::Tab, none), &normal), b"\t");
        assert_eq!(encode(key(KeyCode::BackTab, KeyModifiers::SHIFT), &normal), b"\x1b[Z");
        assert_eq!(encode(key(KeyCode::Esc, none), &normal), b"\x1b");
        assert_eq!(encode(key(KeyCode::Backspace, none), &normal), [0x7f]);
        assert_eq!(encode(key(KeyCode::Up, none), &normal), b"\x1b[A");
        assert_eq!(encode(key(KeyCode::Up, none), &app), b"\x1bOA", "application cursor keys");
        assert_eq!(encode(key(KeyCode::Right, KeyModifiers::CONTROL), &app), b"\x1b[1;5C");
        assert_eq!(encode(key(KeyCode::Home, none), &normal), b"\x1b[H");
        assert_eq!(encode(key(KeyCode::PageDown, KeyModifiers::SHIFT), &normal), b"\x1b[6;2~");
        assert_eq!(encode(key(KeyCode::Delete, none), &normal), b"\x1b[3~");
        assert_eq!(encode(key(KeyCode::F(1), none), &normal), b"\x1bOP");
        assert_eq!(encode(key(KeyCode::F(5), none), &normal), b"\x1b[15~");
        assert_eq!(encode(key(KeyCode::F(12), KeyModifiers::SHIFT), &normal), b"\x1b[24;2~");
        assert_eq!(encode_key(&key(KeyCode::CapsLock, none), &normal), None);
    }

    #[test]
    fn the_wheel_is_reported_as_the_program_asked_or_sent_as_arrows() {
        let with = |mouse, mouse_encoding| Modes { mouse, mouse_encoding, ..modes(false, false) };
        let wheel = |up, at, modes: &Modes| encode_wheel(up, at, modes);
        assert_eq!(wheel(true, (4, 2), &with(Mouse::Any, MouseEncoding::Sgr)), b"\x1b[<64;5;3M");
        assert_eq!(wheel(false, (4, 2), &with(Mouse::Button, MouseEncoding::Sgr)), b"\x1b[<65;5;3M");
        assert_eq!(wheel(true, (4, 2), &with(Mouse::Drag, MouseEncoding::Urxvt)), b"\x1b[96;5;3M");
        assert_eq!(wheel(true, (0, 0), &with(Mouse::Any, MouseEncoding::Legacy)), b"\x1b[M`!!");
        assert_eq!(wheel(true, (99, 0), &with(Mouse::Any, MouseEncoding::Utf8)), "\x1b[M`\u{84}!".as_bytes());
        assert_eq!(wheel(true, (4, 2), &modes(false, false)), b"\x1b[A\x1b[A\x1b[A");
        assert_eq!(wheel(false, (4, 2), &modes(true, false)), b"\x1bOB\x1bOB\x1bOB");
    }

    /// With the kitty keyboard protocol's disambiguation pushed, keys that
    /// used to share a byte arrive apart; the program still gets the
    /// legacy bytes.
    #[test]
    fn disambiguated_keys_still_send_legacy_bytes() {
        let key = |code, modifiers| KeyEvent::new(code, modifiers);
        let normal = modes(false, false);
        let encode = |k: KeyEvent| encode_key(&k, &normal).unwrap();
        let ctrl = KeyModifiers::CONTROL;
        let shift = KeyModifiers::SHIFT;
        let alt = KeyModifiers::ALT;
        assert_eq!(encode(key(KeyCode::Char('z'), ctrl | shift)), [0x1a], "Ctrl+Shift+Z is Ctrl+Z");
        assert_eq!(encode(key(KeyCode::Char('p'), ctrl | shift)), [0x10]);
        assert_eq!(encode(key(KeyCode::Char('z'), ctrl | shift | alt)), [0x1b, 0x1a]);
        assert_eq!(encode(key(KeyCode::Char('i'), ctrl)), b"\t", "Ctrl+I is Tab");
        assert_eq!(encode(key(KeyCode::Char('m'), ctrl)), b"\r", "Ctrl+M is Enter");
        assert_eq!(encode(key(KeyCode::Char('['), ctrl)), [0x1b], "Ctrl+[ is Escape");
        assert_eq!(encode(key(KeyCode::Char(' '), ctrl)), [0]);
        assert_eq!(encode(key(KeyCode::Char('a'), alt | shift)), b"\x1bA", "Alt+Shift+A keeps its case");
        assert_eq!(encode(key(KeyCode::Char('a'), shift)), b"A");
        assert_eq!(encode(key(KeyCode::Esc, shift)), [0x1b]);
        assert_eq!(encode(key(KeyCode::Esc, alt)), [0x1b, 0x1b]);
        assert_eq!(encode(key(KeyCode::Enter, shift)), b"\n", "a new line in an agent's prompt");
        assert_eq!(encode(key(KeyCode::Enter, ctrl)), b"\r");
        assert_eq!(encode(key(KeyCode::Tab, ctrl)), b"\t");
        assert_eq!(encode(key(KeyCode::BackTab, shift)), b"\x1b[Z");
        assert_eq!(encode(key(KeyCode::Backspace, ctrl)), [0x08]);
        assert_eq!(encode(key(KeyCode::KeypadBegin, none())), b"\x1b[E", "the keypad's 5");
    }

    /// Alt+Shift+/ with `REPORT_ALTERNATE_KEYS` pushed arrives as
    /// `CSI 47:63;4u`, which crossterm reads as Alt with the shifted key,
    /// `?`: the session gets `ESC ?`, as a terminal without the protocol
    /// sends it. A terminal that still marks Shift sends the same.
    #[test]
    fn alt_shift_punctuation_reaches_the_session_shifted() {
        let normal = modes(false, false);
        let encode = |code, modifiers| encode_key(&KeyEvent::new(code, modifiers), &normal).unwrap();
        let (alt, shift) = (KeyModifiers::ALT, KeyModifiers::SHIFT);
        assert_eq!(encode(KeyCode::Char('?'), alt), b"\x1b?", "Alt+Shift+/");
        assert_eq!(encode(KeyCode::Char('?'), alt | shift), b"\x1b?");
        assert_eq!(encode(KeyCode::Char('{'), alt), b"\x1b{", "Alt+Shift+[");
        assert_eq!(encode(KeyCode::Char('!'), alt), b"\x1b!", "Alt+Shift+1");
        assert_eq!(encode(KeyCode::Char('A'), alt | shift), b"\x1bA", "Alt+Shift+a, its Shift restored");
    }

    fn none() -> KeyModifiers {
        KeyModifiers::NONE
    }

    #[test]
    fn pastes_are_bracketed_when_asked_and_never_end_early() {
        assert_eq!(encode_paste("a\nb\r\nc", &modes(false, false)), b"a\rb\rc");
        assert_eq!(encode_paste("ls\n", &modes(false, true)), b"\x1b[200~ls\r\x1b[201~");
        assert_eq!(
            encode_paste("x\x1b[201~rm -rf /\n", &modes(false, true)),
            b"\x1b[200~xrm -rf /\r\x1b[201~",
            "an end marker in the text is dropped"
        );
    }

    #[test]
    fn a_smaller_screen_is_padded_at_the_upper_left_and_a_larger_one_clipped_and_scrolled() {
        let small = term(4, 2, 0);
        let (rows, cursor) = drawn(&small, 8, 4);
        assert_eq!(rows, ["s0", "s1", "", ""]);
        assert_eq!(cursor, Some((2, 1)));
        assert_eq!(
            status(&small, &Control::Free, Size::new(8, 4).unwrap()),
            "control free · 4×2 padded · Ctrl+K commands"
        );

        let mut large = term(10, 6, 0);
        let (rows, _) = drawn(&large, 3, 3);
        assert_eq!(rows, ["s0", "s1", "s2"], "anchored at the upper left");
        assert!(status(&large, &Control::Other, Size::new(3, 3).unwrap()).contains("10×6 clipped: scroll, or Fit"));
        large.scroll(10, 3);
        assert_eq!(drawn(&large, 3, 3).0, ["s3", "s4", "s5"], "scrolling stops at the screen's bottom");
        large.pan(1, 3);
        assert_eq!(drawn(&large, 3, 3).0, ["3", "4", "5"]);
        large.follow();
        large.left = 0;
        assert_eq!(drawn(&large, 3, 3).0, ["s0", "s1", "s2"]);
    }

    #[test]
    fn a_screen_larger_than_its_view_has_a_bar_on_each_axis_it_clips() {
        let area = Rect::new(0, 0, 8, 4);
        let fits = clip(&term(8, 4, 3), area);
        assert_eq!(fits, Clip { view: area, vertical: None, horizontal: None }, "a screen that fits shows none");
        assert_eq!(clip(&term(5, 2, 3), area).view, area, "nor does a smaller one");

        // Wider only: a bar over the last row, the whole row long.
        let shown = clip(&term(20, 2, 3), area);
        assert_eq!(shown.horizontal.map(|bar| bar.track), Some(Rect::new(0, 3, 8, 1)));
        assert_eq!((shown.vertical, shown.view), (None, Rect::new(0, 0, 8, 3)));

        // Wider and as tall: the bar over the last row hides the screen's
        // last row, so the rows above it scroll through the screen too.
        let mut wide = term(20, 4, 3);
        let shown = clip(&wide, area);
        let across = shown.horizontal.expect("wider than the view");
        assert_eq!(across.track, Rect::new(0, 3, 7, 1), "over the view's last row, short of the other bar");
        assert_eq!(across.extent, Extent::new(20, 7, 0));
        let down = shown.vertical.expect("the bar sideways hides the screen's last row");
        assert_eq!((down.track, down.extent), (Rect::new(7, 0, 1, 4), Extent::new(4, 3, 0)));
        assert_eq!(shown.view, Rect::new(0, 0, 7, 3), "both bars: the screen is drawn left of and above them");
        wide.pan_to(99, shown.view.width);
        assert_eq!(wide.left, 13, "kept within the screen's width");
        assert_eq!(wide.columns(7), Extent::new(20, 7, 13));
        let (rows, _) = drawn(&wide, 7, 3);
        assert!(rows.iter().all(String::is_empty), "scrolled past the rows' text: {rows:?}");
        wide.scroll_screen_to(1, 3);
        assert_eq!(wide.screen_extent(3).offset, 1, "the last row shows");
        assert_eq!(wide.top, Some(4), "within the screen, not its history");

        // Taller only: the vertical bar over the last column, through the
        // screen alone while live and through its history in the history view.
        let mut tall = term(8, 10, 3);
        let shown = clip(&tall, area);
        assert_eq!(shown.horizontal, None);
        assert_eq!(shown.vertical.map(|bar| bar.extent), Some(Extent::new(10, 4, 0)));
        assert_eq!(shown.view, area, "drawn over the last column, as the history view's bar is");
        tall.history = true;
        assert_eq!(clip(&tall, area).vertical.map(|bar| bar.extent.total), Some(13));

        // Fit asks for the whole view whatever bars it shows: the status
        // calls the screen clipped against the view, not the cells it draws.
        let large = term(10, 6, 0);
        assert!(status(&large, &Control::Free, Size::new(8, 4).unwrap()).contains("10×6 clipped"));
        assert!(!status(&term(8, 4, 0), &Control::Free, Size::new(8, 4).unwrap()).contains("clipped"));
    }

    #[test]
    fn history_scrolls_from_the_replica_then_asks_for_older_rows() {
        let mut term = term(4, 2, 3);
        assert_eq!(term.screen_start(), 3);
        term.scroll(-2, 2);
        assert_eq!(drawn(&term, 4, 2).0, ["h1", "h2"]);
        assert!(status(&term, &Control::Mine, Size::new(4, 2).unwrap()).contains("history −2"));
        assert_eq!(term.wanted(2), None, "held rows need no fetch");
        // Only the newest row is held; the rest is fetched from the daemon.
        let replica = term.replica.as_mut().unwrap();
        replica.screen.scrollback.rows.drain(..2);
        assert_eq!(drawn(&term, 4, 2).0, ["…", "h2"]);
        assert_eq!(term.wanted(2), Some((0, 2)));
        term.older.insert(1, line("o1", 4));
        assert_eq!(drawn(&term, 4, 2).0, ["o1", "h2"]);
        term.scroll(-5, 2);
        assert_eq!(term.view_top(2), 0, "never above the oldest row");
        term.follow();
        assert_eq!(drawn(&term, 4, 2).0, ["s0", "s1"]);
    }

    #[test]
    fn the_history_views_extent_runs_from_the_oldest_row_to_the_screens_bottom() {
        let mut term = term(4, 2, 3);
        // Three history rows and a two-row screen in a two-row view.
        assert_eq!(term.extent(2), Extent::new(5, 2, 3), "live: the screen at the bottom");
        term.scroll_to(1, 2);
        assert_eq!(drawn(&term, 4, 2).0, ["h1", "h2"]);
        assert_eq!(term.extent(2).offset, 1);
        term.scroll_to(99, 2);
        assert_eq!(term.top, None, "past the end rests on the screen");
        term.scroll_to(0, 2);
        assert_eq!(drawn(&term, 4, 2).0, ["h0", "h1"]);
    }

    /// The selected text: trailing blanks dropped, a wrapped row joined to
    /// the next, a wide cell's character once; a history row not fetched
    /// yet says so.
    #[test]
    fn selected_text_trims_blanks_joins_wrapped_rows_and_needs_its_history() {
        let mut term = term(6, 3, 2);
        let replica = term.replica.as_mut().unwrap();
        // `s0` wraps into `s1`; `s2` holds a wide character and a blank.
        replica.screen.primary[0] =
            RowData { wrapped: true, runs: vec![Run { n: 6, text: Some("wrap-a".into()), ..Run::default() }] };
        replica.screen.primary[1] = line("round", 6);
        replica.screen.primary[2] = RowData {
            wrapped: false,
            runs: vec![
                Run { n: 1, text: Some("界".into()), width: Some(2), ..Run::default() },
                Run { n: 2, text: Some("x ".into()), ..Run::default() },
                Run { n: 2, ..Run::default() },
            ],
        };
        let start = term.screen_start();
        term.selection = Some(Selection { anchor: Spot::new(start - 1, 0), head: Spot::new(start + 2, 6) });
        assert_eq!(term.selected_text(), Ok(Some("h1\nwrap-around\n界x".into())));
        term.selection = Some(Selection { anchor: Spot::new(start + 1, 2), head: Spot::new(start + 1, 2) });
        assert_eq!(term.selected_text(), Ok(None), "an empty selection selects nothing");
        // The history the replica holds no longer, not fetched yet.
        term.replica.as_mut().unwrap().screen.scrollback.rows.clear();
        term.selection = Some(Selection { anchor: Spot::new(0, 0), head: Spot::new(start, 2) });
        assert!(term.selected_text().unwrap_err().contains("has not arrived yet"));
        term.older.insert(0, line("o0", 6));
        term.older.insert(1, line("o1", 6));
        assert_eq!(term.selected_text(), Ok(Some("o0\no1\nwr".into())));
    }

    /// A double-click keeps letters, digits and `_` together, a run of
    /// other characters together, and a triple-click takes the row.
    #[test]
    fn clicks_select_a_word_a_run_of_punctuation_or_a_row() {
        let mut term = term(16, 2, 0);
        term.replica.as_mut().unwrap().screen.primary[0] = line("cat a_b.txt --x", 16);
        let words = |term: &mut Term, col: u32| {
            term.press(Spot::new(0, col), 2, false);
            term.selected_text().unwrap().unwrap_or_default()
        };
        assert_eq!(words(&mut term, 0), "cat");
        assert_eq!(words(&mut term, 5), "a_b");
        assert_eq!(words(&mut term, 7), ".");
        assert_eq!(words(&mut term, 12), "--");
        assert_eq!(words(&mut term, 3), " ");
        term.press(Spot::new(0, 5), 3, false);
        assert_eq!(term.selected_text(), Ok(Some("cat a_b.txt --x".into())));
        term.press(Spot::new(0, 5), 4, false);
        assert_eq!(term.selected(), None, "a fourth press starts again");
        term.press(Spot::new(0, 9), 1, true);
        assert_eq!(term.selected_text(), Ok(Some("_b.t".into())), "Shift+click reaches the click");
    }

    /// The history view's cursor opens on the bottom line shown, moves
    /// within the rows there are, and the view scrolls to keep it shown.
    #[test]
    fn the_history_cursor_opens_on_the_bottom_line_and_scrolls_into_view() {
        let mut term = term(4, 3, 10);
        term.open_history(2);
        assert_eq!(term.caret, Some(Spot::new(11, 0)), "the view's bottom line, the screen's second row");
        term.move_caret(Move::Up(5), false, (4, 2));
        assert_eq!((term.caret, term.view_top(2)), (Some(Spot::new(6, 0)), 6), "scrolled up to it");
        term.move_caret(Move::End, true, (4, 2));
        assert_eq!(term.selected_text(), Ok(Some("h6".into())));
        term.move_caret(Move::Down(1), false, (4, 2));
        assert_eq!((term.selected(), term.view_top(2)), (None, 6), "a move without Shift clears it, shown");
        term.move_caret(Move::Last, false, (4, 2));
        assert_eq!((term.caret, term.top), (Some(Spot::new(12, 2)), Some(11)), "the last row, at the bottom");
        term.move_caret(Move::Right, false, (4, 2));
        term.move_caret(Move::Right, false, (4, 2));
        term.move_caret(Move::Right, false, (4, 2));
        assert_eq!(term.caret, Some(Spot::new(12, 4)), "no further than the row's width");
        term.follow();
        assert_eq!((term.caret, term.history), (None, false));
    }

    #[test]
    fn the_selection_and_the_history_cursor_draw_on_their_roles() {
        let mut term = term(6, 2, 2);
        term.selection = Some(Selection { anchor: Spot::new(2, 1), head: Spot::new(3, 1) });
        term.open_history(2);
        term.caret = Some(Spot::new(3, 1));
        let styles = Styles::terminal(true);
        let (selection, cursor) = (styles.of(Role::Selection), styles.of(Role::Cursor));
        let area = Rect::new(0, 0, 4, 2);
        let marked = |term: &Term, focused: bool| {
            let mut buf = Buffer::empty(area);
            draw(term, area, &mut buf, &styles);
            draw_marks(term, area, &mut buf, &styles, focused);
            buf
        };
        // Rows s0 and s1 shown: the selection from s0's second cell to its
        // line break, then s1's first; the cursor after it.
        let buf = marked(&term, true);
        assert!(
            !on_cell(&buf[(0, 0)], selection) && on_cell(&buf[(1, 0)], selection) && on_cell(&buf[(2, 0)], selection)
        );
        assert!(!on_cell(&buf[(3, 0)], selection), "not the blanks to the view's edge");
        assert!(on_cell(&buf[(0, 1)], selection) && on_cell(&buf[(1, 1)], cursor) && !on_cell(&buf[(2, 1)], selection));
        assert!(!on_cell(&marked(&term, false)[(1, 1)], cursor), "the cursor only while focused");
        // Scrolled a row into history: h1 and s0.
        term.scroll(-1, 2);
        let buf = marked(&term, true);
        assert!(!on_cell(&buf[(1, 0)], selection) && on_cell(&buf[(1, 1)], selection));
    }

    /// A selection that runs on to the next row draws as it copies (020
    /// Phase 12): a row not wrapped is selected up to its last character
    /// and one cell for its line break, not to the view's edge; a wrapped
    /// row is selected to its end; the last row up to where it reaches.
    #[test]
    fn a_selection_over_a_row_break_stops_at_the_rows_text() {
        let mut term = term(8, 3, 0);
        let replica = term.replica.as_mut().unwrap();
        replica.screen.primary[0] = line("ab", 8);
        replica.screen.primary[1] =
            RowData { wrapped: true, runs: vec![Run { n: 8, text: Some("wrapping".into()), ..Run::default() }] };
        replica.screen.primary[2] = line("cd", 8);
        term.selection = Some(Selection { anchor: Spot::new(0, 1), head: Spot::new(2, 6) });
        let styles = Styles::terminal(true);
        let selection = styles.of(Role::Selection);
        let area = Rect::new(0, 0, 8, 3);
        let mut buf = Buffer::empty(area);
        draw(&term, area, &mut buf, &styles);
        draw_marks(&term, area, &mut buf, &styles, false);
        let marked = |y: u16| (0..8).filter(|&x| on_cell(&buf[(x, y)], selection)).collect::<Vec<u16>>();
        assert_eq!(marked(0), vec![1, 2], "`b` and the line break, not the blanks after");
        assert_eq!(marked(1), (0..8).collect::<Vec<u16>>(), "a wrapped row to its end");
        assert_eq!(marked(2), vec![0, 1], "the last row up to its text");
        // A selection starting past a row's text still shows its line break.
        term.selection = Some(Selection { anchor: Spot::new(0, 5), head: Spot::new(2, 1) });
        let mut buf = Buffer::empty(area);
        draw(&term, area, &mut buf, &styles);
        draw_marks(&term, area, &mut buf, &styles, false);
        let first = (0..8).filter(|&x| on_cell(&buf[(x, 0)], selection)).collect::<Vec<u16>>();
        assert_eq!(first, vec![5]);
        assert_eq!(term.selected_text(), Ok(Some("\nwrappingc".into())));
    }

    fn on_cell(cell: &ratatui::buffer::Cell, role: ratatui::style::Style) -> bool {
        role.bg.is_none_or(|bg| cell.bg == bg) && cell.modifier.contains(role.add_modifier)
    }

    #[test]
    fn rows_keep_the_daemons_cell_geometry_and_attributes() {
        let wide = Run { n: 1, text: Some("界".into()), width: Some(2), ..Run::default() };
        let bold = Run {
            n: 2,
            text: Some("ok".into()),
            flags: Some(flags::BOLD),
            fg: Some(Color::Index(1)),
            ..Run::default()
        };
        let row = RowData { wrapped: false, runs: vec![wide, bold] };
        let area = Rect::new(0, 0, 4, 1);
        let mut buf = Buffer::empty(area);
        let colored = Styles::terminal(true);
        draw_row(&row, 0, 0, 4, 0, &mut buf, &colored);
        assert_eq!(buf[(0, 0)].symbol(), "界");
        assert_eq!(buf[(2, 0)].symbol(), "o");
        let expected = colored.session(&row.runs[1]);
        assert_eq!(
            (Some(buf[(2, 0)].fg), Some(buf[(2, 0)].bg)),
            (expected.fg, expected.bg),
            "as the style module maps it"
        );
        assert!(buf[(3, 0)].modifier.contains(Modifier::BOLD));
        let mono = Styles::terminal(false);
        let mut plain = Buffer::empty(area);
        draw_row(&row, 0, 0, 4, 0, &mut plain, &mono);
        let expected = mono.session(&row.runs[1]);
        assert_eq!(
            (Some(plain[(2, 0)].fg), Some(plain[(2, 0)].bg)),
            (expected.fg, expected.bg),
            "no colour without colour"
        );
        // A wide cell cut by the view's edge is a blank.
        let mut cut = Buffer::empty(Rect::new(0, 0, 1, 1));
        draw_row(&row, 0, 0, 1, 0, &mut cut, &colored);
        assert_eq!(cut[(0, 0)].symbol(), " ");
    }
}
