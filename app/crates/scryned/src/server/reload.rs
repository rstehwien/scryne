//! The daemon's settings file at run time: watched and reloaded within
//! seconds of a change, read by `daemon.settingsFile` and written by
//! `daemon.saveSettings`. A file is parsed and validated whole before any of
//! it applies; a refused one changes nothing but the reported error. Either
//! way `event.settingsChanged` follows.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use scryne_protocol::events::SettingsChanged;
use scryne_protocol::methods::{SaveSettings, SettingsError, SettingsFile as FileResult, SettingsSaved};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Id, Operation, Revision};
use serde_json::{Value, json};
use tokio_rustls::TlsAcceptor;

use super::Shared;
use crate::ops::Failure;
use crate::platform::{self, Stamp};
use crate::settings::{EXAMPLE, Settings};

/// A listener's TLS acceptor, replaced when its certificate files are read
/// again.
pub type Acceptor = Arc<Mutex<TlsAcceptor>>;

/// A running listener that serves its own certificate and key files.
pub struct Certified {
    pub address: String,
    pub certificate: PathBuf,
    pub key: PathBuf,
    pub acceptor: Acceptor,
    /// The files as last read, or as last tried.
    pub seen: Mutex<PairStamp>,
}

/// What a listener's certificate and key files look like now, `None` for
/// one that cannot be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairStamp {
    certificate: Option<Stamp>,
    key: Option<Stamp>,
}

impl PairStamp {
    pub fn of(certificate: &Path, key: &Path) -> Self {
        let stamp = |path: &Path| platform::stamp(&File::open(path).ok()?).ok();
        Self { certificate: stamp(certificate), key: stamp(key) }
    }
}

/// The file as last read: its stamp and its bytes' digest, `None` when it
/// was missing.
#[derive(Default)]
struct Seen {
    stamp: Option<Stamp>,
    digest: Option<Digest>,
}

/// The settings file a started daemon watches and saves.
pub struct SettingsFile {
    path: PathBuf,
    certified: Vec<Certified>,
    /// Held through a reload or a save, so they never interleave.
    seen: Mutex<Seen>,
}

/// The file's stamp and bytes, read through one handle; `None` when it is
/// missing.
fn read(path: &Path) -> io::Result<Option<(Stamp, Vec<u8>)>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let stamp = platform::stamp(&file)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some((stamp, bytes)))
}

/// A file revision: the digest of its bytes.
fn revision(bytes: &[u8]) -> Revision {
    Id::new(format!("sf{}", Digest::of(bytes).hex())).expect("hex is an Id")
}

fn unsupported() -> RpcError {
    RpcError::app(ErrorKind::Unsupported, "This daemon was started without a settings file")
}

fn io_error(doing: &str, error: &io::Error) -> RpcError {
    RpcError::app(ErrorKind::Io, format!("{doing} the settings file: {error}"))
}

/// The -32602 error of invalid settings text, its details the
/// [`SettingsError`].
pub fn invalid(error: &SettingsError) -> RpcError {
    RpcError::app(ErrorKind::Invalid, format!("The settings are invalid: {error}"))
        .with_details(serde_json::to_value(error).expect("errors serialize"))
}

/// Writes `bytes` over the file atomically: a staged file renamed into
/// place, beside the target a link names. With `replace` false, only where
/// nothing is.
fn write(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    let target = if replace { platform::resolve(path)? } else { path.to_path_buf() };
    let dir = target.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no parent folder"))?;
    std::fs::create_dir_all(dir)?;
    let staged = if replace {
        platform::stage(dir, &mut &bytes[..], Some(&std::fs::metadata(&target)?))?
    } else {
        // Its `[env]` may hold secrets.
        platform::stage_private(dir, &mut &bytes[..])?
    };
    let published =
        if replace { platform::publish_replace(&staged, &target) } else { platform::publish_create(&staged, &target) };
    if published.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    published
}

impl SettingsFile {
    /// The file at `path`, as it is now: a later change to it is a reload.
    pub fn new(path: PathBuf, certified: Vec<Certified>) -> Self {
        let seen = match read(&path) {
            Ok(Some((stamp, bytes))) => Seen { stamp: Some(stamp), digest: Some(Digest::of(&bytes)) },
            Ok(None) => Seen::default(),
            Err(error) => {
                crate::log!("reading {}: {error}", path.display());
                Seen::default()
            }
        };
        Self { path, certified, seen: Mutex::new(seen) }
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().expect("settings file lock")
    }

    /// Reads each listener's certificate and key files again when they
    /// changed, as a renewal changes them. A pair that fails, such as a new
    /// certificate whose key is not there yet, keeps what was served until
    /// the files change again.
    fn reload_certificates(&self) {
        for listener in &self.certified {
            let mut seen = listener.seen.lock().expect("certificate stamps lock");
            // Taken before the read: a change during it is seen next time.
            let now = PairStamp::of(&listener.certificate, &listener.key);
            if *seen == now {
                continue;
            }
            *seen = now;
            let acceptor = crate::tls::from_files(&listener.certificate, &listener.key)
                .and_then(|identity| identity.server_config())
                .map(TlsAcceptor::from);
            match acceptor {
                Ok(acceptor) => {
                    *listener.acceptor.lock().expect("acceptor lock") = acceptor;
                    crate::log!("listener {}: serves its changed certificate files", listener.address);
                }
                Err(error) => crate::log!("listener {}: {error}; keeps its certificate", listener.address),
            }
        }
    }
}

/// Detects launch profiles once the launch environment is captured, off
/// the async threads: a login shell may be slow.
pub fn detect(shared: &Arc<Shared>) {
    let shared = Arc::clone(shared);
    tokio::task::spawn_blocking(move || {
        let clock = Arc::clone(&shared);
        if let Err(error) = shared.workspace.detect(&shared.state, || clock.ops.now_ms()) {
            crate::log!("detecting launch profiles: {error}");
        }
    });
}

/// Resolves Git again, off the async threads. Another program than the
/// replaced resolution found is announced once it is known.
fn resolve_git(shared: &Arc<Shared>) {
    let replaced = shared.git.renew();
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        if crate::git::changed(&shared, replaced).await {
            announce(&shared);
        }
    });
}

/// Applies valid settings: the workspace's settings, a new capture of the
/// launch environment when it changed, detection and Git's resolution
/// again. Listener certificates have their own watch in [`check`].
fn apply(shared: &Arc<Shared>, settings: &Settings) {
    match shared.workspace.apply(&shared.state, settings, shared.ops.now_ms()) {
        // A changed environment is captured as detection asks for it.
        Ok(_) => {
            detect(shared);
            resolve_git(shared);
        }
        Err(error) => {
            crate::log!("applying settings: {error}");
            shared.workspace.refuse(SettingsError { message: error.message, line: 1, column: 1 });
        }
    }
}

/// Tells every connection the settings changed.
fn announce(shared: &Shared) {
    let revision = shared.workspace.settings(shared.git.known()).revision;
    shared.announce("event.settingsChanged", &SettingsChanged { revision });
}

/// One poll: listener certificate files that changed are read again, and a
/// settings file whose stamp and bytes changed is parsed whole, then
/// applied, or refused with its line and column. A missing file is the
/// defaults.
pub fn check(shared: &Arc<Shared>) {
    let Some(file) = shared.settings_file.get() else { return };
    file.reload_certificates();
    let mut seen = file.seen();
    let (stamp, bytes) = match read(&file.path) {
        Ok(Some((stamp, bytes))) => (Some(stamp), bytes),
        Ok(None) => (None, Vec::new()),
        Err(error) => {
            crate::log!("reading {}: {error}", file.path.display());
            return;
        }
    };
    if stamp.is_some() && stamp == seen.stamp {
        return;
    }
    let missing = stamp.is_none();
    let digest = stamp.is_some().then(|| Digest::of(&bytes));
    let changed = digest != seen.digest;
    *seen = Seen { stamp, digest };
    if !changed {
        return;
    }
    match Settings::parse_bytes(&bytes) {
        Ok(settings) => {
            apply(shared, &settings);
            crate::log!("settings reloaded from {}", file.path.display());
            // A missing file is the defaults, unless an old one is left.
            if missing && let Some(error) = crate::settings::leftover(&file.path) {
                crate::log!("{}", error.message);
                shared.workspace.refuse(error);
            }
        }
        Err(error) => {
            crate::log!(
                "{}:{}:{}: {}; the running settings stay",
                file.path.display(),
                error.line,
                error.column,
                error.message
            );
            shared.workspace.refuse(error);
        }
    }
    drop(seen);
    announce(shared);
}

/// `daemon.settingsFile`.
pub fn contents(shared: &Shared) -> Result<Value, RpcError> {
    let file = shared.settings_file.get().ok_or_else(unsupported)?;
    let result = match read(&file.path).map_err(|error| io_error("Reading", &error))? {
        Some((_, bytes)) => FileResult {
            path: file.path.display().to_string(),
            text: String::from_utf8_lossy(&bytes).into_owned(),
            revision: Some(revision(&bytes)),
        },
        None => FileResult { path: file.path.display().to_string(), text: EXAMPLE.to_string(), revision: None },
    };
    Ok(serde_json::to_value(result).expect("results serialize"))
}

/// What `daemon.saveSettings` checks before admission: a daemon with a
/// settings file, and text it takes.
pub fn admissible(shared: &Shared, params: &SaveSettings) -> Result<(), RpcError> {
    shared.settings_file.get().ok_or_else(unsupported)?;
    Settings::parse(&params.text).map(|_| ()).map_err(|error| invalid(&error))
}

/// `daemon.saveSettings`, admitted: the revision compared and the text
/// written and applied while no reload runs.
pub fn save(shared: &Arc<Shared>, operation: Operation, params: &SaveSettings) -> Operation {
    let done = shared.ops.run_now(operation, |_| {
        let file = shared.settings_file.get().ok_or_else(unsupported)?;
        let settings = Settings::parse(&params.text).map_err(|error| invalid(&error))?;
        let mut seen = file.seen();
        let current = read(&file.path).map_err(|error| io_error("Reading", &error))?;
        let current_revision = current.as_ref().map(|(_, bytes)| revision(bytes));
        let conflict = |revision: Option<Revision>| {
            Failure::Error(
                RpcError::app(ErrorKind::Conflict, "The settings file changed")
                    .with_details(json!({"revision": revision})),
            )
        };
        if current_revision != params.expected_revision {
            return Err(conflict(current_revision));
        }
        let bytes = params.text.as_bytes();
        match write(&file.path, bytes, current.is_some()) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let now = read(&file.path).ok().flatten();
                return Err(conflict(now.map(|(_, bytes)| revision(&bytes))));
            }
            Err(error) => return Err(Failure::Error(io_error("Writing", &error))),
        }
        // What was written is what the watcher has seen.
        let stamp = read(&file.path).ok().flatten().map(|(stamp, _)| stamp);
        *seen = Seen { stamp, digest: Some(Digest::of(bytes)) };
        apply(shared, &settings);
        drop(seen);
        crate::log!("settings saved to {}", file.path.display());
        Ok(serde_json::to_value(SettingsSaved { revision: revision(bytes) }).expect("results serialize"))
    });
    if done.state == scryne_protocol::types::OperationState::Succeeded {
        announce(shared);
    }
    done
}
