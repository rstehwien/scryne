//! A connection worker's saves: the light whole-file save of a document's
//! text, conditional on the revision its draft started from, and the
//! lookups that settle saves whose outcome went unknown.
//!
//! Every save is recorded in Scry's pending-operation store before
//! anything is sent, as `scry put` records it, and the record stays until
//! the outcome is known. A connection lost once the record is written
//! leaves the outcome unknown: the TUI asks for an `operation.get` lookup
//! after reconnecting and never sends the save again by itself. At connect,
//! before anything else, earlier `file.save` records are looked up as the
//! CLI looks them up; other operations' records are left for the CLI.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use scryne_client::files::{LightSave, Outcome, judge, submitted};
use scryne_client::pending::{MemoryStore, Pending, PendingStore, Verdict, may_have_run, reconcile};
use scryne_protocol::events::DaemonEvent;
use scryne_protocol::methods::{Accepted, OperationResult};
use scryne_protocol::types::{FileVersion, Id, Location, Object, Operation, OperationState, Revision};
use serde_json::json;
use tokio::time::Instant;

use super::attachments::{Ended, Reporter};
use super::model::Update;
use crate::native::{Session, describe};
use crate::profiles::PendingFile;
use crate::run::wall_ms;

/// The longest a save's upload waits for the daemon to move.
const STALL: Duration = Duration::from_secs(60);

/// A save the TUI asks for: the operation ID it chose, the file, the
/// revision the draft started from and the bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveRequest {
    pub operation: Id,
    pub file: Location,
    pub expected: Option<Revision>,
    pub bytes: Arc<Vec<u8>>,
    pub deadline_ms: u32,
}

/// How a save ended, as the TUI acts on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved(Box<FileVersion>),
    /// The file is not at the revision the draft started from; nothing
    /// was written. Its revision now, when the daemon said.
    Conflict(Option<Revision>),
    /// Nothing was written.
    Failed(String),
    /// The save never reached the daemon: nothing was written, and saving
    /// again is safe.
    NotRun(String),
    /// Whether it was written is not known. `lookup`: an `operation.get`
    /// after reconnecting can still tell; otherwise the daemon itself does
    /// not know, and the file must be compared.
    Unknown {
        lookup: bool,
        message: String,
    },
}

impl SaveOutcome {
    fn of(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Saved { version, .. } => Self::Saved(version),
            Outcome::Conflict { current } => Self::Conflict(current),
            Outcome::Failed(error) => Self::Failed(error.message),
            Outcome::Unknown(operation) => Self::Unknown {
                lookup: false,
                message: operation
                    .error
                    .map_or_else(|| "the daemon does not know whether it was written".into(), |error| error.message),
            },
            Outcome::Running => {
                Self::Unknown { lookup: true, message: "the save is still running on the daemon".into() }
            }
        }
    }
}

/// Where pending records are kept: Scry's file in the client state
/// directory, or memory when there is none.
enum Store {
    File(PendingFile),
    Memory(MemoryStore),
}

impl Store {
    fn put(&mut self, pending: &Pending) -> Result<(), String> {
        match self {
            Self::File(file) => file.put(pending).map_err(|error| error.to_string()),
            Self::Memory(memory) => {
                // The memory store cannot fail: its error type is `Infallible`.
                let Ok(()) = memory.put(pending);
                Ok(())
            }
        }
    }

    fn remove(&mut self, workspace: &Id, operation: &Id) {
        match self {
            Self::File(file) => {
                let _ = file.remove(workspace, operation);
            }
            Self::Memory(memory) => {
                let Ok(()) = memory.remove(workspace, operation);
            }
        }
    }

    fn list(&self, workspace: &Id) -> Vec<Pending> {
        match self {
            Self::File(file) => file.list(workspace).unwrap_or_default(),
            Self::Memory(memory) => memory.list(workspace).unwrap_or_default(),
        }
    }
}

/// A worker's saves and its pending-operation store.
pub struct Saves {
    store: Store,
    /// Where an earlier save's submitted bytes are kept when its outcome
    /// stays unknown.
    kept: Option<PathBuf>,
}

impl Saves {
    /// Saves recorded in the client state directory `state`, or in memory.
    pub fn new(state: Option<&Path>) -> Self {
        match state {
            Some(state) => Self { store: Store::File(PendingFile::new(state)), kept: Some(state.join("saves")) },
            None => Self { store: Store::Memory(MemoryStore::default()), kept: None },
        }
    }

    /// Saves a document's text and reports how it ended.
    pub async fn save(&mut self, out: &Reporter<'_>, session: &mut Session, request: SaveRequest) -> Result<(), Ended> {
        let operation = request.operation.clone();
        let (outcome, ended) = self.light_save(out, session, request).await?;
        out.send(Update::Saved { operation, outcome })?;
        match ended {
            Some(reason) => Err(Ended::Lost(reason)),
            None => Ok(()),
        }
    }

    /// The save's outcome, and the reason the connection went if it did.
    async fn light_save(
        &mut self,
        out: &Reporter<'_>,
        session: &mut Session,
        request: SaveRequest,
    ) -> Result<(SaveOutcome, Option<String>), Ended> {
        let workspace = session.initialized().workspace_id.clone();
        let save = LightSave::new(request.operation, request.file, request.expected, request.bytes.to_vec());
        if let Err(error) = self.store.put(&save.record(&workspace, wall_ms())) {
            out.send(Update::Notice(format!("{} ({error})", scryne_client::files::NOT_DURABLE)))?;
        }
        let lost = |reason: String| {
            let message = format!("the connection went during the save ({reason}); it is looked up on reconnecting");
            Ok((SaveOutcome::Unknown { lookup: true, message }, Some(reason)))
        };
        let upload = match upload(session, &save).await {
            Ok(Ok(upload)) => upload,
            Ok(Err(reason)) => {
                self.store.remove(&workspace, &save.operation_id);
                return Ok((SaveOutcome::Failed(reason), None));
            }
            Err(reason) => return lost(reason),
        };
        let params = serde_json::to_value(save.save_params(upload, request.deadline_ms)).unwrap_or_default();
        let operation = match session.call("file.save", params).await {
            Err(error) => return lost(describe(&error)),
            Ok(Err(error)) if may_have_run(&error) => {
                let message = format!("{}; it is looked up before anything else", error.message);
                return Ok((SaveOutcome::Unknown { lookup: true, message }, None));
            }
            Ok(Err(error)) => {
                self.store.remove(&workspace, &save.operation_id);
                return Ok((SaveOutcome::Failed(error.message), None));
            }
            Ok(Ok(value)) => match serde_json::from_value::<Accepted>(value) {
                Ok(accepted) => accepted.operation,
                Err(error) => {
                    let message = format!("an unreadable reply to the save: {error}");
                    return Ok((SaveOutcome::Unknown { lookup: true, message }, None));
                }
            },
        };
        let mut store = StoreRef(&mut self.store);
        Ok((SaveOutcome::of(save.settle(&mut store, &workspace, &operation)), None))
    }

    /// Looks up a save whose outcome went unknown, as the TUI asks after
    /// reconnecting; `sent_ms` is when it was first sent.
    pub async fn lookup(
        &mut self,
        out: &Reporter<'_>,
        session: &mut Session,
        operation: Id,
        sent_ms: u64,
    ) -> Result<(), Ended> {
        let workspace = session.initialized().workspace_id.clone();
        let record = Pending {
            workspace_id: workspace.clone(),
            operation_id: operation.clone(),
            method: "file.save".into(),
            params: Object::new(),
            sent_ms,
        };
        let outcome = self.settle_one(session, &record).await?;
        out.send(Update::Saved { operation, outcome })
    }

    /// One record's lookup: what it ended as. The record goes once that
    /// is known.
    async fn settle_one(&mut self, session: &mut Session, record: &Pending) -> Result<SaveOutcome, Ended> {
        let retention = u64::from(session.initialized().limits.operation_retention_ms);
        let reply = session.call("operation.get", json!({"operationId": record.operation_id})).await;
        let found = match reply {
            Ok(Ok(value)) => match serde_json::from_value::<OperationResult>(value) {
                Ok(result) => result.operation,
                Err(error) => {
                    let message = format!("an unreadable lookup: {error}");
                    return Ok(SaveOutcome::Unknown { lookup: true, message });
                }
            },
            Ok(Err(error)) => {
                return Ok(SaveOutcome::Unknown {
                    lookup: true,
                    message: format!("the lookup failed: {}", error.message),
                });
            }
            Err(lost) => return Err(Ended::Lost(describe(&lost))),
        };
        let outcome = match reconcile(record, found, wall_ms(), retention) {
            Verdict::Running(_) => {
                return Ok(SaveOutcome::Unknown {
                    lookup: true,
                    message: "the save is still running on the daemon; it is looked up again on reconnecting".into(),
                });
            }
            Verdict::Done(operation) => outcome_of(&operation),
            Verdict::Resend => SaveOutcome::NotRun("the save never reached the daemon; nothing was written".into()),
            Verdict::Unknown => SaveOutcome::Unknown {
                lookup: false,
                message: "the daemon no longer keeps a record of the save, so whether it was written is unknown".into(),
            },
        };
        self.store.remove(&record.workspace_id, &record.operation_id);
        Ok(outcome)
    }

    /// At connect: looks up every earlier `file.save` record before
    /// anything else, reports each outcome, and keeps the submitted bytes
    /// of one still unknown in a file for the user.
    pub async fn settle(&mut self, out: &Reporter<'_>, session: &mut Session) -> Result<(), Ended> {
        let workspace = session.initialized().workspace_id.clone();
        for record in self.store.list(&workspace) {
            if record.method != "file.save" {
                continue;
            }
            let outcome = self.settle_one(session, &record).await?;
            let kept = match &outcome {
                SaveOutcome::Unknown { lookup: false, .. } => self.keep(&record),
                _ => None,
            };
            out.send(Update::Earlier { operation: record.operation_id.clone(), outcome, kept })?;
        }
        Ok(())
    }

    /// Writes an earlier save's submitted bytes where the user can find
    /// them; never saves them again by itself.
    fn keep(&self, record: &Pending) -> Option<PathBuf> {
        let bytes = submitted(record)?;
        let dir = self.kept.as_ref()?;
        let path = dir.join(format!("{}.submitted", record.operation_id.as_str()));
        scryned::platform::private_dir(dir).and_then(|()| scryned::platform::write_private(&path, &bytes)).ok()?;
        Some(path)
    }
}

/// A finished operation's outcome.
fn outcome_of(operation: &Operation) -> SaveOutcome {
    if operation.state == OperationState::Unknown {
        return SaveOutcome::Unknown {
            lookup: false,
            message: "the daemon does not know whether the save was written".into(),
        };
    }
    SaveOutcome::of(judge(operation))
}

/// The store as `LightSave::settle` takes it.
struct StoreRef<'a>(&'a mut Store);

impl PendingStore for StoreRef<'_> {
    type Error = String;

    fn put(&mut self, pending: &Pending) -> Result<(), String> {
        self.0.put(pending)
    }

    fn remove(&mut self, workspace_id: &Id, operation_id: &Id) -> Result<(), String> {
        self.0.remove(workspace_id, operation_id);
        Ok(())
    }

    fn list(&self, workspace_id: &Id) -> Result<Vec<Pending>, String> {
        Ok(self.0.list(workspace_id))
    }
}

/// Uploads a save's bytes as the daemon credits them: the ready upload's
/// ID, or why the upload failed with nothing saved. `Err` when the
/// connection went.
async fn upload(session: &mut Session, save: &LightSave) -> Result<Result<Id, String>, String> {
    let max = usize::try_from(session.initialized().limits.binary_payload_bytes).unwrap_or(usize::MAX);
    let opened = match session.call("upload.open", json!(save.upload_open())).await {
        Ok(Ok(value)) => match serde_json::from_value::<scryne_protocol::methods::UploadOpened>(value) {
            Ok(opened) => opened,
            Err(error) => return Ok(Err(format!("an unreadable reply to upload.open: {error}"))),
        },
        Ok(Err(error)) => return Ok(Err(error.message)),
        Err(lost) => return Err(describe(&lost)),
    };
    let stream = opened.stream.stream;
    let total = u64::try_from(save.bytes.len()).unwrap_or(u64::MAX);
    let (mut sent, mut through, mut finished) = (0, opened.through.0, false);
    let mut deadline = Instant::now() + STALL;
    let (_keep, mut never) = tokio::sync::mpsc::unbounded_channel::<()>();
    loop {
        if !finished && (sent < through.min(total) || total == 0) {
            for frame in save.frames(stream, sent, through, max) {
                session.send_frame(frame).await.map_err(|lost| describe(&lost))?;
            }
            sent = through.min(total);
            finished = sent == total;
            deadline = Instant::now() + STALL;
        }
        // Only this stream's events are taken; the rest stay for the worker.
        let mut index = 0;
        while index < session.events.len() {
            let ours = match &session.events[index] {
                DaemonEvent::StreamCredit(credit) if credit.stream == stream => Some(Some(credit.through.0)),
                DaemonEvent::StreamComplete(complete) if complete.stream == stream => Some(None),
                DaemonEvent::StreamFailed(failed) if failed.stream == stream => {
                    return Ok(Err(format!("the upload failed: {}", failed.error.message)));
                }
                _ => None,
            };
            match ours {
                Some(Some(credited)) => {
                    through = through.max(credited);
                    session.events.remove(index);
                }
                Some(None) => {
                    session.events.remove(index);
                    return Ok(Ok(opened.upload_id));
                }
                None => index += 1,
            }
        }
        // Credit that came with the events is spent before waiting for more.
        if !finished && sent < through.min(total) {
            continue;
        }
        if Instant::now() > deadline {
            return Ok(Err("the upload stalled".into()));
        }
        session.wait(&mut never, Duration::from_secs(5)).await.map_err(|lost| describe(&lost))?;
    }
}
