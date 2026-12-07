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

/// Where an open file is now: the path the operating system gives for the
/// handle, every link resolved. Scope and root checks use it, so a link
/// swapped after a path check cannot redirect what was opened.
pub fn handle_path(file: &File) -> io::Result<PathBuf> {
    native::fs::handle_path(file)
}

/// The native identity of the entry at `path` itself, not following a
/// final link: the link's own identity when it is one.
pub fn entry_id(path: &Path) -> io::Result<String> {
    native::fs::entry_id(path)
}

/// Writes `source` to a new file in `dir` and makes it durable, with the
/// permissions and owner of `like` when given. A permission or owner that
/// cannot be kept fails rather than changing silently.
pub fn stage(dir: &Path, source: &mut dyn Read, like: Option<&std::fs::Metadata>) -> io::Result<PathBuf> {
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    let staged = dir.join(format!(".scryne-{:016x}.tmp", u64::from_le_bytes(random)));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&staged)?;
        io::copy(source, &mut file)?;
        if let Some(like) = like {
            native::fs::preserve(&file, like)?;
        }
        file.sync_all()
    })();
    match result {
        Ok(()) => Ok(staged),
        Err(error) => {
            let _ = std::fs::remove_file(&staged);
            Err(error)
        }
    }
}

/// The filesystem as the file services use it. Each method has the native
/// behavior; a test overrides one to inject a failure or a race at that
/// boundary.
pub trait Disk: Send + Sync {
    /// The final target of `path`, every link followed.
    fn resolve(&self, path: &Path) -> io::Result<PathBuf> {
        resolve(path)
    }

    fn case_sensitive(&self, dir: &Path) -> io::Result<bool> {
        case_sensitive(dir)
    }

    /// Opens a file to read, following links.
    fn open(&self, path: &Path) -> io::Result<File> {
        File::open(path)
    }

    /// Called during an observation, between its first stamp and its read.
    fn reading(&self, _path: &Path) {}

    fn stage(&self, dir: &Path, source: &mut dyn Read, like: Option<&std::fs::Metadata>) -> io::Result<PathBuf> {
        stage(dir, source, like)
    }

    fn publish_replace(&self, staged: &Path, target: &Path) -> io::Result<()> {
        publish_replace(staged, target)
    }

    fn publish_create(&self, staged: &Path, target: &Path) -> io::Result<()> {
        publish_create(staged, target)
    }

    /// Keeps recovery bytes in the daemon's protected storage.
    fn keep(&self, path: &Path, source: &mut dyn Read) -> io::Result<u64> {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
        let copied = io::copy(source, &mut file)?;
        file.sync_all()?;
        Ok(copied)
    }
}

/// The operating system's filesystem.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDisk;

impl Disk for NativeDisk {}

/// Starts `exe` with `args` detached from this process: no terminal, its
/// own session or process group, outside this process's job on Windows.
pub fn spawn_detached(exe: &Path, args: &[&str]) -> io::Result<Detached> {
    native::launch::spawn_detached(exe, args).map(Detached)
}

/// As [`spawn_detached`], inside a `systemd-run --user --scope`; Linux only.
pub fn spawn_in_scope(exe: &Path, args: &[&str]) -> io::Result<Detached> {
    native::launch::spawn_in_scope(exe, args).map(Detached)
}

/// A daemon being started, until it answers or exits.
pub struct Detached(native::launch::Process);

impl Detached {
    /// Whether it has exited, without waiting.
    pub fn has_exited(&mut self) -> io::Result<bool> {
        native::launch::has_exited(&mut self.0)
    }
}

/// Detaches this process from the terminal and session that started it.
pub fn detach_self() -> io::Result<()> {
    native::launch::detach_self()
}

/// This machine's name, for telling a program's local directory reports
/// from remote ones; empty when it cannot be read.
pub fn host_name() -> String {
    native::host_name()
}

/// Points this process's stderr at `file`.
pub fn redirect_stderr(file: &File) -> io::Result<()> {
    native::launch::redirect_stderr(file)
}
