//! Draft recovery: every document in Editing draft, or with a save whose
//! outcome is not known yet, has a record in the client state directory's
//! `recovery/` store, so a crash or a quit loses at most the last moment
//! of typing.
//!
//! A record holds the document's workspace, its place (a host path and,
//! once known, its location; for a draft with no location, a name and a
//! project; or the workspace daemon's settings file), the line separator,
//! the encoding, the base's bytes and version, the draft's text and
//! generation, and any pending save with its submitted bytes. Each is one file, `records/<ID>.record`, written
//! whole to a private temporary file and renamed over the last one, so a
//! crash leaves the last checkpoint or the new one.
//!
//! [`App::checkpoint`] runs on every pass of the event loop with the
//! model's clock: a state transition (a new draft, a save sent or settled,
//! a new base, a rename, a deletion) commits at once; typing commits
//! [`PERIOD`] after the first change not committed yet, however long it
//! goes on, so a checkpoint is never more than two seconds old while
//! changes continue. Quitting flushes every record. A record goes only
//! when its document's current text is confirmed saved, or when the draft
//! is explicitly discarded (Discard, or Take server text in Review);
//! nothing else deletes one.
//!
//! A scratch ([`super::scratch`]) is a record with no location. Its
//! header says `hidden` once its tab is closed, which commits at once; it
//! is restored with no tab, in its project's Scratch group. Records from
//! before scratches had no `hidden` and load as shown.
//!
//! Records fit a [`BUDGET`] of 1 GiB, counting the temporary copy a
//! write makes. A write that fails or would pass the budget leaves the
//! last checkpoint as it was, marks the document Recovery impaired and is
//! tried again each [`PERIOD`]; the document offers Save and Export draft.
//!
//! One `scry tui` per machine holds the store, by an exclusive lock on
//! `recovery/lock` taken with [`File::try_lock`] and held until it exits
//! (the system lets go of it when a process dies). Another instance
//! restores nothing and opens every document read only, saying why.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use scryne_protocol::types::{FileVersion, Id, Location};
use serde::{Deserialize, Serialize};

use super::app::{App, Effect};
use super::buffer::Buffer;
use super::document::{self, Content, DocKey, Document, Saving, Scratch, State};
use super::editing::name_of;
use super::host::Action;
use super::layout::Role;
use super::panels::{ProjectRef, Resource};
use super::saveas::Target;
use crate::run::wall_ms;

/// The most the records may take on disk, with a write's temporary copy.
pub const BUDGET: u64 = 1024 * 1024 * 1024;

/// How long typing waits to be committed after the first change that is
/// not: half the two-second bound, so a slow write still meets it.
pub const PERIOD: Duration = Duration::from_secs(1);

/// What a record file starts with.
const MAGIC: &[u8] = b"scry-recovery 1\n";

/// The only encoding a draft is kept in: the TUI edits UTF-8 text only.
const UTF8: &str = "utf-8";

/// Why a read-only instance changes nothing.
pub const HELD_ELSEWHERE: &str = "another scry tui on this machine holds the drafts";

/// Where a record's document is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub enum Place {
    /// A file at a path on its host: its location once the workspace's
    /// roots said, and the project its tab belongs to.
    #[serde(rename_all = "camelCase")]
    File { path: String, location: Option<Location>, home: Option<String> },
    /// A draft with no location, such as a scratch: a name in a project.
    /// It has no base or revision and is restored without Review.
    #[serde(rename_all = "camelCase")]
    Unsaved { name: String, project: String },
    /// The settings file of the record's workspace's daemon, reached
    /// through `daemon.settingsFile` and `daemon.saveSettings`; its base
    /// holds the revision read.
    Settings,
}

/// A save sent and not known to have ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSave {
    pub operation: Id,
    /// The generation whose text it submitted.
    pub generation: u64,
    pub sent_ms: u64,
    pub bytes: Arc<Vec<u8>>,
    /// Save as's: the file it goes to, which the document becomes once it
    /// is confirmed.
    pub to: Option<Target>,
}

/// One document's record, as committed or restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The workspace's connection name, and its ID when known.
    pub workspace: String,
    pub workspace_id: Option<Id>,
    pub place: Place,
    pub separator: char,
    /// The base: the file's bytes as last read or saved, and their version.
    pub base: Option<(FileVersion, Arc<Vec<u8>>)>,
    pub draft: Arc<str>,
    pub generation: u64,
    /// A new file not created yet, and the folder its first save makes.
    pub new_file: bool,
    pub folder: Option<Location>,
    /// Deleted on its host: Save restores it.
    pub deleted: bool,
    pub pending: Option<PendingSave>,
    /// A scratch whose tab was closed: restored with no tab, listed in its
    /// project's Scratch group.
    pub hidden: bool,
    /// When it was committed, in milliseconds since the Unix epoch.
    pub checkpoint_ms: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PendingHeader {
    operation: Id,
    generation: u64,
    sent_ms: u64,
    length: u64,
    /// Absent in records from before Save as kept its pending save here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to: Option<Target>,
}

/// A record file's first line after [`MAGIC`]; the bytes follow it: the
/// base's, the draft's, then the pending save's.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Header {
    workspace: String,
    workspace_id: Option<Id>,
    place: Place,
    separator: char,
    encoding: String,
    base: Option<FileVersion>,
    base_length: u64,
    generation: u64,
    draft_length: u64,
    new_file: bool,
    folder: Option<Location>,
    deleted: bool,
    pending: Option<PendingHeader>,
    /// Absent in records from before scratches could be closed.
    #[serde(default)]
    hidden: bool,
    checkpoint_ms: u64,
}

fn length(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

impl Record {
    /// The document's key: its workspace and path, or for a draft with no
    /// location its project and name, kept apart from every path.
    pub fn key(&self) -> DocKey {
        match &self.place {
            Place::File { path, .. } => (self.workspace.clone(), path.clone()),
            Place::Unsaved { name, project } => (self.workspace.clone(), document::scratch_path(project, name)),
            Place::Settings => (self.workspace.clone(), document::SETTINGS.to_string()),
        }
    }

    fn header(&self) -> Header {
        Header {
            workspace: self.workspace.clone(),
            workspace_id: self.workspace_id.clone(),
            place: self.place.clone(),
            separator: self.separator,
            encoding: UTF8.into(),
            base: self.base.as_ref().map(|(version, _)| version.clone()),
            base_length: self.base.as_ref().map_or(0, |(_, bytes)| length(bytes)),
            generation: self.generation,
            draft_length: length(self.draft.as_bytes()),
            new_file: self.new_file,
            folder: self.folder.clone(),
            deleted: self.deleted,
            pending: self.pending.as_ref().map(|pending| PendingHeader {
                operation: pending.operation.clone(),
                generation: pending.generation,
                sent_ms: pending.sent_ms,
                length: length(&pending.bytes),
                to: pending.to.clone(),
            }),
            hidden: self.hidden,
            checkpoint_ms: self.checkpoint_ms,
        }
    }

    /// What changes only at a state transition: all but the draft's text,
    /// its generation and the checkpoint's time.
    fn transition(&self) -> String {
        let mut header = self.header();
        header.generation = 0;
        header.draft_length = 0;
        header.checkpoint_ms = 0;
        serde_json::to_string(&header).unwrap_or_default()
    }

    /// The record as its file holds it.
    pub fn encode(&self) -> Vec<u8> {
        let header = serde_json::to_vec(&self.header()).unwrap_or_default();
        let mut bytes = MAGIC.to_vec();
        bytes.extend_from_slice(&header);
        bytes.push(b'\n');
        if let Some((_, base)) = &self.base {
            bytes.extend_from_slice(base);
        }
        bytes.extend_from_slice(self.draft.as_bytes());
        if let Some(pending) = &self.pending {
            bytes.extend_from_slice(&pending.bytes);
        }
        bytes
    }

    /// A record file's contents, or why they are not one.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let rest = bytes.strip_prefix(MAGIC).ok_or("not a recovery record of this version")?;
        let end = rest.iter().position(|byte| *byte == b'\n').ok_or("its header is cut short")?;
        let header: Header =
            serde_json::from_slice(&rest[..end]).map_err(|error| format!("its header is unreadable: {error}"))?;
        if header.encoding != UTF8 {
            return Err(format!("its draft is in {}, which this version does not read", header.encoding));
        }
        let mut body = &rest[end + 1..];
        let mut take = |size: u64| -> Result<Vec<u8>, String> {
            let size = usize::try_from(size).map_err(|_| "a length past this machine's memory")?;
            if body.len() < size {
                return Err("it is cut short".into());
            }
            let (taken, left) = body.split_at(size);
            body = left;
            Ok(taken.to_vec())
        };
        let base_bytes = take(header.base_length)?;
        let draft = String::from_utf8(take(header.draft_length)?).map_err(|_| "its draft is not UTF-8")?;
        let pending = match header.pending {
            Some(pending) => Some(PendingSave {
                operation: pending.operation,
                generation: pending.generation,
                sent_ms: pending.sent_ms,
                bytes: Arc::new(take(pending.length)?),
                to: pending.to,
            }),
            None => None,
        };
        if !body.is_empty() {
            return Err("it is longer than its header says".into());
        }
        if matches!(header.place, Place::Unsaved { .. }) && header.base.is_some() {
            return Err("a draft with no location has a base".into());
        }
        Ok(Self {
            workspace: header.workspace,
            workspace_id: header.workspace_id,
            place: header.place,
            separator: header.separator,
            base: header.base.map(|version| (version, Arc::new(base_bytes))),
            draft: draft.into(),
            generation: header.generation,
            new_file: header.new_file,
            folder: header.folder,
            deleted: header.deleted,
            pending,
            hidden: header.hidden,
            checkpoint_ms: header.checkpoint_ms,
        })
    }

    /// The document it restores, in Editing draft. A file's base came
    /// from an earlier connection, so it is read again before any save,
    /// and that read is Review's candidate; a draft with no location has
    /// nothing to reconcile.
    fn document(self, id: String) -> Document {
        let mut doc = Document::new(self.separator);
        doc.state = State::Editing;
        doc.generation = self.generation;
        doc.buffer = Some(Buffer::new(&self.draft));
        doc.content = self.base.map(|(version, bytes)| {
            let mut content = Content::new(version, bytes.to_vec());
            content.outdated = true;
            content
        });
        doc.new_file = self.new_file;
        doc.folder = self.folder;
        doc.deleted = self.deleted;
        doc.saving = self.pending.map(|pending| Saving {
            operation: pending.operation,
            generation: pending.generation,
            bytes: pending.bytes,
            sent_ms: pending.sent_ms,
            unknown: Some("scry tui ended before its outcome was known; it is looked up on connecting".into()),
            looking: false,
            close: None,
            to: pending.to.map(Box::new),
        });
        doc.recheck = !doc.new_file && !doc.deleted;
        if let Place::Unsaved { name, project } = self.place {
            doc.scratch = Some(Scratch { name, project });
            doc.recheck = false;
        }
        doc.recovery = Some(id);
        doc.restored = true;
        doc
    }
}

/// The store: `recovery/` in the client state directory, held by this
/// instance.
pub struct Store {
    records: PathBuf,
    budget: u64,
    /// Every record file's size, by ID, those not restored included.
    sizes: BTreeMap<String, u64>,
    /// Held until the store is dropped; the system lets go of it when the
    /// process ends however it ends.
    _lock: File,
}

/// How opening the store went.
pub enum Opened {
    /// This instance holds it: its records, and why any could not be read.
    Held { store: Store, records: Vec<(String, Record)>, problems: Vec<String> },
    /// Another instance holds it.
    Busy,
    /// It could not be opened.
    Failed(String),
}

impl Store {
    /// The store's directory in the client state directory `state`.
    pub fn dir(state: &Path) -> PathBuf {
        state.join("recovery")
    }

    /// The directory of record files.
    pub fn records(state: &Path) -> PathBuf {
        Self::dir(state).join("records")
    }

    /// Opens the store of `state` within `budget` bytes: takes its lock,
    /// clears a dead run's partial writes and reads every record.
    pub fn open(state: &Path, budget: u64) -> Opened {
        let dir = Self::dir(state);
        let records = Self::records(state);
        let failed = |what: &str, error: io::Error| Opened::Failed(format!("{what} {}: {error}", dir.display()));
        if let Err(error) = scryned::platform::private_dir(&dir) {
            return failed("the recovery store", error);
        }
        let lock = match OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("lock")) {
            Ok(lock) => lock,
            Err(error) => return failed("the recovery store's lock in", error),
        };
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Opened::Busy,
            Err(TryLockError::Error(error)) => return failed("the recovery store's lock in", error),
        }
        if let Err(error) = scryned::platform::private_dir(&records) {
            return failed("the recovery store's records in", error);
        }
        let entries = match std::fs::read_dir(&records) {
            Ok(entries) => entries,
            Err(error) => return failed("the recovery store's records in", error),
        };
        let mut sizes = BTreeMap::new();
        let mut found = Vec::new();
        let mut problems = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("tmp")) {
                // A write a dead run never finished; the record it was for
                // still has its last checkpoint.
                let _ = std::fs::remove_file(&path);
                continue;
            }
            let Some(id) = name.strip_suffix(".record").filter(|id| Id::new(*id).is_ok()) else { continue };
            sizes.insert(id.to_string(), entry.metadata().map_or(0, |meta| meta.len()));
            match scryned::platform::read_private(&path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| Record::decode(&bytes))
            {
                Ok(record) => found.push((id.to_string(), record)),
                // Kept as it is: nothing but Save or Discard deletes a record.
                Err(reason) => {
                    problems.push(format!("the draft in {} could not be restored: {reason}", path.display()));
                }
            }
        }
        Opened::Held { store: Self { records, budget, sizes, _lock: lock }, records: found, problems }
    }

    /// The bytes the records take now.
    pub fn used(&self) -> u64 {
        self.sizes.values().sum()
    }

    /// Commits a record, replacing its last checkpoint at once; when the
    /// write fails or would pass the budget, the last one stays as it was.
    pub fn write(&mut self, id: &str, record: &Record) -> Result<(), String> {
        let bytes = record.encode();
        let size = length(&bytes);
        // The old file stays until the new one replaces it.
        if self.used().saturating_add(size) > self.budget {
            return Err(format!(
                "its {} would pass the recovery store's {} budget, {} in use",
                size_text(size),
                size_text(self.budget),
                size_text(self.used())
            ));
        }
        let path = self.records.join(format!("{id}.record"));
        scryned::platform::write_private(&path, &bytes).map_err(|error| format!("it could not be written: {error}"))?;
        self.sizes.insert(id.to_string(), size);
        Ok(())
    }

    /// Deletes a record: its draft was saved or discarded.
    pub fn release(&mut self, id: &str) -> Result<(), String> {
        let path = self.records.join(format!("{id}.record"));
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
        self.sizes.remove(id);
        Ok(())
    }
}

/// Bytes as a person reads them.
fn size_text(bytes: u64) -> String {
    const KIB: u64 = 1024;
    match bytes {
        bytes if bytes >= KIB * KIB * KIB => format!("{} GiB", bytes / (KIB * KIB * KIB)),
        bytes if bytes >= KIB * KIB => format!("{} MiB", bytes / (KIB * KIB)),
        bytes if bytes >= KIB => format!("{} KiB", bytes / KIB),
        bytes => format!("{bytes} bytes"),
    }
}

/// Whether this instance keeps drafts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// No store was opened: a test, or a run that keeps nothing.
    #[default]
    Off,
    /// This instance holds the store.
    Held,
    /// Another instance holds it: documents open read only.
    Busy,
    /// The store could not be opened.
    Failed(String),
}

/// A record as last committed.
struct Committed {
    transition: String,
    generation: u64,
    place: Place,
}

/// The recovery store as the model uses it: what was committed, what
/// waits, and which records are impaired.
#[derive(Default)]
pub struct Recovery {
    mode: Mode,
    store: Option<Store>,
    /// Commits are written; a snapshot writes none.
    writes: bool,
    committed: BTreeMap<String, Committed>,
    /// The first change not committed yet, by record.
    dirty: BTreeMap<String, Instant>,
    /// Why a record's last write failed, and when it was tried.
    impaired: BTreeMap<String, (String, Instant)>,
    /// Records written, for tests and About.
    commits: u64,
}

/// What a checkpoint did with a record.
enum Commit {
    /// Its last checkpoint has its current text.
    Clean,
    /// Due later.
    Waiting,
    Written,
    /// The write failed; `first` when the record was not impaired before.
    Impaired {
        first: bool,
    },
}

impl Recovery {
    /// The store as opened, and the records to restore. `writes`: commits
    /// are written (a snapshot writes none).
    pub fn new(opened: Opened, writes: bool) -> (Self, Vec<(String, Record)>, Vec<String>) {
        match opened {
            Opened::Held { store, records, problems } => {
                (Self { mode: Mode::Held, store: Some(store), writes, ..Self::default() }, records, problems)
            }
            Opened::Busy => (Self { mode: Mode::Busy, ..Self::default() }, Vec::new(), Vec::new()),
            Opened::Failed(reason) => (Self { mode: Mode::Failed(reason), ..Self::default() }, Vec::new(), Vec::new()),
        }
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    /// Records written so far.
    pub fn commits(&self) -> u64 {
        self.commits
    }

    /// Why documents are read only here, when another instance holds the
    /// drafts.
    pub fn read_only(&self) -> Option<String> {
        (self.mode == Mode::Busy).then(|| HELD_ELSEWHERE.to_string())
    }

    fn writing(&self) -> bool {
        self.mode == Mode::Held && self.writes && self.store.is_some()
    }

    /// Whether drafts outlive this run; why not when they do not.
    pub fn keeps_drafts(&self) -> Result<(), String> {
        match &self.mode {
            Mode::Held if !self.writes => Err("a snapshot keeps no drafts".into()),
            Mode::Held => match self.impaired.values().next() {
                Some((reason, _)) => Err(format!("Recovery impaired: {reason}")),
                None => Ok(()),
            },
            Mode::Off => Err("this run keeps no drafts after it quits".into()),
            Mode::Busy => Err(format!("{HELD_ELSEWHERE}, so this one keeps none")),
            Mode::Failed(reason) => Err(format!("drafts are not kept: {reason}")),
        }
    }

    /// Why a record's last write failed, while it is impaired.
    pub fn impaired(&self, id: Option<&String>) -> Option<&str> {
        self.impaired.get(id?).map(|(reason, _)| reason.as_str())
    }

    /// When the next commit is due.
    pub fn due(&self) -> Option<Instant> {
        if !self.writing() {
            return None;
        }
        let waiting = self
            .dirty
            .iter()
            .map(|(id, since)| self.impaired.get(id).map_or(*since + PERIOD, |(_, tried)| *tried + PERIOD));
        waiting.min()
    }

    /// A restored record is committed as it is.
    fn adopt(&mut self, id: &str, record: &Record) {
        let committed =
            Committed { transition: record.transition(), generation: record.generation, place: record.place.clone() };
        self.committed.insert(id.to_string(), committed);
    }

    /// Deletes a record; why it could not be.
    fn release(&mut self, id: &str) -> Result<(), String> {
        self.committed.remove(id);
        self.dirty.remove(id);
        self.impaired.remove(id);
        match self.store.as_mut() {
            Some(store) if self.writes => store.release(id),
            _ => Ok(()),
        }
    }

    /// The place to record: a file's location while it is looked up again
    /// is the one last committed for the same path.
    fn place(&self, id: &str, place: Place) -> Place {
        match (place, self.committed.get(id).map(|committed| &committed.place)) {
            (
                Place::File { path, location: None, home },
                Some(Place::File { path: was, location: Some(location), .. }),
            ) if path == *was => Place::File { path, location: Some(location.clone()), home },
            (place, _) => place,
        }
    }

    /// Commits a record when it is due: at once after a transition,
    /// [`PERIOD`] after its first uncommitted change otherwise, and every
    /// one with `flush`. An impaired record is tried again each period.
    fn commit(&mut self, id: &str, mut record: Record, now: Instant, flush: bool) -> Commit {
        let transition = record.transition();
        let committed = self.committed.get(id);
        let changed = committed.is_none_or(|committed| committed.transition != transition);
        if !changed && committed.is_some_and(|committed| committed.generation == record.generation) {
            self.dirty.remove(id);
            return Commit::Clean;
        }
        let since = *self.dirty.entry(id.to_string()).or_insert(now);
        let mut due = if changed { now } else { since + PERIOD };
        if let Some((_, tried)) = self.impaired.get(id) {
            due = due.max(*tried + PERIOD);
        }
        if !flush && now < due {
            return Commit::Waiting;
        }
        let Some(store) = self.store.as_mut() else { return Commit::Waiting };
        record.checkpoint_ms = wall_ms();
        match store.write(id, &record) {
            Ok(()) => {
                let place = record.place.clone();
                self.committed.insert(id.to_string(), Committed { transition, generation: record.generation, place });
                self.dirty.remove(id);
                self.impaired.remove(id);
                self.commits += 1;
                Commit::Written
            }
            Err(reason) => {
                let first = self.impaired.insert(id.to_string(), (reason, now)).is_none();
                Commit::Impaired { first }
            }
        }
    }
}

/// Whether a document needs a record: a draft, or a save not known to
/// have ended, that was not discarded.
fn wanted(doc: &Document) -> bool {
    !doc.discarded && doc.buffer.is_some() && (doc.state == State::Editing || own_save(doc).is_some())
}

/// A save of the document's own file in flight. Save as's goes to another
/// file: it is kept in the record of a document that has one (its draft's),
/// and alone it needs none, its connection's pending store keeping it.
fn own_save(doc: &Document) -> Option<&Saving> {
    doc.saving.as_ref().filter(|saving| saving.to.is_none())
}

impl App {
    /// Takes the store as opened at launch, restores its records as open
    /// documents in Editing draft, connected or not, and says what it did.
    /// The newest record of a document is restored; an older one of the
    /// same document stays kept until that one is saved or discarded.
    pub fn open_recovery(&mut self, opened: Opened, writes: bool) {
        let (recovery, mut records, mut notes) = Recovery::new(opened, writes);
        *self.recovery_mut() = recovery;
        match self.recovery().mode() {
            Mode::Busy => notes.push(format!("Read only here: {HELD_ELSEWHERE}")),
            Mode::Failed(reason) => notes.push(format!("Drafts are not kept after this run: {reason}")),
            Mode::Off | Mode::Held => {}
        }
        records.sort_by_key(|(_, record)| std::cmp::Reverse(record.checkpoint_ms));
        let focus = self.focus().to_string();
        let mut restored = Vec::new();
        let mut older = 0;
        for (id, record) in records {
            let key = record.key();
            if self.docs().contains_key(&key) {
                older += 1;
                continue;
            }
            self.recovery_mut().adopt(&id, &record);
            let (home, role) = match &record.place {
                Place::File { home, .. } => (home.clone(), Role::Document),
                Place::Unsaved { project, .. } => (Some(project.clone()), Role::Scratch),
                Place::Settings => (None, Role::Document),
            };
            // A scratch closed last time stays in its Scratch group, untold.
            let hidden = record.hidden && role == Role::Scratch;
            self.documents_mut().insert(key.clone(), record.document(id));
            let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
            if hidden {
                // Its record, committed as it closed, outranks a tab the
                // client state kept from before.
                if let Some(tab) = self.panels().find(&resource) {
                    self.close_tab(tab);
                }
                continue;
            }
            if let Some(tab) = self.panels().find(&resource) {
                self.keep(tab);
            } else {
                let home = home.map(|project| ProjectRef { workspace: key.0.clone(), project });
                self.open_resource(resource, role, home, None);
            }
            // A scratch comes back as it was: it has no file to check.
            if role == Role::Document {
                restored.push(name_of(&key.1).to_string());
            }
        }
        // A scratch's tab kept in client state without its record (a run
        // that kept no drafts) has nothing to show.
        let orphans: Vec<u64> = self
            .panels()
            .tabs
            .iter()
            .filter(|tab| match &tab.view {
                Resource::File { workspace, path } => {
                    document::is_scratch(path) && !self.docs().contains_key(&(workspace.clone(), path.clone()))
                }
                _ => false,
            })
            .map(|tab| tab.id)
            .collect();
        for tab in orphans {
            self.close_tab(tab);
        }
        self.return_focus(focus);
        if !restored.is_empty() {
            notes.insert(
                0,
                format!(
                    "Restored {} from the last run: {} · checked against the file once connected",
                    if restored.len() == 1 { "a draft".to_string() } else { format!("{} drafts", restored.len()) },
                    restored.join(", ")
                ),
            );
        }
        if older > 0 {
            notes.push(format!(
                "{older} older draft(s) of documents restored here stay kept; each opens once the newer one is saved or discarded"
            ));
        }
        if !notes.is_empty() {
            let before = self.notice().map(str::to_string);
            self.notify(notes.into_iter().chain(before).collect::<Vec<_>>().join("; "));
        }
    }

    /// Commits the records that are due, at the model's clock; `flush`
    /// commits every one, as quitting does. A document no longer wanting
    /// one (its current text confirmed saved, or its server text taken)
    /// has its record released.
    pub fn checkpoint(&mut self, flush: bool) {
        if !self.recovery().writing() {
            return;
        }
        let now = self.now();
        let mut seen = BTreeSet::new();
        let mut newly = None;
        let mut problems = Vec::new();
        let keys: Vec<DocKey> = self.docs().keys().cloned().collect();
        for key in keys {
            let resource = Resource::File { workspace: key.0.clone(), path: key.1.clone() };
            let tab = self.panels().tabs.iter().find(|tab| tab.view == resource);
            let shown = tab.is_some();
            let home = tab.and_then(|tab| tab.home.as_ref()).map(|home| home.project.clone());
            let workspace_id = self.workspace(&key.0).map(|space| space.workspace_id.clone());
            let Some(doc) = self.documents_mut().get_mut(&key) else { continue };
            if !wanted(doc) {
                if let Some(id) = doc.recovery.take()
                    && let Err(reason) = self.recovery_mut().release(&id)
                {
                    problems.push(format!("the saved draft's recovery record was not removed: {reason}"));
                }
                continue;
            }
            let id = doc.recovery.get_or_insert_with(|| scryned::server::new_id().as_str().to_string()).clone();
            let Some(buffer) = &doc.buffer else { continue };
            seen.insert(id.clone());
            let place = match &doc.scratch {
                Some(scratch) => Place::Unsaved { name: scratch.name.clone(), project: scratch.project.clone() },
                None if document::is_settings(&key.1) => Place::Settings,
                None => Place::File { path: key.1.clone(), location: doc.location.clone(), home },
            };
            let mut record = Record {
                workspace: key.0.clone(),
                workspace_id: workspace_id
                    .or_else(|| doc.location.as_ref().map(|location| location.workspace_id.clone())),
                place,
                separator: doc.separator,
                base: if doc.scratch.is_some() {
                    None
                } else {
                    doc.content.as_ref().map(|content| (content.version.clone(), content.bytes.clone()))
                },
                draft: buffer.text().clone(),
                generation: doc.generation,
                new_file: doc.new_file,
                folder: doc.folder.clone(),
                deleted: doc.deleted,
                // Save as's too, with the file it goes to (016 Draft
                // recovery 1: a record keeps any pending save).
                pending: doc.saving.as_ref().map(|saving| PendingSave {
                    operation: saving.operation.clone(),
                    generation: saving.generation,
                    sent_ms: saving.sent_ms,
                    bytes: saving.bytes.clone(),
                    to: saving.to.as_deref().cloned(),
                }),
                // A scratch with no tab is hidden: closing it asked nothing.
                hidden: doc.scratch.is_some() && !shown,
                checkpoint_ms: 0,
            };
            record.place = self.recovery().place(&id, record.place);
            if let Commit::Impaired { first: true } = self.recovery_mut().commit(&id, record, now, flush) {
                newly.get_or_insert_with(|| key.clone());
            }
        }
        // Documents closed without a Discard keep their records as committed.
        self.recovery_mut().dirty.retain(|id, _| seen.contains(id));
        self.recovery_mut().impaired.retain(|id, _| seen.contains(id));
        if let Some(key) = newly {
            let reason = self
                .documents()
                .get(&key)
                .and_then(|doc| self.recovery().impaired(doc.recovery.as_ref()))
                .unwrap_or_default();
            self.notify(format!(
                "Recovery impaired for {}: {reason}. The last checkpoint is kept; Save, or Export draft (Ctrl+K f p)",
                name_of(&key.1)
            ));
        } else if !problems.is_empty() {
            self.notify(problems.join("; "));
        }
    }

    /// An explicit Discard of a document's draft, as its last view closes:
    /// its record goes now and no other is made for it.
    pub(super) fn discard_draft(&mut self, key: &DocKey) {
        let Some(doc) = self.documents_mut().get_mut(key) else { return };
        doc.discarded = true;
        if let Some(id) = doc.recovery.take()
            && let Err(reason) = self.recovery_mut().release(&id)
        {
            self.notify(format!("Closed; the discarded draft's recovery record was not removed: {reason}"));
        }
    }

    /// Export draft: the draft's text copied out, to this machine's
    /// clipboard or through the terminal, as when recovery cannot keep it.
    pub(super) fn export_draft(&mut self, key: &DocKey) -> Vec<Effect> {
        let Some(text) = self.documents().get(key).and_then(Document::text) else { return Vec::new() };
        let what = format!("the draft of {}", name_of(&key.1));
        vec![Effect::Host(Action::Copy { text: text.to_string(), what })]
    }
}

#[cfg(test)]
mod tests;
