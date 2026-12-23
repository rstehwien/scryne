//! File commands in the App on Ratatui's `TestBackend`: each dialog, the
//! location browser, conflicts and Replace, Move to Trash with no Trash,
//! documents following a rename or move, Deleted on host with Save and
//! restore, and progress with cancel. Jobs are not run here: their news is
//! given as the event loop would deliver it.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use scryne_protocol::methods::{EntryKind, FileEntry};
use scryne_protocol::types::{Location, Name};

use super::*;
use crate::tui::app::plain;
use crate::tui::commands::{Item, entries, more};
use crate::tui::docview::tests::{app, draw, opened, reads, segments, settle, tab_of, version};
use crate::tui::fetch::{FileNews, Listed};
use crate::tui::jobs::{Done, Job, News, Outcome, Work};
use crate::tui::model::fixtures::{id, project, root};
use crate::tui::model::{Link, Message, Update, Workspace};
use crate::tui::save::{SaveOutcome, SaveRequest};

const NOTE: &str = "/s/atlas/notes/a.md";

fn press(app: &mut App, code: KeyCode) -> Vec<Effect> {
    app.key(plain(code))
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn clear(app: &mut App) {
    for _ in 0..30 {
        press(app, KeyCode::Backspace);
    }
}

fn jobs(effects: &[Effect]) -> Vec<Job> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::File(job) => Some((**job).clone()),
            _ => None,
        })
        .collect()
}

fn one_job(effects: &[Effect]) -> Job {
    let [job] = &jobs(effects)[..] else { panic!("one job: {effects:?}") };
    job.clone()
}

/// Ctrl+S on a file marked Deleted on host: the save it asks for.
fn restoring(app: &mut App) -> SaveRequest {
    let saves: Vec<SaveRequest> = app
        .key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Save(request)) => Some(request),
            _ => None,
        })
        .collect();
    let [save] = &saves[..] else { panic!("Save restores it: {:?}", app.notice()) };
    save.clone()
}

fn news(app: &mut App, workspace: usize, id: u64, news: News) {
    app.apply(Message { workspace, generation: 0, update: Update::Job { id, news } });
}

fn entry(segments: &[&str], folder: bool) -> Target {
    Target {
        item: Item::Entry {
            workspace: "alpha".into(),
            project: id("p1"),
            root: id("r1"),
            segments: segments.iter().map(|name| (*name).to_string()).collect(),
            folder,
        },
        tab: None,
        group: None,
    }
}

fn names(location: &Location) -> Vec<String> {
    segments(location)
}

fn listed(app: &mut App, workspace: usize, folder: Location, entries: &[(&str, bool)]) {
    let entries = entries
        .iter()
        .map(|(name, folder)| FileEntry {
            name: Name::utf8(*name),
            kind: if *folder { EntryKind::Directory } else { EntryKind::File },
            hidden: false,
            ignored: false,
            repository_id: None,
            symlink_target: None,
            version: None,
        })
        .collect();
    let outcome = Ok(Listed { entries, next: None, total: None });
    app.apply(Message { workspace, generation: 0, update: Update::Listed { folder, first: true, outcome } });
}

fn atlas(names: &[&str]) -> Location {
    Location { workspace_id: id("w1"), root_id: id("r1"), segments: names.iter().map(|n| Name::utf8(*n)).collect() }
}

fn dialog(app: &App) -> &Dialog {
    match app.overlay() {
        Some(Overlay::Entry(dialog)) => dialog,
        other => panic!("no file dialog: {other:?}"),
    }
}

/// A second connected workspace, beta, with one project.
fn with_beta(app: &mut App) {
    let now = Instant::now();
    let mut beta = Workspace::new("beta", id("w2"), false);
    beta.apply(Update::Snapshot(vec![project("p9", "beacon", &["r9"]), root("r9", "/b/beacon", None)]), now);
    beta.apply(Update::Link(Link::Connected), now);
    app.add_workspace(beta);
}

#[test]
fn files_and_folders_offer_the_file_commands_and_a_root_is_not_renamed() {
    let app = app();
    let file = more(&entry(&["notes", "a.md"], false));
    let folder = more(&entry(&["notes"], true));
    for cmd in [Cmd::Rename, Cmd::MoveTo, Cmd::CopyTo, Cmd::Duplicate, Cmd::MoveToTrash] {
        assert!(file.contains(&cmd) && folder.contains(&cmd), "{cmd:?}");
    }
    let (file, folder) = (entries(&entry(&["notes", "a.md"], false)), entries(&entry(&["notes"], true)));
    assert!(folder.contains(&Cmd::NewFolder) && !file.contains(&Cmd::NewFolder));
    let root = Target {
        item: Item::Root { workspace: "alpha".into(), project: id("p1"), root: id("r1") },
        tab: None,
        group: None,
    };
    assert!(entries(&root).contains(&Cmd::NewFolder) && !more(&root).contains(&Cmd::Rename));
    assert!(app.check(Cmd::Rename, &root).unwrap_err().contains("root folder"));
    assert!(app.check(Cmd::MoveToTrash, &entry(&["notes", "a.md"], false)).is_ok());
}

/// New folder takes a name with folders in it; a `..` is refused.
#[test]
fn new_folder_asks_for_a_name_and_makes_missing_folders() {
    let mut app = app();
    let target = entry(&["notes"], true);
    app.invoke(Cmd::NewFolder, target);
    assert!(draw(&mut app).contains("In /s/atlas/notes · alpha › atlas"));
    typed(&mut app, "../x");
    assert!(jobs(&press(&mut app, KeyCode::Enter)).is_empty(), "refused");
    assert!(dialog(&app).reason.as_deref().unwrap_or_default().contains("no `.` or `..`"));
    clear(&mut app);
    typed(&mut app, "drafts/old");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    let Work::Mkdir { workspace: 0, location } = &job.work else { panic!("{job:?}") };
    assert_eq!(names(location), ["notes", "drafts", "old"]);
    assert!(app.overlay().is_none(), "a quick change shows no progress");
    let made = Done { location: Some(location.clone()), ..Done::default() };
    news(&mut app, 0, job.id, News::Ended(Outcome::Done(made)));
    assert_eq!(app.notice(), Some("Made folder /s/atlas/notes/drafts/old"));
    assert!(app.operations().is_empty());
}

/// Finding (016 Phase 06): a name in the way reopens New folder's dialog
/// with the reason, and the status line no longer says it is making it.
#[test]
fn a_new_folder_in_the_way_reopens_its_dialog_and_stops_saying_making_folder() {
    let mut app = app();
    app.invoke(Cmd::NewFolder, entry(&["notes"], true));
    typed(&mut app, "a.md");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    assert!(app.notice().unwrap_or_default().starts_with("Making folder"), "{:?}", app.notice());
    let Work::Mkdir { location, .. } = &job.work else { panic!("{job:?}") };
    let exists = Outcome::Exists { location: location.clone(), kind: EntryKind::File };
    news(&mut app, 0, job.id, News::Ended(exists));
    assert!(dialog(&app).reason.as_deref().unwrap_or_default().contains("a file is in the way"));
    let notice = app.notice().unwrap_or_default();
    assert!(!notice.contains("Making folder") && notice.contains("in the way"), "{notice}");
}

/// Rename: a new name in the same folder; open documents follow it and
/// are watched and read at the new path.
#[test]
fn rename_runs_a_job_and_open_documents_follow_it() {
    let mut app = app();
    let old = opened(&mut app, NOTE, "# A\n");
    app.invoke(Cmd::Rename, entry(&["notes", "a.md"], false));
    assert_eq!(dialog(&app).name, "a.md", "its name to edit");
    assert!(draw(&mut app).contains("Rename /s/atlas/notes/a.md"));
    press(&mut app, KeyCode::Enter);
    assert!(dialog(&app).reason.as_deref().unwrap_or_default().contains("that is its name now"));
    clear(&mut app);
    typed(&mut app, "x/b.md");
    press(&mut app, KeyCode::Enter);
    assert!(dialog(&app).reason.as_deref().unwrap_or_default().contains("Move to…"));
    clear(&mut app);
    typed(&mut app, "b.md");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    let Work::Within { workspace: 0, from, to, moving: true, replace: false } = &job.work else { panic!("{job:?}") };
    assert_eq!((names(from), names(to)), (vec!["notes".into(), "a.md".into()], vec!["notes".into(), "b.md".into()]));

    let done = Done { location: Some(to.clone()), ..Done::default() };
    news(&mut app, 0, job.id, News::Ended(Outcome::Done(done)));
    assert_eq!(app.notice(), Some("Renamed a.md to b.md"));
    assert!(tab_of(&app, NOTE).is_none() && tab_of(&app, "/s/atlas/notes/b.md").is_some(), "the tab follows");
    let key = ("alpha".to_string(), "/s/atlas/notes/b.md".to_string());
    assert_eq!(app.docs()[&key].buffer.as_ref().map(|buffer| buffer.text().to_string()).as_deref(), Some("# A\n"));
    let effects = settle(&mut app);
    assert!(effects.contains(&Effect::Link(0, Command::Files(FileCommand::Unwatch(old)))), "{effects:?}");
    let [(_, read, _)] = &reads(&effects)[..] else { panic!("read at the new path: {effects:?}") };
    assert_eq!(names(read), ["notes", "b.md"]);
}

/// Move to… steps through the location browser; an entry in the way
/// offers Replace, which runs again replacing, or another name.
#[test]
fn move_to_chooses_a_folder_in_the_browser_and_a_conflict_offers_replace_or_another_name() {
    let mut app = app();
    app.invoke(Cmd::MoveTo, entry(&["notes", "a.md"], false));
    let effects = settle(&mut app);
    assert!(
        effects
            .contains(&Effect::Link(0, Command::Files(FileCommand::List { folder: atlas(&["notes"]), cursor: None }))),
        "the browser lists its folder: {effects:?}"
    );
    press(&mut app, KeyCode::Left);
    settle(&mut app);
    listed(&mut app, 0, atlas(&[]), &[("docs", true), ("notes", true), ("README.md", false)]);
    let shown = draw(&mut app);
    assert!(shown.contains("To: alpha › atlas › /s/atlas") && shown.contains("✓ Move here: /s/atlas"), "{shown}");
    assert!(shown.contains("▸ docs") && !shown.contains("README.md"), "folders only: {shown}");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let shown = draw(&mut app);
    assert!(shown.contains("✓ Move here: /s/atlas/docs"), "{shown}");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    let Work::Within { to, moving: true, replace: false, .. } = &job.work else { panic!("{job:?}") };
    assert_eq!(names(to), ["docs", "a.md"]);
    assert!(matches!(app.overlay(), Some(Overlay::Progress { .. })), "a move shows its progress");

    // Something is there: the dialog names it, with Replace or another name.
    let exists = Outcome::Exists { location: atlas(&["docs", "a.md"]), kind: EntryKind::File };
    news(&mut app, 0, job.id, News::Ended(exists.clone()));
    let shown = draw(&mut app);
    assert!(shown.contains("A file is already at /s/atlas/docs/a.md") && shown.contains("[ Replace ]"), "{shown}");
    let job = one_job(&press(&mut app, KeyCode::Char('r')));
    assert!(matches!(&job.work, Work::Within { replace: true, .. }), "{job:?}");
    news(&mut app, 0, job.id, News::Ended(exists));
    press(&mut app, KeyCode::Char('n'));
    assert!(dialog(&app).reason.as_deref().unwrap_or_default().contains("is taken; type another name"));
    clear(&mut app);
    typed(&mut app, "a2.md");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    let Work::Within { to, replace: false, .. } = &job.work else { panic!("{job:?}") };
    assert_eq!(names(to), ["docs", "a2.md"]);
}

/// Another workspace in the browser makes the move a transfer; a folder
/// cannot go inside itself.
#[test]
fn a_folder_chosen_in_another_workspace_is_a_transfer() {
    let mut app = app();
    with_beta(&mut app);
    app.invoke(Cmd::MoveTo, entry(&["notes"], true));
    settle(&mut app);
    listed(&mut app, 0, atlas(&[]), &[("notes", true)]);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let job = jobs(&press(&mut app, KeyCode::Enter));
    assert!(job.is_empty() && dialog(&app).reason.as_deref().unwrap_or_default().contains("inside itself"));

    for _ in 0..4 {
        press(&mut app, KeyCode::Left);
    }
    assert_eq!(
        dialog(&app).browser.as_ref().map(|browser| &browser.level),
        Some(&super::super::location::Level::Workspaces)
    );
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    let shown = draw(&mut app);
    assert!(shown.contains("To: beta › beacon › /b/beacon"), "{shown}");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    let Work::Transfer { from: 0, to: 1, source, destination, moving: true, replace: false } = &job.work else {
        panic!("{job:?}")
    };
    assert_eq!((names(source), names(destination)), (vec!["notes".to_string()], vec!["notes".to_string()]));
    assert_eq!(destination.workspace_id, id("w2"));
}

/// A document moved to another workspace takes the project of its new
/// place, so Focus mode shows its tab with that project (016 Phase 06).
#[test]
fn a_document_moved_to_another_workspace_takes_the_project_there() {
    let mut app = app();
    with_beta(&mut app);
    opened(&mut app, NOTE, "# A\n");
    app.invoke(Cmd::MoveTo, entry(&["notes", "a.md"], false));
    settle(&mut app);
    for _ in 0..4 {
        press(&mut app, KeyCode::Left);
    }
    press(&mut app, KeyCode::Down);
    for _ in 0..3 {
        press(&mut app, KeyCode::Enter);
    }
    let shown = draw(&mut app);
    assert!(shown.contains("To: beta › beacon › /b/beacon"), "{shown}");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    let Work::Transfer { destination, .. } = &job.work else { panic!("{job:?}") };
    let done = Done { location: Some(destination.clone()), ..Done::default() };
    news(&mut app, 0, job.id, News::Ended(Outcome::Done(done)));

    let moved = Resource::File { workspace: "beta".into(), path: "/b/beacon/a.md".into() };
    let tab = app.panels().find(&moved).and_then(|tab| app.panels().tab(tab)).cloned().expect("the tab follows");
    assert_eq!(tab.home, Some(ProjectRef { workspace: "beta".into(), project: "p9".into() }));
    app.activate_project("beta", &id("p9"));
    assert!(app.filter().focus_mode && app.filter().shows(&tab), "shown with beacon active");
}

/// Move to Trash names what goes and asks; a host with no Trash offers
/// Delete permanently, which asks again. The open document is marked
/// Deleted on host, keeps its text, and Save restores it.
#[test]
fn trash_confirms_and_no_trash_asks_twice_before_deleting_permanently() {
    let mut app = app();
    opened(&mut app, NOTE, "# A\n");
    app.invoke(Cmd::MoveToTrash, entry(&["notes", "a.md"], false));
    let shown = draw(&mut app);
    assert!(shown.contains("Move file a.md to Trash?") && shown.contains("[ Move to Trash ]"), "{shown}");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    assert!(matches!(&job.work, Work::Delete { permanent: false, .. }), "{job:?}");
    news(&mut app, 0, job.id, News::Ended(Outcome::NoTrash("no Trash on this volume".into())));
    let shown = draw(&mut app);
    assert!(shown.contains("alpha has no Trash: no Trash on this volume") && shown.contains("[ Delete permanently… ]"));
    assert!(jobs(&press(&mut app, KeyCode::Char('d'))).is_empty(), "asked again first");
    let shown = draw(&mut app);
    assert!(shown.contains("Delete file a.md permanently?") && shown.contains("It cannot be restored"), "{shown}");
    let job = one_job(&press(&mut app, KeyCode::Char('d')));
    assert!(matches!(&job.work, Work::Delete { permanent: true, .. }), "{job:?}");
    news(&mut app, 0, job.id, News::Ended(Outcome::Done(Done::default())));
    assert_eq!(app.notice(), Some("Deleted file a.md permanently"));

    let key = ("alpha".to_string(), NOTE.to_string());
    assert!(app.docs()[&key].deleted);
    let shown = draw(&mut app);
    assert!(shown.contains("Deleted on host · Save (Ctrl+S) restores it"), "{shown}");
    let effects = settle(&mut app);
    assert!(reads(&effects).is_empty(), "nothing to read: {effects:?}");
    let save = restoring(&mut app);
    assert_eq!((save.expected.clone(), save.bytes.as_slice()), (None, &b"# A\n"[..]), "created only if absent");
    assert_eq!(save.folder.as_ref().map(names), Some(vec!["notes".to_string()]), "its folder made again");
    let restored = SaveOutcome::Saved(Box::new(version("# A\n", "rev2")));
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::Saved { operation: save.operation.clone(), outcome: restored },
    });
    assert!(!app.docs()[&key].deleted);
    assert_eq!(app.notice(), Some("Restored a.md"));
}

/// A file marked Deleted on host that is back when Save would restore it:
/// nothing is written, the host's text is read for Review, and the text
/// here, though never edited, is kept as a draft.
#[test]
fn restoring_a_file_that_is_back_reads_it_for_review() {
    let mut app = app();
    let location = opened(&mut app, NOTE, "# A\n");
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::File { file: location, news: FileNews::Deleted },
    });
    settle(&mut app);
    let save = restoring(&mut app);
    assert_eq!(save.expected, None, "created only if absent");
    let update = Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Conflict(None) };
    app.apply(Message { workspace: 0, generation: 0, update });
    assert!(app.notice().unwrap_or_default().contains("is back on its host already"), "{:?}", app.notice());
    let effects = settle(&mut app);
    let [(request, ..)] = &reads(&effects)[..] else { panic!("the server's text is read: {effects:?}") };
    crate::tui::docview::tests::bytes(&mut app, *request, "# B\n", "rev2");
    settle(&mut app);
    let doc = &app.docs()[&("alpha".to_string(), NOTE.to_string())];
    assert!(
        !doc.deleted && doc.changed && doc.state == crate::tui::document::State::Editing,
        "on its host, and a draft over it"
    );
    assert_eq!(doc.server.as_ref().map(|server| &*server.text), Some("# B\n"));
    assert_eq!(doc.buffer.as_ref().map(|buffer| &**buffer.text()), Some("# A\n"), "the text is kept");
}

/// A watch saying the file was renamed elsewhere moves its tab; deleted,
/// it is marked Deleted on host.
#[test]
fn watch_news_of_a_rename_or_delete_follows_or_marks_the_document() {
    let mut app = app();
    let location = opened(&mut app, NOTE, "# A\n");
    let to = atlas(&["notes", "c.md"]);
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::File { file: location, news: FileNews::Renamed(to.clone()) },
    });
    assert!(tab_of(&app, "/s/atlas/notes/c.md").is_some() && tab_of(&app, NOTE).is_none());
    let effects = settle(&mut app);
    let [(request, ..)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    crate::tui::docview::tests::bytes(&mut app, *request, "# A\n", "rev1");
    settle(&mut app);
    app.apply(Message { workspace: 0, generation: 0, update: Update::File { file: to, news: FileNews::Deleted } });
    assert!(app.docs()[&("alpha".to_string(), "/s/atlas/notes/c.md".to_string())].deleted);
    assert!(app.notice().unwrap_or_default().contains("was deleted on its host"));
}

/// A copy shows its progress, and Cancel stops it.
#[test]
fn a_copy_shows_progress_and_cancel_stops_it() {
    let mut app = app();
    app.invoke(Cmd::CopyTo, entry(&["notes"], true));
    settle(&mut app);
    clear(&mut app);
    typed(&mut app, "notes2");
    let job = one_job(&press(&mut app, KeyCode::Enter));
    let Work::Within { to, moving: false, .. } = &job.work else { panic!("{job:?}") };
    assert_eq!(names(to), ["notes2"]);
    news(&mut app, 0, job.id, News::Progress("3 of 10 · b.md".into()));
    let shown = draw(&mut app);
    assert!(shown.contains("Copying notes to /s/atlas/notes2") && shown.contains("3 of 10 · b.md"), "{shown}");
    assert!(!job.cancel.cancelled());
    press(&mut app, KeyCode::Char('c'));
    assert!(job.cancel.cancelled(), "the job's own flag");
    assert!(draw(&mut app).contains("cancelling…"));
    press(&mut app, KeyCode::Esc);
    assert!(app.overlay().is_none(), "hidden, still running");
    app.invoke(Cmd::FileOperations, Target { item: Item::None, tab: None, group: None });
    assert!(matches!(app.overlay(), Some(Overlay::Progress { .. })));
    news(&mut app, 0, job.id, News::Ended(Outcome::Stopped("cancelled; nothing it started is left".into())));
    assert!(app.overlay().is_none() && app.operations().is_empty());
    assert_eq!(app.notice(), Some("Copying notes to /s/atlas/notes2: cancelled; nothing it started is left"));
    app.invoke(Cmd::FileOperations, Target { item: Item::None, tab: None, group: None });
    assert_eq!(app.notice(), Some("No file operations are running"));
}

/// Duplicate suggests a name beside the original.
#[test]
fn duplicate_suggests_a_copy_name_beside_it() {
    assert_eq!(duplicate_name("a.md", false), "a copy.md");
    assert_eq!(duplicate_name(".env", false), ".env copy");
    assert_eq!(duplicate_name("v1.2", true), "v1.2 copy");
    let mut app = app();
    app.invoke(Cmd::Duplicate, entry(&["notes", "a.md"], false));
    let job = one_job(&press(&mut app, KeyCode::Enter));
    let Work::Within { to, moving: false, .. } = &job.work else { panic!("{job:?}") };
    assert_eq!(names(to), ["notes", "a copy.md"]);
}
