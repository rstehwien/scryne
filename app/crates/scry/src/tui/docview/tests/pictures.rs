//! Pictures in Edit whose source is open and typed in (024 What opens 5):
//! the picture there stays, and is drawn again once the cursor leaves.

use crossterm::event::KeyCode;

use super::edit::{CTRL, cell_at, click, cursor, edit, key, press, text_now, typed, view};
use super::*;

/// The rows of the view a picture is on.
fn pictured(app: &mut App) -> usize {
    view(app).iter().filter(|row| row.contains(['▀', '▄'])).count()
}

/// The pictures and files asked for since the last time, none of them made.
fn asked(app: &mut App) -> Vec<String> {
    draw(app);
    let effects = app.reconcile();
    let files = reads(&effects).into_iter().map(|(_, location, _)| segments(&location).join("/"));
    let jobs = effects.iter().filter_map(|effect| match effect {
        Effect::Render(job) => match &job.work {
            render::Work::Mermaid { source, .. } => Some(source.clone()),
            render::Work::Image { .. } => Some("image".into()),
            _ => None,
        },
        _ => None,
    });
    files.chain(jobs).collect()
}

const DIAGRAM: &str = "Before.\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\nAfter.\n";

#[test]
fn a_diagram_typed_in_keeps_its_picture_and_is_drawn_again_when_the_cursor_leaves() {
    let mut app = edit(DIAGRAM);
    let before = view(&mut app);
    let rows = pictured(&mut app);
    assert!(rows > 0, "{before:?}");
    let at = cell_at(&mut app, "Before.");
    click(&mut app, at);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::End);
    let open = view(&mut app);
    assert_eq!(open[2..6], ["```mermaid", "flowchart LR", "  A --> B", "```"]);
    assert_eq!(pictured(&mut app), rows, "below its source: {open:?}");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::End);
    for c in " --> C".chars() {
        press(&mut app, KeyCode::Char(c));
        assert_eq!(asked(&mut app), [""; 0], "nothing is drawn while it is typed");
        assert_eq!(pictured(&mut app), rows, "{:?}", view(&mut app));
    }
    // The layout of the whole changes nothing; leaving asks for it once.
    settle(&mut app);
    assert_eq!((asked(&mut app), pictured(&mut app)), (Vec::new(), rows));
    let old = view(&mut app)[6..].to_vec();
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert_eq!(pictured(&mut app), rows, "the old one stays until the new one is there");
    settle(&mut app);
    assert!(pictured(&mut app) > 0 && !view(&mut app).iter().any(|row| row.contains("flowchart")));
    let new: Vec<String> = view(&mut app).into_iter().filter(|row| row.contains(['▀', '▄'])).collect();
    assert_ne!(new, old.into_iter().filter(|row| row.contains(['▀', '▄'])).collect::<Vec<_>>(), "drawn again");
    assert_eq!(text_now(&app), DIAGRAM.replace("--> B", "--> B --> C"));

    // Undone, it is the first again, whose picture is still there.
    while app.docs()[&key()].buffer.as_ref().unwrap().can_undo() {
        press_with(&mut app, KeyCode::Char('z'), CTRL);
    }
    assert_eq!((asked(&mut app), pictured(&mut app)), (Vec::new(), rows));
}

#[test]
fn leaving_a_changed_diagram_asks_for_it_once() {
    let mut app = edit(DIAGRAM);
    let at = cell_at(&mut app, "After.");
    click(&mut app, at);
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::End);
    typed(&mut app, "x");
    assert_eq!(asked(&mut app), [""; 0]);
    let after = text_now(&app).find("After").unwrap();
    while cursor(&app) < after {
        press(&mut app, KeyCode::Right);
    }
    assert_eq!(asked(&mut app), ["flowchart LR\n  A --> Bx\n"]);
    assert_eq!(asked(&mut app), [""; 0], "it is being drawn");
}

/// A diagram that never had a picture says when it gets one.
#[test]
fn a_new_diagram_is_drawn_when_the_cursor_leaves() {
    let mut app = edit("Before.\n\nAfter.\n");
    let at = cell_at(&mut app, "Before.");
    click(&mut app, at);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    for c in "```mermaid\nflowchart LR\nA-->B\n```".chars() {
        press(&mut app, if c == '\n' { KeyCode::Enter } else { KeyCode::Char(c) });
        assert_eq!(asked(&mut app), [""; 0]);
    }
    let rows = view(&mut app);
    assert!(rows.iter().any(|row| row.contains("↳ drawn once the cursor leaves it")), "{rows:?}");
    press(&mut app, KeyCode::Down);
    draw(&mut app);
    settle(&mut app);
    assert!(pictured(&mut app) > 0, "{:?}", view(&mut app));
}

/// An image, in a line and in a table's cell: a path half typed is never
/// read, and the picture stays.
#[test]
fn an_images_path_is_read_when_the_cursor_leaves_its_line_or_its_cell() {
    for (text, around) in [
        ("Before.\n\n![pic](a.png)\n\nAfter.\n", "a.png"),
        ("Before.\n\n| x | y |\n|---|---|\n| ![pic](a.png) | z |\n\nAfter.\n", "a.png"),
    ] {
        let mut app = coloured();
        open(&mut app, "/s/atlas/plan.md", "p1");
        let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("one read") };
        bytes(&mut app, request, text, "rev1");
        let [(request, ..)] = reads(&settle(&mut app))[..] else { panic!("the image is read") };
        answer(&mut app, request, Ok(Fetched::Bytes(version("png", "i1"), CHECKER.to_vec())));
        settle(&mut app);
        let rows = pictured(&mut app);
        assert!(rows > 0);
        super::edit::go(&mut app, around);
        typed(&mut app, "im");
        press(&mut app, KeyCode::Char('/'));
        assert_eq!((asked(&mut app), pictured(&mut app)), (Vec::new(), rows), "{text:?}");
        assert!(view(&mut app).iter().any(|row| row.contains("![pic](im/a.png)")), "{:?}", view(&mut app));
        press(&mut app, KeyCode::End);
        press(&mut app, KeyCode::Right);
        assert_eq!(asked(&mut app), ["im/a.png"], "{text:?}");
        assert_eq!(pictured(&mut app), rows, "until the new one is there");
    }
}

/// A picture made after the cursor was placed below it, as a diagram on a
/// slow machine is, moves no row in view, be it the cursor's or, once that is
/// scrolled away, the text at the top.
#[test]
fn a_picture_that_comes_late_keeps_the_cursors_row_or_the_text_at_the_top() {
    let lines = (1..=80).map(|n| format!("Line {n} here.")).collect::<Vec<_>>().join("\n\n");
    for scrolled in [false, true] {
        let mut app = edit(&format!("{DIAGRAM}\n{lines}"));
        app.documents_mut().get_mut(&key()).unwrap().clear_pictures();
        super::edit::go(&mut app, "Line 30 ");
        draw(&mut app);
        let jobs: Vec<render::Job> = app
            .reconcile()
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Render(job) => Some(*job),
                _ => None,
            })
            .collect();
        assert_eq!(jobs.len(), 1, "the diagram's picture");
        if scrolled {
            let doc = app.documents_mut().get_mut(&key()).unwrap();
            let top = doc.scroll(Presentation::Preview);
            doc.set_scroll(Presentation::Preview, top + 60);
        }
        let before = view(&mut app);
        assert_eq!(app.cursor().is_none(), scrolled);
        for job in jobs {
            let outcome = render::run(job.work, &job.cancel, &Limits::default());
            app.rendered(Done { doc: job.doc, what: job.what, stamp: job.stamp, outcome });
        }
        assert_eq!(view(&mut app), before, "scrolled {scrolled}");
        assert_eq!(app.cursor().is_none(), scrolled);
    }
}
