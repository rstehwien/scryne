//! `git diff` for one file, run with the git CLI (blocking: call it from the
//! background executor).

use std::{
    ffi::{OsStr, OsString},
    path::Path,
    process::{Command, Output},
};

use anyhow::{Context as _, bail};

use crate::platform::path_from_bytes;

/// Context wide enough that the patch carries every line of both versions;
/// the diff view folds the unchanged runs itself. Not `i32::MAX`: xdiff adds
/// twice the context to a `long`, which is 32 bits on Windows.
const WHOLE_FILE: &str = "--unified=100000000";

#[derive(Debug, Clone)]
pub enum GitDiff {
    /// The file is not inside a git work tree.
    NotRepo,
    /// Untracked and matched by a `.gitignore` rule.
    Ignored,
    /// Tracked and identical to HEAD (or to the index when there is no HEAD yet).
    NoChanges,
    Patch {
        patch: String,
        /// Untracked file shown as all-added against `/dev/null`.
        untracked: bool,
    },
}

/// Working tree vs HEAD for `path` (staged and unstaged changes together),
/// with every line of the file as context; an untracked file is diffed
/// against `/dev/null`, a deleted one shows every line removed, and a
/// staged rename is diffed against its old path.
pub fn diff_file(path: &Path) -> anyhow::Result<GitDiff> {
    // A deleted file's directory may be gone too: run Git in the nearest
    // directory that exists, naming the file relative to it.
    let parent = path.parent().context("file has no parent directory")?;
    let dir = parent.ancestors().find(|dir| dir.is_dir()).context("no directory of the file exists")?;
    let name = path.strip_prefix(dir)?.as_os_str();

    let top = git(dir, &["rev-parse", "--show-toplevel"])?;
    if !top.status.success() {
        return Ok(GitDiff::NotRepo);
    }

    let in_index = git_with_path(dir, &["ls-files", "--error-unmatch", "--"], name)?
        .status
        .success();
    let mut head_spec = OsString::from("HEAD:./");
    head_spec.push(name);
    let in_head = git_os(dir, &[OsStr::new("cat-file"), OsStr::new("-e"), &head_spec])?.status.success();
    let tracked = in_index || in_head;

    if !tracked {
        // Its deletion is committed: nothing is left to show.
        if !path.exists() {
            return Ok(GitDiff::NoChanges);
        }
        if git_with_path(dir, &["check-ignore", "-q", "--"], name)?
            .status
            .success()
        {
            return Ok(GitDiff::Ignored);
        }
    }

    let diff_args = ["diff", "--no-color", "--no-ext-diff", WHOLE_FILE];
    let output = if tracked {
        let renamed = if in_head { None } else { rename_source(dir, name)? };
        let head = match &renamed {
            Some((old, new)) => {
                let mut args: Vec<&OsStr> = diff_args.iter().map(OsStr::new).collect();
                args.extend([OsStr::new("-M"), OsStr::new("HEAD"), OsStr::new("--"), old, new]);
                git_os(dir, &args)?
            }
            None => git_with_path(dir, &[&diff_args[..], &["HEAD", "--"]].concat(), name)?,
        };
        if head.status.success() {
            head
        } else {
            // No commits yet: compare with the index instead.
            git_with_path(dir, &[&diff_args[..], &["--"]].concat(), name)?
        }
    } else {
        // `--no-index` exits 1 when the files differ, which is the normal case.
        let out = git_with_path(
            dir,
            &["diff", "--no-color", "--no-ext-diff", "--no-index", "--", "/dev/null"],
            name,
        )?;
        if out.status.code() != Some(1) && !out.status.success() {
            bail!(
                "git diff --no-index failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        out
    };
    if tracked && !output.status.success() {
        bail!("git diff failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    let patch = String::from_utf8_lossy(&output.stdout).into_owned();
    if patch.trim().is_empty() {
        return Ok(GitDiff::NoChanges);
    }
    Ok(GitDiff::Patch {
        patch,
        untracked: !tracked,
    })
}

/// When `name` (relative to `dir`) is a staged rename, its old and new
/// paths as top-level pathspecs.
fn rename_source(dir: &Path, name: &OsStr) -> anyhow::Result<Option<(OsString, OsString)>> {
    let prefix = git(dir, &["rev-parse", "--show-prefix"])?;
    let prefix = prefix.stdout.strip_suffix(b"\n").unwrap_or(&prefix.stdout);
    let full = path_from_bytes(prefix).join(name);
    let out = git(dir, &["diff", "--cached", "-M", "--name-status", "-z", "HEAD"])?;
    if !out.status.success() {
        return Ok(None);
    }
    let mut fields = out.stdout.split(|&b| b == 0);
    while let Some(status) = fields.next() {
        if status.is_empty() {
            continue;
        }
        let old = fields.next().unwrap_or_default();
        // Only renames and copies name two paths.
        let new = if matches!(status[0], b'R' | b'C') { fields.next().unwrap_or_default() } else { old };
        if status[0] == b'R' && path_from_bytes(new) == full {
            let top = |path: &[u8]| {
                let mut spec = OsString::from(":(top)");
                spec.push(path_from_bytes(path).as_os_str());
                spec
            };
            return Ok(Some((top(old), top(new))));
        }
    }
    Ok(None)
}

fn git_env() -> [(&'static str, &'static str); 3] {
    // Stable, uncolored, non-locking output regardless of the person's config.
    [("LC_ALL", "C"), ("GIT_OPTIONAL_LOCKS", "0"), ("GIT_PAGER", "cat")]
}

fn git(dir: &Path, args: &[&str]) -> anyhow::Result<Output> {
    Command::new("git")
        .current_dir(dir)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        .envs(git_env())
        .output()
        .context("cannot run git (is it installed?)")
}

fn git_os(dir: &Path, args: &[&OsStr]) -> anyhow::Result<Output> {
    Command::new("git")
        .current_dir(dir)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        .envs(git_env())
        .output()
        .context("cannot run git (is it installed?)")
}

fn git_with_path(dir: &Path, args: &[&str], name: &OsStr) -> anyhow::Result<Output> {
    Command::new("git")
        .current_dir(dir)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        .arg(name)
        .envs(git_env())
        .output()
        .context("cannot run git (is it installed?)")
}

#[cfg(test)]
mod tests {
    // Not `super::*`: with test-support, gpui_kit's glob exports a `test`
    // macro that shadows the built-in `#[test]`.
    use std::{path::{Path, PathBuf}, process::Command};

    use super::{GitDiff, diff_file};

    /// A scratch repository holding `f.txt` with lines `1`..`500`, staged,
    /// and committed when `commit` is set.
    fn repo(name: &str, commit: bool) -> PathBuf {
        let root = std::env::temp_dir().join(format!("scryne-diff-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let lines: String = (1..=500).map(|n| format!("{n}\n")).collect();
        std::fs::write(root.join("f.txt"), lines).unwrap();
        let git = |args: &[&str]| {
            let ok = Command::new("git")
                .current_dir(&root)
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["add", "f.txt"]);
        if commit {
            git(&["commit", "-qm", "init"]);
        }
        root
    }

    /// Change line 250 and return the `@@` headers of the file's diff.
    fn hunks_after_one_line_change(root: &Path) -> Vec<String> {
        let path = root.join("f.txt");
        let text = std::fs::read_to_string(&path).unwrap().replace("\n250\n", "\nchanged\n");
        std::fs::write(&path, text).unwrap();
        let GitDiff::Patch { patch, untracked } = diff_file(&path).unwrap() else {
            panic!("expected a patch");
        };
        assert!(!untracked);
        patch.lines().filter(|l| l.starts_with("@@")).map(str::to_string).collect()
    }

    #[test]
    fn head_diff_covers_the_whole_file() {
        let root = repo("head", true);
        assert_eq!(hunks_after_one_line_change(&root), ["@@ -1,500 +1,500 @@"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_untracked_file_is_all_added() {
        let root = repo("untracked", true);
        let path = root.join("new.txt");
        std::fs::write(&path, "a\nb\n").unwrap();
        let GitDiff::Patch { patch, untracked } = diff_file(&path).unwrap() else {
            panic!("expected a patch");
        };
        assert!(untracked);
        assert!(patch.contains("--- /dev/null"));
        assert!(patch.contains("@@ -0,0 +1,2 @@\n+a\n+b\n"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn index_diff_before_the_first_commit_covers_the_whole_file() {
        let root = repo("index", false);
        assert_eq!(hunks_after_one_line_change(&root), ["@@ -1,500 +1,500 @@"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Run git in `root`, asserting it succeeds.
    fn run(root: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .current_dir(root)
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// The patch's removed and added lines, headers left out.
    fn removed_added(path: &Path) -> (usize, usize) {
        let GitDiff::Patch { patch, untracked } = diff_file(path).unwrap() else {
            panic!("expected a patch for {}", path.display());
        };
        assert!(!untracked);
        let body = patch.lines().filter(|l| !l.starts_with("---") && !l.starts_with("+++"));
        body.fold((0, 0), |(r, a), l| (r + usize::from(l.starts_with('-')), a + usize::from(l.starts_with('+'))))
    }

    #[test]
    fn a_deleted_file_has_every_line_removed() {
        let root = repo("deleted", true);
        let path = root.join("f.txt");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(removed_added(&path), (500, 0));
        run(&root, &["rm", "-q", "f.txt"]);
        assert_eq!(removed_added(&path), (500, 0), "staged");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_in_a_deleted_directory_has_every_line_removed() {
        let root = repo("deleted-dir", true);
        std::fs::create_dir(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/g.txt"), "a\nb\n").unwrap();
        run(&root, &["add", "sub/g.txt"]);
        run(&root, &["commit", "-qm", "sub"]);
        std::fs::remove_dir_all(root.join("sub")).unwrap();
        assert_eq!(removed_added(&root.join("sub/g.txt")), (2, 0));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_deletion_restored_or_committed_has_no_changes() {
        let root = repo("deletion-gone", true);
        let path = root.join("f.txt");
        std::fs::remove_file(&path).unwrap();
        run(&root, &["checkout", "-q", "--", "f.txt"]);
        assert!(matches!(diff_file(&path).unwrap(), GitDiff::NoChanges), "restored");
        run(&root, &["rm", "-q", "f.txt"]);
        run(&root, &["commit", "-qm", "gone"]);
        assert!(matches!(diff_file(&path).unwrap(), GitDiff::NoChanges), "committed");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_staged_rename_diffs_against_the_old_path() {
        let root = repo("rename", true);
        run(&root, &["mv", "f.txt", "g.txt"]);
        let path = root.join("g.txt");
        let text = std::fs::read_to_string(&path).unwrap().replace("\n250\n", "\nchanged\n");
        std::fs::write(&path, text).unwrap();
        assert_eq!(removed_added(&path), (1, 1));
        let GitDiff::Patch { patch, .. } = diff_file(&path).unwrap() else { panic!("expected a patch") };
        let files = gpui_kit::component::diff::DiffFile::parse(&patch).unwrap();
        assert_eq!(files.len(), 1, "one file, renamed");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
