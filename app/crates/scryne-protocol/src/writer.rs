//! The order frames leave a connection (spec 011 R6.4): control frames
//! first, then data in chunks of at most 64 KiB taken in turn from each
//! stream, so a control frame or keystroke waits behind at most one chunk.

use std::collections::{HashMap, VecDeque};

use uuid::Uuid;

use crate::envelope::{FrameError, encode_data};

/// The largest data payload the writer puts in one frame.
pub const CHUNK: usize = 64 * 1024;

/// What waits on one stream: bytes, or a control frame that goes once the
/// bytes before it have gone.
#[derive(Debug)]
enum Pending {
    /// An output offset, when present, prefixes every chunk cut from the
    /// bytes (R4.4).
    Data {
        offset: Option<u64>,
        bytes: Vec<u8>,
        sent: usize,
    },
    Control(Vec<u8>),
}

impl Pending {
    /// Output bytes, data with an offset, not yet cut into frames.
    fn output(&self) -> usize {
        match self {
            Self::Data { offset: Some(_), bytes, sent } => bytes.len() - sent,
            _ => 0,
        }
    }
}

#[derive(Debug)]
struct Control {
    /// A later frame pushed with the same key replaces this one.
    key: Option<Uuid>,
    frame: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct Writer {
    /// Encoded control frames, and the preamble before them.
    control: VecDeque<Control>,
    /// Streams with something waiting, in the order they get their next turn.
    turn: VecDeque<u32>,
    data: HashMap<u32, VecDeque<Pending>>,
    /// Bytes of output (data with an offset) not yet cut into frames.
    output: usize,
    /// Bytes of control frames waiting, wherever they wait.
    control_bytes: usize,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    /// An encoded control frame, or bytes that go before any frame, such as
    /// the preamble.
    pub fn push_control(&mut self, frame: Vec<u8>) {
        self.control_bytes += frame.len();
        self.control.push_back(Control { key: None, frame });
    }

    /// A control frame that replaces the one still waiting with the same
    /// `key`, such as a session's latest state. It goes after every frame
    /// already waiting.
    pub fn push_coalesced(&mut self, key: Uuid, frame: Vec<u8>) {
        if let Some(at) = self.control.iter().position(|control| control.key == Some(key)) {
            let old = self.control.remove(at).expect("found by position");
            self.control_bytes -= old.frame.len();
        }
        self.control_bytes += frame.len();
        self.control.push_back(Control { key: Some(key), frame });
    }

    /// A control frame that goes once the data waiting on `stream` has gone,
    /// or at once when none is waiting.
    pub fn push_after_data(&mut self, stream: u32, frame: Vec<u8>) {
        match self.data.get_mut(&stream) {
            Some(queue) => {
                self.control_bytes += frame.len();
                queue.push_back(Pending::Control(frame));
            }
            None => self.push_control(frame),
        }
    }

    /// Bytes for `stream`. With `offset`, each chunk's payload starts with
    /// the `u64` BE output offset of its first byte.
    pub fn push_data(&mut self, stream: u32, offset: Option<u64>, bytes: Vec<u8>) -> Result<(), FrameError> {
        if stream == 0 {
            return Err(FrameError::DataOnStreamZero);
        }
        if bytes.is_empty() {
            return Ok(());
        }
        let queue = self.data.entry(stream).or_default();
        if queue.is_empty() {
            self.turn.push_back(stream);
        }
        let pending = Pending::Data { offset, bytes, sent: 0 };
        self.output += pending.output();
        queue.push_back(pending);
        Ok(())
    }

    /// Bytes of output, data pushed with an offset, waiting to be sent.
    pub fn queued_output(&self) -> usize {
        self.output
    }

    /// Bytes of control frames waiting to be sent.
    pub fn queued_control(&self) -> usize {
        self.control_bytes
    }

    /// Drops the data waiting on `stream`; a control frame waiting behind it
    /// goes with the other control frames. Frames already returned by
    /// [`Writer::next_frame`] are whole, so the stream stays well formed.
    pub fn drop_stream(&mut self, stream: u32) {
        if let Some(queue) = self.data.remove(&stream) {
            self.turn.retain(|waiting| *waiting != stream);
            self.release(queue);
        }
    }

    /// Drops the data waiting on every stream; control frames stay.
    pub fn drop_data(&mut self) {
        // A stream holds a place in turn while anything waits on it.
        let streams: Vec<u32> = self.turn.drain(..).collect();
        for stream in streams {
            if let Some(queue) = self.data.remove(&stream) {
                self.release(queue);
            }
        }
    }

    /// Forgets dropped data and moves the control frames among it to the
    /// control queue.
    fn release(&mut self, queue: VecDeque<Pending>) {
        for pending in queue {
            self.output -= pending.output();
            if let Pending::Control(frame) = pending {
                self.control.push_back(Control { key: None, frame });
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.control.is_empty() && self.turn.is_empty()
    }

    /// The next frame to write, or `None` when nothing is waiting.
    pub fn next_frame(&mut self) -> Option<Vec<u8>> {
        if let Some(Control { frame, .. }) = self.control.pop_front() {
            self.control_bytes -= frame.len();
            return Some(frame);
        }
        let stream = self.turn.pop_front()?;
        let queue = self.data.get_mut(&stream).expect("a stream in turn has data");
        let frame = match queue.front_mut().expect("a stream in turn has data") {
            Pending::Control(_) => {
                let Some(Pending::Control(frame)) = queue.pop_front() else { unreachable!("matched as control") };
                self.control_bytes -= frame.len();
                frame
            }
            Pending::Data { offset, bytes, sent } => {
                let mut payload = Vec::new();
                let room = match offset {
                    Some(offset) => {
                        let at = *offset + u64::try_from(*sent).expect("a buffer's length fits in u64");
                        payload.extend_from_slice(&at.to_be_bytes());
                        CHUNK - 8
                    }
                    None => CHUNK,
                };
                let end = (*sent + room).min(bytes.len());
                payload.extend_from_slice(&bytes[*sent..end]);
                if offset.is_some() {
                    self.output -= end - *sent;
                }
                *sent = end;
                if *sent == bytes.len() {
                    queue.pop_front();
                }
                encode_data(stream, &payload).expect("a chunk fits in a frame")
            }
        };
        if queue.is_empty() {
            self.data.remove(&stream);
        } else {
            self.turn.push_back(stream);
        }
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::envelope::{Decoder, Frame, PREAMBLE, encode_control};

    fn frames(writer: &mut Writer) -> Vec<Frame> {
        let mut decoder = Decoder::new();
        decoder.push(&PREAMBLE);
        let mut out = Vec::new();
        while let Some(bytes) = writer.next_frame() {
            decoder.push(&bytes);
            while let Some(frame) = decoder.next_frame().unwrap() {
                out.push(frame);
            }
        }
        out
    }

    fn ping() -> Map<String, Value> {
        json!({"t": "ping", "id": 1}).as_object().unwrap().clone()
    }

    #[test]
    fn control_goes_before_waiting_data() {
        let mut writer = Writer::new();
        writer.push_data(1, None, vec![b'a'; 3 * CHUNK]).unwrap();
        assert_eq!(writer.next_frame().map(|frame| frame.len()), Some(4 + 5 + CHUNK));
        writer.push_control(encode_control(&ping()).unwrap());
        let frames = frames(&mut writer);
        assert_eq!(frames[0], Frame::Control(ping()));
        assert_eq!(frames.len(), 3);
    }

    #[test]
    fn streams_take_turns_one_chunk_each() {
        let mut writer = Writer::new();
        writer.push_data(1, None, vec![1; 2 * CHUNK + 1]).unwrap();
        writer.push_data(2, None, vec![2; CHUNK]).unwrap();
        writer.push_data(3, None, vec![3; 10]).unwrap();
        let order: Vec<(u32, usize)> = frames(&mut writer)
            .into_iter()
            .map(|frame| match frame {
                Frame::Data { stream, payload } => (stream, payload.len()),
                Frame::Control(_) => unreachable!(),
            })
            .collect();
        assert_eq!(order, [(1, CHUNK), (2, CHUNK), (3, 10), (1, CHUNK), (1, 1)]);
    }

    #[test]
    fn output_chunks_carry_the_offset_of_their_first_byte() {
        let mut writer = Writer::new();
        let bytes: Vec<u8> = (0..=u8::MAX).cycle().take(CHUNK + 100).collect();
        writer.push_data(4, Some(1000), bytes.clone()).unwrap();
        writer.push_data(4, Some(1000 + u64::try_from(bytes.len()).unwrap()), b"tail".to_vec()).unwrap();
        let mut joined = Vec::new();
        let mut expected = 1000u64;
        for frame in frames(&mut writer) {
            let Frame::Data { stream: 4, payload } = frame else { unreachable!() };
            assert!(payload.len() <= CHUNK);
            assert_eq!(u64::from_be_bytes(payload[..8].try_into().unwrap()), expected);
            expected += u64::try_from(payload.len() - 8).unwrap();
            joined.extend_from_slice(&payload[8..]);
        }
        assert_eq!(&joined[..bytes.len()], &bytes[..]);
        assert_eq!(&joined[bytes.len()..], b"tail");
    }

    #[test]
    fn queued_output_counts_only_data_with_an_offset() {
        let mut writer = Writer::new();
        writer.push_data(1, Some(0), vec![0; CHUNK]).unwrap();
        writer.push_data(1, None, vec![0; 100]).unwrap();
        writer.push_data(2, Some(0), vec![0; 10]).unwrap();
        assert_eq!(writer.queued_output(), CHUNK + 10);
        writer.next_frame();
        assert_eq!(writer.queued_output(), 8 + 10, "the first chunk held CHUNK - 8 bytes of output");
        writer.drop_stream(1);
        assert_eq!(writer.queued_output(), 10);
        let frames = frames(&mut writer);
        assert_eq!(frames, [Frame::Data { stream: 2, payload: [&0u64.to_be_bytes()[..], &[0; 10]].concat() }]);
    }

    #[test]
    fn dropping_data_keeps_control() {
        let mut writer = Writer::new();
        writer.push_data(1, Some(0), vec![1; 3 * CHUNK]).unwrap();
        writer.push_data(2, None, vec![2; 5]).unwrap();
        writer.push_control(encode_control(&ping()).unwrap());
        writer.drop_data();
        assert_eq!(writer.queued_output(), 0);
        assert_eq!(frames(&mut writer), [Frame::Control(ping())]);
        assert!(writer.is_empty());
    }

    fn changed(n: u128) -> Vec<u8> {
        encode_control(json!({"t": "session.changed", "n": n}).as_object().unwrap()).unwrap()
    }

    #[test]
    fn a_coalesced_frame_replaces_the_one_queued_with_its_key() {
        let mut writer = Writer::new();
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        writer.push_coalesced(a, changed(1));
        writer.push_control(encode_control(&ping()).unwrap());
        writer.push_coalesced(b, changed(2));
        writer.push_coalesced(a, changed(3));
        let sent: Vec<Vec<u8>> = std::iter::from_fn(|| writer.next_frame()).collect();
        assert_eq!(sent, [encode_control(&ping()).unwrap(), changed(2), changed(3)], "the newest goes last");
    }

    #[test]
    fn queued_control_counts_every_control_byte() {
        let mut writer = Writer::new();
        writer.push_control(changed(1));
        writer.push_coalesced(Uuid::from_u128(1), changed(2));
        writer.push_coalesced(Uuid::from_u128(1), changed(3));
        assert_eq!(writer.queued_control(), 2 * changed(1).len());
        writer.push_data(1, Some(0), vec![0; 10]).unwrap();
        writer.push_after_data(1, changed(4));
        assert_eq!(writer.queued_control(), 3 * changed(1).len());
        while writer.next_frame().is_some() {}
        assert_eq!(writer.queued_control(), 0);
    }

    #[test]
    fn a_frame_after_a_streams_data_follows_its_last_chunk() {
        let mut writer = Writer::new();
        writer.push_data(1, Some(0), vec![1; CHUNK + 1]).unwrap();
        writer.push_after_data(1, changed(1));
        writer.push_control(encode_control(&ping()).unwrap());
        let frames = frames(&mut writer);
        let kinds: Vec<String> = frames
            .iter()
            .map(|frame| match frame {
                Frame::Control(map) => map["t"].as_str().unwrap().to_string(),
                Frame::Data { stream, .. } => format!("data {stream}"),
            })
            .collect();
        assert_eq!(kinds, ["ping", "data 1", "data 1", "session.changed"]);
        // With nothing queued on the stream it is an ordinary control frame.
        writer.push_after_data(2, changed(2));
        assert_eq!(writer.next_frame(), Some(changed(2)));
    }

    #[test]
    fn dropping_a_stream_keeps_the_frame_queued_after_it() {
        let mut writer = Writer::new();
        writer.push_data(1, Some(0), vec![1; 100]).unwrap();
        writer.push_after_data(1, changed(1));
        writer.drop_stream(1);
        assert_eq!(writer.next_frame(), Some(changed(1)));
        writer.push_data(1, Some(0), vec![1; 100]).unwrap();
        writer.push_after_data(1, changed(2));
        writer.drop_data();
        assert_eq!(writer.next_frame(), Some(changed(2)));
        assert!(writer.is_empty());
    }

    #[test]
    fn the_preamble_leads() {
        let mut writer = Writer::new();
        writer.push_control(PREAMBLE.to_vec());
        writer.push_control(encode_control(&ping()).unwrap());
        assert_eq!(writer.next_frame(), Some(PREAMBLE.to_vec()));
        assert!(!writer.is_empty());
        writer.next_frame();
        assert!(writer.is_empty());
    }
}
