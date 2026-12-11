//! A connection worker's documents: file reads, file watches and Git diff
//! reads, reported to the TUI as [`Update`]s.
//!
//! A read stats the file first: bytes whose digest the TUI already has are
//! not fetched again (hash-first reconciliation), a file past the size
//! limit is not fetched at all, and anything else is read as ranges bound
//! to one revision and checked whole. Frames of other streams that arrive
//! meanwhile, such as terminal output, are kept in order for the worker.
//! Each watched file has its own subscription; a resync ends it and says
//! so, so the TUI watches again and rechecks. Git is only read. Folder
//! listings come a page at a time, as the TUI asks for each; file-name
//! searches and the check before a new file's draft are single calls.

use std::collections::VecDeque;
use std::time::Duration;

use scryne_client::files::Download;
use scryne_protocol::events::{DaemonEvent, FileChangeKind, FileEvent};
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{DiffResult, FileEntry, NameHits, ReadResult, Stat, Subfolder, Watching};
use scryne_protocol::rpc::RpcError;
use scryne_protocol::types::{Digest, FileVersion, Id, Location, Page, Revision, StreamDescriptor, U64};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::attachments::{Ended, Reporter};
use super::model::Update;
use crate::native::{Session, describe};

/// The longest a read waits for its stream to move.
const STALL: Duration = Duration::from_secs(30);
/// Entries asked for in one page of a folder listing: the protocol's most.
pub const LIST_PAGE: u32 = 200;

/// What the TUI asks of a worker about files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileCommand {
    /// Read a file unless its bytes still have digest `known`; past
    /// `limit` bytes, report its size instead.
    Read {
        request: u64,
        file: Location,
        known: Option<Digest>,
        limit: u64,
    },
    Watch(Location),
    Unwatch(Location),
    /// A Git diff of one file, `target` as `git.diff` names it.
    Diff {
        request: u64,
        repository: Id,
        file: Location,
        target: &'static str,
        limit: u64,
    },
    /// One page of a folder's entries: the first, or the one after `cursor`.
    List {
        folder: Location,
        cursor: Option<Id>,
    },
    /// Files under a project's roots whose names match `query`, best first.
    Names {
        request: u64,
        project: Id,
        query: String,
        limit: u32,
    },
    /// One page of the folders in `folder`, a path anywhere on the
    /// workspace's host as typed (`~` its home): the first, or the one
    /// after `cursor`.
    Folders {
        request: u64,
        folder: String,
        cursor: Option<Id>,
    },
    /// Before a new file's draft opens: whether `folder` is there to hold
    /// `file`, and whether `file` is taken. Nothing is written.
    Probe {
        request: u64,
        folder: Location,
        file: Location,
    },
}

/// One page of a folder listing and the cursor of the next, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub entries: Vec<FileEntry>,
    pub next: Option<Id>,
    /// How many entries the folder holds, when the daemon says.
    pub total: Option<u32>,
}

/// One page of a folder's subfolders on a host, and the cursor of the
/// next, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    pub folders: Vec<Subfolder>,
    pub next: Option<Id>,
}

/// What the check before a new file's draft found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probed {
    /// The folder could not be listed: it is missing, or not a folder.
    Missing(String),
    /// Something already has the name: a save would conflict. A file's
    /// revision, which a save replacing it names; none for another kind of
    /// entry.
    Taken(Option<Revision>),
    Free,
}

/// What a read found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// The digest the TUI has: nothing was fetched.
    Same(FileVersion),
    Bytes(FileVersion, Vec<u8>),
    TooLarge(FileVersion),
}

/// A diff as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffText {
    pub text: String,
    pub binary: bool,
    pub untracked: bool,
}

/// News of a watched file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileNews {
    /// Changed, replaced or unknown: worth a look.
    Changed,
    /// Renamed or moved to this location in the workspace: an open
    /// document follows it.
    Renamed(Location),
    /// Deleted on the host.
    Deleted,
    /// The daemon ended the watch; watch again and recheck.
    Resync(String),
    /// The watch could not be made.
    Failed(String),
}

/// A worker's watches, by subscription.
#[derive(Default)]
pub struct Files {
    watches: Vec<(Id, Location)>,
}

async fn call(session: &mut Session, method: &str, params: Value) -> Result<Result<Value, RpcError>, Ended> {
    session.call(method, params).await.map_err(|lost| Ended::Lost(describe(&lost)))
}

/// A call whose failure is a reason for the TUI, not the end of the attempt.
async fn ask<T: DeserializeOwned>(
    session: &mut Session,
    method: &str,
    params: Value,
) -> Result<Result<T, String>, Ended> {
    Ok(match call(session, method, params).await? {
        Ok(value) => serde_json::from_value(value).map_err(|error| format!("an unreadable reply to {method}: {error}")),
        Err(error) => Err(error.message),
    })
}

/// A finite stream's bytes, credited as they arrive and checked against
/// its descriptor. Other streams' frames are put back, in order.
async fn take(
    session: &mut Session,
    descriptor: &StreamDescriptor,
    credited: u64,
) -> Result<Result<Vec<u8>, String>, Ended> {
    let limits = &session.initialized().limits;
    let (window, max) = (u64::from(limits.stream_window_bytes), limits.binary_payload_bytes);
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    let stream = descriptor.stream;
    let (mut bytes, mut credited, mut done) = (Vec::new(), credited, false);
    let mut kept: VecDeque<Vec<u8>> = VecDeque::new();
    let deadline = Instant::now() + STALL;
    let (_keep, mut never) = tokio::sync::mpsc::unbounded_channel::<()>();
    let outcome = loop {
        while let Some(raw) = session.frames.pop_front() {
            let ours = match Frame::decode(&raw, max) {
                Ok(frame) if frame.stream == stream => {
                    bytes.extend_from_slice(frame.payload);
                    done |= frame.last;
                    true
                }
                _ => false,
            };
            if !ours {
                kept.push_back(raw);
            }
        }
        if done {
            break Ok(());
        }
        if let Some(at) = session
            .events
            .iter()
            .position(|event| matches!(event, DaemonEvent::StreamFailed(failed) if failed.stream == stream))
        {
            let reason = match session.events.remove(at) {
                Some(DaemonEvent::StreamFailed(failed)) => failed.error.message,
                _ => "the stream failed".into(),
            };
            break Err(reason);
        }
        let have = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if have + window / 2 >= credited {
            credited = have + window;
            let _ = call(session, "stream.credit", json!({"stream": stream, "through": U64(credited)})).await?;
            continue;
        }
        if Instant::now() > deadline {
            break Err("the read stalled".into());
        }
        session.wait(&mut never, Duration::from_secs(5)).await.map_err(|lost| Ended::Lost(describe(&lost)))?;
    };
    while let Some(raw) = kept.pop_back() {
        session.frames.push_front(raw);
    }
    if let Err(reason) = outcome {
        return Ok(Err(reason));
    }
    let digest = Digest::of(&bytes);
    let length = u64::try_from(bytes.len()).ok();
    if descriptor.sha256.is_some_and(|expected| expected != digest)
        || descriptor.length.is_some_and(|expected| Some(expected.0) != length)
    {
        return Ok(Err("the bytes did not match their digest".into()));
    }
    let _ = call(session, "stream.finish", json!({"stream": stream, "sha256": digest})).await?;
    Ok(Ok(bytes))
}

/// One range of a file at `version`.
async fn range(
    session: &mut Session,
    file: &Location,
    version: &FileVersion,
    offset: u64,
    length: u32,
) -> Result<Result<Vec<u8>, String>, Ended> {
    let window = u64::from(session.initialized().limits.stream_window_bytes);
    let params = json!({"file": file, "expectedRevision": version.revision, "offset": U64(offset),
        "length": length, "credit": U64(window)});
    let read: ReadResult = match ask(session, "file.read", params).await? {
        Ok(read) => read,
        Err(reason) => return Ok(Err(reason)),
    };
    if read.version.revision != version.revision {
        return Ok(Err("the file changed while it was read".into()));
    }
    take(session, &read.stream, window).await
}

/// Stats a file and reads it unless the TUI has its bytes already.
async fn read(
    session: &mut Session,
    file: &Location,
    known: Option<Digest>,
    limit: u64,
) -> Result<Result<Fetched, String>, Ended> {
    let stat: Stat = match ask(session, "file.stat", json!({"file": file})).await? {
        Ok(stat) => stat,
        Err(reason) => return Ok(Err(reason)),
    };
    let version = stat.version;
    if known == Some(version.sha256) {
        return Ok(Ok(Fetched::Same(version)));
    }
    if version.length.0 > limit {
        return Ok(Ok(Fetched::TooLarge(version)));
    }
    let chunk = session.initialized().limits.file_chunk_bytes;
    let mut download = Download::new(version);
    while let Some((offset, length)) = download.next(chunk) {
        let version = download.version.clone();
        let bytes = match range(session, file, &version, offset, length).await? {
            Ok(bytes) => bytes,
            Err(reason) => return Ok(Err(reason)),
        };
        if let Err(why) = download.push(&version, offset, &bytes) {
            return Ok(Err(format!("the read was discarded: {why:?}")));
        }
    }
    let version = download.version.clone();
    Ok(match download.finish() {
        Ok(bytes) => Ok(Fetched::Bytes(version, bytes)),
        Err(_) => Err("the file changed while it was read; nothing was kept".into()),
    })
}

impl Files {
    /// The watch is one of these.
    pub fn owns(&self, subscription: &Id) -> bool {
        self.watches.iter().any(|(id, _)| id == subscription)
    }

    /// The connection went: its watches went with it.
    pub fn lost(&mut self) {
        self.watches.clear();
    }

    pub async fn command(
        &mut self,
        out: &Reporter<'_>,
        session: &mut Session,
        command: FileCommand,
    ) -> Result<(), Ended> {
        match command {
            FileCommand::Read { request, file, known, limit } => {
                let outcome = read(session, &file, known, limit).await?;
                out.send(Update::Read { request, outcome })?;
            }
            FileCommand::Watch(file) => {
                if self.watches.iter().any(|(_, watched)| *watched == file) {
                    return Ok(());
                }
                match ask::<Watching>(session, "file.watch", json!({"locations": [file]})).await? {
                    Ok(watching) => self.watches.push((watching.subscription_id, file)),
                    Err(reason) => out.send(Update::File { file, news: FileNews::Failed(reason) })?,
                }
            }
            FileCommand::Unwatch(file) => {
                let found = self.watches.iter().position(|(_, watched)| *watched == file);
                if let Some(index) = found {
                    let (subscription, _) = self.watches.remove(index);
                    let _ = call(session, "file.unwatch", json!({"subscriptionId": subscription})).await?;
                }
            }
            FileCommand::Diff { request, repository, file, target, limit } => {
                let params = json!({"repositoryId": repository, "path": file, "target": target});
                let outcome = match ask::<DiffResult>(session, "git.diff", params).await? {
                    Ok(result) if result.patch.length.is_some_and(|length| length.0 > limit) => {
                        let _ = call(session, "stream.cancel", json!({"stream": result.patch.stream})).await?;
                        Err(format!("the diff is larger than the {} KiB limit", limit / 1024))
                    }
                    Ok(result) => match take(session, &result.patch, 0).await? {
                        Ok(bytes) => Ok(DiffText {
                            text: String::from_utf8_lossy(&bytes).into_owned(),
                            binary: result.binary,
                            untracked: result.untracked,
                        }),
                        Err(reason) => Err(reason),
                    },
                    Err(reason) => Err(reason),
                };
                out.send(Update::Diff { request, outcome })?;
            }
            FileCommand::List { folder, cursor } => {
                let mut params = json!({"location": folder, "limit": LIST_PAGE});
                if let Some(cursor) = &cursor {
                    params["cursor"] = json!(cursor);
                }
                let outcome = ask::<Page<FileEntry>>(session, "file.list", params).await?.map(|page| Listed {
                    entries: page.items,
                    next: page.next_cursor,
                    total: page.total,
                });
                out.send(Update::Listed { folder, first: cursor.is_none(), outcome })?;
            }
            FileCommand::Names { request, project, query, limit } => {
                let params = json!({"projectId": project, "query": query, "limit": limit});
                let outcome = ask::<NameHits>(session, "search.names", params).await?;
                out.send(Update::Names { request, outcome })?;
            }
            FileCommand::Folders { request, folder, cursor } => {
                let mut params = json!({"nativePath": folder, "limit": LIST_PAGE});
                if let Some(cursor) = &cursor {
                    params["cursor"] = json!(cursor);
                }
                let outcome = ask::<Page<Subfolder>>(session, "host.listFolders", params)
                    .await?
                    .map(|page| Folders { folders: page.items, next: page.next_cursor });
                out.send(Update::Folders { request, first: cursor.is_none(), outcome })?;
            }
            FileCommand::Probe { request, folder, file } => {
                let listed =
                    ask::<Page<FileEntry>>(session, "file.list", json!({"location": folder, "limit": 1})).await?;
                let outcome = match listed {
                    Err(reason) => Probed::Missing(reason),
                    Ok(_) => match ask::<Stat>(session, "file.stat", json!({"file": file})).await? {
                        Ok(stat) => Probed::Taken(Some(stat.version.revision)),
                        Err(_) => Probed::Free,
                    },
                };
                out.send(Update::Probed { request, outcome })?;
            }
        }
        Ok(())
    }

    /// A watch event: one report per watched file it touches, of its last
    /// change: renamed with where to, deleted, or changed.
    pub fn event(&self, out: &Reporter<'_>, event: &FileEvent) -> Result<(), Ended> {
        let Some((_, file)) = self.watches.iter().find(|(id, _)| *id == event.subscription_id) else { return Ok(()) };
        let last = event.changes.iter().rev().find(|change| {
            !matches!(
                change.kind,
                FileChangeKind::ChildAdded | FileChangeKind::ChildRemoved | FileChangeKind::ChildRenamed
            )
        });
        let news = match last {
            None => return Ok(()),
            Some(change) if change.location != *file => FileNews::Changed,
            Some(change) => match (&change.kind, &change.to) {
                (FileChangeKind::Renamed, Some(to)) => FileNews::Renamed(to.clone()),
                (FileChangeKind::Deleted, _) => FileNews::Deleted,
                _ => FileNews::Changed,
            },
        };
        out.send(Update::File { file: file.clone(), news })?;
        Ok(())
    }

    /// The daemon ended a watch.
    pub fn resync(&mut self, out: &Reporter<'_>, subscription: &Id, reason: String) -> Result<(), Ended> {
        if let Some(index) = self.watches.iter().position(|(id, _)| id == subscription) {
            let (_, file) = self.watches.remove(index);
            out.send(Update::File { file, news: FileNews::Resync(reason) })?;
        }
        Ok(())
    }
}
