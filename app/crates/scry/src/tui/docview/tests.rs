//! Documents in the App on Ratatui's `TestBackend` with the halfblock
//! path: Temporary and Kept tabs, reads and watches, Following file on a
//! controllable clock, Source, Preview and Diff, pictures and fallbacks
//! with reasons. Render jobs run inline here, as the runner would run them.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_protocol::types::{FileVersion, Location};

use super::*;
use crate::tui::app::text;
use crate::tui::commands::{Cmd, Item, Target};
use crate::tui::document::DiffTarget;
use crate::tui::glyphs::GlyphSet;
use crate::tui::model::fixtures::*;
use crate::tui::model::{Link, Message, Update, Workspace};
use crate::tui::render::{self, Done, Limits};

pub(crate) const CHECKER: &[u8] = include_bytes!("../../../../../integration-tests/fixtures/repo/images/checker.png");

pub(crate) fn rows() -> Vec<scryne_protocol::types::Row> {
    vec![
        project("p1", "atlas", &["r1"]),
        project("p2", "notes", &["r2"]),
        root("r1", "/s/atlas", Some("g1")),
        root("r2", "/s/notes", None),
        repository("g1", "r1", [1, 0, 0, 0], 0),
    ]
}

pub(crate) fn app() -> App {
    let now = Instant::now();
    let mut alpha = Workspace::new("alpha", id("w1"), true);
    alpha.apply(Update::Snapshot(rows()), now);
    alpha.apply(Update::Link(Link::Connected), now);
    let mut app = App::new(vec![alpha], GlyphSet::Unicode, BTreeMap::new(), false, false);
    app.set_now(now);
    draw(&mut app);
    app
}

pub(crate) fn draw(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer()).join("\n")
}

pub(crate) fn file(path: &str) -> Resource {
    Resource::File { workspace: "alpha".into(), path: path.into() }
}

pub(crate) fn open(app: &mut App, path: &str, project: &str) {
    app.open_document(file(path), Some(ProjectRef { workspace: "alpha".into(), project: project.into() }));
}

pub(crate) fn tab_of(app: &App, path: &str) -> Option<u64> {
    app.panels().find(&file(path))
}

pub(crate) fn temporary(app: &App, path: &str) -> bool {
    tab_of(app, path).and_then(|tab| app.panels().tab(tab)).is_some_and(|tab| tab.temporary)
}

pub(crate) fn target(app: &App, path: &str) -> Target {
    Target { item: Item::File { workspace: "alpha".into(), path: path.into() }, tab: tab_of(app, path), group: None }
}

pub(crate) fn version(text: &str, revision: &str) -> FileVersion {
    serde_json::from_value(serde_json::json!({
        "file": {"workspaceId": "w1", "rootId": "r1", "segments": [{"encoding": "utf8", "value": "x"}]},
        "revision": revision, "length": text.len().to_string(),
        "sha256": scryne_protocol::types::Digest::of(text.as_bytes()).hex(),
        "modifiedAt": null, "mediaType": "text/plain", "kind": "text", "encodingHint": "utf8",
        "lineEndings": "lf", "nativeId": null, "consistency": "checked"
    }))
    .unwrap()
}

/// Draws and reconciles, then runs every render job inline until none is
/// asked for; returns the other effects.
pub(crate) fn settle(app: &mut App) -> Vec<Effect> {
    let mut others = Vec::new();
    for _ in 0..10 {
        draw(app);
        let mut ran = false;
        for effect in app.reconcile() {
            match effect {
                Effect::Render(job) => {
                    ran = true;
                    let job = *job;
                    let outcome = render::run(job.work, &job.cancel, &Limits::default());
                    app.rendered(Done { doc: job.doc, what: job.what, stamp: job.stamp, outcome });
                }
                Effect::Host(action) => panic!("a test never performs {action:?}"),
                Effect::Persist => {}
                other => others.push(other),
            }
        }
        if !ran {
            return others;
        }
    }
    panic!("render jobs never settled")
}

pub(crate) fn reads(effects: &[Effect]) -> Vec<(u64, Location, Option<scryne_protocol::types::Digest>)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Read { request, file, known, .. })) => {
                Some((*request, file.clone(), *known))
            }
            _ => None,
        })
        .collect()
}

pub(crate) fn segments(location: &Location) -> Vec<String> {
    location.segments.iter().map(|segment| segment.value.clone()).collect()
}

pub(crate) fn answer(app: &mut App, request: u64, outcome: Result<Fetched, String>) {
    app.apply(Message { workspace: 0, generation: 0, update: Update::Read { request, outcome } });
}

pub(crate) fn bytes(app: &mut App, request: u64, text: &str, revision: &str) {
    answer(app, request, Ok(Fetched::Bytes(version(text, revision), text.as_bytes().to_vec())));
}

/// Opens `path` and answers its first read with `text`.
pub(crate) fn opened(app: &mut App, path: &str, text: &str) -> Location {
    open(app, path, "p1");
    let effects = settle(app);
    let [(request, location, None)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    assert!(effects.contains(&Effect::Link(0, Command::Files(FileCommand::Watch(location.clone())))), "{effects:?}");
    bytes(app, *request, text, "rev1");
    settle(app);
    location.clone()
}

#[test]
fn browsing_replaces_a_projects_temporary_tab_and_keeping_or_moving_stops_that() {
    let mut app = app();
    open(&mut app, "/s/atlas/README.md", "p1");
    let tab = tab_of(&app, "/s/atlas/README.md").unwrap();
    assert!(temporary(&app, "/s/atlas/README.md"));
    let buf = buffer(&mut app);
    let rect = app.hits().iter().find(|(_, hit)| matches!(hit, Hit::Tab { tab: of, .. } if *of == tab)).unwrap().0;
    let row = &text(&buf)[usize::from(rect.y)];
    let name = row[..row.find("README.md").unwrap()].chars().count();
    let cell = &buf[(u16::try_from(name).unwrap(), rect.y)];
    assert!(cell.modifier.contains(ratatui::style::Modifier::ITALIC), "a Temporary tab is italic");
    // The next file replaces it, in the same tab.
    open(&mut app, "/s/atlas/docs/guide.md", "p1");
    assert_eq!(tab_of(&app, "/s/atlas/README.md"), None);
    assert_eq!(tab_of(&app, "/s/atlas/docs/guide.md"), Some(tab));
    // Another project's file never replaces it.
    open(&mut app, "/s/notes/todo.md", "p2");
    assert_ne!(tab_of(&app, "/s/notes/todo.md"), Some(tab));
    assert_eq!(tab_of(&app, "/s/atlas/docs/guide.md"), Some(tab));
    // Keep open: the next file gets a tab of its own.
    let effects = app.invoke(Cmd::KeepOpen, target(&app, "/s/atlas/docs/guide.md"));
    assert!(effects.iter().all(|effect| *effect == Effect::Persist), "{effects:?}");
    assert!(!temporary(&app, "/s/atlas/docs/guide.md"));
    assert!(app.invoke(Cmd::KeepOpen, target(&app, "/s/atlas/docs/guide.md")).is_empty() || app.notice().is_some());
    open(&mut app, "/s/atlas/README.md", "p1");
    assert_ne!(tab_of(&app, "/s/atlas/README.md"), Some(tab));
    assert!(temporary(&app, "/s/atlas/README.md"));
    // Moving a Temporary tab keeps it.
    app.move_tab(tab_of(&app, "/s/atlas/README.md").unwrap(), "terminals");
    assert!(!temporary(&app, "/s/atlas/README.md"));
    // Opening a Temporary tab's file from a second project keeps it.
    open(&mut app, "/s/atlas/a.md", "p1");
    assert!(temporary(&app, "/s/atlas/a.md"));
    open(&mut app, "/s/atlas/a.md", "p2");
    assert!(!temporary(&app, "/s/atlas/a.md"));
    // With Temporary tabs off, files open Kept.
    app.set_documents(DocSettings { temporary_tabs: false, ..app.documents().settings().clone() });
    open(&mut app, "/s/atlas/b.md", "p1");
    assert!(!temporary(&app, "/s/atlas/b.md"));
}

#[test]
fn following_file_refreshes_by_the_timings_without_taking_focus() {
    let mut app = app();
    let location = opened(&mut app, "/s/atlas/README.md", "# Title\n\nFirst version.\n");
    assert_eq!(segments(&location), ["README.md"]);
    let shown = draw(&mut app);
    assert!(shown.contains("Title") && shown.contains("First version."), "{shown}");
    assert!(shown.contains("Following file") && shown.contains(" Preview "), "{shown}");

    app.focus_group("projects");
    let start = app.now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let changed = |app: &mut App| {
        let update = Update::File { file: location.clone(), news: FileNews::Changed };
        app.apply(Message { workspace: 0, generation: 0, update });
    };
    changed(&mut app);
    assert_eq!(app.wake_at(), Some(at(2000)), "the 2 s quiet period");
    app.set_now(at(1500));
    assert_eq!(reads(&settle(&mut app)).len(), 0);
    assert!(draw(&mut app).contains("Newer version available"));
    // Another change moves the quiet period.
    changed(&mut app);
    assert_eq!(app.wake_at(), Some(at(3500)));
    app.set_now(at(3500));
    let [(request, _, Some(_))] = reads(&settle(&mut app))[..] else { panic!("a read with the known digest") };
    bytes(&mut app, request, "# Title\n\nSecond version.\n", "rev2");
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("Second version.") && !shown.contains("First version."), "{shown}");
    assert_eq!(app.focus(), "projects", "a refresh never takes focus");

    // A change right after a refresh waits out the 15 s minimum interval.
    app.set_now(at(4000));
    changed(&mut app);
    assert_eq!(app.wake_at(), Some(at(18_500)));
    app.set_now(at(18_000));
    assert_eq!(reads(&settle(&mut app)).len(), 0);
    app.set_now(at(18_500));
    let [(request, _, Some(_))] = reads(&settle(&mut app))[..] else { panic!("one read") };
    let unchanged = "# Title\n\nSecond version.\n";
    answer(&mut app, request, Ok(Fetched::Same(version(unchanged, "rev3"))));
    assert!(!draw(&mut app).contains("Newer version available"));

    // Changes every second never go quiet: 30 s from the first decides.
    let first = at(40_000);
    for second in 0..31 {
        app.set_now(first + Duration::from_secs(second));
        changed(&mut app);
        let due = reads(&settle(&mut app));
        assert_eq!(due.is_empty(), second < 30, "second {second}");
        if let [(request, ..)] = due[..] {
            answer(&mut app, request, Ok(Fetched::Same(version(unchanged, "rev3"))));
        }
    }
    assert_eq!(app.focus(), "projects");
}

#[test]
fn preview_pictures_images_and_diagrams_and_shows_fallbacks_with_reasons() {
    let markdown = "# Pictures\n\n![checker](images/checker.png)\n\n![badge](https://example.com/badge.png)\n\n\
        ![missing](images/missing.png)\n\n![up](../../outside.png)\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\nThe end.\n";
    let mut app = app();
    open(&mut app, "/s/atlas/README.md", "p1");
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
    bytes(&mut app, request, markdown, "rev1");
    let effects = settle(&mut app);
    let assets = reads(&effects);
    let paths: Vec<Vec<String>> = assets.iter().map(|(_, location, _)| segments(location)).collect();
    assert_eq!(paths, [vec!["images", "checker.png"], vec!["images", "missing.png"]], "nothing external is fetched");
    answer(&mut app, assets[0].0, Ok(Fetched::Bytes(version("png", "i1"), CHECKER.to_vec())));
    answer(&mut app, assets[1].0, Err("no such file".into()));
    assert_eq!(reads(&settle(&mut app)).len(), 0, "each image is read once");
    let shown = draw(&mut app);
    assert!(shown.contains('▀') || shown.contains('▄'), "the checker and the diagram as half blocks:\n{shown}");
    assert!(shown.contains("external image; Preview never fetches"), "{shown}");
    assert!(shown.contains("/s/atlas/images/missing.png could not be read: no such file"), "{shown}");
    assert!(shown.contains("/outside.png is not under a registered root of alpha"), "{shown}");
    assert!(!shown.contains("A --> B"), "the diagram is a picture:\n{shown}");

    // Graphics off: every visual shows its text, with the reason.
    app.invoke(Cmd::ToggleGraphics, target(&app, "/s/atlas/README.md"));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("inline graphics are off") && shown.contains("A --> B"), "{shown}");
    assert!(!shown.contains('▀') && !shown.contains('▄'), "{shown}");

    // A diagram Mermaid cannot draw shows its source and why.
    app.invoke(Cmd::ToggleGraphics, target(&app, "/s/atlas/README.md"));
    let broken = "# Broken\n\n```mermaid\nflowchart LR\n  A -->\n```\n";
    app.documents_mut().get_mut(&("alpha".into(), "/s/atlas/README.md".into())).unwrap().recheck = true;
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("a read") };
    bytes(&mut app, request, broken, "rev2");
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("A -->") && shown.contains("↳"), "{shown}");
}

#[test]
fn an_image_file_previews_as_a_picture_and_has_no_source() {
    let mut app = app();
    open(&mut app, "/s/atlas/images/checker.png", "p1");
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
    answer(&mut app, request, Ok(Fetched::Bytes(version("png", "i1"), CHECKER.to_vec())));
    settle(&mut app);
    assert!(draw(&mut app).contains('▀'));
    let tab = tab_of(&app, "/s/atlas/images/checker.png").unwrap();
    assert_eq!(app.switch_unavailable(tab, Presentation::Source).as_deref(), Some("binary file"));
    app.invoke(Cmd::ShowSource, target(&app, "/s/atlas/images/checker.png"));
    settle(&mut app);
    assert_eq!(app.presentation_of(&file("/s/atlas/images/checker.png")), Presentation::Preview);
    assert!(draw(&mut app).contains('▀'), "still the picture");
}

/// Bytes with a NUL early on: binary.
fn binary_bytes(app: &mut App, request: u64) {
    let blob = b"\x7fELF\x02\x01\x01\x00\x00\x00 some program".to_vec();
    answer(app, request, Ok(Fetched::Bytes(version("blob", "b1"), blob)));
}

/// The rect of a part of the fallback line, as last drawn.
fn fallback_part(app: &App, part: crate::tui::fallback::Part) -> Option<ratatui::layout::Rect> {
    app.hits()
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::Fallback { part: of, .. } if *of == part))
        .map(|(rect, _)| *rect)
}

#[test]
fn a_binary_file_has_no_source_and_an_unknown_type_shows_the_fallback() {
    use crate::tui::fallback::Part;
    use crossterm::event::{MouseButton, MouseEventKind};
    let path = "/s/atlas/bin/tool";
    let mut app = coloured();
    open(&mut app, path, "p1");
    // Before the bytes arrive, an unknown type opens as Source.
    assert_eq!(app.presentation_of(&file(path)), Presentation::Source);
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
    binary_bytes(&mut app, request);
    settle(&mut app);
    // The file shows in Preview; Source is unavailable with its reason.
    assert_eq!(app.presentation_of(&file(path)), Presentation::Preview);
    let tab = tab_of(&app, path).unwrap();
    assert_eq!(app.switch_unavailable(tab, Presentation::Source).as_deref(), Some("binary file"));
    assert_eq!(app.switch_unavailable(tab, Presentation::Preview), None);
    let buf = buffer(&mut app);
    let source = segment(&app, Presentation::Source);
    assert_eq!(Some(buf[(source.x + 3, source.y)].fg), app.styles().of(style::Role::TextDisabled).fg, "Source is dim");
    mouse(&mut app, MouseEventKind::Moved, (source.x + 2, source.y));
    assert!(draw(&mut app).contains("Source: binary file"), "the reason on hover");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (source.x + 2, source.y));
    assert_eq!(app.presentation_of(&file(path)), Presentation::Preview, "a click does not switch");
    // By keyboard too: Show Source is refused, with the same reason, and
    // Open in default app is the palette's command.
    assert_eq!(app.check(Cmd::ShowSource, &target(&app, path)), Err("binary file".into()));
    assert_eq!(app.check(Cmd::OpenDefaultApp, &target(&app, path)), Ok(()));

    // The fallback: icon, reason, Open in default app, and no Source.
    let shown = draw(&mut app);
    let line = shown.lines().find(|line| line.contains("A binary file of a type Preview does not show")).unwrap();
    assert!(line.contains("[ Open in default app ]") && !line.contains("[ Source ]"), "{line}");
    assert!(fallback_part(&app, Part::Source).is_none());
    let reason = fallback_part(&app, Part::Reason).unwrap();
    let reason_text = &buffer(&mut app);
    let first: String = (reason.x..reason.x + 2).map(|x| reason_text[(x, reason.y)].symbol().to_string()).collect();
    assert_eq!(first.trim_end(), app.glyphs().get(crate::tui::glyphs::Glyph::File), "the file's icon first");
    assert_eq!(
        Some(reason_text[(reason.x + 2, reason.y)].fg),
        app.styles().of(style::Role::TextMuted).fg,
        "the reason in text.muted"
    );
    let open = fallback_part(&app, Part::Open).unwrap();
    assert_eq!(Some(reason_text[(open.x, open.y)].fg), app.styles().of(style::Role::Button).fg, "a button");
    // Hovering the button names it; a click opens the file on its host.
    mouse(&mut app, MouseEventKind::Moved, (open.x + 2, open.y));
    assert!(draw(&mut app).contains("Click: Open in default app"));
    assert_eq!(Some(buffer(&mut app)[(open.x, open.y)].fg), app.styles().of(style::Role::ButtonHover).fg, "lit");
    let effects = app.mouse(crossterm::event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: open.x + 2,
        row: open.y,
        modifiers: crossterm::event::KeyModifiers::NONE,
    });
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Link(0, Command::Open(open)) if open.path.ends_with("tool"))),
        "{effects:?}"
    );
    // The language chip says Binary; Diff says there is no text to compare.
    assert!(shown.contains(" Binary "), "{shown}");
    app.invoke(Cmd::ShowDiff, target(&app, path));
    let effects = settle(&mut app);
    let request = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Diff { request, .. })) => Some(*request),
            _ => None,
        })
        .unwrap();
    let outcome = Ok(DiffText { text: String::new(), binary: false, untracked: false });
    app.apply(Message { workspace: 0, generation: 0, update: Update::Diff { request, outcome } });
    settle(&mut app);
    assert!(draw(&mut app).contains("binary: no text to compare"));
}

#[test]
fn archives_pdfs_and_media_open_in_preview_from_the_daemon_and_data_files_in_source() {
    let mut app = app();
    for path in ["/s/atlas/docs/manual.pdf", "/s/atlas/media/clip.mp4", "/s/atlas/dist/site.tar.gz"] {
        open(&mut app, path, "p1");
        let effects = settle(&mut app);
        assert!(reads(&effects).is_empty(), "{path} is never read: {effects:?}");
        assert_eq!(views(&effects).len(), 1, "{path}: the daemon makes its preview: {effects:?}");
        assert_eq!(app.presentation_of(&file(path)), Presentation::Preview, "{path}");
        let tab = tab_of(&app, path).unwrap();
        assert_eq!(app.switch_unavailable(tab, Presentation::Source).as_deref(), Some("binary file"), "{path}");
    }
    // A data file is text: it opens in Source, its formatted Preview a switch away.
    opened(&mut app, "/s/atlas/config.json", "{\"a\": 1}\n");
    assert_eq!(app.presentation_of(&file("/s/atlas/config.json")), Presentation::Source);
    assert!(draw(&mut app).contains("{\"a\": 1}"));
}

#[test]
fn the_fallback_is_cut_to_fit_and_names_its_reason_whole_on_hover() {
    use crate::tui::fallback::Part;
    use crossterm::event::MouseEventKind;
    let path = "/s/atlas/data/huge.log";
    let mut app = app();
    open(&mut app, path, "p1");
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
    let mut large = version("x", "big");
    large.length = scryne_protocol::types::U64(40_000_000);
    answer(&mut app, request, Ok(Fetched::TooLarge(large)));
    settle(&mut app);
    let whole = "Too large to show: 40,000,000 bytes, past the 16 MiB limit";
    assert!(draw(&mut app).contains(whole));
    assert!(fallback_part(&app, Part::Source).is_none(), "nothing was read to show as Source");
    // Narrow, the reason is cut with … and the buttons give way.
    let narrow = |app: &mut App, width: u16| {
        let mut terminal = Terminal::new(TestBackend::new(width, 20)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        text(terminal.backend().buffer()).join("\n")
    };
    for width in [40_u16, 60, 80] {
        let shown = narrow(&mut app, width);
        let reason = fallback_part(&app, Part::Reason).unwrap_or_else(|| panic!("{width}: {shown}"));
        let row = shown.lines().nth(usize::from(reason.y)).unwrap();
        assert!(row.contains("Too large") && row.contains('…') && !row.contains(whole), "{width}: {row}");
        assert_eq!(
            app.hit_at(reason.x + 3, reason.y).and_then(|hit| hit.name(&app)).as_deref(),
            Some(whole),
            "{width}: the reason whole on hover"
        );
        mouse(&mut app, MouseEventKind::Moved, (reason.x + 3, reason.y));
        let shown = narrow(&mut app, width);
        let status = shown.lines().last().unwrap();
        assert!(status.contains("Too large to show"), "{width}: in the status line: {status}");
    }
}

#[test]
fn without_truecolor_half_blocks_give_way_to_text_as_with_graphics_off() {
    let markdown = "# Pictures\n\n![checker](images/checker.png)\n\n```mermaid\nflowchart LR\n  A --> B\n```\n";
    let mut app = app();
    // The model's terminal answers no graphics query: half blocks.
    app.set_documents(DocSettings { truecolor: false, ..app.documents().settings().clone() });
    open(&mut app, "/s/atlas/README.md", "p1");
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
    bytes(&mut app, request, markdown, "rev1");
    assert!(reads(&settle(&mut app)).is_empty(), "no image is read to be drawn as text");
    let shown = draw(&mut app);
    assert!(shown.contains("A --> B") && shown.contains("does not report truecolor"), "{shown}");
    assert!(!shown.contains('▀') && !shown.contains('▄'), "{shown}");

    open(&mut app, "/s/atlas/images/checker.png", "p1");
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
    answer(&mut app, request, Ok(Fetched::Bytes(version("png", "i1"), CHECKER.to_vec())));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("The image is not shown") && !shown.contains('▀'), "{shown}");
}

#[test]
fn source_preview_and_diff_present_one_document() {
    let mut app = app();
    let text = (1..=60).map(|n| format!("Paragraph {n}.")).collect::<Vec<_>>().join("\n\n");
    opened(&mut app, "/s/atlas/README.md", &format!("# Notes\n\n{text}"));
    let key = ("alpha".to_string(), "/s/atlas/README.md".to_string());
    // Preview scrolled down; Source opens at the same text.
    app.scroll_document(&key, 20);
    settle(&mut app);
    let preview = draw(&mut app);
    let number = |line: &str| line.split("Paragraph ").nth(1).map(|rest| rest.split('.').next().unwrap().to_string());
    let top = preview.lines().find_map(number).unwrap();
    app.invoke(Cmd::ShowSource, target(&app, "/s/atlas/README.md"));
    let source = draw(&mut app);
    let first = source.lines().find_map(number).unwrap();
    assert_eq!(first, top, "{source}");
    assert!(source.contains(" Source "), "{source}");

    // Diff reads the file's patch against HEAD, then against the index.
    app.invoke(Cmd::ShowDiff, target(&app, "/s/atlas/README.md"));
    let effects = settle(&mut app);
    let diffs: Vec<(u64, &'static str)> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Diff { request, repository, target, .. })) => {
                assert_eq!(repository.as_str(), "g1");
                Some((*request, *target))
            }
            _ => None,
        })
        .collect();
    let [(request, "head")] = diffs[..] else { panic!("{effects:?}") };
    let patch = "diff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-# Old\n+# Notes\n";
    let outcome = Ok(DiffText { text: patch.into(), binary: false, untracked: false });
    app.apply(Message { workspace: 0, generation: 0, update: Update::Diff { request, outcome } });
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("+# Notes") && shown.contains("-# Old"), "{shown}");
    assert!(shown.contains("Diff · Saved working tree vs HEAD · read only"), "{shown}");
    app.documents_mut().get_mut(&key).unwrap().diff_target = DiffTarget::Index;
    let effects = settle(&mut app);
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Link(0, Command::Files(FileCommand::Diff { target: "index", .. })))),
        "{effects:?}"
    );
    // Back in Preview, still at the text it showed.
    app.invoke(Cmd::ShowPreview, target(&app, "/s/atlas/README.md"));
    settle(&mut app);
    assert!(draw(&mut app).contains(&format!("Paragraph {top}.")));
}

#[test]
fn a_lost_connection_marks_documents_stale_and_reconnecting_rechecks() {
    let mut app = app();
    opened(&mut app, "/s/atlas/README.md", "# Title\n");
    app.apply(Message {
        workspace: 0,
        generation: 0,
        update: Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }),
    });
    let shown = draw(&mut app);
    assert!(shown.contains("Title") && shown.contains("◌ the workspace is not connected"), "{shown}");
    assert_eq!(reads(&settle(&mut app)).len(), 0);
    app.apply(Message { workspace: 0, generation: 0, update: Update::Link(Link::Connected) });
    assert_eq!(reads(&settle(&mut app)).len(), 0, "not until the rows are synchronized");
    app.apply(Message { workspace: 0, generation: 0, update: Update::Snapshot(rows()) });
    let effects = settle(&mut app);
    assert_eq!(reads(&effects).len(), 1, "{effects:?}");
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Link(0, Command::Files(FileCommand::Watch(_))))));
}

fn buffer(app: &mut App) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    terminal.backend().buffer().clone()
}

fn segment(app: &App, choice: Presentation) -> ratatui::layout::Rect {
    app.hits()
        .iter()
        .find(|(_, hit)| matches!(hit, Hit::Presentation { presentation, .. } if *presentation == choice))
        .unwrap()
        .0
}

fn mouse(app: &mut App, kind: crossterm::event::MouseEventKind, (column, row): (u16, u16)) {
    let modifiers = crossterm::event::KeyModifiers::NONE;
    app.mouse(crossterm::event::MouseEvent { kind, column, row, modifiers });
}

#[test]
fn the_presentation_switch_is_a_control_that_hovers_and_switches_on_click() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use style::Role as Paint;
    let mut app = app();
    opened(&mut app, "/s/atlas/README.md", "# Notes\n\nText.\n");
    let shown = draw(&mut app);
    assert!(shown.contains("┃  ≡ Source │ ◉ Preview │ ± Diff    Following file"), "a segmented control: {shown}");
    let cell = |app: &mut App, choice: Presentation| {
        let rect = segment(app, choice);
        buffer(app)[(rect.x + 1, rect.y)].style()
    };
    // A role's style as a drawn cell holds it.
    let role = |app: &App, role: Paint| {
        let mut cell = ratatui::buffer::Cell::default();
        cell.set_style(app.styles().of(role));
        cell.style()
    };
    assert_eq!(cell(&mut app, Presentation::Preview), role(&app, Paint::TabActive), "active");
    let source = segment(&app, Presentation::Source);
    assert_eq!(cell(&mut app, Presentation::Source), role(&app, Paint::Text));
    // Hover marks a segment and names it in the status line.
    mouse(&mut app, MouseEventKind::Moved, (source.x + 2, source.y));
    let mut lit = ratatui::buffer::Cell::default();
    lit.set_style(app.styles().of(Paint::SurfaceHover).patch(app.styles().of(Paint::Text)));
    assert_eq!(cell(&mut app, Presentation::Source), lit.style(), "hover");
    assert!(draw(&mut app).contains("Click: show Source"));
    // The wheel over the document's rows and its header still scrolls it.
    let key = ("alpha".to_string(), "/s/atlas/README.md".to_string());
    let before = app.docs()[&key].scroll(Presentation::Preview);
    mouse(&mut app, MouseEventKind::ScrollDown, (source.x + 2, source.y + 2));
    assert_eq!(app.docs()[&key].scroll(Presentation::Preview), before + 3);
    mouse(&mut app, MouseEventKind::ScrollUp, (source.x + 2, source.y));
    assert_eq!(app.docs()[&key].scroll(Presentation::Preview), before);
    // A click switches.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (source.x + 2, source.y));
    assert_eq!(app.presentation_of(&file("/s/atlas/README.md")), Presentation::Source);
    settle(&mut app);
    assert_eq!(cell(&mut app, Presentation::Source), role(&app, Paint::TabActive));

    // A plain file outside Git: Preview and Diff are unavailable, and a click says why.
    open(&mut app, "/s/notes/todo.txt", "p2");
    let effects = settle(&mut app);
    let [(request, ..)] = &reads(&effects)[..] else { panic!("{effects:?}") };
    bytes(&mut app, *request, "plain text\n", "rev1");
    settle(&mut app);
    assert_eq!(cell(&mut app, Presentation::Diff), role(&app, Paint::TextDisabled));
    assert_eq!(cell(&mut app, Presentation::Preview), role(&app, Paint::TextDisabled));
    let diff = segment(&app, Presentation::Diff);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (diff.x + 1, diff.y));
    assert_eq!(app.presentation_of(&file("/s/notes/todo.txt")), Presentation::Source);
    assert!(app.notice().is_some_and(|notice| notice.starts_with("Diff: ")), "{:?}", app.notice());
}

// 017 Phase 09: the presentation row, the current line and modified tabs.

/// `app()` in colour, in `tokyo-night`.
fn coloured() -> App {
    let now = Instant::now();
    let mut alpha = Workspace::new("alpha", id("w1"), true);
    alpha.apply(Update::Snapshot(rows()), now);
    alpha.apply(Update::Link(Link::Connected), now);
    let mut app = App::new(vec![alpha], GlyphSet::Unicode, BTreeMap::new(), false, true);
    app.set_theme(style::built_in("tokyo-night").unwrap());
    app.set_now(now);
    draw(&mut app);
    app
}

/// The screen column where `needle` starts in a drawn row.
fn column(row: &str, needle: &str) -> u16 {
    u16::try_from(row[..row.find(needle).unwrap()].chars().count()).unwrap()
}

#[test]
fn the_presentation_row_shows_segments_with_icons_the_language_line_endings_and_the_cursor() {
    use crossterm::event::{KeyCode, MouseEventKind};
    use style::Role as Paint;
    let mut app = coloured();
    opened(&mut app, "/s/atlas/src/main.rs", "fn main() {\r\n    run();\r\n}\r\n");
    let buf = buffer(&mut app);
    let styles = app.styles().clone();
    let source = segment(&app, Presentation::Source);
    let header = text(&buf)[usize::from(source.y)].clone();
    assert!(header.contains("┃  ≡ Source │ ◉ Preview │ ± Diff    Following file"), "{header}");
    // At the right: the language chip, CRLF with the encoding, and the cursor.
    assert!(header.contains(" Rust   UTF-8 · CRLF   1:1 ┃"), "{header}");
    let at = |buf: &ratatui::buffer::Buffer, x: u16, y: u16| (buf[(x, y)].fg, buf[(x, y)].bg);
    let fg = |role: Paint| styles.of(role).fg.unwrap();
    let bg = |role: Paint| styles.of(role).bg.unwrap();
    assert_eq!(at(&buf, column(&header, "Rust"), source.y), (fg(Paint::Text), bg(Paint::SurfaceSelected)), "the chip");
    // Active in the focused group: the accent. Unavailable: dim on surface.selected.
    assert_eq!(at(&buf, source.x + 3, source.y), (fg(Paint::TabActive), bg(Paint::TabActive)));
    let preview = segment(&app, Presentation::Preview);
    assert!(app.switch_unavailable(tab_of(&app, "/s/atlas/src/main.rs").unwrap(), Presentation::Preview).is_some());
    assert_eq!(at(&buf, preview.x + 3, preview.y), (fg(Paint::TextDisabled), bg(Paint::SurfaceSelected)));
    // Available and hovered: lit.
    let diff = segment(&app, Presentation::Diff);
    assert_eq!(at(&buf, diff.x + 3, diff.y), (fg(Paint::Text), bg(Paint::SurfaceSelected)));
    mouse(&mut app, MouseEventKind::Moved, (diff.x + 3, diff.y));
    assert_eq!(at(&buffer(&mut app), diff.x + 3, diff.y), (fg(Paint::Text), bg(Paint::SurfaceHover)));

    // The cursor's line is on line.current, its number in text.
    app.key(crate::tui::app::plain(KeyCode::Down));
    let buf = buffer(&mut app);
    let rows = text(&buf);
    assert!(rows[usize::from(source.y)].contains(" Rust   UTF-8 · CRLF   2:1 "), "{}", rows[usize::from(source.y)]);
    let (one, two) = (usize::from(source.y) + 1, usize::from(source.y) + 2);
    assert!(rows[two].contains("2     run();"), "{}", rows[two]);
    let number = column(&rows[two], "2     run();");
    let y = u16::try_from(two).unwrap();
    assert_eq!(at(&buf, number, y), (fg(Paint::Text), bg(Paint::LineCurrent)));
    assert_eq!(buf[(column(&rows[two], "run"), y)].bg, bg(Paint::LineCurrent), "across the line");
    let y = u16::try_from(one).unwrap();
    assert_eq!(at(&buf, number, y), (fg(Paint::Gutter), bg(Paint::Surface)));

    // In another group the active segment is filled with text.soft.
    app.focus_group("projects");
    let buf = buffer(&mut app);
    assert_eq!(at(&buf, source.x + 3, source.y), (fg(Paint::TextOnAccent), fg(Paint::TextSoft)));

    // UTF-8 with LF goes unsaid; Markdown's chip names it.
    opened(&mut app, "/s/atlas/README.md", "# Notes\n");
    let buf = buffer(&mut app);
    let header = text(&buf)[usize::from(source.y)].clone();
    assert!(header.contains(" Markdown ") && !header.contains("UTF-8"), "{header}");
}

/// Values, Presentation row: a group too narrow for the row drops the
/// `line:column`, then the encoding and line ending, then the language
/// chip, and only then the segments' icons, with two cells before the
/// state.
#[test]
fn a_narrow_presentation_row_drops_the_facts_and_then_the_icons() {
    let mut app = app();
    opened(&mut app, "/s/atlas/src/main.c", "int main() {}\r\n");
    let key = ("alpha".to_string(), "/s/atlas/src/main.c".to_string());
    let tab = tab_of(&app, "/s/atlas/src/main.c").unwrap();
    let row = |app: &mut App, width: u16| {
        let body = ratatui::layout::Rect::new(0, 0, width, 4);
        let mut buf = ratatui::buffer::Buffer::empty(body);
        app.draw_document(&key, tab, body, &mut buf);
        text(&buf)[0].clone()
    };
    // (icons, facts shown) at each width, widest first.
    let mut seen: Vec<(bool, usize)> = Vec::new();
    for width in (20..=120).rev() {
        let shown = row(&mut app, width);
        let line = shown.trim_end();
        let facts = [" C   UTF-8 · CRLF   1:1", " C   UTF-8 · CRLF", " C"]
            .iter()
            .position(|end| line.ends_with(end))
            .map_or(0, |at| 3 - at);
        let state = (shown.contains("≡ Source"), facts);
        if seen.last() != Some(&state) {
            seen.push(state);
        }
    }
    assert_eq!(seen, [(true, 3), (true, 2), (true, 1), (true, 0), (false, 0)]);
    // The state just fits with the icons; a cell less and they go, with two cells before it.
    let state = "Following file";
    let fits = 1 + 31 + 3 + u16::try_from(state.len()).unwrap();
    let shown = row(&mut app, fits);
    assert!(shown.contains(&format!(" ± Diff    {state}")), "{shown}");
    let shown = row(&mut app, fits - 1);
    assert!(shown.contains(&format!("│ Diff   {state}")) && !shown.contains(" C "), "{shown}");
}

#[test]
fn a_modified_tab_shows_its_mark_until_its_close_button_is_hovered() {
    use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
    use style::Role as Paint;
    let mut app = coloured();
    opened(&mut app, "/s/atlas/src/main.rs", "fn main() {}\n");
    let tab = tab_of(&app, "/s/atlas/src/main.rs").unwrap();
    let close = |app: &App| {
        app.hits().iter().find(|(_, hit)| matches!(hit, Hit::TabClose { tab: of, .. } if *of == tab)).unwrap().0
    };
    let (x, y) = (close(&app).x, close(&app).y);
    assert_eq!(buffer(&mut app)[(x, y)].symbol(), "×");
    app.key(crate::tui::app::plain(KeyCode::Char('x')));
    let buf = buffer(&mut app);
    assert!(text(&buf)[usize::from(y)].contains(" · main.rs ● "), "{}", text(&buf)[usize::from(y)]);
    assert_eq!(buf[(x, y)].fg, app.styles().of(Paint::TabModified).fg.unwrap());
    // Under the pointer it is a close button again, and closing asks first.
    mouse(&mut app, MouseEventKind::Moved, (x, y));
    let buf = buffer(&mut app);
    assert_eq!((buf[(x, y)].symbol(), buf[(x, y)].bg), ("×", app.styles().of(Paint::TabCloseHover).bg.unwrap()));
    assert!(draw(&mut app).contains("unsaved changes: Save, Discard or Cancel first"));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (x, y));
    assert!(draw(&mut app).contains("Close an unsaved draft?"));
    assert!(tab_of(&app, "/s/atlas/src/main.rs").is_some());
}

// 017 Phase 11: vertical scrollbars on Source, Preview and Diff.

/// The track of the bar that scrolls `scrolls`, as last drawn.
fn bar_of(app: &App, scrolls: &Scrolls) -> Option<Bar> {
    app.hits().iter().find_map(|(_, hit)| match hit {
        Hit::Scrollbar { scrolls: of, bar, thumb: false } if of == scrolls => Some(*bar),
        _ => None,
    })
}

#[test]
fn source_preview_and_diff_show_a_bar_in_their_last_column_only_when_they_overflow() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use style::Role as Paint;
    let mut app = coloured();
    opened(&mut app, "/s/atlas/src/short.rs", "fn main() {}\n");
    buffer(&mut app);
    let short = tab_of(&app, "/s/atlas/src/short.rs").unwrap();
    assert_eq!(bar_of(&app, &Scrolls::Document(short)), None, "text that fits has no bar");

    let long = (1..=100).map(|n| format!("line {n} {}", "x".repeat(300))).collect::<Vec<_>>().join("\n") + "\n";
    opened(&mut app, "/s/atlas/src/long.rs", &long);
    let tab = tab_of(&app, "/s/atlas/src/long.rs").unwrap();
    let key = ("alpha".to_string(), "/s/atlas/src/long.rs".to_string());
    let buf = buffer(&mut app);
    let styles = app.styles().clone();
    let documents = app.arranged().rect("documents").unwrap();
    let bar = bar_of(&app, &Scrolls::Document(tab)).expect("a hundred lines overflow");
    // The lines are wider than the view too: the rows stop above the bar
    // sideways, and the column's bar runs on beside it.
    let height = bar.extent.view;
    assert_eq!(usize::from(bar.track.height), height + 1, "the bar runs the view's full height");
    assert_eq!(bar.track.x, documents.right() - 1, "the content's last column");
    assert_eq!(bar.extent, Extent::new(101, height, 0), "the empty line after the last newline counts");
    // Text stops short of it: the bar is background only.
    let thumb = bar.thumb_rect();
    assert_eq!(buf[(thumb.x, thumb.y)].symbol(), " ");
    assert_eq!(buf[(thumb.x - 1, thumb.y)].symbol(), "x", "the line runs up to the bar");
    assert_eq!(buf[(thumb.x, thumb.y)].bg, styles.filled(Paint::BorderFocused).bg.unwrap(), "focused: the accent");
    assert_eq!(buf[(thumb.x, thumb.bottom())].bg, styles.of(Paint::ScrollbarTrack).bg.unwrap(), "the track");

    // A click below the thumb pages down; above it, back up.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (bar.track.x, bar.track.bottom() - 1));
    assert_eq!(app.docs()[&key].scroll(Presentation::Source), height);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (bar.track.x, bar.track.bottom() - 1));
    buffer(&mut app);
    let bar = bar_of(&app, &Scrolls::Document(tab)).unwrap();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (bar.track.x, bar.track.y));
    assert_eq!(app.docs()[&key].scroll(Presentation::Source), 0);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (bar.track.x, bar.track.y));

    // The thumb hovers, and dragged to the bottom it shows the last page.
    mouse(&mut app, MouseEventKind::Moved, (0, 0));
    let buf = buffer(&mut app);
    let bar = bar_of(&app, &Scrolls::Document(tab)).unwrap();
    let thumb = bar.thumb_rect();
    mouse(&mut app, MouseEventKind::Moved, (thumb.x, thumb.y));
    let lit = buffer(&mut app);
    assert_ne!(buf[(thumb.x, thumb.y)].bg, lit[(thumb.x, thumb.y)].bg);
    assert_eq!(lit[(thumb.x, thumb.y)].bg, styles.of(Paint::ScrollbarThumbHover).bg.unwrap(), "hovered");
    assert!(draw(&mut app).contains("Scrollbar: drag to scroll"));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (thumb.x, thumb.y));
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), (thumb.x, bar.track.bottom() + 5));
    assert_eq!(app.docs()[&key].scroll(Presentation::Source), 101 - height, "the last page");
    let held = buffer(&mut app);
    let moved = bar_of(&app, &Scrolls::Document(tab)).unwrap().thumb_rect();
    assert_eq!(moved.bottom(), bar.track.bottom(), "the thumb ends with the track");
    assert_eq!(held[(moved.x, moved.y)].bg, styles.of(Paint::ScrollbarThumbHover).bg.unwrap(), "lit while held");
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), (thumb.x, bar.track.y));
    assert_eq!(app.docs()[&key].scroll(Presentation::Source), 0, "and back to the top");
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (thumb.x, bar.track.y));

    // Another group focused: the thumb takes scrollbar.thumb.
    app.focus_group("projects");
    mouse(&mut app, MouseEventKind::Moved, (0, 0));
    let buf = buffer(&mut app);
    let thumb = bar_of(&app, &Scrolls::Document(tab)).unwrap().thumb_rect();
    assert_eq!(buf[(thumb.x, thumb.y)].bg, styles.of(Paint::ScrollbarThumb).bg.unwrap(), "unfocused");

    // Preview lays out one cell narrower, and its rows scroll by the bar too.
    let text = (1..=60).map(|n| format!("Paragraph {n}.")).collect::<Vec<_>>().join("\n\n");
    opened(&mut app, "/s/atlas/README.md", &format!("# Notes\n\n{text}"));
    let readme = tab_of(&app, "/s/atlas/README.md").unwrap();
    buffer(&mut app);
    let shown = app.shown_documents().into_iter().find(|shown| shown.tab == readme).unwrap();
    let bar = bar_of(&app, &Scrolls::Document(readme)).expect("sixty paragraphs overflow");
    assert_eq!(shown.area.right(), bar.track.x, "Preview's width stops at the bar");
    assert_eq!(bar.extent.total, 121);

    // Diff, under its header line.
    app.invoke(Cmd::ShowDiff, target(&app, "/s/atlas/README.md"));
    let effects = settle(&mut app);
    let request = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Diff { request, .. })) => Some(*request),
            _ => None,
        })
        .unwrap();
    let lines = (1..=80).map(|n| format!("+added {n}")).collect::<Vec<_>>().join("\n") + "\n";
    let patch =
        format!("diff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -0,0 +1,80 @@\n{lines}");
    let outcome = Ok(DiffText { text: patch, binary: false, untracked: false });
    app.apply(Message { workspace: 0, generation: 0, update: Update::Diff { request, outcome } });
    settle(&mut app);
    buffer(&mut app);
    let diff = bar_of(&app, &Scrolls::Document(readme)).expect("a long patch overflows");
    assert_eq!(diff.extent.total, 84);
    assert_eq!(diff.track.y, shown.area.y + 1, "below Diff's own header line");
}

// 017 Phase 12: lines that do not wrap scroll sideways.

/// The bar sideways that scrolls `scrolls`, as last drawn.
fn across_of(app: &App, scrolls: &Scrolls) -> Option<Bar> {
    app.hits().iter().find_map(|(_, hit)| match hit {
        Hit::Scrollbar { scrolls: of, bar, thumb: false }
            if of == scrolls && bar.axis == scrollbar::Axis::Horizontal =>
        {
            Some(*bar)
        }
        _ => None,
    })
}

/// Drags a bar's thumb from its first cell to `to`.
fn drag_thumb(app: &mut App, bar: Bar, to: (u16, u16)) {
    use crossterm::event::{MouseButton, MouseEventKind};
    let thumb = bar.thumb_rect();
    mouse(app, MouseEventKind::Down(MouseButton::Left), (thumb.x, thumb.y));
    mouse(app, MouseEventKind::Drag(MouseButton::Left), to);
    mouse(app, MouseEventKind::Up(MouseButton::Left), to);
}

#[test]
fn source_and_diff_lines_wider_than_the_view_scroll_sideways_by_their_bar_and_the_wheel() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let mut app = coloured();
    opened(&mut app, "/s/atlas/src/short.rs", "fn main() {}\n");
    buffer(&mut app);
    let short = tab_of(&app, "/s/atlas/src/short.rs").unwrap();
    assert_eq!(across_of(&app, &Scrolls::Document(short)), None, "lines that fit have no bar");

    let text = format!("fn main() {{}}\n// {}END\n", "x".repeat(200));
    opened(&mut app, "/s/atlas/src/wide.rs", &text);
    let tab = tab_of(&app, "/s/atlas/src/wide.rs").unwrap();
    let key = ("alpha".to_string(), "/s/atlas/src/wide.rs".to_string());
    let buf = buffer(&mut app);
    let shown = app.shown_documents().into_iter().find(|shown| shown.tab == tab).unwrap();
    let bar = across_of(&app, &Scrolls::Document(tab)).expect("a line wider than the view");
    // Under the text, right of the two-cell gutter, on the view's last row.
    assert_eq!(
        bar.track,
        Rect { x: shown.area.x + 2, y: shown.area.bottom() - 1, width: shown.area.width - 2, height: 1 }
    );
    let room = usize::from(bar.track.width);
    assert_eq!(bar.extent, Extent::new(206, room, 0));
    assert!((bar.track.x..bar.track.right()).all(|x| buf[(x, bar.track.y)].symbol() == " "), "background only");
    let down = bar_of(&app, &Scrolls::Document(tab)).filter(|bar| bar.axis == scrollbar::Axis::Vertical);
    assert_eq!(down, None, "three lines fit the rows above the bar");

    // A click right of the thumb pages one view sideways.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (bar.track.right() - 1, bar.track.y));
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (bar.track.right() - 1, bar.track.y));
    assert_eq!(app.docs()[&key].hscroll, room);
    // The thumb dragged to the end shows the line's end.
    buffer(&mut app);
    let bar = across_of(&app, &Scrolls::Document(tab)).unwrap();
    drag_thumb(&mut app, bar, (bar.track.right() + 9, bar.track.y));
    assert_eq!(app.docs()[&key].hscroll, 206 - room);
    assert!(draw(&mut app).contains("xxEND"));
    // The horizontal wheel over the text scrolls it back, and never past the end.
    let row = (shown.area.x + 10, shown.area.y + 1);
    mouse(&mut app, MouseEventKind::ScrollLeft, row);
    assert_eq!(app.docs()[&key].hscroll, 206 - room - 4);
    for _ in 0..5 {
        mouse(&mut app, MouseEventKind::ScrollRight, row);
    }
    buffer(&mut app);
    assert_eq!(app.docs()[&key].hscroll, 206 - room, "drawing keeps it within the line");

    // Diff: a patch line wider than the view, its header line kept still.
    opened(&mut app, "/s/atlas/README.md", "# Notes\n");
    let readme = tab_of(&app, "/s/atlas/README.md").unwrap();
    app.invoke(Cmd::ShowDiff, target(&app, "/s/atlas/README.md"));
    let effects = settle(&mut app);
    let request = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Diff { request, .. })) => Some(*request),
            _ => None,
        })
        .unwrap();
    let patch = format!(
        "diff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-# Notes\n+# {}WIDE\n",
        "y".repeat(240)
    );
    let outcome = Ok(DiffText { text: patch, binary: false, untracked: false });
    app.apply(Message { workspace: 0, generation: 0, update: Update::Diff { request, outcome } });
    settle(&mut app);
    buffer(&mut app);
    let bar = across_of(&app, &Scrolls::Document(readme)).expect("a patch line wider than the view");
    let shown = app.shown_documents().into_iter().find(|shown| shown.tab == readme).unwrap();
    assert_eq!(bar.track, Rect { y: shown.area.bottom() - 1, height: 1, ..shown.area }, "the view's last row");
    assert_eq!(bar.extent.total, 247);
    drag_thumb(&mut app, bar, (bar.track.right() + 9, bar.track.y));
    let doc = &app.docs()[&("alpha".to_string(), "/s/atlas/README.md".to_string())];
    assert_eq!((doc.diff_hscroll, doc.hscroll), (247 - usize::from(shown.area.width), 0), "Source keeps its own");
    let screen = draw(&mut app);
    assert!(screen.contains("yyWIDE") && screen.contains("Diff · "), "{screen}");
}

#[test]
fn a_wide_preview_table_or_code_block_scrolls_sideways_on_its_own_while_prose_wraps() {
    use crossterm::event::MouseEventKind;
    let mut app = coloured();
    let wide = "x".repeat(150);
    let prose = "words that wrap ".repeat(30);
    let text = format!(
        "# Notes\n\n{prose}\n\n| Name | Value |\n| --- | --- |\n| a | {wide}TABLE |\n\n```\nlet code = \"{wide}CODE\";\n```\n\nShort.\n"
    );
    opened(&mut app, "/s/atlas/README.md", &text);
    let tab = tab_of(&app, "/s/atlas/README.md").unwrap();
    let key = ("alpha".to_string(), "/s/atlas/README.md".to_string());
    buffer(&mut app);
    let shown = app.shown_documents().into_iter().find(|shown| shown.tab == tab).unwrap();
    let bars: Vec<(usize, Bar)> = app
        .hits()
        .iter()
        .filter_map(|(_, hit)| match hit {
            Hit::Scrollbar { scrolls: Scrolls::Block(of, block), bar, thumb: false } if *of == tab => {
                Some((*block, *bar))
            }
            _ => None,
        })
        .collect();
    assert_eq!(bars.len(), 2, "the table and the code block; the prose wraps: {bars:?}");
    assert_eq!(across_of(&app, &Scrolls::Document(tab)), None, "Preview never scrolls sideways whole");
    let [(table, table_bar), (code, code_bar)] = bars[..] else { unreachable!() };
    assert!(table_bar.track.y < code_bar.track.y);
    assert_eq!((table_bar.track.x, table_bar.track.width), (shown.area.x, shown.area.width));

    // The wheel over the table's row scrolls the table alone.
    let table_row = (shown.area.x + 3, table_bar.track.y - 1);
    mouse(&mut app, MouseEventKind::ScrollRight, table_row);
    assert_eq!(app.docs()[&key].block_hscroll.get(&table), Some(&4));
    assert_eq!(app.docs()[&key].block_hscroll.get(&code), None);
    // The code block's thumb dragged to the end shows its end, the table as it was.
    drag_thumb(&mut app, code_bar, (code_bar.track.right() + 9, code_bar.track.y));
    let screen = draw(&mut app);
    assert!(screen.contains("xxCODE\";") && !screen.contains("TABLE"), "{screen}");
    assert_eq!(app.docs()[&key].block_hscroll.get(&table), Some(&4));
    // The wheel over prose scrolls nothing sideways.
    mouse(&mut app, MouseEventKind::ScrollRight, (shown.area.x + 3, shown.area.y + 3));
    assert_eq!(app.docs()[&key].block_hscroll.len(), 2);
}

/// 020 Phase 03: Preview and Diff move a cursor through the text they
/// show and select as Source does.
const SHOWN: &str = "# Notes\n\nSome **bold** text and a [link](x) here.\n\n- [ ] one\n- two\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n![alt text](pic.png)\n\nLast.\n";
const SHOWN_PATH: &str = "/s/atlas/shown.md";

fn shown_key() -> DocKey {
    ("alpha".into(), SHOWN_PATH.into())
}

fn shown_app() -> App {
    let mut app = app();
    opened(&mut app, SHOWN_PATH, SHOWN);
    app
}

fn press_with(
    app: &mut App,
    code: crossterm::event::KeyCode,
    modifiers: crossterm::event::KeyModifiers,
) -> Vec<Effect> {
    app.key(crossterm::event::KeyEvent::new(code, modifiers))
}

/// The caret of the shown document's view as it presents it.
fn caret_of(app: &App, presentation: Presentation) -> &super::super::buffer::Buffer {
    text::current(&app.docs()[&shown_key()], presentation).expect("a caret")
}

/// What Copy (Ctrl+C) sends out, if anything.
fn copied(app: &mut App, cmd: Cmd) -> Option<String> {
    let effects = app.invoke(cmd, target(app, SHOWN_PATH));
    effects.into_iter().find_map(|effect| match effect {
        Effect::Host(super::super::host::Action::Copy { text, .. }) => Some(text),
        _ => None,
    })
}

/// Puts the cursor at the start of the Preview line holding `needle`.
fn caret_to(app: &mut App, needle: &str) {
    let doc = app.documents_mut().get_mut(&shown_key()).unwrap();
    let buffer = text::preview(doc).unwrap();
    let at = buffer.text().find(needle).unwrap_or_else(|| panic!("no {needle}"));
    let line = buffer.position(at).0;
    buffer.set_cursor(buffer.line_start(line));
}

fn cell_at(app: &mut App, needle: &str) -> (u16, u16) {
    let shown = draw(app);
    let (y, line) = shown.lines().enumerate().find(|(_, line)| line.contains(needle)).expect("shown");
    let x = line.find(needle).map(|byte| line[..byte].chars().count()).unwrap();
    (u16::try_from(x).unwrap(), u16::try_from(y).unwrap())
}

fn mouse_with(app: &mut App, kind: crossterm::event::MouseEventKind, (column, row): (u16, u16), shift: bool) {
    let modifiers = if shift { crossterm::event::KeyModifiers::SHIFT } else { crossterm::event::KeyModifiers::NONE };
    app.mouse(crossterm::event::MouseEvent { kind, column, row, modifiers });
}

/// Selection 1, 4 and 5 in Preview: the cursor keys move through the text
/// shown, Shift extends, Ctrl moves by word, Ctrl+A selects all; Copy
/// gives the rendered text without Markdown markers, a table's cells
/// separated by tabs and the image as its alt text; Space and Enter act on
/// the cursor's block.
#[test]
fn preview_keys_move_a_cursor_through_the_text_and_select_as_source_does() {
    use crossterm::event::{KeyCode, KeyModifiers};
    let (none, shift, ctrl) = (KeyModifiers::NONE, KeyModifiers::SHIFT, KeyModifiers::CONTROL);
    let both = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
    let mut app = shown_app();
    assert_eq!(copied(&mut app, Cmd::Copy), None);
    assert_eq!(app.notice(), Some("Copy: select text first"));
    press_with(&mut app, KeyCode::Home, ctrl);
    press_with(&mut app, KeyCode::End, shift);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("Notes"), "the heading without its #");
    assert_eq!(caret_of(&app, Presentation::Preview).position(caret_of(&app, Presentation::Preview).cursor()), (0, 5));

    // By word, with and without Shift.
    caret_to(&mut app, "Some");
    press_with(&mut app, KeyCode::Right, both);
    press_with(&mut app, KeyCode::Right, both);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("Some bold"), "no ** around bold");
    press_with(&mut app, KeyCode::Right, ctrl);
    press_with(&mut app, KeyCode::Left, ctrl);
    let caret = caret_of(&app, Presentation::Preview);
    assert_eq!((caret.position(caret.cursor()).1, caret.selection()), (10, None), "at `text`, nothing selected");
    press_with(&mut app, KeyCode::Right, shift);
    press_with(&mut app, KeyCode::Left, both);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), None, "back where it started: nothing selected");
    press_with(&mut app, KeyCode::End, none);
    press_with(&mut app, KeyCode::Home, shift);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("Some bold text and a link (x) here."));

    // Up and Down by line, a list's bullets and checkbox left out.
    caret_to(&mut app, "one");
    press_with(&mut app, KeyCode::Down, shift);
    press_with(&mut app, KeyCode::End, shift);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("one\ntwo"));
    press_with(&mut app, KeyCode::Up, none);
    press_with(&mut app, KeyCode::Up, shift);
    press_with(&mut app, KeyCode::PageDown, shift);
    press_with(&mut app, KeyCode::PageUp, shift);
    let caret = caret_of(&app, Presentation::Preview);
    assert_eq!(caret.position(caret.cursor()).0, 0, "PageDown went to the last line and PageUp to the first");
    press_with(&mut app, KeyCode::End, both);
    let caret = caret_of(&app, Presentation::Preview);
    assert_eq!(caret.position(caret.cursor()), (caret.lines() - 1, 5), "Ctrl+Shift+End: the end of `Last.`");

    // Across a list, a table and an image.
    caret_to(&mut app, "two");
    press_with(&mut app, KeyCode::End, both);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("two\n\na\tb\n1\t2\n\nalt text\n\nLast."));
    press_with(&mut app, KeyCode::Char('a'), ctrl);
    let all = copied(&mut app, Cmd::Copy).unwrap();
    assert!(all.starts_with("Notes\n\nSome bold") && all.ends_with("Last."), "{all}");
    assert!(!all.contains("**") && !all.contains("[ ]") && !all.contains('#'), "{all}");
    assert_eq!(app.docs()[&shown_key()].state, State::Following, "selecting edits nothing");

    // Space and Enter act on the cursor's block, as the selected row's before.
    caret_to(&mut app, "one");
    press_with(&mut app, KeyCode::Right, none);
    press_with(&mut app, KeyCode::Char(' '), none);
    assert!(app.docs()[&shown_key()].text().unwrap().contains("- [x] one"));
    settle(&mut app);
    caret_to(&mut app, "Some");
    press_with(&mut app, KeyCode::Enter, none);
    let Some(super::super::app::Overlay::Comment(comment)) = app.overlay() else { panic!("{:?}", app.overlay()) };
    let block = &SHOWN[comment.target.source.clone()];
    assert!(block.starts_with("Some **bold**"), "{block}");
}

/// Copy as Markdown copies the source lines behind Preview's selection;
/// Cut and Paste stay Source's; the menus start with the copies.
#[test]
fn copy_as_markdown_gives_the_source_lines_and_the_menus_start_with_copy() {
    use crate::tui::commands::Kind;
    use crossterm::event::{KeyCode, KeyModifiers};
    let mut app = shown_app();
    caret_to(&mut app, "two");
    press_with(&mut app, KeyCode::Right, KeyModifiers::SHIFT);
    press_with(&mut app, KeyCode::Down, KeyModifiers::SHIFT);
    press_with(&mut app, KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("two\n\na"));
    assert_eq!(copied(&mut app, Cmd::CopyAsMarkdown).as_deref(), Some("- two\n\n| a | b |"));
    let preview = target(&app, SHOWN_PATH);
    for cmd in [Cmd::Cut, Cmd::Paste] {
        assert!(app.check(cmd, &preview).unwrap_err().contains("use Source"), "{cmd:?}");
    }
    let menu = |app: &App| crate::tui::commands::context(app.context_kind(&target(app, SHOWN_PATH)), &preview.item);
    assert_eq!(app.context_kind(&preview), Kind::Preview);
    assert_eq!(menu(&app)[0], [Cmd::Copy, Cmd::CopyAsMarkdown]);
    app.invoke(Cmd::ShowSource, target(&app, SHOWN_PATH));
    settle(&mut app);
    assert!(app.check(Cmd::CopyAsMarkdown, &preview).unwrap_err().contains("from Preview"));
    assert_eq!(menu(&app)[0], [Cmd::Cut, Cmd::Copy, Cmd::Paste]);
}

/// Selection 2 and 5 in Preview: a drag selects without moving the tab, a
/// double-click a word, a triple-click a line, Shift+click extends, a
/// right-click inside the selection keeps it.
#[test]
fn preview_mouse_drags_double_triple_and_shift_clicks_select() {
    use crossterm::event::{MouseButton, MouseEventKind};
    let (down, drag, up) = (
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    );
    let mut app = shown_app();
    let tabs = app.panels().tabs.clone();
    let (x, y) = cell_at(&mut app, "Some bold");
    let (_, two) = cell_at(&mut app, "two");
    mouse_with(&mut app, down, (x + 5, y), false);
    mouse_with(&mut app, drag, (x + 2, two), false);
    assert!(matches!(app.dragging(), Some(crate::tui::app::Drag::Select { .. })), "{:?}", app.dragging());
    mouse_with(&mut app, drag, (x + 7, two), false);
    mouse_with(&mut app, up, (x + 7, two), false);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("bold text and a link (x) here.\n\none\ntwo"));
    assert_eq!(app.panels().tabs, tabs, "a drag in the text moves no tab");

    mouse_with(&mut app, down, (x + 6, y), false);
    mouse_with(&mut app, up, (x + 6, y), false);
    assert_eq!(copied(&mut app, Cmd::Copy), None, "a click clears the selection");
    mouse_with(&mut app, down, (x + 6, y), false);
    mouse_with(&mut app, up, (x + 6, y), false);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("bold"), "double-click");
    // A right-click inside the selection keeps it for its menu.
    app.mouse(crossterm::event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Right),
        column: x + 6,
        row: y,
        modifiers: crossterm::event::KeyModifiers::NONE,
    });
    app.close_overlay();
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("bold"));
    // Later, three clicks in a row.
    let later = app.now() + Duration::from_secs(2);
    app.set_now(later);
    mouse_with(&mut app, down, (x + 6, y), false);
    mouse_with(&mut app, up, (x + 6, y), false);
    mouse_with(&mut app, down, (x + 6, y), false);
    mouse_with(&mut app, up, (x + 6, y), false);
    mouse_with(&mut app, down, (x + 6, y), false);
    mouse_with(&mut app, up, (x + 6, y), false);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("Some bold text and a link (x) here.\n"), "triple-click");

    // Shift+click extends from the cursor, here across the image.
    let (lx, ly) = cell_at(&mut app, "Last.");
    let (tx, ty) = cell_at(&mut app, "1 │ 2");
    mouse_with(&mut app, down, (tx + 4, ty), false);
    mouse_with(&mut app, up, (tx + 4, ty), false);
    mouse_with(&mut app, down, (lx + 4, ly), true);
    assert_eq!(
        copied(&mut app, Cmd::Copy).as_deref(),
        Some("2\n\nalt text\n\nLast"),
        "the cell whole, the image whole"
    );
}

/// Diff: the cursor keys and the mouse select its lines as shown, and Copy
/// copies them; Cut and Paste are Source's.
#[test]
fn diff_keys_and_mouse_select_and_copy_its_lines() {
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
    let mut app = shown_app();
    app.invoke(Cmd::ShowDiff, target(&app, SHOWN_PATH));
    let effects = settle(&mut app);
    let request = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::Diff { request, .. })) => Some(*request),
            _ => None,
        })
        .unwrap();
    let patch = "@@ -1 +1 @@\n-# Old title\n+# Notes\n";
    let outcome = Ok(DiffText { text: patch.into(), binary: false, untracked: false });
    app.apply(Message { workspace: 0, generation: 0, update: Update::Diff { request, outcome } });
    settle(&mut app);
    press_with(&mut app, KeyCode::Down, KeyModifiers::NONE);
    press_with(&mut app, KeyCode::Right, KeyModifiers::CONTROL);
    press_with(&mut app, KeyCode::End, KeyModifiers::SHIFT);
    press_with(&mut app, KeyCode::Down, KeyModifiers::SHIFT);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some(" Old title\n+# Notes"));
    press_with(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some(patch.trim_end()));
    let diff = target(&app, SHOWN_PATH);
    assert!(app.check(Cmd::Cut, &diff).unwrap_err().contains("use Source"));
    assert!(app.check(Cmd::CopyAsMarkdown, &diff).is_err());

    // A double-click selects a word of a line; a drag runs across lines.
    let (x, y) = cell_at(&mut app, "-# Old title");
    for _ in 0..2 {
        mouse_with(&mut app, MouseEventKind::Down(MouseButton::Left), (x + 4, y), false);
        mouse_with(&mut app, MouseEventKind::Up(MouseButton::Left), (x + 4, y), false);
    }
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("Old"));
    mouse_with(&mut app, MouseEventKind::Down(MouseButton::Left), (x + 7, y), false);
    mouse_with(&mut app, MouseEventKind::Drag(MouseButton::Left), (x + 4, y + 1), false);
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("title\n+# N"));

    // Find (020 Find and replace) runs over the lines shown; Replace not.
    assert!(app.check(Cmd::ReplaceInDocument, &diff).unwrap_err().contains("Replace works in Source"));
    press_with(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
    for c in "title".chars() {
        press_with(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    assert_eq!(copied(&mut app, Cmd::Copy).as_deref(), Some("title"), "the match in the patch is selected");
    assert!(draw(&mut app).contains("1 of 1"));
}

/// The cursor is drawn on `cursor` and the selection on `selection` in
/// Preview, over a visual in the column left of it, and in Diff.
#[test]
fn preview_and_diff_draw_the_cursor_and_the_selection_on_their_roles() {
    use crossterm::event::{KeyCode, KeyModifiers};
    use style::Role as Paint;
    let mut app = coloured();
    opened(&mut app, SHOWN_PATH, SHOWN);
    let on = |cell: &ratatui::buffer::Cell, role: Style| {
        role.bg.is_none_or(|bg| cell.bg == bg) && cell.modifier.contains(role.add_modifier)
    };
    let (selection, cursor) = (app.styles().of(Paint::Selection), app.styles().of(Paint::Cursor));
    caret_to(&mut app, "Some");
    press_with(&mut app, KeyCode::Right, KeyModifiers::CONTROL | KeyModifiers::SHIFT);
    let (x, y) = cell_at(&mut app, "Some bold");
    let drawn = buffer(&mut app);
    assert!((0..4).all(|dx| on(&drawn[(x + dx, y)], selection)), "`Some` selected");
    assert!(on(&drawn[(x + 4, y)], cursor) && !on(&drawn[(x + 5, y)], selection), "the cursor after it");
    // The image, selected whole: the column left of its rows.
    caret_to(&mut app, "two");
    press_with(&mut app, KeyCode::End, KeyModifiers::CONTROL | KeyModifiers::SHIFT);
    let (fx, fy) = cell_at(&mut app, "[image: alt text]");
    let drawn = buffer(&mut app);
    assert!(on(&drawn[(fx, fy)], selection), "its stand-in text");
    assert!(on(&drawn[(fx, fy - 1)], selection), "its note");
}

/// Find in Preview matches a diagram's stand-in text where it is drawn as
/// text (020 Phase 12, from the walkthrough: README's flowchart): the
/// diagram is a match, selected whole and highlighted, beside the
/// paragraph's; drawn as a picture, it is not.
#[test]
fn find_in_preview_matches_a_diagrams_stand_in_text_where_it_is_drawn() {
    use crossterm::event::{KeyCode, KeyModifiers};
    let path = "/s/atlas/README.md";
    let markdown =
        "# Flow\n\nThe Navigator lists.\n\n```mermaid\nflowchart LR\n  A[Navigator] --> B\n```\n\nThe end.\n";
    let mut app = coloured();
    opened(&mut app, path, markdown);
    let key: DocKey = ("alpha".into(), path.into());
    app.invoke(Cmd::ToggleGraphics, target(&app, path));
    settle(&mut app);
    assert!(draw(&mut app).contains("A[Navigator] --> B"), "graphics off: the diagram's text");
    press_with(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
    for c in "navigator".chars() {
        press_with(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    assert!(draw(&mut app).contains("1 of 2"), "the paragraph's and the diagram's");
    press_with(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert!(draw(&mut app).contains("2 of 2"));
    let doc = app.documents_mut().get_mut(&key).unwrap();
    let caret = text::preview(doc).unwrap();
    let selected = caret.selection().map(|range| caret.text()[range].to_string());
    assert_eq!(selected, Some(text::VISUAL.to_string()), "the diagram, selected whole");
    let (x, y) = cell_at(&mut app, "A[Navigator]");
    let drawn = buffer(&mut app);
    let selection = app.styles().of(style::Role::Selection);
    assert!(selection.bg.is_none_or(|bg| drawn[(x, y)].bg == bg), "its stand-in text is selected");

    // Drawn as a picture, the diagram has no text to match.
    press_with(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    app.invoke(Cmd::ToggleGraphics, target(&app, path));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(!shown.contains("A[Navigator]"), "{shown}");
    press_with(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
    assert!(draw(&mut app).contains("1 of 1"));
}

/// 020 Find and replace 4: find in Preview matches the rendered text and
/// scrolls to the block holding the match.
#[test]
fn find_in_preview_scrolls_to_the_block_holding_the_match() {
    use crossterm::event::{KeyCode, KeyModifiers};
    let path = "/s/atlas/long.md";
    let paragraphs: Vec<String> = (1..=60).map(|n| format!("Paragraph {n}.")).collect();
    let paragraphs = paragraphs.join("\n\n") + "\n\n";
    let source = format!("# Top\n\n{paragraphs}The **needle** is here.\n");
    let mut app = app();
    opened(&mut app, path, &source);
    let key: DocKey = ("alpha".into(), path.into());
    assert_eq!(app.docs()[&key].scroll(Presentation::Preview), 0);
    assert!(!draw(&mut app).contains("The needle is here."));
    press_with(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
    for c in "needle".chars() {
        press_with(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    let shown = draw(&mut app);
    assert!(shown.contains("The needle is here.") && shown.contains("1 of 1"), "{shown}");
    assert!(app.docs()[&key].scroll(Presentation::Preview) > 0, "scrolled down to it");
    let doc = app.documents_mut().get_mut(&key).unwrap();
    let caret = text::preview(doc).unwrap();
    let selected = caret.selection().map(|range| caret.text()[range].to_string());
    assert_eq!(selected.as_deref(), Some("needle"), "the match is selected in the rendered text");

    // Back to the top and Enter again: the same block, scrolled to again.
    press_with(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    press_with(&mut app, KeyCode::Home, KeyModifiers::CONTROL);
    draw(&mut app);
    assert_eq!(app.docs()[&key].scroll(Presentation::Preview), 0);
    press_with(&mut app, KeyCode::Char('f'), KeyModifiers::CONTROL);
    for c in "paragraph 42".chars() {
        press_with(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    assert!(draw(&mut app).contains("Paragraph 42."));
    assert!(app.docs()[&key].scroll(Presentation::Preview) > 0);
}

const DATA_PATH: &str = "/s/atlas/config.json";

fn data_key() -> DocKey {
    ("alpha".into(), DATA_PATH.into())
}

/// A JSON file opened, shown in Preview.
fn data_app(text: &str) -> App {
    let mut app = app();
    opened(&mut app, DATA_PATH, text);
    // A data file opens in Source; Preview formats it.
    assert_eq!(app.presentation_of(&file(DATA_PATH)), Presentation::Source);
    assert_eq!(app.check(Cmd::ShowPreview, &target(&app, DATA_PATH)), Ok(()));
    app.invoke(Cmd::ShowPreview, target(&app, DATA_PATH));
    settle(&mut app);
    app
}

/// Moves Preview's cursor to the start of the line holding `needle`.
fn data_caret_to(app: &mut App, needle: &str) {
    let doc = app.documents_mut().get_mut(&data_key()).unwrap();
    let buffer = text::preview(doc).unwrap();
    let at = buffer.text().find(needle).unwrap_or_else(|| panic!("no {needle}"));
    let line = buffer.position(at).0;
    buffer.set_cursor(buffer.line_start(line));
}

/// Spec 023, Data files 1 and 4: a JSON file formatted in its own key
/// order, read only, folding by a click on its marker or Enter on its
/// line, the fold kept through a Following file refresh.
#[test]
fn a_data_file_previews_formatted_and_folds_by_click_and_enter() {
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
    let mut app = data_app("{\"zeta\": 1, \"alpha\": {\"b\": [1, 2], \"a\": true}}\n");
    let shown = draw(&mut app);
    for line in ["▾ {", "    \"zeta\": 1,", "▾   \"alpha\": {", "▾     \"b\": [", "      \"a\": true", "  }"] {
        assert!(shown.contains(line), "{line} in {shown}");
    }
    assert!(shown.find("\"zeta\"") < shown.find("\"alpha\""), "the file's key order");
    assert!(shown.contains("formatted, read only · Source edits the file"), "{shown}");
    assert!(shown.contains("Enter or a click on a marker folds"), "{shown}");

    // Typing does not change the text.
    let generation = app.docs()[&data_key()].generation;
    press_with(&mut app, KeyCode::Char('x'), KeyModifiers::NONE);
    assert_eq!(app.docs()[&data_key()].generation, generation, "the formatted view is read only");

    // A click on the marker folds; one on its text only moves the cursor.
    let (x, y) = cell_at(&mut app, "▾   \"alpha\"");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (x + 4, y));
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (x + 4, y));
    settle(&mut app);
    assert!(draw(&mut app).contains("▾   \"alpha\": {"), "a click on the text does not fold");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (x, y));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("▸   \"alpha\": { … }") && !shown.contains("\"a\": true"), "{shown}");
    assert_eq!(app.docs()[&data_key()].folded, BTreeSet::from(["/alpha".to_string()]));

    // A refresh keeps the fold where its path still is.
    app.invoke(Cmd::RefreshNow, target(&app, DATA_PATH));
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
    bytes(&mut app, request, "{\"alpha\": {\"a\": false}, \"zeta\": 2, \"new\": [3]}\n", "rev2");
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("▸   \"alpha\": { … },") && shown.contains("\"zeta\": 2,"), "{shown}");
    assert!(shown.contains("▾   \"new\": ["), "{shown}");

    // Enter with the cursor on a marker's line unfolds it, and folds again.
    data_caret_to(&mut app, "\"alpha\"");
    press_with(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut app);
    assert!(draw(&mut app).contains("      \"a\": false"));
    data_caret_to(&mut app, "\"alpha\"");
    press_with(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut app);
    assert!(draw(&mut app).contains("▸   \"alpha\": { … },"));
    // On a line without one, Enter says so.
    data_caret_to(&mut app, "\"zeta\"");
    press_with(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.notice(), Some("Fold: the cursor is not on an object or array"));

    // Copy gives the formatted text without the markers; Find and Go to
    // line work on it; rendered edits are Markdown's.
    data_caret_to(&mut app, "\"zeta\"");
    press_with(&mut app, KeyCode::End, KeyModifiers::SHIFT);
    let effects = app.invoke(Cmd::Copy, target(&app, DATA_PATH));
    let copy = effects.into_iter().find_map(|effect| match effect {
        Effect::Host(super::super::host::Action::Copy { text, .. }) => Some(text),
        _ => None,
    });
    assert_eq!(copy.as_deref(), Some("  \"zeta\": 2,"));
    assert_eq!(app.check(Cmd::FindInDocument, &target(&app, DATA_PATH)), Ok(()));
    assert_eq!(app.check(Cmd::GoToLine, &target(&app, DATA_PATH)), Ok(()));
    assert!(app.check(Cmd::ToggleCheckbox, &target(&app, DATA_PATH)).is_err());
    // Source shows and edits the file as written.
    app.invoke(Cmd::ShowSource, target(&app, DATA_PATH));
    let shown = draw(&mut app);
    assert!(shown.contains("{\"alpha\": {\"a\": false}, \"zeta\": 2, \"new\": [3]}"), "{shown}");
}

/// Spec 023, Data files 1: a file that does not parse shows its first
/// error's line and column, then its source; YAML and TOML format too.
#[test]
fn a_data_file_that_does_not_parse_shows_where_then_its_source() {
    let mut app = data_app("{\n  \"a\": 1,\n  \"b\" 2\n}\n");
    let shown = draw(&mut app);
    let error = shown.lines().position(|line| line.contains("Not valid JSON at line 3, column 7: expected `:`"));
    let source = shown.lines().position(|line| line.contains("  \"b\" 2"));
    assert!(error.is_some() && error < source, "{shown}");

    for (path, text, line) in [
        ("/s/atlas/ci.yml", "jobs:\n  test: {runs: 2}\n", "▾   test:"),
        ("/s/atlas/Cargo.toml", "[package]\nname = \"scry\"\n", "▾ [package]"),
    ] {
        opened(&mut app, path, text);
        app.invoke(Cmd::ShowPreview, target(&app, path));
        settle(&mut app);
        let shown = draw(&mut app);
        assert!(shown.contains(line), "{line} in {shown}");
    }
}

/// Spec 023, Data files 5: past 16 MiB a data file is not formatted; the
/// fallback says so, with Source when the text is there.
#[test]
fn a_data_file_past_the_limit_shows_the_fallback_too_large_to_format() {
    use crate::tui::fallback::Part;
    let mut app = data_app("{}\n");
    // A draft grown past the limit: Source still has it.
    let big = format!("[\"{}\"]", "x".repeat(crate::tui::data::FORMAT_LIMIT));
    app.documents_mut()
        .get_mut(&data_key())
        .unwrap()
        .edit(|buffer| {
            buffer.replace_all(&big);
            true
        })
        .unwrap();
    settle(&mut app);
    let shown = draw(&mut app);
    let line = shown.lines().find(|line| line.contains("Too large to format: 16,777,220 bytes")).expect("the fallback");
    assert!(line.contains("[ Source ]") && line.contains("[ Open in default app ]"), "{line}");
    assert!(fallback_part(&app, Part::Source).is_some());

    // A file not read for its size says the same in Preview, and Source
    // that it is too large to show.
    let path = "/s/atlas/huge.yaml";
    open(&mut app, path, "p1");
    let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
    answer(&mut app, request, Ok(Fetched::TooLarge(version("", "big"))));
    settle(&mut app);
    assert!(draw(&mut app).contains("Too large to show"));
    app.invoke(Cmd::ShowPreview, target(&app, path));
    settle(&mut app);
    assert!(draw(&mut app).contains("Too large to format"));
}

const TABLE_PATH: &str = "/s/atlas/rows.csv";

fn table_key() -> DocKey {
    ("alpha".into(), TABLE_PATH.into())
}

/// A CSV of a header and `rows` records of `columns` fields, each `cell`
/// then its row's number.
fn table_text(rows: usize, columns: usize, cell: &str) -> String {
    let header: Vec<String> = (0..columns).map(|column| format!("h{column}")).collect();
    let mut text = header.join(",") + "\n";
    for row in 1..=rows {
        let fields: Vec<String> = (0..columns).map(|_| format!("{cell}{row}")).collect();
        text.push_str(&(fields.join(",") + "\n"));
    }
    text
}

/// Spec 023, Data files 2 to 4: a CSV shows as a read-only table of its
/// first 1000 rows; past them the notice row ends it, reached by
/// scrolling to the end and by Go to line past the table.
#[test]
fn a_csv_file_previews_as_a_table_and_scrolling_to_its_end_reaches_the_notice() {
    use crossterm::event::{KeyCode, KeyModifiers};
    let mut app = app();
    opened(&mut app, TABLE_PATH, &table_text(1001, 2, ""));
    // A table opens in Source, as a data file does; Preview lays it out.
    assert_eq!(app.presentation_of(&file(TABLE_PATH)), Presentation::Source);
    app.invoke(Cmd::ShowPreview, target(&app, TABLE_PATH));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("h0  │h1  ") && shown.contains("1   │1"), "{shown}");
    assert!(shown.contains("formatted, read only · Source edits the file"), "{shown}");
    assert!(shown.contains("↑↓ move the cursor · Shift selects · Ctrl+C copies"), "{shown}");
    assert!(!shown.contains("Showing"), "the notice ends the table: {shown}");

    // Scrolling to the end reaches it, under the last row shown.
    app.documents_mut().get_mut(&table_key()).unwrap().set_scroll(Presentation::Preview, usize::MAX);
    let shown = draw(&mut app);
    let lines: Vec<&str> = shown.lines().collect();
    let at = lines.iter().position(|line| line.contains("Showing 1,000 of 1,001 rows · Source shows all"));
    let at = at.unwrap_or_else(|| panic!("reached: {shown}"));
    assert!(lines[at - 1].contains("1000│1000"), "{shown}");
    assert!(!shown.contains("1001"), "row 1001 is not shown");

    // Go to line past the table lands on the notice.
    app.documents_mut().get_mut(&table_key()).unwrap().set_scroll(Presentation::Preview, 0);
    assert!(!draw(&mut app).contains("Showing"));
    assert_eq!(app.check(Cmd::GoToLine, &target(&app, TABLE_PATH)), Ok(()));
    app.go_to_line(&table_key(), 1002, None);
    settle(&mut app);
    assert!(draw(&mut app).contains("Showing 1,000 of 1,001 rows"), "Go to line reaches the notice");

    // Read only: typing changes nothing and Enter folds nothing; Find works.
    let generation = app.docs()[&table_key()].generation;
    press_with(&mut app, KeyCode::Char('x'), KeyModifiers::NONE);
    press_with(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(app.docs()[&table_key()].generation, generation, "the table is read only");
    assert_ne!(app.notice(), Some("Fold: the cursor is not on an object or array"));
    assert_eq!(app.check(Cmd::FindInDocument, &target(&app, TABLE_PATH)), Ok(()));

    // 1000 rows have no notice.
    opened(&mut app, "/s/atlas/whole.tsv", &table_text(1000, 2, "").replace(',', "\t"));
    app.invoke(Cmd::ShowPreview, target(&app, "/s/atlas/whole.tsv"));
    settle(&mut app);
    let key: DocKey = ("alpha".into(), "/s/atlas/whole.tsv".into());
    app.documents_mut().get_mut(&key).unwrap().set_scroll(Presentation::Preview, usize::MAX);
    let shown = draw(&mut app);
    assert!(shown.contains("1000│1000") && !shown.contains("Showing"), "{shown}");
}

/// Spec 023, Data files 2: a table wider than the view scrolls sideways
/// with its bar on the view's bottom row, as Source's, and the notice is
/// still reached above it.
#[test]
fn a_wide_table_scrolls_sideways_with_its_bar_on_the_bottom_row() {
    use crossterm::event::MouseEventKind;
    let mut app = coloured();
    opened(&mut app, TABLE_PATH, &table_text(1001, 5, &"x".repeat(100)));
    app.invoke(Cmd::ShowPreview, target(&app, TABLE_PATH));
    settle(&mut app);
    let tab = tab_of(&app, TABLE_PATH).unwrap();
    buffer(&mut app);
    let shown = app.shown_documents().into_iter().find(|shown| shown.tab == tab).unwrap();
    let bar = |app: &App| {
        app.hits().iter().find_map(|(_, hit)| match hit {
            Hit::Scrollbar { scrolls: Scrolls::Block(of, 0), bar, thumb: false } if *of == tab => Some(*bar),
            _ => None,
        })
    };
    let first = bar(&app).expect("a bar sideways at the top of the table");
    assert_eq!((first.track.y, first.track.x), (shown.area.bottom() - 1, shown.area.x), "on the bottom row");
    let doc = &app.docs()[&table_key()];
    let rows = doc.rows(doc.rendered().unwrap());
    assert!(!rows.iter().any(|row| matches!(row, Row::Bar { .. })), "no bar under the last line");

    // The wheel over a row scrolls the table sideways.
    mouse(&mut app, MouseEventKind::ScrollRight, (shown.area.x + 3, shown.area.y + 2));
    assert_eq!(app.docs()[&table_key()].block_hscroll.get(&0), Some(&4));

    // At the end the notice shows above the bar.
    app.documents_mut().get_mut(&table_key()).unwrap().set_scroll(Presentation::Preview, usize::MAX);
    let screen = draw(&mut app);
    let lines: Vec<&str> = screen.lines().collect();
    let notice = usize::from(shown.area.bottom()) - 2;
    assert!(lines[notice].contains("ing 1,000 of 1,001 rows"), "{screen}");
    assert_eq!(bar(&app).map(|bar| bar.track.y), Some(shown.area.bottom() - 1));
}

/// Spec 023, Data files 5: past 16 MiB a table is not laid out; the
/// fallback says it is too large to format.
#[test]
fn a_table_past_the_limit_shows_the_fallback_too_large_to_format() {
    let mut app = app();
    opened(&mut app, TABLE_PATH, "a,b\n1,2\n");
    app.invoke(Cmd::ShowPreview, target(&app, TABLE_PATH));
    settle(&mut app);
    let big = format!("a\n{}\n", "x".repeat(crate::tui::data::FORMAT_LIMIT));
    app.documents_mut()
        .get_mut(&table_key())
        .unwrap()
        .edit(|buffer| {
            buffer.replace_all(&big);
            true
        })
        .unwrap();
    settle(&mut app);
    let shown = draw(&mut app);
    let line = shown.lines().find(|line| line.contains("Too large to format: 16,777,219 bytes")).expect("the fallback");
    assert!(line.contains("[ Source ]"), "{line}");
}

/// What the daemon is asked to make for the views, by request.
fn views(effects: &[Effect]) -> Vec<(u64, Location, Option<scryne_protocol::types::Digest>, crate::tui::fetch::View)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Link(0, Command::Files(FileCommand::View { request, file, known, what })) => {
                Some((*request, file.clone(), *known, *what))
            }
            _ => None,
        })
        .collect()
}

fn viewed(app: &mut App, request: u64, outcome: Result<crate::tui::fetch::Viewed, crate::tui::fetch::Unviewed>) {
    app.apply(Message { workspace: 0, generation: 0, update: Update::Viewed { request, outcome } });
}

/// A binary file's version, as `file.stat` gives one.
fn binary_version(revision: &str, length: u64) -> FileVersion {
    let mut version = version(revision, revision);
    version.length = scryne_protocol::types::U64(length);
    version
}

fn archive_entry(path: &str, kind: &str, length: u64) -> scryne_protocol::methods::ArchiveEntry {
    serde_json::from_value(serde_json::json!({
        "segments": path.split('/').map(|name| serde_json::json!({"encoding": "utf8", "value": name})).collect::<Vec<_>>(),
        "kind": kind, "length": length.to_string(), "modifiedAt": "2026-12-19T10:30:02.000Z",
    }))
    .unwrap()
}

fn archive_listing(revision: &str, paths: &[(&str, &str, u64)], truncated: bool) -> scryne_client::files::Listing {
    let items: Vec<_> = paths.iter().map(|(path, kind, length)| archive_entry(path, kind, *length)).collect();
    let page = serde_json::from_value(serde_json::json!({
        "version": binary_version(revision, 18_734), "items": items, "nextCursor": null,
        "snapshotId": "s1", "total": paths.len(), "truncated": truncated,
    }))
    .unwrap();
    scryne_client::files::Listing::new(page)
}

const ARCHIVE_PATH: &str = "/s/atlas/dist/site.zip";

/// Spec 023, Archives: an archive opens in Preview as a tree of its
/// entries, folders first, with size and date columns; the daemon lists it
/// and the file is never read; folders fold; entries do not open; a
/// truncated listing says so; a changed revision lists it again.
#[test]
fn an_archive_previews_as_a_tree_the_daemon_lists_and_is_never_read() {
    use crate::tui::fetch::{View, Viewed};
    use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};
    let mut app = app();
    open(&mut app, ARCHIVE_PATH, "p1");
    assert_eq!(app.presentation_of(&file(ARCHIVE_PATH)), Presentation::Preview, "it opens in Preview");
    let effects = settle(&mut app);
    assert!(reads(&effects).is_empty(), "never read: {effects:?}");
    let [(request, location, None, View::Archive)] = &views(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(segments(location), ["dist", "site.zip"]);
    assert!(effects.contains(&Effect::Link(0, Command::Files(FileCommand::Watch(location.clone())))), "watched");
    assert!(draw(&mut app).contains("Reading…"));
    let entries = [
        ("site/index.html", "file", 5120),
        ("README.md", "file", 300),
        ("site/assets/logo.png", "file", 13_312),
        ("site", "directory", 0),
    ];
    viewed(&mut app, *request, Ok(Viewed::Archive(archive_listing("z1", &entries, false))));
    assert!(views(&settle(&mut app)).is_empty(), "listed once");
    let shown = draw(&mut app);
    let row =
        |name: &str| shown.lines().position(|line| line.contains(name)).unwrap_or_else(|| panic!("{name}: {shown}"));
    assert!(row("site") < row("assets") && row("assets") < row("logo.png"), "{shown}");
    assert!(row("logo.png") < row("index.html") && row("index.html") < row("README.md"), "folders first: {shown}");
    let index = shown.lines().nth(row("index.html")).unwrap();
    assert!(index.contains("5 KiB  2026-12-19 10:30"), "size and date columns: {index}");
    assert!(shown.contains("read only · entries do not open here"), "{shown}");
    let facts = app.document_facts(&("alpha".into(), ARCHIVE_PATH.into()), Presentation::Preview);
    assert_eq!(facts[0].1, "Archive");
    assert!(shown.contains("Enter or a click on a marker folds"), "{shown}");
    // No Source: the archive is binary, and only the daemon reads it.
    let tab = tab_of(&app, ARCHIVE_PATH).unwrap();
    assert_eq!(app.switch_unavailable(tab, Presentation::Source).as_deref(), Some("binary file"));
    assert_eq!(app.check(Cmd::FindInDocument, &target(&app, ARCHIVE_PATH)), Ok(()));
    assert!(app.check(Cmd::GoToLine, &target(&app, ARCHIVE_PATH)).is_err());

    // A click on a folder's marker folds it; a click on an entry opens nothing.
    let marker = navigator_marker(&app, true);
    let (x, y) = cell_at(&mut app, &format!("{marker}site"));
    let (fx, fy) = cell_at(&mut app, "index.html");
    let tabs = app.panels().tabs.len();
    let effects = app.mouse(crossterm::event::MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: fx,
        row: fy,
        modifiers: KeyModifiers::NONE,
    });
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (fx, fy));
    assert!(views(&effects).is_empty() && reads(&effects).is_empty(), "an entry does not open: {effects:?}");
    assert_eq!(app.panels().tabs.len(), tabs, "no tab opened");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y));
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (x, y));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(!shown.contains("index.html") && shown.contains("README.md"), "folded: {shown}");
    // Enter on its line unfolds it.
    press_with(&mut app, KeyCode::Enter, KeyModifiers::NONE);
    settle(&mut app);
    assert!(draw(&mut app).contains("index.html"), "unfolded");

    // Following file: a change lists it again once due, naming the digest
    // it has; an unchanged archive is not listed again.
    let start = app.now();
    let changed = |app: &mut App| {
        let update = Update::File { file: location.clone(), news: FileNews::Changed };
        app.apply(Message { workspace: 0, generation: 0, update });
    };
    changed(&mut app);
    app.set_now(start + Duration::from_secs(2));
    let effects = settle(&mut app);
    let [(request, _, Some(known), View::Archive)] = views(&effects)[..] else { panic!("{effects:?}") };
    assert_eq!(known, binary_version("z1", 0).sha256);
    viewed(&mut app, request, Ok(Viewed::Same(binary_version("z1", 18_734))));
    assert!(draw(&mut app).contains("index.html"));
    // A changed revision's listing replaces it; a cut-short one says so.
    changed(&mut app);
    app.set_now(start + Duration::from_secs(30));
    let [(request, ..)] = views(&settle(&mut app))[..] else { panic!("listed again") };
    let entries = [("CHANGELOG.md", "file", 10), ("NEWS.md", "file", 20)];
    viewed(&mut app, request, Ok(Viewed::Archive(archive_listing("z2", &entries, true))));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("CHANGELOG.md") && !shown.contains("index.html"), "{shown}");
    assert!(shown.contains("Showing the first 2 entries · the archive holds more"), "{shown}");
}

/// The navigator's open or closed folder mark.
fn navigator_marker(app: &App, open: bool) -> String {
    crate::tui::navigator::folder_mark(app.glyphs(), open)
}

const PDF_PATH: &str = "/s/atlas/docs/manual.pdf";

/// Spec 023, PDF and media 1 and Fallbacks 1: a PDF's first page through
/// the picture path at the view's pixel size, then its details; a terminal
/// drawing no images notes the half blocks; another view size asks again.
#[test]
fn a_pdf_previews_its_first_page_then_its_details_and_a_new_size_asks_again() {
    use crate::tui::fetch::{Previewed, View, Viewed};
    use scryne_protocol::methods::PreviewDetails;
    let mut app = coloured();
    open(&mut app, PDF_PATH, "p1");
    let effects = settle(&mut app);
    assert!(reads(&effects).is_empty(), "never read: {effects:?}");
    let [(request, _, None, View::Preview { width, height })] = views(&effects)[..] else { panic!("{effects:?}") };
    // The pixels the view's cells take in the terminal's font, less the
    // details block and the note.
    let view = app.shown_documents().into_iter().find(|view| view.key.1 == PDF_PATH).unwrap();
    let font = app.graphics().font_size();
    let rows = crate::tui::media::picture_rows(view.area.height, true);
    assert_eq!(
        (width, height),
        (u32::from(view.area.width) * u32::from(font.width), u32::from(rows) * u32::from(font.height))
    );
    let details = PreviewDetails { pages: Some(2), ..PreviewDetails::default() };
    let previewed = Previewed { details, image: Some(CHECKER.to_vec()) };
    viewed(&mut app, request, Ok(Viewed::Preview(binary_version("p1", 650), previewed)));
    assert!(views(&settle(&mut app)).is_empty(), "made once at this size");
    let shown = draw(&mut app);
    let note = shown.lines().position(|line| line.contains("This terminal draws no images")).expect(&shown);
    let picture = shown.lines().position(|line| line.contains('▀')).expect("half blocks");
    let pages = shown.lines().position(|line| line.contains("2 pages · 650 B")).expect(&shown);
    assert!(note < picture && picture < pages, "the note, the page, then its details:\n{shown}");
    assert!(shown.lines().nth(note).unwrap().contains("[ Open in default app ]"), "{shown}");
    assert!(!shown.contains("[ Source ]") && shown.contains(" PDF "), "{shown}");
    let buf = buffer(&mut app);
    let x = shown.lines().nth(pages).unwrap().find("2 pages").unwrap();
    let cell = &buf[(u16::try_from(x).unwrap(), u16::try_from(pages).unwrap())];
    assert_eq!(Some(cell.fg), app.styles().of(style::Role::TextMuted).fg, "details in text.muted");
    // Hovering the note names it whole.
    let reason = fallback_part(&app, crate::tui::fallback::Part::Reason).unwrap();
    assert_eq!(
        app.hit_at(reason.x + 3, reason.y).and_then(|hit| hit.name(&app)).as_deref(),
        Some(crate::tui::fallback::Reason::NoImages.text().as_str())
    );

    // A smaller view asks for the size it now takes, the cache's key.
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let effects = app.reconcile();
    let [(_, _, None, View::Preview { width: smaller, .. })] = views(&effects)[..] else { panic!("{effects:?}") };
    assert!(smaller < width, "{smaller} < {width}");

    // Graphics off: no picture, why, then the details.
    let mut app = app_with_pdf();
    app.invoke(Cmd::ToggleGraphics, target(&app, PDF_PATH));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains("The image is not shown: inline graphics are off"), "{shown}");
    assert!(shown.contains("2 pages") && !shown.contains('▀'), "{shown}");
}

/// A PDF opened and its preview made.
fn app_with_pdf() -> App {
    use crate::tui::fetch::{Previewed, Viewed};
    use scryne_protocol::methods::PreviewDetails;
    let mut app = app();
    open(&mut app, PDF_PATH, "p1");
    let [(request, ..)] = views(&settle(&mut app))[..] else { panic!("one view") };
    let details = PreviewDetails { pages: Some(2), ..PreviewDetails::default() };
    let previewed = Previewed { details, image: Some(CHECKER.to_vec()) };
    viewed(&mut app, request, Ok(Viewed::Preview(binary_version("p1", 650), previewed)));
    settle(&mut app);
    app
}

/// Spec 023, PDF and media 1: a video's frame with its duration,
/// resolution and codec; audio's details only, with its tags.
#[test]
fn a_video_shows_its_frame_and_details_and_audio_its_details_only() {
    use crate::tui::fetch::{Previewed, View, Viewed};
    use scryne_protocol::methods::PreviewDetails;
    use scryne_protocol::types::U64;
    let mut app = app();
    open(&mut app, "/s/atlas/media/clip.mp4", "p1");
    let [(request, _, None, View::Preview { .. })] = views(&settle(&mut app))[..] else { panic!("one view") };
    let details = PreviewDetails {
        duration_ms: Some(U64(2000)),
        width: Some(64),
        height: Some(48),
        codec: Some("mpeg4".into()),
        ..PreviewDetails::default()
    };
    let previewed = Previewed { details, image: Some(CHECKER.to_vec()) };
    viewed(&mut app, request, Ok(Viewed::Preview(binary_version("v1", 3_000), previewed)));
    settle(&mut app);
    let shown = draw(&mut app);
    assert!(shown.contains('▀') && shown.contains("0:02 · 64×48 · mpeg4 · 2 KiB"), "{shown}");

    open(&mut app, "/s/atlas/media/tone.flac", "p1");
    let [(request, _, None, View::Preview { .. })] = views(&settle(&mut app))[..] else { panic!("one view") };
    let details = PreviewDetails {
        duration_ms: Some(U64(1500)),
        codec: Some("flac".into()),
        tags: Some(BTreeMap::from([("artist".into(), "Scryne".into()), ("title".into(), "A tone".into())])),
        ..PreviewDetails::default()
    };
    viewed(&mut app, request, Ok(Viewed::Preview(binary_version("a1", 26_418), Previewed { details, image: None })));
    settle(&mut app);
    let shown = draw(&mut app);
    for line in ["0:02 · flac · 25 KiB", "artist: Scryne", "title: A tone"] {
        assert!(shown.contains(line), "{line}: {shown}");
    }
    assert!(!shown.contains('▀') && !shown.contains("draws no images"), "no picture: {shown}");
    assert!(shown.contains(" Audio "), "{shown}");
    // Audio asks once whatever the view's size.
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    assert_eq!(views(&app.reconcile()).len(), 0);
}

/// Spec 023, PDF and media 2 and Fallbacks 1: a tool missing on the
/// workspace's host draws the fallback naming it; a read error draws its
/// own.
#[test]
fn a_missing_tool_draws_the_fallback_naming_it_and_a_read_error_its_reason() {
    use crate::tui::fetch::Unviewed;
    let mut app = app();
    open(&mut app, PDF_PATH, "p1");
    let [(request, ..)] = views(&settle(&mut app))[..] else { panic!("one view") };
    viewed(&mut app, request, Err(Unviewed::Missing("pdftoppm".into())));
    settle(&mut app);
    let shown = draw(&mut app);
    let line = shown.lines().find(|line| line.contains("Needs pdftoppm, which alpha's host")).expect(&shown);
    assert!(line.contains("[ Open in default app ]") && !line.contains("[ Source ]"), "{line}");
    let reason = fallback_part(&app, crate::tui::fallback::Part::Reason).unwrap();
    assert_eq!(
        app.hit_at(reason.x + 3, reason.y).and_then(|hit| hit.name(&app)).as_deref(),
        Some("Needs pdftoppm, which alpha's host does not have: install it there"),
        "the tool and where to install it, whole on hover"
    );
    assert!(views(&settle(&mut app)).is_empty(), "not asked again until something changes");

    open(&mut app, ARCHIVE_PATH, "p1");
    let [(request, ..)] = views(&settle(&mut app))[..] else { panic!("one view") };
    viewed(&mut app, request, Err(Unviewed::Failed("Not an archive of a known format".into())));
    settle(&mut app);
    assert!(draw(&mut app).contains("It could not be read: Not an archive of a known format"));
}
