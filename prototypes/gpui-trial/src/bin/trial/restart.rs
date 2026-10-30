//! "App restart": a second, independent GPUI app in the same process loads
//! the saved layout file the way `Workspace::new` does at startup.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

use anyhow::Context as _;
use gpui_kit::*;
use scryne_gpui_trial::{
    headless::Headless,
    workspace::{PanelEntity, Workspace, area_name},
};
use serde_json::json;

use crate::{harness::*, layout::MARK_DOC};

pub fn restart(t: &mut Trial) -> anyhow::Result<()> {
    let json = t.read(|ws, cx| ws.layout_json(cx));
    let path = t.out.join("layout-saved.json");
    std::fs::write(&path, &json)?;
    let structure = |panels: &[scryne_gpui_trial::workspace::PanelInfo]| -> Vec<(String, &'static str)> {
        panels.iter().map(|p| (p.key.to_string(), area_name(p.placement))).collect()
    };
    let before_panels = t.panels();
    let before = structure(&before_panels);
    let mut pids_before = BTreeMap::new();
    for p in &before_panels {
        if let PanelEntity::Terminal(panel) = &p.entity {
            let s = t.h.cx.read_entity(panel, |p, _| p.session().clone());
            pids_before.insert(p.key.to_string(), t.sess_info(&s).1);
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
    for p in &after_panels {
        if let PanelEntity::Terminal(panel) = &p.entity {
            let (pid, alive) = h.cx.read_entity(panel, |p, cx| {
                let s = p.session().read(cx);
                (s.pid(), s.is_alive())
            });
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
    let kept = doc_text.starts_with(MARK_DOC);
    t.check(
        "restore.restart-dirty-doc",
        "restore",
        "Unsaved document edits survive an app restart (not implemented: no scratch persistence; expected FAIL)",
        Some(kept && doc_dirty),
        json!({"unsaved_edit_present": kept, "dirty": doc_dirty, "doc_found": !doc_text.is_empty()}),
    );
    // Stop the restarted shells before the app is dropped.
    h.update(w, |_, cx| {
        let ids: Vec<u64> = scryne_gpui_trial::sessions::Sessions::global(cx).read(cx).all().iter().map(|s| s.read(cx).id).collect();
        for id in ids {
            scryne_gpui_trial::sessions::Sessions::close(id, cx);
        }
    })?;
    Ok(())
}
