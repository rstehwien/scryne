//! A session's headless terminal emulator (spec 011 R5.1) and its
//! checkpoint (R5.4): a byte sequence that, written to a fresh emulator of
//! the same size, reproduces the screen, scrollback, cursor, attributes,
//! alternate screen, modes, title and cwd.

mod checkpoint;
mod mirror;
mod scan;
mod snapshot;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;

use mirror::{Mirror, Tracked};
use scan::Scan;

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
    scan: Scan,
    /// The working directory as the session's own scanner reads it, which
    /// knows OSC 3008 too. It wins over the OSC 7 that `scan` tracks.
    cwd: Option<Vec<u8>>,
    size: Size,
}

impl Emulator {
    pub fn new(size: Size) -> Self {
        let config = Config { scrolling_history: SCROLLBACK, ..Config::default() };
        let listener = Listener::default();
        Self {
            term: Term::new(config, &size, listener.clone()),
            listener,
            processor: Processor::new(),
            mirror: Mirror::new(size.cols, size.rows),
            scan: Scan::default(),
            cwd: None,
            size,
        }
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Parses the session's next output bytes.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.scan.feed(bytes);
        let mut tracked = Tracked { term: &mut self.term, mirror: &mut self.mirror };
        self.processor.advance(&mut tracked, bytes);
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
    }

    pub fn resize(&mut self, size: Size) {
        self.term.resize(size);
        self.mirror.resize(size.cols, size.rows);
        self.size = size;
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
        let mut tracked = Tracked { term: &mut self.term, mirror: &mut self.mirror };
        self.processor.stop_sync(&mut tracked);
    }
}
