//! What `scryned` and `scry` share on the command line (spec 011 R3.5,
//! R8): who they say they are, and how they report a refusal.

use std::path::PathBuf;

use scryne_client::{Identity, refusal_message};
use scryne_protocol::{ClientInfo, PROTOCOL, Refuse, Role};
use scryne_transport::Route;
use uuid::Uuid;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn build() -> &'static str {
    option_env!("SCRYNE_BUILD").unwrap_or("dev")
}

/// A command-line client named `name`.
pub fn identity(name: &str) -> Identity {
    Identity::new(ClientInfo { name: name.into(), version: VERSION.into() }, Uuid::new_v4(), Role::Cli)
}

/// The `scryned` installed beside this executable, else the one on `PATH`.
pub fn sibling_scryned() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("scryned")))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("scryned"))
}

/// A refusal in words, naming the `scryned` the route reaches.
pub fn refusal(identity: &Identity, refuse: &Refuse, route: &Route) -> String {
    let scryned = match route {
        Route::Local => sibling_scryned().display().to_string(),
        Route::Command { scryned, .. } => scryned.clone(),
    };
    refusal_message(&identity.client, PROTOCOL, refuse, &scryned)
}

/// How long a command waits for the daemon.
pub const WAIT: std::time::Duration = std::time::Duration::from_secs(15);
