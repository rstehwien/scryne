//! Protocol versions and their compatibility levels (spec 011 R3.2, R3.4).

use std::fmt;

use serde::{Deserialize, Serialize};

/// A protocol version. A binary's own version, and its patch number, never
/// take part in compatibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProtocolVersion {
    pub major: u16,
    pub minor: u16,
}

/// The protocol this crate speaks.
pub const PROTOCOL: ProtocolVersion = ProtocolVersion::new(0, 1);

impl ProtocolVersion {
    pub const fn new(major: u16, minor: u16) -> Self {
        Self { major, minor }
    }

    /// The major, or `0.<minor>` while the major is 0.
    pub fn level(self) -> Level {
        match self.major {
            0 => Level::Development(self.minor),
            major => Level::Major(major),
        }
    }
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// Versions of one level work together; a daemon speaks exactly one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Level {
    /// `0.<minor>`: every minor breaks.
    Development(u16),
    /// A major from 1 up: minors only add.
    Major(u16),
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Development(minor) => write!(f, "0.{minor}"),
            Self::Major(major) => write!(f, "{major}"),
        }
    }
}

impl Level {
    /// The local socket's file name: `scryned-p0.8.sock`, `scryned-p1.sock`.
    pub fn socket_name(self) -> String {
        format!("scryned-p{self}.sock")
    }

    /// The level a socket file name carries, `None` for any other name.
    pub fn from_socket_name(name: &str) -> Option<Self> {
        let level = name.strip_prefix("scryned-p")?.strip_suffix(".sock")?;
        let parsed = match level.split_once('.') {
            Some(("0", minor)) => Self::Development(minor.parse().ok()?),
            Some(_) => return None,
            None => match level.parse().ok()? {
                0 => return None,
                major => Self::Major(major),
            },
        };
        // Only the canonical spelling: `p08.sock` or `p0.08.sock` is not ours.
        (parsed.to_string() == level).then_some(parsed)
    }
}

/// Which side must update when levels differ: the one with the lower version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Update {
    Client,
    Daemon,
}

/// The protocol a client and daemon use, or which of them must update.
pub fn negotiate(client: ProtocolVersion, daemon: ProtocolVersion) -> Result<ProtocolVersion, Update> {
    if client.level() != daemon.level() {
        return Err(if client < daemon { Update::Client } else { Update::Daemon });
    }
    Ok(client.min(daemon))
}

/// The capabilities both sides offer, in the client's order.
pub fn agree_capabilities(client: &[String], daemon: &[String]) -> Vec<String> {
    client.iter().filter(|capability| daemon.contains(capability)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn v(major: u16, minor: u16) -> ProtocolVersion {
        ProtocolVersion::new(major, minor)
    }

    #[test]
    fn first_version_is_0_1() {
        assert_eq!(PROTOCOL, v(0, 1));
        assert_eq!(PROTOCOL.level().socket_name(), "scryned-p0.1.sock");
    }

    #[test]
    fn development_minors_match_exactly() {
        assert_eq!(negotiate(v(0, 8), v(0, 8)), Ok(v(0, 8)));
        // 0.x minor + 1, either side ahead.
        assert_eq!(negotiate(v(0, 8), v(0, 9)), Err(Update::Client));
        assert_eq!(negotiate(v(0, 9), v(0, 8)), Err(Update::Daemon));
    }

    #[test]
    fn a_new_major_refuses() {
        assert_eq!(negotiate(v(1, 4), v(2, 0)), Err(Update::Client));
        assert_eq!(negotiate(v(2, 0), v(1, 4)), Err(Update::Daemon));
        assert_eq!(negotiate(v(0, 9), v(1, 0)), Err(Update::Client));
    }

    #[test]
    fn public_minors_agree_on_the_lower() {
        assert_eq!(negotiate(v(1, 2), v(1, 3)), Ok(v(1, 2)));
        assert_eq!(negotiate(v(1, 3), v(1, 2)), Ok(v(1, 2)));
    }

    #[test]
    fn socket_names_carry_the_level() {
        assert_eq!(v(0, 8).level().socket_name(), "scryned-p0.8.sock");
        assert_eq!(v(1, 5).level().socket_name(), "scryned-p1.sock");
        assert_eq!(Level::from_socket_name("scryned-p0.8.sock"), Some(Level::Development(8)));
        assert_eq!(Level::from_socket_name("scryned-p12.sock"), Some(Level::Major(12)));
        for other in [
            "scryned-p0.sock",
            "scryned-p1.2.sock",
            "scryned-p08.sock",
            "scryned-p0.08.sock",
            "scryned.sock",
            "x-p1.sock",
        ] {
            assert_eq!(Level::from_socket_name(other), None, "{other}");
        }
    }

    #[test]
    fn capabilities_are_the_intersection() {
        let client = ["a".to_string(), "b".into(), "c".into()];
        let daemon = ["c".to_string(), "a".into(), "z".into()];
        assert_eq!(agree_capabilities(&client, &daemon), ["a", "c"]);
    }
}
