//! Projects: each a name and an ordered list of folders and files, plus the
//! sessions started for it. Saved as `workspace.json` in the state
//! directory, with the closed folders an older Scryne kept there.
//!
//! A session names its project in its spec (`ShellSpec::project`), so the
//! layout carries it. A session whose project is gone joins the first one.
//! A project left with no item and no session is removed.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use gpui_kit::{App, AppContext, Context, Entity, Global, Subscription};
use serde::{Deserialize, Serialize};

use crate::sessions::Sessions;

/// A project's id: given once, never reused.
pub type ProjectId = u64;

/// Bumped when the file format changes. Version 1 (a folder list) is read
/// as one project; any other version is ignored, as on a first run.
pub const PROJECTS_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    /// Folders and files, in order.
    pub items: Vec<PathBuf>,
}

/// What `workspace.json` holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectsFile {
    pub version: u32,
    pub projects: Vec<Project>,
    /// The next project's id.
    pub next_id: ProjectId,
    /// Folders closed in an older Scryne, kept for Open recent.
    pub recent: Vec<PathBuf>,
}

/// `workspace.json` as version 1 wrote it.
#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct FolderList {
    open: Vec<PathBuf>,
    recent: Vec<PathBuf>,
}

impl ProjectsFile {
    /// One project holding `folders`, named after the first; none without
    /// folders.
    pub fn from_folders(folders: Vec<PathBuf>, recent: Vec<PathBuf>) -> Self {
        let mut file = Self { version: PROJECTS_VERSION, next_id: 1, recent, ..Self::default() };
        if let Some(first) = folders.first() {
            let name = name_of(first);
            file.create(name, folders);
        }
        file
    }

    pub fn parse(json: &str) -> anyhow::Result<Self> {
        let value: serde_json::Value = serde_json::from_str(json)?;
        match value.get("version").and_then(serde_json::Value::as_u64) {
            Some(2) => {
                let mut file: Self = serde_json::from_value(value)?;
                let max = file.projects.iter().map(|project| project.id).max().unwrap_or(0);
                file.next_id = file.next_id.max(max + 1);
                Ok(file)
            }
            Some(1) => {
                let list: FolderList = serde_json::from_value(value)?;
                Ok(Self { version: 1, ..Self::from_folders(list.open, list.recent) })
            }
            other => anyhow::bail!("version {other:?} is not {PROJECTS_VERSION}"),
        }
    }

    /// False when read from an older format, which the next save replaces.
    pub fn is_current(&self) -> bool {
        self.version == PROJECTS_VERSION
    }

    /// The saved projects, or `None` when there are none to use (a first run).
    pub fn load(path: &Path) -> Option<Self> {
        let json = std::fs::read_to_string(path).ok()?;
        Self::parse(&json).map_err(|err| eprintln!("scryne: ignoring {}: {err:#}", path.display())).ok()
    }

    fn create(&mut self, name: String, items: Vec<PathBuf>) -> ProjectId {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        let mut project = Project { id, name, items: Vec::new() };
        for item in items {
            if !project.items.contains(&item) {
                project.items.push(item);
            }
        }
        self.projects.push(project);
        id
    }
}

/// The last component of `path`, else the whole path.
pub fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The projects of this run. One per app, as a global entity the Projects
/// panel observes.
pub struct Projects {
    file: ProjectsFile,
    /// Where changes are saved; `None` saves nothing.
    path: Option<PathBuf>,
    /// Each session's project when last seen, to notice one that is gone.
    sessions: BTreeMap<u64, ProjectId>,
    _subscription: Option<Subscription>,
}

struct GlobalProjects(Entity<Projects>);
impl Global for GlobalProjects {}

impl Projects {
    /// `saved` is `workspace.json` (`None` on a first run, which makes one
    /// project of `seed`, the config's `folders`).
    pub fn new(saved: Option<ProjectsFile>, seed: Vec<PathBuf>, path: Option<PathBuf>) -> Self {
        let file = saved.unwrap_or_else(|| ProjectsFile::from_folders(seed, Vec::new()));
        Self { file, path, sessions: BTreeMap::new(), _subscription: None }
    }

    /// The global project list, created from `projects` and following
    /// [`Sessions`] from now on.
    pub fn set_global(projects: Projects, cx: &mut App) -> Entity<Self> {
        let entity = cx.new(|cx| {
            let mut projects = projects;
            let sessions = Sessions::global(cx);
            projects._subscription = Some(cx.observe(&sessions, |this: &mut Projects, _, cx| this.sync_sessions(cx)));
            projects
        });
        cx.set_global(GlobalProjects(entity.clone()));
        entity
    }

    /// The global project list, if a workspace has set one.
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalProjects>().map(|projects| projects.0.clone())
    }

    /// Every item of every project, once, in order (none before a
    /// workspace exists).
    pub fn paths(cx: &App) -> Vec<PathBuf> {
        Self::global(cx).map(|projects| projects.read(cx).items()).unwrap_or_default()
    }

    pub fn projects(&self) -> &[Project] {
        &self.file.projects
    }

    pub fn get(&self, id: ProjectId) -> Option<&Project> {
        self.file.projects.iter().find(|project| project.id == id)
    }

    fn get_mut(&mut self, id: ProjectId) -> Option<&mut Project> {
        self.file.projects.iter_mut().find(|project| project.id == id)
    }

    /// What is saved.
    pub fn file(&self) -> &ProjectsFile {
        &self.file
    }

    /// Every item of every project, once, in order.
    pub fn items(&self) -> Vec<PathBuf> {
        let mut items: Vec<PathBuf> = Vec::new();
        for item in self.file.projects.iter().flat_map(|project| &project.items) {
            if !items.contains(item) {
                items.push(item.clone());
            }
        }
        items
    }

    /// A new project at the end. Duplicate items are added once.
    pub fn create(&mut self, name: &str, items: Vec<PathBuf>) -> ProjectId {
        self.file.create(name.to_string(), items)
    }

    /// Add items at the end of a project, skipping those it holds. Returns
    /// whether anything was added.
    pub fn add_items(&mut self, id: ProjectId, items: impl IntoIterator<Item = PathBuf>) -> bool {
        let Some(project) = self.get_mut(id) else { return false };
        let mut added = false;
        for item in items {
            if !project.items.contains(&item) {
                project.items.push(item);
                added = true;
            }
        }
        added
    }

    /// Take an item out of a project. The project goes too when it has no
    /// item and no session left (`has_session`).
    pub fn remove_item(&mut self, id: ProjectId, item: &Path, has_session: impl Fn(ProjectId) -> bool) -> bool {
        let Some(project) = self.get_mut(id) else { return false };
        let before = project.items.len();
        project.items.retain(|path| path != item);
        let removed = project.items.len() != before;
        self.prune([id], has_session);
        removed
    }

    /// [`Self::remove_item`], keeping the project while a session Scryne
    /// knows belongs to it.
    pub fn take_item(&mut self, id: ProjectId, item: &Path) -> bool {
        let held: HashSet<ProjectId> = self.sessions.values().copied().collect();
        self.remove_item(id, item, |project| held.contains(&project))
    }

    /// Rename a project; an empty name (or only spaces) is refused.
    pub fn rename(&mut self, id: ProjectId, name: &str) -> bool {
        let name = name.trim();
        match self.get_mut(id) {
            Some(project) if !name.is_empty() => {
                project.name = name.to_string();
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, id: ProjectId) -> bool {
        let before = self.file.projects.len();
        self.file.projects.retain(|project| project.id != id);
        self.file.projects.len() != before
    }

    /// Remove those of `candidates` with no item and no session.
    pub fn prune(
        &mut self,
        candidates: impl IntoIterator<Item = ProjectId>,
        has_session: impl Fn(ProjectId) -> bool,
    ) -> bool {
        let empty: HashSet<ProjectId> = candidates
            .into_iter()
            .filter(|&id| self.get(id).is_some_and(|project| project.items.is_empty()) && !has_session(id))
            .collect();
        self.file.projects.retain(|project| !empty.contains(&project.id));
        !empty.is_empty()
    }

    /// The first project holding `path` as an item, else the first holding
    /// it inside an item.
    pub fn first_holding(&self, path: &Path) -> Option<ProjectId> {
        let projects = &self.file.projects;
        projects
            .iter()
            .find(|project| project.items.iter().any(|item| item == path))
            .or_else(|| projects.iter().find(|project| project.items.iter().any(|item| path.starts_with(item))))
            .map(|project| project.id)
    }

    /// What `scryne PATH` opens: the first project holding it (see
    /// [`Self::first_holding`]), else a new one named after it holding it.
    pub fn open_path(&mut self, path: &Path) -> ProjectId {
        match self.first_holding(path) {
            Some(id) => id,
            None => self.create(&name_of(path), vec![path.to_path_buf()]),
        }
    }

    /// The project a session whose project is gone joins: the first one,
    /// else a new one named after its start directory.
    pub fn adopt(&mut self, cwd: Option<&Path>) -> ProjectId {
        if let Some(project) = self.file.projects.first() {
            project.id
        } else {
            let home = crate::paths::home();
            self.create(&name_of(cwd.unwrap_or(&home)), Vec::new())
        }
    }

    /// Give each session with no project (or a gone one) a project, and
    /// remove the projects that lost their last session and have no item.
    fn sync_sessions(&mut self, cx: &mut Context<Self>) {
        let sessions = Sessions::global(cx).read(cx).all();
        let mut changed = false;
        let mut now = BTreeMap::new();
        for session in sessions {
            let (id, project, cwd) = {
                let session = session.read(cx);
                (session.id, session.spec.project, session.spec.cwd.clone())
            };
            let project = if let Some(project) = project.filter(|&project| self.get(project).is_some()) {
                project
            } else {
                let project = self.adopt(cwd.as_deref());
                session.update(cx, |session, _| session.spec.project = Some(project));
                changed = true;
                project
            };
            now.insert(id, project);
        }
        let left: Vec<ProjectId> =
            self.sessions.iter().filter(|(id, _)| !now.contains_key(id)).map(|(_, &project)| project).collect();
        let held: HashSet<ProjectId> = now.values().copied().collect();
        changed |= self.prune(left, |project| held.contains(&project));
        self.sessions = now;
        if changed {
            self.changed(cx);
        }
    }

    /// Whether a session Scryne still knows belongs to `id`.
    pub fn has_session(&self, id: ProjectId) -> bool {
        self.sessions.values().any(|&project| project == id)
    }

    /// Where the projects are saved (`workspace.json`), if anywhere.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Save to `path` from now on (`None`: not at all).
    pub fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    /// The name of the project `id` (a session's, in its tooltip).
    pub fn name(id: Option<ProjectId>, cx: &App) -> Option<String> {
        let projects = Self::global(cx)?;
        projects.read(cx).get(id?).map(|project| project.name.clone())
    }

    /// Save and tell observers.
    pub fn changed(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.save() {
            eprintln!("scryne: could not save the projects: {err:#}");
        }
        cx.notify();
    }

    /// Write `workspace.json`, if this list has a path.
    pub fn save(&self) -> anyhow::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let file = ProjectsFile { version: PROJECTS_VERSION, ..self.file.clone() };
        std::fs::write(path, serde_json::to_string_pretty(&file)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{PROJECTS_VERSION, Projects, ProjectsFile};

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    fn names(projects: &Projects) -> Vec<&str> {
        projects.projects().iter().map(|project| project.name.as_str()).collect()
    }

    fn no_sessions(_: u64) -> bool {
        false
    }

    #[test]
    fn projects_keep_the_order_they_were_made_in() {
        let mut p = Projects::new(None, Vec::new(), None);
        let found = p.projects();
        assert!(found.is_empty(), "{found:?}");
        let a = p.create("A", paths(&["/a"]));
        let b = p.create("B", paths(&["/b", "/b"]));
        assert_eq!(names(&p), ["A", "B"]);
        assert_ne!(a, b);
        assert_eq!(p.get(b).unwrap().items, paths(&["/b"]));
        // Ids are not reused.
        p.remove(b);
        assert_ne!(p.create("C", Vec::new()), b);
    }

    #[test]
    fn items_add_once_and_any_folder_can_be_in_any_project() {
        let mut p = Projects::new(None, Vec::new(), None);
        let a = p.create("A", paths(&["/src"]));
        let b = p.create("B", paths(&["/src/scryne"]));
        // Inside, holding, or the same as another item: all allowed.
        assert!(p.add_items(b, paths(&["/src", "/src/scryne/app"])));
        assert!(!p.add_items(b, paths(&["/src"])));
        assert!(p.add_items(a, paths(&["/src/scryne/app/Cargo.toml"])));
        assert_eq!(p.get(b).unwrap().items, paths(&["/src/scryne", "/src", "/src/scryne/app"]));
        assert_eq!(p.items(), paths(&["/src", "/src/scryne/app/Cargo.toml", "/src/scryne", "/src/scryne/app"]));
        assert!(p.remove_item(b, Path::new("/src"), no_sessions));
        assert!(!p.remove_item(b, Path::new("/src"), no_sessions));
        assert_eq!(p.get(b).unwrap().items, paths(&["/src/scryne", "/src/scryne/app"]));
    }

    #[test]
    fn rename_refuses_an_empty_name() {
        let mut p = Projects::new(None, Vec::new(), None);
        let a = p.create("A", Vec::new());
        assert!(!p.rename(a, "  "));
        assert!(p.rename(a, " tunnels "));
        assert_eq!(names(&p), ["tunnels"]);
    }

    #[test]
    fn a_project_with_no_item_and_no_session_is_removed() {
        let mut p = Projects::new(None, Vec::new(), None);
        let a = p.create("A", paths(&["/a"]));
        let b = p.create("B", paths(&["/b"]));
        // Its last item goes while a session remains: it stays.
        assert!(p.remove_item(a, Path::new("/a"), |id| id == a));
        assert_eq!(names(&p), ["A", "B"]);
        // Then the session goes.
        assert!(p.prune([a], no_sessions));
        assert_eq!(names(&p), ["B"]);
        assert!(p.remove_item(b, Path::new("/b"), no_sessions));
        let found = p.projects();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn taking_the_last_item_keeps_a_project_with_a_session() {
        let mut p = Projects::new(None, Vec::new(), None);
        let a = p.create("A", paths(&["/a"]));
        let b = p.create("B", paths(&["/b"]));
        p.sessions.insert(7, b);
        assert!(p.take_item(a, Path::new("/a")));
        assert!(p.take_item(b, Path::new("/b")));
        assert_eq!(names(&p), ["B"]);
        assert!(!p.take_item(b, Path::new("/b")));
    }

    #[test]
    fn a_folder_list_is_read_as_one_project() {
        let v1 = r#"{ "version": 1, "open": ["/w/scryne", "/w/other"], "recent": ["/w/old"] }"#;
        let file = ProjectsFile::parse(v1).unwrap();
        assert_eq!(file.projects.len(), 1);
        assert_eq!(file.projects[0].name, "scryne");
        assert_eq!(file.projects[0].items, paths(&["/w/scryne", "/w/other"]));
        assert_eq!(file.recent, paths(&["/w/old"]));
        // Read from an older format, so it is written back as version 2.
        assert!(!file.is_current());
        assert!(ProjectsFile::parse(r#"{ "version": 2, "projects": [] }"#).unwrap().is_current());
        // No folders: no project, and the closed folders are kept.
        let file = ProjectsFile::parse(r#"{ "version": 1, "open": [], "recent": ["/w/old"] }"#).unwrap();
        assert!(file.projects.is_empty(), "{:?}", file.projects);
        assert_eq!(file.recent, paths(&["/w/old"]));
        assert!(ProjectsFile::parse(r#"{ "version": 3 }"#).is_err());
        assert!(ProjectsFile::parse("not json").is_err());
    }

    #[test]
    fn the_file_round_trips_with_its_closed_folders() {
        let mut p = Projects::new(
            ProjectsFile::parse(r#"{ "version": 1, "open": ["/a"], "recent": ["/r"] }"#).ok(),
            Vec::new(),
            None,
        );
        let b = p.create("B", paths(&["/b"]));
        p.rename(b, "tunnels");
        let json = serde_json::to_string(&ProjectsFile { version: PROJECTS_VERSION, ..p.file().clone() }).unwrap();
        let again = ProjectsFile::parse(&json).unwrap();
        assert_eq!(again.projects, p.file().projects);
        assert_eq!(again.recent, paths(&["/r"]));
        let mut p = Projects::new(Some(again), Vec::new(), None);
        assert!(p.create("C", Vec::new()) > b);
    }

    #[test]
    fn a_first_run_makes_one_project_of_the_seed() {
        let p = Projects::new(None, paths(&["/w/a", "/w/b"]), None);
        assert_eq!(names(&p), ["a"]);
        assert_eq!(p.projects()[0].items, paths(&["/w/a", "/w/b"]));
        // A saved file wins over the seed.
        let saved = ProjectsFile::parse(r#"{ "version": 2, "projects": [] }"#).ok();
        let projects = Projects::new(saved, paths(&["/w/a"]), None);
        assert!(projects.projects().is_empty(), "{:?}", projects.projects());
    }

    #[test]
    fn a_path_opens_in_the_first_project_holding_it_else_its_own() {
        let mut p = Projects::new(None, Vec::new(), None);
        let a = p.create("A", paths(&["/src"]));
        let b = p.create("B", paths(&["/src/scryne", "/src/scryne/app"]));
        // As an item first, else inside one.
        assert_eq!(p.open_path(Path::new("/src/scryne")), b);
        assert_eq!(p.open_path(Path::new("/src/dragon")), a);
        let x = p.open_path(Path::new("/tmp/x"));
        assert_eq!(p.get(x).unwrap().name, "x");
        assert_eq!(p.get(x).unwrap().items, paths(&["/tmp/x"]));
        assert_eq!(p.open_path(Path::new("/tmp/x")), x);
        assert_eq!(names(&p), ["A", "B", "x"]);
    }

    #[test]
    fn a_session_whose_project_is_gone_joins_the_first_else_a_new_one() {
        let mut p = Projects::new(None, Vec::new(), None);
        let made = p.adopt(Some(Path::new("/w/tunnels")));
        assert_eq!(names(&p), ["tunnels"]);
        assert_eq!(p.adopt(Some(Path::new("/elsewhere"))), made);
    }
}
