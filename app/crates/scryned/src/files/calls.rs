//! The file and scope methods: observations, reads, listings and scopes as
//! queries on blocking threads; uploads; and `file.save`, whose admission
//! deduplicates before it looks at the upload handle and reserves recovery
//! capacity before any record or effect.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use scryne_protocol::methods::{
    ArchivePage, Call, Closed, EntryKind, FileArchive, FileCopy, FileDelete, FileEntry, FileList, FileLocate,
    FileMkdir, FileRead, FileRename, FileSave, FileStat, FileWatch, Located, OperationRecovery, PageParams, ReadResult,
    RootAdd, SaveMode, ScopeOpen, ScopeRef, ScopeResolve, Stat, StreamResult, SubscriptionRef, UploadOpen,
    UploadOpened, Watching,
};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Direction, Hasher, Id, Location, Operation, StreamDescriptor, StreamKind, U64};
use serde::Serialize;
use serde_json::Value;
use tokio::time::Instant;

use super::observe::{Range, version};
use super::{Files, fs_error, limit};
use crate::memory::{Charge, Kind};
use crate::names;
use crate::ops::{Begun, Control, Failure};
use crate::server::dispatch::Context;
use crate::server::{Command, Shared, new_id, pump};

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("results serialize")
}

/// Runs file work on a blocking thread.
pub(crate) async fn blocking<T: Send + 'static>(
    shared: &Arc<Shared>,
    work: impl FnOnce(&Shared) -> Result<T, RpcError> + Send + 'static,
) -> Result<T, RpcError> {
    let shared = Arc::clone(shared);
    tokio::task::spawn_blocking(move || work(&shared))
        .await
        .map_err(|_| RpcError::app(ErrorKind::Io, "The file work stopped"))?
}

/// `file.stat`: a complete fresh observation.
pub async fn stat(shared: &Arc<Shared>, params: FileStat) -> Result<Value, RpcError> {
    blocking(shared, move |shared| {
        let files = &shared.files;
        let place = files.place(shared, &params.file)?;
        let observed = files.observe(&place, None, None, None)?;
        let revision = files.mint(&observed);
        let hash_matches = params.known_sha256.map(|known| known == observed.digest);
        let version =
            version(&place.location, &revision, &observed.stamp, &observed.entry, observed.digest, &observed.sniff);
        Ok(to_value(&Stat { version, hash_matches }))
    })
    .await
}

/// `file.locate`: a location, or a native path under the closest root;
/// a path no root contains registers its directory as a root.
pub async fn locate(shared: &Arc<Shared>, params: FileLocate) -> Result<Value, RpcError> {
    blocking(shared, move |shared| {
        let files = &shared.files;
        let mut root_added = false;
        let location = match (params.location, params.native_path) {
            (Some(location), None) => location,
            (None, Some(path)) => {
                let path = PathBuf::from(path);
                let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                    return Err(RpcError::invalid_params("nativePath must name a file"));
                };
                if !path.is_absolute() {
                    return Err(RpcError::invalid_params("nativePath must be absolute"));
                }
                let dir = files.disk.resolve(parent).map_err(|error| fs_error(&error, "The directory"))?;
                let mut location = if let Some(location) = Files::location_of(shared, &dir) {
                    location
                } else {
                    let add = RootAdd {
                        operation_id: new_id(),
                        deadline_ms: 1,
                        native_path: Some(dir.to_string_lossy().into_owned()),
                        location: None,
                    };
                    shared.workspace.root_add(&shared.state, &add, shared.ops.now_ms())?;
                    root_added = true;
                    Files::location_of(shared, &dir).ok_or_else(|| RpcError::app(ErrorKind::Io, "No root"))?
                };
                location.segments.push(names::name(name));
                location
            }
            _ => return Err(RpcError::invalid_params("exactly one of location or nativePath is required")),
        };
        let place = files.place(shared, &location)?;
        let version = match files.observe(&place, None, None, None) {
            Ok(observed) => {
                let revision = files.mint(&observed);
                Some(version(
                    &place.location,
                    &revision,
                    &observed.stamp,
                    &observed.entry,
                    observed.digest,
                    &observed.sniff,
                ))
            }
            Err(error) if error.kind() == Some(ErrorKind::NotFound) => None,
            Err(error) => return Err(error),
        };
        Ok(to_value(&Located { file: place.location, version, root_added }))
    })
    .await
}

/// Queues a finished download on the connection.
/// Announces `bytes`, read under `charge`, as a finite download.
pub(crate) fn download(
    context: &Context,
    shared: &Shared,
    owner: &Id,
    bytes: &[u8],
    (credit, mut charge): (u64, Charge),
) -> Result<StreamDescriptor, RpcError> {
    let digest = Digest::of(bytes);
    charge.resize(u64::try_from(bytes.len()).expect("usize fits u64"), Kind::Admit);
    let mut streams = context.conn.streams.lock().expect("streams lock");
    streams.fits(bytes.len())?;
    let stream = streams.reserve(1, shared.limits.streams_per_connection, shared.limits.streams_global)?[0];
    streams.open_file(stream, owner, credit, digest);
    streams.push_charged(stream, bytes, charge, None)?;
    drop(streams);
    let _ = context.conn.commands.send(Command::Wake);
    Ok(StreamDescriptor {
        stream,
        direction: Direction::Download,
        kind: StreamKind::File,
        length: Some(U64(u64::try_from(bytes.len()).expect("usize fits u64"))),
        sha256: Some(digest),
        owner: owner.clone(),
    })
}

/// `file.read`: one range bound to a revision, staged before its stream
/// is announced; through a scope, checked on the opened handle.
pub async fn read(shared: &Arc<Shared>, context: &Context, params: FileRead) -> Result<Value, RpcError> {
    if params.length > shared.limits.file_chunk_bytes {
        return Err(limit("fileChunkBytes", shared.limits.file_chunk_bytes));
    }
    let confine = match &params.scope_id {
        Some(scope) => Some(shared.files.scopes.confine(&context.connection_id, scope)?),
        None => None,
    };
    let (file, expected, offset) = (params.file.clone(), params.expected_revision.clone(), params.offset.0);
    let length = usize::try_from(params.length).expect("a u32 fits usize");
    let credit = credit(shared, params.credit)?;
    // The range is charged to daemon memory before it is read.
    let charge = shared.memory.admit(u64::from(params.length))?;
    let (version, bytes) = blocking(shared, move |shared| {
        let place = shared.files.place(shared, &file)?;
        if let Some(log) = shared.read_log.get() {
            record_read(log, &place.entry, offset, length);
        }
        shared.files.read_range(&place, &expected, &Range { offset, length }, confine.as_ref())
    })
    .await?;
    let owner = Id::new(format!("rd{}", new_id().as_str())).expect("an Id");
    let stream = download(context, shared, &owner, &bytes, (credit, charge))?;
    Ok(to_value(&ReadResult { version, offset: params.offset, length: params.length, stream }))
}

/// Appends a `file.read` of `entry` to a test daemon's record
/// (`SCRYNED_TEST_READS`) as a JSON line; a record it cannot write is
/// logged, and the read goes on.
fn record_read(log: &Path, entry: &Path, offset: u64, length: usize) {
    use std::io::Write as _;
    let line = serde_json::json!({"path": entry.display().to_string(), "offset": offset, "length": length});
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()));
    if let Err(error) = written {
        crate::log!("recording a read in {}: {error}", log.display());
    }
}

/// `file.archive`: a page of an archive's entries in archive order, with
/// its version. The listing's snapshot is the archive's revision, so a
/// cursor from before the archive changed is `historyLost`.
pub async fn archive(shared: &Arc<Shared>, params: FileArchive) -> Result<Value, RpcError> {
    blocking(shared, move |shared| {
        let place = shared.files.place(shared, &params.file)?;
        let (version, listing) = shared.files.archive(&place, params.expected_revision.as_ref())?;
        let basis = format!("{}|{}", version.revision.as_str(), listing.truncated);
        let snapshot_id = Id::new(format!("c{}", &Digest::of(basis.as_bytes()).hex()[..16])).expect("hex is an Id");
        let page = PageParams { cursor: params.cursor, limit: params.limit };
        let page = crate::server::dispatch::page_in(shared, &listing.entries, &page, snapshot_id)?;
        Ok(to_value(&ArchivePage {
            version,
            items: page.items,
            next_cursor: page.next_cursor,
            snapshot_id: page.snapshot_id,
            total: u32::try_from(listing.entries.len()).expect("a listing holds at most ENTRIES entries"),
            truncated: listing.truncated,
        }))
    })
    .await
}

fn entry(shared: &Shared, dir: &Path, child: &std::fs::DirEntry) -> FileEntry {
    let name = child.file_name();
    let kind = match child.file_type() {
        Ok(kind) if kind.is_symlink() => EntryKind::Symlink,
        Ok(kind) if kind.is_dir() => EntryKind::Directory,
        Ok(kind) if kind.is_file() => EntryKind::File,
        _ => EntryKind::Other,
    };
    let hidden = name.to_string_lossy().starts_with('.') || hidden_attribute(child);
    let symlink_target = (kind == EntryKind::Symlink)
        .then(|| shared.files.disk.resolve(&dir.join(&name)).ok())
        .flatten()
        .and_then(|target| Files::location_of(shared, &target));
    FileEntry {
        name: names::name(&name),
        kind,
        hidden,
        ignored: false,
        repository_id: None,
        symlink_target,
        version: None,
    }
}

#[cfg(windows)]
pub(super) fn hidden_attribute(child: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    child.metadata().is_ok_and(|meta| meta.file_attributes() & 0x2 != 0)
}

#[cfg(not(windows))]
pub(super) fn hidden_attribute(_: &std::fs::DirEntry) -> bool {
    false
}

/// `file.list`: a directory's entries in name order, each saying whether
/// the rules the name index walks with leave it out (`ignored`). `.git`
/// is never ignored: Git keeps it, and it is hidden.
pub async fn list(shared: &Arc<Shared>, params: &FileList) -> Result<Vec<FileEntry>, RpcError> {
    let location = params.location.clone();
    blocking(shared, move |shared| {
        let place = shared.files.place(shared, &location)?;
        let dir = shared.files.disk.resolve(&place.entry).map_err(|error| fs_error(&error, "The directory"))?;
        let children = std::fs::read_dir(&dir).map_err(|error| fs_error(&error, "The directory"))?;
        // Through a link the folder is walked on its own: a walk from the
        // root never follows one.
        let root = shared.workspace.root_path(&place.location.root_id).filter(|_| place.entry == dir);
        let walked = crate::search::walked_names(root.as_deref().unwrap_or(&dir), &dir);
        let mut entries = Vec::new();
        for child in children {
            let child = child.map_err(|error| fs_error(&error, "The directory"))?;
            let mut listed = entry(shared, &place.entry, &child);
            let name = child.file_name();
            listed.ignored = name != ".git" && walked.as_ref().is_none_or(|walked| !walked.contains(&name));
            entries.push((name, listed));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries.into_iter().map(|(_, entry)| entry).collect())
    })
    .await
}

pub async fn watch(shared: &Arc<Shared>, context: &Context, params: FileWatch) -> Result<Value, RpcError> {
    let subscription =
        super::watch::watch(shared, &context.connection_id, context.outlet.clone(), params.locations).await?;
    Ok(to_value(&Watching { subscription_id: subscription, sequence: U64(0) }))
}

pub fn unwatch(shared: &Shared, context: &Context, params: &SubscriptionRef) -> Value {
    let closed = shared.files.watches.close(&context.connection_id, &params.subscription_id)
        && shared.state.release_held(&context.connection_id, &params.subscription_id);
    to_value(&Closed { closed })
}

pub async fn scope_open(shared: &Arc<Shared>, context: &Context, params: ScopeOpen) -> Result<Value, RpcError> {
    let connection = context.connection_id.clone();
    blocking(shared, move |shared| Ok(to_value(&shared.files.scope_open(shared, &connection, &params)?))).await
}

pub async fn scope_resolve(shared: &Arc<Shared>, context: &Context, params: ScopeResolve) -> Result<Value, RpcError> {
    let connection = context.connection_id.clone();
    blocking(shared, move |shared| Ok(to_value(&shared.files.scope_resolve(shared, &connection, &params)?))).await
}

pub fn scope_close(shared: &Shared, context: &Context, params: &ScopeRef) -> Value {
    to_value(&Closed { closed: shared.files.scopes.close(&context.connection_id, &params.scope_id) })
}

/// `upload.open`: a stream for bytes a later save submits.
pub fn upload_open(shared: &Shared, context: &Context, params: &UploadOpen) -> Result<Value, RpcError> {
    let upload_id = Id::new(format!("u{}", new_id().as_str())).expect("an Id");
    let mut streams = context.conn.streams.lock().expect("streams lock");
    let stream = streams.reserve(1, shared.limits.streams_per_connection, shared.limits.streams_global)?[0];
    let length = params.length.0;
    if let Err(error) = shared.files.uploads.open(&context.connection_id, &upload_id, stream, length, params.sha256) {
        streams.unreserve(1);
        return Err(error);
    }
    let through = length.min(u64::from(shared.limits.stream_window_bytes));
    streams.open_upload(stream, &upload_id, through, length);
    let descriptor = StreamDescriptor {
        stream,
        direction: Direction::Upload,
        kind: StreamKind::Upload,
        length: Some(params.length),
        sha256: Some(params.sha256),
        owner: upload_id.clone(),
    };
    Ok(to_value(&UploadOpened { upload_id, stream: descriptor, through: U64(through) }))
}

/// `operation.recovery`: a retained part of a save, as a download.
pub async fn recovery(shared: &Arc<Shared>, context: &Context, params: OperationRecovery) -> Result<Value, RpcError> {
    if shared.ops.get(&params.operation_id).is_none() {
        return Err(RpcError::app(ErrorKind::NotFound, "No retained recovery data"));
    }
    let credit = credit(shared, params.credit)?;
    let path = shared.files.recovery.path(&params.operation_id, params.part);
    // The part is hashed, then fed as credit allows, a buffer at a time:
    // it is never all in memory at once.
    let (length, digest) = {
        let path = path.clone();
        blocking(shared, move |_| hash_file(&path)).await?
    };
    let stream = {
        let mut streams = context.conn.streams.lock().expect("streams lock");
        let stream = streams.reserve(1, shared.limits.streams_per_connection, shared.limits.streams_global)?[0];
        streams.open_file(stream, &params.operation_id, credit, digest);
        stream
    };
    let conn = context.conn.clone();
    tokio::spawn(async move {
        let fed = async {
            let mut file = std::fs::File::open(&path).ok()?;
            let mut buffer = vec![0; 65_536];
            loop {
                match std::io::Read::read(&mut file, &mut buffer) {
                    Ok(0) => return Some(()),
                    Ok(read) if pump::feed(&conn, stream, &buffer[..read], &|| false).await => {}
                    _ => return None,
                }
            }
        };
        if fed.await.is_some() {
            pump::finish(&conn, stream);
        } else {
            // The client sees no final frame and the stream is closed.
            conn.streams.lock().expect("streams lock").close(stream);
        }
    });
    let descriptor = StreamDescriptor {
        stream,
        direction: Direction::Download,
        kind: StreamKind::File,
        length: Some(U64(length)),
        sha256: Some(digest),
        owner: params.operation_id,
    };
    Ok(to_value(&StreamResult { stream: descriptor }))
}

/// A download's initial credit, at most the stream window.
pub(crate) fn credit(shared: &Shared, credit: Option<U64>) -> Result<u64, RpcError> {
    let credit = credit.map_or(0, |credit| credit.0);
    if credit > u64::from(shared.limits.stream_window_bytes) {
        return Err(RpcError::invalid_params("credit is beyond the stream window"));
    }
    Ok(credit)
}

/// The length and digest of a retained part, read a buffer at a time.
fn hash_file(path: &Path) -> Result<(u64, Digest), RpcError> {
    let missing = || RpcError::app(ErrorKind::NotFound, "No retained recovery data");
    let mut file = std::fs::File::open(path).map_err(|_| missing())?;
    let (mut hasher, mut length) = (Hasher::default(), 0_u64);
    let mut buffer = vec![0; 65_536];
    loop {
        let read = std::io::Read::read(&mut file, &mut buffer).map_err(|_| missing())?;
        if read == 0 {
            return Ok((length, hasher.finish()));
        }
        hasher.update(&buffer[..read]);
        length += u64::try_from(read).expect("usize fits u64");
    }
}

/// The arguments a save is deduplicated on: its upload is a connection
/// handle, compared by the digest and length it carries.
fn save_args(params: &FileSave) -> scryne_protocol::types::Object {
    let mut args = Call::FileSave(params.clone()).params();
    args.remove("uploadId");
    args
}

/// The current length of a replace target, the preimage to reserve for.
fn preimage_length(shared: &Shared, target: &Location) -> u64 {
    shared
        .files
        .place(shared, target)
        .ok()
        .and_then(|place| std::fs::metadata(place.entry).ok())
        .map_or(0, |meta| meta.len())
}

/// `file.save`: retained-record lookup, the upload, recovery capacity,
/// admission, then the save on a blocking thread.
pub async fn save(
    shared: &Arc<Shared>,
    context: &Context,
    params: FileSave,
    received: Instant,
) -> Result<Operation, RpcError> {
    let args = save_args(&params);
    let operation_id = params.operation_id.clone();
    let target = params.target.clone();
    let creates = params.mode == SaveMode::Create;
    if let Some(existing) = shared.ops.retained(&operation_id, "file.save", &args)? {
        return Ok(existing);
    }
    let connection = &context.connection_id;
    let upload = shared.files.uploads.take(connection, &params.upload_id, &params.sha256, params.length.0)?;
    let preimage = match params.mode {
        SaveMode::Replace => {
            let target = params.target.clone();
            blocking(shared, move |shared| Ok(preimage_length(shared, &target))).await.unwrap_or(0)
        }
        SaveMode::Create => 0,
    };
    shared.files.recovery.sweep(&shared.ops);
    let mut reservation = match shared.files.recovery.reserve(preimage + upload.length) {
        Ok(reservation) => reservation,
        Err(error) => {
            shared.files.uploads.untake(connection, &params.upload_id, &upload);
            return Err(error);
        }
    };
    let begun = shared.ops.begin(&operation_id, "file.save", &args, received, params.deadline_ms);
    let operation = match begun {
        Ok(Begun::Run(operation)) => operation,
        Ok(Begun::Existing(operation)) => {
            shared.files.uploads.untake(connection, &params.upload_id, &upload);
            return Ok(operation);
        }
        Err(error) => {
            shared.files.uploads.untake(connection, &params.upload_id, &upload);
            return Err(error);
        }
    };
    if let Err(error) = shared.files.retain_submitted(&operation_id, &upload) {
        return Ok(shared.ops.run_now(operation, |_| Err(Failure::Error(error))));
    }
    let done = shared
        .ops
        .run(operation, |control| {
            let shared = Arc::clone(shared);
            async move {
                let (worker, saving) = (Arc::clone(&shared), operation_id.clone());
                let work = tokio::task::spawn_blocking(move || {
                    worker.files.save(&worker, &control, &saving, &params, &upload)
                });
                let result = work.await.unwrap_or_else(|_| {
                    Err(Failure::Unknown(RpcError::app(ErrorKind::UnknownOutcome, "The save stopped unexpectedly")))
                });
                // Counted before the operation is finished: from then on an
                // acknowledgement may release what was kept.
                reservation.stored(shared.files.recovery.kept(&operation_id));
                drop(reservation);
                result
            }
        })
        .await;
    if done.state == scryne_protocol::types::OperationState::Succeeded
        && let Ok(place) = shared.files.place(shared, &target)
    {
        // A save that made a file changes the names a search finds.
        if creates {
            shared.touched(&place.entry);
        } else {
            shared.git.touched(&place.entry);
        }
    }
    Ok(done)
}

/// Runs an admitted entry change on a blocking thread and records it.
async fn entry_change(
    shared: &Arc<Shared>,
    operation: Operation,
    work: impl FnOnce(&Shared, &Control) -> Result<Value, Failure> + Send + 'static,
) -> Operation {
    shared
        .ops
        .run(operation, |control| {
            let shared = Arc::clone(shared);
            async move {
                tokio::task::spawn_blocking(move || work(&shared, &control)).await.unwrap_or_else(|_| {
                    Err(Failure::Unknown(RpcError::app(ErrorKind::UnknownOutcome, "The work stopped unexpectedly")))
                })
            }
        })
        .await
}

/// `file.mkdir`, admitted as `operation`.
pub async fn mkdir(shared: &Arc<Shared>, operation: Operation, params: FileMkdir) -> Operation {
    entry_change(shared, operation, move |shared, control| shared.files.mkdir(shared, control, &params)).await
}

/// `file.rename`, admitted as `operation`.
pub async fn rename(shared: &Arc<Shared>, operation: Operation, params: FileRename) -> Operation {
    entry_change(shared, operation, move |shared, control| shared.files.rename(shared, control, &params)).await
}

/// `file.copy`, admitted as `operation`: a job whose progress
/// `operation.get` reports while it runs.
pub async fn copy(shared: &Arc<Shared>, operation: Operation, params: FileCopy) -> Operation {
    entry_change(shared, operation, move |shared, control| shared.files.copy(shared, control, &params)).await
}

/// `file.delete`, admitted as `operation`.
pub async fn delete(shared: &Arc<Shared>, operation: Operation, params: FileDelete) -> Operation {
    entry_change(shared, operation, move |shared, control| shared.files.delete(shared, control, &params)).await
}
