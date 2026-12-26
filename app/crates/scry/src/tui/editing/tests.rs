//! Editing on Ratatui's `TestBackend`: one buffer and undo for Source and
//! Preview, rendered edits refused when stale, comments and replies,
//! saves with the draft's starting revision, conflicts and Review, unknown
//! outcomes looked up after reconnecting, and the questions asked before
//! a draft is closed or lost.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use scryne_protocol::types::{Digest, FileVersion, Location};

use super::*;
use crate::tui::app::plain;

use crate::tui::document::{Presentation, Row};
use crate::tui::docview::tests::{
    answer, app, bytes, draw, opened, reads, rows, segments, settle, tab_of, target, temporary, version,
};
use crate::tui::fetch::{Fetched, FileCommand, FileNews};
use crate::tui::markdown::Piece;
use crate::tui::model::{Link, Message, Update};
use crate::tui::scripted::{Scenario, Script};

const PATH: &str = "/s/atlas/README.md";
const TEXT: &str = "# Notes\n\nFirst paragraph.\n\n- [ ] one\n- [x] two\n\n> **Question:** Why?\n\nLast line.\n";

fn key() -> DocKey {
    ("alpha".into(), PATH.into())
}

fn press(app: &mut App, code: KeyCode) -> Vec<Effect> {
    app.key(plain(code))
}

fn ctrl(app: &mut App, code: KeyCode) -> Vec<Effect> {
    app.key(KeyEvent::new(code, KeyModifiers::CONTROL))
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn text_of(app: &App) -> String {
    app.docs()[&key()].text().unwrap().to_string()
}

fn doc(app: &App) -> &Document {
    &app.docs()[&key()]
}

/// Puts Edit's cursor at the start of the first row whose text holds
/// `needle`.
fn select(app: &mut App, needle: &str) {
    let doc = app.documents_mut().get_mut(&key()).unwrap();
    let rendered = doc.rendered().expect("laid out");
    let rows = doc.rows(rendered);
    let piece = rows
        .iter()
        .find_map(|row| match row {
            Row::Line(piece) if matches!(&rendered.pieces[*piece], Piece::Line(line) if line.text().contains(needle)) => {
                Some(*piece)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no row shows {needle}"));
    let at = rendered.offset_of(piece).unwrap();
    doc.buffer.as_mut().unwrap().set_cursor(at);
    doc.placed = true;
}

/// Toggles the checkbox at Edit's cursor.
fn toggle(app: &mut App) {
    app.invoke(Cmd::ToggleCheckbox, target(app, PATH));
    app.take_dirty();
}

fn update(app: &mut App, update: Update) {
    app.apply(Message { workspace: 0, generation: 0, update });
}

fn saves(effects: &[Effect]) -> Vec<SaveRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Save(request)) => Some(request.clone()),
            _ => None,
        })
        .collect()
}

fn lookups(effects: &[Effect]) -> Vec<Id> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Lookup { operation, .. }) => Some(operation.clone()),
            _ => None,
        })
        .collect()
}

fn saved_version(text: &str, revision: &str) -> SaveOutcome {
    SaveOutcome::Saved(Box::new(version(text, revision)))
}

/// Opens the fixture in Edit, laid out.
fn editing_app() -> App {
    let mut app = app();
    opened(&mut app, PATH, TEXT);
    app
}

#[test]
fn source_and_edit_edit_one_buffer_with_one_undo_history() {
    let mut app = editing_app();
    assert!(temporary(&app, PATH));
    assert_eq!(doc(&app).state, State::Following);
    select(&mut app, "one");
    toggle(&mut app);
    assert!(text_of(&app).contains("- [x] one\n- [x] two"), "{}", text_of(&app));
    assert_eq!(doc(&app).state, State::Editing);
    assert!(!temporary(&app, PATH), "editing keeps the tab");
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("[x] one") && shown.contains("Editing draft"), "{shown}");

    // Source shows the same buffer, and typing there shows in Edit.
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    assert!(draw(&mut app).contains("- [x] one"));
    app.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    typed(&mut app, "Zed");
    assert!(text_of(&app).ends_with("Last line.\nZed"));
    assert!(app.cursor().is_some() || draw(&mut app).contains("Zed"));
    app.invoke(Cmd::ShowEdit, target(&app, PATH));
    settle(&mut app);
    assert!(draw(&mut app).contains("Zed"));

    // One undo history: the typing, then the checkbox, whichever view made them.
    ctrl(&mut app, KeyCode::Char('z'));
    assert!(!text_of(&app).contains("Zed"));
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!(text_of(&app), TEXT);
    assert_eq!(doc(&app).state, State::Editing, "undoing to the base stays a draft");
    settle(&mut app);
    assert!(draw(&mut app).contains("[ ] one"));
    ctrl(&mut app, KeyCode::Char('y'));
    assert!(text_of(&app).contains("- [x] one"));
    app.key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL | KeyModifiers::SHIFT));
    assert!(text_of(&app).ends_with("Last line.\nZed"), "Ctrl+Shift+Z redoes too");
}

/// A paste into Source breaks lines at CR, as xterm, VTE and Windows
/// Terminal send a pasted line break, as well as at LF and CR LF.
#[test]
fn a_pasted_cr_lf_or_cr_lf_breaks_a_line_in_source() {
    let mut app = editing_app();
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    app.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    app.paste("\rone\rtwo\nthree\r\nfour");
    assert!(text_of(&app).ends_with("Last line.\n\none\ntwo\nthree\nfour"), "{:?}", text_of(&app));
}

/// With the kitty keyboard protocol's disambiguation pushed (and in
/// Ghostty without it), Ctrl+Shift+Z arrives as `ESC [ 122 ; 6 u`, which
/// crossterm reads as `z` with Control and Shift; a legacy terminal sends
/// Ctrl+Z as the byte 0x1A, read as `z` with Control alone.
#[test]
fn a_disambiguated_ctrl_shift_z_redoes_and_legacy_ctrl_z_undoes() {
    let csi_u = KeyEvent::new_with_kind_and_state(
        KeyCode::Char('z'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        crossterm::event::KeyEventKind::Press,
        crossterm::event::KeyEventState::empty(),
    );
    let legacy = KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(Cmd::bound_to(&csi_u), Some(Cmd::Redo));
    assert_eq!(Cmd::bound_to(&legacy), Some(Cmd::Undo));
    let palette = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL | KeyModifiers::SHIFT);
    assert_eq!(Cmd::bound_to(&palette), Some(Cmd::Palette), "Ctrl+Shift+P, as CSI u");

    let mut app = editing_app();
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    app.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    typed(&mut app, "Zed");
    app.key(legacy);
    assert_eq!(text_of(&app), TEXT, "0x1A undoes");
    app.key(csi_u);
    assert!(text_of(&app).ends_with("Last line.\nZed"), "CSI u Ctrl+Shift+Z redoes");
}

/// Spec 022, Terminal checks 4: a terminal without the kitty keyboard
/// protocol sends Ctrl+Shift+Z as Ctrl+Z (0x1A), so it undoes as Ctrl+Z
/// does, and Ctrl+Y redoes.
#[test]
fn without_the_protocol_ctrl_shift_z_undoes_as_ctrl_z_and_ctrl_y_redoes() {
    let mut app = editing_app();
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    app.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    typed(&mut app, "Zed");
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    app.key(ctrl('z'));
    assert_eq!(text_of(&app), TEXT, "Ctrl+Shift+Z, sent as Ctrl+Z, undoes");
    app.key(ctrl('y'));
    assert!(text_of(&app).ends_with("Last line.\nZed"), "Ctrl+Y redoes");
    app.key(ctrl('z'));
    assert_eq!(text_of(&app), TEXT, "and undoes again");
}

/// The screen cell showing `needle` first.
fn cell_of(app: &mut App, needle: &str) -> (u16, u16) {
    let shown = draw(app);
    let (y, line) = shown.lines().enumerate().find(|(_, line)| line.contains(needle)).expect("shown");
    let x = line.find(needle).map(|byte| line[..byte].chars().count()).unwrap();
    (u16::try_from(x).unwrap(), u16::try_from(y).unwrap())
}

fn click(app: &mut App, button: crossterm::event::MouseButton, (column, row): (u16, u16)) -> Vec<Effect> {
    use crossterm::event::{MouseEvent, MouseEventKind};
    app.mouse(MouseEvent { kind: MouseEventKind::Down(button), column, row, modifiers: KeyModifiers::NONE })
}

#[test]
fn right_click_selects_the_block_in_edit_so_its_menu_acts_on_it() {
    use crossterm::event::MouseButton;
    let mut app = editing_app();
    app.focus_group("projects");
    select(&mut app, "First paragraph");
    let at = cell_of(&mut app, "[ ] one");
    click(&mut app, MouseButton::Right, at);
    let Some(Overlay::Context(menu)) = app.overlay() else { panic!("no context menu") };
    assert_eq!(menu.target.item, Item::File { workspace: "alpha".into(), path: PATH.into() });
    assert!(menu.commands().contains(&Cmd::ToggleCheckbox));
    draw(&mut app);
    let toggle = app.hits().iter().find(|(_, hit)| *hit == Hit::Context(Cmd::ToggleCheckbox)).unwrap().0;
    click(&mut app, MouseButton::Left, (toggle.x + 1, toggle.y));
    assert!(text_of(&app).contains("- [x] one\n- [x] two"), "the block under the pointer: {}", text_of(&app));
    // Add comment, from the menu on another block, goes after that block.
    settle(&mut app);
    let at = cell_of(&mut app, "Last line.");
    click(&mut app, MouseButton::Right, at);
    draw(&mut app);
    let add = app.hits().iter().find(|(_, hit)| *hit == Hit::Context(Cmd::AddComment)).unwrap().0;
    click(&mut app, MouseButton::Left, (add.x + 1, add.y));
    assert!(matches!(app.overlay(), Some(Overlay::Comment(_))), "{:?}", app.overlay().map(Overlay::name));
}

#[test]
fn a_stale_rendered_target_never_edits_another_block() {
    let mut app = editing_app();
    select(&mut app, "one");
    // Another view's edit moves every block, and the cursor, before Edit is
    // laid out again.
    app.documents_mut()
        .get_mut(&key())
        .unwrap()
        .edit(|buffer| {
            buffer.set_cursor(0);
            buffer.insert("Intro\n\n- [ ] zero\n\n");
            true
        })
        .unwrap();
    let before = text_of(&app);
    // The command finds the block at the cursor in the text as it is now.
    toggle(&mut app);
    assert_eq!(text_of(&app), before, "nothing was toggled");
    assert!(app.notice().unwrap_or_default().contains("not on a task"), "{:?}", app.notice());
    select(&mut app, "one");
    toggle(&mut app);
    assert_eq!(text_of(&app), before.replace("- [ ] one", "- [x] one"));
    assert!(text_of(&app).contains("- [ ] zero"), "the block that moved under it is untouched");

    // A comment opened before the text moved is refused at its first character.
    settle(&mut app);
    select(&mut app, "First paragraph");
    app.invoke(Cmd::AddComment, target(&app, PATH));
    assert!(matches!(app.overlay(), Some(Overlay::Comment(_))));
    app.documents_mut()
        .get_mut(&key())
        .unwrap()
        .edit(|buffer| {
            buffer.set_cursor(0);
            buffer.insert("Moved\n\n");
            true
        })
        .unwrap();
    let before = text_of(&app);
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(text_of(&app), before);
    assert!(app.overlay().is_none());
    assert!(app.notice().unwrap_or_default().starts_with("Comment not added"), "{:?}", app.notice());
}

#[test]
fn comments_and_replies_are_blockquotes_typed_into_the_buffer() {
    let mut app = editing_app();
    select(&mut app, "First paragraph");
    app.invoke(Cmd::AddComment, target(&app, PATH));
    let generation = doc(&app).generation;
    assert!(matches!(app.overlay(), Some(Overlay::Comment(comment)) if !comment.reply));
    assert_eq!((doc(&app).state, doc(&app).generation), (State::Following, generation), "opening changes nothing");
    assert!(draw(&mut app).contains("Add comment here"));
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "Hi");
    assert!(text_of(&app).contains("First paragraph.\n\n> **Note:** Hi\n\n- [ ] one"), "{}", text_of(&app));
    assert_eq!(doc(&app).state, State::Editing);
    press(&mut app, KeyCode::Enter);
    typed(&mut app, "x");
    assert!(text_of(&app).contains("> **Note:** Hi\n> x\n"));
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    assert!(text_of(&app).contains("> **Note:** Hi\n\n- [ ] one"), "{}", text_of(&app));
    press(&mut app, KeyCode::Esc);
    assert!(app.overlay().is_none());
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("> **Note:** Hi"), "its line is open: {shown}");
    // The comment's typing undoes with the shared history, a few steps at a time.
    let mut undone = 0;
    while text_of(&app) != TEXT && undone < 6 {
        ctrl(&mut app, KeyCode::Char('z'));
        undone += 1;
    }
    assert_eq!(text_of(&app), TEXT, "after {undone} undos");

    // A reply goes inside the quoted comment, one level deeper.
    settle(&mut app);
    select(&mut app, "Question");
    app.invoke(Cmd::Reply, target(&app, PATH));
    assert!(matches!(app.overlay(), Some(Overlay::Comment(comment)) if comment.reply));
    typed(&mut app, "ok");
    press(&mut app, KeyCode::Esc);
    assert!(text_of(&app).contains("> **Question:** Why?\n>\n> > **Reply:** ok\n\nLast line."), "{}", text_of(&app));
    settle(&mut app);
    assert!(draw(&mut app).contains("> > **Reply:** ok"));
}

#[test]
fn save_sends_the_drafts_starting_revision_and_a_confirmed_save_follows_the_file() {
    let mut app = editing_app();
    select(&mut app, "one");
    toggle(&mut app);
    let effects = ctrl(&mut app, KeyCode::Char('s'));
    let [request] = &saves(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(request.expected.as_ref().map(Id::as_str), Some("rev1"));
    assert_eq!(request.bytes.as_slice(), text_of(&app).as_bytes());
    assert!(draw(&mut app).contains("saving…"));
    assert_eq!(saves(&ctrl(&mut app, KeyCode::Char('s'))).len(), 0);
    assert_eq!(app.notice(), Some("Save: a save is under way"));

    // Typing goes on while it saves; the older save never marks it saved.
    settle(&mut app);
    select(&mut app, "two");
    toggle(&mut app);
    let submitted = String::from_utf8(request.bytes.to_vec()).unwrap();
    update(
        &mut app,
        Update::Saved { operation: request.operation.clone(), outcome: saved_version(&submitted, "rev2") },
    );
    assert_eq!(doc(&app).state, State::Editing);
    assert_eq!(doc(&app).content.as_ref().unwrap().version.revision.as_str(), "rev2");
    assert_eq!(&*doc(&app).content.as_ref().unwrap().text, submitted.as_str());

    let effects = ctrl(&mut app, KeyCode::Char('s'));
    let [request] = &saves(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(request.expected.as_ref().map(Id::as_str), Some("rev2"));
    let outcome = saved_version(&text_of(&app), "rev3");
    update(&mut app, Update::Saved { operation: request.operation.clone(), outcome });
    assert_eq!(doc(&app).state, State::Following);
    assert!(!temporary(&app, PATH), "saving does not make it Temporary again");
    assert_eq!(app.presentation_of(&key_resource(&key())), Presentation::Preview);
    assert_eq!(app.notice(), Some("Saved README.md"));
    assert!(draw(&mut app).contains("Following file"));
}

#[test]
fn a_changed_server_file_keeps_the_draft_and_review_offers_keep_take_and_copy() {
    let mut app = editing_app();
    select(&mut app, "one");
    toggle(&mut app);
    let draft = text_of(&app);

    // An agent rewrites the file: the watch's change reads it as a candidate only.
    let location = doc(&app).location.clone().unwrap();
    update(&mut app, Update::File { file: location, news: FileNews::Changed });
    app.set_now(app.now() + Duration::from_secs(3));
    let effects = settle(&mut app);
    let [(request, _, known)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(*known, Some(Digest::of(TEXT.as_bytes())), "hash-first against the base");
    let server = "# Notes\n\nServer rewrote this.\n";
    bytes(&mut app, *request, server, "rev2");
    assert_eq!(text_of(&app), draft, "the draft is never replaced");
    assert!(doc(&app).changed);
    assert!(draw(&mut app).contains("File changed on server · Review changes"));

    // Saving against the old revision conflicts; the draft survives.
    let effects = ctrl(&mut app, KeyCode::Char('s'));
    let [save] = &saves(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(save.expected.as_ref().map(Id::as_str), Some("rev1"));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Conflict(None) });
    assert_eq!((text_of(&app), doc(&app).state), (draft.clone(), State::Editing));

    // Review shows base, draft and server; copy, then keep the draft.
    app.invoke(Cmd::ReviewChanges, target(&app, PATH));
    app.take_dirty();
    let shown = draw(&mut app);
    assert!(shown.contains("Base · rev1") && shown.contains("Server · rev2"), "{shown}");
    assert!(shown.contains("Server rewrote this.") && shown.contains("- [x] one") && shown.contains("- [ ] one"));
    assert!(
        shown.contains("[ Keep my draft ]")
            && shown.contains("[ Take server text ]")
            && shown.contains("[ Copy draft ]")
    );
    let effects = press(&mut app, KeyCode::Char('c'));
    assert_eq!(effects, vec![Effect::Host(Action::Copy { text: draft.clone(), what: "the draft".into() })]);
    assert!(matches!(app.overlay(), Some(Overlay::Review { .. })), "copying leaves Review open");
    press(&mut app, KeyCode::Char('k'));
    assert!(app.overlay().is_none() && !doc(&app).changed);
    assert_eq!((text_of(&app), doc(&app).state), (draft.clone(), State::Editing));
    let effects = ctrl(&mut app, KeyCode::Char('s'));
    let [save] = &saves(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(save.expected.as_ref().map(Id::as_str), Some("rev2"), "checked against the server text reviewed");

    // It changes again: this time take the server's text; undo brings the draft back.
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Conflict(None) });
    let effects = settle(&mut app);
    let [(request, ..)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    bytes(&mut app, *request, "third\n", "rev3");
    app.invoke(Cmd::ReviewChanges, target(&app, PATH));
    press(&mut app, KeyCode::Char('t'));
    assert_eq!((text_of(&app), doc(&app).state), ("third\n".to_string(), State::Following));
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!((text_of(&app), doc(&app).state), (draft, State::Editing));
}

#[test]
fn an_unknown_save_stays_pending_and_resolves_by_lookup_after_reconnecting() {
    let mut app = editing_app();
    select(&mut app, "one");
    toggle(&mut app);
    let [save] = &saves(&ctrl(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    let operation = save.operation.clone();
    let unknown = |message: &str| SaveOutcome::Unknown { lookup: true, message: message.into() };

    // An answer that leaves it open is looked up once now...
    update(&mut app, Update::Saved { operation: operation.clone(), outcome: unknown("deadline") });
    assert_eq!(lookups(&settle(&mut app)), vec![operation.clone()]);
    update(&mut app, Update::Saved { operation: operation.clone(), outcome: unknown("still running") });
    assert!(lookups(&settle(&mut app)).is_empty(), "then waits for the next connection");
    assert!(saves(&ctrl(&mut app, KeyCode::Char('s'))).is_empty(), "never sent again");
    assert!(app.notice().unwrap_or_default().contains("looked up"), "{:?}", app.notice());
    assert!(draw(&mut app).contains("save outcome unknown"));

    // ...and again after reconnecting, when it settles.
    update(&mut app, Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }));
    assert_eq!(lookups(&settle(&mut app)), Vec::<Id>::new());
    update(&mut app, Update::Snapshot(rows()));
    update(&mut app, Update::Link(Link::Connected));
    let effects = settle(&mut app);
    assert_eq!(lookups(&effects), vec![operation.clone()]);
    let outcome = saved_version(&text_of(&app), "rev2");
    update(&mut app, Update::Saved { operation, outcome });
    assert_eq!(doc(&app).state, State::Following);
    assert!(doc(&app).saving.is_none());
    // A looked-up revision may be from a daemon since restarted; the read
    // again on this connection gives the one the next save goes against.
    assert!(doc(&app).content.as_ref().is_some_and(|content| content.outdated));
    let [(read, ..)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    let saved = text_of(&app);
    bytes(&mut app, *read, &saved, "rev2b");
    assert!(doc(&app).content.as_ref().is_some_and(|content| !content.outdated));

    // A save in flight when the connection goes is unknown too; a lookup
    // that finds it never arrived lets it be sent again, once the file has
    // been read again on the new connection.
    settle(&mut app);
    select(&mut app, "one");
    toggle(&mut app);
    let [save] = &saves(&ctrl(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    update(&mut app, Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }));
    assert!(doc(&app).saving.as_ref().is_some_and(|saving| saving.unknown.is_some()));
    update(&mut app, Update::Snapshot(rows()));
    update(&mut app, Update::Link(Link::Connected));
    let effects = settle(&mut app);
    assert_eq!(lookups(&effects), vec![save.operation.clone()]);
    let [(read, ..)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    let outcome = SaveOutcome::NotRun("the save never reached the daemon; nothing was written".into());
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome });
    assert_eq!(doc(&app).state, State::Editing, "the draft is kept");
    assert!(saves(&ctrl(&mut app, KeyCode::Char('s'))).is_empty(), "it waits for the read");
    let base = doc(&app).content.as_ref().unwrap().text.to_string();
    answer(&mut app, *read, Ok(Fetched::Same(version(&base, "rev3"))));
    let [save] = &saves(&settle(&mut app))[..] else { panic!("and can be saved again") };
    assert_eq!(save.expected.as_ref().map(Id::as_str), Some("rev3"));
}

/// A revision belongs to the daemon incarnation that minted it. A Save
/// pressed after reconnecting, before the document has been read again,
/// waits for that read: it goes against the new revision when the file
/// still has the base's bytes, and reports the conflict, sending nothing,
/// when the file changed meanwhile.
#[test]
fn a_save_after_reconnecting_reads_the_file_again_and_goes_only_if_it_is_unchanged() {
    let mut app = editing_app();
    let reconnect = |app: &mut App| {
        update(app, Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }));
        update(app, Update::Snapshot(rows()));
        update(app, Update::Link(Link::Connected));
    };
    select(&mut app, "one");
    toggle(&mut app);
    let draft = text_of(&app);

    // Saved before the read again: nothing is sent against rev1.
    reconnect(&mut app);
    let effects = ctrl(&mut app, KeyCode::Char('s'));
    assert!(saves(&effects).is_empty(), "{effects:?}");
    assert_eq!(app.notice(), Some("Saving README.md: reading it again first…"));
    assert!(saves(&ctrl(&mut app, KeyCode::Char('s'))).is_empty(), "one save waits");
    assert!(draw(&mut app).contains("Save waits for the file to be read again"));
    let effects = settle(&mut app);
    assert!(saves(&effects).is_empty(), "{effects:?}");
    let [(request, _, known)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(*known, Some(Digest::of(TEXT.as_bytes())), "hash-first against the base");
    answer(&mut app, *request, Ok(Fetched::Same(version(TEXT, "rev9"))));
    let effects = settle(&mut app);
    let [save] = &saves(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(save.expected.as_ref().map(Id::as_str), Some("rev9"), "this connection's revision");
    assert_eq!(save.bytes.as_slice(), draft.as_bytes());
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: saved_version(&draft, "rev10") });
    assert_eq!(doc(&app).state, State::Following);

    // The connection goes again while a save waits: it is dropped, the
    // draft kept, and nothing is sent.
    settle(&mut app);
    select(&mut app, "two");
    toggle(&mut app);
    let draft = text_of(&app);
    reconnect(&mut app);
    assert!(saves(&ctrl(&mut app, KeyCode::Char('s'))).is_empty(), "it waits for the read");
    update(&mut app, Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }));
    assert_eq!(
        app.notice(),
        Some("README.md was not saved: alpha went away before it was read again; your draft is kept")
    );
    assert!(doc(&app).queued.is_none());
    update(&mut app, Update::Snapshot(rows()));
    update(&mut app, Update::Link(Link::Connected));
    let effects = settle(&mut app);
    assert!(saves(&effects).is_empty(), "{effects:?}");
    let [(request, ..)] = &reads(&effects)[..] else { panic!("{effects:?}") };

    // The file changed while the TUI was away: the read again finds it,
    // so the save conflicts and nothing is sent; the draft stays.
    assert!(saves(&ctrl(&mut app, KeyCode::Char('s'))).is_empty(), "it waits for the read");
    bytes(&mut app, *request, "# Notes\n\nAn agent rewrote this.\n", "rev11");
    assert!(saves(&settle(&mut app)).is_empty(), "never sent");
    assert_eq!(
        app.notice(),
        Some("README.md changed on the server, so nothing was written; your draft is kept · Review changes")
    );
    assert_eq!((text_of(&app), doc(&app).state), (draft, State::Editing));
    assert!(doc(&app).changed && doc(&app).queued.is_none());

    // Keep draft: Save then goes at once, against the revision reviewed.
    app.invoke(Cmd::ReviewChanges, target(&app, PATH));
    press(&mut app, KeyCode::Char('k'));
    let [save] = &saves(&ctrl(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    assert_eq!(save.expected.as_ref().map(Id::as_str), Some("rev11"));
}

#[test]
fn closing_or_quitting_with_a_draft_asks_first() {
    let mut app = editing_app();
    assert_eq!(app.quit(), vec![Effect::Quit], "nothing to lose");
    select(&mut app, "one");
    toggle(&mut app);
    let tab = tab_of(&app, PATH).unwrap();
    ctrl(&mut app, KeyCode::Char('w'));
    assert!(draw(&mut app).contains("Close an unsaved draft?"));
    press(&mut app, KeyCode::Char('c'));
    assert_eq!(tab_of(&app, PATH), Some(tab), "Cancel keeps it open");

    // Save and close: closes only once the save is confirmed.
    ctrl(&mut app, KeyCode::Char('w'));
    let [save] = &saves(&press(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    assert_eq!(tab_of(&app, PATH), Some(tab));
    update(
        &mut app,
        Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Failed("disk full".into()) },
    );
    assert_eq!(tab_of(&app, PATH), Some(tab), "a failed save keeps it open");
    ctrl(&mut app, KeyCode::Char('w'));
    let [save] = &saves(&press(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    let outcome = saved_version(&text_of(&app), "rev2");
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome });
    assert_eq!(tab_of(&app, PATH), None);

    // Quitting with a draft asks; Discard closes without saving.
    let mut app = editing_app();
    select(&mut app, "one");
    toggle(&mut app);
    assert_eq!(ctrl(&mut app, KeyCode::Char('q')), Vec::new());
    assert!(draw(&mut app).contains("Unsaved drafts"));
    assert_eq!(press(&mut app, KeyCode::Char('q')), vec![Effect::Quit]);
    let mut app = editing_app();
    select(&mut app, "one");
    toggle(&mut app);
    ctrl(&mut app, KeyCode::Char('w'));
    let effects = press(&mut app, KeyCode::Char('d'));
    assert_eq!(saves(&effects).len(), 0);
    assert_eq!(tab_of(&app, PATH), None);
}

/// Close others closes a tab's other tabs, those with no draft at once;
/// one draft asks as Close does, several are asked about together.
#[test]
fn close_others_closes_clean_tabs_at_once_and_asks_about_drafts() {
    const B: &str = "/s/atlas/docs/b.md";
    const C: &str = "/s/atlas/docs/c.md";
    const D: &str = "/s/atlas/docs/d.md";
    let mut app = editing_app();
    select(&mut app, "one");
    toggle(&mut app);
    opened(&mut app, B, "B\n");
    app.keep(tab_of(&app, B).unwrap());
    opened(&mut app, C, "C\n");
    app.keep(tab_of(&app, C).unwrap());
    opened(&mut app, D, "D\n");
    app.invoke(Cmd::CloseOthers, target(&app, D));
    assert_eq!((tab_of(&app, B), tab_of(&app, C)), (None, None), "closed at once");
    assert!(draw(&mut app).contains("Close an unsaved draft?"), "README.md's draft asks");
    press(&mut app, KeyCode::Char('c'));
    assert!(tab_of(&app, PATH).is_some() && tab_of(&app, D).is_some(), "Cancel keeps it open");

    // A second draft: both are asked about together.
    app.invoke(Cmd::ShowSource, target(&app, D));
    settle(&mut app);
    typed(&mut app, "x");
    assert_eq!(app.docs()[&("alpha".to_string(), D.to_string())].state, State::Editing);
    opened(&mut app, B, "B\n");
    app.invoke(Cmd::CloseOthers, target(&app, B));
    let shown = draw(&mut app);
    assert!(shown.contains("Close unsaved drafts?") && shown.contains("README.md, d.md"), "{shown}");
    let effects = press(&mut app, KeyCode::Char('s'));
    assert_eq!(saves(&effects).len(), 2, "each saves: {effects:?}");
    assert!(tab_of(&app, PATH).is_some(), "closed only once saved");
    // Discard and close them.
    app.invoke(Cmd::CloseOthers, target(&app, B));
    let effects = press(&mut app, KeyCode::Char('d'));
    assert_eq!(saves(&effects), Vec::new());
    assert_eq!((tab_of(&app, PATH), tab_of(&app, D)), (None, None));
    assert!(tab_of(&app, B).is_some());
}

#[test]
fn scripted_dialogs_are_labeled_and_never_produce_an_effect() {
    let mut app = editing_app();
    app.invoke(Cmd::Scripted, crate::tui::commands::Target::none());
    app.take_dirty();
    assert!(draw(&mut app).contains("Scripted scenarios"));
    // Move to Trash and a destination in the way are real file commands now.
    assert!(
        Scenario::ALL
            .iter()
            .all(|scenario| !scenario.label().contains("Trash") && !scenario.label().contains("destination exists"))
    );
    for scenario in Scenario::ALL {
        // The first choice each time, to the end, then Enter closes it.
        app.open_overlay(Overlay::Scripted(Box::new(Script::new(scenario))));
        assert!(draw(&mut app).contains("Scripted: Scry and its protocol do not do this yet"));
        let mut steps = 0;
        while let Some(Overlay::Scripted(script)) = app.overlay() {
            let (choice, _) = script.choices()[0];
            let code = if choice == '\n' { KeyCode::Enter } else { KeyCode::Char(choice) };
            assert_eq!(press(&mut app, code), Vec::new(), "{scenario:?}");
            steps += 1;
            assert!(steps < 10, "{scenario:?} ends");
        }
    }
    assert_eq!(text_of(&app), TEXT);
}

#[test]
fn following_file_documents_still_refresh_while_another_is_edited() {
    let mut app = editing_app();
    let other: FileVersion = version("# New\n", "rev9");
    assert_eq!(doc(&app).state, State::Following);
    let location = doc(&app).location.clone().unwrap();
    update(&mut app, Update::File { file: location, news: FileNews::Changed });
    app.set_now(app.now() + Duration::from_secs(3));
    let effects = settle(&mut app);
    let [(request, ..)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    answer(&mut app, *request, Ok(crate::tui::fetch::Fetched::Bytes(other, b"# New\n".to_vec())));
    assert_eq!(text_of(&app), "# New\n", "Following file takes the new text");
    assert!(effects.iter().all(|effect| !matches!(effect, Effect::Link(_, Command::Files(FileCommand::Unwatch(_))))));
}

/// The document's selected text, if any.
fn selected(app: &App) -> Option<String> {
    let buffer = doc(app).buffer.as_ref()?;
    let range = buffer.selection()?;
    buffer.text().get(range).map(str::to_string)
}

fn with(app: &mut App, code: KeyCode, modifiers: KeyModifiers) -> Vec<Effect> {
    app.key(KeyEvent::new(code, modifiers))
}

fn shifted(app: &mut App, code: KeyCode) {
    with(app, code, KeyModifiers::SHIFT);
}

/// Opens the fixture in Source, laid out.
fn source_app() -> App {
    let mut app = editing_app();
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    app
}

/// Selection 1 and 4: Shift with each motion key extends, Ctrl moves by
/// word, Ctrl+A selects all, and a key without Shift clears.
#[test]
fn source_keys_select_move_by_word_and_select_all() {
    let mut app = source_app();
    let both = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
    with(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
    shifted(&mut app, KeyCode::End);
    assert_eq!(selected(&app).as_deref(), Some("# Notes"), "Shift+End");
    shifted(&mut app, KeyCode::Left);
    assert_eq!(selected(&app).as_deref(), Some("# Note"), "Shift+Left");
    shifted(&mut app, KeyCode::Right);
    shifted(&mut app, KeyCode::Down);
    assert_eq!(selected(&app).as_deref(), Some("# Notes\n"), "Shift+Down, clamped to the empty line");
    shifted(&mut app, KeyCode::PageDown);
    assert_eq!(selected(&app).as_deref(), Some(TEXT), "Shift+PageDown to the last line");
    shifted(&mut app, KeyCode::PageUp);
    assert_eq!(selected(&app).as_deref(), Some("# Notes"), "Shift+PageUp back to the first, at the kept column");
    with(&mut app, KeyCode::End, both);
    assert_eq!(selected(&app).as_deref(), Some(TEXT), "Ctrl+Shift+End");
    with(&mut app, KeyCode::Home, both);
    assert_eq!(selected(&app), None, "Ctrl+Shift+Home back to the anchor selects nothing");
    shifted(&mut app, KeyCode::Down);
    shifted(&mut app, KeyCode::Down);
    shifted(&mut app, KeyCode::End);
    shifted(&mut app, KeyCode::Home);
    assert_eq!(selected(&app).as_deref(), Some("# Notes\n\n"), "Shift+Home");

    // Without Shift every motion clears it.
    for code in [KeyCode::Up, KeyCode::Down, KeyCode::PageUp, KeyCode::PageDown, KeyCode::Home, KeyCode::End] {
        with(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
        press(&mut app, code);
        assert_eq!(selected(&app), None, "{code:?} clears");
    }

    // Ctrl+Left and Right move by word; with Shift they extend by word.
    with(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
    with(&mut app, KeyCode::Right, KeyModifiers::CONTROL);
    with(&mut app, KeyCode::Right, KeyModifiers::CONTROL);
    assert_eq!(doc(&app).buffer.as_ref().unwrap().cursor(), 7, "after `#`, then after `Notes`");
    with(&mut app, KeyCode::Left, KeyModifiers::CONTROL);
    assert_eq!(doc(&app).buffer.as_ref().unwrap().cursor(), 2, "back to the start of `Notes`");
    with(&mut app, KeyCode::Right, both);
    assert_eq!(selected(&app).as_deref(), Some("Notes"), "Ctrl+Shift+Right");
    with(&mut app, KeyCode::Left, both);
    with(&mut app, KeyCode::Left, both);
    assert_eq!(selected(&app).as_deref(), Some("# "), "Ctrl+Shift+Left across the anchor");

    // Ctrl+A, then typing replaces it all as one undo step that brings the
    // selection back.
    with(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(selected(&app).as_deref(), Some(TEXT), "Ctrl+A");
    typed(&mut app, "Hi");
    assert_eq!(text_of(&app), "Hi");
    assert_eq!(doc(&app).state, State::Editing);
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!((text_of(&app), selected(&app).as_deref()), (TEXT.to_string(), Some(TEXT)));
}

/// Typing, a paste, Backspace and Delete act on the selection.
#[test]
fn typing_pasting_and_deleting_replace_the_source_selection() {
    let mut app = source_app();
    let both = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
    with(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
    with(&mut app, KeyCode::End, KeyModifiers::NONE);
    with(&mut app, KeyCode::Left, both);
    press(&mut app, KeyCode::Backspace);
    assert!(text_of(&app).starts_with("# \n"), "Backspace removed `Notes`: {:?}", text_of(&app));
    with(&mut app, KeyCode::Left, both);
    press(&mut app, KeyCode::Delete);
    assert!(text_of(&app).starts_with("\n\nFirst"), "Delete removed `# `: {:?}", text_of(&app));
    ctrl(&mut app, KeyCode::Char('z'));
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!(text_of(&app), TEXT, "each removal one step");
    assert_eq!(selected(&app).as_deref(), Some("Notes"), "the first one's selection is back");
    app.paste("Ideas\rand more");
    assert!(text_of(&app).starts_with("# Ideas\nand more\n\nFirst"), "{:?}", text_of(&app));
    assert_eq!(selected(&app), None);
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!((text_of(&app), selected(&app).as_deref()), (TEXT.to_string(), Some("Notes")), "a paste is one step");
}

fn mouse(app: &mut App, kind: crossterm::event::MouseEventKind, (column, row): (u16, u16), shift: bool) {
    let modifiers = if shift { KeyModifiers::SHIFT } else { KeyModifiers::NONE };
    app.mouse(crossterm::event::MouseEvent { kind, column, row, modifiers });
}

/// Selection 2 in Source: a drag selects, never moving the tab; a double
/// click a word; a triple click a line; Shift+click extends.
#[test]
fn source_mouse_drags_double_triple_and_shift_clicks_select() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let (down, drag, up) = (
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    );
    let mut app = source_app();
    let tabs = app.panels().tabs.clone();
    let (x, y) = cell_of(&mut app, "First paragraph.");
    mouse(&mut app, down, (x + 6, y), false);
    mouse(&mut app, drag, (x + 3, y + 2), false);
    mouse(&mut app, drag, (x + 30, y + 2), false);
    assert!(matches!(app.dragging(), Some(crate::tui::app::Drag::Select { .. })), "{:?}", app.dragging());
    mouse(&mut app, up, (x + 30, y + 2), false);
    assert_eq!(selected(&app).as_deref(), Some("paragraph.\n\n- [ ] one"), "dragged to past a line's end");
    assert_eq!(app.dragging(), None);
    assert_eq!(app.panels().tabs, tabs, "a drag in the text moves no tab");

    // Double- and triple-click at one cell, soon after each other.
    mouse(&mut app, down, (x + 9, y), false);
    mouse(&mut app, up, (x + 9, y), false);
    assert_eq!(selected(&app), None, "a click clears the selection");
    mouse(&mut app, down, (x + 9, y), false);
    mouse(&mut app, up, (x + 9, y), false);
    assert_eq!(selected(&app).as_deref(), Some("paragraph"), "double-click");
    mouse(&mut app, down, (x + 9, y), false);
    mouse(&mut app, up, (x + 9, y), false);
    assert_eq!(selected(&app).as_deref(), Some("First paragraph.\n"), "triple-click");

    // Shift+click extends from where the cursor is.
    mouse(&mut app, down, (x, y), false);
    mouse(&mut app, up, (x, y), false);
    mouse(&mut app, down, (x + 5, y + 2), true);
    assert_eq!(selected(&app).as_deref(), Some("First paragraph.\n\n- [ ]"), "Shift+click");
    mouse(&mut app, up, (x + 5, y + 2), true);
    assert_eq!(doc(&app).state, State::Following, "selecting edits nothing");
}

/// A drag past the bottom of the view scrolls it, the selection running
/// to the line beyond.
#[test]
fn a_source_drag_past_the_views_edge_scrolls_it() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut app = app();
    let path = "/s/atlas/long.txt";
    let text: String = (0..200).map(|n| format!("row{n}")).collect::<Vec<_>>().join("\n") + "\n";
    opened(&mut app, path, &text);
    let shown = draw(&mut app);
    let last = (0..200).rev().find(|n| shown.contains(&format!("row{n} "))).expect("rows shown");
    let (x, y) = cell_of(&mut app, "row0");
    let key = ("alpha".to_string(), path.to_string());
    let below = cell_of(&mut app, &format!("row{last} ")).1 + 2;
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y), false);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), (x + 2, below), false);
    let shown = draw(&mut app);
    let doc = &app.docs()[&key];
    let buffer = doc.buffer.as_ref().unwrap();
    assert_eq!(buffer.position(buffer.cursor()), (last + 1, 2), "the line past the last shown");
    assert_eq!(buffer.selection().map(|range| range.start), Some(0));
    assert_eq!(doc.scroll(Presentation::Source), 1, "scrolled one line to show it");
    assert!(shown.contains(&format!("row{}", last + 1)) && !shown.contains("row0 "), "{shown}");
}

/// The selection's cells are drawn on `selection`, through the line's end
/// when the break is selected, and where a long line scrolls sideways.
#[test]
fn source_draws_the_selection_on_its_role() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    fn cells(app: &mut App) -> ratatui::buffer::Buffer {
        let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        terminal.backend().buffer().clone()
    }
    let mut app = source_app();
    let (x, y) = cell_of(&mut app, "First paragraph.");
    let selection = app.styles().of(Role::Selection);
    assert_ne!(selection, ratatui::style::Style::default(), "selection is drawn somehow");
    // `paragraph.` and the break after it.
    let start = doc(&app).buffer.as_ref().unwrap().line_start(2) + 6;
    app.documents_mut().get_mut(&key()).unwrap().buffer.as_mut().unwrap().select(start..start + 11);
    let drawn = cells(&mut app);
    let on = |drawn: &ratatui::buffer::Buffer, (x, y): (u16, u16)| {
        let cell = &drawn[(x, y)];
        selection.bg.is_none_or(|bg| cell.bg == bg) && cell.modifier.contains(selection.add_modifier)
    };
    assert!(!on(&drawn, (x + 5, y)), "the space before it is not selected");
    assert!((6..17).all(|dx| on(&drawn, (x + dx, y))), "the word, its dot and one cell for the break");
    assert!(!on(&drawn, (x + 17, y)));
    assert!(!on(&drawn, (x, y + 1)), "nothing of the next line");

    // A word far along a long line, shown by scrolling sideways.
    let mut app = super::super::docview::tests::app();
    let path = "/s/atlas/wide.txt";
    let text = format!("short\n{} target word\n", "a".repeat(300));
    opened(&mut app, path, &text);
    let key = ("alpha".to_string(), path.to_string());
    let doc = app.documents_mut().get_mut(&key).unwrap();
    doc.buffer.as_mut().unwrap().select(307..313);
    doc.reveal = true;
    draw(&mut app);
    assert!(app.docs()[&key].hscroll > 0, "scrolled sideways");
    let (x, y) = cell_of(&mut app, "target");
    let drawn = cells(&mut app);
    assert!((0..6).all(|dx| on(&drawn, (x + dx, y))), "the selected word");
    assert!(!on(&drawn, (x - 1, y)) && !on(&drawn, (x + 6, y)), "and no more");
}

/// Word wrap in Source: a document with one long line of numbered words
/// between two short ones, and where its cursor is.
fn wrapped_app() -> (App, DocKey) {
    let words: Vec<String> = (100..200).map(|n| format!("word{n}")).collect();
    let mut app = super::super::docview::tests::app();
    let path = "/s/atlas/long.md";
    opened(&mut app, path, &format!("first\n{}\nlast line\n", words.join(" ")));
    app.invoke(Cmd::ShowSource, target(&app, path));
    settle(&mut app);
    draw(&mut app);
    (app, ("alpha".to_string(), path.to_string()))
}

/// The text from the cursor on, up to a space.
fn word_at_cursor(app: &App, key: &DocKey) -> String {
    let buffer = app.docs()[key].buffer.as_ref().unwrap();
    buffer.text()[buffer.cursor()..].split_whitespace().next().unwrap_or("").to_string()
}

#[test]
fn a_long_markdown_line_wraps_at_words_and_the_cursor_moves_by_the_rows_shown() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let (mut app, key) = wrapped_app();
    let shown = draw(&mut app);
    assert!((100..200).all(|n| shown.contains(&format!("word{n}"))), "every word whole on screen: {shown}");
    let (left, top) = cell_of(&mut app, "word100");
    // The word each row starts with, from the long line's second row on.
    let starts: Vec<String> = shown
        .lines()
        .skip(usize::from(top) + 1)
        .map(|row| row.chars().skip(usize::from(left)).take(7).collect::<String>())
        .take_while(|word| word.starts_with("word"))
        .collect();
    assert!(starts.len() >= 3, "several rows: {starts:?}");
    let (_, last) = cell_of(&mut app, "last line");
    assert_eq!(usize::from(last - top), starts.len() + 1, "the next line follows its last row");

    // Down goes a row at a time at one column, and up again.
    with(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Down);
    assert_eq!(word_at_cursor(&app, &key), "word100");
    press(&mut app, KeyCode::Down);
    assert_eq!(word_at_cursor(&app, &key), starts[0]);
    press(&mut app, KeyCode::Down);
    assert_eq!(word_at_cursor(&app, &key), starts[1]);
    press(&mut app, KeyCode::Up);
    assert_eq!(word_at_cursor(&app, &key), starts[0]);

    // End goes to the row's end, then the line's; Home the same way back.
    let line = |app: &App| {
        let buffer = app.docs()[&key].buffer.as_ref().unwrap();
        let (line, _) = buffer.position(buffer.cursor());
        (line, buffer.cursor() - buffer.line_start(line), buffer.line(line).len())
    };
    press(&mut app, KeyCode::End);
    let (_, at, length) = line(&app);
    assert!(at < length, "the row's end first");
    let second = starts[1].clone();
    let buffer = app.docs()[&key].buffer.as_ref().unwrap();
    assert!(buffer.text()[buffer.cursor()..].trim_start().starts_with(&second), "before the next row's word");
    press(&mut app, KeyCode::End);
    assert_eq!(line(&app).1, length, "then the line's");
    press(&mut app, KeyCode::Home);
    assert_eq!(word_at_cursor(&app, &key), *starts.last().unwrap());
    press(&mut app, KeyCode::Home);
    assert_eq!(word_at_cursor(&app, &key), "word100");

    // A click and a drag land on the word shown there; right of a row's
    // text is that row's end, not the next row's words.
    let (x, y) = cell_of(&mut app, &starts[1]);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y), false);
    assert_eq!(word_at_cursor(&app, &key), starts[1]);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), (x + 7, y), false);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (x + 7, y), false);
    let selected = app.docs()[&key].buffer.as_ref().unwrap();
    assert_eq!(&selected.text()[selected.selection().unwrap()], starts[1]);

    // Typing there goes in there, and the words after it move along.
    press(&mut app, KeyCode::Left);
    typed(&mut app, "typed ");
    let shown = draw(&mut app);
    assert!(shown.contains(&format!("typed {}", starts[1])), "{shown}");
    assert!(shown.contains("word199") && shown.contains("last line"), "{shown}");
}

#[test]
fn word_wrap_is_for_markdown_and_a_command_switches_it_for_one_document() {
    let sideways = |app: &mut App| {
        draw(app);
        app.hits().iter().any(|(_, hit)| {
            matches!(hit, crate::tui::app::Hit::Scrollbar { bar, .. } if bar.axis == crate::tui::scrollbar::Axis::Horizontal)
        })
    };
    let (mut app, key) = wrapped_app();
    assert!(!sideways(&mut app), "wrapped: nothing to scroll sideways");
    // The cursor stays where it was, in view, whichever way it is shown.
    let at = app.docs()[&key].buffer.as_ref().unwrap().text().find("word150").unwrap();
    app.documents_mut().get_mut(&key).unwrap().buffer.as_mut().unwrap().set_cursor(at);
    app.invoke(Cmd::ToggleWrap, target(&app, &key.1));
    assert!(sideways(&mut app), "one row a line");
    assert!(draw(&mut app).contains("word149"), "scrolled sideways to the cursor");
    app.invoke(Cmd::ToggleWrap, target(&app, &key.1));
    assert!(!sideways(&mut app));
    assert_eq!(word_at_cursor(&app, &key), "word150");

    // Code scrolls sideways unless asked; the setting turns Markdown's off.
    let path = "/s/atlas/src/wide.rs";
    opened(&mut app, path, &format!("// {}\n", "x ".repeat(300)));
    assert!(sideways(&mut app));
    app.invoke(Cmd::ToggleWrap, target(&app, path));
    assert!(!sideways(&mut app));
    let (mut app, _) = wrapped_app();
    app.set_documents(crate::tui::docview::DocSettings { word_wrap: false, ..app.documents().settings().clone() });
    assert!(sideways(&mut app));
}

#[test]
fn a_wrapped_document_scrolls_by_rows_and_keeps_its_place_when_the_text_above_changes() {
    let mut app = super::super::docview::tests::app();
    let path = "/s/atlas/long.md";
    let key = ("alpha".to_string(), path.to_string());
    let paragraphs: Vec<String> = (100..160).map(|n| format!("p{n} {}end{n}\n", "⚠️ wide 語 ".repeat(60))).collect();
    let text = paragraphs.concat();
    opened(&mut app, path, &text);
    app.invoke(Cmd::ShowSource, target(&app, path));
    settle(&mut app);
    draw(&mut app);
    // Every paragraph's start and end is reached scrolling by rows.
    let mut seen = String::new();
    for _ in 0..600 {
        seen.push_str(&draw(&mut app));
        app.scroll_document(&key, 1);
    }
    assert!((100..160).all(|n| seen.contains(&format!("p{n} ")) && seen.contains(&format!("end{n}"))));

    // Switched to one row a line and back, the same line is at the top.
    let line = |app: &App| app.docs()[&key].source_line();
    app.documents_mut().get_mut(&key).unwrap().show_source_line(30);
    draw(&mut app);
    assert_eq!(line(&app), 30);
    let doc = app.documents_mut().get_mut(&key).unwrap();
    doc.wrap = Some(false);
    draw(&mut app);
    assert_eq!((line(&app), app.docs()[&key].scroll(Presentation::Source)), (30, 30));
    app.documents_mut().get_mut(&key).unwrap().wrap = None;
    draw(&mut app);
    assert_eq!(line(&app), 30);
    assert!(app.docs()[&key].scroll(Presentation::Source) > 30, "rows, not lines");

    // The cursor at the very end is shown, and paging up reaches the top.
    with(&mut app, KeyCode::End, KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Up);
    assert!(draw(&mut app).contains("end159"));
    for _ in 0..60 {
        press(&mut app, KeyCode::PageUp);
        draw(&mut app);
    }
    assert!(draw(&mut app).contains("p100 "));
}

/// The host effects among `effects`.
fn hosted(effects: Vec<Effect>) -> Vec<Effect> {
    effects.into_iter().filter(|effect| matches!(effect, Effect::Host(_))).collect()
}

/// Clipboard 1 in Source: Ctrl+C copies the selection through the host;
/// Ctrl+X does too and takes it out as one undo step; Ctrl+V asks the host
/// for the clipboard, whose text replaces the selection, or says to use the
/// terminal's own paste. Without a selection Cut and Copy say why; a
/// read-only document copies but is not cut; Edit has the same text and
/// selection, and Diff leaves Cut and Paste to them.
#[test]
fn cut_copy_and_paste_act_on_the_source_selection_through_the_host() {
    use crate::tui::host::{Outcome, paste_hint};

    let mut app = source_app();
    with(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
    assert_eq!(hosted(ctrl(&mut app, KeyCode::Char('c'))), []);
    assert_eq!(app.notice(), Some("Copy: select text first"));
    assert_eq!(hosted(ctrl(&mut app, KeyCode::Char('x'))), []);
    assert_eq!(app.notice(), Some("Cut: select text first"));

    shifted(&mut app, KeyCode::End);
    let copy = Effect::Host(Action::Copy { text: "# Notes".into(), what: "the selection".into() });
    assert_eq!(hosted(ctrl(&mut app, KeyCode::Char('c'))), std::slice::from_ref(&copy));
    assert_eq!((text_of(&app), selected(&app).as_deref()), (TEXT.to_string(), Some("# Notes")), "Copy keeps it");
    assert_eq!(hosted(ctrl(&mut app, KeyCode::Char('x'))), [copy]);
    assert!(text_of(&app).starts_with("\n\nFirst"), "{:?}", text_of(&app));
    assert_eq!((selected(&app), doc(&app).state), (None, State::Editing));
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!((text_of(&app), selected(&app).as_deref()), (TEXT.to_string(), Some("# Notes")), "Cut is one step");

    // Paste: the host reads the clipboard and its text replaces the
    // selection, in one step.
    assert_eq!(hosted(ctrl(&mut app, KeyCode::Char('v'))), [Effect::Host(Action::Paste)]);
    app.hosted(Outcome::Pasted("Ideas\r\nmore".into()));
    assert!(text_of(&app).starts_with("Ideas\nmore\n\nFirst"), "{:?}", text_of(&app));
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!(text_of(&app), TEXT);
    // With no clipboard the host says to use the terminal's paste.
    ctrl(&mut app, KeyCode::Char('v'));
    app.hosted(Outcome::Failed(paste_hint("there is no clipboard here")));
    assert!(app.notice().is_some_and(|notice| notice.contains("terminal's own paste")), "{:?}", app.notice());
    app.hosted(Outcome::Pasted("late".into()));
    assert_eq!(text_of(&app), TEXT, "text no Paste waits for goes nowhere");

    // A read-only document copies but is not cut or pasted into.
    app.documents_mut().get_mut(&key()).unwrap().read_only = Some("another client edits it".into());
    let source = target(&app, PATH);
    assert_eq!(app.check(Cmd::Copy, &source), Ok(()));
    assert_eq!(app.check(Cmd::Cut, &source), Err("another client edits it".into()));
    assert_eq!(app.check(Cmd::Paste, &source), Err("another client edits it".into()));
    app.documents_mut().get_mut(&key()).unwrap().read_only = None;

    // Edit has the same selection and takes all three; Diff only copies.
    app.invoke(Cmd::ShowEdit, target(&app, PATH));
    settle(&mut app);
    let document = target(&app, PATH);
    for cmd in [Cmd::Cut, Cmd::Copy, Cmd::Paste] {
        assert_eq!(app.check(cmd, &document), Ok(()), "{cmd:?}");
    }
    app.invoke(Cmd::ShowDiff, target(&app, PATH));
    for cmd in [Cmd::Cut, Cmd::Paste] {
        assert!(app.check(cmd, &document).unwrap_err().contains("use Source"), "{cmd:?}");
    }
    assert_eq!(app.check(Cmd::Copy, &document), Err("select text first".into()), "Diff copies its own selection");
}

/// 020 Phase 05: the find bar.
const FIND_PATH: &str = "/s/atlas/find.txt";
const FIND_TEXT: &str = "alpha beta\nBeta gamma beta\ndelta\n";

fn find_key() -> DocKey {
    ("alpha".into(), FIND_PATH.into())
}

/// Opens a text file, shown as Source, focused.
fn find_app() -> App {
    let mut app = crate::tui::docview::tests::app();
    opened(&mut app, FIND_PATH, FIND_TEXT);
    app
}

fn found_selection(app: &App) -> Option<std::ops::Range<usize>> {
    app.docs()[&find_key()].buffer.as_ref()?.selection()
}

fn find_of(app: &App) -> Option<&crate::tui::find::Find> {
    app.docs()[&find_key()].find.as_ref()
}

fn alt(app: &mut App, c: char) {
    app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT));
}

/// Find and replace 1 and 2: Ctrl+F opens the bar prefilled with a
/// one-line selection; matches highlight as typed; Enter and Shift+Enter
/// move round them; `Aa` and `.*` change what matches, an invalid
/// expression saying why; Escape closes it with the cursor on the match.
#[test]
fn find_opens_from_the_selection_moves_between_matches_and_escape_keeps_the_match() {
    let mut app = find_app();
    app.documents_mut().get_mut(&find_key()).unwrap().buffer.as_mut().unwrap().select(6..10);
    ctrl(&mut app, KeyCode::Char('f'));
    let find = find_of(&app).expect("the bar is open");
    assert_eq!((find.query.as_str(), find.active), ("beta", true), "prefilled from the selection");
    assert_eq!(found_selection(&app), Some(6..10));
    let shown = draw(&mut app);
    assert!(shown.contains("Find    beta▏") && shown.contains("1 of 3"), "{shown}");

    // Every match is on `search.match`; the current one is the selection.
    let (x, y) = cell_of(&mut app, "Beta gamma");
    let drawn = {
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(200, 40)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        terminal.backend().buffer().clone()
    };
    let matched = app.styles().of(Role::SearchMatch);
    let on = |(x, y): (u16, u16)| {
        let cell = &drawn[(x, y)];
        matched.bg.is_none_or(|bg| cell.bg == bg) && cell.modifier.contains(matched.add_modifier)
    };
    assert!((0..4).all(|dx| on((x + dx, y))) && !on((x + 4, y)), "Beta, case ignored");
    assert!((11..15).all(|dx| on((x + dx, y))) && !on((x + 5, y)), "and beta after gamma, not gamma");

    // Enter and Shift+Enter go round, wrapping.
    for expected in [11..15, 22..26, 6..10] {
        press(&mut app, KeyCode::Enter);
        assert_eq!(found_selection(&app), Some(expected));
    }
    with(&mut app, KeyCode::Enter, KeyModifiers::SHIFT);
    assert_eq!(found_selection(&app), Some(22..26), "Shift+Enter past the first: the last");
    assert!(draw(&mut app).contains("3 of 3"));

    // Aa: case matters, the nearest match from the last one stays.
    alt(&mut app, 'c');
    assert!(find_of(&app).unwrap().case);
    assert_eq!(found_selection(&app), Some(22..26));
    assert!(draw(&mut app).contains("2 of 2"));
    alt(&mut app, 'c');

    // Escape closes it; the match stays selected and keys go to the text.
    press(&mut app, KeyCode::Esc);
    assert!(find_of(&app).is_none());
    assert_eq!(found_selection(&app), Some(22..26), "the cursor stays on the match");
    assert!(!draw(&mut app).contains("Find    "));
    press(&mut app, KeyCode::Right);
    assert_eq!((found_selection(&app), app.docs()[&find_key()].buffer.as_ref().unwrap().cursor()), (None, 26));

    // A selection over two lines is not a query; typing finds as it goes.
    app.documents_mut().get_mut(&find_key()).unwrap().buffer.as_mut().unwrap().select(0..15);
    ctrl(&mut app, KeyCode::Char('f'));
    assert_eq!(find_of(&app).unwrap().query, "");
    typed(&mut app, "gam");
    assert_eq!(found_selection(&app), Some(16..19));
    typed(&mut app, "x");
    assert_eq!(found_selection(&app), None, "no match: the cursor goes back where it was");
    assert!(draw(&mut app).contains("No results"));
    for _ in 0..4 {
        press(&mut app, KeyCode::Backspace);
    }
    assert_eq!(find_of(&app).unwrap().query, "");

    // .*: an invalid expression says why and matches nothing.
    alt(&mut app, 'r');
    typed(&mut app, "(b");
    assert!(draw(&mut app).contains("Invalid: unclosed group"));
    assert_eq!(find_of(&app).unwrap().matches().len(), 0, "matches nothing");
    typed(&mut app, ")eta$");
    assert_eq!(find_of(&app).unwrap().matches(), [6..10, 22..26], "beta at the end of a line");

    // Text the document is clicked in takes the keys again.
    let at = cell_of(&mut app, "delta");
    click(&mut app, crossterm::event::MouseButton::Left, at);
    assert!(!find_of(&app).unwrap().active);
    press(&mut app, KeyCode::Char('Z'));
    assert!(app.docs()[&find_key()].text().unwrap().contains("Zdelta"), "typed into the document");
    assert!(draw(&mut app).contains("Find    (b)eta$ "), "the bar stays, its query kept");
    press(&mut app, KeyCode::Esc);
    assert!(find_of(&app).is_none(), "Escape closes the bar from the text too");
}

/// Find and replace 3: Replace replaces the current match and goes to the
/// next, one undo step each; Replace all is one undo step; `.*` expands
/// groups.
#[test]
fn replace_takes_the_current_match_and_replace_all_is_one_undo_step() {
    let mut app = find_app();
    ctrl(&mut app, KeyCode::Char('h'));
    let find = find_of(&app).expect("Ctrl+H opens the bar");
    assert_eq!((find.replacement.as_deref(), find.field), (Some(""), crate::tui::find::Field::Query));
    assert!(draw(&mut app).contains("[ Replace all ]"));
    typed(&mut app, "beta");
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "B");
    assert_eq!(find_of(&app).unwrap().replacement.as_deref(), Some("B"));
    assert_eq!(found_selection(&app), Some(6..10));

    // Enter in Replace: this match, then the next is selected.
    press(&mut app, KeyCode::Enter);
    assert_eq!(text_of_find(&app), "alpha B\nBeta gamma beta\ndelta\n");
    assert_eq!(found_selection(&app), Some(8..12), "the next match, Beta");
    press(&mut app, KeyCode::Enter);
    assert_eq!(text_of_find(&app), "alpha B\nB gamma beta\ndelta\n");
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!(text_of_find(&app), "alpha B\nBeta gamma beta\ndelta\n", "one undo step each");

    // Replace all: every match, one step.
    alt(&mut app, 'a');
    assert_eq!(text_of_find(&app), "alpha B\nB gamma B\ndelta\n");
    assert_eq!(app.notice(), Some("Replaced 2 matches"));
    assert!(draw(&mut app).contains("No results"));
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!(text_of_find(&app), "alpha B\nBeta gamma beta\ndelta\n", "Replace all undone in one step");
    ctrl(&mut app, KeyCode::Char('y'));
    assert_eq!(text_of_find(&app), "alpha B\nB gamma B\ndelta\n", "and redone");

    // .*: groups expand into the replacement.
    ctrl(&mut app, KeyCode::Char('f'));
    for _ in 0..4 {
        press(&mut app, KeyCode::Backspace);
    }
    alt(&mut app, 'r');
    typed(&mut app, r"(\w+)a$");
    press(&mut app, KeyCode::Tab);
    for _ in 0..1 {
        press(&mut app, KeyCode::Backspace);
    }
    typed(&mut app, "[$1]");
    alt(&mut app, 'a');
    assert_eq!(text_of_find(&app), "alpha B\nB gamma B\n[delt]\n");
}

fn text_of_find(app: &App) -> String {
    app.docs()[&find_key()].text().unwrap().to_string()
}

/// 024 The Edit view 5: Find and Replace work in Edit, on the source, by
/// key, command and toggle.
#[test]
fn find_and_replace_work_in_edit_on_the_source() {
    let mut app = editing_app();
    let document = target(&app, PATH);
    assert_eq!(app.check(Cmd::ReplaceInDocument, &document), Ok(()));
    ctrl(&mut app, KeyCode::Char('f'));
    typed(&mut app, "**question");
    assert_eq!(selected(&app).as_deref(), Some("**Question"), "with the ** before it");
    let shown = draw(&mut app);
    assert!(shown.contains("1 of 1") && shown.contains("> **Question:** Why?"), "its line opened: {shown}");
    let toggle = app
        .hits()
        .iter()
        .find_map(|(rect, hit)| {
            matches!(hit, Hit::Find { part: crate::tui::find::Part::Toggle, .. }).then_some((rect.x + 1, rect.y))
        })
        .expect("the Replace marker");
    click(&mut app, crossterm::event::MouseButton::Left, toggle);
    assert!(draw(&mut app).contains("[ Replace all ]"), "{:?}", app.notice());
    typed(&mut app, "**Answer");
    press(&mut app, KeyCode::Enter);
    assert_eq!(text_of(&app), TEXT.replace("**Question", "**Answer"));
    ctrl(&mut app, KeyCode::Char('z'));
    assert_eq!(text_of(&app), TEXT, "one undo step");
}

/// The bar's controls answer the mouse: `Aa`, `.*`, `‹` `›`, the Replace
/// marker, the fields, Replace all and close, each named on hover.
#[test]
fn the_find_bars_controls_answer_the_mouse() {
    use crate::tui::find::Part;
    fn spot(app: &mut App, part: Part) -> (u16, u16) {
        draw(app);
        app.hits()
            .iter()
            .rev()
            .find_map(|(rect, hit)| {
                matches!(hit, Hit::Find { part: of, .. } if *of == part).then_some((rect.x, rect.y))
            })
            .unwrap_or_else(|| panic!("no {part:?}"))
    }
    let left = crossterm::event::MouseButton::Left;
    let mut app = find_app();
    ctrl(&mut app, KeyCode::Char('f'));
    typed(&mut app, "beta");
    let at = spot(&mut app, Part::Case);
    assert_eq!(app.hit_at(at.0, at.1).and_then(|hit| hit.name(&app)).as_deref(), Some(Part::Case.tip()));
    click(&mut app, left, at);
    assert!(find_of(&app).unwrap().case);
    assert_eq!(find_of(&app).unwrap().matches(), [6..10, 22..26]);
    let at = spot(&mut app, Part::Next);
    click(&mut app, left, at);
    assert_eq!(found_selection(&app), Some(22..26));
    let at = spot(&mut app, Part::Previous);
    click(&mut app, left, at);
    assert_eq!(found_selection(&app), Some(6..10));
    let at = spot(&mut app, Part::Regex);
    click(&mut app, left, at);
    assert!(find_of(&app).unwrap().regex);

    // The marker shows Replace; its field and Replace all.
    let at = spot(&mut app, Part::Toggle);
    click(&mut app, left, at);
    assert!(draw(&mut app).contains("[ Replace all ]"));
    let at = spot(&mut app, Part::Query);
    click(&mut app, left, at);
    assert_eq!(find_of(&app).unwrap().field, crate::tui::find::Field::Query);
    let at = spot(&mut app, Part::Replacement);
    click(&mut app, left, at);
    assert_eq!(find_of(&app).unwrap().field, crate::tui::find::Field::Replacement);
    typed(&mut app, "x");
    let at = spot(&mut app, Part::ReplaceAll);
    click(&mut app, left, at);
    assert_eq!(text_of_find(&app), "alpha x\nBeta gamma x\ndelta\n");
    let at = spot(&mut app, Part::Close);
    click(&mut app, left, at);
    assert!(find_of(&app).is_none());

    // A paste while typing in the bar goes into it.
    ctrl(&mut app, KeyCode::Char('f'));
    app.paste("gam\nma");
    assert_eq!(find_of(&app).unwrap().query, "gam");
    assert_eq!(text_of_find(&app), "alpha x\nBeta gamma x\ndelta\n", "nothing pasted into the text");
}

/// Find and replace 3 in a narrow Documents group (020 Phase 10, from the
/// `32-find` captures): the fields give way so Replace and Replace all
/// both fit its row, the query's as much as the replacement's (Phase 12).
#[test]
fn a_narrow_find_bar_keeps_replace_all_beside_a_shorter_replacement() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = find_app();
    ctrl(&mut app, KeyCode::Char('f'));
    typed(&mut app, "beta");
    let at = |app: &mut App, part: crate::tui::find::Part| {
        let mut terminal = Terminal::new(TestBackend::new(140, 36)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let drawn = terminal.backend().buffer().clone();
        let rect = app
            .hits()
            .iter()
            .rev()
            .find_map(|(rect, hit)| matches!(hit, Hit::Find { part: of, .. } if *of == part).then_some(*rect));
        (rect, crate::tui::app::text(&drawn).join("\n"))
    };
    let (query, _) = at(&mut app, crate::tui::find::Part::Query);
    let query = query.expect("the query field");
    assert!(query.right() < 100, "Documents is the narrow middle group at 140 columns: {query:?}");
    ctrl(&mut app, KeyCode::Char('h'));
    let (all, shown) = at(&mut app, crate::tui::find::Part::ReplaceAll);
    assert!(shown.contains("[ Replace ]") && shown.contains("[ Replace all ]"), "{shown}");
    let (field, _) = at(&mut app, crate::tui::find::Part::Replacement);
    let (all, field) = (all.unwrap(), field.unwrap());
    assert!(field.width >= 8 && field.width == query.width, "{field:?} gave way with {query:?}");
    assert!(all.x > field.right(), "Replace all after the field: {all:?}");
}

/// A long "Invalid: …" label keeps the find bar's two rows aligned (020
/// Phase 12, from the `32-find` captures): the query and the replacement
/// fields keep one width, which the label does not change, and a label too
/// long for its room is cut short, keeping the arrows and the close button.
#[test]
fn a_long_invalid_label_keeps_the_find_bars_rows_aligned() {
    use crate::tui::find::Part;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;
    let mut app = find_app();
    ctrl(&mut app, KeyCode::Char('h'));
    typed(&mut app, "beta");
    let at = |app: &mut App| {
        let mut terminal = Terminal::new(TestBackend::new(140, 36)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let drawn = crate::tui::app::text(terminal.backend().buffer()).join("\n");
        let rect = |part: Part| {
            app.hits()
                .iter()
                .rev()
                .find_map(|(rect, hit)| matches!(hit, Hit::Find { part: of, .. } if *of == part).then_some(*rect))
        };
        let parts = [Part::Query, Part::Replacement, Part::Next, Part::Close].map(rect);
        (parts, drawn)
    };
    let ([query, replacement, ..], _) = at(&mut app);
    let (query, replacement) = (query.unwrap(), replacement.unwrap());
    assert_eq!((query.x, query.width), (replacement.x, replacement.width), "the rows' fields line up");
    alt(&mut app, 'r');
    typed(&mut app, "(");
    let ([invalid, with, next, close], shown) = at(&mut app);
    assert!(shown.contains("Invalid: "), "{shown}");
    assert_eq!(invalid, Some(Rect { width: query.width, ..invalid.unwrap() }), "the label leaves the field as it was");
    assert_eq!(with.map(|with| (with.x, with.width)), Some((query.x, query.width)), "and Replace's row with it");
    let (next, close) = (next.expect("› kept"), close.expect("× kept"));
    assert!(next.x < close.x && close.x > query.right(), "{shown}");
}

/// The status line's key hints say that Edit is typed in, and what the
/// arrows do elsewhere (020 Phase 12, from the walkthrough): they move the
/// cursor, in Diff and a read-only document alike, and never `select` a
/// row or `scroll`.
#[test]
fn the_status_line_says_edit_is_typed_in_and_the_arrows_move_the_cursor_elsewhere() {
    let mut app = crate::tui::docview::tests::app();
    opened(&mut app, "/s/atlas/notes.md", "# Notes\n\n- [ ] one\n");
    let key: DocKey = ("alpha".into(), "/s/atlas/notes.md".into());
    let resource = key_resource(&key);
    assert_eq!(app.presentation_of(&resource), Presentation::Preview);
    let shown = draw(&mut app);
    assert!(shown.contains("(type to edit · Ctrl+S saves · Ctrl+Z undoes)"), "{shown}");
    let tab = app.panels().find(&resource).unwrap();
    app.present(tab, Presentation::Diff);
    let shown = draw(&mut app);
    assert!(shown.contains("(↑↓ move the cursor · Shift selects · Ctrl+C copies)"), "{shown}");
    app.present(tab, Presentation::Source);
    app.documents_mut().get_mut(&key).unwrap().read_only = Some("another client edits it".into());
    let shown = draw(&mut app);
    assert!(shown.contains("(↑↓ move the cursor · Shift selects · Ctrl+C copies)"), "{shown}");
    assert!(!shown.contains("↑↓ select") && !shown.contains("scroll)"), "{shown}");
}

/// The status line's input destination says typing goes to the find bar
/// while it does (020 Phase 10, from the `32-find` captures), and to the
/// text again once the bar closes.
#[test]
fn the_status_line_says_typing_goes_to_the_find_bar() {
    let mut app = find_app();
    ctrl(&mut app, KeyCode::Char('f'));
    let shown = draw(&mut app);
    assert!(shown.contains("Input → document find.txt · atlas · alpha (find bar: Enter next"), "{shown}");
    press(&mut app, KeyCode::Esc);
    let shown = draw(&mut app);
    assert!(shown.contains("(type to edit · Ctrl+S saves") && !shown.contains("find bar:"), "{shown}");
}

/// 020 Phase 06, Indentation 1 and 2: Enter keeps the line's indentation;
/// Tab and Shift+Tab indent and outdent selected lines by one level in
/// the file's own style (tabs, two spaces, else four), each one undo step.
#[test]
fn enter_keeps_indentation_and_tab_indents_selected_lines_in_the_files_style() {
    let files = [
        ("/s/atlas/tabs.rs", "fn a() {\n\tb();\n}\n", "\t"),
        ("/s/atlas/two.yaml", "a:\n  b: 1\n\nc: 2\n", "  "),
        ("/s/atlas/flat.txt", "one\ntwo\n", "    "),
    ];
    for (path, text, unit) in files {
        let mut app = crate::tui::docview::tests::app();
        opened(&mut app, path, text);
        let key: DocKey = ("alpha".into(), path.into());
        let text_now = |app: &App| app.docs()[&key].text().unwrap().to_string();

        // Enter at the end of the second line, then typing.
        with(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::End);
        press(&mut app, KeyCode::Enter);
        typed(&mut app, "x");
        let second = text.lines().nth(1).unwrap();
        let indent: String = second.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let expected = text.replacen(&format!("{second}\n"), &format!("{second}\n{indent}x\n"), 1);
        assert_eq!(text_now(&app), expected, "{path}: the new line starts as the one before");
        ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(text_now(&app), text, "{path}");

        // Every line selected: Tab indents each that has text.
        ctrl(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Tab);
        let indented: String =
            text.lines().map(|line| if line.is_empty() { "\n".into() } else { format!("{unit}{line}\n") }).collect();
        assert_eq!(text_now(&app), indented, "{path}: one level of {unit:?}");
        assert!(app.docs()[&key].buffer.as_ref().unwrap().selection().is_some(), "the lines stay selected");
        ctrl(&mut app, KeyCode::Char('z'));
        assert_eq!(text_now(&app), text, "{path}: one undo step");

        // Shift+Tab outdents a level; past column 0 a line stays.
        ctrl(&mut app, KeyCode::Char('a'));
        with(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT);
        let outdented: String = text.lines().flat_map(|line| [line.trim_start(), "\n"]).collect();
        assert_eq!(text_now(&app), outdented, "{path}");
        with(&mut app, KeyCode::BackTab, KeyModifiers::SHIFT);
        assert_eq!(text_now(&app), outdented, "{path}: nothing left to outdent");
        if outdented != text {
            ctrl(&mut app, KeyCode::Char('z'));
            assert_eq!(text_now(&app), text, "{path}: one undo step");
        }

        // Without lines selected, Tab is a tab.
        with(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
        press(&mut app, KeyCode::Tab);
        assert!(text_now(&app).starts_with('\t'), "{path}");
    }
}

/// The version a save to `segments` under `root` confirms.
fn version_at(text: &str, revision: &str, root: &str, segments: &[&str]) -> FileVersion {
    let mut version = version(text, revision);
    version.file = Location {
        workspace_id: Id::new("w1").unwrap(),
        root_id: Id::new(root).unwrap(),
        segments: segments.iter().map(|name| scryne_protocol::types::Name::utf8(*name)).collect(),
    };
    version
}

fn save_as_dialog(app: &App) -> &crate::tui::saveas::Dialog {
    match app.overlay() {
        Some(Overlay::SaveAs(dialog)) => dialog,
        other => panic!("no Save as dialog: {other:?}"),
    }
}

fn clear_name(app: &mut App) {
    for _ in 0..30 {
        press(app, KeyCode::Backspace);
    }
}

/// New file and scratches 5 and 6 for a file (questions 04, 2): Save as…
/// starts at the document's folder, steps to another project's folder and
/// a name with a new folder in it, and creates the file only if absent.
/// Until the save is confirmed nothing changes; then the tab, its text
/// and undo, is the new file's, in that project, and the original's
/// watch ends. A failure changes nothing.
#[test]
fn save_as_saves_a_file_into_another_projects_new_folder_and_the_tab_becomes_that_file() {
    let mut app = editing_app();
    let location = app.docs()[&key()].location.clone().unwrap();
    assert!(app.change(&key(), |buffer| {
        buffer.insert("Mine. ");
        true
    }));
    app.invoke(Cmd::SaveAs, target(&app, PATH));
    let shown = draw(&mut app);
    for text in ["Save as…", "Save /s/atlas/README.md · alpha", "To: alpha › atlas › /s/atlas"] {
        assert!(shown.contains(text), "{text}:\n{shown}");
    }
    assert!(shown.contains("✓ Save here: /s/atlas") && shown.contains("Name: README.md"), "{shown}");
    typed(&mut app, "x");
    assert_eq!(save_as_dialog(&app).browser.name.as_deref(), Some("README.md"), "typed at the name step only");

    // Up to alpha's projects, into notes and its folder, on to the name.
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert!(draw(&mut app).contains("To: alpha › notes › /s/notes"));
    press(&mut app, KeyCode::Enter);
    let shown = draw(&mut app);
    assert!(shown.contains("Name: README.md▏") && shown.contains("‹ Choose another folder than /s/notes"), "{shown}");
    clear_name(&mut app);
    typed(&mut app, "../out.md");
    assert!(saves(&press(&mut app, KeyCode::Enter)).is_empty(), "refused");
    assert!(draw(&mut app).contains("Not saved: the name stays inside the folder"));
    clear_name(&mut app);
    typed(&mut app, "new/notes.md");
    let [save] = &saves(&press(&mut app, KeyCode::Enter))[..] else { panic!("a save: {:?}", app.overlay()) };
    assert_eq!((save.file.root_id.as_str(), segments(&save.file)), ("r2", vec!["new".into(), "notes.md".into()]));
    assert_eq!(save.folder.as_ref().map(segments), Some(vec!["new".to_string()]), "its new folder made first");
    assert_eq!((save.expected.clone(), save.bytes.as_slice()), (None, format!("Mine. {TEXT}").as_bytes()));
    assert!(app.overlay().is_none());
    assert_eq!(app.notice(), Some("Saving README.md as /s/notes/new/notes.md…"));

    // Until it is confirmed nothing changes, and Save waits.
    assert!(tab_of(&app, PATH).is_some() && doc(&app).state == State::Editing);
    assert!(saves(&ctrl(&mut app, KeyCode::Char('s'))).is_empty(), "Save waits for Save as");
    assert!(app.check(Cmd::SaveAs, &target(&app, PATH)).unwrap_err().contains("a save is under way"));
    let notes = "/s/notes/new/notes.md";
    let saved = SaveOutcome::Saved(Box::new(version_at(&format!("Mine. {TEXT}"), "rev4", "r2", &["new", "notes.md"])));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: saved });
    assert_eq!(app.notice(), Some("Saved README.md as /s/notes/new/notes.md"));
    let moved: DocKey = ("alpha".into(), notes.into());
    assert!(!app.docs().contains_key(&key()) && tab_of(&app, PATH).is_none());
    let tab = tab_of(&app, notes).and_then(|tab| app.panels().tab(tab)).expect("the tab shows the new file");
    assert_eq!(tab.home.as_ref().map(|home| home.project.as_str()), Some("p2"), "in notes now");
    let active = Some(("alpha".to_string(), Id::new("p2").unwrap()));
    assert_eq!(app.nav().active, active, "notes is active, so Focus mode shows the tab");
    let new_doc = &app.docs()[&moved];
    assert_eq!((new_doc.state, new_doc.text().unwrap().as_ref()), (State::Following, format!("Mine. {TEXT}").as_str()));
    assert!(new_doc.buffer.as_ref().unwrap().can_undo(), "its undo history kept");
    let effects = settle(&mut app);
    assert!(effects.contains(&Effect::Link(0, Command::Files(FileCommand::Unwatch(location)))), "{effects:?}");

    // The original, untouched, opens again in Following file with its own
    // text and no draft, beside the new file's tab.
    opened(&mut app, PATH, TEXT);
    assert_eq!((doc(&app).state, text_of(&app)), (State::Following, TEXT.to_string()));
    assert!(!doc(&app).buffer.as_ref().is_some_and(|buffer| buffer.can_undo()), "no draft's undo history");
    assert!(tab_of(&app, PATH).is_some() && tab_of(&app, PATH) != tab_of(&app, notes));
    assert_eq!(app.docs()[&moved].text().unwrap().as_ref(), format!("Mine. {TEXT}").as_str());

    // A failure leaves everything as it was.
    app.invoke(Cmd::SaveAs, target(&app, notes));
    press(&mut app, KeyCode::Enter);
    clear_name(&mut app);
    typed(&mut app, "other.md");
    let [save] = &saves(&press(&mut app, KeyCode::Enter))[..] else { panic!("a save") };
    let failed = SaveOutcome::Failed("The disk is full".into());
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: failed });
    assert_eq!(app.notice(), Some("Not saved as /s/notes/new/other.md: The disk is full; nothing changed"));
    assert!(tab_of(&app, notes).is_some() && app.docs()[&moved].saving.is_none());
}

/// A scratch's Save is Save as (New file and scratches 6): it starts at
/// its project's folders; a name in use, once looked at, offers Replace,
/// saved over the file at its revision, or Another name…, back to the
/// name. Saved, the scratch is that file and leaves its Scratch group.
#[test]
fn a_scratchs_save_is_save_as_and_a_name_in_use_offers_replace_or_another_name() {
    let mut app = editing_app();
    app.nav_mut().activate("alpha", &Id::new("p1").unwrap());
    app.invoke(Cmd::NewScratch, crate::tui::commands::Target::none());
    let scratch: DocKey = ("alpha".into(), crate::tui::document::scratch_path("p1", "Scratch-1"));
    assert!(app.change(&scratch, |buffer| {
        buffer.insert("Plan.");
        true
    }));
    assert!(app.check(Cmd::Save, &target(&app, &scratch.1)).is_ok(), "a scratch's Save is Save as");
    assert!(saves(&app.invoke(Cmd::Save, target(&app, &scratch.1))).is_empty(), "it asks where first");
    let shown = draw(&mut app);
    assert!(shown.contains("Save Scratch-1 · alpha") && shown.contains("To: alpha › atlas › choose a folder"));
    assert!(shown.contains("▸ /s/atlas"), "{shown}");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    assert_eq!(save_as_dialog(&app).browser.name.as_deref(), Some("Scratch-1"));
    clear_name(&mut app);
    typed(&mut app, "taken.md");
    let [save] = &saves(&press(&mut app, KeyCode::Enter))[..] else { panic!("a save") };
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Conflict(None) });
    assert!(app.docs()[&scratch].scratch.is_some() && app.docs()[&scratch].saving.is_none());
    let effects = settle(&mut app);
    let checks: Vec<(u64, Location)> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Probe { request, file, .. })) => Some((*request, file.clone())),
            _ => None,
        })
        .collect();
    let [(check, file)] = &checks[..] else { panic!("{effects:?}") };
    assert_eq!(segments(file), ["taken.md"]);
    let taken = crate::tui::fetch::Probed::Taken(Some(Id::new("rev3").unwrap()));
    update(&mut app, Update::Probed { request: *check, outcome: taken });
    let shown = draw(&mut app);
    assert!(
        shown.contains("Name in use") && shown.contains("taken.md already exists at /s/atlas/taken.md."),
        "{shown}"
    );

    // Replace: saved over the file at the revision looked at; it fails,
    // and the scratch stays as it was.
    let [save] = &saves(&press(&mut app, KeyCode::Char('r')))[..] else { panic!("Replace saves") };
    assert_eq!(save.expected.as_ref().map(Id::as_str), Some("rev3"));
    assert_eq!(app.notice(), Some("Saving Scratch-1 over /s/atlas/taken.md…"));
    let failed = SaveOutcome::NotRun("the connection went".into());
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: failed });
    assert!(app.docs()[&scratch].scratch.is_some() && !app.scratches().is_empty());

    // Another name…: back to the name, saying why.
    let [save] = &saves(&{
        app.invoke(Cmd::SaveAs, target(&app, &scratch.1));
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Enter);
        clear_name(&mut app);
        typed(&mut app, "taken.md");
        press(&mut app, KeyCode::Enter)
    })[..] else {
        panic!("a save")
    };
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Conflict(None) });
    let [(check, _)] = &settle(&mut app)
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Probe { request, file, .. })) => Some((*request, file.clone())),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("checked")
    };
    let taken = crate::tui::fetch::Probed::Taken(Some(Id::new("rev3").unwrap()));
    update(&mut app, Update::Probed { request: *check, outcome: taken });
    press(&mut app, KeyCode::Char('n'));
    let shown = draw(&mut app);
    assert!(shown.contains("Not saved: /s/atlas/taken.md is taken; type another name"), "{shown}");
    assert!(shown.contains("Name: taken.md▏"), "{shown}");
    clear_name(&mut app);
    typed(&mut app, "plan.md");
    let [save] = &saves(&press(&mut app, KeyCode::Enter))[..] else { panic!("a save") };
    assert_eq!((save.expected.clone(), segments(&save.file)), (None, vec!["plan.md".to_string()]));
    let saved = SaveOutcome::Saved(Box::new(version_at("Plan.", "rev1", "r1", &["plan.md"])));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: saved });
    assert_eq!(app.notice(), Some("Saved Scratch-1 as /s/atlas/plan.md; the scratch is that file now"));
    let plan: DocKey = ("alpha".into(), "/s/atlas/plan.md".into());
    assert!(!app.docs().contains_key(&scratch) && app.docs()[&plan].scratch.is_none());
    assert!(app.scratches().is_empty(), "it left the Scratch group");
    let tab = tab_of(&app, "/s/atlas/plan.md").and_then(|tab| app.panels().tab(tab)).expect("its tab");
    assert_eq!(tab.role, crate::tui::layout::Role::Document);
    assert!(!crate::tui::scratch::is_scratch_view(&tab.view), "no longer italic");
}

/// The document key of alpha's daemon settings file.
fn settings_key() -> DocKey {
    ("alpha".into(), document::SETTINGS.into())
}

fn settings_doc(app: &App) -> &Document {
    &app.docs()[&settings_key()]
}

/// The settings file reads an effect list asks for: request and known digest.
fn settings_reads(effects: &[Effect]) -> Vec<(u64, Option<Digest>)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::ReadSettings { request, known }) => Some((*request, *known)),
            _ => None,
        })
        .collect()
}

fn settings_saves(effects: &[Effect]) -> Vec<SettingsRequest> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::SaveSettings(request)) => Some(request.clone()),
            _ => None,
        })
        .collect()
}

/// Answers a settings file read with `text` at `revision`, none when the
/// file is missing, as the worker reports `daemon.settingsFile`.
fn settings_read(app: &mut App, request: u64, text: &str, revision: Option<&str>) {
    let revision = revision.map(|revision| Id::new(revision).unwrap());
    let version = document::settings_version(&Id::new("w1").unwrap(), revision.as_ref(), text.as_bytes());
    update(app, Update::Read { request, outcome: Ok(Fetched::Bytes(version, text.as_bytes().to_vec())) });
}

const SETTINGS_TEXT: &str = "[profiles.shell]\nname = \"Shell\"\nkind = \"shell\"\n";

/// Edit workspace settings… on alpha, its file read at `revision`, in
/// Source with the cursor at the end.
fn settings_app(text: &str, revision: Option<&str>) -> App {
    let mut app = app();
    let alpha = CmdTarget { item: Item::Workspace("alpha".into()), tab: None, group: None };
    assert_eq!(app.invoke(Cmd::WorkspaceSettings, alpha), Vec::<Effect>::new());
    let effects = settle(&mut app);
    let [(request, None)] = &settings_reads(&effects)[..] else { panic!("{effects:?}") };
    assert!(reads(&effects).is_empty(), "never read as a file under a root: {effects:?}");
    settings_read(&mut app, *request, text, revision);
    settle(&mut app);
    app.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    app
}

/// 017 Phase 18: a settings document's state line ends in its file's path,
/// which keeps its end where the line does not fit.
#[test]
fn a_settings_documents_state_keeps_its_files_end() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    let mut app = settings_app(SETTINGS_TEXT, Some("sf1"));
    let file = "/home/a/.config/scryned/profiles/agents/and/shells/settings.toml".to_string();
    let read = crate::tui::model::DaemonSettings { file: Some(file), ..Default::default() };
    update(&mut app, Update::Settings(Box::new(read)));
    let mut terminal = Terminal::new(TestBackend::new(260, 30)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let rows = crate::tui::app::text(terminal.backend().buffer());
    let all = rows.join("\n");
    let row = rows.iter().find(|row| row.contains("alpha's daemon settings")).unwrap_or_else(|| panic!("{all}"));
    assert!(row.contains("alpha's daemon settings: …/") && row.contains("/settings.toml"), "{all}");
}

/// Spec Settings file 6, Phase 10: Edit workspace settings… opens the
/// daemon's settings file as a Source document read through
/// `daemon.settingsFile`; Save sends `daemon.saveSettings` with the
/// revision read, and a confirmed save follows the file. The daemon's
/// `event.settingsChanged` reads it again, against the digest it has.
#[test]
fn edit_workspace_settings_reads_the_file_and_save_sends_its_revision() {
    let mut app = settings_app(SETTINGS_TEXT, Some("sf1"));
    let resource = key_resource(&settings_key());
    assert_eq!(app.presentation_of(&resource), Presentation::Source);
    assert_eq!(app.view_label(&resource), "settings.toml");
    let shown = draw(&mut app);
    assert!(shown.contains("[profiles.shell]") && shown.contains("Following file"), "{shown}");
    assert!(shown.contains("alpha's daemon settings"), "{shown}");
    assert_eq!(settings_doc(&app).location, None, "outside every root");

    typed(&mut app, "icon = \"shell\"\n");
    assert_eq!(settings_doc(&app).state, State::Editing);
    let effects = ctrl(&mut app, KeyCode::Char('s'));
    let [save] = &settings_saves(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(save.expected.as_ref().map(Id::as_str), Some("sf1"));
    assert_eq!(&*save.text, format!("{SETTINGS_TEXT}icon = \"shell\"\n"));
    assert!(saves(&effects).is_empty(), "never a file save");
    let saved =
        document::settings_version(&Id::new("w1").unwrap(), Some(&Id::new("sf2").unwrap()), save.text.as_bytes());
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Saved(Box::new(saved)) });
    assert_eq!(settings_doc(&app).state, State::Following);
    assert_eq!(app.notice(), Some("Saved settings.toml"));

    // The daemon says its settings changed: the file is read again.
    update(&mut app, Update::Settings(Box::default()));
    let effects = settle(&mut app);
    let [(_, Some(known))] = &settings_reads(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(*known, Digest::of(save.text.as_bytes()));

    // A missing file reads as the daemon's example; its save creates it.
    let mut app = settings_app("# [profiles.shell]\n", None);
    typed(&mut app, "[env]\n");
    let [save] = &settings_saves(&ctrl(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    assert_eq!(save.expected, None, "created only where there is no file");
}

/// Spec Settings file 6: an invalid save keeps the draft and shows the
/// daemon's reason with its line and column, on the notice and the
/// document's state line, until the next save.
#[test]
fn an_invalid_settings_save_keeps_the_draft_and_shows_line_and_column() {
    let mut app = settings_app(SETTINGS_TEXT, Some("sf1"));
    typed(&mut app, "kind = 3\n");
    let draft = settings_doc(&app).text().unwrap().to_string();
    let [save] = &settings_saves(&ctrl(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    let error = scryne_protocol::methods::SettingsError {
        message: "duplicate key `kind` in table `profiles.shell`".into(),
        line: 4,
        column: 1,
    };
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Invalid(error) });
    let doc = settings_doc(&app);
    assert_eq!((doc.state, doc.text().unwrap().to_string()), (State::Editing, draft));
    assert!(doc.saving.is_none());
    assert_eq!(
        app.notice(),
        Some(
            "settings.toml was not saved: line 4, column 1: duplicate key `kind` in table `profiles.shell`; your \
             draft is kept"
        )
    );
    assert!(draw(&mut app).contains("not saved: line 4, column 1"));
    let [again] = &settings_saves(&ctrl(&mut app, KeyCode::Char('s')))[..] else { panic!("saved again") };
    assert_eq!(again.expected.as_ref().map(Id::as_str), Some("sf1"));
    assert!(settings_doc(&app).refused.is_none(), "a new save clears it");
}

/// Spec Settings file 6: a stale revision's `conflict` keeps the draft
/// and offers Review changes with the server's text, as for a file; Keep
/// my draft saves against the revision reviewed.
#[test]
fn a_settings_conflict_offers_review_as_for_a_file() {
    let mut app = settings_app(SETTINGS_TEXT, Some("sf1"));
    typed(&mut app, "icon = \"mine\"\n");
    let draft = settings_doc(&app).text().unwrap().to_string();
    let [save] = &settings_saves(&ctrl(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    let conflict = SaveOutcome::Conflict(Some(Id::new("sf3").unwrap()));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: conflict });
    assert_eq!(settings_doc(&app).state, State::Editing);
    assert!(app.notice().unwrap().contains("changed on the server, so nothing was written"));
    let effects = settle(&mut app);
    let [(request, Some(_))] = &settings_reads(&effects)[..] else { panic!("read again: {effects:?}") };
    settings_read(&mut app, *request, "[env]\nEDITOR = \"vi\"\n", Some("sf3"));
    let shown = draw(&mut app);
    assert!(shown.contains("File changed on server · Review changes"), "{shown}");
    assert_eq!(settings_doc(&app).text().unwrap().to_string(), draft, "the draft is never replaced");

    let target = CmdTarget {
        item: Item::File { workspace: "alpha".into(), path: document::SETTINGS.into() },
        tab: app.panels().find(&key_resource(&settings_key())),
        group: None,
    };
    app.invoke(Cmd::ReviewChanges, target);
    assert!(matches!(app.overlay(), Some(Overlay::Review { .. })));
    let shown = draw(&mut app);
    assert!(shown.contains("Base · sf1") && shown.contains("Server · sf3"), "{shown}");
    assert!(shown.contains("EDITOR = \"vi\""), "{shown}");
    press(&mut app, KeyCode::Char('k'));
    let [save] = &settings_saves(&ctrl(&mut app, KeyCode::Char('s')))[..] else { panic!("a save") };
    assert_eq!(save.expected.as_ref().map(Id::as_str), Some("sf3"), "checked against the text reviewed");
}

/// Save as… and Move to… put their location rows under the lines above
/// them as the dialog wraps those, by word: a long path takes a row of its
/// own, more than the line's cells over the width, and the rows never
/// cover the `To:` line (macOS's long temporary paths did).
#[test]
fn dialog_rows_count_word_wrapped_rows() {
    let path = "/private/var/folders/jn/h2s6tv791h76hrvb66f711gm0000gn/T/scryne-it-14447-381/work/atlas/README.md";
    let lines = [Line::from(format!("Save {path} · alpha as a new file")), Line::from("To: alpha › choose a project")];
    let width = 100;
    assert_eq!(lines[0].width().div_ceil(usize::from(width)), 2, "by cells it would take two rows");
    assert_eq!(super::dialog_rows(&lines, width), 4, "Save, the path, the rest, then To");
}

/// 020 Find and replace 3: a query typed in a data file's Preview before
/// the layout of an edit came (Replace all, then Preview at once) has its
/// first match selected once that layout comes, as typing it then would
/// have. In Edit, whose matches are the source's, it is found at once, and
/// Enter goes to it.
#[test]
fn find_in_preview_selects_a_match_that_comes_with_a_later_layout() {
    const DATA: &str = "/s/atlas/data.json";
    for (path, text) in [(DATA, "[\n  1\n]\n"), (PATH, TEXT)] {
        let mut app = crate::tui::docview::tests::app();
        opened(&mut app, path, text);
        let shows = if path == DATA { Cmd::ShowPreview } else { Cmd::ShowEdit };
        app.invoke(shows, target(&app, path));
        settle(&mut app);
        ctrl(&mut app, KeyCode::Char('f'));
        typed(&mut app, "sample");
        assert!(draw(&mut app).contains("No results"));
        assert!(app.change(&("alpha".into(), path.into()), |buffer| {
            buffer.replace(0..0, if path == DATA { "[\"sample\"," } else { "A sample. " }, None);
            if path == DATA { buffer.replace(10..11, "", None).is_some() } else { true }
        }));
        if path == PATH {
            assert!(draw(&mut app).contains("1 match"));
            press(&mut app, KeyCode::Enter);
        }
        settle(&mut app);
        let shown = draw(&mut app);
        assert!(shown.contains("1 of 1"), "{shown}");
    }
}
