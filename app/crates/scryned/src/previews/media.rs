//! Video and audio previews: `ffprobe`'s streams and format as JSON give
//! the duration, resolution, codec and tags; `ffmpeg` takes one frame of a
//! video at a tenth of its length, scaled down to fit the requested size.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

use scryne_protocol::methods::PreviewDetails;
use scryne_protocol::types::U64;
use serde_json::Value;

use super::pdf::thousandths;

/// The most tags a preview gives, and the longest name and value, in
/// bytes; a longer value is cut at a character boundary.
const TAGS: usize = 32;
const TAG_NAME_BYTES: usize = 64;
const TAG_VALUE_BYTES: usize = 256;

/// What a probed file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
}

/// `ffprobe`'s arguments for `path`'s streams and format as JSON.
pub fn probe_args(path: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> =
        ["-v", "error", "-show_format", "-show_streams", "-of", "json"].map(OsString::from).to_vec();
    args.push(input(path));
    args
}

/// A path as `ffmpeg` and `ffprobe` read it: through the `file:`
/// protocol, so no name is taken for another protocol.
fn input(path: &Path) -> OsString {
    let mut input = OsString::from("file:");
    input.push(path.as_os_str());
    input
}

/// `text` cut to at most `max` bytes at a character boundary.
fn cut(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

/// The tags of `object`'s `tags`, added to `tags` where not already there.
fn add_tags(tags: &mut BTreeMap<String, String>, object: &Value) {
    let Some(given) = object.get("tags").and_then(Value::as_object) else { return };
    for (name, value) in given {
        if tags.len() == TAGS {
            return;
        }
        let Some(value) = value.as_str() else { continue };
        if name.len() <= TAG_NAME_BYTES && !tags.contains_key(name) {
            tags.insert(name.clone(), cut(value, TAG_VALUE_BYTES));
        }
    }
}

/// A count from a JSON number.
fn count(value: Option<&Value>) -> Option<u32> {
    value.and_then(Value::as_u64).and_then(|number| u32::try_from(number).ok()).filter(|number| *number > 0)
}

/// What `ffprobe`'s JSON says: a video when a stream is video that is not
/// cover art, else audio when a stream is audio; `None` for neither. A
/// video gives its duration, resolution, codec and tags; audio its
/// duration, codec and tags.
pub fn details(probe: &Value) -> Option<(Kind, PreviewDetails)> {
    let streams = probe.get("streams").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let typed = |kind: &str| {
        streams.iter().find(|stream| {
            stream.get("codec_type").and_then(Value::as_str) == Some(kind)
                && stream.pointer("/disposition/attached_pic").and_then(Value::as_u64) != Some(1)
        })
    };
    let (kind, stream) = match (typed("video"), typed("audio")) {
        (Some(video), _) => (Kind::Video, video),
        (None, Some(audio)) => (Kind::Audio, audio),
        (None, None) => return None,
    };
    let format = probe.get("format").unwrap_or(&Value::Null);
    let duration = |object: &Value| object.get("duration").and_then(Value::as_str).and_then(thousandths);
    let mut tags = BTreeMap::new();
    add_tags(&mut tags, format);
    add_tags(&mut tags, stream);
    let mut details = PreviewDetails {
        duration_ms: duration(format).or_else(|| duration(stream)).map(U64),
        codec: stream.get("codec_name").and_then(Value::as_str).map(|codec| cut(codec, TAG_NAME_BYTES)),
        tags: (!tags.is_empty()).then_some(tags),
        ..PreviewDetails::default()
    };
    if kind == Kind::Video {
        details.width = count(stream.get("width"));
        details.height = count(stream.get("height"));
    }
    Some((kind, details))
}

/// Milliseconds as `ffmpeg` takes a time: seconds with three decimals.
fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// `ffmpeg`'s arguments for one frame of `path` at `at_ms`, scaled down,
/// in proportion, to fit `width` by `height` pixels and never up, as a PNG
/// on standard output.
pub fn frame_args(path: &Path, at_ms: u64, width: u32, height: u32) -> Vec<OsString> {
    let fit = format!("scale=w=min({width}\\,iw):h=min({height}\\,ih):force_original_aspect_ratio=decrease");
    let mut args: Vec<OsString> = ["-nostdin", "-v", "error", "-ss"].map(OsString::from).to_vec();
    args.push(seconds(at_ms).into());
    args.push("-i".into());
    args.push(input(path));
    args.extend(["-frames:v", "1", "-vf"].map(OsString::from));
    args.push(fit.into());
    args.extend(["-f", "image2pipe", "-c:v", "png", "pipe:1"].map(OsString::from));
    args
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_video_gives_duration_resolution_codec_and_tags() {
        let probe = json!({
            "streams": [
                {"codec_type": "audio", "codec_name": "aac", "duration": "2.000000"},
                {"codec_type": "video", "codec_name": "mpeg4", "width": 64, "height": 48,
                    "disposition": {"attached_pic": 0}, "tags": {"language": "und", "title": "inner"}},
            ],
            "format": {"duration": "2.040000", "tags": {"title": "A clip"}},
        });
        let (kind, details) = details(&probe).unwrap();
        assert_eq!(kind, Kind::Video);
        assert_eq!(details.duration_ms, Some(U64(2040)));
        assert_eq!((details.width, details.height, details.codec.as_deref()), (Some(64), Some(48), Some("mpeg4")));
        let tags = details.tags.unwrap();
        assert_eq!(tags["title"], "A clip", "the format's tags first");
        assert_eq!(tags["language"], "und");
        assert_eq!(details.pages, None);
    }

    #[test]
    fn audio_with_cover_art_is_audio_and_tags_are_bounded() {
        let long = "é".repeat(200);
        let many: serde_json::Map<String, Value> = (0..40).map(|n| (format!("t{n:02}"), json!("x"))).collect();
        let probe = json!({
            "streams": [
                {"codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}},
                {"codec_type": "audio", "codec_name": "flac", "duration": "1.500000", "tags": many},
            ],
            "format": {"duration": "N/A", "tags": {"artist": long, "x".repeat(65): "dropped"}},
        });
        let (kind, details) = details(&probe).unwrap();
        assert_eq!(kind, Kind::Audio);
        assert_eq!((details.duration_ms, details.codec.as_deref()), (Some(U64(1500)), Some("flac")));
        assert_eq!((details.width, details.height), (None, None));
        let tags = details.tags.unwrap();
        assert_eq!(tags.len(), TAGS);
        assert_eq!(tags["artist"].len(), TAG_VALUE_BYTES, "cut at a character boundary");
        assert!(!tags.contains_key(&"x".repeat(65)));
        assert_eq!(super::details(&json!({"streams": [{"codec_type": "data"}], "format": {}})), None);
        assert_eq!(super::details(&json!({})), None);
    }

    #[test]
    fn a_frame_is_taken_at_its_time_and_fitted() {
        let args = frame_args(Path::new("/w/clip.mp4"), 1234, 640, 480);
        let args: Vec<String> = args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
        assert_eq!(args[3..7], ["-ss", "1.234", "-i", "file:/w/clip.mp4"]);
        assert!(args.contains(&"scale=w=min(640\\,iw):h=min(480\\,ih):force_original_aspect_ratio=decrease".into()));
        assert_eq!(args.last().map(String::as_str), Some("pipe:1"));
        assert_eq!(seconds(0), "0.000");
        assert_eq!(seconds(61_005), "61.005");
    }
}
