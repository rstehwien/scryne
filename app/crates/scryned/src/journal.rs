//! The operation journal: every mutation's record, persisted before its
//! side effects, kept at least `operationRetentionMs` after its outcome.
//! One JSON line per change, flushed to disk before the change is
//! acknowledged; the file is compacted at each start, and whenever
//! [`COMPACT_BYTES`] more have been written than its records need.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Disposition, Id, Object, Operation, OperationState, Time};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::platform;

/// How far the file may grow past twice its compacted size before it is
/// compacted again.
const COMPACT_BYTES: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    operation: Operation,
    /// The digest of the method and its decoded arguments.
    args: Digest,
    /// When the outcome became terminal, in Unix milliseconds.
    #[serde(default)]
    completed_ms: Option<u64>,
    /// Whether the client released retained recovery data.
    #[serde(default)]
    acked: bool,
}

/// What admission found.
#[derive(Clone, Debug, PartialEq)]
pub enum Admitted {
    /// Newly admitted, persisted and accepted.
    New(Operation),
    /// The retained record of the same request.
    Existing(Operation),
}

/// The bounds the journal enforces.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub retention_ms: u64,
    pub active: usize,
    pub records: usize,
}

pub struct Journal {
    path: PathBuf,
    /// Open for appending; closed while the file is replaced, as Windows
    /// asks, and opened again by the next write if that failed.
    file: Option<File>,
    records: HashMap<Id, Record>,
    bounds: Bounds,
    /// The bytes the last compaction left, and those appended since.
    compacted: usize,
    appended: usize,
}

/// The digest admission compares: the method and the arguments as decoded,
/// so key order and request IDs do not matter.
pub fn args_digest(method: &str, params: &Object) -> Digest {
    let mut text = Vec::new();
    canonical(&json!({"method": method, "params": params}), &mut text);
    Digest::of(&text)
}

fn canonical(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Object(object) => {
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            out.push(b'{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                out.extend(serde_json::to_vec(key).expect("strings serialize"));
                out.push(b':');
                canonical(&object[key], out);
            }
            out.push(b'}');
        }
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                canonical(item, out);
            }
            out.push(b']');
        }
        other => out.extend(serde_json::to_vec(other).expect("scalars serialize")),
    }
}

fn limit(resource: &str, limit: usize) -> RpcError {
    RpcError::app(ErrorKind::Limit, format!("{resource} is full"))
        .with_details(json!({"resource": resource, "limit": limit}))
}

impl Journal {
    /// Opens the journal in `dir`. Work that was active when the daemon
    /// stopped has no proof of completion, so it becomes `unknown`.
    pub fn open(dir: &Path, bounds: Bounds, now_ms: u64) -> io::Result<Self> {
        platform::private_dir(dir)?;
        let path = dir.join("operations.jsonl");
        let mut records = HashMap::new();
        match platform::read_private(&path) {
            Ok(bytes) => {
                // A torn last line was never acknowledged; it is skipped.
                for line in bytes.split(|&b| b == b'\n').filter(|line| !line.is_empty()) {
                    if let Ok(record) = serde_json::from_slice::<Record>(line) {
                        records.insert(record.operation.operation_id.clone(), record);
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        for record in records.values_mut() {
            if !record.operation.state.is_terminal() {
                let operation = &mut record.operation;
                operation.state = OperationState::Unknown;
                operation.disposition = Disposition::Unknown;
                operation.error = Some(
                    RpcError::app(ErrorKind::UnknownOutcome, "The daemon stopped before this operation finished")
                        .with_operation(&operation.operation_id),
                );
                operation.retain_until = Some(Time::from_unix_millis(now_ms + bounds.retention_ms));
                record.completed_ms = Some(now_ms);
            }
        }
        let mut journal = Self { path, file: None, records, bounds, compacted: 0, appended: 0 };
        journal.compact(now_ms)?;
        Ok(journal)
    }

    /// Drops expired records and writes the rest as a new file in the old
    /// one's place, which stays whole if that fails.
    fn compact(&mut self, now_ms: u64) -> io::Result<()> {
        let retention = self.bounds.retention_ms;
        self.records.retain(|_, record| !expired(record, retention, now_ms));
        let mut text = Vec::new();
        for record in self.records.values() {
            text.extend(serde_json::to_vec(record).expect("records serialize"));
            text.push(b'\n');
        }
        self.file = None;
        // Counted from here even when the write fails, so that the next
        // attempt waits for as much again.
        (self.compacted, self.appended) = (text.len(), 0);
        platform::write_private(&self.path, &text)?;
        self.file = Some(self.append()?);
        Ok(())
    }

    fn append(&self) -> io::Result<File> {
        OpenOptions::new().append(true).open(&self.path)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn persist(&mut self, record: &Record) -> io::Result<()> {
        let mut line = serde_json::to_vec(record).expect("records serialize");
        line.push(b'\n');
        let mut file = match self.file.take() {
            Some(file) => file,
            None => self.append()?,
        };
        self.appended += line.len();
        let written = file.write_all(&line).and_then(|()| file.sync_data());
        self.file = Some(file);
        written
    }

    pub fn get(&self, id: &Id) -> Option<&Operation> {
        self.records.get(id).map(|record| &record.operation)
    }

    pub fn active(&self) -> usize {
        self.records.values().filter(|record| !record.operation.state.is_terminal()).count()
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Admits `operation_id` for `method` with arguments `args`, or finds
    /// its retained record. Refusal leaves no record and no effect.
    pub fn admit(&mut self, operation_id: &Id, method: &str, args: Digest, now_ms: u64) -> Result<Admitted, RpcError> {
        if let Some(record) = self.records.get(operation_id) {
            if record.args == args && record.operation.method == method {
                return Ok(Admitted::Existing(record.operation.clone()));
            }
            return Err(RpcError::app(
                ErrorKind::OperationMismatch,
                "This operation ID was used with different arguments",
            )
            .with_operation(operation_id));
        }
        if self.appended > self.compacted + COMPACT_BYTES
            && let Err(error) = self.compact(now_ms)
        {
            crate::log!("compacting the operation journal: {error}");
        }
        if self.active() >= self.bounds.active {
            return Err(limit("activeOperations", self.bounds.active));
        }
        if self.records.len() >= self.bounds.records {
            let retention = self.bounds.retention_ms;
            self.records.retain(|_, record| !expired(record, retention, now_ms));
            if self.records.len() >= self.bounds.records {
                return Err(limit("operationRecords", self.bounds.records));
            }
        }
        let operation = Operation {
            operation_id: operation_id.clone(),
            method: method.to_string(),
            state: OperationState::Accepted,
            disposition: Disposition::None,
            accepted_at: Time::from_unix_millis(now_ms),
            retain_until: None,
            progress: None,
            output: None,
            value: None,
            error: None,
        };
        let record = Record { operation: operation.clone(), args, completed_ms: None, acked: false };
        self.persist(&record).map_err(|error| {
            RpcError::app(ErrorKind::Io, "The operation journal could not be written")
                .with_details(json!({"reason": "journal", "native": error.to_string()}))
        })?;
        self.records.insert(operation_id.clone(), record);
        Ok(Admitted::New(operation))
    }

    /// Records a transition. A terminal outcome is immutable: a later
    /// change to it is ignored and the recorded outcome is returned.
    pub fn record(&mut self, mut operation: Operation, now_ms: u64) -> io::Result<Operation> {
        let Some(current) = self.records.get(&operation.operation_id) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such operation"));
        };
        if current.operation.state.is_terminal() {
            return Ok(current.operation.clone());
        }
        let mut record = current.clone();
        let completed = operation.state.is_terminal().then_some(now_ms);
        if completed.is_some() {
            operation.retain_until = Some(Time::from_unix_millis(now_ms + self.bounds.retention_ms));
        }
        record.operation = operation;
        record.completed_ms = completed;
        self.persist(&record)?;
        let operation = record.operation.clone();
        self.records.insert(operation.operation_id.clone(), record);
        Ok(operation)
    }

    /// Releases a finished operation's retained recovery data; the record
    /// itself stays. A running one still uses what it keeps.
    pub fn ack(&mut self, id: &Id) -> io::Result<bool> {
        let Some(record) = self.records.get(id).filter(|record| record.completed_ms.is_some()) else {
            return Ok(false);
        };
        if !record.acked {
            let mut record = record.clone();
            record.acked = true;
            self.persist(&record)?;
            self.records.insert(id.clone(), record);
        }
        Ok(true)
    }
}

/// A terminal record past its retention. A clock that went back keeps it.
fn expired(record: &Record, retention_ms: u64, now_ms: u64) -> bool {
    record.completed_ms.is_some_and(|done| now_ms >= done && now_ms - done >= retention_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400_000;
    const T0: u64 = 1_795_341_600_000;

    fn bounds() -> Bounds {
        Bounds { retention_ms: DAY, active: 2, records: 3 }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scryned-journal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    fn args(label: &str) -> Digest {
        let mut params = Object::new();
        params.insert("label".into(), label.into());
        args_digest("credential.issue", &params)
    }

    fn finish(journal: &mut Journal, op: &str, now: u64) -> Operation {
        let mut operation = journal.get(&id(op)).unwrap().clone();
        operation.state = OperationState::Succeeded;
        operation.disposition = Disposition::Committed;
        journal.record(operation, now).unwrap()
    }

    #[test]
    fn the_same_request_deduplicates_and_changed_arguments_mismatch() {
        let dir = scratch("dedup");
        let mut journal = Journal::open(&dir, bounds(), T0).unwrap();
        assert!(matches!(journal.admit(&id("op1"), "credential.issue", args("a"), T0), Ok(Admitted::New(_))));
        let done = finish(&mut journal, "op1", T0 + 5);
        assert_eq!(journal.admit(&id("op1"), "credential.issue", args("a"), T0 + 9), Ok(Admitted::Existing(done)));
        let error = journal.admit(&id("op1"), "credential.issue", args("b"), T0 + 9).unwrap_err();
        assert_eq!(error.kind(), Some(ErrorKind::OperationMismatch));
        let mut a = Object::new();
        a.insert("x".into(), 1.into());
        a.insert("y".into(), 2.into());
        let mut b = Object::new();
        b.insert("y".into(), 2.into());
        b.insert("x".into(), 1.into());
        assert_eq!(args_digest("m", &a), args_digest("m", &b), "key order does not matter");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn restart_keeps_outcomes_and_makes_unfinished_work_unknown() {
        let dir = scratch("restart");
        let mut journal = Journal::open(&dir, bounds(), T0).unwrap();
        journal.admit(&id("done"), "credential.issue", args("a"), T0).unwrap();
        finish(&mut journal, "done", T0 + 1);
        journal.admit(&id("cut"), "credential.issue", args("b"), T0).unwrap();
        drop(journal);
        let mut journal = Journal::open(&dir, bounds(), T0 + 100).unwrap();
        assert_eq!(journal.get(&id("done")).unwrap().state, OperationState::Succeeded);
        let cut = journal.get(&id("cut")).unwrap();
        assert_eq!((cut.state, cut.disposition), (OperationState::Unknown, Disposition::Unknown));
        assert_eq!(cut.error.as_ref().unwrap().kind(), Some(ErrorKind::UnknownOutcome));
        let mut late = cut.clone();
        late.state = OperationState::Succeeded;
        assert_eq!(journal.record(late, T0 + 101).unwrap().state, OperationState::Unknown, "terminal is immutable");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn records_outlive_ack_and_expire_only_after_retention() {
        let dir = scratch("retention");
        let mut journal = Journal::open(&dir, bounds(), T0).unwrap();
        journal.admit(&id("op1"), "credential.issue", args("a"), T0).unwrap();
        let done = finish(&mut journal, "op1", T0);
        assert_eq!(done.retain_until.as_ref().unwrap().as_str(), Time::from_unix_millis(T0 + DAY).as_str());
        assert!(journal.ack(&id("op1")).unwrap());
        assert!(!journal.ack(&id("missing")).unwrap());
        drop(journal);
        let journal = Journal::open(&dir, bounds(), T0 + DAY - 1).unwrap();
        assert!(journal.get(&id("op1")).is_some(), "ack does not evict the record");
        drop(journal);
        let journal = Journal::open(&dir, bounds(), T0 - DAY).unwrap();
        assert!(journal.get(&id("op1")).is_some(), "a clock that went back keeps it");
        drop(journal);
        let journal = Journal::open(&dir, bounds(), T0 + DAY).unwrap();
        assert!(journal.get(&id("op1")).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_full_journal_refuses_before_any_record() {
        let dir = scratch("full");
        let mut journal = Journal::open(&dir, bounds(), T0).unwrap();
        journal.admit(&id("a1"), "m", args("a"), T0).unwrap();
        journal.admit(&id("a2"), "m", args("a"), T0).unwrap();
        let error = journal.admit(&id("a3"), "m", args("a"), T0).unwrap_err();
        assert_eq!(error.kind(), Some(ErrorKind::Limit));
        assert!(journal.get(&id("a3")).is_none());
        finish(&mut journal, "a1", T0);
        finish(&mut journal, "a2", T0);
        journal.admit(&id("a3"), "m", args("a"), T0).unwrap();
        let error = journal.admit(&id("a4"), "m", args("a"), T0 + 1).unwrap_err();
        assert_eq!(error.data.unwrap().details.unwrap()["resource"], "operationRecords");
        assert!(matches!(journal.admit(&id("a4"), "m", args("a"), T0 + DAY), Ok(Admitted::New(_))), "expired ones go");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_file_is_compacted_while_the_daemon_runs() {
        let dir = scratch("compact");
        let mut journal = Journal::open(&dir, bounds(), T0).unwrap();
        journal.admit(&id("kept"), "m", args("a"), T0 + 400 * DAY).unwrap();
        // Months of work, each day's records expired by the next.
        let big = "x".repeat(20_000);
        for day in 0..400 {
            let op = format!("op{day}");
            let now = T0 + day * DAY;
            journal.admit(&id(&op), "m", args("a"), now).unwrap();
            let mut operation = journal.get(&id(&op)).unwrap().clone();
            operation.state = OperationState::Succeeded;
            operation.disposition = Disposition::Committed;
            operation.value = Some(json!(big));
            journal.record(operation, now).unwrap();
        }
        let size = std::fs::metadata(journal.path()).unwrap().len();
        assert!(size < 3 * u64::try_from(COMPACT_BYTES).unwrap(), "8 MB of records written, {size} bytes kept");
        assert!(journal.len() <= 3);
        // What it kept and what followed are both read back.
        journal.admit(&id("after"), "m", args("a"), T0 + 401 * DAY).unwrap();
        drop(journal);
        let journal = Journal::open(&dir, bounds(), T0 + 401 * DAY).unwrap();
        assert!(journal.get(&id("kept")).is_some(), "unfinished work is never dropped");
        assert!(journal.get(&id("after")).is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
