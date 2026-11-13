//! Changed files (spec 007): the Projects panel's Changed only view lists
//! every changed file below an open root, with a deleted file as `D`;
//! a shell's new file in an unexpanded repository
//! shows within 5 s; and the view's own collapses leave the normal tree's
//! expansion as it was.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use gpui_kit::{AppContext, Entity};
use scryne::{
    fixture,
    panels::{FilePanel, ProjectsPanel, file::FileMode},
    workspace::{PanelEntity, projects::ProjectId},
};
use serde_json::json;

use crate::harness::{Trial, ms_opt};

const AREA: &str = "changes";
/// Spec R1.3: an edit in a counted repository shows within this.
const EDIT_SHOWS: Duration = Duration::from_secs(5);

fn explorer(t: &mut Trial) -> anyhow::Result<Entity<ProjectsPanel>> {
    t.panels()
        .into_iter()
        .find_map(|p| match p.entity {
            PanelEntity::Explorer(e) => Some(e),
            _ => None,
        })
        .context("projects panel")
}

/// The rows' paths under `root`.
fn shown(t: &mut Trial, e: &Entity<ProjectsPanel>, root: &Path) -> Vec<PathBuf> {
    t.h.cx.read_entity(e, |e, _| e.visible_paths()).into_iter().filter(|path| path.starts_with(root)).collect()
}

fn letter(t: &mut Trial, e: &Entity<ProjectsPanel>, path: &Path) -> Option<&'static str> {
    t.h.cx.read_entity(e, |e, _| e.git_status_letter(path))
}

fn set_changed_only(t: &mut Trial, e: &Entity<ProjectsPanel>, on: bool) {
    t.app(|_, cx| e.update(cx, |e, cx| e.set_changed_only(on, cx)));
    let e = e.clone();
    t.wait_until(Duration::from_secs(20), move |t| !t.h.cx.read_entity(&e, |e, _| e.is_git_busy()));
    t.settle(60);
}

/// Wait up to `max` for `pred`, advancing the simulated clock by the real
/// time that passes: the panel's re-reads run on it.
fn wait_real(t: &mut Trial, max: Duration, mut pred: impl FnMut(&mut Trial) -> bool) -> Option<Duration> {
    let start = Instant::now();
    loop {
        t.h.cx.run_until_parked();
        if pred(t) {
            return Some(start.elapsed());
        }
        if start.elapsed() > max {
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
        t.h.catch_up();
    }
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

fn names(paths: &[PathBuf], root: &Path) -> Vec<String> {
    paths.iter().map(|path| path.strip_prefix(root).unwrap_or(path).display().to_string()).collect()
}

pub fn changes(t: &mut Trial) -> anyhow::Result<()> {
    let e = explorer(t)?;
    // Spec R1.3 holds while the window is focused.
    t.app(|window, _| window.activate_window());
    t.settle(60);
    let root = t.root.clone();
    let project =
        t.h.cx
            .read_entity(&e, |e, _| e.places_holding(&root).first().map(|(project, _)| *project))
            .context("fixture project")?;
    let path = |rel: &str| root.join(rel);
    let (repo1, clean, deep, clone) =
        (path(fixture::GIT_REPO), path(fixture::CLEAN_REPO), path(fixture::DEEP_REPO), path(fixture::CLONE_REPO));
    // The fixture as made: `repos.shell-edit` leaves its file behind.
    let _ = std::fs::remove_file(deep.join("from-shell.txt"));

    // The normal tree as the owner left it: repo-001 and its docs/ open.
    for dir in [root.clone(), repo1.clone(), repo1.join("docs")] {
        t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &dir, true, cx)));
        t.settle(60);
    }
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &root, false, cx)));
    t.settle(60);
    let before = shown(t, &e, &root);

    set_changed_only(t, &e, true);
    root_expansion(t, &e, project, &root, &before);
    list(t, &e, &root, [&repo1, &clean, &deep, &clone])?;
    deleted_row(t, &e, &repo1);
    deleted_diff(t, &e, &repo1);
    renamed(t, &e, &repo1);
    open_in_diff(t, &e, &repo1);
    step(t, &e, &repo1, &deep)?;
    shell_edit(t, &e, &root, &deep);
    new_project(t, &e)?;
    toggle_off(t, &e, project, &root, &repo1, &before);
    Ok(())
}

/// A collapsed root stays collapsed on entry. Activating its row toggles
/// the changed tree without touching the normal tree's expansion.
fn root_expansion(t: &mut Trial, e: &Entity<ProjectsPanel>, project: ProjectId, root: &Path, before: &[PathBuf]) {
    let initially_closed = shown(t, e, root) == before;
    let toggle = |t: &mut Trial| {
        t.app(|window, cx| e.update(cx, |e, cx| e.activate_path(root, window, cx)));
        t.settle(60);
    };
    toggle(t);
    let opened = shown(t, e, root).contains(&root.join(fixture::GIT_REPO).join("src/main/java/App.java"));
    toggle(t);
    let closed_again = shown(t, e, root) == before;
    let normal_closed = !t.h.cx.read_entity(e, |e, _| e.is_expanded_in(project, root));
    t.check(
        "changes.root-expansion",
        AREA,
        "Changed only keeps a collapsed root closed; activating the root opens and closes its changed files without changing normal expansion",
        Some(initially_closed && opened && closed_again && normal_closed),
        json!({"initially_closed": initially_closed, "opened": opened, "closed_again": closed_again, "normal_closed": normal_closed}),
    );
    // Leave it open for the changed-file checks that follow.
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, root, true, cx)));
    t.settle(60);
}

/// Acceptance 2: with the root expanded, Changed only lists repo-001's
/// README.md, App.java and NOTES.md and the deep repository's changes,
/// with the directories leading to them, and nothing from the clean
/// repository or the clone.
fn list(
    t: &mut Trial,
    e: &Entity<ProjectsPanel>,
    root: &Path,
    [repo1, clean, deep, clone]: [&PathBuf; 4],
) -> anyhow::Result<()> {
    let expected: Vec<PathBuf> = vec![
        repo1.join("README.md"),
        repo1.join("src/main/java/App.java"),
        repo1.join("NOTES.md"),
        deep.join("scratch.txt"),
    ];
    let rows = shown(t, e, root);
    let leading: HashSet<PathBuf> = expected
        .iter()
        .flat_map(|file| file.ancestors().skip(1).take_while(|dir| dir.starts_with(root)))
        .map(Path::to_path_buf)
        .collect();
    let all_shown = expected.iter().all(|file| rows.contains(file));
    let extra: Vec<PathBuf> =
        rows.iter().filter(|row| !expected.contains(row) && !leading.contains(*row)).cloned().collect();
    let from_clean = rows.iter().any(|row| row.starts_with(clean) || row.starts_with(clone));
    let letters: Vec<Option<&str>> = expected.iter().map(|file| letter(t, e, file)).collect();
    let saved = t.h.cx.read_entity(e, |e, _| e.saved_view());
    let shot = t.shot("changes-list");
    t.check_shot(
        "changes.list",
        AREA,
        "Changed only lists repo-001's README.md, src/main/java/App.java (M) and NOTES.md (U), and the deep repository's scratch.txt, with the directories leading to them, nothing from sandbox or the clone, and the layout keeps the toggle",
        Some(
            all_shown
                && extra.is_empty()
                && !from_clean
                && letters == [Some("M"), Some("M"), Some("U"), Some("U")]
                && saved.get("changed_only") == Some(&json!(true)),
        ),
        json!({"rows": names(&rows, root), "extra": names(&extra, root), "letters": letters, "saved_changed_only": saved.get("changed_only")}),
        shot,
    );
    Ok(())
}

/// Acceptance 4, the row: a file deleted in repo-001 shows as `D`.
fn deleted_row(t: &mut Trial, e: &Entity<ProjectsPanel>, repo1: &Path) {
    let gone = repo1.join("pom.xml");
    let removed = std::fs::remove_file(&gone).is_ok();
    let e2 = e.clone();
    let g = gone.clone();
    let shown_in = wait_real(t, EDIT_SHOWS, move |t| t.h.cx.read_entity(&e2, |e, _| e.visible_paths().contains(&g)));
    let letter = letter(t, e, &gone);
    t.check(
        "changes.deleted-row",
        AREA,
        "A file deleted in repo-001 has a row marked D in the changed-only view, though it is not on disk",
        Some(removed && shown_in.is_some() && letter == Some("D")),
        json!({"shown_ms": ms_opt(shown_in), "letter": letter}),
    );
}

/// The file panel showing `path`, if one is open.
fn file_panel(t: &mut Trial, path: &Path) -> Option<Entity<FilePanel>> {
    t.panels().into_iter().find_map(|p| match p.entity {
        PanelEntity::File(f) if t.h.cx.read_entity(&f, |f, _| f.path() == path) => Some(f),
        _ => None,
    })
}

/// Activate `path`'s row and wait for its panel's diff to finish.
fn activate(t: &mut Trial, e: &Entity<ProjectsPanel>, path: &Path) -> Option<Entity<FilePanel>> {
    let p = path.to_path_buf();
    let shown = t.app(|window, cx| e.update(cx, |e, cx| e.activate_path(&p, window, cx)));
    t.settle(100);
    let panel = file_panel(t, path).filter(|_| shown)?;
    let f = panel.clone();
    t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&f, |f, _| f.diff_stats().is_some()));
    Some(panel)
}

fn close(t: &mut Trial, panel: &Entity<FilePanel>) {
    let ws = t.ws.clone();
    let panel = panel.clone();
    t.app(|window, cx| {
        let area = ws.read(cx).dock_area().clone();
        area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
    });
    t.settle(100);
}

/// Acceptance 4, the Diff: the deleted file opens as a Diff-only panel with
/// every line removed; restored, it says "No changes" and stays Diff only.
fn deleted_diff(t: &mut Trial, e: &Entity<ProjectsPanel>, repo1: &Path) {
    let gone = repo1.join("pom.xml");
    let lines = git_show_lines(repo1, "pom.xml");
    let panel = activate(t, e, &gone);
    let read = |t: &mut Trial, p: &Entity<FilePanel>| {
        t.h.cx.read_entity(p, |f, _| (f.is_diff_only(), f.mode(), f.diff_stats()))
    };
    let opened = panel.as_ref().map(|p| read(t, p));
    let shot = t.shot("changes-deleted-diff");
    let restored = git(repo1, &["checkout", "--quiet", "--", "pom.xml"]);
    let after = panel.as_ref().map(|p| {
        t.app(|_, cx| p.update(cx, |f, cx| f.refresh_diff(cx)));
        let f = p.clone();
        t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&f, |f, _| f.diff_stats() == Some((0, 0))));
        read(t, p)
    });
    if let Some(p) = &panel {
        close(t, p);
    }
    t.check_shot(
        "changes.deleted-diff",
        AREA,
        "Activating the deleted pom.xml in the changed-only view opens a Diff-only panel with every line removed; restored, it says No changes and stays Diff only",
        Some(
            opened == Some((true, FileMode::Diff, Some((0, lines))))
                && lines > 0
                && restored
                && after == Some((true, FileMode::Diff, Some((0, 0)))),
        ),
        json!({"opened": opened.map(|o| format!("{o:?}")), "head_lines": lines, "after_restore": after.map(|a| format!("{a:?}"))}),
        shot,
    );
}

/// The number of lines of `rel` at HEAD.
fn git_show_lines(repo: &Path, rel: &str) -> usize {
    Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["show", &format!("HEAD:{rel}")])
        .output()
        .map_or(0, |out| String::from_utf8_lossy(&out.stdout).lines().count())
}

/// Acceptance 5: a file renamed with `git mv` and one line changed shows a
/// Diff with one line removed and one added.
fn renamed(t: &mut Trial, e: &Entity<ProjectsPanel>, repo1: &Path) {
    let new = repo1.join("docs/design.md");
    let moved = git(repo1, &["mv", "docs/spec.md", "docs/design.md"]);
    let edited = std::fs::read_to_string(&new)
        .map(|text| {
            let mut lines: Vec<&str> = text.lines().collect();
            lines[0] = "# Renamed and edited";
            lines.join("\n") + "\n"
        })
        .is_ok_and(|text| std::fs::write(&new, text).is_ok());
    let (e2, n) = (e.clone(), new.clone());
    let shown_in = wait_real(t, EDIT_SHOWS, move |t| t.h.cx.read_entity(&e2, |e, _| e.visible_paths().contains(&n)));
    let letter = letter(t, e, &new);
    let panel = activate(t, e, &new);
    let stats = panel.as_ref().and_then(|p| t.h.cx.read_entity(p, |f, _| f.diff_stats()));
    let mode = panel.as_ref().map(|p| t.h.cx.read_entity(p, |f, _| f.mode()));
    if let Some(p) = &panel {
        close(t, p);
    }
    let restored = git(repo1, &["mv", "docs/design.md", "docs/spec.md"])
        && git(repo1, &["checkout", "--quiet", "--", "docs/spec.md"]);
    t.check(
        "changes.rename",
        AREA,
        "docs/spec.md renamed with git mv to docs/design.md, its first line changed, shows as R and opens a Diff with one line removed and one added",
        Some(moved && edited && shown_in.is_some() && letter == Some("R") && stats == Some((1, 1)) && mode == Some(FileMode::Diff) && restored),
        json!({"shown_ms": ms_opt(shown_in), "letter": letter, "stats": stats, "mode": mode.map(|m| format!("{m:?}")), "restored": restored}),
    );
}

/// Acceptance 3: README.md opens in Diff from the changed-only view, and in
/// its usual mode (Preview, for Markdown) from the normal tree.
fn open_in_diff(t: &mut Trial, e: &Entity<ProjectsPanel>, repo1: &Path) {
    let readme = repo1.join("README.md");
    let from_changed = activate(t, e, &readme);
    let changed_mode = from_changed.as_ref().map(|p| t.h.cx.read_entity(p, |f, _| f.mode()));
    if let Some(p) = &from_changed {
        close(t, p);
    }
    set_changed_only(t, e, false);
    let from_tree = activate(t, e, &readme);
    let tree_mode = from_tree.as_ref().map(|p| t.h.cx.read_entity(p, |f, _| f.mode()));
    // An open panel switches to Diff from the changed-only view.
    set_changed_only(t, e, true);
    let (project, root) = t.h.cx.read_entity(e, |e, _| e.places_holding(repo1)[0].clone());
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &root, true, cx)));
    let switched = activate(t, e, &readme).map(|p| t.h.cx.read_entity(&p, |f, _| f.mode()));
    if let Some(p) = &from_tree {
        close(t, p);
    }
    t.check(
        "changes.open-diff",
        AREA,
        "Activating README.md opens it in Diff from the changed-only view and in Preview (its usual mode) from the normal tree; an open panel switches to Diff from the changed-only view",
        Some(changed_mode == Some(FileMode::Diff) && tree_mode == Some(FileMode::Preview) && switched == Some(FileMode::Diff)),
        json!({"changed_only": changed_mode.map(|m| format!("{m:?}")), "normal_tree": tree_mode.map(|m| format!("{m:?}")),
               "switched": switched.map(|m| format!("{m:?}"))}),
    );
}

/// Acceptance 7: a shell writes a new file into the deep repository, whose
/// directories are not expanded; its row appears within 5 s.
fn shell_edit(t: &mut Trial, e: &Entity<ProjectsPanel>, root: &Path, deep: &Path) {
    let file = deep.join("changes-shell.txt");
    let unexpanded = !t.h.cx.read_entity(e, |e, _| e.is_expanded(deep) || e.is_expanded(&root.join("work")));
    // Past the re-read that turning the view on started.
    t.settle(200);
    let wrote = Command::new("sh")
        .arg("-c")
        .arg("echo new > changes-shell.txt")
        .current_dir(deep)
        .status()
        .is_ok_and(|s| s.success());
    let (e2, f) = (e.clone(), file.clone());
    let shown_in = wait_real(t, EDIT_SHOWS + Duration::from_secs(1), move |t| {
        t.h.cx.read_entity(&e2, |e, _| e.visible_paths().contains(&f))
    });
    let removed = std::fs::remove_file(&file).is_ok();
    let (e2, f) = (e.clone(), file.clone());
    let gone_in = wait_real(t, EDIT_SHOWS + Duration::from_secs(1), move |t| {
        !t.h.cx.read_entity(&e2, |e, _| e.visible_paths().contains(&f))
    });
    t.check(
        "changes.shell-edit",
        AREA,
        "A shell's new file in the deep repository, under collapsed directories, appears in the changed-only view within 5 s, and goes once removed",
        Some(unexpanded && wrote && shown_in.is_some_and(|d| d <= EDIT_SHOWS) && removed && gone_in.is_some()),
        json!({"unexpanded": unexpanded, "shown_ms": ms_opt(shown_in), "gone_ms": ms_opt(gone_in)}),
    );
}

/// R2.3: a project made while the view is on shows in it, with no session
/// and no change, until the view goes off; turned on again, it is hidden.
fn new_project(t: &mut Trial, e: &Entity<ProjectsPanel>) -> anyhow::Result<()> {
    let dir = t.out.join("changes-new-project");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("plain.txt"), "no repository\n")?;
    let id = t.with_ws(|ws, window, cx| ws.create_project("made-in-view", vec![dir.clone()], None, window, cx));
    t.settle(100);
    let listed = |t: &mut Trial| t.h.cx.read_entity(e, |e, _| e.project_rows().contains(&id));
    let shown_new = listed(t);
    set_changed_only(t, e, false);
    let shown_off = listed(t);
    set_changed_only(t, e, true);
    let hidden_again = !listed(t);
    t.check(
        "changes.new-project-shows",
        AREA,
        "A project made while the view is on shows in it, with no session and no change; after the view goes off and on again it is hidden",
        Some(shown_new && shown_off && hidden_again),
        json!({"shown_when_made": shown_new, "shown_with_view_off": shown_off, "hidden_after_view_on_again": hidden_again}),
    );
    let projects = t.read(|ws, _| ws.projects().clone());
    t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            p.remove(id);
            p.changed(cx);
        });
    });
    t.settle(100);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// Acceptance 8 and R2.6: normal expansion survives changes to both roots
/// and inner directories, and each entry inherits the normal root state.
fn toggle_off(
    t: &mut Trial,
    e: &Entity<ProjectsPanel>,
    project: ProjectId,
    root: &Path,
    repo1: &Path,
    before: &[PathBuf],
) {
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, root, true, cx)));
    let src = repo1.join("src");
    let app = repo1.join("src/main/java/App.java");
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &src, false, cx)));
    t.settle(60);
    let hidden = !shown(t, e, root).contains(&app);
    let normal_src = t.h.cx.read_entity(e, |e, _| e.is_expanded(&src));
    set_changed_only(t, e, false);
    let after = shown(t, e, root);
    let saved = t.h.cx.read_entity(e, |e, _| e.saved_view());
    set_changed_only(t, e, true);
    let root_still_closed = shown(t, e, root) == before;
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, root, true, cx)));
    let open_again = shown(t, e, root).contains(&app);
    set_changed_only(t, e, false);
    // repo-001 and docs/ are still open inside the collapsed fixture folder.
    let root_dir = root.to_path_buf();
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &root_dir, true, cx)));
    t.settle(60);
    let inner_kept = shown(t, e, root).contains(&repo1.join("docs/spec.md"));
    let shot = t.shot("changes-toggle-off");
    set_changed_only(t, e, true);
    let open_root_kept = shown(t, e, root).contains(&app);
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, root, false, cx)));
    set_changed_only(t, e, false);
    let normal_root_kept = shown(t, e, root).contains(&repo1.join("docs/spec.md"));
    t.app(|_, cx| e.update(cx, |e, cx| e.set_expanded_in(project, &root_dir, false, cx)));
    t.settle(60);
    t.check_shot(
        "changes.toggle-off",
        AREA,
        "Changed-only expansion leaves the normal tree alone; re-entry inherits closed or open roots, resets inner paths, and turning it off restores both root and inner expansion",
        Some(
            hidden
                && !normal_src
                && after == before
                && inner_kept
                && saved.get("changed_only") == Some(&json!(false))
                && open_again
                && root_still_closed
                && open_root_kept
                && normal_root_kept,
        ),
        json!({"hidden": hidden, "normal_src_expanded": normal_src, "rows_before": names(before, root), "rows_after": names(&after, root),
               "inner_kept": inner_kept, "open_again": open_again, "root_still_closed": root_still_closed,
               "open_root_kept": open_root_kept, "normal_root_kept": normal_root_kept}),
        shot,
    );
}

fn key_of(path: &Path) -> String {
    format!("file:{}", path.display())
}

/// The path of the file panel holding focus.
fn focused_file(t: &mut Trial) -> Option<PathBuf> {
    t.focused_key()?.strip_prefix("file:").map(PathBuf::from)
}

fn has_neighbour(t: &mut Trial, path: &Path, forward: bool) -> bool {
    t.app(|_, cx| ProjectsPanel::changed_neighbour(path, forward, cx).is_some())
}

/// Acceptance 6 and R4: from README.md's Diff, Previous file twice reaches
/// App.java, the first changed file, and a third does nothing; Next file
/// then walks to the deep repository's scratch.txt, the last, and a
/// further Next does nothing. Stepping shows each file in the preview tab,
/// so App.java's gives way to the next; NOTES.md, edited and so kept, stays,
/// and so does README.md, open before.
fn step(t: &mut Trial, e: &Entity<ProjectsPanel>, repo1: &Path, deep: &Path) -> anyhow::Result<()> {
    let (readme, app, notes, scratch) = (
        repo1.join("README.md"),
        repo1.join("src/main/java/App.java"),
        repo1.join("NOTES.md"),
        deep.join("scratch.txt"),
    );
    let order = t.h.cx.read_entity(e, |e, _| e.changed_files_for(&readme));
    activate(t, e, &readme).context("README.md's panel")?;
    let mut visited = vec![readme.clone()];
    let mut press = |t: &mut Trial, keystroke: &str| -> anyhow::Result<()> {
        let current = visited.last().cloned().unwrap_or_default();
        t.focus_key(&key_of(&current));
        t.key(keystroke)?;
        t.settle(150);
        if let Some(at) = focused_file(t).filter(|at| *at != current) {
            visited.push(at);
        }
        Ok(())
    };
    press(t, "alt-up")?;
    press(t, "alt-up")?;
    let first_disabled = !has_neighbour(t, &app, false);
    press(t, "alt-up")?;
    press(t, "alt-down")?;
    // NOTES.md gets an unsaved edit before Next leaves it.
    let notes_panel = file_panel(t, &notes).context("NOTES.md's panel")?;
    t.app(|window, cx| notes_panel.update(cx, |f, cx| f.set_mode(FileMode::Source, window, cx)));
    t.focus_key(&key_of(&notes));
    t.settle(100);
    t.key("ctrl-end")?;
    t.type_text("x")?;
    let dirty = t.h.cx.read_entity(&notes_panel, |f, cx| f.document().is_some_and(|d| d.read(cx).is_dirty()));
    t.app(|window, cx| notes_panel.update(cx, |f, cx| f.set_mode(FileMode::Diff, window, cx)));
    press(t, "alt-down")?;
    press(t, "alt-down")?;
    let last_disabled = !has_neighbour(t, &scratch, true);
    press(t, "alt-down")?;
    let open: Vec<bool> = [&readme, &app, &notes, &scratch].iter().map(|path| file_panel(t, path).is_some()).collect();
    let shot = t.shot("changes-step");
    // Put things back: NOTES.md's edit dropped, the panels closed.
    if let Some(doc) = t.h.cx.read_entity(&notes_panel, |f, _| f.document().cloned()) {
        t.app(|window, cx| doc.update(cx, |d, cx| d.reload_from_disk(window, cx).is_ok()));
    }
    for path in [&readme, &app, &notes, &scratch] {
        if let Some(panel) = file_panel(t, path) {
            close(t, &panel);
        }
    }
    let expected = [readme.clone(), notes.clone(), app.clone(), notes.clone(), readme.clone(), scratch.clone()];
    let names = |paths: &[PathBuf]| paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>();
    t.check_shot(
        "changes.step",
        AREA,
        "From README.md's Diff, Alt+Up twice reaches App.java and stops there; Alt+Down walks to the deep repository's scratch.txt and stops; App.java's preview gave way to the next file, NOTES.md (edited, so kept) and README.md (open before) stayed",
        Some(
            order == [app.clone(), notes.clone(), readme.clone(), scratch.clone()]
                && visited == expected
                && first_disabled
                && last_disabled
                && dirty
                && open == [true, false, true, true],
        ),
        json!({"order": names(&order), "visited": names(&visited), "previous_none_at_first": first_disabled,
               "next_none_at_last": last_disabled, "notes_dirty": dirty, "open_readme_app_notes_scratch": open}),
        shot,
    );
    Ok(())
}
