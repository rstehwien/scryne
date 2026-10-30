//! Attention in a hidden area, crowded tabs and the overflow menu, the
//! picker, and opening an already-open file.

use std::time::Duration;

use anyhow::Context as _;
use gpui_kit::component::dock::DockPlacement;
use scryne_gpui_trial::{
    actions::OpenFile,
    attention::Attention,
    panels::{PanelKind, file::FileMode},
    sessions::Sessions,
};
use serde_json::json;

use crate::harness::*;

pub fn attention(t: &mut Trial) -> anyhow::Result<()> {
    let tunnel = t.panel_by_label("tunnel").context("tunnel panel")?.key.to_string();
    let s = t.terminal_session(&tunnel)?;
    let (_, pid_before, _) = t.sess_info(&s);
    // Start from a clean attention store so NextAttention has one target.
    t.app(|_, cx| {
        let attention = Attention::global(cx);
        let keys: Vec<_> = attention.read(cx).ordered().into_iter().map(|(k, _)| k).collect();
        attention.update(cx, |a, cx| keys.iter().for_each(|k| a.clear(k, cx)));
    });
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    t.set_dock(DockPlacement::Bottom, false);
    t.write(&s, "printf 'NEEDS_%s\\n' INPUT\n");
    let key = tunnel.clone();
    let raised = t.wait_until(Duration::from_secs(5), move |t| {
        let k = key.clone();
        t.app(|_, cx| Attention::global(cx).read(cx).get(&k).is_some())
    });
    t.settle(200);
    let hidden = t.read(|ws, cx| ws.hidden_attention(DockPlacement::Bottom, cx));
    let still_closed = !t.dock_open(DockPlacement::Bottom);
    let shot = t.shot("attn-hidden-area");
    t.check_shot(
        "attn.badge-on-hidden-area",
        "attention",
        "Watcher match (NEEDS_INPUT) in the collapsed Utilities area raises the status-bar hidden-attention count",
        Some(raised.is_some() && hidden >= 1 && still_closed),
        json!({"attn_ms": ms_opt(raised), "hidden_attention_utilities": hidden}),
        shot,
    );

    t.key("ctrl-shift-a")?;
    t.settle(250);
    let info = t.panel(&tunnel).context("tunnel after")?;
    let (_, pid_after, alive) = t.sess_info(&s);
    let text_has = t.text(&s).contains("NEEDS_INPUT");
    let focused = t.focused_key();
    let open = t.dock_open(DockPlacement::Bottom);
    let shot = t.shot("attn-revealed");
    t.check_shot(
        "attn.reveal",
        "attention",
        "NextAttention (ctrl-shift-a) opens Utilities and shows+focuses tunnel; same PTY, output intact",
        Some(open && info.visible && pid_before == pid_after && alive && text_has && focused.as_deref() == Some(&tunnel)),
        json!({"utilities_open": open, "visible": info.visible, "pid_before": pid_before, "pid_after": pid_after,
               "focused": focused, "output_has_marker": text_has}),
        shot,
    );
    Ok(())
}

pub fn crowded(t: &mut Trial) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let before = t.file_count();
    let started = std::time::Instant::now();
    for i in 1..=40 {
        let path = t.root.join(format!("repo-{i:03}/README.md"));
        t.open_file(&path)?;
    }
    let open_ms = ms(started.elapsed());
    t.settle(500);
    let after = t.file_count();
    let group = t.panel(&agent).context("agent")?.group;
    let in_group: Vec<_> = t.panels().into_iter().filter(|p| p.group == group).collect();
    let shot = t.shot("tabs-crowded");
    t.check_shot(
        "tabs.crowded",
        "tabs",
        "40 extra README.md tabs (duplicate names across repos) open in the agent's group",
        Some(after == before + 40 && in_group.len() >= 41),
        json!({"file_panels_before": before, "after": after, "tabs_in_group": in_group.len(), "open_40_ms": open_ms}),
        shot,
    );

    // Overflow menu: the skin's chevron button for this group.
    let want = format!("NamedInteger(\"tab-overflow\", {})", group.as_u64());
    let button = t.elements().into_iter().find(|e| last_id(e) == want);
    let mut ev = json!({"button_found": button.is_some()});
    let mut pass = false;
    let mut shot = None;
    if let Some(button) = button {
        let roles_before: Vec<String> = t.elements().iter().map(|e| format!("{:?}", e.role())).collect();
        t.click(center(button.bounds()));
        t.settle(300);
        shot = t.shot("tabs-overflow-menu");
        let els = t.elements();
        let items: Vec<_> = els
            .iter()
            .filter(|e| {
                let r = format!("{:?}", e.role());
                r.contains("MenuItem")
            })
            .cloned()
            .collect();
        let new_roles: Vec<String> = {
            let mut v: Vec<String> = els.iter().map(|e| format!("{:?}", e.role())).filter(|r| !roles_before.contains(r)).collect();
            v.dedup();
            v
        };
        ev["menu_items"] = json!(items.len());
        ev["tabs_in_group"] = json!(in_group.len());
        ev["new_roles"] = json!(new_roles);
        // Row 3 of the menu is the group's 4th tab (a README, not selected).
        let target = in_group.get(3).map(|p| p.key.to_string());
        let mut sorted = items.clone();
        sorted.sort_by(|a, b| f32::from(a.bounds().origin.y).total_cmp(&f32::from(b.bounds().origin.y)));
        if let (Some(item), Some(target)) = (sorted.get(3), target.clone()) {
            t.click(center(item.bounds()));
            t.settle(250);
            let selected = t.panels().into_iter().find(|p| p.group == group && p.selected).map(|p| p.key.to_string());
            ev["target"] = json!(target);
            ev["selected_after"] = json!(selected);
            pass = items.len() == in_group.len() && selected.as_deref() == Some(target.as_str());
        }
        ev["menu_lists_all_tabs_note"] = json!(
            "menu is scrollable (max 460 px): rows registered for hit-testing are counted; every row is built from the group's tabs"
        );
    }
    t.check_shot(
        "tabs.overflow",
        "tabs",
        "Crowded group exposes an overflow menu (Scryne skin) with one row per tab in the group; clicking a row selects that hidden tab",
        Some(pass),
        ev,
        shot,
    );
    let _ = t.key("escape");
    t.settle(100);

    // Duplicate names: what the workspace reports for the README tabs.
    let readmes: Vec<_> = t.panels().into_iter().filter(|p| p.kind == PanelKind::File && p.label.as_ref() == "README.md").collect();
    let details: std::collections::BTreeSet<_> = readmes.iter().map(|p| p.detail.to_string()).collect();
    t.check(
        "tabs.duplicate-labels",
        "tabs",
        "Duplicate README.md tabs carry a repository label: detail distinct per tab (shown as a dim suffix in the tab strip, e.g. \"README.md repo-036\", and in the overflow menu, picker and status bar; see tabs-crowded.png)",
        Some(details.len() == readmes.len() && readmes.len() >= 40),
        json!({"readme_tabs": readmes.len(), "distinct_details": details.len(), "sample": details.iter().take(3).collect::<Vec<_>>()}),
    );

    // Picker over the duplicates.
    t.key("ctrl-k")?;
    t.settle(200);
    let picker = t.read(|ws, _| ws.picker().clone());
    t.app(|window, cx| picker.update(cx, |p, cx| p.set_query("readme repo-033", window, cx)));
    t.settle(150);
    let first = t.app(|_, cx| picker.read(cx).entries().first().map(|e| e.detail.to_string()));
    let pshot = t.shot("picker-readme-repo-033");
    t.key("enter")?;
    t.settle(250);
    let focused = t.focused_key();
    t.check_shot(
        "picker.select",
        "picker",
        "Picker query 'readme repo-033' focuses that README tab",
        Some(focused.as_deref().is_some_and(|k| k.ends_with("repo-033/README.md"))),
        json!({"first_entry": first, "focused": focused}),
        pshot,
    );

    t.set_dock(DockPlacement::Bottom, false);
    t.key("ctrl-k")?;
    t.settle(200);
    t.app(|window, cx| picker.update(cx, |p, cx| p.set_query("tunnel", window, cx)));
    t.settle(100);
    t.key("enter")?;
    t.settle(250);
    let tunnel = t.panel_by_label("tunnel").context("tunnel")?;
    let util_open = t.dock_open(DockPlacement::Bottom);
    let shot = t.shot("picker-hidden-area");
    t.check_shot(
        "picker.hidden-area",
        "picker",
        "Picker 'tunnel' reveals the tab inside the collapsed Utilities area",
        Some(tunnel.visible && util_open),
        json!({"visible": tunnel.visible, "selected": tunnel.selected, "utilities_open": util_open}),
        shot,
    );

    // One file, one panel: OpenFile for a file that is already open.
    let target = t.root.join("repo-007/README.md").canonicalize()?;
    let before = t.file_count();
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    t.app(|window, cx| window.dispatch_action(Box::new(OpenFile { path: target.clone() }), cx));
    t.settle(200);
    let after = t.file_count();
    let focused = t.focused_key();
    let want = format!("file:{}", target.display());
    t.check(
        "doc.single-panel",
        "tabs",
        "OpenFile action for an already-open file focuses its panel instead of duplicating it",
        Some(after == before && focused.as_deref() == Some(want.as_str())),
        json!({"file_panels_before": before, "after": after, "focused": focused}),
    );
    Ok(())
}

/// Drop a terminal panel the trial added and stop its shell.
pub fn close_terminal(t: &mut Trial, key: &str) -> anyhow::Result<()> {
    let panel = t.terminal_panel(key)?;
    let s = t.terminal_session(key)?;
    let (sid, _, _) = t.sess_info(&s);
    let ws = t.ws.clone();
    t.app(|window, cx| {
        let area = ws.read(cx).dock_area().clone();
        area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
        Sessions::close(sid, cx);
        Attention::global(cx).update(cx, |a, cx| a.clear(key, cx));
    });
    t.settle(100);
    Ok(())
}

/// Readline keys that the workspace also binds (ctrl-w close tab, ctrl-k
/// picker, ctrl-b explorer) reach a focused terminal in the real workspace;
/// the terminal-safe ctrl-shift-k opens the picker from a terminal, ctrl-k
/// from an editor.
pub fn terminal_keys(t: &mut Trial) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let root = t.root.clone();
    let (key, _) = t.new_terminal(bash_norc("keys", &root, Some("$ "), &[]), DockPlacement::Center)?;
    t.focus_key(&key);
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    let picker = t.read(|ws, _| ws.picker().clone());

    // (check id, text typed, cursor moves, the key, the line bash prints)
    let cases: [(&str, &str, &[&str], &str, &str); 3] = [
        ("keys.terminal-ctrl-w", "echo aaa bbb", &[], "ctrl-w", "aaa"),
        ("keys.terminal-ctrl-k", "echo ccc ddd", &["left", "left", "left", "left"], "ctrl-k", "ccc"),
        ("keys.terminal-ctrl-b", "echo ef", &[], "ctrl-b", "eZf"),
    ];
    for (id, typed, moves, chord, want) in cases {
        let panels_before = t.panels().len();
        let explorer_before = t.dock_open(DockPlacement::Left);
        t.type_text(typed)?;
        for m in moves {
            t.key(m)?;
        }
        t.key(chord)?;
        if chord == "ctrl-b" {
            t.type_text("Z")?;
        }
        t.key("enter")?;
        let w = want.to_string();
        let got = t.wait_text(&s, Duration::from_secs(5), move |x| x.lines().any(|l| l.trim() == w));
        t.settle(100);
        let panels_after = t.panels().len();
        let explorer_after = t.dock_open(DockPlacement::Left);
        let picker_open = t.app(|_, cx| picker.read(cx).is_open());
        let focused = t.focused_key();
        let screen = t.screen(&s);
        let tail: Vec<&str> = screen.lines().filter(|l| !l.trim().is_empty()).rev().take(3).collect();
        t.check(
            id,
            "keys",
            &format!("{chord} in a focused terminal inside the workspace reaches the shell (typed '{typed}', bash prints '{want}') and fires no workspace action"),
            Some(
                got.is_some()
                    && panels_after == panels_before
                    && explorer_after == explorer_before
                    && !picker_open
                    && focused.as_deref() == Some(key.as_str()),
            ),
            json!({"output_ms": ms_opt(got), "panels": [panels_before, panels_after], "explorer_open": [explorer_before, explorer_after],
                   "picker_open": picker_open, "focused": focused, "screen_tail": tail}),
        );
        if picker_open {
            t.key("escape")?;
            t.settle(100);
        }
    }

    // Picker from the terminal with the terminal-safe chord.
    t.focus_key(&key);
    t.key("ctrl-shift-k")?;
    t.settle(150);
    let open = t.app(|_, cx| picker.read(cx).is_open());
    let shot = t.shot("picker-from-terminal");
    t.key("escape")?;
    t.settle(100);
    let closed = !t.app(|_, cx| picker.read(cx).is_open());
    t.check_shot(
        "picker.from-terminal",
        "picker",
        "ctrl-shift-k opens the picker while a terminal has focus (ctrl-k belongs to the shell there); escape closes it",
        Some(open && closed),
        json!({"opened": open, "closed_by_escape": closed}),
        shot,
    );

    // Picker from an editor with plain ctrl-k.
    let (fkey, fpanel) = t.open_file(&t.root.join("docs/tables.md"))?;
    t.app(|window, cx| fpanel.update(cx, |p, cx| p.set_mode(FileMode::Source, window, cx)));
    t.focus_key(&fkey);
    let focused = t.focused_key();
    t.key("ctrl-k")?;
    t.settle(150);
    let open = t.app(|_, cx| picker.read(cx).is_open());
    t.key("escape")?;
    t.settle(100);
    let closed = !t.app(|_, cx| picker.read(cx).is_open());
    t.check(
        "picker.from-editor",
        "picker",
        "ctrl-k opens the picker while a Markdown Source editor has focus; escape closes it",
        Some(focused.as_deref() == Some(fkey.as_str()) && open && closed),
        json!({"focused": focused, "opened": open, "closed_by_escape": closed}),
    );

    close_terminal(t, &key)
}
