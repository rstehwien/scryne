//! Watching a child's output: a thread keeps what it writes, and a test waits
//! for text in it.

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a wait for text lasts before the test fails.
const WAIT: Duration = Duration::from_secs(20);

/// Reads a child's output on a thread, so a test can wait for text.
pub struct Watched {
    seen: Arc<Mutex<Vec<u8>>>,
}

impl Watched {
    pub fn new(mut output: impl Read + Send + 'static) -> Self {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&seen);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(n) = output.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                kept.lock().unwrap().extend_from_slice(&buffer[..n]);
            }
        });
        Self { seen }
    }

    /// Everything read so far.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.seen.lock().unwrap()).into_owned()
    }

    /// Waits until `needle` is on the screen, even wrapped across rows:
    /// escape sequences and whitespace are dropped from both before
    /// comparing.
    pub fn wait_for(&self, needle: &str) {
        let needle = bare(needle);
        self.until(&needle, |seen| bare(seen).contains(&needle));
    }

    /// Waits until the raw bytes hold `needle`, escape sequences and all.
    pub fn wait_for_raw(&self, needle: &str) {
        self.until(needle, |seen| seen.contains(needle));
    }

    fn until(&self, needle: &str, found: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            if found(&self.text()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("{needle:?} never appeared in {:?}", self.text());
    }
}

/// `text` without CSI sequences and whitespace.
pub fn bare(text: &str) -> String {
    let mut bare = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.next() == Some('[') {
                chars.by_ref().find(|c| ('@'..='~').contains(c));
            }
        } else if !c.is_whitespace() {
            bare.push(c);
        }
    }
    bare
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_text_drops_csi_sequences_and_whitespace() {
        assert_eq!(bare("\x1b[1;31mtyped\x1b[0m-\r\nthrough "), "typed-through");
    }

    #[test]
    fn a_wait_finds_text_wrapped_across_rows() {
        let watched = Watched::new(&b"route-\x1b[2;1Hready"[..]);
        watched.wait_for("route-ready");
        watched.wait_for_raw("\x1b[2;1H");
    }
}
