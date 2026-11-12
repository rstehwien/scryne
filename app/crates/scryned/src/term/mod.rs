//! A session's headless terminal emulator (spec 011 R5.1) and its
//! checkpoint (R5.4): a byte sequence that, written to a fresh emulator of
//! the same size, reproduces the screen, scrollback, cursor, attributes,
//! alternate screen, modes, title and cwd.

mod checkpoint;
mod mirror;
mod scan;
mod snapshot;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::Processor;

use mirror::{Mirror, Tracked};
use scan::Scan;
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

pub struct Emulator {
    term: Term<VoidListener>,
    processor: Processor,
    mirror: Mirror,
    scan: Scan,
    size: Size,
}

impl Emulator {
    pub fn new(size: Size) -> Self {
        let config = Config { scrolling_history: SCROLLBACK, ..Config::default() };
        Self {
            term: Term::new(config, &size, VoidListener),
            processor: Processor::new(),
            mirror: Mirror::new(size.cols, size.rows),
            scan: Scan::default(),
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
        Checkpoint { bytes: checkpoint::write(&mut self.term, &self.mirror, self.scan.cwd()), offset: self.scan.settled() }
    }

    /// The emulator's full state, for comparing two emulators. Consumes it:
    /// reading the inactive screen takes switching screens.
    pub fn snapshot(mut self) -> Snapshot {
        self.settle();
        Snapshot::take(self.term, self.mirror, self.scan.cwd().map(<[u8]>::to_vec))
    }

    fn settle(&mut self) {
        let mut tracked = Tracked { term: &mut self.term, mirror: &mut self.mirror };
        self.processor.stop_sync(&mut tracked);
    }
}
