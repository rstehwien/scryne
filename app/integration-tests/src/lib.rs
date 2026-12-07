//! The harness for Scryne's integration tests: every test that starts a
//! built program, or more than one Scryne program, lives in this crate's
//! `tests/` and uses it.
//!
//! - [`World`]: temporary daemon and client directories and the environment
//!   every program a test starts gets.
//! - [`serve`], [`ChildDaemon`] and [`Detached`]: a daemon in this process,
//!   `scryned serve` as a child, and the daemon `scryned start` launched.
//! - [`programs`]: the built `scry` and `scryned` (built once per test
//!   process, or from `SCRYNE_TEST_BIN`), the host's tools, and the fixtures.
//! - [`require`]: a missing host program skips a test, unless
//!   `SCRYNE_TEST_REQUIRE` names it.
//! - [`Forwarder`], [`Sshd`] and [`container`]: a cuttable TCP route, an
//!   unprivileged `sshd`, and `scryned` in a container.
//! - [`Watched`]: a child's output, waited on for text.

pub mod containers;
pub mod daemons;
pub mod forward;
pub mod process;
pub mod programs;
pub mod require;
#[cfg(unix)]
pub mod sshd;
pub mod watch;
pub mod world;

pub use containers::{Container, container};
#[cfg(target_os = "linux")]
pub use daemons::stop_detached;
pub use daemons::{ChildDaemon, Detached, InProcess, serve, stop_children, until_answering};
pub use forward::Forwarder;
#[cfg(unix)]
pub use process::{alive, ends, kill_helper, reap};
pub use process::{appears, code, err, exit_within, fields, free_port, git, gone, out};
pub use programs::{bin_dir, find, fixtures, repo_root, scry, scryned};
#[cfg(unix)]
pub use sshd::Sshd;
pub use watch::Watched;
pub use world::World;
