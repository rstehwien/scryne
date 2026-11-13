//! The workspace side of file routing (spec 009 R2): turn the surface
//! [`crate::panels::route`] picks into a panel. Opening never fails: a file
//! that cannot be shown opens in the asset panel, which says why.

use std::path::{Path, PathBuf};

use gpui_kit::component::dock::{DockPlacement, InsertTarget};
use gpui_kit::{App, Context, Window};

use super::{PanelEntity, Workspace};
use crate::panels::{
    AssetPanel, FilePanel, ImagePanel,
    route::{self, AssetReason, Intent, Surface},
};

impl Workspace {
    /// A new panel for `path` (absolute) asked for with `intent`. A file
    /// panel starts in its usual mode; callers switch it to Diff. A page
    /// for the browser ([`Surface::Web`]) gets its source here: callers
    /// that open pages check [`Self::opens_page`] first.
    pub(super) fn file_panel(&self, path: PathBuf, intent: Intent, window: &mut Window, cx: &mut App) -> PanelEntity {
        let diff = intent == Intent::Diff;
        let asset = |path: PathBuf, reason: AssetReason, cx: &mut App| {
            PanelEntity::Asset(AssetPanel::open(path, reason, diff, cx))
        };
        match route::route(&path, intent) {
            Surface::Editor { .. } | Surface::Web => match FilePanel::open(&path.clone(), window, cx) {
                Ok(panel) => PanelEntity::File(panel),
                Err(err) => asset(path, unreadable(&err), cx),
            },
            Surface::DeletedDiff => PanelEntity::File(FilePanel::open_deleted(path, window, cx)),
            Surface::Image => match ImagePanel::open(path.clone(), cx) {
                Ok(panel) => PanelEntity::Image(panel),
                Err(err) => asset(path, unreadable(&err), cx),
            },
            Surface::Asset(reason) => asset(path, reason, cx),
            // Callers that play media check [`Self::opens_page`] first.
            Surface::Player(media) => asset(path, AssetReason::Media(media), cx),
        }
    }

    /// Whether opening `path` (absolute) with `intent` shows it in the
    /// Browser Preview (spec 009 R2.2): an HTML page's saved page, or a
    /// video or audio file's player.
    pub(super) fn opens_page(path: &Path, intent: Intent) -> bool {
        intent == Intent::Open
            && (route::is_html(path) || route::media_kind(path).is_some())
            && matches!(route::route(path, intent), Surface::Web | Surface::Player(_))
    }

    /// Retry in an asset panel (spec 009 R2.3): route `path` again and put
    /// the new panel in its asset tab's place, keeping the tab's flags; if it is
    /// still unavailable, the asset panel says so. A page that is there now
    /// opens in the Browser Preview instead, and the asset tab closes.
    pub fn reroute_file(&mut self, path: &Path, diff: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((info, old)) = self.panels(cx).into_iter().find_map(|info| match &info.entity {
            PanelEntity::Asset(old) if old.read(cx).path() == path => Some((info.clone(), old.clone())),
            _ => None,
        }) else {
            return;
        };
        if !diff && Self::opens_page(path, Intent::Open) {
            self.remove_tabs(std::slice::from_ref(&info.key), window, cx);
            self.open_page_or_say(path, window, cx);
            return;
        }
        let intent = if diff { Intent::Diff } else { Intent::Open };
        let panel = self.file_panel(path.to_path_buf(), intent, window, cx);
        if let PanelEntity::Asset(new) = &panel {
            let reason = new.read(cx).reason().clone();
            old.update(cx, |old, cx| old.still_unavailable(reason, cx));
            return;
        }
        let flags = info.entity.flags(cx);
        panel.set_preview(flags.preview, cx);
        panel.set_pinned(flags.pinned, cx);
        let ix =
            self.panels(cx).iter().filter(|other| other.group == info.group).position(|other| other.key == info.key);
        let (handle, id) = (panel.dock_handle(), panel.panel_id());
        // Added before the old tab goes, so its group still exists; removed
        // by entity, as both have the same key.
        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(handle, info.placement, None, window, cx);
            area.move_panel(id, InsertTarget::Tabs { node: info.group, ix, activate: true }, window, cx);
            area.remove_panel(old, window, cx);
        });
        if let PanelEntity::File(file) = &panel
            && diff
        {
            file.update(cx, |file, cx| file.set_mode(crate::panels::file::FileMode::Diff, window, cx));
        }
        if info.placement == DockPlacement::Center {
            self.focus_key(&panel.key(cx), window, cx);
        }
        cx.notify();
    }
}

/// Why a file the editor or image panel could not open is shown as an
/// asset: not UTF-8 text is binary data, anything else unreadable.
fn unreadable(err: &anyhow::Error) -> AssetReason {
    if err.chain().any(|cause| cause.is::<std::str::Utf8Error>()) {
        return AssetReason::Binary;
    }
    AssetReason::Unreadable(format!("{err:#}"))
}
