//! `scry tui`'s connection workers and navigator against two real daemons in
//! this process: one on the local route, one on a pinned WSS route, as the
//! sandbox runs them. Then, end to end, the built `scry tui` in a terminal
//! session of a temporary `scryned`, driven as a terminal drives it. Each
//! daemon has its own daemon and client directories under the temporary
//! directory; nothing touches the user's.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Output;
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scry::profiles::{Profile, Route, Trust};
use scry::tui::app::{App, text};
use scry::tui::glyphs::GlyphSet;
use scry::tui::link::{Command as LinkCommand, Dialer};
use scry::tui::model::{Link, Message, Workspace};
use scry::tui::summary;
use scryne_client::connection::Config;
use scryne_integration_tests::{Key, Sandbox, Shot, World, git, serve};
use scryne_protocol::methods::{ClientInfo, ClientKind, ClientProfile};
use scryne_protocol::screen::{Mouse, MouseEncoding, ScreenName, flags};
use scryne_protocol::types::Id;
use scryned::settings::Settings;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

fn first_field(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).split('\t').next().unwrap().trim().to_string()
}

/// Logs in, registers `dir` as a root and makes a project of it.
fn project(world: &World, secret: &str, name: &str, dir: &Path) {
    world.scry_ok(&["login"], &format!("{secret}\n"));
    // Without the `\\?\` prefix Windows canonical paths carry.
    let root = first_field(&world.scry_ok(&["root", "add", dir.to_str().unwrap().trim_start_matches(r"\\?\")], ""));
    world.scry_ok(&["git", "discover", &root], "");
    world.scry_ok(&["project", "add", name, "--root", &root], "");
}

fn config(workspace_id: Id, secret: String) -> Config {
    Config {
        workspace_id,
        client: ClientInfo {
            installation_id: scryned::server::new_id(),
            instance_id: scryned::server::new_id(),
            name: "scry tui test".into(),
            version: "0".into(),
            kind: ClientKind::Native,
            profile: ClientProfile::Light,
        },
        secret,
        required_capabilities: Vec::new(),
        optional_capabilities: Vec::new(),
    }
}

/// Applies updates until `done` holds; panics after 30 seconds.
async fn until(app: &mut App, updates: &mut UnboundedReceiver<Message>, what: &str, done: impl Fn(&App) -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while !done(app) {
        match tokio::time::timeout_at(deadline, updates.recv()).await {
            Ok(Some(message)) => app.apply(message),
            Ok(None) => panic!("the workers ended before {what}"),
            Err(elapsed) => panic!(
                "no {what} within 30 s ({elapsed}): {:?}",
                app.workspaces().iter().map(|w| &w.link).collect::<Vec<_>>()
            ),
        }
    }
}

/// Sends what the TUI asks and runs render jobs inline, as the runner
/// would.
fn perform(app: &mut App, commands: &[UnboundedSender<LinkCommand>], effects: Vec<scry::tui::app::Effect>) {
    use scry::tui::app::Effect;
    use scry::tui::render::{Done, Limits, run};
    for effect in effects {
        match effect {
            Effect::Link(index, command) => commands[index].send(command).unwrap(),
            Effect::Render(job) => {
                let job = *job;
                let outcome = run(job.work, &job.cancel, &Limits::default());
                app.rendered(Done { doc: job.doc, what: job.what, stamp: job.stamp, outcome });
            }
            Effect::Host(action) => panic!("a test never performs {action:?}"),
            _ => {}
        }
    }
}

/// Draws, carries out what the TUI asks, and applies updates until `done`
/// holds; the clock is real, so refresh timings come due as they would.
async fn drive(
    app: &mut App,
    updates: &mut UnboundedReceiver<Message>,
    commands: &[UnboundedSender<LinkCommand>],
    what: &str,
    mut done: impl FnMut(&mut App) -> bool,
) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let shown = screen(app);
        let effects = app.reconcile();
        perform(app, commands, effects);
        if done(app) {
            return;
        }
        assert!(tokio::time::Instant::now() < deadline, "no {what} within 30 s:\n{shown}");
        if let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(100), updates.recv()).await {
            app.apply(message);
        }
    }
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(110, 20)).unwrap();
    app.set_now(std::time::Instant::now());
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer()).join("\n")
}

#[test]
fn two_workspaces_connect_and_a_stopped_daemon_goes_stale_alone_then_reconnects() {
    let alpha = World::new();
    let beta = World::new();
    let _alpha_daemon = serve(&alpha, Settings::default());
    let first_beta = serve(&beta, Settings::default());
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
    let fixed = Settings::parse(&format!(r#"{{"listeners": [{{"address": "{address}"}}]}}"#)).unwrap();
    let beta_daemon = serve(&beta, fixed.clone());

    let alpha_workspace = alpha.descriptor().workspace_id;
    let dialers = vec![
        Dialer {
            name: "alpha".into(),
            profile: Profile { route: Route::Local, workspace_id: alpha_workspace.clone(), trust: None },
            config: Ok(config(alpha_workspace.clone(), alpha_secret)),
            daemon: alpha.paths.clone(),
            pending: None,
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
        },
    ];
    let workspaces = vec![
        Workspace::new("alpha", alpha_workspace, true),
        Workspace::new("beta", descriptor.workspace_id.clone(), false),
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
        assert!(shown.contains("▾ alpha") && shown.contains("▸ atlas   2 changed files"), "{shown}");
        assert!(shown.contains("▾ beta") && shown.contains("▸ beacon"), "{shown}");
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
        assert!(shown.contains("▾ beta  ⊘ Disconnected"), "{shown}");
        assert!(shown.contains("▸ beacon   stale"), "{shown}");
        assert!(shown.contains("▸ atlas   2 changed files"), "{shown}");

        let _beta_again = serve(&beta, fixed);
        commands[1].send(LinkCommand::Reconnect).unwrap();
        until(&mut app, &mut updates, "beta reconnected", |app| app.workspaces()[1].live()).await;
        let shown = screen(&mut app);
        assert!(!shown.contains("Disconnected") && shown.contains("▸ beacon"), "{shown}");
        drop(commands);
    });
}

#[test]
fn a_refused_token_and_a_missing_daemon_are_told_apart() {
    let alpha = World::new();
    let gone = World::new();
    let daemon = serve(&alpha, Settings::default());
    let descriptor = alpha.descriptor();
    let dialers = vec![
        Dialer {
            name: "wrong-token".into(),
            profile: Profile { route: Route::Local, workspace_id: descriptor.workspace_id.clone(), trust: None },
            config: Ok(config(descriptor.workspace_id.clone(), "tk_not_a_token".into())),
            daemon: alpha.paths.clone(),
            pending: None,
        },
        Dialer {
            name: "nobody".into(),
            profile: Profile { route: Route::Local, workspace_id: descriptor.workspace_id.clone(), trust: None },
            config: Ok(config(descriptor.workspace_id.clone(), "x".into())),
            daemon: gone.paths.clone(),
            pending: None,
        },
        Dialer {
            name: "no-token".into(),
            profile: Profile { route: Route::Local, workspace_id: descriptor.workspace_id.clone(), trust: None },
            config: Err("no token stored for no-token; run `scry login no-token`".into()),
            daemon: alpha.paths.clone(),
            pending: None,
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
    assert!(shown.contains("nobody  offline Disconnected"), "{shown}");
    assert!(shown.contains("no-token  error Refused"), "{shown}");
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
    let _daemon = serve(&alpha, Settings::default());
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
        app.nav_mut().activate("alpha", &project_id);
        app.nav_mut().select(Key::Session("alpha".into(), project_id.clone(), session_id.clone()));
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
        let settings = Settings::parse(&format!(
            r#"{{"profiles": {{"fixture-agent": {{"name": "Fixture agent", "kind": "program",
                "program": ["/bin/sh", "{}"], "agent": true}}}}}}"#,
            agent.display()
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
            app.nav_mut().activate("alpha", &project);
            app.nav_mut().select(Key::Project("alpha".into(), project.clone()));
            let target = Target { item: Item::Project("alpha".into(), project.clone()), tab: None, group: None };
            assert_eq!(
                app.check(Cmd::NewShellHere, &target).unwrap_err(),
                "alpha has no shell profiles in its daemon settings"
            );
            // The one agent profile starts without a picker.
            let effects = app.invoke(Cmd::NewAgentHere, target);
            assert!(app.overlay().is_none(), "no picker for one profile");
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

            // A second client attaches at another size and sends no resize.
            let (watcher_commands, mut watcher_updates) = scry::tui::connect(vec![dialer()]);
            drive(&mut watcher, &mut watcher_updates, &watcher_commands, (100, 30), "the session", |app| {
                app.workspaces()[0].live() && app.workspaces()[0].row("session", &session).is_some()
            })
            .await;
            watcher.nav_mut().activate("alpha", &project);
            watcher.nav_mut().select(Key::Session("alpha".into(), project.clone(), session.clone()));
            send(watcher.key(plain(KeyCode::Enter)), &watcher_commands);
            let mut watched =
                drive(&mut watcher, &mut watcher_updates, &watcher_commands, (100, 30), "its screen", |app| {
                    screen_text(app, &session).contains("Continue? [y/n]")
                })
                .await;
            assert_eq!(term(&watcher, &session).unwrap().size(), Some(original), "attaching resized nothing");

            // The first fits it deliberately; the watcher follows the new size.
            app.resized();
            let fitted = drive(&mut app, &mut updates, &commands, (150, 36), "the fit", |app| {
                term(app, &session).and_then(scry::tui::terminal::Term::size) != Some(original)
            })
            .await;
            let size = term(&app, &session).unwrap().size().unwrap();
            assert!(fitted.iter().any(|effect| matches!(effect, Effect::Link(_, LinkCommand::Resize { .. }))));
            watched.extend(
                drive(&mut watcher, &mut watcher_updates, &watcher_commands, (100, 30), "the new size", |app| {
                    term(app, &session).and_then(scry::tui::terminal::Term::size) == Some(size)
                })
                .await,
            );
            assert!(
                !watched.iter().any(|effect| matches!(effect, Effect::Link(_, LinkCommand::Resize { .. }))),
                "{watched:?}"
            );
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
    let _daemon = serve(&alpha, Settings::default());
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
    app.set_documents(DocSettings { temporary_tabs: true, graphics: true, timings });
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
    let mut daemon = Some(serve(&alpha, Settings::default()));
    let secret = alpha.mint();
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    let readme = repo.join("README.md");
    std::fs::write(&readme, "# Atlas\n\n- [ ] task\n").unwrap();
    project(&alpha, &secret, "atlas", &repo);

    // The pending-operation store lives in this test's client directory.
    let state = alpha.client.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let workspace_id = alpha.descriptor().workspace_id;
    let dialers = vec![Dialer {
        name: "alpha".into(),
        profile: Profile { route: Route::Local, workspace_id: workspace_id.clone(), trust: None },
        config: Ok(config(workspace_id.clone(), secret)),
        daemon: alpha.paths.clone(),
        pending: Some(state.clone()),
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
        // written and the draft can be saved again.
        daemon = Some(serve(&alpha, Settings::default()));
        commands[0].send(LinkCommand::Reconnect).unwrap();
        let mut earlier = false;
        drive(&mut app, &mut updates, &commands, "the lookups", |app| {
            let notice = app.notice().map(str::to_string).unwrap_or_default();
            earlier |= notice.contains(&format!("an earlier save {}: it was saved", first.as_str()));
            earlier && app.docs()[&key].saving.is_none()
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
    let _daemon = serve(&alpha, Settings::default());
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
    }];
    let mut app = App::new(
        vec![Workspace::new("alpha", workspace_id, true)],
        GlyphSet::Unicode,
        BTreeMap::default(),
        false,
        false,
    );
    let base = repo.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let ideas = format!("{base}/notes/ideas.md");
    let spec = repo.join("spec.md");
    let spec_path = format!("{base}/spec.md");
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
        app.nav_mut().activate("alpha", &project);
        app.focus_group("projects");

        // Files: the root, then notes, then the unchanged file.
        app.nav_mut().select(Key::Root("alpha".into(), project.clone(), root.clone()));
        press(&mut app, &commands, KeyCode::Right, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the root listed", |app| screen(app).contains("▸ notes")).await;
        app.nav_mut().select(Key::Folder("alpha".into(), project.clone(), root.clone(), vec!["notes".into()]));
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "notes listed", |app| screen(app).contains("· ideas.md")).await;
        app.nav_mut().select(Key::File(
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
        typed(&mut app, &commands, "ideas");
        drive(&mut app, &mut updates, &commands, "the name match", |app| match app.overlay() {
            Some(Overlay::Picker(picker, _)) => picker.labels().first() == Some(&"notes/ideas.md"),
            _ => false,
        })
        .await;
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the file from Find file", |app| {
            screen(app).contains("An unchanged idea.")
        })
        .await;

        // New file here: a name in a missing folder is refused, nothing sent.
        let at_root = Target {
            item: Item::Root { workspace: "alpha".into(), project: project.clone(), root: root.clone() },
            tab: None,
            group: None,
        };
        invoke(&mut app, &commands, Cmd::NewFileHere, at_root.clone());
        typed(&mut app, &commands, "drafts/spec.md");
        press(&mut app, &commands, KeyCode::Enter, KeyModifiers::NONE);
        drive(&mut app, &mut updates, &commands, "the refusal", |app| match app.overlay() {
            Some(Overlay::Prompt(prompt)) => {
                prompt.reason.as_deref().is_some_and(|why| why.contains("creates no folders"))
            }
            _ => false,
        })
        .await;
        assert!(!repo.join("drafts").exists());
        press(&mut app, &commands, KeyCode::Esc, KeyModifiers::NONE);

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
        drive(&mut app, &mut updates, &commands, "the conflict", |app| app.docs()[&spec_key].saving.is_none()).await;
        assert_eq!(std::fs::read_to_string(&spec).unwrap(), saved, "never overwritten");
        let doc = &app.docs()[&spec_key];
        assert_eq!(doc.state, State::Editing);
        assert_eq!(doc.text().unwrap().as_ref(), "Another draft.\n", "the draft is kept");
        assert!(app.notice().unwrap_or_default().contains("already exists, so nothing was written"));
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
    let shot = tty.wait_until("both projects' change summaries", |shot| {
        shot.contains("▸ atlas   3 files · 1 review") && shot.contains("▸ beacon   3 files · 1 review")
    });
    let (_, alpha) = shot.locate("▾ alpha");
    assert!(shot.line(alpha).contains("›▾ alpha"), "alpha is selected:\n{}", shot.text());
    let (col, row) = shot.locate("alpha");
    let selected = shot.run_at(col, row).and_then(|run| run.flags).unwrap_or_default();
    assert_ne!(selected & flags::INVERSE, 0, "the selected row is reversed: {selected}");
    for shown in ["▸ notes", "▾ beta", "┏▶ Projects", "Focus mode", "Nothing needs you.", "Documents is empty."]
    {
        assert!(shot.contains(shown), "{shown:?} is shown:\n{}", shot.text());
    }
    assert!(shot.has_at(0, 31, "Input → Projects navigator"), "{}", shot.line(31));
    assert!(shot.has_at(109, 31, "F1 Palette "), "{}", shot.line(31));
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
    assert!(shot.contains("Target: alpha") && shot.contains("Save  select an open document first"), "{}", shot.text());
    tty.type_text("layout");
    tty.wait_for("Search: >layout");
    tty.wait_for("› Switch layout");
    tty.key(Key::Enter);
    tty.wait_for("Named layouts");
    tty.wait_for("› Documents centered  documents-centered · current");
    tty.keys(&[Key::Down, Key::Enter]);
    tty.wait_gone("Named layouts");

    // The status line's button opens it too, and the layout chosen is current.
    tty.click(tty.shot().locate("F1 Palette"));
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
    // The hints come after a moment.
    let shot = tty.wait_for("/  Command palette");
    for category in ["f  Files", "e  Edit", "a  Agents and shells", "w  Views and layout", "?  Help"] {
        assert!(shot.contains(category), "{category:?} is listed:\n{}", shot.text());
    }
    tty.key(Key::Char('w'));
    tty.wait_for("Ctrl+K w Views and layout");
    tty.wait_for("l  Switch layout");
    tty.key(Key::Char('l'));
    tty.wait_for("Named layouts");
    tty.key(Key::Esc);
    tty.wait_gone("Named layouts");

    // Enter browses the menu, from the palette's row down.
    tty.keys(&[Key::Ctrl('k'), Key::Enter]);
    tty.wait_for("↑↓ choose · Enter open");
    tty.key(Key::Esc);
    tty.wait_for("Input → Projects navigator");
}

#[test]
fn a_right_click_selects_the_row_and_opens_its_context_menu() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    let atlas = tty.shot().locate("atlas");
    tty.right_click(atlas);
    let shot = tty.wait_for("Input → Context actions · target alpha › atlas");
    for item in ["alpha › atlas", "Activate project", "Show changes", "New file here", "New shell here"] {
        assert!(shot.contains(item), "{item:?} is offered:\n{}", shot.text());
    }
    assert!(shot.line(atlas.1).starts_with("┃›"), "the row clicked is selected:\n{}", shot.text());
    tty.click(shot.locate("Show changes"));
    let shot = tty.wait_for("· README.md");
    let (_, changes) = shot.locate("▾ Changes");
    assert!(shot.line(changes).starts_with("┃›"), "Changes is selected:\n{}", shot.text());
    assert!(shot.contains("· TODO.md  untracked") && shot.contains("atlas on main   1 ahead"), "{}", shot.text());
}

#[test]
fn a_file_opens_and_typed_and_pasted_edits_save_to_disk() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    tty.wait_for("~README.md");
    tty.wait_for("[ Source │ Preview │ Diff ] Following file");
    tty.wait_for("A fixture repository for the Scry TUI");

    // The wheel scrolls Preview; the pointer over a segment names it.
    tty.wheel(tty.shot().locate("Following file"), -3);
    tty.wait_gone("A fixture repository for the Scry TUI");
    tty.hover(tty.shot().locate("Diff ]"));
    tty.wait_for("Click: show Diff");

    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    tty.wait_for(" 1 # Atlas");
    tty.type_text("Typed here. ");
    tty.wait_for(" 1 Typed here. # Atlas");
    tty.paste("Pasted line one\nline two\n");
    tty.wait_for(" 2 line two");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Saved README.md");
    let saved = std::fs::read_to_string(sandbox.alpha.work.join("atlas").join("README.md")).unwrap();
    assert!(saved.starts_with("Typed here. Pasted line one\nline two\n# Atlas\n"), "{saved}");

    // A tab dragged onto another group moves there.
    let tab = tty.shot().locate("README.md ━");
    let agents = tty.shot().locate("Agents is empty.");
    tty.drag(tab, &[(tab.0 + 4, tab.1 + 3), (agents.0 + 4, agents.1 + 6)]);
    let shot = tty.wait_for("Documents is empty.");
    let (_, row) = shot.locate("README.md");
    assert!(shot.line(row).contains("━ Agents ┓") && !shot.contains("Agents is empty."), "{}", shot.text());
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
    tty.wait_for_at((89, 29), "F1 Palette ");
    tty.wait_for_at((0, 29), "Input → Projects navigator");
    tty.resize(70, 30);
    // The focused group never hides.
    let shot = tty.wait_for("Compact: Agents hidden");
    assert!(shot.contains("┏▶ Projects") && !shot.contains("Agents is empty."), "{}", shot.text());
    tty.resize(18, 5);
    let shot = tty.wait_for("18×5");
    assert!(shot.contains("Terminal too") && shot.contains("needs 20×6"), "{}", shot.text());
    tty.resize(120, 32);
    tty.wait_for_at((109, 31), "F1 Palette ");
    tty.wait_for("▸ atlas   3 files · 1 review");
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
