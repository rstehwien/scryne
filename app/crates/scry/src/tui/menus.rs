//! The Ctrl+K progressive menu and context menus.
//!
//! Ctrl+K shows a pending indicator at once and hints after about 300 ms;
//! the delay never changes what a key does. At the pending root an arrow
//! moves focus, Tab cycles groups, Enter starts browsing the root menu, a
//! category letter opens that category (where arrows then browse), `/`
//! searches, `.` opens context actions and Ctrl+K sends one literal Ctrl+K
//! to the focused terminal. Backspace goes up one level, Escape cancels, and
//! a key that means nothing is reported without leaking anywhere.

use std::fmt::Write;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::chrome::{self, Pointer};
use super::commands::{Category, Cmd, Target};
use super::glyphs::width;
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
    /// A key that means nothing here, with the feedback to show.
    Invalid(String),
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
                _ => self.shared(key, plain),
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

/// Draws the menu above the bottom of `area`; `available` gives each
/// command's reason when it cannot run. Returns the menu's rect, its rows,
/// and the scrollbar its list shows in the right margin when it is longer
/// than the room it has.
pub fn render(
    menu: &Menu,
    area: Rect,
    buf: &mut Buffer,
    target: &str,
    available: &dyn Fn(Cmd) -> Result<(), String>,
    styles: &Styles,
    pointer: Pointer,
) -> (Rect, Vec<(Rect, Row)>, Option<Bar>) {
    let dim = styles.of(Role::TextMuted);
    let (title, lines, rows, selected, footer): (String, Vec<Line<'static>>, Vec<Row>, Option<usize>, &str) =
        match *menu {
            Menu::Pending { .. } | Menu::Root { .. } => {
                let rows = root_rows();
                let lines = rows
                    .iter()
                    .map(|row| match row {
                        Row::Category(index) => {
                            let category = Category::ALL[*index];
                            Line::from(format!(" {}  {}", category.key(), category.label()))
                        }
                        _ => Line::from(" /  Command palette"),
                    })
                    .collect();
                let (selected, footer) = match menu {
                    Menu::Root { selected } => (Some(*selected), "↑↓ choose · Enter open · / search · Esc cancel"),
                    _ => (None, "Arrows: move focus · Enter: browse commands · / search · . context · Esc cancel"),
                };
                ("Ctrl+K".to_string(), lines, rows, selected, footer)
            }
            Menu::Category { category, selected } => {
                let commands = Cmd::in_category(category);
                let lines = commands
                    .iter()
                    .map(|cmd| {
                        let meta = cmd.meta();
                        let mut spans = vec![Span::raw(format!(" {}  {}", meta.key, meta.label))];
                        if let Err(reason) = available(*cmd) {
                            spans[0].style = styles.of(Role::TextDisabled);
                            spans.push(Span::styled(format!("  {reason}"), dim));
                        }
                        Line::from(spans)
                    })
                    .collect();
                let rows = commands.into_iter().map(Row::Command).collect();
                let title = format!("Ctrl+K {} {}", category.key(), category.label());
                (
                    title,
                    lines,
                    rows,
                    Some(selected),
                    "↑↓ choose · Enter run · Backspace up · / search here · Esc cancel",
                )
            }
        };
    let header = Line::from(vec![Span::styled("Target: ", dim), Span::raw(target.to_string())]);
    let mut footers = vec![Line::styled(footer, dim)];
    if matches!(menu, Menu::Pending { .. }) {
        footers.push(Line::styled("Ctrl+K Ctrl+K: a literal Ctrl+K to the terminal", dim));
    }
    let widest = std::iter::once(&header)
        .chain(&lines)
        .chain(&footers)
        .map(|line| width(&super::summary::plain(line)))
        .max()
        .unwrap_or(10);
    let width = u16::try_from(widest + 4).unwrap_or(u16::MAX).min(area.width.saturating_sub(1));
    let wanted = 1 + lines.len() + footers.len();
    let height = u16::try_from(wanted + 2).unwrap_or(u16::MAX).min(area.height.saturating_sub(1));
    let rect = Rect { x: area.x, y: area.bottom().saturating_sub(height + 1), width, height };
    let inner = chrome::raised(buf, rect, area, (&title, ""), styles);
    // The target first and the footers last; the rows between scroll,
    // keeping the selection in view, when they do not all fit.
    let room = usize::from(inner.height);
    let view = room.saturating_sub(1 + footers.len()).max(1).min(lines.len());
    let count = lines.len();
    let top = window(selected.unwrap_or(0), view).min(count.saturating_sub(view));
    let mut shown = vec![(header, None)];
    shown.extend(
        lines.into_iter().zip(rows).enumerate().skip(top).take(view).map(|(n, (line, row))| (line, Some((n, row)))),
    );
    shown.extend(footers.into_iter().map(|line| (line, None)));
    let mut hits = Vec::new();
    for (n, (line, choice)) in shown.iter().enumerate() {
        let Ok(offset) = u16::try_from(n) else { break };
        let y = inner.y + offset;
        if y >= inner.bottom() {
            break;
        }
        let row = Rect { x: inner.x, y, width: inner.width, height: 1 };
        buf.set_line(inner.x, y, &chrome::fit_end(line, usize::from(inner.width)), inner.width);
        if let Some((index, choice)) = choice {
            mark_row(buf, row, selected == Some(*index), pointer.on(row), styles);
            hits.push((row, *choice));
        }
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
    match *menu {
        Menu::Category { category, .. } => Cmd::in_category(category).len(),
        Menu::Pending { .. } | Menu::Root { .. } => root_rows().len(),
    }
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

/// A context menu: the target it was opened on and its commands. The
/// Layout button's menu is one too, with a fixed list and its own title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextMenu {
    pub target: Target,
    /// Its title in place of the target's breadcrumb, as `Layout`.
    pub title: Option<String>,
    pub commands: Vec<Cmd>,
    pub selected: usize,
    /// Where it opened: the pointer, or the selected row.
    pub at: (u16, u16),
    /// The first command shown, when they do not all fit.
    pub top: usize,
}

impl ContextMenu {
    pub fn step(&mut self, delta: isize) {
        let last = self.commands.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }

    /// Scrolls the list, `view` rows high, to start at command `offset`;
    /// a selection scrolled out moves to the nearest command shown.
    pub fn scroll_to(&mut self, offset: usize, view: usize) {
        if self.commands.is_empty() || view == 0 {
            return;
        }
        self.top = offset.min(self.commands.len().saturating_sub(view));
        self.selected = self.selected.clamp(self.top, (self.top + view - 1).min(self.commands.len() - 1));
    }

    /// Draws the menu at its position, kept on screen; returns its rect,
    /// its rows, and the scrollbar in its right margin when the commands do
    /// not all fit.
    pub fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        breadcrumb: &str,
        available: &dyn Fn(Cmd) -> Result<(), String>,
        styles: &Styles,
        pointer: Pointer,
    ) -> (Rect, Vec<(Rect, Cmd)>, Option<Bar>) {
        let dim = styles.of(Role::TextMuted);
        let mut lines = Vec::new();
        for cmd in &self.commands {
            let meta = cmd.meta();
            match available(*cmd) {
                Ok(()) => lines.push(Line::from(format!(" {}", meta.label))),
                Err(reason) => {
                    lines.push(Line::from(vec![
                        Span::styled(format!(" {}", meta.label), styles.of(Role::TextDisabled)),
                        Span::styled(format!("  {reason}"), dim),
                    ]));
                }
            }
        }
        let widest = lines.iter().map(|line| width(&super::summary::plain(line))).max().unwrap_or(10);
        // The breadcrumb is its title.
        let widest = widest.max(width(breadcrumb) + 1);
        let width = u16::try_from(widest + 3).unwrap_or(u16::MAX).min(area.width.saturating_sub(1));
        let height = u16::try_from(lines.len() + 2).unwrap_or(u16::MAX).min(area.height.saturating_sub(1));
        let x = self.at.0.min(area.right().saturating_sub(width + 1));
        let y = self.at.1.min(area.bottom().saturating_sub(height + 1));
        let rect = Rect { x, y, width, height };
        let inner = chrome::raised(buf, rect, area, (breadcrumb, ""), styles);
        // The selection kept in view, with as little scrolling as it takes.
        let view = usize::from(inner.height).min(lines.len());
        if self.selected < self.top {
            self.top = self.selected;
        } else if view > 0 && self.selected >= self.top + view {
            self.top = self.selected + 1 - view;
        }
        self.top = self.top.min(lines.len().saturating_sub(view));
        let mut hits = Vec::new();
        for (row_index, (n, line)) in lines.iter().enumerate().skip(self.top).take(view).enumerate() {
            let Ok(offset) = u16::try_from(row_index) else { break };
            let y = inner.y + offset;
            buf.set_line(inner.x, y, &chrome::fit_end(line, usize::from(inner.width)), inner.width);
            let row = Rect { x: inner.x, y, width: inner.width, height: 1 };
            mark_row(buf, row, n == self.selected, pointer.on(row), styles);
            hits.push((row, self.commands[n]));
        }
        let list = Rect { x: inner.right(), width: rect.right().saturating_sub(inner.right()).min(1), ..inner };
        (rect, hits, Bar::vertical(list, Extent::new(lines.len(), view, self.top)))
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
        assert!(matches!(menu.key(key(KeyCode::Char('z'))), Outcome::Invalid(_)));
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
            &Styles::terminal(false),
            Pointer::default(),
        );
        assert_eq!(rows[0].1, Row::Palette);
        let line: String = (0..area.width).map(|x| buf[(x, rows[0].0.y)].symbol()).collect();
        assert!(line.contains("/  Command palette"), "{line}");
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
        let (_, rows, _) = render(&menu, area, &mut buf, "nothing", &unavailable, &styles, Pointer::default());
        let (second, _) = rows[1];
        let pointer = Pointer { at: Some((second.x + 2, second.y)), pressed: None };
        let mut buf = Buffer::empty(area);
        render(&menu, area, &mut buf, "nothing", &unavailable, &styles, pointer);
        let hover = styles.of(Role::SurfaceHover).bg.unwrap();
        assert_eq!(buf[(second.x + 2, second.y)].bg, hover);
        assert!((second.left()..second.right()).all(|x| buf[(x, second.y)].fg != hover), "no text hidden");
        let (first, _) = rows[0];
        assert!(buf[(first.x + 2, first.y)].modifier.contains(ratatui::style::Modifier::REVERSED), "selected");
    }
}
