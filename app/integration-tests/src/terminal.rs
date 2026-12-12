//! The terminal driver: a program run as a terminal session of a temporary
//! `scryned` at a given size, its screen read back as the daemon's rows
//! with their attributes, and keys, pastes, mouse reports and resizes sent
//! to it as a terminal sends them.
//!
//! A thread holds one connection to the host daemon: it creates the
//! session, attaches, keeps a replica of the screen from the checkpoint and
//! the output updates, and attaches again when the daemon resets the
//! attachment (a resize does). The connection is synchronized, so typing
//! acquires a free terminal as a client's typing does.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use scry::native::{Endpoint, Session, Woke, describe};
use scryne_client::connection::Config;
use scryne_client::input::{Frame as InputFrame, Input};
use scryne_client::sync::View;
use scryne_client::terminal::{Output, Replica};
use scryne_protocol::events::DaemonEvent;
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{Accepted, Attachment, ClientInfo, ClientKind, ClientProfile, RowsPage, Subscribed};
use scryne_protocol::rows::CORE_KINDS;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Control, Id, OperationState, Size, U64};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::World;
use crate::keys::{self, Button, Key, Pointer};
use crate::shot::Shot;

/// How long a wait for the screen lasts before the test fails.
const WAIT: Duration = Duration::from_secs(30);
/// How long a screen stays unchanged before a wait takes it as a whole frame.
const SETTLED: Duration = Duration::from_millis(100);
/// The longest a wait waits for the screen to stop changing.
const SETTLING: Duration = Duration::from_secs(2);
/// The pause between keys sent one by one, so a program reads each alone
/// (a lone Esc is not the start of an Alt sequence).
const BETWEEN_KEYS: Duration = Duration::from_millis(30);

/// What the session runs.
pub struct Launch {
    pub argv: Vec<String>,
    /// Set on top of the host daemon's launch environment.
    pub env: Vec<(String, String)>,
    /// The working directory, registered as a root of the host daemon.
    pub cwd: PathBuf,
    pub cols: u16,
    pub rows: u16,
}

/// How a driver starts: a new session, or an attachment to one that runs.
enum Start {
    Launch(Launch),
    /// The session's ID, and the size its control is taken and kept at.
    Hold(Id, Size),
}

/// A terminal session of a host daemon, driven by a test.
pub struct Tty {
    asks: Option<mpsc::UnboundedSender<Ask>>,
    kept: Arc<Mutex<Kept>>,
    thread: Option<JoinHandle<()>>,
    /// The session's ID on the host daemon.
    pub session_id: String,
}

/// What the driver's thread shares with the test.
#[derive(Default)]
struct Kept {
    replica: Option<Replica>,
    /// Checkpoints taken in: each attachment's first screen.
    screens: u64,
    limitations: Vec<String>,
    /// The program's output ended.
    exited: bool,
    /// Why the driver stopped, or a refusal it met.
    failed: Option<String>,
}

enum Ask {
    Input(Vec<u8>),
    Resize(Size, std::sync::mpsc::Sender<Result<(), String>>),
}

impl Tty {
    /// Starts `launch` in a session of `host`'s daemon, which must answer,
    /// and returns once its first screen is in.
    pub fn start(host: &World, launch: Launch) -> Self {
        Self::begin(host, Start::Launch(launch))
    }

    /// Attaches to `world`'s session `session_id` as another client would,
    /// takes control of it at `cols` by `rows`, and keeps control, renewing
    /// its lease every second by resizing to that size, until dropped:
    /// every other client's resize is refused meanwhile.
    pub fn hold(world: &World, session_id: &str, cols: u16, rows: u16) -> Self {
        let id: Id = serde_json::from_value(json!(session_id)).expect("a session ID");
        let size = Size { cols: u32::from(cols), rows: u32::from(rows) };
        let tty = Self::begin(world, Start::Hold(id, size));
        tty.wait_until(&format!("the held session at {cols}x{rows}"), |shot| shot.size() == (cols, rows));
        tty
    }

    fn begin(host: &World, how: Start) -> Self {
        let descriptor = host.descriptor();
        let endpoint = Endpoint::pinned(&descriptor.url, descriptor.spki_sha256);
        let config = config(descriptor.workspace_id, host.mint());
        let kept = Arc::new(Mutex::new(Kept::default()));
        let (asks, mut asked) = mpsc::unbounded_channel();
        let (started, start) = std::sync::mpsc::channel();
        let shared = Arc::clone(&kept);
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(run(endpoint, config, how, shared, &mut asked, started));
        });
        let started = start.recv().expect("the terminal driver ended before the session started");
        let session_id = started.unwrap_or_else(|error| panic!("the terminal session did not start: {error}"));
        let tty = Self { asks: Some(asks), kept, thread: Some(thread), session_id };
        tty.wait_until("the session's first screen", |_| true);
        tty
    }

    /// The screen now; panics if there is none yet.
    pub fn shot(&self) -> Shot {
        self.current().unwrap_or_else(|| panic!("no screen yet"))
    }

    fn current(&self) -> Option<Shot> {
        self.kept.lock().unwrap().replica.as_ref().map(|replica| Shot { screen: replica.screen.clone() })
    }

    /// What the daemon says this terminal does not support.
    pub fn limitations(&self) -> Vec<String> {
        self.kept.lock().unwrap().limitations.clone()
    }

    /// Whether the program's output has ended.
    pub fn exited(&self) -> bool {
        self.kept.lock().unwrap().exited
    }

    fn send(&self, bytes: Vec<u8>) {
        if let Some(failed) = &self.kept.lock().unwrap().failed {
            panic!("the terminal driver failed: {failed}");
        }
        self.asks.as_ref().unwrap().send(Ask::Input(bytes)).expect("the terminal driver is running");
    }

    /// Bytes as the terminal would send them, unchanged.
    pub fn write(&self, bytes: &[u8]) {
        self.send(bytes.to_vec());
    }

    /// Text typed at the keyboard, in one write.
    pub fn type_text(&self, text: &str) {
        self.send(text.as_bytes().to_vec());
    }

    pub fn key(&self, key: Key) {
        let modes = self.shot().screen.modes;
        self.send(key.bytes(&modes));
        std::thread::sleep(BETWEEN_KEYS);
    }

    /// Keys pressed one after another.
    pub fn keys(&self, keys: &[Key]) {
        for &key in keys {
            self.key(key);
        }
    }

    /// Pasted text, bracketed when the program asked for it.
    pub fn paste(&self, text: &str) {
        let modes = self.shot().screen.modes;
        self.send(keys::paste(text, &modes));
    }

    /// One mouse report at the 0-based cell `(col, row)`.
    pub fn pointer(&self, pointer: Pointer, (col, row): (u16, u16)) {
        self.send(keys::sgr(pointer, col, row));
        std::thread::sleep(BETWEEN_KEYS);
    }

    pub fn click(&self, at: (u16, u16)) {
        self.pointer(Pointer::Press(Button::Left), at);
        self.pointer(Pointer::Release(Button::Left), at);
    }

    pub fn right_click(&self, at: (u16, u16)) {
        self.pointer(Pointer::Press(Button::Right), at);
        self.pointer(Pointer::Release(Button::Right), at);
    }

    /// The wheel turned `turns` notches: up when positive, down when
    /// negative.
    pub fn wheel(&self, at: (u16, u16), turns: i32) {
        let pointer = if turns > 0 { Pointer::WheelUp } else { Pointer::WheelDown };
        for _ in 0..turns.unsigned_abs() {
            self.pointer(pointer, at);
        }
    }

    /// The pointer moved to `at` with no button held.
    pub fn hover(&self, at: (u16, u16)) {
        self.pointer(Pointer::Move, at);
    }

    /// Pressed at `from`, moved through each cell of `path` and released at
    /// its last.
    pub fn drag(&self, from: (u16, u16), path: &[(u16, u16)]) {
        self.pointer(Pointer::Press(Button::Left), from);
        for &at in path {
            self.pointer(Pointer::Drag(Button::Left), at);
        }
        self.pointer(Pointer::Release(Button::Left), path.last().copied().unwrap_or(from));
    }

    /// Resizes the terminal as a window resize does, and waits for the
    /// screen at the new size.
    pub fn resize(&self, cols: u16, rows: u16) {
        let size = Size { cols: u32::from(cols), rows: u32::from(rows) };
        let (done, outcome) = std::sync::mpsc::channel();
        self.asks.as_ref().unwrap().send(Ask::Resize(size, done)).expect("the terminal driver is running");
        let resized = outcome.recv().expect("the terminal driver ended while resizing");
        resized.unwrap_or_else(|error| panic!("resizing to {cols}x{rows} failed: {error}"));
        self.wait_until(&format!("the screen at {cols}x{rows}"), |shot| shot.size() == (cols, rows));
    }

    /// Waits until `done` holds for the screen; the failure names `what`
    /// and shows the screen. The screen returned is a whole frame: `ConPTY`
    /// passes a program's frame on in pieces, so once `done` holds the
    /// screen is read again until it stops changing.
    pub fn wait_until(&self, what: &str, done: impl Fn(&Shot) -> bool) -> Shot {
        let deadline = Instant::now() + WAIT;
        loop {
            let shot = self.current();
            if let Some(shot) = &shot
                && done(shot)
            {
                return self.settled(shot.clone(), &done);
            }
            let failed = self.kept.lock().unwrap().failed.clone();
            let screen = shot.map_or_else(|| "(no screen yet)".to_string(), |shot| shot.text());
            if let Some(failed) = failed {
                panic!("waiting for {what}, the terminal driver failed: {failed}\nThe screen:\n{screen}");
            }
            assert!(Instant::now() < deadline, "waited {} s for {what}; the screen:\n{screen}", WAIT.as_secs());
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// The screen once it has not changed for [`SETTLED`], or after
    /// [`SETTLING`] the last for which `done` still held.
    fn settled(&self, mut last: Shot, done: &impl Fn(&Shot) -> bool) -> Shot {
        let (until, mut since) = (Instant::now() + SETTLING, Instant::now());
        while Instant::now() < until && since.elapsed() < SETTLED {
            std::thread::sleep(Duration::from_millis(10));
            match self.current() {
                Some(now) if now != last && done(&now) => (last, since) = (now, Instant::now()),
                Some(now) if now != last => return last,
                _ => {}
            }
        }
        last
    }

    /// Waits until `text` is anywhere on the screen.
    pub fn wait_for(&self, text: &str) -> Shot {
        self.wait_until(&format!("{text:?} on the screen"), |shot| shot.contains(text))
    }

    /// Waits until `text` starts at column `col` of row `row`.
    pub fn wait_for_at(&self, (col, row): (u16, u16), text: &str) -> Shot {
        self.wait_until(&format!("{text:?} at column {col} of row {row}"), |shot| shot.has_at(col, row, text))
    }

    /// Where a menu's entry `label` is once the menu draws it: a cell above
    /// the status line where `before`, the screen as it was before the menu
    /// opened, did not show it. The status line's notices (`Ended …;
    /// Resume agent or shell starts it again`) and the rows a menu opens
    /// over (`+ New agent here`) can name the same command before the menu
    /// is drawn, and a click there does something else.
    pub fn menu_entry(&self, before: &Shot, label: &str) -> (u16, u16) {
        let old = before.find_all(label);
        let entry =
            |shot: &Shot| shot.find_all(label).into_iter().find(|at| at.1 + 1 < shot.size().1 && !old.contains(at));
        let shot = self.wait_until(&format!("{label:?} in a menu"), |shot| entry(shot).is_some());
        entry(&shot).expect("waited for")
    }

    /// Waits until `text` is nowhere on the screen.
    pub fn wait_gone(&self, text: &str) -> Shot {
        self.wait_until(&format!("{text:?} to leave the screen"), |shot| !shot.contains(text))
    }

    /// Checkpoints taken in so far: one per attachment.
    pub fn screens(&self) -> u64 {
        self.kept.lock().unwrap().screens
    }
}

impl Drop for Tty {
    fn drop(&mut self) {
        drop(self.asks.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn config(workspace_id: Id, secret: String) -> Config {
    Config {
        workspace_id,
        client: ClientInfo {
            installation_id: scryned::server::new_id(),
            instance_id: scryned::server::new_id(),
            name: "scryne integration tests".into(),
            version: "0".into(),
            kind: ClientKind::Cli,
            profile: ClientProfile::Light,
        },
        secret,
    }
}

/// Why a call failed: control changed (with the control now), or anything
/// else.
enum Refused {
    Conflict(Control),
    Other(String),
}

impl Refused {
    fn of(error: &RpcError) -> Self {
        let control = error
            .data
            .as_ref()
            .filter(|data| data.kind == ErrorKind::Conflict)
            .and_then(|data| data.details.as_ref()?.get("control").cloned())
            .and_then(|control| serde_json::from_value(control).ok());
        match control {
            Some(control) => Self::Conflict(control),
            None => Self::Other(error.message.clone()),
        }
    }

    fn message(self) -> String {
        match self {
            Self::Conflict(control) => format!("control changed: {control:?}"),
            Self::Other(message) => message,
        }
    }
}

/// A query's result.
async fn query(session: &mut Session, method: &str, params: Value) -> Result<Value, String> {
    match session.call(method, params).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(format!("{method}: {}", error.message)),
        Err(lost) => Err(format!("{method}: {}", describe(&lost))),
    }
}

/// A mutation's value once it has succeeded.
async fn mutate(session: &mut Session, method: &str, mut params: Value) -> Result<Value, Refused> {
    params["operationId"] = json!(scryned::server::new_id());
    params["deadlineMs"] = json!(10_000);
    let accepted = match session.call(method, params).await {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => return Err(Refused::of(&error)),
        Err(lost) => return Err(Refused::Other(format!("{method}: {}", describe(&lost)))),
    };
    let Accepted { operation } = serde_json::from_value(accepted)
        .map_err(|error| Refused::Other(format!("{method}: an unreadable reply: {error}")))?;
    match (operation.state, operation.error) {
        (OperationState::Succeeded, _) => Ok(operation.value.unwrap_or_default()),
        (_, Some(error)) => Err(Refused::of(&error)),
        (state, None) => Err(Refused::Other(format!("{method} ended {state:?}"))),
    }
}

/// The driver's thread: create the session, then keep its screen.
async fn run(
    endpoint: Endpoint,
    config: Config,
    start: Start,
    kept: Arc<Mutex<Kept>>,
    asks: &mut mpsc::UnboundedReceiver<Ask>,
    started: std::sync::mpsc::Sender<Result<String, String>>,
) {
    let mut session = match Session::open(&endpoint, config).await {
        Ok(session) => session,
        Err(error) => {
            let _ = started.send(Err(format!("connecting to the host daemon: {error}")));
            return;
        }
    };
    let (session_id, hold) = match start {
        Start::Launch(launch) => match create(&mut session, &launch).await {
            Ok(session_id) => (session_id, None),
            Err(error) => {
                let _ = started.send(Err(error));
                session.close().await;
                return;
            }
        },
        Start::Hold(session_id, size) => (session_id, Some(size)),
    };
    let _ = started.send(Ok(session_id.as_str().to_string()));
    let mut driver = Driver { session, session_id, kept, attached: None, generation: 0, hold, renewed: None };
    if let Err(error) = driver.drive(asks).await {
        driver.kept.lock().unwrap().failed.get_or_insert(error);
    }
    driver.session.close().await;
}

/// Synchronizes the core kinds, as a mutation of shared state needs, and
/// as input that acquires a free terminal needs: a snapshot, every page,
/// ready. Later state events are not followed.
async fn sync(session: &mut Session) -> Result<(), String> {
    let incarnation = session.initialized().incarnation.clone();
    let mut view = View::new(CORE_KINDS);
    let subscribed: Subscribed =
        serde_json::from_value(query(session, "state.subscribe", view.subscribe_params(&incarnation)).await?)
            .map_err(|error| format!("state.subscribe: {error}"))?;
    let mut cursor: Option<Id> = None;
    let resumed = view.subscribed(&incarnation, &subscribed);
    let sequence = loop {
        if let Some(sequence) = resumed {
            break sequence;
        }
        let mut params = json!({"snapshotId": subscribed.snapshot_id, "limit": 200});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page: RowsPage = serde_json::from_value(query(session, "state.page", params).await?)
            .map_err(|error| format!("state.page: {error}"))?;
        match view.page(page) {
            Ok(Some(next)) => cursor = Some(next),
            Ok(None) => return Err("a snapshot page without a cursor".into()),
            Err(sequence) => break sequence,
        }
    };
    let params = json!({"subscriptionId": subscribed.subscription_id, "sequence": U64(sequence)});
    query(session, "state.ready", params).await?;
    Ok(())
}

/// Registers the working directory as a root and starts the session.
async fn create(session: &mut Session, launch: &Launch) -> Result<Id, String> {
    sync(session).await?;
    // Without the `\\?\` prefix Windows canonical paths carry.
    let cwd = launch.cwd.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let root = mutate(session, "root.add", json!({"nativePath": cwd})).await.map_err(Refused::message)?;
    let root_id = root["row"]["id"].clone();
    let workspace_id = session.initialized().workspace_id.clone();
    let env: serde_json::Map<String, Value> =
        launch.env.iter().map(|(name, value)| (name.clone(), Value::String(value.clone()))).collect();
    let params = json!({
        "projectId": null,
        "cwd": {"workspaceId": workspace_id, "rootId": root_id, "segments": []},
        "size": {"cols": launch.cols, "rows": launch.rows},
        "meta": {},
        "argv": launch.argv,
        "env": env,
    });
    let created = mutate(session, "terminal.create", params).await.map_err(Refused::message)?;
    serde_json::from_value(created["sessionId"].clone()).map_err(|error| format!("terminal.create: {error}"))
}

/// One attachment's streams and what has come through them.
struct Attached {
    attachment: Attachment,
    checkpoint: Vec<u8>,
    checkpoint_credit: u64,
    output: Output,
    consumed: u64,
    credited: u64,
    input: Input,
    /// The daemon was told the checkpoint is in: the attachment is ready.
    ready: bool,
}

struct Driver {
    session: Session,
    session_id: Id,
    kept: Arc<Mutex<Kept>>,
    attached: Option<Attached>,
    /// The control generation last seen.
    generation: u64,
    /// The size a held session's control is kept at.
    hold: Option<Size>,
    /// When the held control was last taken or renewed.
    renewed: Option<Instant>,
}

/// How often a held session's lease is renewed: well inside its five
/// seconds.
const RENEW: Duration = Duration::from_secs(1);

fn widen(n: u32) -> u64 {
    u64::from(n)
}

fn length(n: usize) -> u64 {
    u64::try_from(n).expect("a length fits u64")
}

fn bound(n: u32) -> usize {
    usize::try_from(n).expect("a u32 fits usize")
}

impl Driver {
    async fn drive(&mut self, asks: &mut mpsc::UnboundedReceiver<Ask>) -> Result<(), String> {
        self.attach().await?;
        loop {
            if self.frames().await? || self.events() {
                self.attach().await?;
                continue;
            }
            self.send_input().await?;
            if self.attached.as_ref().is_some_and(|attached| attached.ready) {
                self.keep_holding().await?;
            }
            match self.session.wait(asks, Duration::from_millis(50)).await {
                Err(lost) => return Err(format!("the host daemon's connection: {}", describe(&lost))),
                Ok(Woke::Daemon) => {}
                Ok(Woke::Other(None)) => return Ok(()),
                Ok(Woke::Other(Some(Ask::Input(bytes)))) => {
                    let attached = self.attached.as_mut().expect("attached");
                    if let Some(notice) = attached.input.push(&bytes) {
                        return Err(format!("input was not kept: {notice:?}"));
                    }
                }
                Ok(Woke::Other(Some(Ask::Resize(size, done)))) => {
                    let _ = done.send(self.resize(size).await);
                }
            }
        }
    }

    /// Attaches, replacing this connection's earlier attachment.
    async fn attach(&mut self) -> Result<(), String> {
        let limits = self.session.initialized().limits.clone();
        let window = widen(limits.stream_window_bytes);
        let params = json!({"sessionId": self.session_id, "credit": U64(window)});
        let attachment: Attachment = serde_json::from_value(query(&mut self.session, "terminal.attach", params).await?)
            .map_err(|error| format!("terminal.attach: {error}"))?;
        self.generation = attachment.control.generation.0;
        self.kept.lock().unwrap().limitations.clone_from(&attachment.limitations);
        self.attached = Some(Attached {
            checkpoint: Vec::new(),
            checkpoint_credit: window,
            output: Output::new(bound(limits.terminal_update_bytes)),
            consumed: 0,
            credited: 0,
            input: Input::new(
                bound(limits.client_held_input_bytes),
                bound(limits.terminal_input_bytes),
                widen(limits.terminal_input_queue_bytes),
            ),
            ready: false,
            attachment,
        });
        Ok(())
    }

    /// A call about the attachment; true when the daemon has already
    /// dropped it, so attaching again is the answer.
    async fn attachment_call(&mut self, method: &str, params: Value) -> Result<bool, String> {
        match self.session.call(method, params).await {
            Ok(Ok(_)) => Ok(false),
            Ok(Err(error)) if error.data.as_ref().is_some_and(|data| data.kind == ErrorKind::NotFound) => Ok(true),
            Ok(Err(error)) => Err(format!("{method}: {}", error.message)),
            Err(lost) => Err(format!("{method}: {}", describe(&lost))),
        }
    }

    /// Takes in the frames that arrived; true when the attachment must be
    /// made again.
    async fn frames(&mut self) -> Result<bool, String> {
        let limits = self.session.initialized().limits.clone();
        let (max, window) = (bound(limits.binary_payload_bytes), widen(limits.stream_window_bytes));
        while let Some(bytes) = self.session.frames.pop_front() {
            let frame = Frame::decode(&bytes, max).map_err(|error| format!("a bad frame: {error:?}"))?;
            let attached = self.attached.as_mut().expect("attached");
            let checkpoint = attached.attachment.checkpoint.as_ref().map(|descriptor| descriptor.stream);
            if Some(frame.stream) == checkpoint {
                attached.checkpoint.extend_from_slice(frame.payload);
                let received = length(attached.checkpoint.len());
                if received + window / 2 > attached.checkpoint_credit && !frame.last {
                    attached.checkpoint_credit = received + window;
                    let credit = json!({"stream": frame.stream, "through": U64(attached.checkpoint_credit)});
                    if self.attachment_call("stream.credit", credit).await? {
                        return Ok(true);
                    }
                }
                if frame.last && self.ready(window).await? {
                    return Ok(true);
                }
            } else if frame.stream == attached.attachment.output.stream {
                attached.consumed += length(frame.payload.len());
                let updates = attached.output.push(frame.payload).map_err(|error| error.to_string())?;
                {
                    let mut kept = self.kept.lock().unwrap();
                    if let Some(replica) = kept.replica.as_mut() {
                        for update in &updates {
                            replica.apply(update).map_err(|error| error.to_string())?;
                        }
                    }
                    if frame.last {
                        kept.exited = true;
                    }
                }
                if !frame.last && attached.consumed + window / 2 > attached.credited {
                    attached.credited = attached.consumed + window;
                    let credit = json!({"stream": frame.stream, "through": U64(attached.credited)});
                    if self.attachment_call("stream.credit", credit).await? {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    /// The checkpoint is whole: verify it, keep it as the screen, say
    /// ready and open output credit. True when the daemon reset the
    /// attachment meanwhile.
    async fn ready(&mut self, window: u64) -> Result<bool, String> {
        let attached = self.attached.as_mut().expect("attached");
        let descriptor = attached.attachment.checkpoint.clone().expect("a checkpoint stream");
        let (Some(total), Some(digest)) = (descriptor.length, descriptor.sha256) else {
            return Err("a checkpoint without a length and digest".into());
        };
        let replica = Replica::from_checkpoint(&attached.checkpoint, total.0, &digest, attached.attachment.sequence.0)
            .map_err(|error| format!("the checkpoint is unusable: {error}"))?;
        attached.checkpoint.clear();
        let ready = json!({"attachmentId": attached.attachment.attachment_id,
            "checkpointId": attached.attachment.checkpoint_id, "sequence": attached.attachment.sequence});
        let output = attached.attachment.output.stream;
        {
            let mut kept = self.kept.lock().unwrap();
            kept.replica = Some(replica.keeping(0));
            kept.screens += 1;
        }
        let finish = json!({"stream": descriptor.stream, "sha256": digest});
        if self.attachment_call("stream.finish", finish).await? || self.attachment_call("terminal.ready", ready).await?
        {
            return Ok(true);
        }
        let attached = self.attached.as_mut().expect("attached");
        attached.input.ready();
        attached.ready = true;
        attached.credited = window;
        self.attachment_call("stream.credit", json!({"stream": output, "through": U64(window)})).await
    }

    /// Applies the events that arrived; true when the attachment was reset.
    fn events(&mut self) -> bool {
        let attached = self.attached.as_mut().expect("attached");
        let this = attached.attachment.attachment_id.clone();
        let mine = |id: &Id| id == &this;
        while let Some(event) = self.session.events.pop_front() {
            match event {
                DaemonEvent::InputDelivered(event) if mine(&event.attachment_id) => {
                    let _ = attached.input.delivered(event.offset.0, widen(event.length));
                }
                DaemonEvent::InputRefused(event) if mine(&event.attachment_id) => {
                    let failed = format!("the daemon refused {} typed bytes: {:?}", event.length, event.reason);
                    self.kept.lock().unwrap().failed.get_or_insert(failed);
                    let _ = attached.input.refused(event.offset.0, widen(event.length), "refused");
                }
                DaemonEvent::StreamCredit(event) if event.stream == attached.attachment.input.stream => {
                    attached.input.credit(event.through.0);
                }
                DaemonEvent::TerminalReset(event) if mine(&event.attachment_id) => return true,
                _ => {}
            }
        }
        false
    }

    /// Sends the input that may go out.
    async fn send_input(&mut self) -> Result<(), String> {
        let attached = self.attached.as_mut().expect("attached");
        let stream = attached.attachment.input.stream;
        for InputFrame { offset, bytes } in attached.input.frames() {
            let frame = Frame { stream, offset, last: false, payload: &bytes };
            self.session.send_frame(frame.encode()).await.map_err(|lost| describe(&lost))?;
        }
        Ok(())
    }

    /// For a held session: takes control at its size once attached, then
    /// renews the lease every [`RENEW`] by resizing to that size, which
    /// changes nothing else.
    async fn keep_holding(&mut self) -> Result<(), String> {
        let Some(size) = self.hold else { return Ok(()) };
        let Some(renewed) = self.renewed else {
            self.resize(size).await?;
            self.renewed = Some(Instant::now());
            return Ok(());
        };
        if renewed.elapsed() < RENEW {
            return Ok(());
        }
        let attachment_id = self.attached.as_ref().expect("attached").attachment.attachment_id.clone();
        let params = json!({"attachmentId": attachment_id, "expectedGeneration": U64(self.generation), "size": size});
        mutate(&mut self.session, "terminal.resize", params)
            .await
            .map_err(|refused| format!("renewing the held control: {}", refused.message()))?;
        self.renewed = Some(Instant::now());
        Ok(())
    }

    /// Takes control with a new size, as a deliberate resize does: the
    /// terminal is free or this connection holds it, since typing (on this
    /// synchronized connection) acquires a free terminal.
    async fn resize(&mut self, size: Size) -> Result<(), String> {
        let attachment_id = self.attached.as_ref().expect("attached").attachment.attachment_id.clone();
        for _ in 0..3 {
            let params = json!({"attachmentId": attachment_id, "expectedGeneration": U64(self.generation),
                "size": size});
            match mutate(&mut self.session, "terminal.takeControl", params).await {
                Ok(value) => {
                    let control: Control = serde_json::from_value(value["control"].clone())
                        .map_err(|error| format!("terminal.takeControl: {error}"))?;
                    self.generation = control.generation.0;
                    return Ok(());
                }
                Err(Refused::Conflict(control)) => self.generation = control.generation.0,
                Err(Refused::Other(message)) => return Err(format!("terminal.takeControl: {message}")),
            }
        }
        Err("terminal.takeControl: control kept changing".into())
    }
}
