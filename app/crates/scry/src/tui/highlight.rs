//! Highlighting through `syntect`'s grammars, with `two-face`'s extra
//! syntaxes and its ANSI theme, which uses the terminal's own palette so
//! light and dark terminals both read well. Scry's span adapter turns
//! syntect's styles into Ratatui spans for code blocks, Source and Diff.
//! Work is bounded: very long lines and very large texts are shown plain,
//! and a stop flag ends a highlight early when its job is cancelled.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, Theme};
use syntect::parsing::{SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

/// Lines longer than this are shown plain: regex grammars can be slow on them.
pub const MAX_LINE: usize = 2000;
/// Texts larger than this are shown plain.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

/// A cancellation flag a highlight checks between lines.
#[derive(Clone, Copy)]
pub struct Stop<'a>(Option<&'a AtomicBool>);

impl<'a> Stop<'a> {
    pub fn never() -> Self {
        Self(None)
    }

    pub fn on(flag: &'a AtomicBool) -> Self {
        Self(Some(flag))
    }

    pub fn stopped(self) -> bool {
        self.0.is_some_and(|flag| flag.load(Ordering::Relaxed))
    }
}

fn assets() -> &'static (SyntaxSet, Theme) {
    static ASSETS: OnceLock<(SyntaxSet, Theme)> = OnceLock::new();
    ASSETS.get_or_init(|| {
        let themes = two_face::theme::extra();
        (two_face::syntax::extra_newlines(), themes.get(two_face::theme::EmbeddedThemeName::Ansi).clone())
    })
}

/// The syntax for a language token or file extension, such as `rust`,
/// `rs` or `toml`.
pub fn syntax_for(hint: &str) -> Option<&'static SyntaxReference> {
    if hint.is_empty() {
        return None;
    }
    let (set, _) = assets();
    set.find_syntax_by_token(hint).or_else(|| set.find_syntax_by_extension(&hint.to_ascii_lowercase()))
}

/// A syntect color in the ANSI theme: alpha 0 carries a palette index in
/// red, alpha 1 the terminal's default.
fn color(color: syntect::highlighting::Color) -> Option<Color> {
    match color.a {
        0 => Some(Color::Indexed(color.r)),
        1 => None,
        _ => Some(Color::Rgb(color.r, color.g, color.b)),
    }
}

fn style(syntect: syntect::highlighting::Style) -> Style {
    let mut style = Style::new();
    if let Some(fg) = color(syntect.foreground) {
        style = style.fg(fg);
    }
    if syntect.font_style.contains(FontStyle::BOLD) {
        style = style.add_modifier(Modifier::BOLD);
    }
    if syntect.font_style.contains(FontStyle::ITALIC) {
        style = style.add_modifier(Modifier::ITALIC);
    }
    if syntect.font_style.contains(FontStyle::UNDERLINE) {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    style
}

fn plain(line: &str) -> Line<'static> {
    Line::from(line.trim_end_matches(['\n', '\r']).to_string())
}

/// One line through a highlighter, or plain when it is too long or fails.
fn one(highlighter: Option<&mut HighlightLines<'_>>, line: &str) -> Line<'static> {
    let (set, _) = assets();
    match highlighter {
        Some(highlighter) if line.len() <= MAX_LINE => match highlighter.highlight_line(line, set) {
            Ok(ranges) => Line::from(
                ranges
                    .into_iter()
                    .map(|(syntect, text)| {
                        Span::styled(text.trim_end_matches(['\n', '\r']).to_string(), style(syntect))
                    })
                    .filter(|span| !span.content.is_empty())
                    .collect::<Vec<_>>(),
            ),
            Err(_) => plain(line),
        },
        _ => plain(line),
    }
}

/// `text` highlighted for `hint`, one Ratatui line per line of text;
/// plain when no syntax matches or the text is too large. A stop returns
/// what is done so far.
pub fn lines(text: &str, hint: &str, stop: &Stop<'_>) -> Vec<Line<'static>> {
    let (_, theme) = assets();
    let syntax = if text.len() > MAX_BYTES { None } else { syntax_for(hint) };
    let mut highlighter = syntax.map(|syntax| HighlightLines::new(syntax, theme));
    let mut out = Vec::new();
    for line in LinesWithEndings::from(text) {
        if stop.stopped() {
            break;
        }
        out.push(one(highlighter.as_mut(), line));
    }
    out
}

/// A unified patch: added lines green, removed red, hunk headers cyan, and
/// their text highlighted for `hint`. Each side keeps its own highlighter,
/// fed context lines too, so a grammar's state follows that side's text.
pub fn diff(patch: &str, hint: &str, color: bool, stop: &Stop<'_>) -> Vec<Line<'static>> {
    let (_, theme) = assets();
    let syntax = if patch.len() > MAX_BYTES || !color { None } else { syntax_for(hint) };
    let mut new_side = syntax.map(|syntax| HighlightLines::new(syntax, theme));
    let mut old_side = syntax.map(|syntax| HighlightLines::new(syntax, theme));
    let tint = |fg: Color| if color { Style::new().fg(fg) } else { Style::new() };
    let mut out = Vec::new();
    let mut header = true;
    for line in LinesWithEndings::from(patch) {
        if stop.stopped() {
            break;
        }
        let bare = line.trim_end_matches(['\n', '\r']);
        if bare.starts_with("@@") {
            header = false;
            out.push(Line::from(Span::styled(bare.to_string(), tint(Color::Cyan))));
            continue;
        }
        if header {
            out.push(Line::from(Span::styled(bare.to_string(), Style::new().add_modifier(Modifier::BOLD))));
            continue;
        }
        let (mark, rest) = bare.split_at(bare.chars().next().map_or(0, char::len_utf8));
        let body = &line[mark.len()..];
        let (mark_style, highlighted) = match mark {
            "+" => (tint(Color::Green), one(new_side.as_mut(), body)),
            "-" => (tint(Color::Red), one(old_side.as_mut(), body)),
            " " => {
                let _ = one(old_side.as_mut(), body);
                (Style::new(), one(new_side.as_mut(), body))
            }
            _ => (Style::new().add_modifier(Modifier::DIM), Line::from(rest.to_string())),
        };
        let mut spans = vec![Span::styled(mark.to_string(), mark_style.add_modifier(Modifier::BOLD))];
        if syntax.is_some() {
            spans.extend(highlighted.spans);
        } else {
            spans.push(Span::styled(rest.to_string(), mark_style));
        }
        out.push(Line::from(spans));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_highlighted_and_unknown_languages_stay_plain() {
        let code = "fn main() {\n    println!(\"hi\");\n}\n";
        let lines = lines(code, "rust", &Stop::never());
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].to_string(), "fn main() {");
        assert!(lines[0].spans.iter().any(|span| span.style.fg.is_some()), "{:?}", lines[0]);
        let toml = super::lines("[a]\nb = 1\n", "toml", &Stop::never());
        assert!(toml[1].spans.len() > 1, "two-face adds TOML: {:?}", toml[1]);
        let plain = super::lines("just text\n", "no-such-language", &Stop::never());
        assert_eq!(plain[0].spans.len(), 1);
        assert!(plain[0].spans[0].style.fg.is_none());
    }

    #[test]
    fn the_sandbox_fixtures_rust_and_python_files_highlight() {
        let rust = include_str!("../../../../integration-tests/fixtures/repo/src/routes.rs");
        let python = include_str!("../../../../integration-tests/fixtures/repo/tools/tasks.py");
        for (text, hint) in [(rust, "rs"), (python, "py")] {
            let lines = lines(text, hint, &Stop::never());
            assert_eq!(lines.len(), text.lines().count());
            let colored = lines.iter().filter(|line| line.spans.iter().any(|span| span.style.fg.is_some())).count();
            let written = text.lines().filter(|line| !line.trim().is_empty()).count();
            assert!(colored * 2 > written, "{hint}: {colored} of {written} lines colored");
        }
    }

    #[test]
    fn a_stop_ends_early_and_long_lines_are_plain() {
        let flag = AtomicBool::new(true);
        assert_eq!(lines("a\nb\n", "rust", &Stop::on(&flag)).len(), 0);
        let long = format!("let x = \"{}\";\n", "y".repeat(MAX_LINE));
        let lines = lines(&long, "rust", &Stop::never());
        assert_eq!(lines[0].spans.len(), 1);
    }

    #[test]
    fn a_patch_colors_each_side() {
        let patch = "diff --git a/x.rs b/x.rs\n--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-let a = 1;\n+let a = 2;\n same\n";
        let lines = diff(patch, "rs", true, &Stop::never());
        assert_eq!(lines.len(), 7);
        assert_eq!(lines[3].spans[0].style.fg, Some(Color::Cyan));
        assert_eq!(lines[4].spans[0].content, "-");
        assert_eq!(lines[4].spans[0].style.fg, Some(Color::Red));
        assert_eq!(lines[5].spans[0].style.fg, Some(Color::Green));
        assert_eq!(lines[5].to_string(), "+let a = 2;");
        let bare = diff(patch, "rs", false, &Stop::never());
        assert!(bare.iter().flat_map(|line| &line.spans).all(|span| span.style.fg.is_none()));
    }
}
