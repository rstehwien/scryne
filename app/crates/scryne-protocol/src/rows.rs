//! The values of shared rows, by kind.

use serde::{Deserialize, Serialize};

use crate::types::{Control, Count, Exit, FileRef, Id, Location, Meta, Size, Time, nullable};

/// Row kinds a light client must synchronize before shared mutations and
/// terminal input.
pub const CORE_KINDS: &[&str] = &["project", "root", "session", "attention"];
/// Every row kind in core 0.3.
pub const KINDS: &[&str] = &["project", "root", "profile", "session", "attention", "repository"];

/// The most bytes of a name in a row.
pub const NAME_BYTES: usize = 256;
/// The most bytes of a message in a row.
pub const MESSAGE_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum ProjectItem {
    Root { root_id: Id },
    File { file: FileRef },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectValue {
    pub name: String,
    pub items: Vec<ProjectItem>,
    pub meta: Meta,
    pub created_at: Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RootPlatform {
    Unix,
    Windows,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RootValue {
    pub display_path: String,
    pub platform: RootPlatform,
    pub case_sensitive: bool,
    pub exists: bool,
    #[serde(deserialize_with = "nullable")]
    pub repository_id: Option<Id>,
}

/// What a watch rule's match sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WatchStatus {
    NeedsPermission,
    NeedsInput,
    NeedsAuth,
}

/// An output pattern that marks a session as needing attention.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WatchRule {
    #[serde(deserialize_with = "nullable")]
    pub label: Option<String>,
    pub pattern: String,
    pub status: WatchStatus,
    #[serde(deserialize_with = "nullable")]
    pub until: Option<String>,
}

/// Bounds on [`WatchRule`]s.
pub mod watch_bounds {
    pub const LABEL_BYTES: usize = 128;
    pub const PATTERN_BYTES: usize = 1024;
    pub const RULES: usize = 32;
    /// Compiled size of all of a session's patterns.
    pub const COMPILED_BYTES: usize = 1 << 20;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileKind {
    Shell,
    Command,
    Program,
    Agent,
}

/// Where a launch profile comes from: the daemon's settings file, or the
/// daemon's catalog of agents and shells found on the login `PATH`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileOrigin {
    Settings,
    Detected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Restore {
    Ask,
    Shell,
    Resume,
    Restart,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileValue {
    pub name: String,
    pub kind: ProfileKind,
    #[serde(deserialize_with = "nullable")]
    pub command: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub program: Option<Vec<String>>,
    #[serde(deserialize_with = "nullable")]
    pub shell: Option<String>,
    pub agent: bool,
    #[serde(deserialize_with = "nullable")]
    pub resume: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub resume_fallback: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub resume_pick: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub resume_latest: Option<String>,
    pub restore: Restore,
    pub monitor: bool,
    pub watch: Vec<WatchRule>,
    #[serde(deserialize_with = "nullable")]
    pub icon: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub label: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub color: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub area: Option<String>,
    pub shift_enter: bool,
    pub origin: ProfileOrigin,
    /// The program a detected profile resolved to; null for a settings
    /// profile.
    #[serde(deserialize_with = "nullable")]
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionState {
    Starting,
    Running,
    Ending,
    Exited,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum History {
    Available,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionValue {
    #[serde(deserialize_with = "nullable")]
    pub project_id: Option<Id>,
    #[serde(deserialize_with = "nullable")]
    pub profile_id: Option<Id>,
    pub argv: Vec<String>,
    pub cwd: Location,
    #[serde(deserialize_with = "nullable")]
    pub live_cwd: Option<Location>,
    #[serde(deserialize_with = "nullable")]
    pub label: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub title: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub agent_conversation_id: Option<String>,
    pub meta: Meta,
    pub state: SessionState,
    pub size: Size,
    pub control: Control,
    #[serde(deserialize_with = "nullable")]
    pub exit: Option<Exit>,
    pub history: History,
    pub started_at: Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttentionStatus {
    Unknown,
    Working,
    NeedsPermission,
    NeedsInput,
    NeedsAuth,
    Done,
    Error,
    Idle,
    Exited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttentionSource {
    Shell,
    Report,
    Inferred,
    Pattern,
    Bell,
    Command,
    Typing,
    Exit,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionValue {
    pub session_id: Id,
    pub status: AttentionStatus,
    pub source: AttentionSource,
    pub unread: bool,
    pub is_agent: bool,
    #[serde(deserialize_with = "nullable")]
    pub app: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub message: Option<String>,
    pub since: Time,
    #[serde(deserialize_with = "nullable")]
    pub exit: Option<Exit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GitOperation {
    None,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitCounts {
    pub staged: Count,
    pub unstaged: Count,
    pub untracked: Count,
    pub conflicts: Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryValue {
    pub root_id: Id,
    pub location: Location,
    #[serde(deserialize_with = "nullable")]
    pub head: Option<String>,
    pub detached: bool,
    #[serde(deserialize_with = "nullable")]
    pub upstream: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub ahead: Option<Count>,
    #[serde(deserialize_with = "nullable")]
    pub behind: Option<Count>,
    pub local_only: bool,
    pub operation: GitOperation,
    pub counts: GitCounts,
    pub truncated: bool,
    pub observed_at: Time,
    pub slow: bool,
}

/// A row's value decoded by its kind.
#[derive(Clone, Debug, PartialEq)]
pub enum RowValue {
    Project(ProjectValue),
    Root(RootValue),
    Profile(Box<ProfileValue>),
    Session(Box<SessionValue>),
    Attention(AttentionValue),
    Repository(RepositoryValue),
}

impl RowValue {
    /// Decodes `row.value` by `row.kind`. An unknown kind or value is an
    /// error: it invalidates synchronization rather than defaulting.
    pub fn decode(row: &crate::types::Row) -> Result<Self, String> {
        let value = serde_json::Value::Object(row.value.clone());
        let decoded = match row.kind.as_str() {
            "project" => serde_json::from_value(value).map(Self::Project),
            "root" => serde_json::from_value(value).map(Self::Root),
            "profile" => serde_json::from_value(value).map(|v| Self::Profile(Box::new(v))),
            "session" => serde_json::from_value(value).map(|v| Self::Session(Box::new(v))),
            "attention" => serde_json::from_value(value).map(Self::Attention),
            "repository" => serde_json::from_value(value).map(Self::Repository),
            other => return Err(format!("unknown row kind {other:?}")),
        };
        decoded.map_err(|error| format!("{} row {}: {error}", row.kind, row.id))
    }

    pub fn encode(&self) -> crate::types::Object {
        let value = match self {
            Self::Project(v) => serde_json::to_value(v),
            Self::Root(v) => serde_json::to_value(v),
            Self::Profile(v) => serde_json::to_value(v),
            Self::Session(v) => serde_json::to_value(v),
            Self::Attention(v) => serde_json::to_value(v),
            Self::Repository(v) => serde_json::to_value(v),
        };
        match value.expect("row values serialize") {
            serde_json::Value::Object(object) => object,
            _ => unreachable!("row values serialize as objects"),
        }
    }
}
