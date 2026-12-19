//! Data files in Preview (spec 023, Data files 1, 4 and 5): JSON, YAML and
//! TOML formatted in their own syntax, highlighted through
//! [`highlight`], with a folding marker per object and array.
//!
//! Each format is parsed with its source positions and the file's own key
//! order: JSON is checked by `serde_json`, which names the first error's
//! line and column, then walked for its values' byte ranges; YAML comes
//! from `saphyr-parser`'s events; TOML from `toml_edit`'s spans. The
//! formatted lines become a [`Rendered`] layout like Markdown's, so the
//! Preview caret, selection, Copy, Find and Go to line work on them, each
//! line keeping the source bytes it shows. Folds are kept by path (`/`
//! then each key or index, `~` and `/` escaped as in a JSON pointer), so
//! a fold survives a refresh wherever its path is still there.
//!
//! A file that does not parse lays out as its first error's line and
//! column, then its source, highlighted. Nothing here changes the text:
//! the formatted view is read only, and Source edits the file as written.

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use ratatui::style::Style;

use super::highlight::{self, Stop};
use super::markdown::{Block, Kind, Line, Piece, Rendered, Span};
use super::style::{Role, Styles};

/// The largest data file Preview formats (Data files 5); past it the
/// fallback says it is too large to format.
pub const FORMAT_LIMIT: usize = 16 * 1024 * 1024;

/// The deepest nesting formatted; deeper is reported as an error where it
/// starts, so formatting never runs out of stack.
const DEPTH: usize = 128;

/// A data file's syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    Json,
    Yaml,
    Toml,
}

impl Syntax {
    /// The syntax a path's extension names.
    pub fn of(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let (_, extension) = name.rsplit_once('.')?;
        match extension.to_ascii_lowercase().as_str() {
            "json" => Some(Self::Json),
            "yaml" | "yml" => Some(Self::Yaml),
            "toml" => Some(Self::Toml),
            _ => None,
        }
    }

    /// Its highlighting syntax and its name in words.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Json => ("json", "JSON"),
            Self::Yaml => ("yaml", "YAML"),
            Self::Toml => ("toml", "TOML"),
        }
    }
}

/// What a fold stamp of a layout depends on: the folded paths.
pub fn stamp(folded: &BTreeSet<String>) -> String {
    let mut hasher = DefaultHasher::new();
    folded.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Why a file does not parse: its first error, line and column counted
/// from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl Problem {
    pub(super) fn at(text: &str, offset: usize, message: impl Into<String>) -> Self {
        let offset = offset.min(text.len());
        let before = text.get(..offset).unwrap_or(text);
        let line = before.matches('\n').count() + 1;
        let start = before.rfind('\n').map_or(0, |at| at + 1);
        let column = before.get(start..).map_or(0, |rest| rest.chars().count()) + 1;
        Self { line, column, message: message.into() }
    }
}

/// One formatted line: its text, the source bytes it shows and, for an
/// object's or array's line, its fold's path and whether it is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formatted {
    pub text: String,
    pub source: Option<Range<usize>>,
    pub fold: Option<(String, bool)>,
}

/// The formatted lines being made, with the folds closed.
struct Out<'a> {
    /// The file's text, for scalars as written.
    source: &'a str,
    folded: &'a BTreeSet<String>,
    ellipsis: &'static str,
    lines: Vec<Formatted>,
}

impl Out<'_> {
    fn line(
        &mut self,
        depth: usize,
        text: impl AsRef<str>,
        source: Option<Range<usize>>,
        fold: Option<(String, bool)>,
    ) {
        self.lines.push(Formatted { text: format!("{}{}", "  ".repeat(depth), text.as_ref()), source, fold });
    }

    fn closed(&self, path: &str) -> bool {
        self.folded.contains(path)
    }

    /// What a folded object or array shows between its brackets.
    fn folded_text(&self, open: char, close: char) -> String {
        format!("{open} {} {close}", self.ellipsis)
    }
}

/// A key or index as one step of a fold's path.
fn step(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

/// A value of a JSON or YAML file with the bytes it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Node {
    span: Range<usize>,
    value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Value {
    /// As written, on one line.
    Scalar(String),
    Map(Vec<(Key, Node)>),
    List(Vec<Node>),
}

/// A key as written, with its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    text: String,
    span: Range<usize>,
}

/// A scalar's text as written when it is on one line, else its value as a
/// double-quoted string, which JSON, YAML and TOML all read.
fn written(text: &str, span: &Range<usize>, value: &str) -> String {
    match text.get(span.clone()) {
        Some(raw) if !raw.contains('\n') => raw.trim_end().to_string(),
        _ => serde_json::to_string(value).unwrap_or_default(),
    }
}

/// The formatted lines of `text`, or why it does not parse.
pub fn format(text: &str, syntax: Syntax, folded: &BTreeSet<String>, ascii: bool) -> Result<Vec<Formatted>, Problem> {
    let mut out = Out { source: text, folded, ellipsis: if ascii { "..." } else { "…" }, lines: Vec::new() };
    match syntax {
        Syntax::Json => {
            let root = json(text)?;
            json_node(&mut out, &root, None, "", 0, true);
        }
        Syntax::Yaml => {
            for (index, root) in yaml(text)?.iter().enumerate() {
                if index > 0 {
                    out.line(0, "---", None, None);
                }
                yaml_root(&mut out, root, &index.to_string());
            }
        }
        Syntax::Toml => {
            let document = toml_edit::Document::parse(text).map_err(|error| {
                let at = error.span().map_or(0, |span| span.start);
                Problem::at(text, at, error.message().trim_end())
            })?;
            toml_table(&mut out, document.as_table(), "", &[], 0);
        }
    }
    Ok(out.lines)
}

// JSON.

/// A JSON file's values: checked by `serde_json` first, then walked for
/// the bytes each value takes.
fn json(text: &str) -> Result<Node, Problem> {
    if let Err(error) = serde_json::from_str::<serde::de::IgnoredAny>(text) {
        let full = error.to_string();
        let message = full.rsplit_once(" at line ").map_or(full.as_str(), |(message, _)| message);
        return Err(Problem { line: error.line(), column: error.column().max(1), message: message.to_string() });
    }
    let mut scan = Scan { text, at: 0 };
    scan.value().ok_or_else(|| Problem::at(text, scan.at, "the JSON could not be read"))
}

/// A walk over JSON already checked, recording where each value is.
struct Scan<'a> {
    text: &'a str,
    at: usize,
}

impl Scan<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> Option<()> {
        (self.peek()? == byte).then(|| self.at += 1)
    }

    fn string(&mut self) -> Option<Range<usize>> {
        let start = self.at;
        self.eat(b'"')?;
        loop {
            match self.peek()? {
                b'\\' => self.at += 2,
                b'"' => {
                    self.at += 1;
                    return Some(start..self.at);
                }
                _ => self.at += 1,
            }
        }
    }

    fn value(&mut self) -> Option<Node> {
        self.space();
        let start = self.at;
        let value = match self.peek()? {
            b'{' => {
                self.at += 1;
                let mut entries = Vec::new();
                self.space();
                if self.eat(b'}').is_none() {
                    loop {
                        self.space();
                        let span = self.string()?;
                        let key = Key { text: self.text.get(span.clone())?.to_string(), span };
                        self.space();
                        self.eat(b':')?;
                        entries.push((key, self.value()?));
                        self.space();
                        if self.eat(b',').is_none() {
                            self.eat(b'}')?;
                            break;
                        }
                    }
                }
                Value::Map(entries)
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.space();
                if self.eat(b']').is_none() {
                    loop {
                        items.push(self.value()?);
                        self.space();
                        if self.eat(b',').is_none() {
                            self.eat(b']')?;
                            break;
                        }
                    }
                }
                Value::List(items)
            }
            b'"' => {
                let span = self.string()?;
                Value::Scalar(self.text.get(span)?.to_string())
            }
            _ => {
                while self.peek().is_some_and(|byte| !b",]} \t\r\n".contains(&byte)) {
                    self.at += 1;
                }
                Value::Scalar(self.text.get(start..self.at)?.to_string())
            }
        };
        Some(Node { span: start..self.at, value })
    }
}

/// A JSON value at `depth`, after its key when it has one; `last` when no
/// comma follows it.
fn json_node(out: &mut Out<'_>, node: &Node, key: Option<&Key>, path: &str, depth: usize, last: bool) {
    let label = key.map(|key| format!("{}: ", key.text)).unwrap_or_default();
    let start = key.map_or(node.span.start, |key| key.span.start);
    let comma = if last { "" } else { "," };
    let whole = Some(start..node.span.end);
    let (open, close, count) = match &node.value {
        Value::Scalar(text) => {
            out.line(depth, format!("{label}{text}{comma}"), whole, None);
            return;
        }
        Value::Map(entries) => ('{', '}', entries.len()),
        Value::List(items) => ('[', ']', items.len()),
    };
    if count == 0 {
        out.line(depth, format!("{label}{open}{close}{comma}"), whole, None);
        return;
    }
    if out.closed(path) {
        let text = format!("{label}{}{comma}", out.folded_text(open, close));
        out.line(depth, text, whole, Some((path.to_string(), false)));
        return;
    }
    let head = Some(start..node.span.start + 1);
    out.line(depth, format!("{label}{open}"), head, Some((path.to_string(), true)));
    match &node.value {
        Value::Map(entries) => {
            for (index, (key, value)) in entries.iter().enumerate() {
                let inner = step(path, key.text.trim_matches('"'));
                json_node(out, value, Some(key), &inner, depth + 1, index + 1 == count);
            }
        }
        Value::List(items) => {
            for (index, item) in items.iter().enumerate() {
                json_node(out, item, None, &step(path, &index.to_string()), depth + 1, index + 1 == count);
            }
        }
        Value::Scalar(_) => {}
    }
    let end = node.span.end;
    out.line(depth, format!("{close}{comma}"), Some(end.saturating_sub(1)..end), None);
}

// YAML.

/// A collection being read from YAML events: where it starts and what it
/// holds so far; a mapping also its key waiting for a value.
enum Open {
    Map { start: usize, entries: Vec<(Key, Node)>, key: Option<Node> },
    List { start: usize, items: Vec<Node> },
}

/// A one-line flow form of a node, for a key that is not a scalar.
fn flow(node: &Node) -> String {
    match &node.value {
        Value::Scalar(text) => text.clone(),
        Value::Map(entries) => {
            let inner: Vec<String> =
                entries.iter().map(|(key, value)| format!("{}: {}", key.text, flow(value))).collect();
            format!("{{{}}}", inner.join(", "))
        }
        Value::List(items) => format!("[{}]", items.iter().map(flow).collect::<Vec<_>>().join(", ")),
    }
}

/// A YAML file's documents, each one node, in order.
fn yaml(text: &str) -> Result<Vec<Node>, Problem> {
    use saphyr_parser::{Event, Parser};
    // The parser counts characters; spans here are bytes.
    let bytes: Vec<usize> = text.char_indices().map(|(at, _)| at).chain(std::iter::once(text.len())).collect();
    let byte = |index: usize| bytes.get(index).copied().unwrap_or(text.len());
    let mut stack: Vec<Open> = Vec::new();
    let mut documents = Vec::new();
    for event in Parser::new_from_str(text) {
        let (event, span) = event.map_err(|error| Problem {
            line: error.marker().line(),
            column: error.marker().col() + 1,
            message: error.info().to_string(),
        })?;
        let range = byte(span.start.index())..byte(span.end.index());
        let node = match event {
            Event::Scalar(value, ..) => Node { value: Value::Scalar(written(text, &range, &value)), span: range },
            Event::Alias(_) => Node { value: Value::Scalar(written(text, &range, "")), span: range },
            Event::SequenceStart(..) | Event::MappingStart(..) => {
                if stack.len() >= DEPTH {
                    return Err(Problem::at(text, range.start, format!("nested deeper than {DEPTH} levels")));
                }
                let start = range.start;
                stack.push(if matches!(event, Event::SequenceStart(..)) {
                    Open::List { start, items: Vec::new() }
                } else {
                    Open::Map { start, entries: Vec::new(), key: None }
                });
                continue;
            }
            Event::SequenceEnd | Event::MappingEnd => {
                let Some(open) = stack.pop() else { continue };
                let (start, value, last) = match open {
                    Open::List { start, items } => {
                        let last = items.last().map(|item| item.span.end);
                        (start, Value::List(items), last)
                    }
                    Open::Map { start, entries, .. } => {
                        let last = entries.last().map(|(_, value)| value.span.end);
                        (start, Value::Map(entries), last)
                    }
                };
                // A flow collection ends at its bracket; a block one at its last value.
                let end = if range.is_empty() { last.unwrap_or(start) } else { range.end };
                Node { span: start..end.max(start), value }
            }
            _ => continue,
        };
        match stack.last_mut() {
            Some(Open::List { items, .. }) => items.push(node),
            Some(Open::Map { entries, key, .. }) => match key.take() {
                None => *key = Some(node),
                Some(found) => {
                    let text = match &found.value {
                        Value::Scalar(text) => text.clone(),
                        _ => flow(&found),
                    };
                    entries.push((Key { text, span: found.span }, node));
                }
            },
            None => documents.push(node),
        }
    }
    Ok(documents)
}

/// A YAML document: its top mapping's or sequence's entries unindented.
fn yaml_root(out: &mut Out<'_>, node: &Node, path: &str) {
    match &node.value {
        Value::Map(entries) if !entries.is_empty() => {
            for (key, value) in entries {
                yaml_entry(out, key, value, &step(path, &key.text), 0);
            }
        }
        Value::List(items) if !items.is_empty() => {
            for (index, item) in items.iter().enumerate() {
                yaml_item(out, item, &step(path, &index.to_string()), 0);
            }
        }
        _ => out.line(0, yaml_inline(node), Some(node.span.clone()), None),
    }
}

/// A scalar or empty collection as it shows after its key or dash.
fn yaml_inline(node: &Node) -> String {
    match &node.value {
        Value::Scalar(text) => text.clone(),
        Value::Map(_) => "{}".into(),
        Value::List(_) => "[]".into(),
    }
}

/// A collection's children, one level in.
fn yaml_children(out: &mut Out<'_>, node: &Node, path: &str, depth: usize) {
    match &node.value {
        Value::Map(entries) => {
            for (key, value) in entries {
                yaml_entry(out, key, value, &step(path, &key.text), depth);
            }
        }
        Value::List(items) => {
            for (index, item) in items.iter().enumerate() {
                yaml_item(out, item, &step(path, &index.to_string()), depth);
            }
        }
        Value::Scalar(_) => {}
    }
}

/// Whether a node is an object or array with something in it.
fn nested(node: &Node) -> Option<(char, char)> {
    match &node.value {
        Value::Map(entries) if !entries.is_empty() => Some(('{', '}')),
        Value::List(items) if !items.is_empty() => Some(('[', ']')),
        _ => None,
    }
}

/// `key: value`, or `key:` with its object or array below.
fn yaml_entry(out: &mut Out<'_>, key: &Key, value: &Node, path: &str, depth: usize) {
    let whole = Some(key.span.start..value.span.end.max(key.span.end));
    let Some((open, close)) = nested(value) else {
        let shown = yaml_inline(value);
        let text = if shown.is_empty() { format!("{}:", key.text) } else { format!("{}: {shown}", key.text) };
        out.line(depth, text, whole, None);
        return;
    };
    if out.closed(path) {
        let text = format!("{}: {}", key.text, out.folded_text(open, close));
        out.line(depth, text, whole, Some((path.to_string(), false)));
        return;
    }
    out.line(depth, format!("{}:", key.text), Some(key.span.clone()), Some((path.to_string(), true)));
    yaml_children(out, value, path, depth + 1);
}

/// `- value`, or `-` with its object or array below.
fn yaml_item(out: &mut Out<'_>, item: &Node, path: &str, depth: usize) {
    let Some((open, close)) = nested(item) else {
        let shown = yaml_inline(item);
        let text = if shown.is_empty() { "-".to_string() } else { format!("- {shown}") };
        out.line(depth, text, Some(item.span.clone()), None);
        return;
    };
    if out.closed(path) {
        let text = format!("- {}", out.folded_text(open, close));
        out.line(depth, text, Some(item.span.clone()), Some((path.to_string(), false)));
        return;
    }
    let start = item.span.start;
    out.line(depth, "-", Some(start..start), Some((path.to_string(), true)));
    yaml_children(out, item, path, depth + 1);
}

// TOML.

/// A TOML key as written and its bytes.
fn toml_key(key: Option<&toml_edit::Key>, name: &str) -> (String, Option<usize>) {
    match key {
        Some(key) => (key.display_repr().into_owned(), key.span().map(|span| span.start)),
        None => (name.to_string(), None),
    }
}

/// A table's body: its values (dotted keys flattened) first, then its
/// tables and arrays of tables under their headers, one level in.
fn toml_table(out: &mut Out<'_>, table: &toml_edit::Table, path: &str, names: &[String], depth: usize) {
    toml_values(out, table, path, "", depth);
    for (name, item) in table {
        let (shown, _) = toml_key(table.key(name), name);
        let inner = step(path, name);
        let mut header = names.to_vec();
        header.push(shown);
        match item {
            toml_edit::Item::Table(sub) if !sub.is_dotted() => {
                toml_header(out, sub, (&inner, &header), false, depth);
            }
            toml_edit::Item::ArrayOfTables(array) => {
                for (index, sub) in array.iter().enumerate() {
                    toml_header(out, sub, (&step(&inner, &index.to_string()), &header), true, depth);
                }
            }
            _ => {}
        }
    }
}

/// `[name]` or `[[name]]`, folding the table below it.
fn toml_header(
    out: &mut Out<'_>,
    table: &toml_edit::Table,
    (path, names): (&str, &[String]),
    array: bool,
    depth: usize,
) {
    let name = names.join(".");
    let header = if array { format!("[[{name}]]") } else { format!("[{name}]") };
    if out.closed(path) {
        let text = format!("{header} {}", out.ellipsis);
        out.line(depth, text, table.span(), Some((path.to_string(), false)));
        return;
    }
    out.line(depth, header, table.span(), Some((path.to_string(), true)));
    toml_table(out, table, path, names, depth + 1);
}

/// A table's values, each `key = value`; a dotted key's values under
/// `prefix`.
fn toml_values(out: &mut Out<'_>, table: &toml_edit::Table, path: &str, prefix: &str, depth: usize) {
    for (name, item) in table {
        let (shown, start) = toml_key(table.key(name), name);
        let inner = step(path, name);
        match item {
            toml_edit::Item::Value(value) => {
                let label = format!("{prefix}{shown} = ");
                toml_value(out, (&label, start), value, &inner, (depth, false));
            }
            toml_edit::Item::Table(sub) if sub.is_dotted() => {
                toml_values(out, sub, &inner, &format!("{prefix}{shown}."), depth);
            }
            _ => {}
        }
    }
}

/// A value after `label`, which starts at `start`: a scalar as written,
/// or an array or inline table with its items one level in. `comma` when
/// one follows it.
fn toml_value(
    out: &mut Out<'_>,
    (label, start): (&str, Option<usize>),
    value: &toml_edit::Value,
    path: &str,
    (depth, comma): (usize, bool),
) {
    let span = value.span();
    let start = start.or_else(|| span.as_ref().map(|span| span.start));
    let whole = match (start, &span) {
        (Some(start), Some(span)) => Some(start..span.end.max(start)),
        _ => None,
    };
    let comma = if comma { "," } else { "" };
    let (open, close, count) = match value {
        toml_edit::Value::Array(array) => ('[', ']', array.len()),
        toml_edit::Value::InlineTable(table) => ('{', '}', table.len()),
        scalar => {
            let shown = match &span {
                Some(span) => written(out.source, span, scalar.as_str().unwrap_or_default()),
                None => scalar.to_string().trim().to_string(),
            };
            out.line(depth, format!("{label}{shown}{comma}"), whole, None);
            return;
        }
    };
    if count == 0 {
        out.line(depth, format!("{label}{open}{close}{comma}"), whole, None);
        return;
    }
    if out.closed(path) {
        let text = format!("{label}{}{comma}", out.folded_text(open, close));
        out.line(depth, text, whole, Some((path.to_string(), false)));
        return;
    }
    let head = match (start, &span) {
        (Some(start), Some(span)) => Some(start..span.start + 1),
        _ => None,
    };
    out.line(depth, format!("{label}{open}"), head, Some((path.to_string(), true)));
    match value {
        toml_edit::Value::Array(array) => {
            for (index, item) in array.iter().enumerate() {
                toml_value(out, ("", None), item, &step(path, &index.to_string()), (depth + 1, index + 1 < count));
            }
        }
        toml_edit::Value::InlineTable(table) => {
            for (index, (name, item)) in table.iter().enumerate() {
                let (shown, start) = toml_key(table.key(name), name);
                let label = format!("{shown} = ");
                toml_value(out, (&label, start), item, &step(path, name), (depth + 1, index + 1 < count));
            }
        }
        _ => {}
    }
    let end = span.map(|span| span.end.saturating_sub(1)..span.end);
    out.line(depth, format!("{close}{comma}"), end, None);
}

// Layout.

/// `text` formatted as `syntax` and laid out as Preview's lines: the fold
/// gutter (`▾` open, `▸` folded; `v` and `>` in ASCII) in `gutter`, then
/// the highlighted line. A file that does not parse gives its error's
/// line and column, then its source.
pub fn render(
    text: &str,
    syntax: Syntax,
    folded: &BTreeSet<String>,
    ascii: bool,
    width: u16,
    styles: &Styles,
) -> Rendered {
    let (hint, name) = syntax.names();
    let mut out = Rendered {
        blocks: vec![Block { kind: Kind::Code(hint.into()), source: 0..text.len(), parent: None }],
        width,
        ..Rendered::default()
    };
    match format(text, syntax, folded, ascii) {
        Ok(lines) => {
            let joined: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
            let highlighted = highlighted(&joined.join("\n"), hint, styles);
            let (open, closed) = if ascii { ("v", ">") } else { ("▾", "▸") };
            for (index, line) in lines.into_iter().enumerate() {
                let marker = match &line.fold {
                    Some((_, true)) => open,
                    Some((_, false)) => closed,
                    None => " ",
                };
                let mut spans = vec![Span { text: format!("{marker} "), style: styles.of(Role::Gutter), source: None }];
                let mut content = styled(highlighted.get(index), &line.text, styles);
                if let Some(source) = &line.source {
                    if let Some(first) = content.first_mut() {
                        first.source = Some(source.clone());
                    }
                    if content.len() > 1
                        && let Some(last) = content.last_mut()
                    {
                        last.source = Some(source.end..source.end);
                    }
                }
                spans.extend(content);
                if let Some((path, _)) = line.fold {
                    out.folds.insert(index, path);
                }
                out.pieces.push(Piece::Line(Line { spans, block: Some(0) }));
            }
        }
        Err(problem) => invalid(&mut out, text, (hint, name), &problem, styles),
    }
    out
}

/// A file that does not parse, laid out in `out`'s first block: its
/// error's line and column, a blank line, then its source highlighted as
/// `hint`. `name` says what it is not valid as.
pub(super) fn invalid(out: &mut Rendered, text: &str, (hint, name): (&str, &str), problem: &Problem, styles: &Styles) {
    let said = format!("Not valid {name} at line {}, column {}: {}", problem.line, problem.column, problem.message);
    let style = styles.of(Role::AttentionError);
    out.pieces.push(Piece::Line(Line { spans: vec![Span { text: said, style, source: None }], block: None }));
    out.pieces.push(Piece::Line(Line { spans: Vec::new(), block: None }));
    source_lines(out, text, hint, styles);
}

/// Highlighted lines of `text`, none without colour.
fn highlighted(text: &str, hint: &str, styles: &Styles) -> Vec<ratatui::text::Line<'static>> {
    if styles.color() { highlight::lines(text, hint, styles, &Stop::never()) } else { Vec::new() }
}

/// A highlighted line's spans, or `text` plain.
fn styled(line: Option<&ratatui::text::Line<'static>>, text: &str, styles: &Styles) -> Vec<Span> {
    let spans: Vec<Span> = line
        .map(|line| {
            line.spans
                .iter()
                .map(|span| Span { text: span.content.to_string(), style: span.style, source: None })
                .collect()
        })
        .unwrap_or_default();
    if spans.is_empty() || spans.iter().map(|span| span.text.len()).sum::<usize>() != text.len() {
        return vec![Span { text: text.to_string(), style: plain(styles), source: None }];
    }
    spans
}

fn plain(styles: &Styles) -> Style {
    styles.of(Role::Text)
}

/// The file's own lines after its error, highlighted, each span showing
/// exactly its bytes.
fn source_lines(out: &mut Rendered, text: &str, hint: &str, styles: &Styles) {
    let highlighted = highlighted(text, hint, styles);
    let mut at = 0;
    for (index, raw) in text.split('\n').enumerate() {
        let start = at;
        at += raw.len() + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if index > 0 && start >= text.len() {
            break;
        }
        let mut offset = start;
        let spans = styled(highlighted.get(index), line, styles)
            .into_iter()
            .map(|mut span| {
                span.source = Some(offset..offset + span.text.len());
                offset += span.text.len();
                span
            })
            .collect();
        out.pieces.push(Piece::Line(Line { spans, block: Some(0) }));
    }
}

/// The fold paths of a layout's lines, by piece: what a click on a marker
/// or Enter on its line folds or unfolds.
pub fn fold_at(rendered: &Rendered, piece: usize) -> Option<&str> {
    rendered.folds.get(&piece).map(String::as_str)
}

/// Folds or unfolds `path`: true when it is folded now.
pub fn toggle(folded: &mut BTreeSet<String>, path: &str) -> bool {
    if folded.remove(path) {
        false
    } else {
        folded.insert(path.to_string());
        true
    }
}

#[cfg(test)]
mod tests;
