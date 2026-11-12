//! The scryned protocol (spec 011 R2–R4): the envelope, control messages
//! and version rules. No I/O, so it builds for `wasm32-unknown-unknown`.

pub mod envelope;
pub mod message;
pub mod version;
pub mod writer;

pub use envelope::{Decoder, Frame, FrameError, PREAMBLE};
pub use message::*;
pub use version::{Level, PROTOCOL, ProtocolVersion, Update, agree_capabilities, negotiate};
pub use writer::Writer;
