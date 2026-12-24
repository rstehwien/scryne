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

/// Whether the daemon's user has a desktop session `host.open` can reach,
/// where the platform says so directly: on macOS the user owns the console,
/// on Windows the daemon runs on a visible window station. Elsewhere the
/// display variables decide ([`crate::opener`]), and this is `true`.
pub fn desktop_session() -> bool {
    native::desktop_session()
}

/// Opens `path` with its default application through the Windows shell
/// (`ShellExecuteW`); other platforms run a program instead.
#[cfg(windows)]
pub fn shell_open(path: &Path) -> io::Result<()> {
    native::desktop::shell_open(path)
}

/// Only Windows opens through the shell.
#[cfg(not(windows))]
pub fn shell_open(_: &Path) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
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

/// Renames `from` to `to` atomically only if nothing is at `to`, not even a
/// dangling link: [`io::ErrorKind::AlreadyExists`] otherwise,
/// [`io::ErrorKind::CrossesDevices`] when they are on different
/// filesystems, and [`io::ErrorKind::Unsupported`] where the filesystem
/// cannot rename without replacing. A final link is renamed as a link.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    native::fs::rename_new(from, to)
}

/// Renames `from` to `to`, which names the same entry under the volume's
/// case rules: only the spelling changes.
pub fn rename_case(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to)
}

/// Moves the entry at `path` to the platform's Trash: the freedesktop Trash
/// on Linux (the home Trash, or `$topdir/.Trash-$uid` for another mount),
/// the macOS Trash through `NSFileManager`, the Windows Recycle Bin. A final
/// link goes as a link. [`io::ErrorKind::Unsupported`] where there is no
/// Trash to take it.
pub fn trash(path: &Path) -> io::Result<()> {
    let context = trash_context();
    // Its own thread: on Windows the crate initializes COM for the thread
    // it runs on, which must not be a pool thread other work shares.
    let item = path.to_path_buf();
    std::thread::spawn(move || context.delete(&item).map_err(|error| trash_error(&item, &error)))
        .join()
        .map_err(|_| io::Error::new(io::ErrorKind::Unsupported, "The Trash stopped unexpectedly"))?
}

/// The Finder method needs a signed-in desktop session; a daemon may have
/// none, so the macOS Trash is reached through `NSFileManager`.
#[cfg(target_os = "macos")]
fn trash_context() -> trash::TrashContext {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    let mut context = trash::TrashContext::default();
    context.set_delete_method(DeleteMethod::NsFileManager);
    context
}

#[cfg(not(target_os = "macos"))]
fn trash_context() -> trash::TrashContext {
    trash::TrashContext::default()
}

/// A Trash failure: the item's own absence or permission as they are, and
/// anything else as a Trash that cannot take it.
fn trash_error(item: &Path, error: &trash::Error) -> io::Error {
    #[cfg(all(unix, not(target_os = "macos")))]
    if let trash::Error::FileSystem { path, source } = error
        && (path == item || Some(path.as_path()) == item.parent())
        && matches!(source.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied)
    {
        return io::Error::new(source.kind(), format!("{}: {source}", path.display()));
    }
    io::Error::new(io::ErrorKind::Unsupported, format!("The Trash cannot take {}: {error}", item.display()))
}

/// Deletes the entry at `path` permanently: a folder with everything in it,
/// no link inside followed, and a final link as a link.
pub fn remove(path: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.is_dir() { std::fs::remove_dir_all(path) } else { native::fs::remove_entry(path, &meta) }
}

/// Creates a link at `to` with the target text of the link at `link`,
/// which is not followed: a link to a folder stays one on Windows.
pub fn copy_link(link: &Path, to: &Path) -> io::Result<()> {
    native::fs::copy_link(link, to)
}

/// Writes what `source` reads to a new file at `to`, which must not exist,
/// with the permissions of `like` and, when given, its modification time,
/// and makes it durable.
pub fn write_new(
    to: &Path,
    source: &mut dyn Read,
    like: &std::fs::Metadata,
    modified: Option<std::time::SystemTime>,
) -> io::Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    let mut buffer = vec![0; 256 * 1024];
    loop {
        let read = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        file.write_all(&buffer[..read])?;
    }
    if let Some(modified) = modified {
        // The data first, so no write after it moves the time again.
        file.sync_data()?;
        file.set_modified(modified)?;
    }
    file.set_permissions(like.permissions())?;
    file.sync_all()
}

/// Gives a copied folder the permissions of the folder `like` on Unix.
/// On Windows a folder's read-only attribute only marks it customized, and
/// the copy keeps the access control it inherits.
pub fn folder_permissions(dir: &Path, like: &std::fs::Metadata) -> io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    std::fs::set_permissions(dir, like.permissions())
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
    stage_as(dir, source, like, like.is_some())
}

/// [`stage`] for a new file only its owner may read.
pub fn stage_private(dir: &Path, source: &mut dyn Read) -> io::Result<PathBuf> {
    stage_as(dir, source, None, true)
}

/// With `private`, the file is its owner's alone from its creation on, until
/// it takes the permissions of `like`. Windows files take their folder's.
fn stage_as(dir: &Path, source: &mut dyn Read, like: Option<&std::fs::Metadata>, private: bool) -> io::Result<PathBuf> {
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
    let staged = dir.join(format!(".scryne-{:016x}.tmp", u64::from_le_bytes(random)));
    let result = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if private {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        let mut file = options.open(&staged)?;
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

    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        rename_new(from, to)
    }

    fn rename_case(&self, from: &Path, to: &Path) -> io::Result<()> {
        rename_case(from, to)
    }

    /// The platform Trash. Tests replace it: they never reach the user's.
    fn trash(&self, path: &Path) -> io::Result<()> {
        trash(path)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        remove(path)
    }

    /// A file a copy writes.
    fn write_new(
        &self,
        to: &Path,
        source: &mut dyn Read,
        like: &std::fs::Metadata,
        modified: Option<std::time::SystemTime>,
    ) -> io::Result<()> {
        write_new(to, source, like, modified)
    }

    /// A link a copy makes.
    fn copy_link(&self, link: &Path, to: &Path) -> io::Result<()> {
        copy_link(link, to)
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

/// The operating system's filesystem with a plain folder for the Trash:
/// what a daemon a test starts uses (`SCRYNED_TEST_TRASH_DIR`), so tests
/// never reach the user's Trash. An entry goes into `dir` under its own
/// name, or with `.2`, `.3` and so on after it when that is taken; a folder
/// on another filesystem cannot take it.
#[derive(Clone, Debug)]
pub struct FolderTrash {
    pub dir: PathBuf,
}

impl Disk for FolderTrash {
    fn trash(&self, path: &Path) -> io::Result<()> {
        std::fs::symlink_metadata(path)?;
        std::fs::create_dir_all(&self.dir)?;
        let name = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no name"))?;
        for n in 1..=1000 {
            let mut taken = name.to_os_string();
            if n > 1 {
                taken.push(format!(".{n}"));
            }
            match rename_new(path, &self.dir.join(taken)) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        format!("The test Trash {} is on another filesystem", self.dir.display()),
                    ));
                }
                other => return other,
            }
        }
        Err(io::Error::new(io::ErrorKind::Unsupported, "The test Trash holds too many of that name"))
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_trash_takes_entries_under_their_names_and_never_replaces() {
        let dir = std::env::temp_dir().join(format!("scryned-folder-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work").join("sub")).unwrap();
        let trash = FolderTrash { dir: dir.join("trash") };
        for text in ["one", "two"] {
            std::fs::write(dir.join("work").join("a.txt"), text).unwrap();
            trash.trash(&dir.join("work").join("a.txt")).unwrap();
        }
        trash.trash(&dir.join("work").join("sub")).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("trash").join("a.txt")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(dir.join("trash").join("a.txt.2")).unwrap(), "two");
        assert!(dir.join("trash").join("sub").is_dir());
        assert_eq!(std::fs::read_dir(dir.join("work")).unwrap().count(), 0);
        let missing = trash.trash(&dir.join("work").join("gone")).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Content that notes, as it is read, the modes of the files in `dir`.
    #[cfg(unix)]
    struct Watching<'a> {
        dir: &'a Path,
        modes: Vec<u32>,
    }

    #[cfg(unix)]
    impl Read for Watching<'_> {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            use std::os::unix::fs::PermissionsExt;
            for entry in std::fs::read_dir(self.dir)? {
                self.modes.push(entry?.metadata()?.permissions().mode() & 0o777);
            }
            Ok(0)
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_replacement_is_private_until_it_has_the_original_s_mode() {
        let dir = std::env::temp_dir().join(format!("scryned-stage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        private_dir(&dir).unwrap();
        let original = dir.join("secret");
        write_private(&original, b"old").unwrap();
        let like = std::fs::metadata(&original).unwrap();
        let mut source = Watching { dir: &dir, modes: Vec::new() };
        stage(&dir, &mut source, Some(&like)).unwrap();
        assert_eq!(source.modes, [0o600, 0o600]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
