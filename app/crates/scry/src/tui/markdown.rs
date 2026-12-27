//! Markdown to styled, wrapped lines that keep their source ranges.
//!
//! `pulldown-cmark` parses with byte ranges; this module lays the events
//! out at a width and keeps, for every span, the bytes of the document it
//! came from, and for every line, the innermost block it belongs to. Blocks
//! record their kind and source range (a task item also its `[ ]` marker),
//! with their enclosing block, so that what a key does can go by the block
//! the cursor is in. Images and Mermaid diagrams become [`Visual`]s, laid
//! out later when their pictures are ready, each with the text that stands
//! in for it. [`places`] adds where each source line is drawn, and
//! [`splice`] keeps a layout in step with a text being edited. The text is
//! only ever read: nothing here rewrites the document.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use pulldown_cmark::{BrokenLink, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd};
use ratatui::style::{Modifier, Style};

use super::buffer::columns;
use super::glyphs::width as cells;
use super::highlight;
use super::style::{Role, Styles};

mod cells;
mod places;
mod splice;

pub use cells::{Cell, Written};
use places::Leaf;
pub use places::{Place, Region};
pub use splice::Spliced;

/// Text with a style and the document bytes it stands for, when it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    pub source: Option<Range<usize>>,
    /// The text is its source bytes, so a byte of one is that byte of the
    /// other; not so for `&` written `&amp;`, or a line break drawn as a space.
    pub exact: bool,
}

impl Span {
    /// Text the layout adds, which shows no document bytes.
    pub fn plain(text: impl Into<String>, style: Style) -> Self {
        Self { text: text.into(), style, source: None, exact: false }
    }

    /// Text that stands for `source`, a range of `document`.
    pub fn shown(text: impl Into<String>, style: Style, source: Range<usize>, document: &str) -> Self {
        let mut span = Self::plain(text, style);
        span.stands_for(source, document);
        span
    }

    /// Makes the span stand for `source`, a range of `document`.
    pub fn stands_for(&mut self, source: Range<usize>, document: &str) {
        self.exact = document.get(source.clone()) == Some(&self.text);
        self.source = Some(source);
    }

    /// The document bytes the text is, when it is exactly those.
    pub fn exact(&self) -> Option<&Range<usize>> {
        self.source.as_ref().filter(|_| self.exact)
    }

    /// A part of the span's text, with its bytes when they are known, else
    /// the span's.
    fn part(&self, bytes: Range<usize>) -> Self {
        let source = match &self.source {
            Some(source) if self.exact => Some(source.start + bytes.start..source.start + bytes.end),
            other => other.clone(),
        };
        Self { text: self.text[bytes].to_string(), style: self.style, source, exact: self.exact }
    }
}

/// One laid-out line and the innermost block it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub spans: Vec<Span>,
    pub block: Option<usize>,
    /// The cells of a Markdown table's line, one for each column.
    pub cells: Vec<Cell>,
}

impl Line {
    pub fn new(spans: Vec<Span>, block: Option<usize>) -> Self {
        Self { spans, block, cells: Vec::new() }
    }

    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
    }

    /// A blank line between blocks, drawn for no block.
    fn is_gap(&self) -> bool {
        self.spans.is_empty() && self.block.is_none()
    }

    /// The document bytes the line shows, from its first to its last span.
    pub fn source(&self) -> Option<Range<usize>> {
        let mut sources = self.spans.iter().filter_map(|span| span.source.clone());
        let first = sources.next()?;
        let last = sources.next_back().unwrap_or_else(|| first.clone());
        Some(first.start..last.end.max(first.end))
    }
}

/// What a block is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Heading(u8),
    Paragraph,
    Quote,
    List,
    Item,
    /// A task item and its `[ ]` or `[x]` marker.
    Task {
        checked: bool,
        marker: Range<usize>,
    },
    Code(String),
    Rule,
    Table,
    /// The metadata before a document's text, between `---` or `+++` lines.
    FrontMatter,
    Html,
    Image,
    Diagram,
}

/// A block of the document: its kind, its bytes and its enclosing block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub source: Range<usize>,
    pub parent: Option<usize>,
}

/// What a visual shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Embed {
    /// An image by its destination as written, and its alt text.
    Image { dest: String, alt: String },
    /// A Mermaid diagram's source.
    Mermaid { source: String },
}

/// An image or a diagram, with the lines that stand in for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visual {
    pub embed: Embed,
    pub block: usize,
    pub fallback: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Line(Line),
    Visual(Visual),
}

impl Piece {
    pub fn block(&self) -> Option<usize> {
        match self {
            Self::Line(line) => line.block,
            Self::Visual(visual) => Some(visual.block),
        }
    }
}

/// A document laid out at one width.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    pub pieces: Vec<Piece>,
    pub blocks: Vec<Block>,
    /// What the document's lines are parts of, in order: each source line
    /// is in exactly one. Only Markdown has them, and `lines`.
    pub regions: Vec<Region>,
    /// Where each source line is drawn, the lines being those of the
    /// document's [`Buffer`](super::buffer::Buffer).
    pub lines: Vec<Place>,
    /// The Markdown it is of; empty for what is not Markdown.
    pub text: Arc<str>,
    /// Where each link definition of the text leads, by its label as links
    /// find it ([`label`]).
    pub references: BTreeMap<String, String>,
    /// The code blocks not highlighted yet, as when they were just edited.
    pub plain: BTreeSet<usize>,
    /// The width it was laid out at, in cells.
    pub width: u16,
    /// A data file's fold markers, by piece: the path each line's marker
    /// folds and unfolds (spec 023, Data files 1). Markdown has none.
    pub folds: BTreeMap<usize, String>,
    /// The block whose sideways bar is on the view's bottom row, as
    /// Source's is, rather than under its last line: a CSV or TSV table
    /// (spec 023, Data files 2). Markdown has none.
    pub pinned: Option<usize>,
}

impl Rendered {
    /// The code blocks, front matter and tables wider than the layout, which do not wrap
    /// but scroll sideways: each block's widest line, in cells.
    pub fn wide(&self) -> BTreeMap<usize, usize> {
        self.wide_in(0..self.pieces.len())
    }

    /// Those of [`Rendered::wide`] that some pieces are of.
    pub fn wide_in(&self, pieces: Range<usize>) -> BTreeMap<usize, usize> {
        let mut wide = BTreeMap::new();
        for piece in &self.pieces[pieces] {
            let Piece::Line(line) = piece else { continue };
            let Some(block) = line.block else { continue };
            if !matches!(
                self.blocks.get(block).map(|found| &found.kind),
                Some(Kind::Code(_) | Kind::FrontMatter | Kind::Table)
            ) {
                continue;
            }
            let width: usize = spans_width(&line.spans);
            let widest = wide.entry(block).or_insert(0);
            *widest = width.max(*widest);
        }
        wide.retain(|_, widest| *widest > usize::from(self.width));
        wide
    }

    /// The innermost block holding a byte of the document.
    pub fn block_at(&self, offset: usize) -> Option<usize> {
        self.blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| block.source.contains(&offset))
            .min_by_key(|(_, block)| block.source.len())
            .map(|(index, _)| index)
    }

    /// The first piece showing a byte at or after `offset`: where a reading
    /// position in the source lands in the rendering.
    pub fn piece_at(&self, offset: usize) -> Option<usize> {
        // A table's rule is drawn with no bytes in it.
        if let Some(place) = self.place_at(offset)
            && let Some(Piece::Line(line)) = self.pieces[place.pieces.clone()].first()
            && line.block.is_some()
            && line.source().is_none()
        {
            return Some(place.pieces.start);
        }
        let start = |piece: &Piece| match piece {
            Piece::Line(line) => line.source().map(|range| range.end.max(range.start + 1)),
            Piece::Visual(visual) => self.blocks.get(visual.block).map(|block| block.source.end),
        };
        self.pieces.iter().position(|piece| start(piece).is_some_and(|end| end > offset))
    }

    /// The first byte a piece shows; for a line that shows none, such as a
    /// table's rule, where the source line it is drawn for starts. None for
    /// a gap, whose blank lines [`lines`](Self::lines) has.
    pub fn offset_of(&self, piece: usize) -> Option<usize> {
        match self.pieces.get(piece)? {
            Piece::Line(line) => line.source().map(|range| range.start).or_else(|| {
                let start = self.blocks.get(line.block?)?.source.start;
                let place = self.lines.iter().find(|place| place.pieces.contains(&piece));
                Some(place.map_or(start, |place| start.max(place.source.start)))
            }),
            Piece::Visual(visual) => Some(self.blocks.get(visual.block)?.source.start),
        }
    }

    /// The place of the source line holding a byte of the document.
    pub fn place_at(&self, offset: usize) -> Option<&Place> {
        let next = self.lines.partition_point(|place| place.source.start <= offset);
        self.lines.get(next.checked_sub(1)?)
    }
}

/// An open container and how its lines are prefixed.
#[derive(Clone, Debug)]
enum Container {
    Quote {
        block: usize,
    },
    List {
        next: Option<u64>,
        block: usize,
    },
    /// A list item: its block, its bullet until its first line is out, and
    /// the indent of its later lines.
    Item {
        block: usize,
        bullet: Option<String>,
        indent: usize,
    },
}

struct Table {
    block: usize,
    rows: Vec<Row>,
    head: usize,
}

struct Row {
    /// Where its source line starts.
    start: usize,
    cells: Vec<Vec<Span>>,
}

/// A code block being read.
struct Code {
    language: String,
    text: String,
    /// The parts of `text` as the parser gave them: each a range of `text`,
    /// the document bytes it is from, and whether it is exactly those.
    /// Indented, or in a list or quote, a block's text is not one run of
    /// the document.
    parts: Vec<(Range<usize>, Range<usize>, bool)>,
    block: usize,
}

/// A link being read.
struct Link {
    dest: String,
    /// Written with its address after it, as `[text](address)`.
    inline: bool,
}

struct Layout<'a> {
    text: &'a str,
    width: usize,
    /// The roles spans are drawn in.
    roles: &'a Styles,
    out: Rendered,
    containers: Vec<Container>,
    /// Inline spans of the block being filled.
    inline: Vec<Span>,
    /// The block lines go to now.
    block: Option<usize>,
    styles: Vec<Style>,
    /// A blank line goes before the next top-level block.
    gap: bool,
    /// An image being read: destination, alt text, block.
    image: Option<(String, String, usize)>,
    code: Option<Code>,
    table: Option<Table>,
    link: Vec<Link>,
    /// Where the inline source read so far ends.
    read: usize,
    /// The paragraph, heading or other block without blocks in it that is
    /// being read, and those read before it.
    leaf: Option<Leaf>,
    leaves: Vec<Leaf>,
    /// The source position of lines drawn with no bytes of their own, by piece.
    leads: BTreeMap<usize, usize>,
    /// Code blocks are highlighted, not listed as plain.
    highlight: bool,
}

fn heading(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

impl<'a> Layout<'a> {
    fn new(text: &'a str, width: u16, roles: &'a Styles) -> Self {
        Self {
            text,
            width: usize::from(width.max(8)),
            roles,
            out: Rendered::default(),
            containers: Vec::new(),
            inline: Vec::new(),
            block: None,
            styles: vec![roles.of(Role::Text)],
            gap: false,
            image: None,
            code: None,
            table: None,
            link: Vec::new(),
            read: 0,
            leaf: None,
            leaves: Vec::new(),
            leads: BTreeMap::new(),
            highlight: true,
        }
    }

    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or_default()
    }

    fn push_style(&mut self, add: Style) {
        let style = self.style().patch(add);
        self.styles.push(style);
    }

    fn pop_style(&mut self) {
        if self.styles.len() > 1 {
            self.styles.pop();
        }
    }

    fn open(&mut self, kind: Kind, source: Range<usize>) -> usize {
        let parent = self.containers.last().map(|container| match container {
            Container::Quote { block } | Container::List { block, .. } | Container::Item { block, .. } => *block,
        });
        self.out.blocks.push(Block { kind, source, parent });
        self.out.blocks.len() - 1
    }

    /// A quote's or list item's range from its mark, past blanks and
    /// `marks`: after a tab that is partly the indent of the block around
    /// it, the parser starts it before the tab, or on the line above.
    fn marked(&self, range: Range<usize>, marks: &[char]) -> Range<usize> {
        let before = |c: char| c.is_whitespace() || marks.contains(&c);
        let start = range.end - self.text[range.clone()].trim_start_matches(before).len();
        if start < range.end { start..range.end } else { range }
    }

    /// Inside a list item, a paragraph belongs to the item.
    fn in_item(&self) -> Option<usize> {
        match self.containers.last() {
            Some(Container::Item { block, .. }) => Some(*block),
            _ => None,
        }
    }

    /// A block without blocks in it starts, for the document's regions.
    fn begin(&mut self, block: Option<usize>, source: Range<usize>) {
        self.finish();
        let at = self.out.pieces.len();
        self.leaf = Some(Leaf { block, source, pieces: at..at });
    }

    /// The block begun, if one is, has all its lines out.
    fn finish(&mut self) {
        let Some(mut leaf) = self.leaf.take() else { return };
        leaf.pieces.end = self.out.pieces.len();
        // The blank line before a block is not a part of it.
        if matches!(self.out.pieces.get(leaf.pieces.start), Some(Piece::Line(line)) if line.is_gap()) {
            leaf.pieces.start += 1;
        }
        self.leaves.push(leaf);
    }

    /// Inline source: a part of the block begun, or of the text a tight
    /// list item has without a paragraph.
    fn inline_source(&mut self, range: &Range<usize>) {
        if let Some(leaf) = &mut self.leaf {
            leaf.source.end = leaf.source.end.max(range.end);
        } else {
            self.block = self.in_item().or(self.block);
            self.begin(self.block, range.clone());
        }
    }

    /// Adds a span to the table cell or the inline text being read.
    fn push(&mut self, span: Span) {
        match &mut self.table {
            Some(table) => {
                if let Some(cell) = table.rows.last_mut().and_then(|row| row.cells.last_mut()) {
                    cell.push(span);
                }
            }
            None => self.inline.push(span),
        }
    }

    /// The prefix of the next line: quote bars and list indents, with an
    /// item's bullet on its first line.
    fn prefix(&mut self) -> String {
        let mut prefix = String::new();
        for container in &mut self.containers {
            match container {
                Container::Quote { .. } => prefix.push_str("│ "),
                Container::List { .. } => {}
                Container::Item { bullet, indent, .. } => match bullet.take() {
                    Some(bullet) => prefix.push_str(&bullet),
                    None => prefix.push_str(&" ".repeat(*indent)),
                },
            }
        }
        prefix
    }

    fn top_level(&self) -> bool {
        self.containers.is_empty()
    }

    /// A blank line before a top-level block that follows another.
    fn separate(&mut self) {
        if self.gap && self.top_level() {
            self.out.pieces.push(Piece::Line(Line::new(Vec::new(), None)));
        }
        self.gap = false;
    }

    fn emit(&mut self, spans: Vec<Span>, block: Option<usize>) {
        self.separate();
        let prefix = self.prefix();
        let mut line = Vec::new();
        if !prefix.is_empty() {
            line.push(Span::plain(prefix, self.roles.of(Role::TextMuted)));
        }
        line.extend(spans);
        self.out.pieces.push(Piece::Line(Line::new(line, block)));
    }

    /// The line just out is drawn for the source line holding `at`.
    fn lead(&mut self, at: usize) {
        self.leads.insert(self.out.pieces.len().saturating_sub(1), at);
    }

    /// Lays the inline spans out as wrapped lines of the current block.
    fn flush(&mut self) {
        if self.inline.is_empty() {
            return;
        }
        let spans = std::mem::take(&mut self.inline);
        let block = self.block;
        let used = cells(&self.peek_prefix());
        let width = self.width.saturating_sub(used).max(4);
        for segment in spans.split(|span| span.text == "\n") {
            for line in wrap(segment, width) {
                self.emit(line, block);
            }
        }
    }

    /// The prefix without taking a bullet.
    fn peek_prefix(&self) -> String {
        self.containers
            .iter()
            .map(|container| match container {
                Container::Quote { .. } => "│ ".to_string(),
                Container::List { .. } => String::new(),
                Container::Item { bullet: Some(bullet), .. } => bullet.clone(),
                Container::Item { indent, .. } => " ".repeat(*indent),
            })
            .collect()
    }

    fn text(&mut self, text: &str, range: Range<usize>) {
        if let Some((_, alt, _)) = &mut self.image {
            alt.push_str(text);
            return;
        }
        if let Some(code) = &mut self.code {
            let start = code.text.len();
            code.text.push_str(text);
            let exact = self.text.get(range.clone()) == Some(text);
            code.parts.push((start..code.text.len(), range, exact));
            return;
        }
        self.push(Span::shown(text, self.style(), range, self.text));
    }

    /// Inline code as its text, without its backticks: exact where that is
    /// what is written, which a line break or a cell's `\|` is not.
    fn inline_code(&mut self, code: &str, range: &Range<usize>) {
        let style = self.style().patch(self.roles.of(Role::TextSoft));
        let written = &self.text[range.clone()];
        let ticks = written.bytes().take_while(|byte| *byte == b'`').count();
        let inner = range.start + ticks..range.end.saturating_sub(ticks).max(range.start + ticks);
        let written = self.text.get(inner.clone()).unwrap_or_default();
        let code = without_doubled(code, written);
        // One blank at each end may be left out.
        let blank = line_break(written).or_else(|| written.starts_with(' ').then_some(1));
        let parts = [Some(0), blank].into_iter().flatten().find_map(|from| code_parts(code, written, from));
        match parts {
            Some(parts) => {
                for (shown, source) in parts {
                    let source = inner.start + source.start..inner.start + source.end;
                    self.push(Span::shown(&code[shown], style, source, self.text));
                }
            }
            None => self.push(Span::shown(code, style, inner, self.text)),
        }
    }

    /// A link's address after its text. `rest` is the link's source after
    /// that text, where the address is found when it is written there.
    fn address(&mut self, link: &Link, rest: Range<usize>) {
        let style = self.roles.of(Role::TextMuted);
        self.push(Span::plain(" ", style));
        let shown = format!("({})", link.dest);
        let written = self.text.get(rest.clone()).filter(|_| link.inline).unwrap_or_default();
        let found = |text: &str| {
            let at = rest.start + written.find(text)?;
            Some(at..at + text.len())
        };
        if let Some(whole) = found(&shown) {
            self.push(Span::shown(shown, style, whole, self.text));
        } else if let Some(dest) = found(&link.dest) {
            self.push(Span::shown("(", style, rest.start..dest.start, self.text));
            self.push(Span::shown(link.dest.as_str(), style, dest.clone(), self.text));
            self.push(Span::shown(")", style, dest.end..rest.end, self.text));
        } else {
            self.push(Span::shown(shown, style, rest, self.text));
        }
    }

    /// Front matter as written, its delimiters too.
    fn front_matter(&mut self, range: Range<usize>) {
        let block = self.open(Kind::FrontMatter, range.clone());
        self.begin(Some(block), range.clone());
        self.source_lines(&self.text[range.clone()], range, Some(block));
        self.finish();
        self.gap = true;
    }

    /// A line for each line of `text`, muted. `range` is where it is from.
    fn source_lines(&mut self, text: &str, range: Range<usize>, block: Option<usize>) {
        let style = self.roles.of(Role::TextMuted);
        let exact = self.text.get(range.clone()) == Some(text);
        let mut start = range.start;
        for raw in text.split_inclusive('\n') {
            let line = bare(raw);
            let source = if exact { start..start + line.len() } else { range.clone() };
            start += raw.len();
            self.emit(vec![Span::shown(line, style, source, self.text)], block);
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        match tag {
            Tag::Paragraph => {
                self.block = Some(match self.in_item() {
                    Some(item) => item,
                    None => self.open(Kind::Paragraph, range.clone()),
                });
                self.begin(self.block, range);
            }
            Tag::Heading { level, .. } => {
                self.flush();
                let level = heading(level);
                self.block = Some(self.open(Kind::Heading(level), range.clone()));
                self.begin(self.block, range);
                let mut add = self.roles.of(Role::TitleFocused).add_modifier(Modifier::BOLD);
                if level == 1 {
                    add = add.add_modifier(Modifier::UNDERLINED);
                }
                self.push_style(add);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.finish();
                self.separate();
                let block = self.open(Kind::Quote, self.marked(range, &[]));
                self.block = Some(block);
                self.containers.push(Container::Quote { block });
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or_default().to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                let kind =
                    if language.eq_ignore_ascii_case("mermaid") { Kind::Diagram } else { Kind::Code(language.clone()) };
                let block = self.open(kind, range.clone());
                self.begin(Some(block), range);
                self.code = Some(Code { language, text: String::new(), parts: Vec::new(), block });
            }
            Tag::HtmlBlock => {
                self.flush();
                self.block = Some(self.open(Kind::Html, range.clone()));
                self.begin(self.block, range);
            }
            Tag::List(start) => {
                self.flush();
                self.finish();
                if self.top_level() {
                    self.separate();
                }
                let block = self.open(Kind::List, range);
                self.containers.push(Container::List { next: start, block });
            }
            Tag::Item => {
                self.flush();
                self.finish();
                let bullet = match self.containers.last_mut() {
                    Some(Container::List { next: Some(n), .. }) => {
                        let bullet = format!("{n}. ");
                        *n += 1;
                        bullet
                    }
                    _ => "• ".to_string(),
                };
                let block = self.open(Kind::Item, self.marked(range, &['>']));
                self.block = Some(block);
                let indent = cells(&bullet);
                self.containers.push(Container::Item { block, bullet: Some(bullet), indent });
            }
            Tag::Table(_) => {
                self.flush();
                let block = self.open(Kind::Table, range.clone());
                self.begin(Some(block), range);
                self.table = Some(Table { block, rows: Vec::new(), head: 0 });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.rows.push(Row { start: range.start, cells: Vec::new() });
                }
            }
            Tag::TableCell => {
                if let Some(row) = self.table.as_mut().and_then(|table| table.rows.last_mut()) {
                    row.cells.push(Vec::new());
                }
            }
            Tag::Emphasis => self.push_style(Style::new().add_modifier(Modifier::ITALIC)),
            Tag::Strong => self.push_style(Style::new().add_modifier(Modifier::BOLD)),
            Tag::Strikethrough => self.push_style(Style::new().add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { link_type, dest_url, .. } => {
                self.push_style(self.roles.of(Role::TextAccent).add_modifier(Modifier::UNDERLINED));
                self.link.push(Link { dest: dest_url.to_string(), inline: link_type == LinkType::Inline });
            }
            Tag::Image { dest_url, .. } => {
                self.flush();
                let block = self.open(Kind::Image, range);
                self.image = Some((dest_url.to_string(), String::new(), block));
            }
            _ => self.push_style(Style::new()),
        }
    }

    fn end(&mut self, tag: TagEnd, range: &Range<usize>) {
        match tag {
            TagEnd::Paragraph => {
                self.flush();
                self.finish();
                self.gap = true;
            }
            TagEnd::Heading(_) => {
                self.flush();
                self.finish();
                self.pop_style();
                self.gap = true;
            }
            TagEnd::BlockQuote(_) | TagEnd::List(_) => {
                self.flush();
                self.finish();
                self.containers.pop();
                self.gap = true;
            }
            TagEnd::CodeBlock => {
                if let Some(code) = self.code.take() {
                    self.code_block(&code);
                }
                self.finish();
                self.gap = true;
            }
            TagEnd::HtmlBlock => {
                self.finish();
                self.gap = true;
            }
            TagEnd::Item => {
                self.flush();
                // An item that ends before its first line still shows its bullet.
                if let Some(Container::Item { bullet: Some(_), block, .. }) = self.containers.last() {
                    let block = *block;
                    let start = self.out.blocks[block].source.start;
                    if self.leaf.is_none() {
                        self.begin(Some(block), start..start);
                    }
                    self.emit(Vec::new(), Some(block));
                    self.lead(start);
                }
                self.finish();
                self.containers.pop();
                self.block = self.in_item();
            }
            TagEnd::Table => {
                if let Some(table) = self.table.take() {
                    self.table_lines(table);
                }
                self.finish();
                self.gap = true;
            }
            TagEnd::TableHead => {
                if let Some(table) = &mut self.table {
                    table.head = table.rows.len();
                }
            }
            TagEnd::Link => {
                self.pop_style();
                if let Some(link) = self.link.pop()
                    && !link.dest.starts_with('#')
                    && self.image.is_none()
                {
                    self.address(&link, self.read.max(range.start)..range.end);
                }
            }
            TagEnd::Image => {
                if let Some((dest, alt, block)) = self.image.take() {
                    self.visual_image(dest, alt, block);
                }
            }
            TagEnd::TableRow | TagEnd::TableCell => {}
            _ => self.pop_style(),
        }
    }

    fn visual_image(&mut self, dest: String, alt: String, block: usize) {
        self.separate();
        let source = self.out.blocks[block].source.clone();
        let label = if alt.is_empty() { dest.clone() } else { alt.clone() };
        let fallback = vec![Line::new(
            vec![Span::shown(
                format!("[image: {label}]"),
                self.roles.of(Role::TextMuted).add_modifier(Modifier::ITALIC),
                source,
                self.text,
            )],
            Some(block),
        )];
        self.out.pieces.push(Piece::Visual(Visual { embed: Embed::Image { dest, alt }, block, fallback }));
    }

    /// A code block: highlighted lines, or a diagram with its source as the
    /// fallback. Each span maps to its own bytes.
    fn code_block(&mut self, code: &Code) {
        let block = code.block;
        let diagram = self.out.blocks[block].kind == Kind::Diagram;
        let mut lines = Vec::new();
        let mut start = 0;
        for raw in code.text.split_inclusive('\n') {
            let mut line = vec![Span::plain("  ", Style::new())];
            code_spans(&mut line, code, start..start + bare(raw).len(), self.roles.of(Role::TextSoft));
            lines.push(Line::new(line, Some(block)));
            start += raw.len();
        }
        if !diagram && self.roles.color() {
            if self.highlight {
                highlight_code(lines.iter_mut(), &code.language, self.roles);
            } else {
                self.out.plain.insert(block);
            }
        }
        if diagram {
            self.separate();
            self.out.pieces.push(Piece::Visual(Visual {
                embed: Embed::Mermaid { source: code.text.clone() },
                block,
                fallback: lines,
            }));
        } else {
            for line in lines {
                self.emit(line.spans, line.block);
            }
        }
    }

    fn table_lines(&mut self, mut table: Table) {
        for cell in table.rows.iter_mut().flat_map(|row| &mut row.cells) {
            merge(cell);
        }
        let count = table.rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
        let mut widths = vec![0; count];
        for row in &table.rows {
            for (index, cell) in row.cells.iter().enumerate() {
                widths[index] = widths[index].max(spans_width(cell));
            }
        }
        let dim = self.roles.of(Role::TextMuted);
        for (number, mut row) in table.rows.into_iter().enumerate() {
            row.cells.resize(count, Vec::new());
            let written = cells::written(self.text, row.start, count);
            for (cell, written) in row.cells.iter_mut().zip(&written) {
                // Nothing drawn, it still has its place.
                if let Some(written) = written.as_ref().filter(|_| cell.is_empty()) {
                    cell.push(Span::shown("", self.style(), written.text.clone(), self.text));
                }
                if number < table.head {
                    for span in cell.iter_mut() {
                        span.style = span.style.add_modifier(Modifier::BOLD);
                    }
                }
            }
            self.table_line(row.cells, written, &widths, (" │ ", dim), table.block);
            self.lead(row.start);
            if number + 1 == table.head {
                // It is written on the line after the head's, past the marks
                // of the blocks the table is in.
                let rest = &self.text[row.start..];
                let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
                let head = row.start + end + if rest[end..].starts_with("\r\n") { 2 } else { 1 };
                let marks = |c: char| c.is_whitespace() || c == '>';
                let start = self.text.len() - self.text[head..].trim_start_matches(marks).len();
                let written = cells::written(self.text, start, count);
                let rule = widths.iter().map(|width| vec![Span::plain("─".repeat(*width), dim)]).collect();
                self.table_line(rule, written, &widths, ("─┼─", dim), table.block);
                self.lead(head);
            }
        }
    }

    /// A line of a table, its cells filled to their columns' widths.
    fn table_line(
        &mut self,
        row: Vec<Vec<Span>>,
        written: Vec<Option<Written>>,
        widths: &[usize],
        (between, dim): (&str, Style),
        block: usize,
    ) {
        let mut spans = Vec::new();
        let mut found = Vec::new();
        let mut at = 0;
        for (index, (cell, written)) in row.into_iter().zip(written).enumerate() {
            if index > 0 {
                spans.push(Span::plain(between, dim));
                at += cells(between);
            }
            let (width, used, start) = (widths[index], spans_width(&cell), spans.len());
            spans.extend(cell);
            found.push(Cell { at, width, spans: start..spans.len(), written });
            spans.push(Span::plain(" ".repeat(width.saturating_sub(used)), Style::new()));
            at += width;
        }
        let count = spans.len();
        self.emit(spans, Some(block));
        if let Some(Piece::Line(line)) = self.out.pieces.last_mut() {
            // Past the marks drawn before the line.
            let marks = line.spans.len() - count;
            let left = spans_width(&line.spans[..marks]);
            for cell in &mut found {
                cell.at += left;
                cell.spans = cell.spans.start + marks..cell.spans.end + marks;
            }
            line.cells = found;
        }
    }

    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        if inline(&event) {
            self.inline_source(&range);
        }
        let end = if matches!(event, Event::Start(_)) { self.read } else { range.end };
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag, &range),
            Event::Text(text) => self.text(&text, range),
            Event::Code(code) => match &mut self.image {
                Some((_, alt, _)) => alt.push_str(&code),
                None => self.inline_code(&code, &range),
            },
            // The parser gives a CRLF line in two parts, the second its line
            // break, whose line is out already.
            Event::Html(html) if &*html == "\n" && self.text[..range.start].ends_with('\r') => {}
            Event::Html(html) if html.is_empty() => {
                self.emit(vec![Span::shown("", self.roles.of(Role::TextMuted), range, self.text)], self.block);
            }
            Event::Html(html) => self.source_lines(&html, range, self.block),
            Event::InlineHtml(html) | Event::InlineMath(html) | Event::DisplayMath(html) => {
                let style = self.roles.of(Role::TextMuted);
                self.push(Span::shown(html.to_string(), style, range, self.text));
            }
            Event::FootnoteReference(name) => self.text(&format!("[^{name}]"), range),
            Event::SoftBreak => self.text(" ", range),
            Event::HardBreak => self.push(Span::plain("\n", Style::new())),
            Event::Rule => {
                self.flush();
                let block = self.open(Kind::Rule, range.clone());
                let rule = "─".repeat(self.width.min(60));
                self.begin(Some(block), range.clone());
                self.emit(vec![Span::shown(rule, self.roles.of(Role::TextMuted), range, self.text)], Some(block));
                self.finish();
                self.gap = true;
            }
            Event::TaskListMarker(checked) => {
                if let Some(Container::Item { block, bullet, indent }) = self.containers.last_mut() {
                    let item = *block;
                    let mark = if checked { "[x] " } else { "[ ] " };
                    if let Some(bullet) = bullet {
                        bullet.push_str(mark);
                        *indent = cells(bullet);
                    }
                    if let Some(found) = self.out.blocks.get_mut(item) {
                        found.kind = Kind::Task { checked, marker: range };
                    }
                }
            }
        }
        self.read = end;
    }
}

/// Whether an event is inline text, or starts some.
fn inline(event: &Event<'_>) -> bool {
    match event {
        Event::Start(tag) => {
            matches!(tag, Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } | Tag::Image { .. })
        }
        Event::End(_) | Event::Html(_) | Event::Rule => false,
        _ => true,
    }
}

/// Adds a range of a code block's text to a line, a span for each part
/// of the document it is from. A blank line's one empty span has its
/// place.
fn code_spans(line: &mut Vec<Span>, code: &Code, range: Range<usize>, style: Style) {
    let first = code.parts.partition_point(|(shown, ..)| shown.end <= range.start);
    for (shown, source, exact) in &code.parts[first..] {
        let (from, to) = (range.start.max(shown.start), range.end.min(shown.end));
        if from > to || from == to && !range.is_empty() {
            break;
        }
        let at = |byte: usize| source.start + byte - shown.start;
        let source = if *exact { at(from)..at(to) } else { source.clone() };
        line.push(Span { text: code.text[from..to].to_string(), style, source: Some(source), exact: *exact });
        if to == range.end {
            break;
        }
    }
}

/// Highlights the lines of a code block in `language`, laid out without it:
/// their text is that of the spans with a source.
fn highlight_code<'l>(lines: impl Iterator<Item = &'l mut Line>, language: &str, roles: &Styles) {
    let lines: Vec<&mut Line> = lines.collect();
    let mut text = String::new();
    for line in &lines {
        text.extend(line.spans.iter().filter(|span| span.source.is_some()).map(|span| span.text.as_str()));
        text.push('\n');
    }
    let highlighted = highlight::lines(&text, language, roles, &highlight::Stop::never());
    for (line, styled) in lines.into_iter().zip(highlighted) {
        let mut styled = styled.spans.iter().map(|span| (span.content.len(), span.style));
        let mut now = styled.next();
        for span in std::mem::take(&mut line.spans) {
            let mut from = 0;
            while let Some((left, style)) = now.filter(|_| span.source.is_some() && from < span.text.len()) {
                let to = span.text.len().min(from + left);
                line.spans.push(Span { style, ..span.part(from..to) });
                now = if from + left > to { Some((from + left - to, style)) } else { styled.next() };
                from = to;
            }
            if from == 0 {
                line.spans.push(span);
            } else if from < span.text.len() {
                line.spans.push(span.part(from..span.text.len()));
            }
        }
    }
}

/// A link's label as links find its definition: in any case, a run of
/// blanks as one.
fn label(written: &str) -> String {
    written.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A line without its line break.
fn bare(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

/// The bytes of a line break `text` starts with, and of the indent and
/// quote marks that start the next line.
fn line_break(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("\r\n").or_else(|| text.strip_prefix(['\n', '\r']))?;
    Some(text.len() - rest.trim_start_matches([' ', '\t', '>']).len())
}

/// Inline code's text without the blank more that the parser gives for a
/// CRLF at either end: two for each, one of which it leaves out as for LF.
fn without_doubled<'a>(code: &'a str, written: &str) -> &'a str {
    if code.trim().is_empty() {
        return code;
    }
    let code = code.strip_prefix(' ').filter(|_| written.starts_with("\r\n")).unwrap_or(code);
    let ends = written.trim_end_matches([' ', '\t', '>']).ends_with("\r\n");
    code.strip_suffix(' ').filter(|_| ends).unwrap_or(code)
}

/// The parts of inline code's text with the bytes of `written` each is
/// from, `written` read from `from` on; none when it does not match.
fn code_parts(code: &str, written: &str, from: usize) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    let mut parts: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut at = from;
    // The last part is not a line break, so text right after it joins it.
    let mut exact = false;
    let mut returns = 0;
    for (index, c) in code.char_indices() {
        let mut rest = written.get(at..)?;
        // In a table a `|` is written `\|`.
        if c == '|' && rest.starts_with("\\|") {
            at += 1;
            rest = &rest[1..];
        }
        let end = index + c.len_utf8();
        // The parser gives a CRLF as two blanks: the first is not drawn, and
        // the second is of both.
        if c == ' ' && rest.starts_with("\r\n") && code[end..].starts_with(' ') {
            returns = 1;
            at += 1;
            continue;
        }
        if rest.starts_with(c) {
            match parts.last_mut() {
                Some((shown, source)) if exact && source.end == at => {
                    shown.end = end;
                    source.end = at + c.len_utf8();
                }
                _ => parts.push((index..end, at..at + c.len_utf8())),
            }
            at += c.len_utf8();
            exact = true;
        } else {
            let size = line_break(rest).filter(|_| c == ' ')?;
            // An indent past the list's or quote's own is part of the code.
            let blanks = |text: &str, from: &str| text.len() - from.len();
            let kept = blanks(&code[end..], code[end..].trim_start_matches(' '));
            let indent = blanks(&rest[..size], rest[..size].trim_end_matches(' '));
            let size = size - kept.min(indent);
            parts.push((index..end, at - returns..at + size));
            returns = 0;
            at += size;
            exact = false;
        }
    }
    written.get(at..)?.trim().is_empty().then_some(parts)
}

/// The front matter a document starts with: from a first line `---` or
/// `+++`, not before a blank line, to the line that closes it.
fn front_matter(text: &str) -> Option<Range<usize>> {
    let start = text.len() - text.trim_start_matches('\u{feff}').len();
    let mut lines = text[start..].split_inclusive('\n');
    let first = lines.next()?;
    let closing: &[&str] = match first.trim_end() {
        "---" => &["---", "..."],
        "+++" => &["+++"],
        _ => return None,
    };
    let mut end = start + first.len();
    for (index, line) in lines.enumerate() {
        end += line.len();
        let closes = closing.contains(&line.trim_end());
        if index == 0 && (closes || line.trim().is_empty()) {
            return None;
        }
        if closes {
            return Some(start..end);
        }
    }
    None
}

/// One wrappable piece: a word or a run of spaces.
struct Atom {
    span: Span,
    space: bool,
}

/// Splits spans into words and spaces, each with its own bytes where its
/// span is exact. A run of spaces is drawn as one.
fn atoms(spans: &[Span]) -> Vec<Atom> {
    let mut atoms = Vec::new();
    for span in spans {
        let mut start = 0;
        while start < span.text.len() {
            let rest = &span.text[start..];
            let space = rest.starts_with(char::is_whitespace);
            let end = rest.find(|c: char| c.is_whitespace() != space).map_or(span.text.len(), |at| start + at);
            let mut part = span.part(start..end);
            if space && part.text != " " {
                part.text = " ".to_string();
                part.exact = false;
            }
            atoms.push(Atom { span: part, space });
            start = end;
        }
    }
    atoms
}

/// Greedy word wrap at `width` cells; a word wider than a line is split.
pub fn wrap(spans: &[Span], width: usize) -> Vec<Vec<Span>> {
    let width = width.max(1);
    let mut lines: Vec<Vec<Span>> = vec![Vec::new()];
    let mut used = 0;
    let atoms = atoms(spans);
    // A word may run across spans, such as `(` then inline code: it breaks
    // only at spaces.
    let words: Vec<usize> = (0..atoms.len())
        .map(|at| {
            let glued = at > 0 && !atoms[at - 1].space;
            if atoms[at].space || glued {
                return 0;
            }
            atoms[at..].iter().take_while(|atom| !atom.space).map(|atom| cells(&atom.span.text)).sum()
        })
        .collect();
    for (Atom { span, space }, word) in atoms.into_iter().zip(words) {
        let size = cells(&span.text);
        if space {
            if used == 0 || used + size > width {
                continue;
            }
            lines.last_mut().expect("a line").push(span);
            used += size;
            continue;
        }
        if used > 0 && (used + size > width || word <= width && used + word > width) {
            trim(lines.last_mut().expect("a line"));
            lines.push(Vec::new());
            used = 0;
        }
        if size <= width {
            lines.last_mut().expect("a line").push(span);
            used += size;
            continue;
        }
        // Too wide for any line: split it by characters.
        let mut start = 0;
        for (at, c) in span.text.char_indices() {
            let w = cells(c.encode_utf8(&mut [0; 4]));
            if used + w > width && used > 0 {
                lines.last_mut().expect("a line").push(span.part(start..at));
                lines.push(Vec::new());
                (start, used) = (at, 0);
            }
            used += w;
        }
        lines.last_mut().expect("a line").push(span.part(start..span.text.len()));
    }
    for line in &mut lines {
        trim(line);
        merge(line);
    }
    lines.retain(|line| !line.is_empty());
    lines
}

fn trim(line: &mut Vec<Span>) {
    while line.last().is_some_and(|span| span.text.trim().is_empty()) {
        line.pop();
    }
}

/// The cells spans take, a tab as many as in Source.
fn spans_width(spans: &[Span]) -> usize {
    spans.iter().map(|span| columns(&span.text)).sum()
}

/// Joins neighbouring spans of one style: exact ones whose bytes follow
/// each other, and those that share a source or have none.
fn merge(line: &mut Vec<Span>) {
    let mut merged: Vec<Span> = Vec::with_capacity(line.len());
    for span in line.drain(..) {
        if let Some(last) = merged.last_mut()
            && last.style == span.style
            && last.exact == span.exact
        {
            let joined = match (&last.source, &span.source) {
                (Some(a), Some(b)) if span.exact => (a.end == b.start).then_some(Some(a.start..b.end)),
                (a, b) => (a == b).then(|| a.clone()),
            };
            if let Some(source) = joined {
                last.text.push_str(&span.text);
                last.source = source;
                continue;
            }
        }
        merged.push(span);
    }
    *line = merged;
}

/// Lays `text` out at `width` cells, its spans in `styles`' roles.
pub fn render(text: &str, width: u16, styles: &Styles) -> Rendered {
    let whole = Part { text, first: true, references: &BTreeMap::new(), highlight: true };
    Rendered { text: Arc::from(text), ..whole.lay_out(width, styles) }
}

/// What of Markdown a text is read with.
fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM
}

/// Where the footnote's definition that a byte of `text` is in starts, the
/// innermost; a layout has no block for one.
pub fn footnote_at(text: &str, offset: usize) -> Option<usize> {
    let start = front_matter(text).map_or(0, |front| front.end);
    let events = Parser::new_ext(&text[start..], options()).into_offset_iter();
    let notes = events.filter_map(|(event, range)| {
        let note = start + range.start..start + range.end;
        (matches!(event, Event::Start(Tag::FootnoteDefinition(_))) && note.contains(&offset)).then_some(note.start)
    });
    notes.last()
}

/// Blocks of a document to lay out: all of it, or some that follow one
/// another, for a layout that has the rest.
struct Part<'a> {
    text: &'a str,
    /// It starts the document, where front matter may be.
    first: bool,
    /// Definitions of links outside it.
    references: &'a BTreeMap<String, String>,
    /// Code blocks are highlighted, not listed as plain.
    highlight: bool,
}

impl Part<'_> {
    /// Its layout, counted from its own start and without its text.
    fn lay_out(&self, width: u16, styles: &Styles) -> Rendered {
        let text = self.text;
        let mut layout = Layout::new(text, width, styles);
        layout.highlight = self.highlight;
        let front = front_matter(text).filter(|_| self.first);
        let start = front.as_ref().map_or(0, |front| front.end);
        if let Some(front) = front {
            layout.front_matter(front);
        }
        let elsewhere = |link: BrokenLink<'_>| {
            let dest = self.references.get(&label(&link.reference))?;
            Some((dest.clone().into(), "".into()))
        };
        let events =
            Parser::new_with_broken_link_callback(&text[start..], options(), Some(elsewhere)).into_offset_iter();
        // Link definitions are not drawn, and may take several lines.
        let mut leaves = Vec::new();
        let mut references = BTreeMap::new();
        for (name, found) in events.reference_definitions().iter() {
            let source = start + found.span.start..start + found.span.end;
            leaves.push(Leaf { block: None, source, pieces: 0..0 });
            references.insert(label(name), found.dest.to_string());
        }
        for (event, range) in events {
            layout.event(event, start + range.start..start + range.end);
        }
        layout.flush();
        layout.finish();
        let mut out = layout.out;
        out.width = width;
        out.references = references;
        leaves.append(&mut layout.leaves);
        places::find(text, leaves, &layout.leads, &mut out);
        out
    }
}

#[cfg(test)]
pub(in crate::tui) mod samples;

#[cfg(test)]
mod tests {
    use super::*;

    const README: &str = include_str!("../../../../integration-tests/fixtures/repo/README.md");

    fn lines(rendered: &Rendered) -> Vec<String> {
        rendered
            .pieces
            .iter()
            .map(|piece| match piece {
                Piece::Line(line) => line.text(),
                Piece::Visual(visual) => format!("<visual {:?}>", visual.embed),
            })
            .collect()
    }

    #[test]
    fn the_fixture_lays_out_with_visuals_tasks_quotes_and_code() {
        let rendered = render(README, 60, &Styles::terminal(false));
        let shown = lines(&rendered);
        assert_eq!(shown[0], "Atlas");
        assert!(shown.iter().any(|line| line.contains("Image { dest: \"images/checker.png\"")), "{shown:#?}");
        assert!(shown.iter().any(|line| line.contains("Image { dest: \"images/routes.svg\"")), "{shown:#?}");
        assert!(shown.iter().any(|line| line.contains("https://example.com/badge.png")), "{shown:#?}");
        assert!(shown.iter().any(|line| line.starts_with("<visual Mermaid")), "{shown:#?}");
        assert!(shown.contains(&"• [x] Start two sandbox daemons".to_string()), "{shown:#?}");
        assert!(shown.contains(&"• [ ] Open this file in Edit".to_string()), "{shown:#?}");
        assert!(shown.iter().any(|line| line.starts_with("│ │ Reply: Flat for now")), "{shown:#?}");
        assert!(shown.contains(&"  fn main() {".to_string()), "{shown:#?}");
        assert!(shown.iter().all(|line| cells(line) <= 60 || line.starts_with("<visual")), "{shown:#?}");
    }

    #[test]
    fn every_span_maps_to_the_bytes_it_shows() {
        let rendered = render(README, 40, &Styles::terminal(false));
        for piece in &rendered.pieces {
            let Piece::Line(line) = piece else { continue };
            for span in &line.spans {
                let Some(source) = &span.source else { continue };
                assert!(source.end <= README.len(), "{span:?}");
                if span.text.len() == source.len() && span.text != " " {
                    assert_eq!(README[source.clone()].replace('\n', " "), span.text, "{span:?}");
                }
            }
        }
        // A wrapped paragraph: each line's source follows the last.
        let paragraph = render("one two three four five six seven", 12, &Styles::terminal(false));
        let sources: Vec<Range<usize>> = paragraph
            .pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Line(line) => line.source(),
                Piece::Visual(_) => None,
            })
            .collect();
        assert_eq!(sources, [0..7, 8..18, 19..27, 28..33]);
        // A word made of several spans breaks only at spaces.
        let glued = render("aaaa bbbb (`code`).", 12, &Styles::terminal(false));
        let shown: Vec<String> = glued
            .pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Line(line) => Some(line.text()),
                Piece::Visual(_) => None,
            })
            .collect();
        assert_eq!(shown, ["aaaa bbbb", "(code)."]);
    }

    #[test]
    fn task_markers_and_blocks_carry_their_source() {
        let text = "# Title\n\n- [ ] one\n- [x] two\n\n> quote\n";
        let rendered = render(text, 40, &Styles::terminal(false));
        let tasks: Vec<(bool, &str)> = rendered
            .blocks
            .iter()
            .filter_map(|block| match &block.kind {
                Kind::Task { checked, marker } => Some((*checked, &text[marker.clone()])),
                _ => None,
            })
            .collect();
        assert_eq!(tasks, [(false, "[ ]"), (true, "[x]")]);
        let heading = rendered.block_at(2).unwrap();
        assert_eq!(rendered.blocks[heading].kind, Kind::Heading(1));
        let one = text.find("one").unwrap();
        let item = rendered.block_at(one).unwrap();
        assert!(matches!(rendered.blocks[item].kind, Kind::Task { checked: false, .. }));
        let list = rendered.blocks[item].parent.unwrap();
        assert_eq!(rendered.blocks[list].kind, Kind::List);
        let quote = text.find("quote").unwrap();
        let paragraph = rendered.block_at(quote).unwrap();
        let parent = rendered.blocks[paragraph].parent.unwrap();
        assert_eq!(rendered.blocks[parent].kind, Kind::Quote);
        // A source position lands on the piece showing it, and back.
        let piece = rendered.piece_at(one).unwrap();
        assert!(lines(&rendered)[piece].contains("one"));
        assert!(rendered.offset_of(piece).unwrap() <= one);
    }

    #[test]
    fn fences_are_recognized_by_the_parser_not_by_splitting_text() {
        // A Mermaid fence inside a longer fence is code, not a diagram.
        let text = "````md\n```mermaid\nflowchart LR\n```\n````\n\n~~~mermaid\nflowchart TD\n  A-->B\n~~~\n";
        let rendered = render(text, 40, &Styles::terminal(false));
        let visuals: Vec<&Embed> = rendered
            .pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Visual(visual) => Some(&visual.embed),
                Piece::Line(_) => None,
            })
            .collect();
        assert_eq!(visuals, [&Embed::Mermaid { source: "flowchart TD\n  A-->B\n".into() }]);
        assert!(lines(&rendered).contains(&"  ```mermaid".to_string()));
        // The diagram's fallback lines are its source, mapped to their bytes.
        let Some(Piece::Visual(visual)) = rendered.pieces.iter().find(|piece| matches!(piece, Piece::Visual(_))) else {
            panic!("no visual")
        };
        let first = visual.fallback[0].source().unwrap();
        assert_eq!(&text[first], "flowchart TD");
    }

    #[test]
    fn markdown_draws_in_roles() {
        let styles = Styles::terminal(true);
        let rendered = render("# Title\n\nSee [docs](https://x.test) and `code`.\n\n> quoted\n\n---\n", 40, &styles);
        let span = |text: &str| {
            rendered
                .pieces
                .iter()
                .find_map(|piece| match piece {
                    Piece::Line(line) => line.spans.iter().find(|span| span.text.contains(text)).map(|span| span.style),
                    Piece::Visual(_) => None,
                })
                .unwrap_or_else(|| panic!("{text} is shown"))
        };
        let heading = styles.of(Role::TitleFocused).add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
        assert_eq!(span("Title"), styles.of(Role::Text).patch(heading));
        assert_eq!(
            span("docs"),
            styles.of(Role::Text).patch(styles.of(Role::TextAccent).add_modifier(Modifier::UNDERLINED))
        );
        assert_eq!(span("(https://x.test)"), styles.of(Role::TextMuted));
        assert_eq!(span("code"), styles.of(Role::Text).patch(styles.of(Role::TextSoft)));
        assert_eq!(span("│"), styles.of(Role::TextMuted), "a quote's bar");
        assert_eq!(span("───"), styles.of(Role::TextMuted), "a rule");
    }

    #[test]
    fn without_colour_inline_code_is_still_marked_as_code() {
        let span = |styles: &Styles, text: &str| {
            render("Run `cargo test` now.\n", 40, styles)
                .pieces
                .iter()
                .find_map(|piece| match piece {
                    Piece::Line(line) => line.spans.iter().find(|span| span.text.contains(text)).map(|span| span.style),
                    Piece::Visual(_) => None,
                })
                .unwrap_or_else(|| panic!("{text} is shown"))
        };
        let mono = Styles::terminal(false);
        assert_eq!(span(&mono, "cargo test"), mono.of(Role::TextSoft));
        assert!(
            span(&mono, "cargo test").add_modifier.contains(Modifier::REVERSED),
            "code stands apart without colour"
        );
        assert!(!span(&mono, "now").add_modifier.contains(Modifier::REVERSED), "prose around it does not");
        // With colour, `text.soft`'s colour marks it and nothing is reversed.
        let color = Styles::terminal(true);
        assert!(!span(&color, "cargo test").add_modifier.contains(Modifier::REVERSED));
    }

    /// The lines' spans that show document bytes, with those bytes.
    fn sourced<'a>(rendered: &'a Rendered, text: &'a str) -> Vec<(&'a str, &'a str)> {
        rendered
            .pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Line(line) => Some(&line.spans),
                Piece::Visual(_) => None,
            })
            .flatten()
            .filter_map(|span| Some((span.text.as_str(), &text[span.source.clone()?])))
            .collect()
    }

    #[test]
    fn a_table_cell_holds_its_code_html_footnote_marks_and_link_addresses() {
        let text = "| a | b |\n| - | - |\n| `co\\|de` x | <b>hi</b> [^1] |\n| [docs](u.md) | [t](v.md \"T\") |\n\nafter\n\n[^1]: note\n";
        let rendered = render(text, 80, &Styles::terminal(false));
        assert_eq!(
            lines(&rendered),
            [
                "a           │ b             ",
                "────────────┼───────────────",
                "co|de x     │ <b>hi</b> [^1]",
                "docs (u.md) │ t (v.md)      ",
                "",
                "after",
                "",
                "note",
            ]
        );
        let sourced = sourced(&rendered, text);
        for exact in ["co", "|de", "<b>", "hi", " [^1]", "docs", "(u.md)", "v.md"] {
            assert!(sourced.contains(&(exact, exact)), "{exact}: {sourced:#?}");
        }
    }

    #[test]
    fn front_matter_is_a_block_drawn_as_muted_source() {
        for (text, last) in [
            ("---\ntitle: A *b*\n\ntags:\n  - x\n---\n# Head\n", "---"),
            ("---\r\ntitle: A *b*\r\n\r\ntags:\r\n  - x\r\n...\r\n# Head\r\n", "..."),
            ("+++\ntitle: A *b*\n\ntags:\n  - x\n+++\n# Head\n", "+++"),
        ] {
            let styles = Styles::terminal(true);
            let rendered = render(text, 40, &styles);
            assert_eq!(
                lines(&rendered),
                [&text[..3], "title: A *b*", "", "tags:", "  - x", last, "", "Head"],
                "{text:?}"
            );
            let Piece::Line(title) = &rendered.pieces[1] else { panic!("a line") };
            assert_eq!(title.spans[0].style, styles.of(Role::TextMuted));
            assert_eq!(rendered.blocks[title.block.unwrap()].kind, Kind::FrontMatter);
            assert!(sourced(&rendered, text).iter().all(|(shown, source)| shown == source));
        }
        // A line wider than the view scrolls sideways, as code does.
        let wide = render("---\ntitle: a title wider than the view\n---\n", 20, &Styles::terminal(false));
        assert_eq!(wide.wide().len(), 1);
        // Rules are still rules: not first, before a blank line, or not closed.
        for text in ["a\n\n---\nb\n\n---\n", "---\n\nb\n\n---\n", "---\nb\n", "---\n---\n"] {
            let rendered = render(text, 40, &Styles::terminal(false));
            assert!(rendered.blocks.iter().all(|block| block.kind != Kind::FrontMatter), "{text:?}");
        }
    }

    #[test]
    fn each_highlighted_span_of_a_code_line_shows_its_own_bytes() {
        let texts = [
            "```rust\nrust\n\nlet a = \"b\"; // c\n\nlet a = 1;\n```\n",
            "```rust\r\nrust\r\n\r\nlet a = \"b\"; // c\r\n```\r\n",
            "- item\n\n  ```rust\n  let a = 1;\n\n    let b = 2;\n  ```\n",
            "> ```rust\n> let a = 1;\n>\n> let a = 1;\n> ```\n",
            "\tlet a = 1;\n\n\tlet b = 2;\n",
        ];
        for text in texts {
            let rendered = render(text, 40, &Styles::terminal(true));
            let mut from = 0;
            for piece in &rendered.pieces {
                let Piece::Line(line) = piece else { continue };
                if !line.block.is_some_and(|block| matches!(rendered.blocks[block].kind, Kind::Code(_))) {
                    continue;
                }
                let mut shown = 0;
                for span in line.spans.iter().filter(|span| !span.text.trim().is_empty() && !span.text.contains('│'))
                {
                    let source = span.source.clone().unwrap_or_else(|| panic!("{span:?} in {text:?}"));
                    assert_eq!(&text[source.clone()], span.text, "{text:?}");
                    assert!(source.start >= from, "in order: {span:?} in {text:?}");
                    from = source.end;
                    shown += 1;
                }
                // A blank line is where it is in the source.
                if shown == 0 {
                    let source = line.source().unwrap_or_else(|| panic!("a blank line's place in {text:?}"));
                    assert!(source.start > from, "{source:?} is past {from} in {text:?}");
                    from = source.start;
                }
            }
        }
    }

    #[test]
    fn indented_code_whose_tab_is_cut_shows_the_bytes_it_has() {
        // The list takes part of the second tab; the rest is drawn as spaces.
        let text = "- a\n\n\t\tcode\n";
        let rendered = render(text, 40, &Styles::terminal(false));
        assert!(lines(&rendered).contains(&"      code".to_string()), "{:#?}", lines(&rendered));
        assert!(sourced(&rendered, text).contains(&("code", "code")));
    }

    #[test]
    fn inline_code_shows_its_bytes_without_its_backticks() {
        for (text, shown) in [
            ("a `code` b\n", vec!["code"]),
            ("a `` co`de `` b\n", vec!["co`de"]),
            ("a `two  words` b\n", vec!["words"]),
            ("a `one\ntwo` b\n", vec!["one", "two"]),
            ("> a `one\n> two` b\n", vec!["one", "two"]),
            ("- a `one\n      two` b\n", vec!["one", "two"]),
        ] {
            let rendered = render(text, 40, &Styles::terminal(true));
            let sourced = sourced(&rendered, text);
            for code in shown {
                assert!(sourced.contains(&(code, code)), "{code} in {text:?}: {sourced:#?}");
            }
            assert!(!sourced.iter().any(|(_, source)| source.contains('`') && !text.contains("``")), "{sourced:#?}");
        }
    }

    /// Inline code over a line break is drawn, and leads back to what is
    /// written, the same whatever the file's line breaks are.
    #[test]
    fn inline_code_over_a_crlf_shows_its_bytes() {
        for (text, parts) in [
            ("a `one\ntwo` b\n", ["one", "two"]),
            ("> a `one\n> two` b\n", ["one", "two"]),
            ("- a `one\n      two` b\n", ["one", "two"]),
            ("a `one  \ntwo` b\n", ["one", "two"]),
            ("`\none\ntwo\n` b\n", ["one", "two"]),
        ] {
            let lines = |text: &str| -> Vec<String> {
                let rendered = render(text, 40, &Styles::terminal(true));
                rendered
                    .pieces
                    .iter()
                    .filter_map(|piece| match piece {
                        Piece::Line(line) => Some(line.text()),
                        Piece::Visual(_) => None,
                    })
                    .collect()
            };
            let crlf = text.replace('\n', "\r\n");
            assert_eq!(lines(&crlf), lines(text), "{crlf:?}");
            let rendered = render(&crlf, 40, &Styles::terminal(true));
            let sourced = sourced(&rendered, &crlf);
            for part in parts {
                assert!(sourced.contains(&(part, part)), "{part} in {crlf:?}: {sourced:#?}");
            }
        }
    }

    #[test]
    fn a_word_split_across_rows_shows_each_parts_bytes() {
        let text = "abcdefghij語語語語語語\n";
        let rendered = render(text, 8, &Styles::terminal(false));
        assert_eq!(
            sourced(&rendered, text),
            [("abcdefgh", "abcdefgh"), ("ij語語語", "ij語語語"), ("語語語", "語語語")]
        );
    }

    #[test]
    fn html_whose_lines_end_in_crlf_is_drawn_line_for_line() {
        let text = "<div>\n b\n</div>\n\n<!-- a\n\n b -->\n";
        let drawn = |text: &str| -> Vec<String> {
            let rendered = render(text, 40, &Styles::terminal(false));
            let line = |piece: &Piece| match piece {
                Piece::Line(line) => line.text(),
                Piece::Visual(_) => unreachable!("no picture"),
            };
            rendered.pieces.iter().map(line).collect()
        };
        assert_eq!(drawn(text), ["<div>", " b", "</div>", "", "<!-- a", "", " b -->"]);
        assert_eq!(drawn(&text.replace('\n', "\r\n")), drawn(text));
    }
}
