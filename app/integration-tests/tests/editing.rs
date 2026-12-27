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
use scryne_integration_tests::{Key, Sandbox, Shot, World, serve, settings};
use scryned::settings::{Settings, to_toml};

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
    let _daemon = serve(&alpha, settings());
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

/// Spec 024 against a real daemon, with no clipboard: Edit's selection goes
/// out as OSC 52 as the source it is, and Copy as text sends what is shown,
/// without Markdown's markers.
#[test]
fn edit_copies_the_source_and_copy_as_text_what_is_shown_through_osc_52() {
    let alpha = World::new();
    let _daemon = serve(&alpha, settings());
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
        driver.drive(&mut app, &mut updates, "the text", |app| screen(app).contains("Some bold words.")).await;
        assert_eq!(app.presentation_of(&file), Presentation::Preview);

        // From `**bold**` to the end.
        press(&mut app, &mut driver, KeyCode::Home, KeyModifiers::CONTROL);
        press(&mut app, &mut driver, KeyCode::Down, KeyModifiers::NONE);
        press(&mut app, &mut driver, KeyCode::Down, KeyModifiers::NONE);
        press(&mut app, &mut driver, KeyCode::Right, KeyModifiers::CONTROL);
        press(&mut app, &mut driver, KeyCode::Right, KeyModifiers::NONE);
        press(&mut app, &mut driver, KeyCode::End, KeyModifiers::CONTROL | KeyModifiers::SHIFT);
        press(&mut app, &mut driver, KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(driver.take_copies(), ["**bold** words.\n\n- [ ] a task\n\n| a | b |\n| - | - |\n| 1 | 2 |\n"]);
        assert_eq!(app.notice(), Some("Copied the selection through the terminal (OSC 52)"));

        // Copy as text: no `**`, bullet or checkbox, the table's cells
        // separated by tabs.
        let effects = app.invoke(Cmd::CopyAsText, target);
        driver.perform(&mut app, effects);
        assert_eq!(driver.take_copies(), ["bold words.\n\na task\n\na\tb\n1\t2"]);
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
    tty.wait_for("≡ Source │ ± Diff    Following file");
    tty.wait_for("A fixture repository for the Scry TUI");
}

/// A file deleted on its host and made again there before Save would
/// restore it: nothing is written, the text shown is kept as a draft, and
/// Review changes shows it beside the host's.
#[test]
fn a_deleted_file_that_is_back_is_reviewed_not_overwritten() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    let readme = sandbox.alpha.work.join("atlas").join("README.md");
    std::fs::remove_file(&readme).unwrap();
    tty.wait_for("README.md was deleted on its host");
    std::fs::write(&readme, "# Made again elsewhere\n").unwrap();
    tty.key(Key::Ctrl('s'));
    tty.wait_for("README.md is back on its host");
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('v')]);
    let shot = tty.wait_for("# Made again elsewhere");
    assert!(shot.contains("nothing is merged") && shot.contains("# Atlas"), "{}", shot.text());
    assert_eq!(std::fs::read_to_string(&readme).unwrap(), "# Made again elsewhere\n", "nothing was written");
}

/// Word wrap in the built `scry tui`: a Markdown line far wider than the
/// view is read whole in Source without scrolling, Ctrl+K w w shows it on
/// one row and wraps it again, and an answer typed at its end is saved with
/// no line break added.
#[test]
fn a_long_markdown_line_is_read_whole_in_source_and_edited_as_one_line() {
    let sandbox = Sandbox::new();
    let readme = sandbox.alpha.work.join("atlas").join("README.md");
    let question = format!("A fixture repository for the Scry TUI {}ANSWER?", "with a long question ".repeat(12));
    std::fs::write(&readme, format!("{question}\n\nAfter.\n")).unwrap();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('s')]);
    let shot = tty.wait_for("┃1 A fixture");
    assert!(shot.contains("ANSWER?"), "{}", shot.text());
    let toggle = [Key::Ctrl('k'), Key::Char('w'), Key::Char('w')];
    tty.keys(&toggle);
    let shot = tty.wait_for("Word wrap off in Source");
    assert!(!shot.contains("ANSWER?"), "{}", shot.text());
    tty.keys(&toggle);
    tty.wait_for("ANSWER?");

    tty.click(tty.shot().locate("ANSWER?"));
    tty.keys(&[Key::End, Key::End]);
    tty.type_text(" Yes.");
    tty.wait_for("Yes.");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Following file");
    assert_eq!(std::fs::read_to_string(&readme).unwrap(), format!("{question} Yes.\n\nAfter.\n"));
}

/// The wheel over the bar under a wide table, where the table's text ends
/// up as a document is scrolled: the document scrolls on to its end.
#[test]
fn the_wheel_over_a_wide_tables_bar_scrolls_the_document() {
    let sandbox = Sandbox::new();
    let readme = sandbox.alpha.work.join("atlas").join("README.md");
    let table = format!("| Name | Value |\n| --- | --- |\n| cell | {} |", "x".repeat(250));
    let text = format!("A fixture repository for the Scry TUI\n\n{table}\n\n{}The end.\n", "Between.\n\n".repeat(30));
    std::fs::write(&readme, text).unwrap();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    let cell = tty.wait_for("cell").locate("cell");
    tty.wheel((cell.0, cell.1 + 1), -30);
    tty.wait_for("The end.");
}

/// Spec 024 acceptance 3 in the built `scry tui`: a click in a formatted
/// paragraph opens its line as source where it was clicked, what is typed
/// lands there, and Save changes those bytes of the file and no others.
#[test]
fn typing_in_a_formatted_paragraph_saves_only_what_was_typed() {
    let sandbox = Sandbox::new();
    let readme = sandbox.alpha.work.join("atlas").join("README.md");
    // Bytes a formatter would tidy: a trailing space, `*` and `+` bullets,
    // an uneven table, a tab and no last line break.
    let before = "Title\n=====\n\nA fixture repository for the Scry TUI \n\n*  one\n+ two\n\n\nSome **bold** words.\n\n|a|b|\n|-|:-:|\n| 1|2 |\n\n\tcode\n\nlast";
    std::fs::write(&readme, before).unwrap();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    let shot = tty.wait_for("Some bold words.");
    tty.click(shot.locate("words."));
    let shot = tty.wait_for("Some **bold** words.");
    assert!(!shot.contains("====="), "only the cursor's line is source:\n{}", shot.text());
    tty.type_text("typed ");
    tty.wait_for("Some **bold** typed words.");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Saved README.md");
    let saved = std::fs::read(&readme).unwrap();
    assert_eq!(saved, before.replace("** words", "** typed words").into_bytes());
}

/// Spec 024 What opens 4 in the built `scry tui`: a click on a table's cell
/// opens it in the drawn table, Tab goes to the next, and Save changes those
/// cells' bytes and no others, a typed `|` escaped.
#[test]
fn editing_a_tables_cells_saves_only_their_text() {
    let sandbox = Sandbox::new();
    let readme = sandbox.alpha.work.join("atlas").join("README.md");
    let before = "A fixture repository for the Scry TUI\r\n\r\n|Name|  Value |\r\n|:-|-:|\r\n| *one*|1 |\r\n|two  ||\r\n| last |\r\n\r\nlast";
    std::fs::write(&readme, before).unwrap();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.click(tty.wait_for("one  │ 1").locate("one  │ 1"));
    let shot = tty.wait_for("*one* │ 1");
    assert!(shot.contains("two   │") && !shot.contains("|Name|"), "the rest stays drawn:\n{}", shot.text());
    tty.key(Key::End);
    tty.type_text(" a|b");
    tty.wait_for("*one* a\\|b │ 1");
    tty.key(Key::Enter);
    tty.wait_for("one a|b │ 1");
    tty.key(Key::Tab);
    tty.type_text("new");
    tty.wait_for("two     │ new");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Saved README.md");
    let after = before.replace("*one*|", "*one* a\\|b|").replace("|two  ||", "|two  |new|");
    assert_eq!(std::fs::read_to_string(&readme).unwrap(), after);
}

/// Spec 024 acceptance 5 in the built `scry tui`: a question in a questions
/// file is answered with Add comment here, whose label is Decision there,
/// and Save adds the answer below the question and changes nothing else, in
/// a file with LF line breaks and in one with CRLF.
#[test]
fn a_question_answered_with_add_comment_here_changes_the_file_only_there() {
    let sandbox = Sandbox::new();
    let folder = sandbox.alpha.work.join("atlas");
    // Bytes a formatter would tidy: a trailing space, `*` and `+` bullets,
    // numbers out of order and no last line break.
    let before = "# Questions \n\n1. Which one?\n\n   **Recommendation:** the first,\n   as it is *simpler*.\n\n1. And then?\n\n   **Recommendation:** nothing.\n\n   > Decision: agreed\n\n*  one\n+ two\n\nlast";
    let files = [("001-lf-questions.md", "\n"), ("002-crlf-questions.md", "\r\n")];
    for (name, ending) in files {
        std::fs::write(folder.join(name), before.replace('\n', ending)).unwrap();
    }
    let tty = sandbox.started(170, 40);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    for (name, ending) in files {
        tty.click(tty.wait_for(&format!("· {name}")).locate(name));
        tty.key(Key::Enter);
        tty.wait_for(&format!("Input → document {name}"));
        let shot = tty.wait_for("as it is simpler.");
        tty.click(shot.locate("simpler"));
        tty.wait_for("as it is *simpler*.");
        tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('c')]);
        tty.wait_for("Tab changes the label");
        tty.type_text("yes, the first");
        tty.wait_for("   > Decision: yes, the first");
        tty.key(Key::Enter);
        tty.type_text("for now");
        tty.wait_for("   > for now");
        tty.key(Key::Ctrl('s'));
        tty.wait_for(&format!("Saved {name}"));
        let answered = before.replace("*simpler*.\n", "*simpler*.\n\n   > Decision: yes, the first\n   > for now\n");
        let saved = std::fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(saved, answered.replace('\n', ending), "{name}");
    }
}

/// Spec 024 Editing 5 and 7 and Moving and scrolling 3 in the built `scry
/// tui`: several lines pasted into an answer are all in its quote once
/// saved, in a file with LF line breaks and in one with CRLF; the document
/// fits, so its first row stays at the top; and a right-click in the answer
/// offers a reply in place of another comment.
#[test]
fn several_lines_pasted_into_an_answer_are_all_in_its_quote() {
    let sandbox = Sandbox::new();
    let folder = sandbox.alpha.work.join("atlas");
    let before = "# Questions\n\n1. Which one?\n\n1. And then?\n";
    let files = [("001-lf-questions.md", "\n"), ("002-crlf-questions.md", "\r\n")];
    for (name, ending) in files {
        std::fs::write(folder.join(name), before.replace('\n', ending)).unwrap();
    }
    let tty = sandbox.started(170, 40);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    for (name, ending) in files {
        tty.click(tty.wait_for(&format!("· {name}")).locate(name));
        tty.key(Key::Enter);
        tty.wait_for(&format!("Input → document {name}"));
        tty.click(tty.wait_for("And then?").locate("then?"));
        tty.keys(&[Key::Ctrl('k'), Key::Char('e'), Key::Char('c')]);
        tty.wait_for("Tab changes the label");
        tty.paste("the first\n\n- as it is simpler");
        let shot = tty.wait_for("> - as it is simpler");
        assert!(shot.contains("Which one?"), "nothing is scrolled:\n{}", shot.text());
        tty.right_click(shot.locate("as it is simpler"));
        let shot = tty.wait_for("Reply to comment");
        assert!(!shot.contains("Add comment here"), "{}", shot.text());
        tty.key(Key::Esc);
        tty.key(Key::Ctrl('s'));
        tty.wait_for(&format!("Saved {name}"));
        let answered = format!("{before}\n   > Decision: the first\n   > \n   > - as it is simpler\n");
        let saved = std::fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(saved, answered.replace('\n', ending), "{name}");
    }
}

/// Spec 024 Changes from outside in the built `scry tui`: a file changed on
/// its host while the cursor is in it is shown again with the cursor on the
/// same text, and what is typed then lands there.
#[test]
fn a_file_changed_on_its_host_keeps_the_cursor_on_its_text_in_edit() {
    let sandbox = Sandbox::new();
    let readme = sandbox.alpha.work.join("atlas").join("README.md");
    let before = "A fixture repository for the Scry TUI\n\nSome **bold** words.\n\nlast\n";
    std::fs::write(&readme, before).unwrap();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.click(tty.wait_for("Some bold words.").locate("words."));
    tty.wait_for("Some **bold** words.");
    let after = before.replace("Some", "# Added elsewhere\n\n- one\n- two\n\nSome").replace("last", "the end");
    std::fs::write(&readme, &after).unwrap();
    // Its row stays, so what was added above is scrolled past the top.
    let shot = tty.wait_for("the end");
    assert!(shot.contains("Some **bold** words."), "its line is still open:\n{}", shot.text());
    tty.type_text("typed ");
    tty.wait_for("Some **bold** typed words.");
    tty.key(Key::Ctrl('s'));
    tty.wait_for("Saved README.md");
    assert_eq!(std::fs::read_to_string(&readme).unwrap(), after.replace("** words", "** typed words"));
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
    Settings::parse(&to_toml(
        &serde_json::json!({"profileDetection": {"enabled": false}, "profiles": {"fixture-agent": agent}}),
    ))
    .unwrap()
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
        starts: false,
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

/// `path` as `scry` takes it: without the `\\?\` prefix Windows canonical
/// paths carry.
fn plain_path(path: &std::path::Path) -> String {
    path.to_str().unwrap().trim_start_matches(r"\\?\").to_string()
}

/// Adds `folder` to alpha's atlas with `scry root add` and `scry project
/// set`, keeping atlas's own root.
fn add_folder_to_atlas(sandbox: &Sandbox, folder: &std::path::Path) {
    let scry = |args: &[&str]| scryne_integration_tests::out(&sandbox.alpha.scry_ok(args, ""));
    let root = scry(&["root", "add", &plain_path(folder)]);
    let root = root.split('\t').next().unwrap().trim().to_string();
    let projects = scry(&["project", "list"]);
    let atlas = projects.lines().find(|line| line.split('\t').nth(2) == Some("atlas")).expect("atlas is listed");
    let fields: Vec<&str> = atlas.split('\t').collect();
    let mut args = vec!["project", "set", fields[0], "--rev", fields[1]];
    let roots: Vec<&str> = fields[3].split(',').filter_map(|item| item.strip_prefix("root:")).collect();
    for root in &roots {
        args.extend(["--root", root]);
    }
    args.extend(["--root", &root]);
    scry(&args);
}

/// Find in files 1 to 3 in the built `scry tui` (plan Phase 07): atlas
/// with a second folder, added with `scry project set`; a query found in
/// both, under each file, leaving out an excluded folder; Enter opens a
/// hit at its line and column, keeping the tab; the workspace scope finds
/// it in notes too; a file with more matching lines than the limit shows
/// the note and the count. Cancelling is
/// `find_in_files_cancels_a_search_held_running`.
#[test]
fn find_in_files_searches_two_folders_or_the_workspace_opens_hits_and_stops_at_its_limit() {
    let sandbox = Sandbox::new();
    let extra = sandbox.alpha.work.join("extra");
    std::fs::create_dir_all(&extra).unwrap();
    std::fs::write(extra.join("found.txt"), "first\nsecond has quokka-mark in it\n").unwrap();
    std::fs::write(extra.join("many.txt"), "manymark\n".repeat(1200)).unwrap();
    std::fs::write(sandbox.alpha.work.join("atlas").join("quokka.txt"), "the quokka-mark here\n").unwrap();
    std::fs::write(sandbox.alpha.work.join("notes").join("quokka-notes.md"), "Notes: quokka-mark\n").unwrap();
    let bulk = extra.join("bulk");
    std::fs::create_dir_all(&bulk).unwrap();
    std::fs::write(bulk.join("left-out.txt"), "quokka-mark, excluded\n").unwrap();
    add_folder_to_atlas(&sandbox, &extra);

    let tty = sandbox.started(200, 36);
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('s'), Key::Char('p')]);
    tty.wait_for("Project atlas's folders, in workspace alpha");
    tty.type_text("quokka-mark");
    tty.keys(&[Key::Tab, Key::Tab]);
    tty.type_text("bulk/**");
    tty.key(Key::Enter);
    let shot = tty.wait_for("2 results in 2 files for “quokka-mark” in atlas");
    for text in ["quokka.txt  atlas", "found.txt  extra", "1: the quokka-mark here", "2: second has quokka-mark in it"]
    {
        assert!(shot.contains(text), "{text}:\n{}", shot.text());
    }
    assert!(!shot.contains("quokka-notes.md"), "notes is another project:\n{}", shot.text());

    // Enter on found.txt's hit opens it at line 2, column 12.
    tty.keys(&[Key::Down, Key::Down, Key::Down, Key::Enter]);
    tty.wait_until("found.txt at its hit", |shot| {
        shot.contains("second has quokka-mark in it") && shot.contains("2:12")
    });
    let shot = tty.shot();
    assert!(shot.contains("Find in files"), "the results tab is kept:\n{}", shot.text());

    // The workspace scope, from the results tab: notes too.
    tty.click(shot.locate("Find in files"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('s'), Key::Char('p')]);
    tty.wait_for("Project atlas's folders, in workspace alpha");
    tty.key(Key::Alt('w'));
    tty.wait_for("Every folder of workspace alpha, from project atlas");
    tty.key(Key::Enter);
    let shot = tty.wait_for("3 results in 3 files for “quokka-mark” in every folder of alpha");
    assert!(shot.contains("quokka-notes.md  notes"), "{}", shot.text());

    // More matching lines than the limit: the note and the count.
    tty.keys(&[Key::Ctrl('k'), Key::Char('s'), Key::Char('p')]);
    tty.wait_for("Every folder of workspace alpha");
    tty.key(Key::Alt('w'));
    for _ in 0.."quokka-mark".len() {
        tty.key(Key::Backspace);
    }
    tty.type_text("manymark");
    tty.key(Key::Enter);
    let shot = tty.wait_for("Stopped at the result limit: 1000 results in 1 file; refine the search to see the rest");
    assert!(shot.contains("many.txt  extra"), "{}", shot.text());
}

/// Find in files 3 in the built `scry tui` (plan Phases 07 and 12): a
/// search is caught running and cancelled with Esc, whatever the
/// machine's speed: `SCRYNE_TEST_HOLD_SEARCH=1` has the search read
/// nothing the daemon sends until it is stopped, so it is never over
/// before Esc arrives, and the stop still asks the daemon to cancel.
#[test]
fn find_in_files_cancels_a_search_held_running() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started_with(200, 36, "unicode", &[("SCRYNE_TEST_HOLD_SEARCH", "1")]);
    tty.click(tty.shot().locate("atlas"));
    tty.keys(&[Key::Ctrl('k'), Key::Char('s'), Key::Char('p')]);
    tty.wait_for("Project atlas's folders, in workspace alpha");
    tty.type_text("never-found-here");
    tty.key(Key::Enter);
    let shot = tty.wait_for("Searching atlas for “never-found-here”…");
    assert!(shot.contains("Esc cancels"), "{}", shot.text());
    tty.key(Key::Esc);
    tty.wait_for("Cancelled after 0 results in 0 files");
}

/// Whether the navigator, at the screen's left, has `name`'s row selected.
fn selected_in_nav(shot: &Shot, name: &str) -> bool {
    shot.lines().iter().any(|line| line.starts_with('›') && line.contains(&format!("· {name}")))
}

/// Collapses atlas's folder `a` and narrows its Files to README, which
/// hides `a/b/c/deep.md`.
fn hide_deep(tty: &scryne_integration_tests::Tty) {
    let shot = tty.shot();
    if shot.contains("▾ a") {
        tty.click(shot.locate("▾ a"));
        tty.key(Key::Left);
        tty.wait_for("▸ a");
    }
    let field = tty.shot().locate("⌕ filter");
    tty.click((field.0 + 2, field.1));
    tty.type_text("README");
    tty.wait_until("the name filter", |shot| shot.contains("⌕ README") && !shot.contains("▸ a"));
}

/// Find in files 6 in the built `scry tui` (plan Phase 07): Reveal in
/// Files, from a result's menu and then from the file's tab, finds
/// `a/b/c/deep.md` in collapsed folders under a name filter that hides
/// it: the filter set to All, the folders expanded, its row selected and
/// on screen.
#[test]
fn reveal_in_files_from_a_result_and_from_a_tab_shows_a_file_three_folders_down() {
    let sandbox = Sandbox::new();
    let deep = sandbox.alpha.work.join("atlas").join("a").join("b").join("c");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("deep.md"), "# Deep\n\nThe deepmark line.\n").unwrap();
    let tty = sandbox.started(140, 30);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("⌕ filter");
    hide_deep(&tty);

    // From a result's menu.
    tty.keys(&[Key::Ctrl('k'), Key::Char('s'), Key::Char('p')]);
    tty.wait_for("Project atlas's folders");
    tty.type_text("deepmark");
    tty.key(Key::Enter);
    let shot = tty.wait_for("1 result in 1 file for “deepmark” in atlas");
    tty.right_click(shot.locate("3: The deepmark line."));
    tty.click(tty.menu_entry(&shot, "Reveal in Files"));
    let shot = tty.wait_until("deep.md selected", |shot| selected_in_nav(shot, "deep.md"));
    assert!(shot.contains("⌕ filter") && shot.contains("▾ a") && shot.contains("▾ c"), "{}", shot.text());

    // From its tab, once hidden again.
    tty.click(shot.locate("Find in files"));
    tty.key(Key::Enter);
    tty.wait_for("Following file");
    hide_deep(&tty);
    let shot = tty.wait_until("deep.md selected nowhere", |shot| !selected_in_nav(shot, "deep.md"));
    tty.right_click(shot.locate("· deep.md ×"));
    tty.click(tty.menu_entry(&shot, "Reveal in Files"));
    let shot =
        tty.wait_until("deep.md selected again", |shot| selected_in_nav(shot, "deep.md") && shot.contains("⌕ filter"));
    assert!(shot.contains("▾ b"), "{}", shot.text());
}

/// Waits up to 30 s for `sandbox`'s recovery store to hold `count` records
/// and, among them, a hidden one exactly when `hidden`.
fn wait_for_records(sandbox: &Sandbox, count: usize, hidden: bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let records = sandbox.draft_records();
        let any_hidden = records.iter().any(|path| {
            std::fs::read(path).is_ok_and(|bytes| bytes.windows(13).any(|window| window == br#""hidden":true"#))
        });
        if records.len() == count && any_hidden == hidden {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "{} records, one hidden {any_hidden}", records.len());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// New file and scratches 2–4 in the built `scry tui` (plan Phase 08):
/// two scratches typed in atlas; the first closed, asking nothing, and
/// `scry tui` killed; started again, it is still hidden, listed in atlas's
/// Scratch group, and opens there with its text; Discard scratch… from
/// the second's row removes it, and after another restart it is gone.
#[test]
fn a_closed_scratch_stays_hidden_across_a_crash_reopens_from_its_group_and_discard_removes_another() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(140, 32);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.key(Key::Ctrl('n'));
    tty.wait_for("Scratch-1 in atlas: no file");
    tty.type_text("Kept in scratch.");
    sandbox.wait_for_draft("Kept in scratch.");
    tty.key(Key::Ctrl('n'));
    tty.wait_for("Scratch-2 in atlas: no file");
    tty.type_text("Thrown away.");
    sandbox.wait_for_draft("Thrown away.");

    tty.click(tty.shot().locate("Scratch-1 ×"));
    tty.key(Key::Ctrl('w'));
    let shot = tty.wait_until("Scratch-1 hidden", |shot| {
        !shot.contains("Scratch-1 ×") && shot.contains("Scratch-1  Kept in scratch.")
    });
    assert!(!shot.contains("Close an unsaved draft?"), "{}", shot.text());
    assert!(shot.contains("SCRATCH") && shot.contains("Scratch-2  Thrown away."), "{}", shot.text());
    wait_for_records(&sandbox, 2, true);

    sandbox.crash(&tty);
    drop(tty);
    let again = sandbox.started(140, 32);
    let shot = again.wait_for("Scratch-1  Kept in scratch.");
    assert!(!shot.contains("Scratch-1 ×") && shot.contains("Scratch-2 ×"), "still hidden:\n{}", shot.text());
    again.click(shot.locate("Scratch-1  Kept"));
    again.key(Key::Enter);
    again.wait_until("Scratch-1 open again", |shot| {
        shot.contains("Scratch-1 ×") && shot.lines().iter().any(|line| line.contains("1 Kept in scratch."))
    });
    wait_for_records(&sandbox, 2, false);

    let before = again.shot();
    again.right_click(before.locate("Scratch-2  Thrown"));
    again.click(again.menu_entry(&before, "Discard scratch…"));
    again.wait_for("Scratch-2 in atlas has 1 line.");
    again.key(Key::Char('d'));
    let shot = again.wait_for("Discarded Scratch-2");
    assert!(!shot.contains("Scratch-2 ×") && !shot.contains("Thrown away."), "{}", shot.text());
    wait_for_records(&sandbox, 1, false);

    sandbox.crash(&again);
    drop(again);
    let third = sandbox.started(140, 32);
    let shot = third.wait_for("Scratch-1 ×");
    assert!(!shot.contains("Scratch-2"), "gone for good:\n{}", shot.text());
}

/// The status line, the screen's last row.
fn status_line(shot: &Shot) -> String {
    shot.line(shot.size().1 - 1)
}

/// New file and scratches 5 and 6 in the built `scry tui` (plan Phase 09):
/// a scratch typed in atlas is saved with Save as, through the location
/// browser, into a new folder of beacon in beta. The file is there with
/// its text, the Scratch group is gone, New agent here from the file
/// starts in that folder, and a shell started there `cat`s it.
#[test]
fn a_scratch_saved_as_into_a_new_folder_of_beacon_is_that_file_where_an_agent_and_a_shell_start() {
    let sandbox = Sandbox::with_agent_in_beta();
    let tty = sandbox.started(160, 40);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.key(Key::Ctrl('n'));
    tty.wait_for("Scratch-1 in atlas: no file");
    tty.type_text("Saved from a scratch.\r");
    sandbox.wait_for_draft("Saved from a scratch.");
    tty.wait_for("SCRATCH");

    // Save is Save as for a scratch: from atlas's folders up to the
    // workspaces, then beta, beacon, its folder and the name.
    tty.key(Key::Ctrl('s'));
    tty.wait_for("To: alpha › atlas › choose a folder");
    tty.key(Key::Left);
    tty.wait_for("To: alpha › choose a project");
    tty.key(Key::Left);
    tty.wait_for("To: choose a workspace");
    tty.key(Key::Down);
    tty.key(Key::Enter);
    tty.wait_for("To: beta › choose a project");
    tty.key(Key::Enter);
    tty.wait_for("To: beta › beacon › choose a folder");
    tty.key(Key::Enter);
    tty.wait_for("✓ Save here:");
    tty.key(Key::Enter);
    tty.wait_for("Name: Scratch-1▏");
    for _ in 0.."Scratch-1".len() {
        tty.key(Key::Backspace);
    }
    tty.type_text("drafts/plan.md");
    tty.wait_for("Name: drafts/plan.md▏");
    tty.key(Key::Enter);
    let shot = tty.wait_for("Saved Scratch-1 as");
    assert!(!shot.contains("SCRATCH"), "the Scratch group is gone:\n{}", shot.text());
    let file = sandbox.beta.work.join("beacon").join("drafts").join("plan.md");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Saved from a scratch.\n");
    tty.wait_for("plan.md ×");

    // New agent here, from the file's text, starts in its folder.
    let drafts = format!("beacon{}drafts", std::path::MAIN_SEPARATOR);
    let before = tty.shot();
    tty.right_click(before.locate("Saved from a scratch."));
    tty.click(tty.menu_entry(&before, "New agent here"));
    let shot = tty.wait_for("Add an agent");
    tty.click(shot.locate("Fixture agent"));
    tty.wait_for("fixture agent: reading the fixtures");
    tty.wait_until("the agent focused, running in beacon's drafts", |shot| {
        status_line(shot).contains("Input → agent") && status_line(shot).contains(&drafts)
    });

    // A shell started there reads the file.
    #[cfg(unix)]
    {
        tty.click(tty.shot().locate("plan.md ×"));
        let before = tty.wait_for("Saved from a scratch.");
        tty.right_click(before.locate("Saved from a scratch."));
        tty.click(tty.menu_entry(&before, "New shell here"));
        tty.wait_until("the shell focused in beacon's drafts", |shot| {
            status_line(shot).contains("Input → shell") && status_line(shot).contains(&drafts)
        });
        tty.wait_for("control free");
        tty.type_text("cat plan.md\r");
        // The row under the command's: the navigator's rows share the
        // shell's screen rows, and Documents shows the same text.
        tty.wait_until("cat shows the file", |shot| {
            shot.lines()
                .windows(2)
                .any(|pair| pair[0].contains("cat plan.md") && pair[1].contains("Saved from a scratch."))
        });
    }
}
