//! A screen as HTML: each row of a [`Shot`] at the terminal's cell grid,
//! with its colours, bold, italic, underline, reverse, dim, hidden and
//! strike, and the review page that shows many of them. Nothing refers to
//! anything outside the page, so it opens offline.

use std::fmt::Write;

use scryne_protocol::screen::{Color, Rgb, Run, Screen, flags};

use crate::shot::Shot;

/// The fragment's own style: every cell an inline block as wide as its
/// columns and as tall as a row, so glyphs a font draws wider or narrower
/// than a column keep to the grid, and backgrounds fill whole cells.
const STYLE: &str = "<style>\
.scryne-capture{display:inline-block;font-family:ui-monospace,'DejaVu Sans Mono',Menlo,Consolas,monospace;\
font-size:14px;line-height:1.2em}\
.scryne-capture>div{height:1.2em;white-space:pre}\
.scryne-capture span{display:inline-block;height:1.2em;vertical-align:top}\
.scryne-capture .cursor{outline:1px solid;outline-offset:-1px}\
</style>";

/// The review page's own style.
const PAGE_STYLE: &str = "<style>\
body{background:#202020;color:#d8d8d8;font-family:system-ui,sans-serif;margin:2em}\
a{color:#8cc4ff}\
h2{font-size:1em;font-weight:600;margin:2.5em 0 .5em}\
.missing{color:#ff9090}\
</style>";

/// Text with HTML's special characters escaped, for an element's content
/// or a quoted attribute.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            c => escaped.push(c),
        }
    }
    escaped
}

fn hex(Rgb(r, g, b): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// A run's colour: from the palette, the run itself, or the default.
fn colour(color: Option<&Color>, screen: &Screen, default: Rgb) -> Rgb {
    match color {
        None => default,
        Some(Color::Index(index)) => screen.palette.get(usize::from(*index)).copied().unwrap_or(default),
        Some(&Color::Rgb(r, g, b)) => Rgb(r, g, b),
    }
}

/// The colour halfway from `a` to `b`.
fn halfway(Rgb(r, g, b): Rgb, to: Rgb) -> Rgb {
    Rgb(u8::midpoint(r, to.0), u8::midpoint(g, to.1), u8::midpoint(b, to.2))
}

/// A run's look as style declarations, each starting with `;`: what
/// differs from the screen's default colours, and the attributes.
fn look(run: &Run, screen: &Screen) -> String {
    let flags = run.flags.unwrap_or(0);
    let has = |flag: u32| flags & flag != 0;
    let mut fg = colour(run.fg.as_ref(), screen, screen.default_foreground);
    let mut bg = colour(run.bg.as_ref(), screen, screen.default_background);
    if has(flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if has(flags::DIM) {
        fg = halfway(fg, bg);
    }
    if has(flags::HIDDEN) {
        fg = bg;
    }
    let mut style = String::new();
    if fg != screen.default_foreground {
        let _ = write!(style, ";color:{}", hex(fg));
    }
    if bg != screen.default_background {
        let _ = write!(style, ";background:{}", hex(bg));
    }
    if has(flags::BOLD) {
        style.push_str(";font-weight:bold");
    }
    if has(flags::ITALIC) {
        style.push_str(";font-style:italic");
    }
    let mut lines = Vec::new();
    if has(flags::UNDERLINE | flags::DOUBLE_UNDERLINE) {
        lines.push("underline");
    }
    if has(flags::STRIKE) {
        lines.push("line-through");
    }
    if has(flags::DOUBLE_UNDERLINE) {
        lines.push("double");
    }
    if !lines.is_empty() {
        let _ = write!(style, ";text-decoration:{}", lines.join(" "));
    }
    style
}

/// The span being gathered: narrow ASCII cells with one look.
#[derive(Default)]
struct Span {
    look: String,
    columns: u32,
    text: String,
}

/// Writes one span to `out`.
fn span(out: &mut String, cursor: bool, columns: u32, look: &str, text: &str) {
    let class = if cursor { r#" class="cursor""# } else { "" };
    let _ = write!(out, r#"<span{class} style="width:{columns}ch{look}">{}</span>"#, escape(text));
}

/// `shot`'s rows as an HTML fragment that shows alone or within a page:
/// one `div` per row, one per line, at the terminal's cell grid. Narrow
/// ASCII cells with one look share a span; any other cell, and the cell
/// under a visible cursor, has its own.
pub fn fragment(shot: &Shot) -> String {
    let screen = &shot.screen;
    let cursor = &screen.cursor;
    let (fg, bg) = (hex(screen.default_foreground), hex(screen.default_background));
    let mut out = format!("{STYLE}\n");
    let _ =
        write!(out, r#"<div class="scryne-capture" style="width:{}ch;color:{fg};background:{bg}">"#, screen.size.cols);
    out.push('\n');
    for (index, row) in shot.rows().iter().enumerate() {
        let index = u32::try_from(index).expect("a terminal's rows fit u32");
        let under =
            |col: u32, width: u32| cursor.visible && cursor.row == index && (col..col + width).contains(&cursor.col);
        out.push_str("<div>");
        let mut gathered = Span::default();
        let mut col = 0;
        for run in &row.runs {
            let look = look(run, screen);
            let width = u32::from(run.width.unwrap_or(1));
            for text in crate::shot::texts(run) {
                let cursor = under(col, width);
                let own = cursor || width != 1 || !text.is_ascii();
                if own || gathered.look != look {
                    if gathered.columns > 0 {
                        span(&mut out, false, gathered.columns, &gathered.look, &gathered.text);
                    }
                    gathered = Span { look: look.clone(), ..Span::default() };
                }
                if own {
                    span(&mut out, cursor, width, &look, &text);
                } else {
                    gathered.columns += 1;
                    gathered.text.push_str(&text);
                }
                col += width;
            }
        }
        if gathered.columns > 0 {
            span(&mut out, false, gathered.columns, &gathered.look, &gathered.text);
        }
        out.push_str("</div>\n");
    }
    out.push_str("</div>\n");
    out
}

/// One capture on the review page.
pub struct Entry<'a> {
    pub script: &'a str,
    /// The theme of the run that took it, for a script that runs under
    /// several.
    pub theme: Option<&'a str>,
    pub capture: &'a str,
    /// The capture's fragment, or none when it has not been written.
    pub fragment: Option<&'a str>,
}

/// The review page: every entry in order, under its script's, its theme's
/// and its own name, with a list of them at the top. Entries come grouped:
/// a script's captures, theme by theme.
pub fn page(entries: &[Entry]) -> String {
    let mut out = String::from("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    let _ = write!(out, "<title>Scryne review captures</title>\n{PAGE_STYLE}\n</head>\n<body>\n");
    out.push_str("<h1>Scryne review captures</h1>\n<ol>\n");
    let named = |entry: &Entry| {
        let (script, capture) = (escape(entry.script), escape(entry.capture));
        match entry.theme.map(escape) {
            Some(theme) => (format!("{script}.{capture}.{theme}"), format!("{script} › {theme} › {capture}")),
            None => (format!("{script}.{capture}"), format!("{script} › {capture}")),
        }
    };
    for entry in entries {
        let (id, label) = named(entry);
        let _ = writeln!(out, "<li><a href=\"#{id}\">{label}</a></li>");
    }
    out.push_str("</ol>\n");
    for entry in entries {
        let (id, label) = named(entry);
        let _ = write!(out, "<section id=\"{id}\">\n<h2>{label}</h2>\n");
        match entry.fragment {
            Some(fragment) => out.push_str(fragment),
            None => out.push_str("<p class=\"missing\">This capture is not in this directory yet.</p>\n"),
        }
        out.push_str("</section>\n");
    }
    out.push_str("</body>\n</html>\n");
    out
}

#[cfg(test)]
mod tests {
    use scryne_protocol::screen::RowData;

    use super::*;
    use crate::shot::sample;

    fn run(n: u32, text: &str) -> Run {
        Run { n, text: Some(text.into()), ..Run::default() }
    }

    /// The fragment's rows: the lines that hold one row each.
    fn rows(html: &str) -> Vec<&str> {
        html.lines().filter(|line| line.starts_with("<div><span")).collect()
    }

    /// The columns a row's spans cover.
    fn columns(row: &str) -> u32 {
        row.split("width:").skip(1).map(|rest| rest.split("ch").next().unwrap().parse::<u32>().unwrap()).sum()
    }

    #[test]
    fn text_is_escaped() {
        assert_eq!(escape(r#"<a href="x">&'</a>"#), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;");
        assert_eq!(escape("plain ▸ text"), "plain ▸ text");
    }

    #[test]
    fn every_row_covers_the_grid_with_wide_and_non_ascii_cells_alone() {
        let wide = Run { n: 1, text: Some("界".into()), width: Some(2), ..Run::default() };
        let mut shot = sample(vec![
            RowData { wrapped: false, runs: vec![run(1, "▸"), Run { n: 1, ..Run::default() }, wide, run(2, "ok")] },
            RowData { wrapped: false, runs: vec![run(4, "a<b>"), Run { n: 2, ..Run::default() }] },
        ]);
        shot.screen.cursor.visible = false;
        let html = fragment(&shot);
        let rows = rows(&html);
        assert_eq!(rows.len(), 2, "{html}");
        assert!(rows.iter().all(|row| columns(row) == 6), "{html}");
        assert!(html.contains(r#"<span style="width:1ch">▸</span>"#), "{html}");
        assert!(html.contains(r#"<span style="width:2ch">界</span>"#), "{html}");
        // Narrow ASCII cells with the same look share a span, across runs.
        assert!(html.contains(r#"<span style="width:6ch">a&lt;b&gt;  </span>"#), "{html}");
        assert!(html.contains(r#"class="scryne-capture" style="width:6ch;color:#ffffff;background:#000000""#));
    }

    #[test]
    fn colours_come_from_the_palette_or_the_run_and_attributes_become_styles() {
        let mut shot = sample(vec![RowData {
            wrapped: false,
            runs: vec![
                Run { fg: Some(Color::Index(1)), flags: Some(flags::BOLD), ..run(1, "r") },
                Run { fg: Some(Color::Rgb(1, 2, 3)), bg: Some(Color::Index(2)), ..run(1, "g") },
                Run { fg: Some(Color::Index(1)), flags: Some(flags::INVERSE), ..run(1, "i") },
                Run { flags: Some(flags::ITALIC | flags::UNDERLINE), ..run(1, "u") },
                Run { flags: Some(flags::DIM), ..run(1, "d") },
                Run { flags: Some(flags::HIDDEN | flags::STRIKE), ..run(1, "h") },
            ],
        }]);
        shot.screen.palette[1] = Rgb(0xaa, 0, 0);
        shot.screen.palette[2] = Rgb(0, 0xbb, 0);
        shot.screen.cursor.visible = false;
        let html = fragment(&shot);
        for span in [
            r#"<span style="width:1ch;color:#aa0000;font-weight:bold">r</span>"#,
            r#"<span style="width:1ch;color:#010203;background:#00bb00">g</span>"#,
            // Reverse swaps the colours.
            r#"<span style="width:1ch;color:#000000;background:#aa0000">i</span>"#,
            r#"<span style="width:1ch;font-style:italic;text-decoration:underline">u</span>"#,
            // Dim is halfway to the background.
            r#"<span style="width:1ch;color:#7f7f7f">d</span>"#,
            // Hidden text takes the background's colour.
            r#"<span style="width:1ch;color:#000000;text-decoration:line-through">h</span>"#,
        ] {
            assert!(html.contains(span), "{span} in {html}");
        }
    }

    #[test]
    fn a_visible_cursor_marks_its_cell() {
        let mut shot = sample(vec![RowData { wrapped: false, runs: vec![run(3, "abc")] }]);
        shot.screen.cursor.col = 1;
        let html = fragment(&shot);
        assert!(
            html.contains(r#"<span style="width:1ch">a</span><span class="cursor" style="width:1ch">b</span>"#),
            "{html}"
        );
        shot.screen.cursor.visible = false;
        assert!(fragment(&shot).contains(r#"<span style="width:3ch">abc</span>"#));
    }

    #[test]
    fn the_page_lists_and_shows_each_capture_in_order_with_nothing_from_outside() {
        let page = page(&[
            Entry { script: "01-first", theme: None, capture: "start", fragment: Some("<p>one</p>") },
            Entry { script: "02-<menu>", theme: None, capture: "open", fragment: None },
        ]);
        assert!(page.starts_with("<!DOCTYPE html>"), "{page}");
        let heading = |label: &str| page.find(&format!("<h2>{label}</h2>")).unwrap();
        let first = page.find("<p>one</p>").unwrap();
        assert!(heading("01-first › start") < first && first < heading("02-&lt;menu&gt; › open"), "{page}");
        assert!(page.contains(r##"<a href="#02-&lt;menu&gt;.open">02-&lt;menu&gt; › open</a>"##), "{page}");
        assert!(page.contains("not in this directory yet"), "{page}");
        assert!(!page.contains("://") && !page.contains("src=") && !page.contains("@import"), "{page}");
    }

    #[test]
    fn a_themed_capture_is_named_and_linked_with_its_theme() {
        let page = page(&[
            Entry { script: "16-tabs", theme: Some("tokyo-night"), capture: "hover", fragment: Some("<p>dark</p>") },
            Entry { script: "16-tabs", theme: Some("terminal"), capture: "hover", fragment: Some("<p>ansi</p>") },
        ]);
        let heading = |label: &str| page.find(&format!("<h2>{label}</h2>")).unwrap();
        assert!(heading("16-tabs › tokyo-night › hover") < heading("16-tabs › terminal › hover"), "{page}");
        assert!(page.contains(r##"<a href="#16-tabs.hover.terminal">16-tabs › terminal › hover</a>"##), "{page}");
        assert!(page.contains(r#"<section id="16-tabs.hover.tokyo-night">"#), "{page}");
    }
}
