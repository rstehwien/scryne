//! The one copy engine `file.copy` and moves across filesystems share. The
//! source is walked first, never following a link; each entry is then
//! copied into a staged entry beside the destination: folders created,
//! files written as they are read and hashed, links made as links, and any
//! other entry skipped. Each file's stamp is taken before and after it is
//! read, so a file that changes while it is copied fails the copy. The
//! staged entry is published at the destination without replacing
//! anything; a stop or a failure before then removes it.

use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Disposition, Hasher, Location, Progress};
use serde_json::json;

use super::{Files, fs_error};
use crate::names;
use crate::ops::{Control, Failure, Stop};
use crate::platform::{self, Stamp};

/// What a copy is for. A move also keeps each file's modification time,
/// reads each copied file again to compare its digest, and checks that the
/// source is still as it was copied before anything is published.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Copy,
    Move,
}

/// An entry as the walk found it, and as a move checks it again.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
    Folder,
    /// A regular file and its stamp when it was read.
    File(Option<Stamp>),
    /// A link and its target text.
    Link(PathBuf),
    /// Neither a file, a folder nor a link: skipped.
    Other,
}

/// One entry of the source, relative to it; the source itself is empty.
struct Item {
    relative: PathBuf,
    meta: Metadata,
    seen: Seen,
}

/// A copy staged beside its destination.
pub struct Staged {
    /// The staged entry, in the destination's folder.
    pub path: PathBuf,
    /// Entries not copied, relative to the source.
    pub skipped: Vec<PathBuf>,
    /// What was copied, for a move's last check of its source.
    copied: Vec<(PathBuf, Seen)>,
}

/// How far a copy has come.
#[derive(Default)]
struct Tally {
    entries: u64,
    entries_total: u64,
    bytes: u64,
    bytes_total: u64,
}

/// Bytes as the kibibytes `file.copy` progress counts, rounded up.
fn kib(bytes: u64) -> u32 {
    u32::try_from(bytes.div_ceil(1024)).unwrap_or(u32::MAX)
}

impl Tally {
    fn report(&self, control: &Control) {
        control.progress(Progress {
            done: kib(self.bytes),
            total: Some(kib(self.bytes_total)),
            message: format!(
                "Copied {} of {} entries, {} of {} bytes",
                self.entries, self.entries_total, self.bytes, self.bytes_total
            ),
        });
    }
}

/// A source file as a copy reads it: hashed, counted, and stopped at the
/// next read once the operation should stop.
struct Reading<'a> {
    file: File,
    hasher: Hasher,
    control: &'a Control,
    tally: &'a mut Tally,
    stopped: Option<Stop>,
}

impl Read for Reading<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if let Some(stop) = self.control.stop() {
            self.stopped = Some(stop);
            return Err(io::Error::other("the copy stopped"));
        }
        let read = self.file.read(buffer)?;
        self.hasher.update(&buffer[..read]);
        self.tally.bytes += u64::try_from(read).expect("a read fits u64");
        self.tally.report(self.control);
        Ok(read)
    }
}

/// The entry `relative` names below `base`; `base` itself when empty, with
/// no separator after it.
fn under(base: &Path, relative: &Path) -> PathBuf {
    if relative.as_os_str().is_empty() { base.to_path_buf() } else { base.join(relative) }
}

/// `location` with the names of `relative` after it.
pub fn location_in(location: &Location, relative: &Path) -> Location {
    let mut location = location.clone();
    location.segments.extend(relative.components().map(|part| names::name(part.as_os_str())));
    location
}

/// A filesystem failure at the entry `location` names, which its details
/// add to the native diagnostic and reason.
fn failed_at(error: &io::Error, location: &Location) -> Failure {
    let mut failed = fs_error(error, "Copying");
    if let Some(data) = &mut failed.data {
        data.details.get_or_insert_default().insert("location".into(), json!(location));
    }
    Failure::Error(failed)
}

fn changed_while_copied(location: &Location) -> RpcError {
    RpcError::app(ErrorKind::Conflict, "The source changed while it was copied")
        .with_details(json!({"location": location}))
}

/// What the entry at `path` is, without following a final link.
fn seen(path: &Path, meta: &Metadata) -> io::Result<Seen> {
    let kind = meta.file_type();
    Ok(if kind.is_symlink() {
        Seen::Link(std::fs::read_link(path)?)
    } else if kind.is_dir() {
        Seen::Folder
    } else if kind.is_file() {
        Seen::File(None)
    } else {
        Seen::Other
    })
}

/// Every entry at and below `from`, a folder before what it holds, names
/// in order; no link is followed.
fn walk(control: &Control, from: &Path, source: &Location) -> Result<Vec<Item>, Failure> {
    let mut items = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        if let Some(stop) = control.stop() {
            return Err(Failure::Stopped(stop));
        }
        let path = under(from, &relative);
        let failed = |error: &io::Error| failed_at(error, &location_in(source, &relative));
        let meta = std::fs::symlink_metadata(&path).map_err(|error| failed(&error))?;
        let found = seen(&path, &meta).map_err(|error| failed(&error))?;
        if found == Seen::Folder {
            let mut children = std::fs::read_dir(&path)
                .and_then(|entries| {
                    entries.map(|entry| entry.map(|entry| entry.file_name())).collect::<Result<Vec<_>, _>>()
                })
                .map_err(|error| failed(&error))?;
            children.sort();
            pending.extend(children.into_iter().rev().map(|name| relative.join(name)));
        }
        items.push(Item { relative, meta, seen: found });
    }
    Ok(items)
}

/// A random name for a staged entry; saves stage under the same pattern.
fn staged_name() -> String {
    let mut random = [0; 8];
    getrandom::fill(&mut random).expect("the OS random source works");
    format!(".scryne-{:016x}.tmp", u64::from_le_bytes(random))
}

impl Files {
    /// Copies the entry at `from`, which `source` names, to a new staged
    /// entry in `dir`, the folder that will hold the copy. A stop or a
    /// failure removes what was staged and leaves the disposition at
    /// `before`.
    pub fn stage_copy(
        &self,
        control: &Control,
        (from, source): (&Path, &Location),
        dir: &Path,
        purpose: Purpose,
        before: Disposition,
    ) -> Result<Staged, Failure> {
        let items = walk(control, from, source)?;
        if items[0].seen == Seen::Other {
            return Err(Failure::Error(RpcError::app(
                ErrorKind::Unsupported,
                "Only files, folders and links are copied",
            )));
        }
        let mut tally = Tally {
            entries_total: u64::try_from(items.len()).expect("a count fits u64"),
            bytes_total: items.iter().filter(|item| item.meta.is_file()).map(|item| item.meta.len()).sum(),
            ..Tally::default()
        };
        tally.report(control);
        let path = dir.join(staged_name());
        control.effects(if before == Disposition::None { Disposition::Partial } else { before });
        let mut staged = Staged { path, skipped: Vec::new(), copied: Vec::new() };
        match self.copy_items(control, (from, source), &items, &mut staged, (purpose, &mut tally)) {
            Ok(()) => Ok(staged),
            Err(failure) => Err(self.discard(control, &staged.path, before, failure)),
        }
    }

    fn copy_items(
        &self,
        control: &Control,
        (from, source): (&Path, &Location),
        items: &[Item],
        staged: &mut Staged,
        (purpose, tally): (Purpose, &mut Tally),
    ) -> Result<(), Failure> {
        for item in items {
            if let Some(stop) = control.stop() {
                return Err(Failure::Stopped(stop));
            }
            let (path, target) = (under(from, &item.relative), under(&staged.path, &item.relative));
            let at = || location_in(source, &item.relative);
            let failed = |error: &io::Error| failed_at(error, &at());
            let copied = match &item.seen {
                Seen::Folder => std::fs::create_dir(&target).map(|()| Seen::Folder).map_err(|error| failed(&error))?,
                Seen::File(_) => self.copy_file(control, (&path, &target), item, purpose, tally, &at)?,
                Seen::Link(text) => {
                    self.disk.copy_link(&path, &target).map_err(|error| failed(&error))?;
                    Seen::Link(text.clone())
                }
                Seen::Other => {
                    staged.skipped.push(item.relative.clone());
                    Seen::Other
                }
            };
            staged.copied.push((item.relative.clone(), copied));
            tally.entries += 1;
            tally.report(control);
        }
        // A folder's own permissions last, so a read-only one still took
        // what it holds.
        for item in items.iter().rev().filter(|item| item.seen == Seen::Folder) {
            platform::folder_permissions(&under(&staged.path, &item.relative), &item.meta)
                .map_err(|error| failed_at(&error, &location_in(source, &item.relative)))?;
        }
        Ok(())
    }

    /// Copies one regular file: the file opened must be the entry the walk
    /// found, and its stamp must not change while it is read.
    fn copy_file(
        &self,
        control: &Control,
        (path, target): (&Path, &Path),
        item: &Item,
        purpose: Purpose,
        tally: &mut Tally,
        at: &dyn Fn() -> Location,
    ) -> Result<Seen, Failure> {
        let failed = |error: &io::Error| failed_at(error, &at());
        let file = self.disk.open(path).map_err(|error| failed(&error))?;
        let before = platform::stamp(&file).map_err(|error| failed(&error))?;
        // A link that took the walked file's place is not followed.
        if platform::entry_id(path).map_err(|error| failed(&error))? != before.native_id {
            return Err(Failure::Error(changed_while_copied(&at())));
        }
        let modified = if purpose == Purpose::Move { item.meta.modified().ok() } else { None };
        let mut reading = Reading { file, hasher: Hasher::default(), control, tally, stopped: None };
        let written = self.disk.write_new(target, &mut reading, &item.meta, modified);
        if let Some(stop) = reading.stopped {
            return Err(Failure::Stopped(stop));
        }
        written.map_err(|error| failed(&error))?;
        let after = platform::stamp(&reading.file).map_err(|error| failed(&error))?;
        if after != before {
            return Err(Failure::Error(changed_while_copied(&at())));
        }
        let digest = reading.hasher.finish();
        if purpose == Purpose::Move && digest_of(target).map_err(|error| failed(&error))? != digest {
            return Err(Failure::Error(
                RpcError::app(ErrorKind::Io, "A copied file does not read back as its source")
                    .with_details(json!({"location": at(), "reason": "io"})),
            ));
        }
        Ok(Seen::File(Some(before)))
    }

    /// Removes a staged copy after `failure`: the disposition goes back to
    /// `before`, or stays partial with the failure saying what was left.
    pub fn discard(&self, control: &Control, staged: &Path, before: Disposition, failure: Failure) -> Failure {
        match self.disk.remove(staged) {
            Ok(()) => {
                control.effects(before);
                failure
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                control.effects(before);
                failure
            }
            Err(error) => {
                control.effects(Disposition::Partial);
                crate::log!("a partial copy {} could not be removed: {error}", staged.display());
                match failure {
                    Failure::Error(failed) => {
                        let message = format!("{}; the partial copy could not be removed: {error}", failed.message);
                        Failure::Error(RpcError { message, ..failed })
                    }
                    other => other,
                }
            }
        }
    }

    /// Whether the source at `from` is still what `staged` copied: the
    /// same entries, each file at the stamp it was read at.
    pub fn still_as_copied(
        &self,
        control: &Control,
        from: &Path,
        source: &Location,
        staged: &Staged,
    ) -> Result<bool, Failure> {
        let items = walk(control, from, source)?;
        if items.len() != staged.copied.len() {
            return Ok(false);
        }
        for (item, (relative, copied)) in items.iter().zip(&staged.copied) {
            let now = match &item.seen {
                Seen::File(_) => {
                    let stamp = self.disk.open(&under(from, relative)).and_then(|file| platform::stamp(&file)).ok();
                    Seen::File(stamp)
                }
                other => other.clone(),
            };
            if &item.relative != relative || &now != copied {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The SHA-256 of the file at `path`, read whole.
fn digest_of(path: &Path) -> io::Result<Digest> {
    let mut file = File::open(path)?;
    let mut hasher = Hasher::default();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok(hasher.finish()),
            Ok(read) => hasher.update(&buffer[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}
