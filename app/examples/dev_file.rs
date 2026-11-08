//! Dev check for documents and the file panel (Source / Preview / Diff).
//!
//! `cargo run --features trial --example dev_file` writes sample files under
//! trial-output/dev/files, drives a FilePanel inside a DockArea headlessly,
//! asserts the document invariants (dirty state, rebuild keeps the buffer,
//! byte-exact save, external reload / conflict, deletion, save-time disk
//! check, poll/save race, Diff counts), and saves screenshots to
//! trial-output/dev/file-*.png.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use anyhow::{Context as _, ensure};
use gpui_kit::component::dock::{BasePanel as _, DockArea, DockLayout, DockSkin, PanelInfo, panel_handle};
use gpui_kit::*;
use scryne::{
    documents::{Documents, SaveConflict},
    headless::Headless,
    panels::{
        FilePanel,
        file::{FileMode, ShowDiff, ShowPreview, ShowSource},
    },
};

const OUT: &str = "trial-output/dev";

fn main() -> anyhow::Result<()> {
    let files = std::fs::canonicalize(".")?.join(OUT).join("files");
    write_samples(&files)?;

    let mut h = Headless::new();
    let size = size(px(1180.), px(780.));

    // --- Markdown: preview first, then source, typing, preview of the unsaved edit.
    let notes = files.join("notes.md");
    let (window, dock, panel) = open_in_dock(&mut h, size, &notes)?;
    let w: AnyWindowHandle = window.into();
    h.settle(w, Duration::from_millis(600));
    ensure!(
        h.cx.read_entity(&panel, |p, _| p.mode()) == FileMode::Preview,
        "markdown opens in preview"
    );
    shot(&mut h, w, "file-md-preview")?;

    h.update(w, |window, cx| window.dispatch_action(Box::new(ShowSource), cx))?;
    h.settle(w, Duration::from_millis(300));
    ensure!(
        h.cx.read_entity(&panel, |p, _| p.mode()) == FileMode::Source,
        "ctrl-1 / ShowSource"
    );
    shot(&mut h, w, "file-md-source")?;

    // Type through the real key path: the editor is focused after ShowSource.
    type_text(&mut h, w, "Typed headlessly. ")?;
    let doc = h.cx.read_entity(&panel, |p, _| p.document().cloned().expect("a document"));
    let (dirty, text) = h.cx.read_entity(&doc, |d, cx| (d.is_dirty(), d.text(cx)));
    ensure!(dirty, "typing marks the document dirty");
    ensure!(
        text.starts_with("Typed headlessly. "),
        "typed text at cursor: {:?}",
        &text[..40.min(text.len())]
    );
    h.key(w, "ctrl-2")?;
    h.settle(w, Duration::from_millis(400));
    ensure!(
        h.cx.read_entity(&panel, |p, cx| p.preview_is_current(cx)),
        "preview shows the unsaved edit"
    );
    shot(&mut h, w, "file-md-preview-dirty")?;

    // --- Drop the panel and rebuild it from dump(): same buffer, still dirty.
    let info = h.cx.read_entity(&panel, |p, cx| p.dump(cx).info);
    let PanelInfo::Panel(json) = info else {
        anyhow::bail!("dump is not panel info")
    };
    println!("dump: {json}");
    drop(panel);
    let rebuilt = h.update(w, |window, cx| {
        let panel = FilePanel::restore(&json, window, cx).context("restore")?;
        let layout = DockLayout::tabs().panel_view(panel_handle(panel.clone()), cx);
        dock.update(cx, |d, cx| d.set_center(layout, window, cx));
        // The old panel took focus with it; the dock focuses a panel on activation in the app.
        let focus = panel.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        anyhow::Ok(panel)
    })??;
    h.settle(w, Duration::from_millis(300));
    let doc2 = h.cx.read_entity(&rebuilt, |p, _| p.document().cloned().expect("a document"));
    ensure!(doc2 == doc, "restore reattaches to the same Document");
    let (dirty, text2) = h.cx.read_entity(&doc2, |d, cx| (d.is_dirty(), d.text(cx)));
    ensure!(dirty && text2 == text, "unsaved text and dirty flag survive a rebuild");
    ensure!(
        h.cx.read_entity(&rebuilt, |p, _| p.mode()) == FileMode::Preview,
        "mode restored from dump"
    );
    h.key(w, "ctrl-1")?;
    h.settle(w, Duration::from_millis(100));
    let focused = h.update(w, |window, cx| {
        doc2.read(cx).editor().read(cx).focus_handle(cx).is_focused(window)
    })?;
    let mode = h.cx.read_entity(&rebuilt, |p, _| p.mode());
    println!("after ctrl-1: mode {mode:?}, editor focused {focused}");
    // Undo history lives in the buffer too: undo the typing, then redo it.
    h.key(w, "ctrl-z")?;
    let undone = h.cx.read_entity(&doc2, |d, cx| d.text(cx));
    ensure!(undone != text2, "undo works after a rebuild");
    h.key(w, "ctrl-y")?;
    h.settle(w, Duration::from_millis(200));
    ensure!(
        h.cx.read_entity(&doc2, |d, cx| d.text(cx)) == text2,
        "redo restores the edit"
    );
    shot(&mut h, w, "file-md-rebuilt-dirty")?;
    println!("rebuild: same document, dirty={dirty}, undo history kept");

    // --- Save (ctrl-s) and compare bytes.
    h.key(w, "ctrl-s")?;
    let on_disk = std::fs::read_to_string(&notes)?;
    ensure!(on_disk.starts_with("Typed headlessly. "), "ctrl-s saved");
    ensure!(!h.cx.read_entity(&doc2, |d, _| d.is_dirty()), "clean after save");

    // --- External change while clean: silent reload.
    std::fs::write(&notes, on_disk.replace("Typed headlessly. ", "Changed on disk. "))?;
    h.settle(w, Duration::from_millis(1300));
    let reloaded = h.cx.read_entity(&doc2, |d, cx| d.text(cx));
    ensure!(
        reloaded.starts_with("Changed on disk. "),
        "clean buffer reloads silently"
    );
    // --- External change while dirty: conflict banner, buffer kept.
    h.key(w, "ctrl-home")?;
    type_text(&mut h, w, "Mine. ")?;
    std::fs::write(&notes, "# Rewritten elsewhere\n")?;
    h.settle(w, Duration::from_millis(1300));
    let (conflict, mine) = h.cx.read_entity(&doc2, |d, cx| (d.conflict().is_some(), d.text(cx)));
    ensure!(
        conflict && mine.starts_with("Mine. "),
        "dirty buffer kept, conflict raised: conflict={conflict} text={:?}",
        &mine[..30.min(mine.len())]
    );
    shot(&mut h, w, "file-md-conflict")?;
    println!("disk: clean reload ok, dirty conflict ok");

    // --- Deleted on disk while clean: the save recreates the original bytes
    // (not the empty "deleted" stamp).
    let gone = files.join("deleted.txt");
    let gone_bytes = std::fs::read(&gone)?;
    let (gw, _, gpanel) = open_in_dock(&mut h, size, &gone)?;
    let gw: AnyWindowHandle = gw.into();
    h.settle(gw, Duration::from_millis(200));
    let gdoc = h.cx.read_entity(&gpanel, |p, _| p.document().cloned().expect("a document"));
    std::fs::remove_file(&gone)?;
    h.settle(gw, Duration::from_millis(1300));
    let (deleted, banner) = h.cx.read_entity(&gdoc, |d, _| {
        (d.is_deleted(), d.conflict().is_some_and(|c| c.disk_text.is_none()))
    });
    ensure!(deleted && banner, "poll sees the deletion: deleted={deleted} banner={banner}");
    shot(&mut h, gw, "file-deleted")?;
    h.update(gw, |_, cx| gdoc.update(cx, |d, cx| d.save(cx)))??;
    ensure!(std::fs::read(&gone)? == gone_bytes, "save after a deletion recreates the full original");
    ensure!(
        h.cx.read_entity(&gdoc, |d, _| !d.is_deleted() && d.conflict().is_none()),
        "recreating clears the deleted state"
    );
    // Deleted again and saved before the poll noticed: the save raises the
    // conflict and writes nothing; saving again (the banner was shown) recreates.
    std::fs::remove_file(&gone)?;
    let first = h.update(gw, |_, cx| gdoc.update(cx, |d, cx| d.save(cx)))?;
    ensure!(
        first.as_ref().is_err_and(|e| e.is::<SaveConflict>()) && !gone.exists(),
        "save finds an unseen deletion: {first:?}"
    );
    h.update(gw, |_, cx| gdoc.update(cx, |d, cx| d.save(cx)))??;
    ensure!(std::fs::read(&gone)? == gone_bytes, "second save recreates the original");
    // Deleted, then recreated empty by someone else: no longer deleted, and
    // the clean buffer follows the (empty) file.
    std::fs::remove_file(&gone)?;
    h.settle(gw, Duration::from_millis(1300));
    ensure!(h.cx.read_entity(&gdoc, |d, _| d.is_deleted()), "deleted again");
    std::fs::write(&gone, b"")?;
    h.settle(gw, Duration::from_millis(1300));
    let (deleted, conflict, text) =
        h.cx.read_entity(&gdoc, |d, cx| (d.is_deleted(), d.conflict().is_some(), d.text(cx)));
    ensure!(
        !deleted && !conflict && text.is_empty(),
        "recreated empty: deleted={deleted} conflict={conflict} text={text:?}"
    );
    println!("disk: deleted -> save recreates original; unseen deletion -> conflict; recreated empty -> reload");

    // --- Conflict, undo back to the saved text, save: writes the buffer's own
    // encoding (CRLF original), not the external bytes.
    let kpath = files.join("conflict-crlf.txt");
    let kbytes = std::fs::read(&kpath)?;
    let (kw, _, kpanel) = open_in_dock(&mut h, size, &kpath)?;
    let kw: AnyWindowHandle = kw.into();
    h.settle(kw, Duration::from_millis(200));
    let kdoc = h.cx.read_entity(&kpanel, |p, _| p.document().cloned().expect("a document"));
    type_text(&mut h, kw, "Z")?;
    ensure!(h.cx.read_entity(&kdoc, |d, _| d.is_dirty()), "typed into conflict-crlf.txt");
    std::fs::write(&kpath, b"external\n")?;
    h.settle(kw, Duration::from_millis(1300));
    let disk_text = h.cx.read_entity(&kdoc, |d, _| d.conflict().and_then(|c| c.disk_text.clone()));
    ensure!(disk_text.as_deref() == Some("external\n"), "conflict raised: {disk_text:?}");
    h.key(kw, "ctrl-z")?;
    h.settle(kw, Duration::from_millis(100));
    ensure!(!h.cx.read_entity(&kdoc, |d, _| d.is_dirty()), "undo back to the saved text");
    h.update(kw, |_, cx| kdoc.update(cx, |d, cx| d.save(cx)))??;
    let saved = std::fs::read(&kpath)?;
    ensure!(
        saved == kbytes,
        "conflict + undo + save writes the original encoding: {:?}",
        String::from_utf8_lossy(&saved)
    );

    // --- A change the poll has not seen yet: save raises a conflict instead of
    // overwriting; "Save mine" (force_save) overwrites on purpose.
    type_text(&mut h, kw, "Y")?;
    std::fs::write(&kpath, b"sneaky\n")?;
    h.update(kw, |_, cx| kpanel.update(cx, |p, cx| p.save(cx)))?;
    let conflict = h.cx.read_entity(&kdoc, |d, _| d.conflict().is_some());
    ensure!(
        std::fs::read(&kpath)? == b"sneaky\n" && conflict,
        "save stats first and raises a conflict (conflict={conflict})"
    );
    h.settle(kw, Duration::from_millis(100));
    shot(&mut h, kw, "file-save-conflict")?;
    h.update(kw, |_, cx| kpanel.update(cx, |p, cx| p.force_save(cx)))?;
    let (dirty, conflict) = h.cx.read_entity(&kdoc, |d, _| (d.is_dirty(), d.conflict().is_some()));
    ensure!(
        std::fs::read(&kpath)? == b"Yone\r\ntwo\r\n" && !dirty && !conflict,
        "forced save overwrites with the buffer's encoding"
    );

    // --- Poll/save race: a probe snapshotted before a save sees Scryne's own
    // bytes; it must not reload (or raise a conflict).
    type_text(&mut h, kw, "W")?;
    let revision = h.cx.update(|cx| {
        Documents::check_disk(cx).detach();
        kdoc.update(cx, |d, cx| d.save(cx))?;
        anyhow::Ok(kdoc.read(cx).revision())
    })?;
    h.settle(kw, Duration::from_millis(100));
    let (after, dirty, conflict) =
        h.cx.read_entity(&kdoc, |d, _| (d.revision(), d.is_dirty(), d.conflict().is_some()));
    ensure!(
        after == revision && !dirty && !conflict,
        "stale probe dropped: revision {revision} -> {after}, dirty={dirty}, conflict={conflict}"
    );
    println!("disk: conflict+undo+save, save-time conflict, forced save, poll/save race ok");

    // --- Byte-exact round trip: BOM + CRLF + no final newline.
    let crlf = files.join("bom-crlf.txt");
    let original = std::fs::read(&crlf)?;
    let (cw, _, cpanel) = open_in_dock(&mut h, size, &crlf)?;
    let cw: AnyWindowHandle = cw.into();
    h.settle(cw, Duration::from_millis(200));
    let cdoc = h.cx.read_entity(&cpanel, |p, _| p.document().cloned().expect("a document"));
    h.update(cw, |_, cx| cdoc.update(cx, |d, cx| d.save(cx)))??;
    ensure!(std::fs::read(&crlf)? == original, "unedited save is byte-identical");
    let (pf, ef) = h.update(cw, |window, cx| {
        (
            cpanel.read(cx).focus_handle(cx).is_focused(window),
            cdoc.read(cx).editor().read(cx).focus_handle(cx).is_focused(window),
        )
    })?;
    println!("crlf window: panel focused {pf}, editor focused {ef}");
    type_text(&mut h, cw, "X")?;
    h.key(cw, "enter")?;
    h.update(cw, |_, cx| cdoc.update(cx, |d, cx| d.save(cx)))??;
    let expected = [b"\xEF\xBB\xBF".as_slice(), b"X\r\nalpha\r\nbeta\r\ngamma"].concat();
    let saved = std::fs::read(&crlf)?;
    ensure!(
        saved == expected,
        "edited save keeps BOM/CRLF/no final newline: {:?}",
        String::from_utf8_lossy(&saved)
    );
    shot(&mut h, cw, "file-crlf-source")?;
    println!("bytes: BOM+CRLF+no-final-newline round trip exact (unedited and edited)");

    // --- Rust source, and a large Markdown document.
    let (rw, _, _) = open_in_dock(&mut h, size, &files.join("main.rs"))?;
    let rw: AnyWindowHandle = rw.into();
    h.settle(rw, Duration::from_millis(300));
    shot(&mut h, rw, "file-rust-source")?;

    let long = files.join("long.md");
    let started = Instant::now();
    let (lw, _, lpanel) = open_in_dock(&mut h, size, &long)?;
    let lw: AnyWindowHandle = lw.into();
    let opened = started.elapsed();
    h.settle(lw, Duration::from_millis(50));
    let first_frame = started.elapsed();
    let ldoc = h.cx.read_entity(&lpanel, |p, _| p.document().cloned().expect("a document"));
    let load = h.cx.read_entity(&ldoc, |d, _| d.load_time());
    h.settle(lw, Duration::from_millis(500));
    shot(&mut h, lw, "file-long-preview")?;
    h.key(lw, "ctrl-1")?;
    let started = Instant::now();
    h.settle(lw, Duration::from_millis(1));
    let source_frame = started.elapsed();
    // Jump to the end and time the frame (a scroll across the whole buffer).
    let started = Instant::now();
    h.key(lw, "ctrl-end")?;
    h.settle(lw, Duration::from_millis(1));
    let end_frame = started.elapsed();
    h.settle(lw, Duration::from_millis(800));
    shot(&mut h, lw, "file-long-source-end")?;
    let mut scroll_frames = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        h.key(lw, "pageup")?;
        h.settle(lw, Duration::from_millis(1));
        scroll_frames.push(started.elapsed());
    }
    scroll_frames.sort();
    let lines = h.cx.read_entity(&ldoc, |d, cx| d.text(cx).lines().count());
    println!(
        "large: {lines} lines; load {load:?}, panel open {opened:?}, first frame {first_frame:?}, \
         source frame {source_frame:?}, ctrl-end frame {end_frame:?}, pageup median {:?} max {:?}",
        scroll_frames[scroll_frames.len() / 2],
        scroll_frames.last().copied().unwrap_or_default()
    );

    // --- Diff: modified tracked file, untracked file, not a repo.
    let repo = files.join("repo");
    let (dw, _, dpanel) = open_in_dock(&mut h, size, &repo.join("README.md"))?;
    let dw: AnyWindowHandle = dw.into();
    h.update(dw, |window, cx| window.dispatch_action(Box::new(ShowDiff), cx))?;
    h.settle(dw, Duration::from_millis(800));
    ensure!(h.cx.read_entity(&dpanel, |p, _| p.mode()) == FileMode::Diff, "ShowDiff");
    let stats = h.cx.read_entity(&dpanel, |p, _| p.diff_stats());
    let numstat = numstat(&repo, "README.md")?;
    ensure!(stats == Some(numstat), "Diff counts {stats:?} match git numstat {numstat:?}");
    // Refreshing replaces the DiffState (and its one observer).
    for _ in 0..3 {
        // Not `h.update`: that runs the (blocking) git job to completion.
        h.cx.update(|cx| dpanel.update(cx, |p, cx| p.refresh_diff(cx)));
        ensure!(h.cx.read_entity(&dpanel, |p, _| p.diff_stats()).is_none(), "no counts while running");
        h.settle(dw, Duration::from_millis(400));
    }
    ensure!(h.cx.read_entity(&dpanel, |p, _| p.diff_stats()) == Some(numstat), "counts after refresh");
    println!("diff: +{} -{} (matches git numstat)", numstat.0, numstat.1);
    shot(&mut h, dw, "file-diff-modified")?;
    h.update(dw, |window, cx| window.dispatch_action(Box::new(ShowPreview), cx))?;
    h.settle(dw, Duration::from_millis(300));

    let (uw, _, upanel) = open_in_dock(&mut h, size, &repo.join("docs/new-note.md"))?;
    let uw: AnyWindowHandle = uw.into();
    h.key(uw, "ctrl-3")?;
    h.settle(uw, Duration::from_millis(800));
    let stats = h.cx.read_entity(&upanel, |p, _| p.diff_stats());
    ensure!(stats == Some((5, 0)), "untracked file is all added: {stats:?}");
    shot(&mut h, uw, "file-diff-untracked")?;

    let outside = std::env::temp_dir().join("scryne-dev-file-norepo");
    std::fs::create_dir_all(&outside)?;
    std::fs::write(outside.join("loose.md"), "# Not in a repo\n")?;
    let (nw, _, npanel) = open_in_dock(&mut h, size, &outside.join("loose.md"))?;
    let nw: AnyWindowHandle = nw.into();
    h.key(nw, "ctrl-3")?;
    h.settle(nw, Duration::from_millis(800));
    ensure!(
        h.cx.read_entity(&npanel, |p, _| p.diff_stats()).is_none(),
        "no counts outside a repository"
    );
    ensure!(
        h.cx.read_entity(&npanel, |p, _| p.mode() != FileMode::Diff && !p.diff_available()),
        "outside a repository Diff mode is not offered and ctrl-3 does not enter it"
    );
    shot(&mut h, nw, "file-diff-norepo")?;

    let open_docs = h.cx.update(|cx| Documents::global(cx).read(cx).all().count());
    println!("documents open: {open_docs}");
    println!("dev_file: all checks passed");
    Ok(())
}

fn open_in_dock(
    h: &mut Headless,
    size: Size<Pixels>,
    path: &Path,
) -> anyhow::Result<(
    WindowHandle<gpui_kit::component::Root>,
    Entity<DockArea>,
    Entity<FilePanel>,
)> {
    let path = path.to_path_buf();
    let mut out = None;
    let window = h.open(size, |window, cx| {
        let (dock, _skin) = DockSkin::dock_area("dev-file", Some(1), window, cx);
        let panel = FilePanel::open(path, window, cx).expect("open file panel");
        let layout = DockLayout::tabs().panel_view(panel_handle(panel.clone()), cx);
        dock.update(cx, |d, cx| d.set_center(layout, window, cx));
        let focus = panel.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        out = Some((dock.clone(), panel));
        dock
    })?;
    let (dock, panel) = out.context("window build did not run")?;
    Ok((window, dock, panel))
}

fn shot(h: &mut Headless, window: AnyWindowHandle, name: &str) -> anyhow::Result<()> {
    let path = format!("{OUT}/{name}.png");
    h.screenshot(window, &path)?;
    println!("saved {path}");
    Ok(())
}

/// Type `text` through the window's key dispatch, one keystroke per character.
fn type_text(h: &mut Headless, window: AnyWindowHandle, text: &'static str) -> anyhow::Result<()> {
    for (ix, ch) in text.char_indices() {
        let key: &'static str = match ch {
            ' ' => "space",
            _ => &text[ix..ix + ch.len_utf8()],
        };
        h.key(window, key)?;
    }
    h.settle(window, Duration::from_millis(20));
    Ok(())
}

fn write_samples(dir: &Path) -> anyhow::Result<()> {
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir.join("img"))?;
    std::fs::write(dir.join("notes.md"), NOTES)?;
    write_png(&dir.join("img/layout.png"))?;
    std::fs::write(dir.join("bom-crlf.txt"), b"\xEF\xBB\xBFalpha\r\nbeta\r\ngamma")?;
    std::fs::write(dir.join("deleted.txt"), b"keep me\nsecond line\n")?;
    std::fs::write(dir.join("conflict-crlf.txt"), b"one\r\ntwo\r\n")?;
    std::fs::write(dir.join("main.rs"), RUST)?;
    std::fs::write(dir.join("long.md"), long_markdown(2400))?;

    let repo = dir.join("repo");
    std::fs::create_dir_all(repo.join("docs"))?;
    std::fs::write(repo.join("README.md"), REPO_README)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    git(&repo, &["add", "README.md"])?;
    git(
        &repo,
        &[
            "-c",
            "user.name=Dev",
            "-c",
            "user.email=dev@example.invalid",
            "commit",
            "-q",
            "-m",
            "init",
        ],
    )?;
    std::fs::write(
        repo.join("README.md"),
        REPO_README
            .replace(
                "Terminals survive panel moves.",
                "Terminals survive panel moves, hides and layout reloads.",
            )
            .replace(
                "- Diff view\n",
                "- Diff view (git CLI, background task)\n- Conflict banner\n",
            ),
    )?;
    std::fs::write(
        repo.join("docs/new-note.md"),
        "# New note\n\nNot committed yet.\n\n> Decision: keep it.\n",
    )?;
    Ok(())
}

/// `git diff --numstat HEAD` for one file, as (added, deleted).
fn numstat(repo: &Path, file: &str) -> anyhow::Result<(usize, usize)> {
    let out = Command::new("git")
        .current_dir(repo)
        .args(["diff", "--numstat", "HEAD", "--", file])
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut it = text.split_whitespace();
    let mut next = || -> anyhow::Result<usize> { Ok(it.next().context("numstat output")?.parse()?) };
    Ok((next()?, next()?))
}

fn git(dir: &Path, args: &[&str]) -> anyhow::Result<()> {
    let status = Command::new("git").current_dir(dir).args(args).status()?;
    ensure!(status.success(), "git {args:?} failed");
    Ok(())
}

/// A small diagram-like PNG so the preview has a real local image to resolve.
fn write_png(path: &PathBuf) -> anyhow::Result<()> {
    let (w, h) = (560u32, 180u32);
    let img = image::RgbaImage::from_fn(w, h, |x, y| {
        let in_box = |x0: u32, x1: u32| x >= x0 && x < x1 && (40..140).contains(&y);
        let edge = |x0: u32, x1: u32| in_box(x0, x1) && (x == x0 || x == x1 - 1 || y == 40 || y == 139);
        if edge(20, 180) || edge(200, 360) || edge(380, 540) {
            image::Rgba([90, 120, 200, 255])
        } else if in_box(20, 180) || in_box(200, 360) || in_box(380, 540) {
            image::Rgba([225, 232, 250, 255])
        } else if (88..92).contains(&y) && ((180..200).contains(&x) || (360..380).contains(&x)) {
            image::Rgba([90, 120, 200, 255])
        } else {
            let t = y as f32 / h as f32;
            let v = (246.0 - 10.0 * t) as u8;
            image::Rgba([v, v, (v as u16 + 4).min(255) as u8, 255])
        }
    });
    img.save(path)?;
    Ok(())
}

fn long_markdown(lines: usize) -> String {
    let mut out = String::from("# Long document\n\nA generated document for open and scroll timing.\n\n");
    let mut section = 0;
    while out.lines().count() < lines {
        section += 1;
        out.push_str(&format!("## Section {section}\n\n"));
        for p in 0..3 {
            out.push_str(&format!(
                "Paragraph {p} of section {section}. Terminals and documents are owned by app-level stores; \
                 panels only borrow them, so moving a panel never kills a process or loses a buffer.\n\n"
            ));
        }
        out.push_str("- item one\n- item two with `code`\n- item three\n\n");
        if section % 4 == 0 {
            out.push_str("```rust\nfn main() {\n    println!(\"section\");\n}\n```\n\n");
        }
        if section % 5 == 0 {
            out.push_str("> Decision: keep the store outside the dock.\n\n");
        }
    }
    out
}

const NOTES: &str = r#"# Scryne file panel

The **file panel** shows one document in three modes: *Source*, *Preview* and *Diff*.
Edits live in the document store, so moving this panel never loses them. See
[the long document](long.md) or the [GPUI site](https://www.gpui.rs).

> Decision: documents are owned by an app-level store; panels only borrow them.
> Revisit if multi-window editing needs a second buffer per view.

> Note: Preview renders the *unsaved* buffer, debounced by 150 ms.

## Layout sketch

![Three boxes: explorer, editor, terminal](img/layout.png)

## Comparison

| Concern            | Electron trial | GPUI trial        |
|--------------------|:--------------:|-------------------|
| Panel move         | keeps state    | keeps state       |
| Markdown editing   | WYSIWYG        | Source + Preview  |
| Diff               | Monaco         | gpui-kit `Diff`   |
| Large file (2k ln) | smooth         | *measured below*  |

## Code

```rust
pub fn open(path: PathBuf, window: &mut Window, cx: &mut App) -> Result<Entity<Document>> {
    Documents::open(path, window, cx)
}
```

## Checklist

- [x] Source mode with tree-sitter highlighting
- [x] Preview of the current buffer
- [ ] Split view

1. Ordered item one
2. Ordered item two, with `inline code`
"#;

const RUST: &str = r#"//! Sample Rust file for highlighting.

use std::collections::HashMap;

/// A tiny document store.
#[derive(Default)]
pub struct Store {
    docs: HashMap<String, String>,
}

impl Store {
    pub fn open(&mut self, path: &str) -> &str {
        self.docs.entry(path.to_string()).or_insert_with(|| format!("contents of {path}"))
    }
}

fn main() {
    let mut store = Store::default();
    let text = store.open("README.md");
    println!("{text} ({} bytes)", text.len());
}
"#;

const REPO_README: &str =
    "# Sample repo\n\nTerminals survive panel moves.\n\n## Features\n\n- Source view\n- Diff view\n- Preview\n\nEnd.\n";
