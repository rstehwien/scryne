//! The commands. Output is line-oriented; the exit status says success (0),
//! failure with no effect (1), usage (2) or unknown outcome (3), and an
//! unknown outcome prints its operation ID.

use std::io::{self, BufRead, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use scryne_client::connection::{Config, descriptor_version};
use scryne_client::pending::{Pending, PendingStore, Verdict, may_have_run, reconcile};
use scryne_protocol::descriptor::Descriptor;
use scryne_protocol::methods::{
    Accepted, Acknowledged, CancelResult, ClientInfo, ClientKind, ClientProfile, CredentialRow, OperationResult,
    Settings,
};
use scryne_protocol::types::{Disposition, Id, Operation, OperationState, Page, VERSION, Version};
use scryned::paths::Paths;
use scryned::{daemon, launch};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::dirs::ClientDirs;
use crate::native::{Endpoint, Session, describe};
use crate::profiles::{PendingFile, Profile, Profiles, Route, Trust, valid_name};
use crate::secrets::Secrets;
use crate::{native, route, secrets};

/// How a command ended.
#[derive(Debug)]
pub enum Error {
    /// Nothing changed.
    Failed(String),
    Usage(String),
    /// A mutation may or may not have run.
    Unknown {
        operation_id: Id,
        message: String,
    },
}

impl Error {
    pub fn exit(&self) -> ExitCode {
        match self {
            Self::Failed(message) => {
                eprintln!("scry: {message}");
                ExitCode::from(1)
            }
            Self::Usage(message) => {
                eprintln!("scry: {message}");
                ExitCode::from(2)
            }
            Self::Unknown { operation_id, message } => {
                eprintln!("scry: {message}; outcome unknown, look it up with `scry op get {}`", operation_id.as_str());
                println!("{}", operation_id.as_str());
                ExitCode::from(3)
            }
        }
    }
}

/// The message, as the TUI tells it; an unknown outcome names its operation.
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(message) | Self::Usage(message) => f.write_str(message),
            Self::Unknown { operation_id, message } => {
                write!(f, "{message}; the outcome is unknown (operation {})", operation_id.as_str())
            }
        }
    }
}

pub(crate) fn failed(error: impl std::fmt::Display) -> Error {
    Error::Failed(error.to_string())
}

pub type Result<T> = std::result::Result<T, Error>;

/// What every command works with.
pub struct Context {
    pub client: ClientDirs,
    pub daemon: Paths,
    /// `--connection`, or the current profile.
    pub profile: Option<String>,
}

impl Context {
    pub fn from_env(profile: Option<String>) -> Result<Self> {
        Ok(Self {
            client: ClientDirs::from_env().map_err(failed)?,
            daemon: Paths::from_env().map_err(failed)?,
            profile,
        })
    }

    fn profiles(&self) -> Result<Profiles> {
        Profiles::load(&self.client.config).map_err(|error| failed(format!("profiles: {error}")))
    }

    fn profile_name(&self, profiles: &Profiles) -> Result<String> {
        self.profile
            .clone()
            .or_else(|| profiles.current.clone())
            .ok_or_else(|| Error::Failed("no profile; run `scry login` first".into()))
    }
}

pub(crate) fn wall_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

fn decode<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| failed(format!("an unreadable reply: {error}")))
}

/// The daemon binary: `SCRYNED_BIN`, or `scryned` beside this program.
pub(crate) fn scryned_exe() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("SCRYNED_BIN").filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    let exe = std::env::current_exe().map_err(failed)?;
    Ok(exe.with_file_name(format!("scryned{}", std::env::consts::EXE_SUFFIX)))
}

/// The local daemon's descriptor, starting the daemon when none answers.
/// A descriptor that exists but fails the protection checks fails closed: it
/// neither connects nor starts a daemon. A daemon of another protocol
/// version is refused with both versions.
pub(crate) fn local(paths: &Paths, start: bool) -> Result<Descriptor> {
    local_daemon(paths, start)?.map_err(|server| Error::Failed(native::incompatible(VERSION, server)))
}

/// [`local`], with a daemon of another protocol version given as the
/// version it speaks rather than as an error's text.
pub(crate) fn local_daemon(paths: &Paths, start: bool) -> Result<std::result::Result<Descriptor, Version>> {
    local_started(paths, start).map(|(found, _)| found)
}

/// [`local_daemon`], and whether this call started the daemon: `false`
/// when one already answered, even one another `scry` started meanwhile.
pub(crate) fn local_started(paths: &Paths, start: bool) -> Result<(std::result::Result<Descriptor, Version>, bool)> {
    match daemon::read_descriptor(paths) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            // Another protocol's shape, such as 0.2's `versions`, still says
            // which version it is.
            if let Some(server) = declared_version(paths).filter(|server| !server.compatible(VERSION)) {
                return Ok((Err(server), false));
            }
            return Err(failed(format!("the daemon's descriptor is not trusted: {error}")));
        }
        _ => {}
    }
    let checked = |descriptor: Descriptor| {
        if descriptor.version.compatible(VERSION) { Ok(descriptor) } else { Err(descriptor.version) }
    };
    if let Some(descriptor) = daemon::answering(paths) {
        return Ok((checked(descriptor), false));
    }
    if !start {
        return Err(Error::Failed("no local daemon is running".into()));
    }
    let exe = scryned_exe()?;
    let started = launch::start(&paths.dirs(), &exe, &|| daemon::answering(paths).is_some())
        .map_err(|error| failed(format!("cannot start {}: {error}", exe.display())))?;
    let descriptor =
        daemon::read_descriptor(paths).map_err(|error| failed(format!("the daemon's descriptor: {error}")))?;
    Ok((checked(descriptor), matches!(started, launch::Started::Started)))
}

/// The protocol version the local descriptor declares, read before its
/// other fields.
fn declared_version(paths: &Paths) -> Option<Version> {
    let bytes = scryned::platform::read_private(&paths.descriptor()).ok()?;
    descriptor_version(&serde_json::from_slice(&bytes).ok()?)
}

pub(crate) fn config(profiles: &mut Profiles, workspace_id: Id, secret: String) -> Config {
    let installation_id = profiles.installation_id.get_or_insert_with(scryned::server::new_id).clone();
    Config {
        workspace_id,
        client: ClientInfo {
            installation_id,
            instance_id: scryned::server::new_id(),
            name: "scry".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            kind: ClientKind::Cli,
            profile: ClientProfile::Light,
        },
        secret,
    }
}

/// A ready session on a profile, with earlier pending operations settled.
pub struct Connected {
    pub session: Session,
    pub workspace_id: Id,
    pub(crate) pending: PendingFile,
    /// Where an unresolved save's submitted bytes are kept for the user.
    saves: PathBuf,
    /// The daemon shares this machine's files: the local route.
    pub(crate) local: bool,
}

/// A path as the daemon reads it. The local daemon shares this machine's
/// files, so a relative path is made absolute here. A remote daemon's path is
/// sent as typed, in that host's syntax, and must be absolute there.
pub(crate) fn native_path(local: bool, path: &str) -> Result<PathBuf> {
    if local {
        return std::path::absolute(path).map_err(|error| Error::Usage(error.to_string()));
    }
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && b"/\\".contains(&bytes[2]);
    if !(path.starts_with('/') || path.starts_with('\\') || drive) {
        return Err(Error::Usage(format!("{path} is relative; give a remote daemon absolute paths")));
    }
    Ok(PathBuf::from(path))
}

/// A session on the context's profile, starting a local daemon if needed.
pub async fn connect_to(context: &Context) -> Result<Connected> {
    connect(context, true).await
}

/// Where a profile's daemon is and whom to trust. The local route reads
/// the descriptor each time and checks its workspace before anything is
/// sent; remote routes check theirs at initialize, after TLS.
fn endpoint(context: &Context, name: &str, profile: &Profile, start: bool) -> Result<Endpoint> {
    if profile.route != Route::Local {
        return route::endpoint(&profile.route, profile.trust.as_ref(), start, false);
    }
    let descriptor = local(&context.daemon, start)?;
    if descriptor.workspace_id != profile.workspace_id {
        return Err(failed(format!(
            "the local daemon serves workspace {}, not {} of profile {name}; nothing was sent",
            descriptor.workspace_id.as_str(),
            profile.workspace_id.as_str()
        )));
    }
    Ok(Endpoint::pinned(&descriptor.url, descriptor.spki_sha256))
}

async fn connect(context: &Context, start: bool) -> Result<Connected> {
    let mut profiles = context.profiles()?;
    let name = context.profile_name(&profiles)?;
    let profile = profiles.profiles.get(&name).cloned().ok_or_else(|| failed(format!("no profile named {name}")))?;
    let endpoint = endpoint(context, &name, &profile, start)?;
    let secret = secrets::open(&context.client.state)
        .get(&name)
        .map_err(|error| failed(format!("the credential store: {error}")))?
        .ok_or_else(|| failed(format!("no token stored for {name}; run `scry login {name}`")))?;
    let installation = profiles.installation_id.is_none();
    let config = config(&mut profiles, profile.workspace_id.clone(), secret);
    if installation {
        let id = profiles.installation_id.clone();
        Profiles::update(&context.client.config, |stored| {
            if stored.installation_id.is_none() {
                stored.installation_id = id;
            }
        })
        .map_err(failed)?;
    }
    let session = Session::open(&endpoint, config).await.map_err(failed)?;
    let mut connected = Connected {
        session,
        workspace_id: profile.workspace_id,
        pending: PendingFile::new(&context.client.state),
        saves: context.client.state.join("saves"),
        local: profile.route == Route::Local,
    };
    settle(&mut connected).await;
    Ok(connected)
}

/// Looks up each earlier pending operation before anything else; never
/// replays one.
async fn settle(connected: &mut Connected) {
    let Ok(records) = connected.pending.list(&connected.workspace_id) else { return };
    let retention = u64::from(connected.session.initialized().limits.operation_retention_ms);
    for record in records {
        let reply = connected.session.call("operation.get", json!({"operationId": record.operation_id})).await;
        let Ok(Ok(value)) = reply else { return };
        let Ok(OperationResult { operation }) = serde_json::from_value(value) else { return };
        let id = record.operation_id.as_str();
        let note = match reconcile(&record, operation, wall_ms(), retention) {
            Verdict::Running(_) => continue,
            Verdict::Done(operation) => {
                format!("{} {id} ({}) ended {}", "earlier operation", record.method, summary(&operation))
            }
            Verdict::Resend => {
                format!("earlier operation {id} ({}) never reached the daemon; it did not run", record.method)
            }
            Verdict::Unknown => format!("earlier operation {id} ({}): outcome unknown", record.method),
        };
        eprintln!("scry: {note}");
        keep_submitted(connected, &record);
        let _ = connected.pending.remove(&connected.workspace_id, &record.operation_id);
    }
}

/// An earlier save whose bytes may not be on disk: they are kept in a
/// file for the user, never saved again by themselves.
fn keep_submitted(connected: &Connected, record: &Pending) {
    let Some(bytes) = scryne_client::files::submitted(record) else { return };
    let path = connected.saves.join(format!("{}.submitted", record.operation_id.as_str()));
    let kept =
        scryned::platform::private_dir(&connected.saves).and_then(|()| scryned::platform::write_private(&path, &bytes));
    match kept {
        Ok(()) => eprintln!("scry: its submitted bytes are kept at {}", path.display()),
        Err(error) => eprintln!("scry: its submitted bytes could not be kept: {error}"),
    }
}

fn state_name(state: OperationState) -> &'static str {
    match state {
        OperationState::Accepted => "accepted",
        OperationState::Running => "running",
        OperationState::Succeeded => "succeeded",
        OperationState::Failed => "failed",
        OperationState::Cancelled => "cancelled",
        OperationState::Unknown => "unknown",
    }
}

fn disposition_name(disposition: Disposition) -> &'static str {
    match disposition {
        Disposition::None => "none",
        Disposition::Committed => "committed",
        Disposition::Partial => "partial",
        Disposition::Unknown => "unknown",
    }
}

fn summary(operation: &Operation) -> String {
    let line = format!("{} (effect: {})", state_name(operation.state), disposition_name(operation.disposition));
    match &operation.error {
        Some(error) => format!("{line}: {}", error.message),
        None => line,
    }
}

impl Connected {
    /// A path as this daemon reads it.
    pub(crate) fn native_path(&self, path: &str) -> Result<PathBuf> {
        native_path(self.local, path)
    }

    /// A query; any failure means nothing changed.
    pub async fn query<T: DeserializeOwned>(&mut self, method: &str, params: Value) -> Result<T> {
        ask(&mut self.session, method, params).await
    }

    /// A mutation, recorded as pending until its outcome is known.
    pub async fn mutate(&mut self, method: &str, params: Value) -> Result<Operation> {
        self.mutate_within(method, params, 10_000).await
    }

    /// A mutation or job with its own deadline.
    pub async fn mutate_within(&mut self, method: &str, mut params: Value, deadline_ms: u32) -> Result<Operation> {
        let operation_id = scryned::server::new_id();
        params["operationId"] = json!(operation_id);
        params["deadlineMs"] = json!(deadline_ms);
        let Value::Object(object) = params.clone() else { unreachable!("params are an object") };
        let record = Pending {
            workspace_id: self.workspace_id.clone(),
            operation_id: operation_id.clone(),
            method: method.to_string(),
            params: object,
            sent_ms: wall_ms(),
        };
        if let Err(error) = self.pending.put(&record) {
            eprintln!("scry: cannot record the pending operation ({error}); its outcome will not survive a restart");
        }
        let reply = self.session.call(method, params).await;
        let forget = |pending: &mut PendingFile| {
            let _ = pending.remove(&record.workspace_id, &record.operation_id);
        };
        let operation = match reply {
            Err(lost) => return Err(Error::Unknown { operation_id, message: describe(&lost) }),
            Ok(Err(error)) if may_have_run(&error) => {
                return Err(Error::Unknown { operation_id, message: error.message });
            }
            Ok(Err(error)) => {
                forget(&mut self.pending);
                return Err(Error::Failed(error.message));
            }
            Ok(Ok(value)) => decode::<Accepted>(value)?.operation,
        };
        if !operation.state.is_terminal() {
            return Err(Error::Unknown { operation_id, message: format!("{method} is still running") });
        }
        forget(&mut self.pending);
        match (operation.state, operation.disposition) {
            (OperationState::Succeeded, _) => Ok(operation),
            (OperationState::Unknown, _) | (_, Disposition::Unknown) => {
                Err(Error::Unknown { operation_id, message: summary(&operation) })
            }
            _ => Err(Error::Failed(summary(&operation))),
        }
    }
}

/// A query on a session; any failure means nothing changed.
pub(crate) async fn ask<T: DeserializeOwned>(session: &mut Session, method: &str, params: Value) -> Result<T> {
    match session.call(method, params).await {
        Ok(Ok(value)) => decode(value),
        Ok(Err(error)) => Err(Error::Failed(error.message)),
        Err(lost) => Err(Error::Failed(describe(&lost))),
    }
}

fn read_secret() -> Result<String> {
    let secret = if io::stdin().is_terminal() {
        rpassword::prompt_password("token secret: ").map_err(failed)?
    } else {
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line).map_err(failed)?;
        line
    };
    // Windows PowerShell starts text it pipes to a program with a UTF-8
    // byte-order mark when the console uses UTF-8; a secret never has one.
    let secret = secret.trim_start_matches('\u{feff}').trim().to_string();
    if secret.is_empty() {
        return Err(Error::Usage("no secret given".into()));
    }
    Ok(secret)
}

/// The route `scry login` names; none is the local daemon.
#[derive(Default)]
pub struct Login {
    pub ssh: Option<String>,
    pub podman: Option<String>,
    pub docker: Option<String>,
    pub url: Option<String>,
    pub workspace: Option<String>,
    pub pin: Option<String>,
    pub ca: Option<PathBuf>,
    pub user: Option<String>,
    pub published: Option<String>,
    pub remote_scry: Option<String>,
    pub label: Option<String>,
}

impl Login {
    /// The route, and the profile name it gives by default.
    fn route(&self) -> Result<(Route, String)> {
        let usage = |message: &str| Err(Error::Usage(message.into()));
        let container =
            self.podman.as_ref().map(|name| (true, name)).or(self.docker.as_ref().map(|name| (false, name)));
        let remote = self.ssh.is_some() || container.is_some();
        if (self.user.is_some() || self.published.is_some()) && container.is_none() {
            return usage("--user and --published name a container's; give --podman or --docker");
        }
        if (self.remote_scry.is_some() || self.label.is_some()) && !remote {
            return usage("--remote-scry and --label are for --ssh, --podman and --docker");
        }
        if (self.workspace.is_some() || self.pin.is_some() || self.ca.is_some()) && self.url.is_none() {
            return usage("--workspace, --pin and --ca are for --url");
        }
        let scry = self.remote_scry.clone().unwrap_or_else(|| "scry".into());
        if let Some(destination) = &self.ssh {
            route::operand("destination", destination)?;
            let name = route::default_name(destination);
            return Ok((Route::Ssh { destination: destination.clone(), scry }, name));
        }
        if let Some((podman, container)) = container {
            route::operand("container", container)?;
            if let Some(user) = &self.user {
                route::operand("user", user)?;
            }
            if let Some(published) = &self.published
                && native::host_port(&format!("wss://{published}{}", scryne_protocol::PATH)).is_none()
            {
                return usage("--published is the container's published WSS port as host:port");
            }
            let route = Route::Container {
                engine: route::engine(podman),
                container: container.clone(),
                user: self.user.clone(),
                scry,
                published: self.published.clone(),
            };
            return Ok((route, route::default_name(container)));
        }
        if let Some(url) = &self.url {
            let Some((host, _)) = native::host_port(url) else {
                return usage("--url is a daemon's wss://host:port/rpc");
            };
            if self.workspace.is_none() {
                return usage("a private WSS profile names the workspace it expects with --workspace");
            }
            return Ok((Route::Wss { url: url.clone() }, route::default_name(&host)));
        }
        Ok((Route::Local, "local".into()))
    }

    /// Whom a private WSS profile trusts: the given pin, the given CA's
    /// certificates, or the operating system's.
    fn trust(&self) -> Result<Trust> {
        trust(self.pin.as_deref(), self.ca.as_deref())
    }
}

/// Whom a private WSS profile trusts: a pin (64 hex digits, `sha256:`
/// before them or not), the certificates of a CA's PEM file, or the
/// operating system's when neither is given.
pub fn trust(pin: Option<&str>, ca: Option<&std::path::Path>) -> Result<Trust> {
    if let Some(pin) = pin {
        let hex = pin.strip_prefix("sha256:").unwrap_or(pin).to_ascii_lowercase();
        let spki_sha256 = scryne_protocol::types::Digest::parse(&hex)
            .ok_or_else(|| Error::Usage(format!("{pin} is not a SHA-256 public-key pin (64 hex digits)")))?;
        if ca.is_some() {
            return Err(Error::Usage("give --pin or --ca, not both".into()));
        }
        return Ok(Trust::Pin { spki_sha256 });
    }
    if let Some(ca) = ca {
        let pem = std::fs::read_to_string(ca).map_err(|error| failed(format!("{}: {error}", ca.display())))?;
        native::pem_roots(&pem).map_err(|error| failed(format!("{}: {error}", ca.display())))?;
        return Ok(Trust::Ca { pem });
    }
    Ok(Trust::System)
}

/// How a login gets its token secret.
#[derive(Clone, PartialEq, Eq)]
pub enum Secret {
    /// Read from the terminal or standard input, as `scry login` does.
    Read,
    /// Given, such as typed into a dialog's masked field.
    Given(String),
    /// Minted on this machine with `scryned token new`, as `scry remote
    /// login` mints on a daemon's host: the local route, asking nothing.
    Mint,
}

/// Never shows the secret itself.
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Read => "Read",
            Self::Given(_) => "Given(…)",
            Self::Mint => "Mint",
        })
    }
}

/// A login to attempt: the route, and for a private WSS route the
/// workspace it expects and whom it trusts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub route: Route,
    pub workspace: Option<Id>,
    pub trust: Option<Trust>,
    /// The label of a token minted for it.
    pub label: String,
    pub secret: Secret,
    /// Inside `scry tui`: the administration channel asks nothing (`ssh`
    /// runs in `BatchMode`) and its standard error goes into a failure's
    /// message instead of the terminal. The session that checks the new
    /// token runs `ssh` in `BatchMode` too.
    pub quiet: bool,
}

/// What a login made, nothing stored yet.
pub struct Signed {
    pub profile: Profile,
    pub secret: String,
    /// The token minted for it, if one was.
    pub minted: Option<Id>,
}

/// A token minted by this machine's `scryned token new`: its credential ID
/// and secret. Its standard error goes into a failure's message.
pub(crate) fn mint(label: &str) -> Result<(Id, String)> {
    let exe = scryned_exe()?;
    let minted = std::process::Command::new(&exe)
        .args(["token", "new", "--label", label])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| failed(format!("cannot run {}: {error}", exe.display())))?;
    let text = String::from_utf8_lossy(&minted.stdout);
    let mut lines = text.lines();
    let (Some(credential), Some(secret), true) = (lines.next(), lines.next(), minted.status.success()) else {
        let why = String::from_utf8_lossy(&minted.stderr);
        let why = why.trim();
        let why = if why.is_empty() { String::new() } else { format!(": {why}") };
        return Err(failed(format!("{} token new failed ({}){why}", exe.display(), minted.status)));
    };
    let credential_id = Id::new(credential).map_err(|_| failed("scryned printed no credential ID"))?;
    Ok((credential_id, secret.to_string()))
}

/// The core of a login: reaches the daemon by the route, gets a token
/// secret, and opens a session with it. It stores nothing and prints
/// nothing; only [`Secret::Read`] asks for anything. The local route starts
/// the daemon when none answers. `fetched` is an SSH or container route's
/// bootstrap already run, as `scry tui` runs one that asks. Quiet, an SSH
/// session that needs an answer keeps the token its bootstrap minted.
pub async fn sign_in(
    daemon: &Paths,
    installation: &Id,
    attempt: Attempt,
    fetched: Option<route::Bootstrap>,
) -> Result<Signed> {
    let Attempt { route, workspace, trust, label, secret, quiet } = attempt;
    let given = |secret: Secret| match secret {
        Secret::Given(secret) if !secret.trim().is_empty() => Ok(secret.trim().to_string()),
        Secret::Given(_) => Err(Error::Usage("no secret given".into())),
        Secret::Read | Secret::Mint => read_secret(),
    };
    let (profile, endpoint, secret, minted) = match &route {
        Route::Local => {
            let paths = daemon.clone();
            let mints = secret == Secret::Mint;
            let label = label.clone();
            let (descriptor, minted) = tokio::task::spawn_blocking(move || {
                let descriptor = local(&paths, true)?;
                let minted = if mints { Some(mint(&label)?) } else { None };
                Ok::<_, Error>((descriptor, minted))
            })
            .await
            .map_err(failed)??;
            let endpoint = Endpoint::pinned(&descriptor.url, descriptor.spki_sha256);
            let profile = Profile { route, workspace_id: descriptor.workspace_id, trust: None };
            match minted {
                Some((credential, secret)) => (profile, endpoint, secret, Some(credential)),
                None => (profile, endpoint, given(secret)?, None),
            }
        }
        Route::Ssh { .. } | Route::Container { .. } => {
            let start = matches!(route, Route::Ssh { .. });
            let asking = if quiet { route::Asking::Never } else { route::Asking::Terminal };
            let bootstrap = if let Some(bootstrap) = fetched {
                bootstrap
            } else {
                route::bootstrap(&route, &label, start, asking).await?
            };
            let trust = Some(Trust::Pin { spki_sha256: bootstrap.descriptor.spki_sha256 });
            // `scry tui`'s check runs `ssh` in `BatchMode`, as its
            // workspaces' connections do: nothing asks over the screen.
            let endpoint = route::endpoint(&route, trust.as_ref(), start, quiet)?;
            let profile = Profile { route, workspace_id: bootstrap.descriptor.workspace_id, trust };
            (profile, endpoint, bootstrap.secret, Some(bootstrap.credential_id))
        }
        Route::Wss { .. } => {
            let workspace = workspace.ok_or_else(|| {
                Error::Usage("a private WSS profile names the workspace it expects with --workspace".into())
            })?;
            let endpoint = route::endpoint(&route, trust.as_ref(), false, false)?;
            (Profile { route, workspace_id: workspace, trust }, endpoint, given(secret)?, None)
        }
    };
    let mut scratch = Profiles { installation_id: Some(installation.clone()), ..Profiles::default() };
    let config = config(&mut scratch, profile.workspace_id.clone(), secret.clone());
    match Session::open(&endpoint, config).await {
        Ok(session) => session.close().await,
        // The login's own `ssh` minted the token moments ago; that the
        // next one needs an answer says nothing about it. It is kept, and
        // the workspace's band says `ssh` needs an answer.
        Err(native::OpenError::Helper { code, said, .. })
            if quiet && matches!(profile.route, Route::Ssh { .. }) && route::asks(code, &said) => {}
        Err(error) => {
            let message = match &minted {
                Some(minted) => format!(
                    "{error}; token {0} was minted but not stored: revoke it on the daemon's host with \
                     `scryned token revoke {0}`",
                    minted.as_str()
                ),
                None => error.to_string(),
            };
            return Err(failed(message));
        }
    }
    Ok(Signed { profile, secret, minted })
}

/// This installation's ID, as stored, or a new one that [`keep`] stores.
pub fn installation(client: &ClientDirs) -> Result<Id> {
    let profiles = Profiles::load(&client.config).map_err(|error| failed(format!("profiles: {error}")))?;
    Ok(profiles.installation_id.unwrap_or_else(scryned::server::new_id))
}

/// Stores a login: its secret, then its profile under `name`, with the
/// installation ID it used when none is stored. It becomes the current
/// profile when `current` is set or none is. Other profiles stored
/// meanwhile are kept.
pub fn keep(client: &ClientDirs, name: &str, signed: &Signed, installation: &Id, current: bool) -> Result<()> {
    secrets::open(&client.state)
        .set(name, &signed.secret)
        .map_err(|error| failed(format!("cannot store the token: {error}")))?;
    Profiles::update(&client.config, |profiles| {
        profiles.installation_id.get_or_insert_with(|| installation.clone());
        profiles.profiles.insert(name.to_string(), signed.profile.clone());
        if current || profiles.current.is_none() {
            profiles.current = Some(name.to_string());
        }
    })
    .map_err(failed)
}

/// Renames a connection profile and its token's key together: the token
/// under the new name first, then the profile, then the old token's entry
/// deleted, so a failure part way leaves the profile usable under one name
/// or the other, and at most an entry no profile names. The current profile follows. Other profiles stored meanwhile are
/// kept.
pub fn rename_profile(config: &Path, secrets: &dyn Secrets, from: &str, to: &str) -> Result<()> {
    if !valid_name(to) {
        return Err(Error::Usage(format!("{to} is not a profile name (letters, digits, `.`, `_`, `-`)")));
    }
    let profiles = Profiles::load(config).map_err(|error| failed(format!("profiles: {error}")))?;
    if profiles.profiles.contains_key(to) {
        return Err(failed(format!("a connection profile named {to} exists already")));
    }
    let secret = secrets.get(from).map_err(|error| failed(format!("cannot read the token: {error}")))?;
    if let Some(secret) = &secret {
        secrets.set(to, secret).map_err(|error| failed(format!("cannot store the token: {error}")))?;
    }
    let moved = Profiles::update(config, |profiles| {
        if profiles.profiles.contains_key(to) {
            return Err(format!("a connection profile named {to} exists already"));
        }
        let profile = profiles.profiles.remove(from).ok_or_else(|| format!("no connection profile named {from}"))?;
        profiles.profiles.insert(to.to_string(), profile);
        if profiles.current.as_deref() == Some(from) {
            profiles.current = Some(to.to_string());
        }
        Ok(())
    });
    match moved {
        Ok(Ok(())) => {}
        Ok(Err(why)) => {
            let _ = secrets.delete(to);
            return Err(failed(why));
        }
        Err(error) => {
            let _ = secrets.delete(to);
            return Err(failed(format!("profiles: {error}")));
        }
    }
    // The profile is renamed; an old entry left behind names no profile.
    if secret.is_some() {
        let _ = secrets.delete(from);
    }
    Ok(())
}

/// Deletes a connection profile, then its token: a failure part way leaves
/// at most a token no profile names. The current profile is cleared when
/// it was this one.
pub fn forget_profile(config: &Path, secrets: &dyn Secrets, name: &str) -> Result<()> {
    Profiles::update(config, |profiles| {
        profiles.profiles.remove(name);
        if profiles.current.as_deref() == Some(name) {
            profiles.current = None;
        }
    })
    .map_err(|error| failed(format!("profiles: {error}")))?;
    secrets.delete(name).map_err(|error| failed(format!("cannot delete the token: {error}")))
}

/// `scry login [profile]`: with no route, the local daemon, started when
/// missing, and a secret read from the terminal or standard input. With
/// `--ssh`, `--podman` or `--docker`, one run of `scry remote login` on the
/// daemon's side reads its descriptor and mints a token. With `--url`, a
/// private WSS listener and a secret read as for the local daemon. The
/// profile is stored only once a session through the route initializes.
pub async fn login(context: &Context, name: Option<&str>, login: &Login) -> Result<()> {
    let (route, default) = login.route()?;
    let name = name.map_or(default, str::to_string);
    if !valid_name(&name) {
        return Err(Error::Usage(format!("{name} is not a profile name (letters, digits, `.`, `_`, `-`)")));
    }
    let wss = matches!(route, Route::Wss { .. });
    let attempt = Attempt {
        workspace: if wss { Some(id(login.workspace.as_deref().unwrap_or_default())?) } else { None },
        trust: if wss { Some(login.trust()?) } else { None },
        label: login.label.clone().unwrap_or_else(|| format!("scry {name}")),
        route,
        secret: Secret::Read,
        quiet: false,
    };
    let installation = installation(&context.client)?;
    let signed = sign_in(&context.daemon, &installation, attempt, None).await?;
    keep(&context.client, &name, &signed, &installation, true)?;
    println!("{name}\t{}", signed.profile.workspace_id.as_str());
    Ok(())
}

/// `scry use <profile>`.
pub fn use_profile(context: &Context, name: &str) -> Result<()> {
    let known = Profiles::update(&context.client.config, |profiles| {
        let known = profiles.profiles.contains_key(name);
        if known {
            profiles.current = Some(name.to_string());
        }
        known
    })
    .map_err(|error| failed(format!("profiles: {error}")))?;
    if !known {
        return Err(failed(format!("no profile named {name}")));
    }
    println!("{name}");
    Ok(())
}

/// `scry version`: this program, then the daemon when one answers, and
/// the Git program it runs. It never starts a daemon.
/// `scry version`: this program's version and protocol, then the
/// daemon's, its Git, and `note` lines. Through the local route, or with
/// no profile yet, a note names `scry daemon retire --rev REV` when the
/// `scryned` beside this program is newer than the running daemon and
/// speaks its protocol, and names `retire` and `scry daemon stop` when the
/// running daemon speaks another protocol, each as it runs, after the
/// `scry daemon inspect` that shows the revision. A remote route compares
/// nothing.
pub async fn version(context: &Context) -> Result<()> {
    println!("scry\t{}\tprotocol {VERSION}", env!("CARGO_PKG_VERSION"));
    let mut notes = Vec::new();
    match connect(context, false).await {
        Ok(mut connected) => {
            let result = connected.session.initialized();
            println!(
                "scryned\t{}\tprotocol {}\tworkspace {}",
                result.daemon_version,
                result.version,
                result.workspace_id.as_str()
            );
            if connected.local {
                notes.extend(installed_scryned().and_then(|(installed, protocol)| {
                    newer_installed(&installed, protocol, &result.daemon_version, result.version)
                }));
            }
            match connected.query::<Settings>("daemon.settings", json!({})).await {
                Ok(Settings { git: Some(git), .. }) => println!("git\t{}\t{}", git.path, git.version),
                Ok(Settings { git: None, .. }) => println!("git\tnone found"),
                Err(Error::Failed(why) | Error::Usage(why) | Error::Unknown { message: why, .. }) => {
                    println!("git\tunknown: {why}");
                }
            }
            connected.session.close().await;
        }
        Err(Error::Failed(why) | Error::Usage(why)) => {
            println!("scryned\tunreachable: {why}");
            if !remote_route(context)
                && let Ok(Err(server)) = local_daemon(&context.daemon, false)
            {
                notes.push(other_protocol(server));
            }
        }
        Err(other) => return Err(other),
    }
    for note in notes {
        println!("note\t{note}");
    }
    Ok(())
}

/// Whether the profile a command uses has a remote route. No profile, or
/// none readable, is not one: only this machine's descriptor is read then.
fn remote_route(context: &Context) -> bool {
    let Ok(profiles) = context.profiles() else { return false };
    let Ok(name) = context.profile_name(&profiles) else { return false };
    profiles.profiles.get(&name).is_some_and(|profile| profile.route != Route::Local)
}

/// The version and protocol of the `scryned` beside this program
/// ([`scryned_exe`]), as its `scryned version` prints them; none when it
/// does not run.
fn installed_scryned() -> Option<(String, Version)> {
    let output = std::process::Command::new(scryned_exe().ok()?)
        .arg("version")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_scryned_version(&String::from_utf8_lossy(&output.stdout))
}

/// `scryned 0.3.0 (protocol 0.3, build dev)`: the version and protocol.
fn parse_scryned_version(text: &str) -> Option<(String, Version)> {
    let rest = text.lines().next()?.strip_prefix("scryned ")?;
    let (version, rest) = rest.split_once(" (protocol ")?;
    let protocol = rest.split([',', ')']).next()?;
    let (major, minor) = protocol.split_once('.')?;
    Some((version.to_string(), Version { major: major.parse().ok()?, minor: minor.parse().ok()? }))
}

/// A `MAJOR.MINOR.PATCH` version as numbers, compared in that order; none
/// for anything else.
fn release(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.split('.').map(|part| {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) { None } else { part.parse().ok() }
    });
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// The note when the installed `scryned` is newer than the running daemon
/// and speaks its protocol.
fn newer_installed(installed: &str, protocol: Version, running: &str, speaks: Version) -> Option<String> {
    let newer = protocol == speaks && release(installed)? > release(running)?;
    newer.then(|| {
        format!(
            "scryned {installed} is installed and the running daemon is {running}: `scry daemon inspect` shows its \
             revision, then `scry daemon retire --rev REV` lets it exit once its sessions end, and the next start \
             runs {installed}"
        )
    })
}

/// The note when the running daemon speaks another protocol than this
/// program.
fn other_protocol(server: Version) -> String {
    format!(
        "the running scryned speaks protocol {server} and this scry {VERSION}, so this scry cannot reach it: with a \
         scry of protocol {server}, `scry daemon inspect` shows its revision, then `scry daemon retire --rev REV` \
         lets it exit once its sessions end, or `scry daemon stop --rev REV --session ID`, a --session for each \
         running session `scry ls` lists, ends them now"
    )
}

pub async fn token_issue(context: &Context, label: &str) -> Result<()> {
    if !(1..=128).contains(&label.chars().count()) {
        return Err(Error::Usage("a label is 1 to 128 characters".into()));
    }
    let mut connected = connect(context, true).await?;
    let operation = connected.mutate("credential.issue", json!({"label": label})).await?;
    let value = operation.value.unwrap_or_default();
    println!("{}", value["credentialId"].as_str().unwrap_or_default());
    println!("{}", value["secret"].as_str().unwrap_or_default());
    connected.session.close().await;
    Ok(())
}

pub async fn token_list(context: &Context) -> Result<()> {
    let mut connected = connect(context, true).await?;
    let mut cursor: Option<Id> = None;
    loop {
        let params = match &cursor {
            None => json!({}),
            Some(cursor) => json!({"cursor": cursor}),
        };
        let page: Page<CredentialRow> = connected.query("credential.list", params).await?;
        for row in page.items {
            let source = serde_json::to_value(row.source).unwrap_or_default();
            println!(
                "{}\t{}\t{}\t{}\t{}",
                row.credential_id.as_str(),
                row.created_at.as_str(),
                row.label,
                source.as_str().unwrap_or_default(),
                if row.revoked { "revoked" } else { "live" }
            );
        }
        match page.next_cursor {
            None => break,
            next => cursor = next,
        }
    }
    connected.session.close().await;
    Ok(())
}

fn id(text: &str) -> Result<Id> {
    Id::new(text).map_err(|_| Error::Usage(format!("{text} is not an ID")))
}

pub async fn token_revoke(context: &Context, credential: &str) -> Result<()> {
    let credential = id(credential)?;
    let mut connected = connect(context, true).await?;
    connected.mutate("credential.revoke", json!({"credentialId": credential})).await?;
    println!("{}", credential.as_str());
    // Revoking this profile's own token closes the connection.
    connected.session.close().await;
    Ok(())
}

fn print_operation(operation: &Operation) {
    let mut line = format!("{}\t{}\t{}", operation.operation_id.as_str(), operation.method, summary(operation));
    if let Some(value) = &operation.value {
        line.push('\t');
        line.push_str(&value.to_string());
    }
    println!("{line}");
}

pub async fn op_get(context: &Context, operation: &str) -> Result<()> {
    let operation_id = id(operation)?;
    let mut connected = connect(context, true).await?;
    let result: OperationResult = connected.query("operation.get", json!({"operationId": operation_id})).await?;
    connected.session.close().await;
    match result.operation {
        Some(operation) => {
            print_operation(&operation);
            Ok(())
        }
        None => Err(Error::Unknown {
            operation_id,
            message: "the daemon holds no record: it never arrived, or its record expired".into(),
        }),
    }
}

pub async fn op_cancel(context: &Context, operation: &str) -> Result<()> {
    let operation_id = id(operation)?;
    let mut connected = connect(context, true).await?;
    let result: CancelResult = connected.query("operation.cancel", json!({"operationId": operation_id})).await?;
    connected.session.close().await;
    println!("{}\t{}", operation_id.as_str(), if result.requested { "cancel requested" } else { "not cancellable" });
    if let Some(operation) = &result.operation {
        print_operation(operation);
    }
    Ok(())
}

pub async fn op_ack(context: &Context, operation: &str) -> Result<()> {
    let operation_id = id(operation)?;
    let mut connected = connect(context, true).await?;
    let result: Acknowledged = connected.query("operation.ack", json!({"operationId": operation_id})).await?;
    connected.session.close().await;
    println!(
        "{}\t{}",
        operation_id.as_str(),
        if result.acknowledged { "acknowledged" } else { "nothing to acknowledge" }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rename moves the profile, its token and the current profile together,
    /// keeping the others; a taken or invalid name changes nothing. Forget
    /// deletes the profile and its token.
    #[test]
    fn renaming_and_forgetting_a_profile_carry_its_token() {
        let dir = std::env::temp_dir().join(format!("scry-run-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let secrets = crate::secrets::FileSecrets { path: dir.join("secrets.json") };
        let profile = |id: &str| Profile { route: Route::Local, workspace_id: Id::new(id).unwrap(), trust: None };
        Profiles::update(&dir, |profiles| {
            profiles.profiles.insert("alpha".into(), profile("w1"));
            profiles.profiles.insert("beta".into(), profile("w2"));
            profiles.current = Some("alpha".into());
        })
        .unwrap();
        secrets.set("alpha", "s1").unwrap();
        secrets.set("beta", "s2").unwrap();

        assert!(rename_profile(&dir, &secrets, "alpha", "beta").is_err());
        assert!(rename_profile(&dir, &secrets, "alpha", "my box").is_err());
        assert!(rename_profile(&dir, &secrets, "gamma", "delta").is_err(), "no such profile");
        assert_eq!(secrets.get("delta").unwrap(), None, "nothing is left behind");
        rename_profile(&dir, &secrets, "alpha", "home").unwrap();
        let profiles = Profiles::load(&dir).unwrap();
        assert_eq!(profiles.profiles.keys().collect::<Vec<_>>(), ["beta", "home"]);
        assert_eq!(profiles.profiles["home"], profile("w1"));
        assert_eq!(profiles.current.as_deref(), Some("home"));
        assert_eq!((secrets.get("home").unwrap().as_deref(), secrets.get("alpha").unwrap()), (Some("s1"), None));

        forget_profile(&dir, &secrets, "home").unwrap();
        let profiles = Profiles::load(&dir).unwrap();
        assert_eq!(profiles.profiles.keys().collect::<Vec<_>>(), ["beta"]);
        assert_eq!((profiles.current, secrets.get("home").unwrap()), (None, None));
        assert_eq!(secrets.get("beta").unwrap().as_deref(), Some("s2"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn releases_compare_by_number() {
        assert_eq!(release("0.3.10"), Some([0, 3, 10]));
        assert!(release("0.3.10") > release("0.3.9"), "numbers, not text");
        assert!(release("1.0.0") > release("0.9.9"));
        for wrong in ["0.3", "0.3.0.1", "0.3.x", "0..1", "", "0.3.0-rc1", "+1.2.3"] {
            assert_eq!(release(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_newer_scryned_of_the_same_protocol_names_retire() {
        let v03 = Version { major: 0, minor: 3 };
        let note = newer_installed("0.3.9", v03, "0.3.0", v03).expect("newer");
        assert!(
            note.contains("scryned 0.3.9 is installed") && note.contains("`scry daemon retire --rev REV`"),
            "{note}"
        );
        assert_eq!(newer_installed("0.3.0", v03, "0.3.0", v03), None, "the same");
        assert_eq!(newer_installed("0.3.0", v03, "0.3.9", v03), None, "older");
        assert_eq!(newer_installed("0.4.0", Version { major: 0, minor: 4 }, "0.3.0", v03), None, "another protocol");
        assert_eq!(newer_installed("0.3.9", v03, "dev", v03), None, "not a release");
        let other = other_protocol(Version { major: 0, minor: 2 });
        assert!(other.contains("protocol 0.2") && other.contains("`scry daemon retire --rev REV`"), "{other}");
        assert!(other.contains("`scry daemon stop --rev REV --session ID`"), "{other}");
    }

    #[test]
    fn scryned_version_lines_parse() {
        let v03 = Version { major: 0, minor: 3 };
        assert_eq!(parse_scryned_version("scryned 0.3.9 (protocol 0.3, build dev)\n"), Some(("0.3.9".into(), v03)));
        assert_eq!(parse_scryned_version(&scryned::cli::version_line("0.3.1")), Some(("0.3.1".into(), VERSION)));
        assert_eq!(parse_scryned_version("scryned 0.0.0 (build dev)"), None, "an older scryned names no protocol");
        assert_eq!(parse_scryned_version("scry 0.1.0"), None);
    }

    #[test]
    fn remote_paths_are_sent_as_typed_and_local_ones_made_absolute() {
        assert_eq!(native_path(false, "/home/dev/work").unwrap(), PathBuf::from("/home/dev/work"));
        assert_eq!(native_path(false, r"C:\Users\dev").unwrap(), PathBuf::from(r"C:\Users\dev"));
        assert!(matches!(native_path(false, "work"), Err(Error::Usage(_))));
        assert!(matches!(native_path(false, "."), Err(Error::Usage(_))));
        assert!(native_path(true, "work").unwrap().is_absolute());
    }
}
