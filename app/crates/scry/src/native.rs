//! The native host adapter: TCP, TLS 1.3 accepted only for the pinned
//! `SubjectPublicKeyInfo` digest, and the `scryne.rpc` WebSocket. It drives
//! the client core with the monotonic clock. Nothing is sent before the pin
//! matches, so a stale descriptor or a stranger on the port never sees a
//! token.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use scryne_client::connection::{Config, Connection, Lost, Output};
use scryne_protocol::descriptor;
use scryne_protocol::events::DaemonEvent;
use scryne_protocol::methods::InitializeResult;
use scryne_protocol::rpc::RpcError;
use scryne_protocol::types::{Digest, Object};
use scryne_protocol::{PATH, SUBPROTOCOL};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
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

/// A TLS 1.3 client configuration that trusts exactly one public key.
pub fn pinned(pin: Digest) -> Arc<ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = PinVerifier { pin, provider: Arc::clone(&provider) };
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("ring supports TLS 1.3")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Arc::new(config)
}

/// Why opening a session failed. Nothing reached the daemon unless the
/// variant says so.
#[derive(Debug)]
pub enum OpenError {
    /// The URL is not a `wss://host:port/rpc` this adapter can reach.
    Url(String),
    /// TCP, TLS (a pin mismatch included) or the upgrade failed.
    Transport(String),
    /// The daemon asked this peer to wait before authenticating again.
    Busy(u64),
    /// Initialize failed or was refused.
    Lost(Lost),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Url(url) => write!(f, "not a daemon URL: {url}"),
            Self::Transport(error) => write!(f, "{error}"),
            Self::Busy(seconds) => write!(f, "too many authentication attempts; retry in {seconds} s"),
            Self::Lost(lost) => write!(f, "{}", describe(lost)),
        }
    }
}

/// A user-facing account of a lost connection.
pub fn describe(lost: &Lost) -> String {
    match lost {
        Lost::Timeout(what) => (*what).to_string(),
        Lost::Refused(error) => error.message.clone(),
        Lost::WrongWorkspace(id) => format!("the daemon serves workspace {}", id.as_str()),
        Lost::Closed(Some(code)) => format!("the connection closed ({code})"),
        Lost::Closed(None) => "the connection was lost".to_string(),
        Lost::Protocol(error) => format!("protocol error: {error}"),
    }
}

type Ws = WebSocketStream<TlsStream<TcpStream>>;

/// A ready connection to one daemon. Binary frames and events that
/// arrive while a reply is awaited are kept, in order, for the caller.
pub struct Session {
    ws: Ws,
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

fn host_port(url: &str) -> Option<(String, u16)> {
    let authority = url.strip_prefix("wss://")?.strip_suffix(PATH)?;
    let (host, port) = authority.rsplit_once(':')?;
    let host = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host);
    Some((host.to_string(), port.parse().ok()?))
}

async fn transport(url: &str, pin: Digest) -> Result<Ws, OpenError> {
    let (host, port) = host_port(url).ok_or_else(|| OpenError::Url(url.to_string()))?;
    let name = ServerName::try_from(host.clone()).map_err(|_| OpenError::Url(url.to_string()))?;
    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|error| OpenError::Transport(format!("cannot reach {url}: {error}")))?;
    tcp.set_nodelay(true).map_err(|error| OpenError::Transport(error.to_string()))?;
    let tls = TlsConnector::from(pinned(pin))
        .connect(name, tcp)
        .await
        .map_err(|error| OpenError::Transport(format!("TLS with {url} failed: {error}")))?;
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
    /// Connects, verifies the pin, upgrades and initializes.
    pub async fn open(url: &str, pin: Digest, config: Config) -> Result<Self, OpenError> {
        let base = Instant::now();
        let mut core = Connection::new(config);
        core.connect(0);
        // A 429 comes before any secret is sent, so waiting and trying again
        // is safe, within the connect bound.
        let deadline = base + CONNECT;
        let ws = loop {
            match tokio::time::timeout_at(deadline, transport(url, pin)).await {
                Ok(Err(OpenError::Busy(seconds))) if Instant::now() + Duration::from_secs(seconds) < deadline => {
                    tokio::time::sleep(Duration::from_secs(seconds)).await;
                }
                Ok(ws) => break ws?,
                Err(_) => return Err(OpenError::Lost(Lost::Timeout("Connect timed out"))),
            }
        };
        let mut session = Self { ws, core, base, frames: VecDeque::new(), events: VecDeque::new() };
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

    /// The next output the core does not need the transport for, a kept
    /// frame, or (`Err`) what `other` delivered. Only the waits are
    /// cancellable, so nothing half-sent is lost when `other` wins.
    async fn next<T>(&mut self, mut other: Option<&mut mpsc::UnboundedReceiver<T>>) -> Result<Next, Option<T>> {
        loop {
            while let Some(output) = self.core.poll() {
                match output {
                    Output::Send(text) => {
                        if self.ws.send(Message::Text(text.into())).await.is_err() {
                            self.core.closed(None);
                        }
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
        self.ws.send(Message::Binary(frame.into())).await.map_err(|_| Lost::Closed(None))
    }

    /// Sends one request and waits for its reply. `Err` means the
    /// connection was lost first, so whether the request ran is unknown.
    pub async fn call(&mut self, method: &str, params: Value) -> Result<Result<Value, RpcError>, Lost> {
        let Value::Object(params) = params else { panic!("params are an object") };
        let params: Object = params;
        let id = self.core.request(method, params).map_err(|refused| Lost::Protocol(format!("{refused:?}")))?;
        loop {
            match self.next(None::<&mut mpsc::UnboundedReceiver<()>>).await {
                Ok(Next::Core(Output::Reply { id: reply, outcome, .. })) if reply == id => return Ok(outcome),
                Ok(Next::Core(output)) => self.kept(output)?,
                _ => {}
            }
        }
    }

    /// Closes normally.
    pub async fn close(mut self) {
        let _ = self.ws.close(Some(CloseFrame { code: CloseCode::Normal, reason: "".into() })).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(host_port("wss://127.0.0.1:7701/rpc"), Some(("127.0.0.1".into(), 7701)));
        assert_eq!(host_port("wss://[::1]:7701/rpc"), Some(("::1".into(), 7701)));
        assert_eq!(host_port("ws://127.0.0.1:7701/rpc"), None);
        assert_eq!(host_port("wss://127.0.0.1:7701/"), None);
    }
}
