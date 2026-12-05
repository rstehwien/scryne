//! `scry tui`'s own settings, `tui.toml` in the client configuration
//! directory: the glyph set and per-glyph overrides. A missing `glyphs` key
//! means the first-start glyph check has not been answered.
//!
//! ```toml
//! glyphs = "unicode"
//!
//! [glyph-overrides]
//! changed = "Δ"
//! ```

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::glyphs::GlyphSet;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Settings {
    /// `nerd`, `unicode` or `ascii`; absent until the glyph check is answered.
    pub glyphs: Option<String>,
    #[serde(default)]
    pub glyph_overrides: BTreeMap<String, String>,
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
