//! Typing in a long document (024 Speed, Changes from outside): the time
//! from a key to the finished draw.

use std::fmt::Write as _;

use crossterm::event::{KeyCode, KeyModifiers};

use super::*;

const PATH: &str = "/s/atlas/plan.md";

fn key() -> DocKey {
    ("alpha".into(), PATH.into())
}

/// A document of 5,000 lines with each kind of block, and a code block of
/// 300 lines in its middle.
fn long_document() -> String {
    let mut text = String::from("---\ntitle: long\n---\n\n");
    let mut section = 0;
    let mut coded = false;
    while text.lines().count() < 5_000 {
        section += 1;
        let _ = write!(
            text,
            "## Section {section} of the *long* document\n\n\
             Paragraph {section} has **bold** words, `code` and a [link](docs/page-{section}.md) in it,\n\
             and it goes on over a second source line that is about as wide as people write,\n\
             and ends on a third.\n\n\
             - item one of {section}, with enough words after it to be a line people would write\n\
             - item two, with `code` in it and some more words\n  - nested under two, *stressed*\n\
             - [ ] a task that is not done yet\n\n\
             1. first of the numbered ones\n2. second of them, a little longer than the first one is\n\n\
             > Decision: accept recommendation {section}, as it was written above\n> on two lines.\n\n\
             | Name | Value | Notes |\n| --- | --- | --- |\n| one {section} | `1` | the first row |\n\
             | two | 2 | the second row, which is wider |\n\n\
             ```rust\nfn section_{section}(value: u32) -> u32 {{\n    // A comment on the line below.\n    value + {section}\n}}\n```\n\n"
        );
        if !coded && text.lines().count() > 2_500 {
            coded = true;
            text.push_str("```rust\n");
            for line in 0..300 {
                let _ = writeln!(text, "    let value_{line} = compute({line}, \"some text\"); // and why it is so");
            }
            text.push_str("```\n\n");
        }
    }
    text.lines().take(4_999).collect::<Vec<_>>().join("\n") + "\n\nThe very last paragraph.\n"
}

/// The most blocks laid out before a character typed is drawn: a list, a
/// table or a quote with what is in it, and the block after.
const BLOCKS: usize = 16;

/// The median and the worst time from a key to the finished draw, over 20
/// keys typed one by one at each place, in milliseconds. No job is run, as
/// when typing is faster than the layout of the whole. After each key what
/// is shown must have followed the change by laying out at most [`BLOCKS`],
/// which no slow machine changes.
fn measure(app: &mut App, text: &str) -> Vec<(&'static str, f64, f64)> {
    let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
    let middle = text.len() / 2;
    let near = |from: usize, needle: &str| from + text[from..].find(needle).unwrap() + needle.len();
    let places = [
        ("a paragraph at the top", near(0, "second source")),
        ("a paragraph in the middle", near(middle, "second source")),
        ("a list in the middle", near(middle, "item two")),
        ("a table in the middle", near(middle, "the first row")),
        ("a long code block", near(0, "value_150 = ")),
        ("the end", text.trim_end().len()),
    ];
    let mut found = Vec::new();
    for (place, at) in places {
        let doc = app.documents_mut().get_mut(&key()).unwrap();
        doc.buffer.as_mut().unwrap().set_cursor(at);
        (doc.placed, doc.reveal) = (true, true);
        terminal.draw(|frame| app.render(frame)).unwrap();
        let mut times = Vec::new();
        for n in 0..20 {
            let mut before = app.docs()[&key()].rendered().unwrap().clone();
            let started = Instant::now();
            press_with(app, KeyCode::Char(if n % 5 == 4 { ' ' } else { 'x' }), KeyModifiers::NONE);
            // The jobs asked for never run.
            let _ = app.reconcile();
            terminal.draw(|frame| app.render(frame)).unwrap();
            times.push(started.elapsed().as_secs_f64() * 1000.0);
            assert!(app.cursor().is_some(), "{place}");
            let doc = &app.docs()[&key()];
            assert!(doc.preview().unwrap().stamp.ends_with(" partial"), "{place}: laid out whole");
            let laid = before.follow(doc.text().unwrap(), &Styles::terminal(true));
            assert!(!laid.whole && laid.is.len() <= BLOCKS, "{place}: laid out {} blocks", laid.is.len());
        }
        while app.docs()[&key()].buffer.as_ref().unwrap().can_undo() {
            press_with(app, KeyCode::Char('z'), KeyModifiers::CONTROL);
        }
        assert_eq!(&**app.docs()[&key()].text().unwrap(), text, "{place}");
        times.sort_by(f64::total_cmp);
        found.push((place, times[times.len() / 2], times[times.len() - 1]));
    }
    found
}

/// Acceptance 6, Speed 1. The limit is for the machines people type on. CI's
/// share their processors with other work, and this is a debug build beside
/// other tests, so there (`CI` is set) the times are only printed, and the
/// blocks laid out are what is held.
#[test]
fn a_typed_character_in_a_document_of_5000_lines_is_drawn_within_30_ms() {
    let text = long_document();
    assert_eq!(text.lines().count(), 5_001);
    let mut app = coloured();
    opened(&mut app, PATH, &text);
    let found = measure(&mut app, &text);
    for (place, median, worst) in &found {
        println!("{place}: median {median:.1} ms, worst {worst:.1} ms");
    }
    if std::env::var_os("CI").is_some() {
        return;
    }
    for (place, median, worst) in found {
        assert!(median <= 30.0, "{place}: a median of {median:.1} ms, the worst {worst:.1} ms");
    }
}
