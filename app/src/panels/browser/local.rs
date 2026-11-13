//! Saved local pages in the Browser Preview (spec 009 R3.3–R3.6): HTML on
//! disk and the files it links to, served by Scryne's loopback server
//! ([`super::stream`]) from one access root, never through `file:`.
//!
//! A page opened from Scryne gets `http://127.0.0.1:PORT/TOKEN/relative/path`,
//! where TOKEN names its access root: the outermost folder of its project holding
//! the file, else the file's folder. Tokens are random and live as long as
//! the process, so a page only names roots Scryne opened. Every request is
//! resolved again: the canonical path (symlinks followed) must stay inside
//! the root, and nothing is served while a web page is shown ([`showing`])
//! or to a request from another origin. Being plain HTTP, a page's own
//! `<video>` and `<audio>` play (WebKitGTK plays no custom-scheme media).
//!
//! Replies come straight from the disk (saved contents, R3.6) with
//! `Cache-Control: no-store`, so a reload rereads every linked file (R3.11).

use std::{
    fs::File,
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

use super::{player, stream};
use crate::panels::route::{self, Media};
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use url::Url;

/// What a path segment escapes in a page URL: the URL syntax characters.
const SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'/')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'\\')
    .add(b'^')
    .add(b'|')
    .add(b'[')
    .add(b']');

/// The access roots handed out, with their tokens.
static ROOTS: Mutex<Vec<(String, PathBuf)>> = Mutex::new(Vec::new());

fn roots() -> std::sync::MutexGuard<'static, Vec<(String, PathBuf)>> {
    ROOTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The access root for `file` (R3.4): the outermost of `folders` (its
/// project's items) holding it, else its own folder. Both canonical.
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
    let token = uuid::Uuid::new_v4().simple().to_string();
    roots.push((token.clone(), root.to_path_buf()));
    token
}

pub(super) fn root_of(token: &str) -> Option<PathBuf> {
    roots().iter().find(|(known, _)| known == token).map(|(_, root)| root.clone())
}

/// The URL of `file` under `root`, or why it has none: it is not inside
/// the root, its path is not UTF-8, or the server cannot start.
pub fn page_url(file: &Path, root: &Path) -> Result<String, String> {
    let root = root.canonicalize().map_err(|err| format!("{}: {err}", root.display()))?;
    let file = file.canonicalize().map_err(|err| format!("{}: {err}", file.display()))?;
    let relative = file.strip_prefix(&root).map_err(|_| format!("{} is outside {}", file.display(), root.display()))?;
    let origin = stream::origin().map_err(|err| format!("Cannot start the local page server: {err}"))?;
    let mut url = format!("{origin}/{}", token(&root));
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

/// The URL `file` is previewed at under `root`: a media file's player
/// page (see [`super::player`]), else the file itself.
pub fn view_url(file: &Path, root: &Path) -> Result<String, String> {
    let url = page_url(file, root)?;
    Ok(match route::media_kind(file) {
        Some(_) => format!("{url}?{}", player::QUERY),
        None => url,
    })
}

/// The root, media file and kind whose player page `url` is.
pub fn player_file(url: &str) -> Option<(PathBuf, PathBuf, Media)> {
    if !asks_player(url) {
        return None;
    }
    let (root, file) = page_file(url)?;
    let media = route::media_kind(&file)?;
    Some((root, file, media))
}

/// Whether `url` has the player query.
fn asks_player(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| url.query() == Some(player::QUERY))
}

/// Whether `url` is a local page's: on Scryne's own loopback server.
/// Another port of 127.0.0.1 (a development server) is a web page.
pub fn is_local(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| ours(&url))
}

fn ours(url: &Url) -> bool {
    url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port().is_some()
        && url.port() == stream::running_port()
}

/// The root and the file a local URL names, without looking at the disk:
/// for the address bar, Source and the layout. `None` for another URL, an
/// unknown root or a path leaving its root.
pub fn page_file(url: &str) -> Option<(PathBuf, PathBuf)> {
    let (root, path) = locate(url).ok()?;
    Some((root, path))
}

/// `url` without its fragment.
fn page(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

/// What the browser shows, for the server to decide what it serves.
#[derive(Default)]
struct Gate {
    /// Where the main frame is.
    current: Option<String>,
    /// The local page a navigation was allowed to, before the main frame is there.
    approved: Option<String>,
}

static GATE: Mutex<Gate> = Mutex::new(Gate { current: None, approved: None });

fn gate() -> std::sync::MutexGuard<'static, Gate> {
    GATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The browser's main frame is at `url` (`None`: no page, or closed).
pub fn showing(url: Option<&str>) {
    let mut gate = gate();
    gate.current = url.map(str::to_string);
    gate.approved = None;
}

/// A navigation to the local page `url` was allowed: it and what it links
/// to are served before the main frame is reported there (WebKit asks for
/// them first).
pub fn approve(url: &str) {
    if is_local(url) {
        gate().approved = Some(page(url).to_string());
    }
}

/// Whether a request is served while the main frame is at `current` and
/// the local page `approved` is being opened: only then, or while a local
/// page is shown (R3.5).
fn gate_allows(current: Option<&str>, approved: Option<&str>) -> bool {
    current.is_some_and(is_local) || approved.is_some_and(is_local)
}

/// Why a request gets no file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Denied {
    /// Not a URL of a root Scryne opened.
    Unknown(String),
    /// A web page asked for a local file, or one is shown.
    Foreign(String),
    /// The path, or what its symlinks lead to, leaves the root.
    Outside {
        path: PathBuf,
        root: PathBuf,
    },
    Missing(PathBuf),
    Unreadable {
        path: PathBuf,
        error: String,
    },
    /// A byte range outside the file.
    Range(PathBuf),
}

impl Denied {
    pub fn status(&self) -> u16 {
        match self {
            Self::Unknown(_) => 404,
            Self::Foreign(_) | Self::Outside { .. } | Self::Unreadable { .. } => 403,
            Self::Missing(_) => 404,
            Self::Range(_) => 416,
        }
    }

    /// What the preview tells the owner.
    pub fn message(&self) -> String {
        match self {
            Self::Unknown(url) => format!("{url} is not a file Scryne opened"),
            Self::Foreign(url) => {
                format!("A web page asked for the local file {url}; local files are only for local pages")
            }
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
    if !ours(&parsed) {
        return Err(unknown());
    }
    let segments: Vec<&str> = parsed.path_segments().map(Iterator::collect).unwrap_or_default();
    let (token, segments) = segments.split_first().ok_or_else(unknown)?;
    let root = root_of(token).ok_or_else(unknown)?;
    let mut parts: Vec<String> = Vec::new();
    for segment in segments {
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

/// Where a root-relative link (`/css/a.css`) from the local page `referer`
/// goes: under that page's root, as it would on a site served from there.
/// `None` when `target` (a request's path) already names a root, or the
/// page is not a local one.
pub fn root_relative(target: &str, referer: Option<&str>) -> Option<String> {
    let first = target.trim_start_matches('/').split(['/', '?', '#']).next().unwrap_or_default();
    if root_of(first).is_some() {
        return None;
    }
    let referer = Url::parse(referer?).ok().filter(ours)?;
    let token = referer.path_segments()?.next()?;
    root_of(token)?;
    Some(format!("/{token}{target}"))
}

/// What a reply carries.
#[derive(Debug)]
pub enum Body {
    Bytes(Vec<u8>),
    /// `len` bytes of `file` from `start`, copied from the disk a chunk at
    /// a time when sent (R4.2's bounded buffering). The file opened after
    /// the root check, so what is sent is what was checked.
    File {
        file: File,
        start: u64,
        len: u64,
    },
}

/// A reply to one request.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
    /// Why it is not the file: for the preview to report.
    pub denied: Option<Denied>,
}

/// Serve `url` from the disk. `range` is the request's `Range` header;
/// `from` its `Origin`, else its `Referer`. Refused while a web page is
/// shown, and to a request from another origin.
pub fn serve(url: &str, range: Option<&str>, from: Option<&str>) -> Reply {
    let shown = {
        let gate = gate();
        gate_allows(gate.current.as_deref(), gate.approved.as_deref())
    };
    // A URL of no root Scryne opened is only unknown, whoever asks.
    let result = match locate(url) {
        Err(unknown) => Err(unknown),
        Ok(_) if !shown => Err(Denied::Foreign(url.to_string())),
        Ok(_) => read(url, range, from),
    };
    match result {
        Ok(reply) => reply,
        Err(denied) => {
            let text = escape_html(&denied.message());
            // A player says why in its title, as it reports media errors.
            let title = match asks_player(url)
                && route::media_kind(Path::new(url.split('?').next().unwrap_or_default())).is_some()
            {
                true => escape_html(&player::not_served_title(&denied.message())),
                false => "Not loaded".into(),
            };
            let body =
                format!("<!doctype html><meta charset=\"utf-8\"><title>{title}</title><p>{text}</p>\n").into_bytes();
            Reply {
                status: denied.status(),
                headers: vec![
                    ("Content-Type", "text/html; charset=utf-8".into()),
                    ("Cache-Control", "no-store".into()),
                ],
                body: Body::Bytes(body),
                denied: Some(denied),
            }
        }
    }
}

fn read(url: &str, range: Option<&str>, from: Option<&str>) -> Result<Reply, Denied> {
    let (root, path) = locate(url)?;
    if let Some(from) = from.filter(|from| !from.is_empty() && *from != "null")
        && !is_local(from)
    {
        return Err(Denied::Foreign(url.to_string()));
    }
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
    if asks_player(url)
        && let Some(media) = route::media_kind(&canonical)
    {
        return Ok(player_page(&canonical, media));
    }
    let file = File::open(&canonical).map_err(unreadable)?;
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
    let mut head = Vec::with_capacity(1024);
    std::io::Read::read_to_end(&mut std::io::Read::take(&file, 1024), &mut head).map_err(unreadable)?;
    headers.push(("Content-Type", content_type(&canonical, &head)));
    Ok(Reply { status, headers, body: Body::File { file, start, len: end - start }, denied: None })
}

/// The player page of the media file `file` (canonical), which plays it
/// from its own URL: the page's, without the query.
fn player_page(file: &Path, media: Media) -> Reply {
    let name = file.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    // `./`: a name such as `a:b.mp4` is not a scheme.
    let src = format!("./{}", utf8_percent_encode(&name, SEGMENT));
    Reply {
        status: 200,
        headers: vec![("Content-Type", "text/html; charset=utf-8".into()), ("Cache-Control", "no-store".into())],
        body: Body::Bytes(player::page(&src, &name, media).into_bytes()),
        denied: None,
    }
}

/// The bytes `[start, end)` a `Range` header asks of a file of `len`
/// bytes: one `bytes=` range. `None` when it cannot be satisfied.
pub(super) fn byte_range(range: &str, len: u64) -> Option<(u64, u64)> {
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

/// The `Content-Type` of `path`, by extension. HTML whose first 1 KiB
/// (`head`) has no `<meta>` charset, and text files, are UTF-8.
pub(super) fn content_type(path: &Path, head: &[u8]) -> String {
    let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase();
    let mime = match extension.as_str() {
        "html" | "htm" => {
            let sample = String::from_utf8_lossy(&head[..head.len().min(1024)]).to_ascii_lowercase();
            // `<meta charset=…>` or `<meta http-equiv=… content="…; charset=…">`.
            let declared = sample
                .split("<meta")
                .skip(1)
                .any(|tag| tag.split('>').next().is_some_and(|tag| tag.contains("charset")));
            return if declared { "text/html".into() } else { "text/html; charset=utf-8".into() };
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
    use super::{
        Body, Denied, Reply, access_root, byte_range, content_type, gate_allows, is_local, page_file, page_url,
        player_file, root_relative, serve, showing, view_url,
    };
    use crate::panels::route::Media;
    use std::path::{Path, PathBuf};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scryne-local-test-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    /// What `reply` sends: its bytes, or the part of its file.
    fn bytes(reply: &Reply) -> Vec<u8> {
        match &reply.body {
            Body::Bytes(bytes) => bytes.clone(),
            Body::File { file, start, len } => {
                use std::io::{Read, Seek};
                let mut file = file.try_clone().unwrap();
                file.seek(std::io::SeekFrom::Start(*start)).unwrap();
                let mut bytes = Vec::new();
                file.take(*len).read_to_end(&mut bytes).unwrap();
                bytes
            }
        }
    }

    /// This server's origin, started.
    /// Where a file body starts in its file, and how long it is.
    fn span(body: &Body) -> Option<(u64, u64)> {
        match body {
            Body::File { start, len, .. } => Some((*start, *len)),
            Body::Bytes(_) => None,
        }
    }

    fn origin() -> String {
        super::stream::origin().unwrap()
    }

    /// The token in a page URL.
    fn token_of(url: &str) -> String {
        url.split('/').nth(3).unwrap().to_string()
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
        std::fs::write(
            site.join("index.html"),
            "<!doctype html><title>t</title><link rel=stylesheet href=css/style.css>",
        )
        .unwrap();
        std::fs::write(site.join("css/style.css"), "body{color:red}").unwrap();
        std::fs::write(site.join("js/app.js"), "export const ok = 1;").unwrap();
        std::fs::write(site.join("img/dot.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        std::fs::write(site.join("pages/linked.html"), "<meta charset=\"iso-8859-1\"><p>linked").unwrap();
        std::fs::write(site.join("with space/caf\u{e9} #1?.txt"), "accent").unwrap();
        std::fs::write(base.join("outside/secret.txt"), "secret").unwrap();
        // A local page is shown: the server serves (see `the_server_serves_only_while_a_local_page_shows`).
        showing(Some(&format!("{}/", origin())));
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
        // Another port of 127.0.0.1 is a web page (a development server).
        let port = super::stream::running_port().unwrap();
        assert!(
            !is_local(&format!("http://127.0.0.1:{}/x", port.wrapping_add(1)))
                && !is_local(&format!("http://localhost:{port}/x"))
        );
        assert!(!is_local(&format!("https://127.0.0.1:{port}/x")));
        // The same root keeps its token; another root gets another.
        let again = page_url(&site.join("css/style.css"), &project).unwrap();
        assert_eq!(token_of(&url), token_of(&again));
        let other = page_url(&site.join("index.html"), &site).unwrap();
        assert_ne!(token_of(&url), token_of(&other));
        // Spaces, accents, `#` and `?` are escaped and come back.
        let odd = site.join("with space/caf\u{e9} #1?.txt");
        let odd_url = page_url(&odd, &project).unwrap();
        assert!(odd_url.ends_with("/site/with%20space/caf%C3%A9%20%231%3F.txt"), "{odd_url}");
        assert_eq!(page_file(&odd_url), Some((project.clone(), odd.clone())));
        assert_eq!(bytes(&serve(&odd_url, None, None)), b"accent");
        // A file outside the root has no URL; an unknown token no file.
        assert!(page_url(&base.join("outside/secret.txt"), &project).is_err());
        assert_eq!(page_file(&format!("{}/00000000000000000000000000000000/site/index.html", origin())), None);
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
        assert_eq!((css.status, bytes(&css).as_slice()), (200, b"body{color:red}".as_slice()));
        assert_eq!(header(&css, "content-type"), Some("text/css; charset=utf-8"));
        assert_eq!(header(&css, "cache-control"), Some("no-store"));
        assert_eq!(header(&get("../js/app.js"), "content-type"), Some("text/javascript; charset=utf-8"));
        assert_eq!(header(&get("../img/dot.png"), "content-type"), Some("image/png"));
        assert_eq!(header(&get("../index.html"), "content-type"), Some("text/html; charset=utf-8"));
        // A page that declares its charset keeps it.
        assert_eq!(header(&get("linked.html"), "content-type"), Some("text/html"));
        // A folder serves its index.html.
        assert_eq!(bytes(&get("../")), std::fs::read(site.join("index.html")).unwrap());
        assert_eq!(get("../?v=2#top").status, 200, "query and fragment are not part of the path");
    }

    #[test]
    fn traversal_and_symlinks_out_of_the_root_are_refused() {
        let (base, project, site) = site("escape");
        let page = page_url(&site.join("index.html"), &project).unwrap();
        let (origin, token) = (origin(), token_of(&page));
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
            let reply = serve(&format!("{origin}/{token}/{path}"), None, None);
            assert!(
                !String::from_utf8_lossy(&bytes(&reply)).contains("secret") || reply.status != 200,
                "{path} leaked"
            );
            assert_ne!(reply.status, 200, "{path}");
            assert!(reply.denied.is_some(), "{path}");
        }
        let link = serve(&format!("{origin}/{token}/site/escape.txt"), None, None);
        assert!(matches!(&link.denied, Some(Denied::Outside { root, .. }) if *root == project), "{:?}", link.denied);
        assert_eq!(link.status, 403);
        assert!(link.denied.unwrap().message().contains("outside the preview's folder"));
        // A symlink that stays inside is followed.
        assert_eq!(bytes(&serve(&format!("{origin}/{token}/site/inside.css"), None, None)), b"body{color:red}");
    }

    #[test]
    fn missing_files_unknown_roots_and_web_pages_get_a_reason() {
        let (_base, project, site) = site("missing");
        let page = page_url(&site.join("index.html"), &project).unwrap();
        let missing = serve(&page.replace("index.html", "gone.png"), None, Some(&page));
        assert_eq!(missing.status, 404);
        assert_eq!(missing.denied, Some(Denied::Missing(site.join("gone.png"))));
        assert!(String::from_utf8_lossy(&bytes(&missing)).contains("gone.png"));
        let unknown = serve(&format!("{}/ffffffffffffffffffffffffffffffff/site/index.html", origin()), None, None);
        assert!(matches!(unknown.denied, Some(Denied::Unknown(_))));
        // Asked for by a web page: refused, even with a valid token.
        for from in ["https://example.com/", "http://localhost:5173/app", "file:///tmp/x.html"] {
            let reply = serve(&page, None, Some(from));
            assert!(matches!(reply.denied, Some(Denied::Foreign(_))), "{from}");
            assert!(bytes(&reply).len() < 400 && !String::from_utf8_lossy(&bytes(&reply)).contains("stylesheet"));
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
        assert_eq!((part.status, bytes(&part).as_slice()), (206, b"color".as_slice()));
        assert!(part.headers.iter().any(|(k, v)| *k == "Content-Range" && v == "bytes 5-9/15"));
        assert_eq!(serve(&url, Some("bytes=99-"), None).status, 416);
    }

    #[test]
    fn media_files_get_a_player_page_that_links_the_file() {
        let (_base, project, site) = site("player");
        std::fs::write(site.join("clip one.mp4"), b"not really video").unwrap();
        std::fs::write(site.join("tone.WAV"), b"RIFF").unwrap();
        let clip = site.join("clip one.mp4");
        let url = view_url(&clip, &project).unwrap();
        assert!(is_local(&url) && url.ends_with("/site/clip%20one.mp4?player"), "{url}");
        assert_eq!(player_file(&url), Some((project.clone(), clip.clone(), Media::Video)));
        assert_eq!(page_file(&url), Some((project.clone(), clip.clone())), "the page is the media file's");
        let page = serve(&url, None, None);
        let html = String::from_utf8_lossy(&bytes(&page)).to_string();
        assert_eq!(page.status, 200);
        assert!(page.headers.iter().any(|(k, v)| *k == "Content-Type" && v.starts_with("text/html")));
        // The media plays from its own URL beside the page, in byte ranges.
        let src = html.split("src=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_default();
        assert!(html.contains("<video") && src == "./clip%20one.mp4", "{html}");
        let media = url::Url::parse(&url).unwrap().join(src).unwrap();
        assert_eq!(serve(media.as_str(), Some("bytes=4-"), Some(&url)).status, 206);
        let audio = view_url(&site.join("tone.WAV"), &project).unwrap();
        assert_eq!(player_file(&audio).map(|(_, _, kind)| kind), Some(Media::Audio));
        assert!(String::from_utf8_lossy(&bytes(&serve(&audio, None, None))).contains("<audio"));
        // HTML and other files are themselves; the query alone makes no player.
        let index = view_url(&site.join("index.html"), &project).unwrap();
        assert!(index.ends_with("/site/index.html") && player_file(&index).is_none());
        let css = page_url(&site.join("css/style.css"), &project).unwrap();
        assert!(player_file(&format!("{css}?player")).is_none());
        assert_eq!(bytes(&serve(&format!("{css}?player"), None, None)), b"body{color:red}");
        // A deleted media file: its player page is a missing file.
        std::fs::remove_file(&clip).unwrap();
        let gone = serve(&url, None, None);
        // The refusal page reports it as a player would: in its title.
        let title = String::from_utf8_lossy(&bytes(&gone))
            .split("<title>")
            .nth(1)
            .and_then(|t| t.split("</title>").next())
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            crate::panels::browser::player::error_message(&title),
            Some(format!("Missing: {}", clip.display())),
            "{title}"
        );
        assert_eq!((gone.status, gone.denied), (404, Some(Denied::Missing(clip))));
    }

    #[test]
    fn large_files_stream_from_the_disk_not_memory() {
        let (_base, project, site) = site("large");
        let len = 64u64 << 20;
        let file = std::fs::File::create(site.join("big.mp4")).unwrap();
        file.set_len(len).unwrap();
        let big = site.join("big.mp4");
        let url = page_url(&big, &project).unwrap();
        let open = serve(&url, Some("bytes=0-"), None);
        assert_eq!(open.status, 206);
        assert_eq!(span(&open.body), Some((0, len)), "copied when sent, a chunk at a time");
        assert!(open.headers.iter().any(|(k, v)| *k == "Content-Range" && *v == format!("bytes 0-{}/{len}", len - 1)));
        let tail = serve(&url, Some(&format!("bytes={}-", len - 10)), None);
        assert_eq!((tail.status, span(&tail.body)), (206, Some((len - 10, 10))));
        assert_eq!(span(&serve(&url, None, None).body), Some((0, len)));
    }

    #[test]
    fn only_a_meta_tag_declares_an_html_pages_charset() {
        let html = Path::new("page.html");
        assert_eq!(content_type(html, b"<meta charset=\"iso-8859-1\"><p>x"), "text/html");
        assert_eq!(
            content_type(html, b"<META http-equiv=Content-Type content=\"text/html; charset=iso-8859-1\">"),
            "text/html"
        );
        assert_eq!(
            content_type(html, b"<meta name=viewport content=width=device-width><p>x"),
            "text/html; charset=utf-8"
        );
        // The word elsewhere: a script, a comment, the text.
        assert_eq!(content_type(html, b"<script>var charset = 'x';</script><p>charset"), "text/html; charset=utf-8");
    }

    #[test]
    fn the_file_sent_is_the_one_checked_inside_the_root() {
        let (base, project, site) = site("swapped");
        let css = site.join("css/style.css");
        let reply = serve(&page_url(&css, &project).unwrap(), None, None);
        // Replaced after the check, as by a symlink out of the root.
        std::fs::write(base.join("secret"), "secret").unwrap();
        std::fs::remove_file(&css).unwrap();
        std::os::unix::fs::symlink(base.join("secret"), &css).unwrap();
        assert_eq!(bytes(&reply), b"body{color:red}");
    }

    #[test]
    fn the_server_serves_only_while_a_local_page_shows() {
        let (_base, project, site) = site("gate");
        let page = page_url(&site.join("index.html"), &project).unwrap();
        let css = page.replace("index.html", "css/style.css");
        assert!(gate_allows(Some(&css), None), "a local page is shown");
        for web in [None, Some("about:blank"), Some("https://example.com/"), Some("http://127.0.0.1:5173/")] {
            assert!(!gate_allows(web, None), "{web:?}");
            // A local page being opened, before the main frame is reported there.
            assert!(gate_allows(web, Some(&page)), "{web:?}");
            assert!(!gate_allows(web, Some("https://example.com/")), "{web:?}");
        }
    }

    #[test]
    fn root_relative_links_go_to_the_referring_pages_root() {
        let (_base, project, site) = site("rooted");
        let page = page_url(&site.join("index.html"), &project).unwrap();
        let token = token_of(&page);
        assert_eq!(root_relative("/site/css/style.css", Some(&page)), Some(format!("/{token}/site/css/style.css")));
        assert_eq!(root_relative(&format!("/{token}/site/index.html"), Some(&page)), None, "already under a root");
        assert_eq!(root_relative("/site/css/style.css", Some("http://127.0.0.1:5173/")), None, "from a web page");
        assert_eq!(root_relative("/site/css/style.css", None), None);
    }
}
