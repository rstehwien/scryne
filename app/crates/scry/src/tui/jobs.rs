//! File operations, run off the connection workers: New folder, Rename,
//! Move to…, Copy to…, Duplicate and Move to Trash. Each job opens its own
//! session to every workspace it touches, so a long copy never holds up a
//! worker's terminals, reads or saves.
//!
//! Within one workspace the daemon does the work (`file.mkdir`,
//! `file.rename`, `file.copy`, `file.delete`), each recorded in the
//! pending-operation store before it is sent, through
//! [`crate::transfer::entry`]; a copy or move looks its operation up
//! beside it for progress, and a stop asks the daemon to cancel it.
//! Between two workspaces [`crate::transfer::transfer`] carries the
//! entries, as `scry mv` and `scry cp` do, and a stop ends it before the
//! next entry, the source untouched. A source's revision, and an existing
//! destination's when it is replaced, are observed here just before the
//! change, as the CLI observes them.
//!
//! Find in files is a job too ([`Work::Search`]): `search.text` on a
//! session of its own, its output stream read with `stream.credit` as
//! `scry search text` reads it, its hits reported in batches as they
//! arrive, and a stop asking the daemon to cancel the operation.
//!
//! Each job reports [`News`] for the workspace it started from.

use std::time::Duration;

use scryne_client::pending::{EntryCall, EntryDone, EntryOutcome};
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{
    Accepted, DeleteEffect, EntryKind, FileCopy, FileDelete, FileMkdir, FileRename, MkdirEffect, OperationResult,
    RenameEffect, SearchText, TextHit,
};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Disposition, Id, Location, Operation, OperationState, U64};
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedSender};

use super::attachments::Ended;
use super::link::{self, Dialer};
use super::model::{Message, Update};
use super::render::Cancel;
use super::save::Store;
use crate::files::{display, stat_of};
use crate::git::SEARCH_DEADLINE_MS;
use crate::native::{Session, describe, incompatible};
use crate::run;
use crate::transfer::{self, End, Report, Request, Step, Stop, Watch, entry, kind_of};

/// The deadline of a folder or delete change.
const DEADLINE_MS: u32 = 60_000;

/// A file operation the TUI asked for: its number, the flag that stops
/// it, and the work.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: u64,
    pub cancel: Cancel,
    pub work: Work,
}

impl PartialEq for Job {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.work == other.work
    }
}

impl Eq for Job {}

/// What a job does, by the workspaces' indexes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Work {
    /// A folder and any missing above it.
    Mkdir { workspace: usize, location: Location },
    /// To Trash, or deleted permanently.
    Delete { workspace: usize, location: Location, permanent: bool },
    /// A rename or move (`moving`), or a copy, within one workspace.
    Within { workspace: usize, from: Location, to: Location, moving: bool, replace: bool },
    /// A move or copy between two workspaces, which `scry` carries.
    Transfer { from: usize, to: usize, source: Location, destination: Location, moving: bool, replace: bool },
    /// Find in files: a text search of a project's folders, or of every
    /// root of the workspace with no project.
    Search { workspace: usize, search: Search },
}

/// What Find in files asks `search.text` for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    /// The project whose folders are searched; none for the workspace's
    /// every root.
    pub project: Option<Id>,
    pub query: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    /// The most hits asked for; the daemon's own limit caps it.
    pub max: u32,
}

impl Work {
    /// The workspace it starts from, which its news is reported for.
    pub fn workspace(&self) -> usize {
        match self {
            Self::Mkdir { workspace, .. }
            | Self::Delete { workspace, .. }
            | Self::Within { workspace, .. }
            | Self::Search { workspace, .. } => *workspace,
            Self::Transfer { from, .. } => *from,
        }
    }
}

/// News of a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// How far it has come, for its progress.
    Progress(String),
    /// Something to tell, such as a pending record not stored.
    Notice(String),
    Ended(Outcome),
    /// A search's hits, in the order found.
    Hits(Vec<TextHit>),
    /// How a search ended.
    Searched(Searched),
}

/// How a search ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Searched {
    /// Every file was searched.
    Complete,
    /// It stopped at its result limit.
    Limit,
    /// Stopped by the user.
    Cancelled,
    Failed(String),
}

/// How a job ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(Done),
    /// An entry is in the way; nothing changed.
    Exists {
        location: Location,
        kind: EntryKind,
    },
    /// The source changed since it was looked at; nothing changed.
    Changed(String),
    /// The host has no Trash; nothing was deleted.
    NoTrash(String),
    /// Stopped by the user, with what is left.
    Stopped(String),
    Failed(String),
    /// It may or may not have happened; the reason names the operation.
    Unknown(String),
}

/// What a finished job did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// Where the entry is now: made, renamed, moved or copied.
    pub location: Option<Location>,
    /// Nothing needed doing: the folder was there, or the name was the same.
    pub unchanged: bool,
    /// An existing destination went to Trash first.
    pub replaced: bool,
    /// Entries that are neither files nor folders, not copied or moved.
    pub skipped: usize,
    /// A delete went to Trash, not away for good.
    pub trashed: bool,
    /// A move between workspaces kept its source, having skipped entries.
    pub kept: bool,
}

/// Starts jobs: it knows how to reach every workspace, and where news goes.
#[derive(Clone)]
pub struct Jobs {
    dialers: Vec<Dialer>,
    /// Each workspace's generation, which a job's news carries
    /// ([`Message::generation`]).
    generations: Vec<u64>,
    updates: UnboundedSender<Message>,
}

impl Jobs {
    pub fn new(dialers: &[Dialer], updates: UnboundedSender<Message>) -> Self {
        Self { dialers: dialers.to_vec(), generations: vec![0; dialers.len()], updates }
    }

    /// A workspace added while running, at the next index.
    pub fn add(&mut self, dialer: Dialer) {
        self.dialers.push(dialer);
        self.generations.push(0);
    }

    /// The workspace at `index` was shown again with a worker of
    /// `generation`: jobs started from now on report as that one.
    pub fn shown(&mut self, index: usize, generation: u64) {
        if let Some(slot) = self.generations.get_mut(index) {
            *slot = generation;
        }
    }

    /// The workspace at `index` is called `name` now.
    pub fn rename(&mut self, index: usize, name: &str) {
        if let Some(dialer) = self.dialers.get_mut(index) {
            name.clone_into(&mut dialer.name);
        }
    }

    /// Runs a job as its own task.
    pub fn start(&self, job: Job) {
        let jobs = self.clone();
        tokio::spawn(async move { Box::pin(jobs.run(job)).await });
    }

    /// Runs a job to its end, reporting as it goes.
    pub async fn run(&self, job: Job) {
        let workspace = job.work.workspace();
        let generation = self.generations.get(workspace).copied().unwrap_or_default();
        let tell = Tell { workspace, generation, id: job.id, updates: &self.updates };
        if let Work::Search { workspace, search } = &job.work {
            let searched = match self.open(*workspace).await {
                Ok(mut one) => {
                    let searched = Box::pin(searching(&mut one.session, search, &tell, &job.cancel)).await;
                    one.session.close().await;
                    searched
                }
                Err(reason) => Searched::Failed(reason),
            };
            tell.send(News::Searched(searched));
            return;
        }
        let outcome = match Box::pin(self.work(&job, &tell)).await {
            Ok(outcome) => outcome,
            Err(reason) => Outcome::Failed(reason),
        };
        tell.send(News::Ended(outcome));
    }

    async fn work(&self, job: &Job, tell: &Tell<'_>) -> Result<Outcome, String> {
        let mut watch = Progress { tell, cancel: job.cancel.clone(), cancelled: false };
        match &job.work {
            Work::Mkdir { workspace, location } => {
                let mut one = self.open(*workspace).await?;
                let call = EntryCall::Mkdir(FileMkdir {
                    operation_id: scryned::server::new_id(),
                    deadline_ms: DEADLINE_MS,
                    location: location.clone(),
                });
                let outcome = settled(entry(&mut one.end(), &call, &mut watch).await);
                one.session.close().await;
                Ok(outcome)
            }
            Work::Delete { workspace, location, permanent } => {
                let mut one = self.open(*workspace).await?;
                let outcome = delete(&mut one, location, *permanent, &mut watch).await;
                one.session.close().await;
                Ok(outcome)
            }
            Work::Within { workspace, from, to, moving, replace } => {
                let mut one = self.open(*workspace).await?;
                let outcome = within(&mut one, from, to, (*moving, *replace), &mut watch).await;
                one.session.close().await;
                Ok(outcome)
            }
            Work::Transfer { from, to, source, destination, moving, replace } => {
                let mut source_end = self.open(*from).await?;
                let mut destination_end = self.open(*to).await?;
                let request = Request {
                    source: source.clone(),
                    to: destination.clone(),
                    moving: *moving,
                    replace: *replace,
                    revision: None,
                };
                let temp = source_end
                    .state
                    .clone()
                    .unwrap_or_else(std::env::temp_dir)
                    .join("transfers")
                    .join(scryned::server::new_id().as_str());
                let result = Box::pin(transfer::transfer(
                    &mut source_end.end(),
                    &mut destination_end.end(),
                    &request,
                    &temp,
                    &mut watch,
                ))
                .await;
                source_end.session.close().await;
                destination_end.session.close().await;
                Ok(transferred(result, &request))
            }
            Work::Search { .. } => Err("a search is not a file operation".into()),
        }
    }

    /// A session of its own to the workspace at `index`.
    async fn open(&self, index: usize) -> Result<Opened, String> {
        let dialer = self.dialers.get(index).ok_or("that workspace is gone")?;
        let mut config = dialer.config.clone()?;
        config.client.instance_id = scryned::server::new_id();
        let session = link::open(dialer, config, false).await.map_err(|ended| match ended {
            Ended::Refused(reason) | Ended::Lost(reason) => format!("{} could not be reached: {reason}", dialer.name),
            Ended::Incompatible { client, server } => {
                format!("{} could not be reached: {}", dialer.name, incompatible(client, server))
            }
            Ended::Asks(said) => format!(
                "{} could not be reached: ssh needs an answer ({said}); Reconnect the workspace to answer it",
                dialer.name
            ),
            Ended::Quit => "the TUI is quitting".into(),
        })?;
        let workspace_id = session.initialized().workspace_id.clone();
        Ok(Opened {
            session,
            workspace_id,
            store: Store::open(dialer.pending.as_deref()),
            state: dialer.pending.clone(),
        })
    }
}

/// A job's session to one workspace.
struct Opened {
    session: Session,
    workspace_id: Id,
    store: Store,
    /// The client state directory, for a transfer's temporary storage.
    state: Option<std::path::PathBuf>,
}

impl Opened {
    fn end(&mut self) -> End<'_, Store> {
        End { session: &mut self.session, workspace_id: &self.workspace_id, pending: &mut self.store }
    }
}

/// Where a job's news goes.
struct Tell<'a> {
    workspace: usize,
    generation: u64,
    id: u64,
    updates: &'a UnboundedSender<Message>,
}

impl Tell<'_> {
    fn send(&self, news: News) {
        let update = Update::Job { id: self.id, news };
        let _ = self.updates.send(Message { workspace: self.workspace, generation: self.generation, update });
    }
}

/// Follows a job: transfer steps and the daemon's progress become news,
/// and a stop ends a transfer before its next entry or asks the daemon to
/// cancel its operation.
struct Progress<'a> {
    tell: &'a Tell<'a>,
    cancel: Cancel,
    cancelled: bool,
}

impl Watch for Progress<'_> {
    fn step(&mut self, step: &Step) -> bool {
        let name = step.location.segments.last().map_or_else(String::new, |name| name.value.clone());
        self.tell.send(News::Progress(format!("{} of {} · {name}", step.done, step.total)));
        !self.cancel.cancelled()
    }

    fn notice(&mut self, notice: String) {
        self.tell.send(News::Notice(notice));
    }

    fn beside(&mut self, operation: &Id, reply: Option<Result<Value, RpcError>>) -> Option<(&'static str, Value)> {
        match reply {
            None if self.cancel.cancelled() && !self.cancelled => {
                self.cancelled = true;
                Some(("operation.cancel", json!({"operationId": operation})))
            }
            None => Some(("operation.get", json!({"operationId": operation}))),
            Some(Ok(value)) => {
                let progress =
                    serde_json::from_value::<OperationResult>(value).ok().and_then(|result| result.operation?.progress);
                // The daemon's own words, such as the entries and bytes
                // copied; else its count, which a copy keeps in KiB.
                if let Some(progress) = progress {
                    let text = if progress.message.is_empty() {
                        let total = progress.total.map_or_else(String::new, |total| format!(" of {total}"));
                        format!("{}{total} KiB", progress.done)
                    } else {
                        progress.message
                    };
                    self.tell.send(News::Progress(text));
                }
                None
            }
            Some(Err(_)) => None,
        }
    }
}

/// An entry change's outcome as the TUI acts on it.
fn settled(outcome: run::Result<EntryOutcome>) -> Outcome {
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(error @ run::Error::Unknown { .. }) => return Outcome::Unknown(error.to_string()),
        Err(error) => return Outcome::Failed(error.to_string()),
    };
    match outcome {
        EntryOutcome::Done(done) => Outcome::Done(match done {
            EntryDone::Made(made) => Done {
                location: Some(made.location),
                unchanged: made.effect == MkdirEffect::Unchanged,
                ..Done::default()
            },
            EntryDone::Renamed(renamed) => Done {
                location: Some(renamed.location),
                unchanged: renamed.effect == RenameEffect::Unchanged,
                replaced: renamed.replaced,
                ..Done::default()
            },
            EntryDone::Copied(copied) => Done {
                location: Some(copied.location),
                replaced: copied.replaced,
                skipped: copied.skipped.len(),
                ..Done::default()
            },
            EntryDone::Deleted(deleted) => Done {
                location: Some(deleted.location),
                trashed: deleted.effect == DeleteEffect::Trashed,
                ..Done::default()
            },
        }),
        EntryOutcome::Conflict { kind: Some(kind), location: Some(location), .. } => Outcome::Exists { location, kind },
        EntryOutcome::Conflict { revision: Some(_), .. } => {
            Outcome::Changed("it changed since it was looked at, so nothing was changed; try again".into())
        }
        EntryOutcome::Conflict { error, location, .. } => Outcome::Failed(match location {
            Some(location) => format!("{}: {}", error.message, display(&location)),
            None => error.message,
        }),
        EntryOutcome::Failed { error, .. } if error.kind() == Some(ErrorKind::Cancelled) => {
            Outcome::Stopped("cancelled; nothing it started is left".into())
        }
        EntryOutcome::Failed { error, partial: true } => {
            Outcome::Failed(format!("{} (some of it was done)", error.message))
        }
        EntryOutcome::Failed { error, partial: false } => Outcome::Failed(error.message),
        EntryOutcome::Unknown(operation) => {
            let message = operation.error.map_or_else(|| "the daemon does not know".into(), |error| error.message);
            Outcome::Unknown(format!("{message}; operation {}", operation.operation_id.as_str()))
        }
        EntryOutcome::Running => Outcome::Unknown("it is still running on the daemon".into()),
    }
}

/// The kind of what is at `location`, which must be there.
async fn kind_here(one: &mut Opened, location: &Location) -> Result<EntryKind, Outcome> {
    match kind_of(&mut one.session, location).await {
        Ok(Some(kind)) => Ok(kind),
        Ok(None) => Err(Outcome::Failed(format!("{} is not there any more", display(location)))),
        Err(error) => Err(Outcome::Failed(error.to_string())),
    }
}

/// A file's revision as observed now; a folder has none.
async fn revision_here(
    one: &mut Opened,
    location: &Location,
    kind: EntryKind,
) -> Result<Option<scryne_protocol::types::Revision>, Outcome> {
    if kind != EntryKind::File {
        return Ok(None);
    }
    stat_of(&mut one.session, location)
        .await
        .map(|version| Some(version.revision))
        .map_err(|error| Outcome::Failed(error.to_string()))
}

async fn delete(one: &mut Opened, location: &Location, permanent: bool, watch: &mut Progress<'_>) -> Outcome {
    let observed = match kind_here(one, location).await {
        Ok(kind) => revision_here(one, location, kind).await,
        Err(outcome) => Err(outcome),
    };
    let expected_revision = match observed {
        Ok(revision) => revision,
        Err(outcome) => return outcome,
    };
    let call = EntryCall::Delete(FileDelete {
        operation_id: scryned::server::new_id(),
        deadline_ms: DEADLINE_MS,
        location: location.clone(),
        expected_revision,
        permanent: permanent.then_some(true),
    });
    match entry(&mut one.end(), &call, watch).await {
        Ok(EntryOutcome::Failed { error, partial: false })
            if error.kind() == Some(ErrorKind::Unsupported) && !permanent =>
        {
            Outcome::NoTrash(error.message)
        }
        other => settled(other),
    }
}

async fn within(
    one: &mut Opened,
    from: &Location,
    to: &Location,
    (moving, replace): (bool, bool),
    watch: &mut Progress<'_>,
) -> Outcome {
    let kind = match kind_here(one, from).await {
        Ok(kind) => kind,
        Err(outcome) => return outcome,
    };
    let expected_revision = match revision_here(one, from, kind).await {
        Ok(revision) => revision,
        Err(outcome) => return outcome,
    };
    let replace_revision = if replace {
        match kind_of(&mut one.session, to).await {
            Ok(Some(kind)) => match revision_here(one, to, kind).await {
                Ok(revision) => revision,
                Err(outcome) => return outcome,
            },
            Ok(None) => None,
            Err(error) => return Outcome::Failed(error.to_string()),
        }
    } else {
        None
    };
    let (operation_id, deadline_ms) = (scryned::server::new_id(), one.session.initialized().limits.job_deadline_max_ms);
    let replace = replace.then_some(true);
    let call = if moving {
        EntryCall::Rename(FileRename {
            operation_id,
            deadline_ms,
            location: from.clone(),
            to: to.clone(),
            expected_revision,
            replace,
            replace_revision,
        })
    } else {
        EntryCall::Copy(FileCopy {
            operation_id,
            deadline_ms,
            location: from.clone(),
            to: to.clone(),
            expected_revision,
            replace,
            replace_revision,
        })
    };
    settled(entry(&mut one.end(), &call, watch).await)
}

/// A transfer's end as the TUI acts on it.
fn transferred(result: Result<Report, Stop>, request: &Request) -> Outcome {
    match result {
        Ok(report) => Outcome::Done(Done {
            location: Some(request.to.clone()),
            replaced: report.replaced,
            skipped: report.skipped.len(),
            kept: request.moving && !report.source_deleted,
            ..Done::default()
        }),
        Err(Stop::Exists { location, kind }) => Outcome::Exists { location, kind },
        Err(Stop::Interrupted { error, arrived }) => {
            let left = format!(
                "the source is untouched, and {} of its files arrived and stay at the destination",
                arrived.len()
            );
            match error {
                run::Error::Failed(why) if why == transfer::STOPPED => Outcome::Stopped(format!("stopped; {left}")),
                error @ run::Error::Unknown { .. } => Outcome::Unknown(format!("{error}; {left}")),
                error => Outcome::Failed(format!("{error}; {left}")),
            }
        }
    }
}

/// How often a search looks at its stop flag while it waits for hits.
const POLL: Duration = Duration::from_millis(100);

/// Tests set it to `1` so a search reads nothing the daemon sends until it
/// is stopped, and so is caught running whatever the machine's speed.
pub const HOLD_SEARCH: &str = "SCRYNE_TEST_HOLD_SEARCH";

/// Runs a search to its end: hits sent as they arrive, a stop asking the
/// daemon to cancel the operation, and the end as the operation's record
/// says.
async fn searching(session: &mut Session, search: &Search, tell: &Tell<'_>, cancel: &Cancel) -> Searched {
    let operation_id = scryned::server::new_id();
    let globs = |globs: &[String]| (!globs.is_empty()).then(|| globs.to_vec());
    let max = search.max.min(session.initialized().limits.search_results).max(1);
    let params = SearchText {
        operation_id: operation_id.clone(),
        deadline_ms: SEARCH_DEADLINE_MS,
        project_id: search.project.clone(),
        root_ids: None,
        query: search.query.clone(),
        regex: search.regex,
        case_sensitive: search.case_sensitive,
        include_globs: globs(&search.include),
        exclude_globs: globs(&search.exclude),
        max_results: Some(max),
    };
    let params = match serde_json::to_value(params) {
        Ok(params) => params,
        Err(error) => return Searched::Failed(error.to_string()),
    };
    let accepted: Accepted = match session.call("search.text", params).await {
        Ok(Ok(value)) => match serde_json::from_value(value) {
            Ok(accepted) => accepted,
            Err(error) => return Searched::Failed(error.to_string()),
        },
        Ok(Err(error)) => return Searched::Failed(error.message),
        Err(lost) => return Searched::Failed(format!("the connection was lost: {}", describe(&lost))),
    };
    let Some(output) = accepted.operation.output.clone() else {
        return searched(&accepted.operation, cancel.cancelled());
    };
    let limits = &session.initialized().limits;
    let (window, most) = (u64::from(limits.stream_window_bytes), limits.binary_payload_bytes);
    let most = usize::try_from(most).unwrap_or(usize::MAX);
    // Nothing is ever sent on it: the wait wakes for the daemon or the poll.
    let (_held, mut never) = mpsc::unbounded_channel::<()>();
    let (mut received, mut credited, mut done, mut cancelled) = (0_u64, 0_u64, false, false);
    let mut pending = Vec::new();
    let held = std::env::var_os(HOLD_SEARCH).is_some_and(|value| value == "1");
    while !done {
        // Held for a test: what arrives waits for the stop.
        if held && !cancel.cancelled() {
            if let Err(lost) = session.wait(&mut never, POLL).await {
                return Searched::Failed(format!("the connection was lost: {}", describe(&lost)));
            }
            continue;
        }
        while let Some(raw) = session.frames.pop_front() {
            let Ok(frame) = Frame::decode(&raw, most) else {
                return Searched::Failed("the daemon sent a frame that could not be read".into());
            };
            if frame.stream == output.stream {
                received += u64::try_from(frame.payload.len()).unwrap_or(u64::MAX);
                pending.extend_from_slice(frame.payload);
                done = frame.last;
            }
        }
        match take_hits(&mut pending) {
            Ok(hits) if hits.is_empty() => {}
            Ok(hits) => tell.send(News::Hits(hits)),
            Err(reason) => return Searched::Failed(reason),
        }
        if done {
            break;
        }
        if cancel.cancelled() && !cancelled {
            cancelled = true;
            let _ = session.call("operation.cancel", json!({"operationId": operation_id})).await;
            continue;
        }
        if received + window / 2 >= credited {
            credited = received + window;
            let credit = json!({"stream": output.stream, "through": U64(credited)});
            if let Err(lost) = session.call("stream.credit", credit).await {
                return Searched::Failed(format!("the connection was lost: {}", describe(&lost)));
            }
            continue;
        }
        if let Err(lost) = session.wait(&mut never, POLL).await {
            return Searched::Failed(format!("the connection was lost: {}", describe(&lost)));
        }
    }
    match session.call("operation.get", json!({"operationId": operation_id})).await {
        Ok(Ok(value)) => match serde_json::from_value::<OperationResult>(value) {
            Ok(OperationResult { operation: Some(operation) }) => searched(&operation, cancel.cancelled()),
            Ok(_) => Searched::Failed("the daemon holds no record of the search".into()),
            Err(error) => Searched::Failed(error.to_string()),
        },
        Ok(Err(error)) => Searched::Failed(error.message),
        Err(lost) => Searched::Failed(format!("the connection was lost: {}", describe(&lost))),
    }
}

/// The complete lines of `pending` as hits, taken from it; a line not yet
/// ended stays for the next frame.
fn take_hits(pending: &mut Vec<u8>) -> Result<Vec<TextHit>, String> {
    let Some(end) = pending.iter().rposition(|&b| b == b'\n') else { return Ok(Vec::new()) };
    let complete: Vec<u8> = pending.drain(..=end).collect();
    complete
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).map_err(|error| format!("the daemon sent an unreadable hit: {error}")))
        .collect()
}

/// How a search's operation ended; a stop asked for counts as Cancelled
/// whatever the daemon had reached by then.
fn searched(operation: &Operation, cancelled: bool) -> Searched {
    match operation.state {
        _ if cancelled => Searched::Cancelled,
        OperationState::Succeeded if operation.disposition == Disposition::Partial => Searched::Limit,
        OperationState::Succeeded => Searched::Complete,
        OperationState::Cancelled => Searched::Cancelled,
        OperationState::Accepted | OperationState::Running | OperationState::Unknown => {
            Searched::Failed("the search did not report an end".into())
        }
        OperationState::Failed => Searched::Failed(
            operation.error.as_ref().map_or_else(|| "it stopped".into(), |error| error.message.clone()),
        ),
    }
}

#[cfg(test)]
mod tests;
