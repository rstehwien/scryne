//! Files (protocol "Files and conditional saves" and "Confined read
//! scopes"): locations to native paths, fresh observations and the
//! revisions minted from them, ranged reads, watches, uploads, conditional
//! saves with retained recovery, folders created, entries renamed, copied
//! and deleted, read scopes, and the folders anywhere on the host that
//! `host.listFolders` lists ([`folders`]), and archive listings
//! ([`archive`]). Every filesystem call on a root goes through the [`Disk`]
//! adapter.

pub mod archive;
pub mod calls;
mod copy;
mod entries;
pub mod folders;
mod observe;
pub mod recovery;
mod save;
pub mod scopes;
pub mod uploads;
pub mod watch;

use std::collections::{HashMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use scryne_protocol::Limits;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Id, Location, Name, Revision};
use serde_json::json;

pub use observe::{Observed, Range, Sniff};

use crate::platform::{self, Disk, Stamp};
use crate::server::Shared;
use crate::{names, ops};

/// Revisions remembered for ranged reads; an older one is observed again.
const MINTED: usize = 4096;

/// What a writer locks and a revision binds: the target's parent directory
/// by native identity, and its final name as that volume compares names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    dir: String,
    name: OsString,
}

/// A revision this incarnation minted from a whole-file observation.
#[derive(Clone, Debug)]
struct Minted {
    key: Key,
    stamp: Stamp,
    entry: String,
    digest: Digest,
    sniff: Sniff,
}

#[derive(Default)]
struct Revisions {
    minted: HashMap<Revision, Minted>,
    order: VecDeque<Revision>,
}

/// A location resolved on this daemon's disk.
#[derive(Clone, Debug)]
pub struct Place {
    /// The location with the volume's own spelling of each name.
    pub location: Location,
    /// The entry the location names, its final link not followed.
    pub entry: PathBuf,
}

/// Paths a read may reach: canonical directories and how their volumes
/// compare names.
#[derive(Clone, Debug)]
pub struct Confine {
    pub roots: Vec<(PathBuf, bool)>,
}

impl Confine {
    pub fn allows(&self, path: &Path) -> bool {
        self.roots.iter().any(|(root, case_sensitive)| within(path, root, *case_sensitive))
    }
}

pub struct Files {
    pub disk: Arc<dyn Disk>,
    incarnation: Id,
    limits: Limits,
    revisions: Mutex<Revisions>,
    locks: Mutex<HashMap<Key, Arc<Mutex<()>>>>,
    pub uploads: uploads::Uploads,
    pub recovery: recovery::Recovery,
    pub scopes: scopes::Scopes,
    pub watches: watch::Watches,
    archives: archive::Listings,
    hashed: AtomicU64,
}

/// A filesystem failure as the protocol reports it: deletion only on a
/// confirmed absence, never for a permission error.
pub fn fs_error(error: &io::Error, what: &str) -> RpcError {
    let message = format!("{what}: {error}");
    let native = error.to_string();
    match error.kind() {
        io::ErrorKind::NotFound => RpcError::app(ErrorKind::NotFound, message),
        io::ErrorKind::PermissionDenied => {
            RpcError::app(ErrorKind::PermissionDenied, message).with_details(json!({"native": native}))
        }
        io::ErrorKind::Unsupported => RpcError::app(ErrorKind::Unsupported, message),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            RpcError::app(ErrorKind::Io, message).with_details(json!({"reason": "full", "native": native}))
        }
        // ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION on Windows.
        _ if error.kind() == io::ErrorKind::ResourceBusy
            || (cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33))) =>
        {
            RpcError::app(ErrorKind::Io, message).with_details(json!({"reason": "sharingViolation", "native": native}))
        }
        _ => RpcError::app(ErrorKind::Io, message).with_details(json!({"reason": "io", "native": native})),
    }
}

pub fn limit(resource: &str, limit: impl Into<serde_json::Value>) -> RpcError {
    RpcError::app(ErrorKind::Limit, format!("{resource} exceeded"))
        .with_details(json!({"resource": resource, "limit": limit.into()}))
}

fn not_found(what: &str) -> RpcError {
    RpcError::app(ErrorKind::NotFound, format!("No such {what}"))
}

/// A name as a volume that ignores case compares it.
fn fold(name: &OsStr, case_sensitive: bool) -> OsString {
    match name.to_str() {
        Some(text) if !case_sensitive => OsString::from(text.to_lowercase()),
        _ => name.to_os_string(),
    }
}

/// Whether `path` is `base` or below it, comparing names as the volume does.
pub fn within(path: &Path, base: &Path, case_sensitive: bool) -> bool {
    let mut path = path.components();
    for part in base.components() {
        match path.next() {
            Some(other) if fold(other.as_os_str(), case_sensitive) == fold(part.as_os_str(), case_sensitive) => {}
            _ => return false,
        }
    }
    true
}

impl Files {
    pub fn new(disk: Arc<dyn Disk>, incarnation: Id, limits: Limits, state: &Path, ops: &ops::Operations) -> Self {
        Self {
            disk,
            incarnation,
            uploads: uploads::Uploads::new(state.join("uploads"), &limits),
            recovery: recovery::Recovery::open(state.join("recovery"), u64::from(limits.operation_recovery_bytes), ops),
            scopes: scopes::Scopes::default(),
            watches: watch::Watches::default(),
            archives: archive::Listings::default(),
            limits,
            revisions: Mutex::new(Revisions::default()),
            locks: Mutex::new(HashMap::new()),
            hashed: AtomicU64::new(0),
        }
    }

    /// Bytes hashed by observations since the daemon started.
    pub fn hashed_bytes(&self) -> u64 {
        self.hashed.load(Ordering::SeqCst)
    }

    /// The child of `dir` that `name` names, spelled as the volume stores
    /// it when the volume ignores case.
    fn spelled(&self, dir: &Path, name: OsString) -> OsString {
        if self.disk.case_sensitive(dir).unwrap_or(true) {
            return name;
        }
        let wanted = fold(&name, false);
        std::fs::read_dir(dir)
            .ok()
            .and_then(|entries| {
                entries.filter_map(Result::ok).map(|entry| entry.file_name()).find(|found| fold(found, false) == wanted)
            })
            .unwrap_or(name)
    }

    /// Resolves a location of this workspace to its entry on disk.
    pub fn place(&self, shared: &Shared, location: &Location) -> Result<Place, RpcError> {
        if location.workspace_id != shared.workspace_id {
            return Err(not_found("workspace"));
        }
        let root = shared.workspace.root_path(&location.root_id).ok_or_else(|| not_found("root"))?;
        let mut entry = root;
        let mut segments = Vec::with_capacity(location.segments.len());
        for segment in &location.segments {
            names::join(Path::new(""), std::slice::from_ref(segment)).map_err(RpcError::invalid_params)?;
            let native = names::native(segment).map_err(RpcError::invalid_params)?;
            let spelled = self.spelled(&entry, native);
            segments.push(if spelled.to_str() == Some(segment.value.as_str()) {
                segment.clone()
            } else {
                names::name(&spelled)
            });
            entry.push(spelled);
        }
        let location = Location { segments, ..location.clone() };
        Ok(Place { location, entry })
    }

    /// The lock and revision key of a resolved target.
    pub fn key(&self, target: &Path) -> Result<Key, RpcError> {
        let dir = target.parent().ok_or_else(|| RpcError::invalid_params("A root is not a file"))?;
        let name = target.file_name().ok_or_else(|| RpcError::invalid_params("A root is not a file"))?;
        let case_sensitive = self.disk.case_sensitive(dir).unwrap_or(true);
        let id = platform::entry_id(dir).map_err(|error| fs_error(&error, "The parent directory"))?;
        Ok(Key { dir: id, name: fold(name, case_sensitive) })
    }

    /// The lock every daemon writer of `key` takes.
    fn lock(&self, key: &Key) -> Arc<Mutex<()>> {
        let mut locks = self.locks.lock().expect("locks lock");
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        Arc::clone(locks.entry(key.clone()).or_default())
    }

    /// The registered roots: canonical directories and case rules.
    pub fn roots(shared: &Shared) -> Confine {
        let roots = shared
            .state
            .rows("root")
            .into_iter()
            .filter_map(|row| {
                let path = shared.workspace.root_path(&row.id)?;
                let case = row.value.get("caseSensitive").and_then(serde_json::Value::as_bool).unwrap_or(true);
                Some((path, case))
            })
            .collect();
        Confine { roots }
    }

    /// The location of a canonical path under the closest registered root.
    pub fn location_of(shared: &Shared, path: &Path) -> Option<Location> {
        shared
            .state
            .rows("root")
            .into_iter()
            .filter_map(|row| {
                let root = shared.workspace.root_path(&row.id)?;
                let case = row.value.get("caseSensitive").and_then(serde_json::Value::as_bool).unwrap_or(true);
                if !within(path, &root, case) {
                    return None;
                }
                let segments: Vec<Name> = path
                    .components()
                    .skip(root.components().count())
                    .map(|part| names::name(part.as_os_str()))
                    .collect();
                Some(Location { workspace_id: shared.workspace_id.clone(), root_id: row.id, segments })
            })
            .min_by_key(|location| location.segments.len())
    }

    /// Mints, or finds again, the revision of an observation.
    pub fn mint(&self, observed: &Observed) -> Revision {
        let basis = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.incarnation.as_str(),
            observed.key.dir,
            observed.key.name.display(),
            observed.stamp.length,
            observed.stamp.modified,
            observed.stamp.changed,
            observed.stamp.native_id,
            observed.entry,
            observed.digest.hex()
        );
        let revision = Id::new(format!("r{}", &Digest::of(basis.as_bytes()).hex()[..24])).expect("hex is an Id");
        let mut revisions = self.revisions.lock().expect("revisions lock");
        if !revisions.minted.contains_key(&revision) {
            if revisions.order.len() >= MINTED
                && let Some(oldest) = revisions.order.pop_front()
            {
                revisions.minted.remove(&oldest);
            }
            revisions.order.push_back(revision.clone());
            let minted = Minted {
                key: observed.key.clone(),
                stamp: observed.stamp.clone(),
                entry: observed.entry.clone(),
                digest: observed.digest,
                sniff: observed.sniff.clone(),
            };
            revisions.minted.insert(revision.clone(), minted);
        }
        revision
    }

    fn minted(&self, revision: &Revision) -> Option<Minted> {
        self.revisions.lock().expect("revisions lock").minted.get(revision).cloned()
    }

    /// Releases everything a closed connection held.
    pub fn disconnect(&self, connection: &Id) {
        self.uploads.disconnect(connection);
        self.scopes.disconnect(connection);
        self.watches.disconnect(connection);
    }
}

/// Reads a whole file as a client does: one `file.stat`, then `chunk`-byte
/// `file.read` ranges bound to its revision. Its revision and the number
/// of ranges; [`Files::hashed_bytes`] tells what the reads cost.
pub fn read_whole(shared: &Shared, location: &Location, chunk: u64) -> Result<(Revision, u64), RpcError> {
    let files = &shared.files;
    let place = files.place(shared, location)?;
    let observed = files.observe(&place, None, None, None)?;
    let revision = files.mint(&observed);
    let (mut offset, mut ranges) = (0, 0);
    while offset < observed.stamp.length {
        let length = chunk.min(observed.stamp.length - offset);
        let range = Range { offset, length: usize::try_from(length).expect("a chunk fits usize") };
        files.read_range(&place, &revision, &range, None)?;
        offset += length;
        ranges += 1;
    }
    Ok((revision, ranges))
}
