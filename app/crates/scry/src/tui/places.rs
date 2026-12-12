//! Files and folders as file actions see them: the daemon host's path, the
//! registered root and the components under it, the project, paths
//! relative to project roots, and the launch profiles New shell here and
//! New agent here offer.

use scryne_protocol::types::{Id, Location, Name, Row};
use serde_json::Value;

use super::app::App;
use super::commands::Item;
use super::model::{Workspace, field};

/// A file or folder a file action targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The workspace's connection name.
    pub workspace: String,
    /// The daemon host's native absolute path.
    pub path: String,
    pub folder: bool,
    /// The registered root it is in, and the components under it.
    pub root: Id,
    pub segments: Vec<String>,
    /// The host's path separator.
    pub separator: char,
    /// The project it belongs to, when known.
    pub project: Option<Id>,
}

impl Place {
    /// Where a session started here runs: the folder itself, or a file's
    /// folder.
    pub fn cwd(&self, workspace_id: &Id) -> Location {
        let take = if self.folder { self.segments.len() } else { self.segments.len().saturating_sub(1) };
        Location {
            workspace_id: workspace_id.clone(),
            root_id: self.root.clone(),
            segments: self.segments[..take].iter().map(Name::utf8).collect(),
        }
    }

    /// The folder's path, for display.
    pub fn folder_path(&self) -> String {
        if self.folder {
            return self.path.clone();
        }
        self.path.rsplit_once(self.separator).map_or_else(|| self.path.clone(), |(parent, _)| parent.to_string())
    }
}

/// A root's path separator: Windows hosts use `\`.
pub fn separator(root: &Row) -> char {
    if field(root, "platform") == Some("windows") { '\\' } else { '/' }
}

/// A root's path without a trailing separator.
fn root_path(root: &Row) -> Option<String> {
    let path = field(root, "displayPath")?;
    let trimmed = path.trim_end_matches(['/', '\\']);
    Some(if trimmed.is_empty() { path.to_string() } else { trimmed.to_string() })
}

/// The components of `path` under `root`, if it is inside it.
pub(super) fn under(root: &Row, path: &str) -> Option<Vec<String>> {
    let base = root_path(root)?;
    let sensitive = root.value.get("caseSensitive").and_then(Value::as_bool).unwrap_or(true);
    let head = path.get(..base.len())?;
    let same = if sensitive { head == base } else { head.eq_ignore_ascii_case(&base) };
    if !same {
        return None;
    }
    let rest = &path[base.len()..];
    if rest.is_empty() {
        return Some(Vec::new());
    }
    let windows = separator(root) == '\\';
    let rest = rest.strip_prefix('/').or_else(|| if windows { rest.strip_prefix('\\') } else { None })?;
    let parts = rest.split(|c| c == '/' || (windows && c == '\\')).filter(|part| !part.is_empty());
    Some(parts.map(str::to_string).collect())
}

/// The innermost root containing a host path, and the components under it.
pub fn locate<'a>(workspace: &'a Workspace, path: &str) -> Option<(&'a Row, Vec<String>)> {
    workspace
        .rows_of("root")
        .filter_map(|root| Some((root, under(root, path)?)))
        .min_by_key(|(_, segments)| segments.len())
}

/// The project listing a root, for an open file.
fn project_holding(workspace: &Workspace, root: &Id) -> Option<Id> {
    workspace
        .projects()
        .into_iter()
        .find(|project| workspace.roots_of(&project.id).iter().any(|listed| listed.id == *root))
        .map(|project| project.id.clone())
}

impl App {
    /// The file or folder an item stands for.
    pub fn place(&self, item: &Item) -> Option<Place> {
        let (name, path, folder, project) = match item {
            Item::Change { workspace, project, repository, path } => {
                (workspace, self.change_path(workspace, repository, path), false, Some(project.clone()))
            }
            Item::Root { workspace, project, root } => {
                let space = self.workspace(workspace)?;
                (workspace, root_path(space.row("root", root)?)?, true, Some(project.clone()))
            }
            Item::Entry { workspace, project, root, segments, folder } => {
                let space = self.workspace(workspace)?;
                let path = super::browse::host_path(space.row("root", root)?, segments)?;
                (workspace, path, *folder, Some(project.clone()))
            }
            Item::Project(workspace, project) | Item::Files { workspace, project } => {
                let space = self.workspace(workspace)?;
                let root = space.roots_of(project).into_iter().next()?;
                (workspace, root_path(root)?, true, Some(project.clone()))
            }
            Item::File { workspace, path } => {
                let home = self
                    .panels()
                    .find(&super::panels::Resource::File { workspace: workspace.clone(), path: path.clone() })
                    .and_then(|tab| self.panels().tab(tab))
                    .and_then(|tab| tab.home.as_ref())
                    .and_then(|home| Id::new(&home.project).ok());
                (workspace, path.clone(), false, home)
            }
            Item::None | Item::Workspace(_) | Item::Session { .. } | Item::Profile { .. } => return None,
        };
        let space = self.workspace(name)?;
        let (root, segments) = locate(space, &path)?;
        let project = project.or_else(|| project_holding(space, &root.id));
        Some(Place {
            workspace: name.clone(),
            path,
            folder,
            root: root.id.clone(),
            segments,
            separator: separator(root),
            project,
        })
    }

    /// The folder a session runs in, as a place in the session's own
    /// project (none for one under No project): what New file, New agent
    /// and New shell from an agent or shell act in.
    pub fn session_place(&self, workspace: &str, project: Option<&Id>, session: &Id) -> Option<Place> {
        let space = self.workspace(workspace)?;
        let row = space.row("session", session)?;
        let location = super::model::session_location(row)?;
        let root = space.row("root", &location.root_id)?;
        // A name that is not UTF-8 cannot be carried as a segment here.
        let segments = location
            .segments
            .iter()
            .map(|name| (name.encoding == scryne_protocol::types::NameEncoding::Utf8).then(|| name.value.clone()))
            .collect::<Option<Vec<String>>>()?;
        Some(Place {
            workspace: workspace.to_string(),
            path: space.session_path(row)?,
            folder: true,
            root: root.id.clone(),
            segments,
            separator: separator(root),
            project: project.cloned(),
        })
    }

    /// The path an item stands for: a file's, folder's or project's place,
    /// or where a session runs.
    pub fn item_path(&self, item: &Item) -> Option<String> {
        if let Item::Session { workspace, session, .. } = item {
            let space = self.workspace(workspace)?;
            return space.session_path(space.row("session", session)?);
        }
        self.place(item).map(|place| place.path)
    }

    /// Paths relative to each root of the place's project that holds it,
    /// labelled by the root; any root of the workspace when no project root
    /// does. A root itself has no relative path.
    pub fn relative_paths(&self, place: &Place) -> Vec<(String, String)> {
        let Some(space) = self.workspace(&place.workspace) else { return Vec::new() };
        let project_roots: Vec<&Row> =
            place.project.as_ref().map(|project| space.roots_of(project)).unwrap_or_default();
        let relative = |roots: Vec<&Row>| -> Vec<(String, String)> {
            roots
                .into_iter()
                .filter_map(|root| {
                    let segments = under(root, &place.path)?;
                    (!segments.is_empty())
                        .then(|| (root_path(root).unwrap_or_default(), segments.join(&separator(root).to_string())))
                })
                .collect()
        };
        let found = relative(project_roots);
        if found.is_empty() { relative(space.rows_of("root").collect()) } else { found }
    }

    /// A workspace's launch profiles of a kind, agents (by their `agent`
    /// mark, whatever their origin) or the rest: the settings file's by
    /// name, then the detected ones by name, each with what it runs; a
    /// detected one with the program it resolved to, and the byte of the
    /// detail where that path starts.
    pub fn profiles(&self, workspace: &str, agent: bool) -> Vec<(Id, String, String, Option<usize>)> {
        const DETECTED: &str = "detected · ";
        let Some(space) = self.workspace(workspace) else { return Vec::new() };
        let mut profiles: Vec<(bool, Id, String, String)> = space
            .rows_of("profile")
            .filter(|row| (row.value.get("agent").and_then(Value::as_bool) == Some(true)) == agent)
            .map(|row| {
                let name = field(row, "name").unwrap_or(row.id.as_str()).to_string();
                let detected = field(row, "origin") == Some("detected");
                let detail = if detected {
                    field(row, "path").map_or_else(|| "detected".to_string(), |path| format!("{DETECTED}{path}"))
                } else {
                    let kind = field(row, "kind").unwrap_or("profile");
                    let what = field(row, "command")
                        .map(str::to_string)
                        .or_else(|| {
                            row.value
                                .get("program")
                                .and_then(Value::as_array)
                                .map(|program| program.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
                        })
                        .unwrap_or_default();
                    if what.is_empty() { kind.to_string() } else { format!("{kind} · {what}") }
                };
                (detected, row.id.clone(), name, detail)
            })
            .collect();
        profiles.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)).then_with(|| a.1.cmp(&b.1)));
        profiles
            .into_iter()
            .map(|(detected, id, name, detail)| {
                let path = (detected && detail.starts_with(DETECTED)).then_some(DETECTED.len());
                (id, name, detail, path)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::model::fixtures::row;
    use serde_json::json;

    fn root(path: &str, platform: &str, sensitive: bool) -> Row {
        row("root", "r1", json!({"displayPath": path, "platform": platform, "caseSensitive": sensitive}))
    }

    #[test]
    fn paths_split_under_their_root_by_the_hosts_rules() {
        let unix = root("/w/atlas/", "unix", true);
        assert_eq!(under(&unix, "/w/atlas/docs/a.md"), Some(vec!["docs".into(), "a.md".into()]));
        assert_eq!(under(&unix, "/w/atlas"), Some(Vec::new()));
        assert_eq!(under(&unix, "/w/atlas2/a.md"), None, "a sibling with the same prefix");
        assert_eq!(under(&unix, "/W/atlas/a.md"), None);
        let windows = root(r"C:\w\atlas", "windows", false);
        assert_eq!(under(&windows, r"c:\W\atlas\docs\a.md"), Some(vec!["docs".into(), "a.md".into()]));
        assert_eq!(separator(&windows), '\\');
    }

    #[test]
    fn a_files_session_starts_in_its_folder_and_a_folders_in_itself() {
        let place = Place {
            workspace: "alpha".into(),
            path: "/w/atlas/docs/a.md".into(),
            folder: false,
            root: Id::new("r1").unwrap(),
            segments: vec!["docs".into(), "a.md".into()],
            separator: '/',
            project: None,
        };
        let cwd = place.cwd(&Id::new("w1").unwrap());
        assert_eq!(cwd.segments, [Name::utf8("docs")]);
        assert_eq!(place.folder_path(), "/w/atlas/docs");
        let folder = Place { folder: true, path: "/w/atlas/docs".into(), segments: vec!["docs".into()], ..place };
        assert_eq!(folder.cwd(&Id::new("w1").unwrap()).segments, [Name::utf8("docs")]);
    }
}
