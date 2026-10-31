//! Lightweight Git status for repositories the explorer has listed.
//!
//! One `git status --porcelain=v1 -z` per repository, on the background
//! executor, re-run (debounced) when a file in a listed directory inside it
//! changes, and when its `index` or `HEAD` changes (staging, commits,
//! checkouts). Output is capped so a huge working tree cannot stall the UI;
//! directories (the repository root included) get the strongest status of
//! the files below them.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use gpui_kit::component::Theme;
use gpui_kit::*;

use super::ExplorerPanel;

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

    fn parse(xy: &[u8]) -> Option<Self> {
        let (x, y) = (*xy.first()?, *xy.get(1)?);
        Some(match (x, y) {
            (b'?', b'?') => Status::Untracked,
            (b'!', b'!') => return None,
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => Status::Conflict,
            (b'D', _) | (_, b'D') => Status::Deleted,
            (b'R', _) | (b'C', _) => Status::Renamed,
            (b'A', _) => Status::Added,
            _ => Status::Modified,
        })
    }
}

#[derive(Default)]
struct RepoStatus {
    files: HashMap<PathBuf, Status>,
    /// Aggregated status of directories that contain changes.
    dirs: HashMap<PathBuf, Status>,
}

#[derive(Default)]
pub struct GitState {
    repos: HashMap<PathBuf, RepoStatus>,
    /// Latest request per repository, so a stale result is dropped. Its keys
    /// are the repositories whose status has been requested.
    generation: HashMap<PathBuf, u64>,
    /// Repositories with a debounced refresh waiting to run.
    scheduled: HashSet<PathBuf>,
    /// Git directory (usually `<repo>/.git`) to repository root, for the
    /// repositories whose `index` and `HEAD` are watched.
    git_dirs: HashMap<PathBuf, PathBuf>,
}

impl GitState {
    pub fn status(&self, path: &Path, is_dir: bool) -> Option<Status> {
        // The innermost repository wins, so nested repositories and
        // submodules show their own status rather than the outer one's.
        let repo = longest_root(self.repos.iter(), path)?.1;
        if is_dir { repo.dirs.get(path).copied() } else { repo.files.get(path).copied() }
    }

    /// Drop the state of `repo` (a listed directory that disappeared).
    /// Returns its Git directory when that was watched, to unwatch.
    pub fn forget(&mut self, repo: &Path) -> Option<PathBuf> {
        self.repos.remove(repo);
        self.generation.remove(repo);
        self.scheduled.remove(repo);
        let git_dir = self.git_dirs.iter().find(|(_, r)| *r == repo).map(|(d, _)| d.clone())?;
        self.git_dirs.remove(&git_dir);
        Some(git_dir)
    }

    /// The Git directory of `repo` when it is not tracked yet (the caller
    /// watches it); `None` when already tracked or not resolvable.
    pub fn track(&mut self, repo: &Path) -> Option<PathBuf> {
        if self.git_dirs.values().any(|r| r == repo) {
            return None;
        }
        let git_dir = git_dir(repo)?;
        self.git_dirs.insert(git_dir.clone(), repo.to_path_buf());
        Some(git_dir)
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
    pub fn schedule(&mut self, repo: PathBuf, cx: &mut Context<ExplorerPanel>) {
        if !self.scheduled.insert(repo.clone()) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REFRESH_DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| {
                // Forgotten meanwhile: the repository's directory is gone.
                if this.git.scheduled.remove(&repo) {
                    this.git.refresh(repo, cx);
                }
            });
        })
        .detach();
    }

    /// Run `git status` for `repo` in the background and apply the result.
    pub fn refresh(&mut self, repo: PathBuf, cx: &mut Context<ExplorerPanel>) {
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

/// `<repo>/.git` when it is a directory; for a linked worktree or a
/// submodule, where `.git` is a file holding `gitdir: <path>`, that path.
fn git_dir(repo: &Path) -> Option<PathBuf> {
    let dot_git = repo.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let target = text.lines().next()?.strip_prefix("gitdir:")?.trim();
    Some(repo.join(target)).filter(|dir| dir.is_dir())
}

fn read_status(repo: &Path) -> anyhow::Result<RepoStatus> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=normal"])
        .output()?;
    if !out.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(parse_status(repo, &out.stdout))
}

fn parse_status(repo: &Path, stdout: &[u8]) -> RepoStatus {
    let mut status = RepoStatus::default();
    let mut fields = stdout.split(|&b| b == 0).filter(|f| !f.is_empty());
    while let Some(field) = fields.next() {
        if status.files.len() >= MAX_ENTRIES || field.len() < 4 {
            break;
        }
        let Some(kind) = Status::parse(&field[..2]) else { continue };
        if matches!(field[0], b'R' | b'C') {
            fields.next(); // The rename source.
        }
        let rel = &field[3..];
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
    status
}

/// A path from `git status -z` output, which is raw bytes (not
/// necessarily UTF-8) on Unix.
#[cfg(unix)]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt as _;
    PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
}

#[cfg(not(unix))]
fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(test)]
mod tests {
    // Not `super::*`: with test-support, gpui_kit's glob exports a `test`
    // macro that shadows the built-in `#[test]`.
    use std::path::PathBuf;

    use super::{GitState, Path, RepoStatus, Status, parse_status};

    #[test]
    fn parses_porcelain_z() {
        let out = b" M README.md\0?? NOTES.md\0R  src/new.rs\0src/old.rs\0?? tmp/\0";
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
        let s = parse_status(Path::new("/r"), b"?? caf\xe9.txt\0");
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
        assert_eq!(s.files[&Path::new("/r").join(name)], Status::Untracked);
    }
}
