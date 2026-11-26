//! Terminal input on one attachment's input stream. Bytes the user typed
//! wait here, at most `clientHeldInputBytes`, until the attachment is ready
//! and credit allows; then they go out as frames. The daemon reports every
//! byte it received delivered or refused, in offset order. Refused bytes
//! are discarded with a notice, never resent; bytes sent but not reported
//! when the stream ends are uncertain and are never resent either.

use std::collections::VecDeque;

/// What became of input bytes, for the host to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Typed input did not fit the held-input bound and was not kept.
    Overflow { bytes: usize },
    /// The daemon refused these bytes; nothing reached the program.
    Refused { bytes: u64, reason: String },
    /// Held bytes that were never sent, discarded when the stream ended
    /// or control was lost.
    Discarded { bytes: usize },
    /// Sent bytes whose fate is unknown because the stream ended first.
    Uncertain { bytes: u64 },
}

/// A frame to send: the stream offset and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub offset: u64,
    pub bytes: Vec<u8>,
}

/// An outcome report that breaks the offset-order rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutOfOrder {
    pub expected: u64,
    pub got: u64,
}

#[derive(Debug)]
pub struct Input {
    held: VecDeque<u8>,
    held_max: usize,
    frame_max: usize,
    /// The next byte's stream offset.
    sent: u64,
    /// Bytes below this offset have a reported outcome.
    reported: u64,
    /// The daemon's credit: bytes below this offset may be sent.
    through: u64,
    ready: bool,
    /// Bytes delivered to the program so far.
    pub delivered: u64,
}

impl Input {
    /// `held_max` is `clientHeldInputBytes`, `frame_max`
    /// `terminalInputBytes`, `through` the descriptor's initial credit.
    pub fn new(held_max: usize, frame_max: usize, through: u64) -> Self {
        Self {
            held: VecDeque::new(),
            held_max,
            frame_max: frame_max.max(1),
            sent: 0,
            reported: 0,
            through,
            ready: false,
            delivered: 0,
        }
    }

    /// The attachment's checkpoint is complete and `terminal.ready`
    /// succeeded: input may go out.
    pub fn ready(&mut self) {
        self.ready = true;
    }

    /// Keeps typed bytes to send. Whatever does not fit is refused at once.
    pub fn push(&mut self, bytes: &[u8]) -> Option<Notice> {
        let room = self.held_max - self.held.len();
        let kept = bytes.len().min(room);
        self.held.extend(&bytes[..kept]);
        (kept < bytes.len()).then(|| Notice::Overflow { bytes: bytes.len() - kept })
    }

    /// Frames that may go out now, within credit.
    pub fn frames(&mut self) -> Vec<Frame> {
        let mut frames = Vec::new();
        if !self.ready {
            return frames;
        }
        while !self.held.is_empty() && self.sent < self.through {
            let room = usize::try_from(self.through - self.sent).unwrap_or(usize::MAX);
            let take = self.held.len().min(self.frame_max).min(room);
            let bytes: Vec<u8> = self.held.drain(..take).collect();
            frames.push(Frame { offset: self.sent, bytes });
            self.sent += u64::try_from(take).expect("usize fits u64");
        }
        frames
    }

    /// `event.streamCredit` for this stream.
    pub fn credit(&mut self, through: u64) {
        self.through = self.through.max(through);
    }

    fn report(&mut self, offset: u64, length: u64) -> Result<(), OutOfOrder> {
        if offset != self.reported || offset + length > self.sent {
            return Err(OutOfOrder { expected: self.reported, got: offset });
        }
        self.reported += length;
        Ok(())
    }

    /// `event.inputDelivered`.
    pub fn delivered(&mut self, offset: u64, length: u64) -> Result<(), OutOfOrder> {
        self.report(offset, length)?;
        self.delivered += length;
        Ok(())
    }

    /// `event.inputRefused`. With `held`, the bytes still waiting here go
    /// too: another client has control and the user must take it.
    pub fn refused(&mut self, offset: u64, length: u64, reason: &str) -> Result<Vec<Notice>, OutOfOrder> {
        self.report(offset, length)?;
        let mut notices = vec![Notice::Refused { bytes: length, reason: reason.to_string() }];
        if reason == "held" && !self.held.is_empty() {
            notices.push(Notice::Discarded { bytes: self.held.len() });
            self.held.clear();
        }
        Ok(notices)
    }

    /// Bytes sent and not yet reported.
    pub fn outstanding(&self) -> u64 {
        self.sent - self.reported
    }

    /// The stream ended: connection loss, a terminal reset or a detach.
    /// Held bytes are discarded; unreported bytes are uncertain. Nothing
    /// is resent.
    pub fn ended(&mut self) -> Vec<Notice> {
        let mut notices = Vec::new();
        if self.sent > self.reported {
            notices.push(Notice::Uncertain { bytes: self.sent - self.reported });
        }
        if !self.held.is_empty() {
            notices.push(Notice::Discarded { bytes: self.held.len() });
        }
        self.held.clear();
        self.reported = self.sent;
        self.ready = false;
        notices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_leaves_before_ready_and_frames_respect_credit_and_size() {
        let mut input = Input::new(16, 4, 6);
        assert_eq!(input.push(b"abcdefghij"), None);
        assert_eq!(input.frames(), []);
        input.ready();
        let frames = input.frames();
        assert_eq!(frames, [Frame { offset: 0, bytes: b"abcd".to_vec() }, Frame { offset: 4, bytes: b"ef".to_vec() }]);
        input.credit(10);
        assert_eq!(input.frames(), [Frame { offset: 6, bytes: b"ghij".to_vec() }]);
    }

    #[test]
    fn overflow_is_visible_and_never_kept() {
        let mut input = Input::new(4, 4, 64);
        assert_eq!(input.push(b"abcdef"), Some(Notice::Overflow { bytes: 2 }));
    }

    #[test]
    fn refusal_discards_and_loss_makes_unreported_bytes_uncertain() {
        let mut input = Input::new(64, 4, 64);
        input.ready();
        input.push(b"abcdefgh");
        assert_eq!(input.frames().len(), 2);
        input.delivered(0, 4).unwrap();
        assert_eq!(input.delivered(0, 4), Err(OutOfOrder { expected: 4, got: 0 }), "reported once, in order");
        input.push(b"zz");
        let notices = input.refused(4, 4, "held").unwrap();
        assert_eq!(notices, [Notice::Refused { bytes: 4, reason: "held".into() }, Notice::Discarded { bytes: 2 }]);
        input.push(b"xyz");
        assert_eq!(input.frames().len(), 1);
        assert_eq!(input.outstanding(), 3);
        assert_eq!(input.ended(), [Notice::Uncertain { bytes: 3 }]);
        assert_eq!(input.frames(), [], "never resent");
        assert_eq!(input.delivered, 4);
    }
}
