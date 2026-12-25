//! The credential store: one verifier per token, never the secret. The
//! `scryned token` command and the running daemon share it; writers take
//! its lock and replace the file atomically, and readers reload it when it
//! changes.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use scryne_protocol::methods::{CredentialRow, CredentialSource};
use scryne_protocol::types::{Digest, Hasher, Id, Time, base64url};
use serde::{Deserialize, Serialize};

use crate::platform;

/// One token's record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub credential_id: Id,
    pub label: String,
    pub created_at: Time,
    pub revoked: bool,
    pub source: CredentialSource,
    pub verifier: Digest,
}

#[derive(Default, Serialize, Deserialize)]
struct File_ {
    credentials: Vec<Entry>,
}

/// The one-way verifier of a token secret. Secrets are 256 random bits, so
/// a plain hash cannot be searched.
pub fn verifier(secret: &str) -> Digest {
    let mut hasher = Hasher::default();
    hasher.update(b"scryned-token-v1\0");
    hasher.update(secret.as_bytes());
    hasher.finish()
}

/// Compares two digests in time independent of where they differ.
fn same(a: &Digest, b: &Digest) -> bool {
    a.0.iter().zip(b.0.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub struct Store {
    path: PathBuf,
    lock: PathBuf,
    entries: Vec<Entry>,
    seen: Option<platform::Stamp>,
    /// The `credentials` limit, tombstones included.
    pub limit: usize,
    /// Another writer changed the entries and [`Store::poll`] has not said so.
    changed: bool,
}

impl Store {
    pub fn open(state: &Path, limit: usize) -> io::Result<Self> {
        platform::private_dir(state)?;
        let mut store = Self {
            path: state.join("credentials.json"),
            lock: state.join("credentials.lock"),
            entries: Vec::new(),
            seen: None,
            changed: false,
            limit,
        };
        store.reload()?;
        Ok(store)
    }

    /// Reads the file again if it changed; reports whether it did.
    pub fn reload(&mut self) -> io::Result<bool> {
        // Every write is a rename, so the file's identity changes with it.
        let seen = match File::open(&self.path) {
            Ok(file) => Some(platform::stamp(&file)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if seen.is_some() && seen == self.seen {
            return Ok(false);
        }
        let entries = if seen.is_none() {
            Vec::new()
        } else {
            let file: File_ = serde_json::from_slice(&platform::read_private(&self.path)?)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            file.credentials
        };
        let changed = entries != self.entries;
        self.entries = entries;
        self.seen = seen;
        Ok(changed)
    }

    /// Whether another writer changed the store since the last call: now,
    /// or in a change that [`Self::authenticate`] or one of this store's own
    /// writes read first.
    pub fn poll(&mut self) -> io::Result<bool> {
        self.notice()?;
        Ok(std::mem::take(&mut self.changed))
    }

    /// Reads another writer's change, kept for [`Self::poll`] to report.
    fn notice(&mut self) -> io::Result<()> {
        self.changed |= self.reload()?;
        Ok(())
    }

    /// The credential a secret belongs to, reloading before a refusal so a
    /// token minted a moment ago works.
    pub fn authenticate(&mut self, secret: &str) -> io::Result<Option<Id>> {
        if let Some(id) = self.find(secret) {
            return Ok(Some(id));
        }
        self.notice()?;
        Ok(self.find(secret))
    }

    fn find(&self, secret: &str) -> Option<Id> {
        let presented = verifier(secret);
        let mut found = None;
        for entry in &self.entries {
            if same(&entry.verifier, &presented) && !entry.revoked {
                found = Some(entry.credential_id.clone());
            }
        }
        found
    }

    pub fn is_revoked(&self, id: &Id) -> bool {
        self.entries.iter().any(|entry| &entry.credential_id == id && entry.revoked)
    }

    pub fn rows(&self) -> Vec<CredentialRow> {
        self.entries
            .iter()
            .map(|entry| CredentialRow {
                credential_id: entry.credential_id.clone(),
                label: entry.label.clone(),
                created_at: entry.created_at.clone(),
                revoked: entry.revoked,
                source: entry.source,
            })
            .collect()
    }

    /// Runs `change` under the store lock on the current file, then writes
    /// the result atomically.
    fn change<T>(&mut self, change: impl FnOnce(&mut Vec<Entry>) -> io::Result<T>) -> io::Result<T> {
        let _lock = lock(&self.lock)?;
        self.seen = None;
        self.notice()?;
        let mut entries = self.entries.clone();
        let result = change(&mut entries)?;
        let file = File_ { credentials: entries };
        platform::write_private(&self.path, &serde_json::to_vec_pretty(&file).expect("credentials serialize"))?;
        self.seen = None;
        self.reload()?;
        Ok(result)
    }

    /// Records a new token and returns its secret. Fails with
    /// `QuotaExceeded` when the store is full.
    pub fn issue(
        &mut self,
        credential_id: Id,
        label: &str,
        source: CredentialSource,
        created_at: Time,
        random: [u8; 32],
    ) -> io::Result<String> {
        let secret = base64url(&random);
        let limit = self.limit;
        let entry = Entry {
            credential_id,
            label: label.to_string(),
            created_at,
            revoked: false,
            source,
            verifier: verifier(&secret),
        };
        self.change(|entries| {
            if entries.len() >= limit {
                return Err(io::Error::new(io::ErrorKind::QuotaExceeded, "the credential store is full"));
            }
            entries.push(entry);
            Ok(())
        })?;
        Ok(secret)
    }

    /// Revokes one token: `None` when there is no such credential.
    pub fn revoke(&mut self, id: &Id) -> io::Result<Option<()>> {
        self.change(|entries| {
            Ok(entries.iter_mut().find(|entry| &entry.credential_id == id).map(|entry| entry.revoked = true))
        })
    }

    /// Revokes every token; returns how many were live.
    pub fn revoke_all(&mut self) -> io::Result<usize> {
        self.change(|entries| {
            let live = entries.iter().filter(|entry| !entry.revoked).count();
            for entry in entries.iter_mut() {
                entry.revoked = true;
            }
            Ok(live)
        })
    }
}

fn lock(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    file.lock()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scryned-credentials-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    fn now() -> Time {
        Time::parse("2026-11-25T10:00:00.000Z").unwrap()
    }

    #[test]
    fn tokens_authenticate_until_revoked_and_revoking_one_leaves_the_others() {
        let dir = scratch("revoke");
        let mut store = Store::open(&dir, 10).unwrap();
        let a = store.issue(id("cA"), "a", CredentialSource::Cli, now(), [1; 32]).unwrap();
        let b = store.issue(id("cB"), "b", CredentialSource::Issued, now(), [2; 32]).unwrap();
        assert_eq!(a.len(), 43);
        assert_eq!(store.authenticate(&a).unwrap(), Some(id("cA")));
        store.revoke(&id("cB")).unwrap().unwrap();
        assert_eq!(store.authenticate(&b).unwrap(), None);
        assert_eq!(store.authenticate(&a).unwrap(), Some(id("cA")));
        assert_eq!(store.revoke(&id("nope")).unwrap(), None);
        let text = std::fs::read_to_string(dir.join("credentials.json")).unwrap();
        assert!(!text.contains(&a) && !text.contains(&b), "secrets are not stored");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_writers_change_is_reported_though_a_sign_in_or_an_issue_read_it_first() {
        let dir = scratch("reported");
        let mut daemon = Store::open(&dir, 10).unwrap();
        let mut command = Store::open(&dir, 10).unwrap();
        for name in ["c1", "c2"] {
            command.issue(id(name), "cli", CredentialSource::Cli, now(), [3; 32]).unwrap();
        }
        assert!(daemon.poll().unwrap());
        assert!(!daemon.poll().unwrap(), "reported once");
        command.revoke(&id("c1")).unwrap();
        assert_eq!(daemon.authenticate("wrong").unwrap(), None);
        assert!(daemon.poll().unwrap(), "read by a refused sign-in");
        command.revoke(&id("c2")).unwrap();
        daemon.issue(id("c3"), "own", CredentialSource::Issued, now(), [4; 32]).unwrap();
        assert!(daemon.poll().unwrap(), "read by the daemon's own change");
        daemon.revoke(&id("c3")).unwrap();
        assert!(!daemon.poll().unwrap(), "its own changes are not another writer's");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_writer_is_seen_and_the_limit_counts_tombstones() {
        let dir = scratch("reload");
        let mut daemon = Store::open(&dir, 2).unwrap();
        let mut command = Store::open(&dir, 2).unwrap();
        let secret = command.issue(id("c1"), "cli", CredentialSource::Cli, now(), [3; 32]).unwrap();
        assert_eq!(daemon.authenticate(&secret).unwrap(), Some(id("c1")), "reloaded before refusing");
        command.revoke(&id("c1")).unwrap();
        command.issue(id("c2"), "x", CredentialSource::Cli, now(), [4; 32]).unwrap();
        let full = command.issue(id("c3"), "y", CredentialSource::Cli, now(), [5; 32]).unwrap_err();
        assert_eq!(full.kind(), io::ErrorKind::QuotaExceeded);
        assert!(daemon.reload().unwrap());
        assert!(daemon.is_revoked(&id("c1")));
        assert_eq!(daemon.revoke_all().unwrap(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
