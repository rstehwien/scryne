//! The Inbox (spec 010): fake agents in two projects, plain `bash --norc`
//! sessions that print OSC 7501 themselves, as in `reports.rs`. Real agents
//! are the owner's checks.

use std::{path::Path, time::Duration};

use gpui_kit::component::dock::DockPlacement;
use gpui_kit::{
    Action, AppContext as _, Entity, Focusable as _, Modifiers, MouseMoveEvent, Pixels, PlatformInput, point, px,
};
use scryne::{
    actions::MinimizeInbox,
    panels::{
        InboxPanel,
        inbox::{
            self as inbox_mod, ClearStatus, Dismiss, DismissAllDone, Item, Line, ROW_HEIGHT,
            model::{Counts, Group},
            size::{HEADER_HEIGHT, LIST_PADDING, SLOT_MIN},
        },
    },
    sessions::{
        ShellSpec, TerminalSession,
        status::{self, Source, Status},
    },
    workspace::{PanelEntity, projects::ProjectId},
};
use serde_json::json;

use crate::harness::{Trial, WINDOW, bash_norc, center, last_id};

const AREA: &str = "inbox";
/// `Allow edit of src/main.rs?`, the blocked report's `msg`.
const MSG: &str = "Allow edit of src/main.rs?";
const MSG_B64: &str = "QWxsb3cgZWRpdCBvZiBzcmMvbWFpbi5ycz8=";

/// A fake agent in a project.
pub struct Agent {
    pub key: String,
    pub id: u64,
    pub s: Entity<TerminalSession>,
}

pub fn inbox(t: &mut Trial) -> anyhow::Result<()> {
    if t.shared.agent_key.is_empty()
        && let Some(panel) = t.panel_by_label("agent")
    {
        t.shared.agent_key = panel.key.to_string();
    }
    let base = t.out.join("inbox");
    let _ = std::fs::remove_dir_all(&base);
    let (dir_a, dir_b) = (base.join("alpha"), base.join("beta"));
    for dir in [&dir_a, &dir_b] {
        std::fs::create_dir_all(dir)?;
    }
    let (dir_a, dir_b) = (dir_a.canonicalize()?, dir_b.canonicalize()?);
    let (a, b) = (new_project(t, "inbox-alpha", &dir_a), new_project(t, "inbox-beta", &dir_b));
    let agent = t.shared.agent_key.clone();
    // Focus reads a session only in the active window.
    t.app(|window, _| window.activate_window());
    t.focus_key(&agent);
    let a1 = fake_agent(t, "alpha-one", &dir_a, a)?;
    let a2 = fake_agent(t, "alpha-two", &dir_a, a)?;
    let b1 = fake_agent(t, "beta-one", &dir_b, b)?;
    t.focus_key(&agent);
    away(t);
    // Rows earlier sections left (a watch pattern's needs-input, say) go,
    // through the Inbox's own actions, so that the hidden single header
    // and the empty Inbox can be checked. No later section reads them.
    let others: Vec<Line> = lines(t).into_iter().filter(|line| matches!(line, Line::Row { .. })).collect();
    for line in &others {
        if let Line::Row { session, group, .. } = line {
            match group {
                Group::NeedsYou => dispatch(t, ClearStatus { session: *session }),
                Group::Done => dispatch(t, Dismiss { session: *session }),
            }
        }
    }
    let emptied = t.wait_until(Duration::from_secs(5), |t| lines(t).is_empty()).is_some();
    t.metrics.insert("inbox_rows_cleared_before".into(), json!({"rows": others.len(), "emptied": emptied}));

    let result = (|| -> anyhow::Result<()> {
        blocked(t, &a1, a)?;
        done(t, &a1)?;
        dismiss_all(t, &a1, &a2, &b1)?;
        order(t, &a1, &a2, &b1, a, b)?;
        collapse(t, &a1, &a2, &b1, a)?;
        enter_in_focus_mode(t, &a1, &b1, a, b)?;
        focus_key(t, &a1, &a2)?;
        height(t, &a1, &a2, &b1)?;
        leave_missed(t, &b1)?;
        minimize(t, &a1, &a2)
    })();

    // Put things back.
    t.focus_key(&agent);
    for fake in [&a1, &a2, &b1] {
        crate::workspace::close_terminal(t, &fake.key)?;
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
    result
}

pub fn new_project(t: &mut Trial, name: &str, dir: &Path) -> ProjectId {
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

pub fn fake_agent(t: &mut Trial, title: &str, dir: &Path, project: ProjectId) -> anyhow::Result<Agent> {
    let spec = ShellSpec { project: Some(project), ..bash_norc(title, dir, Some("$ "), &[]) };
    let (key, _) = t.new_terminal(spec, DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    let id = t.sess_info(&s).0;
    Ok(Agent { key, id, s })
}

/// Types `printf` for one OSC 7501 report into a fake agent's shell, and
/// waits for its status.
pub fn report(t: &mut Trial, fake: &Agent, fields: &str, want: Status) -> bool {
    t.write(&fake.s, &format!("printf '\\033]7501;{fields}\\033\\\\'\n"));
    let s = fake.s.clone();
    t.wait_until(Duration::from_secs(5), move |t| t.h.cx.read_entity(&s, |s, _| s.status().status()) == want).is_some()
}

fn status_of(t: &mut Trial, fake: &Agent) -> (Status, Source) {
    t.h.cx.read_entity(&fake.s, |s, _| (s.status().status(), s.status().source()))
}

fn inbox_panel(t: &mut Trial) -> Option<Entity<InboxPanel>> {
    t.panels().into_iter().find_map(|info| match info.entity {
        PanelEntity::Inbox(inbox) => Some(inbox),
        _ => None,
    })
}

fn lines(t: &mut Trial) -> Vec<Line> {
    let Some(inbox) = inbox_panel(t) else { return Vec::new() };
    t.app(|_, cx| inbox.read(cx).lines(cx))
}

/// The row of session `id`, as drawn.
fn row(t: &mut Trial, id: u64) -> Option<Line> {
    lines(t).into_iter().find(|line| matches!(line, Line::Row { session, .. } if *session == id))
}

fn wait_row(t: &mut Trial, id: u64, want: impl Fn(Option<&Line>) -> bool) -> bool {
    t.wait_until(Duration::from_secs(5), move |t| want(row(t, id).as_ref())).is_some()
}

fn in_group(line: Option<&Line>, want: Group) -> bool {
    matches!(line, Some(Line::Row { group, .. }) if *group == want)
}

/// The order of what shows: headers by project, rows by session.
fn order_of(lines: &[Line]) -> Vec<Item> {
    lines.iter().map(Line::item).collect()
}

/// Dispatch `action` from the Inbox, as its menus do.
fn dispatch(t: &mut Trial, action: impl Action) {
    if let Some(inbox) = inbox_panel(t) {
        t.app(|window, cx| {
            let focus = inbox.read(cx).focus_handle(cx);
            focus.dispatch_action(&action, window, cx);
        });
    }
    t.settle(100);
}

/// The pointer leaves the Inbox, so that its order is not kept (R2.5).
pub fn away(t: &mut Trial) {
    let position = point(px(WINDOW.0 * 0.6), px(WINDOW.1 * 0.4));
    t.mouse(PlatformInput::MouseMove(MouseMoveEvent {
        position,
        pressed_button: None,
        modifiers: Modifiers::default(),
    }));
    t.settle(60);
}

pub fn drawn(t: &mut Trial, id: &str) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
    let want = format!("Name(\"{id}\")");
    t.elements().into_iter().find(|e| last_id(e) == want).map(|e| e.bounds())
}

/// R1, R3, R4.1: a blocked agent's row is under its project in Needs you,
/// with its `msg`; a click goes to its tab and changes no status; `working`
/// takes the row away.
fn blocked(t: &mut Trial, a1: &Agent, a: ProjectId) -> anyhow::Result<()> {
    let sent = report(t, a1, &format!("state=blocked:kind=permission:msg={MSG_B64}"), Status::NeedsPermission);
    let shown = wait_row(t, a1.id, |line| in_group(line, Group::NeedsYou));
    let line = row(t, a1.id);
    let (project, detail) = match &line {
        Some(Line::Row { project, detail, .. }) => (Some(*project), detail.to_string()),
        _ => (None, String::new()),
    };
    let row_id = format!("inbox-row:{}", a1.key);
    let bounds = drawn(t, &row_id);
    let badge = drawn(t, &format!("badge-inbox:{}:needs-permission", a1.key)).is_some();
    let mut went = false;
    if let Some(bounds) = bounds {
        t.click(center(bounds));
        t.settle(200);
        went = t.focused_key().as_deref() == Some(a1.key.as_str());
    }
    let kept = status_of(t, a1).0 == Status::NeedsPermission;
    away(t);
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let working = report(t, a1, "state=working", Status::Working);
    let left = wait_row(t, a1.id, |line| line.is_none());
    t.check(
        "inbox.blocked",
        AREA,
        "A fake agent's blocked report gives it a row under its project in Needs you with its badge and its `msg`; a click on the row focuses its tab and changes no status; `working` takes the row away",
        Some(sent && shown && project == Some(a) && detail == MSG && bounds.is_some() && badge && went && kept && working && left),
        json!({"needs_row": shown, "under_its_project": project == Some(a), "detail": detail, "drawn": bounds.is_some(), "badge": badge,
               "click_focused_tab": went, "status_kept": kept, "left_on_working": left}),
    );
    Ok(())
}

/// R1.1, R1.2, R4.3, R4.8: a `done` row stays after focus reads it, leaves
/// on typing, and leaves on Dismiss, which sets `idle` "cleared by you".
fn done(t: &mut Trial, a1: &Agent) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    let sent = report(t, a1, "state=done", Status::Done);
    let shown = wait_row(t, a1.id, |line| in_group(line, Group::Done));
    let unread = matches!(row(t, a1.id), Some(Line::Row { unread: true, .. }));
    t.focus_key(&a1.key);
    t.settle(1300);
    let read = !t.h.cx.read_entity(&a1.s, |s, _| s.status().unread());
    let stays = in_group(row(t, a1.id).as_ref(), Group::Done);
    t.key("a")?;
    let typed = wait_row(t, a1.id, |line| line.is_none());
    t.key("backspace")?;
    t.focus_key(&agent);
    let again = report(t, a1, "state=done", Status::Done) && wait_row(t, a1.id, |line| in_group(line, Group::Done));
    dispatch(t, Dismiss { session: a1.id });
    let dismissed = wait_row(t, a1.id, |line| line.is_none());
    let (after, source) = status_of(t, a1);
    let words = status::describe(after, source).unwrap_or_default();
    t.check(
        "inbox.done",
        AREA,
        "A fake agent's `done` gives a Done row, unread; it stays once focus reads the session, and leaves on typing; a second `done`'s row leaves on Dismiss, which sets `idle` described as cleared by you",
        Some(sent && shown && unread && read && stays && typed && again && dismissed && after == Status::Idle && source == Source::Manual && words == "Idle (cleared by you)"),
        json!({"done_row": shown, "unread": unread, "read_by_focus": read, "stays_after_focus": stays, "left_on_typing": typed,
               "done_again": again, "left_on_dismiss": dismissed, "status_after": words}),
    );
    Ok(())
}

/// R4.3: Dismiss all done takes every Done row and leaves Needs you.
fn dismiss_all(t: &mut Trial, a1: &Agent, a2: &Agent, b1: &Agent) -> anyhow::Result<()> {
    let sent = report(t, a1, "state=done", Status::Done)
        && report(t, b1, "state=done", Status::Done)
        && report(t, a2, "state=blocked:kind=permission", Status::NeedsPermission);
    let all = wait_row(t, a1.id, |line| in_group(line, Group::Done))
        && wait_row(t, b1.id, |line| in_group(line, Group::Done))
        && wait_row(t, a2.id, |line| in_group(line, Group::NeedsYou));
    dispatch(t, DismissAllDone);
    let done_left = wait_row(t, a1.id, |line| line.is_none()) && wait_row(t, b1.id, |line| line.is_none());
    let any_done = lines(t).iter().any(|line| matches!(line, Line::Row { group: Group::Done, .. }));
    let needs_kept = in_group(row(t, a2.id).as_ref(), Group::NeedsYou);
    let cleared = report(t, a2, "state=working", Status::Working) && wait_row(t, a2.id, |line| line.is_none());
    t.check(
        "inbox.dismiss-all-done",
        AREA,
        "Dismiss all done, from the Inbox header's menu, empties Done in both projects and leaves the Needs you row",
        Some(sent && all && done_left && !any_done && needs_kept && cleared),
        json!({"rows_shown": all, "done_left": done_left, "any_done_row": any_done, "needs_kept": needs_kept}),
    );
    Ok(())
}

/// R2.2, R2.4, R2.3: headers sort by their most urgent row, the longest
/// waiting first; with one project's rows only, its header hides; a
/// project's Needs you rows come before its Done rows.
fn order(t: &mut Trial, a1: &Agent, a2: &Agent, b1: &Agent, a: ProjectId, b: ProjectId) -> anyhow::Result<()> {
    away(t);
    let others = lines(t).len();
    let mut ok = report(t, a1, "state=done", Status::Done);
    ok &= report(t, b1, "state=blocked", Status::NeedsInput);
    ok &= report(t, a2, "state=blocked", Status::NeedsInput);
    ok &= wait_row(t, a2.id, |line| line.is_some());
    // Others' headers, from earlier sections, may come before or after.
    let ours = |t: &mut Trial| -> Vec<Item> {
        order_of(&lines(t))
            .into_iter()
            .filter(|item| match item {
                Item::Header(project) => *project == a || *project == b,
                Item::Row(id) => [a1.id, a2.id, b1.id].contains(id),
            })
            .collect()
    };
    let two = ours(t);
    let want_two = vec![Item::Header(b), Item::Row(b1.id), Item::Header(a), Item::Row(a2.id), Item::Row(a1.id)];
    ok &= report(t, b1, "state=working", Status::Working);
    ok &= wait_row(t, b1.id, |line| line.is_none());
    let one = lines(t);
    let single = others == 0;
    let want_one = vec![Item::Row(a2.id), Item::Row(a1.id)];
    let one_ok = single && order_of(&one) == want_one;
    t.check(
        "inbox.order",
        AREA,
        "A project with a Needs you row sorts before one with only Done rows even when that Done row is older, and of two needing projects the longer waiting comes first; within a project Needs you comes before Done; with one project's rows only, the header hides",
        Some(ok && two == want_two && one_ok),
        json!({"two_projects": format!("{two:?}"), "want": format!("{want_two:?}"), "one_project": format!("{:?}", order_of(&one)),
               "single_checked": single, "other_rows_before": others}),
    );
    Ok(())
}

/// R2.6: a collapsed header shows its most urgent row's badge, the layout
/// keeps it collapsed, and → and ← expand and collapse it.
fn collapse(t: &mut Trial, a1: &Agent, a2: &Agent, b1: &Agent, a: ProjectId) -> anyhow::Result<()> {
    // Two projects' rows, so that headers show: A2 needs input, A1 is done.
    let mut ok = report(t, b1, "state=done", Status::Done) && wait_row(t, b1.id, |line| line.is_some());
    let Some(inbox) = inbox_panel(t) else { anyhow::bail!("no Inbox") };
    let shot = t.shot("inbox-rows");
    t.check_shot(
        "inbox.shot",
        AREA,
        "A screenshot of the Inbox with two projects' rows, for the owner's eye",
        Some(true),
        json!({}),
        shot,
    );
    t.key("ctrl-shift-i")?;
    t.settle(100);
    ok &= t.focused_key().as_deref() == Some("inbox");
    // Select A's header with the keys, then ← collapses it.
    let mut found = false;
    for _ in 0..12 {
        if t.app(|_, cx| inbox.read(cx).selected()) == Some(Item::Header(a)) {
            found = true;
            break;
        }
        t.key("j")?;
        t.settle(30);
    }
    t.key("left")?;
    t.settle(100);
    let collapsed =
        lines(t).iter().any(|line| matches!(line, Line::Header { project, collapsed: true, .. } if *project == a));
    let rows_hidden = row(t, a1.id).is_none() && row(t, a2.id).is_none();
    let badge = drawn(t, &format!("badge-inbox-header:{}:needs-input", a2.key)).is_some();
    let json = t.read(|ws, cx| ws.layout_json(cx));
    t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx))?;
    t.settle(200);
    let kept = inbox_panel(t).is_some_and(|inbox| t.app(|_, cx| inbox.read(cx).is_collapsed(a)));
    let Some(inbox) = inbox_panel(t) else { anyhow::bail!("no Inbox after the rebuild") };
    t.with_ws(|ws, window, cx| ws.focus_key("inbox", window, cx));
    // The rebuilt Inbox has no selection: select the header again.
    for _ in 0..12 {
        if t.app(|_, cx| inbox.read(cx).selected()) == Some(Item::Header(a)) {
            break;
        }
        t.key("down")?;
        t.settle(30);
    }
    t.key("right")?;
    t.settle(100);
    let expanded = !t.app(|_, cx| inbox.read(cx).is_collapsed(a)) && row(t, a1.id).is_some();
    t.key("escape")?;
    t.settle(100);
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    ok &= report(t, b1, "state=working", Status::Working);
    t.check(
        "inbox.collapse",
        AREA,
        "← on a selected header collapses it, showing its most urgent row's badge; a layout rebuild keeps it collapsed; → expands it",
        Some(ok && found && collapsed && rows_hidden && badge && kept && expanded),
        json!({"selected_by_keys": found, "collapsed": collapsed, "rows_hidden": rows_hidden, "badge": badge, "kept_by_layout": kept, "expanded": expanded}),
    );
    Ok(())
}

/// R4.1, R4.6, spec 008 R4.6: in focus mode with A current, Enter on B's
/// row makes B current and focuses its hidden tab.
fn enter_in_focus_mode(t: &mut Trial, a1: &Agent, b1: &Agent, a: ProjectId, b: ProjectId) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    t.focus_key(&a1.key);
    let was_on = t.read(|ws, _| ws.focus_state().on);
    if !was_on {
        t.with_ws(|ws, _, cx| ws.toggle_focus_mode(cx));
    }
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(a), cx));
    t.settle(100);
    let hidden = !t.app(|_, cx| scryne::panels::tab::TabFilter::shows(&b1.key, cx));
    let sent = report(t, b1, "state=blocked:kind=permission", Status::NeedsPermission)
        && wait_row(t, b1.id, |line| line.is_some());
    let Some(inbox) = inbox_panel(t) else { anyhow::bail!("no Inbox") };
    t.key("ctrl-shift-i")?;
    t.settle(100);
    let mut found = false;
    for _ in 0..12 {
        if t.app(|_, cx| inbox.read(cx).selected()) == Some(Item::Row(b1.id)) {
            found = true;
            break;
        }
        t.key("down")?;
        t.settle(30);
    }
    t.key("enter")?;
    t.settle(300);
    let focused = t.focused_key();
    let current = t.read(|ws, _| ws.focus_state().current);
    let shown = t.app(|_, cx| scryne::panels::tab::TabFilter::shows(&b1.key, cx));
    let kept = status_of(t, b1).0 == Status::NeedsPermission;
    t.focus_key(&agent);
    report(t, b1, "state=working", Status::Working);
    if !was_on {
        t.with_ws(|ws, _, cx| ws.toggle_focus_mode(cx));
    }
    t.settle(100);
    t.check(
        "inbox.enter-focus-mode",
        AREA,
        "In focus mode with project A current, Enter on B's Inbox row (selected with ↓) makes B current and focuses its hidden tab, and changes no status",
        Some(hidden && sent && found && focused.as_deref() == Some(b1.key.as_str()) && current == Some(b) && shown && kept),
        json!({"tab_hidden_before": hidden, "selected_by_keys": found, "focused": focused, "b_current": current == Some(b), "tab_shown": shown,
               "status_kept": kept}),
    );
    Ok(())
}

/// R4.2, R4.4, R4.6, R4.7: Ctrl+Shift+I focuses the Inbox and, pressed
/// there, returns; Esc returns; Space on a Done row dismisses it; Clear
/// status takes a Needs you row; with no rows the layout stays and the
/// status bar says "Nothing needs you" for 3 s.
fn focus_key(t: &mut Trial, a1: &Agent, a2: &Agent) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    let Some(inbox) = inbox_panel(t) else { anyhow::bail!("no Inbox") };
    let mut ok = report(t, a1, "state=done", Status::Done) && wait_row(t, a1.id, |line| line.is_some());
    t.focus_key(&agent);
    t.key("ctrl-shift-i")?;
    t.settle(100);
    let focused = t.focused_key().as_deref() == Some("inbox");
    t.key("ctrl-shift-i")?;
    t.settle(100);
    let returned = t.focused_key() == Some(agent.clone());
    t.key("ctrl-shift-i")?;
    t.settle(100);
    t.key("escape")?;
    t.settle(100);
    let escaped = t.focused_key() == Some(agent.clone());
    // Space on A1's Done row: read and dismissed.
    t.key("ctrl-shift-i")?;
    t.settle(100);
    for _ in 0..12 {
        if t.app(|_, cx| inbox.read(cx).selected()) == Some(Item::Row(a1.id)) {
            break;
        }
        t.key("down")?;
        t.settle(30);
    }
    t.key("space")?;
    let spaced = wait_row(t, a1.id, |line| line.is_none()) && status_of(t, a1) == (Status::Idle, Source::Manual);
    t.key("escape")?;
    t.settle(100);
    ok &= t.focused_key() == Some(agent.clone());
    // Clear status on A2's needs-input row.
    let needs = in_group(row(t, a2.id).as_ref(), Group::NeedsYou);
    dispatch(t, ClearStatus { session: a2.id });
    let cleared_status =
        needs && wait_row(t, a2.id, |line| line.is_none()) && status_of(t, a2) == (Status::Idle, Source::Manual);
    // With no rows at all: the message, and nothing moves.
    let empty = t.app(|_, cx| scryne::panels::inbox::row_count(cx)) == 0;
    let (mut message, mut stayed, mut cleared) = (None, false, false);
    if empty {
        let before = t.read(|ws, cx| ws.layout_json(cx));
        t.key("ctrl-shift-i")?;
        t.settle(100);
        message = t.read(|ws, _| ws.message().map(|m| m.to_string()));
        let drawn_message = drawn(t, "status-message").is_some();
        stayed =
            t.focused_key() == Some(agent.clone()) && t.read(|ws, cx| ws.layout_json(cx)) == before && drawn_message;
        cleared = t.wait_until(Duration::from_secs(5), |t| t.read(|ws, _| ws.message().is_none())).is_some();
    }
    t.check(
        "inbox.focus-key",
        AREA,
        "Ctrl+Shift+I focuses the Inbox and, pressed in it, returns to the panel before; Esc returns too; Space on a Done row dismisses it; Clear status sets a Needs you row's session `idle`; with no rows, the layout stays and the status bar shows \"Nothing needs you\", then clears",
        Some(ok && focused && returned && escaped && spaced && cleared_status && (empty && (message.as_deref() == Some("Nothing needs you") && stayed && cleared))),
        json!({"focused": focused, "returned": returned, "escaped": escaped, "space_dismissed": spaced, "clear_status": cleared_status, "empty_checked": empty,
               "message": message, "layout_and_focus_stayed": stayed, "message_cleared": cleared}),
    );
    Ok(())
}

/// Whether the Inbox shows in its slot (R5.1, R5.3).
fn shown(t: &mut Trial) -> bool {
    inbox_panel(t).is_some_and(|inbox| t.app(|_, cx| inbox.read(cx).is_shown()))
}

/// The drawn height of the Inbox's list, while it shows.
fn list_height(t: &mut Trial) -> Option<Pixels> {
    drawn(t, "inbox-rows").map(|bounds| bounds.size.height)
}

/// The list's height for `rows` rows that all fit.
fn fits(rows: usize) -> Pixels {
    ROW_HEIGHT * rows as f32 + LIST_PADDING * 2.
}

/// The list's height for `rows` rows under the Inbox's tab bar, in a slot
/// no shorter than the dock's minimum.
fn want(t: &mut Trial, rows: usize) -> Pixels {
    let group = t.panel("inbox").map(|info| info.group);
    let tab_bar =
        group.and_then(|group| t.app(|_, cx| scryne::workspace::splits::tab_bar(group, cx))).unwrap_or(px(32.));
    fits(rows).max(SLOT_MIN - tab_bar - HEADER_HEIGHT)
}

fn about(a: Option<Pixels>, b: Pixels) -> bool {
    a.is_some_and(|a| (a - b).abs() <= px(1.))
}

/// The top of the Projects panel's header, as its New project button is drawn.
fn projects_top(t: &mut Trial) -> Option<Pixels> {
    drawn(t, "explorer-new-project").map(|bounds| bounds.origin.y)
}

/// The Inbox's slot height in its split, as the layout holds it.
fn slot(t: &mut Trial) -> Option<(gpui_kit::component::dock::NodeId, usize, Vec<Option<f32>>)> {
    let group = t.panel("inbox")?.group;
    let (split, ix, _, sizes) = crate::layout::parent_split(t, DockPlacement::Left, group)?;
    Some((split, ix, sizes))
}

/// R5.1, R5.2: with no rows the Inbox hides and the Projects panel takes
/// its slot; its height follows its rows, waiting while the pointer is
/// over the Projects panel; a height the owner drags is its maximum, kept
/// by the layout.
fn height(t: &mut Trial, a1: &Agent, a2: &Agent, b1: &Agent) -> anyhow::Result<()> {
    away(t);
    let none = t.app(|_, cx| inbox_mod::row_count(cx)) == 0;
    let hidden = t.wait_until(Duration::from_secs(5), |t| !shown(t) && drawn(t, "inbox").is_none()).is_some();
    let top0 = projects_top(t);
    let mut ok = report(t, a1, "state=blocked:kind=permission", Status::NeedsPermission);
    let one = t
        .wait_until(Duration::from_secs(5), |t| {
            let want = want(t, 1);
            about(list_height(t), want)
        })
        .is_some();
    let list1 = list_height(t);
    let top1 = projects_top(t);
    let pushed = match (top0, top1, drawn(t, "inbox")) {
        (Some(top0), Some(top1), Some(inbox)) => top1 - top0 >= inbox.size.height,
        _ => false,
    };
    // A second row while the pointer is over the Projects panel waits.
    let over = point(px(150.), px(WINDOW.1 * 0.8));
    t.mouse(PlatformInput::MouseMove(MouseMoveEvent {
        position: over,
        pressed_button: None,
        modifiers: Modifiers::default(),
    }));
    t.settle(60);
    ok &= report(t, a2, "state=blocked", Status::NeedsInput) && wait_row(t, a2.id, |line| line.is_some());
    t.settle(300);
    let waited = list_height(t) == list1 && projects_top(t) == top1;
    away(t);
    let two = t.wait_until(Duration::from_secs(5), |t| about(list_height(t), fits(2))).is_some();
    let top2 = projects_top(t);
    let grew = match (top1, top2, list1) {
        (Some(top1), Some(top2), Some(list1)) => (top2 - top1 - (fits(2) - list1)).abs() <= px(1.),
        _ => false,
    };
    // The owner drags the Inbox half a row taller: that is its maximum.
    let mut dragged = None;
    if let Some((split, ix, sizes)) = slot(t) {
        let total: f32 = sizes.iter().map(|size| size.unwrap_or(0.)).sum();
        let height = sizes[ix].unwrap_or(0.) + 12.;
        let others = (total - height) / (sizes.len() - 1).max(1) as f32;
        let sizes: Vec<Pixels> = (0..sizes.len()).map(|i| px(if i == ix { height } else { others })).collect();
        let ws = t.ws.clone();
        t.app(|window, cx| {
            let area = ws.read(cx).dock_area().clone();
            area.update(cx, |area, cx| area.set_split_sizes(split, sizes, window, cx));
        });
        t.settle(200);
        dragged = Some(px(height));
    }
    let kept = inbox_panel(t).and_then(|inbox| t.app(|_, cx| inbox.read(cx).max_height()));
    let saved = t.read(|ws, cx| ws.layout_json(cx)).contains("\"max_height\"");
    ok &= report(t, b1, "state=done", Status::Done);
    let capped = t.wait_until(Duration::from_secs(5), |t| about(list_height(t), fits(2) + px(12.))).is_some();
    let list = list_height(t);
    let shot = t.shot("inbox-height");
    t.check_shot(
        "inbox.height",
        AREA,
        "With no rows the Inbox hides and the Projects panel takes its slot; one row shows it a row high (at least the dock's 100 px slot), pushing the Projects panel down; a second row waits while the pointer is over the Projects panel and grows it to two rows when the pointer leaves; after the owner drags it half a row taller, a third row grows it only to that height, which the layout keeps",
        Some(ok && none && hidden && one && pushed && waited && two && grew && dragged.is_some() && kept == dragged && saved && capped),
        json!({"no_rows": none, "hidden": hidden, "one_row": one, "projects_pushed_down": pushed, "waited_for_pointer": waited, "two_rows": two,
               "grew_a_row": grew, "dragged": dragged.map(f32::from), "max_height": kept.map(f32::from), "saved": saved, "capped": capped,
               "list_height": list.map(f32::from), "projects_top": [top0.map(f32::from), top1.map(f32::from), top2.map(f32::from)]}),
        shot,
    );
    // Later sections start from no maximum.
    if let Some(inbox) = inbox_panel(t) {
        t.app(|_, cx| inbox.update(cx, |inbox, cx| inbox.set_max_height(None, cx)));
    }
    Ok(())
}

/// A window that takes the focus from the workspace's.
struct Blank;

impl gpui_kit::Render for Blank {
    fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
        gpui_kit::div()
    }
}

/// R5.2 (final review I1): a mouse-leave that never arrives does not hold
/// the Inbox's size. The pointer is over the Inbox's split when another
/// window takes the focus; back in the workspace's window, a row leaving
/// resizes the Inbox. GPUI re-reads the pointer on every focus change and
/// re-checks hover on the next paint, which ends the split's hover; this
/// checks that the Inbox follows. The headless platform reads the pointer
/// as (0, 0), not where X11's `QueryPointer` would put it. Leaves `b1` done
/// again, as the section before left it.
fn leave_missed(t: &mut Trial, b1: &Agent) -> anyhow::Result<()> {
    away(t);
    let split = slot(t).map(|(split, ..)| split);
    let over = point(px(150.), px(WINDOW.1 * 0.8));
    t.mouse(PlatformInput::MouseMove(MouseMoveEvent {
        position: over,
        pressed_button: None,
        modifiers: Modifiers::default(),
    }));
    t.settle(60);
    let hovered =
        |t: &mut Trial| split.is_some_and(|split| t.app(|_, cx| scryne::workspace::splits::is_hovered(split, cx)));
    let over_split = hovered(t);
    // Another window takes the focus, with no mouse-leave, and gives it back.
    let other = t.h.open(gpui_kit::size(px(200.), px(100.)), |_, cx| cx.new(|_| Blank))?;
    let other: gpui_kit::AnyWindowHandle = other.into();
    t.h.cx.update_window(other, |_, window, _| window.activate_window())?;
    t.settle(100);
    let inactive = !t.app(|window, _| window.is_window_active());
    let while_inactive = hovered(t);
    t.app(|window, _| window.activate_window());
    t.settle(100);
    t.h.cx.update_window(other, |_, window, _| window.remove_window())?;
    t.settle(60);
    let active = t.app(|window, _| window.is_window_active());
    let forgotten = !hovered(t);
    // One project's rows only: the headers go, so the Inbox draws 2 lines.
    let left = report(t, b1, "state=working", Status::Working);
    let target = want(t, 2);
    let resized = t.wait_until(Duration::from_secs(5), |t| about(list_height(t), target)).is_some();
    let list = list_height(t);
    t.check(
        "inbox.leave-missed",
        AREA,
        "With the pointer over the Inbox's split when another window takes the focus and no mouse-leave arrives, the focus change ends the split's hover (GPUI re-reads the pointer), and back in the window a row leaving resizes the Inbox",
        Some(over_split && inactive && !while_inactive && active && forgotten && left && resized),
        json!({"over_split": over_split, "inactive": inactive, "hovered_while_inactive": while_inactive, "active_again": active, "hover_forgotten": forgotten, "row_left": left,
               "resized": resized, "list_height": list.map(f32::from), "want": f32::from(target)}),
    );
    away(t);
    report(t, b1, "state=done", Status::Done);
    t.settle(200);
    Ok(())
}

/// R5.3, R5.4, R4.7: the minimize button leaves a strip with the totals at
/// the top of the Projects panel, and a click there brings the Inbox back
/// and focuses it; hiding the Projects panel while the Inbox is minimized
/// brings the Inbox back; with no rows left it hides again.
fn minimize(t: &mut Trial, a1: &Agent, a2: &Agent) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    away(t);
    let rows = t.app(|_, cx| inbox_mod::row_count(cx));
    let button = drawn(t, "inbox-minimize");
    match button {
        Some(bounds) => t.click(center(bounds)),
        None => t.with_ws(|ws, window, cx| ws.minimize_inbox(window, cx)),
    }
    t.settle(200);
    away(t);
    let minimized = !shown(t)
        && drawn(t, "inbox").is_none()
        && inbox_panel(t).is_some_and(|inbox| t.app(|_, cx| inbox.read(cx).is_minimized()));
    let strip = drawn(t, "inbox-strip");
    let counts = t.app(|_, cx| inbox_mod::strip(cx));
    let drawn_counts = drawn(t, "inbox-strip:needs").is_some() && drawn(t, "inbox-strip:done").is_some();
    let saved = t.read(|ws, cx| ws.layout_json(cx)).contains("\"minimized\": true");
    let shot = t.shot("inbox-strip");
    t.check_shot(
        "inbox.strip-shot",
        AREA,
        "A screenshot of the minimized Inbox's strip, for the owner's eye",
        Some(strip.is_some()),
        json!({}),
        shot,
    );
    let mut restored = false;
    if let Some(strip) = strip {
        t.click(center(strip));
        t.settle(200);
        restored = shown(t) && drawn(t, "inbox-strip").is_none() && t.focused_key().as_deref() == Some("inbox");
    }
    t.focus_key(&agent);
    away(t);
    // R5.4: the Projects panel hides while the Inbox is minimized.
    let before = t.read(|ws, cx| ws.layout_json(cx));
    t.app(|window, cx| window.dispatch_action(Box::new(MinimizeInbox), cx));
    t.settle(100);
    let again = !shown(t) && drawn(t, "inbox-strip").is_some();
    t.with_ws(|ws, window, cx| ws.close_tabs(vec!["explorer".into()], window, cx));
    t.settle(200);
    let gone = t.panel("explorer").is_none();
    let back = shown(t) && t.app(|_, cx| inbox_mod::strip(cx)).is_none();
    t.with_ws(|ws, window, cx| ws.load_layout_json(&before, window, cx))?;
    t.settle(200);
    let projects = t.panel("explorer").is_some();
    // No rows left: hidden again.
    let cleared = report(t, a1, "state=working", Status::Working) && report(t, a2, "state=working", Status::Working);
    let done: Vec<u64> = lines(t)
        .iter()
        .filter_map(|line| match line {
            Line::Row { session, group: Group::Done, .. } => Some(*session),
            _ => None,
        })
        .collect();
    for session in done {
        dispatch(t, Dismiss { session });
    }
    let hidden = t
        .wait_until(Duration::from_secs(5), |t| {
            t.app(|_, cx| inbox_mod::row_count(cx)) == 0 && !shown(t) && drawn(t, "inbox").is_none()
        })
        .is_some();
    t.check(
        "inbox.minimize",
        AREA,
        "The Inbox's minimize button hides it and the Projects panel shows a strip with the amber and green totals, kept by the layout; a click on the strip brings the Inbox back and focuses it; `inbox.minimize` minimizes it again, and closing the Projects panel then brings the Inbox back; with no rows left it hides",
        Some(rows == 3 && button.is_some() && minimized && strip.is_some() && counts == Some(Counts { needs: 2, done: 1 }) && drawn_counts && saved && restored
            && again && gone && back && projects && cleared && hidden),
        json!({"rows": rows, "button_drawn": button.is_some(), "minimized": minimized, "strip_drawn": strip.is_some(), "strip_counts": format!("{counts:?}"),
               "counts_drawn": drawn_counts, "saved": saved, "strip_click_restored_and_focused": restored, "minimized_by_command": again,
               "projects_closed": gone, "inbox_back": back, "projects_restored": projects, "hidden_with_no_rows": hidden}),
    );
    Ok(())
}
