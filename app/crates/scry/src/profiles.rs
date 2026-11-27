//! Connection profiles: a name, the route to a daemon and the workspace it
//! must serve. Secrets are kept apart, in [`crate::secrets`].

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use scryne_client::pending::{Pending, PendingStore};
use scryne_protocol::types::{Digest, Id};
use scryned::platform;
use serde::{Deserialize, Serialize};

/// The program that administers a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    Podman,
    Docker,
}

impl Engine {
    pub fn program(self) -> &'static str {
        match self {
            Self::Podman => "podman",
            Self::Docker => "docker",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Route {
    /// The daemon of this OS user, found by its protected descriptor.
    Local,
    /// A daemon on another host, through `ssh -T <destination> <scry>
    /// remote bridge`: no PTY, the host verified by `ssh`.
    Ssh { destination: String, scry: String },
    /// A daemon in an existing container: its published WSS port when the
    /// profile names one, otherwise `<engine> exec -i <container> <scry>
    /// remote bridge`. No SSH.
    Container {
        engine: Engine,
        container: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<String>,
        scry: String,
        /// `host:port` of the container's published WSS listener.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        published: Option<String>,
    },
    /// A daemon's private WSS listener, such as a Tailscale node name.
    Wss { url: String },
}

/// Whom a remote route trusts for TLS. The local route trusts the pin in
/// the protected descriptor it reads each time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Trust {
    /// Only this public key: from the descriptor read at login, or given.
    Pin {
        #[serde(rename = "spkiSha256")]
        spki_sha256: Digest,
    },
    /// Certificates for the URL's host that chain to these PEM roots.
    Ca { pem: String },
    /// Certificates for the URL's host the operating system trusts.
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub route: Route,
    pub workspace_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<Trust>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profiles {
    pub installation_id: Option<Id>,
    pub current: Option<String>,
    pub profiles: BTreeMap<String, Profile>,
}

fn invalid(error: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn load<T: Default + for<'de> Deserialize<'de>>(path: &Path) -> io::Result<T> {
    match platform::read_private(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(invalid),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error),
    }
}

fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        platform::private_dir(dir)?;
    }
    platform::write_private(path, &serde_json::to_vec_pretty(value).expect("client files serialize"))
}

/// A profile name: 1 to 64 letters, digits, `.`, `_` or `-`.
pub fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl Profiles {
    pub fn path(config: &Path) -> PathBuf {
        config.join("profiles.json")
    }

    pub fn load(config: &Path) -> io::Result<Self> {
        load(&Self::path(config))
    }

    pub fn save(&self, config: &Path) -> io::Result<()> {
        save(&Self::path(config), self)
    }
}

/// Pending-operation records in one protected file.
pub struct PendingFile {
    pub path: PathBuf,
}

impl PendingFile {
    pub fn new(state: &Path) -> Self {
        Self { path: state.join("pending.json") }
    }

    fn all(&self) -> io::Result<Vec<Pending>> {
        load(&self.path)
    }
}

impl PendingStore for PendingFile {
    type Error = io::Error;

    fn put(&mut self, pending: &Pending) -> io::Result<()> {
        let mut all = self.all()?;
        all.retain(|record| {
            !(record.workspace_id == pending.workspace_id && record.operation_id == pending.operation_id)
        });
        all.push(pending.clone());
        save(&self.path, &all)
    }

    fn remove(&mut self, workspace_id: &Id, operation_id: &Id) -> io::Result<()> {
        let mut all = self.all()?;
        let before = all.len();
        all.retain(|record| !(&record.workspace_id == workspace_id && &record.operation_id == operation_id));
        if all.len() == before { Ok(()) } else { save(&self.path, &all) }
    }

    fn list(&self, workspace_id: &Id) -> io::Result<Vec<Pending>> {
        Ok(self.all()?.into_iter().filter(|record| &record.workspace_id == workspace_id).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(valid_name("local"));
        assert!(valid_name("ubuntu-box.2"));
        assert!(!valid_name(""));
        assert!(!valid_name("a/b"));
        assert!(!valid_name(&"x".repeat(65)));
    }

    #[test]
    fn profiles_and_pending_records_round_trip() {
        let dir = std::env::temp_dir().join(format!("scry-profiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut profiles = Profiles::load(&dir).unwrap();
        assert_eq!(profiles, Profiles::default());
        profiles.current = Some("local".into());
        profiles
            .profiles
            .insert("local".into(), Profile { route: Route::Local, workspace_id: Id::new("w1").unwrap(), trust: None });
        let ssh = Route::Ssh { destination: "box".into(), scry: "scry".into() };
        let pin = Trust::Pin { spki_sha256: Digest([7; 32]) };
        profiles
            .profiles
            .insert("box".into(), Profile { route: ssh, workspace_id: Id::new("w2").unwrap(), trust: Some(pin) });
        profiles.save(&dir).unwrap();
        assert_eq!(Profiles::load(&dir).unwrap(), profiles);
        let mut pending = PendingFile::new(&dir);
        let record = Pending {
            workspace_id: Id::new("w1").unwrap(),
            operation_id: Id::new("op1").unwrap(),
            method: "credential.issue".into(),
            params: scryne_protocol::types::Object::new(),
            sent_ms: 1,
        };
        pending.put(&record).unwrap();
        assert_eq!(pending.list(&record.workspace_id).unwrap(), vec![record.clone()]);
        pending.remove(&record.workspace_id, &record.operation_id).unwrap();
        assert_eq!(pending.list(&record.workspace_id).unwrap(), Vec::new());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
