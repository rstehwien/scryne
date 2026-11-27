//! File uploads: bytes a connection sends for a later save, staged on the
//! daemon's disk, verified against the declared length and digest, usable
//! once by that connection. An unfinished upload with no progress for 30
//! seconds fails; a verified one unused for 60 seconds expires.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use scryne_protocol::Limits;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Hasher, Id};

use super::limit;
use crate::platform;

pub const PROGRESS: Duration = Duration::from_secs(30);
pub const UNUSED: Duration = Duration::from_secs(60);

enum State {
    Receiving { file: File, hasher: Hasher, received: u64 },
    Ready,
}

struct Upload {
    connection: Id,
    stream: u32,
    length: u64,
    sha256: Digest,
    state: State,
    since: Instant,
}

/// What a frame did to its upload.
#[derive(Debug, PartialEq)]
pub enum Fed {
    More,
    /// Every byte arrived and matched the declared digest.
    Complete {
        sha256: Digest,
        length: u64,
    },
    /// The upload is gone; its partial bytes never publish.
    Failed(RpcError),
}

/// A verified upload a save took: its staged file and staging bytes,
/// released when the save no longer needs them.
pub struct Taken {
    pub path: PathBuf,
    pub length: u64,
    pub sha256: Digest,
}

pub struct Uploads {
    dir: PathBuf,
    per_connection: u32,
    save_bytes: u64,
    staging_limit: u64,
    staging: AtomicU64,
    table: Mutex<HashMap<Id, Upload>>,
}

fn gone() -> RpcError {
    RpcError::app(ErrorKind::NotFound, "No such upload on this connection")
}

impl Uploads {
    pub fn new(dir: PathBuf, limits: &Limits) -> Self {
        // Staged uploads do not outlive the daemon.
        let _ = std::fs::remove_dir_all(&dir);
        Self {
            dir,
            per_connection: limits.uploads_per_connection,
            save_bytes: u64::from(limits.save_bytes),
            staging_limit: u64::from(limits.staging_bytes),
            staging: AtomicU64::new(0),
            table: Mutex::new(HashMap::new()),
        }
    }

    fn path(&self, upload: &Id) -> PathBuf {
        self.dir.join(upload.as_str())
    }

    /// Staging bytes in use.
    pub fn staged(&self) -> u64 {
        self.staging.load(Ordering::SeqCst)
    }

    /// Returns `bytes` of staging capacity.
    pub fn release(&self, bytes: u64) {
        self.staging.fetch_sub(bytes.min(self.staged()), Ordering::SeqCst);
    }

    /// Admits a new upload on `stream`, within the connection's upload
    /// count, `saveBytes` and `stagingBytes`.
    pub fn open(&self, connection: &Id, upload: &Id, stream: u32, length: u64, sha256: Digest) -> Result<(), RpcError> {
        if length > self.save_bytes {
            return Err(limit("saveBytes", self.save_bytes));
        }
        let mut table = self.table.lock().expect("uploads lock");
        let mine = table.values().filter(|upload| &upload.connection == connection).count();
        if mine >= usize::try_from(self.per_connection).unwrap_or(usize::MAX) {
            return Err(limit("uploadsPerConnection", self.per_connection));
        }
        let mut current = self.staging.load(Ordering::SeqCst);
        loop {
            if current.saturating_add(length) > self.staging_limit {
                return Err(limit("stagingBytes", self.staging_limit));
            }
            match self.staging.compare_exchange(current, current + length, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => break,
                Err(now) => current = now,
            }
        }
        let file = platform::private_dir(&self.dir)
            .and_then(|()| std::fs::OpenOptions::new().write(true).create_new(true).open(self.path(upload)));
        let file = match file {
            Ok(file) => file,
            Err(error) => {
                self.release(length);
                return Err(super::fs_error(&error, "Staging the upload"));
            }
        };
        let state = State::Receiving { file, hasher: Hasher::default(), received: 0 };
        let entry = Upload { connection: connection.clone(), stream, length, sha256, state, since: Instant::now() };
        table.insert(upload.clone(), entry);
        Ok(())
    }

    fn drop_upload(&self, table: &mut HashMap<Id, Upload>, id: &Id) {
        if let Some(upload) = table.remove(id) {
            let _ = std::fs::remove_file(self.path(id));
            self.release(upload.length);
        }
    }

    /// Takes in the bytes of one frame, which the stream table already
    /// checked for offset and credit.
    pub fn feed(&self, id: &Id, bytes: &[u8], last: bool) -> Fed {
        let mut table = self.table.lock().expect("uploads lock");
        let Some(upload) = table.get_mut(id) else { return Fed::Failed(gone()) };
        let State::Receiving { file, hasher, received } = &mut upload.state else {
            return Fed::Failed(RpcError::app(ErrorKind::InvalidState, "The upload is complete"));
        };
        if let Err(error) = file.write_all(bytes) {
            let error = super::fs_error(&error, "Staging the upload");
            self.drop_upload(&mut table, id);
            return Fed::Failed(error);
        }
        hasher.update(bytes);
        *received += u64::try_from(bytes.len()).expect("usize fits u64");
        upload.since = Instant::now();
        if !last {
            return Fed::More;
        }
        let (received, length, declared) = (*received, upload.length, upload.sha256);
        let digest = std::mem::take(hasher).finish();
        let synced = file.sync_all();
        let failure = if received != length {
            Some(RpcError::invalid_params(format!("The upload ended at {received} of {length} bytes")))
        } else if digest != declared {
            Some(RpcError::invalid_params("The upload's bytes do not match its digest"))
        } else {
            synced.err().map(|error| super::fs_error(&error, "Staging the upload"))
        };
        if let Some(error) = failure {
            self.drop_upload(&mut table, id);
            return Fed::Failed(error);
        }
        upload.state = State::Ready;
        Fed::Complete { sha256: digest, length }
    }

    /// Takes a verified upload of `connection` for a save, once. Its
    /// staging bytes stay reserved until the caller releases them.
    pub fn take(&self, connection: &Id, id: &Id, sha256: &Digest, length: u64) -> Result<Taken, RpcError> {
        let mut table = self.table.lock().expect("uploads lock");
        let upload = table.get(id).filter(|upload| &upload.connection == connection).ok_or_else(gone)?;
        if !matches!(upload.state, State::Ready) {
            return Err(RpcError::app(ErrorKind::InvalidState, "The upload is not complete"));
        }
        if &upload.sha256 != sha256 || upload.length != length {
            return Err(RpcError::invalid_params("sha256 and length must match the upload"));
        }
        let upload = table.remove(id).expect("found above");
        Ok(Taken { path: self.path(id), length: upload.length, sha256: upload.sha256 })
    }

    /// Returns an upload a save did not consume, ready for another try.
    pub fn untake(&self, connection: &Id, id: &Id, taken: &Taken) {
        let upload = Upload {
            connection: connection.clone(),
            stream: 0,
            length: taken.length,
            sha256: taken.sha256,
            state: State::Ready,
            since: Instant::now(),
        };
        self.table.lock().expect("uploads lock").insert(id.clone(), upload);
    }

    /// The stream of an upload, while it is receiving.
    pub fn cancel(&self, connection: &Id, stream: u32) {
        let mut table = self.table.lock().expect("uploads lock");
        let id = table
            .iter()
            .find(|(_, upload)| &upload.connection == connection && upload.stream == stream)
            .map(|(id, _)| id.clone());
        if let Some(id) = id {
            self.drop_upload(&mut table, &id);
        }
    }

    /// Expires a connection's stalled and unused uploads; the streams of
    /// those that failed while receiving.
    pub fn expire(&self, connection: &Id, now: Instant) -> Vec<u32> {
        let mut table = self.table.lock().expect("uploads lock");
        let mut failed = Vec::new();
        let expired: Vec<Id> = table
            .iter()
            .filter(|(_, upload)| &upload.connection == connection)
            .filter(|(_, upload)| {
                let idle = now.saturating_duration_since(upload.since);
                match upload.state {
                    State::Receiving { .. } if idle >= PROGRESS => {
                        failed.push(upload.stream);
                        true
                    }
                    State::Ready => idle >= UNUSED,
                    State::Receiving { .. } => false,
                }
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.drop_upload(&mut table, &id);
        }
        failed
    }

    pub fn disconnect(&self, connection: &Id) {
        let mut table = self.table.lock().expect("uploads lock");
        let mine: Vec<Id> =
            table.iter().filter(|(_, upload)| &upload.connection == connection).map(|(id, _)| id.clone()).collect();
        for id in mine {
            self.drop_upload(&mut table, &id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uploads(name: &str) -> (Uploads, PathBuf) {
        let dir = std::env::temp_dir().join(format!("scryned-uploads-{name}-{}", std::process::id()));
        let limits = Limits { uploads_per_connection: 2, staging_bytes: 10, ..Limits::default() };
        (Uploads::new(dir.clone(), &limits), dir)
    }

    fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    #[test]
    fn uploads_verify_bound_and_expire() {
        let (uploads, dir) = uploads("verify");
        let c = id("c1");
        uploads.open(&c, &id("u1"), 1, 3, Digest::of(b"abc")).unwrap();
        assert_eq!(uploads.feed(&id("u1"), b"ab", false), Fed::More);
        assert_eq!(uploads.feed(&id("u1"), b"c", true), Fed::Complete { sha256: Digest::of(b"abc"), length: 3 });
        uploads.open(&c, &id("u2"), 2, 3, Digest::of(b"abc")).unwrap();
        let error = uploads.open(&c, &id("u3"), 3, 1, Digest::of(b"a")).unwrap_err();
        assert_eq!(error.data.unwrap().details.unwrap()["resource"], "uploadsPerConnection");
        let error = uploads.open(&id("c2"), &id("u4"), 4, 5, Digest::of(b"abcde")).unwrap_err();
        assert_eq!(error.data.unwrap().details.unwrap()["resource"], "stagingBytes");
        assert!(matches!(uploads.feed(&id("u2"), b"abd", true), Fed::Failed(_)), "a digest mismatch fails");
        assert_eq!(uploads.staged(), 3);
        assert!(uploads.take(&id("c2"), &id("u1"), &Digest::of(b"abc"), 3).is_err(), "another connection's");
        let now = Instant::now();
        assert_eq!(uploads.expire(&c, now + PROGRESS), Vec::<u32>::new());
        uploads.open(&c, &id("u5"), 5, 3, Digest::of(b"abc")).unwrap();
        assert_eq!(uploads.expire(&c, now + UNUSED + Duration::from_secs(1)), vec![5], "stalled and unused both go");
        assert_eq!(uploads.staged(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
