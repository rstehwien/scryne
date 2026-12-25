//! A light client driven by its host, as one state machine: connect and
//! initialize, synchronize the shared rows, attach to a terminal and
//! reconstruct its screen, type into it, and save a whole file with the
//! side-by-side choice on a conflict. The host owns the WebSocket, the
//! clock, randomness, storage and rendering. It passes in what happened as
//! [`Event`]s and binary frames, and carries out the [`Effect`]s it gets
//! back, in order. The WebAssembly build exposes this to JavaScript hosts.

use std::collections::HashMap;

use scryne_protocol::events::DaemonEvent;
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{
    Accepted, Attachment, ClientInfo, ReadResult, RowsPage, SaveEffect, Stat, Subscribed, UploadOpened,
};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, FileVersion, Id, Location, Name, Object, Revision, U64};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::connection::{Config, Connection, Output};
use crate::files::{Choice, Download, LightSave, NOT_DURABLE, Outcome, judge, side_by_side};
use crate::input::{Input, Notice};
use crate::pending::{Pending, PendingStore};
use crate::sync::{Applied, View};
use crate::terminal::{Output as Updates, Replica};

/// The rows a light client synchronizes before mutations and input.
pub const KINDS: &[&str] = &["project", "root", "session", "attention"];

/// How long a save may take, in milliseconds.
const SAVE_DEADLINE_MS: u32 = 60_000;

/// What happened, from the host.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    /// The host is opening the WebSocket; `now` is its monotonic clock in
    /// milliseconds.
    Connect { now: u64 },
    /// The WebSocket is open with the `scryne.rpc` subprotocol.
    Opened { now: u64 },
    /// A text message arrived.
    Text { data: String, now: u64 },
    /// The WebSocket closed or failed.
    Closed { code: Option<u16> },
    /// The time a [`Effect::Wake`] asked for has come.
    Tick { now: u64 },
    /// The user opened a session.
    Attach { session_id: Id },
    /// The user typed or pasted into the attached session.
    Type { text: String },
    /// The user looks at a file, by its native path on the daemon's host.
    Stat { path: String },
    /// The user saves `text` over the revision they observed. The host
    /// generates the operation ID from at least 128 random bits.
    Save { path: String, expected_revision: Revision, text: String, operation_id: Id, now: u64 },
    /// The user's pick on a conflict; `mine` needs a fresh operation ID.
    Choose { choice: Pick, operation_id: Option<Id>, now: u64 },
    /// The host could not store a pending-save record.
    StoreRefused { operation_id: Id, reason: String },
    /// The user is done: close normally.
    Close,
}

/// The two sides of a conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pick {
    Mine,
    Theirs,
}

/// What the host must do or show.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Effect {
    /// Open the WebSocket to the daemon's URL with subprotocol `scryne.rpc`.
    Open,
    /// Send this text message.
    Send { text: String },
    /// Send these bytes as one binary message.
    #[serde(skip)]
    Binary(Vec<u8>),
    /// Close the WebSocket.
    Close { code: u16, reason: String },
    /// Send [`Event::Tick`] at this time.
    Wake { at: u64 },
    /// Initialized.
    Connected { workspace_id: Id, incarnation: Id, connection_id: Id },
    /// The shared rows are synchronized.
    Synced { sequence: U64, roots: Vec<String>, sessions: usize },
    /// The attached session's screen changed: the active screen's rows as
    /// text, and the cursor.
    Screen { rows: Vec<String>, cursor_row: u32, cursor_col: u32, title: String },
    /// Typed bytes reached the program.
    Delivered { bytes: u64 },
    /// Something the user should be told.
    Notice { text: String },
    /// A file's observed version.
    Stat { path: String, revision: Revision, length: U64, sha256: Digest },
    /// Store this pending-save record durably before the messages after it
    /// are sent.
    Store { record: Pending },
    /// Delete the pending-save record of this operation.
    Forget { operation_id: Id },
    /// The save succeeded.
    Saved { operation_id: Id, revision: Revision, effect: SaveEffect },
    /// The file is no longer at the observed revision: the user's text and
    /// the daemon's, for the user to pick one ([`Event::Choose`]).
    Conflict { operation_id: Id, current: Revision, mine: String, theirs: String, side_by_side: String },
    /// The user kept the daemon's text.
    Kept { revision: Revision },
    /// A request failed with no effect.
    Failed { what: String, message: String },
    /// A save may or may not have happened; its record stays.
    Unknown { operation_id: Id, message: String },
    /// The connection ended.
    Lost { reason: String, retryable: bool },
}

/// What a reply answers.
#[derive(Clone, Debug)]
enum Call {
    Subscribe,
    /// A page of this snapshot.
    Page(Id),
    StateReady(u64),
    Attach(Id),
    /// `stream.credit`, `stream.finish` or `terminal.detach`: only a
    /// failure matters.
    Quiet(&'static str),
    CheckpointFinish,
    TerminalReady,
    Stat(String),
    ConflictStat,
    Read,
    ReadFinish,
    UploadOpen,
    Save,
}

/// The attached terminal.
struct Viewer {
    session: Id,
    attachment: Attachment,
    checkpoint: Vec<u8>,
    checkpoint_credit: u64,
    /// `checkpointBytes`: the longest checkpoint a daemon makes.
    checkpoint_most: u64,
    output: Updates,
    consumed: u64,
    credited: u64,
    input: Input,
}

/// A save in progress.
enum Step {
    /// `upload.open` is out: the daemon knows nothing of the save.
    Opening,
    Uploading {
        upload_id: Id,
        stream: u32,
        sent: u64,
        through: u64,
        done: bool,
    },
    Saving,
    /// Fetching the daemon's text after a conflict.
    Fetching,
    Choosing {
        current: FileVersion,
    },
}

struct Saving {
    save: LightSave,
    step: Step,
}

/// A whole-file download, one range at a time.
struct Fetch {
    download: Download,
    stream: Option<u32>,
    range: Vec<u8>,
    offset: u64,
    /// The range's length asked for.
    length: u64,
    credited: u64,
    digest: Option<Digest>,
    version: Option<FileVersion>,
}

/// The pending-save store as effects: the host does the storing.
struct HostStore<'a>(&'a mut Vec<Effect>);

impl PendingStore for HostStore<'_> {
    type Error = std::convert::Infallible;

    fn put(&mut self, pending: &Pending) -> Result<(), Self::Error> {
        self.0.push(Effect::Store { record: pending.clone() });
        Ok(())
    }

    fn remove(&mut self, _: &Id, operation_id: &Id) -> Result<(), Self::Error> {
        self.0.push(Effect::Forget { operation_id: operation_id.clone() });
        Ok(())
    }

    fn list(&self, _: &Id) -> Result<Vec<Pending>, Self::Error> {
        Ok(Vec::new())
    }
}

pub struct LightClient {
    connection: Connection,
    view: View,
    subscription: Option<Id>,
    snapshot: Option<Id>,
    calls: HashMap<Id, Call>,
    viewer: Option<Viewer>,
    /// The last complete screen; kept, stale, while a new checkpoint
    /// arrives.
    replica: Option<Replica>,
    /// A verified checkpoint waiting for `terminal.ready`.
    pending_replica: Option<Replica>,
    saving: Option<Saving>,
    fetch: Option<Fetch>,
    effects: Vec<Effect>,
}

fn count(n: u32) -> u64 {
    u64::from(n)
}

fn size(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

fn length(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).expect("usize fits u64")
}

/// How much of a stream has come once `frame` is added to the `have` bytes
/// before it: `None` when it is not the next one, or brings more than
/// `most`.
fn follows(frame: &Frame<'_>, have: u64, most: u64) -> Option<u64> {
    let through = have.checked_add(length(frame.payload))?;
    (frame.offset == have && through <= most).then_some(through)
}

fn object(value: Value) -> Object {
    match value {
        Value::Object(map) => Object::from_iter(map),
        _ => Object::new(),
    }
}

/// The location of `path` under the root that contains it most closely,
/// matched against the roots' display paths.
pub fn locate<'a>(
    roots: impl Iterator<Item = &'a scryne_protocol::types::Row>,
    workspace_id: &Id,
    path: &str,
) -> Option<Location> {
    let mut best: Option<(&Id, &str, usize)> = None;
    for row in roots.filter(|row| row.kind == "root") {
        let Some(root) = row.value.get("displayPath").and_then(Value::as_str) else { continue };
        let windows = row.value.get("platform").and_then(Value::as_str) == Some("windows");
        let separator = |c: char| c == '/' || (windows && c == '\\');
        let root = root.trim_end_matches(separator);
        let Some(rest) = path.strip_prefix(root) else { continue };
        if !(rest.is_empty() || rest.starts_with(separator)) {
            continue;
        }
        if best.is_none_or(|(_, _, len)| root.len() > len) {
            best = Some((&row.id, rest, root.len()));
        }
    }
    let (root_id, rest, _) = best?;
    let windows_split = |c: char| c == '/' || c == '\\';
    let segments = rest.split(windows_split).filter(|part| !part.is_empty()).map(Name::utf8).collect();
    Some(Location { workspace_id: workspace_id.clone(), root_id: root_id.clone(), segments })
}

/// The active screen's rows as text, trailing blanks trimmed.
pub fn screen_rows(replica: &Replica) -> Vec<String> {
    replica
        .active()
        .iter()
        .map(|row| {
            let mut text = String::new();
            for run in &row.runs {
                match &run.text {
                    Some(cells) => text.push_str(cells),
                    None => text.extend(std::iter::repeat_n(' ', size(run.n))),
                }
            }
            text.trim_end().to_string()
        })
        .collect()
}

impl LightClient {
    pub fn new(config: Config) -> Self {
        Self {
            connection: Connection::new(config),
            view: View::new(KINDS),
            subscription: None,
            snapshot: None,
            calls: HashMap::new(),
            viewer: None,
            replica: None,
            pending_replica: None,
            saving: None,
            fetch: None,
            effects: Vec::new(),
        }
    }

    /// The client this host presents.
    pub fn client(&self) -> &ClientInfo {
        &self.connection.config().client
    }

    /// Handles one event; the effects for the host, in order.
    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Connect { now } => {
                self.connection.connect(now);
                self.effects.push(Effect::Open);
            }
            Event::Opened { now } => self.connection.opened(now),
            Event::Text { data, now } => self.connection.received(&data, now),
            Event::Closed { code } => self.connection.closed(code),
            Event::Tick { now } => self.connection.tick(now),
            Event::Attach { session_id } => self.attach(&session_id),
            Event::Type { text } => self.typed(text.as_bytes()),
            Event::Stat { path } => {
                if let Some(file) = self.locate(&path, "stat") {
                    self.call("file.stat", json!({"file": file}), Call::Stat(path));
                }
            }
            Event::Save { path, expected_revision, text, operation_id, now } => {
                if let Some(file) = self.locate(&path, "save") {
                    let save = LightSave::new(operation_id, file, Some(expected_revision), text.into_bytes());
                    self.start_save(save, now);
                }
            }
            Event::Choose { choice, operation_id, now } => self.choose(choice, operation_id, now),
            Event::StoreRefused { reason, .. } => {
                self.effects.push(Effect::Notice { text: format!("{NOT_DURABLE} ({reason})") });
            }
            Event::Close => {
                self.effects.push(Effect::Close { code: 1000, reason: "done".into() });
                self.connection.closed(Some(1000));
            }
        }
        self.finish()
    }

    /// Handles one binary message from the daemon.
    pub fn binary(&mut self, bytes: &[u8]) -> Vec<Effect> {
        let max = self.connection.session().map_or(usize::MAX, |session| size(session.limits.binary_payload_bytes));
        match Frame::decode(bytes, max) {
            Ok(frame) => self.frame(&frame),
            Err(error) => self.failed("frame", &format!("{error:?}")),
        }
        self.finish()
    }

    /// Drains the connection's outputs and adds the next wake.
    fn finish(&mut self) -> Vec<Effect> {
        while let Some(output) = self.connection.poll() {
            self.output(output);
        }
        let mut effects = std::mem::take(&mut self.effects);
        if let Some(at) = self.connection.next_wake() {
            effects.push(Effect::Wake { at });
        }
        effects
    }

    fn failed(&mut self, what: &str, message: &str) {
        self.effects.push(Effect::Failed { what: what.to_string(), message: message.to_string() });
    }

    fn window(&self) -> u64 {
        self.connection.session().map_or(0, |session| count(session.limits.stream_window_bytes))
    }

    /// Sends a request; false, with the failure told, when the connection
    /// is not ready.
    fn call(&mut self, method: &str, params: Value, call: Call) -> bool {
        match self.connection.request(method, object(params)) {
            Ok(id) => {
                self.calls.insert(id, call);
                true
            }
            Err(not_ready) => {
                self.failed(method, &format!("the connection is {:?}", not_ready.0));
                false
            }
        }
    }

    /// Ends a save that had no effect: its record goes with it.
    fn forget_save(&mut self) {
        if let Some(saving) = self.saving.take() {
            HostStore(&mut self.effects).remove(&saving.save.target.workspace_id, &saving.save.operation_id).ok();
        }
    }

    /// Ends a save that may have happened: its record, which holds the
    /// user's text, stays for a lookup.
    fn save_unknown(&mut self, message: String) {
        if let Some(saving) = self.saving.take() {
            self.effects.push(Effect::Unknown { operation_id: saving.save.operation_id, message });
        }
    }

    fn locate(&mut self, path: &str, what: &str) -> Option<Location> {
        let workspace = self.connection.config().workspace_id.clone();
        let found = locate(self.view.rows(), &workspace, path);
        if found.is_none() {
            self.failed(what, &format!("no root contains {path}"));
        }
        found
    }

    fn output(&mut self, output: Output) {
        match output {
            Output::Send(text) => self.effects.push(Effect::Send { text }),
            Output::Close(close) => self.effects.push(Effect::Close { code: close.code.code(), reason: close.reason }),
            Output::Ready(result) => {
                self.effects.push(Effect::Connected {
                    workspace_id: result.workspace_id.clone(),
                    incarnation: result.incarnation.clone(),
                    connection_id: result.connection_id.clone(),
                });
                self.subscribe();
            }
            Output::Reply { id, outcome, .. } => {
                if let Some(call) = self.calls.remove(&id) {
                    self.reply(call, outcome);
                }
            }
            Output::Event(Ok(event)) => self.event(*event),
            Output::Event(Err(error)) => self.effects.push(Effect::Notice { text: error }),
            Output::Lost(lost) => self.lost(&lost),
        }
    }

    fn lost(&mut self, lost: &crate::Lost) {
        self.calls.clear();
        if let Some(mut viewer) = self.viewer.take() {
            for notice in viewer.input.ended() {
                self.notice(&notice);
            }
        }
        self.fetch = None;
        if let Some(saving) = self.saving.take() {
            match saving.step {
                // The save was sent; its record stays for a lookup.
                Step::Saving => self.effects.push(Effect::Unknown {
                    operation_id: saving.save.operation_id.clone(),
                    message: "the connection closed before the save's reply".into(),
                }),
                Step::Opening | Step::Uploading { .. } => {
                    HostStore(&mut self.effects)
                        .remove(&saving.save.target.workspace_id, &saving.save.operation_id)
                        .ok();
                    self.failed("save", "the connection closed during the upload; nothing was saved");
                }
                Step::Fetching | Step::Choosing { .. } => {}
            }
        }
        self.view.resync();
        self.effects.push(Effect::Lost { reason: format!("{lost:?}"), retryable: lost.retryable() });
    }

    fn notice(&mut self, notice: &Notice) {
        let text = match notice {
            Notice::Overflow { bytes } => format!("{bytes} typed bytes did not fit and were dropped"),
            Notice::Refused { bytes, reason } => format!("{bytes} typed bytes were refused ({reason})"),
            Notice::Discarded { bytes } => format!("{bytes} typed bytes were not sent"),
            Notice::Uncertain { bytes } => format!("{bytes} typed bytes may or may not have arrived"),
        };
        self.effects.push(Effect::Notice { text });
    }

    // ----- synchronization -------------------------------------------------

    fn subscribe(&mut self) {
        self.snapshot = None;
        let Some(incarnation) = self.connection.session().map(|session| session.incarnation.clone()) else { return };
        let params = self.view.subscribe_params(&incarnation);
        self.call("state.subscribe", params, Call::Subscribe);
    }

    fn page(&mut self, snapshot: &Id, cursor: Option<&Id>) {
        let mut params = json!({"snapshotId": snapshot, "limit": 200});
        if let Some(cursor) = cursor {
            params["cursor"] = json!(cursor);
        }
        self.call("state.page", params, Call::Page(snapshot.clone()));
    }

    fn state_ready(&mut self, sequence: u64) {
        let Some(subscription) = self.subscription.clone() else { return };
        let params = json!({"subscriptionId": subscription, "sequence": U64(sequence)});
        self.call("state.ready", params, Call::StateReady(sequence));
    }

    fn synced(&mut self, sequence: u64) {
        self.view.ready(sequence);
        let roots = self
            .view
            .rows()
            .filter(|row| row.kind == "root")
            .filter_map(|row| row.value.get("displayPath").and_then(Value::as_str).map(str::to_string))
            .collect();
        let sessions = self.view.rows().filter(|row| row.kind == "session").count();
        self.effects.push(Effect::Synced { sequence: U64(sequence), roots, sessions });
    }

    // ----- replies and events ------------------------------------------------

    fn reply(&mut self, call: Call, outcome: Result<Value, RpcError>) {
        // A page of a snapshot a resync gave up says nothing any more.
        if let Call::Page(snapshot) = &call
            && self.snapshot.as_ref() != Some(snapshot)
        {
            return;
        }
        let value = match outcome {
            Ok(value) => value,
            Err(error) => return self.refused(call, &error),
        };
        match call {
            Call::Subscribe => self.subscribed(value),
            Call::Page(snapshot) => match serde_json::from_value::<RowsPage>(value) {
                Ok(page) => match self.view.page(page) {
                    Ok(Some(cursor)) => self.page(&snapshot, Some(&cursor)),
                    Ok(None) => self.failed("state.page", "a page without a cursor"),
                    Err(sequence) => self.state_ready(sequence),
                },
                Err(error) => self.failed("state.page", &error.to_string()),
            },
            Call::StateReady(sequence) => self.synced(sequence),
            Call::Attach(session) => match serde_json::from_value::<Attachment>(value) {
                Ok(attachment) => self.attached(session, attachment),
                Err(error) => self.failed("terminal.attach", &error.to_string()),
            },
            Call::Quiet(_) => {}
            Call::CheckpointFinish => {
                let Some(viewer) = &self.viewer else { return };
                let attachment = &viewer.attachment;
                let params = json!({"attachmentId": attachment.attachment_id, "checkpointId": attachment.checkpoint_id,
                    "sequence": attachment.sequence});
                self.call("terminal.ready", params, Call::TerminalReady);
            }
            Call::TerminalReady => self.terminal_ready(),
            Call::Stat(path) => match serde_json::from_value::<Stat>(value) {
                Ok(stat) => self.effects.push(Effect::Stat {
                    path,
                    revision: stat.version.revision,
                    length: stat.version.length,
                    sha256: stat.version.sha256,
                }),
                Err(error) => self.failed("file.stat", &error.to_string()),
            },
            Call::ConflictStat => match serde_json::from_value::<Stat>(value) {
                Ok(stat) => self.fetch_start(stat.version),
                Err(error) => self.failed("file.stat", &error.to_string()),
            },
            Call::Read => match serde_json::from_value::<ReadResult>(value) {
                Ok(read) => self.read_opened(read),
                Err(error) => self.failed("file.read", &error.to_string()),
            },
            Call::ReadFinish => self.fetch_next(),
            Call::UploadOpen => match serde_json::from_value::<UploadOpened>(value) {
                Ok(opened) => self.upload_opened(opened),
                Err(error) => {
                    self.forget_save();
                    self.failed("upload.open", &error.to_string());
                }
            },
            Call::Save => match serde_json::from_value::<Accepted>(value) {
                Ok(accepted) => self.save_settled(&accepted.operation),
                Err(error) => self.save_unknown(format!("the save's reply could not be read: {error}")),
            },
        }
    }

    /// An error reply. A refused save or upload changed nothing, so its
    /// record goes; a refused attachment call means the daemon dropped the
    /// attachment, and attaching again answers it.
    fn refused(&mut self, call: Call, error: &RpcError) {
        match call {
            // An internal error or one that says to look the operation up
            // may have followed admission: the record stays.
            Call::Save if crate::pending::may_have_run(error) => self.save_unknown(error.message.clone()),
            Call::Save | Call::UploadOpen => {
                self.forget_save();
                self.failed("save", &error.message);
            }
            Call::Read | Call::ReadFinish | Call::ConflictStat => {
                self.fetch = None;
                self.saving = None;
                self.failed(method_of(&call), &error.message);
            }
            Call::Quiet(_) | Call::CheckpointFinish | Call::TerminalReady
                if error.kind() == Some(ErrorKind::NotFound) && self.viewer.is_some() =>
            {
                self.reattach();
            }
            other => self.failed(method_of(&other), &error.message),
        }
    }

    fn subscribed(&mut self, value: Value) {
        let Some(incarnation) = self.connection.session().map(|session| session.incarnation.clone()) else { return };
        match serde_json::from_value::<Subscribed>(value) {
            Ok(subscribed) => {
                self.subscription = Some(subscribed.subscription_id.clone());
                self.snapshot.clone_from(&subscribed.snapshot_id);
                match (self.view.subscribed(&incarnation, &subscribed), subscribed.snapshot_id) {
                    (Some(sequence), _) => self.state_ready(sequence),
                    (None, Some(snapshot)) => self.page(&snapshot, None),
                    (None, None) => self.failed("state.subscribe", "a snapshot without an ID"),
                }
            }
            Err(error) => self.failed("state.subscribe", &error.to_string()),
        }
    }

    fn event(&mut self, event: DaemonEvent) {
        match event {
            DaemonEvent::State(event) => {
                if self.view.event(&event) == Applied::Gap {
                    self.view.resync();
                    self.subscribe();
                }
            }
            DaemonEvent::ResyncRequired(event) if Some(&event.subscription_id) == self.subscription.as_ref() => {
                self.view.resync();
                self.subscribe();
            }
            DaemonEvent::InputDelivered(event) => {
                let Some(viewer) = self.viewer.as_mut().filter(|v| v.attachment.attachment_id == event.attachment_id)
                else {
                    return;
                };
                if viewer.input.delivered(event.offset.0, count(event.length)).is_ok() {
                    self.effects.push(Effect::Delivered { bytes: count(event.length) });
                }
            }
            DaemonEvent::InputRefused(event) => {
                let Some(viewer) = self.viewer.as_mut().filter(|v| v.attachment.attachment_id == event.attachment_id)
                else {
                    return;
                };
                let reason = serde_json::to_value(event.reason).unwrap_or_default();
                let reason = reason.as_str().unwrap_or_default().to_string();
                if let Ok(notices) = viewer.input.refused(event.offset.0, count(event.length), &reason) {
                    for notice in notices {
                        self.notice(&notice);
                    }
                }
            }
            DaemonEvent::StreamCredit(event) => {
                if let Some(viewer) = self.viewer.as_mut().filter(|v| v.attachment.input.stream == event.stream) {
                    viewer.input.credit(event.through.0);
                    self.send_input();
                } else if let Some(Saving { step: Step::Uploading { stream, through, .. }, .. }) = &mut self.saving
                    && *stream == event.stream
                {
                    *through = (*through).max(event.through.0);
                    self.send_upload();
                }
            }
            DaemonEvent::StreamComplete(event) => {
                let params = match &self.saving {
                    Some(Saving { step: Step::Uploading { stream, upload_id, .. }, save })
                        if *stream == event.stream =>
                    {
                        serde_json::to_value(save.save_params(upload_id.clone(), SAVE_DEADLINE_MS))
                            .expect("save params serialize")
                    }
                    _ => return,
                };
                if let Some(saving) = &mut self.saving {
                    saving.step = Step::Saving;
                }
                self.call("file.save", params, Call::Save);
            }
            DaemonEvent::StreamFailed(event) => {
                if let Some(viewer) = self.viewer.as_mut().filter(|v| v.attachment.input.stream == event.stream) {
                    let notices = viewer.input.ended();
                    for notice in notices {
                        self.notice(&notice);
                    }
                    self.failed("input", &event.error.message);
                } else if matches!(&self.saving, Some(Saving { step: Step::Uploading { stream, .. }, .. }) if *stream == event.stream)
                {
                    self.refused(Call::UploadOpen, &event.error);
                }
            }
            DaemonEvent::TerminalReset(event)
                if self.viewer.as_ref().is_some_and(|v| v.attachment.attachment_id == event.attachment_id) =>
            {
                self.reattach();
            }
            _ => {}
        }
    }

    // ----- terminals ---------------------------------------------------------

    fn attach(&mut self, session: &Id) {
        if !self.view.is_ready() {
            return self.failed("attach", "the shared rows are not synchronized yet");
        }
        if self.view.get("session", session).is_none() {
            return self.failed("attach", &format!("no session {}", session.as_str()));
        }
        let params = json!({"sessionId": session, "credit": U64(self.window())});
        self.call("terminal.attach", params, Call::Attach(session.clone()));
    }

    /// The daemon reset the attachment: the old screen stays, stale and
    /// without input, until a new checkpoint replaces it.
    fn reattach(&mut self) {
        let Some(mut viewer) = self.viewer.take() else { return };
        for notice in viewer.input.ended() {
            self.notice(&notice);
        }
        self.pending_replica = None;
        let params = json!({"sessionId": viewer.session, "credit": U64(self.window())});
        self.call("terminal.attach", params, Call::Attach(viewer.session));
    }

    fn attached(&mut self, session: Id, attachment: Attachment) {
        let Some(limits) = self.connection.session().map(|session| session.limits.clone()) else { return };
        let window = count(limits.stream_window_bytes);
        self.viewer = Some(Viewer {
            session,
            checkpoint: Vec::new(),
            checkpoint_credit: window,
            checkpoint_most: count(limits.checkpoint_bytes),
            output: Updates::new(size(limits.terminal_update_bytes)),
            consumed: 0,
            credited: 0,
            input: Input::new(
                size(limits.client_held_input_bytes),
                size(limits.terminal_input_bytes),
                count(limits.terminal_input_queue_bytes),
            ),
            attachment,
        });
    }

    fn frame(&mut self, frame: &Frame<'_>) {
        let window = self.window();
        if let Some(viewer) = &mut self.viewer {
            if viewer.attachment.checkpoint.as_ref().map(|descriptor| descriptor.stream) == Some(frame.stream) {
                let total = viewer.attachment.checkpoint.as_ref().and_then(|descriptor| descriptor.length);
                let most = total.map_or(0, |total| total.0).min(viewer.checkpoint_most);
                let Some(received) = follows(frame, length(&viewer.checkpoint), most) else {
                    return self.broken("its checkpoint arrived out of place or past its length");
                };
                viewer.checkpoint.extend_from_slice(frame.payload);
                if frame.last {
                    return self.checkpoint_complete();
                }
                if received + window / 2 > viewer.checkpoint_credit {
                    viewer.checkpoint_credit = received + window;
                    let params = json!({"stream": frame.stream, "through": U64(viewer.checkpoint_credit)});
                    self.call("stream.credit", params, Call::Quiet("stream.credit"));
                }
                return;
            }
            if viewer.attachment.output.stream == frame.stream {
                let Some(consumed) = follows(frame, viewer.consumed, u64::MAX) else {
                    return self.broken("its output arrived out of place");
                };
                viewer.consumed = consumed;
                let updates = match viewer.output.push(frame.payload) {
                    Ok(updates) => updates,
                    Err(error) => return self.broken(&error.to_string()),
                };
                if let Some(replica) = &mut self.replica {
                    for update in &updates {
                        if let Err(error) = replica.apply(update) {
                            return self.broken(&error.to_string());
                        }
                    }
                }
                if viewer.consumed + window / 2 > viewer.credited && !frame.last {
                    viewer.credited = viewer.consumed + window;
                    let params = json!({"stream": frame.stream, "through": U64(viewer.credited)});
                    self.call("stream.credit", params, Call::Quiet("stream.credit"));
                }
                if frame.last {
                    self.viewer = None;
                    self.effects.push(Effect::Notice { text: "the session ended".into() });
                }
                return self.screen();
            }
        }
        if self.fetch.as_ref().is_some_and(|fetch| fetch.stream == Some(frame.stream)) {
            self.read_frame(frame);
        }
    }

    /// The reconstruction cannot continue: attach again for a fresh
    /// checkpoint, keeping the old screen until it is in.
    fn broken(&mut self, why: &str) {
        self.effects.push(Effect::Notice { text: format!("the screen is stale: {why}") });
        self.reattach();
    }

    fn checkpoint_complete(&mut self) {
        let Some(viewer) = &mut self.viewer else { return };
        let Some(descriptor) = viewer.attachment.checkpoint.clone() else { return };
        let (Some(total), Some(digest)) = (descriptor.length, descriptor.sha256) else {
            return self.failed("terminal.attach", "a checkpoint without a length and digest");
        };
        let bytes = std::mem::take(&mut viewer.checkpoint);
        match Replica::from_checkpoint(&bytes, total.0, &digest, viewer.attachment.sequence.0) {
            Ok(replica) => {
                // Published only once the daemon has the finish and ready.
                self.pending_replica = Some(replica.keeping(0));
                let params = json!({"stream": descriptor.stream, "sha256": digest});
                self.call("stream.finish", params, Call::CheckpointFinish);
            }
            Err(error) => self.broken(&error.to_string()),
        }
    }

    fn terminal_ready(&mut self) {
        let window = self.window();
        let Some(viewer) = &mut self.viewer else { return };
        viewer.input.ready();
        viewer.credited = window;
        self.replica = self.pending_replica.take();
        let params = json!({"stream": viewer.attachment.output.stream, "through": U64(window)});
        self.call("stream.credit", params, Call::Quiet("stream.credit"));
        self.screen();
        self.send_input();
    }

    fn screen(&mut self) {
        let Some(replica) = &self.replica else { return };
        let cursor = &replica.screen.cursor;
        self.effects.push(Effect::Screen {
            rows: screen_rows(replica),
            cursor_row: cursor.row,
            cursor_col: cursor.col,
            title: replica.screen.title.clone(),
        });
    }

    fn typed(&mut self, bytes: &[u8]) {
        let Some(viewer) = &mut self.viewer else {
            return self.failed("input", "no session is attached");
        };
        if let Some(notice) = viewer.input.push(bytes) {
            self.notice(&notice);
        }
        self.send_input();
    }

    fn send_input(&mut self) {
        let Some(viewer) = &mut self.viewer else { return };
        let stream = viewer.attachment.input.stream;
        for crate::input::Frame { offset, bytes } in viewer.input.frames() {
            self.effects.push(Effect::Binary(Frame { stream, offset, last: false, payload: &bytes }.encode()));
        }
    }

    // ----- saves -------------------------------------------------------------

    fn start_save(&mut self, save: LightSave, now: u64) {
        if self.saving.is_some() {
            return self.failed("save", "another save is in progress");
        }
        let workspace = save.target.workspace_id.clone();
        save.prepare(&mut HostStore(&mut self.effects), &workspace, now);
        let params = serde_json::to_value(save.upload_open()).expect("upload params serialize");
        self.saving = Some(Saving { save, step: Step::Opening });
        if !self.call("upload.open", params, Call::UploadOpen) {
            self.forget_save();
        }
    }

    fn upload_opened(&mut self, opened: UploadOpened) {
        let Some(saving) = &mut self.saving else { return };
        saving.step = Step::Uploading {
            upload_id: opened.upload_id,
            stream: opened.stream.stream,
            sent: 0,
            through: opened.through.0,
            done: false,
        };
        self.send_upload();
    }

    fn send_upload(&mut self) {
        let max = self.connection.session().map_or(usize::MAX, |session| size(session.limits.binary_payload_bytes));
        let Some(Saving { save, step: Step::Uploading { stream, sent, through, done, .. } }) = &mut self.saving else {
            return;
        };
        let total = length(&save.bytes);
        if !*done && (*sent < (*through).min(total) || total == 0) {
            for frame in save.frames(*stream, *sent, *through, max) {
                self.effects.push(Effect::Binary(frame));
            }
            *sent = (*through).min(total);
            *done = *sent == total;
        }
    }

    fn save_settled(&mut self, operation: &scryne_protocol::types::Operation) {
        let Some(saving) = &self.saving else { return };
        let workspace = saving.save.target.workspace_id.clone();
        // This client keeps no draft: an unknown save's record is the only
        // copy of the user's text, so it stays until the user has decided.
        let outcome = match judge(operation) {
            unknown @ Outcome::Unknown(_) => unknown,
            _ => saving.save.settle(&mut HostStore(&mut self.effects), &workspace, operation),
        };
        let operation_id = saving.save.operation_id.clone();
        match outcome {
            Outcome::Saved { version, effect } => {
                self.saving = None;
                self.effects.push(Effect::Saved { operation_id, revision: version.revision, effect });
            }
            Outcome::Conflict { .. } => {
                let file = saving.save.target.clone();
                if let Some(saving) = &mut self.saving {
                    saving.step = Step::Fetching;
                }
                self.call("file.stat", json!({"file": file}), Call::ConflictStat);
            }
            Outcome::Failed(error) => {
                self.saving = None;
                self.failed("save", &error.message);
            }
            Outcome::Unknown(operation) => self.save_unknown(format!("{:?}", operation.state)),
            Outcome::Running => self.save_unknown("the save is still running".into()),
        }
    }

    fn choose(&mut self, pick: Pick, operation_id: Option<Id>, now: u64) {
        let Some(Saving { save, step: Step::Choosing { current, .. } }) = self.saving.take() else {
            return self.failed("choose", "no conflict is waiting for a choice");
        };
        match (pick, operation_id) {
            (Pick::Theirs, _) => self.effects.push(Effect::Kept { revision: current.revision }),
            (Pick::Mine, Some(operation_id)) => {
                if let Some(again) = save.choose(Choice::Mine, operation_id, &current) {
                    self.start_save(again, now);
                }
            }
            (Pick::Mine, None) => {
                self.saving = Some(Saving { save, step: Step::Choosing { current } });
                self.failed("choose", "saving mine needs a new operation ID");
            }
        }
    }

    // ----- downloads ---------------------------------------------------------

    fn fetch_start(&mut self, version: FileVersion) {
        self.fetch = Some(Fetch {
            download: Download::new(version),
            stream: None,
            range: Vec::new(),
            offset: 0,
            length: 0,
            credited: 0,
            digest: None,
            version: None,
        });
        self.fetch_next();
    }

    /// Reads the next range, or hands over the whole file.
    fn fetch_next(&mut self) {
        let chunk = self.connection.session().map_or(0, |session| session.limits.file_chunk_bytes);
        let window = self.window();
        let Some(fetch) = &mut self.fetch else { return };
        if let Some(version) = fetch.version.take() {
            let range = std::mem::take(&mut fetch.range);
            if let Err(why) = fetch.download.push(&version, fetch.offset, &range) {
                self.fetch = None;
                self.saving = None;
                return self.failed("download", &format!("discarded: {why:?}"));
            }
        }
        if let Some((offset, len)) = fetch.download.next(chunk) {
            (fetch.offset, fetch.length) = (offset, count(len));
            fetch.stream = None;
            fetch.credited = window;
            let params = json!({"file": fetch.download.version.file, "expectedRevision": fetch.download.version.revision,
                "offset": U64(offset), "length": len, "credit": U64(window)});
            self.call("file.read", params, Call::Read);
            return;
        }
        let Some(fetch) = self.fetch.take() else { return };
        let current = fetch.download.version.clone();
        match fetch.download.finish() {
            Ok(bytes) => self.fetched(current, &bytes),
            Err(why) => {
                self.saving = None;
                self.failed("download", &format!("discarded: {why:?}"));
            }
        }
    }

    fn read_opened(&mut self, read: ReadResult) {
        let Some(fetch) = &mut self.fetch else { return };
        if read.version.revision != fetch.download.version.revision {
            self.fetch = None;
            self.saving = None;
            return self.failed("download", "the file changed while it was read");
        }
        fetch.stream = Some(read.stream.stream);
        fetch.digest = read.stream.sha256;
        fetch.version = Some(read.version);
        if read.length == 0 {
            self.read_done();
        }
    }

    fn read_frame(&mut self, frame: &Frame<'_>) {
        let window = self.window();
        let Some(fetch) = &mut self.fetch else { return };
        if follows(frame, length(&fetch.range), fetch.length).is_none() {
            self.fetch = None;
            self.saving = None;
            return self.failed("download", "a range arrived out of place or past its length");
        }
        fetch.range.extend_from_slice(frame.payload);
        if frame.last {
            return self.read_done();
        }
        let have = length(&fetch.range);
        if have + window / 2 > fetch.credited {
            fetch.credited = have + window;
            let params = json!({"stream": frame.stream, "through": U64(fetch.credited)});
            self.call("stream.credit", params, Call::Quiet("stream.credit"));
        }
    }

    fn read_done(&mut self) {
        let Some(fetch) = &mut self.fetch else { return };
        let digest = Digest::of(&fetch.range);
        if Some(digest) != fetch.digest {
            self.fetch = None;
            self.saving = None;
            return self.failed("download", "a range did not match its digest");
        }
        let params = json!({"stream": fetch.stream, "sha256": digest});
        self.call("stream.finish", params, Call::ReadFinish);
    }

    fn fetched(&mut self, current: FileVersion, bytes: &[u8]) {
        let Some(saving) = &mut self.saving else { return };
        let theirs = String::from_utf8_lossy(bytes).into_owned();
        let mine = String::from_utf8_lossy(&saving.save.bytes).into_owned();
        self.effects.push(Effect::Conflict {
            operation_id: saving.save.operation_id.clone(),
            current: current.revision.clone(),
            side_by_side: side_by_side(&mine, &theirs, 38),
            mine,
            theirs,
        });
        saving.step = Step::Choosing { current };
    }
}

/// The method a call was made with, for a failure's account.
fn method_of(call: &Call) -> &'static str {
    match call {
        Call::Subscribe => "state.subscribe",
        Call::Page(_) => "state.page",
        Call::StateReady(_) => "state.ready",
        Call::Attach(_) => "terminal.attach",
        Call::Quiet(method) => method,
        Call::CheckpointFinish | Call::ReadFinish => "stream.finish",
        Call::TerminalReady => "terminal.ready",
        Call::Stat(_) | Call::ConflictStat => "file.stat",
        Call::Read => "file.read",
        Call::UploadOpen => "upload.open",
        Call::Save => "file.save",
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::limits::Limits;
    use scryne_protocol::methods::{ClientKind, ClientProfile};

    use super::*;

    const SCREEN: &str = r##"{"format":"screen-v1","size":{"cols":3,"rows":1},"primary":[{"runs":[{"n":2,"text":"hi"},{"n":1}]}],"alternate":[{"runs":[{"n":3}]}],"scrollback":{"base":"0","total":0,"rows":[]},"active":"primary","cursor":{"row":0,"col":2,"visible":true,"shape":"block","blink":false},"title":"t","modes":{"applicationCursor":false,"applicationKeypad":false,"bracketedPaste":false,"focusEvents":false,"mouse":"off","mouseEncoding":"legacy"},"palette":PALETTE,"defaultForeground":"#ffffff","defaultBackground":"#000000"}"##;

    fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    fn config() -> Config {
        Config {
            workspace_id: id("w1"),
            client: ClientInfo {
                installation_id: id("inst"),
                instance_id: id("run"),
                name: "test".into(),
                version: "0".into(),
                kind: ClientKind::Native,
                profile: ClientProfile::Light,
            },
            secret: "s".into(),
        }
    }

    /// A client and the requests it has sent, answered by hand.
    struct Fake {
        client: LightClient,
        sent: Vec<Value>,
        effects: Vec<Effect>,
    }

    impl Fake {
        fn take(&mut self, effects: Vec<Effect>) {
            for effect in &effects {
                if let Effect::Send { text } = effect {
                    self.sent.push(serde_json::from_str(text).unwrap());
                }
            }
            self.effects.extend(effects);
        }

        fn event(&mut self, event: Event) {
            let effects = self.client.handle(event);
            self.take(effects);
        }

        /// The last request sent for `method`.
        fn request(&self, method: &str) -> Value {
            self.sent.iter().rev().find(|request| request["method"] == method).cloned().unwrap_or_else(|| {
                panic!("no {method} in {:?}", self.sent.iter().map(|r| r["method"].clone()).collect::<Vec<_>>())
            })
        }

        fn answer(&mut self, method: &str, result: &Value) {
            let request = self.request(method);
            let text = json!({"jsonrpc": "2.0", "id": request["id"], "result": result}).to_string();
            self.event(Event::Text { data: text, now: 1 });
        }

        fn notify(&mut self, method: &str, params: &Value) {
            let text = json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string();
            self.event(Event::Text { data: text, now: 1 });
        }

        fn frame(&mut self, stream: u32, last: bool, payload: &[u8]) {
            self.frame_at(stream, 0, last, payload);
        }

        fn frame_at(&mut self, stream: u32, offset: u64, last: bool, payload: &[u8]) {
            let effects = self.client.binary(&Frame { stream, offset, last, payload }.encode());
            self.take(effects);
        }

        fn save(&mut self, operation: &str) {
            self.event(Event::Save {
                path: "/work/f.txt".into(),
                expected_revision: id("r1"),
                text: "x".into(),
                operation_id: id(operation),
                now: 5,
            });
        }

        fn count(&self, method: &str) -> usize {
            self.sent.iter().filter(|request| request["method"] == method).count()
        }

        fn drain(&mut self) -> Vec<Effect> {
            std::mem::take(&mut self.effects)
        }
    }

    fn ready() -> Fake {
        let mut fake = Fake { client: LightClient::new(config()), sent: Vec::new(), effects: Vec::new() };
        fake.event(Event::Connect { now: 0 });
        fake.event(Event::Opened { now: 0 });
        let result = json!({"version": scryne_protocol::types::VERSION, "workspaceId": "w1",
            "incarnation": "inc", "connectionId": "c1", "credentialId": "k1", "daemonVersion": "0",
            "platform": "linux", "state": "running", "limits": Limits::default()});
        fake.answer("connection.initialize", &result);
        fake.answer(
            "state.subscribe",
            &json!({"subscriptionId": "sub", "mode": "snapshot", "sequence": "4", "snapshotId": "snap"}),
        );
        let root = json!({"kind": "root", "id": "root1", "revision": "r1", "value": {"displayPath": "/work", "platform": "unix"}});
        let session = json!({"kind": "session", "id": "s1", "revision": "r1", "value": {}});
        fake.answer("state.page", &json!({"rows": [root, session], "nextCursor": null, "sequence": "4"}));
        assert_eq!(fake.request("state.ready")["params"], json!({"subscriptionId": "sub", "sequence": "4"}));
        fake.answer("state.ready", &json!({"ready": true}));
        fake.drain();
        fake
    }

    fn checkpoint() -> Vec<u8> {
        let palette = serde_json::to_string(&vec!["#000000"; 256]).unwrap();
        SCREEN.replace("PALETTE", &palette).into_bytes()
    }

    fn descriptor(stream: u32, kind: &str, bytes: Option<&[u8]>) -> Value {
        json!({"stream": stream, "direction": "download", "kind": kind,
            "length": bytes.map(|b| b.len().to_string()), "sha256": bytes.map(Digest::of), "owner": "a1"})
    }

    /// A client whose attachment is made and whose checkpoint is due.
    fn attaching() -> Fake {
        let mut fake = ready();
        fake.event(Event::Attach { session_id: id("s1") });
        let bytes = checkpoint();
        let mut input = descriptor(3, "input", None);
        input["direction"] = json!("upload");
        let attachment = json!({"attachmentId": "a1", "checkpointId": "cp", "sequence": "9", "mode": "checkpoint",
            "historyGap": false, "control": {"generation": "0", "holder": null, "leaseRemainingMs": 0},
            "checkpoint": descriptor(1, "checkpoint", Some(&bytes)), "output": descriptor(2, "terminal", None),
            "input": input, "features": [], "limitations": []});
        fake.answer("terminal.attach", &attachment);
        fake
    }

    fn attached() -> Fake {
        let mut fake = attaching();
        let bytes = checkpoint();
        fake.frame(1, true, &bytes);
        assert_eq!(fake.request("stream.finish")["params"], json!({"stream": 1, "sha256": Digest::of(&bytes)}));
        fake.answer("stream.finish", &json!({"complete": true}));
        assert_eq!(fake.request("terminal.ready")["params"]["sequence"], "9");
        fake.answer("terminal.ready", &json!({"ready": true}));
        fake
    }

    #[test]
    fn a_verified_checkpoint_is_shown_after_ready() {
        let mut fake = attached();
        let effects = fake.drain();
        assert!(
            effects.contains(&Effect::Screen {
                rows: vec!["hi".into()],
                cursor_row: 0,
                cursor_col: 2,
                title: "t".into()
            }),
            "{effects:?}"
        );
        assert_eq!(fake.request("stream.credit")["params"]["stream"], 2);
    }

    #[test]
    fn output_updates_change_the_screen() {
        let mut fake = attached();
        fake.drain();
        let update = json!({"sequence": "10", "changes": [{"type": "row", "screen": "primary", "index": 0,
            "row": {"runs": [{"n": 3, "text": "abc"}]}}]})
        .to_string();
        let mut record = u32::try_from(update.len()).unwrap().to_be_bytes().to_vec();
        record.extend_from_slice(update.as_bytes());
        fake.frame(2, false, &record);
        assert!(fake.drain().contains(&Effect::Screen {
            rows: vec!["abc".into()],
            cursor_row: 0,
            cursor_col: 2,
            title: "t".into()
        }));
    }

    #[test]
    fn typing_sends_input_frames_and_reports_delivery() {
        let mut fake = attached();
        fake.drain();
        fake.event(Event::Type { text: "ls\r".into() });
        let effects = fake.drain();
        let frame = effects.iter().find_map(|effect| match effect {
            Effect::Binary(bytes) => Some(bytes.clone()),
            _ => None,
        });
        let frame = frame.expect("an input frame");
        let decoded = Frame::decode(&frame, 65_536).unwrap();
        assert_eq!((decoded.stream, decoded.offset, decoded.payload), (3, 0, &b"ls\r"[..]));
        fake.notify("event.inputDelivered", &json!({"attachmentId": "a1", "offset": "0", "length": 3}));
        assert!(fake.drain().contains(&Effect::Delivered { bytes: 3 }));
    }

    #[test]
    fn input_before_attach_is_refused_locally() {
        let mut fake = ready();
        fake.event(Event::Type { text: "x".into() });
        assert!(matches!(fake.drain().as_slice(), [Effect::Failed { what, .. }, ..] if what == "input"));
    }

    #[test]
    fn a_path_resolves_to_its_closest_root() {
        let rows: Vec<scryne_protocol::types::Row> = serde_json::from_value(json!([
            {"kind": "root", "id": "outer", "revision": "r", "value": {"displayPath": "/work"}},
            {"kind": "root", "id": "inner", "revision": "r", "value": {"displayPath": "/work/sub/"}},
            {"kind": "root", "id": "other", "revision": "r", "value": {"displayPath": "/workshop"}}]))
        .unwrap();
        let found = locate(rows.iter(), &id("w1"), "/work/sub/a/b.txt").unwrap();
        assert_eq!(found.root_id, id("inner"));
        assert_eq!(found.segments, vec![Name::utf8("a"), Name::utf8("b.txt")]);
        assert_eq!(locate(rows.iter(), &id("w1"), "/work/x").unwrap().root_id, id("outer"));
        assert!(locate(rows.iter(), &id("w1"), "/elsewhere/x").is_none());
    }

    fn version(revision: &str, bytes: &[u8]) -> Value {
        json!({"file": {"workspaceId": "w1", "rootId": "root1", "segments": [{"encoding": "utf8", "value": "f.txt"}]},
            "revision": revision, "length": bytes.len().to_string(), "sha256": Digest::of(bytes), "modifiedAt": null,
            "mediaType": "text/plain", "kind": "text", "encodingHint": "utf8", "lineEndings": "lf", "nativeId": "1",
            "consistency": "checked"})
    }

    fn operation(id: &str, state: &str, extra: &Value) -> Value {
        let mut operation = json!({"operationId": id, "method": "file.save", "state": state, "disposition": "none",
            "acceptedAt": "2026-12-03T00:00:00.000Z", "retainUntil": null});
        for (key, value) in extra.as_object().unwrap() {
            operation[key] = value.clone();
        }
        json!({"operation": operation})
    }

    /// Uploads the pending save through its stream and answers
    /// `file.save` with `result`.
    fn upload_and_save(fake: &mut Fake, stream: u32, bytes: &[u8], result: &Value) {
        fake.answer(
            "upload.open",
            &json!({"uploadId": "u1", "stream": {"stream": stream, "direction": "upload",
            "kind": "upload", "length": bytes.len().to_string(), "sha256": Digest::of(bytes), "owner": "u1"},
            "through": "65536"}),
        );
        let uploaded: Vec<u8> = fake
            .drain()
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Binary(frame) => Some(Frame::decode(&frame, 65_536).unwrap().payload.to_vec()),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(uploaded, bytes);
        fake.notify(
            "event.streamComplete",
            &json!({"stream": stream, "sha256": Digest::of(bytes), "length": bytes.len().to_string()}),
        );
        assert_eq!(fake.request("file.save")["params"]["uploadId"], "u1");
        fake.answer("file.save", result);
    }

    #[test]
    fn a_conflicting_save_shows_both_texts_and_saves_the_users_pick() {
        let mut fake = ready();
        fake.event(Event::Save {
            path: "/work/f.txt".into(),
            expected_revision: id("rOld"),
            text: "mine\n".into(),
            operation_id: id("op1"),
            now: 5,
        });
        let effects = fake.drain();
        assert!(matches!(&effects[0], Effect::Store { record } if record.operation_id == id("op1")), "{effects:?}");
        let conflict =
            json!({"error": {"code": -32005, "message": "changed", "data": {"kind": "conflict", "retry": "resync"}}});
        upload_and_save(&mut fake, 5, b"mine\n", &operation("op1", "failed", &conflict));
        assert!(fake.drain().contains(&Effect::Forget { operation_id: id("op1") }));
        let theirs = b"theirs\n";
        fake.answer("file.stat", &json!({"version": version("rNew", theirs), "hashMatches": null}));
        assert_eq!(fake.request("file.read")["params"]["expectedRevision"], "rNew");
        fake.answer(
            "file.read",
            &json!({"version": version("rNew", theirs), "offset": "0", "length": theirs.len(),
            "stream": {"stream": 6, "direction": "download", "kind": "file", "length": theirs.len().to_string(),
            "sha256": Digest::of(theirs), "owner": "rd"}}),
        );
        fake.frame(6, true, theirs);
        fake.answer("stream.finish", &json!({"complete": true}));
        let shown = fake.drain();
        assert!(
            shown.iter().any(|effect| matches!(effect, Effect::Conflict { current, mine, theirs, .. }
                if *current == id("rNew") && mine == "mine\n" && theirs == "theirs\n")),
            "{shown:?}"
        );

        fake.event(Event::Choose { choice: Pick::Mine, operation_id: Some(id("op2")), now: 6 });
        assert!(matches!(&fake.drain()[0], Effect::Store { record } if record.params["expectedRevision"] == "rNew"));
        let saved = json!({"state": "succeeded", "disposition": "committed",
            "value": {"version": version("rMine", b"mine\n"), "effect": "written"}});
        upload_and_save(&mut fake, 7, b"mine\n", &operation("op2", "succeeded", &saved));
        let done = fake.drain();
        assert!(done.contains(&Effect::Forget { operation_id: id("op2") }));
        assert!(done.contains(&Effect::Saved {
            operation_id: id("op2"),
            revision: id("rMine"),
            effect: SaveEffect::Written
        }));
    }

    #[test]
    fn a_lost_save_reply_is_unknown_and_keeps_its_record() {
        let mut fake = ready();
        fake.event(Event::Save {
            path: "/work/f.txt".into(),
            expected_revision: id("r1"),
            text: "x".into(),
            operation_id: id("op1"),
            now: 5,
        });
        fake.answer(
            "upload.open",
            &json!({"uploadId": "u1", "stream": {"stream": 5, "direction": "upload",
            "kind": "upload", "length": "1", "sha256": Digest::of(b"x"), "owner": "u1"}, "through": "65536"}),
        );
        fake.notify("event.streamComplete", &json!({"stream": 5, "sha256": Digest::of(b"x"), "length": "1"}));
        fake.drain();
        fake.event(Event::Closed { code: Some(1006) });
        let effects = fake.drain();
        assert!(
            effects.iter().any(|e| matches!(e, Effect::Unknown { operation_id, .. } if *operation_id == id("op1")))
        );
        assert!(!effects.iter().any(|e| matches!(e, Effect::Forget { .. })));
    }

    #[test]
    fn a_save_cut_off_before_its_upload_opened_failed_and_leaves_no_record() {
        let mut fake = ready();
        fake.save("op1");
        fake.drain();
        fake.event(Event::Closed { code: Some(1006) });
        let effects = fake.drain();
        assert!(!effects.iter().any(|e| matches!(e, Effect::Unknown { .. })), "{effects:?}");
        assert!(effects.contains(&Effect::Forget { operation_id: id("op1") }), "{effects:?}");
        assert!(effects.iter().any(|e| matches!(e, Effect::Failed { what, .. } if what == "save")), "{effects:?}");
    }

    #[test]
    fn a_save_with_no_connection_fails_and_the_next_one_can_start() {
        let mut fake = ready();
        fake.event(Event::Closed { code: Some(1006) });
        fake.drain();
        for operation in ["op1", "op2"] {
            fake.save(operation);
            let effects = fake.drain();
            assert!(effects.contains(&Effect::Forget { operation_id: id(operation) }), "{effects:?}");
            assert!(
                !effects
                    .iter()
                    .any(|e| matches!(e, Effect::Failed { message, .. } if message.contains("another save"))),
                "{effects:?}"
            );
        }
    }

    #[test]
    fn a_save_the_daemon_calls_unknown_keeps_its_record() {
        let mut fake = ready();
        fake.save("op1");
        let unknown = json!({"state": "unknown", "disposition": "unknown"});
        upload_and_save(&mut fake, 5, b"x", &operation("op1", "unknown", &unknown));
        let effects = fake.drain();
        assert!(
            effects.iter().any(|e| matches!(e, Effect::Unknown { operation_id, .. } if *operation_id == id("op1")))
        );
        assert!(!effects.iter().any(|e| matches!(e, Effect::Forget { .. })), "{effects:?}");
    }

    #[test]
    fn an_unreadable_save_reply_is_unknown_and_the_next_save_can_start() {
        let mut fake = ready();
        fake.save("op1");
        upload_and_save(&mut fake, 5, b"x", &json!({"odd": true}));
        let effects = fake.drain();
        assert!(
            effects.iter().any(|e| matches!(e, Effect::Unknown { operation_id, .. } if *operation_id == id("op1"))),
            "{effects:?}"
        );
        fake.save("op2");
        assert_eq!(fake.count("upload.open"), 2);
    }

    #[test]
    fn terminal_output_out_of_place_attaches_again() {
        let mut fake = attached();
        fake.drain();
        // Two bytes of a record, which on their own say nothing is wrong.
        fake.frame_at(2, 7, false, &[0, 0]);
        assert_eq!(fake.count("terminal.attach"), 2, "the screen cannot be trusted past a gap");
    }

    #[test]
    fn a_checkpoint_past_its_length_or_out_of_place_attaches_again() {
        for (offset, extra) in [(0, 1), (3, 0)] {
            let mut fake = attaching();
            let bytes = checkpoint();
            let long = vec![b' '; bytes.len() + extra];
            fake.frame_at(1, offset, false, &long);
            assert_eq!(fake.count("terminal.attach"), 2, "offset {offset}, {extra} bytes too many");
        }
    }

    #[test]
    fn a_download_past_its_range_or_out_of_place_is_discarded() {
        for (offset, bytes) in [(0, &b"theirs and more"[..]), (2, &b"th"[..])] {
            let mut fake = ready();
            fake.save("op1");
            let conflict = json!({"error": {"code": -32005, "message": "changed",
                "data": {"kind": "conflict", "retry": "resync"}}});
            upload_and_save(&mut fake, 5, b"x", &operation("op1", "failed", &conflict));
            let theirs = b"theirs\n";
            fake.answer("file.stat", &json!({"version": version("rNew", theirs), "hashMatches": null}));
            fake.answer(
                "file.read",
                &json!({"version": version("rNew", theirs), "offset": "0", "length": theirs.len(),
                "stream": {"stream": 6, "direction": "download", "kind": "file", "length": theirs.len().to_string(),
                "sha256": Digest::of(theirs), "owner": "rd"}}),
            );
            fake.drain();
            fake.frame_at(6, offset, false, bytes);
            let effects = fake.drain();
            assert!(
                effects.iter().any(|e| matches!(e, Effect::Failed { what, .. } if what == "download")),
                "{effects:?}"
            );
        }
    }

    #[test]
    fn a_save_refused_with_a_lookup_rule_keeps_its_record() {
        let mut fake = ready();
        fake.event(Event::Save {
            path: "/work/f.txt".into(),
            expected_revision: id("r1"),
            text: "x".into(),
            operation_id: id("op1"),
            now: 5,
        });
        fake.answer(
            "upload.open",
            &json!({"uploadId": "u1", "stream": {"stream": 5, "direction": "upload",
            "kind": "upload", "length": "1", "sha256": Digest::of(b"x"), "owner": "u1"}, "through": "65536"}),
        );
        fake.notify("event.streamComplete", &json!({"stream": 5, "sha256": Digest::of(b"x"), "length": "1"}));
        fake.drain();
        let request = fake.request("file.save");
        let error = json!({"jsonrpc": "2.0", "id": request["id"], "error": {"code": -32007, "message": "late",
            "data": {"kind": "deadline", "retry": "queryOperation", "operationId": "op1"}}});
        fake.event(Event::Text { data: error.to_string(), now: 1 });
        let effects = fake.drain();
        assert!(
            effects.iter().any(|e| matches!(e, Effect::Unknown { operation_id, .. } if *operation_id == id("op1")))
        );
        assert!(!effects.iter().any(|e| matches!(e, Effect::Forget { .. })), "{effects:?}");
    }

    #[test]
    fn the_wasm_output_puts_binary_effects_after_the_json() {
        let out = crate::wasm::encode(vec![Effect::Open, Effect::Binary(vec![7, 8, 9])]);
        let length = usize::try_from(u32::from_le_bytes(out[..4].try_into().unwrap())).unwrap();
        let effects: Value = serde_json::from_slice(&out[4..4 + length]).unwrap();
        assert_eq!(effects, json!([{"type": "open"}, {"type": "binary", "at": 0, "length": 3}]));
        assert_eq!(&out[4 + length..], &[7, 8, 9]);
    }

    /// A client whose snapshot is being paged: its `state.page` is out.
    fn paging() -> Fake {
        let mut fake = Fake { client: LightClient::new(config()), sent: Vec::new(), effects: Vec::new() };
        fake.event(Event::Connect { now: 0 });
        fake.event(Event::Opened { now: 0 });
        let result = json!({"version": scryne_protocol::types::VERSION, "workspaceId": "w1",
            "incarnation": "inc", "connectionId": "c1", "credentialId": "k1", "daemonVersion": "0",
            "platform": "linux", "state": "running", "limits": Limits::default()});
        fake.answer("connection.initialize", &result);
        fake.answer(
            "state.subscribe",
            &json!({"subscriptionId": "sub", "mode": "snapshot", "sequence": "4", "snapshotId": "snap"}),
        );
        fake
    }

    fn session_page(id: &str, sequence: &str) -> Value {
        let row = json!({"kind": "session", "id": id, "revision": "r1", "value": {}});
        json!({"rows": [row], "nextCursor": null, "sequence": sequence})
    }

    #[test]
    fn a_page_of_a_snapshot_given_up_for_a_resync_is_dropped() {
        let mut fake = paging();
        fake.notify("event.resyncRequired", &json!({"subscriptionId": "sub", "reason": "overflow"}));
        fake.answer("state.page", &session_page("old", "4"));
        fake.answer(
            "state.subscribe",
            &json!({"subscriptionId": "sub2", "mode": "snapshot", "sequence": "9", "snapshotId": "snap2"}),
        );
        fake.answer("state.page", &session_page("new", "9"));
        assert_eq!(fake.request("state.ready")["params"], json!({"subscriptionId": "sub2", "sequence": "9"}));
        fake.answer("state.ready", &json!({"ready": true}));
        let effects = fake.drain();
        assert!(
            effects.iter().any(|e| matches!(e, Effect::Synced { sequence: U64(9), sessions: 1, .. })),
            "{effects:?}"
        );
        assert!(!effects.iter().any(|e| matches!(e, Effect::Failed { .. })), "{effects:?}");
    }

    #[test]
    fn a_late_page_never_joins_the_next_snapshot() {
        let mut fake = paging();
        let late = fake.request("state.page");
        fake.notify("event.resyncRequired", &json!({"subscriptionId": "sub", "reason": "overflow"}));
        fake.answer(
            "state.subscribe",
            &json!({"subscriptionId": "sub2", "mode": "snapshot", "sequence": "9", "snapshotId": "snap2"}),
        );
        let data = json!({"jsonrpc": "2.0", "id": late["id"], "result": session_page("old", "4")}).to_string();
        fake.event(Event::Text { data, now: 1 });
        fake.answer("state.page", &session_page("new", "9"));
        fake.answer("state.ready", &json!({"ready": true}));
        let effects = fake.drain();
        assert!(
            effects.iter().any(|e| matches!(e, Effect::Synced { sequence: U64(9), sessions: 1, .. })),
            "{effects:?}"
        );
    }
}
