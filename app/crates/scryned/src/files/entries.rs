//! `file.mkdir`, `file.rename`, `file.copy` and `file.delete`: entries
//! created, moved, copied and removed inside the registered roots. A
//! location's parent is resolved and must lie in a root; its final link is
//! operated on as a link. Writers of a name take its lock, a regular file
//! is checked against its revision under that lock, an existing destination
//! conflicts unless `replace` sends it to Trash, and a rename never
//! replaces. A rename across filesystems copies, then deletes the source.
//! Effects whose outcome cannot be proved are `unknown`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use scryne_protocol::methods::{
    Copied, DeleteEffect, Deleted, EntryKind, FileCopy, FileDelete, FileMkdir, FileRename, MadeDirectory, MkdirEffect,
    RenameEffect, Renamed,
};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Disposition, Location, Revision};
use serde::Serialize;
use serde_json::{Value, json};

use super::copy::{Purpose, Staged, location_in};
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

/// An entry that appeared at the destination after it was checked.
fn appeared(location: &Location) -> RpcError {
    RpcError::app(ErrorKind::Conflict, "An entry appeared at the destination")
        .with_details(json!({"location": location}))
}

/// A rename that crosses filesystems: the source, where it goes, an entry
/// still to send to Trash first, and whether one already went.
#[derive(Clone, Copy)]
struct Across<'a> {
    source: &'a Place,
    from: &'a Path,
    to: &'a Path,
    trash: Option<&'a Path>,
    replaced: bool,
}

/// The replace fields a rename and a copy share.
trait Destination {
    fn replace(&self) -> Option<bool>;
    fn replace_revision(&self) -> Option<&Revision>;
}

impl Destination for FileRename {
    fn replace(&self) -> Option<bool> {
        self.replace
    }

    fn replace_revision(&self) -> Option<&Revision> {
        self.replace_revision.as_ref()
    }
}

impl Destination for FileCopy {
    fn replace(&self) -> Option<bool> {
        self.replace
    }

    fn replace_revision(&self) -> Option<&Revision> {
        self.replace_revision.as_ref()
    }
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

/// A rename a watch can follow: where an entry went, and whether it went
/// as a copy, with a new identity, across filesystems.
#[derive(Clone, Debug)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
    pub copied: bool,
    at: std::time::Instant,
}

/// Recent renames, so a watch can report a location's entry as renamed to
/// where it went instead of deleted.
#[derive(Default)]
pub struct Moves(Mutex<std::collections::VecDeque<Move>>);

/// How long, and how many, renames a watch can still follow.
const MOVES_KEPT: std::time::Duration = std::time::Duration::from_secs(10);
const MOVES: usize = 256;

impl Moves {
    fn record(&self, from: &Path, to: &Path, copied: bool) {
        let mut moves = self.0.lock().expect("moves lock");
        while moves.len() >= MOVES {
            moves.pop_front();
        }
        let at = std::time::Instant::now();
        moves.push_back(Move { from: from.to_path_buf(), to: to.to_path_buf(), copied, at });
    }

    /// The renames still followed, the latest last.
    pub fn recent(&self) -> Vec<Move> {
        let mut moves = self.0.lock().expect("moves lock");
        moves.retain(|record| record.at.elapsed() < MOVES_KEPT);
        moves.iter().cloned().collect()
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
    /// only changes the spelling. A rename the filesystem refuses as
    /// crossing filesystems copies, then deletes the source.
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
            return Ok(self.renamed(shared, control, (&from, &to), to_location, false, false));
        }
        let in_the_way = self.in_the_way(&target, &existing, &from, case_sensitive, params)?;
        stopped(control)?;
        let mut replaced = false;
        let mut outcome = self.disk.rename_new(&from, &to);
        if in_the_way && outcome.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::AlreadyExists) {
            self.trash_entry(&existing)?;
            control.effects(Disposition::Partial);
            replaced = true;
            outcome = self.disk.rename_new(&from, &to);
        }
        match outcome {
            Ok(()) => Ok(self.renamed(shared, control, (&from, &to), to_location, replaced, false)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(Failure::Error(appeared(&to_location))),
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                let trash = (in_the_way && !replaced).then_some(existing.as_path());
                let across = Across { source: &source, from: &from, to: &to, trash, replaced };
                self.move_across(shared, control, across, to_location, params.expected_revision.as_ref())
            }
            Err(error) if still(&from, &id) && std::fs::symlink_metadata(&to).is_err() => {
                Err(Failure::Error(fs_error(&error, "Renaming")))
            }
            Err(error) => Err(unknown(&error, "Renaming")),
        }
    }

    /// Whether an entry is at the destination `existing`, which `target`
    /// names: with `replace` it may go to Trash, checked against
    /// `replaceRevision` when it is a file. Without `replace` it conflicts,
    /// and an entry holding the source cannot be replaced.
    fn in_the_way(
        &self,
        target: &Place,
        existing: &Path,
        from: &Path,
        case_sensitive: bool,
        params: &impl Destination,
    ) -> Result<bool, Failure> {
        match std::fs::symlink_metadata(existing) {
            Ok(meta) => {
                let at = target.location.clone();
                if params.replace() != Some(true) {
                    return Err(Failure::Error(exists(&at, &meta, "An entry exists at the destination")));
                }
                if within(from, existing, case_sensitive) {
                    return Err(Failure::Error(RpcError::invalid_params(
                        "The destination holds the source and cannot be replaced",
                    )));
                }
                let place = Place { location: at, entry: existing.to_path_buf() };
                self.check_entry(&place, &meta, params.replace_revision())?;
                Ok(true)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(Failure::Error(fs_error(&error, "The destination"))),
        }
    }

    /// A rename the filesystem refused as crossing filesystems: the entry
    /// is copied beside its destination, its source checked unchanged, the
    /// copy published, and only then the source deleted permanently. A
    /// failure before publication removes the copy and keeps the source.
    fn move_across(
        &self,
        shared: &Shared,
        control: &Control,
        across: Across<'_>,
        to_location: Location,
        expected: Option<&Revision>,
    ) -> Result<Value, Failure> {
        let Across { source, from, to, trash, replaced } = across;
        let before = if replaced { Disposition::Partial } else { Disposition::None };
        let dir = to.parent().expect("an entry has a parent");
        let staged = self.stage_copy(control, (from, &source.location), dir, Purpose::Move, before)?;
        let checked = self.as_copied(control, source, from, &staged, expected);
        if let Err(failure) = checked {
            return Err(self.discard(control, &staged.path, before, failure));
        }
        let replaced = self.publish_copy(control, &staged, (to, &to_location), trash, before)? || replaced;
        // Watches follow the move once the source is gone.
        self.watches.moves.record(from, to, true);
        if let Err(error) = self.disk.remove(from) {
            control.effects(Disposition::Partial);
            let error = fs_error(&error, "Deleting the source after copying it");
            return Err(Failure::Error(RpcError {
                message: format!("{}; the copy is complete", error.message),
                ..error
            }));
        }
        Ok(self.renamed(shared, control, (from, to), to_location, replaced, true))
    }

    /// A move's checks before publication: the source is still what was
    /// copied, entirely, at the revision the request named.
    fn as_copied(
        &self,
        control: &Control,
        source: &Place,
        from: &Path,
        staged: &Staged,
        expected: Option<&Revision>,
    ) -> Result<(), Failure> {
        if let Some(skipped) = staged.skipped.first() {
            return Err(Failure::Error(
                RpcError::app(
                    ErrorKind::Unsupported,
                    "An entry that is not a file, folder or link cannot be moved to another filesystem",
                )
                .with_details(json!({"location": location_in(&source.location, skipped)})),
            ));
        }
        if !self.still_as_copied(control, from, &source.location, staged)? {
            return Err(Failure::Error(
                RpcError::app(ErrorKind::Conflict, "The source changed while it was moved")
                    .with_details(json!({"location": source.location})),
            ));
        }
        if expected.is_some() {
            let meta = std::fs::symlink_metadata(from).map_err(|error| fs_error(&error, "The source"))?;
            self.check_entry(source, &meta, expected)?;
        }
        Ok(())
    }

    /// Publishes a staged copy at `to`, never replacing; an entry at
    /// `trash` goes to Trash first. Whether it did; a stop or failure
    /// before publication removes the copy.
    fn publish_copy(
        &self,
        control: &Control,
        staged: &Staged,
        (to, location): (&Path, &Location),
        trash: Option<&Path>,
        mut before: Disposition,
    ) -> Result<bool, Failure> {
        if let Some(stop) = control.stop() {
            return Err(self.discard(control, &staged.path, before, Failure::Stopped(stop)));
        }
        if let Some(existing) = trash {
            if let Err(failure) = self.trash_entry(existing) {
                return Err(self.discard(control, &staged.path, before, failure));
            }
            before = Disposition::Partial;
            control.effects(before);
        }
        let id = match platform::entry_id(&staged.path) {
            Ok(id) => id,
            Err(error) => {
                let failure = Failure::Error(fs_error(&error, "The copy"));
                return Err(self.discard(control, &staged.path, before, failure));
            }
        };
        match self.disk.rename_new(&staged.path, to) {
            Ok(()) => {
                control.effects(Disposition::Committed);
                Ok(trash.is_some())
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(self.discard(control, &staged.path, before, Failure::Error(appeared(location))))
            }
            Err(error) if still(&staged.path, &id) && std::fs::symlink_metadata(to).is_err() => Err(self.discard(
                control,
                &staged.path,
                before,
                Failure::Error(fs_error(&error, "Publishing the copy")),
            )),
            Err(error) => Err(unknown(&error, "Publishing the copy")),
        }
    }

    /// `file.copy`: the entry is copied beside `to` and published there
    /// without replacing anything; with `replace`, an existing destination
    /// goes to Trash just before.
    pub fn copy(&self, shared: &Shared, control: &Control, params: &FileCopy) -> Result<Value, Failure> {
        let (source, from) = self.entry_at(shared, &params.location)?;
        let from_meta = std::fs::symlink_metadata(&from).map_err(|error| fs_error(&error, "The source"))?;
        let (target, existing) = self.entry_at(shared, &params.to)?;
        let requested = params.to.segments.last().ok_or_else(a_root)?;
        let dir = existing.parent().expect("an entry has a parent").to_path_buf();
        let to = dir.join(names::native(requested).map_err(RpcError::invalid_params)?);
        let to_location = renamed_to(&target.location, requested);
        let case_sensitive = self.disk.case_sensitive(&dir).unwrap_or(true);
        if from_meta.is_dir() && within(&to, &from, case_sensitive) {
            return Err(Failure::Error(RpcError::invalid_params("A folder cannot be copied into itself")));
        }
        let lock = self.lock(&self.key(&to)?);
        let _writer = lock.lock().expect("writer lock");
        self.check_entry(&source, &from_meta, params.expected_revision.as_ref())?;
        let in_the_way = self.in_the_way(&target, &existing, &from, case_sensitive, params)?;
        stopped(control)?;
        let staged = self.stage_copy(control, (&from, &source.location), &dir, Purpose::Copy, Disposition::None)?;
        if params.expected_revision.is_some()
            && let Err(failure) = self.check_entry(&source, &from_meta, params.expected_revision.as_ref())
        {
            return Err(self.discard(control, &staged.path, Disposition::None, Failure::from(failure)));
        }
        let trash = in_the_way.then_some(existing.as_path());
        let replaced = self.publish_copy(control, &staged, (&to, &to_location), trash, Disposition::None)?;
        shared.git.touched(&to);
        let skipped = staged.skipped.iter().map(|relative| location_in(&source.location, relative)).collect();
        Ok(to_value(&Copied { location: to_location, replaced, skipped }))
    }

    /// A rename that happened: recorded for watches and Git, and its value.
    fn renamed(
        &self,
        shared: &Shared,
        control: &Control,
        (from, to): (&Path, &Path),
        location: Location,
        replaced: bool,
        copied: bool,
    ) -> Value {
        control.effects(Disposition::Committed);
        if !copied {
            self.watches.moves.record(from, to, false);
        }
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
