//! The harness for Scryne's integration tests: every test that starts a
//! built program, or more than one Scryne program, lives in this crate's
//! `tests/` and uses it.
//!
//! - [`World`]: temporary daemon and client directories and the environment
//!   every program a test starts gets; `scry` run with a time limit, or
//!   spawned as a [`Spawned`] child that is killed if the test fails.
//! - [`serve`], [`ChildDaemon`] and [`Detached`]: a daemon in this process,
//!   `scryned serve` as a child, and the daemon `scryned start` launched.
//! - [`programs`]: the built `scry` and `scryned` (built once per test
//!   process, or from `SCRYNE_TEST_BIN`), the WebAssembly client core, the
//!   host's tools, and the repository's files (from `SCRYNE_TEST_ROOT` in
//!   the test bundle).
//! - [`require`]: a missing host program skips a test, unless
//!   `SCRYNE_TEST_REQUIRE` names it.
//! - [`Forwarder`], [`Sshd`] and [`container`]: a cuttable TCP route, an
//!   unprivileged `sshd`, and `scryned` in a container.
//! - [`Watched`]: a child's output, waited on for text.
//! - [`Tty`]: a program in a terminal session of a temporary daemon, its
//!   screen read as the daemon's rows ([`Shot`]) and driven with [`Key`]s,
//!   pastes, mouse reports and resizes.
//! - [`Sandbox`]: the TUI sandbox's two workspaces and a host for `scry tui`.
//! - [`inprocess`]: `scry tui`'s model driven in this process against
//!   daemons here, its copies read back from the OSC 52 bytes written.
//! - [`capture`] and [`html`]: review captures, scripts in `captures/` that
//!   drive `scry tui` and capture its screen, rendered as HTML into one page.

pub mod capture;
pub mod containers;
pub mod daemons;
pub mod forward;
pub mod html;
pub mod inprocess;
pub mod keys;
pub mod process;
pub mod programs;
pub mod require;
pub mod sandbox;
pub mod shot;
#[cfg(unix)]
pub mod sshd;
pub mod terminal;
pub mod watch;
pub mod world;

pub use containers::{Container, container};
#[cfg(target_os = "linux")]
pub use daemons::stop_detached;
#[cfg(unix)]
pub use daemons::stop_logged;
pub use daemons::{ChildDaemon, Detached, InProcess, serve, settings, stop_children};
pub use forward::Forwarder;
pub use keys::{Button, Key, Pointer};
pub use process::{Spawned, appears, code, err, exit_within, fields, free_port, git, gone, out, output_within};
#[cfg(unix)]
pub use process::{alive, ends, kill_helper, reap};
pub use programs::{bin_dir, crate_dir, find, fixtures, repo_root, scry, scryned, wasm};
pub use sandbox::Sandbox;
pub use shot::Shot;
#[cfg(unix)]
pub use sshd::Sshd;
pub use terminal::{Launch, Tty};
pub use watch::Watched;
pub use world::World;
