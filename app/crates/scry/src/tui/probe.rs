//! The startup query: what the terminal can draw and which keys it can
//! report, asked once before the event loop reads any input (spec 022,
//! Terminal checks 1).
//!
//! One deadline covers both questions (022 questions 03, 1). The graphics
//! query runs first, through ratatui-image, which writes its own query and
//! drops every reply it does not know. Right after it, this module writes
//! the kitty keyboard protocol's flags query (`CSI ? u`) with a primary
//! Device Attributes request (`CSI c`), which every terminal answers, and
//! reads standard input in raw mode until the Device Attributes reply,
//! within what is left of the same second. A `CSI ? flags u` before it
//! means the protocol is there. A terminal that answers nothing is waited
//! for once, not twice. With images off the keyboard query has the whole
//! second.
//!
//! Standard input is read one byte at a time, so nothing after the Device
//! Attributes reply is taken from the input thread. A key typed while the
//! query waits is read with the replies and dropped.
//!
//! Windows asks nothing about the keyboard (022 questions 03, 2): its
//! console reports Ctrl+Shift+letter apart already, and crossterm reads it
//! through the console API, not escape sequences.

use std::time::{Duration, Instant};

use ratatui_image::picker::Picker;

/// The longest the startup query waits for the terminal, both questions
/// together.
pub const DEADLINE: Duration = Duration::from_secs(1);

/// Whether the terminal reports keys in the kitty keyboard protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// It answered the flags query.
    Present,
    /// It answered Device Attributes without the flags, or nothing in time.
    Missing,
    /// Nothing was asked: on Windows, or before the query runs.
    NotAsked,
}

/// What the startup query found.
pub struct Probed {
    /// The graphics, when images are on; `None` when they are off.
    pub graphics: Option<Picker>,
    pub keyboard: Keyboard,
}

/// Asks the terminal, in raw mode on standard input and output: about
/// graphics when `graphics` is true, then about the keyboard.
pub fn probe(graphics: bool) -> Probed {
    asked(Instant::now(), graphics.then_some(detect_graphics), keyboard)
}

/// The startup query's order: `graphics`, when given, then `keyboard`,
/// both within one [`DEADLINE`] from `start`.
fn asked(
    start: Instant,
    graphics: Option<impl FnOnce() -> Picker>,
    keyboard: impl FnOnce(Instant) -> Keyboard,
) -> Probed {
    let deadline = start + DEADLINE;
    let graphics = graphics.map(|detect| detect());
    Probed { graphics, keyboard: keyboard(deadline) }
}

/// The terminal's graphics: Kitty, Sixel or iTerm2 when it answers the
/// query, else half blocks.
fn detect_graphics() -> Picker {
    let timeout_ms = i32::try_from(DEADLINE.as_millis()).unwrap_or(i32::MAX);
    let options = ratatui_image::picker::cap_parser::QueryStdioOptions {
        timeout_ms,
        ..ratatui_image::picker::cap_parser::QueryStdioOptions::default()
    };
    Picker::from_query_stdio_with_options(options).unwrap_or_else(|_| Picker::halfblocks())
}

/// The test seam `SCRY_TEST_KEYBOARD`: `present` or `missing` stands in
/// for the terminal's reply, so a test's terminal (a daemon's, which
/// answers no keyboard query) can play one that has the protocol. Any
/// other value, or none, asks the terminal. Windows ignores it, as it asks
/// nothing.
#[cfg(not(windows))]
fn seam() -> Option<Keyboard> {
    match std::env::var("SCRY_TEST_KEYBOARD").ok()?.as_str() {
        "present" => Some(Keyboard::Present),
        "missing" => Some(Keyboard::Missing),
        _ => None,
    }
}

#[cfg(windows)]
fn keyboard(_deadline: Instant) -> Keyboard {
    Keyboard::NotAsked
}

#[cfg(not(windows))]
fn keyboard(deadline: Instant) -> Keyboard {
    if let Some(keyboard) = seam() {
        return keyboard;
    }
    if deadline.saturating_duration_since(Instant::now()).is_zero() || !stdin::ask() {
        return Keyboard::Missing;
    }
    replies(deadline, stdin::next)
}

/// The flags query and the Device Attributes request, written together.
pub const QUERY: &[u8] = b"\x1b[?u\x1b[c";

/// Reads with `next` until the replies end or `deadline` passes. `next`
/// waits up to the time it is given and returns what arrived, or `None`
/// when nothing did or reading failed.
pub fn replies(deadline: Instant, mut next: impl FnMut(Duration) -> Option<Vec<u8>>) -> Keyboard {
    let mut read = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Keyboard::Missing;
        }
        let Some(bytes) = next(left) else { return Keyboard::Missing };
        read.extend_from_slice(&bytes);
        if let Some(keyboard) = keyboard_in(&read) {
            return keyboard;
        }
    }
}

/// What the replies read so far say: `Present` or `Missing` once a Device
/// Attributes reply (`CSI ? … c`) ends them, by whether a flags reply
/// (`CSI ? … u`) came before it; `None` while it has not arrived. Other
/// replies and stray bytes are skipped.
pub fn keyboard_in(replies: &[u8]) -> Option<Keyboard> {
    let mut flags = false;
    let mut rest = replies;
    while let Some(start) = rest.iter().position(|&byte| byte == 0x1b) {
        let after = &rest[start + 1..];
        let (&introducer, body) = after.split_first()?;
        if introducer != b'[' {
            rest = after;
            continue;
        }
        // Parameters and intermediates, then the final byte.
        let end = body.iter().position(|byte| (0x40..=0x7e).contains(byte))?;
        let (parameters, last) = (&body[..end], body[end]);
        if parameters.first() == Some(&b'?') {
            match last {
                b'u' => flags = true,
                b'c' => return Some(if flags { Keyboard::Present } else { Keyboard::Missing }),
                _ => {}
            }
        }
        rest = &body[end + 1..];
    }
    None
}

/// Standard input and output as the query uses them: Ratatui has put the
/// terminal in raw mode already.
#[cfg(not(windows))]
mod stdin {
    use std::io::Write;
    use std::time::Duration;

    use super::QUERY;

    /// Writes the query; false when it could not be written.
    pub fn ask() -> bool {
        let mut out = std::io::stdout();
        out.write_all(QUERY).and_then(|()| out.flush()).is_ok()
    }

    /// One byte of standard input, if one arrives within `wait`. Read
    /// without buffering, so nothing past the replies is taken.
    pub fn next(wait: Duration) -> Option<Vec<u8>> {
        // Rounded up, so a wait under a millisecond still waits.
        let millis = wait.as_millis().saturating_add(1);
        let timeout = libc::c_int::try_from(millis).unwrap_or(libc::c_int::MAX);
        let mut poll = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd, and its count.
        let ready = unsafe { libc::poll(&raw mut poll, 1, timeout) };
        if ready <= 0 || poll.revents & libc::POLLIN == 0 {
            return None;
        }
        let mut byte = 0u8;
        // SAFETY: standard input and one byte of valid storage.
        let read = unsafe { libc::read(libc::STDIN_FILENO, (&raw mut byte).cast(), 1) };
        (read == 1).then(|| vec![byte])
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    /// Feeds `chunks` one per read, then nothing.
    fn fed(chunks: &[&[u8]]) -> Keyboard {
        let mut chunks: VecDeque<Vec<u8>> = chunks.iter().map(|chunk| chunk.to_vec()).collect();
        replies(Instant::now() + Duration::from_secs(5), |_| chunks.pop_front())
    }

    #[test]
    fn a_flags_reply_before_device_attributes_is_the_protocol() {
        assert_eq!(fed(&[b"\x1b[?1u\x1b[?62;22c"]), Keyboard::Present);
        assert_eq!(fed(&[b"\x1b[?0u\x1b[?6c"]), Keyboard::Present, "any flags, none pushed yet");
        assert_eq!(keyboard_in(b"\x1b[?1u\x1b[?62;22c"), Some(Keyboard::Present));
    }

    #[test]
    fn device_attributes_alone_is_no_protocol() {
        assert_eq!(fed(&[b"\x1b[?6c"]), Keyboard::Missing);
        assert_eq!(keyboard_in(b"\x1b[?62;1;4c"), Some(Keyboard::Missing));
    }

    #[test]
    fn a_reply_split_across_reads_is_put_together() {
        assert_eq!(fed(&[b"\x1b", b"[?", b"1", b"u\x1b[", b"?62", b";22", b"c"]), Keyboard::Present);
        assert_eq!(keyboard_in(b"\x1b[?1u\x1b[?62"), None, "Device Attributes not ended yet");
        assert_eq!(keyboard_in(b"\x1b[?1u\x1b"), None);
    }

    /// Late answers to the graphics query, a typed key and other replies
    /// are skipped; a flags reply after Device Attributes is too late.
    #[test]
    fn other_replies_before_device_attributes_are_skipped() {
        let others: &[u8] = b"x\x1b_Gi=31;OK\x1b\\\x1b[0n\x1b[6;20;10t\x1b[?2026;2$y";
        assert_eq!(fed(&[others, b"\x1b[?1u\x1b[?65;4c"]), Keyboard::Present);
        assert_eq!(fed(&[others, b"\x1b[?65;4c"]), Keyboard::Missing);
        assert_eq!(keyboard_in(b"\x1b[?65;4c\x1b[?1u"), Some(Keyboard::Missing));
    }

    #[test]
    fn a_deadline_that_runs_out_is_no_protocol() {
        assert_eq!(fed(&[b"\x1b[?1u"]), Keyboard::Missing, "nothing more arrives");
        let mut asked = 0;
        let past = Instant::now().checked_sub(Duration::from_millis(1)).unwrap_or_else(Instant::now);
        let keyboard = replies(past, |_| {
            asked += 1;
            Some(b"\x1b[?1u\x1b[?6c".to_vec())
        });
        assert_eq!((keyboard, asked), (Keyboard::Missing, 0), "no time left, nothing read");
        let deadline = Instant::now() + Duration::from_millis(50);
        let keyboard = replies(deadline, |wait| {
            assert!(wait <= Duration::from_millis(50), "never past the deadline: {wait:?}");
            std::thread::sleep(wait);
            Some(Vec::new())
        });
        assert_eq!(keyboard, Keyboard::Missing);
    }

    #[test]
    fn the_query_asks_for_the_flags_then_device_attributes() {
        assert_eq!(QUERY, b"\x1b[?u\x1b[c");
    }

    /// Terminal checks 1 (022 questions 03, 1): the keyboard query runs
    /// after the graphics query, within what is left of the deadline set
    /// before it; with images off it has the whole second.
    #[test]
    fn both_questions_share_one_deadline() {
        let start = Instant::now();
        let slow = || {
            std::thread::sleep(Duration::from_millis(300));
            Picker::halfblocks()
        };
        let mut given = None;
        let probed = asked(start, Some(slow), |deadline| {
            given = Some((deadline, Instant::now()));
            Keyboard::Missing
        });
        let (deadline, called) = given.expect("the keyboard is asked");
        assert!(probed.graphics.is_some());
        assert_eq!(deadline, start + DEADLINE, "one deadline, set before the graphics query");
        assert!(called.duration_since(start) >= Duration::from_millis(300), "asked after the graphics query");

        let start = Instant::now();
        let mut given = None;
        let probed = asked(start, None::<fn() -> Picker>, |deadline| {
            given = Some(deadline);
            Keyboard::Present
        });
        assert!(probed.graphics.is_none());
        assert_eq!(probed.keyboard, Keyboard::Present);
        assert_eq!(given, Some(start + DEADLINE), "images off: the whole second");
    }
}
