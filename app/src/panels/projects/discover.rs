//! Finding the Git repositories under a project's folder: a bounded,
//! breadth-first walk that lists directories and never enters a repository,
//! a symlink, a dot-directory, a heavy build or dependency directory, or an
//! excluded path. Pure file-system reads; the panel runs it off the UI
//! thread.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    ffi::OsStr,
    path::{Path, PathBuf},
    time::Instant,
};

use crate::config::Discovery;

/// Directories never entered, besides dot-directories.
pub const HEAVY: [&str; 16] = [
    "node_modules",
    "target",
    "build",
    "dist",
    "out",
    "vendor",
    "venv",
    ".venv",
    "__pycache__",
    ".gradle",
    ".m2",
    ".cache",
    ".idea",
    "bazel-out",
    "Pods",
    "DerivedData",
];

/// What a walk of one project folder found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The repositories, sorted.
    pub repos: Vec<PathBuf>,
    /// When the walk ran out of directories or time: the folder's direct
    /// child whose subtree took the most directories.
    pub stopped_in: Option<PathBuf>,
}

/// Find the repositories under `folder`, listing at most
/// `settings.dir_budget` directories (the folder's own listing always runs)
/// and none after `deadline`. A folder that is a repository is the one found.
pub fn discover(folder: &Path, settings: &Discovery, deadline: Instant) -> Found {
    let mut found = Found::default();
    if excluded(folder, &settings.exclude) {
        return found;
    }
    // Each queued directory's depth below `folder` and the direct child of
    // `folder` it is under (`None` for the folder itself).
    let mut queue = VecDeque::from([(folder.to_path_buf(), 0, None::<usize>)]);
    let mut children: Vec<PathBuf> = Vec::new();
    // Directories listed under each direct child, by index into `children`.
    let mut weights: Vec<usize> = Vec::new();
    let mut listed = 0;
    while let Some((dir, depth, child)) = queue.pop_front() {
        if listed > 0 && (listed >= settings.dir_budget || Instant::now() >= deadline) {
            queue.push_front((dir, depth, child));
            break;
        }
        listed += 1;
        if let Some(child) = child {
            weights[child] += 1;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut subdirs = Vec::new();
        let mut is_repo = false;
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name == ".git" {
                is_repo = is_git_entry(&entry.path());
                if is_repo {
                    break;
                }
                continue;
            }
            // The entry's own type: a symlink is never followed.
            if depth >= settings.max_depth || !entry.file_type().is_ok_and(|kind| kind.is_dir()) || skipped(&name) {
                continue;
            }
            let path = entry.path();
            if !settings.exclude.contains(&path) {
                subdirs.push(path);
            }
        }
        if is_repo {
            found.repos.push(dir);
            continue;
        }
        subdirs.sort();
        for path in subdirs {
            let child = child.unwrap_or_else(|| {
                children.push(path.clone());
                weights.push(0);
                children.len() - 1
            });
            queue.push_back((path, depth + 1, Some(child)));
        }
    }
    if !queue.is_empty() {
        // The heaviest child; of equals, the first.
        let heaviest = (0..children.len()).rev().max_by_key(|&child| weights[child]);
        found.stopped_in = Some(heaviest.map_or_else(|| folder.to_path_buf(), |child| children[child].clone()));
    }
    found.repos.sort();
    found
}

/// The latest walk of each project folder, and what the last one found.
#[derive(Default)]
pub struct Discovered {
    folders: HashMap<PathBuf, Walks>,
    walks: u64,
}

#[derive(Default)]
struct Walks {
    /// The latest walk started.
    latest: u64,
    /// The last result to arrive, kept while the next walk runs.
    found: Option<Found>,
    walking: bool,
}

impl Discovered {
    /// Keep the folders in `folders` only; a walk of another is dropped
    /// when it finishes.
    pub fn retain(&mut self, folders: &HashSet<PathBuf>) {
        self.folders.retain(|folder, _| folders.contains(folder));
    }

    /// A walk of `folder` starts: its id, for [`Self::finish`].
    pub fn start(&mut self, folder: &Path) -> u64 {
        self.walks += 1;
        let walks = self.folders.entry(folder.to_path_buf()).or_default();
        walks.latest = self.walks;
        walks.walking = true;
        self.walks
    }

    /// Walk `walk` of `folder` finished. Kept, and true, when it is the
    /// folder's latest and the folder is still wanted.
    pub fn finish(&mut self, folder: &Path, walk: u64, found: Found) -> bool {
        match self.folders.get_mut(folder) {
            Some(walks) if walks.latest == walk => {
                walks.found = Some(found);
                walks.walking = false;
                true
            }
            _ => false,
        }
    }

    /// Every repository in the folders' last results, each once.
    pub fn repos(&self) -> BTreeSet<PathBuf> {
        self.folders
            .values()
            .filter_map(|walks| walks.found.as_ref())
            .flat_map(|found| found.repos.iter().cloned())
            .collect()
    }

    /// Whether a walk has started and not finished.
    pub fn is_walking(&self) -> bool {
        self.folders.values().any(|walks| walks.walking)
    }

    /// Where `folder`'s last walk ran out of budget (spec R1.4).
    pub fn stopped_in(&self, folder: &Path) -> Option<&Path> {
        self.folders.get(folder)?.found.as_ref()?.stopped_in.as_deref()
    }
}

/// Whether `path` is an `exclude` entry or under one (spec R1.5).
pub(super) fn excluded(path: &Path, exclude: &[PathBuf]) -> bool {
    exclude.iter().any(|entry| path.starts_with(entry))
}

fn skipped(name: &OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b".") || HEAVY.iter().any(|heavy| name == *heavy)
}

/// Whether `dot_git` makes its directory a repository: a directory with a
/// `HEAD`, or a file starting `gitdir:`.
pub(super) fn is_git_entry(dot_git: &Path) -> bool {
    if dot_git.is_dir() {
        return dot_git.join("HEAD").is_file();
    }
    let mut start = [0; 7];
    std::fs::File::open(dot_git).and_then(|mut file| std::io::Read::read_exact(&mut file, &mut start)).is_ok()
        && &start == b"gitdir:"
}

#[cfg(test)]
mod tests {
    use std::{
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    use super::{Discovered, Found, discover, excluded};
    use crate::config::Discovery;

    /// A scratch tree, removed on drop.
    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("scryne-discover-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Tree(root.canonicalize().unwrap())
        }

        fn path(&self, rel: &str) -> PathBuf {
            if rel.is_empty() { self.0.clone() } else { self.0.join(rel) }
        }

        fn dir(&self, rel: &str) -> PathBuf {
            let path = self.path(rel);
            std::fs::create_dir_all(&path).unwrap();
            path
        }

        /// A repository at `rel`: a `.git` directory with a `HEAD`.
        fn repo(&self, rel: &str) -> PathBuf {
            let repo = self.dir(rel);
            std::fs::create_dir_all(repo.join(".git")).unwrap();
            std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
            repo
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn walk(folder: &Path, settings: &Discovery) -> Found {
        discover(folder, settings, Instant::now() + Duration::from_secs(60))
    }

    fn repos(folder: &Path) -> Vec<PathBuf> {
        let found = walk(folder, &Discovery::default());
        assert_eq!(found.stopped_in, None);
        found.repos
    }

    #[test]
    fn finds_repositories_six_levels_deep_and_not_seven() {
        let t = Tree::new("depth");
        let shallow = t.repo("a");
        let six = t.repo("b/2/3/4/5/six");
        t.repo("c/2/3/4/5/6/seven");
        assert_eq!(repos(&t.0), [shallow.clone(), six]);
        let settings = Discovery { max_depth: 1, ..Discovery::default() };
        assert_eq!(walk(&t.0, &settings).repos, [shallow]);
    }

    #[test]
    fn skips_symlinks_dot_directories_and_heavy_names() {
        let t = Tree::new("skips");
        let kept = t.repo("src/kept");
        t.repo(".hidden/r");
        t.repo("node_modules/pkg");
        t.repo("app/target/r");
        t.repo("Pods/r");
        let outside = Tree::new("skips-outside");
        outside.repo("linked");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path("linked"), t.path("link")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(""), t.path("linkdir")).unwrap();
        assert_eq!(repos(&t.0), [kept]);
    }

    #[test]
    fn does_not_enter_excluded_paths() {
        let t = Tree::new("exclude");
        let kept = t.repo("keep/r");
        t.repo("skip/r");
        t.repo("also");
        let settings = Discovery { exclude: vec![t.path("skip"), t.path("also")], ..Discovery::default() };
        assert_eq!(walk(&t.0, &settings).repos, [kept]);
        // A folder inside an excluded path is not walked at all.
        let settings = Discovery { exclude: vec![t.path("keep")], ..Discovery::default() };
        assert_eq!(walk(&t.path("keep"), &settings).repos, Vec::<PathBuf>::new());
    }

    #[test]
    fn does_not_enter_a_repository() {
        let t = Tree::new("nested");
        let outer = t.repo("outer");
        t.repo("outer/inner");
        assert_eq!(repos(&t.0), std::slice::from_ref(&outer));
        // A folder that is a repository is not walked; it is the one found.
        assert_eq!(repos(&outer), [outer]);
    }

    #[test]
    fn a_gitdir_file_counts_and_a_git_directory_without_head_does_not() {
        let t = Tree::new("gitdir");
        let wt = t.dir("wt");
        std::fs::write(wt.join(".git"), "gitdir: /elsewhere/.git/worktrees/wt\n").unwrap();
        t.dir("fake/.git");
        let inside = t.repo("fake/inside");
        let other = t.dir("other");
        std::fs::write(other.join(".git"), "not a gitdir\n").unwrap();
        assert_eq!(repos(&t.0), [inside, wt]);
    }

    #[test]
    fn the_directory_budget_names_the_heaviest_child() {
        let t = Tree::new("budget");
        for i in 0..30 {
            t.dir(&format!("heavy/d{i:02}/x"));
        }
        for i in 0..3 {
            t.dir(&format!("light/d{i}"));
        }
        t.repo("a-repo");
        let settings = Discovery { dir_budget: 40, ..Discovery::default() };
        let found = walk(&t.0, &settings);
        assert_eq!(found.stopped_in, Some(t.path("heavy")));
        assert_eq!(found.repos, [t.path("a-repo")]);
        // With room for every directory, the walk finishes.
        let settings = Discovery { dir_budget: 100, ..Discovery::default() };
        assert_eq!(walk(&t.0, &settings).stopped_in, None);
    }

    #[test]
    fn the_deadline_stops_the_walk() {
        let t = Tree::new("deadline");
        t.dir("only/a/b");
        let found = discover(&t.0, &Discovery::default(), Instant::now());
        assert_eq!(found.stopped_in, Some(t.path("only")));
    }

    #[test]
    fn removing_a_folder_drops_only_the_repositories_it_alone_found() {
        let t = Tree::new("folders");
        let shared = t.repo("outer/inner/shared");
        let own = t.repo("outer/own");
        let (outer, inner) = (t.path("outer"), t.path("outer/inner"));
        let mut d = Discovered::default();
        for folder in [&outer, &inner] {
            let walk = d.start(folder);
            assert!(d.is_walking());
            assert!(d.finish(folder, walk, walk_default(folder)));
        }
        assert!(!d.is_walking());
        assert_eq!(d.repos().into_iter().collect::<Vec<_>>(), [shared.clone(), own]);
        d.retain(&[inner.clone()].into());
        assert_eq!(d.repos().into_iter().collect::<Vec<_>>(), [shared]);
        // A walk of a folder that went, or an earlier walk, is dropped.
        let walk = d.start(&outer);
        d.retain(&[inner.clone()].into());
        assert!(!d.finish(&outer, walk, walk_default(&outer)));
        let first = d.start(&inner);
        let second = d.start(&inner);
        assert!(!d.finish(&inner, first, Found::default()));
        assert!(d.is_walking());
        assert!(d.finish(&inner, second, walk_default(&inner)));
    }

    #[test]
    fn a_folder_searched_again_keeps_its_last_repositories_until_the_walk_arrives() {
        let t = Tree::new("again");
        let repo = t.repo("a/r");
        let folder = t.path("a");
        let mut d = Discovered::default();
        let walk = d.start(&folder);
        assert!(d.repos().is_empty());
        assert!(d.finish(&folder, walk, walk_default(&folder)));
        let walk = d.start(&folder);
        assert!(d.is_walking());
        assert_eq!(d.repos().into_iter().collect::<Vec<_>>(), [repo]);
        assert!(d.finish(&folder, walk, Found::default()));
        assert!(!d.is_walking());
        assert!(d.repos().is_empty());
    }

    #[test]
    fn an_exclude_entry_covers_the_paths_under_it() {
        let exclude = [PathBuf::from("/src/huge")];
        assert!(excluded(Path::new("/src/huge"), &exclude));
        assert!(excluded(Path::new("/src/huge/sub"), &exclude));
        assert!(!excluded(Path::new("/src/huger"), &exclude));
        assert!(!excluded(Path::new("/src"), &exclude));
    }

    fn walk_default(folder: &Path) -> Found {
        walk(folder, &Discovery::default())
    }
}
