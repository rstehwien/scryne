//! "App restart": a second, independent GPUI app in the same process loads
//! the saved layout file the way `Workspace::new` does at startup.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

use anyhow::Context as _;
use gpui_kit::component::dock::DockPlacement;
use gpui_kit::*;
use scryne::{
    headless::Headless,
    panels::{EXPLORER_KEY, INBOX_KEY, PanelKind},
    workspace::{LEFT_DOCK_WIDTH, MoveTarget, PanelEntity, Workspace, area_name},
};
use serde_json::json;

use crate::{harness::*, layout::MARK_DOC};

pub fn restart(t: &mut Trial) -> anyhow::Result<()> {
    // Toggle Explorer follows the Explorer: moved to the right dock, it
    // collapses and reveals that dock, and the Inbox stays in view.
    let moved = t.with_ws(|ws, window, cx| {
        ws.move_panel_to(EXPLORER_KEY, MoveTarget::Region(DockPlacement::Right), window, cx)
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
    let mut all_new = !pids_before.is_empty();
    let mut ids_after = BTreeMap::new();
    for p in &after_panels {
        if let PanelEntity::Terminal(panel) = &p.entity {
            let (pid, alive, id) = h.cx.read_entity(panel, |p, cx| {
                let s = p.session().read(cx);
                (s.pid(), s.is_alive(), s.spec.session_id.to_string())
            });
            ids_after.insert(p.key.to_string(), id);
            let old = pids_before.get(p.key.as_ref()).cloned().flatten();
            let new_proc = pid.is_some() && pid != old && alive;
            all_new &= new_proc;
            terms.push(json!({"key": p.key.to_string(), "label": p.label.to_string(), "pid_before": old, "pid_after": pid, "alive": alive}));
        }
    }
    let (doc_text, doc_dirty) = after_panels
        .iter()
        .find(|p| p.key.as_ref() == doc_key)
        .and_then(|p| match &p.entity {
            PanelEntity::File(f) => Some(h.cx.read_entity(f, |f, cx| {
                let d = f.document().read(cx);
                (d.text(cx), d.is_dirty())
            })),
            _ => None,
        })
        .unwrap_or_default();
    let shot = {
        let file = "restart.png".to_string();
        h.screenshot(w, t.out.join(&file)).ok().map(|_| file)
    };
    let diff: Vec<_> = before.iter().zip(after.iter()).filter(|(a, b)| a != b).take(5).map(|(a, b)| json!([a, b])).collect();
    t.check_shot(
        "restore.restart-structure",
        "restore",
        "App restart (second GPUI app in-process, layout file loaded at Workspace construction) restores the saved structure",
        Some(before == after),
        json!({"panels_before": before.len(), "panels_after": after.len(), "first_differences": diff}),
        shot,
    );
    t.check(
        "restore.restart-pty-new",
        "restore",
        "After restart every terminal is a NEW process (persisted tab != persisted process)",
        Some(all_new),
        json!({"terminals": terms}),
    );
    t.check(
        "restore.restart-session-ids",
        "restore",
        "After restart every terminal keeps its session UUID (SCRYNE_SESSION_ID), persisted in the layout",
        Some(!ids_before.is_empty() && ids_before == ids_after),
        json!({"before": ids_before, "after": ids_after}),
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
    let placed = |kind: PanelKind| reset.iter().filter(|p| p.kind == kind).map(|p| area_name(p.placement)).collect::<Vec<_>>();
    let (explorer, inbox, terminals) = (placed(PanelKind::Explorer), placed(PanelKind::Inbox), placed(PanelKind::Terminal));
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

    // Stop the restarted shells before the app is dropped.
    h.update(w, |_, cx| {
        let ids: Vec<u64> = scryne::sessions::Sessions::global(cx).read(cx).all().iter().map(|s| s.read(cx).id).collect();
        for id in ids {
            scryne::sessions::Sessions::close(id, cx);
        }
    })?;
    Ok(())
}
