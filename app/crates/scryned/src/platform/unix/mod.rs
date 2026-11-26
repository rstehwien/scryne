//! Unix adapters: PTYs and process groups, mode-protected storage, and
//! `setsid` launch. Linux and macOS share them.

pub mod fs;
pub mod launch;
pub mod pty;
pub mod storage;
