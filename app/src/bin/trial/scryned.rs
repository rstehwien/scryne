//! scryned (spec 011 R7, R9): the connection and both versions in the
//! status bar's tooltip; a lost connection keeps the last screen and takes
//! no input, then reconnects and reattaches; the Inbox shows the daemon's
//! status, which every client sees; the logout warning; Stop scryned… for
//! the UI's own daemon; and a daemon of another level is refused, retired,
//! then stopped.

use std::time::Duration;

use gpui_kit::AppContext as _;
use gpui_kit::component::{WindowExt as _, dock::DockPlacement};
use scryne::{
    panels::inbox,
    sessions::{
        status::Status,
        terminal::{Attach, daemon, daemon_state},
    },
    workspace::daemon::tooltip_text,
};
use scryne_client::Identity;
use scryne_protocol::{ClientInfo, PROTOCOL, ProtocolVersion, Reply, Request, Role, SessionCreate, SessionInfo, Size};
use scryne_transport::{Link, runtime_dir, socket_path};
use serde_json::json;

use crate::harness::{Trial, bash_norc};
use crate::inbox::{fake_agent, new_project, report};

const AREA: &str = "scryned";
const WAIT: Duration = Duration::from_secs(5);

pub fn scryned(t: &mut Trial) -> anyhow::Result<()> {
    connected(t);
    lost_and_back(t)?;
    daemon_status(t)?;
    logout_warning(t);
    stop_own_prompt(t)?;
    other_level(t)?;
    Ok(())
}

fn identity(protocol: ProtocolVersion) -> Identity {
    let client = ClientInfo { name: "trial".into(), version: "0".into() };
    Identity { protocol, ..Identity::new(client, uuid::Uuid::new_v4(), Role::Cli) }
}

fn connected(t: &mut Trial) {
    let state = t.app(|_, cx| daemon_state(cx).read(cx).state.clone());
    let tooltip = tooltip_text(&state);
    let versions = tooltip.contains(&format!("Scryne {}", env!("CARGO_PKG_VERSION")))
        && tooltip.contains("runs scryned")
        && tooltip.contains(&format!("protocol {PROTOCOL}"));
    t.check(
        "scryned.connected",
        AREA,
        "The UI is connected to its own scryned, and the status bar's tooltip names both sides' versions",
        Some(matches!(state, scryne::sessions::daemon::LinkState::Connected(_)) && versions),
        json!({"tooltip": tooltip}),
    );
}

/// R9.3: the tab keeps its last screen, says so, and takes no input; the
/// UI reconnects and reattaches, and nothing typed meanwhile is sent.
fn lost_and_back(t: &mut Trial) -> anyhow::Result<()> {
    let spec = bash_norc("link", &t.root, Some("$ "), &[]);
    let (key, _) = t.new_terminal(spec, DockPlacement::Center)?;
    let s = t.terminal_session(&key)?;
    t.wait_text(&s, WAIT, |x| x.trim_end().ends_with('$'));
    t.write(&s, "echo BEFORE-$((6*7))\r");
    t.wait_text(&s, WAIT, |x| x.contains("BEFORE-42"));
    let pid = t.sess_info(&s).1;

    t.app(|_, cx| daemon(cx).drop_connection());
    let lost = t.wait_until(Duration::from_millis(900), |t| t.h.cx.read_entity(&s, |s, _| s.is_disconnected()));
    let kept = t.text(&s).contains("BEFORE-42");
    t.write(&s, "echo TYPED-$((1+1))\r");
    // I6: an end that cannot reach scryned says so, and can be tried again.
    let end = t.app(|_, cx| s.update(cx, |s, _| s.shutdown()));
    let shot = t.shot("scryned-disconnected");
    t.check_shot(
        "scryned.disconnected",
        AREA,
        "When the connection is lost, a session's tab keeps its last screen, shows \"Disconnected: reconnecting\" and takes no input",
        Some(lost.is_some() && kept),
        json!({"lost_after_ms": lost.map(|d| d.as_millis()), "screen_kept": kept, "pid": pid}),
        shot,
    );

    let back =
        t.wait_until(Duration::from_secs(10), |t| t.h.cx.read_entity(&s, |s, _| s.attach_state() == Attach::Attached));
    t.write(&s, "echo AFTER-$((2*3))\r");
    t.wait_text(&s, WAIT, |x| x.contains("AFTER-6"));
    let text = t.text(&s);
    let (_, pid_after, alive) = t.sess_info(&s);
    t.check(
        "scryned.end-while-disconnected",
        AREA,
        "Ending a session while disconnected reports that the end did not reach scryned, and the session keeps running",
        Some(end.is_err() && alive && pid_after == pid),
        json!({"end": format!("{end:?}"), "alive_after_reconnect": alive}),
    );
    t.check(
        "scryned.reconnect",
        AREA,
        "The UI reconnects on its schedule (1 s first) and reattaches: the same process, its screen, new input works, and what was typed while disconnected is never sent",
        Some(
            back.is_some()
                && alive
                && pid_after == pid
                && text.contains("BEFORE-42")
                && text.contains("AFTER-6")
                && !text.contains("TYPED-2"),
        ),
        json!({"back_after_ms": back.map(|d| d.as_millis()), "pid_before": pid, "pid_after": pid_after,
               "typed_while_lost_ran": text.contains("TYPED-2")}),
    );
    crate::workspace::close_terminal(t, &key)
}

/// The session as another client of the daemon lists it.
fn listed(link: &mut Link, session_id: uuid::Uuid) -> Option<SessionInfo> {
    match link.request(Request::SessionList {}, WAIT) {
        Ok(Reply::Sessions(sessions)) => sessions.into_iter().find(|info| info.session_id == session_id),
        _ => None,
    }
}

/// R9.4: the Inbox's row comes from `session.changed`, and Mark read is a
/// request the daemon applies, so another client sees it.
fn daemon_status(t: &mut Trial) -> anyhow::Result<()> {
    let dir = t.out.join("scryned-status");
    std::fs::create_dir_all(&dir)?;
    let project = new_project(t, "Daemon status", &dir);
    let fake = fake_agent(t, "reporter", &dir, project)?;
    // Seen while focused, a report would be read at once.
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let done = report(t, &fake, "state=done", Status::Done);
    let row = t.app(|_, cx| inbox::entries(cx).into_iter().find(|entry| entry.session == fake.id));
    let session_id = t.h.cx.read_entity(&fake.s, |s, _| s.spec.session_id);
    let socket = socket_path(&runtime_dir(), PROTOCOL.level());
    let mut link = Link::connect(&socket, identity(PROTOCOL), WAIT)?;
    let before = listed(&mut link, session_id).map(|info| (info.status.state, info.status.unread));

    let s = fake.s.clone();
    t.app(|_, cx| s.update(cx, |s, cx| s.mark_read(cx)));
    let mut after = None;
    for _ in 0..50 {
        after = listed(&mut link, session_id).map(|info| (info.status.state, info.status.unread));
        if after.is_some_and(|(_, unread)| !unread) {
            break;
        }
        t.settle(100);
    }
    t.check(
        "inbox.daemon-status",
        "inbox",
        "The Inbox's row comes from the daemon's status: a report makes it done and unread for every client, and Mark read is applied by the daemon",
        Some(
            done && row.is_some_and(|row| row.status == Status::Done && row.unread)
                && before == Some((scryne_protocol::Status::Done, true))
                && after == Some((scryne_protocol::Status::Done, false)),
        ),
        json!({"ui_done": done, "inbox_row": row.map(|row| json!({"status": row.status.label(), "unread": row.unread})),
               "other_client_before": format!("{before:?}"), "other_client_after_mark_read": format!("{after:?}")}),
    );
    crate::workspace::close_terminal(t, &fake.key)?;
    let projects = t.read(|ws, _| ws.projects().clone());
    t.app(|_, cx| {
        projects.update(cx, |p, cx| {
            p.remove(project);
            p.changed(cx);
        });
    });
    Ok(())
}

/// R7.1: the logout warning stays on screen until dismissed. Whether it
/// applies depends on logind, so the trial shows it directly.
fn logout_warning(t: &mut Trial) {
    let before = t.app(|window, cx| window.notifications(cx).len());
    t.with_ws(|ws, window, cx| ws.show_logout_warning(scryne_transport::launch::LOGOUT_WARNING, window, cx));
    t.settle(100);
    let shown = t.app(|window, cx| window.notifications(cx).len());
    let shot = t.shot("scryned-logout-warning");
    t.settle(6000);
    let kept = t.app(|window, cx| window.notifications(cx).len());
    t.app(|window, cx| window.clear_notifications(cx));
    t.check_shot(
        "scryned.logout-warning",
        AREA,
        "The UI warns that logging out ends every session, naming loginctl enable-linger, and the warning stays until dismissed",
        Some(shown == before + 1 && kept == shown),
        json!({"before": before, "shown": shown, "after_6_s": kept}),
        shot,
    );
}

/// R7.3: Stop scryned… on the status bar's item asks the UI's own daemon
/// which sessions stopping it ends, and lists them before ending any.
fn stop_own_prompt(t: &mut Trial) -> anyhow::Result<()> {
    let socket = t.app(|_, cx| daemon(cx).socket().to_path_buf());
    let mut link = Link::connect(&socket, identity(PROTOCOL), WAIT)?;
    let running = match link.request(Request::SessionList {}, WAIT)? {
        Reply::Sessions(sessions) => sessions.into_iter().filter(|info| info.exit.is_none()).count(),
        _ => anyhow::bail!("session.list gave another reply"),
    };
    drop(link);
    t.with_ws(|ws, window, cx| ws.ask_stop_scryned(socket.clone(), window, cx));
    t.wait_until(WAIT, |t| t.read(|ws, _| ws.stop_prompt().is_some()));
    let listed = t.read(|ws, _| ws.stop_prompt().map(|plan| plan.sessions.len()));
    let dialog = t.app(|window, cx| window.has_active_dialog(cx));
    let shot = t.shot("scryned-stop-own");
    t.app(|window, cx| window.close_all_dialogs(cx));
    t.settle(100);
    let state = t.app(|_, cx| daemon_state(cx).read(cx).state.clone());
    t.check_shot(
        "scryned.stop-own-prompt",
        AREA,
        "Stop scryned… for the UI's own daemon lists the sessions stopping it ends; cancelling leaves it running",
        Some(
            dialog
                && listed == Some(running)
                && running > 0
                && matches!(state, scryne::sessions::daemon::LinkState::Connected(_)),
        ),
        json!({"listed": listed, "running": running, "dialog": dialog}),
        shot,
    );
    Ok(())
}

/// R9.5: a daemon of another level refuses the UI, which shows R3.5's
/// message and its session; Retire takes it out of the offer for the rest
/// of the launch, and Stop scryned… asks it afresh, then stops it.
fn other_level(t: &mut Trial) -> anyhow::Result<()> {
    let level = ProtocolVersion::new(0, PROTOCOL.minor + 1);
    let mut config = scryned::Config::new(runtime_dir(), t.out.join(format!("state-other-{}", std::process::id())));
    config.protocol = level;
    let socket = config.socket();
    let other = scryned::Daemon::new(config)?;
    let listener = other.bind()?;
    let serving = {
        let other = other.clone();
        std::thread::spawn(move || other.serve(&listener))
    };
    let mut link = Link::connect(&socket, identity(level), WAIT)?;
    let created = link.request(
        Request::SessionCreate(SessionCreate {
            session_id: uuid::Uuid::new_v4(),
            argv: vec!["sleep".into(), "600".into()],
            cwd: None,
            env: std::collections::BTreeMap::new(),
            size: Size { cols: 80, rows: 24 },
            watch: Vec::new(),
            setup: scryne_protocol::Setup::default(),
            meta: scryne_protocol::Meta::new(),
        }),
        WAIT,
    );
    drop(link);
    anyhow::ensure!(created.is_ok(), "the other level's daemon did not start a session: {created:?}");

    // The launch probed once already: a second window, or this one again,
    // does not.
    t.with_ws(|ws, window, cx| ws.probe_scryned_once(window, cx));
    t.settle(500);
    let probed_again = t.read(|ws, _| !ws.refusals().is_empty()) || t.app(|window, cx| window.has_active_dialog(cx));

    t.with_ws(|ws, window, cx| ws.probe_refusals(window, cx));
    t.wait_until(WAIT, |t| t.read(|ws, _| !ws.refusals().is_empty()));
    let refusal = t.read(|ws, _| ws.refusals().first().cloned());
    let dialog = t.app(|window, cx| window.has_active_dialog(cx));
    let shot = t.shot("scryned-refusal");
    let message = refusal.as_ref().map(|refusal| refusal.message.clone()).unwrap_or_default();
    let words = message.contains(&format!("speaks scryned protocol {PROTOCOL}"))
        && message.contains(&format!("(protocol {level})"))
        && message.contains("1 session is still running");
    t.check_shot(
        "scryned.refusal",
        AREA,
        "At launch a daemon of another level refuses the UI, which says so in R3.5's words, with its running session, and offers Retire and Stop",
        Some(dialog && words),
        json!({"dialog": dialog, "message": message}),
        shot,
    );
    t.app(|window, cx| window.close_all_dialogs(cx));
    t.settle(100);

    t.with_ws(|ws, window, cx| ws.retire_refused(socket.clone(), window, cx));
    let retired = t.wait_until(WAIT, |t| t.read(|ws, _| ws.refusals().is_empty()));
    // A retired daemon still refuses until its last session ends; a later
    // window does not probe again.
    t.with_ws(|ws, window, cx| ws.probe_scryned_once(window, cx));
    t.settle(1000);
    let offered_again = t.read(|ws, _| !ws.refusals().is_empty()) || t.app(|window, cx| window.has_active_dialog(cx));
    t.check(
        "scryned.retire",
        AREA,
        "Retire old scryned retires the daemon off the UI thread; it is not offered again this launch, and the launch's probe runs once",
        Some(retired.is_some() && !offered_again && !probed_again && !serving.is_finished()),
        json!({"retired_after_ms": retired.map(|d| d.as_millis()), "offered_again": offered_again,
               "probed_again": probed_again, "still_running": !serving.is_finished()}),
    );

    t.with_ws(|ws, window, cx| ws.ask_stop_scryned(socket.clone(), window, cx));
    t.wait_until(WAIT, |t| t.read(|ws, _| ws.stop_prompt().is_some()));
    let plan = t.read(|ws, _| ws.stop_prompt().cloned());
    t.app(|window, cx| window.close_all_dialogs(cx));
    t.settle(100);
    let listed = plan.as_ref().map(|plan| plan.sessions.len());
    if let Some(plan) = plan {
        t.with_ws(|ws, window, cx| ws.stop_scryned(plan, window, cx));
    }
    let exited = t.wait_until(Duration::from_secs(10), |_| serving.is_finished());
    t.check(
        "scryned.stop-other",
        AREA,
        "Stop scryned… on a daemon of another level asks it afresh which sessions it ends, then stops it through daemon.stop, so it exits",
        Some(listed == Some(1) && exited.is_some()),
        json!({"listed": listed, "exited_after_ms": exited.map(|d| d.as_millis())}),
    );
    if exited.is_none() {
        other.stop();
    }
    Ok(())
}
