//! "App restart": a second, independent GPUI app in the same process loads
//! the saved layout file the way `Workspace::new` does at startup. Its
//! sessions are still running on scryned, so it reattaches to them.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

use anyhow::Context as _;
use gpui_kit::component::dock::DockPlacement;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, px, size};
use scryne::{
    headless::Headless,
    panels::{EXPLORER_KEY, INBOX_KEY, PanelKind},
    workspace::{LEFT_DOCK_WIDTH, MoveTarget, PanelEntity, Workspace, area_name},
};
use serde_json::json;

use crate::{
    harness::{Trial, WINDOW, center},
    layout::MARK_DOC,
};

pub fn restart(t: &mut Trial) -> anyhow::Result<()> {
    // Toggle Explorer follows the Explorer: moved to the right dock, it
    // collapses and reveals that dock, and the Inbox stays in view.
    let moved = t.with_ws(|ws, window, cx| {
        ws.move_panel_to(EXPLORER_KEY, &MoveTarget::Region(DockPlacement::Right), window, cx)
    });
    t.settle(150);
    let moved_to = t.read(|ws, cx| area_name(ws.explorer_area(cx)));
    t.with_ws(|ws, window, cx| ws.toggle_explorer(window, cx));
    t.settle(150);
    let collapsed = (t.dock_open(DockPlacement::Right), t.dock_open(DockPlacement::Left));
    t.with_ws(|ws, window, cx| ws.toggle_explorer(window, cx));
    t.settle(150);
    let revealed = t.dock_open(DockPlacement::Right);
    let focused = t.focused_key();
    let inbox_visible = t.panel(INBOX_KEY).is_some_and(|p| p.visible);
    // With the agent's group zoomed, no dock is drawn: the toggle reveals
    // the Explorer rather than collapsing a dock nobody can see.
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    t.key("shift-escape")?;
    t.settle(150);
    let zoomed = t.read(|ws, cx| ws.dock_area().read(cx).zoomed_group()).is_some();
    t.with_ws(|ws, window, cx| ws.toggle_explorer(window, cx));
    t.settle(150);
    let unzoomed = t.read(|ws, cx| ws.dock_area().read(cx).zoomed_group()).is_none();
    let zoom_focus = t.focused_key();
    let shot = t.shot("explorer-right");
    t.check_shot(
        "layout.explorer-toggle",
        "layout",
        "Moved to the right dock, the Explorer is toggled there: the first toggle collapses the right dock and leaves the left one (the Inbox) open; the second reveals it and focuses the Explorer; with another group zoomed, the toggle reveals the Explorer",
        Some(
            moved
                && moved_to == "Right"
                && collapsed == (false, true)
                && revealed
                && focused.as_deref() == Some(EXPLORER_KEY)
                && inbox_visible
                && zoomed
                && unzoomed
                && zoom_focus.as_deref() == Some(EXPLORER_KEY),
        ),
        json!({"moved": moved, "area": moved_to, "right_open_after_first": collapsed.0, "left_open_after_first": collapsed.1,
               "right_open_after_second": revealed, "focused": focused, "inbox_visible": inbox_visible,
               "zoomed": zoomed, "unzoomed_by_toggle": unzoomed, "focused_after_zoomed_toggle": zoom_focus}),
        shot,
    );

    // Rename: a double-click on the agent's tab opens the dialog, and an
    // empty name brings back the automatic label; F2 opens it again, and the
    // typed name is kept across the restart below.
    let agent_session = t.terminal_session(&agent)?;
    let label = |t: &mut Trial| t.h.cx.read_entity(&agent_session, |s, _| s.label().to_string());
    let dialog_open = |t: &mut Trial| t.app(gpui_kit::component::WindowExt::has_active_dialog);
    let label_before = label(t);
    let tab = crate::layout::terminal_tab(t, &agent);
    let mut double_click_opens = false;
    if let Some(tab) = &tab {
        t.clicks(center(tab.bounds()), 2);
        t.settle(300);
        double_click_opens = dialog_open(t);
    }
    t.key("backspace")?;
    t.key("enter")?;
    t.settle(200);
    let automatic = label(t);
    let empty_restores = !dialog_open(t) && t.h.cx.read_entity(&agent_session, |s, _| s.spec.title.is_empty());
    t.focus_key(&agent);
    t.key("f2")?;
    t.settle(300);
    let f2_opens = dialog_open(t);
    t.type_text("build box\n")?;
    t.settle(200);
    let renamed = label(t);
    t.check(
        "sessions.rename",
        "sessions",
        "Double-click on a tab opens Rename; an empty name brings back the automatic label; F2 opens it with the label selected, and Enter names the session",
        Some(
            label_before == "agent"
                && double_click_opens
                && empty_restores
                && automatic != "agent"
                && !automatic.is_empty()
                && f2_opens
                && renamed == "build box",
        ),
        json!({"before": label_before, "tab_found": tab.is_some(), "double_click_opens": double_click_opens,
               "automatic": automatic, "empty_restores": empty_restores, "f2_opens": f2_opens, "renamed": renamed}),
    );

    let json = t.read(|ws, cx| ws.layout_json(cx));
    let path = t.out.join("layout-saved.json");
    std::fs::write(&path, &json)?;
    let structure = |panels: &[scryne::workspace::PanelInfo]| -> Vec<(String, &'static str)> {
        panels.iter().map(|p| (p.key.to_string(), area_name(p.placement))).collect()
    };
    let before_panels = t.panels();
    let before = structure(&before_panels);
    let mut pids_before = BTreeMap::new();
    let mut ids_before = BTreeMap::new();
    for p in &before_panels {
        if let PanelEntity::Terminal(panel) = &p.entity {
            let s = t.h.cx.read_entity(panel, |p, _| p.session().clone());
            pids_before.insert(p.key.to_string(), t.sess_info(&s).1);
            ids_before.insert(p.key.to_string(), t.h.cx.read_entity(&s, |s, _| s.spec.session_id.to_string()));
        }
    }
    let agent_text_before = {
        let s = t.terminal_session(&agent)?;
        t.text(&s)
    };
    let doc_key = t.shared.doc_key.clone();

    // The second app.
    let mut h = Headless::new();
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::default();
    let root = t.root.clone();
    let handle = h.open(size(px(WINDOW.0), px(WINDOW.1)), {
        let cell = cell.clone();
        let path = path.clone();
        move |window, cx| {
            let ws = cx.new(|cx| Workspace::with_layout_path(root, Some(path), window, cx));
            *cell.borrow_mut() = Some(ws.clone());
            ws
        }
    })?;
    let w: AnyWindowHandle = handle.into();
    let ws = cell.borrow().clone().context("restarted workspace")?;
    h.settle(w, Duration::from_millis(1500));
    let after_panels = h.update(w, |_, cx| ws.read(cx).panels(cx))?;
    let after = structure(&after_panels);
    let mut terms = Vec::new();
    let mut all_same = !pids_before.is_empty();
    let mut ids_after = BTreeMap::new();
    for p in &after_panels {
        if let PanelEntity::Terminal(panel) = &p.entity {
            let (pid, alive, id) = h.cx.read_entity(panel, |p, cx| {
                let s = p.session().read(cx);
                (s.pid(), s.is_alive(), s.spec.session_id.to_string())
            });
            ids_after.insert(p.key.to_string(), id);
            let old = pids_before.get(p.key.as_ref()).copied().flatten();
            all_same &= pid.is_some() && pid == old && alive;
            terms.push(json!({"key": p.key.to_string(), "label": p.label.to_string(), "pid_before": old, "pid_after": pid, "alive": alive}));
        }
    }
    let agent_text_after = after_panels.iter().find(|p| p.key.as_ref() == agent).and_then(|p| match &p.entity {
        PanelEntity::Terminal(panel) => Some(h.cx.read_entity(panel, |p, cx| p.session().read(cx).text_snapshot())),
        _ => None,
    });
    let (doc_text, doc_dirty) = after_panels
        .iter()
        .find(|p| p.key.as_ref() == doc_key)
        .and_then(|p| match &p.entity {
            PanelEntity::File(f) => Some(h.cx.read_entity(f, |f, cx| {
                let d = f.document().expect("a document").read(cx);
                (d.text(cx), d.is_dirty())
            })),
            _ => None,
        })
        .unwrap_or_default();
    let shot = {
        let file = "restart.png".to_string();
        h.screenshot(w, t.out.join(&file)).ok().map(|()| file)
    };
    let diff: Vec<_> =
        before.iter().zip(after.iter()).filter(|(a, b)| a != b).take(5).map(|(a, b)| json!([a, b])).collect();
    t.check_shot(
        "restore.restart-structure",
        "restore",
        "App restart (second GPUI app in-process, layout file loaded at Workspace construction) restores the saved structure",
        Some(before == after),
        json!({"panels_before": before.len(), "panels_after": after.len(), "first_differences": diff}),
        shot,
    );
    t.check(
        "restore.restart-reattach",
        "restore",
        "After restart every terminal reattaches to the same process on scryned (spec 011 R9.2): same PID, still running",
        Some(all_same),
        json!({"terminals": terms}),
    );
    let screen_kept = !agent_text_before.trim().is_empty() && agent_text_after.as_deref() == Some(&agent_text_before);
    t.check(
        "restore.restart-screen",
        "restore",
        "After restart a reattached terminal shows the same screen and scrollback, rebuilt from the daemon's checkpoint",
        Some(screen_kept),
        json!({"before_tail": tail(&agent_text_before), "after_tail": agent_text_after.as_deref().map(tail)}),
    );
    t.check(
        "restore.restart-session-ids",
        "restore",
        "After restart every terminal keeps its session UUID (SCRYNE_SESSION_ID), persisted in the layout",
        Some(!ids_before.is_empty() && ids_before == ids_after),
        json!({"before": ids_before, "after": ids_after}),
    );
    let restored_label = after_panels.iter().find(|p| p.key.as_ref() == agent).and_then(|p| match &p.entity {
        PanelEntity::Terminal(panel) => Some(h.cx.read_entity(panel, |p, cx| p.session().read(cx).label().to_string())),
        _ => None,
    });
    t.check(
        "sessions.rename-restart",
        "sessions",
        "A renamed session keeps its name across an app restart",
        Some(restored_label.as_deref() == Some("build box")),
        json!({"label_after_restart": restored_label}),
    );
    // The restarted app has a layout file: a rename reaches it without any
    // other layout change.
    let restarted_agent = after_panels.iter().find(|p| p.key.as_ref() == agent).and_then(|p| match &p.entity {
        PanelEntity::Terminal(panel) => Some(h.cx.read_entity(panel, |p, _| p.session().clone())),
        _ => None,
    });
    if let Some(session) = &restarted_agent {
        h.update(w, |_, cx| session.update(cx, |s, cx| s.rename("saved name", cx)))?;
        h.settle(w, Duration::from_millis(900));
    }
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
    t.check(
        "sessions.rename-saved",
        "sessions",
        "A rename is written to the layout file without waiting for another layout change or a quit",
        Some(restarted_agent.is_some() && on_disk.contains("\"saved name\"")),
        json!({"session_found": restarted_agent.is_some(), "file_has_name": on_disk.contains("\"saved name\"")}),
    );
    let kept = doc_text.starts_with(MARK_DOC);
    t.check(
        "restore.restart-dirty-doc",
        "restore",
        "Unsaved document edits survive an app restart (not implemented: no scratch persistence; expected FAIL)",
        Some(kept && doc_dirty),
        json!({"unsaved_edit_present": kept, "dirty": doc_dirty, "doc_found": !doc_text.is_empty()}),
    );
    // The restarted Explorer is still on the right; Reset layout brings back
    // the default layout.
    let restarted_area = h.update(w, |_, cx| area_name(ws.read(cx).explorer_area(cx)))?;
    h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.reset_layout(window, cx)))?;
    h.settle(w, Duration::from_millis(500));
    let (reset, left_width, bottom_open) = h.update(w, |_, cx| {
        let ws = ws.read(cx);
        let area = ws.dock_area().read(cx);
        let width = area.dock_size(DockPlacement::Left).map(f32::from);
        (ws.panels(cx), width, area.is_dock_open(DockPlacement::Bottom))
    })?;
    let placed =
        |kind: PanelKind| reset.iter().filter(|p| p.kind == kind).map(|p| area_name(p.placement)).collect::<Vec<_>>();
    let (explorer, inbox, terminals) =
        (placed(PanelKind::Explorer), placed(PanelKind::Inbox), placed(PanelKind::Terminal));
    t.check(
        "layout.explorer-reset",
        "layout",
        "After a restart the Explorer is still on the right; Reset layout puts the Inbox and the Explorer in a 340 px left dock, one session in Main, and collapses the bottom area",
        Some(
            restarted_area == "Right"
                && explorer == ["Left"]
                && inbox == ["Left"]
                && terminals == ["Main"]
                && left_width == Some(LEFT_DOCK_WIDTH)
                && !bottom_open,
        ),
        json!({"restarted_area": restarted_area, "explorer": explorer, "inbox": inbox, "terminals": terminals,
               "left_width": left_width, "bottom_open": bottom_open}),
    );

    // End the sessions, which the restarted app reattached: this is the
    // last section.
    h.update(w, |_, cx| {
        let ids: Vec<u64> =
            scryne::sessions::Sessions::global(cx).read(cx).all().iter().map(|s| s.read(cx).id).collect();
        for id in ids {
            let _ = scryne::sessions::Sessions::close(id, cx);
        }
    })?;
    Ok(())
}

/// The last few lines of a terminal's text, for evidence.
fn tail(text: &str) -> Vec<&str> {
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(4)..].to_vec()
}
