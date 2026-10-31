//! Explorer tree model: an arena of nodes for the directories listed so far,
//! and the flattened vector of visible rows the virtual list renders.
//!
//! The root is hidden; its children are the workspace folders, the
//! top-level rows.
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
    /// 0 for the hidden root; the folders are 1.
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
    /// Depth for indentation (the folders are 0).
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

impl Default for TreeModel {
    fn default() -> Self {
        Self::new()
    }
}

impl TreeModel {
    /// A model with no folders.
    pub fn new() -> Self {
        let mut model = Self { nodes: Vec::new(), free: Vec::new(), by_path: HashMap::new(), root: 0, rows: Vec::new() };
        let root = Node {
            path: PathBuf::new(),
            name: SharedString::default(),
            is_dir: true,
            parent: None,
            depth: 0,
            children: Some(Vec::new()),
            expanded: true,
            loading: false,
            is_repo: false,
            error: None,
        };
        model.nodes.push(Some(root));
        model
    }

    /// The hidden root, parent of the folders.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// The folders, in order.
    pub fn folders(&self) -> Vec<PathBuf> {
        self.folder_ids().iter().map(|&id| self.node(id).path.clone()).collect()
    }

    fn folder_ids(&self) -> &[NodeId] {
        self.node(self.root).children.as_deref().unwrap_or_default()
    }

    /// Whether `id` is a folder (a top-level row).
    pub fn is_folder(&self, id: NodeId) -> bool {
        self.node(id).parent == Some(self.root)
    }

    /// The folder `id` is in (`id` itself for a folder).
    pub fn folder_of(&self, mut id: NodeId) -> Option<NodeId> {
        while let Some(parent) = self.get(id)?.parent {
            if parent == self.root {
                return Some(id);
            }
            id = parent;
        }
        None
    }

    /// Make the folders `folders`, in that order. A folder already shown
    /// keeps its node and subtree; a new one is added expanded and unlisted.
    /// Returns the new folders' ids and the listed directories removed with
    /// the folders that went (so their watches can be dropped).
    pub fn set_folders(&mut self, folders: &[PathBuf]) -> (Vec<NodeId>, Vec<PathBuf>) {
        let mut old: Vec<NodeId> = self.folder_ids().to_vec();
        let mut ids = Vec::with_capacity(folders.len());
        let mut added = Vec::new();
        for folder in folders {
            if let Some(ix) = old.iter().position(|&id| self.node(id).path == *folder) {
                ids.push(old.remove(ix));
                continue;
            }
            let name = folder
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| folder.display().to_string());
            let id = self.insert(Node {
                path: folder.clone(),
                name: name.into(),
                is_dir: true,
                parent: Some(self.root),
                depth: 1,
                children: None,
                expanded: true,
                loading: false,
                is_repo: false,
                error: None,
            });
            ids.push(id);
            added.push(id);
        }
        let mut removed = Vec::new();
        for id in old {
            self.remove_subtree(id, &mut removed);
        }
        let root = self.root;
        self.node_mut(root).children = Some(ids);
        (added, removed)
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
        let root = self.root;
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(id, n)| n.as_ref().map(|n| (id, n)))
            .filter(move |(id, n)| *id != root && n.children.is_some())
    }

    /// Number of live nodes (folders and listed entries, plus the root).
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

    /// Collapse every directory below the folders.
    pub fn collapse_all(&mut self) {
        let root = self.root;
        for node in self.nodes.iter_mut().flatten() {
            if node.depth > 1 {
                node.expanded = false;
            }
        }
        debug_assert!(self.node(root).expanded);
    }

    /// Recompute the visible rows from the expansion state.
    pub fn rebuild_rows(&mut self) {
        let mut rows = std::mem::take(&mut self.rows);
        rows.clear();
        for &folder in self.folder_ids() {
            rows.push(Row::Node(folder));
            if self.node(folder).expanded {
                self.push_children(folder, &mut rows);
            }
        }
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

    /// A model whose one folder is `/r`, and that folder's id.
    fn model() -> (TreeModel, usize) {
        let mut m = TreeModel::new();
        let (added, _) = m.set_folders(&[PathBuf::from("/r")]);
        (m, added[0])
    }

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
        let (mut m, r) = model();
        m.apply_listing(r, listing(&[("a", true), ("f.txt", false)]));
        let a = m.find(Path::new("/r/a")).unwrap();
        m.node_mut(a).expanded = true;
        m.apply_listing(a, listing(&[("x", false)]));
        m.rebuild_rows();
        // The folder, a/, a/x, f.txt.
        assert_eq!(m.rows().len(), 4);

        // Rename f.txt -> g.txt, add b/.
        let removed = m.apply_listing(r, listing(&[("a", true), ("b", true), ("g.txt", false)]));
        assert!(removed.is_empty());
        assert_eq!(m.find(Path::new("/r/a")), Some(a));
        assert!(m.find(Path::new("/r/f.txt")).is_none());
        assert!(m.find(Path::new("/r/a/x")).is_some());
        m.rebuild_rows();
        assert_eq!(m.rows().len(), 5);

        // Delete a/ with its loaded subtree.
        let removed = m.apply_listing(r, listing(&[("b", true), ("g.txt", false)]));
        assert_eq!(removed, vec![PathBuf::from("/r/a")]);
        assert!(m.find(Path::new("/r/a/x")).is_none());
        // The root, the folder, b/ and g.txt.
        assert_eq!(m.node_count(), 4);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_names_keep_their_real_path() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};
        // Two names that differ only in their invalid byte share a lossy name.
        let (a, b) = (OsStr::from_bytes(b"caf\xe9"), OsStr::from_bytes(b"caf\xe8"));
        let entries = [a, b].map(|name| Entry { name: name.to_os_string(), is_dir: false });
        let (mut m, r) = model();
        m.apply_listing(r, Listing { entries: entries.to_vec(), is_repo: false });
        let ia = m.find(&Path::new("/r").join(a)).unwrap();
        let ib = m.find(&Path::new("/r").join(b)).unwrap();
        assert_ne!(ia, ib);
        assert_eq!(m.node(ia).name, m.node(ib).name);
        // Re-listing keeps both nodes.
        m.apply_listing(r, Listing { entries: entries.to_vec(), is_repo: false });
        assert_eq!(m.find(&Path::new("/r").join(a)), Some(ia));
        assert_eq!(m.find(&Path::new("/r").join(b)), Some(ib));
    }

    #[test]
    fn folders_are_the_top_level_rows() {
        let mut m = TreeModel::new();
        let (added, _) = m.set_folders(&[PathBuf::from("/a"), PathBuf::from("/b")]);
        let (a, b) = (added[0], added[1]);
        m.apply_listing(a, listing(&[("d", true), ("f", false)]));
        let d = m.find(Path::new("/a/d")).unwrap();
        m.node_mut(d).expanded = true;
        m.apply_listing(d, listing(&[("x", false)]));
        m.rebuild_rows();
        // /a, /a/d, /a/d/x, /a/f, /b (unlisted, so a loading row).
        assert_eq!(m.rows().len(), 6);
        assert_eq!(m.rows()[0].indent(&m), 0);
        assert_eq!(m.rows()[1].indent(&m), 1);
        assert_eq!(m.folders(), [PathBuf::from("/a"), PathBuf::from("/b")]);
        assert!(m.is_folder(a) && !m.is_folder(d));
        assert_eq!(m.folder_of(m.find(Path::new("/a/d/x")).unwrap()), Some(a));
        assert_eq!(m.loaded_dirs().count(), 2);

        // Reorder, drop /a with its listed subtree, add /c; /b keeps its id.
        let (added, removed) = m.set_folders(&[PathBuf::from("/c"), PathBuf::from("/b")]);
        assert_eq!(removed, [PathBuf::from("/a"), PathBuf::from("/a/d")]);
        assert_eq!(m.find(Path::new("/b")), Some(b));
        assert_eq!(added.len(), 1);
        assert_eq!(m.folders(), [PathBuf::from("/c"), PathBuf::from("/b")]);
        assert!(m.find(Path::new("/a/d/x")).is_none());

        // Collapse all keeps the folders open.
        m.collapse_all();
        assert!(m.node(b).expanded);
    }
}
