//! Markdown to styled, wrapped lines that keep their source ranges.
//!
//! `pulldown-cmark` parses with byte ranges; this module lays the events
//! out at a width and keeps, for every span, the bytes of the document it
//! came from, and for every line, the innermost block it belongs to. Blocks
//! record their kind and source range (a task item also its `[ ]` marker),
//! with their enclosing block, so a rendered edit can be mapped back to
//! source and checked before it is applied. Images and Mermaid diagrams
//! become [`Visual`]s, laid out later when their pictures are ready, each
//! with the text that stands in for it. The text is only ever read: nothing
//! here rewrites the document.

use std::collections::BTreeMap;
use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::{Modifier, Style};

use super::glyphs::width as cells;
use super::highlight;
use super::style::{Role, Styles};

/// Text with a style and the document bytes it shows, when it shows any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: Style,
    pub source: Option<Range<usize>>,
}

impl Span {
    fn plain(text: impl Into<String>, style: Style) -> Self {
        Self { text: text.into(), style, source: None }
    }
}

/// One laid-out line and the innermost block it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub spans: Vec<Span>,
    pub block: Option<usize>,
}

impl Line {
    pub fn text(&self) -> String {
        self.spans.iter().map(|span| span.text.as_str()).collect()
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
    /// The code blocks and tables wider than the layout, which do not wrap
    /// but scroll sideways: each block's widest line, in cells.
    pub fn wide(&self) -> BTreeMap<usize, usize> {
        let mut wide = BTreeMap::new();
        for piece in &self.pieces {
            let Piece::Line(line) = piece else { continue };
            let Some(block) = line.block else { continue };
            if !matches!(self.blocks.get(block).map(|found| &found.kind), Some(Kind::Code(_) | Kind::Table)) {
                continue;
            }
            let width: usize = line.spans.iter().map(|span| super::buffer::columns(&span.text)).sum();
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
        let start = |piece: &Piece| match piece {
            Piece::Line(line) => line.source().map(|range| range.end.max(range.start + 1)),
            Piece::Visual(visual) => self.blocks.get(visual.block).map(|block| block.source.end),
        };
        self.pieces.iter().position(|piece| start(piece).is_some_and(|end| end > offset))
    }

    /// The first byte a piece shows.
    pub fn offset_of(&self, piece: usize) -> Option<usize> {
        match self.pieces.get(piece)? {
            Piece::Line(line) => {
                line.source().map(|range| range.start).or_else(|| Some(self.blocks.get(line.block?)?.source.start))
            }
            Piece::Visual(visual) => Some(self.blocks.get(visual.block)?.source.start),
        }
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
    rows: Vec<Vec<Vec<Span>>>,
    head: usize,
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
    /// A code block being read: language, text, block.
    code: Option<(String, String, usize)>,
    table: Option<Table>,
    link: Vec<String>,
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

    /// Inside a list item, a paragraph belongs to the item.
    fn in_item(&self) -> Option<usize> {
        match self.containers.last() {
            Some(Container::Item { block, .. }) => Some(*block),
            _ => None,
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
            self.out.pieces.push(Piece::Line(Line { spans: Vec::new(), block: None }));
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
        self.out.pieces.push(Piece::Line(Line { spans: line, block }));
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
        if let Some((_, code, _)) = &mut self.code {
            code.push_str(text);
            return;
        }
        let style = self.style();
        let source = Some(range);
        let span = Span { text: text.to_string(), style, source };
        match &mut self.table {
            Some(table) => {
                if let Some(cell) = table.rows.last_mut().and_then(|row| row.last_mut()) {
                    cell.push(span);
                }
            }
            None => self.inline.push(span),
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        match tag {
            Tag::Paragraph => {
                if let Some(item) = self.in_item() {
                    self.block = Some(item);
                } else {
                    self.block = Some(self.open(Kind::Paragraph, range));
                }
            }
            Tag::Heading { level, .. } => {
                self.flush();
                let level = heading(level);
                self.block = Some(self.open(Kind::Heading(level), range));
                let mut add = self.roles.of(Role::TitleFocused).add_modifier(Modifier::BOLD);
                if level == 1 {
                    add = add.add_modifier(Modifier::UNDERLINED);
                }
                self.push_style(add);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.separate();
                let block = self.open(Kind::Quote, range);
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
                let block = self.open(kind, range);
                self.code = Some((language, String::new(), block));
            }
            Tag::HtmlBlock => {
                self.flush();
                self.block = Some(self.open(Kind::Html, range));
            }
            Tag::List(start) => {
                self.flush();
                if self.top_level() {
                    self.separate();
                }
                let block = self.open(Kind::List, range);
                self.containers.push(Container::List { next: start, block });
            }
            Tag::Item => {
                self.flush();
                let bullet = match self.containers.last_mut() {
                    Some(Container::List { next: Some(n), .. }) => {
                        let bullet = format!("{n}. ");
                        *n += 1;
                        bullet
                    }
                    _ => "• ".to_string(),
                };
                let block = self.open(Kind::Item, range);
                self.block = Some(block);
                let indent = cells(&bullet);
                self.containers.push(Container::Item { block, bullet: Some(bullet), indent });
            }
            Tag::Table(_) => {
                self.flush();
                let block = self.open(Kind::Table, range);
                self.table = Some(Table { block, rows: Vec::new(), head: 0 });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.rows.push(Vec::new());
                }
            }
            Tag::TableCell => {
                if let Some(row) = self.table.as_mut().and_then(|table| table.rows.last_mut()) {
                    row.push(Vec::new());
                }
            }
            Tag::Emphasis => self.push_style(Style::new().add_modifier(Modifier::ITALIC)),
            Tag::Strong => self.push_style(Style::new().add_modifier(Modifier::BOLD)),
            Tag::Strikethrough => self.push_style(Style::new().add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { dest_url, .. } => {
                self.push_style(self.roles.of(Role::TextAccent).add_modifier(Modifier::UNDERLINED));
                self.link.push(dest_url.to_string());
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
                self.gap = true;
            }
            TagEnd::Heading(_) => {
                self.flush();
                self.pop_style();
                self.gap = true;
            }
            TagEnd::BlockQuote(_) | TagEnd::List(_) => {
                self.flush();
                self.containers.pop();
                self.gap = true;
            }
            TagEnd::CodeBlock => {
                if let Some((language, code, block)) = self.code.take() {
                    self.code_block(&language, &code, block, range);
                }
                self.gap = true;
            }
            TagEnd::HtmlBlock => {
                self.gap = true;
            }
            TagEnd::Item => {
                self.flush();
                // An item that ends before its first line still shows its bullet.
                if let Some(Container::Item { bullet: Some(_), block, .. }) = self.containers.last() {
                    let block = *block;
                    self.emit(Vec::new(), Some(block));
                }
                self.containers.pop();
                self.block = self.in_item();
            }
            TagEnd::Table => {
                if let Some(table) = self.table.take() {
                    self.table_lines(table);
                }
                self.gap = true;
            }
            TagEnd::TableHead => {
                if let Some(table) = &mut self.table {
                    table.head = table.rows.len();
                }
            }
            TagEnd::Link => {
                self.pop_style();
                if let Some(dest) = self.link.pop()
                    && !dest.starts_with('#')
                    && self.image.is_none()
                {
                    let style = self.roles.of(Role::TextMuted);
                    self.inline.push(Span::plain(format!(" ({dest})"), style));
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
        let fallback = vec![Line {
            spans: vec![Span {
                text: format!("[image: {label}]"),
                style: self.roles.of(Role::TextMuted).add_modifier(Modifier::ITALIC),
                source: Some(source),
            }],
            block: Some(block),
        }];
        self.out.pieces.push(Piece::Visual(Visual { embed: Embed::Image { dest, alt }, block, fallback }));
    }

    /// A code block: highlighted lines, or a diagram with its source as the
    /// fallback. Each line maps to its bytes in the block.
    fn code_block(&mut self, language: &str, code: &str, block: usize, range: &Range<usize>) {
        let diagram = self.out.blocks[block].kind == Kind::Diagram;
        let highlighted = if diagram || !self.roles.color() {
            Vec::new()
        } else {
            highlight::lines(code, language, self.roles, &highlight::Stop::never())
        };
        let mut cursor = range.start;
        let mut lines = Vec::new();
        for (index, text) in code.lines().enumerate() {
            let found = self.text.get(cursor..range.end).and_then(|rest| rest.find(text)).map(|at| cursor + at);
            let source = found.map(|at| {
                cursor = at + text.len();
                at..at + text.len()
            });
            let spans: Vec<Span> = match highlighted.get(index) {
                Some(styled) => styled
                    .spans
                    .iter()
                    .map(|span| Span { text: span.content.to_string(), style: span.style, source: None })
                    .collect(),
                None => vec![Span::plain(text, self.roles.of(Role::TextSoft))],
            };
            let mut spans = spans;
            if let Some(first) = spans.first_mut() {
                first.source.clone_from(&source);
            }
            if spans.len() > 1
                && let (Some(last), Some(source)) = (spans.last_mut(), &source)
            {
                last.source = Some(source.end..source.end);
            }
            let mut line = vec![Span::plain("  ", Style::new())];
            line.extend(spans);
            lines.push(Line { spans: line, block: Some(block) });
        }
        if diagram {
            self.separate();
            self.out.pieces.push(Piece::Visual(Visual {
                embed: Embed::Mermaid { source: code.to_string() },
                block,
                fallback: lines,
            }));
        } else {
            for line in lines {
                self.emit(line.spans, line.block);
            }
        }
    }

    fn table_lines(&mut self, table: Table) {
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut widths = vec![0; columns];
        for row in &table.rows {
            for (index, cell) in row.iter().enumerate() {
                let width: usize = cell.iter().map(|span| cells(&span.text)).sum();
                widths[index] = widths[index].max(width);
            }
        }
        let dim = self.roles.of(Role::TextMuted);
        for (number, row) in table.rows.into_iter().enumerate() {
            let mut spans = Vec::new();
            for (index, cell) in row.into_iter().enumerate() {
                if index > 0 {
                    spans.push(Span::plain(" │ ", dim));
                }
                let width: usize = cell.iter().map(|span| cells(&span.text)).sum();
                for mut span in cell {
                    if number < table.head {
                        span.style = span.style.add_modifier(Modifier::BOLD);
                    }
                    spans.push(span);
                }
                spans.push(Span::plain(" ".repeat(widths[index].saturating_sub(width)), Style::new()));
            }
            self.emit(spans, Some(table.block));
            if number + 1 == table.head {
                let rule: Vec<String> = widths.iter().map(|width| "─".repeat(*width)).collect();
                self.emit(vec![Span::plain(rule.join("─┼─"), dim)], Some(table.block));
            }
        }
    }

    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag, &range),
            Event::Text(text) => self.text(&text, range),
            Event::Code(code) => {
                let style = self.style().patch(self.roles.of(Role::TextSoft));
                self.inline.push(Span { text: code.to_string(), style, source: Some(range) });
            }
            Event::Html(html) => {
                let block = self.block;
                for line in html.lines() {
                    let style = self.roles.of(Role::TextMuted);
                    self.emit(vec![Span { text: line.to_string(), style, source: Some(range.clone()) }], block);
                }
            }
            Event::InlineHtml(html) | Event::InlineMath(html) | Event::DisplayMath(html) => {
                let style = self.roles.of(Role::TextMuted);
                self.inline.push(Span { text: html.to_string(), style, source: Some(range) });
            }
            Event::FootnoteReference(name) => {
                self.inline.push(Span { text: format!("[^{name}]"), style: self.style(), source: Some(range) });
            }
            Event::SoftBreak => self.inline.push(Span { text: " ".into(), style: self.style(), source: Some(range) }),
            Event::HardBreak => self.inline.push(Span::plain("\n", Style::new())),
            Event::Rule => {
                self.flush();
                let block = self.open(Kind::Rule, range);
                let rule = "─".repeat(self.width.min(60));
                self.emit(vec![Span::plain(rule, self.roles.of(Role::TextMuted))], Some(block));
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
    }
}

/// One wrappable piece: a word or a run of spaces.
struct Atom {
    text: String,
    style: Style,
    source: Option<Range<usize>>,
    space: bool,
}

/// Splits spans into words and spaces; a span whose text is exactly its
/// source bytes gives each atom its own sub-range.
fn atoms(spans: &[Span]) -> Vec<Atom> {
    let mut atoms = Vec::new();
    for span in spans {
        let exact = span.source.as_ref().is_some_and(|range| range.len() == span.text.len());
        let mut start = 0;
        let bytes: Vec<(usize, char)> = span.text.char_indices().collect();
        while start < span.text.len() {
            let space = span.text[start..].starts_with(char::is_whitespace);
            let end = bytes
                .iter()
                .map(|(at, c)| (*at, *c))
                .find(|(at, c)| *at > start && c.is_whitespace() != space)
                .map_or(span.text.len(), |(at, _)| at);
            let source = match &span.source {
                Some(range) if exact => Some(range.start + start..range.start + end),
                other => other.clone(),
            };
            let text = if space { " ".to_string() } else { span.text[start..end].to_string() };
            atoms.push(Atom { text, style: span.style, source, space });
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
            atoms[at..].iter().take_while(|atom| !atom.space).map(|atom| cells(&atom.text)).sum()
        })
        .collect();
    for (atom, word) in atoms.into_iter().zip(words) {
        let size = cells(&atom.text);
        if atom.space {
            if used == 0 || used + size > width {
                continue;
            }
            lines.last_mut().expect("a line").push(Span { text: atom.text, style: atom.style, source: atom.source });
            used += size;
            continue;
        }
        if used > 0 && (used + size > width || word <= width && used + word > width) {
            trim(lines.last_mut().expect("a line"));
            lines.push(Vec::new());
            used = 0;
        }
        if size <= width {
            lines.last_mut().expect("a line").push(Span { text: atom.text, style: atom.style, source: atom.source });
            used += size;
            continue;
        }
        // Too wide for any line: split it by characters.
        let mut piece = String::new();
        for c in atom.text.chars() {
            let w = cells(&c.to_string());
            if used + w > width && used > 0 {
                let text = std::mem::take(&mut piece);
                lines.last_mut().expect("a line").push(Span { text, style: atom.style, source: atom.source.clone() });
                lines.push(Vec::new());
                used = 0;
            }
            piece.push(c);
            used += w;
        }
        lines.last_mut().expect("a line").push(Span { text: piece, style: atom.style, source: atom.source });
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

/// Joins neighbouring spans of one style whose sources are contiguous.
fn merge(line: &mut Vec<Span>) {
    let mut merged: Vec<Span> = Vec::with_capacity(line.len());
    for span in line.drain(..) {
        if let Some(last) = merged.last_mut()
            && last.style == span.style
        {
            let joined = match (&last.source, &span.source) {
                (Some(a), Some(b)) if a.end == b.start => Some(Some(a.start..b.end)),
                (Some(a), Some(b)) if a == b => Some(Some(a.clone())),
                (None, None) => Some(None),
                _ => None,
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
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM;
    let mut layout = Layout::new(text, width, styles);
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        layout.event(event, range);
    }
    layout.flush();
    let mut out = layout.out;
    out.width = width;
    out
}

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
        assert!(shown.contains(&"• [ ] Open this file in Preview".to_string()), "{shown:#?}");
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
}
