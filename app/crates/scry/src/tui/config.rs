//! `scry tui`'s own settings, `tui.toml` in the client configuration
//! directory: the glyph set and per-glyph overrides, the theme, documents
//! and the keyboard. A missing `glyphs` key means the first-start glyph
//! check has not been answered. A missing `theme` is `tokyo-night` when
//! `COLORTERM` is `truecolor` or `24bit`, and `terminal` otherwise.
//!
//! ```toml
//! glyphs = "unicode"
//! theme = "catppuccin-latte"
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Settings {
    /// `nerd`, `unicode` or `ascii`; absent until the glyph check is answered.
    pub glyphs: Option<String>,
    /// The theme's name: `terminal`, `tokyo-night`, `catppuccin-latte` or
    /// `high-contrast`; absent, chosen by `COLORTERM` ([`super::style::pick`]).
    pub theme: Option<String>,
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
    /// Ask for the kitty keyboard protocol's disambiguated keys, so that
    /// Ctrl+Shift+Z and Ctrl+Shift+P arrive apart from Ctrl+Z and Ctrl+P
    /// where the terminal supports it; others ignore the request.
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
        let settings: Self = toml::from_str(text).map_err(|error| error.to_string())?;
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

/// Records the chosen glyph set in `path`, keeping the file's other keys.
pub fn save_glyphs(path: &Path, set: GlyphSet) -> io::Result<()> {
    let invalid = |error: String| io::Error::new(io::ErrorKind::InvalidData, error);
    let mut table = match std::fs::read_to_string(path) {
        Ok(text) => text.parse::<toml::Table>().map_err(|error| invalid(format!("{}: {error}", path.display())))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => toml::Table::new(),
        Err(error) => return Err(error),
    };
    table.insert("glyphs".into(), toml::Value::String(set.name().into()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = toml::to_string(&table).map_err(|error| invalid(error.to_string()))?;
    let partial = path.with_extension("toml.partial");
    std::fs::write(&partial, text)?;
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
