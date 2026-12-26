//! The keys of lists, quotes and checkboxes in Edit (024 Editing 1 to 4 and
//! 7): Enter, Tab and Shift+Tab, a click on a checkbox and Space, and lines
//! added and deleted in every kind of block, each undone in one step.

use crossterm::event::{KeyCode, MouseButton, MouseEventKind};

use super::super::super::markdown::Kind;
use super::edit::{CTRL, SHIFT, cell_at, click, cursor, edit, go, key, on, press, selected, text_now, typed, view};
use super::*;

/// Edit with the cursor at the `^` of a text.
fn at(marked: &str) -> App {
    let (before, after) = marked.split_once('^').expect("a cursor");
    let mut app = edit(&format!("{before}{after}"));
    let doc = app.documents_mut().get_mut(&key()).unwrap();
    doc.buffer.as_mut().unwrap().set_cursor(before.len());
    doc.placed = true;
    app
}

/// The text with `^` at the cursor.
fn shown(app: &App) -> String {
    let mut text = text_now(app);
    text.insert(cursor(app), '^');
    text
}

/// Presses a key in each text and compares what is made of it; then one
/// undo gives the text as it was, and with CRLF line breaks the same comes.
fn each(code: KeyCode, cases: &[(&str, &str)]) {
    for (was, is) in cases {
        for crlf in [false, true] {
            let ended = |text: &str| if crlf { text.replace('\n', "\r\n") } else { text.to_string() };
            if crlf && !was.contains('\n') {
                continue;
            }
            let (was, is) = (ended(was), ended(is));
            let mut app = at(&was);
            press(&mut app, code);
            assert_eq!(shown(&app), is, "{code:?} in {was:?}");
            draw(&mut app);
            assert!(app.cursor().is_some(), "{code:?} in {was:?}: the cursor is in view");
            if was.replace('^', "") != is.replace('^', "") {
                press_with(&mut app, KeyCode::Char('z'), CTRL);
            }
            assert_eq!(text_now(&app), was.replace('^', ""), "{code:?} in {was:?}, undone");
        }
    }
}

#[test]
fn enter_in_a_list_item_starts_the_next_with_its_bullet_number_or_an_unchecked_box() {
    each(
        KeyCode::Enter,
        &[
            ("- one^\n- two\n", "- one\n- ^\n- two\n"),
            ("* one^", "* one\n* ^"),
            ("+ one^\n", "+ one\n+ ^\n"),
            ("-   one^\n", "-   one\n-   ^\n"),
            // Split, the rest to the new item.
            ("- on^e\n- two\n", "- on\n- ^e\n- two\n"),
            ("- ^one\n", "- \n- ^one\n"),
            // The next number, those after it as written.
            ("7. one^\n8. two\n", "7. one\n8. ^\n8. two\n"),
            ("1. one\n1. two^\n", "1. one\n1. two\n2. ^\n"),
            ("9) nine^\n", "9) nine\n10) ^\n"),
            ("08. eight^\n", "08. eight\n09. ^\n"),
            // Checkboxes.
            ("- [ ] one^\n", "- [ ] one\n- [ ] ^\n"),
            ("- [x] one^\n- [x] two\n", "- [x] one\n- [ ] ^\n- [x] two\n"),
            ("3. [X] one^\n", "3. [X] one\n4. [ ] ^\n"),
            // Nested, in a quote, on one line with another, and over lines.
            ("- a\n  - b^\n- c\n", "- a\n  - b\n  - ^\n- c\n"),
            ("- a^\n  - b\n", "- a\n- ^\n  - b\n"),
            ("1. a\n   - b^\n", "1. a\n   - b\n   - ^\n"),
            ("- a\n\t- b^\n", "- a\n\t- b\n\t- ^\n"),
            ("> - a^\n", "> - a\n> - ^\n"),
            (">\t- a^\n", ">\t- a\n>\t- ^\n"),
            ("> said\n> 1. a^\n", "> said\n> 1. a\n> 2. ^\n"),
            ("- - a^\n", "- - a\n  - ^\n"),
            ("- a\n  more^\n- b\n", "- a\n  more\n- ^\n- b\n"),
            ("- # Head^\n", "- # Head\n- ^\n"),
        ],
    );
}

#[test]
fn enter_on_an_empty_item_ends_the_list() {
    each(
        KeyCode::Enter,
        &[
            // What is typed next is no part of the item before.
            ("- a\n- ^\n", "- a\n\n^\n"),
            ("- a\n- ^", "- a\n\n^"),
            ("- a\n\n- ^\n\nEnd.\n", "- a\n\n^\n\nEnd.\n"),
            ("- ^\n", "^\n"),
            ("- a\n\t- b\n\t- ^\n", "- a\n\t- b\n- ^\n"),
            // Read as a heading's line until it has text, it is an item.
            ("- a\n  - ^\n", "- a\n- ^\n"),
            ("- a\n\t- ^\n- b\n", "- a\n- ^\n- b\n"),
            ("1. a\n2. ^\n", "1. a\n\n^\n"),
            ("- [ ] a\n- [ ] ^\n", "- [ ] a\n\n^\n"),
            ("- [ ] a\n- [ ]^\n", "- [ ] a\n\n^\n"),
            ("> - a\n> - ^\n", "> - a\n>\n> ^\n"),
            // A list in an item: the next item of the one around it.
            ("- a\n  - b\n  - ^\n", "- a\n  - b\n- ^\n"),
            ("3. [x] a\n   - b\n   - ^\n", "3. [x] a\n   - b\n4. [ ] ^\n"),
            ("> - a\n>   - b\n>   - ^\n", "> - a\n>   - b\n> - ^\n"),
        ],
    );
    // Enter until nothing is left of the lists.
    let mut app = at("- a\n  - b^\n");
    for is in ["- a\n  - b\n  - ^\n", "- a\n  - b\n- ^\n", "- a\n  - b\n\n^\n"] {
        press(&mut app, KeyCode::Enter);
        assert_eq!(shown(&app), is);
    }
}

#[test]
fn enter_in_a_quote_continues_its_marks() {
    each(
        KeyCode::Enter,
        &[
            ("> said^\n\nEnd.\n", "> said\n> ^\n\nEnd.\n"),
            ("> sa^id\n> more\n", "> sa\n> ^id\n> more\n"),
            ("> ^\n", "> \n> ^\n"),
            ("> a\n>^\n> b\n", "> a\n>\n> ^\n> b\n"),
            ("> a\n>\n> > b^\n", "> a\n>\n> > b\n> > ^\n"),
            // A line that goes on without the mark is in the quote too.
            ("> a\nlazy^\n", "> a\nlazy\n> ^\n"),
            ("1. a\n\n   > b^\n", "1. a\n\n   > b\n   > ^\n"),
            ("- > a^\n", "- > a\n  > ^\n"),
            ("> - a\n>\n>   b^\n", "> - a\n>\n>   b\n>   ^\n"),
            ("> # Head^\n", "> # Head\n> ^\n"),
        ],
    );
}

/// Pastes into each text, whose selection is from `^` to `$` where it has
/// one, in an LF and a CRLF file and as terminals send it; then one undo
/// gives the text as it was.
fn pastes(cases: &[(&str, &str, &str)]) {
    for (was, pasted, is) in cases {
        for (newline, sent) in [("\n", "\n"), ("\n", "\r"), ("\r\n", "\r\n"), ("\r\n", "\r")] {
            if newline == "\r\n" && !was.contains('\n') {
                continue;
            }
            let ended = |text: &str| text.replace('\n', newline);
            let end = ended(was).replace('^', "").find('$');
            let mut app = at(&ended(was).replace('$', ""));
            if let Some(end) = end {
                let doc = app.documents_mut().get_mut(&key()).unwrap();
                let start = ended(was).find('^').unwrap();
                doc.buffer.as_mut().unwrap().select(start..end);
            }
            app.paste(&pasted.replace('\n', sent));
            assert_eq!(shown(&app), ended(is), "{pasted:?} into {was:?}");
            draw(&mut app);
            assert!(app.cursor().is_some(), "{pasted:?} into {was:?}: the cursor is in view");
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            assert_eq!(text_now(&app), ended(was).replace(['^', '$'], ""), "{pasted:?} into {was:?}, undone");
        }
    }
}

/// Editing 7: each line pasted into a quote goes on with its marks.
#[test]
fn lines_pasted_into_a_quote_continue_its_marks() {
    pastes(&[
        ("> ^\n\nEnd.\n", "one\ntwo", "> one\n> two^\n\nEnd.\n"),
        ("> sa^id\n> more\n", "one\n\ntwo", "> saone\n> \n> two^id\n> more\n"),
        ("> said^", "\none\n", "> said\n> one\n> ^"),
        (">^\n", "one\ntwo", ">one\n> two^\n"),
        // One line is only itself.
        ("> sa^id\n", "one", "> saone^id\n"),
        // The quote of an answer in a list item, and a quote in a quote.
        (
            "1. Why?\n\n   > Decision: ^\n\n2. How?\n",
            "one\n\ntwo",
            "1. Why?\n\n   > Decision: one\n   > \n   > two^\n\n2. How?\n",
        ),
        ("- > a^\n", "\nb", "- > a\n  > b^\n"),
        ("> a\n>\n> > b^\n", "\nc\nd", "> a\n>\n> > b\n> > c\n> > d^\n"),
        ("> a^\n>\n> > b\n", "\nc", "> a\n> c^\n>\n> > b\n"),
        // On a line that goes on without the mark.
        ("> a\nlazy^\n", "\nb", "> a\nlazy\n> b^\n"),
        // Lists and quotes pasted stay what they are, one level deeper.
        ("> ^\n", "- a\n  - b\n", "> - a\n>   - b\n> ^\n"),
        ("> ^\n", "> a\n> b", "> > a\n> > b^\n"),
        // The marks are the quote's: an item in it takes in no other line.
        ("> - a^\n> - c\n", "\n- b", "> - a\n> - b^\n> - c\n"),
        // Code is not read as a list, and stays in its block.
        ("> ```\n> - a^\n> ```\n", "\n- b\n  c", "> ```\n> - a\n> - b\n>   c^\n> ```\n"),
        ("> ```\n>   ^x\n> ```\n", "a\nb\n", "> ```\n>   a\n> b\n> ^x\n> ```\n"),
        ("> ```\n> ^  x\n> ```\n", "a\nb\n", "> ```\n> a\n> b\n> ^  x\n> ```\n"),
        ("> - ```\n>   a^\n>   ```\n", "\nb\n\nc", "> - ```\n>   a\n>   b\n>   \n>   c^\n>   ```\n"),
        // Selected text in the quote is replaced.
        ("> a^b\n> c$d\n", "1\n2", "> a1\n> 2^d\n"),
    ]);
}

/// Where the marks themselves are replaced, or the place is not in the
/// quote, what is pasted is source as it is; a selection that starts in the
/// quote is replaced there, wherever it ends.
#[test]
fn a_paste_over_a_quotes_marks_or_outside_it_is_as_it_was_copied() {
    pastes(&[
        ("^> a\n> b\n", "> x\n> y\n", "> x\n> y\n^> a\n> b\n"),
        ("> a\n^> b\n$> c\n", "> x\n> y\n", "> a\n> x\n> y\n^> c\n"),
        ("O^ne.\n\n> a$b\n", "x\ny", "Ox\ny^b\n"),
        ("> a^b\n\nE$nd.\n", "x\ny", "> ax\n> y^nd.\n"),
        ("One.^\n\n> a\n", "\nx", "One.\nx^\n\n> a\n"),
        ("- a^\n", "\nb", "- a\nb^\n"),
        ("```\n> a^\n```\n", "\nb", "```\n> a\nb^\n```\n"),
    ]);
    // In Source it is the text pasted.
    let mut app = at("> a^\n");
    app.invoke(Cmd::ShowSource, target(&app, "/s/atlas/plan.md"));
    app.paste("\nb");
    assert_eq!(text_now(&app), "> a\nb\n");
}

/// A cell of a table in a quote takes a paste on its one line; one over
/// more than the cell is of source, in the quote.
#[test]
fn a_paste_in_a_quotes_table_keeps_to_the_cell_or_the_quote() {
    pastes(&[
        ("> | a | b |\n> |---|---|\n> | 1^ | 2 |\n", "x\ny", "> | a | b |\n> |---|---|\n> | 1x y^ | 2 |\n"),
        (
            "> | a | b |\n> |---|---|\n> ^| 1 | 2 |$\n",
            "| 3 | 4 |\n| 5 | 6 |",
            "> | a | b |\n> |---|---|\n> | 3 | 4 |\n> | 5 | 6 |^\n",
        ),
    ]);
}

/// Enter in the blanks a code line of a quote starts with goes on with the
/// quote's marks, as further in the line.
#[test]
fn enter_in_the_indentation_of_quoted_code_stays_in_the_quote() {
    each(
        KeyCode::Enter,
        &[
            ("> ```\n> ^  x\n> ```\n", "> ```\n> \n> ^  x\n> ```\n"),
            ("> ```\n>  ^ x\n> ```\n", "> ```\n>  \n>  ^ x\n> ```\n"),
            ("> ```\n>^   x\n> ```\n", "> ```\n>\n>^   x\n> ```\n"),
            ("> > ```\n> > ^  x\n> > ```\n", "> > ```\n> > \n> > ^  x\n> > ```\n"),
            ("- > ```\n  > ^  x\n  > ```\n", "- > ```\n  > \n  > ^  x\n  > ```\n"),
            // Among or before the marks a line is added as in Source.
            ("> ```\n^>   x\n> ```\n", "> ```\n\n^>   x\n> ```\n"),
            // Code in no quote.
            ("```\n ^ x\n```\n", "```\n \n ^ x\n```\n"),
        ],
    );
}

/// The block decides what Enter and Tab do, not the characters a line
/// starts with.
#[test]
fn enter_and_tab_are_plain_where_no_list_or_quote_is() {
    each(
        KeyCode::Enter,
        &[
            ("- a\n\n  ```\n  - x^\n  ```\n", "- a\n\n  ```\n  - x\n  ^\n  ```\n"),
            ("- ```\n  - x^\n  ```\n", "- ```\n  - x\n  ^\n  ```\n"),
            ("- ```sh^\n  x\n  ```\n", "- ```sh\n  ^\n  x\n  ```\n"),
            ("```\n- x^\n> y\n```\n", "```\n- x\n^\n> y\n```\n"),
            ("```\n> x^\n```\n", "```\n> x\n^\n```\n"),
            // Code in a quote stays in it.
            ("> ```\n>   - x^\n> ```\n", "> ```\n>   - x\n>   ^\n> ```\n"),
            ("a\n\n    - x^\n", "a\n\n    - x\n    ^\n"),
            ("---\n- x^\n---\n", "---\n- x\n^\n---\n"),
            ("<div>\n- x^\n</div>\n", "<div>\n- x\n^\n</div>\n"),
            ("One^ two.\n", "One\n^ two.\n"),
            ("Head\n- ^\n", "Head\n- \n^\n"),
            ("# Head^\n", "# Head\n^\n"),
            // A later paragraph of an item, and before an item's mark.
            ("7. Why?\n\n   Because.^\n\n8. b\n", "7. Why?\n\n   Because.\n   ^\n\n8. b\n"),
            ("^- a\n", "\n^- a\n"),
            ("- a\n^- b\n", "- a\n\n^- b\n"),
            ("^> a\n", "\n^> a\n"),
        ],
    );
    each(
        KeyCode::Tab,
        &[
            ("- a\n\n  ```\n  - x^\n  ```\n", "- a\n\n  ```\n  - x\t^\n  ```\n"),
            ("One^ two.\n", "One\t^ two.\n"),
            ("- z\n- a\n\n  More.^\n", "- z\n- a\n\n  More.\t^\n"),
            ("- z\n- a\n\n  > b^\n", "- z\n- a\n\n  > b\t^\n"),
        ],
    );
    // A selection is replaced, an empty item's too, as one step.
    let mut app = at("- one^ two\n- three\n");
    for _ in 0..4 {
        press_with(&mut app, KeyCode::Right, SHIFT);
    }
    press(&mut app, KeyCode::Enter);
    assert_eq!(shown(&app), "- one\n- ^\n- three\n");
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    assert_eq!((text_now(&app).as_str(), selected(&app).as_deref()), ("- one two\n- three\n", Some(" two")));
}

#[test]
fn tab_and_shift_tab_indent_and_outdent_an_item_with_what_is_in_it() {
    each(
        KeyCode::Tab,
        &[
            ("- a\n- b^\n- c\n", "- a\n  - b^\n- c\n"),
            ("- a\n- ^\n", "- a\n  - ^\n"),
            ("- a\n^- b\n", "- a\n^  - b\n"),
            ("- a\n- [ ] b^\n", "- a\n  - [ ] b^\n"),
            // As far as the text of the item above; only its own number is
            // written anew, as a list right below text starts at 1.
            ("1. a\n2. b^\n3. c\n", "1. a\n   1. b^\n3. c\n"),
            ("10. a\n11. b^\n", "10. a\n    1. b^\n"),
            // Beside the items that one has.
            ("- a\n    - s\n- b^\n", "- a\n    - s\n    - b^\n"),
            // Its other lines and items with it, blank lines as they are.
            ("- a\n- b^\n  more\n\n  - c\n- d\n", "- a\n  - b^\n    more\n\n    - c\n- d\n"),
            ("> - a\n> - b^\n>   - c\n", "> - a\n>   - b^\n>     - c\n"),
            ("- x\n\t- y\n- a\n- b^\n", "- x\n\t- y\n- a\n\t- b^\n"),
            // Nothing to go under.
            ("- a^\n- b\n", "- a^\n- b\n"),
            ("- a\n  - b^\n", "- a\n  - b^\n"),
            ("- a\n  - ^\n", "- a\n  - ^\n"),
        ],
    );
    each(
        KeyCode::BackTab,
        &[
            ("- a\n  - b^\n- c\n", "- a\n- b^\n- c\n"),
            ("1. a\n   - b^\n     - c\n", "1. a\n- b^\n  - c\n"),
            ("- a\n  - ^\n- c\n", "- a\n- ^\n- c\n"),
            ("> - a\n>   - ^\n", "> - a\n> - ^\n"),
            ("- a\n    - b^\n      more\n", "- a\n- b^\n  more\n"),
            ("- a\n\t- b^\n", "- a\n- b^\n"),
            ("> - a\n>   - b^\n", "> - a\n> - b^\n"),
            ("- a\n  - b\n    - c^\n", "- a\n  - b\n  - c^\n"),
            ("  - a^\n", "- a^\n"),
            ("- a^\n", "- a^\n"),
        ],
    );
    let mut app = at("- a^\n");
    press(&mut app, KeyCode::Tab);
    assert!(app.notice().unwrap_or_default().contains("first of its list"), "{:?}", app.notice());
}

/// How many list items are drawn.
fn items(app: &mut App) -> usize {
    draw(app);
    let blocks = &app.docs()[&key()].rendered().unwrap().blocks;
    blocks.iter().filter(|block| matches!(block.kind, Kind::Item | Kind::Task { .. })).count()
}

/// Review I2: Markdown reads a number other than 1 right below text as more
/// of that text, so the number of an item that starts a list there is 1.
/// Shift+Tab gives it the number after the item it comes out of.
#[test]
fn tab_leaves_a_numbered_item_an_item_and_shift_tab_takes_it_out() {
    for (was, under, back) in [
        ("1. a\n2. b^", "1. a\n   1. b^", "1. a\n2. b^"),
        ("1. a\n2. b^\n3. c\n", "1. a\n   1. b^\n3. c\n", "1. a\n2. b^\n3. c\n"),
        ("1. a\n2. ^b\n", "1. a\n   1. ^b\n", "1. a\n2. ^b\n"),
        ("4) a\n5) [ ] b^\n", "4) a\n   1) [ ] b^\n", "4) a\n5) [ ] b^\n"),
        ("08. a\n09. b^\n", "08. a\n    01. b^\n", "08. a\n09. b^\n"),
        ("> 1. a\n> 2. b^\n", "> 1. a\n>    1. b^\n", "> 1. a\n> 2. b^\n"),
        ("1. a\n   more\n2. b^\n", "1. a\n   more\n   1. b^\n", "1. a\n   more\n2. b^\n"),
        // A number with fewer digits: what is in the item stays in it.
        (
            "10. a\n11. b^\n    more\n\n    - c\n\n          code\n",
            "10. a\n    1. b^\n       more\n\n       - c\n\n             code\n",
            "10. a\n11. b^\n    more\n\n    - c\n\n          code\n",
        ),
        // Below a blank line, or beside other items, any number is an item's.
        ("1. a\n\n2. b^\n", "1. a\n\n   2. b^\n", "1. a\n\n2. b^\n"),
        ("1. a\n   1. s\n2. b^\n", "1. a\n   1. s\n   2. b^\n", "1. a\n   1. s\n2. b^\n"),
        ("1. a\n   - s\n2. b^\n", "1. a\n   - s\n   2. b^\n", "1. a\n   - s\n2. b^\n"),
        ("- a\n- b^\n", "- a\n  - b^\n", "- a\n- b^\n"),
    ] {
        each(KeyCode::Tab, &[(was, under)]);
        each(KeyCode::BackTab, &[(under, back)]);
        let mut app = at(was);
        let count = items(&mut app);
        press(&mut app, KeyCode::Tab);
        assert_eq!(items(&mut app), count, "{:?} has as many items", text_now(&app));
        press(&mut app, KeyCode::BackTab);
        assert_eq!((shown(&app).as_str(), items(&mut app)), (back, count));
    }
    // The next item goes on from it, and it is drawn as one.
    let mut app = at("1. a\n2. b^\n");
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    assert_eq!(shown(&app), "1. a\n   1. b\n   2. ^\n");
    press_with(&mut app, KeyCode::Home, CTRL);
    assert_eq!(view(&mut app)[1], "   1. b");
    // Out of a list of another kind a number stays as written.
    each(KeyCode::BackTab, &[("- a\n  1. b^\n", "- a\n1. b^\n"), ("1) a\n   1. b^\n", "1) a\n1. b^\n")]);
    each(KeyCode::BackTab, &[("1. a\n   1. s\n   7. b^\n", "1. a\n   1. s\n7. b^\n")]);
}

/// Review I1: Markdown reads a mark with no text, right below text, as more
/// of that text, or as the line under a heading; the keys of a list know it
/// for the item that Tab made of it.
#[test]
fn an_item_with_no_text_yet_is_one_for_tab_and_enter_whatever_its_bullet() {
    for (first, second, under) in
        [("-", "-", "-"), ("*", "*", "*"), ("+", "+", "+"), ("1.", "2.", "1."), ("1)", "2)", "1)"), ("9.", "10.", "1.")]
    {
        for quote in ["", "> "] {
            let indent = " ".repeat(first.len() + 1);
            let apart = format!("{quote}{first} a\n{quote}{second} ^\n");
            let started = format!("{quote}{first} a\n{quote}{indent}{under} ^\n");
            each(KeyCode::Tab, &[(&apart, &started), (&started, &started)]);
            each(KeyCode::BackTab, &[(&started, &apart)]);
            // Enter makes it the next item of the list around it, as an
            // empty item among others there.
            each(KeyCode::Enter, &[(&started, &apart)]);
            let mut app = at(&apart);
            let count = items(&mut app);
            for code in [KeyCode::Tab, KeyCode::BackTab, KeyCode::Tab] {
                press(&mut app, code);
            }
            typed(&mut app, "b");
            assert_eq!(shown(&app), started.replace('^', "b^"));
            assert_eq!(items(&mut app), count, "with its text it is drawn as an item");
        }
    }
    // Not an item, with text to come or without: a line of the text above.
    each(KeyCode::Enter, &[("1. a\n   2. ^\n", "1. a\n   2. \n2. ^\n"), ("- a\n  *^\n", "- a\n  *\n- ^\n")]);
}

/// Several lines selected indent as in Source, in the file's own style.
#[test]
fn tab_with_several_lines_selected_indents_them_as_in_source() {
    let mut app = at("- a\n  - b\n- ^c\n- d\n");
    press_with(&mut app, KeyCode::Down, SHIFT);
    press(&mut app, KeyCode::Tab);
    assert_eq!(text_now(&app), "- a\n  - b\n  - c\n  - d\n");
    press(&mut app, KeyCode::BackTab);
    assert_eq!(text_now(&app), "- a\n  - b\n- c\n- d\n");
}

const TASKS: &str =
    "# Tasks\n\nBefore.\n\n- [ ] one\n- [x] two\n    - [ ] deep\n\n1. [ ] first\n\n> -   [X] said\n\nAfter.\n";

/// Every cell of a drawn checkbox toggles it, whatever is before it; the
/// cursor, the selection and what is open stay as they are.
#[test]
fn a_click_on_a_checkbox_toggles_it_and_moves_nothing() {
    for (needle, was, is) in [
        ("[ ] one", "- [ ] one", "- [x] one"),
        ("[x] two", "- [x] two", "- [ ] two"),
        ("[ ] deep", "[ ] deep", "[x] deep"),
        ("[ ] first", "1. [ ] first", "1. [x] first"),
        ("[x] said", "[X] said", "[ ] said"),
    ] {
        for column in 0..3 {
            // Only read so far: nothing opens.
            let mut app = edit(TASKS);
            let formatted = view(&mut app);
            let (x, y) = cell_at(&mut app, needle);
            click(&mut app, (x + column, y));
            let now = TASKS.replace(was, is);
            assert_eq!(text_now(&app), now, "{needle}, {column}");
            assert_eq!(app.cursor(), None);
            let shown = view(&mut app);
            let row = usize::from(y - app.shown_documents()[0].area.y);
            assert_eq!(
                [&shown[..row], &shown[row + 1..]].concat(),
                [&formatted[..row], &formatted[row + 1..]].concat()
            );

            // With the cursor and a selection elsewhere.
            go(&mut app, "fore.");
            press_with(&mut app, KeyCode::Right, SHIFT);
            let (at, opened) = (cursor(&app), view(&mut app));
            click(&mut app, (x + column, y));
            assert_eq!(text_now(&app), if was.contains("[X]") { TASKS.replace("[X]", "[x]") } else { TASKS.into() });
            assert_eq!((cursor(&app), selected(&app).as_deref()), (at, Some("f")));
            let shown = view(&mut app);
            assert_eq!([&shown[..row], &shown[row + 1..]].concat(), [&opened[..row], &opened[row + 1..]].concat());
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            assert_eq!(text_now(&app), now, "one step");
        }
        // The cells beside it place the cursor.
        for column in [-1, 3] {
            let mut app = edit(TASKS);
            let (x, y) = cell_at(&mut app, needle);
            click(&mut app, (x.checked_add_signed(column).unwrap(), y));
            assert_eq!(text_now(&app), TASKS, "{needle}, {column}");
            assert!(app.docs()[&key()].placed, "{needle}, {column}");
        }
    }
}

#[test]
fn a_checkbox_on_an_open_line_and_presses_after_the_first_toggle_it() {
    let mut app = at("- [ ] one^\n- [ ] two\n");
    let (x, y) = cell_at(&mut app, "[ ] one");
    assert!(on(&mut app, "[ ] one", style::Role::LineCurrent), "its line is open");
    click(&mut app, (x + 1, y));
    assert_eq!(shown(&app), "- [x] one^\n- [ ] two\n");
    // Twice at once, and a drag that starts there selects nothing.
    for _ in 0..2 {
        mouse_with(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y + 1), false);
        mouse_with(&mut app, MouseEventKind::Up(MouseButton::Left), (x, y + 1), false);
    }
    assert_eq!(shown(&app), "- [x] one^\n- [ ] two\n");
    mouse_with(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y + 1), false);
    mouse_with(&mut app, MouseEventKind::Drag(MouseButton::Left), (x + 5, y + 1), false);
    mouse_with(&mut app, MouseEventKind::Up(MouseButton::Left), (x + 5, y + 1), false);
    assert_eq!((shown(&app).as_str(), selected(&app)), ("- [x] one^\n- [x] two\n", None));
    // With Shift it selects to there, as anywhere.
    mouse_with(&mut app, MouseEventKind::Down(MouseButton::Left), (x, y + 1), true);
    assert_eq!(text_now(&app), "- [x] one\n- [x] two\n");
    assert!(selected(&app).is_some());

    // One that cannot be edited says why.
    let mut app = edit(TASKS);
    app.documents_mut().get_mut(&key()).unwrap().read_only = Some("another client holds the drafts".into());
    let at = cell_at(&mut app, "[ ] one");
    click(&mut app, at);
    assert_eq!(app.notice(), Some("Not edited: another client holds the drafts"));
    assert_eq!(text_now(&app), TASKS);
}

/// The view stays where it is, also with the cursor far out of it, and when
/// the click is undone.
#[test]
fn a_click_on_a_checkbox_scrolls_nothing() {
    let filler =
        |from: usize| (from..from + 60).map(|n| format!("Para {n} of\nmany.\n\n")).collect::<Vec<_>>().concat();
    let text = format!("{}- [ ] here\n\n{}", filler(0), filler(100));
    for place in ["Para 1 of", "Para 150 of"] {
        let mut app = edit(&text);
        let offset = text.find(place).unwrap();
        let doc = app.documents_mut().get_mut(&key()).unwrap();
        doc.buffer.as_mut().unwrap().set_cursor(offset);
        doc.placed = true;
        let row = {
            let doc = &app.docs()[&key()];
            super::super::edit::with_live(doc, |live| live.place(text.find("- [ ]").unwrap()).0).unwrap()
        };
        app.documents_mut().get_mut(&key()).unwrap().set_scroll(Presentation::Preview, row - 5);
        let was = view(&mut app);
        assert_eq!(was[5], "• [ ] here");
        let box_at = cell_at(&mut app, "[ ] here");
        click(&mut app, box_at);
        let mut is = was.clone();
        is[5] = "• [x] here".into();
        assert_eq!(view(&mut app), is, "{place}");
        settle(&mut app);
        assert_eq!(view(&mut app), is, "{place}, laid out whole");
        assert_eq!(cursor(&app), offset);
    }
}

#[test]
fn space_on_a_checkbox_toggles_it_and_types_elsewhere() {
    each(
        KeyCode::Char(' '),
        &[
            ("- ^[ ] one\n", "- ^[x] one\n"),
            ("- [^ ] one\n", "- [^x] one\n"),
            ("- [x^] one\n", "- [ ^] one\n"),
            ("> 1. ^[X] one\n", "> 1. ^[ ] one\n"),
            ("- [ ]^ one\n", "- [ ] ^ one\n"),
            ("^- [ ] one\n", " ^- [ ] one\n"),
            ("- [ ] on^e\n", "- [ ] on ^e\n"),
            ("- ^[a] one\n", "-  ^[a] one\n"),
            ("One ^[ ] two.\n", "One  ^[ ] two.\n"),
            ("```\n- ^[ ] one\n```\n", "```\n-  ^[ ] one\n```\n"),
        ],
    );
    // A checkbox typed by hand, and a selection from one replaced.
    let mut app = at("- a\n^");
    typed(&mut app, "- [ ] new");
    assert_eq!(text_now(&app), "- a\n- [ ] new");
    let mut app = at("- ^[ ] one\n");
    press_with(&mut app, KeyCode::Right, SHIFT);
    typed(&mut app, " ");
    assert_eq!(text_now(&app), "-   ] one\n");
    // In Source it is typed.
    let mut app = at("- ^[ ] one\n- [ ] two\n");
    app.invoke(Cmd::ShowSource, target(&app, "/s/atlas/plan.md"));
    typed(&mut app, " ");
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
    assert_eq!(text_now(&app), "-  [ ] one\n\n- [ ] two\n", "Source types as plain text");
}

/// 024 Editing 1 and acceptance 4: in every kind of block a line is added
/// by Enter and typing, joined by Backspace, and deleted as a selection;
/// each is undone in one step, in an LF and a CRLF file.
#[test]
fn lines_are_added_and_deleted_in_every_kind_of_block() {
    const BLOCKS: &str = "---\ntitle: x\nkind: y\n---\n\n# Head\n\nOne two\nthree four\n\n\n- item a\n- item b\n\n> said it\n> again\n\n```rust\nlet a = 1;\nlet b = 2;\n```\n\n| k | v |\n| - | - |\n| q | r |\n| s | t |\n\n<div>\n<b>x</b>\n</div>\n\n![pic](p.png)\n\n```mermaid\ngraph TD\nA-->B\n```\n\nLast.\n";
    for crlf in [false, true] {
        let ended = |text: &str| if crlf { text.replace('\n', "\r\n") } else { text.to_string() };
        let text = ended(BLOCKS);
        let undone = |app: &mut App, what: &str| {
            press_with(app, KeyCode::Char('z'), CTRL);
            assert_eq!(text_now(app), text, "{what}, undone");
        };
        // Enter before a text, and what it adds.
        for (needle, added) in [
            ("tle: x", "\n"),
            ("ead\n", "\n"),
            ("two\n", "\n"),
            ("em a", "\n- "),
            ("id it", "\n> "),
            ("a = 1", "\n"),
            ("b>x", "\n"),
            ("c](p", "\n"),
            ("ph TD", "\n"),
            ("t.\n", "\n"),
        ] {
            let needle = ended(needle);
            let at = text.find(&needle).unwrap();
            let mut app = edit(&text);
            go(&mut app, &needle);
            press(&mut app, KeyCode::Enter);
            assert_eq!(text_now(&app), format!("{}{}{}", &text[..at], ended(added), &text[at..]), "{needle:?}");
            draw(&mut app);
            undone(&mut app, &needle);
        }
        // Backspace at a line's start joins it to the one above.
        for needle in ["kind: y", "three four", "- item b", "> again", "let b", "<b>x", "A-->B", "Last."] {
            let mut app = edit(&text);
            go(&mut app, needle);
            press(&mut app, KeyCode::Backspace);
            assert_eq!(text_now(&app), text.replace(&format!("{}{needle}", ended("\n")), needle), "{needle}");
            undone(&mut app, needle);
        }
        // A selection of lines deletes them, rows of a table too.
        for (from, to) in [
            ("title: x", "---\n\n"),
            ("# Head", "One two"),
            ("three four", "- item b"),
            ("- item a", "> said"),
            ("> said it", "> again"),
            ("let a", "let b"),
            ("| q | r", "| s | t"),
            ("<b>x", "</div>"),
            ("![pic", "```mermaid"),
            ("A-->B", "Last."),
        ] {
            let (start, end) = (text.find(from).unwrap(), text.find(&ended(to)).unwrap());
            let mut app = edit(&text);
            let doc = app.documents_mut().get_mut(&key()).unwrap();
            doc.buffer.as_mut().unwrap().select(start..end);
            doc.placed = true;
            press(&mut app, KeyCode::Delete);
            assert_eq!(text_now(&app), format!("{}{}", &text[..start], &text[end..]), "{from:?} to {to:?}");
            draw(&mut app);
            undone(&mut app, from);
        }
    }
}
