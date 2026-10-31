//! Workspace folders: adding folders, closing a
//! folder while a terminal under it keeps running, and Open recent from the
//! picker.

use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use anyhow::Context as _;
use gpui_kit::{component::dock::DockPlacement, *};
use scryne::{
    panels::{ExplorerPanel, PanelKind},
    picker::PickerTarget,
    workspace::{PanelEntity, folders::WorkspaceFolders},
};
use serde_json::json;

use crate::harness::*;

fn explorer(t: &mut Trial) -> anyhow::Result<Entity<ExplorerPanel>> {
    let info = t.panels().into_iter().find(|p| p.kind == PanelKind::Explorer).context("explorer panel")?;
    match info.entity {
        PanelEntity::Explorer(e) => Ok(e),
        _ => anyhow::bail!("not an explorer"),
    }
}

fn open_folders(t: &mut Trial) -> Vec<PathBuf> {
    t.app(|_, cx| WorkspaceFolders::current(cx))
}

fn recent(t: &mut Trial) -> Vec<PathBuf> {
    t.app(|_, cx| WorkspaceFolders::global(cx).map(|f| f.read(cx).recent()).unwrap_or_default())
}

pub fn folders(t: &mut Trial) -> anyhow::Result<()> {
    let base = t.out.join("folders");
    let (alpha, beta) = (base.join("alpha"), base.join("beta"));
    for dir in [&alpha, &beta] {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("README.md"), "# folder\n")?;
    }
    let (alpha, beta) = (alpha.canonicalize()?, beta.canonicalize()?);
    let e = explorer(t)?;
    let watched_start = t.app(|_, cx| e.read(cx).watched_count());
    let before = open_folders(t);

    // What Open folder… does with the directories the native picker
    // returns (the headless platform has no picker to answer).
    t.with_ws(|ws, _, cx| ws.add_folders([alpha.clone(), beta.clone()], cx));
    let readme = alpha.join("README.md");
    let listed = t.wait_until(Duration::from_secs(5), |t| {
        let e = e.clone();
        let readme = readme.clone();
        t.app(move |_, cx| e.read(cx).visible_paths().contains(&readme))
    });
    let after_open = open_folders(t);
    let top = t.app(|_, cx| e.read(cx).folders());
    let mut want = before.clone();
    want.extend([alpha.clone(), beta.clone()]);
    let shot = t.shot("folders-open-two");
    t.check_shot(
        "folders.open-two",
        "folders",
        "Adding two folders opens them after the first, each a top-level Explorer node listing its files",
        Some(after_open == want && top == want && listed.is_some()),
        json!({"open": after_open, "explorer_top_level": top, "listed_ms": ms_opt(listed)}),
        shot,
    );

    // A terminal under alpha keeps running when only the folder closes.
    let (tkey, _) = t.new_terminal(bash_norc("alpha-shell", &alpha, None, &[]), DockPlacement::Bottom)?;
    let s = t.terminal_session(&tkey)?;
    t.settle(200);
    let watched_open = t.app(|_, cx| e.read(cx).watched_count());
    let prompts: Rc<RefCell<Vec<Entity<RecordedPrompt>>>> = Rc::default();
    record_prompts(t, prompts.clone());
    t.with_ws(|ws, window, cx| ws.close_folder(&alpha, window, cx));
    t.settle(100);
    let asked: Vec<(String, Vec<String>)> =
        t.app(|_, cx| prompts.borrow().iter().map(|p| (p.read(cx).message.clone(), p.read(cx).answers.clone())).collect());
    // The first answer, the default: Close folder only.
    answer_prompts(t, &prompts, 0);
    t.settle(200);
    let after_close = open_folders(t);
    let watched_closed = t.app(|_, cx| e.read(cx).watched_count());
    let top_closed = t.app(|_, cx| e.read(cx).folders());
    let (_, pid, alive) = t.sess_info(&s);
    let panel_kept = t.panel(&tkey).is_some();
    let recent_after = recent(t);
    let mut want = before.clone();
    want.push(beta.clone());
    let prompt_ok = asked.len() == 1
        && asked[0].1.first().map(String::as_str) == Some("Close folder only")
        && asked[0].1.iter().any(|a| a == "Close folder and its tabs");
    t.check(
        "folders.close-keeps-terminal",
        "folders",
        "Closing a folder with a terminal under it asks first; Close folder only (the default) drops the folder and its watches, keeps the terminal tab and process, and makes it the newest recent folder",
        Some(prompt_ok && after_close == want && top_closed == want && alive && panel_kept
            && recent_after.first() == Some(&alpha) && watched_closed < watched_open),
        json!({"prompts": asked, "open": after_close, "explorer_top_level": top_closed, "terminal_alive": alive, "pid": pid,
               "terminal_panel_kept": panel_kept, "recent": recent_after,
               "watched": {"start": watched_start, "with_alpha": watched_open, "after_close": watched_closed}}),
    );

    // Open recent: the picker lists closed folders and reopens the chosen one.
    let picker = t.read(|ws, _| ws.picker().clone());
    t.with_ws(|ws, window, cx| ws.open_picker(window, cx));
    t.settle(150);
    t.app(|window, cx| picker.update(cx, |p, cx| p.set_query("recent alpha", window, cx)));
    t.settle(100);
    let entry = t.app(|_, cx| {
        picker.read(cx).entries().iter().position(|e| e.target == PickerTarget::ReopenFolder(alpha.clone()))
    });
    let shot = t.shot("folders-open-recent");
    match entry {
        Some(ix) => t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(ix, window, cx))),
        None => t.app(|window, cx| picker.update(cx, |p, cx| p.close(window, cx))),
    }
    let back = t.wait_until(Duration::from_secs(5), |t| open_folders(t).contains(&alpha));
    let recent_reopened = recent(t);
    let open_now = open_folders(t);
    t.check_shot(
        "folders.open-recent",
        "folders",
        "The picker lists a closed folder under Recent; choosing it opens the folder again and takes it off the recent list",
        Some(entry.is_some() && back.is_some() && !recent_reopened.contains(&alpha)),
        json!({"entry_index": entry, "reopened_ms": ms_opt(back), "open": open_now, "recent": recent_reopened}),
        shot,
    );

    // Folders never nest: one inside an open folder is not added, and one
    // holding open folders takes their place.
    let inner = alpha.join("sub");
    std::fs::create_dir_all(&inner)?;
    let (inner, base) = (inner.canonicalize()?, base.canonicalize()?);
    t.with_ws(|ws, _, cx| ws.add_folders([inner.clone()], cx));
    t.settle(100);
    let after_inner = open_folders(t);
    t.with_ws(|ws, _, cx| ws.add_folders([base.clone()], cx));
    let base_child = base.join("alpha");
    let nested_listed = t.wait_until(Duration::from_secs(5), |t| {
        let e = e.clone();
        let path = base_child.clone();
        t.app(move |_, cx| e.read(cx).visible_paths().contains(&path))
    });
    let after_outer = open_folders(t);
    let top_outer = t.app(|_, cx| e.read(cx).folders());
    let mut want_outer = before.clone();
    want_outer.push(base.clone());
    t.check(
        "folders.no-nesting",
        "folders",
        "A folder inside an open one is not opened again; opening their parent replaces alpha and beta with one top-level node",
        Some(after_inner == open_now && after_outer == want_outer && top_outer == want_outer && nested_listed.is_some()),
        json!({"after_inner": after_inner, "after_outer": after_outer, "explorer_top_level": top_outer, "listed_ms": ms_opt(nested_listed)}),
    );

    // Leave the workspace as the later sections expect: the fixture alone.
    t.app(|_, cx| {
        if let Some(folders) = WorkspaceFolders::global(cx) {
            folders.update(cx, |f, cx| {
                for folder in [&alpha, &beta, &base] {
                    f.close(folder, cx);
                }
            });
        }
    });
    stop_prompt_recording(t);
    crate::workspace::close_terminal(t, &tkey)?;
    Ok(())
}
