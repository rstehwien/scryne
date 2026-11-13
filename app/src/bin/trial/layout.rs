//! LAYOUT: moves, the Utilities area, zoom, pointer drag, rebuild from JSON.
//! Ported from the Electron trial's lifecycle steps (`life.*`).

use std::{collections::BTreeMap, time::Duration};

use anyhow::{Context as _, ensure};
use gpui_kit::component::dock::{DockPlacement, NodeId, PaneRef};
use gpui_kit::{
    AppContext, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point,
    point,
};
use scryne::{
    panels::file::FileMode,
    workspace::{MoveTarget, PanelEntity},
};
use serde_json::{Value, json};

use crate::harness::{Trial, area, center, contains, eid, last_id, ms_opt};

const AREA: &str = "layout";
pub const MARK_TERM: &str = "MARK-42-A1";
pub const MARK_DOC: &str = "MARKDOC ";

/// Baseline: a marker in the agent terminal, a dirty Markdown document.
pub fn baseline(t: &mut Trial) -> anyhow::Result<()> {
    let agent = t.panel_by_label("agent").context("agent panel")?;
    t.shared.agent_key = agent.key.to_string();
    let s = t.terminal_session(&t.shared.agent_key.clone())?;
    let prompt = t.wait_text(&s, Duration::from_secs(10), |x| !x.trim().is_empty());
    t.write(&s, "echo MARK-$((40+2))-A1\n");
    let marker = t.wait_text(&s, Duration::from_secs(10), |x| x.contains(MARK_TERM));

    for p in t.panels() {
        if let PanelEntity::Terminal(panel) = &p.entity {
            let s = t.h.cx.read_entity(panel, |p, _| p.session().clone());
            let (id, pid, _) = t.sess_info(&s);
            t.shared.baseline_terms.insert(p.key.to_string(), (id, pid));
        }
    }

    // The document under test: docs/decisions.md, edited in Source mode.
    let path = t.root.join("docs/decisions.md");
    t.focus_key(&t.shared.agent_key.clone());
    let (key, panel) = t.open_file(&path)?;
    t.shared.doc_key = key.clone();
    t.shared.doc_path = path.canonicalize()?;
    t.app(|window, cx| panel.update(cx, |p, cx| p.set_mode(FileMode::Source, window, cx)));
    t.focus_key(&key);
    t.settle(200);
    t.key("ctrl-home")?;
    t.type_text(MARK_DOC)?;
    t.settle(150);
    let (text, dirty, cursor) = doc_state(t)?;
    t.shared.doc_text = text.clone();
    t.shared.doc_cursor = cursor;
    let shot = t.shot("layout-baseline");
    t.check_shot(
        "baseline",
        AREA,
        "Baseline markers present: agent terminal output, dirty Markdown document typed in Source",
        Some(marker.is_some() && dirty && text.starts_with(MARK_DOC)),
        json!({
            "agent_prompt_ms": ms_opt(prompt), "marker_ms": ms_opt(marker),
            "doc": t.shared.doc_key, "dirty": dirty, "cursor": cursor,
            "doc_head": text.chars().take(40).collect::<String>(),
            "terminals": t.shared.baseline_terms.iter().map(|(k, v)| json!({"key": k, "session": v.0, "pid": v.1})).collect::<Vec<_>>(),
        }),
        shot,
    );
    Ok(())
}

/// (text, dirty, cursor offset) of the document under test.
pub fn doc_state(t: &mut Trial) -> anyhow::Result<(String, bool, usize)> {
    let panel = t.file_panel(&t.shared.doc_key.clone())?;
    Ok(t.app(|_, cx| {
        let doc = panel.read(cx).document().cloned().expect("a document");
        let doc = doc.read(cx);
        let cursor = doc.editor().read(cx).cursor();
        (doc.text(cx), doc.is_dirty(), cursor)
    }))
}

/// Process, terminal output and document state, compared with the baseline.
fn lifecycle_state(t: &mut Trial, before: &BTreeMap<String, u64>) -> (bool, Value) {
    let after = t.entity_ids();
    let remounted: Vec<_> =
        before.iter().filter(|(k, v)| after.get(*k).is_some_and(|a| a != *v)).map(|(k, _)| k.clone()).collect();
    let missing: Vec<_> = before.keys().filter(|k| !after.contains_key(*k)).cloned().collect();
    let mut pids_stable = true;
    let mut terms = Vec::new();
    for (key, (id, pid)) in t.shared.baseline_terms.clone() {
        let now = t.terminal_session(&key).ok().map(|s| t.sess_info(&s));
        let same = now.is_some_and(|(i, p, alive)| i == id && p == pid && alive);
        pids_stable &= same;
        terms.push(json!({"key": key, "pid_before": pid, "pid_now": now.and_then(|n| n.1), "same": same}));
    }
    let marker = t.terminal_session(&t.shared.agent_key.clone()).is_ok_and(|s| t.text(&s).contains(MARK_TERM));
    let (doc_ok, dirty, cursor_same, doc_where) = match doc_state(t) {
        Ok((text, dirty, cursor)) => {
            let place = t.panel(&t.shared.doc_key.clone()).map(|p| scryne::workspace::area_name(p.placement));
            (text == t.shared.doc_text, dirty, cursor == t.shared.doc_cursor, place)
        }
        Err(_) => (false, false, false, None),
    };
    let ok = pids_stable && marker && doc_ok && dirty && cursor_same && missing.is_empty();
    (
        ok,
        json!({
            "pids_stable": pids_stable, "terminal_marker": marker, "doc_text_kept": doc_ok,
            "dirty": dirty, "cursor_kept": cursor_same, "doc_area": doc_where,
            "remounted": remounted, "missing": missing, "terminals": terms,
        }),
    )
}

/// One lifecycle step: act, settle, verify. `expect_same_entities` adds the
/// "no remount" condition (GPUI analog of the Electron probe panel).
fn life(
    t: &mut Trial,
    id: &str,
    name: &str,
    expect_same_entities: bool,
    shot: Option<&str>,
    act: impl FnOnce(&mut Trial) -> anyhow::Result<Value>,
) -> anyhow::Result<()> {
    let before = t.entity_ids();
    let acted = act(t);
    t.settle(250);
    let (ok, mut ev) = lifecycle_state(t, &before);
    let remounted = ev["remounted"].as_array().map_or(0, |a| a.len());
    let acted_ok = match &acted {
        Ok(v) => {
            ev["action"] = v.clone();
            v.get("ok").and_then(|v| v.as_bool()).unwrap_or(true)
        }
        Err(e) => {
            ev["action_error"] = json!(format!("{e:#}"));
            false
        }
    };
    let screenshot = shot.and_then(|s| t.shot(s));
    let pass = ok && acted_ok && (!expect_same_entities || remounted == 0);
    let desc = if expect_same_entities {
        format!(
            "{name}: same session ids+pids, terminal output, dirty doc + cursor intact; same panel entities (no rebuild)"
        )
    } else {
        format!("{name}: same session ids+pids, terminal output, dirty doc + cursor intact")
    };
    t.check_shot(&format!("life.{id}"), AREA, &desc, Some(pass), ev, screenshot);
    Ok(())
}

fn moved(t: &mut Trial, key: &str, target: MoveTarget) -> Value {
    let from = t.panel(key).map(|p| (p.group.as_u64(), scryne::workspace::area_name(p.placement)));
    let ok = t.with_ws(|ws, window, cx| ws.move_panel_to(key, target.clone(), window, cx));
    let to = t.panel(key).map(|p| (p.group.as_u64(), scryne::workspace::area_name(p.placement)));
    json!({"ok": ok, "from": from, "to": to, "target": format!("{target:?}")})
}

pub fn lifecycle(t: &mut Trial) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    let doc = t.shared.doc_key.clone();
    ensure!(!agent.is_empty() && !doc.is_empty(), "baseline did not run");
    let agent_entity = t.panel(&agent).map(|p| eid(&p.entity));

    life(
        t,
        "move-tabset",
        "Move the agent terminal tab into another tab group (Utilities' first group)",
        true,
        None,
        |t| Ok(moved(t, &agent, MoveTarget::Region(DockPlacement::Bottom))),
    )?;
    life(
        t,
        "split",
        "Split: move the agent terminal into a new group right of the document",
        true,
        Some("life-split"),
        |t| Ok(moved(t, &agent, MoveTarget::SplitRightOf(doc.clone().into()))),
    )?;
    let after_split = t.panel(&agent).map(|p| eid(&p.entity));
    t.check(
        "life.terminal-entity",
        AREA,
        "The agent TerminalPanel entity is the same after both moves (entity_id unchanged = no remount)",
        Some(agent_entity.is_some() && agent_entity == after_split),
        json!({"before": agent_entity, "after": after_split}),
    );

    life(
        t,
        "maximize",
        "Zoom (maximize) the agent's group, beside the document group, and restore it (shift-escape)",
        true,
        None,
        |t| {
            t.focus_key(&agent);
            let group = t.panel(&agent).map(|p| p.group);
            t.key("shift-escape")?;
            t.settle(150);
            let zoomed = t.read(|ws, cx| ws.dock_area().read(cx).zoomed_group());
            let shot = t.shot("life-zoomed");
            t.key("shift-escape")?;
            t.settle(150);
            let after = t.read(|ws, cx| ws.dock_area().read(cx).zoomed_group());
            Ok(json!({
                "ok": zoomed.is_some() && zoomed == group && after.is_none(),
                "zoomed_group": zoomed.map(|n| n.as_u64()), "agent_group": group.map(|n| n.as_u64()),
                "after_restore": after.map(|n| n.as_u64()), "zoom_screenshot": shot,
            }))
        },
    )?;
    life(t, "into-area", "Move the dirty document into the collapsed Utilities area (bottom dock)", true, None, |t| {
        t.set_dock(DockPlacement::Bottom, false);
        let mut v = moved(t, &doc, MoveTarget::Region(DockPlacement::Bottom));
        v["utilities_open_after_move"] = json!(t.dock_open(DockPlacement::Bottom));
        Ok(v)
    })?;
    let place = t.panel(&doc).map(|p| p.placement);
    t.check(
        "area.cross-layout-move",
        AREA,
        "Main layout -> Utilities dock move accepted",
        Some(place == Some(DockPlacement::Bottom)),
        json!({"placement": place.map(scryne::workspace::area_name)}),
    );
    life(t, "area-close", "Collapse Utilities", true, None, |t| {
        t.set_dock(DockPlacement::Bottom, false);
        Ok(json!({"ok": !t.dock_open(DockPlacement::Bottom)}))
    })?;
    life(t, "area-open", "Reveal Utilities", true, Some("life-area-open"), |t| {
        t.set_dock(DockPlacement::Bottom, true);
        t.focus_key(&doc);
        Ok(json!({"ok": t.dock_open(DockPlacement::Bottom)}))
    })?;
    let (_, _, cursor) = doc_state(t)?;
    t.check(
        "doc.viewstate",
        AREA,
        "Document cursor kept after its panel moved into Utilities",
        Some(cursor == t.shared.doc_cursor),
        json!({"before": t.shared.doc_cursor, "after": cursor}),
    );
    life(t, "area-close-again", "Collapse Utilities again", true, None, |t| {
        t.set_dock(DockPlacement::Bottom, false);
        Ok(json!({"ok": !t.dock_open(DockPlacement::Bottom)}))
    })?;

    Ok(())
}

/// The tab-group element (`tab-panel`) whose box holds `p`, smallest first.
pub(crate) fn group_element_at(t: &mut Trial, p: Point<Pixels>) -> Option<gpui_kit::test::ElementSnapshot> {
    let mut els: Vec<_> =
        t.elements().into_iter().filter(|e| last_id(e) == "Name(\"tab-panel\")" && contains(e.bounds(), p)).collect();
    els.sort_by(|a, b| area(a.bounds()).total_cmp(&area(b.bounds())));
    els.into_iter().next()
}

/// The tab element for the `ix`-th tab of the group element `group`.
fn tab_element(
    t: &mut Trial,
    group: &gpui_kit::test::ElementSnapshot,
    ix: usize,
) -> Option<gpui_kit::test::ElementSnapshot> {
    let want = format!("Integer({ix})");
    t.elements()
        .into_iter()
        .find(|e| format!("{:?}", e.role()) == "Some(Tab)" && e.path().starts_with(group.path()) && last_id(e) == want)
}

/// The tab element of the terminal `key`.
pub(crate) fn terminal_tab(t: &mut Trial, key: &str) -> Option<gpui_kit::test::ElementSnapshot> {
    let (_, ix) = tab_index(t, key)?;
    let panel = t.terminal_panel(key).ok()?;
    let anchor = t.h.cx.read_entity(&panel, |p, _| p.cell_center(1, 1))?;
    let group = group_element_at(t, anchor)?;
    tab_element(t, &group, ix)
}

/// Index of `key` among the tabs of its group.
fn tab_index(t: &mut Trial, key: &str) -> Option<(NodeId, usize)> {
    let info = t.panel(key)?;
    let ix = t.panels().iter().filter(|p| p.group == info.group).position(|p| p.key == info.key)?;
    Some((info.group, ix))
}

/// Pointer drag of the "logs" tab onto the agent's group, through
/// `window.dispatch_event` mouse down / move / up.
pub fn pointer_drag(t: &mut Trial) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    let logs = t.panel_by_label("logs").context("logs panel")?.key.to_string();
    t.set_dock(DockPlacement::Bottom, true);
    t.focus_key(&logs);
    t.focus_key(&agent);
    t.settle(200);
    let logs_session = t.terminal_session(&logs)?;
    let (_, pid_before, _) = t.sess_info(&logs_session);
    let logs_entity = t.panel(&logs).map(|p| eid(&p.entity));
    let (src_group, src_ix) = tab_index(t, &logs).context("logs tab index")?;
    let dst_group = t.panel(&agent).context("agent")?.group;

    // Locate the logs group on screen through a cell of its selected terminal.
    let tunnel_or_logs_panel =
        t.panels().into_iter().find(|p| p.group == src_group && p.selected).context("selected tab in logs group")?;
    let anchor = match &tunnel_or_logs_panel.entity {
        PanelEntity::Terminal(p) => t.h.cx.read_entity(p, |p, _| p.cell_center(0, 0)),
        _ => None,
    }
    .context("anchor cell in source group")?;
    let src_el = group_element_at(t, anchor).context("source group element")?;
    let tab = tab_element(t, &src_el, src_ix).context("logs tab element")?;
    let agent_panel = t.terminal_panel(&agent)?;
    let dst_anchor = t.h.cx.read_entity(&agent_panel, |p, _| p.cell_center(3, 20)).context("agent cell")?;
    let dst_el = group_element_at(t, dst_anchor).context("destination group element")?;
    let from = center(tab.bounds());
    let to = center(dst_el.bounds());

    let m = Modifiers::default();
    t.mouse(PlatformInput::MouseMove(MouseMoveEvent { position: from, pressed_button: None, modifiers: m }));
    t.mouse(PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position: from,
        modifiers: m,
        click_count: 1,
        first_mouse: false,
    }));
    let steps = 20;
    for i in 1..=steps {
        let f = i as f32 / steps as f32;
        let p = point(from.x + (to.x - from.x) * f, from.y + (to.y - from.y) * f);
        t.mouse(PlatformInput::MouseMove(MouseMoveEvent {
            position: p,
            pressed_button: Some(MouseButton::Left),
            modifiers: m,
        }));
        t.settle(10);
    }
    let mid = t.shot("drag-in-progress");
    let dragging = t.app(|_, cx| cx.has_active_drag());
    t.mouse(PlatformInput::MouseUp(MouseUpEvent {
        button: MouseButton::Left,
        position: to,
        modifiers: m,
        click_count: 1,
    }));
    t.settle(300);
    let after = t.panel(&logs);
    let (_, pid_after, alive) = t.sess_info(&logs_session);
    let group_after = after.as_ref().map(|p| p.group);
    let entity_after = after.as_ref().map(|p| eid(&p.entity));
    let shot = t.shot("drag-after");
    let pass = group_after == Some(dst_group) && pid_after == pid_before && alive && entity_after == logs_entity;
    t.check_shot(
        "drag.pointer",
        AREA,
        "Pointer drag (simulated mouse down/move/up) moves the logs tab onto the agent's group; same PTY, same panel entity",
        Some(pass),
        json!({
            "from": [f32::from(from.x), f32::from(from.y)], "to": [f32::from(to.x), f32::from(to.y)],
            "drag_active_mid_gesture": dragging,
            "group_before": src_group.as_u64(), "group_after": group_after.map(|g| g.as_u64()), "target_group": dst_group.as_u64(),
            "area_after": after.as_ref().map(|p| scryne::workspace::area_name(p.placement)),
            "pid_before": pid_before, "pid_after": pid_after, "entity_same": entity_after == logs_entity,
            "mid_gesture_screenshot": mid,
        }),
        shot,
    );
    Ok(())
}

/// Rebuild the dock from its own JSON (`load_layout_json`).
pub fn rebuild(t: &mut Trial) -> anyhow::Result<()> {
    let keys_before: Vec<_> =
        t.panels().iter().map(|p| (p.key.to_string(), scryne::workspace::area_name(p.placement))).collect();
    let doc_entity_before = doc_entity(t)?;
    let ids_before = t.entity_ids();
    let json = t.read(|ws, cx| ws.layout_json(cx));
    std::fs::write(t.out.join("layout-rebuild.json"), &json)?;
    let before = ids_before.clone();
    let mut load_err = None;
    life(t, "rebuild", "Recreate the dock from its own JSON (load_layout_json)", false, Some("life-rebuilt"), |t| {
        let r = t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx));
        if let Err(e) = &r {
            load_err = Some(format!("{e:#}"));
        }
        Ok(json!({"ok": r.is_ok()}))
    })?;
    let ids_after = t.entity_ids();
    let recreated: Vec<_> =
        before.iter().filter(|(k, v)| ids_after.get(*k).is_some_and(|a| a != *v)).map(|(k, _)| k.clone()).collect();
    let kept: Vec<_> = before.iter().filter(|(k, v)| ids_after.get(*k) == Some(*v)).map(|(k, _)| k.clone()).collect();
    t.check(
        "rebuild.panels-recreated",
        AREA,
        "Panel entities are rebuilt by load_layout_json (expected: state must live outside panels; GPUI analog of probe.rebuild-lost)",
        Some(!recreated.is_empty() && kept.is_empty()),
        json!({"recreated": recreated.len(), "kept": kept, "total": before.len(), "load_error": load_err}),
    );
    let keys_after: Vec<_> =
        t.panels().iter().map(|p| (p.key.to_string(), scryne::workspace::area_name(p.placement))).collect();
    t.check(
        "restore.reload-structure",
        AREA,
        "In-process layout reload restores the same panels in the same areas (order included)",
        Some(keys_before == keys_after),
        json!({"panels": keys_after.len(), "before": keys_before.len()}),
    );
    let agent = t.shared.agent_key.clone();
    let (id0, pid0) = t.shared.baseline_terms.get(&agent).copied().unwrap_or_default();
    let s = t.terminal_session(&agent)?;
    let (id1, pid1, _) = t.sess_info(&s);
    let has_marker = t.text(&s).contains(MARK_TERM);
    t.check(
        "restore.reload-pty",
        AREA,
        "After the in-process reload the agent terminal reattaches to the same live PTY with its output (no byte replay needed)",
        Some(id0 == id1 && pid0 == pid1 && has_marker),
        json!({"session": [id0, id1], "pid": [pid0, pid1], "marker": has_marker}),
    );
    let doc_entity_after = doc_entity(t)?;
    let (text, dirty, cursor) = doc_state(t)?;
    t.check(
        "restore.reload-dirty-doc",
        AREA,
        "Unsaved document edits survive the in-process reload (same Document entity, dirty)",
        Some(doc_entity_before == doc_entity_after && dirty && text == t.shared.doc_text),
        json!({"same_document_entity": doc_entity_before == doc_entity_after, "dirty": dirty}),
    );
    t.check(
        "doc.viewstate-rebuild",
        AREA,
        "Document cursor kept after the layout rebuild",
        Some(cursor == t.shared.doc_cursor),
        json!({"before": t.shared.doc_cursor, "after": cursor}),
    );

    // Undo history lives in the buffer: undo the typing, redo it.
    let doc = t.shared.doc_key.clone();
    t.focus_key(&doc);
    let panel = t.file_panel(&doc)?;
    let mode = t.h.cx.read_entity(&panel, |p, _| p.mode());
    t.settle(100);
    t.key("ctrl-z")?;
    t.settle(50);
    let (undone, dirty_after_undo, _) = doc_state(t)?;
    t.key("ctrl-y")?;
    t.settle(50);
    let (redone, _, _) = doc_state(t)?;
    if redone != t.shared.doc_text {
        // A redo group may be finer than the undo group; one more step.
        t.key("ctrl-shift-z")?;
        t.settle(50);
    }
    let (redone, dirty, _) = doc_state(t)?;
    t.check(
        "doc.undo",
        AREA,
        "Undo/redo of the typing still works after moves into Utilities and a layout rebuild",
        Some(undone != t.shared.doc_text && redone == t.shared.doc_text && dirty),
        json!({"mode": format!("{mode:?}"), "undo_changed_text": undone != t.shared.doc_text,
               "dirty_after_undo": dirty_after_undo, "redo_restored": redone == t.shared.doc_text}),
    );
    Ok(())
}

fn doc_entity(t: &mut Trial) -> anyhow::Result<u64> {
    let panel = t.file_panel(&t.shared.doc_key.clone())?;
    Ok(t.app(|_, cx| panel.read(cx).document().expect("a document").entity_id().as_u64()))
}

/// The split holding `group` in `placement`: (split node, index, children).
pub fn parent_split(
    t: &mut Trial,
    placement: DockPlacement,
    group: NodeId,
) -> Option<(NodeId, usize, usize, Vec<Option<f32>>)> {
    t.read(|ws, cx| {
        let area = ws.dock_area().read(cx);
        let tree = area.layout(placement)?;
        let mut found = None;
        tree.root().walk(&mut |node| {
            if let PaneRef::Split { children, sizes, .. } = node.kind()
                && let Some(ix) = children.iter().position(|c| c.id() == group)
            {
                found = Some((node.id(), ix, children.len(), sizes.iter().map(|s| s.map(f32::from)).collect()));
            }
        });
        found
    })
}
