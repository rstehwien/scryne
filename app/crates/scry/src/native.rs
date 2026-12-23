//! The native host adapter: a TCP connection or a route helper's standard
//! streams, TLS 1.3 accepted only for the pinned `SubjectPublicKeyInfo`
//! digest or a chain to trusted roots, and the `scryne.rpc` WebSocket. It
//! drives the client core with the monotonic clock. Nothing is sent before
//! the certificate checks out, so a stale descriptor, a stranger on the port
//! or a helper that reached the wrong daemon never sees a token.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::future::poll_fn;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{Sink, SinkExt, StreamExt};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use scryne_client::connection::{Config, Connection, Lost, Output};
use scryne_protocol::descriptor;
use scryne_protocol::events::DaemonEvent;
use scryne_protocol::methods::InitializeResult;
use scryne_protocol::rpc::RpcError;
use scryne_protocol::types::{Digest, Version};
use scryne_protocol::{PATH, SUBPROTOCOL};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{self, Message};

#[derive(Debug)]
struct PinVerifier {
    pin: Digest,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if descriptor::pin(end_entity.as_ref()).as_ref() == Some(&self.pin) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

fn tls13(provider: Arc<CryptoProvider>) -> rustls::ConfigBuilder<ClientConfig, rustls::WantsVerifier> {
    ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("ring supports TLS 1.3")
}

/// A TLS 1.3 client configuration that trusts exactly one public key.
pub fn pinned(pin: Digest) -> Arc<ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = PinVerifier { pin, provider: Arc::clone(&provider) };
    let config = tls13(provider).dangerous().with_custom_certificate_verifier(Arc::new(verifier)).with_no_client_auth();
    Arc::new(config)
}

/// A TLS 1.3 client configuration that trusts certificates for the server's
/// name that chain to `roots`.
pub fn rooted(roots: RootCertStore) -> Arc<ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Arc::new(tls13(provider).with_root_certificates(roots).with_no_client_auth())
}

/// The certificates in PEM text, as trust anchors.
pub fn pem_roots(pem: &str) -> Result<RootCertStore, String> {
    let certificates = CertificateDer::pem_slice_iter(pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("not PEM certificates: {error}"))?;
    let mut roots = RootCertStore::empty();
    let (added, _) = roots.add_parsable_certificates(certificates);
    if added == 0 {
        return Err("no usable certificate".into());
    }
    Ok(roots)
}

/// The operating system's trusted roots.
pub fn system_roots() -> Result<RootCertStore, String> {
    let found = rustls_native_certs::load_native_certs();
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(found.certs);
    if roots.is_empty() {
        let why = found.errors.first().map_or_else(|| "none found".to_string(), ToString::to_string);
        return Err(format!("the system's trusted certificates: {why}"));
    }
    Ok(roots)
}

/// How a route reaches the daemon's WSS endpoint.
#[derive(Clone, Debug)]
pub enum Dial {
    /// A TCP connection to the URL's host and port.
    Tcp,
    /// A helper's standard input and output carry the bytes: `ssh` running
    /// `scry remote bridge`, or `podman exec`. Its standard error is kept
    /// for a failure's account.
    Helper { program: OsString, args: Vec<OsString> },
}

/// Where a session goes and whom it trusts.
#[derive(Clone)]
pub struct Endpoint {
    /// The `wss://host:port/rpc` the upgrade names, and TLS checks the
    /// host of when trusting roots.
    pub url: String,
    pub dial: Dial,
    pub tls: Arc<ClientConfig>,
}

impl Endpoint {
    /// The local route: TCP to the descriptor's URL and its pin.
    pub fn pinned(url: &str, pin: Digest) -> Self {
        Self { url: url.to_string(), dial: Dial::Tcp, tls: pinned(pin) }
    }
}

/// Why opening a session failed. Nothing reached the daemon unless the
/// variant says so.
#[derive(Debug)]
pub enum OpenError {
    /// The URL is not a `wss://host:port/rpc` this adapter can reach.
    Url(String),
    /// TCP, TLS (a pin mismatch included) or the upgrade failed.
    Transport(String),
    /// TLS over a route helper failed: the account, the helper's exit code
    /// if it exited with one, and what it said on standard error, from
    /// which a route tells why ([`crate::route::asks`]).
    Helper { message: String, code: Option<i32>, said: String },
    /// The daemon asked this peer to wait before authenticating again.
    Busy(u64),
    /// Initialize failed or was refused.
    Lost(Lost),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Url(url) => write!(f, "not a daemon URL: {url}"),
            Self::Transport(error) | Self::Helper { message: error, .. } => write!(f, "{error}"),
            Self::Busy(seconds) => write!(f, "too many authentication attempts; retry in {seconds} s"),
            Self::Lost(lost) => write!(f, "{}", describe(lost)),
        }
    }
}

/// What to say when this client and a daemon speak different protocol
/// versions: both versions, and what to install.
pub fn incompatible(client: Version, server: Version) -> String {
    format!(
        "this scry speaks protocol {client} and the daemon protocol {server}: install a scry and scryned that speak \
         the same protocol version"
    )
}

/// A user-facing account of a lost connection.
pub fn describe(lost: &Lost) -> String {
    match lost {
        Lost::Timeout(what) => (*what).to_string(),
        Lost::Incompatible { client, server } => incompatible(*client, *server),
        Lost::Refused(error) => {
            // An authenticated initialize for another workspace names the
            // daemon's in its details.
            let served = error.data.as_ref().and_then(|data| data.details.as_ref()?.get("workspaceId")?.as_str());
            match served {
                Some(id) => format!("the daemon serves workspace {id}"),
                None => error.message.clone(),
            }
        }
        Lost::WrongWorkspace(id) => format!("the daemon serves workspace {}", id.as_str()),
        Lost::Closed(Some(code)) => format!("the connection closed ({code})"),
        Lost::Closed(None) => "the connection was lost".to_string(),
        Lost::Protocol(error) => format!("protocol error: {error}"),
    }
}

/// A byte stream TLS runs over: a socket or a helper's pipes.
trait Io: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

type Ws = WebSocketStream<TlsStream<Box<dyn Io>>>;

/// The most of a helper's standard error kept for an account of a failure.
const HELPER_STDERR: usize = 4096;

/// A running route helper. Dropping it kills the process.
struct Helper {
    child: Child,
    stderr: Option<JoinHandle<String>>,
}

impl Helper {
    fn spawn(program: &OsString, args: &[OsString]) -> Result<(Self, Box<dyn Io>), OpenError> {
        let name = program.to_string_lossy().into_owned();
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| OpenError::Transport(format!("cannot run {name}: {error}")))?;
        let (Some(stdin), Some(stdout), Some(mut stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            unreachable!("the helper's streams are piped")
        };
        // Drained throughout, so a chatty helper never blocks on a full pipe.
        let stderr = tokio::spawn(async move {
            let mut kept = Vec::new();
            let mut buffer = [0; 1024];
            while let Ok(n @ 1..) = stderr.read(&mut buffer).await {
                kept.extend_from_slice(&buffer[..n]);
                if kept.len() > HELPER_STDERR {
                    kept.drain(..kept.len() - HELPER_STDERR);
                }
            }
            String::from_utf8_lossy(&kept).trim().to_string()
        });
        Ok((Self { child, stderr: Some(stderr) }, Box::new(tokio::io::join(stdout, stdin))))
    }

    /// What the helper said on standard error, once it has exited or a
    /// moment has passed, and its exit code if it exited with one.
    async fn said(&mut self) -> (Option<i32>, String) {
        let status = tokio::time::timeout(Duration::from_secs(2), self.child.wait()).await.ok().and_then(Result::ok);
        let code = status.and_then(|status| status.code());
        let Some(stderr) = self.stderr.take() else { return (code, String::new()) };
        let said =
            tokio::time::timeout(Duration::from_secs(1), stderr).await.ok().and_then(Result::ok).unwrap_or_default();
        (code, said)
    }

    /// Waits a moment for the helper to finish by itself.
    async fn finish(&mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(2), self.child.wait()).await;
    }
}

/// Looks beside a call while it waits: given nothing on each tick, or the
/// reply to its own last request, it may send one more request.
pub type Beside<'a> = dyn FnMut(Option<Result<Value, RpcError>>) -> Option<(&'static str, Value)> + Send + 'a;

/// Messages on their way to the socket. Giving up on [`Outgoing::drive`]
/// part way, as a wait whose time passes does, loses nothing: the next
/// call goes on from there.
#[derive(Default)]
struct Outgoing {
    unsent: VecDeque<Message>,
    /// The socket took a message it may still hold.
    flushing: bool,
}

impl Outgoing {
    async fn drive<S: Sink<Message> + Unpin>(&mut self, socket: &mut S) -> Result<(), S::Error> {
        while !self.unsent.is_empty() {
            // A message leaves the queue only once the socket can take it.
            poll_fn(|cx| socket.poll_ready_unpin(cx)).await?;
            if let Some(message) = self.unsent.pop_front() {
                self.flushing = true;
                socket.start_send_unpin(message)?;
            }
        }
        if self.flushing {
            socket.flush().await?;
            self.flushing = false;
        }
        Ok(())
    }
}

/// A ready connection to one daemon. Binary frames and events that
/// arrive while a reply is awaited are kept, in order, for the caller.
pub struct Session {
    ws: Ws,
    outgoing: Outgoing,
    /// The route helper carrying the bytes, if any; it ends with the session.
    helper: Option<Helper>,
    core: Connection,
    base: Instant,
    pub frames: VecDeque<Vec<u8>>,
    pub events: VecDeque<DaemonEvent>,
}

/// What woke [`Session::wait`].
pub enum Woke<T> {
    /// A frame or an event was kept, or time passed.
    Daemon,
    /// The other channel delivered this, or closed (`None`).
    Other(Option<T>),
}

/// One step of the session.
enum Next {
    Core(Output),
    Frame,
}

const CONNECT: Duration = Duration::from_secs(10);

pub(crate) fn host_port(url: &str) -> Option<(String, u16)> {
    let authority = url.strip_prefix("wss://")?.strip_suffix(PATH)?;
    let (host, port) = authority.rsplit_once(':')?;
    let host = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host);
    Some((host.to_string(), port.parse().ok()?))
}

async fn transport(endpoint: &Endpoint, helper: &mut Option<Helper>) -> Result<Ws, OpenError> {
    let url = endpoint.url.as_str();
    let (host, port) = host_port(url).ok_or_else(|| OpenError::Url(url.to_string()))?;
    let name = ServerName::try_from(host.clone()).map_err(|_| OpenError::Url(url.to_string()))?;
    let io: Box<dyn Io> = match &endpoint.dial {
        Dial::Tcp => {
            let tcp = TcpStream::connect((host.as_str(), port))
                .await
                .map_err(|error| OpenError::Transport(format!("cannot reach {url}: {error}")))?;
            tcp.set_nodelay(true).map_err(|error| OpenError::Transport(error.to_string()))?;
            Box::new(tcp)
        }
        Dial::Helper { program, args } => {
            let (spawned, io) = Helper::spawn(program, args)?;
            *helper = Some(spawned);
            io
        }
    };
    let tls = match TlsConnector::from(Arc::clone(&endpoint.tls)).connect(name, io).await {
        Ok(tls) => tls,
        Err(error) => {
            let Some(helper) = helper.as_mut() else {
                return Err(OpenError::Transport(format!("TLS with {url} failed: {error}")));
            };
            let (code, said) = helper.said().await;
            let message = if said.is_empty() {
                format!("TLS with {url} failed: {error}")
            } else {
                format!("TLS with {url} failed: {error}; the route helper said: {said}")
            };
            return Err(OpenError::Helper { message, code, said });
        }
    };
    let mut request = url.into_client_request().map_err(|_| OpenError::Url(url.to_string()))?;
    request.headers_mut().insert("sec-websocket-protocol", HeaderValue::from_static(SUBPROTOCOL));
    let (ws, response) = tokio_tungstenite::client_async(request, tls).await.map_err(|error| match error {
        tungstenite::Error::Http(response) if response.status() == 429 => {
            let seconds = response.headers().get("retry-after").and_then(|value| value.to_str().ok());
            OpenError::Busy(seconds.and_then(|seconds| seconds.parse().ok()).unwrap_or(1))
        }
        tungstenite::Error::Http(response) => {
            OpenError::Transport(format!("the daemon refused the upgrade ({})", response.status()))
        }
        other => OpenError::Transport(format!("the upgrade failed: {other}")),
    })?;
    if response.headers().get("sec-websocket-protocol").and_then(|value| value.to_str().ok()) != Some(SUBPROTOCOL) {
        return Err(OpenError::Transport("the daemon did not speak scryne.rpc".into()));
    }
    Ok(ws)
}

impl Session {
    /// Connects, verifies the certificate, upgrades and initializes.
    pub async fn open(endpoint: &Endpoint, config: Config) -> Result<Self, OpenError> {
        Self::open_within(endpoint, config, CONNECT).await
    }

    /// [`Session::open`] bounded by `bound`, which a route helper asking
    /// the user in the terminal needs longer than the usual ten seconds.
    pub async fn open_within(endpoint: &Endpoint, config: Config, bound: Duration) -> Result<Self, OpenError> {
        let base = Instant::now();
        let mut core = Connection::new(config);
        core.connect(0);
        // A 429 comes before any secret is sent, so waiting and trying again
        // is safe, within the connect bound.
        let deadline = base + bound;
        let mut helper = None;
        let ws = loop {
            match tokio::time::timeout_at(deadline, transport(endpoint, &mut helper)).await {
                Ok(Err(OpenError::Busy(seconds))) if Instant::now() + Duration::from_secs(seconds) < deadline => {
                    tokio::time::sleep(Duration::from_secs(seconds)).await;
                }
                Ok(ws) => break ws?,
                Err(_) => return Err(OpenError::Lost(Lost::Timeout("Connect timed out"))),
            }
        };
        let mut session = Self {
            ws,
            outgoing: Outgoing::default(),
            helper,
            core,
            base,
            frames: VecDeque::new(),
            events: VecDeque::new(),
        };
        let now = session.now();
        session.core.opened(now);
        loop {
            match session.next(None::<&mut mpsc::UnboundedReceiver<()>>).await {
                Ok(Next::Core(Output::Ready(_))) => return Ok(session),
                Ok(Next::Core(Output::Lost(lost))) => return Err(OpenError::Lost(lost)),
                _ => {}
            }
        }
    }

    pub fn initialized(&self) -> &InitializeResult {
        self.core.session().expect("a session is initialized")
    }

    fn now(&self) -> u64 {
        u64::try_from(self.base.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Sends what is queued; a socket that fails is a lost connection.
    async fn transmit(&mut self) {
        if self.outgoing.drive(&mut self.ws).await.is_err() {
            self.outgoing = Outgoing::default();
            self.core.closed(None);
        }
    }

    /// The next output the core does not need the transport for, a kept
    /// frame, or (`Err`) what `other` delivered. Nothing half-sent is lost
    /// when `other` wins or the caller gives up waiting.
    async fn next<T>(&mut self, mut other: Option<&mut mpsc::UnboundedReceiver<T>>) -> Result<Next, Option<T>> {
        loop {
            // What an earlier call was sending when it was given up on.
            self.transmit().await;
            while let Some(output) = self.core.poll() {
                match output {
                    Output::Send(text) => {
                        self.outgoing.unsent.push_back(Message::Text(text.into()));
                        self.transmit().await;
                    }
                    Output::Close(close) => {
                        let frame =
                            CloseFrame { code: CloseCode::from(close.code.code()), reason: close.reason.into() };
                        let _ = self.ws.close(Some(frame)).await;
                    }
                    other => return Ok(Next::Core(other)),
                }
            }
            let wake = self.core.next_wake().map(|at| self.base + Duration::from_millis(at));
            let sleep = async {
                match wake {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            };
            let received = async {
                match other.as_mut() {
                    Some(other) => other.recv().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                message = self.ws.next() => {
                    let now = self.now();
                    match message {
                        Some(Ok(Message::Text(text))) => self.core.received(text.as_str(), now),
                        Some(Ok(Message::Binary(bytes))) => {
                            self.frames.push_back(bytes.to_vec());
                            return Ok(Next::Frame);
                        }
                        Some(Ok(Message::Close(frame))) => self.core.closed(frame.map(|frame| u16::from(frame.code))),
                        Some(Ok(_)) => {}
                        Some(Err(_)) | None => self.core.closed(None),
                    }
                }
                () = sleep => {
                    let now = self.now();
                    self.core.tick(now);
                }
                item = received => return Err(item),
            }
        }
    }

    /// Waits for the daemon (a frame or an event, kept in `frames` and
    /// `events`), for `other`, or for `idle` to pass.
    pub async fn wait<T>(&mut self, other: &mut mpsc::UnboundedReceiver<T>, idle: Duration) -> Result<Woke<T>, Lost> {
        let step = tokio::time::timeout(idle, self.next(Some(other))).await;
        match step {
            Err(_) | Ok(Ok(Next::Frame)) => Ok(Woke::Daemon),
            Ok(Err(item)) => Ok(Woke::Other(item)),
            Ok(Ok(Next::Core(output))) => self.kept(output).map(|()| Woke::Daemon),
        }
    }

    /// Keeps an event; a lost connection is the caller's to handle.
    fn kept(&mut self, output: Output) -> Result<(), Lost> {
        match output {
            Output::Event(Ok(event)) => self.events.push_back(*event),
            Output::Lost(lost) => return Err(lost),
            _ => {}
        }
        Ok(())
    }

    /// Sends one binary frame.
    pub async fn send_frame(&mut self, frame: Vec<u8>) -> Result<(), Lost> {
        self.outgoing.unsent.push_back(Message::Binary(frame.into()));
        self.outgoing.drive(&mut self.ws).await.map_err(|_| Lost::Closed(None))
    }

    /// Sends one request and waits for its reply. `Err` means the
    /// connection was lost first, so whether the request ran is unknown.
    pub async fn call(&mut self, method: &str, params: Value) -> Result<Result<Value, RpcError>, Lost> {
        let id = self.request(method, params)?;
        loop {
            match self.next(None::<&mut mpsc::UnboundedReceiver<()>>).await {
                Ok(Next::Core(Output::Reply { id: reply, outcome, .. })) if reply == id => return Ok(outcome),
                Ok(Next::Core(output)) => self.kept(output)?,
                _ => {}
            }
        }
    }

    /// [`Session::call`], and meanwhile requests beside it on the same
    /// connection, which the daemon answers while the first runs: every
    /// `every`, `beside(None)` may name one to send, and each one's reply
    /// goes to `beside(Some(reply))`, which may name the next. A job's
    /// progress is looked up and its cancellation asked for this way.
    pub async fn call_beside(
        &mut self,
        method: &str,
        params: Value,
        every: Duration,
        beside: &mut Beside<'_>,
    ) -> Result<Result<Value, RpcError>, Lost> {
        let id = self.request(method, params)?;
        let mut asides = Vec::new();
        let mut tick = Instant::now() + every;
        loop {
            let next = tokio::time::timeout_at(tick, self.next(None::<&mut mpsc::UnboundedReceiver<()>>)).await;
            let aside = match next {
                Err(_) => {
                    tick = Instant::now() + every;
                    beside(None)
                }
                Ok(Ok(Next::Core(Output::Reply { id: reply, outcome, .. }))) if reply == id => return Ok(outcome),
                Ok(Ok(Next::Core(Output::Reply { id: reply, outcome, .. }))) if asides.contains(&reply) => {
                    asides.retain(|aside| *aside != reply);
                    beside(Some(outcome))
                }
                Ok(Ok(Next::Core(output))) => {
                    self.kept(output)?;
                    None
                }
                _ => None,
            };
            if let Some((method, params)) = aside {
                asides.push(self.request(method, params)?);
            }
        }
    }

    /// Sends one request; its ID.
    fn request(&mut self, method: &str, params: Value) -> Result<scryne_protocol::types::Id, Lost> {
        let Value::Object(params) = params else { panic!("params are an object") };
        self.core.request(method, params).map_err(|refused| Lost::Protocol(format!("{refused:?}")))
    }

    /// Closes normally, letting a route helper carry the close through.
    pub async fn close(mut self) {
        let _ = self.ws.close(Some(CloseFrame { code: CloseCode::Normal, reason: "".into() })).await;
        if let Some(helper) = self.helper.as_mut() {
            helper.finish().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::*;

    #[test]
    fn urls() {
        assert_eq!(host_port("wss://127.0.0.1:7701/rpc"), Some(("127.0.0.1".into(), 7701)));
        assert_eq!(host_port("wss://[::1]:7701/rpc"), Some(("::1".into(), 7701)));
        assert_eq!(host_port("ws://127.0.0.1:7701/rpc"), None);
        assert_eq!(host_port("wss://127.0.0.1:7701/"), None);
    }

    #[tokio::test]
    async fn a_send_cut_short_is_finished_by_the_next() {
        // Each message is larger than the socket and the WebSocket's own
        // buffer take at once, and the peer reads nothing until both sends
        // were given up on, as `wait` gives up when its time passes.
        let (near, far) = tokio::io::duplex(1024);
        let mut near = WebSocketStream::from_raw_socket(near, Role::Client, None).await;
        let mut far = WebSocketStream::from_raw_socket(far, Role::Server, None).await;
        let mut outgoing = Outgoing::default();
        let messages = ["a", "b"].map(|text| Message::text(text.repeat(300_000)));
        for message in messages.clone() {
            outgoing.unsent.push_back(message);
            let cut = tokio::time::timeout(Duration::from_millis(20), outgoing.drive(&mut near)).await;
            assert!(cut.is_err(), "the peer is not reading");
        }
        let read = async { [far.next().await.unwrap().unwrap(), far.next().await.unwrap().unwrap()] };
        let both = async { tokio::join!(outgoing.drive(&mut near), read) };
        let (sent, got) = tokio::time::timeout(Duration::from_secs(5), both).await.expect("both arrive");
        sent.unwrap();
        assert!(got == messages, "whole and in order");
    }
}
