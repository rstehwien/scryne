//! One subscription's synchronized view. A snapshot is staged page by page
//! and published whole; events then apply in sequence order, each
//! atomically. A gap or a resync keeps the old view, marked stale, until a
//! new snapshot replaces it.

use std::collections::BTreeMap;

use scryne_protocol::events::{Action, StateEvent};
use scryne_protocol::methods::{ResumeCursor, RowsPage, SubscribeMode, Subscribed};
use scryne_protocol::types::{Id, Row, U64};
use serde_json::{Value, json};

type Rows = BTreeMap<(String, Id), Row>;

/// What applying an event did.
#[derive(Debug, PartialEq, Eq)]
pub enum Applied {
    /// The view changed.
    Applied,
    /// Already applied, or for another subscription: nothing changed.
    Ignored,
    /// A sequence is missing: subscribe again.
    Gap,
}

#[derive(Debug, Default)]
pub struct View {
    kinds: Vec<String>,
    incarnation: Option<Id>,
    subscription: Option<Id>,
    /// The published rows.
    rows: Rows,
    /// The snapshot being staged.
    staging: Option<(u64, Rows)>,
    /// The last applied sequence.
    sequence: Option<u64>,
    ready: bool,
    stale: bool,
}

impl View {
    pub fn new(kinds: &[&str]) -> Self {
        Self { kinds: kinds.iter().map(|kind| (*kind).to_string()).collect(), ..Self::default() }
    }

    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.rows.values()
    }

    pub fn get(&self, kind: &str, id: &Id) -> Option<&Row> {
        self.rows.get(&(kind.to_string(), id.clone()))
    }

    /// The journal sequence the published rows show, once ready: what a
    /// mutation bound to everything observed (`attention.dismissAll`) names.
    pub fn sequence(&self) -> Option<u64> {
        self.sequence.filter(|_| self.ready)
    }

    /// Published, current and live.
    pub fn is_ready(&self) -> bool {
        self.ready && !self.stale
    }

    /// The old view is kept but known to be out of date.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// `state.subscribe` params: a resume cursor when this view holds one
    /// for `incarnation`, else a snapshot.
    pub fn subscribe_params(&self, incarnation: &Id) -> Value {
        match (&self.incarnation, self.sequence, self.stale) {
            (Some(known), Some(sequence), false) if known == incarnation => {
                let resume = ResumeCursor { incarnation: incarnation.clone(), sequence: U64(sequence) };
                json!({"kinds": self.kinds, "resume": resume})
            }
            _ => json!({"kinds": self.kinds}),
        }
    }

    /// The subscribe result. Returns the `state.ready` sequence when there is
    /// nothing to page (resume), else `None`.
    pub fn subscribed(&mut self, incarnation: &Id, result: &Subscribed) -> Option<u64> {
        self.subscription = Some(result.subscription_id.clone());
        self.ready = false;
        match result.mode {
            SubscribeMode::Resume => {
                self.staging = None;
                Some(result.sequence.0)
            }
            SubscribeMode::Snapshot => {
                self.incarnation = Some(incarnation.clone());
                self.staging = Some((result.sequence.0, Rows::new()));
                None
            }
        }
    }

    /// One staged page. Returns the next cursor, or the sequence for
    /// `state.ready` when the snapshot is complete. The caller drops a page
    /// of a snapshot it gave up.
    pub fn page(&mut self, page: RowsPage) -> Result<Option<Id>, u64> {
        let (sequence, staged) = self.staging.as_mut().expect("paging a snapshot");
        for row in page.rows {
            staged.insert((row.kind.clone(), row.id.clone()), row);
        }
        match page.next_cursor {
            Some(cursor) => Ok(Some(cursor)),
            None => Err(*sequence),
        }
    }

    /// `state.ready` answered: publish the staged snapshot atomically.
    pub fn ready(&mut self, sequence: u64) {
        if let Some((_, rows)) = self.staging.take() {
            self.rows = rows;
        }
        self.sequence = Some(sequence);
        self.ready = true;
        self.stale = false;
    }

    /// Applies one event, all of its changes or none.
    pub fn event(&mut self, event: &StateEvent) -> Applied {
        if self.subscription.as_ref() != Some(&event.subscription_id) || !self.ready {
            return Applied::Ignored;
        }
        let expected = self.sequence.map_or(0, |sequence| sequence + 1);
        match event.sequence.0 {
            sequence if sequence < expected => Applied::Ignored,
            sequence if sequence > expected => {
                self.stale = true;
                Applied::Gap
            }
            sequence => {
                for change in &event.changes {
                    let key = (change.kind.clone(), change.id.clone());
                    match (&change.action, &change.row) {
                        (Action::Put, Some(row)) => {
                            self.rows.insert(key, row.clone());
                        }
                        _ => {
                            self.rows.remove(&key);
                        }
                    }
                }
                self.sequence = Some(sequence);
                Applied::Applied
            }
        }
    }

    /// `event.resyncRequired`, or a lost connection that cannot resume:
    /// keep the view, stale, until a new snapshot replaces it.
    pub fn resync(&mut self) {
        self.stale = true;
        self.ready = false;
        self.staging = None;
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::events::RowChange;
    use scryne_protocol::types::Object;

    use super::*;

    fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    fn row(id_text: &str, revision: &str) -> Row {
        Row { kind: "project".into(), id: id(id_text), revision: id(revision), value: Object::new() }
    }

    fn subscribed(mode: SubscribeMode, sequence: u64) -> Subscribed {
        Subscribed { subscription_id: id("sub"), mode, sequence: U64(sequence), snapshot_id: Some(id("snap")) }
    }

    fn event(sequence: u64, changes: Vec<RowChange>) -> StateEvent {
        StateEvent { subscription_id: id("sub"), sequence: U64(sequence), changes }
    }

    fn put(row: Row) -> RowChange {
        RowChange { action: Action::Put, kind: row.kind.clone(), id: row.id.clone(), row: Some(row) }
    }

    #[test]
    fn a_snapshot_publishes_whole_then_events_apply_in_order() {
        let mut view = View::new(&["project"]);
        let inc = id("inc");
        assert_eq!(view.subscribe_params(&inc), json!({"kinds": ["project"]}));
        assert_eq!(view.subscribed(&inc, &subscribed(SubscribeMode::Snapshot, 7)), None);
        let first = RowsPage { rows: vec![row("p1", "r1")], next_cursor: Some(id("o1")), sequence: U64(7) };
        assert_eq!(view.page(first), Ok(Some(id("o1"))));
        assert_eq!(view.rows().count(), 0, "nothing published while staging");
        let last = RowsPage { rows: vec![row("p2", "r1")], next_cursor: None, sequence: U64(7) };
        assert_eq!(view.page(last), Err(7));
        assert_eq!(view.sequence(), None, "nothing observed before ready");
        view.ready(7);
        assert_eq!((view.rows().count(), view.sequence()), (2, Some(7)));
        assert_eq!(view.event(&event(8, vec![put(row("p1", "r2"))])), Applied::Applied);
        assert_eq!(view.sequence(), Some(8));
        assert_eq!(view.event(&event(8, vec![put(row("p1", "r9"))])), Applied::Ignored, "already applied");
        assert_eq!(view.get("project", &id("p1")).unwrap().revision, id("r2"));
        assert_eq!(view.event(&event(9, Vec::new())), Applied::Applied, "an empty event advances the cursor");
        assert_eq!(view.subscribe_params(&inc)["resume"]["sequence"], "9");
        assert_eq!(view.subscribe_params(&id("other")), json!({"kinds": ["project"]}), "another incarnation");
    }

    #[test]
    fn a_gap_or_resync_keeps_the_view_stale_until_a_new_snapshot() {
        let mut view = View::new(&["project"]);
        let inc = id("inc");
        view.subscribed(&inc, &subscribed(SubscribeMode::Snapshot, 1));
        let _ = view.page(RowsPage { rows: vec![row("p1", "r1")], next_cursor: None, sequence: U64(1) });
        view.ready(1);
        assert_eq!(view.event(&event(3, Vec::new())), Applied::Gap);
        assert!(view.is_stale());
        assert_eq!(view.rows().count(), 1, "the stale view stays visible");
        assert_eq!(view.subscribe_params(&inc), json!({"kinds": ["project"]}), "a stale view takes a snapshot");
        view.resync();
        assert_eq!(view.event(&event(2, Vec::new())), Applied::Ignored, "nothing applies while resyncing");
        view.subscribed(&inc, &subscribed(SubscribeMode::Snapshot, 5));
        let _ = view.page(RowsPage { rows: Vec::new(), next_cursor: None, sequence: U64(5) });
        view.ready(5);
        assert!(view.is_ready());
        assert_eq!(view.rows().count(), 0, "replaced atomically");
    }

    #[test]
    fn a_resume_needs_no_pages() {
        let mut view = View::new(&["project"]);
        let inc = id("inc");
        view.subscribed(&inc, &subscribed(SubscribeMode::Snapshot, 1));
        let _ = view.page(RowsPage { rows: Vec::new(), next_cursor: None, sequence: U64(1) });
        view.ready(1);
        let resumed =
            Subscribed { subscription_id: id("sub"), mode: SubscribeMode::Resume, sequence: U64(1), snapshot_id: None };
        assert_eq!(view.subscribed(&inc, &resumed), Some(1));
        view.ready(1);
        assert_eq!(view.event(&event(2, Vec::new())), Applied::Applied);
    }
}
