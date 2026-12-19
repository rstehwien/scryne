//! scryned: the per-user daemon that owns a workspace's terminal and agent
//! sessions, files and shared state.

pub mod attention;
pub mod catalog;
pub mod cli;
pub mod credentials;
pub mod daemon;
pub mod detect;
pub mod environment;
pub mod files;
pub mod git;
pub mod journal;
pub mod launch;
pub mod log;
pub mod memory;
pub mod names;
pub mod opener;
pub mod ops;
pub mod paths;
pub mod platform;
pub mod previews;
pub mod search;
pub mod server;
pub mod service;
pub mod settings;
pub mod state;
pub mod term;
pub mod terminals;
pub mod tls;
pub mod workspace;
