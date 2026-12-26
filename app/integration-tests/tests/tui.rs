//! `scry tui`'s connection workers and navigator against two real daemons in
//! this process: one on the local route, one on a pinned WSS route, as the
//! sandbox runs them. Then, end to end, the built `scry tui` in a terminal
//! session of a temporary `scryned`, driven as a terminal drives it. Each
//! daemon has its own daemon and client directories under the temporary
//! directory; nothing touches the user's.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use scry::profiles::{Profile, Route, Trust};
use scry::tui::app::App;
use scry::tui::glyphs::GlyphSet;
use scry::tui::jobs::Jobs;
use scry::tui::link::{Command as LinkCommand, Dialer};
use scry::tui::model::{Link, RouteKind, Workspace};
use scry::tui::summary;
use scryne_integration_tests::inprocess::{
    config, drive, drive_with, first_field, perform, perform_with, project, screen, until,
};
use scryne_integration_tests::{Key, Sandbox, Shot, World, git, serve, settings};
use scryne_protocol::screen::{Color, Mouse, MouseEncoding, ScreenName, flags};
use scryne_protocol::types::Id;
use scryned::settings::{Settings, to_toml};
use tokio::sync::mpsc::UnboundedSender;

/// The navigator's text on the row of `shown` holding `needle`: left of
/// the column's divider, trimmed.
fn nav_line(shown: &str, needle: &str) -> String {
    let line = shown.lines().find(|line| line.contains(needle)).unwrap_or_default();
    line.split(['│', '┃', '|']).next().unwrap_or_default().trim().to_string()
}

#[test]
fn two_workspaces_connect_and_a_stopped_daemon_goes_stale_alone_then_reconnects() {
    let alpha = World::new();
    let beta = World::new();
    let _alpha_daemon = serve(&alpha, settings());
    let first_beta = serve(&beta, settings());
    let (alpha_secret, beta_secret) = (alpha.mint(), beta.mint());

    // A repository with a file staged and changed again, and an untracked one.
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    std::fs::write(repo.join("README.md"), "one\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    std::fs::write(repo.join("README.md"), "two\n").unwrap();
    git(&repo, &["add", "README.md"]);
    std::fs::write(repo.join("README.md"), "three\n").unwrap();
    std::fs::write(repo.join("new.md"), "new\n").unwrap();
    project(&alpha, &alpha_secret, "atlas", &repo);
    let beacon = beta.root.join("beacon");
    std::fs::create_dir_all(&beacon).unwrap();
    project(&beta, &beta_secret, "beacon", &std::fs::canonicalize(&beacon).unwrap());

    // Beta keeps its port across a restart, as the sandbox's does.
    let descriptor = beta.descriptor();
    let address = descriptor.url.trim_start_matches("wss://").trim_end_matches("/rpc").to_string();
    drop(first_beta);
    let fixed = serde_json::json!({"listeners": [{"address": address}], "profileDetection": {"enabled": false}, "profiles": {"shell": {"name": "Shell", "kind": "shell"}}});
    let fixed = Settings::parse(&to_toml(&fixed)).unwrap();
    let beta_daemon = serve(&beta, fixed.clone());

    let alpha_workspace = alpha.descriptor().workspace_id;
    let dialers = vec![
        Dialer {
            name: "alpha".into(),
            profile: Profile { route: Route::Local, workspace_id: alpha_workspace.clone(), trust: None },
            config: Ok(config(alpha_workspace.clone(), alpha_secret)),
            daemon: alpha.paths.clone(),
            pending: None,
            starts: false,
        },
        Dialer {
            name: "beta".into(),
            profile: Profile {
                route: Route::Wss { url: descriptor.url.clone() },
                workspace_id: descriptor.workspace_id.clone(),
                trust: Some(Trust::Pin { spki_sha256: descriptor.spki_sha256 }),
            },
            config: Ok(config(descriptor.workspace_id.clone(), beta_secret)),
            // Never read: the WSS route has no descriptor.
            daemon: alpha.paths.clone(),
            pending: None,
            starts: false,
        },
    ];
    let workspaces = vec![
        Workspace::new("alpha", alpha_workspace, true),
        Workspace::new("beta", descriptor.workspace_id.clone(), false).with_route(RouteKind::Wss),
    ];
    let mut app = App::new(workspaces, GlyphSet::Unicode, BTreeMap::default(), false, false);

    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, mut updates) = scry::tui::connect(dialers);
        until(&mut app, &mut updates, "two live workspaces with changes read", |app| {
            app.workspaces().iter().all(|workspace| workspace.live() && !workspace.projects().is_empty())
                && !summary::for_workspace(&app.workspaces()[0]).stale
        })
        .await;
        let atlas = summary::for_workspace(&app.workspaces()[0]);
        assert_eq!(atlas.changed, 2, "README.md staged and unstaged counts once, new.md once: {atlas:?}");
        let shown = screen(&mut app);
        assert!(nav_line(&shown, "▣ alpha").ends_with("local ●"), "{shown}");
        assert!(nav_line(&shown, "▸ ◇ atlas").ends_with("± 2"), "{shown}");
        assert!(nav_line(&shown, "▣ beta").ends_with("wss ●") && shown.contains("▸ ◇ beacon"), "{shown}");
        assert_eq!(
            app.workspaces()[1].daemon.as_ref().map(|daemon| daemon.protocol),
            Some(scryne_protocol::types::VERSION)
        );

        drop(beta_daemon);
        until(&mut app, &mut updates, "beta disconnected", |app| {
            matches!(app.workspaces()[1].link, Link::Disconnected { .. })
        })
        .await;
        assert!(app.workspaces()[0].live(), "alpha is undisturbed");
        assert!(summary::for_workspace(&app.workspaces()[1]).stale);
        let shown = screen(&mut app);
        assert!(nav_line(&shown, "▣ beta").ends_with("wss ◌ stale ⊘"), "{shown}");
        assert!(nav_line(&shown, "▸ ◇ beacon").ends_with('◌'), "{shown}");
        assert!(nav_line(&shown, "▸ ◇ atlas").ends_with("± 2"), "{shown}");

        let _beta_again = serve(&beta, fixed);
        commands[1].send(LinkCommand::Reconnect).unwrap();
        until(&mut app, &mut updates, "beta reconnected", |app| app.workspaces()[1].live()).await;
        let shown = screen(&mut app);
        assert!(nav_line(&shown, "▣ beta").ends_with("wss ●") && shown.contains("▸ ◇ beacon"), "{shown}");
        drop(commands);
    });
}

#[test]
fn a_refused_token_and_a_missing_daemon_are_told_apart() {
    let alpha = World::new();
    let gone = World::new();
    let daemon = serve(&alpha, settings());
    let descriptor = alpha.descriptor();
    let dialers = vec![
        Dialer {
            name: "wrong-token".into(),
            profile: Profile { route: Route::Local, workspace_id: descriptor.workspace_id.clone(), trust: None },
            config: Ok(config(descriptor.workspace_id.clone(), "tk_not_a_token".into())),
            daemon: alpha.paths.clone(),
            pending: None,
            starts: false,
        },
        Dialer {
            name: "nobody".into(),
            profile: Profile { route: Route::Local, workspace_id: descriptor.workspace_id.clone(), trust: None },
            config: Ok(config(descriptor.workspace_id.clone(), "x".into())),
            daemon: gone.paths.clone(),
            pending: None,
            starts: false,
        },
        Dialer {
            name: "no-token".into(),
            profile: Profile { route: Route::Local, workspace_id: descriptor.workspace_id.clone(), trust: None },
            config: Err("no token stored for no-token; run `scry login no-token`".into()),
            daemon: alpha.paths.clone(),
            pending: None,
            starts: false,
        },
    ];
    let workspaces =
        dialers.iter().map(|dialer| Workspace::new(&dialer.name, dialer.profile.workspace_id.clone(), true)).collect();
    let mut app = App::new(workspaces, GlyphSet::Ascii, BTreeMap::default(), false, true);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (_commands, mut updates) = scry::tui::connect(dialers);
        until(&mut app, &mut updates, "three outcomes", |app| {
            app.workspaces().iter().all(|workspace| !matches!(workspace.link, Link::Connecting))
        })
        .await;
    });
    assert!(matches!(&app.workspaces()[0].link, Link::Refused(_)), "{:?}", app.workspaces()[0].link);
    assert!(
        matches!(&app.workspaces()[1].link, Link::Disconnected { reason, retry: Some(_) } if reason.contains("no local daemon")),
        "{:?}",
        app.workspaces()[1].link
    );
    assert!(matches!(&app.workspaces()[2].link, Link::Refused(reason) if reason.contains("scry login")));
    let shown = screen(&mut app);
    assert!(nav_line(&shown, "# nobody").contains("local offline"), "{shown}");
    assert!(nav_line(&shown, "# no-token").contains("local error"), "{shown}");
    assert!(nav_line(&shown, "# wrong-token").contains("local error"), "{shown}");
    assert!(shown.contains("no local daemon") && shown.contains("Refused: no token stored"), "{shown}");
    drop(daemon);
}

/// A live session's view opens where its type routes, follows a layout
/// switch, and closes, while the daemon's session keeps running and no
/// session is created.
#[test]
fn closing_a_live_session_view_or_switching_layouts_leaves_the_session_running() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use scry::tui::app::{Effect, plain};
    use scry::tui::navigator::Key;
    use scry::tui::panels::Resource;

    let alpha = World::new();
    let _daemon = serve(&alpha, settings());
    let secret = alpha.mint();
    let work = alpha.root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let work = std::fs::canonicalize(&work).unwrap();
    let work = work.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    alpha.scry_ok(&["login"], &format!("{secret}\n"));
    let root = first_field(&alpha.scry_ok(&["root", "add", &work], ""));
    let project = first_field(&alpha.scry_ok(&["project", "add", "atlas", "--root", &root], ""));
    let program: &[&str] =
        if cfg!(windows) { &["ping.exe", "-t", "127.0.0.1"] } else { &["/bin/sh", "-c", "exec cat"] };
    let mut args = vec!["new", "--project", &project, "--cwd", &work, "--label", "worker", "--"];
    args.extend_from_slice(program);
    let session = first_field(&alpha.scry_ok(&args, ""));

    let workspace_id = alpha.descriptor().workspace_id;
    let dialers = vec![Dialer {
        name: "alpha".into(),
        profile: Profile { route: Route::Local, workspace_id: workspace_id.clone(), trust: None },
        config: Ok(config(workspace_id.clone(), secret)),
        daemon: alpha.paths.clone(),
        pending: None,
        starts: false,
    }];
    let mut app = App::new(
        vec![Workspace::new("alpha", workspace_id, true)],
        GlyphSet::Unicode,
        BTreeMap::default(),
        false,
        false,
    );
    let session_id = Id::new(&session).unwrap();
    let project_id = Id::new(&project).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (_commands, mut updates) = scry::tui::connect(dialers);
        until(&mut app, &mut updates, "the session", |app| {
            app.workspaces()[0].live() && app.workspaces()[0].row("session", &session_id).is_some()
        })
        .await;
        app.activate_project("alpha", &project_id);
        app.select_row(Key::Session("alpha".into(), Some(project_id.clone()), session_id.clone()));
        screen(&mut app);
        let effects = app.key(plain(KeyCode::Enter));
        assert!(effects.iter().all(|effect| *effect == Effect::Persist), "{effects:?}");
        let resource = Resource::Session { workspace: "alpha".into(), session: session.clone() };
        let group =
            |app: &App| app.panels().find(&resource).and_then(|tab| app.panels().tab(tab)).map(|tab| tab.group.clone());
        assert_eq!(group(&app).as_deref(), Some("terminals"), "a shell routes to terminals");
        let shown = screen(&mut app);
        assert!(shown.contains("❯ worker") && shown.contains("alpha › atlas · running"), "{shown}");

        app.switch_layout("shared-work");
        assert_eq!(group(&app).as_deref(), Some("work"));
        let effects = app.key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert!(effects.iter().all(|effect| *effect == Effect::Persist), "{effects:?}");
        assert_eq!(group(&app), None, "the view closed");

        // Whatever the daemon reports next, the session is still there and running.
        while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(300), updates.recv()).await {
            app.apply(message);
        }
        let row = app.workspaces()[0].row("session", &session_id).expect("the session is still listed");
        assert_eq!(row.value.get("state").and_then(serde_json::Value::as_str), Some("running"));
        assert_eq!(app.workspaces()[0].rows_of("session").count(), 1, "no session was created");
    });
    let listed = String::from_utf8_lossy(&alpha.scry_ok(&["ls"], "").stdout).to_string();
    assert_eq!(listed.lines().count(), 1, "{listed}");
    assert!(listed.contains(&session) && listed.contains("running"), "{listed}");
}

/// Live terminals with the sandbox's fixture agent, a POSIX shell script.
#[cfg(unix)]
mod terminals {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use scry::tui::model::Message;
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::*;

    /// Sends what the TUI asks of its workers; host actions never run here.
    fn send(effects: Vec<scry::tui::app::Effect>, commands: &[tokio::sync::mpsc::UnboundedSender<LinkCommand>]) {
        for effect in effects {
            match effect {
                scry::tui::app::Effect::Link(index, command) => commands[index].send(command).unwrap(),
                scry::tui::app::Effect::Host(action) => panic!("a test never performs {action:?}"),
                _ => {}
            }
        }
    }

    /// Draws at `size`, attaches and fits as the event loop does, and applies
    /// updates until `done` holds; panics after 30 seconds.
    async fn drive(
        app: &mut App,
        updates: &mut UnboundedReceiver<Message>,
        commands: &[tokio::sync::mpsc::UnboundedSender<LinkCommand>],
        size: (u16, u16),
        what: &str,
        done: impl Fn(&App) -> bool,
    ) -> Vec<scry::tui::app::Effect> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        let mut sent = Vec::new();
        loop {
            let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
            app.set_now(std::time::Instant::now());
            terminal.draw(|frame| app.render(frame)).unwrap();
            let effects = app.reconcile();
            sent.extend(effects.iter().cloned());
            send(effects, commands);
            if done(app) {
                return sent;
            }
            match tokio::time::timeout_at(deadline, updates.recv()).await {
                Ok(Some(message)) => app.apply(message),
                Ok(None) => panic!("the workers ended before {what}"),
                Err(_) => {
                    let notice = app.notice().map(str::to_string);
                    panic!("no {what} within 30 s ({notice:?}):\n{}", screen(app))
                }
            }
        }
    }

    fn attention_status(app: &App, session: &Id) -> Option<String> {
        app.workspaces()[0].attention(session).and_then(|row| row.value.get("status")?.as_str().map(str::to_string))
    }

    /// The terminal a TUI shows for a session.
    fn term<'a>(app: &'a App, session: &Id) -> Option<&'a scry::tui::terminal::Term> {
        app.terms().get(&("alpha".to_string(), session.as_str().to_string()))
    }

    fn screen_text(app: &App, session: &Id) -> String {
        let Some(replica) = term(app, session).and_then(|term| term.replica.as_ref()) else { return String::new() };
        let rows = match replica.screen.active {
            scryne_protocol::screen::ScreenName::Primary => &replica.screen.primary,
            scryne_protocol::screen::ScreenName::Alternate => &replica.screen.alternate,
        };
        rows.iter()
            .map(|row| row.runs.iter().filter_map(|run| run.text.as_deref()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The sandbox's fixture agent started with New agent here asks a
    /// question; a second client watches without resizing while the first
    /// fits it deliberately; typing the answer here clears the attention,
    /// the agent finishes, and dismissing returns it to idle.
    #[test]
    fn an_agent_started_here_is_answered_in_its_terminal_and_a_second_client_never_resizes() {
        use crossterm::event::KeyCode;
        use scry::tui::app::{Effect, plain};
        use scry::tui::commands::{Cmd, Item, Target};
        use scry::tui::navigator::Key;

        let alpha = World::new();
        let work = alpha.root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let work = std::fs::canonicalize(&work).unwrap();
        let agent = alpha.root.join("fixture-agent.sh");
        std::fs::write(&agent, include_str!("../fixtures/fixture-agent.sh")).unwrap();
        let settings = Settings::parse(&to_toml(
            &serde_json::json!({"profileDetection": {"enabled": false}, "profiles": {"fixture-agent": {
            "name": "Fixture agent", "kind": "program", "program": ["/bin/sh", agent], "agent": true}}}),
        ))
        .unwrap();
        let _daemon = serve(&alpha, settings);
        let secret = alpha.mint();
        project(&alpha, &secret, "atlas", &work);

        let workspace_id = alpha.descriptor().workspace_id;
        let dialer = || Dialer {
            name: "alpha".into(),
            profile: Profile { route: Route::Local, workspace_id: workspace_id.clone(), trust: None },
            config: Ok(config(workspace_id.clone(), secret.clone())),
            daemon: alpha.paths.clone(),
            pending: None,
            starts: false,
        };
        let new_app = || {
            App::new(
                vec![Workspace::new("alpha", workspace_id.clone(), true)],
                GlyphSet::Unicode,
                BTreeMap::default(),
                false,
                false,
            )
        };
        let (mut app, mut watcher) = (new_app(), new_app());
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let (commands, mut updates) = scry::tui::connect(vec![dialer()]);
            let big = (160, 40);
            drive(&mut app, &mut updates, &commands, big, "the project and profile", |app| {
                app.workspaces()[0].live()
                    && !app.workspaces()[0].projects().is_empty()
                    && app.workspaces()[0].rows_of("profile").count() == 1
            })
            .await;
            let project = app.workspaces()[0].projects()[0].id.clone();
            app.activate_project("alpha", &project);
            app.select_row(Key::Project("alpha".into(), project.clone()));
            let target = Target { item: Item::Project("alpha".into(), project.clone()), tab: None, group: None };
            // With no shell profile, New shell here says how to add one.
            assert_eq!(app.check(Cmd::NewShellHere, &target), Ok(()));
            let _ = app.invoke(Cmd::NewShellHere, target.clone());
            let shown = screen(&mut app);
            assert!(shown.contains("Add a shell profile") && shown.contains("settings.toml"), "{shown}");
            let _ = app.key(plain(KeyCode::Esc));
            assert!(app.overlay().is_none(), "Esc closes it");
            // New agent here lists the one agent profile, then how to add
            // another; Enter starts it.
            let _ = app.invoke(Cmd::NewAgentHere, target);
            assert!(app.overlay().is_some(), "New agent here lists its profiles");
            let effects = app.key(plain(KeyCode::Enter));
            assert!(app.overlay().is_none(), "the picker closes");
            assert!(
                effects.iter().any(|effect| matches!(effect, Effect::Link(0, LinkCommand::Create(_)))),
                "{effects:?}"
            );
            send(effects, &commands);
            drive(&mut app, &mut updates, &commands, big, "the agent's question", |app| {
                app.workspaces()[0].rows_of("session").next().is_some_and(|row| {
                    attention_status(app, &row.id).as_deref() == Some("needsInput")
                        && screen_text(app, &row.id).contains("Continue? [y/n]")
                })
            })
            .await;
            let session = app.workspaces()[0].rows_of("session").next().unwrap().id.clone();
            let shown = screen(&mut app);
            assert!(shown.contains("Continue? [y/n]"), "{shown}");
            let original = term(&app, &session).unwrap().size().unwrap();

            // The daemon's size and control as a client's view holds them.
            let row_of = |app: &App| {
                let row = app.workspaces()[0].row("session", &session).expect("the session row");
                (row.value["size"].clone(), row.value["control"].clone())
            };
            let resized = |effects: &[Effect]| {
                effects.iter().any(|effect| matches!(effect, Effect::Link(_, LinkCommand::Resize { .. })))
            };
            let daemon_row = row_of(&app);
            assert_eq!(daemon_row.1["holder"], serde_json::Value::Null, "nothing has control yet: {daemon_row:?}");

            // A second client attaches at another size and focuses the
            // view: it sends no resize, and size and control stay.
            let (watcher_commands, mut watcher_updates) = scry::tui::connect(vec![dialer()]);
            let mut watched =
                drive(&mut watcher, &mut watcher_updates, &watcher_commands, (100, 30), "the session", |app| {
                    app.workspaces()[0].live() && app.workspaces()[0].row("session", &session).is_some()
                })
                .await;
            watcher.activate_project("alpha", &project);
            watcher.select_row(Key::Session("alpha".into(), Some(project.clone()), session.clone()));
            send(watcher.key(plain(KeyCode::Enter)), &watcher_commands);
            watched.extend(
                drive(&mut watcher, &mut watcher_updates, &watcher_commands, (100, 30), "its screen", |app| {
                    screen_text(app, &session).contains("Continue? [y/n]")
                })
                .await,
            );
            assert_eq!(term(&watcher, &session).unwrap().size(), Some(original), "attaching resized nothing");
            let focused = |effects: &[Effect]| {
                effects.iter().any(|effect| matches!(effect, Effect::Link(_, LinkCommand::Focus { focused: true, .. })))
            };
            assert!(focused(&watched), "the view's focus was reported: {watched:?}");
            assert_eq!(row_of(&watcher), daemon_row, "attach and focus left size and control");

            // It reconnects: a new connection attaches and reports focus
            // again, and still sends no resize.
            drop((watcher_commands, watcher_updates));
            let (watcher_commands, mut watcher_updates) = scry::tui::connect(vec![dialer()]);
            let down = std::cell::Cell::new(false);
            let again =
                drive(&mut watcher, &mut watcher_updates, &watcher_commands, (100, 30), "the reconnect", |app| {
                    down.set(down.get() || !app.workspaces()[0].live());
                    down.get()
                        && app.workspaces()[0].live()
                        && term(app, &session).is_some_and(|term| {
                            term.attach == scry::tui::terminal::Attach::Ready && term.stale.is_none()
                        })
                })
                .await;
            assert!(focused(&again), "focus was reported again: {again:?}");
            watched.extend(again);
            assert_eq!(row_of(&watcher), daemon_row, "the reconnect left size and control");

            // The first fits it deliberately, acquiring the free terminal;
            // the watcher follows the new size and leaves control alone.
            app.resized();
            let fitted = drive(&mut app, &mut updates, &commands, (150, 36), "the fit", |app| {
                term(app, &session).and_then(scry::tui::terminal::Term::size) != Some(original)
                    && row_of(app).1["holder"].is_string()
            })
            .await;
            let size = term(&app, &session).unwrap().size().unwrap();
            assert!(resized(&fitted), "{fitted:?}");
            let (fitted_size, fitted_control) = row_of(&app);
            assert_ne!(fitted_size, daemon_row.0);
            let generation =
                |control: &serde_json::Value| -> u64 { control["generation"].as_str().unwrap().parse().unwrap() };
            // The screen and the session row arrive apart, the row's size and
            // control apart too: wait for all three.
            watched.extend(
                drive(&mut watcher, &mut watcher_updates, &watcher_commands, (100, 30), "the new size", |app| {
                    let (row_size, row_control) = row_of(app);
                    term(app, &session).and_then(scry::tui::terminal::Term::size) == Some(size)
                        && row_size != daemon_row.0
                        && generation(&row_control) >= generation(&fitted_control)
                })
                .await,
            );
            assert!(!resized(&watched), "{watched:?}");
            let (watched_size, watched_control) = row_of(&watcher);
            assert_eq!(watched_size, fitted_size, "the watcher left the first client's size");
            let kept = watched_control["holder"] == fitted_control["holder"]
                && generation(&watched_control) == generation(&fitted_control);
            let lapsed =
                watched_control["holder"].is_null() && generation(&watched_control) == generation(&fitted_control) + 1;
            assert!(kept || lapsed, "the watcher took no control: {fitted_control} then {watched_control}");
            drop(watcher_commands);

            // Answering in the terminal clears the question.
            for key in [plain(KeyCode::Char('y')), plain(KeyCode::Enter)] {
                send(app.key(key), &commands);
            }
            drive(&mut app, &mut updates, &commands, big, "the agent finishing", |app| {
                matches!(attention_status(app, &session).as_deref(), Some("done" | "exited"))
                    && app.workspaces()[0].row("session", &session).is_some_and(|row| {
                        row.value.get("state").and_then(serde_json::Value::as_str) != Some("running")
                    })
            })
            .await;
            assert!(screen_text(&app, &session).contains("you answered 'y'"), "{}", screen_text(&app, &session));
            // The exit updates attention after the session row; dismiss what is final.
            while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(500), updates.recv()).await {
                app.apply(message);
            }
            let target = Target {
                item: Item::Session {
                    workspace: "alpha".into(),
                    project: Some(project.clone()),
                    session: session.clone(),
                },
                tab: None,
                group: None,
            };
            send(app.invoke(Cmd::DismissAttention, target), &commands);
            drive(&mut app, &mut updates, &commands, big, "the dismissal", |app| {
                attention_status(app, &session).as_deref() == Some("idle")
            })
            .await;
            drop(commands);
        });
    }
}

/// Documents against a real daemon: a file opens as a Temporary tab, reads
/// with the image it embeds, and is watched; an agent rewriting it
/// refreshes the Following file document by the timings without taking
/// focus; Diff reads the file's patch from Git.
#[test]
fn a_rewritten_file_refreshes_its_document_without_taking_focus() {
    use scry::tui::commands::{Cmd, Item, Target};
    use scry::tui::document::Timings;
    use scry::tui::docview::DocSettings;
    use scry::tui::panels::{ProjectRef, Resource};

    let alpha = World::new();
    let _daemon = serve(&alpha, settings());
    let secret = alpha.mint();
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(repo.join("images")).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    std::fs::write(repo.join("images/checker.png"), include_bytes!("../fixtures/repo/images/checker.png")).unwrap();
    let readme = repo.join("README.md");
    std::fs::write(&readme, "# Atlas\n\nFirst version.\n\n![checker](images/checker.png)\n").unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    project(&alpha, &secret, "atlas", &repo);

    let workspace_id = alpha.descriptor().workspace_id;
    let dialers = vec![Dialer {
        name: "alpha".into(),
        profile: Profile { route: Route::Local, workspace_id: workspace_id.clone(), trust: None },
        config: Ok(config(workspace_id.clone(), secret)),
        daemon: alpha.paths.clone(),
        pending: None,
        starts: false,
    }];
    let mut app = App::new(
        vec![Workspace::new("alpha", workspace_id, true)],
        GlyphSet::Unicode,
        BTreeMap::default(),
        false,
        false,
    );
    let timings = Timings {
        quiet: Duration::from_millis(200),
        min_interval: Duration::from_millis(500),
        max_wait: Duration::from_secs(2),
    };
    app.set_documents(DocSettings {
        temporary_tabs: true,
        graphics: true,
        truecolor: true,
        timings,
        line_numbers: true,
        word_wrap: true,
    });
    let path = readme.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let key = ("alpha".to_string(), path.clone());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, mut updates) = scry::tui::connect(dialers);
        until(&mut app, &mut updates, "the project", |app| {
            app.workspaces()[0].live() && !app.workspaces()[0].projects().is_empty()
        })
        .await;
        let project = app.workspaces()[0].projects()[0].id.as_str().to_string();
        let file = Resource::File { workspace: "alpha".into(), path: path.clone() };
        app.open_document(file.clone(), Some(ProjectRef { workspace: "alpha".into(), project }));
        let tab = app.panels().find(&file).unwrap();
        assert!(app.panels().tab(tab).unwrap().temporary);
        drive(&mut app, &mut updates, &commands, "the first version and its image", |app| {
            let shown = screen(app);
            shown.contains("First version.") && shown.contains('▀')
        })
        .await;

        // An agent rewrites the file while the navigator has focus.
        app.focus_group("projects");
        std::fs::write(&readme, "# Atlas\n\nSecond version.\n\n![checker](images/checker.png)\n").unwrap();
        drive(&mut app, &mut updates, &commands, "the refreshed text", |app| screen(app).contains("Second version."))
            .await;
        assert_eq!(app.focus(), "projects", "a refresh never takes focus");
        assert!(!screen(&mut app).contains("First version."));
        let doc = &app.docs()[&key];
        assert!(doc.stale.is_none() && doc.problem.is_none(), "{:?} {:?}", doc.stale, doc.problem);

        // Diff: the patch against HEAD, read only.
        let target =
            Target { item: Item::File { workspace: "alpha".into(), path: path.clone() }, tab: Some(tab), group: None };
        app.invoke(Cmd::ShowDiff, target);
        drive(&mut app, &mut updates, &commands, "the diff", |app| {
            screen(app).contains("Diff · Saved working tree vs HEAD")
                && app.docs()[&key].patch.as_ref().is_some_and(|made| made.value.is_ok())
        })
        .await;
        let patch = app.docs()[&key].patch.as_ref().unwrap().value.as_ref().unwrap().text.clone();
        assert!(patch.contains("-First version.") && patch.contains("+Second version."), "{patch}");
        assert_eq!(app.focus(), "projects");
    });
}

/// Editing and saving against a real daemon: a save checked against the
/// draft's starting revision writes the file; one against a file an agent
/// rewrote conflicts and writes nothing, the draft surviving to Review;
/// a save sent as the daemon stops stays pending in the client directory's
/// store and is looked up after the daemon restarts; and a record left
/// from an earlier save is settled from the daemon's journal at connect.
#[test]
fn saves_check_the_revision_and_unknown_outcomes_resolve_after_a_daemon_restart() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use scry::profiles::PendingFile;
    use scry::tui::commands::{Cmd, Item, Target};
    use scry::tui::document::{Presentation, State};
    use scry::tui::panels::{ProjectRef, Resource};
    use scryne_client::pending::{Pending, PendingStore};

    fn press(app: &mut App, commands: &[UnboundedSender<LinkCommand>], code: KeyCode, modifiers: KeyModifiers) {
        let effects = app.key(KeyEvent::new(code, modifiers));
        perform(app, commands, effects);
    }
    fn typed(app: &mut App, commands: &[UnboundedSender<LinkCommand>], text: &str) {
        for c in text.chars() {
            press(app, commands, KeyCode::Char(c), KeyModifiers::NONE);
        }
    }

    let alpha = World::new();
    let mut daemon = Some(serve(&alpha, settings()));
    let secret = alpha.mint();
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    let readme = repo.join("README.md");
    std::fs::write(&readme, "# Atlas\n\n- [ ] task\n").unwrap();
    project(&alpha, &secret, "atlas", &repo);

    // The pending-operation store lives in this test's client directory.
    // Made as `scry` makes its directories: this user's alone, which an
    // elevated Windows token does not make a plain new directory.
    let state = alpha.client.join("state");
    scryned::platform::private_dir(&state).unwrap();
    let workspace_id = alpha.descriptor().workspace_id;
    let dialers = vec![Dialer {
        name: "alpha".into(),
        profile: Profile { route: Route::Local, workspace_id: workspace_id.clone(), trust: None },
        config: Ok(config(workspace_id.clone(), secret)),
        daemon: alpha.paths.clone(),
        pending: Some(state.clone()),
        starts: false,
    }];
    let mut app = App::new(
        vec![Workspace::new("alpha", workspace_id.clone(), true)],
        GlyphSet::Unicode,
        BTreeMap::default(),
        false,
        false,
    );
    let path = readme.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let key = ("alpha".to_string(), path.clone());
    let disk = || std::fs::read_to_string(&readme).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, mut updates) = scry::tui::connect(dialers);
        until(&mut app, &mut updates, "the project", |app| {
            app.workspaces()[0].live() && !app.workspaces()[0].projects().is_empty()
        })
        .await;
        let project = app.workspaces()[0].projects()[0].id.as_str().to_string();
        let file = Resource::File { workspace: "alpha".into(), path: path.clone() };
        app.open_document(file.clone(), Some(ProjectRef { workspace: "alpha".into(), project }));
        let tab = app.panels().find(&file).unwrap();
        let target =
            Target { item: Item::File { workspace: "alpha".into(), path: path.clone() }, tab: Some(tab), group: None };
        drive(&mut app, &mut updates, &commands, "the document", |app| screen(app).contains("[ ] task")).await;

        // Source: type at the end and save.
        let effects = app.invoke(Cmd::ShowSource, target.clone());
        perform(&mut app, &commands, effects);
        assert_eq!(app.presentation_of(&file), Presentation::Source);
        press(&mut app, &commands, KeyCode::End, KeyModifiers::CONTROL);
        typed(&mut app, &commands, "First edit.\n");
        assert_eq!(app.docs()[&key].state, State::Editing);
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        let first = app.docs()[&key].saving.as_ref().expect("a save").operation.clone();
        drive(&mut app, &mut updates, &commands, "the first save", |app| app.docs()[&key].state == State::Following)
            .await;
        assert_eq!(disk(), "# Atlas\n\n- [ ] task\nFirst edit.\n");

        // An agent rewrites the file under a draft: the save conflicts and
        // writes nothing; the draft survives.
        typed(&mut app, &commands, "Second edit.\n");
        let draft = app.docs()[&key].text().unwrap().to_string();
        std::fs::write(&readme, "# Atlas\n\nAgent text.\n").unwrap();
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        drive(&mut app, &mut updates, &commands, "the conflict", |app| app.docs()[&key].saving.is_none()).await;
        assert_eq!(disk(), "# Atlas\n\nAgent text.\n", "never overwritten");
        assert_eq!(app.docs()[&key].text().unwrap().as_ref(), draft.as_str());
        assert_eq!(app.docs()[&key].state, State::Editing);
        drive(&mut app, &mut updates, &commands, "the server's text", |app| app.docs()[&key].server.is_some()).await;
        let effects = app.invoke(Cmd::ReviewChanges, target.clone());
        perform(&mut app, &commands, effects);
        let shown = screen(&mut app);
        assert!(shown.contains("Agent text.") && shown.contains("Second edit."), "{shown}");
        press(&mut app, &commands, KeyCode::Char('k'), KeyModifiers::NONE);
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        drive(&mut app, &mut updates, &commands, "the kept draft saved", |app| {
            app.docs()[&key].state == State::Following
        })
        .await;
        assert_eq!(disk(), draft);

        // A record left from the first save, as if the client had stopped
        // before it heard back.
        let mut store = PendingFile::new(&state);
        let record = Pending {
            workspace_id: workspace_id.clone(),
            operation_id: first.clone(),
            method: "file.save".into(),
            params: serde_json::Map::new(),
            sent_ms: 0,
        };
        store.put(&record).unwrap();

        // The daemon stops; a save sent before the TUI hears of it has no
        // known outcome, and stays pending.
        let saved = disk();
        drop(daemon.take());
        typed(&mut app, &commands, "Third edit.\n");
        let draft = app.docs()[&key].text().unwrap().to_string();
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        drive(&mut app, &mut updates, &commands, "the save's outcome unknown", |app| {
            app.docs()[&key].saving.as_ref().is_some_and(|saving| saving.unknown.is_some())
        })
        .await;
        assert_eq!(app.docs()[&key].text().unwrap().as_ref(), draft.as_str());

        // It restarts: the earlier record is settled from the journal, and
        // the unknown save is looked up; it never arrived, so nothing was
        // written and the draft can be saved again. A save sent before the
        // worker saw the loss is recorded, so it is settled at connect,
        // before the rows synchronize: it can resolve while the link is
        // still connecting, when Save refuses, so the test waits for the
        // link too. Save itself reads the document again from the new
        // daemon before it goes, since a revision belongs to the daemon
        // that minted it.
        daemon = Some(serve(&alpha, settings()));
        commands[0].send(LinkCommand::Reconnect).unwrap();
        let mut earlier = false;
        drive(&mut app, &mut updates, &commands, "the lookups", |app| {
            let notice = app.notice().map(str::to_string).unwrap_or_default();
            earlier |= notice.contains(&format!("an earlier save {}: it was saved", first.as_str()));
            earlier && app.docs()[&key].saving.is_none() && app.workspaces()[0].live()
        })
        .await;
        assert_eq!(app.docs()[&key].state, State::Editing);
        assert_eq!(disk(), saved, "nothing was written while it was unknown");
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        drive(&mut app, &mut updates, &commands, "the draft saved", |app| app.docs()[&key].state == State::Following)
            .await;
        assert_eq!(disk(), draft);
        assert!(PendingFile::new(&state).list(&workspace_id).unwrap().is_empty(), "no record is left");
        drop(commands);
    });
    drop(daemon);
}

/// A revision belongs to the daemon incarnation that minted it. Save
/// pressed once a restarted daemon is connected, before the document has
/// been read again from it, waits for that read instead of conflicting: an
/// unchanged file is saved, and one changed while the daemon was down still
/// conflicts and is never overwritten. Updates are applied without the
/// reconcile that asks for the read, so Save always comes first.
#[test]
fn a_save_pressed_before_a_restarted_daemons_read_saves_an_unchanged_file_and_conflicts_on_a_changed_one() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use scry::tui::commands::{Cmd, Item, Target};
    use scry::tui::document::State;
    use scry::tui::panels::{ProjectRef, Resource};

    fn press(app: &mut App, commands: &[UnboundedSender<LinkCommand>], code: KeyCode, modifiers: KeyModifiers) {
        let effects = app.key(KeyEvent::new(code, modifiers));
        perform(app, commands, effects);
    }
    fn typed(app: &mut App, commands: &[UnboundedSender<LinkCommand>], text: &str) {
        for c in text.chars() {
            press(app, commands, KeyCode::Char(c), KeyModifiers::NONE);
        }
    }

    let alpha = World::new();
    let mut daemon = Some(serve(&alpha, settings()));
    let secret = alpha.mint();
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    let readme = repo.join("README.md");
    std::fs::write(&readme, "# Atlas\n").unwrap();
    project(&alpha, &secret, "atlas", &repo);

    let workspace_id = alpha.descriptor().workspace_id;
    let dialers = vec![Dialer {
        name: "alpha".into(),
        profile: Profile { route: Route::Local, workspace_id: workspace_id.clone(), trust: None },
        config: Ok(config(workspace_id.clone(), secret)),
        daemon: alpha.paths.clone(),
        pending: None,
        starts: false,
    }];
    let mut app = App::new(
        vec![Workspace::new("alpha", workspace_id, true)],
        GlyphSet::Unicode,
        BTreeMap::default(),
        false,
        false,
    );
    let path = readme.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let key = ("alpha".to_string(), path.clone());
    let disk = || std::fs::read_to_string(&readme).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, mut updates) = scry::tui::connect(dialers);
        until(&mut app, &mut updates, "the project", |app| {
            app.workspaces()[0].live() && !app.workspaces()[0].projects().is_empty()
        })
        .await;
        let project = app.workspaces()[0].projects()[0].id.as_str().to_string();
        let file = Resource::File { workspace: "alpha".into(), path: path.clone() };
        app.open_document(file.clone(), Some(ProjectRef { workspace: "alpha".into(), project }));
        let tab = app.panels().find(&file).unwrap();
        let target =
            Target { item: Item::File { workspace: "alpha".into(), path: path.clone() }, tab: Some(tab), group: None };
        drive(&mut app, &mut updates, &commands, "the document", |app| {
            app.docs().get(&key).is_some_and(|doc| doc.buffer.is_some())
        })
        .await;
        let effects = app.invoke(Cmd::ShowSource, target);
        perform(&mut app, &commands, effects);
        press(&mut app, &commands, KeyCode::End, KeyModifiers::CONTROL);

        // The daemon restarts under a draft. Save is pressed as soon as
        // the new daemon is connected, before the document is read again.
        let mut restart = async |app: &mut App, change: Option<&str>| {
            drop(daemon.take());
            until(app, &mut updates, "the loss", |app| !app.workspaces()[0].live()).await;
            if let Some(text) = change {
                std::fs::write(&readme, text).unwrap();
            }
            daemon = Some(serve(&alpha, settings()));
            commands[0].send(LinkCommand::Reconnect).unwrap();
            until(app, &mut updates, "the reconnect", |app| app.workspaces()[0].live()).await;
            assert!(app.docs()[&key].reading.is_none(), "not read again yet");
            press(app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
            drive(app, &mut updates, &commands, "the save's end", |app| {
                let notice = app.notice().unwrap_or_default();
                app.docs()[&key].state == State::Following
                    || notice.contains("nothing was written")
                    || notice.contains("not saved")
            })
            .await;
        };

        // Unchanged: the read again gives the new daemon's revision, and
        // the save goes against it.
        typed(&mut app, &commands, "Draft.\n");
        let draft = app.docs()[&key].text().unwrap().to_string();
        restart(&mut app, None).await;
        assert_eq!(app.docs()[&key].state, State::Following, "{:?}", app.notice());
        assert_eq!(disk(), draft);

        // Changed while the daemon was down: the conflict is reported, the
        // file is left as it is, and the draft is kept.
        typed(&mut app, &commands, "Second draft.\n");
        let draft = app.docs()[&key].text().unwrap().to_string();
        restart(&mut app, Some("# Atlas\n\nAgent text.\n")).await;
        let notice = app.notice().unwrap_or_default().to_string();
        assert!(notice.contains("README.md changed on the server, so nothing was written"), "{notice}");
        assert_eq!(disk(), "# Atlas\n\nAgent text.\n", "never overwritten");
        assert_eq!(app.docs()[&key].text().unwrap().as_ref(), draft.as_str());
        assert_eq!(app.docs()[&key].state, State::Editing);
        drop(commands);
    });
    drop(daemon);
}

/// Browsing, finding and creating against a real daemon: an unchanged
/// file opens from the navigator's Files and from Find file; New file here
/// refuses a name in a missing folder, creates a file on its first save
/// and replaces it on the next; a second create of that name conflicts and
/// leaves the file as it was, the draft kept.
#[test]
fn unchanged_files_open_from_files_and_find_file_and_new_file_here_creates_once() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use scry::tui::app::Overlay;
    use scry::tui::commands::{Cmd, Item, Target};
    use scry::tui::document::State;
    use scry::tui::navigator::Key;
    use scry::tui::panels::Resource;

    fn press(app: &mut App, commands: &[UnboundedSender<LinkCommand>], code: KeyCode, modifiers: KeyModifiers) {
        let effects = app.key(KeyEvent::new(code, modifiers));
        perform(app, commands, effects);
    }
    fn typed(app: &mut App, commands: &[UnboundedSender<LinkCommand>], text: &str) {
        for c in text.chars() {
            press(app, commands, KeyCode::Char(c), KeyModifiers::NONE);
        }
    }
    fn invoke(app: &mut App, commands: &[UnboundedSender<LinkCommand>], cmd: Cmd, target: Target) {
        let effects = app.invoke(cmd, target);
        perform(app, commands, effects);
    }

    let alpha = World::new();
    let _daemon = serve(&alpha, settings());
    let secret = alpha.mint();
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(repo.join("notes")).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    std::fs::write(repo.join("README.md"), "# Atlas\n").unwrap();
    std::fs::write(repo.join("notes/ideas.md"), "# Ideas\n\nAn unchanged idea.\n").unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    project(&alpha, &secret, "atlas", &repo);

    let workspace_id = alpha.descriptor().workspace_id;
    let dialers = vec![Dialer {
        name: "alpha".into(),
        profile: Profile { route: Route::Local, workspace_id: workspace_id.clone(), trust: None },
        config: Ok(config(workspace_id.clone(), secret)),
        daemon: alpha.paths.clone(),
        pending: None,
        starts: false,
    }];
    let mut app = App::new(
        vec![Workspace::new("alpha", workspace_id, true)],
        GlyphSet::Unicode,
        BTreeMap::default(),
        false,
        false,
    );
    // Paths as the TUI names them: the host's separator, without the
    // `\\?\` prefix Windows canonical paths carry.
    let shown = |path: &Path| path.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let ideas = shown(&repo.join("notes").join("ideas.md"));
    let spec = repo.join("spec.md");
    let spec_path = shown(&spec);
    let spec_key = ("alpha".to_string(), spec_path.clone());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, mut updates) = scry::tui::connect(dialers);
        until(&mut app, &mut updates, "the project", |app| {
            app.workspaces()[0].live() && !app.workspaces()[0].projects().is_empty()
        })
        .await;
        let project = app.workspaces()[0].projects()[0].id.clone();
        let root = app.workspaces()[0].roots_of(&project)[0].id.clone();
        app.activate_project("alpha", &project);
        app.focus_group("projects");

        // Files: the root, then notes, then the unchanged file.
        app.select_row(Key::Root("alpha".into(), project.clone(), root.clone()));
        press(&mut app, &commands, KeyCode::Right, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the root listed", |app| screen(app).contains("▸ notes")).await;
        app.select_row(Key::Folder("alpha".into(), project.clone(), root.clone(), vec!["notes".into()]));
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "notes listed", |app| screen(app).contains("· ideas.md")).await;
        app.select_row(Key::File(
            "alpha".into(),
            project.clone(),
            root.clone(),
            vec!["notes".into(), "ideas.md".into()],
        ));
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the unchanged file", |app| {
            screen(app).contains("An unchanged idea.")
        })
        .await;
        let file = Resource::File { workspace: "alpha".into(), path: ideas.clone() };
        let tab = app.panels().find(&file).expect("its tab");
        app.close_tab(tab);

        // Find file: the same file by name, from the daemon's index.
        app.focus_group("projects");
        invoke(&mut app, &commands, Cmd::FindFile, Target::none());
        // A query no temporary root's path also matches (macOS's has the
        // letters of `ideas` in order), and the match selected, as Enter
        // opens the selected choice.
        typed(&mut app, &commands, "ideas.md");
        drive(&mut app, &mut updates, &commands, "the name match", |app| match app.overlay() {
            Some(Overlay::Picker(picker, _)) => {
                picker.labels().first() == Some(&"notes/ideas.md")
                    && picker.current().is_some_and(|choice| choice.label == "notes/ideas.md")
            }
            _ => false,
        })
        .await;
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the file from Find file", |app| {
            screen(app).contains("An unchanged idea.")
        })
        .await;

        // New file here: a `..` is refused, nothing sent.
        let at_root = Target {
            item: Item::Root { workspace: "alpha".into(), project: project.clone(), root: root.clone() },
            tab: None,
            group: None,
        };
        invoke(&mut app, &commands, Cmd::NewFileHere, at_root.clone());
        typed(&mut app, &commands, "../escape.md");
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        match app.overlay() {
            Some(Overlay::Prompt(prompt)) => {
                assert!(prompt.reason.as_deref().is_some_and(|why| why.contains("no `.` or `..`")), "{prompt:?}");
            }
            other => panic!("the refusal: {other:?}"),
        }
        press(&mut app, &commands, KeyCode::Esc, KeyModifiers::NONE);

        // A name in new folders: its first save makes them, then the file.
        invoke(&mut app, &commands, Cmd::NewFileHere, at_root.clone());
        typed(&mut app, &commands, "drafts/new/plan.md");
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        let plan = repo.join("drafts").join("new").join("plan.md");
        let plan_key = ("alpha".to_string(), shown(&plan));
        drive(&mut app, &mut updates, &commands, "the draft in new folders", |app| {
            app.docs().get(&plan_key).is_some_and(|doc| doc.new_file)
        })
        .await;
        assert!(!repo.join("drafts").exists(), "nothing made before Save");
        typed(&mut app, &commands, "# Plan\n");
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        drive(&mut app, &mut updates, &commands, "the folders and the file", |app| {
            app.docs()[&plan_key].state == State::Following
        })
        .await;
        assert_eq!(std::fs::read_to_string(&plan).unwrap(), "# Plan\n");
        let file = Resource::File { workspace: "alpha".into(), path: plan_key.1.clone() };
        let tab = app.panels().find(&file).expect("its tab");
        app.close_tab(tab);

        // The draft, created on its first save and replaced on the next.
        invoke(&mut app, &commands, Cmd::NewFileHere, at_root.clone());
        typed(&mut app, &commands, "spec.md");
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the draft", |app| {
            app.docs().get(&spec_key).is_some_and(|doc| doc.new_file)
        })
        .await;
        assert!(!spec.exists(), "nothing written before Save");
        typed(&mut app, &commands, "# Spec\n\nA draft for an agent.\n");
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        drive(&mut app, &mut updates, &commands, "the create", |app| app.docs()[&spec_key].state == State::Following)
            .await;
        assert_eq!(std::fs::read_to_string(&spec).unwrap(), "# Spec\n\nA draft for an agent.\n");
        assert!(!app.docs()[&spec_key].new_file);
        typed(&mut app, &commands, "Questions below.\n");
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        drive(&mut app, &mut updates, &commands, "the replace", |app| app.docs()[&spec_key].state == State::Following)
            .await;
        let saved = "# Spec\n\nA draft for an agent.\nQuestions below.\n";
        assert_eq!(std::fs::read_to_string(&spec).unwrap(), saved);
        // The root's listing shows it.
        app.focus_group("projects");
        drive(&mut app, &mut updates, &commands, "the new file listed", |app| screen(app).contains("· spec.md")).await;

        // A second create of the same name conflicts; the file is unchanged.
        let file = Resource::File { workspace: "alpha".into(), path: spec_path.clone() };
        let tab = app.panels().find(&file).expect("its tab");
        app.close_tab(tab);
        invoke(&mut app, &commands, Cmd::NewFileHere, at_root);
        typed(&mut app, &commands, "spec.md");
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the second draft", |app| {
            app.docs().get(&spec_key).is_some_and(|doc| doc.new_file)
        })
        .await;
        assert!(app.notice().unwrap_or_default().contains("already exists"), "{:?}", app.notice());
        typed(&mut app, &commands, "Another draft.\n");
        press(&mut app, &commands, KeyCode::Char('s'), KeyModifiers::CONTROL);
        // The name in use is looked at, then a dialog offers another name
        // or Replace (020 Phase 09), in place of Review.
        drive(&mut app, &mut updates, &commands, "the conflict dialog", |app| {
            matches!(app.overlay(), Some(Overlay::SaveAs(_)))
        })
        .await;
        assert_eq!(std::fs::read_to_string(&spec).unwrap(), saved, "never overwritten");
        let doc = &app.docs()[&spec_key];
        assert_eq!(doc.state, State::Editing);
        assert_eq!(doc.text().unwrap().as_ref(), "Another draft.\n", "the draft is kept");
        let dialog = screen(&mut app);
        assert!(dialog.contains("spec.md already exists at") && dialog.contains("Another name…"), "{dialog}");
        // Replace saves over the file at the revision it has now.
        press(&mut app, &commands, KeyCode::Char('r'), KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the replace", |app| app.docs()[&spec_key].state == State::Following)
            .await;
        assert_eq!(std::fs::read_to_string(&spec).unwrap(), "Another draft.\n");
        assert!(!app.docs()[&spec_key].new_file);
        drop(commands);
    });
}

/// File commands as jobs against two daemons: alpha on the local route and
/// beta on a pinned WSS route, as the sandbox runs them. Rename and Move
/// to… carry the open document along; an entry in the way offers Replace;
/// Copy to… beta carries a folder between the daemons, and a cancelled one
/// stops with the source untouched; Move to Trash marks the open document
/// Deleted on host and Save restores it.
#[test]
fn file_commands_run_against_two_daemons_and_open_documents_follow() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use scry::tui::app::Overlay;
    use scry::tui::commands::{Cmd, Item, Target};
    use scry::tui::entries::Stage;
    use scry::tui::panels::Resource;

    struct Ui<'a> {
        commands: &'a [UnboundedSender<LinkCommand>],
        jobs: &'a Jobs,
    }
    impl Ui<'_> {
        fn press(&self, app: &mut App, code: KeyCode) {
            let effects = app.key(KeyEvent::new(code, KeyModifiers::NONE));
            perform_with(app, self.commands, Some(self.jobs), effects);
        }
        fn name(&self, app: &mut App, name: &str) {
            for _ in 0..40 {
                self.press(app, KeyCode::Backspace);
            }
            for c in name.chars() {
                self.press(app, KeyCode::Char(c));
            }
        }
        fn invoke(&self, app: &mut App, cmd: Cmd, target: Target) {
            let effects = app.invoke(cmd, target);
            perform_with(app, self.commands, Some(self.jobs), effects);
        }
    }

    let alpha = World::new();
    let beta = World::new();
    let _alpha_daemon = serve(&alpha, settings());
    let _beta_daemon = serve(&beta, settings());
    let (alpha_secret, beta_secret) = (alpha.mint(), beta.mint());
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(repo.join("notes")).unwrap();
    std::fs::create_dir_all(repo.join("docs")).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    std::fs::write(repo.join("notes").join("a.md"), "# A\n").unwrap();
    std::fs::write(repo.join("notes").join("more.md"), "# More\n").unwrap();
    std::fs::write(repo.join("docs").join("b.md"), "in the way\n").unwrap();
    project(&alpha, &alpha_secret, "atlas", &repo);
    let beacon = beta.root.join("beacon");
    std::fs::create_dir_all(&beacon).unwrap();
    let beacon = std::fs::canonicalize(&beacon).unwrap();
    project(&beta, &beta_secret, "beacon", &beacon);

    let alpha_workspace = alpha.descriptor().workspace_id;
    let descriptor = beta.descriptor();
    let dialers = vec![
        Dialer {
            name: "alpha".into(),
            profile: Profile { route: Route::Local, workspace_id: alpha_workspace.clone(), trust: None },
            config: Ok(config(alpha_workspace.clone(), alpha_secret)),
            daemon: alpha.paths.clone(),
            pending: Some(alpha.client.join("state")),
            starts: false,
        },
        Dialer {
            name: "beta".into(),
            profile: Profile {
                route: Route::Wss { url: descriptor.url.clone() },
                workspace_id: descriptor.workspace_id.clone(),
                trust: Some(Trust::Pin { spki_sha256: descriptor.spki_sha256 }),
            },
            config: Ok(config(descriptor.workspace_id.clone(), beta_secret)),
            daemon: alpha.paths.clone(),
            pending: None,
            starts: false,
        },
    ];
    let workspaces = vec![
        Workspace::new("alpha", alpha_workspace, true),
        Workspace::new("beta", descriptor.workspace_id.clone(), false).with_route(RouteKind::Wss),
    ];
    let mut app = App::new(workspaces, GlyphSet::Unicode, BTreeMap::default(), false, false);
    let shown = |path: &Path| path.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, jobs, mut updates) = scry::tui::start(dialers);
        let ui = Ui { commands: &commands, jobs: &jobs };
        let io = (&commands[..], Some(&jobs));
        until(&mut app, &mut updates, "both projects", |app| {
            app.workspaces().iter().all(|space| space.live() && !space.projects().is_empty())
        })
        .await;
        let project = app.workspaces()[0].projects()[0].id.clone();
        let root = app.workspaces()[0].roots_of(&project)[0].id.clone();
        app.activate_project("alpha", &project);
        let entry = |segments: &[&str], folder: bool| Target {
            item: Item::Entry {
                workspace: "alpha".into(),
                project: project.clone(),
                root: root.clone(),
                segments: segments.iter().map(|name| (*name).to_string()).collect(),
                folder,
            },
            tab: None,
            group: None,
        };
        let key = |path: &Path| ("alpha".to_string(), shown(path));

        // An open document, then Rename: the file and its tab move.
        let a = repo.join("notes").join("a.md");
        app.open_document(Resource::File { workspace: "alpha".into(), path: shown(&a) }, None);
        drive_with(&mut app, &mut updates, io, "a.md read", |app| {
            app.docs().get(&key(&a)).is_some_and(|doc| doc.content.is_some())
        })
        .await;
        ui.invoke(&mut app, Cmd::Rename, entry(&["notes", "a.md"], false));
        ui.name(&mut app, "b.md");
        ui.press(&mut app, KeyCode::Enter);
        let b = repo.join("notes").join("b.md");
        drive_with(&mut app, &mut updates, io, "the rename", |app| {
            app.docs().get(&key(&b)).is_some_and(|doc| doc.content.is_some() && !doc.deleted)
        })
        .await;
        assert!(!a.exists() && std::fs::read_to_string(&b).unwrap() == "# A\n");
        assert!(app.docs().get(&key(&a)).is_none());
        assert!(app.panels().find(&Resource::File { workspace: "alpha".into(), path: shown(&b) }).is_some());

        // Move to… docs, where b.md is in the way: Replace sends it to Trash.
        ui.invoke(&mut app, Cmd::MoveTo, entry(&["notes", "b.md"], false));
        ui.press(&mut app, KeyCode::Left);
        drive_with(&mut app, &mut updates, io, "the root listed in the browser", |app| screen(app).contains("▸ docs"))
            .await;
        ui.press(&mut app, KeyCode::Down);
        ui.press(&mut app, KeyCode::Enter);
        ui.press(&mut app, KeyCode::Enter);
        drive_with(&mut app, &mut updates, io, "the conflict", |app| {
            matches!(app.overlay(), Some(Overlay::Entry(dialog)) if matches!(dialog.stage, Stage::Conflict { .. }))
        })
        .await;
        assert!(screen(&mut app).contains("Name in use"));
        assert!(b.exists(), "nothing changed");
        ui.press(&mut app, KeyCode::Char('r'));
        let moved = repo.join("docs").join("b.md");
        drive_with(&mut app, &mut updates, io, "the replacing move", |app| {
            app.docs().get(&key(&moved)).is_some_and(|doc| doc.content.is_some())
        })
        .await;
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "# A\n");
        assert!(!b.exists());
        let trash = alpha.paths.test_trash.clone().unwrap();
        let trashed = |dir: &Path| std::fs::read_dir(dir).map_or(0, Iterator::count);
        assert!(trashed(&trash) > 0, "what was in the way went to the test Trash");

        // Copy to… beta: the folder is carried between the daemons.
        ui.invoke(&mut app, Cmd::CopyTo, entry(&["notes"], true));
        for _ in 0..3 {
            ui.press(&mut app, KeyCode::Left);
        }
        ui.press(&mut app, KeyCode::Down);
        for _ in 0..3 {
            ui.press(&mut app, KeyCode::Enter);
        }
        assert!(screen(&mut app).contains("To: beta › beacon"), "{}", screen(&mut app));
        ui.press(&mut app, KeyCode::Enter);
        drive_with(&mut app, &mut updates, io, "the copy to beta", |app| {
            app.notice().unwrap_or_default().starts_with("Copied notes")
        })
        .await;
        assert_eq!(std::fs::read_to_string(beacon.join("notes").join("more.md")).unwrap(), "# More\n");
        assert!(repo.join("notes").join("more.md").exists(), "a copy keeps its source");

        // Again under another name, cancelled at once: it stops, the source untouched.
        ui.invoke(&mut app, Cmd::CopyTo, entry(&["notes"], true));
        for _ in 0..3 {
            ui.press(&mut app, KeyCode::Left);
        }
        ui.press(&mut app, KeyCode::Down);
        for _ in 0..3 {
            ui.press(&mut app, KeyCode::Enter);
        }
        ui.name(&mut app, "notes2");
        ui.press(&mut app, KeyCode::Enter);
        assert!(matches!(app.overlay(), Some(Overlay::Progress { .. })), "{:?}", app.overlay());
        ui.press(&mut app, KeyCode::Char('c'));
        drive_with(&mut app, &mut updates, io, "the stop", |app| {
            app.notice().unwrap_or_default().contains("stopped; the source is untouched")
        })
        .await;
        assert!(app.overlay().is_none());
        assert!(repo.join("notes").join("more.md").exists());

        // Move to Trash with the document open: Deleted on host, then Save restores it.
        ui.invoke(&mut app, Cmd::MoveToTrash, entry(&["docs", "b.md"], false));
        assert!(screen(&mut app).contains("Move file b.md to Trash?"));
        ui.press(&mut app, KeyCode::Enter);
        drive_with(&mut app, &mut updates, io, "the trash", |app| app.docs()[&key(&moved)].deleted).await;
        assert!(!moved.exists());
        assert!(
            app.notice().unwrap_or_default().contains("to Trash")
                || app.notice().unwrap_or_default().contains("deleted on its host")
        );
        let effects = app.key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        perform_with(&mut app, &commands, Some(&jobs), effects);
        drive_with(&mut app, &mut updates, io, "the restore", |app| !app.docs()[&key(&moved)].deleted).await;
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "# A\n");

        // New folder, with a missing folder above it.
        ui.invoke(&mut app, Cmd::NewFolder, entry(&["docs"], true));
        ui.name(&mut app, "x/y");
        ui.press(&mut app, KeyCode::Enter);
        drive_with(&mut app, &mut updates, io, "the folders", |app| {
            app.notice().unwrap_or_default().starts_with("Made folder")
        })
        .await;
        assert!(repo.join("docs").join("x").join("y").is_dir());
        drop(commands);
    });
}

// ----- `scry tui` end to end ---------------------------------------------
//
// The built `scry tui` in a terminal session of a temporary `scryned`, read
// as the daemon's screen rows and driven with keys, pastes, the mouse and
// resizes, against the sandbox's two workspaces.

/// A command line whose output, `one-two`, is not in its own text.
const ECHO: &str = if cfg!(windows) { "echo one^-two\r" } else { "echo one''-two\r" };

/// Whether a row shows `one-two` alone, as [`ECHO`]'s output, inside a
/// panel's border or not.
fn echoed(shot: &Shot) -> bool {
    shot.lines().iter().any(|line| line.trim_matches(|c: char| c == '┃' || c == '│' || c.is_whitespace()) == "one-two")
}

#[test]
fn the_first_screen_shows_both_workspaces_and_their_projects() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    let shot = tty.wait_until("both projects' changed files", |shot| {
        let row = |name: &str| shot.lines().into_iter().find(|line| line.contains(name)).unwrap_or_default();
        row("▸ ◇ atlas").contains("± 3") && row("▸ ◇ beacon").contains("± 3")
    });
    let (_, alpha) = shot.locate("▣ alpha");
    assert!(shot.line(alpha).contains("›▣ alpha") && shot.line(alpha).contains("local ●"), "{}", shot.text());
    let (col, row) = shot.locate("alpha");
    let selected = shot.run_at(col, row).and_then(|run| run.flags).unwrap_or_default();
    assert_ne!(selected & flags::INVERSE, 0, "the selected row is reversed: {selected}");
    for shown in
        ["▸ ◇ notes", "▣ beta", "wss ●", " Projects ", "Focus mode ◉", "You’re all caught up.", "Documents is empty."]
    {
        assert!(shot.contains(shown), "{shown:?} is shown:\n{}", shot.text());
    }
    // No boxes: Projects' focused edges are heavy, on the divider beside it.
    let (_, projects) = shot.locate(" Projects ");
    assert!(shot.line(projects).contains("Focus mode ◉ ┃"), "{}", shot.text());
    assert!(!shot.contains("▶") && !shot.contains("┏"), "{}", shot.text());
    assert!(shot.has_at(1, 31, "Input → Projects navigator"), "{}", shot.line(31));
    assert!(shot.has_at(104, 31, "Ctrl+P  Palette"), "{}", shot.line(31));
    let modes = &shot.screen.modes;
    assert_eq!(shot.screen.active, ScreenName::Alternate);
    assert_eq!((modes.mouse, modes.mouse_encoding, modes.bracketed_paste), (Mouse::Any, MouseEncoding::Sgr, true));
}

#[test]
fn ctrl_p_opens_the_palette_which_filters_and_runs_a_command() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.key(Key::Ctrl('p'));
    tty.wait_for("Search: >");
    let shot = tty.wait_for("› Find file");
    assert!(shot.contains("Target: alpha") && shot.key_after("  Save") == "Ctrl+K f s · Ctrl+S", "{}", shot.text());
    assert!(!shot.contains("select an open document first"), "a reason is the status line's:\n{}", shot.text());
    tty.type_text("layout");
    tty.wait_for("Search: >layout");
    // Layout… (019) ranks first, Switch layout… after it.
    tty.wait_for("› Layout…");
    tty.wait_for("  Switch layout…");
    tty.key(Key::Down);
    tty.wait_for("› Switch layout…");
    tty.key(Key::Enter);
    tty.wait_for("Named layouts");
    tty.wait_for("› Documents centered  documents-centered · current");
    tty.keys(&[Key::Down, Key::Enter]);
    tty.wait_gone("Named layouts");

    // The status line's button opens it too, and the layout chosen is current.
    tty.click(tty.shot().locate("Ctrl+P  Palette"));
    tty.wait_for("Search: >");
    tty.type_text("switch layout");
    tty.wait_for("› Switch layout");
    tty.key(Key::Enter);
    tty.wait_for("Agents centered  agents-centered · current");
    tty.key(Key::Esc);
    tty.wait_gone("Named layouts");
    tty.wait_gone("Search:");
}

#[test]
fn ctrl_k_opens_the_command_menu_whose_letters_reach_commands() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.key(Key::Ctrl('k'));
    tty.wait_for("Input → Ctrl+K menu");
    // The menu and its hints come after a moment; each row is its label
    // and its key.
    let shot = tty.wait_for("Projects and workspaces");
    assert!(shot.line(31).contains("Arrows: move focus"), "the hints are the status line's:\n{}", shot.text());
    let rows = [("Command palette", "/"), ("Files", "f"), ("Edit", "e"), ("Agents and shells", "a")];
    for (label, key) in rows.into_iter().chain([("Views and layout", "w"), ("Help", "?")]) {
        assert_eq!(shot.key_after(&format!(" {label}")), key, "{label:?} is listed:\n{}", shot.text());
    }
    tty.key(Key::Char('w'));
    tty.wait_for("Ctrl+K w Views and layout");
    let shot = tty.wait_for(" Switch layout…");
    assert_eq!(shot.key_after(" Switch layout…"), "l", "{}", shot.text());
    tty.key(Key::Char('l'));
    tty.wait_for("Named layouts");
    tty.key(Key::Esc);
    tty.wait_gone("Named layouts");

    // Enter browses the menu, from the palette's row down.
    tty.keys(&[Key::Ctrl('k'), Key::Enter]);
    tty.wait_for("   Every command, by name");
    tty.key(Key::Esc);
    tty.wait_for("Input → Projects navigator");
}

#[test]
fn a_right_click_selects_the_row_and_opens_its_context_menu() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    let before = tty.shot();
    let atlas = before.locate("atlas");
    tty.right_click(atlas);
    let shot = tty.wait_for("Input → Context actions · target alpha › atlas");
    for item in ["alpha › atlas", "Activate project", "New file here", "New shell here", "More…"] {
        assert!(shot.contains(item), "{item:?} is offered:\n{}", shot.text());
    }
    assert!(shot.line(atlas.1).starts_with('›'), "the row clicked is selected:\n{}", shot.text());
    // Show changes is one of the project's commands under More….
    tty.click(tty.menu_entry(&before, "More…"));
    tty.wait_for("Commands › Project");
    tty.type_text("show changes");
    tty.wait_for("› Show changes");
    tty.key(Key::Enter);
    // Files holds the changes: Show changes selects its filter bar, on Changed.
    let shot = tty.wait_for("›    All │ Changed");
    assert!(shot.contains("▾ ◇ atlas"), "atlas is active:\n{}", shot.text());
}

#[test]
fn a_file_opens_and_typed_and_pasted_edits_save_to_disk() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    atlas_files(&tty);
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    tty.wait_for("· README.md ×");
    tty.wait_for("≡ Source │ ± Diff    Following file");
    tty.wait_for("A fixture repository for the Scry TUI");

    // The wheel scrolls Edit; the pointer over a segment names it.
    tty.wheel(tty.shot().locate("Following file"), -3);
    tty.wait_gone("A fixture repository for the Scry TUI");
    tty.hover(tty.shot().locate("Diff    Following"));
    tty.wait_for("Click: show Diff");

    // Source keeps the line at the top; typing goes to the cursor, still
    // at the start.
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    tty.wait_for("16 ## Flow");
    tty.type_text("Typed here. ");
    tty.wait_for(" 1 Typed here. # Atlas");
    tty.paste("Pasted line one\nline two\n");
    tty.wait_for(" 2 line two");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Saved README.md");
    let saved = std::fs::read_to_string(sandbox.alpha.work.join("atlas").join("README.md")).unwrap();
    // In the file's own line breaks: a Windows checkout's fixture has CR LF.
    let newline = if saved.contains("\r\n") { "\r\n" } else { "\n" };
    let start = format!("Typed here. Pasted line one{newline}line two{newline}# Atlas{newline}");
    assert!(saved.starts_with(&start), "{saved:?}");

    // A tab dragged onto another group moves there; Documents, left with
    // no tab, joins Terminals (019).
    let tab = tab_at(&tty.shot(), "README.md");
    let agents = tty.shot().locate("Agents is empty.");
    tty.drag(tab, &[(tab.0 + 4, tab.1 + 3), (agents.0 + 4, agents.1 + 6)]);
    let shot = tty.wait_gone("Agents is empty.");
    // Agents' strip, right of Terminals', holds it.
    let strips = shot.line(tab_at(&shot, "README.md").1);
    let order = ["Terminals", "README.md", "Agents"].map(|text| strips.find(text));
    assert!(order[0] < order[1] && order[1] < order[2], "{}", shot.text());
    assert!(!shot.line(0).contains("Documents"), "Documents joined Terminals:\n{}", shot.text());
}

#[test]
fn a_shell_starts_in_a_panel_and_takes_what_is_typed() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('t')]);
    tty.wait_for("Shell · atlas");
    tty.wait_for("control free");
    tty.wait_for("Input → shell Shell · atlas");
    tty.type_text(ECHO);
    tty.wait_until("the shell's output, one-two", echoed);
    tty.wait_for("control yours");
}

#[test]
fn a_resize_redraws_at_each_size_collapsing_when_narrow() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.resize(100, 30);
    tty.wait_for_at((84, 29), "Ctrl+P  Palette");
    tty.wait_for_at((1, 29), "Input → Projects navigator");
    tty.resize(70, 30);
    // The focused group never hides.
    let shot = tty.wait_for("Compact: Agents hidden");
    assert!(shot.contains(" Projects ") && !shot.contains("Agents is empty."), "{}", shot.text());
    tty.resize(18, 5);
    let shot = tty.wait_for("18×5");
    assert!(shot.contains("Terminal too") && shot.contains("needs 20×6"), "{}", shot.text());
    tty.resize(120, 32);
    tty.wait_for_at((104, 31), "Ctrl+P  Palette");
    tty.wait_until("atlas's changed files", |shot| nav_row(shot, "▸ ◇ atlas").ends_with("± 3"));
    assert!(tty.screens() >= 5, "each resize attached again: {}", tty.screens());
}

#[test]
fn quitting_gives_the_shell_its_screen_back_with_mouse_reporting_off() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.key(Key::Ctrl('q'));
    let shot = tty.wait_until("the shell's own screen", |shot| shot.screen.active == ScreenName::Primary);
    let modes = &shot.screen.modes;
    assert_eq!((modes.mouse, modes.mouse_encoding), (Mouse::Off, MouseEncoding::Legacy), "{modes:?}");
    assert!(!modes.bracketed_paste && shot.screen.cursor.visible, "{:?}", shot.screen);
    // The daemon keeps no kitty keyboard flags, so their pop cannot be read
    // from the screen; it says so.
    assert!(tty.limitations().iter().any(|limitation| limitation == "kitty-keyboard"), "{:?}", tty.limitations());
    tty.type_text(ECHO);
    tty.wait_until("the shell's output, one-two", echoed);
    assert!(!tty.exited());
}

// ----- 014's observations, end to end ---------------------------------------
//
// Spec 014 Phase 08 listed what a developer would watch in a real terminal.
// These are the ones a test can watch: each names its observation.

/// Bytes a terminal sends for keys `Key` has no name for.
mod bytes {
    /// Shift+F10, as xterm sends it.
    pub const SHIFT_F10: &[u8] = b"\x1b[21;2~";
    /// Shift+PageUp, as xterm sends it.
    pub const SHIFT_PAGE_UP: &[u8] = b"\x1b[5;2~";
    /// Ctrl+Home, as xterm sends it.
    pub const CTRL_HOME: &[u8] = b"\x1b[1;5H";
    /// Ctrl+Shift+P and Ctrl+Shift+Z in the kitty keyboard protocol's
    /// disambiguated form, as a terminal that took the TUI's push sends them.
    #[cfg(unix)]
    pub const CTRL_SHIFT_P: &[u8] = b"\x1b[112;6u";
    #[cfg(unix)]
    pub const CTRL_SHIFT_Z: &[u8] = b"\x1b[122;6u";
    /// The same keys as a terminal sends them through `ConPTY`, which reads no
    /// kitty sequences: win32-input-mode key records, down then up, of the
    /// virtual key, scan code, character (Ctrl's control byte) and Shift
    /// and left Ctrl held (`ESC [ Vk ; Sc ; Uc ; Kd ; Cs ; Rc _`).
    #[cfg(windows)]
    pub const CTRL_SHIFT_P: &[u8] = b"\x1b[80;25;16;1;24;1_\x1b[80;25;16;0;24;1_";
    #[cfg(windows)]
    pub const CTRL_SHIFT_Z: &[u8] = b"\x1b[90;44;26;1;24;1_\x1b[90;44;26;0;24;1_";
    /// Esc where a test also sends those key records: once `ConPTY` has read
    /// one, it waits for a lone ESC byte to start a sequence, so Esc too is
    /// sent as a record, as a terminal in that mode sends every key.
    #[cfg(unix)]
    pub const ESC: &[u8] = b"\x1b";
    #[cfg(windows)]
    pub const ESC: &[u8] = b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_";
}

/// 017 Phase 09, spec acceptance 4: hovering a tab lights it in
/// `tab.hover` and names it in the status line.
#[test]
fn hovering_a_tab_changes_its_style_and_names_it() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    // Kept, so TODO.md opens beside it rather than in its place.
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('k')]);
    tty.click(tty.wait_for("· TODO.md").locate("TODO.md"));
    tty.key(Key::Enter);
    tty.wait_for("· TODO.md ×");
    let tab = tab_at(&tty.shot(), "README.md ×");
    let before = tty.shot().run_at(tab.0, tab.1).and_then(|run| run.bg);
    assert_ne!(before, Some(Color::Index(8)), "{}", tty.shot().text());
    tty.hover(tab);
    let shot = tty.wait_for("README.md: click to show, drag to move");
    assert_eq!(shot.run_at(tab.0, tab.1).and_then(|run| run.bg), Some(Color::Index(8)), "terminal's tab.hover");
    // Off it, it is as it was.
    tty.hover((tab.0, tab.1 + 4));
    let shot = tty.wait_gone("README.md: click to show");
    assert_eq!(shot.run_at(tab.0, tab.1).and_then(|run| run.bg), before);
}

/// Opens atlas's `README.md` from Changes as the walkthrough does, and
/// waits for its Preview.
/// From 014's observations, end to end: New file here refuses a `..`,
/// makes the new folders in a name on its first save, and a second create
/// of the name conflicts, writes nothing and offers Replace or Another
/// name… (020 Phase 09), whose name step saves the draft beside it.
#[test]
fn new_file_here_makes_new_folders_refuses_dotdot_and_a_create_conflict_offers_another_name() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('h')]);
    tty.wait_for("New file here");
    tty.type_text("../x.md");
    tty.key(Key::Enter);
    tty.wait_for("no `.` or `..` parts");
    tty.key(Key::Esc);

    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('h')]);
    tty.wait_for("Save makes any that are missing");
    tty.type_text("drafts/new/plan.md");
    tty.key(Key::Enter);
    tty.wait_until("plan.md's tab", |shot| shot.line(0).contains("plan.md"));
    let plan = sandbox.alpha.work.join("atlas").join("drafts").join("new").join("plan.md");
    assert!(!plan.parent().unwrap().exists(), "nothing made before Save");
    tty.type_text("# Plan");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Created plan.md");
    assert_eq!(std::fs::read_to_string(&plan).unwrap(), "# Plan");

    // The same name again: the draft opens saying so, and its save conflicts.
    tty.key(Key::Ctrl('w'));
    tty.wait_until("plan.md's tab closed", |shot| !shot.line(0).contains("plan.md"));
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('h')]);
    tty.wait_for("Save makes any that are missing");
    tty.type_text("drafts/new/plan.md");
    tty.key(Key::Enter);
    tty.wait_until("plan.md's tab", |shot| shot.line(0).contains("plan.md"));
    tty.type_text("Mine");
    tty.key(Key::Ctrl('s'));
    let shot = tty.wait_for("Name in use");
    assert!(shot.contains("plan.md already exists at") && shot.contains("Replace"), "{}", shot.text());
    assert_eq!(std::fs::read_to_string(&plan).unwrap(), "# Plan", "never overwritten");
    tty.click(shot.locate("Another name… ]"));
    tty.wait_for("Name: plan.md▏");
    for _ in 0.."plan.md".len() {
        tty.key(Key::Backspace);
    }
    tty.type_text("mine.md");
    tty.key(Key::Enter);
    tty.wait_for("Saved plan.md as");
    assert_eq!(std::fs::read_to_string(plan.with_file_name("mine.md")).unwrap(), "Mine");
    assert_eq!(std::fs::read_to_string(&plan).unwrap(), "# Plan", "the file in the way is kept");
}

/// Draft recovery end to end: a draft typed in Source is committed while
/// `scry tui` runs; a second `scry tui` on the same client directory opens
/// documents read only and says why; `scry tui` killed mid-edit starts
/// again with the draft restored in Editing draft and the file untouched,
/// and Save writes it and releases the record.
#[test]
fn a_killed_tui_restores_its_draft_and_a_second_one_opens_documents_read_only() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    tty.wait_for(" 1 # Atlas");
    tty.type_text("Kept across a crash. ");
    tty.wait_for("Kept across a crash. ");
    sandbox.wait_for_draft("Kept across a crash. ");

    // A second instance, while the first runs, says why it is read only,
    // and its README.md tab, restored from the client state, is.
    let second = sandbox.alpha.scry(&["tui", "--snapshot", "240x32", "--glyphs", "unicode"], "");
    let shown = String::from_utf8_lossy(&second.stdout).into_owned();
    assert!(second.status.success(), "{shown}{}", String::from_utf8_lossy(&second.stderr));
    assert!(shown.contains("Read only here: another scry tui on this machine holds the drafts"), "{shown}");
    assert!(shown.contains("Following file · read only: another scry tui on this machine"), "{shown}");
    assert!(!shown.contains("Kept across a crash."), "the other's draft is not restored here:\n{shown}");

    sandbox.crash(&tty);
    drop(tty);
    let readme = sandbox.alpha.work.join("atlas").join("README.md");
    assert!(!std::fs::read_to_string(&readme).unwrap().contains("Kept across a crash."), "nothing saved by itself");
    // Wide enough for the document's whole state.
    let again = sandbox.started(200, 32);
    again.wait_for("Restored a draft from the last run: README.md");
    again.wait_for("Kept across a crash.");
    again.wait_for("Editing draft · restored from the last run");
    again.click(again.shot().locate("Kept across a crash."));
    again.key(Key::Ctrl('s'));
    again.wait_for("Saved README.md");
    assert!(std::fs::read_to_string(&readme).unwrap().contains("Kept across a crash. "));
    again.wait_until("the record released", |_| sandbox.draft_records().is_empty());
}

/// Activates atlas until its one folder's files are listed under Files.
fn atlas_files(tty: &scryne_integration_tests::Tty) {
    project_files(tty, "atlas");
}

/// Activates a project of one folder until that folder's files are listed
/// at the top of Files.
fn project_files(tty: &scryne_integration_tests::Tty, project: &str) {
    tty.click(tty.shot().locate(project));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.wait_for("README.md");
}

fn open_readme(tty: &scryne_integration_tests::Tty) {
    atlas_files(tty);
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    tty.wait_for("≡ Source │ ± Diff    Following file");
    tty.wait_for("A fixture repository for the Scry TUI");
}

/// Starts a Shell in atlas, focused, and waits for its prompt to take input.
fn shell_in_atlas(tty: &scryne_integration_tests::Tty) {
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('t')]);
    tty.wait_for("Input → shell Shell · atlas");
    tty.wait_for("control free");
}

/// The left column's panels, Attention and Projects, as one line: each
/// row's text left of the divider, trimmed, joined with spaces; the
/// divider between them left out.
fn left_column(shot: &Shot) -> String {
    let lines = shot.lines();
    // Box-drawing characters but the horizontal lines.
    let divider = |c: &char| ('│'..='\u{257f}').contains(c);
    let rows = lines.iter().map(|line| {
        let inside: String = line.chars().take_while(|c| !divider(c)).collect();
        inside.trim().to_string()
    });
    rows.filter(|row| !row.is_empty() && !row.chars().all(|c| matches!(c, '─' | '━'))).collect::<Vec<_>>().join(" ")
}

/// Where a tab named `name` starts: on the top row, where the tab strips
/// of the default layout's Documents and Agents are.
fn tab_at(shot: &Shot, name: &str) -> (u16, u16) {
    let (col, row) = shot.locate(name);
    assert_eq!(row, 0, "{name:?} is a tab on the top row:\n{}", shot.text());
    (col, row)
}

/// The navigator's row holding `needle`, as the left column shows it:
/// left of the divider, trimmed.
fn nav_row(shot: &Shot, needle: &str) -> String {
    nav_line(&shot.text(), needle)
}

/// Whether a row, inside a panel's border or not, shows exactly `text`.
fn row_is(shot: &Shot, text: &str) -> bool {
    shot.lines().iter().any(|line| line.trim_matches(|c: char| c == '┃' || c == '│' || c.is_whitespace()) == text)
}

/// 014 Phase 01, Scenario 8: stopping beta marks it, and only it, stale,
/// never zero; once beta is back, Ctrl+K p r on it reconnects.
#[test]
fn a_stopped_workspace_goes_stale_alone_and_ctrl_k_p_r_reconnects_it() {
    let mut sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.wait_until("beacon's changed files", |shot| nav_row(shot, "▸ ◇ beacon").ends_with("± 3"));
    let url = sandbox.beta.descriptor().url;
    let address = url.trim_start_matches("wss://").trim_end_matches("/rpc").to_string();
    drop(sandbox.daemons.remove(1));
    tty.wait_until("beta unreachable", |shot| nav_row(shot, "▣ beta").ends_with("wss ◌ stale ⊘"));
    // Its last counts stay, marked stale, never zero.
    // The reason, the OS's words, may wrap the countdown across rows.
    let shot = tty.wait_until("beacon's counts marked stale and a retry counting down", |shot| {
        nav_row(shot, "▸ ◇ beacon").ends_with("± 3 ◌") && left_column(shot).contains("· retry in")
    });
    assert!(nav_row(&shot, "▸ ◇ atlas").ends_with("± 3"), "alpha stays live:\n{}", shot.text());

    // Beta again, on the port its profile names.
    let settings =
        to_toml(&serde_json::json!({"listeners": [{"address": address}], "profileDetection": {"enabled": false},
        "profiles": {"shell": {"name": "Shell", "kind": "shell"}}}));
    std::fs::write(&sandbox.beta.paths.settings, settings).unwrap();
    sandbox.daemons.push(scryne_integration_tests::ChildDaemon::serve(&sandbox.beta));
    tty.click(tty.shot().locate("▣ beta"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('r')]);
    let shot = tty.wait_until("beta back", |shot| nav_row(shot, "▣ beta").ends_with("wss ●"));
    assert!(nav_row(&shot, "▸ ◇ beacon").ends_with("± 3") && !shot.contains("⊘"), "{}", shot.text());
}

/// 014 Phase 01, Scenarios 2.1 and 2.2: the first start asks for a glyph
/// set and records the choice in `tui.toml`; the next start asks nothing
/// and uses it; `--glyphs` overrides it for one run.
#[test]
fn the_first_start_glyph_check_is_recorded_and_glyphs_overrides_it_for_one_run() {
    let sandbox = Sandbox::new();
    let settings = sandbox.alpha.client.join("tui.toml");
    let first = sandbox.tui(120, 32, &[]);
    let shot = first.wait_for("Glyph check");
    assert!(shot.contains("Pick the row whose marks each fill one cell"), "{}", shot.text());
    assert!(shot.contains("Esc keeps nerd"), "{}", shot.text());
    first.keys(&[Key::Char('3'), Key::Enter]);
    first.wait_gone("Glyph check");
    let text = std::fs::read_to_string(&settings).expect("the choice is recorded");
    assert!(text.contains("glyphs = \"ascii\""), "{text}");
    atlas_files(&first);
    first.wait_for("- README.md");
    first.key(Key::Ctrl('q'));
    first.wait_until("the shell's own screen", |shot| shot.screen.active == ScreenName::Primary);

    // The next start asks nothing and draws ASCII.
    let again = sandbox.tui(120, 32, &[]);
    again.wait_for("beacon");
    atlas_files(&again);
    let shot = again.wait_for("- README.md");
    assert!(!shot.contains("Glyph check"), "{}", shot.text());
    again.key(Key::Ctrl('q'));
    again.wait_until("the shell's own screen", |shot| shot.screen.active == ScreenName::Primary);

    // `--glyphs unicode` for one run; the file keeps ASCII.
    let once = sandbox.started(120, 32);
    atlas_files(&once);
    once.wait_for("· README.md");
    assert!(std::fs::read_to_string(&settings).unwrap().contains("glyphs = \"ascii\""));
}

/// Whether any cell is drawn on the RGB background `rgb`.
fn on_background(shot: &Shot, (r, g, b): (u8, u8, u8)) -> bool {
    shot.rows().iter().flat_map(|row| &row.runs).any(|run| run.bg == Some(Color::Rgb(r, g, b)))
}

/// 017 Phase 05, spec acceptance 4's Theme part, with a user theme and a
/// broken one in the client's `themes/`: Theme… previews each theme as the
/// selection moves, Escape restores the theme in use, and Enter keeps the
/// choice in `tui.toml` across a restart.
#[test]
fn theme_previews_escape_restores_and_enter_persists_across_a_restart() {
    const TOKYO_NIGHT: (u8, u8, u8) = (0x1a, 0x1b, 0x26);
    const DUSK: (u8, u8, u8) = (0x01, 0x02, 0x03);
    let sandbox = Sandbox::new();
    let themes = sandbox.alpha.client.join("themes");
    std::fs::create_dir_all(&themes).unwrap();
    let dusk = "extends = \"tokyo-night\"\n[roles]\nsurface = { fg = \"#c0caf5\", bg = \"#010203\" }\n";
    std::fs::write(themes.join("dusk.toml"), dusk).unwrap();
    std::fs::write(themes.join("broken.toml"), "[roles]\nnope = {}\n").unwrap();
    // No truecolor and no `theme`: `terminal`, without RGB.
    let tty = sandbox.started(120, 32);
    let shot = tty.wait_for("themes/broken.toml line 2");
    assert!(shot.rgb().is_none(), "terminal draws no RGB at {:?}:\n{}", shot.rgb(), shot.text());
    let open = || {
        tty.key(Key::Ctrl('p'));
        tty.type_text("theme");
        tty.wait_for("› Theme…");
        tty.key(Key::Enter);
        tty.wait_for("Built-in and your themes");
    };
    open();
    let shot = tty.wait_for("› terminal  built-in · current");
    assert!(shot.contains("dusk  themes/dusk.toml") && shot.contains("broken  themes/broken.toml"), "{}", shot.text());
    tty.key(Key::Down);
    tty.wait_until("tokyo-night previewed", |shot| on_background(shot, TOKYO_NIGHT));
    tty.key(Key::Esc);
    tty.wait_gone("Built-in and your themes");
    tty.wait_until("terminal restored", |shot| shot.rgb().is_none());

    open();
    tty.type_text("dusk");
    tty.wait_until("dusk previewed", |shot| on_background(shot, DUSK));
    tty.key(Key::Enter);
    tty.wait_gone("Built-in and your themes");
    let settings = std::fs::read_to_string(sandbox.alpha.client.join("tui.toml")).unwrap();
    assert!(settings.contains("theme = \"dusk\""), "{settings}");
    tty.key(Key::Ctrl('q'));
    tty.wait_until("the shell's own screen", |shot| shot.screen.active == ScreenName::Primary);

    let again = sandbox.started(120, 32);
    again.wait_until("dusk kept", |shot| on_background(shot, DUSK));
}

/// 014 Phase 02, Scenario 3.5: quitting saves the layout, a tab's manual
/// placement and the tabs closed by hand; the next start restores them.
#[test]
fn a_restart_restores_the_layout_a_moved_tab_and_keeps_a_closed_tab_closed() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.key(Key::Ctrl('p'));
    tty.type_text("switch layout");
    tty.wait_for("› Switch layout");
    tty.key(Key::Enter);
    tty.wait_for("Named layouts");
    tty.type_text("documents centered");
    tty.wait_for("› Documents centered");
    tty.key(Key::Enter);
    tty.wait_gone("Named layouts");

    // README.md moved by hand to Agents; TODO.md opened, then closed.
    open_readme(&tty);
    let tab = tab_at(&tty.shot(), "README.md");
    let agents = tty.shot().locate("Agents is empty.");
    tty.drag(tab, &[(tab.0 + 4, tab.1 + 3), (agents.0 + 4, agents.1 + 6)]);
    // Documents, left with no tab, joins Terminals (019).
    tty.wait_gone("Agents is empty.");
    tty.click(tty.shot().locate("· TODO.md"));
    tty.key(Key::Enter);
    tty.wait_for("Untracked.");
    tty.key(Key::Ctrl('w'));
    tty.wait_gone("Untracked.");
    tty.key(Key::Ctrl('q'));
    tty.wait_until("the shell's own screen", |shot| shot.screen.active == ScreenName::Primary);

    // Wide enough for the document's whole state.
    let again = sandbox.started(200, 32);
    // Agents is narrower here, so the text wraps sooner.
    let shot = again.wait_for("A fixture repository for the Scry");
    let (_, row) = shot.locate("README.md");
    assert!(shot.line(row).contains("Agents"), "README.md is back in Agents:\n{}", shot.text());
    assert!(shot.contains("Terminals is empty.") && !shot.line(0).contains("TODO.md"), "{}", shot.text());
    assert!(!shot.line(0).contains("Documents"), "Documents stays joined:\n{}", shot.text());
    again.key(Key::Ctrl('p'));
    again.type_text("switch layout");
    again.wait_for("› Switch layout");
    again.key(Key::Enter);
    again.wait_for("Documents centered  documents-centered · current");
}

/// 014 Phase 02, Scenarios 3.2 and 3.4, and Phase 09's keyboard
/// disambiguation, as far as the TUI's side goes: F1, Ctrl+P, Ctrl+Shift+P
/// (disambiguated), Shift+F10, F6 and Ctrl+K reach their commands. Whether
/// a particular terminal sends these bytes is checked by hand.
#[test]
fn the_named_keys_reach_their_commands() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    let modes = tty.shot().screen.modes;
    let palette_keys = [
        ("F1", Key::F(1).bytes(&modes)),
        ("Ctrl+P", Key::Ctrl('p').bytes(&modes)),
        ("Ctrl+Shift+P", bytes::CTRL_SHIFT_P.to_vec()),
    ];
    for (name, key) in palette_keys {
        tty.write(&key);
        tty.wait_until(&format!("the palette from {name}"), |shot| shot.contains("Search: >"));
        tty.write(bytes::ESC);
        tty.wait_gone("Search: >");
    }
    tty.write(bytes::SHIFT_F10);
    tty.wait_for("Input → Context actions · target alpha");
    tty.write(bytes::ESC);
    tty.wait_for("Input → Projects navigator");
    tty.key(Key::F(6));
    let shot = tty.wait_gone("Input → Projects navigator");
    assert!(shot.contains("Input → "), "F6 moved focus to the next group:\n{}", shot.text());
    tty.key(Key::Ctrl('k'));
    tty.wait_for("Input → Ctrl+K menu");
}

/// 014 Phase 03, Scenario 4.2: in a focused terminal, Ctrl+C, F1 and
/// Ctrl+Q reach the program, Ctrl+K Ctrl+K passes one Ctrl+K through, and
/// Ctrl+K f q still quits.
#[cfg(unix)]
#[test]
fn a_focused_terminal_takes_ctrl_c_f1_and_ctrl_q_and_ctrl_k_twice_sends_one_ctrl_k() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    shell_in_atlas(&tty);
    tty.type_text("stty -ixon; cat -v\r");
    // After the prompt, `$ ` from dash and `sh-3.2$ ` from macOS's sh.
    tty.wait_until("cat started", |shot| {
        shot.lines().iter().any(|line| line.trim_end_matches(['┃', '│', ' ']).ends_with("$ stty -ixon; cat -v"))
    });
    tty.keys(&[Key::Ctrl('k'), Key::Ctrl('k'), Key::Enter]);
    tty.wait_until("one Ctrl+K, shown by cat -v", |shot| row_is(shot, "^K"));
    tty.keys(&[Key::F(1), Key::Enter]);
    tty.wait_until("F1, shown by cat -v", |shot| row_is(shot, "^[OP"));
    tty.keys(&[Key::Ctrl('q'), Key::Enter]);
    tty.wait_until("Ctrl+Q, shown by cat -v", |shot| row_is(shot, "^Q"));
    tty.key(Key::Ctrl('c'));
    tty.type_text(ECHO);
    let shot = tty.wait_until("the shell again, after Ctrl+C ended cat", echoed);
    assert!(shot.contains("Input → shell Shell · atlas"), "{}", shot.text());
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('q')]);
    tty.wait_until("the shell's own screen", |shot| shot.screen.active == ScreenName::Primary);
}

/// 014 Phase 03, Scenario 4.4: where the terminal would drop an OSC 52
/// copy (here GNU screen), the copy dialog shows the text, and the TUI lets
/// go of the mouse while it is open, so the terminal's own selection works.
#[test]
fn the_copy_dialog_lets_go_of_the_mouse_while_it_is_open() {
    let sandbox = Sandbox::new();
    let tty = sandbox.tui_with(120, 32, &["--glyphs", "unicode"], &[("STY", "1.scryne")]);
    // Both workspaces listed, so no row moves under the click.
    tty.wait_until("both workspaces' projects", |shot| {
        ["▸ ◇ atlas", "▸ ◇ notes", "▸ ◇ beacon"].iter().all(|name| shot.contains(name))
    });
    // A file of beta, a workspace on another machine as far as Scry knows.
    project_files(&tty, "beacon");
    let before = tty.wait_for("· README.md");
    tty.right_click(before.locate("README.md"));
    tty.click(tty.menu_entry(&before, "Copy path"));
    let shot = tty.wait_for("GNU screen does not pass OSC 52 copies on");
    assert!(shot.contains(&format!("beacon{}README.md", std::path::MAIN_SEPARATOR)), "{}", shot.text());
    assert_eq!(shot.screen.modes.mouse, Mouse::Off, "mouse reporting is off while the dialog is open");
    tty.key(Key::Esc);
    tty.wait_until("mouse reporting back on", |shot| shot.screen.modes.mouse == Mouse::Any);
}

/// 014 Phase 03, Scenario 4.2, and Phase 09's history view: Shift+PageUp
/// enters a terminal's history, Ctrl+Home reaches its first rows, which
/// the daemon sends as they are needed, typing goes live again, and the
/// wheel and Esc do the same.
#[test]
fn history_scrolls_back_to_the_first_rows_and_typing_or_esc_goes_live() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    shell_in_atlas(&tty);
    tty.type_text(if cfg!(windows) { "for /L %i in (1,1,3000) do @echo %i\r" } else { "seq 1 3000\r" });
    tty.wait_until("the last of 3000 lines", |shot| row_is(shot, "3000"));
    tty.write(bytes::SHIFT_PAGE_UP);
    tty.wait_for("History view");
    tty.write(bytes::CTRL_HOME);
    tty.wait_until("the first line, from the daemon's history", |shot| row_is(shot, "1") && row_is(shot, "2"));
    tty.type_text("x");
    let shot = tty.wait_gone("History view");
    assert!(!row_is(&shot, "1"), "typing went live:\n{}", shot.text());
    tty.key(Key::Backspace);
    let panel = tty.shot().locate("Shell · atlas");
    tty.wheel((panel.0, panel.1 + 5), 3);
    tty.wait_for("History view");
    tty.key(Key::Esc);
    tty.wait_gone("History view");
}

/// 014 Phase 05, Scenario 6.1, as far as the TUI's side goes: in Source,
/// Ctrl+Z undoes, Ctrl+Y and a disambiguated Ctrl+Shift+Z redo.
#[test]
fn undo_and_redo_keys_reach_source() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    tty.wait_for(" 1 # Atlas");
    tty.type_text("Typed here. ");
    tty.wait_for("Typed here. ");
    tty.key(Key::Ctrl('z'));
    tty.wait_gone("Typed here.");
    tty.key(Key::Ctrl('y'));
    tty.wait_for("Typed here. ");
    tty.key(Key::Ctrl('z'));
    tty.wait_gone("Typed here.");
    tty.write(bytes::CTRL_SHIFT_Z);
    tty.wait_for("Typed here. ");
}

/// 014 Phase 09, Scenarios 3.2 and 6.1: a right-click on a task in
/// Edit selects that block and focuses Documents before the menu opens;
/// Toggle checkbox acts on it, and the edit saves.
#[test]
fn a_right_click_on_a_task_in_edit_focuses_documents_and_toggles_that_task() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    let task = "Toggle this checkbox from Preview";
    // One notch at a time, each once Edit has drawn it and its pictures:
    // a picture that arrives late changes the rows below it.
    for _ in 0..40 {
        let shot = tty.wait_gone("rendering…");
        if shot.contains(task) {
            break;
        }
        tty.wheel(shot.locate("Following file"), -1);
        tty.wait_until("Edit to scroll", |now| now.text() != shot.text());
    }
    let at = tty.wait_gone("rendering…").locate(task);
    tty.click(tty.shot().locate("▣ alpha"));
    let before = tty.wait_for("Input → Projects navigator");
    tty.right_click(at);
    let shot = tty.wait_for("Toggle checkbox");
    assert!(shot.contains("Add comment"), "{}", shot.text());
    tty.click(tty.menu_entry(&before, "Toggle checkbox"));
    let shot = tty.wait_for("Input → document README.md · atlas");
    let (_, row) = shot.locate(task);
    assert!(shot.line(row).contains("- [x] Toggle"), "its line is open: {}", shot.text());
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Saved README.md");
    let saved = std::fs::read_to_string(sandbox.alpha.work.join("atlas").join("README.md")).unwrap();
    assert!(saved.contains("- [x] Toggle this checkbox from Preview"), "{saved}");
    assert!(saved.contains("- [ ] Open this file in Preview"), "only that task: {saved}");
}

/// Spec 024 Phase 01: a Markdown file's front matter is drawn as written,
/// and code, HTML and link addresses in a table stay in their cells.
#[test]
fn front_matter_and_a_tables_code_and_links_are_drawn_where_they_are_written() {
    let sandbox = Sandbox::new();
    let text = "---\ntitle: *Plan*\n---\n\n| Run | See |\n| --- | --- |\n| `cargo test` now | [docs](u.md) <b> |\n\nLast words.\n";
    std::fs::write(sandbox.alpha.work.join("atlas").join("README.md"), text).unwrap();
    let tty = sandbox.started(120, 32);
    atlas_files(&tty);
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    let shot = tty.wait_for("Last words.");
    let (_, title) = shot.locate("title: *Plan*");
    assert!(shot.line(title - 1).contains("---") && shot.line(title + 1).contains("---"), "{}", shot.text());
    assert!(shot.contains("cargo test now │ docs (u.md) <b>"), "{}", shot.text());
}

/// 014 Phase 09, Scenarios 3.2 and 6.4: Backspace past the palette's `>`
/// finds files by name; typing `>` again returns to commands.
#[test]
fn backspace_past_the_palettes_prompt_finds_files_and_a_typed_prompt_returns_to_commands() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("atlas"));
    // Find file searches the active project.
    tty.keys(&[Key::Ctrl('k'), Key::Char('p'), Key::Char('a')]);
    tty.wait_for("▾ ◇ atlas");
    tty.key(Key::Ctrl('p'));
    tty.wait_for("Search: >");
    tty.key(Key::Backspace);
    tty.wait_gone("Search: >");
    tty.type_text("design");
    tty.wait_for("docs/design.md");
    for _ in 0.."design".len() {
        tty.key(Key::Backspace);
    }
    tty.type_text(">");
    tty.wait_for("Search: >");
    tty.wait_for("Ctrl+K f o");
    tty.wait_gone("docs/design.md");
}

/// 014 Phase 09, Scenario 3.3: a shell's tab reads `Shell · atlas`, a
/// `cd` the shell does not report leaves it so, and once the shell reports
/// its folder with OSC 7, as shells do after each `cd`, the tab follows.
#[cfg(unix)]
#[test]
fn a_shells_tab_names_its_folder_and_an_unreported_cd_leaves_it() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    shell_in_atlas(&tty);
    tty.type_text("cd docs; basename \"$PWD\"\r");
    let shot = tty.wait_until("the shell in docs", |shot| row_is(shot, "docs"));
    assert!(shot.contains("Shell · atlas"), "{}", shot.text());
    // The report names this machine, as bash, zsh and fish do.
    tty.type_text("printf '\\033]7;file://%s%s\\a' \"$(uname -n)\" \"$PWD\"\r");
    tty.wait_for("Input → shell Shell · docs");
}

/// 014 Phase 07, Scenario 6.4: a folder of thousands of files lists its
/// first 2000 entries and says Find file reaches the rest, which it does.
#[test]
fn a_large_folder_lists_its_first_2000_entries_and_find_file_reaches_the_rest() {
    let sandbox = Sandbox::new();
    let many = sandbox.alpha.work.join("notes").join("many");
    std::fs::create_dir_all(&many).unwrap();
    for n in 0..2500 {
        std::fs::write(many.join(format!("entry-{n:04}.md")), "").unwrap();
    }
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("▸ ◇ notes"));
    tty.key(Key::Right);
    tty.click(tty.wait_for("▸ many").locate("many"));
    tty.key(Key::Right);
    tty.wait_for("entry-0000.md");
    tty.key(Key::End);
    // Cut at the column's width.
    tty.wait_for("500 more entries;");
    tty.key(Key::Ctrl('p'));
    tty.key(Key::Backspace);
    tty.type_text("entry-2499");
    tty.wait_for("many/entry-2499.md");
}

/// The column of the first divider character on a row, right of `from`.
fn divider_at(shot: &Shot, row: u16, from: u16) -> Option<u16> {
    let line = shot.line(row);
    let at = line.chars().skip(usize::from(from)).position(|c| ('│'..='\u{257f}').contains(&c))?;
    u16::try_from(at).ok().map(|at| at + from)
}

/// 017 Phase 08, spec acceptance 4's divider and drop-zone parts: a
/// divider dragged with the mouse resizes the groups beside it while it
/// moves; a tab held over another group draws the zone it would land in, a
/// box washed in `dropzone` over the group's content; released outside any
/// zone, the tab stays where it was.
#[test]
fn dragging_a_divider_resizes_and_a_held_tab_draws_its_drop_zone() {
    use scryne_integration_tests::{Button, Pointer};
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    let tab = tab_at(&tty.shot(), "README.md");
    let agents = tty.shot().locate("Agents is empty.");
    tty.pointer(Pointer::Press(Button::Left), tab);
    tty.pointer(Pointer::Drag(Button::Left), (tab.0 + 4, tab.1 + 3));
    tty.pointer(Pointer::Drag(Button::Left), (agents.0 + 4, agents.1 + 6));
    let shot = tty.wait_for("Drop: move to Agents");
    assert!(shot.has_at(agents.0, agents.1, "┌──"), "the zone's box over Agents' content:\n{}", shot.text());
    let wash = shot.run_at(agents.0 + 3, agents.1 + 3).and_then(|run| run.bg);
    assert_eq!(wash, Some(Color::Index(4)), "washed in terminal's dropzone, blue");
    // Off every group: no zone, and the release leaves the tab.
    tty.pointer(Pointer::Drag(Button::Left), (agents.0, 31));
    tty.wait_for("Drag onto a group to move the tab there");
    tty.wait_for_at(agents, "Agents is empty.");
    tty.pointer(Pointer::Release(Button::Left), (agents.0, 31));
    tty.wait_gone("Drag onto a group");
    assert_eq!(tab_at(&tty.shot(), "README.md"), tab, "{}", tty.shot().text());

    let (_, row) = tty.shot().locate("Focus mode");
    let x = divider_at(&tty.shot(), row, 0).expect("the divider right of Projects");
    tty.pointer(Pointer::Press(Button::Left), (x, row + 2));
    tty.pointer(Pointer::Drag(Button::Left), (x + 6, row + 2));
    tty.wait_until("the divider at the pointer", |shot| divider_at(shot, row, 0) == Some(x + 6));
    tty.wait_for("Resizing: release to keep the new sizes");
    tty.pointer(Pointer::Release(Button::Left), (x + 6, row + 2));
    tty.wait_gone("Resizing:");
    assert_eq!(divider_at(&tty.shot(), row, 0), Some(x + 6), "{}", tty.shot().text());
}

/// 017 Phase 10, spec acceptance 4's row and path parts: a navigator row
/// too long for its column ends in `…`, a Find file path too long for the
/// palette starts with `…` and keeps its end, and hovering either names it
/// whole in the status line (as selecting the Find file row does).
#[test]
fn long_rows_end_in_an_ellipsis_long_paths_keep_their_end_and_hover_names_them_whole() {
    let sandbox = Sandbox::new();
    let folder = "a-folder-whose-name-runs-far-past-the-projects-navigator";
    let path = format!("{folder}/second-level/third-level-of-nesting/a-target-file.md");
    let nested = sandbox.alpha.work.join("notes").join(&path);
    std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
    std::fs::write(&nested, "# Target\n").unwrap();
    // Wide enough for the status line to hold the whole path beside the
    // sandbox's long breadcrumb.
    let tty = sandbox.started(250, 40);
    tty.click(tty.shot().locate("▸ ◇ notes"));
    tty.key(Key::Right);
    let shot = tty.wait_for("▸ a-folder-whose-name");
    let at = shot.locate("▸ a-folder-whose-name");
    let line = shot.line(at.1);
    let cell = line.chars().skip(usize::from(at.0)).take_while(|c| !('│'..='\u{257f}').contains(c)).collect::<String>();
    assert!(cell.trim_end().ends_with('…') && !cell.contains(folder), "cut to fit: {cell:?}\n{}", shot.text());
    tty.hover((at.0 + 4, at.1));
    tty.wait_until("the row named whole", |shot| shot.line(39).contains(&format!("▸ {folder}")));

    // Find file: the path keeps its end in the palette, whole when hovered.
    tty.key(Key::Ctrl('p'));
    tty.key(Key::Backspace);
    tty.type_text("a-target-file");
    let shot = tty.wait_for("/third-level-of-nesting/a-target-file.md");
    let row = shot.locate("/third-level-of-nesting/a-target-file.md");
    let line = shot.line(row.1);
    assert!(line.contains("› · …/") && !line.contains(&path), "the row starts with …: {}", shot.text());
    tty.hover((row.0 + 2, row.1));
    tty.wait_until("the path named whole", |shot| shot.line(39).contains(&path));
}

/// 017 Phase 11, spec acceptance 4's track part: a document longer than
/// its view shows a scrollbar in its last column, the thumb at the top;
/// a click on the track below the thumb pages the view down, and above it
/// pages back up.
#[test]
fn a_click_on_a_scrollbars_track_pages_the_view() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    let shot = tty.wait_for(" 1 # Atlas");
    let (col, row) = shot.locate(" 1 # Atlas");
    let bar = divider_at(&shot, row, col).expect("the divider right of Documents") - 1;
    // Documents ends above Terminals' strip, whose top edge is heavy.
    let bottom = shot.locate("┡").1 - 1;
    let reversed =
        |shot: &Shot, y: u16| shot.run_at(bar, y).and_then(|run| run.flags).unwrap_or(0) & flags::INVERSE != 0;
    assert!(reversed(&shot, row), "the thumb at the top of the bar:\n{}", shot.text());
    assert!(!reversed(&shot, bottom), "the track below it");
    assert_eq!(shot.line(row).chars().nth(usize::from(bar)), Some(' '), "background only");
    tty.hover((bar, bottom));
    tty.wait_for("Scrollbar: click to page toward the click");
    tty.click((bar, bottom));
    let shot = tty.wait_gone(" 1 # Atlas");
    let source: String = shot.line(row).chars().skip(usize::from(col)).collect();
    let first: usize = source.split_whitespace().next().and_then(|n| n.parse().ok()).expect("a line number");
    assert!(first > 1, "paged down to line {first}:\n{}", shot.text());
    let moved = !reversed(&shot, row) && (row..=bottom).any(|y| reversed(&shot, y));
    assert!(moved, "the thumb went down with it:\n{}", shot.text());
    tty.click((bar, row));
    tty.wait_for(" 1 # Atlas");
}

/// Whether the cell at `(col, row)` is drawn reversed: a scrollbar's thumb
/// in the 16-colour `terminal` theme the sandbox draws in.
fn reversed_at(shot: &Shot, col: u16, row: u16) -> bool {
    shot.run_at(col, row).and_then(|run| run.flags).unwrap_or(0) & flags::INVERSE != 0
}

/// The first column from `from` on whose cell in `row` is reversed.
fn thumb_in(shot: &Shot, row: u16, from: u16) -> Option<u16> {
    (from..shot.size().0).find(|col| reversed_at(shot, *col, row))
}

/// 017 Phase 12, spec acceptance 4's horizontal part: a long Source line, a
/// wide Diff line and a wide table in Edit each show a bar on the bottom
/// row of what scrolls, in background colours only, that scrolls it
/// sideways when its thumb is dragged. Source shows Markdown one row a
/// line once word wrap is off.
#[test]
fn a_long_source_line_a_wide_diff_line_and_a_wide_table_scroll_sideways_by_their_bars() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    tty.wait_for(" 1 # Atlas");
    tty.keys(&[Key::Ctrl('k'), Key::Char('w'), Key::Char('w')]);
    let shot = tty.wait_for("Word wrap off in Source");
    let (col, row) = shot.locate(" 1 # Atlas");
    // Documents ends above Terminals' strip, whose top edge is heavy; its
    // last row holds the bar, under the text right of the gutter.
    let bottom = shot.locate("┡").1 - 1;
    let gutter = col + 3;
    assert!(reversed_at(&shot, gutter, bottom), "the thumb at the bar's start:\n{}", shot.text());
    assert!(!reversed_at(&shot, gutter - 1, bottom), "the gutter does not scroll");
    let end = divider_at(&shot, row, col).expect("the divider right of Documents");
    let cells: String = shot.line(bottom).chars().skip(usize::from(gutter)).take(usize::from(end - gutter)).collect();
    assert!(cells.trim().is_empty(), "background only: {cells:?}\n{}", shot.text());
    tty.drag((gutter, bottom), &[(gutter + 4, bottom), (gutter + 12, bottom)]);
    let shot = tty.wait_gone(" 1 # Atlas");
    let number: String = shot.line(row).chars().skip(usize::from(col)).take(3).collect();
    assert_eq!(number, " 1 ", "the numbers stay:\n{}", shot.text());
    assert!(thumb_in(&shot, bottom, gutter) > Some(gutter), "the thumb went along:\n{}", shot.text());

    // Diff: its patch scrolls sideways under its header line, on its own.
    tty.click(shot.locate("Diff   "));
    let shot = tty.wait_for("diff --git a/README.md");
    let (start, _) = shot.locate("Diff · ");
    assert!(reversed_at(&shot, start, bottom), "the thumb at the bar's start:\n{}", shot.text());
    tty.drag((start, bottom), &[(start + 4, bottom), (start + 12, bottom)]);
    let shot = tty.wait_gone("diff --git a/README.md");
    assert!(shot.contains("Diff · "), "the header line stays:\n{}", shot.text());

    // Edit: the table under Routes scrolls on its own; the prose wraps.
    tty.keys(&[Key::Ctrl('p'), Key::Backspace]);
    tty.type_text("design.md");
    tty.wait_for("› · docs/design.md");
    tty.key(Key::Enter);
    let shot = tty.wait_for("· design.md");
    let (x, y) = shot.locate("Design notes");
    tty.wheel((x, y + 2), -12);
    let shot = tty.wait_for("wss   │");
    let (table, wss) = shot.locate("wss   │");
    let bar = wss + 1;
    assert!(reversed_at(&shot, table, bar), "the table's bar right under it:\n{}", shot.text());
    assert!(shot.contains("Disconnected workspaces keep"), "the quote after it wraps:\n{}", shot.text());
    tty.drag((table, bar), &[(table + 4, bar), (table + 12, bar)]);
    let shot = tty.wait_gone("wss   │");
    assert!(shot.contains("Disconnected workspaces keep"), "the prose stays:\n{}", shot.text());
}

/// 017 Phase 12, spec acceptance 4's live-terminal part: a shell's screen
/// fitted to Documents, moved into half of the shorter Terminals group, is
/// larger than its view both ways: it shows a bar on each axis over the
/// view's last column and row, the thumbs drag it, and Fit asks for the
/// view's full size, after which no bar shows. README in Documents and a
/// second shell in Terminals keep both groups open as the first shell moves
/// between them, since an emptied group joins away (019).
#[test]
fn a_live_terminal_larger_than_its_view_shows_both_bars_and_fit_asks_for_the_full_view() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(160, 40);
    atlas_files(&tty);
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    tty.wait_for("Following file");
    shell_in_atlas(&tty);
    let shells = |shot: &Shot| shot.text().matches("Shell · atlas").count();
    let one = shells(&tty.shot());
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('t')]);
    tty.wait_until("a second shell", |shot| shells(shot) > one && shot.contains("control free"));
    // The first shell's tab, the first on Terminals' strip, into Documents.
    let readme = tty.shot().locate("README.md");
    tty.drag(tty.shot().locate("Shell · atlas"), &[(readme.0 + 10, readme.1 + 2), (readme.0 + 20, readme.1 + 6)]);
    tty.wait_until("the shell in Documents", |shot| shot.line(0).contains("Shell · atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('f')]);
    tty.wait_for("69×21 · Ctrl+K");
    // Into a new group splitting Terminals, right of its last quarter: left
    // of its label, which ends its strip.
    let terminals = tty.shot().locate("Terminals");
    let edge = (terminals.0 - 2, terminals.1 + 5);
    tty.drag(tty.shot().locate("Shell · atlas"), &[(edge.0 - 6, edge.1), edge]);
    let shot = tty.wait_for("69×21 clipped");
    let (footer_x, footer) = shot.locate("69×21 clipped");
    let right = divider_at(&shot, footer, footer_x).expect("the view's right edge") - 1;
    let divider = |c: &char| ('│'..='\u{257f}').contains(c);
    let row: Vec<char> = shot.line(footer).chars().collect();
    let left = (0..footer_x).rev().find(|x| divider(&row[usize::from(*x)])).expect("the view's left edge") + 1;
    let top = shot.locate("Split 1").1 + 1;
    let last = footer - 1;
    // The shell's first row starts at the view's top left: `$` from sh,
    // `sh-3.2$` from macOS's, `Microsoft Windows` from cmd.
    let first: String = shot.text_from(left, top).chars().take(usize::from(right - left)).collect();
    let first = first.split_whitespace().next().unwrap_or_default().to_string();
    assert!(
        !first.is_empty() && !shot.has_at(left, top, " "),
        "the shell's first row at the view's top left:\n{}",
        shot.text()
    );
    assert!(reversed_at(&shot, right, top), "the vertical thumb at the top of the last column:\n{}", shot.text());
    assert!(reversed_at(&shot, left, last), "the horizontal thumb at the start of the last row:\n{}", shot.text());
    assert!(!reversed_at(&shot, right, last - 1) && !reversed_at(&shot, right - 1, last), "tracks beyond them");

    // The thumbs scroll the screen: sideways, then down.
    tty.drag((left, last), &[(left + 4, last), (left + 12, last)]);
    let shot = tty.wait_until("the screen scrolled sideways", |shot| !reversed_at(shot, left, last));
    let view: String = shot.text_from(left, top).chars().take(usize::from(right - left)).collect();
    assert!(!view.trim_start().starts_with(&first), "{first} scrolled off to the left:\n{}", shot.text());
    tty.drag((right, top), &[(right, top + 3), (right, last)]);
    tty.wait_until("the screen scrolled down", |shot| !reversed_at(shot, right, top));

    // Fit: the screen takes the view's full size, bars' cells included.
    tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('f')]);
    let size = format!("{}×{}", right - left + 1, last - top + 1);
    let shot = tty.wait_for(&format!("control free · {size} ·"));
    let footer_text = shot.text_from(left, footer);
    assert!(
        !footer_text.contains("padded") && !footer_text.contains("clipped"),
        "Fit asked for {size}:\n{}",
        shot.text()
    );
    assert!(!reversed_at(&shot, right, top + 1) && !reversed_at(&shot, left + 1, last), "no bars:\n{}", shot.text());
}
