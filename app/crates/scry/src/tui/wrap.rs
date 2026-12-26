//! Word wrap in Source: the rows each line of a text takes at a width.
//!
//! A [`Rows`] is made for one generation of a document and one width. A row
//! is a range of bytes of its line, so what is on it can be drawn, clicked
//! and selected without counting cells from the line's start. A line breaks
//! after a run of blanks, or inside a word wider than a row; a blank may
//! take the one cell kept free at the right, where the cursor also stands
//! at a full row's end. Nothing here changes the text.

use std::ops::Range;

use super::buffer::{Buffer, Motion, columns};

/// One row: its line, and the bytes of the line it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    pub bytes: Range<usize>,
    /// The row is its line's last.
    pub last: bool,
}

/// The rows of a text.
#[derive(Debug)]
pub struct Rows {
    /// The generation of the text, and the width, they were made for.
    pub made: (u64, usize),
    pub rows: Vec<Row>,
}

/// Cells a character adds to a row. An emoji's variation selector widens
/// the character before it.
fn cells(c: char) -> usize {
    match c {
        // Most text, without measuring it.
        ' '..='~' | '\u{FE0F}' => 1,
        _ => columns(c.encode_utf8(&mut [0; 4])),
    }
}

/// The bytes of `line` on each of its rows, at least one.
fn break_line(line: &str, width: usize) -> Vec<Range<usize>> {
    let room = width.saturating_sub(1).max(1);
    let mut rows = Vec::new();
    let (mut from, mut used) = (0, 0);
    // The last place to break after a blank, and the cells up to it.
    let mut blank: Option<(usize, usize)> = None;
    for (at, c) in line.char_indices() {
        let size = cells(c);
        let most = if c.is_whitespace() { width } else { room };
        if size > 0 && used + size > most && at > from {
            let (to, before) = blank.unwrap_or((at, used));
            rows.push(from..to);
            (from, used, blank) = (to, used - before, None);
        }
        used += size;
        if c.is_whitespace() {
            blank = Some((at + c.len_utf8(), used));
        }
    }
    rows.push(from..line.len());
    rows
}

impl Rows {
    pub fn new(lines: impl Iterator<Item = String>, made: (u64, usize)) -> Self {
        Self::numbered(lines.enumerate(), made)
    }

    /// The rows of some lines of a text, for one use: they are of no
    /// generation.
    pub fn part(buffer: &Buffer, lines: Range<usize>, width: usize) -> Self {
        Self::numbered(lines.map(|line| (line, buffer.line(line))), (0, width))
    }

    fn numbered(lines: impl Iterator<Item = (usize, String)>, made: (u64, usize)) -> Self {
        let mut rows = Vec::new();
        for (line, text) in lines {
            let parts = break_line(&text, made.1);
            let count = parts.len();
            rows.extend(parts.into_iter().enumerate().map(|(at, bytes)| Row { line, bytes, last: at + 1 == count }));
        }
        if rows.is_empty() {
            rows.push(Row { line: 0, bytes: 0..0, last: true });
        }
        Self { made, rows }
    }

    /// A row, the last for one past the end.
    pub fn row(&self, row: usize) -> &Row {
        &self.rows[row.min(self.rows.len() - 1)]
    }

    /// The row a byte of a line is on; the one it starts, between two.
    pub fn row_of(&self, line: usize, byte: usize) -> usize {
        self.rows.partition_point(|row| (row.line, row.bytes.start) <= (line, byte)).saturating_sub(1)
    }

    /// The row the cursor is on, and its column there.
    pub fn cursor(&self, buffer: &Buffer) -> (usize, usize) {
        self.place(buffer, buffer.cursor())
    }

    /// The row an offset in the text is on, and its column there.
    pub fn place(&self, buffer: &Buffer, offset: usize) -> (usize, usize) {
        let (line, _) = buffer.position(offset);
        let byte = offset - buffer.line_start(line);
        let row = self.row_of(line, byte);
        let start = self.row(row).bytes.start;
        (row, columns(buffer.line(line).get(start..byte).unwrap_or_default()))
    }

    /// The offset in the text at a column of a row, kept on the row: right
    /// of a row that its line goes on from is before its last character,
    /// as the place after it is the next row's start.
    pub fn offset_at(&self, buffer: &Buffer, row: usize, column: usize) -> usize {
        let Row { line, bytes, last } = self.row(row);
        let start = buffer.line_start(*line) + bytes.start;
        let text = buffer.line(*line);
        let text = text.get(bytes.clone()).unwrap_or_default();
        let ends = text.char_indices().map(|(at, _)| at).chain(last.then_some(text.len()));
        start + ends.take_while(|at| columns(&text[..*at]) <= column).last().unwrap_or(0)
    }

    /// Where a motion that goes by rows takes the cursor, and the column
    /// that up and down keep to; none for a motion that does not. Home and
    /// End go to the row's ends, and from there to the line's.
    pub fn motion(&self, buffer: &Buffer, motion: Motion) -> Option<(usize, Option<usize>)> {
        let (row, column) = self.cursor(buffer);
        let to = match motion {
            Motion::Up(rows) => row.saturating_sub(rows),
            Motion::Down(rows) => (row + rows).min(self.rows.len() - 1),
            Motion::Home | Motion::End => {
                let edge = if matches!(motion, Motion::Home) { 0 } else { usize::MAX };
                let offset = self.offset_at(buffer, row, edge);
                // At the row's end already: the line's own motion.
                return (offset != buffer.cursor()).then_some((offset, None));
            }
            _ => return None,
        };
        let goal = buffer.goal().unwrap_or(column);
        Some((self.offset_at(buffer, to, goal), Some(goal)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(line: &str, width: usize) -> Vec<&str> {
        break_line(line, width).into_iter().map(|bytes| &line[bytes]).collect()
    }

    #[test]
    fn a_line_breaks_after_blanks_and_inside_a_word_wider_than_a_row() {
        assert_eq!(parts("", 10), [""]);
        assert_eq!(parts("one two", 10), ["one two"]);
        // Nine cells of text, the tenth for the blank or the cursor.
        assert_eq!(parts("four fives and", 10), ["four ", "fives and"]);
        assert_eq!(parts("four five and", 10), ["four five ", "and"]);
        assert_eq!(parts("abcdefghijklmnop q", 10), ["abcdefghi", "jklmnop q"]);
        // Wide characters are never cut, and a mark stays with its letter.
        assert_eq!(parts("語語語語語", 6), ["語語", "語語", "語"]);
        assert_eq!(parts("abcde\u{301}f", 6), ["abcde\u{301}", "f"]);
        // Every byte is on one row, whatever the width.
        let line = "a\tb  ⚠️ wide 語 text-with-a-long-word    and blanks   ";
        for width in 1..60 {
            assert_eq!(parts(line, width).concat(), line, "at {width}");
        }
    }

    #[test]
    fn a_column_right_of_a_row_stays_on_it_and_every_offset_is_on_its_own_row() {
        let text = "four five and more\n\nlast";
        let buffer = Buffer::new(text);
        let rows = Rows::new((0..buffer.lines()).map(|line| buffer.line(line)), (0, 10));
        assert_eq!(rows.rows.len(), 4);
        assert_eq!(rows.offset_at(&buffer, 0, 99), 9, "before the blank the row ends with");
        assert_eq!(rows.offset_at(&buffer, 1, 99), 18, "the line's end");
        assert_eq!(rows.offset_at(&buffer, 99, 99), text.len());
        for offset in 0..=text.len() {
            let mut buffer = Buffer::new(text);
            buffer.set_cursor(offset);
            let (row, column) = rows.cursor(&buffer);
            assert_eq!(rows.offset_at(&buffer, row, column), offset);
        }
    }
}
