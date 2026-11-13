//! Restore fidelity (spec 011 R5.4, R10): for each recording, a checkpoint
//! taken anywhere in the output, followed by the rest of the output,
//! rebuilds the same emulator state as reading the output uninterrupted.
//! Recordings are made by `scripts/record-terminals.sh`.

use std::fmt::Debug;
use std::fs;
use std::path::PathBuf;

use scryned::term::{Emulator, Size, Snapshot};

struct Recording {
    name: String,
    size: Size,
    bytes: Vec<u8>,
}

fn recordings() -> Vec<Recording> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/recordings");
    let mut found: Vec<Recording> = fs::read_dir(&dir)
        .expect("recordings directory")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "pty").then_some(path)
        })
        .map(|path| {
            let size = fs::read_to_string(path.with_extension("size")).expect("a .size beside each .pty");
            let (cols, rows) = size.trim().split_once('x').expect("COLSxROWS");
            Recording {
                name: path.file_stem().unwrap().to_string_lossy().into_owned(),
                size: Size { cols: cols.parse().unwrap(), rows: rows.parse().unwrap() },
                bytes: fs::read(&path).unwrap(),
            }
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn replay(size: Size, chunks: &[&[u8]]) -> Emulator {
    let mut emulator = Emulator::new(size);
    for chunk in chunks {
        emulator.feed(chunk);
    }
    emulator
}

/// Where to split a recording: evenly spaced points, each with its next
/// few bytes, so that some fall inside escape sequences and characters.
fn splits(len: usize) -> Vec<usize> {
    let mut at: Vec<usize> = (1..24).flat_map(|n| (0..4).map(move |d| len * n / 24 + d)).collect();
    at.extend([0, 1, len]);
    at.retain(|&s| s <= len);
    at.sort_unstable();
    at.dedup();
    at
}

/// The first field where two snapshots differ, short enough to read.
fn first_difference(expected: &Snapshot, actual: &Snapshot) -> String {
    fn field<T: PartialEq + Debug>(name: &str, a: &T, b: &T) -> Option<String> {
        (a != b).then(|| format!("{name}: expected {a:?}, got {b:?}"))
    }
    let screens = [
        ("active", Some(&expected.active), Some(&actual.active)),
        ("inactive", expected.inactive.as_ref(), actual.inactive.as_ref()),
    ];
    for (name, a, b) in screens {
        let (Some(a), Some(b)) = (a, b) else {
            if let Some(diff) = field(name, &a.is_some(), &b.is_some()) {
                return diff;
            }
            continue;
        };
        if let Some(diff) = field(&format!("{name} history"), &a.history, &b.history) {
            return diff;
        }
        for (line, (x, y)) in a.lines.iter().zip(&b.lines).enumerate() {
            for (col, (p, q)) in x.iter().zip(y).enumerate() {
                if let Some(diff) = field(&format!("{name} line {line} col {col}"), p, q) {
                    let text =
                        |cells: &Vec<_>| cells.iter().map(|c: &scryned::term::CellValue| c.c).collect::<String>();
                    return format!("{diff}\n  expected line: {:?}\n  got line:      {:?}", text(x), text(y));
                }
            }
        }
        if let Some(diff) = field(&format!("{name} cursor"), &a.cursor, &b.cursor) {
            return diff;
        }
        if let Some(diff) = field(&format!("{name} saved cursor"), &a.saved_cursor, &b.saved_cursor) {
            return diff;
        }
    }
    field("mode", &expected.mode, &actual.mode)
        .or_else(|| field("colors", &expected.colors, &actual.colors))
        .or_else(|| field("cursor style", &expected.cursor_style, &actual.cursor_style))
        .or_else(|| field("mirror", &expected.mirror, &actual.mirror))
        .or_else(|| field("cwd", &expected.cwd, &actual.cwd))
        .unwrap_or_else(|| "no difference found".into())
}

/// Checks a checkpoint at each split of `bytes`; returns what failed.
fn check_splits(name: &str, size: Size, bytes: &[u8], splits: &[usize]) -> Vec<String> {
    let whole = replay(size, &[bytes]).snapshot();
    let mut failures = Vec::new();
    for &split in splits {
        let mut source = replay(size, &[&bytes[..split]]);
        let checkpoint = source.checkpoint();
        let offset = usize::try_from(checkpoint.offset).unwrap();
        assert!(offset <= split, "{name}: offset {offset} is past the split {split}");

        // At the split itself...
        let at_split = replay(size, &[&checkpoint.bytes, &bytes[offset..split]]).snapshot();
        let expected = source.snapshot();
        if at_split != expected {
            failures.push(format!("{name} at {split} (offset {offset}): {}", first_difference(&expected, &at_split)));
            continue;
        }
        // ...and after the rest of the output.
        let rebuilt = replay(size, &[&checkpoint.bytes, &bytes[offset..]]).snapshot();
        if rebuilt != whole {
            failures.push(format!("{name} at {split} then to the end: {}", first_difference(&whole, &rebuilt)));
        }
    }
    failures
}

#[test]
fn a_checkpoint_and_the_rest_of_the_output_rebuild_every_recording() {
    let recordings = recordings();
    let names: Vec<&str> = recordings.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["claude", "codex", "less", "shell", "vim"]);

    let failures: Vec<String> = recordings
        .iter()
        .flat_map(|rec| check_splits(&rec.name, rec.size, &rec.bytes, &splits(rec.bytes.len())))
        .collect();
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

/// State the recordings seldom reach, at every byte offset: wrapped and
/// wide text at line ends, tabs and tab stops, the saved cursor, a
/// scrolling region with origin mode, insert mode, modes, colours, links,
/// character sets, the title stack, a synchronized update, and the
/// alternate screen over scrollback.
#[test]
fn a_checkpoint_at_any_byte_rebuilds_the_rarer_state() {
    let size = Size { cols: 20, rows: 6 };
    let mut bytes = Vec::new();
    for n in 0..12 {
        bytes.extend(format!("line {n}\r\n").into_bytes());
    }
    let parts: &[&[u8]] = &[
        // A long line in a coloured pen, wrapping at the bottom of the screen.
        b"\x1b[44mwrapping text that runs past the edge\x1b[0m\r\n",
        // The same, with the rest of the wrapped line erased in the default pen.
        b"\x1b[44mabcdefghijklmnopqrstuvw\x1b[0m\x1b[K\r\n",
        // A wide character that does not fit in the last column.
        "123456789012345678\u{6f22}\u{5b57}x\r\n".as_bytes(),
        // Tabs over changed tab stops.
        b"\x1b[3g\x1b[4G\x1bH\x1b[11G\x1bH\ra\tb\tc\r\n",
        // Colours, a link, an underline colour, line drawing in G1 by SO.
        b"\x1b]4;1;rgb:12/34/56\x1b\\\x1b]11;rgb:01/02/03\x07",
        b"\x1b]8;id=x;https://example.com\x1b\\li\x1b]8;;\x1b\\nk \x1b[4:3;58:2::1:2:3mu\x1b[0m ",
        b"\x1b)0\x0eqqq\x0f e\xcc\x81\r\n",
        // The saved cursor, with its own pen and character sets.
        b"\x1b[2;5H\x1b[1;31m\x1b(0\x1b7\x1b(B\x1b[0m\x1b[6;1H",
        // Titles: one saved, then another.
        b"\x1b]2;first\x07\x1b[22t\x1b]2;second\x07",
        // A synchronized update.
        b"\x1b[?2026h\x1b[5;1Hsync\x1b[?2026l",
        // Region, origin, insert, newline, keypad, mouse, cursor style.
        b"\x1b[2;5r\x1b[?6h\x1b[2;3H\x1b[4hins\x1b[4l\x1b[20h\x1b=\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[5 q",
        b"\x1b[20l\x1b[?6l\x1b[r",
        // The alternate screen over scrollback, with its own saved cursor
        // and a wrap pending in the last column.
        b"\x1b[?1049h\x1b[Halt screen\x1b[3;3H\x1b7\x1b[6;1Hbottom\x1b[6;20HZ",
        b"\x1b[?1049l",
        // Back on the primary screen, a wrap pending again.
        b"\x1b[3;19Hxy",
    ];
    for part in parts {
        bytes.extend_from_slice(part);
    }
    let every: Vec<usize> = (0..=bytes.len()).collect();
    let failures = check_splits("rare", size, &bytes, &every);
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn a_checkpoint_inside_a_sequence_the_emulator_ignores_leaves_it_to_the_output() {
    // A kitty graphics image: an APC string alacritty does not model.
    let image = b"\x1b_Gf=24,s=1,v=1,a=T;AAAA\x1b\\";
    let before = b"before ";
    let mut bytes = before.to_vec();
    bytes.extend_from_slice(image);
    bytes.extend_from_slice(b" after");
    let size = Size { cols: 40, rows: 5 };

    for split in before.len() + 1..before.len() + image.len() {
        let mut emulator = replay(size, &[&bytes[..split]]);
        let checkpoint = emulator.checkpoint();
        // The client gets the whole sequence, byte for byte, as output.
        let offset = usize::try_from(checkpoint.offset).unwrap();
        assert_eq!(offset, before.len(), "split at {split}");
        assert!(bytes[offset..].starts_with(image));
    }
    let mut emulator = replay(size, &[&bytes]);
    let checkpoint = emulator.checkpoint();
    assert_eq!(usize::try_from(checkpoint.offset).unwrap(), bytes.len());
    let rebuilt = replay(size, &[&checkpoint.bytes]).snapshot();
    assert_eq!(rebuilt, replay(size, &[&bytes]).snapshot());
}
