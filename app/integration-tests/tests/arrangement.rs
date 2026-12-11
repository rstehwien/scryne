//! Spec 019's arrangement end to end: the built `scry tui` in a terminal
//! session of the sandbox's host daemon, against its temporary workspaces.
//! The Layout button and its menu, Join, Maximize and its exits, Close
//! area with its return when something routes there, tab overflow, Go to
//! tab, a middle click closing a tab, and Go to attention; menu and palette
//! rows that show their label and key, the status line saying the rest;
//! the mouse alone opening, wheeling and clicking the Ctrl+K menu, the
//! palette and a context menu; a right-click focusing the panel it lands in;
//! New agent here from a document starting in its folder, New shell with
//! no shell profile saying how to add one, and New agent here listing an
//! agent detected on the login `PATH`, whose menu copies its settings entry,
//! and one installed after the daemon started only after Detect profiles.

use scryne_integration_tests::{Button, Key, Pointer, Sandbox, Shot, Tty};

/// Activates atlas until its files are listed, then opens README.md in
/// Documents, focused.
fn open_readme(tty: &Tty) {
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.click(tty.wait_for("· README.md").locate("README.md"));
    tty.key(Key::Enter);
    tty.wait_for("A fixture repository for the Scry TUI");
}

/// Clicks the status line's Layout button, then the Layout menu's row
/// `label`.
fn layout_menu(tty: &Tty, label: &str) {
    tty.click(tty.shot().locate("⊞ Layout"));
    let shot = tty.wait_for("Reset layout");
    assert!(shot.contains("Switch layout…") && shot.contains("Split right"), "{}", shot.text());
    tty.click(shot.locate(label));
    tty.wait_gone("Reset layout");
}

/// The top row, where the default layout's Documents and Agents strips are.
fn top(shot: &Shot) -> String {
    shot.line(0)
}

/// Spec acceptance 2, Join: from the Layout button, the focused Documents
/// joins Terminals, its tab going with it.
#[test]
fn join_from_the_layout_button_merges_documents_into_terminals() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    assert!(top(&tty.shot()).contains("Documents"), "{}", tty.shot().text());
    layout_menu(&tty, "Join");
    let shot = tty.wait_until("Documents joined into Terminals", |shot| {
        !top(shot).contains("Documents") && top(shot).contains("Terminals")
    });
    assert!(top(&shot).contains("README.md"), "the tab went with it:\n{}", shot.text());
    assert!(shot.contains("A fixture repository for the Scry TUI"), "{}", shot.text());
}

/// Spec acceptance 2, Join: dragging Documents' last tab to Agents joins
/// the emptied Documents away.
#[test]
fn dragging_out_a_groups_last_tab_joins_the_group_away() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    let tab = tty.shot().locate("README.md");
    let agents = tty.shot().locate("Agents is empty.");
    tty.drag(tab, &[(tab.0 + 4, tab.1 + 3), (agents.0 + 4, agents.1 + 6)]);
    let shot = tty.wait_until("README.md in Agents, Documents joined away", |shot| {
        !shot.contains("Agents is empty.") && !top(shot).contains("Documents")
    });
    let (col, row) = shot.locate("README.md");
    let agents = top(&shot).find("Agents").expect("Agents' strip");
    assert!(row == 0 && usize::from(col) > 60 && agents > 60, "README.md is in Agents:\n{}", shot.text());
}

/// Spec acceptance 2, Maximize and its exits: from the Layout button the
/// focused group fills all but the navigator; its restore mark restores;
/// maximized again by Ctrl+K w a, focusing the navigator restores.
#[test]
fn maximize_fills_all_but_the_navigator_until_restored_or_focus_moves() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    layout_menu(&tty, "Maximize");
    let shot = tty.wait_gone("Agents is empty.");
    assert!(shot.contains("Projects") && shot.contains("atlas"), "the navigator stays:\n{}", shot.text());
    assert!(top(&shot).contains("Documents ⊟"), "the restore mark:\n{}", shot.text());

    // The restore mark restores.
    tty.click(shot.locate("⊟"));
    let shot = tty.wait_for("Agents is empty.");
    assert!(!shot.contains("⊟"), "{}", shot.text());

    // Maximized again, then the navigator focused: restored.
    tty.keys(&[Key::Ctrl('k'), Key::Char('w'), Key::Char('a')]);
    tty.wait_gone("Agents is empty.");
    tty.click(tty.shot().locate("beacon"));
    let shot = tty.wait_for("Agents is empty.");
    assert!(!shot.contains("⊟") && shot.contains("Input → Projects navigator"), "{}", shot.text());
}

/// Spec acceptance 2, Close area: Documents closed in atlas returns when a
/// file opens there.
#[test]
fn a_closed_area_returns_when_a_file_routes_there() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("· README.md");
    tty.wait_for("Documents is empty.");
    tty.keys(&[Key::Ctrl('k'), Key::Char('w'), Key::Char('h')]);
    tty.wait_for("Close area");
    tty.type_text("documents");
    tty.key(Key::Enter);
    let shot = tty.wait_gone("Documents is empty.");
    assert!(!top(&shot).contains("Documents"), "{}", shot.text());

    tty.click(shot.locate("README.md"));
    tty.key(Key::Enter);
    let shot = tty.wait_for("A fixture repository for the Scry TUI");
    assert!(top(&shot).contains("Documents"), "Documents is back:\n{}", shot.text());
}

/// Opens `path` through Find file, typing its name, and keeps its tab
/// once `shown` is drawn.
fn open_kept(tty: &Tty, path: &str, shown: &str) {
    let name = path.rsplit('/').next().unwrap_or(path);
    tty.keys(&[Key::Ctrl('p'), Key::Backspace]);
    tty.type_text(name);
    tty.wait_for(path);
    tty.key(Key::Enter);
    tty.wait_for(shown);
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('k')]);
    tty.wait_for(&format!("{name} ×"));
}

/// Go to tab: chooses the tab whose name holds `name`.
fn go_to_tab(tty: &Tty, name: &str) {
    tty.keys(&[Key::Ctrl('k'), Key::Char('w'), Key::Char('o')]);
    tty.wait_for("Go to tab");
    tty.type_text(name);
    tty.key(Key::Enter);
    tty.wait_gone("Go to tab");
}

/// Spec Tabs 1 and 2, acceptance 2: Documents' tabs overflow its strip,
/// the active one in view; `‹` scrolls back a tab at a time; Go to tab
/// brings a tab scrolled out back into view, and switches across groups.
#[test]
fn tabs_that_overflow_scroll_by_their_caps_and_go_to_tab_switches_across_groups() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('k')]);
    tty.wait_for("README.md ×");
    open_kept(&tty, "src/routes.rs", "Rust");
    open_kept(&tty, "docs/design.md", "Input → document design.md");
    open_kept(&tty, "tools/tasks.py", "Input → document tasks.py");
    let shot = tty.wait_until("Documents' strip overflows", |shot| top(shot).contains('‹'));
    assert!(
        top(&shot).contains("tasks.py") && !top(&shot).contains("README.md"),
        "the active tab in view:\n{}",
        shot.text()
    );

    // `‹` scrolls back a tab at a time until README.md shows.
    for _ in 0..4 {
        if top(&tty.shot()).contains("README.md") {
            break;
        }
        let before = top(&tty.shot());
        tty.click(tty.shot().locate("‹"));
        tty.wait_until("the strip scrolled", |shot| top(shot) != before);
    }
    let shot = tty.shot();
    assert!(top(&shot).contains("README.md") && !top(&shot).contains("tasks.py"), "{}", shot.text());

    // Go to tab: tasks.py back in view, then Projects in another group.
    go_to_tab(&tty, "tasks");
    tty.wait_until("tasks.py in view", |shot| top(shot).contains("tasks.py"));
    tty.wait_for("Input → document tasks.py");
    go_to_tab(&tty, "projects");
    tty.wait_for("Input → Projects navigator");
    go_to_tab(&tty, "routes");
    tty.wait_for("Input → document routes.rs");
}

/// Spec Tabs 3, acceptance 2: a middle click on a tab closes it, as its `×`
/// and Close do.
#[test]
fn a_middle_click_closes_a_tab() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    tty.keys(&[Key::Ctrl('k'), Key::Char('f'), Key::Char('k')]);
    tty.wait_for("README.md ×");
    open_kept(&tty, "src/routes.rs", "Rust");
    let tab = tty.shot().locate("README.md ×");
    // SGR button 1: the middle button.
    tty.pointer(Pointer::Press(Button::Middle), tab);
    tty.pointer(Pointer::Release(Button::Middle), tab);
    let shot = tty.wait_until("README.md's tab closed", |shot| !top(shot).contains("README.md"));
    assert!(top(&shot).contains("routes.rs"), "only the tab under the pointer:\n{}", shot.text());
}

/// Spec Attention 1, acceptance 2: Go to attention focuses the panel with
/// the item that needs input selected, so Enter opens it at once.
#[test]
fn go_to_attention_selects_the_item_that_needs_input() {
    let sandbox = Sandbox::new();
    // A session of atlas that asks a question.
    let program: &[&str] =
        if cfg!(windows) { &["ping.exe", "-t", "127.0.0.1"] } else { &["/bin/sh", "-c", "exec cat"] };
    let atlas = sandbox.alpha.work.join("atlas");
    let atlas = atlas.to_str().unwrap().trim_start_matches(r"\\?\");
    let projects =
        scryne_integration_tests::out(&sandbox.alpha.scry_ok(&["--connection", "alpha", "project", "list"], ""));
    let project =
        projects.lines().find(|line| line.contains("\tatlas")).unwrap().split('\t').next().unwrap().to_string();
    let mut args =
        vec!["--connection", "alpha", "new", "--project", &project, "--cwd", atlas, "--label", "asker", "--"];
    args.extend_from_slice(program);
    let created = scryne_integration_tests::out(&sandbox.alpha.scry_ok(&args, ""));
    let session = created.split('\t').next().unwrap().trim().to_string();
    let report = ["--connection", "alpha", "report", "blocked", "--kind", "question", "--session", &session];
    sandbox.alpha.scry_ok(&[&report[..], &["--message", "Which way?"]].concat(), "");
    let tty = sandbox.started(120, 32);
    tty.wait_for("? alpha · atlas · asker");
    tty.keys(&[Key::Ctrl('k'), Key::Char('i'), Key::Char('a')]);
    tty.wait_for("Input → Attention");
    // Selected: Enter opens it.
    tty.key(Key::Enter);
    tty.wait_until("the asker's tab", |shot| shot.contains("Terminals") && !shot.contains("Terminals is empty."));
    // A shell the daemon saw ask a question: still a shell.
    tty.wait_for("Input → shell ask");
}

/// The status line, the screen's last row.
fn status(shot: &Shot) -> String {
    shot.line(shot.size().1 - 1)
}

/// Spec acceptance 4: rows of a Ctrl+K category, a context menu and the
/// palette show their label and key only; the hovered row, else the
/// selected one, puts its description, or a disabled row's reason, in the
/// status line, before and after a click on it.
#[test]
fn menu_and_palette_rows_show_label_and_key_and_the_status_line_says_the_rest() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(140, 32);
    let reason = "select an open document first";

    // A Ctrl+K category: the selected Find file, then the disabled Save,
    // with no document open, hovered and clicked.
    tty.keys(&[Key::Ctrl('k'), Key::Char('f')]);
    let shot = tty.wait_for("Ctrl+K f Files");
    assert_eq!(shot.key_after(" Find file"), "o", "{}", shot.text());
    assert_eq!(shot.key_after(" Save"), "s", "no reason beside it:\n{}", shot.text());
    let shot = tty.wait_until("Find file's description", |shot| status(shot).contains("   Every file under"));
    let save = shot.locate(" Save");
    tty.hover((save.0 + 2, save.1));
    tty.wait_until("Save's reason", |shot| status(shot).contains(&format!("   {reason}")));
    tty.click((save.0 + 2, save.1));
    let shot = tty.wait_until("the reason after the click", |shot| status(shot).contains(&format!("Save: {reason}")));
    assert!(shot.contains("Ctrl+K f Files"), "the menu stays open:\n{}", shot.text());
    tty.key(Key::Esc);
    tty.wait_gone("Ctrl+K f Files");
    // A second Esc clears the notice.
    tty.key(Key::Esc);
    tty.wait_until("the notice cleared", |shot| !status(shot).contains(reason));

    // A context menu: rows with their keys; hovering one says what it does.
    tty.right_click(tty.shot().locate("atlas"));
    let shot = tty.wait_for("Activate project");
    assert_eq!(shot.key_after(" Activate project"), "Ctrl+K p a", "{}", shot.text());
    let activate = shot.locate(" Activate project");
    tty.hover((activate.0 + 2, activate.1));
    tty.wait_until("Activate project's description", |shot| status(shot).contains("   Expand it and show its tabs"));
    tty.key(Key::Esc);
    tty.wait_gone("Activate project");

    // The palette: no category beside a row; the disabled row's reason.
    tty.key(Key::Ctrl('p'));
    tty.wait_for("Search: >");
    tty.type_text("save");
    let shot = tty.wait_for("› Save");
    assert_eq!(shot.key_after("› Save"), "Ctrl+K f s · Ctrl+S", "only its keys:\n{}", shot.text());
    tty.wait_until("the selected row's reason", |shot| status(shot).contains(&format!("   {reason}")));
    tty.click(shot.locate("› Save"));
    let shot = tty.wait_until("the reason after the click", |shot| status(shot).contains(&format!("Save: {reason}")));
    assert!(shot.contains("› Save"), "the palette stays open:\n{}", shot.text());
}

/// Spec Menus 1 and 3, acceptance 3: with the mouse alone, on a terminal
/// too short for the lists, the `Ctrl+K Commands` keycap opens the menu, a
/// click opens a category, the wheel reaches its last command and a click
/// runs it; the palette's list wheels and a click runs a row; a context
/// menu wheels and a click runs an entry. The document behind never
/// scrolls.
#[test]
fn the_mouse_alone_wheels_and_clicks_the_menu_the_palette_and_a_context_menu() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(100, 14);
    // Set up by keys: atlas active, README.md open in Documents.
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.keys(&[Key::Ctrl('p'), Key::Backspace]);
    tty.type_text("README.md");
    tty.wait_for("› · README.md");
    tty.key(Key::Enter);
    let shot = tty.wait_for("A fixture repository");
    let text = shot.locate("A fixture repository");

    // The keycap opens the Ctrl+K root, too long for fourteen rows; the
    // wheel over its rows, where the navigator is behind, scrolls the menu
    // and not the navigator.
    tty.click(shot.locate("Commands"));
    let shot = tty.wait_for("Command palette");
    assert!(!shot.contains("  Help "), "the root overflows:\n{}", shot.text());
    let target = shot.locate("Target: ");
    let rows = (target.0 + 4, target.1 + 3);
    let below = shot.line(shot.size().1 - 2);
    tty.wheel(rows, -2);
    let shot = tty.wait_gone("Command palette");
    assert!(shot.contains("  Help "), "{}", shot.text());
    assert_eq!(shot.line(shot.size().1 - 2), below, "the navigator never scrolled:\n{}", shot.text());

    // A category, wheeled to its last command, which a click runs.
    tty.click(shot.locate("Views and layout"));
    let shot = tty.wait_for("Ctrl+K w Views and layout");
    assert!(!shot.contains("Theme…"), "{}", shot.text());
    tty.wheel(rows, -10);
    let shot = tty.wait_for("Theme…");
    tty.click(shot.locate("Theme…"));
    let shot = tty.wait_for("Input → Theme");
    assert!(!shot.contains("Ctrl+K w Views and layout"), "the menu closed:\n{}", shot.text());
    tty.key(Key::Esc);
    let shot = tty.wait_for("A fixture repository");
    assert_eq!(shot.locate("A fixture repository"), text, "the document never scrolled:\n{}", shot.text());

    // The palette from its keycap: its list wheels, a click runs a row.
    tty.click(shot.locate("Palette"));
    let shot = tty.wait_for("Search: >");
    let row = shot.locate("Search: >");
    for _ in 0..40 {
        if tty.shot().contains(" About ") {
            break;
        }
        tty.wheel((row.0 + 4, row.1 + 3), -1);
    }
    let shot = tty.wait_for(" About ");
    tty.click(shot.locate(" About "));
    tty.wait_for("Input → About");
    tty.key(Key::Esc);
    let shot = tty.wait_gone("Input → About");
    assert_eq!(shot.locate("A fixture repository"), text, "the document never scrolled:\n{}", shot.text());

    // A context menu on README.md's tab, too long for its room: it wheels
    // over the document, and a click runs an entry shown then.
    tty.right_click(shot.locate("README.md ×"));
    let shot = tty.wait_for("Close others");
    assert!(!shot.contains("More…"), "the menu overflows:\n{}", shot.text());
    tty.wheel(shot.locate("Close others"), -10);
    let shot = tty.wait_for("More…");
    tty.click(shot.locate("Split right"));
    let shot = tty.wait_for("Documents is empty.");
    assert!(shot.contains("A fixture repository"), "the document never scrolled:\n{}", shot.text());
}

/// Spec Context menus 1, acceptance 2: a right-click on README.md's text,
/// with the navigator focused, focuses Documents and opens the Preview
/// text's menu, not its tab's.
#[test]
fn a_right_click_in_an_unfocused_panel_focuses_it() {
    let sandbox = Sandbox::new();
    let tty = sandbox.started(120, 32);
    open_readme(&tty);
    // Ctrl+K ←: the navigator, left of Documents.
    tty.keys(&[Key::Ctrl('k'), Key::Left]);
    let shot = tty.wait_for("Input → Projects navigator");
    tty.right_click(shot.locate("A fixture repository"));
    let shot = tty.wait_for("Add comment here");
    assert!(
        shot.contains("Toggle checkbox") && shot.contains("New shell here") && shot.contains("More…"),
        "the Preview text's menu:\n{}",
        shot.text()
    );
    assert!(!shot.contains("Close others"), "not the tab's:\n{}", shot.text());
    tty.key(Key::Esc);
    tty.wait_for("Input → document README.md");

    // Its tab, right-clicked from the navigator: the tab's menu, Documents
    // focused.
    tty.keys(&[Key::Ctrl('k'), Key::Left]);
    let shot = tty.wait_for("Input → Projects navigator");
    tty.right_click(top(&shot).find("README.md").map(|_| shot.locate("README.md")).expect("README.md's tab"));
    let shot = tty.wait_for("Close others");
    assert!(shot.contains("Reveal in Files") && shot.contains("More…"), "the tab's menu:\n{}", shot.text());
    tty.key(Key::Esc);
    tty.wait_for("Input → document README.md");
}

/// Activates atlas, then opens docs/design.md from the palette, focused.
fn open_design(tty: &Tty) {
    tty.click(tty.shot().locate("atlas"));
    tty.key(Key::Right);
    tty.wait_for("FILES");
    tty.keys(&[Key::Ctrl('p'), Key::Backspace]);
    tty.type_text("design.md");
    tty.wait_for("› · docs/design.md");
    tty.key(Key::Enter);
    tty.wait_for("Input → document design.md");
}

/// Where a context menu's entry opened over a document starts: the
/// rightmost `label` on the screen, since the navigator's rows say the same.
fn menu_entry(shot: &Shot, label: &str) -> (u16, u16) {
    let (cols, rows) = shot.size();
    (0..rows)
        .flat_map(|row| (0..cols).map(move |col| (col, row)))
        .filter(|&(col, row)| shot.has_at(col, row, label))
        .max_by_key(|&(col, _)| col)
        .unwrap_or_else(|| panic!("{label:?} is not on the screen:\n{}", shot.text()))
}

/// Spec Context menus 2, acceptance 2: New agent here from a right-click
/// on a document's text starts the agent in the document's folder, atlas's
/// docs: the status line, naming where the focused agent runs, says so.
#[test]
fn new_agent_here_from_a_documents_right_click_starts_in_its_folder() {
    let sandbox = Sandbox::with_agent();
    let tty = sandbox.started(160, 32);
    open_design(&tty);
    tty.right_click(tty.wait_for("Sequence").locate("Sequence"));
    let shot = tty.wait_for("New agent here");
    tty.click(menu_entry(&shot, "New agent here"));
    let shot = tty.wait_for("Add an agent");
    assert!(shot.contains("› atlas › "), "the picker names the document's project:\n{}", shot.text());
    tty.click(shot.locate("Fixture agent"));
    tty.wait_for("fixture agent: reading the fixtures");
    let docs = format!("atlas{}docs", std::path::MAIN_SEPARATOR);
    let shot = tty.wait_until("the agent focused, running in atlas's docs", |shot| {
        status(shot).contains("Input → agent") && status(shot).contains(&docs)
    });
    assert!(status(&shot).contains("atlas"), "in atlas:\n{}", shot.text());
}

/// Spec Context menus 3 and Settings file 7, acceptance 2: with no shell
/// launch profile, New shell here from a document opens a dialog naming
/// the settings file `daemon.settingsFile` gives on the workspace's host
/// and an example entry, offering Edit workspace settings… and Copy
/// example; Esc closes it.
#[test]
fn new_shell_with_no_shell_profile_says_how_to_add_one() {
    let sandbox = Sandbox::without_a_shell();
    let tty = sandbox.started(140, 32);
    open_design(&tty);
    tty.right_click(tty.wait_for("Sequence").locate("Sequence"));
    let shot = tty.wait_for("New shell here");
    tty.click(menu_entry(&shot, "New shell here"));
    let shot = tty.wait_for("Add a shell profile");
    let file = sandbox.alpha.paths.settings.display().to_string();
    assert!(shot.contains(&file), "the settings file on alpha's host, {file}:\n{}", shot.text());
    let example = shot.contains("[profiles.shell]") && shot.contains(r#"kind = "shell""#);
    assert!(example, "an example table:\n{}", shot.text());
    let offers = ["Edit workspace settings…", "Copy example", "Close"];
    assert!(offers.iter().all(|offer| shot.contains(offer)), "{}", shot.text());
    assert!(!shot.contains("restart"), "a saved file applies at once:\n{}", shot.text());
    tty.key(Key::Esc);
    tty.wait_gone("Add a shell profile");
    tty.wait_for("Input → document design.md");
}

/// Spec Detected launch profiles 6, acceptance 2: alpha with no settings
/// profile and a fixture `claude` on its login `PATH`, detection on, lists
/// Claude Code under New agent here with the program it resolved to; its
/// row's right-click menu copies its settings entry, through the terminal
/// as `scry tui` has no clipboard here.
#[test]
fn new_agent_lists_an_agent_detected_on_the_login_path_and_copies_its_entry() {
    let sandbox = Sandbox::with_detected_agent();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let listed = sandbox.alpha.scry_ok(&["profiles"], "");
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        if listed.contains("claude") {
            assert!(listed.contains("detected"), "{listed}");
            break;
        }
        assert!(std::time::Instant::now() < deadline, "claude was never detected:\n{listed}");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let tty = sandbox.started(160, 32);
    tty.right_click(tty.shot().locate("atlas"));
    let shot = tty.wait_for("New agent here");
    tty.click(shot.locate("New agent here"));
    let shot = tty.wait_for("Add an agent");
    assert!(shot.contains("Claude Code") && shot.contains("detected · "), "{}", shot.text());
    let path = sandbox.detected_agent();
    let folder = path.parent().unwrap().file_name().unwrap().to_str().unwrap();
    let shown = format!("{folder}{}{}", std::path::MAIN_SEPARATOR, path.file_name().unwrap().to_str().unwrap());
    assert!(shot.contains(&shown), "the row shows where it resolved to, {}:\n{}", path.display(), shot.text());
    tty.right_click(shot.locate("Claude Code"));
    let shot = tty.wait_for("Copy settings entry");
    assert!(shot.contains("alpha › Claude Code"), "the menu names the profile:\n{}", shot.text());
    tty.click(shot.locate("Copy settings entry"));
    tty.wait_for("Copied the settings entry through the terminal (OSC 52)");
}

/// 022 Phase 09 (021 Phase 14's finding): with detection on, a fixture
/// agent put on alpha's login `PATH` after its daemon started is not in
/// New agent here until Detect profiles, run from the palette, whose
/// status line names it as appeared.
#[test]
fn an_agent_installed_after_the_daemon_started_is_listed_after_detect_profiles() {
    let sandbox = Sandbox::with_detected_agent();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let listed = sandbox.alpha.scry_ok(&["profiles"], "");
        if String::from_utf8_lossy(&listed.stdout).contains("claude") {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "claude was never detected");
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    sandbox.install_detected("codex");
    let tty = sandbox.started(160, 32);
    let new_agent = || {
        tty.click(tty.shot().locate("atlas"));
        tty.keys(&[Key::Ctrl('k'), Key::Char('a'), Key::Char('n')]);
        tty.wait_for("Add an agent")
    };
    let shot = new_agent();
    assert!(shot.contains("Claude Code") && !shot.contains("Codex"), "not detected yet:\n{}", shot.text());
    tty.key(Key::Esc);
    tty.wait_gone("Add an agent");

    tty.key(Key::Ctrl('p'));
    tty.wait_for("Search: >");
    tty.type_text("detect profiles");
    tty.wait_for("› Detect profiles");
    tty.key(Key::Enter);
    tty.wait_until("the status line names Codex", |shot| {
        status(shot).contains("Detect profiles on alpha: Codex appeared")
    });
    let shot = new_agent();
    assert!(shot.contains("Claude Code") && shot.contains("Codex"), "{}", shot.text());
}
