//! The changed-only view (spec 007 R2): each project folder's tree of
//! changed files, and the order Next and Previous file walk (R4.2), built
//! from the tracked repositories' statuses.

use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use super::{
    git::Status,
    model::{PlaceId, compare_names},
};

/// One entry `git status` reports, under its innermost tracked repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub status: Status,
    /// An untracked directory, reported as one entry.
    pub is_dir: bool,
}

/// A row of a changed tree: a changed file, an untracked directory (listed
/// from disk when expanded), or a directory leading to changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub path: PathBuf,
    pub name: OsString,
    pub is_dir: bool,
    /// Reported by `git status` itself, not only leading to something that is.
    pub changed: bool,
    pub children: Vec<Node>,
}

/// The changes below `folder` as a tree, sorted as the normal tree sorts.
/// A change at `folder` itself has no row.
pub fn tree(folder: &Path, changes: &[Change]) -> Vec<Node> {
    let mut changes: Vec<&Change> = changes.iter().collect();
    // Component-wise order keeps each directory's changes together, so a
    // directory's node is always the last one pushed at its level.
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let mut nodes = Vec::new();
    for change in changes {
        let Ok(rel) = change.path.strip_prefix(folder) else { continue };
        let parts: Vec<&OsStr> = rel.iter().collect();
        if !parts.is_empty() {
            insert(&mut nodes, folder, &parts, change);
        }
    }
    sort(&mut nodes);
    nodes
}

fn insert(nodes: &mut Vec<Node>, dir: &Path, parts: &[&OsStr], change: &Change) {
    let path = dir.join(parts[0]);
    let last = parts.len() == 1;
    if nodes.last().is_none_or(|node| node.path != path) {
        nodes.push(Node {
            path: path.clone(),
            name: parts[0].to_owned(),
            is_dir: true,
            changed: false,
            children: Vec::new(),
        });
    }
    let node = nodes.last_mut().expect("pushed above");
    if last {
        node.changed = true;
        node.is_dir = change.is_dir;
    } else {
        insert(&mut node.children, &path, &parts[1..], change);
    }
}

fn sort(nodes: &mut [Node]) {
    nodes.sort_by(|a, b| compare_names((&a.name, a.is_dir), (&b.name, b.is_dir)));
    for node in nodes {
        sort(&mut node.children);
    }
}

/// The changed files of `trees`, in the order the changed-only view lists
/// them: each tree depth-first, each path once. Untracked directories are
/// not files and are skipped.
pub fn files_in_order<'a>(trees: impl IntoIterator<Item = &'a [Node]>) -> Vec<PathBuf> {
    fn walk(nodes: &[Node], seen: &mut HashSet<PathBuf>, files: &mut Vec<PathBuf>) {
        for node in nodes {
            if node.changed && !node.is_dir {
                if seen.insert(node.path.clone()) {
                    files.push(node.path.clone());
                }
            } else {
                walk(&node.children, seen, files);
            }
        }
    }
    let (mut seen, mut files) = (HashSet::new(), Vec::new());
    for nodes in trees {
        walk(nodes, &mut seen, &mut files);
    }
    files
}

/// Which directories the changed-only view shows open (spec 007 R2.6):
/// roots inherit the normal tree's expansion; paths leading to changes
/// beneath them start open. Untracked directories and the directories
/// listed from disk below them start closed. Kept apart
/// from the normal tree's expansion, and never saved.
#[derive(Debug, Default)]
pub struct ChangedExpansion {
    closed: HashSet<(PlaceId, PathBuf)>,
    opened: HashSet<(PlaceId, PathBuf)>,
}

impl ChangedExpansion {
    /// Whether `dir` in `place` is open; `from_disk` for an untracked
    /// directory or one below it.
    pub fn is_open(&self, place: PlaceId, dir: &Path, from_disk: bool) -> bool {
        let key = (place, dir.to_path_buf());
        if from_disk { self.opened.contains(&key) } else { !self.closed.contains(&key) }
    }

    pub fn set_open(&mut self, place: PlaceId, dir: &Path, from_disk: bool, open: bool) {
        let key = (place, dir.to_path_buf());
        let (set, add) = if from_disk { (&mut self.opened, open) } else { (&mut self.closed, !open) };
        if add {
            set.insert(key);
        } else {
            set.remove(&key);
        }
    }

    /// Every directory back to how it starts.
    pub fn reset(&mut self) {
        self.closed.clear();
        self.opened.clear();
    }
}

/// The changed file after `path` in `files`, or before it when not
/// `forward` (spec 007 R4.4): none at either end, or when `path` is not
/// one of them.
pub fn neighbour(files: &[PathBuf], path: &Path, forward: bool) -> Option<PathBuf> {
    let at = files.iter().position(|file| file == path)?;
    let next = if forward { at.checked_add(1) } else { at.checked_sub(1) }?;
    files.get(next).cloned()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Change, ChangedExpansion, Node, Status, files_in_order, neighbour, tree};

    fn change(path: &str, status: Status) -> Change {
        Change { path: PathBuf::from(path), status, is_dir: false }
    }

    /// Each row as `depth name`, `*` marking a changed one and `/` a directory.
    fn lines(nodes: &[Node]) -> Vec<String> {
        fn walk(nodes: &[Node], depth: usize, out: &mut Vec<String>) {
            for node in nodes {
                let mark = if node.changed { "*" } else { "" };
                let slash = if node.is_dir { "/" } else { "" };
                out.push(format!("{depth} {}{slash}{mark}", node.name.to_string_lossy()));
                walk(&node.children, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(nodes, 0, &mut out);
        out
    }

    #[test]
    fn every_kind_of_change_has_a_row_with_the_directories_leading_to_it() {
        let changes = [
            change("/p/r/src/main.rs", Status::Modified),
            change("/p/r/src/new.rs", Status::Added),
            change("/p/r/gone.txt", Status::Deleted),
            change("/p/r/moved.txt", Status::Renamed),
            change("/p/r/clash.txt", Status::Conflict),
            change("/p/r/notes.md", Status::Untracked),
        ];
        assert_eq!(
            lines(&tree(Path::new("/p"), &changes)),
            ["0 r/", "1 src/", "2 main.rs*", "2 new.rs*", "1 clash.txt*", "1 gone.txt*", "1 moved.txt*", "1 notes.md*",]
        );
    }

    #[test]
    fn an_untracked_directory_is_one_changed_row() {
        let changes = [Change { path: PathBuf::from("/p/r/new"), status: Status::Untracked, is_dir: true }];
        let nodes = tree(Path::new("/p/r"), &changes);
        assert_eq!(lines(&nodes), ["0 new/*"]);
        assert!(nodes[0].children.is_empty(), "{:?}", nodes[0].children);
    }

    #[test]
    fn directories_sort_first_then_names_ignoring_case() {
        let changes = [
            change("/p/b.txt", Status::Modified),
            change("/p/Zed/x", Status::Modified),
            change("/p/A.txt", Status::Modified),
            change("/p/alpha/x", Status::Modified),
        ];
        assert_eq!(
            lines(&tree(Path::new("/p"), &changes)),
            ["0 alpha/", "1 x*", "0 Zed/", "1 x*", "0 A.txt*", "0 b.txt*"]
        );
    }

    #[test]
    fn only_changes_below_the_folder_count() {
        let changes =
            [change("/p/r/a", Status::Modified), change("/q/b", Status::Modified), change("/p/r", Status::Untracked)];
        assert_eq!(lines(&tree(Path::new("/p/r"), &changes)), ["0 a*"]);
        let found = tree(Path::new("/clean"), &changes);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn the_walk_runs_folder_by_folder_depth_first_files_only_each_once() {
        let first = tree(
            Path::new("/p/one"),
            &[
                change("/p/one/z.txt", Status::Modified),
                change("/p/one/src/b.rs", Status::Modified),
                change("/p/one/src/a.rs", Status::Deleted),
                Change { path: PathBuf::from("/p/one/new"), status: Status::Untracked, is_dir: true },
            ],
        );
        let second = tree(Path::new("/p/two"), &[change("/p/two/x.txt", Status::Added)]);
        // A folder inside the first repeats its files; they keep their first place.
        let again = tree(Path::new("/p/one/src"), &[change("/p/one/src/a.rs", Status::Deleted)]);
        let files = files_in_order([first.as_slice(), second.as_slice(), again.as_slice()]);
        let expected: Vec<PathBuf> = ["/p/one/src/a.rs", "/p/one/src/b.rs", "/p/one/z.txt", "/p/two/x.txt"]
            .into_iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(files, expected);
    }

    #[test]
    fn changed_directories_start_open_and_untracked_ones_closed_until_reset() {
        let mut expansion = ChangedExpansion::default();
        let (src, new) = (Path::new("/p/src"), Path::new("/p/new"));
        assert!(expansion.is_open(1, src, false));
        assert!(!expansion.is_open(1, new, true));
        expansion.set_open(1, src, false, false);
        expansion.set_open(1, new, true, true);
        assert!(!expansion.is_open(1, src, false));
        assert!(expansion.is_open(1, new, true));
        // Another place's directory of the same path is its own.
        assert!(expansion.is_open(2, src, false));
        expansion.reset();
        assert!(expansion.is_open(1, src, false));
        assert!(!expansion.is_open(1, new, true));
    }

    #[test]
    fn a_neighbour_is_the_next_or_previous_file_and_none_past_either_end() {
        let files: Vec<PathBuf> = ["/a", "/b", "/c"].into_iter().map(PathBuf::from).collect();
        assert_eq!(neighbour(&files, Path::new("/b"), true), Some(PathBuf::from("/c")));
        assert_eq!(neighbour(&files, Path::new("/b"), false), Some(PathBuf::from("/a")));
        assert_eq!(neighbour(&files, Path::new("/a"), false), None);
        assert_eq!(neighbour(&files, Path::new("/c"), true), None);
        assert_eq!(neighbour(&files, Path::new("/elsewhere"), true), None);
    }
}
