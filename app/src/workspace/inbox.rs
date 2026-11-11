//! Going to the Inbox and back (spec 010 R4.6, R4.7), and the status bar's
//! short messages.

use std::time::Duration;

use gpui_kit::component::dock::DockPlacement;
use gpui_kit::*;

use super::{PanelEntity, Workspace};
use crate::panels::{InboxPanel, PanelKind, inbox};

/// How long a status bar message shows.
pub const MESSAGE_FOR: Duration = Duration::from_secs(3);

impl Workspace {
    /// Ctrl+Shift+I (R4.7): focus the Inbox, revealing its area; pressed in
    /// the Inbox, return. With no rows, the layout stays and the status bar
    /// says so. A closed Inbox with rows opens again in the left dock.
    pub fn focus_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let inbox = self.panels(cx).into_iter().find(|info| info.kind == PanelKind::Inbox);
        if inbox.as_ref().is_some_and(|info| info.entity.focus_handle(cx).contains_focused(window, cx)) {
            self.return_from_inbox(window, cx);
            return;
        }
        if inbox::row_count(cx) == 0 {
            self.show_message("Nothing needs you", cx);
            return;
        }
        if let Some(info) = self.focused_panel(window, cx) {
            self.before_inbox = Some(info.key);
        }
        match inbox {
            Some(info) => {
                self.focus_key(&info.key, window, cx);
            }
            None => {
                let inbox = InboxPanel::new(window, cx);
                self.place(PanelEntity::Inbox(inbox), DockPlacement::Left, None, window, cx);
            }
        }
    }

    /// Esc in the Inbox, or Ctrl+Shift+I there (R4.6, R4.7): focus the panel
    /// focused before it, else the center.
    pub fn return_from_inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.before_inbox.clone();
        if !back.is_some_and(|key| self.focus_key(&key, window, cx)) {
            self.focus_center(window, cx);
        }
    }

    /// Show `text` in the status bar for [`MESSAGE_FOR`].
    pub fn show_message(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let clear = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MESSAGE_FOR).await;
            _ = this.update(cx, |this, cx| {
                this.message = None;
                cx.notify();
            });
        });
        self.message = Some((text.into(), clear));
        cx.notify();
    }

    /// The status bar's message, while it shows.
    pub fn message(&self) -> Option<&SharedString> {
        self.message.as_ref().map(|(text, _)| text)
    }
}
