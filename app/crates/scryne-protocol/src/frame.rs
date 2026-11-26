//! The 16-byte binary frame header that carries stream bytes: one
//! WebSocket binary message is one frame.

use std::fmt;

/// The header's length.
pub const HEADER: usize = 16;
/// The one envelope version.
pub const FRAME_VERSION: u8 = 1;
/// The flag that ends a finite stream.
pub const FINAL: u8 = 1;

/// A frame, borrowing its payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    pub stream: u32,
    /// The payload's byte offset in the stream.
    pub offset: u64,
    pub last: bool,
    pub payload: &'a [u8],
}

/// Why a binary message is not a frame. [`FrameError::TooBig`] closes with
/// 1009, the rest with 1002.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    Short(usize),
    Version(u8),
    Flags(u8),
    Reserved,
    StreamZero,
    TooBig(usize),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Short(n) => write!(f, "{n}-byte binary message is shorter than the frame header"),
            Self::Version(v) => write!(f, "frame version {v} is not 1"),
            Self::Flags(flags) => write!(f, "frame flags {flags:#04x} are invalid"),
            Self::Reserved => f.write_str("reserved frame bytes are not zero"),
            Self::StreamZero => f.write_str("stream number 0 is invalid"),
            Self::TooBig(n) => write!(f, "{n}-byte payload exceeds binaryPayloadBytes"),
        }
    }
}

impl std::error::Error for FrameError {}

impl FrameError {
    pub fn close_code(&self) -> crate::rpc::CloseCode {
        match self {
            Self::TooBig(_) => crate::rpc::CloseCode::TooBig,
            _ => crate::rpc::CloseCode::Protocol,
        }
    }
}

impl<'a> Frame<'a> {
    /// Reads a frame whose payload is at most `max_payload` bytes.
    pub fn decode(bytes: &'a [u8], max_payload: usize) -> Result<Self, FrameError> {
        if bytes.len() < HEADER {
            return Err(FrameError::Short(bytes.len()));
        }
        if bytes[0] != FRAME_VERSION {
            return Err(FrameError::Version(bytes[0]));
        }
        if bytes[1] & !FINAL != 0 {
            return Err(FrameError::Flags(bytes[1]));
        }
        if bytes[2] != 0 || bytes[3] != 0 {
            return Err(FrameError::Reserved);
        }
        let stream = u32::from_be_bytes(bytes[4..8].try_into().expect("four bytes"));
        if stream == 0 {
            return Err(FrameError::StreamZero);
        }
        let payload = &bytes[HEADER..];
        if payload.len() > max_payload {
            return Err(FrameError::TooBig(payload.len()));
        }
        let offset = u64::from_be_bytes(bytes[8..16].try_into().expect("eight bytes"));
        Ok(Self { stream, offset, last: bytes[1] == FINAL, payload })
    }

    /// The frame as one binary message.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER + self.payload.len());
        out.extend_from_slice(&[FRAME_VERSION, u8::from(self.last), 0, 0]);
        out.extend_from_slice(&self.stream.to_be_bytes());
        out.extend_from_slice(&self.offset.to_be_bytes());
        out.extend_from_slice(self.payload);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_newline_frame() {
        let bytes = [1, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0x0a];
        let frame = Frame::decode(&bytes, 65536).unwrap();
        assert_eq!(frame, Frame { stream: 9, offset: 0, last: false, payload: b"\n" });
        assert_eq!(frame.encode(), bytes);
    }

    #[test]
    fn every_invalid_header_is_refused() {
        let good = Frame { stream: 3, offset: 7, last: true, payload: b"ab" }.encode();
        assert!(Frame::decode(&good, 2).is_ok());
        let with = |i: usize, b: u8| {
            let mut bad = good.clone();
            bad[i] = b;
            Frame::decode(&bad, 65536).unwrap_err()
        };
        assert_eq!(with(0, 2), FrameError::Version(2));
        assert_eq!(with(1, 2), FrameError::Flags(2));
        assert_eq!(with(2, 1), FrameError::Reserved);
        assert_eq!(with(7, 0), FrameError::StreamZero);
        assert_eq!(Frame::decode(&good[..15], 65536), Err(FrameError::Short(15)));
        assert_eq!(Frame::decode(&good, 1), Err(FrameError::TooBig(2)));
        assert_eq!(FrameError::TooBig(2).close_code().code(), 1009);
        assert_eq!(FrameError::Reserved.close_code().code(), 1002);
    }

    #[test]
    fn an_empty_final_frame_ends_a_stream() {
        let frame = Frame { stream: 1, offset: 3037, last: true, payload: b"" };
        assert_eq!(Frame::decode(&frame.encode(), 0).unwrap(), frame);
    }
}
