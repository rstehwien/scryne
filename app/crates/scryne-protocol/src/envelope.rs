//! The envelope (spec 011 R2): a preamble from each side, then frames. The
//! envelope never changes in any protocol version.

use std::fmt;

use serde_json::{Map, Value};

/// The envelope version this crate speaks.
pub const ENVELOPE_VERSION: u16 = 1;
/// `SCRYNE`, then the envelope version as a big-endian `u16`.
pub const PREAMBLE: [u8; 8] = [b'S', b'C', b'R', b'Y', b'N', b'E', 0, 1];
/// The type byte and the stream ID, which the length field counts; as the
/// length field's type and as a buffer size, which a test keeps equal.
const HEADER_LENGTH: u32 = 5;
const HEADER: usize = 5;
/// The largest payload a frame carries.
pub const MAX_PAYLOAD: usize = 1 << 20;
/// The largest value of the length field: [`MAX_PAYLOAD`] and the header,
/// which a test keeps equal.
pub const MAX_LENGTH: u32 = (1 << 20) + HEADER_LENGTH;

pub const TYPE_CONTROL: u8 = 0;
pub const TYPE_DATA: u8 = 1;
/// The first frame type a receiver that does not know it may ignore.
pub const FIRST_IGNORABLE: u8 = 128;

/// A received frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    /// A control message: a JSON object.
    Control(Map<String, Value>),
    /// Raw bytes on a stream.
    Data { stream: u32, payload: Vec<u8> },
}

/// Why a byte stream is not a valid envelope. Every one ends the connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// The first 6 bytes are not `SCRYNE`.
    BadPreamble,
    /// An envelope version other than 1.
    Envelope(u16),
    /// A length field below 5 or above [`MAX_LENGTH`].
    Length(u32),
    /// A type below 128 this side does not know.
    UnknownType(u8),
    /// A control frame on a stream other than 0.
    ControlStream(u32),
    /// A data frame on stream 0.
    DataOnStreamZero,
    /// A control payload that is not a UTF-8 JSON object.
    BadControl(String),
    /// A payload too large to send in one frame.
    TooLarge(usize),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadPreamble => write!(f, "the stream does not start with SCRYNE"),
            Self::Envelope(version) => write!(f, "envelope version {version} is not 1"),
            Self::Length(length) => write!(f, "frame length {length} is outside 5..={MAX_LENGTH}"),
            Self::UnknownType(ty) => write!(f, "frame type {ty} is not known"),
            Self::ControlStream(stream) => write!(f, "control frame on stream {stream}"),
            Self::DataOnStreamZero => write!(f, "data frame on stream 0"),
            Self::BadControl(why) => write!(f, "control payload is not a JSON object: {why}"),
            Self::TooLarge(size) => write!(f, "payload of {size} bytes is over {MAX_PAYLOAD}"),
        }
    }
}

impl std::error::Error for FrameError {}

fn frame(ty: u8, stream: u32, payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    if payload.len() > MAX_PAYLOAD {
        return Err(FrameError::TooLarge(payload.len()));
    }
    let mut out = Vec::with_capacity(4 + HEADER + payload.len());
    let length = u32::try_from(HEADER + payload.len()).expect("checked against MAX_PAYLOAD");
    out.extend_from_slice(&length.to_be_bytes());
    out.push(ty);
    out.extend_from_slice(&stream.to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// A control frame carrying `message`.
pub fn encode_control(message: &Map<String, Value>) -> Result<Vec<u8>, FrameError> {
    let payload = serde_json::to_vec(message).expect("a JSON map always serializes");
    frame(TYPE_CONTROL, 0, &payload)
}

/// A data frame on `stream`.
pub fn encode_data(stream: u32, payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    if stream == 0 {
        return Err(FrameError::DataOnStreamZero);
    }
    frame(TYPE_DATA, stream, payload)
}

/// Splits received bytes into frames, after checking the other side's
/// preamble. Feed it bytes as they arrive with [`Decoder::push`], then take
/// frames with [`Decoder::next_frame`] until it returns `Ok(None)`.
#[derive(Debug, Default)]
pub struct Decoder {
    buf: Vec<u8>,
    /// Bytes of `buf` already consumed.
    start: usize,
    preamble: bool,
    failed: Option<FrameError>,
}

impl Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, bytes: &[u8]) {
        if self.start > 0 && self.start >= self.buf.len() / 2 {
            self.buf.drain(..self.start);
            self.start = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    fn fail(&mut self, error: FrameError) -> Result<Option<Frame>, FrameError> {
        self.failed = Some(error.clone());
        Err(error)
    }

    /// The next complete frame, `Ok(None)` when more bytes are needed. After
    /// an error every later call returns the same error.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FrameError> {
        if let Some(error) = &self.failed {
            return Err(error.clone());
        }
        loop {
            let rest = &self.buf[self.start..];
            if !self.preamble {
                // A wrong magic fails as soon as the first bytes disagree.
                let known = rest.len().min(6);
                if rest[..known] != PREAMBLE[..known] {
                    return self.fail(FrameError::BadPreamble);
                }
                if rest.len() < PREAMBLE.len() {
                    return Ok(None);
                }
                let version = u16::from_be_bytes([rest[6], rest[7]]);
                if version != ENVELOPE_VERSION {
                    return self.fail(FrameError::Envelope(version));
                }
                self.preamble = true;
                self.start += PREAMBLE.len();
                continue;
            }
            if rest.len() < 4 {
                return Ok(None);
            }
            let length = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
            // Checked before the body arrives, so a bad length never makes
            // the decoder wait for or hold gigabytes.
            if !(HEADER_LENGTH..=MAX_LENGTH).contains(&length) {
                return self.fail(FrameError::Length(length));
            }
            let total = 4 + usize::try_from(length).expect("checked against MAX_LENGTH above");
            if rest.len() < total {
                return Ok(None);
            }
            let ty = rest[4];
            let stream = u32::from_be_bytes([rest[5], rest[6], rest[7], rest[8]]);
            let payload = rest[4 + HEADER..total].to_vec();
            self.start += total;
            match ty {
                TYPE_CONTROL => {
                    if stream != 0 {
                        return self.fail(FrameError::ControlStream(stream));
                    }
                    return match parse_control(&payload) {
                        Ok(map) => Ok(Some(Frame::Control(map))),
                        Err(error) => self.fail(error),
                    };
                }
                TYPE_DATA => {
                    if stream == 0 {
                        return self.fail(FrameError::DataOnStreamZero);
                    }
                    return Ok(Some(Frame::Data { stream, payload }));
                }
                ty if ty >= FIRST_IGNORABLE => {}
                ty => return self.fail(FrameError::UnknownType(ty)),
            }
        }
    }
}

fn parse_control(payload: &[u8]) -> Result<Map<String, Value>, FrameError> {
    let text = std::str::from_utf8(payload).map_err(|error| FrameError::BadControl(error.to_string()))?;
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(FrameError::BadControl("not an object".into())),
        Err(error) => Err(FrameError::BadControl(error.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => unreachable!(),
        }
    }

    fn decoder_after_preamble() -> Decoder {
        let mut decoder = Decoder::new();
        decoder.push(&PREAMBLE);
        decoder
    }

    fn raw(length: u32, ty: u8, stream: u32, payload: &[u8]) -> Vec<u8> {
        let mut out = length.to_be_bytes().to_vec();
        out.push(ty);
        out.extend_from_slice(&stream.to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn the_limits_in_both_types_agree() {
        assert_eq!(usize::try_from(HEADER_LENGTH), Ok(HEADER));
        assert_eq!(usize::try_from(MAX_LENGTH), Ok(MAX_PAYLOAD + HEADER));
    }

    #[test]
    fn preamble_is_scryne_then_version_one() {
        assert_eq!(&PREAMBLE[..6], b"SCRYNE");
        assert_eq!(u16::from_be_bytes([PREAMBLE[6], PREAMBLE[7]]), 1);
    }

    #[test]
    fn frames_round_trip_split_at_every_byte() {
        let control = object(json!({"t": "ping", "id": 7}));
        let mut bytes = PREAMBLE.to_vec();
        bytes.extend(encode_control(&control).unwrap());
        bytes.extend(encode_data(3, b"hello").unwrap());
        for split in 0..=bytes.len() {
            let mut decoder = Decoder::new();
            let mut frames = Vec::new();
            for part in [&bytes[..split], &bytes[split..]] {
                decoder.push(part);
                while let Some(frame) = decoder.next_frame().unwrap() {
                    frames.push(frame);
                }
            }
            assert_eq!(
                frames,
                [Frame::Control(control.clone()), Frame::Data { stream: 3, payload: b"hello".to_vec() }],
                "split at {split}"
            );
        }
    }

    #[test]
    fn length_counts_type_stream_and_payload() {
        let frame = encode_data(1, b"abc").unwrap();
        assert_eq!(&frame[..4], &8u32.to_be_bytes());
        assert_eq!(frame[4], TYPE_DATA);
        assert_eq!(&frame[5..9], &1u32.to_be_bytes());
    }

    #[test]
    fn payload_limit_is_one_mebibyte() {
        assert!(encode_data(1, &vec![0; MAX_PAYLOAD]).is_ok());
        assert_eq!(encode_data(1, &vec![0; MAX_PAYLOAD + 1]), Err(FrameError::TooLarge(MAX_PAYLOAD + 1)));
        let mut decoder = decoder_after_preamble();
        decoder.push(&raw(MAX_LENGTH, TYPE_DATA, 1, &[]));
        assert_eq!(decoder.next_frame(), Ok(None), "a full-size frame waits for its body");
        let mut decoder = decoder_after_preamble();
        decoder.push(&(MAX_LENGTH + 1).to_be_bytes());
        assert_eq!(decoder.next_frame(), Err(FrameError::Length(MAX_LENGTH + 1)));
    }

    #[test]
    fn length_below_header_is_malformed() {
        let mut decoder = decoder_after_preamble();
        decoder.push(&4u32.to_be_bytes());
        assert_eq!(decoder.next_frame(), Err(FrameError::Length(4)));
    }

    #[test]
    fn bad_preamble_fails_on_the_first_wrong_byte() {
        let mut decoder = Decoder::new();
        decoder.push(b"SCX");
        assert_eq!(decoder.next_frame(), Err(FrameError::BadPreamble));
        let mut decoder = Decoder::new();
        decoder.push(b"SCRYNE\0\x02");
        assert_eq!(decoder.next_frame(), Err(FrameError::Envelope(2)));
    }

    #[test]
    fn types_two_to_127_must_be_understood() {
        for ty in [2u8, 127] {
            let mut decoder = decoder_after_preamble();
            decoder.push(&raw(5, ty, 0, &[]));
            assert_eq!(decoder.next_frame(), Err(FrameError::UnknownType(ty)));
        }
    }

    #[test]
    fn types_128_and_up_are_skipped() {
        let mut decoder = decoder_after_preamble();
        decoder.push(&raw(7, 128, 9, b"xy"));
        decoder.push(&raw(5, 255, 0, &[]));
        decoder.push(&encode_data(2, b"z").unwrap());
        assert_eq!(decoder.next_frame(), Ok(Some(Frame::Data { stream: 2, payload: b"z".to_vec() })));
    }

    #[test]
    fn control_is_on_stream_zero_and_data_is_not() {
        let mut decoder = decoder_after_preamble();
        decoder.push(&raw(7, TYPE_CONTROL, 1, b"{}"));
        assert_eq!(decoder.next_frame(), Err(FrameError::ControlStream(1)));
        let mut decoder = decoder_after_preamble();
        decoder.push(&raw(5, TYPE_DATA, 0, &[]));
        assert_eq!(decoder.next_frame(), Err(FrameError::DataOnStreamZero));
        assert_eq!(encode_data(0, b""), Err(FrameError::DataOnStreamZero));
    }

    #[test]
    fn control_payload_is_a_utf8_json_object() {
        for payload in [&b"[1]"[..], b"{\"t\":", b"{\"t\":\"\xff\"}", b"\"x\""] {
            let mut decoder = decoder_after_preamble();
            decoder.push(&raw(5 + u32::try_from(payload.len()).unwrap(), TYPE_CONTROL, 0, payload));
            assert!(matches!(decoder.next_frame(), Err(FrameError::BadControl(_))), "{payload:?}");
        }
    }

    #[test]
    fn errors_stick() {
        let mut decoder = Decoder::new();
        decoder.push(b"nope");
        assert!(decoder.next_frame().is_err());
        decoder.push(&PREAMBLE);
        assert_eq!(decoder.next_frame(), Err(FrameError::BadPreamble));
    }
}
