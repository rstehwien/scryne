//! Roots, projects and session membership, launch profiles, the settings
//! view and the launch environment. Roots and projects persist in
//! `state/shared.json`, written before a change is published. Profiles,
//! the settings view, discovery and the launch environment's settings
//! live behind one lock, so a settings reload replaces them together.
//! Profiles are the settings file's, then the detected ones it neither
//! replaces nor excludes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use scryne_protocol::Limits;
use scryne_protocol::events::RowChange;
use scryne_protocol::methods::{
    Detected, GitProgram, ProjectPut, ProjectRemove, ProjectSessions, RootAdd, RootRemove, SessionAt, SessionMetadata,
    SessionMove, SettingsError, TerminalRename,
};
use scryne_protocol::rows::{AttentionValue, NAME_BYTES, ProfileValue, ProjectItem, RootPlatform, RootValue};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Id, META_BYTES, Object, Revision, Row, Time};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::attention::{self, Action};
use crate::environment::{self, Variables};
use crate::git::Discovery;
use crate::server::new_id;
use crate::settings::{Detection, Listener, Settings};
use crate::state::{Hub, put, remove};
use crate::{names, platform};

pub type Rows = BTreeMap<(String, Id), Row>;

#[derive(Serialize, Deserialize)]
struct StoredRoot {
    row: Row,
    path: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    roots: Vec<StoredRoot>,
    projects: Vec<Row>,
    #[serde(default)]
    sessions: Vec<Row>,
    #[serde(default)]
    attention: Vec<Row>,
}

/// Kinds kept in `shared.json`.
fn durable(kind: &str) -> bool {
    matches!(kind, "root" | "project" | "session" | "attention")
}

/// The conflict of an attention action, with what the client missed.
pub fn attention_changed(row: &Row) -> RpcError {
    let status = row.value.get("status").cloned().unwrap_or(Value::Null);
    RpcError::app(ErrorKind::Conflict, "Attention changed")
        .with_details(json!({"revision": row.revision, "status": status}))
}

/// The attention row of `session` at `expected`, or the conflict.
pub fn attention_at<'a>(rows: &'a Rows, session: &Id, expected: &Revision) -> Result<&'a Row, RpcError> {
    let row = rows.get(&("attention".to_string(), session.clone())).ok_or_else(|| not_found("session"))?;
    if &row.revision != expected {
        return Err(attention_changed(row));
    }
    Ok(row)
}

pub struct Workspace {
    id: Id,
    file: PathBuf,
    limits: Limits,
    /// The settings the daemon started with: listeners, allowed origins
    /// and limits keep these until the next start.
    started: Settings,
    /// The address each started listener bound, in their order; `None` for
    /// one that did not start. Set once the listeners are bound.
    bound: OnceLock<Vec<Option<SocketAddr>>>,
    /// Each root's canonical native path.
    paths: Mutex<HashMap<Id, PathBuf>>,
    initial: Vec<Row>,
    live: Mutex<Live>,
}

/// What a settings reload replaces, together.
struct Live {
    /// The settings file's profile rows, in its order.
    configured: Vec<Row>,
    detection: Detection,
    /// The rows of every catalog entry the last detection found.
    found: Vec<Row>,
    /// Every listed profile: the settings file's, then the detected ones.
    profiles: Vec<Row>,
    /// The effective settings, secrets omitted.
    view: Object,
    discovery: Discovery,
    environment: Arc<Capture>,
    /// `git.path`, as the settings last applied give it.
    git: Option<PathBuf>,
    /// The last reload's refusal, cleared by a valid file.
    error: Option<SettingsError>,
    /// Keys whose file value waits for the next start.
    pending_restart: Vec<String>,
}

/// One launch environment: the login shell's, with `env` applied and
/// `scrubEnv` removed, captured on first use.
struct Capture {
    env: Vec<(String, String)>,
    scrub_env: Vec<String>,
    variables: OnceLock<Arc<Variables>>,
}

impl Capture {
    fn new(settings: &Settings) -> Arc<Self> {
        Arc::new(Self { env: settings.env.clone(), scrub_env: settings.scrub_env.clone(), variables: OnceLock::new() })
    }
}

/// Whether `file` names, on `running`'s host, the port `running` bound
/// at `address` when it asked for port 0.
fn pinned(running: &Listener, file: &Listener, address: SocketAddr) -> bool {
    match (running.address.rsplit_once(':'), file.address.rsplit_once(':')) {
        (Some((host, "0")), Some((file_host, port))) => {
            host == file_host && port.parse::<u16>().is_ok_and(|port| port == address.port())
        }
        _ => false,
    }
}

/// Profile rows in the given order. A row's revision is its value's
/// digest, so an unchanged profile keeps its revision, and a detected one's
/// changes with the program it found.
fn profile_rows(profiles: &[(Id, ProfileValue)]) -> Vec<Row> {
    profiles
        .iter()
        .map(|(id, value)| Row {
            kind: "profile".into(),
            id: id.clone(),
            revision: revision_of(value),
            value: object(value),
        })
        .collect()
}

/// The listed profiles: the settings file's, then each detected one that
/// detection is on for, no settings profile replaces and no exclusion
/// names.
fn listed(configured: &[Row], detection: &Detection, found: &[Row]) -> Vec<Row> {
    let mut rows = configured.to_vec();
    if detection.enabled {
        rows.extend(
            found
                .iter()
                .filter(|row| !configured.iter().any(|kept| kept.id == row.id) && !detection.exclude.contains(&row.id))
                .cloned(),
        );
    }
    rows
}

/// The changes that make the hub's profile rows `profiles`.
fn profile_changes(rows: &Rows, profiles: &[Row]) -> Vec<RowChange> {
    let mut changes: Vec<RowChange> = rows
        .values()
        .filter(|row| row.kind == "profile" && !profiles.iter().any(|kept| kept.id == row.id))
        .map(|row| remove("profile", &row.id))
        .collect();
    changes.extend(
        profiles
            .iter()
            .filter(|row| rows.get(&("profile".to_string(), row.id.clone())) != Some(row))
            .map(|row| put(row.clone())),
    );
    changes
}

/// The IDs of the detected rows among `profiles`.
fn detected_ids(profiles: &[Row]) -> Vec<Id> {
    profiles
        .iter()
        .filter(|row| row.value.get("origin") == Some(&json!("detected")))
        .map(|row| row.id.clone())
        .collect()
}

fn revision_of(value: &impl Serialize) -> Revision {
    let digest = Digest::of(serde_json::to_string(value).expect("values serialize").as_bytes()).hex();
    Id::new(format!("rv{}", &digest[..16])).expect("hex is an Id")
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn conflict(message: &str, current: Option<&Row>) -> RpcError {
    let error = RpcError::app(ErrorKind::Conflict, message);
    match current {
        Some(row) => error.with_details(json!({"revision": row.revision})),
        None => error,
    }
}

fn not_found(what: &str) -> RpcError {
    RpcError::app(ErrorKind::NotFound, format!("No such {what}"))
}

fn object(value: &impl Serialize) -> Object {
    match serde_json::to_value(value).expect("values serialize") {
        Value::Object(object) => object,
        _ => unreachable!("row values are objects"),
    }
}

/// The current row of `kind`/`id` at `expected`, or the reason not.
fn current<'a>(rows: &'a Rows, kind: &str, id: &Id, expected: &Revision) -> Result<&'a Row, RpcError> {
    let row = rows.get(&(kind.to_string(), id.clone())).ok_or_else(|| not_found(kind))?;
    if &row.revision != expected {
        return Err(conflict(&format!("The {kind} changed"), Some(row)));
    }
    Ok(row)
}

/// The sessions whose `projectId` is `project`.
fn members<'a>(rows: &'a Rows, project: &Id) -> Vec<&'a Row> {
    rows.values().filter(|row| row.kind == "session" && row.value.get("projectId") == Some(&json!(project))).collect()
}

fn with_value(row: &Row, key: &str, value: Value) -> Row {
    let mut value_object = row.value.clone();
    value_object.insert(key.to_string(), value);
    Row { kind: row.kind.clone(), id: row.id.clone(), revision: new_id(), value: value_object }
}

impl Workspace {
    /// Loads the durable rows and derives profile rows and the settings view.
    pub fn open(workspace_id: Id, state: &Path, settings: &Settings) -> io::Result<Self> {
        let file = state.join("shared.json");
        let stored: Stored = match platform::read_private(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(invalid)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Stored::default(),
            Err(error) => return Err(error),
        };
        let mut paths = HashMap::new();
        let mut initial = Vec::new();
        for root in stored.roots {
            let path = names::decode_path(&root.path).ok_or_else(|| invalid("a root path is not encoded"))?;
            let mut row = root.row;
            let exists = path.is_dir();
            if row.value.get("exists") != Some(&json!(exists)) {
                row = with_value(&row, "exists", json!(exists));
            }
            paths.insert(row.id.clone(), path);
            initial.push(row);
        }
        initial.extend(stored.projects);
        let histories = state.join("terminals");
        let mut lost = HashSet::new();
        for row in stored.sessions {
            let row = Self::restarted(row, &histories);
            if row.value.get("state").and_then(Value::as_str) == Some("lost") {
                lost.insert(row.id.clone());
            }
            initial.push(row);
        }
        // Attention keeps its read and dismissed state across a restart; a
        // lost session's says no more than the daemon knows.
        initial
            .extend(stored.attention.into_iter().map(|row| if lost.contains(&row.id) { Self::lost(row) } else { row }));
        let configured = profile_rows(&settings.profiles);
        initial.extend(configured.iter().cloned());
        let live = Live {
            profiles: configured.clone(),
            configured,
            detection: settings.detection.clone(),
            found: Vec::new(),
            view: Self::view(settings, settings),
            discovery: Self::discovery_of(settings, &settings.limits)?,
            environment: Capture::new(settings),
            git: settings.git.clone(),
            error: None,
            pending_restart: Vec::new(),
        };
        Ok(Self {
            id: workspace_id,
            file,
            limits: settings.limits.clone(),
            started: settings.clone(),
            bound: OnceLock::new(),
            paths: Mutex::new(paths),
            initial,
            live: Mutex::new(live),
        })
    }

    fn discovery_of(settings: &Settings, limits: &Limits) -> io::Result<Discovery> {
        Discovery::parse(settings.raw.get("discovery"), limits).map_err(invalid)
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().expect("settings lock")
    }

    /// A session row as a new daemon finds it: a process the last daemon
    /// ran cannot be proved alive, so it is lost; an exited session keeps
    /// its history only while the final screen file exists.
    fn restarted(row: Row, histories: &Path) -> Row {
        let state = row.value.get("state").and_then(Value::as_str).unwrap_or("lost");
        let kept = histories.join(format!("{}.screen", row.id.as_str())).is_file();
        let mut value = row.value.clone();
        if state != "exited" {
            value.insert("state".into(), json!("lost"));
        }
        let generation = value.get("control").and_then(|c| c.get("generation")).cloned().unwrap_or(json!("0"));
        value.insert("control".into(), json!({"generation": generation, "holder": null, "leaseRemainingMs": 0}));
        value.insert("history".into(), json!(if state == "exited" && kept { "available" } else { "unavailable" }));
        if value == row.value { row } else { Row { revision: new_id(), value, ..row } }
    }

    /// A lost session's attention row: what the process was doing or
    /// waiting for went with it, so working and `needs*` become `unknown`,
    /// read, with source `exit` and no message. A completion or an error,
    /// which happened, is kept, and so is `since`: when the process was
    /// lost is not known.
    fn lost(row: Row) -> Row {
        let status = row.value.get("status").and_then(Value::as_str);
        if !matches!(status, Some("working" | "needsPermission" | "needsInput" | "needsAuth")) {
            return row;
        }
        let mut value = row.value.clone();
        value.insert("status".into(), json!("unknown"));
        value.insert("source".into(), json!("exit"));
        value.insert("unread".into(), json!(false));
        value.insert("message".into(), Value::Null);
        Row { revision: new_id(), value, ..row }
    }

    /// The daemon's state directory.
    pub fn state_dir(&self) -> PathBuf {
        self.file.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    /// The rows the hub starts with.
    pub fn initial_rows(&self) -> Vec<Row> {
        self.initial.clone()
    }

    /// Effective settings without secrets: env values are omitted. The
    /// listeners, origins and limits are the ones `running` started with;
    /// the rest is `file`'s.
    fn view(running: &Settings, file: &Settings) -> Object {
        let listeners: Vec<Value> = running
            .listeners
            .iter()
            .map(|listener| match &listener.certificate {
                None => json!({"address": listener.address}),
                Some((certificate, key)) => json!({"address": listener.address,
                    "certificateFile": certificate.display().to_string(), "keyFile": key.display().to_string()}),
            })
            .collect();
        let profiles: serde_json::Map<String, Value> =
            file.profiles.iter().map(|(id, value)| (id.as_str().to_string(), Value::Object(object(value)))).collect();
        let env: Vec<&String> = file.env.iter().map(|(name, _)| name).collect();
        let mut view = Object::new();
        view.insert("listeners".into(), json!(listeners));
        view.insert("allowedOrigins".into(), json!(running.allowed_origins));
        view.insert("limits".into(), json!(running.limits));
        view.insert("discovery".into(), file.raw.get("discovery").cloned().unwrap_or_else(|| json!({})));
        view.insert("profiles".into(), Value::Object(profiles));
        view.insert(
            "profileDetection".into(),
            json!({"enabled": file.detection.enabled, "exclude": file.detection.exclude}),
        );
        view.insert("env".into(), json!(env));
        view.insert("scrubEnv".into(), json!(file.scrub_env));
        view.insert("git".into(), file.raw.get("git").cloned().unwrap_or_else(|| json!({})));
        view
    }

    /// `daemon.settings`: the effective settings, the last reload's
    /// refusal, the keys waiting for a restart and `git`, the program the
    /// daemon resolved, with a revision that changes with any of them.
    pub fn settings(&self, git: Option<GitProgram>) -> scryne_protocol::methods::Settings {
        let live = self.live();
        let revision = revision_of(&json!({"settings": live.view, "error": live.error,
            "pendingRestart": live.pending_restart, "git": git}));
        scryne_protocol::methods::Settings {
            settings: live.view.clone(),
            revision,
            error: live.error.clone(),
            pending_restart: live.pending_restart.clone(),
            git,
        }
    }

    /// `git.path`, as the settings last applied give it.
    pub fn git_setting(&self) -> Option<PathBuf> {
        self.live().git.clone()
    }

    /// The repository walk's bounds, as the settings last applied give them.
    pub fn discovery(&self) -> Discovery {
        self.live().discovery.clone()
    }

    /// The launch environment, captured on first use. Blocking: a login
    /// shell may take seconds. A reload that changes `env` or `scrubEnv`
    /// starts a new capture; launches before it ends wait for it.
    pub fn environment(&self) -> Arc<Variables> {
        let capture = Arc::clone(&self.live().environment);
        let variables = capture.variables.get_or_init(|| {
            let shell = environment::shell();
            Arc::new(environment::capture(Path::new(&shell), &capture.env, &capture.scrub_env))
        });
        Arc::clone(variables)
    }

    /// Every listed profile: the settings file's in its order, then the
    /// detected ones.
    pub fn profiles(&self) -> Vec<Row> {
        self.live().profiles.clone()
    }

    /// Detects the catalog's programs in the launch environment and lists
    /// them, through the journal, with the settings applied when the rows
    /// are committed. Blocking: it waits for the environment's capture.
    /// Returns the detected profiles that appeared and went.
    pub fn detect(&self, hub: &Hub, now_ms: impl FnOnce() -> u64) -> Result<Detected, RpcError> {
        let enabled = self.live().detection.enabled;
        let found = if enabled {
            {
                let shell = environment::shell();
                profile_rows(&crate::detect::detect(&self.environment(), Some(&shell)))
            }
        } else {
            Vec::new()
        };
        hub.commit(now_ms(), |rows| {
            let mut live = self.live();
            let before = detected_ids(&live.profiles);
            let profiles = listed(&live.configured, &live.detection, &found);
            let after = detected_ids(&profiles);
            let changes = profile_changes(rows, &profiles);
            live.found = found;
            live.profiles = profiles;
            let added = after.iter().filter(|id| !before.contains(id)).cloned().collect();
            let removed = before.into_iter().filter(|id| !after.contains(id)).collect();
            Ok((changes, Detected { added, removed }))
        })
    }

    /// Records the address each started listener bound, in their order.
    pub fn set_bound(&self, addresses: Vec<Option<SocketAddr>>) {
        let _ = self.bound.set(addresses);
    }

    /// Whether `file`'s listeners are the running ones. A listener started
    /// on port 0 whose file address names the port it bound, on the same
    /// host, is unchanged.
    fn same_listeners(&self, file: &[Listener]) -> bool {
        let bound = self.bound.get().map_or(&[][..], Vec::as_slice);
        file.len() == self.started.listeners.len()
            && file.iter().zip(&self.started.listeners).enumerate().all(|(n, (file, running))| {
                file == running
                    || (file.certificate == running.certificate
                        && bound.get(n).copied().flatten().is_some_and(|address| pinned(running, file, address)))
            })
    }

    /// The keys whose value in `file` differs from the running one and
    /// waits for the next start.
    fn waiting(&self, file: &Settings) -> Vec<String> {
        let mut keys = Vec::new();
        if !self.same_listeners(&file.listeners) {
            keys.push("listeners".to_string());
        }
        if file.allowed_origins != self.started.allowed_origins {
            keys.push("allowedOrigins".to_string());
        }
        if file.limits != self.started.limits {
            keys.push("limits".to_string());
        }
        keys
    }

    /// Applies a valid settings file: profile rows change through the
    /// journal, and the view, discovery and environment settings are
    /// replaced with them. True when `env` or `scrubEnv` changed, so the
    /// launch environment must be captured again.
    pub fn apply(&self, hub: &Hub, file: &Settings, now_ms: u64) -> Result<bool, RpcError> {
        let configured = profile_rows(&file.profiles);
        let discovery = Self::discovery_of(file, &self.limits)
            .map_err(|error| RpcError::app(ErrorKind::Io, format!("discovery: {error}")))?;
        let view = Self::view(&self.started, file);
        let pending_restart = self.waiting(file);
        // Under the hub's lock, so `profile.list` and the journal agree.
        hub.commit(now_ms, |rows| {
            let mut live = self.live();
            // The last detection's rows, with the new file's overrides and
            // exclusions; detection itself runs again after.
            let profiles = listed(&configured, &file.detection, &live.found);
            let changes = profile_changes(rows, &profiles);
            let recapture = live.environment.env != file.env || live.environment.scrub_env != file.scrub_env;
            if recapture {
                live.environment = Capture::new(file);
            }
            live.profiles = profiles;
            live.configured = configured;
            live.detection = file.detection.clone();
            live.view = view;
            live.discovery = discovery;
            live.git.clone_from(&file.git);
            live.error = None;
            live.pending_restart = pending_restart;
            Ok((changes, recapture))
        })
    }

    /// Records a settings file the daemon refused; nothing else changes.
    pub fn refuse(&self, error: SettingsError) {
        self.live().error = Some(error);
    }

    pub fn root_path(&self, root: &Id) -> Option<PathBuf> {
        self.paths.lock().expect("paths lock").get(root).cloned()
    }

    /// Writes the durable rows as they will be after `changes`.
    fn persist(&self, rows: &Rows, changes: &[RowChange], paths: &HashMap<Id, PathBuf>) -> Result<(), RpcError> {
        let mut after: Rows = rows.clone();
        for change in changes {
            let key = (change.kind.clone(), change.id.clone());
            match &change.row {
                Some(row) => after.insert(key, row.clone()),
                None => after.remove(&key),
            };
        }
        let kept = after.values().filter(|row| durable(&row.kind)).count();
        if kept > usize::try_from(self.limits.shared_rows).unwrap_or(usize::MAX) {
            return Err(RpcError::app(ErrorKind::Limit, "sharedRows exceeded")
                .with_details(json!({"resource": "sharedRows", "limit": self.limits.shared_rows})));
        }
        let mut stored = Stored::default();
        for row in after.values() {
            match row.kind.as_str() {
                "root" => {
                    let path = paths.get(&row.id).expect("every root has a path");
                    stored.roots.push(StoredRoot { row: row.clone(), path: names::encode_path(path) });
                }
                "project" => stored.projects.push(row.clone()),
                "session" => stored.sessions.push(row.clone()),
                "attention" => stored.attention.push(row.clone()),
                _ => {}
            }
        }
        let bytes = serde_json::to_vec(&stored).expect("rows serialize");
        platform::write_private(&self.file, &bytes)
            .map_err(|error| RpcError::app(ErrorKind::Io, format!("Saving shared state: {error}")))
    }

    /// Refuses a row larger than one page.
    fn bounded(&self, row: &Row) -> Result<(), RpcError> {
        let bytes = serde_json::to_string(row).map_or(usize::MAX, |text| text.len());
        if bytes > usize::try_from(self.limits.page_bytes).unwrap_or(usize::MAX) {
            return Err(RpcError::app(ErrorKind::Limit, "The row would exceed pageBytes")
                .with_details(json!({"resource": "pageBytes", "limit": self.limits.page_bytes})));
        }
        Ok(())
    }

    /// Commits changes from `decide`, persisting durable rows first.
    fn change(
        &self,
        hub: &Hub,
        now_ms: u64,
        decide: impl FnOnce(&Rows, &mut HashMap<Id, PathBuf>) -> Result<(Vec<RowChange>, Value), RpcError>,
    ) -> Result<Value, RpcError> {
        hub.commit(now_ms, |rows| {
            let mut paths = self.paths.lock().expect("paths lock");
            let mut staged = paths.clone();
            let (changes, value) = decide(rows, &mut staged)?;
            for change in &changes {
                if let Some(row) = &change.row {
                    self.bounded(row)?;
                }
            }
            if changes.iter().any(|change| durable(&change.kind)) {
                self.persist(rows, &changes, &staged)?;
            }
            *paths = staged;
            Ok((changes, value))
        })
    }

    /// Commits rows a service owns, such as repositories and the roots
    /// they belong to, as one event; durable rows persist first.
    pub fn commit_rows(
        &self,
        hub: &Hub,
        now_ms: u64,
        decide: impl FnOnce(&Rows) -> Result<Vec<RowChange>, RpcError>,
    ) -> Result<(), RpcError> {
        self.change(hub, now_ms, |rows, _| Ok((decide(rows)?, Value::Null))).map(|_| ())
    }

    fn native_path(&self, params: &RootAdd) -> Result<PathBuf, RpcError> {
        match (&params.native_path, &params.location) {
            (Some(path), None) => {
                // A leading `~` is this daemon's user's home.
                let path = names::home_expanded(path, names::home().as_deref());
                if !path.is_absolute() {
                    return Err(RpcError::invalid_params("nativePath must be absolute, or start with ~ for the home"));
                }
                Ok(path)
            }
            (None, Some(location)) => {
                if location.workspace_id != self.id {
                    return Err(not_found("workspace"));
                }
                let root = self.root_path(&location.root_id).ok_or_else(|| not_found("root"))?;
                names::join(&root, &location.segments).map_err(RpcError::invalid_params)
            }
            _ => Err(RpcError::invalid_params("exactly one of nativePath or location is required")),
        }
    }

    /// `root.add`: canonicalizes on the daemon; the same directory is the
    /// same root.
    pub fn root_add(&self, hub: &Hub, params: &RootAdd, now_ms: u64) -> Result<Value, RpcError> {
        let path = self.native_path(params)?;
        let canonical = platform::resolve(&path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => not_found("directory"),
            io::ErrorKind::PermissionDenied => RpcError::app(ErrorKind::PermissionDenied, error.to_string()),
            _ => RpcError::app(ErrorKind::Io, error.to_string()),
        })?;
        if !canonical.is_dir() {
            return Err(RpcError::app(ErrorKind::Io, "Not a directory").with_details(json!({"reason": "notDirectory"})));
        }
        let case_sensitive = platform::case_sensitive(&canonical).unwrap_or(!cfg!(any(windows, target_os = "macos")));
        self.change(hub, now_ms, |rows, paths| {
            if let Some((id, _)) = paths.iter().find(|(_, existing)| **existing == canonical)
                && let Some(row) = rows.get(&("root".to_string(), id.clone()))
            {
                return Ok((Vec::new(), json!({"row": row})));
            }
            let value = RootValue {
                display_path: names::display(&canonical),
                platform: if cfg!(windows) { RootPlatform::Windows } else { RootPlatform::Unix },
                case_sensitive,
                exists: true,
                repository_id: None,
            };
            let row = Row { kind: "root".into(), id: new_id(), revision: new_id(), value: object(&value) };
            paths.insert(row.id.clone(), canonical.clone());
            Ok((vec![put(row.clone())], json!({"row": row})))
        })
    }

    /// `root.remove`: refused while a project names it; never touches disk.
    pub fn root_remove(&self, hub: &Hub, params: &RootRemove, now_ms: u64) -> Result<Value, RpcError> {
        self.change(hub, now_ms, |rows, paths| {
            current(rows, "root", &params.root_id, &params.expected_revision)?;
            let users: Vec<&Id> = rows
                .values()
                .filter(|row| row.kind == "project" && project_uses(row, &params.root_id))
                .map(|row| &row.id)
                .collect();
            if !users.is_empty() {
                return Err(RpcError::app(ErrorKind::Conflict, "A project uses this root")
                    .with_details(json!({"projectIds": users})));
            }
            paths.remove(&params.root_id);
            // Its repositories go with it.
            let mut changes: Vec<RowChange> = rows
                .values()
                .filter(|row| row.kind == "repository" && row.value.get("rootId") == Some(&json!(params.root_id)))
                .map(|row| remove("repository", &row.id))
                .collect();
            changes.push(remove("root", &params.root_id));
            Ok((changes, json!({"removed": true})))
        })
    }

    /// `project.put`: null creates only if absent; items must name roots.
    pub fn project_put(&self, hub: &Hub, params: &ProjectPut, now_ms: u64) -> Result<Value, RpcError> {
        let value = &params.value;
        if value.name.is_empty() || value.name.len() > NAME_BYTES {
            return Err(RpcError::invalid_params(format!("a project name is 1 to {NAME_BYTES} bytes")));
        }
        if serde_json::to_string(&value.meta).map_or(usize::MAX, |text| text.len()) > META_BYTES {
            return Err(RpcError::invalid_params(format!("meta exceeds {META_BYTES} bytes")));
        }
        for item in &value.items {
            if let ProjectItem::File { file } = item {
                if file.workspace_id != self.id {
                    return Err(not_found("workspace"));
                }
                names::join(Path::new(""), &file.segments).map_err(RpcError::invalid_params)?;
            }
        }
        self.change(hub, now_ms, |rows, _| {
            let key = ("project".to_string(), params.project_id.clone());
            let existing = rows.get(&key);
            let created_at = match (&params.expected_revision, existing) {
                (None, Some(row)) => return Err(conflict("The project already exists", Some(row))),
                (None, None) => Time::from_unix_millis(now_ms),
                (Some(_), None) => return Err(not_found("project")),
                (Some(expected), Some(row)) if &row.revision != expected => {
                    return Err(conflict("The project changed", Some(row)));
                }
                (Some(_), Some(row)) => serde_json::from_value(row.value.get("createdAt").cloned().unwrap_or_default())
                    .map_err(|_| RpcError::app(ErrorKind::Io, "A stored project has no createdAt"))?,
            };
            for item in &value.items {
                let root = match item {
                    ProjectItem::Root { root_id } => root_id,
                    ProjectItem::File { file } => &file.root_id,
                };
                if !rows.contains_key(&("root".to_string(), root.clone())) {
                    return Err(not_found("root").with_details(json!({"rootId": root})));
                }
            }
            let mut stored = value.clone();
            stored.created_at = created_at;
            let row = Row {
                kind: "project".into(),
                id: params.project_id.clone(),
                revision: new_id(),
                value: object(&stored),
            };
            Ok((vec![put(row.clone())], json!({"row": row})))
        })
    }

    /// `project.remove` with its session rule.
    pub fn project_remove(&self, hub: &Hub, params: &ProjectRemove, now_ms: u64) -> Result<Value, RpcError> {
        self.change(hub, now_ms, |rows, _| {
            current(rows, "project", &params.project_id, &params.expected_revision)?;
            let sessions = members(rows, &params.project_id);
            let mut changes = Vec::new();
            match params.sessions {
                ProjectSessions::Refuse if !sessions.is_empty() => {
                    let ids: Vec<&Id> = sessions.iter().map(|row| &row.id).collect();
                    return Err(RpcError::app(ErrorKind::Conflict, "Sessions belong to this project")
                        .with_details(json!({"sessionIds": ids})));
                }
                ProjectSessions::Refuse => {}
                ProjectSessions::Orphan => {
                    changes.extend(sessions.iter().map(|row| put(with_value(row, "projectId", Value::Null))));
                }
                ProjectSessions::End => {
                    let mut confirmed: Vec<&Id> = params.session_ids.iter().flatten().collect();
                    let mut actual: Vec<&Id> = sessions.iter().map(|row| &row.id).collect();
                    confirmed.sort();
                    actual.sort();
                    if confirmed != actual {
                        return Err(RpcError::app(ErrorKind::Conflict, "The project's sessions changed")
                            .with_details(json!({"sessionIds": actual})));
                    }
                    // The caller ended them; their exits stay visible with no
                    // project.
                    if let Some(running) = sessions.iter().find(|row| row.value.get("state") == Some(&json!("running")))
                    {
                        return Err(RpcError::app(ErrorKind::InvalidState, "A session is still running")
                            .with_details(json!({"sessionIds": [running.id]})));
                    }
                    changes.extend(sessions.iter().map(|row| put(with_value(row, "projectId", Value::Null))));
                }
            }
            changes.push(remove("project", &params.project_id));
            Ok((changes, json!({"removed": true})))
        })
    }

    /// `session.move`: the only way a session changes project.
    pub fn session_move(&self, hub: &Hub, params: &SessionMove, now_ms: u64) -> Result<Value, RpcError> {
        self.change(hub, now_ms, |rows, _| {
            let row = current(rows, "session", &params.session_id, &params.expected_revision)?;
            if let Some(project) = &params.project_id
                && !rows.contains_key(&("project".to_string(), project.clone()))
            {
                return Err(not_found("project"));
            }
            let moved = with_value(row, "projectId", json!(params.project_id));
            Ok((vec![put(moved.clone())], json!({"row": moved})))
        })
    }

    /// Adds a new session's row and its attention row, in one event.
    pub fn session_create(&self, hub: &Hub, row: Row, attention: &AttentionValue, now_ms: u64) -> Result<(), RpcError> {
        let attention =
            Row { kind: "attention".into(), id: row.id.clone(), revision: new_id(), value: object(attention) };
        self.change(hub, now_ms, |_, _| Ok((vec![put(row), put(attention)], Value::Null))).map(|_| ())
    }

    /// Publishes a session's attention as its task computed it, while the
    /// session's row exists; nothing happens when the value is unchanged.
    pub fn attention_put(
        &self,
        hub: &Hub,
        session: &Id,
        value: &AttentionValue,
        now_ms: u64,
    ) -> Result<Option<Row>, RpcError> {
        let value = object(value);
        let changed = self.change(hub, now_ms, |rows, _| {
            if !rows.contains_key(&("session".to_string(), session.clone())) {
                return Ok((Vec::new(), Value::Null));
            }
            let key = ("attention".to_string(), session.clone());
            if let Some(row) = rows.get(&key)
                && row.value == value
            {
                return Ok((Vec::new(), serde_json::to_value(row).expect("rows serialize")));
            }
            let row = Row { kind: "attention".into(), id: session.clone(), revision: new_id(), value };
            Ok((vec![put(row.clone())], serde_json::to_value(row).expect("rows serialize")))
        })?;
        Ok(serde_json::from_value(changed).ok())
    }

    /// An attention action on the stored row of a session no task models:
    /// one the last daemon ran.
    pub fn attention_act(
        &self,
        hub: &Hub,
        session: &Id,
        expected: &Revision,
        action: Action,
        now_ms: u64,
    ) -> Result<Row, RpcError> {
        let done = self.change(hub, now_ms, |rows, _| {
            let row = attention_at(rows, session, expected)?;
            let mut value: AttentionValue =
                serde_json::from_value(Value::Object(row.value.clone())).map_err(|error| {
                    RpcError::app(ErrorKind::Io, format!("A stored attention row is malformed: {error}"))
                })?;
            if !attention::act_on(&mut value, action, now_ms) {
                return Err(attention_changed(row));
            }
            let value = object(&value);
            if value == row.value {
                return Ok((Vec::new(), serde_json::to_value(row).expect("rows serialize")));
            }
            let changed = Row { kind: row.kind.clone(), id: row.id.clone(), revision: new_id(), value };
            Ok((vec![put(changed.clone())], serde_json::to_value(changed).expect("rows serialize")))
        })?;
        serde_json::from_value(done).map_err(|error| RpcError::app(ErrorKind::Io, error.to_string()))
    }

    /// Changes a session row the daemon owns; nothing happens when the edit
    /// leaves the value as it was.
    pub fn session_update(
        &self,
        hub: &Hub,
        id: &Id,
        now_ms: u64,
        edit: impl FnOnce(&mut Object),
    ) -> Result<Option<Row>, RpcError> {
        let changed = self.change(hub, now_ms, |rows, _| {
            let Some(row) = rows.get(&("session".to_string(), id.clone())) else {
                return Ok((Vec::new(), Value::Null));
            };
            let mut value = row.value.clone();
            edit(&mut value);
            if value == row.value {
                return Ok((Vec::new(), Value::Null));
            }
            let changed = Row { kind: row.kind.clone(), id: row.id.clone(), revision: new_id(), value };
            Ok((vec![put(changed.clone())], serde_json::to_value(changed).expect("rows serialize")))
        })?;
        Ok(serde_json::from_value(changed).ok())
    }

    /// `terminal.rename`: the pinned label, or null for the automatic one.
    pub fn session_rename(&self, hub: &Hub, params: &TerminalRename, now_ms: u64) -> Result<Value, RpcError> {
        if params.label.as_ref().is_some_and(|label| label.len() > NAME_BYTES) {
            return Err(RpcError::invalid_params(format!("a label is at most {NAME_BYTES} bytes")));
        }
        self.change(hub, now_ms, |rows, _| {
            let row = current(rows, "session", &params.session_id, &params.expected_revision)?;
            let renamed = with_value(row, "label", json!(params.label));
            Ok((vec![put(renamed.clone())], json!({"row": renamed})))
        })
    }

    /// `terminal.remove`: only an exited or lost session's row goes, with
    /// its history.
    pub fn session_remove(&self, hub: &Hub, params: &SessionAt, now_ms: u64) -> Result<Value, RpcError> {
        self.change(hub, now_ms, |rows, _| {
            let row = current(rows, "session", &params.session_id, &params.expected_revision)?;
            let state = row.value.get("state").and_then(Value::as_str);
            if !matches!(state, Some("exited" | "lost")) {
                return Err(RpcError::app(ErrorKind::InvalidState, "End the session before removing it"));
            }
            let mut changes = vec![remove("session", &params.session_id)];
            if rows.contains_key(&("attention".to_string(), params.session_id.clone())) {
                changes.push(remove("attention", &params.session_id));
            }
            Ok((changes, json!({"removed": true})))
        })
    }

    /// `session.metadata`: application data only.
    pub fn session_metadata(&self, hub: &Hub, params: &SessionMetadata, now_ms: u64) -> Result<Value, RpcError> {
        self.change(hub, now_ms, |rows, _| {
            let row = current(rows, "session", &params.session_id, &params.expected_revision)?;
            let changed = with_value(row, "meta", Value::Object(params.meta.clone()));
            Ok((vec![put(changed.clone())], json!({"row": changed})))
        })
    }
}

fn project_uses(project: &Row, root: &Id) -> bool {
    project.value.get("items").and_then(Value::as_array).is_some_and(|items| {
        items.iter().any(|item| {
            item.get("rootId") == Some(&json!(root))
                || item.get("file").and_then(|file| file.get("rootId")) == Some(&json!(root))
        })
    })
}
