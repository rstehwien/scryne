//! Local video and audio for the player page (spec 009 R4.1–R4.2), over
//! loopback HTTP. WebKitGTK's media player reads only http(s) and blob
//! URLs through WebKit; a custom scheme such as [`super::local`]'s never
//! reaches it, so the player's media cannot come from there.
//!
//! The server listens on 127.0.0.1 only and serves exactly the files a
//! player page was made for, each under its own random token: nothing
//! else, no listing, no paths. Every request checks the file again (the
//! canonical path must stay inside the access root it was opened from)
//! and streams the asked byte range from the disk in small chunks, so
//! memory stays bounded whatever the file's size and nothing keeps the
//! file open between requests. Replies carry no CORS headers, so a web
//! page cannot read them.

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use std::{
    io::{self, Read as _, Write as _},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The files served, with their tokens and access roots.
static FILES: Mutex<Vec<Served>> = Mutex::new(Vec::new());

struct Served {
    token: String,
    file: PathBuf,
    root: PathBuf,
}

/// The URL the player page links `file` with, `file` and `root` both
/// canonical: the server starts the first time it is needed.
pub fn media_url(file: &Path, root: &Path) -> io::Result<String> {
    if !file.starts_with(root) {
        return Err(io::Error::other(format!("{} is outside {}", file.display(), root.display())));
    }
    let port = port()?;
    let token = {
        let mut files = FILES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match files.iter().find(|served| served.file == file && served.root == root) {
            Some(served) => served.token.clone(),
            None => {
                let token = uuid::Uuid::new_v4().simple().to_string();
                files.push(Served { token: token.clone(), file: file.to_path_buf(), root: root.to_path_buf() });
                token
            }
        }
    };
    let name = file.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    Ok(format!("http://127.0.0.1:{port}/{token}/{}", utf8_percent_encode(&name, NAME)))
}

/// What a file name escapes in the URL.
const NAME: &AsciiSet = &CONTROLS.add(b' ').add(b'"').add(b'#').add(b'%').add(b'/').add(b'<').add(b'>').add(b'?').add(b'`').add(b'\\').add(b'&');

/// The server's port, starting it the first time.
fn port() -> io::Result<u16> {
    static PORT: Mutex<Option<u16>> = Mutex::new(None);
    let mut port = PORT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(port) = *port {
        return Ok(port);
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let bound = listener.local_addr()?.port();
    std::thread::Builder::new().name("scryne-media".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            // One thread per connection: WebKit opens a few at a time.
            _ = std::thread::Builder::new().name("scryne-media-reply".into()).spawn(move || _ = reply(stream));
        }
    })?;
    *port = Some(bound);
    Ok(bound)
}

/// The most a request head may be.
const MAX_HEAD: usize = 16 << 10;

/// Answer one request on `stream`, then close it.
fn reply(mut stream: TcpStream) -> io::Result<()> {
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
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.lines();
    let mut request = lines.next().unwrap_or_default().split(' ');
    let (method, target) = (request.next().unwrap_or_default(), request.next().unwrap_or_default());
    let range = lines.find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim().eq_ignore_ascii_case("range").then(|| value.trim().to_string())
    });
    if method != "GET" && method != "HEAD" {
        return status(&mut stream, 405, "Method Not Allowed");
    }
    let token = target.trim_start_matches('/').split('/').next().unwrap_or_default();
    let served = {
        let files = FILES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        files.iter().find(|served| served.token == token).map(|served| (served.file.clone(), served.root.clone()))
    };
    let Some((file, root)) = served else { return status(&mut stream, 404, "Not Found") };
    // Checked again on every request (R3.4): moved out of the root by a
    // symlink is refused, deleted is missing.
    let canonical = match file.canonicalize() {
        Ok(canonical) if canonical.starts_with(&root) => canonical,
        Ok(_) => return status(&mut stream, 403, "Forbidden"),
        Err(_) => return status(&mut stream, 404, "Not Found"),
    };
    let Ok(mut source) = std::fs::File::open(&canonical) else { return status(&mut stream, 403, "Forbidden") };
    let len = source.metadata()?.len();
    let (code, start, end) = match range.as_deref().map(|range| super::local::byte_range(range, len)) {
        None => (200, 0, len),
        Some(Some((start, end))) => (206, start, end),
        Some(None) => {
            return write!(stream, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    };
    let mut head = format!(
        "HTTP/1.1 {code} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\nConnection: close\r\n",
        if code == 206 { "Partial Content" } else { "OK" },
        super::local::content_type(&canonical, &[]),
        end - start,
    );
    if code == 206 {
        head.push_str(&format!("Content-Range: bytes {start}-{}/{len}\r\n", end - 1));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if method == "GET" {
        use std::io::Seek as _;
        source.seek(io::SeekFrom::Start(start))?;
        // Copied a chunk at a time: memory stays bounded (R4.2).
        io::copy(&mut source.take(end - start), &mut stream)?;
    }
    stream.flush()
}

fn status(stream: &mut TcpStream, code: u16, text: &str) -> io::Result<()> {
    write!(stream, "HTTP/1.1 {code} {text}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use super::media_url;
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

    /// The status, headers (lower-cased names) and body of `request` for `url`.
    fn get(url: &str, method: &str, extra: &str) -> (u16, Vec<(String, String)>, Vec<u8>) {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_at(rest.find('/').unwrap());
        let mut stream = TcpStream::connect(host).unwrap();
        write!(stream, "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n").unwrap();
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
    fn a_file_streams_whole_or_in_ranges_on_loopback_only() {
        let dir = temp_dir("ranges");
        let file = dir.join("clip one.mp4");
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let url = media_url(&file, &dir).unwrap();
        assert!(url.starts_with("http://127.0.0.1:") && url.ends_with("/clip%20one.mp4"), "{url}");
        assert_eq!(media_url(&file, &dir).unwrap(), url, "one token per file");

        let (status, headers, body) = get(&url, "GET", "");
        assert_eq!((status, body.len()), (200, bytes.len()));
        assert_eq!(body, bytes);
        assert_eq!(header(&headers, "content-type"), Some("video/mp4"));
        assert_eq!(header(&headers, "accept-ranges"), Some("bytes"));
        assert_eq!(header(&headers, "cache-control"), Some("no-store"));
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
    fn only_registered_files_inside_their_root_are_served() {
        let dir = temp_dir("refused");
        let (project, outside) = (dir.join("project"), dir.join("outside"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(project.join("a.wav"), b"RIFF inside").unwrap();
        std::fs::write(project.join("other.wav"), b"RIFF other").unwrap();
        std::fs::write(outside.join("secret.wav"), b"secret").unwrap();
        let url = media_url(&project.join("a.wav"), &project).unwrap();
        let base = &url[..url.rfind('/').unwrap()];
        let host = &base[..base.rfind('/').unwrap()];
        // Another name under the same token, a guessed token, a bare path.
        assert_eq!(get(&format!("{base}/other.wav"), "GET", "").2, b"RIFF inside", "the token names the file");
        assert_eq!(get(&format!("{host}/0123456789abcdef0123456789abcdef/a.wav"), "GET", "").0, 404);
        assert_eq!(get(&format!("{host}/"), "GET", "").0, 404);
        assert_eq!(get(&format!("{host}/../outside/secret.wav"), "GET", "").0, 404);
        // A file outside its root is not given a URL.
        assert!(media_url(&outside.join("secret.wav"), &project).is_err());
        // Deleted: missing. Replaced by a symlink out of the root: refused.
        std::fs::remove_file(project.join("a.wav")).unwrap();
        assert_eq!(get(&url, "GET", "").0, 404);
        std::os::unix::fs::symlink(outside.join("secret.wav"), project.join("a.wav")).unwrap();
        let (status, _, body) = get(&url, "GET", "");
        assert_eq!(status, 403);
        assert!(!String::from_utf8_lossy(&body).contains("secret"));
    }
}
