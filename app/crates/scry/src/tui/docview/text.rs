//! The text a Preview or Diff shows, as a read-only [`Buffer`] its cursor
//! and selection move through with Source's own motions (020 Selection 5).
//!
//! Preview's text has one line per piece of the layout: a laid-out line's
//! text, or for an image or diagram one character ([`VISUAL`]), so a visual
//! is passed over and selected whole whatever rows it takes on screen. A
//! line's index is so its piece's index; the rows a piece takes come from
//! [`Document::rows`]. Diff's text is the patch's lines as shown.
//!
//! The caret is made again whenever the layout or patch it was made from
//! changes; a new Preview layout puts the cursor and selection back at the
//! source bytes they were on (`Document::recaret`). Copying turns the
//! selected text into what the view shows without Markdown markers: a
//! table cell by cell, separated by tabs; an image as its alt text; Copy
//! as Markdown takes the source lines behind the selection instead.

use std::ops::Range;

use super::super::buffer::{Buffer, columns};
use super::super::document::{Document, Presentation, Row, Slot, visual_key};
use super::super::markdown::{Embed, Kind, Line, Piece, Rendered};

/// What an image or diagram is in Preview's text: one character.
pub const VISUAL: char = '\u{FFFC}';

/// A table's column separator, as the layout draws it.
const SEPARATOR: &str = " │ ";

fn piece_text(piece: &Piece) -> String {
    match piece {
        Piece::Line(line) => line.text().replace('\n', " "),
        Piece::Visual(_) => VISUAL.to_string(),
    }
}

/// Preview's text: each piece's on a line of its own.
pub fn preview_text(rendered: &Rendered) -> String {
    rendered.pieces.iter().map(piece_text).collect::<Vec<_>>().join("\n")
}

/// The text drawn in place of each image or diagram not shown as a
/// picture (graphics off, none in the terminal, or not drawn yet): the
/// range of its one [`VISUAL`] character in Preview's text, and its
/// stand-in lines, which Find matches as the visual (020 Phase 12).
pub fn stand_ins(doc: &Document) -> Vec<(Range<usize>, String)> {
    let Some(rendered) = doc.rendered() else { return Vec::new() };
    let mut offset = 0;
    let mut found = Vec::new();
    for piece in &rendered.pieces {
        match piece {
            Piece::Line(line) => offset += line.spans.iter().map(|span| span.text.len()).sum::<usize>(),
            Piece::Visual(visual) => {
                let pictured = matches!(doc.pictures.get(&visual_key(&visual.embed)), Some((_, Slot::Ready(_))));
                if !pictured && !visual.fallback.is_empty() {
                    let text = visual.fallback.iter().map(Line::text).collect::<Vec<_>>().join("\n");
                    found.push((offset..offset + VISUAL.len_utf8(), text));
                }
                offset += VISUAL.len_utf8();
            }
        }
        // The line break after each piece's line.
        offset += 1;
    }
    found
}

/// Diff's text: the patch's lines, as drawn.
pub fn diff_text(patch: &str) -> String {
    patch.lines().collect::<Vec<_>>().join("\n")
}

/// Preview's caret, made from the current layout when it changed.
pub fn preview(doc: &mut Document) -> Option<&mut Buffer> {
    let made = doc.preview.as_ref()?;
    let Ok(rendered) = &made.value else { return None };
    if doc.preview_caret.as_ref().is_none_or(|(stamp, _)| *stamp != made.stamp) {
        doc.preview_caret = Some((made.stamp.clone(), Buffer::new(&preview_text(rendered))));
    }
    doc.preview_caret.as_mut().map(|(_, buffer)| buffer)
}

/// Diff's caret, made from the patch read when it changed.
pub fn diff(doc: &mut Document) -> Option<&mut Buffer> {
    let made = doc.patch.as_ref()?;
    let Ok(patch) = &made.value else { return None };
    if doc.diff_caret.as_ref().is_none_or(|(stamp, _)| *stamp != made.stamp) {
        doc.diff_caret = Some((made.stamp.clone(), Buffer::new(&diff_text(&patch.text))));
    }
    doc.diff_caret.as_mut().map(|(_, buffer)| buffer)
}

/// The buffer a presentation's cursor moves through: Source's own, or
/// Preview's or Diff's caret.
pub fn caret(doc: &mut Document, presentation: Presentation) -> Option<&mut Buffer> {
    match presentation {
        Presentation::Source => doc.buffer.as_mut(),
        Presentation::Preview => preview(doc),
        Presentation::Diff => diff(doc),
    }
}

/// A presentation's caret as it is, when it still fits what the view
/// shows; none before it is made again.
pub fn current(doc: &Document, presentation: Presentation) -> Option<&Buffer> {
    match presentation {
        Presentation::Source => doc.buffer.as_ref(),
        Presentation::Preview => {
            let stamp = &doc.preview.as_ref().filter(|made| made.value.is_ok())?.stamp;
            doc.preview_caret.as_ref().filter(|(made, _)| made == stamp).map(|(_, buffer)| buffer)
        }
        Presentation::Diff => {
            let stamp = &doc.patch.as_ref().filter(|made| made.value.is_ok())?.stamp;
            doc.diff_caret.as_ref().filter(|(made, _)| made == stamp).map(|(_, buffer)| buffer)
        }
    }
}

/// The view row a Preview line (a piece) starts at; a bar is never one.
pub fn row_of(rows: &[Row], piece: usize) -> Option<usize> {
    rows.iter().position(|row| row.piece() == piece && !matches!(row, Row::Bar { .. }))
}

/// The Preview line (a piece) a view row shows.
pub fn line_of(rows: &[Row], row: usize) -> usize {
    rows.get(row).or_else(|| rows.last()).map_or(0, Row::piece)
}

/// Where a source byte shows in Preview's text: its line, and its column
/// in cells when a span shows it, else the line's start.
pub fn spot(rendered: &Rendered, offset: usize) -> (usize, usize) {
    let Some(piece) = rendered.piece_at(offset).or_else(|| rendered.pieces.len().checked_sub(1)) else {
        return (0, 0);
    };
    let Some(Piece::Line(line)) = rendered.pieces.get(piece) else { return (piece, 0) };
    let mut column = 0;
    let mut before = false;
    for span in &line.spans {
        if let Some(source) = span.source.as_ref().filter(|source| source.contains(&offset)) {
            if span.exact {
                let into = span.text.get(..offset - source.start).unwrap_or("");
                return (piece, column + columns(into));
            }
            // Drawn otherwise than written, such as a line break as a space.
            // A line whose first span stands for all of it starts there.
            if before {
                return (piece, column);
            }
        }
        before |= span.source.is_some();
        column += columns(&span.text);
    }
    (piece, 0)
}

/// The source byte at a Preview text offset: within a span that shows
/// its bytes exactly, the byte under it; else where its piece starts.
pub fn source_at(rendered: &Rendered, buffer: &Buffer, offset: usize) -> Option<usize> {
    let (piece, column) = buffer.position(offset);
    let start = rendered.offset_of(piece);
    let Some(Piece::Line(line)) = rendered.pieces.get(piece) else { return start };
    let mut at = 0;
    for span in &line.spans {
        let width = columns(&span.text);
        if column < at + width || width == 0 && column == at {
            if let Some(source) = span.exact() {
                let mut into = 0;
                let mut used = 0;
                for c in span.text.chars() {
                    if at + used >= column {
                        break;
                    }
                    used += columns(c.encode_utf8(&mut [0; 4]));
                    into += c.len_utf8();
                }
                return Some(source.start + into);
            }
            return span.source.as_ref().map(|source| source.start).or(start);
        }
        at += width;
    }
    line.source().map(|source| source.end).or(start)
}

/// The cells of a table's line, as byte ranges of its text; none for the
/// rule under its head, which has no cells.
pub fn cells(line: &Line) -> Option<Vec<Range<usize>>> {
    if line.spans.iter().all(|span| span.source.is_none()) && line.text().contains('─') {
        return None;
    }
    let mut found = Vec::new();
    let (mut start, mut at) = (0, 0);
    for span in &line.spans {
        if span.source.is_none() && span.text == SEPARATOR {
            found.push(start..at);
            start = at + span.text.len();
        }
        at += span.text.len();
    }
    found.push(start..at);
    Some(found)
}

fn in_table(rendered: &Rendered, line: &Line) -> bool {
    line.block.and_then(|block| rendered.blocks.get(block)).is_some_and(|block| block.kind == Kind::Table)
}

/// The columns of a Preview line the selection covers, from and to, a
/// table's widened to whole cells; none when it covers none of it.
pub fn selected_columns(rendered: &Rendered, buffer: &Buffer, piece: usize) -> Option<(usize, usize)> {
    let (from, to) = super::selected_cells(buffer, piece)?;
    let Some(Piece::Line(line)) = rendered.pieces.get(piece) else { return Some((from, to)) };
    if !in_table(rendered, line) {
        return Some((from, to));
    }
    let text = line.text();
    let column = |byte: usize| columns(text.get(..byte).unwrap_or(&text));
    let touched: Vec<(usize, usize)> = cells(line)?
        .into_iter()
        .map(|cell| (column(cell.start), column(cell.end)))
        .filter(|(start, end)| *start < to && *end > from)
        .collect();
    let first = touched.first()?.0;
    let last = touched.last()?.1;
    Some((first, last))
}

/// Whether the selection takes the visual on a Preview line.
pub fn visual_selected(buffer: &Buffer, piece: usize) -> bool {
    let start = buffer.line_start(piece);
    buffer.selection().is_some_and(|range| range.start <= start && range.end >= start + VISUAL.len_utf8())
}

/// What a line shows of `bytes` (a byte range of its text) as copied: a
/// line's text after the bullets, quote bars and indents drawn before it;
/// a table's touched cells separated by tabs; a visual's alt text or
/// diagram source. None for a table's rule.
fn copied(rendered: &Rendered, piece: &Piece, bytes: Range<usize>) -> Option<String> {
    let line = match piece {
        Piece::Visual(visual) => {
            if bytes.is_empty() {
                return Some(String::new());
            }
            return Some(match &visual.embed {
                Embed::Image { alt, dest } => {
                    if alt.is_empty() {
                        dest.clone()
                    } else {
                        alt.clone()
                    }
                }
                Embed::Mermaid { source } => source.trim_end().to_string(),
            });
        }
        Piece::Line(line) => line,
    };
    let text = line.text();
    if in_table(rendered, line) {
        let touched: Vec<String> = cells(line)?
            .into_iter()
            .filter(|cell| cell.start < bytes.end && cell.end > bytes.start)
            .map(|cell| text.get(cell).unwrap_or("").trim().to_string())
            .collect();
        return Some(touched.join("\t"));
    }
    // Leading spans with no source are drawn decoration, when the line
    // shows any text of the document at all.
    let decoration = if line.spans.iter().any(|span| span.source.is_some()) {
        line.spans.iter().take_while(|span| span.source.is_none()).map(|span| span.text.len()).sum()
    } else {
        0
    };
    let (from, to) = (bytes.start.max(decoration), bytes.end.max(decoration));
    Some(text.get(from..to).unwrap_or("").to_string())
}

/// Whether a block's lines wrap one paragraph, so copied lines of it join
/// with a space rather than a line break.
fn prose(rendered: &Rendered, block: Option<usize>) -> bool {
    let kind = block.and_then(|block| rendered.blocks.get(block)).map(|block| &block.kind);
    matches!(kind, Some(Kind::Heading(_) | Kind::Paragraph | Kind::Quote | Kind::Item | Kind::Task { .. }))
}

/// Each Preview line the selection touches, with the bytes of its text
/// it takes.
fn selected_lines(buffer: &Buffer) -> Vec<(usize, Range<usize>)> {
    let Some(range) = buffer.selection() else { return Vec::new() };
    let (first, last) = (buffer.position(range.start).0, buffer.position(range.end).0);
    (first..=last)
        .map(|line| {
            let start = buffer.line_start(line);
            let end = start + buffer.line(line).len();
            let bytes = range.start.max(start).min(end) - start..range.end.min(end).max(start) - start;
            (line, bytes)
        })
        .collect()
}

/// Preview's selection as copied: the rendered text without Markdown
/// markers; a wrapped paragraph's lines joined with spaces, blocks with
/// line breaks.
pub fn preview_copy(rendered: &Rendered, buffer: &Buffer) -> Option<String> {
    let mut out = String::new();
    let mut previous: Option<Option<usize>> = None;
    for (line, bytes) in selected_lines(buffer) {
        let piece = rendered.pieces.get(line)?;
        let Some(part) = copied(rendered, piece, bytes) else { continue };
        let block = piece.block();
        if let Some(before) = previous {
            let joined = before.is_some() && before == block && prose(rendered, block);
            out.push(if joined { ' ' } else { '\n' });
        }
        out.push_str(&part);
        previous = Some(match piece {
            Piece::Line(line) if line.spans.is_empty() => None,
            _ => block,
        });
    }
    (!out.is_empty()).then_some(out)
}

/// The source lines behind Preview's selection, from the first touched
/// line's start to the last one's end.
pub fn markdown_copy(rendered: &Rendered, buffer: &Buffer, source: &str) -> Option<String> {
    let mut span: Option<Range<usize>> = None;
    let mut take = |range: Range<usize>| {
        span = Some(match span.take() {
            Some(span) => span.start.min(range.start)..span.end.max(range.end),
            None => range,
        });
    };
    for (line, bytes) in selected_lines(buffer) {
        match rendered.pieces.get(line)? {
            Piece::Visual(visual) => {
                if !bytes.is_empty()
                    && let Some(block) = rendered.blocks.get(visual.block)
                {
                    take(block.source.clone());
                }
            }
            Piece::Line(found) => {
                let mut at = 0;
                let mut any = false;
                for piece in &found.spans {
                    let end = at + piece.text.len();
                    if let Some(source) = &piece.source
                        && (at < bytes.end && end > bytes.start || bytes.is_empty() && at == bytes.start)
                    {
                        take(source.clone());
                        any = true;
                    }
                    at = end;
                }
                if !any
                    && !bytes.is_empty()
                    && let Some(source) = found.source()
                {
                    take(source);
                }
            }
        }
    }
    let span = span?;
    let start = source.get(..span.start)?.rfind('\n').map_or(0, |at| at + 1);
    let end = source.get(span.end.max(start)..)?.find('\n').map_or(source.len(), |at| span.end.max(start) + at);
    let lines = source.get(start..end)?;
    Some(lines.strip_suffix('\r').unwrap_or(lines).to_string())
}

/// Diff's selection as copied: the lines as shown.
pub fn diff_copy(buffer: &Buffer) -> Option<String> {
    let range = buffer.selection()?;
    Some(buffer.text()[range].to_string())
}

#[cfg(test)]
mod tests {
    use super::super::super::buffer::Motion;
    use super::super::super::markdown;
    use super::super::super::style::Styles;
    use super::*;

    const TEXT: &str = "# Title\n\nA **bold** word and `code` here.\n\n- [ ] one\n- two\n\n| a | b |\n| - | - |\n| 1 | 2 |\n| 3 | 4 |\n\n![the alt](p.png)\n\nEnd.\n";

    fn laid_out() -> (Rendered, Buffer) {
        let rendered = markdown::render(TEXT, 80, &Styles::terminal(false));
        let buffer = Buffer::new(&preview_text(&rendered));
        (rendered, buffer)
    }

    fn line_with(rendered: &Rendered, needle: &str) -> usize {
        rendered
            .pieces
            .iter()
            .position(|piece| matches!(piece, Piece::Line(line) if line.text().contains(needle)))
            .unwrap_or_else(|| panic!("no line shows {needle}"))
    }

    #[test]
    fn preview_text_has_a_line_per_piece_and_a_visual_is_one_character() {
        let (rendered, buffer) = laid_out();
        assert_eq!(buffer.lines(), rendered.pieces.len());
        let visual = rendered.pieces.iter().position(|piece| matches!(piece, Piece::Visual(_))).unwrap();
        assert_eq!(buffer.line(visual), VISUAL.to_string());
        assert_eq!(diff_text("+a\n-b\n"), "+a\n-b");
    }

    #[test]
    fn a_copy_drops_markers_and_a_table_copies_cell_by_cell() {
        let (rendered, mut buffer) = laid_out();
        let bold = line_with(&rendered, "bold");
        buffer.set_cursor(buffer.line_start(bold));
        buffer.extend(Motion::End);
        assert_eq!(preview_copy(&rendered, &buffer).as_deref(), Some("A bold word and code here."));
        assert_eq!(
            markdown_copy(&rendered, &buffer, TEXT).as_deref(),
            Some("A **bold** word and `code` here."),
            "the source line behind it"
        );
        // A list: no bullets or checkboxes.
        let one = line_with(&rendered, "one");
        buffer.set_cursor(buffer.line_start(one));
        buffer.extend(Motion::Down(1));
        buffer.extend(Motion::End);
        assert_eq!(preview_copy(&rendered, &buffer).as_deref(), Some("one\ntwo"));
        assert_eq!(markdown_copy(&rendered, &buffer, TEXT).as_deref(), Some("- [ ] one\n- two"));
        // From inside the head's second cell to inside the last row's first
        // cell: whole cells in reading order, the rule left out.
        let head = line_with(&rendered, "a │ b");
        let last = line_with(&rendered, "3 │ 4");
        let column = buffer.line(head).find('b').unwrap();
        buffer.set_cursor(buffer.line_start(head) + column);
        buffer.select_to(buffer.line_start(last) + 1);
        assert_eq!(preview_copy(&rendered, &buffer).as_deref(), Some("b\n1\t2\n3"));
        let (from, to) = selected_columns(&rendered, &buffer, last).unwrap();
        assert_eq!((from, to), (0, 1), "the touched cell whole");
        // An image copies as its alt text, selected whole.
        let visual = rendered.pieces.iter().position(|piece| matches!(piece, Piece::Visual(_))).unwrap();
        buffer.set_cursor(buffer.line_start(visual - 2));
        buffer.extend(Motion::Down(4));
        buffer.extend(Motion::End);
        assert!(visual_selected(&buffer, visual));
        assert_eq!(preview_copy(&rendered, &buffer).as_deref(), Some("3\t4\n\nthe alt\n\nEnd."));
        assert!(markdown_copy(&rendered, &buffer, TEXT).unwrap().contains("![the alt](p.png)"));
    }

    #[test]
    fn a_source_byte_and_a_preview_spot_map_to_each_other() {
        let (rendered, buffer) = laid_out();
        let offset = TEXT.find("word").unwrap();
        let (line, column) = spot(&rendered, offset);
        assert_eq!(line, line_with(&rendered, "bold"));
        let at = buffer.offset_at(line, column);
        assert!(buffer.text()[at..].starts_with("word"), "{:?}", &buffer.text()[at..]);
        assert_eq!(source_at(&rendered, &buffer, at), Some(offset));
    }

    #[test]
    fn code_a_link_address_and_a_line_break_map_to_the_character_drawn() {
        let text = "Run `cargo test` at\n[docs](https://x.test/a) &amp; `it`.\n";
        let rendered = markdown::render(text, 80, &Styles::terminal(false));
        let buffer = Buffer::new(&preview_text(&rendered));
        assert_eq!(buffer.line(0), "Run cargo test at docs (https://x.test/a) & it.");
        for (source, shown) in
            [("test`", "test at"), ("\n[", " docs"), ("x.test", "x.test"), ("&amp;", "& it"), ("it`", "it.")]
        {
            let offset = text.find(source).unwrap();
            let (line, column) = spot(&rendered, offset);
            let at = buffer.offset_at(line, column);
            assert!(buffer.text()[at..].starts_with(shown), "{source:?}: {:?}", &buffer.text()[at..]);
            assert_eq!(source_at(&rendered, &buffer, at), Some(offset), "{source:?}");
        }
    }
}
