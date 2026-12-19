//! Every core 0.4 method: its parameters, its result and how it is
//! admitted. Requests reject unknown fields; results ignore them.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::limits::Limits;
use crate::rows::{AttentionStatus, ProjectValue, WatchRule};
use crate::rpc::{ErrorKind, RpcError};
use crate::screen::RowData;
use crate::types::{
    Control, Count, Digest, FileRef, FileVersion, Id, Location, Meta, Name, Object, Operation, Page, Platform,
    Revision, Row, Size, StreamDescriptor, Time, U64, Version, nullable, optional,
};

/// Decodes an optional field that may be `null`, keeping absent and
/// `null` apart.
pub fn optional_nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// How a method is admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// A read; repeatable, no operation record.
    Query,
    /// A mutation with an operation record and an ordinary deadline.
    Mutation,
    /// A mutation whose deadline may reach `jobDeadlineMaxMs`.
    Job,
    /// Heartbeat, credit, finish and focus: exempt from the request rate,
    /// counted by `controlPerSecond`.
    Control,
}

/// A mutation's identity and deadline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mutation {
    pub operation_id: Id,
    pub deadline_ms: Count,
}

/// What every parameter type answers.
pub trait Params {
    /// The mutation fields, for methods that carry them.
    fn mutation(&self) -> Option<Mutation> {
        None
    }

    /// Rules beyond field types: exactly-one-of fields and bounds.
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
}

macro_rules! query {
    ($($t:ty),* $(,)?) => { $(impl Params for $t {})* };
}

macro_rules! mutation {
    ($($t:ty),* $(,)?) => {
        $(impl Params for $t {
            fn mutation(&self) -> Option<Mutation> {
                Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
            }
        })*
    };
}

/// Absent and empty parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

/// Page fields on paginated queries.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageParams {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub cursor: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub limit: Option<Count>,
}

// ----- connection ------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClientKind {
    Native,
    Browser,
    Cli,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClientProfile {
    Light,
    Editor,
    Preview,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientInfo {
    pub installation_id: Id,
    pub instance_id: Id,
    pub name: String,
    pub version: String,
    pub kind: ClientKind,
    pub profile: ClientProfile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthKind {
    Token,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Auth {
    pub kind: AuthKind,
    pub secret: String,
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Auth").field("kind", &self.kind).field("secret", &"<redacted>").finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InitializeParams {
    /// The one protocol version the client speaks; the daemon's must match
    /// it exactly.
    pub version: Version,
    pub workspace_id: Id,
    pub client: ClientInfo,
    pub auth: Auth,
}

impl Params for InitializeParams {
    fn check(&self) -> Result<(), String> {
        if self.client.name.len() > 128 || self.client.version.len() > 128 {
            return Err("client name and version are at most 128 bytes".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DaemonState {
    Running,
    Draining,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    pub version: Version,
    pub workspace_id: Id,
    pub incarnation: Id,
    pub connection_id: Id,
    pub credential_id: Id,
    pub daemon_version: String,
    pub platform: Platform,
    pub state: DaemonState,
    pub limits: Limits,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nonce {
    pub nonce: Id,
}

// ----- credentials -----------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CredentialIssue {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub label: String,
}

impl Params for CredentialIssue {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    fn check(&self) -> Result<(), String> {
        if (1..=128).contains(&self.label.len()) { Ok(()) } else { Err("label must be 1 to 128 bytes".into()) }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssuedCredential {
    pub credential_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub secret: Option<String>,
    pub created_at: Time,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub secret_unavailable: Option<bool>,
}

impl std::fmt::Debug for IssuedCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedCredential")
            .field("credential_id", &self.credential_id)
            .field("secret", &self.secret.as_ref().map(|_| "<redacted>"))
            .field("created_at", &self.created_at)
            .field("secret_unavailable", &self.secret_unavailable)
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CredentialSource {
    Cli,
    Issued,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialRow {
    pub credential_id: Id,
    pub label: String,
    pub created_at: Time,
    pub revoked: bool,
    pub source: CredentialSource,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CredentialRevoke {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub credential_id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revoked {
    pub revoked: Id,
}

// ----- operations ------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationRef {
    pub operation_id: Id,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperationResult {
    #[serde(deserialize_with = "nullable")]
    pub operation: Option<Operation>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CancelResult {
    pub requested: bool,
    #[serde(deserialize_with = "nullable")]
    pub operation: Option<Operation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acknowledged {
    pub acknowledged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecoveryPart {
    Preimage,
    Submitted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationRecovery {
    pub operation_id: Id,
    pub part: RecoveryPart,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub credit: Option<U64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamResult {
    pub stream: StreamDescriptor,
}

/// An accepted mutation's response.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Accepted {
    pub operation: Operation,
}

// ----- streams ---------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamCredit {
    pub stream: Count,
    pub through: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Through {
    pub through: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamFinish {
    pub stream: Count,
    pub sha256: Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Complete {
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamRef {
    pub stream: Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cancelled {
    pub cancelled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UploadPurpose {
    File,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadOpen {
    pub purpose: UploadPurpose,
    pub length: U64,
    pub sha256: Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadOpened {
    pub upload_id: Id,
    pub stream: StreamDescriptor,
    pub through: U64,
}

// ----- shared state ----------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResumeCursor {
    pub incarnation: Id,
    pub sequence: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subscribe {
    pub kinds: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub resume: Option<ResumeCursor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubscribeMode {
    Snapshot,
    Resume,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscribed {
    pub subscription_id: Id,
    pub mode: SubscribeMode,
    pub sequence: U64,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub snapshot_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatePage {
    pub snapshot_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub cursor: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub limit: Option<Count>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowsPage {
    pub rows: Vec<Row>,
    #[serde(deserialize_with = "nullable")]
    pub next_cursor: Option<Id>,
    pub sequence: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StateReady {
    pub subscription_id: Id,
    pub sequence: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ready {
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubscriptionRef {
    pub subscription_id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Closed {
    pub closed: bool,
}

// ----- roots, projects and sessions ------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RootAdd {
    pub operation_id: Id,
    pub deadline_ms: Count,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub native_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub location: Option<Location>,
}

impl Params for RootAdd {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    fn check(&self) -> Result<(), String> {
        exactly_one(self.native_path.is_some(), self.location.is_some(), "nativePath", "location")?;
        native_path_bound(self.native_path.as_deref())
    }
}

fn exactly_one(a: bool, b: bool, a_name: &str, b_name: &str) -> Result<(), String> {
    if a == b { Err(format!("exactly one of {a_name} or {b_name} is required")) } else { Ok(()) }
}

fn native_path_bound(path: Option<&str>) -> Result<(), String> {
    if path.is_some_and(|path| path.len() > 32768) { Err("nativePath exceeds 32768 bytes".into()) } else { Ok(()) }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RowResult {
    pub row: Row,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RootRemove {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub root_id: Id,
    pub expected_revision: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    pub removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectPut {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub project_id: Id,
    #[serde(deserialize_with = "nullable")]
    pub expected_revision: Option<Revision>,
    pub value: ProjectValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectSessions {
    Refuse,
    Orphan,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectRemove {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub project_id: Id,
    pub expected_revision: Revision,
    pub sessions: ProjectSessions,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub session_ids: Option<Vec<Id>>,
}

impl Params for ProjectRemove {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    fn check(&self) -> Result<(), String> {
        match (self.sessions, &self.session_ids) {
            (ProjectSessions::End, None) => Err("sessions \"end\" requires the confirmed sessionIds".into()),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionMove {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub session_id: Id,
    pub expected_revision: Revision,
    #[serde(deserialize_with = "nullable")]
    pub project_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionMetadata {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub session_id: Id,
    pub expected_revision: Revision,
    pub meta: Meta,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileList {
    pub location: Location,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub cursor: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub limit: Option<Count>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: Name,
    pub kind: EntryKind,
    pub hidden: bool,
    /// The entry's repository ignores it, or the rules every search walks
    /// with leave it out. Additive in 0.2: a daemon that does not say is
    /// read as not ignored.
    #[serde(default)]
    pub ignored: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub repository_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub symlink_target: Option<Location>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub version: Option<FileVersion>,
}

// ----- profiles and terminal launch ------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Available {
    pub available: Vec<String>,
}

/// `profile.detect`: the detected profiles that appeared and went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detected {
    pub added: Vec<Id>,
    pub removed: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalCreate {
    pub operation_id: Id,
    pub deadline_ms: Count,
    #[serde(deserialize_with = "nullable")]
    pub project_id: Option<Id>,
    pub cwd: Location,
    pub size: Size,
    pub meta: Meta,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub profile_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub argv: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub env: Option<Object>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional_nullable")]
    pub command: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub watch: Option<Vec<WatchRule>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub monitor: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional_nullable")]
    pub label: Option<Option<String>>,
}

impl Params for TerminalCreate {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    fn check(&self) -> Result<(), String> {
        exactly_one(self.profile_id.is_some(), self.argv.is_some(), "profileId", "argv")?;
        let argv = self.argv.iter().flatten();
        let env: Vec<(&String, &Value)> = self.env.iter().flatten().collect();
        if self.argv.as_ref().is_some_and(Vec::is_empty) {
            return Err("argv is empty".into());
        }
        if self.argv.as_ref().map_or(0, Vec::len) > 256 || env.len() > 256 {
            return Err("at most 256 arguments and 256 environment entries".into());
        }
        let mut bytes = 0;
        for text in argv.map(String::as_str).chain(env.iter().map(|(k, _)| k.as_str())) {
            if text.contains('\0') {
                return Err("arguments and environment cannot contain NUL".into());
            }
            bytes += text.len();
        }
        for (key, value) in &env {
            let Value::String(value) = value else { return Err(format!("env {key} is not a string")) };
            if value.contains('\0') {
                return Err("arguments and environment cannot contain NUL".into());
            }
            bytes += value.len();
        }
        if bytes > 64 * 1024 { Err("arguments and environment exceed 64 KiB".into()) } else { Ok(()) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCreated {
    pub session_id: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResumeMode {
    Resume,
    Restart,
    Shell,
    Auto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalResume {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub session_id: Id,
    pub mode: ResumeMode,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub project_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalRename {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub session_id: Id,
    pub expected_revision: Revision,
    #[serde(deserialize_with = "nullable")]
    pub label: Option<String>,
}

/// The parameters of methods that act on a session at a revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionAt {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub session_id: Id,
    pub expected_revision: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cleared {
    pub cleared: bool,
}

// ----- attention -------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DismissAll {
    pub operation_id: Id,
    pub deadline_ms: Count,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub project_id: Option<Id>,
    pub statuses: Vec<AttentionStatus>,
    pub expected_sequence: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowCount {
    pub rows: Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReportState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReportKind {
    Permission,
    Question,
    Auth,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionReport {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub session_id: Id,
    pub state: ReportState,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub kind: Option<ReportKind>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub title: Option<String>,
}

impl Params for DismissAll {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    /// Dismiss acts on finished statuses and clear on blocked ones; nothing
    /// else can be dismissed.
    fn check(&self) -> Result<(), String> {
        use AttentionStatus::{Done, Error, Exited, NeedsAuth, NeedsInput, NeedsPermission};
        if self.statuses.is_empty() {
            return Err("statuses is empty".into());
        }
        if self
            .statuses
            .iter()
            .all(|status| matches!(status, Done | Exited | NeedsPermission | NeedsInput | NeedsAuth | Error))
        {
            Ok(())
        } else {
            Err("statuses are done, exited, needs* or error".into())
        }
    }
}

/// The most bytes of a report's `app`, as OSC 7501 has it.
pub const REPORT_APP_BYTES: usize = 32;

impl Params for SessionReport {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    /// The OSC 7501 bounds: `app` at most 32 bytes, and no control
    /// characters anywhere; a message is at most a row message.
    fn check(&self) -> Result<(), String> {
        if self.app.as_ref().is_some_and(|app| app.len() > REPORT_APP_BYTES) {
            return Err(format!("app is at most {REPORT_APP_BYTES} bytes"));
        }
        if self.message.as_ref().is_some_and(|message| message.len() > crate::rows::MESSAGE_BYTES) {
            return Err(format!("message is at most {} bytes", crate::rows::MESSAGE_BYTES));
        }
        let texts = [&self.app, &self.id, &self.message, &self.title];
        if texts.into_iter().flatten().any(|text| text.chars().any(char::is_control)) {
            return Err("a report cannot contain control characters".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Focus {
    pub attachment_id: Id,
    pub focused: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OkResult {
    pub ok: bool,
}

// ----- Git and search --------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GitDiscover {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub root_id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovered {
    pub found: Count,
    #[serde(deserialize_with = "nullable")]
    pub stopped_in: Option<Location>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GitRefresh {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub repository_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Queued {
    pub queued: Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusFilter {
    All,
    Staged,
    Unstaged,
    Untracked,
    Conflicts,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GitStatus {
    pub repository_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub cursor: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub limit: Option<Count>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub filter: Option<StatusFilter>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusItem {
    pub path: Location,
    pub status: ChangeStatus,
    pub staged: bool,
    pub unstaged: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub from: Option<Location>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DiffTarget {
    Named(DiffBase),
    Range { range: Range },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffBase {
    Head,
    Index,
    Worktree,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GitDiff {
    pub repository_id: Id,
    pub path: Location,
    pub target: DiffTarget,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub context: Option<Count>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub credit: Option<U64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffResult {
    pub patch: StreamDescriptor,
    pub binary: bool,
    pub ignored: bool,
    pub untracked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GitLog {
    pub repository_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub range: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub path: Option<Location>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub cursor: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub limit: Option<Count>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub oid: String,
    pub parents: Vec<String>,
    pub author: String,
    pub date: Time,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepositoryRef {
    pub repository_id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    pub location: Location,
    #[serde(deserialize_with = "nullable")]
    pub head: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub branch: Option<String>,
    pub bare: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktrees {
    pub worktrees: Vec<Worktree>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchNames {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub project_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub root_ids: Option<Vec<Id>>,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub limit: Option<Count>,
}

impl Params for SearchNames {
    fn check(&self) -> Result<(), String> {
        if self.query.len() > 1024 {
            return Err("query exceeds 1024 bytes".into());
        }
        if self.limit.is_some_and(|limit| limit > 200) { Err("limit exceeds 200".into()) } else { Ok(()) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameHit {
    pub file: FileRef,
    pub score: Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameHits {
    pub items: Vec<NameHit>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchText {
    pub operation_id: Id,
    pub deadline_ms: Count,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub project_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub root_ids: Option<Vec<Id>>,
    pub query: String,
    pub regex: bool,
    pub case_sensitive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub include_globs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub exclude_globs: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub max_results: Option<Count>,
}

/// One line of a text search's output stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextHit {
    pub file: FileRef,
    pub line: Count,
    pub column: Count,
    pub text: String,
}

// ----- daemon ----------------------------------------------------------

/// `daemon.settings`: the effective settings, secrets omitted, the last
/// reload's refusal, the keys whose file value waits for a restart, and
/// the Git program the daemon resolved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub settings: Object,
    pub revision: Revision,
    #[serde(deserialize_with = "nullable")]
    pub error: Option<SettingsError>,
    pub pending_restart: Vec<String>,
    /// Null when the daemon found no Git.
    #[serde(deserialize_with = "nullable")]
    pub git: Option<GitProgram>,
}

/// The Git program a daemon runs: its absolute path on the daemon's host,
/// and the first line `git --version` printed (empty when it printed none).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitProgram {
    pub path: String,
    pub version: String,
}

/// `daemon.settingsFile`: the file's native path on the daemon's host, its
/// text, and the digest of its bytes; a commented example and a null
/// revision when the file is missing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsFile {
    pub path: String,
    pub text: String,
    #[serde(deserialize_with = "nullable")]
    pub revision: Option<Revision>,
}

/// `daemon.saveSettings`: null writes only when the file is absent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveSettings {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub text: String,
    #[serde(deserialize_with = "nullable")]
    pub expected_revision: Option<Revision>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsSaved {
    pub revision: Revision,
}

/// Why a daemon settings file is refused, and where: a one-based line, and
/// a one-based column counted in characters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsError {
    pub message: String,
    pub line: Count,
    pub column: Count,
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}, column {}: {}", self.line, self.column, self.message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variables {
    pub variables: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inspect {
    pub state: DaemonState,
    pub revision: Revision,
    pub sessions: Count,
    pub operations: Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DaemonStop {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub expected_revision: Revision,
    pub session_ids: Vec<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stopped {
    pub stopped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DaemonRetire {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub expected_revision: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retired {
    pub state: DaemonState,
}

// ----- terminals -------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachResume {
    pub incarnation: Id,
    pub checkpoint_id: Id,
    pub sequence: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Attach {
    pub session_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub resume: Option<AttachResume>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub credit: Option<U64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AttachMode {
    Checkpoint,
    Resume,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub attachment_id: Id,
    pub checkpoint_id: Id,
    pub sequence: U64,
    pub mode: AttachMode,
    pub history_gap: bool,
    pub control: Control,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub checkpoint: Option<StreamDescriptor>,
    pub output: StreamDescriptor,
    pub input: StreamDescriptor,
    pub features: Vec<String>,
    pub limitations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalReady {
    pub attachment_id: Id,
    pub checkpoint_id: Id,
    pub sequence: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScrollbackParams {
    pub attachment_id: Id,
    pub from: U64,
    pub limit: Count,
}

impl Params for ScrollbackParams {
    fn check(&self) -> Result<(), String> {
        if self.limit > 1000 { Err("limit exceeds 1000".into()) } else { Ok(()) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollbackRows {
    pub from: U64,
    pub rows: Vec<RowData>,
    pub base: U64,
    pub total: Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentRef {
    pub attachment_id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detached {
    pub detached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TakeControl {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub attachment_id: Id,
    pub expected_generation: U64,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub size: Option<Size>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlResult {
    pub control: Control,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pixels {
    pub width: Count,
    pub height: Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Resize {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub attachment_id: Id,
    /// The generation this connection holds; `null` asks to acquire a
    /// free terminal with the resize.
    #[serde(deserialize_with = "nullable")]
    pub expected_generation: Option<U64>,
    pub size: Size,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub pixels: Option<Pixels>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeResult {
    pub size: Size,
    /// Control as the resize left it.
    pub control: Control,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Release {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub attachment_id: Id,
    pub expected_generation: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerminalEnd {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub session_id: Id,
    pub expected_revision: Revision,
    pub force: bool,
}

// ----- files and scopes ------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileLocate {
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub location: Option<Location>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub native_path: Option<String>,
}

impl Params for FileLocate {
    fn check(&self) -> Result<(), String> {
        exactly_one(self.location.is_some(), self.native_path.is_some(), "location", "nativePath")?;
        native_path_bound(self.native_path.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Located {
    pub file: FileRef,
    #[serde(deserialize_with = "nullable")]
    pub version: Option<FileVersion>,
    pub root_added: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileStat {
    pub file: FileRef,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub known_sha256: Option<Digest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stat {
    pub version: FileVersion,
    #[serde(deserialize_with = "nullable")]
    pub hash_matches: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileRead {
    pub file: FileRef,
    pub expected_revision: Revision,
    pub offset: U64,
    pub length: Count,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub scope_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub credit: Option<U64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadResult {
    pub version: FileVersion,
    pub offset: U64,
    pub length: Count,
    pub stream: StreamDescriptor,
}

/// `file.archive` (added in 0.4): an archive's entries, paged as
/// `file.list` pages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileArchive {
    pub file: FileRef,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub expected_revision: Option<Revision>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub cursor: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub limit: Option<Count>,
}

/// One entry of an archive: its path inside the archive as names, its
/// kind, its uncompressed length and its modification time, when the
/// archive records one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntry {
    pub segments: Vec<Name>,
    pub kind: EntryKind,
    pub length: U64,
    #[serde(deserialize_with = "nullable")]
    pub modified_at: Option<Time>,
}

/// A page of an archive's listing: the archive's version, entries in
/// archive order, and whether the listing stopped at its bound.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivePage {
    pub version: FileVersion,
    pub items: Vec<ArchiveEntry>,
    #[serde(deserialize_with = "nullable")]
    pub next_cursor: Option<Id>,
    pub snapshot_id: Id,
    pub total: Count,
    pub truncated: bool,
}

/// The largest width or height, in pixels, `file.preview` makes an image
/// at.
pub const PREVIEW_PIXELS: Count = 4096;

/// `file.preview` (added in 0.4): a PDF's first page, a video's frame, and
/// the details of a PDF, video or audio file, made on the daemon to fit
/// `width` by `height` pixels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FilePreview {
    pub file: FileRef,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub expected_revision: Option<Revision>,
    pub width: Count,
    pub height: Count,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub credit: Option<U64>,
}

impl Params for FilePreview {
    fn check(&self) -> Result<(), String> {
        let bounded = |pixels: Count| (1..=PREVIEW_PIXELS).contains(&pixels);
        if bounded(self.width) && bounded(self.height) {
            Ok(())
        } else {
            Err(format!("width and height must be 1..{PREVIEW_PIXELS} pixels"))
        }
    }
}

/// What a preview tells about its file, each field where it applies: a
/// PDF's page count; a video's or audio file's duration, codec and tags;
/// a video's resolution.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<Count>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<U64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Count>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Count>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<std::collections::BTreeMap<String, String>>,
}

/// A preview: the file's version, its details, and a PNG image, when the
/// file has one, as a download stream.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub version: FileVersion,
    pub details: PreviewDetails,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<StreamDescriptor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileWatch {
    pub locations: Vec<Location>,
}

impl Params for FileWatch {
    fn check(&self) -> Result<(), String> {
        if (1..=200).contains(&self.locations.len()) {
            Ok(())
        } else {
            Err("locations must hold 1 to 200 entries".into())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watching {
    pub subscription_id: Id,
    pub sequence: U64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveMode {
    Replace,
    Create,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileSave {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub target: Location,
    pub mode: SaveMode,
    #[serde(deserialize_with = "nullable")]
    pub expected_revision: Option<Revision>,
    pub upload_id: Id,
    pub sha256: Digest,
    pub length: U64,
}

impl Params for FileSave {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    fn check(&self) -> Result<(), String> {
        match (self.mode, &self.expected_revision) {
            (SaveMode::Replace, None) => Err("replace needs expectedRevision".into()),
            (SaveMode::Create, Some(_)) => Err("create needs expectedRevision null".into()),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveEffect {
    Written,
    Unchanged,
    Created,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub version: FileVersion,
    pub effect: SaveEffect,
}

/// `file.mkdir`: a folder and any missing parents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileMkdir {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub location: Location,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MkdirEffect {
    Created,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeDirectory {
    pub location: Location,
    pub effect: MkdirEffect,
}

/// `file.rename`: a file, folder or link moved to `to` in the same
/// workspace. `expectedRevision` is the source's when it is a file;
/// `replaceRevision` is the destination's when `replace` sends an existing
/// file there to Trash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileRename {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub location: Location,
    pub to: Location,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub expected_revision: Option<Revision>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub replace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub replace_revision: Option<Revision>,
}

impl Params for FileRename {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    fn check(&self) -> Result<(), String> {
        if self.replace_revision.is_some() && self.replace != Some(true) {
            return Err("replaceRevision needs replace: true".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenameEffect {
    Renamed,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Renamed {
    /// Where the entry is now.
    pub location: Location,
    pub effect: RenameEffect,
    /// Whether an existing destination went to Trash first.
    pub replaced: bool,
}

/// `file.copy`: a file, folder or link copied to `to` in the same
/// workspace, as a job. `expectedRevision` is the source's when it is a
/// file; `replaceRevision` is the destination's when `replace` sends an
/// existing file there to Trash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileCopy {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub location: Location,
    pub to: Location,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub expected_revision: Option<Revision>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub replace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub replace_revision: Option<Revision>,
}

impl Params for FileCopy {
    fn mutation(&self) -> Option<Mutation> {
        Some(Mutation { operation_id: self.operation_id.clone(), deadline_ms: self.deadline_ms })
    }

    fn check(&self) -> Result<(), String> {
        if self.replace_revision.is_some() && self.replace != Some(true) {
            return Err("replaceRevision needs replace: true".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copied {
    /// Where the copy is.
    pub location: Location,
    /// Whether an existing destination went to Trash first.
    pub replaced: bool,
    /// Entries inside a copied folder that are neither files, folders nor
    /// links, which were not copied.
    pub skipped: Vec<Location>,
}

/// `file.delete`: an entry to Trash, or with `permanent: true` deleted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileDelete {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub location: Location,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub expected_revision: Option<Revision>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub permanent: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeleteEffect {
    Trashed,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deleted {
    pub location: Location,
    pub effect: DeleteEffect,
}

/// How `host.open` opens an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpenMode {
    /// With the host's default application.
    Default,
    /// In the host's file manager, selected.
    Show,
}

/// `host.open`: a file or folder opened on the daemon's host, or shown in
/// its file manager. An executable item opens in `default` mode only with
/// `allowExecutable`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HostOpen {
    pub operation_id: Id,
    pub deadline_ms: Count,
    pub location: Location,
    pub mode: OpenMode,
    pub allow_executable: bool,
}

/// `host.open`'s result: the host's opener accepted the request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {}

/// `host.listFolders`: the subfolders of a folder on the daemon's host,
/// for completing a typed path. `nativePath` is absolute, or starts with
/// `~` for the daemon user's home as `root.add` takes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListFolders {
    pub native_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub cursor: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub limit: Option<Count>,
}

impl Params for ListFolders {
    fn check(&self) -> Result<(), String> {
        native_path_bound(Some(&self.native_path))
    }
}

/// A subfolder `host.listFolders` lists: a folder, or a link to one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subfolder {
    pub name: Name,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeOpen {
    pub source: FileRef,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub project_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub directory: Option<Location>,
}

impl Params for ScopeOpen {
    fn check(&self) -> Result<(), String> {
        exactly_one(self.project_id.is_some(), self.directory.is_some(), "projectId", "directory")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeOpened {
    pub scope_id: Id,
    pub roots: Vec<Location>,
    pub expires_in_ms: Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Purpose {
    Document,
    Asset,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeResolve {
    pub scope_id: Id,
    pub source: FileRef,
    pub reference: String,
    pub purpose: Purpose,
}

impl Params for ScopeResolve {
    fn check(&self) -> Result<(), String> {
        if self.reference.len() > 8192 { Err("reference exceeds 8192 bytes".into()) } else { Ok(()) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Resolved {
    Workspace {
        file: FileRef,
        #[serde(deserialize_with = "nullable")]
        fragment: Option<String>,
    },
    External {
        url: String,
    },
    Fragment {
        fragment: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScopeRef {
    pub scope_id: Id,
}

query!(
    Empty,
    PageParams,
    Nonce,
    OperationRef,
    OperationRecovery,
    StreamCredit,
    StreamFinish,
    StreamRef,
    UploadOpen,
    Subscribe,
    StatePage,
    StateReady,
    SubscriptionRef,
    FileList,
    Focus,
    GitRefresh,
    GitStatus,
    GitDiff,
    GitLog,
    RepositoryRef,
    Attach,
    TerminalReady,
    AttachmentRef,
    FileStat,
    FileRead,
    FileArchive,
    ScopeRef,
);

mutation!(
    CredentialRevoke,
    RootRemove,
    ProjectPut,
    SessionMove,
    SessionMetadata,
    TerminalResume,
    TerminalRename,
    SessionAt,
    GitDiscover,
    SearchText,
    DaemonStop,
    DaemonRetire,
    SaveSettings,
    TakeControl,
    Resize,
    Release,
    TerminalEnd,
    FileMkdir,
    FileDelete,
    HostOpen,
);

/// A result whose schema the reference leaves open.
pub type Open = Value;

fn decode_params<T: DeserializeOwned + Params>(params: Object) -> Result<T, RpcError> {
    let params: T =
        serde_json::from_value(Value::Object(params)).map_err(|error| RpcError::invalid_params(error.to_string()))?;
    params.check().map_err(RpcError::invalid_params)?;
    Ok(params)
}

fn to_object<T: Serialize>(value: &T) -> Object {
    match serde_json::to_value(value).expect("parameters serialize") {
        Value::Object(object) => object,
        _ => unreachable!("parameters serialize as objects"),
    }
}

fn round_trip<T: DeserializeOwned + Serialize>(value: Value) -> Result<Value, String> {
    let typed: T = serde_json::from_value(value).map_err(|error| error.to_string())?;
    Ok(serde_json::to_value(typed).expect("results serialize"))
}

macro_rules! methods {
    ($($name:literal => $variant:ident($params:ty) -> $result:ty, $class:ident;)*) => {
        /// A decoded request.
        #[derive(Clone, Debug, PartialEq)]
        pub enum Call {
            $($variant($params),)*
        }

        impl Call {
            /// Decodes a request's parameters by its method: `-32601` for an
            /// unknown method, `-32602` for parameters that break its schema.
            pub fn decode(method: &str, params: Object) -> Result<Self, RpcError> {
                match method {
                    $($name => decode_params(params).map(Self::$variant),)*
                    _ => Err(RpcError::method_not_found()),
                }
            }

            pub fn method(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => $name,)*
                }
            }

            pub fn params(&self) -> Object {
                match self {
                    $(Self::$variant(params) => to_object(params),)*
                }
            }

            pub fn mutation(&self) -> Option<Mutation> {
                match self {
                    $(Self::$variant(params) => params.mutation(),)*
                }
            }

            /// How the call is admitted; `project.remove` ending sessions is
            /// a job.
            pub fn class(&self) -> Class {
                match self {
                    Self::ProjectRemove(params) if params.sessions == ProjectSessions::End => Class::Job,
                    other => class(other.method()).expect("every call has a class"),
                }
            }
        }

        /// How `method` is admitted, when it is a core method.
        pub fn class(method: &str) -> Option<Class> {
            match method {
                $($name => Some(Class::$class),)*
                _ => None,
            }
        }

        /// Every core method.
        pub const METHODS: &[&str] = &[$($name),*];

        /// Decodes `result` as `method`'s result, and a mutation's operation
        /// value as its value, then encodes it again: what a client checks
        /// before trusting a result.
        pub fn round_trip_result(method: &str, result: Value) -> Result<Value, String> {
            match method {
                $($name => {
                    if matches!(Class::$class, Class::Mutation | Class::Job) {
                        round_trip_operation::<$result>(result)
                    } else {
                        round_trip::<$result>(result)
                    }
                })*
                _ => Err(format!("unknown method {method:?}")),
            }
        }

        /// Decodes and re-encodes an operation value of `method`.
        pub fn round_trip_value(method: &str, value: Value) -> Result<Value, String> {
            match method {
                $($name => round_trip::<$result>(value),)*
                _ => Err(format!("unknown method {method:?}")),
            }
        }
    };
}

fn round_trip_operation<T: DeserializeOwned + Serialize>(result: Value) -> Result<Value, String> {
    let mut accepted: Accepted = serde_json::from_value(result).map_err(|error| error.to_string())?;
    if accepted.operation.state == crate::types::OperationState::Succeeded
        && let Some(value) = accepted.operation.value.take()
    {
        accepted.operation.value = Some(round_trip::<T>(value)?);
    }
    Ok(serde_json::to_value(accepted).expect("operations serialize"))
}

methods! {
    "connection.initialize" => Initialize(InitializeParams) -> InitializeResult, Query;
    "connection.ping" => Ping(Nonce) -> Nonce, Control;
    "credential.issue" => CredentialIssue(CredentialIssue) -> IssuedCredential, Mutation;
    "credential.list" => CredentialList(PageParams) -> Page<CredentialRow>, Query;
    "credential.revoke" => CredentialRevoke(CredentialRevoke) -> Revoked, Mutation;
    "operation.get" => OperationGet(OperationRef) -> OperationResult, Query;
    "operation.cancel" => OperationCancel(OperationRef) -> CancelResult, Query;
    "operation.ack" => OperationAck(OperationRef) -> Acknowledged, Query;
    "operation.recovery" => OperationRecovery(OperationRecovery) -> StreamResult, Query;
    "stream.credit" => StreamCredit(StreamCredit) -> Through, Control;
    "stream.finish" => StreamFinish(StreamFinish) -> Complete, Control;
    "stream.cancel" => StreamCancel(StreamRef) -> Cancelled, Query;
    "upload.open" => UploadOpen(UploadOpen) -> UploadOpened, Query;
    "state.subscribe" => StateSubscribe(Subscribe) -> Subscribed, Query;
    "state.page" => StatePage(StatePage) -> RowsPage, Query;
    "state.ready" => StateReady(StateReady) -> Ready, Query;
    "state.close" => StateClose(SubscriptionRef) -> Closed, Query;
    "root.add" => RootAdd(RootAdd) -> RowResult, Mutation;
    "root.remove" => RootRemove(RootRemove) -> Removed, Mutation;
    "project.put" => ProjectPut(ProjectPut) -> RowResult, Mutation;
    "project.remove" => ProjectRemove(ProjectRemove) -> Removed, Mutation;
    "session.move" => SessionMove(SessionMove) -> RowResult, Mutation;
    "session.metadata" => SessionMetadata(SessionMetadata) -> RowResult, Mutation;
    "file.list" => FileList(FileList) -> Page<FileEntry>, Query;
    "profile.list" => ProfileList(PageParams) -> Page<Row>, Query;
    "profile.probe" => ProfileProbe(Empty) -> Available, Query;
    "profile.detect" => ProfileDetect(Empty) -> Detected, Query;
    "terminal.create" => TerminalCreate(TerminalCreate) -> SessionCreated, Mutation;
    "terminal.resume" => TerminalResume(TerminalResume) -> SessionCreated, Mutation;
    "terminal.rename" => TerminalRename(TerminalRename) -> RowResult, Mutation;
    "terminal.clear" => TerminalClear(SessionAt) -> Cleared, Mutation;
    "attention.markRead" => AttentionMarkRead(SessionAt) -> RowResult, Mutation;
    "attention.dismiss" => AttentionDismiss(SessionAt) -> RowResult, Mutation;
    "attention.clear" => AttentionClear(SessionAt) -> RowResult, Mutation;
    "attention.dismissAll" => AttentionDismissAll(DismissAll) -> RowCount, Mutation;
    "session.report" => SessionReport(SessionReport) -> RowResult, Mutation;
    "terminal.focus" => TerminalFocus(Focus) -> OkResult, Control;
    "git.discover" => GitDiscover(GitDiscover) -> Discovered, Job;
    "git.refresh" => GitRefresh(GitRefresh) -> Queued, Query;
    "git.status" => GitStatus(GitStatus) -> Page<GitStatusItem>, Query;
    "git.diff" => GitDiff(GitDiff) -> DiffResult, Query;
    "git.log" => GitLog(GitLog) -> Page<Commit>, Query;
    "git.worktrees" => GitWorktrees(RepositoryRef) -> Worktrees, Query;
    "search.names" => SearchNames(SearchNames) -> NameHits, Query;
    "search.text" => SearchText(SearchText) -> Open, Job;
    "daemon.settings" => DaemonSettings(Empty) -> Settings, Query;
    "daemon.environment" => DaemonEnvironment(Empty) -> Variables, Query;
    "daemon.inspect" => DaemonInspect(Empty) -> Inspect, Query;
    "daemon.stop" => DaemonStop(DaemonStop) -> Stopped, Mutation;
    "daemon.retire" => DaemonRetire(DaemonRetire) -> Retired, Mutation;
    "daemon.settingsFile" => DaemonSettingsFile(Empty) -> SettingsFile, Query;
    "daemon.saveSettings" => DaemonSaveSettings(SaveSettings) -> SettingsSaved, Mutation;
    "terminal.attach" => TerminalAttach(Attach) -> Attachment, Query;
    "terminal.ready" => TerminalReady(TerminalReady) -> Ready, Query;
    "terminal.scrollback" => TerminalScrollback(ScrollbackParams) -> ScrollbackRows, Query;
    "terminal.detach" => TerminalDetach(AttachmentRef) -> Detached, Query;
    "terminal.takeControl" => TerminalTakeControl(TakeControl) -> ControlResult, Mutation;
    "terminal.resize" => TerminalResize(Resize) -> SizeResult, Mutation;
    "terminal.release" => TerminalRelease(Release) -> ControlResult, Mutation;
    "terminal.end" => TerminalEnd(TerminalEnd) -> SessionCreated, Mutation;
    "terminal.remove" => TerminalRemove(SessionAt) -> Removed, Mutation;
    "file.locate" => FileLocate(FileLocate) -> Located, Query;
    "file.stat" => FileStat(FileStat) -> Stat, Query;
    "file.read" => FileRead(FileRead) -> ReadResult, Query;
    "file.archive" => FileArchive(FileArchive) -> ArchivePage, Query;
    "file.preview" => FilePreview(FilePreview) -> Preview, Query;
    "file.watch" => FileWatch(FileWatch) -> Watching, Query;
    "file.unwatch" => FileUnwatch(SubscriptionRef) -> Closed, Query;
    "file.save" => FileSave(FileSave) -> Saved, Mutation;
    "file.mkdir" => FileMkdir(FileMkdir) -> MadeDirectory, Mutation;
    "file.rename" => FileRename(FileRename) -> Renamed, Job;
    "file.copy" => FileCopy(FileCopy) -> Copied, Job;
    "file.delete" => FileDelete(FileDelete) -> Deleted, Mutation;
    "host.open" => HostOpen(HostOpen) -> Opened, Mutation;
    "host.listFolders" => HostListFolders(ListFolders) -> Page<Subfolder>, Query;
    "scope.open" => ScopeOpen(ScopeOpen) -> ScopeOpened, Query;
    "scope.resolve" => ScopeResolve(ScopeResolve) -> Resolved, Query;
    "scope.close" => ScopeClose(ScopeRef) -> Closed, Query;
}

/// The error for a request whose method this daemon knows but whose
/// required state is missing.
pub fn invalid_state(message: &str) -> RpcError {
    RpcError::app(ErrorKind::InvalidState, message)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn object(value: Value) -> Object {
        let Value::Object(object) = value else { panic!("not an object") };
        object
    }

    #[test]
    fn unknown_methods_and_fields_are_refused() {
        assert_eq!(Call::decode("terminal.frobnicate", Object::new()).unwrap_err().code, -32601);
        let error = Call::decode("connection.ping", object(json!({"nonce": "n", "extra": 1}))).unwrap_err();
        assert_eq!(error.code, -32602);
        let error = Call::decode("file.read", object(json!({"expectedRevision": 7}))).unwrap_err();
        assert_eq!(error.code, -32602);
    }

    #[test]
    fn unknown_enum_values_are_refused() {
        let params = json!({"operationId":"o","deadlineMs":5,"sessionId":"s","state":"sleepy"});
        assert_eq!(Call::decode("session.report", object(params)).unwrap_err().code, -32602);
    }

    #[test]
    fn reports_take_the_osc_7501_bounds() {
        let report = |extra: Value| {
            let mut params = json!({"operationId":"o","deadlineMs":5,"sessionId":"s","state":"blocked"});
            for (key, value) in extra.as_object().unwrap() {
                params[key] = value.clone();
            }
            Call::decode("session.report", object(params)).map(|_| ()).map_err(|error| error.code)
        };
        assert_eq!(report(json!({"kind":"auth","app":"a".repeat(32),"id":"x","message":"m","title":"t"})), Ok(()));
        assert_eq!(report(json!({"app":"a".repeat(33)})), Err(-32602));
        assert_eq!(report(json!({"app":"tab\there"})), Err(-32602));
        assert_eq!(report(json!({"id":"a\u{7}"})), Err(-32602));
        assert_eq!(report(json!({"message":"two\nlines"})), Err(-32602));
        assert_eq!(report(json!({"title":"\u{1b}[31m"})), Err(-32602));
        assert_eq!(report(json!({"message":"x".repeat(4097)})), Err(-32602));
    }

    #[test]
    fn dismiss_all_names_finished_or_blocked_statuses() {
        let all = |statuses: Value| {
            let params = json!({"operationId":"o","deadlineMs":5,"statuses":statuses,"expectedSequence":"3"});
            Call::decode("attention.dismissAll", object(params)).map(|_| ()).map_err(|error| error.code)
        };
        assert_eq!(all(json!(["done", "exited", "needsPermission", "needsInput", "needsAuth", "error"])), Ok(()));
        assert_eq!(all(json!([])), Err(-32602));
        assert_eq!(all(json!(["working"])), Err(-32602));
        assert_eq!(all(json!(["done", "idle"])), Err(-32602));
    }

    #[test]
    fn exactly_one_of_is_enforced() {
        let both = json!({"operationId":"o","deadlineMs":5,"nativePath":"/x","location":{"workspaceId":"w","rootId":"r","segments":[]}});
        assert_eq!(Call::decode("root.add", object(both)).unwrap_err().code, -32602);
        let neither = json!({"operationId":"o","deadlineMs":5});
        assert_eq!(Call::decode("root.add", object(neither)).unwrap_err().code, -32602);
    }

    #[test]
    fn classes_and_mutation_fields() {
        let call =
            Call::decode("credential.issue", object(json!({"operationId":"op","deadlineMs":10,"label":"x"}))).unwrap();
        assert_eq!(call.class(), Class::Mutation);
        assert_eq!(call.mutation(), Some(Mutation { operation_id: Id::new("op").unwrap(), deadline_ms: 10 }));
        assert_eq!(class("connection.ping"), Some(Class::Control));
        assert_eq!(class("git.discover"), Some(Class::Job));
        let end = json!({"operationId":"o","deadlineMs":5,"projectId":"p","expectedRevision":"r","sessions":"end","sessionIds":[]});
        assert_eq!(Call::decode("project.remove", object(end)).unwrap().class(), Class::Job);
    }

    #[test]
    fn absent_and_null_stay_apart() {
        let base = json!({"operationId":"o","deadlineMs":5,"projectId":null,"cwd":{"workspaceId":"w","rootId":"r","segments":[]},"size":{"cols":80,"rows":24},"meta":{},"argv":["sh"]});
        let mut with_null = base.clone();
        with_null["command"] = Value::Null;
        for params in [base, with_null] {
            let call = Call::decode("terminal.create", object(params.clone())).unwrap();
            assert_eq!(Value::Object(call.params()), params);
        }
    }

    #[test]
    fn file_entry_mutations_take_replace_and_permanent() {
        let at = json!({"workspaceId":"w","rootId":"r","segments":[{"encoding":"utf8","value":"a"}]});
        let rename = json!({"operationId":"o","deadlineMs":5,"location":at,"to":at,"expectedRevision":"r1",
            "replace":true,"replaceRevision":"r2"});
        let call = Call::decode("file.rename", object(rename.clone())).unwrap();
        assert_eq!((call.class(), Value::Object(call.params())), (Class::Job, rename.clone()));
        let stray = json!({"operationId":"o","deadlineMs":5,"location":at,"to":at,"replaceRevision":"r2"});
        assert_eq!(Call::decode("file.rename", object(stray.clone())).unwrap_err().code, -32602);
        let copy = Call::decode("file.copy", object(rename.clone())).unwrap();
        assert_eq!((copy.class(), Value::Object(copy.params())), (Class::Job, rename));
        assert_eq!(Call::decode("file.copy", object(stray)).unwrap_err().code, -32602);
        let copied = json!({"operation":{"operationId":"o","method":"file.copy","state":"succeeded",
            "disposition":"committed","acceptedAt":"2026-12-09T00:00:00.000Z","retainUntil":null,
            "progress":{"done":3,"total":3,"message":"Copied 2 of 2 entries"},
            "value":{"location":at,"replaced":false,"skipped":[at]}}});
        assert!(round_trip_result("file.copy", copied).is_ok());
        let delete = json!({"operationId":"o","deadlineMs":5,"location":at,"permanent":true});
        assert_eq!(Call::decode("file.delete", object(delete)).unwrap().class(), Class::Mutation);
        let null = json!({"operationId":"o","deadlineMs":5,"location":at,"permanent":null});
        assert_eq!(Call::decode("file.delete", object(null)).unwrap_err().code, -32602);
        let mkdir = json!({"operationId":"o","deadlineMs":5,"location":at});
        assert_eq!(Call::decode("file.mkdir", object(mkdir)).unwrap().method(), "file.mkdir");
        let made = json!({"operation":{"operationId":"o","method":"file.mkdir","state":"succeeded",
            "disposition":"committed","acceptedAt":"2026-12-09T00:00:00.000Z","retainUntil":null,
            "value":{"location":at,"effect":"unchanged"}}});
        assert!(round_trip_result("file.mkdir", made).is_ok());
    }

    /// `host.open` is a mutation whose mode and `allowExecutable` are
    /// required, and whose result is an empty object.
    #[test]
    fn host_open_takes_a_location_a_mode_and_the_executable_flag() {
        let at = json!({"workspaceId":"w1","rootId":"r1","segments":[{"encoding":"utf8","value":"a.txt"}]});
        let open = json!({"operationId":"o","deadlineMs":5,"location":at,"mode":"show","allowExecutable":false});
        let call = Call::decode("host.open", object(open)).unwrap();
        assert_eq!(call.class(), Class::Mutation);
        assert!(matches!(&call, Call::HostOpen(HostOpen { mode: OpenMode::Show, allow_executable: false, .. })));
        let missing = json!({"operationId":"o","deadlineMs":5,"location":at,"mode":"default"});
        assert_eq!(Call::decode("host.open", object(missing)).unwrap_err().code, -32602);
        let stray = json!({"operationId":"o","deadlineMs":5,"location":at,"mode":"run","allowExecutable":true});
        assert_eq!(Call::decode("host.open", object(stray)).unwrap_err().code, -32602);
        let opened = json!({"operation":{"operationId":"o","method":"host.open","state":"succeeded",
            "disposition":"committed","acceptedAt":"2026-12-09T00:00:00.000Z","retainUntil":null,"value":{}}});
        assert!(round_trip_result("host.open", opened).is_ok());
    }

    #[test]
    fn resize_takes_a_required_nullable_generation_and_returns_size_and_control() {
        let size = json!({"cols":80,"rows":24});
        let free = json!({"operationId":"o","deadlineMs":5,"attachmentId":"a1","expectedGeneration":null,"size":size});
        let call = Call::decode("terminal.resize", object(free)).unwrap();
        assert!(matches!(&call, Call::TerminalResize(Resize { expected_generation: None, .. })));
        let held = json!({"operationId":"o","deadlineMs":5,"attachmentId":"a1","expectedGeneration":"7","size":size});
        let call = Call::decode("terminal.resize", object(held)).unwrap();
        assert!(matches!(&call, Call::TerminalResize(Resize { expected_generation: Some(U64(7)), .. })));
        let missing = json!({"operationId":"o","deadlineMs":5,"attachmentId":"a1","size":size});
        assert_eq!(Call::decode("terminal.resize", object(missing)).unwrap_err().code, -32602, "required");
        let resized = json!({"operation":{"operationId":"o","method":"terminal.resize","state":"succeeded",
            "disposition":"committed","acceptedAt":"2026-12-09T00:00:00.000Z","retainUntil":null,
            "value":{"size":size,"control":{"generation":"8","holder":"c1","leaseRemainingMs":5000}}}});
        assert!(round_trip_result("terminal.resize", resized).is_ok());
        let bare = json!({"operation":{"operationId":"o","method":"terminal.resize","state":"succeeded",
            "disposition":"committed","acceptedAt":"2026-12-09T00:00:00.000Z","retainUntil":null,
            "value":{"size":size}}});
        assert!(round_trip_result("terminal.resize", bare).is_err(), "control is part of the result");
    }

    /// `host.listFolders` is a query taking a bounded native path and Page
    /// fields; its items are names with a hidden flag.
    #[test]
    fn host_list_folders_takes_a_native_path_and_pages_names() {
        let call = Call::decode("host.listFolders", object(json!({"nativePath":"~/src","limit":2}))).unwrap();
        assert_eq!(call.class(), Class::Query);
        assert!(matches!(&call, Call::HostListFolders(ListFolders { cursor: None, limit: Some(2), .. })));
        let long = json!({"nativePath": "/".repeat(32_769)});
        assert_eq!(Call::decode("host.listFolders", object(long)).unwrap_err().code, -32602);
        let stray = json!({"nativePath":"/srv","location":{}});
        assert_eq!(Call::decode("host.listFolders", object(stray)).unwrap_err().code, -32602);
        assert_eq!(Call::decode("host.listFolders", Object::new()).unwrap_err().code, -32602, "a path is required");
        let page = json!({"items":[{"name":{"encoding":"utf8","value":".config"},"hidden":true}],
            "nextCursor":"c1-1","snapshotId":"c1","total":3});
        assert!(round_trip_result("host.listFolders", page).is_ok());
        let file = json!({"items":[{"name":{"encoding":"utf8","value":"a"}}],"nextCursor":null,"snapshotId":"c1"});
        assert!(round_trip_result("host.listFolders", file).is_err(), "hidden is part of each item");
    }

    /// `file.archive` (0.4) is a query taking a file, an optional revision
    /// and Page fields; each page carries the archive's version, `total`
    /// and `truncated`, and each entry its segments, kind, length and time.
    #[test]
    fn file_archive_takes_a_file_and_pages_entries_with_the_version() {
        let at = json!({"workspaceId":"w1","rootId":"r1","segments":[{"encoding":"utf8","value":"a.zip"}]});
        let params = json!({"file":at,"expectedRevision":"r9","cursor":"c1-2","limit":2});
        let call = Call::decode("file.archive", object(params.clone())).unwrap();
        assert_eq!((call.class(), Value::Object(call.params())), (Class::Query, params));
        assert!(matches!(&call, Call::FileArchive(FileArchive { expected_revision: Some(_), limit: Some(2), .. })));
        let bare = Call::decode("file.archive", object(json!({"file":at}))).unwrap();
        assert!(matches!(&bare, Call::FileArchive(FileArchive { expected_revision: None, cursor: None, .. })));
        assert_eq!(Call::decode("file.archive", object(json!({"file":at,"offset":"0"}))).unwrap_err().code, -32602);
        assert_eq!(
            Call::decode("file.archive", object(json!({"file":at,"expectedRevision":null}))).unwrap_err().code,
            -32602
        );
        let version = json!({"file":at,"revision":"r9","length":"22","sha256":"a".repeat(64),"modifiedAt":null,
            "mediaType":"application/zip","kind":"binary","encodingHint":"unknown","lineEndings":null,
            "nativeId":null,"consistency":"checked"});
        let page = json!({"version":version,"items":[
            {"segments":[{"encoding":"utf8","value":"docs"}],"kind":"directory","length":"0","modifiedAt":null},
            {"segments":[{"encoding":"utf8","value":"docs"},{"encoding":"utf8","value":"a.md"}],"kind":"file",
                "length":"5","modifiedAt":"2026-12-19T10:00:00.000Z"}],
            "nextCursor":null,"snapshotId":"c1","total":2,"truncated":false});
        assert_eq!(round_trip_result("file.archive", page.clone()), Ok(page.clone()));
        let mut untold = page;
        untold.as_object_mut().unwrap().remove("truncated");
        assert!(round_trip_result("file.archive", untold).is_err(), "truncated is part of every page");
    }

    /// `file.preview` (0.4) is a query taking a file, an optional revision,
    /// a size of 1..4096 pixels each way and initial credit; its result
    /// carries the version, the details that apply and an image stream
    /// only when there is one.
    #[test]
    fn file_preview_takes_a_bounded_size_and_gives_details_and_an_image() {
        let at = json!({"workspaceId":"w1","rootId":"r1","segments":[{"encoding":"utf8","value":"a.pdf"}]});
        let params = json!({"file":at,"expectedRevision":"r9","width":640,"height":480,"credit":"1048576"});
        let call = Call::decode("file.preview", object(params.clone())).unwrap();
        assert_eq!((call.class(), Value::Object(call.params())), (Class::Query, params));
        let bare = Call::decode("file.preview", object(json!({"file":at,"width":1,"height":4096}))).unwrap();
        assert!(matches!(&bare, Call::FilePreview(FilePreview { expected_revision: None, credit: None, .. })));
        for (width, height) in [(0, 10), (10, 0), (4097, 10), (10, 4097)] {
            let sized = json!({"file":at,"width":width,"height":height});
            assert_eq!(Call::decode("file.preview", object(sized)).unwrap_err().code, -32602, "{width}x{height}");
        }
        assert_eq!(Call::decode("file.preview", object(json!({"file":at}))).unwrap_err().code, -32602);
        let version = json!({"file":at,"revision":"r9","length":"650","sha256":"a".repeat(64),"modifiedAt":null,
            "mediaType":"application/pdf","kind":"binary","encodingHint":"unknown","lineEndings":null,
            "nativeId":null,"consistency":"checked"});
        let stream = json!({"stream":3,"direction":"download","kind":"file","length":"188",
            "sha256":"b".repeat(64),"owner":"pv1"});
        let pdf = json!({"version":version,"details":{"pages":2},"image":stream});
        assert_eq!(round_trip_result("file.preview", pdf.clone()), Ok(pdf));
        let audio = json!({"version":version,"details":{"durationMs":"1500","codec":"flac",
            "tags":{"artist":"Scryne","title":"A tone"}}});
        assert_eq!(round_trip_result("file.preview", audio.clone()), Ok(audio));
        let video = json!({"version":version,"details":{"durationMs":"2000","width":64,"height":48,"codec":"mpeg4"}});
        assert_eq!(round_trip_result("file.preview", video.clone()), Ok(video));
    }

    #[test]
    fn every_method_has_a_class() {
        assert_eq!(METHODS.len(), 78);
        assert!(METHODS.iter().all(|method| class(method).is_some()));
    }
}
