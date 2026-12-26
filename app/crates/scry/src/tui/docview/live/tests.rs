use super::super::super::document::Document;
use super::super::super::highlight::{self, Stop};
use super::super::super::markdown::{render, samples};
use super::*;

/// A text laid out, with an editor's buffer of it.
struct Page {
    rendered: Rendered,
    layout: Vec<document::Row>,
    buffer: Buffer,
    width: usize,
}

impl Page {
    fn new(text: &str, width: u16) -> Self {
        let rendered = render(text, width, &Styles::terminal(false));
        let layout = Document::new('/').rows(&rendered);
        Self { rendered, layout, buffer: Buffer::new(text), width: usize::from(width) }
    }

    /// The same with its pictures drawn, each in two rows.
    fn pictured(text: &str, width: u16) -> Self {
        let mut page = Self::new(text, width);
        page.layout = std::mem::take(&mut page.layout)
            .into_iter()
            .flat_map(|row| match row {
                document::Row::Note { piece, .. } => {
                    (0..2).map(|row| document::Row::Picture { piece, row }).collect::<Vec<_>>()
                }
                document::Row::Fallback { .. } => Vec::new(),
                other => vec![other],
            })
            .collect();
        page
    }

    fn live(&self) -> Live<'_> {
        Live::new(&self.rendered, &self.layout, &self.buffer, self.width, true)
    }

    fn unopened(&self) -> Live<'_> {
        Live::new(&self.rendered, &self.layout, &self.buffer, self.width, false)
    }

    /// Moves the cursor as Edit does; false when it stayed.
    fn go(&mut self, motion: Motion) -> bool {
        let before = self.buffer.cursor();
        let (offset, goal) = self.live().motion(motion).expect("a motion by rows");
        self.buffer.go(offset, goal, false);
        offset != before
    }

    fn cursor_on(&mut self, line: usize) {
        self.buffer.set_cursor(self.buffer.line_start(line));
    }
}

/// A row's text; an open one's after a `»`, and an open cell's after a `›`.
fn row_text(live: &Live<'_>, row: usize) -> String {
    match live.row(row).expect("a row") {
        Row::Open(open) => format!("»{}", &live.buffer.line(open.line)[open.bytes.clone()]),
        Row::Layout(document::Row::Picture { row, .. }) => format!("<picture {row}>"),
        Row::Layout(document::Row::Bar { .. }) => "<bar>".into(),
        Row::Layout(document::Row::Note { text, .. }) => format!("<{text}>"),
        Row::Layout(shown) => {
            let open = live.cell().filter(|_| live.open_cell(row).is_some());
            let is_open = |span: &&Span| open.is_some_and(|cell| span.source.as_ref() == Some(&cell.shown));
            let text = |span: &Span| format!("{}{}", if is_open(&span) { "›" } else { "" }, span.text);
            live.spans(shown).iter().map(text).collect()
        }
    }
}

fn shown(live: &Live<'_>) -> Vec<String> {
    (0..live.total()).map(|row| row_text(live, row)).collect()
}

/// One kind of block: its source, the rows it is drawn as, and, for each of
/// its lines in turn, how much opens and the rows then.
struct Case {
    source: &'static str,
    drawn: &'static [&'static str],
    open: &'static [(Opened, Range<usize>, &'static [&'static str])],
}

fn check_case(case: &Case) {
    let count = case.source.split('\n').count();
    for newline in ["\n", "\r\n"] {
        let text = format!("before\n\n{}\n\nafter\n", case.source).replace('\n', newline);
        let mut page = Page::pictured(&text, 40);
        let around = |rows: &[&str]| -> Vec<String> {
            let rows = ["before", ""].iter().chain(rows).chain(&["", "after"]);
            rows.map(|row| (*row).to_string()).collect()
        };
        let source = case.source;
        // Never placed, and on the line before: drawn whole.
        assert_eq!(shown(&page.unopened()), around(case.drawn), "{source:?}");
        assert_eq!(page.unopened().opened(), None);
        let outside = |page: &Page| {
            let rows = shown(&page.live());
            assert_eq!(rows[2..rows.len() - 2], *case.drawn, "{source:?} with the cursor outside");
        };
        for at in [0, 1] {
            page.cursor_on(at);
            outside(&page);
        }
        for line in 0..count {
            page.cursor_on(2 + line);
            let (opened, lines, rows) =
                case.open.iter().find(|(_, lines, _)| lines.contains(&line)).expect("the line opens");
            let live = page.live();
            assert_eq!(live.opened(), Some((*opened, lines.start + 2..lines.end + 2)), "{source:?}, line {line}");
            assert_eq!(shown(&live), around(rows), "{source:?}, line {line}");
        }
        page.cursor_on(2 + count + 1);
        outside(&page);
        assert_eq!(&**page.buffer.text(), text);
    }
}

#[test]
fn a_heading_list_item_or_quote_opens_its_one_line() {
    use Opened::{Line, Paragraph};
    check_case(&Case { source: "## Head *it*", drawn: &["Head it"], open: &[(Line, 0..1, &["»## Head *it*"])] });
    check_case(&Case { source: "Head\n===", drawn: &["Head"], open: &[(Paragraph, 0..2, &["»Head", "»==="])] });
    check_case(&Case {
        source: "- [ ] **a**\n- b\n  1. c",
        drawn: &["• [ ] a", "• b", "  1. c"],
        open: &[
            (Line, 0..1, &["»- [ ] **a**", "• b", "  1. c"]),
            (Line, 1..2, &["• [ ] a", "»- b", "  1. c"]),
            (Line, 2..3, &["• [ ] a", "• b", "»  1. c"]),
        ],
    });
    check_case(&Case {
        source: "> a\n>\n> b",
        drawn: &["│ a", "│ b"],
        open: &[(Line, 0..1, &["»> a", "│ b"]), (Line, 1..2, &["│ a", "»>", "│ b"]), (Line, 2..3, &["│ a", "»> b"])],
    });
    check_case(&Case {
        source: "***",
        drawn: &["────────────────────────────────────────"],
        open: &[(Line, 0..1, &["»***"])],
    });
}

#[test]
fn a_paragraph_over_several_lines_opens_whole_wherever_it_is() {
    use Opened::{Line, Paragraph};
    check_case(&Case {
        source: "one **two**\nthree\n[four](u)",
        drawn: &["one two three four (u)"],
        open: &[(Paragraph, 0..3, &["»one **two**", "»three", "»[four](u)"])],
    });
    check_case(&Case {
        source: "- one\n  two\n- three",
        drawn: &["• one two", "• three"],
        open: &[(Paragraph, 0..2, &["»- one", "»  two", "• three"]), (Line, 2..3, &["• one two", "»- three"])],
    });
    check_case(&Case {
        source: "> one\nlazy",
        drawn: &["│ one lazy"],
        open: &[(Paragraph, 0..2, &["»> one", "»lazy"])],
    });
    // Not drawn, so it takes rows only while it is open.
    let mut page = Page::new("text\n\n[a]: x\n  'title'\n\nend\n", 40);
    assert_eq!(shown(&page.live()), ["»text", "", "end"]);
    for line in 2..4 {
        page.cursor_on(line);
        assert_eq!(page.live().opened(), Some((Paragraph, 2..4)));
        assert_eq!(shown(&page.live()), ["text", "", "»[a]: x", "»  'title'", "end"]);
    }
    page.cursor_on(4);
    assert_eq!(shown(&page.live()), ["text", "", "»", "end"]);
}

#[test]
fn a_code_block_or_html_opens_whole() {
    use Opened::Block;
    check_case(&Case {
        source: "```rust\nfn a() {\n\n}\n```",
        drawn: &["  fn a() {", "  ", "  }"],
        open: &[(Block, 0..5, &["»```rust", "»fn a() {", "»", "»}", "»```"])],
    });
    check_case(&Case {
        source: "    a\n\n    b",
        drawn: &["  a", "  ", "  b"],
        open: &[(Block, 0..3, &["»    a", "»", "»    b"])],
    });
    check_case(&Case {
        source: "<div>\n b\n</div>",
        drawn: &["<div>", " b", "</div>"],
        open: &[(Block, 0..3, &["»<div>", "» b", "»</div>"])],
    });
    // Wider than the view: its bar goes with it, and its source wraps.
    check_case(&Case {
        source: "```\naaaaaaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbbb\n```",
        drawn: &["  aaaaaaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbbbbbb", "<bar>"],
        open: &[(Block, 0..3, &["»```", "»aaaaaaaaaaaaaaaaaaaaaaaa ", "»bbbbbbbbbbbbbbbbbbbbbbbb", "»```"])],
    });
    let mut page = Page::new("---\na: b\n---\ntext\n", 40);
    assert_eq!(shown(&page.unopened()), ["---", "a: b", "---", "", "text"]);
    for line in 0..3 {
        page.cursor_on(line);
        assert_eq!(page.live().opened(), Some((Block, 0..3)));
        assert_eq!(shown(&page.live()), ["»---", "»a: b", "»---", "", "text"]);
    }
    page.cursor_on(3);
    assert_eq!(shown(&page.live()), ["---", "a: b", "---", "", "»text"]);
}

#[test]
fn a_tables_cell_opens_in_its_row_and_the_rest_stays_drawn() {
    use Opened::Cell;
    // At a line's start the cursor is in its first cell.
    check_case(&Case {
        source: "| a | b |\n|---|---|\n| *c* | |\n| d |",
        drawn: &["a │ b", "──┼──", "c │  ", "d │  "],
        open: &[
            (Cell, 0..1, &["›a │ b", "──┼──", "c │  ", "d │  "]),
            (Cell, 1..2, &["a   │ b", "›---─┼──", "c   │  ", "d   │  "]),
            (Cell, 2..3, &["a   │ b", "────┼──", "›*c* │  ", "d   │  "]),
            (Cell, 3..4, &["a │ b", "──┼──", "c │  ", "›d │  "]),
        ],
    });
    // Each cell in turn, by the text at the cursor: what the rows are then.
    let text = "> | head | b |\n> |:-:|---|\n> | **x** | `y\\|z` |\n> |  ||\n> | w |\n> | 1 | 2 | 3 |\n";
    let mut page = Page::new(text, 40);
    let drawn = shown(&page.unopened());
    assert_eq!(drawn, ["│ head │ b  ", "│ ─────┼────", "│ x    │ y|z", "│      │    ", "│ w    │    ", "│ 1    │ 2  "]);
    for (before, row, now) in [
        ("| he", 0, "│ ›head │ b  "),
        ("|:-", 1, "│ ›:-: ─┼────"),
        ("| **x", 2, "│ ›**x** │ y|z"),
        ("`y", 2, "│ x    │ ›`y\\|z`"),
    ] {
        let at = text.find(before).unwrap();
        page.buffer.set_cursor(at + before.len());
        assert_eq!(shown(&page.live())[row], now, "{before:?}");
    }
    // An empty one, one its row leaves out, and text past the last column.
    let end = |line: usize| page.buffer.line_start(line) + page.buffer.line(line).len();
    let (empty, missing, more) = (text.find(" ||").unwrap() + 1, end(4), end(5) - 2);
    for (at, row, now, caret) in [
        (empty, 3, "│ ›     │    ", empty),
        (empty + 1, 3, "│      │ ›   ", empty + 1),
        (missing, 4, "│ w    │ ›   ", missing),
        (more, 5, "│ 1    │ ›2 | 3", more),
        (more + 2, 5, "│ 1    │ ›2 | 3", more),
    ] {
        page.buffer.set_cursor(at);
        let live = page.live();
        assert_eq!((shown(&live)[row].as_str(), live.cell().unwrap().caret), (now, caret), "row {row}");
    }
}

#[test]
fn an_image_or_diagram_opens_with_its_picture_below() {
    use Opened::{Block, Line};
    check_case(&Case {
        source: "See ![alt](p.png) here",
        drawn: &["See", "<picture 0>", "<picture 1>", "here"],
        open: &[(Line, 0..1, &["»See ![alt](p.png) here", "<picture 0>", "<picture 1>"])],
    });
    check_case(&Case {
        source: "```mermaid\ngraph\n```",
        drawn: &["<picture 0>", "<picture 1>"],
        open: &[(Block, 0..3, &["»```mermaid", "»graph", "»```", "<picture 0>", "<picture 1>"])],
    });
    // Without a picture why not stays, but not the source standing in for it.
    let mut page = Page::new("```mermaid\ngraph\n```\n", 40);
    assert_eq!(shown(&page.unopened()), ["<rendering…>", "  graph"]);
    page.cursor_on(1);
    assert_eq!(shown(&page.live()), ["»```mermaid", "»graph", "»```", "<rendering…>"]);
}

#[test]
fn a_blank_line_opens_as_an_empty_row_and_each_of_several_has_one() {
    let mut page = Page::new("a\n\n\n\nb\n- c\n\n\n- d\n\n", 40);
    assert_eq!(shown(&page.unopened()), ["a", "", "b", "", "• c", "• d"]);
    for line in 1..4 {
        page.cursor_on(line);
        let live = page.live();
        assert_eq!(live.opened(), Some((Opened::Line, line..line + 1)));
        assert_eq!(shown(&live), ["a", "»", "»", "»", "b", "", "• c", "• d"]);
        assert_eq!(live.place(page.buffer.cursor()), (line, 0));
    }
    for line in 6..8 {
        page.cursor_on(line);
        assert_eq!(shown(&page.live()), ["a", "", "b", "", "• c", "»", "»", "• d"]);
    }
    // The line after the last line break is one too.
    page.cursor_on(10);
    assert_eq!(shown(&page.live()), ["a", "", "b", "", "• c", "• d", "»", "»"]);
    let empty = Page::new("", 40);
    assert_eq!(shown(&empty.live()), ["»"]);
    assert_eq!((empty.unopened().total(), empty.unopened().offset_at(0, 3)), (0, 0));
}

#[test]
fn an_open_line_wraps_and_is_highlighted_as_in_source() {
    let text = "# Head\n\nfour **fives** and\n";
    let styles = Styles::terminal(true);
    let highlighted = highlight::lines(text, "md", &styles, &Stop::never());
    let mut page = Page::new(text, 12);
    page.cursor_on(2);
    let live = page.live();
    assert_eq!(shown(&live), ["Head", "", "»four ", "»**fives** ", "»and"]);
    let line = |row: usize, highlighted: &[Line<'static>]| match live.row(row) {
        Some(Row::Open(open)) => live.source_line(open, highlighted, &styles),
        other => panic!("{other:?} is not open"),
    };
    let row = line(3, &highlighted);
    assert_eq!(row.to_string(), "**fives** ");
    let whole = super::super::source_line(&highlighted, 2, "four **fives** and", &styles);
    assert!(whole.spans.len() > 1, "{whole:?}");
    assert!(row.spans.iter().all(|span| whole.spans.iter().any(|of| of.style == span.style)));
    assert!(row.spans.iter().any(|span| span.style != row.spans[row.spans.len() - 1].style), "{row:?}");
    assert_eq!(line(4, &[]), Line::from("and"), "plain until it is highlighted");
}

/// The row and column `needle`, as drawn or written, is at.
fn seen(live: &Live<'_>, needle: &str) -> (usize, usize) {
    let found = (0..live.total()).find_map(|row| {
        let text = row_text(live, row);
        let text = text.strip_prefix('»').unwrap_or(&text);
        Some((row, columns(&text[..text.find(needle)?])))
    });
    found.unwrap_or_else(|| panic!("{needle:?} is not in {:?}", shown(live)))
}

#[test]
fn a_character_drawn_is_the_one_written_and_the_other_way() {
    let text = "# 語 head\n\n- [ ] 語語 **bold** [docs](http://x.y/z) &amp; `code`\n\n```\n\tif 語\tx\n```\n\n\
                | a | 語b |\n|---|---|\n| [c](u) | `d` |\n\nend\n";
    let mut page = Page::new(text, 80);
    let at = |needle: &str| text.find(needle).unwrap();
    let mapped = |live: &Live<'_>, pairs: &[(&str, &str)]| {
        for (drawn, written) in pairs {
            let (row, column) = seen(live, drawn);
            assert_eq!(live.offset_at(row, column), at(written), "{drawn:?}");
            assert_eq!(live.place(at(written)), (row, column), "{written:?}");
        }
    };
    let list = [("語語", "語語"), ("bold", "bold"), ("docs", "docs"), ("x.y", "x.y"), ("code", "code`")];
    let rest = [("if", "if"), ("\tx", "\tx"), ("x", "x\n```"), ("b", "b |"), ("c │", "c]"), ("u", "u)"), ("d", "d`")];
    page.cursor_on(12);
    let live = page.live();
    mapped(&live, &[("head", "head"), ("&", "&amp;"), ("•", "- [ ]")]);
    mapped(&live, &list);
    let code = seen(&live, "if").0;
    for (row, needle) in [(code, "\tx"), (code, "語\t")] {
        let column = columns(&row_text(&live, row)[..row_text(&live, row).find(needle).unwrap()]);
        assert_eq!(live.offset_at(row, column), at(needle));
        assert_eq!(live.offset_at(row, column + 1), at(needle), "the second cell of {needle:?}");
        assert_eq!(live.place(at(needle)), (row, column));
    }
    // A table's cells, after the code's rows.
    for (drawn, written) in [("c (u)", "c]"), ("d", "d` |")] {
        let row = shown(&live).iter().position(|row| row.contains("c (u)")).unwrap();
        let column = columns(&row_text(&live, row)[..row_text(&live, row).find(drawn).unwrap()]);
        assert_eq!((live.offset_at(row, column), live.place(at(written))), (at(written), (row, column)));
    }
    // Hidden marks are at the text beside them.
    let bold = seen(&live, "bold");
    assert_eq!(live.place(at("**bold")), bold);
    assert_eq!(live.place(at("bold") + 5), (bold.0, bold.1 + 4));
    // In a table where their cell is open.
    for written in ["b |", "c]", "u)", "d`"] {
        page.buffer.set_cursor(at(written));
        let live = page.live();
        let (row, column) = live.place(at(written));
        assert!(row_text(&live, row).contains('›') && live.cell().unwrap().caret == at(written), "{written:?}");
        assert_eq!(live.offset_at(row, column), at(written));
    }
    // The same characters where they are open, now below nothing drawn.
    for (line, pairs) in [(2, &list[..]), (5, &rest[..3])] {
        page.cursor_on(line);
        let live = page.live();
        for (_, written) in pairs {
            let (row, column) = live.place(at(written));
            assert!(matches!(live.row(row), Some(Row::Open(_))), "{written:?}");
            assert_eq!(live.offset_at(row, column), at(written));
        }
    }
}

#[test]
fn right_of_a_row_is_the_end_of_what_it_shows() {
    let text = "a **b**  \nlink [c](#d)\n\none two three four\n\n| a | b |\n|---|---|\n| cccc | d |\n\n-\n\nabcdefghijklmnop\n";
    let page = Page::new(text, 12);
    let live = page.unopened();
    let rows = shown(&live);
    assert_eq!(rows[..7], ["a b", "link c", "", "one two", "three four", "", "a    │ b"]);
    let after = |needle: &str| text.find(needle).unwrap() + needle.len();
    assert_eq!(live.offset_at(0, 99), after("**b**  "), "past the marks and blanks not drawn");
    assert_eq!(live.offset_at(1, 99), after("(#d)"));
    assert_eq!(live.offset_at(3, 99), after("one two"));
    assert_eq!(live.place(after("one two")).0, 3, "still on its row");
    assert_eq!(live.offset_at(4, 99), after("four"));
    assert_eq!(live.offset_at(6, 3), after("| a"), "a cell's blanks are at its end");
    assert_eq!(live.offset_at(2, 0), after("(#d)\n"));
    // A word cut across rows: before its last character on the first.
    let cut = rows.iter().position(|row| row.starts_with("abc")).unwrap();
    assert_eq!(live.place(live.offset_at(cut, 99)).0, cut);
    assert_eq!(live.offset_at(cut + 1, 99), after("mnop"));
}

#[test]
fn up_and_down_keep_the_column_over_open_and_formatted_rows() {
    let text = "# abcdef\n\n**one** two three\nab\n- item text\n\n[x]: y\n\n\nlast line\n";
    let mut page = Page::new(text, 40);
    page.buffer.set_cursor(6);
    let mut places = vec![page.buffer.position(page.buffer.cursor())];
    while page.go(Motion::Down(1)) {
        places.push(page.buffer.position(page.buffer.cursor()));
    }
    let down = [(0, 6), (1, 0), (2, 6), (3, 2), (4, 6), (5, 0), (6, 6), (7, 0), (8, 0), (9, 6), (10, 0)];
    assert_eq!(places, down);
    let mut places = vec![page.buffer.position(page.buffer.cursor())];
    while page.go(Motion::Up(1)) {
        places.push(page.buffer.position(page.buffer.cursor()));
    }
    assert!(places.iter().rev().eq(&down), "{places:?}");
    assert_eq!(page.live().motion(Motion::Left), None, "by character, the buffer's own");
}

#[test]
fn a_page_lands_on_the_row_that_many_rows_away() {
    let text = "a\n\none two three four five six\n\n- x\n- y\n\n[z]: z\n";
    let mut page = Page::new(text, 12);
    assert_eq!(shown(&page.live()), ["»a", "", "one two", "three four", "five six", "", "• x", "• y"]);
    let offset = |needle: &str| text.find(needle).unwrap();
    page.go(Motion::Down(3));
    assert_eq!(page.buffer.cursor(), offset("three"), "a row inside a paragraph");
    page.cursor_on(0);
    page.go(Motion::Down(6));
    assert_eq!(page.buffer.cursor(), offset("- x"));
    page.go(Motion::Down(2));
    assert_eq!(page.buffer.cursor(), text.len(), "past the last row: the end");
    page.go(Motion::Up(2));
    assert_eq!(page.buffer.cursor(), offset("- x"));
    page.go(Motion::Up(99));
    assert_eq!(page.buffer.cursor(), 0);
}

#[test]
fn home_and_end_go_to_the_ends_of_the_row() {
    let text = "four **fives** and\n";
    let mut page = Page::new(text, 12);
    page.buffer.set_cursor(8);
    page.go(Motion::End);
    assert_eq!(page.buffer.cursor(), 14);
    assert_eq!(page.live().motion(Motion::End), None, "at the row's end already");
    page.go(Motion::Home);
    assert_eq!(page.buffer.cursor(), 5);
}

/// A document that cannot be edited has a cursor and nothing open.
#[test]
fn motions_pass_over_formatted_rows_where_nothing_opens() {
    let text = "# abcdef\n\n**one** two\n\n![i](p)\n\n| a | b |\n|---|---|\n| c | d |\n\n[x]: y\n";
    let mut page = Page::pictured(text, 40);
    let mut rows = Vec::new();
    page.buffer.set_cursor(5);
    loop {
        let live = page.unopened();
        let (row, _) = live.place(page.buffer.cursor());
        if rows.last() == Some(&row) {
            break;
        }
        rows.push(row);
        let (offset, goal) = live.motion(Motion::Down(1)).unwrap();
        page.buffer.go(offset, goal, false);
    }
    // The picture's second row is not a place of its own.
    assert_eq!(rows, [0, 1, 2, 3, 4, 6, 7, 8, 9]);
    for row in [8, 7, 6, 4, 3, 2, 1, 0] {
        let (offset, goal) = page.unopened().motion(Motion::Up(1)).unwrap();
        page.buffer.go(offset, goal, false);
        assert_eq!(page.unopened().place(offset).0, row);
    }
    assert_eq!(page.buffer.cursor(), 5, "the column it started at");
}

/// Walks down and back up through a page from its first character, at a
/// column, and says what is wrong with a view on the way.
fn walk(page: &mut Page, column: usize) -> Result<(), String> {
    let text = page.buffer.text().clone();
    let lines = page.buffer.lines();
    let start = page.live().offset_at(0, column);
    page.buffer.go(start, Some(column), false);
    for down in [true, false] {
        let mut opened: Vec<Range<usize>> = Vec::new();
        let mut before: Option<(usize, usize)> = None;
        loop {
            let live = page.live();
            let (_, open) = live.opened().ok_or("nothing is open")?;
            if opened.last() != Some(&open) {
                // In a long document the whole of it now and then.
                complete(&live, lines < 100 || opened.len().is_multiple_of(16))
                    .map_err(|said| format!("lines {open:?} open: {said}"))?;
                opened.push(open.clone());
            }
            // The next row of the same line, or the first of another's.
            let (row, _) = live.place(page.buffer.cursor());
            let here = match (live.row(row), live.cell()) {
                (Some(Row::Open(at)), _) => (at.line, at.bytes.start),
                (_, Some(cell)) if live.open_cell(row).is_some() => (cell.line, 0),
                _ => return Err(format!("row {row} is not open")),
            };
            if !open.contains(&here.0) {
                return Err(format!("the cursor is on line {}, open are {open:?}", here.0));
            }
            let follows = before.is_none_or(|before| if down { before < here } else { before > here });
            if !follows {
                return Err(format!("{here:?} comes after {before:?}"));
            }
            before = Some(here);
            let motion = if down { Motion::Down(1) } else { Motion::Up(1) };
            let (offset, goal) = live.motion(motion).ok_or("no motion by rows")?;
            if offset == page.buffer.cursor() {
                break;
            }
            page.buffer.go(offset, goal, false);
            let (now, _) = page.buffer.position(page.buffer.cursor());
            if now.abs_diff(here.0) > 1 {
                return Err(format!("from line {} to {now}", here.0));
            }
        }
        if !down {
            opened.reverse();
        }
        let mut next = 0;
        for open in &opened {
            if open.start != next {
                return Err(format!("line {next} is not open once: {open:?}, down {down}"));
            }
            next = open.end;
        }
        if next != lines {
            return Err(format!("{next} of {lines} lines open, down {down}"));
        }
    }
    if *page.buffer.text() == text { Ok(()) } else { Err("the text changed".into()) }
}

/// Every row of the layout is shown but those of what is open, which is
/// shown as written, whole. Counts them, or looks at each.
fn complete(live: &Live<'_>, each: bool) -> Result<(), String> {
    let (_, lines) = live.opened().ok_or("nothing is open")?;
    if let Some(cell) = live.cell() {
        // Its table is drawn whole, but for the cell's text.
        let rows = (0..live.total()).map(|row| live.row(row));
        if !rows.eq(live.layout.iter().map(|row| Some(Row::Layout(row)))) {
            return Err("a row of the layout is lost beside a cell".into());
        }
        let (row, _) = live.place(cell.caret);
        let raw = &live.buffer.text()[cell.shown.clone()];
        let whole = row_text(live, row).contains(&format!("›{raw}"));
        return if whole { Ok(()) } else { Err(format!("the cell {raw:?} is not written whole")) };
    }
    let pieces = &live.rendered.regions[live.rendered.lines[lines.start].region].pieces;
    let picture = |row: &document::Row| matches!(row, document::Row::Picture { .. } | document::Row::Note { .. });
    let kept = |row: &document::Row| !pieces.contains(&row.piece()) || picture(row);
    let (cursor, _) = live.place(live.buffer.cursor());
    let is_open = |row: &usize| matches!(live.row(*row), Some(Row::Open(_)));
    let first = (0..=cursor).rev().take_while(is_open).last().ok_or("the cursor's row is not open")?;
    let open: Vec<Row<'_>> = (first..live.total()).take_while(is_open).filter_map(|row| live.row(row)).collect();
    let from = live.layout.partition_point(|row| row.piece() < pieces.start);
    let gone = live.layout[from..].iter().take_while(|row| pieces.contains(&row.piece())).filter(|row| !kept(row));
    if live.total() != live.layout.len() - gone.count() + open.len() {
        return Err("a row of the layout is lost".into());
    }
    if each {
        let rows = (0..live.total()).filter_map(|row| match live.row(row) {
            Some(Row::Layout(row)) => Some(row),
            _ => None,
        });
        if !rows.eq(live.layout.iter().filter(|row| kept(row))) {
            return Err("the layout's rows are not all there, in order".into());
        }
    }
    let mut written = vec![String::new(); lines.len()];
    for row in &open {
        if let Row::Open(row) = row {
            let part = &live.buffer.line(row.line)[row.bytes.clone()];
            match row.line.checked_sub(lines.start).and_then(|line| written.get_mut(line)) {
                Some(line) => line.push_str(part),
                None if part.trim().is_empty() => {}
                None => return Err(format!("{part:?} is not open")),
            }
        }
    }
    let whole = written.into_iter().eq(lines.map(|line| live.buffer.line(line)));
    if whole { Ok(()) } else { Err("a line is not written whole".into()) }
}

/// Every place on screen leads to a byte that is on that row, and every
/// byte has a place. Looks at about `most` columns of a row.
fn both_ways(live: &Live<'_>, most: usize) -> Result<(), String> {
    for row in 0..live.total() {
        let text = row_text(live, row);
        let width = columns(text.trim_start_matches('»'));
        // Left of its text a wrapped row has only what the layout adds.
        let lead = match live.row(row) {
            Some(Row::Layout(row)) => {
                let spans = live.spans(row);
                let added = spans.iter().take_while(|span| span.source.is_none());
                added.map(|span| columns(&span.text)).sum()
            }
            _ => 0,
        };
        let inexact = match live.row(row) {
            Some(Row::Layout(row)) => {
                let spans = live.spans(row);
                let mut sources = spans.iter().filter(|span| span.source.is_some()).peekable();
                sources.peek().is_none() || sources.any(|span| !span.exact)
            }
            _ => false,
        };
        let picture = !matches!(live.row(row), Some(Row::Open(_) | Row::Layout(document::Row::Line(_))));
        for column in (0..=width).step_by((width / most).max(1)).chain([usize::MAX]) {
            let offset = live.offset_at(row, column);
            if !live.buffer.text().is_char_boundary(offset) {
                return Err(format!("{offset}, for row {row}, column {column}, is inside a character"));
            }
            let place = live.place(offset);
            let gap = text.is_empty();
            // Text drawn otherwise than written and cut in two has one place,
            // and a list mark drawn below a picture its picture's.
            let same = place.0 == row || place.0 < row && inexact;
            if !picture && !gap && (!same || place.1 > column.max(lead)) {
                return Err(format!("{text:?}, row {row}, column {column}: byte {offset} is at {place:?}"));
            }
        }
    }
    Ok(())
}

const ODD: [&str; 8] = [
    "```\n```\n\n~~~\n\n~~~\n# x\n[a]: b\n\n\n[a]: c\n\nz\n",
    "-\n  foo\n-\n\n- [x]\n  - - a `b\n      c` d\n1. x\n\n   > ```rs\n   > fn\n   > ```\n",
    "\n\n| a `x\\|y` | ![i](p) |\n|-|-|\n| [**l**](<u v> \"t\") |\n| | [r][q] | more |\n\n[q]: z\n",
    "a  \nb\\\nc &amp; \\* [x\ny](z\n\"t\") <http://e.x>\n![al `t`\nx](p)\n",
    "[![b](i)](l)\n- ![i](p)\n- [](u)\n\n[](#u)\n\n>\n\n> \n> [d]: e\n",
    "[^n] x\n\n[^n]: note\n    more\n\n    para\n<!-- a\n\n b\n",
    "- a\n\n\t\tcode\n\t \tmore\n\n<b>x</b>\n***\n---\n\n\n",
    "> [!NOTE]\n> a\n\n~~a~~ ` b ` `` ` `` `\nc\n`\r\n語語語語語 e\u{301}⚠\u{fe0f}\tz\n",
];

#[test]
fn odd_documents_are_walked_and_mapped_however_they_end() {
    for whole in ODD {
        for end in (0..=whole.len()).filter(|end| whole.is_char_boundary(*end)) {
            let text = &whole[..end];
            for mut page in [Page::new(text, 8), Page::pictured(text, 40)] {
                for column in [0, 5, 60] {
                    walk(&mut page, column).unwrap_or_else(|said| panic!("{text:?}, column {column}: {said}"));
                }
                both_ways(&page.unopened(), usize::MAX).unwrap_or_else(|said| panic!("{text:?}: {said}"));
                // With each line open, for the whole of it.
                let lines = if end == whole.len() { page.buffer.lines() } else { 0 };
                for line in 0..lines {
                    page.cursor_on(line);
                    both_ways(&page.live(), usize::MAX).unwrap_or_else(|said| panic!("{text:?}, line {line}: {said}"));
                }
            }
        }
    }
}

/// 024 Acceptance 2.
#[test]
fn down_and_up_through_every_document_opens_each_line_once_and_loses_no_row() {
    samples::each_document(|text| {
        for (width, column) in [(100, 0), (40, 30)] {
            let mut page = Page::new(text, width);
            walk(&mut page, column).map_err(|said| format!("at {width}, column {column}: {said}"))?;
            both_ways(&page.unopened(), 4)?;
        }
        Ok(())
    });
}
