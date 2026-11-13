//! MARKDOWN/FILES: byte-exact saves, Preview of unsaved edits, Diff mode,
//! open time of the long document.

use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use anyhow::Context as _;
use gpui_kit::{AppContext, Entity, SharedString};
use scryne::{
    documents::Documents,
    panels::{
        AssetPanel, FilePanel, PanelKind,
        asset::Launch,
        file::FileMode,
        route::{AssetReason, Media},
    },
    workspace::PanelEntity,
};
use serde_json::json;

use crate::harness::{Trial, WINDOW, last_id, ms, ms_opt};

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
        format!("{f:?}")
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
        t.check(
            "files.no-final-newline-edited",
            AREA,
            "No-final-newline round trip",
            Some(false),
            json!({"error": format!("{e:#}")}),
        );
    }

    // --- Diff mode on the modified README of the Git repo.
    let readme = t.root.join("repo-001/README.md");
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let (key, panel) = t.open_file(&readme)?;
    t.focus_key(&key);
    set_mode(t, &panel, FileMode::Diff);
    let p2 = panel.clone();
    let diff_ms =
        t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&p2, |p, _| p.diff_stats().is_some()));
    t.settle(100);
    let mode = t.h.cx.read_entity(&panel, |p, _| p.mode());
    let stats = t.h.cx.read_entity(&panel, |p, _| p.diff_stats());
    let numstat = numstat(&t.root.join("repo-001"), "README.md");
    let agrees =
        numstat.is_some_and(|(a, d)| a + d > 0 && stats == usize::try_from(a).ok().zip(usize::try_from(d).ok()));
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
        t.check(
            "files.deleted-clean-save",
            AREA,
            "Deleted clean file, then save",
            Some(false),
            json!({"error": format!("{e:#}")}),
        );
    }
    if let Err(e) = unseen_change_then_saved(t) {
        t.check(
            "files.save-unseen-change",
            AREA,
            "External write, then save",
            Some(false),
            json!({"error": format!("{e:#}")}),
        );
    }
    if let Err(e) = image(t) {
        t.check("files.image", AREA, "An image opens in an image tab", Some(false), json!({"error": format!("{e:#}")}));
    }
    if let Err(e) = routing(t) {
        t.check("files.route-binary", AREA, "File routing", Some(false), json!({"error": format!("{e:#}")}));
    }
    Ok(())
}

/// The asset panel showing `path`, if that is what shows it.
fn asset_panel(t: &mut Trial, path: &Path) -> Option<Entity<AssetPanel>> {
    let path = path.to_path_buf();
    t.panels().into_iter().find_map(|info| match info.entity {
        PanelEntity::Asset(panel) if t.h.cx.read_entity(&panel, |p, _| *p.path() == path) => Some(panel),
        _ => None,
    })
}

fn close_key(t: &mut Trial, key: &str) {
    let key = SharedString::from(key.to_string());
    t.with_ws(|ws, window, cx| ws.close_tabs(&[key], window, cx));
    t.settle(100);
}

fn has_document(t: &mut Trial, path: &Path) -> bool {
    let path = path.to_path_buf();
    t.app(|_, cx| Documents::global(cx).read(cx).get(&path).is_some())
}

/// A fake opener in `dir` that writes its argument count and arguments,
/// one per line, to `log`; or fails with a message when `log` is `None`.
fn fake_opener(dir: &Path, name: &str, log: Option<&Path>) -> anyhow::Result<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt as _;
    let program = dir.join(name);
    let script = match log {
        Some(log) => format!("#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" > '{}'\n", log.display()),
        None => "#!/bin/sh\necho 'no application is registered for this file' >&2\nexit 4\n".into(),
    };
    std::fs::write(&program, script)?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    Ok(program)
}

/// Spec 009 R2.2-R2.3, R4.3-R4.4: binaries, media, missing and unreadable
/// files open in the asset panel (never the editor or a text diff), keep
/// one tab per path, survive a layout reload and retry into their own
/// surface; Open in default app hands the literal path to the opener,
/// reports a failure, and leaves an unsaved buffer unsaved.
fn routing(t: &mut Trial) -> anyhow::Result<()> {
    let dir = t.out.join("scratch/routing");
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    let blend = dir.join("scene with 'quotes' \"and\" $(touch pwned); & `id`.blend");
    std::fs::write(&blend, b"BLENDER-v300\0\0\x8c\x01binary")?;
    let video = dir.join("clip.mp4");
    std::fs::write(&video, b"\0\0\0\x18ftypmp42")?;
    let html = dir.join("page.html");
    std::fs::write(&html, "<!doctype html><title>Page</title>\n")?;
    let missing = dir.join("later.txt");
    let locked = dir.join("locked.txt");
    std::fs::write(&locked, "secret\n")?;
    let log = dir.join("opener.log");
    let good = fake_opener(&dir, "opener-ok", Some(&log))?;
    let bad = fake_opener(&dir, "opener-fails", None)?;
    t.settle(100);
    let agent = t.shared.agent_key.clone();

    // --- A binary: the asset panel, once, with no text document; Diff
    // shows the same panel, not a text diff; a layout reload restores it.
    t.focus_key(&agent);
    let files_before = t.file_count();
    let opened = t.with_ws(|ws, window, cx| ws.open_any_file(&blend, window, cx));
    t.settle(200);
    let key = format!("file:{}", blend.display());
    let binary_asset = matches!(opened, Some(PanelEntity::Asset(_)));
    let reason = asset_panel(t, &blend).map(|p| t.h.cx.read_entity(&p, |p, _| p.reason().clone()));
    let focused = t.focused_key().as_deref() == Some(key.as_str());
    let kind_is_file = t.panel(&key).is_some_and(|i| i.kind == PanelKind::File);
    t.focus_key(&agent);
    t.with_ws(|ws, window, cx| ws.open_any_file(&blend, window, cx));
    t.with_ws(|ws, window, cx| ws.open_diff(&blend, window, cx));
    t.settle(100);
    let one_tab = t.file_count() == files_before + 1 && t.focused_key().as_deref() == Some(key.as_str());
    let no_document = !has_document(t, &blend);
    let shot = t.shot("files-route-binary");
    let json = t.read(|ws, cx| ws.layout_json(cx));
    t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx))?;
    t.settle(300);
    let restored = matches!(t.panel(&key).map(|i| i.entity), Some(PanelEntity::Asset(_)));
    t.check_shot(
        "files.route-binary",
        AREA,
        "A binary .blend (name with spaces, quotes and shell metacharacters) opens in a focused asset tab (a file tab) with no text document; opening it again or in Diff focuses that one tab; a layout reload restores it",
        Some(binary_asset && reason == Some(AssetReason::Binary) && focused && kind_is_file && one_tab && no_document && restored),
        json!({"asset": binary_asset, "reason": format!("{reason:?}"), "focused": focused, "kind_is_file": kind_is_file,
               "one_tab": one_tab, "no_document": no_document, "restored_after_reload": restored}),
        shot,
    );

    // --- Media waits for its player in the asset panel; HTML keeps its
    // editable source; text and images keep their panels (files.image).
    t.focus_key(&agent);
    let media = t.with_ws(|ws, window, cx| ws.open_diff(&video, window, cx));
    t.settle(100);
    let media_reason = match &media {
        Some(PanelEntity::Asset(p)) => Some(t.h.cx.read_entity(p, |p, _| p.reason().clone())),
        _ => None,
    };
    let media_no_document = !has_document(t, &video);
    // HTML's Source (its page opens in the browser: browser.html-*).
    let page = t.with_ws(|ws, window, cx| ws.open_source(&html, window, cx));
    t.settle(100);
    let html_source = match &page {
        Some(p) => t.h.cx.read_entity(p, |p, _| p.mode() == FileMode::Source && p.document().is_some()),
        _ => false,
    };
    t.check(
        "files.route-media-html",
        AREA,
        "An .mp4 asked for in Diff opens in the asset panel as video, with no text document; an .html file's Source opens its editable source",
        Some(media_reason == Some(AssetReason::Media(Media::Video)) && media_no_document && html_source),
        json!({"media_reason": format!("{media_reason:?}"), "media_no_document": media_no_document, "html_source": html_source}),
    );
    close_key(t, &format!("file:{}", video.display()));
    close_key(t, &format!("file:{}", html.display()));

    // --- Missing, then created: Retry puts the editor in the same tab.
    // Unreadable, then readable: the same.
    t.focus_key(&agent);
    t.with_ws(|ws, window, cx| ws.open_any_file(&missing, window, cx));
    t.settle(100);
    let missing_reason =
        asset_panel(t, &missing).map(|p| t.h.cx.read_entity(&p, |p, _| (p.reason().clone(), p.can_retry())));
    let missing_key = format!("file:{}", missing.display());
    let group = t.panel(&missing_key).map(|i| i.group);
    // Still missing: the panel says so and stays.
    if let Some(panel) = asset_panel(t, &missing) {
        t.app(|window, cx| panel.update(cx, |p, cx| p.retry(window, cx)));
        t.settle(100);
    }
    let still_asset = asset_panel(t, &missing).is_some();
    std::fs::write(&missing, "now here\n")?;
    if let Some(panel) = asset_panel(t, &missing) {
        t.app(|window, cx| panel.update(cx, |p, cx| p.retry(window, cx)));
        t.settle(200);
    }
    let after = t.panel(&missing_key);
    let became_editor = matches!(after.as_ref().map(|i| &i.entity), Some(PanelEntity::File(_)));
    let same_group = after.as_ref().map(|i| i.group) == group;
    let tabs_for_missing = t.panels().iter().filter(|i| i.key.as_ref() == missing_key).count();

    let mut unreadable_reason = None;
    let mut unlocked_editor = false;
    let root = Command::new("id").arg("-u").output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "0");
    if !root {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000))?;
        t.focus_key(&agent);
        t.with_ws(|ws, window, cx| ws.open_any_file(&locked, window, cx));
        t.settle(100);
        unreadable_reason = asset_panel(t, &locked).map(|p| t.h.cx.read_entity(&p, |p, _| p.reason().clone()));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644))?;
        if let Some(panel) = asset_panel(t, &locked) {
            t.app(|window, cx| panel.update(cx, |p, cx| p.retry(window, cx)));
            t.settle(200);
        }
        unlocked_editor =
            matches!(t.panel(&format!("file:{}", locked.display())).map(|i| i.entity), Some(PanelEntity::File(_)));
    }
    let unreadable_ok =
        matches!(unreadable_reason, Some(AssetReason::Unreadable(ref err)) if err.contains("ermission"));
    t.check(
        "files.route-missing-retry",
        AREA,
        "A missing file opens in the asset panel with Retry; Retry while still missing keeps it; once written, Retry replaces it with the editor in the same group, one tab. An unreadable file (mode 000) does the same once readable",
        Some(
            missing_reason == Some((AssetReason::Missing, true)) && still_asset && became_editor && same_group && tabs_for_missing == 1
                && (root || (unreadable_ok && unlocked_editor)),
        ),
        json!({"missing": format!("{missing_reason:?}"), "still_asset_while_missing": still_asset, "became_editor": became_editor,
               "same_group": same_group, "tabs": tabs_for_missing, "unreadable": format!("{unreadable_reason:?}"),
               "unlocked_editor": unlocked_editor, "skipped_unreadable_as_root": root}),
    );
    close_key(t, &missing_key);
    close_key(t, &format!("file:{}", locked.display()));

    // --- Open in default app: the literal path reaches the opener as one
    // argument; a failing opener is reported in the panel.
    t.app(|_, cx| scryne::external::set_opener(good.clone(), cx));
    let Some(panel) = asset_panel(t, &blend) else { anyhow::bail!("the .blend tab is gone") };
    t.app(|window, cx| panel.update(cx, |p, cx| p.open_externally(window, cx)));
    let p2 = panel.clone();
    let opened_ms =
        t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&p2, |p, _| *p.launch() == Launch::Opened));
    let args = std::fs::read_to_string(&log).unwrap_or_default();
    let literal = args == format!("1\n{}\n", blend.display());
    let no_injection = !dir.join("pwned").exists() && !Path::new("pwned").exists();
    t.app(|_, cx| scryne::external::set_opener(bad.clone(), cx));
    t.app(|window, cx| panel.update(cx, |p, cx| p.open_externally(window, cx)));
    let p2 = panel.clone();
    t.wait_until(Duration::from_secs(5), move |t| {
        t.h.cx.read_entity(&p2, |p, _| matches!(p.launch(), Launch::Failed(_)))
    });
    let failure = t.h.cx.read_entity(&panel, |p, _| p.launch().clone());
    let reported = matches!(&failure, Launch::Failed(err) if err.contains("no application is registered"));
    let shot = t.shot("files-open-externally-failed");

    // An unsaved text buffer: the saved file opens; the buffer stays dirty
    // and unsaved.
    t.app(|_, cx| scryne::external::set_opener(good.clone(), cx));
    std::fs::write(&missing, "saved text\n")?;
    t.focus_key(&agent);
    let (text_key, text_panel) = t.open_file(&missing)?;
    t.focus_key(&text_key);
    set_mode(t, &text_panel, FileMode::Source);
    t.settle(100);
    t.key("ctrl-home")?;
    t.type_text("unsaved ")?;
    t.settle(100);
    let unsaved_notice = t.app(|_, cx| scryne::external::has_unsaved_edits(&missing, cx));
    let _ = std::fs::remove_file(&log);
    let task = t.app(|window, cx| scryne::external::open(missing.clone(), window, cx));
    let log2 = log.clone();
    t.wait_until(Duration::from_secs(5), move |_| log2.exists());
    t.settle(100);
    drop(task);
    let saved_path_opened = std::fs::read_to_string(&log).unwrap_or_default() == format!("1\n{}\n", missing.display());
    let disk_unchanged = std::fs::read_to_string(&missing)? == "saved text\n";
    let doc = t.h.cx.read_entity(&text_panel, |p, _| p.document().cloned().expect("a document"));
    let still_dirty = t.h.cx.read_entity(&doc, |d, _| d.is_dirty());
    t.check_shot(
        "files.open-externally",
        AREA,
        "Open in default app passes the literal .blend path (spaces, quotes, $(...), ;, &, backticks) as the one argument to the opener, runs no shell, shows Opened; a failing opener's message shows in the panel; for a dirty text buffer the saved file is opened, the unsaved-edits notice applies, the file on disk and the buffer stay as they were",
        Some(opened_ms.is_some() && literal && no_injection && reported && unsaved_notice && saved_path_opened && disk_unchanged && still_dirty),
        json!({"opened_ms": ms_opt(opened_ms), "args": args, "literal": literal, "no_injection": no_injection,
               "failure": format!("{failure:?}"), "reported": reported, "unsaved_notice": unsaved_notice,
               "saved_path_opened": saved_path_opened, "disk_unchanged": disk_unchanged, "buffer_still_dirty": still_dirty}),
        shot,
    );
    // Discard the edit so closing asks nothing.
    t.app(|window, cx| doc.update(cx, |d, cx| d.reload_from_disk(window, cx)))?;
    let text_key = text_key.clone();
    close_key(t, &text_key);
    t.app(|_, cx| scryne::documents::Documents::global(cx).update(cx, |docs, cx| _ = docs.close(&missing, cx)));
    close_key(t, &key);
    t.settle(100);
    _ = std::fs::remove_dir_all(&dir);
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
    let placed = (box_w - box_h).abs() < 3. && f32::midpoint(red_box[1], red_box[3]) < 0.5;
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
    let (conflict, dirty) =
        t.h.cx.read_entity(&doc, |d, _| (d.conflict().and_then(|c| c.disk_text.clone()), d.is_dirty()));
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
    folds.sort_unstable();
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
