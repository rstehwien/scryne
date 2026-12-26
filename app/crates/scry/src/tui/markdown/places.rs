//! Where each source line of a Markdown document is drawn.
//!
//! A layout reads the document block by block; this puts its lines beside
//! that. Every source line is in one [`Region`]: a paragraph, heading, code
//! block, table or other block with no blocks in it, or a line of its own
//! when none is written there, such as a blank line. A [`Place`] says which
//! pieces of the layout draw the line, or between which it falls.

use std::collections::BTreeMap;
use std::ops::Range;

use ropey::Rope;

use super::{Kind, Piece, Rendered};

/// Source lines that belong together: a block with no blocks in it, whole
/// lines with the markers before it, or a line that draws no block (blank,
/// a quote's `>` alone, a link definition, which may take several lines).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    /// The innermost block, which for a list item's text is the item.
    pub block: Option<usize>,
    /// Its source lines.
    pub lines: Range<usize>,
    /// The pieces drawn for it, read as [`Place::pieces`]. An image in a
    /// table's cell is drawn before the table and is among them.
    pub pieces: Range<usize>,
}

/// Where a source line is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// Its bytes, line break included.
    pub source: Range<usize>,
    /// The region it is in.
    pub region: usize,
    /// The pieces that show any of it. Empty when nothing is drawn for it,
    /// as `n..n`: it falls between pieces `n - 1` and `n`. Blank lines that
    /// are drawn as one gap all have that gap.
    pub pieces: Range<usize>,
}

/// A block with no blocks in it, as the layout read it.
#[derive(Debug)]
pub(super) struct Leaf {
    pub block: Option<usize>,
    pub source: Range<usize>,
    pub pieces: Range<usize>,
}

/// The document's lines, by the bytes they start at.
struct Starts(Vec<usize>);

impl Starts {
    fn new(text: &str) -> Self {
        let mut start = 0;
        Self(
            Rope::from_str(text)
                .lines()
                .map(|line| {
                    let this = start;
                    start += line.len_bytes();
                    this
                })
                .collect(),
        )
    }

    fn line(&self, offset: usize) -> usize {
        self.0.partition_point(|start| *start <= offset).saturating_sub(1)
    }

    /// The lines a range has bytes on, or the one an empty range is on.
    fn of(&self, source: &Range<usize>) -> Range<usize> {
        let last = source.end.saturating_sub(1).max(source.start);
        self.line(source.start)..self.line(last) + 1
    }
}

/// The smallest range holding both, an empty one adding nothing.
fn join(a: &Range<usize>, b: &Range<usize>) -> Range<usize> {
    if a.is_empty() {
        b.clone()
    } else if b.is_empty() {
        a.clone()
    } else {
        a.start.min(b.start)..a.end.max(b.end)
    }
}

/// Fills in the regions and places of a layout of `text` from its leaves
/// and `leads`, the source position of pieces that show no bytes.
pub(super) fn find(text: &str, mut leaves: Vec<Leaf>, leads: &BTreeMap<usize, usize>, out: &mut Rendered) {
    let starts = Starts::new(text);
    let count = starts.0.len();
    leaves.sort_by_key(|leaf| leaf.source.start);
    // Leaves take their whole lines, those that share a line together, and
    // each line between them is a region of its own.
    let mut regions: Vec<Region> = Vec::new();
    let alone = |line: usize| Region { block: None, lines: line..line + 1, pieces: 0..0 };
    for leaf in leaves {
        let lines = starts.of(&leaf.source);
        let next = regions.last().map_or(0, |region| region.lines.end);
        if lines.start < next
            && let Some(last) = regions.last_mut()
        {
            last.lines.end = lines.end.max(next);
            last.pieces = join(&last.pieces, &leaf.pieces);
            last.block = last.block.or(leaf.block);
            continue;
        }
        regions.extend((next..lines.start).map(alone));
        regions.push(Region { block: leaf.block, lines, pieces: leaf.pieces });
    }
    let next = regions.last().map_or(0, |region| region.lines.end);
    regions.extend((next..count).map(alone));

    let mut drawn: Vec<Range<usize>> = vec![0..0; count];
    for region in &regions {
        let table = region.block.is_some_and(|block| out.blocks[block].kind == Kind::Table);
        for piece in region.pieces.clone() {
            let mut show = |source: &Range<usize>| {
                for line in starts.of(source) {
                    drawn[line] = join(&drawn[line], &(piece..piece + 1));
                }
            };
            match &out.pieces[piece] {
                Piece::Line(line) => line.spans.iter().filter_map(|span| span.source.as_ref()).for_each(&mut show),
                // A picture from a table's cell is drawn before the table.
                Piece::Visual(_) if table => {}
                Piece::Visual(visual) => show(&out.blocks[visual.block].source),
            }
            if let Some(at) = leads.get(&piece) {
                show(&(*at..*at));
            }
        }
    }
    // The lines a quote in no other block starts on. One that draws nothing
    // still has the gap before it.
    let quotes = out.blocks.iter().filter(|block| block.kind == Kind::Quote && block.parent.is_none());
    let quotes: Vec<usize> = quotes.map(|block| starts.line(block.source.start)).collect();
    fall((text, &starts, &quotes), &mut regions, &mut drawn, out.pieces.len());

    out.lines = regions
        .iter()
        .enumerate()
        .flat_map(|(index, region)| region.lines.clone().map(move |line| (index, line)))
        .map(|(region, line)| {
            let end = starts.0.get(line + 1).copied().unwrap_or(text.len());
            Place { source: starts.0[line]..end, region, pieces: drawn[line].clone() }
        })
        .collect();
    out.regions = regions;
}

/// Gives the lines drawn nowhere the place they fall at: blank lines the
/// gap drawn before the next block, if one is. A quote with nothing in it is
/// drawn as the gap before it alone, so its line falls after that gap.
fn fall(
    (text, starts, quotes): (&str, &Starts, &[usize]),
    regions: &mut [Region],
    drawn: &mut [Range<usize>],
    pieces: usize,
) {
    let mut at = 0;
    let mut index = 0;
    while index < regions.len() {
        let region = &regions[index];
        if !region.pieces.is_empty() {
            let mut last = region.pieces.start;
            for line in region.lines.clone() {
                if drawn[line].is_empty() {
                    drawn[line] = last..last;
                }
                last = drawn[line].end;
            }
            at = region.pieces.end;
            index += 1;
            continue;
        }
        // The regions up to the next one drawn. What is between is gaps: one
        // before each quote but at the document's start, and one before what
        // is drawn next.
        let run = regions[index..].iter().take_while(|region| region.pieces.is_empty()).count();
        let next = regions.get(index + run).map_or(pieces, |region| region.pieces.start);
        let lines = regions[index].lines.start..regions[index + run - 1].lines.end;
        let quotes = &quotes[quotes.partition_point(|line| *line < lines.start)..];
        let quotes = &quotes[..quotes.partition_point(|line| *line < lines.end)];
        // Where a quote of these falls, after its gap.
        let falls = |quote: usize| (at + quote + usize::from(at > 0)).min(next);
        let (mut passed, mut found, mut past) = (0, false, false);
        for region in &mut regions[index..index + run] {
            let quote = quotes.partition_point(|line| *line < region.lines.end);
            if quote > passed {
                (passed, found, past) = (quote, false, false);
            }
            let from = passed.checked_sub(1).map_or(at, falls);
            let to = if passed < quotes.len() { falls(passed) } else { next };
            let start = starts.0[region.lines.start];
            let end = starts.0.get(region.lines.end).copied().unwrap_or(text.len());
            let blank = region.block.is_none() && text[start..end].trim().is_empty();
            past |= found && !blank;
            region.pieces = if past {
                to..to
            } else if blank && from < to {
                found = true;
                from..to
            } else {
                from..from
            };
            drawn[region.lines.clone()].fill(region.pieces.clone());
        }
        at = next;
        index += run;
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::buffer::Buffer;
    use super::super::super::style::Styles;
    use super::super::{Line, Span, render, samples};
    use super::*;

    #[test]
    fn each_source_line_has_its_region_and_the_pieces_it_is_drawn_at() {
        // Line, its region, and its pieces; a gap is one piece.
        let expected = [
            ("---", 0, 0..1),
            ("t: x", 0, 1..2),
            ("---", 0, 2..3),
            ("", 1, 3..4),
            ("", 2, 3..4),
            ("# Head", 3, 4..5),
            // The gap between the two is no line's.
            ("one two", 4, 6..7),
            ("three", 4, 6..7),
            ("", 5, 7..8),
            ("[a]: x", 6, 8..8),
            ("  'title'", 6, 8..8),
            ("", 7, 8..8),
            ("- [ ]", 8, 8..9),
            ("- item", 9, 9..10),
            ("", 10, 10..10),
            ("  ```rust", 11, 10..10),
            ("  let a;", 11, 10..11),
            ("", 11, 11..12),
            ("  ```", 11, 12..12),
            ("> q", 12, 13..14),
            (">", 13, 14..14),
            ("> r", 14, 14..15),
            ("", 15, 15..16),
            ("| a | b |", 16, 16..17),
            ("| - | - |", 16, 17..18),
            ("| | |", 16, 18..19),
            ("", 17, 19..20),
            ("***", 18, 20..21),
            ("![i](p)", 19, 22..23),
            ("T", 19, 23..24),
            ("", 20, 24..25),
            ("```mermaid", 21, 25..26),
            ("graph", 21, 25..26),
            ("```", 21, 25..26),
            ("", 22, 26..26),
        ];
        let text = expected.iter().map(|(line, ..)| *line).collect::<Vec<_>>().join("\n");
        for text in [text.clone(), text.replace('\n', "\r\n")] {
            let rendered = render(&text, 40, &Styles::terminal(true));
            let found: Vec<(&str, usize, Range<usize>)> = rendered
                .lines
                .iter()
                .map(|place| (text[place.source.clone()].trim_end(), place.region, place.pieces.clone()))
                .collect();
            assert_eq!(found, expected);
            check(&text, &rendered).unwrap();
        }
    }

    /// Review I6: a quote with nothing in it is between the gap before it and
    /// the one after, where it is drawn once it has text.
    #[test]
    fn a_quote_with_nothing_in_it_falls_between_the_gaps_around_it() {
        for (text, expected) in [
            ("a\n\n> \n\nb\n", vec![0..1, 1..2, 2..2, 2..3, 3..4, 4..4]),
            ("a\n\n\n>\n>\n\n\nb", vec![0..1, 1..2, 1..2, 2..2, 2..2, 2..3, 2..3, 3..4]),
            ("a\n>\nb", vec![0..1, 2..2, 3..4]),
            ("a\n\n> ", vec![0..1, 1..2, 2..2]),
            (">\n\nb", vec![0..0, 0..1, 1..2]),
            (">\n\n>\n\nb", vec![0..0, 0..1, 1..1, 1..2, 2..3]),
            ("a\n\n>\n\n>\n\nb", vec![0..1, 1..2, 2..2, 2..3, 3..3, 3..4, 4..5]),
            // A link's definition has no gap of its own.
            ("a\n\n[x]: y\n\n>\n\nb", vec![0..1, 1..2, 2..2, 2..2, 2..2, 2..3, 3..4]),
            // The end of a quote with text, and one that starts blank.
            ("> a\n>\n\n>\n\nb", vec![0..1, 1..1, 1..2, 2..2, 2..3, 3..4]),
            ("a\n\n>\n> b", vec![0..1, 1..2, 2..2, 2..3]),
            // In an item no gap is drawn.
            ("- a\n\n  >\n\n- b", vec![0..1, 1..1, 1..1, 1..1, 1..2]),
        ] {
            for text in [text.to_string(), text.replace('\n', "\r\n")] {
                let rendered = render(&text, 40, &Styles::terminal(true));
                let found: Vec<Range<usize>> = rendered.lines.iter().map(|place| place.pieces.clone()).collect();
                assert_eq!(found, expected, "{text:?}");
                check(&text, &rendered).unwrap();
            }
        }
    }

    #[test]
    fn a_region_is_a_paragraph_or_block_whole_and_else_one_line() {
        let text =
            "- one\n  two\n  - in\n\n> a\nlazy\n\nSet\next\n===\n\n<div>\n b\n</div>\n\n    code\n\n    more\n\nend\n";
        let rendered = render(text, 40, &Styles::terminal(false));
        let regions: Vec<(String, Option<&Kind>)> = rendered
            .regions
            .iter()
            .map(|region| {
                let lines = &rendered.lines[region.lines.clone()];
                let source = lines[0].source.start..lines[lines.len() - 1].source.end;
                (text[source].trim_end().to_string(), region.block.map(|block| &rendered.blocks[block].kind))
            })
            .filter(|(text, _)| !text.is_empty())
            .collect();
        assert_eq!(
            regions,
            [
                ("- one\n  two".to_string(), Some(&Kind::Item)),
                ("  - in".to_string(), Some(&Kind::Item)),
                ("> a\nlazy".to_string(), Some(&Kind::Paragraph)),
                ("Set\next\n===".to_string(), Some(&Kind::Heading(1))),
                ("<div>\n b\n</div>".to_string(), Some(&Kind::Html)),
                ("    code\n\n    more".to_string(), Some(&Kind::Code(String::new()))),
                ("end".to_string(), Some(&Kind::Paragraph)),
            ]
        );
    }

    #[test]
    fn a_gap_and_a_tables_rule_lead_back_to_their_source_lines() {
        let text = "a\n\n\n| b |\n| - |\n| c |\n";
        let rendered = render(text, 40, &Styles::terminal(false));
        let line = |piece: usize| rendered.lines.iter().position(|place| place.pieces.contains(&piece));
        assert_eq!((0..5).map(line).collect::<Vec<_>>(), [Some(0), Some(1), Some(3), Some(4), Some(5)]);
        assert_eq!(rendered.place_at(3).unwrap().pieces, 1..2, "either blank line is the gap");
        let offsets: Vec<Option<usize>> = (0..rendered.pieces.len()).map(|piece| rendered.offset_of(piece)).collect();
        assert_eq!(offsets, [Some(0), None, Some(6), Some(10), Some(18)]);
        assert_eq!(rendered.piece_at(12), Some(3), "the rule");
    }

    /// What every layout of `text` holds, or what is wrong with this one.
    fn check(text: &str, rendered: &Rendered) -> Result<(), String> {
        let ensure = |holds: bool, said: &dyn Fn() -> String| if holds { Ok(()) } else { Err(said()) };
        // Each source line once, the same lines as an editor's.
        let buffer = Buffer::new(text);
        ensure(rendered.lines.len() == buffer.lines(), &|| "a line is missing".into())?;
        for (line, place) in rendered.lines.iter().enumerate() {
            let source = buffer.line_start(line)..buffer.line_start(line + 1);
            ensure(place.source == source, &|| format!("line {line} is {source:?}, not {place:?}"))?;
        }
        // Each in exactly one region, and the regions in order.
        let mut next = 0;
        for (index, region) in rendered.regions.iter().enumerate() {
            let whole = region.lines.start == next && !region.lines.is_empty();
            ensure(whole, &|| format!("region {index} does not start at line {next}: {region:?}"))?;
            next = region.lines.end;
            let theirs = rendered.lines[region.lines.clone()].iter().all(|place| {
                place.region == index
                    && place.pieces.start >= region.pieces.start
                    && place.pieces.end <= region.pieces.end
            });
            ensure(theirs, &|| format!("the lines of {region:?} are drawn elsewhere"))?;
        }
        ensure(next == rendered.lines.len(), &|| "a line has no region".into())?;
        for pair in rendered.lines.windows(2) {
            let ordered = pair[0].pieces.start <= pair[1].pieces.start && pair[0].pieces.end <= pair[1].pieces.end;
            ensure(ordered, &|| format!("out of order: {pair:?}"))?;
        }
        // Each piece but a gap is a region's, and drawn for a source line.
        for (index, piece) in rendered.pieces.iter().enumerate() {
            let owners = rendered.regions.iter().filter(|region| region.pieces.contains(&index)).count();
            let gap = matches!(piece, Piece::Line(line) if line.is_gap());
            ensure(gap || owners == 1, &|| format!("{owners} regions have {piece:?}"))?;
            let drawn = rendered.lines.iter().any(|place| place.pieces.contains(&index));
            let picture = matches!(piece, Piece::Visual(_));
            ensure(gap || picture || drawn, &|| format!("no line is drawn at {piece:?}"))?;
            let lines = match piece {
                Piece::Line(line) => std::slice::from_ref(line),
                Piece::Visual(visual) => &visual.fallback,
            };
            // What a table's cell shows is written in it.
            for cell in lines.iter().flat_map(|line| &line.cells) {
                let within = cell.written.as_ref().map_or(0..0, |written| written.within.clone());
                let mut sources = lines[0].spans[cell.spans.clone()].iter().filter_map(|span| span.source.as_ref());
                let inside = sources.all(|source| within.start <= source.start && source.end <= within.end);
                ensure(inside, &|| format!("not of its cell: {cell:?} of {piece:?}"))?;
            }
            for span in lines.iter().flat_map(|line: &Line| &line.spans) {
                let same = |span: &Span| span.exact().is_none_or(|source| text.get(source.clone()) == Some(&span.text));
                ensure(same(span), &|| format!("not its bytes: {span:?}"))?;
                let Some(source) = &span.source else { continue };
                let place = rendered.place_at(source.start).ok_or("no place")?;
                let there = picture || place.pieces.contains(&index);
                ensure(there, &|| format!("{span:?} is at piece {index}, its line at {place:?}"))?;
            }
        }
        // A line drawn nowhere draws nothing: a blank, a marker, a definition.
        for place in rendered.lines.iter().filter(|place| place.pieces.is_empty()) {
            let line = text[place.source.clone()].trim_matches(|c: char| c.is_whitespace() || c == '>');
            let marker = line.chars().all(|c| "#-=*+`~|:.0123456789 ".contains(c));
            let fence = line.starts_with("```") || line.starts_with("~~~");
            // A box with nothing but a list after it is drawn on that list's row.
            let marker = marker || line == "- [x]";
            let hidden = marker || fence || line.starts_with('[') || {
                let region = &rendered.regions[place.region];
                region.block.is_none() && region.lines.len() > 1
            };
            ensure(hidden, &|| format!("{line:?} is not drawn"))?;
        }
        Ok(())
    }

    #[test]
    fn odd_documents_keep_every_line_however_they_end() {
        let documents = [
            "\u{feff}---\na: b\n---\ntext\n",
            "```\n```\n\n~~~\n\n~~~\n# x\n[a]: b\n\n\n[a]: c\n\nz\n",
            "-\n  foo\n-\n\n- [x]\n  - - a `b\n      c` d\n1. x\n\n   > ```rs\n   > fn\n   > ```\n",
            "| a `x\\|y` | ![i](p) |\n|-|-|\n| [**l**](<u v> \"t\") |\n| | [r][q] | more |\n\n[q]: z\n",
            "a  \nb\\\nc &amp; \\* [x\ny](z\n\"t\") <http://e.x>\n![al `t`\nx](p)\n",
            "[![b](i)](l)\n- ![i](p)\n- [](u)\n\n[](#u)\n\n>\n\n> \n> [d]: e\n",
            "[^n] x\n\n[^n]: note\n    more\n\n    para\n<!-- a\n\n b\n",
            "a\rb\r\r# c\r\n- d\u{2028}e\n\u{b}f\u{c}g\n",
            "- a\n\n\t\tcode\n\t \tmore\n\n<b>x</b>\n***\n---\n",
            "> [!NOTE]\n> a\n\n~~a~~ ` b ` `` ` `` `\nc\n`\n",
        ];
        for text in documents {
            for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
                for width in [8, 40] {
                    let text = &text[..end];
                    let rendered = render(text, width, &Styles::terminal(true));
                    check(text, &rendered).unwrap_or_else(|said| panic!("{text:?} at {width}: {said}"));
                }
            }
        }
    }

    #[test]
    fn every_document_of_the_project_maps_line_by_line_and_byte_by_byte() {
        samples::each_document(|text| {
            for (width, color) in [(100, true), (30, false)] {
                check(text, &render(text, width, &Styles::terminal(color)))?;
            }
            Ok(())
        });
    }
}
