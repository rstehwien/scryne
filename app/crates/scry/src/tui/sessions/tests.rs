//! An agent's or shell's own commands in the model: what each session
//! state offers, Rename and its automatic name, Move to project… from
//! `No project`, End's question, Resume opening the new session, Remove
//! closing its views, the commands on a focused terminal, New agent's
//! last row, where New file, New agent and New shell act, the dialog
//! saying how to add a launch profile, settings and detected profiles in
//! New agent and New shell, Copy settings entry, Detect profiles in the
//! palette and the no-profile dialog, and a session keeping its
//! profile's name.

use std::collections::BTreeMap;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_protocol::events::{Action, RowChange};
use scryne_protocol::types::{Row, Version};

use super::*;
use crate::tui::app::{plain, text};
use crate::tui::commands::more as context;
use crate::tui::glyphs::GlyphSet;
use crate::tui::model::fixtures::*;
use crate::tui::model::{DaemonInfo, Link, Message, Update, Workspace};
use crate::tui::navigator::Key;
use crate::tui::panels::Resource;

/// Alpha, connected: atlas and notes, a running fixture agent and a shell
/// in atlas, an exited shell, a lost agent and an ending shell in atlas,
/// and a shell in `No project`; beta, not connected, with a shell of its
/// own.
fn workspaces() -> Vec<Workspace> {
    let now = Instant::now();
    let mut alpha = Workspace::new("alpha", id("w1"), true);
    alpha.apply(
        Update::Snapshot(vec![
            project("p1", "atlas", &["r1"]),
            project("p2", "notes", &["r2"]),
            root("r1", "/s/atlas", None),
            root("r2", "/s/notes", None),
            profile("fa", "Fixture agent", true),
            profile("sh", "Shell", false),
            launched(session("s1", Some("p1"), "running", "fixture agent"), "fa"),
            session("s2", Some("p1"), "running", "build shell"),
            session("s3", Some("p1"), "exited", "old shell"),
            launched(session("s4", Some("p1"), "lost", "lost agent"), "fa"),
            session("s5", Some("p1"), "ending", "closing shell"),
            session("s6", None, "running", "stray shell"),
        ]),
        now,
    );
    let info = DaemonInfo {
        version: "0.0.1".into(),
        protocol: Version { major: 0, minor: 2 },
        platform: "linux".into(),
        workspace_id: id("w1"),
        connection_id: id("c1"),
        credential_id: id("k1"),
        git: None,
    };
    alpha.apply(Update::Daemon(info), now);
    alpha.apply(Update::Link(Link::Connected), now);
    let mut beta = Workspace::new("beta", id("w2"), false);
    beta.apply(
        Update::Snapshot(vec![project("p9", "beacon", &[]), session("s9", Some("p9"), "running", "beta shell")]),
        now,
    );
    vec![alpha, beta]
}

/// A row's removal, as the daemon sends it.
fn removed(row: &Row) -> RowChange {
    RowChange { action: Action::Remove, kind: row.kind.clone(), id: row.id.clone(), row: None }
}

fn app() -> App {
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, false);
    screen(&mut app);
    app
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(140, 44)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer()).join("\n")
}

fn target(workspace: &str, session: &str) -> Target {
    let project = project_of(workspace, session);
    Target {
        item: Item::Session { workspace: workspace.into(), project, session: id(session) },
        tab: None,
        group: None,
    }
}

/// The project the fixtures put a session in.
fn project_of(workspace: &str, session: &str) -> Option<Id> {
    workspaces().into_iter().find(|space| space.name == workspace).and_then(|space| space.project_of(&id(session)))
}

/// The session change the effects ask of alpha.
fn work(effects: &[Effect]) -> Work {
    let mut calls = effects.iter().filter_map(|effect| match effect {
        Effect::Link(0, Command::Session(call)) => Some(call.work.clone()),
        _ => None,
    });
    match (calls.next(), calls.next()) {
        (Some(work), None) => work,
        _ => panic!("not one session change: {effects:?}"),
    }
}

/// Nothing asked of a worker.
fn no_change(effects: &[Effect]) -> bool {
    !effects.iter().any(|effect| matches!(effect, Effect::Link(..)))
}

fn request(effects: &[Effect]) -> u64 {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Link(_, Command::Session(call)) => Some(call.request),
            _ => None,
        })
        .expect("a session change")
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

const SESSION: [Cmd; 5] =
    [Cmd::RenameSession, Cmd::MoveSession, Cmd::EndSession, Cmd::ResumeSession, Cmd::RemoveSession];

/// The session commands `session` offers, by whether each checks out.
fn offered(app: &App, workspace: &str, session: &str) -> Vec<Cmd> {
    SESSION.into_iter().filter(|cmd| app.check(*cmd, &target(workspace, session)).is_ok()).collect()
}

#[test]
fn each_session_state_offers_its_commands() {
    let app = app();
    let (rename, moving, end, resume, remove) =
        (Cmd::RenameSession, Cmd::MoveSession, Cmd::EndSession, Cmd::ResumeSession, Cmd::RemoveSession);
    assert_eq!(offered(&app, "alpha", "s1"), [rename, moving, end], "a running agent");
    assert_eq!(offered(&app, "alpha", "s2"), [rename, moving, end], "a running shell");
    assert_eq!(offered(&app, "alpha", "s3"), [rename, moving, resume, remove], "an exited shell");
    assert_eq!(offered(&app, "alpha", "s4"), [rename, moving, resume, remove], "a lost agent");
    assert_eq!(offered(&app, "alpha", "s5"), [rename, moving], "an ending shell");
    assert_eq!(offered(&app, "alpha", "s6"), [rename, moving, end], "a shell under No project");
    assert_eq!(offered(&app, "beta", "s9"), [], "a workspace not connected");

    let why = |cmd, session| app.check(cmd, &target("alpha", session)).unwrap_err();
    assert_eq!(why(end, "s3"), "it is not running: it exited");
    assert_eq!(why(end, "s5"), "it is ending already");
    assert_eq!(why(resume, "s1"), "it is still running; End agent or shell… first");
    assert_eq!(why(remove, "s2"), "it is still running; End agent or shell… first");
    assert_eq!(app.check(rename, &target("beta", "s9")).unwrap_err(), "beta is not connected");
    let gone = target("alpha", "s404");
    assert!(app.check(end, &gone).unwrap_err().contains("is gone"), "a session that went");
    let project = Target { item: Item::Project("alpha".into(), id("p1")), tab: None, group: None };
    assert_eq!(app.check(end, &project).unwrap_err(), "select an agent or shell first");
}

#[test]
fn move_to_project_needs_another_project_of_the_workspace() {
    let mut spaces = workspaces();
    spaces[0].apply(Update::Changes(vec![removed(&project("p2", "notes", &["r2"]))]), Instant::now());
    let app = App::new(spaces, GlyphSet::Unicode, BTreeMap::new(), false, false);
    assert_eq!(
        app.check(Cmd::MoveSession, &target("alpha", "s1")).unwrap_err(),
        "alpha has no other project to move it to"
    );
    assert!(app.check(Cmd::MoveSession, &target("alpha", "s6")).is_ok(), "No project's moves to atlas");
}

#[test]
fn rename_sends_the_name_typed_and_empty_restores_the_automatic_one() {
    let mut app = app();
    app.invoke(Cmd::RenameSession, target("alpha", "s2"));
    let shown = screen(&mut app);
    assert!(shown.contains("Rename agent or shell") && shown.contains("Name: build shell▏"), "{shown}");
    assert!(shown.contains("Empty restores the automatic name"), "{shown}");
    // Unchanged: nothing to send.
    assert!(no_change(&app.key(plain(KeyCode::Enter))));
    assert!(app.overlay().is_none());

    app.invoke(Cmd::RenameSession, target("alpha", "s2"));
    for _ in 0.."build shell".len() {
        app.key(plain(KeyCode::Backspace));
    }
    type_text(&mut app, "tests");
    let Work::Rename { session, name, label, revision } = work(&app.key(plain(KeyCode::Enter))) else {
        panic!("not a rename")
    };
    assert_eq!((session, name, label, revision), (id("s2"), "build shell".into(), Some("tests".into()), id("r1")));

    app.invoke(Cmd::RenameSession, target("alpha", "s2"));
    for _ in 0.."build shell".len() {
        app.key(plain(KeyCode::Backspace));
    }
    let Work::Rename { label, .. } = work(&app.key(plain(KeyCode::Enter))) else { panic!("not a rename") };
    assert_eq!(label, None, "empty restores the automatic name");

    app.invoke(Cmd::RenameSession, target("alpha", "s2"));
    app.paste(&"x".repeat(scryne_protocol::rows::NAME_BYTES));
    assert!(no_change(&app.key(plain(KeyCode::Enter))));
    assert!(screen(&mut app).contains("Not renamed: a name is at most"), "the prompt stays with its reason");
}

#[test]
fn a_renamed_session_shows_its_name_in_its_row_and_tab() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    assert!(app.open_item(&target("alpha", "s2").item));
    let mut renamed = session("s2", Some("p1"), "running", "release tests");
    renamed.revision = id("r2");
    let change = Update::Changes(vec![RowChange {
        action: Action::Put,
        kind: renamed.kind.clone(),
        id: renamed.id.clone(),
        row: Some(renamed),
    }]);
    app.apply(Message { workspace: 0, generation: 0, update: change });
    let shown = screen(&mut app);
    assert!(!shown.contains("build shell"), "{shown}");
    let tab = app.panels().find(&Resource::Session { workspace: "alpha".into(), session: "s2".into() }).unwrap();
    assert_eq!(app.tab_label(app.panels().tab(tab).unwrap()), "release tests");
    assert!(shown.lines().any(|line| line.contains("❯ release tests")), "its row:\n{shown}");
}

#[test]
fn move_to_project_lists_the_other_projects_and_moves_one_from_no_project() {
    let mut app = app();
    app.invoke(Cmd::MoveSession, target("alpha", "s1"));
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no picker") };
    assert_eq!(picker.labels(), ["notes"], "atlas is where it is");

    app.invoke(Cmd::MoveSession, target("alpha", "s6"));
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no picker") };
    assert_eq!(picker.labels(), ["atlas", "notes"]);
    assert!(picker.scope.contains("stray shell is in No project"), "{}", picker.scope);
    app.key(plain(KeyCode::Down));
    let Work::Move { session, project, to, revision, .. } = work(&app.key(plain(KeyCode::Enter))) else {
        panic!("not a move")
    };
    assert_eq!((session, project, to, revision), (id("s6"), id("p2"), "notes".into(), id("r1")));
    let call = Work::Move {
        session: id("s6"),
        name: "stray shell".into(),
        revision: id("r1"),
        project: id("p2"),
        to: "notes".into(),
    };
    assert_eq!(call.call(), ("session.move", json!({"sessionId": "s6", "expectedRevision": "r1", "projectId": "p2"})));
}

#[test]
fn end_asks_while_it_runs_then_ends_it_at_the_revision_seen() {
    let mut app = app();
    assert!(no_change(&app.invoke(Cmd::EndSession, target("alpha", "s2"))), "nothing ends before the answer");
    let shown = screen(&mut app);
    assert!(shown.contains("End build shell?") && shown.contains("Its last screen stays"), "{shown}");
    assert!(no_change(&app.key(plain(KeyCode::Esc))), "Esc cancels");
    assert!(app.overlay().is_none());

    app.invoke(Cmd::EndSession, target("alpha", "s2"));
    let effects = app.key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
    let ending = work(&effects);
    assert_eq!(ending, Work::End { session: id("s2"), name: "build shell".into(), revision: id("r1") });
    assert_eq!(ending.call(), ("terminal.end", json!({"sessionId": "s2", "expectedRevision": "r1", "force": false})));
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::Session { request: request(&effects), work: Box::new(ending), outcome: Ok(None) },
    });
    assert!(screen(&mut app).contains("Ended build shell"));
}

#[test]
fn resume_opens_the_new_session_where_its_kind_opens_and_remove_closes_its_views() {
    let mut app = app();
    let effects = app.invoke(Cmd::ResumeSession, target("alpha", "s4"));
    let resuming = work(&effects);
    assert_eq!(resuming.call(), ("terminal.resume", json!({"sessionId": "s4", "mode": "auto"})));
    let update = Update::Session { request: request(&effects), work: Box::new(resuming), outcome: Ok(Some(id("s7"))) };
    app.apply(Message { workspace: 0, generation: 0, update });
    let resumed = Resource::Session { workspace: "alpha".into(), session: "s7".into() };
    let tab = app.panels().find(&resumed).expect("the new session's view opens");
    assert_eq!(app.panels().tab(tab).unwrap().group, "agents", "where a new agent opens");
    assert!(screen(&mut app).contains("Resumed lost agent"));

    let failed = app.invoke(Cmd::ResumeSession, target("alpha", "s3"));
    let update = Update::Session {
        request: request(&failed),
        work: Box::new(work(&failed)),
        outcome: Err("The session's profile has no resume command".into()),
    };
    app.apply(Message { workspace: 0, generation: 0, update });
    assert!(screen(&mut app).contains("Resume agent or shell: The session's profile has no resume command"));

    let exited = Resource::Session { workspace: "alpha".into(), session: "s3".into() };
    assert!(app.open_item(&target("alpha", "s3").item));
    assert!(app.panels().find(&exited).is_some());
    let effects = app.invoke(Cmd::RemoveSession, target("alpha", "s3"));
    let removing = work(&effects);
    assert_eq!(removing.call(), ("terminal.remove", json!({"sessionId": "s3", "expectedRevision": "r1"})));
    assert!(app.panels().find(&exited).is_some(), "its view stays until the daemon removes it");
    let update = Update::Session { request: request(&effects), work: Box::new(removing), outcome: Ok(None) };
    app.apply(Message { workspace: 0, generation: 0, update });
    assert!(app.panels().find(&exited).is_none(), "its view closed");
    assert!(screen(&mut app).contains("Removed old shell and its kept screen"));
}

/// A lost session's view asks for no attachment: it says what happened,
/// and Enter or its button resumes it once, its new view taking its place.
/// Its Remove button clears it.
#[test]
fn a_lost_sessions_view_offers_resume_and_remove() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    let lost = Resource::Session { workspace: "alpha".into(), session: "s4".into() };
    assert!(app.open_item(&target("alpha", "s4").item));
    let effects = app.reconcile();
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Link(_, Command::Attach(session)) if session.as_str() == "s4")),
        "nothing to attach to: {effects:?}"
    );
    let shot = screen(&mut app);
    assert!(shot.contains("[ Resume ]") && shot.contains("[ Remove ]"), "{shot}");
    assert!(shot.contains("lost · Enter resumes it"), "{shot}");
    assert!(!shot.contains("would not attach") && !shot.contains("leaves it running"), "{shot}");

    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    let effects = app.key(enter);
    let resuming = work(&effects);
    assert_eq!(resuming.call(), ("terminal.resume", json!({"sessionId": "s4", "mode": "auto"})));
    assert!(no_change(&app.key(enter)), "one resume at a time");
    assert!(screen(&mut app).contains("Resuming…"));
    let failed = Update::Session {
        request: request(&effects),
        work: Box::new(resuming.clone()),
        outcome: Err("The session's profile has no resume command".into()),
    };
    app.apply(Message { workspace: 0, generation: 0, update: failed });
    assert!(app.panels().find(&lost).is_some(), "it stays when the resume fails");

    let effects = app.key(enter);
    let update = Update::Session { request: request(&effects), work: Box::new(resuming), outcome: Ok(Some(id("s7"))) };
    app.apply(Message { workspace: 0, generation: 0, update });
    let resumed = Resource::Session { workspace: "alpha".into(), session: "s7".into() };
    assert!(app.panels().find(&resumed).is_some());
    assert!(app.panels().find(&lost).is_none(), "the new view takes its place");

    // The lost one's row goes too, so nothing resumes it again.
    let clearing = work(&app.reconcile());
    assert_eq!(clearing.call(), ("terminal.remove", json!({"sessionId": "s4", "expectedRevision": "r1"})));
    assert!(screen(&mut app).contains("Resumed lost agent"));

    assert!(app.open_item(&target("alpha", "s4").item));
    app.reconcile();
    screen(&mut app);
    let effects = app.gone_view_command(Cmd::RemoveSession).expect("a lost session's view");
    assert_eq!(work(&effects).call().0, "terminal.remove");
}

/// Resume all lost agents and shells: every lost one once, but of the
/// agents that would continue one conversation only the latest, and none
/// whose conversation runs already. Tabs keep their places and the focus,
/// and the status line sums up.
#[test]
fn resume_all_starts_each_lost_conversation_once_and_says_how_it_went() {
    let mut app = app();
    assert_eq!(app.check(Cmd::ResumeLost, &Target::none()), Ok(()), "s4 is lost");
    let mut rule = profile("latest", "Latest", true);
    rule.value.insert("restore".into(), json!("resume"));
    let lost = |id: &str, profile: &str, started: &str, conversation: Value| {
        let mut row = launched(session(id, Some("p1"), "lost", id), profile);
        row.value.insert("startedAt".into(), json!(started));
        row.value.insert("cwd".into(), json!({"rootId": "r1", "segments": []}));
        row.value.insert("agentConversationId".into(), conversation);
        row
    };
    let mut running = launched(session("s14", Some("p1"), "running", "resumed before"), "latest");
    running.value.insert("agentConversationId".into(), json!("c-1"));
    let rows = [
        rule,
        lost("s10", "latest", "2026-12-01T01:00:00.000Z", Value::Null),
        lost("s11", "latest", "2026-12-01T02:00:00.000Z", Value::Null),
        lost("s12", "latest", "2026-12-01T03:00:00.000Z", json!("c-2")),
        lost("s13", "latest", "2026-12-01T04:00:00.000Z", json!("c-1")),
        running,
    ];
    let changes = rows
        .into_iter()
        .map(|row| RowChange { action: Action::Put, kind: row.kind.clone(), id: row.id.clone(), row: Some(row) })
        .collect();
    app.apply(Message { workspace: 0, generation: 0, update: Update::Changes(changes) });
    app.activate_project("alpha", &id("p1"));
    assert!(app.open_item(&target("alpha", "s4").item));
    app.reconcile();
    let shot = screen(&mut app);
    assert!(shot.contains("[ Resume all 3 lost ]"), "{shot}");
    let old = Resource::Session { workspace: "alpha".into(), session: "s4".into() };
    let tab = app.panels().find(&old).unwrap();

    let effects = app.gone_view_command(Cmd::ResumeLost).unwrap();
    let calls: Vec<Call> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Session(call)) => Some(call.clone()),
            _ => None,
        })
        .collect();
    let asked: Vec<&str> = calls.iter().map(|call| call.work.session().as_str()).collect();
    assert_eq!(asked, ["s12", "s11", "s4"], "not s10, as s11 has its conversation, nor s13, as s14 has");
    assert!(app.check(Cmd::ResumeLost, &Target::none()).unwrap_err().contains("already"));
    for (call, outcome) in calls.into_iter().zip([Ok(Some(id("n12"))), Err("no room".into()), Ok(Some(id("n4")))]) {
        let update = Update::Session { request: call.request, work: Box::new(call.work), outcome };
        app.apply(Message { workspace: 0, generation: 0, update });
    }
    let new = |session: &str| Resource::Session { workspace: "alpha".into(), session: session.into() };
    assert_eq!(app.panels().find(&new("n4")), Some(tab), "the same tab shows the new session");
    assert_eq!(app.panels().find(&new("n12")), None, "one with no tab gets none");
    let said = app.notice().unwrap().to_string();
    assert!(said.starts_with("Resumed 2 agents and shells; 1 not resumed: s11: no room; 2 left lost"), "{said}");
}

#[test]
fn the_rows_context_menu_and_a_focused_terminal_offer_the_session_commands() {
    let mut app = app();
    let commands = context(&target("alpha", "s6"));
    for cmd in SESSION {
        assert!(commands.contains(&cmd), "{cmd:?} in {commands:?}");
    }
    // A focused terminal is the palette's target.
    app.activate_project("alpha", &id("p1"));
    assert!(app.open_item(&target("alpha", "s3").item));
    let captured = app.capture();
    assert!(
        matches!(&captured.item, Item::Session { workspace, session, .. } if workspace == "alpha" && session.as_str() == "s3"),
        "{captured:?}"
    );
    app.open_palette(captured, None);
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no palette") };
    let choice = |label: &str| picker.choices.iter().find(|choice| choice.label == label).unwrap().disabled.clone();
    assert_eq!(choice("Resume agent or shell"), None);
    assert_eq!(choice("Remove agent or shell"), None);
    assert_eq!(choice("End agent or shell…").as_deref(), Some("it is not running: it exited"));
}

/// New agent here's last row runs Edit workspace settings… (spec Settings
/// file 7), naming the settings file `daemon.settingsFile` gave, or where
/// it usually is before that is known.
#[test]
fn new_agent_lists_every_agent_profile_and_last_edit_workspace_settings() {
    let mut app = app();
    let project = Target { item: Item::Project("alpha".into(), id("p1")), tab: None, group: None };
    assert!(no_change(&app.invoke(Cmd::NewAgentHere, project.clone())), "one agent profile still lists");
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no picker") };
    assert_eq!(picker.labels(), ["Fixture agent", "Add an agent"]);
    assert_eq!(picker.choices[1].disabled, None, "it runs Edit workspace settings…");
    assert_eq!(
        picker.choices[1].detail,
        "Edit workspace settings…: a profile with agent = true in ~/.config/scryned/settings.toml"
    );
    app.key(plain(KeyCode::Down));
    assert!(no_change(&app.key(plain(KeyCode::Enter))), "it opens a tab; the read follows the draw");
    let settings = Resource::File { workspace: "alpha".into(), path: crate::tui::document::SETTINGS.into() };
    assert!(app.panels().find(&settings).is_some(), "alpha's settings file is open");

    // A shell profile alone still starts without asking.
    let effects = app.invoke(Cmd::NewShellHere, project.clone());
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Link(0, Command::Create(_)))), "{effects:?}");

    assert_eq!(settings_file("windows"), r"%APPDATA%\scryned\settings.toml");
    let unknown = add_agent_choice("beta", None, None).detail;
    assert!(unknown.ends_with("in beta's settings.toml"), "{unknown}");
    let read = add_agent_choice("beta", Some("/home/b/.config/scryned/settings.toml"), Some("linux")).detail;
    assert!(read.ends_with("in /home/b/.config/scryned/settings.toml"), "{read}");
}

/// Spec Context menus 3 and Settings file 7: with no launch profile of a
/// kind, New shell here and New agent here run and open a dialog naming
/// the settings file on the workspace's host, as `daemon.settingsFile`
/// gives it, and an example entry: Enter opens Edit workspace settings…,
/// Y copies the example.
#[test]
fn with_no_profile_of_a_kind_new_shell_or_new_agent_says_how_to_add_one() {
    let mut spaces = workspaces();
    let gone = vec![removed(&profile("sh", "Shell", false)), removed(&profile("fa", "Fixture agent", true))];
    spaces[0].apply(Update::Changes(gone), Instant::now());
    let mut app = App::new(spaces, GlyphSet::Unicode, BTreeMap::new(), false, false);
    let project = Target { item: Item::Project("alpha".into(), id("p1")), tab: None, group: None };
    assert_eq!(app.check(Cmd::NewShellHere, &project), Ok(()), "not disabled: it says how");
    assert!(no_change(&app.invoke(Cmd::NewShellHere, project.clone())));
    let Some(Overlay::Ask(ask)) = app.overlay() else { panic!("no dialog: {:?}", app.overlay()) };
    assert_eq!(ask.title, "Add a shell profile");
    let shown = screen(&mut app);
    assert!(shown.contains("alpha has no shell launch profile"), "{shown}");
    assert!(shown.contains("~/.config/scryned/settings.toml"), "the file on alpha's Linux host:\n{shown}");
    assert!(shown.contains("[profiles.shell]") && shown.contains(r#"kind = "shell""#), "the example:\n{shown}");
    assert!(shown.contains("Edit workspace settings…") && shown.contains("Copy example"), "{shown}");
    assert!(shown.contains("Close") && !shown.contains("restart"), "a saved file applies at once:\n{shown}");
    let copied = app.key(plain(KeyCode::Char('y')));
    let example = example_profile(false).to_string();
    let copy = crate::tui::host::Action::Copy { text: example, what: "the example entry".into() };
    assert!(copied.contains(&Effect::Host(copy)), "{copied:?}");
    assert!(app.overlay().is_none(), "copied, it closes");

    // Read at connect, the file's own path is named; Enter edits it.
    let file = "/home/a/.config/scryned/settings.toml".to_string();
    let read = crate::tui::model::DaemonSettings { file: Some(file.clone()), ..Default::default() };
    app.apply(Message { workspace: 0, generation: 0, update: Update::Settings(Box::new(read)) });
    app.invoke(Cmd::NewShellHere, project.clone());
    let shown = screen(&mut app);
    assert!(shown.contains(&file), "the path daemon.settingsFile gave:\n{shown}");
    assert!(no_change(&app.key(plain(KeyCode::Enter))));
    let settings = Resource::File { workspace: "alpha".into(), path: crate::tui::document::SETTINGS.into() };
    assert!(app.panels().find(&settings).is_some(), "Enter opened alpha's settings file");

    app.invoke(Cmd::NewAgentHere, project);
    let Some(Overlay::Ask(ask)) = app.overlay() else { panic!("no dialog: {:?}", app.overlay()) };
    assert_eq!(ask.title, "Add an agent profile");
    let table: Vec<&str> = example_profile(true).lines().collect();
    assert!(ask.lines.windows(table.len()).any(|lines| lines == table.as_slice()), "{:?}", ask.lines);
    assert!(no_change(&app.key(plain(KeyCode::Esc))), "Esc closes, copying nothing");
    assert!(app.overlay().is_none());

    // The host's platform names its file; unknown, both are named.
    let (before, after) = how_to_lines("beta", None, Some("windows"), true);
    assert!(before[1].contains(r"%APPDATA%\scryned\settings.toml"), "{before:?}");
    assert_eq!(after[0], "", "no default Shell to keep beside it: {after:?}");
    assert!(after[1].starts_with("Edit workspace settings… opens that file here"), "{after:?}");
    let (before, _) = how_to_lines("beta", None, None, false);
    assert!(before[1].contains("~/.config/scryned/settings.toml on Linux and macOS"), "{before:?}");
    let (before, _) = how_to_lines("beta", Some(r"C:\Users\b\AppData\Roaming\scryned\settings.toml"), None, false);
    assert!(before[1].ends_with(r"host, C:\Users\b\AppData\Roaming\scryned\settings.toml:"), "{before:?}");
}

/// Spec Context menus 2: New file, New agent and New shell from an agent
/// or shell act in the folder it runs in and its own project (none for one
/// under No project); from a document's text, in its folder and project;
/// from an empty area, in the active project's first folder.
#[test]
fn new_file_agent_and_shell_act_in_the_items_folder_and_project_or_the_active_projects() {
    let at = |root: &str, segments: &[&str]| {
        let names: Vec<Value> = segments.iter().map(|name| json!({"encoding": "utf8", "value": name})).collect();
        json!({"workspaceId": "w1", "rootId": root, "segments": names})
    };
    let mut shell = session("s7", Some("p1"), "running", "docs shell");
    shell.value.insert("cwd".into(), at("r1", &["docs"]));
    let mut stray = session("s8", None, "running", "stray in notes");
    stray.value.insert("cwd".into(), at("r2", &[]));
    let mut spaces = workspaces();
    let put = |row: Row| RowChange { action: Action::Put, kind: row.kind.clone(), id: row.id.clone(), row: Some(row) };
    spaces[0].apply(Update::Changes(vec![put(shell), put(stray)]), Instant::now());
    let mut app = App::new(spaces, GlyphSet::Unicode, BTreeMap::new(), false, false);
    let target = |item: Item| Target { item, tab: None, group: Some("documents".into()) };
    let session = |id_: &str, project: Option<&str>| {
        target(Item::Session { workspace: "alpha".into(), project: project.map(id), session: id(id_) })
    };
    // One shell profile starts at once: where it starts.
    let started = |app: &mut App, target: Target| {
        let effects = app.invoke(Cmd::NewShellHere, target);
        let [Effect::Link(0, Command::Create(create))] = &effects[..] else { panic!("{effects:?}") };
        let names: Vec<String> = create.cwd.segments.iter().map(|name| name.value.clone()).collect();
        (create.project.clone(), create.cwd.root_id.as_str().to_string(), names)
    };
    let docs = (Some(id("p1")), "r1".to_string(), vec!["docs".to_string()]);
    assert_eq!(started(&mut app, session("s7", Some("p1"))), docs);
    assert_eq!(started(&mut app, session("s8", None)), (None, "r2".into(), Vec::new()), "No project stays");
    let text = target(Item::File { workspace: "alpha".into(), path: "/s/atlas/docs/design.md".into() });
    assert_eq!(started(&mut app, text), docs);

    // New file here and New agent here from the shell, in its folder.
    app.invoke(Cmd::NewFileHere, session("s7", Some("p1")));
    let Some(Overlay::Prompt(prompt)) = app.overlay() else { panic!("no prompt: {:?}", app.overlay()) };
    assert_eq!((prompt.folder_path.as_str(), prompt.project.clone()), ("/s/atlas/docs", Some(id("p1"))));
    app.close_overlay();
    app.invoke(Cmd::NewAgentHere, session("s7", Some("p1")));
    assert!(screen(&mut app).contains("alpha › atlas › /s/atlas/docs"), "{}", screen(&mut app));
    app.close_overlay();
    // An agent's or shell's More… offers all three.
    let more = context(&session("s7", Some("p1")));
    for cmd in [Cmd::NewFileHere, Cmd::NewAgentHere, Cmd::NewShellHere] {
        assert!(more.contains(&cmd), "{cmd:?} in {more:?}");
    }

    // An empty area: the active project's first folder, once there is one.
    let empty = target(Item::None);
    assert_eq!(
        app.check(Cmd::NewShellHere, &empty).unwrap_err(),
        "activate a project first: an empty area starts things in the active project"
    );
    app.activate_project("alpha", &id("p2"));
    assert_eq!(started(&mut app, empty), (Some(id("p2")), "r2".into(), Vec::new()));
}

#[test]
fn a_selected_session_row_runs_the_commands_from_its_row() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    app.select_row(Key::Session("alpha".into(), None, id("s6")));
    app.focus_group("projects");
    let captured = app.capture();
    assert_eq!(captured.item, target("alpha", "s6").item, "No project's row targets its session");
}

/// A profile row as a 0.3 daemon sends it: every field, `origin` and
/// `path` among them.
fn listed(id: &str, name: &str, agent: bool, path: Option<&str>) -> Row {
    let value = json!({"name": name, "kind": if agent { "agent" } else { "shell" }, "command": id,
        "program": null, "shell": null, "agent": agent, "resume": null, "resumeFallback": null,
        "resumePick": null, "resumeLatest": if agent { json!(format!("{id} --continue")) } else { json!(null) },
        "restore": "ask", "monitor": agent,
        "watch": if agent { json!([{"label": null, "pattern": "Allow\\?", "status": "needsPermission", "until": null}]) }
            else { json!([]) },
        "icon": if agent { "agent" } else { "shell" }, "label": null, "color": null, "area": null, "shiftEnter": false,
        "origin": if path.is_some() { "detected" } else { "settings" }, "path": path});
    crate::tui::model::fixtures::row("profile", id, value)
}

/// [`app`] with alpha listing detected Claude Code and Aider, after its
/// settings' Fixture agent, and a detected zsh beside its Shell.
fn with_detected() -> App {
    let mut spaces = workspaces();
    let detected = vec![
        listed("claude", "Claude Code", true, Some("/home/u/.local/bin/claude")),
        listed("aider", "Aider", true, Some("/usr/bin/aider")),
        listed("zsh", "zsh", false, Some("/usr/bin/zsh")),
    ];
    let puts = detected
        .into_iter()
        .map(|row| RowChange { action: Action::Put, kind: row.kind.clone(), id: row.id.clone(), row: Some(row) })
        .collect();
    spaces[0].apply(Update::Changes(puts), Instant::now());
    let mut app = App::new(spaces, GlyphSet::Unicode, BTreeMap::new(), false, false);
    screen(&mut app);
    app
}

fn alpha_atlas() -> Target {
    Target { item: Item::Project("alpha".into(), id("p1")), tab: None, group: None }
}

/// Spec Detected launch profiles 6: New agent and New shell list the
/// settings file's profiles first, then the detected ones, each detected
/// row with the program it resolved to.
#[test]
fn new_agent_and_new_shell_list_settings_profiles_then_detected_ones_with_their_paths() {
    let mut app = with_detected();
    app.invoke(Cmd::NewAgentHere, alpha_atlas());
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no picker") };
    assert_eq!(picker.labels(), ["Fixture agent", "Aider", "Claude Code", "Add an agent"]);
    let detail = |label: &str| picker.choices.iter().find(|choice| choice.label == label).unwrap().detail.clone();
    assert_eq!(detail("Claude Code"), "detected · /home/u/.local/bin/claude");
    assert_eq!(detail("Aider"), "detected · /usr/bin/aider");
    assert_eq!(detail("Fixture agent"), "command · Fixture agent", "a settings profile, by what it runs");
    assert!(picker.hints().starts_with(PROFILE_MENU), "the hints say how to open a profile's menu");
    let shown = screen(&mut app);
    assert!(shown.contains("detected · /home/u/.local/bin/claude"), "{shown}");

    // With two shell profiles, New shell asks too: Shell, then zsh.
    app.close_overlay();
    assert!(no_change(&app.invoke(Cmd::NewShellHere, alpha_atlas())));
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no picker") };
    assert_eq!(picker.labels(), ["Shell", "zsh"]);
    assert_eq!(picker.choices[1].detail, "detected · /usr/bin/zsh");
}

/// An agent profile's group follows its `agent` mark: a profile of kind
/// `agent` not marked as one is a shell's.
#[test]
fn a_profiles_group_follows_its_agent_mark() {
    let mut spaces = workspaces();
    let mut unmarked = listed("odd", "Odd agent", true, None);
    unmarked.value.insert("agent".into(), json!(false));
    let put = RowChange { action: Action::Put, kind: "profile".into(), id: id("odd"), row: Some(unmarked) };
    spaces[0].apply(Update::Changes(vec![put]), Instant::now());
    let mut app = App::new(spaces, GlyphSet::Unicode, BTreeMap::new(), false, false);
    app.invoke(Cmd::NewAgentHere, alpha_atlas());
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no picker") };
    assert_eq!(picker.labels(), ["Fixture agent", "Add an agent"]);
    app.close_overlay();
    app.invoke(Cmd::NewShellHere, alpha_atlas());
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no picker") };
    assert_eq!(picker.labels(), ["Odd agent", "Shell"]);
}

/// Spec Detected launch profiles 6: a profile's menu offers Copy settings
/// entry, which copies its whole `[profiles.ID]` table, nulls left out,
/// after a comment naming the program it resolved to; the daemon's
/// settings read it back as the same profile.
#[test]
fn copy_settings_entry_copies_the_whole_entry_the_settings_read_back() {
    let mut app = with_detected();
    app.invoke(Cmd::NewAgentHere, alpha_atlas());
    app.key(plain(KeyCode::Down));
    app.key(plain(KeyCode::Down));
    app.key(KeyEvent::new(KeyCode::F(10), KeyModifiers::SHIFT));
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("no profile menu: {:?}", app.overlay()) };
    assert_eq!(menu.target.item, Item::Profile { workspace: "alpha".into(), profile: id("claude") });
    assert_eq!(menu.current(), Some(crate::tui::menus::Entry::Command(Cmd::CopySettingsEntry)));
    assert!(screen(&mut app).contains("alpha › Claude Code"), "the menu names the profile");
    let copied: Vec<Effect> =
        app.key(plain(KeyCode::Enter)).into_iter().filter(|effect| *effect != Effect::Persist).collect();
    let [Effect::Host(crate::tui::host::Action::Copy { text, what })] = copied.as_slice() else {
        panic!("not one copy: {copied:?}")
    };
    assert_eq!(what, "the settings entry");
    let mut lines = text.lines();
    assert_eq!(
        lines.next(),
        Some("# Detected at /home/u/.local/bin/claude; in settings.toml this entry replaces the detected one")
    );
    assert_eq!(lines.next(), Some("[profiles.claude]"));
    assert!(!text.contains("null") && !text.contains("origin") && !text.contains("path ="), "{text}");
    assert!(text.contains("[[profiles.claude.watch]]"), "{text}");

    let settings = scryned::settings::Settings::parse(text).expect("the entry parses");
    let row = with_detected().workspace("alpha").unwrap().row("profile", &id("claude")).unwrap().clone();
    let mut expected: scryne_protocol::rows::ProfileValue = serde_json::from_value(Value::Object(row.value)).unwrap();
    expected.origin = scryne_protocol::rows::ProfileOrigin::Settings;
    expected.path = None;
    assert_eq!(settings.profiles, [(id("claude"), expected)]);

    // A settings profile's entry has no comment.
    let shell = settings_entry(&listed("shell", "Shell", false, None));
    assert!(shell.starts_with("[profiles.shell]\n"), "{shell}");
    let reread = scryned::settings::Settings::parse(&shell).unwrap();
    assert_eq!(reread.profiles[0].1.name, "Shell");

    // Spec Settings file 7: beside it, the profile's menu offers Edit
    // workspace settings… on the profile's workspace, where the entry goes.
    let profile = Item::Profile { workspace: "alpha".into(), profile: id("claude") };
    let menu = crate::tui::commands::context(crate::tui::commands::Kind::Profile, &profile);
    assert_eq!(menu, [vec![Cmd::CopySettingsEntry, Cmd::WorkspaceSettings]]);
    let mut app = with_detected();
    let target = Target { item: profile, tab: None, group: None };
    assert_eq!(app.check(Cmd::WorkspaceSettings, &target), Ok(()));
    app.invoke(Cmd::WorkspaceSettings, target);
    let settings = Resource::File { workspace: "alpha".into(), path: crate::tui::document::SETTINGS.into() };
    assert!(app.panels().find(&settings).is_some(), "alpha's settings file is open");
}

/// Copy settings entry runs on a profile only; New agent's last row and
/// other pickers' rows open no profile menu.
#[test]
fn copy_settings_entry_needs_a_profile() {
    let mut app = with_detected();
    assert_eq!(
        app.check(Cmd::CopySettingsEntry, &alpha_atlas()),
        Err("choose a profile first: right-click it in New agent here or New shell here".into())
    );
    let gone =
        Target { item: Item::Profile { workspace: "alpha".into(), profile: id("nope") }, tab: None, group: None };
    assert!(app.check(Cmd::CopySettingsEntry, &gone).unwrap_err().contains("is gone"));
    app.invoke(Cmd::NewAgentHere, alpha_atlas());
    for _ in 0..3 {
        app.key(plain(KeyCode::Down));
    }
    app.key(KeyEvent::new(KeyCode::F(10), KeyModifiers::SHIFT));
    assert!(
        matches!(app.overlay(), Some(Overlay::Picker(picker, _)) if picker.current().unwrap().label == "Add an agent"),
        "Add an agent has no profile menu"
    );
}

/// Changed profile rows update an open New agent here, its query kept and
/// the selected profile still selected however the rows reorder.
#[test]
fn changed_profile_rows_update_an_open_picker_keeping_the_selected_profile() {
    let mut app = with_detected();
    app.invoke(Cmd::NewAgentHere, alpha_atlas());
    app.key(plain(KeyCode::Down));
    app.key(plain(KeyCode::Down));
    let selected = |app: &App| {
        let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("the picker closed") };
        (
            picker.labels().iter().map(|label| (*label).to_string()).collect::<Vec<_>>(),
            picker.current().unwrap().label.clone(),
        )
    };
    assert_eq!(selected(&app).1, "Claude Code");
    // A settings profile arrives, and one detected leaves.
    let added = listed("amp", "Amp", true, None);
    let changes = vec![
        RowChange { action: Action::Put, kind: "profile".into(), id: id("amp"), row: Some(added) },
        removed(&listed("aider", "Aider", true, Some("/usr/bin/aider"))),
    ];
    app.apply(Message { workspace: 0, generation: 0, update: Update::Changes(changes) });
    let (labels, current) = selected(&app);
    assert_eq!(labels, ["Amp", "Fixture agent", "Claude Code", "Add an agent"]);
    assert_eq!(current, "Claude Code", "the same profile stays selected");
    let effects = app.key(plain(KeyCode::Enter));
    let created = effects.iter().find_map(|effect| match effect {
        Effect::Link(0, Command::Create(create)) => Some(create.clone()),
        _ => None,
    });
    let created = created.expect("Enter starts the selected profile");
    assert_eq!((created.profile, created.name), (id("claude"), "Claude Code".to_string()));

    // Typed text stays the query.
    app.invoke(Cmd::NewAgentHere, alpha_atlas());
    type_text(&mut app, "cla");
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::Changes(vec![removed(&listed("amp", "Amp", true, None))]),
    });
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("the picker closed") };
    assert_eq!(picker.query, "cla");
    assert_eq!(picker.labels().first(), Some(&"Claude Code"));
}

/// Finding (019 Phase 09): a session started from a profile keeps the
/// name it started with once the profile is no longer listed; a lost
/// shell no longer reads `sh`.
#[test]
fn a_session_keeps_its_profiles_name_once_the_profile_leaves() {
    let mut spaces = workspaces();
    let mut shell = launched(session("s7", Some("p1"), "lost", ""), "sh");
    shell.value.insert("label".into(), json!(null));
    shell.value.insert("meta".into(), json!({crate::tui::model::PROFILE_NAME: "Shell"}));
    let unnamed = launched(session("s8", Some("p1"), "lost", ""), "sh");
    let puts = [shell, unnamed]
        .into_iter()
        .map(|row| RowChange { action: Action::Put, kind: row.kind.clone(), id: row.id.clone(), row: Some(row) })
        .collect();
    spaces[0].apply(Update::Changes(puts), Instant::now());
    spaces[0].apply(Update::Changes(vec![removed(&profile("sh", "Shell", false))]), Instant::now());
    let alpha = &spaces[0];
    let row = alpha.row("session", &id("s7")).unwrap();
    assert_eq!(alpha.session_name(row), "Shell");
    let row = alpha.row("session", &id("s8")).unwrap();
    assert_eq!(alpha.session_name(row), "sh", "a session started without the name has only its program");
}

/// 022 Phase 09 (021 Phase 14's finding): Detect profiles is in the
/// palette and the no-profile dialog, beside Edit workspace settings…;
/// either sends `profile.detect` through the workspace's link, and the
/// status line says what appeared and went, or that nothing changed. A
/// workspace not connected is refused.
#[test]
fn detect_profiles_is_in_the_palette_and_the_no_profile_dialog() {
    let mut app = app();
    let project = Target { item: Item::Project("alpha".into(), id("p1")), tab: None, group: None };
    app.open_palette(project.clone(), None);
    let Some(Overlay::Picker(picker, _)) = app.overlay() else { panic!("no palette") };
    let detect = picker.choices.iter().find(|choice| choice.label == "Detect profiles").expect("in the palette");
    assert_eq!(detect.disabled, None);
    app.close_overlay();

    assert_eq!(app.invoke(Cmd::DetectProfiles, project.clone()), [Effect::Link(0, Command::DetectProfiles)]);
    assert_eq!(app.notice(), Some("Detect profiles on alpha…"));
    let told = |app: &mut App, outcome: Result<Found, String>| {
        app.apply(Message { workspace: 0, generation: 0, update: Update::Detected(outcome) });
        app.notice().unwrap_or_default().to_string()
    };
    let found = Found { appeared: vec!["Codex".into(), "Qwen Code".into()], went: vec!["Aider".into()] };
    assert_eq!(told(&mut app, Ok(found)), "Detect profiles on alpha: Codex, Qwen Code appeared; Aider went");
    assert_eq!(told(&mut app, Ok(Found::default())), "Detect profiles on alpha: nothing changed");
    let went = Found { appeared: Vec::new(), went: vec!["Aider".into()] };
    assert_eq!(told(&mut app, Ok(went)), "Detect profiles on alpha: Aider went");
    assert_eq!(told(&mut app, Err("refused".into())), "Detect profiles on alpha: refused");

    let beta = Target { item: Item::Project("beta".into(), id("p9")), tab: None, group: None };
    assert_eq!(app.check(Cmd::DetectProfiles, &beta), Err("beta is not connected".into()));

    // The no-profile dialog offers it beside Edit workspace settings….
    let mut spaces = workspaces();
    spaces[0].apply(Update::Changes(vec![removed(&profile("fa", "Fixture agent", true))]), Instant::now());
    let mut app = App::new(spaces, GlyphSet::Unicode, BTreeMap::new(), false, false);
    app.invoke(Cmd::NewAgentHere, project);
    let Some(Overlay::Ask(ask)) = app.overlay() else { panic!("no dialog: {:?}", app.overlay()) };
    let labels: Vec<&str> = ask.choices.iter().map(|(_, label, _)| label.as_str()).collect();
    assert_eq!(labels, ["Edit workspace settings…", "Detect profiles", "Copy example", "Close"]);
    let shown = screen(&mut app);
    assert!(shown.contains("Detect profiles looks again for agents installed since"), "{shown}");
    let effects = app.key(plain(KeyCode::Char('d')));
    assert!(effects.contains(&Effect::Link(0, Command::DetectProfiles)), "{effects:?}");
    assert!(app.overlay().is_none(), "it closes; the status line tells");
    assert_eq!(app.notice(), Some("Detect profiles on alpha…"));
}

/// 017 Phase 18: Add an agent's detail ends in the settings file, whose end
/// a narrow row keeps.
#[test]
fn add_an_agents_row_keeps_the_settings_files_end() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    let choice = add_agent_choice("alpha", Some("/home/a/.config/scryned/profiles/agents/settings.toml"), None);
    let mut picker = crate::tui::palette::Picker::new("New agent here", "Agents", vec![choice]);
    let area = Rect::new(0, 0, 100, 8);
    let mut buf = Buffer::empty(area);
    let styles = crate::tui::style::Styles::terminal(true);
    picker.render(area, &mut buf, None, (&styles, GlyphSet::Unicode), crate::tui::chrome::Pointer::default());
    let rows: Vec<String> =
        (0..area.height).map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect();
    let row = rows.iter().find(|row| row.contains("Add an agent")).expect("the row");
    assert!(row.contains("agent = true in …/") && row.contains("/settings.toml"), "{row:?}");
}
