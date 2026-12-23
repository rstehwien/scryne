//! Terminal reconstruction: a checkpoint verified whole, then output
//! updates applied in sequence. A failed check leaves the replica as it
//! was, so a host keeps showing the old screen, marked stale, until a new
//! checkpoint verifies.

use scryne_protocol::screen::{Change, RecordReader, RowData, Screen, ScreenName, StateChange, Update, validate_row};
use scryne_protocol::types::Digest;

/// Why reconstruction stopped. The host discards the stream, keeps the old
/// screen visibly stale with input disabled, and attaches again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Broken {
    /// The checkpoint's length or digest is not what its descriptor said.
    Digest,
    /// The checkpoint or an update does not decode or break a shape rule.
    Malformed(String),
    /// An update's sequence is not the next one.
    Gap { expected: u64, got: u64 },
}

impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Digest => write!(f, "the checkpoint's length or digest does not match"),
            Self::Malformed(why) => write!(f, "malformed terminal state: {why}"),
            Self::Gap { expected, got } => write!(f, "update {got} arrived where {expected} was next"),
        }
    }
}

/// A terminal's reconstructed state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replica {
    pub screen: Screen,
    /// The sequence of the last update applied.
    pub sequence: u64,
    /// Bells since the replica was made.
    pub bells: u64,
    /// The most history rows kept here; older ones page from the daemon.
    keep: usize,
}

/// History rows a replica keeps by default.
pub const KEEP: usize = 10_000;

impl Replica {
    /// Builds a replica from complete checkpoint bytes, after checking
    /// their length and digest against the stream descriptor.
    pub fn from_checkpoint(bytes: &[u8], length: u64, sha256: &Digest, sequence: u64) -> Result<Self, Broken> {
        if u64::try_from(bytes.len()).ok() != Some(length) || Digest::of(bytes) != *sha256 {
            return Err(Broken::Digest);
        }
        let screen: Screen = serde_json::from_slice(bytes).map_err(|error| Broken::Malformed(error.to_string()))?;
        Self::new(screen, sequence)
    }

    pub fn new(screen: Screen, sequence: u64) -> Result<Self, Broken> {
        screen.validate().map_err(Broken::Malformed)?;
        Ok(Self { screen, sequence, bells: 0, keep: KEEP })
    }

    /// Keeps at most `rows` history rows, dropping the oldest.
    #[must_use]
    pub fn keeping(mut self, rows: usize) -> Self {
        self.keep = rows;
        self.trim();
        self
    }

    /// Applies the next update, all of it or none.
    pub fn apply(&mut self, update: &Update) -> Result<(), Broken> {
        let expected = self.sequence + 1;
        if update.sequence.0 != expected {
            return Err(Broken::Gap { expected, got: update.sequence.0 });
        }
        self.check(&update.changes).map_err(Broken::Malformed)?;
        for change in &update.changes {
            self.change(change);
        }
        self.sequence = expected;
        Ok(())
    }

    fn check(&self, changes: &[Change]) -> Result<(), String> {
        let size = self.screen.size;
        let cols = u64::from(size.cols);
        let mut total = u64::from(self.screen.scrollback.total);
        // Dropping rows moves the base up to them, so only new rows move
        // the end. `Screen::validate` checked the first.
        let mut end = self.screen.scrollback.base.0 + total;
        for change in changes {
            match change {
                Change::Row { index, row, .. } => {
                    if *index >= size.rows {
                        return Err(format!("row {index} is outside the screen"));
                    }
                    validate_row(row, cols)?;
                }
                Change::Scrollback { drop, append } => {
                    total = total
                        .checked_sub(u64::from(*drop))
                        .ok_or_else(|| format!("drops {drop} of {total} history rows"))?;
                    for row in append {
                        validate_row(row, cols)?;
                    }
                    let added = u64::try_from(append.len()).expect("usize fits u64");
                    total += added;
                    u32::try_from(total).map_err(|_| "history total exceeds a Count")?;
                    end = end.checked_add(added).ok_or("history ends past the last row number")?;
                }
                Change::State(state) => check_state(state, size.rows, size.cols)?,
                Change::Bell => {}
            }
        }
        Ok(())
    }

    fn change(&mut self, change: &Change) {
        let screen = &mut self.screen;
        match change {
            Change::Row { screen: name, index, row } => {
                let rows = match name {
                    ScreenName::Primary => &mut screen.primary,
                    ScreenName::Alternate => &mut screen.alternate,
                };
                rows[usize::try_from(*index).expect("a row index fits usize")] = row.clone();
            }
            Change::Scrollback { drop, append } => {
                let history = &mut screen.scrollback;
                let end = history.base.0 + u64::from(history.total);
                let held = u64::try_from(history.rows.len()).expect("usize fits u64");
                history.base.0 += u64::from(*drop);
                history.total -= drop;
                // Rows still kept start at the new base.
                let first = end - held;
                let gone = usize::try_from(history.base.0.saturating_sub(first)).unwrap_or(usize::MAX);
                history.rows.drain(..gone.min(history.rows.len()));
                history.rows.extend(append.iter().cloned());
                history.total += u32::try_from(append.len()).expect("checked against a Count");
                self.trim();
            }
            Change::State(state) => {
                let StateChange { cursor, title, modes, active, palette, default_foreground, default_background } =
                    state.clone();
                if let Some(cursor) = cursor {
                    screen.cursor = cursor;
                }
                if let Some(title) = title {
                    screen.title = title;
                }
                if let Some(modes) = modes {
                    screen.modes = modes;
                }
                if let Some(active) = active {
                    screen.active = active;
                }
                if let Some(palette) = palette {
                    screen.palette = palette;
                }
                if let Some(color) = default_foreground {
                    screen.default_foreground = color;
                }
                if let Some(color) = default_background {
                    screen.default_background = color;
                }
            }
            Change::Bell => self.bells += 1,
        }
    }

    fn trim(&mut self) {
        let rows = &mut self.screen.scrollback.rows;
        if rows.len() > self.keep {
            rows.drain(..rows.len() - self.keep);
        }
    }

    /// The rows of the screen being shown.
    pub fn active(&self) -> &[RowData] {
        match self.screen.active {
            ScreenName::Primary => &self.screen.primary,
            ScreenName::Alternate => &self.screen.alternate,
        }
    }
}

fn check_state(state: &StateChange, rows: u32, cols: u32) -> Result<(), String> {
    if let Some(cursor) = &state.cursor
        && (cursor.row >= rows || cursor.col >= cols)
    {
        return Err("the cursor is outside the screen".into());
    }
    if state.palette.as_ref().is_some_and(|palette| palette.len() != 256) {
        return Err("a palette has 256 colours".into());
    }
    if state.title.as_ref().is_some_and(|title| title.len() > 4096) {
        return Err("a title exceeds 4096 bytes".into());
    }
    Ok(())
}

/// The output stream of one attachment: records reassembled from frames,
/// then applied to its replica in order.
#[derive(Debug)]
pub struct Output {
    reader: RecordReader,
}

impl Output {
    /// `max` is `terminalUpdateBytes`, checked before a record is decoded.
    pub fn new(max: usize) -> Self {
        Self { reader: RecordReader::new(max) }
    }

    /// Takes the next payload bytes and returns the updates they complete.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Update>, Broken> {
        let records = self.reader.push(bytes).map_err(Broken::Malformed)?;
        records
            .iter()
            .map(|record| serde_json::from_slice(record).map_err(|error| Broken::Malformed(error.to_string())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::screen::{
        Cursor, CursorShape, Format, Modes, Mouse, MouseEncoding, Rgb, Run, Scrollback, encode_record,
    };
    use scryne_protocol::types::{Size, U64};

    use super::*;

    fn screen() -> Screen {
        Screen {
            format: Format::ScreenV1,
            size: Size::new(4, 2).unwrap(),
            primary: vec![RowData::blank(4); 2],
            alternate: vec![RowData::blank(4); 2],
            scrollback: Scrollback { base: U64(0), total: 0, rows: Vec::new() },
            active: ScreenName::Primary,
            cursor: Cursor { row: 0, col: 0, visible: true, shape: CursorShape::Block, blink: false },
            title: String::new(),
            modes: Modes {
                application_cursor: false,
                application_keypad: false,
                bracketed_paste: false,
                focus_events: false,
                mouse: Mouse::Off,
                mouse_encoding: MouseEncoding::Legacy,
            },
            palette: vec![Rgb(0, 0, 0); 256],
            default_foreground: Rgb(255, 255, 255),
            default_background: Rgb(0, 0, 0),
        }
    }

    fn text(text: &str) -> RowData {
        RowData { wrapped: false, runs: vec![Run { n: 4, text: Some(text.into()), ..Run::default() }] }
    }

    #[test]
    fn checkpoints_verify_before_they_publish() {
        let bytes = serde_json::to_vec(&screen()).unwrap();
        let digest = Digest::of(&bytes);
        let length = u64::try_from(bytes.len()).unwrap();
        assert!(Replica::from_checkpoint(&bytes, length, &digest, 7).is_ok());
        assert_eq!(Replica::from_checkpoint(&bytes, length - 1, &digest, 7), Err(Broken::Digest));
        let malformed = Replica::from_checkpoint(&bytes[1..], length - 1, &Digest::of(&bytes[1..]), 7);
        assert!(malformed.map(|_| ()).unwrap_err().to_string().contains("malformed"));
    }

    #[test]
    fn updates_apply_in_order_and_whole() {
        let mut replica = Replica::new(screen(), 7).unwrap();
        let row = |index, text: &str| Change::Row { screen: ScreenName::Primary, index, row: super::tests::text(text) };
        let bad = Update { sequence: U64(8), changes: vec![row(0, "abcd"), row(5, "efgh")] };
        assert!(matches!(replica.apply(&bad), Err(Broken::Malformed(_))));
        assert_eq!(replica.screen, screen(), "nothing of a refused update applies");
        assert_eq!(
            replica.apply(&Update { sequence: U64(9), changes: vec![] }),
            Err(Broken::Gap { expected: 8, got: 9 })
        );
        let scrolled = Change::Scrollback { drop: 0, append: vec![text("old1"), text("old2"), text("old3")] };
        replica.apply(&Update { sequence: U64(8), changes: vec![row(0, "abcd"), scrolled, Change::Bell] }).unwrap();
        assert_eq!((replica.sequence, replica.bells, replica.screen.scrollback.total), (8, 1, 3));
        replica
            .apply(&Update {
                sequence: U64(9),
                changes: vec![Change::Scrollback { drop: 2, append: vec![text("new1")] }],
            })
            .unwrap();
        let history = &replica.screen.scrollback;
        assert_eq!((history.base.0, history.total), (2, 2));
        assert_eq!(history.rows, [text("old3"), text("new1")]);
        let too_many = Update { sequence: U64(10), changes: vec![Change::Scrollback { drop: 3, append: vec![] }] };
        assert!(replica.apply(&too_many).is_err());
    }

    #[test]
    fn a_kept_window_drops_the_oldest_rows_but_keeps_the_numbering() {
        let mut replica = Replica::new(screen(), 0).unwrap().keeping(2);
        let append = vec![text("r0__"), text("r1__"), text("r2__")];
        replica.apply(&Update { sequence: U64(1), changes: vec![Change::Scrollback { drop: 0, append }] }).unwrap();
        let history = &replica.screen.scrollback;
        assert_eq!((history.base.0, history.total, history.rows.clone()), (0, 3, vec![text("r1__"), text("r2__")]));
        replica
            .apply(&Update { sequence: U64(2), changes: vec![Change::Scrollback { drop: 2, append: vec![] }] })
            .unwrap();
        assert_eq!(replica.screen.scrollback.rows, [text("r2__")]);
    }

    #[test]
    fn row_numbers_and_counts_past_their_types_are_refused() {
        let mut past = screen();
        past.scrollback = Scrollback { base: U64(u64::MAX), total: 1, rows: Vec::new() };
        assert!(Replica::new(past, 0).is_err(), "the history's end is past a U64");
        // Within a Count again by the last change, but not after the first.
        let mut full = screen();
        full.scrollback.total = u32::MAX;
        let mut replica = Replica::new(full, 0).unwrap();
        let changes = vec![
            Change::Scrollback { drop: 0, append: vec![text("more")] },
            Change::Scrollback { drop: 1, append: vec![] },
        ];
        assert!(replica.apply(&Update { sequence: U64(1), changes }).is_err());
        let mut last = screen();
        last.scrollback.base = U64(u64::MAX);
        let mut replica = Replica::new(last, 0).unwrap();
        let changes = vec![Change::Scrollback { drop: 0, append: vec![text("more")] }];
        assert!(replica.apply(&Update { sequence: U64(1), changes }).is_err(), "no row number is left");
    }

    #[test]
    fn output_records_span_frames() {
        let update = Update { sequence: U64(1), changes: vec![Change::Bell] };
        let bytes = encode_record(&update);
        let mut output = Output::new(1 << 20);
        assert_eq!(output.push(&bytes[..3]).unwrap(), []);
        assert_eq!(output.push(&bytes[3..]).unwrap(), [update]);
    }
}
