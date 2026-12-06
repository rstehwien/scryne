//! Open panels: tabs in groups, each holding one view of a resource with
//! its routing role and home project; remembered placement; and which
//! tabs Focus mode shows.
//!
//! A view never owns its resource: closing a view or a tab, moving it or
//! switching layouts changes only this client's presentation. Sessions keep
//! running and files are untouched.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::document::Presentation;
use super::layout::Role;

/// What a view shows, by stable identity: workspace connection name and the
/// daemon's ID, or the file's path on the workspace's host.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Resource {
    Projects,
    Attention,
    Session { workspace: String, session: String },
    File { workspace: String, path: String },
}

impl Resource {
    /// The key remembered placement is stored under.
    pub fn key(&self) -> String {
        match self {
            Self::Projects => "projects".into(),
            Self::Attention => "attention".into(),
            Self::Session { workspace, session } => format!("session {workspace} {session}"),
            Self::File { workspace, path } => format!("file {workspace} {path}"),
        }
    }

    pub fn workspace(&self) -> Option<&str> {
        match self {
            Self::Projects | Self::Attention => None,
            Self::Session { workspace, .. } | Self::File { workspace, .. } => Some(workspace),
        }
    }

    /// Panels the TUI always keeps open somewhere.
    pub fn is_fixed(&self) -> bool {
        matches!(self, Self::Projects | Self::Attention)
    }
}

/// A project by workspace connection name and project ID.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProjectRef {
    pub workspace: String,
    pub project: String,
}

/// A tab: one view of a resource. Earlier versions split a tab into several
/// views; [`Panels::one_view_per_tab`] opens such a saved tab as one tab
/// per view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tab {
    /// A persistent view identity.
    pub id: u64,
    pub group: String,
    /// Routes the tab when layouts switch; set from its view.
    pub role: Role,
    /// The project Focus mode shows this tab with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<ProjectRef>,
    /// Shown whichever project is active.
    #[serde(default)]
    pub across: bool,
    /// Its view: always one, as `views` keeps the saved form.
    pub views: Vec<Resource>,
    /// Read from state saved by earlier versions, never written.
    #[serde(default, skip_serializing)]
    pub stacked: bool,
    /// The view focus returns to: always the first.
    #[serde(default)]
    pub focused: usize,
    /// A Temporary document tab, which the next file browsed replaces.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub temporary: bool,
}

impl Tab {
    pub fn focused_view(&self) -> Option<&Resource> {
        self.views.get(self.focused.min(self.views.len().saturating_sub(1)))
    }
}

/// What Focus mode shows: tabs of the active project, global panels, and
/// panels shown across projects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub focus_mode: bool,
    pub active: Option<ProjectRef>,
}

impl Filter {
    pub fn shows(&self, tab: &Tab) -> bool {
        !self.focus_mode
            || tab.across
            || tab.views.iter().any(Resource::is_fixed)
            || tab.home.is_none()
            || self.active.is_none()
            || tab.home == self.active
    }

    /// The key a group's selected tab is kept under: per project in Focus mode.
    fn key(&self, group: &str) -> String {
        match (&self.active, self.focus_mode) {
            (Some(project), true) => format!("{group} {} {}", project.workspace, project.project),
            _ => group.to_string(),
        }
    }
}

/// Every open tab, the selected tab of each group, and remembered placement.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Panels {
    /// In tab order within each group.
    pub tabs: Vec<Tab>,
    pub next_id: u64,
    pub selected: BTreeMap<String, u64>,
    /// Resource key to group: where the user last put it, kept after closing.
    pub placement: BTreeMap<String, String>,
    /// Resource key to how its document is presented, when chosen.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub presentation: BTreeMap<String, Presentation>,
}

impl Panels {
    pub fn tab(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    /// The tab and view showing a resource.
    pub fn find(&self, resource: &Resource) -> Option<(u64, usize)> {
        self.tabs.iter().find_map(|tab| tab.views.iter().position(|view| view == resource).map(|index| (tab.id, index)))
    }

    /// A group's tabs that the filter shows, in order.
    pub fn shown<'a>(&'a self, group: &'a str, filter: &'a Filter) -> impl Iterator<Item = &'a Tab> + 'a {
        self.tabs.iter().filter(move |tab| tab.group == group && filter.shows(tab))
    }

    /// The selected tab of a group: the one last selected for this project,
    /// else the first shown.
    pub fn selected(&self, group: &str, filter: &Filter) -> Option<u64> {
        let chosen = self.selected.get(&filter.key(group)).copied();
        let mut shown = self.shown(group, filter).map(|tab| tab.id).peekable();
        let first = shown.peek().copied();
        if let Some(chosen) = chosen
            && shown.any(|id| id == chosen)
        {
            return Some(chosen);
        }
        first
    }

    pub fn select(&mut self, group: &str, filter: &Filter, id: u64) {
        self.selected.insert(filter.key(group), id);
    }

    /// Adds a tab of one view in `group`.
    pub fn open(&mut self, group: &str, role: Role, home: Option<ProjectRef>, view: Resource) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.tabs.push(Tab {
            id,
            group: group.to_string(),
            role,
            home,
            across: false,
            views: vec![view],
            stacked: false,
            focused: 0,
            temporary: false,
        });
        id
    }

    /// Records where a tab's views live now.
    pub fn remember(&mut self, id: u64) {
        if let Some(tab) = self.tab(id) {
            let group = tab.group.clone();
            for view in tab.views.clone() {
                self.placement.insert(view.key(), group.clone());
            }
        }
    }

    /// Moves a tab to another group, at the end of its tabs.
    pub fn move_tab(&mut self, id: u64, group: &str, remember: bool) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else { return };
        let mut tab = self.tabs.remove(index);
        tab.group = group.to_string();
        self.tabs.push(tab);
        if remember {
            self.remember(id);
        }
    }

    /// Closes one view; a tab left with none closes. Returns whether the
    /// tab closed.
    pub fn close_view(&mut self, id: u64, view: usize) -> bool {
        let Some(tab) = self.tab_mut(id) else { return false };
        if view < tab.views.len() {
            tab.views.remove(view);
        }
        tab.focused = tab.focused.min(tab.views.len().saturating_sub(1));
        if tab.views.is_empty() {
            self.close_tab(id);
            return true;
        }
        false
    }

    pub fn close_tab(&mut self, id: u64) {
        self.tabs.retain(|tab| tab.id != id);
        self.selected.retain(|_, selected| *selected != id);
    }

    /// Opens each tab that holds several views, as earlier versions saved
    /// a split tab, as one tab per view, in order and in the same group.
    /// The first view keeps the tab; the focused view's tab stays selected.
    /// An added view routes as a document or, for a session, as the tab
    /// did when that was an agent's or terminal's, else as a terminal.
    pub fn one_view_per_tab(&mut self) {
        let mut tabs = Vec::with_capacity(self.tabs.len());
        for mut tab in std::mem::take(&mut self.tabs) {
            let rest = if tab.views.len() > 1 { tab.views.split_off(1) } else { Vec::new() };
            let focused = tab.focused;
            tab.focused = 0;
            tab.stacked = false;
            let first = tab.clone();
            tabs.push(tab);
            for (index, view) in rest.into_iter().enumerate() {
                self.next_id += 1;
                let role = match (&view, first.role) {
                    (Resource::File { .. }, _) => Role::Document,
                    (_, role @ (Role::Agent | Role::Terminal)) => role,
                    _ => Role::Terminal,
                };
                let id = self.next_id;
                if index + 1 == focused {
                    for selected in self.selected.values_mut().filter(|selected| **selected == first.id) {
                        *selected = id;
                    }
                }
                tabs.push(Tab { id, role, views: vec![view], temporary: false, ..first.clone() });
            }
        }
        self.tabs = tabs;
    }

    /// The groups tabs are in.
    pub fn groups_in_use(&self) -> Vec<String> {
        let mut groups: Vec<String> = self.tabs.iter().map(|tab| tab.group.clone()).collect();
        groups.dedup();
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str) -> Resource {
        Resource::Session { workspace: "alpha".into(), session: id.into() }
    }

    fn home(project: &str) -> ProjectRef {
        ProjectRef { workspace: "alpha".into(), project: project.into() }
    }

    #[test]
    fn focus_mode_shows_the_active_projects_tabs_and_keeps_each_projects_selection() {
        let mut panels = Panels::default();
        let projects = panels.open("projects", Role::Projects, None, Resource::Projects);
        let a1 = panels.open("agents", Role::Agent, Some(home("p1")), session("s1"));
        let a2 = panels.open("agents", Role::Agent, Some(home("p1")), session("s2"));
        let b1 = panels.open("agents", Role::Agent, Some(home("p2")), session("s3"));
        let p1 = Filter { focus_mode: true, active: Some(home("p1")) };
        let p2 = Filter { focus_mode: true, active: Some(home("p2")) };
        let ids =
            |panels: &Panels, filter: &Filter| panels.shown("agents", filter).map(|tab| tab.id).collect::<Vec<_>>();
        assert_eq!(ids(&panels, &p1), [a1, a2]);
        assert_eq!(ids(&panels, &p2), [b1]);
        assert_eq!(panels.shown("projects", &p2).count(), 1, "global panels show everywhere");
        assert_eq!(panels.selected("projects", &p2), Some(projects));
        panels.select("agents", &p1, a2);
        assert_eq!(panels.selected("agents", &p2), Some(b1));
        assert_eq!(panels.selected("agents", &p1), Some(a2), "each project keeps its selection");
        panels.tab_mut(b1).unwrap().across = true;
        assert_eq!(ids(&panels, &p1), [a1, a2, b1]);
        assert_eq!(panels.shown("agents", &Filter::default()).count(), 3, "Focus mode off shows all");
    }

    #[test]
    fn closing_keeps_placement_and_moving_records_it() {
        let mut panels = Panels::default();
        let tab = panels.open("agents", Role::Agent, Some(home("p1")), session("s1"));
        panels.move_tab(tab, "documents", true);
        assert_eq!(panels.placement["session alpha s1"], "documents");
        assert!(panels.close_view(tab, 0));
        assert_eq!(panels.tabs, Vec::new());
        assert_eq!(panels.placement["session alpha s1"], "documents", "kept for reopening");
        assert_eq!(panels.find(&session("s1")), None);
    }

    #[test]
    fn a_saved_split_tab_opens_as_one_tab_per_view() {
        let file = Resource::File { workspace: "alpha".into(), path: "/s/a.md".into() };
        let saved = r#"
            next_id = 7
            [[tabs]]
            id = 3
            group = "terminals"
            role = "terminal"
            home = { workspace = "alpha", project = "p1" }
            views = [
                { kind = "session", workspace = "alpha", session = "s1" },
                { kind = "session", workspace = "alpha", session = "s2" },
                { kind = "file", workspace = "alpha", path = "/s/a.md" },
            ]
            stacked = true
            focused = 2
            [selected]
            terminals = 3
        "#;
        let mut panels: Panels = toml::from_str(saved).unwrap();
        panels.one_view_per_tab();
        let tabs: Vec<(u64, &str, Role, &[Resource])> =
            panels.tabs.iter().map(|tab| (tab.id, tab.group.as_str(), tab.role, tab.views.as_slice())).collect();
        assert_eq!(
            tabs,
            [
                (3, "terminals", Role::Terminal, &[session("s1")][..]),
                (8, "terminals", Role::Terminal, &[session("s2")][..]),
                (9, "terminals", Role::Document, &[file][..]),
            ]
        );
        assert!(panels.tabs.iter().all(|tab| tab.home == Some(home("p1")) && tab.focused == 0 && !tab.stacked));
        assert_eq!(panels.selected["terminals"], 9, "the focused view's tab stays selected");
        let text = toml::to_string(&panels).unwrap();
        assert!(!text.contains("stacked"), "{text}");
    }
}
