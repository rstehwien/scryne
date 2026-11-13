//! Focus mode (spec 008 R4): the center and bottom areas show only the
//! current project's tabs and pinned ones. Hidden tabs are not closed; the
//! workspace works out which are hidden into [`TabFilter`], which the panels
//! and the dock skin read.

use std::collections::{HashMap, HashSet};

use gpui_kit::component::dock::{DockPlacement, NodeId};
use gpui_kit::{App, BorrowAppContext, Context, SharedString};
use serde::{Deserialize, Serialize};

use super::{
    PanelEntity, Workspace,
    projects::{ProjectId, Projects},
};
use crate::panels::tab::TabFilter;

/// What the layout keeps of focus mode (R4.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusState {
    pub on: bool,
    pub current: Option<ProjectId>,
}

impl FocusState {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Whether focus mode shows a tab whose item belongs to `project`. A pinned
/// tab, one of no project, and every tab while no project is current, show.
pub fn tab_shows(current: Option<ProjectId>, project: Option<ProjectId>, pinned: bool) -> bool {
    pinned || project.is_none() || current.is_none() || project == current
}

/// The current project once the owner goes to a hidden tab whose item
/// belongs to `project`: its project, unless it is pinned or of no project.
pub fn next_current(current: Option<ProjectId>, project: Option<ProjectId>, pinned: bool) -> Option<ProjectId> {
    if pinned { current } else { project.or(current) }
}

/// A tab of a group as [`stand_in`] takes it: key, hidden, selected.
type GroupTab = (SharedString, bool, bool);

/// The tab that stands in for a group whose tabs are all hidden, given each
/// tab as `(key, hidden, selected)`: the selected one, else the first. None
/// while any tab shows.
pub fn stand_in<K: Clone>(tabs: &[(K, bool, bool)]) -> Option<K> {
    if tabs.is_empty() || tabs.iter().any(|(_, hidden, _)| !hidden) {
        return None;
    }
    tabs.iter().find(|(_, _, selected)| *selected).or(tabs.first()).map(|(key, _, _)| key.clone())
}

impl Workspace {
    /// The project a tab's item belongs to: a session's own, a file's first
    /// holding it in panel order.
    pub fn tab_project(entity: &PanelEntity, cx: &App) -> Option<ProjectId> {
        match entity {
            PanelEntity::Terminal(panel) => panel.read(cx).session().read(cx).spec.project,
            PanelEntity::File(_) | PanelEntity::Image(_) | PanelEntity::Asset(_) => {
                let path = entity.file_path(cx)?;
                Projects::global(cx)?.read(cx).first_holding(&path)
            }
            // Its project only hides it in its own panel, never as a tab.
            PanelEntity::Explorer(_) | PanelEntity::Inbox(_) | PanelEntity::Browser(_) => None,
        }
    }

    pub fn focus_state(&self) -> FocusState {
        self.focus
    }

    pub fn toggle_focus_mode(&mut self, cx: &mut Context<Self>) {
        self.focus.on = !self.focus.on;
        // With no row clicked yet, the selected row's project.
        if self.focus.on && self.focus.current.is_none() {
            self.focus.current = self.explorer(cx).and_then(|explorer| explorer.read(cx).selected_project());
        }
        self.refresh_filter(cx);
        self.schedule_save(cx);
        cx.notify();
    }

    pub fn set_current_project(&mut self, project: Option<ProjectId>, cx: &mut Context<Self>) {
        if self.focus.current != project {
            self.focus.current = project;
            self.refresh_filter(cx);
            self.schedule_save(cx);
            cx.notify();
        }
    }

    /// Going to a hidden tab makes its project current (R4.6). Nothing
    /// else but a Projects panel row does (R4.3).
    pub(super) fn show_hidden_tab(&mut self, entity: &PanelEntity, cx: &mut Context<Self>) {
        let project = Self::tab_project(entity, cx);
        let current = next_current(self.focus.current, project, entity.flags(cx).pinned);
        self.set_current_project(current, cx);
    }

    /// Pin or unpin `key`'s tab (R4.4).
    pub fn set_pinned(&mut self, key: &str, pinned: bool, cx: &mut Context<Self>) {
        if let Some(info) = self.panel(key, cx) {
            info.entity.set_pinned(pinned, cx);
        }
    }

    /// Work out again which tabs focus mode hides; redraw if that changed.
    pub fn refresh_filter(&mut self, cx: &mut Context<Self>) {
        let mut hidden = HashSet::new();
        let mut groups: Vec<(NodeId, Vec<GroupTab>)> = Vec::new();
        for info in self.panels(cx) {
            if !matches!(info.placement, DockPlacement::Center | DockPlacement::Bottom) {
                continue;
            }
            let shows = !self.focus.on
                || tab_shows(self.focus.current, Self::tab_project(&info.entity, cx), info.entity.flags(cx).pinned);
            if !shows {
                hidden.insert(info.key.clone());
            }
            let tab = (info.key, !shows, info.selected);
            match groups.iter_mut().find(|(group, _)| *group == info.group) {
                Some((_, tabs)) => tabs.push(tab),
                None => groups.push((info.group, vec![tab])),
            }
        }
        let name: SharedString = Projects::name(self.focus.current, cx).unwrap_or_default().into();
        let stand_ins: HashMap<_, _> =
            groups.iter().filter_map(|(_, tabs)| stand_in(tabs)).map(|key| (key, name.clone())).collect();
        let filter = TabFilter { on: self.focus.on, current: self.focus.current, hidden, stand_ins };
        if TabFilter::get(cx) != Some(&filter) {
            cx.set_global(filter);
            cx.refresh_windows();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{next_current, stand_in, tab_shows};

    #[test]
    fn only_the_current_projects_unpinned_tabs_show() {
        assert!(tab_shows(Some(1), Some(1), false));
        assert!(!tab_shows(Some(1), Some(2), false));
        assert!(tab_shows(Some(1), Some(2), true), "pinned");
        assert!(tab_shows(Some(1), None, false), "of no project");
        assert!(tab_shows(None, Some(2), false), "no project current yet");
    }

    #[test]
    fn a_pinned_or_projectless_tab_leaves_the_current_project() {
        assert_eq!(next_current(Some(1), Some(2), false), Some(2));
        assert_eq!(next_current(Some(1), Some(2), true), Some(1));
        assert_eq!(next_current(Some(1), None, false), Some(1));
        assert_eq!(next_current(None, Some(2), false), Some(2));
    }

    #[test]
    fn a_group_stands_in_only_when_every_tab_hides() {
        assert_eq!(stand_in::<&str>(&[]), None);
        assert_eq!(stand_in(&[("a", true, false), ("b", false, true)]), None);
        assert_eq!(stand_in(&[("a", true, false), ("b", true, true)]), Some("b"));
        assert_eq!(stand_in(&[("a", true, false), ("b", true, false)]), Some("a"));
    }
}
