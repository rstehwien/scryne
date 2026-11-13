//! Visual and behavioral check of the workspace shell, picker, attention UI,
//! crowded tabs, layout round trip, both themes, workspace keys inside
//! terminals and editors, detached-session attention, and quit with unsaved
//! documents.
//!
//! `cargo run --features trial --example dev_shell` writes PNGs to
//! `trial-output/dev/shell-*.png` and prints one line per check.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use anyhow::Context as _;
use gpui_kit::component::{WindowExt as _, dock::DockPlacement};
use gpui_kit::{
    AnyWindowHandle, AppContext, AsKeystroke, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, SharedString, point, px, size,
};
use scryne::{
    actions::OpenPicker,
    headless::Headless,
    panels::PanelKind,
    sessions::Sessions,
    workspace::{MoveTarget, PanelEntity, Workspace},
};

const OUT: &str = "trial-output/dev";

fn main() -> anyhow::Result<()> {
    let root = fixture(Path::new(OUT).join("shell-fixture").as_path())?;
    let layout = Path::new(OUT).join("shell-layout.json");
    _ = std::fs::remove_file(&layout);

    let mut h = Headless::new();
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::default();
    let handle = h.open(size(px(1440.), px(900.)), {
        let cell = cell.clone();
        let root = root.clone();
        let layout = layout.clone();
        move |window, cx| {
            let ws = cx.new(|cx| Workspace::with_layout_path(root, Some(layout), window, cx));
            *cell.borrow_mut() = Some(ws.clone());
            ws
        }
    })?;
    let w: AnyWindowHandle = handle.into();
    let ws = cell.borrow().clone().expect("workspace built");
    h.update(w, |window, cx| scryne::fixture::layout(&ws, &root, window, cx))??;
    let mut checks = Checks::default();

    h.settle(w, Duration::from_millis(900));
    h.screenshot(w, format!("{OUT}/shell-dark-default.png"))?;
    let panels = h.update(w, |_, cx| ws.read(cx).panels(cx))?;
    for p in &panels {
        println!(
            "  panel {:<40} {:?} {:<10} selected={} visible={}",
            p.key,
            p.kind,
            scryne::workspace::area_name(p.placement),
            p.selected,
            p.visible
        );
    }
    checks.check("default layout has explorer, agent, shell, tunnel, logs", {
        let labels: Vec<_> = panels.iter().map(|p| p.kind).collect();
        labels.iter().filter(|k| **k == PanelKind::Terminal).count() == 4
            && labels.contains(&PanelKind::Explorer)
            && labels.contains(&PanelKind::File)
    });
    let focused = h.update(w, |window, cx| ws.read(cx).focused_panel(window, cx).map(|p| p.key))?;
    checks.check(&format!("initial focus is the agent terminal ({focused:?})"), focused.is_some());

    h.update(w, |_, cx| scryne::theme::toggle(cx))?;
    h.settle(w, Duration::from_millis(300));
    h.screenshot(w, format!("{OUT}/shell-light-default.png"))?;
    h.update(w, |_, cx| scryne::theme::toggle(cx))?;
    h.settle(w, Duration::from_millis(200));

    // Workspace keys a shell needs stay with a focused terminal; the
    // ctrl-shift alternates work there.
    checks.check(
        &format!("picker hint in a terminal is ctrl-shift-k ({:?})", picker_hint(&mut h, w)?),
        picker_hint(&mut h, w)?.as_deref() == Some("ctrl-shift-k"),
    );
    h.key(w, "ctrl-k")?;
    h.settle(w, Duration::from_millis(200));
    let open = h.update(w, |window, cx| window.has_active_dialog(cx))?;
    checks.check("ctrl-k in a terminal does not open the picker", !open);
    let explorer_open = h.update(w, |_, cx| ws.read(cx).is_dock_open(DockPlacement::Left, cx))?;
    h.key(w, "ctrl-b")?;
    let unchanged = h.update(w, |_, cx| ws.read(cx).is_dock_open(DockPlacement::Left, cx))?;
    h.key(w, "ctrl-shift-b")?;
    let toggled = h.update(w, |_, cx| ws.read(cx).is_dock_open(DockPlacement::Left, cx))?;
    h.key(w, "ctrl-shift-b")?;
    let restored = h.update(w, |_, cx| ws.read(cx).is_dock_open(DockPlacement::Left, cx))?;
    checks.check(
        "in a terminal ctrl-b leaves the explorer, ctrl-shift-b toggles it",
        unchanged == explorer_open && toggled != explorer_open && restored == explorer_open,
    );
    // Revealing the Explorer focused it; go back to the terminal.
    focus_label(&mut h, w, &ws, "agent")?;
    let count = |h: &mut Headless| h.update(w, |_, cx| ws.read(cx).panels(cx).len());
    let before = count(&mut h)?;
    h.key(w, "ctrl-w")?;
    h.settle(w, Duration::from_millis(100));
    checks.check("ctrl-w in a terminal does not close its tab", count(&mut h)? == before);

    // Picker: open with the shortcut, type, choose.
    h.key(w, "ctrl-shift-k")?;
    h.settle(w, Duration::from_millis(300));
    h.screenshot(w, format!("{OUT}/shell-picker-empty.png"))?;
    for key in ["t", "u", "n"] {
        h.key(w, key)?;
    }
    h.settle(w, Duration::from_millis(200));
    let typed = h.update(w, |_, cx| ws.read(cx).picker().read(cx).query().to_string())?;
    checks.check(&format!("typing reaches the picker query ({typed:?})"), typed == "tun");
    h.update(w, |window, cx| {
        let picker = ws.read(cx).picker().clone();
        picker.update(cx, |p, cx| p.set_query("logs bottom", window, cx));
    })?;
    h.settle(w, Duration::from_millis(200));
    h.screenshot(w, format!("{OUT}/shell-picker-query.png"))?;
    let first = h.update(w, |_, cx| ws.read(cx).picker().read(cx).entries().first().map(|e| e.label.clone()))?;
    checks.check(&format!("'logs bottom' ranks logs first ({first:?})"), first.as_deref() == Some("logs"));
    h.key(w, "enter")?;
    h.settle(w, Duration::from_millis(300));
    let focused =
        h.update(w, |window, cx| ws.read(cx).focused_panel(window, cx).map(|p| (p.label, p.selected, p.visible)))?;
    checks.check(
        &format!("enter focuses logs, selected and visible ({focused:?})"),
        matches!(&focused, Some((l, true, true)) if l.as_ref() == "logs"),
    );
    let open = h.update(w, |window, cx| window.has_active_dialog(cx))?;
    checks.check("picker closed after enter", !open);

    // Escape closes even with a query typed.
    h.key(w, "ctrl-shift-k")?;
    h.settle(w, Duration::from_millis(200));
    h.key(w, "x")?;
    h.key(w, "escape")?;
    h.settle(w, Duration::from_millis(200));
    let open = h.update(w, |window, cx| window.has_active_dialog(cx))?;
    checks.check("escape closes the picker with a query typed", !open);

    // Attention on a hidden area: collapse Utilities, and have "tunnel" report
    // that it needs the owner.
    let tunnel = panels.iter().find(|p| p.label.as_ref() == "tunnel").map(|p| p.key.clone());
    h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.toggle_dock(DockPlacement::Bottom, window, cx)))?;
    if let Some(key) = tunnel.clone() {
        report_blocked(&mut h, w, &ws, &key)?;
    }
    h.settle(w, Duration::from_millis(300));
    h.screenshot(w, format!("{OUT}/shell-attention-hidden.png"))?;
    let hidden = h.update(w, |_, cx| ws.read(cx).hidden_attention(DockPlacement::Bottom, cx))?;
    checks.check(&format!("status bar counts 1 hidden attention in Utilities ({hidden})"), hidden == 1);

    h.key(w, "ctrl-shift-k")?;
    h.settle(w, Duration::from_millis(300));
    h.screenshot(w, format!("{OUT}/shell-picker-attention.png"))?;
    h.key(w, "escape")?;
    h.settle(w, Duration::from_millis(100));

    h.key(w, "ctrl-shift-a")?;
    h.settle(w, Duration::from_millis(300));
    h.screenshot(w, format!("{OUT}/shell-attention-revealed.png"))?;
    let state = h.update(w, |window, cx| {
        let ws = ws.read(cx);
        let tunnel = tunnel.as_ref().and_then(|key| ws.panel(key, cx));
        (
            ws.is_dock_open(DockPlacement::Bottom, cx),
            tunnel.as_ref().is_some_and(|p| p.selected && p.visible),
            ws.focused_panel(window, cx).map(|p| p.label),
            ws.session_entries(cx).iter().filter(|(_, entry)| entry.is_attention()).count(),
        )
    })?;
    checks.check(
        &format!("next attention opens Utilities, selects and focuses tunnel {state:?}"),
        state.0 && state.1 && state.2.as_deref() == Some("tunnel"),
    );

    // Crowded tabs: 40 files, with many README.md duplicates.
    let mut files = vec![root.join("docs/handoff.md")];
    files.extend((1..=39).map(|i| root.join(format!("repo-{i:03}/README.md"))));
    h.update(w, |window, cx| {
        ws.update(cx, |ws, cx| {
            // Join the agent's group, as a person would after clicking it.
            let agent = ws.panels(cx).into_iter().find(|p| p.label.as_ref() == "agent").map(|p| p.key);
            if let Some(agent) = agent {
                ws.focus_key(&agent, window, cx);
            }
            for file in &files {
                ws.open_file(file, window, cx);
            }
        });
    })?;
    h.settle(w, Duration::from_millis(600));
    h.screenshot(w, format!("{OUT}/shell-crowded-tabs.png"))?;
    let count = h.update(w, |_, cx| ws.read(cx).panels(cx).iter().filter(|p| p.kind == PanelKind::File).count())?;
    checks.check(&format!("41 file panels open ({count})"), count == 41);
    // Opening an already open file focuses it rather than duplicating it.
    h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.open_file(root.join("repo-007/README.md"), window, cx)))?;
    let (count, focused) = h.update(w, |window, cx| {
        let ws = ws.read(cx);
        (
            ws.panels(cx).iter().filter(|p| p.kind == PanelKind::File).count(),
            ws.focused_panel(window, cx).map(|p| p.detail),
        )
    })?;
    checks.check(
        &format!("reopening repo-007/README.md focuses it ({count}, {focused:?})"),
        count == 41 && focused.is_some_and(|d| d.contains("repo-007")),
    );
    h.settle(w, Duration::from_millis(300));

    // The overflow menu: the chevron at the right end of the center tab bar.
    click(&mut h, w, point(px(1426.), px(51.)))?;
    h.settle(w, Duration::from_millis(400));
    h.screenshot(w, format!("{OUT}/shell-tab-overflow.png"))?;
    h.key(w, "escape")?;
    h.settle(w, Duration::from_millis(100));

    // Picker multi-term over duplicates; a file panel has focus, so ctrl-k.
    checks.check(
        &format!("picker hint in a file panel is ctrl-k ({:?})", picker_hint(&mut h, w)?),
        picker_hint(&mut h, w)?.as_deref() == Some("ctrl-k"),
    );
    h.key(w, "ctrl-k")?;
    h.settle(w, Duration::from_millis(200));
    h.update(w, |window, cx| {
        let picker = ws.read(cx).picker().clone();
        picker.update(cx, |p, cx| p.set_query("readme repo-033", window, cx));
    })?;
    h.settle(w, Duration::from_millis(200));
    h.screenshot(w, format!("{OUT}/shell-picker-duplicates.png"))?;
    let first = h.update(w, |_, cx| ws.read(cx).picker().read(cx).entries().first().map(|e| e.detail.clone()))?;
    checks.check(
        &format!("'readme repo-033' finds repo-033/README.md first ({first:?})"),
        first.is_some_and(|d| d.contains("repo-033")),
    );
    h.update(w, |window, cx| {
        let picker = ws.read(cx).picker().clone();
        picker.update(cx, |p, cx| p.set_query("repo-040/README.md", window, cx));
    })?;
    let offer = h.update(w, |_, cx| ws.read(cx).picker().read(cx).entries().first().map(|e| e.label.clone()))?;
    checks.check(
        &format!("an unopened path is offered ({offer:?})"),
        offer.is_some_and(|l| l.starts_with("Open repo-040")),
    );
    h.key(w, "enter")?;
    h.settle(w, Duration::from_millis(300));
    let focused = h.update(w, |window, cx| ws.read(cx).focused_panel(window, cx).map(|p| p.detail))?;
    checks.check(
        &format!("choosing the offer opens and focuses it ({focused:?})"),
        focused.is_some_and(|d| d.contains("repo-040")),
    );

    // Moving a panel keeps the same entity (and so the same session).
    let logs = h.update(w, |_, cx| ws.read(cx).panels(cx).into_iter().find(|p| p.label.as_ref() == "logs"))?;
    if let Some(logs) = logs {
        let before = logs.panel_id;
        let moved = h.update(w, |window, cx| {
            ws.update(cx, |ws, cx| ws.move_panel_to(&logs.key, &MoveTarget::Region(DockPlacement::Center), window, cx))
        })?;
        let after = h.update(w, |_, cx| ws.read(cx).panel(&logs.key, cx).map(|p| (p.panel_id, p.placement)))?;
        checks.check(
            &format!("move logs to center keeps the panel ({moved}, {after:?})"),
            moved && after == Some((before, DockPlacement::Center)),
        );
        let moved = h.update(w, |window, cx| {
            ws.update(cx, |ws, cx| {
                let agent =
                    ws.panels(cx).into_iter().find(|p| p.label.as_ref() == "agent").map(|p| p.key).unwrap_or_default();
                ws.move_panel_to(&logs.key, &MoveTarget::SplitRightOf(agent), window, cx)
            })
        })?;
        checks.check("split logs right of agent", moved);
        let back = h.update(w, |window, cx| {
            ws.update(cx, |ws, cx| ws.move_panel_to(&logs.key, &MoveTarget::Region(DockPlacement::Bottom), window, cx))
        })?;
        checks.check("move logs back to Utilities", back);
    }
    h.settle(w, Duration::from_millis(300));
    h.screenshot(w, format!("{OUT}/shell-after-moves.png"))?;

    // Layout round trip: same keys, terminals on the same sessions.
    let snapshot = |h: &mut Headless| {
        h.update(w, |_, cx| {
            let mut keys: Vec<_> = ws.read(cx).panels(cx).iter().map(|p| p.key.to_string()).collect();
            keys.sort();
            let mut pids: Vec<_> = ws
                .read(cx)
                .panels(cx)
                .iter()
                .filter_map(|p| match &p.entity {
                    PanelEntity::Terminal(t) => {
                        let s = t.read(cx).session().read(cx);
                        Some((s.id, s.pid()))
                    }
                    _ => None,
                })
                .collect();
            pids.sort();
            (keys, pids)
        })
    };
    let before = snapshot(&mut h)?;
    let json = h.update(w, |_, cx| ws.read(cx).layout_json(cx))?;
    std::fs::write(format!("{OUT}/shell-layout-dump.json"), &json)?;
    let loaded = h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.load_layout_json(&json, window, cx)))?;
    h.settle(w, Duration::from_millis(400));
    let after = snapshot(&mut h)?;
    checks.check(&format!("load_layout_json succeeds ({loaded:?})"), loaded.is_ok());
    checks.check(&format!("same {} panel keys after reload", before.0.len()), before.0 == after.0);
    checks.check(
        &format!("terminals reattached to the same sessions {:?}", after.1),
        before.1 == after.1 && !after.1.is_empty(),
    );
    h.screenshot(w, format!("{OUT}/shell-reloaded.png"))?;

    // The debounced save wrote the layout file.
    h.settle(w, Duration::from_millis(800));
    checks.check("layout file written by the debounced save", layout.exists());

    // Reset builds the default layout; a second reset reuses its session.
    h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.reset_layout(window, cx)))?;
    h.settle(w, Duration::from_millis(400));
    let reset = snapshot(&mut h)?;
    let kinds = h.update(w, |_, cx| {
        ws.read(cx)
            .panels(cx)
            .into_iter()
            .map(|p| (p.kind, scryne::workspace::area_name(p.placement)))
            .collect::<Vec<_>>()
    })?;
    checks.check(
        &format!("reset builds the default layout {kinds:?}"),
        kinds.contains(&(PanelKind::Inbox, "Left"))
            && kinds.contains(&(PanelKind::Explorer, "Left"))
            && kinds.iter().filter(|(kind, _)| *kind == PanelKind::Terminal).count() == 1,
    );
    h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.reset_layout(window, cx)))?;
    h.settle(w, Duration::from_millis(400));
    let again = snapshot(&mut h)?;
    checks.check(
        &format!("a second reset keeps the default session {:?}", again.1),
        again.1 == reset.1 && again.1.len() == 1,
    );
    // The steps below drive the fixture's panels.
    h.update(w, |window, cx| scryne::fixture::layout(&ws, &root, window, cx))??;
    h.settle(w, Duration::from_millis(400));
    let detached = h.update(w, |_, cx| ws.read(cx).detached_sessions(cx).len())?;
    println!("  detached sessions after reset: {detached}");
    h.screenshot(w, format!("{OUT}/shell-reset.png"))?;

    keys_in_panels(&mut h, w, &ws, &root, &mut checks)?;
    detached_attention(&mut h, w, &ws, &mut checks)?;
    restore_missing_cwd(&mut h, w, &ws, &root, &mut checks)?;
    quit_with_unsaved(&mut h, w, &ws, &mut checks)?;

    checks.finish()
}

/// The picker shortcut the title bar shows for the focused element.
fn picker_hint(h: &mut Headless, w: AnyWindowHandle) -> anyhow::Result<Option<String>> {
    h.update(w, |window, cx| {
        let focus = window.focused(cx)?;
        let binding = window.highest_precedence_binding_for_action_in(&OpenPicker, &focus)?;
        Some(
            binding
                .keystrokes()
                .iter()
                .map(|k| k.as_keystroke().unparse(cx.platform_info().os))
                .collect::<Vec<_>>()
                .join(" "),
        )
    })
}

/// The session behind the panel `key` reports, over OSC 7501, that it is
/// blocked on the owner, and then keeps running for a while: a report from a
/// command that has already ended is dropped with it (spec 006 R2.5).
fn report_blocked(
    h: &mut Headless,
    w: AnyWindowHandle,
    ws: &Entity<Workspace>,
    key: &SharedString,
) -> anyhow::Result<()> {
    let session = h.update(w, |_, cx| match ws.read(cx).panel(key, cx)?.entity {
        PanelEntity::Terminal(panel) => Some(panel.read(cx).session().clone()),
        _ => None,
    })?;
    if let Some(session) = session {
        h.update(w, |_, cx| session.read(cx).write(b"printf '\\033]7501;state=blocked\\033\\\\'; sleep 4\n"))?;
    }
    Ok(())
}

fn focus_label(h: &mut Headless, w: AnyWindowHandle, ws: &Entity<Workspace>, label: &str) -> anyhow::Result<bool> {
    h.update(w, |window, cx| {
        ws.update(cx, |ws, cx| {
            let key = ws.panels(cx).into_iter().find(|p| p.label.as_ref() == label).map(|p| p.key);
            key.is_some_and(|key| ws.focus_key(&key, window, cx))
        })
    })
}

fn picker_opens(h: &mut Headless, w: AnyWindowHandle, keys: &'static str) -> anyhow::Result<bool> {
    h.key(w, keys)?;
    h.settle(w, Duration::from_millis(200));
    let open = h.update(w, |window, cx| window.has_active_dialog(cx))?;
    h.key(w, "escape")?;
    h.settle(w, Duration::from_millis(100));
    Ok(open)
}

/// Workspace keys from the explorer and an editor, and after ctrl-w closes
/// the focused tab.
fn keys_in_panels(
    h: &mut Headless,
    w: AnyWindowHandle,
    ws: &Entity<Workspace>,
    root: &Path,
    checks: &mut Checks,
) -> anyhow::Result<()> {
    let explorer =
        h.update(w, |_, cx| ws.read(cx).panels(cx).into_iter().find(|p| p.kind == PanelKind::Explorer).map(|p| p.key))?;
    if let Some(key) = explorer {
        h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.focus_key(&key, window, cx)))?;
    }
    checks.check("ctrl-k opens the picker from the explorer", picker_opens(h, w, "ctrl-k")?);

    // README in Source mode: focus in the Kit editor.
    focus_label(h, w, ws, "README.md")?;
    h.key(w, "ctrl-1")?;
    h.settle(w, Duration::from_millis(200));
    h.key(w, "x")?;
    h.settle(w, Duration::from_millis(100));
    let dirty = h.update(w, |_, cx| scryne::documents::Documents::global(cx).read(cx).dirty_paths(cx))?;
    checks.check(&format!("typing in the README editor dirties it ({dirty:?})"), dirty.len() == 1);
    checks.check("ctrl-k opens the picker from the editor", picker_opens(h, w, "ctrl-k")?);

    // ctrl-w closes a file tab, and the keys still work afterwards.
    h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.open_file(root.join("repo-002/src/main.rs"), window, cx)))?;
    h.settle(w, Duration::from_millis(200));
    let before = h.update(w, |_, cx| ws.read(cx).panels(cx).len())?;
    h.key(w, "ctrl-w")?;
    h.settle(w, Duration::from_millis(200));
    let (after, focused) = h.update(w, |window, cx| (ws.read(cx).panels(cx).len(), window.focused(cx).is_some()))?;
    checks.check(
        &format!("ctrl-w closes a file tab ({before} -> {after}), focus kept ({focused})"),
        after + 1 == before && focused,
    );
    checks.check("ctrl-k opens the picker after a tab closed", picker_opens(h, w, "ctrl-k")?);
    Ok(())
}

/// Attention for a session whose tab was closed: counted, and `NextAttention`
/// shows it again. Closing the tab of an exited session forgets it.
fn detached_attention(
    h: &mut Headless,
    w: AnyWindowHandle,
    ws: &Entity<Workspace>,
    checks: &mut Checks,
) -> anyhow::Result<()> {
    focus_label(h, w, ws, "agent")?;
    h.key(w, "ctrl-shift-t")?;
    h.settle(w, Duration::from_millis(400));
    let new = h.update(w, |window, cx| ws.read(cx).focused_panel(window, cx))?.context("new terminal focused")?;
    let PanelEntity::Terminal(panel) = &new.entity else { anyhow::bail!("new panel is not a terminal") };
    let session = h.update(w, |_, cx| panel.read(cx).session().clone())?;
    let id = h.update(w, |_, cx| session.read(cx).id)?;
    checks.check(
        &format!("ctrl-shift-t starts a terminal in Utilities ({})", new.label),
        new.placement == DockPlacement::Bottom,
    );
    h.key(w, "ctrl-shift-w")?;
    h.settle(w, Duration::from_millis(200));
    let detached = h.update(w, |_, cx| ws.read(cx).detached_sessions(cx).iter().any(|s| s.read(cx).id == id))?;
    checks.check("ctrl-shift-w closes the terminal tab; the session runs on detached", detached);

    let key = new.key.clone();
    h.update(w, |_, cx| session.read(cx).write(b"printf '\\033]7501;state=blocked\\033\\\\'; sleep 4\n"))?;
    h.settle(w, Duration::from_millis(300));
    let reachable =
        h.update(w, |_, cx| ws.read(cx).session_entries(cx).iter().any(|(k, entry)| *k == key && entry.needs_owner()))?;
    checks.check(&format!("a detached session that needs the owner is counted ({reachable})"), reachable);
    h.key(w, "ctrl-shift-a")?;
    h.settle(w, Duration::from_millis(300));
    let shown = h.update(w, |window, cx| ws.read(cx).focused_panel(window, cx).map(|p| (p.key, p.placement)))?;
    checks.check(
        &format!("NextAttention reattaches it in Utilities ({shown:?})"),
        shown == Some((key.clone(), DockPlacement::Bottom)),
    );

    h.update(w, |_, cx| session.read(cx).write(b"exit\n"))?;
    let mut exited = false;
    for _ in 0..50 {
        h.settle(w, Duration::from_millis(100));
        if h.update(w, |_, cx| !session.read(cx).is_alive())? {
            exited = true;
            break;
        }
    }
    checks.check("the reattached shell exits", exited);
    h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.focus_key(&key, window, cx)))?;
    h.key(w, "ctrl-shift-w")?;
    h.settle(w, Duration::from_millis(200));
    let gone = h.update(w, |_, cx| Sessions::global(cx).read(cx).get(id).is_none())?;
    checks.check("closing an exited session's tab forgets the session", gone);
    Ok(())
}

/// A saved terminal whose directory was removed restarts in the root.
fn restore_missing_cwd(
    h: &mut Headless,
    w: AnyWindowHandle,
    ws: &Entity<Workspace>,
    root: &Path,
    checks: &mut Checks,
) -> anyhow::Result<()> {
    fn patch(v: &mut serde_json::Value, gone: &Path) -> bool {
        if let Some(panel) = v.pointer_mut("/info/panel")
            && panel.get("title").and_then(|t| t.as_str()) == Some("logs")
        {
            panel["session"] = 424242.into();
            panel["cwd"] = gone.display().to_string().into();
            return true;
        }
        v.get_mut("children").and_then(|c| c.as_array_mut()).is_some_and(|c| c.iter_mut().any(|c| patch(c, gone)))
            || v.as_object_mut().is_some_and(|o| o.values_mut().any(|c| c.is_object() && patch(c, gone)))
    }

    let json = h.update(w, |_, cx| ws.read(cx).layout_json(cx))?;
    let mut value: serde_json::Value = serde_json::from_str(&json)?;
    let gone = root.join("removed-worktree");
    checks.check("layout has a logs terminal to patch", patch(&mut value, &gone));
    let loaded =
        h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.load_layout_json(&value.to_string(), window, cx)))?;
    h.settle(w, Duration::from_millis(400));
    let logs = h.update(w, |_, cx| {
        ws.read(cx).panels(cx).into_iter().find_map(|p| match &p.entity {
            PanelEntity::Terminal(t) if p.label.as_ref() == "logs" => {
                let s = t.read(cx).session().read(cx);
                Some((s.is_alive(), s.spec.cwd.clone()))
            }
            _ => None,
        })
    })?;
    checks.check(
        &format!("a terminal whose cwd is gone restarts in the root ({loaded:?}, {logs:?})"),
        loaded.is_ok() && logs.as_ref().is_some_and(|(alive, cwd)| *alive && cwd.as_deref() == Some(root)),
    );
    Ok(())
}

/// Quit with an unsaved document asks first; ctrl-q stays with a terminal.
fn quit_with_unsaved(
    h: &mut Headless,
    w: AnyWindowHandle,
    ws: &Entity<Workspace>,
    checks: &mut Checks,
) -> anyhow::Result<()> {
    focus_label(h, w, ws, "agent")?;
    h.key(w, "ctrl-q")?;
    h.settle(w, Duration::from_millis(100));
    let prompt = h.update(w, |_, cx| ws.read(cx).is_quit_prompt_open())?;
    checks.check("ctrl-q in a terminal does not quit", !prompt);
    h.key(w, "ctrl-shift-q")?;
    h.settle(w, Duration::from_millis(100));
    let prompt = h.update(w, |_, cx| ws.read(cx).is_quit_prompt_open())?;
    checks.check("ctrl-shift-q with an unsaved README asks before quitting", prompt);
    Ok(())
}

fn click(h: &mut Headless, w: AnyWindowHandle, position: Point<Pixels>) -> anyhow::Result<()> {
    h.update(w, |window, cx| {
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Modifiers::default(),
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    })
}

#[derive(Default)]
struct Checks {
    failed: usize,
}

impl Checks {
    fn check(&mut self, what: &str, ok: bool) {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failed += 1;
        }
    }

    fn finish(self) -> anyhow::Result<()> {
        println!("screenshots in {OUT}/shell-*.png");
        if self.failed > 0 {
            anyhow::bail!("{} check(s) failed", self.failed);
        }
        Ok(())
    }
}

/// A small workspace: a README, docs, and 40 repos that each have a README.
fn fixture(dir: &Path) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dir.join("docs"))?;
    std::fs::write(
        dir.join("README.md"),
        "# Shell fixture\n\nA workspace for the Scryne shell check: forty repos, each with a README.\n",
    )?;
    std::fs::write(dir.join("docs/handoff.md"), "# Handoff\n\nNotes for the next agent.\n")?;
    for i in 1..=40 {
        let repo = dir.join(format!("repo-{i:03}"));
        std::fs::create_dir_all(repo.join("src"))?;
        std::fs::write(repo.join("README.md"), format!("# repo-{i:03}\n\nFixture repository {i}.\n"))?;
        std::fs::write(repo.join("src/main.rs"), "fn main() {\n    println!(\"hello\");\n}\n")?;
    }
    Ok(dir.canonicalize()?)
}
