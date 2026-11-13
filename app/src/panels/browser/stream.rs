//! Scryne's loopback server for local pages (spec 009 R3.3–R3.6, R4.1–R4.2):
//! saved HTML, the files it links to, and the player pages of video and
//! audio with their media. Plain HTTP because `WebKitGTK`'s media player
//! reads only http(s) and blob URLs: a custom scheme never reaches it, so a
//! page's own `<video>` would not play.
//!
//! The server listens on 127.0.0.1 only, on a port chosen per run. A
//! request must name this server in its `Host` (a DNS-rebinding page
//! names its own) and a root's random token in its path; what it may read
//! is [`super::local`]'s to decide again on every request. Files stream
//! from the disk in byte ranges, a chunk at a time, so memory stays bounded
//! whatever the file's size and nothing keeps a file open between requests.
//! Replies carry no CORS headers, so a web page cannot read them, and a
//! page's address (with its token) never goes to another origin as a referrer.

use std::fmt::Write as _;
use std::{
    io::{self, Read as _, Seek as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::Mutex,
};

use super::{
    engine::PageEvent,
    local::{self, Body, Denied},
};

/// The server's port once it runs.
static PORT: Mutex<Option<u16>> = Mutex::new(None);

/// Where refusals are reported: the browser page's events.
static REPORT: Mutex<Option<async_channel::Sender<PageEvent>>> = Mutex::new(None);

/// Report each later refusal of a file Scryne opened to `events` (the
/// browser page's), or to nothing.
pub fn report_to(events: Option<async_channel::Sender<PageEvent>>) {
    *REPORT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = events;
}

/// The server's port, if it runs.
pub fn running_port() -> Option<u16> {
    *PORT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// `http://127.0.0.1:PORT`, starting the server the first time.
pub fn origin() -> io::Result<String> {
    let mut port = PORT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(port) = *port {
        return Ok(format!("http://127.0.0.1:{port}"));
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let bound = listener.local_addr()?.port();
    std::thread::Builder::new().name("scryne-pages".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            // One thread per connection: WebKit opens a few at a time.
            _ = std::thread::Builder::new().name("scryne-pages-reply".into()).spawn(move || _ = reply(stream, bound));
        }
    })?;
    *port = Some(bound);
    Ok(format!("http://127.0.0.1:{bound}"))
}

/// The most a request head may be.
const MAX_HEAD: usize = 16 << 10;

/// A request's head: method, target and the headers the server reads.
#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    method: String,
    target: String,
    host: Option<String>,
    range: Option<String>,
    origin: Option<String>,
    referer: Option<String>,
}

fn parse(head: &str) -> Request {
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or_default().split(' ');
    let mut request = Request {
        method: first.next().unwrap_or_default().to_string(),
        target: first.next().unwrap_or_default().to_string(),
        ..Request::default()
    };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { continue };
        let value = Some(value.trim().to_string());
        match name.trim().to_ascii_lowercase().as_str() {
            "host" => request.host = value,
            "range" => request.range = value,
            "origin" => request.origin = value,
            "referer" => request.referer = value,
            _ => {}
        }
    }
    request
}

/// Whether `host` (a request's `Host`) names this server on `port`.
fn own_host(host: Option<&str>, port: u16) -> bool {
    host == Some(format!("127.0.0.1:{port}").as_str())
}

/// Answer one request on `stream`, then close it.
fn reply(mut stream: TcpStream, port: u16) -> io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf)?;
        if n == 0 || head.len() > MAX_HEAD {
            return Ok(());
        }
        head.extend_from_slice(&buf[..n]);
    }
    let request = parse(&String::from_utf8_lossy(&head));
    if !own_host(request.host.as_deref(), port) {
        return status(&mut stream, 403, "Forbidden");
    }
    if request.method != "GET" && request.method != "HEAD" {
        return status(&mut stream, 405, "Method Not Allowed");
    }
    if !request.target.starts_with('/') {
        return status(&mut stream, 400, "Bad Request");
    }
    if let Some(location) = local::root_relative(&request.target, request.referer.as_deref()) {
        return write!(
            stream,
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
    }
    let url = format!("http://127.0.0.1:{port}{}", request.target);
    let from = request.origin.as_deref().or(request.referer.as_deref());
    let reply = local::serve(&url, request.range.as_deref(), from);
    if let Some(denied) = &reply.denied
        && !matches!(denied, Denied::Unknown(_))
    {
        let events = REPORT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        if let Some(events) = events {
            _ = events.try_send(PageEvent::NotLoaded { url: url.clone(), message: denied.message() });
        }
    }
    let len = match &reply.body {
        Body::Bytes(bytes) => bytes.len() as u64,
        Body::File { len, .. } => *len,
    };
    let mut head = format!("HTTP/1.1 {} {}\r\n", reply.status, reason(reply.status));
    for (name, value) in &reply.headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    let _ = write!(head, "Content-Length: {len}\r\nReferrer-Policy: same-origin\r\nConnection: close\r\n\r\n");
    stream.write_all(head.as_bytes())?;
    if request.method == "GET" {
        match reply.body {
            Body::Bytes(bytes) => stream.write_all(&bytes)?,
            Body::File { file: mut source, start, len } => {
                source.seek(io::SeekFrom::Start(start))?;
                // Copied a chunk at a time: memory stays bounded (R4.2).
                io::copy(&mut source.take(len), &mut stream)?;
            }
        }
    }
    stream.flush()
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        206 => "Partial Content",
        403 => "Forbidden",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        _ => "Error",
    }
}

fn status(stream: &mut TcpStream, code: u16, text: &str) -> io::Result<()> {
    write!(stream, "HTTP/1.1 {code} {text}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use super::{Request, own_host, parse};
    use crate::panels::browser::local::{self, page_url};
    use std::{
        io::{Read as _, Write as _},
        net::TcpStream,
        path::PathBuf,
    };

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scryne-stream-test-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    /// The status, headers (lower-cased names) and body of `method` on
    /// `url`, with the `Host` it names unless `extra` gives one.
    fn get(url: &str, method: &str, extra: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_at(rest.find('/').unwrap());
        let mut stream = TcpStream::connect(host).unwrap();
        let host_line =
            if extra.to_ascii_lowercase().contains("host:") { String::new() } else { format!("Host: {host}\r\n") };
        write!(stream, "{method} {path} HTTP/1.1\r\n{host_line}{extra}\r\n").unwrap();
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).unwrap();
        let split = reply.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&reply[..split]).to_string();
        let mut lines = head.lines();
        let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect();
        (status, headers, reply[split + 4..].to_vec())
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    #[test]
    fn requests_are_read_from_their_head() {
        let request = parse(
            "GET /t/a.css?v=1 HTTP/1.1\r\nHost: 127.0.0.1:9\r\nrange: bytes=0-1\r\nOrigin: null\r\nReferer: http://x/\r\n\r\n",
        );
        assert_eq!(
            request,
            Request {
                method: "GET".into(),
                target: "/t/a.css?v=1".into(),
                host: Some("127.0.0.1:9".into()),
                range: Some("bytes=0-1".into()),
                origin: Some("null".into()),
                referer: Some("http://x/".into()),
            }
        );
        assert!(own_host(Some("127.0.0.1:9"), 9));
        for host in [None, Some("localhost:9"), Some("evil.example:9"), Some("127.0.0.1:10"), Some("127.0.0.1")] {
            assert!(!own_host(host, 9), "{host:?}");
        }
    }

    #[test]
    fn a_file_streams_whole_or_in_ranges_on_loopback_only() {
        let dir = temp_dir("ranges");
        let file = dir.join("clip one.mp4");
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let url = page_url(&file, &dir).unwrap();
        assert!(url.starts_with("http://127.0.0.1:") && url.ends_with("/clip%20one.mp4"), "{url}");
        local::showing(Some(&url));

        let (status, headers, body) = get(&url, "GET", "");
        assert_eq!((status, body.len()), (200, bytes.len()));
        assert_eq!(body, bytes);
        assert_eq!(header(&headers, "content-type"), Some("video/mp4"));
        assert_eq!(header(&headers, "accept-ranges"), Some("bytes"));
        assert_eq!(header(&headers, "cache-control"), Some("no-store"));
        assert_eq!(header(&headers, "referrer-policy"), Some("same-origin"));
        assert_eq!(header(&headers, "access-control-allow-origin"), None);

        let (status, headers, body) = get(&url, "GET", "Range: bytes=1000-1999\r\n");
        assert_eq!((status, body.as_slice()), (206, &bytes[1000..2000]));
        assert_eq!(header(&headers, "content-range"), Some("bytes 1000-1999/200000"));
        assert_eq!(header(&headers, "content-length"), Some("1000"));
        let (status, _, body) = get(&url, "GET", "Range: bytes=199990-\r\n");
        assert_eq!((status, body.as_slice()), (206, &bytes[199_990..]));
        let (status, headers, body) = get(&url, "HEAD", "");
        assert_eq!((status, body.len(), header(&headers, "content-length")), (200, 0, Some("200000")));
        assert_eq!(get(&url, "GET", "Range: bytes=300000-\r\n").0, 416);
        assert_eq!(get(&url, "POST", "").0, 405);
    }

    #[test]
    fn another_host_another_origin_or_an_unknown_token_gets_nothing() {
        let dir = temp_dir("refused");
        let (project, outside) = (dir.join("project"), dir.join("outside"));
        std::fs::create_dir_all(project.join("css")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(project.join("index.html"), "<p>page").unwrap();
        std::fs::write(project.join("css/a.css"), "p{}").unwrap();
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();
        let url = page_url(&project.join("index.html"), &project).unwrap();
        local::showing(Some(&url));
        let origin = format!("http://127.0.0.1:{}", super::running_port().unwrap());
        assert_eq!(get(&url, "GET", "").2, b"<p>page");
        // DNS rebinding: a page of another name reaching this port.
        for host in ["Host: evil.example\r\n", "Host: localhost\r\n", "Host: 127.0.0.1\r\n"] {
            let (status, _, body) = get(&url, "GET", host);
            assert_eq!(status, 403, "{host}");
            assert!(body.is_empty(), "{body:?}");
        }
        // A web page's request, by its origin or referrer.
        for from in
            ["Origin: http://127.0.0.1:5173\r\n", "Referer: https://example.com/\r\n", "Origin: http://localhost:1\r\n"]
        {
            let (status, _, body) = get(&url, "GET", from);
            assert_eq!(status, 403, "{from}");
            assert!(!String::from_utf8_lossy(&body).contains("<p>page"));
        }
        // A guessed token, a bare path, a climb out of the token.
        assert_eq!(get(&format!("{origin}/0123456789abcdef0123456789abcdef/index.html"), "GET", "").0, 404);
        assert_eq!(get(&format!("{origin}/"), "GET", "").0, 404);
        assert_eq!(get(&format!("{origin}/../outside/secret.txt"), "GET", "").0, 404);
        // A root-relative link from a local page goes to that page's root.
        let (status, headers, _) = get(&format!("{origin}/css/a.css"), "GET", &format!("Referer: {url}\r\n"));
        let token = url.split('/').nth(3).unwrap();
        assert_eq!((status, header(&headers, "location")), (307, Some(format!("/{token}/css/a.css").as_str())));
        assert_eq!(get(&format!("{origin}/css/a.css"), "GET", "Referer: http://127.0.0.1:5173/\r\n").0, 404);
    }
}
