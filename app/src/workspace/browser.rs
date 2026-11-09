//! The workspace side of the Browser Preview (spec 009 R3): opening an
//! address in the one browser, keeping it in the right dock, and deciding
//! every frame whether its native page may be on screen.

use gpui_kit::component::{WindowExt as _, dock::DockPlacement};
use gpui_kit::*;

use super::{MoveTarget, PanelEntity, PanelInfo, Workspace, projects::{ProjectId, Projects}};
use crate::panels::{
    BROWSER_KEY, BrowserPanel,
    browser::policy::{self, Visibility},
};

/// The width a new right dock gets for the browser, as a share of the window.
const DOCK_SHARE: f32 = 0.42;

impl Workspace {
    /// The Browser Preview, if it is open.
    pub fn browser(&self, cx: &App) -> Option<Entity<BrowserPanel>> {
        self.panels(cx).into_iter().find_map(|info| match info.entity {
            PanelEntity::Browser(browser) => Some(browser),
            _ => None,
        })
    }

    /// Open the web address `typed` (R3.2) in the Browser Preview, replacing
    /// its page, for the current project, and focus the page. The browser
    /// opens in the right dock when it is not open yet.
    pub fn open_url(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<Entity<BrowserPanel>, String> {
        let url = policy::normalize_url(typed)?;
        // The current project, while it still exists; else the one a new
        // session would join.
        let current = self.focus.current.filter(|id| self.projects.read(cx).get(*id).is_some());
        let owner = current.or_else(|| self.session_target(window, cx).project);
        let browser = self.show_browser(window, cx);
        browser.update(cx, |browser, cx| browser.navigate(url, owner, window, cx));
        browser.read(cx).page_focus().clone().focus(window, cx);
        Ok(browser)
    }

    /// Show and focus the Browser Preview, opening an empty one in the
    /// right dock when there is none.
    pub fn show_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<BrowserPanel> {
        if let Some(browser) = self.browser(cx) {
            self.focus_key(BROWSER_KEY, window, cx);
            return browser;
        }
        let browser = BrowserPanel::new(None, None, window, cx);
        let panel = PanelEntity::Browser(browser.clone());
        match self.dock_area.read(cx).layout(DockPlacement::Right) {
            Some(_) => self.place(panel, DockPlacement::Right, None, window, cx),
            // A new right dock, wide enough for a page.
            None => {
                let width = (window.viewport_size().width * DOCK_SHARE).clamp(px(420.), px(760.));
                let (handle, id) = (panel.dock_handle(), panel.panel_id());
                self.dock_area.update(cx, |area, cx| {
                    area.add_panel_view(handle, DockPlacement::Right, Some(width), window, cx);
                    area.select_panel(id, window, cx);
                });
                self.reveal_placed(&panel, DockPlacement::Right, window, cx);
            }
        }
        browser
    }

    /// Going to the browser from elsewhere (the picker, a reveal) makes its
    /// project current while focus mode would hide it, as for a tab
    /// (spec 008 R4.6).
    pub(super) fn show_browser_owner(&mut self, browser: &Entity<BrowserPanel>, cx: &mut Context<Self>) {
        let owner = self.live_owner(browser, cx);
        if !policy::owner_shows(self.focus.on, self.focus.current, owner) {
            self.set_current_project(owner, cx);
        }
    }

    /// The browser's project, while it still exists.
    fn live_owner(&self, browser: &Entity<BrowserPanel>, cx: &App) -> Option<ProjectId> {
        browser.read(cx).owner().filter(|id| self.projects.read(cx).get(*id).is_some())
    }

    /// The browser does not join the center, left or bottom areas (R3.1):
    /// dragged there, it goes back to the right dock. (Alone in the right
    /// dock it cannot be dragged at all: the dock keeps its last tab.)
    pub(super) fn keep_browser_docked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(info) = self.panel(BROWSER_KEY, cx) else { return };
        if info.placement == DockPlacement::Right {
            return;
        }
        self.move_panel_to(BROWSER_KEY, MoveTarget::Region(DockPlacement::Right), window, cx);
    }

    /// Decide whether the native page may be on screen this frame (R3.7,
    /// R3.12): only while the browser is drawn, its project shows, and no
    /// menu, dialog, picker, notification or drag could be under it.
    pub(super) fn present_browser(&mut self, panels: &[PanelInfo], window: &mut Window, cx: &mut Context<Self>) {
        let Some((info, browser)) = panels.iter().find_map(|info| match &info.entity {
            PanelEntity::Browser(browser) => Some((info, browser.clone())),
            _ => None,
        }) else {
            self.browser_focus_seen = None;
            return;
        };
        // An overlay that takes focus is only in the focus path of the next
        // frame: draw once more after any focus change.
        let focused = window.focused(cx);
        if focused != self.browser_focus_seen {
            self.browser_focus_seen = focused;
            window.request_animation_frame();
        }
        let drawn = info.visible && self.dock_area.read(cx).zoomed_group().is_none_or(|group| group == info.group);
        let owner = self.live_owner(&browser, cx);
        let owner_shows = policy::owner_shows(self.focus.on, self.focus.current, owner);
        let owner_name = (!owner_shows).then(|| Projects::name(owner, cx)).flatten().map(SharedString::from);
        let view = Visibility { drawn, owner_shows, overlay: overlay_open(window, cx), has_page: true };
        browser.update(cx, |browser, cx| browser.present(view, owner_name, window, cx));
    }
}

/// Whether an application overlay is open or may open over the page: a
/// focused menu, popover, dialog (the picker is one) or sheet, a prompt, a
/// notification or a drag.
pub fn overlay_open(window: &mut Window, cx: &mut App) -> bool {
    let contexts = window.context_stack();
    policy::overlay_context(contexts.iter().filter_map(|context| context.primary()).map(|entry| entry.key.as_ref()))
        || window.has_active_dialog(cx)
        || window.has_active_sheet(cx)
        || window.has_active_prompt()
        || cx.has_active_drag()
        || !window.notifications(cx).is_empty()
}
