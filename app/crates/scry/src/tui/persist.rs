//! Client state: `tui-state.toml` in the client state directory. It holds
//! the active layout as the user adjusted it, closed areas per project,
//! remembered placement, the open tabs (explicitly closed ones are simply
//! absent), focus, navigator disclosure, recent commands, the workspaces
//! removed from the navigator, the languages chosen for files and each
//! project's recently opened files, and the terminal programs told that
//! they lack the kitty keyboard protocol. The daemon never sees it; two
//! clients keep their own.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::layout::Definition;
use super::panels::Panels;

/// The navigator's disclosure: Focus mode, the active project and what is
/// expanded or collapsed, by workspace connection name and IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Disclosure {
    pub focus_mode: Option<bool>,
    pub active: Option<(String, String)>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub focus_collapsed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collapsed_groups: Vec<super::navigator::GroupKey>,
    pub collapsed_workspaces: Vec<String>,
    pub expanded_projects: Vec<(String, String)>,
    /// Folders shown expanded: workspace, project, root and the names below
    /// the root (none for a project folder's own row).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expanded_folders: Vec<(String, String, String, Vec<String>)>,
    /// Each project's Files filter that is not the default.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files_filters: Vec<SavedFilter>,
    /// Workspace, project and section name, from before 018's groups:
    /// read so older state still loads, then ignored and never written.
    #[serde(skip_serializing)]
    pub collapsed_sections: Vec<(String, String, String)>,
}

/// A project's Files filter: Changed or All, the name filter's text and
/// Show hidden files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedFilter {
    pub workspace: String,
    pub project: String,
    #[serde(default)]
    pub changed: bool,
    #[serde(default)]
    pub text: String,
    #[serde(default = "shown")]
    pub hidden: bool,
}

fn shown() -> bool {
    true
}

/// The areas a project closed, by workspace connection name and project ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClosedAreas {
    pub workspace: String,
    pub project: String,
    pub areas: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct State {
    pub version: u32,
    /// The active named layout.
    pub layout: Option<String>,
    /// Its runtime geometry: sizes, splits and destination changes.
    pub definition: Option<Definition>,
    /// Areas closed with no active project; before 019, every closed area.
    pub hidden_areas: Vec<String>,
    /// Areas closed in each project.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub closed_areas: Vec<ClosedAreas>,
    pub splits: u32,
    pub panels: Panels,
    pub focus: Option<String>,
    pub navigator: Disclosure,
    /// Recent command IDs, newest first.
    pub recent: Vec<String>,
    /// Workspaces removed from the navigator, by connection profile name:
    /// their profiles and tokens stay, and no worker connects them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_workspaces: Vec<String>,
    /// Languages chosen with Set language…: workspace connection name,
    /// path on its host and the syntax's name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<(String, String, String)>,
    /// The files each project opened, newest first: workspace connection
    /// name, project ID and paths on its host.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_files: Vec<(String, String, Vec<String>)>,
    /// The terminal programs already told that they lack the kitty
    /// keyboard protocol, each by its `TERM_PROGRAM`, else its `TERM`
    /// (spec 022, Terminal checks 2).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub told_terminals: Vec<String>,
}

pub fn path(state: &Path) -> PathBuf {
    state.join("tui-state.toml")
}

/// The saved state; none when there is no file yet.
pub fn load(path: &Path) -> Result<Option<State>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map(Some).map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

pub fn to_text(state: &State) -> Result<String, String> {
    toml::to_string(state).map_err(|error| error.to_string())
}

/// Writes the state through a temporary file, so a crash leaves the old
/// state or the new one.
pub fn save(path: &Path, state: &State) -> io::Result<()> {
    let text = to_text(state).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("toml.partial");
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, path)
}

#[cfg(test)]
mod tests {
    use super::super::layout::{Layouts, Role};
    use super::super::panels::{ProjectRef, Resource};
    use super::*;

    #[test]
    fn state_round_trips_through_a_file() {
        let layouts = Layouts::built_in();
        let mut panels = Panels::default();
        let tab = panels.open(
            "agents",
            Role::Agent,
            Some(ProjectRef { workspace: "alpha".into(), project: "p1".into() }),
            Resource::Session { workspace: "alpha".into(), session: "s1".into() },
        );
        panels.open(
            "documents",
            Role::Document,
            None,
            Resource::File { workspace: "alpha".into(), path: "/s/a.md".into() },
        );
        panels.move_tab(tab, "documents", true);
        let state = State {
            version: 1,
            layout: Some("agents-centered".into()),
            definition: Some(layouts.layouts["agents-centered"].clone()),
            hidden_areas: vec!["terminals".into()],
            closed_areas: vec![ClosedAreas {
                workspace: "alpha".into(),
                project: "p1".into(),
                areas: vec!["agents".into()],
            }],
            splits: 2,
            panels,
            focus: Some("documents".into()),
            navigator: Disclosure {
                focus_mode: Some(true),
                active: Some(("alpha".into(), "p1".into())),
                focus_collapsed: true,
                collapsed_groups: vec![],
                collapsed_workspaces: vec!["beta".into()],
                expanded_projects: Vec::new(),
                expanded_folders: vec![
                    ("alpha".into(), "p1".into(), "r1".into(), Vec::new()),
                    ("alpha".into(), "p1".into(), "r1".into(), vec!["docs".into(), "notes".into()]),
                ],
                files_filters: vec![
                    SavedFilter {
                        workspace: "alpha".into(),
                        project: "p1".into(),
                        changed: true,
                        text: "design".into(),
                        hidden: false,
                    },
                    SavedFilter {
                        workspace: "beta".into(),
                        project: "p9".into(),
                        changed: false,
                        text: String::new(),
                        hidden: true,
                    },
                ],
                collapsed_sections: Vec::new(),
            },
            recent: vec!["view.split-right".into()],
            hidden_workspaces: vec!["gamma".into()],
            languages: vec![("alpha".into(), "/s/notes.txt".into(), "Rust".into())],
            recent_files: vec![("alpha".into(), "p1".into(), vec!["/s/b.md".into(), "/s/a.md".into()])],
            told_terminals: vec!["Apple_Terminal".into(), "xterm-256color".into()],
        };
        let dir = std::env::temp_dir().join(format!("scry-tui-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = path(&dir);
        assert_eq!(load(&file).unwrap(), None);
        save(&file, &state).unwrap();
        assert_eq!(load(&file).unwrap(), Some(state));
        // Collapsed sections from before 018 still load, and are not written again.
        let earlier = "version = 1\n[navigator]\ncollapsed_sections = [[\"alpha\", \"p1\", \"Files\"]]\n";
        std::fs::write(&file, earlier).unwrap();
        let loaded = load(&file).unwrap().unwrap();
        assert_eq!(loaded.navigator.collapsed_sections.len(), 1);
        assert!(!to_text(&loaded).unwrap().contains("collapsed_sections"));
        assert!(loaded.languages.is_empty() && loaded.recent_files.is_empty(), "older state has neither");
        assert!(loaded.told_terminals.is_empty(), "nor a terminal told");
        std::fs::write(&file, "version = 1\nsurprise = true\n").unwrap();
        assert!(load(&file).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
