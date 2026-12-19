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
    WorkspaceLocal,
    WorkspaceRemote,
    WorkspaceContainer,
    Project,
    Branch,
    FolderOpen,
    Source,
    Preview,
    Diff,
    Close,
    Modified,
    Filter,
    Search,
    History,
    Plus,
    Layout,
    Restore,
}

/// Name, meaning, `nerd` (the Nerd Fonts class in the comment), `unicode`, `ascii`.
/// The entries after `file` are chrome icons, with the Nerd Fonts classes
/// the v3.1 mockup's README resolved; `unicode` and `ascii` draw one
/// workspace mark for every route.
const TABLE: [(Glyph, &str, &str, &str, &str, &str); 32] = [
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
    // nf-md-laptop
    (Glyph::WorkspaceLocal, "workspace-local", "Workspace on this machine", "\u{f0322}", "▣", "#"),
    // nf-md-server
    (Glyph::WorkspaceRemote, "workspace-remote", "Workspace on another machine", "\u{f048b}", "▣", "#"),
    // nf-md-docker
    (Glyph::WorkspaceContainer, "workspace-container", "Workspace in a container", "\u{f0868}", "▣", "#"),
    // nf-oct-repo
    (Glyph::Project, "project", "Project", "\u{f401}", "◇", "*"),
    // nf-dev-git_branch
    (Glyph::Branch, "branch", "Current branch", "\u{e725}", "⎇", "@"),
    // nf-md-folder_open
    (Glyph::FolderOpen, "folder-open", "Expanded folder", "\u{f0770}", "▾", "v"),
    // nf-md-code_braces
    (Glyph::Source, "source", "Source", "\u{f0169}", "≡", "{}"),
    // nf-md-eye
    (Glyph::Preview, "preview", "Preview", "\u{f0208}", "◉", "o"),
    // nf-md-file_compare
    (Glyph::Diff, "diff", "Diff", "\u{f08aa}", "±", "+-"),
    // nf-md-close
    (Glyph::Close, "close", "Close", "\u{f0156}", "×", "x"),
    // nf-md-circle_medium
    (Glyph::Modified, "modified", "Unsaved changes", "\u{f09de}", "●", "+"),
    // nf-md-filter
    (Glyph::Filter, "filter", "Filter", "\u{f0232}", "⌕", "="),
    // nf-md-magnify
    (Glyph::Search, "search", "Search", "\u{f0349}", "⌕", "/"),
    // nf-md-history
    (Glyph::History, "history", "Terminal history", "\u{f02da}", "↺", "<<"),
    // nf-md-plus
    (Glyph::Plus, "plus", "Add: a group's new row, Add folder…, an empty state's offers", "\u{f0415}", "+", "+"),
    // The v3.1 mockup's status line draws `⊞ Layout` in both sets.
    (Glyph::Layout, "layout", "The status line's Layout button", "⊞", "⊞", "#"),
    // nf-md-window_restore
    (Glyph::Restore, "restore", "A maximized group: click to restore", "\u{f05b2}", "⊟", "^"),
];

impl Glyph {
    pub const ALL: [Self; 32] = [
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
        Self::WorkspaceLocal,
        Self::WorkspaceRemote,
        Self::WorkspaceContainer,
        Self::Project,
        Self::Branch,
        Self::FolderOpen,
        Self::Source,
        Self::Preview,
        Self::Diff,
        Self::Close,
        Self::Modified,
        Self::Filter,
        Self::Search,
        Self::History,
        Self::Plus,
        Self::Layout,
        Self::Restore,
    ];

    /// The chrome icons: every entry after the status, kind and tree marks.
    pub const ICONS: [Self; 17] = [
        Self::WorkspaceLocal,
        Self::WorkspaceRemote,
        Self::WorkspaceContainer,
        Self::Project,
        Self::Branch,
        Self::FolderOpen,
        Self::Source,
        Self::Preview,
        Self::Diff,
        Self::Close,
        Self::Modified,
        Self::Filter,
        Self::Search,
        Self::History,
        Self::Plus,
        Self::Layout,
        Self::Restore,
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
    between_bars(set, &glyphs)
}

/// The glyph check's second sample: the chrome icons between bars.
pub fn icon_sample(set: GlyphSet) -> String {
    between_bars(set, &Glyph::ICONS)
}

/// `glyphs` in `set` between bars, or between spaces in `ascii`.
fn between_bars(set: GlyphSet, glyphs: &[Glyph]) -> String {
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
        for set in [GlyphSet::Nerd, GlyphSet::Unicode] {
            let icons = icon_sample(set);
            assert_eq!(width(&icons), 35, "{icons}");
        }
        assert!(icon_sample(GlyphSet::Ascii).starts_with(" # # # * @ v {} o +- x"), "{}", icon_sample(GlyphSet::Ascii));
    }

    #[test]
    fn chrome_icons_are_the_mockups_nerd_font_classes_with_one_workspace_mark_elsewhere() {
        let nerd = |glyph: Glyph| glyph.text(GlyphSet::Nerd);
        let expected = [
            (Glyph::WorkspaceLocal, "\u{f0322}"),
            (Glyph::WorkspaceRemote, "\u{f048b}"),
            (Glyph::WorkspaceContainer, "\u{f0868}"),
            (Glyph::Project, "\u{f401}"),
            (Glyph::Branch, "\u{e725}"),
            (Glyph::FolderOpen, "\u{f0770}"),
            (Glyph::Source, "\u{f0169}"),
            (Glyph::Preview, "\u{f0208}"),
            (Glyph::Diff, "\u{f08aa}"),
            (Glyph::Close, "\u{f0156}"),
            (Glyph::Modified, "\u{f09de}"),
            (Glyph::Filter, "\u{f0232}"),
            (Glyph::Search, "\u{f0349}"),
            (Glyph::History, "\u{f02da}"),
            (Glyph::Plus, "\u{f0415}"),
            (Glyph::Layout, "⊞"),
            (Glyph::Restore, "\u{f05b2}"),
        ];
        assert_eq!(expected.map(|(glyph, _)| glyph), Glyph::ICONS);
        for (glyph, text) in expected {
            assert_eq!(nerd(glyph), text, "{}", glyph.name());
        }
        for route in [Glyph::WorkspaceLocal, Glyph::WorkspaceRemote, Glyph::WorkspaceContainer] {
            assert_eq!((route.text(GlyphSet::Unicode), route.text(GlyphSet::Ascii)), ("▣", "#"), "{}", route.name());
        }
        assert_eq!((Glyph::Layout.text(GlyphSet::Ascii), Glyph::Restore.text(GlyphSet::Ascii)), ("#", "^"));
        assert_eq!(Glyph::by_name("folder-open"), Some(Glyph::FolderOpen));
        assert_eq!(Glyph::by_name("workspace-container"), Some(Glyph::WorkspaceContainer));
    }

    /// Icons 1 and 2: the spec's `unicode` and `ascii` forms of each chrome
    /// icon, and the generic file mark every file carries outside `nerd`.
    #[test]
    fn chrome_icons_and_the_file_mark_have_the_specs_unicode_and_ascii_forms() {
        let table = [
            (Glyph::WorkspaceLocal, "▣", "#"),
            (Glyph::WorkspaceRemote, "▣", "#"),
            (Glyph::WorkspaceContainer, "▣", "#"),
            (Glyph::Project, "◇", "*"),
            (Glyph::Branch, "⎇", "@"),
            (Glyph::FolderOpen, "▾", "v"),
            (Glyph::Source, "≡", "{}"),
            (Glyph::Preview, "◉", "o"),
            (Glyph::Diff, "±", "+-"),
            (Glyph::Close, "×", "x"),
            (Glyph::Modified, "●", "+"),
            (Glyph::Filter, "⌕", "="),
            (Glyph::Search, "⌕", "/"),
            (Glyph::History, "↺", "<<"),
            (Glyph::File, "·", "-"),
        ];
        for (glyph, unicode, ascii) in table {
            assert_eq!(
                (glyph.text(GlyphSet::Unicode), glyph.text(GlyphSet::Ascii)),
                (unicode, ascii),
                "{}",
                glyph.name()
            );
        }
    }
}
