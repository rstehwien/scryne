//! I/O for scryned's Rust clients (spec 011 R1.1, R6.1): where a daemon's
//! files and socket are, and a blocking connection to its local socket.

pub mod local;
pub mod paths;

pub use local::{Link, LinkError};
pub use paths::{runtime_dir, socket_path, state_dir};
