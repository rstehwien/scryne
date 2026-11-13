//! The workspace side of the Browser Preview (spec 009 R3): opening an
//! address or a saved HTML file in the one browser, keeping it in the
//! right dock, and deciding every frame whether its native page may be on
//! screen.

use std::path::Path;

use gpui_kit::component::{
    ActiveTheme as _, Theme, WindowExt as _, dock::DockPlacement, notification::NotificationSettings,
};
use gpui_kit::{Anchor, App, Context, Entity, Result, SharedString, Window, px};

use super::{
    MoveTarget, PanelEntity, PanelInfo, Workspace,
    projects::{ProjectId, Projects},
};
use crate::panels::{
    BROWSER_KEY, BrowserPanel, FilePanel,
    browser::{
        local,
        policy::{self, Visibility},
    },
    route::Intent,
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
    pub fn open_url(
        &mut self,
        typed: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Entity<BrowserPanel>, String> {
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

    /// Show the saved HTML file `path` in the Browser Preview (R3.6), with
    /// the files it links to from its access root (R3.4), or a video or
    /// audio file in its player (R4.1), for the project holding it, and
    /// focus the page. A page already showing that file is only focused,
    /// not reloaded (R2.1).
    pub fn preview_local(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Entity<BrowserPanel>, String> {
        let path = self.absolute(path, cx);
        if !path.is_file() {
            return Err(format!("{} is not a file.", path.display()));
        }
        if let Some(browser) = self.browser(cx)
            && browser.read(cx).local_file().as_ref() == Some(&path)
        {
            self.focus_key(BROWSER_KEY, window, cx);
            return Ok(browser);
        }
        // The root comes from the owning project's folders only (R3.4).
        let owner = self.page_owner(&path, window, cx);
        let folders = owner
            .and_then(|id| self.projects.read(cx).get(id).map(|project| project.items.clone()))
            .unwrap_or_default();
        let root = local::access_root(&path, &folders);
        let url = local::view_url(&path, &root)?;
        let browser = self.show_browser(window, cx);
        browser.update(cx, |browser, cx| browser.navigate(url, owner, window, cx));
        browser.read(cx).page_focus().clone().focus(window, cx);
        Ok(browser)
    }

    /// [`Self::preview_local`], saying why it could not.
    pub fn open_page_or_say(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PanelEntity> {
        match self.preview_local(path, window, cx) {
            Ok(browser) => Some(PanelEntity::Browser(browser)),
            Err(err) => {
                window.push_notification(format!("Cannot preview {}: {err}", path.display()), cx);
                None
            }
        }
    }

    /// The project a local page belongs to: the current one if it holds
    /// the file, else the first that does, else the current one.
    fn page_owner(&self, path: &Path, window: &Window, cx: &App) -> Option<ProjectId> {
        let projects = self.projects.read(cx);
        let current = self.focus.current.filter(|id| projects.get(*id).is_some());
        let holds = |id: &ProjectId| {
            projects.get(*id).is_some_and(|project| project.items.iter().any(|item| path.starts_with(item)))
        };
        current
            .filter(holds)
            .or_else(|| projects.first_holding(path))
            .or(current)
            .or_else(|| self.session_target(window, cx).project)
    }

    /// The editable source of `path` (an HTML page's Source, R2.1) in the
    /// center: the file panel already showing it, or a new one. One
    /// document either way.
    pub fn open_source(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<FilePanel>> {
        let path = self.absolute(path, cx);
        let open = self.panels(cx).into_iter().find_map(|info| match &info.entity {
            PanelEntity::File(panel) if *panel.read(cx).path() == path => Some((info.key.clone(), panel.clone())),
            _ => None,
        });
        if let Some((key, panel)) = open {
            self.focus_key(&key, window, cx);
            return Some(panel);
        }
        let panel = self.file_panel(path, Intent::Source, window, cx);
        let target = self.center_target_group(window, cx);
        self.place(panel.clone(), DockPlacement::Center, target, window, cx);
        match panel {
            PanelEntity::File(panel) => Some(panel),
            _ => None,
        }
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
            place_notifications(NotificationSettings::default().placement, cx);
            return;
        };
        // While the browser has a page, notifications stack clear of the
        // right dock it lives in.
        let placement = match browser.read(cx).url() {
            Some(_) => policy::PAGE_NOTIFICATIONS,
            None => NotificationSettings::default().placement,
        };
        place_notifications(placement, cx);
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
        // A layout restored at launch draws the browser in the window's first
        // frame, when GPUI has no previous frame's focus path to read (reading
        // it panics): keep the page hidden for that one frame.
        if !self.frame_drawn {
            window.request_animation_frame();
        }
        let overlay = !self.frame_drawn || overlay_open(window, cx) || notifications_reach(&browser, window, cx);
        let view = Visibility { drawn, owner_shows, overlay, has_page: true };
        browser.update(cx, |browser, cx| browser.present(view, owner_name, window, cx));
    }
}

/// Whether an application overlay is open or may open over the page: a
/// focused menu, popover, dialog (the picker is one) or sheet, a prompt or
/// a drag. Notifications count only where they reach the page (see
/// [`notifications_reach`]).
pub fn overlay_open(window: &mut Window, cx: &mut App) -> bool {
    let contexts = window.context_stack();
    policy::overlay_context(contexts.iter().filter_map(|context| context.primary()).map(|entry| entry.key.as_ref()))
        || window.has_active_dialog(cx)
        || window.has_active_sheet(cx)
        || window.has_active_prompt()
        || cx.has_active_drag()
}

/// Whether a notification is up where it could overlap `browser`'s page:
/// its stack's column crosses the page (a narrow window, a zoomed or wide
/// dock), or the page is not laid out yet.
fn notifications_reach(browser: &Entity<BrowserPanel>, window: &mut Window, cx: &mut App) -> bool {
    if window.notifications(cx).is_empty() {
        return false;
    }
    let settings = &cx.theme().notification;
    let column = policy::notification_column(
        settings.placement,
        (f32::from(settings.margins.left), f32::from(settings.margins.right)),
        f32::from(settings.width),
        f32::from(window.viewport_size().width),
    );
    let page = browser.read(cx).page_bounds();
    policy::notifications_cover(column, (f32::from(page.left()), f32::from(page.right())))
}

/// Stack notifications at `placement`, unless they already are.
fn place_notifications(placement: Anchor, cx: &mut App) {
    if cx.theme().notification.placement != placement {
        Theme::global_mut(cx).notification.placement = placement;
    }
}
