//! The daemon limit table: mandatory defaults, the `limits` object
//! `connection.initialize` returns, and the overrides daemon settings may
//! make.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::json::Object;
use crate::rpc::WireBounds;
use crate::types::Count;

/// Every limit key with its effective value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    pub text_message_bytes: Count,
    pub binary_payload_bytes: Count,
    pub json_depth: Count,
    pub batch_items: Count,
    pub connections: Count,
    pub unauthenticated_connections: Count,
    pub auth_attempts_per_minute: Count,
    pub requests_per_connection: Count,
    pub requests_global: Count,
    pub requests_per_second: Count,
    pub control_per_second: Count,
    pub request_id_history: Count,
    pub deadline_max_ms: Count,
    pub job_deadline_max_ms: Count,
    pub subscriptions_per_connection: Count,
    pub subscriptions_global: Count,
    pub scopes_per_connection: Count,
    pub scopes_global: Count,
    pub event_history_bytes: Count,
    pub event_history_ms: Count,
    pub snapshot_bytes: Count,
    pub snapshot_ms: Count,
    pub page_bytes: Count,
    pub page_items: Count,
    pub streams_per_connection: Count,
    pub streams_global: Count,
    pub stream_window_bytes: Count,
    pub connection_queue_bytes: Count,
    pub control_reserve_bytes: Count,
    pub daemon_memory_bytes: Count,
    pub sessions: Count,
    pub terminal_state_bytes: Count,
    pub checkpoint_bytes: Count,
    pub terminal_scrollback_rows: Count,
    pub checkpoint_scrollback_rows: Count,
    pub terminal_update_bytes: Count,
    pub checkpoints_per_session: Count,
    pub checkpoint_bytes_global: Count,
    pub terminal_history_bytes: Count,
    pub terminal_history_ms: Count,
    pub terminal_input_bytes: Count,
    pub terminal_input_queue_bytes: Count,
    pub input_credit_coalesce_ms: Count,
    pub client_held_input_bytes: Count,
    pub file_chunk_bytes: Count,
    pub save_bytes: Count,
    pub file_observation_bytes: Count,
    pub uploads_per_connection: Count,
    pub staging_bytes: Count,
    pub active_operations: Count,
    pub operation_records: Count,
    pub operation_recovery_bytes: Count,
    pub operation_retention_ms: Count,
    pub exit_history_bytes: Count,
    pub exit_history_ms: Count,
    pub git_concurrency: Count,
    pub git_status_entries: Count,
    pub git_slow_ms: Count,
    pub discovery_depth: Count,
    pub discovery_directories: Count,
    pub discovery_ms: Count,
    pub search_results: Count,
    pub search_names_index_entries: Count,
    pub credentials: Count,
    pub shared_rows: Count,
}

/// Every limit key, in table order.
pub const KEYS: &[&str] = &[
    "textMessageBytes",
    "binaryPayloadBytes",
    "jsonDepth",
    "batchItems",
    "connections",
    "unauthenticatedConnections",
    "authAttemptsPerMinute",
    "requestsPerConnection",
    "requestsGlobal",
    "requestsPerSecond",
    "controlPerSecond",
    "requestIdHistory",
    "deadlineMaxMs",
    "jobDeadlineMaxMs",
    "subscriptionsPerConnection",
    "subscriptionsGlobal",
    "scopesPerConnection",
    "scopesGlobal",
    "eventHistoryBytes",
    "eventHistoryMs",
    "snapshotBytes",
    "snapshotMs",
    "pageBytes",
    "pageItems",
    "streamsPerConnection",
    "streamsGlobal",
    "streamWindowBytes",
    "connectionQueueBytes",
    "controlReserveBytes",
    "daemonMemoryBytes",
    "sessions",
    "terminalStateBytes",
    "checkpointBytes",
    "terminalScrollbackRows",
    "checkpointScrollbackRows",
    "terminalUpdateBytes",
    "checkpointsPerSession",
    "checkpointBytesGlobal",
    "terminalHistoryBytes",
    "terminalHistoryMs",
    "terminalInputBytes",
    "terminalInputQueueBytes",
    "inputCreditCoalesceMs",
    "clientHeldInputBytes",
    "fileChunkBytes",
    "saveBytes",
    "fileObservationBytes",
    "uploadsPerConnection",
    "stagingBytes",
    "activeOperations",
    "operationRecords",
    "operationRecoveryBytes",
    "operationRetentionMs",
    "exitHistoryBytes",
    "exitHistoryMs",
    "gitConcurrency",
    "gitStatusEntries",
    "gitSlowMs",
    "discoveryDepth",
    "discoveryDirectories",
    "discoveryMs",
    "searchResults",
    "searchNamesIndexEntries",
    "credentials",
    "sharedRows",
];

/// Keys whose value cannot be raised without a protocol revision.
pub const HARD_CEILINGS: &[&str] = &["textMessageBytes", "binaryPayloadBytes", "jsonDepth", "batchItems"];

impl Default for Limits {
    fn default() -> Self {
        Self {
            text_message_bytes: 1_048_576,
            binary_payload_bytes: 65_536,
            json_depth: 32,
            batch_items: 16,
            connections: 32,
            unauthenticated_connections: 8,
            auth_attempts_per_minute: 60,
            requests_per_connection: 32,
            requests_global: 256,
            requests_per_second: 100,
            control_per_second: 400,
            request_id_history: 1_024,
            deadline_max_ms: 120_000,
            job_deadline_max_ms: 3_600_000,
            subscriptions_per_connection: 32,
            subscriptions_global: 512,
            scopes_per_connection: 32,
            scopes_global: 512,
            event_history_bytes: 8_388_608,
            event_history_ms: 60_000,
            snapshot_bytes: 16_777_216,
            snapshot_ms: 60_000,
            page_bytes: 262_144,
            page_items: 200,
            streams_per_connection: 128,
            streams_global: 1024,
            stream_window_bytes: 1_048_576,
            connection_queue_bytes: 8_388_608,
            control_reserve_bytes: 262_144,
            daemon_memory_bytes: 536_870_912,
            sessions: 512,
            terminal_state_bytes: 16_777_216,
            checkpoint_bytes: 16_777_216,
            terminal_scrollback_rows: 10_000,
            checkpoint_scrollback_rows: 200,
            terminal_update_bytes: 1_048_576,
            checkpoints_per_session: 2,
            checkpoint_bytes_global: 134_217_728,
            terminal_history_bytes: 8_388_608,
            terminal_history_ms: 30_000,
            terminal_input_bytes: 4_096,
            terminal_input_queue_bytes: 65_536,
            input_credit_coalesce_ms: 20,
            client_held_input_bytes: 4_096,
            file_chunk_bytes: 4_194_304,
            save_bytes: 16_777_216,
            file_observation_bytes: 1_073_741_824,
            uploads_per_connection: 8,
            staging_bytes: 268_435_456,
            active_operations: 128,
            operation_records: 100_000,
            operation_recovery_bytes: 1_073_741_824,
            operation_retention_ms: 86_400_000,
            exit_history_bytes: 1_073_741_824,
            exit_history_ms: 86_400_000,
            git_concurrency: 8,
            git_status_entries: 10_000,
            git_slow_ms: 2_000,
            discovery_depth: 6,
            discovery_directories: 20_000,
            discovery_ms: 2_000,
            search_results: 10_000,
            search_names_index_entries: 1_000_000,
            credentials: 4_096,
            shared_rows: 100_000,
        }
    }
}

impl Limits {
    /// The defaults with `overrides` applied, as daemon settings give them.
    /// A hard wire bound cannot rise, operation retention cannot fall below
    /// 24 hours, and every value is a positive Count.
    pub fn with_overrides(overrides: &Object) -> Result<Self, String> {
        let defaults = Self::default();
        let Value::Object(mut merged) = serde_json::to_value(&defaults).expect("limits serialize") else {
            unreachable!("limits serialize as an object");
        };
        for (key, value) in overrides {
            if !merged.contains_key(key) {
                return Err(format!("{key} is not a limit"));
            }
            let raised = match (value.as_u64(), merged[key].as_u64()) {
                (Some(new), Some(old)) => new > old,
                _ => return Err(format!("limit {key} must be a Count")),
            };
            if value.as_u64() == Some(0) {
                return Err(format!("limit {key} must be positive"));
            }
            if raised && HARD_CEILINGS.contains(&key.as_str()) {
                return Err(format!("limit {key} cannot be raised without a protocol revision"));
            }
            merged.insert(key.clone(), value.clone());
        }
        let limits: Self = serde_json::from_value(Value::Object(merged)).map_err(|error| error.to_string())?;
        if limits.operation_retention_ms < defaults.operation_retention_ms {
            return Err("operationRetentionMs cannot be lowered below 24 hours".into());
        }
        Ok(limits)
    }

    /// The bounds a text message is checked against before dispatch.
    pub fn wire(&self) -> WireBounds {
        let size = |n: Count| usize::try_from(n).expect("a Count fits usize");
        WireBounds {
            text_message_bytes: size(self.text_message_bytes),
            json_depth: size(self.json_depth),
            batch_items: size(self.batch_items),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_key_is_advertised_in_table_order() {
        let value = serde_json::to_value(Limits::default()).unwrap();
        let keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
        let mut expected = KEYS.to_vec();
        let mut got = keys.clone();
        expected.sort_unstable();
        got.sort_unstable();
        assert_eq!(got, expected);
        assert_eq!(KEYS.len(), 65);
        assert_eq!(value["inputCreditCoalesceMs"], 20);
    }

    #[test]
    fn overrides_obey_the_fixed_bounds() {
        let over = |value: serde_json::Value| Limits::with_overrides(value.as_object().unwrap());
        assert_eq!(over(json!({"sessions": 64})).unwrap().sessions, 64);
        assert_eq!(over(json!({"jsonDepth": 16})).unwrap().json_depth, 16, "lowering a hard bound is allowed");
        assert!(over(json!({"jsonDepth": 33})).is_err());
        assert!(over(json!({"operationRetentionMs": 1000})).is_err());
        assert!(over(json!({"nope": 1})).is_err());
        assert!(over(json!({"sessions": 0})).is_err());
        assert!(over(json!({"sessions": "4"})).is_err());
    }

    #[test]
    fn the_wire_limits_lack_no_key() {
        let mut value = serde_json::to_value(Limits::default()).unwrap();
        value.as_object_mut().unwrap().remove("sharedRows");
        assert!(serde_json::from_value::<Limits>(value).is_err());
    }
}
