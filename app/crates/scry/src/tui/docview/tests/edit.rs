//! Edit, a Markdown file's view (024 The Edit view, Moving and
//! scrolling): what is open and on what, the cursor from keys and clicks,
//! the row it keeps, selection, copy and Find, the switch of views, and
//! files that cannot be edited.

use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEventKind};

use super::*;
use crate::tui::app::Overlay;

const PATH: &str = "/s/atlas/plan.md";
pub(super) const NONE: KeyModifiers = KeyModifiers::NONE;
pub(super) const SHIFT: KeyModifiers = KeyModifiers::SHIFT;
pub(super) const CTRL: KeyModifiers = KeyModifiers::CONTROL;

pub(super) fn key() -> DocKey {
    ("alpha".into(), PATH.into())
}

pub(super) fn edit(text: &str) -> App {
    let mut app = coloured();
    opened(&mut app, PATH, text);
    app
}

pub(super) fn cursor(app: &App) -> usize {
    app.docs()[&key()].buffer.as_ref().expect("a text").cursor()
}

pub(super) fn text_now(app: &App) -> String {
    app.docs()[&key()].text().unwrap().to_string()
}

pub(super) fn selected(app: &App) -> Option<String> {
    let buffer = app.docs()[&key()].buffer.as_ref()?;
    buffer.selection().map(|range| buffer.text()[range].to_string())
}

fn top(app: &App) -> usize {
    app.docs()[&key()].scroll(Presentation::Preview)
}

pub(super) fn press(app: &mut App, code: KeyCode) {
    press_with(app, code, NONE);
}

pub(super) fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

/// A click where nothing was clicked a moment ago.
pub(super) fn click(app: &mut App, at: (u16, u16)) {
    let later = app.now() + Duration::from_secs(2);
    app.set_now(later);
    mouse_with(app, MouseEventKind::Down(MouseButton::Left), at, false);
    mouse_with(app, MouseEventKind::Up(MouseButton::Left), at, false);
}

/// Puts the cursor at the first `needle` of the source, by a key's motion.
pub(super) fn go(app: &mut App, needle: &str) {
    let at = text_now(app).find(needle).unwrap_or_else(|| panic!("no {needle:?}"));
    press_with(app, KeyCode::Home, CTRL);
    for _ in 0..text_now(app).len() {
        if cursor(app) < at {
            press(app, KeyCode::Right);
        }
    }
    assert_eq!(cursor(app), at);
}

fn copy(app: &mut App, id: &str) -> Option<String> {
    let cmd = Cmd::by_id(id).unwrap_or_else(|| panic!("no command {id}"));
    let effects = app.invoke(cmd, target(app, PATH));
    effects.into_iter().find_map(|effect| match effect {
        Effect::Host(super::super::super::host::Action::Copy { text, .. }) => Some(text),
        _ => None,
    })
}

/// The cell of the view where a text is first drawn.
pub(super) fn cell_at(app: &mut App, needle: &str) -> (u16, u16) {
    let drawn = buffer(app);
    let area = app.shown_documents()[0].area;
    let found = (area.y..area.bottom()).find_map(|y| {
        let mut row = String::new();
        let mut cells = Vec::new();
        let mut x = area.x;
        while x < area.right() {
            let symbol = drawn[(x, y)].symbol();
            cells.push((row.len(), x));
            row.push_str(symbol);
            // The second cell of a wide character is a blank of its own.
            x += u16::try_from(crate::tui::glyphs::width(symbol)).unwrap().max(1);
        }
        let at = row.find(needle)?;
        cells.iter().find(|(byte, _)| *byte == at).map(|(_, x)| (*x, y))
    });
    found.unwrap_or_else(|| panic!("no {needle:?} in {}", text(&drawn).join("\n")))
}

/// The view's rows as drawn, from its left edge, below its header.
pub(super) fn view(app: &mut App) -> Vec<String> {
    draw(app);
    let area = app.shown_documents().into_iter().find(|shown| shown.key == key()).expect("shown").area;
    let drawn = buffer(app);
    (area.y..area.bottom())
        .map(|y| {
            let row: String = (area.x..area.right()).map(|x| drawn[(x, y)].symbol()).collect();
            row.trim_end().to_string()
        })
        .collect()
}

/// Whether the cell where `needle` is drawn is on a role's background.
pub(super) fn on(app: &mut App, needle: &str, role: style::Role) -> bool {
    let at = cell_at(app, needle);
    buffer(app)[at].bg == app.styles().of(role).bg.unwrap()
}

/// A text that goes on past the end of the view, so that it is scrolled.
fn longer(text: &str) -> String {
    format!("{text}{}", "\nFiller.\n".repeat(40))
}

const MIXED: &str = "# Notes\n\nSome **bold** text and\na [link](x.md) here.\n\n- [ ] one\n- two\n\n```rust\nlet a = 1;\n```\n\nLast.\n";

#[test]
fn a_markdown_file_opens_in_edit_and_other_files_keep_source_preview_and_diff() {
    let mut app = edit(MIXED);
    let shown = draw(&mut app);
    assert!(shown.contains("┃  ◉ Edit │ ≡ Source │ ± Diff    Following file"), "{shown}");
    assert!(!shown.contains("Preview"), "{shown}");
    assert_eq!(app.presentation_of(&file(PATH)), Presentation::Preview, "the name it is saved under");
    // The switch, the commands and the hover name it.
    let source = segment(&app, Presentation::Source);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (source.x + 2, source.y));
    let edit = segment(&app, Presentation::Preview);
    mouse(&mut app, MouseEventKind::Moved, (edit.x + 2, edit.y));
    assert!(draw(&mut app).contains("Click: show Edit"));
    let show = Cmd::by_id("doc.edit").expect("Edit has a command");
    assert_eq!(show.meta().label, "Edit");
    app.invoke(show, target(&app, PATH));
    assert_eq!(app.presentation_of(&file(PATH)), Presentation::Preview);
    let refused = app.check(Cmd::ShowPreview, &target(&app, PATH)).unwrap_err();
    assert!(refused.contains("Edit"), "{refused}");

    opened(&mut app, "/s/atlas/data.json", "{}\n");
    let shown = draw(&mut app);
    assert!(shown.contains("≡ Source │ ◉ Preview │ ± Diff"), "{shown}");
    assert!(app.check(show, &target(&app, "/s/atlas/data.json")).is_err());
    assert_eq!(app.check(Cmd::ShowPreview, &target(&app, "/s/atlas/data.json")), Ok(()));
}

#[test]
fn nothing_is_open_until_a_key_or_a_click_places_the_cursor() {
    let mut app = edit(MIXED);
    let formatted = view(&mut app);
    assert_eq!(formatted[..4], ["Notes", "", "Some bold text and a link (x.md) here.", ""]);
    let (x, y) = cell_at(&mut app, "Last.");
    // Focus, the wheel and a search that finds nothing open nothing.
    app.focus_group("projects");
    app.focus_group("documents");
    mouse(&mut app, MouseEventKind::ScrollDown, (x, y));
    mouse(&mut app, MouseEventKind::ScrollUp, (x, y));
    press_with(&mut app, KeyCode::Char('f'), CTRL);
    typed(&mut app, "zebra");
    press(&mut app, KeyCode::Esc);
    assert_eq!(view(&mut app), formatted);
    assert_eq!(app.cursor(), None, "no cursor is shown before it is placed");

    // A key.
    press_with(&mut app, KeyCode::Home, CTRL);
    assert_eq!(view(&mut app)[..3], ["# Notes", "", "Some bold text and a link (x.md) here."]);
    assert!(app.cursor().is_some());
    // A click, in a document only read before; nothing is written by any of it.
    let mut app = edit(MIXED);
    let at = cell_at(&mut app, "two");
    click(&mut app, at);
    assert!(view(&mut app).contains(&"- two".to_string()));
    assert_eq!((text_now(&app).as_str(), app.docs()[&key()].state), (MIXED, State::Following));
}

#[test]
fn the_cursors_line_is_on_line_current_and_a_block_on_its_own_background() {
    use style::Role::{LineCurrent, Surface};
    let mut app = edit(MIXED);
    // A paragraph opens whole, the cursor's line of it marked.
    go(&mut app, "a [link]");
    let rows = view(&mut app);
    assert_eq!(rows[2..4], ["Some **bold** text and", "a [link](x.md) here."]);
    assert!(on(&mut app, "a [link]", LineCurrent) && on(&mut app, "Some **bold**", Surface));
    let (x, y) = app.cursor().unwrap();
    assert_eq!((x, y), cell_at(&mut app, "a [link]"));
    let area = app.shown_documents()[0].area;
    assert_eq!(buffer(&mut app)[(area.right() - 1, y)].bg, app.styles().of(LineCurrent).bg.unwrap(), "the row whole");
    // A blank line, and a code block with its fences.
    press(&mut app, KeyCode::Down);
    let (x, y) = app.cursor().unwrap();
    assert_eq!(buffer(&mut app)[(x, y)].bg, app.styles().of(LineCurrent).bg.unwrap());
    go(&mut app, "let a");
    let rows = view(&mut app);
    let fence = rows.iter().position(|row| row == "```rust").expect("the fence");
    assert_eq!(rows[fence..fence + 3], ["```rust", "let a = 1;", "```"]);
    assert!(on(&mut app, "let a", Surface) && on(&mut app, "```rust", Surface));
    // Highlighted as in Source.
    let open = cell_at(&mut app, "let a");
    let open = buffer(&mut app)[open].fg;
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    let source = cell_at(&mut app, "let a");
    assert_eq!(open, buffer(&mut app)[source].fg);
}

/// Acceptance 3: a click on each kind of text puts the cursor on the
/// character clicked, which stays on the row clicked when its line opens.
#[test]
fn a_click_puts_the_cursor_on_the_character_clicked() {
    let text = "# A *title* 語 tail\n\nOne **bold** `code` word, 語語 wide,\na [link](x.md) &amp; more\nof one paragraph.\n\n- item **one** end\n  1. nested here\n- [ ] a task\n\n> quoted ~~gone~~ said\n\n| Head | 語 two |\n| --- | --- |\n| cell | `x` y |\n\n```rust\nlet\ttab = 語;\n```\n\n<div>html</div>\n\nLast words.\n";
    let text = &longer(text);
    // What is drawn, and the bytes of the source it is.
    let kinds = [
        ("title", "title"),
        ("tail", "tail"),
        ("bold", "bold"),
        ("code", "code"),
        ("wide", "wide"),
        ("link", "link"),
        ("x.md", "x.md"),
        ("more", "more"),
        ("paragraph.", "paragraph."),
        ("one end", "one** end"),
        ("end", "end"),
        ("nested", "nested"),
        ("task", "task"),
        ("gone", "gone"),
        ("said", "said"),
        ("Head", "Head"),
        ("two", "two"),
        ("cell", "cell"),
        ("y ", "y |"),
        ("tab", "tab"),
        ("html", "html"),
        ("Last", "Last"),
    ];
    for (drawn, written) in kinds {
        for into in 0..2 {
            let mut app = edit(text);
            let (x, y) = cell_at(&mut app, drawn);
            let at = (x + into, y);
            click(&mut app, at);
            let offset = text.find(written).unwrap() + usize::from(into);
            assert_eq!(cursor(&app), offset, "{drawn:?} + {into}");
            draw(&mut app);
            assert_eq!(app.cursor().map(|(_, y)| y), Some(y), "{drawn:?}: on the row clicked");
            // The same place again, now in what is open.
            let at = app.cursor().unwrap();
            click(&mut app, at);
            assert_eq!(cursor(&app), offset, "{drawn:?} + {into}, open");
        }
    }
    // A wide character by either of its cells; right of a line, its end.
    let mut app = edit(text);
    let (x, y) = cell_at(&mut app, "wide");
    for (column, bytes) in [(x - 5, 0), (x - 4, 0), (x - 3, 3), (x - 2, 3)] {
        let mut app = edit(text);
        click(&mut app, (column, y));
        assert_eq!(cursor(&app), text.find("語語").unwrap() + bytes, "{column}");
    }
    let (_, y) = cell_at(&mut app, "said");
    let right = app.shown_documents()[0].area.right();
    click(&mut app, (right - 1, y));
    assert_eq!(cursor(&app), text.find(" said").unwrap() + 5);
}

#[test]
fn clicks_and_drags_select_the_source_and_open_the_moving_ends_line() {
    let (down, drag, up) = (
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    );
    let mut app = edit(&longer(MIXED));
    // A double-click where opening the line moves the word away.
    let at = cell_at(&mut app, "link (x.md)");
    let now = app.now() + Duration::from_secs(2);
    app.set_now(now);
    mouse_with(&mut app, down, at, false);
    draw(&mut app);
    mouse_with(&mut app, down, at, false);
    assert_eq!(selected(&app).as_deref(), Some("link"));
    // The third selects the line with its break, and it stays the open one.
    draw(&mut app);
    mouse_with(&mut app, down, at, false);
    mouse_with(&mut app, up, at, false);
    assert_eq!(selected(&app).as_deref(), Some("a [link](x.md) here.\n"));
    assert!(view(&mut app).contains(&"a [link](x.md) here.".to_string()));

    // A drag from the paragraph to the list: only the list's line is open.
    let at = cell_at(&mut app, "**bold**");
    click(&mut app, (at.0 + 2, at.1));
    let two = cell_at(&mut app, "two");
    mouse_with(&mut app, down, (at.0 + 2, at.1), false);
    draw(&mut app);
    let two = (two.0 + 1, cell_at(&mut app, "two").1);
    mouse_with(&mut app, drag, two, false);
    draw(&mut app);
    assert_eq!(app.cursor().map(|(_, y)| y), Some(two.1), "the row under the pointer stays");
    let range = selected(&app).unwrap();
    assert!(range.starts_with("bold** text and\na [link]") && range.ends_with("\n- t"), "{range:?}");
    let rows = view(&mut app);
    assert!(rows.contains(&"Some bold text and a link (x.md) here.".to_string()), "{rows:?}");
    assert!(rows.contains(&"- two".to_string()), "{rows:?}");
    mouse_with(&mut app, up, two, false);

    // Shift+click, back up.
    let one = cell_at(&mut app, "Notes");
    mouse_with(&mut app, down, one, true);
    assert!(selected(&app).unwrap().starts_with("Notes\n\nSome **"), "{:?}", selected(&app));
    assert_eq!(view(&mut app)[0], "# Notes");
}

#[test]
fn the_selection_and_the_matches_are_drawn_on_open_and_formatted_rows() {
    use style::Role::{LineCurrent, SearchMatch, Selection, Surface};
    let mut app = edit(MIXED);
    go(&mut app, "bold**");
    press_with(&mut app, KeyCode::End, CTRL | SHIFT);
    press_with(&mut app, KeyCode::Up, SHIFT);
    // The paragraph is formatted again, from `bold` on selected.
    assert!(on(&mut app, "bold text", Selection) && on(&mut app, "link (x.md)", Selection));
    assert!(on(&mut app, "Some bold", Surface) && on(&mut app, "let a", Selection));
    // The moving end's line, open: before it selected, after it not.
    assert!(on(&mut app, "Last.", LineCurrent) || !on(&mut app, "Last.", Selection));
    let (x, y) = cell_at(&mut app, "bold text");
    assert_eq!(buffer(&mut app)[(x - 1, y)].bg, app.styles().of(Surface).bg.unwrap());

    press_with(&mut app, KeyCode::Home, CTRL);
    press_with(&mut app, KeyCode::Char('f'), CTRL);
    typed(&mut app, "o");
    // `Notes` holds the current match; the rest are marked where formatted.
    assert!(draw(&mut app).contains("1 of 5"), "{}", draw(&mut app));
    assert!(on(&mut app, "ome bold", SearchMatch) && on(&mut app, "old text", SearchMatch));
    assert!(on(&mut app, "one", SearchMatch) && !on(&mut app, "ne ", SearchMatch));
}

/// Moving and scrolling 1: Right and Left move by source character through
/// what is open, so each mark of it can be reached.
#[test]
fn right_and_left_stop_at_every_character_of_the_source() {
    let mut app = edit(MIXED);
    press_with(&mut app, KeyCode::Home, CTRL);
    let stops: Vec<usize> = MIXED.char_indices().map(|(at, _)| at).chain([MIXED.len()]).collect();
    for (code, stops) in [(KeyCode::Right, stops.clone()), (KeyCode::Left, stops.into_iter().rev().collect())] {
        for (n, stop) in stops.iter().enumerate() {
            if n > 0 {
                press(&mut app, code);
            }
            assert_eq!(cursor(&app), *stop, "{code:?}");
            draw(&mut app);
            // On the character itself, a mark or not.
            let (x, y) = app.cursor().expect("in view");
            if let Some(c) = MIXED[*stop..].chars().next().filter(|c| *c != '\n') {
                assert_eq!(buffer(&mut app)[(x, y)].symbol(), c.to_string(), "{code:?} at {stop}");
            }
        }
    }
}

/// Moving and scrolling 1 to 4. Each paragraph is three source lines drawn
/// as one row, so opening and closing one moves what is around it.
#[test]
fn opening_and_closing_keep_the_cursors_row_and_the_text_above_it() {
    let text = (1..=60).map(|n| format!("Para {n} a\nsecond {n}\nthird {n}.")).collect::<Vec<_>>().join("\n\n") + "\n";
    let mut app = edit(&text);
    for _ in 0..8 {
        app.scroll_document(&key(), 5);
    }
    let shown = view(&mut app);
    let row = shown.iter().position(|row| row.starts_with("Para 27 ")).unwrap();
    let at = cell_at(&mut app, "Para 27 a");
    // By a click: the row clicked stays, and the text above it.
    click(&mut app, at);
    let opened = view(&mut app);
    assert_eq!(opened[..row], shown[..row]);
    assert_eq!(opened[row..row + 4], ["Para 27 a", "second 27", "third 27.", ""], "what is below is pushed down");
    assert_eq!(app.cursor(), Some(at));
    // Down through it: one row at a time, then out of it, on to the next.
    let mut y = at.1;
    for wanted in ["second 27", "third 27.", "", "Para 28 a"] {
        press(&mut app, KeyCode::Down);
        let rows = view(&mut app);
        y += 1;
        assert_eq!(app.cursor().unwrap().1, y, "{wanted:?}");
        assert_eq!(rows[row + usize::from(y - at.1)], wanted);
    }
    // Up into one: the text above it does not move, though it opens to more
    // rows than it had.
    press(&mut app, KeyCode::Up);
    let before = view(&mut app);
    let closed = before.iter().position(|row| row.starts_with("Para 27 ")).unwrap();
    press(&mut app, KeyCode::Up);
    let after = view(&mut app);
    assert_eq!(after[..closed], before[..closed]);
    assert_eq!(after[closed..closed + 4], ["Para 27 a", "second 27", "third 27.", ""]);
    // An edit that splits it formats what it leaves behind, above.
    let y = app.cursor().unwrap().1;
    press(&mut app, KeyCode::Home);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    let rows = view(&mut app);
    assert_eq!(app.cursor().unwrap().1, y + 2, "{rows:?}");
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Backspace);
    view(&mut app);
    assert_eq!(app.cursor().unwrap().1, y);
    assert_eq!(text_now(&app), text);
    // A cursor that a motion takes out of view is scrolled to.
    press_with(&mut app, KeyCode::End, CTRL);
    draw(&mut app);
    assert!(app.cursor().is_some() && view(&mut app).iter().any(|row| row.contains("third 60.")));
}

#[test]
fn copy_takes_the_source_and_copy_as_text_the_text_shown() {
    let text = "# Notes\n\nSome **bold** text and\na [link](x.md) here.\n\n- [ ] one\n- two\n\n| a | b |\n| - | - |\n| 1 | `2` |\n\n![alt text](pic.png)\n\nLast.\n";
    let mut app = edit(text);
    assert_eq!(copy(&mut app, "edit.copy-text"), None);
    assert!(app.notice().unwrap().contains("select text first"), "{:?}", app.notice());
    go(&mut app, "bold**");
    press_with(&mut app, KeyCode::End, CTRL | SHIFT);
    assert_eq!(copy(&mut app, "edit.copy").as_deref(), text.find("bold**").map(|at| &text[at..]));
    assert_eq!(
        copy(&mut app, "edit.copy-text").as_deref(),
        Some("bold text and a link (x.md) here.\n\none\ntwo\n\na\tb\n1\t2\n\nalt text\n\nLast.")
    );
    // Part of a word, and one whose marks alone are at the ends.
    go(&mut app, "ome");
    press_with(&mut app, KeyCode::Right, SHIFT);
    press_with(&mut app, KeyCode::Right, SHIFT);
    assert_eq!(copy(&mut app, "edit.copy-text").as_deref(), Some("om"));
    go(&mut app, "**bold");
    for _ in 0..8 {
        press_with(&mut app, KeyCode::Right, SHIFT);
    }
    assert_eq!(copy(&mut app, "edit.copy").as_deref(), Some("**bold**"));
    assert_eq!(copy(&mut app, "edit.copy-text").as_deref(), Some("bold"));
    // The menu, over the selection, which a right-click in it keeps.
    let at = cell_at(&mut app, "bold");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), at);
    let shown = draw(&mut app);
    for entry in ["Cut", "Copy", "Copy as text", "Paste", "Add comment here"] {
        assert!(shown.contains(entry), "{entry}: {shown}");
    }
    press(&mut app, KeyCode::Esc);
    // Cut and paste.
    let effects = app.invoke(Cmd::Cut, target(&app, PATH));
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Host(_))), "{effects:?}");
    assert!(text_now(&app).contains("Some  text"));
    app.paste("*new*");
    assert!(text_now(&app).contains("Some *new* text"));
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    assert!(app.check(Cmd::by_id("edit.copy-text").unwrap(), &target(&app, PATH)).is_err());
}

#[test]
fn find_and_replace_work_on_the_source_and_a_match_not_drawn_opens_its_line() {
    let mut app =
        edit("# Notes\n\nA [link](https://x.test/a) and ![pic](img/hidden.png)\n\n[ref]: https://y.test\n\nLast.\n");
    settle(&mut app);
    press_with(&mut app, KeyCode::Char('f'), CTRL);
    typed(&mut app, "y.test");
    let shown = draw(&mut app);
    assert!(shown.contains("1 of 1") && shown.contains("[ref]: https://y.test"), "{shown}");
    assert_eq!(selected(&app).as_deref(), Some("y.test"));
    press(&mut app, KeyCode::Esc);
    press_with(&mut app, KeyCode::Char('h'), CTRL);
    draw(&mut app);
    assert!(app.docs()[&key()].find.as_ref().is_some_and(|find| find.replacement.is_some()), "{:?}", app.notice());
    typed(&mut app, "z.test");
    press(&mut app, KeyCode::Enter);
    assert!(text_now(&app).contains("[ref]: https://z.test"), "{}", text_now(&app));
}

#[test]
fn switching_views_keeps_the_cursor_and_the_line_at_the_top() {
    let paragraphs: Vec<String> = (1..=80).map(|n| format!("Para **{n}** one\nmore {n}.")).collect();
    let text = format!("# Top\n\n{}\n", paragraphs.join("\n\n\n"));
    for down in [40, 41] {
        // From a paragraph at the top, and from a gap.
        let mut app = edit(&text);
        let at = cell_at(&mut app, "Para 5 ");
        click(&mut app, (at.0 + 5, at.1));
        app.scroll_document(&key(), down);
        let first = view(&mut app).iter().find(|row| row.contains("Para")).unwrap().clone();
        let number: String = first.chars().filter(char::is_ascii_digit).take(2).collect();
        let was = (cursor(&app), top(&app));
        assert_eq!(&text[was.0..=was.0], "5");
        for back in [Cmd::ShowSource, Cmd::ShowDiff] {
            app.invoke(back, target(&app, PATH));
            settle(&mut app);
            if back == Cmd::ShowSource {
                let shown = draw(&mut app);
                let line = shown.lines().find(|line| line.contains("Para **")).unwrap();
                assert!(line.contains(&format!("Para **{number}**")), "{line}");
                assert_eq!(cursor(&app), was.0);
            }
            app.invoke(Cmd::by_id("doc.edit").unwrap(), target(&app, PATH));
            settle(&mut app);
            assert_eq!((cursor(&app), top(&app)), was, "{down}, {back:?}");
        }
        // Scrolled in Source, then Edit by way of Diff.
        app.invoke(Cmd::ShowSource, target(&app, PATH));
        settle(&mut app);
        let line = text.lines().position(|line| line.contains("**60**")).unwrap();
        app.documents_mut().get_mut(&key()).unwrap().show_source_line(line);
        app.invoke(Cmd::ShowDiff, target(&app, PATH));
        settle(&mut app);
        app.invoke(Cmd::by_id("doc.edit").unwrap(), target(&app, PATH));
        settle(&mut app);
        assert_eq!(view(&mut app)[0], "Para 60 one more 60.");
    }
}

/// The Edit view 2: Diff has a top of its own, which it keeps, and coming
/// back from it returns to the one Edit or Source had.
#[test]
fn diff_keeps_its_own_top_and_coming_back_returns_to_that_of_edit_or_source() {
    let text = (1..=80).map(|n| format!("Para **{n}** one\nmore {n}.\n")).collect::<Vec<_>>().join("\n");
    let mut app = edit(&text);
    // A draft, every other paragraph changed, so that Diff is long.
    for n in (2..=80).step_by(2) {
        let doc = app.documents_mut().get_mut(&key()).unwrap();
        let at = doc.text().unwrap().find(&format!("more {n}.")).unwrap();
        doc.edit(|buffer| buffer.replace(at..at, "much ", None).is_some()).unwrap();
    }
    app.invoke(Cmd::ShowDiff, target(&app, PATH));
    settle(&mut app);
    draw(&mut app);
    app.scroll_document(&key(), 7);
    let diff = view(&mut app);
    let diff_top = app.docs()[&key()].scroll(Presentation::Diff);
    assert_eq!(diff_top, 7);
    for shows in ["doc.edit", "doc.source"] {
        app.invoke(Cmd::by_id(shows).unwrap(), target(&app, PATH));
        settle(&mut app);
        draw(&mut app);
        app.scroll_document(&key(), 40);
        let was = view(&mut app);
        assert_ne!(was[0], diff[0], "{shows}");
        app.invoke(Cmd::ShowDiff, target(&app, PATH));
        settle(&mut app);
        assert_eq!(view(&mut app), diff, "{shows}: Diff is where it was left");
        app.scroll_document(&key(), 3);
        draw(&mut app);
        app.scroll_document(&key(), -3);
        app.invoke(Cmd::by_id(shows).unwrap(), target(&app, PATH));
        settle(&mut app);
        assert_eq!(view(&mut app), was, "{shows}: as before Diff");
    }
}

/// The rows Edit draws, those of what is open included.
fn total(app: &App) -> usize {
    super::super::edit::with_live(&app.docs()[&key()], |live| live.total()).expect("laid out")
}

/// Edit with the cursor at the `^` of a text.
fn edit_at(marked: &str) -> App {
    let (before, after) = marked.split_once('^').expect("a cursor");
    let mut app = edit(&format!("{before}{after}"));
    let doc = app.documents_mut().get_mut(&key()).unwrap();
    doc.buffer.as_mut().unwrap().set_cursor(before.len());
    doc.placed = true;
    app
}

/// Moving 3: while all of a document fits, its first row stays at the top,
/// whatever opens, closes or is added, at its end too.
#[test]
fn a_document_that_fits_keeps_its_first_row_at_the_top() {
    let (enter, tab, back_tab) = (KeyCode::Enter, KeyCode::Tab, KeyCode::BackTab);
    for (text, first, keys) in [
        // Review C6: taken out of the inner list, the item gets a gap above.
        ("- a\n  1. b\n  2. c^", "a", vec![back_tab, tab, back_tab]),
        ("- a\n- b\n- c^\n", "a", vec![tab, back_tab, tab]),
        ("Why?\n\nEnd.^", "Why?", vec![enter, enter, enter]),
        ("Why?\n\nEnd.^\n", "Why?", vec![enter, enter, enter]),
        ("Why?^", "Why?", vec![enter, enter, KeyCode::Backspace, KeyCode::Up]),
    ] {
        for newline in ["\n", "\r\n"] {
            let mut app = edit_at(&text.replace('\n', newline));
            draw(&mut app);
            for (n, code) in keys.iter().enumerate() {
                press(&mut app, *code);
                let shown = view(&mut app);
                assert!(shown[0].contains(first), "{text:?}, key {n}: {shown:?}");
                assert_eq!(top(&app), 0, "{text:?}, key {n}");
                assert!(app.cursor().is_some(), "{text:?}, key {n}: the cursor is in view");
            }
        }
    }
    for text in ["Why?\n\nEnd.^", "Why?\n\nEnd.^\n", "Why?^\n", "Why?\n\n> End.^\n"] {
        for (cmd, path) in [(Cmd::AddComment, PATH), (Cmd::Reply, PATH)] {
            if cmd == Cmd::Reply && !text.contains('>') {
                continue;
            }
            let mut app = edit_at(text);
            draw(&mut app);
            app.invoke(cmd, target(&app, path));
            assert_eq!(view(&mut app)[0], "Why?", "{cmd:?} in {text:?}");
            typed(&mut app, "x");
            assert_eq!(view(&mut app)[0], "Why?", "{cmd:?} in {text:?}, typed in");
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            assert_eq!(view(&mut app)[0], "Why?", "{cmd:?} in {text:?}, undone");
            assert_eq!(top(&app), 0);
        }
    }
    // A click on a line that moves as one above it closes.
    let mut app = edit("One\ntwo\nthree\nfour\n\nFive.\n");
    let at = cell_at(&mut app, "two");
    click(&mut app, at);
    let at = cell_at(&mut app, "Five.");
    click(&mut app, at);
    assert_eq!(view(&mut app)[..3], ["One two three four", "", "Five."]);
    assert_eq!(app.cursor(), Some(cell_at(&mut app, "Five.")));
}

/// Moving 3 as a document grows past the view and shrinks back: the cursor
/// is in view throughout, and the first row at the top again once all fits.
#[test]
fn the_cursor_stays_in_view_as_a_document_grows_past_the_view_and_shrinks_back() {
    for text in ["# Top\n\nOne.\n\nEnd.^", "# Top\n\nOne.\n\nEnd.^\n", "# Top\n\nOne.^\n\nTwo\nthree.\n"] {
        let mut app = edit_at(text);
        draw(&mut app);
        let height = usize::from(app.shown_documents()[0].area.height);
        let check = |app: &mut App, what: &str| {
            let shown = view(app);
            assert!(app.cursor().is_some(), "{text:?}, {what}: the cursor is in view");
            let fits = total(app) <= height;
            if fits {
                assert_eq!((top(app), shown[0].as_str()), (0, "Top"), "{text:?}, {what}: {} rows", total(app));
            }
            fits
        };
        let mut steps = 0;
        while total(&app) < height + 6 {
            press(&mut app, KeyCode::Enter);
            typed(&mut app, "- x");
            check(&mut app, &format!("grown {steps}"));
            press(&mut app, KeyCode::Enter);
            press(&mut app, KeyCode::Enter);
            check(&mut app, &format!("grown {steps}, a gap"));
            steps += 1;
            assert!(steps < 100);
        }
        assert!(!check(&mut app, "grown"));
        while app.docs()[&key()].buffer.as_ref().unwrap().can_undo() {
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            check(&mut app, "undone");
        }
        assert!(check(&mut app, "shrunk"));
    }
}

/// Where the open menu's More… is.
fn cell_of_more(app: &mut App) -> (u16, u16) {
    let drawn = text(&buffer(app));
    let (y, row) = drawn.iter().enumerate().find(|(_, row)| row.contains("More…")).expect("a More…");
    let x = row[..row.find("More…").unwrap()].chars().count();
    (u16::try_from(x).unwrap(), u16::try_from(y).unwrap())
}

/// Editing 5: in a quote the menu shows Reply to comment in place of Add
/// comment here, by where the right-click put the cursor. More… lists both.
#[test]
fn in_a_quote_the_menu_shows_reply_to_comment_in_place_of_add_comment_here() {
    let text = "One.\n\n> said\n>\n> - item\n>\n> ```\n> code\n> ```\n\n1. Why?\n\n   > answer\n\nLast.\n";
    let mut app = edit(text);
    for (needle, reply) in [
        ("said", true),
        ("One.", false),
        ("item", true),
        ("Why?", false),
        ("answer", true),
        ("code", true),
        ("Last.", false),
    ] {
        let at = cell_at(&mut app, needle);
        mouse(&mut app, MouseEventKind::Down(MouseButton::Right), at);
        let Some(Overlay::Context(menu)) = app.overlay() else { panic!("no menu") };
        let commands = menu.commands();
        let count = |cmd: Cmd| commands.iter().filter(|entry| **entry == cmd).count();
        assert_eq!((count(Cmd::Reply), count(Cmd::AddComment)), if reply { (1, 0) } else { (0, 1) }, "{needle}");
        assert_eq!(commands.len(), 8, "{needle}: {commands:?}");
        let shown = draw(&mut app);
        assert_eq!(shown.contains("Reply to comment"), reply, "{needle}: {shown}");
        if needle == "said" {
            let more = cell_of_more(&mut app);
            click(&mut app, more);
            let Some(Overlay::Picker(..)) = app.overlay() else { panic!("no More…") };
            app.paste("comment");
            let shown = draw(&mut app);
            for entry in ["Reply to comment", "Add comment here"] {
                assert_eq!(shown.matches(entry).count(), 1, "{entry}: {shown}");
            }
        }
        press(&mut app, KeyCode::Esc);
    }
}

#[test]
fn a_file_that_cannot_be_edited_opens_nothing_and_a_key_says_why() {
    let mut app = edit(MIXED);
    app.documents_mut().get_mut(&key()).unwrap().read_only = Some("another client holds the drafts".into());
    let formatted = view(&mut app);
    press_with(&mut app, KeyCode::Home, CTRL);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Down);
    assert_eq!(view(&mut app), formatted);
    assert_eq!(app.cursor(), Some(cell_at(&mut app, "Some bold")), "a cursor moves over what is drawn");
    press_with(&mut app, KeyCode::End, SHIFT);
    assert_eq!(copy(&mut app, "edit.copy-text").as_deref(), Some("Some bold text and a link (x.md) here."));
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(app.notice(), Some("Not edited: another client holds the drafts"));
    assert_eq!(text_now(&app), MIXED);

    // Bytes that are not UTF-8.
    let mut app = coloured();
    open(&mut app, PATH, "p1");
    let effects = settle(&mut app);
    let request = reads(&effects)[0].0;
    let bytes = b"# Notes\n\nSome **caf\xe9** text.\n".to_vec();
    answer(&mut app, request, Ok(Fetched::Bytes(version("x", "rev1"), bytes)));
    settle(&mut app);
    let formatted = view(&mut app);
    assert_eq!(formatted[..3], ["Notes", "", "Some caf\u{fffd} text."]);
    let (x, y) = cell_at(&mut app, "Some caf");
    click(&mut app, (x + 5, y));
    press_with(&mut app, KeyCode::Right, CTRL | SHIFT);
    assert_eq!(view(&mut app), formatted);
    assert_eq!(copy(&mut app, "edit.copy-text").as_deref(), Some("caf"));
    press(&mut app, KeyCode::Char('x'));
    assert!(app.notice().unwrap().starts_with("Not edited: the file is not UTF-8"), "{:?}", app.notice());
    press(&mut app, KeyCode::Right);
    press_with(&mut app, KeyCode::Char('f'), CTRL);
    typed(&mut app, "text");
    assert!(draw(&mut app).contains("1 of 1"));
}

/// The Edit view 2 and 3: only what is typed changes, one undo history,
/// and moving through a document writes nothing.
#[test]
fn only_what_is_typed_changes_the_text() {
    let text = "# Notes  \r\n\r\nSome text  \r\nand more\r\n\r\n7. seven\r\n7. again\r\n\r\n* star\t\r\n";
    let mut app = edit(text);
    press_with(&mut app, KeyCode::Home, CTRL);
    for _ in 0..12 {
        press(&mut app, KeyCode::Down);
        draw(&mut app);
    }
    for _ in 0..12 {
        press(&mut app, KeyCode::Up);
        draw(&mut app);
    }
    assert_eq!((text_now(&app).as_str(), app.docs()[&key()].state), (text, State::Following));
    go(&mut app, "and more");
    typed(&mut app, "x ");
    assert_eq!(text_now(&app), text.replace("and more", "x and more"));
    assert_eq!(app.docs()[&key()].state, State::Editing);
    let at = cell_at(&mut app, "seven");
    click(&mut app, at);
    press(&mut app, KeyCode::Enter);
    assert_eq!(text_now(&app), text.replace("and more", "x and more").replace("7. seven", "7. \r\n8. seven"));
    // Undone from Source, the other view of the same text.
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    press_with(&mut app, KeyCode::Char('z'), CTRL);
    assert_eq!(text_now(&app), text);
}

/// Keys and clicks that come before the next draw or layout act on the
/// text as it is, never on a layout of an earlier one.
#[test]
fn a_layout_older_than_the_text_is_never_read() {
    let mut app = edit(MIXED);
    let last = cell_at(&mut app, "Last.");
    press_with(&mut app, KeyCode::Char('a'), CTRL);
    press(&mut app, KeyCode::Backspace);
    assert_eq!(text_now(&app), "");
    // No draw since: the click is where the text was.
    click(&mut app, last);
    for code in [KeyCode::Down, KeyCode::Up, KeyCode::End, KeyCode::Home, KeyCode::PageDown, KeyCode::Left] {
        press(&mut app, code);
        press_with(&mut app, code, SHIFT);
    }
    typed(&mut app, "# New\nmore");
    for text in ["", "short\n", MIXED] {
        // As when the file is read again.
        let doc = app.documents_mut().get_mut(&key()).unwrap();
        doc.publish(Content::new(version(text, "rev2"), text.as_bytes().to_vec()), Some(40));
        press(&mut app, KeyCode::Down);
        click(&mut app, last);
        draw(&mut app);
    }
    press_with(&mut app, KeyCode::End, CTRL);
    typed(&mut app, "**end**");
    assert!(view(&mut app).contains(&"**end**".to_string()));
    press(&mut app, KeyCode::Enter);
    assert!(view(&mut app).contains(&"Last. end".to_string()), "formatted once the cursor leaves it");
}

/// A view of another width lays the text out again and keeps its top.
#[test]
fn another_width_keeps_the_top() {
    let words = "a word or two that wrap where the view is narrow ".repeat(6);
    let text = (1..=60).map(|n| format!("Para {n} {words}")).collect::<Vec<_>>().join("\n\n") + "\n";
    let mut app = edit(&text);
    let row = view(&mut app).iter().position(|row| row.starts_with("Para 5 ")).unwrap();
    app.scroll_document(&key(), isize::try_from(row).unwrap());
    assert!(view(&mut app)[0].starts_with("Para 5 "));
    for width in [120, 170] {
        let mut terminal = Terminal::new(TestBackend::new(width, 40)).unwrap();
        for _ in 0..2 {
            terminal.draw(|frame| app.render(frame)).unwrap();
            for effect in app.reconcile() {
                if let Effect::Render(job) = effect {
                    let outcome = render::run(job.work, &job.cancel, &Limits::default());
                    app.rendered(Done { doc: job.doc, what: job.what, stamp: job.stamp, outcome });
                }
            }
        }
        terminal.draw(|frame| app.render(frame)).unwrap();
        let area = app.shown_documents()[0].area;
        let drawn = terminal.backend().buffer();
        let first: String = (area.x..area.right()).map(|x| drawn[(x, area.y)].symbol()).collect();
        assert!(first.starts_with("Para 5 "), "{width}: {first:?}");
    }
}

/// A layout saved before Edit, with a Markdown file and a data file in
/// Preview, restores with the first in Edit and the second as it was.
#[test]
fn a_saved_layout_from_before_edit_restores_in_edit() {
    const DATA: &str = "/s/atlas/data.json";
    let mut app = edit(MIXED);
    opened(&mut app, DATA, "{\"a\": 1}\n");
    app.invoke(Cmd::ShowPreview, target(&app, DATA));
    let mut state = app.state();
    // As it was written when Markdown had a Preview to choose.
    state.panels.presentation.insert(file(PATH).key(), Presentation::Preview);
    let saved = crate::tui::persist::to_text(&state).unwrap();
    assert_eq!(saved.matches("= \"preview\"").count(), 2, "{saved}");

    let now = Instant::now();
    let mut alpha = Workspace::new("alpha", id("w1"), true);
    alpha.apply(Update::Snapshot(rows()), now);
    alpha.apply(Update::Link(Link::Connected), now);
    let mut again = App::new(vec![alpha], GlyphSet::Unicode, BTreeMap::new(), false, true);
    again.configure(crate::tui::layout::Layouts::built_in(), Some(toml::from_str(&saved).unwrap()));
    assert_eq!(again.showing(&key()), Showing::Edit);
    assert_eq!(again.showing(&("alpha".into(), DATA.into())), Showing::Preview);
    opened(&mut again, PATH, MIXED);
    let shown = draw(&mut again);
    assert!(shown.contains("◉ Edit │ ≡ Source │ ± Diff"), "{shown}");
}

/// Whatever keys, clicks and commands come in whatever order, drawn after
/// each or not: the layout read is of the text, the cursor stays in it and
/// in view, and undoing everything gives the text as it was.
#[test]
fn any_order_of_keys_and_clicks_keeps_the_cursor_in_view_and_undoes() {
    let text = "---\ntitle: x\n---\n\n# A *title* \u{8a9e}\n\nOne **bold** and\na [link](x.md) \u{8a9e}\u{8a9e}\n\n\n- one\n  - two\n- [ ] three\n\n> said\n> more\n\n| a | b |\n| - | - |\n| 1 | 2 |\n|| x \\| y |\n| short |\n| l | m | n |\n\n```rust\nlet\ta = 1;\n```\n\n![alt](p.png)\n\n<div>\nx\n</div>\n\n[r]: https://x.test\n\nLast.\n".repeat(3);
    let keys = [
        (KeyCode::Up, NONE),
        (KeyCode::Down, NONE),
        (KeyCode::Down, SHIFT),
        (KeyCode::Left, NONE),
        (KeyCode::Right, CTRL),
        (KeyCode::PageDown, NONE),
        (KeyCode::PageUp, SHIFT),
        (KeyCode::Home, NONE),
        (KeyCode::End, NONE),
        (KeyCode::Enter, NONE),
        (KeyCode::Backspace, NONE),
        (KeyCode::Delete, NONE),
        (KeyCode::Tab, NONE),
        (KeyCode::BackTab, NONE),
        (KeyCode::Char('|'), NONE),
        (KeyCode::Char('\\'), NONE),
        (KeyCode::Char('#'), NONE),
        (KeyCode::Char('`'), NONE),
        (KeyCode::Char(' '), NONE),
        (KeyCode::Char('\u{8a9e}'), NONE),
        (KeyCode::Char('z'), CTRL),
        (KeyCode::Char('y'), CTRL),
    ];
    let (mut cells, mut comments, mut quoted, mut fitted) = (0, 0, 0, 0);
    for seed in 1..=10_usize {
        // The last few are of a text that fits the view, or nearly.
        let text = if seed > 7 { &text[..text.len() / 3] } else { &text };
        let mut app = edit(text);
        press_with(&mut app, KeyCode::Home, CTRL);
        let area = app.shown_documents()[0].area;
        // Numbers from a fixed start, the same on every run.
        let mut state = seed;
        let mut next = |below: usize| {
            state = (state * 1_103_515_245 + 12_345) % 2_147_483_648;
            (state / 65_536) % below
        };
        for step in 0..250 {
            if seed > 3 && next(16) == 0 {
                app.relaid(&key());
                let doc = &app.docs()[&key()];
                let whole = doc.buffer.as_ref().unwrap().selection().is_none();
                let marked = whole && super::super::lists::quote_marks(doc).is_some();
                let was = text_now(&app);
                app.paste(["one\n\ntwo", "- a\r\n- b\r\n", "x\ry"][next(3)]);
                quoted += usize::from(marked);
                let after = super::super::lists::in_quote(&app.docs()[&key()]);
                assert!(
                    !marked || after,
                    "{seed}, {step}: what is pasted is in the quote\n{was}\n=====\n{}",
                    text_now(&app)
                );
            } else if next(8) == 0 {
                let x = area.x + u16::try_from(next(usize::from(area.width))).unwrap();
                let y = area.y + u16::try_from(next(usize::from(area.height))).unwrap();
                let (down, drag, up) = (
                    MouseEventKind::Down(MouseButton::Left),
                    MouseEventKind::Drag(MouseButton::Left),
                    MouseEventKind::Up(MouseButton::Left),
                );
                mouse_with(&mut app, down, (x, y), next(3) == 0);
                mouse_with(&mut app, drag, (x, y + 3), false);
                mouse_with(&mut app, up, (x, y + 3), false);
            } else if next(16) == 0 {
                let commands = [Cmd::AddComment, Cmd::Reply, Cmd::ToggleCheckbox];
                app.invoke(commands[next(commands.len())], target(&app, PATH));
                comments += usize::from(app.docs()[&key()].labelling().is_some());
            } else {
                let (code, modifiers) = keys[next(keys.len())];
                press_with(&mut app, code, modifiers);
            }
            if next(3) > 0 {
                draw(&mut app);
                let doc = &app.docs()[&key()];
                assert_eq!(doc.layout_generation(), Some(doc.generation), "{seed}, {step}");
                assert!(app.cursor().is_some(), "{seed}, {step}: the cursor is in view: {:?}", doc.scroll);
                let rendered = doc.rendered().unwrap();
                assert_eq!(*doc.wide(), rendered.wide(), "{seed}, {step}");
                assert_eq!(doc.laid_rows(), doc.rows(rendered), "{seed}, {step}");
                cells += usize::from(doc.placed && super::super::edit::cell(doc).is_some());
                if total(&app) <= usize::from(area.height) {
                    assert_eq!(top(&app), 0, "{seed}, {step}: all of it fits");
                    fitted += 1;
                }
            }
        }
        while app.docs()[&key()].buffer.as_ref().unwrap().can_undo() {
            press_with(&mut app, KeyCode::Char('z'), CTRL);
        }
        assert_eq!(text_now(&app), text, "{seed}");
    }
    assert!(cells > 50, "a cell was open {cells} times");
    assert!(comments > 20, "a comment was added {comments} times");
    assert!(quoted > 5, "a paste went into a quote {quoted} times");
    assert!(fitted > 50, "all of it fitted {fitted} times");
}

/// Runs every job but the layout of the whole document, which stays wanted.
/// False when none was asked for.
fn hold_back(app: &mut App) -> bool {
    let mut held = false;
    for effect in app.reconcile() {
        let Effect::Render(job) = effect else { continue };
        if job.what == render::For::Preview {
            held = true;
            continue;
        }
        let outcome = render::run(job.work, &job.cancel, &Limits::default());
        app.rendered(Done { doc: job.doc, what: job.what, stamp: job.stamp, outcome });
    }
    held
}

/// The view's cells as drawn.
fn cells(app: &mut App) -> Vec<ratatui::buffer::Cell> {
    let drawn = buffer(app);
    let area = app.shown_documents()[0].area;
    let xs = move |y| (area.x..area.right()).map(move |x| (x, y));
    (area.y..area.bottom()).flat_map(xs).map(|at| drawn[at].clone()).collect()
}

/// The view of a document just opened with this one's text, cursor and top.
fn as_opened(app: &App) -> App {
    let mut other = edit(&text_now(app));
    let from = &app.docs()[&key()];
    let (cursor, top, over) = (cursor(app), top(app), from.over);
    let doc = other.documents_mut().get_mut(&key()).unwrap();
    doc.buffer.as_mut().unwrap().set_cursor(cursor);
    doc.placed = true;
    doc.set_scroll(Presentation::Preview, top);
    doc.over = over;
    other
}

/// 024 Speed: with the layout of the whole held back, what is drawn after
/// each key is what a layout of the text draws, colours too: typing, Enter,
/// Backspace over a line break, leaving what was edited, undo, redo and
/// Replace all. When the whole arrives nothing moves.
#[test]
fn what_is_drawn_is_right_while_the_layout_of_the_whole_is_held_back() {
    let text = format!(
        "{MIXED}\nOne **more**.\n\n> said\n> again\n\n```rust\nlet b = \"two\";\n```\n\n| k | v |\n|---|---|\n| q ||\n\nEnd.\n"
    );
    let char = |c| (KeyCode::Char(c), NONE);
    let down = (KeyCode::Down, NONE);
    let enter = (KeyCode::Enter, NONE);
    let back = (KeyCode::Backspace, NONE);
    let (tab, back_tab) = ((KeyCode::Tab, NONE), (KeyCode::BackTab, NONE));
    let (undo, redo) = ((KeyCode::Char('z'), CTRL), (KeyCode::Char('y'), CTRL));
    let steps = [
        ("typing in a paragraph", "text and", vec![char('*'), char('x'), char('*'), char(' '), undo, undo, redo]),
        ("leaving it", "and\n", vec![char('`'), char('a'), char('`'), down, down, down, down]),
        ("a paragraph split and joined", "text", vec![enter, enter, down, (KeyCode::Up, NONE), back, back]),
        ("two blocks joined", "One **more", vec![back, back, down, down, undo]),
        ("a new list item", "wo\n", vec![(KeyCode::End, NONE), enter, char('-'), char(' '), char('n'), down, down]),
        (
            "a list's items made, nested and ended",
            "wo\n",
            vec![
                enter,
                tab,
                back_tab,
                char('n'),
                enter,
                tab,
                char('*'),
                char('m'),
                char('*'),
                enter,
                enter,
                enter,
                down,
            ],
        ),
        (
            "a task made and checked",
            "one\n",
            vec![
                enter,
                char('a'),
                (KeyCode::Home, NONE),
                (KeyCode::Right, NONE),
                (KeyCode::Right, NONE),
                char(' '),
                down,
            ],
        ),
        ("a quote gone on with", "said", vec![enter, enter, char('a'), down, down]),
        ("a heading made and unmade", "Last.", vec![char('#'), char(' '), down, undo, undo]),
        (
            "code edited and left",
            "a = 1",
            vec![char('f'), enter, char('/'), char('/'), (KeyCode::Up, NONE), down, down, down, down],
        ),
        (
            "a cell widened, left and emptied",
            "q |",
            vec![char('*'), char('w'), char('*'), char('|'), (KeyCode::Tab, NONE), char('z'), enter, undo, down, down],
        ),
        (
            "a table begun",
            "End.",
            vec![char('|'), char('a'), char('|'), enter, char('|'), char('-'), char('|'), enter, enter],
        ),
    ];
    for (name, needle, keys) in steps {
        let mut app = edit(&text);
        go(&mut app, needle);
        draw(&mut app);
        let mut held = false;
        for (step, (code, modifiers)) in keys.into_iter().enumerate() {
            press_with(&mut app, code, modifiers);
            draw(&mut app);
            held |= hold_back(&mut app);
            let mut fresh = as_opened(&app);
            assert_eq!(view(&mut app), view(&mut fresh), "{name}, step {step}");
            assert!(cells(&mut app) == cells(&mut fresh), "{name}, step {step}: other colours");
        }
        assert!(held, "{name}: the layout of the whole was wanted, and never came");
        let shown = cells(&mut app);
        settle(&mut app);
        assert!(cells(&mut app) == shown, "{name}: nothing moves when it comes");
    }

    // A comment, its label turned, and a click far from the cursor.
    let mut app = edit(&text);
    go(&mut app, "two\n");
    app.invoke(Cmd::AddComment, target(&app, PATH));
    for step in 0..4 {
        match step {
            0 => {}
            1 => press(&mut app, KeyCode::Tab),
            2 => typed(&mut app, "x"),
            _ => {
                let at = cell_at(&mut app, "[ ] one");
                click(&mut app, at);
            }
        }
        draw(&mut app);
        assert!(hold_back(&mut app), "comment, step {step}");
        let mut fresh = as_opened(&app);
        assert_eq!(view(&mut app), view(&mut fresh), "comment, step {step}");
        // One just opened has no selection, as the label is.
        assert!(selected(&app).is_some() || cells(&mut app) == cells(&mut fresh), "comment, step {step}: colours");
    }
    assert!(text_now(&app).contains("- [x] one\n- two\n\n  > Note: x\n"), "{}", text_now(&app));

    // Replace all, changes far apart as one.
    let mut app = edit(&text);
    press_with(&mut app, KeyCode::Char('h'), CTRL);
    typed(&mut app, "ore");
    press(&mut app, KeyCode::Tab);
    typed(&mut app, "o*r*e");
    hold_back(&mut app);
    press_with(&mut app, KeyCode::Char('a'), KeyModifiers::ALT);
    assert!(text_now(&app).contains("One **mo*r*e**."), "{}", text_now(&app));
    for undone in [false, true] {
        if undone {
            press(&mut app, KeyCode::Esc);
            press_with(&mut app, KeyCode::Char('z'), CTRL);
            assert_eq!(text_now(&app), text);
        }
        draw(&mut app);
        hold_back(&mut app);
        let shown = view(&mut app);
        settle(&mut app);
        assert_eq!(view(&mut app), shown);
        assert_eq!(shown.iter().filter(|row| **row == "One **more**.").count(), usize::from(undone), "{shown:?}");
    }
}

/// A read of the file, as after a change on disk, comes back with `text`.
fn read_again(app: &mut App, text: &str, revision: &str) {
    app.documents_mut().get_mut(&key()).unwrap().recheck = true;
    draw(app);
    let effects = app.reconcile();
    let [(request, ..)] = reads(&effects)[..] else { panic!("a read") };
    bytes(app, request, text, revision);
}

/// 024 Changes from outside: a file changed on disk is shown with the
/// cursor on the text it was on and the row it was on, before its layout
/// comes and after; with no cursor in view, the text at the top stays.
#[test]
fn a_file_changed_on_disk_keeps_the_cursor_on_its_text_and_its_row() {
    let text = (1..=60).map(|n| format!("Para {n} of **many**.")).collect::<Vec<_>>().join("\n\n") + "\n";
    let mut app = edit(&text);
    go(&mut app, "30 of");
    settle(&mut app);
    let row = view(&mut app).iter().position(|row| row == "Para 30 of **many**.").unwrap();
    let more = format!(
        "# New\n\n- a\n- b\n\n{}",
        text.replace("Para 25 of **many**.\n\n", "").replace("Para 40", "Para forty")
    );
    read_again(&mut app, &more, "rev2");
    for _ in 0..2 {
        assert_eq!(cursor(&app), more.find("30 of").unwrap());
        assert_eq!(view(&mut app)[row], "Para 30 of **many**.");
        assert_eq!(app.docs()[&key()].state, State::Following);
        settle(&mut app);
    }

    // Its line changed: the cursor stays in it.
    let other = more.replace("Para 30 of", "The paragraph 30 of");
    read_again(&mut app, &other, "rev3");
    assert_eq!(cursor(&app), other.find("30 of").unwrap());
    assert_eq!(view(&mut app)[row], "The paragraph 30 of **many**.");
    // Its line gone: near where it was.
    let gone = other.replace("The paragraph 30 of **many**.\n\n", "");
    read_again(&mut app, &gone, "rev4");
    let near = app.docs()[&key()].buffer.as_ref().unwrap().position(cursor(&app)).0;
    let line = gone.lines().position(|line| line.starts_with("Para 31")).unwrap();
    assert!(near.abs_diff(line) <= 2, "{near} is not near {line}");

    // The cursor scrolled out of view: the top stays.
    settle(&mut app);
    app.scroll_document(&key(), 40);
    let first = view(&mut app)[0].clone();
    assert!(!first.is_empty() || !view(&mut app)[1].is_empty());
    let last = format!("Before all.\n\n{gone}");
    let shown = view(&mut app);
    read_again(&mut app, &last, "rev5");
    assert_eq!(view(&mut app), shown);
    settle(&mut app);
    assert_eq!(view(&mut app), shown);
}

/// 024 Changes from outside: a draft is never changed by the file on disk;
/// what changed is kept for Review.
#[test]
fn a_draft_in_edit_whose_file_changed_goes_to_review() {
    let mut app = edit(MIXED);
    go(&mut app, "bold");
    typed(&mut app, "very ");
    let (draft, at) = (text_now(&app), cursor(&app));
    settle(&mut app);
    let shown = view(&mut app);
    read_again(&mut app, "# Notes\n\nOther.\n", "rev2");
    settle(&mut app);
    assert_eq!((text_now(&app), cursor(&app)), (draft, at));
    assert_eq!(view(&mut app), shown);
    assert_eq!(app.docs()[&key()].state, State::Editing);
    assert!(draw(&mut app).contains("File changed on server · Review changes"));
    app.invoke(Cmd::ReviewChanges, target(&app, PATH));
    let review = draw(&mut app);
    assert!(review.contains("nothing is merged") && review.contains("Other."), "{review}");
    assert!(review.contains("**very bold**"), "{review}");
}

/// A block scrolled sideways stays so while blocks are added before it, and
/// when the layout of the whole comes.
#[test]
fn typing_above_a_block_scrolled_sideways_leaves_it_where_it_is() {
    let wide = (0..60).map(|n| format!("word{n:03}")).collect::<Vec<_>>().join(" ");
    let mut app = edit(&format!("One two.\n\nThree.\n\nFour.\n\n```\n{wide}\n```\n\nLast.\n"));
    let block = *app.docs()[&key()].wide().keys().next().expect("a wide block");
    app.documents_mut().get_mut(&key()).unwrap().block_hscroll.insert(block, 18);
    let code = view(&mut app).into_iter().find(|row| row.contains("word005")).unwrap();
    assert!(!code.contains("word000"), "{code}");
    go(&mut app, "two");
    for enter in [false, true, true] {
        if enter {
            press(&mut app, KeyCode::Enter);
        } else {
            typed(&mut app, "x");
        }
        assert!(view(&mut app).contains(&code), "held back: {:?}", view(&mut app));
        settle(&mut app);
        assert!(view(&mut app).contains(&code), "the whole: {:?}", view(&mut app));
    }
}

/// Source's top line stays the text it was when the file changes on disk.
#[test]
fn a_file_changed_on_disk_keeps_sources_top_line() {
    let text = (1..=80).map(|n| format!("Line {n}.")).collect::<Vec<_>>().join("\n") + "\n";
    let mut app = edit(&text);
    app.invoke(Cmd::ShowSource, target(&app, PATH));
    settle(&mut app);
    app.scroll_document(&key(), 30);
    let shown = view(&mut app);
    assert!(shown[0].ends_with("Line 31."), "{shown:?}");
    read_again(&mut app, &format!("New.\nNew too.\n{text}"), "rev2");
    settle(&mut app);
    let first = view(&mut app)[0].clone();
    assert!(first.ends_with("33 Line 31."), "{first}");
}
