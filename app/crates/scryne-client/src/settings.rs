//! A daemon's settings file: `daemon.settingsFile` reads it, and
//! `daemon.saveSettings` saves it as a mutation recorded like any other.
//! The file stays outside every root; clients reach it only through these
//! two methods.

use scryne_protocol::methods::{SaveSettings, SettingsError, SettingsFile, SettingsSaved};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Disposition, Id, Object, Operation, OperationState, Revision};
use serde_json::Value;

use crate::pending::Pending;

/// The method that reads the file; it takes no parameters.
pub const READ: &str = "daemon.settingsFile";

/// Decodes `daemon.settingsFile`'s result: the path, the text, and the
/// revision to save against, null when the file is missing and the text is
/// the daemon's commented example.
pub fn file(result: Value) -> Result<SettingsFile, String> {
    serde_json::from_value(result).map_err(|error| format!("daemon.settingsFile: {error}"))
}

/// One `daemon.saveSettings` call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveCall(pub SaveSettings);

/// How a save ended, for the user.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveOutcome {
    /// Written and applied; the file's new revision.
    Saved(Revision),
    /// The daemon refused the text, where it says; nothing was written.
    Invalid(SettingsError),
    /// The file is not at the revision given: its current one, null when
    /// it is missing. Nothing was written.
    Conflict(Option<Revision>),
    /// It failed otherwise; nothing was written.
    Failed(RpcError),
    /// It may or may not have happened: look, never retry with a new ID.
    Unknown(Box<Operation>),
    /// Not finished yet; look it up again.
    Running,
}

impl SaveCall {
    pub const METHOD: &'static str = "daemon.saveSettings";

    /// Saves `text` over the file at `expected`; null writes only where
    /// there is no file.
    pub fn new(operation_id: Id, deadline_ms: u32, text: String, expected: Option<Revision>) -> Self {
        Self(SaveSettings { operation_id, deadline_ms, text, expected_revision: expected })
    }

    /// The request's parameters.
    pub fn params(&self) -> Object {
        match serde_json::to_value(&self.0).expect("parameters serialize") {
            Value::Object(params) => params,
            _ => unreachable!("parameters are an object"),
        }
    }

    /// The pending record: the method and its whole parameters.
    pub fn record(&self, workspace_id: &Id, sent_ms: u64) -> Pending {
        Pending {
            workspace_id: workspace_id.clone(),
            operation_id: self.0.operation_id.clone(),
            method: Self::METHOD.into(),
            params: self.params(),
            sent_ms,
        }
    }

    /// What an error reply, sent instead of an operation, means: invalid
    /// text with its line and column, or another refusal.
    pub fn refused(error: &RpcError) -> SaveOutcome {
        let details =
            error.data.as_ref().filter(|data| data.kind == ErrorKind::Invalid).and_then(|data| data.details.clone());
        match details.and_then(|details| serde_json::from_value(Value::Object(details)).ok()) {
            Some(invalid) => SaveOutcome::Invalid(invalid),
            None => SaveOutcome::Failed(error.clone()),
        }
    }

    /// What the call's operation means.
    pub fn judge(operation: &Operation) -> SaveOutcome {
        match (operation.state, operation.disposition) {
            (OperationState::Accepted | OperationState::Running, _) => SaveOutcome::Running,
            (OperationState::Unknown, _) | (_, Disposition::Unknown) => {
                SaveOutcome::Unknown(Box::new(operation.clone()))
            }
            (OperationState::Succeeded, _) => {
                match operation.value.clone().and_then(|value| serde_json::from_value::<SettingsSaved>(value).ok()) {
                    Some(saved) => SaveOutcome::Saved(saved.revision),
                    None => SaveOutcome::Unknown(Box::new(operation.clone())),
                }
            }
            (OperationState::Failed | OperationState::Cancelled, _) => {
                let error = operation.error.clone().unwrap_or_else(|| RpcError::app(ErrorKind::Io, "It failed"));
                match error.kind() {
                    Some(ErrorKind::Conflict) => {
                        let details = error.data.as_ref().and_then(|data| data.details.as_ref());
                        let current = details.and_then(|details| details.get("revision")).cloned();
                        SaveOutcome::Conflict(current.and_then(|revision| serde_json::from_value(revision).ok()))
                    }
                    Some(ErrorKind::Invalid) => Self::refused(&error),
                    _ => SaveOutcome::Failed(error),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn operation(extra: &Value) -> Operation {
        let mut value = json!({"operationId":"opS","method":"daemon.saveSettings","disposition":"none",
            "acceptedAt":"2026-12-11T00:00:00.000Z","retainUntil":null});
        value.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_save_is_recorded_whole_and_judged_by_its_outcome() {
        let call = SaveCall::new(Id::new("opS").unwrap(), 10_000, "[env]\nA = \"1\"\n".into(), None);
        let record = call.record(&Id::new("w1").unwrap(), 7);
        assert_eq!(record.method, "daemon.saveSettings");
        assert_eq!(
            Value::Object(record.params),
            json!({"operationId": "opS", "deadlineMs": 10_000,
            "text": "[env]\nA = \"1\"\n", "expectedRevision": null})
        );

        let saved = operation(&json!({"state": "succeeded", "disposition": "committed", "value": {"revision": "sf1"}}));
        assert_eq!(SaveCall::judge(&saved), SaveOutcome::Saved(Id::new("sf1").unwrap()));
        let conflict = operation(&json!({"state": "failed", "error": {"code": -32005, "message": "changed",
            "data": {"kind": "conflict", "retry": "resync", "details": {"revision": "sf2"}}}}));
        assert_eq!(SaveCall::judge(&conflict), SaveOutcome::Conflict(Some(Id::new("sf2").unwrap())));
        let absent = operation(&json!({"state": "failed", "error": {"code": -32005, "message": "changed",
            "data": {"kind": "conflict", "retry": "resync", "details": {"revision": null}}}}));
        assert_eq!(SaveCall::judge(&absent), SaveOutcome::Conflict(None), "the file is missing now");
        assert_eq!(SaveCall::judge(&operation(&json!({"state": "running"}))), SaveOutcome::Running);
        assert!(matches!(SaveCall::judge(&operation(&json!({"state": "unknown"}))), SaveOutcome::Unknown(_)));
    }

    #[test]
    fn invalid_text_is_refused_with_its_line_and_column() {
        let error: RpcError = serde_json::from_value(json!({"code": -32602, "message": "invalid",
            "data": {"kind": "invalid", "retry": "never", "details": {"message": "limit sessions must be positive",
            "line": 2, "column": 1}}}))
        .unwrap();
        let expected = SettingsError { message: "limit sessions must be positive".into(), line: 2, column: 1 };
        assert_eq!(SaveCall::refused(&error), SaveOutcome::Invalid(expected));
        let plain = RpcError::invalid_params("text must be a string");
        assert_eq!(SaveCall::refused(&plain), SaveOutcome::Failed(plain.clone()));
    }

    #[test]
    fn the_file_decodes_with_or_without_a_revision() {
        let missing = file(json!({"path": "/c/settings.toml", "text": "# example", "revision": null})).unwrap();
        assert_eq!(missing.revision, None);
        let present = file(json!({"path": "/c/settings.toml", "text": "", "revision": "sf1"})).unwrap();
        assert_eq!(present.revision, Some(Id::new("sf1").unwrap()));
        assert!(file(json!({"path": "/c/settings.toml", "text": ""})).is_err(), "the revision is required");
    }
}
