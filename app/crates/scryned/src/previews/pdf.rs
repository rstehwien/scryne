//! PDF previews: the first page drawn by `pdftoppm` as a PNG that fits the
//! requested size, and the page count from `pdfinfo` (the same package)
//! when it is installed, else from the document's page tree.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;

/// Whether a file is a PDF: its name ends in `.pdf`, ignoring case, or its
/// first bytes are a PDF header.
pub fn is_pdf(name: &str, head: &[u8]) -> bool {
    name.to_ascii_lowercase().ends_with(".pdf") || head.starts_with(b"%PDF-")
}

/// A decimal number of `pdfinfo` or `ffprobe`, such as `841.89` or
/// `2.000000`, in thousandths, read without floating point: digits, then
/// optionally a point and more digits; the fourth decimal and later are
/// dropped.
pub fn thousandths(text: &str) -> Option<u64> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(fraction) {
        return None;
    }
    let mut thousandths = whole.parse::<u64>().ok()?.checked_mul(1000)?;
    for (place, byte) in [100, 10, 1].into_iter().zip(fraction.bytes()) {
        thousandths += place * u64::from(byte - b'0');
    }
    Some(thousandths)
}

/// What `pdfinfo` printed: the page count and the first page's size in
/// thousandths of a point, where it gave them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub pages: Option<u32>,
    pub size: Option<(u64, u64)>,
}

/// Reads `pdfinfo`'s `Pages:` and `Page size:` lines.
pub fn info(text: &str) -> Info {
    let mut info = Info::default();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else { continue };
        match name.trim() {
            "Pages" => info.pages = value.trim().parse().ok(),
            "Page size" => {
                let words: Vec<&str> = value.split_whitespace().collect();
                if let [width, "x", height, ..] = words.as_slice() {
                    info.size = thousandths(width).zip(thousandths(height)).filter(|(w, h)| *w > 0 && *h > 0);
                }
            }
            _ => {}
        }
    }
    info
}

/// `pdftoppm`'s arguments for the first page of `path` as a PNG on
/// standard output that fits `width` by `height` pixels: the page's
/// longer side against the box where its size is known, else a square
/// of the box's shorter side.
pub fn render_args(path: &Path, width: u32, height: u32, size: Option<(u64, u64)>) -> Vec<OsString> {
    let mut args: Vec<OsString> = ["-f", "1", "-l", "1", "-png", "-singlefile"].map(OsString::from).to_vec();
    let scale = |args: &mut Vec<OsString>, x: String, y: String| {
        args.extend(["-scale-to-x".into(), x.into(), "-scale-to-y".into(), y.into()]);
    };
    match size {
        // Wider than the box, in proportion: the width decides.
        Some((page_width, page_height))
            if u128::from(page_width) * u128::from(height) >= u128::from(page_height) * u128::from(width) =>
        {
            scale(&mut args, width.to_string(), "-1".into());
        }
        Some(_) => scale(&mut args, "-1".into(), height.to_string()),
        None => args.extend(["-scale-to".into(), width.min(height).to_string().into()]),
    }
    args.push(path.as_os_str().to_os_string());
    args
}

/// Bytes read at a time, and kept from the previous read so a dictionary
/// across the boundary is still whole.
const CHUNK: usize = 64 * 1024;
const OVERLAP: usize = 4096;

/// Whether `byte` ends a PDF name.
fn delimiter(byte: u8) -> bool {
    byte.is_ascii_whitespace() || b"()<>[]{}/%".contains(&byte)
}

/// The `/Count` of the dictionary around `at`, a `/Type /Pages` entry:
/// the nearest unclosed `<<` before it to its matching `>>`.
fn count_around(bytes: &[u8], at: usize) -> Option<u32> {
    let mut depth = 0_u32;
    let mut start = None;
    let mut index = at;
    while index >= 2 {
        index -= 1;
        match &bytes[index - 1..=index] {
            b">>" => {
                depth += 1;
                index -= 1;
            }
            b"<<" if depth == 0 => {
                start = Some(index + 1);
                break;
            }
            b"<<" => {
                depth -= 1;
                index -= 1;
            }
            _ => {}
        }
    }
    let start = start?;
    let mut depth = 0_u32;
    let mut end = None;
    let mut index = start;
    while index + 1 < bytes.len() {
        match &bytes[index..index + 2] {
            b"<<" => {
                depth += 1;
                index += 2;
            }
            b">>" if depth == 0 => {
                end = Some(index);
                break;
            }
            b">>" => {
                depth -= 1;
                index += 2;
            }
            _ => index += 1,
        }
    }
    let body = &bytes[start..end?];
    let found = body.windows(6).position(|window| window == b"/Count")?;
    let rest = &body[found + 6..];
    let digits: Vec<u8> =
        rest.iter().copied().skip_while(u8::is_ascii_whitespace).take_while(u8::is_ascii_digit).collect();
    std::str::from_utf8(&digits).ok()?.parse().ok()
}

/// The largest `/Count` of the `/Type /Pages` dictionaries in `bytes`.
fn counts_in(bytes: &[u8]) -> Option<u32> {
    let mut most = None;
    let mut from = 0;
    while let Some(found) = bytes[from..].windows(5).position(|window| window == b"/Type") {
        let at = from + found;
        from = at + 5;
        let value = bytes[from..].iter().position(|byte| !byte.is_ascii_whitespace()).map(|skip| from + skip);
        let Some(value) = value else { break };
        let pages = bytes[value..].starts_with(b"/Pages") && bytes.get(value + 6).is_none_or(|&byte| delimiter(byte));
        if pages && let Some(count) = count_around(bytes, at) {
            most = Some(most.map_or(count, |most: u32| most.max(count)));
        }
    }
    most
}

/// The page count of the PDF `reader` reads, from its page tree: the
/// largest `/Count` of a `/Type /Pages` dictionary, which is the tree's
/// root. `None` when the tree is in a compressed object stream, or the
/// file has none.
pub fn count_pages(mut reader: impl Read) -> io::Result<Option<u32>> {
    let mut most: Option<u32> = None;
    let mut window = Vec::with_capacity(CHUNK + OVERLAP);
    let mut buffer = vec![0; CHUNK];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(most);
        }
        window.extend_from_slice(&buffer[..read]);
        if let Some(count) = counts_in(&window) {
            most = Some(most.map_or(count, |most| most.max(count)));
        }
        let keep = window.len().saturating_sub(OVERLAP);
        window.drain(..keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals_become_thousandths_without_floating_point() {
        assert_eq!(thousandths("2.000000"), Some(2000));
        assert_eq!(thousandths("841.89"), Some(841_890));
        assert_eq!(thousandths("0.0429"), Some(42));
        assert_eq!(thousandths("612"), Some(612_000));
        for bad in ["", "N/A", "-1.5", ".5", "1.2.3", "1e3"] {
            assert_eq!(thousandths(bad), None, "{bad}");
        }
    }

    #[test]
    fn pdfinfo_gives_the_pages_and_the_first_page_s_size() {
        let text = "Title:           x\nPages:           12\nPage size:       595.276 x 841.89 pts (A4)\n";
        assert_eq!(info(text), Info { pages: Some(12), size: Some((595_276, 841_890)) });
        assert_eq!(info("Producer: y\n"), Info::default());
    }

    #[test]
    fn the_page_fits_the_box_by_its_longer_side_in_proportion() {
        let path = Path::new("a.pdf");
        let text = |args: Vec<OsString>| args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let wide = text(render_args(path, 640, 480, Some((200_000, 100_000))));
        assert_eq!(wide[6..], ["-scale-to-x", "640", "-scale-to-y", "-1", "a.pdf"]);
        let tall = text(render_args(path, 640, 480, Some((612_000, 792_000))));
        assert_eq!(tall[6..], ["-scale-to-x", "-1", "-scale-to-y", "480", "a.pdf"]);
        let unknown = text(render_args(path, 640, 480, None));
        assert_eq!(unknown[..6], ["-f", "1", "-l", "1", "-png", "-singlefile"]);
        assert_eq!(unknown[6..], ["-scale-to", "480", "a.pdf"]);
    }

    #[test]
    fn the_page_tree_s_root_gives_the_count() {
        let tree = b"1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
            2 0 obj << /Type /Pages /Kids [3 0 R 4 0 R] /Count 7 /Resources << /Font << >> >> >> endobj
            3 0 obj <</Type/Pages/Parent 2 0 R/Count 3>> endobj
            5 0 obj << /Type /Page /Parent 3 0 R >> endobj
            9 0 obj << /Type /Outlines /Count 40 >> endobj";
        assert_eq!(count_pages(&tree[..]).unwrap(), Some(7), "outlines and single pages are not counted");
        assert_eq!(count_pages(&b"%PDF-1.7 compressed"[..]).unwrap(), None);
        let mut far = vec![b' '; CHUNK - 20];
        far.extend_from_slice(b"<< /Type /Pages /Count 31 >>");
        assert_eq!(count_pages(&far[..]).unwrap(), Some(31), "a dictionary across two reads");
    }
}
