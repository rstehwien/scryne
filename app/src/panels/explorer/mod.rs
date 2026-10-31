//! Explorer panel: a lazy, virtualized file tree over a workspace root.
//!
//! Why not Kit's `Tree`/`TreeState`: it takes the whole item tree up front,
//! treats "has children" as "is a folder" (an unlisted directory would need a
//! fake child), clears the selection on every `set_items`, and rebuilds by
//! cloning; it also has no Home/End/PageUp/PageDown or "left goes to parent".
//! Lazy listing, watcher refreshes that keep selection and scroll, and
//! `reveal` are all easier over our own model: an arena of listed nodes
//! ([`model::TreeModel`]) flattened to visible rows and drawn with GPUI's
//! `uniform_list`, which only lays out the rows on screen.
//!
//! Directory listings run on the background executor. Each listed directory
//! is watched ([`watch::DirWatcher`]); changes re-list only those
//! directories and merge the result, so expansion, selection, and scroll
//! position survive. Repositories among the listed directories get a
//! bounded `git status` in the background ([`git`]) for subtle name colors,
//! re-run (debounced) when a file in them is written and when their `index`
//! or `HEAD` changes.

mod git;
pub mod model;
mod watch;

use std::{
    collections::BTreeSet,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex,
    scroll::ScrollableElement,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};

use self::{
    git::GitState,
    model::{NodeId, PlaceholderKind, Row, TreeModel},
    watch::{Changes, DirWatcher},
};
use super::{EXPLORER_PANEL, PanelKind, ScrynePanel};
use crate::{actions::OpenFile, attention::Attention};

/// Key context of the explorer; its bindings apply only while it has focus.
pub const KEY_CONTEXT: &str = "ScryneExplorer";

const ROW_HEIGHT: Pixels = px(24.);
const INDENT: Pixels = px(12.);
/// Horizontal inset of the rounded row highlight from the panel edges.
const ROW_INSET: Pixels = px(4.);
/// Left padding inside the row highlight, before indentation.
const ROW_PAD_LEFT: Pixels = px(3.);
const CHEVRON_WIDTH: Pixels = px(16.);
/// How long watcher events are gathered before re-listing.
const WATCH_DEBOUNCE: Duration = Duration::from_millis(60);

gpui_kit::actions!(
    scryne_explorer,
    [
        SelectPrev,
        SelectNext,
        SelectFirst,
        SelectLast,
        SelectPageUp,
        SelectPageDown,
        /// Expand the selected directory, or move to its first child.
        ExpandOrDescend,
        /// Collapse the selected directory, or move to its parent.
        CollapseOrAscend,
        /// Open the selected file, or toggle the selected directory.
        Activate,
        CollapseAll,
        Refresh,
    ]
);

pub fn init(cx: &mut App) {
    let ctx = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", SelectPrev, ctx),
        KeyBinding::new("down", SelectNext, ctx),
        KeyBinding::new("home", SelectFirst, ctx),
        KeyBinding::new("end", SelectLast, ctx),
        KeyBinding::new("pageup", SelectPageUp, ctx),
        KeyBinding::new("pagedown", SelectPageDown, ctx),
        KeyBinding::new("right", ExpandOrDescend, ctx),
        KeyBinding::new("left", CollapseOrAscend, ctx),
        KeyBinding::new("enter", Activate, ctx),
        KeyBinding::new("space", Activate, ctx),
    ]);
}

pub struct ExplorerPanel {
    focus: FocusHandle,
    root: PathBuf,
    model: TreeModel,
    /// The selection, by path: node ids are reused once freed, so an id
    /// alone could silently move to a new entry.
    selected: Option<PathBuf>,
    scroll: UniformListScrollHandle,
    /// First listings of directories (the laziness measure).
    listings: usize,
    /// Re-listings caused by watcher events or Refresh.
    refreshes: usize,
    /// Listings (first or re-listings) whose results have not arrived yet.
    in_flight: usize,
    /// Target of a `reveal` still waiting for ancestor listings.
    pending_reveal: Option<PathBuf>,
    /// Rows the virtual list rendered in its last frame (instrumentation).
    rendered_rows: usize,
    watcher: Option<DirWatcher>,
    git: GitState,
    _tasks: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ExplorerPanel {
    pub fn new(root: PathBuf, _window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut tasks = Vec::new();
            let watcher = match DirWatcher::new() {
                Ok((watcher, events)) => {
                    tasks.push(Self::watch_loop(events, cx));
                    Some(watcher)
                }
                Err(err) => {
                    eprintln!("explorer: file watching unavailable: {err}");
                    None
                }
            };
            let attention = cx.observe(&Attention::global(cx), |_, _, cx| cx.notify());
            let mut this = Self {
                focus: cx.focus_handle(),
                model: TreeModel::new(root.clone()),
                root,
                selected: None,
                scroll: UniformListScrollHandle::new(),
                listings: 0,
                refreshes: 0,
                in_flight: 0,
                pending_reveal: None,
                rendered_rows: 0,
                watcher,
                git: GitState::default(),
                _tasks: tasks,
                _subscriptions: vec![attention],
            };
            let root_id = this.model.root();
            this.load_dir(root_id, cx);
            this
        })
    }

    /// Rebuild from the JSON written by `dump`. Expansion and selection are
    /// not persisted: the rebuilt explorer starts with only the root listed.
    pub fn restore(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let root = PathBuf::from(info.get("root")?.as_str()?);
        Some(Self::new(root, window, cx))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// How many directories have been listed for the first time (root included).
    pub fn listing_count(&self) -> usize {
        self.listings
    }

    /// How many directory re-listings watcher events (or Refresh) caused.
    pub fn refresh_count(&self) -> usize {
        self.refreshes
    }

    /// Visible rows, placeholders included.
    pub fn visible_row_count(&self) -> usize {
        self.model.rows().len()
    }

    /// Directories currently watched for changes.
    pub fn watched_count(&self) -> usize {
        self.watcher.as_ref().map_or(0, DirWatcher::watched_count)
    }

    /// True while any listing (first load or reveal) is in flight.
    pub fn is_loading(&self) -> bool {
        self.in_flight > 0 || self.pending_reveal.is_some()
    }

    pub fn selected_path(&self) -> Option<&Path> {
        self.selected.as_deref().filter(|path| self.model.find(path).is_some())
    }

    fn selected_id(&self) -> Option<NodeId> {
        self.selected.as_deref().and_then(|path| self.model.find(path))
    }

    /// Visible row index of the selection.
    pub fn selected_row(&self) -> Option<usize> {
        self.selected_id().and_then(|id| self.model.row_of(id))
    }

    /// How many rows the virtual list rendered in its last frame: about a
    /// viewport's worth, however many rows are visible in total.
    pub fn last_rendered_rows(&self) -> usize {
        self.rendered_rows
    }

    /// Git status letter shown for a listed file (`M`, `U`, ...), if any.
    pub fn git_status_letter(&self, path: &Path) -> Option<&'static str> {
        self.git.status(path, false).map(git::Status::letter)
    }

    /// Visible paths in display order (for tests and the trial).
    pub fn visible_paths(&self) -> Vec<PathBuf> {
        self.model
            .rows()
            .iter()
            .filter_map(|row| match row {
                Row::Node(id) => Some(self.model.node(*id).path.clone()),
                Row::Placeholder { .. } => None,
            })
            .collect()
    }

    pub fn is_expanded(&self, path: &Path) -> bool {
        self.model.find(path).is_some_and(|id| self.model.node(id).expanded)
    }

    /// Select a listed path without expanding anything (false if not listed).
    pub fn select_path(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.model.find(path) else { return false };
        self.select(id, None, cx);
        true
    }

    /// Expand a listed directory, listing it if needed (false if not listed).
    pub fn expand_path(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.model.find(path).filter(|id| self.model.node(*id).is_dir) else { return false };
        self.set_expanded(id, true, cx);
        true
    }

    /// Scroll the list by `rows` rows (positive is down), as a wheel would.
    pub fn scroll_by_rows(&mut self, rows: isize, cx: &mut Context<Self>) {
        let handle = self.scroll.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let max = (self.model.rows().len() as f32 * ROW_HEIGHT - handle.bounds().size.height).max(px(0.));
        let y = (offset.y - ROW_HEIGHT * rows as f32).clamp(-max, px(0.));
        handle.set_offset(point(offset.x, y));
        cx.notify();
    }

    /// Index of the first visible row.
    pub fn scroll_top_row(&self) -> usize {
        let offset = self.scroll.0.borrow().base_handle.offset();
        ((-offset.y) / ROW_HEIGHT).floor().max(0.) as usize
    }

    /// Expand ancestors of `path` (loading them as needed: exactly one listing
    /// per unlisted ancestor), select it, and scroll it into view. Completes
    /// asynchronously when ancestors must be listed first.
    pub fn reveal(&mut self, path: &Path, _window: &mut Window, cx: &mut Context<Self>) {
        let path = if path.is_absolute() { path.to_path_buf() } else { self.root.join(path) };
        if !path.starts_with(&self.root) {
            eprintln!("explorer: {} is outside {}", path.display(), self.root.display());
            return;
        }
        self.pending_reveal = Some(path);
        self.advance_reveal(cx);
    }

    /// Walk from the root towards the pending reveal target, expanding
    /// listed ancestors; stops at the first unlisted one and lists it (the
    /// listing's completion calls back here).
    fn advance_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.pending_reveal.clone() else { return };
        let Ok(rel) = target.strip_prefix(&self.root) else {
            self.pending_reveal = None;
            return;
        };
        let mut current = self.model.root();
        for component in rel.components() {
            let node = self.model.node(current);
            if !node.is_dir {
                eprintln!("explorer: reveal target {} is under a file", target.display());
                self.pending_reveal = None;
                return;
            }
            if node.loading {
                return;
            }
            if node.children.is_none() {
                if node.error.is_some() {
                    self.pending_reveal = None;
                    return;
                }
                self.model.node_mut(current).expanded = true;
                self.load_dir(current, cx);
                return;
            }
            self.model.node_mut(current).expanded = true;
            let next = self.model.node(current).children.as_ref().and_then(|children| {
                children.iter().copied().find(|&c| self.model.node(c).path.file_name() == Some(component.as_os_str()))
            });
            match next {
                Some(next) => current = next,
                None => {
                    eprintln!("explorer: reveal target {} not found", target.display());
                    self.pending_reveal = None;
                    self.rebuild_rows();
                    cx.notify();
                    return;
                }
            }
        }
        self.pending_reveal = None;
        self.rebuild_rows();
        if current != self.model.root() {
            self.select(current, Some(ScrollStrategy::Center), cx);
        }
    }

    // ---- loading and refreshing ----

    /// List a directory for the first time, off the UI thread.
    fn load_dir(&mut self, id: NodeId, cx: &mut Context<Self>) {
        let node = self.model.node_mut(id);
        if node.loading || node.children.is_some() || !node.is_dir {
            return;
        }
        node.loading = true;
        node.error = None;
        let path = node.path.clone();
        self.listings += 1;
        self.in_flight += 1;
        self.rebuild_rows();
        cx.notify();

        let listing = cx.background_spawn({
            let path = path.clone();
            async move { model::list_dir(&path) }
        });
        cx.spawn(async move |this, cx| {
            let listing = listing.await;
            let _ = this.update(cx, |this, cx| {
                this.in_flight -= 1;
                // The node may have been removed (its parent re-listed) meanwhile.
                let Some(id) = this.model.find(&path) else { return };
                match listing {
                    Ok(listing) => {
                        let is_repo = listing.is_repo;
                        let removed = this.model.apply_listing(id, listing);
                        this.forget(removed);
                        if let Some(watcher) = this.watcher.as_mut() {
                            watcher.watch(&path);
                        }
                        if is_repo {
                            this.track_repo(&path);
                            this.git.refresh(path.clone(), cx);
                        }
                    }
                    Err(err) => {
                        eprintln!("explorer: cannot list {}: {err}", path.display());
                        this.model.set_error(id, err.to_string());
                    }
                }
                this.rebuild_rows();
                this.advance_reveal(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Drop watches (and git state) for listed directories that disappeared.
    fn forget(&mut self, removed_dirs: Vec<PathBuf>) {
        for dir in removed_dirs {
            let git_dir = self.git.forget(&dir);
            if let Some(watcher) = self.watcher.as_mut() {
                watcher.unwatch(&dir);
                if let Some(git_dir) = git_dir {
                    watcher.unwatch(&git_dir);
                }
            }
        }
    }

    /// Watch `repo`'s Git directory (for its `index` and `HEAD`) the first
    /// time its status is requested.
    fn track_repo(&mut self, repo: &Path) {
        if let Some(git_dir) = self.git.track(repo)
            && let Some(watcher) = self.watcher.as_mut()
        {
            watcher.watch(&git_dir);
        }
    }

    fn watch_loop(events: async_channel::Receiver<notify::Event>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                cx.background_executor().timer(WATCH_DEBOUNCE).await;
                let mut batch = vec![first];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                let changes = Changes::from_events(batch);
                if this.update(cx, |this, cx| this.apply_changes(changes, cx)).is_err() {
                    break;
                }
            }
        })
    }

    fn apply_changes(&mut self, changes: Changes, cx: &mut Context<Self>) {
        if changes.rescan {
            // Events were dropped: re-list everything (which also re-reads
            // the status of every repository with a listed directory).
            self.refresh_all(cx);
            return;
        }
        // Writes (and staging or commits, via `index` and `HEAD`) change Git
        // status without changing any listing.
        let repos: BTreeSet<PathBuf> = changes.paths.iter().filter_map(|path| self.git.repo_for_change(path)).collect();
        for repo in repos {
            self.git.schedule(repo, cx);
        }
        let dirs: Vec<PathBuf> = changes
            .dirs
            .into_iter()
            .filter(|dir| self.model.find(dir).is_some_and(|id| self.model.node(id).children.is_some()))
            .collect();
        if !dirs.is_empty() {
            self.relist(dirs, changes.renames, cx);
        }
    }

    /// Re-list already-listed directories and merge the results, keeping
    /// expansion, selection (following a rename), and scroll position.
    fn relist(&mut self, dirs: Vec<PathBuf>, renames: Vec<(PathBuf, PathBuf)>, cx: &mut Context<Self>) {
        self.in_flight += 1;
        let listings = cx.background_spawn(async move {
            dirs.into_iter().map(|dir| {
                let listing = model::list_dir(&dir);
                (dir, listing)
            }).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let listings = listings.await;
            let _ = this.update(cx, |this, cx| {
                this.in_flight -= 1;
                let selected_path = this.selected_path().map(Path::to_path_buf);
                let selected_row = this.selected_row();
                // Where the selection sits among its siblings, to pick a
                // neighbour if it is deleted. By path: ids freed by this
                // batch may be reused for new entries.
                let selected_slot = this.selected_id().and_then(|id| {
                    let parent = this.model.node(id).parent?;
                    let ix = this.model.node(parent).children.as_ref()?.iter().position(|&c| c == id)?;
                    Some((this.model.node(parent).path.clone(), ix))
                });
                let mut repos = BTreeSet::new();
                for (dir, listing) in listings {
                    let Some(id) = this.model.find(&dir) else { continue };
                    match listing {
                        Ok(listing) => {
                            this.refreshes += 1;
                            let removed = this.model.apply_listing(id, listing);
                            this.forget(removed);
                            if let Some(repo) = this.repo_for(id) {
                                this.track_repo(&repo);
                                repos.insert(repo);
                            }
                        }
                        // Removed directories are dropped by their parent's re-listing.
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                        Err(err) => eprintln!("explorer: cannot re-list {}: {err}", dir.display()),
                    }
                }
                for repo in repos {
                    this.git.schedule(repo, cx);
                }

                // Keep the selection: same path, else the renamed node, else
                // the sibling now in its place, else its parent, else
                // whatever now sits at its old row.
                if let Some(old) = selected_path.filter(|path| this.model.find(path).is_none()) {
                    let root = this.model.root();
                    let id = renames
                        .iter()
                        .find(|(from, _)| *from == old)
                        .and_then(|(_, to)| this.model.find(to))
                        .or_else(|| {
                            let (parent_path, ix) = selected_slot?;
                            let parent = this.model.find(&parent_path)?;
                            let siblings = this.model.node(parent).children.as_ref()?;
                            siblings.get(ix.min(siblings.len().saturating_sub(1))).copied()
                                .or((parent != root).then_some(parent))
                        });
                    this.rebuild_rows();
                    let id = id.or_else(|| selected_row.and_then(|row| this.nearest_node_row(row, true)));
                    this.selected = id.map(|id| this.model.node(id).path.clone());
                } else {
                    this.rebuild_rows();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The repository root containing `id` (the nearest listed ancestor that
    /// holds `.git`).
    fn repo_for(&self, mut id: NodeId) -> Option<PathBuf> {
        loop {
            let node = self.model.node(id);
            if node.is_repo {
                return Some(node.path.clone());
            }
            id = node.parent?;
        }
    }

    /// Re-list every listed directory.
    fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let dirs = self.model.loaded_dirs().map(|(_, n)| n.path.clone()).collect();
        self.relist(dirs, Vec::new(), cx);
    }

    /// Rebuild visible rows, keeping the top visible row in place when rows
    /// are inserted or removed above it.
    fn rebuild_rows(&mut self) {
        let handle = self.scroll.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let top = ((-offset.y) / ROW_HEIGHT).floor().max(0.) as usize;
        let anchor = self.model.rows().get(top).copied();
        self.model.rebuild_rows();
        let Some(anchor) = anchor else { return };
        if let Some(new_top) = self.model.rows().iter().position(|r| *r == anchor)
            && new_top != top
        {
            let delta = ROW_HEIGHT * (new_top as f32 - top as f32);
            handle.set_offset(point(offset.x, offset.y - delta));
        }
    }

    // ---- selection and expansion ----

    fn select(&mut self, id: NodeId, scroll: Option<ScrollStrategy>, cx: &mut Context<Self>) {
        self.selected = Some(self.model.node(id).path.clone());
        if let Some(strategy) = scroll
            && let Some(row) = self.model.row_of(id)
        {
            self.scroll.scroll_to_item(row, strategy);
        }
        cx.notify();
    }

    /// The nearest node row to `row`, searching forward first when `forward`.
    fn nearest_node_row(&self, row: usize, forward: bool) -> Option<NodeId> {
        let rows = self.model.rows();
        if rows.is_empty() {
            return None;
        }
        let row = row.min(rows.len() - 1);
        let node_at = |ix: usize| match rows[ix] {
            Row::Node(id) => Some(id),
            Row::Placeholder { .. } => None,
        };
        let fwd = || (row..rows.len()).find_map(node_at);
        let back = || (0..=row).rev().find_map(node_at);
        if forward { fwd().or_else(back) } else { back().or_else(fwd) }
    }

    fn select_row(&mut self, row: usize, forward: bool, cx: &mut Context<Self>) {
        if let Some(id) = self.nearest_node_row(row, forward) {
            self.select(id, Some(ScrollStrategy::Nearest), cx);
        }
    }

    fn set_expanded(&mut self, id: NodeId, expanded: bool, cx: &mut Context<Self>) {
        let node = self.model.node_mut(id);
        if !node.is_dir || node.expanded == expanded {
            return;
        }
        node.expanded = expanded;
        if expanded && node.children.is_none() {
            self.load_dir(id, cx);
        }
        self.rebuild_rows();
        cx.notify();
    }

    fn toggle(&mut self, id: NodeId, cx: &mut Context<Self>) {
        let expanded = self.model.node(id).expanded;
        self.set_expanded(id, !expanded, cx);
    }

    fn open(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        let node = self.model.node(id);
        if node.is_dir {
            self.toggle(id, cx);
            return;
        }
        let action = OpenFile { path: node.path.clone() };
        let focus = self.focus.clone();
        // Deferred so a handler that touches this panel does not re-enter it.
        window.defer(cx, move |window, cx| focus.dispatch_action(&action, window, cx));
    }

    fn page_rows(&self) -> usize {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        ((height / ROW_HEIGHT).floor() as usize).saturating_sub(1).max(1)
    }

    fn current_row(&self) -> Option<usize> {
        self.selected_row()
    }

    fn on_select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.current_row().map_or(0, |r| r.saturating_sub(1));
        self.select_row(row, false, cx);
    }

    fn on_select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.current_row().map_or(0, |r| r + 1);
        self.select_row(row, true, cx);
    }

    fn on_select_first(&mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>) {
        self.select_row(0, true, cx);
    }

    fn on_select_last(&mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>) {
        self.select_row(usize::MAX, false, cx);
    }

    fn on_page_up(&mut self, _: &SelectPageUp, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.current_row().unwrap_or(0).saturating_sub(self.page_rows());
        self.select_row(row, false, cx);
    }

    fn on_page_down(&mut self, _: &SelectPageDown, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.current_row().unwrap_or(0) + self.page_rows();
        self.select_row(row, false, cx);
    }

    fn on_expand(&mut self, _: &ExpandOrDescend, _: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_id() else { return self.select_row(0, true, cx) };
        let node = self.model.node(id);
        if !node.is_dir {
            return;
        }
        if !node.expanded {
            self.set_expanded(id, true, cx);
        } else if let Some(&first) = node.children.as_ref().and_then(|c| c.first()) {
            self.select(first, Some(ScrollStrategy::Nearest), cx);
        }
    }

    fn on_collapse(&mut self, _: &CollapseOrAscend, _: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_id() else { return self.select_row(0, true, cx) };
        let node = self.model.node(id);
        if node.is_dir && node.expanded {
            self.set_expanded(id, false, cx);
        } else if let Some(parent) = node.parent.filter(|&p| p != self.model.root()) {
            self.select(parent, Some(ScrollStrategy::Nearest), cx);
        }
    }

    fn on_activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_id() {
            self.open(id, window, cx);
        }
    }

    fn on_collapse_all(&mut self, _: &CollapseAll, _: &mut Window, cx: &mut Context<Self>) {
        self.model.collapse_all();
        self.model.rebuild_rows();
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        if let Some(id) = self.selected_id()
            && self.model.row_of(id).is_none()
        {
            // Move the selection to its top-level ancestor, which stays visible.
            let mut top = id;
            while let Some(parent) = self.model.node(top).parent.filter(|&p| p != self.model.root()) {
                top = parent;
            }
            self.selected = Some(self.model.node(top).path.clone());
        }
        cx.notify();
    }

    fn on_refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        self.refresh_all(cx);
    }

    fn on_row_click(&mut self, path: &Path, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        // By path: a stale row's id may since have been reused.
        let Some(id) = self.model.find(path) else { return };
        self.focus.focus(window, cx);
        self.select(id, None, cx);
        let is_dir = self.model.node(id).is_dir;
        match (is_dir, event.click_count()) {
            (true, 1) => self.toggle(id, cx),
            (false, n) if n >= 2 => self.open(id, window, cx),
            _ => {}
        }
    }

    // ---- rendering ----

    fn render_rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let focused = self.focus.contains_focused(window, cx);
        let rows: Vec<AnyElement> = range
            .filter_map(|ix| self.model.rows().get(ix).copied().map(|row| (ix, row)))
            .map(|(ix, row)| self.render_row(ix, row, focused, cx))
            .collect();
        // uniform_list measures with a one-row call before rendering the
        // visible range, so the last call of a frame is the visible range.
        self.rendered_rows = rows.len();
        rows
    }

    fn render_row(&self, ix: usize, row: Row, focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let indent = row.indent(&self.model);
        // Rows are a full-width hit target holding an inset, rounded "pill"
        // that carries hover and selection; indentation guides sit on the
        // row so they join up across rows.
        let guides = (0..indent).map(|level| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(ROW_INSET + px(1.) + ROW_PAD_LEFT + INDENT * level as f32 + CHEVRON_WIDTH / 2.)
                .w(px(1.))
                .bg(theme.border.opacity(0.7))
        });
        let row_div = div().id(("explorer-row", ix)).relative().h(ROW_HEIGHT).w_full().px(ROW_INSET).py(px(1.)).children(guides);
        let pill = h_flex()
            .size_full()
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .pl(ROW_PAD_LEFT + INDENT * indent as f32)
            .pr_1()
            .gap(px(4.))
            .text_size(px(13.));

        let id = match row {
            Row::Node(id) => id,
            Row::Placeholder { parent, kind } => {
                let muted = theme.muted_foreground;
                let (icon, label): (AnyElement, SharedString) = match kind {
                    PlaceholderKind::Loading => (
                        Spinner::new().icon(IconName::LoaderCircle).xsmall().color(muted).into_any_element(),
                        "Loading…".into(),
                    ),
                    PlaceholderKind::Empty => (div().into_any_element(), "Empty folder".into()),
                    PlaceholderKind::Error => (
                        Icon::new(IconName::CircleAlert).xsmall().text_color(theme.danger).into_any_element(),
                        self.model.node(parent).error.clone().unwrap_or_else(|| "Cannot read folder".into()),
                    ),
                };
                return row_div
                    .child(
                        pill.child(div().w(CHEVRON_WIDTH).flex().justify_center().child(icon))
                            .child(div().italic().text_color(muted).truncate().child(label)),
                    )
                    .into_any_element();
            }
        };

        let node = self.model.node(id);
        let selected = self.selected.as_deref() == Some(node.path.as_path());
        let status = self.git.status(&node.path, node.is_dir);
        let name_color = status.map_or(theme.foreground, |s| s.color(theme));
        let icon_color = if node.is_dir { theme.blue.opacity(0.85) } else { theme.muted_foreground };

        let chevron = div().w(CHEVRON_WIDTH).flex_shrink_0().flex().justify_center().when(node.is_dir, |this| {
            this.child(
                Icon::new(if node.expanded { IconName::ChevronDown } else { IconName::ChevronRight })
                    .size(px(14.))
                    .text_color(theme.muted_foreground),
            )
        });

        let pill = pill
            .map(|this| match (selected, focused) {
                (true, true) => this.bg(theme.list_active).border_color(theme.list_active_border),
                (true, false) => this.bg(theme.list_active.opacity(0.5)),
                (false, _) => this.hover(|s| s.bg(theme.list_hover)),
            })
            .child(chevron)
            .child(file_icon(node).size(px(15.)).text_color(icon_color))
            .child(div().flex_1().min_w_0().truncate().text_color(name_color).child(node.name.clone()))
            .when_some(status.filter(|_| node.is_dir), |this, s| {
                this.child(div().size(px(6.)).mr_1().rounded_full().flex_shrink_0().bg(s.color(theme).opacity(0.8)))
            })
            .when_some(status.filter(|_| !node.is_dir), |this, s| {
                this.child(div().text_xs().text_color(s.color(theme)).mr_1().child(s.letter()))
            });

        let path = node.path.clone();
        row_div
            .cursor_pointer()
            .child(pill)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| this.on_row_click(&path, event, window, cx)))
            .into_any_element()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let name = self.model.node(self.model.root()).name.to_uppercase();
        h_flex()
            .h(px(30.))
            .flex_shrink_0()
            .pl_3()
            .pr_1()
            .gap_1()
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .font_semibold()
                    .text_color(theme.muted_foreground)
                    .child(name),
            )
            .child(
                Button::new("explorer-collapse-all")
                    .ghost()
                    .xsmall()
                    .icon(Icon::default().data(CHEVRONS_DOWN_UP_SVG))
                    .tooltip("Collapse All")
                    .on_click(cx.listener(|this, _, window, cx| this.on_collapse_all(&CollapseAll, window, cx))),
            )
            .child(
                Button::new("explorer-refresh")
                    .ghost()
                    .xsmall()
                    .icon(IconName::RefreshCw)
                    .tooltip("Refresh")
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_all(cx))),
            )
    }
}

/// Icon for a node. Directories use Kit's folder icons; a few file kinds
/// get Lucide icons embedded below (Kit's default asset bundle has only
/// `File` and `FileText`).
fn file_icon(node: &model::Node) -> Icon {
    if node.is_dir {
        return Icon::new(if node.expanded { IconName::FolderOpen } else { IconName::Folder });
    }
    let ext = Path::new(node.name.as_ref())
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "md" | "markdown" | "txt" | "rst" => Icon::new(IconName::FileText),
        "rs" | "java" | "kt" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "h" | "cpp" | "cs" | "rb"
        | "sh" | "toml" | "json" | "yaml" | "yml" | "xml" | "html" | "css" => Icon::default().data(FILE_CODE_SVG),
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" => Icon::default().data(FILE_IMAGE_SVG),
        _ => Icon::new(IconName::File),
    }
}

// Lucide icons, embedded because Kit's default asset bundle does not
// include them. Copyright (c) Lucide Icons and Contributors; ISC License,
// https://lucide.dev.
const FILE_CODE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10 12.5 8 15l2 2.5"/><path d="m14 12.5 2 2.5-2 2.5"/></svg>"#;
const FILE_IMAGE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><circle cx="10" cy="12" r="2"/><path d="m20 17-1.296-1.296a2.41 2.41 0 0 0-3.408 0L9 22"/></svg>"#;
const CHEVRONS_DOWN_UP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 20 5-5 5 5"/><path d="m7 4 5 5 5-5"/></svg>"#;

impl ScrynePanel for ExplorerPanel {
    fn key(&self) -> SharedString {
        format!("explorer:{}", self.root.display()).into()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::Explorer
    }
    fn label(&self, _cx: &App) -> SharedString {
        "Explorer".into()
    }
    fn detail(&self, _cx: &App) -> SharedString {
        self.root.display().to_string().into()
    }
}

impl EventEmitter<PanelEvent> for ExplorerPanel {}

impl Focusable for ExplorerPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for ExplorerPanel {
    fn panel_name(&self) -> &'static str {
        EXPLORER_PANEL
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        if active {
            let key = self.key();
            Attention::global(cx).update(cx, |a, cx| a.clear(&key, cx));
        }
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self.panel_name());
        // Lossy: serializing a non-UTF-8 `PathBuf` would fail, and `json!` panics.
        state.info = PanelInfo::panel(serde_json::json!({ "root": self.root.to_string_lossy() }));
        state
    }
}

impl Panel for ExplorerPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let attention = Attention::global(cx).read(cx).get(&self.key()).is_some();
        h_flex()
            .gap_1p5()
            .child(self.label(cx))
            .when(attention, |this| this.child(div().size(px(6.)).rounded_full().bg(cx.theme().warning)))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for ExplorerPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.model.rows().len();
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::on_select_prev))
            .on_action(cx.listener(Self::on_select_next))
            .on_action(cx.listener(Self::on_select_first))
            .on_action(cx.listener(Self::on_select_last))
            .on_action(cx.listener(Self::on_page_up))
            .on_action(cx.listener(Self::on_page_down))
            .on_action(cx.listener(Self::on_expand))
            .on_action(cx.listener(Self::on_collapse))
            .on_action(cx.listener(Self::on_activate))
            .on_action(cx.listener(Self::on_collapse_all))
            .on_action(cx.listener(Self::on_refresh))
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(self.render_header(cx))
            .child(
                div()
                    .id("explorer-rows")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .py_1()
                    .child(
                        uniform_list("explorer-list", rows, cx.processor(Self::render_rows))
                            .size_full()
                            .track_scroll(&self.scroll),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
    }
}
