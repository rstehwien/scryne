//! Pickers: the command palette and every chooser that shares its
//! conventions (files, panels, focus targets, layouts, groups). Typing
//! filters with fuzzy matching; strong matches outrank a recent but weak
//! one; unavailable choices stay findable with their reason. Highlighting a
//! choice never runs it.

use std::collections::BTreeSet;

use frizbee::{Config, Matcher};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::chrome::{self, Pointer};
use super::glyphs::{self, GlyphSet};
use super::menus;
use super::scrollbar::{Bar, Extent};
use super::style::{Role, Styles};

/// One choice: what it shows, what it matches, and what choosing it does.
#[derive(Clone, Debug)]
pub struct Choice<T> {
    /// Drawn before the label and not matched, such as a file's icon.
    pub icon: String,
    pub label: String,
    /// Dim text after the label, such as a category or a location.
    pub detail: String,
    /// Right-aligned, such as a key binding.
    pub hint: String,
    /// Why it cannot be chosen now: the status line says it, never the row.
    pub disabled: Option<String>,
    /// What it does, as the status line says it while the row is hovered
    /// or selected, such as a command's description.
    pub about: String,
    /// The label is a path: cut at its start when it does not fit.
    pub path: bool,
    /// The detail ends in a path from this byte: when the row does not
    /// fit, the path is cut at its start, keeping the program or file it
    /// names.
    pub detail_path: Option<usize>,
    /// Extra words it matches, such as aliases.
    pub aliases: String,
    /// Added to the match score: recent commands rank a little higher.
    pub bonus: u16,
    pub value: T,
}

impl<T> Choice<T> {
    pub fn new(label: impl Into<String>, value: T) -> Self {
        Self {
            icon: String::new(),
            label: label.into(),
            detail: String::new(),
            hint: String::new(),
            disabled: None,
            about: String::new(),
            path: false,
            detail_path: None,
            aliases: String::new(),
            bonus: 0,
            value,
        }
    }

    fn haystack(&self) -> String {
        format!("{} {} {}", self.label, self.aliases, self.detail)
    }
}

/// A searchable list of choices with a scope label.
#[derive(Clone, Debug)]
pub struct Picker<T> {
    pub title: String,
    /// What the list covers, such as "Commands" or "Files of atlas".
    pub scope: String,
    pub query: String,
    /// A mode character the query starts with, such as the command
    /// palette's `>`; matching ignores it.
    pub prefix: Option<char>,
    /// Added to the hint line, such as how to switch modes.
    pub note: String,
    pub choices: Vec<Choice<T>>,
    /// Indices of the choices that match, best first.
    pub shown: Vec<usize>,
    pub selected: usize,
    top: usize,
    /// The shown rows whose label was cut to fit at the last draw.
    cut: BTreeSet<usize>,
}

/// Choice indices ordered for `query`: every choice, the most recent first,
/// when it is empty; otherwise the matches, best score plus bonus first.
pub fn rank<T>(query: &str, choices: &[Choice<T>]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..choices.len()).collect();
    if query.trim().is_empty() {
        order.sort_by_key(|index| std::cmp::Reverse(choices[*index].bonus));
        return order;
    }
    let haystacks: Vec<String> = choices.iter().map(Choice::haystack).collect();
    let mut matcher = Matcher::from_query(query, &Config::default());
    let mut scored: Vec<(u32, usize)> = matcher
        .match_list(&haystacks)
        .into_iter()
        .map(|found| {
            let index = usize::try_from(found.index).expect("a match indexes the list it came from");
            (u32::from(found.score) + u32::from(choices[index].bonus), index)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, index)| index).collect()
}

impl<T> Picker<T> {
    pub fn new(title: impl Into<String>, scope: impl Into<String>, choices: Vec<Choice<T>>) -> Self {
        let mut picker = Self {
            title: title.into(),
            scope: scope.into(),
            query: String::new(),
            prefix: None,
            note: String::new(),
            choices,
            shown: Vec::new(),
            selected: 0,
            top: 0,
            cut: BTreeSet::new(),
        };
        picker.refilter();
        picker
    }

    /// The query without its mode prefix: what the choices are matched by.
    pub fn needle(&self) -> &str {
        match self.prefix {
            Some(prefix) => self.query.strip_prefix(prefix).unwrap_or(&self.query),
            None => &self.query,
        }
    }

    fn refilter(&mut self) {
        self.shown = rank(self.needle(), &self.choices);
        self.selected = 0;
        self.top = 0;
    }

    pub fn push(&mut self, c: char) {
        self.query.push(c);
        self.refilter();
    }

    pub fn backspace(&mut self) {
        self.query.pop();
        self.refilter();
    }

    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
        self.refilter();
    }

    /// Replaces the choices from `keep` on with `choices`, as results that
    /// arrive while the picker is open; the selected choice stays selected
    /// when it is still shown.
    pub fn replace_from(&mut self, keep: usize, choices: Vec<Choice<T>>) {
        let selected = self.current().map(|choice| choice.label.clone());
        self.choices.truncate(keep);
        self.choices.extend(choices);
        self.shown = rank(self.needle(), &self.choices);
        self.selected = selected
            .and_then(|label| self.shown.iter().position(|index| self.choices[*index].label == label))
            .unwrap_or(0);
    }

    /// Replaces every choice, as the list it shows changes while open: the
    /// query stays, and the choice `same` as the one selected stays
    /// selected when it is still shown.
    pub fn replace_all(&mut self, choices: Vec<Choice<T>>, same: impl Fn(&T, &T) -> bool) {
        let selected = self.current().map(|choice| &choice.value);
        let index = selected.and_then(|was| choices.iter().position(|choice| same(&choice.value, was)));
        self.choices = choices;
        self.shown = rank(self.needle(), &self.choices);
        self.selected = index.and_then(|index| self.shown.iter().position(|shown| *shown == index)).unwrap_or(0);
        self.top = self.top.min(self.shown.len().saturating_sub(1));
    }

    pub fn step(&mut self, delta: isize) {
        let last = self.shown.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }

    /// Scrolls so that shown row `offset` is at the top of a list `view`
    /// rows high; a selection scrolled out moves to the nearest row shown.
    pub fn scroll_to(&mut self, offset: usize, view: usize) {
        if self.shown.is_empty() || view == 0 {
            return;
        }
        self.top = offset.min(self.shown.len().saturating_sub(view));
        self.selected = self.selected.clamp(self.top, (self.top + view - 1).min(self.shown.len() - 1));
    }

    /// Selects the `n`th shown row.
    pub fn select(&mut self, n: usize) {
        if n < self.shown.len() {
            self.selected = n;
        }
    }

    pub fn current(&self) -> Option<&Choice<T>> {
        self.shown.get(self.selected).map(|index| &self.choices[*index])
    }

    /// Labels in shown order, for tests.
    pub fn labels(&self) -> Vec<&str> {
        self.shown.iter().map(|index| self.choices[*index].label.as_str()).collect()
    }

    /// What the status line says for the `n`th shown row while it is
    /// hovered or selected: why it cannot be chosen, else what it does,
    /// each after its whole label when the row was cut to fit; a choice
    /// with neither is named whole, its label and detail.
    pub fn whole(&self, n: usize) -> Option<String> {
        let choice = &self.choices[*self.shown.get(n)?];
        let said = choice.disabled.as_deref().unwrap_or(&choice.about);
        Some(match (said, choice.detail.as_str()) {
            ("", "") => choice.label.clone(),
            ("", detail) => format!("{}  {detail}", choice.label),
            (said, _) if self.cut.contains(&n) => format!("{}: {said}", choice.label),
            (said, _) => said.to_string(),
        })
    }

    /// The key hints the status line shows while the picker is open, its
    /// note first, as what is least known.
    pub fn hints(&self) -> String {
        let hints = "↑↓ choose · Enter run · Esc close";
        if self.note.is_empty() { hints.to_string() } else { format!("{} · {hints}", self.note) }
    }

    /// Draws the picker raised, centred in `area`, and returns each shown
    /// row's rect with its position in the shown list, and the list's
    /// scrollbar, in the right margin, when there are more rows than it
    /// shows. `target` names what the choice acts on. Rows never scroll
    /// sideways: a row that does not fit ends in `…`, and a path keeps its
    /// end. Its key hints are the status line's ([`Picker::hints`]).
    pub fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        target: Option<&str>,
        (styles, set): (&Styles, GlyphSet),
        pointer: Pointer,
    ) -> (Rect, Vec<(Rect, usize)>, Option<Bar>) {
        let width = area.width.saturating_sub(4).clamp(20, 90).min(area.width.saturating_sub(1));
        let rows = u16::try_from(self.shown.len().clamp(1, 14)).unwrap_or(14);
        let header = if target.is_some() { 3 } else { 2 };
        let height = (rows + header + 2).min(area.height.saturating_sub(1));
        let rect = Rect {
            x: area.x + (area.width - width) / 2,
            y: area.y + area.height.saturating_sub(height) / 3,
            width,
            height,
        };
        let inner = chrome::raised(buf, rect, area, (&self.title, ""), styles, set);
        let dim = styles.of(Role::TextMuted);
        let mut y = inner.y;
        if let Some(target) = target {
            // The breadcrumb keeps its end, as a path does.
            let parts = [(Span::styled("Target: ", dim), false), (Span::raw(target), true)];
            buf.set_line(inner.x, y, &chrome::fit_parts(&parts, usize::from(inner.width), set), inner.width);
            y += 1;
        }
        // The filter is labeled, so it never looks like the selected row's ›.
        let prompt = Line::from(vec![
            Span::styled("Search: ", dim),
            Span::styled(format!("{}▏", self.query), styles.of(Role::Input)),
        ]);
        buf.set_line(inner.x, y, &prompt, inner.width);
        // What the list covers, right of the filter, as far as it fits.
        let room = usize::from(inner.width).saturating_sub(prompt.width() + 2);
        if room > 1 {
            let scope = chrome::fit_row(&self.scope, room, set);
            let x = inner.right() - u16::try_from(glyphs::width(&scope)).unwrap_or(inner.width);
            buf.set_string(x, y, scope, dim);
        }
        y += 1;
        let list_height = usize::from(inner.bottom().saturating_sub(y));
        let list_top = y;
        if self.selected < self.top {
            self.top = self.selected;
        } else if list_height > 0 && self.selected >= self.top + list_height {
            self.top = self.selected + 1 - list_height;
        }
        let mut hits = Vec::new();
        self.cut.clear();
        if self.shown.is_empty() {
            buf.set_string(inner.x + 2, y, "No match", dim);
        }
        let mut matcher = Matcher::from_query(self.needle(), &Config::default());
        for (n, index) in self.shown.iter().enumerate().skip(self.top).take(list_height) {
            let choice = &self.choices[*index];
            let row = Rect { x: inner.x, y, width: inner.width, height: 1 };
            let matched: BTreeSet<usize> = if self.needle().trim().is_empty() {
                BTreeSet::new()
            } else {
                matcher
                    .match_one_indices(choice.haystack(), 0)
                    .map(|found| found.indices.iter().filter_map(|at| usize::try_from(*at).ok()).collect())
                    .unwrap_or_default()
            };
            let hint_width = u16::try_from(glyphs::width(&choice.hint)).unwrap_or(u16::MAX);
            let hinted = !choice.hint.is_empty() && hint_width + 4 < row.width;
            let room = usize::from(if hinted { row.width - hint_width - 1 } else { row.width });
            let (line, cut) = choice.line(n == self.selected, room, &matched, (styles, set));
            if cut {
                self.cut.insert(n);
            }
            buf.set_line(row.x, row.y, &line, row.width);
            if hinted {
                buf.set_string(row.right() - hint_width, row.y, &choice.hint, dim);
            }
            menus::mark_row(buf, row, n == self.selected, pointer.on(row), styles);
            hits.push((row, n));
            y += 1;
        }
        let list = Rect {
            x: inner.right(),
            y: list_top,
            width: rect.right().saturating_sub(inner.right()).min(1),
            height: u16::try_from(list_height).unwrap_or(0),
        };
        let bar = Bar::vertical(list, Extent::new(self.shown.len(), list_height, self.top));
        (rect, hits, bar)
    }
}

impl<T> Choice<T> {
    /// The choice's row in `room` cells: the caret, its icon, its label
    /// with the characters `matched` (byte offsets into
    /// [`Choice::haystack`]) in `match`, then its detail, dimmed; never why
    /// it cannot be chosen, which the status line says. A row that does
    /// not fit ends in `…`; a path label drops the detail and keeps its end
    /// instead (`…/src/tui/view.rs`), and a detail ending in a path keeps
    /// that path's end (`detected · …/bin/claude`). In `ascii` a `…` is
    /// `...`. Also whether the label was cut.
    fn line(
        &self,
        selected: bool,
        room: usize,
        matched: &BTreeSet<usize>,
        (styles, set): (&Styles, GlyphSet),
    ) -> (Line<'static>, bool) {
        let style = styles.of(if self.disabled.is_some() { Role::TextDisabled } else { Role::Text });
        let found = style.patch(styles.of(Role::Match));
        let dim = styles.of(Role::TextMuted);
        let caret = if selected { "›" } else { " " };
        let lead = if self.icon.is_empty() { format!("{caret} ") } else { format!("{caret} {} ", self.icon) };
        let detail = if self.detail.is_empty() { String::new() } else { format!("  {}", self.detail) };
        // The label from byte `from`, its matched characters marked.
        let label = |from: usize, mark: &str| {
            let mut spans = vec![Span::styled(lead.clone(), style)];
            if !mark.is_empty() {
                spans.push(Span::styled(mark.to_string(), style));
            }
            for (at, c) in self.label[from..].char_indices() {
                let shown = if matched.contains(&(from + at)) { found } else { style };
                spans.push(Span::styled(chrome::spelled(c.encode_utf8(&mut [0; 4]), set), shown));
            }
            spans
        };
        let labelled = Line::from(label(0, ""));
        let cut = labelled.width() > room;
        let detail = match self.detail_path {
            Some(from)
                if !self.path
                    && labelled.width() + glyphs::width(&detail) > room
                    && self.detail.is_char_boundary(from) =>
            {
                let (before, path) = self.detail.split_at(from);
                let left = room.saturating_sub(labelled.width() + 2 + glyphs::width(before));
                format!("  {before}{}", chrome::fit_path(path, left, set))
            }
            _ => detail,
        };
        let mut spans = labelled.spans;
        spans.push(Span::styled(detail, dim));
        let whole = Line::from(spans);
        if whole.width() <= room || !self.path {
            return (chrome::fit_end(&whole, room, set), cut);
        }
        let ellipsis = chrome::ellipsis(set);
        let fitted = chrome::fit_path(&self.label, room.saturating_sub(glyphs::width(&lead)), set);
        let kept = fitted.strip_prefix(ellipsis).unwrap_or(&fitted);
        let from = self.label.len() - kept.len();
        (chrome::fit_end(&Line::from(label(from, if from > 0 { ellipsis } else { "" })), room, set), cut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices() -> Vec<Choice<usize>> {
        ["Split group right", "Split group down", "Switch layout", "Close view", "Show in file manager"]
            .iter()
            .enumerate()
            .map(|(index, label)| Choice::new(*label, index))
            .collect()
    }

    #[test]
    fn matching_is_fuzzy_and_ranks_by_score() {
        let choices = choices();
        let found =
            |query: &str| rank(query, &choices).into_iter().map(|i| choices[i].label.as_str()).collect::<Vec<_>>();
        assert_eq!(found("sgr")[0], "Split group right");
        assert_eq!(found("split down"), ["Split group down"]);
        assert_eq!(found("clview"), ["Close view"]);
        assert_eq!(found("zzz"), Vec::<&str>::new());
    }

    #[test]
    fn a_strong_match_outranks_a_weak_recent_one_and_recency_orders_the_empty_query() {
        let mut choices = choices();
        choices[2].bonus = 8; // Switch layout, used recently
        let order =
            |query: &str| rank(query, &choices).into_iter().map(|i| choices[i].label.as_str()).collect::<Vec<_>>();
        assert_eq!(order("split")[0], "Split group right", "{:?}", order("split"));
        assert_eq!(order("")[0], "Switch layout");
    }

    #[test]
    fn a_mode_prefix_is_ignored_when_matching() {
        let mut picker = Picker::new("Commands", "All", choices());
        picker.prefix = Some('>');
        picker.set_query(">clview");
        assert_eq!(picker.labels(), ["Close view"]);
        picker.set_query(">");
        assert_eq!(picker.labels().len(), 5, "the prefix alone matches everything");
    }

    #[test]
    fn the_filter_prompt_is_labeled_unlike_the_selected_row() {
        let mut picker = Picker::new("Commands", "All", choices());
        picker.set_query("split");
        let area = Rect::new(0, 0, 60, 12);
        let mut buf = Buffer::empty(area);
        picker.render(area, &mut buf, None, (&Styles::terminal(false), GlyphSet::Unicode), Pointer::default());
        let rows: Vec<String> = (0..area.height)
            .map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>().trim_end().to_string())
            .collect();
        let prompt = rows.iter().find(|row| row.contains("split▏")).expect("the prompt");
        assert!(prompt.contains("Search: split▏") && !prompt.contains('›'), "{rows:#?}");
        assert!(rows.iter().any(|row| row.contains("› Split group right")), "{rows:#?}");
    }

    #[test]
    fn aliases_match_and_unavailable_choices_stay_findable() {
        let mut choices = choices();
        choices[4].aliases = "reveal finder explorer".into();
        choices[4].disabled = Some("arrives later".into());
        let mut picker = Picker::new("Commands", "All", choices);
        picker.set_query("reveal");
        assert_eq!(picker.labels(), ["Show in file manager"]);
        assert_eq!(picker.current().unwrap().disabled.as_deref(), Some("arrives later"));
        picker.set_query("");
        picker.step(2);
        assert_eq!(picker.current().unwrap().label, "Switch layout");
        picker.step(-10);
        assert_eq!(picker.selected, 0);
    }

    fn rendered(picker: &mut Picker<usize>, width: u16, styles: &Styles) -> (Buffer, Vec<String>) {
        rendered_in(picker, width, styles, GlyphSet::Unicode)
    }

    fn rendered_in(picker: &mut Picker<usize>, width: u16, styles: &Styles, set: GlyphSet) -> (Buffer, Vec<String>) {
        let area = Rect::new(0, 0, width, 12);
        let mut buf = Buffer::empty(area);
        picker.render(area, &mut buf, None, (styles, set), Pointer::default());
        let rows = (0..area.height)
            .map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>().trim_end().to_string())
            .collect();
        (buf, rows)
    }

    #[test]
    fn matched_characters_draw_in_match() {
        let styles = Styles::new(crate::tui::style::built_in("tokyo-night").unwrap(), true);
        let mut picker = Picker::new("Commands", "All", choices());
        picker.set_query("sgr");
        let (buf, rows) = rendered(&mut picker, 60, &styles);
        let y = rows.iter().position(|row| row.contains("› Split group right")).expect("the row");
        let x = |text: &str| {
            let line = &rows[y];
            u16::try_from(crate::tui::glyphs::width(&line[..line.find(text).unwrap()])).unwrap()
        };
        let matched = styles.of(Role::Match).fg;
        assert_eq!(buf[(x("Split"), u16::try_from(y).unwrap())].fg, matched.unwrap(), "S");
        assert_ne!(Some(buf[(x("plit"), u16::try_from(y).unwrap())].fg), matched, "p");
        // Matches are found by byte, so text after a wide character marks
        // the right characters too.
        let mut picker = Picker::new("Files", "All", vec![Choice::new("é漢 notes.md", 0)]);
        picker.set_query("notes");
        let (buf, rows) = rendered(&mut picker, 60, &styles);
        let y = rows.iter().position(|row| row.contains("notes.md")).unwrap();
        let row = u16::try_from(y).unwrap();
        let line = &rows[y];
        let n = (0..60).find(|x| buf[(*x, row)].symbol() == "n").unwrap();
        assert_eq!(buf[(n, row)].fg, matched.unwrap(), "{line}");
        assert_ne!(Some(buf[(n - 1, row)].fg), matched, "{line}");
    }

    #[test]
    fn a_long_row_ends_in_an_ellipsis_and_a_long_path_keeps_its_end() {
        let styles = Styles::terminal(true);
        let mut long = Choice::new("app/crates/scry/src/tui/a-file-with-a-long-name.rs", 0);
        long.path = true;
        long.detail = "file".into();
        let mut picker =
            Picker::new("Find file", "Files", vec![long, Choice::new("Show a command whose label goes on and on", 1)]);
        let (_, rows) = rendered(&mut picker, 40, &styles);
        let all = rows.join("\n");
        let path = rows.iter().find(|row| row.contains("› …/")).expect(&all);
        assert!(path.ends_with("/tui/a-file-with-a-long-name.rs") && !path.contains("app/"), "{all}");
        assert!(rows.iter().any(|row| row.ends_with("Show a command whose label goes…")), "{all}");
        assert_eq!(picker.whole(0).as_deref(), Some("app/crates/scry/src/tui/a-file-with-a-long-name.rs  file"));
        picker.choices[1].disabled = Some("not here".into());
        assert_eq!(picker.whole(1).as_deref(), Some("Show a command whose label goes on and on: not here"));
    }

    #[test]
    fn a_detail_ending_in_a_path_keeps_the_paths_end() {
        let styles = Styles::terminal(true);
        let mut detected = Choice::new("Claude Code", 0);
        detected.detail = "detected · /var/folders/jn/h2s6tv791h76hrvb66f711gm0000gn/T/bin/claude".into();
        detected.detail_path = Some("detected · ".len());
        let mut picker = Picker::new("New agent here", "Agents", vec![detected]);
        let (_, rows) = rendered(&mut picker, 50, &styles);
        let all = rows.join("\n");
        let row = rows.iter().find(|row| row.contains("Claude Code")).expect(&all);
        assert!(row.contains("Claude Code  detected · …/") && row.ends_with("/bin/claude"), "{all}");
    }

    /// 017 Phase 18: the target and a breadcrumb scope keep their path's end.
    #[test]
    fn a_pickers_target_and_scope_keep_their_paths_end() {
        let styles = Styles::terminal(true);
        let mut picker = Picker::new(
            "New agent here",
            "alpha › atlas › docs/drafts/archive/2026/december",
            vec![Choice::new("Claude", 0)],
        );
        let area = Rect::new(0, 0, 44, 12);
        let mut buf = Buffer::empty(area);
        let crumb = "alpha › atlas › docs/drafts/archive/2026/december/meeting-notes.md";
        picker.render(area, &mut buf, Some(crumb), (&styles, GlyphSet::Unicode), Pointer::default());
        let rows: Vec<String> =
            (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect();
        let all = rows.join("\n");
        let target = rows.iter().find(|row| row.contains("Target: ")).expect(&all);
        assert!(target.contains("Target: …/") && target.trim_end().ends_with("/meeting-notes.md"), "{all}");
        let scope = rows.iter().find(|row| row.contains("Search: ")).expect(&all);
        assert!(scope.contains("…/") && scope.trim_end().ends_with("/december"), "{all}");
    }

    #[test]
    fn a_row_shows_its_label_and_key_and_the_status_line_its_description_or_reason() {
        let styles = Styles::terminal(true);
        let mut choices = choices();
        choices[0].hint = "Ctrl+K w r".into();
        choices[0].about = "Splits the focused group to the right".into();
        choices[3].disabled = Some("nothing to close".into());
        choices[3].about = "Closes the tab".into();
        let mut picker = Picker::new("Commands", "All", choices);
        let (_, rows) = rendered(&mut picker, 60, &styles);
        let all = rows.join("\n");
        assert!(all.contains("› Split group right") && all.contains("Ctrl+K w r"), "{all}");
        assert!(!all.contains("nothing to close") && !all.contains("Splits the"), "{all}");
        assert!(!all.contains("Esc close"), "the hints are the status line's: {all}");
        assert_eq!(picker.whole(0).as_deref(), Some("Splits the focused group to the right"));
        assert_eq!(picker.whole(3).as_deref(), Some("nothing to close"), "a disabled row's reason");
        assert_eq!(picker.hints(), "↑↓ choose · Enter run · Esc close");
    }

    #[test]
    fn in_ascii_a_picker_row_holds_no_ellipsis() {
        let styles = Styles::terminal(false);
        let mut picker = Picker::new(
            "Commands…",
            "All",
            vec![Choice::new("Switch layout…", 0), Choice::new("Show a command whose label goes on and on", 1)],
        );
        let (_, rows) = rendered_in(&mut picker, 40, &styles, GlyphSet::Ascii);
        let all = rows.join("\n");
        assert!(!all.contains('…') && all.contains("Switch layout...") && all.contains("label go..."), "{all}");
    }
}
