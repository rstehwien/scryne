//! `git diff` for one file, run with the git CLI (blocking: call it from the
//! background executor).

use std::{
    path::Path,
    process::{Command, Output},
};

use anyhow::{Context as _, bail};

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

/// Working tree vs HEAD for `path` (staged and unstaged changes together);
/// an untracked file is diffed against `/dev/null`.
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
        let head = git_with_path(dir, &["diff", "--no-color", "--no-ext-diff", "HEAD", "--"], name)?;
        if head.status.success() {
            head
        } else {
            // No commits yet: compare with the index instead.
            git_with_path(dir, &["diff", "--no-color", "--no-ext-diff", "--"], name)?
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
