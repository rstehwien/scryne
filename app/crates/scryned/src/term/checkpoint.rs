//! Writes a checkpoint: the escape sequences and text that rebuild a
//! `Term`'s state in a fresh one of the same size.
//!
//! Order matters. The screens are drawn with every mode at its default, so
//! that text lands where it is printed; then the saved cursor, tab stops,
//! scrolling region and origin mode; then the cursor; then the modes,
//! character sets and pen that would change how the drawing printed.

use std::io::Write;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Cursor, Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::COUNT;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{CharsetIndex, Color, CursorShape, NamedColor, Rgb, StandardCharset};

use super::mirror::Mirror;
use super::snapshot::CHARSETS;

const SGR_FLAGS: [(Flags, &str); 11] = [
    (Flags::BOLD, "1"),
    (Flags::DIM, "2"),
    (Flags::ITALIC, "3"),
    (Flags::UNDERLINE, "4"),
    (Flags::DOUBLE_UNDERLINE, "4:2"),
    (Flags::UNDERCURL, "4:3"),
    (Flags::DOTTED_UNDERLINE, "4:4"),
    (Flags::DASHED_UNDERLINE, "4:5"),
    (Flags::INVERSE, "7"),
    (Flags::HIDDEN, "8"),
    (Flags::STRIKEOUT, "9"),
];

/// The private modes a checkpoint sets or resets, other than the alternate
/// screen and origin mode, which are placed in the sequence by hand.
const PRIVATE_MODES: [(TermMode, u16); 13] = [
    (TermMode::APP_CURSOR, 1),
    (TermMode::LINE_WRAP, 7),
    (TermMode::SHOW_CURSOR, 25),
    (TermMode::MOUSE_REPORT_CLICK, 1000),
    (TermMode::MOUSE_DRAG, 1002),
    (TermMode::MOUSE_MOTION, 1003),
    (TermMode::FOCUS_IN_OUT, 1004),
    (TermMode::UTF8_MOUSE, 1005),
    (TermMode::SGR_MOUSE, 1006),
    (TermMode::ALTERNATE_SCROLL, 1007),
    (TermMode::URGENCY_HINTS, 1042),
    (TermMode::BRACKETED_PASTE, 2004),
    (TermMode::APP_KEYPAD, 0),
];

/// What the next printed character is drawn with.
#[derive(Clone, PartialEq)]
struct Pen {
    fg: Color,
    bg: Color,
    flags: Flags,
    underline_color: Option<Color>,
    link: Option<(String, String)>,
}

impl Default for Pen {
    fn default() -> Self {
        Self::of(&Cell::default())
    }
}

impl Pen {
    fn of(cell: &Cell) -> Self {
        Self {
            fg: cell.fg,
            bg: cell.bg,
            flags: cell.flags & SGR_FLAGS.iter().fold(Flags::empty(), |all, (flag, _)| all | *flag),
            underline_color: cell.underline_color(),
            link: cell.hyperlink().map(|link| (link.id().to_string(), link.uri().to_string())),
        }
    }
}

struct Writer {
    out: Vec<u8>,
    pen: Pen,
}

/// Rebuilds `term`. Reading the primary screen behind the alternate one
/// switches screens and back, which leaves the primary's saved cursor at
/// its cursor; entering the alternate screen does the same.
pub fn write<T: EventListener>(term: &mut Term<T>, mirror: &Mirror, cwd: Option<&[u8]>) -> Vec<u8> {
    let mut w = Writer { out: Vec::new(), pen: Pen::default() };
    w.out.extend_from_slice(b"\x1bc");
    w.colors(term);

    let mode = *term.mode();
    if mode.contains(TermMode::ALT_SCREEN) {
        let alt = term.grid().clone();
        term.swap_alt();
        w.draw(term.grid());
        w.place(term.grid(), &term.grid().cursor);
        term.swap_alt();
        *term.grid_mut() = alt;
        w.out.extend_from_slice(b"\x1b[?1049h");
        w.charsets([StandardCharset::Ascii; 4]);
        w.out.extend_from_slice(b"\x1b[H");
    }
    let grid = term.grid();
    w.draw(grid);

    // The saved cursor, placed while every mode is at its default.
    let saved = &grid.saved_cursor;
    w.place(grid, saved);
    w.out.extend_from_slice(b"\x1b7");
    w.charsets([StandardCharset::Ascii; 4]);

    w.tabs(mirror);
    let (top, bottom) = mirror.region;
    if (top, bottom) != (0, grid.screen_lines()) {
        let _ = write!(w.out, "\x1b[{};{}r", top + 1, bottom);
    }
    let origin = mode.contains(TermMode::ORIGIN);
    if origin {
        w.out.extend_from_slice(b"\x1b[?6h");
    }
    w.place_point(grid, &grid.cursor, if origin { top } else { 0 });

    w.modes(mode);
    w.cursor_style(term);
    w.charsets(CHARSETS.map(|index| grid.cursor.charsets[index]));
    if mirror.active_charset == CharsetIndex::G1 {
        w.out.push(0x0E);
    }
    w.set_pen(Pen::of(&grid.cursor.template));
    w.titles(mirror);
    if let Some(cwd) = cwd {
        w.out.extend_from_slice(b"\x1b]7;");
        w.out.extend_from_slice(cwd);
        w.out.extend_from_slice(b"\x1b\\");
    }
    w.out
}

fn is_blank(cell: &Cell) -> bool {
    cell.c == ' '
        && cell.fg == Color::Named(NamedColor::Foreground)
        && cell.bg == Color::Named(NamedColor::Background)
        && cell.flags.is_empty()
        && cell.zerowidth().is_none_or(<[char]>::is_empty)
        && cell.underline_color().is_none()
        && cell.hyperlink().is_none()
}

impl Writer {
    fn colors<T>(&mut self, term: &Term<T>) {
        for index in 0..COUNT {
            let Some(Rgb { r, g, b }) = term.colors()[index] else { continue };
            let code = match index {
                i if i < 256 => format!("4;{i}"),
                i if i == NamedColor::Foreground as usize => "10".to_string(),
                i if i == NamedColor::Background as usize => "11".to_string(),
                i if i == NamedColor::Cursor as usize => "12".to_string(),
                // No escape sequence sets the rest.
                _ => continue,
            };
            let _ = write!(self.out, "\x1b]{code};rgb:{r:02x}/{g:02x}/{b:02x}\x1b\\");
        }
    }

    /// Draws the scrollback and the screen from the top-left corner, with
    /// each mode at its default. With scrollback every line is written, so
    /// that the lines above the screen scroll into it.
    fn draw(&mut self, grid: &Grid<Cell>) {
        let history = super::line_count(grid.history_size());
        let rows = super::line_count(grid.screen_lines());
        let cols = grid.columns();
        let last_line = if history > 0 {
            rows - 1
        } else {
            match (0..rows).rev().find(|&line| (0..cols).any(|col| !is_blank(&grid[Line(line)][Column(col)]))) {
                Some(line) => line,
                None => return,
            }
        };
        let mut wrapped = false;
        for line in -history..=last_line {
            let row = &grid[Line(line)];
            let end = (0..cols).rev().find(|&col| !is_blank(&row[Column(col)])).map(|col| col + 1);
            if line > -history && !wrapped {
                if self.pen.bg != Color::Named(NamedColor::Background) {
                    self.set_pen(Pen::default());
                }
                self.out.extend_from_slice(b"\r\n");
            }
            if wrapped && end.is_none() {
                // The line before wraps into this blank one.
                self.set_pen(Pen::default());
                self.out.push(b' ');
            }
            for col in 0..end.unwrap_or(0) {
                self.cell(&row[Column(col)], col);
            }
            // A line that a wrap scrolled in took the pen's background.
            if wrapped && end.is_some_and(|end| end < cols) {
                self.set_pen(Pen::default());
                self.out.extend_from_slice(b"\x1b[K");
            }
            wrapped = row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
        }
    }

    /// Prints one cell at the cursor, which stands at `col`.
    fn cell(&mut self, cell: &Cell, col: usize) {
        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            // Printed with the wide character.
            return;
        }
        self.set_pen(Pen::of(cell));
        if cell.c == '\t' {
            // A tab marks the cell it started from; the cell keeps its pen.
            let _ = write!(self.out, " \x1b[{}G\t\x1b[{}G", col + 1, col + 2);
            return;
        }
        self.print(cell);
    }

    fn print(&mut self, cell: &Cell) {
        let mut buf = [0; 4];
        self.out.extend_from_slice(cell.c.encode_utf8(&mut buf).as_bytes());
        for c in cell.zerowidth().unwrap_or_default() {
            self.out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }

    /// Moves to a cursor's place with its pen and character sets, and its
    /// pending wrap, which only printing in the last column sets.
    fn place(&mut self, grid: &Grid<Cell>, cursor: &Cursor<Cell>) {
        self.place_point(grid, cursor, 0);
        self.set_pen(Pen::of(&cursor.template));
        self.charsets(CHARSETS.map(|index| cursor.charsets[index]));
    }

    /// Moves to a cursor's place; `top` is the origin's line.
    fn place_point(&mut self, grid: &Grid<Cell>, cursor: &Cursor<Cell>, top: usize) {
        let line = cursor.point.line;
        let col = cursor.point.column.0;
        let row = usize::try_from(line.0).unwrap_or(0).saturating_sub(top) + 1;
        if !cursor.input_needs_wrap {
            let _ = write!(self.out, "\x1b[{row};{}H", col + 1);
            return;
        }
        // Print the last cell again (the wide character it ends, if it is
        // one's second half), which leaves the wrap pending.
        let start = if grid[line][Column(col)].flags.contains(Flags::WIDE_CHAR_SPACER) { col - 1 } else { col };
        let _ = write!(self.out, "\x1b[{row};{}H", start + 1);
        let cell = &grid[line][Column(start)];
        self.set_pen(Pen::of(cell));
        self.print(cell);
    }

    fn charsets(&mut self, charsets: [StandardCharset; 4]) {
        for (designator, charset) in b"()*+".iter().copied().zip(charsets) {
            let set = match charset {
                StandardCharset::Ascii => b'B',
                StandardCharset::SpecialCharacterAndLineDrawing => b'0',
            };
            self.out.extend_from_slice(&[0x1b, designator, set]);
        }
    }

    fn tabs(&mut self, mirror: &Mirror) {
        if mirror.default_tabs() {
            return;
        }
        self.out.extend_from_slice(b"\x1b[3g");
        for (col, _) in mirror.tabs.iter().enumerate().filter(|(_, tab)| **tab) {
            let _ = write!(self.out, "\x1b[{}G\x1bH", col + 1);
        }
    }

    fn modes(&mut self, mode: TermMode) {
        let default = TermMode::default();
        for (flag, number) in PRIVATE_MODES {
            if mode.contains(flag) == default.contains(flag) {
                continue;
            }
            let on = mode.contains(flag);
            match number {
                0 => self.out.extend_from_slice(if on { b"\x1b=" } else { b"\x1b>" }),
                n => {
                    let _ = write!(self.out, "\x1b[?{n}{}", if on { 'h' } else { 'l' });
                }
            }
        }
        if mode.contains(TermMode::INSERT) {
            self.out.extend_from_slice(b"\x1b[4h");
        }
        if mode.contains(TermMode::LINE_FEED_NEW_LINE) {
            self.out.extend_from_slice(b"\x1b[20h");
        }
    }

    fn cursor_style<T>(&mut self, term: &Term<T>) {
        let style = term.cursor_style();
        if style == alacritty_terminal::vte::ansi::CursorStyle::default() {
            return;
        }
        let shape = match style.shape {
            CursorShape::Block | CursorShape::HollowBlock | CursorShape::Hidden => 1,
            CursorShape::Underline => 3,
            CursorShape::Beam => 5,
        };
        let _ = write!(self.out, "\x1b[{} q", shape + u8::from(!style.blinking));
    }

    fn set_pen(&mut self, pen: Pen) {
        if pen == self.pen {
            return;
        }
        if pen.link != self.pen.link {
            match &pen.link {
                Some((id, uri)) => {
                    let _ = write!(self.out, "\x1b]8;id={id};{uri}\x1b\\");
                }
                None => self.out.extend_from_slice(b"\x1b]8;;\x1b\\"),
            }
        }
        let mut sgr = vec!["0".to_string()];
        sgr.extend(SGR_FLAGS.iter().filter(|(flag, _)| pen.flags.contains(*flag)).map(|(_, code)| code.to_string()));
        sgr.extend(color(pen.fg, 30, 90, 38));
        sgr.extend(color(pen.bg, 40, 100, 48));
        sgr.extend(pen.underline_color.and_then(|c| color(c, 58, 58, 58)));
        let _ = write!(self.out, "\x1b[{}m", sgr.join(";"));
        self.pen = pen;
    }

    /// The window title, and the titles saved under it. A saved title of
    /// none after one with a title cannot be written; it comes back empty.
    fn titles(&mut self, mirror: &Mirror) {
        let mut titled = false;
        for saved in &mirror.title_stack {
            if let Some(title) = saved {
                self.title(title);
                titled = true;
            } else if titled {
                self.title("");
            }
            self.out.extend_from_slice(b"\x1b[22t");
        }
        match &mirror.title {
            Some(title) => self.title(title),
            None if titled => self.title(""),
            None => {}
        }
    }

    fn title(&mut self, title: &str) {
        let _ = write!(self.out, "\x1b]2;{title}\x1b\\");
    }
}

/// The SGR parameters for a colour; `None` for the default colour.
fn color(color: Color, base: u16, bright: u16, extended: u16) -> Option<String> {
    match color {
        Color::Named(named) => {
            let index = named as u16;
            match index {
                0..=7 if base != extended => Some((base + index).to_string()),
                8..=15 if base != extended => Some((bright + index - 8).to_string()),
                0..=15 => Some(format!("{extended}:5:{index}")),
                _ => None,
            }
        }
        Color::Indexed(index) => Some(format!("{extended}:5:{index}")),
        Color::Spec(Rgb { r, g, b }) => Some(format!("{extended}:2::{r}:{g}:{b}")),
    }
}
