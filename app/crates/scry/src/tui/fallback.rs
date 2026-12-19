//! The fallback (spec 023, Fallbacks): one line for a file Preview cannot
//! show, with the file's icon, one reason in `text.muted`, then
//! `[ Source ]` for a text file and `[ Open in default app ]`. The reason
//! is cut with `…` to fit any width; the status line names it whole on
//! hover.

use super::chrome;
use super::glyphs::{GlyphSet, width};

/// Why Preview cannot show a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Past the document limit, in bytes.
    TooLarge { bytes: u64, limit: u64 },
    /// A data file past the limit Preview formats, in bytes (Data files 5).
    TooLargeToFormat { bytes: u64, limit: u64 },
    /// A binary file of a type Preview does not draw.
    Binary,
    /// A program the preview needs is missing on the workspace's host.
    Missing { tool: String, workspace: String },
    /// The terminal draws no images: the half-block picture is shown
    /// instead.
    NoImages,
    /// The file could not be read.
    Unreadable(String),
}

impl Reason {
    /// The reason in words, whole.
    pub fn text(&self) -> String {
        match self {
            Self::TooLarge { bytes, limit } => {
                format!("Too large to show: {} bytes, past the {} MiB limit", grouped(*bytes), limit / 1024 / 1024)
            }
            Self::TooLargeToFormat { bytes, limit } => {
                format!("Too large to format: {} bytes, past the {} MiB limit", grouped(*bytes), limit / 1024 / 1024)
            }
            Self::Binary => "A binary file of a type Preview does not show".into(),
            Self::Missing { tool, workspace } => {
                format!("Needs {tool}, which {workspace}'s host does not have: install it there")
            }
            Self::NoImages => "This terminal draws no images: shown in half blocks".into(),
            Self::Unreadable(reason) => format!("It could not be read: {reason}"),
        }
    }
}

/// `n` with its thousands grouped by commas: `48,213`.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// A part of the line, for the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The icon and the reason: hovering names the reason whole.
    Reason,
    Source,
    Open,
}

impl Part {
    /// A button's label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Reason => "",
            Self::Source => "Source",
            Self::Open => "Open in default app",
        }
    }
}

/// The cells the reason keeps before a button gives way to it.
const REASON_ROOM: usize = 12;

/// The line's parts in `room` cells, left to right: the icon and reason,
/// cut with `…` to fit, then the buttons, `source` giving `[ Source ]`.
/// Each is its text and the cell it starts at. Where the reason would
/// have fewer than twelve cells, `[ Source ]` goes, then
/// `[ Open in default app ]`.
pub fn layout(icon: &str, reason: &str, source: bool, room: u16, set: GlyphSet) -> Vec<(Part, String, u16)> {
    let room = usize::from(room);
    let lead = chrome::spelled(&format!("{icon} {reason}"), set);
    let mut buttons: Vec<Part> = if source { vec![Part::Source, Part::Open] } else { vec![Part::Open] };
    // Two cells before each button.
    let taken = |buttons: &[Part]| -> usize {
        buttons.iter().map(|part| 2 + usize::from(chrome::button_width(part.label()))).sum()
    };
    while !buttons.is_empty() && room.saturating_sub(taken(&buttons)) < REASON_ROOM.min(width(&lead)) {
        buttons.remove(0);
    }
    let shown = chrome::fit_end_text(&lead, room.saturating_sub(taken(&buttons)), set);
    let mut x = width(&shown);
    let mut parts = vec![(Part::Reason, shown, 0)];
    for part in buttons {
        x += 2;
        parts.push((part, chrome::button_text(part.label()), u16::try_from(x).unwrap_or(u16::MAX)));
        x += usize::from(chrome::button_width(part.label()));
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reason_says_why_in_one_line() {
        let texts = [
            Reason::TooLarge { bytes: 20_000_000, limit: 16 * 1024 * 1024 }.text(),
            Reason::Binary.text(),
            Reason::Missing { tool: "pdftoppm".into(), workspace: "beta".into() }.text(),
            Reason::NoImages.text(),
            Reason::Unreadable("permission denied".into()).text(),
            Reason::TooLargeToFormat { bytes: 20_000_000, limit: 16 * 1024 * 1024 }.text(),
        ];
        assert_eq!(texts[0], "Too large to show: 20,000,000 bytes, past the 16 MiB limit");
        assert_eq!(texts[1], "A binary file of a type Preview does not show");
        assert!(texts[2].contains("pdftoppm") && texts[2].contains("beta's host"), "{}", texts[2]);
        assert!(texts[3].contains("half blocks"), "{}", texts[3]);
        assert_eq!(texts[4], "It could not be read: permission denied");
        assert_eq!(texts[5], "Too large to format: 20,000,000 bytes, past the 16 MiB limit");
        assert!(texts.iter().all(|text| !text.contains('\n')));
    }

    #[test]
    fn grouped_numbers_take_commas_by_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(48_213), "48,213");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    fn line(parts: &[(Part, String, u16)]) -> String {
        let mut line = String::new();
        for (_, text, x) in parts {
            while width(&line) < usize::from(*x) {
                line.push(' ');
            }
            line.push_str(text);
        }
        line
    }

    #[test]
    fn wide_the_reason_is_whole_and_both_buttons_follow() {
        let parts = layout("■", "A binary file of a type Preview does not show", true, 120, GlyphSet::Unicode);
        assert_eq!(
            line(&parts),
            "■ A binary file of a type Preview does not show  [ Source ]  [ Open in default app ]"
        );
        let parts = layout("■", "A binary file of a type Preview does not show", false, 120, GlyphSet::Unicode);
        assert_eq!(parts.iter().map(|(part, ..)| *part).collect::<Vec<_>>(), [Part::Reason, Part::Open]);
    }

    #[test]
    fn narrow_the_reason_is_cut_with_an_ellipsis_and_buttons_give_way() {
        let reason = "Needs pdftoppm, which beta's host does not have: install it there";
        for room in [1_u16, 5, 12, 20, 40, 60, 80, 100] {
            let parts = layout("■", reason, true, room, GlyphSet::Unicode);
            let shown = line(&parts);
            assert!(width(&shown) <= usize::from(room), "{room}: {shown:?}");
            assert!(shown.contains('…') || shown.contains(reason), "{room}: cut with …: {shown:?}");
            assert_eq!(parts[0].0, Part::Reason, "the reason always comes first");
        }
        let at = |room| layout("■", reason, true, room, GlyphSet::Unicode).into_iter().map(|(part, ..)| part).collect();
        let parts: Vec<Part> = at(45);
        assert_eq!(parts, [Part::Reason, Part::Open], "Source goes first");
        let parts: Vec<Part> = at(30);
        assert_eq!(parts, [Part::Reason], "then Open, so the reason keeps twelve cells");
        let ascii = line(&layout("f", reason, false, 30, GlyphSet::Ascii));
        assert!(ascii.starts_with("f Needs") && ascii.contains("..."), "{ascii}");
    }
}
