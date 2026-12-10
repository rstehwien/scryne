//! Roots, projects and session membership, launch profiles, the settings
//! view and the launch environment. Roots and projects persist in
//! `state/shared.json`, written before a change is published.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use scryne_protocol::Limits;
use scryne_protocol::events::RowChange;
use scryne_protocol::methods::{
    ProjectPut, ProjectRemove, ProjectSessions, RootAdd, RootRemove, SessionAt, SessionMetadata, SessionMove,
    TerminalRename,
};
use scryne_protocol::rows::{AttentionValue, NAME_BYTES, ProjectItem, RootPlatform, RootValue};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Id, META_BYTES, Object, Revision, Row, Time};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::attention::{self, Action};
use crate::environment::{self, Variables};
use crate::server::new_id;
use crate::settings::Settings;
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
    /// Each root's canonical native path.
    paths: Mutex<HashMap<Id, PathBuf>>,
    initial: Vec<Row>,
    /// The effective settings, secrets omitted, and their revision.
    pub settings: Object,
    pub settings_revision: Revision,
    env: Vec<(String, String)>,
    scrub_env: Vec<String>,
    environment: OnceLock<Variables>,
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
        for row in stored.sessions {
            initial.push(Self::restarted(row, &histories));
        }
        // Attention keeps its read and dismissed state across a restart.
        initial.extend(stored.attention);
        for (id, value) in &settings.profiles {
            initial.push(Row {
                kind: "profile".into(),
                id: id.clone(),
                revision: revision_of(value),
                value: object(value),
            });
        }
        let view = Self::view(settings);
        Ok(Self {
            id: workspace_id,
            file,
            limits: settings.limits.clone(),
            paths: Mutex::new(paths),
            initial,
            settings_revision: revision_of(&view),
            settings: view,
            env: settings.env.clone(),
            scrub_env: settings.scrub_env.clone(),
            environment: OnceLock::new(),
        })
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

    /// The daemon's state directory.
    pub fn state_dir(&self) -> PathBuf {
        self.file.parent().map(Path::to_path_buf).unwrap_or_default()
    }

    /// The rows the hub starts with.
    pub fn initial_rows(&self) -> Vec<Row> {
        self.initial.clone()
    }

    /// Effective settings without secrets: env values are omitted.
    fn view(settings: &Settings) -> Object {
        let listeners: Vec<Value> = settings
            .listeners
            .iter()
            .map(|listener| match &listener.certificate {
                None => json!({"address": listener.address}),
                Some((certificate, key)) => json!({"address": listener.address,
                    "certificateFile": certificate.display().to_string(), "keyFile": key.display().to_string()}),
            })
            .collect();
        let profiles: serde_json::Map<String, Value> = settings
            .profiles
            .iter()
            .map(|(id, value)| (id.as_str().to_string(), Value::Object(object(value))))
            .collect();
        let env: Vec<&String> = settings.env.iter().map(|(name, _)| name).collect();
        let mut view = Object::new();
        view.insert("listeners".into(), json!(listeners));
        view.insert("allowedOrigins".into(), json!(settings.allowed_origins));
        view.insert("limits".into(), json!(settings.limits));
        view.insert("discovery".into(), settings.raw.get("discovery").cloned().unwrap_or_else(|| json!({})));
        view.insert("profiles".into(), Value::Object(profiles));
        view.insert("env".into(), json!(env));
        view.insert("scrubEnv".into(), json!(settings.scrub_env));
        view
    }

    /// The launch environment, captured on first use. Blocking: a login
    /// shell may take seconds.
    pub fn environment(&self) -> &Variables {
        self.environment.get_or_init(|| {
            let shell = environment::shell();
            environment::capture(Path::new(&shell), &self.env, &self.scrub_env)
        })
    }

    /// Profile rows in the settings file's order.
    pub fn profiles(&self) -> Vec<Row> {
        self.initial.iter().filter(|row| row.kind == "profile").cloned().collect()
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
