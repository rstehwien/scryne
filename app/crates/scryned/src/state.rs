//! Shared state: the rows, the workspace event journal, immutable snapshots
//! and subscriptions. A subscription stages a snapshot (or resumes from a
//! retained sequence), then receives every journal event after it in order;
//! a gap it cannot fill is `event.resyncRequired`, never a silent skip.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use scryne_protocol::Limits;
use scryne_protocol::events::{Action, ResyncRequired, RowChange};
use scryne_protocol::methods::{ResumeCursor, RowsPage, SubscribeMode, Subscribed};
use scryne_protocol::rows::{CORE_KINDS, KINDS};
use scryne_protocol::rpc::{Close, CloseCode, ErrorKind, RpcError};
use scryne_protocol::types::{Count, Id, Row, U64};
use serde_json::json;
use tokio::sync::mpsc::UnboundedSender;

use crate::memory::{Charge, Kind, Memory};
use crate::server::{Command, new_id};

/// Where a connection's events go. The connection subtracts each event's
/// length from `queued` as it writes it, so a full queue is visible here.
/// Events and the connection's queued stream bytes (`bulk`) share the
/// connection's queue; each event is charged to daemon memory until it is
/// written.
#[derive(Clone)]
pub struct Outlet {
    commands: UnboundedSender<Command>,
    queued: Arc<AtomicUsize>,
    bulk: Arc<AtomicUsize>,
    limit: usize,
    memory: Arc<Memory>,
}

impl Outlet {
    pub fn new(commands: UnboundedSender<Command>, queued: Arc<AtomicUsize>, limit: usize) -> Self {
        Self::with_budget(commands, queued, Arc::new(AtomicUsize::new(0)), limit, Memory::unlimited())
    }

    /// An outlet whose queue also holds `bulk` stream bytes, charging
    /// `memory`.
    pub fn with_budget(
        commands: UnboundedSender<Command>,
        queued: Arc<AtomicUsize>,
        bulk: Arc<AtomicUsize>,
        limit: usize,
        memory: Arc<Memory>,
    ) -> Self {
        Self { commands, queued, bulk, limit, memory }
    }

    /// Queues one event; false when the queue is full or the connection gone.
    /// An event flow control depends on goes even over the queue limit, but
    /// never past daemon memory: a connection that cannot take one is shed.
    fn send(&self, text: String, force: bool) -> bool {
        let length = text.len();
        let queued = self.queued.load(Ordering::SeqCst) + self.bulk.load(Ordering::SeqCst);
        if !force && queued + length > self.limit {
            return false;
        }
        let bytes = u64::try_from(length).expect("usize fits u64");
        let Some(charge) = self.memory.charge(bytes, Kind::Traffic) else {
            if force {
                let close = Close::new(CloseCode::Policy, "Daemon memory is exhausted");
                let _ = self.commands.send(Command::Close(close));
            }
            return false;
        };
        self.queued.fetch_add(length, Ordering::SeqCst);
        self.commands.send(Command::Event(text, charge)).is_ok()
    }

    /// Queues an event within the queue limit; false when it is full.
    pub(crate) fn offer(&self, text: String) -> bool {
        self.send(text, false)
    }

    /// Queues an event that flow control depends on, even over the limit.
    pub(crate) fn force(&self, text: String) {
        self.send(text, true);
    }
}

/// The method name and params of an outbound event, as text.
pub(crate) fn event(method: &str, params: &impl serde::Serialize) -> String {
    json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string()
}

struct Entry {
    sequence: u64,
    at_ms: u64,
    changes: Vec<RowChange>,
    bytes: usize,
}

struct Snapshot {
    subscription: Id,
    rows: Arc<Vec<Row>>,
    sequence: u64,
    created_ms: u64,
    /// The snapshot's bytes, charged to daemon memory while it lives.
    _charge: Charge,
}

enum Phase {
    /// Staging from `sequence`; events after it are replayed at release.
    Staging(u64),
    /// Ready was answered by request `request`; the events follow its reply.
    Ready {
        staged: u64,
        request: Id,
    },
    Live,
    /// Resync was sent; nothing more is delivered.
    Stopped,
}

struct Subscription {
    connection: Id,
    kinds: Vec<String>,
    outlet: Outlet,
    phase: Phase,
}

struct Inner {
    rows: BTreeMap<(String, Id), Row>,
    sequence: u64,
    history: VecDeque<Entry>,
    history_bytes: usize,
    snapshots: HashMap<Id, Snapshot>,
    subscriptions: HashMap<Id, Subscription>,
    /// Subscriptions other services hold, such as file watches, by owning
    /// connection: they count toward the same limits.
    held: HashMap<Id, Id>,
}

pub struct Hub {
    incarnation: Id,
    limits: Limits,
    memory: Arc<Memory>,
    inner: Mutex<Inner>,
}

fn size(limit: Count) -> usize {
    usize::try_from(limit).unwrap_or(usize::MAX)
}

fn limit(resource: &str, limit: Count) -> RpcError {
    RpcError::app(ErrorKind::Limit, format!("{resource} exceeded"))
        .with_details(json!({"resource": resource, "limit": limit}))
}

fn not_found(what: &str) -> RpcError {
    RpcError::app(ErrorKind::NotFound, format!("No such {what}"))
}

impl Hub {
    pub fn new(incarnation: Id, limits: Limits, rows: Vec<Row>, memory: Arc<Memory>) -> Self {
        let rows = rows.into_iter().map(|row| ((row.kind.clone(), row.id.clone()), row)).collect();
        let inner = Inner {
            rows,
            sequence: 0,
            history: VecDeque::new(),
            history_bytes: 0,
            snapshots: HashMap::new(),
            subscriptions: HashMap::new(),
            held: HashMap::new(),
        };
        Self { incarnation, limits, memory, inner: Mutex::new(inner) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().expect("state lock")
    }

    pub fn get(&self, kind: &str, id: &Id) -> Option<Row> {
        self.lock().rows.get(&(kind.to_string(), id.clone())).cloned()
    }

    pub fn rows(&self, kind: &str) -> Vec<Row> {
        self.lock().rows.values().filter(|row| row.kind == kind).cloned().collect()
    }

    pub fn sequence(&self) -> u64 {
        self.lock().sequence
    }

    /// The attention and session rows as they are now, if no attention row
    /// changed after journal event `sequence`; a conflict otherwise, and
    /// when history no longer reaches back that far.
    pub fn attention_since(&self, sequence: u64) -> Result<Vec<Row>, RpcError> {
        let inner = self.lock();
        let changed = || {
            RpcError::app(ErrorKind::Conflict, "Attention changed")
                .with_details(json!({"sequence": U64(inner.sequence)}))
        };
        if sequence > inner.sequence || !Self::retained(&inner, sequence) {
            return Err(changed());
        }
        let later = inner.history.iter().filter(|entry| entry.sequence > sequence);
        if later.flat_map(|entry| &entry.changes).any(|change| change.kind == "attention") {
            return Err(changed());
        }
        Ok(inner.rows.values().filter(|row| matches!(row.kind.as_str(), "attention" | "session")).cloned().collect())
    }

    /// Applies `changes` as one journal event and delivers it. `check` runs
    /// under the same lock first, so a precondition and its change are
    /// atomic; an error leaves everything unchanged.
    pub fn commit<T>(
        &self,
        now_ms: u64,
        check: impl FnOnce(&BTreeMap<(String, Id), Row>) -> Result<(Vec<RowChange>, T), RpcError>,
    ) -> Result<T, RpcError> {
        let mut inner = self.lock();
        let (changes, value) = check(&inner.rows)?;
        if changes.is_empty() {
            return Ok(value);
        }
        for change in &changes {
            let key = (change.kind.clone(), change.id.clone());
            match (&change.action, &change.row) {
                (Action::Put, Some(row)) => {
                    inner.rows.insert(key, row.clone());
                }
                _ => {
                    inner.rows.remove(&key);
                }
            }
        }
        inner.sequence += 1;
        let sequence = inner.sequence;
        let bytes = serde_json::to_string(&changes).map_or(0, |text| text.len());
        inner.history.push_back(Entry { sequence, at_ms: now_ms, changes, bytes });
        inner.history_bytes += bytes;
        self.trim(&mut inner, now_ms);
        let entry = inner.history.back().expect("just pushed");
        let delivery: Vec<(Id, String)> = inner
            .subscriptions
            .iter()
            .filter(|(_, subscription)| matches!(subscription.phase, Phase::Live))
            .map(|(id, subscription)| (id.clone(), Self::render(id, &subscription.kinds, entry)))
            .collect();
        for (id, text) in delivery {
            Self::deliver(&mut inner, &id, text);
        }
        Ok(value)
    }

    fn render(subscription: &Id, kinds: &[String], entry: &Entry) -> String {
        let changes: Vec<&RowChange> = entry.changes.iter().filter(|change| kinds.contains(&change.kind)).collect();
        event(
            "event.state",
            &json!({"subscriptionId": subscription, "sequence": U64(entry.sequence), "changes": changes}),
        )
    }

    fn deliver(inner: &mut Inner, id: &Id, text: String) {
        let Some(subscription) = inner.subscriptions.get_mut(id) else { return };
        if !subscription.outlet.send(text, false) {
            Self::stop(subscription, id, "the connection's queue is full");
        }
    }

    fn stop(subscription: &mut Subscription, id: &Id, reason: &str) {
        subscription.phase = Phase::Stopped;
        let params = ResyncRequired { subscription_id: id.clone(), reason: reason.to_string() };
        subscription.outlet.send(event("event.resyncRequired", &params), true);
    }

    /// Drops history past the byte and age bounds, keeping at least the
    /// newest entry.
    fn trim(&self, inner: &mut Inner, now_ms: u64) {
        let bytes = size(self.limits.event_history_bytes);
        let age = u64::from(self.limits.event_history_ms);
        while inner.history.len() > 1
            && let Some(oldest) = inner.history.front()
            && (inner.history_bytes > bytes || now_ms.saturating_sub(oldest.at_ms) > age)
        {
            inner.history_bytes -= oldest.bytes;
            inner.history.pop_front();
        }
    }

    /// Whether every event after `sequence` is still in history.
    fn retained(inner: &Inner, sequence: u64) -> bool {
        sequence == inner.sequence || inner.history.front().is_some_and(|oldest| oldest.sequence <= sequence + 1)
    }

    pub fn subscribe(
        &self,
        connection: &Id,
        outlet: Outlet,
        kinds: Vec<String>,
        resume: Option<ResumeCursor>,
        now_ms: u64,
    ) -> Result<Subscribed, RpcError> {
        let mut unique = kinds.clone();
        unique.sort();
        unique.dedup();
        if kinds.is_empty() || unique.len() != kinds.len() {
            return Err(RpcError::invalid_params("kinds must be nonempty and unique"));
        }
        if let Some(kind) = kinds.iter().find(|kind| !KINDS.contains(&kind.as_str())) {
            return Err(RpcError::app(ErrorKind::Unsupported, format!("Unknown row kind {kind}")));
        }
        let mut inner = self.lock();
        self.admit_subscription(&inner, connection)?;
        self.expire(&mut inner, now_ms);
        let subscription_id = new_id();
        let resumable = resume.filter(|resume| {
            resume.incarnation == self.incarnation
                && resume.sequence.0 <= inner.sequence
                && Self::retained(&inner, resume.sequence.0)
        });
        let (mode, sequence, snapshot_id) = if let Some(resume) = resumable {
            (SubscribeMode::Resume, resume.sequence.0, None)
        } else {
            let rows: Vec<Row> = inner.rows.values().filter(|row| kinds.contains(&row.kind)).cloned().collect();
            let bytes = serde_json::to_string(&rows).map_or(0, |text| text.len());
            if bytes > size(self.limits.snapshot_bytes) {
                return Err(limit("snapshotBytes", self.limits.snapshot_bytes));
            }
            let charge = self.memory.admit(u64::try_from(bytes).expect("usize fits u64"))?;
            let snapshot_id = new_id();
            let snapshot = Snapshot {
                subscription: subscription_id.clone(),
                rows: Arc::new(rows),
                sequence: inner.sequence,
                created_ms: now_ms,
                _charge: charge,
            };
            inner.snapshots.insert(snapshot_id.clone(), snapshot);
            (SubscribeMode::Snapshot, inner.sequence, Some(snapshot_id))
        };
        let subscription =
            Subscription { connection: connection.clone(), kinds, outlet, phase: Phase::Staging(sequence) };
        inner.subscriptions.insert(subscription_id.clone(), subscription);
        Ok(Subscribed { subscription_id, mode, sequence: U64(sequence), snapshot_id })
    }

    fn expire(&self, inner: &mut Inner, now_ms: u64) {
        let ttl = u64::from(self.limits.snapshot_ms);
        inner.snapshots.retain(|_, snapshot| now_ms.saturating_sub(snapshot.created_ms) <= ttl);
    }

    /// One page of a snapshot. Cursors are `<offset>`, bound to the snapshot.
    pub fn page(
        &self,
        connection: &Id,
        snapshot_id: &Id,
        cursor: Option<&Id>,
        limit_items: Option<Count>,
        now_ms: u64,
    ) -> Result<RowsPage, RpcError> {
        let mut inner = self.lock();
        self.expire(&mut inner, now_ms);
        let lost = || RpcError::app(ErrorKind::HistoryLost, "The snapshot expired; subscribe again");
        let snapshot = inner.snapshots.get(snapshot_id).ok_or_else(lost)?;
        let owner = inner.subscriptions.get(&snapshot.subscription);
        if owner.is_none_or(|subscription| &subscription.connection != connection) {
            return Err(lost());
        }
        let start = match cursor {
            None => 0,
            Some(cursor) => cursor
                .as_str()
                .strip_prefix('o')
                .and_then(|offset| offset.parse::<usize>().ok())
                .filter(|&offset| offset <= snapshot.rows.len())
                .ok_or_else(|| RpcError::invalid_params("Not a cursor of this snapshot"))?,
        };
        let max = size(self.limits.page_items);
        let items = limit_items.map_or(100, size).clamp(1, max);
        let budget = size(self.limits.page_bytes);
        let mut rows = Vec::new();
        let mut used = 0;
        for row in snapshot.rows.iter().skip(start).take(items) {
            let bytes = serde_json::to_string(row).map_or(0, |text| text.len()) + 1;
            if used + bytes > budget {
                if rows.is_empty() {
                    return Err(limit("pageBytes", self.limits.page_bytes));
                }
                break;
            }
            used += bytes;
            rows.push(row.clone());
        }
        let end = start + rows.len();
        let next_cursor = (end < snapshot.rows.len()).then(|| Id::new(format!("o{end}")).expect("a cursor is an Id"));
        Ok(RowsPage { rows, next_cursor, sequence: U64(snapshot.sequence) })
    }

    /// Ends staging for `state.ready` request `request`. Its events follow
    /// once the connection has queued that reply: see [`Hub::release`].
    pub fn ready(&self, connection: &Id, subscription_id: &Id, sequence: u64, request: &Id) -> Result<(), RpcError> {
        let mut inner = self.lock();
        let subscription = inner
            .subscriptions
            .get(subscription_id)
            .filter(|subscription| &subscription.connection == connection)
            .ok_or_else(|| not_found("subscription"))?;
        let Phase::Staging(staged) = subscription.phase else {
            return Err(RpcError::app(ErrorKind::InvalidState, "The subscription is not staging"));
        };
        if staged != sequence {
            return Err(RpcError::invalid_params(format!("ready names sequence {sequence}, not the staged {staged}")));
        }
        inner.snapshots.retain(|_, snapshot| &snapshot.subscription != subscription_id);
        let subscription = inner.subscriptions.get_mut(subscription_id).expect("checked");
        subscription.phase = Phase::Ready { staged, request: request.clone() };
        Ok(())
    }

    /// After the replies to `requests` are queued: replays every retained
    /// event after each released subscription's staged sequence, then
    /// delivers live. A gap is a resync.
    pub fn release(&self, connection: &Id, requests: &[Id]) {
        let mut inner = self.lock();
        let released: Vec<(Id, u64)> = inner
            .subscriptions
            .iter()
            .filter_map(|(id, subscription)| match &subscription.phase {
                Phase::Ready { staged, request }
                    if &subscription.connection == connection && requests.contains(request) =>
                {
                    Some((id.clone(), *staged))
                }
                _ => None,
            })
            .collect();
        for (id, staged) in released {
            Self::replay(&mut inner, &id, staged);
        }
    }

    fn replay(inner: &mut Inner, subscription_id: &Id, staged: u64) {
        let kinds = inner.subscriptions[subscription_id].kinds.clone();
        if !Self::retained(inner, staged) {
            let subscription = inner.subscriptions.get_mut(subscription_id).expect("checked");
            Self::stop(subscription, subscription_id, "history capacity exceeded");
            return;
        }
        let texts: Vec<String> = inner
            .history
            .iter()
            .filter(|entry| entry.sequence > staged)
            .map(|entry| Self::render(subscription_id, &kinds, entry))
            .collect();
        inner.subscriptions.get_mut(subscription_id).expect("checked").phase = Phase::Live;
        for text in texts {
            Self::deliver(inner, subscription_id, text);
        }
    }

    fn admit_subscription(&self, inner: &Inner, connection: &Id) -> Result<(), RpcError> {
        let mine = inner.subscriptions.values().filter(|subscription| &subscription.connection == connection).count()
            + inner.held.values().filter(|owner| *owner == connection).count();
        if mine >= size(self.limits.subscriptions_per_connection) {
            return Err(limit("subscriptionsPerConnection", self.limits.subscriptions_per_connection));
        }
        if inner.subscriptions.len() + inner.held.len() >= size(self.limits.subscriptions_global) {
            return Err(limit("subscriptionsGlobal", self.limits.subscriptions_global));
        }
        Ok(())
    }

    /// A subscription ID for another service, within the subscription limits.
    pub fn hold(&self, connection: &Id) -> Result<Id, RpcError> {
        let mut inner = self.lock();
        self.admit_subscription(&inner, connection)?;
        let id = new_id();
        inner.held.insert(id.clone(), connection.clone());
        Ok(id)
    }

    /// Releases a held subscription; false if the connection does not hold it.
    pub fn release_held(&self, connection: &Id, id: &Id) -> bool {
        let mut inner = self.lock();
        if inner.held.get(id) == Some(connection) {
            inner.held.remove(id);
            return true;
        }
        false
    }

    pub fn close(&self, connection: &Id, subscription_id: &Id) -> bool {
        let mut inner = self.lock();
        let mine =
            inner.subscriptions.get(subscription_id).is_some_and(|subscription| &subscription.connection == connection);
        if mine {
            inner.subscriptions.remove(subscription_id);
            inner.snapshots.retain(|_, snapshot| &snapshot.subscription != subscription_id);
        }
        mine
    }

    /// Releases everything a closed connection held.
    pub fn disconnect(&self, connection: &Id) {
        let mut inner = self.lock();
        let gone: Vec<Id> = inner
            .subscriptions
            .iter()
            .filter(|(_, subscription)| &subscription.connection == connection)
            .map(|(id, _)| id.clone())
            .collect();
        for id in &gone {
            inner.subscriptions.remove(id);
        }
        inner.held.retain(|_, owner| owner != connection);
        inner.snapshots.retain(|_, snapshot| !gone.contains(&snapshot.subscription));
    }

    /// Whether any subscription still delivering includes `kind`: services
    /// observe more often while someone watches.
    pub fn watching(&self, kind: &str) -> bool {
        let inner = self.lock();
        inner.subscriptions.values().any(|subscription| {
            !matches!(subscription.phase, Phase::Stopped) && subscription.kinds.iter().any(|mine| mine == kind)
        })
    }

    /// Whether a connection finished initial sync of the core kinds, which
    /// shared mutations and terminal input require.
    pub fn synced(&self, connection: &Id) -> bool {
        let inner = self.lock();
        CORE_KINDS.iter().all(|kind| {
            inner.subscriptions.values().any(|subscription| {
                &subscription.connection == connection
                    && matches!(subscription.phase, Phase::Live)
                    && subscription.kinds.iter().any(|mine| mine == kind)
            })
        })
    }
}

/// A put of `row`.
pub fn put(row: Row) -> RowChange {
    RowChange { action: Action::Put, kind: row.kind.clone(), id: row.id.clone(), row: Some(row) }
}

/// A removal.
pub fn remove(kind: &str, id: &Id) -> RowChange {
    RowChange { action: Action::Remove, kind: kind.to_string(), id: id.clone(), row: None }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use tokio::sync::mpsc;

    use super::*;

    fn row(kind: &str, id: &str, n: u32) -> Row {
        let mut value = scryne_protocol::types::Object::new();
        value.insert("n".into(), n.into());
        Row { kind: kind.into(), id: Id::new(id).unwrap(), revision: new_id(), value }
    }

    struct Client {
        id: Id,
        outlet: Outlet,
        events: mpsc::UnboundedReceiver<Command>,
        queued: Arc<AtomicUsize>,
    }

    fn client(limit: usize) -> Client {
        let (tx, events) = mpsc::unbounded_channel();
        let queued = Arc::new(AtomicUsize::new(0));
        Client { id: new_id(), outlet: Outlet::new(tx, Arc::clone(&queued), limit), events, queued }
    }

    impl Client {
        fn received(&mut self) -> Vec<Value> {
            let mut out = Vec::new();
            while let Ok(Command::Event(text, _)) = self.events.try_recv() {
                self.queued.fetch_sub(text.len(), Ordering::SeqCst);
                out.push(serde_json::from_str(&text).unwrap());
            }
            out
        }
    }

    /// Ready, then the release the connection does after queueing its reply.
    fn ready(hub: &Hub, connection: &Id, subscription: &Id, sequence: u64) {
        let request = new_id();
        hub.ready(connection, subscription, sequence, &request).unwrap();
        hub.release(connection, &[request]);
    }

    fn kinds(list: &[&str]) -> Vec<String> {
        list.iter().map(|kind| (*kind).to_string()).collect()
    }

    fn hub(limits: Limits) -> Hub {
        let rows = (0..5).map(|n| row("project", &format!("p{n}"), n)).collect();
        Hub::new(Id::new("inc").unwrap(), limits, rows, Memory::unlimited())
    }

    fn change(hub: &Hub, now: u64, kind: &str, id: &str, n: u32) {
        hub.commit(now, |_| Ok((vec![put(row(kind, id, n))], ()))).unwrap();
    }

    #[test]
    fn a_snapshot_pages_under_updates_then_events_follow_contiguously() {
        let hub = hub(Limits::default());
        let mut a = client(1 << 20);
        let subscribed = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["project", "root"]), None, 0).unwrap();
        assert_eq!(subscribed.mode, SubscribeMode::Snapshot);
        let snapshot = subscribed.snapshot_id.unwrap();
        change(&hub, 1, "project", "p9", 9);
        change(&hub, 2, "session", "s1", 1);
        let first = hub.page(&a.id, &snapshot, None, Some(2), 3).unwrap();
        assert_eq!(first.rows.len(), 2);
        let second = hub.page(&a.id, &snapshot, first.next_cursor.as_ref(), Some(200), 3).unwrap();
        assert_eq!(second.rows.len(), 3, "the snapshot is immutable: p9 is not in it");
        assert_eq!(second.next_cursor, None);
        assert!(a.received().is_empty(), "nothing before ready");
        let request = new_id();
        hub.ready(&a.id, &subscribed.subscription_id, 0, &request).unwrap();
        change(&hub, 3, "project", "p8", 8);
        hub.release(&a.id, &[new_id()]);
        assert!(a.received().is_empty(), "nothing before the ready reply is queued");
        hub.release(&a.id, &[request]);
        let events = a.received();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0]["params"]["sequence"], "1");
        assert_eq!(events[0]["params"]["changes"][0]["id"], "p9");
        assert_eq!(events[1]["params"]["sequence"], "2");
        assert_eq!(events[1]["params"]["changes"], json!([]), "a filtered event keeps the cursor contiguous");
        assert_eq!(events[2]["params"]["changes"][0]["id"], "p8", "committed between ready and its reply");
        change(&hub, 4, "root", "r1", 1);
        assert_eq!(a.received()[0]["params"]["sequence"], "4");
    }

    #[test]
    fn expired_snapshots_stale_cursors_and_foreign_connections() {
        let hub = hub(Limits::default());
        let a = client(1 << 20);
        let b = client(1 << 20);
        let subscribed = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["project"]), None, 0).unwrap();
        let snapshot = subscribed.snapshot_id.unwrap();
        assert_eq!(hub.page(&b.id, &snapshot, None, None, 1).unwrap_err().code, -32011, "not b's snapshot");
        let bad = Id::new("o99").unwrap();
        assert_eq!(hub.page(&a.id, &snapshot, Some(&bad), None, 1).unwrap_err().code, -32602);
        assert_eq!(hub.page(&a.id, &snapshot, None, None, 60_001).unwrap_err().code, -32011, "expired");
        let request = new_id();
        assert_eq!(hub.ready(&b.id, &subscribed.subscription_id, 0, &request).unwrap_err().code, -32004);
        assert_eq!(hub.ready(&a.id, &subscribed.subscription_id, 5, &request).unwrap_err().code, -32602);
    }

    #[test]
    fn history_overflow_resyncs_and_resume_needs_retained_history() {
        let limits = Limits { event_history_bytes: 300, ..Limits::default() };
        let hub = hub(limits);
        let mut a = client(1 << 20);
        let subscribed = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["project"]), None, 0).unwrap();
        for n in 0..20 {
            change(&hub, 1, "project", &format!("q{n}"), n);
        }
        ready(&hub, &a.id, &subscribed.subscription_id, 0);
        let events = a.received();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["method"], "event.resyncRequired");
        change(&hub, 2, "project", "late", 1);
        assert!(a.received().is_empty(), "a stopped subscription gets nothing more");
        assert!(!hub.synced(&a.id));

        let resume = |sequence| Some(ResumeCursor { incarnation: Id::new("inc").unwrap(), sequence: U64(sequence) });
        let now = hub.sequence();
        let resumed = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["project"]), resume(now - 1), 3).unwrap();
        assert_eq!((resumed.mode, resumed.sequence.0, resumed.snapshot_id), (SubscribeMode::Resume, now - 1, None));
        ready(&hub, &a.id, &resumed.subscription_id, now - 1);
        assert_eq!(a.received().len(), 1, "the one event after the cursor");
        let old = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["project"]), resume(1), 3).unwrap();
        assert_eq!(old.mode, SubscribeMode::Snapshot, "history no longer reaches sequence 1");
        let other = Some(ResumeCursor { incarnation: Id::new("other").unwrap(), sequence: U64(now) });
        let elsewhere = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["project"]), other, 3).unwrap();
        assert_eq!(elsewhere.mode, SubscribeMode::Snapshot, "another incarnation's cursor");
    }

    #[test]
    fn a_slow_connection_resyncs_instead_of_queueing_without_bound() {
        let hub = hub(Limits::default());
        let mut a = client(400);
        let subscribed = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["project"]), None, 0).unwrap();
        ready(&hub, &a.id, &subscribed.subscription_id, 0);
        for n in 0..10 {
            change(&hub, 1, "project", &format!("q{n}"), n);
        }
        let events = a.received();
        assert_eq!(events.last().unwrap()["method"], "event.resyncRequired");
        assert!(events.len() < 10);
    }

    #[test]
    fn sync_needs_every_core_kind_live_and_limits_hold() {
        let limits = Limits { subscriptions_per_connection: 2, ..Limits::default() };
        let hub = hub(limits);
        let a = client(1 << 20);
        let first = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["project", "root"]), None, 0).unwrap();
        let second = hub.subscribe(&a.id, a.outlet.clone(), kinds(&["session", "attention"]), None, 0).unwrap();
        assert_eq!(hub.subscribe(&a.id, a.outlet.clone(), kinds(&["profile"]), None, 0).unwrap_err().code, -32006);
        assert_eq!(hub.subscribe(&new_id(), a.outlet.clone(), kinds(&["nope"]), None, 0).unwrap_err().code, -32012);
        assert_eq!(
            hub.subscribe(&new_id(), a.outlet.clone(), kinds(&["root", "root"]), None, 0).unwrap_err().code,
            -32602
        );
        ready(&hub, &a.id, &first.subscription_id, 0);
        assert!(!hub.synced(&a.id));
        ready(&hub, &a.id, &second.subscription_id, 0);
        assert!(hub.synced(&a.id));
        assert!(hub.close(&a.id, &second.subscription_id));
        assert!(!hub.close(&a.id, &second.subscription_id));
        assert!(!hub.synced(&a.id));
        hub.disconnect(&a.id);
        assert!(!hub.close(&a.id, &first.subscription_id));
    }
}
