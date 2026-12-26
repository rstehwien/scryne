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
