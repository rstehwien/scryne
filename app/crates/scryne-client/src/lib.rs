//! The client core every Scryne client shares. It owns no sockets, threads,
//! clocks, storage or rendering: a host adapter feeds it transport events
//! and the time, and carries out what it asks. It builds for native targets
//! and `wasm32-unknown-unknown`.

pub mod backoff;
pub mod connection;
pub mod files;
pub mod input;
pub mod light;
pub mod pending;
pub mod pool;
pub mod settings;
pub mod sync;
pub mod terminal;
pub mod wasm;

pub use connection::{Config, Connection, Lost, Output, State};
