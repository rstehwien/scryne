//! The workspace folders: the open folders in order, and the folders closed
//! lately, newest first. Saved as `workspace.json` in the state directory.
//!
//! A folder named on the command line is open for that run only: it comes
//! first, and it is saved only if it was already open before.

use std::path::{Path, PathBuf};

use gpui_kit::*;
use serde::{Deserialize, Serialize};

/// How many closed folders Open recent keeps.
pub const RECENT_CAP: usize = 20;

/// Bumped when the file format changes; a file with another version is
/// ignored, as on a first run.
pub const FOLDERS_VERSION: u32 = 1;

/// What `workspace.json` holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderList {
    pub version: u32,
    pub open: Vec<PathBuf>,
    pub recent: Vec<PathBuf>,
}

impl FolderList {
    pub fn parse(json: &str) -> anyhow::Result<Self> {
        let list: Self = serde_json::from_str(json)?;
        anyhow::ensure!(list.version == FOLDERS_VERSION, "version {} is not {FOLDERS_VERSION}", list.version);
        Ok(list)
    }

    /// The saved list, or `None` when there is none to use (a first run).
    pub fn load(path: &Path) -> Option<Self> {
        let json = std::fs::read_to_string(path).ok()?;
        Self::parse(&json)
            .map_err(|err| eprintln!("scryne: ignoring {}: {err:#}", path.display()))
            .ok()
    }
}

/// The folders open in this run. One per app, as a global entity the
/// Explorer observes.
pub struct WorkspaceFolders {
    saved: FolderList,
    /// The command-line folder, shown first.
    first: Option<PathBuf>,
    /// Where changes are saved; `None` saves nothing.
    path: Option<PathBuf>,
}

struct GlobalFolders(Entity<WorkspaceFolders>);
impl Global for GlobalFolders {}

impl WorkspaceFolders {
    /// `saved` is `workspace.json` (`None` on a first run, which opens
    /// `seed`, the config's `folders`); `first` is the command-line folder.
    pub fn new(saved: Option<FolderList>, seed: Vec<PathBuf>, first: Option<PathBuf>, path: Option<PathBuf>) -> Self {
        let saved = saved.unwrap_or(FolderList { version: FOLDERS_VERSION, open: seed, recent: Vec::new() });
        let mut this = Self { saved, first: None, path };
        keep_apart(&mut this.saved.open);
        this.first = first;
        this
    }

    /// The global folder list, if a workspace has set one.
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalFolders>().map(|folders| folders.0.clone())
    }

    pub fn set_global(folders: Entity<Self>, cx: &mut App) {
        cx.set_global(GlobalFolders(folders));
    }

    /// The open folders of the global list, in order (none before a
    /// workspace exists).
    pub fn current(cx: &App) -> Vec<PathBuf> {
        Self::global(cx).map(|folders| folders.read(cx).open()).unwrap_or_default()
    }

    /// The open folders, the command-line one first. Saved folders never
    /// nest; one that nests with the command-line folder is left out for
    /// this run, so the Explorer shows each path once.
    pub fn open(&self) -> Vec<PathBuf> {
        let mut open: Vec<PathBuf> = Vec::new();
        for folder in self.first.iter().chain(&self.saved.open) {
            if !open.iter().any(|path| nests(path, folder)) {
                open.push(folder.clone());
            }
        }
        open
    }

    /// Closed folders, newest first. The command-line folder is left out
    /// while it is open, but stays in the saved list.
    pub fn recent(&self) -> Vec<PathBuf> {
        self.saved.recent.iter().filter(|path| Some(*path) != self.first.as_ref()).cloned().collect()
    }

    /// The folder to select at startup: the command-line one.
    pub fn first(&self) -> Option<&Path> {
        self.first.as_deref()
    }

    /// What is saved: the open folders without a command-line folder that
    /// was not already open.
    pub fn saved(&self) -> &FolderList {
        &self.saved
    }

    /// Add folders at the end, skipping those already open, and save.
    pub fn add(&mut self, folders: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) -> bool {
        let added = self.add_paths(folders);
        if added {
            self.changed(cx);
        }
        added
    }

    /// Close an open folder, which becomes the newest recent one, and save.
    pub fn close(&mut self, folder: &Path, cx: &mut Context<Self>) -> bool {
        let closed = self.remove(folder);
        if closed {
            self.changed(cx);
        }
        closed
    }

    /// [`Self::add`] without saving. Returns whether anything was added.
    /// A folder inside an open one is not added (the Explorer already shows
    /// it); a folder holding open ones closes them and takes their place.
    pub fn add_paths(&mut self, folders: impl IntoIterator<Item = PathBuf>) -> bool {
        let mut added = false;
        for folder in folders {
            let open = self.open();
            if open.iter().any(|path| folder.starts_with(path)) {
                continue;
            }
            // Open ones first, then any the command-line folder hid.
            let mut inner: Vec<PathBuf> = Vec::new();
            for path in open.iter().chain(&self.saved.open) {
                if path.starts_with(&folder) && !inner.contains(path) {
                    inner.push(path.clone());
                }
            }
            for path in &inner {
                self.forget(path);
            }
            self.saved.recent.retain(|path| *path != folder);
            self.saved.open.push(folder);
            added = true;
        }
        added
    }

    /// [`Self::close`] without saving. Returns whether it was open.
    pub fn remove(&mut self, folder: &Path) -> bool {
        if !self.open().iter().any(|path| path == folder) {
            return false;
        }
        self.forget(folder);
        true
    }

    /// Take `folder` out of the open list, hidden or not, and make it the
    /// newest recent one.
    fn forget(&mut self, folder: &Path) {
        if self.first.as_deref() == Some(folder) {
            self.first = None;
        }
        self.saved.open.retain(|path| path != folder);
        self.saved.recent.retain(|path| path != folder);
        self.saved.recent.insert(0, folder.to_path_buf());
        self.saved.recent.truncate(RECENT_CAP);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = self.save() {
            eprintln!("scryne: could not save the folder list: {err:#}");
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
        std::fs::write(path, serde_json::to_string_pretty(&self.saved)?)?;
        Ok(())
    }
}

/// Whether one of two folders holds the other (or they are the same).
fn nests(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Drop each folder that is, holds or sits inside an earlier one.
fn keep_apart(paths: &mut Vec<PathBuf>) {
    let mut kept: Vec<PathBuf> = Vec::new();
    paths.retain(|path| {
        let apart = !kept.iter().any(|earlier| nests(earlier, path));
        if apart {
            kept.push(path.clone());
        }
        apart
    });
}

/// The open folder holding `path`: the deepest, when folders nest.
pub fn folder_of<'a>(path: &Path, folders: &'a [PathBuf]) -> Option<&'a PathBuf> {
    folders.iter().filter(|folder| path.starts_with(folder)).max_by_key(|folder| folder.components().count())
}

/// `path` as the workspace shows it: relative to its folder, after the
/// folder's name when several folders are open. A path outside every folder
/// is shown whole.
pub fn display_path(path: &Path, folders: &[PathBuf]) -> String {
    let Some(folder) = folder_of(path, folders) else {
        return path.display().to_string();
    };
    let rest = path.strip_prefix(folder).unwrap_or(path);
    let name = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    match (folders.len(), rest.as_os_str().is_empty()) {
        (1, true) => path.display().to_string(),
        (1, false) => rest.display().to_string(),
        (_, true) => name,
        (_, false) => format!("{name}/{}", rest.display()),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{FOLDERS_VERSION, FolderList, RECENT_CAP, WorkspaceFolders, display_path, folder_of};

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn the_file_round_trips_and_other_versions_are_ignored() {
        let list = FolderList { version: FOLDERS_VERSION, open: paths(&["/a", "/b"]), recent: paths(&["/c"]) };
        let json = serde_json::to_string(&list).unwrap();
        assert_eq!(FolderList::parse(&json).unwrap(), list);
        assert!(FolderList::parse(r#"{ "version": 2, "open": ["/a"] }"#).is_err());
        assert!(FolderList::parse("not json").is_err());
    }

    #[test]
    fn a_missing_file_is_a_first_run() {
        let dir = std::env::temp_dir().join(format!("scryne-folders-{}", std::process::id()));
        assert_eq!(FolderList::load(&dir.join("workspace.json")), None);
    }

    #[test]
    fn folder_of_picks_the_deepest() {
        let folders = paths(&["/w", "/w/inner", "/x"]);
        assert_eq!(folder_of(Path::new("/w/inner/f"), &folders), Some(&folders[1]));
        assert_eq!(folder_of(Path::new("/w/f"), &folders), Some(&folders[0]));
        assert_eq!(folder_of(Path::new("/wx/f"), &folders), None);
    }

    #[test]
    fn paths_show_relative_to_their_folder() {
        let one = paths(&["/w/repo"]);
        assert_eq!(display_path(Path::new("/w/repo/src/a.rs"), &one), "src/a.rs");
        assert_eq!(display_path(Path::new("/elsewhere/a.rs"), &one), "/elsewhere/a.rs");
        let two = paths(&["/w/repo", "/w/other"]);
        assert_eq!(display_path(Path::new("/w/other/README.md"), &two), "other/README.md");
        assert_eq!(display_path(Path::new("/w/other"), &two), "other");
    }

    fn folders(saved: Option<FolderList>, seed: &[&str], first: Option<&str>) -> WorkspaceFolders {
        WorkspaceFolders::new(saved, paths(seed), first.map(PathBuf::from), None)
    }

    fn saved(open: &[&str], recent: &[&str]) -> Option<FolderList> {
        Some(FolderList { version: FOLDERS_VERSION, open: paths(open), recent: paths(recent) })
    }

    #[test]
    fn a_first_run_opens_the_seed() {
        let f = folders(None, &["/a", "/b", "/a"], None);
        assert_eq!(f.open(), paths(&["/a", "/b"]));
        assert_eq!(f.saved().open, paths(&["/a", "/b"]));
        // A saved list wins over the seed.
        let f = folders(saved(&["/c"], &[]), &["/a"], None);
        assert_eq!(f.open(), paths(&["/c"]));
    }

    #[test]
    fn the_command_line_folder_comes_first_for_this_run_only() {
        let f = folders(saved(&["/a", "/b"], &["/cli", "/r"]), &[], Some("/cli"));
        assert_eq!(f.open(), paths(&["/cli", "/a", "/b"]));
        assert_eq!(f.first(), Some(Path::new("/cli")));
        assert_eq!(f.saved().open, paths(&["/a", "/b"]));
        assert_eq!(f.recent(), paths(&["/r"]));
        // Hidden from recent while open, but still saved there.
        assert_eq!(f.saved().recent, paths(&["/cli", "/r"]));
        // Already open: shown first, saved where it was.
        let f = folders(saved(&["/a", "/b"], &[]), &[], Some("/b"));
        assert_eq!(f.open(), paths(&["/b", "/a"]));
        assert_eq!(f.saved().open, paths(&["/a", "/b"]));
    }

    #[test]
    fn closing_moves_a_folder_to_the_front_of_recent() {
        let mut f = folders(saved(&["/a", "/b"], &["/r"]), &[], Some("/cli"));
        assert!(f.remove(Path::new("/b")));
        assert!(!f.remove(Path::new("/b")));
        assert!(f.remove(Path::new("/cli")));
        assert_eq!(f.open(), paths(&["/a"]));
        assert_eq!(f.recent(), paths(&["/cli", "/b", "/r"]));
        // Reopening takes it out of recent and adds it at the end.
        assert!(f.add_paths(paths(&["/b", "/a"])));
        assert!(!f.add_paths(paths(&["/a"])));
        assert_eq!(f.open(), paths(&["/a", "/b"]));
        assert_eq!(f.recent(), paths(&["/cli", "/r"]));
    }

    #[test]
    fn recent_keeps_the_newest_twenty() {
        let names: Vec<String> = (0..RECENT_CAP + 5).map(|i| format!("/f{i}")).collect();
        let mut f = folders(None, &[], None);
        for name in &names {
            f.add_paths([PathBuf::from(name)]);
            f.remove(Path::new(name));
        }
        assert_eq!(f.recent().len(), RECENT_CAP);
        assert_eq!(f.recent()[0], PathBuf::from(names.last().unwrap()));
        assert!(!f.recent().contains(&PathBuf::from("/f0")));
    }

    #[test]
    fn open_folders_never_nest() {
        // A loaded list keeps the first of two nested folders.
        let f = folders(saved(&["/w/inner", "/w", "/x"], &[]), &[], None);
        assert_eq!(f.open(), paths(&["/w/inner", "/x"]));
        let f = folders(saved(&["/w", "/x"], &[]), &[], Some("/w/inner"));
        assert_eq!(f.open(), paths(&["/w/inner", "/x"]));
        // A folder inside an open one is not opened again.
        let mut f = folders(saved(&["/w"], &[]), &[], None);
        assert!(!f.add_paths(paths(&["/w/inner"])));
        assert_eq!(f.open(), paths(&["/w"]));
        // A folder holding open ones takes their place; they become recent.
        let mut f = folders(saved(&["/w/a", "/x", "/w/b"], &[]), &[], None);
        assert!(f.add_paths(paths(&["/w"])));
        assert_eq!(f.open(), paths(&["/x", "/w"]));
        assert_eq!(f.recent(), paths(&["/w/b", "/w/a"]));
        // A loaded list drops the later of two nested folders, so closing
        // the earlier one does not bring the other back.
        let mut f = folders(saved(&["/src", "/src/a"], &[]), &[], None);
        assert_eq!(f.saved().open, paths(&["/src"]));
        assert!(f.remove(Path::new("/src")));
        assert_eq!(f.open(), Vec::<PathBuf>::new());
        // Only the command-line folder hides a saved one. Opening a folder
        // that holds both closes both, and nothing is saved twice.
        let mut f = folders(saved(&["/w/x"], &[]), &[], Some("/w"));
        assert!(f.add_paths(paths(&["/"])));
        assert_eq!(f.open(), paths(&["/"]));
        assert_eq!(f.saved().open, paths(&["/"]));
        assert_eq!(f.recent(), paths(&["/w/x", "/w"]));
        let mut f = folders(saved(&["/w"], &[]), &[], Some("/w/inner"));
        assert!(f.add_paths(paths(&["/w"])));
        assert_eq!(f.saved().open, paths(&["/w"]));
        let mut f = folders(saved(&["/w/a", "/x", "/w/b"], &[]), &[], None);
        assert!(f.add_paths(paths(&["/w"])));
        // A sibling whose name only starts the same way is not nested.
        assert!(f.add_paths(paths(&["/wx"])));
        assert_eq!(f.open(), paths(&["/x", "/w", "/wx"]));
    }
}
