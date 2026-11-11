//! The Inbox: one place for what needs the owner. Until agent status
//! arrives it is a placeholder that holds its slot in the layout.

use gpui_kit::component::{
    ActiveTheme as _,
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    v_flex,
};
use gpui_kit::*;

use super::{INBOX_KEY, INBOX_PANEL, PanelKind, ScrynePanel};

pub mod model;

pub struct InboxPanel {
    focus: FocusHandle,
}

impl InboxPanel {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self { focus: cx.focus_handle() })
    }

    pub fn restore(_info: &serde_json::Value, _window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        Some(Self::new(cx))
    }
}

impl ScrynePanel for InboxPanel {
    fn key(&self) -> SharedString {
        INBOX_KEY.into()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::Inbox
    }
    fn label(&self, _cx: &App) -> SharedString {
        "Inbox".into()
    }
    fn detail(&self, _cx: &App) -> SharedString {
        "what needs you".into()
    }
}

impl EventEmitter<PanelEvent> for InboxPanel {}

impl Focusable for InboxPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for InboxPanel {
    fn panel_name(&self) -> &'static str {
        INBOX_PANEL
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self.panel_name());
        state.info = PanelInfo::panel(serde_json::json!({}));
        state
    }
}

impl Panel for InboxPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Kit's X stays: closing the Inbox asks nothing.
        let title = div().id("tab-inbox").child(self.label(cx));
        super::tab::chrome(self.key(), title, Default::default(), false, super::tab::no_items, cx)
    }
}

impl Render for InboxPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .track_focus(&self.focus)
            .size_full()
            .p_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("Sessions that need you will be listed here once agents report their status.")
    }
}
