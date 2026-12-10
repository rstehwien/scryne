//! Pickers: the command palette and every chooser that shares its
//! conventions (files, panels, focus targets, layouts, groups). Typing
//! filters with fuzzy matching; strong matches outrank a recent but weak
//! one; unavailable choices stay findable with their reason. Highlighting a
//! choice never runs it.

use frizbee::{Config, Matcher};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Widget};

use super::glyphs;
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
    /// Why it cannot be chosen now.
    pub disabled: Option<String>,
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

    pub fn step(&mut self, delta: isize) {
        let last = self.shown.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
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

    /// Draws the picker centred in `area` and returns each shown row's rect
    /// with its position in the shown list. `target` names what the choice
    /// acts on.
    pub fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        target: Option<&str>,
        styles: &Styles,
    ) -> (Rect, Vec<(Rect, usize)>) {
        let width = area.width.saturating_sub(4).clamp(20, 90).min(area.width);
        let rows = u16::try_from(self.shown.len().clamp(1, 14)).unwrap_or(14);
        let header = if target.is_some() { 3 } else { 2 };
        let height = (rows + header + 3).min(area.height);
        let rect = Rect {
            x: area.x + (area.width - width) / 2,
            y: area.y + area.height.saturating_sub(height) / 3,
            width,
            height,
        };
        styles.clear(rect, buf);
        let block = Block::bordered()
            .title(format!(" {} ", self.title))
            .title(Line::from(format!(" {} ", self.scope)).right_aligned());
        let inner = block.inner(rect);
        block.render(rect, buf);
        let dim = styles.of(Role::TextMuted);
        let mut y = inner.y;
        if let Some(target) = target {
            buf.set_line(
                inner.x,
                y,
                &Line::from(vec![Span::styled("Target: ", dim), Span::raw(target.to_string())]),
                inner.width,
            );
            y += 1;
        }
        // The filter is labeled, so it never looks like the selected row's ›.
        let prompt = Line::from(vec![
            Span::styled("Search: ", dim),
            Span::styled(format!("{}▏", self.query), styles.of(Role::Input)),
        ]);
        buf.set_line(inner.x, y, &prompt, inner.width);
        y += 1;
        let list_height = usize::from(inner.bottom().saturating_sub(y).saturating_sub(1));
        if self.selected < self.top {
            self.top = self.selected;
        } else if list_height > 0 && self.selected >= self.top + list_height {
            self.top = self.selected + 1 - list_height;
        }
        let mut hits = Vec::new();
        if self.shown.is_empty() {
            buf.set_string(inner.x + 2, y, "No match", dim);
        }
        for (n, index) in self.shown.iter().enumerate().skip(self.top).take(list_height) {
            let choice = &self.choices[*index];
            let row = Rect { x: inner.x, y, width: inner.width, height: 1 };
            let style = styles.of(if choice.disabled.is_some() { Role::TextDisabled } else { Role::Text });
            let detail = match &choice.disabled {
                Some(reason) => format!("  {reason}"),
                None if choice.detail.is_empty() => String::new(),
                None => format!("  {}", choice.detail),
            };
            let caret = if n == self.selected { "›" } else { " " };
            let text = if choice.icon.is_empty() {
                format!("{caret} {}", choice.label)
            } else {
                format!("{caret} {} {}", choice.icon, choice.label)
            };
            let line = Line::from(vec![Span::styled(text, style), Span::styled(detail, dim)]);
            buf.set_line(row.x, row.y, &line, row.width);
            if !choice.hint.is_empty() {
                let hint_width = u16::try_from(glyphs::width(&choice.hint)).unwrap_or(u16::MAX);
                if hint_width + 4 < row.width {
                    buf.set_string(row.right() - hint_width, row.y, &choice.hint, dim);
                }
            }
            if n == self.selected {
                buf.set_style(row, styles.of(Role::SurfaceSelected));
            }
            hits.push((row, n));
            y += 1;
        }
        let mut hints = "↑↓ choose · Enter run · Esc close".to_string();
        if !self.note.is_empty() {
            hints = format!("{hints} · {}", self.note);
        }
        buf.set_stringn(inner.x, inner.bottom().saturating_sub(1), hints, usize::from(inner.width), dim);
        (rect, hits)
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
        picker.render(area, &mut buf, None, &Styles::terminal(false));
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
}
