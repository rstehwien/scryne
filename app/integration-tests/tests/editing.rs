//! Spec 020's editing end to end. In this process, `scry tui`'s model
//! against a real daemon, its copies read back from the OSC 52 bytes its
//! host writes; then the built `scry tui` in a terminal session of the
//! sandbox's host daemon. Neither reaches a clipboard: the in-process host
//! has none, and the sandbox runs `scry tui` as over SSH with no display.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use scry::profiles::{Profile, Route};
use scry::tui::app::App;
use scry::tui::commands::{Cmd, Item, Target};
use scry::tui::document::{Presentation, State};
use scry::tui::glyphs::GlyphSet;
use scry::tui::link::Dialer;
use scry::tui::model::Workspace;
use scry::tui::panels::{ProjectRef, Resource};
use scryne_integration_tests::inprocess::{Driver, config, project, screen, until};
use scryne_integration_tests::{Key, Sandbox, Shot, World, serve};
use scryned::settings::Settings;

/// A key pressed, and what it asks carried out.
fn press(app: &mut App, driver: &mut Driver<'_>, code: KeyCode, modifiers: KeyModifiers) {
    let effects = app.key(KeyEvent::new(code, modifiers));
    driver.perform(app, effects);
}

/// Clipboard 1, 3 and 4 in Source against a real daemon, with no
/// clipboard: a selection copied goes out as OSC 52, decoded here; Cut
/// copies and takes it out as one undo step; Paste says to use the
/// terminal's paste, whose bracketed text replaces a selection and saves.
#[test]
fn source_copies_through_osc_52_cuts_in_one_step_and_a_paste_replaces_the_selection() {
    let alpha = World::new();
    let _daemon = serve(&alpha, Settings::default());
    let secret = alpha.mint();
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    let readme = repo.join("README.md");
    std::fs::write(&readme, "# Atlas\n\nFirst line.\n").unwrap();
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
    let path = readme.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let key = ("alpha".to_string(), path.clone());
    let text = |app: &App| app.docs()[&key].text().unwrap().to_string();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, mut updates) = scry::tui::connect(dialers);
        let mut driver = Driver::new(&commands);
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
        driver.drive(&mut app, &mut updates, "the document", |app| screen(app).contains("First line.")).await;
        let effects = app.invoke(Cmd::ShowSource, target);
        driver.perform(&mut app, effects);
        assert_eq!(app.presentation_of(&file), Presentation::Source);

        // Copy: the selection, decoded from the OSC 52 bytes written.
        press(&mut app, &mut driver, KeyCode::Home, KeyModifiers::CONTROL);
        press(&mut app, &mut driver, KeyCode::End, KeyModifiers::SHIFT);
        press(&mut app, &mut driver, KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(driver.take_copies(), ["# Atlas"]);
        assert_eq!(app.notice(), Some("Copied the selection through the terminal (OSC 52)"));
        assert_eq!(text(&app), "# Atlas\n\nFirst line.\n", "Copy changes nothing");

        // Cut: copied, and taken out as one undo step.
        press(&mut app, &mut driver, KeyCode::Char('x'), KeyModifiers::CONTROL);
        assert_eq!(driver.take_copies(), ["# Atlas"]);
        assert_eq!(text(&app), "\n\nFirst line.\n");
        assert_eq!(app.docs()[&key].state, State::Editing);
        press(&mut app, &mut driver, KeyCode::Char('z'), KeyModifiers::CONTROL);
        assert_eq!(text(&app), "# Atlas\n\nFirst line.\n", "one undo brings it back");

        // Paste: no clipboard here, so it says to use the terminal's paste,
        // which arrives bracketed and replaces the selection.
        press(&mut app, &mut driver, KeyCode::Char('v'), KeyModifiers::CONTROL);
        let notice = app.notice().unwrap_or_default().to_string();
        assert!(notice.starts_with("Paste: ") && notice.contains("use the terminal's own paste"), "{notice}");
        assert_eq!(driver.take_copies(), Vec::<String>::new(), "a paste copies nothing");
        app.paste("# Pasted");
        assert_eq!(text(&app), "# Pasted\n\nFirst line.\n");
        press(&mut app, &mut driver, KeyCode::Char('s'), KeyModifiers::CONTROL);
        driver.drive(&mut app, &mut updates, "the save", |app| app.docs()[&key].state == State::Following).await;
        assert_eq!(std::fs::read_to_string(&readme).unwrap(), "# Pasted\n\nFirst line.\n");
        drop(commands);
    });
}

/// Clipboard 5 against a real daemon, with no clipboard: Preview's
/// selection goes out as OSC 52 as rendered, without Markdown markers, and
/// Copy as Markdown sends the source lines behind it.
#[test]
fn preview_copies_rendered_text_and_copy_as_markdown_the_source_lines_through_osc_52() {
    let alpha = World::new();
    let _daemon = serve(&alpha, Settings::default());
    let secret = alpha.mint();
    let repo = alpha.root.join("atlas");
    std::fs::create_dir_all(&repo).unwrap();
    let repo = std::fs::canonicalize(&repo).unwrap();
    let readme = repo.join("README.md");
    let source = "# Atlas\n\nSome **bold** words.\n\n- [ ] a task\n\n| a | b |\n| - | - |\n| 1 | 2 |\n";
    std::fs::write(&readme, source).unwrap();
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
    let path = readme.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, mut updates) = scry::tui::connect(dialers);
        let mut driver = Driver::new(&commands);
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
        driver.drive(&mut app, &mut updates, "the Preview", |app| screen(app).contains("Some bold words.")).await;
        assert_eq!(app.presentation_of(&file), Presentation::Preview);

        // From `bold` to the end: no `**`, bullet or checkbox, the table's
        // cells separated by tabs.
        press(&mut app, &mut driver, KeyCode::Home, KeyModifiers::CONTROL);
        press(&mut app, &mut driver, KeyCode::Down, KeyModifiers::NONE);
        press(&mut app, &mut driver, KeyCode::Down, KeyModifiers::NONE);
        press(&mut app, &mut driver, KeyCode::Right, KeyModifiers::CONTROL);
        press(&mut app, &mut driver, KeyCode::Right, KeyModifiers::NONE);
        press(&mut app, &mut driver, KeyCode::End, KeyModifiers::CONTROL | KeyModifiers::SHIFT);
        press(&mut app, &mut driver, KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(driver.take_copies(), ["bold words.\n\na task\n\na\tb\n1\t2"]);
        assert_eq!(app.notice(), Some("Copied the selection through the terminal (OSC 52)"));

        // Copy as Markdown: the source lines behind the same selection.
        let effects = app.invoke(Cmd::CopyAsMarkdown, target);
        driver.perform(&mut app, effects);
        assert_eq!(driver.take_copies(), ["Some **bold** words.\n\n- [ ] a task\n\n| a | b |\n| - | - |\n| 1 | 2 |"]);
        assert_eq!(app.docs()[&("alpha".to_string(), path.clone())].state, State::Following, "nothing edited");
        drop(commands);
    });
}

fn open_readme(tty: &scryne_integration_tests::Tty) {
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    tty.wait_for("Source │ Preview │ Diff   Following file");
    tty.wait_for("A fixture repository for the Scry TUI");
}

/// The rows of `shot` holding each of `entries`, one after another.
fn consecutive(shot: &Shot, entries: &[&str]) -> bool {
    let lines = shot.lines();
    lines
        .windows(entries.len())
        .any(|rows| rows.iter().zip(entries).all(|(row, entry)| row.split_whitespace().any(|word| word == *entry)))
}

/// Clipboard 1, 3 and 4 in the built `scry tui`, run as over SSH: Ctrl+C
/// in Source copies through the terminal, Ctrl+V says to use the
/// terminal's paste, and the Source text menu starts with Cut, Copy and
/// Paste.
#[test]
fn source_copy_goes_through_the_terminal_paste_says_to_use_its_paste_and_the_menu_starts_with_them() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    tty.wait_for(" 1 # Atlas");
    tty.key(Key::Ctrl('a'));
    tty.key(Key::Ctrl('c'));
    tty.wait_for("Copied the selection through the terminal (OSC 52)");
    tty.key(Key::Ctrl('v'));
    tty.wait_for("use the terminal's own paste");

    // Inside the selection, which Ctrl+A scrolled to its end.
    tty.right_click(tty.shot().locate("## Code"));
    let shot = tty.wait_for("More…");
    assert!(consecutive(&shot, &["Cut", "Copy", "Paste"]), "{}", shot.text());
}

/// Settings offering the fixture agent, its script written into `world`'s
/// root: a POSIX shell script, or its PowerShell twin on Windows.
fn fixture_agent(world: &World) -> Settings {
    let (script, program): (&str, &[&str]) = if cfg!(windows) {
        (
            include_str!("../fixtures/fixture-agent.ps1"),
            &["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File"],
        )
    } else {
        (include_str!("../fixtures/fixture-agent.sh"), &["/bin/sh"])
    };
    let path = world.root.join(if cfg!(windows) { "fixture-agent.ps1" } else { "fixture-agent.sh" });
    std::fs::write(&path, script).unwrap();
    let mut program: Vec<String> = program.iter().map(|word| (*word).to_string()).collect();
    program.push(path.to_str().unwrap().trim_start_matches(r"\\?\").to_string());
    let agent = serde_json::json!({"name": "Fixture agent", "kind": "program", "program": program, "agent": true});
    Settings::parse(&serde_json::json!({"profiles": {"fixture-agent": agent}}).to_string()).unwrap()
}

/// A terminal row's text, its cells' characters, trailing blanks dropped.
fn row_text(row: &scryne_protocol::screen::RowData) -> String {
    let mut text = String::new();
    for run in &row.runs {
        let n = usize::try_from(run.n).expect("a row's cells fit in memory");
        match &run.text {
            Some(cells) if n == 1 => text.push_str(cells),
            Some(cells) => text.extend(cells.chars().chain(std::iter::repeat(' ')).take(n)),
            None => text.extend(std::iter::repeat_n(' ', n)),
        }
    }
    text.trim_end().to_string()
}

/// Selection 7 and Clipboard 2 against a real daemon, with no clipboard:
/// in the fixture agent's terminal, a drag selects a line and its release
/// copies nothing; Ctrl+C sends the selection out as OSC 52, decoded here,
/// and sends the agent nothing; the next Ctrl+C is the agent's.
#[test]
fn a_terminal_selection_copies_through_osc_52_and_its_release_copies_nothing() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use scry::tui::app::Effect;
    use scry::tui::link::Command as LinkCommand;
    use scry::tui::navigator::Key as NavKey;

    let alpha = World::new();
    let work = alpha.root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let work = std::fs::canonicalize(&work).unwrap();
    let _daemon = serve(&alpha, fixture_agent(&alpha));
    let secret = alpha.mint();
    project(&alpha, &secret, "atlas", &work);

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
    let line = "fixture agent: reading the fixtures...";
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (commands, mut updates) = scry::tui::connect(dialers);
        let mut driver = Driver::new(&commands);
        until(&mut app, &mut updates, "the project and profile", |app| {
            app.workspaces()[0].live()
                && !app.workspaces()[0].projects().is_empty()
                && app.workspaces()[0].rows_of("profile").count() == 1
        })
        .await;
        let project = app.workspaces()[0].projects()[0].id.clone();
        app.activate_project("alpha", &project);
        app.select_row(NavKey::Project("alpha".into(), project.clone()));
        let target = Target { item: Item::Project("alpha".into(), project), tab: None, group: None };
        let effects = app.invoke(Cmd::NewAgentHere, target);
        driver.perform(&mut app, effects);
        press(&mut app, &mut driver, KeyCode::Enter, KeyModifiers::NONE);
        driver
            .drive(&mut app, &mut updates, "the agent's question", |app| screen(app).contains("Continue? [y/n]"))
            .await;
        let session = app.workspaces()[0].rows_of("session").next().unwrap().id.as_str().to_string();
        let resource = Resource::Session { workspace: "alpha".into(), session: session.clone() };
        let term = &app.terms()[&("alpha".to_string(), session.clone())];
        let pane = app.pane(&resource).expect("its view is on screen");
        let top = term.view_top(pane.height);
        let index = (top..top + u64::from(pane.height))
            .find(|index| term.row(*index).is_some_and(|row| row_text(row) == line))
            .unwrap_or_else(|| panic!("{line:?} is not shown:\n{}", screen(&mut app)));
        let y = pane.y + u16::try_from(index - top).unwrap();

        // A drag across `fixture`; its release copies nothing.
        let before = app.notice().map(str::to_string);
        let mut sent = Vec::new();
        for (kind, x) in [
            (MouseEventKind::Down(MouseButton::Left), pane.x),
            (MouseEventKind::Drag(MouseButton::Left), pane.x + 4),
            (MouseEventKind::Drag(MouseButton::Left), pane.x + 7),
            (MouseEventKind::Up(MouseButton::Left), pane.x + 7),
        ] {
            sent.extend(app.mouse(MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE }));
        }
        assert!(!sent.iter().any(|effect| matches!(effect, Effect::Link(..) | Effect::Host(_))), "{sent:?}");
        driver.perform(&mut app, sent);
        assert_eq!(driver.take_copies(), Vec::<String>::new(), "a release copies nothing");
        assert_eq!(app.notice().map(str::to_string), before, "and says nothing");
        // Shift+End takes it to the line's end, past the view's edge.
        press(&mut app, &mut driver, KeyCode::End, KeyModifiers::SHIFT);

        // Ctrl+C copies it, decoded from the OSC 52 bytes written, and
        // sends the agent nothing.
        let effects = app.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(!effects.iter().any(|effect| matches!(effect, Effect::Link(_, LinkCommand::Input { .. }))));
        driver.perform(&mut app, effects);
        assert_eq!(driver.take_copies(), [line]);
        assert_eq!(app.notice(), Some("Copied the selection through the terminal (OSC 52)"));
        // With nothing selected, Ctrl+C is the agent's again.
        let effects = app.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::Link(_, LinkCommand::Input { bytes, .. }) if bytes == &[3])),
            "{effects:?}"
        );
        drop(commands);
    });
}

/// Starts a Shell in atlas, focused, and waits for its prompt to take input.
#[cfg(unix)]
fn shell_in_atlas(tty: &scryne_integration_tests::Tty) {
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('t')]);
    tty.wait_for("Input → shell Shell · atlas");
    tty.wait_for("control free");
}

/// How many rows show `text` alone, inside a panel's border or not.
#[cfg(unix)]
fn rows_are(shot: &Shot, text: &str) -> usize {
    shot.lines()
        .iter()
        .filter(|line| line.trim_matches(|c: char| c == '┃' || c == '│' || c.is_whitespace()) == text)
        .count()
}

/// Selection 7 and Clipboard 2 in the built `scry tui`: with `cat -v`
/// running in a shell, in mouse mode, a drag selects and its release
/// copies nothing; Ctrl+C says it copied and `cat` lives; the next Ctrl+C
/// ends `cat`; and `cat -v`, which shows any byte it gets, never got the
/// mouse. A POSIX shell's `cat`, as the focused-terminal keys test uses.
#[cfg(unix)]
#[test]
fn a_terminal_drag_then_ctrl_c_copies_and_the_next_ctrl_c_interrupts() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    shell_in_atlas(&tty);
    tty.type_text("printf '\\033[?1000h\\033[?1006h'; cat -v\r");
    tty.wait_until("cat started", |shot| {
        shot.lines().iter().any(|line| line.trim_end_matches(['┃', '│', ' ']).ends_with("; cat -v"))
    });
    tty.type_text("copy me please\r");
    let shot = tty.wait_until("the line, echoed and from cat", |shot| rows_are(shot, "copy me please") == 2);
    let (x, y) = shot.locate("copy me please");
    tty.drag((x, y), &[(x + 3, y), (x + 7, y)]);
    let shot = tty.wait_for("selected: Ctrl+C copies");
    assert!(!shot.contains("Copied"), "a release copies nothing:\n{}", shot.text());
    tty.key(Key::Ctrl('c'));
    tty.wait_for("Copied the selection through the terminal (OSC 52)");
    tty.type_text("still here\r");
    tty.wait_until("cat, still running, repeating the line", |shot| rows_are(shot, "still here") == 2);
    tty.key(Key::Ctrl('c'));
    tty.type_text("echo one''-two\r");
    let shot = tty.wait_until("the shell again, after Ctrl+C ended cat", |shot| rows_are(shot, "one-two") == 1);
    assert!(!shot.contains("^[["), "cat -v got no mouse report:\n{}", shot.text());
}
