//! Repository status (spec 004): every repository under the fixture's
//! folder is tracked, listed or not, and its row values follow Git
//! commands within 5 s, a shell's edits within one full sweep, and
//! `discovery.exclude` from the next sweep after Reload settings.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use gpui_kit::*;
use scryne::{
    config::Config,
    fixture,
    panels::{
        ProjectsPanel,
        projects::{Ahead, Dot, RepoSummary},
    },
    workspace::PanelEntity,
};
use serde_json::json;

use crate::harness::*;

const AREA: &str = "repos";
/// Spec R2.2: a Git command shows within this.
const COMMAND_SHOWS: Duration = Duration::from_secs(5);

fn explorer(t: &mut Trial) -> anyhow::Result<Entity<ProjectsPanel>> {
    t.panels()
        .into_iter()
        .find_map(|p| match p.entity {
            PanelEntity::Explorer(e) => Some(e),
            _ => None,
        })
        .context("projects panel")
}

fn summary(t: &mut Trial, e: &Entity<ProjectsPanel>, repo: &Path) -> Option<RepoSummary> {
    t.h.cx.read_entity(e, |e, _| e.repo_summary(repo).cloned())
}

/// `(staged, unstaged, untracked)`.
fn counts(s: &RepoSummary) -> (usize, usize, usize) {
    (s.staged, s.unstaged, s.untracked)
}

/// Wait up to `max` for `repo`'s summary to satisfy `pred`, advancing
/// the simulated clock by the real time that passes. [`Trial::wait_until`]
/// lets it fall well behind, and the poll that notices Git commands runs on
/// it.
fn wait_summary(
    t: &mut Trial,
    e: &Entity<ProjectsPanel>,
    repo: &Path,
    max: Duration,
    pred: impl Fn(&RepoSummary) -> bool,
) -> Option<Duration> {
    let start = Instant::now();
    let mut last = start;
    loop {
        t.h.cx.run_until_parked();
        if t.h.cx.read_entity(e, |e, _| e.repo_summary(repo).is_some_and(&pred)) {
            return Some(start.elapsed());
        }
        if start.elapsed() > max {
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
        let now = Instant::now();
        t.h.cx.advance_clock(now - last);
        last = now;
    }
}

/// Run a full sweep and wait for its searches and statuses to finish.
fn sweep(t: &mut Trial, e: &Entity<ProjectsPanel>) -> Option<Duration> {
    t.app(|_, cx| e.update(cx, |e, cx| e.sweep(cx)));
    let e = e.clone();
    t.wait_until(Duration::from_secs(20), move |t| !t.h.cx.read_entity(&e, |e, _| e.is_git_busy()))
}

fn git(repo: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(["-c", "user.name=trial", "-c", "user.email=trial@example.invalid", "-c", "commit.gpgsign=false", "-C"])
        .arg(repo)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .is_ok_and(|out| out.status.success())
}

fn show(s: &Option<RepoSummary>) -> serde_json::Value {
    match s {
        Some(s) => json!({
            "branch": s.branch, "upstream": s.upstream, "ahead": s.ahead.map(|a| json!({"commits": a.commits, "local": a.local})),
            "staged": s.staged, "unstaged": s.unstaged, "untracked": s.untracked,
            "operation": s.operation.map(|o| o.label()), "dot": format!("{:?}", s.dot()),
        }),
        None => json!(null),
    }
}

pub fn repos(t: &mut Trial) -> anyhow::Result<()> {
    let e = explorer(t)?;
    let root = t.root.clone();
    let path = |rel: &str| root.join(rel);
    let (repo1, clean, deep, clone) =
        (path(fixture::GIT_REPO), path(fixture::CLEAN_REPO), path(fixture::DEEP_REPO), path(fixture::CLONE_REPO));
    found(t, &e, &root, [&repo1, &clean, &deep, &clone])?;
    stage_and_commit(t, &e, &repo1);
    ahead(t, &e, &clone);
    shell_edit(t, &e, &root, &deep)?;
    exclude(t, &e, &root, &deep)?;
    Ok(())
}

/// Every fixture repository is tracked with nothing expanded, the bare
/// one is not, and each reads as the fixture made it.
fn found(t: &mut Trial, e: &Entity<ProjectsPanel>, root: &Path, repos: [&PathBuf; 4]) -> anyhow::Result<()> {
    let [repo1, _, deep, _] = repos;
    let e2 = e.clone();
    t.wait_until(Duration::from_secs(10), move |t| !t.h.cx.read_entity(&e2, |e, _| e.is_git_busy()));
    let tracked = t.h.cx.read_entity(e, |e, _| e.tracked_repos());
    let expanded = t.h.cx.read_entity(e, |e, _| [repo1, deep].map(|repo| e.is_expanded(repo)));
    let [s1, sc, sd, sk] = repos.map(|repo| summary(t, e, repo));
    let all = repos.iter().all(|repo| tracked.contains(repo)) && !tracked.contains(&root.join(fixture::BARE_REPO));
    let ok = all
        && s1.as_ref().is_some_and(|s| s.branch == "main" && counts(s) == (0, 2, 1) && s.ahead.is_none())
        && sc.as_ref().is_some_and(|s| s.branch == "main" && s.dot().is_none())
        && sd.as_ref().is_some_and(|s| counts(s) == (0, 0, 1))
        && sk.as_ref().is_some_and(|s| s.upstream.as_deref() == Some("origin/main") && s.dot().is_none());
    let rel = |p: &PathBuf| p.strip_prefix(root).unwrap_or(p).display().to_string();
    t.check(
        "repos.found",
        AREA,
        "With nothing expanded, every fixture repository is tracked (not the bare one): repo-001 reads main ~2 ?1, sandbox nothing, the deep repository ?1, the clone even with origin/main",
        Some(ok),
        json!({"tracked": tracked.iter().map(rel).collect::<Vec<_>>(), "expanded": expanded,
               "repo-001": show(&s1), "sandbox": show(&sc), "deep": show(&sd), "clone": show(&sk)}),
    );
    Ok(())
}

/// Acceptance 3: `git add` shows within 5 s; a commit in a repository
/// with no remote shows no `↑`. repo-001 is put back as it was.
fn stage_and_commit(t: &mut Trial, e: &Entity<ProjectsPanel>, repo: &Path) {
    let staged = git(repo, &["add", "README.md"]);
    let staged_in = wait_summary(t, e, repo, COMMAND_SHOWS, |s| counts(s) == (1, 1, 1));
    let after_add = summary(t, e, repo);
    let committed = git(repo, &["commit", "--quiet", "--no-verify", "-m", "trial"]);
    let committed_in = wait_summary(t, e, repo, COMMAND_SHOWS, |s| counts(s) == (0, 1, 1));
    let after_commit = summary(t, e, repo);
    let restored = git(repo, &["reset", "--quiet", "--mixed", "HEAD~1"]);
    let restored_in = wait_summary(t, e, repo, COMMAND_SHOWS, |s| counts(s) == (0, 2, 1));
    t.check(
        "repos.stage-commit",
        AREA,
        "git add README.md in repo-001 reads +1 ~1 ?1 within 5 s; a commit there, with no remote, reads no ahead count",
        Some(
            staged
                && committed
                && restored
                && staged_in.is_some()
                && committed_in.is_some()
                && restored_in.is_some()
                && after_commit.as_ref().is_some_and(|s| s.ahead.is_none()),
        ),
        json!({"add_ms": ms_opt(staged_in), "commit_ms": ms_opt(committed_in), "reset_ms": ms_opt(restored_in),
               "after_add": show(&after_add), "after_commit": show(&after_commit)}),
    );
}

/// Acceptance 4: a commit in the clone reads `↑1` and the info dot within
/// 5 s; with its upstream unset, `↑1 local`. The clone is found only by
/// the search, so the poll of its Git directory is what notices.
fn ahead(t: &mut Trial, e: &Entity<ProjectsPanel>, clone: &Path) {
    let committed = git(clone, &["commit", "--quiet", "--no-verify", "--allow-empty", "-m", "ahead"]);
    let ahead_in = wait_summary(t, e, clone, COMMAND_SHOWS, |s| {
        s.ahead == Some(Ahead { commits: 1, local: false }) && s.dot() == Some(Dot::Ahead)
    });
    let after_commit = summary(t, e, clone);
    let unset = git(clone, &["branch", "--unset-upstream"]);
    let local_in = wait_summary(t, e, clone, COMMAND_SHOWS, |s| s.ahead == Some(Ahead { commits: 1, local: true }));
    let after_unset = summary(t, e, clone);
    t.check(
        "repos.ahead",
        AREA,
        "A commit in the clone, which only the search found, reads ↑1 with the info dot within 5 s; with its upstream unset, ↑1 local",
        Some(committed && unset && ahead_in.is_some() && local_in.is_some()),
        json!({"commit_ms": ms_opt(ahead_in), "unset_ms": ms_opt(local_in),
               "after_commit": show(&after_commit), "after_unset": show(&after_unset)}),
    );
}

/// Acceptance 5: a file a shell writes into the deep repository shows
/// within one full sweep, and a repository the sweep finds adds no watch.
fn shell_edit(t: &mut Trial, e: &Entity<ProjectsPanel>, root: &Path, deep: &Path) -> anyhow::Result<()> {
    let later = root.join("work/team/later");
    let _ = std::fs::remove_dir_all(&later);
    std::fs::create_dir_all(&later)?;
    let made = git(&later, &["init", "--quiet"]);
    let watched_before = t.h.cx.read_entity(e, |e, _| e.watched_count());
    let wrote = Command::new("sh").arg("-c").arg("echo shell > from-shell.txt").current_dir(deep).status()?.success();
    let swept = sweep(t, e);
    let after = summary(t, e, deep);
    let found_later = t.h.cx.read_entity(e, |e, _| e.tracked_repos().contains(&later));
    let watched_after = t.h.cx.read_entity(e, |e, _| e.watched_count());
    let (dirs, git_dirs) = t.h.cx.read_entity(e, |e, _| e.watch_needs());
    t.check(
        "repos.sweep",
        AREA,
        "A file a shell writes into the deep repository reads ?2 after one full sweep; the repository that sweep finds adds no file watch",
        Some(
            made && wrote
                && swept.is_some()
                && after.as_ref().is_some_and(|s| s.untracked == 2)
                && found_later
                && watched_after == watched_before
                && watched_after == dirs + git_dirs,
        ),
        json!({"sweep_ms": ms_opt(swept), "deep": show(&after), "found_new_repo": found_later,
               "watched_before": watched_before, "watched_after": watched_after, "listed_dirs": dirs, "git_dirs": git_dirs}),
    );
    std::fs::remove_dir_all(&later)?;
    Ok(())
}

/// An `exclude` entry, after Reload settings, keeps its repository off
/// every row from the next sweep; taking it out brings it back.
fn exclude(t: &mut Trial, e: &Entity<ProjectsPanel>, root: &Path, deep: &Path) -> anyhow::Result<()> {
    let dir = t.out.join("repos");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("settings.jsonc");
    let excluded = root.join("work");
    std::fs::write(&file, json!({"discovery": {"exclude": [excluded]}}).to_string())?;
    let previous = t.app(|_, cx| {
        let previous = cx.global::<Config>().file().to_path_buf();
        cx.set_global(Config::empty(file.clone()));
        previous
    });
    let reloaded = t.app(|_, cx| scryne::config::reload(cx).is_ok());
    let tracked_before_sweep = t.h.cx.read_entity(e, |e, _| e.tracked_repos().contains(&deep.to_path_buf()));
    let swept = sweep(t, e);
    let (tracked, shown) =
        t.h.cx.read_entity(e, |e, _| (e.tracked_repos().contains(&deep.to_path_buf()), e.repo_summary(deep).is_some()));
    t.app(|_, cx| cx.set_global(Config::empty(previous)));
    sweep(t, e);
    let back = t.h.cx.read_entity(e, |e, _| e.tracked_repos().contains(&deep.to_path_buf()));
    t.check(
        "repos.exclude",
        AREA,
        "discovery.exclude naming work/, after Reload settings, keeps the deep repository untracked from the next sweep; without it, the following sweep tracks it again",
        Some(reloaded && tracked_before_sweep && swept.is_some() && !tracked && !shown && back),
        json!({"reloaded": reloaded, "tracked_until_sweep": tracked_before_sweep, "tracked_after_sweep": tracked,
               "summary_after_sweep": shown, "tracked_without_exclude": back, "sweep_ms": ms_opt(swept)}),
    );
    Ok(())
}
