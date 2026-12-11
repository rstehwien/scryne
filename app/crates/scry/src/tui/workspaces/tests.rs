//! Add workspace… and Connect to this machine in the model: the empty
//! state's offers, the dialog's fields and checks, and a login's outcome.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::tui::app::{Overlay, plain, text};
use crate::tui::commands::Item;
use crate::tui::commands::{Cmd, Target};
use crate::tui::glyphs::GlyphSet;
use crate::tui::model::{Link, Message, RouteKind, Update};

fn empty() -> App {
    let mut app = App::new(Vec::new(), GlyphSet::Unicode, BTreeMap::new(), false, false);
    screen(&mut app);
    app
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer()).join("\n")
}

fn dialog(app: &App) -> Dialog {
    match app.overlay() {
        Some(Overlay::Workspace(dialog)) => (**dialog).clone(),
        other => panic!("no Add workspace dialog: {other:?}"),
    }
}

fn press(app: &mut App, code: KeyCode) -> Vec<Effect> {
    app.key(plain(code))
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

/// The login the effects ask for; writing the client state may come too.
fn login(effects: &[Effect]) -> Login {
    let mut logins = effects.iter().filter(|effect| **effect != Effect::Persist);
    match (logins.next(), logins.next()) {
        (Some(Effect::AddWorkspace(login)), None) => (**login).clone(),
        _ => panic!("no login: {effects:?}"),
    }
}

/// The effects ask for no login.
fn no_login(effects: &[Effect]) -> bool {
    !effects.iter().any(|effect| matches!(effect, Effect::AddWorkspace(_)))
}

/// Where `needle` is on the screen.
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

/// Empty state 1: with no profiles, what a workspace is and Add
/// workspace…; Connect to this machine only once a daemon here answers.
#[test]
fn the_empty_state_explains_a_workspace_and_offers_to_add_one() {
    let mut app = empty();
    let shown = screen(&mut app);
    assert!(shown.contains("No workspaces."), "{shown}");
    assert!(shown.contains("A workspace is a scryned daemon") && shown.contains("remote host."), "{shown}");
    assert!(shown.contains("+ Add workspace…"), "{shown}");
    assert!(!shown.contains("Connect to this machine"), "no daemon answers:\n{shown}");
    assert!(app.wants_local_daemon());
    app.set_local_daemon(true);
    let shown = screen(&mut app);
    assert!(shown.contains("+ Connect to this machine"), "{shown}");
    app.set_local_daemon(false);
    assert!(!screen(&mut app).contains("Connect to this machine"));
}

/// Clicking the offer opens the dialog on this machine, named `local`;
/// Enter logs in, asking nothing: the local route, a minted token, the
/// administration channel quiet.
#[test]
fn add_workspace_for_this_machine_asks_nothing() {
    let mut app = empty();
    let shown = screen(&mut app);
    assert!(no_login(&click(&mut app, find(&shown, "Add workspace…"))));
    let opened = dialog(&app);
    assert_eq!((opened.way, opened.name.as_str(), opened.focus), (Way::ThisMachine, "local", Field::Route));
    assert_eq!(opened.fields(), [Field::Route, Field::Name]);
    let shown = screen(&mut app);
    assert!(shown.contains("This machine") && shown.contains("asks nothing"), "{shown}");
    let asked = login(&press(&mut app, KeyCode::Enter));
    assert_eq!(asked.name, "local");
    assert_eq!(asked.attempt.route, Route::Local);
    assert_eq!(asked.attempt.secret, Secret::Mint);
    assert!(asked.attempt.quiet && asked.ca.is_none());
    assert_eq!(dialog(&app).running, Some(asked.request));
    assert!(screen(&mut app).contains("Logging in to local…"));
    assert!(no_login(&press(&mut app, KeyCode::Enter)), "one login at a time");

    let workspace = Workspace::new("local", Id::new("w1").unwrap(), true).with_route(RouteKind::Local);
    app.workspace_added(asked.request, workspace);
    assert!(app.overlay().is_none(), "the dialog closes");
    assert_eq!(app.workspaces().len(), 1);
    assert_eq!(app.nav().selected, Some(Key::Workspace("local".into())));
    assert_eq!(app.notice(), Some("Added workspace local"));
    assert!(!app.wants_local_daemon());
    let shown = screen(&mut app);
    assert!(shown.contains("local") && !shown.contains("No workspaces."), "{shown}");
}

/// WSS takes the URL, workspace ID, a pin and the secret, masked; a failed
/// login returns to the dialog with its message, every value kept.
#[test]
fn a_failed_wss_login_says_why_and_keeps_the_values() {
    let mut app = empty();
    app.run(Cmd::AddWorkspace, Target::none());
    press(&mut app, KeyCode::Left);
    assert_eq!(dialog(&app).way, Way::Wss, "← turns from the first route to the last");
    assert_eq!(
        dialog(&app).fields(),
        [Field::Route, Field::Url, Field::Workspace, Field::Trust, Field::Secret, Field::Name]
    );
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "wss://beta.lan:7443/rpc");
    assert_eq!(dialog(&app).name, "beta.lan", "the name follows the URL's host");
    press(&mut app, KeyCode::Down);
    type_text(&mut app, "w2");
    press(&mut app, KeyCode::Tab);
    let pin = "ab".repeat(32);
    app.paste(&format!("sha256:{pin}"));
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "s3cret");
    let shown = screen(&mut app);
    assert!(!shown.contains("s3cret") && shown.contains("••••••"), "the secret is masked:\n{shown}");
    let asked = login(&press(&mut app, KeyCode::Enter));
    assert_eq!(asked.name, "beta.lan");
    assert_eq!(asked.attempt.route, Route::Wss { url: "wss://beta.lan:7443/rpc".into() });
    assert_eq!(asked.attempt.workspace, Some(Id::new("w2").unwrap()));
    assert!(matches!(asked.attempt.trust, Some(Trust::Pin { .. })));
    assert_eq!(asked.attempt.secret, Secret::Given("s3cret".into()));
    assert!(!format!("{asked:?}").contains("s3cret"), "never shown in a debug line");

    let before = dialog(&app);
    app.login_failed(asked.request, "the daemon refused the token".into());
    let after = dialog(&app);
    assert_eq!(after.reason.as_deref(), Some("the daemon refused the token"));
    assert_eq!(after.running, None);
    assert_eq!(
        (after.url, after.workspace, after.trust, after.secret),
        (before.url, before.workspace, before.trust, before.secret)
    );
    assert!(screen(&mut app).contains("Not added: the daemon refused the token"));
    assert_eq!(login(&press(&mut app, KeyCode::Enter)).name, "beta.lan", "tried again as it was");
}

/// A failure reason that wraps over several rows grows the dialog: every
/// row of it shows, and the buttons keep their own row.
#[test]
fn a_wrapped_reason_grows_the_dialog_and_leaves_the_buttons_alone() {
    let mut app = empty();
    app.run(Cmd::AddWorkspace, Target::none());
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "wss://beta.lan:7443/rpc");
    press(&mut app, KeyCode::Down);
    type_text(&mut app, "w2");
    press(&mut app, KeyCode::Tab);
    let pin = "ab".repeat(32);
    app.paste(&format!("sha256:{pin}"));
    press(&mut app, KeyCode::Tab);
    type_text(&mut app, "s3cret");
    let asked = login(&press(&mut app, KeyCode::Enter));
    let reason = format!(
        "the daemon at wss://beta.lan:7443/rpc presented a certificate whose SHA-256 is {} and not the \
         pinned sha256:{pin}; check the pin with scryned on its host and try again END",
        "cd".repeat(32)
    );
    app.login_failed(asked.request, reason);
    // Narrow, where long words wrap early and take more rows than their
    // cells alone would.
    let mut terminal = Terminal::new(TestBackend::new(72, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let shown = text(terminal.backend().buffer()).join("\n");
    let rows: Vec<&str> = shown.lines().collect();
    let buttons = rows.iter().position(|row| row.contains("[ Add workspace ]  [ Cancel ]")).expect(&shown);
    let end = rows.iter().position(|row| row.contains("try again END")).expect(&shown);
    assert!(end < buttons, "the reason's last row is above the buttons:\n{shown}");
}

/// A trust that is not a pin names a CA's PEM file, read when the login
/// runs; an empty one trusts the system's certificates.
#[test]
fn a_wss_trust_is_a_pin_a_ca_file_or_the_systems() {
    let mut dialog = Dialog { way: Way::Wss, url: "wss://h:1/rpc".into(), workspace: "w".into(), ..Dialog::default() };
    dialog.secret = "s".into();
    dialog.name = "h".into();
    let ca = dialog.clone();
    let login = Dialog { trust: "/etc/ca.pem".into(), ..ca }.login(1).unwrap();
    assert_eq!(login.ca, Some(PathBuf::from("/etc/ca.pem")));
    let system = dialog.login(1).unwrap();
    assert_eq!((system.attempt.trust, system.ca), (Some(Trust::System), None));
}

/// What is wrong is said before any login starts, and the dialog stays.
#[test]
fn values_are_checked_before_a_login() {
    let refused = |dialog: Dialog| dialog.login(1).unwrap_err();
    let base = Dialog::default();
    assert!(refused(Dialog { name: "a/b".into(), ..base.clone() }).contains("not a name"));
    let wss = Dialog { way: Way::Wss, name: "w".into(), ..base.clone() };
    assert!(refused(Dialog { url: "http://x".into(), ..wss.clone() }).contains("wss://host:port/rpc"));
    let reachable = Dialog { url: "wss://x:1/rpc".into(), ..wss };
    assert!(refused(reachable.clone()).contains("workspace ID"));
    let named = Dialog { workspace: "w1".into(), ..reachable };
    assert!(
        refused(Dialog { trust: "sha256:zz".into(), ..named.clone() }).contains("secret"),
        "a CA path, then the secret"
    );
    assert!(refused(named).contains("token secret"));
    let podman = Dialog { way: Way::Podman, name: "c".into(), ..base.clone() };
    assert!(refused(Dialog { container: "-v".into(), ..podman.clone() }).contains("not a container"));
    assert!(refused(Dialog { container: "c1".into(), scry: " ".into(), ..podman }).contains("scry"));
    let ssh = Dialog { way: Way::Ssh, name: "box".into(), ..base };
    assert!(refused(ssh.clone()).contains("not a destination"));
    assert!(refused(Dialog { destination: "-oProxyCommand=x".into(), ..ssh.clone() }).contains("not a destination"));
    assert!(refused(Dialog { destination: "dev@box".into(), scry: String::new(), ..ssh }).contains("scry"));

    let mut app = empty();
    app.add_workspace(Workspace::new("local", Id::new("w1").unwrap(), false));
    app.run(Cmd::AddWorkspace, Target::none());
    assert_eq!(dialog(&app).name, "local-2", "a name no workspace has");
    press(&mut app, KeyCode::Down);
    for _ in 0..2 {
        press(&mut app, KeyCode::Backspace);
    }
    assert!(no_login(&press(&mut app, KeyCode::Enter)));
    assert!(dialog(&app).reason.unwrap().contains("named local is here already"));
}

/// Podman and Docker name the container and the scry in it; the name
/// follows the container until one is typed, and sticks then.
#[test]
fn a_containers_name_follows_until_one_is_typed() {
    let mut app = empty();
    app.run(Cmd::AddWorkspace, Target::none());
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    assert_eq!(dialog(&app).way, Way::Podman);
    press(&mut app, KeyCode::Down);
    type_text(&mut app, "dev box");
    assert_eq!(dialog(&app).name, "dev-box");
    press(&mut app, KeyCode::Down);
    for _ in 0.."scry".len() {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "/opt/scryne/scry");
    press(&mut app, KeyCode::Down);
    assert_eq!(dialog(&app).focus, Field::Name);
    press(&mut app, KeyCode::Backspace);
    type_text(&mut app, "X");
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::BackTab);
    type_text(&mut app, "2");
    assert_eq!(dialog(&app).name, "dev-boX", "a typed name sticks");
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Right);
    assert_eq!(dialog(&app).way, Way::Docker);
    assert_eq!(dialog(&app).container, "dev box2", "the values stay across routes");
    press(&mut app, KeyCode::Down);
    for _ in 0..5 {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "box");
    let asked = login(&press(&mut app, KeyCode::Enter));
    let Route::Container { engine, container, scry, .. } = asked.attempt.route else { panic!("{asked:?}") };
    assert_eq!(
        (engine, container.as_str(), scry.as_str()),
        (crate::profiles::Engine::Docker, "devbox", "/opt/scryne/scry")
    );
    assert_eq!(asked.attempt.secret, Secret::Mint);
    assert_eq!(asked.name, "dev-boX");
}

/// A name the user edits stops following the route, even erased: what is
/// typed next replaces it rather than joining the route's name.
#[test]
fn an_edited_name_stops_following_the_route() {
    let mut app = empty();
    app.run(Cmd::AddWorkspace, Target::none());
    for _ in 0..4 {
        press(&mut app, KeyCode::Right);
    }
    assert_eq!(dialog(&app).way, Way::Wss);
    press(&mut app, KeyCode::Down);
    type_text(&mut app, "wss://127.0.0.1:7443/rpc");
    assert_eq!(dialog(&app).name, "127.0.0.1", "the name follows the URL's host");
    for _ in 0..4 {
        press(&mut app, KeyCode::Down);
    }
    assert_eq!(dialog(&app).focus, Field::Name);
    for _ in 0.."127.0.0.1".len() {
        press(&mut app, KeyCode::Backspace);
    }
    assert_eq!(dialog(&app).name, "", "erased, it stays empty");
    type_text(&mut app, "beta");
    assert_eq!(dialog(&app).name, "beta");
    for _ in 0..4 {
        press(&mut app, KeyCode::Up);
    }
    assert_eq!(dialog(&app).focus, Field::Url);
    press(&mut app, KeyCode::Backspace);
    type_text(&mut app, "c");
    assert_eq!(dialog(&app).name, "beta", "an edited name stays as typed");
}

/// SSH names the host and the scry on it; the name follows the host. The
/// login asks nothing at first: its `ssh` runs in `BatchMode`, and only a
/// failure that an answer would avoid suspends `scry tui` to ask.
#[test]
fn an_ssh_login_names_the_host_and_asks_nothing_at_first() {
    let mut app = empty();
    app.run(Cmd::AddWorkspace, Target::none());
    press(&mut app, KeyCode::Right);
    assert_eq!(dialog(&app).way, Way::Ssh);
    assert!(screen(&mut app).contains("only when ssh needs a host key"), "{}", screen(&mut app));
    press(&mut app, KeyCode::Down);
    type_text(&mut app, "dev@box.lan");
    assert_eq!(dialog(&app).name, "dev-box.lan");
    let asked = login(&press(&mut app, KeyCode::Enter));
    assert_eq!(asked.attempt.route, Route::Ssh { destination: "dev@box.lan".into(), scry: "scry".into() });
    assert_eq!(asked.attempt.secret, Secret::Mint);
    assert!(asked.attempt.quiet && asked.fetched.is_none());
    assert_eq!(dialog(&app).running, Some(asked.request));

    // The run in the terminal failed: the dialog says why, values kept.
    app.login_failed(asked.request, "ssh could not read the daemon's descriptor".into());
    let kept = dialog(&app);
    assert_eq!((kept.destination.as_str(), kept.running), ("dev@box.lan", None));
    assert!(screen(&mut app).contains("Not added: ssh could not read"), "{}", screen(&mut app));
    let handed = handing_over(&asked);
    assert!(handed.contains("ssh to dev@box.lan asks") && handed.contains("returns when ssh ends"), "{handed}");
}

/// A click on a route chooses it, on a field focuses it.
#[test]
fn routes_and_fields_answer_clicks() {
    let mut app = empty();
    app.run(Cmd::AddWorkspace, Target::none());
    let shown = screen(&mut app);
    click(&mut app, find(&shown, "Docker"));
    assert_eq!(dialog(&app).way, Way::Docker);
    let shown = screen(&mut app);
    let (_, row) = find(&shown, "Container");
    let (column, _) = find(&shown, "Container");
    click(&mut app, (column + 14, row));
    assert_eq!(dialog(&app).focus, Field::Container);
    let shown = screen(&mut app);
    assert!(shown.contains("› Container"), "{shown}");
}

/// Connect to this machine logs in at once, asking nothing; with this
/// machine a workspace already, it says so.
#[test]
fn connect_to_this_machine_asks_nothing() {
    let mut app = empty();
    app.set_local_daemon(true);
    let shown = screen(&mut app);
    let asked = login(&click(&mut app, find(&shown, "Connect to this machine")));
    assert_eq!(
        (asked.name.as_str(), &asked.attempt.route, &asked.attempt.secret),
        ("local", &Route::Local, &Secret::Mint)
    );
    assert!(app.overlay().is_none());
    app.login_failed(asked.request, "no daemon".into());
    assert_eq!(app.notice(), Some("The workspace was not added: no daemon"));

    app.add_workspace(Workspace::new("here", Id::new("w1").unwrap(), true));
    assert!(no_login(&app.run(Cmd::ConnectThisMachine, Target::none())));
    assert_eq!(app.notice(), Some("This machine is already the workspace here"));
}

/// A workspace over SSH, connected, in an app with no other.
fn over_ssh() -> App {
    let mut app = empty();
    app.add_workspace(Workspace::new("box", Id::new("w1").unwrap(), false).with_route(RouteKind::Ssh));
    app.apply(Message { workspace: 0, generation: 0, update: Update::Link(Link::Connected) });
    assert_eq!(app.workspaces()[0].link, Link::Connected);
    app
}

/// A workspace shown again moments after Remove applies nothing its old
/// worker still says: that worker's messages carry the generation before,
/// and the new worker's apply.
#[test]
fn after_show_again_an_update_from_the_removed_worker_is_dropped() {
    let mut app = over_ssh();
    assert_eq!(app.remove_workspace("box"), [Effect::HideWorkspace(0)]);
    assert_eq!(app.show_workspace(0), [Effect::ShowWorkspace(0)]);
    assert_eq!(app.workspaces()[0].link, Link::Connecting, "it connects as at a start");
    let generation = app.workspaces()[0].generation;
    assert_eq!(generation, 1, "a new worker's");

    // The old worker's last words, on their way when it was replaced.
    let stale = Update::Link(Link::Disconnected { reason: "the old connection closed".into(), retry: None });
    app.apply(Message { workspace: 0, generation: 0, update: stale });
    assert_eq!(app.workspaces()[0].link, Link::Connecting, "the old worker's update is dropped");
    assert!(!screen(&mut app).contains("the old connection closed"), "{}", screen(&mut app));

    app.apply(Message { workspace: 0, generation, update: Update::Link(Link::Connected) });
    assert_eq!(app.workspaces()[0].link, Link::Connected, "the new worker's applies");
    assert_eq!(app.remove_workspace("box"), [Effect::HideWorkspace(0)]);
    app.show_workspace(0);
    assert_eq!(app.workspaces()[0].generation, 2, "each Show again, the next");
}

/// `ssh` in `BatchMode` failed for want of an answer: the band says it
/// needs one, with what `ssh` said, and Reconnect of that workspace hands
/// `ssh` the terminal; Reconnect all only tries again.
#[test]
fn a_workspace_whose_ssh_needs_an_answer_says_so_and_reconnect_hands_ssh_the_terminal() {
    let mut app = over_ssh();
    let said = "dev@box.lan: Permission denied (publickey,password).";
    app.apply(Message { workspace: 0, generation: 0, update: Update::Link(Link::Asks(said.into())) });
    let shown = screen(&mut app);
    for words in
        ["›▣ box                     ssh ✗", "ssh needs an answer:", "Permission denied", "Reconnect to answer it"]
    {
        assert!(shown.contains(words), "{words}: {shown}");
    }
    let on = Target { item: Item::Workspace("box".into()), tab: None, group: None };
    assert_eq!(app.invoke(Cmd::Reconnect, on.clone()), [Effect::ReconnectAsking(0)]);
    assert_eq!(app.invoke(Cmd::ReconnectAll, on.clone()), [Effect::Reconnect(None)]);

    app.apply(Message { workspace: 0, generation: 0, update: Update::Link(Link::Connected) });
    assert!(!screen(&mut app).contains("needs an answer"));
    assert_eq!(app.invoke(Cmd::Reconnect, on), [Effect::Reconnect(Some(0))], "a connected one asks nothing");
    let handed = reconnecting("box", &Route::Ssh { destination: "dev@box.lan".into(), scry: "scry".into() });
    assert!(handed.contains("ssh to dev@box.lan asks before workspace box reconnects"), "{handed}");
}
