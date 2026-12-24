//! The terminal methods: launch, resume, rename, clear, end and remove as
//! operations; attach, ready, scrollback and detach as queries; control and
//! size as operations on an attachment.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use scryne_protocol::methods::{
    Attach, AttachmentRef, DismissAll, Focus, ProjectRemove, ProjectSessions, Release, Resize, ResumeMode,
    ScrollbackParams, SessionAt, SessionReport, TakeControl, TerminalCreate, TerminalEnd, TerminalReady,
    TerminalRename, TerminalResume,
};
use scryne_protocol::rows::{AttentionValue, ProfileKind, ProfileValue, Restore, SessionValue, WatchRule};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Disposition, Id, Location, Meta, Operation, Row, Size};
use scryne_status::status::Setup;
use serde_json::{Value, json};

use super::launch::{Request, Typed, plan};
use super::session::{self, Msg, Watched};
use crate::attention::{self, Action, Attention};
use crate::ops::{Failure, Stop};
use crate::platform::Launch;
use crate::server::dispatch::Context;
use crate::server::{Shared, new_id};
use crate::term;

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("results serialize")
}

fn io(error: impl std::fmt::Display) -> RpcError {
    RpcError::app(ErrorKind::Io, error.to_string())
}

fn session_value(row: &Row) -> Result<SessionValue, RpcError> {
    serde_json::from_value(Value::Object(row.value.clone()))
        .map_err(|error| RpcError::app(ErrorKind::Io, format!("A stored session row is malformed: {error}")))
}

fn profile(shared: &Shared, id: &Id) -> Result<ProfileValue, RpcError> {
    let row = shared.state.get("profile", id).ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such profile"))?;
    serde_json::from_value(Value::Object(row.value))
        .map_err(|error| RpcError::app(ErrorKind::Io, format!("A profile row is malformed: {error}")))
}

/// What to start.
struct Spec {
    project_id: Option<Id>,
    profile_id: Option<Id>,
    argv: Option<Vec<String>>,
    command: Typed,
    env: Option<scryne_protocol::types::Object>,
    cwd: Location,
    size: Size,
    meta: Meta,
    label: Option<String>,
    agent_conversation_id: Option<String>,
    /// Rules added to the profile's.
    watch: Vec<WatchRule>,
    monitor: Option<bool>,
}

/// Starts a session: resolve, spawn, publish its row, start its task.
async fn launch(shared: &Arc<Shared>, session_id: &Id, spec: Spec) -> Result<Value, RpcError> {
    if shared.draining.load(Ordering::SeqCst) {
        return Err(RpcError::app(ErrorKind::Draining, "The daemon is draining"));
    }
    if shared.terminals.live() >= usize::try_from(shared.limits.sessions).unwrap_or(usize::MAX) {
        return Err(RpcError::app(ErrorKind::Limit, "sessions exceeded")
            .with_details(json!({"resource": "sessions", "limit": shared.limits.sessions})));
    }
    if let Some(project) = &spec.project_id
        && shared.state.get("project", project).is_none()
    {
        return Err(RpcError::app(ErrorKind::NotFound, "No such project"));
    }
    let profile = spec.profile_id.as_ref().map(|id| profile(shared, id)).transpose()?;
    let rules: Vec<WatchRule> = profile.iter().flat_map(|p| p.watch.iter()).chain(&spec.watch).cloned().collect();
    // An agent exactly when its profile is marked as one; `argv` is a shell.
    let agent = profile.as_ref().is_some_and(|p| p.agent || p.kind == ProfileKind::Agent);
    let monitor = spec.monitor.unwrap_or_else(|| profile.as_ref().is_some_and(|p| p.monitor));
    attention::compile(&rules).map_err(RpcError::invalid_params)?;
    let planned = {
        let shared = Arc::clone(shared);
        let session_id = session_id.clone();
        let (cwd, argv, command, env) = (spec.cwd.clone(), spec.argv.clone(), spec.command.clone(), spec.env.clone());
        tokio::task::spawn_blocking(move || {
            let request = Request {
                session_id: &session_id,
                cwd: &cwd,
                profile: profile.as_ref(),
                argv: argv.as_deref(),
                command: &command,
                env: env.as_ref(),
            };
            plan(&shared, &request)
        })
        .await
        .map_err(io)??
    };
    let size = term::Size {
        cols: usize::try_from(spec.size.cols).expect("a u32 fits usize"),
        rows: usize::try_from(spec.size.rows).expect("a u32 fits usize"),
    };
    // The screen is charged to daemon memory before anything starts.
    let state = session::State::admit(shared, &shared.limits, size)?;
    let setup = Setup { agent, command: planned.command.is_some(), monitor };
    let now = shared.ops.now_ms();
    let mut model =
        Attention::new(setup, &rules, tokio::time::Instant::now().into_std(), now).map_err(RpcError::invalid_params)?;
    let launch = Launch { argv: planned.argv.clone(), cwd: Some(planned.cwd.clone()), env: planned.env, size };
    let spawner = shared.terminals.spawner();
    let spawned = tokio::task::spawn_blocking(move || spawner.spawn(&launch))
        .await
        .map_err(io)?
        .map_err(|error| RpcError::app(ErrorKind::Io, format!("Starting {} failed: {error}", planned.argv[0])))?;
    let value = json!({
        "projectId": spec.project_id,
        "profileId": spec.profile_id,
        "argv": planned.argv,
        "cwd": spec.cwd,
        "liveCwd": null,
        "label": spec.label,
        "title": null,
        "agentConversationId": spec.agent_conversation_id.or(planned.agent_conversation_id),
        "meta": spec.meta,
        "state": "running",
        "size": spec.size,
        "control": {"generation": "0", "holder": null, "leaseRemainingMs": 0},
        "exit": null,
        "history": "available",
        "startedAt": shared.now(),
    });
    let Value::Object(value) = value else { unreachable!("a JSON object") };
    let row = Row { kind: "session".into(), id: session_id.clone(), revision: new_id(), value };
    let published: AttentionValue = model.value(session_id, None, now);
    if let Err(error) = shared.workspace.session_create(&shared.state, row, &published, now) {
        let _ = spawned.ender.end(true);
        return Err(error);
    }
    let watched = Watched { attention: model, published };
    let handle = session::start(shared, session_id, spawned, size, planned.command.clone(), watched, state);
    shared.terminals.insert(session_id.clone(), handle);
    Ok(json!({"sessionId": session_id, "typed": planned.command}))
}

/// `terminal.create`. The new session's ID is recorded before the launch,
/// so an interrupted create still names the session to look for.
pub async fn create(shared: &Arc<Shared>, operation: Operation, params: TerminalCreate) -> Operation {
    let session_id = new_id();
    let operation = shared.ops.evidence(&operation, json!({"sessionId": session_id}));
    let spec = Spec {
        project_id: params.project_id,
        profile_id: params.profile_id,
        argv: params.argv,
        command: params.command.map_or(Typed::Profile, Typed::Explicit),
        env: params.env,
        cwd: params.cwd,
        size: params.size,
        meta: params.meta,
        label: params.label.flatten(),
        agent_conversation_id: None,
        watch: params.watch.unwrap_or_default(),
        monitor: params.monitor,
    };
    shared.ops.run(operation, |_| async { launch(shared, &session_id, spec).await.map_err(Failure::Error) }).await
}

/// `terminal.resume`: a new session from an exited or lost one's record.
pub async fn resume(shared: &Arc<Shared>, operation: Operation, params: TerminalResume) -> Operation {
    let session_id = new_id();
    let operation = shared.ops.evidence(&operation, json!({"sessionId": session_id}));
    let work = async {
        let row = shared
            .state
            .get("session", &params.session_id)
            .ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such session"))?;
        let old = session_value(&row)?;
        if !matches!(old.state, scryne_protocol::rows::SessionState::Exited | scryne_protocol::rows::SessionState::Lost)
        {
            return Err(RpcError::app(ErrorKind::InvalidState, "Only an exited or lost session resumes"));
        }
        let profile = old.profile_id.as_ref().and_then(|id| profile(shared, id).ok());
        let mode = match (params.mode, profile.as_ref().map(|p| p.restore)) {
            (ResumeMode::Auto, Some(Restore::Resume)) => ResumeMode::Resume,
            (ResumeMode::Auto, Some(Restore::Restart) | None) => ResumeMode::Restart,
            (ResumeMode::Auto, Some(Restore::Shell | Restore::Ask)) => ResumeMode::Shell,
            (mode, _) => mode,
        };
        let template = profile.as_ref().and_then(|p| match &old.agent_conversation_id {
            Some(_) => p.resume.clone(),
            None => p.resume_fallback.clone().or_else(|| p.resume_latest.clone()),
        });
        let (profile_id, argv, command) = match mode {
            ResumeMode::Restart => (old.profile_id.clone(), Some(old.argv.clone()), Typed::Profile),
            ResumeMode::Shell => (None, None, Typed::Profile),
            ResumeMode::Resume => {
                let template = template.ok_or_else(|| {
                    RpcError::app(ErrorKind::Unsupported, "The session's profile has no resume command")
                })?;
                let conversation = old.agent_conversation_id.clone().unwrap_or_default();
                (
                    old.profile_id.clone(),
                    None,
                    Typed::Explicit(Some(template.replace("{agent_session}", &conversation))),
                )
            }
            ResumeMode::Auto => unreachable!("auto resolved above"),
        };
        // A shell resume runs the profile's shell, or the default one.
        let (profile_id, argv) = match (mode, profile_id, argv) {
            (ResumeMode::Shell, _, _) => {
                let shell = profile.as_ref().and_then(|p| p.shell.clone());
                (None, Some(vec![shell.unwrap_or_else(|| crate::environment::shell().to_string_lossy().into())]))
            }
            // The recorded program again, as its profile's if that remains.
            (ResumeMode::Restart, id, argv) => (id.filter(|_| profile.is_some()), argv),
            (_, profile_id, argv) => (profile_id, argv),
        };
        let spec = Spec {
            project_id: params.project_id.clone().or(old.project_id),
            profile_id,
            argv,
            command,
            env: None,
            cwd: old.cwd,
            size: old.size,
            meta: old.meta,
            label: old.label,
            agent_conversation_id: old.agent_conversation_id,
            watch: Vec::new(),
            monitor: None,
        };
        let mut value = launch(shared, &session_id, spec).await?;
        value["profileId"] = json!(old.profile_id);
        Ok(value)
    };
    shared.ops.run(operation, |_| async { work.await.map_err(Failure::Error) }).await
}

/// The session whose row is at `expected`, and its task.
fn at(shared: &Shared, session: &Id, expected: &Id) -> Result<(Row, super::Handle), RpcError> {
    let row =
        shared.state.get("session", session).ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such session"))?;
    if &row.revision != expected {
        return Err(
            RpcError::app(ErrorKind::Conflict, "The session changed").with_details(json!({"revision": row.revision}))
        );
    }
    let handle = shared.terminals.get(session)?;
    Ok((row, handle))
}

/// Waits for a session's answer within the operation's deadline.
async fn within<T>(deadline_ms: u32, answer: impl Future<Output = Result<T, RpcError>>) -> Result<T, Failure> {
    match tokio::time::timeout(Duration::from_millis(u64::from(deadline_ms)), answer).await {
        Ok(result) => result.map_err(Failure::Error),
        Err(_) => Err(Failure::Stopped(Stop::Deadline)),
    }
}

pub fn rename(shared: &Shared, operation: Operation, params: &TerminalRename) -> Operation {
    shared.ops.run_now(operation, |_| {
        shared.workspace.session_rename(&shared.state, params, shared.ops.now_ms()).map_err(Failure::Error)
    })
}

pub async fn clear(shared: &Arc<Shared>, operation: Operation, params: SessionAt) -> Operation {
    shared
        .ops
        .run(operation, |_| async {
            let (_, handle) = at(shared, &params.session_id, &params.expected_revision).map_err(Failure::Error)?;
            within(params.deadline_ms, handle.ask(|reply| Msg::Clear { reply })).await?;
            Ok(json!({"cleared": true}))
        })
        .await
}

/// `terminal.end`: succeeds once the process is gone.
pub async fn end(shared: &Arc<Shared>, operation: Operation, params: TerminalEnd) -> Operation {
    shared
        .ops
        .run(operation, |control| async move {
            let row = shared
                .state
                .get("session", &params.session_id)
                .ok_or_else(|| Failure::Error(RpcError::app(ErrorKind::NotFound, "No such session")))?;
            if row.revision != params.expected_revision {
                return Err(Failure::Error(
                    RpcError::app(ErrorKind::Conflict, "The session changed")
                        .with_details(json!({"revision": row.revision})),
                ));
            }
            let state = row.value.get("state").and_then(Value::as_str);
            if matches!(state, Some("exited" | "lost")) {
                return Ok(json!({"sessionId": params.session_id}));
            }
            let handle = shared.terminals.get(&params.session_id).map_err(Failure::Error)?;
            control.effects(Disposition::Partial);
            let force = params.force;
            within(params.deadline_ms, handle.ask(|reply| Msg::End { force, reply })).await?;
            control.effects(Disposition::Committed);
            Ok(json!({"sessionId": params.session_id}))
        })
        .await
}

/// `terminal.remove`: the row of an exited or lost session, and its
/// retained screen.
pub fn remove(shared: &Arc<Shared>, operation: Operation, params: &SessionAt) -> Operation {
    let done = shared.ops.run_now(operation, |_| {
        shared.workspace.session_remove(&shared.state, params, shared.ops.now_ms()).map_err(Failure::Error)
    });
    if done.state == scryne_protocol::types::OperationState::Succeeded {
        let _ = std::fs::remove_file(shared.terminals.history_file(&params.session_id));
        if let Ok(handle) = shared.terminals.get(&params.session_id) {
            handle.send(Msg::Evicted);
        }
        shared.terminals.forget(&params.session_id);
    }
    done
}

/// `project.remove`. With `sessions: "end"` the confirmed sessions are
/// ended first, as `daemon.stop` ends them, and then the project goes.
pub async fn project_remove(shared: &Arc<Shared>, operation: Operation, params: ProjectRemove) -> Operation {
    if !matches!(params.sessions, ProjectSessions::End) {
        return shared.ops.run_now(operation, |_| {
            shared.workspace.project_remove(&shared.state, &params, shared.ops.now_ms()).map_err(Failure::Error)
        });
    }
    shared
        .ops
        .run(operation, |control| async move {
            let listed: Vec<Id> = params.session_ids.clone().unwrap_or_default();
            let running: Vec<super::Handle> = listed
                .iter()
                .filter(|id| {
                    let row = shared.state.get("session", id);
                    row.is_some_and(|row| row.value.get("state") == Some(&json!("running")))
                })
                .filter_map(|id| shared.terminals.get(id).ok())
                .collect();
            // The confirmed list is checked before anything ends.
            let members: Vec<Id> = shared
                .state
                .rows("session")
                .into_iter()
                .filter(|row| row.value.get("projectId") == Some(&json!(params.project_id)))
                .map(|row| row.id)
                .collect();
            let (mut confirmed, mut actual) = (listed.clone(), members);
            confirmed.sort();
            actual.sort();
            if confirmed != actual {
                return Err(Failure::Error(
                    RpcError::app(ErrorKind::Conflict, "The project's sessions changed")
                        .with_details(json!({"sessionIds": actual})),
                ));
            }
            if !running.is_empty() {
                control.effects(Disposition::Partial);
            }
            let ends = running.iter().map(|handle| handle.ask(|reply| Msg::End { force: false, reply }));
            within(params.deadline_ms, async {
                for result in futures_util::future::join_all(ends).await {
                    result?;
                }
                Ok(())
            })
            .await?;
            let removed = shared.workspace.project_remove(&shared.state, &params, shared.ops.now_ms());
            control.effects(Disposition::Committed);
            removed.map_err(Failure::Error)
        })
        .await
}

/// The session an attachment of this connection belongs to.
fn attached(context: &Context, attachment: &Id, shared: &Shared) -> Result<super::Handle, RpcError> {
    let session = context.conn.streams.lock().expect("streams lock").session_of(attachment);
    let session = session.ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such attachment on this connection"))?;
    shared.terminals.get(&session)
}

pub async fn take_control(
    shared: &Arc<Shared>,
    context: &Context,
    operation: Operation,
    params: TakeControl,
) -> Operation {
    let connection = context.connection_id.clone();
    let handle = attached(context, &params.attachment_id, shared);
    shared
        .ops
        .run(operation, |_| async move {
            let handle = handle.map_err(Failure::Error)?;
            let deadline = params.deadline_ms;
            let control = within(deadline, handle.ask(|reply| Msg::TakeControl { connection, params, reply })).await?;
            Ok(json!({"control": control}))
        })
        .await
}

pub async fn resize(shared: &Arc<Shared>, context: &Context, operation: Operation, params: Resize) -> Operation {
    let connection = context.connection_id.clone();
    let handle = attached(context, &params.attachment_id, shared);
    shared
        .ops
        .run(operation, |_| async move {
            let handle = handle.map_err(Failure::Error)?;
            let deadline = params.deadline_ms;
            let resized = within(deadline, handle.ask(|reply| Msg::Resize { connection, params, reply })).await?;
            Ok(to_value(&resized))
        })
        .await
}

pub async fn release(shared: &Arc<Shared>, context: &Context, operation: Operation, params: Release) -> Operation {
    let connection = context.connection_id.clone();
    let handle = attached(context, &params.attachment_id, shared);
    shared
        .ops
        .run(operation, |_| async move {
            let handle = handle.map_err(Failure::Error)?;
            let deadline = params.deadline_ms;
            let control = within(deadline, handle.ask(|reply| Msg::Release { connection, params, reply })).await?;
            Ok(json!({"control": control}))
        })
        .await
}

pub async fn attach(shared: &Arc<Shared>, context: &Context, params: Attach) -> Result<Value, RpcError> {
    let handle = shared.terminals.get(&params.session_id)?;
    let conn = context.conn.clone();
    let credit = params.credit.map_or(0, |credit| credit.0);
    let attachment = handle.ask(|reply| Msg::Attach { conn, resume: params.resume, credit, reply }).await?;
    Ok(to_value(&attachment))
}

pub async fn ready(shared: &Arc<Shared>, context: &Context, params: TerminalReady) -> Result<Value, RpcError> {
    let handle = attached(context, &params.attachment_id, shared)?;
    let connection = context.connection_id.clone();
    handle.ask(|reply| Msg::Ready { connection, params, reply }).await?;
    Ok(json!({"ready": true}))
}

pub async fn scrollback(shared: &Arc<Shared>, context: &Context, params: ScrollbackParams) -> Result<Value, RpcError> {
    let handle = attached(context, &params.attachment_id, shared)?;
    let connection = context.connection_id.clone();
    let rows = handle.ask(|reply| Msg::Scrollback { connection, params, reply }).await?;
    Ok(to_value(&rows))
}

pub async fn detach(shared: &Arc<Shared>, context: &Context, params: AttachmentRef) -> Result<Value, RpcError> {
    let Ok(handle) = attached(context, &params.attachment_id, shared) else {
        return Ok(json!({"detached": false}));
    };
    let connection = context.connection_id.clone();
    let attachment = params.attachment_id;
    let detached = handle.ask(|reply| Msg::Detach { connection, attachment, reply }).await?;
    Ok(json!({"detached": detached}))
}

/// `terminal.focus`: no operation record.
pub async fn focus(shared: &Arc<Shared>, context: &Context, params: Focus) -> Result<Value, RpcError> {
    let handle = attached(context, &params.attachment_id, shared)?;
    let connection = context.connection_id.clone();
    let (attachment, focused) = (params.attachment_id, params.focused);
    handle.ask(|reply| Msg::Focus { connection, attachment, focused, reply }).await?;
    Ok(json!({"ok": true}))
}

/// One attention action at an observed revision: the session's task
/// models it while there is one, and the stored row is changed otherwise.
async fn act(shared: &Arc<Shared>, session: &Id, expected: &Id, action: Action) -> Result<Row, RpcError> {
    if let Ok(handle) = shared.terminals.get(session) {
        let expected = expected.clone();
        match handle.ask(|reply| Msg::Attention { action, expected: expected.clone(), reply }).await {
            Err(error) if error.data.as_ref().is_some_and(|data| data.kind == ErrorKind::NotFound) => {}
            done => return done,
        }
    }
    shared.workspace.attention_act(&shared.state, session, expected, action, shared.ops.now_ms())
}

/// `attention.markRead`, `attention.dismiss` and `attention.clear`.
pub async fn attention(shared: &Arc<Shared>, operation: Operation, params: SessionAt, action: Action) -> Operation {
    shared
        .ops
        .run(operation, |_| async {
            let row =
                within(params.deadline_ms, act(shared, &params.session_id, &params.expected_revision, action)).await?;
            Ok(json!({"row": row}))
        })
        .await
}

/// `attention.dismissAll`: nothing changes when any attention changed
/// after the client's journal sequence; each row then goes at the revision
/// that sequence showed, so a change racing this one is kept.
pub async fn dismiss_all(shared: &Arc<Shared>, operation: Operation, params: DismissAll) -> Operation {
    shared
        .ops
        .run(operation, |control| async move {
            let rows = shared.state.attention_since(params.expected_sequence.0).map_err(Failure::Error)?;
            let project = |session: &Id| {
                rows.iter()
                    .find(|row| row.kind == "session" && &row.id == session)
                    .and_then(|row| row.value.get("projectId"))
                    .cloned()
            };
            let mut targets = Vec::new();
            for row in rows.iter().filter(|row| row.kind == "attention") {
                let Ok(value) = serde_json::from_value::<AttentionValue>(Value::Object(row.value.clone())) else {
                    continue;
                };
                let in_project =
                    params.project_id.as_ref().is_none_or(|wanted| project(&row.id) == Some(json!(wanted)));
                if in_project
                    && params.statuses.contains(&value.status)
                    && let Some(action) = Action::for_status(value.status)
                {
                    targets.push((row.id.clone(), row.revision.clone(), action));
                }
            }
            if !targets.is_empty() {
                control.effects(Disposition::Partial);
            }
            let mut done = 0u32;
            within(params.deadline_ms, async {
                for (session, revision, action) in &targets {
                    if act(shared, session, revision, *action).await.is_ok() {
                        done += 1;
                    }
                }
                Ok(())
            })
            .await?;
            control.effects(Disposition::Committed);
            Ok(json!({"rows": done}))
        })
        .await
}

/// `session.report`: the OSC 7501 report as a method.
pub async fn report(shared: &Arc<Shared>, operation: Operation, params: SessionReport) -> Operation {
    shared
        .ops
        .run(operation, |_| async {
            let handle = shared.terminals.get(&params.session_id).map_err(Failure::Error)?;
            let report = attention::report_of(&params);
            let row = within(params.deadline_ms, handle.ask(|reply| Msg::Report { report, reply })).await?;
            Ok(json!({"row": row}))
        })
        .await
}
