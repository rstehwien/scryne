//! Repository status (spec 004): every repository under the fixture's
//! folder is tracked, listed or not, and its row values follow Git
//! commands within 5 s, a shell's edits within one full sweep, and
//! `discovery.exclude` from the next sweep after Reload settings. Rows
//! show those values, a collapsed directory the strongest dot below it,
//! and a folder whose search ran out of budget a notice line; in a folder
//! of 200 repositories, statuses start with the rows on screen.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use gpui_kit::{AppContext, Entity, component::ActiveTheme as _};
use scryne::{
    config::Config,
    fixture,
    panels::{
        ProjectsPanel,
        projects::{Ahead, Dot, DrawnRow, Operation, RepoSummary, RowBadges},
    },
    workspace::PanelEntity,
};
use serde_json::json;

use crate::harness::{Trial, ms_opt};

const AREA: &str = "repos";
/// Spec R2.2: a Git command shows within this.
const COMMAND_SHOWS: Duration = Duration::from_secs(5);
/// Acceptance 8: repositories in the trial's folder.
const MANY: usize = 200;

pub fn explorer(t: &mut Trial) -> anyhow::Result<Entity<ProjectsPanel>> {
    t.panels()
        .into_iter()
        .find_map(|p| match p.entity {
            PanelEntity::Explorer(e) => Some(e),
            _ => None,
        })
        .context("projects panel")
}

fn badges(t: &mut Trial, e: &Entity<ProjectsPanel>, path: &Path) -> RowBadges {
    t.h.cx.read_entity(e, |e, _| e.row_badges(path))
}

/// What `path`'s row drew after its name in the last frame.
fn drawn(t: &mut Trial, e: &Entity<ProjectsPanel>, path: &Path) -> Option<DrawnRow> {
    t.h.cx.read_entity(e, |e, _| e.drawn_row(path))
}

fn show_drawn(d: Option<&DrawnRow>) -> serde_json::Value {
    match d {
        Some(d) => {
            json!({"branch": d.branch.as_ref().map(|(b, short)| json!({"text": b, "shortened": short})), "counts": d.counts,
                          "operation": d.operation.map(|(label, color)| json!({"label": label, "color": format!("{color:?}")})),
                          "dot": d.dot.map(|color| format!("{color:?}"))})
        }
        None => json!(null),
    }
}

/// Select `path`'s row and scroll it into view, for a screenshot.
fn reveal(t: &mut Trial, e: &Entity<ProjectsPanel>, path: &Path) {
    let path = path.to_path_buf();
    t.app(|window, cx| e.update(cx, |e, cx| e.reveal(&path, window, cx)));
    t.settle(60);
}

/// Use `settings` (JSON) as `settings.jsonc` and reload it; returns the
/// file to go back to with [`restore_settings`].
fn use_settings(t: &mut Trial, name: &str, settings: &serde_json::Value) -> anyhow::Result<(PathBuf, bool)> {
    let dir = t.out.join("repos");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join(name);
    std::fs::write(&file, settings.to_string())?;
    let previous = t.app(|_, cx| {
        let previous = cx.global::<Config>().file().to_path_buf();
        cx.set_global(Config::empty(file.clone()));
        previous
    });
    let reloaded = t.app(|_, cx| scryne::config::reload(cx).is_ok());
    Ok((previous, reloaded))
}

fn restore_settings(t: &mut Trial, previous: PathBuf) {
    t.app(|_, cx| cx.set_global(Config::empty(previous)));
}

fn summary(t: &mut Trial, e: &Entity<ProjectsPanel>, repo: &Path) -> Option<RepoSummary> {
    t.h.cx.read_entity(e, |e, _| e.repo_summary(repo).cloned())
}

/// `(staged, unstaged, untracked)`.
fn counts(s: &RepoSummary) -> (usize, usize, usize) {
    (s.staged, s.unstaged, s.untracked)
}

/// Wait up to `max` for `repo`'s summary to satisfy `pred`, advancing
/// the simulated clock by the real time that passes: the poll that notices
/// Git commands runs on it.
fn wait_summary(
    t: &mut Trial,
    e: &Entity<ProjectsPanel>,
    repo: &Path,
    max: Duration,
    pred: impl Fn(&RepoSummary) -> bool,
) -> Option<Duration> {
    let start = Instant::now();
    loop {
        t.h.cx.run_until_parked();
        if t.h.cx.read_entity(e, |e, _| e.repo_summary(repo).is_some_and(&pred)) {
            return Some(start.elapsed());
        }
        if start.elapsed() > max {
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
        t.h.catch_up();
    }
}

/// Run a full sweep and wait for its searches and statuses to finish.
fn sweep(t: &mut Trial, e: &Entity<ProjectsPanel>) -> Option<Duration> {
    t.app(|_, cx| e.update(cx, |e, cx| e.sweep(cx)));
    let e = e.clone();
    t.wait_until(Duration::from_secs(20), move |t| !t.h.cx.read_entity(&e, |e, _| e.is_git_busy()))
}

pub fn git(repo: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(["-c", "user.name=trial", "-c", "user.email=trial@example.invalid", "-c", "commit.gpgsign=false", "-C"])
        .arg(repo)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .is_ok_and(|out| out.status.success())
}

fn show(s: Option<&RepoSummary>) -> serde_json::Value {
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
    found(t, &e, &root, [&repo1, &clean, &deep, &clone]);
    rows(t, &e, &root, &repo1, &clean, &deep)?;
    stage_and_commit(t, &e, &repo1);
    ahead(t, &e, &clone);
    conflict(t, &e, &clean);
    shell_edit(t, &e, &root, &deep)?;
    exclude(t, &e, &root, &deep, &clean)?;
    budget(t, &e, &root)?;
    many(t, &e)?;
    nested(t, &e, &clean)?;
    Ok(())
}

/// Acceptance 2: with nothing expanded, repo-001's row shows `main`,
/// `~2 ?1` and the warning dot; the deep repository's top collapsed
/// ancestor shows its dot and no counts; the clean repository's row
/// shows nothing.
fn rows(
    t: &mut Trial,
    e: &Entity<ProjectsPanel>,
    root: &Path,
    repo1: &Path,
    clean: &Path,
    deep: &Path,
) -> anyhow::Result<()> {
    let first = deep.strip_prefix(root)?.components().next().context("deep repository's top directory")?;
    let top = root.join(first);
    let collapsed = !t.h.cx.read_entity(e, |e, _| e.is_expanded(&top) || e.is_expanded(repo1));
    let b1 = badges(t, e, repo1);
    let deep_dot = summary(t, e, deep).and_then(|s| s.dot());
    let (deep_color, warning) = t.app(|_, cx| (deep_dot.map(|dot| dot.color(cx.theme())), cx.theme().warning));
    reveal(t, e, repo1);
    let shot = t.shot("repos-rows");
    let d1 = drawn(t, e, repo1);
    reveal(t, e, &top);
    let dt = drawn(t, e, &top);
    reveal(t, e, clean);
    let dc = drawn(t, e, clean);
    t.check_shot(
        "repos.rows",
        AREA,
        "With nothing expanded, repo-001's row shows main, ~2 ?1 and the warning dot; work/, above the deep repository, shows its dot and no counts; sandbox shows nothing",
        Some(
            collapsed
                && d1.as_ref().is_some_and(|d| {
                    d.branch == Some(("main".into(), false)) && d.counts == ["~2", "?1"] && d.operation.is_none() && d.dot == Some(warning)
                })
                && b1.words == "2 unstaged, 1 untracked"
                && deep_color.is_some()
                && dt.as_ref().is_some_and(|d| d.dot == deep_color && d.counts.is_empty() && d.branch.is_none())
                && dc == Some(DrawnRow::default()),
        ),
        json!({"collapsed": collapsed, "repo-001": show_drawn(d1.as_ref()), "words": b1.words, "work": show_drawn(dt.as_ref()),
               "deep_dot": format!("{deep_dot:?}"), "sandbox": show_drawn(dc.as_ref())}),
        shot,
    );
    Ok(())
}

/// Acceptance 6: a merge conflict shows `CONFLICT` in the danger colour.
/// The clean repository is put back as it was.
fn conflict(t: &mut Trial, e: &Entity<ProjectsPanel>, repo: &Path) {
    let branch = "trial-conflict";
    let write = |text: &str| std::fs::write(repo.join("conflict.txt"), text).is_ok();
    let made = git(repo, &["checkout", "--quiet", "-b", branch])
        && write("theirs\n")
        && git(repo, &["add", "conflict.txt"])
        && git(repo, &["commit", "--quiet", "--no-verify", "-m", "theirs"])
        && git(repo, &["checkout", "--quiet", "-"])
        && write("ours\n")
        && git(repo, &["add", "conflict.txt"])
        && git(repo, &["commit", "--quiet", "--no-verify", "-m", "ours"]);
    // The merge fails: that is the conflict.
    let merged = git(repo, &["merge", "--quiet", "--no-edit", branch]);
    let shown_in = wait_summary(t, e, repo, COMMAND_SHOWS, |s| s.operation == Some(Operation::Conflict));
    let danger = t.app(|_, cx| cx.theme().danger);
    reveal(t, e, repo);
    let shot = t.shot("repos-conflict");
    let d = drawn(t, e, repo);
    let restored = git(repo, &["merge", "--abort"])
        && git(repo, &["reset", "--quiet", "--hard", "HEAD~1"])
        && git(repo, &["branch", "--quiet", "-D", branch]);
    let restored_in = wait_summary(t, e, repo, COMMAND_SHOWS, |s| s.dot().is_none());
    t.check_shot(
        "repos.conflict",
        AREA,
        "A merge conflict in sandbox shows CONFLICT, in the danger colour, with the danger dot, within 5 s",
        Some(
            made && !merged
                && shown_in.is_some()
                && d.as_ref().is_some_and(|d| d.operation == Some(("CONFLICT", danger)) && d.dot == Some(danger))
                && restored
                && restored_in.is_some(),
        ),
        json!({"made": made, "shown_ms": ms_opt(shown_in), "row": show_drawn(d.as_ref()), "restored": restored,
               "restored_ms": ms_opt(restored_in)}),
        shot,
    );
}

/// Spec R1.4: a search that runs out of budget puts a line under its
/// folder's row naming the direct child that took the most directories.
fn budget(t: &mut Trial, e: &Entity<ProjectsPanel>, root: &Path) -> anyhow::Result<()> {
    let (previous, reloaded) = use_settings(t, "budget.jsonc", &json!({"discovery": {"dir_budget": 50}}))?;
    let swept = sweep(t, e);
    let notice = t.h.cx.read_entity(e, |e, _| e.budget_notice(root));
    let child = notice.as_ref().and_then(|text| text.split_once("/ is too big")).map(|(child, _)| child.to_string());
    let named_child = child.as_ref().is_some_and(|child| root.join(child).is_dir());
    reveal(t, e, root);
    let shot = t.shot("repos-budget");
    restore_settings(t, previous);
    sweep(t, e);
    let after = t.h.cx.read_entity(e, |e, _| e.budget_notice(root));
    t.check_shot(
        "repos.budget",
        AREA,
        "With dir_budget 50, the fixture folder's row has a line naming the direct child whose subtree took the most directories; with the budget back, the line goes",
        Some(reloaded && swept.is_some() && named_child && after.is_none()),
        json!({"notice": notice, "child": child, "after_restore": after, "sweep_ms": ms_opt(swept)}),
        shot,
    );
    Ok(())
}

/// Acceptance 8: a folder of 200 repositories made by the trial is found
/// and every row filled; then, scrolled to the middle of them, a full
/// sweep starts the repositories on screen first, and of the rest the
/// most recently active first. Not timed: GPUI's test mode draws the
/// window at every effect flush, about 41 ms a status result in a debug
/// build, which a real window does once a frame. Stalls are checked by
/// hand (`scripts/linux-check.sh`).
fn many(t: &mut Trial, e: &Entity<ProjectsPanel>) -> anyhow::Result<()> {
    let dir = t.out.join("many-repos");
    let _ = std::fs::remove_dir_all(&dir);
    for i in 1..=MANY {
        let repo = dir.join(format!("repo-{i:03}"));
        std::fs::create_dir_all(&repo)?;
        anyhow::ensure!(git(&repo, &["init", "--quiet", "--initial-branch=main"]), "git init {}", repo.display());
        std::fs::write(repo.join("new.txt"), "new\n")?;
    }
    let dir = dir.canonicalize()?;
    let repos: Vec<PathBuf> = (1..=MANY).map(|i| dir.join(format!("repo-{i:03}"))).collect();
    let project = t.h.cx.read_entity(e, |e, _| e.project_rows().first().copied()).context("a project")?;

    // Found and filled.
    let d = dir.clone();
    t.app(|_, cx| e.update(cx, |e, cx| e.add_items(project, vec![d.clone()], cx)));
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &d, true, cx)));
    let filled = |t: &mut Trial, repos: &[PathBuf]| {
        t.h.cx.read_entity(e, |e, _| {
            repos.iter().filter(|repo| e.row_badges(repo).branch.as_deref() == Some("main")).count()
        })
    };
    let all = repos.clone();
    let filled_in = t.wait_until(Duration::from_secs(60), move |t| filled(t, &all) == MANY);
    let shown = filled(t, &repos);

    // repo-010 is the most recently active; the rows on screen are around repo-150.
    let active = repos[9].clone();
    let added = git(&active, &["add", "new.txt"]);
    let active_in = wait_summary(t, e, &active, COMMAND_SHOWS, |s| s.staged == 1);
    reveal(t, e, &repos[149]);
    let first: Vec<PathBuf> =
        t.h.cx.read_entity(e, |e, _| e.first_repos()).into_iter().filter(|repo| repo.starts_with(&dir)).collect();
    let swept = sweep(t, e);
    let shot = t.shot("repos-many");
    let runs: Vec<(PathBuf, Option<u64>)> =
        t.h.cx.read_entity(e, |e, _| repos.iter().map(|repo| (repo.clone(), e.status_run(repo))).collect());
    let run = |repo: &PathBuf| runs.iter().find(|(r, _)| r == repo).and_then(|(_, run)| *run);
    let rest: Vec<&PathBuf> = repos.iter().filter(|repo| !first.contains(repo)).collect();
    let last_first = first.iter().map(&run).max().flatten();
    let first_rest = rest.iter().map(|repo| run(repo)).min().flatten();
    let next = rest
        .iter()
        .min_by_key(|repo| run(repo))
        .map(|repo| repo.file_name().unwrap_or_default().to_string_lossy().to_string());
    let all_ran = runs.iter().all(|(_, run)| run.is_some());
    let name = |repo: &PathBuf| repo.file_name().unwrap_or_default().to_string_lossy().to_string();

    let d = dir.clone();
    t.app(|_, cx| e.update(cx, |e, cx| e.remove_item(project, &d, cx)));
    let gone = repos[0].clone();
    t.wait_until(Duration::from_secs(5), move |t| !t.h.cx.read_entity(e, |e, _| e.tracked_repos().contains(&gone)));
    std::fs::remove_dir_all(&dir)?;
    t.check_shot(
        "repos.many",
        AREA,
        "200 repositories are found and every row filled; scrolled to repo-150, a full sweep starts the repositories on screen first, then repo-010, the most recently active",
        Some(
            filled_in.is_some()
                && shown == MANY
                && added
                && active_in.is_some()
                && swept.is_some()
                && first.contains(&repos[149])
                && !first.contains(&active)
                && all_ran
                && last_first.zip(first_rest).is_some_and(|(last, next)| last < next)
                && next.as_deref() == Some("repo-010"),
        ),
        json!({"filled_ms": ms_opt(filled_in), "rows_filled": shown, "on_screen": first.iter().map(name).collect::<Vec<_>>(),
               "last_on_screen_run": last_first, "first_other_run": first_rest, "first_other": next, "sweep_ms": ms_opt(swept),
               "note": "not timed: the headless window draws at every effect flush (about 41 ms a status result in debug); stalls are checked by hand"}),
        shot,
    );
    Ok(())
}

/// A repository inside a listed repository, which no search enters, is
/// tracked once its parent's listing shows it, and its collapsed row
/// draws its branch and counts with no file watch of its own.
fn nested(t: &mut Trial, e: &Entity<ProjectsPanel>, parent: &Path) -> anyhow::Result<()> {
    let project = t.h.cx.read_entity(e, |e, _| e.project_rows().first().copied()).context("a project")?;
    let p = parent.to_path_buf();
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &p, true, cx)));
    let e2 = e.clone();
    t.wait_until(Duration::from_secs(10), move |t| !t.h.cx.read_entity(&e2, |e, _| e.is_loading() || e.is_git_busy()));
    let (_, git_dirs_before) = t.h.cx.read_entity(e, |e, _| e.watch_needs());

    // Made outside, then renamed in: the parent's listing sees one change.
    let stage = t.out.join("nested-stage");
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)?;
    let made = git(&stage, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(stage.join("new.txt"), "new\n")?;
    let nested = parent.join("nested");
    std::fs::rename(&stage, &nested)?;
    let tracked_in = wait_summary(t, e, &nested, COMMAND_SHOWS, |s| s.untracked == 1);
    reveal(t, e, &nested);
    let drawn = drawn(t, e, &nested);
    let (_, git_dirs_after) = t.h.cx.read_entity(e, |e, _| e.watch_needs());

    std::fs::remove_dir_all(&nested)?;
    let gone = nested.clone();
    t.wait_until(Duration::from_secs(10), move |t| !t.h.cx.read_entity(e, |e, _| e.tracked_repos().contains(&gone)));
    let untracked = !t.h.cx.read_entity(e, |e, _| e.tracked_repos().contains(&nested));
    let p = parent.to_path_buf();
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &p, false, cx)));
    t.check(
        "repos.nested",
        AREA,
        "A repository made inside the expanded sandbox repository is tracked from the sandbox's listing; its collapsed row draws main and ?1, and it adds no Git watch",
        Some(
            made && tracked_in.is_some()
                && drawn.as_ref().is_some_and(|d| d.branch == Some(("main".into(), false)) && d.counts == ["?1"])
                && git_dirs_after == git_dirs_before
                && untracked,
        ),
        json!({"tracked_ms": ms_opt(tracked_in), "drawn": show_drawn(drawn.as_ref()), "git_dirs_before": git_dirs_before,
               "git_dirs_after": git_dirs_after, "untracked_after_removal": untracked}),
    );
    Ok(())
}

/// Every fixture repository is tracked with nothing expanded, the bare
/// one is not, and each reads as the fixture made it.
fn found(t: &mut Trial, e: &Entity<ProjectsPanel>, root: &Path, repos: [&PathBuf; 4]) {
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
               "repo-001": show(s1.as_ref()), "sandbox": show(sc.as_ref()), "deep": show(sd.as_ref()), "clone": show(sk.as_ref())}),
    );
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
               "after_add": show(after_add.as_ref()), "after_commit": show(after_commit.as_ref())}),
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
               "after_commit": show(after_commit.as_ref()), "after_unset": show(after_unset.as_ref())}),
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
        json!({"sweep_ms": ms_opt(swept), "deep": show(after.as_ref()), "found_new_repo": found_later,
               "watched_before": watched_before, "watched_after": watched_after, "listed_dirs": dirs, "git_dirs": git_dirs}),
    );
    std::fs::remove_dir_all(&later)?;
    Ok(())
}

/// An `exclude` entry, after Reload settings, keeps its repository off
/// every row from the next sweep; taking it out brings it back.
fn exclude(t: &mut Trial, e: &Entity<ProjectsPanel>, root: &Path, deep: &Path, clean: &Path) -> anyhow::Result<()> {
    // work/ holds the deep repository; sandbox is a repository the root's
    // listing shows directly.
    let excluded = [root.join("work"), clean.to_path_buf()];
    let (previous, reloaded) = use_settings(t, "settings.jsonc", &json!({"discovery": {"exclude": excluded}}))?;
    let tracked_before_sweep = t.h.cx.read_entity(e, |e, _| e.tracked_repos().contains(&deep.to_path_buf()));
    let swept = sweep(t, e);
    let off = |t: &mut Trial, repo: &Path| {
        t.h.cx.read_entity(e, |e, _| {
            !e.tracked_repos().contains(&repo.to_path_buf())
                && e.repo_summary(repo).is_none()
                && e.row_badges(repo) == RowBadges::default()
        })
    };
    let (deep_off, clean_off) = (off(t, deep), off(t, clean));
    restore_settings(t, previous);
    sweep(t, e);
    let back =
        t.h.cx.read_entity(e, |e, _| [deep, clean].iter().all(|repo| e.tracked_repos().contains(&repo.to_path_buf())));
    t.check(
        "repos.exclude",
        AREA,
        "discovery.exclude naming work/ and sandbox, after Reload settings, keeps the deep repository and sandbox, which sits directly in the project folder, off every row by the next sweep; without it, the following sweep tracks both again",
        Some(reloaded && swept.is_some() && deep_off && clean_off && back),
        json!({"reloaded": reloaded, "deep_tracked_until_sweep": tracked_before_sweep, "deep_off": deep_off,
               "sandbox_off": clean_off, "tracked_without_exclude": back, "sweep_ms": ms_opt(swept)}),
    );
    Ok(())
}
