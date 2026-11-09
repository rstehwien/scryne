//! Saved local pages in the Browser Preview (spec 009 R3.3–R3.6): HTML on
//! disk and the files it links to, served under the `scryne:` scheme from
//! one access root, never through `file:`.
//!
//! A page opened from Scryne gets `scryne://TOKEN/relative/path`, where
//! TOKEN names its access root: the outermost project folder holding the
//! file, else the file's folder. Tokens are random and live as long as the
//! process, so a page only names roots Scryne opened, and pages from
//! different roots are different origins. Every request is resolved again:
//! the canonical path (symlinks followed) must stay inside the root, and
//! web pages get nothing.
//!
//! Replies come straight from the disk (saved contents, R3.6) with
//! `Cache-Control: no-store`, so a reload rereads every linked file (R3.11).

use std::{
    fs::File,
    io::{Read as _, Seek as _, SeekFrom},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use url::Url;

/// The scheme of local pages.
pub const SCHEME: &str = "scryne";

/// What a path segment escapes in a page URL: the URL syntax characters.
const SEGMENT: &AsciiSet = &CONTROLS.add(b' ').add(b'"').add(b'#').add(b'%').add(b'/').add(b'<').add(b'>').add(b'?').add(b'`').add(b'{').add(b'}').add(b'\\').add(b'^').add(b'|').add(b'[').add(b']');

/// The access roots handed out, with their tokens.
static ROOTS: Mutex<Vec<(String, PathBuf)>> = Mutex::new(Vec::new());

fn roots() -> std::sync::MutexGuard<'static, Vec<(String, PathBuf)>> {
    ROOTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The access root for `file` (R3.4): the outermost of `folders` holding
/// it, else its own folder. Both canonical.
pub fn access_root(file: &Path, folders: &[PathBuf]) -> PathBuf {
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    folders
        .iter()
        .filter_map(|folder| folder.canonicalize().ok())
        .filter(|folder| folder.is_dir() && file.starts_with(folder) && file != *folder)
        .min_by_key(|folder| folder.components().count())
        .unwrap_or_else(|| file.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/")))
}

/// The token of `root` (canonical), handing out a new one the first time.
fn token(root: &Path) -> String {
    let mut roots = roots();
    if let Some((token, _)) = roots.iter().find(|(_, known)| known == root) {
        return token.clone();
    }
    let token = uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
    roots.push((token.clone(), root.to_path_buf()));
    token
}

fn root_of(token: &str) -> Option<PathBuf> {
    roots().iter().find(|(known, _)| known == token).map(|(_, root)| root.clone())
}

/// The URL of `file` under `root`, or why it has none: it is not inside
/// the root, or its path is not UTF-8.
pub fn page_url(file: &Path, root: &Path) -> Result<String, String> {
    let root = root.canonicalize().map_err(|err| format!("{}: {err}", root.display()))?;
    let file = file.canonicalize().map_err(|err| format!("{}: {err}", file.display()))?;
    let relative = file
        .strip_prefix(&root)
        .map_err(|_| format!("{} is outside {}", file.display(), root.display()))?;
    let mut url = format!("{SCHEME}://{}", token(&root));
    for part in relative.components() {
        let Component::Normal(part) = part else { continue };
        let part = part.to_str().ok_or_else(|| format!("{} is not a UTF-8 path", file.display()))?;
        url.push('/');
        url.extend(utf8_percent_encode(part, SEGMENT));
    }
    if relative.as_os_str().is_empty() {
        url.push('/');
    }
    Ok(url)
}

/// Whether `url` is a local page's.
pub fn is_local(url: &str) -> bool {
    url.len() > SCHEME.len() && url[..SCHEME.len()].eq_ignore_ascii_case(SCHEME) && url[SCHEME.len()..].starts_with(':')
}

/// The root and the file a local URL names, without looking at the disk:
/// for the address bar, Source and the layout. `None` for another URL, an
/// unknown root or a path leaving its root.
pub fn page_file(url: &str) -> Option<(PathBuf, PathBuf)> {
    let (root, path) = locate(url).ok()?;
    Some((root, path))
}

/// Why a request gets no file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Denied {
    /// Not a URL of a root Scryne opened.
    Unknown(String),
    /// A web page asked for a local file.
    Foreign(String),
    /// The path, or what its symlinks lead to, leaves the root.
    Outside { path: PathBuf, root: PathBuf },
    Missing(PathBuf),
    Unreadable { path: PathBuf, error: String },
    /// A byte range outside the file.
    Range(PathBuf),
}

impl Denied {
    pub fn status(&self) -> u16 {
        match self {
            Self::Unknown(_) | Self::Foreign(_) | Self::Outside { .. } | Self::Unreadable { .. } => 403,
            Self::Missing(_) => 404,
            Self::Range(_) => 416,
        }
    }

    /// What the preview tells the owner.
    pub fn message(&self) -> String {
        match self {
            Self::Unknown(url) => format!("{url} is not a file Scryne opened"),
            Self::Foreign(url) => format!("A web page asked for the local file {url}; local files are only for local pages"),
            Self::Outside { path, root } => {
                format!("Not loaded: {} is outside the preview's folder {}", path.display(), root.display())
            }
            Self::Missing(path) => format!("Missing: {}", path.display()),
            Self::Unreadable { path, error } => format!("Cannot read {}: {error}", path.display()),
            Self::Range(path) => format!("Asked for bytes outside {}", path.display()),
        }
    }
}

/// The root and the path `url` names, checked lexically: no segment may
/// leave the root or hide a separator.
fn locate(url: &str) -> Result<(PathBuf, PathBuf), Denied> {
    let unknown = || Denied::Unknown(url.to_string());
    let parsed = Url::parse(url).map_err(|_| unknown())?;
    if parsed.scheme() != SCHEME {
        return Err(unknown());
    }
    let root = parsed.host_str().and_then(root_of).ok_or_else(unknown)?;
    let mut parts: Vec<String> = Vec::new();
    let segments: Vec<&str> = parsed.path_segments().map(Iterator::collect).unwrap_or_default();
    for segment in &segments {
        let part = percent_decode_str(segment).decode_utf8().map_err(|_| unknown())?;
        if part.contains(['/', '\\', '\0']) {
            return Err(Denied::Outside { path: root.join(part.as_ref()), root });
        }
        match part.as_ref() {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(Denied::Outside { path: root.join(".."), root });
                }
            }
            part => parts.push(part.to_string()),
        }
    }
    let mut path = root.clone();
    path.extend(&parts);
    Ok((root, path))
}

/// A reply to one request.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    /// Why it is not the file: for the preview to report.
    pub denied: Option<Denied>,
}

/// Serve `url` from the disk. `range` is the request's `Range` header;
/// `from` its `Origin`, else its `Referer`: a web page's request is
/// refused.
pub fn serve(url: &str, range: Option<&str>, from: Option<&str>) -> Reply {
    match read(url, range, from) {
        Ok(reply) => reply,
        Err(denied) => {
            let text = escape_html(&denied.message());
            let body = format!("<!doctype html><meta charset=\"utf-8\"><title>Not loaded</title><p>{text}</p>\n").into_bytes();
            Reply {
                status: denied.status(),
                headers: vec![("Content-Type", "text/html; charset=utf-8".into()), ("Cache-Control", "no-store".into())],
                body,
                denied: Some(denied),
            }
        }
    }
}

fn read(url: &str, range: Option<&str>, from: Option<&str>) -> Result<Reply, Denied> {
    if let Some(from) = from.filter(|from| !from.is_empty() && *from != "null")
        && !is_local(from)
    {
        return Err(Denied::Foreign(url.to_string()));
    }
    let (root, path) = locate(url)?;
    let canonical = match path.canonicalize() {
        Ok(canonical) => canonical,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Err(Denied::Missing(path)),
        Err(err) => return Err(Denied::Unreadable { path, error: err.to_string() }),
    };
    if !canonical.starts_with(&root) {
        return Err(Denied::Outside { path, root });
    }
    let canonical = if canonical.is_dir() {
        let index = canonical.join("index.html");
        if !index.is_file() {
            return Err(Denied::Missing(path.join("index.html")));
        }
        index
    } else {
        canonical
    };
    let unreadable = |err: std::io::Error| Denied::Unreadable { path: path.clone(), error: err.to_string() };
    let mut file = File::open(&canonical).map_err(unreadable)?;
    let len = file.metadata().map_err(unreadable)?.len();
    let mut headers = vec![("Cache-Control", "no-store".to_string()), ("Accept-Ranges", "bytes".to_string())];
    let (status, start, end) = match range.map(|range| byte_range(range, len)) {
        None => (200, 0, len),
        Some(Some((start, end))) => {
            headers.push(("Content-Range", format!("bytes {start}-{}/{len}", end - 1)));
            (206, start, end)
        }
        Some(None) => return Err(Denied::Range(path)),
    };
    let mut body = Vec::with_capacity((end - start) as usize);
    file.seek(SeekFrom::Start(start)).map_err(unreadable)?;
    file.take(end - start).read_to_end(&mut body).map_err(unreadable)?;
    headers.push(("Content-Type", content_type(&canonical, &body)));
    Ok(Reply { status, headers, body, denied: None })
}

/// The bytes `[start, end)` a `Range` header asks of a file of `len`
/// bytes: one `bytes=` range. `None` when it cannot be satisfied.
fn byte_range(range: &str, len: u64) -> Option<(u64, u64)> {
    let spec = range.trim().strip_prefix("bytes=")?;
    let spec = spec.split(',').next()?.trim();
    let (first, last) = spec.split_once('-')?;
    let (start, end) = match (first.trim(), last.trim()) {
        ("", suffix) => {
            let suffix: u64 = suffix.parse().ok()?;
            (len.saturating_sub(suffix), len)
        }
        (first, "") => (first.parse().ok()?, len),
        (first, last) => {
            let (first, last): (u64, u64) = (first.parse().ok()?, last.parse().ok()?);
            if last < first {
                return None;
            }
            (first, (last + 1).min(len))
        }
    };
    (start < end && start < len).then_some((start, end))
}

/// The `Content-Type` of `path`, by extension. HTML without a declared
/// charset, and text files, are UTF-8.
fn content_type(path: &Path, head: &[u8]) -> String {
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase();
    let mime = match extension.as_str() {
        "html" | "htm" => {
            let sample = String::from_utf8_lossy(&head[..head.len().min(1024)]).to_ascii_lowercase();
            return if sample.contains("charset") { "text/html".into() } else { "text/html; charset=utf-8".into() };
        }
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "wasm" => "application/wasm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "glb" => "model/gltf-binary",
        "gltf" => "model/gltf+json",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "ogv" => "video/ogg",
        "flv" => "video/x-flv",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    };
    mime.into()
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use super::{Denied, access_root, byte_range, is_local, page_file, page_url, serve};
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scryne-local-test-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn header<'a>(reply: &'a super::Reply, name: &str) -> Option<&'a str> {
        reply.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// A project folder with a page, linked files and a folder outside it.
    fn site(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let base = temp_dir(name);
        let project = base.join("project");
        let site = project.join("site");
        for dir in ["css", "js", "img", "pages", "with space"] {
            std::fs::create_dir_all(site.join(dir)).unwrap();
        }
        std::fs::create_dir_all(base.join("outside")).unwrap();
        std::fs::write(site.join("index.html"), "<!doctype html><title>t</title><link rel=stylesheet href=css/style.css>").unwrap();
        std::fs::write(site.join("css/style.css"), "body{color:red}").unwrap();
        std::fs::write(site.join("js/app.js"), "export const ok = 1;").unwrap();
        std::fs::write(site.join("img/dot.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        std::fs::write(site.join("pages/linked.html"), "<meta charset=\"iso-8859-1\"><p>linked").unwrap();
        std::fs::write(site.join("with space/caf\u{e9} #1?.txt"), "accent").unwrap();
        std::fs::write(base.join("outside/secret.txt"), "secret").unwrap();
        (base, project, site)
    }

    #[test]
    fn the_root_is_the_outermost_project_folder_else_the_files_folder() {
        let (base, project, site) = site("root");
        let page = site.join("index.html");
        assert_eq!(access_root(&page, std::slice::from_ref(&project)), project);
        assert_eq!(access_root(&page, &[site.clone(), project.clone()]), project, "the outermost folder");
        assert_eq!(access_root(&page, &[base.join("outside")]), site, "no project folder holds it");
        assert_eq!(access_root(&page, &[]), site);
        assert_eq!(access_root(&page, std::slice::from_ref(&page)), site, "a file item is not a folder");
        // Through a symlinked project folder: the canonical one.
        std::os::unix::fs::symlink(&project, base.join("link")).unwrap();
        assert_eq!(access_root(&base.join("link/site/index.html"), &[base.join("link")]), project);
    }

    #[test]
    fn page_urls_are_local_encoded_and_map_back_to_their_files() {
        let (base, project, site) = site("urls");
        let url = page_url(&site.join("index.html"), &project).unwrap();
        assert!(is_local(&url) && url.ends_with("/site/index.html"), "{url}");
        assert!(!is_local("https://example.com/") && !is_local("file:///etc") && !is_local("scryne"));
        // The same root keeps its token; another root gets another.
        let again = page_url(&site.join("css/style.css"), &project).unwrap();
        assert_eq!(url.split('/').nth(2), again.split('/').nth(2));
        let other = page_url(&site.join("index.html"), &site).unwrap();
        assert_ne!(url.split('/').nth(2), other.split('/').nth(2));
        // Spaces, accents, `#` and `?` are escaped and come back.
        let odd = site.join("with space/caf\u{e9} #1?.txt");
        let odd_url = page_url(&odd, &project).unwrap();
        assert!(odd_url.ends_with("/site/with%20space/caf%C3%A9%20%231%3F.txt"), "{odd_url}");
        assert_eq!(page_file(&odd_url), Some((project.clone(), odd.clone())));
        assert_eq!(serve(&odd_url, None, None).body, b"accent");
        // A file outside the root has no URL; an unknown token no file.
        assert!(page_url(&base.join("outside/secret.txt"), &project).is_err());
        assert_eq!(page_file("scryne://0000000000000000/site/index.html"), None);
        assert_eq!(page_file("https://example.com/site/index.html"), None);
    }

    #[test]
    fn relative_links_resolve_inside_the_root_with_their_types() {
        let (_base, project, site) = site("relative");
        let page = url::Url::parse(&page_url(&site.join("pages/linked.html"), &project).unwrap()).unwrap();
        let get = |relative: &str| {
            let url = page.join(relative).unwrap();
            serve(url.as_str(), None, Some(page.as_str()))
        };
        let css = get("../css/style.css");
        assert_eq!((css.status, css.body.as_slice()), (200, b"body{color:red}".as_slice()));
        assert_eq!(header(&css, "content-type"), Some("text/css; charset=utf-8"));
        assert_eq!(header(&css, "cache-control"), Some("no-store"));
        assert_eq!(header(&get("../js/app.js"), "content-type"), Some("text/javascript; charset=utf-8"));
        assert_eq!(header(&get("../img/dot.png"), "content-type"), Some("image/png"));
        assert_eq!(header(&get("../index.html"), "content-type"), Some("text/html; charset=utf-8"));
        // A page that declares its charset keeps it.
        assert_eq!(header(&get("linked.html"), "content-type"), Some("text/html"));
        // A folder serves its index.html.
        assert_eq!(get("../").body, std::fs::read(site.join("index.html")).unwrap());
        assert_eq!(get("../?v=2#top").status, 200, "query and fragment are not part of the path");
    }

    #[test]
    fn traversal_and_symlinks_out_of_the_root_are_refused() {
        let (base, project, site) = site("escape");
        let page = page_url(&site.join("index.html"), &project).unwrap();
        let token = page.split('/').nth(2).unwrap().to_string();
        std::os::unix::fs::symlink(base.join("outside/secret.txt"), site.join("escape.txt")).unwrap();
        std::os::unix::fs::symlink(base.join("outside"), site.join("escape-dir")).unwrap();
        std::os::unix::fs::symlink(site.join("css/style.css"), site.join("inside.css")).unwrap();
        for path in [
            "site/escape.txt",
            "site/escape-dir/secret.txt",
            "../outside/secret.txt",
            "site/%2e%2e/%2e%2e/outside/secret.txt",
            "site/..%2f..%2foutside%2fsecret.txt",
            "site/..%5c..%5coutside%5csecret.txt",
        ] {
            let reply = serve(&format!("scryne://{token}/{path}"), None, None);
            assert!(!String::from_utf8_lossy(&reply.body).contains("secret") || reply.status != 200, "{path} leaked");
            assert_ne!(reply.status, 200, "{path}");
            assert!(reply.denied.is_some(), "{path}");
        }
        let link = serve(&format!("scryne://{token}/site/escape.txt"), None, None);
        assert!(matches!(&link.denied, Some(Denied::Outside { root, .. }) if *root == project), "{:?}", link.denied);
        assert_eq!(link.status, 403);
        assert!(link.denied.unwrap().message().contains("outside the preview's folder"));
        // A symlink that stays inside is followed.
        assert_eq!(serve(&format!("scryne://{token}/site/inside.css"), None, None).body, b"body{color:red}");
    }

    #[test]
    fn missing_files_unknown_roots_and_web_pages_get_a_reason() {
        let (_base, project, site) = site("missing");
        let page = page_url(&site.join("index.html"), &project).unwrap();
        let missing = serve(&page.replace("index.html", "gone.png"), None, Some(&page));
        assert_eq!(missing.status, 404);
        assert_eq!(missing.denied, Some(Denied::Missing(site.join("gone.png"))));
        assert!(String::from_utf8_lossy(&missing.body).contains("gone.png"));
        let unknown = serve("scryne://ffffffffffffffff/site/index.html", None, None);
        assert!(matches!(unknown.denied, Some(Denied::Unknown(_))));
        // Asked for by a web page: refused, even with a valid token.
        for from in ["https://example.com/", "http://localhost:5173/app", "file:///tmp/x.html"] {
            let reply = serve(&page, None, Some(from));
            assert!(matches!(reply.denied, Some(Denied::Foreign(_))), "{from}");
            assert!(reply.body.len() < 400 && !String::from_utf8_lossy(&reply.body).contains("stylesheet"));
        }
        assert_eq!(serve(&page, None, Some("null")).status, 200, "an opaque origin of the page's own frames");
    }

    #[test]
    fn byte_ranges_read_part_of_a_file() {
        assert_eq!(byte_range("bytes=0-3", 10), Some((0, 4)));
        assert_eq!(byte_range("bytes=4-", 10), Some((4, 10)));
        assert_eq!(byte_range("bytes=-3", 10), Some((7, 10)));
        assert_eq!(byte_range("bytes=5-99", 10), Some((5, 10)));
        assert_eq!(byte_range("bytes=10-", 10), None);
        assert_eq!(byte_range("bytes=4-2", 10), None);
        assert_eq!(byte_range("items=0-1", 10), None);
        let (_base, project, site) = site("range");
        let url = page_url(&site.join("css/style.css"), &project).unwrap();
        let part = serve(&url, Some("bytes=5-9"), None);
        assert_eq!((part.status, part.body.as_slice()), (206, b"color".as_slice()));
        assert!(part.headers.iter().any(|(k, v)| *k == "Content-Range" && v == "bytes 5-9/15"));
        assert_eq!(serve(&url, Some("bytes=99-"), None).status, 416);
    }
}
