//! Mouse handling: clicks and double clicks, right clicks, drags of tabs
//! (onto a group, its edges or in among its tabs) and dividers, a tab's
//! close button pressed and released, the strip's `‹` `›` caps,
//! scrollbars (a track clicked pages, a thumb dragged scrolls), the wheel
//! (while a menu, the palette or a context menu is open, only that list
//! scrolls, and a click outside it closes it), selections in a document's
//! text or on a terminal's screen (dragged, double- and triple-clicked,
//! Shift+clicked; a terminal's program never gets the mouse), and hover:
//! the control or
//! row under the pointer, which highlights and names itself in the status
//! line. A move that keeps the hovered target changes nothing drawn, so
//! the event loop skips that draw ([`App::take_quiet`]).

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use scryne_protocol::types::Id;

use super::{App, Effect, Overlay, Point, nav_item, plain};
use crate::tui::attention;
use crate::tui::commands::{Cmd, Item, Target};
use crate::tui::document::Presentation;
use crate::tui::editing::Spot;
use crate::tui::layout::Divider;
use crate::tui::link::Command;
use crate::tui::menus::{self, Menu, Row};
use crate::tui::model::field;
use crate::tui::navigator::{FilterPart, Key};
use crate::tui::panels::Resource;
use crate::tui::scrollbar::{Axis, Bar};
use crate::tui::terminal::{self, Attach};

/// What a scrollbar scrolls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scrolls {
    /// A document view's presentation, by its tab: up and down, and
    /// sideways in Source and Diff.
    Document(u64),
    /// A code block or table of a document's Preview, sideways: its tab
    /// and the block.
    Block(u64, usize),
    /// A terminal's view, by its tab: its history view, or the live screen
    /// when it is larger than the view.
    Terminal(u64),
    Navigator,
    Attention,
    /// A Find in files tab's results, by its tab.
    Results(u64),
    /// The Ctrl+K menu.
    Menu,
    Context,
    Picker,
    /// Move to… and Copy to…'s location browser.
    Browser,
    Review,
}

impl Scrolls {
    /// Whether it is part of a menu, the palette or a dialog.
    fn in_overlay(&self) -> bool {
        matches!(self, Self::Menu | Self::Context | Self::Picker | Self::Browser | Self::Review)
    }
}

/// What a screen cell holds for the mouse, recorded while drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab {
        group: String,
        tab: u64,
    },
    /// A tab's close button (or its modified mark, which closes too).
    TabClose {
        group: String,
        tab: u64,
    },
    /// A tab strip's `‹` (`forward` false) or `›` cap.
    Overflow {
        group: String,
        forward: bool,
    },
    Content {
        group: String,
    },
    View {
        group: String,
        tab: u64,
    },
    NavRow {
        group: String,
        key: Key,
    },
    /// A group label's `+`.
    NavPlus {
        group: String,
        key: Key,
    },
    /// The Projects title row's Focus mode toggle.
    FocusMode {
        group: String,
    },
    /// A part of a project's filter bar.
    NavFilter {
        group: String,
        key: Key,
        part: FilterPart,
    },
    AttentionRow {
        group: String,
        index: usize,
    },
    /// A row of a Find in files tab: a file's header or a hit.
    Result {
        group: String,
        tab: u64,
        row: usize,
    },
    Divider(Divider),
    /// A segment of a document view's Source, Preview and Diff control.
    Presentation {
        group: String,
        tab: u64,
        presentation: Presentation,
    },
    Menu(Row),
    Picker(usize),
    Context(Cmd),
    /// A context menu's More….
    More,
    /// Inside an overlay, on nothing that acts.
    Overlay,
    /// The status line's buttons.
    Commands,
    Palette,
    Layout,
    /// A maximized group's restore mark, in its strip.
    Restore {
        group: String,
    },
    /// A dialog's choice button, by its key; `\n` is Enter, `\u{1b}` Escape.
    Choice(char),
    /// A row of a document's text, a Source or Diff line or a Preview row,
    /// with the screen column its first shown cell is at and the cells
    /// it is scrolled off sideways.
    Doc {
        tab: u64,
        row: usize,
        source: Option<(u16, usize)>,
    },
    /// A button in the view of a session with nothing to attach to.
    Gone {
        group: String,
        tab: u64,
        cmd: Cmd,
    },
    /// The language chip or the position on a document's presentation row.
    Chip {
        group: String,
        tab: u64,
        chip: crate::tui::goto::Chip,
    },
    /// A control of a document view's find bar.
    Find {
        tab: u64,
        part: crate::tui::find::Part,
    },
    /// A part of a document view's fallback line.
    Fallback {
        tab: u64,
        part: crate::tui::fallback::Part,
    },
    /// A scrollbar's track, or its thumb.
    Scrollbar {
        scrolls: Scrolls,
        bar: Bar,
        thumb: bool,
    },
}

impl Hit {
    /// Whether the hit answers the pointer: a control or a row, which
    /// highlights under it and names itself: menu, picker and dialog rows
    /// and buttons too. Areas (a group's content, a view, a document's
    /// rows, an overlay's background) do not.
    pub fn hovers(&self) -> bool {
        matches!(
            self,
            Self::Tab { .. }
                | Self::TabClose { .. }
                | Self::Overflow { .. }
                | Self::NavRow { .. }
                | Self::NavPlus { .. }
                | Self::NavFilter { .. }
                | Self::FocusMode { .. }
                | Self::AttentionRow { .. }
                | Self::Result { .. }
                | Self::Divider(_)
                | Self::Presentation { .. }
                | Self::Chip { .. }
                | Self::Gone { .. }
                | Self::Commands
                | Self::Palette
                | Self::Layout
                | Self::Restore { .. }
                | Self::Menu(_)
                | Self::Picker(_)
                | Self::Context(_)
                | Self::More
                | Self::Choice(_)
                | Self::Find { .. }
                | Self::Fallback { .. }
                | Self::Scrollbar { .. }
        )
    }

    /// Whether the hit belongs to a menu, the palette or a dialog, the
    /// only hits that answer the pointer while one is open.
    fn in_overlay(&self) -> bool {
        match self {
            Self::Scrollbar { scrolls, .. } => scrolls.in_overlay(),
            _ => matches!(self, Self::Menu(_) | Self::Picker(_) | Self::Context(_) | Self::More | Self::Choice(_)),
        }
    }

    /// What the status line says while the pointer is on the hit, as a
    /// tooltip would: a control's action, or a row's whole name.
    pub fn name(&self, app: &App) -> Option<String> {
        match self {
            Self::Tab { tab, .. } => {
                let tab = app.panels().tab(*tab)?;
                Some(format!("{}: click to show, drag to move", app.tab_label(tab)))
            }
            Self::TabClose { tab, .. } => {
                let found = app.panels().tab(*tab)?;
                let label = app.tab_label(found);
                Some(match &found.view {
                    Resource::File { workspace, path } if app.modified(&(workspace.clone(), path.clone())) => {
                        format!("Click: close {label}, which has unsaved changes: Save, Discard or Cancel first")
                    }
                    Resource::Session { .. } => format!("Click: close {label}; it keeps running"),
                    _ => format!("Click: close {label}"),
                })
            }
            Self::Overflow { forward, .. } => {
                Some((if *forward { "Click: scroll the tabs right" } else { "Click: scroll the tabs left" }).into())
            }
            Self::NavRow { key, .. } => {
                // A row cut to fit is named whole.
                let entries = app.nav().entries(app.workspaces(), app.look(), app.nav_width());
                let entry = entries.iter().find(|entry| entry.key == *key);
                if let Some(whole) = entry.and_then(|entry| entry.whole.clone()) {
                    return Some(whole);
                }
                let lines = entry.map(|entry| &entry.lines);
                if let Some(line) = lines.and_then(|lines| lines.iter().find(|line| line.width() > app.nav_width())) {
                    return Some(crate::tui::summary::plain(line).trim().to_string());
                }
                let item = nav_item(key);
                if matches!(item, Item::None) {
                    return None;
                }
                Some(app.item_path(&item).unwrap_or_else(|| app.breadcrumb(&Target { item, tab: None, group: None })))
            }
            Self::NavPlus { key, .. } => {
                let (workspace, project, group) = key.plus()?;
                let cmd = group.command();
                Some(format!("Click: {} in {}", cmd.meta().label, app.project_label(workspace, project)))
            }
            Self::NavFilter { part, .. } => Some(
                match part {
                    FilterPart::All => "Click: All, every file; clears Changed and the name filter",
                    FilterPart::Changed => "Click: Changed, only changed files and the folders above them",
                    FilterPart::Name => "Click, then type: only files whose name contains the text",
                }
                .into(),
            ),
            Self::FocusMode { .. } => Some(
                (if app.nav().focus_mode {
                    "Click: turn Focus mode off, so several projects stay expanded"
                } else {
                    "Click: turn Focus mode on, so only the active project is expanded"
                })
                .into(),
            ),
            Self::AttentionRow { index, .. } => {
                let item = attention::items(app.workspaces()).get(*index)?.clone();
                let workspace = app.workspaces().get(item.workspace)?;
                let item = Item::Session {
                    workspace: workspace.name.clone(),
                    project: workspace.project_of(&item.session),
                    session: item.session,
                };
                Some(app.breadcrumb(&Target { item, tab: None, group: None }))
            }
            Self::Result { tab, row, .. } => {
                let Some(Resource::Results { workspace, project }) = app.panels().tab(*tab).map(|found| &found.view)
                else {
                    return None;
                };
                let (matches, found) = app.searches().get(workspace, project)?.at(*row)?;
                Some(format!("Click: open {} at line {}", matches.path, found.line))
            }
            Self::Divider(divider) => Some(
                (if divider.row {
                    "Divider: drag left or right to resize"
                } else {
                    "Divider: drag up or down to resize"
                })
                .into(),
            ),
            Self::Chip { tab, chip, .. } => {
                let Some(Resource::File { workspace, path }) = app.panels().tab(*tab).map(|found| found.view.clone())
                else {
                    return None;
                };
                let target = Target { item: Item::File { workspace, path }, tab: Some(*tab), group: None };
                let cmd = chip.command();
                Some(match app.check(cmd, &target) {
                    Err(reason) => format!("{}: {reason}", cmd.meta().label),
                    Ok(()) if *chip == crate::tui::goto::Chip::Language => {
                        "Click: Set language…, to highlight it as another syntax".into()
                    }
                    Ok(()) => "Click: Go to line…".into(),
                })
            }
            Self::Gone { tab, group, cmd } => {
                Some(format!("Click: {}", app.command_said(*cmd, &app.tab_target(*tab, group.clone()))))
            }
            Self::Presentation { tab, presentation, .. } => {
                let label = app.presentation_label(*tab, *presentation);
                Some(match app.switch_unavailable(*tab, *presentation) {
                    Some(reason) => format!("{label}: {reason}"),
                    None => format!("Click: show {label}"),
                })
            }
            Self::Menu(row) => {
                let target = app.capture();
                let available = |cmd| app.check(cmd, &target);
                let said = match row {
                    Row::Palette => "Every command, by name; also Ctrl+P".into(),
                    Row::Category(index) => {
                        let category = crate::tui::commands::Category::ALL.get(*index)?;
                        let count = Cmd::in_category(*category).len();
                        format!("Its {count} commands; Enter or {} opens them", category.key())
                    }
                    Row::Command(cmd) => app.command_said(*cmd, &target),
                };
                Some(app.row_said(self, &menus::row_text(*row, &available), said))
            }
            Self::Context(cmd) => match app.overlay() {
                Some(Overlay::Context(menu)) => {
                    let available = |cmd| app.check(cmd, &menu.target);
                    let text = menus::context_row_text(*cmd, &available);
                    Some(app.row_said(self, &text, app.command_said(*cmd, &menu.target)))
                }
                _ => None,
            },
            Self::More => match app.overlay() {
                Some(Overlay::Context(menu)) => Some(format!(
                    "Every command on this {}, in the palette",
                    menu.kind.map_or("the target", crate::tui::commands::Kind::label).to_lowercase()
                )),
                _ => None,
            },
            Self::Picker(n) => match app.overlay() {
                Some(Overlay::Picker(picker, _)) => picker.whole(*n),
                _ => None,
            },
            Self::Choice(_) => app.tip(),
            Self::Find { part, .. } => Some(part.tip().into()),
            Self::Fallback { tab, part } => app.fallback_said(*tab, *part),
            Self::Scrollbar { thumb: true, .. } => Some("Scrollbar: drag to scroll".into()),
            Self::Scrollbar { thumb: false, .. } => {
                Some("Scrollbar: click to page toward the click, drag the thumb to scroll".into())
            }
            Self::Commands => Some("Click: the commands menu, as Ctrl+K opens it".into()),
            Self::Palette => Some("Click: the command palette, as Ctrl+P opens it".into()),
            Self::Layout => Some("Click: the Layout menu: switch, split, join, maximize or reset the layout".into()),
            Self::Restore { group } => {
                Some(format!("Click: restore the arrangement; {} is maximized", app.live().label(group)))
            }
            _ => None,
        }
    }

    /// Whether the hit names a row, whose name stands in the status line
    /// where the selection's path does, rather than a control's action.
    pub fn is_row(&self) -> bool {
        matches!(
            self,
            Self::NavRow { .. }
                | Self::AttentionRow { .. }
                | Self::Result { .. }
                | Self::Menu(_)
                | Self::Picker(_)
                | Self::Context(_)
                | Self::More
        )
    }
}

/// A mouse drag in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    /// A tab pressed at `from`; it moves only once the pointer has gone
    /// [`DRAG_THRESHOLD`] cells from there.
    Tab {
        tab: u64,
        from: (u16, u16),
        moved: bool,
    },
    Divider(Divider),
    /// A tab's close button held down: it closes the tab if released
    /// over it.
    Close {
        tab: u64,
    },
    /// A dialog's button held down, by its key: it is chosen if released
    /// over it.
    Press(char),
    /// A scrollbar's thumb held `grab` cells from its start, on the bar
    /// as it was when pressed.
    Thumb {
        scrolls: Scrolls,
        bar: Bar,
        grab: usize,
    },
    /// A selection being dragged out in a tab's Source, Preview or Diff,
    /// whose text takes `area`.
    Select {
        tab: u64,
        area: Rect,
    },
    /// A selection being dragged out in a terminal view, its screen drawn
    /// in `area`.
    Terminal {
        tab: u64,
        area: Rect,
    },
}

impl Drag {
    /// Whether this drag holds `divider`: the same boundary, wherever the
    /// live resize has moved it.
    pub fn holds(&self, divider: &Divider) -> bool {
        matches!(self, Self::Divider(held) if held.node == divider.node && held.first == divider.first)
    }
}

/// How far, in cells along either axis, a pressed tab must be dragged
/// before it moves: a click that wobbles stays a click.
pub const DRAG_THRESHOLD: u16 = 3;

/// Where a dragged tab would go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drop {
    Move(String),
    Split {
        group: String,
        right: bool,
    },
    /// Into a group's tab strip, before a tab or, with none, after its
    /// last.
    Insert {
        group: String,
        before: Option<u64>,
    },
}

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// What only mouse handling changes.
#[derive(Default)]
pub(super) struct Pointing {
    /// The last left press, for double and triple clicks.
    click: Option<(Instant, u16, u16)>,
    /// Left presses in a row on one cell, each soon after the last.
    clicks: u8,
    drag: Option<Drag>,
    drop: Option<Drop>,
    /// Where the mouse pointer was last reported, for hover.
    pointer: Option<(u16, u16)>,
    /// The hovered target as last drawn.
    hovered: Option<Hit>,
    /// The last event was a move that kept the hovered target.
    quiet: bool,
}

impl App {
    /// The mouse drag in progress.
    pub(in crate::tui) fn dragging(&self) -> Option<&Drag> {
        self.pointing.drag.as_ref()
    }

    /// Where the dragged tab would go if dropped now.
    pub(in crate::tui) fn dropping(&self) -> Option<&Drop> {
        self.pointing.drop.as_ref()
    }

    /// Where the pointer hovers: nowhere while an overlay or the Ctrl+K
    /// menu is open, or while a drag is held.
    pub(in crate::tui) fn hover_point(&self) -> Option<(u16, u16)> {
        if self.overlay.is_some() || self.menu.is_some() || self.pointing.drag.is_some() {
            return None;
        }
        self.pointing.pointer
    }

    /// Where the pointer was last reported, whatever is open or held.
    pub(in crate::tui) fn pointer(&self) -> Option<(u16, u16)> {
        self.pointing.pointer
    }

    /// Whether the pointer hovers over `rect`.
    pub(in crate::tui) fn hovering(&self, rect: Rect) -> bool {
        self.hover_point().is_some_and(|(x, y)| rect.contains((x, y).into()))
    }

    /// The control or row under the pointer, among the hits recorded so
    /// far: while a menu, the palette or a dialog is open, only its own.
    pub(in crate::tui) fn hover_hit(&self) -> Option<Hit> {
        if self.overlay.is_some() || self.menu.is_some() {
            let (x, y) = self.pointing.pointer?;
            return self.hit_at(x, y).filter(Hit::in_overlay);
        }
        let (x, y) = self.hover_point()?;
        self.hit_at(x, y).filter(Hit::hovers)
    }

    /// The pointer as a menu, the palette or a dialog draws it: where it
    /// is, and the button it holds down. Only an open one asks.
    pub(in crate::tui) fn overlay_pointer(&self) -> crate::tui::chrome::Pointer {
        crate::tui::chrome::Pointer {
            at: self.pointing.pointer,
            pressed: match self.pointing.drag {
                Some(Drag::Press(key)) => Some(key),
                _ => None,
            },
        }
    }

    /// Keeps the hovered target once a draw has recorded every hit.
    pub(in crate::tui) fn settle_hover(&mut self) {
        self.pointing.hovered = self.hover_hit();
    }

    /// Whether the last mouse event was a move that kept the hovered
    /// target, so drawing again would change nothing; reading clears it.
    pub fn take_quiet(&mut self) -> bool {
        std::mem::take(&mut self.pointing.quiet)
    }

    /// Where a hit was last drawn.
    pub(in crate::tui) fn hit_rect(&self, hit: &Hit) -> Option<Rect> {
        self.hits.iter().rev().find(|(_, drawn)| drawn == hit).map(|(rect, _)| *rect)
    }

    /// Where a tab's text was last drawn: its rows, from the
    /// column after the gutter.
    fn source_area(&self, tab: u64) -> Option<Rect> {
        let rows: Vec<(Rect, u16)> = self
            .hits
            .iter()
            .filter_map(|(rect, hit)| match hit {
                Hit::Doc { tab: of, source: Some((start, _)), .. } if *of == tab => Some((*rect, *start)),
                _ => None,
            })
            .collect();
        let (first, start) = *rows.first()?;
        let bottom = rows.iter().map(|(rect, _)| rect.bottom()).max()?;
        let top = rows.iter().map(|(rect, _)| rect.y).min()?;
        Some(Rect { x: start, y: top, width: first.right().saturating_sub(start), height: bottom - top })
    }

    /// The topmost recorded hit at a cell.
    pub fn hit_at(&self, x: u16, y: u16) -> Option<Hit> {
        self.hits.iter().rev().find(|(rect, _)| rect.contains((x, y).into())).map(|(_, hit)| hit.clone())
    }

    /// The topmost recorded hit at a cell that is no scrollbar.
    fn hit_under_bars(&self, x: u16, y: u16) -> Option<Hit> {
        let under = |(rect, hit): &&(Rect, Hit)| rect.contains((x, y).into()) && !matches!(hit, Hit::Scrollbar { .. });
        self.hits.iter().rev().find(under).map(|(_, hit)| hit.clone())
    }

    /// Where a tab dropped at a cell would go: onto a group's strip, in
    /// among its tabs; into the right or bottom quarter of its content, a
    /// split; elsewhere in its content, into the group.
    pub fn drop_at(&self, tab: u64, x: u16, y: u16) -> Option<Drop> {
        let (group, rect) = self.arranged.groups.iter().find(|(_, rect)| rect.contains((x, y).into()))?;
        let from = self.panels.tab(tab)?.group.clone();
        if y == rect.y {
            return self.insert_at(tab, group, x, y);
        }
        let content = crate::tui::chrome::content(*rect);
        if x >= content.x + content.width * 3 / 4 {
            Some(Drop::Split { group: group.clone(), right: true })
        } else if y >= content.y + content.height * 3 / 4 {
            Some(Drop::Split { group: group.clone(), right: false })
        } else if *group == from {
            None
        } else {
            Some(Drop::Move(group.clone()))
        }
    }

    /// The tabs a group's strip on row `y` shows, as last drawn, left to
    /// right.
    pub(in crate::tui) fn strip_tabs(&self, group: &str, y: u16) -> Vec<(Rect, u64)> {
        let mut shown: Vec<(Rect, u64)> = self
            .hits
            .iter()
            .filter_map(|(rect, hit)| match hit {
                Hit::Tab { group: of, tab } if of == group && rect.y == y => Some((*rect, *tab)),
                _ => None,
            })
            .collect();
        shown.sort_by_key(|(rect, _)| rect.x);
        shown
    }

    /// Where among a strip's tabs a tab dropped at column `x` would go:
    /// before the first tab shown whose middle is right of `x`, else after
    /// the last shown. Nowhere when that is where it already is.
    fn insert_at(&self, tab: u64, group: &str, x: u16, y: u16) -> Option<Drop> {
        let shown = self.strip_tabs(group, y);
        let order: Vec<u64> = self.panels.shown(group, &self.filter()).map(|tab| tab.id).collect();
        let before = match shown.iter().find(|(rect, _)| x < rect.x + rect.width / 2) {
            Some((_, before)) => Some(*before),
            // After the last shown: before the next, when the strip
            // scrolls on past it.
            None => shown.last().and_then(|(_, last)| {
                let at = order.iter().position(|id| id == last)?;
                order.get(at + 1).copied()
            }),
        };
        if let Some(at) = order.iter().position(|id| *id == tab) {
            let next = order.get(at + 1).copied();
            if before == Some(tab) || before == next {
                return None;
            }
        }
        Some(Drop::Insert { group: group.to_string(), before })
    }

    /// Handles a mouse event.
    pub fn mouse(&mut self, event: MouseEvent) -> Vec<Effect> {
        let mut effects = self.mouse_inner(event);
        self.settle_list_notice();
        self.preview_theme();
        if self.take_dirty() {
            effects.push(Effect::Persist);
        }
        // Hits are the last draw's, so the target under the pointer now is
        // compared with the one that draw showed hovered.
        self.pointing.quiet =
            event.kind == MouseEventKind::Moved && effects.is_empty() && self.hover_hit() == self.pointing.hovered;
        effects
    }

    fn mouse_inner(&mut self, event: MouseEvent) -> Vec<Effect> {
        let (x, y) = (event.column, event.row);
        self.pointing.pointer = Some((x, y));
        let hit = self.hit_at(x, y);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left)
                if let Some(Hit::Scrollbar { scrolls, bar, thumb }) = hit.clone()
                    && (scrolls.in_overlay() || (self.overlay.is_none() && self.menu.is_none())) =>
            {
                if thumb {
                    let grab = bar.grab((x, y));
                    self.pointing.drag = Some(Drag::Thumb { scrolls, bar, grab });
                } else {
                    self.scroll_to(&scrolls, &bar, bar.page((x, y)));
                }
                Vec::new()
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let double = self.pointing.click.is_some_and(|(at, cx, cy)| {
                    (cx, cy) == (x, y) && self.now.saturating_duration_since(at) <= DOUBLE_CLICK
                });
                self.pointing.click = Some((self.now, x, y));
                self.pointing.clicks = if double { self.pointing.clicks.saturating_add(1) } else { 1 };
                if self.overlay.is_none()
                    && self.menu.is_none()
                    && let Some(Hit::Doc { tab, row, source }) = hit.clone()
                {
                    match source {
                        // Text: a drag from here selects, and never moves the tab.
                        Some((start, scrolled)) => {
                            let area = self.source_area(tab);
                            let shift = event.modifiers.contains(KeyModifiers::SHIFT);
                            let spot = Spot {
                                row,
                                column: usize::from(x.saturating_sub(start)) + scrolled,
                                below: usize::from(y.saturating_sub(area.map_or(y, |area| area.y))),
                            };
                            let selects = self.source_press(tab, spot, self.pointing.clicks, shift);
                            if let Some(area) = area.filter(|_| selects) {
                                self.pointing.drag = Some(Drag::Select { tab, area });
                            }
                        }
                        None => self.document_click(tab, None),
                    }
                    return Vec::new();
                }
                if self.overlay.is_none()
                    && self.menu.is_none()
                    && let Some(Hit::View { group, tab }) = hit.clone()
                    && let Some(area) = self.terminal_area(tab).filter(|area| area.contains((x, y).into()))
                {
                    // On a terminal's screen: a drag selects; the program
                    // never gets the mouse.
                    self.set_focus(Point { group, tab: Some(tab) });
                    let shift = event.modifiers.contains(KeyModifiers::SHIFT);
                    let clicks = self.pointing.clicks;
                    if let Some(term) = self.terminal_of(tab) {
                        let spot = term.spot_at(area, (x, y));
                        term.press(spot, clicks, shift);
                        self.pointing.drag = Some(Drag::Terminal { tab, area });
                    }
                    return Vec::new();
                }
                self.left_click(hit, double, (x, y))
            }
            MouseEventKind::Down(MouseButton::Right) => {
                self.menu = None;
                self.right_click(hit, x, y);
                Vec::new()
            }
            // A middle press on a tab closes it, as Close does: a draft asks.
            MouseEventKind::Down(MouseButton::Middle)
                if self.overlay.is_none()
                    && self.menu.is_none()
                    && let Some(Hit::Tab { group, tab } | Hit::TabClose { group, tab }) = hit =>
            {
                let target = self.tab_target(tab, group);
                self.invoke(Cmd::CloseView, target)
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                match self.pointing.drag.clone() {
                    Some(Drag::Tab { tab, from, moved }) => {
                        let moved =
                            moved || x.abs_diff(from.0) >= DRAG_THRESHOLD || y.abs_diff(from.1) >= DRAG_THRESHOLD;
                        self.pointing.drag = Some(Drag::Tab { tab, from, moved });
                        self.pointing.drop = if moved { self.drop_at(tab, x, y) } else { None };
                    }
                    Some(Drag::Divider(divider)) => {
                        // The divider follows the pointer: the first child
                        // ends just before it.
                        let at = if divider.row { x } else { y };
                        self.live.resize(&divider, at.saturating_sub(divider.start));
                        self.rearrange();
                    }
                    Some(Drag::Thumb { scrolls, bar, grab }) => {
                        self.scroll_to(&scrolls, &bar, bar.drag(grab, (x, y)));
                    }
                    Some(Drag::Select { tab, area }) => self.source_drag(tab, area, (x, y)),
                    Some(Drag::Terminal { tab, area }) => {
                        if let Some(term) = self.terminal_of(tab) {
                            // Past an edge, the view scrolls a row or a column.
                            if y < area.y {
                                term.scroll(-1, area.height);
                                term.open_history(area.height);
                            } else if y >= area.bottom() {
                                term.scroll(1, area.height);
                            }
                            if x < area.x {
                                term.pan(-1, area.width);
                            } else if x >= area.right() {
                                term.pan(1, area.width);
                            }
                            let spot = term.spot_at(area, (x, y));
                            term.drag_to(spot);
                        }
                    }
                    Some(Drag::Close { .. } | Drag::Press(_)) | None => {}
                }
                Vec::new()
            }
            MouseEventKind::Up(MouseButton::Left) => {
                match self.pointing.drag.take() {
                    Some(Drag::Tab { tab, moved: true, .. }) => match self.pointing.drop.take() {
                        Some(Drop::Move(group)) => self.move_tab(tab, &group),
                        Some(Drop::Split { group, right }) => self.split_into(tab, &group, right),
                        Some(Drop::Insert { group, before }) => self.insert_tab(tab, &group, before),
                        None => {}
                    },
                    Some(Drag::Close { tab }) => {
                        // A button acts on its release over it.
                        if let Some(Hit::TabClose { group, tab: under }) = hit
                            && under == tab
                        {
                            self.pointing.drop = None;
                            let target = self.tab_target(tab, group);
                            return self.invoke(Cmd::CloseView, target);
                        }
                    }
                    Some(Drag::Press(key)) => {
                        if hit == Some(Hit::Choice(key))
                            && let Some(overlay) = self.overlay.take()
                        {
                            let code = match key {
                                '\n' => KeyCode::Enter,
                                '\u{1b}' => KeyCode::Esc,
                                key => KeyCode::Char(key),
                            };
                            self.pointing.drop = None;
                            return self.overlay_key(overlay, plain(code));
                        }
                    }
                    Some(Drag::Divider(_)) => {
                        self.dirty = true;
                        // A deliberate resize: terminals fit their new views.
                        self.fit_after_draw();
                    }
                    _ => {}
                }
                self.pointing.drop = None;
                Vec::new()
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let delta = if event.kind == MouseEventKind::ScrollUp { -3 } else { 3 };
                // A bar sideways has nothing up or down: the wheel is for
                // the view it is drawn over, as a table's bar passes under
                // the pointer.
                let hit = match hit {
                    Some(Hit::Scrollbar { bar, .. }) if bar.axis == Axis::Horizontal => self.hit_under_bars(x, y),
                    hit => hit,
                };
                if let Some(effects) = self.wheel_to_program(hit.as_ref(), (event.column, event.row), delta < 0) {
                    return effects;
                }
                self.scroll(hit, delta);
                Vec::new()
            }
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
                let delta = if event.kind == MouseEventKind::ScrollLeft { -4 } else { 4 };
                self.sideways(hit, delta);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn left_click(&mut self, hit: Option<Hit>, double: bool, (x, y): (u16, u16)) -> Vec<Effect> {
        if self.menu.is_some() {
            return match hit {
                Some(Hit::Menu(Row::Palette)) => {
                    self.menu = None;
                    let target = self.capture();
                    self.open_palette(target, None);
                    Vec::new()
                }
                Some(Hit::Menu(Row::Category(index))) => {
                    self.menu =
                        Some(Menu::Category { category: crate::tui::commands::Category::ALL[index], selected: 0 });
                    Vec::new()
                }
                Some(Hit::Menu(Row::Command(cmd))) => self.menu_click(cmd),
                // Inside the menu, on nothing that acts: it stays open.
                Some(Hit::Overlay) => Vec::new(),
                // A click outside closes it and acts on nothing else.
                _ => {
                    self.menu = None;
                    Vec::new()
                }
            };
        }
        if let Some(overlay) = self.overlay.take() {
            return match (overlay, hit) {
                (Overlay::Picker(mut picker, target), Some(Hit::Picker(n))) => {
                    picker.select(n);
                    self.choose(*picker, target)
                }
                (Overlay::Entry(dialog), Some(Hit::Picker(n))) => self.entry_click(*dialog, n),
                (Overlay::Workspace(dialog), Some(Hit::Picker(n))) => self.workspace_click(*dialog, n),
                (Overlay::Project(dialog), Some(Hit::Picker(n))) => self.project_click(*dialog, n),
                (Overlay::FindInFiles(dialog), Some(Hit::Picker(n))) => self.find_in_files_click(*dialog, n),
                (Overlay::SaveAs(dialog), Some(Hit::Picker(n))) => self.save_as_click(*dialog, n),
                (Overlay::Progress { .. }, Some(Hit::Picker(n))) => {
                    self.overlay = Some(Overlay::Progress { selected: n });
                    Vec::new()
                }
                (Overlay::Context(menu), Some(Hit::Context(cmd))) => {
                    if let Err(reason) = self.check(cmd, &menu.target) {
                        // Refused: the menu stays, its reason in the status
                        // line.
                        let notice = format!("{}: {reason}", cmd.meta().label);
                        self.overlay = Some(Overlay::Context(menu));
                        self.notify_in_list(notice);
                        return Vec::new();
                    }
                    self.invoke(cmd, menu.target)
                }
                (Overlay::Context(menu), Some(Hit::More)) => {
                    if let Some(kind) = menu.kind {
                        self.open_more(menu.target, kind);
                    }
                    Vec::new()
                }
                (overlay, Some(Hit::Choice(key))) => {
                    // A button acts on its release over it.
                    self.overlay = Some(overlay);
                    self.pointing.drag = Some(Drag::Press(key));
                    Vec::new()
                }
                (overlay @ (Overlay::Resize { .. } | Overlay::GlyphCheck { first: true, .. }), _)
                | (overlay, Some(Hit::Overlay | Hit::Picker(_) | Hit::Context(_) | Hit::More)) => {
                    self.overlay = Some(overlay);
                    Vec::new()
                }
                _ => Vec::new(),
            };
        }
        match hit {
            Some(Hit::Commands) => self.menu = Some(Menu::Root { selected: 0 }),
            Some(Hit::Palette) => {
                let target = self.capture();
                self.open_palette(target, None);
            }
            Some(Hit::Layout) => {
                let target = self.capture();
                self.open_layout_menu(target);
            }
            Some(Hit::Restore { group }) => {
                return self.invoke(Cmd::Maximize, Target { item: Item::None, tab: None, group: Some(group) });
            }
            Some(Hit::Tab { group, tab }) => {
                self.set_focus(Point { group, tab: Some(tab) });
                self.pointing.drag = Some(Drag::Tab { tab, from: (x, y), moved: false });
            }
            Some(Hit::TabClose { tab, .. }) => self.pointing.drag = Some(Drag::Close { tab }),
            Some(Hit::Overflow { group, forward }) => self.strips.scroll(&group, forward),
            Some(Hit::Divider(divider)) => self.pointing.drag = Some(Drag::Divider(divider)),
            Some(Hit::View { group, tab }) => self.set_focus(Point { group, tab: Some(tab) }),
            Some(Hit::Content { group }) => self.focus_group(&group),
            Some(Hit::NavRow { group, key }) => {
                self.focus_group(&group);
                // An offer is a button: one click runs it.
                if let Key::Offer(cmd) | Key::Action(.., cmd) = key {
                    let item = crate::tui::app::nav_item(&key);
                    self.select_row(key);
                    return self.invoke(cmd, Target { item, tab: None, group: Some(group) });
                }
                self.select_row(key);
                if double {
                    if matches!(self.nav.selected, Some(Key::Project(..) | Key::Group(..))) {
                        self.pointing.click = None;
                        self.nav.toggle_heading();
                        self.folder_opened();
                        return Vec::new();
                    }
                    let effects = self.navigator_enter();
                    // A double-click opens a file to keep.
                    if let Some(tab) =
                        self.point().tab.filter(|_| matches!(self.focused_resource(), Some(Resource::File { .. })))
                    {
                        self.keep(tab);
                    }
                    return effects;
                }
            }
            Some(Hit::NavPlus { group, key }) => {
                self.focus_group(&group);
                self.select_row(key.clone());
                return self.nav_plus(&key);
            }
            Some(Hit::FocusMode { group }) => {
                self.focus_group(&group);
                return self.invoke(Cmd::ToggleFocusMode, Target { item: Item::None, tab: None, group: Some(group) });
            }
            Some(Hit::NavFilter { group, key, part }) => {
                self.focus_group(&group);
                self.select_row(key.clone());
                if let Key::Filter(workspace, project) = &key {
                    self.nav.choose_filter(workspace, project, part);
                    if part == FilterPart::Name {
                        self.notice = Some("Type to show only files whose name contains it; Esc clears it".into());
                    }
                    self.dirty = true;
                }
            }
            Some(Hit::Presentation { group, tab, presentation }) => {
                self.set_focus(Point { group, tab: Some(tab) });
                match self.switch_unavailable(tab, presentation) {
                    Some(reason) => {
                        self.notice = Some(format!("{}: {reason}", self.presentation_label(tab, presentation)));
                    }
                    None => self.present(tab, presentation),
                }
            }
            Some(Hit::Gone { group, tab, cmd }) => {
                self.set_focus(Point { group, tab: Some(tab) });
                return self.gone_view_command(cmd).unwrap_or_default();
            }
            Some(Hit::Find { tab, part }) => return self.find_click(tab, part),
            Some(Hit::Fallback { tab, part }) => return self.fallback_click(tab, part),
            Some(Hit::Chip { group, tab, chip }) => {
                self.set_focus(Point { group: group.clone(), tab: Some(tab) });
                let item = match self.panels.tab(tab).map(|found| &found.view) {
                    Some(Resource::File { workspace, path }) => {
                        Item::File { workspace: workspace.clone(), path: path.clone() }
                    }
                    _ => return Vec::new(),
                };
                return self.invoke(chip.command(), Target { item, tab: Some(tab), group: Some(group) });
            }
            Some(Hit::AttentionRow { group, index }) => {
                self.focus_group(&group);
                let items = attention::items(&self.workspaces);
                self.panel.choose(&items, index);
                if double && let Some(item) = items.get(index) {
                    self.open_attention(&item.clone());
                }
            }
            Some(Hit::Result { group, tab, row }) => {
                // A click opens the hit, keeping the results tab.
                self.set_focus(Point { group, tab: Some(tab) });
                if let Some(Resource::Results { workspace, project }) =
                    self.panels.tab(tab).map(|found| found.view.clone())
                {
                    self.select_result(&workspace, &project, row);
                    return self.open_result(&workspace, &project, row);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// A click on a command's row in a Ctrl+K category: the command runs
    /// on the menu's target, closing the menu; one that cannot run leaves
    /// the menu open, its reason in the status line.
    fn menu_click(&mut self, cmd: Cmd) -> Vec<Effect> {
        let target = self.capture();
        if let Err(reason) = self.check(cmd, &target) {
            self.notify_in_list(format!("{}: {reason}", cmd.meta().label));
            return Vec::new();
        }
        self.menu = None;
        self.invoke(cmd, target)
    }

    /// Right-click: selects the row, block or tab under the pointer and
    /// focuses its panel, as a click would, then opens context actions for
    /// it, so they act on what was clicked: a tab's on its strip, the text's
    /// in a document, an agent's or shell's in its terminal, an empty
    /// area's elsewhere.
    fn right_click(&mut self, hit: Option<Hit>, x: u16, y: u16) {
        // A row of New agent here or New shell here: its profile's menu.
        if let Some(Hit::Picker(n)) = hit
            && matches!(self.overlay, Some(Overlay::Picker(..)))
        {
            self.picker_profile_menu(Some(n), Some((x, y)));
            return;
        }
        let (target, kind) = match hit {
            Some(Hit::NavRow { group, key } | Hit::NavPlus { group, key } | Hit::NavFilter { group, key, .. }) => {
                self.focus_group(&group);
                self.select_row(key.clone());
                let item = nav_item(&key);
                let tab = self.openable(&item).and_then(|(resource, ..)| self.panels.find(&resource));
                (Target { item, tab, group: Some(group) }, None)
            }
            Some(Hit::AttentionRow { group, index }) => {
                let items = attention::items(&self.workspaces);
                let Some(item) = items.get(index).cloned() else { return };
                self.focus_group(&group);
                self.panel.choose(&items, index);
                let Some(workspace) = self.workspaces.get(item.workspace) else { return };
                let item = Item::Session {
                    workspace: workspace.name.clone(),
                    project: workspace.project_of(&item.session),
                    session: item.session,
                };
                let tab = self.openable(&item).and_then(|(resource, ..)| self.panels.find(&resource));
                (Target { item, tab, group: Some(group) }, None)
            }
            Some(Hit::Result { group, tab, row }) => {
                self.set_focus(Point { group: group.clone(), tab: Some(tab) });
                let Some(Resource::Results { workspace, project }) =
                    self.panels.tab(tab).map(|found| found.view.clone())
                else {
                    return;
                };
                self.select_result(&workspace, &project, row);
                let item = self.result_item(&workspace, &project, row);
                (Target { item, tab: Some(tab), group: Some(group) }, Some(crate::tui::commands::Kind::Result))
            }
            Some(Hit::Doc { tab, row, source }) => {
                let above = self.source_area(tab).map_or(y, |area| area.y);
                let spot = source.map(|(start, scrolled)| Spot {
                    row,
                    column: usize::from(x.saturating_sub(start)) + scrolled,
                    below: usize::from(y.saturating_sub(above)),
                });
                self.document_click(tab, spot);
                let group = self.panels.tab(tab).map(|found| found.group.clone()).unwrap_or_default();
                (self.tab_target(tab, group), None)
            }
            Some(
                Hit::Tab { group, tab }
                | Hit::TabClose { group, tab }
                | Hit::Presentation { tab, group, .. }
                | Hit::Chip { tab, group, .. },
            ) => {
                self.set_focus(Point { group: group.clone(), tab: Some(tab) });
                (self.tab_target(tab, group), Some(crate::tui::commands::Kind::Tab))
            }
            Some(Hit::View { group, tab } | Hit::Gone { group, tab, .. }) => {
                self.set_focus(Point { group: group.clone(), tab: Some(tab) });
                (self.tab_target(tab, group), None)
            }
            Some(Hit::Content { group }) => {
                self.focus_group(&group);
                match self.selected_tab(&group).map(|tab| tab.id) {
                    Some(tab) => (self.tab_target(tab, group), None),
                    None => (Target { item: Item::None, tab: None, group: Some(group) }, None),
                }
            }
            _ => return,
        };
        match kind {
            Some(kind) => self.open_context_as(target, kind, Some((x, y))),
            None => self.open_context(target, Some((x, y))),
        }
    }

    /// The target of a tab: its view's resource.
    pub fn tab_target(&self, tab: u64, group: String) -> Target {
        let resource = self.panels.tab(tab).map(|found| &found.view);
        let item = match resource {
            Some(Resource::Session { workspace, session }) => match Id::new(session) {
                Ok(session) => Item::Session {
                    workspace: workspace.clone(),
                    project: self.workspace(workspace).and_then(|space| space.project_of(&session)),
                    session,
                },
                Err(_) => Item::None,
            },
            Some(Resource::File { workspace, path }) => Item::File { workspace: workspace.clone(), path: path.clone() },
            _ => Item::None,
        };
        Target { item, tab: Some(tab), group: Some(group) }
    }

    /// The wheel over a running program on the alternate screen, which
    /// keeps no history here: the program scrolls. None while its history
    /// view is open or another client has control.
    fn wheel_to_program(&mut self, hit: Option<&Hit>, (x, y): (u16, u16), up: bool) -> Option<Vec<Effect>> {
        if self.overlay.is_some() || self.menu.is_some() {
            return None;
        }
        let (key, rect) = self.terminal_at(hit.cloned())?;
        let term = self.terms.get(&key).filter(|term| term.attach == Attach::Ready && !term.history)?;
        let modes = &term.replica.as_ref().filter(|_| !term.primary())?.screen.modes;
        let index = self.workspaces.iter().position(|space| space.name == key.0)?;
        let space = &self.workspaces[index];
        let session = Id::new(&key.1).ok()?;
        let row = space.row("session", &session).filter(|row| field(row, "state") == Some("running"))?;
        let connection = space.daemon.as_ref().map(|daemon| &daemon.connection_id);
        if !space.live() || terminal::control(Some(row), connection) == terminal::Control::Other {
            return None;
        }
        let bytes = terminal::encode_wheel(up, (x.saturating_sub(rect.x), y.saturating_sub(rect.y)), modes);
        Some(vec![Effect::Link(index, Command::Input { session, bytes })])
    }

    fn scroll(&mut self, hit: Option<Hit>, delta: isize) {
        if let Some(Hit::Scrollbar { scrolls, bar, .. }) = &hit
            && (scrolls.in_overlay() || (self.overlay.is_none() && self.menu.is_none()))
        {
            // The wheel over a bar moves the view, never a selection.
            let offset = bar.extent.offset.saturating_add_signed(delta).min(bar.extent.most());
            self.scroll_to(scrolls, bar, offset);
            return;
        }
        if self.overlay.is_some() || self.menu.is_some() {
            self.scroll_list(hit.as_ref(), delta);
            return;
        }
        match hit {
            Some(Hit::NavRow { .. }) => {
                let entries = self.nav.entries(&self.workspaces, self.look(), self.width);
                self.nav.step(&entries, delta);
            }
            Some(Hit::AttentionRow { .. }) => {
                let items = attention::items(&self.workspaces);
                self.panel.step(&items, delta.signum());
            }
            Some(Hit::Result { tab, .. }) => {
                if let Some(Resource::Results { workspace, project }) =
                    self.panels.tab(tab).map(|found| found.view.clone())
                {
                    self.step_results(&workspace, &project, delta);
                }
            }
            hit @ Some(
                Hit::View { .. } | Hit::Content { .. } | Hit::Doc { .. } | Hit::Presentation { .. } | Hit::Chip { .. },
            ) => {
                if let Some(key) = self.document_at(hit.clone()) {
                    self.scroll_document(&key, delta);
                } else if let Some((key, rect)) = self.terminal_at(hit)
                    && let Some(term) = self.terms.get_mut(&key)
                {
                    // Wheel-up enters the history view; wheel-down past its
                    // end leaves it.
                    term.scroll(i64::try_from(delta).unwrap_or_default(), rect.height);
                    if delta < 0 {
                        term.open_history(rect.height);
                    }
                    if delta > 0 && term.top.is_none() {
                        term.follow();
                    }
                }
            }
            _ => {}
        }
    }

    /// The wheel while a menu, the palette or a dialog is open: over the
    /// Ctrl+K menu, a context menu or the palette it scrolls that list,
    /// as its scrollbar does; Shortcut help scrolls wherever the pointer
    /// is. Nothing behind them moves.
    fn scroll_list(&mut self, hit: Option<&Hit>, delta: isize) {
        if let Some(Overlay::Help { top }) = &mut self.overlay {
            *top = top.saturating_add_signed(delta);
            return;
        }
        let over = matches!(hit, Some(Hit::Overlay | Hit::Menu(_) | Hit::Context(_) | Hit::More | Hit::Picker(_)));
        let scrolls = match (&self.menu, &self.overlay) {
            (Some(_), _) => Scrolls::Menu,
            (None, Some(Overlay::Context(_))) => Scrolls::Context,
            (None, Some(Overlay::Picker(..))) => Scrolls::Picker,
            _ => return,
        };
        // A list that fits draws no bar, and has nothing to scroll.
        let bar = self.hits.iter().rev().find_map(|(_, hit)| match hit {
            Hit::Scrollbar { scrolls: of, bar, .. } if *of == scrolls => Some(*bar),
            _ => None,
        });
        if let Some(bar) = bar.filter(|_| over) {
            let offset = bar.extent.offset.saturating_add_signed(delta).min(bar.extent.most());
            self.scroll_to(&scrolls, &bar, offset);
        }
    }

    /// The horizontal wheel: it scrolls sideways the bar under the
    /// pointer, or the view under it that scrolls sideways: Review, a
    /// document (in Preview, the block under the pointer) or a terminal.
    fn sideways(&mut self, hit: Option<Hit>, delta: isize) {
        let open = self.overlay.is_some() || self.menu.is_some();
        if let Some(Hit::Scrollbar { scrolls, bar, .. }) = &hit
            && bar.axis == Axis::Horizontal
            && (scrolls.in_overlay() || !open)
        {
            let offset = bar.extent.offset.saturating_add_signed(delta).min(bar.extent.most());
            self.scroll_to(scrolls, bar, offset);
            return;
        }
        if let Some(Overlay::Review { left, .. }) = &mut self.overlay {
            // Drawing keeps it within the widest line.
            *left = left.saturating_add_signed(delta);
            return;
        }
        if open {
            return;
        }
        if let Some(key) = self.document_at(hit.clone()) {
            let row = match hit {
                Some(Hit::Doc { row, .. }) => Some(row),
                _ => None,
            };
            self.scroll_document_sideways(&key, row, delta);
        } else if let Some((key, rect)) = self.terminal_at(hit)
            && let Some(term) = self.terms.get_mut(&key)
        {
            term.pan(i64::try_from(delta).unwrap_or_default(), rect.width);
        }
    }

    /// Scrolls what a scrollbar scrolls, along the bar, so that its view
    /// starts at `offset`. A list that keeps its selection in view moves a
    /// selection scrolled out to the nearest row still shown.
    fn scroll_to(&mut self, scrolls: &Scrolls, bar: &Bar, offset: usize) {
        let view = bar.extent.view;
        let across = bar.axis == Axis::Horizontal;
        match scrolls {
            Scrolls::Document(tab) => {
                let Some(resource) = self.panels.tab(*tab).map(|found| found.view.clone()) else { return };
                let presentation = self.presentation_of(&resource);
                if let Resource::File { workspace, path } = resource
                    && let Some(doc) = self.documents_mut().get_mut(&(workspace, path))
                {
                    if across {
                        doc.set_sideways(presentation, offset);
                    } else {
                        doc.set_scroll(presentation, offset);
                    }
                }
            }
            Scrolls::Block(tab, block) => {
                if let Some(Resource::File { workspace, path }) = self.panels.tab(*tab).map(|found| found.view.clone())
                    && let Some(doc) = self.documents_mut().get_mut(&(workspace, path))
                {
                    doc.block_hscroll.insert(*block, offset);
                }
            }
            Scrolls::Terminal(tab) => {
                let Some(Resource::Session { workspace, session }) = self.panels.tab(*tab).map(|found| &found.view)
                else {
                    return;
                };
                let key = (workspace.clone(), session.clone());
                if let Some(term) = self.terms.get_mut(&key) {
                    let view = u16::try_from(view).unwrap_or(u16::MAX);
                    if across {
                        term.pan_to(offset, view);
                    } else if term.history {
                        term.scroll_to(offset, view);
                    } else {
                        term.scroll_screen_to(offset, view);
                    }
                }
            }
            _ if across => {
                if let (Scrolls::Review, Some(Overlay::Review { left, .. })) = (scrolls, &mut self.overlay) {
                    *left = offset;
                }
            }
            Scrolls::Navigator => {
                let entries = self.nav.entries(&self.workspaces, self.look(), self.nav_width());
                self.nav.scroll_to(&entries, offset, view);
            }
            Scrolls::Results(tab) => self.scroll_results(*tab, offset, view),
            Scrolls::Attention => {
                let items = attention::items(&self.workspaces);
                self.panel.scroll_to(&items, offset, view);
            }
            Scrolls::Menu => {
                if let Some(menu) = &mut self.menu {
                    menu.scroll_to(offset, view);
                }
            }
            Scrolls::Context => {
                if let Some(Overlay::Context(menu)) = &mut self.overlay {
                    menu.scroll_to(offset, view);
                }
            }
            Scrolls::Picker => {
                if let Some(Overlay::Picker(picker, _)) = &mut self.overlay {
                    picker.scroll_to(offset, view);
                }
            }
            Scrolls::Browser => {
                let count = match &self.overlay {
                    Some(Overlay::Entry(dialog)) => self.browser_rows(dialog).len(),
                    Some(Overlay::SaveAs(dialog)) => self.save_as_rows(dialog).len(),
                    _ => 0,
                };
                match &mut self.overlay {
                    Some(Overlay::Entry(dialog)) => {
                        if let Some(browser) = &mut dialog.browser {
                            browser.scroll_to(offset, view, count);
                        }
                    }
                    Some(Overlay::SaveAs(dialog)) => dialog.browser.scroll_to(offset, view, count),
                    _ => {}
                }
            }
            Scrolls::Review => {
                if let Some(Overlay::Review { top, .. }) = &mut self.overlay {
                    *top = offset;
                }
            }
        }
    }

    /// Draws a scrollbar on `ground` and records its track and thumb: the
    /// thumb accent-filled when `focused`, lit under the pointer or while
    /// it is held.
    pub(in crate::tui) fn draw_bar(
        &mut self,
        buf: &mut ratatui::buffer::Buffer,
        bar: Bar,
        scrolls: Scrolls,
        (focused, ground): (bool, crate::tui::style::Role),
    ) {
        let held = matches!(&self.pointing.drag, Some(Drag::Thumb { scrolls: held, bar: was, .. })
            if *held == scrolls && was.axis == bar.axis);
        let pointer = if scrolls.in_overlay() { self.pointing.pointer } else { self.hover_point() };
        let lit = held || pointer.is_some_and(|at| bar.on_thumb(at));
        crate::tui::scrollbar::draw(buf, &bar, (focused, lit), ground, (self.styles(), self.glyphs().set()));
        self.hits.push((bar.track, Hit::Scrollbar { scrolls: scrolls.clone(), bar, thumb: false }));
        self.hits.push((bar.thumb_rect(), Hit::Scrollbar { scrolls, bar, thumb: true }));
    }

    /// A command as a menu row names it: its label, and why it cannot run
    /// on `target` when it cannot.
    /// What the status line says for a command's row: why it cannot run
    /// on `target` now, else its description.
    fn command_said(&self, cmd: Cmd, target: &Target) -> String {
        self.check(cmd, target).err().unwrap_or_else(|| cmd.meta().about.to_string())
    }

    /// `said` for a menu's row, after the row's whole label when the row
    /// as last drawn cut it to end in `…`.
    fn row_said(&self, hit: &Hit, text: &menus::RowText, said: String) -> String {
        let cut = self.hit_rect(hit).is_some_and(|rect| text.cut(usize::from(rect.width), self.glyphs.set()));
        if cut { format!("{}: {said}", text.label) } else { said }
    }

    /// The cells a terminal tab's screen is drawn in, while it has one.
    fn terminal_area(&self, tab: u64) -> Option<Rect> {
        let resource = self.panels.tab(tab)?.view.clone();
        let Resource::Session { workspace, session } = &resource else { return None };
        self.terms.get(&(workspace.clone(), session.clone()))?.replica.as_ref()?;
        self.terminal_view(&resource)
    }

    /// A terminal tab's terminal, to change.
    fn terminal_of(&mut self, tab: u64) -> Option<&mut crate::tui::terminal::Term> {
        let Resource::Session { workspace, session } = self.panels.tab(tab)?.view.clone() else { return None };
        self.terms.get_mut(&(workspace, session))
    }

    /// The terminal under the pointer and the cells its screen is drawn
    /// in: scrolling it moves no focus.
    fn terminal_at(&self, hit: Option<Hit>) -> Option<((String, String), Rect)> {
        let resource = match hit? {
            Hit::View { tab, .. } => self.panels.tab(tab)?.view.clone(),
            Hit::Content { group } => self.selected_tab(&group)?.view.clone(),
            _ => return None,
        };
        let rect = self.terminal_view(&resource)?;
        match resource {
            Resource::Session { workspace, session } => Some(((workspace, session), rect)),
            _ => None,
        }
    }
}
