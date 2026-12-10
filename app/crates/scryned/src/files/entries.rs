//! `file.mkdir`, `file.rename` and `file.delete`: entries created, moved
//! and removed inside the registered roots. A location's parent is resolved
//! and must lie in a root; its final link is operated on as a link. Writers
//! of a name take its lock, a regular file is checked against its revision
//! under that lock, an existing destination conflicts unless `replace`
//! sends it to Trash, and a rename never replaces. Effects whose outcome
//! cannot be proved are `unknown`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use scryne_protocol::methods::{
    DeleteEffect, Deleted, EntryKind, FileDelete, FileMkdir, FileRename, MadeDirectory, MkdirEffect, RenameEffect,
    Renamed,
};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Disposition, Location, Revision};
use serde::Serialize;
use serde_json::{Value, json};

use super::observe::changed;
use super::{Files, Key, Place, fs_error, within};
use crate::names;
use crate::ops::{Control, Failure};
use crate::platform;
use crate::server::Shared;

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("results serialize")
}

fn stopped(control: &Control) -> Result<(), Failure> {
    control.stop().map_or(Ok(()), |stop| Err(Failure::Stopped(stop)))
}

fn outside() -> RpcError {
    RpcError::app(ErrorKind::Unsupported, "The location is outside every registered root")
}

fn a_root() -> RpcError {
    RpcError::invalid_params("A root itself is not created, renamed, moved or deleted here")
}

fn kind_of(meta: &std::fs::Metadata) -> EntryKind {
    let kind = meta.file_type();
    if kind.is_symlink() {
        EntryKind::Symlink
    } else if kind.is_dir() {
        EntryKind::Directory
    } else if kind.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    }
}

/// An existing entry where the request needs none, named by its location.
fn exists(location: &Location, meta: &std::fs::Metadata, message: &str) -> RpcError {
    RpcError::app(ErrorKind::Conflict, message).with_details(json!({"location": location, "kind": kind_of(meta)}))
}

/// The unknown outcome of an effect that failed without proof of what it
/// did.
fn unknown(error: &io::Error, what: &str) -> Failure {
    Failure::Unknown(RpcError::app(
        ErrorKind::UnknownOutcome,
        format!("{what} failed and its effect could not be proved: {error}"),
    ))
}

/// Whether the entry at `path` is still the one with identity `id`.
fn still(path: &Path, id: &str) -> bool {
    platform::entry_id(path).is_ok_and(|now| now == id)
}

/// `location` with its final name replaced by `name`.
fn renamed_to(location: &Location, name: &scryne_protocol::types::Name) -> Location {
    let mut location = location.clone();
    if let Some(last) = location.segments.last_mut() {
        *last = name.clone();
    }
    location
}

/// Recent renames, so a watch can report a location's entry as renamed to
/// where it went instead of deleted.
#[derive(Default)]
pub struct Moves(Mutex<std::collections::VecDeque<(PathBuf, PathBuf, std::time::Instant)>>);

/// How long, and how many, renames a watch can still follow.
const MOVES_KEPT: std::time::Duration = std::time::Duration::from_secs(10);
const MOVES: usize = 256;

impl Moves {
    fn record(&self, from: &Path, to: &Path) {
        let mut moves = self.0.lock().expect("moves lock");
        while moves.len() >= MOVES {
            moves.pop_front();
        }
        moves.push_back((from.to_path_buf(), to.to_path_buf(), std::time::Instant::now()));
    }

    /// The renames still followed, the latest last.
    pub fn recent(&self) -> Vec<(PathBuf, PathBuf)> {
        let mut moves = self.0.lock().expect("moves lock");
        moves.retain(|(_, _, at)| at.elapsed() < MOVES_KEPT);
        moves.iter().map(|(from, to, _)| (from.clone(), to.clone())).collect()
    }
}

impl Files {
    /// The entry `location` names, its parent resolved and inside a root,
    /// its final link not followed: the place and the entry's path.
    fn entry_at(&self, shared: &Shared, location: &Location) -> Result<(Place, PathBuf), RpcError> {
        let place = self.place(shared, location)?;
        if location.segments.is_empty() {
            return Err(a_root());
        }
        let name = place.entry.file_name().ok_or_else(a_root)?.to_os_string();
        let parent = place.entry.parent().ok_or_else(a_root)?;
        let dir = self.disk.resolve(parent).map_err(|error| fs_error(&error, "The parent folder"))?;
        if !dir.is_dir() {
            return Err(RpcError::app(ErrorKind::NotFound, "The parent is not a folder"));
        }
        if !Self::roots(shared).allows(&dir) {
            return Err(outside());
        }
        Ok((place, dir.join(name)))
    }

    /// Whether the file `place` names is still at `expected`: by its
    /// stamps when this incarnation minted the revision, by a fresh
    /// observation otherwise.
    fn at_revision(&self, place: &Place, expected: &Revision) -> Result<bool, RpcError> {
        if let Some(minted) = self.minted(expected) {
            let (target, file) = self.opened(place, None)?;
            let stamp = platform::stamp(&file).map_err(|error| fs_error(&error, "The file"))?;
            let entry = platform::entry_id(&place.entry).ok();
            return Ok(self.key(&target)? == minted.key
                && stamp == minted.stamp
                && entry.as_deref() == Some(minted.entry.as_str()));
        }
        let observed = self.observe(place, None, None, None)?;
        Ok(&self.mint(&observed) == expected)
    }

    /// The precondition on an entry: a regular file carries its revision
    /// and must still be at it; anything else may carry one only when the
    /// location still reads as that file.
    fn check_entry(
        &self,
        place: &Place,
        meta: &std::fs::Metadata,
        expected: Option<&Revision>,
    ) -> Result<(), RpcError> {
        match expected {
            // A folder, or a link that reaches no file, is at no revision.
            Some(_) if !std::fs::metadata(&place.entry).is_ok_and(|meta| meta.is_file()) => Err(changed(None)),
            Some(expected) => match self.at_revision(place, expected) {
                Ok(true) => Ok(()),
                Ok(false) => Err(self.conflict_now(place)),
                Err(error) => Err(error),
            },
            None if meta.is_file() => {
                let error = self.conflict_now(place);
                Err(RpcError { message: "A file needs its expectedRevision".into(), ..error })
            }
            None => Ok(()),
        }
    }

    /// Takes the writer locks of `keys` in one order, each once.
    fn lock_all(&self, keys: &[&Key]) -> Vec<Arc<Mutex<()>>> {
        let mut keys = keys.to_vec();
        keys.sort();
        keys.dedup();
        keys.into_iter().map(|key| self.lock(key)).collect()
    }

    /// `file.mkdir`: each missing folder is created inside the folder
    /// before it, which must be a folder in a root; an existing folder is
    /// `unchanged` and an existing entry of another kind conflicts.
    pub fn mkdir(&self, shared: &Shared, control: &Control, params: &FileMkdir) -> Result<Value, Failure> {
        let place = self.place(shared, &params.location)?;
        let root = shared.workspace.root_path(&place.location.root_id).ok_or_else(outside)?;
        let mut dir = self.disk.resolve(&root).map_err(|error| fs_error(&error, "The root"))?;
        let roots = Self::roots(shared);
        let mut created = false;
        for (at, segment) in place.location.segments.iter().enumerate() {
            let next = dir.join(names::native(segment).map_err(RpcError::invalid_params)?);
            let prefix = Location { segments: place.location.segments[..=at].to_vec(), ..place.location.clone() };
            let meta = match std::fs::symlink_metadata(&next) {
                Ok(meta) => meta,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    stopped(control)?;
                    match std::fs::create_dir(&next) {
                        Ok(()) => {
                            created = true;
                            control.effects(Disposition::Partial);
                            dir = next;
                            continue;
                        }
                        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                            std::fs::symlink_metadata(&next).map_err(|error| fs_error(&error, "The folder"))?
                        }
                        Err(error) => return Err(Failure::Error(fs_error(&error, "Creating the folder"))),
                    }
                }
                Err(error) => return Err(Failure::Error(fs_error(&error, "The folder"))),
            };
            match self.disk.resolve(&next) {
                Ok(resolved) if resolved.is_dir() => {
                    if !roots.allows(&resolved) {
                        return Err(Failure::Error(outside()));
                    }
                    dir = resolved;
                }
                _ => return Err(Failure::Error(exists(&prefix, &meta, "An entry that is not a folder is there"))),
            }
        }
        let effect = if created { MkdirEffect::Created } else { MkdirEffect::Unchanged };
        if created {
            shared.git.touched(&dir);
        }
        Ok(to_value(&MadeDirectory { location: place.location, effect }))
    }

    /// `file.rename`: the entry moves to `to` without replacing anything;
    /// with `replace`, an existing destination goes to Trash first. A
    /// destination that is the same entry under the volume's case rules
    /// only changes the spelling.
    pub fn rename(&self, shared: &Shared, control: &Control, params: &FileRename) -> Result<Value, Failure> {
        let (source, from) = self.entry_at(shared, &params.location)?;
        let from_meta = std::fs::symlink_metadata(&from).map_err(|error| fs_error(&error, "The source"))?;
        // The destination as the volume spells a name it already holds, and
        // as requested.
        let (target, existing) = self.entry_at(shared, &params.to)?;
        let requested = params.to.segments.last().ok_or_else(a_root)?;
        let to_dir = existing.parent().expect("an entry has a parent").to_path_buf();
        let to = to_dir.join(names::native(requested).map_err(RpcError::invalid_params)?);
        let to_location = renamed_to(&target.location, requested);
        let case_sensitive = self.disk.case_sensitive(&to_dir).unwrap_or(true);
        let (from_key, to_key) = (self.key(&from)?, self.key(&to)?);
        if from_meta.is_dir() && from_key != to_key && within(&to, &from, case_sensitive) {
            return Err(Failure::Error(RpcError::invalid_params("A folder cannot move into itself")));
        }
        let locks = self.lock_all(&[&from_key, &to_key]);
        let _writers: Vec<_> = locks.iter().map(|lock| lock.lock().expect("writer lock")).collect();
        self.check_entry(&source, &from_meta, params.expected_revision.as_ref())?;
        let id = platform::entry_id(&from).map_err(|error| fs_error(&error, "The source"))?;
        if from_key == to_key {
            if from.file_name() == to.file_name() {
                let unchanged = Renamed { location: source.location, effect: RenameEffect::Unchanged, replaced: false };
                return Ok(to_value(&unchanged));
            }
            stopped(control)?;
            if let Err(error) = self.disk.rename_case(&from, &to) {
                return Err(if still(&from, &id) {
                    Failure::Error(fs_error(&error, "Renaming"))
                } else {
                    unknown(&error, "Renaming")
                });
            }
            return Ok(self.renamed(shared, control, &from, &to, to_location, false));
        }
        let mut replaced = false;
        match std::fs::symlink_metadata(&existing) {
            Ok(meta) => {
                let at = target.location.clone();
                if params.replace != Some(true) {
                    return Err(Failure::Error(exists(&at, &meta, "An entry exists at the destination")));
                }
                if within(&from, &existing, case_sensitive) {
                    return Err(Failure::Error(RpcError::invalid_params(
                        "The destination holds the source and cannot be replaced",
                    )));
                }
                let place = Place { location: at, entry: existing.clone() };
                self.check_entry(&place, &meta, params.replace_revision.as_ref())?;
                stopped(control)?;
                self.trash_entry(&existing)?;
                control.effects(Disposition::Partial);
                replaced = true;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(Failure::Error(fs_error(&error, "The destination"))),
        }
        if !replaced {
            stopped(control)?;
        }
        match self.disk.rename_new(&from, &to) {
            Ok(()) => Ok(self.renamed(shared, control, &from, &to, to_location, replaced)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(Failure::Error(
                RpcError::app(ErrorKind::Conflict, "An entry appeared at the destination")
                    .with_details(json!({"location": to_location})),
            )),
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => Err(Failure::Error(RpcError::app(
                ErrorKind::Unsupported,
                "Moving to another filesystem is not supported yet",
            ))),
            Err(error) if still(&from, &id) && std::fs::symlink_metadata(&to).is_err() => {
                Err(Failure::Error(fs_error(&error, "Renaming")))
            }
            Err(error) => Err(unknown(&error, "Renaming")),
        }
    }

    /// A rename that happened: recorded for watches and Git, and its value.
    fn renamed(
        &self,
        shared: &Shared,
        control: &Control,
        from: &Path,
        to: &Path,
        location: Location,
        replaced: bool,
    ) -> Value {
        control.effects(Disposition::Committed);
        self.watches.moves.record(from, to);
        shared.git.touched(from);
        shared.git.touched(to);
        to_value(&Renamed { location, effect: RenameEffect::Renamed, replaced })
    }

    /// Sends the entry at `path` to Trash. A failure that leaves it in
    /// place changed nothing; one that does not is unknown.
    fn trash_entry(&self, path: &Path) -> Result<(), Failure> {
        let id = platform::entry_id(path).map_err(|error| fs_error(&error, "The entry"))?;
        match self.disk.trash(path) {
            Ok(()) if std::fs::symlink_metadata(path).is_err() => Ok(()),
            Ok(()) => Err(Failure::Unknown(RpcError::app(
                ErrorKind::UnknownOutcome,
                "The Trash reported success but the entry is still there",
            ))),
            Err(error) if still(path, &id) => Err(Failure::Error(fs_error(&error, "Moving to Trash"))),
            Err(error) => Err(unknown(&error, "Moving to Trash")),
        }
    }

    /// `file.delete`: the entry goes to Trash, or with `permanent` is
    /// deleted with everything in it.
    pub fn delete(&self, shared: &Shared, control: &Control, params: &FileDelete) -> Result<Value, Failure> {
        let (place, entry) = self.entry_at(shared, &params.location)?;
        let meta = std::fs::symlink_metadata(&entry).map_err(|error| fs_error(&error, "The entry"))?;
        let key = self.key(&entry)?;
        let lock = self.lock(&key);
        let _writer = lock.lock().expect("writer lock");
        self.check_entry(&place, &meta, params.expected_revision.as_ref())?;
        stopped(control)?;
        let effect = if params.permanent == Some(true) {
            let id = platform::entry_id(&entry).map_err(|error| fs_error(&error, "The entry"))?;
            if let Err(error) = self.disk.remove(&entry) {
                // A folder may have lost some of what it held.
                return Err(if still(&entry, &id) && !meta.is_dir() {
                    Failure::Error(fs_error(&error, "Deleting"))
                } else {
                    unknown(&error, "Deleting")
                });
            }
            DeleteEffect::Deleted
        } else {
            self.trash_entry(&entry)?;
            DeleteEffect::Trashed
        };
        control.effects(Disposition::Committed);
        shared.git.touched(&entry);
        Ok(to_value(&Deleted { location: place.location, effect }))
    }
}
