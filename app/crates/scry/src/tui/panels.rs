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
    Session {
        workspace: String,
        session: String,
    },
    File {
        workspace: String,
        path: String,
    },
    /// A project's Find in files results: one tab per project (020
    /// questions 04, 3).
    Results {
        workspace: String,
        project: String,
    },
}

impl Resource {
    /// The key remembered placement is stored under.
    pub fn key(&self) -> String {
        match self {
            Self::Projects => "projects".into(),
            Self::Attention => "attention".into(),
            Self::Session { workspace, session } => format!("session {workspace} {session}"),
            Self::File { workspace, path } => format!("file {workspace} {path}"),
            Self::Results { workspace, project } => format!("results {workspace} {project}"),
        }
    }

    pub fn workspace(&self) -> Option<&str> {
        match self {
            Self::Projects | Self::Attention => None,
            Self::Session { workspace, .. } | Self::File { workspace, .. } | Self::Results { workspace, .. } => {
                Some(workspace)
            }
        }
    }

    /// The same resource, its workspace `from` called `to`.
    fn rename_workspace(&mut self, from: &str, to: &str) {
        if let Self::Session { workspace, .. } | Self::File { workspace, .. } | Self::Results { workspace, .. } = self
            && workspace == from
        {
            to.clone_into(workspace);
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

/// A tab: one view of a resource.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(into = "SavedTab")]
pub struct Tab {
    /// A persistent view identity.
    pub id: u64,
    pub group: String,
    /// Routes the tab when layouts switch; set from its view.
    pub role: Role,
    /// The project Focus mode shows this tab with.
    pub home: Option<ProjectRef>,
    /// Shown whichever project is active.
    pub across: bool,
    pub view: Resource,
    /// A Temporary document tab, which the next file browsed replaces.
    pub temporary: bool,
}

/// A tab as saved. Earlier versions split a tab into several views, kept
/// `stacked` and `focused`; such a tab loads as one tab per view (see
/// [`SavedPanels`]). A tab is saved with its one view in `views`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedTab {
    id: u64,
    group: String,
    role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    home: Option<ProjectRef>,
    #[serde(default)]
    across: bool,
    views: Vec<Resource>,
    /// Read from state saved by earlier versions, never written.
    #[serde(default, rename = "stacked", skip_serializing)]
    _stacked: bool,
    /// The view an earlier version's split tab focused; never written.
    #[serde(default, skip_serializing)]
    focused: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    temporary: bool,
}

impl From<Tab> for SavedTab {
    fn from(tab: Tab) -> Self {
        Self {
            id: tab.id,
            group: tab.group,
            role: tab.role,
            home: tab.home,
            across: tab.across,
            views: vec![tab.view],
            _stacked: false,
            focused: 0,
            temporary: tab.temporary,
        }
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
            || tab.view.is_fixed()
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
#[serde(from = "SavedPanels")]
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

/// [`Panels`] as saved, read through [`From`] so that each tab holds one view.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SavedPanels {
    tabs: Vec<SavedTab>,
    next_id: u64,
    selected: BTreeMap<String, u64>,
    placement: BTreeMap<String, String>,
    presentation: BTreeMap<String, Presentation>,
}

impl From<SavedPanels> for Panels {
    /// Opens each tab that holds several views, as earlier versions saved
    /// a split tab, as one tab per view, in order and in the same group.
    /// The first view keeps the tab; the focused view's tab stays selected.
    /// An added view routes as a document or, for a session, as the tab
    /// did when that was an agent's or terminal's, else as a terminal. A
    /// saved tab with no view is dropped.
    fn from(saved: SavedPanels) -> Self {
        let mut panels = Self {
            tabs: Vec::with_capacity(saved.tabs.len()),
            next_id: saved.next_id,
            selected: saved.selected,
            placement: saved.placement,
            presentation: saved.presentation,
        };
        for saved in saved.tabs {
            let SavedTab { id, group, role, home, across, views, focused, temporary, .. } = saved;
            let mut views = views.into_iter();
            let Some(view) = views.next() else { continue };
            let first = Tab { id, group, role, home, across, view, temporary };
            panels.tabs.push(first.clone());
            for (index, view) in views.enumerate() {
                panels.next_id += 1;
                let id = panels.next_id;
                let role = match (&view, first.role) {
                    (Resource::File { .. }, _) => Role::Document,
                    (_, role @ (Role::Agent | Role::Terminal)) => role,
                    _ => Role::Terminal,
                };
                if index + 1 == focused {
                    for selected in panels.selected.values_mut().filter(|selected| **selected == first.id) {
                        *selected = id;
                    }
                }
                panels.tabs.push(Tab { id, role, view, temporary: false, ..first.clone() });
            }
        }
        panels
    }
}

impl Panels {
    pub fn tab(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    /// The tab showing a resource.
    pub fn find(&self, resource: &Resource) -> Option<u64> {
        self.tabs.iter().find(|tab| tab.view == *resource).map(|tab| tab.id)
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
        self.tabs.push(Tab { id, group: group.to_string(), role, home, across: false, view, temporary: false });
        id
    }

    /// Shows `new` where `old` is shown: each tab keeps its place, home and
    /// selection, and `old`'s remembered placement passes to `new`.
    pub fn replace(&mut self, old: &Resource, new: &Resource) {
        for tab in self.tabs.iter_mut().filter(|tab| tab.view == *old) {
            tab.view = new.clone();
        }
        if let Some(group) = self.placement.remove(&old.key()) {
            self.placement.insert(new.key(), group);
        }
    }

    /// The workspace `from` is called `to` now: its tabs, their home
    /// projects, and what is remembered under its resources' and projects'
    /// keys follow.
    pub fn rename_workspace(&mut self, from: &str, to: &str) {
        for tab in &mut self.tabs {
            tab.view.rename_workspace(from, to);
            if let Some(home) = &mut tab.home
                && home.workspace == from
            {
                to.clone_into(&mut home.workspace);
            }
        }
        // A resource's key is its kind, workspace and the rest.
        let resource_key = |key: String| match key.split_once(' ') {
            Some((kind, rest)) if rest.strip_prefix(from).is_some_and(|rest| rest.starts_with(' ')) => {
                format!("{kind} {to}{}", &rest[from.len()..])
            }
            _ => key,
        };
        self.placement =
            std::mem::take(&mut self.placement).into_iter().map(|(key, group)| (resource_key(key), group)).collect();
        self.presentation = std::mem::take(&mut self.presentation)
            .into_iter()
            .map(|(key, presentation)| (resource_key(key), presentation))
            .collect();
        // A group's selection in Focus mode is kept under the group, then
        // the active project's workspace and ID.
        let selected_key = |key: String| {
            let mut parts = key.rsplitn(3, ' ');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(project), Some(workspace), Some(group)) if workspace == from => {
                    format!("{group} {to} {project}")
                }
                _ => key,
            }
        };
        self.selected =
            std::mem::take(&mut self.selected).into_iter().map(|(key, tab)| (selected_key(key), tab)).collect();
    }

    /// Records where a tab's view lives now.
    pub fn remember(&mut self, id: u64) {
        if let Some(tab) = self.tab(id) {
            self.placement.insert(tab.view.key(), tab.group.clone());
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

    /// Moves a tab into a group before another tab of it, or after its
    /// last with none: a tab dropped among a strip's tabs.
    pub fn insert_tab(&mut self, id: u64, group: &str, before: Option<u64>, remember: bool) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else { return };
        let mut tab = self.tabs.remove(index);
        tab.group = group.to_string();
        let at = before
            .filter(|before| *before != id)
            .and_then(|before| self.tabs.iter().position(|tab| tab.id == before && tab.group == group));
        match at {
            Some(at) => self.tabs.insert(at, tab),
            None => self.tabs.push(tab),
        }
        if remember {
            self.remember(id);
        }
    }

    pub fn close_tab(&mut self, id: u64) {
        self.tabs.retain(|tab| tab.id != id);
        self.selected.retain(|_, selected| *selected != id);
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
        panels.close_tab(tab);
        assert_eq!(panels.tabs, Vec::new());
        assert_eq!(panels.placement["session alpha s1"], "documents", "kept for reopening");
        assert_eq!(panels.find(&session("s1")), None);
    }

    #[test]
    fn a_tab_inserted_goes_before_its_neighbour_or_last() {
        let mut panels = Panels::default();
        let [a, b, c] = ["s1", "s2", "s3"].map(|id| panels.open("agents", Role::Agent, None, session(id)));
        let d = panels.open("documents", Role::Agent, None, session("s4"));
        let ids = |panels: &Panels, group: &str| {
            panels.shown(group, &Filter::default()).map(|tab| tab.id).collect::<Vec<_>>()
        };
        panels.insert_tab(c, "agents", Some(a), false);
        assert_eq!(ids(&panels, "agents"), [c, a, b]);
        panels.insert_tab(d, "agents", Some(b), true);
        assert_eq!(ids(&panels, "agents"), [c, a, d, b]);
        assert_eq!(ids(&panels, "documents"), Vec::<u64>::new());
        assert_eq!(panels.placement["session alpha s4"], "agents", "remembered");
        panels.insert_tab(c, "agents", None, false);
        assert_eq!(ids(&panels, "agents"), [a, d, b, c]);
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
        let panels: Panels = toml::from_str(saved).unwrap();
        let tabs: Vec<(u64, &str, Role, &Resource)> =
            panels.tabs.iter().map(|tab| (tab.id, tab.group.as_str(), tab.role, &tab.view)).collect();
        assert_eq!(
            tabs,
            [
                (3, "terminals", Role::Terminal, &session("s1")),
                (8, "terminals", Role::Terminal, &session("s2")),
                (9, "terminals", Role::Document, &file),
            ]
        );
        assert!(panels.tabs.iter().all(|tab| tab.home == Some(home("p1"))));
        assert_eq!(panels.selected["terminals"], 9, "the focused view's tab stays selected");
        let text = toml::to_string(&panels).unwrap();
        assert!(!text.contains("stacked") && !text.contains("focused"), "{text}");
        assert_eq!(toml::from_str::<Panels>(&text).unwrap(), panels, "saved as it loaded");
    }
}
