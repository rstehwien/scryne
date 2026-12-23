//! Retained save recovery: each admitted save's submitted bytes, and the
//! checked preimage of a replace, kept in protected daemon storage until
//! the client acknowledges the operation or its record expires. Capacity
//! is reserved before admission; a full store refuses the save first.

use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use scryne_protocol::methods::RecoveryPart;
use scryne_protocol::rpc::RpcError;
use scryne_protocol::types::Id;

use super::limit;
use crate::{ops, platform};

pub struct Recovery {
    dir: PathBuf,
    /// Bytes stored and reserved.
    used: AtomicU64,
    limit: u64,
}

/// Capacity held for one save; whatever it does not keep is released.
pub struct Reservation<'a> {
    recovery: &'a Recovery,
    bytes: u64,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.recovery.release_bytes(self.bytes);
    }
}

impl Reservation<'_> {
    /// Moves `bytes` of the reservation into stored recovery. A file that
    /// grew after its length was reserved can keep more than that: what is
    /// stored is counted all the same, since its release subtracts it.
    pub fn stored(&mut self, bytes: u64) {
        let reserved = bytes.min(self.bytes);
        self.bytes -= reserved;
        self.recovery.used.fetch_add(bytes - reserved, Ordering::SeqCst);
    }
}

fn part_name(part: RecoveryPart) -> &'static str {
    match part {
        RecoveryPart::Preimage => "preimage",
        RecoveryPart::Submitted => "submitted",
    }
}

const PARTS: [RecoveryPart; 2] = [RecoveryPart::Preimage, RecoveryPart::Submitted];

impl Recovery {
    /// Opens the store, removing what belongs to no retained operation.
    pub fn open(dir: PathBuf, limit: u64, ops: &ops::Operations) -> Self {
        let recovery = Self { dir, used: AtomicU64::new(0), limit };
        let _ = platform::private_dir(&recovery.dir);
        let kept: u64 = recovery.sweep(ops);
        recovery.used.store(kept, Ordering::SeqCst);
        recovery
    }

    /// Removes the parts of operations whose records expired; the bytes
    /// still kept.
    pub fn sweep(&self, ops: &ops::Operations) -> u64 {
        let mut kept = 0;
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return 0 };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let operation = name.split('.').next().and_then(|id| Id::new(id).ok());
            let length = entry.metadata().map_or(0, |meta| meta.len());
            if operation.is_some_and(|id| ops.get(&id).is_some()) {
                kept += length;
            } else if std::fs::remove_file(entry.path()).is_ok() {
                self.release_bytes(length);
            }
        }
        kept
    }

    pub fn path(&self, operation: &Id, part: RecoveryPart) -> PathBuf {
        self.dir.join(format!("{}.{}", operation.as_str(), part_name(part)))
    }

    /// Reserves `bytes`, or refuses with `operationRecoveryBytes`.
    pub fn reserve(&self, bytes: u64) -> Result<Reservation<'_>, RpcError> {
        let mut current = self.used.load(Ordering::SeqCst);
        loop {
            if current.saturating_add(bytes) > self.limit {
                return Err(limit("operationRecoveryBytes", self.limit));
            }
            match self.used.compare_exchange(current, current + bytes, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => return Ok(Reservation { recovery: self, bytes }),
                Err(now) => current = now,
            }
        }
    }

    /// Creates the file a part is written to.
    pub fn create(&self, operation: &Id, part: RecoveryPart) -> io::Result<File> {
        platform::private_dir(&self.dir)?;
        std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(self.path(operation, part))
    }

    fn release_bytes(&self, bytes: u64) {
        let _ = self.used.try_update(Ordering::SeqCst, Ordering::SeqCst, |used| Some(used.saturating_sub(bytes)));
    }

    /// Removes a part its save no longer needs; its bytes are still under
    /// the save's reservation, which releases them.
    pub fn discard(&self, operation: &Id, part: RecoveryPart) {
        let _ = std::fs::remove_file(self.path(operation, part));
    }

    /// The bytes stored for an operation.
    pub fn kept(&self, operation: &Id) -> u64 {
        PARTS
            .into_iter()
            .filter_map(|part| std::fs::metadata(self.path(operation, part)).ok())
            .map(|meta| meta.len())
            .sum()
    }

    /// Drops one stored part.
    fn release_part(&self, operation: &Id, part: RecoveryPart) {
        let path = self.path(operation, part);
        if let Ok(meta) = std::fs::metadata(&path)
            && std::fs::remove_file(&path).is_ok()
        {
            self.release_bytes(meta.len());
        }
    }

    /// Drops an operation's retained parts.
    pub fn release(&self, operation: &Id) {
        for part in PARTS {
            self.release_part(operation, part);
        }
    }

    pub fn used(&self) -> u64 {
        self.used.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_save_kept_is_counted_even_past_its_reservation() {
        let recovery = Recovery { dir: PathBuf::new(), used: AtomicU64::new(0), limit: 100 };
        let mut reservation = recovery.reserve(10).unwrap();
        reservation.stored(25);
        drop(reservation);
        assert_eq!(recovery.used(), 25, "the file grew after its length was reserved");
        let mut reservation = recovery.reserve(10).unwrap();
        reservation.stored(4);
        drop(reservation);
        assert_eq!(recovery.used(), 29);
    }
}
