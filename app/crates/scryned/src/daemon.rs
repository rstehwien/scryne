//! Starting a daemon: the writer lock, workspace identity, TLS identity,
//! credential store, operation journal, listeners and endpoint descriptor.

use std::fs::{File, OpenOptions};
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use scryne_protocol::descriptor::Descriptor;
use scryne_protocol::types::{Id, Time, VERSION};
use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use crate::credentials::Store;
use crate::journal::{Bounds, Journal};
use crate::ops::{Clock, Operations};
use crate::paths::Paths;
use crate::server::reload::{Certified, PairStamp};
use crate::server::{self, Shared, new_id};
use crate::settings::Settings;
use crate::{platform, tls};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workspace {
    workspace_id: Id,
}

/// The workspace this state directory belongs to, made at first start.
pub fn workspace_id(state: &Path) -> io::Result<Id> {
    let path = state.join("workspace.json");
    match platform::read_private(&path) {
        Ok(bytes) => serde_json::from_slice::<Workspace>(&bytes)
            .map(|workspace| workspace.workspace_id)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let workspace = Workspace { workspace_id: new_id() };
            platform::write_private(&path, &serde_json::to_vec(&workspace).expect("workspace serializes"))?;
            Ok(workspace.workspace_id)
        }
        Err(error) => Err(error),
    }
}

/// The file a daemon leaves in its state directory, naming its
/// incarnation, once it is sure to exit: when it retires, and when a stop
/// has succeeded. The daemon that next takes the writer lock removes it.
const LEAVING: &str = "scryned.leaving";

/// Marks the daemon `incarnation` as leaving, so that a replacement waits
/// for the writer lock instead of refusing.
pub(crate) fn mark_leaving(state: &Path, incarnation: &Id) -> io::Result<()> {
    platform::write_private(&state.join(LEAVING), incarnation.as_str().as_bytes())
}

/// The refusal of a daemon whose workspace another daemon serves, so that
/// `scryned serve` can exit with its own status.
#[derive(Debug)]
pub struct AnotherServes;

impl std::fmt::Display for AnotherServes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("another scryned already serves this workspace")
    }
}

impl std::error::Error for AnotherServes {}

impl AnotherServes {
    /// Whether `error` is this refusal.
    pub fn is(error: &io::Error) -> bool {
        error.get_ref().is_some_and(|inner| inner.is::<Self>())
    }
}

/// The lock only one daemon per workspace holds. A child this process is
/// starting shares the lock's open file until its `exec` closes it, so a
/// refusal is retried for a moment before it means another daemon. A
/// daemon that holds it while it leaves is waited for, however long it
/// takes: a retiring one exits once its sessions have ended, a stopped one
/// once its connections have closed.
async fn writer_lock(state: &Path) -> io::Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(state.join("scryned.lock"))?;
    let leaving = state.join(LEAVING);
    let moment = tokio::time::Instant::now() + Duration::from_secs(1);
    let mut waited = false;
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) if tokio::time::Instant::now() < moment => {}
            Err(std::fs::TryLockError::WouldBlock) if leaving.exists() => {
                if !waited {
                    crate::log!("waiting for the leaving scryned to exit");
                    waited = true;
                }
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, AnotherServes));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The lock's last holder has exited, so the leaving it marked is over.
    match std::fs::remove_file(&leaving) {
        Ok(()) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(file),
        Err(error) => Err(error),
    }
}

/// A started daemon. Dropping it stops its listeners.
pub struct Running {
    pub shared: Arc<Shared>,
    pub descriptor: Option<Descriptor>,
    pub addresses: Vec<SocketAddr>,
    tasks: Vec<JoinHandle<()>>,
    _lock: File,
}

impl Drop for Running {
    /// Stops listening and ends every live session: a daemon that is gone
    /// leaves no terminal behind.
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        self.shared.terminals.end_all();
    }
}

/// The WSS URL of a listener address.
pub fn url(address: SocketAddr) -> String {
    format!("wss://{address}/rpc")
}

/// The host and port a descriptor URL names.
pub fn url_address(url: &str) -> Option<SocketAddr> {
    url.strip_prefix("wss://")?.strip_suffix(scryne_protocol::PATH)?.parse().ok()
}

fn host(address: &str) -> String {
    let host = address.rsplit_once(':').map_or(address, |(host, _)| host);
    host.trim_start_matches('[').trim_end_matches(']').to_string()
}

/// Starts serving with the settings in `paths.settings`, or the defaults
/// when there is no file. A file that is refused stops the start, its error
/// naming the file, line and column.
pub async fn start_from_file(paths: &Paths, clock: Clock) -> io::Result<Running> {
    let settings = Settings::load(&paths.settings)?;
    start(paths, settings, clock).await
}

/// Starts serving: everything a daemon needs before it answers.
pub async fn start(paths: &Paths, settings: Settings, clock: Clock) -> io::Result<Running> {
    platform::private_dir(&paths.state)?;
    platform::private_dir(&paths.runtime)?;
    let lock = writer_lock(&paths.state).await?;
    let workspace_id = workspace_id(&paths.state)?;
    let now_ms = clock();
    let now = Time::from_unix_millis(now_ms);
    let limits = settings.limits.clone();
    let credentials = Store::open(&paths.state, usize::try_from(limits.credentials).unwrap_or(usize::MAX))?;
    let bounds = Bounds {
        retention_ms: u64::from(limits.operation_retention_ms),
        active: usize::try_from(limits.active_operations).unwrap_or(usize::MAX),
        records: usize::try_from(limits.operation_records).unwrap_or(usize::MAX),
    };
    let journal = Journal::open(&paths.state.join("operations"), bounds, now_ms)?;
    // A test's daemon takes a folder of the test's for its Trash.
    let disk: Arc<dyn platform::Disk> = match &paths.test_trash {
        Some(dir) => {
            crate::log!("the Trash is the test folder {} (SCRYNED_TEST_TRASH_DIR)", dir.display());
            Arc::new(platform::FolderTrash { dir: dir.clone() })
        }
        None => Arc::new(platform::NativeDisk),
    };
    // A test's daemon records what it would open and opens nothing.
    let opener: Arc<dyn crate::opener::Opener> = match &paths.test_opener {
        Some(file) => {
            crate::log!("host.open is recorded in {} and opens nothing (SCRYNED_TEST_OPENER)", file.display());
            if paths.test_no_desktop {
                crate::log!("host.open reports no desktop session (SCRYNED_TEST_NO_DESKTOP)");
            }
            Arc::new(crate::opener::Recorder { file: file.clone(), desktop: !paths.test_no_desktop })
        }
        None => Arc::new(crate::opener::NativeOpener),
    };
    // A test's daemon may claim another protocol version.
    let version = match paths.test_version {
        Some(version) => {
            crate::log!("speaking protocol {version} (SCRYNED_TEST_PROTOCOL_VERSION)");
            version
        }
        None => VERSION,
    };
    if !paths.test_hide_tools.is_empty() {
        crate::log!("file.preview treats {} as missing (SCRYNED_TEST_HIDE_TOOLS)", paths.test_hide_tools.join(", "));
    }
    if let Some(version) = &paths.test_program_version {
        crate::log!("giving daemonVersion {version} (SCRYNED_TEST_VERSION)");
    }
    let shared = Shared::with_adapters(
        workspace_id.clone(),
        limits,
        settings.allowed_origins.clone(),
        credentials,
        Operations::new(journal, clock),
        crate::workspace::Workspace::open(workspace_id.clone(), &paths.state, &settings)?,
        server::Adapters {
            spawner: Arc::new(platform::NativeTerminals),
            disk,
            version,
            daemon_version: paths.program_version().to_string(),
            own_path: std::env::var_os("PATH"),
            opener,
            home: crate::names::home(),
            hidden_tools: paths.test_hide_tools.clone(),
        },
    );
    // A test's daemon records each file.read.
    if let Some(file) = &paths.test_reads {
        crate::log!("file.read is recorded in {} (SCRYNED_TEST_READS)", file.display());
        shared.read_log.set(file.clone()).expect("set once, at start");
    }
    // A settings.jsonc left beside a missing settings.toml is named.
    if let Some(error) = crate::settings::leftover(&paths.settings) {
        crate::log!("{}", error.message);
        shared.workspace.refuse(error);
    }
    // Once the environment is captured, once per start: detection waits
    // for the login shell off the async threads.
    server::reload::detect(&shared);
    let mut names = vec!["localhost".to_string(), "127.0.0.1".to_string(), "::1".to_string()];
    names.extend(settings.listeners.iter().map(|listener| host(&listener.address)));
    names.sort();
    names.dedup();
    let generated = tls::generated(&paths.state, &names, &now)?;
    let mut tasks = vec![tokio::spawn(server::watch_credentials(Arc::clone(&shared)))];
    let mut addresses = Vec::new();
    let mut descriptor = None;
    let mut certified = Vec::new();
    let mut bound_at = Vec::new();
    for listener in &settings.listeners {
        bound_at.push(None);
        // Taken before the files are read: a change from here on is a reload.
        let seen = listener.certificate.as_ref().map(|(certificate, key)| PairStamp::of(certificate, key));
        let identity = match &listener.certificate {
            None => None,
            Some((certificate, key)) => match tls::from_files(certificate, key) {
                Ok(identity) => Some(identity),
                Err(error) => {
                    crate::log!("listener {}: {error}; not started", listener.address);
                    continue;
                }
            },
        };
        let identity = identity.as_ref().unwrap_or(&generated);
        let bound = match server::bind(&listener.address).await {
            Ok(bound) => bound,
            Err(error) => {
                crate::log!("listener {}: {error}; not started", listener.address);
                continue;
            }
        };
        let address = bound.local_addr()?;
        if descriptor.is_none() && address.ip().is_loopback() {
            descriptor = Some(Descriptor {
                workspace_id: shared.workspace_id.clone(),
                incarnation: shared.incarnation.clone(),
                version: shared.version,
                url: url(address),
                spki_sha256: identity.pin(),
            });
        }
        addresses.push(address);
        if let Some(last) = bound_at.last_mut() {
            *last = Some(address);
        }
        let acceptor = Arc::new(Mutex::new(TlsAcceptor::from(identity.server_config()?)));
        if let Some(((certificate, key), seen)) = listener.certificate.as_ref().zip(seen) {
            certified.push(Certified {
                address: listener.address.clone(),
                certificate: certificate.clone(),
                key: key.clone(),
                acceptor: Arc::clone(&acceptor),
                seen: Mutex::new(seen),
            });
        }
        tasks.push(tokio::spawn(server::accept(Arc::clone(&shared), bound, acceptor)));
    }
    if addresses.is_empty() {
        return Err(io::Error::new(io::ErrorKind::AddrNotAvailable, "no listener started"));
    }
    // A file that pins a listener to the port it bound is not a change.
    shared.workspace.set_bound(bound_at);
    // A change to the file from here on is a reload.
    let _ = shared.settings_file.set(server::reload::SettingsFile::new(paths.settings.clone(), certified));
    if let Some(descriptor) = &descriptor {
        platform::write_private(&paths.descriptor(), &serde_json::to_vec(descriptor).expect("descriptors serialize"))?;
    }
    tasks.push(tokio::spawn(server::watch_settings(Arc::clone(&shared))));
    tasks.push(crate::terminals::sweep(&shared));
    tasks.push(crate::git::start(&shared));
    Ok(Running { shared, descriptor, addresses, tasks, _lock: lock })
}

/// How long an exiting daemon waits for its sessions' programs to end.
const ENDING: Duration = Duration::from_secs(5);

/// Serves until SIGINT or SIGTERM, a confirmed `daemon.stop`, or a
/// retirement that drained; then removes the descriptor. A stop or a
/// retirement first lets connections take their last replies.
pub async fn serve(paths: &Paths) -> io::Result<()> {
    let running = start_from_file(paths, crate::ops::system_clock()).await?;
    for address in &running.addresses {
        crate::log!("serving {}", url(*address));
    }
    let requested = tokio::select! {
        () = shutdown() => false,
        _ = running.shared.exited() => true,
    };
    if requested {
        let by = tokio::time::Instant::now() + server::connection::CLOSING + Duration::from_secs(1);
        while running.shared.connection_count() > 0 && tokio::time::Instant::now() < by {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    if let Some(descriptor) = &running.descriptor
        && read_descriptor(paths).is_ok_and(|current| current.incarnation == descriptor.incarnation)
    {
        let _ = std::fs::remove_file(paths.descriptor());
    }
    running.shared.terminals.ended(ENDING).await;
    crate::log!("stopped");
    Ok(())
}

#[cfg(unix)]
async fn shutdown() {
    let mut terminate =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM can be watched");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}

#[cfg(not(unix))]
async fn shutdown() {
    let _ = tokio::signal::ctrl_c().await;
}

/// The protected descriptor, checked like all daemon state.
pub fn read_descriptor(paths: &Paths) -> io::Result<Descriptor> {
    let bytes = platform::read_private(&paths.descriptor())?;
    serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// The descriptor, when a daemon is listening at its URL. A stale one names
/// a port nobody or somebody else answers; only the pin tells them apart,
/// and clients check it before sending a token.
pub fn answering(paths: &Paths) -> Option<Descriptor> {
    let descriptor = read_descriptor(paths).ok()?;
    let address = url_address(&descriptor.url)?;
    TcpStream::connect_timeout(&address, Duration::from_secs(1)).ok()?;
    Some(descriptor)
}
