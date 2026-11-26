//! Server events: the `event.*` notifications a daemon sends.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::rpc::RpcError;
use crate::types::{Control, Count, Digest, Id, Location, Object, Operation, Revision, Row, U64, optional};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperationEvent {
    pub operation: Operation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Put,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RowChange {
    pub action: Action,
    pub kind: String,
    pub id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub row: Option<Row>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateEvent {
    pub subscription_id: Id,
    pub sequence: U64,
    pub changes: Vec<RowChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResyncRequired {
    pub subscription_id: Id,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamCredit {
    pub stream: Count,
    pub through: U64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamComplete {
    pub stream: Count,
    pub sha256: Digest,
    pub length: U64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StreamFailed {
    pub stream: Count,
    pub error: RpcError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RefusedReason {
    NotReady,
    Held,
    Limit,
    Io,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputRefused {
    pub attachment_id: Id,
    pub offset: U64,
    pub length: Count,
    pub reason: RefusedReason,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub control: Option<Control>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDelivered {
    pub attachment_id: Id,
    pub offset: U64,
    pub length: Count,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalReset {
    pub attachment_id: Id,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileChangeKind {
    Changed,
    Replaced,
    Deleted,
    Renamed,
    ChildAdded,
    ChildRemoved,
    ChildRenamed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub location: Location,
    pub kind: FileChangeKind,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub to: Option<Location>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "optional")]
    pub native_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEvent {
    pub subscription_id: Id,
    pub sequence: U64,
    pub changes: Vec<FileChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsChanged {
    pub revision: Revision,
}

macro_rules! events {
    ($($name:literal => $variant:ident($params:ty);)*) => {
        /// A decoded server event.
        #[derive(Clone, Debug, PartialEq)]
        pub enum DaemonEvent {
            $($variant($params),)*
        }

        impl DaemonEvent {
            /// Decodes an event's parameters by its method. An unknown event
            /// is an error, which invalidates the resource it concerns.
            pub fn decode(method: &str, params: Object) -> Result<Self, String> {
                match method {
                    $($name => decode(params).map(Self::$variant),)*
                    other => Err(format!("unknown event {other:?}")),
                }
            }

            pub fn method(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => $name,)*
                }
            }

            pub fn params(&self) -> Object {
                let value = match self {
                    $(Self::$variant(params) => serde_json::to_value(params),)*
                };
                match value.expect("events serialize") {
                    Value::Object(object) => object,
                    _ => unreachable!("events serialize as objects"),
                }
            }

            /// The event as a JSON-RPC notification.
            pub fn to_value(&self) -> Value {
                crate::rpc::Event { method: self.method().to_string(), params: self.params() }.to_value()
            }
        }

        /// Every core event.
        pub const EVENTS: &[&str] = &[$($name),*];
    };
}

fn decode<T: DeserializeOwned>(params: Object) -> Result<T, String> {
    serde_json::from_value(Value::Object(params)).map_err(|error| error.to_string())
}

events! {
    "event.operation" => Operation(Box<OperationEvent>);
    "event.state" => State(StateEvent);
    "event.resyncRequired" => ResyncRequired(ResyncRequired);
    "event.streamCredit" => StreamCredit(StreamCredit);
    "event.streamComplete" => StreamComplete(StreamComplete);
    "event.streamFailed" => StreamFailed(StreamFailed);
    "event.inputRefused" => InputRefused(InputRefused);
    "event.inputDelivered" => InputDelivered(InputDelivered);
    "event.terminalReset" => TerminalReset(TerminalReset);
    "event.file" => File(FileEvent);
    "event.settingsChanged" => SettingsChanged(SettingsChanged);
}
