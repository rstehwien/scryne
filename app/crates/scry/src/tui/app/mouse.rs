//! Mouse handling: clicks and double clicks, right clicks, drags of tabs
//! and dividers, the wheel, and the pointer's place for hover.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use scryne_protocol::types::Id;

use super::{App, Effect, Overlay, Point, nav_item, plain};
use crate::tui::attention;
use crate::tui::commands::{Cmd, Item, Target};
use crate::tui::document::Presentation;
use crate::tui::layout::Divider;
use crate::tui::menus::{Menu, Row};
use crate::tui::navigator::Key;
use crate::tui::panels::Resource;

/// What a screen cell holds for the mouse, recorded while drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab {
        group: String,
        tab: u64,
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
    AttentionRow {
        group: String,
        index: usize,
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
    /// Inside an overlay, on nothing that acts.
    Overlay,
    /// The status line's buttons.
    Commands,
    Palette,
    /// A dialog's choice button, by its key; `\n` is Enter, `\u{1b}` Escape.
    Choice(char),
    /// A row of a document: a Preview row, or a Source line with the
    /// screen column its first shown cell is at and the cells scrolled off.
    Doc {
        tab: u64,
        row: usize,
        source: Option<(u16, usize)>,
    },
}

/// A mouse drag in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    Tab { tab: u64, moved: bool },
    Divider(Divider),
}

/// Where a dragged tab would go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drop {
    Move(String),
    Split { group: String, right: bool },
}

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// What only mouse handling changes.
#[derive(Default)]
pub(super) struct Pointing {
    /// The last left press, for double clicks.
    click: Option<(Instant, u16, u16)>,
    drag: Option<Drag>,
    drop: Option<Drop>,
    /// Where the mouse pointer was last reported, for hover.
    pointer: Option<(u16, u16)>,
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

    /// Where the mouse pointer was last reported, for hover.
    pub(in crate::tui) fn pointer(&self) -> Option<(u16, u16)> {
        self.pointing.pointer
    }

    /// The topmost recorded hit at a cell.
    pub fn hit_at(&self, x: u16, y: u16) -> Option<Hit> {
        self.hits.iter().rev().find(|(rect, _)| rect.contains((x, y).into())).map(|(_, hit)| hit.clone())
    }

    /// Where a tab dropped at a cell would go: a group's right or bottom
    /// quarter splits it; elsewhere the tab moves into it.
    pub fn drop_at(&self, tab: u64, x: u16, y: u16) -> Option<Drop> {
        let (group, rect) = self.arranged.groups.iter().find(|(_, rect)| rect.contains((x, y).into()))?;
        let from = self.panels.tab(tab)?.group.clone();
        if x >= rect.x + rect.width * 3 / 4 {
            Some(Drop::Split { group: group.clone(), right: true })
        } else if y >= rect.y + rect.height * 3 / 4 {
            Some(Drop::Split { group: group.clone(), right: false })
        } else if *group == from {
            None
        } else {
            Some(Drop::Move(group.clone()))
        }
    }

    /// Handles a mouse event.
    pub fn mouse(&mut self, event: MouseEvent) -> Vec<Effect> {
        let mut effects = self.mouse_inner(event);
        self.preview_theme();
        if self.take_dirty() {
            effects.push(Effect::Persist);
        }
        effects
    }

    fn mouse_inner(&mut self, event: MouseEvent) -> Vec<Effect> {
        let (x, y) = (event.column, event.row);
        self.pointing.pointer = Some((x, y));
        let hit = self.hit_at(x, y);
        match event.kind {
            MouseEventKind::Down(MouseButton::Left)
                if self.overlay.is_none()
                    && self.menu.is_none()
                    && let Some(Hit::Doc { tab, row, source }) = hit.clone() =>
            {
                let column = source.map(|(start, scrolled)| usize::from(x.saturating_sub(start)) + scrolled);
                self.document_click(tab, row, column);
                Vec::new()
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let double = self.pointing.click.is_some_and(|(at, cx, cy)| {
                    (cx, cy) == (x, y) && self.now.saturating_duration_since(at) <= DOUBLE_CLICK
                });
                self.pointing.click = Some((self.now, x, y));
                self.left_click(hit, double)
            }
            MouseEventKind::Down(MouseButton::Right) => {
                self.menu = None;
                self.right_click(hit, x, y);
                Vec::new()
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                match self.pointing.drag.clone() {
                    Some(Drag::Tab { tab, .. }) => {
                        self.pointing.drag = Some(Drag::Tab { tab, moved: true });
                        self.pointing.drop = self.drop_at(tab, x, y);
                    }
                    Some(Drag::Divider(divider)) => {
                        // The divider follows the pointer: the first child
                        // ends just before it.
                        let at = if divider.row { x } else { y };
                        self.live.resize(&divider, at.saturating_sub(divider.start));
                        self.rearrange();
                    }
                    None => {}
                }
                Vec::new()
            }
            MouseEventKind::Up(MouseButton::Left) => {
                match self.pointing.drag.take() {
                    Some(Drag::Tab { tab, moved: true }) => match self.pointing.drop.take() {
                        Some(Drop::Move(group)) => self.move_tab(tab, &group),
                        Some(Drop::Split { group, right }) => self.split_into(tab, &group, right),
                        None => {}
                    },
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
                self.scroll(hit, delta);
                Vec::new()
            }
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
                if let Some((key, rect)) = self.terminal_at(hit) {
                    let delta = if event.kind == MouseEventKind::ScrollLeft { -4 } else { 4 };
                    if let Some(term) = self.terms.get_mut(&key) {
                        term.pan(delta, rect.width);
                    }
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn left_click(&mut self, hit: Option<Hit>, double: bool) -> Vec<Effect> {
        if let Some(menu) = self.menu {
            self.menu = None;
            return match hit {
                Some(Hit::Menu(Row::Palette)) => {
                    let target = self.capture();
                    self.open_palette(target, None);
                    Vec::new()
                }
                Some(Hit::Menu(Row::Category(index))) => {
                    self.menu =
                        Some(Menu::Category { category: crate::tui::commands::Category::ALL[index], selected: 0 });
                    Vec::new()
                }
                Some(Hit::Menu(Row::Command(cmd))) => {
                    let mut menu = menu;
                    self.menu_key(&mut menu, plain(KeyCode::Char(cmd.meta().key)))
                }
                _ => Vec::new(),
            };
        }
        if let Some(overlay) = self.overlay.take() {
            return match (overlay, hit) {
                (Overlay::Picker(mut picker, target), Some(Hit::Picker(n))) => {
                    picker.select(n);
                    self.choose(*picker, target)
                }
                (Overlay::Entry(dialog), Some(Hit::Picker(n))) => self.entry_click(*dialog, n),
                (Overlay::Progress { .. }, Some(Hit::Picker(n))) => {
                    self.overlay = Some(Overlay::Progress { selected: n });
                    Vec::new()
                }
                (Overlay::Context(menu), Some(Hit::Context(cmd))) => {
                    if let Err(reason) = self.check(cmd, &menu.target) {
                        // Refused: the menu stays, its reason beside the entry.
                        self.notice = Some(format!("{}: {reason}", cmd.meta().label));
                        self.overlay = Some(Overlay::Context(menu));
                        return Vec::new();
                    }
                    self.invoke(cmd, menu.target)
                }
                (overlay, Some(Hit::Choice(key))) => {
                    let code = match key {
                        '\n' => KeyCode::Enter,
                        '\u{1b}' => KeyCode::Esc,
                        key => KeyCode::Char(key),
                    };
                    self.overlay_key(overlay, plain(code))
                }
                (overlay @ (Overlay::Resize { .. } | Overlay::GlyphCheck { first: true, .. }), _)
                | (overlay, Some(Hit::Overlay | Hit::Picker(_) | Hit::Context(_))) => {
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
            Some(Hit::Tab { group, tab }) => {
                self.set_focus(Point { group, tab: Some(tab) });
                self.pointing.drag = Some(Drag::Tab { tab, moved: false });
            }
            Some(Hit::Divider(divider)) => self.pointing.drag = Some(Drag::Divider(divider)),
            Some(Hit::View { group, tab }) => self.set_focus(Point { group, tab: Some(tab) }),
            Some(Hit::Content { group }) => self.focus_group(&group),
            Some(Hit::NavRow { group, key }) => {
                self.focus_group(&group);
                self.select_row(key);
                if double {
                    self.navigator_enter();
                    // A double-click opens a file to keep.
                    if let Some(tab) =
                        self.point().tab.filter(|_| matches!(self.focused_resource(), Some(Resource::File { .. })))
                    {
                        self.keep(tab);
                    }
                }
            }
            Some(Hit::Presentation { group, tab, presentation }) => {
                self.set_focus(Point { group, tab: Some(tab) });
                match self.switch_unavailable(tab, presentation) {
                    Some(reason) => self.notice = Some(format!("{}: {reason}", presentation.label())),
                    None => self.present(tab, presentation),
                }
            }
            Some(Hit::AttentionRow { group, index }) => {
                self.focus_group(&group);
                let items = attention::items(&self.workspaces);
                self.panel.choose(&items, index);
                if double && let Some(item) = items.get(index) {
                    self.open_attention(&item.clone());
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Right-click: selects the row or block under the pointer, as a click
    /// would, then opens context actions for it, so they act on what was
    /// clicked. Elsewhere, context actions for the tab or group.
    fn right_click(&mut self, hit: Option<Hit>, x: u16, y: u16) {
        let target = match hit {
            Some(Hit::NavRow { group, key }) => {
                self.focus_group(&group);
                self.select_row(key.clone());
                let item = nav_item(&key);
                let tab = self.openable(&item).and_then(|(resource, ..)| self.panels.find(&resource));
                Target { item, tab, group: Some(group) }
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
                Target { item, tab, group: Some(group) }
            }
            Some(Hit::Doc { tab, row, source }) => {
                let column = source.map(|(start, scrolled)| usize::from(x.saturating_sub(start)) + scrolled);
                self.document_click(tab, row, column);
                let group = self.panels.tab(tab).map(|found| found.group.clone()).unwrap_or_default();
                self.tab_target(tab, group)
            }
            Some(Hit::Tab { group, tab } | Hit::View { group, tab } | Hit::Presentation { tab, group, .. }) => {
                self.tab_target(tab, group)
            }
            Some(Hit::Content { group }) => match self.selected_tab(&group).map(|tab| tab.id) {
                Some(tab) => self.tab_target(tab, group),
                None => Target { item: Item::None, tab: None, group: Some(group) },
            },
            _ => return,
        };
        self.open_context(target, Some((x, y)));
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

    fn scroll(&mut self, hit: Option<Hit>, delta: isize) {
        match (&mut self.overlay, hit) {
            (Some(Overlay::Picker(picker, _)), _) => picker.step(delta),
            (Some(Overlay::Help { top }), _) => *top = top.saturating_add_signed(delta),
            (None, Some(Hit::NavRow { .. })) => {
                let entries = self.nav.entries(&self.workspaces, self.look(), self.width);
                self.nav.step(&entries, delta);
            }
            (None, Some(Hit::AttentionRow { .. })) => {
                let items = attention::items(&self.workspaces);
                self.panel.step(&items, delta.signum());
            }
            (None, hit @ Some(Hit::View { .. } | Hit::Content { .. } | Hit::Doc { .. } | Hit::Presentation { .. })) => {
                if let Some(key) = self.document_at(hit.clone()) {
                    self.scroll_document(&key, delta);
                } else if let Some((key, rect)) = self.terminal_at(hit)
                    && let Some(term) = self.terms.get_mut(&key)
                {
                    // Wheel-up enters the history view; wheel-down past its
                    // end leaves it.
                    if delta < 0 {
                        term.history = true;
                    }
                    term.scroll(i64::try_from(delta).unwrap_or_default(), rect.height);
                    if delta > 0 && term.top.is_none() {
                        term.history = false;
                    }
                }
            }
            _ => {}
        }
    }

    /// The terminal under the pointer and its view: scrolling it moves no focus.
    fn terminal_at(&self, hit: Option<Hit>) -> Option<((String, String), Rect)> {
        let resource = match hit? {
            Hit::View { tab, .. } => self.panels.tab(tab)?.view.clone(),
            Hit::Content { group } => self.selected_tab(&group)?.view.clone(),
            _ => return None,
        };
        let rect = self.pane(&resource)?;
        match resource {
            Resource::Session { workspace, session } => Some(((workspace, session), rect)),
            _ => None,
        }
    }
}
