//! A PDF, video or audio file in Preview (spec 023, PDF and media): the
//! daemon's image, a PDF's first page or a video's frame, through the
//! picture path images take, then a details block in `text.muted`: a
//! PDF's page count and size; a video's duration, resolution, codec and
//! size; an audio file's duration, codec and size, then its tags, one to a
//! line. The file is never read here: the daemon makes all of it
//! (`file.preview`) at the pixel size the view's cells take in the
//! terminal's font, and a view of another size asks again.

use scryne_protocol::methods::{PREVIEW_PIXELS, PreviewDetails};

use super::archive::size_text;
use super::document::Format;
use super::fallback::grouped;

/// Rows the details block keeps under a picture: a blank row, then the
/// details line.
pub const DETAILS_ROWS: u16 = 2;

/// Whether the format shows a picture: a PDF's page, a video's frame.
pub fn pictured(format: Format) -> bool {
    matches!(format, Format::Pdf | Format::Video)
}

/// The cells a picture takes in a view `height` rows high: all but the
/// details block's and, when `noted`, the row above the picture that says
/// why it is drawn as it is.
pub fn picture_rows(height: u16, noted: bool) -> u16 {
    height.saturating_sub(DETAILS_ROWS + u16::from(noted)).max(1)
}

/// The pixels `cols` by `rows` cells take in a font `font` pixels wide and
/// high, each side 1 to [`PREVIEW_PIXELS`].
pub fn pixels(cols: u16, rows: u16, font: (u16, u16)) -> (u32, u32) {
    let side = |cells: u16, font: u16| (u32::from(cells.max(1)) * u32::from(font.max(1))).clamp(1, PREVIEW_PIXELS);
    (side(cols, font.0), side(rows, font.1))
}

/// A duration as `m:ss`, or `h:mm:ss` from an hour, to the nearest second.
pub fn duration_text(ms: u64) -> String {
    let seconds = ms.saturating_add(500) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// The details block's lines: the summary, then for audio its tags.
pub fn details(format: Format, details: &PreviewDetails, length: u64) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(pages) = details.pages {
        let pages = u64::from(pages);
        parts.push(format!("{} {}", grouped(pages), if pages == 1 { "page" } else { "pages" }));
    }
    if let Some(duration) = &details.duration_ms {
        parts.push(duration_text(duration.0));
    }
    if format == Format::Video
        && let (Some(width), Some(height)) = (details.width, details.height)
    {
        parts.push(format!("{width}×{height}"));
    }
    if let Some(codec) = &details.codec {
        parts.push(codec.clone());
    }
    parts.push(size_text(length));
    let mut lines = vec![parts.join(" · ")];
    if format == Format::Audio
        && let Some(tags) = &details.tags
    {
        lines.extend(tags.iter().map(|(name, value)| format!("{name}: {value}")));
    }
    lines
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use scryne_protocol::types::U64;

    use super::*;

    #[test]
    fn details_name_pages_or_duration_size_codec_and_a_videos_resolution() {
        let pdf = PreviewDetails { pages: Some(12), ..PreviewDetails::default() };
        assert_eq!(details(Format::Pdf, &pdf, 48_213), ["12 pages · 47 KiB"]);
        let one = PreviewDetails { pages: Some(1), ..PreviewDetails::default() };
        assert_eq!(details(Format::Pdf, &one, 650), ["1 page · 650 B"]);
        let video = PreviewDetails {
            duration_ms: Some(U64(62_400)),
            width: Some(1920),
            height: Some(1080),
            codec: Some("h264".into()),
            tags: Some(BTreeMap::from([("title".into(), "Clip".into())])),
            ..PreviewDetails::default()
        };
        assert_eq!(details(Format::Video, &video, 5 * 1024 * 1024), ["1:02 · 1920×1080 · h264 · 5 MiB"]);
        let audio = PreviewDetails {
            duration_ms: Some(U64(1500)),
            codec: Some("flac".into()),
            tags: Some(BTreeMap::from([("artist".into(), "Scryne".into()), ("title".into(), "A tone".into())])),
            ..PreviewDetails::default()
        };
        assert_eq!(details(Format::Audio, &audio, 26_418), ["0:02 · flac · 25 KiB", "artist: Scryne", "title: A tone"]);
        assert_eq!(duration_text(3_725_000), "1:02:05");
        assert_eq!(duration_text(0), "0:00");
    }

    #[test]
    fn pixels_come_from_the_cells_and_the_font_within_the_bound() {
        assert_eq!(pixels(80, 20, (10, 20)), (800, 400));
        assert_eq!(pixels(0, 0, (0, 0)), (1, 1));
        assert_eq!(pixels(1000, 1000, (10, 20)), (PREVIEW_PIXELS, PREVIEW_PIXELS));
        assert_eq!(picture_rows(30, false), 28);
        assert_eq!(picture_rows(30, true), 27);
        assert_eq!(picture_rows(2, true), 1);
        assert!(pictured(Format::Pdf) && pictured(Format::Video) && !pictured(Format::Audio));
    }
}
