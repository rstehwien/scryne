//! Drawing the model: groups as laid out by the active layout, their tabs,
//! the Projects navigator, the attention panel, terminal views from the
//! daemon's screen rows and placeholder document views, the status line
//! with the input destination, overlays and menus. Every clickable cell is
//! recorded as a [`Hit`] for the mouse.
//!
//! Groups have no boxes: each has a strip row (a title row for the
//! navigator and Attention alone, a tab strip otherwise) and one-cell
//! dividers between them, the focused group's edges heavy (see
//! [`chrome`]). Its selected tab is in `tab.active`, other groups' in
//! `tab.active.unfocused`; the active project is underlined in Projects;
//! overlays name their target separately, so focus and command target never
//! look alike. Every cell takes its style from a [`Role`].

use std::fmt::Write;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use scryne_protocol::types::Id;

use super::about;
use super::app::{App, Drag, Drop, Hit, Overlay, Scrolls};
use super::attention;
use super::chrome::{self, Title};
use super::commands::{Category, Cmd, Needs};
use super::glyphs::{Glyph, GlyphSet, icon_sample, sample, width};
use super::icons;
use super::menus;
use super::model::field;
use super::navigator;
use super::panels::{Resource, Tab};
use super::probe::Keyboard;
use super::scrollbar::{self, Bar, Extent};
use super::style::{Role, Styles};
use super::terminal::{self, Attach};

/// Below this the TUI shows only that the terminal is too small.
pub const MIN_WIDTH: u16 = 20;
pub const MIN_HEIGHT: u16 = 6;

/// The status line's keycaps: key, label and what a click does.
const KEYCAPS: [(&str, &str, Hit); 2] = [("Ctrl+K", "Commands", Hit::Commands), ("Ctrl+P", "Palette", Hit::Palette)];

fn cells(text: &str) -> u16 {
    u16::try_from(width(text)).unwrap_or(u16::MAX)
}

/// What a tab shows: its lead (a space, or its icon between spaces), its
/// name, then its close button or modified mark (and whether it is that
/// mark) and a space.
struct TabFace {
    lead: String,
    name: String,
    close: Option<(String, bool)>,
}

impl TabFace {
    fn text(&self) -> String {
        match &self.close {
            Some((glyph, _)) => format!("{}{} {glyph} ", self.lead, self.name),
            None => format!("{}{} ", self.lead, self.name),
        }
    }

    fn width(&self) -> u16 {
        cells(&self.text())
    }
}

impl App {
    /// Draws everything into the frame.
    pub fn render(&mut self, frame: &mut Frame) {
        let area = frame.area();
        self.draw(area, frame.buffer_mut());
        if let Some(position) = self.cursor() {
            frame.set_cursor_position(position);
        }
    }

    /// Draws into a buffer: the groups, the status line, overlays and menus.
    pub fn draw(&mut self, area: Rect, buf: &mut Buffer) {
        self.clear_hits();
        self.set_cursor(None);
        self.list_scratches();
        // Every cell starts on the theme's surface.
        buf.set_style(area, self.styles().of(Role::Surface));
        if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
            let text =
                format!("Terminal too small: {}×{}; Scry needs {MIN_WIDTH}×{MIN_HEIGHT}", area.width, area.height);
            Paragraph::new(text).wrap(Wrap { trim: true }).render(area, buf);
            return;
        }
        let [main, status] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);
        self.arrange_in(main);
        for (group, rect) in self.arranged().groups.clone() {
            self.draw_group(&group, rect, buf);
        }
        let dividers = self.arranged().dividers.clone();
        let focused = self.arranged().rect(self.focus());
        chrome::draw_dividers(buf, &dividers, focused, self.glyphs().set(), &self.styles().clone());
        for divider in dividers {
            // Hovered or held, a divider lights up whole.
            if self.hovering(divider.rect) || self.dragging().is_some_and(|drag| drag.holds(&divider)) {
                buf.set_style(divider.rect, self.styles().of(Role::DividerHover));
            }
            self.record([(divider.rect, Hit::Divider(divider))]);
        }
        if let Some(drop) = self.dropping()
            && let Some(zone) = self.drop_zone(drop)
        {
            match drop {
                Drop::Insert { .. } => chrome::insert_mark(buf, (zone.x, zone.y), self.glyphs().set(), self.styles()),
                _ => chrome::drop_zone(buf, zone, self.glyphs().set(), self.styles()),
            }
        }
        if let Some(Overlay::Resize { .. }) = self.overlay() {
            for row in [true, false] {
                if let Some(divider) = self.edge(row) {
                    buf.set_style(divider.rect, self.styles().of(Role::DividerHover));
                }
            }
        }
        // Menus, the palette and dialogs dim what is behind them.
        let menu_shown = self.menu().is_some_and(|menu| menu.hints_due(self.now()));
        let dialog =
            self.overlay().is_some_and(|overlay| !matches!(overlay, Overlay::Resize { .. } | Overlay::Comment(_)));
        if menu_shown || dialog {
            self.styles().dim_behind(main, buf);
        }
        self.draw_overlay(main, buf);
        if let Some(menu) = self.menu()
            && menu_shown
        {
            let target = self.capture();
            let crumb = self.breadcrumb(&target);
            let available = |cmd| self.check(cmd, &target);
            let look = (self.styles(), self.glyphs().set());
            let (rect, rows, bar) = menus::render(menu, main, buf, &crumb, &available, look, self.overlay_pointer());
            self.record([(rect, Hit::Overlay)]);
            self.record(rows.into_iter().map(|(row, choice)| (row, Hit::Menu(choice))));
            if let Some(bar) = bar {
                self.draw_bar(buf, bar, Scrolls::Menu, (true, Role::SurfaceRaised));
            }
        }
        // Last, so that it names what the pointer is on, overlays included.
        self.draw_status(status, buf);
        self.settle_hover();
    }

    /// Where a dragged tab would land, drawn as its drop zone: the target
    /// group's content for a move, its right or bottom half for a split,
    /// and for an insert the one cell before the tab it would go before,
    /// or after the strip's last tab.
    pub fn drop_zone(&self, drop: &Drop) -> Option<Rect> {
        let (Drop::Move(group) | Drop::Split { group, .. } | Drop::Insert { group, .. }) = drop;
        let rect = self.arranged().rect(group)?;
        let content = chrome::content(rect);
        Some(match drop {
            Drop::Insert { before, .. } => {
                let shown = self.strip_tabs(group, rect.y);
                let x = match before.and_then(|before| shown.iter().find(|(_, tab)| *tab == before)) {
                    Some((tab, _)) => tab.x.saturating_sub(1),
                    None => shown.last().map_or(rect.x, |(tab, _)| tab.right()),
                };
                Rect { x: x.clamp(rect.x, rect.right().saturating_sub(1)), y: rect.y, width: 1, height: 1 }
            }
            Drop::Move(_) => content,
            Drop::Split { right: true, .. } => {
                let half = content.width / 2;
                Rect { x: content.x + half, width: content.width - half, ..content }
            }
            Drop::Split { right: false, .. } => {
                let half = content.height / 2;
                Rect { y: content.y + half, height: content.height - half, ..content }
            }
        })
    }

    /// A view's short label, as its tab shows it: a file's name; an agent's
    /// or shell's name and the last folder it runs in, never a whole path.
    pub fn view_label(&self, resource: &Resource) -> String {
        match resource {
            Resource::Projects => "Projects".into(),
            Resource::Attention => "Attention".into(),
            Resource::Session { workspace, session } => Id::new(session)
                .ok()
                .and_then(|id| {
                    let space = self.workspace(workspace)?;
                    let row = space.row("session", &id)?;
                    let name = space.session_name(row);
                    Some(match space.session_folder(row) {
                        Some(folder) => format!("{name} · {folder}"),
                        None => name,
                    })
                })
                .unwrap_or_else(|| session.clone()),
            Resource::File { path, .. } => path.rsplit(['/', '\\']).next().unwrap_or(path).to_string(),
            Resource::Results { .. } => "Find in files".into(),
        }
    }

    /// A tab's label where it is named in text: its strip name, a
    /// Temporary tab's starting with `~` (its strip draws it italic).
    pub fn tab_label(&self, tab: &Tab) -> String {
        let name = self.tab_name(tab);
        if tab.temporary { format!("~{name}") } else { name }
    }

    /// A tab's name in its strip: its view's label, marked when it is
    /// shown across projects.
    fn tab_name(&self, tab: &Tab) -> String {
        let mut label = self.view_label(&tab.view);
        if tab.across {
            label.push_str(" ·all");
        }
        label
    }

    /// The icon drawn before a tab's label: a file's type icon (the
    /// generic file icon outside `nerd`), or an agent's or shell's mark;
    /// none for Projects and Attention.
    pub fn tab_icon(&self, tab: &Tab) -> Option<&str> {
        match &tab.view {
            Resource::File { path, .. } => Some(icons::file(self.glyphs(), path)),
            Resource::Session { workspace, session } => {
                let space = self.workspace(workspace)?;
                let row = space.row("session", &Id::new(session).ok()?)?;
                Some(self.glyphs().get(if space.is_agent(row) { Glyph::Agent } else { Glyph::Shell }))
            }
            Resource::Results { .. } => Some(self.glyphs().get(Glyph::Search)),
            Resource::Projects | Resource::Attention => None,
        }
    }

    /// Whether a tab's view has changes not saved, so it shows the
    /// modified mark in place of its close button.
    fn tab_modified(&self, tab: &Tab) -> bool {
        match &tab.view {
            Resource::File { workspace, path } => self.modified(&(workspace.clone(), path.clone())),
            _ => false,
        }
    }

    /// Whether a view shows a workspace that is not connected.
    fn stale(&self, view: &Resource) -> bool {
        match view {
            Resource::Session { workspace, .. }
            | Resource::File { workspace, .. }
            | Resource::Results { workspace, .. } => self.workspace(workspace).is_some_and(|space| !space.live()),
            Resource::Projects | Resource::Attention => false,
        }
    }

    /// Draws a group: its strip row, a title row for the navigator or
    /// Attention alone and a tab strip otherwise, then its selected view on
    /// `surface.navigation` (navigator, Attention) or `surface`.
    fn draw_group(&mut self, group: &str, rect: Rect, buf: &mut Buffer) {
        let focused = group == self.focus();
        let filter = self.filter();
        let tabs: Vec<Tab> = self.panels().shown(group, &filter).cloned().collect();
        let selected = self.panels().selected(group, &filter);
        let styles = self.styles().clone();
        self.record([(rect, Hit::Content { group: group.to_string() })]);
        let strip = Rect { height: rect.height.min(1), ..rect };
        let inner = chrome::content(rect);
        let current = selected.and_then(|id| tabs.iter().find(|tab| tab.id == id));
        let navigation = matches!(current.map(|tab| &tab.view), Some(Resource::Projects | Resource::Attention));
        buf.set_style(inner, styles.of(if navigation { Role::SurfaceNavigation } else { Role::Surface }));
        match current {
            Some(tab) if navigation && tabs.len() == 1 => {
                let projects = tab.view == Resource::Projects;
                let (name, right) = if projects {
                    ("Projects", self.focus_toggle())
                } else {
                    ("Attention", attention::items(self.workspaces()).len().to_string())
                };
                let title = Title { name, focused, stale: None };
                let named = chrome::title_row(buf, strip, &title, &right, &styles);
                self.record([(named, Hit::Tab { group: group.to_string(), tab: tab.id })]);
                // The toggle, where the title row drew it.
                let width = cells(&right);
                if projects && named.right() + 2 + width <= strip.right() {
                    let toggle = Rect { x: strip.right() - width - 1, width, ..strip };
                    self.record([(toggle, Hit::FocusMode { group: group.to_string() })]);
                    if self.hovering(toggle) {
                        menus::mark_row(buf, toggle, false, true, &styles);
                    }
                }
            }
            _ => self.draw_strip(group, strip, &tabs, selected, focused, buf),
        }
        match current {
            None => self.draw_empty(group, inner, buf),
            Some(tab) => match tab.view {
                Resource::Projects => {
                    // Rows keep the last column for the bar whether or not
                    // it shows, so what they align right stays put; the
                    // caret takes the first.
                    let rows_area = scrollbar::beside(inner).0;
                    self.set_nav_width(usize::from(rows_area.width.saturating_sub(1)));
                    let entries = self.nav().entries(self.workspaces(), self.look(), self.nav_width());
                    let height = usize::from(inner.height);
                    let hover = self.hover_point().filter(|&(x, y)| inner.contains((x, y).into())).map(|(_, y)| y);
                    let set = self.glyphs().set();
                    let rows = self.nav_mut().render(&entries, rows_area, buf, (&styles, set), hover);
                    let plus = u16::try_from(navigator::plus_column(self.nav_width()))
                        .map_or(rows_area.right(), |column| rows_area.x + 1 + column);
                    for (y, key) in rows {
                        let row = Rect { x: inner.x, y, width: rows_area.width, height: 1 };
                        let has_plus = key.plus().is_some();
                        self.record([(row, Hit::NavRow { group: group.to_string(), key: key.clone() })]);
                        if has_plus && plus < rows_area.right() {
                            let cell = Rect { x: plus, y, width: 1, height: 1 };
                            self.record([(cell, Hit::NavPlus { group: group.to_string(), key })]);
                        } else if matches!(key, navigator::Key::Filter(..)) {
                            // The filter bar's segments and name field, past the caret's column.
                            for (part, start, end) in navigator::filter_parts() {
                                let x = usize::from(rows_area.x) + 1 + start;
                                let end = (usize::from(rows_area.x) + 1)
                                    .saturating_add(end)
                                    .min(usize::from(rows_area.right()));
                                let (Ok(x), Ok(width)) = (u16::try_from(x), u16::try_from(end.saturating_sub(x)))
                                else {
                                    continue;
                                };
                                if width > 0 {
                                    let hit = Hit::NavFilter { group: group.to_string(), key: key.clone(), part };
                                    self.record([(Rect { x, y, width, height: 1 }, hit)]);
                                }
                            }
                        }
                    }
                    if let Some(bar) = Bar::vertical(inner, self.nav().extent(&entries, height)) {
                        self.draw_bar(buf, bar, Scrolls::Navigator, (focused, Role::SurfaceNavigation));
                    }
                }
                Resource::Attention => {
                    let items = attention::items(self.workspaces());
                    let hover = self.hover_point().filter(|&(x, y)| inner.contains((x, y).into())).map(|(_, y)| y);
                    let height = usize::from(inner.height);
                    let rows_area = if items.len() > height { scrollbar::beside(inner).0 } else { inner };
                    // The caret takes the first column.
                    let width = usize::from(rows_area.width.saturating_sub(1));
                    let lines: Vec<Line<'static>> = items
                        .iter()
                        .map(|item| attention::line(self.workspaces(), item, self.glyphs(), &styles, width))
                        .collect();
                    let rows = self.panel_mut().render(&lines, &items, rows_area, buf, &styles, hover);
                    for (y, index) in rows {
                        let row = Rect { x: inner.x, y, width: rows_area.width, height: 1 };
                        self.record([(row, Hit::AttentionRow { group: group.to_string(), index })]);
                    }
                    let extent = Extent::new(lines.len(), height, self.panel().top());
                    if let Some(bar) = Bar::vertical(inner, extent) {
                        self.draw_bar(buf, bar, Scrolls::Attention, (focused, Role::SurfaceNavigation));
                    }
                }
                _ => {
                    let tab = tab.clone();
                    self.draw_view(group, &tab, inner, focused, buf);
                }
            },
        }
    }

    /// A tab strip on `surface.strip`: after a one-cell margin, the tabs
    /// with one cell between them, each its icon, name and close button;
    /// the group's name right-aligned, marked when the selected view is
    /// stale. Tabs that do not fit scroll between `‹` and `›` caps, which
    /// take the margin and the last cell, and the name gives way. A
    /// maximized group's strip ends in its restore mark, before the last
    /// cell.
    fn draw_strip(
        &mut self,
        group: &str,
        strip: Rect,
        tabs: &[Tab],
        selected: Option<u64>,
        focused: bool,
        buf: &mut Buffer,
    ) {
        let styles = self.styles().clone();
        buf.set_style(strip, styles.of(Role::SurfaceStrip));
        let mut strip = strip;
        if self.maximized() == Some(group) && strip.width >= 6 {
            let mark = Rect { x: strip.right() - 2, width: 1, ..strip };
            let style = if self.hovering(mark) {
                styles.of(Role::SurfaceHover).patch(styles.of(Role::TextAccent))
            } else {
                styles.of(Role::TextAccent)
            };
            buf.set_string(mark.x, mark.y, self.glyphs().get(Glyph::Restore), style);
            self.record([(mark, Hit::Restore { group: group.to_string() })]);
            strip.width -= 2;
        }
        let faces: Vec<TabFace> = tabs.iter().map(|tab| self.tab_face(tab)).collect();
        let widths: Vec<u16> = faces.iter().map(TabFace::width).collect();
        let index = selected.and_then(|id| tabs.iter().position(|tab| tab.id == id));
        let fitted = self.strips_mut().fit(group, &widths, index.zip(selected), strip.width);
        let end = if fitted.overflow { strip.right().saturating_sub(1) } else { strip.right() };
        let mut x = strip.x.saturating_add(1);
        for (tab, face) in tabs.iter().zip(&faces).skip(fitted.first).take(fitted.shown) {
            if x >= end {
                break;
            }
            let rect = Rect { x, y: strip.y, width: face.width().min(end - x), height: 1 };
            self.draw_tab(group, tab, face, rect, (Some(tab.id) == selected, focused), buf);
            x = x.saturating_add(rect.width + 1);
        }
        if fitted.overflow {
            let more = [fitted.first > 0, fitted.first + fitted.shown < tabs.len()];
            for (forward, at, cap) in [(false, strip.x, "‹"), (true, end, "›")] {
                if strip.width < 3 {
                    break;
                }
                let rect = Rect { x: at, y: strip.y, width: 1, height: 1 };
                let style = match (more[usize::from(forward)], self.hovering(rect)) {
                    (false, _) => styles.of(Role::TextDisabled),
                    (true, false) => styles.of(Role::Button),
                    (true, true) => styles.of(Role::ButtonHover),
                };
                let cap = if self.glyphs().set() == GlyphSet::Ascii { if forward { ">" } else { "<" } } else { cap };
                buf.set_string(at, strip.y, cap, style);
                self.record([(rect, Hit::Overflow { group: group.to_string(), forward })]);
            }
            return;
        }
        let label = self.live().label(group);
        let current = selected.and_then(|id| tabs.iter().find(|tab| tab.id == id));
        let mark = self.glyphs().get(Glyph::Stale).to_string();
        let stale = current.is_some_and(|tab| self.stale(&tab.view));
        let title = Title { name: &label, focused, stale: stale.then_some(mark.as_str()) };
        chrome::strip_title(buf, strip, x.saturating_sub(strip.x), &title, &styles);
    }

    /// What a tab shows: ` icon name close `.
    fn tab_face(&self, tab: &Tab) -> TabFace {
        let lead = match self.tab_icon(tab) {
            Some(icon) => format!(" {icon} "),
            None => " ".into(),
        };
        let close = (!tab.view.is_fixed()).then(|| {
            let glyph = if self.tab_modified(tab) { Glyph::Modified } else { Glyph::Close };
            (self.glyphs().get(glyph).to_string(), glyph == Glyph::Modified)
        });
        TabFace { lead, name: self.tab_name(tab), close }
    }

    /// Draws one tab in `rect`: active in the focused group (`tab.active`)
    /// or another (`tab.active.unfocused`), else inactive, lit under the
    /// pointer; italic while Temporary and for a scratch; washed in
    /// `dropzone` while dragged.
    /// Its close button shows a pill under the pointer and swaps it while
    /// pressed; a modified tab's `●` stands in for it until hovered.
    fn draw_tab(&mut self, group: &str, tab: &Tab, face: &TabFace, rect: Rect, state: (bool, bool), buf: &mut Buffer) {
        let styles = self.styles().clone();
        let (active, focused) = state;
        let mut style = styles.of(match (active, focused) {
            (true, true) => Role::TabActive,
            (true, false) => Role::TabActiveUnfocused,
            _ => Role::TabInactive,
        });
        if !active && self.hovering(rect) {
            style = style.patch(styles.of(Role::TabHover));
        }
        if tab.temporary || super::scratch::is_scratch_view(&tab.view) {
            style = style.add_modifier(Modifier::ITALIC);
        }
        if matches!(self.dragging(), Some(Drag::Tab { tab: held, moved: true, .. }) if *held == tab.id) {
            style = style.patch(styles.of(Role::Dropzone));
        }
        let text = face.text();
        buf.set_stringn(rect.x, rect.y, &text, usize::from(rect.width), style);
        self.record([(rect, Hit::Tab { group: group.to_string(), tab: tab.id })]);
        let Some((glyph, modified)) = &face.close else { return };
        let x = rect.x + cells(&face.lead) + cells(&face.name) + 1;
        let button = Rect { x, y: rect.y, width: cells(glyph).max(1), height: 1 };
        if button.right() > rect.right() {
            return;
        }
        let pressed = matches!(self.dragging(), Some(Drag::Close { tab: held }) if *held == tab.id)
            && self.pointer().is_some_and(|(x, y)| button.contains((x, y).into()));
        let close = self.glyphs().get(Glyph::Close).to_string();
        let (shown, style) = if pressed {
            (close.as_str(), style.patch(styles.pressed(Role::TabCloseHover)))
        } else if self.hovering(button) {
            (close.as_str(), style.patch(styles.of(Role::TabCloseHover)))
        } else if *modified {
            (glyph.as_str(), style.patch(styles.of(Role::TabModified)))
        } else {
            (glyph.as_str(), style)
        };
        buf.set_stringn(x, rect.y, shown, usize::from(button.width), style);
        self.record([(button, Hit::TabClose { group: group.to_string(), tab: tab.id })]);
    }

    fn draw_empty(&self, group: &str, inner: Rect, buf: &mut Buffer) {
        let label = self.live().label(group);
        let dim = self.styles().of(Role::TextMuted);
        let roles: Vec<&str> = self.live().roles_of(group).iter().map(|role| role.plural()).collect();
        let mut lines = vec![Line::styled(format!("{label} is empty."), dim)];
        if !roles.is_empty() {
            lines.push(Line::styled(format!("New {} open here.", roles.join(", ")), dim));
        }
        lines.push(Line::styled("Drag a tab here, or Ctrl+K w m moves the focused one.", dim));
        Paragraph::new(lines).wrap(Wrap { trim: true }).render(inner, buf);
    }

    /// Draws a tab's view. Its own hit goes first, so the controls and
    /// rows it records inside win the pointer.
    fn draw_view(&mut self, group: &str, tab: &Tab, inner: Rect, focused: bool, buf: &mut Buffer) {
        let keys_here = focused && self.overlay().is_none() && self.menu().is_none();
        let view = &tab.view;
        self.record([(inner, Hit::View { group: group.to_string(), tab: tab.id })]);
        let mut inner = inner;
        if let Resource::Session { .. } = view {
            // A session's footer is its view's bottom row, under its screen.
            let screen = Rect { height: inner.height.saturating_sub(1), ..inner };
            let footer = Rect { y: screen.bottom(), height: inner.height.min(1), ..inner };
            let styles = self.styles().clone();
            match self.terminal_status(view, screen) {
                Some(status) if footer.height > 0 => chrome::footer(buf, footer, &status, &styles),
                _ => buf.set_style(footer, styles.of(Role::SurfaceStrip)),
            }
            inner = screen;
        }
        let term = match view {
            Resource::Session { workspace, session } => {
                self.terms().get(&(workspace.clone(), session.clone())).filter(|term| term.replica.is_some())
            }
            _ => None,
        };
        if let Some(term) = term {
            // Its history view, or a screen larger than the view, shows a
            // bar over the view's last column or row.
            let clip = terminal::clip(term, inner);
            let cursor = terminal::draw(term, clip.view, buf, self.styles());
            terminal::draw_marks(term, clip.view, buf, self.styles(), keys_here);
            let under = |bar: Option<Bar>, (x, y): (u16, u16)| bar.is_some_and(|bar| bar.track.contains((x, y).into()));
            // The history view's cursor stands in for the program's.
            let cursor = cursor.filter(|_| !term.history);
            if keys_here {
                self.set_cursor(cursor.filter(|at| !under(clip.vertical, *at) && !under(clip.horizontal, *at)));
            }
            for bar in [clip.vertical, clip.horizontal].into_iter().flatten() {
                self.draw_bar(buf, bar, Scrolls::Terminal(tab.id), (focused, Role::Surface));
            }
        } else if let Resource::File { workspace, path } = view {
            self.draw_document(&(workspace.clone(), path.clone()), tab.id, inner, buf);
        } else if let Resource::Results { workspace, project } = view {
            self.draw_results((group, tab.id), (workspace, project), inner, focused, buf);
        } else if self.view_gone(view) {
            self.draw_gone((group, tab.id), view, inner, buf);
        } else {
            Paragraph::new(self.view_lines(view, tab)).wrap(Wrap { trim: false }).render(inner, buf);
        }
    }

    /// Whether a view is of a session with nothing to attach to.
    fn view_gone(&self, view: &Resource) -> bool {
        let Resource::Session { workspace, session } = view else { return false };
        let row = Id::new(session).ok().and_then(|id| self.workspace(workspace)?.row("session", &id));
        row.is_some_and(super::sessions::gone)
    }

    /// A terminal view's status: attachment, control, size, history.
    fn terminal_status(&self, view: &Resource, body: Rect) -> Option<String> {
        let Resource::Session { workspace, session } = view else { return None };
        let term = self.terms().get(&(workspace.clone(), session.clone()))?;
        let space = self.workspace(workspace)?;
        let row = Id::new(session).ok().and_then(|id| space.row("session", &id));
        if let Some(row) = row.filter(|row| super::sessions::gone(row)) {
            return Some(format!("{} · Enter resumes it", field(row, "state").unwrap_or("exited")));
        }
        let connection = space.daemon.as_ref().map(|daemon| &daemon.connection_id);
        let control = terminal::control(row, connection);
        let size = scryne_protocol::types::Size::new(u32::from(body.width.max(1)), u32::from(body.height.max(1)))?;
        Some(terminal::status(term, &control, size))
    }

    /// A placeholder view: what it shows and where, while a terminal has no
    /// screen yet and until documents arrive.
    fn view_lines(&self, view: &Resource, tab: &Tab) -> Vec<Line<'static>> {
        let (dim, bold) = (self.styles().of(Role::TextMuted), self.styles().of(Role::Title));
        let mut lines = Vec::new();
        match view {
            Resource::Session { workspace, session } => {
                let space = self.workspace(workspace);
                let row = Id::new(session).ok().and_then(|id| space.and_then(|space| space.row("session", &id)));
                if let (Some(space), Some(row)) = (space, row) {
                    let glyph = if space.is_agent(row) { Glyph::Agent } else { Glyph::Shell };
                    let title = format!("{} {}", self.glyphs().get(glyph), self.view_label(view));
                    lines.push(Line::styled(title, bold));
                    let project =
                        space.project_of(&row.id).map_or_else(|| "no project".into(), |id| space.project_name(&id));
                    let mut state = format!("{workspace} › {project} · {}", field(row, "state").unwrap_or("unknown"));
                    if !space.live() {
                        let _ = write!(state, " · {} stale", self.glyphs().get(Glyph::Stale));
                    }
                    lines.push(Line::from(state));
                    lines.push(Line::from(""));
                    let attach =
                        self.terms().get(&(workspace.clone(), session.clone())).map(|term| term.attach.clone());
                    let note = match attach {
                        _ if !space.live() => "Its screen appears once the workspace is connected.".to_string(),
                        Some(Attach::Failed(reason)) => format!("The daemon would not attach: {reason}"),
                        _ => "Attaching…".to_string(),
                    };
                    lines.push(Line::styled(note, dim));
                } else {
                    lines.push(Line::styled(session.clone(), bold));
                    lines.push(Line::styled(
                        format!("Not among {workspace}'s agents and shells now: it ended or was removed, or the workspace has not synchronized yet. Nothing is relaunched."),
                        dim,
                    ));
                }
                lines.push(Line::styled("Closing this view leaves it running.", dim));
            }
            Resource::File { workspace, path } => {
                lines.push(Line::styled(format!("{} {path}", icons::file(self.glyphs(), path)), bold));
                lines.push(Line::from(workspace.clone()));
                lines.push(Line::from(""));
                lines.push(Line::styled("Opening…", dim));
            }
            Resource::Projects | Resource::Attention | Resource::Results { .. } => {}
        }
        let mut routing = format!("Routed as {} · in {}", tab.role.name(), self.live().label(&tab.group));
        if tab.across {
            routing.push_str(" · shown across projects");
        }
        lines.push(Line::styled(routing, dim));
        lines
    }

    /// Where typed keys go now, and the breadcrumb of what an open picker
    /// or context menu acts on: a path, which keeps its end.
    fn destination(&self) -> (String, Option<String>) {
        if self.menu().is_some() {
            return ("Ctrl+K menu".into(), None);
        }
        if let Some(overlay) = self.overlay() {
            return match overlay {
                Overlay::Picker(picker, target) => {
                    (format!("{} · target ", picker.title), Some(self.breadcrumb(target)))
                }
                Overlay::Context(menu) => (
                    format!("{} · target ", menu.title.as_deref().unwrap_or("Context actions")),
                    Some(self.breadcrumb(&menu.target)),
                ),
                other => (other.name().into(), None),
            };
        }
        (self.focused_destination(), None)
    }

    /// Where typed keys go with no list or dialog open.
    fn focused_destination(&self) -> String {
        match self.focused_resource() {
            Some(Resource::Projects) => "Projects navigator".into(),
            Some(Resource::Attention) => "Attention".into(),
            Some(Resource::Session { workspace, session }) => {
                let target = self.capture();
                let kind = self.selected_tab(self.focus()).map_or("shell", |tab| match tab.role {
                    super::layout::Role::Agent => "agent",
                    _ => "shell",
                });
                let project = match &target.item {
                    super::commands::Item::Session { project: Some(project), .. } => self
                        .workspace(workspace)
                        .map_or_else(|| project.as_str().to_string(), |space| space.project_name(project)),
                    _ => "no project".into(),
                };
                let label =
                    self.view_label(&Resource::Session { workspace: workspace.clone(), session: session.clone() });
                let to = if self.keys_to_terminal().is_some() { "" } else { " (not running here: keys go to Scry)" };
                format!("{kind} {label} · {project} · {workspace}{to}")
            }
            Some(resource @ Resource::File { workspace, path }) => {
                let presentation = self.presentation_of(resource);
                let doc = self.documents().get(&(workspace.clone(), path.clone()));
                let editable = doc.is_some_and(|doc| doc.editable().is_ok());
                let finding = doc.and_then(|doc| doc.find.as_ref()).is_some_and(|find| find.active);
                // Source, Preview and Diff each move a cursor through their
                // text; an image's Preview only scrolls.
                let pictured = presentation == super::document::Presentation::Preview
                    && matches!(
                        super::document::format_of(path),
                        super::document::Format::Image { .. }
                            | super::document::Format::Pdf
                            | super::document::Format::Video
                            | super::document::Format::Audio
                    );
                // A data file's formatted Preview is read only and folds; a
                // table's is read only.
                let preview = presentation == super::document::Presentation::Preview;
                let formatted = preview && super::document::format_of(path).folds();
                let table = preview && super::document::format_of(path) == super::document::Format::Table;
                let keys = if finding {
                    "find bar: Enter next · Shift+Enter previous · Tab next field · Esc closes"
                } else if pictured {
                    "↑↓ PgUp PgDn scroll"
                } else if formatted {
                    "↑↓ move the cursor · Enter or a click on a marker folds · Ctrl+C copies"
                } else if !editable || table {
                    "↑↓ move the cursor · Shift selects · Ctrl+C copies"
                } else if super::editing::shows_source(presentation, path) {
                    "type to edit · Ctrl+S saves · Ctrl+Z undoes"
                } else if presentation == super::document::Presentation::Preview {
                    "↑↓ move the cursor · Space checkbox · Enter comment or reply · Ctrl+Z undoes"
                } else {
                    "↑↓ move the cursor · Shift selects · Ctrl+C copies"
                };
                let item = super::commands::Item::File { workspace: workspace.clone(), path: path.clone() };
                // A scratch is in its project, having no folder.
                let project = match super::document::scratch_of(path) {
                    Some((project, _)) => {
                        Id::new(project).map_or_else(|_| project.to_string(), |id| self.project_label(workspace, &id))
                    }
                    None => self
                        .place(&item)
                        .and_then(|place| place.project)
                        .and_then(|project| Some(self.workspace(workspace)?.project_name(&project)))
                        .unwrap_or_else(|| "no project".into()),
                };
                format!(
                    "document {} · {project} · {workspace} ({keys})",
                    path.rsplit(['/', '\\']).next().unwrap_or(path)
                )
            }
            Some(Resource::Results { workspace, project }) => {
                let label = Id::new(project).map_or_else(|_| project.clone(), |id| self.project_label(workspace, &id));
                format!("Find in files · {label} · {workspace} (↑↓ select · Enter opens · Esc cancels a search)")
            }
            None => format!("{} (empty)", self.live().label(self.focus())),
        }
    }

    /// The Projects title row's Focus mode toggle: `◉` on, `○` off.
    fn focus_toggle(&self) -> String {
        let on = self.nav().focus_mode;
        let mark = match (self.glyphs().set(), on) {
            (GlyphSet::Ascii, true) => "[x]",
            (GlyphSet::Ascii, false) => "[ ]",
            (_, true) => "◉",
            (_, false) => "○",
        };
        format!("Focus mode {mark}")
    }

    /// The full path of what commands would act on: a document's, the
    /// navigator's selected file or folder, or where a session runs.
    fn selection_path(&self) -> Option<String> {
        if self.overlay().is_some() || self.menu().is_some() {
            return None;
        }
        self.item_path(&self.capture().item)
    }

    /// The status line's left part: modes, a hovered control's name and
    /// notices, then where input goes (`Input → target · project ·
    /// workspace`) and the selection's path, or the hovered row's whole
    /// name in its place, or an open menu's or picker's selected row's.
    /// The path or name comes apart from the rest, to be fitted to the
    /// room left. Read once the status line's own hits are recorded.
    fn status_text(&self) -> (Vec<(Span<'static>, bool)>, Option<String>, Option<String>) {
        let styles = self.styles();
        let (plain, muted) = (styles.of(Role::Text), styles.of(Role::TextMuted));
        if let Some(drop) = self.dropping() {
            let text = match drop {
                Drop::Move(group) => format!("Drop: move to {}", self.live().label(group)),
                Drop::Insert { group, before } => {
                    let group = self.live().label(group);
                    match before.and_then(|before| self.panels().tab(before)) {
                        Some(tab) => format!("Drop: insert in {group} before {}", self.tab_label(tab)),
                        None => format!("Drop: insert at the end of {group}"),
                    }
                }
                Drop::Split { group, right } => {
                    format!("Drop: split {} {}", self.live().label(group), if *right { "right" } else { "down" })
                }
            };
            return (vec![(Span::styled(format!(" {text}"), plain), false)], None, None);
        }
        match self.dragging() {
            Some(Drag::Tab { moved: true, .. }) => {
                return (
                    vec![(
                        Span::styled(
                            " Drag onto a group to move the tab there, onto its tabs to place it among them; its right or bottom edge splits it",
                            plain,
                        ),
                        false,
                    )],
                    None,
                    None,
                );
            }
            Some(Drag::Divider(_)) => {
                return (vec![(Span::styled(" Resizing: release to keep the new sizes", plain), false)], None, None);
            }
            Some(Drag::Thumb { .. }) => {
                return (
                    vec![(Span::styled(" Scrolling: drag along the bar, release to stop", plain), false)],
                    None,
                    None,
                );
            }
            _ => {}
        }
        let mut lead = Vec::new();
        // The control or row under the pointer is named, as a tooltip would:
        // a control's action first, a row's name where the path goes.
        let hovered = self.hover_hit();
        let (row_name, control_name) = match hovered.as_ref().and_then(|hit| Some((hit.is_row(), hit.name(self)?))) {
            Some((true, name)) => (Some(name), None),
            Some((false, name)) => (None, Some(name)),
            None => (None, None),
        };
        lead.extend(control_name);
        if let Some(notice) = self.shown_notice() {
            lead.push(notice.to_string());
        }
        if let Some(menus::Menu::Pending { .. }) = self.menu() {
            lead.push("Ctrl+K …".into());
        }
        // A notice's paths, as a daemon's reasons hold them, keep their end.
        let mut parts = vec![(Span::raw(" "), false)];
        if !lead.is_empty() {
            let lead = format!("{} · ", lead.join(" · "));
            parts.extend(chrome::path_words(&lead).into_iter().map(|(word, path)| (Span::styled(word, plain), path)));
        }
        // `ascii` draws no East Asian ambiguous-width arrow.
        parts.push((Span::styled(if self.glyphs().is_ascii() { "Input -> " } else { "Input → " }, muted), false));
        let (destination, crumb) = self.destination();
        parts.push((Span::styled(destination, plain), false));
        parts.extend(crumb.map(|crumb| (Span::styled(crumb, plain), true)));
        if let Some(Overlay::Resize { .. }) = self.overlay() {
            parts.push((
                Span::styled(
                    format!(
                        " · Resize {}: ←→ its side · ↑↓ its top or bottom · Enter keep · Esc undo",
                        self.live().label(self.focus())
                    ),
                    plain,
                ),
                false,
            ));
        }
        let name = row_name.or_else(|| self.overlay_selection().and_then(|hit| hit.name(self)));
        (parts, name.or_else(|| self.selection_path()), self.list_hints())
    }

    /// The notice the status line shows. While a list is shown, a notice
    /// gives way to the row the list names, so it never cuts away that
    /// row's description or reason (spec Menus 4); only the list's own
    /// notice about that same row stays, such as why a click on it was
    /// refused.
    fn shown_notice(&self) -> Option<&str> {
        let notice = self.notice()?;
        if self.list_hints().is_none() {
            return Some(notice);
        }
        match self.list_notice() {
            Some((text, row)) if text == notice && *row == self.named_row() => Some(notice),
            _ => None,
        }
    }

    /// The row an open list names in the status line: the hovered one,
    /// else the selected one.
    pub(in crate::tui) fn named_row(&self) -> Option<Hit> {
        self.hover_hit().filter(Hit::is_row).or_else(|| self.overlay_selection())
    }

    /// The key hints of an open menu, context menu or picker: the status
    /// line shows them, never a line at the list's foot.
    fn list_hints(&self) -> Option<String> {
        match (self.menu(), self.overlay()) {
            (Some(menu), _) => menu.hints_due(self.now()).then(|| menus::hints(menu).to_string()),
            (None, Some(Overlay::Picker(picker, _))) => Some(picker.hints()),
            (None, Some(Overlay::Context(_))) => Some(menus::CONTEXT_HINTS.to_string()),
            _ => None,
        }
    }

    /// The selected row of an open menu, palette or picker, as the hit a
    /// click on it would be: the status line names it as it names a
    /// hovered row.
    fn overlay_selection(&self) -> Option<Hit> {
        match (self.menu(), self.overlay()) {
            (Some(menus::Menu::Root { selected }), _) => menus::root_rows().get(*selected).copied().map(Hit::Menu),
            (Some(menus::Menu::Category { category, selected }), _) => {
                Cmd::in_category(*category).get(*selected).map(|cmd| Hit::Menu(menus::Row::Command(*cmd)))
            }
            (None, Some(Overlay::Picker(picker, _))) => Some(Hit::Picker(picker.selected)),
            (None, Some(Overlay::Context(menu))) => match menu.current()? {
                menus::Entry::Command(cmd) => Some(Hit::Context(cmd)),
                menus::Entry::More | menus::Entry::Separator => Some(Hit::More),
            },
            _ => None,
        }
    }

    /// The status line's indicators: compact areas hidden, and how many
    /// need you while Attention is not shown.
    fn indicators(&self) -> String {
        let mut right = Vec::new();
        if !self.arranged().auto_hidden.is_empty() {
            right.push(format!("Compact: {} hidden", self.arranged().auto_hidden.join(", ")));
        }
        let attention_shown = self
            .arranged()
            .groups
            .iter()
            .any(|(group, _)| self.selected_tab(group).is_some_and(|tab| tab.view == Resource::Attention));
        let waiting = attention::items(self.workspaces()).len();
        if !attention_shown && waiting > 0 {
            right.push(format!("{} {waiting} need you", self.glyphs().get(Glyph::Input)));
        }
        right.join(" · ")
    }

    /// The status line on `surface.strip`: its text, then the indicators,
    /// the Layout button and the keycaps at the right.
    fn draw_status(&mut self, status: Rect, buf: &mut Buffer) {
        let styles = self.styles().clone();
        buf.set_style(status, styles.of(Role::SurfaceStrip));
        let right = self.indicators();
        let mut end = status.right();
        // When space is short the Layout button goes first, then the
        // keycaps; the indicators stay.
        let keycaps: u16 = KEYCAPS.iter().map(|(key, label, _)| chrome::keycap_width(key, label) + 2).sum();
        let button = format!(" {} Layout ", self.glyphs().get(Glyph::Layout));
        let indicators = if right.is_empty() { 0 } else { cells(&right) + 2 };
        if status.width >= keycaps + indicators + 30 {
            // Two cells between keycaps, one after the last.
            let mut x = end - keycaps + 1;
            end = x - 1;
            for (key, label, hit) in KEYCAPS {
                let rect = Rect { x, y: status.y, width: chrome::keycap_width(key, label), height: 1 };
                chrome::keycap(buf, rect, key, label, self.hovering(rect), &styles);
                self.record([(rect, hit)]);
                x += rect.width + 2;
            }
            // Two cells before the first keycap, as the mockup draws it.
            let width = cells(&button);
            if status.width >= keycaps + width + 2 + indicators + 30 {
                let rect = Rect { x: end + 1 - 2 - width, y: status.y, width, height: 1 };
                let role = if self.hovering(rect) { Role::ButtonHover } else { Role::Button };
                buf.set_stringn(rect.x, rect.y, &button, usize::from(width), styles.of(role));
                self.record([(rect, Hit::Layout)]);
                end = rect.x;
            }
        }
        if indicators > 0 && end >= status.x + indicators + 10 {
            end -= indicators;
            buf.set_string(end, status.y, format!("{right}  "), styles.of(Role::Text));
            // A cell clear of the indicators; the keycaps keep their own.
            end -= 1;
        }
        let (parts, name, hints) = self.status_text();
        let width = end - status.x;
        let set = self.glyphs().set();
        // Its paths cut at their start before its own end is cut.
        let mut left = chrome::fit_parts(&parts, usize::from(width), set);
        // The path or row name takes what room is left, three cells on; a
        // path in it keeps its end.
        let room = usize::from(width).saturating_sub(left.width() + 3);
        if let Some(name) = name.filter(|_| room > 1) {
            let fitted = chrome::fit_words(&name, room, set);
            left.spans.push(Span::styled(format!("   {fitted}"), styles.of(Role::TextDisabled)));
        }
        // An open list's key hints come last, cut first.
        let room = usize::from(width).saturating_sub(left.width() + 3);
        if let Some(hints) = hints.filter(|_| room > 1) {
            left.spans.push(Span::styled(format!("   {hints}"), styles.of(Role::TextMuted)));
        }
        // Text too long for its room ends in `…`.
        buf.set_line(status.x, status.y, &chrome::fit_end(&left, usize::from(width), set), width);
    }

    fn draw_overlay(&mut self, area: Rect, buf: &mut Buffer) {
        let Some(mut overlay) = self.take_overlay() else { return };
        let styles = self.styles().clone();
        let set = self.glyphs().set();
        match &mut overlay {
            Overlay::About => {
                let start = about::Start { keyboard: self.keyboard(), notices: self.startup_notices() };
                let mut lines = about::lines(self.workspaces(), self.glyphs(), start, self.stats(), self.styles());
                let font = self.graphics().font_size();
                if self.documents().settings().graphics {
                    lines.push(Line::from(format!(
                        "Images: {} · cells {}×{} px",
                        protocol_name(self.graphics()),
                        font.width,
                        font.height
                    )));
                    let rect = dialog(area, buf, (&styles, set), "About", lines);
                    self.record([(rect, Hit::Overlay)]);
                } else {
                    // Turn on writes `true`; the next start detects them again.
                    lines.push(Line::from("Images: off"));
                    let choices = [('t', "Turn on images".to_string()), ('\n', "Close".to_string())];
                    let pointer = self.overlay_pointer();
                    let (rect, buttons) =
                        super::editing::choice_dialog(area, buf, "About", lines, &choices, (&styles, set), pointer);
                    self.record([(rect, Hit::Overlay)]);
                    self.record_buttons(buttons);
                }
            }
            Overlay::GlyphCheck { choice, first, shows } => {
                // Not with images off, nor in half blocks without truecolor.
                let image = self.pictures_drawn().then(|| (protocol_name(self.graphics()), *shows));
                let (lines, at) = glyph_check(*choice, *first, image, self.styles());
                let (rect, inner) = dialog_body(area, buf, (&styles, set), "Glyph check", lines.clone());
                self.record([(rect, Hit::Overlay)]);
                if let Some(at) = at
                    && let Ok(picture) = self.sample()
                {
                    draw_sample(picture, inner, &lines, at, buf);
                }
            }
            Overlay::Help { top } => {
                let lines = help_lines(self.styles(), self.keyboard());
                let room = usize::from(area.height.saturating_sub(4));
                *top = (*top).min(lines.len().saturating_sub(room));
                let shown: Vec<Line<'static>> = lines.into_iter().skip(*top).collect();
                let rect = dialog(area, buf, (&styles, set), "Keyboard shortcuts · ↑↓ scroll · Esc close", shown);
                self.record([(rect, Hit::Overlay)]);
            }
            Overlay::Picker(picker, target) => {
                let crumb = self.breadcrumb(target);
                let pointer = self.overlay_pointer();
                let (rect, rows, bar) = picker.render(area, buf, Some(&crumb), (self.styles(), set), pointer);
                self.record([(rect, Hit::Overlay)]);
                self.record(rows.into_iter().map(|(row, n)| (row, Hit::Picker(n))));
                if let Some(bar) = bar {
                    self.draw_bar(buf, bar, Scrolls::Picker, (true, Role::SurfaceRaised));
                }
            }
            Overlay::Context(menu) => {
                let crumb = menu.title.clone().unwrap_or_else(|| self.breadcrumb(&menu.target));
                let target = menu.target.clone();
                let available = |cmd| self.check(cmd, &target);
                let pointer = self.overlay_pointer();
                let (rect, rows, bar) = menu.render(area, buf, &crumb, &available, (self.styles(), set), pointer);
                self.record([(rect, Hit::Overlay)]);
                self.record(rows.into_iter().map(|(row, entry)| {
                    (
                        row,
                        match entry {
                            menus::Entry::Command(cmd) => Hit::Context(cmd),
                            menus::Entry::More | menus::Entry::Separator => Hit::More,
                        },
                    )
                }));
                if let Some(bar) = bar {
                    self.draw_bar(buf, bar, Scrolls::Context, (true, Role::SurfaceRaised));
                }
            }
            Overlay::Copy { text, reason } => {
                let lines = vec![
                    Line::from(format!("No clipboard took the copy: {reason}.")),
                    Line::from("Select the text below to copy it; most terminals select with Shift+drag."),
                    Line::from(""),
                    Line::styled(text.clone(), self.styles().of(Role::Selection)),
                    Line::from(""),
                    Line::styled("Esc or Enter closes", self.styles().of(Role::TextMuted)),
                ];
                let rect = dialog(area, buf, (&styles, set), "Copy", lines);
                self.record([(rect, Hit::Overlay)]);
            }
            Overlay::Confirm { message, .. } => {
                let rect = dialog(area, buf, (&styles, set), "Confirm", vec![Line::from(message.clone())]);
                self.record([(rect, Hit::Overlay)]);
            }
            Overlay::Review { key, top, left } => {
                let key = key.clone();
                self.draw_review(&key, (top, left), area, buf);
            }
            Overlay::Comment(comment) => self.draw_comment(comment, area, buf),
            Overlay::Ask(ask) => self.draw_ask(ask, area, buf),
            Overlay::Scripted(script) => self.draw_scripted(script, area, buf),
            Overlay::Prompt(prompt) => self.draw_prompt(prompt, area, buf),
            Overlay::Entry(dialog) => self.draw_entry(dialog, area, buf),
            Overlay::Workspace(dialog) => self.draw_workspace(dialog, area, buf),
            Overlay::RenameWorkspace(renaming) => self.draw_rename(renaming, area, buf),
            Overlay::Project(dialog) => self.draw_project(dialog, area, buf),
            Overlay::RenameSession(renaming) => self.draw_rename_session(renaming, area, buf),
            Overlay::FindInFiles(dialog) => self.draw_find_in_files(dialog, area, buf),
            Overlay::SaveAs(dialog) => self.draw_save_as(dialog, area, buf),
            Overlay::Progress { selected } => self.draw_progress(*selected, area, buf),
            Overlay::Resize { .. } => {}
        }
        self.open_overlay(overlay);
    }
}

/// Shortcut help, generated from the registry, with what `keyboard`, the
/// startup query's answer, means for the keys (spec 022, Terminal checks 4).
pub fn help_lines(styles: &Styles, keyboard: Keyboard) -> Vec<Line<'static>> {
    let (dim, bold) = (styles.of(Role::TextMuted), styles.of(Role::Title));
    let mut lines = vec![
        Line::styled("Ctrl+K opens commands everywhere, terminals included.", bold),
        Line::from(
            "Ctrl+P (or F1, Ctrl+Shift+P) opens the command palette with > typed; Backspace past the > finds files by name, and > goes back.",
        ),
        Line::from(
            "Ctrl+K then an arrow moves focus · Ctrl+K Tab cycles groups · Ctrl+K Enter browses · Ctrl+K / searches · Ctrl+K . context actions.",
        ),
        Line::from(
            "Ctrl+K Ctrl+K sends one literal Ctrl+K to the focused terminal, which takes every other key, Ctrl+C, Ctrl+Q, F1 and Ctrl+] included. Shift+PageUp/PageDown and the wheel scroll its history; typing returns to the live screen.",
        ),
        Line::from(
            "Terminals keep their size until you resize the window, drag a divider, finish Resize split or run Fit; with another client in control, the size is refused: Take control, then Fit.",
        ),
        Line::from(
            "Mouse: click a tab or view to focus it; click Source, Preview or Diff in a document's header to switch; drag a tab onto a group to move it, onto a group's tabs to place it among them, onto a group's right or bottom edge to split it; click a tab's × or middle-click the tab to close it, and ‹ › to scroll tabs that do not fit; drag a divider to resize; click a scrollbar's track to page and drag its thumb to scroll; the horizontal wheel scrolls sideways what has a bar along its bottom; right-click selects the row or block under the pointer and opens its context actions.",
        ),
        Line::from("Every drag has a command: Move panel to group, Split right or down, Resize split."),
        Line::from(""),
        Line::styled("Keys and this terminal", bold),
    ];
    lines.extend(super::keyboard::help(keyboard, cfg!(windows)).into_iter().map(Line::from));
    for category in Category::ALL {
        lines.push(Line::from(""));
        lines.push(Line::styled(format!("{}  {}", category.key(), category.label()), bold));
        for cmd in Cmd::in_category(category) {
            let meta = cmd.meta();
            let mut spans = vec![Span::raw(format!("  {:<28} {}", cmd.keys(), meta.label))];
            if let Needs::Later(reason) = meta.needs {
                spans.push(Span::styled(format!("  {reason}"), dim));
            } else {
                spans.push(Span::styled(format!("  {}", meta.about), dim));
            }
            lines.push(Line::from(spans));
        }
    }
    lines
}

/// The terminal graphics protocol's name, as the image check and About
/// give it.
fn protocol_name(graphics: &ratatui_image::picker::Picker) -> &'static str {
    match graphics.protocol_type() {
        ratatui_image::picker::ProtocolType::Halfblocks => "half blocks",
        ratatui_image::picker::ProtocolType::Sixel => "Sixel",
        ratatui_image::picker::ProtocolType::Kitty => "Kitty",
        ratatui_image::picker::ProtocolType::Iterm2 => "iTerm2",
    }
}

/// File-type icons in each of the glyph check's rows.
const FILE_ICONS_PER_ROW: usize = 22;

/// The cells left of the glyph check's samples, where the image check's
/// picture goes.
const INDENT: usize = 13;

/// Where the image check's picture is drawn: this many cells into the
/// dialog's body, left of its question.
const SAMPLE_LEFT: u16 = 1;

/// The glyph check: each set's status marks and chrome icons, the
/// highlighted set marked; with `image`, the graphics protocol's name and
/// whether the picture shows, the image check (spec 022, Terminal checks
/// 5); then every `nerd` file-type icon. Returns the lines and the one the
/// picture's first row goes beside.
fn glyph_check(
    choice: usize,
    first: bool,
    image: Option<(&str, bool)>,
    styles: &Styles,
) -> (Vec<Line<'static>>, Option<usize>) {
    let mut lines =
        vec![Line::from("Pick the row whose marks each fill one cell, with the bars in line."), Line::from("")];
    for (index, set) in GlyphSet::ALL.iter().enumerate() {
        let caret = if index == choice { "›" } else { " " };
        let text = format!("{caret} {} {:<8} {}", index + 1, set.name(), sample(*set));
        let style = styles.of(if index == choice { Role::SurfaceSelected } else { Role::Text });
        lines.push(Line::styled(text, style));
        lines.push(Line::styled(format!("{:INDENT$}{}", "", icon_sample(*set)), style));
    }
    let mut at = None;
    if let Some((protocol, shows)) = image {
        lines.push(Line::from(""));
        at = Some(lines.len());
        lines.push(Line::from(format!("{:INDENT$}Does a picture show at the left? Images use {protocol}.", "")));
        let mut answers = vec![Span::raw(" ".repeat(INDENT))];
        for (answer, label) in [(true, "Shows"), (false, "Does not show")] {
            let (caret, role) = if answer == shows { ("›", Role::SurfaceSelected) } else { (" ", Role::Text) };
            answers.push(Span::styled(format!("{caret} {label} "), styles.of(role)));
            answers.push(Span::raw("  "));
        }
        lines.push(Line::from(answers));
        for _ in 2..super::render::SAMPLE.1 {
            lines.push(Line::from(" ".repeat(INDENT)));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::styled("File types in nerd (unicode and ascii draw the file mark):", styles.of(Role::TextMuted)));
    for row in icons::sample_rows(FILE_ICONS_PER_ROW) {
        lines.push(Line::from(format!("{:INDENT$}{row}", "")));
    }
    lines.push(Line::from(""));
    lines.push(Line::styled(
        "nerd needs a Nerd Font Mono font. Use ascii if your terminal draws ambiguous-width characters double-wide.",
        styles.of(Role::TextMuted),
    ));
    let escape = if first { "Esc keeps nerd" } else { "Esc cancels" };
    let answer = if image.is_some() { " · ←→ answer" } else { "" };
    lines
        .push(Line::from(format!("↑↓ or 1–3 choose{answer} · Enter use · {escape} · Help › Glyph check reopens this")));
    (lines, at)
}

/// Draws the image check's picture in the glyph check's `body`, beside
/// `lines[at]` and the lines under it, only where it fits whole: those
/// lines unwrapped and inside the body, so nothing else is under it.
fn draw_sample(picture: &super::render::Picture, body: Rect, lines: &[Line<'static>], at: usize, buf: &mut Buffer) {
    let rows = usize::from(picture.rows);
    let Some(beside) = lines.get(at..at + rows) else { return };
    if beside.iter().any(|line| line.width() > usize::from(body.width)) {
        return;
    }
    let above = Paragraph::new(lines[..at].to_vec()).wrap(Wrap { trim: false }).line_count(body.width.max(1));
    let Ok(top) = u16::try_from(above) else { return };
    let rect =
        Rect { x: body.x + SAMPLE_LEFT, y: body.y.saturating_add(top), width: picture.cols, height: picture.rows };
    if rect.right() > body.right() || rect.bottom() > body.bottom() || usize::from(SAMPLE_LEFT + picture.cols) > INDENT
    {
        return;
    }
    let position = ratatui_image::sliced::SignedPosition { x: 0, y: 0 };
    ratatui_image::sliced::SlicedImage::new(&picture.protocol, position).render(rect, buf);
}

/// A centred dialog with `lines`, raised over what is under it.
fn dialog(area: Rect, buf: &mut Buffer, look: (&Styles, GlyphSet), title: &str, lines: Vec<Line<'static>>) -> Rect {
    dialog_body(area, buf, look, title, lines).0
}

/// [`dialog`], and its body: where its lines are drawn.
fn dialog_body(
    area: Rect,
    buf: &mut Buffer,
    (styles, set): (&Styles, GlyphSet),
    title: &str,
    lines: Vec<Line<'static>>,
) -> (Rect, Rect) {
    let width = area.width.saturating_sub(4).min(110);
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX).saturating_add(2).min(area.height.saturating_sub(2));
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    let inner = chrome::raised(buf, rect, area, (title, ""), styles, set);
    Paragraph::new(lines).wrap(Wrap { trim: false }).render(inner, buf);
    (rect, inner)
}

/// A buffer's text, row by row, wide characters counted once.
pub fn text(buf: &Buffer) -> Vec<String> {
    let area = buf.area;
    (area.top()..area.bottom())
        .map(|y| {
            let mut row = String::new();
            let mut skip = 0;
            for x in area.left()..area.right() {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let symbol = buf[(x, y)].symbol();
                skip = width(symbol).saturating_sub(1);
                row.push_str(symbol);
            }
            row.trim_end().to_string()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn help(keyboard: Keyboard) -> Vec<String> {
        help_lines(&Styles::terminal(false), keyboard).iter().map(ToString::to_string).collect()
    }

    /// The part of Keyboard shortcuts on this terminal, from its heading to
    /// the blank line after it.
    fn on_this_terminal(keyboard: Keyboard) -> Vec<String> {
        let lines = help(keyboard);
        let at = lines.iter().position(|line| line == "Keys and this terminal").expect("the part is there");
        lines[at + 1..].iter().take_while(|line| !line.is_empty()).cloned().collect()
    }

    /// Spec 022, Terminal checks 4: without the protocol, Ctrl+Shift+Z
    /// undoes as Ctrl+Z does and Ctrl+Y redoes; whatever the terminal, the
    /// keys one such as Ghostty keeps, each with its alternative; on
    /// Windows, that these keys arrive (022 questions 03, 2).
    #[test]
    fn keyboard_shortcuts_say_what_the_terminal_sends() {
        let keeps = "A terminal such as Ghostty keeps some keys for itself: Ctrl+Shift+P (Command palette: F1 or \
                     Ctrl+P), Ctrl+Shift+F (Find in files: Ctrl+K s p), Shift+PageUp and PageDown (Scroll history: \
                     Ctrl+K a h, or the wheel).";
        let missing = on_this_terminal(Keyboard::Missing);
        assert_eq!(
            missing[0],
            "This terminal has no kitty keyboard protocol: Ctrl+Shift+Z arrives as Ctrl+Z and undoes, as Ctrl+Z \
             does; Ctrl+Y redoes."
        );
        assert!(missing[1].starts_with("Keys it cannot send: Ctrl+Shift+P (Command palette: F1 or Ctrl+P)"));
        assert!(missing[1].ends_with("Ghostty, kitty, WezTerm and iTerm2 send them."), "{}", missing[1]);
        assert_eq!(missing[2], keeps);
        assert_eq!(missing.len(), 3);

        assert_eq!(
            on_this_terminal(Keyboard::Present),
            [
                "This terminal has the kitty keyboard protocol: Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and \
                 Shift+Enter arrive.",
                keeps
            ]
        );
        let windows = "On Windows Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter arrive.";
        let not_asked = on_this_terminal(Keyboard::NotAsked);
        if cfg!(windows) {
            assert_eq!(not_asked, [windows, keeps]);
        } else {
            assert_eq!(not_asked, [keeps], "a snapshot asks nothing");
        }
        assert_eq!(super::super::keyboard::help(Keyboard::NotAsked, true), [windows, keeps]);
    }
}
