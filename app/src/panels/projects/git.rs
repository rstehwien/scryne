//! Lightweight Git status for the tracked repositories: those the explorer
//! has listed, those holding a place's root, and those a search found.
//!
//! One `git status --porcelain=v2 --branch -z` per repository, each on a
//! thread of its own, at most [`MAX_RUNNING`] at once and one per
//! repository ([`StatusQueue`]). It re-runs (debounced) when a file in a
//! listed directory inside it changes and when a watched `index` or `HEAD`
//! changes, when a poll of its Git directory's [`POLLED`] files sees a
//! change, and on every full sweep. Output is capped so a huge working tree
//! cannot stall the UI; directories (the repository root included) get the
//! strongest status of the files below them. The same read gives the
//! repository's [`RepoSummary`]: branch, commits ahead, counts and operation.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant, SystemTime},
};

use gpui_kit::component::Theme;
use gpui_kit::{Context, Hsla};

use super::{ProjectsPanel, changes::Change};
use crate::platform::path_from_bytes;

/// Most status entries kept per repository.
const MAX_ENTRIES: usize = 10_000;
/// How long a change-triggered refresh waits, so a burst of saves (or an
/// agent rewriting many files) runs `git status` once.
const REFRESH_DEBOUNCE: Duration = Duration::from_millis(250);
/// Most statuses running at once (spec R2.1), fewer with fewer cores.
const MAX_RUNNING: usize = 8;
/// How long a status runs before its row shows `slow` (spec R2.6).
pub const SLOW_AFTER: Duration = Duration::from_secs(10);
/// The files in a Git directory whose change can change a status (spec
/// R2.2): staging, commits, checkouts, stashes, fetches, merges, rebases
/// and upstream changes, and the state of an operation in progress.
const POLLED: [&str; 13] = [
    "HEAD",
    "index",
    "config",
    "FETCH_HEAD",
    "ORIG_HEAD",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
    "rebase-merge",
    "rebase-apply",
    "logs/HEAD",
    "refs/stash",
];
/// Of [`POLLED`], the files whose latest change says how recently a
/// repository was active (spec R2.7).
const ACTIVITY: [&str; 3] = ["HEAD", "index", "logs/HEAD"];
/// Of [`POLLED`], the files a linked worktree keeps in the common Git directory.
const POLLED_COMMON: [&str; 2] = ["config", "refs/stash"];

/// Ordered weakest to strongest; a directory shows its strongest child.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Untracked,
    Added,
    Renamed,
    Modified,
    Deleted,
    Conflict,
}

impl Status {
    pub fn color(self, theme: &Theme) -> Hsla {
        match self {
            Status::Untracked | Status::Added => theme.success,
            Status::Renamed => theme.info,
            Status::Modified => theme.warning,
            Status::Deleted | Status::Conflict => theme.danger,
        }
    }

    pub fn letter(self) -> &'static str {
        match self {
            Status::Untracked => "U",
            Status::Added => "A",
            Status::Renamed => "R",
            Status::Modified => "M",
            Status::Deleted => "D",
            Status::Conflict => "!",
        }
    }

    /// A changed entry's `XY` (porcelain v2, `.` for unchanged).
    fn parse(x: u8, y: u8) -> Self {
        match (x, y) {
            (b'D', _) | (_, b'D') => Status::Deleted,
            (b'R' | b'C', _) => Status::Renamed,
            (b'A', _) => Status::Added,
            _ => Status::Modified,
        }
    }
}

/// What a repository's row shows besides its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoSummary {
    /// The branch name, or `detached @` and 7 characters of the commit.
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: Option<Ahead>,
    /// Files with staged changes.
    pub staged: usize,
    /// Files with unstaged changes, dirty submodules and unmerged files.
    pub unstaged: usize,
    /// Untracked entries; an untracked directory is one.
    pub untracked: usize,
    pub operation: Option<Operation>,
    /// The strongest status of the repository's files.
    pub strongest: Option<Status>,
}

/// Commits ahead of the upstream, or with no upstream (`local`) on no remote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ahead {
    pub commits: usize,
    pub local: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Conflict,
    Merging,
    Rebasing,
    CherryPicking,
    Reverting,
    Bisecting,
}

impl Operation {
    pub fn label(self) -> &'static str {
        match self {
            Operation::Conflict => "CONFLICT",
            Operation::Merging => "MERGING",
            Operation::Rebasing => "REBASING",
            Operation::CherryPicking => "CHERRY-PICKING",
            Operation::Reverting => "REVERTING",
            Operation::Bisecting => "BISECTING",
        }
    }
}

/// A repository row's dot. Ordered weakest to strongest, so a collapsed
/// directory shows the strongest repository below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Dot {
    Ahead,
    File(Status),
    Operation,
}

/// One of a repository row's counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Ahead,
    Staged,
    Unstaged,
    Untracked,
}

impl Count {
    pub fn color(self, theme: &Theme) -> Hsla {
        match self {
            Count::Ahead => theme.info,
            Count::Staged => theme.success,
            Count::Unstaged => theme.warning,
            Count::Untracked => theme.muted_foreground,
        }
    }
}

impl Dot {
    pub fn color(self, theme: &Theme) -> Hsla {
        match self {
            Dot::File(status) => status.color(theme),
            Dot::Operation => theme.danger,
            Dot::Ahead => theme.info,
        }
    }
}

impl RepoSummary {
    /// The strongest file status, else an operation, else commits ahead.
    pub fn dot(&self) -> Option<Dot> {
        if let Some(status) = self.strongest {
            return Some(Dot::File(status));
        }
        if self.operation.is_some() {
            return Some(Dot::Operation);
        }
        self.ahead.map(|_| Dot::Ahead)
    }

    /// The dots a project's indicator weighs (spec 010 R6.2): the row's
    /// dot, and an operation in progress, which a file's dot hides on the
    /// row.
    pub fn dots(&self) -> Vec<Dot> {
        let operation = self.operation.filter(|_| self.strongest.is_some()).map(|_| Dot::Operation);
        self.dot().into_iter().chain(operation).collect()
    }

    /// The row's `↑` and counts, in the row's order; none that are zero.
    pub fn counts(&self) -> Vec<(Count, String)> {
        let ahead = self.ahead.map(|ahead| {
            let local = if ahead.local { " local" } else { "" };
            (Count::Ahead, format!("↑{}{local}", ahead.commits))
        });
        let files = [
            (Count::Staged, '+', self.staged),
            (Count::Unstaged, '~', self.unstaged),
            (Count::Untracked, '?', self.untracked),
        ];
        ahead
            .into_iter()
            .chain(files.into_iter().filter(|&(.., n)| n > 0).map(|(count, sign, n)| (count, format!("{sign}{n}"))))
            .collect()
    }

    /// The counts in words, for their tooltip: "1 staged, 2 ahead of
    /// origin/main".
    pub fn counts_words(&self) -> String {
        let files = [(self.staged, "staged"), (self.unstaged, "unstaged"), (self.untracked, "untracked")];
        let mut words: Vec<String> =
            files.into_iter().filter(|&(n, _)| n > 0).map(|(n, what)| format!("{n} {what}")).collect();
        if let Some(ahead) = self.ahead {
            words.push(match (&self.upstream, ahead.local) {
                (Some(upstream), false) => format!("{} ahead of {upstream}", ahead.commits),
                _ => format!("{} on no remote", ahead.commits),
            });
        }
        words.join(", ")
    }
}

#[derive(Default)]
struct RepoStatus {
    files: HashMap<PathBuf, Status>,
    /// Aggregated status of directories that contain changes.
    dirs: HashMap<PathBuf, Status>,
    summary: RepoSummary,
}

/// Which statuses run: at most `limit` at once and one per repository. A
/// repository asked for while its status runs runs once more after it.
pub struct StatusQueue {
    limit: usize,
    waiting: VecDeque<PathBuf>,
    /// Each running status's id and start.
    running: HashMap<PathBuf, (u64, Instant)>,
    again: HashSet<PathBuf>,
    slow: HashSet<PathBuf>,
    /// Running, but no longer tracked: no `slow` when they finish.
    forgotten: HashSet<PathBuf>,
    runs: u64,
}

impl Default for StatusQueue {
    fn default() -> Self {
        Self::with_limit(std::thread::available_parallelism().map_or(1, |cores| cores.get()).min(MAX_RUNNING))
    }
}

impl StatusQueue {
    pub fn with_limit(limit: usize) -> Self {
        Self {
            limit,
            waiting: VecDeque::new(),
            running: HashMap::new(),
            again: HashSet::new(),
            slow: HashSet::new(),
            forgotten: HashSet::new(),
            runs: 0,
        }
    }

    pub fn request(&mut self, repo: PathBuf) {
        self.forgotten.remove(&repo);
        if self.running.contains_key(&repo) {
            self.again.insert(repo);
        } else if !self.waiting.contains(&repo) {
            self.waiting.push_back(repo);
        }
    }

    /// Start what may start now, lowest `rank` first and, of equals, the
    /// first asked for: each repository with its run's id.
    pub fn start<R: Ord>(&mut self, now: Instant, rank: impl Fn(&Path) -> R) -> Vec<(PathBuf, u64)> {
        let mut started = Vec::new();
        while self.running.len() < self.limit
            && let Some(best) = (0..self.waiting.len()).min_by_key(|&ix| rank(&self.waiting[ix]))
            && let Some(repo) = self.waiting.remove(best)
        {
            self.runs += 1;
            self.running.insert(repo.clone(), (self.runs, now));
            started.push((repo, self.runs));
        }
        started
    }

    /// `repo`'s status finished at `now`. Under [`SLOW_AFTER`] clears
    /// `slow`; longer sets it.
    pub fn finish(&mut self, repo: &Path, now: Instant) {
        let Some((_, started)) = self.running.remove(repo) else { return };
        if self.forgotten.remove(repo) {
            return;
        }
        if now.duration_since(started) < SLOW_AFTER {
            self.slow.remove(repo);
        } else {
            self.slow.insert(repo.to_path_buf());
        }
        if self.again.remove(repo) {
            self.waiting.push_back(repo.to_path_buf());
        }
    }

    /// Run `run` of `repo` reached [`SLOW_AFTER`]: true, and `slow` set,
    /// when it is still running.
    pub fn overdue(&mut self, repo: &Path, run: u64) -> bool {
        let running = self.running.get(repo).is_some_and(|&(id, _)| id == run) && !self.forgotten.contains(repo);
        if running {
            self.slow.insert(repo.to_path_buf());
        }
        running
    }

    /// `repo` is no longer tracked: drop what waits for it. A status
    /// running for it finishes, unseen.
    pub fn forget(&mut self, repo: &Path) {
        if self.running.contains_key(repo) {
            self.forgotten.insert(repo.to_path_buf());
        }
        self.waiting.retain(|r| r != repo);
        self.again.remove(repo);
        self.slow.remove(repo);
    }

    pub fn is_slow(&self, repo: &Path) -> bool {
        self.slow.contains(repo)
    }

    pub fn is_idle(&self) -> bool {
        self.waiting.is_empty() && self.running.is_empty()
    }
}

/// A Git directory's [`POLLED`] files, as last seen.
pub type Stamp = Vec<Option<(SystemTime, u64, u64)>>;

/// Where a repository's status comes in the queue (spec R2.7): its tier,
/// then the most recently active first.
type Rank = (u8, Reverse<Option<SystemTime>>);

#[derive(Default)]
pub struct GitState {
    /// The repositories some place wants, or a search found, each once
    /// (see [`Self::sync`]).
    tracked: HashSet<PathBuf>,
    /// The tracked repositories whose Git directories are watched: those
    /// listed, and those holding a place's root.
    watched: HashSet<PathBuf>,
    repos: HashMap<PathBuf, RepoStatus>,
    queue: StatusQueue,
    /// Repositories with a debounced refresh waiting to run.
    scheduled: HashSet<PathBuf>,
    /// Git directory (usually `<repo>/.git`) to repository root, for every
    /// tracked repository.
    git_dirs: HashMap<PathBuf, PathBuf>,
    /// Each tracked repository's Git directory files at the last poll.
    stamps: HashMap<PathBuf, Stamp>,
    /// The paths of the rows on screen, and the sessions' directories.
    on_screen: Vec<PathBuf>,
    session_dirs: Vec<PathBuf>,
    /// The tracked repositories holding one of those: their statuses start first.
    focus: HashSet<PathBuf>,
    /// The id of each repository's latest status started; ids increase.
    #[cfg(feature = "trial")]
    runs: HashMap<PathBuf, u64>,
    /// Each directory above a repository with a dot: the strongest such
    /// dot below it (spec R3.6). Rebuilt when a repository's dot changes.
    below: HashMap<PathBuf, Dot>,
}

impl GitState {
    pub fn status(&self, path: &Path, is_dir: bool) -> Option<Status> {
        // The innermost repository wins, so nested repositories and
        // submodules show their own status rather than the outer one's.
        let repo = innermost(&self.repos, path)?.1;
        if is_dir { repo.dirs.get(path).copied() } else { repo.files.get(path).copied() }
    }

    /// `repo`'s row values, once its status has been read.
    pub fn summary(&self, repo: &Path) -> Option<&RepoSummary> {
        self.repos.get(repo).map(|status| &status.summary)
    }

    /// The strongest dot of the repositories below `dir`, `dir` itself not
    /// included (spec R3.6).
    pub fn strongest_below(&self, dir: &Path) -> Option<Dot> {
        self.below.get(dir).copied()
    }

    /// The changed repositories of a project's item at `path`, each with
    /// its dots (spec 010 R6): for a folder, each repository at or below
    /// it ([`RepoSummary::dots`]); for an item inside a repository, that
    /// repository with the item's own status and its operation. By path.
    pub fn item_dots(&self, path: &Path, is_dir: bool) -> Vec<(PathBuf, Vec<Dot>)> {
        let mut found: Vec<(PathBuf, Vec<Dot>)> = Vec::new();
        if is_dir {
            let below = self.repos.iter().filter(|(repo, _)| repo.starts_with(path));
            found.extend(below.map(|(repo, status)| (repo.clone(), status.summary.dots())));
        }
        if !self.repos.contains_key(path)
            && let Some((repo, status)) = innermost(&self.repos, path)
        {
            let own = if is_dir { status.dirs.get(path) } else { status.files.get(path) };
            let operation = status.summary.operation.map(|_| Dot::Operation);
            found.push((repo.clone(), own.map(|&own| Dot::File(own)).into_iter().chain(operation).collect()));
        }
        found.retain(|(_, dots)| !dots.is_empty());
        found.sort();
        found
    }

    /// Keep `repo`'s newly read status. Returns whether its changed files
    /// differ from the last read.
    fn set_status(&mut self, repo: PathBuf, status: RepoStatus) -> bool {
        let old = self.repos.get(&repo);
        let dot_changed = old.and_then(|old| old.summary.dot()) != status.summary.dot();
        let files_changed = old.is_none_or(|old| old.files != status.files);
        self.repos.insert(repo, status);
        if dot_changed {
            self.rebuild_below();
        }
        files_changed
    }

    fn rebuild_below(&mut self) {
        let Self { repos, below, .. } = self;
        below.clear();
        for (repo, status) in repos.iter() {
            let Some(dot) = status.summary.dot() else { continue };
            for dir in repo.ancestors().skip(1) {
                match below.get_mut(dir) {
                    // Each directory holds at least what any below it holds,
                    // so the rest of the way up already has this dot.
                    Some(strongest) if *strongest >= dot => break,
                    Some(strongest) => *strongest = dot,
                    None => _ = below.insert(dir.to_path_buf(), dot),
                }
            }
        }
    }

    /// The rows on screen show `paths`.
    pub fn set_on_screen(&mut self, paths: Vec<PathBuf>) {
        if paths != self.on_screen {
            self.on_screen = paths;
            self.refocus();
        }
    }

    /// The sessions' directories are `dirs`.
    pub fn set_session_dirs(&mut self, dirs: Vec<PathBuf>) {
        if dirs != self.session_dirs {
            self.session_dirs = dirs;
            self.refocus();
        }
    }

    fn refocus(&mut self) {
        let paths = self.on_screen.iter().chain(&self.session_dirs);
        self.focus = paths.filter_map(|path| self.repo_containing(path)).map(Path::to_path_buf).collect();
    }

    /// Where `repo`'s status comes in the queue.
    #[cfg(test)]
    fn rank(&self, repo: &Path) -> Rank {
        rank(&self.focus, &self.watched, &self.stamps, repo)
    }

    /// The repositories whose statuses start first, sorted.
    #[cfg(feature = "trial")]
    pub fn first_repos(&self) -> Vec<PathBuf> {
        let mut repos: Vec<PathBuf> = self.focus.iter().cloned().collect();
        repos.sort();
        repos
    }

    /// The id of the latest status started for `repo` (for the trial).
    #[cfg(feature = "trial")]
    pub fn status_run(&self, repo: &Path) -> Option<u64> {
        self.runs.get(repo).copied()
    }

    /// Whether `repo`'s status has run for over [`SLOW_AFTER`] (spec R2.6).
    pub fn is_slow(&self, repo: &Path) -> bool {
        self.queue.is_slow(repo)
    }

    /// The tracked repositories, sorted.
    pub fn tracked(&self) -> Vec<PathBuf> {
        let mut tracked: Vec<PathBuf> = self.tracked.iter().cloned().collect();
        tracked.sort();
        tracked
    }

    /// Whether no status is waiting or running.
    pub fn is_idle(&self) -> bool {
        self.queue.is_idle() && self.scheduled.is_empty()
    }

    /// Track exactly the repositories in `watched` and `found`, however
    /// many places want each, watching the Git directories of `watched`
    /// only: drop the state of the others, and start tracking new ones.
    /// Returns the new ones, whose status the caller reads.
    pub fn sync(&mut self, watched: &BTreeSet<PathBuf>, found: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
        let dropped: Vec<PathBuf> =
            self.tracked.iter().filter(|repo| !watched.contains(*repo) && !found.contains(*repo)).cloned().collect();
        let dots_dropped =
            dropped.iter().any(|repo| self.repos.get(repo).is_some_and(|status| status.summary.dot().is_some()));
        for repo in dropped {
            self.tracked.remove(&repo);
            self.repos.remove(&repo);
            self.queue.forget(&repo);
            self.scheduled.remove(&repo);
            self.stamps.remove(&repo);
            #[cfg(feature = "trial")]
            self.runs.remove(&repo);
            self.git_dirs.retain(|_, r| *r != repo);
        }
        self.watched = watched.iter().cloned().collect();
        let mut added = Vec::new();
        for repo in watched.union(found) {
            if self.tracked.insert(repo.clone()) {
                if let Some(git_dir) = git_dir(repo) {
                    self.git_dirs.insert(git_dir, repo.clone());
                }
                added.push(repo.clone());
            }
        }
        if dots_dropped {
            self.rebuild_below();
        }
        self.refocus();
        added
    }

    /// The changed entries at or below `path`, each under its innermost
    /// tracked repository (spec 007 R1). An untracked directory that holds a
    /// tracked repository is left out: that repository's changes show instead.
    pub fn changes_under(&self, path: &Path) -> Vec<Change> {
        let mut changes = Vec::new();
        for (repo, status) in &self.repos {
            if !repo.starts_with(path) && !path.starts_with(repo) {
                continue;
            }
            for (file, &kind) in &status.files {
                if !file.starts_with(path) || self.repo_containing(file) != Some(repo.as_path()) {
                    continue;
                }
                // Only an untracked directory is both an entry and a directory.
                let is_dir = status.dirs.contains_key(file);
                if is_dir && self.tracked.iter().any(|other| other != repo && other.starts_with(file)) {
                    continue;
                }
                changes.push(Change { path: file.clone(), status: kind, is_dir });
            }
        }
        changes
    }

    /// The Git directories of the watched repositories.
    pub fn git_dirs(&self) -> impl Iterator<Item = &PathBuf> {
        self.git_dirs.iter().filter(|(_, repo)| self.watched.contains(*repo)).map(|(dir, _)| dir)
    }

    /// The innermost tracked repository holding `path`.
    pub fn repo_containing(&self, path: &Path) -> Option<&Path> {
        path.ancestors().find_map(|dir| self.tracked.get(dir)).map(PathBuf::as_path)
    }

    /// The repository whose status a change to `path` may affect: the
    /// owner of a changed `index` or `HEAD`, else the innermost tracked
    /// repository that contains `path`. Other changes inside a Git
    /// directory (objects, locks, logs) are ignored.
    pub fn repo_for_change(&self, path: &Path) -> Option<PathBuf> {
        if let Some((git_dir, repo)) = innermost(&self.git_dirs, path) {
            let name = path.file_name()?;
            let meta = path.parent() == Some(git_dir.as_path()) && (name == "index" || name == "HEAD");
            return meta.then(|| repo.clone());
        }
        self.repo_containing(path).map(Path::to_path_buf)
    }

    /// Every tracked repository with its Git directory, to [`stamp`] off
    /// the UI thread.
    pub fn poll_targets(&self) -> Vec<(PathBuf, PathBuf)> {
        self.git_dirs.iter().map(|(dir, repo)| (repo.clone(), dir.clone())).collect()
    }

    /// Keep fresh stamps; the repositories whose stamps changed get their
    /// statuses, queued together so they start in order.
    pub fn apply_stamps(&mut self, stamps: Vec<(PathBuf, Stamp)>, cx: &mut Context<ProjectsPanel>) {
        let changed = self.take_stamps(stamps);
        self.request_many(changed, cx);
    }

    /// Keep fresh stamps of tracked repositories, returning those whose
    /// stamp changed or is the first: the status read when a repository
    /// was tracked may predate a change the first stamp holds.
    fn take_stamps(&mut self, stamps: Vec<(PathBuf, Stamp)>) -> Vec<PathBuf> {
        let mut changed = Vec::new();
        for (repo, stamp) in stamps {
            if !self.tracked.contains(&repo) {
                continue;
            }
            if self.stamps.insert(repo.clone(), stamp.clone()).is_none_or(|old| old != stamp) {
                changed.push(repo);
            }
        }
        changed
    }

    /// Refresh `repo` after [`REFRESH_DEBOUNCE`]; further requests until
    /// then are absorbed into that one refresh.
    pub fn schedule(&mut self, repo: PathBuf, cx: &mut Context<ProjectsPanel>) {
        if !self.scheduled.insert(repo.clone()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFRESH_DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| {
                // Dropped meanwhile: no place wants the repository now.
                if this.git.scheduled.remove(&repo) {
                    this.git.request(repo, cx);
                }
            });
        })
        .detach();
    }

    /// Read every tracked repository's status (a full sweep's half).
    pub fn request_all(&mut self, cx: &mut Context<ProjectsPanel>) {
        self.request_many(self.tracked(), cx);
    }

    /// Queue `repo`'s status.
    pub fn request(&mut self, repo: PathBuf, cx: &mut Context<ProjectsPanel>) {
        self.request_many(vec![repo], cx);
    }

    /// Queue the statuses of `repos`, all before any starts, so they start
    /// in order.
    pub fn request_many(&mut self, repos: Vec<PathBuf>, cx: &mut Context<ProjectsPanel>) {
        for repo in repos {
            self.queue.request(repo);
        }
        self.pump(cx);
    }

    /// Start what the queue allows: each status in the background, with a
    /// timer that marks it `slow`.
    fn pump(&mut self, cx: &mut Context<ProjectsPanel>) {
        let Self { queue, focus, watched, stamps, .. } = self;
        let started = queue.start(Instant::now(), |repo| rank(focus, watched, stamps, repo));
        for (repo, run) in started {
            #[cfg(feature = "trial")]
            self.runs.insert(repo.clone(), run);
            // A thread of its own: `git` blocks, and a slow status would
            // otherwise hold an executor thread that listings and walks need.
            let (tx, rx) = async_channel::bounded(1);
            let thread = std::thread::Builder::new().name("git-status".into()).spawn({
                let (repo, tx) = (repo.clone(), tx.clone());
                move || {
                    let _ = tx.send_blocking(read_status(&repo));
                }
            });
            if let Err(err) = thread {
                let _ = tx.try_send(Err(anyhow::anyhow!("cannot start a thread: {err}")));
            }
            cx.spawn({
                let repo = repo.clone();
                async move |this, cx| {
                    cx.background_executor().timer(SLOW_AFTER).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.git.queue.overdue(&repo, run) {
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
            cx.spawn(async move |this, cx| {
                let status =
                    rx.recv().await.unwrap_or_else(|_| Err(anyhow::anyhow!("its thread ended without a result")));
                let _ = this.update(cx, |this, cx| {
                    let git = &mut this.git;
                    git.queue.finish(&repo, Instant::now());
                    let files_changed = match status {
                        // Not tracked any more: the result is dropped.
                        Ok(status) if git.tracked.contains(&repo) => git.set_status(repo, status),
                        Ok(_) => false,
                        // Deleted: the sweep's search drops it.
                        Err(_) if !repo.exists() => false,
                        Err(err) => {
                            eprintln!("explorer: git status in {}: {err:#}", repo.display());
                            false
                        }
                    };
                    git.pump(cx);
                    // The changed-only view's rows are the changed files.
                    if files_changed && this.changed_only {
                        this.rebuild_rows(cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

/// Where `repo`'s status comes in the queue (spec R2.7): first those in
/// `focus`, then the `watched`, then the rest; within each, the latest
/// change to `HEAD`, `index` or `logs/HEAD` first.
fn rank(focus: &HashSet<PathBuf>, watched: &HashSet<PathBuf>, stamps: &HashMap<PathBuf, Stamp>, repo: &Path) -> Rank {
    let tier = if focus.contains(repo) {
        0
    } else if watched.contains(repo) {
        1
    } else {
        2
    };
    let active = stamps.get(repo).and_then(|stamp| {
        ACTIVITY
            .iter()
            .filter_map(|name| POLLED.iter().position(|polled| polled == name))
            .filter_map(|slot| stamp.get(slot)?.map(|(time, ..)| time))
            .max()
    });
    (tier, Reverse(active))
}

/// The entry of `roots` whose key is `path` or its nearest ancestor: a
/// lookup per ancestor, however many roots there are.
fn innermost<'a, V>(roots: &'a HashMap<PathBuf, V>, path: &Path) -> Option<(&'a PathBuf, &'a V)> {
    path.ancestors().find_map(|dir| roots.get_key_value(dir))
}

/// The repository holding `path` (a file or directory): the nearest of it
/// and its ancestors with a valid Git directory.
pub fn repo_root(path: &Path) -> Option<PathBuf> {
    path.ancestors().find(|dir| git_dir(dir).is_some()).map(Path::to_path_buf)
}

/// `<repo>/.git` when it is a directory with a `HEAD`; for a linked
/// worktree or a submodule, where `.git` is a file holding `gitdir: <path>`,
/// that path.
fn git_dir(repo: &Path) -> Option<PathBuf> {
    let dot_git = repo.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git).filter(|dir| dir.join("HEAD").is_file());
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let target = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    Some(repo.join(target)).filter(|dir| dir.is_dir())
}

/// `repo`'s Git directory's [`POLLED`] files, when it has a Git directory.
pub fn repo_stamp(repo: &Path) -> Option<Stamp> {
    git_dir(repo).map(|git_dir| stamp(&git_dir))
}

/// The modification time, length and inode of each of `git_dir`'s
/// [`POLLED`] files (`None` for one that is missing). Git replaces most of
/// them by renaming a lock file, so the inode changes even when the clock
/// is too coarse to.
pub fn stamp(git_dir: &Path) -> Stamp {
    let common = std::fs::read_to_string(git_dir.join("commondir")).ok().map(|rel| git_dir.join(rel.trim()));
    let shared = common.iter().flat_map(|common| POLLED_COMMON.iter().map(move |name| common.join(name)));
    POLLED
        .iter()
        .map(|name| git_dir.join(name))
        .chain(shared)
        .map(|path| {
            let meta = std::fs::metadata(path).ok()?;
            Some((meta.modified().ok()?, meta.len(), inode(&meta)))
        })
        .collect()
}

#[cfg(unix)]
fn inode(meta: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::ino(meta)
}

#[cfg(not(unix))]
fn inode(_: &std::fs::Metadata) -> u64 {
    0
}

/// Run Git in `repo`, returning its stdout.
fn run_git(repo: &Path, args: &[&str]) -> anyhow::Result<Vec<u8>> {
    let out = Command::new("git").arg("-C").arg(repo).arg("--no-optional-locks").args(args).output()?;
    if !out.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out.stdout)
}

fn read_status(repo: &Path) -> anyhow::Result<RepoStatus> {
    let out = run_git(repo, &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal"])?;
    let mut status = parse_status(repo, &out);
    let summary = &mut status.summary;
    // An upstream can be a local branch: with no remote, nothing is ahead.
    let has_remote = || run_git(repo, &["remote"]).is_ok_and(|out| !out.is_empty());
    if summary.ahead.is_some() && !has_remote() {
        summary.ahead = None;
    } else if summary.upstream.is_none() && has_remote() {
        // Fails on a branch with no commits yet, which has nothing ahead.
        let local = run_git(repo, &["rev-list", "--count", "HEAD", "--not", "--remotes"]).ok();
        let commits = local.and_then(|out| String::from_utf8_lossy(&out).trim().parse().ok()).unwrap_or(0);
        summary.ahead = (commits > 0).then_some(Ahead { commits, local: true });
    }
    if summary.operation.is_none() {
        summary.operation = git_dir(repo).and_then(|dir| operation(&dir));
    }
    Ok(status)
}

/// The operation in progress, from the state files in a Git directory. A
/// rebase stops in a cherry-pick, so it is checked first.
fn operation(git_dir: &Path) -> Option<Operation> {
    [
        ("rebase-merge", Operation::Rebasing),
        ("rebase-apply", Operation::Rebasing),
        ("MERGE_HEAD", Operation::Merging),
        ("CHERRY_PICK_HEAD", Operation::CherryPicking),
        ("REVERT_HEAD", Operation::Reverting),
        ("BISECT_LOG", Operation::Bisecting),
    ]
    .into_iter()
    .find(|(name, _)| git_dir.join(name).exists())
    .map(|(_, operation)| operation)
}

/// Parse `git status --porcelain=v2 --branch -z`. Counts cover every entry;
/// only the first [`MAX_ENTRIES`] are kept per file.
fn parse_status(repo: &Path, stdout: &[u8]) -> RepoStatus {
    let mut status = RepoStatus::default();
    let summary = &mut status.summary;
    let (mut oid, mut head) = ("", "");
    let mut fields = stdout.split(|&b| b == 0).filter(|f| !f.is_empty());
    while let Some(field) = fields.next() {
        // The path is the last of a fixed number of space-separated parts.
        let entry = |parts: usize| {
            let mut split = field.splitn(parts, |&b| b == b' ');
            let xy = split.nth(1).filter(|xy| xy.len() == 2)?;
            Some((xy[0], xy[1], split.last()?))
        };
        let (kind, rel) = match field[0] {
            b'#' => {
                let text = std::str::from_utf8(&field[1..]).unwrap_or_default().trim();
                let (key, value) = text.split_once(' ').unwrap_or((text, ""));
                match key {
                    "branch.oid" => oid = value,
                    "branch.head" => head = value,
                    "branch.upstream" => summary.upstream = Some(value.to_owned()),
                    "branch.ab" => {
                        let ahead = value.split(' ').next().and_then(|a| a.strip_prefix('+')?.parse().ok());
                        summary.ahead = ahead.filter(|&n| n > 0).map(|commits| Ahead { commits, local: false });
                    }
                    _ => {}
                }
                continue;
            }
            b'?' if field.len() > 2 => {
                summary.untracked += 1;
                (Status::Untracked, &field[2..])
            }
            b'u' => {
                let Some((_, _, rel)) = entry(11) else { continue };
                summary.unstaged += 1;
                summary.operation = Some(Operation::Conflict);
                (Status::Conflict, rel)
            }
            kind @ (b'1' | b'2') => {
                let Some((x, y, rel)) = entry(if kind == b'1' { 9 } else { 10 }) else { continue };
                if kind == b'2' {
                    fields.next(); // The rename source.
                }
                summary.staged += usize::from(x != b'.');
                summary.unstaged += usize::from(y != b'.');
                (Status::parse(x, y), rel)
            }
            _ => continue,
        };
        summary.strongest = summary.strongest.max(Some(kind));
        if status.files.len() >= MAX_ENTRIES {
            continue;
        }
        let is_dir = rel.ends_with(b"/");
        let path = repo.join(path_from_bytes(rel.strip_suffix(b"/").unwrap_or(rel)));
        // Untracked directories ("dir/") colour as a directory and as their files.
        if is_dir {
            let entry = status.dirs.entry(path.clone()).or_insert(kind);
            *entry = (*entry).max(kind);
        }
        let mut dir = path.parent();
        while let Some(d) = dir.filter(|d| d.starts_with(repo)) {
            let entry = status.dirs.entry(d.to_path_buf()).or_insert(kind);
            *entry = (*entry).max(kind);
            dir = d.parent();
        }
        status.files.insert(path, kind);
    }
    status.summary.branch = match head {
        "(detached)" => format!("detached @{}", oid.get(..7).unwrap_or(oid)),
        _ => head.to_owned(),
    };
    status
}

#[cfg(test)]
mod tests {
    // Not `super::*`: with test-support, gpui_kit's glob exports a `test`
    // macro that shadows the built-in `#[test]`.
    use std::{collections::BTreeSet, path::PathBuf};

    use std::time::{Duration, Instant};

    use super::{
        Ahead, Change, Count, Dot, GitState, Operation, POLLED, Path, RepoStatus, RepoSummary, Status, StatusQueue,
        parse_status, read_status, repo_root, stamp,
    };

    #[test]
    fn parses_porcelain_z() {
        let out = b"# branch.oid 0123456789abcdef\0# branch.head main\0\
            1 .M N... 100644 100644 100644 aaa aaa README.md\0? NOTES.md\0\
            2 R. N... 100644 100644 100644 bbb bbb R100 src/new.rs\0src/old.rs\0? tmp/\0";
        let s = parse_status(Path::new("/r"), out);
        assert_eq!(s.files[Path::new("/r/README.md")], Status::Modified);
        assert_eq!(s.files[Path::new("/r/NOTES.md")], Status::Untracked);
        assert_eq!(s.files[Path::new("/r/src/new.rs")], Status::Renamed);
        assert!(!s.files.contains_key(Path::new("/r/src/old.rs")));
        assert_eq!(s.dirs[Path::new("/r/src")], Status::Renamed);
        assert_eq!(s.dirs[Path::new("/r/tmp")], Status::Untracked);
    }

    #[test]
    fn innermost_repository_wins() {
        let repo = |status| {
            let mut repo = RepoStatus::default();
            repo.files.insert(PathBuf::from("/r/inner/a.txt"), status);
            repo
        };
        // Insert in both orders: the answer must not depend on map order.
        for outer_first in [true, false] {
            let mut git = GitState::default();
            let entries = [("/r", Status::Untracked), ("/r/inner", Status::Modified)];
            for (root, status) in if outer_first { entries } else { [entries[1], entries[0]] } {
                git.repos.insert(root.into(), repo(status));
            }
            assert_eq!(git.status(Path::new("/r/inner/a.txt"), false), Some(Status::Modified));
        }
    }

    #[test]
    fn changes_inside_git_dir_only_count_for_index_and_head() {
        let mut git = GitState::default();
        git.tracked.insert("/r".into());
        git.git_dirs.insert("/r/.git".into(), "/r".into());
        let repo = Some(PathBuf::from("/r"));
        assert_eq!(git.repo_for_change(Path::new("/r/src/a.rs")), repo);
        assert_eq!(git.repo_for_change(Path::new("/r/.git/index")), repo);
        assert_eq!(git.repo_for_change(Path::new("/r/.git/HEAD")), repo);
        assert_eq!(git.repo_for_change(Path::new("/r/.git/index.lock")), None);
        assert_eq!(git.repo_for_change(Path::new("/r/.git/objects/ab")), None);
        assert_eq!(git.repo_for_change(Path::new("/elsewhere/a.rs")), None);
    }

    #[test]
    fn a_rows_counts_follow_the_table_order_and_read_as_words() {
        let shown = |s: &RepoSummary| s.counts().into_iter().map(|(_, text)| text).collect::<Vec<_>>();
        let s = RepoSummary {
            upstream: Some("origin/main".into()),
            ahead: Some(Ahead { commits: 2, local: false }),
            staged: 1,
            unstaged: 3,
            untracked: 1,
            ..RepoSummary::default()
        };
        assert_eq!(shown(&s), ["↑2", "+1", "~3", "?1"]);
        assert_eq!(
            s.counts().iter().map(|(count, _)| *count).collect::<Vec<_>>(),
            [Count::Ahead, Count::Staged, Count::Unstaged, Count::Untracked]
        );
        assert_eq!(s.counts_words(), "1 staged, 3 unstaged, 1 untracked, 2 ahead of origin/main");
        let local =
            RepoSummary { ahead: Some(Ahead { commits: 1, local: true }), unstaged: 2, ..RepoSummary::default() };
        assert_eq!(shown(&local), ["↑1 local", "~2"]);
        assert_eq!(local.counts_words(), "2 unstaged, 1 on no remote");
        let found = RepoSummary::default().counts();
        assert!(found.is_empty(), "{found:?}");
        assert_eq!(RepoSummary::default().counts_words(), "");
    }

    #[test]
    fn a_repository_in_an_operation_gives_the_operation_dot_too() {
        let merging = RepoSummary { operation: Some(Operation::Merging), ..RepoSummary::default() };
        assert_eq!(merging.dots(), [Dot::Operation]);
        let modified = RepoSummary { strongest: Some(Status::Modified), ..merging.clone() };
        assert_eq!(modified.dot(), Some(Dot::File(Status::Modified)));
        assert_eq!(modified.dots(), [Dot::File(Status::Modified), Dot::Operation]);
        let ahead = RepoSummary { ahead: Some(Ahead { commits: 1, local: false }), ..RepoSummary::default() };
        assert_eq!(ahead.dots(), [Dot::Ahead]);
        let found = RepoSummary::default().dots();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn an_item_gives_the_dots_of_its_repositories() {
        let mut git = GitState::default();
        let none = BTreeSet::new();
        let repos = ["/p/a", "/p/b/x", "/p/b/y", "/p/c"];
        git.sync(&none, &repos.map(PathBuf::from).into_iter().collect());
        let modified = RepoSummary { strongest: Some(Status::Modified), ..RepoSummary::default() };
        let rebasing = RepoSummary {
            strongest: Some(Status::Added),
            operation: Some(Operation::Rebasing),
            ..RepoSummary::default()
        };
        let mut a = RepoStatus { summary: modified.clone(), ..RepoStatus::default() };
        a.files.insert("/p/a/src/main.rs".into(), Status::Modified);
        a.dirs.insert("/p/a/src".into(), Status::Modified);
        git.set_status("/p/a".into(), a);
        git.set_status("/p/b/x".into(), RepoStatus { summary: rebasing, ..RepoStatus::default() });
        git.set_status("/p/b/y".into(), RepoStatus::default());
        git.set_status("/p/c".into(), RepoStatus { summary: modified, ..RepoStatus::default() });
        let dots = |path: &str, is_dir| git.item_dots(Path::new(path), is_dir);
        // A repository's own folder, and a folder holding repositories: each
        // changed one, a clean one left out.
        assert_eq!(dots("/p/a", true), [(PathBuf::from("/p/a"), vec![Dot::File(Status::Modified)])]);
        assert_eq!(dots("/p/b", true), [(PathBuf::from("/p/b/x"), vec![Dot::File(Status::Added), Dot::Operation])]);
        let found = dots("/p/b/y", true);
        assert!(found.is_empty(), "{found:?}");
        // A folder or a file inside a repository: its own status.
        assert_eq!(dots("/p/a/src", true), [(PathBuf::from("/p/a"), vec![Dot::File(Status::Modified)])]);
        assert_eq!(dots("/p/a/src/main.rs", false), [(PathBuf::from("/p/a"), vec![Dot::File(Status::Modified)])]);
        let found = dots("/p/a/docs", true);
        assert!(found.is_empty(), "{found:?}");
        let found = dots("/p/c/README.md", false);
        assert!(found.is_empty(), "{found:?}");
        // Inside a repository in an operation, the operation counts.
        assert_eq!(dots("/p/b/x/src", true), [(PathBuf::from("/p/b/x"), vec![Dot::Operation])]);
        // Nothing read there.
        let found = dots("/q", true);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_directory_shows_the_strongest_repository_below_it() {
        assert!(Dot::Ahead < Dot::File(Status::Untracked));
        assert!(Dot::File(Status::Untracked) < Dot::File(Status::Modified));
        assert!(Dot::File(Status::Conflict) < Dot::Operation);
        let ahead = RepoSummary { ahead: Some(Ahead { commits: 1, local: false }), ..RepoSummary::default() };
        let untracked = RepoSummary { untracked: 1, strongest: Some(Status::Untracked), ..RepoSummary::default() };
        let merging = RepoSummary { operation: Some(Operation::Merging), ..RepoSummary::default() };
        let repos = ["/p/a/x", "/p/a/y/z", "/p/b", "/p/ab"];
        let mut git = GitState::default();
        let none = BTreeSet::new();
        git.sync(&none, &repos.map(PathBuf::from).into_iter().collect());
        let status = |summary: &RepoSummary| RepoStatus { summary: summary.clone(), ..RepoStatus::default() };
        git.set_status("/p/a/x".into(), status(&ahead));
        git.set_status("/p/a/y/z".into(), status(&untracked));
        git.set_status("/p/b".into(), status(&RepoSummary::default()));
        git.set_status("/p/ab".into(), status(&merging));
        assert_eq!(git.strongest_below(Path::new("/p/a")), Some(Dot::File(Status::Untracked)));
        assert_eq!(git.strongest_below(Path::new("/p/a/y")), Some(Dot::File(Status::Untracked)));
        assert_eq!(git.strongest_below(Path::new("/p")), Some(Dot::Operation));
        // A clean repository shows nothing, and a repository is not below itself.
        assert_eq!(git.strongest_below(Path::new("/p/b")), None);
        assert_eq!(git.strongest_below(Path::new("/p/a/x")), None);
        // The untracked file goes: the ahead repository is the strongest left.
        git.set_status("/p/a/y/z".into(), status(&RepoSummary::default()));
        assert_eq!(git.strongest_below(Path::new("/p/a")), Some(Dot::Ahead));
        assert_eq!(git.strongest_below(Path::new("/p/a/y")), None);
        // Untracked, a repository's dot goes from the directories above it.
        git.sync(&none, &["/p/a/x", "/p/b"].map(PathBuf::from).into_iter().collect());
        assert_eq!(git.strongest_below(Path::new("/p")), Some(Dot::Ahead));
    }

    #[cfg(unix)]
    #[test]
    fn keeps_non_utf8_paths() {
        use std::os::unix::ffi::OsStrExt as _;
        let s = parse_status(Path::new("/r"), b"? caf\xe9.txt\0");
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
        assert_eq!(s.files[&Path::new("/r").join(name)], Status::Untracked);
    }

    /// A scratch directory holding a repository `repo` (with a `HEAD`), a
    /// linked worktree `wt` (a `gitdir:` file) and `fake` (a `.git` without
    /// a `HEAD`).
    fn repos(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("scryne-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let git = root.join("repo/.git");
        std::fs::create_dir_all(git.join("worktrees/wt")).unwrap();
        std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::create_dir_all(root.join("repo/app/src")).unwrap();
        std::fs::write(root.join("repo/app/Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(root.join("wt")).unwrap();
        std::fs::write(root.join("wt/.git"), "gitdir: ../repo/.git/worktrees/wt\n").unwrap();
        std::fs::create_dir_all(root.join("fake/.git")).unwrap();
        std::fs::create_dir_all(root.join("fake/x")).unwrap();
        root
    }

    #[test]
    fn an_item_inside_a_repository_finds_it() {
        let root = repos("root");
        let repo = root.join("repo");
        assert_eq!(repo_root(&repo.join("app/src")), Some(repo.clone()));
        assert_eq!(repo_root(&repo.join("app/Cargo.toml")), Some(repo.clone()));
        assert_eq!(repo_root(&repo), Some(repo.clone()));
        assert_eq!(repo_root(&root.join("wt")), Some(root.join("wt")));
        // A `.git` with no `HEAD` is not a repository.
        assert_eq!(repo_root(&root.join("fake/x")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_repository_stays_tracked_while_any_place_wants_it() {
        let root = repos("sync");
        let (repo, wt) = (root.join("repo"), root.join("wt"));
        let mut git = GitState::default();
        let none = BTreeSet::new();
        // Two places want the repository: it is tracked, and watched, once.
        let both = BTreeSet::from([repo.clone(), wt.clone()]);
        assert_eq!(git.sync(&both, &both), [repo.clone(), wt.clone()]);
        assert_eq!(git.git_dirs().count(), 2);
        let found = git.sync(&both, &none);
        assert!(found.is_empty(), "{found:?}");
        // One place goes: the other repository keeps its Git directory.
        let found = git.sync(&BTreeSet::from([repo.clone()]), &none);
        assert!(found.is_empty(), "{found:?}");
        assert_eq!(git.git_dirs().cloned().collect::<Vec<_>>(), [repo.join(".git")]);
        assert_eq!(git.repo_for_change(&repo.join("app/src/main.rs")), Some(repo.clone()));
        assert_eq!(git.repo_containing(&repo.join("app")), Some(repo.as_path()));
        git.sync(&none, &none);
        assert_eq!(git.git_dirs().count(), 0);
        assert_eq!(git.repo_for_change(&repo.join("app/src/main.rs")), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_repository_found_only_by_the_search_is_tracked_but_not_watched() {
        let root = repos("found");
        let (repo, wt) = (root.join("repo"), root.join("wt"));
        let mut git = GitState::default();
        let watched = BTreeSet::from([repo.clone()]);
        let found = BTreeSet::from([repo.clone(), wt.clone()]);
        assert_eq!(git.sync(&watched, &found), [repo.clone(), wt.clone()]);
        assert_eq!(git.git_dirs().cloned().collect::<Vec<_>>(), [repo.join(".git")]);
        // Both are polled, the watched one too: its watch sees only `index` and `HEAD`.
        let mut polled: Vec<PathBuf> = git.poll_targets().into_iter().map(|(repo, _)| repo).collect();
        polled.sort();
        assert_eq!(polled, [repo.clone(), wt.clone()]);
        // Listed, the found repository is watched as well.
        let missing = git.sync(&found, &BTreeSet::new());
        assert!(missing.is_empty(), "{missing:?}");
        assert_eq!(git.git_dirs().count(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn started(queue: &mut StatusQueue, now: Instant) -> Vec<PathBuf> {
        queue.start(now, |_| ()).into_iter().map(|(repo, _)| repo).collect()
    }

    #[test]
    fn the_queue_runs_a_few_at_once_and_one_per_repository() {
        let mut q = StatusQueue::with_limit(2);
        let now = Instant::now();
        for repo in ["/a", "/b", "/c", "/a"] {
            q.request(repo.into());
        }
        assert_eq!(started(&mut q, now), [Path::new("/a"), Path::new("/b")]);
        let found = started(&mut q, now);
        assert!(found.is_empty(), "{found:?}");
        // Asked for while it runs, twice: it runs once more, after.
        q.request("/a".into());
        q.request("/a".into());
        q.finish(Path::new("/a"), now);
        assert_eq!(started(&mut q, now), [Path::new("/c")]);
        q.finish(Path::new("/b"), now);
        assert_eq!(started(&mut q, now), [Path::new("/a")]);
        q.finish(Path::new("/c"), now);
        q.finish(Path::new("/a"), now);
        let found = started(&mut q, now);
        assert!(found.is_empty(), "{found:?}");
        assert!(q.is_idle());
        assert!(StatusQueue::default().limit <= 8);
    }

    #[test]
    fn changed_and_first_stamps_are_returned_together() {
        let mut git = GitState::default();
        for repo in ["/r/a", "/r/b", "/r/c"] {
            git.tracked.insert(repo.into());
        }
        let stamp = |n: u64| vec![Some((std::time::UNIX_EPOCH + Duration::from_secs(n), 0, 0)); POLLED.len()];
        let all =
            |n: u64| ["/r/a", "/r/b", "/r/c", "/r/untracked"].map(|repo| (PathBuf::from(repo), stamp(n))).to_vec();
        // A first stamp may follow a change the first status missed.
        assert_eq!(git.take_stamps(all(1)), [PathBuf::from("/r/a"), PathBuf::from("/r/b"), PathBuf::from("/r/c")]);
        let found = git.take_stamps(all(1));
        assert!(found.is_empty(), "{found:?}");
        let mut changed = all(1);
        changed[0].1 = stamp(2);
        changed[2].1 = stamp(2);
        changed[3].1 = stamp(2);
        assert_eq!(git.take_stamps(changed), [PathBuf::from("/r/a"), PathBuf::from("/r/c")]);
        assert!(!git.stamps.contains_key(Path::new("/r/untracked")));
    }

    #[test]
    fn the_queue_starts_the_best_ranked_first() {
        let mut q = StatusQueue::with_limit(2);
        let now = Instant::now();
        for repo in ["/a", "/b", "/c", "/d"] {
            q.request(repo.into());
        }
        let rank = |repo: &Path| match repo.to_str() {
            Some("/c") => 0,
            Some("/d") => 1,
            _ => 2,
        };
        let started = |q: &mut StatusQueue| q.start(now, rank).into_iter().map(|(repo, _)| repo).collect::<Vec<_>>();
        assert_eq!(started(&mut q), [Path::new("/c"), Path::new("/d")]);
        q.finish(Path::new("/c"), now);
        // Of equals, the first asked for.
        assert_eq!(started(&mut q), [Path::new("/a")]);
    }

    #[test]
    fn statuses_start_on_screen_then_listed_then_most_recently_active() {
        let at = |slot: usize, secs: u64| {
            let mut stamp = vec![None; POLLED.len()];
            stamp[slot] = Some((std::time::UNIX_EPOCH + Duration::from_secs(secs), 0, 0));
            stamp
        };
        let slot = |name: &str| POLLED.iter().position(|polled| *polled == name).unwrap();
        let mut git = GitState::default();
        for repo in ["/r/a", "/r/b", "/r/c", "/r/d", "/r/e", "/r/f"] {
            git.tracked.insert(repo.into());
        }
        git.watched.insert("/r/b".into());
        git.stamps.insert("/r/d".into(), at(slot("logs/HEAD"), 300));
        git.stamps.insert("/r/e".into(), at(slot("index"), 200));
        git.stamps.insert("/r/f".into(), at(slot("HEAD"), 100));
        git.stamps.insert("/r/a".into(), at(slot("HEAD"), 50));
        // A row inside c is on screen; a session started in f.
        git.set_on_screen(vec!["/r/c/src/main.rs".into(), "/r".into()]);
        git.set_session_dirs(vec!["/r/f/sub".into()]);
        let mut repos = git.tracked();
        repos.sort_by_key(|repo| git.rank(repo));
        assert_eq!(repos, ["/r/f", "/r/c", "/r/b", "/r/d", "/r/e", "/r/a"].map(PathBuf::from));
        // A change of a file the order does not read leaves it.
        git.stamps.insert("/r/e".into(), at(slot("FETCH_HEAD"), 900));
        repos.sort_by_key(|repo| git.rank(repo));
        assert_eq!(repos, ["/r/f", "/r/c", "/r/b", "/r/d", "/r/a", "/r/e"].map(PathBuf::from));
    }

    #[test]
    fn a_status_finishing_after_forget_leaves_no_slow() {
        let mut q = StatusQueue::with_limit(8);
        let t0 = Instant::now();
        let a = Path::new("/a");
        q.request(a.into());
        let [(_, run)] = q.start(t0, |_| ())[..] else { panic!("one start") };
        q.forget(a);
        assert!(!q.overdue(a, run));
        q.finish(a, t0 + Duration::from_secs(12));
        assert!(!q.is_slow(a));
        // Tracked again while it ran: the late run still counts.
        q.request(a.into());
        let [(_, run)] = q.start(t0, |_| ())[..] else { panic!("one start") };
        q.forget(a);
        q.request(a.into());
        assert!(q.overdue(a, run));
        q.finish(a, t0 + Duration::from_secs(12));
        assert!(q.is_slow(a));
    }

    #[test]
    fn slow_shows_from_ten_seconds_until_a_status_finishes_in_under_ten() {
        let mut q = StatusQueue::with_limit(8);
        let t0 = Instant::now();
        let a = Path::new("/a");
        q.request(a.into());
        let [(_, first)] = q.start(t0, |_| ())[..] else { panic!("one start") };
        assert!(!q.is_slow(a));
        assert!(q.overdue(a, first));
        assert!(q.is_slow(a));
        // A slow status finishing leaves `slow`, as does one that took 10 s.
        q.finish(a, t0 + Duration::from_secs(12));
        assert!(q.is_slow(a));
        q.request(a.into());
        let [(_, second)] = q.start(t0 + Duration::from_secs(12), |_| ())[..] else { panic!("one start") };
        // The first run's timer is stale.
        assert!(!q.overdue(a, first));
        q.finish(a, t0 + Duration::from_secs(22));
        assert!(q.is_slow(a));
        // Only a status under 10 s clears it.
        q.request(a.into());
        q.start(t0 + Duration::from_secs(22), |_| ());
        q.finish(a, t0 + Duration::from_secs(25));
        assert!(!q.is_slow(a));
        assert!(!q.overdue(a, second));
    }

    /// Run `args` in `repo` and assert the poll sees it.
    fn polled(repo: &Path, last: &mut Vec<Option<(std::time::SystemTime, u64, u64)>>, args: &[&str]) {
        git(repo, args);
        let now = stamp(&repo.join(".git"));
        assert_ne!(&now, last, "git {} changed no polled file", args.join(" "));
        *last = now;
    }

    #[test]
    fn each_command_that_changes_a_status_changes_a_polled_file() {
        let s = Scratch::new("polled");
        let origin = s.repo("origin");
        git(&s.0, &["clone", "--quiet", origin.to_str().unwrap(), "clone"]);
        let clone = s.0.join("clone");
        let mut last = stamp(&clone.join(".git"));
        write(&clone, "a.txt", "staged\n");
        polled(&clone, &mut last, &["add", "a.txt"]);
        polled(&clone, &mut last, &["commit", "--quiet", "--no-verify", "-m", "local"]);
        polled(&clone, &mut last, &["checkout", "--quiet", "-b", "side"]);
        write(&clone, "a.txt", "stashed\n");
        polled(&clone, &mut last, &["stash", "--quiet"]);
        write(&origin, "b.txt", "upstream\n");
        commit(&origin, "upstream");
        polled(&clone, &mut last, &["fetch", "--quiet"]);
        polled(&clone, &mut last, &["merge", "--quiet", "--no-edit", "origin/main"]);
        polled(&clone, &mut last, &["rebase", "--quiet", "origin/main"]);
        polled(&clone, &mut last, &["branch", "--unset-upstream", "main"]);
    }

    #[test]
    fn changes_show_under_their_innermost_repository() {
        let s = Scratch::new("changes");
        let outer = s.repo("outer");
        write(&outer, "b.txt", "two\n");
        write(&outer, "c.txt", "three\n");
        commit(&outer, "b and c");
        write(&outer, "a.txt", "changed\n");
        git(&outer, &["rm", "--quiet", "b.txt"]);
        git(&outer, &["mv", "c.txt", "d.txt"]);
        // An untracked repository inside: Git reports `deep/` to the outer one.
        let deep = s.repo("outer/work/deep");
        write(&deep, "x.txt", "new\n");
        write(&outer, "loose/y.txt", "new\n");
        let mut state = GitState::default();
        let repos: BTreeSet<PathBuf> = [outer.clone(), deep.clone()].into();
        state.sync(&repos, &BTreeSet::new());
        for repo in [&outer, &deep] {
            state.set_status(repo.clone(), read_status(repo).unwrap());
        }
        let mut changes = state.changes_under(&s.0);
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        let change = |path: &Path, status, is_dir| Change { path: path.to_path_buf(), status, is_dir };
        assert_eq!(
            changes,
            [
                change(&outer.join("a.txt"), Status::Modified, false),
                change(&outer.join("b.txt"), Status::Deleted, false),
                change(&outer.join("d.txt"), Status::Renamed, false),
                change(&outer.join("loose"), Status::Untracked, true),
                change(&deep.join("x.txt"), Status::Untracked, false),
            ]
        );
        // Below a folder inside a repository, only that folder's changes.
        let inner: Vec<PathBuf> = state.changes_under(&outer.join("work")).into_iter().map(|c| c.path).collect();
        assert_eq!(inner, [deep.join("x.txt")]);
    }

    /// A scratch directory for real repositories, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("scryne-status-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Scratch(root)
        }

        /// A repository `name` on `main` with `a.txt` committed.
        fn repo(&self, name: &str) -> PathBuf {
            let repo = self.0.join(name);
            std::fs::create_dir_all(&repo).unwrap();
            git(&repo, &["init", "--quiet", "--initial-branch=main"]);
            write(&repo, "a.txt", "one\n");
            commit(&repo, "first");
            repo
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Run Git in `dir`, returning stdout; `Err` holds stderr.
    fn try_git(dir: &Path, args: &[&str]) -> Result<String, String> {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=Scryne Test", "-c", "user.email=test@example.invalid"])
            .args(["-c", "commit.gpgsign=false", "-c", "protocol.file.allow=always", "-c", "core.editor=true"])
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TEMPLATE_DIR", "")
            .output()
            .unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        if out.status.success() { Ok(text(&out.stdout)) } else { Err(text(&out.stderr)) }
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        try_git(dir, args).unwrap_or_else(|err| panic!("git {}: {err}", args.join(" ")))
    }

    fn write(repo: &Path, rel: &str, text: &str) {
        let path = repo.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn commit(repo: &Path, message: &str) {
        git(repo, &["add", "--all"]);
        git(repo, &["commit", "--quiet", "--no-verify", "--allow-empty", "-m", message]);
    }

    fn read_summary(repo: &Path) -> RepoSummary {
        read_status(repo).unwrap().summary
    }

    /// `main` and `other` both change `a.txt`, so merging one into the other conflicts.
    fn diverged(repo: &Path) {
        git(repo, &["checkout", "--quiet", "-b", "other"]);
        write(repo, "a.txt", "other\n");
        commit(repo, "other");
        git(repo, &["checkout", "--quiet", "main"]);
        write(repo, "a.txt", "main\n");
        commit(repo, "main");
    }

    #[test]
    fn staged_and_unstaged_changes_to_one_file_count_in_both() {
        let s = Scratch::new("both");
        let repo = s.repo("r");
        write(&repo, "a.txt", "two\n");
        git(&repo, &["add", "a.txt"]);
        write(&repo, "a.txt", "three\n");
        let status = read_status(&repo).unwrap();
        assert_eq!(status.files[&repo.join("a.txt")], Status::Modified);
        let summary = status.summary;
        assert_eq!((summary.staged, summary.unstaged, summary.untracked), (1, 1, 0));
        assert_eq!(summary.branch, "main");
        assert_eq!(summary.dot(), Some(Dot::File(Status::Modified)));
    }

    #[test]
    fn an_untracked_directory_counts_as_one() {
        let s = Scratch::new("untracked");
        let repo = s.repo("r");
        for rel in ["new/x.txt", "new/y.txt", "new/deep/z.txt", "b.txt"] {
            write(&repo, rel, "x\n");
        }
        let summary = read_summary(&repo);
        assert_eq!((summary.staged, summary.unstaged, summary.untracked), (0, 0, 2));
        assert_eq!(summary.dot(), Some(Dot::File(Status::Untracked)));
    }

    #[test]
    fn a_dirty_submodule_counts_as_unstaged() {
        let s = Scratch::new("submodule");
        let inner = s.repo("inner");
        let repo = s.repo("r");
        git(&repo, &["submodule", "--quiet", "add", inner.to_str().unwrap(), "sub"]);
        commit(&repo, "add sub");
        assert_eq!(read_summary(&repo).unstaged, 0);
        write(&repo, "sub/a.txt", "changed\n");
        let summary = read_summary(&repo);
        assert_eq!((summary.staged, summary.unstaged, summary.untracked), (0, 1, 0));
    }

    #[test]
    fn ignored_files_never_count() {
        let s = Scratch::new("ignored");
        let repo = s.repo("r");
        write(&repo, ".gitignore", "*.log\nbuild/\n");
        commit(&repo, "ignore");
        write(&repo, "x.log", "x\n");
        write(&repo, "build/out.bin", "x\n");
        let status = read_status(&repo).unwrap();
        assert!(status.files.is_empty());
        assert_eq!(status.summary.untracked, 0);
        assert_eq!(status.summary.dot(), None);
    }

    #[test]
    fn a_detached_head_shows_seven_characters_of_the_commit() {
        let s = Scratch::new("detached");
        let repo = s.repo("r");
        git(&repo, &["checkout", "--quiet", "--detach"]);
        let commit = git(&repo, &["rev-parse", "HEAD"]);
        assert_eq!(read_summary(&repo).branch, format!("detached @{}", &commit[..7]));
    }

    #[test]
    fn a_new_repository_shows_its_branch() {
        let s = Scratch::new("unborn");
        let repo = s.0.join("r");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "--quiet", "--initial-branch=trunk"]);
        let summary = read_summary(&repo);
        assert_eq!(summary.branch, "trunk");
        assert_eq!(summary.ahead, None);
    }

    #[test]
    fn commits_ahead_of_the_upstream() {
        let s = Scratch::new("ahead");
        let origin = s.repo("origin");
        git(&s.0, &["clone", "--quiet", "--bare", origin.to_str().unwrap(), "bare.git"]);
        git(&s.0, &["clone", "--quiet", "bare.git", "clone"]);
        let clone = s.0.join("clone");
        assert_eq!(read_summary(&clone).ahead, None);
        commit(&clone, "ahead");
        let summary = read_summary(&clone);
        assert_eq!(summary.ahead, Some(Ahead { commits: 1, local: false }));
        assert_eq!(summary.upstream.as_deref(), Some("origin/main"));
        assert_eq!(summary.dot(), Some(Dot::Ahead));
    }

    #[test]
    fn with_a_remote_and_no_upstream_commits_on_no_remote_are_local() {
        let s = Scratch::new("local");
        let origin = s.repo("origin");
        git(&s.0, &["clone", "--quiet", origin.to_str().unwrap(), "clone"]);
        let clone = s.0.join("clone");
        git(&clone, &["branch", "--unset-upstream"]);
        assert_eq!(read_summary(&clone).ahead, None);
        commit(&clone, "one");
        commit(&clone, "two");
        let summary = read_summary(&clone);
        assert_eq!(summary.ahead, Some(Ahead { commits: 2, local: true }));
        assert_eq!(summary.upstream, None);
    }

    #[test]
    fn with_no_remote_a_repository_is_never_ahead() {
        let s = Scratch::new("noremote");
        let repo = s.repo("r");
        commit(&repo, "two");
        let summary = read_summary(&repo);
        assert_eq!(summary.ahead, None);
        assert_eq!(summary.dot(), None);
    }

    #[test]
    fn a_local_branch_as_upstream_with_no_remote_is_never_ahead() {
        let s = Scratch::new("localupstream");
        let repo = s.repo("r");
        git(&repo, &["checkout", "--quiet", "-b", "x", "--track", "main"]);
        commit(&repo, "two");
        let summary = read_summary(&repo);
        assert_eq!(summary.ahead, None);
        assert_eq!(summary.dot(), None);
    }

    /// Start an operation that conflicts on `a.txt`: `CONFLICT` until the
    /// file is resolved, then the operation itself.
    fn conflict_then(name: &str, start: &[&str], operation: Operation) {
        let s = Scratch::new(name);
        let repo = s.repo("r");
        diverged(&repo);
        let commit = git(&repo, &["rev-parse", "other"]);
        let args: Vec<&str> = start.iter().map(|a| if *a == "OTHER" { commit.trim() } else { a }).collect();
        assert!(try_git(&repo, &args).is_err(), "{name} did not conflict");
        let summary = read_summary(&repo);
        assert_eq!(summary.operation, Some(Operation::Conflict), "{name}");
        assert_eq!(summary.dot(), Some(Dot::File(Status::Conflict)));
        // A conflicted file counts as unstaged too (row values table).
        assert_eq!(summary.unstaged, 1, "{name}");
        write(&repo, "a.txt", "resolved\n");
        git(&repo, &["add", "a.txt"]);
        assert_eq!(read_summary(&repo).operation, Some(operation), "{name}");
    }

    #[test]
    fn a_conflict_shows_over_the_operation_it_happens_in() {
        conflict_then("merge", &["merge", "--quiet", "other"], Operation::Merging);
        conflict_then("cherry", &["cherry-pick", "OTHER"], Operation::CherryPicking);
        conflict_then("revert", &["revert", "--no-edit", "HEAD~1"], Operation::Reverting);
        conflict_then("rebase", &["rebase", "--quiet", "other"], Operation::Rebasing);
    }

    #[test]
    fn an_operation_with_a_clean_tree_shows_the_danger_dot() {
        let s = Scratch::new("ops");
        let repo = s.repo("r");
        commit(&repo, "two");
        assert!(try_git(&repo, &["rebase", "--quiet", "--exec", "false", "HEAD~1"]).is_err());
        let summary = read_summary(&repo);
        assert_eq!(summary.operation, Some(Operation::Rebasing));
        assert_eq!(summary.dot(), Some(Dot::Operation));
        git(&repo, &["rebase", "--abort"]);
        git(&repo, &["bisect", "start"]);
        assert_eq!(read_summary(&repo).operation, Some(Operation::Bisecting));
        git(&repo, &["bisect", "reset"]);
        assert_eq!(read_summary(&repo).operation, None);
    }

    #[test]
    fn a_linked_worktree_reads_its_own_operation_and_branch() {
        let s = Scratch::new("worktree");
        let repo = s.repo("r");
        diverged(&repo);
        git(&repo, &["worktree", "add", "--quiet", "-b", "feature", s.0.join("wt").to_str().unwrap(), "other"]);
        let wt = s.0.join("wt");
        assert!(try_git(&wt, &["merge", "--quiet", "main"]).is_err());
        let summary = read_summary(&wt);
        assert_eq!(summary.branch, "feature");
        assert_eq!(summary.operation, Some(Operation::Conflict));
        // The main checkout has no operation of its own.
        assert_eq!(read_summary(&repo).operation, None);
        write(&wt, "a.txt", "resolved\n");
        git(&wt, &["add", "a.txt"]);
        assert_eq!(read_summary(&wt).operation, Some(Operation::Merging));
    }
}
