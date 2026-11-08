//! MARKDOWN/FILES: byte-exact saves, Preview of unsaved edits, Diff mode,
//! open time of the long document.

use std::{path::Path, process::Command, time::{Duration, Instant}};

use gpui_kit::*;
use anyhow::Context as _;
use scryne::{
    panels::{FilePanel, PanelKind, file::FileMode},
    workspace::PanelEntity,
};
use serde_json::json;

use crate::harness::*;

const AREA: &str = "files";

fn set_mode(t: &mut Trial, panel: &Entity<FilePanel>, mode: FileMode) {
    t.app(|window, cx| panel.update(cx, |p, cx| p.set_mode(mode, window, cx)));
}

fn save(t: &mut Trial, panel: &Entity<FilePanel>) -> anyhow::Result<()> {
    let doc = t.h.cx.read_entity(panel, |p, _| p.document().cloned().expect("a document"));
    t.app(|_, cx| doc.update(cx, |d, cx| d.save(cx)))
}

/// Unedited save, then "X⏎" typed at the start, Preview check, save.
fn round_trip(t: &mut Trial, rel: &str, label: &str) -> anyhow::Result<()> {
    let path = t.root.join(rel);
    let original = std::fs::read(&path)?;
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let (key, panel) = t.open_file(&path)?;
    t.settle(200);
    let format = t.app(|_, cx| {
        let f = panel.read(cx).document().expect("a document").read(cx).format();
        format!("{:?}", f)
    });
    save(t, &panel)?;
    let unedited = std::fs::read(&path)?;
    t.check(
        &format!("files.{label}-unedited"),
        AREA,
        &format!("{rel}: open and save unedited -> byte-identical"),
        Some(unedited == original),
        json!({"bytes": original.len(), "identical": unedited == original, "format": format}),
    );

    set_mode(t, &panel, FileMode::Source);
    t.focus_key(&key);
    t.settle(150);
    t.key("ctrl-home")?;
    t.type_text("X\n")?;
    t.settle(100);
    let doc = t.h.cx.read_entity(&panel, |p, _| p.document().cloned().expect("a document"));
    let dirty = t.h.cx.read_entity(&doc, |d, _| d.is_dirty());

    // Preview renders the unsaved buffer.
    set_mode(t, &panel, FileMode::Preview);
    let p2 = panel.clone();
    let current = t.wait_until(Duration::from_secs(3), move |t| t.app(|_, cx| p2.read(cx).preview_is_current(cx)));
    let pshot = t.shot(&format!("files-{label}-preview-unsaved"));
    if label == "crlf" {
        t.check_shot(
            "files.preview-unsaved",
            AREA,
            "Preview reflects the unsaved edit (preview revision == buffer revision while dirty)",
            Some(current.is_some() && dirty),
            json!({"dirty": dirty, "preview_current_ms": ms_opt(current)}),
            pshot,
        );
    }

    save(t, &panel)?;
    let saved = std::fs::read(&path)?;
    let (bom, body) = match original.strip_prefix(b"\xEF\xBB\xBF".as_slice()) {
        Some(rest) => (b"\xEF\xBB\xBF".to_vec(), rest.to_vec()),
        None => (Vec::new(), original.clone()),
    };
    let crlf = original.windows(2).any(|w| w == b"\r\n");
    let eol: &[u8] = if crlf { b"\r\n" } else { b"\n" };
    let expected = [bom.as_slice(), b"X", eol, body.as_slice()].concat();
    let bare_lf = saved.iter().enumerate().filter(|(i, b)| **b == b'\n' && (*i == 0 || saved[i - 1] != b'\r')).count();
    t.check(
        &format!("files.{label}-edited"),
        AREA,
        &format!("{rel}: edit then save -> line endings, BOM and final-newline state preserved (exact expected bytes)"),
        Some(saved == expected),
        json!({
            "crlf": crlf, "bom": !bom.is_empty(),
            "final_newline_before": original.ends_with(b"\n"), "final_newline_after": saved.ends_with(b"\n"),
            "bare_lf_after": bare_lf, "exact": saved == expected, "len": [original.len(), saved.len()],
        }),
    );
    Ok(())
}

pub fn files(t: &mut Trial) -> anyhow::Result<()> {
    if let Err(e) = round_trip(t, "docs/crlf.md", "crlf") {
        t.check("files.crlf-edited", AREA, "CRLF round trip", Some(false), json!({"error": format!("{e:#}")}));
    }
    if let Err(e) = round_trip(t, "docs/no-trailing-newline.md", "no-final-newline") {
        t.check("files.no-final-newline-edited", AREA, "No-final-newline round trip", Some(false), json!({"error": format!("{e:#}")}));
    }

    // --- Diff mode on the modified README of the Git repo.
    let readme = t.root.join("repo-001/README.md");
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let (key, panel) = t.open_file(&readme)?;
    t.focus_key(&key);
    set_mode(t, &panel, FileMode::Diff);
    let p2 = panel.clone();
    let diff_ms = t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&p2, |p, _| p.diff_stats().is_some()));
    t.settle(100);
    let mode = t.h.cx.read_entity(&panel, |p, _| p.mode());
    let stats = t.h.cx.read_entity(&panel, |p, _| p.diff_stats());
    let numstat = numstat(&t.root.join("repo-001"), "README.md");
    let agrees = numstat.is_some_and(|(a, d)| a + d > 0 && stats == Some((a as usize, d as usize)));
    let shot = t.shot("files-diff-repo-001-readme");
    t.check_shot(
        "files.diff",
        AREA,
        "Diff mode on repo-001/README.md shows the uncommitted modification: the panel's +/- counts equal git diff --numstat",
        Some(mode == FileMode::Diff && agrees),
        json!({"mode": format!("{mode:?}"), "panel_added_deleted": stats, "git_numstat_added_deleted": numstat,
               "diff_ready_ms": ms_opt(diff_ms)}),
        shot,
    );

    // --- Open time of the ~2000-line document.
    t.focus_key(&agent);
    let start = Instant::now();
    let (lkey, lpanel) = t.open_file(&t.root.join("docs/long.md"))?;
    let opened = start.elapsed();
    let w = t.w;
    let _ = t.h.cx.update_window(w, |_, window, _| window.refresh());
    t.h.cx.run_until_parked();
    let _ = t.h.cx.capture_screenshot(w);
    let first_frame = start.elapsed();
    let (lines, load) = t.app(|_, cx| {
        let d = lpanel.read(cx).document().expect("a document").read(cx);
        (d.text(cx).lines().count(), d.load_time())
    });
    t.focus_key(&lkey);
    set_mode(t, &lpanel, FileMode::Source);
    let start = Instant::now();
    t.settle(1);
    let source_frame = start.elapsed();
    let shot = t.shot("files-long-open");
    t.check_shot(
        "files.open-long",
        AREA,
        "Open time of the ~2000-line Markdown document (debug build, headless)",
        Some(lines >= 1900),
        json!({"lines": lines, "document_load_ms": ms(load), "open_file_ms": ms(opened),
               "first_frame_ms": ms(first_frame), "switch_to_source_frame_ms": ms(source_frame)}),
        shot,
    );

    if let Err(e) = deleted_then_saved(t) {
        t.check("files.deleted-clean-save", AREA, "Deleted clean file, then save", Some(false), json!({"error": format!("{e:#}")}));
    }
    if let Err(e) = unseen_change_then_saved(t) {
        t.check("files.save-unseen-change", AREA, "External write, then save", Some(false), json!({"error": format!("{e:#}")}));
    }
    if let Err(e) = image(t) {
        t.check("files.image", AREA, "An image opens in an image tab", Some(false), json!({"error": format!("{e:#}")}));
    }
    Ok(())
}

/// A PNG opens in an image tab that draws it, opening it again focuses that
/// tab, a layout reload brings it back, and a rewrite on disk shows when
/// the tab is shown again.
fn image(t: &mut Trial) -> anyhow::Result<()> {
    let path = t.root.join("docs/red.png");
    let write = |rgb: [u8; 3]| image::RgbImage::from_pixel(96, 96, image::Rgb(rgb)).save(&path);
    write([230, 20, 20])?;
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let files_before = t.file_count();
    let opened = t.with_ws(|ws, window, cx| ws.open_any_file(&path, window, cx)).context("open the PNG")?;
    let PanelEntity::Image(panel) = opened else {
        anyhow::bail!("the PNG opened as {opened:?}");
    };
    t.settle(400);
    let key = format!("file:{}", path.canonicalize()?.display());
    let info = t.panel(&key);
    let kind_is_file = info.as_ref().is_some_and(|i| i.kind == PanelKind::File);
    let focused = t.focused_key().as_deref() == Some(key.as_str());
    // The red pixels' count and box (left, top, right, bottom) as fractions
    // of the window.
    let red = |t: &mut Trial| -> anyhow::Result<(usize, [f32; 4])> {
        let w = t.w;
        let shot = t.h.cx.capture_screenshot(w)?;
        let (mut count, mut b) = (0, [u32::MAX, u32::MAX, 0, 0]);
        for (x, y, p) in shot.enumerate_pixels() {
            if p[0] > 200 && p[1] < 60 && p[2] < 60 {
                count += 1;
                b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
        let (sw, sh) = (shot.width() as f32, shot.height() as f32);
        Ok((count, [b[0] as f32 / sw, b[1] as f32 / sh, b[2] as f32 / sw, b[3] as f32 / sh]))
    };
    let (red_pixels, red_box) = red(t)?;
    // Square (not clipped) and centred in the main area, above its footer
    // and the bottom area (which starts about two thirds down).
    let (box_w, box_h) = ((red_box[2] - red_box[0]) * WINDOW.0, (red_box[3] - red_box[1]) * WINDOW.1);
    let placed = (box_w - box_h).abs() < 3. && (red_box[1] + red_box[3]) / 2. < 0.5;
    let shot = t.shot("files-image");

    // Wider than the area: scaled down whole, keeping its shape.
    let wide = t.root.join("docs/wide.png");
    image::RgbImage::from_pixel(4000, 400, image::Rgb([230, 20, 20])).save(&wide)?;
    let wide_panel = t.with_ws(|ws, window, cx| ws.open_any_file(&wide, window, cx)).context("open the wide PNG")?;
    t.settle(400);
    let (_, wide_box) = red(t)?;
    let ratio = (wide_box[2] - wide_box[0]) * WINDOW.0 / ((wide_box[3] - wide_box[1]) * WINDOW.1);
    let wide_fits = (ratio - 10.).abs() < 0.3 && wide_box[0] > 0.2 && wide_box[2] < 1.;
    if let PanelEntity::Image(wide_panel) = wide_panel {
        let ws = t.ws.clone();
        t.app(|window, cx| {
            let area = ws.read(cx).dock_area().clone();
            area.update(cx, |a, cx| a.remove_panel(wide_panel, window, cx));
        });
        t.settle(100);
    }
    std::fs::remove_file(&wide)?;

    t.focus_key(&agent);
    t.with_ws(|ws, window, cx| ws.open_any_file(&path, window, cx));
    t.settle(100);
    let one_tab = t.file_count() == files_before + 1 && t.focused_key().as_deref() == Some(key.as_str());

    let json = t.read(|ws, cx| ws.layout_json(cx));
    t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx))?;
    t.settle(400);
    let restored = matches!(t.panel(&key).map(|i| i.entity), Some(PanelEntity::Image(_)));

    // Rewritten blue on disk: shown once its tab is shown again.
    let panel = match t.panel(&key).map(|i| i.entity) {
        Some(PanelEntity::Image(panel)) => panel,
        _ => panel,
    };
    let before = t.h.cx.read_entity(&panel, |p, _| p.image().ok().map(|i| i.bytes().to_vec()));
    std::thread::sleep(Duration::from_millis(20));
    write([20, 20, 230])?;
    t.focus_key(&agent);
    t.focus_key(&key);
    t.settle(400);
    let after = t.h.cx.read_entity(&panel, |p, _| p.image().ok().map(|i| i.bytes().to_vec()));
    let reloaded = before.is_some() && after.is_some() && before != after;
    let (red_after, _) = red(t)?;

    t.check_shot(
        "files.image",
        AREA,
        "A PNG opens in a focused image tab (a file tab) that draws it whole, centred above its footer, and scales a wider one down to fit, keeping its shape; opening it again focuses that tab; a layout reload brings it back; a rewrite on disk shows when the tab is shown again",
        Some(kind_is_file && focused && red_pixels > 1000 && placed && wide_fits && one_tab && restored && reloaded && red_after < red_pixels / 10),
        json!({"kind_is_file": kind_is_file, "focused": focused, "red_pixels": red_pixels, "red_box": red_box, "placed": placed, "wide_box": wide_box, "wide_ratio": ratio, "wide_fits": wide_fits, "one_tab": one_tab,
               "restored_after_reload": restored, "reloaded_after_rewrite": reloaded, "red_pixels_after_rewrite": red_after}),
        shot,
    );
    let ws = t.ws.clone();
    t.app(|window, cx| {
        let area = ws.read(cx).dock_area().clone();
        area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
    });
    t.settle(100);
    std::fs::remove_file(&path)?;
    Ok(())
}

/// Close a file panel opened by a check, so the restart section sees the
/// same structure as before it.
fn close_panel(t: &mut Trial, panel: &Entity<FilePanel>) {
    let ws = t.ws.clone();
    let panel = panel.clone();
    t.app(|window, cx| {
        let area = ws.read(cx).dock_area().clone();
        area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
    });
    t.settle(100);
}

/// A clean (unedited) file is deleted on disk; the 1 s poll marks it
/// deleted; ctrl-s writes the full original back (not the empty "disk" state).
fn deleted_then_saved(t: &mut Trial) -> anyhow::Result<()> {
    let path = t.root.join("docs/deleted-then-saved.md");
    let original = b"# Deleted then saved\r\n\r\nThis file is removed on disk while open and clean.\r\n".to_vec();
    std::fs::write(&path, &original)?;
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let (key, panel) = t.open_file(&path)?;
    t.settle(100);
    let doc = t.h.cx.read_entity(&panel, |p, _| p.document().cloned().expect("a document"));
    std::fs::remove_file(&path)?;
    let d2 = doc.clone();
    let seen = t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&d2, |d, _| d.is_deleted()));
    let banner = t.h.cx.read_entity(&doc, |d, _| d.conflict().is_some_and(|c| c.disk_text.is_none()));
    let shot = t.shot("files-deleted-banner");
    t.focus_key(&key);
    t.key("ctrl-s")?;
    t.settle(100);
    let saved = std::fs::read(&path).ok();
    let (deleted_after, dirty) = t.h.cx.read_entity(&doc, |d, _| (d.is_deleted(), d.is_dirty()));
    t.check_shot(
        "files.deleted-clean-save",
        AREA,
        "A clean open file deleted on disk shows the deleted banner; ctrl-s then recreates it byte-exact (full original content)",
        Some(seen.is_some() && banner && saved.as_deref() == Some(original.as_slice()) && !deleted_after && !dirty),
        json!({"deleted_seen_ms": ms_opt(seen), "deleted_banner": banner,
               "bytes": [original.len(), saved.as_ref().map(Vec::len)], "exact": saved.as_deref() == Some(original.as_slice()),
               "deleted_after_save": deleted_after}),
        shot,
    );
    close_panel(t, &panel);
    Ok(())
}

/// An edited file is rewritten on disk and saved before the poll sees it:
/// the save raises the conflict and writes nothing.
fn unseen_change_then_saved(t: &mut Trial) -> anyhow::Result<()> {
    let path = t.root.join("docs/unseen-change.md");
    std::fs::write(&path, "mine\n")?;
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let (key, panel) = t.open_file(&path)?;
    set_mode(t, &panel, FileMode::Source);
    t.focus_key(&key);
    t.settle(100);
    t.key("ctrl-end")?;
    t.type_text("x")?;
    t.settle(50);
    let external = b"theirs, written by another program\n";
    std::fs::write(&path, external)?;
    t.key("ctrl-s")?;
    t.settle(50);
    let on_disk = std::fs::read(&path)?;
    let doc = t.h.cx.read_entity(&panel, |p, _| p.document().cloned().expect("a document"));
    let (conflict, dirty) = t.h.cx.read_entity(&doc, |d, _| (d.conflict().and_then(|c| c.disk_text.clone()), d.is_dirty()));
    let shot = t.shot("files-unseen-change-conflict");
    t.check_shot(
        "files.save-unseen-change",
        AREA,
        "Saving right after an external write the poll has not seen yet raises the conflict and leaves the external bytes on disk",
        Some(on_disk == external && conflict.as_deref() == Some("theirs, written by another program\n") && dirty),
        json!({"external_kept": on_disk == external, "conflict_disk_text": conflict, "still_dirty": dirty}),
        shot,
    );
    // Leave nothing dirty behind for the restart section.
    t.app(|window, cx| doc.update(cx, |d, cx| d.reload_from_disk(window, cx)))?;
    close_panel(t, &panel);
    Ok(())
}

/// Fold rows on screen in the Diff, by the first source pair each one hides
/// (gpui-kit gives each fold row an `("expand", pair)` button).
fn fold_rows(t: &mut Trial) -> Vec<usize> {
    let mut folds: Vec<usize> = t
        .elements()
        .iter()
        .filter_map(|e| last_id(e).strip_prefix("NamedInteger(\"expand\", ")?.strip_suffix(')')?.parse().ok())
        .collect();
    folds.sort();
    folds
}

/// DIFF: a one-line change in a 500-line file shows in context with fold
/// rows; the Whole file and Side by side switches, and both kept on save.
pub fn diff_context(t: &mut Trial) -> anyhow::Result<()> {
    let repo = t.out.join("diff-context");
    let _ = std::fs::remove_dir_all(&repo);
    std::fs::create_dir_all(&repo)?;
    let path = repo.join("long.txt");
    let lines: Vec<String> = (1..=500).map(|n| format!("line {n}")).collect();
    std::fs::write(&path, lines.join("\n") + "\n")?;
    let git = |args: &[&str]| {
        Command::new("git")
            .args(["-c", "user.name=trial", "-c", "user.email=trial@example.com", "-c", "commit.gpgsign=false", "-C"])
            .arg(&repo)
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    anyhow::ensure!(git(&["init", "-q"]) && git(&["add", "."]) && git(&["commit", "-qm", "init"]), "git setup failed");
    let mut changed = lines.clone();
    changed[249] = "line 250, changed".into();
    std::fs::write(&path, changed.join("\n") + "\n")?;

    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let (key, panel) = t.open_file(&path)?;
    t.focus_key(&key);
    set_mode(t, &panel, FileMode::Diff);
    let p2 = panel.clone();
    t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&p2, |p, _| p.diff_stats().is_some()));
    t.settle(100);
    let stats = t.h.cx.read_entity(&panel, |p, _| p.diff_stats());
    let folds = fold_rows(t);
    let shot = t.shot("diff-context-folds");
    // Pairs 0..246 and 253..500 fold: line 250 (pair 249) keeps 3 lines either side.
    t.check_shot(
        "diff.context-folds",
        AREA,
        "A one-line change in a 500-line file shows with 3 unchanged lines either side and two fold rows; the counts are +1 -1",
        Some(stats == Some((1, 1)) && folds == [0, 253]),
        json!({"panel_added_deleted": stats, "fold_rows_at_pair": folds}),
        shot,
    );

    t.app(|_, cx| panel.update(cx, |p, cx| p.set_diff_whole_file(true, cx)));
    t.settle(100);
    let folds = fold_rows(t);
    let shot = t.shot("diff-context-whole-file");
    t.check_shot(
        "diff.whole-file",
        AREA,
        "Whole file shows every unchanged line: no fold rows",
        Some(folds.is_empty()),
        json!({"fold_rows_at_pair": folds}),
        shot,
    );

    t.app(|_, cx| panel.update(cx, |p, cx| p.set_diff_side_by_side(true, cx)));
    t.settle(100);
    let mode = t.app(|_, cx| panel.read(cx).diff_state().map(|s| format!("{:?}", s.read(cx).mode())));
    let shot = t.shot("diff-context-side-by-side");
    t.check_shot(
        "diff.side-by-side",
        AREA,
        "Side by side shows the old and new versions in two columns",
        Some(mode.as_deref() == Some("Split")),
        json!({"diff_mode": mode}),
        shot,
    );

    let before = t.app(|_, cx| panel.read(cx).diff_state().map(|s| s.entity_id().as_u64()));
    save(t, &panel)?;
    let p2 = panel.clone();
    let refreshed = t.wait_until(Duration::from_secs(5), move |t| {
        t.app(|_, cx| {
            let p = p2.read(cx);
            p.diff_stats().is_some() && p.diff_state().map(|s| s.entity_id().as_u64()) != before
        })
    });
    t.settle(100);
    let switches = t.h.cx.read_entity(&panel, |p, _| p.diff_switches());
    let mode = t.app(|_, cx| panel.read(cx).diff_state().map(|s| format!("{:?}", s.read(cx).mode())));
    let folds = fold_rows(t);
    let shot = t.shot("diff-context-after-save");
    t.check_shot(
        "diff.switches-kept",
        AREA,
        "After a save rebuilds the diff, Whole file and Side by side are still on",
        Some(refreshed.is_some() && switches == (true, true) && mode.as_deref() == Some("Split") && folds.is_empty()),
        json!({"refreshed_ms": ms_opt(refreshed), "whole_file_side_by_side": switches, "diff_mode": mode,
               "fold_rows_at_pair": folds}),
        shot,
    );
    close_panel(t, &panel);
    Ok(())
}

fn numstat(repo: &Path, file: &str) -> Option<(u64, u64)> {
    let out = Command::new("git").current_dir(repo).args(["diff", "--numstat", "HEAD", "--", file]).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let mut it = s.split_whitespace();
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}
