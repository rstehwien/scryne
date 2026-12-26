//! Add comment here and Reply to comment in Edit (024 Editing 5 to 7):
//! where the quote goes, its label and Tab, what is typed after it, and one
//! undo for it.

use crossterm::event::KeyCode;

use super::edit::{CTRL, cursor, press, selected, typed, view};
use super::*;

const PLAN: &str = "/s/atlas/plan.md";
const QUESTIONS: &str = "/s/atlas/024-questions-01.md";

/// A document open in Edit with the cursor at the `^` of a text.
fn at(path: &str, marked: &str) -> App {
    let (before, after) = marked.split_once('^').expect("a cursor");
    edit_at(path, before, after)
}

/// The same between two parts of a text.
fn edit_at(path: &str, before: &str, after: &str) -> App {
    let mut app = coloured();
    opened(&mut app, path, &format!("{before}{after}"));
    let doc = app.documents_mut().get_mut(&("alpha".to_string(), path.to_string())).unwrap();
    doc.buffer.as_mut().unwrap().set_cursor(before.len());
    doc.placed = true;
    app
}

/// The text with the selection in `«»`, or `^` at the cursor.
fn shown(app: &App, path: &str) -> String {
    let buffer = app.docs()[&("alpha".to_string(), path.to_string())].buffer.as_ref().unwrap();
    let mut text = buffer.text().to_string();
    match buffer.selection() {
        Some(range) => {
            assert_eq!(buffer.cursor(), range.end);
            text.insert(range.end, '»');
            text.insert(range.start, '«');
        }
        None => text.insert(buffer.cursor(), '^'),
    }
    text
}

fn run(app: &mut App, cmd: Cmd, path: &str) {
    app.invoke(cmd, target(app, path));
}

/// Runs a command in each text, in an LF and a CRLF file, and undoes it.
fn each(cmd: Cmd, path: &str, cases: &[(&str, &str)]) {
    for (was, is) in cases {
        for crlf in [false, true] {
            if crlf && !was.contains('\n') {
                continue;
            }
            let ended = |text: &str| if crlf { text.replace('\n', "\r\n") } else { text.to_string() };
            let mut app = at(path, &ended(was));
            run(&mut app, cmd, path);
            assert_eq!(shown(&app, path), ended(is), "in {was:?}");
            assert!(app.overlay().is_none(), "nothing opens over it");
            draw(&mut app);
            assert!(app.cursor().is_some(), "in {was:?}: the cursor is in view");
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            assert_eq!(shown(&app, path), ended(was), "in {was:?}, undone");
        }
    }
}

#[test]
fn a_comment_goes_below_the_cursors_block_and_the_cursor_into_it() {
    each(
        Cmd::AddComment,
        PLAN,
        &[
            ("# He^ad\n\nOne.\n", "# Head\n\n> ^\n\nOne.\n"),
            ("# He^ad\nOne.\n", "# Head\n\n> ^\n\nOne.\n"),
            ("One^\ntwo.\n\nThree.\n", "One\ntwo.\n\n> ^\n\nThree.\n"),
            ("One.^", "One.\n\n> ^"),
            ("One.^\n", "One.\n\n> ^\n"),
            ("```\n^code\n```\n\nEnd.\n", "```\ncode\n```\n\n> ^\n\nEnd.\n"),
            (
                "| a | b |\n|---|---|\n| ^1 | 2 |\n| 3 | 4 |\n\nEnd.\n",
                "| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\n> ^\n\nEnd.\n",
            ),
            // In an item, at its text.
            ("- a^\n- b\n", "- a\n\n  > ^\n\n- b\n"),
            ("- [ ] a^\n", "- [ ] a\n\n  > ^\n"),
            ("10. Why?^\n\n    Because.\n", "10. Why?\n\n    > ^\n\n    Because.\n"),
            ("1. Why?\n\n   Because.^\n\n2. How?\n", "1. Why?\n\n   Because.\n\n   > ^\n\n2. How?\n"),
            ("1. Why?\n\n       co^de\n\n2. How?\n", "1. Why?\n\n       code\n\n   > ^\n\n2. How?\n"),
            // Below a quote, not in it.
            ("> sa^id\n> more\n\nEnd.\n", "> said\n> more\n\n> ^\n\nEnd.\n"),
            (
                "1. Why?\n\n   > a\n   >\n   > - ^b\n\n2. How?\n",
                "1. Why?\n\n   > a\n   >\n   > - b\n\n   > ^\n\n2. How?\n",
            ),
            // On a blank line, below the block above it.
            ("One.\n^\nTwo.\n", "One.\n\n> ^\n\nTwo.\n"),
            ("1. Why?\n^\n2. How?\n", "1. Why?\n\n   > ^\n\n2. How?\n"),
            ("^\nOne.\n", "> ^\n\nOne.\n"),
            ("^", "> ^"),
        ],
    );
}

#[test]
fn a_reply_goes_into_the_quote_one_level_deeper() {
    each(
        Cmd::Reply,
        PLAN,
        &[
            ("> Question: W^hy?\n\nEnd.\n", "> Question: Why?\n>\n> > «Reply: »\n\nEnd.\n"),
            ("> a^\n>\n> > b\n\nEnd.\n", "> a\n>\n> > b\n>\n> > «Reply: »\n\nEnd.\n"),
            ("> a\n>\n> > b^", "> a\n>\n> > b\n> >\n> > > «Reply: »"),
            ("1. Why?\n\n   > a^\n\n2. How?\n", "1. Why?\n\n   > a\n   >\n   > > «Reply: »\n\n2. How?\n"),
            ("> - a^\n", "> - a\n>\n> > «Reply: »\n"),
            ("> a\n>^\n> b\n", "> a\n>\n> b\n>\n> > «Reply: »\n"),
        ],
    );
    let mut app = at(PLAN, "One.^\n\n> a\n");
    run(&mut app, Cmd::Reply, PLAN);
    assert_eq!(shown(&app, PLAN), "One.^\n\n> a\n");
    assert!(app.notice().unwrap_or_default().contains("quoted comment"), "{:?}", app.notice());
}

#[test]
fn a_comments_label_is_decision_in_a_questions_file() {
    each(Cmd::AddComment, QUESTIONS, &[("1. Why?^\n", "1. Why?\n\n   > «Decision: »\n")]);
    each(Cmd::Reply, QUESTIONS, &[("> a^\n", "> a\n>\n> > «Reply: »\n")]);
    // The file's name says it, not its folder's.
    each(Cmd::AddComment, "/s/atlas/Questions.md", &[("Why?^\n", "Why?\n\n> «Decision: »\n")]);
    each(Cmd::AddComment, "/s/atlas/questions/plan.md", &[("Why?^\n", "Why?\n\n> ^\n")]);
}

#[test]
fn tab_changes_the_label_until_text_is_typed_as_one_step() {
    let mut app = at(PLAN, "One.^\n");
    run(&mut app, Cmd::AddComment, PLAN);
    assert!(draw(&mut app).contains("Tab changes the label"), "the status line says so");
    for label in ["«Note: »", "«Question: »", "«Decision: »", "«Reply: »", "^", "«Note: »"] {
        press(&mut app, KeyCode::Tab);
        assert_eq!(shown(&app, PLAN), format!("One.\n\n> {label}\n"));
        draw(&mut app);
    }
    press(&mut app, KeyCode::BackTab);
    assert_eq!(shown(&app, PLAN), "One.\n\n> ^\n");
    press(&mut app, KeyCode::Tab);
    // What is typed goes after the label, in Edit's open line.
    typed(&mut app, "Hi");
    assert_eq!(shown(&app, PLAN), "One.\n\n> Note: Hi^\n");
    assert!(view(&mut app).contains(&"> Note: Hi".to_string()));
    assert!(!draw(&mut app).contains("Tab changes the label"));
    press(&mut app, KeyCode::Enter);
    typed(&mut app, "x");
    press(&mut app, KeyCode::Tab);
    assert_eq!(shown(&app, PLAN), "One.\n\n> Note: Hi\n> x\t^\n", "Tab is a tab again");
    // Undone, and the comment with its label in one step.
    for _ in 0..3 {
        press_with(&mut app, KeyCode::Char('z'), CTRL);
    }
    assert_eq!(shown(&app, PLAN), "One.\n\n> Note: ^\n");
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    assert_eq!(shown(&app, PLAN), "One.^\n");
    press_with(&mut app, KeyCode::Char('y'), CTRL);
    press(&mut app, KeyCode::Tab);
    assert_eq!(shown(&app, PLAN), "One.\n\n> Note: \t^\n", "a comment brought back is text");
}

/// The keys for the label are said whole beside the status line's buttons
/// at 120 columns, and in place of the keys for typing.
#[test]
fn the_status_line_says_whole_that_tab_changes_the_label_at_120_columns() {
    const README: &str = "/s/atlas/README.md";
    let mut app = at(README, "One.^\n");
    run(&mut app, Cmd::AddComment, README);
    let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
    terminal.draw(|frame| app.render(frame)).unwrap();
    let rows = text(terminal.backend().buffer());
    let status = rows.last().unwrap();
    assert!(status.contains("Palette"), "with its buttons: {status}");
    assert!(status.contains("README.md · atlas · alpha (Tab changes the label)"), "{status}");
}

#[test]
fn a_label_stays_when_text_is_pasted_or_the_line_broken_and_goes_by_backspace() {
    let labelled = || {
        let mut app = at(QUESTIONS, "One.^\n");
        run(&mut app, Cmd::AddComment, QUESTIONS);
        app
    };
    let mut app = labelled();
    app.paste("yes");
    assert_eq!(shown(&app, QUESTIONS), "One.\n\n> Decision: yes^\n");
    let mut app = labelled();
    press(&mut app, KeyCode::Enter);
    assert_eq!(shown(&app, QUESTIONS), "One.\n\n> Decision: \n> ^\n");
    let mut app = labelled();
    press(&mut app, KeyCode::Backspace);
    assert_eq!(shown(&app, QUESTIONS), "One.\n\n> ^\n");
    // Moved to its end, the label still changes; off its line it does not.
    let mut app = labelled();
    press(&mut app, KeyCode::Right);
    assert_eq!(shown(&app, QUESTIONS), "One.\n\n> Decision: ^\n");
    press(&mut app, KeyCode::Tab);
    assert_eq!(shown(&app, QUESTIONS), "One.\n\n> «Reply: »\n");
    press_with(&mut app, KeyCode::Home, CTRL);
    press(&mut app, KeyCode::Tab);
    assert_eq!(shown(&app, QUESTIONS), "\t^One.\n\n> Reply: \n");
    // Shown in Source, it is the same text and the same label.
    let mut app = labelled();
    run(&mut app, Cmd::ShowSource, QUESTIONS);
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "ok");
    assert_eq!(shown(&app, QUESTIONS), "One.\n\n> Reply: ok^\n");
    // A selection there was is not lost by the text that comes after it.
    let mut app = at(PLAN, "One^ two.\n");
    press_with(&mut app, KeyCode::End, super::edit::SHIFT);
    run(&mut app, Cmd::AddComment, PLAN);
    assert_eq!(shown(&app, PLAN), "One two.\n\n> ^\n");
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    assert_eq!((selected(&app).as_deref(), cursor(&app)), (Some(" two."), 8));
}

/// Review I6: with no label the quote is empty until something is typed; it
/// is drawn between its blank lines all the same, so nothing moves then, and
/// the text above stays in view.
#[test]
fn a_comment_with_no_label_is_drawn_where_it_is_once_typed_in() {
    let key = ("alpha".to_string(), PLAN.to_string());
    for (was, is) in [
        ("Why?^\n\nEnd.\n", vec!["Why?", "", "> ", "", "End."]),
        ("Why?^\nMore.\n\n\nEnd.\n", vec!["Why? More.", "", "> ", "", "End."]),
        ("# Why?^\nEnd.\n", vec!["Why?", "", "> ", "", "End."]),
        ("- a^\n- b\n", vec!["• a", "  > ", "• b"]),
        ("^\nEnd.\n", vec!["> ", "", "End."]),
    ] {
        for newline in ["\n", "\r\n"] {
            let mut app = at(PLAN, &was.replace('\n', newline));
            draw(&mut app);
            run(&mut app, Cmd::AddComment, PLAN);
            let rows = |app: &mut App| view(app)[..is.len()].to_vec();
            let expected = |quote: &str| is.iter().map(|row| row.replace("> ", quote)).collect::<Vec<_>>();
            assert_eq!(rows(&mut app), expected(">"), "in {was:?}");
            assert_eq!(app.docs()[&key].scroll(Presentation::Preview), 0, "in {was:?}: nothing scrolled");
            typed(&mut app, "x");
            assert_eq!(rows(&mut app), expected("> x"), "in {was:?}");
        }
    }
    // One typed by hand is there too.
    let mut app = at(PLAN, "Why?\n\n^\n\nEnd.\n");
    typed(&mut app, ">");
    assert_eq!(view(&mut app)[..5], ["Why?", "", ">", "", "End."]);
}

/// Review C3: a comment below a block that has no end would be a part of
/// that block; it is refused, and says why.
#[test]
fn a_comment_is_refused_where_a_block_without_an_end_would_take_it_in() {
    for text in [
        "```\ncode^",
        "```\ncode^\n",
        "One.\n\n~~~sh\nco^de\n\nmore\n",
        "```\ncode\n^\n",
        "```mermaid\ngraph^\n",
        "<!-- no^te\n\nmore\n",
        "<script>\nx^\n",
        "- a\n\n  ```\n  code^\n",
    ] {
        for newline in ["\n", "\r\n"] {
            let text = text.replace('\n', newline);
            let mut app = at(PLAN, &text);
            run(&mut app, Cmd::AddComment, PLAN);
            assert_eq!(shown(&app, PLAN), text, "nothing is written");
            let notice = app.notice().unwrap_or_default();
            assert!(notice.contains("no end"), "in {text:?}: {notice:?}");
        }
    }
    let mut app = at(PLAN, "> ```\n> code^\n");
    run(&mut app, Cmd::Reply, PLAN);
    assert_eq!(shown(&app, PLAN), "> ```\n> code^\n");
    assert!(app.notice().unwrap_or_default().contains("no end"), "{:?}", app.notice());
    // Where what is around it ends, so does the block.
    each(
        Cmd::AddComment,
        PLAN,
        &[
            ("> ```\n> code^\n", "> ```\n> code\n\n> ^\n"),
            ("- ```\n  x\n\nOne.^\n", "- ```\n  x\n\nOne.\n\n> ^\n"),
            ("<div>^\nx\n", "<div>\nx\n\n> ^\n"),
            ("<!-- a^ -->\n", "<!-- a -->\n\n> ^\n"),
            ("    code^\n", "    code\n\n> ^\n"),
        ],
    );
}

/// Review C4: below a paragraph of a footnote's definition the comment is in
/// the definition, which goes on after it.
#[test]
fn a_comment_in_a_footnotes_definition_leaves_it_whole() {
    // The cursor is at `‸`, as a footnote's mark has a `^`.
    let marked = |app: &App| {
        let buffer = app.docs()[&("alpha".to_string(), PLAN.to_string())].buffer.as_ref().unwrap();
        let mut text = buffer.text().to_string();
        text.insert(buffer.cursor(), '‸');
        text
    };
    let commented = |was: &str| {
        let (before, after) = was.split_once('‸').expect("a cursor");
        let mut app = edit_at(PLAN, before, after);
        run(&mut app, Cmd::AddComment, PLAN);
        app
    };
    for (was, is) in [
        ("A[^n].\n\n[^n]: note‸\n\n    more\n", "A[^n].\n\n[^n]: note\n\n    > ‸\n\n    more\n"),
        ("[^n]: note\n\n    more‸\n\nEnd.\n", "[^n]: note\n\n    more\n\n    > ‸\n\nEnd.\n"),
        ("[^n]: note\n‸\n    more\n", "[^n]: note\n\n    > ‸\n\n    more\n"),
        ("[^n]: a\n\n    > sa‸id\n\n    b\n", "[^n]: a\n\n    > said\n\n    > ‸\n\n    b\n"),
        ("[^n]: a\n\n    - b‸\n\n    c\n", "[^n]: a\n\n    - b\n\n      > ‸\n\n    c\n"),
        ("- x\n\n  [^n]: a‸\n\n      b\n", "- x\n\n  [^n]: a\n\n      > ‸\n\n      b\n"),
        // Below a quote with a footnote in it, and after a footnote.
        ("> [^n]: a‸\n\nEnd.\n", "> [^n]: a\n\n> ‸\n\nEnd.\n"),
        ("[^n]: a\n\nEnd.‸\n", "[^n]: a\n\nEnd.\n\n> ‸\n"),
    ] {
        for newline in ["\n", "\r\n"] {
            let (was, is) = (was.replace('\n', newline), is.replace('\n', newline));
            let mut app = commented(&was);
            assert_eq!(marked(&app), is, "in {was:?}");
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            assert_eq!(marked(&app), was, "in {was:?}, undone");
        }
    }
    // What follows is drawn as it was, not as code.
    let mut app = commented("[^n]: note‸\n\n    more\n");
    typed(&mut app, "x");
    let blocks = &app.docs()[&("alpha".to_string(), PLAN.to_string())].rendered().unwrap().blocks;
    assert!(
        !blocks.iter().any(|block| matches!(block.kind, super::super::super::markdown::Kind::Code(_))),
        "{blocks:?}"
    );
}
