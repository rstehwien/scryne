//! The light whole-file save and verified downloads.
//!
//! A light save keeps no draft and no cache. Before `file.save` is sent it
//! records the operation ID, target, expected revision and submitted bytes
//! as a [`Pending`] record through the host's storage; when storage refuses,
//! the save is still sent and the user is told its outcome will not survive
//! a restart. The record goes once the outcome is known. On a conflict the
//! user sees their text and the daemon's side by side and picks one; the
//! core never merges.
//!
//! A download assembles `file.read` ranges bound to one revision and checks
//! the whole against the version's digest; any mismatch or conflict
//! discards it. An archive's listing assembles `file.archive` pages bound
//! to one revision the same way, so a client shows what an archive holds
//! without reading it (protocol 0.4).

use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{
    ArchiveEntry, ArchivePage, FileSave, SaveEffect, SaveMode, Saved, UploadOpen, UploadPurpose,
};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{
    Digest, Disposition, FileVersion, Id, Location, Object, Operation, OperationState, Revision, U64,
};
use serde_json::{Value, json};

use crate::pending::{Pending, PendingStore};

/// What the user is told when the pending-save record could not be kept.
pub const NOT_DURABLE: &str = "the save's outcome will not survive a restart: its pending record could not be stored";

/// The key of a pending record that holds the submitted bytes, as hex.
const SUBMITTED: &str = "submitted";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
        text.push(char::from_digit(u32::from(byte >> 4), 16).expect("a nibble"));
        text.push(char::from_digit(u32::from(byte & 15), 16).expect("a nibble"));
        text
    })
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    digits
        .chunks(2)
        .map(|pair| {
            let high = char::from(pair[0]).to_digit(16)?;
            let low = char::from(pair[1]).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        })
        .collect()
}

/// The submitted bytes a pending `file.save` record holds.
pub fn submitted(record: &Pending) -> Option<Vec<u8>> {
    record.params.get(SUBMITTED).and_then(Value::as_str).and_then(unhex)
}

/// One whole-file save of a light client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightSave {
    pub operation_id: Id,
    pub target: Location,
    /// The revision the user observed; `None` creates only if absent.
    pub expected_revision: Option<Revision>,
    pub bytes: Vec<u8>,
    pub sha256: Digest,
}

/// How a save ended, for the user.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Saved {
        version: Box<FileVersion>,
        effect: SaveEffect,
    },
    /// The file is not the one the user saw. `current` is its revision when
    /// the daemon could tell; the user's bytes are still in the save.
    Conflict {
        current: Option<Revision>,
    },
    /// Nothing was written.
    Failed(RpcError),
    /// It may or may not have been written: look at the file, never retry
    /// with a new ID automatically.
    Unknown(Box<Operation>),
    /// Not finished yet; look it up again.
    Running,
}

/// The user's pick on a conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Save my text over the current file, as a new explicit save.
    Mine,
    /// Keep the file as it is now.
    Theirs,
}

impl LightSave {
    pub fn new(operation_id: Id, target: Location, expected_revision: Option<Revision>, bytes: Vec<u8>) -> Self {
        let sha256 = Digest::of(&bytes);
        Self { operation_id, target, expected_revision, bytes, sha256 }
    }

    fn mode(&self) -> SaveMode {
        if self.expected_revision.is_some() { SaveMode::Replace } else { SaveMode::Create }
    }

    fn length(&self) -> U64 {
        U64(u64::try_from(self.bytes.len()).expect("usize fits u64"))
    }

    /// The pending-save record.
    pub fn record(&self, workspace_id: &Id, sent_ms: u64) -> Pending {
        let Value::Object(mut params) = json!({
            "operationId": self.operation_id,
            "target": self.target,
            "mode": self.mode(),
            "expectedRevision": self.expected_revision,
            "sha256": self.sha256,
            "length": self.length(),
        }) else {
            unreachable!("an object")
        };
        params.insert(SUBMITTED.into(), Value::String(hex(&self.bytes)));
        Pending {
            workspace_id: workspace_id.clone(),
            operation_id: self.operation_id.clone(),
            method: "file.save".into(),
            params: Object::from_iter(params),
            sent_ms,
        }
    }

    /// Stores the pending-save record before anything is sent. On a
    /// refusal, the notice to show; the save still goes ahead.
    pub fn prepare<S: PendingStore>(&self, store: &mut S, workspace_id: &Id, sent_ms: u64) -> Option<String> {
        store.put(&self.record(workspace_id, sent_ms)).err().map(|error| format!("{NOT_DURABLE} ({error})"))
    }

    /// Stores the pending-save record of bytes that can be read again
    /// where they came from, as a transfer's: it holds no submitted bytes.
    /// On a refusal, the notice to show; the save still goes ahead.
    pub fn prepare_unkept<S: PendingStore>(&self, store: &mut S, workspace_id: &Id, sent_ms: u64) -> Option<String> {
        let mut record = self.record(workspace_id, sent_ms);
        record.params.remove(SUBMITTED);
        store.put(&record).err().map(|error| format!("{NOT_DURABLE} ({error})"))
    }

    pub fn upload_open(&self) -> UploadOpen {
        UploadOpen { purpose: UploadPurpose::File, length: self.length(), sha256: self.sha256 }
    }

    /// The upload's frames for bytes `from..through` on `stream`, at most
    /// `max_payload` each; the final frame carries the final flag.
    pub fn frames(&self, stream: u32, from: u64, through: u64, max_payload: usize) -> Vec<Vec<u8>> {
        let total = self.length().0;
        let end = through.min(total);
        let mut frames = Vec::new();
        let mut offset = from;
        while offset < end || (total == 0 && frames.is_empty()) {
            let start = usize::try_from(offset).expect("a save fits memory");
            let stop = usize::try_from(end).expect("a save fits memory").min(start + max_payload);
            let last = u64::try_from(stop).expect("usize fits u64") == total;
            frames.push(Frame { stream, offset, last, payload: &self.bytes[start..stop] }.encode());
            offset = u64::try_from(stop).expect("usize fits u64");
        }
        frames
    }

    pub fn save_params(&self, upload_id: Id, deadline_ms: u32) -> FileSave {
        FileSave {
            operation_id: self.operation_id.clone(),
            deadline_ms,
            target: self.target.clone(),
            mode: self.mode(),
            expected_revision: self.expected_revision.clone(),
            upload_id,
            sha256: self.sha256,
            length: self.length(),
        }
    }

    /// Judges the save's operation, and drops the pending record once the
    /// outcome is known: succeeded, failed, or unknown and reported.
    pub fn settle<S: PendingStore>(&self, store: &mut S, workspace_id: &Id, operation: &Operation) -> Outcome {
        let outcome = judge(operation);
        if outcome != Outcome::Running {
            let _ = store.remove(workspace_id, &self.operation_id);
        }
        outcome
    }

    /// The user's pick on a conflict: their text as a new save with a new
    /// operation ID on the file's current revision, or nothing.
    pub fn choose(&self, choice: Choice, operation_id: Id, current: &FileVersion) -> Option<Self> {
        match choice {
            Choice::Mine => {
                Some(Self::new(operation_id, self.target.clone(), Some(current.revision.clone()), self.bytes.clone()))
            }
            Choice::Theirs => None,
        }
    }
}

/// What a save's final operation means.
pub fn judge(operation: &Operation) -> Outcome {
    match operation.state {
        OperationState::Accepted | OperationState::Running => Outcome::Running,
        _ if operation.disposition == Disposition::Unknown => Outcome::Unknown(Box::new(operation.clone())),
        OperationState::Succeeded => match operation.value.clone().map(serde_json::from_value::<Saved>) {
            Some(Ok(saved)) => Outcome::Saved { version: Box::new(saved.version), effect: saved.effect },
            _ => Outcome::Unknown(Box::new(operation.clone())),
        },
        OperationState::Unknown => Outcome::Unknown(Box::new(operation.clone())),
        OperationState::Failed | OperationState::Cancelled => match &operation.error {
            Some(error) if error.kind() == Some(ErrorKind::Conflict) => {
                let current = error
                    .data
                    .as_ref()
                    .and_then(|data| data.details.as_ref())
                    .and_then(|details| details.get("revision"))
                    .and_then(|revision| serde_json::from_value(revision.clone()).ok());
                Outcome::Conflict { current }
            }
            Some(error) => Outcome::Failed(error.clone()),
            None => Outcome::Failed(RpcError::app(ErrorKind::Io, "The save failed")),
        },
    }
}

/// The user's text and the daemon's, line by line in two columns of
/// `width`, with `|` where the lines differ.
pub fn side_by_side(mine: &str, theirs: &str, width: usize) -> String {
    let clip = |line: &str| -> String {
        let mut clipped: String = line.chars().take(width).collect();
        let pad = width - clipped.chars().count();
        clipped.extend(std::iter::repeat_n(' ', pad));
        clipped
    };
    let (left, right): (Vec<&str>, Vec<&str>) = (mine.lines().collect(), theirs.lines().collect());
    let mut out = format!("{} | {}\n", clip("mine"), clip("theirs"));
    for row in 0..left.len().max(right.len()) {
        let (a, b) = (left.get(row).copied(), right.get(row).copied());
        let mark = if a == b { ' ' } else { '|' };
        out.push_str(format!("{} {mark} {}", clip(a.unwrap_or("")), b.unwrap_or("")).trim_end());
        out.push('\n');
    }
    out
}

/// Why a download was discarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Discarded {
    /// A range came back at another revision: the file changed.
    Changed { current: Option<Revision> },
    /// A range was not where it belongs.
    Misplaced,
    /// The assembled bytes do not hash to the version's digest.
    Digest,
}

/// A whole file assembled from ranges bound to one revision.
pub struct Download {
    pub version: FileVersion,
    bytes: Vec<u8>,
}

impl Download {
    pub fn new(version: FileVersion) -> Self {
        Self { version, bytes: Vec::new() }
    }

    /// The next range to read, `(offset, length)`, or `None` when whole.
    pub fn next(&self, chunk: u32) -> Option<(u64, u32)> {
        let have = u64::try_from(self.bytes.len()).expect("usize fits u64");
        let left = self.version.length.0.checked_sub(have).filter(|left| *left > 0)?;
        Some((have, u32::try_from(left.min(u64::from(chunk))).expect("at most a chunk")))
    }

    /// Adds a range read at `version`.
    pub fn push(&mut self, version: &FileVersion, offset: u64, bytes: &[u8]) -> Result<(), Discarded> {
        if version.revision != self.version.revision {
            return Err(Discarded::Changed { current: Some(version.revision.clone()) });
        }
        if offset != u64::try_from(self.bytes.len()).expect("usize fits u64") {
            return Err(Discarded::Misplaced);
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    /// The whole file, if it hashes to the version's digest.
    pub fn finish(self) -> Result<Vec<u8>, Discarded> {
        if u64::try_from(self.bytes.len()).expect("usize fits u64") != self.version.length.0
            || Digest::of(&self.bytes) != self.version.sha256
        {
            return Err(Discarded::Digest);
        }
        Ok(self.bytes)
    }
}

/// An archive's listing assembled from `file.archive` pages bound to one
/// revision: its entries in archive order, and whether the daemon stopped
/// at its bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub version: FileVersion,
    pub entries: Vec<ArchiveEntry>,
    pub truncated: bool,
    /// The cursor of the next page; `None` once the last page is in.
    next: Option<Id>,
}

impl Listing {
    /// A listing whose first page is `page`.
    pub fn new(page: ArchivePage) -> Self {
        Self { version: page.version, entries: page.items, truncated: page.truncated, next: page.next_cursor }
    }

    /// The cursor of the page to read next, `None` when whole.
    pub fn next(&self) -> Option<&Id> {
        self.next.as_ref()
    }

    /// Adds the next page: one at another revision discards the listing.
    pub fn push(&mut self, page: ArchivePage) -> Result<(), Discarded> {
        if page.version.revision != self.version.revision {
            return Err(Discarded::Changed { current: Some(page.version.revision) });
        }
        self.entries.extend(page.items);
        self.truncated |= page.truncated;
        self.next = page.next_cursor;
        Ok(())
    }
}

/// The program a daemon's `unsupported` error names as missing on its
/// host (`file.preview`'s `details.tool`), to be installed there.
pub fn missing_tool(error: &RpcError) -> Option<String> {
    let data = error.data.as_ref().filter(|data| data.kind == ErrorKind::Unsupported)?;
    data.details.as_ref()?.get("tool")?.as_str().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use scryne_protocol::types::Name;

    use super::*;
    use crate::pending::MemoryStore;

    fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    fn target() -> Location {
        Location { workspace_id: id("w1"), root_id: id("root1"), segments: vec![Name::utf8("notes.md")] }
    }

    fn version(revision: &str, bytes: &[u8]) -> FileVersion {
        serde_json::from_value(json!({"file": target(), "revision": revision, "length": bytes.len().to_string(),
            "sha256": Digest::of(bytes), "modifiedAt": null, "mediaType": "text/markdown", "kind": "text",
            "encodingHint": "utf8", "lineEndings": "lf", "nativeId": "1:2", "consistency": "checked"}))
        .unwrap()
    }

    fn operation(state: &str, extra: &Value) -> Operation {
        let mut value = json!({"operationId": "opLight", "method": "file.save", "state": state,
            "disposition": "none", "acceptedAt": "2026-11-22T10:00:00.000Z", "retainUntil": null});
        value.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    }

    /// A store that refuses everything, as a full or locked host store.
    struct Refusing;

    impl PendingStore for Refusing {
        type Error = &'static str;
        fn put(&mut self, _: &Pending) -> Result<(), Self::Error> {
            Err("quota exceeded")
        }
        fn remove(&mut self, _: &Id, _: &Id) -> Result<(), Self::Error> {
            Err("quota exceeded")
        }
        fn list(&self, _: &Id) -> Result<Vec<Pending>, Self::Error> {
            Err("quota exceeded")
        }
    }

    #[test]
    fn the_pending_record_holds_what_a_restart_needs() {
        // Fixture `light-save-pending-record`.
        let save = LightSave::new(id("opLight"), target(), Some(id("rev3")), b"abc".to_vec());
        let mut store = MemoryStore::default();
        assert_eq!(save.prepare(&mut store, &id("w1"), 7), None);
        let records = store.list(&id("w1")).unwrap();
        let record = &records[0];
        assert_eq!((record.method.as_str(), &record.operation_id), ("file.save", &id("opLight")));
        assert_eq!(record.params["expectedRevision"], "rev3");
        assert_eq!(record.params["target"], json!(target()));
        assert_eq!(record.params["sha256"], json!(Digest::of(b"abc")));
        assert_eq!(submitted(record).unwrap(), b"abc");
        // The upload and the save the fixture shows.
        let open = serde_json::to_value(save.upload_open()).unwrap();
        assert_eq!(open, json!({"purpose": "file", "length": "3", "sha256": Digest::of(b"abc")}));
        let frames = save.frames(5, 0, 65_536, 65_536);
        assert_eq!(frames, [hex_frame("01010000000000050000000000000000616263")]);
        let params = serde_json::to_value(save.save_params(id("uLight"), 10_000)).unwrap();
        assert_eq!(params["mode"], "replace");
        assert_eq!(params["uploadId"], "uLight");
        // Killed before the reply: the lookup finds it succeeded, and the
        // record goes.
        let done = operation(
            "succeeded",
            &json!({"disposition": "committed",
            "value": {"version": version("rev4", b"abc"), "effect": "written"}}),
        );
        let outcome = save.settle(&mut store, &id("w1"), &done);
        assert!(matches!(outcome, Outcome::Saved { effect: SaveEffect::Written, .. }), "{outcome:?}");
        assert_eq!(store.list(&id("w1")).unwrap(), Vec::new());
    }

    #[test]
    fn a_transfer_save_records_no_bytes() {
        let save = LightSave::new(id("opT"), target(), None, b"from the source".to_vec());
        let mut store = MemoryStore::default();
        assert_eq!(save.prepare_unkept(&mut store, &id("w1"), 7), None);
        let records = store.list(&id("w1")).unwrap();
        assert_eq!((records[0].method.as_str(), &records[0].params["mode"]), ("file.save", &json!("create")));
        assert_eq!(records[0].params["sha256"], json!(Digest::of(b"from the source")));
        assert_eq!(submitted(&records[0]), None);
    }

    fn hex_frame(text: &str) -> Vec<u8> {
        unhex(text).unwrap()
    }

    #[test]
    fn a_refused_record_still_saves_with_a_notice() {
        // Fixture `light-save-storage-refused`.
        let save = LightSave::new(id("opLight"), target(), Some(id("rev3")), b"abc".to_vec());
        let notice = save.prepare(&mut Refusing, &id("w1"), 7).unwrap();
        assert!(notice.starts_with(NOT_DURABLE) && notice.ends_with("(quota exceeded)"), "{notice}");
        let done = operation("succeeded", &json!({"value": {"version": version("rev4", b"abc"), "effect": "written"}}));
        assert!(matches!(save.settle(&mut Refusing, &id("w1"), &done), Outcome::Saved { .. }));
    }

    #[test]
    fn a_save_with_an_unknown_effect_is_never_said_to_have_written_nothing() {
        for state in ["failed", "cancelled"] {
            let cut = operation(
                state,
                &json!({"disposition": "unknown",
                "error": {"code": -32000, "message": "stopped", "data": {"kind": "io", "retry": "never"}}}),
            );
            assert_eq!(judge(&cut), Outcome::Unknown(Box::new(cut.clone())), "{state}");
        }
    }

    #[test]
    fn a_conflict_is_a_choice_never_a_merge() {
        let save = LightSave::new(id("op1"), target(), Some(id("rev3")), b"one\nmine\n".to_vec());
        let mut store = MemoryStore::default();
        save.prepare(&mut store, &id("w1"), 1);
        let conflict = operation(
            "failed",
            &json!({"error": {"code": -32005, "message": "Target changed before publication",
            "data": {"kind": "conflict", "retry": "resync", "details": {"revision": "rev4"}}}}),
        );
        assert_eq!(save.settle(&mut store, &id("w1"), &conflict), Outcome::Conflict { current: Some(id("rev4")) });
        assert_eq!(store.list(&id("w1")).unwrap(), Vec::new(), "the outcome is known");
        let shown = side_by_side("one\nmine", "one\ntheirs\nmore", 6);
        assert_eq!(shown, "mine   | theirs\none      one\nmine   | theirs\n       | more\n");
        let current = version("rev4", b"one\ntheirs\nmore\n");
        let again = save.choose(Choice::Mine, id("op2"), &current).unwrap();
        assert_eq!((again.operation_id.as_str(), again.expected_revision.clone()), ("op2", Some(id("rev4"))));
        assert_eq!(again.bytes, save.bytes, "the user's text, unmerged");
        assert_eq!(save.choose(Choice::Theirs, id("op3"), &current), None);
    }

    #[test]
    fn outcomes_of_each_final_state() {
        let save = LightSave::new(id("op1"), target(), None, Vec::new());
        assert_eq!(save.frames(2, 0, 10, 4).len(), 1, "an empty upload is one final frame");
        let mut store = MemoryStore::default();
        save.prepare(&mut store, &id("w1"), 1);
        assert_eq!(save.settle(&mut store, &id("w1"), &operation("running", &json!({}))), Outcome::Running);
        assert_eq!(store.list(&id("w1")).unwrap().len(), 1, "kept while running");
        let unknown = operation("unknown", &json!({"disposition": "committed"}));
        assert!(matches!(save.settle(&mut store, &id("w1"), &unknown), Outcome::Unknown(_)));
        let failed = operation(
            "failed",
            &json!({"error": {"code": -32014, "message": "full",
            "data": {"kind": "io", "retry": "never"}}}),
        );
        assert!(matches!(judge(&failed), Outcome::Failed(error) if error.message == "full"));
        let long = LightSave::new(id("op1"), target(), None, vec![7; 10]);
        let sent = long.frames(2, 4, 8, 3);
        let decoded: Vec<(u64, bool, usize)> = sent
            .iter()
            .map(|bytes| Frame::decode(bytes, 64).map(|frame| (frame.offset, frame.last, frame.payload.len())).unwrap())
            .collect();
        assert_eq!(decoded, [(4, false, 3), (7, false, 1)]);
        assert_eq!(long.frames(2, 8, 100, 3).len(), 1, "the last two bytes, final");
    }

    #[test]
    fn downloads_are_checked_whole() {
        let bytes = b"0123456789";
        let mut download = Download::new(version("r1", bytes));
        assert_eq!(download.next(4), Some((0, 4)));
        download.push(&version("r1", bytes), 0, &bytes[..4]).unwrap();
        assert_eq!(download.next(4), Some((4, 4)));
        assert_eq!(download.push(&version("r1", bytes), 0, b"x"), Err(Discarded::Misplaced));
        download.push(&version("r1", bytes), 4, &bytes[4..8]).unwrap();
        assert_eq!(download.next(4), Some((8, 2)));
        download.push(&version("r1", bytes), 8, b"89").unwrap();
        assert_eq!(download.next(4), None);
        assert_eq!(download.finish().unwrap(), bytes);
        // A range at another revision, or mixed bytes, discard it all.
        let mut changed = Download::new(version("r1", bytes));
        changed.push(&version("r1", bytes), 0, b"0123").unwrap();
        let other = version("r2", b"0123x56789");
        assert_eq!(changed.push(&other, 4, b"x567"), Err(Discarded::Changed { current: Some(id("r2")) }));
        let mut mixed = Download::new(version("r1", bytes));
        mixed.push(&version("r1", bytes), 0, b"0123x56789").unwrap();
        assert_eq!(mixed.finish(), Err(Discarded::Digest));
    }

    fn page(revision: &str, names: &[&str], next: Option<&str>, truncated: bool) -> ArchivePage {
        serde_json::from_value(json!({"version": version(revision, b"zip"),
            "items": names.iter().map(|name| json!({"segments": [{"encoding": "utf8", "value": name}],
                "kind": "file", "length": "3", "modifiedAt": null})).collect::<Vec<_>>(),
            "nextCursor": next, "snapshotId": "s1", "total": names.len(), "truncated": truncated}))
        .unwrap()
    }

    #[test]
    fn a_listing_is_whole_at_one_revision() {
        let mut listing = Listing::new(page("r1", &["a", "b"], Some("s1-2"), false));
        assert_eq!(listing.next().map(Id::as_str), Some("s1-2"));
        listing.push(page("r1", &["c"], None, true)).unwrap();
        assert_eq!(listing.next(), None);
        let names: Vec<&str> = listing.entries.iter().map(|entry| entry.segments[0].value.as_str()).collect();
        assert_eq!((names, listing.truncated), (vec!["a", "b", "c"], true));
        let mut changed = Listing::new(page("r1", &["a"], Some("s1-1"), false));
        assert_eq!(changed.push(page("r2", &["b"], None, false)), Err(Discarded::Changed { current: Some(id("r2")) }));
    }

    #[test]
    fn a_missing_tool_is_named_by_an_unsupported_error_only() {
        let error = |kind: &str, details: Value| -> RpcError {
            serde_json::from_value(json!({"code": -32012, "message": "no",
                "data": {"kind": kind, "retry": "never", "details": details}}))
            .unwrap()
        };
        assert_eq!(missing_tool(&error("unsupported", json!({"tool": "pdftoppm"}))).as_deref(), Some("pdftoppm"));
        assert_eq!(missing_tool(&error("unsupported", json!({}))), None, "a file with no video or audio");
        assert_eq!(missing_tool(&error("deadline", json!({"tool": "ffmpeg"}))), None, "a tool that hung");
    }
}
