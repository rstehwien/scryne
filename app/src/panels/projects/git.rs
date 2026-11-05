//! Lightweight Git status for repositories the explorer has listed.
//!
//! One `git status --porcelain=v2 --branch -z` per repository, on the
//! background executor, re-run (debounced) when a file in a listed directory
//! inside it changes, and when its `index` or `HEAD` changes (staging,
//! commits, checkouts). Output is capped so a huge working tree cannot stall
//! the UI; directories (the repository root included) get the strongest
//! status of the files below them. The same read gives the repository's
//! [`RepoSummary`]: branch, commits ahead, counts and operation.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use gpui_kit::component::Theme;
use gpui_kit::*;

use super::ProjectsPanel;
use crate::platform::path_from_bytes;

/// Most status entries kept per repository.
const MAX_ENTRIES: usize = 10_000;
/// How long a change-triggered refresh waits, so a burst of saves (or an
/// agent rewriting many files) runs `git status` once.
const REFRESH_DEBOUNCE: Duration = Duration::from_millis(250);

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
            (b'R', _) | (b'C', _) => Status::Renamed,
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

#[expect(dead_code, reason = "repository rows read it")]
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

/// A repository row's dot.
#[cfg_attr(not(test), expect(dead_code, reason = "repository rows read it"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    File(Status),
    Operation,
    Ahead,
}

#[expect(dead_code, reason = "repository rows read it")]
impl Dot {
    pub fn color(self, theme: &Theme) -> Hsla {
        match self {
            Dot::File(status) => status.color(theme),
            Dot::Operation => theme.danger,
            Dot::Ahead => theme.info,
        }
    }
}

#[cfg_attr(not(test), expect(dead_code, reason = "repository rows read it"))]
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
}

#[derive(Default)]
struct RepoStatus {
    files: HashMap<PathBuf, Status>,
    /// Aggregated status of directories that contain changes.
    dirs: HashMap<PathBuf, Status>,
    summary: RepoSummary,
}

#[derive(Default)]
pub struct GitState {
    /// The repositories some place wants, each once (see [`Self::sync`]).
    tracked: HashSet<PathBuf>,
    repos: HashMap<PathBuf, RepoStatus>,
    /// Latest request per repository, so a stale result is dropped. Its keys
    /// are the repositories whose status has been requested.
    generation: HashMap<PathBuf, u64>,
    /// Repositories with a debounced refresh waiting to run.
    scheduled: HashSet<PathBuf>,
    /// Git directory (usually `<repo>/.git`) to repository root, for the
    /// tracked repositories whose `index` and `HEAD` are watched.
    git_dirs: HashMap<PathBuf, PathBuf>,
}

impl GitState {
    pub fn status(&self, path: &Path, is_dir: bool) -> Option<Status> {
        // The innermost repository wins, so nested repositories and
        // submodules show their own status rather than the outer one's.
        let repo = longest_root(self.repos.iter(), path)?.1;
        if is_dir { repo.dirs.get(path).copied() } else { repo.files.get(path).copied() }
    }

    /// Track exactly the repositories in `wanted`, however many places want
    /// each: drop the state of the others, and start tracking new ones.
    /// Returns the new ones, whose status the caller reads.
    pub fn sync(&mut self, wanted: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
        let dropped: Vec<PathBuf> = self.tracked.iter().filter(|repo| !wanted.contains(*repo)).cloned().collect();
        for repo in dropped {
            self.tracked.remove(&repo);
            self.repos.remove(&repo);
            self.generation.remove(&repo);
            self.scheduled.remove(&repo);
            self.git_dirs.retain(|_, r| *r != repo);
        }
        let mut added = Vec::new();
        for repo in wanted {
            if self.tracked.insert(repo.clone()) {
                if let Some(git_dir) = git_dir(repo) {
                    self.git_dirs.insert(git_dir, repo.clone());
                }
                added.push(repo.clone());
            }
        }
        added
    }

    /// The Git directories of the tracked repositories, to watch.
    pub fn git_dirs(&self) -> impl Iterator<Item = &PathBuf> {
        self.git_dirs.keys()
    }

    /// The innermost tracked repository holding `path`.
    pub fn repo_containing(&self, path: &Path) -> Option<&Path> {
        self.tracked
            .iter()
            .filter(|repo| path.starts_with(repo))
            .max_by_key(|repo| repo.as_os_str().len())
            .map(PathBuf::as_path)
    }

    /// The repository whose status a change to `path` may affect: the
    /// owner of a changed `index` or `HEAD`, else the innermost repository
    /// with a requested status that contains `path`. Other changes inside a
    /// Git directory (objects, locks, logs) are ignored.
    pub fn repo_for_change(&self, path: &Path) -> Option<PathBuf> {
        if let Some((git_dir, repo)) = longest_root(self.git_dirs.iter(), path) {
            let name = path.file_name()?;
            let meta = path.parent() == Some(git_dir.as_path()) && (name == "index" || name == "HEAD");
            return meta.then(|| repo.clone());
        }
        longest_root(self.generation.iter(), path).map(|(repo, _)| repo.clone())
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
                    this.git.refresh(repo, cx);
                }
            });
        })
        .detach();
    }

    /// Run `git status` for `repo` in the background and apply the result.
    pub fn refresh(&mut self, repo: PathBuf, cx: &mut Context<ProjectsPanel>) {
        let generation = self.generation.entry(repo.clone()).or_default();
        *generation += 1;
        let generation = *generation;
        let task = cx.background_spawn({
            let repo = repo.clone();
            async move { read_status(&repo) }
        });
        cx.spawn(async move |this, cx| {
            let status = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.git.generation.get(&repo) != Some(&generation) {
                    return;
                }
                match status {
                    Ok(status) => {
                        this.git.repos.insert(repo, status);
                        cx.notify();
                    }
                    Err(err) => eprintln!("explorer: git status in {}: {err:#}", repo.display()),
                }
            });
        })
        .detach();
    }
}

/// The entry of `roots` with the longest key that is a prefix of `path`.
fn longest_root<'a, V>(roots: impl Iterator<Item = (&'a PathBuf, V)>, path: &Path) -> Option<(&'a PathBuf, V)> {
    roots.filter(|(root, _)| path.starts_with(root)).max_by_key(|(root, _)| root.as_os_str().len())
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
    if summary.upstream.is_none() && run_git(repo, &["remote"]).is_ok_and(|out| !out.is_empty()) {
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

    use super::{Ahead, Dot, GitState, Operation, Path, RepoStatus, RepoSummary, Status, parse_status, read_status, repo_root};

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
        git.generation.insert("/r".into(), 1);
        git.git_dirs.insert("/r/.git".into(), "/r".into());
        let repo = Some(PathBuf::from("/r"));
        assert_eq!(git.repo_for_change(Path::new("/r/src/a.rs")), repo);
        assert_eq!(git.repo_for_change(Path::new("/r/.git/index")), repo);
        assert_eq!(git.repo_for_change(Path::new("/r/.git/HEAD")), repo);
        assert_eq!(git.repo_for_change(Path::new("/r/.git/index.lock")), None);
        assert_eq!(git.repo_for_change(Path::new("/r/.git/objects/ab")), None);
        assert_eq!(git.repo_for_change(Path::new("/elsewhere/a.rs")), None);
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
        // Two places want the repository: it is tracked, and watched, once.
        let both = BTreeSet::from([repo.clone(), wt.clone()]);
        assert_eq!(git.sync(&both), [repo.clone(), wt.clone()]);
        assert_eq!(git.git_dirs().count(), 2);
        assert!(git.sync(&both).is_empty());
        // One place goes: the other repository keeps its Git directory.
        git.generation.insert(repo.clone(), 1);
        assert!(git.sync(&BTreeSet::from([repo.clone()])).is_empty());
        assert_eq!(git.git_dirs().cloned().collect::<Vec<_>>(), [repo.join(".git")]);
        assert_eq!(git.repo_for_change(&repo.join("app/src/main.rs")), Some(repo.clone()));
        assert_eq!(git.repo_containing(&repo.join("app")), Some(repo.as_path()));
        git.sync(&BTreeSet::new());
        assert_eq!(git.git_dirs().count(), 0);
        assert_eq!(git.repo_for_change(&repo.join("app/src/main.rs")), None);
        std::fs::remove_dir_all(&root).unwrap();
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
