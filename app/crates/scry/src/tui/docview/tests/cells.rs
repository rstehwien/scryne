//! A table's cell open in Edit (024 What opens 4): the keys that move
//! between cells, what is typed, pasted and deleted in one, how it is drawn
//! while it grows, and a wide table that follows the cursor.

use crossterm::event::{KeyCode, MouseButton, MouseEventKind};

use super::super::super::markdown::Piece;
use super::edit::{CTRL, SHIFT, cell_at, click, cursor, edit, go, key, on, press, selected, text_now, typed, view};
use super::*;

/// A table with blanks a formatter would tidy, an empty cell, a row shorter
/// than the head and one longer.
const TABLE: &str =
    "Before.\n\n| Name |  Note|\n|:--|--:|\n|  one | *first*  |\n| two ||\n| three |\n| four | 4 | more |\n\nAfter.\n";

/// The text with `^` at the cursor.
fn at(app: &App) -> String {
    let mut text = text_now(app);
    text.insert(cursor(app), '^');
    text
}

/// Checks where the cursor is, by the text around it, on the cell drawn.
fn is_at(app: &mut App, around: &str, after: &str) {
    assert!(at(app).contains(around), "{after}: not at {around:?} in {}", at(app));
    draw(app);
    assert!(app.cursor().is_some(), "{after}: the cursor is in view");
}

#[test]
fn a_cell_opens_where_it_is_drawn_on_line_current_and_the_table_stays() {
    use style::Role::{LineCurrent, Surface};
    let mut app = edit(TABLE);
    let drawn = view(&mut app);
    assert_eq!(drawn[2..8], ["Name  │ Note", "──────┼──────", "one   │ first", "two   │", "three │", "four  │ 4"]);
    let on_first = cell_at(&mut app, "first");
    click(&mut app, on_first);
    let open = view(&mut app);
    assert_eq!(open[2..5], ["Name  │ Note", "──────┼────────", "one   │ *first*"]);
    assert_eq!((&open[..2], &open[5..9]), (&drawn[..2], &drawn[5..9]), "the rest stays");
    assert!(on(&mut app, "*first*", LineCurrent) && on(&mut app, "one", Surface));
    // The rest of the paragraph's rules hold: the character clicked.
    is_at(&mut app, "| *^first*", "a click");
    assert_eq!(app.cursor(), Some((on_first.0 + 1, on_first.1)));
    // The empty cell and the missing one take the cursor where they are.
    for (row, around) in [("two", "| two |^|"), ("three", "| three |^\n")] {
        let (x, y) = cell_at(&mut app, row);
        click(&mut app, (x + 9, y));
        is_at(&mut app, around, row);
        let (x, y) = app.cursor().unwrap();
        assert_eq!(buffer(&mut app)[(x, y)].bg, app.styles().of(LineCurrent).bg.unwrap(), "{row}");
    }
    assert_eq!(text_now(&app), TABLE);
}

/// Tab, Shift+Tab and Enter from the first cell to the last, over the empty
/// cell and the short row; then Left and Right over each cell's edge.
#[test]
fn keys_go_from_cell_to_cell_and_write_nothing() {
    let mut app = edit(TABLE);
    let name = cell_at(&mut app, "Name");
    click(&mut app, name);
    let cells = [
        "Name^ |",
        "Note^|",
        "one^ |",
        "*first*^ ",
        "two^ |",
        "two |^|",
        "three^ |",
        "three |^\n",
        "four^ |",
        "4 | more^ |",
    ];
    for around in &cells[1..] {
        press(&mut app, KeyCode::Tab);
        is_at(&mut app, around, "Tab");
    }
    press(&mut app, KeyCode::Tab);
    is_at(&mut app, cells[9], "Tab in the last cell");
    assert!(app.notice().is_some_and(|notice| notice.contains("Source")), "{:?}", app.notice());
    for around in cells[..9].iter().rev() {
        press(&mut app, KeyCode::BackTab);
        is_at(&mut app, around, "Shift+Tab");
    }
    press(&mut app, KeyCode::BackTab);
    is_at(&mut app, cells[0], "Shift+Tab in the first cell");

    for around in ["one^ |", "two^ |", "three^ |", "four^ |", "four^ |"] {
        press(&mut app, KeyCode::Enter);
        is_at(&mut app, around, "Enter");
    }
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::BackTab);
    is_at(&mut app, "three |^\n", "from the row below a missing cell");

    // By character: the marks of a cell's text, then the next cell's text.
    go(&mut app, "Note");
    press(&mut app, KeyCode::Right);
    is_at(&mut app, "N^ote", "Right");
    press(&mut app, KeyCode::End);
    is_at(&mut app, "Note^|", "End");
    for around in ["^one", "o^ne", "on^e", "one^ ", "| ^*first", "*^first"] {
        press(&mut app, KeyCode::Right);
        is_at(&mut app, around, "Right");
    }
    for around in ["| ^*first", "one^ ", "on^e", "o^ne", "^one", "Note^|"] {
        press(&mut app, KeyCode::Left);
        is_at(&mut app, around, "Left");
    }
    for around in ["|  ^Note", "Name^ ", "^Name"] {
        press_with(&mut app, KeyCode::Left, CTRL);
        is_at(&mut app, around, "Ctrl+Left");
    }
    // Out of the table, and back in at its ends.
    press(&mut app, KeyCode::Left);
    is_at(&mut app, "Before.\n^\n", "Left out of the table");
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    is_at(&mut app, "N^ame", "Right into it");
    go(&mut app, "\nAfter");
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Left);
    is_at(&mut app, "mor^e", "Left into its last cell");
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Right);
    is_at(&mut app, "more |\n^\nAfter", "Right out of it");
    assert_eq!(text_now(&app), TABLE);
}

#[test]
fn up_and_down_keep_to_the_column_of_the_table() {
    let mut app =
        edit("Before this table.\n\n| a | b |\n|---|---|\n| **a long one** | x |\n| q | w |\n\nAfter this table.\n");
    let start = cell_at(&mut app, "this table");
    click(&mut app, (start.0 + 4, start.1));
    // Over the row that opens wider, in the first column all the way.
    for around in ["table.\n^\n", "| a^ |", "|---^|", "**a long on^e**", "| q^ |", "| w |\n^\n", "After this ^table"] {
        press(&mut app, KeyCode::Down);
        is_at(&mut app, around, "Down");
    }
    for around in ["| w |\n^\n", "| q^ |", "**a long on^e**", "|---^|", "| a^ |", "table.\n^\n", "Before this^ table"] {
        press(&mut app, KeyCode::Up);
        is_at(&mut app, around, "Up");
    }
    // Right of where the next column is drawn once the cell closes.
    go(&mut app, "**a long");
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Down);
    is_at(&mut app, "| q^ |", "Down from the end of a wide cell");
    let start = cell_at(&mut app, "this table");
    click(&mut app, (start.0 + 4, start.1));
    press(&mut app, KeyCode::PageDown);
    press(&mut app, KeyCode::PageUp);
    is_at(&mut app, "Before this^ table", "a page down and up");
}

/// Typing, deleting and pasting in the first and the last cell, an empty one
/// and a missing one: only that cell's text changes, and each is undone.
#[test]
fn what_is_typed_stays_in_the_cell_and_the_pipes_and_blanks_as_they_were() {
    for (cell, before, after) in [
        (0, "| Name |", "| Namea\\|b c |"),
        (1, "|  Note|", "|  Notea\\|b c|"),
        (5, "| two ||", "| two |a\\|b c|"),
        (7, "| three |\n", "| three |a\\|b c\n"),
        (9, "| 4 | more |", "| 4 | morea\\|b c |"),
    ] {
        let mut app = edit(TABLE);
        let name = cell_at(&mut app, "Name");
        click(&mut app, name);
        press(&mut app, KeyCode::End);
        for _ in 0..cell {
            press(&mut app, KeyCode::Tab);
        }
        // Delete at the text's end takes nothing.
        press(&mut app, KeyCode::Delete);
        assert_eq!(text_now(&app), TABLE);
        for key in "a|b c".chars() {
            press(&mut app, KeyCode::Char(key));
            draw(&mut app);
            assert!(app.cursor().is_some());
        }
        assert_eq!(text_now(&app), TABLE.replace(before, after), "typed in cell {cell}");
        for _ in 0..30 {
            press(&mut app, KeyCode::Backspace);
        }
        let emptied = text_now(&app);
        assert_eq!(emptied.matches('|').count(), TABLE.matches('|').count(), "{emptied}");
        assert_eq!(emptied.lines().count(), TABLE.lines().count(), "Backspace stops at the cell's start");
        while app.docs()[&key()].buffer.as_ref().unwrap().can_undo() {
            press_with(&mut app, KeyCode::Char('z'), CTRL);
        }
        assert_eq!(text_now(&app), TABLE);
        press(&mut app, KeyCode::End);
        app.paste("x\r\ny|\nz");
        assert_eq!(text_now(&app), TABLE.replace(before, &after.replace("a\\|b c", "x y\\| z")), "pasted in {cell}");
        press_with(&mut app, KeyCode::Char('z'), CTRL);
        assert_eq!(text_now(&app), TABLE, "a paste is one step");
    }
}

/// A selection out of a cell is one of source: deleting it may take pipes,
/// and is one step.
#[test]
fn a_selection_in_a_cell_is_replaced_there_and_one_beyond_it_as_source() {
    let mut app = edit(TABLE);
    let one = cell_at(&mut app, "one");
    click(&mut app, one);
    press_with(&mut app, KeyCode::End, SHIFT);
    assert_eq!(selected(&app).as_deref(), Some("one"));
    press(&mut app, KeyCode::Char('|'));
    assert_eq!(text_now(&app), TABLE.replace("one", "\\|"));
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    is_at(&mut app, "one^", "undone");
    press(&mut app, KeyCode::Home);
    for _ in 0..4 {
        press_with(&mut app, KeyCode::Right, SHIFT);
    }
    assert_eq!(selected(&app).as_deref(), Some("one | "));
    press(&mut app, KeyCode::Backspace);
    assert_eq!(text_now(&app), TABLE.replace("one | ", ""));
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    press_with(&mut app, KeyCode::End, CTRL | SHIFT);
    press(&mut app, KeyCode::Delete);
    assert_eq!(Some(text_now(&app).as_str()), TABLE.split_once("one").map(|(before, _)| before));
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    assert_eq!(text_now(&app), TABLE);
}

/// The column widens with the text, and a table wider than the view then
/// scrolls sideways to keep the cursor in it, and back.
#[test]
fn a_growing_cell_widens_its_column_and_scrolls_the_table_to_the_cursor() {
    let mut app = edit("| a | b |\n|---|---|\n| c | d |\n\nEnd.\n");
    let c = cell_at(&mut app, "c │");
    click(&mut app, c);
    press(&mut app, KeyCode::End);
    typed(&mut app, " **wide**");
    assert_eq!(view(&mut app)[..3], ["a          │ b", "───────────┼──", "c **wide** │ d"]);
    press(&mut app, KeyCode::Tab);
    assert_eq!(view(&mut app)[..3], ["a      │ b", "───────┼──", "c wide │ d"], "formatted once the cursor leaves");
    let width = usize::from(app.shown_documents()[0].area.width);
    for typed in 0..width + 20 {
        press(&mut app, KeyCode::Char('x'));
        draw(&mut app);
        let (x, y) = app.cursor().unwrap_or_else(|| panic!("the cursor is in view after {typed}"));
        assert_eq!(buffer(&mut app)[(x - 1, y)].symbol(), "x", "after {typed}");
    }
    // Clicks land where the table is drawn now.
    let (x, y) = app.cursor().unwrap();
    let was = cursor(&app);
    click(&mut app, (x - 5, y));
    assert_eq!(cursor(&app), was - 5);
    press(&mut app, KeyCode::BackTab);
    press(&mut app, KeyCode::Home);
    assert!(view(&mut app)[2].starts_with("c **wide** │ dxxx"), "{:?}", view(&mut app)[2]);
    // Raw text alone wider than the view: no bar, and back once it closes.
    let mut app = edit(&format!("| a | b |\n|---|---|\n| c | [d]({}) |\n\nEnd.\n", "#".repeat(width)));
    let d = cell_at(&mut app, "d");
    let shown = view(&mut app);
    click(&mut app, d);
    press(&mut app, KeyCode::End);
    draw(&mut app);
    assert!(app.cursor().is_some());
    let area = app.shown_documents()[0].area;
    assert!(app.cursor().unwrap().0 < area.right());
    let end = cell_at(&mut app, "End.");
    click(&mut app, end);
    assert_eq!(view(&mut app)[..3], shown[..3]);
}

/// A table in the middle of a document stays on its rows of the view while a
/// cell is typed in, in a row whose source is many times the view's width.
#[test]
fn typing_in_a_cell_moves_no_row() {
    let (long, filler) = ("word ".repeat(200), "Filler.\n\n".repeat(60));
    let table = format!("| a | b |\n|---|---|\n| q | {long} |\n| e | f |\n");
    let mut app = edit(&format!("{filler}{table}\n{filler}"));
    go(&mut app, "q |");
    draw(&mut app);
    // Away from the view's edges, where the row could only be the last one.
    for code in [KeyCode::Down, KeyCode::Up] {
        for _ in 0..10 {
            press(&mut app, code);
            draw(&mut app);
        }
    }
    is_at(&mut app, "| ^q |", "down and up again");
    let q = app.cursor().unwrap();
    assert!((8..30).contains(&q.1), "{q:?}");
    press(&mut app, KeyCode::Tab);
    draw(&mut app);
    assert_eq!(app.cursor().unwrap().1, q.1);
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('x'));
        draw(&mut app);
        assert_eq!(app.cursor().unwrap().1, q.1);
    }
}

/// How many rows are drawn as a table's, and in how many columns.
fn table(app: &mut App) -> (usize, usize) {
    draw(app);
    let rendered = app.docs()[&key()].rendered().unwrap();
    let lines = rendered.pieces.iter().filter_map(|piece| match piece {
        Piece::Line(line) if !line.cells.is_empty() => Some(line.cells.len()),
        _ => None,
    });
    (lines.clone().count(), lines.max().unwrap_or(0))
}

fn ended(text: &str, crlf: bool) -> String {
    if crlf { text.replace('\n', "\r\n") } else { text.to_string() }
}

/// Edit with the cursor at the `^` of a text.
fn with_cursor(marked: &str) -> App {
    let (before, after) = marked.split_once('^').expect("a cursor");
    let mut app = edit(&format!("{before}{after}"));
    let doc = app.documents_mut().get_mut(&key()).unwrap();
    doc.buffer.as_mut().unwrap().set_cursor(before.len());
    doc.placed = true;
    app
}

/// Review I3: a cell emptied where its row has no pipe around it gets the
/// one that keeps it a cell, in the same step, so what is typed next goes
/// into it and the others stay in their columns.
#[test]
fn an_emptied_cell_stays_one_in_a_table_without_outer_pipes() {
    for (was, emptied) in [
        ("a | b\n--|--\nc^ | d\n", "a | b\n--|--\n|^ | d\n"),
        ("a|b\n-|-\nc^|d\n", "a|b\n-|-\n|^|d\n"),
        ("> a | b\n> --|--\n> c^ | d\n", "> a | b\n> --|--\n> |^ | d\n"),
        ("- a | b\n  --|--\n  c^ | d\n", "- a | b\n  --|--\n  |^ | d\n"),
        // The head row, where a cell fewer is no table.
        ("a^ | b\n--|--\nc | d\n", "|^ | b\n--|--\nc | d\n"),
        ("a | b^\n--|--\nc | d\n", "a | ^|\n--|--\nc | d\n"),
        ("| a | b^\n|---|---|\n| c | d |\n", "| a | ^|\n|---|---|\n| c | d |\n"),
        ("> a | b^\n> --|--\n> c | d\n", "> a | ^|\n> --|--\n> c | d\n"),
        // A row with nothing else in it, which would end the table.
        ("a | b\n--|--\nc^\nd | e\n", "a | b\n--|--\n|^|\nd | e\n"),
        ("| a | b |\n|---|---|\n| c^\n| d | e |\n", "| a | b |\n|---|---|\n| ^|\n| d | e |\n"),
        // Those that are cells without.
        ("a | b\n--|--\nc | d^\n", "a | b\n--|--\nc | ^\n"),
        ("| a | b |\n|---|---|\n| c^ | d |\n", "| a | b |\n|---|---|\n| ^ | d |\n"),
    ] {
        for crlf in [false, true] {
            let (was, emptied) = (ended(was, crlf), ended(emptied, crlf));
            let mut app = with_cursor(&was);
            let drawn = table(&mut app);
            press(&mut app, KeyCode::Backspace);
            assert_eq!(at(&app), emptied);
            assert_eq!(table(&mut app), drawn, "{emptied:?} is drawn as the same table");
            typed(&mut app, "xy");
            assert_eq!(at(&app), emptied.replace('^', "xy^"), "typed into it");
            assert_eq!(table(&mut app), drawn);
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            assert_eq!(at(&app), was, "the pipe and the text go in one step");
        }
    }
    // By Delete, by Cut, and by a blank in place of the text.
    let select = || {
        let mut app = with_cursor("a | b\n--|--\n^cc | d\n");
        press_with(&mut app, KeyCode::End, SHIFT);
        assert_eq!(selected(&app).as_deref(), Some("cc"));
        app
    };
    let mut app = select();
    press(&mut app, KeyCode::Delete);
    assert_eq!(at(&app), "a | b\n--|--\n|^ | d\n");
    let mut app = select();
    app.invoke(Cmd::Cut, target(&app, "/s/atlas/plan.md"));
    assert_eq!(at(&app), "a | b\n--|--\n|^ | d\n");
    let mut app = select();
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(at(&app), "a | b\n--|--\n| ^ | d\n");
}

/// Review I4: a paste over a selection that reaches out of a cell is one of
/// source, in the file's own line breaks.
#[test]
fn a_paste_over_rows_has_the_files_line_breaks() {
    for crlf in [false, true] {
        let text = ended("| a | b |\n|---|---|\n| c | d |\n| e | f |\n\nEnd.\n", crlf);
        let pasted = ended("| 1 | 2 |\n| 3 | 4 |\n", crlf);
        // As terminals send a line break.
        for sent in ["\n", "\r", "\r\n"] {
            // A row by a triple click.
            let mut app = edit(&text);
            let c = cell_at(&mut app, "c │");
            for _ in 0..3 {
                mouse_with(&mut app, MouseEventKind::Down(MouseButton::Left), c, false);
                mouse_with(&mut app, MouseEventKind::Up(MouseButton::Left), c, false);
                draw(&mut app);
            }
            assert_eq!(selected(&app), Some(ended("| c | d |\n", crlf)));
            app.paste(&"| 1 | 2 |\n| 3 | 4 |\n".replace('\n', sent));
            assert_eq!(text_now(&app), text.replace(&ended("| c | d |\n", crlf), &pasted), "{sent:?}");
            // Up into the table from below it.
            let mut app = edit(&text);
            go(&mut app, "End.");
            for _ in 0..2 {
                press_with(&mut app, KeyCode::Up, SHIFT);
            }
            let taken = selected(&app).unwrap();
            app.paste(&"x\ny\n".replace('\n', sent));
            assert_eq!(text_now(&app), text.replace(&taken, &ended("x\ny\n", crlf)), "{sent:?} for {taken:?}");
        }
    }
}

/// Review I5: a double click takes a word of the cell, never the pipes
/// around it, however little is between them.
#[test]
fn a_double_click_in_a_cell_selects_no_pipe() {
    let text = "|a long one|b|\n|---|---|\n|one|b|\n||x|\n|**|y|\n| two | z |\n";
    for (row, column, word, typed_in) in [
        // On the word, right of it, on marks beside the pipes, and in a cell
        // with nothing in it.
        (2, 1, "one", "|z|b|"),
        (2, 5, "one", "|z|b|"),
        (3, 2, "", "|z|x|"),
        (4, 0, "**", "|z|y|"),
        (4, 5, "**", "|z|y|"),
        (5, 5, "two", "| z | z |"),
    ] {
        let mut app = edit(text);
        let (x, y) = cell_at(&mut app, "a long one");
        let spot = (x + column, y + row);
        for _ in 0..2 {
            mouse_with(&mut app, MouseEventKind::Down(MouseButton::Left), spot, false);
            mouse_with(&mut app, MouseEventKind::Up(MouseButton::Left), spot, false);
            draw(&mut app);
        }
        assert_eq!(selected(&app).unwrap_or_default(), word, "row {row}, column {column}");
        typed(&mut app, "z");
        assert_eq!(text_now(&app).lines().nth(usize::from(row)), Some(typed_in), "row {row}, column {column}");
    }
    // The third click still takes the line.
    let mut app = edit(text);
    let one = cell_at(&mut app, "one  ");
    for _ in 0..3 {
        mouse_with(&mut app, MouseEventKind::Down(MouseButton::Left), one, false);
        mouse_with(&mut app, MouseEventKind::Up(MouseButton::Left), one, false);
        draw(&mut app);
    }
    assert!(selected(&app).unwrap().ends_with("|b|\n"), "{:?}", selected(&app));
}

/// Review C1: before a click or a key placed the cursor nothing is open; the
/// first key opens the first cell and goes into it.
#[test]
fn the_first_key_in_a_file_that_starts_with_a_table_goes_into_its_first_cell() {
    let text = "| a | b |\n|---|---|\n| c | d |\n";
    for (typed_in, is) in [("x", "| x^a | b |"), ("|", "| \\|^a | b |")] {
        let mut app = edit(text);
        draw(&mut app);
        typed(&mut app, typed_in);
        assert_eq!(at(&app).lines().next(), Some(is), "{typed_in:?}");
    }
    let mut app = edit(text);
    draw(&mut app);
    app.paste("p\nq");
    assert_eq!(at(&app).lines().next(), Some("| p q^a | b |"));
    for (code, is) in [(KeyCode::Tab, "| a | b^ |"), (KeyCode::Enter, "| c^ |"), (KeyCode::Delete, "| ^ | b |")] {
        let mut app = edit(text);
        draw(&mut app);
        press(&mut app, code);
        is_at(&mut app, is, "the first key");
    }
    // A key that types nothing opens nothing.
    let mut app = edit(text);
    press(&mut app, KeyCode::Esc);
    draw(&mut app);
    assert_eq!((text_now(&app).as_str(), app.cursor()), (text, None));
}

/// Review C2: no `\` is left or typed where it would take a pipe, or the
/// line break after the head's last cell, for its own.
#[test]
fn a_backslash_never_breaks_a_cell() {
    let row = "| k\\|m | n |";
    let text = format!("| a | b |\n|---|---|\n{row}\n");
    let select = || {
        let mut app = edit(&text);
        let at = text.find("\\|m").unwrap();
        let doc = app.documents_mut().get_mut(&key()).unwrap();
        doc.buffer.as_mut().unwrap().select(at..at + 1);
        doc.placed = true;
        app
    };
    let mut app = select();
    press(&mut app, KeyCode::Delete);
    assert_eq!(at(&app), text.replace(row, "| k^m | n |"));
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    assert_eq!(text_now(&app), text);
    let mut app = select();
    press(&mut app, KeyCode::Backspace);
    assert_eq!(at(&app), text.replace(row, "| k^m | n |"));
    let mut app = select();
    typed(&mut app, "x");
    assert_eq!(at(&app), text.replace(row, "| kx^m | n |"));

    // At the end of a row with no closing pipe.
    for crlf in [false, true] {
        for (was, is) in [
            ("a | b^\n--|--\nc | d\n", "a | b\\^ \n--|--\nc | d\n"),
            ("> a | b^\n> --|--\n> c | d\n", "> a | b\\^ \n> --|--\n> c | d\n"),
        ] {
            let mut app = with_cursor(&ended(was, crlf));
            let drawn = table(&mut app);
            typed(&mut app, "\\");
            assert_eq!(at(&app), ended(is, crlf));
            assert_eq!(table(&mut app), drawn, "still a table");
            typed(&mut app, "x");
            press(&mut app, KeyCode::Backspace);
            assert_eq!((at(&app), table(&mut app)), (ended(is, crlf), drawn));
        }
        // The `\` left by a deletion.
        let mut app = with_cursor(&ended("a | b\\x^\n--|--\nc | d\n", crlf));
        let drawn = table(&mut app);
        press(&mut app, KeyCode::Backspace);
        assert_eq!((at(&app), table(&mut app)), (ended("a | b\\^ \n--|--\nc | d\n", crlf), drawn));
    }
}
