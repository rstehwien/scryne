//! `git diff` for one file, run with the git CLI (blocking: call it from the
//! background executor).

use std::{
    path::Path,
    process::{Command, Output},
};

use anyhow::{Context as _, bail};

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
/// against `/dev/null`.
pub fn diff_file(path: &Path) -> anyhow::Result<GitDiff> {
    let dir = path.parent().context("file has no parent directory")?;
    let name = path.file_name().context("path has no file name")?;

    let top = git(dir, &["rev-parse", "--show-toplevel"])?;
    if !top.status.success() {
        return Ok(GitDiff::NotRepo);
    }

    let tracked = git_with_path(dir, &["ls-files", "--error-unmatch", "--"], name)?
        .status
        .success();

    if !tracked
        && git_with_path(dir, &["check-ignore", "-q", "--"], name)?
            .status
            .success()
    {
        return Ok(GitDiff::Ignored);
    }

    let output = if tracked {
        let head = git_with_path(dir, &["diff", "--no-color", "--no-ext-diff", WHOLE_FILE, "HEAD", "--"], name)?;
        if head.status.success() {
            head
        } else {
            // No commits yet: compare with the index instead.
            git_with_path(dir, &["diff", "--no-color", "--no-ext-diff", WHOLE_FILE, "--"], name)?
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

fn git_with_path(dir: &Path, args: &[&str], name: &std::ffi::OsStr) -> anyhow::Result<Output> {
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
}
