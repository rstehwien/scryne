//! Connections to several daemons at once, keyed by workspace identity.
//! Each keeps its own state, backoff and requests; nothing crosses between
//! workspaces.

use std::collections::BTreeMap;

use scryne_protocol::types::Id;

use crate::backoff::Backoff;
use crate::connection::{Config, Connection, Output};

/// One daemon: its connection, reconnect delays, and when to try again.
pub struct Daemon {
    pub connection: Connection,
    pub backoff: Backoff,
    /// When the host should reconnect, after a retryable loss.
    pub retry_at: Option<u64>,
    /// Set after a loss that reconnecting cannot fix.
    pub needs_attention: bool,
}

#[derive(Default)]
pub struct Pool {
    daemons: BTreeMap<Id, Daemon>,
}

impl Pool {
    /// Adds a daemon, or replaces the configuration of one already held.
    pub fn add(&mut self, config: Config) -> &mut Daemon {
        let workspace = config.workspace_id.clone();
        let daemon = Daemon {
            connection: Connection::new(config),
            backoff: Backoff::default(),
            retry_at: None,
            needs_attention: false,
        };
        self.daemons.insert(workspace.clone(), daemon);
        self.daemons.get_mut(&workspace).expect("just inserted")
    }

    pub fn remove(&mut self, workspace: &Id) -> Option<Daemon> {
        self.daemons.remove(workspace)
    }

    pub fn get(&mut self, workspace: &Id) -> Option<&mut Daemon> {
        self.daemons.get_mut(workspace)
    }

    pub fn workspaces(&self) -> impl Iterator<Item = &Id> {
        self.daemons.keys()
    }

    /// The next output of one daemon, with backoff bookkeeping applied.
    /// `random` feeds reconnect jitter.
    pub fn poll(&mut self, workspace: &Id, now: u64, random: u32) -> Option<Output> {
        let daemon = self.daemons.get_mut(workspace)?;
        let output = daemon.connection.poll()?;
        match &output {
            Output::Ready(_) => {
                daemon.backoff.ready(now);
                daemon.retry_at = None;
                daemon.needs_attention = false;
            }
            Output::Lost(lost) if lost.retryable() => {
                daemon.retry_at = Some(now + daemon.backoff.failed(now, random));
            }
            Output::Lost(_) => {
                daemon.retry_at = None;
                daemon.needs_attention = true;
            }
            _ => {}
        }
        Some(output)
    }

    /// The earliest time any daemon needs a tick or a reconnect.
    pub fn next_wake(&self) -> Option<u64> {
        self.daemons
            .values()
            .filter_map(|daemon| match (daemon.connection.next_wake(), daemon.retry_at) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            })
            .min()
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::methods::{ClientInfo, ClientKind, ClientProfile};

    use super::*;
    use crate::connection::Lost;

    fn config(workspace: &str) -> Config {
        Config {
            workspace_id: Id::new(workspace).unwrap(),
            client: ClientInfo {
                installation_id: Id::new("inst").unwrap(),
                instance_id: Id::new("run").unwrap(),
                name: "test".into(),
                version: "0".into(),
                kind: ClientKind::Cli,
                profile: ClientProfile::Light,
            },
            secret: "s".into(),
            required_capabilities: Vec::new(),
            optional_capabilities: Vec::new(),
        }
    }

    #[test]
    fn daemons_stay_separate_and_losses_schedule_their_own_retry() {
        let mut pool = Pool::default();
        pool.add(config("w1"));
        pool.add(config("w2"));
        let (w1, w2) = (Id::new("w1").unwrap(), Id::new("w2").unwrap());
        pool.get(&w1).unwrap().connection.connect(0);
        pool.get(&w2).unwrap().connection.connect(0);
        pool.get(&w1).unwrap().connection.closed(Some(1006));
        assert!(matches!(pool.poll(&w1, 100, 0), Some(Output::Lost(Lost::Closed(Some(1006))))));
        assert_eq!(pool.get(&w1).unwrap().retry_at, Some(600));
        assert_eq!(pool.get(&w2).unwrap().retry_at, None);
        assert!(pool.poll(&w2, 100, 0).is_none(), "w2 is untouched");
        assert_eq!(pool.next_wake(), Some(600));
        assert_eq!(pool.workspaces().count(), 2);
    }
}
