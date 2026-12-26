//! Go to line and Set language, the presentation row's position and
//! language chip.
//!
//! Go to line is the palette's `:` mode: `:42`, or `:42:7` with a column,
//! moves the cursor of Source or Edit there, or scrolls Preview to the block
//! holding the line. Typing `:` after the palette's `>`, or first in Find file,
//! turns either into it; Backspace past its `:` lists commands again.
//!
//! A Find in files hit opens at its line and byte column: at once when
//! its document has its text, else once the text is read.
//!
//! Set language lists the syntaxes highlighting knows and Auto detect;
//! the choice highlights that file in Source and Diff from then on and is
//! kept in client state by workspace and path.

use super::app::{App, Overlay, Pick, Point};
use super::buffer::columns;
use super::commands::{Cmd, Item, Target};
use super::document::{self, DocKey, Format, Showing};
use super::docview::{edit, text};
use super::editing::{key_resource, name_of};
use super::highlight;
use super::palette::{Choice, Picker};

/// A control on a document's presentation row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    /// The language chip: Set language….
    Language,
    /// The cursor's `line:column`: Go to line….
    Position,
}

impl Chip {
    /// The command a click runs.
    pub fn command(self) -> Cmd {
        match self {
            Self::Language => Cmd::SetLanguage,
            Self::Position => Cmd::GoToLine,
        }
    }
}

/// Go to line's title, which tells its picker from the others.
pub const GO_TO_LINE: &str = "Go to line";
/// Set language's title.
pub const SET_LANGUAGE: &str = "Set language";

/// A typed `line` or `line:column`, counted from 1; a column not typed
/// yet, as in `42:`, is none.
pub fn parse(needle: &str) -> Option<(usize, Option<usize>)> {
    let (line, column) = match needle.trim().split_once(':') {
        Some((line, column)) => (line, Some(column)),
        None => (needle.trim(), None),
    };
    let line = line.parse::<usize>().ok().filter(|line| *line > 0)?;
    let column = match column {
        None | Some("") => None,
        Some(column) => Some(column.parse::<usize>().ok().filter(|column| *column > 0)?),
    };
    Some((line, column))
}

impl App {
    /// What a file is highlighted as: the language chosen for it, or its
    /// extension or name.
    pub(super) fn hint(&self, key: &DocKey) -> String {
        self.documents().language(key).map_or_else(|| document::hint_of(&key.1), str::to_string)
    }

    /// Why Go to line or Set language cannot act on a document now.
    pub(super) fn check_goto(&self, cmd: Cmd, key: &DocKey) -> Result<(), String> {
        let doc = self.documents().get(key).ok_or("the document is not open")?;
        let binary = doc.binary(&key.1);
        let format = document::format_of(&key.1);
        match cmd {
            Cmd::GoToLine => match self.showing(key) {
                Showing::Diff => Err("Go to line moves in the file's text; this shows Diff".into()),
                Showing::Preview if format.remote() => Err("a binary file has no lines".into()),
                Showing::Preview if !matches!(format, Format::Data | Format::Table) => {
                    Err("an image has no lines; Source shows an SVG's text".into())
                }
                _ if binary => Err("a binary file has no lines".into()),
                _ if doc.text().is_none() => Err("the document has no text yet".into()),
                _ => Ok(()),
            },
            Cmd::SetLanguage if binary => Err("a binary file is not highlighted".into()),
            Cmd::SetLanguage if format == (Format::Image { svg: false }) => Err("an image is not highlighted".into()),
            _ => Ok(()),
        }
    }

    /// Go to line…: the palette at `query`, which starts with `:`.
    pub(super) fn open_go_to_line(&mut self, target: Target, query: &str) {
        let scope = match &target.item {
            Item::File { workspace, path } => {
                let lines = self.documents().get(&(workspace.clone(), path.clone())).map_or(0, |doc| {
                    doc.buffer
                        .as_ref()
                        .map_or_else(|| doc.text().map_or(0, |text| text.lines().count()), super::buffer::Buffer::lines)
                });
                format!("Lines of {} · 1 to {lines}", name_of(path))
            }
            _ => "Lines of the focused document".into(),
        };
        let mut picker = Picker::new(GO_TO_LINE, scope, Vec::new());
        picker.prefix = Some(':');
        picker.note = "line, or line:column · Backspace past : lists commands".into();
        picker.set_query(query);
        self.open_overlay(Overlay::Picker(Box::new(picker), target));
        self.refresh_go_to_line();
    }

    /// The open Go to line picker's one choice, for what is typed.
    pub(super) fn refresh_go_to_line(&mut self) {
        let Some(Overlay::Picker(picker, target)) = self.overlay() else { return };
        if picker.title != GO_TO_LINE {
            return;
        }
        let needle = picker.needle().to_string();
        let target = target.clone();
        let refused = self.check(Cmd::GoToLine, &target).err();
        let mut choice = match (parse(&needle), &target.item) {
            (Some((line, column)), Item::File { workspace, path }) => {
                let label = match column {
                    Some(column) => format!("Line {line}, column {column}"),
                    None => format!("Line {line}"),
                };
                let mut choice = Choice::new(
                    label,
                    Pick::GoToLine { workspace: workspace.clone(), path: path.clone(), line, column },
                );
                choice.about = match self.showing(&(workspace.clone(), path.clone())) {
                    Showing::Preview => "Preview scrolls to the block holding the line".into(),
                    Showing::Edit => "Edit's cursor goes there".into(),
                    _ => "Source's cursor goes there".into(),
                };
                choice
            }
            (Some(_), _) => Choice::new("Go to line", Pick::Command(Cmd::GoToLine)),
            (None, _) if needle.trim().is_empty() => {
                let mut choice = Choice::new("Type a line number, or line:column", Pick::Command(Cmd::GoToLine));
                choice.disabled = Some("type a line number first".into());
                choice
            }
            (None, _) => {
                let mut choice = Choice::new(format!("Not a line: {}", needle.trim()), Pick::Command(Cmd::GoToLine));
                choice.disabled = Some("type a line number, or line:column, such as 42 or 42:7".into());
                choice
            }
        };
        if let Some(reason) = refused {
            choice.disabled = Some(reason);
        }
        // Whatever is typed, the one choice answers it.
        choice.aliases = needle;
        if let Some(Overlay::Picker(picker, _)) = self.overlay_mut() {
            picker.replace_from(0, vec![choice]);
        }
    }

    /// Moves a document to a line, counted from 1, and a column in cells:
    /// the cursor of Source or Edit goes there, scrolled into view; Preview scrolls to
    /// the block holding the line and puts its cursor at the block. A line
    /// past the end is the last.
    pub(super) fn go_to_line(&mut self, key: &DocKey, line: usize, column: Option<usize>) {
        let resource = key_resource(key);
        let showing = self.showing(key);
        self.relaid(key);
        let Some(doc) = self.documents_mut().get_mut(key) else {
            self.notify("Go to line: the document was closed");
            return;
        };
        let Some(text) = doc.text().cloned() else { return };
        let wanted = line.saturating_sub(1);
        let before = if showing == Showing::Edit { edit::before(doc) } else { None };
        let lines = match text::current(doc, showing) {
            Some(buffer) if showing.typed() => buffer.lines(),
            _ => text.lines().count(),
        };
        let last = lines.saturating_sub(1);
        let index = wanted.min(last);
        match (showing, if showing.typed() { text::caret(doc, showing) } else { None }) {
            (Showing::Preview, _) => {
                let offset: usize = text.split_inclusive('\n').take(index).map(str::len).sum();
                doc.anchor = Some(offset);
                doc.pick = Some(offset);
            }
            (_, Some(buffer)) => {
                let offset = buffer.offset_at(index, column.map_or(0, |column| column.saturating_sub(1)));
                buffer.set_cursor(offset);
                doc.placed = true;
                if before.is_some() {
                    edit::moved(doc, before);
                }
                doc.reveal = true;
            }
            (_, None) => doc.show_source_line(index),
        }
        if let Some(tab) = self.panels().find(&resource)
            && let Some(group) = self.panels().tab(tab).map(|found| found.group.clone())
        {
            self.set_focus(Point { group, tab: Some(tab) });
        }
        if wanted > last {
            self.notify(format!("{} has {} lines: the cursor went to the last", name_of(&key.1), last + 1));
        }
    }

    /// Moves a document to a Find in files hit: a line and a byte column,
    /// counted from 1, as `search.text` reports them; a document still
    /// being read goes there once it is.
    pub(super) fn go_to_hit(&mut self, key: &DocKey, line: usize, column: usize) {
        let Some(text) = self.documents().get(key).and_then(|doc| doc.text().cloned()) else {
            self.documents_mut().go_when_read(key.clone(), line, column);
            return;
        };
        let row = text.lines().nth(line.saturating_sub(1)).unwrap_or_default();
        let mut at = column.saturating_sub(1).min(row.len());
        while !row.is_char_boundary(at) {
            at -= 1;
        }
        self.go_to_line(key, line, Some(columns(&row[..at]) + 1));
    }

    /// Set language…: Auto detect, then every syntax by name, the one in
    /// use selected.
    pub(super) fn open_languages(&mut self, target: Target) {
        let Item::File { workspace, path } = &target.item else { return };
        let key = (workspace.clone(), path.clone());
        let chosen = self.documents().language(&key).map(str::to_string);
        let detected =
            highlight::syntax_for(&document::hint_of(path)).map_or(highlight::PLAIN, |syntax| syntax.name.as_str());
        let pick = |syntax: Option<&str>| Pick::Language {
            workspace: workspace.clone(),
            path: path.clone(),
            syntax: syntax.map(str::to_string),
        };
        let mut auto = Choice::new("Auto detect", pick(None));
        auto.detail = format!("{detected}, by its name");
        auto.about = "Highlight it by its name or extension again".into();
        auto.aliases = "automatic default detect".into();
        let mut choices = vec![auto];
        for name in highlight::names() {
            let mut choice = Choice::new(name, pick(Some(name)));
            choice.about = format!("Highlight {} as {name}", name_of(path));
            choices.push(choice);
        }
        let current =
            chosen.as_deref().map_or(0, |chosen| choices.iter().position(|choice| choice.label == chosen).unwrap_or(0));
        if let Some(choice) = choices.get_mut(current) {
            choice.detail = if current == 0 { format!("{} · current", choice.detail) } else { "current".into() };
        }
        let scope = format!("Syntaxes for {}", name_of(path));
        let mut picker = Picker::new(SET_LANGUAGE, scope, choices);
        picker.select(current);
        self.open_overlay(Overlay::Picker(Box::new(picker), target));
    }

    /// Highlights a file as a syntax, or with none by its name again; kept
    /// in client state.
    pub(super) fn choose_language(&mut self, key: DocKey, syntax: Option<String>) {
        let said = match &syntax {
            Some(syntax) => format!("{} is highlighted as {syntax}", name_of(&key.1)),
            None => format!("{} is highlighted by its name again", name_of(&key.1)),
        };
        self.documents_mut().set_language(key, syntax);
        self.mark_dirty();
        self.notify(said);
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_line_and_a_column_are_counted_from_one() {
        assert_eq!(parse("42"), Some((42, None)));
        assert_eq!(parse(" 42:7 "), Some((42, Some(7))));
        assert_eq!(parse("42:"), Some((42, None)), "a column not typed yet");
        for refused in ["", "0", "x", "4x", "42:0", "42:y", ":7", "-3"] {
            assert_eq!(parse(refused), None, "{refused:?}");
        }
    }
}
