//! Pending-operation records. A mutation is recorded through the host's
//! storage before it is sent, and stays recorded until its outcome is known.
//! Nothing is resent blindly: after a lost reply the client looks the
//! operation up first, and only a lookup that proves the daemon never
//! admitted it allows sending the same request again.

use scryne_protocol::rpc::{Retry, RpcError};
use scryne_protocol::types::{Id, Object, Operation, OperationState};
use serde::{Deserialize, Serialize};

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
