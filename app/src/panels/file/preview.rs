//! Markdown preview helpers: image resolution relative to the document, and
//! link handling that keeps local files inside Scryne.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use gpui_kit::{App, ClickEvent, Image, ImageFormat, ImageSource, SharedString, SharedUri, Window};

use crate::actions::OpenFile;

/// Resolve a Markdown image URL the way a reader expects: relative paths and
/// `file://` against the document's directory, `http(s)` through GPUI's
/// loader, and `data:` URLs decoded once and cached (installing a resolver
/// replaces gpui-kit's own data-URL decoding).
pub fn image_resolver(base_dir: PathBuf) -> impl Fn(&SharedUri) -> ImageSource + Send + Sync + 'static {
    let embedded: Arc<Mutex<HashMap<SharedUri, Option<Arc<Image>>>>> = Arc::default();
    move |uri: &SharedUri| {
        let raw: &str = uri.as_ref();
        if raw.starts_with("http://") || raw.starts_with("https://") {
            return ImageSource::from(uri.clone());
        }
        if raw.starts_with("data:") {
            let mut cache = match embedded.lock() {
                Ok(cache) => cache,
                Err(poisoned) => poisoned.into_inner(),
            };
            let image = cache.entry(uri.clone()).or_insert_with(|| decode_data_url(raw)).clone();
            return match image {
                Some(image) => ImageSource::Image(image),
                // Undecodable: hand back the URI so the view shows its fallback.
                None => ImageSource::from(uri.clone()),
            };
        }
        ImageSource::from(local_path(&base_dir, raw))
    }
}

fn decode_data_url(raw: &str) -> Option<Arc<Image>> {
    let url = data_url::DataUrl::process(raw).ok()?;
    let mime = url.mime_type();
    let format = ImageFormat::from_mime_type(&format!("{}/{}", mime.type_, mime.subtype))?;
    let (bytes, _) = url.decode_to_vec().ok()?;
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

/// A link or image target as a local path, relative to `base_dir`. Strips a
/// `file://` scheme, a `#fragment` / `?query`, and decodes `%20`-style escapes.
pub fn local_path(base_dir: &Path, raw: &str) -> PathBuf {
    let raw = raw.strip_prefix("file://").unwrap_or(raw);
    let raw = raw.split(['#', '?']).next().unwrap_or(raw);
    let decoded = percent_decode(raw);
    let path = Path::new(&decoded);
    if path.is_absolute() { path.to_path_buf() } else { base_dir.join(path) }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut ix = 0;
    while ix < bytes.len() {
        if bytes[ix] == b'%'
            && ix + 2 < bytes.len()
            && let Some(byte) =
                std::str::from_utf8(&bytes[ix + 1..ix + 3]).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            ix += 3;
        } else {
            out.push(bytes[ix]);
            ix += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Open web links in the browser; open local files (for example a sibling
/// `notes.md`) as Scryne panels through the workspace's [`OpenFile`] action.
pub fn link_handler(
    base_dir: PathBuf,
) -> impl Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + Send + Sync + 'static {
    move |url: &SharedString, _: &ClickEvent, window: &mut Window, cx: &mut App| {
        let raw = url.as_ref();
        let has_scheme = raw.split_once(':').is_some_and(|(scheme, _)| {
            scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        });
        if raw.starts_with('#') {
            return; // In-document anchors: not supported by the trial preview.
        }
        if has_scheme && !raw.starts_with("file://") {
            cx.open_url(raw);
            return;
        }
        let path = local_path(&base_dir, raw);
        if path.is_file() {
            window.dispatch_action(Box::new(OpenFile { path, diff: false, preview: false }), cx);
        } else {
            eprintln!("preview: link target not found: {}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the gpui_kit glob brings GPUI's own `test` attribute.
    use super::local_path;
    use std::path::Path;

    #[test]
    fn local_paths_resolve_against_the_document() {
        let base = Path::new("/w/repo/docs");
        assert_eq!(local_path(base, "img/a%20b.png"), Path::new("/w/repo/docs/img/a b.png"));
        assert_eq!(local_path(base, "../README.md#intro"), Path::new("/w/repo/docs/../README.md"));
        assert_eq!(local_path(base, "file:///tmp/x.png"), Path::new("/tmp/x.png"));
    }
}
