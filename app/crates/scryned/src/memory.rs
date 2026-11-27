//! Daemon-wide byte accounts: `daemonMemoryBytes`, which terminal state,
//! checkpoints, connection queues, snapshots and worker buffers charge as
//! they allocate, and `checkpointBytesGlobal`, which in-progress
//! checkpoint copies charge.
//!
//! An account never lets its charges pass its limit. New work (a session,
//! a checkpoint, a snapshot, history growth, a read buffer) must also
//! leave the account's reserve free; running traffic (queued events and
//! terminal output for existing viewers) may use the reserve. So a full
//! account refuses new work while the sessions and viewers it has keep
//! working, and a viewer that cannot be served even from the reserve is
//! shed.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::Count;
use serde_json::json;

/// One byte account.
pub struct Memory {
    resource: &'static str,
    limit: Count,
    reserve: u64,
    used: AtomicU64,
}

/// Bytes charged to an account, released when dropped.
pub struct Charge {
    memory: Option<Arc<Memory>>,
    bytes: u64,
}

/// Whether a charge is new work or running traffic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Must leave the reserve free.
    Admit,
    /// May use the reserve.
    Traffic,
}

impl Memory {
    /// An account of `limit` bytes for `resource`, keeping `reserve` of
    /// them for running traffic.
    pub fn new(resource: &'static str, limit: Count, reserve: u64) -> Arc<Self> {
        Arc::new(Self { resource, limit, reserve: reserve.min(u64::from(limit)), used: AtomicU64::new(0) })
    }

    /// The `daemonMemoryBytes` account of `limits`: its reserve is one
    /// connection's queue, at most an eighth of the budget.
    pub fn daemon(limits: &scryne_protocol::Limits) -> Arc<Self> {
        let limit = limits.daemon_memory_bytes;
        let reserve = (u64::from(limit) / 8).min(u64::from(limits.connection_queue_bytes));
        Self::new("daemonMemoryBytes", limit, reserve)
    }

    /// The `checkpointBytesGlobal` account of `limits`.
    pub fn checkpoints(limits: &scryne_protocol::Limits) -> Arc<Self> {
        Self::new("checkpointBytesGlobal", limits.checkpoint_bytes_global, 0)
    }

    /// An account that never refuses, for tests of other parts.
    pub fn unlimited() -> Arc<Self> {
        Self::new("unlimited", Count::MAX, 0)
    }

    /// Bytes charged now.
    pub fn used(&self) -> u64 {
        self.used.load(Ordering::SeqCst)
    }

    fn ceiling(&self, kind: Kind) -> u64 {
        match kind {
            Kind::Admit => u64::from(self.limit) - self.reserve,
            Kind::Traffic => u64::from(self.limit),
        }
    }

    /// Bytes a charge of `kind` could take now.
    pub fn available(&self, kind: Kind) -> u64 {
        self.ceiling(kind).saturating_sub(self.used())
    }

    /// Adds `bytes` if the total stays within the ceiling of `kind`.
    fn add(&self, bytes: u64, kind: Kind) -> bool {
        let ceiling = self.ceiling(kind);
        self.used
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |used| {
                used.checked_add(bytes).filter(|total| *total <= ceiling)
            })
            .is_ok()
    }

    fn release(&self, bytes: u64) {
        let _ = self.used.try_update(Ordering::SeqCst, Ordering::SeqCst, |used| Some(used.saturating_sub(bytes)));
    }

    /// The refusal of new work this account cannot hold.
    pub fn refusal(&self) -> RpcError {
        RpcError::app(ErrorKind::Limit, format!("{} exceeded", self.resource))
            .with_details(json!({"resource": self.resource, "limit": self.limit}))
    }

    /// Charges new work of `bytes`, or refuses it with this account's
    /// resource.
    pub fn admit(self: &Arc<Self>, bytes: u64) -> Result<Charge, RpcError> {
        self.charge(bytes, Kind::Admit).ok_or_else(|| self.refusal())
    }

    /// Charges `bytes` of `kind`; `None` when they do not fit.
    pub fn charge(self: &Arc<Self>, bytes: u64, kind: Kind) -> Option<Charge> {
        self.add(bytes, kind).then(|| Charge { memory: Some(Arc::clone(self)), bytes })
    }

    /// An empty charge on this account, to grow later.
    pub fn empty(self: &Arc<Self>) -> Charge {
        Charge { memory: Some(Arc::clone(self)), bytes: 0 }
    }
}

impl Charge {
    /// A charge on no account.
    pub fn none() -> Self {
        Self { memory: None, bytes: 0 }
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The refusal of new work on this charge's account.
    pub fn refusal(&self) -> RpcError {
        self.memory.as_ref().map_or_else(|| RpcError::app(ErrorKind::Limit, "No memory"), |memory| memory.refusal())
    }

    /// Grows by `more` within the ceiling of `kind`; false leaves the
    /// charge as it was.
    pub fn grow(&mut self, more: u64, kind: Kind) -> bool {
        let Some(memory) = &self.memory else { return true };
        if more == 0 || memory.add(more, kind) {
            self.bytes += more;
            return true;
        }
        false
    }

    /// Grows by as much of `more` as fits; the bytes added.
    pub fn grow_up_to(&mut self, more: u64, kind: Kind) -> u64 {
        let Some(memory) = &self.memory else {
            self.bytes += more;
            return more;
        };
        loop {
            let take = more.min(memory.available(kind));
            if take == 0 {
                return 0;
            }
            if memory.add(take, kind) {
                self.bytes += take;
                return take;
            }
        }
    }

    /// Releases `less` of the charge.
    pub fn shrink(&mut self, less: u64) {
        let less = less.min(self.bytes);
        self.bytes -= less;
        if let Some(memory) = &self.memory {
            memory.release(less);
        }
    }

    /// Changes the charge to `bytes`: shrinking always works, growing
    /// within the ceiling of `kind`.
    pub fn resize(&mut self, bytes: u64, kind: Kind) -> bool {
        if let Some(more) = bytes.checked_sub(self.bytes) {
            self.grow(more, kind)
        } else {
            self.shrink(self.bytes - bytes);
            true
        }
    }

    /// Takes over `other`'s bytes; both must be on the same account.
    pub fn absorb(&mut self, mut other: Self) {
        match (&self.memory, &other.memory) {
            (Some(mine), Some(theirs)) if Arc::ptr_eq(mine, theirs) => {
                self.bytes += other.bytes;
                other.bytes = 0;
            }
            (None, _) => {
                self.memory = other.memory.take();
                self.bytes = other.bytes;
                other.bytes = 0;
            }
            _ => panic!("a charge absorbs only charges on its own account"),
        }
    }
}

impl std::fmt::Debug for Charge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Charge({} bytes)", self.bytes)
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        if let Some(memory) = &self.memory {
            memory.release(self.bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_work_leaves_the_reserve_and_nothing_passes_the_limit() {
        let memory = Memory::new("daemonMemoryBytes", 100, 20);
        let first = memory.admit(60).unwrap();
        let refused = memory.admit(30).err().unwrap();
        assert_eq!(refused.kind(), Some(ErrorKind::Limit));
        let details = refused.data.unwrap().details.unwrap();
        assert_eq!(serde_json::Value::Object(details), json!({"resource": "daemonMemoryBytes", "limit": 100}));
        let mut traffic = memory.charge(30, Kind::Traffic).expect("the reserve serves running traffic");
        assert!(!traffic.grow(11, Kind::Traffic), "never past the limit");
        assert_eq!(traffic.grow_up_to(50, Kind::Traffic), 10);
        assert_eq!(memory.used(), 100);
        traffic.shrink(40);
        drop(first);
        assert_eq!(memory.used(), 0, "dropping releases");
        assert!(memory.admit(80).is_ok());
    }

    #[test]
    fn resize_absorb_and_the_default_reserve() {
        let memory = Memory::new("x", 50, 0);
        let mut charge = memory.empty();
        assert!(charge.resize(30, Kind::Admit));
        assert!(!charge.resize(60, Kind::Admit));
        assert!(charge.resize(10, Kind::Admit));
        charge.absorb(memory.admit(5).unwrap());
        assert_eq!((charge.bytes(), memory.used()), (15, 15));
        let mut none = Charge::none();
        none.absorb(charge);
        assert_eq!(memory.used(), 15);
        drop(none);
        assert_eq!(memory.used(), 0);

        let limits = scryne_protocol::Limits::default();
        let daemon = Memory::daemon(&limits);
        assert_eq!(daemon.available(Kind::Traffic), 536_870_912);
        assert_eq!(daemon.available(Kind::Admit), 536_870_912 - 8_388_608, "one connection queue is kept");
        let low = scryne_protocol::Limits { daemon_memory_bytes: 800_000, ..limits };
        assert_eq!(Memory::daemon(&low).available(Kind::Admit), 700_000, "at most an eighth");
    }
}
