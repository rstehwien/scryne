//! The dock's appearance: the Kit `DockSkin`, plus an overflow menu on every
//! tab bar that lists all of the group's tabs with their detail.
//!
//! The Kit dock's tab bar only scrolls when it is crowded (`TabBar::menu` is
//! not enabled in `dock/tab_panel.rs`, and the Kit overflow menu would list
//! tab labels only, which dock tabs do not set). Rather than re-implement the
//! skin's tab bar, `ScryneSkin` delegates every hook to `DockSkin` and wraps
//! the tab bar it returns with one more control.

use std::{rc::Rc, sync::Arc};

use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    dock::{
        BasePanelView, DockArea, DockAreaRenderer, DockContext, DockSkin, DropIndicator, NodeId, PanelState,
        PanelStyle, TabGroupContext, TabGroupRenderer,
    },
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Along, Anchor, AnyElement, AnyView, App, AppContext, Axis, Div, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::{
    LAYOUT_VERSION, PanelEntity, badges,
    folders::{display_path, folder_of},
    projects::Projects,
    splits,
};
use crate::{
    panels::{PanelKind, tab::TabFilter},
    sessions::identity,
};

const DOCK_AREA_ID: &str = "scryne-main";

/// Build the workspace dock area wearing [`ScryneSkin`]. The returned
/// `DockSkin` handle changes the Kit skin's settings.
pub(super) fn dock_area(window: &mut Window, cx: &mut App) -> (Entity<DockArea>, Rc<DockSkin>) {
    let mut skin = None;
    let area = cx.new(|cx| {
        let inner = DockSkin::new(cx);
        skin = Some(inner.clone());
        DockArea::new(DOCK_AREA_ID, Some(LAYOUT_VERSION), window, cx).with_renderer(Rc::new(ScryneSkin { inner }))
    });
    let skin = skin.expect("DockSkin is built inside the constructor");
    skin.set_close_button_visible(true, cx);
    // A one-panel group otherwise gets the Kit's plain title bar, whose only
    // close control is inside the "…" menu. A tab bar keeps the X in place.
    skin.set_panel_style(PanelStyle::TabBar, cx);
    (area, skin)
}

struct ScryneSkin {
    inner: Rc<DockSkin>,
}

impl DockAreaRenderer for ScryneSkin {
    fn frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.inner.frame(window, cx)
    }

    /// Measured for the Inbox's height (spec 010 R5.2): the pointer over
    /// the split, and its extent.
    fn split_frame(&self, node: NodeId, axis: Axis, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.inner
            .split_frame(node, axis, window, cx)
            .on_hover(move |hovered, window, cx| splits::set_hovered(node, *hovered, window, cx))
            .on_prepaint(move |bounds, window, cx| splits::set_extent(node, bounds.size.along(axis), window, cx))
    }

    fn center_frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.inner.center_frame(window, cx)
    }

    fn render_split_handle(
        &self,
        handle: &gpui_kit::base::ResizeHandleContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.inner.render_split_handle(handle, window, cx)
    }

    fn render_dock(&self, dock: &DockContext, content: AnyElement, window: &mut Window, cx: &mut App) -> AnyElement {
        self.inner.render_dock(dock, content, window, cx)
    }

    fn build_placeholder(
        &self,
        state: &PanelState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Arc<dyn BasePanelView>> {
        self.inner.build_placeholder(state, window, cx)
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(OverflowTabs { inner: self.inner.tab_group_renderer() })
    }
}

/// The Kit tab group skin with an "all tabs" menu after the tab bar.
struct OverflowTabs {
    inner: Rc<dyn TabGroupRenderer>,
}

impl TabGroupRenderer for OverflowTabs {
    /// Measured, with the content frame, for the tab bar's height (spec
    /// 010 R5.2).
    fn frame(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let node = group.node();
        self.inner
            .frame(group, window, cx)
            .on_prepaint(move |bounds, _, cx| splits::set_group(node, Some(bounds.size.height), None, cx))
    }

    fn content_frame(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let node = group.node();
        self.inner
            .content_frame(group, window, cx)
            .on_prepaint(move |bounds, _, cx| splits::set_group(node, None, Some(bounds.size.height), cx))
    }

    fn render_tab_bar(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> AnyElement {
        // A group standing in for its hidden tabs has no tab bar (spec 008 R4.5).
        if stand_in(group, cx).is_some() {
            return div().into_any_element();
        }
        let bar = self.inner.render_tab_bar(group, window, cx);
        let visible = group.panels().iter().filter(|panel| panel.visible(cx)).count();
        if visible < 2 || group.is_collapsed() {
            return bar;
        }
        let theme = cx.theme();
        h_flex()
            .w_full()
            .flex_none()
            .items_stretch()
            .child(div().flex_1().min_w_0().overflow_hidden().child(bar))
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .px_1()
                    .border_l_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.tokens.tab_bar)
                    .child(overflow_button(group, visible)),
            )
            .into_any_element()
    }

    fn render_active_panel(
        &self,
        panel: AnyView,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        match stand_in(group, cx) {
            Some(project) => nothing_open(project, cx),
            None => self.inner.render_active_panel(panel, group, window, cx),
        }
    }

    fn render_drop_indicator(&self, indicator: DropIndicator, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        self.inner.render_drop_indicator(indicator, window, cx)
    }

    fn render_empty(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        self.inner.render_empty(group, window, cx)
    }
}

/// The project name to show when every tab of `group` is hidden by focus
/// mode: the dock then draws only the tab standing in for them.
fn stand_in(group: &TabGroupContext, cx: &App) -> Option<SharedString> {
    let mut visible = group.panels().iter().filter(|panel| panel.visible(cx));
    let only = visible.next()?;
    if visible.next().is_some() {
        return None;
    }
    let key = PanelEntity::from_view(only.view())?.key(cx);
    TabFilter::stand_in(&key, cx)
}

/// What a group whose tabs are all hidden shows (spec 008 R4.5).
fn nothing_open(project: SharedString, cx: &App) -> AnyElement {
    let theme = cx.theme();
    v_flex()
        .id("focus-nothing-open")
        .size_full()
        .items_center()
        .justify_center()
        .gap_1()
        .bg(theme.background)
        .child(div().font_weight(FontWeight::SEMIBOLD).child(project))
        .child(div().text_sm().text_color(theme.muted_foreground).child("Nothing open here"))
        .into_any_element()
}

/// What a tab row in the menu shows.
struct TabRow {
    ix: usize,
    kind: Option<PanelKind>,
    label: SharedString,
    detail: SharedString,
    /// A session's panel: its key, icon, tint and status.
    session: Option<SessionRow>,
    selected: bool,
}

struct SessionRow {
    key: SharedString,
    icon: Arc<[u8]>,
    tint: Option<Hsla>,
    badge: Option<badges::Badge>,
    style: badges::TitleStyle,
}

fn tab_rows(group: &TabGroupContext, cx: &App) -> Vec<TabRow> {
    let active = group.active_panel().map(|panel| panel.panel_id(cx));
    let folders = Projects::paths(cx);
    group
        .panels()
        .iter()
        .enumerate()
        .filter(|(_, panel)| panel.visible(cx))
        .map(|(ix, panel)| {
            let entity = PanelEntity::from_view(panel.view());
            let (kind, label, detail) = match &entity {
                Some(entity) => (Some(entity.kind()), entity.label(cx), entity.detail(cx)),
                None => (None, panel.panel_name(cx).into(), SharedString::default()),
            };
            let session = match &entity {
                Some(PanelEntity::Terminal(panel)) => {
                    let session = panel.read(cx).session().read(cx);
                    let (status, unread) = (session.status().status(), session.status().unread());
                    Some(SessionRow {
                        key: session.key(),
                        icon: session.icon_source().svg().into(),
                        tint: identity::tint(&session.spec),
                        badge: badges::badge(status, unread),
                        style: badges::title_style(status, unread),
                    })
                }
                _ => None,
            };
            TabRow {
                ix,
                kind,
                label,
                detail: relative_detail(&detail, &folders),
                session,
                selected: Some(panel.panel_id(cx)) == active,
            }
        })
        .collect()
}

/// Show paths under the workspace root relative to it.
/// `detail` as the workspace shows a path: relative to its folder (see
/// [`display_path`]) when it is a path in one, else unchanged.
pub(crate) fn relative_detail(detail: &str, folders: &[std::path::PathBuf]) -> SharedString {
    let path = std::path::Path::new(detail);
    match folder_of(path, folders) {
        Some(_) => display_path(path, folders).into(),
        None => detail.to_string().into(),
    }
}

pub(crate) fn kind_icon(kind: Option<PanelKind>) -> IconName {
    match kind {
        Some(PanelKind::Terminal) => IconName::SquareTerminal,
        Some(PanelKind::File) => IconName::FileText,
        Some(PanelKind::Explorer) => IconName::FolderOpen,
        Some(PanelKind::Inbox) => IconName::Bell,
        Some(PanelKind::Browser) => IconName::Globe,
        None => IconName::TriangleAlert,
    }
}

fn overflow_button(group: &TabGroupContext, count: usize) -> impl IntoElement {
    let group = group.clone();
    Button::new(("tab-overflow", group.node().as_u64()))
        .icon(IconName::ChevronDown)
        .xsmall()
        .ghost()
        .tab_stop(false)
        .tooltip(format!("All {count} tabs"))
        .dropdown_menu(move |menu, _, cx| {
            let rows = tab_rows(&group, cx);
            let mut menu = menu.min_w(px(280.)).max_w(px(440.)).max_h(px(460.)).scrollable(true);
            for row in rows {
                let group = group.clone();
                let ix = row.ix;
                let item =
                    PopupMenuItem::element(move |_, cx| tab_row_element(&row, cx)).on_click(move |_, window, cx| {
                        group.select_tab(ix, window, cx);
                        if let Some(panel) = group.panels().get(ix) {
                            panel.focus_handle(cx).focus(window, cx);
                        }
                    });
                menu = menu.item(item);
            }
            menu
        })
        .anchor(Anchor::TopRight)
}

fn tab_row_element(row: &TabRow, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let style = row.session.as_ref().map(|session| session.style);
    h_flex()
        .w_full()
        .gap_2()
        .py_0p5()
        .child(match &row.session {
            Some(session) => {
                badges::icon_with_badge("menu", &session.key, &session.icon, session.tint, session.badge, cx)
                    .into_any_element()
            }
            None => Icon::new(kind_icon(row.kind)).size_3p5().text_color(theme.muted_foreground).into_any_element(),
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .truncate()
                        .when(row.selected || style.is_some_and(|style| style.semibold), |this| {
                            this.font_weight(FontWeight::SEMIBOLD)
                        })
                        .when(row.selected, |this| this.text_color(theme.primary))
                        .when(style.is_some_and(|style| style.dimmed) && !row.selected, |this| {
                            this.text_color(theme.muted_foreground)
                        })
                        .child(row.label.clone()),
                )
                .when(!row.detail.is_empty(), |this| {
                    this.child(div().text_xs().truncate().text_color(theme.muted_foreground).child(row.detail.clone()))
                }),
        )
        .into_any_element()
}
