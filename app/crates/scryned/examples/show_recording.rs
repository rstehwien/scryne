//! Shows a recording as plain text screens, read through the daemon's own
//! emulator: evenly spaced frames, then the end.
//!
//!   cargo run -p scryned --example `show_recording` -- NAME [FRAMES]
//!
//! NAME is a recording in tests/recordings (`claude`) or a path to a .pty
//! file with its .size beside it. FRAMES defaults to 6.

use std::path::PathBuf;

use scryned::term::{Emulator, Size};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(name) = args.next() else {
        eprintln!("usage: show_recording NAME [FRAMES]");
        std::process::exit(2);
    };
    let frames: usize = args.next().map_or(6, |n| n.parse().expect("FRAMES is a number"));

    let mut path = PathBuf::from(&name);
    if !path.exists() {
        path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/recordings").join(format!("{name}.pty"));
    }
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let size = std::fs::read_to_string(path.with_extension("size")).expect("a .size beside the .pty");
    let (cols, rows) = size.trim().split_once('x').expect("COLSxROWS");
    let size = Size { cols: cols.parse().unwrap(), rows: rows.parse().unwrap() };

    for frame in 1..=frames {
        let offset = bytes.len() * frame / frames;
        let mut emulator = Emulator::new(size);
        emulator.feed(&bytes[..offset]);
        let snapshot = emulator.snapshot();
        let screen = &snapshot.active.lines[snapshot.active.history..];
        let alt = if snapshot.inactive.is_some() { ", alternate screen" } else { "" };
        let title = snapshot.mirror.title.as_deref().unwrap_or("");
        println!(
            "== {name}: byte {offset} of {} ({frame}/{frames}){alt}, {} lines of scrollback, title {title:?}",
            bytes.len(),
            snapshot.active.history
        );
        println!("+{}+", "-".repeat(size.cols));
        for line in screen {
            let text: String = line.iter().map(|cell| if cell.c == '\t' { ' ' } else { cell.c }).collect();
            println!("|{text}|");
        }
        println!("+{}+", "-".repeat(size.cols));
    }
}
