//! What each request does. Methods later phases implement answer
//! `unsupported` until then.

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use scryne_protocol::methods::{
    Accepted, Acknowledged, Auth, Call, CancelResult, Class, Closed, CredentialIssue, CredentialRevoke,
    CredentialSource, DaemonState, InitializeParams, InitializeResult, Inspect, IssuedCredential, Nonce,
    OperationResult, PageParams, Ready, Retired, Revoked, Stopped, Subscribe, Variables, class,
};
use scryne_protocol::rpc::{ErrorKind, Request, Response, RpcError};
use scryne_protocol::types::{Digest, Disposition, Id, Operation, OperationState, Page, Platform, Version};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{Shared, new_id, random32};
use crate::attention::Action;
use crate::files::calls as files;
use crate::git::calls as git;
use crate::ops::{Begun, Failure, Stop};
use crate::state::Outlet;
use crate::terminals::{Conn, Msg, calls};

/// Who a ready connection is, and where its events go.
#[derive(Clone)]
pub struct Context {
    pub connection_id: Id,
    pub credential_id: Id,
    pub outlet: Outlet,
    /// Where sessions send this connection's stream bytes and events.
    pub conn: Conn,
}

fn platform() -> Platform {
    if cfg!(windows) {
        Platform::Windows
    } else if cfg!(target_os = "macos") {
        Platform::Macos
    } else {
        Platform::Linux
    }
}

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("results serialize")
}

/// Authenticates, then compares protocol versions, then reads the rest. A
/// refusal says nothing about the workspace before the token is accepted;
/// the connection then closes. The version is read before the rest is
/// decoded strictly, so a client of any later shape learns both versions.
pub fn initialize(
    shared: &Shared,
    peer: Option<IpAddr>,
    connection_id: &Id,
    request: Request,
) -> Result<(Value, Id), RpcError> {
    let params = request.params;
    let auth: Auth = params
        .get("auth")
        .and_then(|auth| serde_json::from_value(auth.clone()).ok())
        .ok_or_else(|| RpcError::invalid_params("auth is missing or malformed"))?;
    if !shared.auth_attempt(peer) {
        let error = RpcError::app(ErrorKind::Limit, "Too many authentication attempts").with_details(
            json!({"resource": "authAttemptsPerMinute", "limit": shared.limits.auth_attempts_per_minute}),
        );
        return Err(error);
    }
    let credential = shared.credentials.lock().expect("credentials lock").authenticate(&auth.secret);
    let credential_id = match credential {
        Ok(Some(id)) => id,
        Ok(None) => return Err(RpcError::app(ErrorKind::Unauthenticated, "Authentication failed")),
        Err(error) => {
            crate::log!("credential store: {error}");
            return Err(RpcError::app(ErrorKind::Unauthenticated, "Authentication is unavailable"));
        }
    };
    if let Some(client) = client_version(&params)
        && !client.compatible(shared.version)
    {
        let message = format!("This daemon speaks protocol {}; the client speaks {client}", shared.version);
        let error = RpcError::app(ErrorKind::Incompatible, message)
            .with_details(json!({"clientVersion": client, "serverVersion": shared.version}));
        return Err(error);
    }
    let Call::Initialize(InitializeParams { workspace_id, .. }) = Call::decode(&request.method, params)? else {
        unreachable!("only initialize reaches here");
    };
    if workspace_id != shared.workspace_id {
        let error = RpcError::app(ErrorKind::NotFound, "This daemon serves another workspace")
            .with_details(json!({"workspaceId": shared.workspace_id}));
        return Err(error);
    }
    let result = InitializeResult {
        version: shared.version,
        workspace_id: shared.workspace_id.clone(),
        incarnation: shared.incarnation.clone(),
        connection_id: connection_id.clone(),
        credential_id: credential_id.clone(),
        daemon_version: shared.daemon_version.clone(),
        platform: platform(),
        state: if shared.draining.load(Ordering::SeqCst) { DaemonState::Draining } else { DaemonState::Running },
        limits: shared.limits.clone(),
    };
    Ok((to_value(&result), credential_id))
}

/// The protocol version an initialize names, read on its own: `version`,
/// or 0.2 for the older shape that listed `versions`. Neither leaves the
/// strict decoding that follows to refuse it.
fn client_version(params: &scryne_protocol::types::Object) -> Option<Version> {
    match params.get("version") {
        Some(version) => serde_json::from_value(version.clone()).ok(),
        None => params.get("versions").map(|_| Version { major: 0, minor: 2 }),
    }
}

/// Answers one request of a ready connection.
pub async fn request(shared: &Arc<Shared>, context: &Context, request: Request, received: Instant) -> Response {
    let id = request.id.clone();
    match answer(shared, context, request, received).await {
        Ok(result) => Response::ok(id, result),
        Err(error) => Response::error(Some(id), error),
    }
}

async fn answer(
    shared: &Arc<Shared>,
    context: &Context,
    request: Request,
    received: Instant,
) -> Result<Value, RpcError> {
    let mut params = request.params;
    // Queries take an optional deadline; mutations must carry one.
    let mut deadline_ms = 10_000;
    if matches!(class(&request.method), Some(Class::Query | Class::Control))
        && let Some(value) = params.remove("deadlineMs")
    {
        deadline_ms = value
            .as_u64()
            .and_then(|ms| u32::try_from(ms).ok())
            .filter(|ms| (1..=shared.limits.deadline_max_ms).contains(ms))
            .ok_or_else(|| RpcError::invalid_params("deadlineMs must be 1..deadlineMaxMs"))?;
    }
    let call = Call::decode(&request.method, params)?;
    if let Call::DaemonEnvironment(_) = call {
        // A login shell may still be starting: wait for it off the async threads.
        let shared = Arc::clone(shared);
        let names = tokio::task::spawn_blocking(move || crate::environment::names(&shared.workspace.environment()))
            .await
            .map_err(|_| RpcError::app(ErrorKind::Io, "Capturing the environment failed"))?;
        return Ok(to_value(&Variables { variables: names }));
    }
    if let Some(mutation) = call.mutation() {
        let max =
            if call.class() == Class::Job { shared.limits.job_deadline_max_ms } else { shared.limits.deadline_max_ms };
        if !(1..=max).contains(&mutation.deadline_ms) {
            return Err(RpcError::invalid_params(format!("deadlineMs must be 1..{max}")));
        }
        return mutate(shared, context, call, received).await;
    }
    let deadline = received + Duration::from_millis(u64::from(deadline_ms));
    let work = async {
        match call {
            Call::TerminalAttach(params) => calls::attach(shared, context, params).await,
            Call::TerminalReady(params) => calls::ready(shared, context, params).await,
            Call::TerminalScrollback(params) => calls::scrollback(shared, context, params).await,
            Call::TerminalDetach(params) => calls::detach(shared, context, params).await,
            Call::TerminalFocus(params) => calls::focus(shared, context, params).await,
            Call::FileStat(params) => files::stat(shared, params).await,
            Call::FileLocate(params) => {
                let located = files::locate(shared, params).await?;
                if located.get("rootAdded") == Some(&Value::Bool(true))
                    && let Some(root) = located["file"]["rootId"].as_str().and_then(|root| Id::new(root).ok())
                {
                    crate::git::discover_soon(shared, root);
                }
                Ok(located)
            }
            Call::FileRead(params) => files::read(shared, context, params).await,
            Call::FileArchive(params) => files::archive(shared, params).await,
            Call::FilePreview(params) => crate::previews::preview(shared, context, params).await,
            Call::FileList(params) => {
                let entries = files::list(shared, &params).await?;
                let mut page = page_of(shared, &entries, &PageParams { cursor: params.cursor, limit: params.limit })?;
                // Every page says how many entries the folder holds; a
                // count past `Count` says as many as it can.
                page["total"] = Value::from(u32::try_from(entries.len()).unwrap_or(u32::MAX));
                Ok(page)
            }
            Call::HostListFolders(params) => {
                let folders = crate::files::folders::list(shared, &params).await?;
                let mut page = page_of(shared, &folders, &PageParams { cursor: params.cursor, limit: params.limit })?;
                // As `file.list`'s, every page says how many folders there are.
                page["total"] = Value::from(u32::try_from(folders.len()).unwrap_or(u32::MAX));
                Ok(page)
            }
            Call::FileWatch(params) => files::watch(shared, context, params).await,
            Call::ScopeOpen(params) => files::scope_open(shared, context, params).await,
            Call::ScopeResolve(params) => files::scope_resolve(shared, context, params).await,
            Call::OperationRecovery(params) => files::recovery(shared, context, params).await,
            Call::GitStatus(params) => git::status(shared, params, deadline).await,
            Call::GitDiff(params) => git::diff(shared, context, params, deadline).await,
            Call::GitLog(params) => git::log(shared, params, deadline).await,
            Call::GitWorktrees(params) => git::worktrees(shared, &params, deadline).await,
            Call::SearchNames(params) => {
                let shared = Arc::clone(shared);
                let hits = tokio::task::spawn_blocking(move || crate::search::names(&shared, &params))
                    .await
                    .map_err(|_| RpcError::app(ErrorKind::Io, "The name search stopped"))??;
                Ok(to_value(&hits))
            }
            Call::DaemonSettings(_) => {
                // The first resolution of Git may still be under way.
                let git = crate::git::resolved(shared).await.ok().map(|program| program.info());
                Ok(to_value(&shared.workspace.settings(git)))
            }
            Call::ProfileDetect(_) => {
                // Detection waits for the environment's capture.
                let shared = Arc::clone(shared);
                let detected = tokio::task::spawn_blocking(move || {
                    let clock = Arc::clone(&shared);
                    shared.workspace.detect(&shared.state, || clock.ops.now_ms())
                })
                .await
                .map_err(|_| RpcError::app(ErrorKind::Io, "Detection stopped"))??;
                Ok(to_value(&detected))
            }
            call => query(shared, context, call, &request.id),
        }
    };
    match tokio::time::timeout_at(deadline, work).await {
        Ok(result) => result,
        Err(_) => Err(RpcError::app(ErrorKind::Deadline, "The deadline passed")),
    }
}

fn unsupported(method: &str) -> RpcError {
    RpcError::app(ErrorKind::Unsupported, format!("{method} is not available in this build"))
}

fn query(shared: &Arc<Shared>, context: &Context, call: Call, request: &Id) -> Result<Value, RpcError> {
    let now = shared.ops.now_ms();
    let me = &context.connection_id;
    match call {
        Call::Ping(Nonce { nonce }) => Ok(json!({"nonce": nonce})),
        Call::CredentialList(page) => {
            let rows = shared.credentials.lock().expect("credentials lock").rows();
            page_of(shared, &rows, &page)
        }
        Call::StateSubscribe(Subscribe { kinds, resume }) => {
            Ok(to_value(&shared.state.subscribe(me, context.outlet.clone(), kinds, resume, now)?))
        }
        Call::StatePage(page) => {
            Ok(to_value(&shared.state.page(me, &page.snapshot_id, page.cursor.as_ref(), page.limit, now)?))
        }
        Call::StateReady(ready) => {
            shared.state.ready(me, &ready.subscription_id, ready.sequence.0, request)?;
            Ok(to_value(&Ready { ready: true }))
        }
        Call::StateClose(reference) => {
            Ok(to_value(&Closed { closed: shared.state.close(me, &reference.subscription_id) }))
        }
        Call::ProfileList(page) => page_of(shared, &shared.workspace.profiles(), &page),
        Call::DaemonSettingsFile(_) => super::reload::contents(shared),
        Call::DaemonInspect(_) => Ok(to_value(&inspect(shared))),
        Call::OperationGet(reference) => {
            Ok(to_value(&OperationResult { operation: shared.ops.get(&reference.operation_id) }))
        }
        Call::OperationCancel(reference) => {
            let (requested, operation) = shared.ops.cancel(&reference.operation_id);
            Ok(to_value(&CancelResult { requested, operation }))
        }
        Call::OperationAck(reference) => {
            let acknowledged = shared.ops.ack(&reference.operation_id)?;
            if acknowledged {
                shared.files.recovery.release(&reference.operation_id);
            }
            Ok(to_value(&Acknowledged { acknowledged }))
        }
        Call::FileUnwatch(reference) => Ok(files::unwatch(shared, context, &reference)),
        Call::ScopeClose(reference) => Ok(files::scope_close(shared, context, &reference)),
        Call::UploadOpen(_) if shared.draining.load(Ordering::SeqCst) => {
            Err(RpcError::app(ErrorKind::Draining, "The daemon is draining"))
        }
        Call::UploadOpen(params) => files::upload_open(shared, context, &params),
        Call::GitRefresh(params) => git::refresh(shared, params.repository_id.as_ref()),
        other => Err(unsupported(other.method())),
    }
}

/// `daemon.inspect`. The revision changes with every new session and every
/// admitted operation, so a stop confirmed against it is current.
fn inspect(shared: &Shared) -> Inspect {
    let (revision, sessions) = revision(shared);
    Inspect {
        state: if shared.draining.load(Ordering::SeqCst) { DaemonState::Draining } else { DaemonState::Running },
        revision,
        sessions: u32::try_from(sessions).unwrap_or(u32::MAX),
        operations: u32::try_from(shared.ops.active()).unwrap_or(u32::MAX),
    }
}

/// The inspect revision and the session count. It takes no journal lock, so
/// admission can check it.
fn revision(shared: &Shared) -> (Id, usize) {
    let mut sessions: Vec<Id> = shared.state.rows("session").into_iter().map(|row| row.id).collect();
    sessions.sort();
    let basis = json!({"incarnation": shared.incarnation, "admitted": shared.ops.admitted(), "sessions": sessions});
    let digest = Digest::of(basis.to_string().as_bytes()).hex();
    (Id::new(format!("rv{}", &digest[..16])).expect("hex is an Id"), sessions.len())
}

/// Sessions whose processes run: the ones a stop ends.
fn running_sessions(shared: &Shared) -> Vec<Id> {
    let mut running: Vec<Id> = shared
        .state
        .rows("session")
        .into_iter()
        .filter(|row| matches!(row.value.get("state").and_then(Value::as_str), Some("running" | "ending")))
        .map(|row| row.id)
        .collect();
    running.sort();
    running
}

/// How long a stop waits for confirmed sessions to end on a hangup before
/// it kills them.
const STOP_GRACE: Duration = Duration::from_secs(3);

/// `daemon.stop` and `daemon.retire`. The inspected revision (and for a
/// stop, the confirmed sessions) is compared while no other operation can
/// be admitted, and draining starts as this one is: work admitted before
/// it changed the revision, and work admitted after it sees draining.
async fn lifecycle(shared: &Arc<Shared>, call: Call, received: Instant) -> Result<Value, RpcError> {
    let method = call.method();
    let (operation_id, deadline_ms, expected, confirmed) = match &call {
        Call::DaemonStop(stop) => {
            (&stop.operation_id, stop.deadline_ms, &stop.expected_revision, Some(stop.session_ids.clone()))
        }
        Call::DaemonRetire(retire) => (&retire.operation_id, retire.deadline_ms, &retire.expected_revision, None),
        _ => unreachable!("only daemon.stop and daemon.retire"),
    };
    let check = || {
        let (current, _) = revision(shared);
        if &current != expected {
            return Err(RpcError::app(ErrorKind::Conflict, "The daemon changed since it was inspected")
                .with_details(json!({"revision": current})));
        }
        if let Some(confirmed) = &confirmed {
            let running = running_sessions(shared);
            let known: Vec<Id> = shared.state.rows("session").into_iter().map(|row| row.id).collect();
            if running.iter().any(|id| !confirmed.contains(id)) || confirmed.iter().any(|id| !known.contains(id)) {
                return Err(RpcError::app(ErrorKind::Conflict, "The confirmed sessions are not the running ones")
                    .with_details(json!({"sessionIds": running})));
            }
        }
        Ok(())
    };
    let drain = || shared.draining.store(true, Ordering::SeqCst);
    let begun =
        shared.ops.begin_checked(operation_id, method, &call.params(), (received, deadline_ms), check, drain)?;
    let operation = match begun {
        Begun::Existing(operation) => return Ok(accepted(operation)),
        Begun::Run(operation) => operation,
    };
    if confirmed.is_none() {
        mark_leaving(shared, "retiring");
        let done = shared.ops.run_now(operation, |_| Ok(to_value(&Retired { state: DaemonState::Draining })));
        retire_when_drained(shared);
        crate::log!("retiring: draining sessions and operations");
        return Ok(accepted(done));
    }
    let keep = operation.operation_id.clone();
    let done = shared
        .ops
        .run(operation, |control| async move {
            shared.ops.cancel_others(&keep);
            let running: Vec<Id> = running_sessions(shared);
            if !running.is_empty() {
                control.effects(Disposition::Partial);
            }
            let deadline = received + Duration::from_millis(u64::from(deadline_ms));
            let end = |force: bool| {
                let handles: Vec<_> = running.iter().filter_map(|id| shared.terminals.get(id).ok()).collect();
                async move {
                    let ends = handles.iter().map(|handle| handle.ask(|reply| Msg::End { force, reply }));
                    futures_util::future::join_all(ends).await
                }
            };
            let gentle = (received + STOP_GRACE).min(deadline);
            if tokio::time::timeout_at(gentle, end(false)).await.is_err() {
                let _ = tokio::time::timeout_at(deadline, end(true)).await;
            }
            // Other work was asked to stop; its outcome is recorded first.
            while shared.ops.active() > 1 || !running_sessions(shared).is_empty() {
                if Instant::now() >= deadline {
                    return Err(Failure::Stopped(Stop::Deadline));
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            control.effects(Disposition::Committed);
            Ok(to_value(&Stopped { stopped: true }))
        })
        .await;
    if done.state == OperationState::Succeeded {
        mark_leaving(shared, "stopping");
        crate::log!("stopped by request: confirmed sessions ended");
        shared.exit("stopped");
    }
    Ok(accepted(done))
}

/// Marks the state directory before a daemon that is sure to exit replies,
/// so that a replacement started once the reply is seen waits for this
/// daemon's writer lock instead of refusing.
fn mark_leaving(shared: &Shared, doing: &str) {
    if let Err(error) = crate::daemon::mark_leaving(&shared.workspace.state_dir(), &shared.incarnation) {
        crate::log!("{doing}: {error}; a replacement started now refuses rather than waits");
    }
}

/// A retired daemon exits once no session runs and no operation is active.
fn retire_when_drained(shared: &Arc<Shared>) {
    let weak = Arc::downgrade(shared);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let Some(shared) = weak.upgrade() else { return };
            if shared.terminals.live() == 0 && running_sessions(&shared).is_empty() && shared.ops.active() == 0 {
                crate::log!("retired: every session and operation drained");
                shared.exit("retired");
                return;
            }
        }
    });
}

/// One page of `rows`. The cursor names the next offset and the list it
/// pages, so a list that changed refuses rather than skipping.
pub(crate) fn page_of<T: Serialize + Clone>(shared: &Shared, rows: &[T], page: &PageParams) -> Result<Value, RpcError> {
    let snapshot = Digest::of(serde_json::to_string(&rows).expect("rows serialize").as_bytes()).hex();
    let snapshot_id = Id::new(format!("c{}", &snapshot[..16])).expect("hex is an Id");
    Ok(to_value(&page_in(shared, rows, page, snapshot_id)?))
}

/// The page of `rows` that `page` asks for, in the snapshot `snapshot_id`
/// names: a cursor of another snapshot is `historyLost`.
pub(crate) fn page_in<T: Clone>(
    shared: &Shared,
    rows: &[T],
    page: &PageParams,
    snapshot_id: Id,
) -> Result<Page<T>, RpcError> {
    let start = match &page.cursor {
        None => 0,
        Some(cursor) => cursor
            .as_str()
            .strip_prefix(&format!("{}-", snapshot_id.as_str()))
            .and_then(|offset| offset.parse::<usize>().ok())
            .filter(|&offset| offset <= rows.len())
            .ok_or_else(|| RpcError::app(ErrorKind::HistoryLost, "The list changed; page it again"))?,
    };
    let max = usize::try_from(shared.limits.page_items).unwrap_or(usize::MAX);
    let limit = page.limit.map_or(max, |limit| usize::try_from(limit).unwrap_or(max)).clamp(1, max);
    let end = (start + limit).min(rows.len());
    let next_cursor =
        (end < rows.len()).then(|| Id::new(format!("{}-{end}", snapshot_id.as_str())).expect("a cursor is an Id"));
    let items = rows[start..end].to_vec();
    Ok(Page { items, next_cursor, snapshot_id, total: None })
}

fn accepted(operation: Operation) -> Value {
    to_value(&Accepted { operation })
}

/// Methods that change shared rows: they need a synchronized connection,
/// and all but termination need a daemon that is not draining.
const SHARED: &[&str] = &[
    "root.add",
    "root.remove",
    "project.put",
    "project.remove",
    "session.move",
    "session.metadata",
    "terminal.create",
    "terminal.resume",
    "terminal.rename",
    "terminal.end",
    "terminal.remove",
];

/// Attention changes need a synchronized connection too, and continue
/// while the daemon drains.
const ATTENTION: &[&str] =
    &["attention.markRead", "attention.dismiss", "attention.clear", "attention.dismissAll", "session.report"];

async fn mutate(shared: &Arc<Shared>, context: &Context, call: Call, received: Instant) -> Result<Value, RpcError> {
    let mutation = call.mutation().expect("mutations carry operation fields");
    let method = call.method();
    if (SHARED.contains(&method) || ATTENTION.contains(&method)) && !shared.state.synced(&context.connection_id) {
        return Err(RpcError::app(
            ErrorKind::InvalidState,
            "Synchronize project, root, session and attention state first",
        ));
    }
    // Draining refuses new processes, jobs, saves and metadata changes
    // before admission; termination, reads and attention continue.
    let refused = (SHARED.contains(&method) && method != "terminal.end")
        || call.class() == Class::Job
        || matches!(
            call,
            Call::FileSave(_) | Call::FileMkdir(_) | Call::FileRename(_) | Call::FileCopy(_) | Call::FileDelete(_)
        );
    if refused && shared.draining.load(Ordering::SeqCst) {
        return Err(RpcError::app(ErrorKind::Draining, "The daemon is draining"));
    }
    if matches!(call, Call::DaemonStop(_) | Call::DaemonRetire(_)) {
        return lifecycle(shared, call, received).await;
    }
    // Settings text the daemon would refuse refuses the request itself.
    if let Call::DaemonSaveSettings(params) = &call {
        super::reload::admissible(shared, params)?;
    }
    // A rule that does not compile refuses the request itself.
    if let Call::TerminalCreate(params) = &call {
        crate::attention::compile(params.watch.as_deref().unwrap_or_default()).map_err(RpcError::invalid_params)?;
    }
    if let Call::FileSave(params) = call {
        return Ok(accepted(files::save(shared, context, params, received).await?));
    }
    if let Call::SearchText(params) = call {
        return Ok(accepted(crate::search::text(shared, context, params, received).await?));
    }
    let begun =
        shared.ops.begin(&mutation.operation_id, call.method(), &call.params(), received, mutation.deadline_ms)?;
    let operation = match begun {
        Begun::Existing(operation) => return Ok(accepted(operation)),
        Begun::Run(operation) => operation,
    };
    match call {
        Call::CredentialIssue(params) => Ok(accepted(issue(shared, operation, &params))),
        Call::CredentialRevoke(params) => Ok(accepted(revoke(shared, context, operation, &params))),
        Call::RootAdd(params) => {
            let done = apply(shared, operation, |now| shared.workspace.root_add(&shared.state, &params, now));
            // Discovery under the root starts; the reply does not wait for it.
            if let Some(root) = done.value.as_ref().and_then(|value| value["row"]["id"].as_str())
                && let Ok(root) = Id::new(root)
                && done.state == OperationState::Succeeded
            {
                crate::git::discover_soon(shared, root);
            }
            Ok(accepted(done))
        }
        Call::RootRemove(params) => {
            let done = apply(shared, operation, |now| shared.workspace.root_remove(&shared.state, &params, now));
            if done.state == OperationState::Succeeded {
                shared.git.forget_root(&params.root_id);
                shared.search.forget_root(&params.root_id);
            }
            Ok(accepted(done))
        }
        Call::GitDiscover(params) => Ok(accepted(git::discover_job(shared, operation, params).await)),
        Call::ProjectPut(params) => {
            Ok(accepted(apply(shared, operation, |now| shared.workspace.project_put(&shared.state, &params, now))))
        }
        Call::ProjectRemove(params) => Ok(accepted(calls::project_remove(shared, operation, params).await)),
        Call::SessionMove(params) => {
            Ok(accepted(apply(shared, operation, |now| shared.workspace.session_move(&shared.state, &params, now))))
        }
        Call::SessionMetadata(params) => {
            Ok(accepted(apply(shared, operation, |now| shared.workspace.session_metadata(&shared.state, &params, now))))
        }
        Call::TerminalCreate(params) => Ok(accepted(calls::create(shared, operation, params).await)),
        Call::TerminalResume(params) => Ok(accepted(calls::resume(shared, operation, params).await)),
        Call::TerminalRename(params) => Ok(accepted(calls::rename(shared, operation, &params))),
        Call::TerminalClear(params) => Ok(accepted(calls::clear(shared, operation, params).await)),
        Call::TerminalEnd(params) => Ok(accepted(calls::end(shared, operation, params).await)),
        Call::TerminalRemove(params) => Ok(accepted(calls::remove(shared, operation, &params))),
        Call::TerminalTakeControl(params) => {
            Ok(accepted(calls::take_control(shared, context, operation, params).await))
        }
        Call::TerminalResize(params) => Ok(accepted(calls::resize(shared, context, operation, params).await)),
        Call::TerminalRelease(params) => Ok(accepted(calls::release(shared, context, operation, params).await)),
        Call::AttentionMarkRead(params) => {
            Ok(accepted(calls::attention(shared, operation, params, Action::MarkRead).await))
        }
        Call::AttentionDismiss(params) => {
            Ok(accepted(calls::attention(shared, operation, params, Action::Dismiss).await))
        }
        Call::AttentionClear(params) => Ok(accepted(calls::attention(shared, operation, params, Action::Clear).await)),
        Call::AttentionDismissAll(params) => Ok(accepted(calls::dismiss_all(shared, operation, params).await)),
        Call::SessionReport(params) => Ok(accepted(calls::report(shared, operation, params).await)),
        Call::FileMkdir(params) => Ok(accepted(files::mkdir(shared, operation, params).await)),
        Call::FileRename(params) => Ok(accepted(files::rename(shared, operation, params).await)),
        Call::FileCopy(params) => Ok(accepted(files::copy(shared, operation, params).await)),
        Call::FileDelete(params) => Ok(accepted(files::delete(shared, operation, params).await)),
        Call::DaemonSaveSettings(params) => Ok(accepted(super::reload::save(shared, operation, &params))),
        Call::HostOpen(params) => Ok(accepted(crate::opener::open(shared, operation, params).await)),
        other => {
            let error = unsupported(other.method());
            Ok(accepted(shared.ops.run_now(operation, |_| Err(Failure::Error(error)))))
        }
    }
}

/// Runs a workspace change as an admitted operation.
fn apply(shared: &Shared, operation: Operation, work: impl FnOnce(u64) -> Result<Value, RpcError>) -> Operation {
    shared.ops.run_now(operation, |_| work(shared.ops.now_ms()).map_err(Failure::Error))
}

/// Issues a token. The credential ID is recorded before the store write, so
/// an interrupted issue still names the credential to revoke. The secret is
/// in this response only; the record keeps `secretUnavailable`.
fn issue(shared: &Shared, operation: Operation, params: &CredentialIssue) -> Operation {
    if shared.draining.load(Ordering::SeqCst) {
        let error = RpcError::app(ErrorKind::Draining, "The daemon is draining");
        return shared.ops.run_now(operation, |_| Err(Failure::Error(error)));
    }
    let credential_id = new_id();
    let created_at = shared.now();
    let recorded = IssuedCredential {
        credential_id: credential_id.clone(),
        secret: None,
        created_at: created_at.clone(),
        secret_unavailable: Some(true),
    };
    let operation = shared.ops.evidence(&operation, to_value(&recorded));
    let mut secret = None;
    let mut done = shared.ops.run_now(operation, |_| {
        let mut store = shared.credentials.lock().expect("credentials lock");
        match store.issue(
            credential_id.clone(),
            &params.label,
            CredentialSource::Issued,
            created_at.clone(),
            random32(),
        ) {
            Ok(issued) => {
                secret = Some(issued);
                Ok(to_value(&recorded))
            }
            Err(error) if error.kind() == std::io::ErrorKind::QuotaExceeded => Err(Failure::Error(
                RpcError::app(ErrorKind::Limit, "The credential store is full")
                    .with_details(json!({"resource": "credentials", "limit": shared.limits.credentials})),
            )),
            Err(error) => Err(Failure::Error(RpcError::app(ErrorKind::Io, error.to_string()))),
        }
    });
    if done.state == OperationState::Succeeded
        && let Some(secret) = secret
    {
        let delivered = IssuedCredential { secret: Some(secret), secret_unavailable: None, ..recorded };
        done.value = Some(to_value(&delivered));
    }
    done
}

/// Revokes exactly one token and closes its connections, this one included
/// when it revoked its own token.
fn revoke(shared: &Shared, context: &Context, operation: Operation, params: &CredentialRevoke) -> Operation {
    let done = shared.ops.run_now(operation, |_| {
        let mut store = shared.credentials.lock().expect("credentials lock");
        match store.revoke(&params.credential_id) {
            Ok(Some(())) => Ok(to_value(&Revoked { revoked: params.credential_id.clone() })),
            Ok(None) => Err(Failure::Error(RpcError::app(ErrorKind::NotFound, "No such credential"))),
            Err(error) => Err(Failure::Error(RpcError::app(ErrorKind::Io, error.to_string()))),
        }
    });
    if done.state == OperationState::Succeeded {
        crate::log!(
            "connection {} revoked credential {}",
            context.connection_id.as_str(),
            params.credential_id.as_str()
        );
        shared.close_revoked(Some(&context.connection_id));
    }
    done
}
