//! CSV and TSV in Preview (spec 023, Data files 2 to 5): a table of the
//! first record as its header and the first 1000 records after it.
//!
//! The header row is `title` on `surface.strip`, its cells `text`, with a
//! one-cell gap in `divider` between columns. A column is as wide as its
//! widest shown cell, up to a third of the view; a longer cell is cut with
//! `…`. Every record is counted, so a table cut short ends with a notice
//! row in `text.muted` naming the rows shown and the file's total. The
//! table is one block whose sideways bar sits on the view's bottom row,
//! as Source's does, and each line keeps the bytes of the record it shows,
//! so the Preview caret, Copy, Find and Go to line work on it. Nothing
//! here changes the text: Source shows and edits the file as written.

use std::ops::Range;

use super::chrome;
use super::data::{self, Problem};
use super::fallback::grouped;
use super::glyphs::{GlyphSet, width as cells};
use super::markdown::{Block, Kind, Line, Piece, Rendered, Span};
use super::style::{Role, Styles};

/// The most records a table shows after its header (Data files 2).
pub const ROWS: usize = 1000;

/// What separates a table's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delimiter {
    Comma,
    Tab,
}

impl Delimiter {
    /// The delimiter a path's extension names.
    pub fn of(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let (_, extension) = name.rsplit_once('.')?;
        match extension.to_ascii_lowercase().as_str() {
            "csv" => Some(Self::Comma),
            "tsv" => Some(Self::Tab),
            _ => None,
        }
    }

    /// Its highlighting syntax and its name in words.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Comma => ("csv", "CSV"),
            Self::Tab => ("tsv", "TSV"),
        }
    }
}

/// One record: its fields and the bytes of the file it takes, its line
/// break left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Record {
    pub fields: Vec<String>,
    pub source: Range<usize>,
}

/// A table as read: its header, the records shown after it, and how many
/// records follow the header in all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub header: Option<Record>,
    pub rows: Vec<Record>,
    pub total: usize,
}

/// `text` read as a table: every record counted, the header and the first
/// [`ROWS`] after it kept. Rows may have different numbers of fields; a
/// CSV field may be quoted, a TSV field is as written.
pub fn read(text: &str, delimiter: Delimiter) -> Result<Table, Problem> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(match delimiter {
            Delimiter::Comma => b',',
            Delimiter::Tab => b'\t',
        })
        .quoting(delimiter == Delimiter::Comma)
        .from_reader(text.as_bytes());
    let mut record = csv::ByteRecord::new();
    // The kept records' fields and first bytes, then the first byte of the
    // record after them, where the last kept one ends.
    let mut kept: Vec<(Vec<String>, usize)> = Vec::new();
    let mut after = text.len();
    let mut count = 0_usize;
    loop {
        match reader.read_byte_record(&mut record) {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                let at = error.position().map_or(0, |position| byte(text, position.byte()));
                return Err(Problem::at(text, at, error.to_string()));
            }
        }
        let start = record.position().map_or(text.len(), |position| byte(text, position.byte()));
        if count <= ROWS {
            kept.push((record.iter().map(|field| String::from_utf8_lossy(field).into_owned()).collect(), start));
        } else if count == ROWS + 1 {
            after = start;
        }
        count += 1;
    }
    let ends: Vec<usize> = kept.iter().skip(1).map(|(_, start)| *start).chain([after]).collect();
    // A record's bytes leave out the line breaks before and after it: a
    // reader that ends a record at `\r` starts the next at its `\n`.
    let mut records = kept.into_iter().zip(ends).map(|((fields, start), end)| {
        let taken = text.get(start..end).unwrap_or("");
        let shown = taken.trim_start_matches(['\r', '\n']);
        let start = start + taken.len() - shown.len();
        Record { fields, source: start..start + shown.trim_end_matches(['\r', '\n']).len() }
    });
    let header = records.next();
    Ok(Table { header, rows: records.collect(), total: count.saturating_sub(1) })
}

/// A record's byte position as an offset into `text`.
fn byte(text: &str, at: u64) -> usize {
    usize::try_from(at).map_or(text.len(), |at| at.min(text.len()))
}

/// The notice row of a table showing `shown` of its `total` rows, none
/// when it shows them all (Data files 3).
pub fn notice(shown: usize, total: usize) -> Option<String> {
    let count = |n: usize| grouped(u64::try_from(n).unwrap_or(u64::MAX));
    (total > shown).then(|| format!("Showing {} of {} rows · Source shows all", count(shown), count(total)))
}

/// A field as one line of a cell: line breaks, tabs and other control
/// characters drawn as spaces.
fn one_line(field: &str) -> String {
    field.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// Each row's cells, every row as wide as the widest, cut to `room` cells
/// with `…`, and each column's width: its widest shown cell.
pub fn cells_of(records: &[&Record], room: usize, set: GlyphSet) -> (Vec<Vec<String>>, Vec<usize>) {
    let columns = records.iter().map(|record| record.fields.len()).max().unwrap_or(0);
    let shown: Vec<Vec<String>> = records
        .iter()
        .map(|record| {
            (0..columns)
                .map(|column| {
                    let cell = one_line(record.fields.get(column).map_or("", String::as_str));
                    if cells(&cell) > room { chrome::fit_end_text(&cell, room, set) } else { cell }
                })
                .collect()
        })
        .collect();
    let widths = (0..columns).map(|column| shown.iter().map(|row| cells(&row[column])).max().unwrap_or(0)).collect();
    (shown, widths)
}

/// `text` read as a `delimiter` table and laid out as Preview's lines at
/// `width` cells. A file that does not read gives its error's line and
/// column, then its source.
pub fn render(text: &str, delimiter: Delimiter, ascii: bool, width: u16, styles: &Styles) -> Rendered {
    let (hint, name) = delimiter.names();
    let mut out = Rendered {
        blocks: vec![Block { kind: Kind::Code(hint.into()), source: 0..text.len(), parent: None }],
        width,
        pinned: Some(0),
        ..Rendered::default()
    };
    match read(text, delimiter) {
        Ok(table) => lay_out(&mut out, &table, text.len(), ascii, styles),
        Err(problem) => {
            out.pinned = None;
            data::invalid(&mut out, text, (hint, name), &problem, styles);
        }
    }
    out
}

fn lay_out(out: &mut Rendered, table: &Table, length: usize, ascii: bool, styles: &Styles) {
    let set = if ascii { GlyphSet::Ascii } else { GlyphSet::Unicode };
    let room = (usize::from(out.width) / 3).max(1);
    let records: Vec<&Record> = table.header.iter().chain(&table.rows).collect();
    let (shown, widths) = cells_of(&records, room, set);
    let gap = if ascii { "|" } else { "│" };
    let strip = styles.ground(Role::SurfaceStrip);
    for (index, (record, row)) in records.iter().zip(shown).enumerate() {
        // The header's whole row is on the strip, to the table's width.
        let head = index == 0;
        let (style, divider) = if head {
            (styles.of(Role::Title).patch(strip), styles.of(Role::Divider).patch(strip))
        } else {
            (styles.of(Role::Text), styles.of(Role::Divider))
        };
        let mut spans = Vec::new();
        let last = widths.len().saturating_sub(1);
        for (column, cell) in row.into_iter().enumerate() {
            if column > 0 {
                spans.push(Span { text: gap.into(), style: divider, source: None });
            }
            let pad = widths[column].saturating_sub(cells(&cell));
            spans.push(Span { text: cell, style, source: None });
            if pad > 0 && (head || column < last) {
                spans.push(Span { text: " ".repeat(pad), style, source: None });
            }
        }
        // The line shows its record's bytes: from its first span to its last.
        if let Some(first) = spans.first_mut() {
            first.source = Some(record.source.clone());
        }
        if spans.len() > 1
            && let Some(end) = spans.last_mut()
        {
            end.source = Some(record.source.end..record.source.end);
        }
        out.pieces.push(Piece::Line(Line { spans, block: Some(0) }));
    }
    if let Some(said) = notice(table.rows.len(), table.total) {
        // It stands for the records not shown, so Go to line past the
        // table lands on it.
        let from = table.rows.last().map_or(0, |record| record.source.end);
        let span = Span { text: said, style: styles.of(Role::TextMuted), source: Some(from..length) };
        out.pieces.push(Piece::Line(Line { spans: vec![span], block: Some(0) }));
    }
}

#[cfg(test)]
mod tests;
