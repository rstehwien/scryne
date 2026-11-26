//! The escape sequences a session reads from its raw PTY output: OSC 7501
//! (an agent's status report), OSC 3008 (command boundaries and the working
//! directory) and OSC 7 (the working directory). A [`Scanner`] is fed every
//! read, so a payload split across reads is put back together.
//!
//! Nothing here writes to the PTY or acts on a report: the reader answers
//! [`Event::Query`], and the session decides what the rest mean.

use std::path::PathBuf;

/// The longest OSC payload kept; a longer one is dropped.
pub const MAX_PAYLOAD: usize = 4096;
/// `app` is at most this many bytes.
const MAX_APP: usize = 32;
/// `msg` is cut to this many characters.
const MAX_MSG: usize = 200;

/// The answer to `ESC ] 7501 ; ? ESC \`.
pub const QUERY_REPLY: &[u8] = b"\x1b]7501;?\x1b\\";

/// What a blocked agent waits for (`kind` in a report).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    Permission,
    Input,
    Auth,
}

/// A report's `state`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportState {
    Idle,
    Working,
    Blocked(Blocked),
    Done,
    Error,
    Clear,
}

/// One valid OSC 7501 report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub state: ReportState,
    /// The agent's name, at most 32 bytes.
    pub app: Option<String>,
    /// Tells apart the parts of one agent that report separately; empty
    /// when the report has none.
    pub id: String,
    /// At most 200 characters.
    pub msg: Option<String>,
    pub title: Option<String>,
}

/// How a command ended, from OSC 3008 `end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandExit {
    /// The exit status; `Some(0)` for `exit=success` with no `status`.
    pub code: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `7501;?`: the program asks whether the terminal speaks 7501.
    Query,
    Report(Report),
    CommandStart {
        id: String,
    },
    CommandEnd {
        id: String,
        exit: CommandExit,
    },
    /// The working directory, from this machine.
    Cwd(PathBuf),
}

/// Reads escape sequences out of a byte stream.
pub struct Scanner {
    host: String,
    state: State,
    payload: Vec<u8>,
    overflow: bool,
    /// The id of the command now running, so that the end of the shell's own
    /// context is not taken for the end of a command.
    command: Option<String>,
    /// Once a 3008 `cwd` has come, OSC 7 no longer sets the directory.
    cwd_from_3008: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Esc,
    Osc,
    OscEsc,
    /// A DCS, APC, PM or SOS string, whose content is not scanned.
    Str,
    StrEsc,
}

impl Scanner {
    /// A scanner for a session on the machine called `host`.
    pub fn new(host: &str) -> Self {
        Self {
            host: host.to_string(),
            state: State::Ground,
            payload: Vec::new(),
            overflow: false,
            command: None,
            cwd_from_3008: false,
        }
    }

    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<Event>) {
        for &b in bytes {
            self.state = match self.state {
                State::Ground => Self::ground(b),
                State::Osc => match b {
                    0x07 => self.finish(out),
                    0x1b => State::OscEsc,
                    // CAN and SUB abort a sequence.
                    0x18 | 0x1a => State::Ground,
                    _ => {
                        if self.payload.len() < MAX_PAYLOAD {
                            self.payload.push(b);
                        } else {
                            self.overflow = true;
                        }
                        State::Osc
                    }
                },
                State::OscEsc if b == b'\\' => self.finish(out),
                State::Str => match b {
                    0x1b => State::StrEsc,
                    0x18 | 0x1a => State::Ground,
                    _ => State::Str,
                },
                State::StrEsc if b == b'\\' => State::Ground,
                State::Esc | State::OscEsc | State::StrEsc => self.after_esc(b),
            };
        }
    }

    fn ground(b: u8) -> State {
        if b == 0x1b { State::Esc } else { State::Ground }
    }

    /// The byte after an ESC, whatever state the ESC came in.
    fn after_esc(&mut self, b: u8) -> State {
        match b {
            b']' => {
                self.payload.clear();
                self.overflow = false;
                State::Osc
            }
            b'P' | b'_' | b'^' | b'X' => State::Str,
            0x1b => State::Esc,
            _ => State::Ground,
        }
    }

    fn finish(&mut self, out: &mut Vec<Event>) -> State {
        let payload = std::mem::take(&mut self.payload);
        if !std::mem::take(&mut self.overflow) {
            self.dispatch(&payload, out);
        }
        State::Ground
    }

    fn dispatch(&mut self, payload: &[u8], out: &mut Vec<Event>) {
        let mut parts = payload.splitn(2, |&b| b == b';');
        let (Some(code), Some(rest)) = (parts.next(), parts.next()) else { return };
        match code {
            b"7501" if rest == b"?" => out.push(Event::Query),
            b"7501" => out.extend(std::str::from_utf8(rest).ok().and_then(parse_report).map(Event::Report)),
            b"3008" => self.osc_3008(rest, out),
            b"7" => self.osc_7(rest, out),
            _ => {}
        }
    }

    fn osc_3008(&mut self, rest: &[u8], out: &mut Vec<Event>) {
        let mut start = None;
        let mut end = None;
        let (mut kind, mut host, mut cwd, mut status, mut success) = (None, None, None, None, false);
        for field in rest.split(|&b| b == b';') {
            let Some(eq) = field.iter().position(|&b| b == b'=') else { continue };
            let (key, value) = (&field[..eq], unescape(&field[eq + 1..]));
            match key {
                b"start" => start = Some(value),
                b"end" => end = Some(value),
                b"type" => kind = Some(value),
                b"hostname" => host = Some(value),
                b"cwd" => cwd = Some(value),
                b"status" => status = std::str::from_utf8(&value).ok().and_then(|v| v.parse::<i32>().ok()),
                b"exit" => success = value == b"success",
                _ => {}
            }
        }
        if let Some(id) = start {
            if kind.as_deref() == Some(b"command") {
                let id = String::from_utf8_lossy(&id).into_owned();
                self.command = Some(id.clone());
                out.push(Event::CommandStart { id });
            }
            let local =
                host.as_deref().is_none_or(|host| std::str::from_utf8(host).is_ok_and(|host| self.is_local(host)));
            if let (true, Some(cwd)) = (local, cwd)
                && let Some(path) = directory(&cwd)
            {
                self.cwd_from_3008 = true;
                out.push(Event::Cwd(path));
            }
        } else if let Some(id) = end {
            let id = String::from_utf8_lossy(&id).into_owned();
            if self.command.as_deref() == Some(id.as_str()) {
                self.command = None;
                let code = status.or(success.then_some(0));
                out.push(Event::CommandEnd { id, exit: CommandExit { code } });
            }
        }
    }

    fn osc_7(&mut self, rest: &[u8], out: &mut Vec<Event>) {
        if self.cwd_from_3008 {
            return;
        }
        let Some(url) = rest.strip_prefix(b"file://") else { return };
        let slash = url.iter().position(|&b| b == b'/').unwrap_or(url.len());
        let (host, path) = url.split_at(slash);
        if path.is_empty() || !std::str::from_utf8(host).is_ok_and(|host| self.is_local(host)) {
            return;
        }
        out.extend(directory(&percent_decode(path)).map(Event::Cwd));
    }

    /// Whether `host` names this machine.
    fn is_local(&self, host: &str) -> bool {
        let first = |name: &str| name.split('.').next().unwrap_or_default().to_ascii_lowercase();
        host.is_empty()
            || host.eq_ignore_ascii_case("localhost")
            || host.eq_ignore_ascii_case(&self.host)
            || first(host) == first(&self.host)
    }
}

/// An absolute directory from bytes. One that is not UTF-8 is dropped: the
/// layout keeps the directory as JSON text, which cannot hold it.
fn directory(bytes: &[u8]) -> Option<PathBuf> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = if cfg!(windows) { drive_path(text).unwrap_or(text) } else { text };
    let path = PathBuf::from(text);
    path.is_absolute().then_some(path)
}

/// A file URL's path names a Windows drive as `/C:/Users`: the path is
/// `C:/Users`.
fn drive_path(path: &str) -> Option<&str> {
    let rest = path.strip_prefix('/')?;
    let bytes = rest.as_bytes();
    (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':').then_some(rest)
}

fn parse_report(text: &str) -> Option<Report> {
    let (mut state, mut kind) = (None, None);
    let (mut app, mut id, mut msg, mut title) = (None, String::new(), None, None);
    for pair in text.split(':') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        match key {
            "state" => state = Some(value),
            "kind" => {
                kind = Some(match value {
                    "permission" => Blocked::Permission,
                    "question" => Blocked::Input,
                    "auth" => Blocked::Auth,
                    _ => return None,
                });
            }
            "app" => {
                if value.len() > MAX_APP || value.chars().any(char::is_control) {
                    return None;
                }
                app = Some(value.to_string()).filter(|app| !app.is_empty());
            }
            "id" => {
                if value.chars().any(char::is_control) {
                    return None;
                }
                id = value.to_string();
            }
            "msg" => msg = decode_text(value).ok()?,
            "title" => title = decode_text(value).ok()?,
            _ => {}
        }
    }
    let state = match state? {
        "idle" => ReportState::Idle,
        "working" => ReportState::Working,
        "blocked" => ReportState::Blocked(kind.unwrap_or(Blocked::Input)),
        "done" => ReportState::Done,
        "error" => ReportState::Error,
        "clear" => ReportState::Clear,
        _ => return None,
    };
    let msg = msg.map(|msg: String| msg.chars().take(MAX_MSG).collect());
    Some(Report { state, app, id, msg, title })
}

/// A field that is not base64 text, or has a control character.
struct InvalidText;

/// A base64 field as text, `None` when it is empty.
fn decode_text(value: &str) -> Result<Option<String>, InvalidText> {
    let bytes = base64_decode(value).ok_or(InvalidText)?;
    let text = String::from_utf8(bytes).map_err(|_| InvalidText)?;
    if text.chars().any(char::is_control) {
        return Err(InvalidText);
    }
    Ok(Some(text).filter(|text| !text.is_empty()))
}

/// Standard base64, with or without padding; `None` for anything else.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let digits = text.strip_suffix("==").or_else(|| text.strip_suffix('=')).unwrap_or(text);
    let padded = digits.len() != text.len();
    if (padded && !text.len().is_multiple_of(4)) || digits.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(digits.len() * 3 / 4);
    let (mut bits, mut have) = (0u32, 0);
    for b in digits.bytes() {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push(u8::try_from(bits >> have).expect("eight bits"));
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}

/// OSC 3008 writes `\` and `;` in a value as `\x5c` and `\x3b` (any byte
/// may be written `\xNN`).
fn unescape(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let mut i = 0;
    while i < value.len() {
        let hex = |at: usize| value.get(at).and_then(|b| char::from(*b).to_digit(16));
        if value[i] == b'\\'
            && value.get(i + 1) == Some(&b'x')
            && let (Some(hi), Some(lo)) = (hex(i + 2), hex(i + 3))
        {
            out.push(u8::try_from(hi * 16 + lo).expect("two hex digits make a byte"));
            i += 4;
            continue;
        }
        out.push(value[i]);
        i += 1;
    }
    out
}

fn percent_decode(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let mut i = 0;
    while i < value.len() {
        let hex = |at: usize| value.get(at).and_then(|b| char::from(*b).to_digit(16));
        if value[i] == b'%'
            && let (Some(hi), Some(lo)) = (hex(i + 1), hex(i + 2))
        {
            out.push(u8::try_from(hi * 16 + lo).expect("two hex digits make a byte"));
            i += 3;
            continue;
        }
        out.push(value[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn scan(chunks: &[&[u8]]) -> Vec<Event> {
        let mut scanner = Scanner::new("here");
        let mut out = Vec::new();
        for chunk in chunks {
            scanner.feed(chunk, &mut out);
        }
        out
    }

    fn report(text: &str) -> Option<Report> {
        let events = scan(&[format!("\x1b]7501;{text}\x1b\\").as_bytes()]);
        match events.as_slice() {
            [Event::Report(report)] => Some(report.clone()),
            [] => None,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn b64(text: &str) -> String {
        const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in text.as_bytes().chunks(3) {
            let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
            for i in 0..=chunk.len() {
                out.push(char::from(DIGITS[usize::try_from(n >> (18 - 6 * i) & 63).unwrap()]));
            }
            out.extend(std::iter::repeat_n('=', 3 - chunk.len()));
        }
        out
    }

    #[test]
    fn base64_decodes_with_and_without_padding_and_rejects_the_rest() {
        assert_eq!(base64_decode("aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(base64_decode("aGk").as_deref(), Some(&b"hi"[..]));
        assert_eq!(base64_decode("aGVsbG8h").as_deref(), Some(&b"hello!"[..]));
        assert_eq!(base64_decode("").as_deref(), Some(&b""[..]));
        assert_eq!(base64_decode("a"), None);
        assert_eq!(base64_decode("aG k="), None);
        assert_eq!(base64_decode("aGk=aGk="), None);
        assert_eq!(base64_decode("a-k="), None);
    }

    #[test]
    fn a_report_has_its_state_and_every_key() {
        let r = report(&format!("state=working:app=claude:id=a1:msg={}:title={}", b64("Fixing it"), b64("My task")))
            .unwrap();
        assert_eq!(
            r,
            Report {
                state: ReportState::Working,
                app: Some("claude".into()),
                id: "a1".into(),
                msg: Some("Fixing it".into()),
                title: Some("My task".into()),
            }
        );
        let r = report("state=idle").unwrap();
        assert_eq!((r.id.as_str(), r.app, r.msg, r.title), ("", None, None, None));
    }

    #[test]
    fn every_state_is_read_and_blocked_has_its_kind() {
        let state = |text: &str| report(text).map(|r| r.state);
        assert_eq!(state("state=idle"), Some(ReportState::Idle));
        assert_eq!(state("state=working"), Some(ReportState::Working));
        assert_eq!(state("state=done"), Some(ReportState::Done));
        assert_eq!(state("state=error"), Some(ReportState::Error));
        assert_eq!(state("state=clear"), Some(ReportState::Clear));
        assert_eq!(state("state=blocked"), Some(ReportState::Blocked(Blocked::Input)));
        assert_eq!(state("state=blocked:kind=question"), Some(ReportState::Blocked(Blocked::Input)));
        assert_eq!(state("state=blocked:kind=permission"), Some(ReportState::Blocked(Blocked::Permission)));
        assert_eq!(state("kind=auth:state=blocked"), Some(ReportState::Blocked(Blocked::Auth)));
        // A `kind` means nothing to another state, but must still be valid.
        assert_eq!(state("state=working:kind=auth"), Some(ReportState::Working));
        assert_eq!(state("state=working:kind=bogus"), None);
    }

    #[test]
    fn a_report_without_a_state_or_with_a_bad_value_is_dropped() {
        assert_eq!(report("app=claude"), None);
        assert_eq!(report("state="), None);
        assert_eq!(report("state=sleeping"), None);
        assert_eq!(report("state=idle:app=this-name-is-longer-than-thirty-two-bytes"), None);
        assert_eq!(report("state=idle:msg=not*base64"), None);
        assert_eq!(report("state=idle:title=not*base64"), None);
        // Valid base64 that is not UTF-8.
        assert_eq!(report("state=idle:msg=/w=="), None);
        // 32 bytes is allowed.
        assert!(report(&format!("state=idle:app={}", "a".repeat(32))).is_some());
    }

    #[test]
    fn a_control_character_in_decoded_text_drops_the_report() {
        assert_eq!(report(&format!("state=idle:msg={}", b64("bad\x07news"))), None);
        assert_eq!(report(&format!("state=idle:title={}", b64("line\nbreak"))), None);
        assert_eq!(report(&format!("state=idle:msg={}", b64("tab\there"))), None);
        assert_eq!(report(&format!("state=idle:msg={}", b64("esc\x1b[31m"))), None);
    }

    #[test]
    fn msg_is_cut_to_200_characters() {
        let long = "é".repeat(250);
        let r = report(&format!("state=idle:msg={}", b64(&long))).unwrap();
        assert_eq!(r.msg.unwrap().chars().count(), 200);
        let exact = "x".repeat(200);
        let r = report(&format!("state=idle:msg={}", b64(&exact))).unwrap();
        assert_eq!(r.msg.unwrap(), exact);
    }

    #[test]
    fn unknown_keys_and_pairs_without_a_value_are_ignored() {
        let r = report("state=done:future=1:flag:app=pi").unwrap();
        assert_eq!((r.state, r.app.as_deref()), (ReportState::Done, Some("pi")));
    }

    #[test]
    fn a_payload_split_across_reads_is_put_back_together() {
        let events = scan(&[b"text\x1b]75", b"01;state=wor", b"king:app=pi\x1b", b"\\more"]);
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], Event::Report(r) if r.state == ReportState::Working));
        // Split inside the introducer and at every byte.
        let all = b"\x1b]7501;state=done\x07";
        let bytes: Vec<&[u8]> = all.chunks(1).collect();
        assert!(matches!(scan(&bytes).as_slice(), [Event::Report(r)] if r.state == ReportState::Done));
    }

    #[test]
    fn bel_ends_a_payload_like_st() {
        assert!(matches!(scan(&[b"\x1b]7501;state=idle\x07"]).as_slice(), [Event::Report(_)]));
    }

    #[test]
    fn a_payload_over_4_kib_is_dropped_and_the_next_one_still_reads() {
        let with_id = |bytes: usize| {
            let prefix = "7501;state=idle:id=";
            format!("\x1b]{prefix}{}\x1b\\", "i".repeat(bytes - prefix.len()))
        };
        let (fits, long) = (with_id(MAX_PAYLOAD), with_id(MAX_PAYLOAD + 1));
        assert_eq!(scan(&[fits.as_bytes()]).len(), 1, "exactly 4 KiB is kept");
        let next: &[u8] = b"\x1b]7501;state=done\x1b\\";
        let events = scan(&[long.as_bytes(), next]);
        assert!(matches!(events.as_slice(), [Event::Report(r)] if r.state == ReportState::Done), "{events:?}");
        // The same, with the long payload arriving in small reads.
        let chunks: Vec<&[u8]> = long.as_bytes().chunks(100).chain([next]).collect();
        assert!(matches!(scan(&chunks).as_slice(), [Event::Report(r)] if r.state == ReportState::Done));
    }

    #[test]
    fn the_query_is_seen_and_the_reply_is_fixed() {
        assert_eq!(scan(&[b"\x1b]7501;?\x1b\\"]), vec![Event::Query]);
        assert_eq!(scan(&[b"\x1b]7501;?\x07"]), vec![Event::Query]);
        assert_eq!(QUERY_REPLY, b"\x1b]7501;?\x1b\\");
        // Not the query: a report whose first pair is `?`.
        assert_eq!(scan(&[b"\x1b]7501;?x\x1b\\"]), vec![]);
    }

    #[test]
    fn other_escape_sequences_pass_without_events() {
        let events = scan(&[b"\x1b[31mred\x1b[0m\x1b]0;a title\x07\x1b]11;?\x1b\\\x1b(B"]);
        assert_eq!(events, vec![]);
        // A DCS or APC string's content is not scanned, and its end is.
        let events = scan(&[b"\x1bPq7501;state=error\x07;\x1b\\\x1b_G;state=idle\x1b\\\x1b]7501;state=done\x07"]);
        assert!(matches!(events.as_slice(), [Event::Report(r)] if r.state == ReportState::Done), "{events:?}");
        // An aborted OSC does not swallow the next one.
        let events = scan(&[b"\x1b]7501;state=wor\x1b]7501;state=done\x07"]);
        assert!(matches!(events.as_slice(), [Event::Report(r)] if r.state == ReportState::Done), "{events:?}");
    }

    #[test]
    fn command_boundaries_come_from_3008_commands_only() {
        let events = scan(&[
            b"\x1b]3008;start=shell1;type=shell;user=me\x1b\\",
            b"\x1b]3008;start=c1;type=command;cwd=/w\x1b\\",
            b"\x1b]3008;end=c1;exit=failure;status=2\x1b\\",
            b"\x1b]3008;start=c2;type=command\x1b\\",
            b"\x1b]3008;end=c2;exit=success\x1b\\",
            b"\x1b]3008;start=c3;type=command\x1b\\",
            b"\x1b]3008;end=c3;exit=failure;status=130;signal=SIGINT\x1b\\",
            b"\x1b]3008;end=shell1;exit=success\x1b\\",
        ]);
        let ends: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::CommandEnd { id, exit } => Some((id.as_str(), exit.code)),
                _ => None,
            })
            .collect();
        let starts: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                Event::CommandStart { id } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(starts, ["c1", "c2", "c3"]);
        assert_eq!(ends, [("c1", Some(2)), ("c2", Some(0)), ("c3", Some(130))]);
    }

    #[test]
    fn a_3008_end_with_no_status_but_failure_has_no_code() {
        let events = scan(&[b"\x1b]3008;start=c;type=command\x1b\\\x1b]3008;end=c;exit=crash\x1b\\"]);
        assert_eq!(events.last(), Some(&Event::CommandEnd { id: "c".into(), exit: CommandExit { code: None } }));
    }

    fn cwds(events: Vec<Event>) -> Vec<PathBuf> {
        events
            .into_iter()
            .filter_map(|e| match e {
                Event::Cwd(path) => Some(path),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_file_url_names_a_windows_drive_after_its_slash() {
        assert_eq!(drive_path("/C:/Users/me"), Some("C:/Users/me"));
        assert_eq!(drive_path("/d:"), Some("d:"));
        assert_eq!(drive_path("/home/me"), None);
        assert_eq!(drive_path("C:/Users"), None);
        assert_eq!(drive_path("/1:/x"), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_cwds_from_osc_7_and_3008() {
        let events = scan(&[b"\x1b]7;file://localhost/C:/Users/me%20x\x07"]);
        assert_eq!(cwds(events), [PathBuf::from(r"C:\Users\me x")]);
        let events = scan(&[b"\x1b]3008;start=s;type=shell;cwd=C:\\x5cUsers\\x5cme\x1b\\"]);
        assert_eq!(cwds(events), [PathBuf::from(r"C:\Users\me")]);
        assert_eq!(cwds(scan(&[b"\x1b]7;file://localhost/home/me\x07"])), Vec::<PathBuf>::new(), "no drive");
    }

    // Unix paths: not absolute on Windows.
    #[cfg(unix)]
    #[test]
    fn a_3008_cwd_is_read_with_its_escapes() {
        let events = scan(&[b"\x1b]3008;start=c;type=command;hostname=here;cwd=/a b/c\\x3bd\\x5ce\x1b\\"]);
        assert_eq!(cwds(events), [PathBuf::from("/a b/c;d\\e")]);
        // A `start` of the shell carries the cwd too.
        let events = scan(&[b"\x1b]3008;start=s;type=shell;cwd=/home/me\x1b\\"]);
        assert_eq!(cwds(events), [PathBuf::from("/home/me")]);
    }

    // Unix paths: not absolute on Windows.
    #[cfg(unix)]
    #[test]
    fn osc_7_gives_the_cwd_decoded_and_3008_wins_once_seen() {
        let events = scan(&[b"\x1b]7;file://here/home/me/my%20dir\x07"]);
        assert_eq!(cwds(events), [PathBuf::from("/home/me/my dir")]);
        let events = scan(&[b"\x1b]7;file:///tmp\x07\x1b]7;file://localhost/var\x07\x1b]7;file://HERE/opt\x07"]);
        assert_eq!(cwds(events), ["/tmp", "/var", "/opt"].map(PathBuf::from));
        // After a 3008 cwd, OSC 7 is ignored.
        let events = scan(&[b"\x1b]3008;start=s;type=shell;cwd=/a\x1b\\\x1b]7;file://here/b\x07\x1b]3008;start=c;type=command;cwd=/c\x1b\\"]);
        assert_eq!(cwds(events), ["/a", "/c"].map(PathBuf::from));
    }

    // Unix paths: not absolute on Windows.
    #[cfg(unix)]
    #[test]
    fn a_directory_that_is_not_utf8_is_ignored() {
        // The layout is JSON, which cannot hold it.
        assert_eq!(cwds(scan(&[b"\x1b]3008;start=c;type=command;cwd=/tmp/caf\xe9\x1b\\"])), Vec::<PathBuf>::new());
        assert_eq!(
            cwds(scan(&[b"\x1b]3008;start=c;type=command;cwd=/tmp/caf\\xe9\x1b\\"])),
            Vec::<PathBuf>::new(),
            "escaped"
        );
        assert_eq!(cwds(scan(&[b"\x1b]7;file://here/tmp/caf%E9\x07"])), Vec::<PathBuf>::new());
        // It does not shut out the next, valid one.
        let events = scan(&[b"\x1b]7;file://here/tmp/caf%E9\x07\x1b]7;file://here/tmp/cafe%CC%81\x07"]);
        assert_eq!(cwds(events), [PathBuf::from("/tmp/cafe\u{301}")]);
    }

    // Unix paths: not absolute on Windows.
    #[cfg(unix)]
    #[test]
    fn a_cwd_from_another_host_is_ignored() {
        assert_eq!(cwds(scan(&[b"\x1b]7;file://other.example/home/x\x07"])), Vec::<PathBuf>::new());
        let events = scan(&[b"\x1b]3008;start=c;type=command;hostname=other;cwd=/remote\x1b\\"]);
        assert_eq!(cwds(events), Vec::<PathBuf>::new());
        // A remote 3008 cwd does not shut out the local OSC 7.
        let events =
            scan(&[b"\x1b]3008;start=c;type=command;hostname=other;cwd=/remote\x1b\\\x1b]7;file://here/local\x07"]);
        assert_eq!(cwds(events), [PathBuf::from("/local")]);
        // Not a file URL, a relative path, or no path at all.
        assert_eq!(
            cwds(scan(&[
                b"\x1b]7;http://here/x\x07\x1b]7;file://here\x07\x1b]3008;start=c;type=command;cwd=rel\x1b\\"
            ])),
            Vec::<PathBuf>::new()
        );
    }
}
