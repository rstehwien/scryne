//! A project's own commands in the model: the path field's completion
//! and checks, New project…, Add folder…, Rename, Remove with each
//! session choice, Remove from project and its refusal for a last folder,
//! and empty states 2 and 3.

use std::collections::BTreeMap;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_protocol::methods::{EntryKind, FileEntry};
use scryne_protocol::types::{Location, Name, Version};

use super::*;
use crate::tui::app::{plain, text};
use crate::tui::commands::entries as context;
use crate::tui::fetch::{FileCommand, Listed};
use crate::tui::glyphs::GlyphSet;
use crate::tui::model::fixtures::*;
use crate::tui::model::{DaemonInfo, Link, Update};

const HOME: &str = "/home/u";

fn connected(workspace: &mut Workspace, rows: Vec<Row>, platform: &str) {
    let now = Instant::now();
    workspace.apply(Update::Snapshot(rows), now);
    let info = DaemonInfo {
        version: "0.0.1".into(),
        protocol: Version { major: 0, minor: 2 },
        platform: platform.into(),
        workspace_id: workspace.workspace_id.clone(),
        connection_id: id("c1"),
        credential_id: id("k1"),
        git: None,
    };
    workspace.apply(Update::Daemon(info), now);
    workspace.apply(Update::Link(Link::Connected), now);
}

/// Alpha on this machine: atlas with two folders and a running shell,
/// notes with one folder, and spare with none; beta over SSH, with no
/// projects.
fn workspaces() -> Vec<Workspace> {
    let mut alpha = Workspace::new("alpha", id("w1"), true);
    connected(
        &mut alpha,
        vec![
            project("p1", "atlas", &["r1", "r2"]),
            project("p2", "notes", &["r3"]),
            project("p3", "spare", &[]),
            root("r1", "/home/u/src/atlas", None),
            root("r2", "/home/u/src/atlas-docs", None),
            root("r3", "/home/u/notes", None),
            root("r9", "/srv/data", None),
            session("s1", Some("p1"), "running", "build shell"),
            session("s2", Some("p1"), "exited", "old shell"),
        ],
        "linux",
    );
    let mut beta = Workspace::new("beta", id("w2"), false);
    connected(&mut beta, vec![root("r5", "/home/b/src/beacon", None)], "linux");
    vec![alpha, beta]
}

fn app() -> App {
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, false);
    app.set_home(Some(HOME.into()));
    screen(&mut app);
    app
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(140, 44)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer()).join("\n")
}

fn press(app: &mut App, code: KeyCode) -> Vec<Effect> {
    app.key(plain(code))
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

fn dialog(app: &App) -> Dialog {
    match app.overlay() {
        Some(Overlay::Project(dialog)) => (**dialog).clone(),
        other => panic!("no project dialog: {other:?}"),
    }
}

/// The project change the effects ask of workspace `index`.
fn call(effects: &[Effect], index: usize) -> Call {
    let mut calls = effects.iter().filter_map(|effect| match effect {
        Effect::Link(at, Command::Project(call)) if *at == index => Some(call.clone()),
        _ => None,
    });
    match (calls.next(), calls.next()) {
        (Some(call), None) => call,
        _ => panic!("not one project change: {effects:?}"),
    }
}

fn no_call(effects: &[Effect]) -> bool {
    !effects.iter().any(|effect| matches!(effect, Effect::Link(_, Command::Project(_))))
}

fn find(screen: &str, needle: &str) -> (u16, u16) {
    for (row, line) in screen.lines().enumerate() {
        if let Some(at) = line.find(needle) {
            let column = line[..at].chars().count();
            return (u16::try_from(column).unwrap(), u16::try_from(row).unwrap());
        }
    }
    panic!("no {needle:?} on\n{screen}");
}

fn click(app: &mut App, (column, row): (u16, u16)) -> Vec<Effect> {
    let mut effects = Vec::new();
    for kind in [MouseEventKind::Down(MouseButton::Left), MouseEventKind::Up(MouseButton::Left)] {
        effects.extend(app.mouse(MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE }));
    }
    effects
}

fn on_project(project: &str) -> Target {
    Target { item: Item::Project("alpha".into(), id(project)), tab: None, group: None }
}

fn on_root(project: &str, root: &str) -> Target {
    Target {
        item: Item::Root { workspace: "alpha".into(), project: id(project), root: id(root) },
        tab: None,
        group: None,
    }
}

/// A folder of `root` in workspace 0, listed with these folders and a
/// file.
fn listed(app: &mut App, root: &str, segments: &[&str], folders: &[&str]) {
    let folder = Location {
        workspace_id: id("w1"),
        root_id: id(root),
        segments: segments.iter().map(|name| Name::utf8(*name)).collect(),
    };
    let entry = |name: &str, kind| FileEntry {
        name: Name::utf8(name),
        kind,
        hidden: false,
        ignored: false,
        repository_id: None,
        symlink_target: None,
        version: None,
    };
    let mut entries: Vec<FileEntry> = folders.iter().map(|name| entry(name, EntryKind::Directory)).collect();
    entries.push(entry("README.md", EntryKind::File));
    let outcome = Ok(Listed { entries, next: None, total: None });
    app.apply(crate::tui::model::Message { workspace: 0, update: Update::Listed { folder, first: true, outcome } });
}

fn texts(found: &[Candidate]) -> Vec<&str> {
    found.iter().map(|candidate| candidate.text.as_str()).collect()
}

/// Questions 03, 3: completion offers the registered roots whose path
/// starts with what is typed, `~` standing for this machine's home, then
/// the folders inside a root; Tab takes the one candidate, or what all
/// share.
#[test]
fn the_path_field_completes_roots_then_folders_inside_a_root() {
    let mut app = app();
    let alpha = &app.workspaces()[0];
    let host = Host::of(alpha, Some(HOME));
    let found = host.candidates(alpha, "~/src/").unwrap();
    assert_eq!(texts(&found), ["~/src/atlas", "~/src/atlas-docs"]);
    assert_eq!(host.completed("~/src/", &found), Some("~/src/atlas".into()), "what both share");
    let found = host.candidates(alpha, "~/src/atlas-").unwrap();
    assert_eq!(host.completed("~/src/atlas-", &found), Some("~/src/atlas-docs/".into()), "one, and a separator");
    assert_eq!(texts(&host.candidates(alpha, "/srv").unwrap()), ["/srv/data"], "outside the home, as it is");
    assert_eq!(texts(&host.candidates(alpha, "/home/u/n").unwrap()), ["/home/u/notes"], "typed in full");
    assert_eq!(host.candidates(alpha, "~/elsewhere"), Ok(Vec::new()));

    let inside =
        Completion::Inside { root: id("r1"), segments: Vec::new(), prefix: "d".into(), base: "~/src/atlas/".into() };
    assert_eq!(host.complete("~/src/atlas/d"), inside);
    assert_eq!(
        host.complete("~/src/atlas/docs/x"),
        Completion::Inside {
            root: id("r1"),
            segments: vec!["docs".into()],
            prefix: "x".into(),
            base: "~/src/atlas/docs/".into()
        }
    );
    assert_eq!(host.candidates(alpha, "~/src/atlas/d"), Err("Listing…".into()));
    listed(&mut app, "r1", &[], &["docs", "dist", "src"]);
    let alpha = &app.workspaces()[0];
    let found = host.candidates(alpha, "~/src/atlas/d").unwrap();
    assert_eq!(texts(&found), ["~/src/atlas/dist", "~/src/atlas/docs"]);
    assert_eq!(found.iter().map(|found| found.shown.as_str()).collect::<Vec<_>>(), ["dist/", "docs/"]);
    let found = host.candidates(alpha, "~/src/atlas/do").unwrap();
    assert_eq!(host.completed("~/src/atlas/do", &found), Some("~/src/atlas/docs/".into()));

    // Another host's home is not known here: `~` waits for the daemon.
    let beta = &app.workspaces()[1];
    let host = Host::of(beta, Some(HOME));
    assert_eq!(host.complete("~/src"), Completion::NoHome);
    assert!(host.candidates(beta, "~/src").unwrap_err().contains("only on this machine"));
    assert_eq!(texts(&host.candidates(beta, "/home/b/").unwrap()), ["/home/b/src/beacon"]);
}

/// A Windows host's paths match ignoring case, with either separator.
#[test]
fn a_windows_hosts_paths_complete_ignoring_case_and_either_separator() {
    let mut space = Workspace::new("win", id("w3"), false);
    let mut row = root("r1", r"C:\Users\u\src\atlas", None);
    row.value.insert("platform".into(), json!("windows"));
    connected(&mut space, vec![row], "windows");
    let host = Host::of(&space, None);
    let found = host.candidates(&space, "c:/users/u/src/a").unwrap();
    assert_eq!(texts(&found), [r"C:\Users\u\src\atlas"]);
    assert_eq!(host.completed("c:/users/u/src/a", &found), Some(r"C:\Users\u\src\atlas/".into()));
    assert!(matches!(host.complete(r"c:\users\u\src\atlas\x"), Completion::Inside { prefix, .. } if prefix == "x"));
}

/// A folder is `~`, `~/…` or an absolute path of either platform; the
/// daemon expands `~`.
#[test]
fn a_folder_is_absolute_or_starts_at_the_home() {
    for good in ["~", "~/src/x", r"~\src", "/srv/data", r"C:\src", "C:/src", r"\\server\share"] {
        assert_eq!(folder_path(&format!(" {good} "), "alpha"), Ok(good.to_string()), "{good}");
    }
    assert!(folder_path("", "alpha").unwrap_err().contains("~/src/project"));
    assert!(folder_path("src/x", "alpha").unwrap_err().contains("relative"));
    assert!(folder_path("~bob/src", "alpha").unwrap_err().contains("only ~ alone"));
}

/// Empty state 2 and New project…: a connected workspace with no projects
/// offers New project…; the dialog asks for a name and a folder, checks
/// them, and the worker's `root.add` then `project.put` follow. A failure
/// keeps the values and says why; success closes the dialog and
/// activates the project.
#[test]
fn new_project_from_the_empty_state_asks_a_name_and_a_folder() {
    let mut app = app();
    let shown = screen(&mut app);
    let at = find(&shown, "+ New project…");
    assert!(no_call(&click(&mut app, at)));
    let opened = dialog(&app);
    assert_eq!((opened.workspace.as_str(), &opened.kind, opened.focus), ("beta", &Kind::New, Field::Name));
    assert_eq!(opened.fields(), [Field::Name, Field::Folder]);
    assert!(no_call(&press(&mut app, KeyCode::Enter)));
    assert_eq!(dialog(&app).reason.as_deref(), Some("a project name is 1 to 256 bytes"));
    type_text(&mut app, "beacon");
    press(&mut app, KeyCode::Tab);
    let shown = screen(&mut app);
    assert!(shown.contains("a folder on beta's host; ~ is its home"), "{shown}");
    type_text(&mut app, "src");
    assert!(no_call(&press(&mut app, KeyCode::Enter)));
    assert!(dialog(&app).reason.unwrap().contains("relative"));
    for _ in 0..3 {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "~/src/beacon");
    let asked = call(&press(&mut app, KeyCode::Enter), 1);
    assert_eq!(asked.work, Work::New { name: "beacon".into(), path: "~/src/beacon".into() });
    assert_eq!(dialog(&app).running, Some(asked.request));
    assert!(screen(&mut app).contains("Creating beacon…"));
    assert!(no_call(&press(&mut app, KeyCode::Enter)), "one change at a time");

    app.project_done(1, asked.request, &asked.work, Err("~/src/beacon was not registered: No such directory".into()));
    let kept = dialog(&app);
    assert_eq!((kept.name.as_str(), kept.folder.as_str(), kept.running), ("beacon", "~/src/beacon", None));
    assert!(screen(&mut app).contains("Not created: ~/src/beacon was not registered: No such directory"));

    let asked = call(&press(&mut app, KeyCode::Enter), 1);
    let done = Done { project: id("p7"), folder: Some("/home/b/src/beacon".into()) };
    app.project_done(1, asked.request, &asked.work, Ok(done));
    assert!(app.overlay().is_none(), "the dialog closes");
    assert_eq!(app.notice(), Some("Created project beacon in beta with /home/b/src/beacon"));
    assert_eq!(app.nav().active, Some(("beta".into(), id("p7"))));
    assert_eq!(app.nav().selected, Some(Key::Project("beta".into(), id("p7"))));
}

/// New project… from the palette goes to the selected workspace; with
/// none, the active project's; a disconnected one refuses.
#[test]
fn new_project_needs_a_connected_workspace() {
    let mut app = app();
    let none = Target::none();
    assert_eq!(app.check(Cmd::NewProject, &none), Err("select a workspace first".into()));
    app.activate_project("alpha", &id("p2"));
    assert_eq!(app.check(Cmd::NewProject, &none), Ok(()));
    app.invoke(Cmd::NewProject, none);
    assert_eq!(dialog(&app).workspace, "alpha");
    let shown = screen(&mut app);
    assert!(shown.contains("In workspace alpha, for every client"), "{shown}");
    app.apply(crate::tui::model::Message {
        workspace: 1,
        update: Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }),
    });
    let beta = Target { item: Item::Workspace("beta".into()), tab: None, group: None };
    assert_eq!(app.check(Cmd::NewProject, &beta), Err("beta is not connected".into()));
}

/// Add folder…: from the project's menu, the palette or `+ Add folder…`
/// at the end of Files; the reconcile lists the folder the path is in, and
/// Enter appends the folder to the project at the revision seen.
#[test]
fn add_folder_lists_where_the_path_is_and_appends_the_folder() {
    let mut app = app();
    assert!(context(&on_project("p2")).contains(&Cmd::AddFolder));
    app.activate_project("alpha", &id("p2"));
    let shown = screen(&mut app);
    assert!(shown.contains("   + Add folder…"), "{shown}");
    click(&mut app, find(&shown, "+ Add folder…"));
    let opened = dialog(&app);
    assert_eq!((&opened.kind, opened.focus), (&Kind::AddFolder(id("p2")), Field::Folder));
    assert_eq!(opened.fields(), [Field::Folder]);
    type_text(&mut app, "~/src/a");
    let shown = screen(&mut app);
    assert!(shown.contains("~/src/atlas-docs") && shown.contains("Project notes in workspace alpha"), "{shown}");
    press(&mut app, KeyCode::Tab);
    assert_eq!(dialog(&app).folder, "~/src/atlas");
    type_text(&mut app, "/");
    let effects = app.reconcile();
    let asked = effects.iter().any(|effect| {
        matches!(effect, Effect::Link(0, Command::Files(FileCommand::List { folder, .. }))
            if folder.root_id == id("r1") && folder.segments.is_empty())
    });
    assert!(asked, "the root's folder is listed: {effects:?}");
    listed(&mut app, "r1", &[], &["docs", "src"]);
    type_text(&mut app, "s");
    press(&mut app, KeyCode::Tab);
    assert_eq!(dialog(&app).folder, "~/src/atlas/src/");
    let asked = call(&press(&mut app, KeyCode::Enter), 0);
    let Work::AddFolder { project, name, revision, value, path } = &asked.work else { panic!("{asked:?}") };
    assert_eq!((project, name.as_str(), revision, path.as_str()), (&id("p2"), "notes", &id("r1"), "~/src/atlas/src/"));
    assert_eq!(value["items"], json!([{"kind": "root", "rootId": "r3"}]), "the worker appends the new root");
    app.project_done(0, asked.request, &asked.work, Ok(Done { project: id("p2"), folder: Some("/x".into()) }));
    assert_eq!(app.notice(), Some("Added /x to notes"));
}

/// Rename project…: the name prefilled; the same name changes nothing; a
/// new one is `project.put` with the revision seen and the rest kept.
#[test]
fn rename_puts_the_project_with_its_new_name_at_the_revision_seen() {
    let mut app = app();
    assert_eq!(app.invoke(Cmd::RenameProject, on_project("p2")), Vec::<Effect>::new());
    assert_eq!(dialog(&app).name, "notes");
    assert_eq!(dialog(&app).fields(), [Field::Name]);
    assert!(no_call(&press(&mut app, KeyCode::Enter)));
    assert!(app.overlay().is_none(), "the same name closes it");
    app.invoke(Cmd::RenameProject, on_project("p2"));
    type_text(&mut app, "-2026");
    let asked = call(&press(&mut app, KeyCode::Enter), 0);
    let Work::Rename { project, from, revision, value } = &asked.work else { panic!("{asked:?}") };
    assert_eq!((project, from.as_str(), revision), (&id("p2"), "notes", &id("r1")));
    assert_eq!(
        (value["name"].as_str(), &value["items"]),
        (Some("notes-2026"), &json!([{"kind": "root", "rootId": "r3"}]))
    );
    app.project_done(0, asked.request, &asked.work, Ok(Done { project: id("p2"), folder: None }));
    assert_eq!(app.notice(), Some("Renamed project notes to notes-2026 for every client of alpha"));
}

/// Spec Management 5: Remove project… says it changes every client and
/// deletes no files; with agents or shells it lists them and offers Keep
/// running, the default, and End them with their IDs.
#[test]
fn remove_project_lists_its_sessions_and_keeps_them_running_by_default() {
    let mut app = app();
    let menu = context(&on_project("p1"));
    assert!(menu.contains(&Cmd::RemoveProject) && menu.contains(&Cmd::ActivateProject), "{menu:?}");
    app.invoke(Cmd::RemoveProject, on_project("p1"));
    let shown = screen(&mut app);
    assert!(shown.contains("Remove project atlas?"), "{shown}");
    assert!(shown.contains("leaves every client of alpha. No file is deleted"), "{shown}");
    assert!(shown.contains("build shell (running), old shell (exited)"), "{shown}");
    assert!(shown.contains("Keep running") && shown.contains("End them"), "{shown}");
    let asked = call(&press(&mut app, KeyCode::Enter), 0);
    assert_eq!(
        asked.work,
        Work::Remove { project: id("p1"), name: "atlas".into(), revision: id("r1"), sessions: Sessions::Keep }
    );
    app.project_done(0, asked.request, &asked.work, Ok(Done { project: id("p1"), folder: None }));
    assert!(app.notice().unwrap().contains("run on under No project"), "{:?}", app.notice());

    app.invoke(Cmd::RemoveProject, on_project("p1"));
    let asked = call(&press(&mut app, KeyCode::Char('e')), 0);
    let Work::Remove { sessions: Sessions::End(ids), .. } = &asked.work else { panic!("{asked:?}") };
    assert_eq!(ids, &[id("s1"), id("s2")]);
    assert!(app.notice().unwrap().contains("Ending atlas's agents and shells"));
    app.project_done(0, asked.request, &asked.work, Err("The project's sessions changed".into()));
    assert_eq!(app.notice(), Some("Remove project…: The project's sessions changed"));

    // With none, Remove; the daemon refuses if one started since.
    app.invoke(Cmd::RemoveProject, on_project("p3"));
    assert!(!screen(&mut app).contains("Keep running"));
    let asked = call(&press(&mut app, KeyCode::Char('r')), 0);
    assert!(matches!(asked.work, Work::Remove { sessions: Sessions::None, .. }));
    assert!(no_call(&{
        app.invoke(Cmd::RemoveProject, on_project("p3"));
        press(&mut app, KeyCode::Esc)
    }));
}

/// Spec Management 6: Remove from project on a project folder row puts
/// the project without it, leaving the root registered; a project's last
/// folder is refused with the reason, before anything is sent.
#[test]
fn remove_from_project_drops_a_folder_and_refuses_the_last_one() {
    let mut app = app();
    assert!(context(&on_root("p1", "r2")).contains(&Cmd::RemoveFromProject));
    let asked = call(&app.invoke(Cmd::RemoveFromProject, on_root("p1", "r2")), 0);
    let Work::RemoveFolder { project, folder, value, .. } = &asked.work else { panic!("{asked:?}") };
    assert_eq!((project, folder.as_str()), (&id("p1"), "/home/u/src/atlas-docs"));
    assert_eq!(value["items"], json!([{"kind": "root", "rootId": "r1"}]));
    app.project_done(0, asked.request, &asked.work, Ok(Done { project: id("p1"), folder: None }));
    assert!(app.notice().unwrap().contains("no file was deleted, and the folder stays registered"));

    // Notes has one folder: refused from its project row and its folder.
    for target in [on_project("p2"), on_root("p2", "r3")] {
        let why = app.check(Cmd::RemoveFromProject, &target).unwrap_err();
        assert!(why.contains("/home/u/notes is notes's last folder") && why.contains("Remove project…"), "{why}");
        assert!(no_call(&app.invoke(Cmd::RemoveFromProject, target)));
        assert!(app.notice().unwrap().contains("last folder"), "{:?}", app.notice());
    }
    assert!(app.check(Cmd::RemoveFromProject, &on_project("p1")).unwrap_err().contains("select one"));
}

/// Empty state 3: a project with no folders or sessions offers Add
/// folder…, New agent here and New shell here; Enter runs the selected
/// one in the project.
#[test]
fn an_empty_project_offers_a_folder_an_agent_and_a_shell() {
    let mut app = app();
    app.activate_project("alpha", &id("p3"));
    let shown = screen(&mut app);
    let offers = ["No folders, agents or shells", "+ Add folder…", "+ New agent here", "+ New shell here"];
    let rows: Vec<u16> = offers.iter().map(|offer| find(&shown, offer).1).collect();
    assert!(rows.windows(2).all(|pair| pair[1] == pair[0] + 1), "in that order, under the note: {rows:?}\n{shown}");
    app.focus_group("projects");
    app.select_row(Key::Action("alpha".into(), Some(id("p3")), Cmd::AddFolder));
    press(&mut app, KeyCode::Enter);
    assert_eq!(dialog(&app).kind, Kind::AddFolder(id("p3")));
    press(&mut app, KeyCode::Esc);
    app.select_row(Key::Action("alpha".into(), Some(id("p3")), Cmd::NewShellHere));
    press(&mut app, KeyCode::Enter);
    assert!(app.notice().unwrap().contains("New shell here"), "{:?}", app.notice());
}

/// Questions 03, 5 (draft): a project with folders and no sessions offers
/// New agent here and New shell here where its groups would be; Enter on
/// New shell here starts a shell in its first folder. A project with a
/// session offers neither.
#[test]
fn a_project_without_sessions_offers_an_agent_and_a_shell_in_its_first_folder() {
    let mut app = app();
    let shell = profile("ps", "bash", false);
    let change = scryne_protocol::events::RowChange {
        action: scryne_protocol::events::Action::Put,
        kind: shell.kind.clone(),
        id: shell.id.clone(),
        row: Some(shell),
    };
    app.apply(crate::tui::model::Message { workspace: 0, update: Update::Changes(vec![change]) });
    app.activate_project("alpha", &id("p2"));
    let shown = screen(&mut app);
    let rows: Vec<u16> =
        ["◇ notes", "+ New agent here", "+ New shell here", "FILES"].iter().map(|text| find(&shown, text).1).collect();
    assert!(rows.windows(2).all(|pair| pair[1] == pair[0] + 1), "under the project, before Files: {rows:?}\n{shown}");
    app.focus_group("projects");
    app.select_row(Key::Action("alpha".into(), Some(id("p2")), Cmd::NewShellHere));
    let effects = press(&mut app, KeyCode::Enter);
    let create = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Link(0, Command::Create(create)) => Some(create.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a shell starts: {effects:?}"));
    assert_eq!((&create.profile, create.project.as_ref()), (&id("ps"), Some(&id("p2"))));
    assert_eq!((&create.cwd.root_id, create.cwd.segments.is_empty()), (&id("r3"), true), "its first folder");

    app.activate_project("alpha", &id("p1"));
    let shown = screen(&mut app);
    assert!(!shown.contains("+ New agent here") && !shown.contains("+ New shell here"), "atlas has sessions:\n{shown}");
}
