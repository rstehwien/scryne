//! Connection workers: one task per connection profile. Each connects,
//! synchronizes every row kind, follows the journal, reads changed files
//! when a repository's counts move, and reconnects with backoff after a
//! loss. It reports [`Update`]s over a channel and never touches the
//! terminal, so the render loop never waits on a daemon.
//!
//! A local route's first attempt, and each Reconnect, starts the daemon
//! when none answers (for a dialer that [`Dialer::starts`], as `scry
//! tui`'s do), as `scry login` does, and says so
//! ([`Update::Started`]); a retry after the backoff does not, so a
//! `scry daemon stop` or `retire` is never undone by an open `scry tui`
//! (022 questions 03, 3). A remote route never starts one. A refusal (a
//! token the daemon does not accept, another workspace, a protocol
//! mismatch) is retried only when the user asks; an unreachable or lost
//! daemon is retried after the backoff.
//!
//! An SSH route's bridge runs `ssh` in `BatchMode`, so nothing asks over
//! the screen. When `ssh` fails for want of an answer, the workspace says
//! so and waits; Reconnect then hands `ssh` the terminal
//! ([`Command::ReconnectAsking`]) while `scry tui` is suspended.
//!
//! Detect profiles (`profile.detect`) is told once the journal's rows for
//! what appeared are applied, so the status line can name them.
//!
//! Each worker's messages carry its generation: a workspace shown again
//! gets a new worker with the next one, and the model drops what the old
//! worker still says.

use std::collections::BTreeMap;
use std::time::Duration;

use scryne_client::backoff::Backoff;
use scryne_client::connection::{Config, Lost};
use scryne_client::sync::{Applied, View};
use scryne_protocol::events::DaemonEvent;
use scryne_protocol::methods::{Detected, GitStatusItem, Ready, RowsPage, Settings, Subscribed};
use scryne_protocol::rows::KINDS;
use scryne_protocol::types::{Id, Page, Row, VERSION};
use scryned::paths::Paths;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;

pub use super::attachments::{Command, Create};
use super::attachments::{Ended, Reporter, Terminals};
use super::fetch::Fetched;
use super::fetch::Files;
use super::model::{ChangedFile, Changes, DaemonInfo, DaemonSettings, Link, Message, Update, display};
use super::save::Saves;
use crate::native::{Endpoint, OpenError, Session, Woke, describe};
use crate::profiles::{Profile, Route};
use crate::{route, run};

/// Everything a worker needs to reach one workspace; file operations
/// open sessions of their own with it too.
#[derive(Clone)]
pub struct Dialer {
    pub name: String,
    pub profile: Profile,
    /// The session configuration with its token, or why there is none.
    pub config: Result<Config, String>,
    /// The daemon directories the local route reads its descriptor from.
    pub daemon: Paths,
    /// The client state directory whose pending-operation store records
    /// saves; `None` keeps the records in memory, so an outcome left
    /// unknown does not survive a restart.
    pub pending: Option<std::path::PathBuf>,
    /// The local route's first attempt and Reconnect start the daemon when
    /// none answers, as `scry tui`'s do; a remote route ignores it.
    pub starts: bool,
}

/// The most changed files read for one repository.
pub const CHANGED_FILES: usize = 1000;
/// How long a worker waits for the daemon between checks of its channel.
const IDLE: Duration = Duration::from_secs(5);
/// How long a connection may take while `ssh` asks in the terminal: as
/// long as someone may take to type a password.
const ASKING: Duration = Duration::from_secs(300);

/// Starts the worker of `generation` for the workspace at `index`;
/// dropping the returned sender ends it.
pub fn spawn(
    index: usize,
    generation: u64,
    dialer: Dialer,
    updates: UnboundedSender<Message>,
) -> UnboundedSender<Command> {
    let (commands, received) = unbounded_channel();
    let saves = Saves::new(dialer.pending.as_deref());
    tokio::spawn(work(Worker { index, generation, dialer, updates, commands: received, saves }));
    commands
}

struct Worker {
    index: usize,
    /// Which of the workspace's workers this is ([`Message::generation`]).
    generation: u64,
    dialer: Dialer,
    updates: UnboundedSender<Message>,
    commands: UnboundedReceiver<Command>,
    saves: Saves,
}

impl Worker {
    /// Reports an update; `false` once the TUI has gone.
    fn send(&self, update: Update) -> bool {
        self.updates.send(Message { workspace: self.index, generation: self.generation, update }).is_ok()
    }
}

fn random() -> u32 {
    let bytes = scryned::server::random32();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

async fn work(mut worker: Worker) {
    let base = Instant::now();
    let elapsed = || u64::try_from(base.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut backoff = Backoff::default();
    let mut view = View::new(KINDS);
    let mut asking = false;
    // The first attempt and each Reconnect may start a local daemon.
    let mut start = true;
    loop {
        if !worker.send(Update::Link(Link::Connecting)) {
            return;
        }
        let wait = match attempt(&mut worker, &mut view, &mut backoff, &elapsed, asking, start).await {
            Ended::Quit => return,
            Ended::Refused(reason) => {
                worker.send(Update::Link(Link::Refused(reason)));
                None
            }
            Ended::Asks(said) => {
                worker.send(Update::Link(Link::Asks(said)));
                None
            }
            Ended::Incompatible { client, server } => {
                worker.send(Update::Link(Link::Incompatible { client, server }));
                None
            }
            Ended::Lost(reason) => {
                view.resync();
                let delay = Duration::from_millis(backoff.failed(elapsed(), random()));
                worker.send(Update::Link(Link::Disconnected { reason, retry: Some(delay) }));
                Some(delay)
            }
        };
        let woke = match wait {
            Some(delay) => tokio::time::timeout(delay, worker.commands.recv()).await,
            None => Ok(worker.commands.recv().await),
        };
        asking = matches!(woke, Ok(Some(Command::ReconnectAsking)));
        start = matches!(woke, Ok(Some(Command::Reconnect | Command::ReconnectAsking)));
        match woke {
            Ok(None) => return,
            // Nothing is connected to revoke on; the TUI says so.
            Ok(Some(Command::Revoke(_))) => {
                let why = "the workspace is not connected, so nothing was revoked or deleted";
                if !worker.send(Update::Revoked(Err(why.into()))) {
                    return;
                }
            }
            _ => {}
        }
    }
}

/// Where the profile's daemon is, and whether a daemon was started to
/// find it. The local route reads the descriptor of the daemon directories
/// it was given each time and checks its workspace before anything is
/// sent; with `start`, it starts the daemon when none answers, as
/// `scry login` does. A remote route never starts one. An SSH route's
/// `ssh` runs in `BatchMode` unless `asking`.
async fn endpoint(dialer: &Dialer, asking: bool, start: bool) -> Result<(Endpoint, bool), Ended> {
    let reason = |error: run::Error| match error {
        run::Error::Failed(message) | run::Error::Usage(message) | run::Error::Unknown { message, .. } => message,
    };
    let profile = &dialer.profile;
    if profile.route != Route::Local {
        return route::endpoint(&profile.route, profile.trust.as_ref(), false, !asking)
            .map(|endpoint| (endpoint, false))
            .map_err(|error| Ended::Refused(reason(error)));
    }
    let paths = dialer.daemon.clone();
    let start = start && dialer.starts;
    let (found, started) = tokio::task::spawn_blocking(move || run::local_started(&paths, start))
        .await
        .map_err(|error| Ended::Lost(error.to_string()))?
        .map_err(|error| Ended::Lost(reason(error)))?;
    let descriptor = found.map_err(|server| Ended::Incompatible { client: VERSION, server })?;
    if descriptor.workspace_id != profile.workspace_id {
        return Err(Ended::Refused(format!(
            "the local daemon serves workspace {}, not {}; nothing was sent",
            descriptor.workspace_id.as_str(),
            profile.workspace_id.as_str()
        )));
    }
    Ok((Endpoint::pinned(&descriptor.url, descriptor.spki_sha256), started))
}

/// A session to the dialer's daemon with `config`, or how the attempt
/// ended; it never starts a daemon. An SSH route's `ssh` runs in
/// `BatchMode` unless `asking`, when `scry tui` has handed it the
/// terminal; a `BatchMode` failure that an answer would avoid is
/// [`Ended::Asks`] with what `ssh` said.
pub(super) async fn open(dialer: &Dialer, config: Config, asking: bool) -> Result<Session, Ended> {
    let (endpoint, _) = endpoint(dialer, asking, false).await?;
    session(dialer, &endpoint, config, asking).await
}

/// A session at `endpoint`, as [`open`] makes it.
async fn session(dialer: &Dialer, endpoint: &Endpoint, config: Config, asking: bool) -> Result<Session, Ended> {
    let opened = if asking {
        Session::open_within(endpoint, config, ASKING).await
    } else {
        Session::open(endpoint, config).await
    };
    let ssh = matches!(dialer.profile.route, Route::Ssh { .. });
    opened.map_err(|error| match error {
        OpenError::Lost(Lost::Incompatible { client, server }) => Ended::Incompatible { client, server },
        OpenError::Lost(lost @ (Lost::Refused(_) | Lost::WrongWorkspace(_) | Lost::Protocol(_))) => {
            Ended::Refused(describe(&lost))
        }
        error @ OpenError::Url(_) => Ended::Refused(error.to_string()),
        OpenError::Helper { code, said, .. } if ssh && !asking && route::asks(code, &said) => Ended::Asks(said),
        error => Ended::Lost(error.to_string()),
    })
}

async fn attempt(
    worker: &mut Worker,
    view: &mut View,
    backoff: &mut Backoff,
    elapsed: &impl Fn() -> u64,
    asking: bool,
    start: bool,
) -> Ended {
    let config = match &worker.dialer.config {
        Ok(config) => config.clone(),
        Err(why) => return Ended::Refused(why.clone()),
    };
    let endpoint = match endpoint(&worker.dialer, asking, start).await {
        Ok((endpoint, started)) => {
            if started && !worker.send(Update::Started) {
                return Ended::Quit;
            }
            endpoint
        }
        Err(ended) => return ended,
    };
    let mut session = match session(&worker.dialer, &endpoint, config, asking).await {
        Ok(session) => session,
        Err(ended) => return ended,
    };
    let settings = match settings_of(&mut session, true).await {
        Ok(settings) => settings,
        Err(ended) => return ended,
    };
    let initialized = session.initialized();
    let platform = serde_json::to_value(initialized.platform).ok().and_then(|value| value.as_str().map(str::to_string));
    let info = DaemonInfo {
        version: initialized.daemon_version.clone(),
        protocol: initialized.version,
        platform: platform.unwrap_or_default(),
        workspace_id: initialized.workspace_id.clone(),
        connection_id: initialized.connection_id.clone(),
        credential_id: initialized.credential_id.clone(),
        git: settings.git.clone(),
    };
    if !worker.send(Update::Daemon(info)) || !worker.send(Update::Settings(Box::new(settings))) {
        return Ended::Quit;
    }
    // Earlier saves are looked up before anything else; none is replayed.
    let out = Reporter { index: worker.index, generation: worker.generation, updates: &worker.updates };
    if let Err(ended) = worker.saves.settle(&out, &mut session).await {
        return ended;
    }
    let ended = follow(worker, &mut session, view, backoff, elapsed).await;
    if matches!(ended, Ended::Quit) {
        session.close().await;
    }
    ended
}

/// What `daemon.settings` says: the Git program the daemon runs, the
/// settings file's error and what waits for a restart; nothing when the
/// reply says nothing readable. With `file`, the settings file's path too,
/// from `daemon.settingsFile`, which a daemon with no settings file
/// refuses.
async fn settings_of(session: &mut Session, file: bool) -> Result<DaemonSettings, Ended> {
    let lost = |lost| Ended::Lost(describe(&lost));
    let mut settings = match session.call("daemon.settings", json!({})).await.map_err(lost)? {
        Ok(value) => serde_json::from_value::<Settings>(value).map_or_else(
            |_| DaemonSettings::default(),
            |settings| DaemonSettings {
                git: settings.git,
                error: settings.error,
                pending_restart: settings.pending_restart,
                file: None,
            },
        ),
        Err(_) => DaemonSettings::default(),
    };
    if file && let Ok(value) = session.call(scryne_client::settings::READ, json!({})).await.map_err(lost)? {
        settings.file = scryne_client::settings::file(value).ok().map(|file| file.path);
    }
    Ok(settings)
}

/// Reads the daemon's settings file for the document read `request`, as
/// a file read reports: its text as a version a document's base holds, or
/// the digest the TUI has. A missing file reads as the daemon's commented
/// example with no revision.
async fn read_settings(
    out: &Reporter<'_>,
    session: &mut Session,
    request: u64,
    known: Option<scryne_protocol::types::Digest>,
) -> Result<(), Ended> {
    let workspace = session.initialized().workspace_id.clone();
    let outcome = match session.call(scryne_client::settings::READ, json!({})).await {
        Ok(Ok(value)) => scryne_client::settings::file(value).map(|file| {
            let version = super::document::settings_version(&workspace, file.revision.as_ref(), file.text.as_bytes());
            if known == Some(version.sha256) {
                Fetched::Same(version)
            } else {
                Fetched::Bytes(version, file.text.into_bytes())
            }
        }),
        Ok(Err(error)) => Err(error.message),
        Err(lost) => return Err(Ended::Lost(describe(&lost))),
    };
    out.send(Update::Read { request, outcome })
}

async fn query<T: DeserializeOwned>(session: &mut Session, method: &str, params: Value) -> Result<T, Ended> {
    match session.call(method, params).await {
        Ok(Ok(value)) => serde_json::from_value(value)
            .map_err(|error| Ended::Lost(format!("an unreadable reply to {method}: {error}"))),
        Ok(Err(error)) => Err(Ended::Lost(format!("{method}: {}", error.message))),
        Err(lost) => Err(Ended::Lost(describe(&lost))),
    }
}

/// Subscribes to every kind: a snapshot, every page, ready.
async fn sync(session: &mut Session, view: &mut View) -> Result<(), Ended> {
    let incarnation = session.initialized().incarnation.clone();
    let subscribed: Subscribed = query(session, "state.subscribe", view.subscribe_params(&incarnation)).await?;
    let sequence = if let Some(sequence) = view.subscribed(&incarnation, &subscribed) {
        sequence
    } else {
        let mut cursor: Option<Id> = None;
        loop {
            let mut params = json!({"snapshotId": subscribed.snapshot_id, "limit": 200});
            if let Some(cursor) = &cursor {
                params["cursor"] = json!(cursor);
            }
            let page: RowsPage = query(session, "state.page", params).await?;
            match view.page(page) {
                Ok(Some(next)) => cursor = Some(next),
                Ok(None) => return Err(Ended::Lost("a snapshot page without a cursor".into())),
                Err(sequence) => break sequence,
            }
        }
    };
    let params =
        json!({"subscriptionId": subscribed.subscription_id, "sequence": scryne_protocol::types::U64(sequence)});
    let _: Ready = query(session, "state.ready", params).await?;
    view.ready(sequence);
    Ok(())
}

/// What a repository row says that changes its file list.
fn fingerprint(row: &Row) -> Value {
    json!([row.value.get("counts"), row.value.get("head"), row.value.get("operation")])
}

/// A repository's changed files, one per path, up to [`CHANGED_FILES`].
async fn changed_files(session: &mut Session, repository: &Id) -> Result<Option<Changes>, Ended> {
    let mut changes = Changes::default();
    let mut cursor: Option<Id> = None;
    loop {
        let mut params = json!({"repositoryId": repository, "limit": 200});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page: Page<GitStatusItem> = match session.call("git.status", params).await {
            Ok(Ok(value)) => match serde_json::from_value(value) {
                Ok(page) => page,
                Err(_) => return Ok(None),
            },
            // The repository changed between pages or went away: unknown.
            Ok(Err(_)) => return Ok(None),
            Err(lost) => return Err(Ended::Lost(describe(&lost))),
        };
        for item in page.items {
            let status = serde_json::to_value(item.status).ok().and_then(|value| value.as_str().map(str::to_string));
            changes.files.push(ChangedFile {
                path: display(&item.path),
                status: status.unwrap_or_default(),
                staged: item.staged,
                unstaged: item.unstaged,
            });
        }
        if changes.files.len() >= CHANGED_FILES {
            changes.files.truncate(CHANGED_FILES);
            changes.truncated = true;
            break;
        }
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    changes.files.sort_by(|a, b| a.path.cmp(&b.path));
    changes.files.dedup_by(|a, b| a.path == b.path);
    Ok(Some(changes))
}

/// Reads the changed files of every repository whose row moved since the
/// last read.
async fn refresh(
    worker: &Worker,
    session: &mut Session,
    view: &View,
    read: &mut BTreeMap<Id, Value>,
) -> Result<(), Ended> {
    let repositories: Vec<Row> = view.rows().filter(|row| row.kind == "repository").cloned().collect();
    read.retain(|id, _| repositories.iter().any(|row| &row.id == id));
    for row in repositories {
        let print = fingerprint(&row);
        if read.get(&row.id) == Some(&print) {
            continue;
        }
        let changes = changed_files(session, &row.id).await?;
        if changes.is_some() {
            read.insert(row.id.clone(), print);
        } else {
            read.remove(&row.id);
        }
        if !worker.send(Update::Repository { id: row.id.clone(), changes }) {
            return Err(Ended::Quit);
        }
    }
    Ok(())
}

/// Revokes this connection's own token. The daemon replies, then closes
/// the connection; the worker then stops rather than reconnect with a
/// token it no longer accepts.
async fn revoke(out: &Reporter<'_>, session: &mut Session, credential: &Id) -> Result<(), Ended> {
    let params = json!({"credentialId": credential});
    match super::attachments::mutate(session, "credential.revoke", params).await {
        Ok(Ok(_)) => {
            out.send(Update::Revoked(Ok(())))?;
            Err(Ended::Quit)
        }
        Ok(Err(why)) => out.send(Update::Revoked(Err(why))),
        // The connection went before the reply: whether it was revoked is
        // not known, and the next connection tells.
        Err(ended) => {
            out.send(Update::Revoked(Err("the connection went before the daemon replied; try again".into())))?;
            Err(ended)
        }
    }
}

/// A Detect profiles the daemon answered: the profiles that appeared, by
/// ID, and the names of those that went.
struct Detecting {
    appeared: Vec<Id>,
    went: Vec<String>,
    /// When the daemon answered: the rows that appeared are waited for
    /// until [`DETECT_ROWS`] after it.
    answered: std::time::Instant,
}

/// How long a Detect profiles' answer waits for the events that put the
/// rows that appeared, which can come after the reply, before it names
/// any not yet seen by ID.
const DETECT_ROWS: Duration = Duration::from_secs(5);

impl Detecting {
    /// Whether every row that appeared is in `view`, or waiting for them
    /// is over.
    fn ready(&self, view: &View) -> bool {
        self.answered.elapsed() >= DETECT_ROWS || self.appeared.iter().all(|id| view.get("profile", id).is_some())
    }

    /// What it found, named by `view` once the events that put the rows
    /// that appeared are applied.
    fn found(self, view: &View) -> super::sessions::Found {
        let appeared = self.appeared.iter().map(|id| profile_name(view, id)).collect();
        super::sessions::Found { appeared, went: self.went }
    }
}

/// A profile's name in `view`, or its ID when it has none there.
fn profile_name(view: &View, id: &Id) -> String {
    view.get("profile", id)
        .and_then(|row| row.value.get("name"))
        .and_then(Value::as_str)
        .map_or_else(|| id.as_str().to_string(), str::to_string)
}

/// Detect profiles (`profile.detect`). The daemon puts and removes the
/// rows through the journal before it replies, in events not yet applied
/// to `view`, which may reach this client after the reply: the rows that
/// went are named now, those that appeared once the events are
/// ([`Detecting::found`]). A refusal is told at once.
async fn detect(out: &Reporter<'_>, session: &mut Session, view: &View) -> Result<Option<Detecting>, Ended> {
    let failed = |why: String| out.send(Update::Detected(Err(why)));
    match session.call("profile.detect", json!({})).await {
        Ok(Ok(value)) => match serde_json::from_value::<Detected>(value) {
            Ok(detected) => {
                let went = detected.removed.iter().map(|id| profile_name(view, id)).collect();
                Ok(Some(Detecting { appeared: detected.added, went, answered: std::time::Instant::now() }))
            }
            Err(error) => failed(format!("an unreadable reply: {error}")).map(|()| None),
        },
        Ok(Err(error)) => failed(error.message).map(|()| None),
        Err(lost) => {
            let why = describe(&lost);
            failed(format!("the connection was lost ({why}); try again once it is back"))?;
            Err(Ended::Lost(why))
        }
    }
}

async fn follow(
    worker: &mut Worker,
    session: &mut Session,
    view: &mut View,
    backoff: &mut Backoff,
    elapsed: &impl Fn() -> u64,
) -> Ended {
    match follow_terminals(worker, session, view, backoff, elapsed).await {
        Ok(never) => match never {},
        Err(ended) => ended,
    }
}

/// Follows the journal and carries the terminals' frames, events and
/// commands; returns only how the attempt ended.
async fn follow_terminals(
    worker: &mut Worker,
    session: &mut Session,
    view: &mut View,
    backoff: &mut Backoff,
    elapsed: &impl Fn() -> u64,
) -> Result<std::convert::Infallible, Ended> {
    let mut read: BTreeMap<Id, Value> = BTreeMap::new();
    let mut terminals = Terminals::default();
    let mut files = Files::default();
    // A Detect profiles answered, told once its rows' events are applied.
    let mut detecting: Option<Detecting> = None;
    'subscription: loop {
        sync(session, view).await?;
        backoff.ready(elapsed());
        if !worker.send(Update::Snapshot(view.rows().cloned().collect())) || !worker.send(Update::Link(Link::Connected))
        {
            return Err(Ended::Quit);
        }
        if let Some(detecting) = detecting.take()
            && !worker.send(Update::Detected(Ok(detecting.found(view))))
        {
            return Err(Ended::Quit);
        }
        read.clear();
        refresh(worker, session, view, &mut read).await?;
        loop {
            let woke = session.wait(&mut worker.commands, IDLE).await.map_err(|lost| Ended::Lost(describe(&lost)))?;
            let out = Reporter { index: worker.index, generation: worker.generation, updates: &worker.updates };
            match woke {
                Woke::Other(None) => return Err(Ended::Quit),
                Woke::Other(Some(Command::Files(command))) => files.command(&out, session, command).await?,
                Woke::Other(Some(Command::Save(request))) => worker.saves.save(&out, session, request).await?,
                Woke::Other(Some(Command::Lookup { operation, sent_ms, settings })) => {
                    worker.saves.lookup(&out, session, operation, sent_ms, settings).await?;
                }
                Woke::Other(Some(Command::ReadSettings { request, known })) => {
                    read_settings(&out, session, request, known).await?;
                }
                Woke::Other(Some(Command::SaveSettings(request))) => {
                    worker.saves.save_settings(&out, session, request).await?;
                }
                Woke::Other(Some(Command::Revoke(credential))) => revoke(&out, session, &credential).await?,
                Woke::Other(Some(Command::DetectProfiles)) => detecting = detect(&out, session, view).await?,
                Woke::Other(Some(command)) => terminals.command(&out, session, view, command).await?,
                Woke::Daemon => {}
            }
            let mut repositories = false;
            // Calls made here can keep more frames and events; take them all
            // before waiting again.
            while !session.frames.is_empty() || !session.events.is_empty() {
                terminals.frames(&out, session).await?;
                while let Some(event) = session.events.pop_front() {
                    match event {
                        DaemonEvent::State(state) => match view.event(&state) {
                            Applied::Applied => {
                                repositories |= state.changes.iter().any(|change| change.kind == "repository");
                                out.send(Update::Changes(state.changes))?;
                            }
                            Applied::Ignored => {}
                            Applied::Gap => {
                                out.send(Update::Stale)?;
                                continue 'subscription;
                            }
                        },
                        DaemonEvent::File(event) => files.event(&out, &event)?,
                        DaemonEvent::SettingsChanged(_) => {
                            out.send(Update::Settings(Box::new(settings_of(session, false).await?)))?;
                        }
                        DaemonEvent::ResyncRequired(resync) if files.owns(&resync.subscription_id) => {
                            files.resync(&out, session, &resync.subscription_id, resync.reason).await?;
                        }
                        DaemonEvent::ResyncRequired(_) => {
                            view.resync();
                            out.send(Update::Stale)?;
                            continue 'subscription;
                        }
                        other => terminals.event(&out, session, other).await?,
                    }
                }
            }
            terminals.flush(session).await?;
            if let Some(detecting) = detecting.take_if(|detecting| detecting.ready(view)) {
                out.send(Update::Detected(Ok(detecting.found(view))))?;
            }
            if repositories {
                refresh(worker, session, view, &mut read).await?;
            }
        }
    }
}
