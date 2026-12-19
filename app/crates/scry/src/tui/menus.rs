//! The Ctrl+K progressive menu and context menus.
//!
//! Ctrl+K shows a pending indicator at once and hints after about 300 ms;
//! the delay never changes what a key does. At the pending root an arrow
//! moves focus, Tab cycles groups, Enter starts browsing the root menu, a
//! category letter opens that category (where arrows then browse), `/`
//! searches, `.` opens context actions and Ctrl+K sends one literal Ctrl+K
//! to the focused terminal. Backspace goes up one level, Escape cancels, and
//! a key that means nothing is reported without leaking anywhere; at the
//! pending root it also closes the menu. Rows show their label and key
//! only; the status line carries what a row does, why it cannot run, and
//! the menu's key hints.

use std::fmt::Write;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::chrome::{self, Pointer};
use super::commands::{Category, Cmd, Kind, Target};
use super::glyphs::{GlyphSet, width};
use super::scrollbar::{Bar, Extent};
use super::style::{Role, Styles};

/// How long after Ctrl+K the hints appear.
pub const HINT_DELAY: Duration = Duration::from_millis(300);

/// Where focus moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// The progressive menu's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// Ctrl+K pressed; nothing chosen yet.
    Pending {
        since: Instant,
    },
    /// Browsing the root's rows ([`root_rows`]), entered explicitly.
    Root {
        selected: usize,
    },
    Category {
        category: Category,
        selected: usize,
    },
}

/// What a key in the menu asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Close,
    Run(Cmd),
    Focus(Direction),
    /// Next group, or previous.
    Cycle(bool),
    /// The palette, within a category or across all.
    Search(Option<Category>),
    Context,
    /// Ctrl+K Ctrl+K.
    PassThrough,
    /// A key that means nothing here, with the feedback to show; the menu
    /// stays open.
    Invalid(String),
    /// A key that means nothing at the pending root: the menu closes with
    /// the feedback shown, so the next Ctrl+K starts afresh.
    Cancelled(String),
}

/// A key's name for feedback.
pub fn key_name(key: &KeyEvent) -> String {
    let mut name = String::new();
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        name.push_str("Ctrl+");
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        name.push_str("Alt+");
    }
    match key.code {
        KeyCode::Char(c) => name.push(c),
        code => {
            let _ = write!(name, "{code}");
        }
    }
    name
}

impl Menu {
    pub fn hints_due(&self, now: Instant) -> bool {
        match self {
            Self::Pending { since } => now.saturating_duration_since(*since) >= HINT_DELAY,
            _ => true,
        }
    }

    /// When the hints are due, while they are not shown yet.
    pub fn wake_at(&self) -> Option<Instant> {
        match self {
            Self::Pending { since } => Some(*since + HINT_DELAY),
            _ => None,
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        let plain = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        if key.code == KeyCode::Esc {
            return Outcome::Close;
        }
        match *self {
            Self::Pending { .. } => match key.code {
                KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => Outcome::PassThrough,
                KeyCode::Left => Outcome::Focus(Direction::Left),
                KeyCode::Right => Outcome::Focus(Direction::Right),
                KeyCode::Up => Outcome::Focus(Direction::Up),
                KeyCode::Down => Outcome::Focus(Direction::Down),
                KeyCode::Tab => Outcome::Cycle(true),
                KeyCode::BackTab => Outcome::Cycle(false),
                KeyCode::Enter => {
                    *self = Self::Root { selected: 0 };
                    Outcome::Stay
                }
                KeyCode::Backspace => Outcome::Close,
                _ => match self.shared(key, plain) {
                    Outcome::Invalid(feedback) => Outcome::Cancelled(feedback),
                    outcome => outcome,
                },
            },
            Self::Root { selected } => match key.code {
                KeyCode::Up => {
                    *self = Self::Root { selected: selected.saturating_sub(1) };
                    Outcome::Stay
                }
                KeyCode::Down => {
                    *self = Self::Root { selected: (selected + 1).min(root_rows().len() - 1) };
                    Outcome::Stay
                }
                KeyCode::Enter | KeyCode::Right => match root_rows().get(selected) {
                    Some(Row::Category(index)) => {
                        *self = Self::Category { category: Category::ALL[*index], selected: 0 };
                        Outcome::Stay
                    }
                    _ => Outcome::Search(None),
                },
                KeyCode::Backspace | KeyCode::Left => Outcome::Close,
                _ => self.shared(key, plain),
            },
            Self::Category { category, selected } => {
                let commands = Cmd::in_category(category);
                match key.code {
                    KeyCode::Up => {
                        *self = Self::Category { category, selected: selected.saturating_sub(1) };
                        Outcome::Stay
                    }
                    KeyCode::Down => {
                        *self = Self::Category { category, selected: (selected + 1).min(commands.len() - 1) };
                        Outcome::Stay
                    }
                    KeyCode::Enter => Outcome::Run(commands[selected]),
                    KeyCode::Backspace | KeyCode::Left => {
                        let index =
                            root_rows().iter().position(|row| *row == Row::Category(category.index())).unwrap_or(0);
                        *self = Self::Root { selected: index };
                        Outcome::Stay
                    }
                    KeyCode::Char('/') if plain => Outcome::Search(Some(category)),
                    KeyCode::Char(c) if plain => match commands.iter().find(|cmd| cmd.meta().key == c) {
                        Some(cmd) => Outcome::Run(*cmd),
                        None => Outcome::Invalid(format!("{} has no command {c}", category.label())),
                    },
                    _ => Outcome::Invalid(format!("{} is not a command here", key_name(&key))),
                }
            }
        }
    }

    /// Keys the pending root and root browsing share.
    fn shared(&mut self, key: KeyEvent, plain: bool) -> Outcome {
        match key.code {
            KeyCode::Char('/') if plain => Outcome::Search(None),
            KeyCode::Char('.') if plain => Outcome::Context,
            KeyCode::Char(c) if plain => match Category::by_key(c) {
                Some(category) => {
                    *self = Self::Category { category, selected: 0 };
                    Outcome::Stay
                }
                None => Outcome::Invalid(format!("Ctrl+K {c} is not a command")),
            },
            _ => Outcome::Invalid(format!("Ctrl+K {} is not a command", key_name(&key))),
        }
    }
}

/// A row of a drawn menu that a click chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The root's Command palette row.
    Palette,
    Category(usize),
    Command(Cmd),
}

impl Menu {
    /// Scrolls the menu's list, `view` rows high, to start at row
    /// `offset`. The list keeps its selection in view with as little
    /// scrolling as it can, so the selection moves to the last row shown,
    /// or stays when the list is back at its first row. Pending starts
    /// browsing the root.
    pub fn scroll_to(&mut self, offset: usize, view: usize) {
        let count = rows_len_of(self);
        if let Self::Pending { .. } = self {
            *self = Self::Root { selected: 0 };
        }
        if let Self::Root { selected } | Self::Category { selected, .. } = self {
            *selected = kept_in_view(*selected, offset, view, count);
        }
    }
}

/// The first row a list `view` rows high shows to keep row `selected` in
/// view with as little scrolling as it can.
fn window(selected: usize, view: usize) -> usize {
    selected.saturating_sub(view.saturating_sub(1))
}

/// The selection that makes [`window`] start at `offset`: the last row
/// shown, or `selected` itself while the list starts at its first row.
fn kept_in_view(selected: usize, offset: usize, view: usize, count: usize) -> usize {
    if count == 0 || view == 0 {
        return selected;
    }
    let offset = offset.min(count.saturating_sub(view));
    if offset == 0 { selected.min(view - 1) } else { offset + view - 1 }.min(count - 1)
}

/// The root's rows: Command palette, then each category.
pub fn root_rows() -> Vec<Row> {
    std::iter::once(Row::Palette).chain((0..Category::ALL.len()).map(Row::Category)).collect()
}

/// A row of a menu or the palette: its label, its key, and whether it
/// cannot run now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowText {
    pub label: String,
    pub key: String,
    pub disabled: bool,
}

impl RowText {
    /// The cells it needs whole: a space, its label, two spaces, its key
    /// and a space.
    pub fn width(&self, set: GlyphSet) -> usize {
        width(&chrome::spelled(&self.label, set)) + width(&self.key) + 4
    }

    /// Whether its label is cut in `room` cells, ending in `…`: the status
    /// line then names it whole.
    pub fn cut(&self, room: usize, set: GlyphSet) -> bool {
        width(&chrome::spelled(&self.label, set)) + 2 > room
    }

    /// The row in `room` cells: the label after a space in `text`, its key
    /// at the right one cell short of the end in `text.muted`, both in
    /// `text.disabled` when it cannot run. Too narrow for both, the key
    /// goes, then the label ends in `…`.
    pub fn line(&self, room: usize, styles: &Styles, set: GlyphSet) -> Line<'static> {
        let (text, key) = if self.disabled {
            (styles.of(Role::TextDisabled), styles.of(Role::TextDisabled))
        } else {
            (styles.of(Role::Text), styles.of(Role::TextMuted))
        };
        let label = chrome::spelled(&self.label, set);
        if self.width(set) <= room {
            let pad = room - self.width(set) + 2;
            return Line::from(vec![
                Span::styled(format!(" {label}"), text),
                Span::raw(" ".repeat(pad)),
                Span::styled(self.key.clone(), key),
                Span::raw(" "),
            ]);
        }
        chrome::fit_end(&Line::from(Span::styled(format!(" {label}"), text)), room.saturating_sub(1), set)
    }
}

/// The text of a Ctrl+K menu's row: a category or the palette with its
/// key, or a command with its letter in its category.
pub fn row_text(row: Row, available: &dyn Fn(Cmd) -> Result<(), String>) -> RowText {
    match row {
        Row::Palette => RowText { label: "Command palette".into(), key: "/".into(), disabled: false },
        Row::Category(index) => {
            let category = Category::ALL[index];
            RowText { label: category.label().into(), key: category.key().to_string(), disabled: false }
        }
        Row::Command(cmd) => {
            let meta = cmd.meta();
            RowText { label: meta.label.into(), key: meta.key.to_string(), disabled: available(cmd).is_err() }
        }
    }
}

/// The text of a context menu's row: the command with its keys.
pub fn context_row_text(cmd: Cmd, available: &dyn Fn(Cmd) -> Result<(), String>) -> RowText {
    RowText { label: cmd.meta().label.into(), key: cmd.keys(), disabled: available(cmd).is_err() }
}

/// The key hints a menu shows in the status line while it is open.
pub fn hints(menu: &Menu) -> &'static str {
    match menu {
        Menu::Pending { .. } => {
            "Arrows: move focus · Enter: browse commands · / search · . context · Ctrl+K Ctrl+K: a literal Ctrl+K to the terminal · Esc cancel"
        }
        Menu::Root { .. } => "↑↓ choose · Enter open · / search · Esc cancel",
        Menu::Category { .. } => "↑↓ choose · Enter run · Backspace up · / search here · Esc cancel",
    }
}

/// The key hints a context menu shows in the status line.
pub const CONTEXT_HINTS: &str = "↑↓ choose · Enter run · Esc close";

/// The rows a menu lists.
pub fn rows_of(menu: &Menu) -> Vec<Row> {
    match *menu {
        Menu::Category { category, .. } => Cmd::in_category(category).into_iter().map(Row::Command).collect(),
        Menu::Pending { .. } | Menu::Root { .. } => root_rows(),
    }
}

/// Draws the menu above the bottom of `area`: its target, then its rows,
/// each its label and its key; `available` says which commands cannot run
/// now. It is as wide as its longest row, title or target. Returns the
/// menu's rect, its rows, and the scrollbar its list shows in the right
/// margin when it is longer than the room it has.
pub fn render(
    menu: &Menu,
    area: Rect,
    buf: &mut Buffer,
    target: &str,
    available: &dyn Fn(Cmd) -> Result<(), String>,
    (styles, set): (&Styles, GlyphSet),
    pointer: Pointer,
) -> (Rect, Vec<(Rect, Row)>, Option<Bar>) {
    let dim = styles.of(Role::TextMuted);
    let rows = rows_of(menu);
    let texts: Vec<RowText> = rows.iter().map(|row| row_text(*row, available)).collect();
    let (title, selected) = match *menu {
        Menu::Pending { .. } => ("Ctrl+K".to_string(), None),
        Menu::Root { selected } => ("Ctrl+K".to_string(), Some(selected)),
        Menu::Category { category, selected } => {
            (format!("Ctrl+K {} {}", category.key(), category.label()), Some(selected))
        }
    };
    let header = Line::from(vec![Span::styled("Target: ", dim), Span::raw(target.to_string())]);
    let widest = texts
        .iter()
        .map(|text| text.width(set))
        .chain([width(&super::summary::plain(&header)), width(&title) + 1])
        .max()
        .unwrap_or(10);
    let width = u16::try_from(widest + 2).unwrap_or(u16::MAX).min(area.width.saturating_sub(1));
    let wanted = 1 + texts.len();
    let height = u16::try_from(wanted + 2).unwrap_or(u16::MAX).min(area.height.saturating_sub(1));
    let rect = Rect { x: area.x, y: area.bottom().saturating_sub(height + 1), width, height };
    let inner = chrome::raised(buf, rect, area, (&title, ""), styles, set);
    // The target first; the rows after it scroll, keeping the selection in
    // view, when they do not all fit.
    let room = usize::from(inner.height);
    let count = texts.len();
    let view = room.saturating_sub(1).max(1).min(count);
    let top = window(selected.unwrap_or(0), view).min(count.saturating_sub(view));
    let mut hits = Vec::new();
    if inner.height > 0 {
        // The target's breadcrumb keeps its end, as a path does.
        let parts = [(Span::styled("Target: ", dim), false), (Span::raw(target), true)];
        buf.set_line(inner.x, inner.y, &chrome::fit_parts(&parts, usize::from(inner.width), set), inner.width);
    }
    for (n, (text, row)) in texts.iter().zip(&rows).enumerate().skip(top).take(view) {
        let Ok(offset) = u16::try_from(n - top + 1) else { break };
        let y = inner.y + offset;
        if y >= inner.bottom() {
            break;
        }
        let rect = Rect { x: inner.x, y, width: inner.width, height: 1 };
        buf.set_line(inner.x, y, &text.line(usize::from(inner.width), styles, set), inner.width);
        mark_row(buf, rect, selected == Some(n), pointer.on(rect), styles);
        hits.push((rect, *row));
    }
    let list = Rect {
        x: inner.right(),
        y: inner.y.saturating_add(1),
        width: rect.right().saturating_sub(inner.right()).min(1),
        height: u16::try_from(view).unwrap_or(0).min(inner.height.saturating_sub(1)),
    };
    (rect, hits, Bar::vertical(list, Extent::new(count, view, top)))
}

/// How many rows a menu lists.
fn rows_len_of(menu: &Menu) -> usize {
    rows_of(menu).len()
}

/// A menu row's state: `surface.selected` when selected, else
/// `surface.hover` under the pointer. Text the hover colour would hide
/// (`terminal` draws disabled text and hover both bright black) turns
/// to `text`.
pub fn mark_row(buf: &mut Buffer, row: Rect, selected: bool, hovered: bool, styles: &Styles) {
    if selected {
        buf.set_style(row, styles.of(Role::SurfaceSelected));
    } else if hovered {
        let hover = styles.of(Role::SurfaceHover);
        buf.set_style(row, hover);
        let row = row.intersection(buf.area);
        for y in row.top()..row.bottom() {
            for x in row.left()..row.right() {
                let cell = &mut buf[(x, y)];
                if hover.bg.is_some() && Some(cell.fg) == hover.bg {
                    cell.set_style(styles.on(Role::SurfaceHover, Role::Text));
                }
            }
        }
    }
}

/// A row of a context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Command(Cmd),
    /// A line between groups of entries, in `text.muted`; never selected.
    Separator,
    /// More…: the palette, over every command on the target.
    More,
}

impl Entry {
    fn selectable(self) -> bool {
        self != Self::Separator
    }
}

/// More…'s label.
pub const MORE: &str = "More…";

/// A context menu: the target it was opened on and its entries, groups of
/// commands between separator lines, then More… with the target's
/// commands. The Layout button's menu is one too, with a fixed list, its
/// own title and no More….
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextMenu {
    pub target: Target,
    /// Its title in place of the target's breadcrumb, as `Layout`.
    pub title: Option<String>,
    /// What it was opened on, for More…; none for the Layout menu.
    pub kind: Option<Kind>,
    pub entries: Vec<Entry>,
    /// The selected entry, never a separator.
    pub selected: usize,
    /// Where it opened: the pointer, or the selected row.
    pub at: (u16, u16),
    /// The first entry shown, when they do not all fit.
    pub top: usize,
}

impl ContextMenu {
    /// A menu of `groups` with separator lines between them, then More…
    /// when it has a `kind`; its first entry selected, until set to
    /// [`Self::first_available`].
    pub fn new(
        target: Target,
        title: Option<String>,
        kind: Option<Kind>,
        groups: Vec<Vec<Cmd>>,
        at: (u16, u16),
    ) -> Self {
        let mut entries = Vec::new();
        for group in groups {
            if !entries.is_empty() {
                entries.push(Entry::Separator);
            }
            entries.extend(group.into_iter().map(Entry::Command));
        }
        if kind.is_some() {
            if !entries.is_empty() {
                entries.push(Entry::Separator);
            }
            entries.push(Entry::More);
        }
        Self { target, title, kind, entries, selected: 0, at, top: 0 }
    }

    /// The first command that can run, else the first entry: where the
    /// selection starts.
    pub fn first_available(&self, available: &dyn Fn(Cmd) -> Result<(), String>) -> usize {
        self.entries
            .iter()
            .position(|entry| matches!(entry, Entry::Command(cmd) if available(*cmd).is_ok()))
            .or_else(|| self.entries.iter().position(|entry| entry.selectable()))
            .unwrap_or(0)
    }

    /// Its commands, in order, without separators or More….
    pub fn commands(&self) -> Vec<Cmd> {
        self.entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Command(cmd) => Some(*cmd),
                _ => None,
            })
            .collect()
    }

    /// The selected entry.
    pub fn current(&self) -> Option<Entry> {
        self.entries.get(self.selected).copied().filter(|entry| entry.selectable())
    }

    /// Moves the selection by `delta` entries, over separators.
    pub fn step(&mut self, delta: isize) {
        let mut at = self.selected;
        for _ in 0..delta.unsigned_abs() {
            let next = if delta < 0 {
                (0..at).rev().find(|n| self.entries[*n].selectable())
            } else {
                (at + 1..self.entries.len()).find(|n| self.entries[*n].selectable())
            };
            match next {
                Some(next) => at = next,
                None => break,
            }
        }
        self.selected = at;
    }

    /// Scrolls the list, `view` rows high, to start at entry `offset`; a
    /// selection scrolled out moves to the nearest entry shown.
    pub fn scroll_to(&mut self, offset: usize, view: usize) {
        if self.entries.is_empty() || view == 0 {
            return;
        }
        self.top = offset.min(self.entries.len().saturating_sub(view));
        let last = (self.top + view - 1).min(self.entries.len() - 1);
        let clamped = self.selected.clamp(self.top, last);
        let shown = |n: &usize| self.entries[*n].selectable();
        self.selected = if self.entries[clamped].selectable() {
            clamped
        } else if clamped == last {
            (self.top..clamped).rev().find(shown).unwrap_or(clamped)
        } else {
            (clamped..=last).find(shown).unwrap_or(clamped)
        };
    }

    /// Draws the menu at its position, kept on screen, as wide as its
    /// longest row or title: each command its label and its keys, a
    /// separator a line in `text.muted`, More… last. Returns its rect, its
    /// rows, and the scrollbar in its right margin when the entries do not
    /// all fit.
    pub fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        breadcrumb: &str,
        available: &dyn Fn(Cmd) -> Result<(), String>,
        (styles, set): (&Styles, GlyphSet),
        pointer: Pointer,
    ) -> (Rect, Vec<(Rect, Entry)>, Option<Bar>) {
        let texts: Vec<Option<RowText>> = self
            .entries
            .iter()
            .map(|entry| match entry {
                Entry::Command(cmd) => Some(context_row_text(*cmd, available)),
                Entry::More => Some(RowText { label: MORE.into(), key: String::new(), disabled: false }),
                Entry::Separator => None,
            })
            .collect();
        // The breadcrumb is its title.
        let widest = texts.iter().flatten().map(|text| text.width(set)).chain([width(breadcrumb) + 1]).max();
        let width = u16::try_from(widest.unwrap_or(10) + 2).unwrap_or(u16::MAX).min(area.width.saturating_sub(1));
        let height = u16::try_from(texts.len() + 2).unwrap_or(u16::MAX).min(area.height.saturating_sub(1));
        let x = self.at.0.min(area.right().saturating_sub(width + 1));
        let y = self.at.1.min(area.bottom().saturating_sub(height + 1));
        let rect = Rect { x, y, width, height };
        // A breadcrumb title keeps its end, as a path does.
        let title = chrome::fit_row(breadcrumb, usize::from(width.saturating_sub(2)), set);
        let inner = chrome::raised(buf, rect, area, (&title, ""), styles, set);
        // The selection kept in view, with as little scrolling as it takes.
        let view = usize::from(inner.height).min(texts.len());
        if self.selected < self.top {
            self.top = self.selected;
        } else if view > 0 && self.selected >= self.top + view {
            self.top = self.selected + 1 - view;
        }
        self.top = self.top.min(texts.len().saturating_sub(view));
        let rule = chrome::line([chrome::Arm::None, chrome::Arm::None, chrome::Arm::Light, chrome::Arm::Light], set);
        let mut hits = Vec::new();
        for (row_index, (n, text)) in texts.iter().enumerate().skip(self.top).take(view).enumerate() {
            let Ok(offset) = u16::try_from(row_index) else { break };
            let y = inner.y + offset;
            let row = Rect { x: inner.x, y, width: inner.width, height: 1 };
            let Some(text) = text else {
                let line = rule.to_string().repeat(usize::from(inner.width));
                buf.set_string(inner.x, y, line, styles.of(Role::TextMuted));
                continue;
            };
            buf.set_line(inner.x, y, &text.line(usize::from(inner.width), styles, set), inner.width);
            mark_row(buf, row, n == self.selected, pointer.on(row), styles);
            hits.push((row, self.entries[n]));
        }
        let list = Rect { x: inner.right(), width: rect.right().saturating_sub(inner.right()).min(1), ..inner };
        (rect, hits, Bar::vertical(list, Extent::new(texts.len(), view, self.top)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn pending() -> Menu {
        Menu::Pending { since: Instant::now() }
    }

    #[test]
    fn root_arrows_move_focus_and_enter_browses_whatever_the_delay() {
        let mut menu = pending();
        assert_eq!(menu.key(key(KeyCode::Left)), Outcome::Focus(Direction::Left));
        let mut late = Menu::Pending { since: Instant::now().checked_sub(Duration::from_secs(5)).unwrap() };
        assert!(late.hints_due(Instant::now()));
        assert_eq!(late.key(key(KeyCode::Down)), Outcome::Focus(Direction::Down), "the popup never changes a key");
        assert_eq!(menu.key(key(KeyCode::Tab)), Outcome::Cycle(true));
        assert_eq!(menu.key(key(KeyCode::BackTab)), Outcome::Cycle(false));
        assert_eq!(menu.key(key(KeyCode::Enter)), Outcome::Stay);
        assert_eq!(menu, Menu::Root { selected: 0 });
        assert_eq!(menu.key(key(KeyCode::Down)), Outcome::Stay, "browsing: arrows choose");
        assert_eq!(menu.key(key(KeyCode::Down)), Outcome::Stay);
        assert_eq!(menu.key(key(KeyCode::Enter)), Outcome::Stay);
        assert_eq!(menu, Menu::Category { category: Category::Edit, selected: 0 });
    }

    #[test]
    fn a_category_letter_then_a_command_letter_runs_it() {
        let mut menu = pending();
        assert_eq!(menu.key(key(KeyCode::Char('w'))), Outcome::Stay);
        assert_eq!(menu.key(key(KeyCode::Down)), Outcome::Stay, "arrows browse an entered category");
        assert_eq!(menu, Menu::Category { category: Category::Views, selected: 1 });
        assert_eq!(menu.key(key(KeyCode::Char('r'))), Outcome::Run(Cmd::SplitRight));
        let mut menu = pending();
        menu.key(key(KeyCode::Char('w')));
        assert_eq!(menu.key(key(KeyCode::Enter)), Outcome::Run(Cmd::SwitchLayout));
    }

    #[test]
    fn backspace_goes_up_slash_searches_and_nonsense_stays_in_the_menu() {
        let mut menu = pending();
        menu.key(key(KeyCode::Char('w')));
        assert_eq!(menu.key(key(KeyCode::Char('/'))), Outcome::Search(Some(Category::Views)));
        assert_eq!(menu.key(key(KeyCode::Char('9'))), Outcome::Invalid("Views and layout has no command 9".into()));
        assert_eq!(menu, Menu::Category { category: Category::Views, selected: 0 }, "still in the menu");
        menu.key(key(KeyCode::Backspace));
        assert_eq!(menu, Menu::Root { selected: 7 }, "Views, after Command palette and six categories");
        let mut menu = pending();
        assert_eq!(menu.key(key(KeyCode::Char('/'))), Outcome::Search(None));
        assert_eq!(menu.key(key(KeyCode::Char('.'))), Outcome::Context);
        assert_eq!(
            menu.key(key(KeyCode::Char('z'))),
            Outcome::Cancelled("Ctrl+K z is not a command".into()),
            "pending, nonsense closes the menu"
        );
        let mut menu = Menu::Root { selected: 0 };
        assert!(matches!(menu.key(key(KeyCode::Char('z'))), Outcome::Invalid(_)), "browsing, it stays");
        assert_eq!(menu.key(key(KeyCode::Esc)), Outcome::Close);
    }

    #[test]
    fn the_root_offers_the_command_palette_first() {
        assert_eq!(root_rows()[0], Row::Palette);
        let mut menu = pending();
        menu.key(key(KeyCode::Enter));
        assert_eq!(menu.key(key(KeyCode::Enter)), Outcome::Search(None));
        let area = Rect::new(0, 0, 80, 20);
        let mut buf = Buffer::empty(area);
        let (_, rows, _) = render(
            &Menu::Root { selected: 0 },
            area,
            &mut buf,
            "nothing",
            &|_| Ok(()),
            (&Styles::terminal(false), GlyphSet::Unicode),
            Pointer::default(),
        );
        assert_eq!(rows[0].1, Row::Palette);
        let line: String = (0..area.width).map(|x| buf[(x, rows[0].0.y)].symbol()).collect();
        assert!(line.trim_start().starts_with("Command palette ") && line.trim_end().ends_with(" /"), "{line}");
    }

    #[test]
    fn ctrl_k_twice_passes_one_ctrl_k_through() {
        let mut menu = pending();
        assert_eq!(menu.key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL)), Outcome::PassThrough);
    }

    #[test]
    fn a_hovered_row_keeps_its_text_readable_and_the_selected_row_its_mark() {
        let styles = Styles::terminal(true);
        let area = Rect::new(0, 0, 80, 30);
        let mut buf = Buffer::empty(area);
        let menu = Menu::Category { category: Category::Files, selected: 0 };
        let unavailable = |_| Err("not here".to_string());
        let look = (&styles, GlyphSet::Unicode);
        let (_, rows, _) = render(&menu, area, &mut buf, "nothing", &unavailable, look, Pointer::default());
        let (second, _) = rows[1];
        let pointer = Pointer { at: Some((second.x + 2, second.y)), pressed: None };
        let mut buf = Buffer::empty(area);
        render(&menu, area, &mut buf, "nothing", &unavailable, look, pointer);
        let hover = styles.of(Role::SurfaceHover).bg.unwrap();
        assert_eq!(buf[(second.x + 2, second.y)].bg, hover);
        assert!((second.left()..second.right()).all(|x| buf[(x, second.y)].fg != hover), "no text hidden");
        let (first, _) = rows[0];
        assert!(buf[(first.x + 2, first.y)].modifier.contains(ratatui::style::Modifier::REVERSED), "selected");
    }

    fn drawn(buf: &Buffer, rect: Rect) -> Vec<String> {
        (rect.top()..rect.bottom())
            .map(|y| (rect.left()..rect.right()).map(|x| buf[(x, y)].symbol()).collect())
            .collect()
    }

    #[test]
    fn a_row_is_its_label_and_key_and_a_menu_is_as_wide_as_its_longest_row() {
        let styles = Styles::terminal(true);
        let area = Rect::new(0, 0, 120, 40);
        let mut buf = Buffer::empty(area);
        let menu = Menu::Category { category: Category::Views, selected: 0 };
        let reason = "a reason long enough to have widened the menu before it moved to the status line";
        let available = |cmd| if cmd == Cmd::Join { Err(reason.to_string()) } else { Ok(()) };
        let (rect, rows, _) =
            render(&menu, area, &mut buf, "atlas", &available, (&styles, GlyphSet::Unicode), Pointer::default());
        let all = drawn(&buf, rect).join("\n");
        assert!(!all.contains(reason) && !all.contains("Esc cancel"), "no reason or hints in the menu: {all}");
        let widest = Cmd::in_category(Category::Views)
            .into_iter()
            .map(|cmd| row_text(Row::Command(cmd), &available).width(GlyphSet::Unicode))
            .max()
            .unwrap();
        assert_eq!(usize::from(rect.width), widest + 2, "the longest row and the margins");
        let (join, _) = rows.iter().find(|(_, row)| *row == Row::Command(Cmd::Join)).unwrap();
        let line: String = (join.left()..join.right()).map(|x| buf[(x, join.y)].symbol()).collect();
        assert!(line.starts_with(" Join ") && line.ends_with(" j "), "{line:?}");
        assert_eq!(buf[(join.x + 1, join.y)].fg, styles.of(Role::TextDisabled).fg.unwrap(), "disabled label");
        let (split, _) = rows.iter().find(|(_, row)| *row == Row::Command(Cmd::SplitRight)).unwrap();
        assert_eq!(buf[(split.right() - 2, split.y)].symbol(), "r");
        assert_eq!(buf[(split.right() - 2, split.y)].fg, styles.of(Role::TextMuted).fg.unwrap(), "the key muted");
        // The root lists each category with its key.
        let mut buf = Buffer::empty(area);
        let (rect, _, _) = render(
            &Menu::Root { selected: 0 },
            area,
            &mut buf,
            "atlas",
            &available,
            (&styles, GlyphSet::Unicode),
            Pointer::default(),
        );
        let all = drawn(&buf, rect).join("\n");
        assert!(all.contains(" Files ") && all.contains(" f ") && all.contains(" Help "), "{all}");
    }

    #[test]
    fn a_narrow_row_drops_its_key_then_cuts_its_label() {
        let text = RowText { label: "Switch layout…".into(), key: "l".into(), disabled: false };
        let styles = Styles::terminal(false);
        assert_eq!(text.width(GlyphSet::Unicode), 19);
        let plain = |room, set| crate::tui::summary::plain(&text.line(room, &styles, set));
        assert_eq!(plain(19, GlyphSet::Unicode), " Switch layout…  l ");
        assert_eq!(plain(17, GlyphSet::Unicode), " Switch layout…", "the key goes first");
        assert!(!text.cut(16, GlyphSet::Unicode));
        assert_eq!(plain(12, GlyphSet::Unicode), " Switch la…");
        assert!(text.cut(12, GlyphSet::Unicode));
        assert_eq!(plain(30, GlyphSet::Ascii), format!(" Switch layout...{}l ", " ".repeat(11)));
    }

    #[test]
    fn in_ascii_no_menu_row_or_context_row_holds_an_ellipsis() {
        let styles = Styles::terminal(false);
        let area = Rect::new(0, 0, 60, 40);
        for category in Category::ALL {
            let mut buf = Buffer::empty(area);
            let menu = Menu::Category { category, selected: 0 };
            let (rect, _, _) =
                render(&menu, area, &mut buf, "a…", &|_| Ok(()), (&styles, GlyphSet::Ascii), Pointer::default());
            let all = drawn(&buf, rect).join("\n");
            assert!(!all.contains('…'), "{all}");
        }
        let mut context = ContextMenu::new(
            Target { item: crate::tui::commands::Item::None, tab: None, group: None },
            Some("Layout…".into()),
            None,
            vec![crate::tui::commands::LAYOUT.to_vec()],
            (0, 0),
        );
        let narrow = Rect::new(0, 0, 14, 12);
        let mut buf = Buffer::empty(narrow);
        let (rect, _, _) =
            context.render(narrow, &mut buf, "Layout…", &|_| Ok(()), (&styles, GlyphSet::Ascii), Pointer::default());
        let all = drawn(&buf, rect).join("\n");
        assert!(!all.contains('…') && all.contains("..."), "cut rows end in ...: {all}");
    }

    /// 017 Phase 18: the Ctrl+K menu's target and a context menu's
    /// breadcrumb title keep their path's end.
    #[test]
    fn a_menus_target_and_a_context_menus_title_keep_their_paths_end() {
        let styles = Styles::terminal(true);
        let crumb = "alpha › atlas › docs/drafts/archive/2026/december/meeting-notes.md";
        let area = Rect::new(0, 0, 30, 30);
        let mut buf = Buffer::empty(area);
        let menu = Menu::Root { selected: 0 };
        let (rect, _, _) =
            render(&menu, area, &mut buf, crumb, &|_| Ok(()), (&styles, GlyphSet::Unicode), Pointer::default());
        let rows = drawn(&buf, rect);
        assert!(rows.iter().any(|row| row.contains("Target: …/") && row.contains("/meeting-notes.md")), "{rows:#?}");
        let target = Target { item: crate::tui::commands::Item::None, tab: None, group: None };
        let mut context = ContextMenu::new(target, None, Some(Kind::Tab), vec![vec![Cmd::CloseView]], (0, 0));
        let mut buf = Buffer::empty(area);
        let (rect, _, _) =
            context.render(area, &mut buf, crumb, &|_| Ok(()), (&styles, GlyphSet::Unicode), Pointer::default());
        let rows = drawn(&buf, rect);
        assert!(rows[0].contains(" …/") && rows[0].trim_end().ends_with("/meeting-notes.md"), "{rows:#?}");
    }

    /// Spec 019 Values: a context menu's groups are divided by separator
    /// lines in `text.muted`, which no selection or click lands on, and
    /// More… comes last.
    #[test]
    fn a_context_menu_divides_its_groups_by_muted_lines_and_ends_in_more() {
        let styles = Styles::terminal(true);
        let area = Rect::new(0, 0, 60, 20);
        let groups = vec![vec![Cmd::CloseView, Cmd::CloseOthers], vec![Cmd::SplitRight]];
        let target = Target { item: crate::tui::commands::Item::None, tab: None, group: None };
        let refused = |cmd| if cmd == Cmd::CloseView { Err("no".to_string()) } else { Ok(()) };
        let mut menu = ContextMenu::new(target, None, Some(Kind::Tab), groups, (0, 0));
        assert_eq!(menu.selected, 0);
        menu.selected = menu.first_available(&refused);
        assert_eq!(
            menu.entries,
            [
                Entry::Command(Cmd::CloseView),
                Entry::Command(Cmd::CloseOthers),
                Entry::Separator,
                Entry::Command(Cmd::SplitRight),
                Entry::Separator,
                Entry::More
            ]
        );
        assert_eq!(menu.selected, 1, "the first command that can run");
        menu.step(1);
        assert_eq!(menu.current(), Some(Entry::Command(Cmd::SplitRight)), "over the separator");
        menu.step(5);
        assert_eq!(menu.current(), Some(Entry::More));
        menu.step(-1);
        assert_eq!(menu.selected, 3);
        for set in [GlyphSet::Unicode, GlyphSet::Ascii] {
            let mut buf = Buffer::empty(area);
            let (rect, hits, _) = menu.render(area, &mut buf, "Tab", &refused, (&styles, set), Pointer::default());
            assert_eq!(hits.len(), 4, "no hit on a separator: {hits:?}");
            assert_eq!(hits.last().map(|(_, entry)| *entry), Some(Entry::More));
            let rows = drawn(&buf, rect);
            let rule = if set == GlyphSet::Ascii { '-' } else { '─' };
            let line = &rows[3];
            assert!(line.chars().skip(1).take(usize::from(rect.width) - 3).all(|c| c == rule), "{rows:#?}");
            let (y, x) = (rect.y + 3, rect.x + 2);
            assert_eq!(buf[(x, y)].fg, styles.of(Role::TextMuted).fg.unwrap(), "a muted line");
            let more = if set == GlyphSet::Ascii { " More... " } else { " More… " };
            assert!(rows[6].contains(more), "{rows:#?}");
        }
    }
}
