//! I/O for scryned's Rust clients (spec 011 R1.1, R6, R7): where the
//! daemon lives, how it is started and stopped, and a blocking connection
//! to it over its local socket or a command.

pub mod launch;
pub mod link;
pub mod paths;
pub mod route;
pub mod stop;

pub use link::{Handshake, Link, LinkError};
pub use paths::{runtime_dir, socket_path, state_dir};
pub use route::{Route, RouteError, parse_route};
pub use stop::{list_sessions, session_line, stop};
