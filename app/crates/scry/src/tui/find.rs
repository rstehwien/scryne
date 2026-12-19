//! The find bar of a document view (020 Find and replace): its query, the
//! `Aa` (case) and `.*` (regular expression) toggles, the matches in the
//! text the view shows, and the replacement field Replace adds.
//!
//! Matching runs over the text a presentation's cursor moves through:
//! Source's buffer, Diff's lines as shown, or Preview's rendered text, one
//! line per laid-out line ([`super::docview::text`]), where an image or
//! diagram drawn as text matches by that text, selected whole. The
//! pattern is the `regex` crate's, built as `search.text` builds it: the
//! query escaped unless `.*` is on, case-insensitive unless `Aa` is on,
//! with `^` and `$` at line ends. An invalid expression's error shows in
//! the bar and matches nothing. Matches are kept with the text they were
//! found in and found again when that text changes, as every generation
//! does; the bar keeps its query.
//!
//! The current match is the one the cursor's selection covers: Enter and
//! Shift+Enter select the next and previous from there, wrapping around,
//! and typing selects the first match from where the cursor was when the
//! bar opened. Replace replaces the current match in Source as one undo
//! step and goes to the next; Replace all replaces every match as one.

use std::ops::Range;
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer as Cells;
use ratatui::layout::Rect;
use ratatui::style::Style;
use regex::{Regex, RegexBuilder};

use super::app::{App, Effect, Hit, Point};
use super::buffer::Buffer;
use super::chrome;
use super::document::{self, DocKey, Document, Format, Presentation};
use super::docview::text;
use super::editing::shown_as;
use super::glyphs::Glyph;
use super::panels::Resource;
use super::style::Role;

/// The most bytes a compiled pattern takes, as `search.text` allows.
const SIZE_LIMIT: usize = 1 << 20;

/// The cells the fields leave for the count or the error: enough for a
/// short error such as `Invalid: unclosed group`; a longer one is cut
/// short, and Enter says it whole.
const LABEL_ROOM: u16 = 24;

/// Which field of the bar typing goes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Query,
    Replacement,
}

/// A control of the bar, for the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The disclosure marker that shows or hides the Replace row.
    Toggle,
    Query,
    Case,
    Regex,
    Previous,
    Next,
    Close,
    Replacement,
    Replace,
    ReplaceAll,
}

impl Part {
    /// What hovering the control says.
    pub fn tip(self) -> &'static str {
        match self {
            Self::Toggle => "Click: show or hide Replace (Ctrl+H)",
            Self::Query => "Click, then type: the text to find",
            Self::Case => "Click: match case, Aa (Alt+C)",
            Self::Regex => "Click: a regular expression, .* (Alt+R)",
            Self::Previous => "Click: the previous match (Shift+Enter)",
            Self::Next => "Click: the next match (Enter)",
            Self::Close => "Click: close the find bar (Esc)",
            Self::Replacement => "Click, then type: what replaces a match; $1 is a group's text with .*",
            Self::Replace => "Click: replace this match and go to the next (Enter in Replace)",
            Self::ReplaceAll => "Click: replace every match, as one undo step (Alt+A)",
        }
    }
}

/// The matches found in one text for one pattern.
#[derive(Debug)]
struct Found {
    text: Arc<str>,
    stand_ins: Vec<(Range<usize>, String)>,
    pattern: (String, bool, bool),
    matches: Arc<[Range<usize>]>,
    error: Option<String>,
}

/// A document view's find bar.
#[derive(Debug)]
pub struct Find {
    pub query: String,
    /// `Aa`: the case of letters must match.
    pub case: bool,
    /// `.*`: the query is a regular expression.
    pub regex: bool,
    /// The replacement field, while Replace is shown.
    pub replacement: Option<String>,
    pub field: Field,
    /// Typing goes into the bar, not the document.
    pub active: bool,
    /// Where typing looks for the first match from: the cursor when the
    /// bar opened, then the last match moved to.
    pub origin: usize,
    found: Option<Found>,
}

impl Find {
    pub fn new(query: String, origin: usize) -> Self {
        Self {
            query,
            case: false,
            regex: false,
            replacement: None,
            field: Field::Query,
            active: true,
            origin,
            found: None,
        }
    }

    /// The pattern the query makes: none for an empty query, an error for
    /// an invalid expression.
    pub fn pattern(&self) -> Result<Option<Regex>, String> {
        if self.query.is_empty() {
            return Ok(None);
        }
        let source = if self.regex { self.query.clone() } else { regex::escape(&self.query) };
        RegexBuilder::new(&source)
            .case_insensitive(!self.case)
            .multi_line(true)
            .crlf(true)
            .size_limit(SIZE_LIMIT)
            .build()
            .map(Some)
            .map_err(|error| short(&error))
    }

    /// The matches in `text`, found again only when the text, its stand-ins
    /// or the pattern changed since the last time. A stand-in (Preview's
    /// text drawn for a visual with no picture) that matches makes its
    /// range in `text` a match, the visual selected whole.
    pub fn refresh(&mut self, text: &Arc<str>, stand_ins: &[(Range<usize>, String)]) -> Arc<[Range<usize>]> {
        let pattern = (self.query.clone(), self.case, self.regex);
        if let Some(found) = self
            .found
            .as_ref()
            .filter(|found| Arc::ptr_eq(&found.text, text) && found.pattern == pattern && found.stand_ins == stand_ins)
        {
            return found.matches.clone();
        }
        let (matches, error) = match self.pattern() {
            Ok(Some(regex)) => {
                let mut matches = find_all(&regex, text);
                let visuals = stand_ins.iter().filter(|(_, shown)| regex.is_match(shown));
                matches.extend(visuals.map(|(range, _)| range.clone()));
                matches.sort_by_key(|found| (found.start, found.end));
                matches.dedup();
                (matches, None)
            }
            Ok(None) => (Vec::new(), None),
            Err(error) => (Vec::new(), Some(error)),
        };
        let matches: Arc<[Range<usize>]> = matches.into();
        let stand_ins = stand_ins.to_vec();
        self.found = Some(Found { text: text.clone(), stand_ins, pattern, matches: matches.clone(), error });
        matches
    }

    /// The matches last found.
    pub fn matches(&self) -> &[Range<usize>] {
        self.found.as_ref().map_or(&[], |found| &found.matches)
    }

    /// The invalid expression's error, as last found.
    pub fn error(&self) -> Option<&str> {
        self.found.as_ref().and_then(|found| found.error.as_deref())
    }

    /// What the bar says of the matches: the error, how many, and which is
    /// current.
    pub fn label(&self, current: Option<usize>) -> String {
        if let Some(error) = self.error() {
            return error.to_string();
        }
        let total = self.matches().len();
        match (total, current) {
            _ if self.query.is_empty() => String::new(),
            (0, _) => "No results".into(),
            (_, Some(index)) => format!("{} of {total}", index + 1),
            (1, None) => "1 match".into(),
            (_, None) => format!("{total} matches"),
        }
    }

    /// The text of a field.
    pub fn text(&self, field: Field) -> &str {
        match field {
            Field::Query => &self.query,
            Field::Replacement => self.replacement.as_deref().unwrap_or(""),
        }
    }

    /// Typed or pasted text into the field typing goes to, its first line
    /// only, without control characters.
    pub fn type_text(&mut self, typed: &str) {
        let line: String = typed.lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).collect();
        match self.field {
            Field::Query => self.query.push_str(&line),
            Field::Replacement => self.replacement.get_or_insert_default().push_str(&line),
        }
    }

    /// Takes the last character of the field typing goes to.
    pub fn backspace(&mut self) {
        match self.field {
            Field::Query => {
                self.query.pop();
            }
            Field::Replacement => {
                if let Some(replacement) = &mut self.replacement {
                    replacement.pop();
                }
            }
        }
    }
}

/// A regex error in one line: its last, without `error: `.
fn short(error: &regex::Error) -> String {
    let text = error.to_string();
    let last = text.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or(&text).trim();
    format!("Invalid: {}", last.trim_start_matches("error: "))
}

/// Every non-empty match of `pattern` in `text`, in order.
pub fn find_all(pattern: &Regex, text: &str) -> Vec<Range<usize>> {
    pattern.find_iter(text).map(|found| found.range()).filter(|range| !range.is_empty()).collect()
}

/// The match the selection covers exactly.
pub fn current(matches: &[Range<usize>], selection: Option<&Range<usize>>) -> Option<usize> {
    let selection = selection?;
    let at = matches.partition_point(|found| found.start < selection.start);
    matches.get(at).filter(|found| *found == selection).map(|_| at)
}

/// The first match at or after `from`, else the first of all.
pub fn nearest(matches: &[Range<usize>], from: usize) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let at = matches.partition_point(|found| found.start < from);
    Some(if at < matches.len() { at } else { 0 })
}

/// The match after (`forward`) or before the current one, wrapping
/// around; with none current, the first after the cursor or the last
/// before it.
pub fn step(matches: &[Range<usize>], selection: Option<&Range<usize>>, cursor: usize, forward: bool) -> Option<usize> {
    let total = matches.len();
    if total == 0 {
        return None;
    }
    if let Some(index) = current(matches, selection) {
        return Some(if forward { (index + 1) % total } else { (index + total - 1) % total });
    }
    if forward {
        return nearest(matches, cursor);
    }
    let before = matches.partition_point(|found| found.start < cursor);
    Some(before.checked_sub(1).unwrap_or(total - 1))
}

/// What replaces the match at `range` of `text`: `with` itself, or with a
/// regular expression, `with` with `$1`, `${name}` and the like expanded
/// from the match's groups.
pub fn replacement(pattern: &Regex, regex: bool, text: &str, range: &Range<usize>, with: &str) -> String {
    if !regex {
        return with.to_string();
    }
    let groups = pattern.captures_at(text, range.start).filter(|groups| groups.get_match().range() == *range);
    match groups {
        Some(groups) => {
            let mut out = String::new();
            groups.expand(with, &mut out);
            out
        }
        None => with.to_string(),
    }
}

/// The columns of a line the matches cover, each from and to; one cell
/// past the text for a match that takes the line's break.
pub fn line_cells(buffer: &Buffer, matches: &[Range<usize>], line: usize) -> Vec<(usize, usize)> {
    let start = buffer.line_start(line);
    let end = start + buffer.line(line).len();
    let first = matches.partition_point(|found| found.end <= start);
    let mut cells = Vec::new();
    for found in &matches[first..] {
        if found.start > end {
            break;
        }
        let from = buffer.position(found.start.max(start)).1;
        let to = buffer.position(found.end.min(end)).1 + usize::from(found.end > end);
        if from < to {
            cells.push((from, to));
        }
    }
    cells
}

/// The matches in the text a document's view shows, found again if that
/// text changed; none without a find bar.
pub fn shown(doc: &mut Document, presentation: Presentation) -> Arc<[Range<usize>]> {
    let Some(mut find) = doc.find.take() else { return Arc::from([]) };
    let stand_ins = stand_ins(doc, presentation);
    let matches =
        text::caret(doc, presentation).map_or_else(|| Arc::from([]), |buffer| find.refresh(buffer.text(), &stand_ins));
    doc.find = Some(find);
    matches
}

/// What a view draws in place of its visuals: Preview's stand-ins.
fn stand_ins(doc: &Document, presentation: Presentation) -> Vec<(Range<usize>, String)> {
    if presentation == Presentation::Preview { text::stand_ins(doc) } else { Vec::new() }
}

/// Typing goes to the document again, as when its text is clicked.
pub fn release(doc: &mut Document) {
    if let Some(find) = &mut doc.find {
        find.active = false;
    }
}

fn resource(key: &DocKey) -> Resource {
    Resource::File { workspace: key.0.clone(), path: key.1.clone() }
}

impl App {
    /// What a document's view shows its text as, for finding in it.
    fn find_presentation(&self, key: &DocKey) -> Presentation {
        shown_as(self.presentation_of(&resource(key)), &key.1)
    }

    /// Why Find cannot run on a document as it is shown, if it cannot.
    pub(super) fn findable(&self, key: &DocKey) -> Result<(), String> {
        let doc = self.documents().get(key).ok_or("the document is not open")?;
        match self.find_presentation(key) {
            Presentation::Source if doc.binary(&key.1) => Err("a binary file has no text to find in".into()),
            Presentation::Source if doc.buffer.is_none() => Err("the document has no text yet".into()),
            Presentation::Preview
                if !matches!(
                    document::format_of(&key.1),
                    Format::Markdown | Format::Data | Format::Table | Format::Archive
                ) =>
            {
                Err(match document::format_of(&key.1) {
                    Format::Pdf | Format::Video | Format::Audio => "a PDF or media file has no text to find in",
                    _ => "an image has no text to find in",
                }
                .into())
            }
            Presentation::Preview if doc.rendered().is_none() => Err("Preview is still laying it out".into()),
            Presentation::Diff if doc.patch.as_ref().is_none_or(|made| made.value.is_err()) => {
                Err("the diff has not been read yet".into())
            }
            _ => Ok(()),
        }
    }

    /// Runs `act` on a document's find bar and the caret of what its view
    /// shows, the matches found in that text first; the view then scrolls
    /// to its cursor. None without a bar or a caret.
    fn with_find<R>(&mut self, key: &DocKey, act: impl FnOnce(&mut Find, &mut Buffer) -> R) -> Option<R> {
        let presentation = self.find_presentation(key);
        let doc = self.documents_mut().get_mut(key)?;
        let mut find = doc.find.take()?;
        let stand_ins = stand_ins(doc, presentation);
        let result = text::caret(doc, presentation).map(|buffer| {
            find.refresh(&buffer.text().clone(), &stand_ins);
            act(&mut find, buffer)
        });
        doc.find = Some(find);
        doc.reveal = true;
        result
    }

    /// Find (Ctrl+F) or, with `replace`, Replace (Ctrl+H): opens the bar
    /// with typing in it, its query the selection when that is on one
    /// line, and selects the first match from the cursor.
    pub(super) fn open_find(&mut self, key: &DocKey, replace: bool) {
        let presentation = self.find_presentation(key);
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        let mut find = doc.find.take();
        let stand_ins = stand_ins(doc, presentation);
        let Some(buffer) = text::caret(doc, presentation) else {
            doc.find = find;
            return;
        };
        let selection = buffer.selection();
        let origin = selection.as_ref().map_or(buffer.cursor(), |range| range.start);
        // A selection of the current match leaves the query as it is, so
        // Ctrl+F after Enter never turns an expression into its match.
        let on_match = find.as_mut().is_some_and(|find| {
            let matches = find.refresh(&buffer.text().clone(), &stand_ins);
            current(&matches, selection.as_ref()).is_some()
        });
        let seed = selection
            .filter(|_| !on_match)
            .map(|range| buffer.text()[range].to_string())
            .filter(|text| !text.contains(['\n', '\r']));
        let find = match find.take() {
            Some(mut find) => {
                if let Some(seed) = seed {
                    find.query = seed;
                }
                find
            }
            None => Find::new(seed.unwrap_or_default(), origin),
        };
        doc.find = Some(find);
        let opened = self.with_find(key, |find, _| {
            find.active = true;
            find.origin = origin;
            find.field = if replace && !find.query.is_empty() { Field::Replacement } else { Field::Query };
            if replace {
                find.replacement.get_or_insert_default();
            }
        });
        if opened.is_some() {
            self.query_changed(key);
        }
    }

    /// A new Preview layout under an open find bar, as when an edit's
    /// layout comes after the query was typed: with no match current, the
    /// first from where the cursor was is selected, as typing would have.
    pub(super) fn find_relaid(&mut self, key: &DocKey) {
        if self.find_presentation(key) != Presentation::Preview {
            return;
        }
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        let Some(mut find) = doc.find.take() else { return };
        let stand_ins = stand_ins(doc, Presentation::Preview);
        let mut selected = false;
        if let Some(buffer) = text::caret(doc, Presentation::Preview)
            && !find.query.is_empty()
        {
            let matches = find.refresh(&buffer.text().clone(), &stand_ins);
            if current(&matches, buffer.selection().as_ref()).is_none()
                && let Some(index) = nearest(&matches, find.origin)
            {
                buffer.select(matches[index].clone());
                selected = true;
            }
        }
        doc.find = Some(find);
        doc.reveal |= selected;
    }

    /// The query or a toggle changed: the first match from where the
    /// cursor was is selected; with none, the cursor goes back there.
    fn query_changed(&mut self, key: &DocKey) {
        self.with_find(key, |find, buffer| match nearest(find.matches(), find.origin) {
            Some(index) => buffer.select(find.matches()[index].clone()),
            None => buffer.set_cursor(find.origin),
        });
    }

    /// Enter or Shift+Enter: the next or previous match, selected.
    fn find_step(&mut self, key: &DocKey, forward: bool) {
        let moved = self.with_find(key, |find, buffer| {
            let index = step(find.matches(), buffer.selection().as_ref(), buffer.cursor(), forward)?;
            let found = find.matches()[index].clone();
            find.origin = found.start;
            buffer.select(found);
            Some(())
        });
        if moved.flatten().is_none() {
            self.no_match(key);
        }
    }

    /// Says why there is no match to go to.
    fn no_match(&mut self, key: &DocKey) {
        let said = self.documents().get(key).and_then(|doc| doc.find.as_ref()).map(|find| {
            if find.query.is_empty() {
                "Find: type what to find".to_string()
            } else {
                format!("Find: {}", find.label(None))
            }
        });
        if let Some(said) = said {
            self.notify(said);
        }
    }

    /// Why Replace cannot change the document, if it cannot.
    pub(super) fn replaceable(&self, key: &DocKey) -> Result<(), String> {
        if self.find_presentation(key) != Presentation::Source {
            return Err("Preview and Diff are not edited as text; Replace works in Source".into());
        }
        self.findable(key)?;
        self.documents().get(key).ok_or("the document is not open")?.editable()
    }

    /// Shows or hides the Replace row; refused where Replace cannot edit.
    fn toggle_replace(&mut self, key: &DocKey) {
        if let Err(reason) = self.replaceable(key) {
            self.notify(format!("Replace: {reason}"));
            return;
        }
        self.with_find(key, |find, _| {
            find.active = true;
            if find.replacement.take().is_some() {
                find.field = Field::Query;
            } else {
                find.replacement = Some(String::new());
                find.field = Field::Replacement;
            }
        });
    }

    /// The replacements the bar would make: of the current match only, or
    /// of every match. With `one` and no match current, the next match is
    /// selected instead and there is nothing to replace yet.
    fn replacements(&mut self, key: &DocKey, one: bool) -> Vec<(Range<usize>, String)> {
        let planned = self.with_find(key, |find, buffer| {
            let Ok(Some(pattern)) = find.pattern() else { return Vec::new() };
            let with = find.replacement.clone().unwrap_or_default();
            let text = buffer.text().clone();
            let matches = find.matches().to_vec();
            let chosen: Vec<Range<usize>> = if one {
                let index = current(&matches, buffer.selection().as_ref());
                if index.is_none()
                    && let Some(next) = step(&matches, None, buffer.cursor(), true)
                {
                    buffer.select(matches[next].clone());
                }
                index.map(|index| matches[index].clone()).into_iter().collect()
            } else {
                matches
            };
            chosen
                .into_iter()
                .map(|range| {
                    let replaced = replacement(&pattern, find.regex, &text, &range, &with);
                    (range, replaced)
                })
                .collect()
        });
        planned.unwrap_or_default()
    }

    /// Replace: the current match replaced as one undo step, then the next
    /// selected; with none current, the next is selected first.
    fn replace_one(&mut self, key: &DocKey) {
        if let Err(reason) = self.replaceable(key) {
            self.notify(format!("Replace: {reason}"));
            return;
        }
        let planned = self.replacements(key, true);
        let Some((range, with)) = planned.into_iter().next() else {
            if self.documents().get(key).and_then(|doc| doc.find.as_ref()).is_some_and(|find| find.matches().is_empty())
            {
                self.no_match(key);
            }
            return;
        };
        if self.change(key, |buffer| buffer.replace(range, &with, None).is_some()) {
            self.with_find(key, |find, buffer| {
                if let Some(index) = nearest(find.matches(), buffer.cursor()) {
                    let found = find.matches()[index].clone();
                    find.origin = found.start;
                    buffer.select(found);
                }
            });
        }
    }

    /// Replace all: every match replaced, as one undo step.
    fn replace_every(&mut self, key: &DocKey) {
        if let Err(reason) = self.replaceable(key) {
            self.notify(format!("Replace all: {reason}"));
            return;
        }
        let planned = self.replacements(key, false);
        if planned.is_empty() {
            self.no_match(key);
            return;
        }
        let count = planned.len();
        if self.change(key, |buffer| buffer.replace_each(&planned).is_some()) {
            self.notify(if count == 1 { "Replaced 1 match".to_string() } else { format!("Replaced {count} matches") });
        }
    }

    /// Closes a document's find bar; the cursor stays on the match.
    pub(super) fn close_find(&mut self, key: &DocKey) {
        if let Some(doc) = self.documents_mut().get_mut(key) {
            doc.find = None;
        }
    }

    /// A key for a focused document's find bar: typing, Backspace, Enter
    /// and Shift+Enter, Tab between its fields, Alt+C, Alt+R and Alt+A,
    /// Escape closing it; the other keys of a bar with typing in it do
    /// nothing. None when the bar does not take the key: Ctrl keys, or any
    /// key while typing goes to the document, but Escape, which closes it.
    pub(super) fn find_key(&mut self, key: &DocKey, event: &KeyEvent) -> Option<Vec<Effect>> {
        let find = self.documents().get(key)?.find.as_ref()?;
        let (active, replacing, field) = (find.active, find.replacement.is_some(), find.field);
        if event.code == KeyCode::Esc {
            self.close_find(key);
            return Some(Vec::new());
        }
        if !active || event.modifiers.contains(KeyModifiers::CONTROL) {
            return None;
        }
        let alt = event.modifiers.contains(KeyModifiers::ALT);
        match event.code {
            KeyCode::Char(c) if alt => match c.to_ascii_lowercase() {
                'c' => self.find_toggle(key, Part::Case),
                'r' => self.find_toggle(key, Part::Regex),
                'a' => self.replace_every(key),
                _ => {}
            },
            KeyCode::Char(c) => {
                self.with_find(key, |find, _| find.type_text(c.encode_utf8(&mut [0; 4])));
                if field == Field::Query {
                    self.query_changed(key);
                }
            }
            KeyCode::Backspace => {
                self.with_find(key, |find, _| find.backspace());
                if field == Field::Query {
                    self.query_changed(key);
                }
            }
            KeyCode::Enter if field == Field::Replacement => self.replace_one(key),
            KeyCode::Enter => self.find_step(key, !event.modifiers.contains(KeyModifiers::SHIFT)),
            KeyCode::Tab | KeyCode::BackTab if replacing => {
                self.with_find(key, |find, _| {
                    find.field = if field == Field::Query { Field::Replacement } else { Field::Query };
                });
            }
            _ => {}
        }
        Some(Vec::new())
    }

    /// `Aa` or `.*` turned on or off: the matches are found again.
    fn find_toggle(&mut self, key: &DocKey, part: Part) {
        self.with_find(key, |find, _| match part {
            Part::Case => find.case = !find.case,
            _ => find.regex = !find.regex,
        });
        self.query_changed(key);
    }

    /// Pasted text for a document's find bar while typing goes to it;
    /// false when it does not.
    pub(super) fn paste_find(&mut self, key: &DocKey, pasted: &str) -> bool {
        let Some(find) = self.documents().get(key).and_then(|doc| doc.find.as_ref()).filter(|find| find.active) else {
            return false;
        };
        let field = find.field;
        self.with_find(key, |find, _| find.type_text(pasted));
        if field == Field::Query {
            self.query_changed(key);
        }
        true
    }

    /// A click on a control of a document's find bar.
    pub(super) fn find_click(&mut self, tab: u64, part: Part) -> Vec<Effect> {
        let Some(found) = self.panels().tab(tab).cloned() else { return Vec::new() };
        self.set_focus(Point { group: found.group, tab: Some(tab) });
        let Resource::File { workspace, path } = found.view else { return Vec::new() };
        let key = (workspace, path);
        match part {
            Part::Toggle => self.toggle_replace(&key),
            Part::Query | Part::Replacement => {
                self.with_find(&key, |find, _| {
                    find.active = true;
                    find.field = if part == Part::Query { Field::Query } else { Field::Replacement };
                });
            }
            Part::Case | Part::Regex => self.find_toggle(&key, part),
            Part::Previous | Part::Next => self.find_step(&key, part == Part::Next),
            Part::Close => self.close_find(&key),
            Part::Replace => self.replace_one(&key),
            Part::ReplaceAll => self.replace_every(&key),
        }
        Vec::new()
    }

    /// The rows a document's find bar takes in its view: none without one,
    /// two with Replace shown in Source.
    pub(super) fn find_rows(&self, key: &DocKey) -> u16 {
        let Some(find) = self.documents().get(key).and_then(|doc| doc.find.as_ref()) else { return 0 };
        1 + u16::from(find.replacement.is_some() && self.find_presentation(key) == Presentation::Source)
    }

    /// Whether typing goes to a document's find bar.
    pub(super) fn finding(&self, key: &DocKey) -> bool {
        self.documents().get(key).and_then(|doc| doc.find.as_ref()).is_some_and(|find| find.active)
    }

    /// Draws a document's find bar in `rect`, its rows at the top of the
    /// view: the Replace marker, the query, `Aa`, `.*`, the count or the
    /// error, `‹` `›` and close; then the replacement with Replace and
    /// Replace all. `focused` draws where typing goes.
    pub(super) fn draw_find(&mut self, key: &DocKey, tab: u64, rect: Rect, focused: bool, buf: &mut Cells) {
        let presentation = self.find_presentation(key);
        let replace_ok = self.replaceable(key).is_ok();
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        shown(doc, presentation);
        let selection = text::current(doc, presentation).and_then(Buffer::selection);
        let Some(find) = doc.find.as_ref() else { return };
        let label = find.label(current(find.matches(), selection.as_ref()));
        let (query, replacement) = (find.query.clone(), find.replacement.clone());
        let (case, regex, field, error) = (find.case, find.regex, find.field, find.error().is_some());
        let any = !find.matches().is_empty();
        let typing = focused && find.active;
        let replacing = replacement.is_some() && presentation == Presentation::Source;
        let styles = self.styles().clone();
        let ascii = self.glyphs().is_ascii();
        let close = self.glyphs().get(Glyph::Close).to_string();
        let marker = super::navigator::marker(self.glyphs(), replacing);
        buf.set_style(rect, styles.ground(Role::SurfaceRaised));
        let mut bar = Bar { end: rect.right(), x: rect.x, y: rect.y, tab, hits: Vec::new() };
        let plain = |role: Role, hover: bool| {
            if hover { styles.of(Role::SurfaceHover).patch(styles.of(role)) } else { styles.of(role) }
        };
        // The fields' width, one for both rows so they line up whatever the
        // label says: what is left after the controls and a label's room,
        // and on Replace's row after its buttons, within bounds.
        let controls = 22 + LABEL_ROOM;
        let buttons = 4 + chrome::button_width("Replace") + chrome::button_width("Replace all");
        let room = rect.width.saturating_sub(10 + controls).min(rect.width.saturating_sub(11 + buttons)).clamp(8, 40);
        let toggle = format!(" {marker}");
        let style =
            if replace_ok { plain(Role::Text, self.hovering(bar.at(&toggle))) } else { styles.of(Role::TextDisabled) };
        bar.put(buf, &toggle, style, Some(Part::Toggle));
        bar.put(buf, " Find    ", styles.of(Role::TextMuted), None);
        bar.field(buf, &query, room, typing && field == Field::Query, (styles.of(Role::Input), Part::Query));
        for (part, on, chip) in [(Part::Case, case, " Aa "), (Part::Regex, regex, " .* ")] {
            bar.put(buf, " ", styles.of(Role::Text), None);
            let role = if self.hovering(bar.at(chip)) {
                Role::ButtonHover
            } else if on {
                Role::ButtonDefault
            } else {
                Role::Button
            };
            bar.put(buf, chip, styles.of(role), Some(part));
        }
        bar.put(buf, "  ", styles.of(Role::Text), None);
        let said = if error { styles.of(Role::AttentionError) } else { styles.of(Role::TextMuted) };
        // A label longer than what is left before `‹ › ×` is cut short;
        // Enter says it whole.
        let tail = 7 + u16::try_from(super::glyphs::width(&close)).unwrap_or(1);
        let room_left = usize::from(bar.end.saturating_sub(bar.x.saturating_add(tail)));
        let label = chrome::fit_end_text(&label, room_left, self.glyphs().set());
        bar.put(buf, &label, said, None);
        bar.put(buf, "  ", styles.of(Role::Text), None);
        let (back, on) = if ascii { ("<", ">") } else { ("‹", "›") };
        for (part, arrow) in [(Part::Previous, back), (Part::Next, on)] {
            let style =
                if any { plain(Role::Text, self.hovering(bar.at(arrow))) } else { styles.of(Role::TextDisabled) };
            bar.put(buf, arrow, style, Some(part));
            bar.put(buf, " ", styles.of(Role::Text), None);
        }
        bar.put(buf, " ", styles.of(Role::Text), None);
        let style = plain(Role::Text, self.hovering(bar.at(&close)));
        bar.put(buf, &close, style, Some(Part::Close));
        if replacing && rect.height > 1 {
            (bar.x, bar.y) = (rect.x, rect.y + 1);
            let label = "   Replace ";
            bar.put(buf, label, styles.of(Role::TextMuted), None);
            let with = replacement.unwrap_or_default();
            let typed = typing && field == Field::Replacement;
            bar.field(buf, &with, room, typed, (styles.of(Role::Input), Part::Replacement));
            for (part, name) in [(Part::Replace, "Replace"), (Part::ReplaceAll, "Replace all")] {
                bar.put(buf, "  ", styles.of(Role::Text), None);
                let width = chrome::button_width(name);
                if bar.x + width > bar.end {
                    break;
                }
                let at = Rect { x: bar.x, y: bar.y, width, height: 1 };
                let state = chrome::Button { hovered: self.hovering(at), disabled: !any, ..chrome::Button::default() };
                let drawn = chrome::button(buf, (bar.x, bar.y), name, None, state, &styles);
                bar.hits.push((drawn, Hit::Find { tab, part }));
                bar.x += width;
            }
        }
        self.record(bar.hits);
    }
}

/// The find bar being drawn: where the next control goes, up to `end`,
/// and the controls' hits.
struct Bar {
    end: u16,
    x: u16,
    y: u16,
    tab: u64,
    hits: Vec<(Rect, Hit)>,
}

impl Bar {
    /// Where `text` would go next.
    fn at(&self, text: &str) -> Rect {
        let width = u16::try_from(super::glyphs::width(text)).unwrap_or(u16::MAX);
        Rect { x: self.x, y: self.y, width, height: 1 }
    }

    /// Puts `text` next, as much as fits; a control's hit with `part`.
    fn put(&mut self, buf: &mut Cells, text: &str, style: Style, part: Option<Part>) {
        let width = u16::try_from(super::glyphs::width(text)).unwrap_or(u16::MAX).min(self.end.saturating_sub(self.x));
        if width > 0 {
            buf.set_stringn(self.x, self.y, text, usize::from(width), style);
            if let Some(part) = part {
                self.hits.push((Rect { x: self.x, y: self.y, width, height: 1 }, Hit::Find { tab: self.tab, part }));
            }
        }
        self.x = self.x.saturating_add(width);
    }

    /// A field of `room` cells: its text on `input`, its end shown when
    /// longer, `▏` after it while typing goes there.
    fn field(&mut self, buf: &mut Cells, text: &str, room: u16, typing: bool, (input, part): (Style, Part)) {
        let shown = if typing { format!("{text}▏") } else { text.to_string() };
        let mut kept = Vec::new();
        let mut used = 0;
        for c in shown.chars().rev() {
            let cells = super::glyphs::width(c.encode_utf8(&mut [0; 4]));
            if used + cells > usize::from(room) {
                break;
            }
            used += cells;
            kept.push(c);
        }
        let kept: String = kept.into_iter().rev().collect();
        let padded = format!("{kept}{}", " ".repeat(usize::from(room).saturating_sub(used)));
        self.put(buf, &padded, input, Some(part));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bar and its matches, each as its start and end.
    fn found(text: &str, query: &str, case: bool, regex: bool) -> (Find, Vec<(usize, usize)>) {
        let mut find = Find::new(query.into(), 0);
        find.case = case;
        find.regex = regex;
        let matches = find.refresh(&Arc::from(text), &[]).iter().map(|found| (found.start, found.end)).collect();
        (find, matches)
    }

    /// Find and replace 2: `Aa` matches case; without it case is ignored;
    /// the query is literal until `.*`.
    #[test]
    fn case_and_regular_expressions_change_what_matches() {
        let text = "Foo foo FOO f.o";
        assert_eq!(found(text, "foo", false, false).1, [(0, 3), (4, 7), (8, 11)]);
        assert_eq!(found(text, "foo", true, false).1, [(4, 7)]);
        assert_eq!(found(text, "f.o", false, false).1, [(12, 15)], "literal: the dot is a dot");
        assert_eq!(found(text, "f.o", false, true).1, [(0, 3), (4, 7), (8, 11), (12, 15)]);
        assert_eq!(found(text, "^f", true, true).1, [], "the text starts with F");
        assert_eq!(found("a\nfoo\r\nfoo", "^foo$", false, true).1, [(2, 5), (7, 10)], "^ and $ at line ends, CRLF too");
        assert_eq!(found(text, "x*", false, true).1, [], "empty matches are none");
        let (find, matches) = found(text, "", false, false);
        assert_eq!((matches, find.label(None), find.error()), (Vec::new(), String::new(), None));
    }

    /// Find and replace 2: an invalid expression shows its error and
    /// matches nothing.
    #[test]
    fn an_invalid_expression_says_why_and_matches_nothing() {
        let (find, matches) = found("(a) a", "(a", false, true);
        assert_eq!(matches, []);
        assert_eq!(find.error(), Some("Invalid: unclosed group"));
        assert_eq!(find.label(None), "Invalid: unclosed group");
        let (find, matches) = found("(a) a", "(a", false, false);
        assert_eq!((matches, find.error()), (vec![(0, 2)], None), "literal, it is fine");
    }

    /// Find and replace 1: Enter and Shift+Enter go round the matches,
    /// wrapping past the last and the first; with none current, from the
    /// cursor.
    #[test]
    fn stepping_wraps_around_and_starts_from_the_cursor() {
        let matches = [0..3, 4..7, 8..11];
        assert_eq!(step(&matches, Some(&(4..7)), 7, true), Some(2));
        assert_eq!(step(&matches, Some(&(8..11)), 11, true), Some(0), "past the last: the first");
        assert_eq!(step(&matches, Some(&(0..3)), 3, false), Some(2), "before the first: the last");
        assert_eq!(step(&matches, None, 5, true), Some(2), "from the cursor");
        assert_eq!(step(&matches, None, 5, false), Some(1));
        assert_eq!(step(&matches, None, 0, false), Some(2));
        assert_eq!(step(&matches, Some(&(1..2)), 12, true), Some(0), "a selection that is no match: the cursor");
        assert_eq!(step(&[], None, 0, true), None);
        assert_eq!(nearest(&matches, 9), Some(0), "past the last match: the first");
        assert_eq!(current(&matches, Some(&(4..7))), Some(1));
        assert_eq!(current(&matches, Some(&(4..6))), None);
        let (find, _) = found("foo foo", "foo", false, false);
        assert_eq!((find.label(Some(1)), find.label(None)), ("2 of 2".into(), "2 matches".into()));
        assert_eq!(found("foo", "bar", false, false).0.label(None), "No results");
    }

    /// Replace with `.*` expands the match's groups; without it the text
    /// goes in as typed.
    #[test]
    fn a_replacement_expands_groups_only_with_a_regular_expression() {
        let pattern = Regex::new(r"(\w+)@(\w+)").unwrap();
        let text = "mail ann@host now";
        assert_eq!(replacement(&pattern, true, text, &(5..13), "$2 for $1"), "host for ann");
        assert_eq!(replacement(&pattern, false, text, &(5..13), "$2 for $1"), "$2 for $1");
    }

    /// Matches are found again when the text changes, not otherwise.
    #[test]
    fn matches_are_kept_until_the_text_or_the_pattern_changes() {
        let mut find = Find::new("a".into(), 0);
        let text: Arc<str> = Arc::from("a b a");
        let first = find.refresh(&text, &[]);
        assert!(Arc::ptr_eq(&first, &find.refresh(&text, &[])), "the same text: the same matches");
        let same_words: Arc<str> = Arc::from("a b a");
        assert!(!Arc::ptr_eq(&first, &find.refresh(&same_words, &[])), "another text: found again");
        find.case = true;
        assert!(!Arc::ptr_eq(&first, &find.refresh(&same_words, &[])));
        find.query.push('x');
        assert!(find.refresh(&same_words, &[]).is_empty());
    }

    /// Typing and pasting go into the field typing goes to, one line.
    #[test]
    fn typing_goes_to_the_field_of_its_choice() {
        let mut find = Find::new(String::new(), 0);
        find.type_text("one\ntwo");
        assert_eq!(find.query, "one");
        find.field = Field::Replacement;
        find.type_text("x\ty");
        find.backspace();
        assert_eq!(find.text(Field::Replacement), "x");
        assert_eq!(find.text(Field::Query), "one");
    }

    /// A match's cells on each line it touches, a line's break as a cell.
    #[test]
    fn a_match_paints_the_cells_of_each_line_it_touches() {
        let buffer = Buffer::new("ab cd\nef");
        let (both, across, first) = ([0..2, 3..5], [Range { start: 3, end: 7 }], [Range { start: 0, end: 2 }]);
        assert_eq!(line_cells(&buffer, &both, 0), [(0, 2), (3, 5)]);
        assert_eq!(line_cells(&buffer, &across, 0), [(3, 6)]);
        assert_eq!(line_cells(&buffer, &across, 1), [(0, 1)]);
        assert_eq!(line_cells(&buffer, &first, 1), []);
    }
}
