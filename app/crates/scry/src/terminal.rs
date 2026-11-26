//! `scry ls`, `new`, `attach`, `resume`, `rename`, `end` and `remove`.
//! `attach` puts the local terminal in raw mode, draws the daemon's
//! canonical screen from a verified checkpoint and the updates after it,
//! and sends keystrokes as input; `Ctrl+]` detaches.

use std::fmt::Write as _;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Component, Path};
use std::time::Duration;

use scryne_client::input::{Frame as InputFrame, Input, Notice};
use scryne_client::terminal::{Output, Replica};
use scryne_protocol::events::DaemonEvent;
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::Attachment;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::screen::{Color, RowData, Run, Screen, flags};
use scryne_protocol::types::{Id, Name, Row, U64};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::native::Woke;
use crate::run::{Connected, Context, Error, Result, connect_to};
use crate::tty::{self, Cells};

/// The key that detaches: `Ctrl+]`.
pub const DETACH: u8 = 0x1d;

fn id(text: &str) -> Result<Id> {
    Id::new(text).map_err(|_| Error::Usage(format!("{text} is not an ID")))
}

fn text<'a>(row: &'a Row, key: &str) -> &'a str {
    row.value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// One line per session: ID, revision, state, control, name, project.
fn session_line(row: &Row) -> String {
    let control = if row.value["control"]["holder"].is_string() { "held" } else { "free" };
    let name = [text(row, "label"), text(row, "title")]
        .into_iter()
        .find(|name| !name.is_empty())
        .map_or_else(|| row.value["argv"][0].as_str().unwrap_or_default().to_string(), str::to_string);
    let state = match (text(row, "state"), &row.value["exit"]) {
        ("exited", exit) if exit["code"].is_number() => format!("exited:{}", exit["code"]),
        ("exited", exit) if exit["signal"].is_string() => format!("exited:{}", exit["signal"].as_str().unwrap_or("")),
        (state, _) => state.to_string(),
    };
    let project = text(row, "projectId");
    format!("{}\t{}\t{state}\t{control}\t{name}\t{project}", row.id.as_str(), row.revision.as_str())
}

pub async fn ls(context: &Context) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let view = connected.sync().await?;
    connected.session.close().await;
    let mut rows: Vec<&Row> = view.rows().filter(|row| row.kind == "session").collect();
    rows.sort_by(|a, b| text(a, "startedAt").cmp(text(b, "startedAt")).then_with(|| a.id.cmp(&b.id)));
    for row in rows {
        println!("{}", session_line(row));
    }
    Ok(())
}

/// The root that contains `path` most closely, and the path's segments
/// below it. Only UTF-8 components can be named here.
fn locate<'a>(roots: impl Iterator<Item = &'a Row>, path: &Path) -> Option<(Id, Vec<Name>)> {
    roots
        .filter_map(|row| {
            let rest = path.strip_prefix(text(row, "displayPath")).ok()?;
            let segments: Option<Vec<Name>> = rest
                .components()
                .map(|part| match part {
                    Component::Normal(name) => name.to_str().map(Name::utf8),
                    _ => None,
                })
                .collect();
            Some((row.id.clone(), segments?))
        })
        .min_by_key(|(_, segments)| segments.len())
}

/// What `scry new` starts.
pub struct New<'a> {
    pub project: Option<&'a str>,
    pub profile: Option<&'a str>,
    pub cwd: Option<&'a str>,
    pub label: Option<&'a str>,
    pub argv: &'a [String],
}

fn local_size() -> Cells {
    tty::size().unwrap_or(Cells { cols: 80, rows: 24 })
}

pub async fn new(context: &Context, new: New<'_>) -> Result<()> {
    if new.profile.is_some() != new.argv.is_empty() {
        return Err(Error::Usage("give exactly one of --profile or a command after --".into()));
    }
    let cwd = std::path::absolute(new.cwd.unwrap_or(".")).map_err(|error| Error::Usage(error.to_string()))?;
    let mut connected = connect_to(context).await?;
    let view = connected.sync().await?;
    let (root, segments) = locate(view.rows().filter(|row| row.kind == "root"), &cwd)
        .ok_or_else(|| Error::Failed(format!("no root contains {}; add one with `scry root add`", cwd.display())))?;
    let size = local_size();
    let mut params = json!({
        "projectId": new.project.map(id).transpose()?,
        "cwd": {"workspaceId": connected.workspace_id, "rootId": root, "segments": segments},
        "size": {"cols": size.cols, "rows": size.rows},
        "meta": {},
    });
    if let Some(profile) = new.profile {
        params["profileId"] = json!(id(profile)?);
    } else {
        params["argv"] = json!(new.argv);
    }
    if let Some(label) = new.label {
        params["label"] = json!(label);
    }
    let operation = connected.mutate("terminal.create", params).await?;
    connected.session.close().await;
    println!("{}", operation.value.unwrap_or_default()["sessionId"].as_str().unwrap_or_default());
    Ok(())
}

pub async fn resume(context: &Context, session: &str, mode: &str) -> Result<()> {
    let session = id(session)?;
    if !["auto", "restart", "shell", "resume"].contains(&mode) {
        return Err(Error::Usage(format!("{mode} is not auto, restart, shell or resume")));
    }
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    let operation = connected.mutate("terminal.resume", json!({"sessionId": session, "mode": mode})).await?;
    connected.session.close().await;
    println!("{}", operation.value.unwrap_or_default()["sessionId"].as_str().unwrap_or_default());
    Ok(())
}

pub async fn rename(context: &Context, session: &str, revision: &str, label: Option<&str>) -> Result<()> {
    let (session, revision) = (id(session)?, id(revision)?);
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    let params = json!({"sessionId": session, "expectedRevision": revision, "label": label});
    connected.mutate("terminal.rename", params).await?;
    connected.session.close().await;
    println!("{}", session.as_str());
    Ok(())
}

pub async fn end(context: &Context, session: &str, revision: &str, force: bool) -> Result<()> {
    let (session, revision) = (id(session)?, id(revision)?);
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    let params = json!({"sessionId": session, "expectedRevision": revision, "force": force});
    connected.mutate("terminal.end", params).await?;
    connected.session.close().await;
    println!("{}", session.as_str());
    Ok(())
}

pub async fn remove(context: &Context, session: &str, revision: &str) -> Result<()> {
    let (session, revision) = (id(session)?, id(revision)?);
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    connected.mutate("terminal.remove", json!({"sessionId": session, "expectedRevision": revision})).await?;
    connected.session.close().await;
    println!("{}", session.as_str());
    Ok(())
}

// ----- attach --------------------------------------------------------------

/// Typed bytes up to a detach key, and whether it was pressed.
pub fn split_detach(bytes: &[u8]) -> (&[u8], bool) {
    match bytes.iter().position(|&byte| byte == DETACH) {
        Some(at) => (&bytes[..at], true),
        None => (bytes, false),
    }
}

fn sgr_color(out: &mut String, color: Option<Color>, base: u8) {
    match color {
        Some(Color::Index(index)) => {
            let _ = write!(out, ";{base}8;5;{index}");
        }
        Some(Color::Rgb(r, g, b)) => {
            let _ = write!(out, ";{base}8;2;{r};{g};{b}");
        }
        None => {}
    }
}

/// The select-graphic-rendition sequence for a run's attributes.
fn sgr(run: &Run) -> String {
    let mut out = String::from("\x1b[0");
    let bits = run.flags.unwrap_or(0);
    for (bit, code) in [
        (flags::BOLD, "1"),
        (flags::DIM, "2"),
        (flags::ITALIC, "3"),
        (flags::UNDERLINE, "4"),
        (flags::DOUBLE_UNDERLINE, "21"),
        (flags::BLINK, "5"),
        (flags::INVERSE, "7"),
        (flags::HIDDEN, "8"),
        (flags::STRIKE, "9"),
    ] {
        if bits & bit != 0 {
            out.push(';');
            out.push_str(code);
        }
    }
    sgr_color(&mut out, run.fg, 3);
    sgr_color(&mut out, run.bg, 4);
    out.push('m');
    out
}

/// One row, clipped to `cols` columns.
fn render_row(out: &mut String, row: &RowData, cols: u64) {
    let mut used = 0;
    for run in &row.runs {
        let width = u64::from(run.width.unwrap_or(1));
        let fits = (cols.saturating_sub(used) / width).min(u64::from(run.n));
        if fits == 0 {
            break;
        }
        out.push_str(&sgr(run));
        match &run.text {
            Some(text) if fits == u64::from(run.n) => out.push_str(text),
            Some(text) => out.extend(text.chars().take(usize::try_from(fits).unwrap_or(usize::MAX))),
            None => out.push_str(&" ".repeat(usize::try_from(fits).unwrap_or(0))),
        }
        used += fits * width;
    }
    out.push_str("\x1b[0m\x1b[K");
}

/// Draws the active screen at the top left of a `size` window, with an
/// optional status line in the last row, and places the cursor.
pub fn render(screen: &Screen, size: Cells, status: Option<&str>) -> String {
    let rows = if status.is_some() { size.rows.saturating_sub(1) } else { size.rows };
    let active = match screen.active {
        scryne_protocol::screen::ScreenName::Primary => &screen.primary,
        scryne_protocol::screen::ScreenName::Alternate => &screen.alternate,
    };
    let mut out = String::from("\x1b[?25l");
    for (index, row) in active.iter().take(usize::from(rows)).enumerate() {
        let _ = write!(out, "\x1b[{};1H", index + 1);
        render_row(&mut out, row, u64::from(size.cols));
    }
    out.push_str("\x1b[0m\x1b[J");
    if let Some(status) = status {
        let line: String = status.chars().take(usize::from(size.cols)).collect();
        let _ = write!(out, "\x1b[{};1H\x1b[7m{line}\x1b[0m\x1b[K", size.rows);
    }
    let cursor = &screen.cursor;
    if cursor.row < u32::from(rows) && cursor.col < u32::from(size.cols) {
        let _ = write!(out, "\x1b[{};{}H", cursor.row + 1, cursor.col + 1);
        if cursor.visible {
            out.push_str("\x1b[?25h");
        }
    }
    out
}

/// Words for a notice about input.
pub fn notice_text(notice: &Notice) -> String {
    match notice {
        Notice::Overflow { bytes } => format!("{bytes} typed bytes did not fit and were dropped"),
        Notice::Refused { bytes, reason } if reason == "held" => {
            format!("{bytes} bytes refused: another client has control; reattach with --take to type")
        }
        Notice::Refused { bytes, reason } => format!("{bytes} bytes refused ({reason})"),
        Notice::Discarded { bytes } => format!("{bytes} unsent bytes discarded"),
        Notice::Uncertain { bytes } => format!("{bytes} sent bytes may or may not have reached the program"),
    }
}

/// Why the attach loop ended.
enum Ended {
    Detached,
    Exited,
    /// The daemon replaced the checkpoint: attach again.
    Reset,
}

/// One attachment's state.
struct Viewer {
    attachment: Attachment,
    checkpoint: Vec<u8>,
    checkpoint_credit: u64,
    replica: Option<Replica>,
    output: Output,
    consumed: u64,
    credited: u64,
    input: Input,
    status: Option<String>,
    dirty: bool,
}

/// The UTF-8 byte-order mark that .NET Framework programs, Windows
/// PowerShell among them, write first into a redirected standard input
/// when the console uses UTF-8. It is not a keystroke.
const BOM: &[u8] = b"\xef\xbb\xbf";

/// Piped input without a byte-order mark at its start. `head` holds the
/// first bytes until there are enough to tell, and is `None` once told.
fn without_bom(head: &mut Option<Vec<u8>>, bytes: &[u8]) -> Vec<u8> {
    let Some(held) = head.as_mut() else { return bytes.to_vec() };
    held.extend_from_slice(bytes);
    if held.len() < BOM.len() && BOM.starts_with(held) {
        return Vec::new();
    }
    let held = head.take().unwrap_or_default();
    held.strip_prefix(BOM).unwrap_or(&held).to_vec()
}

/// Reads standard input on a thread: a terminal never makes reads
/// cancellable.
fn keys() -> mpsc::UnboundedReceiver<Vec<u8>> {
    let (send, receive) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut stdin = io::stdin();
        let mut head = (!stdin.is_terminal()).then(Vec::new);
        let mut buffer = [0; 4096];
        while let Ok(n) = stdin.read(&mut buffer) {
            // At the end, a held start that was only part of a mark.
            let bytes = if n == 0 { head.take().unwrap_or_default() } else { without_bom(&mut head, &buffer[..n]) };
            if !bytes.is_empty() && send.send(bytes).is_err() {
                break;
            }
            if n == 0 {
                break;
            }
        }
    });
    receive
}

fn draw(text: &str) {
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(text.as_bytes());
    let _ = stdout.flush();
}

fn count(n: u32) -> u64 {
    u64::from(n)
}

fn size_usize(n: u32) -> usize {
    usize::try_from(n).expect("a u32 fits usize")
}

pub async fn attach(context: &Context, session: &str, take: bool) -> Result<()> {
    let session = id(session)?;
    let mut connected = connect_to(context).await?;
    // Input acquires a free terminal only on a synchronized connection.
    let mut view = connected.sync().await?;
    if view.get("session", &session).is_none() {
        return Err(Error::Failed(format!("no session {}", session.as_str())));
    }
    let interactive = io::stdin().is_terminal() && io::stdout().is_terminal();
    let raw = if interactive { Some(tty::raw().map_err(|error| Error::Failed(error.to_string()))?) } else { None };
    draw("\x1b[?1049h\x1b[H\x1b[2J");
    let mut keys = keys();
    let mut notices = Vec::new();
    let mut take = take;
    // The window size the session has been asked for, kept across the
    // reattachment a resize causes, so it is asked for once.
    let mut offered = None;
    let ended = loop {
        match attach_once(&mut connected, &mut view, &session, &mut keys, &mut notices, take, &mut offered).await {
            Ok(Ended::Reset) => take = false,
            other => break other,
        }
    };
    draw("\x1b[0m\x1b[?25h\x1b[?1049l");
    drop(raw);
    for notice in &notices {
        eprintln!("scry: {}", notice_text(notice));
    }
    let ended = ended?;
    connected.session.close().await;
    if matches!(ended, Ended::Exited) {
        eprintln!("scry: the session ended");
    }
    Ok(())
}

async fn attach_once(
    connected: &mut Connected,
    view: &mut scryne_client::sync::View,
    session: &Id,
    keys: &mut mpsc::UnboundedReceiver<Vec<u8>>,
    notices: &mut Vec<Notice>,
    take: bool,
    offered: &mut Option<Cells>,
) -> Result<Ended> {
    let limits = connected.session.initialized().limits.clone();
    let connection_id = connected.session.initialized().connection_id.clone();
    let window = count(limits.stream_window_bytes);
    let attachment: Attachment =
        connected.query("terminal.attach", json!({"sessionId": session, "credit": U64(window)})).await?;
    let mut viewer = Viewer {
        checkpoint: Vec::new(),
        checkpoint_credit: window,
        replica: None,
        output: Output::new(size_usize(limits.terminal_update_bytes)),
        consumed: 0,
        credited: 0,
        input: Input::new(
            size_usize(limits.client_held_input_bytes),
            size_usize(limits.terminal_input_bytes),
            count(limits.terminal_input_queue_bytes),
        ),
        status: None,
        dirty: true,
        attachment,
    };
    let mut size = local_size();
    if take {
        // Without a size: resizing before the checkpoint is in replaces it
        // under this attachment. The window follows once it has arrived,
        // through the holder's own resize below.
        let generation = viewer.attachment.control.generation;
        let params = json!({"attachmentId": viewer.attachment.attachment_id, "expectedGeneration": generation});
        if let Err(error) = connected.mutate("terminal.takeControl", params).await {
            viewer.status = Some(format!("taking control failed: {}", describe(&error)));
        }
    }
    let ended = loop {
        if let Some(ended) = viewer.frames(connected).await? {
            break ended;
        }
        if let Some(ended) = viewer.events(&mut connected.session.events, view, notices) {
            break ended;
        }
        for InputFrame { offset, bytes } in viewer.input.frames() {
            let frame = Frame { stream: viewer.attachment.input.stream, offset, last: false, payload: &bytes };
            connected.session.send_frame(frame.encode()).await.map_err(|error| lost(&error))?;
        }
        let now = local_size();
        if now != size {
            size = now;
            viewer.dirty = true;
        }
        // Once the checkpoint is in, because a resize replaces it, and once
        // per window size, since each attempt ends this attachment.
        if *offered != Some(size) && viewer.replica.is_some() {
            *offered = Some(size);
            fit(connected, view, &mut viewer, session, &connection_id, size).await;
        }
        if viewer.dirty
            && let Some(replica) = &viewer.replica
        {
            draw(&render(&replica.screen, size, viewer.status.as_deref()));
            viewer.dirty = false;
        }
        match connected.session.wait(keys, Duration::from_millis(250)).await.map_err(|error| lost(&error))? {
            Woke::Daemon => {}
            Woke::Other(None) => break Ended::Detached,
            Woke::Other(Some(bytes)) => {
                let (typed, detach) = split_detach(&bytes);
                if let Some(notice) = viewer.input.push(typed) {
                    viewer.note(&notice);
                }
                if detach {
                    for InputFrame { offset, bytes } in viewer.input.frames() {
                        let frame =
                            Frame { stream: viewer.attachment.input.stream, offset, last: false, payload: &bytes };
                        connected.session.send_frame(frame.encode()).await.map_err(|error| lost(&error))?;
                    }
                    break Ended::Detached;
                }
            }
        }
    };
    notices.extend(viewer.input.ended());
    if matches!(ended, Ended::Detached) {
        let _: Value = connected
            .query("terminal.detach", json!({"attachmentId": viewer.attachment.attachment_id}))
            .await
            .unwrap_or_default();
    }
    Ok(ended)
}

fn lost(lost: &scryne_client::Lost) -> Error {
    Error::Failed(crate::native::describe(lost))
}

fn describe(error: &Error) -> String {
    match error {
        Error::Failed(message) | Error::Usage(message) | Error::Unknown { message, .. } => message.clone(),
    }
}

/// A refusal that says this attachment is gone: the daemon drops an
/// attachment's streams when it resets it, and a reset is what reattaching
/// answers.
fn reset(error: &RpcError) -> bool {
    error.data.as_ref().is_some_and(|data| data.kind == ErrorKind::NotFound)
}

/// A call about this attachment or its streams. `Some(Ended::Reset)` says
/// the daemon has already dropped them, so attaching again is the answer
/// and not a failure.
async fn attachment_call(connected: &mut Connected, method: &str, params: Value) -> Result<Option<Ended>> {
    match connected.session.call(method, params).await {
        Ok(Ok(_)) => Ok(None),
        Ok(Err(error)) if reset(&error) => Ok(Some(Ended::Reset)),
        Ok(Err(error)) => Err(Error::Failed(error.message)),
        Err(error) => Err(lost(&error)),
    }
}

/// What makes the session match the local window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fit {
    /// Nothing: the size already matches, or another client holds control
    /// and its size stands, clipped to this window.
    Leave,
    /// This connection holds control and resizes.
    Resize,
    /// Control is free: take it with the size, which is how a free
    /// terminal is resized, as a resize alone needs the holder.
    Take,
}

/// Reads a `{"cols": _, "rows": _}` size.
fn cells(value: &Value) -> Option<Cells> {
    let read = |key| u16::try_from(value[key].as_u64()?).ok();
    Some(Cells { cols: read("cols")?, rows: read("rows")? })
}

/// What a session row says to do to reach `size`.
fn plan(row: &Row, connection: &Id, size: Cells) -> Fit {
    if cells(&row.value["size"]) == Some(size) {
        return Fit::Leave;
    }
    match row.value["control"]["holder"].as_str() {
        Some(holder) if holder == connection.as_str() => Fit::Resize,
        Some(_) => Fit::Leave,
        None => Fit::Take,
    }
}

/// Asks the session for the local window size, which is what the program
/// should draw into. Each attempt ends this attachment, so the caller asks
/// once per size.
async fn fit(
    connected: &mut Connected,
    view: &scryne_client::sync::View,
    viewer: &mut Viewer,
    session: &Id,
    connection: &Id,
    size: Cells,
) {
    let Some(row) = view.get("session", session) else { return };
    let method = match plan(row, connection, size) {
        Fit::Leave => return,
        Fit::Resize => "terminal.resize",
        Fit::Take => "terminal.takeControl",
    };
    let params = json!({"attachmentId": viewer.attachment.attachment_id,
        "expectedGeneration": row.value["control"]["generation"],
        "size": {"cols": size.cols, "rows": size.rows}});
    if let Err(error) = connected.mutate(method, params).await {
        viewer.status = Some(format!("resizing to {}x{} failed: {}", size.cols, size.rows, describe(&error)));
        viewer.dirty = true;
    }
}

impl Viewer {
    fn note(&mut self, notice: &Notice) {
        self.status = Some(notice_text(notice));
        self.dirty = true;
    }

    /// Takes in frames that arrived: the checkpoint, then output.
    async fn frames(&mut self, connected: &mut Connected) -> Result<Option<Ended>> {
        let max = usize::try_from(connected.session.initialized().limits.binary_payload_bytes).unwrap_or(usize::MAX);
        let window = count(connected.session.initialized().limits.stream_window_bytes);
        while let Some(bytes) = connected.session.frames.pop_front() {
            let frame = Frame::decode(&bytes, max).map_err(|error| Error::Failed(format!("a bad frame: {error:?}")))?;
            let checkpoint = self.attachment.checkpoint.as_ref().map(|descriptor| descriptor.stream);
            if Some(frame.stream) == checkpoint {
                self.checkpoint.extend_from_slice(frame.payload);
                let received = u64::try_from(self.checkpoint.len()).expect("usize fits u64");
                if received + window / 2 > self.checkpoint_credit && !frame.last {
                    self.checkpoint_credit = received + window;
                    let credit = json!({"stream": frame.stream, "through": U64(self.checkpoint_credit)});
                    if let Some(ended) = attachment_call(connected, "stream.credit", credit).await? {
                        return Ok(Some(ended));
                    }
                }
                if frame.last
                    && let Some(ended) = self.ready(connected, window).await?
                {
                    return Ok(Some(ended));
                }
            } else if frame.stream == self.attachment.output.stream {
                self.consumed += u64::try_from(frame.payload.len()).expect("usize fits u64");
                let updates = self.output.push(frame.payload).map_err(|error| Error::Failed(error.to_string()))?;
                if let Some(replica) = &mut self.replica {
                    for update in updates {
                        replica.apply(&update).map_err(|error| Error::Failed(error.to_string()))?;
                    }
                    self.dirty = true;
                }
                if frame.last {
                    return Ok(Some(Ended::Exited));
                }
                if self.consumed + window / 2 > self.credited {
                    self.credited = self.consumed + window;
                    let credit = json!({"stream": frame.stream, "through": U64(self.credited)});
                    if let Some(ended) = attachment_call(connected, "stream.credit", credit).await? {
                        return Ok(Some(ended));
                    }
                }
            }
        }
        Ok(None)
    }

    /// The checkpoint is complete: verify it, finish the stream, say ready
    /// and open output credit. `Some(Ended::Reset)` if the daemon reset this
    /// attachment while the checkpoint was arriving, which drops its
    /// streams.
    async fn ready(&mut self, connected: &mut Connected, window: u64) -> Result<Option<Ended>> {
        let descriptor = self.attachment.checkpoint.clone().expect("a checkpoint stream");
        let (length, digest) = match (descriptor.length, descriptor.sha256) {
            (Some(length), Some(digest)) => (length.0, digest),
            _ => return Err(Error::Failed("a checkpoint without a length and digest".into())),
        };
        let replica = Replica::from_checkpoint(&self.checkpoint, length, &digest, self.attachment.sequence.0)
            .map_err(|error| Error::Failed(format!("the checkpoint is unusable: {error}")))?;
        self.replica = Some(replica.keeping(0));
        self.checkpoint.clear();
        let finish = json!({"stream": descriptor.stream, "sha256": digest});
        if let Some(ended) = attachment_call(connected, "stream.finish", finish).await? {
            return Ok(Some(ended));
        }
        let ready = json!({"attachmentId": self.attachment.attachment_id, "checkpointId": self.attachment.checkpoint_id,
            "sequence": self.attachment.sequence});
        if let Some(ended) = attachment_call(connected, "terminal.ready", ready).await? {
            return Ok(Some(ended));
        }
        self.input.ready();
        self.credited = window;
        let credit = json!({"stream": self.attachment.output.stream, "through": U64(window)});
        if let Some(ended) = attachment_call(connected, "stream.credit", credit).await? {
            return Ok(Some(ended));
        }
        self.dirty = true;
        Ok(None)
    }

    /// Applies events that arrived: input outcomes, credit, resets and
    /// row changes.
    fn events(
        &mut self,
        events: &mut std::collections::VecDeque<DaemonEvent>,
        view: &mut scryne_client::sync::View,
        notices: &mut Vec<Notice>,
    ) -> Option<Ended> {
        let mine = |attachment: &Id, this: &Attachment| attachment == &this.attachment_id;
        while let Some(event) = events.pop_front() {
            match event {
                DaemonEvent::InputDelivered(event) if mine(&event.attachment_id, &self.attachment) => {
                    let _ = self.input.delivered(event.offset.0, count(event.length));
                }
                DaemonEvent::InputRefused(event) if mine(&event.attachment_id, &self.attachment) => {
                    let reason = serde_json::to_value(event.reason).unwrap_or_default();
                    let reason = reason.as_str().unwrap_or_default().to_string();
                    if let Ok(refused) = self.input.refused(event.offset.0, count(event.length), &reason) {
                        for notice in refused {
                            self.note(&notice);
                        }
                    }
                }
                DaemonEvent::StreamCredit(event) if event.stream == self.attachment.input.stream => {
                    self.input.credit(event.through.0);
                }
                DaemonEvent::TerminalReset(event) if mine(&event.attachment_id, &self.attachment) => {
                    return Some(Ended::Reset);
                }
                DaemonEvent::StreamFailed(event) if event.stream == self.attachment.input.stream => {
                    notices.extend(self.input.ended());
                    self.status = Some(format!("input failed: {}", event.error.message));
                    self.dirty = true;
                }
                DaemonEvent::State(event) => {
                    view.event(&event);
                }
                _ => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::screen::{
        Cursor, CursorShape, Format, Modes, Mouse, MouseEncoding, Rgb, ScreenName, Scrollback,
    };
    use scryne_protocol::types::Size;

    use super::*;

    fn screen(rows: Vec<RowData>) -> Screen {
        Screen {
            format: Format::ScreenV1,
            size: Size { cols: 4, rows: 2 },
            alternate: vec![RowData::blank(4); 2],
            primary: rows,
            scrollback: Scrollback { base: U64(0), total: 0, rows: Vec::new() },
            active: ScreenName::Primary,
            cursor: Cursor { row: 1, col: 2, visible: true, shape: CursorShape::Block, blink: false },
            title: String::new(),
            modes: Modes {
                application_cursor: false,
                application_keypad: false,
                bracketed_paste: false,
                focus_events: false,
                mouse: Mouse::Off,
                mouse_encoding: MouseEncoding::Legacy,
            },
            palette: vec![Rgb(0, 0, 0); 256],
            default_foreground: Rgb(229, 229, 229),
            default_background: Rgb(0, 0, 0),
        }
    }

    #[test]
    fn ctrl_close_bracket_detaches_and_keeps_what_came_before() {
        assert_eq!(split_detach(b"ls\r"), (&b"ls\r"[..], false));
        assert_eq!(split_detach(b"ab\x1dcd"), (&b"ab"[..], true));
    }

    #[test]
    fn a_byte_order_mark_starting_piped_input_is_dropped() {
        let mut head = Some(Vec::new());
        assert_eq!(without_bom(&mut head, b"\xef\xbbecho"), b"\xef\xbbecho", "not a whole mark");
        assert_eq!(without_bom(&mut head, b"\xef\xbb\xbf"), b"\xef\xbb\xbf", "only at the start");

        let mut head = Some(Vec::new());
        assert_eq!(without_bom(&mut head, b"\xef"), b"", "held until it can tell");
        assert_eq!(without_bom(&mut head, b"\xbb\xbfls\r"), b"ls\r");
        assert_eq!(without_bom(&mut head, b"pwd\r"), b"pwd\r");

        let mut head = Some(Vec::new());
        assert_eq!(without_bom(&mut head, b"\xef\xbb"), b"");
        assert_eq!(head, Some(b"\xef\xbb".to_vec()), "a partial mark at the end is kept for the end");

        assert_eq!(without_bom(&mut None, b"\xef\xbb\xbfx"), b"\xef\xbb\xbfx", "a terminal is not filtered");
    }

    #[test]
    fn rows_render_with_attributes_clipped_to_the_window() {
        let bold_red = Run {
            n: 2,
            text: Some("hi".into()),
            fg: Some(Color::Index(1)),
            flags: Some(flags::BOLD),
            ..Run::default()
        };
        let rgb = Run { n: 2, text: Some("yo".into()), bg: Some(Color::Rgb(1, 2, 3)), ..Run::default() };
        let rows = vec![RowData { wrapped: false, runs: vec![bold_red, rgb] }, RowData::blank(4)];
        let out = render(&screen(rows.clone()), Cells { cols: 4, rows: 2 }, None);
        assert!(out.contains("\x1b[1;1H\x1b[0;1;38;5;1mhi\x1b[0;48;2;1;2;3myo"), "{out:?}");
        assert!(out.ends_with("\x1b[2;3H\x1b[?25h"), "the cursor is placed and shown: {out:?}");
        let narrow = render(&screen(rows), Cells { cols: 3, rows: 2 }, Some("held"));
        assert!(narrow.contains("hi\x1b[0;48;2;1;2;3my\x1b[0m"), "{narrow:?}");
        assert!(narrow.contains("\x1b[2;1H\x1b[7mhel\x1b[0m"), "the status takes the last row: {narrow:?}");
        assert!(!narrow.contains("\x1b[?25h"), "the cursor's row is covered");
    }

    #[test]
    fn a_dropped_attachment_reattaches_and_other_refusals_fail() {
        assert!(reset(&RpcError::app(ErrorKind::NotFound, "No download stream 1")));
        assert!(!reset(&RpcError::app(ErrorKind::InvalidState, "The stream is not complete")));
        assert!(!reset(&RpcError::invalid_params("The digest is not the stream's")));
    }

    #[test]
    fn the_window_size_resizes_as_holder_and_takes_a_free_terminal() {
        let mine = Id::new("connA").unwrap();
        let row = |cols: u32, holder: Value| Row {
            kind: "session".into(),
            id: Id::new("s").unwrap(),
            revision: Id::new("r").unwrap(),
            value: json!({"size": {"cols": cols, "rows": 24}, "control": {"generation": "3", "holder": holder}})
                .as_object()
                .unwrap()
                .clone(),
        };
        let window = Cells { cols: 120, rows: 24 };
        assert_eq!(plan(&row(120, json!(null)), &mine, window), Fit::Leave, "the size already matches");
        assert_eq!(plan(&row(80, json!(null)), &mine, window), Fit::Take, "a free terminal is taken with the size");
        assert_eq!(plan(&row(80, json!("connA")), &mine, window), Fit::Resize);
        assert_eq!(plan(&row(80, json!("connB")), &mine, window), Fit::Leave, "another holder's size stands");
    }

    #[test]
    fn a_path_resolves_to_its_closest_root() {
        let root = |id: &str, path: &str| Row {
            kind: "root".into(),
            id: Id::new(id).unwrap(),
            revision: Id::new("r").unwrap(),
            value: json!({"displayPath": path}).as_object().unwrap().clone(),
        };
        let rows = [root("outer", "/w"), root("inner", "/w/app"), root("other", "/x")];
        let (found, segments) = locate(rows.iter(), Path::new("/w/app/src/bin")).unwrap();
        assert_eq!((found.as_str(), segments), ("inner", vec![Name::utf8("src"), Name::utf8("bin")]));
        assert!(locate(rows.iter(), Path::new("/y")).is_none());
    }
}
