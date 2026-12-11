//! The terminal attachments a connection worker holds: attach, the
//! checkpoint verified whole, `terminal.ready`, output credit, input frames
//! and their outcomes, reattaching after a reset, control, resizes, history
//! pages, focus reports, and sessions started by profile. Screens are
//! reported to the TUI as [`Term`] events; the TUI keeps the replica.
//!
//! Nothing here resizes or takes control by itself: [`Command::Resize`] and
//! [`Command::TakeControl`] come only from a deliberate user action, and a
//! refused resize is never retried.

use std::collections::BTreeMap;

use scryne_client::input::{Frame as InputFrame, Input, Notice};
use scryne_client::pending::may_have_run;
use scryne_client::sync::View;
use scryne_client::terminal::{Output, Replica};
use scryne_protocol::events::DaemonEvent;
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{Accepted, Attachment, ScrollbackRows};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Control as ProtocolControl, Id, Location, Operation, OperationState, Size, U64, Version};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::model::{Message, PROFILE_NAME, Term, Update};
use super::terminal::{self, Control};
use crate::native::{Session, describe};

/// Why the worker's attempt ended, as [`super::link`] handles it.
pub enum Ended {
    /// The TUI went away.
    Quit,
    Refused(String),
    /// The daemon speaks another protocol version.
    Incompatible {
        client: Version,
        server: Version,
    },
    Lost(String),
    /// `ssh` in `BatchMode` failed where it would have asked: for a
    /// password, a key's passphrase or a host key. Retried only when asked.
    Asks(String),
}

/// A session to start through `terminal.create` by profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Create {
    /// The TUI's number for it, which [`Update::Created`] answers.
    pub request: u64,
    pub profile: Id,
    /// The profile's name, kept in the session's `meta` so that it keeps
    /// the name it started with once the profile is no longer listed.
    pub name: String,
    pub project: Option<Id>,
    pub cwd: Location,
    pub size: Size,
}

/// What the TUI asks of a worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Try now, instead of waiting out the backoff or a refusal.
    Reconnect,
    /// Try now with `ssh` free to ask, while `scry tui` has handed it the
    /// terminal: after `ssh` in `BatchMode` failed for want of an answer.
    ReconnectAsking,
    /// Show a session: attach, or attach again over a broken screen.
    Attach(Id),
    Detach(Id),
    /// Bytes typed or pasted.
    Input {
        session: Id,
        bytes: Vec<u8>,
    },
    /// A deliberate resize: as holder, or acquiring a free terminal with
    /// it (`expectedGeneration: null`). Another client's control refuses it.
    Resize {
        session: Id,
        size: Size,
    },
    /// Explicit Take control.
    TakeControl(Id),
    Scrollback {
        session: Id,
        from: u64,
        limit: u32,
    },
    /// The view has keyboard focus, or no longer has it.
    Focus {
        session: Id,
        focused: bool,
    },
    Create(Create),
    /// Another mutation, such as dismissing attention; failures are noticed.
    Mutate {
        method: String,
        params: Value,
    },
    /// File reads, watches and diffs, which [`super::fetch::Files`] carries.
    Files(super::fetch::FileCommand),
    /// A document's light save, which [`super::save::Saves`] carries.
    Save(super::save::SaveRequest),
    /// Look up a save whose outcome went unknown, first sent at `sent_ms`;
    /// `settings`: a save of the daemon's settings file.
    Lookup {
        operation: Id,
        sent_ms: u64,
        settings: bool,
    },
    /// Read the daemon's settings file (`daemon.settingsFile`) for the
    /// document read `request`; `known`: the digest of the text the TUI
    /// has, which it is not sent again.
    ReadSettings {
        request: u64,
        known: Option<scryne_protocol::types::Digest>,
    },
    /// Save the daemon's settings file (`daemon.saveSettings`).
    SaveSettings(super::save::SettingsRequest),
    /// Revoke this connection's own token (`credential.revoke`); once it
    /// is revoked the worker stops instead of reconnecting.
    Revoke(Id),
    /// A project change: New project…, Add folder…, Rename, Remove, Remove
    /// from project.
    Project(super::projects::Call),
    /// An agent's or shell's change: Rename, Move to project…, End, Resume,
    /// Remove.
    Session(super::sessions::Call),
    /// Open in default app or Show in file manager, on the daemon's host.
    Open(Box<super::host::Open>),
    /// Detect profiles (`profile.detect`), which the worker carries.
    DetectProfiles,
}

/// Where a worker's reports go.
pub struct Reporter<'a> {
    pub index: usize,
    /// The worker's generation ([`Message::generation`]).
    pub generation: u64,
    pub updates: &'a UnboundedSender<Message>,
}

impl Reporter<'_> {
    pub fn send(&self, update: Update) -> Result<(), Ended> {
        let message = Message { workspace: self.index, generation: self.generation, update };
        self.updates.send(message).map_err(|_| Ended::Quit)
    }

    fn term(&self, session: &Id, event: Term) -> Result<(), Ended> {
        self.send(Update::Terminal { session: session.clone(), event })
    }
}

struct Attached {
    attachment: Attachment,
    checkpoint: Vec<u8>,
    checkpoint_credit: u64,
    ready: bool,
    output: Output,
    consumed: u64,
    credited: u64,
    input: Input,
}

/// Every attachment of one connection, by session.
#[derive(Default)]
pub struct Terminals {
    attached: BTreeMap<Id, Attached>,
    /// Creations still running, by operation.
    creating: BTreeMap<Id, u64>,
    /// Project removals still ending their sessions, by operation.
    removing: BTreeMap<Id, super::projects::Call>,
    /// The session whose view has focus, reported again after a reattach.
    focused: Option<Id>,
}

/// What a frame or an event asks of the attachment afterwards.
enum Next {
    Stay,
    Reattach(String),
    Gone,
}

fn count(n: u32) -> u64 {
    u64::from(n)
}

fn size_usize(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

fn bytes(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Words for an input notice.
pub fn notice_text(notice: &Notice) -> String {
    match notice {
        Notice::Refused { bytes, reason } if reason == "held" => {
            format!("{bytes} bytes refused: another client has control; Ctrl+K a c takes control")
        }
        notice => crate::terminal::notice_text(notice),
    }
}

/// One request; a lost connection ends the attempt.
async fn call(session: &mut Session, method: &str, params: Value) -> Result<Result<Value, RpcError>, Ended> {
    session.call(method, params).await.map_err(|lost| Ended::Lost(describe(&lost)))
}

/// A call about an attachment or its streams: `NotFound` means the daemon
/// dropped it, which attaching again answers.
async fn attachment_call(session: &mut Session, method: &str, params: Value) -> Result<Next, Ended> {
    Ok(match call(session, method, params).await? {
        Ok(_) => Next::Stay,
        Err(error) if error.data.as_ref().is_some_and(|data| data.kind == ErrorKind::NotFound) => {
            Next::Reattach(format!("the daemon dropped the attachment ({})", error.message))
        }
        Err(error) => Next::Reattach(error.message),
    })
}

/// A mutation with its operation fields: the value on success, or why not.
pub(super) async fn mutate(
    session: &mut Session,
    method: &str,
    mut params: Value,
) -> Result<Result<Option<Value>, String>, Ended> {
    params["operationId"] = json!(scryned::server::new_id());
    params["deadlineMs"] = json!(10_000);
    Ok(match call(session, method, params).await? {
        Err(error) if may_have_run(&error) => Err(format!("{}; the outcome is unknown", error.message)),
        Err(error) => Err(error.message),
        Ok(value) => match serde_json::from_value::<Accepted>(value) {
            Ok(Accepted { operation }) => settled(&operation),
            Err(error) => Err(format!("an unreadable reply: {error}")),
        },
    })
}

/// How a `terminal.resize` ended.
enum Resized {
    Done,
    /// Refused for control, which the daemon returned as it stands.
    Held(ProtocolControl),
    Failed(String),
}

/// Sends a `terminal.resize` and reads a refusal's control.
async fn resized(session: &mut Session, mut params: Value) -> Result<Resized, Ended> {
    params["operationId"] = json!(scryned::server::new_id());
    params["deadlineMs"] = json!(10_000);
    let operation = match call(session, "terminal.resize", params).await? {
        Err(error) if may_have_run(&error) => {
            return Ok(Resized::Failed(format!("{}; the outcome is unknown", error.message)));
        }
        Err(error) => return Ok(Resized::Failed(error.message)),
        Ok(value) => match serde_json::from_value::<Accepted>(value) {
            Ok(Accepted { operation }) => operation,
            Err(error) => return Ok(Resized::Failed(format!("an unreadable reply: {error}"))),
        },
    };
    let held = operation
        .error
        .as_ref()
        .and_then(|error| error.data.as_ref())
        .filter(|data| data.kind == ErrorKind::Conflict)
        .and_then(|data| data.details.as_ref()?.get("control").cloned())
        .and_then(|control| serde_json::from_value::<ProtocolControl>(control).ok());
    Ok(match (settled(&operation), held) {
        (Ok(_), _) => Resized::Done,
        (Err(_), Some(control)) => Resized::Held(control),
        (Err(why), None) => Resized::Failed(why),
    })
}

/// A finished operation's value, or why it has none.
fn settled(operation: &Operation) -> Result<Option<Value>, String> {
    match operation.state {
        OperationState::Succeeded => Ok(operation.value.clone()),
        OperationState::Accepted | OperationState::Running => Err("still running; the outcome is unknown".into()),
        OperationState::Unknown => Err("the outcome is unknown".into()),
        OperationState::Failed | OperationState::Cancelled => {
            Err(operation.error.as_ref().map_or_else(|| "it failed".into(), |error| error.message.clone()))
        }
    }
}

/// The session a finished `terminal.create` started.
fn created(operation: &Operation) -> Result<Id, String> {
    let value = settled(operation)?.unwrap_or_default();
    value
        .get("sessionId")
        .and_then(Value::as_str)
        .and_then(|id| Id::new(id).ok())
        .ok_or_else(|| "the daemon's reply named nothing it started".into())
}

fn cells(row: &scryne_protocol::types::Row) -> Option<Size> {
    serde_json::from_value(row.value.get("size")?.clone()).ok()
}

impl Terminals {
    fn by_attachment(&self, attachment: &Id) -> Option<Id> {
        self.attached.iter().find(|(_, a)| a.attachment.attachment_id == *attachment).map(|(id, _)| id.clone())
    }

    fn by_stream(&self, stream: u32) -> Option<Id> {
        self.attached
            .iter()
            .find(|(_, a)| {
                a.attachment.output.stream == stream
                    || a.attachment.checkpoint.as_ref().is_some_and(|checkpoint| checkpoint.stream == stream)
                    || a.attachment.input.stream == stream
            })
            .map(|(id, _)| id.clone())
    }

    /// Carries out one command from the TUI.
    pub async fn command(
        &mut self,
        out: &Reporter<'_>,
        session: &mut Session,
        view: &View,
        command: Command,
    ) -> Result<(), Ended> {
        match command {
            // The worker gives file commands to its files and saves to its saves.
            Command::Reconnect
            | Command::ReconnectAsking
            | Command::Files(_)
            | Command::Save(_)
            | Command::Lookup { .. }
            | Command::ReadSettings { .. }
            | Command::SaveSettings(_)
            | Command::Revoke(_)
            | Command::DetectProfiles => {}
            Command::Attach(id) => self.attach(out, session, &id).await?,
            Command::Detach(id) => {
                if let Some(mut old) = self.attached.remove(&id) {
                    for notice in old.input.ended() {
                        out.term(&id, Term::Notice(notice_text(&notice)))?;
                    }
                    let _ =
                        call(session, "terminal.detach", json!({"attachmentId": old.attachment.attachment_id})).await?;
                }
                if self.focused.as_ref() == Some(&id) {
                    self.focused = None;
                }
            }
            Command::Input { session: id, bytes } => match self.attached.get_mut(&id) {
                Some(attached) => {
                    if let Some(notice) = attached.input.push(&bytes) {
                        out.term(&id, Term::Notice(notice_text(&notice)))?;
                    }
                }
                None => out.term(&id, Term::Notice("not attached; nothing was sent".into()))?,
            },
            Command::Resize { session: id, size } => self.resize(out, session, view, &id, size).await?,
            Command::TakeControl(id) => self.take(out, session, view, &id).await?,
            Command::Scrollback { session: id, from, limit } => {
                let Some(attached) = self.attached.get(&id) else { return Ok(()) };
                let params =
                    json!({"attachmentId": attached.attachment.attachment_id, "from": U64(from), "limit": limit});
                let event = match call(session, "terminal.scrollback", params).await? {
                    Ok(value) => match serde_json::from_value::<ScrollbackRows>(value) {
                        Ok(page) => Term::History { from: page.from.0, rows: page.rows, base: page.base.0 },
                        Err(error) => Term::Notice(format!("unreadable history: {error}")),
                    },
                    // Rows the daemon no longer has: nothing below them is fetched again.
                    Err(_) => Term::History { from, rows: Vec::new(), base: from + u64::from(limit) },
                };
                out.term(&id, event)?;
            }
            Command::Focus { session: id, focused } => {
                if focused {
                    self.focused = Some(id.clone());
                } else if self.focused.as_ref() == Some(&id) {
                    self.focused = None;
                }
                if let Some(attached) = self.attached.get(&id).filter(|attached| attached.ready) {
                    let params = json!({"attachmentId": attached.attachment.attachment_id, "focused": focused});
                    let _ = call(session, "terminal.focus", params).await?;
                }
            }
            Command::Create(create) => self.create(out, session, create).await?,
            Command::Mutate { method, params } => {
                if let Err(why) = mutate(session, &method, params).await? {
                    out.send(Update::Notice(format!("{method}: {why}")))?;
                }
            }
            Command::Open(open) => {
                let mut params = open.params();
                params["operationId"] = json!(scryned::server::new_id());
                params["deadlineMs"] = json!(10_000);
                let outcome = super::host::opened(call(session, "host.open", params).await?);
                out.send(Update::Opened { open, outcome })?;
            }
            Command::Session(call) => match super::sessions::carry(session, &call.work).await {
                Ok(outcome) => {
                    out.send(Update::Session { request: call.request, work: Box::new(call.work), outcome })?;
                }
                Err(ended) => {
                    // The command waiting on it hears why before the worker reconnects.
                    if let Ended::Lost(why) = &ended {
                        let outcome =
                            Err(format!("the connection was lost ({why}); look in Projects before trying again"));
                        out.send(Update::Session { request: call.request, work: Box::new(call.work), outcome })?;
                    }
                    return Err(ended);
                }
            },
            Command::Project(call) => match super::projects::carry(session, &call.work).await {
                Ok(super::projects::Carried::Ended(outcome)) => {
                    out.send(Update::Project { request: call.request, work: Box::new(call.work), outcome })?;
                }
                Ok(super::projects::Carried::Running(operation)) => {
                    self.removing.insert(operation, call);
                }
                Err(ended) => {
                    // The dialog waiting on it hears why before the worker reconnects.
                    if let Ended::Lost(why) = &ended {
                        let outcome =
                            Err(format!("the connection was lost ({why}); look in Projects before trying again"));
                        out.send(Update::Project { request: call.request, work: Box::new(call.work), outcome })?;
                    }
                    return Err(ended);
                }
            },
        }
        Ok(())
    }

    /// Attaches to a session, replacing an attachment it had.
    async fn attach(&mut self, out: &Reporter<'_>, session: &mut Session, id: &Id) -> Result<(), Ended> {
        if let Some(mut old) = self.attached.remove(id) {
            for notice in old.input.ended() {
                out.term(id, Term::Notice(notice_text(&notice)))?;
            }
        }
        let limits = session.initialized().limits.clone();
        let window = count(limits.stream_window_bytes);
        let reply = call(session, "terminal.attach", json!({"sessionId": id, "credit": U64(window)})).await?;
        let attachment = reply
            .map_err(|error| error.message)
            .and_then(|value| serde_json::from_value::<Attachment>(value).map_err(|error| error.to_string()));
        let attachment = match attachment {
            Ok(attachment) if attachment.checkpoint.is_some() => attachment,
            Ok(_) => return out.term(id, Term::Failed("the attachment came without a checkpoint".into())),
            Err(why) => return out.term(id, Term::Failed(why)),
        };
        out.term(
            id,
            Term::Attached { limitations: attachment.limitations.clone(), history_gap: attachment.history_gap },
        )?;
        let input = Input::new(
            size_usize(limits.client_held_input_bytes),
            size_usize(limits.terminal_input_bytes),
            count(limits.terminal_input_queue_bytes),
        );
        self.attached.insert(
            id.clone(),
            Attached {
                attachment,
                checkpoint: Vec::new(),
                checkpoint_credit: window,
                ready: false,
                output: Output::new(size_usize(limits.terminal_update_bytes)),
                consumed: 0,
                credited: 0,
                input,
            },
        );
        Ok(())
    }

    /// Takes in the frames that arrived: checkpoints, then output.
    pub async fn frames(&mut self, out: &Reporter<'_>, session: &mut Session) -> Result<(), Ended> {
        let max = usize::try_from(session.initialized().limits.binary_payload_bytes).unwrap_or(usize::MAX);
        let window = count(session.initialized().limits.stream_window_bytes);
        while let Some(bytes) = session.frames.pop_front() {
            let Ok(frame) = Frame::decode(&bytes, max) else { continue };
            let Some(id) = self.by_stream(frame.stream) else { continue };
            let next = self.frame(out, session, &id, &frame, window).await?;
            self.after(out, session, &id, next).await?;
        }
        Ok(())
    }

    async fn frame(
        &mut self,
        out: &Reporter<'_>,
        session: &mut Session,
        id: &Id,
        frame: &Frame<'_>,
        window: u64,
    ) -> Result<Next, Ended> {
        let Some(attached) = self.attached.get_mut(id) else { return Ok(Next::Stay) };
        let checkpoint = attached.attachment.checkpoint.clone();
        if checkpoint.as_ref().is_some_and(|descriptor| descriptor.stream == frame.stream) {
            attached.checkpoint.extend_from_slice(frame.payload);
            let received = bytes(attached.checkpoint.len());
            if !frame.last && received + window / 2 > attached.checkpoint_credit {
                attached.checkpoint_credit = received + window;
                let credit = json!({"stream": frame.stream, "through": U64(attached.checkpoint_credit)});
                let next = attachment_call(session, "stream.credit", credit).await?;
                if !matches!(next, Next::Stay) {
                    return Ok(next);
                }
            }
            if !frame.last {
                return Ok(Next::Stay);
            }
            let Some(descriptor) = checkpoint else { return Ok(Next::Stay) };
            let (Some(length), Some(digest)) = (descriptor.length, descriptor.sha256) else {
                return Ok(Next::Reattach("a checkpoint without a length and digest".into()));
            };
            let replica =
                match Replica::from_checkpoint(&attached.checkpoint, length.0, &digest, attached.attachment.sequence.0)
                {
                    Ok(replica) => replica,
                    Err(broken) => return Ok(Next::Reattach(broken.to_string())),
                };
            attached.checkpoint.clear();
            let finish = json!({"stream": descriptor.stream, "sha256": digest});
            let next = attachment_call(session, "stream.finish", finish).await?;
            if !matches!(next, Next::Stay) {
                return Ok(next);
            }
            let ready = json!({"attachmentId": attached.attachment.attachment_id,
                "checkpointId": attached.attachment.checkpoint_id, "sequence": attached.attachment.sequence});
            let next = attachment_call(session, "terminal.ready", ready).await?;
            if !matches!(next, Next::Stay) {
                return Ok(next);
            }
            attached.input.ready();
            attached.ready = true;
            attached.credited = window;
            let credit = json!({"stream": attached.attachment.output.stream, "through": U64(window)});
            let next = attachment_call(session, "stream.credit", credit).await?;
            if !matches!(next, Next::Stay) {
                return Ok(next);
            }
            out.term(id, Term::Checkpoint(Box::new(replica)))?;
            if self.focused.as_ref() == Some(id) {
                let params = json!({"attachmentId": attached.attachment.attachment_id, "focused": true});
                let _ = call(session, "terminal.focus", params).await?;
            }
            return Ok(Next::Stay);
        }
        if frame.stream != attached.attachment.output.stream {
            return Ok(Next::Stay);
        }
        attached.consumed += bytes(frame.payload.len());
        match attached.output.push(frame.payload) {
            Ok(updates) if !updates.is_empty() => out.term(id, Term::Output(updates))?,
            Ok(_) => {}
            Err(broken) => return Ok(Next::Reattach(broken.to_string())),
        }
        if frame.last {
            out.term(id, Term::Ended)?;
            return Ok(Next::Gone);
        }
        if attached.consumed + window / 2 > attached.credited {
            attached.credited = attached.consumed + window;
            let credit = json!({"stream": frame.stream, "through": U64(attached.credited)});
            return attachment_call(session, "stream.credit", credit).await;
        }
        Ok(Next::Stay)
    }

    /// Reattaches or forgets an attachment a frame or an event ended.
    async fn after(&mut self, out: &Reporter<'_>, session: &mut Session, id: &Id, next: Next) -> Result<(), Ended> {
        match next {
            Next::Stay => Ok(()),
            Next::Gone => {
                if let Some(mut old) = self.attached.remove(id) {
                    for notice in old.input.ended() {
                        out.term(id, Term::Notice(notice_text(&notice)))?;
                    }
                    let _ =
                        call(session, "terminal.detach", json!({"attachmentId": old.attachment.attachment_id})).await?;
                }
                Ok(())
            }
            Next::Reattach(reason) => {
                out.term(id, Term::Reset(reason))?;
                self.attach(out, session, id).await
            }
        }
    }

    /// Applies one event that concerns terminals or creations.
    pub async fn event(&mut self, out: &Reporter<'_>, session: &mut Session, event: DaemonEvent) -> Result<(), Ended> {
        match event {
            DaemonEvent::InputDelivered(event) => {
                if let Some(attached) =
                    self.by_attachment(&event.attachment_id).and_then(|id| self.attached.get_mut(&id))
                {
                    let _ = attached.input.delivered(event.offset.0, count(event.length));
                }
            }
            DaemonEvent::InputRefused(event) => {
                let Some(id) = self.by_attachment(&event.attachment_id) else { return Ok(()) };
                let reason = serde_json::to_value(event.reason).unwrap_or_default();
                let reason = reason.as_str().unwrap_or_default().to_string();
                if let Some(attached) = self.attached.get_mut(&id)
                    && let Ok(refused) = attached.input.refused(event.offset.0, count(event.length), &reason)
                {
                    for notice in refused {
                        out.term(&id, Term::Notice(notice_text(&notice)))?;
                    }
                }
            }
            DaemonEvent::StreamCredit(event) => {
                if let Some(attached) = self.attached.values_mut().find(|a| a.attachment.input.stream == event.stream) {
                    attached.input.credit(event.through.0);
                }
            }
            DaemonEvent::TerminalReset(event) => {
                if let Some(id) = self.by_attachment(&event.attachment_id) {
                    self.after(out, session, &id, Next::Reattach(event.reason)).await?;
                }
            }
            DaemonEvent::StreamFailed(event) => {
                let Some(id) = self.by_stream(event.stream) else { return Ok(()) };
                let input = self.attached.get(&id).is_some_and(|a| a.attachment.input.stream == event.stream);
                if input {
                    if let Some(attached) = self.attached.get_mut(&id) {
                        for notice in attached.input.ended() {
                            out.term(&id, Term::Notice(notice_text(&notice)))?;
                        }
                    }
                    out.term(&id, Term::Notice(format!("input failed: {}", event.error.message)))?;
                } else {
                    self.after(out, session, &id, Next::Reattach(event.error.message)).await?;
                }
            }
            DaemonEvent::Operation(event) => {
                if let Some(request) = self.creating.remove(&event.operation.operation_id) {
                    out.send(Update::Created { request, outcome: created(&event.operation) })?;
                }
                if let Some(call) = self.removing.remove(&event.operation.operation_id) {
                    let project = match &call.work {
                        super::projects::Work::Remove { project, .. } => project.clone(),
                        _ => event.operation.operation_id.clone(),
                    };
                    let outcome = super::projects::ended(&event.operation, project);
                    out.send(Update::Project { request: call.request, work: Box::new(call.work), outcome })?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Sends typed input within credit.
    pub async fn flush(&mut self, session: &mut Session) -> Result<(), Ended> {
        for attached in self.attached.values_mut() {
            for InputFrame { offset, bytes } in attached.input.frames() {
                let frame = Frame { stream: attached.attachment.input.stream, offset, last: false, payload: &bytes };
                session.send_frame(frame.encode()).await.map_err(|lost| Ended::Lost(describe(&lost)))?;
            }
        }
        Ok(())
    }

    /// A deliberate resize: as holder with its generation, or with `null`
    /// to acquire a free terminal. When the daemon refuses it, the control
    /// it returns decides once more, while this resize is in progress: a
    /// lease that lapsed meanwhile is acquired with `null`. Another
    /// client's control is reported, never taken, and the resize is not
    /// kept for later.
    async fn resize(
        &mut self,
        out: &Reporter<'_>,
        session: &mut Session,
        view: &View,
        id: &Id,
        size: Size,
    ) -> Result<(), Ended> {
        let (Some(attached), Some(row)) = (self.attached.get(id), view.get("session", id)) else {
            return out.term(id, Term::ResizeFailed("not attached".into()));
        };
        if cells(row) == Some(size) {
            return Ok(());
        }
        let connection = session.initialized().connection_id.clone();
        let attachment = attached.attachment.attachment_id.clone();
        let mut expected = match terminal::control(Some(row), Some(&connection)) {
            Control::Mine => terminal::generation(row),
            Control::Free | Control::Other | Control::Unknown => None,
        };
        for attempt in 0..2 {
            let params = json!({"attachmentId": attachment, "expectedGeneration": expected.map(U64), "size": size});
            match resized(session, params).await? {
                Resized::Done => return Ok(()),
                Resized::Held(control) if attempt == 0 && control.holder.is_none() => expected = None,
                Resized::Held(control) if attempt == 0 && control.holder.as_ref() == Some(&connection) => {
                    expected = Some(control.generation.0);
                }
                Resized::Held(_) => break,
                Resized::Failed(why) => {
                    let failed = format!("resizing to {}×{} failed: {why}", size.cols, size.rows);
                    return out.term(id, Term::ResizeFailed(failed));
                }
            }
        }
        out.term(id, Term::Occupied(size))
    }

    /// Explicit Take control.
    async fn take(&mut self, out: &Reporter<'_>, session: &mut Session, view: &View, id: &Id) -> Result<(), Ended> {
        let (Some(attached), Some(row)) = (self.attached.get(id), view.get("session", id)) else {
            return out.term(id, Term::Notice("not attached; control was not taken".into()));
        };
        let connection = session.initialized().connection_id.clone();
        if terminal::control(Some(row), Some(&connection)) == Control::Mine {
            return out.term(id, Term::Notice("you already have control".into()));
        }
        let generation = terminal::generation(row).unwrap_or_default();
        let params = json!({"attachmentId": attached.attachment.attachment_id, "expectedGeneration": U64(generation)});
        let notice = match mutate(session, "terminal.takeControl", params).await? {
            Ok(_) => "you have control".to_string(),
            Err(why) => format!("taking control failed: {why}"),
        };
        out.term(id, Term::Notice(notice))
    }

    /// `terminal.create` by profile; the outcome comes back numbered.
    async fn create(&mut self, out: &Reporter<'_>, session: &mut Session, create: Create) -> Result<(), Ended> {
        let operation_id = scryned::server::new_id();
        let params = json!({"operationId": operation_id, "deadlineMs": 10_000, "projectId": create.project,
            "cwd": create.cwd, "size": create.size, "meta": {PROFILE_NAME: create.name}, "profileId": create.profile});
        let outcome = match call(session, "terminal.create", params).await? {
            Err(error) if may_have_run(&error) => Err(format!(
                "{}; whether it started is unknown, so look in Projects before starting another",
                error.message
            )),
            Err(error) => Err(error.message),
            Ok(value) => match serde_json::from_value::<Accepted>(value) {
                Ok(Accepted { operation }) if !operation.state.is_terminal() => {
                    self.creating.insert(operation.operation_id, create.request);
                    return Ok(());
                }
                Ok(Accepted { operation }) => created(&operation),
                Err(error) => Err(format!("an unreadable reply: {error}")),
            },
        };
        out.send(Update::Created { request: create.request, outcome })
    }
}
