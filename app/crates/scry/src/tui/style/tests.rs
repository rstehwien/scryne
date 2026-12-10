use std::path::{Path, PathBuf};

use ratatui::style::{Color, Modifier, Style};
use scryne_protocol::screen::{Color as Ink, Run, flags};

use super::*;

#[test]
fn every_role_has_a_unique_name_and_one_group() {
    let roles: Vec<Role> = Role::all().collect();
    assert_eq!(roles.len(), 59, "the spec's table names 59 roles");
    for role in &roles {
        assert_eq!(roles.iter().filter(|other| *other == role).count(), 1, "{role:?} is in one group");
        assert_eq!(Role::parse(role.name()), Some(*role), "{} parses back", role.name());
    }
    assert_eq!(Role::parse("text.on-accent"), Some(Role::TextOnAccent));
    assert_eq!(Role::parse("no.such.role"), None);
    assert_eq!(Role::SurfaceStrip.first(), Role::Surface);
    assert_eq!(Role::DiffWord.first(), Role::GitAdded);
    assert_eq!(Role::WorkspaceRoute.first(), Role::WorkspaceConnected);
}

#[test]
fn every_role_resolves_in_terminal() {
    let theme = Theme::terminal();
    assert_eq!(theme.name(), "terminal");
    for role in Role::all() {
        assert!(theme.lookup(role).is_some(), "{} resolves in terminal", role.name());
    }
}

#[test]
fn terminal_uses_only_the_terminals_sixteen_colours() {
    let sixteen = |color: Option<Color>| !matches!(color, Some(Color::Rgb(..) | Color::Indexed(_)));
    let styles = Styles::terminal(true);
    for role in Role::all() {
        let style = styles.of(role);
        assert!(sixteen(style.fg) && sixteen(style.bg), "{}: {style:?}", role.name());
    }
    assert_eq!(styles.of(Role::TextMuted).fg, Some(Color::DarkGray), "bright black (8)");
    assert_eq!(styles.of(Role::TextSoft).fg, Some(Color::Gray), "white (7)");
    assert_eq!(styles.of(Role::BorderFocused).fg, Some(Color::Blue));
    assert_eq!(styles.of(Role::AttentionInput).fg, Some(Color::Yellow));
    assert_eq!(styles.of(Role::WorkspaceRoute).fg, Some(Color::Cyan));
    assert_eq!(styles.of(Role::Cursor), Style::new().add_modifier(Modifier::REVERSED));
    assert_eq!(styles.of(Role::Surface), Style::new(), "the terminal's default background");
}

#[test]
fn a_role_a_theme_leaves_out_takes_its_groups_first() {
    let first = Style::new().fg(Color::Green).add_modifier(Modifier::BOLD);
    let theme = Theme::new("sparse").with(Role::Text, first).with(Role::TextAccent, Style::new().fg(Color::Blue));
    assert_eq!(theme.lookup(Role::TextMuted), Some(first), "falls back to text");
    assert_eq!(theme.lookup(Role::TextAccent), Some(Style::new().fg(Color::Blue)), "its own when named");
    assert_eq!(theme.lookup(Role::Surface), None, "a group with nothing named");
    let styles = Styles::new(theme, true);
    assert_eq!(styles.of(Role::TextDisabled), first);
    assert_eq!(styles.of(Role::SurfaceRaised), Style::new(), "nothing at all is the default");
    // The terminal theme leaves some out on purpose.
    let terminal = Theme::terminal();
    assert_eq!(terminal.lookup(Role::SurfaceStrip), terminal.lookup(Role::Surface));
}

#[test]
fn no_color_keeps_modifiers_and_drops_every_colour() {
    let styles = Styles::terminal(false);
    assert!(!styles.color());
    for role in Role::all() {
        let style = styles.of(role);
        assert_eq!((style.fg, style.bg), (None, None), "{} has no colour", role.name());
        let theirs = Theme::terminal().lookup(role).unwrap_or_default().add_modifier;
        assert!(style.add_modifier.contains(theirs), "{} keeps its modifiers", role.name());
    }
    // What the colour said survives as a modifier.
    assert!(styles.of(Role::TextMuted).add_modifier.contains(Modifier::DIM));
    assert!(styles.of(Role::AttentionError).add_modifier.contains(Modifier::BOLD));
    assert!(styles.of(Role::SurfaceSelected).add_modifier.contains(Modifier::REVERSED));
    assert!(styles.of(Role::TabActive).add_modifier.contains(Modifier::REVERSED | Modifier::BOLD));
    // Any theme, not only terminal.
    let rgb = Theme::new("rgb").with(Role::Text, Style::new().fg(Color::Rgb(1, 2, 3)).bg(Color::Rgb(4, 5, 6)));
    let mono = Styles::new(rgb, false);
    assert_eq!(mono.of(Role::Text), Style::new());
    let content = Style::new().fg(Color::Indexed(3)).add_modifier(Modifier::ITALIC);
    assert_eq!(mono.content(content), Style::new().add_modifier(Modifier::ITALIC));
    assert_eq!(Styles::terminal(true).content(content), content);
    assert_ne!(Styles::terminal(true).stamp(), styles.stamp(), "renderings redo when colour changes");
}

#[test]
fn session_runs_pass_their_colours_through_terminal() {
    let run = Run {
        n: 1,
        text: Some("r".into()),
        fg: Some(Ink::Index(1)),
        bg: Some(Ink::Rgb(1, 2, 3)),
        flags: Some(flags::BOLD | flags::INVERSE),
        ..Run::default()
    };
    let colored = Styles::terminal(true).session(&run);
    assert_eq!(colored.fg, Some(Color::Indexed(1)), "ANSI red is indexed colour 1 under terminal");
    assert_eq!(colored.bg, Some(Color::Rgb(1, 2, 3)));
    assert!(colored.add_modifier.contains(Modifier::BOLD | Modifier::REVERSED));
    let plain = Styles::terminal(false).session(&run);
    assert_eq!((plain.fg, plain.bg), (Some(Color::Reset), Some(Color::Reset)), "no colour without colour");
    assert!(plain.add_modifier.contains(Modifier::BOLD | Modifier::REVERSED));
    let default = Styles::terminal(true).session(&Run::default());
    assert_eq!((default.fg, default.bg), (Some(Color::Reset), Some(Color::Reset)));
}

#[test]
fn syntect_styles_convert_by_alpha() {
    use syntect::highlighting::{Color as Syntect, FontStyle, Style as Highlight};
    let of = |a: u8, font_style: FontStyle| {
        syntax(Highlight { foreground: Syntect { r: 4, g: 5, b: 6, a }, background: Syntect::BLACK, font_style })
    };
    assert_eq!(of(0, FontStyle::empty()).fg, Some(Color::Indexed(4)), "a palette index");
    assert_eq!(of(1, FontStyle::empty()).fg, None, "the terminal's default");
    assert_eq!(of(255, FontStyle::BOLD | FontStyle::ITALIC), Style::new().fg(Color::Rgb(4, 5, 6)).bold().italic());
    assert_eq!(diagram_background(), resvg::tiny_skia::Color::WHITE);
}

/// Code outside tests: each file cut at its first test-only module.
fn production(source: &str) -> &str {
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        let rest = &source[at + line.len()..];
        if line.trim() == "#[cfg(test)]" && rest.lines().next().is_some_and(|next| next.contains("mod ")) {
            return &source[..at];
        }
        at += line.len();
    }
    source
}

/// What names or makes a colour, outside the style module.
fn colour_uses(source: &str) -> Vec<String> {
    const NAMED: [&str; 10] = [
        "Color::",
        "Color as",
        "Rgb(",
        "Indexed(",
        ".fg(",
        ".bg(",
        "set_fg(",
        "set_bg(",
        "tiny_skia::Color",
        "from_rgba",
    ];
    const STYLIZE: [&str; 16] = [
        "black",
        "red",
        "green",
        "yellow",
        "blue",
        "magenta",
        "cyan",
        "gray",
        "dark_gray",
        "light_red",
        "light_green",
        "light_yellow",
        "light_blue",
        "light_magenta",
        "light_cyan",
        "white",
    ];
    let mut found = Vec::new();
    for (number, line) in production(source).lines().enumerate() {
        let code = line.split("//").next().unwrap_or_default();
        let mut hits: Vec<&str> = NAMED.into_iter().filter(|name| code.contains(name)).collect();
        if code.contains("use ")
            && code.contains("style::")
            && code.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == "Color")
        {
            hits.push("imports Color");
        }
        if STYLIZE.iter().any(|name| code.contains(&format!(".{name}()")) || code.contains(&format!(".on_{name}()"))) {
            hits.push("a Stylize colour");
        }
        if !hits.is_empty() {
            found.push(format!("{}: {}", number + 1, hits.join(", ")));
        }
    }
    found
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("src/tui is readable") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn only_the_style_module_names_a_colour() {
    let tui = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("tui");
    let style = tui.join("style");
    let mut files = Vec::new();
    sources(&tui, &mut files);
    assert!(files.len() > 40, "src/tui read: {} files", files.len());
    let mut wrong = Vec::new();
    for file in files {
        let own = file == tui.join("style.rs") || file.starts_with(&style);
        if own || file.file_name().is_some_and(|name| name == "tests.rs") {
            continue;
        }
        let source = std::fs::read_to_string(&file).expect("a source file is readable").replace("\r\n", "\n");
        let shown = file.strip_prefix(&tui).unwrap_or(&file).display().to_string();
        wrong.extend(colour_uses(&source).into_iter().map(|found| format!("{shown}:{found}")));
    }
    assert!(wrong.is_empty(), "colours named outside the style module:\n{}", wrong.join("\n"));
}

#[test]
fn the_colour_check_finds_each_way_of_naming_one() {
    for code in [
        "let x = Color::Red;",
        "use ratatui::style::{Color, Style};",
        "use ratatui::style::Color as Tint;",
        "Style::new().fg(theirs)",
        "cell.set_bg(theirs);",
        "Tint::Rgb(1, 2, 3)",
        "Tint::Indexed(3)",
        "\"x\".red()",
        "\"x\".on_blue()",
        "pixmap.fill(tiny_skia::Color::WHITE);",
    ] {
        assert_eq!(colour_uses(code).len(), 1, "{code}");
    }
    for code in ["let style = styles.of(Role::Text);", "// Color::Red in a comment", "Style::new().bold()"] {
        assert!(colour_uses(code).is_empty(), "{code}");
    }
    let tested = "fn a() {}\n#[cfg(test)]\npub(crate) mod tests {\n    const C: Color = Color::Red;\n}\n";
    assert!(colour_uses(tested).is_empty(), "test modules are not drawing code");
    let gated = "#[cfg(test)]\nfn helper() {}\nconst C: Color = Color::Red;\n";
    assert_eq!(colour_uses(gated).len(), 1, "only a test module is skipped");
}

#[test]
fn colorterm_reports_truecolor_as_truecolor_or_24bit() {
    use std::ffi::OsStr;
    assert!(truecolor(Some(OsStr::new("truecolor"))) && truecolor(Some(OsStr::new("24bit"))));
    for other in [None, Some(""), Some("256color"), Some("yes"), Some("TrueColor")] {
        assert!(!truecolor(other.map(OsStr::new)), "{other:?}");
    }
}
