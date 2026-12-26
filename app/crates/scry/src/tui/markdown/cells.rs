//! The cells of a Markdown table's lines: where each is written and where
//! it is drawn.
//!
//! A row's text is cut at each `|` that no `\` is before, as the parser
//! cuts it. A row may have fewer cells than the head, which the layout draws
//! empty, or more, which it does not draw: these are taken as part of its
//! last column's cell, so all that is written is in some cell.

use std::ops::Range;

/// A cell of a line of a table, as wide as its column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Its first column on the line, and how many it takes, in cells.
    pub at: usize,
    pub width: usize,
    /// The line's spans that are its text; the span after them fills its
    /// column.
    pub spans: Range<usize>,
    /// Where it is in the document; none where the row ends before it.
    pub written: Option<Written>,
}

/// A cell's bytes in the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// All between its pipes.
    pub within: Range<usize>,
    /// Its text, without the blanks around it; in a blank cell the place
    /// after its first blank, where text is typed.
    pub text: Range<usize>,
}

const BLANK: [char; 2] = [' ', '\t'];

impl Written {
    fn new(text: &str, within: Range<usize>) -> Self {
        let inner = &text[within.clone()];
        let start = within.start + inner.len() - inner.trim_start_matches(BLANK).len();
        let text = if start == within.end {
            let at = within.start + usize::from(!inner.is_empty());
            at..at
        } else {
            start..start + inner.trim_matches(BLANK).len()
        };
        Self { within, text }
    }
}

/// The cells written on the line of `text` that starts at `start`, past the
/// marks of the blocks it is in, for each of `columns`.
pub(super) fn written(text: &str, start: usize, columns: usize) -> Vec<Option<Written>> {
    let line = &text[start..];
    let line = &line[..line.find(['\n', '\r']).unwrap_or(line.len())];
    let end = start + line.len();
    let blank = |part: &Range<usize>| text[part.clone()].trim_matches(BLANK).is_empty();
    // The parts between pipes, the one before a first pipe left out, and
    // that after the last, which is a cell only when there is text in it or
    // it stands where the head has one more.
    let mut parts: Vec<Range<usize>> = Vec::new();
    let mut from = start;
    for (at, _) in line.match_indices('|') {
        if at > 0 && line.as_bytes()[at - 1] == b'\\' {
            continue;
        }
        let part = from..start + at;
        if !(from == start && blank(&part)) {
            parts.push(part);
        }
        from = start + at + 1;
    }
    let last = from..end;
    if !blank(&last) || from > start && parts.len() < columns {
        parts.push(last);
    }
    // What is past the head's last column.
    let more = parts.get(columns..).unwrap_or_default().iter().rfind(|part| !blank(part)).map(|part| part.end);
    if let (Some(more), Some(column)) = (more, columns.checked_sub(1)) {
        parts[column].end = more;
    }
    parts.truncate(columns);
    let mut found: Vec<Option<Written>> = parts.into_iter().map(|part| Some(Written::new(text, part))).collect();
    found.resize(columns, None);
    found
}

#[cfg(test)]
mod tests {
    use super::super::super::style::Styles;
    use super::super::{Line, Piece, render};
    use super::*;

    /// The lines of the first table of a text.
    fn table(text: &str) -> Vec<Line> {
        let rendered = render(text, 40, &Styles::terminal(false));
        let lines = rendered.pieces.into_iter().filter_map(|piece| match piece {
            Piece::Line(line) if !line.cells.is_empty() => Some(line),
            _ => None,
        });
        lines.collect()
    }

    /// Each cell's text, and all between its pipes; `-` where none is written.
    fn cells<'a>(text: &'a str, line: &Line) -> Vec<(&'a str, &'a str)> {
        let written = |cell: &Cell| {
            let written = cell.written.as_ref()?;
            Some((&text[written.text.clone()], &text[written.within.clone()]))
        };
        line.cells.iter().map(|cell| written(cell).unwrap_or(("-", "-"))).collect()
    }

    #[test]
    fn each_cell_keeps_where_it_is_written_empty_and_missing_ones_too() {
        for (before, newline) in [("", "\n"), ("", "\r\n"), ("> ", "\n"), ("- a\n\n  ", "\n")] {
            let again = if before.starts_with('-') { "  " } else { before };
            let text = [
                format!("{before}| head | **b** \\| c |  |"),
                format!("{again}|:-:|---| - |"),
                format!("{again}|  `x\\|y` |   ||"),
                format!("{again}one | two"),
                format!("{again}| one |"),
                format!("{again}| 1 | 2 | 3 | 4 | |"),
            ]
            .join(newline);
            let lines = table(&text);
            let expected = [
                vec![("head", " head "), ("**b** \\| c", " **b** \\| c "), ("", "  ")],
                vec![(":-:", ":-:"), ("---", "---"), ("-", " - ")],
                vec![("`x\\|y`", "  `x\\|y` "), ("", "   "), ("", "")],
                vec![("one", "one "), ("two", " two"), ("-", "-")],
                vec![("one", " one "), ("", ""), ("-", "-")],
                vec![("1", " 1 "), ("2", " 2 "), ("3 | 4", " 3 | 4 ")],
            ];
            assert_eq!(lines.iter().map(|line| cells(&text, line)).collect::<Vec<_>>(), expected, "{text:?}");
            // Text typed in a blank cell goes after its first blank.
            let blank = lines[2].cells[1].written.clone().unwrap();
            assert_eq!(blank.text, blank.within.start + 1..blank.within.start + 1);
        }
    }

    #[test]
    fn a_cell_says_where_it_is_drawn() {
        let text = "> | head | b |\n> |---|---|\n> | \u{8a9e} x | |\n> | |\n";
        let lines = table(text);
        for line in &lines {
            let places: Vec<(usize, usize)> = line.cells.iter().map(|cell| (cell.at, cell.width)).collect();
            assert_eq!(places, [(2, 4), (9, 1)], "{line:?}");
        }
        let drawn = |row: usize, column: usize| -> String {
            let spans = &lines[row].spans[lines[row].cells[column].spans.clone()];
            spans.iter().map(|span| span.text.as_str()).collect()
        };
        assert_eq!((drawn(0, 0).as_str(), drawn(0, 1).as_str()), ("head", "b"));
        assert_eq!((drawn(1, 0).as_str(), drawn(2, 0).as_str(), drawn(2, 1).as_str()), ("────", "\u{8a9e} x", ""));
        // An empty cell has a span, for the place it is written at.
        let empty = &lines[2].spans[lines[2].cells[1].spans.clone()];
        let at = lines[2].cells[1].written.clone().unwrap().text;
        assert_eq!(empty.iter().map(|span| span.source.clone()).collect::<Vec<_>>(), [Some(at)]);
    }
}
