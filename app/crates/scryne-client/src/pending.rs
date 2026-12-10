//! Pending-operation records. A mutation is recorded through the host's
//! storage before it is sent, and stays recorded until its outcome is known.
//! Nothing is resent blindly: after a lost reply the client looks the
//! operation up first, and only a lookup that proves the daemon never
//! admitted it allows sending the same request again.

use scryne_protocol::methods::{
    Copied, Deleted, EntryKind, FileCopy, FileDelete, FileMkdir, FileRename, MadeDirectory, Renamed,
};
use scryne_protocol::rpc::{ErrorKind, Retry, RpcError};
use scryne_protocol::types::{Disposition, Id, Location, Object, Operation, OperationState, Revision};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A mutation whose outcome this client does not know yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    pub workspace_id: Id,
    pub operation_id: Id,
    pub method: String,
    pub params: Object,
    /// When it was first sent, in milliseconds since the Unix epoch.
    pub sent_ms: u64,
}

/// Durable storage the host supplies: a file, the OS store, or browser
/// storage. A refusal means the outcome will not survive a restart.
pub trait PendingStore {
    type Error: std::fmt::Display;
    fn put(&mut self, pending: &Pending) -> Result<(), Self::Error>;
    fn remove(&mut self, workspace_id: &Id, operation_id: &Id) -> Result<(), Self::Error>;
    fn list(&self, workspace_id: &Id) -> Result<Vec<Pending>, Self::Error>;
}

/// What a lookup of a pending operation means.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// The outcome is known; drop the record.
    Done(Box<Operation>),
    /// Still running; look again later.
    Running(Box<Operation>),
    /// The daemon has no record, and the record is younger than the
    /// daemon's retention: the request never arrived, so the same request,
    /// same operation ID and arguments, may be sent again.
    Resend,
    /// No record, and the pending record is older than retention: whether
    /// it ran cannot be known. Report it; never resend.
    Unknown,
}

/// Judges an `operation.get` result for a pending record. `operation` is
/// the result's `operation` field; `retention_ms` the daemon's
/// `operationRetentionMs`.
pub fn reconcile(pending: &Pending, operation: Option<Operation>, now_ms: u64, retention_ms: u64) -> Verdict {
    match operation {
        Some(operation) if operation.state.is_terminal() => Verdict::Done(Box::new(operation)),
        Some(operation) => Verdict::Running(Box::new(operation)),
        None if now_ms.saturating_sub(pending.sent_ms) < retention_ms => Verdict::Resend,
        None => Verdict::Unknown,
    }
}

/// Whether an error response to a mutation leaves its outcome open: an
/// internal error, or one whose retry rule says to look the operation up.
/// Any other error response means the daemon admitted nothing.
pub fn may_have_run(error: &RpcError) -> bool {
    error.code == -32603 || error.data.as_ref().is_some_and(|data| data.retry == Retry::QueryOperation)
}

/// Whether an operation state settles the outcome as unknown to the user.
pub fn is_unknown(state: OperationState) -> bool {
    state == OperationState::Unknown
}

/// What the user is told when a pending record could not be kept.
pub const NOT_RECORDED: &str = "the outcome will not survive a restart: its pending record could not be stored";

/// One of the folder, rename, copy and delete mutations, recorded through
/// the host's storage before it is sent like any other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryCall {
    Mkdir(FileMkdir),
    Rename(FileRename),
    Copy(FileCopy),
    Delete(FileDelete),
}

/// A finished entry mutation's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryDone {
    Made(MadeDirectory),
    Renamed(Renamed),
    Copied(Copied),
    Deleted(Deleted),
}

/// How an entry mutation ended, for the user.
#[derive(Clone, Debug, PartialEq)]
pub enum EntryOutcome {
    Done(EntryDone),
    /// Nothing changed: an entry is in the way (`kind` names it), a file
    /// is not at the revision given (`revision` is its current one), or a
    /// file changed while it was copied (`location` names it).
    Conflict {
        error: RpcError,
        location: Option<Location>,
        kind: Option<EntryKind>,
        revision: Option<Revision>,
    },
    /// It failed. `partial` when some effect remains, such as a
    /// destination that already went to Trash.
    Failed {
        error: RpcError,
        partial: bool,
    },
    /// It may or may not have happened: look, never retry with a new ID.
    Unknown(Box<Operation>),
    /// Not finished yet; look it up again.
    Running,
}

impl EntryCall {
    pub fn method(&self) -> &'static str {
        match self {
            Self::Mkdir(_) => "file.mkdir",
            Self::Rename(_) => "file.rename",
            Self::Copy(_) => "file.copy",
            Self::Delete(_) => "file.delete",
        }
    }

    pub fn operation_id(&self) -> &Id {
        match self {
            Self::Mkdir(call) => &call.operation_id,
            Self::Rename(call) => &call.operation_id,
            Self::Copy(call) => &call.operation_id,
            Self::Delete(call) => &call.operation_id,
        }
    }

    /// The request's parameters.
    pub fn params(&self) -> Value {
        let params = match self {
            Self::Mkdir(call) => serde_json::to_value(call),
            Self::Rename(call) => serde_json::to_value(call),
            Self::Copy(call) => serde_json::to_value(call),
            Self::Delete(call) => serde_json::to_value(call),
        };
        params.expect("entry parameters serialize")
    }

    /// The pending record: the method and its whole parameters.
    pub fn record(&self, workspace_id: &Id, sent_ms: u64) -> Pending {
        let Value::Object(params) = self.params() else { unreachable!("parameters are an object") };
        Pending {
            workspace_id: workspace_id.clone(),
            operation_id: self.operation_id().clone(),
            method: self.method().into(),
            params: Object::from_iter(params),
            sent_ms,
        }
    }

    /// Stores the pending record before anything is sent. On a refusal,
    /// the notice to show; the call still goes ahead.
    pub fn prepare<S: PendingStore>(&self, store: &mut S, workspace_id: &Id, sent_ms: u64) -> Option<String> {
        store.put(&self.record(workspace_id, sent_ms)).err().map(|error| format!("{NOT_RECORDED} ({error})"))
    }

    /// Judges the call's operation, and drops the pending record once the
    /// outcome is known.
    pub fn settle<S: PendingStore>(&self, store: &mut S, workspace_id: &Id, operation: &Operation) -> EntryOutcome {
        let outcome = self.judge(operation);
        if outcome != EntryOutcome::Running {
            let _ = store.remove(workspace_id, self.operation_id());
        }
        outcome
    }

    /// What the call's operation means.
    pub fn judge(&self, operation: &Operation) -> EntryOutcome {
        match (operation.state, operation.disposition) {
            (OperationState::Accepted | OperationState::Running, _) => EntryOutcome::Running,
            (OperationState::Unknown, _) | (_, Disposition::Unknown) => {
                EntryOutcome::Unknown(Box::new(operation.clone()))
            }
            (OperationState::Succeeded, _) => match self.done(operation.value.clone().unwrap_or_default()) {
                Some(done) => EntryOutcome::Done(done),
                None => EntryOutcome::Unknown(Box::new(operation.clone())),
            },
            (OperationState::Failed | OperationState::Cancelled, disposition) => {
                let error = operation.error.clone().unwrap_or_else(|| RpcError::app(ErrorKind::Io, "It failed"));
                let partial = disposition == Disposition::Partial;
                if error.kind() == Some(ErrorKind::Conflict) && !partial {
                    let detail = |key: &str| {
                        let details = error.data.as_ref().and_then(|data| data.details.as_ref());
                        details.and_then(|details| details.get(key)).cloned().unwrap_or_default()
                    };
                    EntryOutcome::Conflict {
                        location: serde_json::from_value(detail("location")).ok(),
                        kind: serde_json::from_value(detail("kind")).ok(),
                        revision: serde_json::from_value(detail("revision")).ok(),
                        error,
                    }
                } else {
                    EntryOutcome::Failed { error, partial }
                }
            }
        }
    }

    fn done(&self, value: Value) -> Option<EntryDone> {
        match self {
            Self::Mkdir(_) => serde_json::from_value(value).ok().map(EntryDone::Made),
            Self::Rename(_) => serde_json::from_value(value).ok().map(EntryDone::Renamed),
            Self::Copy(_) => serde_json::from_value(value).ok().map(EntryDone::Copied),
            Self::Delete(_) => serde_json::from_value(value).ok().map(EntryDone::Deleted),
        }
    }
}

/// An in-memory store, for tests and hosts that cannot persist.
#[derive(Debug, Default)]
pub struct MemoryStore {
    pub records: Vec<Pending>,
}

impl PendingStore for MemoryStore {
    type Error = std::convert::Infallible;

    fn put(&mut self, pending: &Pending) -> Result<(), Self::Error> {
        self.records.retain(|record| {
            !(record.workspace_id == pending.workspace_id && record.operation_id == pending.operation_id)
        });
        self.records.push(pending.clone());
        Ok(())
    }

    fn remove(&mut self, workspace_id: &Id, operation_id: &Id) -> Result<(), Self::Error> {
        self.records.retain(|record| !(&record.workspace_id == workspace_id && &record.operation_id == operation_id));
        Ok(())
    }

    fn list(&self, workspace_id: &Id) -> Result<Vec<Pending>, Self::Error> {
        Ok(self.records.iter().filter(|record| &record.workspace_id == workspace_id).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pending(sent_ms: u64) -> Pending {
        Pending {
            workspace_id: Id::new("w1").unwrap(),
            operation_id: Id::new("op1").unwrap(),
            method: "credential.issue".into(),
            params: Object::new(),
            sent_ms,
        }
    }

    fn operation(state: &str) -> Operation {
        serde_json::from_value(json!({"operationId":"op1","method":"credential.issue","state":state,
            "disposition":"none","acceptedAt":"2026-11-25T00:00:00.000Z","retainUntil":null}))
        .unwrap()
    }

    #[test]
    fn a_lookup_decides_before_any_resend() {
        let day = 86_400_000;
        assert!(matches!(reconcile(&pending(0), Some(operation("succeeded")), 5, day), Verdict::Done(_)));
        assert!(matches!(reconcile(&pending(0), Some(operation("unknown")), 5, day), Verdict::Done(_)));
        assert!(matches!(reconcile(&pending(0), Some(operation("running")), 5, day), Verdict::Running(_)));
        assert_eq!(reconcile(&pending(0), None, day - 1, day), Verdict::Resend);
        assert_eq!(reconcile(&pending(0), None, day, day), Verdict::Unknown, "older than retention");
    }

    #[test]
    fn records_are_per_workspace_and_replace_by_operation() {
        let mut store = MemoryStore::default();
        store.put(&pending(1)).unwrap();
        store.put(&pending(2)).unwrap();
        let w1 = Id::new("w1").unwrap();
        assert_eq!(store.list(&w1).unwrap().len(), 1);
        assert_eq!(store.list(&Id::new("w2").unwrap()).unwrap(), Vec::new());
        store.remove(&w1, &Id::new("op1").unwrap()).unwrap();
        assert_eq!(store.list(&w1).unwrap(), Vec::new());
    }

    fn location(names: &[&str]) -> Location {
        let segments = names.iter().map(|name| scryne_protocol::types::Name::utf8(*name)).collect();
        Location { workspace_id: Id::new("w1").unwrap(), root_id: Id::new("root1").unwrap(), segments }
    }

    fn entry_operation(state: &str, disposition: &str, extra: &Value) -> Operation {
        let mut value = json!({"operationId":"opE","method":"file.rename","state":state,
            "disposition":disposition,"acceptedAt":"2026-12-09T00:00:00.000Z","retainUntil":null});
        value.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn an_entry_call_is_recorded_whole_and_settled_by_its_outcome() {
        let rename = EntryCall::Rename(FileRename {
            operation_id: Id::new("opE").unwrap(),
            deadline_ms: 60_000,
            location: location(&["a.txt"]),
            to: location(&["sub", "a.txt"]),
            expected_revision: Some(Id::new("rev1").unwrap()),
            replace: Some(true),
            replace_revision: Some(Id::new("rev9").unwrap()),
        });
        let w1 = Id::new("w1").unwrap();
        let mut store = MemoryStore::default();
        assert_eq!(rename.prepare(&mut store, &w1, 7), None);
        let records = store.list(&w1).unwrap();
        assert_eq!((records[0].method.as_str(), records[0].sent_ms), ("file.rename", 7));
        assert_eq!(records[0].params["to"], json!(location(&["sub", "a.txt"])));
        assert_eq!(
            (&records[0].params["expectedRevision"], &records[0].params["replaceRevision"]),
            (&json!("rev1"), &json!("rev9"))
        );
        assert_eq!(records[0].params["deadlineMs"], 60_000);

        assert_eq!(
            rename.settle(&mut store, &w1, &entry_operation("running", "none", &json!({}))),
            EntryOutcome::Running
        );
        assert_eq!(store.list(&w1).unwrap().len(), 1, "kept while running");
        let done = entry_operation(
            "succeeded",
            "committed",
            &json!({"value": {"location": location(&["sub", "a.txt"]), "effect": "renamed", "replaced": true}}),
        );
        let EntryOutcome::Done(EntryDone::Renamed(renamed)) = rename.settle(&mut store, &w1, &done) else {
            panic!("renamed")
        };
        assert!(renamed.replaced);
        assert_eq!(store.list(&w1).unwrap(), Vec::new(), "the outcome is known");
    }

    #[test]
    fn entry_outcomes_tell_conflicts_failures_and_unknowns_apart() {
        let delete = EntryCall::Delete(FileDelete {
            operation_id: Id::new("opE").unwrap(),
            deadline_ms: 60_000,
            location: location(&["a.txt"]),
            expected_revision: None,
            permanent: Some(true),
        });
        assert_eq!(delete.method(), "file.delete");
        let conflict = |details: Value| {
            entry_operation(
                "failed",
                "none",
                &json!({"error": {"code": -32005, "message": "in the way",
                "data": {"kind": "conflict", "retry": "resync", "details": details}}}),
            )
        };
        let exists = delete.judge(&conflict(json!({"location": location(&["b"]), "kind": "directory"})));
        assert!(
            matches!(&exists, EntryOutcome::Conflict { location: Some(at), kind: Some(EntryKind::Directory), revision: None, .. } if *at == location(&["b"])),
            "{exists:?}"
        );
        let changed = delete.judge(&conflict(json!({"revision": "rev2"})));
        assert!(matches!(changed, EntryOutcome::Conflict { kind: None, revision: Some(_), .. }), "{changed:?}");
        let partial = entry_operation(
            "failed",
            "partial",
            &json!({"error": {"code": -32014, "message": "full",
            "data": {"kind": "io", "retry": "never"}}}),
        );
        assert!(matches!(delete.judge(&partial), EntryOutcome::Failed { partial: true, .. }));
        let cancelled = entry_operation(
            "cancelled",
            "none",
            &json!({"error": {"code": -32008, "message": "stopped",
            "data": {"kind": "cancelled", "retry": "never"}}}),
        );
        assert!(matches!(delete.judge(&cancelled), EntryOutcome::Failed { partial: false, .. }));
        assert!(matches!(delete.judge(&entry_operation("unknown", "unknown", &json!({}))), EntryOutcome::Unknown(_)));
        assert!(matches!(delete.judge(&entry_operation("succeeded", "unknown", &json!({}))), EntryOutcome::Unknown(_)));
        // A success whose value is not the method's result is not proof.
        let odd = entry_operation("succeeded", "committed", &json!({"value": {"what": 1}}));
        assert!(matches!(delete.judge(&odd), EntryOutcome::Unknown(_)));
    }

    #[test]
    fn only_internal_errors_and_lookup_rules_leave_a_mutation_open() {
        use scryne_protocol::rpc::ErrorKind;
        assert!(may_have_run(&RpcError::standard(-32603, "panicked")));
        assert!(may_have_run(&RpcError::app(ErrorKind::Deadline, "late")));
        assert!(may_have_run(&RpcError::app(ErrorKind::UnknownOutcome, "unsure")));
        assert!(!may_have_run(&RpcError::app(ErrorKind::Conflict, "changed")));
        assert!(!may_have_run(&RpcError::invalid_params("bogus")));
    }
}
