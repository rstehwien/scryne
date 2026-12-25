//! Terminal sessions (protocol "Terminals"). Each session is a task that
//! owns its emulator, its PTY and its attachments; requests reach it as
//! messages. Exited sessions keep their final screen for attach until the
//! exit history limits evict it.

pub mod calls;
mod launch;
pub mod session;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::Id;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

pub use launch::{Plan, Request, Typed, plan};
pub use session::{Conn, Msg};

use crate::platform;
use crate::server::Shared;

/// A session task's mailbox.
#[derive(Clone)]
pub struct Handle(mpsc::UnboundedSender<Msg>);

impl Handle {
    /// Sends a message; false when the session task is gone.
    pub fn send(&self, msg: Msg) -> bool {
        self.0.send(msg).is_ok()
    }

    /// Sends a request and waits for its answer.
    pub async fn ask<T>(&self, make: impl FnOnce(oneshot::Sender<Result<T, RpcError>>) -> Msg) -> Result<T, RpcError> {
        let (reply, answer) = oneshot::channel();
        if !self.send(make(reply)) {
            return Err(gone());
        }
        answer.await.unwrap_or_else(|_| Err(gone()))
    }
}

fn gone() -> RpcError {
    RpcError::app(ErrorKind::NotFound, "No such session")
}

/// An exited session's retained final screen, for eviction.
struct Retained {
    ended_ms: u64,
    /// Exit order, for exits within the same millisecond.
    order: u64,
    bytes: u64,
}

pub struct Terminals {
    spawner: Arc<dyn platform::Terminals>,
    sessions: Mutex<HashMap<Id, Handle>>,
    retained: Mutex<HashMap<Id, Retained>>,
    exits: std::sync::atomic::AtomicU64,
    /// Where exited sessions' final screens are kept.
    pub dir: PathBuf,
}

impl Terminals {
    pub fn new(spawner: Arc<dyn platform::Terminals>, dir: PathBuf) -> Self {
        Self {
            spawner,
            sessions: Mutex::new(HashMap::new()),
            retained: Mutex::new(HashMap::new()),
            exits: std::sync::atomic::AtomicU64::new(0),
            dir,
        }
    }

    pub fn spawner(&self) -> Arc<dyn platform::Terminals> {
        Arc::clone(&self.spawner)
    }

    pub fn get(&self, id: &Id) -> Result<Handle, RpcError> {
        self.sessions.lock().expect("sessions lock").get(id).cloned().ok_or_else(gone)
    }

    /// Sessions with a task: live ones and exited ones with a final screen.
    pub fn count(&self) -> usize {
        self.sessions.lock().expect("sessions lock").len()
    }

    /// Live sessions, for the `sessions` limit.
    pub fn live(&self) -> usize {
        let retained = self.retained.lock().expect("retained lock").len();
        self.count().saturating_sub(retained)
    }

    pub(crate) fn insert(&self, id: Id, handle: Handle) {
        self.sessions.lock().expect("sessions lock").insert(id, handle);
    }

    pub(crate) fn forget(&self, id: &Id) {
        self.sessions.lock().expect("sessions lock").remove(id);
        self.retained.lock().expect("retained lock").remove(id);
    }

    /// Every session hears that a connection ended.
    pub fn disconnect(&self, connection: &Id) {
        for handle in self.sessions.lock().expect("sessions lock").values() {
            handle.send(Msg::Disconnect(connection.clone()));
        }
    }

    /// Ends every live session at once, as the daemon stops.
    pub fn end_all(&self) {
        for handle in self.sessions.lock().expect("sessions lock").values() {
            handle.send(Msg::Shutdown);
        }
    }

    /// [`Self::end_all`], waiting until each session has killed its
    /// programs, or `limit`: a daemon that exits before then leaves those
    /// that ignore the hangup of their closing terminal running.
    pub async fn ended(&self, limit: std::time::Duration) {
        let sessions: Vec<Handle> = self.sessions.lock().expect("sessions lock").values().cloned().collect();
        self.end_all();
        let closed = futures_util::future::join_all(sessions.iter().map(|handle| handle.0.closed()));
        let _ = tokio::time::timeout(limit, closed).await;
    }

    pub fn history_file(&self, id: &Id) -> PathBuf {
        self.dir.join(format!("{}.screen", id.as_str()))
    }

    /// Records an exited session's final screen and evicts the oldest
    /// retained screens beyond the exit history limits. Returns the evicted
    /// sessions so their rows can say `history: unavailable`.
    pub(crate) fn retain(&self, id: &Id, ended_ms: u64, bytes: u64, shared: &Shared) -> Vec<Id> {
        let mut retained = self.retained.lock().expect("retained lock");
        let order = self.exits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        retained.insert(id.clone(), Retained { ended_ms, order, bytes });
        Self::evict(&mut retained, shared.ops.now_ms(), &shared.limits)
    }

    /// Evicts by age and size; called on each exit and periodically.
    pub fn sweep(&self, shared: &Shared) -> Vec<Id> {
        let mut retained = self.retained.lock().expect("retained lock");
        Self::evict(&mut retained, shared.ops.now_ms(), &shared.limits)
    }

    fn evict(retained: &mut HashMap<Id, Retained>, now_ms: u64, limits: &scryne_protocol::Limits) -> Vec<Id> {
        let mut oldest: Vec<(u64, u64, Id, u64)> =
            retained.iter().map(|(id, kept)| (kept.ended_ms, kept.order, id.clone(), kept.bytes)).collect();
        oldest.sort();
        let mut total: u64 = oldest.iter().map(|(_, _, _, bytes)| bytes).sum();
        let mut evicted = Vec::new();
        for (ended_ms, _, id, bytes) in oldest {
            let old = now_ms.saturating_sub(ended_ms) > u64::from(limits.exit_history_ms);
            if old || total > u64::from(limits.exit_history_bytes) {
                total -= bytes;
                retained.remove(&id);
                evicted.push(id);
            }
        }
        evicted
    }
}

/// Marks evicted sessions' rows and tells their tasks to drop the screen.
pub fn evicted(shared: &Arc<Shared>, ids: Vec<Id>) {
    for id in ids {
        let _ = std::fs::remove_file(shared.terminals.history_file(&id));
        if let Ok(handle) = shared.terminals.get(&id) {
            handle.send(Msg::Evicted);
        }
        let _ = shared.workspace.session_update(&shared.state, &id, shared.ops.now_ms(), |value| {
            value.insert("history".into(), json!("unavailable"));
        });
    }
}

/// Starts tasks for exited sessions whose final screen the last daemon
/// kept, so they can be attached again.
pub fn restore(shared: &Arc<Shared>) {
    for row in shared.state.rows("session") {
        if row.value.get("history") != Some(&json!("available")) {
            continue;
        }
        let file = shared.terminals.history_file(&row.id);
        let screen = platform::read_private(&file).ok().and_then(|bytes| {
            Some((serde_json::from_slice::<scryne_protocol::screen::Screen>(&bytes).ok()?, bytes.len()))
        });
        let Some((screen, length)) = screen else {
            evicted(shared, vec![row.id.clone()]);
            continue;
        };
        let size = crate::term::Size {
            cols: usize::try_from(screen.size.cols).expect("a u32 fits usize"),
            rows: usize::try_from(screen.size.rows).expect("a u32 fits usize"),
        };
        let ended_ms = row
            .value
            .get("exit")
            .and_then(|exit| exit.get("endedAt"))
            .and_then(Value::as_str)
            .and_then(scryne_protocol::types::Time::parse)
            .map_or_else(|| shared.ops.now_ms(), |time| time.unix_millis());
        let length = u64::try_from(length).expect("usize fits u64");
        let handle = session::retained(shared, &row.id, size);
        shared.terminals.insert(row.id.clone(), handle);
        let ids = shared.terminals.retain(&row.id, ended_ms, length, shared);
        evicted(shared, ids);
    }
}

/// Starts the periodic sweep of exit history.
pub fn sweep(shared: &Arc<Shared>) -> tokio::task::JoinHandle<()> {
    let weak: Weak<Shared> = Arc::downgrade(shared);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let Some(shared) = weak.upgrade() else { return };
            let ids = shared.terminals.sweep(&shared);
            evicted(&shared, ids);
        }
    })
}
