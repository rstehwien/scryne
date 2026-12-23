//! The terminal model as `screen-v1`: rows as attribute runs, and the
//! changes that carry one published state to the next.
//!
//! The model keeps the state it last published. After each parse it
//! compares the emulator with that state and records the difference;
//! lines that scroll into history are counted as they move, because
//! history at its limit keeps the same length while its content shifts.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as TermColor, CursorShape as TermShape, NamedColor};
use scryne_protocol::screen::{
    Change, Color, Cursor, CursorShape, Modes, Mouse, MouseEncoding, Rgb, RowData, Run, ScreenName, StateChange, flags,
};
use scryne_protocol::types::Count;

use super::mirror::Mirror;

/// An emulator colour, as a palette query reports it.
pub type PaletteRgb = alacritty_terminal::vte::ansi::Rgb;

/// The colours a fresh terminal shows.
pub const DEFAULT_FOREGROUND: Rgb = Rgb(0xe5, 0xe5, 0xe5);
pub const DEFAULT_BACKGROUND: Rgb = Rgb(0x00, 0x00, 0x00);

/// The longest title a checkpoint carries, in bytes.
pub const TITLE_BYTES: usize = 4096;
/// The longest link a run carries, in bytes.
const LINK_BYTES: usize = 2048;
/// The most text one cell carries, in bytes.
const CELL_BYTES: usize = 256;
/// Blank stretches at least this long inside text become their own run.
const BLANK_RUN: usize = 4;

/// xterm's colour for palette entry `index`.
pub fn xterm(index: u8) -> Rgb {
    const BASE: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (205, 0, 0),
        (0, 205, 0),
        (205, 205, 0),
        (0, 0, 238),
        (205, 0, 205),
        (0, 205, 205),
        (229, 229, 229),
        (127, 127, 127),
        (255, 0, 0),
        (0, 255, 0),
        (255, 255, 0),
        (92, 92, 255),
        (255, 0, 255),
        (0, 255, 255),
        (255, 255, 255),
    ];
    match index {
        0..16 => {
            let (r, g, b) = BASE[usize::from(index)];
            Rgb(r, g, b)
        }
        16..232 => {
            let cube = index - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            Rgb(level(cube / 36), level(cube / 6 % 6), level(cube % 6))
        }
        _ => {
            let gray = 8 + 10 * (index - 232);
            Rgb(gray, gray, gray)
        }
    }
}

fn rgb(color: alacritty_terminal::vte::ansi::Rgb) -> Rgb {
    Rgb(color.r, color.g, color.b)
}

/// A named colour as its palette entry; the defaults and the cursor colour
/// have none.
fn named(color: NamedColor) -> Option<u8> {
    use NamedColor as N;
    Some(match color {
        N::Black | N::DimBlack => 0,
        N::Red | N::DimRed => 1,
        N::Green | N::DimGreen => 2,
        N::Yellow | N::DimYellow => 3,
        N::Blue | N::DimBlue => 4,
        N::Magenta | N::DimMagenta => 5,
        N::Cyan | N::DimCyan => 6,
        N::White | N::DimWhite => 7,
        N::BrightBlack => 8,
        N::BrightRed => 9,
        N::BrightGreen => 10,
        N::BrightYellow => 11,
        N::BrightBlue => 12,
        N::BrightMagenta => 13,
        N::BrightCyan => 14,
        N::BrightWhite => 15,
        N::Foreground | N::Background | N::Cursor | N::BrightForeground | N::DimForeground => return None,
    })
}

fn color(color: TermColor) -> Option<Color> {
    match color {
        TermColor::Spec(spec) => Some(Color::Rgb(spec.r, spec.g, spec.b)),
        TermColor::Indexed(index) => Some(Color::Index(index)),
        TermColor::Named(name) => named(name).map(Color::Index),
    }
}

fn cell_flags(cell: Flags) -> u32 {
    let pairs = [
        (Flags::BOLD, flags::BOLD),
        (Flags::DIM, flags::DIM),
        (Flags::ITALIC, flags::ITALIC),
        (Flags::UNDERLINE | Flags::UNDERCURL | Flags::DOTTED_UNDERLINE | Flags::DASHED_UNDERLINE, flags::UNDERLINE),
        (Flags::DOUBLE_UNDERLINE, flags::DOUBLE_UNDERLINE),
        (Flags::INVERSE, flags::INVERSE),
        (Flags::HIDDEN, flags::HIDDEN),
        (Flags::STRIKEOUT, flags::STRIKE),
    ];
    pairs.iter().filter(|(from, _)| cell.intersects(*from)).fold(0, |bits, (_, to)| bits | to)
}

/// Everything about a cell but its text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Attrs {
    fg: Option<Color>,
    bg: Option<Color>,
    flags: u32,
    link: Option<String>,
    wide: bool,
}

/// One encoded cell: its attributes and its text, `None` for a blank.
struct Encoded {
    attrs: Attrs,
    text: Option<String>,
    /// More than one scalar value: a run of its own.
    cluster: bool,
}

fn encode_cell(cell: &Cell, limited: &mut bool) -> Encoded {
    let link = cell.hyperlink().map(|link| link.uri().to_string()).filter(|uri| {
        let fits = uri.len() <= LINK_BYTES;
        *limited |= !fits;
        fits
    });
    let attrs = Attrs {
        fg: color(cell.fg),
        bg: color(cell.bg),
        flags: cell_flags(cell.flags),
        link,
        wide: cell.flags.contains(Flags::WIDE_CHAR),
    };
    let zerowidth = cell.zerowidth().unwrap_or_default();
    // The emulator keeps a tab in the blank cell it started from, for
    // copying; on the wire that cell is blank like the rest the tab crossed.
    let blank = cell.c == ' ' || cell.c == '\t';
    if cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) || (blank && zerowidth.is_empty()) {
        return Encoded { attrs, text: None, cluster: false };
    }
    let mut text: String = std::iter::once(cell.c).chain(zerowidth.iter().copied()).collect();
    if text.len() > CELL_BYTES {
        *limited = true;
        text = "\u{fffd}".into();
    }
    let cluster = text.chars().count() > 1;
    Encoded { attrs, text: Some(text), cluster }
}

fn count(n: usize) -> Count {
    Count::try_from(n).expect("a row has at most 2000 cells")
}

fn run(attrs: &Attrs, n: usize, text: Option<String>) -> Run {
    Run {
        n: count(n),
        text,
        width: attrs.wide.then_some(2),
        fg: attrs.fg,
        bg: attrs.bg,
        flags: (attrs.flags != 0).then_some(attrs.flags),
        link: attrs.link.clone(),
    }
}

/// Splits cells that share attributes into runs: long blank stretches and
/// blanks at either end become text-less runs.
fn push_runs(runs: &mut Vec<Run>, attrs: &Attrs, cells: &[Option<char>]) {
    let mut at = 0;
    while at < cells.len() {
        let blanks = cells[at..].iter().take_while(|cell| cell.is_none()).count();
        if blanks > 0 && (blanks >= BLANK_RUN || at == 0 || at + blanks == cells.len()) {
            runs.push(run(attrs, blanks, None));
            at += blanks;
            continue;
        }
        // Text up to the next blank stretch that becomes its own run.
        let mut end = at;
        while end < cells.len() {
            let stretch = cells[end..].iter().take_while(|cell| cell.is_none()).count();
            if stretch > 0 && (stretch >= BLANK_RUN || end + stretch == cells.len()) {
                break;
            }
            end += stretch.max(1);
        }
        let text: String = cells[at..end].iter().map(|cell| cell.unwrap_or(' ')).collect();
        runs.push(run(attrs, end - at, Some(text)));
        at = end;
    }
}

/// One grid row as `RowData`. Sets `limited` when a cell's text or link
/// did not fit and was replaced or dropped.
pub fn row_data(grid: &Grid<Cell>, line: Line, limited: &mut bool) -> RowData {
    let row = &grid[line];
    let cols = grid.columns();
    let mut runs = Vec::new();
    let mut group: Option<Attrs> = None;
    let mut cells: Vec<Option<char>> = Vec::new();
    for col in 0..cols {
        let cell = &row[Column(col)];
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let encoded = encode_cell(cell, limited);
        let joins = group.as_ref() == Some(&encoded.attrs) && !encoded.cluster;
        if !joins && let Some(attrs) = group.take() {
            push_runs(&mut runs, &attrs, &cells);
            cells.clear();
        }
        if encoded.cluster {
            runs.push(run(&encoded.attrs, 1, encoded.text));
            continue;
        }
        cells.push(encoded.text.and_then(|text| text.chars().next()));
        group = Some(encoded.attrs);
    }
    if let Some(attrs) = group {
        push_runs(&mut runs, &attrs, &cells);
    }
    let wrapped = cols > 0 && row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
    RowData { wrapped, runs }
}

/// The screen rows of `grid`.
fn rows(grid: &Grid<Cell>, limited: &mut bool) -> Vec<RowData> {
    (0..grid.screen_lines()).map(|line| row_data(grid, Line(super::line_count(line)), limited)).collect()
}

fn cursor<T>(term: &Term<T>) -> Cursor {
    let grid = term.grid();
    let point = grid.cursor.point;
    let style = term.cursor_style();
    let shape = match style.shape {
        TermShape::Underline => CursorShape::Underline,
        TermShape::Beam => CursorShape::Bar,
        TermShape::Block | TermShape::HollowBlock | TermShape::Hidden => CursorShape::Block,
    };
    let row = usize::try_from(point.line.0).unwrap_or(0).min(grid.screen_lines() - 1);
    Cursor {
        row: count(row),
        col: count(point.column.0.min(grid.columns() - 1)),
        visible: term.mode().contains(TermMode::SHOW_CURSOR) && style.shape != TermShape::Hidden,
        shape,
        blink: style.blinking,
    }
}

fn modes(mode: TermMode) -> Modes {
    let mouse = if mode.contains(TermMode::MOUSE_MOTION) {
        Mouse::Any
    } else if mode.contains(TermMode::MOUSE_DRAG) {
        Mouse::Drag
    } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
        Mouse::Button
    } else {
        Mouse::Off
    };
    let mouse_encoding = if mode.contains(TermMode::SGR_MOUSE) {
        MouseEncoding::Sgr
    } else if mode.contains(TermMode::UTF8_MOUSE) {
        MouseEncoding::Utf8
    } else {
        MouseEncoding::Legacy
    };
    Modes {
        application_cursor: mode.contains(TermMode::APP_CURSOR),
        application_keypad: mode.contains(TermMode::APP_KEYPAD),
        bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
        focus_events: mode.contains(TermMode::FOCUS_IN_OUT),
        mouse,
        mouse_encoding,
    }
}

/// Palette entry `index` as the program set it, else xterm's.
pub fn palette_color<T>(term: &Term<T>, index: u8) -> Rgb {
    term.colors()[usize::from(index)].map_or_else(|| xterm(index), rgb)
}

/// The default foreground or background as the program set it.
pub fn default_color<T>(term: &Term<T>, which: NamedColor) -> Rgb {
    match (term.colors()[which], which) {
        (Some(set), _) => rgb(set),
        (None, NamedColor::Background) => DEFAULT_BACKGROUND,
        (None, _) => DEFAULT_FOREGROUND,
    }
}

fn palette<T>(term: &Term<T>) -> Vec<Rgb> {
    (0..=u8::MAX).map(|index| palette_color(term, index)).collect()
}

/// The title as published; [`Tracked`](super::mirror::Tracked) keeps it
/// within [`TITLE_BYTES`].
fn title(mirror: &Mirror) -> String {
    mirror.title.clone().unwrap_or_default()
}

/// The state last published.
#[derive(Clone, Debug)]
pub struct Published {
    pub primary: Vec<RowData>,
    pub alternate: Vec<RowData>,
    /// The absolute index of the oldest history row kept.
    pub base: u64,
    /// History rows kept.
    pub total: usize,
    pub cursor: Cursor,
    pub title: String,
    pub modes: Modes,
    pub active: ScreenName,
    pub palette: Vec<Rgb>,
    pub default_foreground: Rgb,
    pub default_background: Rgb,
}

/// The published state and what has moved since.
pub struct Model {
    /// History rows the emulator keeps.
    cap: usize,
    /// The emulator's own history limit, at least the cap plus one screen.
    limit: usize,
    /// Lines that moved into history since the last sync, counted from the
    /// last clear when there was one.
    pub appended: usize,
    /// Counting failed; only a replacement checkpoint is correct.
    pub broken: bool,
    /// A cell's text or link did not fit.
    pub limited: bool,
    pending: Vec<Change>,
    pub published: Published,
}

impl Model {
    pub fn new<T: EventListener>(term: &mut Term<T>, mirror: &Mirror, cap: usize) -> Self {
        let mut model = Self {
            cap,
            limit: cap + Self::slack_of(term.grid()),
            appended: 0,
            broken: false,
            limited: false,
            pending: Vec::new(),
            published: Published {
                primary: Vec::new(),
                alternate: Vec::new(),
                base: 0,
                total: 0,
                cursor: cursor(term),
                title: String::new(),
                modes: modes(*term.mode()),
                active: ScreenName::Primary,
                palette: Vec::new(),
                default_foreground: DEFAULT_FOREGROUND,
                default_background: DEFAULT_BACKGROUND,
            },
        };
        model.recapture(term, mirror, 0);
        model
    }

    /// History rows the emulator keeps.
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// A new cap, as a resize changes the memory each row takes.
    pub fn set_cap(&mut self, cap: usize) {
        self.cap = cap;
    }

    /// The emulator's own history limit, as a resize sets it.
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
    }

    /// Takes the emulator's whole state as published, as a replacement
    /// checkpoint does, keeping the history numbering from `base`.
    pub fn recapture<T: EventListener>(&mut self, term: &mut Term<T>, mirror: &Mirror, base: u64) {
        let mut limited = false;
        let alt = term.mode().contains(TermMode::ALT_SCREEN);
        let active = rows(term.grid(), &mut limited);
        let (primary, total) = if alt {
            with_primary(term, |grid| (rows(grid, &mut limited), grid.history_size()))
        } else {
            (active.clone(), term.grid().history_size())
        };
        let cols = count(term.columns());
        self.published = Published {
            alternate: if alt { active } else { vec![RowData::blank(cols); term.screen_lines()] },
            primary,
            base,
            total,
            cursor: cursor(term),
            title: title(mirror),
            modes: modes(*term.mode()),
            active: if alt { ScreenName::Alternate } else { ScreenName::Primary },
            palette: palette(term),
            default_foreground: default_color(term, NamedColor::Foreground),
            default_background: default_color(term, NamedColor::Background),
        };
        self.limited = limited;
        self.appended = 0;
        self.broken = false;
        self.pending.clear();
    }

    /// Notes a handler call that may have moved primary lines into
    /// history: `before` is the history length before it. Trims history
    /// back to the cap.
    pub fn moved<T>(&mut self, term: &mut Term<T>, before: usize) {
        let grid = term.grid_mut();
        let after = grid.history_size();
        if after < before || after >= self.cap + Self::slack_of(grid) {
            self.broken = true;
        } else {
            self.appended += after - before;
        }
        if after > self.cap {
            // Trimmed, then back to the emulator's own limit: the cap may
            // be raised later.
            grid.update_history(self.cap);
            grid.update_history(self.limit);
        }
    }

    /// The most lines one handler call can move into history: a scroll of
    /// the whole screen. The emulator's limit is at least the cap plus this,
    /// so a call never reaches it unnoticed.
    pub fn slack_of(grid: &Grid<Cell>) -> usize {
        grid.screen_lines() + 1
    }

    /// History was cleared: everything kept so far drops.
    pub fn cleared(&mut self) {
        self.appended = 0;
        self.pending_drop_all();
    }

    fn pending_drop_all(&mut self) {
        let drop = self.published.total;
        if drop > 0 {
            self.pending.push(Change::Scrollback { drop: count_rows(drop), append: Vec::new() });
            self.published.base += u64::try_from(drop).expect("usize fits u64");
            self.published.total = 0;
        }
    }

    /// Records the primary screen's changes. Runs while the primary screen
    /// is active: before the alternate screen replaces it, and at the end
    /// of each parse.
    pub fn sync_primary<T>(&mut self, term: &Term<T>) {
        let grid = term.grid();
        let history = grid.history_size();
        let kept = self.appended.min(history);
        let Some(drop) = (self.published.total + kept).checked_sub(history) else {
            self.broken = true;
            return;
        };
        if drop > 0 || kept > 0 {
            let mut limited = false;
            let append: Vec<RowData> =
                (0..kept).map(|back| row_data(grid, Line(-super::line_count(kept - back)), &mut limited)).collect();
            self.limited |= limited;
            self.pending.push(Change::Scrollback { drop: count_rows(drop), append });
            self.published.base += u64::try_from(drop).expect("usize fits u64");
            self.published.total = history;
        }
        self.appended = 0;
        let mut limited = false;
        let current = rows(grid, &mut limited);
        self.limited |= limited;
        diff(&mut self.pending, ScreenName::Primary, &mut self.published.primary, current);
    }

    /// The changes since the last sync, or `None` when only a replacement
    /// checkpoint is correct.
    pub fn sync<T>(&mut self, term: &Term<T>, mirror: &Mirror) -> Option<Vec<Change>> {
        if self.broken {
            return None;
        }
        let alt = term.mode().contains(TermMode::ALT_SCREEN);
        let cols = count(term.columns());
        if alt {
            let mut limited = false;
            let current = rows(term.grid(), &mut limited);
            self.limited |= limited;
            diff(&mut self.pending, ScreenName::Alternate, &mut self.published.alternate, current);
        } else {
            self.sync_primary(term);
            let blank = vec![RowData::blank(cols); term.screen_lines()];
            diff(&mut self.pending, ScreenName::Alternate, &mut self.published.alternate, blank);
        }
        let mut state = StateChange::default();
        let published = &mut self.published;
        let active = if alt { ScreenName::Alternate } else { ScreenName::Primary };
        replace(&mut published.active, active, &mut state.active);
        replace(&mut published.cursor, cursor(term), &mut state.cursor);
        replace(&mut published.title, title(mirror), &mut state.title);
        replace(&mut published.modes, modes(*term.mode()), &mut state.modes);
        replace(&mut published.palette, palette(term), &mut state.palette);
        let foreground = default_color(term, NamedColor::Foreground);
        replace(&mut published.default_foreground, foreground, &mut state.default_foreground);
        let background = default_color(term, NamedColor::Background);
        replace(&mut published.default_background, background, &mut state.default_background);
        if state != StateChange::default() {
            self.pending.push(Change::State(state));
        }
        Some(std::mem::take(&mut self.pending))
    }
}

/// Runs `read` on the primary grid while the alternate screen is shown,
/// leaving the alternate screen as it was. Switching back resets the
/// primary screen's saved cursor to its cursor, as entering the alternate
/// screen did.
pub fn with_primary<T: EventListener, R>(term: &mut Term<T>, read: impl FnOnce(&Grid<Cell>) -> R) -> R {
    let alternate = term.grid().clone();
    term.swap_alt();
    let result = read(term.grid());
    term.swap_alt();
    *term.grid_mut() = alternate;
    result
}

fn count_rows(rows: usize) -> Count {
    Count::try_from(rows).expect("history is capped well below u32")
}

/// Sets `field` to `value` and reports it in `change` when it differs.
fn replace<V: PartialEq + Clone>(field: &mut V, value: V, change: &mut Option<V>) {
    if *field != value {
        *change = Some(value.clone());
        *field = value;
    }
}

/// Row changes from `published` to `current`, which it then becomes.
fn diff(pending: &mut Vec<Change>, screen: ScreenName, published: &mut Vec<RowData>, current: Vec<RowData>) {
    if published.len() != current.len() {
        published.clear();
        published.resize(current.len(), RowData::default());
    }
    for (index, (old, new)) in published.iter_mut().zip(current).enumerate() {
        if *old != new {
            pending.push(Change::Row { screen, index: count(index), row: new.clone() });
            *old = new;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xterm_palette_has_the_usual_corners() {
        assert_eq!(xterm(0), Rgb(0, 0, 0));
        assert_eq!(xterm(15), Rgb(255, 255, 255));
        assert_eq!(xterm(16), Rgb(0, 0, 0));
        assert_eq!(xterm(231), Rgb(255, 255, 255));
        assert_eq!(xterm(232), Rgb(8, 8, 8));
        assert_eq!(xterm(255), Rgb(238, 238, 238));
    }

    fn runs(cells: &str) -> Vec<Run> {
        let attrs = Attrs { fg: None, bg: None, flags: 0, link: None, wide: false };
        let cells: Vec<Option<char>> = cells.chars().map(|c| (c != ' ').then_some(c)).collect();
        let mut out = Vec::new();
        push_runs(&mut out, &attrs, &cells);
        out
    }

    #[test]
    fn short_gaps_stay_in_text_and_long_ones_split() {
        let text = |n: u32, text: &str| Run { n, text: Some(text.into()), ..Run::default() };
        let blank = |n: u32| Run { n, ..Run::default() };
        assert_eq!(runs("ls -la"), [text(6, "ls -la")]);
        assert_eq!(runs("  a b    c  "), [blank(2), text(3, "a b"), blank(4), text(1, "c"), blank(2)]);
        assert_eq!(runs("     "), [blank(5)]);
    }

    #[test]
    fn history_shrinks_to_fit_the_state_budget_and_oversized_screens_do_not_fit() {
        use super::super::{CELL_BYTES, Size, history_for};
        let size = Size { cols: 40, rows: 6 };
        let row = 40 * CELL_BYTES;
        let screen = 13 * row;
        assert_eq!(history_for(size, 10_000, screen + 10 * row + row / 2), Some(10));
        assert_eq!(history_for(size, 5, screen + 10 * row), Some(5), "the row cap still applies");
        assert_eq!(history_for(size, 10_000, screen), Some(0));
        assert_eq!(history_for(size, 10_000, screen - 1), None);
    }
}
