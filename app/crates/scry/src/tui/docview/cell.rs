//! Typing in a table's cell in Edit (024 What opens 4): the change stays
//! within the cell. A `|` is written `\|`, a line break as a blank, and
//! deleting stops at the cell's edges, so the pipes and the blanks around
//! its text stay as they are. Only a cell emptied where its row has no pipe
//! beside it gets one, without which it would be no cell.
//!
//! A selection that reaches out of the cell is one of source: what replaces
//! or deletes it does so as in Source.

use std::ops::Range;

use super::super::buffer::Buffer;
use super::live::cells::{OpenCell, in_pipe};

/// The selection, when the change to make is one of source.
fn beyond(cell: &OpenCell, buffer: &Buffer) -> bool {
    let within = &cell.written.within;
    buffer.selection().is_some_and(|range| range.start < within.start || range.end > within.end)
}

/// Whether a `\` before `at` would take what is there for its own: the
/// cell's closing pipe, or in the head without one the line's break, with
/// either of which the table is no more.
fn taken(cell: &OpenCell, text: &str, at: usize) -> bool {
    let rest = &text[at..];
    rest.starts_with('|') || cell.head && (rest.is_empty() || rest.starts_with(['\n', '\r']))
}

/// A range of a cell with both marks of an escaped pipe, when it has only
/// the first: the pipe left would end the cell.
fn whole(text: &str, range: Range<usize>) -> Range<usize> {
    if !range.is_empty() && in_pipe(text, range.end) { range.start..range.end + 1 } else { range }
}

/// Puts `with` in place of a range of the cell when that leaves it blank and
/// a pipe is missing that a blank cell needs to be one, and adds that pipe
/// in the same step: before the first cell, or the row's next would take its
/// place, and after the last in the head or in a row with no other, which
/// would be a cell or a row fewer. False, with nothing changed, otherwise.
fn blanked(cell: &OpenCell, buffer: &mut Buffer, range: &Range<usize>, with: &str) -> bool {
    let text = buffer.text().clone();
    let within = &cell.written.within;
    let (before, after) = (&text[within.start..range.start], &text[range.end..within.end]);
    let blank = |part: &str| part.chars().all(|c| matches!(c, ' ' | '\t'));
    let first = cell.column == 0;
    let opens = first && !text[..within.start].ends_with('|');
    let closes = (first || cell.head) && !text[within.end..].starts_with('|');
    if !(blank(before) && blank(with) && blank(after) && (opens || closes)) {
        return false;
    }
    let (open, close) = (if opens { "|" } else { "" }, if closes { "|" } else { "" });
    let cursor = range.start + open.len() + with.len();
    buffer.replace(within.clone(), &format!("{open}{before}{with}{after}{close}"), Some(cursor)).is_some()
}

/// The text as written in a cell after `before`.
fn escaped(text: &str, before: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '|' if out.chars().next_back().or_else(|| before.chars().next_back()) != Some('\\') => out.push_str("\\|"),
            // Each of these ends a line of the text.
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Types or pastes text, its lines ending in LF, at the cursor; false when
/// nothing changes. A blank typed before the cell's text is none of it, and
/// is left out.
pub fn insert(cell: &OpenCell, buffer: &mut Buffer, text: &str) -> bool {
    if beyond(cell, buffer) {
        buffer.insert(&text.replace('\n', buffer.newline()));
        return true;
    }
    let selected = buffer.selection();
    if selected.is_none() && buffer.cursor() != cell.caret {
        buffer.set_cursor(cell.caret);
    }
    let now = buffer.text().clone();
    let range = whole(&now, selected.clone().unwrap_or(cell.caret..cell.caret));
    if text == " " && selected.is_none() && cell.caret <= cell.written.text.start {
        return false;
    }
    let mut with = escaped(text, &now[..range.start]);
    if blanked(cell, buffer, &range, &with) {
        return true;
    }
    if with.ends_with('\\') && taken(cell, &now, range.end) {
        // A blank keeps it from taking the pipe after it.
        let cursor = range.start + with.len();
        with.push(' ');
        return buffer.replace(range, &with, Some(cursor)).is_some();
    }
    if selected.is_some_and(|selected| selected != range) {
        buffer.select(range);
    }
    buffer.insert(&with);
    true
}

/// Backspace, or Delete going `forward`; false at the cell's edge.
pub fn remove(cell: &OpenCell, buffer: &mut Buffer, forward: bool) -> bool {
    let take = |buffer: &mut Buffer| if forward { buffer.delete() } else { buffer.backspace() };
    if beyond(cell, buffer) {
        return take(buffer);
    }
    let text = buffer.text().clone();
    let at = cell.caret;
    let range = if let Some(range) = buffer.selection() {
        whole(&text, range)
    } else if forward {
        let Some(c) = text[at..cell.written.text.end.max(at)].chars().next() else { return false };
        let end = at + c.len_utf8();
        at..if in_pipe(&text, end) { end + 1 } else { end }
    } else {
        if at <= cell.written.text.start {
            return false;
        }
        let Some(c) = text[..at].chars().next_back() else { return false };
        let start = at - c.len_utf8();
        if in_pipe(&text, start) { start - 1..at } else { start..at }
    };
    if blanked(cell, buffer, &range, "") {
        return true;
    }
    if text[..range.start].ends_with('\\') && taken(cell, &text, range.end) {
        return text[range.clone()] != *" " && buffer.replace(range.clone(), " ", Some(range.start)).is_some();
    }
    if buffer.selection().is_none() {
        if range.len() > 1 && text[range.clone()] == *"\\|" {
            return buffer.replace(range.clone(), "", Some(range.start)).is_some();
        }
        if buffer.cursor() != at {
            buffer.set_cursor(at);
        }
    } else if buffer.selection().as_ref() != Some(&range) {
        buffer.select(range);
    }
    take(buffer)
}

#[cfg(test)]
mod tests {
    use super::super::super::document::Document;
    use super::super::super::markdown::render;
    use super::super::super::style::Styles;
    use super::super::live::Live;
    use super::*;

    enum Key {
        Text(&'static str),
        Back,
        Delete,
    }
    use Key::{Back, Delete, Text};

    /// A row's text once keys are pressed in it, the cursor before and after
    /// as `^`, with every row as many cells as before.
    fn after(row: &str, keys: &[Key]) -> String {
        const HEAD: &str = "| a | b |\n|---|---|\n";
        let (start, end) = row.split_once('^').expect("a cursor");
        let mut buffer = Buffer::new(&format!("{HEAD}{start}{end}\n| x | y |\n"));
        buffer.set_cursor(HEAD.len() + start.len());
        for key in keys {
            let rendered = render(buffer.text(), 60, &Styles::terminal(false));
            let rows = Document::new('/').rows(&rendered);
            let cell = Live::new(&rendered, &rows, &buffer, 60, true).cell().cloned().expect("a cell");
            match key {
                Text(text) => insert(&cell, &mut buffer, text),
                Back => remove(&cell, &mut buffer, false),
                Delete => remove(&cell, &mut buffer, true),
            };
        }
        let text = buffer.text().to_string();
        let row = text.strip_prefix(HEAD).and_then(|text| text.strip_suffix("\n| x | y |\n")).expect("other rows stay");
        let at = buffer.cursor() - HEAD.len();
        format!("{}^{}", &row[..at], &row[at..])
    }

    #[test]
    fn a_pipe_a_line_break_and_a_backslash_stay_in_the_cell() {
        for (row, text, now) in [
            ("|  one^  |2|", "|", "|  one\\|^  |2|"),
            ("| one | tw^o |", "|x|", "| one | tw\\|x\\|^o |"),
            ("| a\\^ | b |", "|", "| a\\|^ | b |"),
            ("| a^ | b |", "x\\|y|z", "| ax\\|y\\|z^ | b |"),
            ("| a^ | b |", "x\r\ny\n\nz\rw", "| ax y  z w^ | b |"),
            ("|a^|b|", "\\", "|a\\^ |b|"),
            ("|a^|b|", "x\\", "|ax\\^ |b|"),
            // Between the two marks of a pipe: before both.
            ("| a\\^| | b |", "x", "| ax^\\| | b |"),
        ] {
            assert_eq!(after(row, &[Text(text)]), now, "{text:?} in {row:?}");
        }
    }

    #[test]
    fn typing_starts_in_the_cell_wherever_the_cursor_is_on_its_line() {
        for (row, now) in [
            ("^| a | b |", "| x^a | b |"),
            ("|^  a | b |", "|x^  a | b |"),
            ("| a | b |^", "| a | bx^ |"),
            ("| a |  ^|", "| a |  x^|"),
            ("| a |^|", "| a |x^|"),
            ("| a |^", "| a |x^"),
            ("| a | b | c |^", "| a | b | cx^ |"),
            ("a | b^", "a | bx^"),
        ] {
            assert_eq!(after(row, &[Text("x")]), now, "{row:?}");
        }
        // A blank is part of a cell only after its text.
        assert_eq!(after("|  ^a | b |", &[Text(" ")]), "|  ^a | b |");
        assert_eq!(after("| ^ | b |", &[Text(" "), Text("a"), Text(" "), Text("b")]), "| a b^ | b |");
    }

    #[test]
    fn deleting_stops_at_the_cells_edges_and_takes_an_escaped_pipe_whole() {
        for (row, keys, now) in [
            ("|  a^  | b |", vec![Back, Back, Back], "|  ^  | b |"),
            ("|  ^ab  | b |", vec![Delete, Delete, Delete], "|  ^  | b |"),
            ("| a | ^ |", vec![Back, Delete], "| a | ^ |"),
            ("| a |^|", vec![Back, Delete], "| a |^|"),
            ("| a |^", vec![Back, Delete], "| a |^"),
            ("| a^ | b |", vec![Text(" "), Back], "| a^ | b |"),
            ("| a\\|^b | c |", vec![Back], "| a^b | c |"),
            ("| a^\\|b | c |", vec![Delete], "| a^b | c |"),
            ("| a\\^|b | c |", vec![Back], "| ^\\|b | c |"),
            // The `\` left would take the pipe after it.
            ("|a\\x^|c|", vec![Back, Back], "|a^ |c|"),
        ] {
            assert_eq!(after(row, &keys), now, "{row:?}");
        }
    }
}
