//! File-type icons: the `nerd` glyph drawn before a file's name in the
//! navigator, on its tab and in Find file. A file the tables do not know,
//! and every file in the `unicode` and `ascii` sets, takes the glyph
//! table's generic `file` icon (with the user's override, if any).
//!
//! The tables are adapted from Fresh's `view/file_icons.rs`
//! (<https://github.com/sinelaw/fresh>, `crates/fresh-editor/src/view/file_icons.rs`
//! at c3b9259846fd8a81fe05c9ddfe8a5cff65ba5411):
//!
//!   Copyright (c) Noam Lewis
//!
//!   This program is free software: you can redistribute it and/or modify it
//!   under the terms of the GNU General Public License as published by the
//!   Free Software Foundation, either version 3 of the License, or (at your
//!   option) any later version (GPL-3.0-or-later).
//!
//! Changes from Fresh's: no colours, since every cell is styled through a
//! role and an icon takes its row's; Markdown (`md`, `markdown`, and so
//! `README.md`) uses `nf-dev-markdown`, as the v3.1 mockup resolved it,
//! where Fresh uses `nf-oct-markdown` and `nf-oct-book`; Fresh's default
//! and folder icons give way to the glyph table's `file`, `folder` and
//! `folder-open`. Every code point is the Nerd Fonts glyph named beside it
//! (v3), and each is one cell, as the glyph table's are.

use super::glyphs::{Glyph, GlyphSet, Glyphs};

/// Whole file names, lower case, matched case-insensitively before the
/// extension.
const BY_NAME: &[(&str, &str)] = &[
    ("cargo.toml", "\u{e7a8}"), // dev-rust
    ("cargo.lock", "\u{e7a8}"),
    ("package.json", "\u{e71e}"), // dev-npm
    ("package-lock.json", "\u{e71e}"),
    ("dockerfile", "\u{e7b0}"), // dev-docker
    ("makefile", "\u{e673}"),   // seti-makefile
    ("license", "\u{e60a}"),    // seti-license
    ("license.md", "\u{e60a}"),
    ("readme", "\u{f405}"),     // oct-book
    (".gitignore", "\u{e702}"), // dev-git
    (".gitattributes", "\u{e702}"),
    (".gitmodules", "\u{e702}"),
    (".editorconfig", "\u{e615}"), // seti-config
    ("flake.nix", "\u{f313}"),     // linux-nixos
    ("todo.md", "\u{e69c}"),       // seti-todo
];

/// Any `.env` file (`.env`, `.env.local`, …): `seti-config`.
const ENV: &str = "\u{e615}";

/// Extensions, lower case, without the dot.
const BY_EXTENSION: &[(&str, &str)] = &[
    ("rs", "\u{e7a8}"), // dev-rust
    ("py", "\u{e606}"), // seti-python
    ("js", "\u{e74e}"), // dev-javascript
    ("mjs", "\u{e74e}"),
    ("cjs", "\u{e74e}"),
    ("ts", "\u{e628}"), // seti-typescript
    ("mts", "\u{e628}"),
    ("cts", "\u{e628}"),
    ("tsx", "\u{e7ba}"), // dev-react
    ("jsx", "\u{e7ba}"),
    ("json", "\u{e60b}"), // seti-json
    ("jsonc", "\u{e60b}"),
    ("md", "\u{e73e}"), // dev-markdown
    ("markdown", "\u{e73e}"),
    ("toml", "\u{e6b2}"), // custom-toml
    ("yml", "\u{e6a8}"),  // seti-yml
    ("yaml", "\u{e6a8}"),
    ("html", "\u{e736}"), // dev-html5
    ("htm", "\u{e736}"),
    ("css", "\u{e749}"),  // dev-css3
    ("scss", "\u{e74b}"), // dev-sass
    ("sass", "\u{e74b}"),
    ("go", "\u{e627}"), // seti-go
    ("c", "\u{e61e}"),  // custom-c
    ("h", "\u{e61e}"),
    ("cpp", "\u{e61d}"), // custom-cpp
    ("cc", "\u{e61d}"),
    ("hpp", "\u{e61d}"),
    ("java", "\u{e738}"),  // dev-java
    ("kt", "\u{f1219}"),   // md-language_kotlin
    ("swift", "\u{e699}"), // seti-swift
    ("cs", "\u{f031b}"),   // md-language_csharp
    ("lua", "\u{e620}"),   // seti-lua
    ("rb", "\u{e739}"),    // dev-ruby
    ("php", "\u{e73d}"),   // dev-php
    ("hs", "\u{e61f}"),    // seti-haskell
    ("ex", "\u{e62d}"),    // seti-elixir
    ("exs", "\u{e62d}"),
    ("zig", "\u{e6a9}"),   // seti-zig
    ("jl", "\u{e624}"),    // seti-julia
    ("dart", "\u{e798}"),  // dev-dart
    ("scala", "\u{e68e}"), // seti-scala
    ("ml", "\u{e67a}"),    // seti-ocaml
    ("clj", "\u{e642}"),   // seti-clojure
    ("elm", "\u{e62c}"),   // custom-elm
    ("pl", "\u{e67e}"),    // seti-perl
    ("r", "\u{e68a}"),     // seti-r
    ("sh", "\u{e795}"),    // dev-terminal
    ("bash", "\u{e795}"),
    ("zsh", "\u{e795}"),
    ("fish", "\u{e795}"),
    ("ps1", "\u{e683}"),     // seti-powershell
    ("vim", "\u{e7c5}"),     // dev-vim
    ("nix", "\u{f313}"),     // linux-nixos
    ("svelte", "\u{e697}"),  // seti-svelte
    ("vue", "\u{e6a0}"),     // seti-vue
    ("graphql", "\u{e662}"), // seti-graphql
    ("prisma", "\u{e684}"),  // seti-prisma
    ("tf", "\u{e69a}"),      // seti-terraform
    ("xml", "\u{e619}"),     // seti-xml
    ("csv", "\u{e64a}"),     // seti-csv
    ("tsv", "\u{e64a}"),
    ("sql", "\u{f01bc}"), // md-database
    ("db", "\u{e64d}"),   // seti-db
    ("lock", "\u{e672}"), // seti-lock
    ("txt", "\u{f0f6}"),  // fa-file_text_o
    ("log", "\u{f0f6}"),
    ("tex", "\u{e69b}"), // seti-tex
    ("pdf", "\u{e67d}"), // seti-pdf
    ("png", "\u{f1c5}"), // fa-file_image_o
    ("jpg", "\u{f1c5}"),
    ("jpeg", "\u{f1c5}"),
    ("gif", "\u{f1c5}"),
    ("webp", "\u{f1c5}"),
    ("ico", "\u{f1c5}"),
    ("svg", "\u{f0721}"), // md-svg
    ("mp4", "\u{e69f}"),  // seti-video
    ("mov", "\u{e69f}"),
    ("mkv", "\u{e69f}"),
    ("webm", "\u{e69f}"),
    ("mp3", "\u{e638}"), // seti-audio
    ("wav", "\u{e638}"),
    ("flac", "\u{e638}"),
    ("ogg", "\u{e638}"),
    ("m4a", "\u{e638}"),
    ("zip", "\u{e6aa}"), // seti-zip
    ("gz", "\u{e6aa}"),
    ("tar", "\u{e6aa}"),
    ("xz", "\u{e6aa}"),
    ("tgz", "\u{e6aa}"),
    ("zst", "\u{e6aa}"),
    ("ini", "\u{e615}"), // seti-config
    ("conf", "\u{e615}"),
    ("cfg", "\u{e615}"),
    ("env", "\u{e615}"),
];

/// The `nerd` icon for a file named `name` (a bare name or a path; only the
/// last component counts): its whole name if the table knows it, else its
/// extension, else none.
pub fn nerd(name: &str) -> Option<&'static str> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = base.to_ascii_lowercase();
    if let Some((_, icon)) = BY_NAME.iter().find(|(known, _)| *known == lower) {
        return Some(icon);
    }
    if lower.starts_with(".env") {
        return Some(ENV);
    }
    let (_, extension) = lower.rsplit_once('.')?;
    BY_EXTENSION.iter().find(|(known, _)| *known == extension).map(|(_, icon)| *icon)
}

/// The icon drawn before a file's name: its type's in `nerd`, otherwise
/// and in `unicode` and `ascii` the generic `file` glyph.
pub fn file<'a>(glyphs: &'a Glyphs, name: &str) -> &'a str {
    match glyphs.set() {
        GlyphSet::Nerd => nerd(name).unwrap_or_else(|| glyphs.get(Glyph::File)),
        GlyphSet::Unicode | GlyphSet::Ascii => glyphs.get(Glyph::File),
    }
}

/// Every distinct `nerd` file-type icon, in table order, for the glyph
/// check.
pub fn distinct() -> Vec<&'static str> {
    let mut icons: Vec<&'static str> = Vec::new();
    for (_, icon) in BY_NAME.iter().chain(BY_EXTENSION) {
        if !icons.contains(icon) {
            icons.push(icon);
        }
    }
    icons
}

/// The glyph check's file-type rows: every distinct icon between bars,
/// `per_row` to a row, so an icon drawn wider than its cell pushes the
/// bars out of line.
pub fn sample_rows(per_row: usize) -> Vec<String> {
    distinct().chunks(per_row.max(1)).map(|row| format!("|{}|", row.join("|"))).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::tui::glyphs::{one_cell, width};

    #[test]
    fn every_file_icon_is_one_cell_without_emoji_or_selectors() {
        for (key, icon) in BY_NAME.iter().chain(BY_EXTENSION) {
            assert!(one_cell(icon), "{key}: {icon:?} is {} cells", width(icon));
            assert_eq!(icon.chars().count(), 1, "{key}: one character");
        }
        assert!(one_cell(ENV));
        for (key, _) in BY_NAME.iter().chain(BY_EXTENSION) {
            assert_eq!(*key, key.to_ascii_lowercase(), "keys are lower case");
        }
    }

    #[test]
    fn the_table_covers_about_sixty_kinds_of_file() {
        let kinds = distinct().len();
        assert!((55..=70).contains(&kinds), "{kinds} distinct icons");
        let keys: Vec<&str> = BY_NAME.iter().chain(BY_EXTENSION).map(|(key, _)| *key).collect();
        let mut unique = keys.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), keys.len(), "no name or extension twice");
    }

    #[test]
    fn names_win_over_extensions_case_and_path_ignored() {
        assert_eq!(nerd("Cargo.toml"), Some("\u{e7a8}"), "the Rust icon, not TOML's");
        assert_eq!(nerd("config.toml"), Some("\u{e6b2}"));
        assert_eq!(nerd("src/main.RS"), Some("\u{e7a8}"), "case and path ignored");
        assert_eq!(nerd("C:\\work\\lib.rs"), Some("\u{e7a8}"), "a Windows path too");
        assert_eq!(nerd("README.md"), Some("\u{e73e}"), "Markdown, as the mockup draws it");
        assert_eq!(nerd("README"), Some("\u{f405}"));
        assert_eq!(nerd("Makefile"), Some("\u{e673}"));
        assert_eq!(nerd("TODO.md"), Some("\u{e69c}"));
        assert_eq!(nerd(".env.local"), Some(ENV));
        assert_eq!(nerd("photo.JPEG"), Some("\u{f1c5}"));
        assert_eq!(nerd("no_extension"), None);
        assert_eq!(nerd("archive.unknownext"), None);
        assert_eq!(nerd("trailing."), None);
    }

    #[test]
    fn only_nerd_draws_file_types_and_others_draw_the_generic_file_glyph() {
        let none = BTreeMap::new();
        let (nerd_set, _) = Glyphs::new(GlyphSet::Nerd, &none);
        assert_eq!(file(&nerd_set, "lib.rs"), "\u{e7a8}");
        assert_eq!(file(&nerd_set, "notes.xyz"), Glyph::File.text(GlyphSet::Nerd));
        for set in [GlyphSet::Unicode, GlyphSet::Ascii] {
            let (glyphs, _) = Glyphs::new(set, &none);
            assert_eq!(file(&glyphs, "lib.rs"), Glyph::File.text(set), "{}", set.name());
            assert_eq!(file(&glyphs, "notes.xyz"), Glyph::File.text(set), "{}", set.name());
        }
        // The generic icon follows the user's `file` override.
        let over: BTreeMap<String, String> = [("file".to_string(), "f".to_string())].into();
        let (overridden, warnings) = Glyphs::new(GlyphSet::Nerd, &over);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((file(&overridden, "notes.xyz"), file(&overridden, "lib.rs")), ("f", "\u{e7a8}"));
    }

    #[test]
    fn sample_rows_keep_their_bars_aligned() {
        let rows = sample_rows(21);
        assert_eq!(rows.len(), distinct().len().div_ceil(21));
        for row in &rows {
            let icons = row.matches('|').count() - 1;
            assert_eq!(width(row), icons * 2 + 1, "{row}");
        }
    }
}
