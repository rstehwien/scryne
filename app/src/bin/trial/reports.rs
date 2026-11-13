//! What agents report (spec 006): fake agents, plain `bash --norc` sessions
//! that print OSC 7501 and 3008 themselves, since nothing in `bash --norc`
//! sends them. The real login shell and the real agents are the owner's
//! checks.

use std::time::Duration;

use std::{cell::RefCell, rc::Rc};

use anyhow::Context as _;
use gpui_kit::component::dock::DockPlacement;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, px, size};
use scryne::{
    config::{Config, Profile, WatchRule, WatchState},
    headless::Headless,
    sessions::{SessionProfile, ShellSpec, TerminalSession, identity::IconSource, restore::Button, status::Status},
    workspace::{PanelEntity, Workspace},
};
use serde_json::json;

use crate::harness::{Trial, WINDOW, bash_norc, center, last_id, ms_opt};

const AREA: &str = "reports";

pub fn reports(t: &mut Trial) -> anyhow::Result<()> {
    // Run alone (`TRIAL_ONLY=reports`), the sections that name the agent's
    // panel have not run.
    if t.shared.agent_key.is_empty()
        && let Some(panel) = t.panel_by_label("agent")
    {
        t.shared.agent_key = panel.key.to_string();
    }
    capture(t)?;
    status(t)?;
    hand_typed_agent(t)?;
    unread_and_next(t)?;
    badges_and_counts(t)
}

/// Types `printf` for one OSC sequence into a fake agent's shell.
fn emit(t: &mut Trial, s: &Entity<TerminalSession>, osc: &str) {
    t.write(s, &format!("printf '\\033]{osc}\\033\\\\'\n"));
}

fn status_of(t: &mut Trial, s: &Entity<TerminalSession>) -> Status {
    t.h.cx.read_entity(s, |s, _| s.status().status())
}

fn wait_status(t: &mut Trial, s: &Entity<TerminalSession>, want: Status) -> Option<Duration> {
    let s = s.clone();
    t.wait_until(Duration::from_secs(5), move |t| status_of(t, &s) == want)
}

/// Phase 01: the 7501 reply, and the live directory.
fn capture(t: &mut Trial) -> anyhow::Result<()> {
    let root = t.root.clone();
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);

    // A fake agent sends `7501;?` then DA1. Scryne's reply to the first is
    // written before its reply to the second.
    let (key, _) = t.new_terminal(bash_norc("fake-agent", &root, Some("$ "), &[]), DockPlacement::Bottom)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.write(
        &s,
        "stty raw -echo; printf '\\033]7501;?\\033\\\\\\033[c'; read -rs -t 3 -N 10 first; stty sane; \
         printf 'FIRST=%s\\n' \"${first//$'\\033'/<ESC>}\"\n",
    );
    let answered = t.wait_text(&s, Duration::from_secs(6), |x| x.contains("FIRST=<ESC>"));
    let screen = t.text(&s);
    let first = screen.lines().find_map(|line| line.strip_prefix("FIRST=")).unwrap_or_default().to_string();
    t.check(
        "reports.reply-first",
        AREA,
        "A fake agent that sends 7501;? then DA1 reads the 7501 reply before the DA1 reply",
        Some(first == "<ESC>]7501;?<ESC>\\"),
        json!({"first_ten_bytes": first, "answered_ms": ms_opt(answered)}),
    );
    crate::workspace::close_terminal(t, &key)?;

    // A shell that reports its directory as Ubuntu's login bash does: OSC
    // 3008 on every prompt. After `cd`, the session's live directory is
    // the new one, a remote host's report is ignored, the layout keeps it,
    // and New session from the session offers it.
    let live = t.out.join("reports-live").join("deeper");
    std::fs::create_dir_all(&live)?;
    let live = live.canonicalize()?;
    let mut spec = bash_norc("fake-shell", &root, Some("$ "), &[]);
    spec.env.push((
        "PROMPT_COMMAND".into(),
        r#"printf '\033]3008;start=sh1;type=shell;hostname=%s;cwd=%s\033\\' "${FAKE_HOST:-$HOSTNAME}" "$PWD""#.into(),
    ));
    let (key, _) = t.new_terminal(spec, DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    let live_cwd = |t: &mut Trial, s: &gpui_kit::Entity<scryne::sessions::TerminalSession>| {
        t.h.cx.read_entity(s, |s, _| s.spec.live_cwd.clone())
    };
    t.write(&s, &format!("cd '{}'\n", live.display()));
    let moved = t.wait_until(Duration::from_secs(5), {
        let (s, live) = (s.clone(), live.clone());
        move |t| live_cwd(t, &s).as_deref() == Some(live.as_path())
    });
    t.write(&s, "FAKE_HOST=elsewhere; cd /\n");
    t.settle(400);
    let after_remote = live_cwd(t, &s);
    t.write(&s, "FAKE_HOST=$HOSTNAME; cd '/'\n");
    t.settle(200);
    t.write(&s, &format!("cd '{}'\n", live.display()));
    t.wait_until(Duration::from_secs(5), {
        let (s, live) = (s.clone(), live.clone());
        move |t| live_cwd(t, &s).as_deref() == Some(live.as_path())
    });
    t.focus_key(&key);
    let offered = t.with_ws(|ws, window, cx| ws.new_session_dir(window, cx));
    let layout = t.read(|ws, cx| ws.layout_json(cx));
    let saved = layout.contains(&format!("\"live_cwd\": \"{}\"", live.display()));
    t.check(
        "reports.live-cwd",
        AREA,
        "After cd, a session reporting its directory over OSC 3008 has it as its live cwd: a report from another host is ignored, the layout keeps it, and New session offers it",
        Some(moved.is_some() && after_remote.as_deref() == Some(live.as_path()) && saved && offered == live),
        json!({"moved_ms": ms_opt(moved), "after_remote_report": after_remote, "in_layout": saved, "new_session_offers": offered}),
    );
    crate::workspace::close_terminal(t, &key)
}

/// Phase 02: what a fake agent's reports, a pattern, typing and a monitored
/// command do to a session's status.
fn status(t: &mut Trial) -> anyhow::Result<()> {
    let root = t.root.clone();
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);

    // `working` then `done`; a blocked report holds while the session has
    // the keyboard focus; typing leaves `done`.
    let (key, _) = t.new_terminal(bash_norc("fake-agent", &root, Some("$ "), &[]), DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.focus_key(&agent);
    emit(t, &s, "7501;state=working:app=fake");
    let working = wait_status(t, &s, Status::Working);
    emit(t, &s, "7501;state=done:app=fake");
    let done = wait_status(t, &s, Status::Done);
    emit(t, &s, "7501;state=blocked:kind=permission");
    let blocked = wait_status(t, &s, Status::NeedsPermission);
    t.focus_key(&key);
    t.settle(1300);
    let held = status_of(t, &s);
    emit(t, &s, "7501;state=done");
    let done_again = wait_status(t, &s, Status::Done);
    t.key("a")?;
    let idle = wait_status(t, &s, Status::Idle);
    t.check(
        "reports.status",
        AREA,
        "A fake agent's `working` then `done` show; `blocked` (permission) holds under keyboard focus; typing leaves `done` for `idle`",
        Some(
            working.is_some()
                && done.is_some()
                && blocked.is_some()
                && held == Status::NeedsPermission
                && done_again.is_some()
                && idle.is_some(),
        ),
        json!({"working": ms_opt(working), "done": ms_opt(done), "blocked": ms_opt(blocked),
               "after_1.3s_focused": held.label(), "done_again": ms_opt(done_again), "idle_after_typing": ms_opt(idle)}),
    );
    crate::workspace::close_terminal(t, &key)?;

    // A monitored command ending while the session is unfocused, with exit 1.
    let mut spec = bash_norc("monitored", &root, Some("$ "), &[]);
    spec.profile =
        Some(SessionProfile { name: "monitored".into(), profile: Profile { monitor: true, ..Default::default() } });
    let (key, _) = t.new_terminal(spec, DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.focus_key(&agent);
    emit(t, &s, "3008;start=c1;type=command");
    emit(t, &s, "3008;end=c1;exit=failure;status=1");
    let error = wait_status(t, &s, Status::Error);
    t.check(
        "reports.monitor-error",
        AREA,
        "A monitored command that ends unfocused with exit 1 gives the session `error`",
        Some(error.is_some()),
        json!({"error_ms": ms_opt(error)}),
    );
    crate::workspace::close_terminal(t, &key)?;

    // A rule with `until`: its status ends on the `until` line, with no
    // Enter. Another rule ends on Enter, typed in the panel.
    let mut spec = bash_norc("ruled", &root, Some("$ "), &[]);
    spec.watch = vec![WatchRule {
        pattern: "Password: *$".into(),
        state: Some(WatchState::NeedsAuth),
        until: Some("^Welcome".into()),
    }];
    let (key, _) = t.new_terminal(spec, DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.focus_key(&agent);
    t.write(&s, "(sleep 2; printf '\\nWelcome back\\n') & printf 'Pass%s: ' word; sleep 3\n");
    let auth = wait_status(t, &s, Status::NeedsAuth);
    let released = wait_status(t, &s, Status::Unknown);
    t.write(&s, "printf 'Pass%s: ' word; read x\n");
    let again = wait_status(t, &s, Status::NeedsAuth);
    t.focus_key(&key);
    t.key("enter")?;
    let enter = wait_status(t, &s, Status::Unknown);
    t.check(
        "reports.until",
        AREA,
        "A `Password:` rule with `until` sets needs-auth, which its `until` line ends; the same status ends on Enter typed in the panel",
        Some(auth.is_some() && released.is_some() && again.is_some() && enter.is_some()),
        json!({"needs_auth": ms_opt(auth), "released_by_until": ms_opt(released), "needs_auth_again": ms_opt(again), "released_by_enter": ms_opt(enter)}),
    );
    crate::workspace::close_terminal(t, &key)
}

/// A session whose agent was typed by hand into a plain shell, from its first
/// report through the quit prompt to its banner after a relaunch.
fn hand_typed_agent(t: &mut Trial) -> anyhow::Result<()> {
    let root = t.root.clone();
    let agent = t.shared.agent_key.clone();
    // No name of its own, so that the label chain reaches the report's title.
    let spec = ShellSpec { title: "".into(), ..bash_norc("hand-typed", &root, Some("$ "), &[]) };
    let (key, _) = t.new_terminal(spec, DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.focus_key(&agent);
    let view = |t: &mut Trial| {
        t.h.cx
            .read_entity(&s, |s, _| (s.status().is_agent(), s.icon_source(), s.label().to_string(), s.spec.session_id))
    };
    let (was_agent, was_icon, ..) = view(t);
    emit(t, &s, "7501;state=idle:app=claude:title=QnVpbGQgYm94");
    let idle = wait_status(t, &s, Status::Idle);
    let (is_agent, icon, label, session_id) = view(t);
    t.check(
        "reports.hand-typed-agent",
        AREA,
        "A plain shell that sends a 7501 report becomes an agent: Claude's icon from `app`, the report's `title` as its label, and `idle`",
        Some(
            !was_agent
                && was_icon == IconSource::Glyph("terminal")
                && idle.is_some()
                && is_agent
                && icon == IconSource::Glyph("claude")
                && label == "Build box",
        ),
        json!({"agent_before": was_agent, "agent_after": is_agent, "icon": format!("{icon:?}"), "label": label, "idle_ms": ms_opt(idle)}),
    );

    // The quit prompt lists it with its status.
    let quitting = t.with_ws(|ws, window, cx| ws.request_quit(window, cx));
    t.settle(300);
    let prompt = t.read(|ws, _| ws.quit_prompt().cloned());
    let listed = prompt.as_ref().and_then(|p| {
        let at = p.agents.iter().position(|label| label.as_ref() == "Build box")?;
        p.statuses.get(at).copied()
    });
    t.key("escape")?;
    t.settle(300);
    t.check(
        "reports.quit-prompt-status",
        AREA,
        "The quit prompt lists a hand-typed agent by its reported title, with its status",
        Some(!quitting && listed == Some(Status::Idle)),
        json!({"quitting": quitting, "status_listed": listed.map(Status::label)}),
    );

    // A relaunch from the saved layout: a shell with the banner of the
    // first agent profile that has Claude's glyph, not an agent.
    let layout = t.read(|ws, cx| ws.layout_json(cx));
    let saved_agent = layout.contains("\"agent\": true") && layout.contains("\"app\": \"claude\"");
    let dir = t.out.join("reports-relaunch");
    std::fs::create_dir_all(&dir)?;
    let settings = dir.join("settings.jsonc");
    let bash = r#""shell": ["bash", "--norc", "--noprofile"]"#;
    std::fs::write(
        &settings,
        format!(
            r#"{{ "profiles": {{
  "term": {{ {bash} }},
  "not-an-agent": {{ {bash}, "icon": "claude" }},
  "work-claude": {{ {bash}, "agent": true, "command": "echo START", "icon": "claude", "resume_pick": "echo PICK" }},
  "codex": {{ {bash}, "agent": true, "command": "echo CODEX", "icon": "codex" }},
}} }}"#
        ),
    )?;
    let layout_file = dir.join("layout.json");
    std::fs::write(&layout_file, &layout)?;
    let mut h = Headless::new();
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::default();
    let root = t.root.clone();
    let handle = h.open(size(px(WINDOW.0), px(WINDOW.1)), {
        let cell = cell.clone();
        move |window, cx| {
            cx.set_global(Config::load(settings));
            let ws = cx.new(|cx| Workspace::with_layout_path(root, Some(layout_file), window, cx));
            *cell.borrow_mut() = Some(ws.clone());
            ws
        }
    })?;
    let w: AnyWindowHandle = handle.into();
    let ws = cell.borrow().clone().context("relaunched workspace")?;
    h.settle(w, Duration::from_millis(800));
    let panels = h.update(w, |_, cx| ws.read(cx).panels(cx))?;
    let restored = panels.iter().find_map(|info| match &info.entity {
        PanelEntity::Terminal(panel) => {
            let session = h.cx.read_entity(panel, |p, _| p.session().clone());
            (h.cx.read_entity(&session, |s, _| s.spec.session_id) == session_id).then_some(session)
        }
        _ => None,
    });
    let found = restored.is_some();
    let (banner, now_agent, typed) = match &restored {
        Some(session) => h.cx.read_entity(session, |s, _| {
            (s.banner().map(|b| (b.button, b.line.clone())), s.status().is_agent(), s.spec.command.clone())
        }),
        None => (None, true, None),
    };
    t.check(
        "reports.relaunch-banner",
        AREA,
        "A hand-typed agent relaunches as a shell with the Resume banner of the first agent profile with its glyph (resume_pick), is no agent, and types nothing",
        Some(saved_agent && found && banner == Some((Button::Resume, Some("echo PICK".into()))) && !now_agent && typed.is_none()),
        json!({"layout_has_agent_and_app": saved_agent, "found": found, "banner": banner.map(|(b, line)| json!([b.label(), line])),
               "agent_after_relaunch": now_agent, "typed": typed}),
    );
    drop(h);
    crate::workspace::close_terminal(t, &key)
}

/// Unread against needs-*, with the keyboard focus, and Next attention.
fn unread_and_next(t: &mut Trial) -> anyhow::Result<()> {
    let root = t.root.clone();
    let agent = t.shared.agent_key.clone();
    t.app(|window, _| window.activate_window());
    let (a_key, _) = t.new_terminal(bash_norc("fake-a", &root, Some("$ "), &[]), DockPlacement::Center)?;
    let (b_key, _) = t.new_terminal(bash_norc("fake-b", &root, Some("$ "), &[]), DockPlacement::Center)?;
    let (a, b) = (t.terminal_session(&a_key)?, t.terminal_session(&b_key)?);
    for s in [&a, &b] {
        t.wait_text(s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    }
    let unread = |t: &mut Trial, s: &Entity<TerminalSession>| t.h.cx.read_entity(s, |s, _| s.status().unread());
    t.focus_key(&a_key);
    t.settle(100);
    // A has the focus: its `done` is not unread. B does not: its is.
    emit(t, &a, "7501;state=done");
    let a_done = wait_status(t, &a, Status::Done);
    emit(t, &b, "7501;state=done");
    let b_done = wait_status(t, &b, Status::Done);
    let (a_unread, b_unread) = (unread(t, &a), unread(t, &b));
    // A blocked report under focus stays, whatever the focus.
    emit(t, &a, "7501;state=blocked:kind=permission");
    let a_blocked = wait_status(t, &a, Status::NeedsPermission);
    t.settle(1300);
    let a_still = status_of(t, &a);
    // A second of focus reads B and changes no status.
    t.focus_key(&b_key);
    t.settle(1300);
    let (b_read, b_still) = (!unread(t, &b), status_of(t, &b));
    t.check(
        "reports.unread-and-focus",
        AREA,
        "With the window active: a `done` in the focused session is not unread and one in another is; focus does not end needs-permission; a second of focus reads the other and changes no status",
        Some(
            a_done.is_some()
                && b_done.is_some()
                && !a_unread
                && b_unread
                && a_blocked.is_some()
                && a_still == Status::NeedsPermission
                && b_read
                && b_still == Status::Done,
        ),
        json!({"focused_done_unread": a_unread, "other_done_unread": b_unread, "needs_after_focus": a_still.label(),
               "other_read_after_1s_focus": b_read, "other_status_after": b_still.label()}),
    );

    // Next attention from B, six times: each press goes where the order says
    // (`attention::next`, over every session there is, which includes ones
    // earlier checks left needing the owner), A and B are both visited, and
    // no status changes.
    let mut visited = Vec::new();
    let mut as_ordered = true;
    for _ in 0..6 {
        let focused = t.focused_key();
        let entries: Vec<(String, scryne::attention::AttentionEntry)> =
            t.read(|ws, cx| ws.session_entries(cx).into_iter().map(|(key, entry)| (key.to_string(), entry)).collect());
        let want = scryne::attention::next(&entries, focused.as_ref());
        t.key("ctrl-shift-a")?;
        t.settle(150);
        let got = t.focused_key();
        as_ordered &= got == want;
        visited.extend(got);
    }
    let (a_after, b_after) = (status_of(t, &a), status_of(t, &b));
    t.check(
        "reports.next-attention",
        AREA,
        "Repeated Next attention follows the order of needs-*, error, then done, from the focused session and round again, visiting both fake sessions, and changes no status",
        Some(
            as_ordered
                && visited.contains(&a_key)
                && visited.contains(&b_key)
                && a_after == Status::NeedsPermission
                && b_after == Status::Done,
        ),
        json!({"visited": visited, "as_ordered": as_ordered, "a_status": a_after.label(), "b_status": b_after.label()}),
    );
    t.focus_key(&agent);
    crate::workspace::close_terminal(t, &a_key)?;
    crate::workspace::close_terminal(t, &b_key)
}

/// The badge names drawn for the session `key` on its tab and on its row of
/// the Projects panel: ids `badge-tab:<key>:<name>` and `badge-row:...`.
fn drawn_badges(t: &mut Trial, key: &str) -> (Vec<String>, Vec<String>) {
    let (tab, row) = (format!("badge-tab:{key}:"), format!("badge-row:{key}:"));
    let ids: Vec<String> = t.elements().iter().map(last_id).collect();
    let names = |prefix: &str| {
        ids.iter()
            .filter_map(|id| {
                id.strip_prefix("Name(\"").and_then(|id| id.strip_suffix("\")")).and_then(|id| id.strip_prefix(prefix))
            })
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    (names(&tab), names(&row))
}

/// The ids of the title bar's two count buttons that are drawn.
fn drawn_counts(t: &mut Trial) -> (bool, bool) {
    let ids: Vec<String> = t.elements().iter().map(last_id).collect();
    let has = |name: &str| ids.iter().any(|id| id == &format!("Name(\"{name}\")"));
    (has("count-needs"), has("count-done"))
}

/// Every badge of the table on a tab and on a Projects panel row, and the
/// title bar's two counts.
fn badges_and_counts(t: &mut Trial) -> anyhow::Result<()> {
    // One scenario per row of the table: what the fake agent sends, what the
    // owner does, and the badge both places must draw.
    enum Step {
        Send(&'static str),
        Read,
    }

    let root = t.root.clone();
    let agent = t.shared.agent_key.clone();
    t.app(|window, _| window.activate_window());
    // The sessions go in a project of their own, the only one the Projects
    // panel shows open, so that their rows are drawn at its top.
    let projects = t.read(|ws, _| ws.projects().clone());
    let project = t.app(|_, cx| {
        projects.update(cx, |projects, cx| {
            let id = projects.create("badges", Vec::new());
            projects.changed(cx);
            id
        })
    });
    t.settle(200);
    let explorer = t.panels().into_iter().find_map(|info| match info.entity {
        PanelEntity::Explorer(explorer) => Some(explorer),
        _ => None,
    });
    let others: Vec<_> =
        t.app(|_, cx| projects.read(cx).projects().iter().map(|p| p.id).filter(|id| *id != project).collect());
    if let Some(explorer) = &explorer {
        t.app(|_, cx| {
            explorer.update(cx, |explorer, cx| {
                for id in &others {
                    explorer.set_project_expanded(*id, false, cx);
                }
                explorer.scroll_by_rows(-explorer.scroll_top_row().cast_signed(), cx);
            });
        });
    }
    let in_project = |name: &str| ShellSpec { project: Some(project), ..bash_norc(name, &root, Some("$ "), &[]) };
    let (key, _) = t.new_terminal(in_project("badged"), DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.focus_key(&agent);
    t.settle(200);
    let counts = |t: &mut Trial| t.read(|ws, cx| ws.attention_counts(cx));
    let baseline = counts(t);

    let scenarios: [(&str, Step, &str); 8] = [
        ("needs-permission", Step::Send("7501;state=blocked:kind=permission"), "needs-permission"),
        ("needs-input", Step::Send("7501;state=blocked"), "needs-input"),
        ("needs-auth", Step::Send("7501;state=blocked:kind=auth"), "needs-auth"),
        ("working", Step::Send("7501;state=working"), "working"),
        ("error-unread", Step::Send("7501;state=error"), "error-unread"),
        ("error-read", Step::Read, "error-read"),
        ("done-unread", Step::Send("7501;state=working"), "working"),
        ("done-unread", Step::Send("7501;state=done"), "done-unread"),
    ];
    let mut seen = Vec::new();
    let mut counted = Vec::new();
    for (row, step, want) in scenarios {
        match step {
            Step::Send(osc) => emit(t, &s, osc),
            Step::Read => {
                t.focus_key(&key);
                t.settle(1300);
                t.focus_key(&agent);
            }
        }
        let shown = t.wait_until(Duration::from_secs(5), {
            let (key, want) = (key.clone(), want.to_string());
            move |t| drawn_badges(t, &key) == (vec![want.clone()], vec![want.clone()])
        });
        let now = drawn_badges(t, &key);
        let c = counts(t);
        let buttons = drawn_counts(t);
        counted.push(json!({"row": row, "needs": c.needs - baseline.needs.min(c.needs), "finished": c.finished - baseline.finished.min(c.finished),
                            "count_buttons": [buttons.0, buttons.1], "agrees": buttons == (c.needs > 0, c.finished > 0)}));
        seen.push((row, want, shown.is_some(), now));
    }
    // Read the done: the outline.
    t.focus_key(&key);
    t.settle(1300);
    t.focus_key(&agent);
    let done_read = t.wait_until(Duration::from_secs(5), {
        let key = key.clone();
        move |t| drawn_badges(t, &key) == (vec!["done-read".to_string()], vec!["done-read".to_string()])
    });
    let after_read = drawn_badges(t, &key);
    let all_drawn = seen.iter().all(|(_, _, shown, _)| *shown) && done_read.is_some();
    t.check(
        "reports.badges",
        AREA,
        "A fake agent's reports and the owner's focus give every badge of the table but the dot and the exit on both a tab and a Projects panel row: needs-permission, needs-input, needs-auth, working, error unread and read, done unread and read",
        Some(all_drawn),
        json!({"rows": seen.iter().map(|(row, want, shown, now)| json!({"row": row, "want": want, "shown": shown, "drawn": now})).collect::<Vec<_>>(),
               "done_read": after_read}),
    );
    let agrees = counted.iter().all(|c| c["agrees"] == json!(true));
    t.check(
        "reports.counts-shown",
        AREA,
        "The title bar draws each count button exactly when its count is above zero",
        Some(agrees),
        json!({"per_row": counted}),
    );

    // The counts: amber for needs-* and error, green for an unread done.
    emit(t, &s, "7501;state=blocked");
    wait_status(t, &s, Status::NeedsInput);
    let needs = counts(t);
    emit(t, &s, "7501;state=working");
    wait_status(t, &s, Status::Working);
    emit(t, &s, "7501;state=error");
    wait_status(t, &s, Status::Error);
    let errored = counts(t);
    t.focus_key(&key);
    t.settle(1300);
    t.focus_key(&agent);
    let error_read = counts(t);
    emit(t, &s, "7501;state=working");
    wait_status(t, &s, Status::Working);
    let working = counts(t);
    // 30 seconds have not passed since this session's last unread `done`, so
    // a fresh session shows the green count.
    let (other_key, _) = t.new_terminal(bash_norc("badged-two", &root, Some("$ "), &[]), DockPlacement::Center)?;
    let other = t.terminal_session(&other_key)?;
    t.wait_text(&other, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.focus_key(&agent);
    emit(t, &other, "7501;state=done");
    wait_status(t, &other, Status::Done);
    let finished = counts(t);
    let other_state = t.h.cx.read_entity(&other, |s, _| (s.status().status().label(), s.status().unread()));
    let delta = |a: scryne::attention::Counts, b: scryne::attention::Counts| {
        (a.needs.cast_signed() - b.needs.cast_signed(), a.finished.cast_signed() - b.finished.cast_signed())
    };
    t.check(
        "reports.counts",
        AREA,
        "The amber count rises by one for a session that needs the owner and stays for its error, read or not; the green count rises by one for an unread done",
        Some(
            delta(needs, working) == (1, 0)
                && delta(errored, working) == (1, 0)
                && delta(error_read, working) == (1, 0)
                && delta(finished, working) == (0, 1),
        ),
        json!({"needs": delta(needs, working), "error": delta(errored, working), "error_read": delta(error_read, working),
               "unread_done": delta(finished, working),
               "other_state": format!("{other_state:?}"), "finished_counts": [finished.needs, finished.finished], "working_counts": [working.needs, working.finished]}),
    );

    // Clicking a count runs Next attention: it focuses a session that needs the owner.
    emit(t, &s, "7501;state=blocked");
    wait_status(t, &s, Status::NeedsInput);
    t.focus_key(&agent);
    t.settle(200);
    let button = t.elements().into_iter().find(|e| last_id(e) == "Name(\"count-needs\")");
    let mut clicked_to = None;
    if let Some(button) = &button {
        t.click(center(button.bounds()));
        t.settle(300);
        clicked_to = t.focused_key();
    }
    let focused_needs = clicked_to.as_ref().is_some_and(|focused| {
        t.read(|ws, cx| {
            ws.session_entries(cx).into_iter().any(|(k, entry)| k.as_ref() == focused && entry.needs_owner())
        })
    });
    t.check(
        "reports.count-click",
        AREA,
        "Clicking the amber count runs Next attention and focuses a session that needs the owner",
        Some(button.is_some() && focused_needs),
        json!({"button_found": button.is_some(), "focused": clicked_to}),
    );
    t.focus_key(&agent);

    // A bell in a shell gives the blue dot; an exit 0, read, the grey square.
    let (dot_key, _) = t.new_terminal(in_project("dotted"), DockPlacement::Center)?;
    let dotted = t.terminal_session(&dot_key)?;
    t.wait_text(&dotted, Duration::from_secs(5), |x| x.trim_end().ends_with('$'));
    t.focus_key(&agent);
    t.write(&dotted, "printf '\\a'\n");
    let dot = t.wait_until(Duration::from_secs(5), {
        let key = dot_key.clone();
        move |t| drawn_badges(t, &key) == (vec!["unread".to_string()], vec!["unread".to_string()])
    });
    t.write(&dotted, "exit\n");
    let unread_exit = t.wait_until(Duration::from_secs(5), {
        let key = dot_key.clone();
        move |t| drawn_badges(t, &key) == (vec!["done-unread".to_string()], vec!["done-unread".to_string()])
    });
    t.focus_key(&dot_key);
    t.settle(1300);
    t.focus_key(&agent);
    let read_exit = t.wait_until(Duration::from_secs(5), {
        let key = dot_key.clone();
        move |t| drawn_badges(t, &key) == (vec!["exited".to_string()], vec!["exited".to_string()])
    });
    let drawn = drawn_badges(t, &dot_key);
    t.check(
        "reports.badges-dot-and-exit",
        AREA,
        "A bell in a shell draws the blue dot; its exit 0 draws the green check, and the grey square once read, on a tab and a Projects panel row",
        Some(dot.is_some() && unread_exit.is_some() && read_exit.is_some()),
        json!({"dot": ms_opt(dot), "unread_exit": ms_opt(unread_exit), "read_exit": ms_opt(read_exit), "drawn_last": drawn}),
    );
    let shot = t.shot("reports-badges");
    t.check_shot(
        "reports.badges-shot",
        AREA,
        "A screenshot of the badges, for the owner's eye",
        Some(true),
        json!({}),
        shot,
    );

    for k in [&key, &other_key, &dot_key] {
        crate::workspace::close_terminal(t, k)?;
    }
    t.app(|_, cx| {
        projects.update(cx, |projects, cx| {
            projects.remove(project);
            projects.changed(cx);
        });
    });
    if let Some(explorer) = &explorer {
        t.app(|_, cx| {
            explorer.update(cx, |explorer, cx| {
                for id in &others {
                    explorer.set_project_expanded(*id, true, cx);
                }
            });
        });
    }
    t.settle(200);
    Ok(())
}
