//! The glyph table: every status, kind and tree marker Scry draws, by name,
//! in three sets. `nerd` expects a Nerd Font Mono variant, `unicode` uses
//! symbols common monospace fonts carry, and `ascii` uses words. Every
//! `nerd` and `unicode` glyph is one cell under the width tables Ratatui
//! measures with; none has default emoji presentation or a variation
//! selector.

use std::collections::BTreeMap;

use ratatui::text::Span;

/// Which column of the table Scry draws from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlyphSet {
    #[default]
    Nerd,
    Unicode,
    Ascii,
}

impl GlyphSet {
    pub const ALL: [Self; 3] = [Self::Nerd, Self::Unicode, Self::Ascii];

    pub fn name(self) -> &'static str {
        match self {
            Self::Nerd => "nerd",
            Self::Unicode => "unicode",
            Self::Ascii => "ascii",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|set| set.name() == text)
    }
}

/// A named entry of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Glyph {
    Changed,
    Input,
    Error,
    Finished,
    FinishedRead,
    Review,
    Running,
    Stale,
    Disconnected,
    Ahead,
    Behind,
    Agent,
    Shell,
    Folder,
    File,
}

/// Name, meaning, `nerd` (the Nerd Fonts class in the comment), `unicode`, `ascii`.
const TABLE: [(Glyph, &str, &str, &str, &str, &str); 15] = [
    // nf-md-file_document_edit
    (Glyph::Changed, "changed", "Changed files", "\u{f0dc8}", "±", "files"),
    // nf-md-account_question
    (Glyph::Input, "input", "Needs input", "\u{f0b59}", "?", "input"),
    // nf-md-alert_circle
    (Glyph::Error, "error", "Unresolved error", "\u{f0028}", "✗", "error"),
    // nf-md-check_circle
    (Glyph::Finished, "finished", "Finished, unread", "\u{f05e0}", "●", "done*"),
    // nf-md-check_circle_outline
    (Glyph::FinishedRead, "finished-read", "Finished, read", "\u{f05e1}", "○", "done"),
    // nf-md-source_commit
    (Glyph::Review, "review", "Commits awaiting review", "\u{f0718}", "◇", "review"),
    // nf-md-play_circle
    (Glyph::Running, "running", "Running agents and shells", "\u{f040c}", "↻", "run"),
    // nf-md-cloud_question
    (Glyph::Stale, "stale", "Stale or unknown state", "\u{f0a39}", "◌", "stale"),
    // nf-md-lan_disconnect
    (Glyph::Disconnected, "disconnected", "Workspace disconnected", "\u{f0319}", "⊘", "offline"),
    // nf-md-arrow_up
    (Glyph::Ahead, "ahead", "Branch ahead of upstream", "\u{f005d}", "↑", "ahead"),
    // nf-md-arrow_down
    (Glyph::Behind, "behind", "Branch behind upstream", "\u{f0045}", "↓", "behind"),
    // nf-md-robot
    (Glyph::Agent, "agent", "Agent or agent profile", "\u{f06a9}", "◆", "agent"),
    // nf-oct-terminal
    (Glyph::Shell, "shell", "Shell or shell profile", "\u{f489}", "❯", "shell"),
    // nf-md-folder
    (Glyph::Folder, "folder", "Folder", "\u{f024b}", "▸", ">"),
    // nf-md-file
    (Glyph::File, "file", "File", "\u{f0214}", "·", "-"),
];

impl Glyph {
    pub const ALL: [Self; 15] = [
        Self::Changed,
        Self::Input,
        Self::Error,
        Self::Finished,
        Self::FinishedRead,
        Self::Review,
        Self::Running,
        Self::Stale,
        Self::Disconnected,
        Self::Ahead,
        Self::Behind,
        Self::Agent,
        Self::Shell,
        Self::Folder,
        Self::File,
    ];

    fn entry(self) -> &'static (Glyph, &'static str, &'static str, &'static str, &'static str, &'static str) {
        TABLE.iter().find(|entry| entry.0 == self).expect("every glyph is in the table")
    }

    /// The configuration name, as profile `icon` values and overrides use it.
    pub fn name(self) -> &'static str {
        self.entry().1
    }

    /// What the glyph means, for the legend.
    pub fn meaning(self) -> &'static str {
        self.entry().2
    }

    pub fn by_name(name: &str) -> Option<Self> {
        TABLE.iter().find(|entry| entry.1 == name).map(|entry| entry.0)
    }

    /// The table's text for `set`.
    pub fn text(self, set: GlyphSet) -> &'static str {
        let entry = self.entry();
        match set {
            GlyphSet::Nerd => entry.3,
            GlyphSet::Unicode => entry.4,
            GlyphSet::Ascii => entry.5,
        }
    }
}

/// Terminal cells `text` occupies, measured as Ratatui lays it out.
pub fn width(text: &str) -> usize {
    Span::raw(text).width()
}

/// Whether `text` is drawable as one glyph of a symbol set: one cell, no
/// control character and no variation selector.
pub fn one_cell(text: &str) -> bool {
    width(text) == 1 && !text.chars().any(|c| c.is_control() || matches!(c, '\u{fe00}'..='\u{fe0f}'))
}

/// The configured set with the user's overrides applied.
#[derive(Clone, Debug, Default)]
pub struct Glyphs {
    set: GlyphSet,
    overrides: BTreeMap<Glyph, String>,
}

impl Glyphs {
    /// The set with `overrides` (glyph name to text). An override that names
    /// no glyph, or that is not one cell in a symbol set (printable ASCII in
    /// `ascii`), is left out with a warning.
    pub fn new(set: GlyphSet, overrides: &BTreeMap<String, String>) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let mut kept = BTreeMap::new();
        for (name, text) in overrides {
            let Some(glyph) = Glyph::by_name(name) else {
                warnings.push(format!("glyph override {name:?} names no glyph"));
                continue;
            };
            let fits = match set {
                GlyphSet::Ascii => !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic()),
                GlyphSet::Nerd | GlyphSet::Unicode => one_cell(text),
            };
            if fits {
                kept.insert(glyph, text.clone());
            } else {
                warnings.push(format!("glyph override {name:?} = {text:?} does not fit the {} set", set.name()));
            }
        }
        (Self { set, overrides: kept }, warnings)
    }

    pub fn set(&self) -> GlyphSet {
        self.set
    }

    pub fn overridden(&self) -> impl Iterator<Item = Glyph> + '_ {
        self.overrides.keys().copied()
    }

    pub fn get(&self, glyph: Glyph) -> &str {
        self.overrides.get(&glyph).map_or_else(|| glyph.text(self.set), String::as_str)
    }

    /// Words rather than symbols.
    pub fn is_ascii(&self) -> bool {
        self.set == GlyphSet::Ascii
    }
}

/// The glyph check's sample: each status glyph between bars, so a glyph
/// drawn wider than its cell pushes the bars out of line.
pub fn sample(set: GlyphSet) -> String {
    let glyphs = [
        Glyph::Changed,
        Glyph::Input,
        Glyph::Error,
        Glyph::Finished,
        Glyph::Review,
        Glyph::Running,
        Glyph::Stale,
        Glyph::Disconnected,
        Glyph::Agent,
        Glyph::Shell,
        Glyph::Folder,
        Glyph::File,
    ];
    let separator = if set == GlyphSet::Ascii { " " } else { "|" };
    let parts: Vec<&str> = glyphs.iter().map(|glyph| glyph.text(set)).collect();
    format!("{separator}{}{separator}", parts.join(separator))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_symbol_glyph_is_one_cell_without_emoji_or_selectors() {
        for glyph in Glyph::ALL {
            for set in [GlyphSet::Nerd, GlyphSet::Unicode] {
                let text = glyph.text(set);
                assert!(one_cell(text), "{} in {} is {text:?}, {} cells", glyph.name(), set.name(), width(text));
                assert_eq!(text.chars().count(), 1, "{} in {}: one character", glyph.name(), set.name());
            }
            let ascii = glyph.text(GlyphSet::Ascii);
            assert!(!ascii.is_empty() && ascii.bytes().all(|b| b.is_ascii_graphic()), "{}", glyph.name());
        }
    }

    #[test]
    fn nerd_glyphs_are_the_named_nerd_font_classes() {
        assert_eq!(Glyph::Changed.text(GlyphSet::Nerd), "\u{f0dc8}");
        assert_eq!(Glyph::Shell.text(GlyphSet::Nerd), "\u{f489}");
        assert_eq!(Glyph::File.text(GlyphSet::Nerd), "\u{f0214}");
    }

    #[test]
    fn names_round_trip_and_the_table_is_complete() {
        assert_eq!(TABLE.len(), Glyph::ALL.len());
        for glyph in Glyph::ALL {
            assert_eq!(Glyph::by_name(glyph.name()), Some(glyph));
        }
        assert_eq!(Glyph::by_name("sparkles"), None);
        for set in GlyphSet::ALL {
            assert_eq!(GlyphSet::parse(set.name()), Some(set));
        }
    }

    #[test]
    fn overrides_apply_when_they_fit_the_set() {
        let overrides: BTreeMap<String, String> = [
            ("changed".to_string(), "Δ".to_string()),
            ("input".to_string(), "??".to_string()),
            ("bogus".to_string(), "x".to_string()),
            ("error".to_string(), "\u{2757}".to_string()),
            ("review".to_string(), "*\u{fe0f}".to_string()),
        ]
        .into();
        let (glyphs, warnings) = Glyphs::new(GlyphSet::Unicode, &overrides);
        assert_eq!(glyphs.get(Glyph::Changed), "Δ");
        assert_eq!(glyphs.get(Glyph::Input), "?", "two cells is refused");
        assert_eq!(glyphs.get(Glyph::Error), "✗", "an emoji-presentation character is refused");
        assert_eq!(glyphs.get(Glyph::Review), "◇", "a variation selector is refused");
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        let words: BTreeMap<String, String> = [("input".to_string(), "ask".to_string())].into();
        let (ascii, warnings) = Glyphs::new(GlyphSet::Ascii, &words);
        assert_eq!((ascii.get(Glyph::Input), warnings.len()), ("ask", 0));
    }

    #[test]
    fn samples_keep_their_bars_aligned() {
        let unicode = sample(GlyphSet::Unicode);
        assert_eq!(width(&unicode), 25, "{unicode}");
        assert_eq!(width(&sample(GlyphSet::Nerd)), 25);
        assert!(sample(GlyphSet::Ascii).contains("files input error"));
    }
}
