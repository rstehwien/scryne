//! What every Scryne tab draws around its title: its own close button and
//! the tab menu (spec 008 R2, R3), and which tabs focus mode hides (R4).
//!
//! Scryne draws the X because the Kit dock's closes at once, with no way to
//! ask about an unsaved file first; a panel with this X tells the dock it is
//! not closable, so the dock draws none of its own.

use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    menu::{ContextMenuExt as _, PopupMenu},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Div, Global, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString, Stateful, Styled,
    Window, px,
};
use std::collections::{HashMap, HashSet};

use crate::workspace::{self, projects::ProjectId};

pub const PIN_SVG: &[u8] = include_bytes!("../../assets/icons/tabs/pin.svg");
pub const FOCUS_SVG: &[u8] = include_bytes!("../../assets/icons/tabs/focus.svg");

/// What the layout keeps of a tab beyond its panel's own state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabFlags {
    /// The preview tab of its group (spec 008 R1): italic, and replaced by
    /// the next single click.
    pub preview: bool,
    /// Shown in every project in focus mode (R4.4), with a pin icon.
    pub pinned: bool,
}

impl TabFlags {
    /// The flags a panel's saved JSON carries.
    pub fn from_layout(info: &serde_json::Value) -> Self {
        let flag = |name: &str| info.get(name).and_then(serde_json::Value::as_bool).unwrap_or(false);
        Self { preview: flag("preview"), pinned: flag("pinned") }
    }

    /// Add the flags to a panel's saved JSON.
    pub fn to_layout(self, info: &mut serde_json::Value) {
        let Some(object) = info.as_object_mut() else { return };
        for (name, on) in [("preview", self.preview), ("pinned", self.pinned)] {
            if on {
                object.insert(name.into(), true.into());
            }
        }
    }
}

/// What focus mode hides (R4), as the workspace last worked it out: the
/// panels read it for `Panel::visible`, the dock skin for the placeholder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabFilter {
    /// Focus mode is on.
    pub on: bool,
    /// The current project (R4.3).
    pub current: Option<ProjectId>,
    /// Tabs focus mode hides.
    pub hidden: HashSet<SharedString>,
    /// One hidden tab per group whose tabs are all hidden. The dock keeps it
    /// so the group keeps its place, and draws the placeholder (R4.5), with
    /// the project's name, in place of it.
    pub stand_ins: HashMap<SharedString, SharedString>,
}

impl Global for TabFilter {}

impl TabFilter {
    pub fn get(cx: &App) -> Option<&Self> {
        cx.try_global::<Self>()
    }

    /// Whether focus mode shows the tab `key`.
    pub fn shows(key: &str, cx: &App) -> bool {
        Self::get(cx).is_none_or(|filter| !filter.hidden.contains(key))
    }

    /// What `Panel::visible` answers for `key`: shown, or a stand-in.
    pub fn visible(key: &str, cx: &App) -> bool {
        Self::get(cx).is_none_or(|filter| !filter.hidden.contains(key) || filter.stand_ins.contains_key(key))
    }

    /// The project name the placeholder standing in for `key` shows.
    pub fn stand_in(key: &str, cx: &App) -> Option<SharedString> {
        Self::get(cx)?.stand_ins.get(key).cloned()
    }

    /// The current project, while focus mode is on.
    pub fn focused_project(cx: &App) -> Option<ProjectId> {
        Self::get(cx).filter(|filter| filter.on).and_then(|filter| filter.current)
    }
}

/// A tab's flags changed: the layout saves them.
pub fn flags_changed(cx: &mut App) {
    // Deferred: the change may come from inside a workspace update.
    cx.defer(|cx| {
        for (_, workspace) in workspace::workspaces(cx) {
            workspace.update(cx, |workspace, cx| {
                workspace.refresh_filter(cx);
                workspace.schedule_save(cx);
            });
        }
    });
}

/// `title` with the tab menu on right-click, and with a close button when
/// `close`. `extra` adds the panel's own items ahead of the tab menu's. A
/// preview's title is in italics, and a double click keeps it open. A
/// pinned tab has a pin icon.
pub fn chrome(
    key: SharedString,
    title: Stateful<Div>,
    flags: TabFlags,
    close: bool,
    extra: impl Fn(PopupMenu, &mut Window, &mut App) -> PopupMenu + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let button = close.then(|| {
        let key = key.clone();
        Button::new(SharedString::from(format!("tab-close-{key}")))
            .icon(IconName::Close)
            .xsmall()
            // As the Kit tab's X: a stronger surface on hover, none at rest.
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(theme.secondary_foreground)
                    .hover(*theme.tokens.secondary_hover)
                    .active(*theme.tokens.secondary_active),
            )
            .mr(-px(6.))
            .tab_stop(false)
            .on_click(move |_, window, cx| {
                // Not also a click on the tab, which would select it.
                cx.stop_propagation();
                let key = key.clone();
                workspace::update_workspace(window, cx, |ws, window, cx| ws.close_tabs(vec![key], window, cx));
            })
    });
    let keep = key.clone();
    title
        .when(flags.preview, |this| {
            this.italic().on_mouse_down(MouseButton::Left, move |event, window, cx| {
                if event.click_count == 2 {
                    let key = keep.clone();
                    workspace::update_workspace(window, cx, |ws, _, cx| ws.keep_open(&key, cx));
                }
            })
        })
        .when(flags.pinned, |this| {
            this.child(Icon::default().data(PIN_SVG).xsmall().text_color(theme.muted_foreground))
        })
        .children(button)
        .context_menu(move |menu, window, cx| {
            let menu = extra(menu, window, cx);
            let Some(workspace) = workspace::workspace_in(window, cx) else { return menu };
            let menu = if menu.is_empty() { menu } else { menu.separator() };
            workspace.read(cx).tab_menu(&key, menu, cx)
        })
}

/// No items of the panel's own.
pub fn no_items(menu: PopupMenu, _: &mut Window, _: &mut App) -> PopupMenu {
    menu
}
