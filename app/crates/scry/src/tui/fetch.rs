//! A connection worker's documents: file reads, file watches and Git diff
//! reads, reported to the TUI as [`Update`]s.
//!
//! A read stats the file first: bytes whose digest the TUI already has are
//! not fetched again (hash-first reconciliation), a file past the size
//! limit is not fetched at all, and anything else is read as ranges bound
//! to one revision and checked whole. Frames of other streams that arrive
//! meanwhile, such as terminal output, are kept in order for the worker.
//! Each watched file has its own subscription; a resync ends it and says
//! so, so the TUI watches again and rechecks. The Files tree's expanded
//! folders are watched in batches of up to [`FOLDER_BATCH`], in at most
//! [`FOLDER_WATCHES`] subscriptions, and a change in one lists it again;
//! the TUI hears which go unwatched. Git is only read. Folder
//! listings come a page at a time, as the TUI asks for each; file-name
//! searches and the check before a new file's draft are single calls.
//!
//! An archive, PDF, video or audio file is never read: a view stats it,
//! then asks the daemon for its listing (`file.archive`, every page at the
//! stat's revision) or its preview (`file.preview`, the image's PNG taken
//! as a read's stream is), so a remote archive or video is never
//! downloaded whole (spec 023).

use std::collections::VecDeque;
use std::time::Duration;

use scryne_client::files::{Download, Listing, missing_tool};
use scryne_protocol::events::{DaemonEvent, FileChangeKind, FileEvent};
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{
    ArchivePage, DiffResult, FileEntry, NameHits, Preview, PreviewDetails, ReadResult, Stat, Subfolder, Watching,
};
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
/// Folders one watch holds: the most locations `file.watch` takes.
pub const FOLDER_BATCH: usize = 200;
/// The most subscriptions the Files tree's watches take, of the
/// connection's limit (32 by default) that documents' watches and the
/// state subscription share.
pub const FOLDER_WATCHES: usize = 4;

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
    /// What the daemon makes of a file Preview shows without reading it:
    /// an archive's listing or a preview, unless the file still has digest
    /// `known`.
    View {
        request: u64,
        file: Location,
        known: Option<Digest>,
        what: View,
    },
    Watch(Location),
    Unwatch(Location),
    /// Watch these folders of the Files tree, and no others: the whole set.
    WatchFolders(Vec<Location>),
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

/// What a view asks the daemon to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// An archive's entries.
    Archive,
    /// A PDF's, video's or audio file's preview, its image fitting
    /// `width` by `height` pixels.
    Preview { width: u32, height: u32 },
}

/// A preview as made: its details and its image, a PNG, when it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Previewed {
    pub details: PreviewDetails,
    pub image: Option<Vec<u8>>,
}

/// What a view found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Viewed {
    /// The digest the TUI has: nothing was made.
    Same(FileVersion),
    Archive(Listing),
    Preview(FileVersion, Previewed),
}

/// Why a view has nothing to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unviewed {
    /// A program it needs is missing on the workspace's host, by name.
    Missing(String),
    Failed(String),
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
    /// The Files tree's folders, a batch to each subscription.
    folders: Vec<(Id, Vec<Location>)>,
    /// The folders the TUI wants watched.
    wanted: Vec<Location>,
    /// Folders whose own watch the daemon ended: left unwatched until the
    /// TUI no longer wants them.
    failed: Vec<Location>,
    /// The wanted folders the TUI was last told no watch holds.
    unwatched: Vec<Location>,
}

/// The folder holding a location, if it is not a root.
fn parent(location: &Location) -> Option<Location> {
    let mut parent = location.clone();
    parent.segments.pop()?;
    Some(parent)
}

/// The wanted folders a watch event's changes touch: each change's
/// location, where it went, and the folders holding them.
pub fn relisted(wanted: &[Location], changes: &[scryne_protocol::events::FileChange]) -> Vec<Location> {
    let mut relist: Vec<Location> = Vec::new();
    for change in changes {
        let places = [
            Some(change.location.clone()),
            parent(&change.location),
            change.to.clone(),
            change.to.as_ref().and_then(parent),
        ];
        for place in places.into_iter().flatten() {
            if wanted.contains(&place) && !relist.contains(&place) {
                relist.push(place);
            }
        }
    }
    relist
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

/// A call whose failure names a missing program when it is one.
async fn made<T: DeserializeOwned>(
    session: &mut Session,
    method: &str,
    params: Value,
) -> Result<Result<T, Unviewed>, Ended> {
    Ok(match call(session, method, params).await? {
        Ok(value) => serde_json::from_value(value)
            .map_err(|error| Unviewed::Failed(format!("an unreadable reply to {method}: {error}"))),
        Err(error) => Err(missing_tool(&error).map_or(Unviewed::Failed(error.message), Unviewed::Missing)),
    })
}

/// Stats a file and, unless the TUI has its digest already, has the
/// daemon list it or make its preview at the stat's revision.
async fn view(
    session: &mut Session,
    file: &Location,
    known: Option<Digest>,
    what: View,
) -> Result<Result<Viewed, Unviewed>, Ended> {
    let stat: Stat = match ask(session, "file.stat", json!({"file": file})).await? {
        Ok(stat) => stat,
        Err(reason) => return Ok(Err(Unviewed::Failed(reason))),
    };
    let version = stat.version;
    if known == Some(version.sha256) {
        return Ok(Ok(Viewed::Same(version)));
    }
    let revision = version.revision;
    match what {
        View::Archive => {
            let params = json!({"file": file, "expectedRevision": revision});
            let mut listing = match made::<ArchivePage>(session, "file.archive", params).await? {
                Ok(page) => Listing::new(page),
                Err(why) => return Ok(Err(why)),
            };
            while let Some(cursor) = listing.next().cloned() {
                let params = json!({"file": file, "expectedRevision": revision, "cursor": cursor});
                let page = match made::<ArchivePage>(session, "file.archive", params).await? {
                    Ok(page) => page,
                    Err(why) => return Ok(Err(why)),
                };
                if listing.push(page).is_err() {
                    return Ok(Err(Unviewed::Failed("the archive changed while it was listed".into())));
                }
            }
            Ok(Ok(Viewed::Archive(listing)))
        }
        View::Preview { width, height } => {
            let window = u64::from(session.initialized().limits.stream_window_bytes);
            let params = json!({"file": file, "expectedRevision": revision, "width": width, "height": height,
                "credit": U64(window)});
            let preview = match made::<Preview>(session, "file.preview", params).await? {
                Ok(preview) => preview,
                Err(why) => return Ok(Err(why)),
            };
            let image = match &preview.image {
                Some(stream) => match take(session, stream, window).await? {
                    Ok(bytes) => Some(bytes),
                    Err(reason) => return Ok(Err(Unviewed::Failed(reason))),
                },
                None => None,
            };
            Ok(Ok(Viewed::Preview(preview.version, Previewed { details: preview.details, image })))
        }
    }
}

impl Files {
    /// The watch is one of these.
    pub fn owns(&self, subscription: &Id) -> bool {
        self.watches.iter().any(|(id, _)| id == subscription) || self.folders.iter().any(|(id, _)| id == subscription)
    }

    /// The connection went: its watches went with it.
    pub fn lost(&mut self) {
        self.watches.clear();
        self.folders.clear();
        self.wanted.clear();
        self.failed.clear();
        self.unwatched.clear();
    }

    /// Watches the Files tree's folders: batches holding a folder no longer
    /// wanted end, after the folders still wanted are watched again, so
    /// none goes unwatched between; new folders join new batches.
    async fn watch_folders(
        &mut self,
        out: &Reporter<'_>,
        session: &mut Session,
        wanted: Vec<Location>,
    ) -> Result<(), Ended> {
        let mut deduped: Vec<Location> = Vec::with_capacity(wanted.len());
        for folder in wanted {
            if !deduped.contains(&folder) {
                deduped.push(folder);
            }
        }
        self.wanted = deduped;
        let wanted = &self.wanted;
        self.failed.retain(|folder| wanted.contains(folder));
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut self.folders)
            .into_iter()
            .partition(|(_, batch)| batch.iter().all(|folder| self.wanted.contains(folder)));
        self.folders = kept;
        let pool: Vec<Location> = self
            .wanted
            .iter()
            .filter(|folder| {
                !self.failed.contains(folder) && !self.folders.iter().any(|(_, batch)| batch.contains(folder))
            })
            .cloned()
            .collect();
        for batch in pool.chunks(FOLDER_BATCH) {
            self.watch_batch(session, batch.to_vec()).await?;
        }
        for (subscription, _) in dropped {
            let _ = call(session, "file.unwatch", json!({"subscriptionId": subscription})).await?;
        }
        self.report_unwatched(out)
    }

    /// Watches one batch of folders, within [`FOLDER_WATCHES`]; refused or
    /// past it, they go unwatched.
    async fn watch_batch(&mut self, session: &mut Session, batch: Vec<Location>) -> Result<(), Ended> {
        if batch.is_empty() || self.folders.len() >= FOLDER_WATCHES {
            return Ok(());
        }
        if let Ok(watching) = ask::<Watching>(session, "file.watch", json!({"locations": batch})).await? {
            self.folders.push((watching.subscription_id, batch));
        }
        Ok(())
    }

    /// Tells the TUI which wanted folders no watch holds, when that moved;
    /// one watched again after it was not is listed again, since a change
    /// meanwhile went unseen.
    fn report_unwatched(&mut self, out: &Reporter<'_>) -> Result<(), Ended> {
        let unwatched: Vec<Location> = self
            .wanted
            .iter()
            .filter(|folder| !self.folders.iter().any(|(_, batch)| batch.contains(folder)))
            .cloned()
            .collect();
        let rewatched: Vec<Location> = self
            .unwatched
            .iter()
            .filter(|folder| self.wanted.contains(folder) && !unwatched.contains(folder))
            .cloned()
            .collect();
        if !rewatched.is_empty() {
            out.send(Update::Relist(rewatched))?;
        }
        if unwatched != self.unwatched {
            out.send(Update::Unwatched(unwatched.clone()))?;
            self.unwatched = unwatched;
        }
        Ok(())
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
            FileCommand::View { request, file, known, what } => {
                let outcome = view(session, &file, known, what).await?;
                out.send(Update::Viewed { request, outcome })?;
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
            FileCommand::WatchFolders(folders) => self.watch_folders(out, session, folders).await?,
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
        if self.folders.iter().any(|(id, _)| *id == event.subscription_id) {
            let relist = relisted(&self.wanted, &event.changes);
            if !relist.is_empty() {
                out.send(Update::Relist(relist))?;
            }
            return Ok(());
        }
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

    /// The daemon ended a watch. A batch of folders is listed again and
    /// watched again in halves, so a folder too large to watch (overflow)
    /// ends only its own watch in the end, and is left unwatched.
    pub async fn resync(
        &mut self,
        out: &Reporter<'_>,
        session: &mut Session,
        subscription: &Id,
        reason: String,
    ) -> Result<(), Ended> {
        if let Some(index) = self.folders.iter().position(|(id, _)| id == subscription) {
            let (_, batch) = self.folders.remove(index);
            out.send(Update::Relist(batch.clone()))?;
            if let [folder] = batch.as_slice() {
                self.failed.push(folder.clone());
            } else {
                let (first, second) = batch.split_at(batch.len() / 2);
                self.watch_batch(session, first.to_vec()).await?;
                self.watch_batch(session, second.to_vec()).await?;
            }
            return self.report_unwatched(out);
        }
        if let Some(index) = self.watches.iter().position(|(id, _)| id == subscription) {
            let (_, file) = self.watches.remove(index);
            out.send(Update::File { file, news: FileNews::Resync(reason) })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::events::FileChange;
    use scryne_protocol::types::Name;

    use super::*;

    fn at(names: &[&str]) -> Location {
        Location {
            workspace_id: Id::new("w1").unwrap(),
            root_id: Id::new("r1").unwrap(),
            segments: names.iter().map(|name| Name::utf8(*name)).collect(),
        }
    }

    fn change(location: Location, kind: FileChangeKind, to: Option<Location>) -> FileChange {
        FileChange { location, kind, to, native_id: None }
    }

    /// A child added lists its folder again; a folder renamed lists the
    /// folders it left and joined, and itself where still wanted; a change
    /// in a folder no longer wanted lists nothing.
    #[test]
    fn a_watch_event_lists_again_the_wanted_folders_it_touches() {
        let wanted = [at(&[]), at(&["docs"]), at(&["src"]), at(&["src", "tui"])];
        let added = change(at(&["docs", "new"]), FileChangeKind::ChildAdded, None);
        assert_eq!(relisted(&wanted, &[added.clone(), added]), [at(&["docs"])], "once");
        let moved = change(at(&["src", "tui"]), FileChangeKind::Renamed, Some(at(&["docs", "tui"])));
        assert_eq!(relisted(&wanted, &[moved]), [at(&["src", "tui"]), at(&["src"]), at(&["docs"])]);
        let elsewhere = change(at(&["tools", "x"]), FileChangeKind::ChildRemoved, None);
        assert!(relisted(&wanted, &[elsewhere]).is_empty(), "tools is not wanted");
    }
}
