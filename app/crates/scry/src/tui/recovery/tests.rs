//! The recovery store on Ratatui's `TestBackend`, against a temporary
//! client state directory and the model's clock: checkpoints while typing
//! and at transitions, restore connected or not with Review, release on a
//! confirmed save or a Discard, the budget, a failed write, the lock and a
//! record with no location.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use scryne_protocol::types::Id;

use super::*;
use crate::tui::app::{Overlay, plain};
use crate::tui::commands::{Cmd, Item, Target};
use crate::tui::docview::tests::{app, bytes, draw, opened, reads, settle, tab_of, target, version};
use crate::tui::link::Command;
use crate::tui::model::{Message, Update, Workspace};
use crate::tui::save::{SaveOutcome, SaveRequest};

const PATH: &str = "/s/atlas/README.md";
const TEXT: &str = "# Notes\n\nFirst paragraph.\n";

fn key() -> DocKey {
    ("alpha".into(), PATH.into())
}

/// A client state directory of the test's own, empty.
fn state(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("scry-recovery-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn held(dir: &Path, budget: u64) -> Opened {
    let opened = Store::open(dir, budget);
    assert!(matches!(opened, Opened::Held { .. }), "the store is held");
    opened
}

/// The record files in the store, decoded.
fn on_disk(dir: &Path) -> Vec<Record> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(Store::records(dir)).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "record") {
            found.push(Record::decode(&std::fs::read(&path).unwrap()).unwrap());
        }
    }
    found
}

fn text_of(app: &App) -> String {
    app.docs()[&key()].text().unwrap().to_string()
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        app.key(plain(KeyCode::Char(c)));
    }
}

fn ctrl(app: &mut App, c: char) -> Vec<Effect> {
    app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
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

fn update(app: &mut App, update: Update) {
    app.apply(Message { workspace: 0, generation: 0, update });
}

/// The fixture open in Source with the store of `dir`, the cursor at its end.
fn editing(dir: &Path, budget: u64) -> App {
    let mut app = app();
    app.open_recovery(held(dir, budget), true);
    opened(&mut app, PATH, TEXT);
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    app.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    app
}

fn record(place: Place, draft: &str) -> Record {
    Record {
        workspace: "alpha".into(),
        workspace_id: Some(Id::new("w1").unwrap()),
        place,
        separator: '/',
        base: None,
        draft: draft.into(),
        generation: 3,
        new_file: false,
        folder: None,
        deleted: false,
        pending: None,
        hidden: false,
        checkpoint_ms: 0,
    }
}

#[test]
fn records_round_trip_through_their_file_and_a_damaged_one_is_refused() {
    let mut file = record(Place::File { path: PATH.into(), location: None, home: Some("p1".into()) }, "draft ✓");
    file.base = Some((version(TEXT, "rev1"), Arc::new(TEXT.as_bytes().to_vec())));
    file.pending = Some(PendingSave {
        operation: Id::new("op1").unwrap(),
        generation: 2,
        sent_ms: 7,
        bytes: Arc::new(b"submitted".to_vec()),
        // Save as's destination round-trips with it (020 Phase 12).
        to: Some(crate::tui::saveas::Target {
            workspace: "beta".into(),
            project: Some(Id::new("p9").unwrap()),
            root: Id::new("r9").unwrap(),
            segments: vec!["new".into(), "copy.md".into()],
            folders: true,
            path: "/b/new/copy.md".into(),
            separator: '/',
        }),
    });
    let encoded = file.encode();
    assert_eq!(Record::decode(&encoded).unwrap(), file);
    // A pending save of its own file writes no `to`, as records did before.
    let mut own = file.clone();
    own.pending.as_mut().unwrap().to = None;
    assert!(!String::from_utf8_lossy(&own.encode()).contains(r#""to":"#));
    assert_eq!(Record::decode(&own.encode()).unwrap(), own);
    let scratch = record(Place::Unsaved { name: "Meeting notes".into(), project: "p1".into() }, "Agenda");
    assert_eq!(Record::decode(&scratch.encode()).unwrap(), scratch);
    assert_eq!(scratch.key(), ("alpha".to_string(), "scratch:p1/Meeting notes".to_string()));

    assert!(Record::decode(&encoded[..encoded.len() - 1]).unwrap_err().contains("cut short"));
    let mut longer = encoded.clone();
    longer.push(b'x');
    assert!(Record::decode(&longer).unwrap_err().contains("longer"));
    assert!(Record::decode(b"something else").is_err());
}

/// Typing commits within a period of its first uncommitted change however
/// long it goes on, never on every key; a transition commits at once.
#[test]
fn typing_is_checkpointed_every_period_and_transitions_at_once() {
    let dir = state("typing");
    let mut app = editing(&dir, BUDGET);
    let start = app.now();
    assert!(on_disk(&dir).is_empty(), "Following file has no record");

    // The first change enters Editing draft: a transition, committed at once.
    typed(&mut app, "a");
    app.checkpoint(false);
    assert_eq!(app.recovery().commits(), 1);
    assert_eq!(&*on_disk(&dir)[0].draft, format!("{TEXT}a"));

    // A key every 100 ms for six seconds.
    let mut commits = vec![start];
    for step in 1..=60 {
        app.set_now(start + Duration::from_millis(step * 100));
        typed(&mut app, "b");
        let before = app.recovery().commits();
        app.checkpoint(false);
        if app.recovery().commits() > before {
            commits.push(app.now());
        }
        assert!(app.wake_at().is_some_and(|at| at <= app.now() + PERIOD) || app.recovery().dirty.is_empty());
    }
    let gaps: Vec<Duration> = commits.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(gaps.iter().all(|gap| *gap <= Duration::from_secs(2)), "{gaps:?}");
    assert!(commits.len() >= 5 && commits.len() < 15, "{} commits for 60 keys", commits.len());
    // The last keys are committed a period later, with no key pressed.
    app.set_now(app.now() + PERIOD);
    app.checkpoint(false);
    assert_eq!(&*on_disk(&dir)[0].draft, text_of(&app));
    assert_eq!(on_disk(&dir)[0].generation, app.docs()[&key()].generation);

    // A save sent is a transition: its record holds it at once.
    typed(&mut app, "c");
    let effects = ctrl(&mut app, 's');
    let [request] = &saves(&effects)[..] else { panic!("{effects:?}") };
    app.checkpoint(false);
    let kept = &on_disk(&dir)[0];
    assert_eq!(kept.pending.as_ref().map(|pending| pending.operation.clone()), Some(request.operation.clone()));
    assert_eq!(&*kept.draft, text_of(&app), "the draft too, typed just before");

    // Its confirmed save of the current text releases the record.
    let saved = SaveOutcome::Saved(Box::new(version(&text_of(&app), "rev2")));
    update(&mut app, Update::Saved { operation: request.operation.clone(), outcome: saved });
    app.checkpoint(false);
    assert!(on_disk(&dir).is_empty(), "released once saved");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A save of an older generation keeps the record, now over the saved
/// base; quitting flushes typing not committed yet.
#[test]
fn an_older_generations_save_keeps_the_record_and_quitting_flushes() {
    let dir = state("older");
    let mut app = editing(&dir, BUDGET);
    typed(&mut app, "one");
    let effects = ctrl(&mut app, 's');
    let [request] = &saves(&effects)[..] else { panic!("{effects:?}") };
    let submitted = String::from_utf8(request.bytes.to_vec()).unwrap();
    typed(&mut app, " two");
    let saved = SaveOutcome::Saved(Box::new(version(&submitted, "rev2")));
    update(&mut app, Update::Saved { operation: request.operation.clone(), outcome: saved });
    app.checkpoint(false);
    let kept = &on_disk(&dir)[0];
    assert_eq!(kept.base.as_ref().map(|(version, _)| version.revision.as_str()), Some("rev2"));
    assert!(kept.pending.is_none());
    typed(&mut app, " three");
    app.checkpoint(false);
    assert!(!on_disk(&dir)[0].draft.ends_with("three"), "not due yet");
    assert_eq!(app.quit(), vec![Effect::Quit], "drafts are kept, so quitting asks nothing");
    assert!(on_disk(&dir)[0].draft.ends_with("one two three"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A draft restored on launch is an open Kept document in Editing draft;
/// its file is read again and a change there goes to Review, which takes
/// the server's text as an explicit discard of the draft.
#[test]
fn a_restored_draft_opens_in_editing_and_reconciles_through_review() {
    let dir = state("restore");
    let mut first = editing(&dir, BUDGET);
    typed(&mut first, " mine");
    let generation = first.docs()[&key()].generation;
    first.checkpoint(true);
    drop(first);

    let mut app = app();
    app.open_recovery(held(&dir, BUDGET), true);
    assert!(app.notice().unwrap().starts_with("Restored a draft from the last run: README.md"));
    let doc = &app.docs()[&key()];
    assert_eq!((doc.state, doc.generation, doc.restored), (State::Editing, generation, true));
    assert!(doc.content.as_ref().unwrap().outdated, "its base's revision is from an earlier connection");
    assert!(tab_of(&app, PATH).is_some_and(|tab| !app.panels().tab(tab).unwrap().temporary));
    let effects = settle(&mut app);
    let [(request, _, Some(known))] = &reads(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(*known, version(TEXT, "rev1").sha256);
    assert!(draw(&mut app).contains("Editing draft · restored from the last run"));

    // The file changed while the TUI was gone: Review, with no merge.
    bytes(&mut app, *request, "# Notes\n\nAn agent's paragraph.\n", "rev5");
    assert!(app.docs()[&key()].changed);
    assert_eq!(text_of(&app), format!("{TEXT} mine"), "the draft never changes by itself");
    app.invoke(Cmd::ReviewChanges, target(&app, PATH));
    let shown = draw(&mut app);
    for choice in ["[ Keep my draft ]", "[ Take server text ]", "[ Copy draft ]", "nothing is merged"] {
        assert!(shown.contains(choice), "{choice}:\n{shown}");
    }
    app.key(plain(KeyCode::Char('t')));
    app.checkpoint(false);
    assert!(on_disk(&dir).is_empty(), "taking the server text discards the draft");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// With its workspace not connected, a draft is restored all the same; a
/// save that was sent is looked up once connected, never sent again.
#[test]
fn a_draft_is_restored_offline_and_its_pending_save_is_looked_up_once_connected() {
    let dir = state("offline");
    let mut first = editing(&dir, BUDGET);
    typed(&mut first, " offline");
    let effects = ctrl(&mut first, 's');
    let [request] = &saves(&effects)[..] else { panic!("{effects:?}") };
    first.checkpoint(false);
    drop(first);

    let alpha = Workspace::new("alpha", Id::new("w1").unwrap(), true);
    let mut app = App::new(vec![alpha], crate::tui::glyphs::GlyphSet::Unicode, BTreeMap::new(), false, false);
    app.open_recovery(held(&dir, BUDGET), true);
    let effects = settle(&mut app);
    assert!(reads(&effects).is_empty() && saves(&effects).is_empty(), "{effects:?}");
    let shown = draw(&mut app);
    assert!(shown.contains("offline") && shown.contains("Editing draft · restored from the last run"), "{shown}");
    let saving = app.docs()[&key()].saving.as_ref().unwrap();
    assert!(saving.unknown.is_some() && !saving.looking && saving.operation == request.operation);

    let now = app.now();
    for update in
        [Update::Snapshot(crate::tui::docview::tests::rows()), Update::Link(crate::tui::model::Link::Connected)]
    {
        app.apply(Message { workspace: 0, generation: 0, update });
    }
    app.set_now(now);
    let effects = settle(&mut app);
    let looked: Vec<&Id> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Lookup { operation, .. }) => Some(operation),
            _ => None,
        })
        .collect();
    assert_eq!(looked, [&request.operation]);
    assert!(saves(&effects).is_empty(), "never sent again by itself");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Discard as the last view closes releases the record; a view closed
/// without one leaves it kept.
#[test]
fn discard_releases_the_record_and_nothing_else_does() {
    let dir = state("discard");
    let mut app = editing(&dir, BUDGET);
    typed(&mut app, "x");
    app.checkpoint(false);
    assert_eq!(on_disk(&dir).len(), 1);
    // Closing without a Discard (as a layout change may) keeps the record.
    let tab = tab_of(&app, PATH).unwrap();
    app.close_tab(tab);
    settle(&mut app);
    app.checkpoint(true);
    assert_eq!(on_disk(&dir).len(), 1, "kept: neither saved nor discarded");
    drop(app);

    let mut app = crate::tui::docview::tests::app();
    app.open_recovery(held(&dir, BUDGET), true);
    settle(&mut app);
    assert!(text_of(&app).ends_with('x'));
    app.invoke(Cmd::CloseView, target(&app, PATH));
    assert!(draw(&mut app).contains("Close an unsaved draft?"));
    app.key(plain(KeyCode::Char('d')));
    app.checkpoint(true);
    settle(&mut app);
    app.checkpoint(true);
    assert!(on_disk(&dir).is_empty(), "Discard releases it");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A write past the budget, or one that fails, keeps the last checkpoint,
/// marks the document Recovery impaired and offers Save and Export draft;
/// the write is tried again and the mark goes once it succeeds.
#[test]
fn a_full_budget_or_a_failed_write_keeps_the_last_checkpoint_and_says_recovery_is_impaired() {
    let dir = state("budget");
    let mut app = editing(&dir, 2048);
    typed(&mut app, "small");
    app.checkpoint(false);
    let kept = on_disk(&dir)[0].draft.to_string();
    app.paste(&"x".repeat(4096));
    app.checkpoint(false);
    app.set_now(app.now() + PERIOD);
    app.checkpoint(false);
    assert_eq!(on_disk(&dir)[0].draft.to_string(), kept, "the last checkpoint stays");
    assert!(app.notice().unwrap().starts_with("Recovery impaired for README.md: its 4 KiB would pass"));
    let notice = app.notice().unwrap().to_string();
    assert!(notice.contains("would pass the recovery store's 2 KiB budget"), "{notice}");
    let shown = draw(&mut app);
    assert!(shown.contains("Editing draft · Recovery impaired · Save or Export draft"), "{shown}");
    let effects = app.invoke(Cmd::ExportDraft, target(&app, PATH));
    let [Effect::Host(Action::Copy { text, what, .. })] = &effects[..] else { panic!("{effects:?}") };
    assert_eq!((text.as_str(), what.as_str()), (text_of(&app).as_str(), "the draft of README.md"));
    // Quitting now would lose the newest text: it asks.
    assert_eq!(app.quit(), Vec::new());
    assert!(draw(&mut app).contains("They are lost if you quit now: Recovery impaired"));
    app.key(plain(KeyCode::Char('c')));
    std::fs::remove_dir_all(&dir).unwrap();

    // A write that fails: the records' folder is not a folder.
    let dir = state("failed");
    let mut app = editing(&dir, BUDGET);
    typed(&mut app, "small");
    app.checkpoint(false);
    let records = Store::records(&dir);
    std::fs::remove_dir_all(&records).unwrap();
    std::fs::write(&records, "in the way").unwrap();
    typed(&mut app, " more");
    app.checkpoint(false);
    app.set_now(app.now() + PERIOD);
    app.checkpoint(false);
    assert!(app.notice().unwrap().contains("it could not be written"));
    assert!(draw(&mut app).contains("Recovery impaired"));
    let tried = app.now();
    std::fs::remove_file(&records).unwrap();
    app.set_now(tried + PERIOD / 2);
    app.checkpoint(false);
    assert!(app.recovery().impaired(app.docs()[&key()].recovery.as_ref()).is_some(), "tried again a period later");
    assert_eq!(app.wake_at(), Some(tried + PERIOD));
    app.set_now(tried + PERIOD);
    app.checkpoint(false);
    assert!(!draw(&mut app).contains("Recovery impaired ·"), "the mark goes");
    assert_eq!(&*on_disk(&dir)[0].draft, text_of(&app));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// One instance holds the store; another restores nothing, opens documents
/// read only and says why, and the lock goes with the instance.
#[test]
fn one_instance_holds_the_store_and_another_opens_documents_read_only() {
    let dir = state("lock");
    let mut holder = editing(&dir, BUDGET);
    typed(&mut holder, "mine");
    holder.checkpoint(false);

    let mut other = app();
    other.open_recovery(Store::open(&dir, BUDGET), true);
    assert_eq!(other.recovery().mode(), &Mode::Busy);
    let notice = other.notice().unwrap().to_string();
    assert_eq!(notice, "Read only here: another scry tui on this machine holds the drafts");
    assert!(other.docs().is_empty(), "nothing restored here");
    opened(&mut other, PATH, TEXT);
    other.invoke(Cmd::ShowSource, target(&other, PATH));
    settle(&mut other);
    typed(&mut other, "z");
    assert_eq!(other.docs()[&key()].state, State::Following);
    assert_eq!(other.notice(), Some("Not edited: another scry tui on this machine holds the drafts"));
    let shown = draw(&mut other);
    assert!(shown.contains("Following file · read only: another scry tui on this machine"), "{shown}");
    other.checkpoint(true);
    assert_eq!(on_disk(&dir).len(), 1);

    drop(holder);
    assert!(matches!(Store::open(&dir, BUDGET), Opened::Held { records, .. } if records.len() == 1));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A scratch restored shown at launch is not named in the notice about
/// drafts "checked against the file": it has no file (020 Phase 12). A
/// file's draft restored beside it still is.
#[test]
fn a_restored_scratch_is_not_named_among_drafts_checked_against_their_file() {
    let dir = state("scratch-notice");
    let Opened::Held { mut store, .. } = held(&dir, BUDGET) else { unreachable!() };
    let scratch = record(Place::Unsaved { name: "Scratch-1".into(), project: "p1".into() }, "Agenda");
    store.write("scratch1", &scratch).unwrap();
    drop(store);
    let mut alone = app();
    alone.open_recovery(held(&dir, BUDGET), true);
    assert!(alone.docs().contains_key(&("alpha".into(), document::scratch_path("p1", "Scratch-1"))));
    assert!(!alone.notice().unwrap_or_default().contains("Scratch-1"), "{:?}", alone.notice());
    drop(alone);

    let Opened::Held { mut store, .. } = held(&dir, BUDGET) else { unreachable!() };
    let mut file = record(Place::File { path: PATH.into(), location: None, home: Some("p1".into()) }, "draft");
    file.base = Some((version(TEXT, "rev1"), Arc::new(TEXT.as_bytes().to_vec())));
    store.write("file1", &file).unwrap();
    drop(store);
    let mut both = app();
    both.open_recovery(held(&dir, BUDGET), true);
    let notice = both.notice().unwrap_or_default().to_string();
    assert!(notice.starts_with("Restored a draft from the last run: README.md · checked against the file"), "{notice}");
    assert!(!notice.contains("Scratch-1"), "{notice}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Rename workspace does not count a hidden scratch as an open document
/// to close first (020 Phase 12): the scratch follows the new name, and
/// so does its record. A shown scratch is an open document, as before.
#[test]
fn rename_workspace_takes_hidden_scratches_along_and_their_records_follow() {
    let dir = state("rename-scratch");
    let key: DocKey = ("alpha".into(), document::scratch_path("p1", "Scratch-1"));
    let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
    let mut app = app();
    app.open_recovery(held(&dir, BUDGET), true);
    app.nav_mut().activate("alpha", &Id::new("p1").unwrap());
    app.invoke(Cmd::NewScratch, Target::none());
    let why = app
        .check(Cmd::RenameWorkspace, &Target { item: Item::Workspace("alpha".into()), tab: None, group: None })
        .unwrap_err();
    assert!(why.contains("close alpha's 1 open document first"), "a shown scratch is open: {why}");
    let tab = app.panels().find(&resource).unwrap();
    app.close_tab(tab);
    settle(&mut app);
    app.checkpoint(true);
    assert!(on_disk(&dir)[0].hidden);
    assert_eq!(
        app.check(Cmd::RenameWorkspace, &Target { item: Item::Workspace("alpha".into()), tab: None, group: None }),
        Ok(())
    );
    app.workspace_renamed("alpha", "home");
    let moved: DocKey = ("home".into(), key.1.clone());
    assert!(app.docs().contains_key(&moved) && !app.docs().contains_key(&key), "the scratch follows the name");
    app.checkpoint(false);
    let kept = on_disk(&dir);
    assert_eq!((kept.len(), kept[0].workspace.as_str(), kept[0].hidden), (1, "home", true), "its record too");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A record with no location (a scratch's) is restored as a draft in its
/// project with no read and no Review, kept by every checkpoint, and
/// restored again on the next launch.
#[test]
fn a_record_with_no_location_is_kept_and_restored_without_review() {
    let dir = state("scratch");
    let Opened::Held { mut store, .. } = held(&dir, BUDGET) else { unreachable!() };
    let scratch = record(Place::Unsaved { name: "Meeting notes".into(), project: "p1".into() }, "Agenda");
    store.write("scratch1", &scratch).unwrap();
    drop(store);

    let named: DocKey = ("alpha".into(), "scratch:p1/Meeting notes".into());
    for _launch in 0..2 {
        let mut app = app();
        app.open_recovery(held(&dir, BUDGET), true);
        let doc = &app.docs()[&named];
        assert_eq!((doc.state, doc.text().map(|text| &**text)), (State::Editing, Some("Agenda")));
        assert!(doc.content.is_none() && doc.location.is_none());
        let tab = app.panels().find(&Resource::File { workspace: "alpha".into(), path: named.1.clone() });
        let home = tab.and_then(|tab| app.panels().tab(tab)).and_then(|tab| tab.home.clone());
        assert_eq!(home.map(|home| home.project), Some("p1".into()));
        let effects = settle(&mut app);
        assert!(reads(&effects).is_empty(), "nothing to read: {effects:?}");
        let doc = &app.docs()[&named];
        assert!(!doc.changed && doc.problem.is_none() && doc.server.is_none(), "no Review");
        assert!(draw(&mut app).contains("Editing draft · restored from the last run · no file yet"));
        app.checkpoint(true);
        let effects = ctrl(&mut app, 's');
        assert_eq!(saves(&effects), Vec::new(), "nothing to save it to");
        app.checkpoint(true);
        let kept = on_disk(&dir);
        assert_eq!(kept.len(), 1);
        assert_eq!((&*kept[0].draft, &kept[0].place), (&*scratch.draft, &scratch.place));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A record that cannot be read is named, kept as it is, and the rest are
/// restored; a dead run's partial write is cleared.
#[test]
fn a_damaged_record_is_reported_and_kept() {
    let dir = state("damaged");
    let Opened::Held { mut store, .. } = held(&dir, BUDGET) else { unreachable!() };
    store.write("good", &record(Place::File { path: PATH.into(), location: None, home: None }, "fine")).unwrap();
    drop(store);
    let records = Store::records(&dir);
    scryned::platform::write_private(&records.join("bad.record"), b"scry-recovery 1\n{").unwrap();
    std::fs::write(records.join("good.record.77.tmp"), "partial").unwrap();
    let mut app = app();
    app.open_recovery(held(&dir, BUDGET), true);
    let notice = app.notice().unwrap().to_string();
    assert!(notice.contains("Restored a draft") && notice.contains("bad.record could not be restored"), "{notice}");
    assert!(records.join("bad.record").exists() && !records.join("good.record.77.tmp").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 020 New file and scratches 2 and 3 (plan Phase 08): New scratch's
/// empty draft is recorded at once with no location, and nothing is read;
/// closing its tab asks nothing and commits it hidden at once; restored,
/// it stays hidden, with no tab and its record kept so, until it is opened
/// again.
#[test]
fn an_empty_scratch_is_recorded_at_once_and_a_closed_one_stays_hidden_across_restores() {
    let dir = state("new-scratch");
    let key: DocKey = ("alpha".into(), document::scratch_path("p1", "Scratch-1"));
    let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
    let mut first = app();
    first.open_recovery(held(&dir, BUDGET), true);
    first.nav_mut().activate("alpha", &Id::new("p1").unwrap());
    assert_eq!(first.invoke(Cmd::NewScratch, Target::none()), Vec::new());
    assert!(reads(&settle(&mut first)).is_empty(), "nothing is read for a scratch");
    first.checkpoint(false);
    let kept = on_disk(&dir);
    assert_eq!(kept.len(), 1, "written at once");
    let place = Place::Unsaved { name: "Scratch-1".into(), project: "p1".into() };
    assert_eq!((&kept[0].place, &*kept[0].draft, kept[0].base.is_none(), kept[0].hidden), (&place, "", true, false));

    let tab = first.panels().find(&resource).unwrap();
    let group = first.panels().tab(tab).unwrap().group.clone();
    first.invoke(
        Cmd::CloseView,
        Target {
            item: Item::File { workspace: key.0.clone(), path: key.1.clone() },
            tab: Some(tab),
            group: Some(group),
        },
    );
    assert!(first.overlay().is_none(), "closing a scratch asks nothing");
    settle(&mut first);
    assert!(first.panels().find(&resource).is_none() && first.docs().contains_key(&key), "hidden, not gone");
    first.checkpoint(false);
    assert!(on_disk(&dir)[0].hidden, "hidden at once");
    drop(first);

    for _launch in 0..2 {
        let mut again = app();
        // A tab the client state kept from before it closed goes too.
        again.open_resource(resource.clone(), Role::Scratch, None, None);
        again.open_recovery(held(&dir, BUDGET), true);
        assert!(again.docs().contains_key(&key) && again.panels().find(&resource).is_none(), "restored hidden");
        assert!(!again.notice().unwrap_or_default().contains("Scratch-1"), "a hidden scratch comes back untold");
        settle(&mut again);
        assert!(again.docs().contains_key(&key), "kept with no tab");
        again.checkpoint(true);
        assert!(on_disk(&dir)[0].hidden);
    }
    let mut shown = app();
    shown.open_recovery(held(&dir, BUDGET), true);
    assert!(shown.open_item(&Item::File { workspace: key.0.clone(), path: key.1.clone() }));
    let home = shown.panels().find(&resource).and_then(|tab| shown.panels().tab(tab)).and_then(|tab| tab.home.clone());
    assert_eq!(home.map(|home| home.project), Some("p1".into()));
    shown.checkpoint(false);
    let kept = on_disk(&dir);
    assert_eq!((kept.len(), kept[0].hidden), (1, false), "shown again");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A record from before scratches could be hidden has no `hidden` in its
/// header and loads as shown; a hidden one round-trips.
#[test]
fn records_from_before_hidden_load_as_shown() {
    let scratch = record(Place::Unsaved { name: "Scratch-1".into(), project: "p1".into() }, "Agenda");
    let encoded = String::from_utf8(scratch.encode()).unwrap();
    assert!(encoded.contains(r#""hidden":false,"#), "{encoded}");
    let old = encoded.replace(r#""hidden":false,"#, "");
    assert_eq!(Record::decode(old.as_bytes()).unwrap(), scratch);
    let hidden = Record { hidden: true, ..scratch };
    assert_eq!(Record::decode(&hidden.encode()).unwrap(), hidden);
}

/// Finding (016 Phase 06): a restored draft, once saved, is no longer
/// "restored from the last run" when typed in again.
#[test]
fn a_restored_draft_saved_then_typed_in_again_no_longer_says_it_was_restored() {
    let dir = state("restored-saved");
    let mut first = editing(&dir, BUDGET);
    typed(&mut first, " mine");
    first.checkpoint(true);
    drop(first);

    let mut app = app();
    app.open_recovery(held(&dir, BUDGET), true);
    let effects = settle(&mut app);
    let [(request, ..)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    bytes(&mut app, *request, TEXT, "rev1");
    settle(&mut app);
    assert!(draw(&mut app).contains("Editing draft · restored from the last run"));
    let [save] = &saves(&app.invoke(Cmd::Save, target(&app, PATH)))[..] else { panic!("a save") };
    let saved = SaveOutcome::Saved(Box::new(version(&format!("{TEXT} mine"), "rev2")));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: saved });
    assert_eq!(app.docs()[&key()].state, State::Following);
    assert!(app.change(&key(), |buffer| {
        buffer.insert("!");
        true
    }));
    let shown = draw(&mut app);
    assert!(shown.contains("Editing draft") && !shown.contains("restored from the last run"), "{shown}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Save as… on `target`, from its folder on to the name step, `name`
/// typed in place of the one given; the save sent.
fn save_as(app: &mut App, target: Target, name: &str) -> SaveRequest {
    app.invoke(Cmd::SaveAs, target);
    // A scratch starts at its project's folders: into the first.
    if app
        .overlay()
        .is_some_and(|overlay| matches!(overlay, Overlay::SaveAs(dialog) if dialog.browser.listing().is_none()))
    {
        app.key(plain(KeyCode::Enter));
    }
    app.key(plain(KeyCode::Enter));
    for _ in 0..30 {
        app.key(plain(KeyCode::Backspace));
    }
    typed(app, name);
    let effects = app.key(plain(KeyCode::Enter));
    let [save] = &saves(&effects)[..] else { panic!("a save: {effects:?} {:?}", app.overlay()) };
    save.clone()
}

/// Save as's pending save is written into the draft's record (020 Phase
/// 12; 016 Draft recovery 1): a scratch whose Save as was in flight when
/// `scry tui` ended is restored with it, its outcome looked up where it
/// was sent, and once confirmed the scratch becomes that file.
#[test]
fn a_save_as_in_flight_is_kept_in_the_drafts_record_and_settled_after_a_restart() {
    let dir = state("save-as-crash");
    let mut first = app();
    first.open_recovery(held(&dir, BUDGET), true);
    first.nav_mut().activate("alpha", &Id::new("p1").unwrap());
    first.invoke(Cmd::NewScratch, Target::none());
    let scratch: DocKey = ("alpha".into(), document::scratch_path("p1", "Scratch-1"));
    assert!(first.change(&scratch, |buffer| {
        buffer.insert("Plan.");
        true
    }));
    let target = Target {
        item: Item::File { workspace: scratch.0.clone(), path: scratch.1.clone() },
        tab: first.panels().find(&Resource::File { workspace: scratch.0.clone(), path: scratch.1.clone() }),
        group: None,
    };
    let save = save_as(&mut first, target, "plan.md");
    first.checkpoint(false);
    let kept = on_disk(&dir);
    let pending = kept[0].pending.as_ref().expect("Save as's pending save, in the scratch's record");
    assert_eq!((&pending.operation, pending.bytes.as_slice()), (&save.operation, b"Plan.".as_slice()));
    assert!(matches!(kept[0].place, Place::Unsaved { .. }), "still the scratch's until confirmed");
    drop(first);

    let mut app = app();
    app.open_recovery(held(&dir, BUDGET), true);
    let saving = app.docs()[&scratch].saving.clone().expect("restored with its save");
    assert_eq!(saving.to.as_ref().map(|to| to.path.as_str()), Some("/s/atlas/plan.md"));
    let effects = settle(&mut app);
    let looked = effects.iter().any(
        |effect| matches!(effect, Effect::Link(0, Command::Lookup { operation, .. }) if *operation == save.operation),
    );
    assert!(looked && saves(&effects).is_empty(), "looked up, never sent again: {effects:?}");
    let saved = SaveOutcome::Saved(Box::new(version("Plan.", "rev2")));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: saved });
    let plan: DocKey = ("alpha".into(), "/s/atlas/plan.md".into());
    assert!(!app.docs().contains_key(&scratch) && app.docs().contains_key(&plan), "the scratch became the file");
    assert!(app.scratches().is_empty());
    app.checkpoint(true);
    assert!(on_disk(&dir).is_empty(), "its text is saved: the record is released");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Save as moves a document's record with it (questions 04, 2): an edited
/// file saved as another releases its draft's record, the original left
/// as it is; a scratch typed in while its Save as runs keeps one record,
/// now the new file's, and leaves its Scratch group.
#[test]
fn save_as_releases_an_edited_originals_record_and_a_scratchs_record_becomes_the_files() {
    let dir = state("save-as");
    let mut app = editing(&dir, BUDGET);
    typed(&mut app, " mine");
    app.checkpoint(true);
    assert_eq!(on_disk(&dir).len(), 1);
    let original = target(&app, PATH);
    let save = save_as(&mut app, original, "copy.md");
    assert_eq!(save.expected, None, "created only if absent");
    app.checkpoint(true);
    let pending = on_disk(&dir)[0].pending.clone().expect("the draft's record keeps Save as's pending save");
    assert_eq!(pending.operation, save.operation);
    let saved = SaveOutcome::Saved(Box::new(version(&format!("{TEXT} mine"), "rev1")));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: saved });
    let copy: DocKey = ("alpha".into(), "/s/atlas/copy.md".into());
    assert!(!app.docs().contains_key(&key()) && app.docs()[&copy].state == State::Following);
    app.checkpoint(true);
    assert!(on_disk(&dir).is_empty(), "the original's draft is in the new file; its record is released");

    app.nav_mut().activate("alpha", &Id::new("p1").unwrap());
    app.invoke(Cmd::NewScratch, Target::none());
    let scratch: DocKey = ("alpha".into(), document::scratch_path("p1", "Scratch-1"));
    assert!(app.change(&scratch, |buffer| {
        buffer.insert("Plan.");
        true
    }));
    app.checkpoint(true);
    let scratch_target = Target {
        item: Item::File { workspace: scratch.0.clone(), path: scratch.1.clone() },
        tab: app.panels().find(&Resource::File { workspace: scratch.0.clone(), path: scratch.1.clone() }),
        group: None,
    };
    let save = save_as(&mut app, scratch_target, "plan.md");
    assert_eq!(save.bytes.as_slice(), b"Plan.");
    assert!(app.change(&scratch, |buffer| {
        buffer.insert(" More.");
        true
    }));
    let saved = SaveOutcome::Saved(Box::new(version("Plan.", "rev2")));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: saved });
    let plan: DocKey = ("alpha".into(), "/s/atlas/plan.md".into());
    assert!(!app.docs().contains_key(&scratch) && app.docs()[&plan].state == State::Editing);
    assert!(app.scratches().is_empty(), "no Scratch group left");
    app.checkpoint(true);
    let kept = on_disk(&dir);
    assert_eq!(kept.len(), 1, "one record");
    assert!(matches!(&kept[0].place, Place::File { path, .. } if path == "/s/atlas/plan.md"), "{:?}", kept[0].place);
    assert_eq!(&*kept[0].draft, "Plan. More.");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Phase 10: a daemon settings file's draft is recorded with the settings
/// file as its place and its base's revision; the record round-trips, and
/// at launch it is restored in Editing draft, its tab open, and read again
/// through `daemon.settingsFile` against the base's digest.
#[test]
fn a_settings_draft_is_recorded_and_restored_at_launch() {
    let base = "[env]\nA = \"1\"\n";
    let revision = Id::new("sf1").unwrap();
    let version = document::settings_version(&Id::new("w1").unwrap(), Some(&revision), base.as_bytes());
    let mut settings = record(Place::Settings, "[env]\nA = \"2\"\n");
    settings.base = Some((version.clone(), Arc::new(base.as_bytes().to_vec())));
    assert_eq!(Record::decode(&settings.encode()).unwrap(), settings);
    assert_eq!(settings.key(), ("alpha".to_string(), document::SETTINGS.to_string()));
    assert!(String::from_utf8_lossy(&settings.encode()).contains(r#""place":{"kind":"settings"}"#));

    let dir = state("settings");
    let key: DocKey = ("alpha".into(), document::SETTINGS.into());
    let mut first = app();
    first.open_recovery(held(&dir, BUDGET), true);
    first.invoke(Cmd::WorkspaceSettings, Target { item: Item::Workspace("alpha".into()), tab: None, group: None });
    let effects = settle(&mut first);
    let [request] = &effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::ReadSettings { request, .. }) => Some(*request),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("{effects:?}")
    };
    let read = crate::tui::fetch::Fetched::Bytes(version.clone(), base.as_bytes().to_vec());
    update(&mut first, Update::Read { request: *request, outcome: Ok(read) });
    settle(&mut first);
    first.key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    typed(&mut first, "B = \"2\"\n");
    first.checkpoint(true);
    let kept = on_disk(&dir);
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (&kept[0].place, kept[0].base.as_ref().map(|(version, _)| &version.revision)),
        (&Place::Settings, Some(&revision))
    );
    drop(first);

    let mut app = app();
    app.open_recovery(held(&dir, BUDGET), true);
    assert!(
        app.notice().unwrap().starts_with("Restored a draft from the last run: settings.toml"),
        "{:?}",
        app.notice()
    );
    let doc = &app.docs()[&key];
    assert_eq!((doc.state, doc.restored), (State::Editing, true));
    assert_eq!(doc.text().unwrap().as_ref(), format!("{base}B = \"2\"\n"));
    let resource = Resource::File { workspace: "alpha".into(), path: document::SETTINGS.into() };
    assert!(app.panels().find(&resource).is_some(), "its tab is open");
    let effects = settle(&mut app);
    let known: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::ReadSettings { known, .. }) => Some(*known),
            _ => None,
        })
        .collect();
    assert_eq!(known, [Some(version.sha256)]);
    assert!(draw(&mut app).contains("Editing draft · restored from the last run"));
    std::fs::remove_dir_all(&dir).unwrap();
}
