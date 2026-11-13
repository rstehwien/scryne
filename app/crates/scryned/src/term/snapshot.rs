//! An emulator's state as plain values, so that two emulators can be
//! compared: the one that read a session's output and the one a checkpoint
//! rebuilt.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Cursor, Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::COUNT;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{CharsetIndex, Color, CursorStyle, Rgb, StandardCharset};

use super::mirror::Mirror;

pub const CHARSETS: [CharsetIndex; 4] = [CharsetIndex::G0, CharsetIndex::G1, CharsetIndex::G2, CharsetIndex::G3];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub cols: usize,
    pub rows: usize,
    pub mode: TermMode,
    pub colors: Vec<Option<Rgb>>,
    pub cursor_style: CursorStyle,
    pub active: Screen,
    /// The primary screen while the alternate one is shown. The alternate
    /// screen is cleared each time it is entered, so while the primary is
    /// shown the alternate holds nothing.
    pub inactive: Option<Screen>,
    pub mirror: Mirror,
    pub cwd: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    /// Scrollback, oldest first, then the screen.
    pub lines: Vec<Vec<CellValue>>,
    pub history: usize,
    pub cursor: CursorValue,
    pub saved_cursor: CursorValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellValue {
    pub c: char,
    pub fg: Color,
    pub bg: Color,
    pub flags: Flags,
    pub zerowidth: Vec<char>,
    pub underline_color: Option<Color>,
    /// The link's URI, and its ID unless alacritty made one up (each
    /// emulator numbers those itself).
    pub hyperlink: Option<(Option<String>, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CursorValue {
    pub line: i32,
    pub col: usize,
    pub template: CellValue,
    pub charsets: [StandardCharset; 4],
    pub input_needs_wrap: bool,
}

impl CellValue {
    pub fn of(cell: &Cell) -> Self {
        Self {
            c: cell.c,
            fg: cell.fg,
            bg: cell.bg,
            flags: cell.flags,
            zerowidth: cell.zerowidth().map(<[char]>::to_vec).unwrap_or_default(),
            underline_color: cell.underline_color(),
            hyperlink: cell.hyperlink().map(|link| {
                let id = Some(link.id().to_string()).filter(|id| !id.ends_with("_alacritty"));
                (id, link.uri().to_string())
            }),
        }
    }
}

impl CursorValue {
    fn of(cursor: &Cursor<Cell>) -> Self {
        Self {
            line: cursor.point.line.0,
            col: cursor.point.column.0,
            template: CellValue::of(&cursor.template),
            charsets: CHARSETS.map(|index| cursor.charsets[index]),
            input_needs_wrap: cursor.input_needs_wrap,
        }
    }
}

impl Screen {
    fn of(grid: &Grid<Cell>) -> Self {
        let history = grid.history_size();
        let lines = (-super::line_count(history)..super::line_count(grid.screen_lines()))
            .map(|line| {
                let row = &grid[Line(line)];
                (0..grid.columns()).map(|col| CellValue::of(&row[Column(col)])).collect()
            })
            .collect();
        Self {
            lines,
            history,
            cursor: CursorValue::of(&grid.cursor),
            saved_cursor: CursorValue::of(&grid.saved_cursor),
        }
    }
}

impl Snapshot {
    pub(super) fn take<T: EventListener>(mut term: Term<T>, mirror: Mirror, cwd: Option<Vec<u8>>) -> Self {
        let mode = *term.mode();
        let active = Screen::of(term.grid());
        let inactive = mode.contains(TermMode::ALT_SCREEN).then(|| {
            term.swap_alt();
            Screen::of(term.grid())
        });
        Self {
            cols: term.columns(),
            rows: term.screen_lines(),
            mode,
            colors: (0..COUNT).map(|index| term.colors()[index]).collect(),
            cursor_style: term.cursor_style(),
            active,
            inactive,
            mirror,
            cwd,
        }
    }
}
