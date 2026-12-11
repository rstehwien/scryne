//! Editing on Ratatui's `TestBackend`: one buffer and undo for Source and
//! Preview, rendered edits refused when stale, comments and replies,
//! saves with the draft's starting revision, conflicts and Review, unknown
//! outcomes looked up after reconnecting, and the questions asked before
//! a draft is closed or lost.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use scryne_protocol::types::{Digest, FileVersion};

use super::*;
use crate::tui::app::plain;
use crate::tui::document::Row;
use crate::tui::docview::tests::{
    answer, app, bytes, draw, opened, reads, rows, settle, tab_of, target, temporary, version,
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

/// Selects the first Preview row whose text holds `needle`.
fn select(app: &mut App, needle: &str) {
    let doc = app.documents_mut().get_mut(&key()).unwrap();
    let rendered = doc.rendered().expect("laid out");
    let rows = doc.rows(rendered);
    let row = rows
        .iter()
        .position(|row| match row {
            Row::Line(piece) => {
                matches!(&rendered.pieces[*piece], Piece::Line(line) if line.text().contains(needle))
            }
            _ => false,
        })
        .unwrap_or_else(|| panic!("no row shows {needle}"));
    doc.selected = row;
}

fn update(app: &mut App, update: Update) {
    app.apply(Message { workspace: 0, update });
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

/// Opens the fixture in Preview, laid out.
fn editing_app() -> App {
    let mut app = app();
    opened(&mut app, PATH, TEXT);
    app
}

#[test]
fn source_and_preview_edit_one_buffer_with_one_undo_history() {
    let mut app = editing_app();
    assert!(temporary(&app, PATH));
    assert_eq!(doc(&app).state, State::Following);
    select(&mut app, "one");
    press(&mut app, KeyCode::Char(' '));
    assert!(text_of(&app).contains("- [x] one\n- [x] two"), "{}", text_of(&app));
    assert_eq!(doc(&app).state, State::Editing);
    assert!(!temporary(&app, PATH), "editing keeps the tab");
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("[x] one") && shown.contains("Editing draft"), "{shown}");

    // Source shows the same buffer, and typing there shows in Preview.
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    assert!(draw(&mut app).contains("- [x] one"));
    app.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    typed(&mut app, "Zed");
    assert!(text_of(&app).ends_with("Last line.\nZed"));
    assert!(app.cursor().is_some() || draw(&mut app).contains("Zed"));
    app.invoke(Cmd::ShowPreview, target(&app, PATH));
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
fn right_click_selects_the_preview_block_so_its_menu_acts_on_it() {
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
    // Another view's edit moves every block before Preview lays it out again.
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
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(text_of(&app), before, "nothing was toggled");
    assert!(app.notice().unwrap_or_default().contains("changed since"), "{:?}", app.notice());
    // Once laid out again, the same keys act on the block shown.
    settle(&mut app);
    select(&mut app, "one");
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(text_of(&app), before.replace("- [ ] one", "- [x] one"));
    assert!(text_of(&app).contains("- [ ] zero"), "the block that moved under it is untouched");

    // A comment opened before the text moved is refused at its first character.
    settle(&mut app);
    select(&mut app, "First paragraph");
    press(&mut app, KeyCode::Enter);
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
    press(&mut app, KeyCode::Enter);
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
    assert!(shown.contains("Note: Hi"), "{shown}");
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
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.overlay(), Some(Overlay::Comment(comment)) if comment.reply));
    typed(&mut app, "ok");
    press(&mut app, KeyCode::Esc);
    assert!(text_of(&app).contains("> **Question:** Why?\n>\n> > **Reply:** ok\n\nLast line."), "{}", text_of(&app));
    settle(&mut app);
    assert!(draw(&mut app).contains("Reply: ok"));
}

#[test]
fn save_sends_the_drafts_starting_revision_and_a_confirmed_save_follows_the_file() {
    let mut app = editing_app();
    select(&mut app, "one");
    press(&mut app, KeyCode::Char(' '));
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
    press(&mut app, KeyCode::Char(' '));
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
    press(&mut app, KeyCode::Char(' '));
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
    assert_eq!(
        effects,
        vec![Effect::Host(Action::Copy { text: draft.clone(), local: true, what: "the draft".into() })]
    );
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
    press(&mut app, KeyCode::Char(' '));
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
    press(&mut app, KeyCode::Char(' '));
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
    press(&mut app, KeyCode::Char(' '));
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
    press(&mut app, KeyCode::Char(' '));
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
    press(&mut app, KeyCode::Char(' '));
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
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(ctrl(&mut app, KeyCode::Char('q')), Vec::new());
    assert!(draw(&mut app).contains("Unsaved drafts"));
    assert_eq!(press(&mut app, KeyCode::Char('q')), vec![Effect::Quit]);
    let mut app = editing_app();
    select(&mut app, "one");
    press(&mut app, KeyCode::Char(' '));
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
    press(&mut app, KeyCode::Char(' '));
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
        assert!(draw(&mut app).contains("Scripted: this protocol and prototype do not do this yet"));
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
