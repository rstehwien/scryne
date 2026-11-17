//! Quit and resume: quitting leaves the agents running; after they end (as
//! a reboot ends them), a restarted app types each agent's resume line or
//! shows the "agent not running" banner. The fake agents are `echo` commands in `bash --norc`.

use std::{cell::RefCell, rc::Rc, time::Duration};

use anyhow::Context as _;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, px, size,
};
use scryne::{
    config::Config,
    headless::Headless,
    panels::TerminalPanel,
    sessions::{Sessions, TerminalSession, restore::Button},
    workspace::{PanelEntity, Workspace},
};
use serde_json::json;

use crate::harness::{Trial, WINDOW, center, last_id};

const AREA: &str = "restore";

/// A started session, before the restart.
struct Started {
    key: String,
    label: String,
    agent_session: Option<String>,
    session_id: uuid::Uuid,
}

pub fn resume(t: &mut Trial) -> anyhow::Result<()> {
    let dir = t.out.join("resume");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("settings.jsonc");
    let bash = r#""shell": ["bash", "--norc", "--noprofile"], "agent": true"#;
    std::fs::write(
        &file,
        format!(
            r#"{{
  "profiles": {{
    "resumes": {{ {bash}, "label": "Resumes", "icon": "claude", "command": "echo START {{agent_session}}",
                 "resume": "echo RESUMED {{agent_session}}", "resume_fallback": "echo FALLBACK" }},
    "asks": {{ {bash}, "label": "Asks", "command": "echo ASKS", "resume": "echo RESUMED-ASK", "restore": "ask" }},
    "fresh": {{ {bash}, "label": "Fresh", "command": "echo FRESH {{agent_session}}" }},
    "latest": {{ {bash}, "label": "Latest", "icon": "codex", "command": "echo LATEST", "resume": "echo LAST",
                "resume_latest": true, "resume_pick": "echo PICK" }},
  }},
}}"#
        ),
    )?;
    let previous = t.app(|_, cx| {
        let previous = cx.global::<Config>().file().to_path_buf();
        cx.set_global(Config::load(file.clone()));
        previous
    });

    let mut started: Vec<Started> = Vec::new();
    for name in ["resumes", "asks", "fresh", "latest", "latest"] {
        let cwd = dir.clone();
        let panel = t.with_ws(|ws, window, cx| ws.start_profile(name, cwd, window, cx)).context(name)?;
        let session = t.h.cx.read_entity(&panel, |p, _| p.session().clone());
        t.settle(100);
        started.push(t.h.cx.read_entity(&session, |s, _| Started {
            key: s.key().to_string(),
            label: String::new(),
            agent_session: s.spec.agent_session.clone(),
            session_id: s.spec.session_id,
        }));
    }
    // Labels once all have started: the two `latest` get suffixes.
    for s in &mut started {
        let session = t.terminal_session(&s.key)?;
        s.label = t.app(|_, cx| scryne::workspace::quit::shown_label(&session, cx).to_string());
    }
    // The first `latest` is focused last, against the order of starting
    // and saving, so it alone resumes with `--last`.
    let (first_latest, second_latest) = (started[3].key.clone(), started[4].key.clone());
    t.focus_key(&second_latest);
    t.settle(100);
    t.focus_key(&first_latest);
    t.settle(100);
    let first = t.terminal_session(&started[0].key)?;
    t.wait_text(&first, Duration::from_secs(8), |text| text.contains("START"));

    // Quitting asks only about unsaved documents: the agents keep running
    // on scryned (spec 011 R7.2).
    let (prompt, dirty) = t.read(|ws, cx| {
        (ws.quit_prompt_for(cx), scryne::documents::Documents::global(cx).read(cx).dirty_paths(cx).len())
    });
    let mut running = Vec::new();
    for s in &started {
        let session = t.terminal_session(&s.key)?;
        running.push(t.h.cx.read_entity(&session, |s, _| s.is_alive() && s.status().is_agent()));
    }
    t.check(
        "sessions.quit-keeps-sessions",
        "sessions",
        "With agent sessions running, quitting asks only about unsaved documents: the sessions keep running on scryned",
        Some(running.iter().all(|alive| *alive) && prompt.files.len() == dirty),
        json!({"agents_running": running, "prompt_files": prompt.files, "dirty_documents": dirty}),
    );

    // Restart: a second app loads the saved layout. The sessions are ended
    // first, as a reboot ends them, so the restart relaunches them: one
    // scryned still ran would reattach instead (see `restart`).
    let path = dir.join("layout.json");
    std::fs::write(&path, t.read(|ws, cx| ws.layout_json(cx)))?;
    let mut ending = Vec::new();
    for s in &started {
        let session = t.terminal_session(&s.key)?;
        let _ = t.app(|_, cx| session.update(cx, |s, _| s.shutdown()));
        ending.push(session);
    }
    let ended = t.wait_until(Duration::from_secs(10), |t| {
        ending.iter().all(|s| t.h.cx.read_entity(s, |s, _| s.exit_info().is_some()))
    });
    anyhow::ensure!(ended.is_some(), "the resume section's sessions did not end");
    t.settle(300);
    let mut h = Headless::new();
    let cell: Rc<RefCell<Option<Entity<Workspace>>>> = Rc::default();
    let root = t.root.clone();
    let handle = h.open(size(px(WINDOW.0), px(WINDOW.1)), {
        let cell = cell.clone();
        move |window, cx| {
            let ws = cx.new(|cx| Workspace::with_layout_path(root, Some(path), window, cx));
            *cell.borrow_mut() = Some(ws.clone());
            ws
        }
    })?;
    let w: AnyWindowHandle = handle.into();
    let ws = cell.borrow().clone().context("restarted workspace")?;
    h.settle(w, Duration::from_millis(500));
    let panels = h.update(w, |_, cx| ws.read(cx).panels(cx))?;
    let restored: Vec<Option<Entity<TerminalPanel>>> = started
        .iter()
        .map(|s| {
            panels.iter().find(|p| p.key.as_ref() == s.key).and_then(|p| match &p.entity {
                PanelEntity::Terminal(panel) => Some(panel.clone()),
                _ => None,
            })
        })
        .collect();
    let session = |h: &mut Headless, ix: usize| -> Option<Entity<TerminalSession>> {
        restored[ix].as_ref().map(|panel| h.cx.read_entity(panel, |p, _| p.session().clone()))
    };
    let lines = |h: &mut Headless, ix: usize| -> Vec<String> {
        session(h, ix)
            .map(|s| h.cx.read_entity(&s, |s, _| s.text_snapshot()).lines().map(|l| l.trim().to_string()).collect())
            .unwrap_or_default()
    };
    let banner = |h: &mut Headless, ix: usize| -> Option<(Button, Option<String>)> {
        let s = session(h, ix)?;
        h.cx.read_entity(&s, |s, _| s.banner().map(|b| (b.button, b.line.clone())))
    };
    // The typed lines wait for the shell to print its prompt and go quiet.
    let resumed_line = format!("RESUMED {}", started[0].agent_session.clone().unwrap_or_default());
    for _ in 0..40 {
        h.settle(w, Duration::from_millis(250));
        if lines(&mut h, 0).contains(&resumed_line) && lines(&mut h, 3).contains(&"LAST".to_string()) {
            break;
        }
    }
    let resumes = lines(&mut h, 0);
    let typed = resumes.iter().any(|l| l.ends_with("|| echo FALLBACK"));
    let resumed = resumes.contains(&resumed_line) && !resumes.contains(&"FALLBACK".to_string());
    let latest_resumed = lines(&mut h, 3).contains(&"LAST".to_string());
    let banners: Vec<_> = (0..started.len()).map(|ix| banner(&mut h, ix)).collect();
    let fresh_id = session(&mut h, 2).and_then(|s| h.cx.read_entity(&s, |s, _| s.spec.agent_session.clone()));
    let all_found = restored.iter().all(Option::is_some);
    t.check(
        "restore.resume-typed",
        AREA,
        "After a restart, an agent with `resume` types `<resume> || <resume_fallback>` in bash and resumes its own conversation; of two `resume_latest` sessions in one cwd, the last focused (the first started) types the resume",
        Some(all_found && typed && resumed && latest_resumed && banners[0].is_none() && banners[3].is_none()),
        json!({"found": all_found, "typed_with_fallback": typed, "resumed": resumed, "expected": resumed_line,
               "latest_resumed": latest_resumed, "resumes_tail": resumes.iter().rev().filter(|l| !l.is_empty()).take(4).collect::<Vec<_>>()}),
    );
    let expect = |button: Button, line: &str| Some((button, Some(line.to_string())));
    let fresh_line = format!("echo FRESH {}", fresh_id.clone().unwrap_or_default());
    let fresh_ok = banners[2] == expect(Button::Restart, &fresh_line)
        && fresh_id.is_some()
        && fresh_id != started[2].agent_session;
    let shown: Vec<_> =
        banners.iter().map(|b| b.as_ref().map(|(button, line)| json!([button.label(), line]))).collect();
    t.check(
        "restore.resume-banners",
        AREA,
        "After a restart, `restore: ask` shows the banner with Resume; an agent without `resume` shows Restart with a fresh {agent_session}; the other `resume_latest` session shows Resume with `resume_pick`",
        Some(banners[1] == expect(Button::Resume, "echo RESUMED-ASK") && fresh_ok && banners[4] == expect(Button::Resume, "echo PICK")),
        json!({"banners": shown, "fresh_id_changed": fresh_id != started[2].agent_session}),
    );

    // Resume types its line and drops the banner; so does typing.
    h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.focus_key(&started[1].key, window, cx)))?;
    h.settle(w, Duration::from_millis(300));
    let shot = {
        let file = "resume-banner.png".to_string();
        h.screenshot(w, t.out.join(&file)).ok().map(|()| file)
    };
    // Click the banner's button.
    let button_id = format!("Name(\"banner-{}\")", started[1].key);
    let button = h.update(w, |window, _| window.elements())?.into_iter().find(|e| last_id(e) == button_id);
    if let Some(button) = &button {
        let position = center(button.bounds());
        h.update(w, |window, cx| {
            let click = |count| MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: count,
                first_mouse: false,
            };
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
            window.dispatch_event(PlatformInput::MouseDown(click(1)), cx);
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }),
                cx,
            );
        })?;
    }
    for _ in 0..20 {
        h.settle(w, Duration::from_millis(100));
        if lines(&mut h, 1).contains(&"RESUMED-ASK".to_string()) {
            break;
        }
    }
    let pressed =
        button.is_some() && banner(&mut h, 1).is_none() && lines(&mut h, 1).contains(&"RESUMED-ASK".to_string());
    if restored[2].is_some() {
        h.update(w, |window, cx| ws.update(cx, |ws, cx| ws.focus_key(&started[2].key, window, cx)))?;
        h.settle(w, Duration::from_millis(100));
        h.key(w, "x")?;
        h.settle(w, Duration::from_millis(200));
    }
    let typed_over = restored[2].is_some() && banner(&mut h, 2).is_none();
    t.check_shot(
        "restore.resume-banner-button",
        AREA,
        "Clicking the banner's Resume button types its line, which runs, and the banner goes; typing in the session also removes it",
        Some(pressed && typed_over),
        json!({"button_found": button.is_some(), "pressed": pressed, "typed_over": typed_over}),
        shot,
    );

    // Stop the restarted shells before the app is dropped, then close what
    // this section started. The restarted app reattached the other
    // sessions, which the trial's app still uses: those keep running.
    let ours: Vec<uuid::Uuid> = started.iter().map(|s| s.session_id).collect();
    h.update(w, |_, cx| {
        let ids: Vec<u64> = Sessions::global(cx)
            .read(cx)
            .all()
            .iter()
            .filter(|s| ours.contains(&s.read(cx).spec.session_id))
            .map(|s| s.read(cx).id)
            .collect();
        for id in ids {
            let _ = Sessions::close(id, cx);
        }
    })?;
    for s in &started {
        crate::workspace::close_terminal(t, &s.key)?;
    }
    t.app(|_, cx| cx.set_global(Config::empty(previous)));
    t.settle(200);
    Ok(())
}
