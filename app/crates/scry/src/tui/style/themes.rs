//! Theme files and the built-in themes.
//!
//! A theme is a TOML file: the syntax theme it pairs with, a `[roles]`
//! table and, for an RGB theme, a `[terminal]` table of the 16 colours and
//! default foreground and background a session draws with. The built-in
//! themes are such files, included at build; `themes/terminal.toml`
//! describes the format. Tokyo Night's syntax theme is bundled beside them
//! with its licence notice; every other syntax theme comes from `two-face`.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::LazyLock;

use ratatui::style::{Color, Modifier, Style};
use serde::Deserialize;
use two_face::theme::LazyThemeSet;

use super::{Palette, Role, Theme};

/// The built-in themes, each its name and file.
const BUILT_IN: [(&str, &str); 4] = [
    ("terminal", include_str!("themes/terminal.toml")),
    ("tokyo-night", include_str!("themes/tokyo-night.toml")),
    ("catppuccin-latte", include_str!("themes/catppuccin-latte.toml")),
    ("high-contrast", include_str!("themes/high-contrast.toml")),
];

/// Tokyo Night's own `TextMate` theme, from `folke/tokyonight.nvim`; its
/// notice is `themes/tokyo-night.LICENSE`.
const TOKYO_NIGHT_SYNTAX: &[u8] = include_bytes!("themes/tokyo-night.tmTheme");

/// The theme used when `theme` is unset: `tokyo-night` when the terminal
/// reports truecolor, `terminal` otherwise.
pub fn default_name(truecolor: bool) -> &'static str {
    if truecolor { "tokyo-night" } else { "terminal" }
}

/// The built-in themes' names, `terminal` first.
pub fn names() -> impl Iterator<Item = &'static str> {
    BUILT_IN.iter().map(|(name, _)| *name)
}

/// A built-in theme by name.
pub fn built_in(name: &str) -> Option<Theme> {
    static PARSED: LazyLock<Vec<Theme>> = LazyLock::new(|| {
        BUILT_IN
            .iter()
            .map(|(name, text)| Theme::parse(name, text).unwrap_or_else(|error| panic!("built-in {name}: {error}")))
            .collect()
    });
    PARSED.iter().find(|theme| theme.name() == name).cloned()
}

/// The theme `setting` names, or the default for the terminal when it
/// names none. A name that is not a theme gives the default and a notice.
pub fn pick(setting: Option<&str>, truecolor: bool) -> (Theme, Option<String>) {
    let fallback = default_name(truecolor);
    let default = || built_in(fallback).unwrap_or_else(Theme::terminal);
    let Some(name) = setting else { return (default(), None) };
    if let Some(theme) = built_in(name) {
        return (theme, None);
    }
    let known = names().collect::<Vec<_>>().join(", ");
    (default(), Some(format!("theme {name:?} is not one of {known}; using {fallback}")))
}

/// A syntax theme by the name a theme file gives it: `tokyo-night` for
/// the bundled one, or a `two-face` theme's name such as `ansi` or
/// `Catppuccin Latte`.
pub fn syntax_theme(name: &str) -> Option<&'static syntect::highlighting::Theme> {
    static TWO_FACE: LazyLock<LazyThemeSet> = LazyLock::new(|| two_face::theme::extra().into());
    static TOKYO_NIGHT: LazyLock<syntect::highlighting::Theme> = LazyLock::new(|| {
        syntect::highlighting::ThemeSet::load_from_reader(&mut Cursor::new(TOKYO_NIGHT_SYNTAX))
            .unwrap_or_else(|error| panic!("the bundled Tokyo Night syntax theme: {error}"))
    });
    match name {
        "tokyo-night" => Some(&TOKYO_NIGHT),
        _ => TWO_FACE.get(name),
    }
}

/// A theme file as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    syntax: String,
    #[serde(default)]
    roles: BTreeMap<String, RoleFile>,
    terminal: Option<PaletteFile>,
}

/// One role: its colours and modifiers.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RoleFile {
    fg: Option<String>,
    bg: Option<String>,
    bold: bool,
    dim: bool,
    italic: bool,
    underlined: bool,
    reversed: bool,
    crossed_out: bool,
}

/// The `[terminal]` table: what a session's 16 colours and default
/// colours draw as.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct PaletteFile {
    foreground: String,
    background: String,
    black: String,
    red: String,
    green: String,
    yellow: String,
    blue: String,
    magenta: String,
    cyan: String,
    white: String,
    bright_black: String,
    bright_red: String,
    bright_green: String,
    bright_yellow: String,
    bright_blue: String,
    bright_magenta: String,
    bright_cyan: String,
    bright_white: String,
}

/// The 16 colour names, in palette order.
const NAMES: [(&str, Color); 16] = [
    ("black", Color::Black),
    ("red", Color::Red),
    ("green", Color::Green),
    ("yellow", Color::Yellow),
    ("blue", Color::Blue),
    ("magenta", Color::Magenta),
    ("cyan", Color::Cyan),
    ("white", Color::Gray),
    ("bright-black", Color::DarkGray),
    ("bright-red", Color::LightRed),
    ("bright-green", Color::LightGreen),
    ("bright-yellow", Color::LightYellow),
    ("bright-blue", Color::LightBlue),
    ("bright-magenta", Color::LightMagenta),
    ("bright-cyan", Color::LightCyan),
    ("bright-white", Color::White),
];

/// `#rrggbb` as an RGB colour.
fn rgb(text: &str) -> Result<Color, String> {
    let wrong = || format!("{text:?} is not a colour: give #rrggbb");
    let hex = text.strip_prefix('#').filter(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
    let hex = hex.ok_or_else(wrong)?;
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).map_err(|_| wrong());
    Ok(Color::Rgb(byte(0)?, byte(2)?, byte(4)?))
}

/// A role's colour: `#rrggbb` or one of the 16 names.
fn color(text: &str) -> Result<Color, String> {
    if text.starts_with('#') {
        return rgb(text);
    }
    NAMES
        .iter()
        .find(|(name, _)| *name == text)
        .map(|(_, color)| *color)
        .ok_or_else(|| format!("{text:?} is not a colour: give #rrggbb or one of the 16 names (black … bright-white)"))
}

impl RoleFile {
    fn style(&self) -> Result<Style, String> {
        let mut style = Style::new();
        if let Some(fg) = &self.fg {
            style = style.fg(color(fg)?);
        }
        if let Some(bg) = &self.bg {
            style = style.bg(color(bg)?);
        }
        for (on, modifier) in [
            (self.bold, Modifier::BOLD),
            (self.dim, Modifier::DIM),
            (self.italic, Modifier::ITALIC),
            (self.underlined, Modifier::UNDERLINED),
            (self.reversed, Modifier::REVERSED),
            (self.crossed_out, Modifier::CROSSED_OUT),
        ] {
            if on {
                style = style.add_modifier(modifier);
            }
        }
        Ok(style)
    }
}

impl PaletteFile {
    fn palette(&self) -> Result<Palette, String> {
        let ansi = [
            &self.black,
            &self.red,
            &self.green,
            &self.yellow,
            &self.blue,
            &self.magenta,
            &self.cyan,
            &self.white,
            &self.bright_black,
            &self.bright_red,
            &self.bright_green,
            &self.bright_yellow,
            &self.bright_blue,
            &self.bright_magenta,
            &self.bright_cyan,
            &self.bright_white,
        ];
        let mut colors = [Color::Reset; 16];
        for ((slot, text), (name, _)) in colors.iter_mut().zip(ansi).zip(NAMES) {
            *slot = rgb(text).map_err(|error| format!("[terminal] {name}: {error}"))?;
        }
        let foreground = rgb(&self.foreground).map_err(|error| format!("[terminal] foreground: {error}"))?;
        let background = rgb(&self.background).map_err(|error| format!("[terminal] background: {error}"))?;
        Ok(Palette { ansi: colors, foreground, background })
    }
}

impl Theme {
    /// A theme from its file's text.
    pub fn parse(name: &str, text: &str) -> Result<Self, String> {
        let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
        if syntax_theme(&file.syntax).is_none() {
            return Err(format!("syntax = {:?} is not a syntax theme Scry has", file.syntax));
        }
        let mut theme = Self::new(name);
        theme.syntax = file.syntax;
        for (key, value) in &file.roles {
            let role = Role::parse(key).ok_or_else(|| format!("[roles]: {key:?} is not a role"))?;
            let style = value.style().map_err(|error| format!("[roles] {key}: {error}"))?;
            theme.roles.insert(role, style);
        }
        theme.palette = file.terminal.as_ref().map(PaletteFile::palette).transpose()?;
        Ok(theme)
    }
}
