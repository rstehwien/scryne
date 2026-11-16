//! scryned (spec 011 R9): the connection and both versions in the status
//! bar's tooltip; a lost connection keeps the last screen and takes no
//! input, then reconnects and reattaches; the Inbox shows the daemon's
//! status, which every client sees; and a daemon of another level is
//! refused, then stopped.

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

/// R9.5: a daemon of another level refuses the UI, which shows R3.5's
/// message and its session, then stops it.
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

    let stopped = match &refusal {
        Some(refusal) => t.with_ws(|ws, _, cx| ws.stop_refused(&refusal.socket, cx)),
        None => Err("no refusal".into()),
    };
    let exited = t.wait_until(Duration::from_secs(10), |_| serving.is_finished());
    let left = t.read(|ws, _| ws.refusals().len());
    t.check(
        "scryned.stop-other",
        AREA,
        "Stop scryned… on the refused daemon ends its sessions and retires it, so it exits",
        Some(stopped.is_ok() && exited.is_some() && left == 0),
        json!({"stopped": format!("{stopped:?}"), "exited_after_ms": exited.map(|d| d.as_millis()), "refusals_left": left}),
    );
    if exited.is_none() {
        other.stop();
    }
    Ok(())
}
