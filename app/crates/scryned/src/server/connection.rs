//! One client connection: the initialize deadline, authentication, request
//! IDs, rate and in-flight limits, heartbeat, and closing.

use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::{Either, join_all, ready};
use std::panic::AssertUnwindSafe;

use futures_util::{FutureExt, SinkExt, StreamExt};
use scryne_protocol::events::{StreamComplete, StreamCredit, StreamFailed};
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{Call, Cancelled, Class, Complete, Through, class};
use scryne_protocol::rpc::{
    Close, CloseCode, ErrorKind, Inbound, Item, Request, RequestIds, Response, RpcError, decode_inbound,
};
use scryne_protocol::types::{Id, U64};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::{self, Message};

use super::bucket::Bucket;
use super::dispatch::{self, Context};
use super::streams::{Budget, Entry, Incoming, Streams};
use super::{Command, Shared, new_id};
use crate::files::uploads::Fed;
use crate::state::{Outlet, event};
use crate::terminals::{Conn, Msg};

/// Time from upgrade to a successful initialize.
pub const INITIALIZE: Duration = Duration::from_secs(5);
/// Time without a valid ping before the daemon closes.
pub const HEARTBEAT: Duration = Duration::from_secs(30);
/// How long a write may stall before the connection is abandoned.
pub const STALL: Duration = Duration::from_secs(10);
/// How long a daemon that is exiting, or a connection that revoked its own
/// token, waits for the connection's replies.
pub const CLOSING: Duration = Duration::from_secs(2);

/// Replies finished by request tasks.
struct Done {
    ids: Vec<Id>,
    text: String,
    /// The download streams the reply introduces.
    streams: Vec<u32>,
}

enum Auth {
    Waiting,
    Ready(Context),
}

struct Connection {
    shared: Arc<Shared>,
    peer: Option<IpAddr>,
    id: Id,
    auth: Auth,
    deadline: Instant,
    ids: RequestIds,
    in_flight: usize,
    requests: Bucket,
    control: Bucket,
    strikes: u32,
    outbox: Vec<Message>,
    /// Bytes of events sent to this connection and not yet written.
    queued: Arc<AtomicUsize>,
    /// Bytes queued on this connection's streams.
    bulk: Arc<AtomicUsize>,
    streams: Arc<Mutex<Streams>>,
    drained: Arc<tokio::sync::Notify>,
    done: mpsc::UnboundedSender<Done>,
    commands: mpsc::UnboundedSender<Command>,
}

pub async fn run<S>(shared: Arc<Shared>, ws: WebSocketStream<S>, peer: Option<IpAddr>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sink, mut stream) = ws.split();
    let (done, mut finished) = mpsc::unbounded_channel();
    let (commands, mut told) = mpsc::unbounded_channel();
    let now = Instant::now();
    let limits = &shared.limits;
    let queued = Arc::new(AtomicUsize::new(0));
    let bulk = Arc::new(AtomicUsize::new(0));
    let mut connection = Connection {
        peer,
        id: new_id(),
        auth: Auth::Waiting,
        deadline: now + INITIALIZE,
        ids: RequestIds::new(usize::try_from(limits.request_id_history).expect("a u32 fits usize")),
        in_flight: 0,
        requests: Bucket::new(limits.requests_per_second, 1000, limits.requests_per_second.saturating_mul(2), now),
        control: Bucket::new(limits.control_per_second, 1000, limits.control_per_second.saturating_mul(2), now),
        strikes: 0,
        outbox: Vec::new(),
        bulk: Arc::clone(&bulk),
        queued: Arc::clone(&queued),
        streams: Arc::new(Mutex::new(Streams::with_budget(
            limits.streams_per_connection,
            Arc::clone(&shared.streams),
            limits.streams_global,
            limits.stream_window_bytes,
            limits.binary_payload_bytes,
            Budget {
                memory: Arc::clone(&shared.memory),
                queue: usize::try_from(limits.connection_queue_bytes).unwrap_or(usize::MAX),
                reserve: usize::try_from(limits.control_reserve_bytes).unwrap_or(usize::MAX),
                events: Arc::clone(&queued),
                bulk: Arc::clone(&bulk),
            },
        ))),
        drained: Arc::new(tokio::sync::Notify::new()),
        done,
        commands,
        shared: Arc::clone(&shared),
    };
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    // Events' memory charges, released once their text is written.
    let mut written = Vec::new();
    let mut exit = shared.exiting();
    if exit.borrow().is_some() {
        exit.mark_changed();
    }
    // Once the daemon exits: the close, sent when replies are out or by when.
    let mut closing: Option<(Close, Instant)> = None;
    let close = loop {
        let bulk = connection.streams.lock().expect("streams lock").ready();
        let close = tokio::select! {
            Some(command) = told.recv() => match command {
                Command::Close(close) => Some(close),
                Command::CloseAfterReplies(close) if connection.in_flight == 0 => Some(close),
                Command::CloseAfterReplies(close) => {
                    closing = Some((close, Instant::now() + CLOSING));
                    None
                }
                Command::Event(text, charge) => {
                    connection.queued.fetch_sub(text.len(), Ordering::SeqCst);
                    connection.outbox.push(Message::Text(text.into()));
                    written.push(charge);
                    None
                }
                Command::Wake => None,
            },
            () = ready(()), if bulk => None,
            _ = tick.tick() => {
                connection.stalled();
                None
            }
            Some(done) = finished.recv() => {
                connection.finished(done);
                None
            }
            Ok(()) = exit.changed(), if closing.is_none() => {
                let reason = if *exit.borrow() == Some("retired") { "The daemon retired" } else { "The daemon stopped" };
                closing = Some((Close::new(CloseCode::Normal, reason), Instant::now() + CLOSING));
                None
            }
            message = stream.next(), if closing.is_none() => match message {
                None | Some(Ok(Message::Close(_))) => break None,
                Some(Err(error)) => Some(failed(&error)),
                Some(Ok(Message::Text(text))) => connection.text(text.as_str()),
                Some(Ok(Message::Binary(bytes))) => connection.binary(&bytes),
                Some(Ok(_)) => None,
            },
            () = sleep_until(connection.deadline) => Some(match connection.auth {
                Auth::Waiting => Close::new(CloseCode::Policy, "No initialize within 5 seconds"),
                Auth::Ready(_) => Close::new(CloseCode::Policy, "No ping within 30 seconds"),
            }),
        };
        // Control first, then at most four bulk frames, in turn.
        let frames = connection.streams.lock().expect("streams lock").frames(4);
        if !frames.is_empty() {
            connection.drained.notify_waiters();
        }
        connection.outbox.extend(frames.into_iter().map(|frame| Message::Binary(frame.into())));
        let mut stalled = false;
        for message in connection.outbox.drain(..) {
            if !matches!(tokio::time::timeout(STALL, sink.send(message)).await, Ok(Ok(()))) {
                stalled = true;
                break;
            }
        }
        written.clear();
        if stalled {
            break Some(Close::new(CloseCode::Policy, "Stalled for 10 seconds"));
        }
        if close.is_some() {
            break close;
        }
        if let Some((close, by)) = &closing
            && (connection.in_flight == 0 || Instant::now() >= *by)
        {
            break Some(close.clone());
        }
    };
    if let Some(close) = close {
        let frame = CloseFrame { code: close.code.code().into(), reason: close.reason.into() };
        let _ = tokio::time::timeout(Duration::from_secs(1), sink.send(Message::Close(Some(frame)))).await;
    }
    let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
    match connection.auth {
        Auth::Waiting => shared.release_unauthenticated(),
        Auth::Ready(_) => {
            shared.unregister(&connection.id);
            shared.state.disconnect(&connection.id);
            connection.streams.lock().expect("streams lock").close_all();
            connection.drained.notify_waiters();
            shared.terminals.disconnect(&connection.id);
            shared.files.disconnect(&connection.id);
        }
    }
    shared.release_connection();
}

/// The close a transport error calls for.
fn failed(error: &tungstenite::Error) -> Close {
    match error {
        tungstenite::Error::Capacity(_) => Close::new(CloseCode::TooBig, "Message too large"),
        tungstenite::Error::Utf8(_) => Close::new(CloseCode::InvalidData, "Invalid UTF-8"),
        _ => Close::new(CloseCode::Protocol, "WebSocket protocol error"),
    }
}

fn limit(resource: &str, limit: u32, retry_after_ms: Option<u64>) -> RpcError {
    let mut details = json!({"resource": resource, "limit": limit});
    if let Some(ms) = retry_after_ms {
        details["retryAfterMs"] = ms.into();
    }
    RpcError::app(ErrorKind::Limit, format!("{resource} exceeded")).with_details(details)
}

impl Connection {
    fn send(&mut self, value: &Value) {
        self.outbox.push(Message::Text(value.to_string().into()));
    }

    fn finished(&mut self, done: Done) {
        for id in &done.ids {
            self.ids.complete(id);
        }
        self.in_flight -= done.ids.len();
        self.outbox.push(Message::Text(done.text.into()));
        // A stream's data follows the reply that introduces it.
        self.streams.lock().expect("streams lock").announce(&done.streams);
        // Events a `state.ready` released follow its reply.
        self.shared.state.release(&self.id, &done.ids);
    }

    /// A binary frame: input for an open upload stream, at its next
    /// offset and within credit, or a protocol error.
    fn binary(&self, bytes: &[u8]) -> Option<Close> {
        let Auth::Ready(_) = self.auth else {
            return Some(Close::new(CloseCode::Policy, "Initialize first"));
        };
        let max = usize::try_from(self.shared.limits.binary_payload_bytes).expect("a u32 fits usize");
        let frame = match Frame::decode(bytes, max) {
            Err(error) => return Some(Close::new(error.close_code(), error.to_string())),
            Ok(frame) => frame,
        };
        let incoming = self.streams.lock().expect("streams lock").input(&frame);
        let input = match incoming {
            Ok(Incoming::Terminal(input)) => input,
            Ok(Incoming::Upload { upload, last }) => {
                self.upload(frame.stream, &upload, frame.payload, last);
                return None;
            }
            Err(error) => return Some(Close::new(CloseCode::Protocol, error)),
        };
        input.session.send(Msg::Input {
            connection: self.id.clone(),
            attachment: input.attachment,
            stream: frame.stream,
            offset: frame.offset,
            bytes: frame.payload.to_vec(),
        });
        None
    }

    /// Takes in a file upload's bytes: staged, credited as they are taken,
    /// verified at the final frame.
    fn upload(&self, stream: u32, upload: &Id, bytes: &[u8], last: bool) {
        let Auth::Ready(context) = &self.auth else { return };
        match self.shared.files.uploads.feed(upload, bytes, last) {
            Fed::More => {
                let credit = self.streams.lock().expect("streams lock").upload_credit(stream);
                if let Some(through) = credit {
                    context.outlet.force(event("event.streamCredit", &StreamCredit { stream, through: U64(through) }));
                }
            }
            Fed::Complete { sha256, length } => {
                let complete = StreamComplete { stream, sha256, length: U64(length) };
                context.outlet.force(event("event.streamComplete", &complete));
            }
            Fed::Failed(error) => {
                self.streams.lock().expect("streams lock").close(stream);
                context.outlet.force(event("event.streamFailed", &StreamFailed { stream, error }));
            }
        }
    }

    /// Fails a stream whose bytes will not complete.
    fn fail_stream(&self, stream: u32, error: RpcError) {
        if let Auth::Ready(context) = &self.auth {
            context.outlet.force(event("event.streamFailed", &StreamFailed { stream, error }));
        }
    }

    /// Cancels bulk streams that waited for credit too long, whose sessions
    /// reset the attachment, and uploads that stopped or went unused.
    fn stalled(&self) {
        let stalled = self.streams.lock().expect("streams lock").stalled(Instant::now());
        for (stream, attachment, session) in stalled {
            self.streams.lock().expect("streams lock").close(stream);
            self.drained.notify_waiters();
            match self.shared.terminals.get(&session) {
                Ok(handle) => {
                    handle.send(Msg::Slow { attachment, reason: "stalled" });
                }
                Err(_) => self.fail_stream(stream, RpcError::app(ErrorKind::Cancelled, "No credit for 30 seconds")),
            }
        }
        for stream in self.shared.files.uploads.expire(&self.id, std::time::Instant::now()) {
            self.streams.lock().expect("streams lock").close(stream);
            self.fail_stream(stream, RpcError::app(ErrorKind::Cancelled, "No upload progress for 30 seconds"));
        }
    }

    /// `stream.credit`, `stream.finish` and `stream.cancel` act on this
    /// connection's table at once.
    fn stream_call(&self, request: &Request) -> Option<Response> {
        let call = match Call::decode(&request.method, request.params.clone()) {
            Ok(call) => call,
            Err(error) => return Some(Response::error(Some(request.id.clone()), error)),
        };
        let mut streams = self.streams.lock().expect("streams lock");
        let result = match call {
            Call::StreamCredit(credit) => streams
                .credit(credit.stream, credit.through.0)
                .map(|through| json!(Through { through: scryne_protocol::types::U64(through) })),
            Call::StreamFinish(finish) => {
                streams.finish(finish.stream, &finish.sha256).map(|()| json!(Complete { complete: true }))
            }
            Call::StreamCancel(cancel) => {
                let entry = streams.cancel(cancel.stream);
                drop(streams);
                if let Some(Entry::Up(_)) = &entry {
                    self.shared.files.uploads.cancel(&self.id, cancel.stream);
                }
                if let Some(Entry::Out(out)) = &entry
                    && let Ok(handle) = self.shared.terminals.get(&out.session)
                {
                    handle.send(Msg::Slow { attachment: out.attachment.clone(), reason: "cancelled" });
                }
                Ok(json!(Cancelled { cancelled: entry.is_some() }))
            }
            _ => return None,
        };
        self.drained.notify_waiters();
        Some(match result {
            Ok(value) => Response::ok(request.id.clone(), value),
            Err(error) => Response::error(Some(request.id.clone()), error),
        })
    }

    fn text(&mut self, text: &str) -> Option<Close> {
        let bounds = self.shared.limits.wire();
        let (batch, items) = match decode_inbound(text, bounds) {
            Inbound::Close(close) => return Some(close),
            Inbound::Reply(response) => {
                self.send(&response.to_value());
                if let Auth::Waiting = self.auth {
                    return Some(Close::new(CloseCode::Policy, "Initialize first"));
                }
                return self.charge_request(false);
            }
            Inbound::Items { batch, items } => (batch, items),
        };
        if let Auth::Waiting = self.auth {
            return self.initialize(batch, items);
        }
        // Reuse of any ID in the message closes before anything in it runs.
        for item in &items {
            if let Item::Request(request) = item
                && !self.ids.begin(&request.id)
            {
                return Some(Close::new(CloseCode::Policy, format!("Request ID {} reused", request.id.as_str())));
            }
        }
        let mut replies: Vec<Reply> = Vec::new();
        for item in items {
            match item {
                Item::Notification(_) => {
                    if !self.control.take(Instant::now()) {
                        return Some(Close::new(CloseCode::Policy, "Control rate exceeded"));
                    }
                }
                Item::Invalid(response) => {
                    if let Some(close) = self.charge_request(false) {
                        return Some(close);
                    }
                    replies.push(Reply::Now(response));
                }
                Item::Request(request) => match self.admit(request) {
                    Ok(reply) => replies.push(reply),
                    Err(close) => return Some(close),
                },
            }
        }
        self.dispatch(batch, replies);
        None
    }

    /// Charges the request or control bucket; closes on control exhaustion
    /// and on a second's worth of refused requests.
    fn charge_request(&mut self, control: bool) -> Option<Close> {
        let now = Instant::now();
        if control {
            return (!self.control.take(now)).then(|| Close::new(CloseCode::Policy, "Control rate exceeded"));
        }
        if self.requests.take(now) {
            self.strikes = 0;
            None
        } else {
            self.strikes += 1;
            (self.strikes > self.shared.limits.requests_per_second)
                .then(|| Close::new(CloseCode::Policy, "Request rate exceeded repeatedly"))
        }
    }

    /// Rate, state and in-flight checks for one request.
    fn admit(&mut self, request: Request) -> Result<Reply, Close> {
        let Auth::Ready(context) = &self.auth else { unreachable!("admit runs after initialize") };
        let context = context.clone();
        let id = request.id.clone();
        let control = class(&request.method) == Some(Class::Control);
        let charged = self.requests.ready(Instant::now()) || control;
        if let Some(close) = self.charge_request(control) {
            return Err(close);
        }
        if !charged {
            let wait = self.requests.wait_ms();
            return Ok(Reply::Done(id, limit("requestsPerSecond", self.shared.limits.requests_per_second, Some(wait))));
        }
        if request.method == "connection.initialize" {
            let error = RpcError::app(ErrorKind::InvalidState, "Already initialized");
            return Ok(Reply::Done(id, error));
        }
        if request.method == "connection.ping" {
            self.deadline = Instant::now() + HEARTBEAT;
        }
        if request.method.starts_with("stream.")
            && let Some(response) = self.stream_call(&request)
        {
            self.ids.complete(&id);
            return Ok(Reply::Now(response));
        }
        let per_connection = usize::try_from(self.shared.limits.requests_per_connection).unwrap_or(usize::MAX);
        if self.in_flight >= per_connection {
            return Ok(Reply::Done(
                id,
                limit("requestsPerConnection", self.shared.limits.requests_per_connection, None),
            ));
        }
        self.in_flight += 1;
        Ok(Reply::Run(request, Box::new(context), Instant::now()))
    }

    /// Runs admitted requests and sends their replies: a batch as one array
    /// after every member finishes.
    fn dispatch(&mut self, batch: bool, replies: Vec<Reply>) {
        if replies.is_empty() {
            return;
        }
        let mut ids = Vec::new();
        let mut futures = Vec::new();
        for reply in replies {
            match reply {
                Reply::Now(response) => futures.push(Either::Left(ready(response))),
                Reply::Done(id, error) => {
                    self.ids.complete(&id);
                    futures.push(Either::Left(ready(Response::error(Some(id), error))));
                }
                Reply::Run(request, context, received) => {
                    ids.push(request.id.clone());
                    let shared = Arc::clone(&self.shared);
                    futures.push(Either::Right(async move {
                        let Some(_slot) = shared.request_slot() else {
                            let error = limit("requestsGlobal", shared.limits.requests_global, None);
                            return Response::error(Some(request.id), error);
                        };
                        // A request that panics is answered as an internal
                        // error; its slot and in-flight count are still freed.
                        let id = request.id.clone();
                        let answered = AssertUnwindSafe(dispatch::request(&shared, &context, request, received));
                        answered.catch_unwind().await.unwrap_or_else(|_| {
                            crate::log!("a request handler panicked; answered as an internal error");
                            Response::error(Some(id), RpcError::standard(-32603, "The request failed in the daemon"))
                        })
                    }));
                }
            }
        }
        let done = self.done.clone();
        tokio::spawn(async move {
            let responses = join_all(futures).await;
            let mut streams = Vec::new();
            for response in &responses {
                if let Ok(result) = &response.outcome {
                    super::streams::introduced(result, &mut streams);
                }
            }
            let text = if batch {
                Value::Array(responses.iter().map(Response::to_value).collect()).to_string()
            } else {
                responses[0].to_value().to_string()
            };
            let _ = done.send(Done { ids, text, streams });
        });
    }

    /// The only thing an unauthenticated connection may send: one
    /// `connection.initialize` request.
    fn initialize(&mut self, batch: bool, items: Vec<Item>) -> Option<Close> {
        let mut items = items.into_iter();
        let request = match (batch, items.next(), items.next()) {
            (false, Some(Item::Request(request)), None) if request.method == "connection.initialize" => request,
            (false, Some(Item::Request(request)), None) => {
                let error = RpcError::app(ErrorKind::InvalidState, "Initialize first");
                self.send(&Response::error(Some(request.id), error).to_value());
                return Some(Close::new(CloseCode::Policy, "Initialize first"));
            }
            (false, Some(Item::Invalid(response)), None) => {
                self.send(&response.to_value());
                return Some(Close::new(CloseCode::Policy, "Initialize first"));
            }
            _ => return Some(Close::new(CloseCode::Policy, "Initialize first, alone")),
        };
        self.ids.begin(&request.id);
        let id = request.id.clone();
        let outcome = dispatch::initialize(&self.shared, self.peer, &self.id, request);
        self.ids.complete(&id);
        match outcome {
            Ok((result, credential_id)) => {
                self.send(&Response::ok(id, result).to_value());
                let outlet = Outlet::with_budget(
                    self.commands.clone(),
                    Arc::clone(&self.queued),
                    Arc::clone(&self.bulk),
                    usize::try_from(self.shared.limits.connection_queue_bytes).unwrap_or(usize::MAX),
                    Arc::clone(&self.shared.memory),
                );
                self.shared.register(&self.id, &credential_id, self.commands.clone(), outlet.clone());
                self.shared.release_unauthenticated();
                let conn = Conn {
                    id: self.id.clone(),
                    commands: self.commands.clone(),
                    outlet: outlet.clone(),
                    streams: Arc::clone(&self.streams),
                    drained: Arc::clone(&self.drained),
                };
                self.auth = Auth::Ready(Context { connection_id: self.id.clone(), credential_id, outlet, conn });
                self.deadline = Instant::now() + HEARTBEAT;
                None
            }
            Err(error) => {
                self.send(&Response::error(Some(id), error).to_value());
                Some(Close::new(CloseCode::Policy, "Initialize refused"))
            }
        }
    }
}

enum Reply {
    /// A reply decided while reading the message.
    Now(Response),
    /// An admitted request refused before dispatch.
    Done(Id, RpcError),
    /// An admitted request to dispatch.
    Run(Request, Box<Context>, Instant),
}
