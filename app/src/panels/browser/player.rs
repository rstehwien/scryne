//! Local video and audio in the Browser Preview (spec 009 R4.1–R4.2,
//! R4.5): a generated page holding one `<video>` or `<audio>` with the
//! engine's own controls, served by [`super::local`] at the media file's
//! URL with the [`QUERY`] query. The media itself streams from
//! [`super::stream`], in byte ranges.
//!
//! The page never plays by itself: no `autoplay`, `preload="metadata"`.
//! It reports a media error in its title ([`ERROR_TITLE`]), the only
//! channel a page has to Scryne (pages get no IPC); Scryne pauses it by
//! evaluating [`PAUSE_SCRIPT`].

use crate::panels::route::Media;

/// The query that asks the loader for a media file's player page.
pub const QUERY: &str = "player";

/// The start of the title a player page reports a media error with:
/// `ERROR_TITLE CODE MESSAGE`.
pub const ERROR_TITLE: &str = "scryne-media-error ";

/// Pauses every video and audio element of the page shown.
pub const PAUSE_SCRIPT: &str = "document.querySelectorAll('video,audio').forEach(function (m) { m.pause(); });";

/// The player page for the media file `name`, streamed from the URL `src`.
pub fn page(src: &str, name: &str, media: Media) -> String {
    let (src, name) = (escape(src), escape(name));
    let element = match media {
        Media::Video => format!("<video id=\"media\" src=\"{src}\" controls preload=\"metadata\" playsinline></video>"),
        Media::Audio => format!(
            "<main><p>{name}</p><audio id=\"media\" src=\"{src}\" controls preload=\"metadata\"></audio></main>"
        ),
    };
    format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8"><title>{name}</title>
<style>
:root {{ color-scheme: dark; }}
html, body {{ margin: 0; height: 100%; background: #111; color: #ccc; font: 13px system-ui, sans-serif; }}
video {{ display: block; width: 100%; height: 100%; object-fit: contain; background: #000; }}
main {{ display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; height: 100%; padding: 0 16px; box-sizing: border-box; }}
main p {{ margin: 0; max-width: 100%; overflow-wrap: anywhere; text-align: center; }}
audio {{ width: min(100%, 640px); }}
</style></head>
<body>{element}
<script>
var media = document.getElementById('media');
function report() {{
  var error = media.error;
  document.title = '{ERROR_TITLE}' + (error ? error.code : 0) + ' ' + ((error && error.message) || '');
}}
media.addEventListener('error', report);
if (media.error) report();
</script>
</body></html>
"#
    )
}

/// `text` for an HTML attribute or element.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The title of the page served instead of a player page, saying why.
pub fn not_served_title(message: &str) -> String {
    format!("{ERROR_TITLE}{NOT_SERVED} {message}")
}

/// The code [`not_served_title`] reports with.
const NOT_SERVED: &str = "page";

/// What a player page's title says went wrong, for the owner, if it
/// reports a media error.
pub fn error_message(title: &str) -> Option<String> {
    let report = title.strip_prefix(ERROR_TITLE)?;
    let (code, detail) = report.split_once(' ').unwrap_or((report, ""));
    if code == NOT_SERVED {
        return Some(detail.to_string());
    }
    // The codes of the HTML `MediaError`.
    let what = match code {
        "1" => "playback was aborted",
        "2" => "the file could not be read: it may have been moved, deleted or replaced",
        "3" => "the file could not be decoded: it may be damaged, or a codec is missing",
        "4" => "this format or codec is not supported by the web engine here",
        _ => "the media could not be played",
    };
    let detail = detail.trim();
    Some(match detail.is_empty() {
        true => what.to_string(),
        false => format!("{what} ({detail})"),
    })
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use super::{ERROR_TITLE, PAUSE_SCRIPT, error_message, not_served_title, page};
    use crate::panels::route::Media;

    #[test]
    fn video_pages_show_one_paused_video_with_controls_keeping_its_shape() {
        let html = page("clip%20one.mp4", "clip one.mp4", Media::Video);
        assert_eq!(html.matches("<video").count(), 1, "{html}");
        assert!(!html.contains("<audio"));
        assert!(html.contains("src=\"clip%20one.mp4\""), "relative, encoded link: {html}");
        assert!(html.contains(" controls"));
        assert!(html.contains("preload=\"metadata\""));
        assert!(!html.contains("autoplay") && !html.contains(".play("), "never plays by itself");
        assert!(html.contains("object-fit: contain"), "aspect ratio kept");
        assert!(html.contains("<title>clip one.mp4</title>"));
        assert!(html.contains(ERROR_TITLE.trim_end()), "reports errors in its title");
    }

    #[test]
    fn audio_pages_show_controls_without_a_video_frame() {
        let html = page("tone.wav", "tone.wav", Media::Audio);
        assert_eq!(html.matches("<audio").count(), 1, "{html}");
        assert!(!html.contains("<video"));
        assert!(html.contains(" controls") && html.contains("preload=\"metadata\"") && !html.contains("autoplay"));
    }

    #[test]
    fn names_and_links_are_escaped_in_the_page() {
        let html = page("a%26b%3Cc%3E.mp3", "a&b<c>\".mp3", Media::Audio);
        assert!(html.contains("a&amp;b&lt;c&gt;&quot;.mp3"), "{html}");
        assert!(!html.contains("a&b<c>"));
        let amp = page("x&y.mp3", "x&y.mp3", Media::Audio);
        assert!(amp.contains("src=\"x&amp;y.mp3\""), "{amp}");
    }

    #[test]
    fn media_error_titles_name_the_problem() {
        assert_eq!(error_message("clip.mp4"), None);
        assert_eq!(error_message(""), None);
        let unsupported = error_message(&format!("{ERROR_TITLE}4 ")).unwrap();
        assert!(unsupported.contains("not supported"), "{unsupported}");
        let decode = error_message(&format!("{ERROR_TITLE}3 Pipeline error")).unwrap();
        assert!(decode.contains("decode") && decode.contains("Pipeline error"), "{decode}");
        let network = error_message(&format!("{ERROR_TITLE}2 ")).unwrap();
        assert!(network.contains("read"), "{network}");
        assert!(error_message(&format!("{ERROR_TITLE}x")).is_some(), "an unknown code is still an error");
        // A player page that was not served says why itself.
        assert_eq!(error_message(&not_served_title("Missing: /p/a b.mp4")), Some("Missing: /p/a b.mp4".into()));
    }

    #[test]
    fn the_pause_script_pauses_and_never_plays() {
        assert!(PAUSE_SCRIPT.contains("pause()") && !PAUSE_SCRIPT.contains("play("));
    }
}
