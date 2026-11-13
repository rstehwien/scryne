//! TREE: the explorer panel inside the workspace, against the fixture.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::Context as _;
use gpui_kit::component::dock::DockPlacement;
use gpui_kit::{AppContext, Entity};
use scryne::{
    fixture,
    panels::{PanelKind, ProjectsPanel, projects::model::RowKey},
    workspace::PanelEntity,
};
use serde_json::json;

use crate::harness::{Trial, WINDOW, ms, ms_opt};

const AREA: &str = "tree";
/// Explorer row height (`ROW_HEIGHT` in the panel).
const ROW_PX: f32 = 24.;

fn explorer(t: &mut Trial) -> anyhow::Result<(String, Entity<ProjectsPanel>)> {
    let info = t.panels().into_iter().find(|p| p.kind == PanelKind::Explorer).context("explorer panel")?;
    match info.entity {
        PanelEntity::Explorer(e) => Ok((info.key.to_string(), e)),
        _ => unreachable!(),
    }
}

fn read<R>(t: &mut Trial, e: &Entity<ProjectsPanel>, f: impl FnOnce(&ProjectsPanel) -> R) -> R {
    t.h.cx.read_entity(e, |e, _| f(e))
}

fn idle(t: &mut Trial, e: &Entity<ProjectsPanel>, max: Duration) -> Option<Duration> {
    let e = e.clone();
    t.wait_until(max, move |t| !t.h.cx.read_entity(&e, |e, _| e.is_loading()))
}

/// Startup laziness, checked right after the workspace's first frame.
pub fn startup(t: &mut Trial) -> anyhow::Result<()> {
    let (_, e) = explorer(t)?;
    let idle_ms = idle(t, &e, Duration::from_secs(5));
    let listings = read(t, &e, |e| e.listing_count());
    let rows = read(t, &e, |e| e.visible_row_count());
    let watched = read(t, &e, |e| e.watched_count());
    let (dirs, git_dirs) = read(t, &e, |e| e.watch_needs());
    let header_rows = read(t, &e, |e| e.project_rows().len() + e.session_rows().len());
    t.check(
        "tree.watch-count",
        AREA,
        "The explorer watches each listed directory once, plus one Git directory per tracked repository",
        Some(watched == dirs + git_dirs && dirs >= 1),
        json!({"watched": watched, "listed_dirs": dirs, "git_dirs": git_dirs}),
    );
    t.check(
        "tree.startup",
        AREA,
        "First display lists only the fixture folder (1 listing), not the 200 repos",
        // The project's row and its sessions, then the folder's own row, its
        // repos, `docs`, the other repositories' directories and the fixture
        // marker.
        Some(listings == 1 && rows == header_rows + fixture::REPO_COUNT + fixture::MORE_TOP_DIRS + 3),
        json!({"listings": listings, "rows": rows, "project_and_session_rows": header_rows, "idle_ms": ms_opt(idle_ms)}),
    );
    Ok(())
}

pub fn tree(t: &mut Trial) -> anyhow::Result<()> {
    let (ekey, e) = explorer(t)?;
    t.set_dock(DockPlacement::Left, true);
    let root = t.root.clone();

    // --- Expand repo-007, then its 5000-file directory.
    let rows_small = read(t, &e, |e| e.visible_row_count());
    let frame_small = frame_ms(t);
    let before = read(t, &e, |e| e.listing_count());
    let big = root.join(fixture::BIG_DIR);
    let start = Instant::now();
    let parent = big.parent().unwrap().to_path_buf();
    t.app(|_, cx| e.update(cx, |e, cx| e.expand_path(&parent, cx)));
    idle(t, &e, Duration::from_secs(5));
    t.app(|_, cx| e.update(cx, |e, cx| e.expand_path(&big, cx)));
    idle(t, &e, Duration::from_secs(10));
    let expand_ms = ms(start.elapsed());
    let listings = read(t, &e, |e| e.listing_count()) - before;
    let rows = read(t, &e, |e| e.visible_row_count());
    let shot = t.shot("tree-big-dir");
    t.check_shot(
        "tree.expand-big",
        AREA,
        "Expanding repo-007 and its 5000-file directory costs exactly 2 listings",
        Some(listings == 2 && rows > fixture::BIG_DIR_FILES),
        json!({"listings": listings, "visible_items": rows, "ms": expand_ms}),
        shot,
    );
    // The panel records how many rows uniform_list last laid out (the
    // visible range). The explorer is at most the window's height, so the
    // bound is the window height in rows plus a little overscan.
    let rendered = read(t, &e, |e| e.last_rendered_rows());
    let bound = scryne::convert::to_usize((WINDOW.1 / ROW_PX).ceil()) + 4;
    let frame_big = frame_ms(t);
    t.check(
        "tree.virtualized",
        AREA,
        "5000-entry directory renders a bounded number of rows (uniform_list lays out only the visible range)",
        Some(rendered > 0 && rendered <= bound && rows > fixture::BIG_DIR_FILES),
        json!({
            "visible_items": rows, "items_before_expand": rows_small,
            "rendered_row_count": rendered, "bound_rows": bound,
            "frame_ms_202_items": frame_small, "frame_ms_5216_items": frame_big,
            "note": "rendered_row_count is ProjectsPanel::last_rendered_rows (the range uniform_list last asked the panel to build); frame times are wall time of refresh+draw+capture of the whole window",
        }),
    );

    // --- Scroll ~5000 rows down.
    let start = Instant::now();
    t.app(|_, cx| e.update(cx, |e, cx| e.scroll_by_rows(4950, cx)));
    t.settle(30);
    let scroll_ms = ms(start.elapsed());
    let top = read(t, &e, |e| e.scroll_top_row());
    let shot = t.shot("tree-scrolled");
    let rendered_scrolled = read(t, &e, |e| e.last_rendered_rows());
    t.check_shot(
        "tree.scroll",
        AREA,
        "Scrolling ~5000 rows down renders the far rows (top row moves past 4900)",
        Some(top > 4900),
        json!({"top_row": top, "ms_including_frame": scroll_ms, "rendered_row_count": rendered_scrolled}),
        shot,
    );

    // --- Reveal an unlisted file under 4 unlisted ancestors.
    let target = root.join("repo-150/src/main/java/App.java");
    let before = read(t, &e, |e| e.listing_count());
    let start = Instant::now();
    let tp = target.clone();
    t.app(|window, cx| e.update(cx, |e, cx| e.reveal(&tp, window, cx)));
    let e2 = e.clone();
    let tp = target.clone();
    let got = t.wait_until(Duration::from_secs(5), move |t| {
        t.h.cx.read_entity(&e2, |e, _| e.selected_path() == Some(tp.as_path()))
    });
    let reveal_ms = ms(start.elapsed());
    let listed = read(t, &e, |e| e.listing_count()) - before;
    let shot = t.shot("tree-revealed");
    t.check_shot(
        "tree.reveal",
        AREA,
        "Reveal repo-150/src/main/java/App.java lists exactly its 4 unlisted ancestors and selects it",
        Some(got.is_some() && listed == 4),
        json!({"listings": listed, "selected": got.is_some(), "ms": reveal_ms}),
        shot,
    );

    // --- External add / rename (of the selection) / delete.
    let java = root.join("repo-150/src/main/java");
    let added = java.join("Added.java");
    let renamed = java.join("Main.java");
    let vis = |t: &mut Trial, p: &Path| -> bool {
        let p = p.to_path_buf();
        t.h.cx.read_entity(&e, |e, _| e.visible_paths().contains(&p))
    };
    std::fs::write(&added, "class Added {}\n")?;
    let add_ms = wait_path(t, &e, &added, true);
    std::fs::rename(&target, &renamed)?;
    let rn = renamed.clone();
    let e2 = e.clone();
    let rename_ms = t.wait_until(Duration::from_secs(5), move |t| {
        t.h.cx.read_entity(&e2, |e, _| e.visible_paths().contains(&rn) && e.selected_path() == Some(rn.as_path()))
    });
    std::fs::remove_file(&added)?;
    let del_ms = wait_path(t, &e, &added, false);
    t.settle(100);
    let selected = read(t, &e, |e| e.selected_path().map(Path::to_path_buf));
    let still_expanded = read(t, &e, |e| e.is_expanded(&java) && e.is_expanded(&big));
    let old_gone = !vis(t, &target);
    let refreshes = read(t, &e, |e| e.refresh_count());
    let shot = t.shot("tree-external");
    t.check_shot(
        "tree.external",
        AREA,
        "External add, rename (of the selected file) and delete appear; selection follows the rename and is kept; expansion kept",
        Some(add_ms.is_some() && rename_ms.is_some() && del_ms.is_some() && selected.as_deref() == Some(renamed.as_path()) && still_expanded && old_gone),
        json!({"add_ms": ms_opt(add_ms), "rename_ms": ms_opt(rename_ms), "delete_ms": ms_opt(del_ms),
               "selected": selected.map(|p| rel(&root, &p)), "expansion_kept": still_expanded,
               "refreshes": refreshes, "note": "notify watcher, 60 ms gather window; latency granularity ~15 ms (settle step)"}),
        shot,
    );

    // --- Keyboard: Home, Down to the folder and three more, Right.
    t.focus_key(&ekey);
    let before = read(t, &e, |e| e.listing_count());
    t.key("home")?;
    t.settle(20);
    let home = read(t, &e, |e| e.selected_key().cloned());
    let first_project = read(t, &e, |e| e.project_rows().first().copied());
    let root_row = read(t, &e, |e| e.first_row_showing(&root)).unwrap_or(0);
    for _ in 0..root_row + 3 {
        t.key("down")?;
        t.settle(20);
    }
    t.key("right")?;
    t.settle(20);
    idle(t, &e, Duration::from_secs(2));
    let sel = read(t, &e, |e| e.selected_path().map(Path::to_path_buf));
    let repo2 = root.join("repo-002");
    let expanded = read(t, &e, |e| e.is_expanded(&repo2));
    let listed = read(t, &e, |e| e.listing_count()) - before;
    let first_row = read(t, &e, |e| e.visible_paths().first().map(|p| rel(&root, p)));
    t.check(
        "tree.keyboard",
        AREA,
        "Home selects the project's row; Down past its sessions to the fixture folder and three more (docs/, repo-001, repo-002), then Right: selection on repo-002, expanded",
        Some(home.is_some() && home == first_project.map(RowKey::Project) && sel.as_deref() == Some(repo2.as_path()) && expanded),
        json!({"home": format!("{home:?}"), "downs": root_row + 3, "selected": sel.map(|p| rel(&root, &p)), "expanded": expanded,
               "listings": listed, "first_row": first_row}),
    );

    // --- Enter on a file that is already open focuses its panel.
    let open_doc = t.shared.doc_path.clone();
    let doc_key = t.shared.doc_key.clone();
    let docs = root.join("docs");
    t.app(|_, cx| e.update(cx, |e, cx| e.expand_path(&docs, cx)));
    idle(t, &e, Duration::from_secs(2));
    let od = open_doc.clone();
    let selected = t.app(|_, cx| e.update(cx, |e, cx| e.select_path(&od, cx)));
    t.focus_key(&ekey);
    let files_before = t.file_count();
    t.key("enter")?;
    t.settle(250);
    let focused = t.focused_key();
    let files_after = t.file_count();
    t.check(
        "tree.activate",
        AREA,
        "Enter on an already-open file in the explorer focuses the existing panel (no duplicate)",
        Some(selected && focused.as_deref() == Some(doc_key.as_str()) && files_before == files_after),
        json!({"selected_in_tree": selected, "focused": focused, "file_panels_before": files_before, "after": files_after}),
    );

    // --- Hide and show the explorer.
    let before_l = read(t, &e, |e| e.listing_count());
    let rows_before = read(t, &e, |e| e.visible_row_count());
    t.set_dock(DockPlacement::Left, false);
    t.settle(100);
    t.set_dock(DockPlacement::Left, true);
    t.settle(200);
    let after_l = read(t, &e, |e| e.listing_count());
    let rows_after = read(t, &e, |e| e.visible_row_count());
    let kept = read(t, &e, |e| e.is_expanded(&java) && e.is_expanded(&big) && e.is_expanded(&repo2));
    let same_entity = explorer(t).is_ok_and(|(_, e2)| e2 == e);
    let shot = t.shot("tree-hide-show");
    t.check_shot(
        "tree.hide-show",
        AREA,
        "Hide and show the explorer: expansion kept, 0 relistings",
        Some(after_l == before_l && rows_before == rows_after && kept && same_entity),
        json!({"relistings": after_l - before_l, "rows": [rows_before, rows_after], "expansion_kept": kept, "same_entity": same_entity}),
        shot,
    );
    Ok(())
}

fn wait_path(t: &mut Trial, e: &Entity<ProjectsPanel>, p: &Path, present: bool) -> Option<Duration> {
    let p: PathBuf = p.to_path_buf();
    let e = e.clone();
    t.wait_until(Duration::from_secs(5), move |t| {
        t.h.cx.read_entity(&e, |e, _| e.visible_paths().contains(&p) == present)
    })
}

fn frame_ms(t: &mut Trial) -> f64 {
    let start = Instant::now();
    let w = t.w;
    let _ = t.h.cx.update_window(w, |_, window, _| window.refresh());
    t.h.cx.run_until_parked();
    let _ = t.h.cx.capture_screenshot(w);
    ms(start.elapsed())
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).display().to_string()
}
