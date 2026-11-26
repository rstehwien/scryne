//! scryned application protocol 0.2 (`docs/scryned-protocol.md`): the
//! JSON-RPC profile, every method's parameters and results, events,
//! `screen-v1`, binary frames and the limit table. No I/O: it builds for
//! native targets and `wasm32-unknown-unknown`.

pub mod descriptor;
pub mod events;
pub mod frame;
pub mod json;
pub mod limits;
pub mod methods;
pub mod rows;
pub mod rpc;
pub mod screen;
pub mod types;

pub use limits::Limits;
pub use types::{Count, Digest, Id, Location, Object, Revision, Time, U64, VERSION, Version};

/// The WebSocket subprotocol.
pub const SUBPROTOCOL: &str = "scryne.rpc";
/// The upgrade path.
pub const PATH: &str = "/rpc";
