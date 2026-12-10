//! Entries between and within workspaces, shared by `scry`'s commands and
//! `scry tui`. Within one workspace the daemon renames, copies and deletes
//! (`file.rename`, `file.copy`, `file.delete`, `file.mkdir`), each recorded
//! as a pending operation before it is sent. Between two workspaces `scry`
//! carries the entries itself, since daemons never contact each other: it
//! reads each file from the source, makes its folders with `file.mkdir` and
//! its files with create-if-absent saves in the destination, through the
//! client's temporary storage, and checks each file's SHA-256 where it
//! arrived. A move deletes the source permanently only after every file
//! arrived and was checked, and the source is still what was read.

use std::path::{Path, PathBuf};

use scryne_client::files::{LightSave, Outcome};
use scryne_client::pending::{EntryCall, EntryOutcome, PendingStore, may_have_run};
use scryne_protocol::methods::{Accepted, EntryKind, FileDelete, FileEntry, FileMkdir};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Id, Location, Name, Page, Revision};
use serde_json::json;

use crate::files::{Record, display, download, light_save, stat_of};
use crate::native::{Session, describe};
use crate::run::{Error, Result, wall_ms};

/// One workspace's end: a ready session, its workspace, and where its
/// pending records go.
pub struct End<'a, S> {
    pub session: &'a mut Session,
    pub workspace_id: &'a Id,
    pub pending: &'a mut S,
}

/// What a transfer has done so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Folders made and files arrived, of `total`.
    pub done: usize,
    pub total: usize,
    /// The entry that just arrived.
    pub location: Location,
}

/// Who follows a transfer: the command line, or the TUI's progress.
pub trait Watch: Send {
    /// One entry arrived. False stops the transfer before the next one.
    fn step(&mut self, step: &Step) -> bool;
    /// Something the user is told, such as a pending record that could not
    /// be stored.
    fn notice(&mut self, notice: String);
    /// While an entry change runs: every [`BESIDE`], `None`, and each reply
    /// to a request this named; it may name one to send beside the change
    /// on its connection, such as the operation's lookup for its progress,
    /// or its cancellation. None by default.
    fn beside(
        &mut self,
        operation: &Id,
        reply: Option<std::result::Result<serde_json::Value, RpcError>>,
    ) -> Option<(&'static str, serde_json::Value)> {
        let _ = (operation, reply);
        None
    }
}

/// How often [`Watch::beside`] is asked while an entry change runs.
pub const BESIDE: std::time::Duration = std::time::Duration::from_millis(400);

/// Why a transfer whose [`Watch`] stopped it ended.
pub const STOPPED: &str = "the transfer was stopped";

/// The deadline of a folder or delete change.
const ENTRY_DEADLINE_MS: u32 = 60_000;

/// Every entry of a folder, page by page, or `None` when it is not there.
async fn listing(session: &mut Session, folder: &Location) -> Result<Option<Vec<FileEntry>>> {
    let mut entries = Vec::new();
    let mut cursor: Option<Id> = None;
    loop {
        let mut params = json!({"location": folder, "limit": 500});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page: Page<FileEntry> = match session.call("file.list", params).await {
            Ok(Ok(value)) => {
                serde_json::from_value(value).map_err(|error| Error::Failed(format!("an unreadable reply: {error}")))?
            }
            Ok(Err(error)) if error.kind() == Some(ErrorKind::NotFound) && cursor.is_none() => return Ok(None),
            Ok(Err(error)) => return Err(Error::Failed(error.message)),
            Err(lost) => return Err(Error::Failed(describe(&lost))),
        };
        entries.extend(page.items);
        match page.next_cursor {
            None => return Ok(Some(entries)),
            next => cursor = next,
        }
    }
}

/// Every entry of a folder that must be there.
async fn list_all(session: &mut Session, folder: &Location) -> Result<Vec<FileEntry>> {
    listing(session, folder).await?.ok_or_else(|| Error::Failed(format!("{}: no such folder", display(folder))))
}

/// `base` with `names` after it.
pub fn at(base: &Location, names: &[Name]) -> Location {
    let mut location = base.clone();
    location.segments.extend_from_slice(names);
    location
}

/// The kind of the entry at `location`, from its folder's listing, or
/// `None` when nothing is there. A root is a folder. A name spelled
/// otherwise than on disk is found when only one entry matches it ignoring
/// case, as a case-insensitive volume finds it.
pub async fn kind_of(session: &mut Session, location: &Location) -> Result<Option<EntryKind>> {
    let Some((name, parent)) = location.segments.split_last() else { return Ok(Some(EntryKind::Directory)) };
    let folder = Location { segments: parent.to_vec(), ..location.clone() };
    let Some(entries) = listing(session, &folder).await? else { return Ok(None) };
    if let Some(entry) = entries.iter().find(|entry| &entry.name == name) {
        return Ok(Some(entry.kind));
    }
    let folded = name.value.to_lowercase();
    let mut alike = entries.iter().filter(|entry| entry.name.value.to_lowercase() == folded);
    Ok(match (alike.next(), alike.next()) {
        (Some(entry), None) => Some(entry.kind),
        _ => None,
    })
}

/// Whether `location` can be listed: a folder, or a link to one.
pub async fn is_folder(session: &mut Session, location: &Location) -> Result<bool> {
    match session.call("file.list", json!({"location": location, "limit": 1})).await {
        Ok(Ok(_)) => Ok(true),
        Ok(Err(_)) => Ok(false),
        Err(lost) => Err(Error::Failed(describe(&lost))),
    }
}

/// An entry mutation: recorded, sent and judged. A lost reply, or an error
/// that leaves the outcome open, is an unknown outcome whose record makes
/// the next connection look it up.
pub async fn entry<S: PendingStore>(
    end: &mut End<'_, S>,
    call: &EntryCall,
    watch: &mut (dyn Watch + Send),
) -> Result<EntryOutcome> {
    if let Some(notice) = call.prepare(end.pending, end.workspace_id, wall_ms()) {
        watch.notice(notice);
    }
    let operation_id = call.operation_id().clone();
    let mut beside = |reply| watch.beside(&operation_id, reply);
    let replied = end.session.call_beside(call.method(), call.params(), BESIDE, &mut beside).await;
    let operation = match replied {
        Err(lost) => return Err(Error::Unknown { operation_id, message: describe(&lost) }),
        Ok(Err(error)) if may_have_run(&error) => return Err(Error::Unknown { operation_id, message: error.message }),
        Ok(Err(error)) => {
            let _ = end.pending.remove(end.workspace_id, &operation_id);
            return Err(Error::Failed(error.message));
        }
        Ok(Ok(value)) => {
            serde_json::from_value::<Accepted>(value)
                .map_err(|error| Error::Failed(format!("an unreadable reply: {error}")))?
                .operation
        }
    };
    Ok(call.settle(end.pending, end.workspace_id, &operation))
}

/// The error an entry outcome other than done is, naming `what`.
pub fn outcome_error(outcome: EntryOutcome, what: &str) -> Error {
    match outcome {
        EntryOutcome::Done(_) => Error::Failed(format!("{what}: an unexpected result")),
        EntryOutcome::Conflict { kind: Some(kind), location, .. } => {
            let at = location.map_or_else(|| what.to_string(), |location| display(&location));
            Error::Failed(format!("{at} exists ({}); --replace sends it to Trash first", crate::files::kind_name(kind)))
        }
        EntryOutcome::Conflict { revision: Some(revision), .. } => {
            Error::Failed(format!("conflict: {what} changed; it is now at {}", revision.as_str()))
        }
        EntryOutcome::Conflict { error, location: Some(location), .. } => {
            Error::Failed(format!("{}: {}", error.message, display(&location)))
        }
        EntryOutcome::Failed { error, partial: true } => Error::Failed(format!("{} (effect: partial)", error.message)),
        EntryOutcome::Conflict { error, .. } | EntryOutcome::Failed { error, partial: false } => {
            Error::Failed(error.message)
        }
        EntryOutcome::Unknown(operation) => {
            let message = operation.error.map_or_else(|| "the outcome is unknown".to_string(), |error| error.message);
            Error::Unknown { operation_id: operation.operation_id, message }
        }
        EntryOutcome::Running => Error::Failed(format!("{what} is still running")),
    }
}

/// A transfer between two workspaces.
#[derive(Clone, Debug)]
pub struct Request {
    /// A file or a folder in the source workspace.
    pub source: Location,
    /// Where it goes in the destination workspace, name and all.
    pub to: Location,
    /// Delete the source once everything arrived.
    pub moving: bool,
    /// Send an existing destination to Trash first.
    pub replace: bool,
    /// The source file's revision the user observed; the transfer observes
    /// it otherwise.
    pub revision: Option<Revision>,
}

/// A finished transfer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Every file that arrived and was checked.
    pub arrived: Vec<Location>,
    /// Source entries that are neither files nor folders, not sent.
    pub skipped: Vec<Location>,
    /// An existing destination went to Trash first.
    pub replaced: bool,
    /// The source was deleted: a move that skipped nothing.
    pub source_deleted: bool,
}

/// Why a transfer stopped.
#[derive(Debug)]
pub enum Stop {
    /// An entry is at the destination; nothing was sent.
    Exists { location: Location, kind: EntryKind },
    /// It stopped. The source is untouched; `arrived` lists the files that
    /// arrived and were checked, which stay.
    Interrupted { error: Error, arrived: Vec<Location> },
}

/// One source entry to send, by its names below the source.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    Folder(Vec<Name>),
    File(Vec<Name>),
}

/// The source's files and folders, each folder before what it holds, and
/// the entries that are neither, which are skipped.
async fn walk(session: &mut Session, source: &Location, kind: EntryKind) -> Result<(Vec<Item>, Vec<Location>)> {
    if kind == EntryKind::File {
        return Ok((vec![Item::File(Vec::new())], Vec::new()));
    }
    let (mut items, mut skipped, mut folders) = (vec![Item::Folder(Vec::new())], Vec::new(), vec![Vec::new()]);
    while let Some(below) = folders.pop() {
        for entry in list_all(session, &at(source, &below)).await? {
            let mut names: Vec<Name> = below.clone();
            names.push(entry.name);
            match entry.kind {
                EntryKind::File => items.push(Item::File(names)),
                EntryKind::Directory => {
                    items.push(Item::Folder(names.clone()));
                    folders.push(names);
                }
                EntryKind::Symlink | EntryKind::Other => skipped.push(at(source, &names)),
            }
        }
    }
    Ok((items, skipped))
}

/// The client's temporary storage for one transfer, removed when dropped.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A file carried from one workspace to the other.
struct Carried {
    revision: Revision,
    arrived: Location,
}

/// Copies or moves `request.source` from `from` to `request.to` in `to`,
/// through `temp`, the client's temporary storage, which is removed after.
pub async fn transfer<A: PendingStore, B: PendingStore>(
    from: &mut End<'_, A>,
    to: &mut End<'_, B>,
    request: &Request,
    temp: &Path,
    watch: &mut (dyn Watch + Send),
) -> std::result::Result<Report, Stop> {
    let mut report = Report::default();
    let stop = |error: Error, arrived: &[Location]| Stop::Interrupted { error, arrived: arrived.to_vec() };
    let source = &request.source;
    let kind = match kind_of(from.session, source).await {
        Ok(Some(kind)) => kind,
        Ok(None) => return Err(stop(Error::Failed(format!("{}: no such file or folder", display(source))), &[])),
        Err(error) => return Err(stop(error, &[])),
    };
    if !matches!(kind, EntryKind::File | EntryKind::Directory) {
        let message = format!("{} is neither a file nor a folder; only those go between workspaces", display(source));
        return Err(stop(Error::Failed(message), &[]));
    }
    let (items, skipped) = walk(from.session, source, kind).await.map_err(|error| stop(error, &[]))?;
    report.skipped = skipped;

    // An existing destination conflicts, or with `replace` goes to Trash.
    match kind_of(to.session, &request.to).await.map_err(|error| stop(error, &[]))? {
        None => {}
        Some(kind) if !request.replace => return Err(Stop::Exists { location: request.to.clone(), kind }),
        Some(kind) => {
            let expected_revision = if kind == EntryKind::File {
                Some(stat_of(to.session, &request.to).await.map_err(|error| stop(error, &[]))?.revision)
            } else {
                None
            };
            let call = EntryCall::Delete(FileDelete {
                operation_id: scryned::server::new_id(),
                deadline_ms: ENTRY_DEADLINE_MS,
                location: request.to.clone(),
                expected_revision,
                permanent: None,
            });
            match entry(to, &call, watch).await.map_err(|error| stop(error, &[]))? {
                EntryOutcome::Done(_) => report.replaced = true,
                other => return Err(stop(outcome_error(other, &display(&request.to)), &[])),
            }
        }
    }

    scryned::platform::private_dir(temp).map_err(|error| stop(Error::Failed(error.to_string()), &[]))?;
    let temporary = Temporary(temp.to_path_buf());
    let mut carried: Vec<Carried> = Vec::new();
    let arrived = |carried: &[Carried]| carried.iter().map(|file| file.arrived.clone()).collect::<Vec<_>>();
    let total = items.len();
    for (n, item) in items.iter().enumerate() {
        let landed = match item {
            Item::Folder(names) => {
                let location = at(&request.to, names);
                let call = EntryCall::Mkdir(FileMkdir {
                    operation_id: scryned::server::new_id(),
                    deadline_ms: ENTRY_DEADLINE_MS,
                    location: location.clone(),
                });
                match entry(to, &call, watch).await {
                    Ok(EntryOutcome::Done(_)) => location,
                    Ok(other) => return Err(stop(outcome_error(other, &display(&location)), &arrived(&carried))),
                    Err(error) => return Err(stop(error, &arrived(&carried))),
                }
            }
            Item::File(names) => {
                let file = carry(from, to, request, names, &temporary.0, watch)
                    .await
                    .map_err(|error| stop(error, &arrived(&carried)))?;
                let location = file.arrived.clone();
                carried.push(file);
                location
            }
        };
        if !watch.step(&Step { done: n + 1, total, location: landed }) {
            return Err(stop(Error::Failed(STOPPED.into()), &arrived(&carried)));
        }
    }
    drop(temporary);
    report.arrived = arrived(&carried);
    if !request.moving || !report.skipped.is_empty() {
        return Ok(report);
    }

    // Only a source that is still exactly what was read is deleted.
    let unchanged =
        still(from.session, source, kind, &items, &carried).await.map_err(|error| stop(error, &report.arrived))?;
    if !unchanged {
        let message = format!("{} changed while it was moved; it is kept", display(source));
        return Err(stop(Error::Failed(message), &report.arrived));
    }
    let call = EntryCall::Delete(FileDelete {
        operation_id: scryned::server::new_id(),
        deadline_ms: ENTRY_DEADLINE_MS,
        location: source.clone(),
        expected_revision: (kind == EntryKind::File).then(|| carried[0].revision.clone()),
        permanent: Some(true),
    });
    match entry(from, &call, watch).await {
        Ok(EntryOutcome::Done(_)) => report.source_deleted = true,
        Ok(other) => return Err(stop(outcome_error(other, &display(source)), &report.arrived)),
        Err(error) => return Err(stop(error, &report.arrived)),
    }
    Ok(report)
}

/// One file: read at its current revision (or the one the user named, for
/// the source itself), kept in temporary storage, checked, and created in
/// the destination, whose version must have the same SHA-256.
async fn carry<A: PendingStore, B: PendingStore>(
    from: &mut End<'_, A>,
    to: &mut End<'_, B>,
    request: &Request,
    names: &[Name],
    temp: &Path,
    watch: &mut (dyn Watch + Send),
) -> Result<Carried> {
    let source = at(&request.source, names);
    let version = stat_of(from.session, &source).await?;
    if let Some(revision) = request.revision.as_ref().filter(|_| names.is_empty())
        && revision != &version.revision
    {
        return Err(Error::Failed(format!("the file is at {}, not {}", version.revision.as_str(), revision.as_str())));
    }
    let (revision, sha256) = (version.revision.clone(), version.sha256);
    let bytes = download(from.session, &source, version).await?;
    let kept = temp.join("file");
    let fail = |error: std::io::Error| Error::Failed(format!("the temporary storage {}: {error}", temp.display()));
    std::fs::write(&kept, &bytes).map_err(fail)?;
    drop(bytes);
    let bytes = std::fs::read(&kept).map_err(fail)?;
    let _ = std::fs::remove_file(&kept);
    if Digest::of(&bytes) != sha256 {
        return Err(Error::Failed(format!("the temporary copy of {} did not match its SHA-256", display(&source))));
    }
    let destination = at(&request.to, names);
    let save = LightSave::new(scryned::server::new_id(), destination.clone(), None, bytes);
    let mut notice = |notice: String| watch.notice(notice);
    match light_save(to.session, to.pending, to.workspace_id, &save, Record::Unkept, &mut notice).await? {
        Outcome::Saved { version, .. } if version.sha256 == sha256 => Ok(Carried { revision, arrived: destination }),
        Outcome::Saved { .. } => {
            Err(Error::Failed(format!("{} arrived with another SHA-256 than the source's", display(&destination))))
        }
        Outcome::Conflict { .. } => {
            Err(Error::Failed(format!("{} appeared at the destination", display(&destination))))
        }
        Outcome::Failed(error) => Err(Error::Failed(format!("{}: {}", display(&destination), error.message))),
        Outcome::Unknown(operation) => {
            let message = operation.error.map_or_else(|| "the outcome is unknown".to_string(), |error| error.message);
            Err(Error::Unknown { operation_id: operation.operation_id, message })
        }
        Outcome::Running => unreachable!("a running save is reported unknown"),
    }
}

/// Whether the source still holds exactly the entries that were sent, each
/// file at the revision it was read at.
async fn still(
    session: &mut Session,
    source: &Location,
    kind: EntryKind,
    items: &[Item],
    carried: &[Carried],
) -> Result<bool> {
    let (now, skipped) = walk(session, source, kind).await?;
    if now != items || !skipped.is_empty() {
        return Ok(false);
    }
    let files = items.iter().filter_map(|item| match item {
        Item::File(names) => Some(names),
        Item::Folder(_) => None,
    });
    for (names, file) in files.zip(carried) {
        if stat_of(session, &at(source, names)).await?.revision != file.revision {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_location_below_another_keeps_its_root_and_workspace() {
        let base = Location {
            workspace_id: Id::new("w").unwrap(),
            root_id: Id::new("r").unwrap(),
            segments: vec![Name::utf8("a")],
        };
        let below = at(&base, &[Name::utf8("b"), Name::utf8("c.txt")]);
        assert_eq!((below.workspace_id, below.root_id), (base.workspace_id.clone(), base.root_id.clone()));
        assert_eq!(below.segments, [Name::utf8("a"), Name::utf8("b"), Name::utf8("c.txt")]);
        assert_eq!(at(&base, &[]), base);
    }
}
