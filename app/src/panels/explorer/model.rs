//! Explorer tree model: an arena of nodes for the directories listed so far,
//! and the flattened vector of visible rows the virtual list renders.
//!
//! Nothing here touches the file system; listings come in from
//! [`list_dir`] (run off the UI thread) and are merged with
//! [`TreeModel::apply_listing`], which keeps the node ids (and so expansion,
//! loaded children, and selection) of entries that still exist.

use std::{
    cmp::Ordering,
    collections::HashMap,
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
};

use gpui_kit::SharedString;

pub type NodeId = usize;

/// One directory entry from a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The real file name, which need not be UTF-8; only the displayed
    /// [`Node::name`] is lossy.
    pub name: OsString,
    pub is_dir: bool,
}

/// A directory listing, already filtered and sorted.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// The directory holds a `.git` entry (it is a repository root).
    pub is_repo: bool,
}

/// List `dir`: hides `.git`, follows symlinks to tell directories from files,
/// sorts directories first, then by case-insensitive name.
pub fn list_dir(dir: &Path) -> io::Result<Listing> {
    let mut listing = Listing::default();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            listing.is_repo = true;
            continue;
        }
        let file_type = entry.file_type()?;
        let is_dir = if file_type.is_symlink() {
            std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir())
        } else {
            file_type.is_dir()
        };
        listing.entries.push(Entry { name, is_dir });
    }
    listing.entries.sort_by(compare_entries);
    Ok(listing)
}

/// Directories first, then case-insensitive name, then exact name for a
/// stable order between names that differ only in case.
pub fn compare_entries(a: &Entry, b: &Entry) -> Ordering {
    let lower = |name: &OsStr| name.to_string_lossy().to_lowercase();
    b.is_dir
        .cmp(&a.is_dir)
        .then_with(|| lower(&a.name).cmp(&lower(&b.name)))
        .then_with(|| a.name.cmp(&b.name))
}

#[derive(Debug)]
pub struct Node {
    pub path: PathBuf,
    /// Display name (lossy for a non-UTF-8 name; `path` keeps the real one).
    pub name: SharedString,
    pub is_dir: bool,
    pub parent: Option<NodeId>,
    /// 0 for the root; its children are 1.
    pub depth: usize,
    /// `None` until the directory has been listed.
    pub children: Option<Vec<NodeId>>,
    pub expanded: bool,
    /// A first listing is in flight.
    pub loading: bool,
    pub is_repo: bool,
    pub error: Option<SharedString>,
}

/// A visible row of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Node(NodeId),
    /// Shown under an expanded directory whose listing is in flight, empty, or failed.
    Placeholder { parent: NodeId, kind: PlaceholderKind },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceholderKind {
    Loading,
    Empty,
    Error,
}

impl Row {
    /// Depth for indentation (the root's children are 0).
    pub fn indent(&self, model: &TreeModel) -> usize {
        match *self {
            Row::Node(id) => model.node(id).depth.saturating_sub(1),
            Row::Placeholder { parent, .. } => model.node(parent).depth,
        }
    }
}

pub struct TreeModel {
    nodes: Vec<Option<Node>>,
    free: Vec<NodeId>,
    by_path: HashMap<PathBuf, NodeId>,
    root: NodeId,
    rows: Vec<Row>,
}

impl TreeModel {
    pub fn new(root: PathBuf) -> Self {
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.display().to_string());
        let mut model = Self { nodes: Vec::new(), free: Vec::new(), by_path: HashMap::new(), root: 0, rows: Vec::new() };
        model.root = model.insert(Node {
            path: root,
            name: name.into(),
            is_dir: true,
            parent: None,
            depth: 0,
            children: None,
            expanded: true,
            loading: false,
            is_repo: false,
            error: None,
        });
        model
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn node(&self, id: NodeId) -> &Node {
        self.nodes[id].as_ref().expect("live node id")
    }

    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.nodes[id].as_mut().expect("live node id")
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id).and_then(Option::as_ref)
    }

    pub fn find(&self, path: &Path) -> Option<NodeId> {
        self.by_path.get(path).copied()
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn row_of(&self, id: NodeId) -> Option<usize> {
        self.rows.iter().position(|r| *r == Row::Node(id))
    }

    /// Every directory that has been listed (the set to watch and refresh).
    pub fn loaded_dirs(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(id, n)| n.as_ref().map(|n| (id, n)))
            .filter(|(_, n)| n.children.is_some())
    }

    /// Number of live nodes (listed entries plus the root).
    pub fn node_count(&self) -> usize {
        self.nodes.len() - self.free.len()
    }

    fn insert(&mut self, node: Node) -> NodeId {
        let path = node.path.clone();
        let id = match self.free.pop() {
            Some(id) => {
                self.nodes[id] = Some(node);
                id
            }
            None => {
                self.nodes.push(Some(node));
                self.nodes.len() - 1
            }
        };
        self.by_path.insert(path, id);
        id
    }

    /// Remove `id` and its subtree; returns the listed directories removed
    /// (so their watches can be dropped).
    fn remove_subtree(&mut self, id: NodeId, removed_dirs: &mut Vec<PathBuf>) {
        let Some(node) = self.nodes[id].take() else { return };
        self.free.push(id);
        if self.by_path.get(&node.path) == Some(&id) {
            self.by_path.remove(&node.path);
        }
        if let Some(children) = node.children {
            removed_dirs.push(node.path);
            for child in children {
                self.remove_subtree(child, removed_dirs);
            }
        }
    }

    /// Merge a listing into directory `dir`. Entries that still exist keep
    /// their node (and subtree); new ones are added collapsed; gone ones are
    /// removed. Returns the loaded directories that were removed.
    pub fn apply_listing(&mut self, dir: NodeId, listing: Listing) -> Vec<PathBuf> {
        let mut removed = Vec::new();
        let (dir_path, depth, old) = {
            let node = self.node_mut(dir);
            node.loading = false;
            node.error = None;
            node.is_repo = listing.is_repo;
            (node.path.clone(), node.depth, node.children.take().unwrap_or_default())
        };

        // Keyed by the real name: two non-UTF-8 names can share a display name.
        let mut existing: HashMap<(OsString, bool), NodeId> = old
            .into_iter()
            .map(|id| {
                let node = self.node(id);
                ((node.path.file_name().unwrap_or_default().to_os_string(), node.is_dir), id)
            })
            .collect();
        let mut children = Vec::with_capacity(listing.entries.len());
        for entry in listing.entries {
            let key = (entry.name, entry.is_dir);
            let id = existing.remove(&key).unwrap_or_else(|| {
                self.insert(Node {
                    path: dir_path.join(&key.0),
                    name: key.0.to_string_lossy().into_owned().into(),
                    is_dir: entry.is_dir,
                    parent: Some(dir),
                    depth: depth + 1,
                    children: None,
                    expanded: false,
                    loading: false,
                    is_repo: false,
                    error: None,
                })
            });
            children.push(id);
        }
        for (_, id) in existing {
            self.remove_subtree(id, &mut removed);
        }
        self.node_mut(dir).children = Some(children);
        removed
    }

    pub fn set_error(&mut self, dir: NodeId, error: impl Into<SharedString>) {
        let node = self.node_mut(dir);
        node.loading = false;
        node.error = Some(error.into());
    }

    /// Collapse every directory except the root.
    pub fn collapse_all(&mut self) {
        let root = self.root;
        for (id, node) in self.nodes.iter_mut().enumerate() {
            if let Some(node) = node
                && id != root
            {
                node.expanded = false;
            }
        }
    }

    /// Recompute the visible rows from the expansion state.
    pub fn rebuild_rows(&mut self) {
        let mut rows = std::mem::take(&mut self.rows);
        rows.clear();
        self.push_children(self.root, &mut rows);
        self.rows = rows;
    }

    fn push_children(&self, dir: NodeId, rows: &mut Vec<Row>) {
        let node = self.node(dir);
        match &node.children {
            None if node.error.is_some() => rows.push(Row::Placeholder { parent: dir, kind: PlaceholderKind::Error }),
            None => rows.push(Row::Placeholder { parent: dir, kind: PlaceholderKind::Loading }),
            Some(children) if children.is_empty() => {
                rows.push(Row::Placeholder { parent: dir, kind: PlaceholderKind::Empty })
            }
            Some(children) => {
                for &child in children {
                    rows.push(Row::Node(child));
                    let c = self.node(child);
                    if c.is_dir && c.expanded {
                        self.push_children(child, rows);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: with test-support, gpui_kit's glob exports a `test`
    // macro that shadows the built-in `#[test]`.
    use std::path::{Path, PathBuf};

    use super::{Entry, Listing, TreeModel, compare_entries};

    fn listing(names: &[(&str, bool)]) -> Listing {
        let mut entries: Vec<_> = names.iter().map(|(n, d)| Entry { name: n.into(), is_dir: *d }).collect();
        entries.sort_by(compare_entries);
        Listing { entries, is_repo: false }
    }

    #[test]
    fn sorts_directories_first_case_insensitive() {
        let l = listing(&[("b.txt", false), ("Zeta", true), ("alpha", true), ("A.txt", false)]);
        let names: Vec<_> = l.entries.iter().map(|e| e.name.to_str().unwrap()).collect();
        assert_eq!(names, ["alpha", "Zeta", "A.txt", "b.txt"]);
    }

    #[test]
    fn merge_keeps_ids_and_subtrees() {
        let mut m = TreeModel::new("/r".into());
        m.apply_listing(m.root(), listing(&[("a", true), ("f.txt", false)]));
        let a = m.find(Path::new("/r/a")).unwrap();
        m.node_mut(a).expanded = true;
        m.apply_listing(a, listing(&[("x", false)]));
        m.rebuild_rows();
        assert_eq!(m.rows().len(), 3);

        // Rename f.txt -> g.txt, add b/.
        let removed = m.apply_listing(m.root(), listing(&[("a", true), ("b", true), ("g.txt", false)]));
        assert!(removed.is_empty());
        assert_eq!(m.find(Path::new("/r/a")), Some(a));
        assert!(m.find(Path::new("/r/f.txt")).is_none());
        assert!(m.find(Path::new("/r/a/x")).is_some());
        m.rebuild_rows();
        assert_eq!(m.rows().len(), 4);

        // Delete a/ with its loaded subtree.
        let removed = m.apply_listing(m.root(), listing(&[("b", true), ("g.txt", false)]));
        assert_eq!(removed, vec![PathBuf::from("/r/a")]);
        assert!(m.find(Path::new("/r/a/x")).is_none());
        assert_eq!(m.node_count(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_names_keep_their_real_path() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};
        // Two names that differ only in their invalid byte share a lossy name.
        let (a, b) = (OsStr::from_bytes(b"caf\xe9"), OsStr::from_bytes(b"caf\xe8"));
        let entries = [a, b].map(|name| Entry { name: name.to_os_string(), is_dir: false });
        let mut m = TreeModel::new("/r".into());
        m.apply_listing(m.root(), Listing { entries: entries.to_vec(), is_repo: false });
        let ia = m.find(&Path::new("/r").join(a)).unwrap();
        let ib = m.find(&Path::new("/r").join(b)).unwrap();
        assert_ne!(ia, ib);
        assert_eq!(m.node(ia).name, m.node(ib).name);
        // Re-listing keeps both nodes.
        m.apply_listing(m.root(), Listing { entries: entries.to_vec(), is_repo: false });
        assert_eq!(m.find(&Path::new("/r").join(a)), Some(ia));
        assert_eq!(m.find(&Path::new("/r").join(b)), Some(ib));
    }
}
