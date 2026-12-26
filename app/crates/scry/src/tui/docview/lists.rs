//! What Enter, Tab, Space and the comment commands write in the lists and
//! quotes of a Markdown text (024 Editing 2 to 7).
//!
//! The layout's blocks say what the cursor is in, not the characters its
//! line starts with: a `-` in a code block is code. Nothing is changed here;
//! an [`Edit`] or a list of replacements says what to change, and only the
//! line or item at the cursor is, so the bullets and numbers around it stay
//! as written.

use std::ops::Range;

use super::super::buffer::{Buffer, columns};
use super::super::document::{self, Document};
use super::super::markdown::{self, Kind, Piece, Region, Rendered};
use super::super::style::Styles;
use super::edit;
use super::live::{Live, Row};

/// The labels a comment can start with, none first, in the order Tab goes
/// through them.
const LABELS: [&str; 5] = ["", "Note", "Question", "Decision", "Reply"];

/// A replacement of a part of the text, and where the cursor goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub with: String,
    pub cursor: usize,
}

impl Edit {
    /// `with` in place of `range`, the cursor after it.
    fn new(range: Range<usize>, with: String) -> Self {
        Self { cursor: range.start + with.len(), range, with }
    }

    /// Makes the change, as one undo step.
    pub fn apply(&self, buffer: &mut Buffer) -> bool {
        buffer.replace(self.range.clone(), &self.with, Some(self.cursor)).is_some()
    }
}

/// A comment just added, whose label Tab can still change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    /// Where it was added, and the text before and after its label.
    at: usize,
    before: String,
    after: String,
    label: usize,
    /// The text's generation with it; another says the text changed since.
    pub generation: u64,
}

impl Comment {
    /// The bytes of its label, the blank after it included.
    pub fn label(&self) -> Range<usize> {
        let start = self.at + self.before.len();
        start..start + self.written().len()
    }

    fn written(&self) -> String {
        match LABELS[self.label] {
            "" => String::new(),
            label => format!("{label}: "),
        }
    }

    /// Whether it is a quote where it is to be added, and not more of the
    /// block above.
    fn quoted(&self, around: &Around<'_>) -> bool {
        let text = format!("{}{}x{}{}", &around.text[..self.at], self.before, self.after, &around.text[self.at..]);
        let mark = self.at + self.before.trim_end().len() - 1;
        let rendered = markdown::render(&text, around.rendered.width, &Styles::terminal(false));
        rendered.blocks.iter().any(|block| block.kind == Kind::Quote && block.source.start == mark)
    }

    /// The next label, or the one before.
    pub fn turn(&mut self, forward: bool) {
        let by = if forward { 1 } else { LABELS.len() - 1 };
        self.label = (self.label + by) % LABELS.len();
    }

    /// Adds it, as one undo step, with its label selected.
    pub fn apply(&self, buffer: &mut Buffer) -> bool {
        let label = self.label();
        let with = format!("{}{}{}", self.before, self.written(), self.after);
        if buffer.replace(self.at..self.at, &with, Some(label.end)).is_none() {
            return false;
        }
        if !label.is_empty() {
            buffer.select(label);
        }
        true
    }
}

/// How a list item is marked, on the line it starts.
struct Mark {
    /// The bullet or number, and the blanks after it.
    bullet: Range<usize>,
    gap: Range<usize>,
    /// The checkbox after them, a blank after it not included.
    check: Option<Range<usize>>,
    /// Where its text starts.
    text: usize,
}

/// A text and its layout, with the cursor in it.
struct Around<'a> {
    rendered: &'a Rendered,
    buffer: &'a Buffer,
    text: &'a str,
    /// Where a character stands in for the text of an item to come, see
    /// [`started`].
    stand_in: Option<usize>,
}

/// Reads a document's text and the layout of it; none without one of the
/// text as it is now.
fn around<R>(doc: &Document, read: impl FnOnce(&Around<'_>) -> Option<R>) -> Option<R> {
    let rendered = doc.rendered().filter(|_| doc.layout_generation() == Some(doc.generation))?;
    let buffer = doc.buffer.as_ref()?;
    read(&Around { rendered, buffer, text: buffer.text(), stand_in: None })
}

/// Where the line of the cursor ends when it may be an item with a mark and
/// no text yet, right below the text of the item around it, as Tab makes it.
/// Markdown reads that as more of the text, or a `-` as the line under a
/// heading, until there is text after the mark.
fn started(around: &Around<'_>) -> Option<usize> {
    let region = around.region(around.buffer.cursor())?;
    let line = around.line_of(around.buffer.cursor());
    let at = around.line(line);
    let written = around.text[at.clone()].trim_start_matches(|c| blank(c) || c == '>');
    let mark = written.trim_end_matches(blank);
    let digits = mark.trim_end_matches(['.', ')']);
    let marks = matches!(mark, "-" | "*" | "+")
        || digits.len() + 1 == mark.len() && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
    let under = !verbatim(around.kind(region.block?)) && line > region.lines.start;
    let in_item = around.containers_of(region).first().is_some_and(|block| *around.kind(*block) != Kind::Quote);
    (under && in_item && marks && mark.len() < written.len()).then_some(at.end)
}

/// Reads as [`around`] does what is changed in a list: an item just started
/// is read as one, with a character for its text. A mark that makes no item
/// with text either, as a number other than 1 there, is read as the text it
/// is.
fn in_list<R>(doc: &Document, read: impl Fn(&Around<'_>) -> Option<R>) -> Option<(R, Option<usize>)> {
    around(doc, |now| {
        let Some(at) = started(now) else { return Some((read(now)?, None)) };
        let mut buffer = Buffer::new(&format!("{}x{}", &now.text[..at], &now.text[at..]));
        buffer.set_cursor(now.buffer.cursor());
        let rendered = markdown::render(buffer.text(), now.rendered.width, &Styles::terminal(false));
        let text = buffer.text().clone();
        let then = Around { rendered: &rendered, buffer: &buffer, text: &text, stand_in: Some(at) };
        let line = then.line_of(at);
        if then
            .region(at)
            .and_then(|region| then.item(region))
            .is_none_or(|item| then.line_of(then.start(item)) != line)
        {
            return Some((read(now)?, None));
        }
        Some((read(&then)?, Some(at)))
    })
}

/// A range of the text with a character standing in at a place, in the text
/// without it.
fn without(range: Range<usize>, stand_in: Option<usize>) -> Range<usize> {
    let place = |at: usize| at - usize::from(stand_in.is_some_and(|stands| at > stands));
    place(range.start)..place(range.end)
}

/// Whether a block is shown as written, so that no list or quote is in it.
fn verbatim(kind: &Kind) -> bool {
    matches!(kind, Kind::Code(_) | Kind::FrontMatter | Kind::Html | Kind::Diagram | Kind::Table)
}

fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

/// How many bytes of blanks a text starts with.
fn blanks(text: &str) -> usize {
    text.len() - text.trim_start_matches(blank).len()
}

/// Past `depth` quote marks at the start of a line, and a blank after the
/// last; none when it has fewer.
fn past_quotes(line: &str, depth: usize) -> Option<usize> {
    let mut at = 0;
    for _ in 0..depth {
        at += blanks(&line[at..]);
        at += line[at..].strip_prefix('>').map(|_| 1)?;
    }
    Some(at + usize::from(depth > 0 && line[at..].starts_with(blank)))
}

/// The mark after a bullet, the same, or a number, one more, with the same
/// number of digits when it is padded.
fn next_bullet(bullet: &str) -> String {
    let digits = bullet.trim_end_matches(['.', ')']);
    // Markdown takes nine digits at the most.
    match digits.parse::<u32>().ok().filter(|number| *number < 999_999_999) {
        Some(number) => {
            let width = if digits.starts_with('0') { digits.len() } else { 0 };
            format!("{:0width$}{}", number + 1, &bullet[digits.len()..])
        }
        None => bullet.to_string(),
    }
}

impl Around<'_> {
    fn region(&self, offset: usize) -> Option<&Region> {
        self.rendered.regions.get(self.rendered.place_at(offset)?.region)
    }

    fn kind(&self, block: usize) -> &Kind {
        &self.rendered.blocks[block].kind
    }

    /// A line's start, and its text without its line break.
    fn line(&self, line: usize) -> Range<usize> {
        let start = self.buffer.line_start(line);
        start..start + self.buffer.line(line).len()
    }

    fn line_of(&self, offset: usize) -> usize {
        self.buffer.position(offset).0
    }

    /// The quotes and list items a block is in, itself included, from the
    /// innermost.
    fn containers(&self, block: usize) -> Vec<usize> {
        let up = std::iter::successors(Some(block), |at| self.rendered.blocks[*at].parent);
        up.filter(|at| matches!(self.kind(*at), Kind::Quote | Kind::Item | Kind::Task { .. })).collect()
    }

    /// The first character of a region that is not a blank.
    fn first_of(&self, region: &Region) -> usize {
        let line = self.line(region.lines.start);
        line.start + blanks(&self.text[line])
    }

    /// Those a region is in; for a line that draws no block, such as a
    /// quote's `>` alone, those that hold its first character.
    fn containers_of(&self, region: &Region) -> Vec<usize> {
        let first = self.first_of(region);
        let blank = first == self.line(region.lines.start).end;
        let block = region.block.or_else(|| self.rendered.block_at(first).filter(|_| !blank));
        block.map(|block| self.containers(block)).unwrap_or_default()
    }

    /// Where a container's own mark is.
    fn start(&self, container: usize) -> usize {
        self.rendered.blocks[container].source.start
    }

    /// What is written before a container's mark, for a line after the one
    /// it starts on: the marks of the quotes around it, and blanks as wide
    /// as those of the items.
    fn before(&self, container: usize) -> String {
        self.blanked(self.start(container))
    }

    /// The start of a line up to a place, with only the marks of quotes and
    /// blanks as they are.
    fn blanked(&self, start: usize) -> String {
        let line = self.line(self.line_of(start));
        self.text[line.start..start].chars().map(|c| if c == '>' || blank(c) { c } else { ' ' }).collect()
    }

    /// What starts the next line of a container's text.
    fn within(&self, container: usize) -> String {
        let mut within = self.before(container);
        if *self.kind(container) == Kind::Quote {
            within.push_str("> ");
        } else if let Some(mark) = self.mark(container) {
            within.push_str(&" ".repeat(mark.bullet.len()));
            within.push_str(self.gap(&mark));
        }
        within
    }

    /// The blanks between a list item's mark and its text: one where it
    /// starts with nothing or with indented code.
    fn gap(&self, mark: &Mark) -> &str {
        let gap = &self.text[mark.gap.clone()];
        if gap.is_empty() || columns(gap) > 4 { " " } else { gap }
    }

    /// A list item's mark.
    fn mark(&self, item: usize) -> Option<Mark> {
        let start = self.start(item);
        let line = self.line(self.line_of(start));
        let rest = &self.text[start..line.end];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let bullet = start..start + digits + 1;
        self.text.get(bullet.clone()).filter(|_| bullet.end <= line.end)?;
        let gap = bullet.end..bullet.end + blanks(&self.text[bullet.end..line.end]);
        let after = &self.text[gap.end..line.end];
        let check = ["[ ]", "[x]", "[X]"]
            .into_iter()
            .any(|check| after.strip_prefix(check).is_some_and(|rest| rest.is_empty() || rest.starts_with(blank)));
        let check = check.then(|| gap.end..gap.end + 3);
        let text = check
            .as_ref()
            .map_or(gap.end, |check| check.end + usize::from(self.text[check.end..line.end].starts_with(blank)));
        Some(Mark { bullet, gap, check, text })
    }

    /// The mark of the item after one.
    fn next(&self, item: usize) -> String {
        let Some(mark) = self.mark(item) else { return String::new() };
        let gap = self.gap(&mark);
        let check = if mark.check.is_some() { "[ ] " } else { "" };
        format!("{}{gap}{check}", next_bullet(&self.text[mark.bullet]))
    }

    /// The item whose own text a region is: the text on the line of its
    /// mark, and the lines that go on with it. Its other paragraphs, and
    /// the code, quotes and tables in it, are not that.
    fn item(&self, region: &Region) -> Option<usize> {
        if region.block.is_some_and(|block| verbatim(self.kind(block))) {
            return None;
        }
        let item = *self.containers(region.block?).first()?;
        (*self.kind(item) != Kind::Quote && self.line_of(self.start(item)) == region.lines.start).then_some(item)
    }

    /// The item an item's list is in.
    fn outer(&self, item: usize) -> Option<usize> {
        let list = self.rendered.blocks[item].parent?;
        self.rendered.blocks[list].parent.filter(|block| *self.kind(*block) != Kind::Quote)
    }

    /// How many quotes are around a block.
    fn depth(&self, block: usize) -> usize {
        self.containers(block).iter().filter(|at| *self.kind(**at) == Kind::Quote).count()
    }

    /// Whether an item has only its mark.
    fn empty(&self, item: usize, mark: &Mark) -> bool {
        let end = self.rendered.blocks[item].source.end;
        if self.stand_in == Some(mark.text) {
            return true;
        }
        self.text.get(mark.text.min(end)..end).is_none_or(|rest| rest.trim().is_empty())
    }

    /// The line of an empty item without it: the next item of the list
    /// around its own, or else a line after the list, with a blank one
    /// between, as text right below an item is a part of it.
    fn ended(&self, item: usize, line: usize) -> Edit {
        let at = self.line(line);
        if let Some(outer) = self.outer(item) {
            return Edit::new(at, format!("{}{}", self.before(outer), self.next(outer)));
        }
        let list = self.rendered.blocks[item].parent;
        let quote = list.and_then(|list| self.containers(list).first().copied());
        let start = quote.map(|quote| self.within(quote)).unwrap_or_default();
        let above = line.checked_sub(1).map(|above| &self.text[self.line(above)]);
        if above.is_none_or(|above| above.trim_matches(|c| blank(c) || c == '>').is_empty()) {
            return Edit::new(at, start);
        }
        Edit::new(at, format!("{}{}{start}", start.trim_end(), self.buffer.newline()))
    }

    /// See [`enter`].
    fn enter(&self) -> Option<Edit> {
        let selection = self.buffer.selection();
        let range = selection.clone().unwrap_or(self.buffer.cursor()..self.buffer.cursor());
        let from = range.start;
        let region = self.region(from)?;
        let containers = self.containers_of(region);
        let innermost = *containers.first()?;
        let line = self.line_of(from);
        let new = |start: String| Some(Edit::new(range.clone(), format!("{}{start}", self.buffer.newline())));
        if let Some(item) = self.item(region) {
            let mark = self.mark(item)?;
            if selection.is_none() && line == region.lines.start && self.empty(item, &mark) && from >= mark.gap.start {
                return Some(self.ended(item, line));
            }
            if line == region.lines.start && from < mark.text {
                return None;
            }
            return new(format!("{}{}", self.before(item), self.next(item)));
        }
        let at = self.line(line);
        let (written, quotes) = self.quoted(line, &containers);
        if region.block.is_some_and(|block| verbatim(self.kind(block))) {
            let quotes = quotes?;
            let marks = &written[..quotes + blanks(&written[quotes..])];
            let column = from - at.start;
            // In a quote the blanks before the cursor go on, with its marks.
            if column < marks.len() && (quotes == 0 || !self.past_marks(from, &containers)) {
                return None;
            }
            return new(marks[..column.min(marks.len())].to_string());
        }
        // Before the mark a line is added above.
        self.past_marks(from, &containers).then(|| new(self.within(innermost)))?
    }

    /// A line in `containers`, from the innermost, with the marks of the
    /// items that start on it as blanks, and where it goes on after the
    /// marks of the quotes; none where it goes on without them.
    fn quoted(&self, line: usize, containers: &[usize]) -> (String, Option<usize>) {
        let at = self.line(line);
        let mut written = self.text[at.clone()].to_string();
        for item in containers.iter().filter(|item| *self.kind(**item) != Kind::Quote) {
            if let Some(mark) = self.mark(*item).filter(|mark| at.contains(&mark.bullet.start)) {
                let mark = mark.bullet.start - at.start..mark.bullet.end - at.start;
                written.replace_range(mark.clone(), &" ".repeat(mark.len()));
            }
        }
        let depth = containers.first().map_or(0, |innermost| self.depth(*innermost));
        let quotes = past_quotes(&written, depth);
        (written, quotes)
    }

    /// Whether a place is after the quote marks its line starts with, and
    /// not where the line itself does.
    fn past_marks(&self, from: usize, containers: &[usize]) -> bool {
        let line = self.line_of(from);
        let (written, quotes) = self.quoted(line, containers);
        let marked = quotes.map_or(0, |quotes| written[..quotes].trim_end().len());
        let start = self.line(line).start;
        from >= start + marked && from != start
    }

    /// See [`quote_marks`].
    fn quote_marks(&self) -> Option<String> {
        let from = self.buffer.selection().map_or(self.buffer.cursor(), |range| range.start);
        let region = self.region(from)?;
        let containers = self.containers_of(region);
        let quote = *containers.iter().find(|at| *self.kind(**at) == Kind::Quote)?;
        // Code in an item of the quote ends where a line is not indented.
        let code = region.block.is_some_and(|block| verbatim(self.kind(block)));
        let within = if code { *containers.first()? } else { quote };
        self.past_marks(from, &containers).then(|| self.within(within))
    }

    /// The number an item is written with once it moves, where that is not
    /// the one it has: 1 where it starts a list right below the text of
    /// `above`, which another number would be more of; and, for the first of
    /// its list, the one after the item it comes out of.
    fn renumbered(&self, item: usize, above: Option<usize>) -> Option<(Range<usize>, String)> {
        let bullet = self.mark(item)?.bullet;
        let written = &self.text[bullet.clone()];
        let digits = written.trim_end_matches(['.', ')']);
        let now = digits.parse::<u32>().ok()?;
        let ends = &written[digits.len()..];
        let number = if let Some(above) = above {
            let before = self.line_of(bullet.start).checked_sub(1)?;
            let text = self.region(self.buffer.line_start(before))?.block == Some(above);
            let text = text && !self.text[self.line(before)].trim().is_empty();
            let width = if digits.starts_with('0') { digits.len() } else { 0 };
            (text && now != 1).then(|| format!("{:0width$}{ends}", 1))?
        } else {
            let list = self.rendered.blocks[item].parent;
            let first = !self.rendered.blocks[..item].iter().any(|block| block.parent == list);
            let outer = self.mark(self.outer(item)?)?.bullet;
            let outer = &self.text[outer];
            let numbered = outer.starts_with(|c: char| c.is_ascii_digit()) && outer.ends_with(ends);
            (first && numbered).then(|| next_bullet(outer))?
        };
        (number != written).then_some((bullet, number))
    }

    /// See [`shift`].
    fn shift(&self, deeper: bool) -> Option<Vec<(Range<usize>, String)>> {
        let item = self.item(self.region(self.buffer.cursor())?)?;
        let depth = self.depth(item);
        let block = &self.rendered.blocks[item];
        // How far a block's mark is from the marks of the quotes around it.
        let column = |block: usize| {
            let before = self.before(block);
            columns(&before[past_quotes(&before, depth).unwrap_or(0)..])
        };
        let now = column(item);
        let mut number = None;
        let by = if deeper {
            let is_item = |block: usize| matches!(self.kind(block), Kind::Item | Kind::Task { .. });
            let siblings = (0..item).rev().filter(|at| self.rendered.blocks[*at].parent == block.parent);
            let Some(above) = siblings.into_iter().find(|at| is_item(*at)) else { return Some(Vec::new()) };
            // Beside the last item that one has, or else at its text.
            let under = (above + 1..item).rev().find(|at| is_item(*at) && self.outer(*at) == Some(above));
            let within = self.within(above);
            let text = columns(&within[past_quotes(&within, depth).unwrap_or(0)..]);
            if under.is_none() {
                number = self.renumbered(item, Some(above));
            }
            under.map_or(text, column).saturating_sub(now)
        } else {
            number = self.renumbered(item, None);
            now.saturating_sub(self.outer(item).map_or(0, column))
        };
        let tab = deeper && self.buffer.indent_unit() == "\t";
        // What is in the item stays at its text, where that is once its
        // number has more or fewer digits.
        let (was, is) = number.as_ref().map_or((0, 0), |(was, is)| (was.len(), is.len()));
        let (by_first, by) = (by, if deeper { (by + is).saturating_sub(was) } else { (by + was).saturating_sub(is) });
        let first = self.line_of(self.start(item));
        let last = self.line_of(block.source.end.saturating_sub(1).max(block.source.start));
        let mut changes = Vec::new();
        for line in first..=last {
            let at = self.line(line);
            let written = &self.text[at.clone()];
            let by = if line == first { by_first } else { by };
            let Some(quotes) = past_quotes(written, depth).filter(|_| by_first > 0) else { continue };
            let (rest, start) = (&written[quotes..], at.start + quotes);
            if rest.trim().is_empty() && line > first {
                continue;
            }
            if deeper {
                changes.push((start..start, if tab { "\t".to_string() } else { " ".repeat(by) }));
                changes.extend(number.take_if(|_| line == first));
                continue;
            }
            let taken = rest.char_indices().find(|(end, c)| !blank(*c) || columns(&rest[..*end]) >= by);
            let taken = taken.map_or(rest.len(), |(end, _)| end);
            if taken > 0 {
                changes.push((start..start + taken, String::new()));
                changes.extend(number.take_if(|_| line == first));
            }
        }
        Some(changes)
    }

    /// A comment on a line of its own after `line`, or on the first, which
    /// is then blank; each of its lines
    /// starting as `start` says and blank ones as `apart`.
    fn comment(&self, line: Option<usize>, (apart, start): (&str, &str), label: usize) -> Comment {
        let newline = self.buffer.newline();
        let (at, before) = match line {
            Some(line) => (self.line(line).end, format!("{newline}{apart}{newline}{start}")),
            None => (0, start.to_string()),
        };
        // A blank line keeps what follows out of it.
        let next = line.map_or(1, |line| line + 1);
        let follows = next < self.buffer.lines() && !self.text[self.line(next)].trim().is_empty();
        let after = if follows { format!("{newline}{apart}") } else { String::new() };
        Comment { at, before, after, label, generation: 0 }
    }

    /// See [`comment`].
    fn below(&self, label: usize) -> Option<Comment> {
        let place = self.rendered.place_at(self.buffer.cursor())?;
        // From a blank line, the block above it.
        let mut regions = self.rendered.regions[..=place.region].iter().rev();
        let region = regions
            .find(|region| region.block.is_some() || !self.text[self.line(region.lines.start)].trim().is_empty());
        let Some(region) = region else { return Some(self.comment(None, ("", "> "), label)) };
        let containers = self.containers_of(region);
        let quote = containers.iter().rposition(|at| *self.kind(*at) == Kind::Quote);
        let line = quote.map_or(region.lines.end - 1, |quote| self.last_line(containers[quote]));
        let item = containers.get(quote.map_or(0, |quote| quote + 1));
        // In a footnote's definition, which has no block, at its text.
        let at = quote.map_or_else(|| self.first_of(region), |quote| self.start(containers[quote]));
        let footnote =
            markdown::footnote_at(self.text, at).filter(|note| item.is_none_or(|item| self.start(*item) < *note));
        let start = match (footnote, item) {
            (Some(note), _) => format!("{}    ", self.blanked(note)),
            (None, Some(item)) => self.within(*item),
            (None, None) => String::new(),
        };
        Some(self.comment(Some(line), ("", &format!("{start}> ")), label))
    }

    /// The innermost quote the cursor is in.
    fn quote(&self) -> Option<usize> {
        let containers = self.containers_of(self.region(self.buffer.cursor())?);
        containers.into_iter().find(|at| *self.kind(*at) == Kind::Quote)
    }

    /// See [`comment`].
    fn reply(&self, label: usize) -> Option<Comment> {
        let quote = self.quote()?;
        let within = self.within(quote);
        Some(self.comment(Some(self.last_line(quote)), (within.trim_end(), &format!("{within}> ")), label))
    }

    /// The last line of a block that is not blank.
    fn last_line(&self, block: usize) -> usize {
        let source = self.rendered.blocks[block].source.clone();
        let end = source.start + self.text[source.clone()].trim_end().len();
        self.line_of(end.saturating_sub(1).max(source.start))
    }
}

/// What Enter does at the cursor or to the selection: in a list item's text
/// it starts the next item, with the same bullet, the next number or an
/// unchecked box, and on an empty item it ends the list; in a quote it goes
/// on with its marks. None where it adds a line as in Source.
pub fn enter(doc: &Document) -> Option<Edit> {
    let (edit, stand_in) = in_list(doc, |around| around.enter())?;
    Some(Edit { range: without(edit.range, stand_in), ..edit })
}

/// What starts each further line pasted at the cursor or over the selection
/// when that starts in a quote: the quote's marks, as Enter goes on with
/// them, and no bullet. None elsewhere, and where the marks themselves are
/// selected or come after the cursor, as there source is pasted.
pub fn quote_marks(doc: &Document) -> Option<String> {
    around(doc, |around| around.quote_marks())
}

/// Whether the cursor is in a quote, which a reply can go into.
pub fn in_quote(doc: &Document) -> bool {
    around(doc, |around| around.quote()).is_some()
}

/// The replacements that indent the item at the cursor, with all that is in
/// it, to be one of the item above it, or that outdent it to be one of the
/// list around its own. None where the cursor is not in an item's text;
/// empty where there is no such list.
pub fn shift(doc: &Document, deeper: bool) -> Option<Vec<(Range<usize>, String)>> {
    let (changes, stand_in) = in_list(doc, |around| around.shift(deeper))?;
    Some(changes.into_iter().map(|(range, with)| (without(range, stand_in), with)).collect())
}

/// The comment to add below the cursor's block, or the reply to the quote
/// the cursor is in; `name` is the document's. Else why there is none: a
/// reply is only for a quote, and a block without an end, such as a code
/// fence not closed, would take in what is written below it.
pub fn comment(doc: &Document, reply: bool, name: &str) -> Result<Comment, &'static str> {
    let first = match (reply, name.to_lowercase().contains("questions")) {
        (true, _) => "Reply",
        (false, true) => "Decision",
        (false, false) => "",
    };
    let label = LABELS.iter().position(|label| *label == first).unwrap_or(0);
    let comment = around(doc, |around| if reply { around.reply(label) } else { around.below(label) });
    let comment = comment.ok_or("Reply: put the cursor in a quoted comment to reply to")?;
    if around(doc, |around| comment.quoted(around).then_some(())).is_none() {
        return Err("Not added: the block above has no end, such as a closing ```, so a comment would be a part of it");
    }
    Ok(comment)
}

/// A task's checkbox: whether it is checked, and the character that says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkbox {
    pub checked: bool,
    pub mark: Range<usize>,
}

impl Checkbox {
    fn of(rendered: &Rendered, block: usize) -> Option<(Self, Range<usize>)> {
        match &rendered.blocks.get(block)?.kind {
            Kind::Task { checked, marker } => {
                Some((Self { checked: *checked, mark: marker.start + 1..marker.end - 1 }, marker.clone()))
            }
            _ => None,
        }
    }

    /// Checks or unchecks it as one undo step, the cursor and the selection
    /// staying where they are.
    pub fn toggle(&self, buffer: &mut Buffer) -> bool {
        let with = if self.checked { " " } else { "x" };
        buffer.reshape(&[(self.mark.clone(), with.to_string())])
    }
}

/// The checkbox whose `[ ]` the cursor is on.
pub fn checkbox_at_cursor(doc: &Document) -> Option<Checkbox> {
    around(doc, |around| {
        let cursor = around.buffer.cursor();
        let task = *around.containers(around.region(cursor)?.block?).first()?;
        let (checkbox, marker) = Checkbox::of(around.rendered, task)?;
        marker.contains(&cursor).then_some(checkbox)
    })
}

/// The checkbox of the task the cursor is in, the innermost.
pub fn checkbox_around(doc: &Document) -> Option<Checkbox> {
    around(doc, |around| {
        let containers = around.containers(around.region(around.buffer.cursor())?.block?);
        containers.into_iter().find_map(|block| Some(Checkbox::of(around.rendered, block)?.0))
    })
}

/// The checkbox shown at a row and column of Edit, as drawn or as source.
pub fn checkbox_shown(doc: &Document, at: (usize, usize)) -> Option<Checkbox> {
    let rendered = doc.rendered()?;
    edit::with_live(doc, |live| shown(live, rendered, at))?
}

fn shown(live: &Live<'_>, rendered: &Rendered, (row, column): (usize, usize)) -> Option<Checkbox> {
    let tasks = |block: usize| {
        let up = std::iter::successors(Some(block), |at| rendered.blocks.get(*at)?.parent);
        up.into_iter().find_map(|at| Checkbox::of(rendered, at))
    };
    match live.row(row)? {
        Row::Open(part) => {
            let (checkbox, marker) = tasks(live.region_block(part.line)?)?;
            let cells = live.cells(row, &marker)?;
            (cells.0..cells.1).contains(&column).then_some(checkbox)
        }
        Row::Layout(document::Row::Line(piece)) => {
            let Piece::Line(line) = &rendered.pieces[*piece] else { return None };
            // Drawn among the marks before the item's first line.
            let marks = line.spans.first().filter(|span| span.source.is_none())?;
            let at = marks.text.strip_suffix("[ ] ").or_else(|| marks.text.strip_suffix("[x] "))?;
            let from = columns(at);
            (from..from + 3).contains(&column).then(|| tasks(line.block?).map(|(checkbox, _)| checkbox))?
        }
        Row::Layout(_) => None,
    }
}
