//! The preview tab (spec 008 R1): one per center group, its title in
//! italics, replaced by the next single click on a file or a session with
//! no tab.
//!
//! The preview flag lives on the panel ([`crate::panels::tab::TabFlags`]),
//! so the dock stays the only record of which tab is a group's preview.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui_kit::component::{
    WindowExt as _,
    dock::{DockPlacement, InsertTarget, NodeId},
};
use gpui_kit::*;

use super::{PanelEntity, Workspace};
use crate::{
    panels::{FilePanel, ImagePanel, TerminalPanel, file::FileMode, image::image_format},
    sessions::Sessions,
};

/// The previews that moved to another group since `before`, which maps
/// each preview then to its group: dragging a preview keeps it (R1.5). A
/// preview that was not there before is new, not dragged.
pub fn dragged<G: PartialEq + Copy>(before: &HashMap<SharedString, G>, now: &[(SharedString, G)]) -> Vec<SharedString> {
    now.iter()
        .filter(|(key, group)| before.get(key).is_some_and(|was| was != group))
        .map(|(key, _)| key.clone())
        .collect()
}

impl Workspace {
    /// Every preview tab with its group.
    pub(super) fn previews(&self, cx: &App) -> Vec<(SharedString, NodeId)> {
        self.panels(cx)
            .into_iter()
            .filter(|info| info.entity.flags(cx).preview)
            .map(|info| (info.key, info.group))
            .collect()
    }

    /// The preview tab of `group`, if it has one.
    pub fn group_preview(&self, group: NodeId, cx: &App) -> Option<SharedString> {
        self.previews(cx).into_iter().find(|(_, g)| *g == group).map(|(key, _)| key)
    }

    /// Make `key`'s tab an ordinary tab (Keep open, R1.5).
    pub fn keep_open(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(info) = self.panel(key, cx) {
            info.entity.set_preview(false, cx);
        }
    }

    /// Keep the previews a drag moved to another group; note where the rest
    /// are. Called on every layout change.
    pub(super) fn keep_dragged_previews(&mut self, cx: &mut Context<Self>) {
        let now = self.previews(cx);
        let moved = dragged(&self.preview_groups, &now);
        for key in &moved {
            self.keep_open(key, cx);
        }
        self.preview_groups = now.into_iter().filter(|(key, _)| !moved.contains(key)).collect();
    }

    /// Show `path` in the preview tab of `group`, else of the last focused
    /// center group (R1.2): in Diff when `diff`, else in its usual mode. A
    /// file already in a tab is focused there, switching to Diff when asked.
    pub fn preview_file(
        &mut self,
        path: &Path,
        diff: bool,
        group: Option<NodeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<PanelEntity> {
        let path = self.absolute(path, cx);
        let open = self.panels(cx).into_iter().find(|info| info.entity.file_path(cx).as_ref() == Some(&path));
        let panel = match open {
            Some(info) => {
                self.focus_key(&info.key, window, cx);
                info.entity
            }
            None => {
                let panel = match self.file_panel(path.clone(), diff, window, cx) {
                    Ok(panel) => panel,
                    Err(err) => {
                        window.push_notification(format!("Cannot open {}: {err}", path.display()), cx);
                        return None;
                    }
                };
                self.show_in_preview(panel.clone(), group, window, cx);
                panel
            }
        };
        if diff && let PanelEntity::File(file) = &panel {
            file.update(cx, |file, cx| file.set_mode(FileMode::Diff, window, cx));
        }
        Some(panel)
    }

    /// A new panel for `path`: an image panel for an image, a Diff-only
    /// panel for a file not on disk when `diff`, else a file panel.
    pub(super) fn file_panel(&self, path: PathBuf, diff: bool, window: &mut Window, cx: &mut App) -> anyhow::Result<PanelEntity> {
        if diff && !path.exists() {
            return Ok(PanelEntity::File(FilePanel::open_deleted(path, window, cx)));
        }
        match image_format(&path) {
            Some(_) => ImagePanel::open(path, cx).map(PanelEntity::Image),
            None => FilePanel::open(path, window, cx).map(PanelEntity::File),
        }
    }

    /// Show session `id` in the preview tab of the last focused center
    /// group, or focus its tab (R1.2).
    pub fn preview_session(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(session) = Sessions::global(cx).read(cx).get(id) else { return false };
        let key = session.read(cx).key();
        if self.focus_key(&key, window, cx) {
            return true;
        }
        let panel = TerminalPanel::new(session, window, cx);
        self.show_in_preview(PanelEntity::Terminal(panel), None, window, cx);
        true
    }

    /// Put a new panel in `group`'s preview tab (else the last focused
    /// center group's), in the old preview's place, and close the old one.
    fn show_in_preview(&mut self, panel: PanelEntity, group: Option<NodeId>, window: &mut Window, cx: &mut Context<Self>) {
        panel.set_preview(true, cx);
        let center = |group: &NodeId| {
            self.dock_area.read(cx).layout(DockPlacement::Center).is_some_and(|tree| tree.find_node(*group).is_some())
        };
        let group = group.filter(center).or_else(|| self.center_target_group(window, cx));
        let Some(group) = group else {
            self.place(panel, DockPlacement::Center, None, window, cx);
            return;
        };
        let tabs: Vec<_> = self.panels(cx).into_iter().filter(|info| info.group == group).collect();
        let old = tabs.iter().position(|info| info.entity.flags(cx).preview);
        let old_entity = old.map(|ix| tabs[ix].entity.clone());
        let (handle, id) = (panel.dock_handle(), panel.panel_id());
        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(handle, DockPlacement::Center, None, window, cx);
            area.move_panel(id, InsertTarget::Tabs { node: group, ix: old, activate: true }, window, cx);
            area.select_panel(id, window, cx);
        });
        if let Some(old) = old_entity {
            self.remove_tabs(&[old.key(cx)], window, cx);
        }
        panel.focus_handle(cx).focus(window, cx);
        self.last_active = Some(panel.key(cx));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use gpui_kit::SharedString;

    use super::dragged;

    #[test]
    fn only_a_preview_that_changed_group_was_dragged() {
        let key = |k: &str| SharedString::from(k.to_string());
        let before: HashMap<SharedString, u32> = [(key("a"), 1), (key("b"), 2)].into();
        let now = [(key("a"), 1), (key("b"), 3), (key("c"), 4)];
        assert_eq!(dragged(&before, &now), vec![key("b")]);
        assert!(dragged(&HashMap::new(), &now).is_empty());
    }
}
