//! `scry tui`'s own settings, `tui.toml` in the client configuration
//! directory: the glyph set and per-glyph overrides, the theme and role
//! overrides, documents and the keyboard. A missing `glyphs` key means the
//! first-start glyph check has not been answered. A missing `theme` is
//! `tokyo-night` when `COLORTERM` is `truecolor` or `24bit`, and `terminal`
//! otherwise; it names a built-in theme or a file in `themes/` beside this
//! one (the format is `style/themes/terminal.toml`'s, plus an optional
//! `extends`). With role overrides, the name moves into a `[theme]` table,
//! since TOML cannot have `theme` be both a name and a table; a problem in
//! `[theme.roles]` drops only the overrides. Theme…, the glyph check and
//! its image question, and About's Turn on write their choice back through
//! `save`, which changes only that key: every other line, comment and table
//! form stays as written:
//!
//! ```toml
//! glyphs = "unicode"
//!
//! [theme]
//! name = "catppuccin-latte"
//!
//! [theme.roles]
//! "text.muted" = { fg = "#6c6f85", italic = true }
//!
//! [glyph-overrides]
//! changed = "Δ"
//!
//! [documents]
//! temporary-tabs = true
//! inline-graphics = true
//! refresh-quiet-ms = 2000
//! refresh-min-interval-ms = 15000
//! refresh-max-wait-ms = 30000
//! line-numbers = true
//! word-wrap = true
//!
//! [keyboard]
//! disambiguate = true
//! ```

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use super::document::Timings;
use super::glyphs::GlyphSet;
use super::style::{self, Overrides};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Settings {
    /// `nerd`, `unicode` or `ascii`; absent until the glyph check is answered.
    pub glyphs: Option<String>,
    /// The theme's name: `terminal`, `tokyo-night`, `catppuccin-latte`,
    /// `high-contrast` or a user theme's; absent, chosen by `COLORTERM`
    /// ([`style::Catalogue::pick`]). `theme = "name"`, or `name` in a
    /// `[theme]` table.
    #[serde(default, deserialize_with = "style::setting_name")]
    pub theme: Option<String>,
    /// `[theme.roles]`, read apart so that a problem in it drops only the
    /// overrides.
    #[serde(skip)]
    pub theme_roles: Overrides,
    #[serde(default)]
    pub glyph_overrides: BTreeMap<String, String>,
    #[serde(default)]
    pub documents: Documents,
    #[serde(default)]
    pub keyboard: Keyboard,
}

/// How keys are read from the terminal.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct Keyboard {
    /// Ask for the kitty keyboard protocol's disambiguated keys and their
    /// shifted keys, so that Ctrl+Shift+Z and Ctrl+Shift+P arrive apart
    /// from Ctrl+Z and Ctrl+P and Alt+Shift with punctuation arrives
    /// shifted, when the startup query finds the protocol. False pushes
    /// neither flag.
    pub disambiguate: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self { disambiguate: true }
    }
}

/// How documents open, render and refresh.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields, default)]
pub struct Documents {
    /// Browsing opens a Temporary tab that the next file replaces.
    pub temporary_tabs: bool,
    /// Images and diagrams drawn in Preview; off shows their text.
    pub inline_graphics: bool,
    pub refresh_quiet_ms: u64,
    pub refresh_min_interval_ms: u64,
    pub refresh_max_wait_ms: u64,
    /// Source shows line numbers in a gutter.
    pub line_numbers: bool,
    /// Source wraps a Markdown file's long lines at words; other files
    /// scroll sideways. A command changes it for the document shown.
    pub word_wrap: bool,
}

impl Default for Documents {
    fn default() -> Self {
        let timings = Timings::default();
        let ms = |duration: Duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
        Self {
            temporary_tabs: true,
            inline_graphics: true,
            refresh_quiet_ms: ms(timings.quiet),
            refresh_min_interval_ms: ms(timings.min_interval),
            refresh_max_wait_ms: ms(timings.max_wait),
            line_numbers: true,
            word_wrap: true,
        }
    }
}

impl Documents {
    /// The Following file refresh timings.
    pub fn timings(&self) -> Timings {
        Timings {
            quiet: Duration::from_millis(self.refresh_quiet_ms),
            min_interval: Duration::from_millis(self.refresh_min_interval_ms),
            max_wait: Duration::from_millis(self.refresh_max_wait_ms),
        }
    }
}

impl Settings {
    pub fn path(config: &Path) -> PathBuf {
        config.join("tui.toml")
    }

    /// The settings in `path`; a missing file is the defaults.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|error| format!("{}: {error}", path.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut settings: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        settings.theme_roles = Overrides::parse(text);
        if let Some(glyphs) = &settings.glyphs
            && GlyphSet::parse(glyphs).is_none()
        {
            return Err(format!("glyphs = {glyphs:?} is not \"nerd\", \"unicode\" or \"ascii\""));
        }
        settings.documents.timings().validate().map_err(|error| format!("[documents]: {error}"))?;
        Ok(settings)
    }

    /// The configured set: the design's default, `nerd`, until one is chosen.
    pub fn glyph_set(&self) -> GlyphSet {
        self.glyphs.as_deref().and_then(GlyphSet::parse).unwrap_or_default()
    }

    /// The first-start glyph check is still due.
    pub fn glyph_check_due(&self) -> bool {
        self.glyphs.is_none()
    }
}

/// Records the chosen glyph set in `path`, changing only its `glyphs` key.
pub fn save_glyphs(path: &Path, set: GlyphSet) -> io::Result<()> {
    save(path, |root| put(root, "glyphs", set.name()))
}

/// Records the chosen theme in `path`, changing only that key: `name` in
/// its `[theme]` table when it has one, otherwise `theme`.
pub fn save_theme(path: &Path, name: &str) -> io::Result<()> {
    save(path, |root| match root.get_mut("theme") {
        Some(toml_edit::Item::Table(theme)) => {
            // `[theme.roles]` alone leaves `[theme]` implicit: its header
            // goes in with `name`, after the comments and keys above it.
            theme.set_implicit(false);
            put(theme, "name", name);
        }
        Some(toml_edit::Item::Value(toml_edit::Value::InlineTable(theme))) => put(theme, "name", name),
        _ => put(root, "theme", name),
    })
}

/// Records whether inline images are drawn in `path`, changing only
/// `[documents] inline-graphics`: the glyph check's Does not show writes
/// `false`, About's Turn on `true` (spec 022, Terminal checks 5).
pub fn save_inline_graphics(path: &Path, on: bool) -> io::Result<()> {
    save(path, |root| match root.get_mut("documents") {
        Some(toml_edit::Item::Table(documents)) => {
            documents.set_implicit(false);
            put(documents, "inline-graphics", on);
        }
        Some(toml_edit::Item::Value(toml_edit::Value::InlineTable(documents))) => {
            put(documents, "inline-graphics", on);
        }
        _ => {
            let mut documents = toml_edit::Table::new();
            put(&mut documents, "inline-graphics", on);
            root.insert("documents", toml_edit::Item::Table(documents));
        }
    })
}

/// Sets `key` to `new` in `table`, keeping the comment beside a value
/// it replaces.
fn put(table: &mut dyn toml_edit::TableLike, key: &str, new: impl Into<toml_edit::Value>) {
    match table.get_mut(key).and_then(toml_edit::Item::as_value_mut) {
        Some(value) => {
            let decor = value.decor().clone();
            *value = new.into();
            *value.decor_mut() = decor;
        }
        None => {
            table.insert(key, toml_edit::value(new));
        }
    }
}

/// Changes `path`'s settings with `change` and writes them back, every
/// other line, comment and table form as it was.
fn save(path: &Path, change: impl FnOnce(&mut toml_edit::Table)) -> io::Result<()> {
    let invalid = |error: String| io::Error::new(io::ErrorKind::InvalidData, error);
    let mut document = match std::fs::read_to_string(path) {
        Ok(text) => {
            text.parse::<toml_edit::DocumentMut>().map_err(|error| invalid(format!("{}: {error}", path.display())))?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => toml_edit::DocumentMut::new(),
        Err(error) => return Err(error),
    };
    change(document.as_table_mut());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("toml.partial");
    std::fs::write(&partial, document.to_string())?;
    std::fs::rename(&partial, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_parse_and_refusals() {
        let settings = Settings::parse("").unwrap();
        assert!(settings.glyph_check_due());
        assert_eq!(settings.glyph_set(), GlyphSet::Nerd);
        let settings = Settings::parse("glyphs = \"ascii\"\n[glyph-overrides]\ninput = \"ask\"\n").unwrap();
        assert_eq!((settings.glyph_set(), settings.glyph_check_due()), (GlyphSet::Ascii, false));
        assert_eq!(settings.glyph_overrides["input"], "ask");
        assert!(Settings::parse("glyphs = \"emoji\"").is_err());
        assert!(Settings::parse("colour = 1").is_err());
        let settings = Settings::parse("[documents]\ntemporary-tabs = false\nrefresh-quiet-ms = 500\n").unwrap();
        assert!(!settings.documents.temporary_tabs && settings.documents.inline_graphics);
        assert!(settings.documents.line_numbers, "line numbers are on unless turned off");
        assert!(!Settings::parse("[documents]\nline-numbers = false\n").unwrap().documents.line_numbers);
        assert!(settings.documents.word_wrap, "Markdown wraps unless turned off");
        assert!(!Settings::parse("[documents]\nword-wrap = false\n").unwrap().documents.word_wrap);
        assert_eq!(settings.documents.timings().quiet, Duration::from_millis(500));
        let backwards = Settings::parse("[documents]\nrefresh-quiet-ms = 60000\n").unwrap_err();
        assert!(backwards.contains("must not exceed"), "{backwards}");
        assert!(Settings::parse("[documents]\nrefresh-max-wait-ms = 0\n").is_err());
    }

    #[test]
    fn a_theme_is_accepted() {
        let settings = Settings::parse("theme = \"terminal\"\nglyphs = \"unicode\"\n").unwrap();
        assert_eq!((settings.theme.as_deref(), settings.glyph_set()), (Some("terminal"), GlyphSet::Unicode));
        assert_eq!(Settings::parse("").unwrap().theme, None);
    }

    #[test]
    fn a_theme_table_names_the_theme_beside_its_role_overrides() {
        use crate::tui::style::Role;
        let text = "glyphs = \"ascii\"\n[theme]\nname = \"dusk\"\n[theme.roles]\n\"text.muted\" = { fg = \"red\" }\n";
        let settings = Settings::parse(text).unwrap();
        assert_eq!((settings.theme.as_deref(), settings.glyph_set()), (Some("dusk"), GlyphSet::Ascii));
        assert_eq!(settings.theme_roles.roles().collect::<Vec<_>>(), [Role::TextMuted]);
        // Overrides with no name: the theme is chosen by COLORTERM.
        let settings = Settings::parse("[theme.roles]\ntext = { bold = true }\n").unwrap();
        assert_eq!((settings.theme, settings.theme_roles.roles().count()), (None, 1));
        // A problem in the overrides drops them alone, keeping the other settings.
        let settings = Settings::parse("glyphs = \"ascii\"\n[theme.roles]\nnope = {}\n").unwrap();
        assert_eq!(settings.glyph_set(), GlyphSet::Ascii);
        assert_eq!(settings.theme_roles.problem().and_then(super::super::style::Problem::line), Some(3));
        // The table takes `name` and `roles` only.
        let error = Settings::parse("[theme]\nnmae = \"dusk\"\n").unwrap_err();
        assert!(error.contains("nmae"), "{error}");
        assert!(Settings::parse("theme = 3\n").is_err());
    }

    #[test]
    fn saving_the_theme_keeps_other_keys_and_the_theme_table() {
        let dir = std::env::temp_dir().join(format!("scry-tui-theme-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = Settings::path(&dir);
        save_theme(&path, "catppuccin-latte").unwrap();
        assert_eq!(Settings::load(&path).unwrap().theme.as_deref(), Some("catppuccin-latte"));
        std::fs::write(&path, "glyphs = \"ascii\"\ntheme = \"terminal\"\n[documents]\ntemporary-tabs = false\n")
            .unwrap();
        save_theme(&path, "high-contrast").unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!((settings.theme.as_deref(), settings.glyph_set()), (Some("high-contrast"), GlyphSet::Ascii));
        assert!(!settings.documents.temporary_tabs);
        std::fs::write(&path, "[theme.roles]\ntext = { bold = true }\n").unwrap();
        save_theme(&path, "dusk").unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!((settings.theme.as_deref(), settings.theme_roles.roles().count()), (Some("dusk"), 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saving_changes_only_its_own_key_in_a_commented_file() {
        let dir = std::env::temp_dir().join(format!("scry-tui-commented-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = Settings::path(&dir);
        let file = |before: &str, save: &dyn Fn(&Path), after: &str| {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, before).unwrap();
            save(&path);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), after);
            Settings::load(&path).unwrap()
        };
        let named = "# My Scry settings.\n\
                     glyphs = \"nerd\"  # the font has icons\n\
                     theme = \"terminal\" # follows Ghostty\n\
                     \n\
                     # Off: every file opens Kept.\n\
                     [documents]\n\
                     temporary-tabs = false\n\
                     \n\
                     [glyph-overrides]\n\
                     changed = \"Δ\"   # a delta\n";
        let both = |path: &Path| {
            save_theme(path, "catppuccin-latte").unwrap();
            save_glyphs(path, GlyphSet::Ascii).unwrap();
        };
        let settings = file(
            named,
            &both,
            &named.replace("\"nerd\"  #", "\"ascii\"  #").replace("\"terminal\" #", "\"catppuccin-latte\" #"),
        );
        assert_eq!((settings.theme.as_deref(), settings.glyph_set()), (Some("catppuccin-latte"), GlyphSet::Ascii));
        let table = "glyphs = \"unicode\"\n\
                     \n\
                     [theme] # mine\n\
                     name = \"dusk\"\n\
                     \n\
                     # Quieter muted text.\n\
                     [theme.roles]\n\
                     \"text.muted\" = { fg = \"#6c6f85\", italic = true }\n\
                     \"tab.active\" = { bold = true }\n";
        let settings = file(table, &both, &table.replace("unicode", "ascii").replace("dusk", "catppuccin-latte"));
        assert_eq!((settings.theme.as_deref(), settings.theme_roles.roles().count()), (Some("catppuccin-latte"), 2));
        // `[theme.roles]` alone: `glyphs`, then `[theme]` with `name`, go in
        // above the file's first line; no line of the file changes.
        let roles = "# Overrides only.\n\
                     [theme.roles]\n\
                     \"text.muted\" = { fg = \"#6c6f85\", italic = true } # softer\n\
                     \n\
                     [keyboard]\n\
                     disambiguate = false\n";
        let added = format!("glyphs = \"ascii\"\n[theme]\nname = \"catppuccin-latte\"\n{roles}");
        let settings = file(roles, &both, &added);
        assert_eq!((settings.theme.as_deref(), settings.glyph_set()), (Some("catppuccin-latte"), GlyphSet::Ascii));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Spec 022, Terminal checks 5: the image check's answer changes
    /// `[documents] inline-graphics` alone, in a file without the table, one
    /// with it and comments, and one with it inline.
    #[test]
    fn saving_inline_graphics_changes_only_that_key() {
        let dir = std::env::temp_dir().join(format!("scry-tui-graphics-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = Settings::path(&dir);
        let saved = |before: Option<&str>, on: bool| {
            let _ = std::fs::remove_file(&path);
            if let Some(before) = before {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&path, before).unwrap();
            }
            save_inline_graphics(&path, on).unwrap();
            let text = std::fs::read_to_string(&path).unwrap();
            assert_eq!(Settings::load(&path).unwrap().documents.inline_graphics, on, "{text}");
            text
        };
        assert_eq!(saved(None, false), "[documents]\ninline-graphics = false\n");
        let glyphs = "glyphs = \"ascii\" # mine\n\n[keyboard]\ndisambiguate = false\n";
        assert_eq!(saved(Some(glyphs), false), format!("{glyphs}\n[documents]\ninline-graphics = false\n"));
        let commented = "# Mine.\n\
                         glyphs = \"nerd\"\n\
                         \n\
                         # Documents.\n\
                         [documents]\n\
                         temporary-tabs = false # Kept\n\
                         inline-graphics = true  # the terminal draws them\n\
                         line-numbers = false\n\
                         \n\
                         [keyboard]\n\
                         disambiguate = true\n";
        let off = saved(Some(commented), false);
        assert_eq!(off, commented.replace("= true  # the", "= false  # the"));
        assert_eq!(saved(Some(&off), true), commented);
        let added = saved(Some("[documents]\nline-numbers = false\n"), false);
        assert_eq!(added, "[documents]\nline-numbers = false\ninline-graphics = false\n");
        let inline = saved(Some("documents = { temporary-tabs = false }\n"), false);
        assert_eq!(inline, "documents = { temporary-tabs = false , inline-graphics = false }\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keyboard_disambiguation_is_on_unless_turned_off() {
        assert!(Settings::default().keyboard.disambiguate);
        assert!(Settings::parse("glyphs = \"nerd\"\n").unwrap().keyboard.disambiguate);
        assert!(!Settings::parse("[keyboard]\ndisambiguate = false\n").unwrap().keyboard.disambiguate);
        assert!(Settings::parse("[keyboard]\nkitty = true\n").is_err());
    }

    #[test]
    fn saving_the_choice_keeps_other_keys() {
        let dir = std::env::temp_dir().join(format!("scry-tui-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = Settings::path(&dir);
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        save_glyphs(&path, GlyphSet::Unicode).unwrap();
        assert_eq!(Settings::load(&path).unwrap().glyph_set(), GlyphSet::Unicode);
        std::fs::write(&path, "glyphs = \"nerd\"\n[glyph-overrides]\nchanged = \"Δ\"\n").unwrap();
        save_glyphs(&path, GlyphSet::Ascii).unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!((settings.glyph_set(), settings.glyph_overrides["changed"].as_str()), (GlyphSet::Ascii, "Δ"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
