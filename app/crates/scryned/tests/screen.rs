//! `screen-v1` reconstruction (A19): for each recording, a checkpoint taken
//! anywhere, then the updates after it, equals a checkpoint taken at the
//! end — screens, scrollback, cursor, modes, palette and title — with and
//! without history at its limit.

use std::fs;
use std::path::PathBuf;

use scryne_client::terminal::Replica;
use scryne_protocol::screen::{Screen, Update, encode_record};
use scryne_protocol::types::U64;
use scryned::term::{Emulator, Size};

struct Recording {
    name: String,
    size: Size,
    bytes: Vec<u8>,
}

fn recordings() -> Vec<Recording> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/recordings");
    let mut found: Vec<Recording> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "pty").then_some(path)
        })
        .map(|path| {
            let size = fs::read_to_string(path.with_extension("size")).unwrap();
            let (cols, rows) = size.trim().split_once('x').unwrap();
            Recording {
                name: path.file_stem().unwrap().to_string_lossy().into_owned(),
                size: Size { cols: cols.parse().unwrap(), rows: rows.parse().unwrap() },
                bytes: fs::read(&path).unwrap(),
            }
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    assert!(found.len() >= 5, "shell, vim, less and two agent CLIs");
    found
}

/// What a daemon publishes for a recording read in `chunk`-byte pieces:
/// the checkpoint after each piece and the update each piece made.
fn publish(recording: &Recording, chunk: usize, history: usize) -> (Vec<Screen>, Vec<Update>, Emulator) {
    let mut emulator = Emulator::with_history(recording.size, history);
    let mut checkpoints = vec![emulator.screen(200)];
    let mut updates = Vec::new();
    for (i, piece) in recording.bytes.chunks(chunk).enumerate() {
        emulator.feed(piece);
        let changes =
            emulator.update().unwrap_or_else(|| panic!("{}: replacement checkpoint at piece {i}", recording.name));
        let sequence = U64(u64::try_from(i).unwrap() + 1);
        let update = Update { sequence, changes };
        assert!(encode_record(&update).len() < 1 << 20, "{}: an update within terminalUpdateBytes", recording.name);
        updates.push(update);
        checkpoints.push(emulator.screen(200));
    }
    (checkpoints, updates, emulator)
}

fn first_difference(expected: &Screen, actual: &Screen) -> String {
    let fields = [
        ("primary", expected.primary == actual.primary),
        ("alternate", expected.alternate == actual.alternate),
        ("scrollback", expected.scrollback == actual.scrollback),
        ("active", expected.active == actual.active),
        ("cursor", expected.cursor == actual.cursor),
        ("title", expected.title == actual.title),
        ("modes", expected.modes == actual.modes),
        ("palette", expected.palette == actual.palette),
    ];
    let differs: Vec<&str> = fields.iter().filter(|(_, same)| !same).map(|(name, _)| *name).collect();
    format!("{differs:?}")
}

fn check(recording: &Recording, chunk: usize, history: usize) {
    let (checkpoints, updates, mut emulator) = publish(recording, chunk, history);
    let last = updates.len();
    for start in (0..=last).step_by((last / 12).max(1)).chain([last]) {
        let mut replica = Replica::new(checkpoints[start].clone(), u64::try_from(start).unwrap()).unwrap();
        for update in &updates[start..] {
            replica.apply(update).unwrap_or_else(|e| panic!("{}: from {start}: {e}", recording.name));
        }
        let kept = replica.screen.scrollback.rows.len();
        let expected = emulator.screen(kept);
        assert_eq!(
            replica.screen,
            expected,
            "{} (chunk {chunk}, history {history}) from checkpoint {start}: {}",
            recording.name,
            first_difference(&expected, &replica.screen)
        );
    }
}

#[test]
fn checkpoints_plus_updates_rebuild_every_recording() {
    for recording in recordings() {
        check(&recording, 4096, 10_000);
        check(&recording, 61, 10_000);
    }
}

#[test]
fn history_at_its_limit_drops_the_oldest_rows_in_step() {
    for recording in recordings() {
        check(&recording, 509, 30);
    }
}

/// A row's cells as text, a blank run as spaces.
fn row_text(row: &scryne_protocol::screen::RowData) -> String {
    row.runs.iter().map(|run| run.text.clone().unwrap_or_else(|| " ".repeat(usize::try_from(run.n).unwrap()))).collect()
}

#[test]
fn a_tab_leaves_blank_cells_and_no_control_character() {
    // The emulator keeps a tab in the cell it started from so it can be
    // copied; a client writing that cell's text would move its own cursor.
    let mut emulator = Emulator::new(Size { cols: 20, rows: 3 });
    emulator.feed(b"a\tb\r\nc\td\r\n");
    emulator.update();
    let screen = emulator.screen(1);
    for row in screen.primary.iter().chain(&screen.scrollback.rows) {
        let text = row_text(row);
        assert!(!text.chars().any(char::is_control), "{text:?}");
    }
    assert_eq!(row_text(&screen.primary[0]).trim_end(), "a       b");
    assert_eq!(row_text(&screen.primary[1]).trim_end(), "c       d");
}

#[test]
fn scrollback_pages_by_absolute_index() {
    let recording = recordings().into_iter().find(|r| r.name == "shell").unwrap();
    let (_, _, mut emulator) = publish(&recording, 4096, 30);
    let screen = emulator.screen(0);
    let (base, total) = (screen.scrollback.base.0, u64::from(screen.scrollback.total));
    assert!(base > 0, "the shell recording scrolls more than 30 rows");
    let (rows, got_base, got_total) = emulator.scrollback(base, 10).unwrap();
    assert_eq!((rows.len(), got_base, u64::try_from(got_total).unwrap()), (10, base, total));
    assert_eq!(emulator.screen(30).scrollback.rows[..10], rows[..]);
    assert!(emulator.scrollback(base - 1, 10).is_none(), "older rows are gone");
}

#[test]
fn a_cap_raised_after_a_trim_keeps_that_many_rows() {
    // A session raises the cap as daemon memory allows, so a trim at a low
    // cap must not keep later rows from being kept.
    let mut emulator = Emulator::with_history(Size { cols: 20, rows: 3 }, 100);
    let mut replica = Replica::new(emulator.screen(0), 0).unwrap();
    let mut sequence = 0;
    for (cap, lines) in [(2, 10), (50, 100), (100, 200)] {
        emulator.set_history_cap(cap);
        for line in 0..lines {
            emulator.feed(format!("{cap}:{line}\r\n").as_bytes());
            let changes = emulator.update().expect("a line at a time needs no replacement checkpoint");
            sequence += 1;
            replica.apply(&Update { sequence: U64(sequence), changes }).unwrap();
        }
        assert_eq!(emulator.history_rows(), cap);
        let screen = emulator.screen(200);
        let newest = row_text(screen.scrollback.rows.last().unwrap());
        assert_eq!(newest.trim_end(), format!("{cap}:{}", lines - 3));
        assert_eq!(replica.screen, screen, "a client's copy has the same rows");
    }
}

#[test]
fn titles_and_their_stack_stay_within_bounds() {
    let mut emulator = Emulator::new(Size { cols: 20, rows: 3 });
    let long = "é".repeat(100_000);
    emulator.feed(format!("\x1b]2;{long}\x07").as_bytes());
    assert_eq!(emulator.title().map(str::len), Some(4096), "cut at a character boundary");
    for _ in 0..5000 {
        emulator.feed(b"\x1b[22t");
    }
    let stacked = emulator.checkpoint().bytes.len();
    assert!(stacked < 2 << 20, "{stacked} bytes of titles");
    // The newest titles are the ones kept.
    emulator.feed(b"\x1b]2;outer\x07\x1b[22t\x1b]2;inner\x07\x1b[23t");
    assert_eq!(emulator.title(), Some("outer"));
}
