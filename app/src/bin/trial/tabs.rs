//! Tab management (spec 008): closing never ends a running session and asks
//! only about unsaved files, and the tab menu closes tabs in bulk.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Context as _;
use gpui_kit::component::dock::{DockPlacement, InsertTarget, NodeId, PanelId};
use gpui_kit::{AppContext, Bounds, Entity, Pixels};
use scryne::{
    documents::Documents,
    panels::{ProjectsPanel, tab::TabFilter},
    sessions::{Sessions, TerminalSession, status::Status},
    workspace::{
        MoveTarget, PanelEntity,
        projects::ProjectId,
        tabs::{Ask, CloseAnswer, CloseScope},
    },
};
use serde_json::json;

use crate::harness::{Trial, bash_norc, center, last_id, ms_opt};

const AREA: &str = "tabs";

/// A directory of plain text files for these checks, outside every project.
fn files(t: &mut Trial, names: &[&str]) -> anyhow::Result<Vec<PathBuf>> {
    let dir = t.out.join("tabs-files");
    std::fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    names
        .iter()
        .map(|name| {
            let path = dir.join(name);
            std::fs::write(&path, format!("{name}\n"))?;
            Ok(path)
        })
        .collect()
}

/// A new center tab group holding `first`, split right of the agent's.
fn new_group(t: &mut Trial, first: &Path) -> anyhow::Result<(String, NodeId)> {
    let (key, _) = t.open_file(first)?;
    let agent = t.shared.agent_key.clone();
    t.with_ws(|ws, window, cx| ws.move_panel_to(&key, &MoveTarget::SplitRightOf(agent.into()), window, cx));
    t.settle(60);
    let group = t.panel(&key).context("the group's first tab")?.group;
    Ok((key, group))
}

/// Move the panel `key` into `group`, as its last tab.
fn into_group(t: &mut Trial, key: &str, group: NodeId) -> anyhow::Result<()> {
    let info = t.panel(key).with_context(|| format!("no panel {key}"))?;
    let area = t.read(|ws, _| ws.dock_area().clone());
    let id: PanelId = info.panel_id;
    t.app(|window, cx| {
        area.update(cx, |area, cx| {
            area.move_panel(id, InsertTarget::Tabs { node: group, ix: None, activate: true }, window, cx);
        });
    });
    t.settle(60);
    Ok(())
}

fn group_keys(t: &mut Trial, group: NodeId) -> Vec<String> {
    t.panels().into_iter().filter(|p| p.group == group).map(|p| p.key.to_string()).collect()
}

/// Open `path` into `group`.
fn open_into(t: &mut Trial, path: &Path, group: NodeId) -> anyhow::Result<String> {
    let (key, _) = t.open_file(path)?;
    into_group(t, &key, group)?;
    Ok(key)
}

/// A plain shell into `group`.
fn shell_into(t: &mut Trial, title: &str, group: NodeId) -> anyhow::Result<(String, Entity<TerminalSession>)> {
    let root = t.root.clone();
    let (key, _) = t.new_terminal(bash_norc(title, &root, Some("$ "), &[]), DockPlacement::Bottom)?;
    into_group(t, &key, group)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    Ok((key, s))
}

/// Type into the file panel `key`, leaving it unsaved.
fn edit(t: &mut Trial, key: &str) -> anyhow::Result<bool> {
    let panel = t.file_panel(key)?;
    t.focus_key(key);
    t.settle(100);
    t.key("ctrl-home")?;
    t.type_text("edited ")?;
    t.settle(100);
    Ok(t.h.cx.read_entity(&panel, |p, cx| p.document().is_some_and(|d| d.read(cx).is_dirty())))
}

fn alive(t: &mut Trial, s: &Entity<TerminalSession>) -> bool {
    t.sess_info(s).2
}

fn dialog_open(t: &mut Trial) -> bool {
    t.app(gpui_kit::component::WindowExt::has_active_dialog)
}

pub fn tabs(t: &mut Trial) -> anyhow::Result<()> {
    if t.shared.agent_key.is_empty()
        && let Some(panel) = t.panel_by_label("agent")
    {
        t.shared.agent_key = panel.key.to_string();
    }
    close_to_the_right(t)?;
    close_all(t)?;
    x_and_end_session(t)?;
    preview_clicks(t)?;
    preview_session(t)?;
    preview_steps(t)?;
    focus_mode(t)
}

/// Close to the right on the second of four tabs leaves the first two.
fn close_to_the_right(t: &mut Trial) -> anyhow::Result<()> {
    let paths = files(t, &["r1.txt", "r2.txt", "r3.txt", "r4.txt"])?;
    let (first, group) = new_group(t, &paths[0])?;
    let mut keys = vec![first];
    for path in &paths[1..] {
        keys.push(open_into(t, path, group)?);
    }
    let before = group_keys(t, group);
    let second = keys[1].clone();
    t.with_ws(|ws, window, cx| ws.close_scope(&second, CloseScope::ToTheRight, window, cx));
    t.settle(100);
    let after = group_keys(t, group);
    let shot = t.shot("tabs-close-to-right");
    t.check_shot(
        "tabs.close-to-the-right",
        AREA,
        "Close to the right on the second of four tabs leaves the first two",
        Some(before == keys && after == keys[..2]),
        json!({"before": before.len(), "after": after.len(), "kept_first_two": after == keys[..2]}),
        shot,
    );
    let first = keys[0].clone();
    t.with_ws(|ws, window, cx| ws.close_scope(&first, CloseScope::All, window, cx));
    t.settle(100);
    Ok(())
}

/// Close all on two terminals, a saved file and two unsaved files asks
/// once, naming both files; Cancel leaves all five, Discard all closes all
/// five and both terminals still run.
fn close_all(t: &mut Trial) -> anyhow::Result<()> {
    let paths = files(t, &["saved.txt", "unsaved-1.txt", "unsaved-2.txt"])?;
    let (saved, group) = new_group(t, &paths[0])?;
    let one = open_into(t, &paths[1], group)?;
    let two = open_into(t, &paths[2], group)?;
    let (term_a, a) = shell_into(t, "close-all-a", group)?;
    let (_, b) = shell_into(t, "close-all-b", group)?;
    let dirty = edit(t, &one)? && edit(t, &two)?;
    let five = group_keys(t, group);

    t.with_ws(|ws, window, cx| ws.close_scope(&term_a, CloseScope::All, window, cx));
    t.settle(100);
    let prompt = t.read(|ws, _| ws.close_prompt().cloned());
    let asked_once = prompt.as_ref().is_some_and(|p| p.ask == Ask::Several && p.files.len() == 2);
    let named = prompt.as_ref().map(|p| p.files.clone()).unwrap_or_default();
    let shot = t.shot("tabs-close-all-prompt");
    t.with_ws(|ws, window, cx| ws.answer_close(CloseAnswer::Cancel, window, cx));
    t.settle(100);
    let after_cancel = group_keys(t, group);
    let cancel_closed_dialog = !dialog_open(t);

    t.with_ws(|ws, window, cx| ws.close_scope(&saved, CloseScope::All, window, cx));
    t.settle(100);
    t.with_ws(|ws, window, cx| ws.answer_close(CloseAnswer::Discard, window, cx));
    t.settle(150);
    let after_discard = group_keys(t, group);
    let running = alive(t, &a) && alive(t, &b);
    let ids = [t.sess_info(&a).0, t.sess_info(&b).0];
    let detached: Vec<u64> = t.read(|ws, cx| ws.detached_sessions(cx).iter().map(|s| s.read(cx).id).collect());
    let forgotten = t.app(|_, cx| paths[1..].iter().all(|path| Documents::global(cx).read(cx).get(path).is_none()));
    let on_disk =
        paths[1..].iter().all(|path| std::fs::read_to_string(path).is_ok_and(|text| !text.contains("edited")));
    t.check_shot(
        "tabs.close-all-asks-once",
        AREA,
        "Close all on two terminals, a saved file and two unsaved files asks once naming both files; Cancel leaves all five; Discard all closes all five and both terminals still run",
        Some(
            dirty
                && five.len() == 5
                && asked_once
                && after_cancel == five
                && cancel_closed_dialog
                && after_discard.is_empty()
                && running
                && ids.iter().all(|id| detached.contains(id))
                && forgotten
                && on_disk,
        ),
        json!({"dirty": dirty, "tabs": five.len(), "asked_once": asked_once, "named": named,
               "after_cancel": after_cancel.len(), "after_discard": after_discard.len(),
               "terminals_running": running, "terminals_detached": ids.iter().all(|id| detached.contains(id)),
               "buffers_forgotten": forgotten, "files_unchanged_on_disk": on_disk}),
        shot,
    );
    for id in ids {
        let _ = t.app(|_, cx| Sessions::close(id, cx));
    }
    Ok(())
}

/// The tab's own X, found by its element id.
fn x_button(t: &mut Trial, key: &str) -> Option<Bounds<Pixels>> {
    let id = format!("Name(\"tab-close-{key}\")");
    t.elements().into_iter().find(|e| e.visible() && last_id(e) == id).map(|e| e.bounds())
}

/// X on a running agent's tab removes the tab only; the agent runs on under
/// its project, and its row shows it again. End session on a working agent
/// asks first; on an idle shell it does not.
fn x_and_end_session(t: &mut Trial) -> anyhow::Result<()> {
    let paths = files(t, &["x-dirty.txt"])?;
    let (file, group) = new_group(t, &paths[0])?;
    let (agent, s) = shell_into(t, "x-agent", group)?;
    t.write(&s, "printf '\\033]7501;state=working:app=fake\\033\\\\'\n");
    let s2 = s.clone();
    let working = t.wait_until(Duration::from_secs(5), move |t| {
        t.h.cx.read_entity(&s2, |s, _| s.status().status()) == Status::Working
    });
    let id = t.sess_info(&s).0;

    t.focus_key(&agent);
    t.settle(60);
    let x = x_button(t, &agent);
    if let Some(bounds) = x {
        t.click(center(bounds));
    }
    t.settle(150);
    let tab_gone = t.panel(&agent).is_none();
    let running = alive(t, &s);
    let rows = t.read(|ws, cx| {
        ws.panels(cx).into_iter().find_map(|p| match p.entity {
            PanelEntity::Explorer(e) => Some(e.read(cx).session_rows()),
            _ => None,
        })
    });
    let listed = rows.as_ref().is_some_and(|rows| rows.iter().any(|(_, row)| *row == id));
    t.with_ws(|ws, window, cx| ws.reattach_session(id, window, cx));
    t.settle(100);
    let shown_again = t.panel(&agent).is_some();
    t.check(
        "tabs.x-keeps-agent",
        AREA,
        "X on a running agent's tab removes the tab only: the agent keeps running, stays under its project, and its row shows it again",
        Some(working.is_some() && x.is_some() && tab_gone && running && listed && shown_again),
        json!({"working": working.is_some(), "x_found": x.is_some(), "tab_gone": tab_gone, "running": running,
               "listed_under_project": listed, "shown_again": shown_again}),
    );

    let asked = !t.with_ws(|ws, window, cx| ws.end_session(&agent, window, cx));
    t.settle(60);
    let prompt = t.read(|ws, _| ws.end_prompt().cloned());
    let still_running = alive(t, &s);
    t.with_ws(|ws, window, cx| ws.confirm_end(&agent, window, cx));
    let s2 = s.clone();
    let ended = t.wait_until(Duration::from_secs(5), move |t| !alive(t, &s2));
    let (shell, plain) = shell_into(t, "x-plain", group)?;
    let ended_at_once = t.with_ws(|ws, window, cx| ws.end_session(&shell, window, cx));
    let plain2 = plain.clone();
    let plain_ended = t.wait_until(Duration::from_secs(5), move |t| !alive(t, &plain2));
    t.check(
        "tabs.end-session",
        AREA,
        "End session on a working agent asks first and ends it on OK; on an idle shell it ends at once",
        Some(
            asked
                && prompt.as_deref() == Some(agent.as_str())
                && still_running
                && ended.is_some()
                && ended_at_once
                && plain_ended.is_some(),
        ),
        json!({"asked": asked, "still_running_while_asking": still_running, "ended_ms": ms_opt(ended),
               "plain_ended_at_once": ended_at_once && plain_ended.is_some()}),
    );

    // X on an unsaved file asks Save, Discard or Cancel; so does the Close
    // panel key. Save writes it and closes the tab.
    let dirty = edit(t, &file)?;
    let x = x_button(t, &file);
    if let Some(bounds) = x {
        t.click(center(bounds));
    }
    t.settle(100);
    let by_x = t.read(|ws, _| ws.close_prompt().map(|p| p.ask));
    t.with_ws(|ws, window, cx| ws.answer_close(CloseAnswer::Cancel, window, cx));
    t.settle(60);
    t.focus_key(&file);
    t.key("ctrl-shift-w")?;
    t.settle(100);
    let by_key = t.read(|ws, _| ws.close_prompt().map(|p| p.ask));
    let kept = t.panel(&file).is_some();
    t.with_ws(|ws, window, cx| ws.answer_close(CloseAnswer::Save, window, cx));
    t.settle(100);
    let saved = std::fs::read_to_string(&paths[0]).is_ok_and(|text| text.starts_with("edited "));
    let closed = t.panel(&file).is_none();
    t.check(
        "tabs.x-unsaved-asks",
        AREA,
        "X and Ctrl+Shift+W on an unsaved file ask Save, Discard or Cancel; Cancel keeps it; Save writes and closes it",
        Some(dirty && by_x == Some(Ask::One) && by_key == Some(Ask::One) && kept && saved && closed),
        json!({"dirty": dirty, "x_found": x.is_some(), "x_asks": format!("{by_x:?}"), "key_asks": format!("{by_key:?}"),
               "kept_after_cancel": kept, "saved": saved, "closed": closed}),
    );

    let mut rest = group_keys(t, group);
    rest.push(agent);
    t.with_ws(|ws, window, cx| ws.close_tabs(&rest.into_iter().map(Into::into).collect::<Vec<_>>(), window, cx));
    let _ = t.app(|_, cx| Sessions::close(id, cx));
    t.settle(100);
    Ok(())
}

// MARK: the preview tab (R1)

fn explorer(t: &mut Trial) -> anyhow::Result<Entity<ProjectsPanel>> {
    t.panels()
        .into_iter()
        .find_map(|p| match p.entity {
            PanelEntity::Explorer(e) => Some(e),
            _ => None,
        })
        .context("projects panel")
}

/// The preview tabs, as `(key, group)`.
fn previews(t: &mut Trial) -> Vec<(String, NodeId)> {
    t.read(|ws, cx| {
        ws.panels(cx).into_iter().filter(|p| p.entity.flags(cx).preview).map(|p| (p.key.to_string(), p.group)).collect()
    })
}

fn is_preview(t: &mut Trial, key: &str) -> bool {
    previews(t).iter().any(|(k, _)| k == key)
}

/// Click the Projects panel's row `row`, `count` times (2 is a double
/// click, which GPUI delivers as a click of count 1 then one of count 2).
/// The rows are a `uniform_list`, which the element snapshot leaves out,
/// so this goes through the row's click handler rather than the mouse.
fn click_row(t: &mut Trial, e: &Entity<ProjectsPanel>, row: usize, count: usize) -> bool {
    let clicked = (1..=count).all(|n| t.app(|window, cx| e.update(cx, |e, cx| e.click_row(row, n, window, cx))));
    t.settle(150);
    clicked
}

/// Reveal `path` in the Projects panel and single-click its row.
fn click_path(t: &mut Trial, e: &Entity<ProjectsPanel>, path: &Path) -> bool {
    // A new folder or project is listed in the background, so reveal until
    // the row shows.
    let (e2, p) = (e.clone(), path.to_path_buf());
    t.wait_until(Duration::from_secs(5), move |t| {
        t.app(|_, cx| e2.update(cx, |e, cx| e.reveal_for(&p, None, cx)));
        t.settle(50);
        t.h.cx.read_entity(&e2, |e, _| e.first_row_showing(&p).is_some())
    });
    t.settle(100);
    let Some(row) = t.h.cx.read_entity(e, |e, _| e.first_row_showing(path)) else { return false };
    click_row(t, e, row, 1)
}

fn file_key(path: &Path) -> String {
    format!("file:{}", path.display())
}

/// Close the tabs `keys`, dropping any unsaved edit first.
fn discard(t: &mut Trial, keys: &[String]) {
    for key in keys {
        if let Ok(panel) = t.file_panel(key)
            && let Some(doc) = t.h.cx.read_entity(&panel, |p, _| p.document().cloned())
        {
            t.app(|window, cx| doc.update(cx, |d, cx| d.reload_from_disk(window, cx).is_ok()));
        }
    }
    t.with_ws(|ws, window, cx| ws.close_tabs(&keys.iter().cloned().map(Into::into).collect::<Vec<_>>(), window, cx));
    t.settle(100);
}

/// Single-clicking three files in turn leaves one italic preview tab,
/// showing the third. Typing in it makes it an ordinary tab, and a fourth
/// click opens a new preview.
fn preview_clicks(t: &mut Trial) -> anyhow::Result<()> {
    t.set_dock(DockPlacement::Left, true);
    let e = explorer(t)?;
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    // Files no other section has open, in the fixture project.
    let dir = t.root.join("tabs-preview");
    std::fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    let files: Vec<PathBuf> =
        ["one.txt", "two.txt", "three.txt", "four.txt"].iter().map(|name| dir.join(name)).collect();
    for path in &files {
        std::fs::write(path, "preview\n")?;
    }
    let keys: Vec<String> = files.iter().map(|path| file_key(path)).collect();
    let before = t.file_count();
    let mut clicked = 0;
    for path in &files[..3] {
        clicked += usize::from(click_path(t, &e, path));
    }
    let after_three = previews(t);
    let open_after_three: Vec<bool> = keys[..3].iter().map(|key| t.panel(key).is_some()).collect();
    let shot = t.shot("tabs-preview-three-clicks");

    let typed = edit(t, &keys[2])?;
    let kept = !is_preview(t, &keys[2]);
    clicked += usize::from(click_path(t, &e, &files[3]));
    let after_fourth = previews(t);
    let third_open = t.panel(&keys[2]).is_some();
    let added = t.file_count() - before;
    t.check_shot(
        "tabs.preview-three-clicks",
        AREA,
        "Single-clicking three files in turn leaves one preview tab showing the third; typing in it makes it ordinary, and a fourth click opens a new preview",
        Some(
            clicked == 4
                && after_three.len() == 1
                && after_three[0].0 == keys[2]
                && open_after_three == [false, false, true]
                && typed
                && kept
                && after_fourth.len() == 1
                && after_fourth[0].0 == keys[3]
                && third_open
                && added == 2,
        ),
        json!({"rows_clicked": clicked, "previews_after_three": after_three.len(), "shows_third": after_three.first().is_some_and(|p| p.0 == keys[2]),
               "open_after_three": open_after_three, "typed": typed, "kept_after_typing": kept,
               "fourth_is_preview": after_fourth.first().is_some_and(|p| p.0 == keys[3]), "third_still_open": third_open, "file_tabs_added": added}),
        shot,
    );

    // A double click on a preview's row keeps it.
    let row = t.h.cx.read_entity(&e, |e, _| e.first_row_showing(&files[3]));
    let doubled = row.is_some_and(|row| click_row(t, &e, row, 2));
    let kept_by_double = !is_preview(t, &keys[3]) && t.panel(&keys[3]).is_some();
    t.check(
        "tabs.preview-double-click",
        AREA,
        "A double click on the preview's row makes it an ordinary tab",
        Some(doubled && kept_by_double),
        json!({"double_clicked": doubled, "kept": kept_by_double}),
    );
    discard(t, &keys);
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// A click on a running terminal with no tab shows it in the preview tab;
/// typing in it keeps it.
fn preview_session(t: &mut Trial) -> anyhow::Result<()> {
    let e = explorer(t)?;
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let root = t.root.clone();
    let (key, _) = t.new_terminal(bash_norc("preview-shell", &root, Some("$ "), &[]), DockPlacement::Bottom)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    let id = t.sess_info(&s).0;
    t.with_ws(|ws, window, cx| ws.close_tabs(&[key.clone().into()], window, cx));
    t.settle(100);
    let tabless = t.panel(&key).is_none() && alive(t, &s);
    let row = t.h.cx.read_entity(&e, |e, _| e.session_row(id));
    let clicked = row.is_some_and(|row| click_row(t, &e, row, 1));
    let info = t.panel(&key);
    let in_center = info.as_ref().is_some_and(|p| p.placement == DockPlacement::Center);
    let previewed = is_preview(t, &key);
    t.focus_key(&key);
    t.type_text("echo typed\n")?;
    t.settle(100);
    let kept = t.panel(&key).is_some() && !is_preview(t, &key);
    t.check(
        "tabs.preview-session",
        AREA,
        "A click on a running terminal with no tab shows it in the preview tab; typing in it keeps it",
        Some(tabless && clicked && in_center && previewed && kept),
        json!({"tabless": tabless, "row_clicked": clicked, "in_center": in_center, "previewed": previewed, "kept_after_typing": kept}),
    );
    t.with_ws(|ws, window, cx| ws.close_tabs(&[key.clone().into()], window, cx));
    let _ = t.app(|_, cx| Sessions::close(id, cx));
    t.settle(100);
    Ok(())
}

/// From the changed-only view, Next file six times leaves one preview tab,
/// showing the sixth file, and no other new tabs. The preview survives a
/// layout rebuild.
fn preview_steps(t: &mut Trial) -> anyhow::Result<()> {
    let e = explorer(t)?;
    let repo = t.root.join("repo-001").canonicalize()?;
    let made: Vec<PathBuf> = (1..=6).map(|n| repo.join(format!("tabs-step-{n}.txt"))).collect();
    for path in &made {
        std::fs::write(path, "untracked\n")?;
    }
    t.app(|_, cx| e.update(cx, |e, cx| e.set_changed_only(true, cx)));
    let e2 = e.clone();
    t.wait_until(Duration::from_secs(20), move |t| !t.h.cx.read_entity(&e2, |e, _| e.is_git_busy()));
    t.settle(100);
    let order = t.h.cx.read_entity(&e, |e, _| e.changed_files_for(&made[0]));
    let result = (|| -> anyhow::Result<()> {
        anyhow::ensure!(order.len() >= 7, "only {} changed files", order.len());
        let start = order[0].clone();
        let agent = t.shared.agent_key.clone();
        t.focus_key(&agent);
        let p = start.clone();
        t.app(|window, cx| e.update(cx, |e, cx| e.activate_path(&p, window, cx)));
        t.settle(150);
        let before = t.file_count();
        let mut at = start.clone();
        for _ in 0..6 {
            t.focus_key(&file_key(&at));
            t.key("alt-down")?;
            t.settle(150);
            if let Some(next) = t.focused_key().and_then(|k| k.strip_prefix("file:").map(PathBuf::from)) {
                at = next;
            }
        }
        let shown = previews(t);
        let added = t.file_count() - before;
        let start_open = t.panel(&file_key(&start)).is_some() && !is_preview(t, &file_key(&start));
        let shot = t.shot("tabs-preview-next-six");

        // The layout keeps the preview.
        let json = t.read(|ws, cx| ws.layout_json(cx));
        t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx))?;
        t.settle(200);
        let rebuilt = previews(t);
        t.check_shot(
            "tabs.preview-next-six",
            AREA,
            "From the changed-only view, Next file six times leaves one preview tab showing the sixth file and no other new tabs; a layout rebuild keeps it the preview",
            Some(
                at == order[6]
                    && shown.len() == 1
                    && shown[0].0 == file_key(&order[6])
                    && added == 1
                    && start_open
                    && rebuilt.iter().map(|p| &p.0).collect::<Vec<_>>() == [&file_key(&order[6])],
            ),
            json!({"reached_sixth": at == order[6], "previews": shown.len(), "file_tabs_added": added,
                   "start_still_open": start_open, "preview_after_rebuild": rebuilt.len() == 1}),
            shot,
        );
        discard(t, &[file_key(&start), file_key(&order[6])]);
        Ok(())
    })();
    for path in &made {
        let _ = std::fs::remove_file(path);
    }
    // The layout rebuild made a new Projects panel.
    let e = explorer(t)?;
    t.app(|_, cx| e.update(cx, |e, cx| e.set_changed_only(false, cx)));
    t.settle(100);
    result
}

// MARK: focus mode (R4)

fn shows(t: &mut Trial, key: &str) -> bool {
    t.app(|_, cx| TabFilter::shows(key, cx))
}

fn new_project(t: &mut Trial, name: &str, dir: &Path) -> ProjectId {
    let projects = t.read(|ws, _| ws.projects().clone());
    let dir = dir.to_path_buf();
    let id = t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            let id = p.create(name, vec![dir]);
            p.changed(cx);
            id
        })
    });
    t.settle(200);
    id
}

/// A shell in `project`, in the bottom area.
fn project_shell(
    t: &mut Trial,
    title: &str,
    dir: &Path,
    project: ProjectId,
) -> anyhow::Result<(String, Entity<TerminalSession>)> {
    let mut spec = bash_norc(title, dir, Some("$ "), &[]);
    spec.project = Some(project);
    let (key, _) = t.new_terminal(spec, DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    Ok((key, s))
}

/// With two projects each holding a terminal and a file, Focus on and a
/// click on project B's file hides project A's tabs; a pinned terminal from
/// A stays, and a group of A's tabs alone shows the placeholder. Focusing a
/// hidden tab, as Next attention does, makes its project current. The
/// layout keeps focus mode, pins and the preview, and Focus off brings every
/// tab back.
fn focus_mode(t: &mut Trial) -> anyhow::Result<()> {
    let base = t.out.join("tabs-focus");
    let _ = std::fs::remove_dir_all(&base);
    let (dir_a, dir_b) = (base.join("alpha"), base.join("beta"));
    for dir in [&dir_a, &dir_b] {
        std::fs::create_dir_all(dir)?;
    }
    let (dir_a, dir_b) = (dir_a.canonicalize()?, dir_b.canonicalize()?);
    let (file_a, file_b, file_b2) = (dir_a.join("a.txt"), dir_b.join("b.txt"), dir_b.join("b2.txt"));
    for path in [&file_a, &file_b, &file_b2] {
        std::fs::write(path, "focus\n")?;
    }
    let (a, b) = (new_project(t, "alpha", &dir_a), new_project(t, "beta", &dir_b));
    let e = explorer(t)?;
    t.app(|_, cx| {
        e.update(cx, |e, cx| {
            e.set_project_expanded(a, true, cx);
            e.set_project_expanded(b, true, cx);
        });
    });
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let (term_a, sa) = project_shell(t, "alpha-shell", &dir_a, a)?;
    let (log_a, sl) = project_shell(t, "alpha-log", &dir_a, a)?;
    let (term_b, _) = project_shell(t, "beta-shell", &dir_b, b)?;
    let (key_a, _) = t.open_file(&file_a)?;
    let (key_b, _) = t.open_file(&file_b)?;
    let dirty = edit(t, &key_a)?;
    t.with_ws(|ws, _, cx| ws.set_pinned(&log_a, true, cx));
    // A second of A's terminals alone in a group of its own.
    let (alone_a, _) = project_shell(t, "alpha-alone", &dir_a, a)?;
    let target = MoveTarget::SplitRightOf(agent.clone().into());
    t.with_ws(|ws, window, cx| ws.move_panel_to(&alone_a, &target, window, cx));
    t.settle(100);

    let current = |t: &mut Trial| t.read(|ws, _| ws.focus_state().current);
    // Only the Projects panel makes a project current: a row of A's, then
    // focus on B's tab, leaves A current.
    let a_clicked = click_path(t, &e, &file_a);
    t.focus_key(&term_b);
    t.settle(150);
    let a_current = current(t) == Some(a);
    t.focus_key(&key_a);
    t.key("ctrl-shift-o")?;
    t.settle(100);
    let on = t.read(|ws, _| ws.focus_state().on);
    let clicked = click_path(t, &e, &file_b);
    t.settle(150);
    let b_current = current(t) == Some(b);
    // Hiding and showing Utilities, and focusing the pinned tab of A's,
    // leave B current.
    t.set_dock(DockPlacement::Bottom, false);
    t.set_dock(DockPlacement::Bottom, true);
    t.focus_key(&log_a);
    t.settle(150);
    let b_kept = current(t) == Some(b);
    let a_hidden = !shows(t, &term_a) && !shows(t, &key_a);
    let b_shown = shows(t, &term_b) && shows(t, &key_b);
    let pinned_shown = shows(t, &log_a);
    let kept = alive(t, &sa)
        && alive(t, &sl)
        && t.panel(&key_a).is_some()
        && t.file_panel(&key_a)
            .is_ok_and(|panel| t.h.cx.read_entity(&panel, |p, cx| p.document().is_some_and(|d| d.read(cx).is_dirty())));
    let placeholder = t.app(|_, cx| TabFilter::stand_in(&alone_a, cx)).is_some_and(|name| name == "beta");
    let close_all =
        t.read(|ws, cx| scryne::workspace::tabs::to_close(CloseScope::All, &ws.group_tabs(&key_b, cx), &key_b));
    let close_skips_hidden = !close_all.iter().any(|key| *key == term_a.as_str() || *key == key_a.as_str())
        && close_all.iter().any(|key| *key == key_b.as_str());
    let shot = t.shot("tabs-focus-on");

    // Previewing B's second file, then the layout rebuilt.
    let key_b2 = file_key(&file_b2);
    let previewed = click_path(t, &e, &file_b2) && is_preview(t, &key_b2);
    let json = t.read(|ws, cx| ws.layout_json(cx));
    t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx))?;
    t.settle(200);
    let state = t.read(|ws, _| ws.focus_state());
    let pinned_kept = t.panel(&log_a).is_some_and(|p| t.app(|_, cx| p.entity.flags(cx).pinned));
    let relaunched =
        state.on && state.current == Some(b) && pinned_kept && is_preview(t, &key_b2) && !shows(t, &term_a);

    // A hidden tab focused, as Next attention focuses one, shows.
    t.focus_key(&term_a);
    t.settle(150);
    let attention = t.read(|ws, _| ws.focus_state().current) == Some(a) && shows(t, &term_a) && !shows(t, &term_b);

    // The owner's workflow: B current, A's agent finishes out of sight. It
    // is counted and keeps its Projects row, and Next attention goes to it.
    let back_to_b = click_path(t, &e, &file_b) && current(t) == Some(b) && !shows(t, &term_a);
    let finished_before = t.read(|ws, cx| ws.attention_counts(cx).finished);
    t.write(&sa, "printf '\\033]7501;state=working:app=fake\\033\\\\'\n");
    t.settle(300);
    t.write(&sa, "printf '\\033]7501;state=done:app=fake\\033\\\\'\n");
    let s2 = sa.clone();
    let done = t
        .wait_until(Duration::from_secs(5), move |t| {
            t.h.cx.read_entity(&s2, |s, _| s.status().status()) == Status::Done
        })
        .is_some();
    t.settle(150);
    let counted = t.read(|ws, cx| ws.attention_counts(cx).finished) > finished_before;
    let id_a = t.sess_info(&sa).0;
    let row_kept = t.h.cx.read_entity(&e, |e, _| e.session_row(id_a).is_some());
    t.focus_key(&key_b);
    let mut reached = false;
    for _ in 0..6 {
        t.key("ctrl-shift-a")?;
        t.settle(150);
        if t.focused_key().as_deref() == Some(term_a.as_str()) {
            reached = true;
            break;
        }
    }
    let switched = reached && current(t) == Some(a) && shows(t, &term_a);
    t.check(
        "tabs.focus-done-elsewhere",
        AREA,
        "With project B current in focus mode, an agent of A's that finishes is counted and keeps its Projects row; Next attention goes to it and makes A current",
        Some(back_to_b && done && counted && row_kept && switched),
        json!({"b_current": back_to_b, "done": done, "counted": counted, "projects_row_kept": row_kept, "next_attention_switched": switched}),
    );

    t.focus_key(&key_b);
    t.key("ctrl-shift-o")?;
    t.settle(100);
    let all_back = [&term_a, &key_a, &term_b, &key_b, &log_a, &alone_a].iter().all(|key| shows(t, key))
        && t.app(|_, cx| TabFilter::get(cx).is_some_and(|f| f.stand_ins.is_empty()));
    t.check_shot(
        "tabs.focus-mode",
        AREA,
        "With two projects each holding a terminal and a file, Focus on and a click on project B's file hides project A's tabs; a pinned terminal from A stays, a group of A's alone shows the placeholder, and Close all leaves the hidden ones; Focus off brings every tab back",
        Some(on && a_clicked && a_current && clicked && b_current && a_hidden && b_shown && pinned_shown && dirty && kept && placeholder && close_skips_hidden && all_back),
        json!({"focus_on_by_key": on, "a_current_by_row_not_tab": a_clicked && a_current, "row_clicked": clicked, "b_current": b_current, "a_hidden": a_hidden,
               "b_shown": b_shown, "pinned_shown": pinned_shown, "hidden_kept_running_and_unsaved": kept && dirty, "placeholder": placeholder,
               "close_all_skips_hidden": close_skips_hidden, "focus_off_shows_all": all_back}),
        shot,
    );
    t.check(
        "tabs.focus-only-from-projects",
        AREA,
        "Only the Projects panel changes the current project: focusing a tab of another project, hiding and showing Utilities, and focusing a pinned tab leave it",
        Some(a_clicked && a_current && b_kept),
        json!({"tab_focus_kept_a": a_clicked && a_current, "utilities_and_pinned_kept_b": b_kept}),
    );
    let preview_kept = is_preview(t, &key_b2);
    t.check(
        "tabs.focus-relaunch",
        AREA,
        "A layout rebuild keeps focus mode, the current project, pins and the preview tab",
        Some(previewed && relaunched),
        json!({"previewed": previewed, "focus": state.on, "current_kept": state.current == Some(b), "pinned_kept": pinned_kept,
               "preview_kept": preview_kept}),
    );
    t.check(
        "tabs.focus-hidden-attention",
        AREA,
        "Focusing a hidden tab, as Next attention does, makes its project current and shows it",
        Some(attention),
        json!({"shown": attention}),
    );

    // Put things back.
    discard(t, &[key_a, key_b, key_b2]);
    let terms = [term_a, log_a, term_b, alone_a];
    let mut ids = Vec::new();
    for key in &terms {
        if let Ok(s) = t.terminal_session(key) {
            ids.push(t.sess_info(&s).0);
        }
    }
    t.with_ws(|ws, window, cx| ws.close_tabs(&terms.iter().cloned().map(Into::into).collect::<Vec<_>>(), window, cx));
    for id in ids {
        let _ = t.app(|_, cx| Sessions::close(id, cx));
    }
    let projects = t.read(|ws, _| ws.projects().clone());
    t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            p.remove(a);
            p.remove(b);
            p.changed(cx);
        });
    });
    t.settle(200);
    Ok(())
}
