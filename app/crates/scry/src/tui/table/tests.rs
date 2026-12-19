//! Model tests for CSV and TSV tables in Preview (spec 023, Acceptance 1):
//! the header and rows read with their bytes, a long column cut at a third
//! of the view, and the notice row of a table cut short.

use super::*;

fn texts(rendered: &Rendered) -> Vec<String> {
    rendered
        .pieces
        .iter()
        .map(|piece| match piece {
            Piece::Line(line) => line.text(),
            Piece::Visual(_) => String::new(),
        })
        .collect()
}

/// A CSV of a header and `rows` records.
fn numbered(rows: usize) -> String {
    let lines: Vec<String> = (1..=rows).map(|n| format!("{n},{}\n", n * n)).collect();
    format!("n,square\n{}", lines.concat())
}

#[test]
fn records_are_read_with_their_bytes_quotes_and_ragged_rows() {
    let text = "name,note\r\n\"Ada, Countess\",\"said \"\"hi\"\"\nthen left\"\nBob\n\nCy,x,extra";
    let table = read(text, Delimiter::Comma).expect("it reads");
    let header = table.header.as_ref().unwrap();
    assert_eq!(header.fields, ["name", "note"]);
    assert_eq!(&text[header.source.clone()], "name,note");
    assert_eq!(table.rows[0].fields, ["Ada, Countess", "said \"hi\"\nthen left"]);
    assert_eq!(&text[table.rows[0].source.clone()], "\"Ada, Countess\",\"said \"\"hi\"\"\nthen left\"");
    assert_eq!(table.rows[1].fields, ["Bob"]);
    assert_eq!(table.rows[2].fields, ["Cy", "x", "extra"], "a blank line is no record");
    assert_eq!(&text[table.rows[2].source.clone()], "Cy,x,extra");
    assert_eq!(table.total, 3, "records after the header");

    // A TSV field is as written: quotes are text, commas are not breaks.
    let table = read("a\tb\n\"x, y\"\t2\n", Delimiter::Tab).expect("it reads");
    assert_eq!(table.rows[0].fields, ["\"x, y\"", "2"]);
    assert_eq!(read("", Delimiter::Comma).expect("empty reads"), Table::default());

    assert_eq!(Delimiter::of("/d/rows.CSV"), Some(Delimiter::Comma));
    assert_eq!(Delimiter::of(r"C:\d\rows.tsv"), Some(Delimiter::Tab));
    assert_eq!(Delimiter::of("rows.json"), None);
}

#[test]
fn a_long_column_is_cut_at_a_third_of_the_view_and_the_header_is_on_the_strip() {
    let styles = Styles::terminal(true);
    let long = "x".repeat(40);
    let text = format!("id,description,ok\n1,{long},yes\n22,short,no\n");
    let rendered = render(&text, Delimiter::Comma, false, 30, &styles);
    // A third of 30 is 10: the long column cut there with `…`; the others
    // as wide as their widest cell, one-cell gaps between.
    assert_eq!(
        texts(&rendered),
        ["id│descripti…│ok ", "1 │xxxxxxxxx…│yes", "22│short     │no"],
        "the last column is padded only on the header's strip"
    );
    let Piece::Line(head) = &rendered.pieces[0] else { panic!() };
    let strip = styles.ground(Role::SurfaceStrip);
    assert!(head.spans.iter().all(|span| span.style.bg == strip.bg), "the header row is on the strip");
    assert_eq!(head.spans[0].style, styles.of(Role::Title).patch(strip));
    assert_eq!(head.spans[1].style, styles.of(Role::Divider).patch(strip));
    let Piece::Line(row) = &rendered.pieces[1] else { panic!() };
    assert_eq!(row.spans[0].style, styles.of(Role::Text));
    assert_eq!(row.spans.iter().find(|span| span.text == "│").map(|span| span.style), Some(styles.of(Role::Divider)));
    // Each line shows its record's bytes; the table scrolls sideways with
    // its bar on the bottom row.
    assert_eq!(row.source().map(|range| &text[range]), Some(&*format!("1,{long},yes")));
    assert_eq!(rendered.pinned, Some(0));
    let wide = render(&text, Delimiter::Comma, false, 9, &styles);
    assert_eq!(wide.wide().keys().copied().collect::<Vec<_>>(), [0], "wider than the view, it scrolls sideways");

    // In ASCII the gap is `|` and the cut `...`; a field's line break is a space.
    let ascii = render("a,b\n\"one\ntwo\",abcdefghijkl\n", Delimiter::Comma, true, 30, &styles);
    assert_eq!(texts(&ascii), ["a      |b         ", "one two|abcdefg..."]);
}

#[test]
fn a_table_cut_short_ends_with_the_notice_and_one_shown_whole_has_none() {
    let styles = Styles::terminal(false);
    let text = numbered(1001);
    let rendered = render(&text, Delimiter::Comma, false, 80, &styles);
    let lines = texts(&rendered);
    assert_eq!(lines.len(), 1 + 1000 + 1, "the header, 1000 rows, the notice");
    assert_eq!(lines[1000].trim_end(), "1000│1000000");
    assert_eq!(lines.last().map(String::as_str), Some("Showing 1,000 of 1,001 rows · Source shows all"));
    let Some(Piece::Line(last)) = rendered.pieces.last() else { panic!() };
    assert_eq!(last.spans[0].style, styles.of(Role::TextMuted));
    // It stands for the rows not shown: a position past the table lands on it.
    let past = text.find("1001,").unwrap();
    assert_eq!(rendered.piece_at(past), Some(1001));
    assert_eq!(rendered.piece_at(text.len() - 1), Some(1001));

    let whole = render(&numbered(1000), Delimiter::Comma, false, 80, &styles);
    let lines = texts(&whole);
    assert_eq!(lines.len(), 1 + 1000);
    assert!(!lines.iter().any(|line| line.contains("Showing")), "no notice");

    assert_eq!(notice(1000, 48_213).as_deref(), Some("Showing 1,000 of 48,213 rows · Source shows all"));
    assert_eq!(notice(3, 3), None);
}
