//! The daemon's platform adapters: terminals and their processes, protected
//! storage, filesystem publication and detached launch. Everything above
//! this module is the same on every operating system.
//!
//! Terminals are trait objects so services and tests can run against a
//! fake terminal on any platform; the rest are functions with one native
//! implementation per platform.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::term::Size;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

/// A program to start on a new terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub argv: Vec<String>,
    pub cwd: Option<PathBuf>,
    /// The program's whole environment; nothing is inherited.
    pub env: BTreeMap<String, String>,
    pub size: Size,
}

/// How a terminal's program ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExitStatus {
    pub code: Option<i32>,
    /// The signal's name, such as `SIGKILL`, on Unix.
    pub signal: Option<String>,
}

/// The terminal side the daemon keeps.
pub trait Terminal: Send + Sync {
    /// Tells the terminal, and so the program, its new size.
    fn resize(&self, size: Size) -> io::Result<()>;
}

/// The program on a terminal.
pub trait Process: Send {
    fn id(&self) -> u32;
    /// Blocks until the program exits.
    fn wait(&mut self) -> io::Result<ExitStatus>;
}

/// Ends every process a terminal started: its process group on Unix, its
/// job object on Windows.
pub trait Ender: Send + Sync {
    /// A graceful request (hangup), or with `force` an immediate kill.
    fn end(&self, force: bool) -> io::Result<()>;
}

/// A started terminal. `reader` and `writer` block, so each runs on its own
/// thread; a read returns 0 or an error once the program and its children
/// are gone.
pub struct Spawned {
    pub reader: Box<dyn Read + Send>,
    /// Writes may be short; a caller reports the unwritten rest.
    pub writer: Box<dyn Write + Send>,
    pub terminal: Box<dyn Terminal>,
    pub process: Box<dyn Process>,
    pub ender: Arc<dyn Ender>,
}

/// Starts terminals.
pub trait Terminals: Send + Sync {
    fn spawn(&self, launch: &Launch) -> io::Result<Spawned>;
}

/// The operating system's terminals: a Unix PTY, or a Windows pseudoconsole.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeTerminals;

impl Terminals for NativeTerminals {
    fn spawn(&self, launch: &Launch) -> io::Result<Spawned> {
        if launch.argv.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "argv is empty"));
        }
        native::pty::spawn(launch)
    }
}

/// Creates `dir` and its parents if needed, and makes sure only this user
/// can use it: mode 0700 owned by this user on Unix, a protected DACL for
/// this user's SID on Windows. A directory that is a link, or owned by
/// someone else, fails closed.
pub fn private_dir(dir: &Path) -> io::Result<()> {
    native::storage::private_dir(dir)
}

/// Writes `bytes` to `path` atomically, readable only by this user.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    native::storage::write_private(path, bytes)
}

/// Reads a file only this user can use, checking its owner and protection
/// on the opened handle, and refusing a link.
pub fn read_private(path: &Path) -> io::Result<Vec<u8>> {
    native::storage::read_private(path)
}

/// What a file looks like now, enough to tell whether it changed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stamp {
    pub length: u64,
    /// Modification and status-change times, in nanoseconds since the epoch.
    pub modified: i128,
    pub changed: i128,
    /// The inode or file index, as an opaque string.
    pub native_id: String,
}

/// The stamp of an open file.
pub fn stamp(file: &File) -> io::Result<Stamp> {
    native::fs::stamp(file)
}

/// The final target of `path` after every link in it is followed.
pub fn resolve(path: &Path) -> io::Result<PathBuf> {
    std::fs::canonicalize(path)
}

/// Moves `staged` over `target` atomically, replacing what is there.
pub fn publish_replace(staged: &Path, target: &Path) -> io::Result<()> {
    std::fs::rename(staged, target)
}

/// Moves `staged` to `target` atomically only if nothing is at `target`,
/// not even a dangling link: [`io::ErrorKind::AlreadyExists`] otherwise,
/// and [`io::ErrorKind::Unsupported`] where the filesystem cannot.
pub fn publish_create(staged: &Path, target: &Path) -> io::Result<()> {
    native::fs::publish_create(staged, target)
}

/// Whether names in `dir` are compared case-sensitively.
pub fn case_sensitive(dir: &Path) -> io::Result<bool> {
    native::fs::case_sensitive(dir)
}

/// Starts `exe` with `args` detached from this process: no terminal, its
/// own session or process group, outside this process's job on Windows.
pub fn spawn_detached(exe: &Path, args: &[&str]) -> io::Result<std::process::Child> {
    native::launch::spawn_detached(exe, args)
}

/// Detaches this process from the terminal and session that started it.
pub fn detach_self() -> io::Result<()> {
    native::launch::detach_self()
}

/// Points this process's stderr at `file`.
pub fn redirect_stderr(file: &File) -> io::Result<()> {
    native::launch::redirect_stderr(file)
}
