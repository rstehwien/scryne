//! The order frames leave a connection (spec 011 R6.4): control frames
//! first, then data in chunks of at most 64 KiB taken in turn from each
//! stream, so a control frame or keystroke waits behind at most one chunk.

use std::collections::{HashMap, VecDeque};

use crate::envelope::{FrameError, encode_data};

/// The largest data payload the writer puts in one frame.
pub const CHUNK: usize = 64 * 1024;

/// Bytes waiting on one stream. An output offset, when present, prefixes
/// every chunk cut from them (R4.4).
#[derive(Debug)]
struct Pending {
    offset: Option<u64>,
    bytes: Vec<u8>,
    sent: usize,
}

#[derive(Debug, Default)]
pub struct Writer {
    /// Encoded control frames, and the preamble before them.
    control: VecDeque<Vec<u8>>,
    /// Streams with data waiting, in the order they get their next chunk.
    turn: VecDeque<u32>,
    data: HashMap<u32, VecDeque<Pending>>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bytes that go before any frame, such as the preamble.
    pub fn push_raw(&mut self, bytes: Vec<u8>) {
        self.control.push_back(bytes);
    }

    /// An encoded control frame.
    pub fn push_control(&mut self, frame: Vec<u8>) {
        self.control.push_back(frame);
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
        queue.push_back(Pending { offset, bytes, sent: 0 });
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.control.is_empty() && self.turn.is_empty()
    }

    /// The next frame to write, or `None` when nothing is waiting.
    pub fn next_frame(&mut self) -> Option<Vec<u8>> {
        if let Some(frame) = self.control.pop_front() {
            return Some(frame);
        }
        let stream = self.turn.pop_front()?;
        let queue = self.data.get_mut(&stream).expect("a stream in turn has data");
        let pending = queue.front_mut().expect("a stream in turn has data");
        let mut payload = Vec::new();
        let room = match pending.offset {
            Some(offset) => {
                payload.extend_from_slice(&(offset + pending.sent as u64).to_be_bytes());
                CHUNK - 8
            }
            None => CHUNK,
        };
        let end = (pending.sent + room).min(pending.bytes.len());
        payload.extend_from_slice(&pending.bytes[pending.sent..end]);
        pending.sent = end;
        if pending.sent == pending.bytes.len() {
            queue.pop_front();
        }
        if queue.is_empty() {
            self.data.remove(&stream);
        } else {
            self.turn.push_back(stream);
        }
        Some(encode_data(stream, &payload).expect("a chunk fits in a frame"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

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
        let bytes: Vec<u8> = (0..CHUNK + 100).map(|i| i as u8).collect();
        writer.push_data(4, Some(1000), bytes.clone()).unwrap();
        writer.push_data(4, Some(1000 + bytes.len() as u64), b"tail".to_vec()).unwrap();
        let mut joined = Vec::new();
        let mut expected = 1000u64;
        for frame in frames(&mut writer) {
            let Frame::Data { stream: 4, payload } = frame else { unreachable!() };
            assert!(payload.len() <= CHUNK);
            assert_eq!(u64::from_be_bytes(payload[..8].try_into().unwrap()), expected);
            expected += payload.len() as u64 - 8;
            joined.extend_from_slice(&payload[8..]);
        }
        assert_eq!(&joined[..bytes.len()], &bytes[..]);
        assert_eq!(&joined[bytes.len()..], b"tail");
    }

    #[test]
    fn raw_bytes_lead() {
        let mut writer = Writer::new();
        writer.push_raw(PREAMBLE.to_vec());
        writer.push_control(encode_control(&ping()).unwrap());
        assert_eq!(writer.next_frame(), Some(PREAMBLE.to_vec()));
        assert!(!writer.is_empty());
        writer.next_frame();
        assert!(writer.is_empty());
    }
}
