//! Where a new panel opens: a small Rust file for Source's highlighting.

use std::collections::BTreeMap;

/// What a panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Agent,
    Document,
    Terminal,
}

/// The group each role opens in, with a fallback for the rest.
pub struct Routes {
    destinations: BTreeMap<Role, &'static str>,
    fallback: &'static str,
}

impl Routes {
    pub fn new(fallback: &'static str) -> Self {
        Self { destinations: BTreeMap::new(), fallback }
    }

    /// New panels of `role` open in `group` from now on.
    pub fn send(mut self, role: Role, group: &'static str) -> Self {
        self.destinations.insert(role, group);
        self
    }

    pub fn route(&self, role: Role) -> &'static str {
        self.destinations.get(&role).copied().unwrap_or(self.fallback)
    }
}

fn main() {
    let routes = Routes::new("documents").send(Role::Agent, "agents").send(Role::Terminal, "terminals");
    for role in [Role::Agent, Role::Document, Role::Terminal] {
        println!("{role:?} opens in {}", routes.route(role));
    }
}
