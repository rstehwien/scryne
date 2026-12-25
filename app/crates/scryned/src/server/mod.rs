//! The WSS listener: TLS, the upgrade checks (path, subprotocol, Origin,
//! connection and authentication limits), and the state every connection
//! shares.

pub mod bucket;
pub mod connection;
pub mod dispatch;
pub mod pump;
pub mod reload;
pub mod streams;

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use scryne_protocol::limits::Limits;
use scryne_protocol::rpc::{Close, CloseCode};
use scryne_protocol::types::{Id, Time, VERSION, Version};
use scryne_protocol::{PATH, SUBPROTOCOL};
use tokio::net::TcpListener;
use tokio::sync::{Semaphore, mpsc};
use tokio::time::Instant;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::server::{Callback, ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::credentials::Store;
use crate::files::Files;
use crate::memory::Memory;
use crate::ops::Operations;
use crate::platform::{Disk, NativeDisk, NativeTerminals, Terminals as Spawner};
use crate::state::{Hub, Outlet};
use crate::terminals::Terminals;
use crate::workspace::Workspace;
use bucket::Bucket;

/// How long TLS and the upgrade may take.
pub const HANDSHAKE: Duration = Duration::from_secs(10);

/// The wait after a socket could not be accepted.
const ACCEPT_RETRY: Duration = Duration::from_millis(100);

/// The platform adapters a daemon runs with.
pub struct Adapters {
    pub spawner: Arc<dyn Spawner>,
    pub disk: Arc<dyn Disk>,
    /// The protocol version the daemon speaks: [`VERSION`], or another a
    /// test daemon claims (`SCRYNED_TEST_PROTOCOL_VERSION`).
    pub version: Version,
    /// The program version `connection.initialize` gives as
    /// `daemonVersion`: this build's, or another a test daemon claims
    /// (`SCRYNED_TEST_VERSION`).
    pub daemon_version: String,
    /// The daemon's own `PATH`, where Git is looked for last: this
    /// process's, or another a test gives.
    pub own_path: Option<std::ffi::OsString>,
    /// Carries out `host.open`: the host's own opener, or a test's
    /// recorder (`SCRYNED_TEST_OPENER`).
    pub opener: Arc<dyn crate::opener::Opener>,
    /// The daemon user's home, which a leading `~` in `host.listFolders`
    /// names: [`crate::names::home`], or a test's folder.
    pub home: Option<std::path::PathBuf>,
    /// Tool names `file.preview` treats as missing: none, or those a test
    /// names (`SCRYNED_TEST_HIDE_TOOLS`).
    pub hidden_tools: Vec<String>,
}

/// What a connection task is told from outside.
#[derive(Debug)]
pub enum Command {
    Close(Close),
    /// Stop reading requests, send the replies already in flight, then
    /// close: for the connection whose own request caused the close.
    CloseAfterReplies(Close),
    /// An event's text, counted in the connection's queue and charged to
    /// daemon memory until written.
    Event(String, crate::memory::Charge),
    /// Bytes were queued on the connection's streams.
    Wake,
}

struct Registered {
    credential_id: Id,
    commands: mpsc::UnboundedSender<Command>,
    /// Where the connection's events go.
    outlet: Outlet,
}

/// The daemon state every connection shares.
pub struct Shared {
    pub workspace_id: Id,
    /// The one protocol version this daemon speaks.
    pub version: Version,
    /// This program's version, as `daemonVersion`.
    pub daemon_version: String,
    pub incarnation: Id,
    pub limits: Limits,
    pub allowed_origins: Vec<String>,
    pub credentials: Mutex<Store>,
    pub ops: Operations,
    pub state: Hub,
    pub workspace: Workspace,
    pub terminals: Terminals,
    pub files: Files,
    pub git: crate::git::Git,
    pub search: crate::search::Search,
    /// `file.preview`'s tools and cache.
    pub previews: crate::previews::Previews,
    pub opener: Arc<dyn crate::opener::Opener>,
    /// The daemon user's home (`Adapters::home`).
    pub home: Option<std::path::PathBuf>,
    /// Streams open across every connection, for `streamsGlobal`.
    pub streams: Arc<AtomicUsize>,
    /// The `daemonMemoryBytes` account.
    pub memory: Arc<Memory>,
    /// The `checkpointBytesGlobal` account.
    pub checkpoints: Arc<Memory>,
    pub draining: AtomicBool,
    /// The settings file a started daemon watches and saves; unset for a
    /// daemon built without one.
    pub settings_file: OnceLock<reload::SettingsFile>,
    /// For tests only: the file each `file.read` is recorded in, as a JSON
    /// line, when a test daemon names one (`SCRYNED_TEST_READS`); unset
    /// otherwise.
    pub read_log: OnceLock<std::path::PathBuf>,
    /// Set once, when a stop or a finished retirement ends the daemon: why.
    exit: tokio::sync::watch::Sender<Option<&'static str>>,
    registry: Mutex<HashMap<Id, Registered>>,
    connections: AtomicUsize,
    unauthenticated: AtomicUsize,
    requests: AtomicUsize,
    auth: Mutex<HashMap<IpAddr, Bucket>>,
}

/// Sixteen random bytes from the OS.
pub fn random16() -> [u8; 16] {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("the OS random source works");
    bytes
}

pub fn random32() -> [u8; 32] {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("the OS random source works");
    bytes
}

pub fn new_id() -> Id {
    Id::from_random(random16())
}

/// A counter slot, released when dropped.
pub struct Slot<'a>(&'a AtomicUsize);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn take(counter: &AtomicUsize, limit: u32) -> bool {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let mut current = counter.load(Ordering::SeqCst);
    while current < limit {
        match counter.compare_exchange(current, current + 1, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return true,
            Err(now) => current = now,
        }
    }
    false
}

impl Shared {
    /// The daemon changed the entry at `path` itself: repositories holding
    /// it are observed again soon, and the name indexes of roots holding it
    /// are dropped.
    pub fn touched(&self, path: &std::path::Path) {
        self.git.touched(path);
        self.search.touched(&self.workspace, path);
    }

    pub fn new(
        workspace_id: Id,
        limits: Limits,
        allowed_origins: Vec<String>,
        credentials: Store,
        ops: Operations,
        workspace: Workspace,
    ) -> Arc<Self> {
        Self::with_spawner(
            workspace_id,
            limits,
            allowed_origins,
            credentials,
            ops,
            workspace,
            Arc::new(NativeTerminals),
        )
    }

    /// As [`Self::new`], starting terminals with `spawner`: tests use a fake
    /// terminal. Exited sessions with a kept final screen are attachable
    /// again; this must run inside the runtime. `host.open` reaches no
    /// desktop: its opener records into the state directory and reports no
    /// desktop session.
    pub fn with_spawner(
        workspace_id: Id,
        limits: Limits,
        allowed_origins: Vec<String>,
        credentials: Store,
        ops: Operations,
        workspace: Workspace,
        spawner: Arc<dyn Spawner>,
    ) -> Arc<Self> {
        let adapters = Adapters {
            spawner,
            disk: Arc::new(NativeDisk),
            version: VERSION,
            daemon_version: env!("CARGO_PKG_VERSION").to_string(),
            own_path: std::env::var_os("PATH"),
            opener: Arc::new(crate::opener::Recorder {
                file: workspace.state_dir().join("opener.jsonl"),
                desktop: false,
            }),
            home: crate::names::home(),
            hidden_tools: Vec::new(),
        };
        Self::with_adapters(workspace_id, limits, allowed_origins, credentials, ops, workspace, adapters)
    }

    /// As [`Self::with_spawner`], with files through `adapters.disk`: tests
    /// inject failures and races at its boundaries.
    pub fn with_adapters(
        workspace_id: Id,
        limits: Limits,
        allowed_origins: Vec<String>,
        credentials: Store,
        ops: Operations,
        workspace: Workspace,
        adapters: Adapters,
    ) -> Arc<Self> {
        let Adapters { spawner, disk, version, daemon_version, own_path, opener, home, hidden_tools } = adapters;
        let incarnation = new_id();
        let files = Files::new(disk, incarnation.clone(), limits.clone(), &workspace.state_dir(), &ops);
        let memory = Memory::daemon(&limits);
        let state = Hub::new(incarnation.clone(), limits.clone(), workspace.initial_rows(), Arc::clone(&memory));
        let terminals = Terminals::new(spawner, workspace.state_dir().join("terminals"));
        let previews_dir = workspace.state_dir().join("previews").join(workspace_id.as_str());
        let previews = crate::previews::Previews::new(previews_dir, hidden_tools, own_path.clone());
        let git = crate::git::Git::new(&limits, own_path);
        let shared = Arc::new(Self {
            workspace_id,
            version,
            daemon_version,
            incarnation,
            state,
            workspace,
            terminals,
            files,
            git,
            search: crate::search::Search::default(),
            previews,
            opener,
            home,
            streams: Arc::new(AtomicUsize::new(0)),
            checkpoints: Memory::checkpoints(&limits),
            memory,
            limits,
            allowed_origins,
            credentials: Mutex::new(credentials),
            ops,
            draining: AtomicBool::new(false),
            settings_file: OnceLock::new(),
            read_log: OnceLock::new(),
            exit: tokio::sync::watch::Sender::new(None),
            registry: Mutex::new(HashMap::new()),
            connections: AtomicUsize::new(0),
            unauthenticated: AtomicUsize::new(0),
            requests: AtomicUsize::new(0),
            auth: Mutex::new(HashMap::new()),
        });
        crate::terminals::restore(&shared);
        shared
    }

    /// Ends the daemon: connections close once their replies are out, and
    /// [`Self::exited`] returns.
    pub fn exit(&self, reason: &'static str) {
        self.exit.send_if_modified(|exit| {
            if exit.is_some() {
                return false;
            }
            *exit = Some(reason);
            true
        });
    }

    /// Waits until the daemon is told to exit; why.
    pub async fn exited(&self) -> &'static str {
        let mut exit = self.exit.subscribe();
        let reason = exit.wait_for(Option::is_some).await.map(|reason| *reason);
        reason.ok().flatten().unwrap_or("stopped")
    }

    pub(crate) fn exiting(&self) -> tokio::sync::watch::Receiver<Option<&'static str>> {
        self.exit.subscribe()
    }

    /// Authenticated and unauthenticated connections open now.
    pub fn connection_count(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    pub fn now(&self) -> Time {
        Time::from_unix_millis(self.ops.now_ms())
    }

    /// A request slot under `requestsGlobal`.
    pub fn request_slot(&self) -> Option<Slot<'_>> {
        // Built only once taken: a refused slot must not be dropped, or
        // its release would free a slot it never held.
        if take(&self.requests, self.limits.requests_global) { Some(Slot(&self.requests)) } else { None }
    }

    /// Takes a connection and an unauthenticated slot, or neither.
    fn admit_connection(&self) -> bool {
        if !take(&self.connections, self.limits.connections) {
            return false;
        }
        if !take(&self.unauthenticated, self.limits.unauthenticated_connections) {
            self.connections.fetch_sub(1, Ordering::SeqCst);
            return false;
        }
        true
    }

    /// Whether `peer` may try to authenticate now; each try uses a token.
    pub fn auth_attempt(&self, peer: Option<IpAddr>) -> bool {
        let Some(peer) = peer else { return true };
        let now = Instant::now();
        let limit = self.limits.auth_attempts_per_minute;
        let mut buckets = self.auth.lock().expect("auth lock");
        buckets.entry(peer).or_insert_with(|| Bucket::new(limit, 60_000, limit.min(10), now)).take(now)
    }

    fn auth_ready(&self, peer: Option<IpAddr>) -> bool {
        let Some(peer) = peer else { return true };
        let now = Instant::now();
        self.auth.lock().expect("auth lock").get_mut(&peer).is_none_or(|bucket| bucket.ready(now))
    }

    /// Whole seconds until `peer` may try to authenticate again.
    fn auth_retry_after(&self, peer: Option<IpAddr>) -> u64 {
        let wait = peer.and_then(|peer| self.auth.lock().expect("auth lock").get(&peer).map(Bucket::wait_ms));
        wait.unwrap_or(1000).div_ceil(1000).clamp(1, 60)
    }

    pub(crate) fn register(
        &self,
        connection_id: &Id,
        credential_id: &Id,
        commands: mpsc::UnboundedSender<Command>,
        outlet: Outlet,
    ) {
        let registered = Registered { credential_id: credential_id.clone(), commands, outlet };
        let commands = registered.commands.clone();
        self.registry.lock().expect("registry lock").insert(connection_id.clone(), registered);
        // A revocation between the sign-in and this found no connection to
        // close; one from here on finds it.
        if self.credentials.lock().expect("credentials lock").is_revoked(credential_id) {
            let _ = commands.send(Command::Close(Close::new(CloseCode::Policy, "The token was revoked")));
        }
    }

    /// Whether a connection is signed in and not yet closed.
    pub(crate) fn registered(&self, connection_id: &Id) -> bool {
        self.registry.lock().expect("registry lock").contains_key(connection_id)
    }

    /// Sends an event to every ready connection.
    pub fn announce(&self, method: &str, params: &impl serde::Serialize) {
        let text = crate::state::event(method, params);
        for registered in self.registry.lock().expect("registry lock").values() {
            registered.outlet.force(text.clone());
        }
    }

    pub(crate) fn unregister(&self, connection_id: &Id) {
        self.registry.lock().expect("registry lock").remove(connection_id);
    }

    /// Closes every connection authenticated by a revoked token. The
    /// connection `revoking`, whose request revoked it, first gets its
    /// reply.
    pub fn close_revoked(&self, revoking: Option<&Id>) {
        let credentials = self.credentials.lock().expect("credentials lock");
        for (connection_id, registered) in self.registry.lock().expect("registry lock").iter() {
            if credentials.is_revoked(&registered.credential_id) {
                let close = Close::new(CloseCode::Policy, "The token was revoked");
                let command = if revoking == Some(connection_id) {
                    Command::CloseAfterReplies(close)
                } else {
                    Command::Close(close)
                };
                let _ = registered.commands.send(command);
            }
        }
    }

    /// Checks the upgrade request: path, subprotocol, Origin and limits.
    /// On success the connection holds a connection and an unauthenticated
    /// slot.
    pub fn check_upgrade(&self, request: &Request, peer: Option<IpAddr>) -> Result<(), (StatusCode, &'static str)> {
        if request.uri().path() != PATH {
            return Err((StatusCode::NOT_FOUND, "no such endpoint"));
        }
        let offered = request
            .headers()
            .get_all("sec-websocket-protocol")
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .any(|name| name.trim() == SUBPROTOCOL);
        if !offered {
            return Err((StatusCode::BAD_REQUEST, "the scryne.rpc subprotocol is required"));
        }
        // An absent Origin is a native client; it gets no authority from
        // that, only the chance to present a token.
        if let Some(origin) = request.headers().get("origin") {
            let allowed = origin.to_str().is_ok_and(|origin| self.allowed_origins.iter().any(|o| o == origin));
            if !allowed {
                return Err((StatusCode::FORBIDDEN, "origin not allowed"));
            }
        }
        if !self.admit_connection() {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "too many connections"));
        }
        if !self.auth_ready(peer) {
            self.release_unauthenticated();
            self.release_connection();
            return Err((StatusCode::TOO_MANY_REQUESTS, "too many authentication attempts"));
        }
        Ok(())
    }

    pub(crate) fn release_unauthenticated(&self) {
        self.unauthenticated.fetch_sub(1, Ordering::SeqCst);
    }

    pub(crate) fn release_connection(&self) {
        self.connections.fetch_sub(1, Ordering::SeqCst);
    }

    /// The WebSocket limits: tungstenite refuses anything larger than the
    /// largest legal message; the connection checks the exact bounds.
    pub fn websocket_config(&self) -> WebSocketConfig {
        let text = usize::try_from(self.limits.text_message_bytes).expect("a u32 fits usize");
        let binary = usize::try_from(self.limits.binary_payload_bytes).expect("a u32 fits usize") + 16;
        let most = text.max(binary);
        WebSocketConfig::default().max_message_size(Some(most + 1)).max_frame_size(Some(most + 1))
    }
}

/// Serves one TCP listener until the task is dropped, each connection with
/// the acceptor current when it arrives. At most `limits.connections` are
/// between arriving and upgraded, which the connection limits do not count
/// yet; more wait to be accepted until one is through or times out.
pub async fn accept(shared: Arc<Shared>, listener: TcpListener, tls: reload::Acceptor) {
    let most = usize::try_from(shared.limits.connections).unwrap_or(Semaphore::MAX_PERMITS);
    let handshakes = Arc::new(Semaphore::new(most.clamp(1, Semaphore::MAX_PERMITS)));
    loop {
        let permit = Arc::clone(&handshakes).acquire_owned().await.expect("the semaphore is never closed");
        let (tcp, address) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                // Out of file descriptors, say: the next try would fail too.
                crate::log!("accepting a connection: {error}");
                tokio::time::sleep(ACCEPT_RETRY).await;
                continue;
            }
        };
        let _ = tcp.set_nodelay(true);
        let tls: TlsAcceptor = tls.lock().expect("acceptor lock").clone();
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            let Ok(Ok(stream)) = tokio::time::timeout(HANDSHAKE, tls.accept(tcp)).await else { return };
            let peer = Some(address.ip());
            let Some(ws) = handshake(&shared, stream, peer).await else { return };
            drop(permit);
            connection::run(shared, ws, peer).await;
        });
    }
}

/// The upgrade checks, as tungstenite's handshake callback.
struct Upgrade {
    shared: Arc<Shared>,
    peer: Option<IpAddr>,
    admitted: Arc<AtomicBool>,
}

impl Callback for Upgrade {
    fn on_request(self, request: &Request, mut response: Response) -> Result<Response, ErrorResponse> {
        match self.shared.check_upgrade(request, self.peer) {
            Ok(()) => {
                self.admitted.store(true, Ordering::SeqCst);
                response.headers_mut().insert("sec-websocket-protocol", HeaderValue::from_static(SUBPROTOCOL));
                Ok(response)
            }
            Err((status, reason)) => {
                let mut refusal = ErrorResponse::new(Some(reason.to_string()));
                *refusal.status_mut() = status;
                if status == StatusCode::TOO_MANY_REQUESTS {
                    let seconds = self.shared.auth_retry_after(self.peer);
                    refusal.headers_mut().insert("retry-after", HeaderValue::from(seconds));
                }
                Err(refusal)
            }
        }
    }
}

/// Upgrades an accepted stream; the connection then holds its slots.
async fn handshake<S>(shared: &Arc<Shared>, stream: S, peer: Option<IpAddr>) -> Option<WebSocketStream<S>>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let admitted = Arc::new(AtomicBool::new(false));
    let callback = Upgrade { shared: Arc::clone(shared), peer, admitted: Arc::clone(&admitted) };
    let config = shared.websocket_config();
    let upgraded = tokio::time::timeout(
        HANDSHAKE,
        tokio_tungstenite::accept_hdr_async_with_config(stream, callback, Some(config)),
    )
    .await;
    if let Ok(Ok(ws)) = upgraded {
        return Some(ws);
    }
    if admitted.load(Ordering::SeqCst) {
        shared.release_unauthenticated();
        shared.release_connection();
    }
    None
}

/// Upgrades an accepted stream and runs the connection.
pub async fn upgrade<S>(shared: Arc<Shared>, stream: S, address: Option<SocketAddr>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let peer = address.map(|address| address.ip());
    if let Some(ws) = handshake(&shared, stream, peer).await {
        connection::run(shared, ws, peer).await;
    }
}

/// Watches the credential store: a change another writer made is loaded
/// within a second, and connections of revoked tokens close.
pub async fn watch_credentials(shared: Arc<Shared>) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let changed = shared.credentials.lock().expect("credentials lock").poll();
        match changed {
            Ok(true) => shared.close_revoked(None),
            Ok(false) => {}
            Err(error) => crate::log!("reloading credentials: {error}"),
        }
    }
}

/// Watches the settings file: a change is read within a second or two,
/// then applied or reported, and `event.settingsChanged` follows.
pub async fn watch_settings(shared: Arc<Shared>) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        reload::check(&shared);
    }
}

/// Binds a listener address such as `127.0.0.1:0`.
pub async fn bind(address: &str) -> io::Result<TcpListener> {
    TcpListener::bind(address).await
}

#[cfg(test)]
mod tests {
    use scryne_protocol::methods::CredentialSource;

    use super::*;
    use crate::journal::{Bounds, Journal};
    use crate::settings::Settings;

    /// A revocation can land after a sign-in was accepted and before its
    /// connection is registered, where it finds nothing to close.
    #[test]
    fn a_connection_whose_token_was_revoked_as_it_signed_in_is_closed() {
        let dir = std::env::temp_dir().join(format!("scryned-register-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = Store::open(&dir, 8).unwrap();
        let ids = ["c1", "c2"].map(|name| Id::new(name).unwrap());
        for id in &ids {
            let now = Time::from_unix_millis(0);
            store.issue(id.clone(), "test", CredentialSource::Cli, now, [7; 32]).unwrap();
        }
        let bounds = Bounds { retention_ms: 1000, active: 4, records: 4 };
        let ops = Operations::new(Journal::open(&dir, bounds, 0).unwrap(), Arc::new(|| 0));
        let workspace = Id::new("w1").unwrap();
        let settings = Settings::default();
        let opened = Workspace::open(workspace.clone(), &dir, &settings).unwrap();
        let shared = Shared::new(workspace, Limits::default(), Vec::new(), store, ops, opened);

        shared.credentials.lock().unwrap().revoke(&ids[0]).unwrap().unwrap();
        shared.close_revoked(None);
        let closed = ids.map(|id| {
            let (commands, mut sent) = mpsc::unbounded_channel();
            let outlet = Outlet::new(commands.clone(), Arc::default(), 1 << 20);
            shared.register(&new_id(), &id, commands, outlet);
            matches!(sent.try_recv(), Ok(Command::Close(_)))
        });
        assert_eq!(closed, [true, false], "only the revoked token's connection closes");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
