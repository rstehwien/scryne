//! Highlighting through `syntect`'s grammars, with `two-face`'s extra
//! syntaxes, in the active theme's syntax theme ([`Styles::syntax_theme`]):
//! `terminal`'s is the ANSI theme, which uses the terminal's own palette so
//! light and dark terminals both read well. Spans for code blocks, Source
//! and Diff take syntect's styles through [`style::syntax`].
//! Work is bounded: very long lines and very large texts are shown plain,
//! and a stop flag ends a highlight early when its job is cancelled.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::parsing::{SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

use super::style::{self, Role, Styles};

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

fn syntaxes() -> &'static SyntaxSet {
    static SYNTAXES: OnceLock<SyntaxSet> = OnceLock::new();
    SYNTAXES.get_or_init(two_face::syntax::extra_newlines)
}

/// What the language chip says of text no syntax matches.
pub const PLAIN: &str = "Plain Text";

/// The syntax for a syntax's name, as Set language… keeps it, or a
/// language token or file extension, such as `Rust`, `rust`, `rs` or `toml`.
pub fn syntax_for(hint: &str) -> Option<&'static SyntaxReference> {
    if hint.is_empty() {
        return None;
    }
    let set = syntaxes();
    set.find_syntax_by_name(hint)
        .or_else(|| set.find_syntax_by_token(hint))
        .or_else(|| set.find_syntax_by_extension(&hint.to_ascii_lowercase()))
}

/// The names of the syntaxes Scry knows, as Set language… lists them:
/// by name, ignoring case, those only other grammars use left out.
pub fn names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> =
        syntaxes().syntaxes().iter().filter(|syntax| !syntax.hidden).map(|syntax| syntax.name.as_str()).collect();
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup();
    names
}

fn plain(line: &str) -> Line<'static> {
    Line::from(line.trim_end_matches(['\n', '\r']).to_string())
}

/// One line through a highlighter, or plain when it is too long or fails.
fn one(highlighter: Option<&mut HighlightLines<'_>>, line: &str) -> Line<'static> {
    let set = syntaxes();
    match highlighter {
        Some(highlighter) if line.len() <= MAX_LINE => match highlighter.highlight_line(line, set) {
            Ok(ranges) => Line::from(
                ranges
                    .into_iter()
                    .map(|(syntect, text)| {
                        Span::styled(text.trim_end_matches(['\n', '\r']).to_string(), style::syntax(syntect))
                    })
                    .filter(|span| !span.content.is_empty())
                    .collect::<Vec<_>>(),
            ),
            Err(_) => plain(line),
        },
        _ => plain(line),
    }
}

/// `text` highlighted for `hint` in the theme's syntax colours, one
/// Ratatui line per line of text; plain when no syntax matches or the text
/// is too large. A stop returns what is done so far.
pub fn lines(text: &str, hint: &str, styles: &Styles, stop: &Stop<'_>) -> Vec<Line<'static>> {
    let theme = styles.syntax_theme();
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

/// A unified patch: added lines in `diff.added`, removed in `diff.removed`,
/// hunk headers in `text.accent`, and their text highlighted for `hint`
/// on their role's background. Each side keeps its own highlighter, fed
/// context lines too, so a grammar's state follows that side's text.
pub fn diff(patch: &str, hint: &str, styles: &Styles, stop: &Stop<'_>) -> Vec<Line<'static>> {
    let theme = styles.syntax_theme();
    let syntax = if patch.len() > MAX_BYTES || !styles.color() { None } else { syntax_for(hint) };
    let mut new_side = syntax.map(|syntax| HighlightLines::new(syntax, theme));
    let mut old_side = syntax.map(|syntax| HighlightLines::new(syntax, theme));
    let mut out = Vec::new();
    let mut header = true;
    for line in LinesWithEndings::from(patch) {
        if stop.stopped() {
            break;
        }
        let bare = line.trim_end_matches(['\n', '\r']);
        if bare.starts_with("@@") {
            header = false;
            out.push(Line::from(Span::styled(bare.to_string(), styles.of(Role::TextAccent))));
            continue;
        }
        if header {
            out.push(Line::from(Span::styled(bare.to_string(), styles.of(Role::Title))));
            continue;
        }
        let (mark, rest) = bare.split_at(bare.chars().next().map_or(0, char::len_utf8));
        let body = &line[mark.len()..];
        let (role, highlighted) = match mark {
            "+" => (Role::DiffAdded, one(new_side.as_mut(), body)),
            "-" => (Role::DiffRemoved, one(old_side.as_mut(), body)),
            " " => {
                let _ = one(old_side.as_mut(), body);
                (Role::Text, one(new_side.as_mut(), body))
            }
            _ => (Role::TextMuted, Line::from(rest.to_string())),
        };
        let mark_style = styles.of(role);
        let mut spans = vec![Span::styled(mark.to_string(), mark_style.add_modifier(Modifier::BOLD))];
        if syntax.is_some() {
            spans.extend(highlighted.spans.into_iter().map(|span| {
                let style = styles.under(role, span.style);
                span.style(style)
            }));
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
        let lines = lines(code, "rust", &Styles::terminal(true), &Stop::never());
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].to_string(), "fn main() {");
        assert!(lines[0].spans.iter().any(|span| span.style.fg.is_some()), "{:?}", lines[0]);
        let toml = super::lines("[a]\nb = 1\n", "toml", &Styles::terminal(true), &Stop::never());
        assert!(toml[1].spans.len() > 1, "two-face adds TOML: {:?}", toml[1]);
        let plain = super::lines("just text\n", "no-such-language", &Styles::terminal(true), &Stop::never());
        assert_eq!(plain[0].spans.len(), 1);
        assert!(plain[0].spans[0].style.fg.is_none());
    }

    /// Go to line and language 4: the syntaxes Set language… lists, each
    /// found again by the name it keeps.
    #[test]
    fn every_listed_syntax_is_found_by_its_name() {
        let names = names();
        assert!(names.contains(&"Rust") && names.contains(&"TOML") && names.contains(&PLAIN), "{names:?}");
        assert!(names.windows(2).all(|pair| pair[0].to_lowercase() <= pair[1].to_lowercase()), "by name");
        for name in names {
            assert_eq!(syntax_for(name).map(|syntax| syntax.name.as_str()), Some(name));
        }
    }

    #[test]
    fn the_sandbox_fixtures_rust_and_python_files_highlight() {
        let rust = include_str!("../../../../integration-tests/fixtures/repo/src/routes.rs");
        let python = include_str!("../../../../integration-tests/fixtures/repo/tools/tasks.py");
        for (text, hint) in [(rust, "rs"), (python, "py")] {
            let lines = lines(text, hint, &Styles::terminal(true), &Stop::never());
            assert_eq!(lines.len(), text.lines().count());
            let colored = lines.iter().filter(|line| line.spans.iter().any(|span| span.style.fg.is_some())).count();
            let written = text.lines().filter(|line| !line.trim().is_empty()).count();
            assert!(colored * 2 > written, "{hint}: {colored} of {written} lines colored");
        }
    }

    #[test]
    fn a_stop_ends_early_and_long_lines_are_plain() {
        let flag = AtomicBool::new(true);
        assert_eq!(lines("a\nb\n", "rust", &Styles::terminal(true), &Stop::on(&flag)).len(), 0);
        let long = format!("let x = \"{}\";\n", "y".repeat(MAX_LINE));
        let lines = lines(&long, "rust", &Styles::terminal(true), &Stop::never());
        assert_eq!(lines[0].spans.len(), 1);
    }

    #[test]
    fn a_patch_colors_each_side() {
        let patch = "diff --git a/x.rs b/x.rs\n--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-let a = 1;\n+let a = 2;\n same\n";
        let styles = Styles::terminal(true);
        let lines = diff(patch, "rs", &styles, &Stop::never());
        assert_eq!(lines.len(), 7);
        assert_eq!(lines[3].spans[0].style, styles.of(Role::TextAccent));
        assert_eq!(lines[4].spans[0].content, "-");
        assert_eq!(lines[4].spans[0].style, styles.of(Role::DiffRemoved).add_modifier(Modifier::BOLD));
        assert_eq!(lines[5].spans[0].style, styles.of(Role::DiffAdded).add_modifier(Modifier::BOLD));
        assert_eq!(lines[5].to_string(), "+let a = 2;");
        let bare = diff(patch, "rs", &Styles::terminal(false), &Stop::never());
        assert!(bare.iter().flat_map(|line| &line.spans).all(|span| span.style.fg.is_none()));
        // In a theme whose diff roles have a background, the highlighted text sits on it.
        let tokyo = Styles::new(style::built_in("tokyo-night").unwrap(), true);
        let lines = diff(patch, "rs", &tokyo, &Stop::never());
        for (line, role) in [(&lines[4], Role::DiffRemoved), (&lines[5], Role::DiffAdded)] {
            assert!(line.spans.len() > 2, "highlighted: {line:?}");
            assert!(line.spans.iter().all(|span| span.style.bg == tokyo.of(role).bg), "{line:?}");
        }
        assert!(lines[6].spans.iter().all(|span| span.style.bg.is_none()), "context lines keep the surface");
    }

    #[test]
    fn code_takes_the_themes_syntax_colours() {
        let code = "fn main() {}\n";
        let keyword = |styles: &Styles| lines(code, "rust", styles, &Stop::never())[0].spans[0].style.fg;
        let tokyo = Styles::new(style::built_in("tokyo-night").unwrap(), true);
        let latte = Styles::new(style::built_in("catppuccin-latte").unwrap(), true);
        assert_eq!(keyword(&tokyo), Some(ratatui::style::Color::Rgb(0xbb, 0x9a, 0xf7)), "Tokyo Night's keyword colour");
        assert_ne!(keyword(&tokyo), keyword(&latte));
        assert_ne!(keyword(&latte), keyword(&Styles::terminal(true)));
    }
}
