//! Which surface shows a local file (spec 009 R2.2–R2.3): the one place
//! that decides between the editor, the image panel and the asset panel, so
//! binary data never reaches the UTF-8 editor or a text diff.
//!
//! HTML opens its saved page in the Browser Preview, and its source and
//! text diff in the editor. Video and audio play in the Browser Preview;
//! asked for as a diff, they get the asset panel.

use std::{io::Read as _, path::Path};

use gpui_kit::ImageFormat;

use super::image::image_format;

/// Bytes read from the start of a file to tell text from binary data.
const SNIFF_BYTES: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Video,
    Audio,
}

/// What a local file holds, as far as choosing its surface goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    /// UTF-8 text, Markdown included (or not readable yet: the editor
    /// reports why).
    Text,
    Image(ImageFormat),
    Html,
    Media(Media),
    /// Binary data Scryne has no viewer for, such as a `.blend` file.
    Binary,
}

/// How the file was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    /// The ordinary open: a click in Projects, the picker, a Markdown link.
    Open,
    /// The editable source (HTML's Source action).
    Source,
    /// The text diff (changed-only navigation, Next/Previous file).
    Diff,
}

/// Why the asset panel shows a file instead of a viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetReason {
    Binary,
    Media(Media),
    /// Not on disk.
    Missing,
    /// On disk, but reading or decoding it failed.
    Unreadable(String),
}

/// The surface a file opens in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Surface {
    /// The file panel; in Diff when `diff`.
    Editor {
        diff: bool,
    },
    /// The Diff-only file panel of a deleted text file.
    DeletedDiff,
    /// The saved page in the Browser Preview (spec 009 R3.6).
    Web,
    /// Video or audio in the Browser Preview's player (spec 009 R4.1).
    Player(Media),
    Image,
    Asset(AssetReason),
}

/// The media kind a file's extension names, in any case.
pub fn media_kind(path: &Path) -> Option<Media> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "flv" | "ogv" => Some(Media::Video),
        "wav" | "mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "flac" => Some(Media::Audio),
        _ => None,
    }
}

/// Whether the extension names an HTML page.
pub fn is_html(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
}

/// What `path` holds: by extension for images, HTML and media, else by its
/// first bytes. A file that cannot be read counts as text, so the editor
/// reports the error.
pub fn classify(path: &Path) -> Content {
    let head = read_head(path);
    classify_with(path, head.as_deref())
}

/// [`classify`] given the file's first bytes, `None` when unreadable.
pub fn classify_with(path: &Path, head: Option<&[u8]>) -> Content {
    if let Some(format) = image_format(path) {
        return Content::Image(format);
    }
    if is_html(path) {
        return Content::Html;
    }
    if let Some(media) = media_kind(path) {
        return Content::Media(media);
    }
    match head {
        Some(head) if looks_binary(head) => Content::Binary,
        _ => Content::Text,
    }
}

/// Whether the start of a file is binary data rather than text the editor
/// can load: a NUL byte, or bytes that are not UTF-8 (a UTF-8 BOM and a
/// character cut off at the end of the sample are fine).
pub fn looks_binary(head: &[u8]) -> bool {
    let body = head.strip_prefix(b"\xEF\xBB\xBF".as_slice()).unwrap_or(head);
    if body.contains(&0) {
        return true;
    }
    match std::str::from_utf8(body) {
        Ok(_) => false,
        // `error_len() == None`: an incomplete character at the very end.
        Err(err) => err.error_len().is_some(),
    }
}

/// The surface for `content` asked for with `intent`; `exists` says
/// whether the file is on disk.
pub fn surface(content: Content, intent: Intent, exists: bool) -> Surface {
    if !exists {
        return match (content, intent) {
            (Content::Text | Content::Html, Intent::Diff) => Surface::DeletedDiff,
            _ => Surface::Asset(AssetReason::Missing),
        };
    }
    match content {
        Content::Html if intent == Intent::Open => Surface::Web,
        Content::Text | Content::Html => Surface::Editor { diff: intent == Intent::Diff },
        Content::Image(_) => Surface::Image,
        Content::Media(media) if intent == Intent::Open => Surface::Player(media),
        Content::Media(media) => Surface::Asset(AssetReason::Media(media)),
        Content::Binary => Surface::Asset(AssetReason::Binary),
    }
}

/// The surface for the file at `path` asked for with `intent`.
pub fn route(path: &Path, intent: Intent) -> Surface {
    surface(classify(path), intent, path.exists())
}

fn read_head(path: &Path) -> Option<Vec<u8>> {
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    std::fs::File::open(path).ok()?.take(SNIFF_BYTES as u64).read_to_end(&mut head).ok()?;
    Some(head)
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use super::{AssetReason, Content, Intent, Media, Surface, classify, classify_with, looks_binary, route, surface};
    use gpui_kit::ImageFormat;
    use std::path::{Path, PathBuf};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scryne-route-test-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extensions_name_html_media_and_images_in_any_case() {
        let cases = [
            ("index.html", Content::Html),
            ("INDEX.HTM", Content::Html),
            ("clip.mp4", Content::Media(Media::Video)),
            ("clip.M4V", Content::Media(Media::Video)),
            ("clip.mov", Content::Media(Media::Video)),
            ("clip.webm", Content::Media(Media::Video)),
            ("clip.mkv", Content::Media(Media::Video)),
            ("clip.flv", Content::Media(Media::Video)),
            ("clip.ogv", Content::Media(Media::Video)),
            ("tone.wav", Content::Media(Media::Audio)),
            ("tone.MP3", Content::Media(Media::Audio)),
            ("tone.m4a", Content::Media(Media::Audio)),
            ("tone.aac", Content::Media(Media::Audio)),
            ("tone.ogg", Content::Media(Media::Audio)),
            ("tone.oga", Content::Media(Media::Audio)),
            ("tone.opus", Content::Media(Media::Audio)),
            ("tone.flac", Content::Media(Media::Audio)),
            ("red.png", Content::Image(ImageFormat::Png)),
            ("logo.svg", Content::Image(ImageFormat::Svg)),
        ];
        for (name, content) in cases {
            // Even binary bytes do not override a named type.
            assert_eq!(classify_with(Path::new(name), Some(b"\0\x01")), content, "{name}");
        }
    }

    #[test]
    fn other_files_are_text_unless_their_bytes_are_binary() {
        assert_eq!(classify_with(Path::new("README.md"), Some(b"# Title\n")), Content::Text);
        assert_eq!(classify_with(Path::new("Makefile"), Some(b"all:\n\ttrue\n")), Content::Text);
        assert_eq!(classify_with(Path::new("scene.blend"), Some(b"BLENDER-v300\0\0\x8c")), Content::Binary);
        assert_eq!(classify_with(Path::new("notes.txt"), Some(b"caf\xe9 latin-1")), Content::Binary);
        assert_eq!(classify_with(Path::new("empty"), Some(b"")), Content::Text);
        // Unreadable: the editor reports why.
        assert_eq!(classify_with(Path::new("secret.bin"), None), Content::Text);
    }

    #[test]
    fn binary_detection_allows_a_bom_and_a_cut_off_character() {
        assert!(!looks_binary(b"\xEF\xBB\xBFtext"));
        assert!(!looks_binary("snowman \u{2603}".as_bytes()));
        // The sample ends inside a three-byte character.
        assert!(!looks_binary(&"snowman \u{2603}".as_bytes()[..10]));
        assert!(looks_binary(b"a\0b"));
        assert!(looks_binary(b"\xff\xfeU\0T\0F\0"));
        assert!(looks_binary(b"bad \xc3\x28 middle"));
    }

    #[test]
    fn surfaces_keep_text_and_images_and_keep_binaries_out_of_the_editor() {
        let editor = Surface::Editor { diff: false };
        let diff = Surface::Editor { diff: true };
        assert_eq!(surface(Content::Text, Intent::Open, true), editor);
        assert_eq!(surface(Content::Text, Intent::Source, true), editor);
        assert_eq!(surface(Content::Text, Intent::Diff, true), diff);
        assert_eq!(surface(Content::Image(ImageFormat::Png), Intent::Open, true), Surface::Image);
        assert_eq!(surface(Content::Image(ImageFormat::Png), Intent::Diff, true), Surface::Image);
        // HTML opens its saved page in the browser, keeping its editable
        // source and text diff.
        assert_eq!(surface(Content::Html, Intent::Open, true), Surface::Web);
        assert_eq!(surface(Content::Html, Intent::Source, true), editor);
        assert_eq!(surface(Content::Html, Intent::Diff, true), diff);
        for intent in [Intent::Open, Intent::Source, Intent::Diff] {
            assert_eq!(surface(Content::Binary, intent, true), Surface::Asset(AssetReason::Binary), "{intent:?}");
        }
        // Media play in the browser; their changes never become a text diff.
        assert_eq!(surface(Content::Media(Media::Video), Intent::Open, true), Surface::Player(Media::Video));
        assert_eq!(surface(Content::Media(Media::Audio), Intent::Open, true), Surface::Player(Media::Audio));
        for intent in [Intent::Source, Intent::Diff] {
            assert_eq!(
                surface(Content::Media(Media::Video), intent, true),
                Surface::Asset(AssetReason::Media(Media::Video)),
                "{intent:?}"
            );
        }
    }

    #[test]
    fn missing_files_get_a_deleted_diff_only_when_they_were_text() {
        assert_eq!(surface(Content::Text, Intent::Diff, false), Surface::DeletedDiff);
        assert_eq!(surface(Content::Html, Intent::Diff, false), Surface::DeletedDiff);
        assert_eq!(surface(Content::Text, Intent::Open, false), Surface::Asset(AssetReason::Missing));
        assert_eq!(
            surface(Content::Image(ImageFormat::Png), Intent::Diff, false),
            Surface::Asset(AssetReason::Missing)
        );
        assert_eq!(surface(Content::Media(Media::Audio), Intent::Diff, false), Surface::Asset(AssetReason::Missing));
    }

    #[test]
    fn routes_read_the_file_on_disk() {
        let dir = temp_dir("disk");
        let text = dir.join("notes.txt");
        let blend = dir.join("scene.blend");
        std::fs::write(&text, "plain\n").unwrap();
        std::fs::write(&blend, b"BLENDER\0\0\0").unwrap();
        assert_eq!(classify(&text), Content::Text);
        assert_eq!(route(&text, Intent::Open), Surface::Editor { diff: false });
        assert_eq!(route(&blend, Intent::Open), Surface::Asset(AssetReason::Binary));
        assert_eq!(route(&blend, Intent::Diff), Surface::Asset(AssetReason::Binary));
        assert_eq!(route(&dir.join("gone.md"), Intent::Open), Surface::Asset(AssetReason::Missing));
        assert_eq!(route(&dir.join("gone.md"), Intent::Diff), Surface::DeletedDiff);
        _ = std::fs::remove_dir_all(&dir);
    }
}
