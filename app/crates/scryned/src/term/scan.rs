//! Follows the emulator's parser through the byte stream, for what
//! `alacritty_terminal` does not expose: where the parser last stood between
//! sequences and characters, and the working directory from OSC 7.
//!
//! The states and transitions are vte 0.15's (`vte::Parser`), the parser
//! inside `alacritty_terminal` 0.26. A checkpoint is valid from the last
//! settled offset only if this agrees with vte byte for byte, so a change
//! of either crate's version must re-run the fidelity test.

use std::borrow::Cow;

/// The longest OSC payload kept; a longer one is dropped.
const MAX_OSC: usize = 4096;

/// The OSC payload bytes the emulator is given. Its parser keeps a whole
/// payload in memory until the sequence ends, which a program may never do;
/// what is past this is left out, so a longer payload arrives cut short.
const MAX_PASSED: usize = 64 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    CsiIgnore,
    DcsEntry,
    DcsParam,
    DcsIntermediate,
    DcsPassthrough,
    DcsIgnore,
    OscString,
    SosPmApcString,
}

#[derive(Debug)]
pub struct Scan {
    state: State,
    /// Continuation bytes still due for a UTF-8 character in ground.
    utf8_due: u8,
    osc: Vec<u8>,
    osc_overflow: bool,
    /// Payload bytes of the OSC in progress, those not kept included.
    osc_length: usize,
    /// The last OSC 7 payload after `7;`.
    cwd: Option<Vec<u8>>,
    offset: u64,
    settled: u64,
}

impl Default for Scan {
    fn default() -> Self {
        Self {
            state: State::Ground,
            utf8_due: 0,
            osc: Vec::new(),
            osc_overflow: false,
            osc_length: 0,
            cwd: None,
            offset: 0,
            settled: 0,
        }
    }
}

/// The C0 controls a sequence in progress executes or ignores without
/// leaving its state.
fn is_c0(byte: u8) -> bool {
    matches!(byte, 0x00..=0x17 | 0x19 | 0x1C..=0x1F)
}

impl Scan {
    /// The stream offset after the last byte that left the parser between
    /// sequences and characters. Bytes after it have not changed the screen.
    pub fn settled(&self) -> u64 {
        self.settled
    }

    /// The bytes after `7;` of the last OSC 7.
    pub fn cwd(&self) -> Option<&[u8]> {
        self.cwd.as_deref()
    }

    /// Follows `bytes`, and returns what of them the emulator is to parse:
    /// all but the OSC payload past [`MAX_PASSED`].
    pub fn feed<'a>(&mut self, bytes: &'a [u8]) -> Cow<'a, [u8]> {
        let mut passed = Cow::Borrowed(bytes);
        for (at, &byte) in bytes.iter().enumerate() {
            self.step(byte);
            if self.state == State::OscString && self.osc_length > MAX_PASSED {
                if let Cow::Borrowed(_) = passed {
                    passed = Cow::Owned(bytes[..at].to_vec());
                }
            } else if let Cow::Owned(passed) = &mut passed {
                passed.push(byte);
            }
            self.offset += 1;
            if self.state == State::Ground && self.utf8_due == 0 {
                self.settled = self.offset;
            }
        }
        passed
    }

    fn step(&mut self, byte: u8) {
        use State::{
            CsiEntry, CsiIgnore, CsiIntermediate, CsiParam, DcsEntry, DcsIgnore, DcsIntermediate, DcsParam,
            DcsPassthrough, Escape, EscapeIntermediate, Ground, OscString, SosPmApcString,
        };
        self.state = match self.state {
            Ground => return self.ground(byte),
            Escape => match byte {
                0x20..=0x2F => EscapeIntermediate,
                0x50 => DcsEntry,
                0x58 | 0x5E | 0x5F => SosPmApcString,
                0x5B => CsiEntry,
                0x5D => {
                    self.osc.clear();
                    self.osc_overflow = false;
                    self.osc_length = 0;
                    OscString
                }
                0x30..=0x7E | 0x18 | 0x1A => Ground,
                _ => Escape,
            },
            EscapeIntermediate => match byte {
                0x30..=0x7E => Ground,
                _ if is_c0(byte) || (0x20..=0x2F).contains(&byte) || byte == 0x7F => EscapeIntermediate,
                _ => self.anywhere(byte),
            },
            CsiEntry => match byte {
                _ if is_c0(byte) => CsiEntry,
                0x20..=0x2F => CsiIntermediate,
                0x30..=0x3F => CsiParam,
                0x40..=0x7E => Ground,
                _ => self.anywhere(byte),
            },
            CsiParam => match byte {
                _ if is_c0(byte) => CsiParam,
                0x20..=0x2F => CsiIntermediate,
                0x30..=0x3B | 0x7F => CsiParam,
                0x3C..=0x3F => CsiIgnore,
                0x40..=0x7E => Ground,
                _ => self.anywhere(byte),
            },
            CsiIntermediate => match byte {
                _ if is_c0(byte) => CsiIntermediate,
                0x20..=0x2F => CsiIntermediate,
                0x30..=0x3F => CsiIgnore,
                0x40..=0x7E => Ground,
                _ => self.anywhere(byte),
            },
            CsiIgnore => match byte {
                _ if is_c0(byte) => CsiIgnore,
                0x20..=0x3F | 0x7F => CsiIgnore,
                0x40..=0x7E => Ground,
                _ => self.anywhere(byte),
            },
            DcsEntry => match byte {
                _ if is_c0(byte) => DcsEntry,
                0x20..=0x2F => DcsIntermediate,
                0x30..=0x3F => DcsParam,
                0x40..=0x7E => DcsPassthrough,
                0x7F => DcsEntry,
                _ => self.anywhere(byte),
            },
            DcsParam => match byte {
                _ if is_c0(byte) => DcsParam,
                0x20..=0x2F => DcsIntermediate,
                0x30..=0x3B | 0x7F => DcsParam,
                0x3C..=0x3F => DcsIgnore,
                0x40..=0x7E => DcsPassthrough,
                _ => self.anywhere(byte),
            },
            DcsIntermediate => match byte {
                _ if is_c0(byte) => DcsIntermediate,
                0x20..=0x2F | 0x7F => DcsIntermediate,
                0x30..=0x3F => DcsIgnore,
                0x40..=0x7E => DcsPassthrough,
                _ => self.anywhere(byte),
            },
            DcsPassthrough => match byte {
                0x18 | 0x1A | 0x9C => Ground,
                0x1B => Escape,
                _ => DcsPassthrough,
            },
            DcsIgnore | SosPmApcString => self.anywhere(byte),
            OscString => match byte {
                0x07 | 0x18 | 0x1A => {
                    self.osc_end();
                    Ground
                }
                0x1B => {
                    self.osc_end();
                    Escape
                }
                0x00..=0x06 | 0x08..=0x17 | 0x19 | 0x1C..=0x1F => OscString,
                _ => {
                    self.osc_length = self.osc_length.saturating_add(1);
                    if self.osc.len() < MAX_OSC {
                        self.osc.push(byte);
                    } else {
                        self.osc_overflow = true;
                    }
                    OscString
                }
            },
        };
    }

    /// The transitions every state but ground shares.
    fn anywhere(&self, byte: u8) -> State {
        match byte {
            0x18 | 0x1A => State::Ground,
            0x1B => State::Escape,
            _ => self.state,
        }
    }

    /// Ground: text, decoded as UTF-8, and C0 controls. A character cut off
    /// by an escape, or by a byte that cannot continue it, ends there.
    fn ground(&mut self, byte: u8) {
        if self.utf8_due > 0 {
            if (0x80..=0xBF).contains(&byte) {
                self.utf8_due -= 1;
                return;
            }
            self.utf8_due = 0;
        }
        match byte {
            0x1B => self.state = State::Escape,
            0xC2..=0xDF => self.utf8_due = 1,
            0xE0..=0xEF => self.utf8_due = 2,
            0xF0..=0xF4 => self.utf8_due = 3,
            _ => {}
        }
    }

    fn osc_end(&mut self) {
        if self.osc_overflow {
            return;
        }
        if let Some(cwd) = self.osc.strip_prefix(b"7;") {
            self.cwd = Some(cwd.to_vec());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled_after(bytes: &[u8]) -> u64 {
        let mut scan = Scan::default();
        scan.feed(bytes);
        scan.settled()
    }

    #[test]
    fn text_and_finished_sequences_settle() {
        assert_eq!(settled_after(b"ab\x1b[1;2Hc"), 9);
        assert_eq!(settled_after(b"\x1b]0;title\x07"), 10);
        assert_eq!(settled_after(b"\x1b]0;title\x1b\\"), 11);
        assert_eq!(settled_after(b"\x1b7"), 2);
    }

    #[test]
    fn a_cut_sequence_or_character_does_not_settle() {
        assert_eq!(settled_after(b"ab\x1b[1;"), 2);
        assert_eq!(settled_after(b"ab\x1b]0;tit"), 2);
        assert_eq!(settled_after(b"ab\x1bP1$q"), 2);
        assert_eq!(settled_after("a漢".as_bytes()[..3].as_ref()), 1);
        assert_eq!(settled_after("a漢".as_bytes()), 4);
    }

    #[test]
    fn a_payload_past_the_bound_is_left_out_and_its_end_is_not() {
        let mut scan = Scan::default();
        let long = [b"a\x1b]0;".as_slice(), &vec![b'x'; MAX_PASSED], b"\x07b"].concat();
        let kept = [b"a\x1b]0;".as_slice(), &vec![b'x'; MAX_PASSED - 2], b"\x07b"].concat();
        assert_eq!(scan.feed(&long).as_ref(), kept);
        assert_eq!(scan.settled(), u64::try_from(long.len()).unwrap());
        assert!(matches!(scan.feed(b"\x1b]0;short\x07"), Cow::Borrowed(_)), "the next one starts afresh");
    }

    #[test]
    fn osc_7_is_the_cwd() {
        let mut scan = Scan::default();
        scan.feed(b"\x1b]7;file://host/tmp\x07\x1b]7;file://host/");
        assert_eq!(scan.cwd(), Some(&b"file://host/tmp"[..]));
        scan.feed(b"home\x1b\\");
        assert_eq!(scan.cwd(), Some(&b"file://host/home"[..]));
    }
}
