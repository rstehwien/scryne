//! An archive in Preview (spec 023, Archives): its entries as a tree,
//! drawn as the navigator draws its Files rows. Folders come first, then
//! files, each by name ignoring case; a folder has the disclosure marker
//! and its glyph, a file its icon, two cells deeper for each level. Sizes
//! and dates are columns at the row's right end in `text.muted`; the date
//! goes first, then the size, where the name would keep fewer than
//! [`NAME_ROOM`] cells. A name too long for its row is cut with `…`.
//!
//! The listing is the daemon's (`file.archive`): the archive is never
//! read here, and an entry never opens or extracts. A folder folds and
//! unfolds with a click on its marker or Enter on its line, as a data
//! file's objects do. A listing the daemon stopped at its bound ends with
//! a line that says so.

use std::collections::{BTreeMap, BTreeSet};

use scryne_client::files::Listing;
use scryne_protocol::methods::{ArchiveEntry, EntryKind};
use scryne_protocol::types::{NameEncoding, Time};

use super::chrome;
use super::fallback::grouped;
use super::glyphs::{Glyph, Glyphs, width as cells};
use super::icons;
use super::markdown::{Line, Piece, Rendered, Span};
use super::navigator;
use super::style::{Role, Styles};

/// The cells a name keeps before the date, then the size, give way to it.
pub const NAME_ROOM: usize = 16;
/// The size column's width: `1023 KiB` at most.
const SIZE: usize = 8;
/// The date column's width: `2026-12-19 10:30`.
const DATE: usize = 16;
/// Cells after the columns, as the navigator leaves at a row's end.
const MARGIN: usize = 1;

/// Bytes as a person reads them, in whole units: `512 B`, `13 KiB`.
pub fn size_text(bytes: u64) -> String {
    const KIB: u64 = 1024;
    match bytes {
        bytes if bytes >= KIB * KIB * KIB * KIB => format!("{} TiB", bytes / (KIB * KIB * KIB * KIB)),
        bytes if bytes >= KIB * KIB * KIB => format!("{} GiB", bytes / (KIB * KIB * KIB)),
        bytes if bytes >= KIB * KIB => format!("{} MiB", bytes / (KIB * KIB)),
        bytes if bytes >= KIB => format!("{} KiB", bytes / KIB),
        bytes => format!("{bytes} B"),
    }
}

/// A recorded time as the date column shows it, in UTC: `2026-12-19 10:30`.
pub fn date_text(time: &Time) -> String {
    let text = time.as_str();
    format!("{} {}", &text[..10], &text[11..16])
}

/// A name inside the archive as shown: a name that is not UTF-8 in angle
/// brackets, as `scry` names such paths.
fn shown_name(name: &scryne_protocol::types::Name) -> String {
    match name.encoding {
        NameEncoding::Utf8 => name.value.clone(),
        _ => format!("<{}>", name.value),
    }
}

/// A folder of the tree: its own entry, when the archive has one, its
/// folders by name ignoring case, and its files.
#[derive(Default)]
struct Folder<'a> {
    entry: Option<&'a ArchiveEntry>,
    folders: BTreeMap<(String, String), Folder<'a>>,
    files: Vec<(String, &'a ArchiveEntry)>,
}

impl<'a> Folder<'a> {
    fn folder(&mut self, name: String) -> &mut Self {
        self.folders.entry((name.to_lowercase(), name)).or_default()
    }

    /// Puts an entry where its path says, making the folders above it
    /// that the archive does not list itself.
    fn insert(&mut self, entry: &'a ArchiveEntry) {
        let Some((last, above)) = entry.segments.split_last() else { return };
        let mut folder = self;
        for name in above {
            folder = folder.folder(shown_name(name));
        }
        if entry.kind == EntryKind::Directory {
            folder.folder(shown_name(last)).entry = Some(entry);
        } else {
            folder.files.push((shown_name(last), entry));
        }
    }
}

/// The columns at a row's right end in `width` cells: the size, when
/// `size` is given, and the date, as room allows.
fn columns(size: Option<u64>, time: Option<&Time>, width: usize) -> String {
    let lead = 1 + MARGIN;
    let both = lead + SIZE + 2 + DATE;
    let size = size.map(size_text).unwrap_or_default();
    let date = time.map(date_text).unwrap_or_default();
    if width >= NAME_ROOM + both {
        format!("{size:>SIZE$}  {date:<DATE$}")
    } else if width >= NAME_ROOM + lead + SIZE {
        format!("{size:>SIZE$}")
    } else {
        String::new()
    }
}

/// The layout's work: a row per folder and file, by depth.
struct Rows<'a> {
    out: &'a mut Rendered,
    folded: &'a BTreeSet<String>,
    glyphs: &'a Glyphs,
    styles: &'a Styles,
    width: usize,
}

impl Rows<'_> {
    /// One row: `left` cut to leave room for the columns, which end
    /// [`MARGIN`] cells short of the row's end.
    fn row(&mut self, left: Vec<Span>, right: String, fold: Option<String>) {
        let set = self.glyphs.set();
        let right_width = cells(&right);
        let room = if right.is_empty() { self.width } else { self.width.saturating_sub(right_width + 1 + MARGIN) };
        let mut spans: Vec<Span> = Vec::new();
        let mut used = 0;
        for span in left {
            let left_room = room.saturating_sub(used);
            let text = chrome::fit_end_text(&span.text, left_room, set);
            used += cells(&text);
            let cut = text != span.text;
            spans.push(Span { text, ..span });
            if cut {
                break;
            }
        }
        if !right.is_empty() {
            let pad = self.width.saturating_sub(MARGIN + used + right_width).max(1);
            spans.push(Span { text: " ".repeat(pad), style: self.styles.of(Role::Text), source: None });
            spans.push(Span { text: right, style: self.styles.of(Role::TextMuted), source: None });
        }
        if let Some(path) = fold {
            self.out.folds.insert(self.out.pieces.len(), path);
        }
        self.out.pieces.push(Piece::Line(Line { spans, block: None }));
    }

    /// The rows of `folder`, whose path is `path`, at `lead` cells.
    fn folder(&mut self, folder: &Folder<'_>, path: &str, lead: usize) {
        let role = |name: &str| if name.starts_with('.') { Role::TextMuted } else { Role::Text };
        for ((_, name), child) in &folder.folders {
            let inner = format!("{path}/{name}");
            let open = !self.folded.contains(&inner);
            let left = vec![
                Span {
                    text: format!("{}{}", " ".repeat(lead), navigator::folder_mark(self.glyphs, open)),
                    style: self.styles.of(Role::Text),
                    source: None,
                },
                Span { text: name.clone(), style: self.styles.of(role(name)), source: None },
            ];
            let time = child.entry.and_then(|entry| entry.modified_at.as_ref());
            let right = columns(None, time, self.width);
            self.row(left, right, Some(inner.clone()));
            if open {
                self.folder(child, &inner, lead + 2);
            }
        }
        let mut files: Vec<&(String, &ArchiveEntry)> = folder.files.iter().collect();
        files.sort_by_cached_key(|(name, _)| (name.to_lowercase(), name.clone()));
        for (name, entry) in files {
            let left = vec![
                Span {
                    text: format!("{}  {} ", " ".repeat(lead), icons::file(self.glyphs, name)),
                    style: self.styles.of(Role::Text),
                    source: None,
                },
                Span { text: name.clone(), style: self.styles.of(role(name)), source: None },
            ];
            let right = columns(Some(entry.length.0), entry.modified_at.as_ref(), self.width);
            self.row(left, right, None);
        }
    }
}

/// The note a listing the daemon stopped at its bound ends with.
pub fn truncated_note(listing: &Listing) -> Option<String> {
    let shown = grouped(u64::try_from(listing.entries.len()).unwrap_or(u64::MAX));
    listing.truncated.then(|| format!("Showing the first {shown} entries · the archive holds more"))
}

/// An archive's entries laid out as a tree `width` cells wide, the folders
/// in `folded` closed.
pub fn render(listing: &Listing, folded: &BTreeSet<String>, glyphs: &Glyphs, width: u16, styles: &Styles) -> Rendered {
    let mut out = Rendered { width, ..Rendered::default() };
    let mut root = Folder::default();
    for entry in &listing.entries {
        root.insert(entry);
    }
    let mut rows = Rows { out: &mut out, folded, glyphs, styles, width: usize::from(width) };
    rows.folder(&root, "", 0);
    let muted = styles.of(Role::TextMuted);
    let mut note = |text: String| {
        let line = Line { spans: vec![Span { text, style: muted, source: None }], block: None };
        out.pieces.push(Piece::Line(line));
    };
    if listing.entries.is_empty() {
        note(format!("{} The archive is empty", glyphs.get(Glyph::Folder)));
    }
    if let Some(said) = truncated_note(listing) {
        note(said);
    }
    out
}

#[cfg(test)]
mod tests {
    use scryne_protocol::types::{Digest, FileVersion, Name};
    use serde_json::json;

    use super::*;
    use crate::tui::glyphs::GlyphSet;

    fn entry(path: &str, kind: &str, length: u64, time: Option<&str>) -> ArchiveEntry {
        serde_json::from_value(json!({
            "segments": path.split('/').map(|name| json!({"encoding": "utf8", "value": name})).collect::<Vec<_>>(),
            "kind": kind, "length": length.to_string(), "modifiedAt": time,
        }))
        .unwrap()
    }

    fn version() -> FileVersion {
        serde_json::from_value(json!({
            "file": {"workspaceId": "w1", "rootId": "r1", "segments": [{"encoding": "utf8", "value": "site.zip"}]},
            "revision": "a1", "length": "100", "sha256": Digest::of(b"zip").hex(), "modifiedAt": null,
            "mediaType": "application/zip", "kind": "binary", "encodingHint": "unknown", "lineEndings": null,
            "nativeId": null, "consistency": "checked"
        }))
        .unwrap()
    }

    fn listing(entries: &[ArchiveEntry], truncated: bool) -> Listing {
        let page = serde_json::from_value(json!({
            "version": version(), "items": entries, "nextCursor": null, "snapshotId": "s1",
            "total": entries.len(), "truncated": truncated,
        }))
        .unwrap();
        Listing::new(page)
    }

    fn texts(rendered: &Rendered) -> Vec<String> {
        rendered
            .pieces
            .iter()
            .map(|piece| match piece {
                Piece::Line(line) => line.text(),
                Piece::Visual(_) => String::new(),
            })
            .collect()
    }

    const NOON: &str = "2026-12-19T12:05:09.000Z";

    fn site() -> Listing {
        listing(
            &[
                entry("site/index.html", "file", 5120, Some(NOON)),
                entry("README.md", "file", 300, Some(NOON)),
                entry("site", "directory", 0, Some(NOON)),
                entry("site/assets/logo.png", "file", 13_312, Some(NOON)),
                entry("site/About.html", "file", 2_000_000, None),
                entry("bin", "directory", 0, None),
            ],
            false,
        )
    }

    #[test]
    fn folders_come_first_then_files_by_name_with_size_and_date_columns() {
        let glyphs = Glyphs::new(GlyphSet::Unicode, &BTreeMap::new()).0;
        let styles = Styles::terminal(true);
        let rendered = render(&site(), &BTreeSet::new(), &glyphs, 60, &styles);
        let rows = texts(&rendered);
        let trimmed: Vec<&str> = rows.iter().map(|row| row.trim_end()).collect();
        let readme = icons::file(&glyphs, "README.md");
        let html = icons::file(&glyphs, "index.html");
        let png = icons::file(&glyphs, "logo.png");
        let folder = |open| navigator::folder_mark(&glyphs, open);
        assert_eq!(rows.len(), 7, "{rows:#?}");
        // Folders first (a folder the archive only implies too), by name
        // ignoring case, then files; each level two cells deeper.
        assert!(trimmed[0].starts_with(&format!("{}bin", folder(true))), "{rows:#?}");
        assert!(trimmed[1].starts_with(&format!("{}site", folder(true))), "{rows:#?}");
        assert!(trimmed[2].starts_with(&format!("  {}assets", folder(true))), "{rows:#?}");
        assert!(trimmed[3].starts_with(&format!("      {png} logo.png")), "{rows:#?}");
        assert!(trimmed[4].starts_with(&format!("    {} About.html", icons::file(&glyphs, "About.html"))));
        assert!(trimmed[5].starts_with(&format!("    {html} index.html")), "{rows:#?}");
        assert!(trimmed[6].starts_with(&format!("  {readme} README.md")), "{rows:#?}");
        // The columns end one cell short of the row: size right-aligned,
        // then the date in UTC; a folder has no size, an entry with no
        // time no date.
        assert!(rows.iter().all(|row| cells(row) == 59), "{rows:#?}");
        assert!(trimmed[5].ends_with("   5 KiB  2026-12-19 12:05"), "{}", trimmed[5]);
        assert!(trimmed[3].ends_with("  13 KiB  2026-12-19 12:05"), "{}", trimmed[3]);
        assert!(trimmed[4].ends_with("   1 MiB"), "{}", trimmed[4]);
        assert!(trimmed[1].ends_with("site          2026-12-19 12:05") || trimmed[1].ends_with("2026-12-19 12:05"));
        assert!(!trimmed[1].contains(" B "), "a folder has no size: {}", trimmed[1]);
        assert_eq!(trimmed[0].trim_end(), format!("{}bin", folder(true)), "no time, no date");
        // The columns are text.muted, the names text.
        let Piece::Line(line) = &rendered.pieces[5] else { panic!() };
        assert_eq!(line.spans.last().unwrap().style, styles.of(Role::TextMuted));
        assert_eq!(line.spans[1].style, styles.of(Role::Text));
        // Folders carry their fold paths.
        assert_eq!(rendered.folds.get(&1).map(String::as_str), Some("/site"));
        assert_eq!(rendered.folds.get(&2).map(String::as_str), Some("/site/assets"));
        assert_eq!(rendered.folds.get(&3), None);
    }

    #[test]
    fn a_folded_folder_hides_its_rows_and_narrow_rows_lose_the_date_then_the_size() {
        let glyphs = Glyphs::new(GlyphSet::Unicode, &BTreeMap::new()).0;
        let styles = Styles::terminal(true);
        let folded = BTreeSet::from(["/site".to_string()]);
        let rows = texts(&render(&site(), &folded, &glyphs, 60, &styles));
        assert_eq!(rows.len(), 3, "{rows:#?}");
        assert!(rows[1].starts_with(&navigator::folder_mark(&glyphs, false)), "closed: {rows:#?}");
        // Narrow: the date goes, then the size; a long name is cut with …
        let rows = texts(&render(&site(), &BTreeSet::new(), &glyphs, 30, &styles));
        assert!(rows[5].trim_end().ends_with("5 KiB") && !rows[5].contains("2026"), "{rows:#?}");
        let rows = texts(&render(&site(), &BTreeSet::new(), &glyphs, 18, &styles));
        assert!(!rows[5].contains("KiB"), "{rows:#?}");
        let rows = texts(&render(&site(), &BTreeSet::new(), &glyphs, 10, &styles));
        assert!(rows.iter().all(|row| cells(row) <= 10), "{rows:#?}");
        assert!(rows[5].ends_with('…'), "{rows:#?}");
        // ASCII draws no triangles.
        let ascii = Glyphs::new(GlyphSet::Ascii, &BTreeMap::new()).0;
        let rows = texts(&render(&site(), &folded, &ascii, 60, &styles));
        assert!(rows.iter().all(|row| row.is_ascii()), "{rows:#?}");
    }

    #[test]
    fn a_truncated_listing_says_so_and_an_empty_one_says_it_is_empty() {
        let glyphs = Glyphs::new(GlyphSet::Unicode, &BTreeMap::new()).0;
        let styles = Styles::terminal(true);
        let cut = listing(&[entry("a.txt", "file", 1, None), entry("b.txt", "file", 1, None)], true);
        let rows = texts(&render(&cut, &BTreeSet::new(), &glyphs, 80, &styles));
        assert_eq!(rows.last().unwrap(), "Showing the first 2 entries · the archive holds more");
        let empty = texts(&render(&listing(&[], false), &BTreeSet::new(), &glyphs, 80, &styles));
        assert!(empty[0].ends_with("The archive is empty"), "{empty:?}");
        assert_eq!(size_text(999), "999 B");
        assert_eq!(size_text(5 * 1024 * 1024 + 7), "5 MiB");
        assert_eq!(date_text(&Time::parse(NOON).unwrap()), "2026-12-19 12:05");
        let odd = Name { encoding: NameEncoding::UnixBytes, value: "ff00".into() };
        assert_eq!(shown_name(&odd), "<ff00>");
    }
}
