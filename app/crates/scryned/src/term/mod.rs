//! A session's headless terminal emulator (spec 011 R5.1) and its
//! checkpoint (R5.4): a byte sequence that, written to a fresh emulator of
//! the same size, reproduces the screen, scrollback, cursor, attributes,
//! alternate screen, modes, title and cwd.

mod checkpoint;
mod mirror;
mod scan;
pub mod screen;
mod snapshot;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use scryne_protocol::screen::{Change, Format, RowData, Screen as ScreenV1, Scrollback};
use scryne_protocol::types::U64;

use mirror::{Mirror, Tracked};
use scan::Scan;
use screen::Model;

/// A cell count as a protocol `Count`.
fn count(n: usize) -> u32 {
    u32::try_from(n).expect("terminal sizes fit u32")
}

/// A count of grid lines as alacritty's `Line` index type.
fn line_count(lines: usize) -> i32 {
    i32::try_from(lines).expect("alacritty indexes grid lines with i32")
}
pub use snapshot::{CellValue, CursorValue, Screen, Snapshot};

/// Rows of scrollback each session keeps.
pub const SCROLLBACK: usize = 10_000;

/// A screen size in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// A checkpoint and the output offset it stands for: a client writes
/// `bytes` to a fresh emulator, then the session's output from `offset` on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub bytes: Vec<u8>,
    pub offset: u64,
}

/// Keeps what the emulator reports while it parses: replies to queries,
/// the bell and title changes.
#[derive(Clone, Default)]
pub struct Listener(Arc<Mutex<Vec<Event>>>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup | Event::MouseCursorDirty | Event::CursorBlinkingChange => {}
            event => self.0.lock().unwrap_or_else(|e| e.into_inner()).push(event),
        }
    }
}

pub struct Emulator {
    term: Term<Listener>,
    listener: Listener,
    processor: Processor,
    mirror: Mirror,
    model: Model,
    scan: Scan,
    /// The working directory as the session's own scanner reads it, which
    /// knows OSC 3008 too. It wins over the OSC 7 that `scan` tracks.
    cwd: Option<Vec<u8>>,
    size: Size,
}

/// The memory one cell of the canonical state takes.
pub const CELL_BYTES: usize = std::mem::size_of::<alacritty_terminal::term::cell::Cell>();

/// The history rows a session of `size` keeps within `state_bytes` of
/// cells, at most `rows_cap`; `None` when the screen alone does not fit.
pub fn history_for(size: Size, rows_cap: usize, state_bytes: usize) -> Option<usize> {
    let row = size.cols.max(1) * CELL_BYTES;
    // The screen, and the one screen of slack the model trims back.
    let screen = (2 * size.rows + 1) * row;
    let room = state_bytes.checked_sub(screen)?;
    Some(rows_cap.min(room / row))
}

impl Emulator {
    pub fn new(size: Size) -> Self {
        Self::with_history(size, SCROLLBACK)
    }

    /// An emulator that keeps at most `history` rows of scrollback.
    pub fn with_history(size: Size, history: usize) -> Self {
        // The limit leaves room for one whole-screen scroll beyond the cap,
        // which the model counts and trims (see `screen::Model::moved`).
        let config = Config { scrolling_history: history + size.rows + 1, ..Config::default() };
        let listener = Listener::default();
        let mut term = Term::new(config, &size, listener.clone());
        let mirror = Mirror::new(size.cols, size.rows);
        let model = Model::new(&mut term, &mirror, history);
        Self { term, listener, processor: Processor::new(), mirror, model, scan: Scan::default(), cwd: None, size }
    }

    /// The `screen-v1` changes since the last call, or `None` when only a
    /// replacement checkpoint is correct; the model then starts over from
    /// the emulator's state.
    pub fn update(&mut self) -> Option<Vec<Change>> {
        let changes = self.model.sync(&self.term, &self.mirror);
        if changes.is_none() {
            self.recapture();
        }
        changes
    }

    /// Starts the model over from the emulator's state, as a replacement
    /// checkpoint does. History numbering continues after what was kept.
    fn recapture(&mut self) {
        let published = &self.model.published;
        let base = published.base + u64::try_from(published.total).expect("usize fits u64");
        self.model.recapture(&mut self.term, &self.mirror, base);
    }

    /// Whether some cell's text or link did not fit `screen-v1`.
    pub fn limited(&self) -> bool {
        self.model.limited
    }

    /// The published state as a `screen-v1` checkpoint with at most
    /// `scrollback` of the newest history rows. Call after [`Self::update`].
    pub fn screen(&mut self, scrollback: usize) -> ScreenV1 {
        let published = &self.model.published;
        let (base, total) = (published.base, published.total);
        let rows = self.history(total.saturating_sub(scrollback), total);
        let published = &self.model.published;
        ScreenV1 {
            format: Format::ScreenV1,
            size: scryne_protocol::types::Size::new(count(self.size.cols), count(self.size.rows))
                .expect("the emulator's size is a protocol size"),
            primary: published.primary.clone(),
            alternate: published.alternate.clone(),
            scrollback: Scrollback { base: U64(base), total: count(total), rows },
            active: published.active,
            cursor: published.cursor.clone(),
            title: published.title.clone(),
            modes: published.modes.clone(),
            palette: published.palette.clone(),
            default_foreground: published.default_foreground,
            default_background: published.default_background,
        }
    }

    /// Published history rows `from..to`, counted from the oldest kept.
    fn history(&mut self, from: usize, to: usize) -> Vec<RowData> {
        let total = self.model.published.total;
        let mut limited = false;
        let mut read = |grid: &alacritty_terminal::grid::Grid<alacritty_terminal::term::cell::Cell>| {
            (from..to)
                .map(|row| screen::row_data(grid, Line(line_count(row) - line_count(total)), &mut limited))
                .collect()
        };
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            screen::with_primary(&mut self.term, read)
        } else {
            read(self.term.grid())
        }
    }

    /// History rows by absolute index, `from` on, at most `limit`: the
    /// rows, the oldest index kept and how many are kept. `None` when
    /// `from` is older than what is kept.
    pub fn scrollback(&mut self, from: u64, limit: usize) -> Option<(Vec<RowData>, u64, usize)> {
        let published = &self.model.published;
        let (base, total) = (published.base, published.total);
        let start = usize::try_from(from.checked_sub(base)?).ok()?;
        let start = start.min(total);
        let rows = self.history(start, (start + limit).min(total));
        Some((rows, base, total))
    }

    /// Answers a palette query (OSC 4, 10, 11) as `index` names it: a
    /// palette entry, or a named colour numbered after the palette as
    /// alacritty numbers them (foreground 256, background 257).
    pub fn color(&self, index: usize) -> screen::PaletteRgb {
        use alacritty_terminal::vte::ansi::NamedColor;
        const BACKGROUND: usize = 257;
        let rgb = match u8::try_from(index) {
            Ok(entry) => screen::palette_color(&self.term, entry),
            Err(_) if index == BACKGROUND => screen::default_color(&self.term, NamedColor::Background),
            Err(_) => screen::default_color(&self.term, NamedColor::Foreground),
        };
        alacritty_terminal::vte::ansi::Rgb { r: rgb.0, g: rgb.1, b: rgb.2 }
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Parses the session's next output bytes.
    pub fn feed(&mut self, bytes: &[u8]) {
        let bytes = self.scan.feed(bytes);
        let mut tracked = Tracked { term: &mut self.term, mirror: &mut self.mirror, model: &mut self.model };
        self.processor.advance(&mut tracked, &bytes);
    }

    /// What the emulator reported since the last call, in order.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut *self.listener.0.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The title the program set (OSC 0 or 2), if any.
    pub fn title(&self) -> Option<&str> {
        self.mirror.title.as_deref()
    }

    /// The output offset a checkpoint taken now stands for: the end of the
    /// last complete sequence. Output after it is not yet in the screen.
    pub fn settled(&self) -> u64 {
        self.scan.settled()
    }

    /// Sets the working directory a checkpoint restores, as an OSC 7 URL.
    pub fn set_cwd(&mut self, url: Vec<u8>) {
        self.cwd = Some(url);
    }

    /// When a synchronized update in progress times out, if one is.
    pub fn sync_deadline(&self) -> Option<Instant> {
        self.processor.sync_timeout().sync_timeout()
    }

    /// Applies a synchronized update whose time is up, as a terminal does.
    pub fn flush_sync(&mut self, now: Instant) {
        if self.sync_deadline().is_some_and(|deadline| now >= deadline) {
            self.settle();
        }
    }

    /// The scrollback and screen as text, one line per row, with trailing
    /// blanks and empty rows at the end trimmed.
    pub fn text(&self) -> String {
        let grid = self.term.grid();
        let history = line_count(grid.history_size());
        let mut lines: Vec<String> = (-history..line_count(grid.screen_lines()))
            .map(|line| {
                let row = &grid[Line(line)];
                let text: String = (0..grid.columns()).map(|col| row[Column(col)].c).collect();
                text.trim_end().to_string()
            })
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// The modes the program set.
    pub fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    /// Clear Terminal (spec 009 R5.4): the visible screen and the
    /// scrollback go. Nothing is sent to the program and no mode changes.
    pub fn clear(&mut self) {
        let term = &mut self.term;
        term.scroll_display(Scroll::Bottom);
        term.selection = None;
        let alt = term.mode().contains(TermMode::ALT_SCREEN);
        let grid = term.grid_mut();
        if alt {
            // A full-screen program draws by position and redraws its own
            // screen; its cursor stays.
            grid.reset_region(..);
            return;
        }
        // The cursor's line (a prompt, or where output continues) moves to
        // the top of an otherwise empty screen.
        let cursor = grid.cursor.point.line;
        let kept = grid[cursor].clone();
        grid.reset_region(..);
        grid.clear_history();
        grid[Line(0)] = kept;
        grid.cursor.point.line = Line(0);
        self.recapture();
    }

    /// A new size reflows the screen and keeps at most `history` rows; the
    /// model starts over, so attachments need a replacement checkpoint.
    pub fn resize(&mut self, size: Size, history: usize) {
        self.resize_within(size, history, history);
    }

    /// As [`Self::resize`], keeping at most `cap` of the `history` rows the
    /// emulator may hold now; [`Self::set_history_cap`] raises it later.
    pub fn resize_within(&mut self, size: Size, history: usize, cap: usize) {
        self.term.resize(size);
        self.mirror.resize(size.cols, size.rows);
        self.size = size;
        let cap = cap.min(history);
        self.model.set_cap(cap);
        let grid = self.term.grid_mut();
        grid.update_history(cap);
        let limit = history + size.rows + 1;
        grid.update_history(limit);
        self.model.set_limit(limit);
        self.recapture();
    }

    /// History rows the model publishes now.
    pub fn history_rows(&self) -> usize {
        self.model.published.total
    }

    /// History rows kept from now on: lines past the cap leave the oldest
    /// history as they scroll in. At most what the emulator was made with.
    pub fn set_history_cap(&mut self, cap: usize) {
        self.model.set_cap(cap);
    }

    /// The checkpoint of everything fed so far. A synchronized update in
    /// progress is applied first, as its timeout would; the rest of it
    /// follows as ordinary output.
    pub fn checkpoint(&mut self) -> Checkpoint {
        self.settle();
        let cwd = self.cwd.as_deref().or(self.scan.cwd());
        Checkpoint { bytes: checkpoint::write(&mut self.term, &self.mirror, cwd), offset: self.scan.settled() }
    }

    /// The emulator's full state, for comparing two emulators. Consumes it:
    /// reading the inactive screen takes switching screens.
    pub fn snapshot(mut self) -> Snapshot {
        self.settle();
        let cwd = self.cwd.or_else(|| self.scan.cwd().map(<[u8]>::to_vec));
        Snapshot::take(self.term, self.mirror, cwd)
    }

    fn settle(&mut self) {
        let mut tracked = Tracked { term: &mut self.term, mirror: &mut self.mirror, model: &mut self.model };
        self.processor.stop_sync(&mut tracked);
    }
}
