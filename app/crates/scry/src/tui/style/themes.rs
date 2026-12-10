//! Theme files, the built-in themes, the user's themes and overrides.
//!
//! A theme is a TOML file: optionally the theme it `extends`, the syntax
//! theme it pairs with, a `[roles]` table and, for an RGB theme, a
//! `[terminal]` table of the 16 colours and default foreground and
//! background a session draws with. A theme that extends another starts
//! from that theme's roles, syntax theme and palette; one that extends
//! nothing starts from no roles and `terminal`'s syntax theme and session
//! colours (the ANSI theme, and the terminal's own 16 colours). The
//! built-in themes are such files, included at build; `themes/terminal.toml`
//! describes the format. Tokyo Night's syntax theme is bundled beside them
//! with its licence notice; every other syntax theme comes from `two-face`.
//!
//! The user's themes are the `*.toml` files in `themes/` in the client
//! configuration directory, each named by its file name; `[theme.roles]`
//! in `tui.toml` overrides single roles of whichever theme is active. A
//! file that does not parse, or names an unknown role, colour, syntax theme
//! or theme to extend, is not applied, and its [`Problem`] names the line.

use std::collections::BTreeMap;
use std::fmt;
use std::io::Cursor;
use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

use ratatui::style::{Color, Modifier, Style};
use serde::Deserialize;
use serde::de::{self, IgnoredAny, MapAccess, Visitor};
use toml::Spanned;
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

/// What is wrong with a theme file or `[theme.roles]`: the line it is on,
/// when it is known, and the problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    line: Option<usize>,
    message: String,
}

impl Problem {
    /// A problem at `span`, a byte range of `text`.
    fn at(text: &str, span: Option<Range<usize>>, message: impl Into<String>) -> Self {
        let line = span.map(|span| text.get(..span.start).unwrap_or(text).matches('\n').count() + 1);
        Self { line, message: message.into() }
    }

    /// A TOML error as a problem on one line.
    fn toml(text: &str, error: &toml::de::Error) -> Self {
        let message = error.message().trim().lines().map(str::trim).collect::<Vec<_>>().join("; ");
        Self::at(text, error.span(), message)
    }

    /// The line the problem is on, counted from 1.
    pub fn line(&self) -> Option<usize> {
        self.line
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// A theme file as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    extends: Option<Spanned<String>>,
    syntax: Option<Spanned<String>>,
    #[serde(default)]
    roles: Roles,
    terminal: Option<PaletteFile>,
}

/// A table of roles as written, each name with where it is.
type Roles = BTreeMap<Spanned<String>, RoleFile>;

/// One role: its colours and modifiers.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct RoleFile {
    fg: Option<Spanned<String>>,
    bg: Option<Spanned<String>>,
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
    foreground: Spanned<String>,
    background: Spanned<String>,
    black: Spanned<String>,
    red: Spanned<String>,
    green: Spanned<String>,
    yellow: Spanned<String>,
    blue: Spanned<String>,
    magenta: Spanned<String>,
    cyan: Spanned<String>,
    white: Spanned<String>,
    bright_black: Spanned<String>,
    bright_red: Spanned<String>,
    bright_green: Spanned<String>,
    bright_yellow: Spanned<String>,
    bright_blue: Spanned<String>,
    bright_magenta: Spanned<String>,
    bright_cyan: Spanned<String>,
    bright_white: Spanned<String>,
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
    /// The role's style; `key` names it in a problem.
    fn style(&self, key: &str, text: &str) -> Result<Style, Problem> {
        let ink = |value: &Spanned<String>| {
            color(value.get_ref()).map_err(|error| Problem::at(text, Some(value.span()), format!("{key}: {error}")))
        };
        let mut style = Style::new();
        if let Some(fg) = &self.fg {
            style = style.fg(ink(fg)?);
        }
        if let Some(bg) = &self.bg {
            style = style.bg(ink(bg)?);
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

/// A table of roles as styles; the first unknown role or colour in the
/// file is the problem.
fn styles(roles: &Roles, text: &str) -> Result<BTreeMap<Role, Style>, Problem> {
    let mut written: Vec<_> = roles.iter().collect();
    written.sort_by_key(|(key, _)| key.span().start);
    let mut styles = BTreeMap::new();
    for (key, value) in written {
        let name = key.get_ref();
        let role =
            Role::parse(name).ok_or_else(|| Problem::at(text, Some(key.span()), format!("{name:?} is not a role")))?;
        styles.insert(role, value.style(name, text)?);
    }
    Ok(styles)
}

impl PaletteFile {
    fn palette(&self, text: &str) -> Result<Palette, Problem> {
        let named = |name: &str, value: &Spanned<String>| {
            rgb(value.get_ref())
                .map_err(|error| Problem::at(text, Some(value.span()), format!("[terminal] {name}: {error}")))
        };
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
        for ((slot, value), (name, _)) in colors.iter_mut().zip(ansi).zip(NAMES) {
            *slot = named(name, value)?;
        }
        let foreground = named("foreground", &self.foreground)?;
        let background = named("background", &self.background)?;
        Ok(Palette { ansi: colors, foreground, background })
    }
}

impl Theme {
    /// A theme from its file's text. `base` gives the theme the file
    /// `extends`, or why it cannot be had.
    pub fn read(name: &str, text: &str, base: impl FnOnce(&str) -> Result<Theme, String>) -> Result<Self, Problem> {
        let file: File = toml::from_str(text).map_err(|error| Problem::toml(text, &error))?;
        let mut theme = match &file.extends {
            Some(extends) => {
                let mut theme = base(extends.get_ref()).map_err(|why| {
                    Problem::at(text, Some(extends.span()), format!("extends = {:?}: {why}", extends.get_ref()))
                })?;
                theme.name = name.into();
                theme
            }
            // `terminal`'s syntax theme and session colours.
            None => Self::new(name),
        };
        if let Some(syntax) = &file.syntax {
            if syntax_theme(syntax.get_ref()).is_none() {
                let message = format!("syntax = {:?} is not a syntax theme Scry has", syntax.get_ref());
                return Err(Problem::at(text, Some(syntax.span()), message));
            }
            theme.syntax.clone_from(syntax.get_ref());
        }
        theme.roles.extend(styles(&file.roles, text)?);
        if let Some(palette) = &file.terminal {
            theme.palette = Some(palette.palette(text)?);
        }
        Ok(theme)
    }

    /// A theme that extends nothing from its file's text.
    pub fn parse(name: &str, text: &str) -> Result<Self, String> {
        Self::read(name, text, |_| Err("this theme cannot extend another".into()))
            .map_err(|problem| problem.to_string())
    }

    /// The theme with `overrides` in place of its own styles for the roles
    /// they name.
    #[must_use]
    pub fn overridden(mut self, overrides: &Overrides) -> Self {
        self.roles.extend(overrides.roles.iter().map(|(role, style)| (*role, *style)));
        self
    }
}

/// `[theme.roles]` in `tui.toml`: single roles that override whichever
/// theme is active. With a problem, none apply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    roles: BTreeMap<Role, Style>,
    problem: Option<Problem>,
}

impl Overrides {
    /// The overrides in `tui.toml`'s text.
    pub fn parse(text: &str) -> Self {
        #[derive(Deserialize)]
        struct Settings {
            #[serde(default)]
            theme: Option<ThemeTable>,
        }
        let read = toml::from_str::<Settings>(text)
            .map_err(|error| Problem::toml(text, &error))
            .and_then(|settings| styles(&settings.theme.map(|table| table.roles).unwrap_or_default(), text));
        match read {
            Ok(roles) => Self { roles, problem: None },
            Err(problem) => Self { roles: BTreeMap::new(), problem: Some(problem) },
        }
    }

    /// Why none apply, if they do not.
    pub fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// The roles overridden.
    pub fn roles(&self) -> impl Iterator<Item = Role> + '_ {
        self.roles.keys().copied()
    }
}

/// The `theme` setting as written: a theme's name, or a `[theme]` table
/// of `name` and `roles`. `roles` is read only when `READ` is true.
struct ThemeTable<const READ: bool = true> {
    name: Option<String>,
    roles: Roles,
}

impl<'de, const READ: bool> Deserialize<'de> for ThemeTable<READ> {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Shape<const READ: bool>;
        impl<'de, const READ: bool> Visitor<'de> for Shape<READ> {
            type Value = ThemeTable<READ>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a theme's name, or a table of `name` and `roles`")
            }

            fn visit_str<E: de::Error>(self, name: &str) -> Result<Self::Value, E> {
                Ok(ThemeTable { name: Some(name.to_string()), roles: Roles::new() })
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut table = ThemeTable { name: None, roles: Roles::new() };
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "name" => table.name = Some(map.next_value()?),
                        "roles" if READ => table.roles = map.next_value()?,
                        "roles" => {
                            map.next_value::<IgnoredAny>()?;
                        }
                        other => return Err(de::Error::unknown_field(other, &["name", "roles"])),
                    }
                }
                Ok(table)
            }
        }
        deserializer.deserialize_any(Shape::<READ>)
    }
}

/// Reads the `theme` setting's name for `tui.toml`'s settings: `theme =
/// "name"`, or `name` in a `[theme]` table beside `[theme.roles]`, which
/// [`Overrides::parse`] reads.
pub fn setting_name<'de, D: de::Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    ThemeTable::<false>::deserialize(deserializer).map(|table| table.name)
}

/// A user's theme file, read and resolved.
#[derive(Clone, Debug)]
struct UserTheme {
    name: String,
    /// The file as notices name it, such as `themes/dusk.toml`.
    file: String,
    /// The theme, or the notice saying why it is not applied.
    theme: Result<Theme, String>,
}

/// One theme as Theme… lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed<'a> {
    pub name: &'a str,
    /// The user's file it comes from; none for a built-in theme.
    pub file: Option<&'a str>,
    /// Why it cannot be used.
    pub problem: Option<&'a str>,
}

/// Every theme `scry tui` can draw with: the built-in themes, the user's
/// theme files, and the overrides applied to whichever is active.
#[derive(Clone, Debug, Default)]
pub struct Catalogue {
    user: Vec<UserTheme>,
    overrides: Overrides,
}

impl Catalogue {
    /// The built-in themes, the `*.toml` files in `dir` (`themes/` in the
    /// client configuration directory; none when it is missing) and the
    /// overrides.
    pub fn load(dir: &Path, overrides: Overrides) -> Self {
        let mut files = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|extension| extension != "toml") || !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else { continue };
                let file = format!("themes/{name}.toml");
                let text = std::fs::read_to_string(&path).map_err(|error| error.to_string());
                files.push((name.to_string(), file, text));
            }
        }
        Self::from_files(files, overrides)
    }

    /// The built-in themes and the user's files, each its theme's name,
    /// the file as notices name it, and its text or why it could not be
    /// read.
    pub fn from_files(files: Vec<(String, String, Result<String, String>)>, overrides: Overrides) -> Self {
        let texts: BTreeMap<String, (String, Result<String, String>)> =
            files.into_iter().map(|(name, file, text)| (name, (file, text))).collect();
        let mut done = BTreeMap::new();
        let user = texts
            .iter()
            .map(|(name, (file, _))| UserTheme {
                name: name.clone(),
                file: file.clone(),
                theme: if names().any(|built| built == name) {
                    Err(format!(
                        "{file}: {name} is a built-in theme's name; name the file otherwise, with extends = {name:?}"
                    ))
                } else {
                    resolve(name, &texts, &mut done, &mut Vec::new())
                },
            })
            .collect();
        Self { user, overrides }
    }

    /// The built-in themes in order, then the user's by name.
    pub fn list(&self) -> Vec<Listed<'_>> {
        let built = names().map(|name| Listed { name, file: None, problem: None });
        let user = self.user.iter().map(|user| Listed {
            name: &user.name,
            file: Some(&user.file),
            problem: user.theme.as_ref().err().map(String::as_str),
        });
        built.chain(user).collect()
    }

    /// The theme `name`, overrides applied, or why it is not applied; none
    /// when there is no theme of that name. A built-in theme comes before a
    /// user's file of its name, which is refused.
    pub fn theme(&self, name: &str) -> Option<Result<Theme, String>> {
        let found = match (built_in(name), self.user.iter().find(|user| user.name == name)) {
            (Some(theme), _) => Ok(theme),
            (None, Some(user)) => user.theme.clone(),
            (None, None) => return None,
        };
        Some(found.map(|theme| theme.overridden(&self.overrides)))
    }

    /// The theme `setting` names, or the default for the terminal when it
    /// names none, and notices: a setting that names no theme, or a theme
    /// that is not applied, gives the default; every user file not applied
    /// and a problem in the overrides are told too.
    pub fn pick(&self, setting: Option<&str>, truecolor: bool) -> (Theme, Vec<String>) {
        let fallback = default_name(truecolor);
        let mut notices = Vec::new();
        if let Some(problem) = self.overrides.problem() {
            notices.push(format!("[theme.roles] not applied: tui.toml {problem}"));
        }
        for user in &self.user {
            let told_below = setting == Some(user.name.as_str()) && built_in(&user.name).is_none();
            if let Err(why) = &user.theme
                && !told_below
            {
                notices.push(format!("theme {:?} not applied: {why}", user.name));
            }
        }
        let default = || {
            let theme = built_in(fallback).unwrap_or_else(Theme::terminal);
            theme.overridden(&self.overrides)
        };
        let Some(name) = setting else { return (default(), notices) };
        let theme = match self.theme(name) {
            Some(Ok(theme)) => theme,
            Some(Err(why)) => {
                notices.push(format!("theme {name:?} not applied: {why}; using {fallback}"));
                default()
            }
            None => {
                let known = self.list().iter().map(|listed| listed.name).collect::<Vec<_>>().join(", ");
                notices.push(format!("theme {name:?} is not one of {known}; using {fallback}"));
                default()
            }
        };
        (theme, notices)
    }
}

/// The theme `name`: a built-in theme, or a user's file, resolving what it
/// extends first. `stack` holds the files being read, so that a file
/// extending itself, directly or not, is refused.
fn resolve(
    name: &str,
    texts: &BTreeMap<String, (String, Result<String, String>)>,
    done: &mut BTreeMap<String, Result<Theme, String>>,
    stack: &mut Vec<String>,
) -> Result<Theme, String> {
    if let Some(found) = done.get(name) {
        return found.clone();
    }
    if let Some(theme) = built_in(name) {
        return Ok(theme);
    }
    let Some((file, text)) = texts.get(name) else { return Err("no theme has that name".into()) };
    if stack.iter().any(|reading| reading == name) {
        return Err("themes that extend each other in a circle".into());
    }
    let result = match text {
        Err(error) => Err(format!("{file}: {error}")),
        Ok(text) => {
            stack.push(name.to_string());
            let read = Theme::read(name, text, |base| resolve(base, texts, done, stack));
            stack.pop();
            read.map_err(|problem| format!("{file} {problem}"))
        }
    };
    done.insert(name.to_string(), result.clone());
    result
}
