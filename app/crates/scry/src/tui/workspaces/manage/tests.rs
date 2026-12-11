//! A workspace's own commands in the model: which a band offers, Remove
//! and showing a removed workspace again by its route, Rename through the
//! model and the client state, Forget and revoke… connected and not, and
//! what each waits for.

use std::collections::BTreeMap;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_protocol::types::Version;

use super::*;
use crate::profiles::Engine;
use crate::tui::app::{plain, text};
use crate::tui::commands::{Item, Kind, Target, context};
use crate::tui::glyphs::GlyphSet;
use crate::tui::layout::{Layouts, Role as Placed};
use crate::tui::model::fixtures::*;
use crate::tui::model::{DaemonInfo, Link, Message, Update};
use crate::tui::panels::{ProjectRef, Resource};
use crate::tui::persist;

const BETA: &str = "wss://beta.example:7443/rpc";

/// Alpha, connected on this machine with a project and a running shell;
/// beta over WSS, never connected.
fn workspaces() -> Vec<Workspace> {
    let now = Instant::now();
    let mut alpha = Workspace::new("alpha", id("w1"), true).with_address(Route::Local);
    alpha.apply(
        Update::Snapshot(vec![
            project("p1", "atlas", &["r1"]),
            root("r1", "/s/atlas", None),
            session("s2", Some("p1"), "running", "build shell"),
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
    let beta = Workspace::new("beta", id("w2"), false).with_address(Route::Wss { url: BETA.into() });
    vec![alpha, beta]
}

fn app() -> App {
    let mut app = App::new(workspaces(), GlyphSet::Unicode, BTreeMap::new(), false, false);
    screen(&mut app);
    app
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer()).join("\n")
}

fn on(workspace: &str) -> Target {
    Target { item: Item::Workspace(workspace.into()), tab: None, group: None }
}

fn press(app: &mut App, c: char) -> Vec<Effect> {
    app.key(plain(KeyCode::Char(c)))
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

fn shell() -> Resource {
    Resource::Session { workspace: "alpha".into(), session: "s2".into() }
}

/// The shell's view, open in this client.
fn open_shell(app: &mut App) {
    let home = Some(ProjectRef { workspace: "alpha".into(), project: "p1".into() });
    app.open_resource(shell(), Placed::Terminal, home, None);
    assert!(app.panels().find(&shell()).is_some());
}

fn asked(app: &App) -> Ask {
    match app.overlay() {
        Some(Overlay::Ask(ask)) => (**ask).clone(),
        other => panic!("no question: {other:?}"),
    }
}

/// Whether the navigator shows the workspace `name`.
fn band(app: &App, name: &str) -> bool {
    app.workspaces().iter().any(|workspace| workspace.name == name && !workspace.hidden)
}

#[test]
fn routes_match_by_where_they_reach() {
    let ssh = |destination: &str, scry: &str| Route::Ssh { destination: destination.into(), scry: scry.into() };
    let container = |engine, container: &str| Route::Container {
        engine,
        container: container.into(),
        user: None,
        scry: "scry".into(),
        published: None,
    };
    let wss = |url: &str| Route::Wss { url: url.into() };
    assert!(same_route(&Route::Local, &Route::Local));
    assert!(same_route(&ssh("dev@box", "scry"), &ssh(" dev@box ", "/opt/scry")), "the remote scry is no matter");
    assert!(!same_route(&ssh("dev@box", "scry"), &ssh("box", "scry")));
    assert!(same_route(&container(Engine::Podman, "dev"), &container(Engine::Podman, "dev")));
    assert!(!same_route(&container(Engine::Podman, "dev"), &container(Engine::Docker, "dev")));
    assert!(!same_route(&container(Engine::Podman, "dev"), &container(Engine::Podman, "ci")));
    assert!(same_route(&wss(BETA), &wss("WSS://Beta.Example:7443/rpc/")));
    assert!(!same_route(&wss(BETA), &wss("wss://beta.example:7444/rpc")));
    assert!(!same_route(&Route::Local, &ssh("localhost", "scry")), "another route is another daemon");
}

/// Spec Management: the band's context menu lists Add workspace…, Rename,
/// Remove, Forget and revoke…, Reconnect and Edit workspace settings…,
/// which protocol 0.3 makes available (021 Settings file 6), and New
/// project… in the workspace, in spec 019's groups.
#[test]
fn a_band_offers_the_workspace_commands_and_edit_workspace_settings() {
    let app = app();
    assert_eq!(
        context(Kind::Workspace, &on("alpha").item),
        [
            vec![Cmd::AddWorkspace, Cmd::NewProject],
            vec![Cmd::Reconnect, Cmd::RenameWorkspace, Cmd::WorkspaceSettings],
            vec![Cmd::RemoveWorkspace, Cmd::ForgetWorkspace]
        ]
    );
    for cmd in [Cmd::RenameWorkspace, Cmd::RemoveWorkspace, Cmd::ForgetWorkspace] {
        assert_eq!(app.check(cmd, &on("beta")), Ok(()), "{cmd:?} works disconnected too");
        assert!(app.check(cmd, &Target::none()).is_err(), "{cmd:?} needs a workspace");
    }
    assert_eq!(app.check(Cmd::WorkspaceSettings, &on("alpha")), Ok(()));
    assert_eq!(app.check(Cmd::WorkspaceSettings, &on("beta")), Ok(()), "read once connected");
    assert!(app.check(Cmd::WorkspaceSettings, &Target::none()).is_err(), "it needs a workspace");
}

/// Spec Management 2 and acceptance 2: Remove says what stays, then hides
/// the workspace: its band and views go, its worker stops, nothing ends
/// its sessions, and the client state lists it hidden. Add workspace… for
/// the same route shows it again, with no login.
#[test]
fn remove_hides_a_workspace_whose_sessions_run_on_and_its_route_shows_it_again() {
    let mut app = app();
    open_shell(&mut app);
    assert_eq!(app.invoke(Cmd::RemoveWorkspace, on("alpha")), Vec::<Effect>::new());
    let shown = screen(&mut app);
    assert!(shown.contains("Remove workspace alpha?"), "{shown}");
    let ask = asked(&app);
    let said = ask.lines.join(" ");
    assert!(said.contains("untouched and keep running") && said.contains("profile and token stay"), "{said}");
    assert!(said.contains("shows it again without a login"), "{said}");
    assert_eq!(press(&mut app, 'r'), [Effect::HideWorkspace(0), Effect::Persist]);
    assert!(!band(&app, "alpha") && band(&app, "beta"));
    assert_eq!(app.workspaces()[0].name, "alpha", "it keeps its place and name");
    assert!(app.panels().find(&shell()).is_none(), "its views close");
    let effects = app.reconcile();
    assert!(!effects.iter().any(|effect| matches!(effect, Effect::Link(_, Command::Mutate { .. }))), "{effects:?}");
    let shown = screen(&mut app);
    assert!(!shown.contains("▣ alpha") && shown.contains(" beta "), "{shown}");
    assert_eq!(app.state().hidden_workspaces, ["alpha"]);
    // Its stopped worker's last words are dropped.
    app.apply(Message { workspace: 0, generation: 0, update: Update::Link(Link::Connected) });
    assert_eq!(app.workspaces()[0].link, Link::Connecting);
    assert!(app.check(Cmd::RenameWorkspace, &on("alpha")).is_err(), "a removed workspace takes no command");

    app.invoke(Cmd::AddWorkspace, Target::none());
    let effects = app.key(plain(KeyCode::Enter));
    assert_eq!(effects, [Effect::ShowWorkspace(0), Effect::Persist], "no login");
    assert!(app.overlay().is_none() && band(&app, "alpha"));
    assert!(app.notice().is_some_and(|notice| notice.contains("no login")), "{:?}", app.notice());
    assert_eq!(app.state().hidden_workspaces, Vec::<String>::new());
    assert_eq!(app.workspaces()[0].link, Link::Connecting, "it connects as at a start");
}

/// Connect to this machine shows a removed local workspace again; a WSS
/// URL, typed as its own, shows beta; another URL logs in.
#[test]
fn connect_to_this_machine_and_a_wss_url_show_their_removed_workspaces() {
    let mut app = app();
    for name in ["alpha", "beta"] {
        app.invoke(Cmd::RemoveWorkspace, on(name));
        press(&mut app, 'r');
    }
    assert!(screen(&mut app).contains("No workspaces."), "with none shown, the empty state");
    assert!(app.wants_local_daemon());
    assert_eq!(app.invoke(Cmd::ConnectThisMachine, Target::none()), [Effect::ShowWorkspace(0)]);

    app.invoke(Cmd::AddWorkspace, Target::none());
    app.key(plain(KeyCode::Left));
    app.key(plain(KeyCode::Tab));
    type_text(&mut app, "wss://beta.example:7444/rpc");
    let effects = app.key(plain(KeyCode::Enter));
    assert!(!effects.contains(&Effect::ShowWorkspace(1)), "another port is another daemon");
    for _ in 0..8 {
        app.key(plain(KeyCode::Backspace));
    }
    type_text(&mut app, "7443/rpc");
    let Some(Overlay::Workspace(dialog)) = app.overlay() else { panic!("the dialog stays") };
    assert_eq!(dialog.url, "wss://beta.example:7443/rpc");
    assert_eq!(app.key(plain(KeyCode::Enter)), [Effect::ShowWorkspace(1), Effect::Persist]);
    assert!(band(&app, "beta"));
}

/// A workspace removed in an earlier run starts hidden, with no worker.
#[test]
fn removed_workspaces_stay_removed_after_a_restart() {
    let mut app = app();
    let state = persist::State { hidden_workspaces: vec!["beta".into()], ..persist::State::default() };
    app.configure(Layouts::built_in(), Some(state));
    assert!(band(&app, "alpha") && !band(&app, "beta"));
    assert!(!screen(&mut app).contains("beta"));
    assert!(!app.wants_local_daemon());
}

/// Rename asks for the name, refuses one taken or invalid, and once the
/// event loop has renamed the profile and token, the model and the client
/// state carry the new name everywhere the old one was.
#[test]
fn rename_carries_the_name_through_the_model_and_the_client_state() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    app.select_row(Key::Project("alpha".into(), id("p1")));
    open_shell(&mut app);
    app.nav_mut().collapsed_workspaces.insert("alpha".into());
    assert_eq!(app.invoke(Cmd::RenameWorkspace, on("alpha")), Vec::<Effect>::new());
    assert!(screen(&mut app).contains("Rename workspace"));
    let erase = |app: &mut App| {
        for _ in 0..8 {
            app.key(plain(KeyCode::Backspace));
        }
    };
    erase(&mut app);
    for (name, why) in [("beta", "is here already"), ("my box", "is not a name")] {
        type_text(&mut app, name);
        assert_eq!(app.key(plain(KeyCode::Enter)), Vec::<Effect>::new());
        let Some(Overlay::RenameWorkspace(renaming)) = app.overlay() else { panic!("the prompt stays") };
        assert!(renaming.reason.as_deref().is_some_and(|reason| reason.contains(why)), "{renaming:?}");
        erase(&mut app);
    }
    type_text(&mut app, "home");
    let effects = app.key(plain(KeyCode::Enter));
    assert_eq!(effects, [Effect::RenameWorkspace { index: 0, from: "alpha".into(), to: "home".into() }]);
    assert!(app.overlay().is_none());

    app.workspace_renamed("alpha", "home");
    assert!(band(&app, "home") && !band(&app, "alpha"));
    let renamed = Resource::Session { workspace: "home".into(), session: "s2".into() };
    assert!(app.panels().find(&renamed).is_some(), "its view stays open");
    assert_eq!(app.nav().active, Some(("home".into(), id("p1"))));
    let state = persist::to_text(&app.state()).unwrap();
    assert!(!state.contains("alpha") && state.contains("home"), "{state}");
    assert!(app.state().navigator.collapsed_workspaces.contains(&"home".to_string()));
    assert!(app.notice().is_some_and(|notice| notice.contains("Renamed workspace alpha to home")));
}

/// Forget and revoke…, connected: it names the token, the worker revokes
/// it, and only once the daemon said so is the workspace deleted here; a
/// refusal deletes nothing. Not connected: it says the token stays valid
/// until revoked on the daemon's host, and deletes here at once.
#[test]
fn forget_and_revoke_revokes_when_connected_and_deletes_here_when_not() {
    let mut app = app();
    app.invoke(Cmd::ForgetWorkspace, on("alpha"));
    let said = asked(&app).lines.join(" ");
    assert!(said.contains("Revokes this connection's token (k1)"), "{said}");
    let mut effects = press(&mut app, 'f');
    effects.retain(|effect| *effect != Effect::Persist);
    assert_eq!(effects, [Effect::Link(0, Command::Revoke(id("k1")))]);
    assert!(band(&app, "alpha"), "nothing is deleted before the daemon answers");
    app.apply(Message { workspace: 0, generation: 0, update: Update::Revoked(Err("denied".into())) });
    assert!(band(&app, "alpha") && app.notice().is_some_and(|notice| notice.contains("not revoked (denied)")));
    assert!(!app.reconcile().iter().any(|effect| matches!(effect, Effect::ForgetWorkspace { .. })));

    app.invoke(Cmd::ForgetWorkspace, on("alpha"));
    press(&mut app, 'f');
    app.apply(Message { workspace: 0, generation: 0, update: Update::Revoked(Ok(())) });
    let effects = app.reconcile();
    assert!(effects.contains(&Effect::ForgetWorkspace { index: 0, name: "alpha".into() }), "{effects:?}");
    assert!(effects.contains(&Effect::Persist), "{effects:?}");
    assert!(!band(&app, "alpha") && app.workspaces()[0].name.is_empty(), "it keeps its place, nameless");
    assert_eq!(app.state().hidden_workspaces, Vec::<String>::new(), "nothing is left to show again");

    app.invoke(Cmd::ForgetWorkspace, on("beta"));
    let said = asked(&app).lines.join(" ");
    assert!(said.contains("is not connected") && said.contains("stays valid until it is revoked"), "{said}");
    assert!(said.contains("`scryned token list`"), "with no connection, no token ID is known: {said}");
    assert_eq!(press(&mut app, 'f'), [Effect::ForgetWorkspace { index: 1, name: "beta".into() }, Effect::Persist]);
    assert!(screen(&mut app).contains("No workspaces."));
}

/// Rename waits while the workspace has documents open, which are kept
/// under its name; Remove and Forget and revoke… while it has drafts.
#[test]
fn rename_waits_for_open_documents_and_remove_and_forget_for_drafts() {
    use crate::tui::docview::tests::{app, opened};
    let mut app = app();
    opened(&mut app, "/s/atlas/README.md", "# Atlas\n");
    let why = app.check(Cmd::RenameWorkspace, &on("alpha")).unwrap_err();
    assert!(why.contains("close alpha's 1 open document first"), "{why}");
    assert_eq!(app.check(Cmd::RemoveWorkspace, &on("alpha")), Ok(()), "no draft");
    let key = ("alpha".to_string(), "/s/atlas/README.md".to_string());
    app.documents_mut().get_mut(&key).unwrap().state = crate::tui::document::State::Editing;
    for cmd in [Cmd::RemoveWorkspace, Cmd::ForgetWorkspace] {
        let why = app.check(cmd, &on("alpha")).unwrap_err();
        assert!(why.contains("save or discard alpha's drafts first: README.md"), "{why}");
    }
}
