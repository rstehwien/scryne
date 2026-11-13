//! Explorer tree model: the listings of the directories shown so far, one
//! per directory however many places show it, and the rows of each place.
//!
//! A place is one top-level row: a folder, whose subtree comes from the
//! listings, or a file. Places may show the same directory (folders that
//! nest, or one folder twice); it is listed once, and each place keeps its
//! own expansion. A listing is kept while some place has opened its
//! directory.
//!
//! Nothing here touches the file system; listings come in from
//! [`list_dir`] (run off the UI thread) and are stored with
//! [`TreeModel::apply_listing`].

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString},
    io,
    path::{Path, PathBuf},
};

use gpui_kit::SharedString;

/// A place's id: given once, never reused.
pub type PlaceId = u64;

/// One directory entry from a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The real file name, which need not be UTF-8.
    pub name: OsString,
    /// Display name (lossy for a non-UTF-8 name).
    pub display: SharedString,
    pub is_dir: bool,
}

impl Entry {
    pub fn new(name: OsString, is_dir: bool) -> Self {
        let display = name.to_string_lossy().into_owned().into();
        Self { name, display, is_dir }
    }
}

/// A directory listing, already filtered and sorted.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub entries: Vec<Entry>,
    /// The directory holds a `.git` entry (it is a repository root).
    pub is_repo: bool,
    /// The entries that are repositories themselves, sorted (spec R1.1).
    pub repos: Vec<OsString>,
}

/// List `dir`: hides `.git`, follows symlinks to tell directories from files,
/// sorts directories first, then by case-insensitive name. Notes which
/// directories (not symlinks, as the search) are repositories.
pub fn list_dir(dir: &Path) -> io::Result<Listing> {
    let mut listing = Listing::default();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            listing.is_repo = super::discover::is_git_entry(&entry.path());
            continue;
        }
        let file_type = entry.file_type()?;
        let is_dir = if file_type.is_symlink() {
            std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir())
        } else {
            file_type.is_dir()
        };
        if file_type.is_dir() && super::discover::is_git_entry(&entry.path().join(".git")) {
            listing.repos.push(name.clone());
        }
        listing.entries.push(Entry::new(name, is_dir));
    }
    listing.entries.sort_by(compare_entries);
    listing.repos.sort();
    Ok(listing)
}

/// Directories first, then case-insensitive name, then exact name for a
/// stable order between names that differ only in case.
pub fn compare_entries(a: &Entry, b: &Entry) -> Ordering {
    compare_names((&a.name, a.is_dir), (&b.name, b.is_dir))
}

/// [`compare_entries`] for a name and whether it is a directory.
pub fn compare_names(a: (&OsStr, bool), b: (&OsStr, bool)) -> Ordering {
    let lower = |name: &OsStr| name.to_string_lossy().to_lowercase();
    b.1.cmp(&a.1).then_with(|| lower(a.0).cmp(&lower(b.0))).then_with(|| a.0.cmp(b.0))
}

/// What is known of one directory.
#[derive(Debug, Default)]
struct Dir {
    /// `None` until listed.
    listing: Option<Listing>,
    /// A listing is in flight.
    loading: bool,
    error: Option<SharedString>,
}

/// What a place shows, as [`TreeModel::set_places`] takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceSpec {
    /// Who the place belongs to; places match by owner and path.
    pub owner: u64,
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug)]
pub struct Place {
    pub id: PlaceId,
    pub owner: u64,
    pub path: PathBuf,
    pub name: SharedString,
    pub is_dir: bool,
    /// Directories listed for this place, its root included. Their listings
    /// stay while the place does.
    opened: HashSet<PathBuf>,
    expanded: HashSet<PathBuf>,
}

/// A visible row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A project's header (depth 0).
    Project { project: u64 },
    /// One of a project's sessions (depth 1).
    Session { project: u64, session: u64 },
    /// A place's root or an entry below it.
    Node { place: PlaceId, path: PathBuf, name: SharedString, is_dir: bool, depth: usize },
    /// Shown under an expanded directory whose listing is in flight, empty,
    /// or failed, and under a project folder whose search ran out of budget.
    Placeholder { place: PlaceId, parent: PathBuf, depth: usize, kind: PlaceholderKind },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceholderKind {
    Loading,
    Empty,
    Error,
    Budget,
}

/// What a selectable row shows: the selection is one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowKey {
    Project(u64),
    Session(u64),
    Node(PlaceId, PathBuf),
}

impl Row {
    /// Depth for indentation.
    pub fn depth(&self) -> usize {
        match self {
            Row::Project { .. } => 0,
            Row::Session { .. } => 1,
            Row::Node { depth, .. } | Row::Placeholder { depth, .. } => *depth,
        }
    }

    /// The place and path of a node row.
    pub fn node(&self) -> Option<(PlaceId, &Path)> {
        match self {
            Row::Node { place, path, .. } => Some((*place, path)),
            _ => None,
        }
    }

    /// The row's key, unless it is a placeholder.
    pub fn key(&self) -> Option<RowKey> {
        match self {
            Row::Project { project } => Some(RowKey::Project(*project)),
            Row::Session { session, .. } => Some(RowKey::Session(*session)),
            Row::Node { place, path, .. } => Some(RowKey::Node(*place, path.clone())),
            Row::Placeholder { .. } => None,
        }
    }
}

/// A place's expanded directories, as the layout saves them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedPlace {
    pub owner: u64,
    pub path: PathBuf,
    /// Sorted; the root is here when the root is expanded.
    pub expanded: Vec<PathBuf>,
}

#[derive(Default)]
pub struct TreeModel {
    places: Vec<Place>,
    dirs: HashMap<PathBuf, Dir>,
    next_id: PlaceId,
    /// Saved expansion for places not made yet, by owner and path.
    saved: HashMap<(u64, PathBuf), Vec<PathBuf>>,
}

impl TreeModel {
    /// A model with no places.
    pub fn new() -> Self {
        Self::default()
    }

    /// The places, in order.
    pub fn places(&self) -> &[Place] {
        &self.places
    }

    pub fn place(&self, id: PlaceId) -> Option<&Place> {
        self.places.iter().find(|place| place.id == id)
    }

    fn place_mut(&mut self, id: PlaceId) -> Option<&mut Place> {
        self.places.iter_mut().find(|place| place.id == id)
    }

    /// Make the places `specs`, in that order. A place already shown (same
    /// owner and path) keeps its id and expansion; a new one is expanded and
    /// not yet opened. Returns the new places' ids. Listings that no place
    /// has opened any more are dropped.
    pub fn set_places(&mut self, specs: &[PlaceSpec]) -> Vec<PlaceId> {
        let mut old = std::mem::take(&mut self.places);
        let mut added = Vec::new();
        for spec in specs {
            let same =
                |place: &Place| place.owner == spec.owner && place.path == spec.path && place.is_dir == spec.is_dir;
            if let Some(ix) = old.iter().position(same) {
                self.places.push(old.remove(ix));
                continue;
            }
            self.next_id += 1;
            let name = spec
                .path
                .file_name()
                .map_or_else(|| spec.path.display().to_string(), |name| name.to_string_lossy().into_owned());
            let expanded = match self.saved.remove(&(spec.owner, spec.path.clone())) {
                Some(saved) if spec.is_dir => saved.into_iter().filter(|dir| dir.starts_with(&spec.path)).collect(),
                _ => spec.is_dir.then(|| spec.path.clone()).into_iter().collect(),
            };
            self.places.push(Place {
                id: self.next_id,
                owner: spec.owner,
                path: spec.path.clone(),
                name: name.into(),
                is_dir: spec.is_dir,
                opened: HashSet::new(),
                expanded,
            });
            added.push(self.next_id);
        }
        self.drop_unopened();
        added
    }

    /// Open directory `dir` in `place`, so its listing is kept. Returns true
    /// when it needs a first listing, which the caller starts: it is
    /// neither listed nor being listed (it is marked as being listed now).
    pub fn open(&mut self, place: PlaceId, dir: &Path) -> bool {
        let Some(place) = self.place_mut(place) else { return false };
        place.opened.insert(dir.to_path_buf());
        let dir = self.dirs.entry(dir.to_path_buf()).or_default();
        if dir.listing.is_some() || dir.loading {
            return false;
        }
        dir.loading = true;
        dir.error = None;
        true
    }

    /// Store a listing of `dir`. Directories that are gone from it lose
    /// their listings and expansion everywhere. Returns false when no place
    /// keeps `dir` any more (the listing came too late).
    pub fn apply_listing(&mut self, dir: &Path, listing: Listing) -> bool {
        let Some(state) = self.dirs.get_mut(dir) else { return false };
        let gone: Vec<PathBuf> = match &state.listing {
            Some(old) => old
                .entries
                .iter()
                .filter(|entry| entry.is_dir && !listing.entries.iter().any(|e| e.name == entry.name && e.is_dir))
                .map(|entry| dir.join(&entry.name))
                .collect(),
            None => Vec::new(),
        };
        state.loading = false;
        state.error = None;
        state.listing = Some(listing);
        for path in gone {
            self.purge(&path);
        }
        true
    }

    /// Forget the directory `gone` and everything below it. A place whose
    /// root was in it keeps that root, marked as missing.
    fn purge(&mut self, gone: &Path) {
        self.dirs.retain(|path, _| !path.starts_with(gone));
        for place in &mut self.places {
            let root = place.path.clone();
            let lost = |path: &PathBuf| path.starts_with(gone) && *path != root;
            place.opened.retain(|path| !lost(path));
            place.expanded.retain(|path| !lost(path));
            if place.is_dir && root.starts_with(gone) {
                let dir = self.dirs.entry(root).or_default();
                dir.error = Some("No longer exists".into());
            }
        }
    }

    pub fn set_error(&mut self, dir: &Path, error: impl Into<SharedString>) {
        if let Some(state) = self.dirs.get_mut(dir) {
            state.loading = false;
            state.error = Some(error.into());
        }
    }

    pub fn listing(&self, dir: &Path) -> Option<&Listing> {
        self.dirs.get(dir)?.listing.as_ref()
    }

    pub fn is_loading(&self, dir: &Path) -> bool {
        self.dirs.get(dir).is_some_and(|dir| dir.loading)
    }

    pub fn error(&self, dir: &Path) -> Option<&SharedString> {
        self.dirs.get(dir)?.error.as_ref()
    }

    /// Every listed directory, once (the set to watch and refresh).
    pub fn listed_dirs(&self) -> impl Iterator<Item = &PathBuf> {
        self.dirs.iter().filter(|(_, dir)| dir.listing.is_some()).map(|(path, _)| path)
    }

    /// The repositories directly inside a listed directory, whose own
    /// directories need not be listed.
    pub fn child_repos(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.dirs.iter().flat_map(|(dir, state)| {
            state.listing.iter().flat_map(move |listing| listing.repos.iter().map(move |name| dir.join(name)))
        })
    }

    /// Listed directories that are repository roots.
    pub fn repo_dirs(&self) -> impl Iterator<Item = &PathBuf> {
        self.dirs
            .iter()
            .filter(|(_, dir)| dir.listing.as_ref().is_some_and(|listing| listing.is_repo))
            .map(|(path, _)| path)
    }

    /// Directories known, listed or not.
    pub fn dir_count(&self) -> usize {
        self.dirs.len()
    }

    /// Whether `path` is in `place` (its root, or an entry of a listed
    /// directory below it), and if so whether it is a directory.
    pub fn is_dir_in(&self, place: PlaceId, path: &Path) -> Option<bool> {
        let place = self.place(place)?;
        if path == place.path {
            return Some(place.is_dir);
        }
        if !place.is_dir || !path.starts_with(&place.path) {
            return None;
        }
        let name = path.file_name()?;
        let listing = self.listing(path.parent()?)?;
        listing.entries.iter().find(|entry| entry.name == name).map(|entry| entry.is_dir)
    }

    pub fn is_expanded(&self, place: PlaceId, path: &Path) -> bool {
        self.place(place).is_some_and(|place| place.expanded.contains(path))
    }

    /// Expand or collapse directory `dir` of `place`. Returns true when it
    /// needs a first listing (see [`Self::open`]).
    pub fn set_expanded(&mut self, place: PlaceId, dir: &Path, expanded: bool) -> bool {
        if self.is_dir_in(place, dir) != Some(true) {
            return false;
        }
        let Some(state) = self.place_mut(place) else { return false };
        if !expanded {
            state.expanded.remove(dir);
            return false;
        }
        state.expanded.insert(dir.to_path_buf());
        self.open(place, dir)
    }

    /// The expanded directories of `place`, sorted, so parents come first.
    pub fn expanded_dirs(&self, place: PlaceId) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> =
            self.place(place).map(|place| place.expanded.iter().cloned().collect()).unwrap_or_default();
        dirs.sort();
        dirs
    }

    /// Every directory place's expansion, in place order, to save.
    pub fn expansion(&self) -> Vec<SavedPlace> {
        self.places
            .iter()
            .filter(|place| place.is_dir)
            .map(|place| SavedPlace {
                owner: place.owner,
                path: place.path.clone(),
                expanded: self.expanded_dirs(place.id),
            })
            .collect()
    }

    /// Expansion the places made next take instead of the default (their
    /// root only), each once.
    pub fn restore_expansion(&mut self, saved: Vec<SavedPlace>) {
        self.saved = saved.into_iter().map(|place| ((place.owner, place.path), place.expanded)).collect();
    }

    /// Collapse every directory below the places' roots.
    pub fn collapse_all(&mut self) {
        for place in &mut self.places {
            let root = place.path.clone();
            place.expanded.retain(|path| *path == root);
        }
    }

    /// Append the rows of `place`: its root at `depth`, then what is expanded
    /// below it.
    pub fn push_rows(&self, place: PlaceId, depth: usize, rows: &mut Vec<Row>) {
        let Some(place) = self.place(place) else { return };
        rows.push(Row::Node {
            place: place.id,
            path: place.path.clone(),
            name: place.name.clone(),
            is_dir: place.is_dir,
            depth,
        });
        if place.is_dir && place.expanded.contains(&place.path) {
            self.push_children(place, &place.path, depth + 1, rows, &|path| place.expanded.contains(path));
        }
    }

    /// The rows below directory `dir` of `place` as its listings show them,
    /// opening the directories `expanded` names rather than the place's own
    /// expanded ones.
    pub fn push_listing(
        &self,
        place: PlaceId,
        dir: &Path,
        depth: usize,
        rows: &mut Vec<Row>,
        expanded: &dyn Fn(&Path) -> bool,
    ) {
        if let Some(place) = self.place(place) {
            self.push_children(place, dir, depth, rows, expanded);
        }
    }

    fn push_children(
        &self,
        place: &Place,
        dir: &Path,
        depth: usize,
        rows: &mut Vec<Row>,
        expanded: &dyn Fn(&Path) -> bool,
    ) {
        let placeholder = |kind| Row::Placeholder { place: place.id, parent: dir.to_path_buf(), depth, kind };
        let state = self.dirs.get(dir);
        let Some(listing) = state.and_then(|state| state.listing.as_ref()) else {
            let failed = state.is_some_and(|state| state.error.is_some() && !state.loading);
            rows.push(placeholder(if failed { PlaceholderKind::Error } else { PlaceholderKind::Loading }));
            return;
        };
        if listing.entries.is_empty() {
            rows.push(placeholder(PlaceholderKind::Empty));
            return;
        }
        for entry in &listing.entries {
            let path = dir.join(&entry.name);
            let open = entry.is_dir && expanded(&path);
            rows.push(Row::Node {
                place: place.id,
                path: path.clone(),
                name: entry.display.clone(),
                is_dir: entry.is_dir,
                depth,
            });
            if open {
                self.push_children(place, &path, depth + 1, rows, expanded);
            }
        }
    }

    /// Drop the listings no place has opened.
    fn drop_unopened(&mut self) {
        let opened: HashSet<&PathBuf> = self.places.iter().flat_map(|place| &place.opened).collect();
        self.dirs.retain(|path, _| opened.contains(path));
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: with test-support, gpui_kit's glob exports a `test`
    // macro that shadows the built-in `#[test]`.
    use std::path::{Path, PathBuf};

    use super::{Entry, Listing, PlaceSpec, PlaceholderKind, Row, RowKey, SavedPlace, TreeModel, compare_entries};

    fn dir(path: &str) -> PlaceSpec {
        PlaceSpec { owner: 0, path: PathBuf::from(path), is_dir: true }
    }

    fn listing(names: &[(&str, bool)]) -> Listing {
        let mut entries: Vec<_> = names.iter().map(|(n, d)| Entry::new((*n).into(), *d)).collect();
        entries.sort_by(compare_entries);
        Listing { entries, ..Listing::default() }
    }

    fn paths(m: &TreeModel) -> Vec<String> {
        let mut rows = Vec::new();
        for place in m.places() {
            m.push_rows(place.id, 0, &mut rows);
        }
        rows.iter()
            .map(|row| match row {
                Row::Node { path, depth, .. } => format!("{}{}", "  ".repeat(*depth), path.display()),
                Row::Placeholder { depth, kind, .. } => format!("{}<{kind:?}>", "  ".repeat(*depth)),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_listing_names_the_repositories_directly_inside_it() {
        let root = std::env::temp_dir().join(format!("scryne-model-repos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("repo/.git")).unwrap();
        std::fs::write(root.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::create_dir_all(root.join("wt")).unwrap();
        std::fs::write(root.join("wt/.git"), "gitdir: ../repo/.git/worktrees/wt\n").unwrap();
        std::fs::create_dir_all(root.join("fake/.git")).unwrap();
        std::fs::create_dir_all(root.join("plain")).unwrap();
        std::fs::write(root.join("file.txt"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("repo"), root.join("link")).unwrap();
        let listed = super::list_dir(&root).unwrap();
        assert_eq!(listed.repos, ["repo", "wt"].map(std::ffi::OsString::from));
        let mut m = TreeModel::new();
        let r = m.set_places(&[PlaceSpec { owner: 0, path: root.clone(), is_dir: true }])[0];
        m.open(r, &root);
        m.apply_listing(&root, listed);
        assert_eq!(m.child_repos().collect::<Vec<_>>(), [root.join("repo"), root.join("wt")]);
        // The same test makes a listed directory a repository root.
        let roots = ["repo", "wt", "fake"].map(|name| super::list_dir(&root.join(name)).unwrap().is_repo);
        assert_eq!(roots, [true, true, false]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sorts_directories_first_case_insensitive() {
        let l = listing(&[("b.txt", false), ("Zeta", true), ("alpha", true), ("A.txt", false)]);
        let names: Vec<_> = l.entries.iter().map(|e| e.name.to_str().unwrap()).collect();
        assert_eq!(names, ["alpha", "Zeta", "A.txt", "b.txt"]);
    }

    #[test]
    fn a_directory_in_two_places_is_listed_once_and_expands_per_place() {
        let mut m = TreeModel::new();
        let added = m.set_places(&[dir("/w"), dir("/w/a")]);
        let (w, a) = (added[0], added[1]);
        // Each root is opened once; /w/a needs one listing for both places.
        assert!(m.open(w, Path::new("/w")));
        assert!(m.open(a, Path::new("/w/a")));
        m.apply_listing(Path::new("/w"), listing(&[("a", true)]));
        assert!(!m.set_expanded(w, Path::new("/w/a"), true));
        m.apply_listing(Path::new("/w/a"), listing(&[("x", true), ("f", false)]));
        assert_eq!(m.listed_dirs().count(), 2);

        // Expanding /w/a/x under /w leaves it collapsed under /w/a.
        assert!(m.set_expanded(w, Path::new("/w/a/x"), true));
        m.apply_listing(Path::new("/w/a/x"), listing(&[]));
        assert!(m.is_expanded(w, Path::new("/w/a/x")));
        assert!(!m.is_expanded(a, Path::new("/w/a/x")));
        assert_eq!(
            paths(&m),
            ["/w", "  /w/a", "    /w/a/x", "      <Empty>", "    /w/a/f", "/w/a", "  /w/a/x", "  /w/a/f"]
        );

        // Dropping /w keeps what /w/a opened, and nothing else.
        m.set_places(&[dir("/w/a")]);
        let mut listed: Vec<_> = m.listed_dirs().cloned().collect();
        listed.sort();
        assert_eq!(listed, [PathBuf::from("/w/a")]);
        assert_eq!(m.places()[0].id, a);
        assert_eq!(paths(&m), ["/w/a", "  /w/a/x", "  /w/a/f"]);
    }

    #[test]
    fn rows_under_a_project_start_one_level_in() {
        let mut m = TreeModel::new();
        let w = m.set_places(&[dir("/w")])[0];
        m.open(w, Path::new("/w"));
        m.apply_listing(Path::new("/w"), listing(&[("a", true)]));
        let mut rows = vec![Row::Project { project: 3 }, Row::Session { project: 3, session: 7 }];
        m.push_rows(w, 1, &mut rows);
        assert_eq!(rows.iter().map(Row::depth).collect::<Vec<_>>(), [0, 1, 1, 2]);
        assert_eq!(
            rows.iter().filter_map(Row::key).collect::<Vec<_>>(),
            [
                RowKey::Project(3),
                RowKey::Session(7),
                RowKey::Node(w, PathBuf::from("/w")),
                RowKey::Node(w, PathBuf::from("/w/a")),
            ]
        );
        assert!(
            rows.iter().all(|row| row.node().is_none() == matches!(row, Row::Project { .. } | Row::Session { .. }))
        );
    }

    #[test]
    fn a_listing_keeps_expansion_and_drops_deleted_directories() {
        let mut m = TreeModel::new();
        let r = m.set_places(&[dir("/r")])[0];
        m.open(r, Path::new("/r"));
        m.apply_listing(Path::new("/r"), listing(&[("a", true), ("f.txt", false)]));
        m.set_expanded(r, Path::new("/r/a"), true);
        m.apply_listing(Path::new("/r/a"), listing(&[("x", false)]));
        assert_eq!(paths(&m), ["/r", "  /r/a", "    /r/a/x", "  /r/f.txt"]);

        // Rename f.txt -> g.txt, add b/: a/ stays expanded.
        m.apply_listing(Path::new("/r"), listing(&[("a", true), ("b", true), ("g.txt", false)]));
        assert_eq!(paths(&m), ["/r", "  /r/a", "    /r/a/x", "  /r/b", "  /r/g.txt"]);
        assert_eq!(m.is_dir_in(r, Path::new("/r/g.txt")), Some(false));
        assert_eq!(m.is_dir_in(r, Path::new("/r/f.txt")), None);

        // Delete a/ with its listing.
        m.apply_listing(Path::new("/r"), listing(&[("b", true), ("g.txt", false)]));
        assert!(!m.is_expanded(r, Path::new("/r/a")));
        assert_eq!(m.listed_dirs().count(), 1);
        assert_eq!(m.is_dir_in(r, Path::new("/r/a/x")), None);

        // Collapse all keeps the roots open.
        m.set_expanded(r, Path::new("/r/b"), true);
        m.collapse_all();
        assert!(m.is_expanded(r, Path::new("/r")) && !m.is_expanded(r, Path::new("/r/b")));
    }

    #[test]
    fn a_file_root_lists_nothing() {
        let mut m = TreeModel::new();
        let f = m.set_places(&[PlaceSpec { owner: 0, path: "/w/notes.md".into(), is_dir: false }])[0];
        assert_eq!(m.is_dir_in(f, Path::new("/w/notes.md")), Some(false));
        assert!(!m.set_expanded(f, Path::new("/w/notes.md"), true));
        assert_eq!(paths(&m), ["/w/notes.md"]);
        assert_eq!(m.dir_count(), 0);
    }

    #[test]
    fn places_match_by_owner_and_path() {
        let mut m = TreeModel::new();
        let first = m.set_places(&[dir("/a"), PlaceSpec { owner: 1, ..dir("/a") }]);
        assert_eq!(first.len(), 2);
        m.open(first[0], Path::new("/a"));
        m.apply_listing(Path::new("/a"), listing(&[("d", true)]));
        m.set_expanded(first[1], Path::new("/a"), false);
        // Reorder, drop one, add one: the kept place keeps its id and expansion.
        let added = m.set_places(&[dir("/b"), PlaceSpec { owner: 1, ..dir("/a") }]);
        assert_eq!(added.len(), 1);
        assert_eq!(m.places()[1].id, first[1]);
        assert!(!m.is_expanded(first[1], Path::new("/a")));
        // The listing went with the only place that had opened it; /b is
        // not opened yet.
        assert_eq!(m.listed_dirs().count(), 0);
        assert_eq!(paths(&m)[1], format!("  <{:?}>", PlaceholderKind::Loading));
    }

    #[test]
    fn saved_expansion_comes_back_for_its_place_only() {
        let mut m = TreeModel::new();
        let added = m.set_places(&[dir("/w"), PlaceSpec { owner: 1, ..dir("/w") }]);
        m.open(added[0], Path::new("/w"));
        m.apply_listing(Path::new("/w"), listing(&[("a", true), ("b", true)]));
        m.set_expanded(added[0], Path::new("/w/a"), true);
        m.set_expanded(added[1], Path::new("/w"), false);
        let saved = m.expansion();
        assert_eq!(
            saved,
            [
                SavedPlace { owner: 0, path: "/w".into(), expanded: vec!["/w".into(), "/w/a".into()] },
                SavedPlace { owner: 1, path: "/w".into(), expanded: vec![] },
            ]
        );

        // A new model takes each saved place's expansion, drops what is not
        // under its root, and opens nothing until asked.
        let mut m = TreeModel::new();
        let mut saved = saved;
        saved[0].expanded.push("/elsewhere".into());
        m.restore_expansion(saved);
        let added = m.set_places(&[dir("/w"), PlaceSpec { owner: 1, ..dir("/w") }, dir("/x")]);
        assert_eq!(m.expanded_dirs(added[0]), [PathBuf::from("/w"), PathBuf::from("/w/a")]);
        let found = m.expanded_dirs(added[1]);
        assert!(found.is_empty(), "{found:?}");
        assert_eq!(m.expanded_dirs(added[2]), [PathBuf::from("/x")]);
        assert_eq!(m.listed_dirs().count(), 0);

        // Saved expansion is used once: an item removed and added again
        // starts expanded at its root only.
        m.set_places(&[]);
        let again = m.set_places(&[dir("/w")]);
        assert_eq!(m.expanded_dirs(again[0]), [PathBuf::from("/w")]);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_names_keep_their_real_path() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};
        // Two names that differ only in their invalid byte share a lossy name.
        let (a, b) = (OsStr::from_bytes(b"caf\xe9"), OsStr::from_bytes(b"caf\xe8"));
        let entries = [a, b].map(|name| Entry::new(name.to_os_string(), false));
        assert_eq!(entries[0].display, entries[1].display);
        let mut m = TreeModel::new();
        let r = m.set_places(&[dir("/r")])[0];
        m.open(r, Path::new("/r"));
        m.apply_listing(Path::new("/r"), Listing { entries: entries.to_vec(), ..Listing::default() });
        assert_eq!(m.is_dir_in(r, &Path::new("/r").join(a)), Some(false));
        assert_eq!(m.is_dir_in(r, &Path::new("/r").join(b)), Some(false));
    }
}
