//! A layout that follows its text without being made again whole.
//!
//! When the text changes, the blocks around the change are laid out alone
//! and take the place of those the layout has there; what is before them
//! stays, and what is after them moves by the bytes, lines, pieces and
//! blocks that there are more or fewer. The result is the layout the whole
//! text has, but for what the change means further on: an opened code
//! fence, HTML or comment takes in the text below it, and a link's
//! definition is for links anywhere. That waits for the whole layout.
//!
//! The blocks laid out start at one no line of which up to its first has
//! changed, written at the start of a line after a blank one. Markdown is
//! read line by line, so that block still starts there. They end with a
//! block after the change, which a list or paragraph before it may join.
//!
//! Code is laid out without highlighting it, the longest part of the work:
//! a block that did not change keeps its colours, and one that did is
//! listed in [`Rendered::plain`], for [`Rendered::highlight`] once it is
//! drawn and not open as source.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use super::super::change::Change;
use super::super::style::Styles;
use super::{Block, Embed, Kind, Part, Piece, Place, Region, Rendered, Span};

/// The most bytes of code highlighted while drawing; a longer block stays
/// plain until the layout of the whole.
const HIGHLIGHTED: usize = 32 * 1024;

/// What following a text changed: the blocks laid out before, and those and
/// the pieces in their place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spliced {
    pub was: Range<usize>,
    pub is: Range<usize>,
    pub pieces: Range<usize>,
    /// What the images and diagrams among the pieces before showed.
    pub pictured: Vec<Embed>,
    /// Everything was laid out again.
    pub whole: bool,
    /// How many of those blocks, at the start and at the end, are as before.
    same: (usize, usize),
}

impl Spliced {
    /// A block's index now; none for one that is no longer what it was,
    /// unless as many blocks took their place.
    pub fn block(&self, block: usize) -> Option<usize> {
        if block < self.was.start + self.same.0 || self.was.len() == self.is.len() {
            return Some(block);
        }
        (block + self.same.1 >= self.was.end).then(|| move_by((self.was.end, self.is.end), block))
    }
}

/// How many blocks at the start and at the end are the same, but for where
/// a change moved them to.
fn same(was: &[Block], is: &[Block], change: &Change) -> (usize, usize) {
    let alike = |was: &Block, is: &Block, by| {
        let mut source = was.source.clone();
        range(by, &mut source);
        source == is.source && std::mem::discriminant(&was.kind) == std::mem::discriminant(&is.kind)
    };
    let start = was.iter().zip(is);
    let start = start.take_while(|(was, is)| was.source.end <= change.was.start && alike(was, is, (0, 0))).count();
    let by = (change.was.end, change.is.end);
    let end = was[start..].iter().rev().zip(is[start..].iter().rev());
    let end = end.take_while(|(was, is)| was.source.start >= change.was.end && alike(was, is, by)).count();
    (start, end)
}

/// `value`, counted from where `was` is now `is`.
fn move_by((was, is): (usize, usize), value: usize) -> usize {
    (value + is).saturating_sub(was)
}

/// How far a part of a layout moves: for each thing counted, an index
/// before and the same one after.
#[derive(Clone, Copy)]
struct Move {
    bytes: (usize, usize),
    lines: (usize, usize),
    pieces: (usize, usize),
    blocks: (usize, usize),
    regions: (usize, usize),
}

fn range(by: (usize, usize), range: &mut Range<usize>) {
    *range = move_by(by, range.start)..move_by(by, range.end);
}

impl Move {
    fn spans(&self, spans: &mut [Span]) {
        spans.iter_mut().filter_map(|span| span.source.as_mut()).for_each(|source| range(self.bytes, source));
    }

    fn piece(&self, piece: &mut Piece) {
        let lines = match piece {
            Piece::Line(line) => std::slice::from_mut(line),
            Piece::Visual(visual) => {
                visual.block = move_by(self.blocks, visual.block);
                &mut visual.fallback
            }
        };
        for line in lines {
            self.spans(&mut line.spans);
            line.block = line.block.map(|block| move_by(self.blocks, block));
            for written in line.cells.iter_mut().filter_map(|cell| cell.written.as_mut()) {
                range(self.bytes, &mut written.within);
                range(self.bytes, &mut written.text);
            }
        }
    }

    fn block(&self, block: &mut Block) {
        range(self.bytes, &mut block.source);
        block.parent = block.parent.map(|parent| move_by(self.blocks, parent));
        if let Kind::Task { marker, .. } = &mut block.kind {
            range(self.bytes, marker);
        }
    }

    fn region(&self, region: &mut Region) {
        region.block = region.block.map(|block| move_by(self.blocks, block));
        range(self.lines, &mut region.lines);
        range(self.pieces, &mut region.pieces);
    }

    fn place(&self, place: &mut Place) {
        range(self.bytes, &mut place.source);
        place.region = move_by(self.regions, place.region);
        range(self.pieces, &mut place.pieces);
    }

    fn all(&self, part: &mut Rendered) {
        part.pieces.iter_mut().for_each(|piece| self.piece(piece));
        part.blocks.iter_mut().for_each(|block| self.block(block));
        part.regions.iter_mut().for_each(|region| self.region(region));
        part.lines.iter_mut().for_each(|place| self.place(place));
        part.plain = part.plain.iter().map(|block| move_by(self.blocks, *block)).collect();
    }
}

impl Rendered {
    /// Makes this the layout of `text`, which its own text became, by
    /// laying out again only the blocks around what changed, or all of them
    /// where that is not enough.
    pub fn follow(&mut self, text: &Arc<str>, styles: &Styles) -> Spliced {
        let Some(change) = Change::between(&self.text, text) else {
            self.text = text.clone();
            return Spliced::default();
        };
        let around = self.around(&change);
        let made = self.lay_out_again(around, &change, text, styles);
        made.or_else(|| self.lay_out_again(0..self.regions.len(), &change, text, styles)).unwrap_or_default()
    }

    /// Lays out regions again. None, with nothing changed, when that is not
    /// enough, as it is with all of them.
    fn lay_out_again(
        &mut self,
        regions: Range<usize>,
        change: &Change,
        text: &Arc<str>,
        styles: &Styles,
    ) -> Option<Spliced> {
        let (first, last) = (regions.start == 0, regions.end == self.regions.len());
        // A `---` far down may close front matter opened on the first line.
        let front = self.blocks.first().is_some_and(|block| block.kind == Kind::FrontMatter);
        if !first && !front && super::front_matter(text).is_some() {
            return None;
        }
        let line = |region: usize| self.regions.get(region).map_or(self.lines.len(), |region| region.lines.start);
        let byte = |line: usize| self.lines.get(line).map_or(self.text.len(), |place| place.source.start);
        let lines = if first { 0 } else { line(regions.start) }..line(regions.end);
        let bytes = byte(lines.start)..byte(lines.end);
        let block = |byte: usize| self.blocks.partition_point(|block| block.source.start < byte);
        let blocks = block(bytes.start)..if last { self.blocks.len() } else { block(bytes.end) };
        let pieces = if first { 0 } else { self.regions[regions.start].pieces.start }..if last {
            self.pieces.len()
        } else {
            self.regions[regions.end - 1].pieces.end
        };

        let to = move_by((change.was.end, change.is.end), bytes.end);
        // The whole has every definition there is in it.
        let none = BTreeMap::new();
        let references = if first && last { &none } else { &self.references };
        let part = Part { text: &text[bytes.start..to], first, references, highlight: false };
        let mut part = part.lay_out(self.width, styles);
        if !last {
            // The empty line after its last break is the next part's first.
            let (tail, _) = (part.regions.pop()?, part.lines.pop()?);
            // Where a list ends, the text after it says.
            let list = part.blocks.iter().rfind(|block| block.parent.is_none())?.kind == Kind::List;
            if tail.lines.len() > 1 || part.regions.last()?.pieces.is_empty() || list {
                return None;
            }
        }
        // The gap before a block is one of what stays.
        if !first && part.regions.first()?.pieces.is_empty() {
            return None;
        }

        Move {
            bytes: (0, bytes.start),
            lines: (0, lines.start),
            pieces: (0, pieces.start),
            blocks: (0, blocks.start),
            regions: (0, regions.start),
        }
        .all(&mut part);
        let after = Move {
            bytes: (bytes.end, to),
            lines: (lines.end, lines.start + part.lines.len()),
            pieces: (pieces.end, pieces.start + part.pieces.len()),
            blocks: (blocks.end, blocks.start + part.blocks.len()),
            regions: (regions.end, regions.start + part.regions.len()),
        };
        self.keep_colours(&mut part, (change, &blocks, &pieces));
        let mut plain: BTreeSet<usize> = self.plain.iter().copied().filter(|block| *block < blocks.start).collect();
        plain.extend(self.plain.iter().filter(|block| **block >= blocks.end).map(|at| move_by(after.blocks, *at)));
        plain.append(&mut part.plain);
        self.plain = plain;

        self.pieces[pieces.end..].iter_mut().for_each(|piece| after.piece(piece));
        self.blocks[blocks.end..].iter_mut().for_each(|block| after.block(block));
        self.regions[regions.end..].iter_mut().for_each(|region| after.region(region));
        self.lines[lines.end..].iter_mut().for_each(|place| after.place(place));
        let mut made = Spliced {
            was: blocks.clone(),
            is: blocks.start..after.blocks.1,
            pieces: pieces.start..after.pieces.1,
            pictured: Vec::new(),
            same: same(&self.blocks[blocks.clone()], &part.blocks, change),
            whole: first && last,
        };
        let was = self.pieces.splice(pieces, part.pieces);
        made.pictured.extend(was.filter_map(|piece| match piece {
            Piece::Visual(visual) => Some(visual.embed),
            Piece::Line(_) => None,
        }));
        self.blocks.splice(blocks, part.blocks);
        self.regions.splice(regions, part.regions);
        self.lines.splice(lines, part.lines);
        if first && last {
            self.references.clear();
        }
        self.references.append(&mut part.references);
        self.text = text.clone();
        Some(made)
    }

    /// The regions to lay out again for a change: from the start of a block
    /// before it to the end of one after it, or the text's.
    fn around(&self, change: &Change) -> Range<usize> {
        let line = |byte: usize| self.lines.partition_point(|place| place.source.start <= byte).saturating_sub(1);
        // The line before too when the change is at a line's start: it may
        // change that line's break.
        let (first, last) = (line(change.was.start.saturating_sub(1)), line(change.was.end));
        let outermost = |region: usize| {
            let mut block = self.regions.get(region)?.block?;
            while let Some(parent) = self.blocks[block].parent {
                block = parent;
            }
            Some(block)
        };
        let starts = |region: usize| self.lines[self.regions[region].lines.start].source.start;
        let blank = |region: usize| {
            let end = self.regions.get(region + 1).map_or(self.text.len(), |_| starts(region + 1));
            self.regions[region].block.is_none() && self.text[starts(region)..end].trim().is_empty()
        };
        let opens = |region: &usize| {
            let (region, start) = (*region, starts(*region));
            !self.regions[region].pieces.is_empty()
                && outermost(region).is_some_and(|block| self.blocks[block].source.start >= start)
                && !self.text[start..].starts_with(char::is_whitespace)
                && blank(region - 1)
        };
        let from = (1..=self.lines[first].region)
            .rev()
            .filter(|region| self.regions[*region].lines.start < first)
            .find(opens)
            .unwrap_or(0);
        let closes = |region: &usize| {
            let region = *region;
            let Some(block) = outermost(region) else { return false };
            // A list has the blank line after it only when more comes.
            let whole = self.lines[self.regions[region].lines.end - 1].source.end;
            let start = self.blocks[block].source.start;
            !self.regions[region].pieces.is_empty()
                && start >= self.lines[last].source.end
                // At a line's start, so in no footnote before it.
                && self.text[..start].ends_with(['\n', '\r'])
                && !self.text[start..].starts_with(char::is_whitespace)
                && self.blocks[block].source.end <= whole
                && blank(region + 1)
                && (region + 2..self.regions.len()).find_map(outermost) != Some(block)
        };
        let count = self.regions.len();
        let to = (self.lines[last].region + 1..count.saturating_sub(1)).find(closes).map_or(count, |region| region + 1);
        from..to
    }

    /// Gives the code of a part laid out without colours those it has here,
    /// where the change left the block and its place in others as they were.
    fn keep_colours(&self, part: &mut Rendered, (change, blocks, pieces): (&Change, &Range<usize>, &Range<usize>)) {
        for block in part.plain.clone() {
            let new = &part.blocks[block - blocks.start];
            let bytes = if new.source.end <= change.is.start {
                (0, 0)
            } else if new.source.start >= change.is.end {
                (change.is.end, change.was.end)
            } else {
                continue;
            };
            let mut source = new.source.clone();
            range(bytes, &mut source);
            let same = |old: &usize| self.blocks[*old].source == source && self.blocks[*old].kind == new.kind;
            let Some(old) = blocks.clone().find(same).filter(|old| !self.plain.contains(old)) else { continue };
            let theirs = |piece: &&Piece| piece.block() == Some(old);
            let lines: Vec<&Piece> = self.pieces[pieces.clone()].iter().filter(theirs).collect();
            let mut ours: Vec<&mut Piece> =
                part.pieces.iter_mut().filter(|piece| piece.block() == Some(block)).collect();
            let text = |piece: &Piece| if let Piece::Line(line) = piece { line.text() } else { String::new() };
            if lines.len() != ours.len() || lines.iter().zip(&ours).any(|(old, new)| text(old) != text(new)) {
                continue;
            }
            let back = Move {
                bytes: (bytes.1, bytes.0),
                lines: (0, 0),
                pieces: (0, 0),
                blocks: (old, block),
                regions: (0, 0),
            };
            for (old, new) in lines.into_iter().zip(&mut ours) {
                **new = old.clone();
                back.piece(new);
            }
            part.plain.remove(&block);
        }
    }

    /// Highlights the code blocks laid out without it, all but the one that
    /// is `open` and shows its source, and any over [`HIGHLIGHTED`].
    pub fn highlight(&mut self, open: Option<usize>, styles: &Styles) {
        for block in std::mem::take(&mut self.plain) {
            if Some(block) == open || self.blocks[block].source.len() > HIGHLIGHTED {
                self.plain.insert(block);
                continue;
            }
            let Kind::Code(language) = &self.blocks[block].kind else { continue };
            let lines = self.pieces.iter_mut().filter_map(|piece| match piece {
                Piece::Line(line) if line.block == Some(block) => Some(line),
                _ => None,
            });
            super::highlight_code(lines, language, styles);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::buffer::Buffer;
    use pulldown_cmark::{Event, Options, Parser, Tag};

    use super::super::render;
    use super::*;

    /// Blocks of every kind, and what the blocks beside them may join.
    const MIXED: &str = "---\ntitle: x\n---\n\n# A *title* \u{8a9e}\n\nOne **bold** and\na [link](x.md) with [r] \u{8a9e}\u{8a9e}\n\n\n\
        - one\n  - two\n\n  more of one\n- [ ] three\n\n> said\n> more\n>\n> - in it\n\n| a | b |\n| - | - |\n| 1 | `2` |\n|  | x |\n| y |\n|| z | more |\n\n\
        ```rust\nlet\ta = 1;\n\n// b\n```\n\nSet\n===\nright under\n* star\n\n![alt](p.png)\n\n<div>\nx\n</div>\n\n1. first\n\n   \
        ```\n   in a list\n   ```\n2. second\n\n[^n]: a note\n\n    of two\n\n[r]: https://x.test\n\n    indented\n\n***\n\n\
        ```mermaid\ngraph\n```\n\nText [^n] and [r][].\nLast.\n";

    /// Says where two layouts first differ.
    fn same(followed: &Rendered, fresh: &Rendered, said: &dyn Fn() -> String) {
        fn list<T: PartialEq + std::fmt::Debug>(what: &str, a: &[T], b: &[T]) -> Option<String> {
            let at = (0..a.len().max(b.len())).find(|at| a.get(*at) != b.get(*at))?;
            Some(format!("{what} {at} is {:#?}, not {:#?}", a.get(at), b.get(at)))
        }
        let differs = list("piece", &followed.pieces, &fresh.pieces)
            .or_else(|| list("block", &followed.blocks, &fresh.blocks))
            .or_else(|| list("region", &followed.regions, &fresh.regions))
            .or_else(|| list("line", &followed.lines, &fresh.lines));
        assert!(differs.is_none(), "{}: {}", said(), differs.unwrap_or_default());
        assert!(followed == fresh, "{}: other than in what is drawn", said());
    }

    /// What reading a layout of `text` relies on, whatever the text means:
    /// each source line in its place, and every index and byte in bounds.
    fn sound(text: &str, rendered: &Rendered) -> Result<(), String> {
        let buffer = Buffer::new(text);
        let ensure = |holds: bool, what: &str, at: usize| if holds { Ok(()) } else { Err(format!("{what} {at}")) };
        ensure(rendered.lines.len() == buffer.lines(), "lines", rendered.lines.len())?;
        let pieces = |range: &Range<usize>| range.start <= range.end && range.end <= rendered.pieces.len();
        for (line, place) in rendered.lines.iter().enumerate() {
            let source = buffer.line_start(line)..buffer.line_start(line + 1);
            let region = rendered.regions.get(place.region).is_some_and(|region| region.lines.contains(&line));
            ensure(place.source == source && region && pieces(&place.pieces), "line", line)?;
        }
        for (index, region) in rendered.regions.iter().enumerate() {
            let block = region.block.is_none_or(|block| block < rendered.blocks.len());
            ensure(block && pieces(&region.pieces), "region", index)?;
        }
        for (index, block) in rendered.blocks.iter().enumerate() {
            let parent = block.parent.is_none_or(|parent| parent < index);
            ensure(parent && text.get(block.source.clone()).is_some(), "block", index)?;
        }
        for (index, piece) in rendered.pieces.iter().enumerate() {
            let lines = match piece {
                Piece::Line(line) => std::slice::from_ref(line),
                Piece::Visual(visual) => &visual.fallback,
            };
            let spans = lines.iter().flat_map(|line| &line.spans);
            let block = piece.block().is_none_or(|block| block < rendered.blocks.len());
            let exact = |span: &Span| span.exact().is_none_or(|source| text.get(source.clone()) == Some(&span.text));
            ensure(block && spans.into_iter().all(exact), "piece", index)?;
            for written in lines.iter().flat_map(|line| &line.cells).filter_map(|cell| cell.written.as_ref()) {
                let inside = written.within.start <= written.text.start && written.text.end <= written.within.end;
                ensure(inside && text.get(written.within.clone()).is_some(), "cell", index)?;
            }
        }
        Ok(())
    }

    /// Whether a text defines a footnote, which makes marks in links and
    /// images anywhere into marks.
    fn noted(text: &str) -> bool {
        let start = super::super::front_matter(text).map_or(0, |front| front.end);
        Parser::new_ext(&text[start..], Options::ENABLE_FOOTNOTES | Options::ENABLE_TABLES)
            .any(|event| matches!(event, Event::Start(Tag::FootnoteDefinition(_))))
    }

    fn plain() -> Styles {
        Styles::terminal(false)
    }

    /// Follows one edit, and says what differs from the layout of the text.
    fn edited(text: &str, at: Range<usize>, with: &str) -> (Rendered, Rendered, Spliced) {
        let mut followed = render(text, 40, &plain());
        let mut now = text.to_string();
        now.replace_range(at, with);
        let made = followed.follow(&Arc::from(now.as_str()), &plain());
        (followed, render(&now, 40, &plain()), made)
    }

    /// An edit in each kind of block, joining and splitting them.
    #[test]
    fn a_layout_follows_an_edit_in_every_kind_of_block() {
        let at = |needle: &str| MIXED.find(needle).unwrap_or_else(|| panic!("no {needle:?}"));
        for newline in ["\n", "\r\n"] {
            for (needle, taken, with) in [
                ("title: x", 0, "sub"),
                ("*title*", 0, "new "),
                ("bold", 4, ""),
                ("a [link]", 0, "\n\n"),
                ("One", 0, "- "),
                ("\n\n\n- one", 2, ""),
                ("two\n", 3, "**2**"),
                ("more of", 0, "even "),
                ("- [ ] three", 0, "\n"),
                ("said", 0, "un"),
                ("in it", 0, "\n"),
                ("| 1 |", 0, "| 0 | 0 |\n"),
                ("`2`", 3, "\\|"),
                ("let\ta", 0, "x\n"),
                ("=\nright", 1, ""),
                ("* star", 0, "\n"),
                ("alt]", 0, "new "),
                ("x\n</div>", 0, "<b>"),
                ("in a list", 0, "deep "),
                ("second", 0, "a\n3. "),
                ("a note", 0, "long "),
                ("indented", 0, "more "),
                ("***", 3, "words"),
                ("graph", 5, "flow"),
                ("Last.", 5, ""),
                ("Last.\n", 6, "the end\n\n\n"),
            ] {
                let turned = |text: &str| text.replace('\n', newline);
                let start = turned(&MIXED[..at(needle)]).len();
                let end = start + turned(&MIXED[at(needle)..at(needle) + taken]).len();
                let (followed, fresh, made) = edited(&turned(MIXED), start..end, &turned(with));
                same(&followed, &fresh, &|| format!("{with:?} at {needle:?}"));
                assert!(made.is.len() < fresh.blocks.len() / 2, "{needle:?}: {made:?} of {}", fresh.blocks.len());
            }
        }
    }

    /// A long code block waits for its colours.
    #[test]
    fn code_too_long_to_highlight_while_drawing_stays_plain() {
        let styles = Styles::terminal(true);
        let text = format!("Before.\n\n```rust\n{}```\n\nAfter.\n", "let a = 1;\n".repeat(HIGHLIGHTED / 10));
        let mut followed = render(&text, 40, &styles);
        followed.follow(&Arc::from(text.replacen("let", "lets", 1)), &styles);
        followed.highlight(None, &styles);
        assert_eq!(followed.plain.len(), 1);
    }

    #[test]
    fn a_short_text_or_one_all_changed_is_laid_out_whole() {
        // The second takes out a link's definition.
        let link = ("[r]\n\n[r]: x.md\n", "[r]\n");
        for (was, is) in [("", "x"), link, ("one\n", "two\n"), ("a\n\nb\n", ""), (MIXED, "new\n")] {
            let mut followed = render(was, 40, &plain());
            assert!(followed.follow(&Arc::from(is), &plain()).whole, "{was:?} to {is:?}");
            same(&followed, &render(is, 40, &plain()), &|| format!("{was:?} to {is:?}"));
        }
    }

    /// Whatever is typed, pasted or deleted, one edit after another: where
    /// the text after the blocks laid out again still means what it did, the
    /// layout is the one the whole text has. Where it does not, everything
    /// before those blocks is, and every line and byte is accounted for.
    #[test]
    fn after_any_edits_a_layout_is_that_of_the_text_but_where_their_meaning_reaches() {
        let pieces = [
            "a",
            " ",
            "\n",
            "\n\n",
            "x y",
            "\u{8a9e}",
            "*",
            "**",
            "`",
            "```",
            "```\n",
            "- ",
            "1. ",
            "> ",
            "# ",
            "    ",
            "\t",
            "|",
            "\n| q |\n| - |\n",
            "---\n",
            "===\n",
            "<div>",
            "<!--",
            "-->",
            "[",
            "](u)",
            "[z]: y\n",
            "[^n]",
            "![i](p)",
            "\r\n",
            "\\",
        ];
        let (mut exact, mut reached, mut ahead, mut whole) = (0, 0, 0, 0);
        for seed in 1..=24_usize {
            // Numbers from a fixed start, the same on every run.
            let mut state = seed;
            let mut next = |below: usize| {
                state = (state * 1_103_515_245 + 12_345) % 2_147_483_648;
                (state / 65_536) % below
            };
            let mut text = MIXED.to_string();
            if seed % 3 == 0 {
                text = text.replace('\n', "\r\n");
            }
            let mut followed = render(&text, 30, &plain());
            let mut stale = false;
            for step in 0..50 {
                let was = text.clone();
                let boundary = |text: &str, mut at: usize| {
                    while !text.is_char_boundary(at) {
                        at -= 1;
                    }
                    at
                };
                let from = boundary(&text, next(text.len() + 1));
                let most = if next(6) == 0 { 60 } else { 4 };
                let taken = if next(2) == 0 { 0 } else { 1 + next(most) };
                let to = boundary(&text, (from + taken).min(text.len())).max(from);
                let with = if next(4) == 0 { "" } else { pieces[next(pieces.len())] };
                text.replace_range(from..to, with);
                let said =
                    || format!("seed {seed}, step {step}: {:?} became {with:?} at {from} of {was:?}", &was[from..to]);

                let before = followed.references.clone();
                let fresh = render(&text, 30, &plain());
                let made = followed.follow(&Arc::from(text.as_str()), &plain());
                if made.whole {
                    same(&followed, &fresh, &said);
                    stale = false;
                    whole += 1;
                    continue;
                }
                // Read as before from the first block kept after them on.
                // With only blank lines there, up to the last block's end.
                let defined = before != fresh.references || noted(&was) != noted(&text);
                let clean = !stale && !defined;
                let next_block = followed.blocks.get(made.is.end).or(followed.blocks.last());
                stale |= defined || next_block.is_some_and(|block| !fresh.blocks.contains(block));
                // A footnote's mark, in a link, is one only where it is defined.
                let blocks = &followed.blocks[made.is.clone()];
                let laid = blocks.first().map_or(0, |block| block.source.start)
                    ..blocks.iter().map(|block| block.source.end).max().unwrap_or(0);
                stale |= text[laid].contains("[^");
                if stale {
                    reached += 1;
                    if clean {
                        let kept = 0..made.pieces.start;
                        assert!(fresh.pieces.get(kept.clone()) == followed.pieces.get(kept), "before it: {}", said());
                        ahead += 1;
                    }
                    sound(&text, &followed).unwrap_or_else(|why| panic!("{why}: {}", said()));
                } else {
                    exact += 1;
                    same(&followed, &fresh, &said);
                }
                // The layout of the whole text arrives, now and then.
                if next(2) == 0 {
                    (followed, stale) = (fresh, false);
                }
            }
        }
        let counts =
            format!("{exact} the same, {reached} reached on, {ahead} of them for the first time, {whole} whole");
        assert!(exact > 300 && reached > 100 && ahead > 50, "{counts}");
    }

    /// Code keeps its colours beside an edit; what is edited has them again
    /// once it is asked for.
    #[test]
    fn code_keeps_its_colours_and_edited_code_gets_them_when_asked() {
        let styles = Styles::terminal(true);
        let text = "Before.\n\n```rust\nlet a = \"one\";\n```\n\nBetween.\n\n- in\n\n  ```rust\n  fn b() {}\n\n  // c\n  ```\n\nAfter.\n\nLast.\n";
        for (needle, plain) in [("Between", 0), ("Before", 0), ("After", 0), ("one", 1), ("in\n", 0), ("b()", 1)] {
            let mut followed = render(text, 40, &styles);
            let is = text.replacen(needle, &format!("x{needle}"), 1);
            let fresh = render(&is, 40, &styles);
            followed.follow(&Arc::from(is.as_str()), &styles);
            assert_eq!(followed.plain.len(), plain, "{needle:?}");
            // The open block waits; an edit elsewhere leaves it so.
            let open = followed.plain.first().copied();
            followed.highlight(open, &styles);
            assert_eq!(followed.plain.len(), plain, "{needle:?}");
            followed.highlight(None, &styles);
            same(&followed, &fresh, &|| needle.to_string());
        }
        // An edit before a plain block moves it.
        let mut followed = render(text, 40, &styles);
        let one = text.replace("fn b", "fn bc");
        followed.follow(&Arc::from(one.as_str()), &styles);
        let two = one.replace("Before.", "# New\n\nBefore.");
        followed.follow(&Arc::from(two.as_str()), &styles);
        followed.highlight(None, &styles);
        same(&followed, &render(&two, 40, &styles), &|| two.clone());
    }
}
