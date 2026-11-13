//! What a session's output and input say it is doing (spec 006): the OSC
//! sequences it reads, its watch patterns and its status model. Shared by
//! the daemon, which owns each session's status, and the UI.

pub mod osc;
pub mod status;
pub mod watch;
