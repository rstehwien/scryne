//! Browsing, finding and creating files in the App on Ratatui's
//! `TestBackend`: folders listed a page at a time on expansion, every file
//! opening from Files and Find file, and New file here's prompt, folder
//! check, draft and create-mode saves, conflicts and lookups.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use scryne_protocol::methods::{EntryKind, FileEntry, NameHit, NameHits};
use scryne_protocol::types::{Id, Location, Name};

use super::*;
use crate::tui::app::plain;
use crate::tui::commands::{Cmd, Target};
use crate::tui::document::{Presentation, Showing, State};
use crate::tui::docview::tests::{app, bytes, draw, reads, rows, segments, settle, tab_of, temporary, version};
use crate::tui::fetch::Probed;
use crate::tui::model::fixtures::id;
use crate::tui::model::{ChangedFile, Changes, Link, Message, Update};
use crate::tui::navigator::Key;
use crate::tui::panels::Resource;
use crate::tui::save::{SaveOutcome, SaveRequest};

fn update(app: &mut App, update: Update) {
    app.apply(Message { workspace: 0, generation: 0, update });
}

fn press(app: &mut App, code: KeyCode) -> Vec<Effect> {
    app.key(plain(code))
}

fn typed(app: &mut App, text: &str) -> Vec<Effect> {
    text.chars().flat_map(|c| press(app, KeyCode::Char(c))).collect()
}

fn ctrl(app: &mut App, c: char) -> Vec<Effect> {
    app.key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
}

fn folder(root: &str, names: &[&str]) -> Location {
    Location {
        workspace_id: id("w1"),
        root_id: id(root),
        segments: names.iter().map(|name| Name::utf8(*name)).collect(),
    }
}

fn entry(name: &str, kind: EntryKind) -> FileEntry {
    FileEntry {
        name: Name::utf8(name),
        kind,
        hidden: name.starts_with('.'),
        ignored: false,
        repository_id: None,
        symlink_target: None,
        version: None,
    }
}

fn file(name: &str) -> FileEntry {
    entry(name, EntryKind::File)
}

fn dir(name: &str) -> FileEntry {
    entry(name, EntryKind::Directory)
}

/// The folder listings asked for: the folder's names and the cursor.
fn lists(effects: &[Effect]) -> Vec<(Vec<String>, Option<Id>)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::List { folder, cursor })) => {
                Some((segments(folder), cursor.clone()))
            }
            _ => None,
        })
        .collect()
}

fn listed(app: &mut App, at: Location, first: bool, entries: Vec<FileEntry>, next: Option<&str>) {
    let outcome = Ok(Listed { entries, next: next.map(id), total: None });
    update(app, Update::Listed { folder: at, first, outcome });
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

#[test]
fn a_listing_pages_up_to_its_cap_folders_first_and_lists_again_when_stale() {
    let mut listing = Listing::default();
    assert_eq!(listing.wanted(), Some(None), "never listed: the first page");
    listing.loading = true;
    assert_eq!(listing.wanted(), None, "one page at a time");
    let page = |entries: Vec<FileEntry>, next: Option<&str>| Ok(Listed { entries, next: next.map(id), total: Some(7) });
    let mut hidden = file(".env");
    hidden.ignored = true;
    listing.take(true, page(vec![file("b.md"), dir(".git"), dir("docs"), file("a.md"), hidden], Some("c1")));
    let names: Vec<(&str, bool)> = listing.entries.iter().map(|entry| (entry.name.as_str(), entry.folder)).collect();
    assert_eq!(names, [("docs", true), (".env", false), ("a.md", false), ("b.md", false)], ".git is not shown");
    assert!(listing.entries[1].hidden && listing.entries[1].ignored && !listing.entries[2].hidden);
    assert_eq!(listing.wanted(), Some(Some(id("c1"))));
    let mut unnamed = file("x");
    unnamed.name = Name { encoding: scryne_protocol::types::NameEncoding::UnixBytes, value: "_w".into() };
    listing.take(false, page(vec![dir("Zeta"), unnamed], None));
    let names: Vec<&str> = listing.entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["docs", "Zeta", ".env", "a.md", "b.md"], "by name ignoring case");
    assert_eq!((listing.unnamed, listing.wanted()), (1, None), "the last page");
    assert_eq!(listing.more(), Some(0), "every entry the folder holds came");

    // Past the cap, no more pages: Find file reaches the rest, of which
    // the daemon says how many there are.
    let many: Vec<FileEntry> = (0..LIST_MOST).map(|n| file(&format!("f{n}"))).collect();
    let total = u32::try_from(LIST_MOST + 5).unwrap();
    listing.take(true, Ok(Listed { entries: many, next: Some(id("c9")), total: Some(total) }));
    assert!(listing.capped() && listing.wanted().is_none());
    assert_eq!(listing.more(), Some(5));

    // A lost connection, or expanding again, lists from the first page.
    listing.loading = true;
    listing.lost();
    assert_eq!(listing.wanted(), Some(None));
    listing.take(true, Err("The directory: not found".into()));
    assert!(listing.entries.is_empty() && listing.wanted().is_none());
    assert_eq!(listing.error.as_deref(), Some("The directory: not found"));
}

/// An unchanged file opens from the navigator: a project of one folder
/// lists that folder's entries at the top of Files once expanded, a folder
/// expanded lists its own, and Enter on a file opens it.
#[test]
fn files_browses_each_roots_folders_on_expansion_and_any_file_opens() {
    let mut app = app();
    assert!(lists(&settle(&mut app)).is_empty(), "nothing listed while collapsed");
    app.activate_project("alpha", &id("p2"));
    app.focus_group("projects");
    let notes = Key::Root("alpha".into(), id("p2"), id("r2"));
    let shown = draw(&mut app);
    assert!(shown.contains("FILES") && shown.contains("Listing…") && !shown.contains("/s/notes"), "{shown}");
    assert_eq!(lists(&settle(&mut app)), [(Vec::<String>::new(), None)]);
    assert!(lists(&settle(&mut app)).is_empty(), "asked once");
    listed(&mut app, folder("r2", &[]), true, vec![file("ideas.md"), dir("drafts")], Some("c1"));
    assert_eq!(lists(&settle(&mut app)), [(Vec::<String>::new(), Some(id("c1")))], "the next page");
    listed(&mut app, folder("r2", &[]), false, vec![file("zeta.md")], None);
    assert!(lists(&settle(&mut app)).is_empty(), "nothing more to list");
    let shown = draw(&mut app);
    let at = |text: &str| shown.find(text).unwrap_or_else(|| panic!("{text} in {shown}"));
    assert!(at("▸ drafts") < at("· ideas.md") && at("· ideas.md") < at("· zeta.md"), "{shown}");

    // A folder expanded lists its own entries.
    let drafts = Key::Folder("alpha".into(), id("p2"), id("r2"), vec!["drafts".into()]);
    app.select_row(drafts.clone());
    press(&mut app, KeyCode::Enter);
    assert_eq!(lists(&settle(&mut app)), [(vec!["drafts".to_string()], None)]);
    listed(&mut app, folder("r2", &["drafts"]), true, Vec::new(), None);
    assert!(draw(&mut app).contains("Empty folder"));

    // Enter on an unchanged file opens it, Temporary, and reads it.
    let ideas = Key::File("alpha".into(), id("p2"), id("r2"), vec!["ideas.md".into()]);
    app.select_row(ideas.clone());
    press(&mut app, KeyCode::Enter);
    assert!(temporary(&app, "/s/notes/ideas.md"), "{:?}", app.panels().tabs);
    let effects = settle(&mut app);
    let [(request, location, None)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(segments(location), ["ideas.md"]);
    bytes(&mut app, *request, "# Ideas\n\nUnchanged.\n", "rev1");
    settle(&mut app);
    assert!(draw(&mut app).contains("Unchanged."));

    // Its context actions are a file's; a folder's offer New file here.
    let file_target = Target { item: crate::tui::app::nav_item(&ideas), tab: None, group: None };
    assert!(app.check(Cmd::Open, &file_target).is_ok());
    assert!(crate::tui::commands::more(&file_target).contains(&Cmd::CopyRelativePath));
    let root_target = Target { item: crate::tui::app::nav_item(&notes), tab: None, group: None };
    assert!(crate::tui::commands::entries(&root_target).contains(&Cmd::NewFileHere));

    // Collapsing hides a folder's entries; expanding again lists afresh,
    // as Enter on the project lists its folder afresh.
    app.focus_group("projects");
    app.select_row(drafts);
    press(&mut app, KeyCode::Left);
    assert!(!draw(&mut app).contains("Empty folder"));
    press(&mut app, KeyCode::Right);
    assert_eq!(lists(&settle(&mut app)), [(vec!["drafts".to_string()], None)], "drafts afresh");
    app.select_row(Key::Project("alpha".into(), id("p2")));
    press(&mut app, KeyCode::Enter);
    assert_eq!(lists(&settle(&mut app)), [(Vec::<String>::new(), None)], "the project's folder afresh");

    // A lost connection lists again once connected.
    listed(&mut app, folder("r2", &[]), true, vec![file("ideas.md")], None);
    update(&mut app, Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }));
    assert!(lists(&settle(&mut app)).is_empty(), "nothing more to list");
    update(&mut app, Update::Snapshot(rows()));
    update(&mut app, Update::Link(Link::Connected));
    let again = lists(&settle(&mut app));
    assert!(again.contains(&(Vec::new(), None)), "{again:?}");
}

/// Find file matches every file under the project's roots by name, beside
/// its changes, one search in flight at a time.
#[test]
fn find_file_matches_names_from_the_daemon_beside_changes() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    let changed = ChangedFile { path: "README.md".into(), status: "M".into(), staged: false, unstaged: true };
    update(
        &mut app,
        Update::Repository { id: id("g1"), changes: Some(Changes { files: vec![changed], truncated: false }) },
    );
    app.invoke(Cmd::FindFile, Target::none());
    let labels = |app: &App| match app.overlay() {
        Some(Overlay::Picker(picker, _)) => picker.labels().iter().map(|label| (*label).to_string()).collect(),
        _ => Vec::<String>::new(),
    };
    assert_eq!(labels(&app), ["README.md", "/s/atlas"]);
    let names = |effects: &[Effect]| -> Vec<(u64, String)> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Link(0, Command::Files(FileCommand::Names { request, project, query, limit })) => {
                    assert_eq!((project.as_str(), *limit), ("p1", NAME_HITS));
                    Some((*request, query.clone()))
                }
                _ => None,
            })
            .collect()
    };
    typed(&mut app, "ide");
    let [(first, query)] = &names(&settle(&mut app))[..] else { panic!("one search") };
    assert_eq!(query, "ide");
    assert!(draw(&mut app).contains("searching names"));
    typed(&mut app, "a");
    assert!(names(&settle(&mut app)).is_empty(), "one search in flight");
    let hit = |path: &[&str]| NameHit { file: folder("r1", path), score: 100 };
    let hits = NameHits { items: vec![hit(&["notes", "ideas.md"]), hit(&["README.md"])], truncated: false };
    update(&mut app, Update::Names { request: *first, outcome: Ok(hits.clone()) });
    let [(second, query)] = &names(&settle(&mut app))[..] else { panic!("the waiting query") };
    assert_eq!(query, "idea");
    update(&mut app, Update::Names { request: *second, outcome: Ok(hits) });
    let shown = labels(&app);
    assert!(shown.contains(&"notes/ideas.md".to_string()), "{shown:?}");
    assert_eq!(shown.iter().filter(|label| *label == "README.md").count(), 0, "README does not match idea");
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    let shown = labels(&app);
    assert_eq!(shown, ["README.md", "/s/atlas"], "an empty query shows changes and roots");

    // A changed file matched by name stays its change, listed once.
    typed(&mut app, "read");
    let [(third, _)] = &names(&settle(&mut app))[..] else { panic!("a search") };
    let hits = NameHits { items: vec![hit(&["README.md"])], truncated: true };
    update(&mut app, Update::Names { request: *third, outcome: Ok(hits) });
    assert_eq!(labels(&app), ["README.md"]);
    assert!(draw(&mut app).contains("first 200 matches"));

    // Choosing a match opens that file.
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    typed(&mut app, "ideas");
    let [(fourth, _)] = &names(&settle(&mut app))[..] else { panic!("a search") };
    let hits = NameHits { items: vec![hit(&["notes", "ideas.md"])], truncated: false };
    update(&mut app, Update::Names { request: *fourth, outcome: Ok(hits) });
    assert_eq!(labels(&app)[0], "notes/ideas.md");
    press(&mut app, KeyCode::Enter);
    assert!(app.overlay().is_none());
    assert!(tab_of(&app, "/s/atlas/notes/ideas.md").is_some());
    assert!(names(&settle(&mut app)).is_empty(), "a closed finder searches nothing");
}

/// File-type icons: with `nerd`, a file's row in Files, its tab and its
/// Find file row carry its type's icon, an unknown type the generic file
/// icon, and an expanded folder the open-folder icon; with `unicode` each
/// file draws the generic file mark.
#[test]
fn files_tabs_and_find_file_carry_file_type_icons() {
    use crate::tui::glyphs::{Glyph, GlyphSet};
    let nerd = |glyph: Glyph| glyph.text(GlyphSet::Nerd);
    let (rust, markdown) = ("\u{e7a8}", "\u{e73e}");
    let mut app = app();
    app.set_glyphs(GlyphSet::Nerd);
    app.activate_project("alpha", &id("p2"));
    app.focus_group("projects");
    settle(&mut app);
    listed(
        &mut app,
        folder("r2", &[]),
        true,
        vec![file("main.rs"), file("ideas.xyz"), dir("drafts"), dir("Open")],
        None,
    );
    app.select_row(Key::Folder("alpha".into(), id("p2"), id("r2"), vec!["Open".into()]));
    press(&mut app, KeyCode::Right);
    settle(&mut app);
    let shown = draw(&mut app);
    for row in [
        format!("▾ {} Open", nerd(Glyph::FolderOpen)),
        format!("▸ {} drafts", nerd(Glyph::Folder)),
        format!("{rust} main.rs"),
        format!("{} ideas.xyz", nerd(Glyph::File)),
    ] {
        assert!(shown.contains(&row), "{row:?} in {shown}");
    }

    // The tab carries the icon before its name.
    app.select_row(Key::File("alpha".into(), id("p2"), id("r2"), vec!["main.rs".into()]));
    press(&mut app, KeyCode::Enter);
    let tab = tab_of(&app, "/s/notes/main.rs").unwrap();
    assert_eq!(app.tab_icon(app.panels().tab(tab).unwrap()), Some(rust));
    let shown = draw(&mut app);
    assert!(shown.contains(&format!(" {rust} main.rs {} ", nerd(Glyph::Close))), "{shown}");

    // Find file: changed files and name matches by type, roots as folders.
    app.activate_project("alpha", &id("p1"));
    let changed = ChangedFile { path: "src/lib.rs".into(), status: "M".into(), staged: false, unstaged: true };
    update(
        &mut app,
        Update::Repository { id: id("g1"), changes: Some(Changes { files: vec![changed], truncated: false }) },
    );
    app.invoke(Cmd::FindFile, Target::none());
    let shown = draw(&mut app);
    assert!(shown.contains(&format!("› {rust} src/lib.rs")), "{shown}");
    assert!(shown.contains(&format!("  {} /s/atlas", nerd(Glyph::Folder))), "{shown}");
    typed(&mut app, "ide");
    let request = settle(&mut app)
        .iter()
        .find_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Names { request, .. })) => Some(*request),
            _ => None,
        })
        .expect("a name search");
    let hits =
        NameHits { items: vec![NameHit { file: folder("r1", &["notes", "ideas.md"]), score: 100 }], truncated: false };
    update(&mut app, Update::Names { request, outcome: Ok(hits) });
    let shown = draw(&mut app);
    assert!(shown.contains(&format!("{markdown} notes/ideas.md")), "{shown}");
    let labels = match app.overlay() {
        Some(Overlay::Picker(picker, _)) => picker.labels().iter().map(|label| (*label).to_string()).collect(),
        _ => Vec::new(),
    };
    assert_eq!(labels, ["notes/ideas.md"], "the icon is drawn, not matched");

    // Outside `nerd` every file draws the generic file mark: `·`, `-` in `ascii`.
    press(&mut app, KeyCode::Esc);
    for (set, pointer, mark, close) in [(GlyphSet::Unicode, "›", "·", "×"), (GlyphSet::Ascii, ">", "-", "x")] {
        app.set_glyphs(set);
        app.activate_project("alpha", &id("p1"));
        app.invoke(Cmd::FindFile, Target::none());
        let shown = draw(&mut app);
        assert!(shown.contains(&format!("{pointer} {mark} src/lib.rs")) && !shown.contains(rust), "{shown}");
        press(&mut app, KeyCode::Esc);
        app.activate_project("alpha", &id("p2"));
        let shown = draw(&mut app);
        let (tab, row) = (format!(" {mark} main.rs {close} "), format!("{mark} main.rs"));
        assert!(shown.contains(&tab) && shown.contains(&row) && !shown.contains(rust), "{shown}");
    }
}

/// A new file that is not Markdown starts in Source.
#[test]
fn a_new_file_that_is_not_markdown_opens_in_source() {
    let mut app = app();
    let (request, ..) = new_file(&mut app, "main.rs");
    update(&mut app, Update::Probed { request, outcome: Probed::Free });
    let resource = Resource::File { workspace: "alpha".into(), path: "/s/atlas/main.rs".into() };
    assert_eq!(app.presentation_of(&resource), Presentation::Source);
}

/// Opens New file here on atlas's root and enters `name`; returns the
/// folder check asked for.
fn new_file(app: &mut App, name: &str) -> (u64, Location, Location) {
    let root = Target {
        item: Item::Root { workspace: "alpha".into(), project: id("p1"), root: id("r1") },
        tab: None,
        group: None,
    };
    app.invoke(Cmd::NewFileHere, root);
    assert!(matches!(app.overlay(), Some(Overlay::Prompt(_))), "{:?}", app.overlay());
    typed(app, name);
    let effects = press(app, KeyCode::Enter);
    let probes: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Probe { request, folder, file })) => {
                Some((*request, folder.clone(), file.clone()))
            }
            _ => None,
        })
        .collect();
    let [probe] = &probes[..] else { panic!("one check: {effects:?} {:?}", app.overlay()) };
    probe.clone()
}

fn prompt_reason(app: &App) -> String {
    match app.overlay() {
        Some(Overlay::Prompt(prompt)) => prompt.reason.clone().unwrap_or_default(),
        other => panic!("no prompt: {other:?}"),
    }
}

const SPEC: &str = "/s/atlas/spec.md";

fn spec() -> crate::tui::document::DocKey {
    ("alpha".into(), SPEC.into())
}

/// A new file's draft: refused names, a missing folder, then an empty
/// draft in a Kept tab, a Markdown one in Edit, whose first save creates the file and whose
/// later saves replace it.
#[test]
fn new_file_here_checks_the_name_and_folder_then_creates_on_the_first_save() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    listed(&mut app, folder("r1", &[]), true, vec![file("README.md")], None);
    let root = Target {
        item: Item::Root { workspace: "alpha".into(), project: id("p1"), root: id("r1") },
        tab: None,
        group: None,
    };
    app.invoke(Cmd::NewFileHere, root);
    assert!(draw(&mut app).contains("In /s/atlas · alpha › atlas"));
    for name in ["", "../escape.md", "docs//x.md"] {
        for _ in 0..20 {
            press(&mut app, KeyCode::Backspace);
        }
        typed(&mut app, name);
        assert!(press(&mut app, KeyCode::Enter).iter().all(|effect| *effect == Effect::Persist));
        assert!(!prompt_reason(&app).is_empty(), "{name:?} is refused");
    }
    assert!(draw(&mut app).contains("Not created: the name has an empty part"));
    press(&mut app, KeyCode::Esc);

    // A name in folders that do not exist opens a draft whose first save
    // makes them first; nothing is sent before Save.
    let (request, checked, file) = new_file(&mut app, "drafts/new/spec.md");
    assert_eq!(
        (segments(&checked), segments(&file)),
        (vec!["drafts".to_string(), "new".to_string()], vec!["drafts".into(), "new".into(), "spec.md".into()])
    );
    update(&mut app, Update::Probed { request, outcome: Probed::Missing("The directory: not found".into()) });
    let nested: crate::tui::document::DocKey = ("alpha".into(), "/s/atlas/drafts/new/spec.md".into());
    assert!(app.docs()[&nested].new_file && app.overlay().is_none());
    assert!(app.notice().unwrap_or_default().contains("makes drafts/new and creates it"), "{:?}", app.notice());
    assert!(saves(&settle(&mut app)).is_empty(), "nothing written before Save");
    typed(&mut app, "# Nested\n");
    let [save] = &saves(&ctrl(&mut app, 's'))[..] else { panic!("a save") };
    assert_eq!(save.folder.as_ref().map(segments), Some(vec!["drafts".to_string(), "new".to_string()]));
    assert_eq!(save.expected, None, "create mode");
    let created = SaveOutcome::Saved(Box::new(version("# Nested\n", "rev0")));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: created });
    assert!(app.docs()[&nested].folder.is_none() && !app.docs()[&nested].new_file);
    let tab = tab_of(&app, "/s/atlas/drafts/new/spec.md").unwrap();
    app.close_tab(tab);
    settle(&mut app);

    // The folder chosen itself gone is refused, nothing sent.
    let (request, ..) = new_file(&mut app, "gone.md");
    update(&mut app, Update::Probed { request, outcome: Probed::Missing("The directory: not found".into()) });
    assert!(prompt_reason(&app).contains("/s/atlas could not be listed"), "{}", prompt_reason(&app));
    assert!(saves(&settle(&mut app)).is_empty(), "nothing sent");
    press(&mut app, KeyCode::Esc);

    let (request, checked, file) = new_file(&mut app, "spec.md");
    assert!(segments(&checked).is_empty() && segments(&file) == ["spec.md"]);
    update(&mut app, Update::Probed { request, outcome: Probed::Free });
    let doc = &app.docs()[&spec()];
    assert!(doc.new_file && doc.state == State::Editing && doc.editable().is_ok());
    let resource = Resource::File { workspace: "alpha".into(), path: SPEC.into() };
    // A Markdown file, so in Edit (spec 024), ready to type in.
    assert_eq!(Showing::of(app.presentation_of(&resource), SPEC), Showing::Edit);
    assert!(!temporary(&app, SPEC), "a Kept tab");
    assert_eq!(app.focused_resource(), Some(&resource));
    let shown = draw(&mut app);
    assert!(shown.contains("Editing draft · new file"), "{shown}");
    let effects = settle(&mut app);
    assert!(reads(&effects).is_empty(), "nothing to read: {effects:?}");
    draw(&mut app);
    assert!(app.cursor().is_some(), "its cursor shows where to type");
    assert!(!effects.iter().any(|effect| matches!(effect, Effect::Link(_, Command::Files(FileCommand::Watch(_))))));

    // The first save creates it only if absent.
    typed(&mut app, "# Spec\n");
    let [save] = &saves(&ctrl(&mut app, 's'))[..] else { panic!("a save") };
    assert_eq!(save.expected, None, "create mode");
    assert_eq!(save.bytes.as_slice(), b"# Spec\n");
    assert_eq!(segments(&save.file), ["spec.md"]);
    let created = SaveOutcome::Saved(Box::new(version("# Spec\n", "rev1")));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: created });
    let doc = &app.docs()[&spec()];
    assert!(!doc.new_file && doc.state == State::Following);
    assert_eq!(app.notice(), Some("Created spec.md"));
    assert!(app.workspaces()[0].listings[&(id("r1"), Vec::new())].stale, "its folder is listed again");
    let effects = settle(&mut app);
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Link(_, Command::Files(FileCommand::Watch(_))))));

    // Later saves replace it, checked against its revision.
    typed(&mut app, "More.\n");
    let [save] = &saves(&ctrl(&mut app, 's'))[..] else { panic!("a save") };
    assert_eq!(save.expected, Some(id("rev1")));

    // New file here on a name already open reveals it instead.
    app.focus_group("projects");
    let root = Target {
        item: Item::Root { workspace: "alpha".into(), project: id("p1"), root: id("r1") },
        tab: None,
        group: None,
    };
    app.invoke(Cmd::NewFileHere, root);
    typed(&mut app, "spec.md");
    assert!(saves(&press(&mut app, KeyCode::Enter)).is_empty(), "no second draft");
    assert!(app.notice().unwrap_or_default().contains("already open"));
    assert_eq!(app.focused_resource(), Some(&resource));
}

/// The folder checks among `effects`: request, folder and file.
fn probes(effects: &[Effect]) -> Vec<(u64, Location, Location)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Probe { request, folder, file })) => {
                Some((*request, folder.clone(), file.clone()))
            }
            _ => None,
        })
        .collect()
}

/// A create that finds the name taken writes nothing and keeps the draft;
/// once the file in the way is looked at, a dialog names it and offers
/// Another name…, back to Save as's name step, or Replace, saved over the
/// file at the revision it has now (020 Phase 09, replacing Review).
#[test]
fn a_create_conflict_keeps_the_draft_and_offers_another_name_or_replace() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    let (request, ..) = new_file(&mut app, "spec.md");
    update(&mut app, Update::Probed { request, outcome: Probed::Taken(Some(id("rev7"))) });
    assert!(app.notice().unwrap_or_default().contains("offers Replace or another name"), "{:?}", app.notice());
    settle(&mut app);
    typed(&mut app, "Mine.\n");
    let [save] = &saves(&ctrl(&mut app, 's'))[..] else { panic!("a save") };
    assert_eq!(save.expected, None);
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Conflict(None) });
    let doc = &app.docs()[&spec()];
    assert!(doc.new_file && doc.state == State::Editing && doc.saving.is_none());
    assert_eq!(doc.text().unwrap().as_ref(), "Mine.\n");
    assert!(app.notice().unwrap_or_default().contains("already exists, so nothing was written"));

    // The file in the way is looked at, never read into the draft.
    let effects = settle(&mut app);
    assert!(reads(&effects).is_empty(), "{effects:?}");
    let [(check, folder, file)] = &probes(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!((segments(folder), segments(file)), (Vec::<String>::new(), vec!["spec.md".to_string()]));
    update(&mut app, Update::Probed { request: *check, outcome: Probed::Taken(Some(id("rev7"))) });
    let shown = draw(&mut app);
    assert!(shown.contains("Name in use") && shown.contains("spec.md already exists at /s/atlas/spec.md."), "{shown}");
    assert!(shown.contains("Replace") && shown.contains("Another name…"), "{shown}");
    assert!(!shown.contains("Review changes"), "{shown}");

    // Another name… goes back to the name, saying why.
    press(&mut app, KeyCode::Char('n'));
    let shown = draw(&mut app);
    assert!(shown.contains("Save as…") && shown.contains("To: alpha › atlas › /s/atlas"), "{shown}");
    assert!(shown.contains("Name: spec.md▏") && shown.contains("/s/atlas/spec.md is taken"), "{shown}");
    press(&mut app, KeyCode::Esc);
    assert!(app.overlay().is_none() && app.docs()[&spec()].new_file, "Cancel keeps the draft as it was");

    // Saving again conflicts again; Replace saves over the file at its
    // revision, and the draft is that file's.
    let [save] = &saves(&ctrl(&mut app, 's'))[..] else { panic!("a save") };
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: SaveOutcome::Conflict(None) });
    let [(check, ..)] = &probes(&settle(&mut app))[..] else { panic!("checked again") };
    update(&mut app, Update::Probed { request: *check, outcome: Probed::Taken(Some(id("rev7"))) });
    let [save] = &saves(&press(&mut app, KeyCode::Char('r')))[..] else { panic!("Replace saves") };
    assert_eq!((save.expected.clone(), segments(&save.file)), (Some(id("rev7")), vec!["spec.md".to_string()]));
    assert_eq!(save.bytes.as_slice(), b"Mine.\n");
    let replaced = SaveOutcome::Saved(Box::new(version("Mine.\n", "rev8")));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: replaced });
    let doc = &app.docs()[&spec()];
    assert!(!doc.new_file && doc.state == State::Following && doc.saving.is_none());
    assert_eq!(app.notice(), Some("Saved spec.md"));
    assert_eq!(tab_of(&app, SPEC).map(|_| ()), Some(()), "its tab stays");
}

/// A create whose outcome goes unknown is looked up after reconnecting,
/// through the same pending-operation path as any save.
#[test]
fn an_unknown_create_is_looked_up_after_reconnecting() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    let (request, ..) = new_file(&mut app, "spec.md");
    update(&mut app, Update::Probed { request, outcome: Probed::Free });
    typed(&mut app, "Draft.\n");
    let [save] = &saves(&ctrl(&mut app, 's'))[..] else { panic!("a save") };
    update(&mut app, Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }));
    assert!(app.docs()[&spec()].saving.as_ref().is_some_and(|saving| saving.unknown.is_some()));
    assert!(saves(&ctrl(&mut app, 's')).is_empty(), "never sent again by itself");
    update(&mut app, Update::Snapshot(rows()));
    update(&mut app, Update::Link(Link::Connected));
    let lookups: Vec<Id> = settle(&mut app)
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Lookup { operation, .. }) => Some(operation),
            _ => None,
        })
        .collect();
    assert_eq!(lookups, vec![save.operation.clone()]);
    let created = SaveOutcome::Saved(Box::new(version("Draft.\n", "rev1")));
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: created });
    let doc = &app.docs()[&spec()];
    assert!(!doc.new_file && doc.state == State::Following && doc.saving.is_none());
    assert_eq!(app.notice(), Some("Created spec.md"));

    // An unknown outcome the daemon cannot settle says Save never overwrites.
    let (request, ..) = {
        app.focus_group("projects");
        new_file(&mut app, "other.md")
    };
    update(&mut app, Update::Probed { request, outcome: Probed::Free });
    let [save] = &saves(&ctrl(&mut app, 's'))[..] else { panic!("a save") };
    let unknown = SaveOutcome::Unknown { lookup: false, message: "the daemon does not know".into() };
    update(&mut app, Update::Saved { operation: save.operation.clone(), outcome: unknown });
    assert!(app.notice().unwrap_or_default().contains("Save creates it only if absent"), "{:?}", app.notice());
    let key = ("alpha".to_string(), "/s/atlas/other.md".to_string());
    assert!(app.docs()[&key].new_file && app.docs()[&key].saving.is_none());
}

/// A restored tab whose file was deleted cannot be read; New file here on
/// that name gives it a new file's draft instead of revealing nothing.
#[test]
fn new_file_here_replaces_an_open_tab_whose_file_is_gone() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    crate::tui::docview::tests::open(&mut app, SPEC, "p1");
    let tab = tab_of(&app, SPEC);
    let effects = settle(&mut app);
    let [(read, _, None)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    crate::tui::docview::tests::answer(&mut app, *read, Err("The file: not found".into()));
    assert!(app.docs()[&spec()].problem.is_some());
    let tabs = app.panels().tabs.len();
    let (request, ..) = new_file(&mut app, "spec.md");
    update(&mut app, Update::Probed { request, outcome: Probed::Free });
    let doc = &app.docs()[&spec()];
    assert!(doc.new_file && doc.problem.is_none() && doc.editable().is_ok());
    assert_eq!((tab_of(&app, SPEC), app.panels().tabs.len()), (tab, tabs), "the same tab");
}

/// The name searches asked for: request, project and query.
fn name_searches(effects: &[Effect]) -> Vec<(u64, String, String)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Names { request, project, query, .. })) => {
                Some((*request, project.as_str().to_string(), query.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The navigator's row holding `text`, as `draw` shows it: its 37 cells
/// left of the divider, their right blanks trimmed.
fn row_with(shown: &str, text: &str) -> String {
    let line = shown.lines().find(|line| line.contains(text)).unwrap_or_default();
    line.chars().take(33).collect::<String>().trim_end().to_string()
}

/// The navigator's column of the screen `draw` shows.
fn navigator_of(shown: &str) -> String {
    shown.lines().map(|line| line.chars().take(33).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// Changes in atlas for the filter tests: a modified README, a deleted
/// file in docs, and a modified file in a hidden folder.
fn atlas_changes(app: &mut App) {
    let file = |path: &str, status: &str| ChangedFile {
        path: path.into(),
        status: status.into(),
        staged: false,
        unstaged: true,
    };
    let files =
        vec![file(".github/ci.yml", "modified"), file("README.md", "modified"), file("docs/gone.md", "deleted")];
    update(app, Update::Repository { id: id("g1"), changes: Some(Changes { files, truncated: false }) });
}

/// Spec Files tree 5 and 7: Changed shows only changed files and the
/// folders above them, expanded, with no folder listed, a deleted file
/// lettered `D` and opening in Diff; Enter on the filter bar switches
/// between Changed and All, and Show hidden files off leaves hidden
/// entries out.
#[test]
fn changed_shows_changed_files_and_the_folders_above_them_and_a_deleted_file_opens_in_diff() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    app.focus_group("projects");
    atlas_changes(&mut app);
    settle(&mut app);
    listed(&mut app, folder("r1", &[]), true, vec![dir(".github"), dir("docs"), file("README.md")], None);
    let shown = draw(&mut app);
    assert!(
        row_with(&shown, "▸ docs").ends_with('±') && row_with(&shown, "All │ Changed").contains("⌕ filter"),
        "{shown}"
    );
    let bar = Key::Filter("alpha".into(), id("p1"));
    app.select_row(bar.clone());
    press(&mut app, KeyCode::Enter);
    assert!(app.nav().files_filter("alpha", &id("p1")).changed);
    let shown = draw(&mut app);
    let at = |text: &str| shown.find(text).unwrap_or_else(|| panic!("{text} in {shown}"));
    assert!(
        at("▾ .github") < at("· ci.yml") && at("· ci.yml") < at("▾ docs") && at("▾ docs") < at("· gone.md"),
        "{shown}"
    );
    assert!(at("· gone.md") < at("· README.md"), "{shown}");
    assert!(row_with(&shown, "· gone.md").ends_with('D') && row_with(&shown, "· README.md").ends_with('M'), "{shown}");
    assert!(lists(&settle(&mut app)).is_empty(), "a filtered tree lists no folder");
    // Its folders stay expanded; Left goes to the row above.
    let docs = Key::Folder("alpha".into(), id("p1"), id("r1"), vec!["docs".into()]);
    app.select_row(docs.clone());
    press(&mut app, KeyCode::Left);
    assert!(draw(&mut app).contains("▾ docs") && app.nav().selected != Some(docs));
    assert!(!app.nav().folder_expanded("alpha", &id("p1"), &id("r1"), &["docs".into()]), "All's expansion untouched");

    // Show hidden files off: the hidden folder's change goes too.
    let files = Target { item: crate::tui::app::nav_item(&bar), tab: None, group: None };
    assert!(crate::tui::commands::entries(&files).contains(&Cmd::ShowHiddenFiles));
    app.invoke(Cmd::ShowHiddenFiles, files.clone());
    let shown = draw(&mut app);
    assert!(!shown.contains(".github") && shown.contains("· gone.md"), "{shown}");

    // A deleted file opens as its last committed text, in Diff.
    app.select_row(Key::File("alpha".into(), id("p1"), id("r1"), vec!["docs".into(), "gone.md".into()]));
    press(&mut app, KeyCode::Enter);
    let gone = Resource::File { workspace: "alpha".into(), path: "/s/atlas/docs/gone.md".into() };
    assert_eq!(app.presentation_of(&gone), Presentation::Diff);

    // Enter on the bar again: All, every entry listed, hidden ones still left out.
    app.focus_group("projects");
    app.select_row(bar);
    press(&mut app, KeyCode::Enter);
    assert!(!app.nav().files_filter("alpha", &id("p1")).changed);
    let shown = navigator_of(&draw(&mut app));
    assert!(shown.contains("▸ docs") && !shown.contains(".github") && !shown.contains("gone.md"), "{shown}");
    app.invoke(Cmd::ShowHiddenFiles, files);
    assert!(draw(&mut app).contains("▸ .github"));
}

/// Spec Files tree 5: the name filter asks the daemon's name index for the
/// project and keeps the hits whose file name holds the text, the folders
/// above them expanded; it says while it searches, when the hits were cut
/// and when none is kept, asks again when the project's files change, and
/// All clears it.
#[test]
fn the_name_filter_keeps_name_index_hits_whose_name_holds_the_text() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    app.focus_group("projects");
    atlas_changes(&mut app);
    settle(&mut app);
    let bar = Key::Filter("alpha".into(), id("p1"));
    app.select_row(bar.clone());
    typed(&mut app, "rout");
    assert!(draw(&mut app).contains("Searching names…"));
    let [(first, project, query)] = &name_searches(&settle(&mut app))[..] else { panic!("one search") };
    assert_eq!((project.as_str(), query.as_str()), ("p1", "rout"));
    typed(&mut app, "e");
    assert!(name_searches(&settle(&mut app)).is_empty(), "one search in flight");
    let hit = |path: &[&str]| NameHit { file: folder("r1", path), score: 100 };
    // `tools/run_out.py` matches the characters in order, not the text.
    let items = vec![hit(&["src", "routes.rs"]), hit(&["images", "Routes.svg"]), hit(&["tools", "run_out.py"])];
    update(&mut app, Update::Names { request: *first, outcome: Ok(NameHits { items, truncated: true }) });
    let [(second, _, query)] = &name_searches(&settle(&mut app))[..] else { panic!("the waiting text") };
    assert_eq!(query, "route");
    let items = vec![hit(&["src", "routes.rs"]), hit(&["images", "Routes.svg"]), hit(&["README.md"])];
    update(&mut app, Update::Names { request: *second, outcome: Ok(NameHits { items, truncated: true }) });
    let shown = draw(&mut app);
    let at = |text: &str| shown.find(text).unwrap_or_else(|| panic!("{text} in {shown}"));
    assert!(at("▾ images") < at("· Routes.svg") && at("· Routes.svg") < at("▾ src") && at("▾ src") < at("· routes.rs"));
    assert!(
        !shown.contains("run_out") && !shown.contains("README") && shown.contains("type more to narrow"),
        "{shown}"
    );
    assert!(row_with(&shown, "All │ Changed").contains("⌕ route"), "{shown}");
    assert!(name_searches(&settle(&mut app)).is_empty(), "answered");

    // The project's files changed: the same text is asked again.
    atlas_changes(&mut app);
    let [(third, _, query)] = &name_searches(&settle(&mut app))[..] else { panic!("asked again") };
    assert_eq!(query, "route");
    update(&mut app, Update::Names { request: *third, outcome: Ok(NameHits { items: Vec::new(), truncated: false }) });
    let shown = navigator_of(&draw(&mut app));
    assert!(shown.contains("     No file's name contains") && shown.contains("\n     “route”"), "wrapped: {shown}");

    // With Changed the name narrows the changes, and searches nothing.
    app.select_row(bar.clone());
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    typed(&mut app, "ad");
    let shown_filter = app.nav().files_filter("alpha", &id("p1"));
    assert_eq!(shown_filter.text, "rouad");
    app.nav_mut().choose_filter("alpha", &id("p1"), crate::tui::navigator::FilterPart::Changed);
    app.nav_mut().change_filter("alpha", &id("p1"), |filter| filter.text = "read".into());
    assert!(name_searches(&settle(&mut app)).is_empty(), "nothing to search");
    let shown = draw(&mut app);
    assert!(shown.contains("· README.md") && !shown.contains("gone.md"), "{shown}");
    // Esc clears the text; Enter is All, clearing Changed too.
    press(&mut app, KeyCode::Esc);
    assert!(app.nav().files_filter("alpha", &id("p1")).name().is_none());
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.nav().files_filter("alpha", &id("p1")), crate::tui::navigator::FilesFilter::default());
    assert!(app.nav().filters.is_empty(), "the default is not kept");
}

/// The filter bar answers clicks: All, Changed, and the name field, which
/// selects the bar so typing goes there; Show changes sets Changed and Show
/// all files clears it, each kept in the client state.
#[test]
fn the_filter_bars_segments_answer_clicks_and_show_changes_sets_changed() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    let click = |app: &mut App, text: &str| {
        let shown = draw(app);
        let (y, line) = shown.lines().enumerate().find(|(_, line)| line.contains("All │ Changed")).unwrap();
        let x = line.chars().take_while(|_| true).collect::<String>().find(text).map(|at| line[..at].chars().count());
        let event = |kind| MouseEvent {
            kind,
            column: u16::try_from(x.unwrap()).unwrap(),
            row: u16::try_from(y).unwrap(),
            modifiers: KeyModifiers::NONE,
        };
        app.mouse(event(MouseEventKind::Down(MouseButton::Left)));
        app.mouse(event(MouseEventKind::Up(MouseButton::Left)))
    };
    click(&mut app, "Changed");
    assert!(app.nav().files_filter("alpha", &id("p1")).changed);
    assert_eq!(app.nav().selected, Some(Key::Filter("alpha".into(), id("p1"))));
    let saved = app.state();
    assert!(saved.navigator.files_filters.iter().any(|filter| filter.changed && filter.project == "p1"));
    click(&mut app, "All");
    assert!(!app.nav().files_filter("alpha", &id("p1")).changed);
    click(&mut app, "filter");
    typed(&mut app, "ide");
    assert_eq!(app.nav().files_filter("alpha", &id("p1")).text, "ide");
    click(&mut app, "All");
    assert!(app.nav().files_filter("alpha", &id("p1")).name().is_none(), "All clears the name filter");

    let project = Target { item: Item::Project("alpha".into(), id("p1")), tab: None, group: None };
    app.invoke(Cmd::ShowChanges, project.clone());
    assert!(app.nav().files_filter("alpha", &id("p1")).changed);
    assert_eq!(app.nav().selected, Some(Key::Filter("alpha".into(), id("p1"))));
    app.invoke(Cmd::ShowAllFiles, project);
    assert!(!app.nav().files_filter("alpha", &id("p1")).changed);
}

/// 017 Phase 14's finding: Find file asks again for the same query once the
/// project's files changed, and when opened again.
#[test]
fn find_file_asks_again_for_the_same_query_after_files_change_and_when_reopened() {
    let mut app = app();
    app.activate_project("alpha", &id("p1"));
    app.invoke(Cmd::FindFile, Target::none());
    typed(&mut app, "spec");
    let [(first, _, query)] = &name_searches(&settle(&mut app))[..] else { panic!("a search") };
    assert_eq!(query, "spec");
    update(&mut app, Update::Names { request: *first, outcome: Ok(NameHits { items: Vec::new(), truncated: false }) });
    assert!(name_searches(&settle(&mut app)).is_empty(), "answered");
    // This client made a file in the project: the same query again.
    app.files_changed("alpha");
    let [(second, _, query)] = &name_searches(&settle(&mut app))[..] else { panic!("asked again") };
    assert_eq!(query, "spec");
    let hit = NameHit { file: folder("r1", &["spec.md"]), score: 100 };
    update(&mut app, Update::Names { request: *second, outcome: Ok(NameHits { items: vec![hit], truncated: false }) });
    assert!(draw(&mut app).contains("spec.md"));
    // Closed and opened again, the same query is searched again.
    press(&mut app, KeyCode::Esc);
    settle(&mut app);
    app.invoke(Cmd::FindFile, Target::none());
    typed(&mut app, "spec");
    assert_eq!(name_searches(&settle(&mut app)).len(), 1);
}

/// Spec 019 questions 03, 5, and Reveal in Files: a file's Show changes
/// opens it in Diff when Git reports changes and is disabled when not;
/// Reveal in Files lists again the folders above what it reveals, as
/// expanding one does (018's tree refresh; found in 020 Phase 11): a folder
/// a shell made after the root was listed shows, and the file in it is
/// selected once listed.
#[test]
fn reveal_in_files_lists_the_folders_above_again_so_a_folder_made_since_shows() {
    let mut app = app();
    atlas_changes(&mut app);
    settle(&mut app);
    app.invoke(
        Cmd::RevealInFiles,
        Target {
            item: Item::File { workspace: "alpha".into(), path: "/s/atlas/README.md".into() },
            tab: None,
            group: None,
        },
    );
    let effects = settle(&mut app);
    assert_eq!(lists(&effects), [(Vec::<String>::new(), None)], "the root, listed once expanded");
    listed(&mut app, folder("r1", &[]), true, vec![file("README.md")], None);
    settle(&mut app);

    // `gen` is made on the host since; a file in it is revealed.
    let made = Target {
        item: Item::File { workspace: "alpha".into(), path: "/s/atlas/gen/x.txt".into() },
        tab: None,
        group: None,
    };
    app.invoke(Cmd::RevealInFiles, made);
    let effects = settle(&mut app);
    let asked = lists(&effects);
    assert!(asked.contains(&(Vec::new(), None)), "the root is listed again: {effects:?}");
    assert!(asked.contains(&(vec!["gen".to_string()], None)), "and gen, expanded: {effects:?}");
    listed(&mut app, folder("r1", &[]), true, vec![dir("gen"), file("README.md")], None);
    listed(&mut app, folder("r1", &["gen"]), true, vec![file("x.txt")], None);
    settle(&mut app);
    let shown = draw(&mut app);
    let key = Key::File("alpha".into(), id("p1"), id("r1"), vec!["gen".into(), "x.txt".into()]);
    assert_eq!(app.nav().selected.as_ref(), Some(&key), "{shown}");
}

/// Reveal in Files activates its project, clears a narrowing filter,
/// expands the folders above it and selects it once it is listed.
#[test]
fn reveal_in_files_selects_a_file_once_listed_and_show_changes_opens_a_changed_one_in_diff() {
    let mut app = app();
    atlas_changes(&mut app);
    settle(&mut app);
    let doc_target = |path: &str| Target {
        item: Item::File { workspace: "alpha".into(), path: path.into() },
        tab: None,
        group: None,
    };

    // Show changes: README.md is modified, design.md is not.
    let readme = Item::Entry {
        workspace: "alpha".into(),
        project: id("p1"),
        root: id("r1"),
        segments: vec!["README.md".into()],
        folder: false,
    };
    let readme = Target { item: readme, tab: None, group: None };
    assert!(app.check(Cmd::ShowChanges, &readme).is_ok());
    assert_eq!(
        app.check(Cmd::ShowChanges, &doc_target("/s/atlas/docs/design.md")),
        Err("no changes: Git reports none for it".into())
    );
    app.invoke(Cmd::ShowChanges, readme);
    let shown = Resource::File { workspace: "alpha".into(), path: "/s/atlas/README.md".into() };
    assert!(app.panels().find(&shown).is_some());
    assert_eq!(app.presentation_of(&shown), Presentation::Diff);
    assert_eq!(app.focus(), "documents");

    // Reveal in Files, with Changed narrowing atlas's Files.
    app.nav_mut().choose_filter("alpha", &id("p1"), crate::tui::navigator::FilterPart::Changed);
    let design = doc_target("/s/atlas/docs/design.md");
    assert!(app.check(Cmd::RevealInFiles, &design).is_ok());
    app.invoke(Cmd::RevealInFiles, design);
    assert_eq!(app.focus(), "projects");
    assert_eq!(app.nav().active, Some(("alpha".into(), id("p1"))));
    assert!(!app.nav().files_filter("alpha", &id("p1")).narrowed(), "the filter is cleared");
    assert!(app.nav().folder_expanded("alpha", &id("p1"), &id("r1"), &[]));
    assert!(app.nav().folder_expanded("alpha", &id("p1"), &id("r1"), &["docs".into()]));
    let key = Key::File("alpha".into(), id("p1"), id("r1"), vec!["docs".into(), "design.md".into()]);
    settle(&mut app);
    assert_ne!(app.nav().selected.as_ref(), Some(&key), "not listed yet: a row above it meanwhile");
    listed(&mut app, folder("r1", &[]), true, vec![dir("docs"), file("README.md")], None);
    settle(&mut app);
    listed(&mut app, folder("r1", &["docs"]), true, vec![file("design.md"), file("guide.md")], None);
    let shown = draw(&mut app);
    assert_eq!(app.nav().selected.as_ref(), Some(&key), "{shown}");
    assert!(row_with(&shown, "· design.md").contains('›'), "{shown}");

    // A file in no project's Files is refused.
    assert!(app.check(Cmd::RevealInFiles, &doc_target("/elsewhere/x.md")).is_err());
}

/// Folders by root and the names below it.
type Watched = Vec<(String, Vec<String>)>;

/// The folders each `WatchFolders` asks to watch, with the effect's place
/// among `effects`.
fn watches(effects: &[Effect]) -> Vec<(usize, Watched)> {
    effects
        .iter()
        .enumerate()
        .filter_map(|(at, effect)| match effect {
            Effect::Link(0, Command::Files(FileCommand::WatchFolders(folders))) => Some((
                at,
                folders.iter().map(|folder| (folder.root_id.as_str().to_string(), segments(folder))).collect(),
            )),
            _ => None,
        })
        .collect()
}

/// Finding (020 Phase 12): the Files tree watches the folders it shows
/// expanded, each before it is listed; a change made elsewhere lists a
/// folder again with no user action; a collapsed folder is unwatched; a
/// folder no watch holds says so; a new connection watches afresh.
#[test]
fn expanded_folders_are_watched_and_a_change_made_elsewhere_lists_one_again() {
    let mut app = app();
    assert!(watches(&settle(&mut app)).is_empty(), "nothing expanded, nothing watched");
    app.activate_project("alpha", &id("p2"));
    app.focus_group("projects");
    let effects = settle(&mut app);
    let watched = watches(&effects);
    assert_eq!(watched.iter().map(|(_, set)| set.clone()).collect::<Vec<_>>(), [vec![("r2".to_string(), Vec::new())]]);
    let list = effects
        .iter()
        .position(|effect| matches!(effect, Effect::Link(0, Command::Files(FileCommand::List { .. }))))
        .unwrap();
    assert!(watched[0].0 < list, "watched before it is listed: {effects:?}");
    listed(&mut app, folder("r2", &[]), true, vec![file("ideas.md"), dir("drafts")], None);
    assert!(watches(&settle(&mut app)).is_empty(), "the same set is not sent again");

    let drafts = Key::Folder("alpha".into(), id("p2"), id("r2"), vec!["drafts".into()]);
    app.select_row(drafts.clone());
    press(&mut app, KeyCode::Right);
    let effects = settle(&mut app);
    let both = vec![("r2".to_string(), Vec::new()), ("r2".to_string(), vec!["drafts".to_string()])];
    assert_eq!(watches(&effects).into_iter().map(|(_, set)| set).collect::<Vec<_>>(), [both]);
    listed(&mut app, folder("r2", &["drafts"]), true, Vec::new(), None);
    assert!(lists(&settle(&mut app)).is_empty(), "drafts is listed");

    // A shell made a folder in drafts: listed again, its entries kept meanwhile.
    update(&mut app, Update::Relist(vec![folder("r2", &["drafts"]), folder("r9", &["gone"])]));
    assert_eq!(lists(&settle(&mut app)), [(vec!["drafts".to_string()], None)]);
    listed(&mut app, folder("r2", &["drafts"]), true, vec![dir("made-elsewhere")], None);
    assert!(draw(&mut app).contains("▸ made-elsewhere"));

    // Collapsed: no longer watched.
    app.select_row(drafts);
    press(&mut app, KeyCode::Left);
    let effects = settle(&mut app);
    assert_eq!(
        watches(&effects).into_iter().map(|(_, set)| set).collect::<Vec<_>>(),
        [vec![("r2".to_string(), Vec::new())]]
    );

    // A folder no watch holds says so in the tree.
    assert!(!draw(&mut app).contains(crate::tui::navigator::UNWATCHED));
    update(&mut app, Update::Unwatched(vec![folder("r2", &[])]));
    assert!(draw(&mut app).contains("Not watched"), "{}", draw(&mut app));
    update(&mut app, Update::Unwatched(Vec::new()));
    assert!(!draw(&mut app).contains("Not watched"));

    // The watches went with the connection: the next one watches afresh.
    update(&mut app, Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }));
    assert!(watches(&settle(&mut app)).is_empty(), "nothing is watched while disconnected");
    update(&mut app, Update::Snapshot(rows()));
    update(&mut app, Update::Link(Link::Connected));
    assert_eq!(
        watches(&settle(&mut app)).into_iter().map(|(_, set)| set).collect::<Vec<_>>(),
        [vec![("r2".to_string(), Vec::new())]]
    );
}
