//! Spec 019's arrangement end to end: the built `scry tui` in a terminal
//! session of the sandbox's host daemon, against its temporary workspaces.
//! The Layout button and its menu, Join, Maximize and its exits, and Close
//! area with its return when something routes there.

use scryne_integration_tests::{Key, Sandbox, Shot, Tty};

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
