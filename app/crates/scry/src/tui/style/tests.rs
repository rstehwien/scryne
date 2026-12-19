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

const RGB_THEMES: [&str; 3] = ["tokyo-night", "catppuccin-latte", "high-contrast"];

fn hex(text: &str) -> Color {
    let byte = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).expect("a hex byte");
    Color::Rgb(byte(1), byte(3), byte(5))
}

#[test]
fn every_built_in_theme_parses_and_resolves_every_role() {
    let names: Vec<&str> = names().collect();
    assert_eq!(names, ["terminal", "tokyo-night", "catppuccin-latte", "high-contrast"]);
    for name in names {
        let theme = built_in(name).unwrap_or_else(|| panic!("{name} is built in"));
        assert_eq!(theme.name(), name);
        for role in Role::all() {
            assert!(theme.lookup(role).is_some(), "{} resolves in {name}", role.name());
        }
        assert!(syntax_theme(theme.syntax()).is_some(), "{name}'s syntax theme {} loads", theme.syntax());
    }
    for name in RGB_THEMES {
        let theme = built_in(name).unwrap();
        let unnamed: Vec<&str> = Role::all().filter(|role| !theme.roles.contains_key(role)).map(Role::name).collect();
        assert!(unnamed.is_empty(), "{name} names every role itself: {unnamed:?}");
        assert!(theme.palette().is_some(), "{name} has a [terminal] table");
    }
    assert_eq!(Theme::terminal().palette(), None, "terminal passes session colours through");
    assert_eq!(Theme::terminal().syntax(), "ansi");
    assert_eq!(built_in("no-such-theme"), None);
}

#[test]
fn built_in_themes_resolve_the_spec_colour_table() {
    // (role, fg or bg, tokyo-night, catppuccin-latte), from the spec's theme colours table.
    let table: [(Role, bool, &str, &str); 33] = [
        (Role::Surface, false, "#1a1b26", "#eff1f5"),
        (Role::SurfaceNavigation, false, "#1f2335", "#e6e9ef"),
        (Role::SurfaceStrip, false, "#16161e", "#dce0e8"),
        (Role::SurfaceRaised, false, "#24283b", "#ccd0da"),
        (Role::SurfaceSelected, false, "#292e42", "#ccd0da"),
        (Role::LineCurrent, false, "#292e42", "#ccd0da"),
        (Role::Text, true, "#c0caf5", "#4c4f69"),
        (Role::TextSoft, true, "#a9b1d6", "#5c5f77"),
        (Role::TextMuted, true, "#828bb8", "#6c6f85"),
        (Role::TextDisabled, true, "#565f89", "#8c8fa1"),
        (Role::Gutter, true, "#545c7e", "#8c8fa1"),
        (Role::TextAccent, true, "#7aa2f7", "#1e66f5"),
        (Role::BorderFocused, true, "#7aa2f7", "#1e66f5"),
        (Role::TitleFocused, true, "#7aa2f7", "#1e66f5"),
        (Role::TextOnAccent, true, "#1a1b26", "#eff1f5"),
        (Role::TabActive, false, "#7aa2f7", "#1e66f5"),
        (Role::TabActive, true, "#1a1b26", "#eff1f5"),
        (Role::TabActiveUnfocused, false, "#292e42", "#ccd0da"),
        (Role::Divider, true, "#3b4261", "#acb0be"),
        (Role::AttentionInput, true, "#e0af68", "#a16615"),
        (Role::GitModified, true, "#e0af68", "#a16615"),
        (Role::AttentionError, true, "#f7768e", "#d20f39"),
        (Role::GitDeleted, true, "#f7768e", "#d20f39"),
        (Role::AttentionFinished, true, "#9ece6a", "#358524"),
        (Role::AttentionRunning, true, "#9ece6a", "#358524"),
        (Role::GitAdded, true, "#9ece6a", "#358524"),
        (Role::GitUntracked, true, "#9ece6a", "#358524"),
        (Role::WorkspaceConnected, true, "#9ece6a", "#358524"),
        (Role::AttentionStale, true, "#828bb8", "#6c6f85"),
        (Role::WorkspaceRoute, true, "#7dcfff", "#209fb5"),
        // Green 16 % and red 12 % blended into Latte's base.
        (Role::DiffAdded, false, "#202c26", "#d3e4d5"),
        (Role::DiffRemoved, false, "#2d202a", "#ecd6de"),
        (Role::ScrollbarThumb, false, "#565f89", "#8c8fa1"),
    ];
    let (tokyo, latte) =
        (Styles::new(built_in("tokyo-night").unwrap(), true), Styles::new(built_in("catppuccin-latte").unwrap(), true));
    for (role, foreground, night, light) in table {
        for (styles, want) in [(&tokyo, night), (&latte, light)] {
            let style = styles.of(role);
            let got = if foreground { style.fg } else { style.bg };
            assert_eq!(
                got,
                Some(hex(want)),
                "{} {} in {}",
                role.name(),
                if foreground { "fg" } else { "bg" },
                styles.theme().name()
            );
        }
    }
    for styles in [&tokyo, &latte] {
        assert!(styles.of(Role::TabActive).add_modifier.contains(Modifier::BOLD));
        assert!(styles.of(Role::TabActiveUnfocused).add_modifier.contains(Modifier::BOLD));
        assert_eq!(styles.of(Role::Cursor), Style::new().add_modifier(Modifier::REVERSED));
    }
    // terminal's column.
    let terminal = Styles::terminal(true);
    assert_eq!(
        terminal.of(Role::TabActive),
        Style::new().fg(Color::Blue).add_modifier(Modifier::REVERSED | Modifier::BOLD)
    );
    assert_eq!(terminal.of(Role::TabActiveUnfocused), Style::new().add_modifier(Modifier::BOLD));
    assert_eq!(terminal.of(Role::SurfaceSelected), Style::new().fg(Color::Blue).add_modifier(Modifier::REVERSED));
    assert_eq!(terminal.of(Role::TextOnAccent), Style::new().add_modifier(Modifier::REVERSED));
    assert_eq!(terminal.of(Role::Divider).fg, Some(Color::DarkGray));
    assert_eq!(terminal.of(Role::GitAdded).fg, Some(Color::Green));
    assert_eq!(terminal.of(Role::AttentionError).fg, Some(Color::Red));
    assert_eq!(terminal.of(Role::ScrollbarThumb), Style::new().fg(Color::DarkGray).add_modifier(Modifier::REVERSED));
    assert_eq!((terminal.of(Role::DiffAdded).bg, terminal.of(Role::LineCurrent)), (None, Style::new()));
}

/// WCAG contrast between two RGB colours.
fn contrast(a: Color, b: Color) -> f64 {
    let luminance = |color: Color| {
        let Color::Rgb(r, g, b) = color else { panic!("{color:?} is not RGB") };
        let channel = |value: u8| {
            let value = f64::from(value) / 255.0;
            if value <= 0.039_28 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    };
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn latte_badges_reach_three_to_one_on_every_latte_surface() {
    let styles = Styles::new(built_in("catppuccin-latte").unwrap(), true);
    let surfaces = [
        Role::Surface,
        Role::SurfaceNavigation,
        Role::SurfaceRaised,
        Role::SurfaceStrip,
        Role::SurfaceHover,
        Role::SurfaceSelected,
        Role::LineCurrent,
    ];
    let badges = [
        Role::AttentionInput,
        Role::AttentionError,
        Role::AttentionFinished,
        Role::AttentionReview,
        Role::AttentionRunning,
        Role::AttentionStale,
        Role::GitAdded,
        Role::GitModified,
        Role::GitDeleted,
        Role::GitRenamed,
        Role::GitUntracked,
        Role::GitConflict,
    ];
    for badge in badges {
        let fg = styles.of(badge).fg.expect("a badge has a colour");
        for surface in surfaces {
            let bg = styles.of(surface).bg.expect("a surface has a background");
            let ratio = contrast(fg, bg);
            assert!(ratio >= 3.0, "{} on {}: {ratio:.2}:1", badge.name(), surface.name());
        }
    }
    // Latte's own yellow and green would not.
    assert!(contrast(hex("#df8e1d"), hex("#eff1f5")) < 3.0 && contrast(hex("#40a02b"), hex("#eff1f5")) < 3.0);
}

#[test]
fn a_sessions_ansi_colours_draw_in_the_themes_terminal_palette() {
    let run = |fg: Option<Ink>, bg: Option<Ink>| Run { n: 1, text: Some("r".into()), fg, bg, ..Run::default() };
    let red = run(Some(Ink::Index(1)), None);
    let tokyo = Styles::new(built_in("tokyo-night").unwrap(), true);
    let drawn = tokyo.session(&red);
    assert_eq!(drawn.fg, Some(hex("#f7768e")), "ANSI red is the theme's red");
    assert_eq!(drawn.bg, Some(hex("#1a1b26")), "the default background is the theme's");
    let plain = tokyo.session(&run(None, None));
    assert_eq!((plain.fg, plain.bg), (Some(hex("#c0caf5")), Some(hex("#1a1b26"))));
    let bright = tokyo.session(&run(Some(Ink::Index(9)), Some(Ink::Index(0))));
    assert_eq!((bright.fg, bright.bg), (Some(hex("#ff899d")), Some(hex("#15161e"))));
    let beyond = tokyo.session(&run(Some(Ink::Index(16)), Some(Ink::Rgb(1, 2, 3))));
    assert_eq!(
        (beyond.fg, beyond.bg),
        (Some(Color::Indexed(16)), Some(Color::Rgb(1, 2, 3))),
        "16–255 and RGB pass through"
    );
    let latte = Styles::new(built_in("catppuccin-latte").unwrap(), true);
    assert_eq!(latte.session(&red).fg, Some(hex("#d20f39")));
    assert_eq!(Styles::terminal(true).session(&red).fg, Some(Color::Indexed(1)), "indexed colour 1 under terminal");
    assert_eq!(Styles::terminal(true).session(&run(None, None)).bg, Some(Color::Reset));
    let mono = Styles::new(built_in("tokyo-night").unwrap(), false);
    assert_eq!((mono.session(&red).fg, mono.session(&red).bg), (Some(Color::Reset), Some(Color::Reset)));
}

/// Themes 3: `high-contrast` is VS Code's Default High Contrast, with its
/// notice: black surfaces, white text, its orange focus colour and its
/// terminal palette.
#[test]
fn high_contrast_is_vs_codes_black_white_and_terminal_palette_with_its_notice() {
    let styles = Styles::new(built_in("high-contrast").unwrap(), true);
    let surfaces = [Role::Surface, Role::SurfaceNavigation, Role::SurfaceRaised, Role::SurfaceStrip];
    for role in surfaces {
        assert_eq!(styles.of(role).bg, Some(hex("#000000")), "{}", role.name());
    }
    for role in [Role::Surface, Role::Text, Role::TextSoft] {
        assert_eq!(styles.of(role).fg, Some(hex("#ffffff")), "{}", role.name());
    }
    for role in [Role::TextAccent, Role::BorderFocused, Role::TitleFocused] {
        assert_eq!(styles.of(role).fg, Some(hex("#f38518")), "{}", role.name());
    }
    assert_eq!(styles.of(Role::TabActive).bg, Some(hex("#f38518")));
    let palette = [
        "#000000", "#cd0000", "#00cd00", "#cdcd00", "#0000ee", "#cd00cd", "#00cdcd", "#e5e5e5", "#7f7f7f", "#ff0000",
        "#00ff00", "#ffff00", "#5c5cff", "#ff00ff", "#00ffff", "#ffffff",
    ];
    for (index, colour) in (0..16).zip(palette) {
        let run = Run { n: 1, text: Some("r".into()), fg: Some(Ink::Index(index)), ..Run::default() };
        assert_eq!(styles.session(&run).fg, Some(hex(colour)), "ANSI {index}");
    }
    let plain = styles.session(&Run { n: 1, text: Some("r".into()), ..Run::default() });
    assert_eq!((plain.fg, plain.bg), (Some(hex("#ffffff")), Some(hex("#000000"))));
    let file = include_str!("themes/high-contrast.toml");
    for notice in
        ["https://github.com/microsoft/vscode", "MIT License", "Copyright (c) 2015 - present Microsoft Corporation"]
    {
        assert!(file.contains(notice), "{notice}");
    }
}

#[test]
fn no_color_draws_every_theme_as_terminal_does_without_colour() {
    let terminal = Styles::terminal(false);
    for name in RGB_THEMES {
        let styles = Styles::new(built_in(name).unwrap(), false);
        for role in Role::all() {
            assert_eq!(styles.of(role), terminal.of(role), "{} in {name}", role.name());
        }
        let style = styles.under(Role::DiffAdded, Style::new().fg(Color::Rgb(1, 2, 3)).italic());
        assert_eq!(style, Style::new().italic());
    }
}

#[test]
fn the_theme_follows_the_setting_or_colorterm() {
    assert_eq!((default_name(true), default_name(false)), ("tokyo-night", "terminal"));
    let named = |setting: Option<&str>, truecolor: bool| {
        let (theme, notices) = Catalogue::default().pick(setting, truecolor);
        (theme.name().to_string(), notices.first().cloned())
    };
    assert_eq!(named(None, true), ("tokyo-night".into(), None));
    assert_eq!(named(None, false), ("terminal".into(), None));
    assert_eq!(named(Some("catppuccin-latte"), false), ("catppuccin-latte".into(), None));
    assert_eq!(named(Some("terminal"), true), ("terminal".into(), None));
    let (name, notice) = named(Some("solarized"), true);
    assert_eq!(name, "tokyo-night");
    let notice = notice.expect("a notice");
    assert!(notice.contains("\"solarized\"") && notice.contains("high-contrast"), "{notice}");
}

#[test]
fn syntax_themes_load_and_tokyo_night_is_bundled() {
    let tokyo = syntax_theme("tokyo-night").expect("the bundled tmTheme loads");
    assert_eq!(tokyo.name.as_deref(), Some("TokyoNight"));
    let background = tokyo.settings.background.expect("a background");
    assert_eq!((background.r, background.g, background.b), (0x1a, 0x1b, 0x26));
    assert!(syntax_theme("Catppuccin Latte").is_some() && syntax_theme("ansi").is_some());
    assert!(syntax_theme("no-such-syntax").is_none());
    let styles = Styles::new(built_in("high-contrast").unwrap(), true);
    assert_eq!(styles.syntax_theme().name.as_deref(), Some("Catppuccin Mocha"));
}

#[test]
fn theme_files_refuse_unknown_roles_colours_and_syntax_themes() {
    let ok = Theme::parse("mine", "syntax = \"ansi\"\n[roles]\n\"text.muted\" = { fg = \"#010203\", italic = true }\nborder = { fg = \"bright-black\" }\n")
        .unwrap();
    assert_eq!(ok.lookup(Role::TextMuted), Some(Style::new().fg(Color::Rgb(1, 2, 3)).italic()));
    assert_eq!(ok.lookup(Role::Border), Some(Style::new().fg(Color::DarkGray)));
    assert_eq!(ok.palette(), None);
    for (text, says) in [
        ("syntax = \"ansi\"\n[roles]\n\"no.such\" = {}\n", "\"no.such\" is not a role"),
        ("syntax = \"ansi\"\n[roles]\ntext = { fg = \"#12345\" }\n", "is not a colour"),
        ("syntax = \"ansi\"\n[roles]\ntext = { fg = \"purple\" }\n", "is not a colour"),
        ("syntax = \"ansi\"\n[roles]\ntext = { blink = true }\n", "blink"),
        ("syntax = \"nope\"\n", "not a syntax theme"),
        ("syntax = \"ansi\"\n[terminal]\nforeground = \"#ffffff\"\n", "background"),
    ] {
        let error = Theme::parse("broken", text).unwrap_err();
        assert!(error.contains(says), "{text:?}: {error}");
    }
    let mut table = String::from("syntax = \"ansi\"\n[terminal]\nforeground = \"#ffffff\"\nbackground = \"#000000\"\n");
    for name in [
        "black",
        "red",
        "green",
        "yellow",
        "blue",
        "magenta",
        "cyan",
        "white",
        "bright-black",
        "bright-red",
        "bright-green",
        "bright-yellow",
        "bright-blue",
        "bright-magenta",
        "bright-cyan",
    ] {
        table.push_str(name);
        table.push_str(" = \"#000000\"\n");
    }
    let named = format!("{table}bright-white = \"blue\"\n");
    assert!(Theme::parse("x", &named).unwrap_err().contains("bright-white"), "a palette colour is #rrggbb");
    let theme = Theme::parse("x", &format!("{table}bright-white = \"#fefefe\"\n")).unwrap();
    assert_eq!(theme.palette().and_then(|palette| palette.ansi(15)), Some(Color::Rgb(0xfe, 0xfe, 0xfe)));
}

/// A user's theme file and the text it is read from.
fn user(name: &str, text: &str) -> (String, String, Result<String, String>) {
    (name.to_string(), format!("themes/{name}.toml"), Ok(text.to_string()))
}

#[test]
fn a_user_theme_extends_a_theme_or_takes_terminals_syntax_and_session_colours() {
    let tokyo = built_in("tokyo-night").unwrap();
    let catalogue = Catalogue::from_files(
        vec![
            user("dusk", "extends = \"tokyo-night\"\n[roles]\n\"text.muted\" = { fg = \"#010203\", italic = true }\n"),
            user("deeper", "extends = \"dusk\"\nsyntax = \"Catppuccin Mocha\"\n[roles]\ntext = { fg = \"green\" }\n"),
            user(
                "plain",
                "[roles]\nsurface = { fg = \"white\" }\n\"text.accent\" = { fg = \"#7aa2f7\", bold = true }\n",
            ),
        ],
        Overrides::default(),
    );
    let listed: Vec<_> = catalogue.list().iter().map(|listed| (listed.name, listed.file, listed.problem)).collect();
    assert_eq!(
        listed,
        [
            ("terminal", None, None),
            ("tokyo-night", None, None),
            ("catppuccin-latte", None, None),
            ("high-contrast", None, None),
            ("deeper", Some("themes/deeper.toml"), None),
            ("dusk", Some("themes/dusk.toml"), None),
            ("plain", Some("themes/plain.toml"), None),
        ]
    );
    // Extending: the base's roles, syntax theme and palette, with the file's roles over them.
    let dusk = catalogue.theme("dusk").unwrap().unwrap();
    assert_eq!(dusk.name(), "dusk");
    assert_eq!((dusk.syntax(), dusk.palette()), (tokyo.syntax(), tokyo.palette()));
    assert_eq!(dusk.lookup(Role::TextMuted), Some(Style::new().fg(Color::Rgb(1, 2, 3)).italic()));
    for role in Role::all().filter(|role| *role != Role::TextMuted) {
        assert_eq!(dusk.lookup(role), tokyo.lookup(role), "{} as tokyo-night's", role.name());
    }
    // A user theme extends another user theme.
    let deeper = catalogue.theme("deeper").unwrap().unwrap();
    assert_eq!((deeper.syntax(), deeper.palette()), ("Catppuccin Mocha", tokyo.palette()));
    assert_eq!(deeper.lookup(Role::TextMuted), dusk.lookup(Role::TextMuted));
    assert_eq!(deeper.lookup(Role::Text), Some(Style::new().fg(Color::Green)));
    // Without extends: terminal's syntax theme and session colours; a role it leaves out takes its group's first.
    let plain = catalogue.theme("plain").unwrap().unwrap();
    assert_eq!((plain.syntax(), plain.palette()), ("ansi", None));
    assert_eq!(plain.lookup(Role::SurfaceRaised), Some(Style::new().fg(Color::Gray)));
    let red = Run { fg: Some(Ink::Index(1)), ..Run::default() };
    assert_eq!(Styles::new(plain, true).session(&red).fg, Some(Color::Indexed(1)), "the terminal's own red");
    assert!(catalogue.theme("tokyo-night").unwrap().is_ok() && catalogue.theme("nope").is_none());
    let (picked, notices) = catalogue.pick(Some("deeper"), false);
    assert_eq!((picked.name(), notices), ("deeper", Vec::<String>::new()));
}

#[test]
fn overrides_change_single_roles_of_whichever_theme_is_active() {
    let text = "glyphs = \"unicode\"\n\n[theme]\nname = \"dusk\"\n\n[theme.roles]\n\"text.accent\" = { fg = \"red\", underlined = true }\nsurface = { bg = \"#000000\" }\n";
    let overrides = Overrides::parse(text);
    assert_eq!(overrides.problem(), None);
    assert_eq!(overrides.roles().collect::<Vec<_>>(), [Role::Surface, Role::TextAccent]);
    let accent = Style::new().fg(Color::Red).underlined();
    let catalogue = Catalogue::from_files(vec![user("dusk", "extends = \"catppuccin-latte\"\n")], overrides.clone());
    for name in ["dusk", "tokyo-night", "terminal"] {
        let theme = catalogue.theme(name).unwrap().unwrap();
        let base = built_in(name).unwrap_or_else(|| built_in("catppuccin-latte").unwrap());
        assert_eq!(theme.lookup(Role::TextAccent), Some(accent), "{name}");
        assert_eq!(theme.lookup(Role::Surface), Some(Style::new().bg(Color::Rgb(0, 0, 0))), "{name}");
        assert_eq!(theme.lookup(Role::Text), base.lookup(Role::Text), "{name} keeps the roles not overridden");
    }
    // The default for the terminal takes them too.
    let (theme, notices) = catalogue.pick(None, true);
    assert_eq!((theme.name(), theme.lookup(Role::TextAccent), notices), ("tokyo-night", Some(accent), Vec::new()));
    // `theme = "name"` alone has none; a settings file without `theme` neither.
    assert_eq!(Overrides::parse("theme = \"dusk\"\n"), Overrides::default());
    assert_eq!(Overrides::parse("glyphs = \"nerd\"\n"), Overrides::default());
}

#[test]
fn a_broken_theme_file_is_not_applied_and_its_notice_names_file_line_and_problem() {
    let cases = [
        ("role", "extends = \"tokyo-night\"\n[roles]\n\"no.such\" = {}\n", Some(3), "\"no.such\" is not a role"),
        (
            "colour",
            "[roles]\ntext = { fg = \"#fff\" }\n\ngutter = { bg = \"purple\" }\n",
            Some(2),
            "text: \"#fff\" is not a colour",
        ),
        ("syntax", "\n\nsyntax = \"nope\"\n", Some(3), "syntax = \"nope\" is not a syntax theme"),
        ("toml", "[roles]\ntext = { fg = \"red\" \n", Some(2), ""),
        ("modifier", "[roles]\ntext = { blink = true }\n", Some(2), "blink"),
        ("palette", "syntax = \"ansi\"\n[terminal]\nforeground = \"#ffffff\"\n", Some(2), "missing field `background`"),
        ("unknown", "# mine\nextends = \"solarized\"\n", Some(2), "extends = \"solarized\": no theme has that name"),
        ("on-broken", "extends = \"role\"\n", Some(1), "extends = \"role\": themes/role.toml line 3"),
        ("circle-a", "extends = \"circle-b\"\n", Some(1), "in a circle"),
        ("circle-b", "extends = \"circle-a\"\n", Some(1), "in a circle"),
        ("self", "extends = \"self\"\n", Some(1), "in a circle"),
        ("tokyo-night", "[roles]\n", None, "built-in theme's name"),
    ];
    let mut files: Vec<_> = cases.iter().map(|(name, text, _, _)| user(name, text)).collect();
    files.push((
        "unreadable".into(),
        "themes/unreadable.toml".into(),
        Err("stream did not contain valid UTF-8".into()),
    ));
    let catalogue = Catalogue::from_files(files, Overrides::default());
    for (name, _, line, says) in cases {
        let listed = catalogue.list().into_iter().find(|listed| listed.name == name && listed.file.is_some()).unwrap();
        let problem = listed.problem.unwrap_or_else(|| panic!("{name} is not applied"));
        let file = format!("themes/{name}.toml");
        assert!(problem.starts_with(&file), "{name}: names the file: {problem}");
        if let Some(line) = line {
            assert!(problem.starts_with(&format!("{file} line {line}: ")), "{name}: names line {line}: {problem}");
        }
        assert!(problem.contains(says), "{name}: {problem}");
        assert!(catalogue.theme(name).unwrap().is_err() || name == "tokyo-night", "{name} is not applied");
    }
    assert!(
        catalogue
            .list()
            .iter()
            .any(|listed| listed.name == "unreadable" && listed.problem.is_some_and(|why| why.contains("UTF-8")))
    );
    // The built-in of that name stays; the file is refused.
    assert_eq!(catalogue.theme("tokyo-night").unwrap().unwrap(), built_in("tokyo-night").unwrap());
    // Named by the setting: the default instead, with the notice.
    let (theme, notices) = catalogue.pick(Some("role"), false);
    assert_eq!(theme.name(), "terminal");
    let notice = notices.iter().find(|notice| notice.starts_with("theme \"role\"")).expect("a notice for the setting");
    assert!(
        notice.contains("themes/role.toml line 3: \"no.such\" is not a role") && notice.ends_with("using terminal"),
        "{notice}"
    );
    // Every other file not applied is told once too.
    assert_eq!(notices.len(), cases.len() + 1, "{notices:#?}");
}

#[test]
fn broken_overrides_are_not_applied_and_name_their_line() {
    for (text, line, says) in [
        (
            "[theme]\nname = \"terminal\"\n[theme.roles]\n\"text.mutd\" = { fg = \"red\" }\n",
            4,
            "\"text.mutd\" is not a role",
        ),
        ("[theme.roles]\ntext = { fg = \"red\" }\ngutter = { fg = \"#12\" }\n", 3, "gutter: \"#12\" is not a colour"),
        ("[theme.roles]\ntext = { fg = \"red\", blink = true }\n", 2, "blink"),
    ] {
        let overrides = Overrides::parse(text);
        let problem = overrides.problem().cloned().unwrap_or_else(|| panic!("{text:?} has a problem"));
        assert_eq!(problem.line(), Some(line), "{text:?}: {problem}");
        assert!(problem.to_string().contains(says), "{text:?}: {problem}");
        assert_eq!(overrides.roles().count(), 0, "none apply");
        let (theme, notices) = Catalogue::from_files(Vec::new(), overrides).pick(Some("terminal"), true);
        assert_eq!(theme, Theme::terminal(), "the theme without overrides");
        assert_eq!(
            notices,
            [format!(
                "[theme.roles] not applied: tui.toml line {line}: {}",
                problem.to_string().split_once(": ").unwrap().1
            )]
        );
    }
}

#[test]
fn user_theme_files_are_read_from_the_themes_folder() {
    let dir = std::env::temp_dir().join(format!("scry-tui-themes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(Catalogue::load(&dir, Overrides::default()).list().len(), names().count(), "no folder, no user themes");
    std::fs::create_dir_all(dir.join("nested.toml")).unwrap();
    std::fs::write(dir.join("dusk.toml"), "extends = \"tokyo-night\"\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "not a theme").unwrap();
    std::fs::write(dir.join("broken.toml"), "[roles]\nnope = {}\n").unwrap();
    let catalogue = Catalogue::load(&dir, Overrides::default());
    let user: Vec<_> = catalogue
        .list()
        .into_iter()
        .filter(|listed| listed.file.is_some())
        .map(|listed| (listed.name, listed.problem.is_some()))
        .collect();
    assert_eq!(user, [("broken", true), ("dusk", false)]);
    assert_eq!(catalogue.theme("dusk").unwrap().unwrap().syntax(), "tokyo-night");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 017 Phase 10: behind a menu, the palette or a dialog, an RGB theme's
/// colours blend 40 % toward `surface`; colours it cannot blend (the
/// terminal's 16, its default, `NO_COLOR`) are drawn `DIM`. The text stays.
#[test]
fn behind_an_overlay_rgb_blends_toward_surface_and_the_rest_dims() {
    let tokyo = Styles::new(built_in("tokyo-night").unwrap(), true);
    let area = Rect::new(0, 0, 3, 1);
    let mut buf = Buffer::empty(area);
    buf.set_style(area, tokyo.of(Role::Surface));
    buf.set_string(0, 0, "abc", Style::new().fg(hex("#ffffff")).bg(hex("#000000")));
    buf[(2, 0)].set_fg(Color::Indexed(1));
    tokyo.dim_behind(area, &mut buf);
    // #ffffff and #000000 moved 40 % toward #1a1b26.
    assert_eq!(buf[(0, 0)].fg, Color::Rgb(0xa3, 0xa4, 0xa8));
    assert_eq!(buf[(0, 0)].bg, Color::Rgb(0x0a, 0x0b, 0x0f));
    assert!(!buf[(0, 0)].modifier.contains(Modifier::DIM));
    assert!(buf[(2, 0)].modifier.contains(Modifier::DIM), "an indexed colour cannot blend");
    assert_eq!(buf[(2, 0)].fg, Color::Indexed(1));
    assert_eq!((buf[(0, 0)].symbol(), buf[(2, 0)].symbol()), ("a", "c"), "text unchanged");
    for styles in
        [Styles::terminal(true), Styles::terminal(false), Styles::new(built_in("tokyo-night").unwrap(), false)]
    {
        let mut buf = Buffer::empty(area);
        buf.set_string(0, 0, "abc", Style::new().fg(Color::Indexed(4)));
        styles.dim_behind(area, &mut buf);
        assert!((0..3).all(|x| buf[(x, 0)].modifier.contains(Modifier::DIM)), "{}", styles.stamp());
        assert_eq!(buf[(0, 0)].fg, Color::Indexed(4), "{}: no colour made", styles.stamp());
    }
}

/// A raised surface's shadow darkens RGB colours 35 % toward black and
/// keeps the text; where nothing blends it changes nothing.
#[test]
fn a_shadow_darkens_rgb_and_keeps_text() {
    let tokyo = Styles::new(built_in("tokyo-night").unwrap(), true);
    let area = Rect::new(0, 0, 2, 1);
    let mut buf = Buffer::empty(area);
    buf.set_string(0, 0, "ab", Style::new().fg(hex("#ffffff")).bg(hex("#646464")));
    tokyo.shadow(Rect::new(1, 0, 5, 5), &mut buf);
    assert_eq!(buf[(1, 0)].fg, Color::Rgb(0xa6, 0xa6, 0xa6));
    assert_eq!(buf[(1, 0)].bg, Color::Rgb(0x41, 0x41, 0x41));
    assert_eq!(buf[(0, 0)].bg, hex("#646464"), "outside the shadow");
    assert_eq!(buf[(1, 0)].symbol(), "b");
    let mut plain = Buffer::empty(area);
    plain.set_string(0, 0, "ab", Style::new().fg(Color::Indexed(4)));
    let before = plain.clone();
    Styles::terminal(true).shadow(area, &mut plain);
    assert_eq!(plain, before);
}

/// The image check's picture runs through its colours left to right and
/// darkens downwards (spec 022, Terminal checks 5).
#[test]
fn the_image_checks_picture_runs_through_its_colours_and_darkens_downwards() {
    let size = (100, 60);
    assert_eq!(sample_pixel((0, 0), size).0, [230, 57, 70]);
    assert_eq!(sample_pixel((100, 0), size).0, [155, 93, 229]);
    let (top, bottom) = (sample_pixel((50, 0), size).0, sample_pixel((50, 59), size).0);
    assert!(top.iter().zip(bottom).all(|(top, bottom)| *top > bottom), "{top:?} over {bottom:?}");
}
