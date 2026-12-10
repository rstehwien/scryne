//! `scry locate`, `stat`, `ls-files`, `cat`, `get`, `put`, `watch` and
//! `edit`, and the reads and saves `transfer` shares. Paths are native paths on the daemon's host, named under the
//! closest registered root; only `locate` may register a new one. Reads are
//! ranges bound to one revision and checked whole; a save is the light
//! whole-file save, conditional on the revision the user observed.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use scryne_client::files::{Download, LightSave, Outcome, side_by_side};
use scryne_protocol::events::DaemonEvent;
use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{Accepted, EntryKind, FileEntry, Located, ReadResult, Stat, UploadOpened, Watching};
use scryne_protocol::types::{Digest, FileVersion, Id, Location, Name, NameEncoding, Page, Revision, Row, U64};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use scryne_client::pending::PendingStore;

use crate::native::{Session, describe};
use crate::run::{Connected, Context, Error, Result, ask, connect_to, wall_ms};

const DEADLINE_MS: u32 = 60_000;

pub(crate) fn display(location: &Location) -> String {
    let names: Vec<String> = location
        .segments
        .iter()
        .map(|name| match name.encoding {
            NameEncoding::Utf8 => name.value.clone(),
            _ => format!("<{}>", name.value),
        })
        .collect();
    format!("{}:/{}", location.root_id.as_str(), names.join("/"))
}

fn segments(rest: &Path) -> Option<Vec<Name>> {
    rest.components()
        .map(|part| match part {
            Component::Normal(name) => name.to_str().map(Name::utf8),
            _ => None,
        })
        .collect()
}

/// The closest root's location of `path`, as given and, on this machine's
/// own daemon, as resolved.
fn locate(roots: &[Row], workspace_id: &Id, path: &Path, local: bool) -> Option<Location> {
    let absolute = if local { std::path::absolute(path).ok()? } else { path.to_path_buf() };
    let mut candidates = vec![absolute.clone()];
    if local {
        let resolved = std::fs::canonicalize(&absolute).ok().or_else(|| {
            let parent = std::fs::canonicalize(absolute.parent()?).ok()?;
            Some(parent.join(absolute.file_name()?))
        });
        // Windows canonical paths carry `\\?\`, which roots are shown without.
        let plain = resolved.as_ref().and_then(|path| path.to_str()?.strip_prefix(r"\\?\").map(PathBuf::from));
        candidates.extend(resolved);
        candidates.extend(plain);
    }
    candidates.iter().find_map(|path| {
        roots
            .iter()
            .filter_map(|row| {
                let root = row.value.get("displayPath").and_then(Value::as_str)?;
                Some((row.id.clone(), segments(path.strip_prefix(root).ok()?)?))
            })
            .min_by_key(|(_, segments)| segments.len())
            .map(|(root_id, segments)| Location { workspace_id: workspace_id.clone(), root_id, segments })
    })
}

impl Connected {
    /// The location of a native path under a registered root.
    pub(crate) async fn location(&mut self, path: &str) -> Result<Location> {
        let view = self.sync().await?;
        let roots: Vec<Row> = view.rows().filter(|row| row.kind == "root").cloned().collect();
        let path = self.native_path(path)?;
        locate(&roots, &self.workspace_id, &path, self.local)
            .ok_or_else(|| Error::Failed(format!("no root contains {}; add one with `scry root add`", path.display())))
    }

    pub(crate) async fn stat_of(&mut self, file: &Location) -> Result<FileVersion> {
        stat_of(&mut self.session, file).await
    }

    /// Waits for a frame or an event.
    pub(crate) async fn pump(&mut self) -> Result<()> {
        pump(&mut self.session).await
    }

    /// The whole file at `version`, checked against its digest.
    pub(crate) async fn download(&mut self, file: &Location, version: FileVersion) -> Result<Vec<u8>> {
        download(&mut self.session, file, version).await
    }

    /// A light save: recorded, uploaded, saved and judged. A lost reply is
    /// an unknown outcome; the record makes the next connection look it up.
    async fn light_save(&mut self, save: &LightSave) -> Result<Outcome> {
        let mut notice = |notice: String| eprintln!("scry: {notice}");
        light_save(&mut self.session, &mut self.pending, &self.workspace_id, save, Record::Bytes, &mut notice).await
    }
}

/// A file's fresh observation.
pub(crate) async fn stat_of(session: &mut Session, file: &Location) -> Result<FileVersion> {
    let stat: Stat = ask(session, "file.stat", json!({"file": file})).await?;
    Ok(stat.version)
}

/// Waits for a frame or an event.
pub(crate) async fn pump(session: &mut Session) -> Result<()> {
    let (_keep, mut never) = mpsc::unbounded_channel::<()>();
    session.wait(&mut never, Duration::from_secs(30)).await.map_err(|lost| Error::Failed(describe(&lost)))?;
    Ok(())
}

/// Reads one range: its result and bytes, checked and finished.
async fn range(
    session: &mut Session,
    file: &Location,
    version: &FileVersion,
    offset: u64,
    length: u32,
) -> Result<Vec<u8>> {
    let limits = &session.initialized().limits;
    let (window, max) = (u64::from(limits.stream_window_bytes), limits.binary_payload_bytes);
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    let params = json!({"file": file, "expectedRevision": version.revision, "offset": U64(offset),
        "length": length, "credit": U64(window)});
    let read: ReadResult = match session.call("file.read", params).await {
        Ok(Ok(value)) => serde_json::from_value(value).map_err(|error| Error::Failed(error.to_string()))?,
        Ok(Err(error)) => {
            let current = error.data.as_ref().and_then(|data| data.details.as_ref()).and_then(|d| d.get("revision"));
            let note = current.map(|revision| format!("; it is now at {}", revision.as_str().unwrap_or("?")));
            return Err(Error::Failed(format!("{}{}", error.message, note.unwrap_or_default())));
        }
        Err(lost) => return Err(Error::Failed(describe(&lost))),
    };
    if read.version.revision != version.revision {
        return Err(Error::Failed("the file changed while it was read".into()));
    }
    let stream = read.stream.stream;
    let (mut bytes, mut credited, mut done) = (Vec::new(), window, false);
    while !done {
        while let Some(raw) = session.frames.pop_front() {
            let frame = Frame::decode(&raw, max).map_err(|error| Error::Failed(format!("a bad frame: {error:?}")))?;
            if frame.stream != stream {
                continue;
            }
            bytes.extend_from_slice(frame.payload);
            done = frame.last;
        }
        if done {
            break;
        }
        let have = u64::try_from(bytes.len()).expect("usize fits u64");
        if have + window / 2 > credited {
            credited = have + window;
            ask::<Value>(session, "stream.credit", json!({"stream": stream, "through": U64(credited)})).await?;
            continue;
        }
        pump(session).await?;
    }
    let digest = Digest::of(&bytes);
    if Some(digest) != read.stream.sha256 {
        return Err(Error::Failed("a range did not match its digest".into()));
    }
    ask::<Value>(session, "stream.finish", json!({"stream": stream, "sha256": digest})).await?;
    Ok(bytes)
}

/// The whole file at `version`, checked against its digest.
pub(crate) async fn download(session: &mut Session, file: &Location, version: FileVersion) -> Result<Vec<u8>> {
    let chunk = session.initialized().limits.file_chunk_bytes;
    let mut download = Download::new(version);
    while let Some((offset, length)) = download.next(chunk) {
        let version = download.version.clone();
        let bytes = range(session, file, &version, offset, length).await?;
        download.push(&version, offset, &bytes).map_err(|why| Error::Failed(format!("download discarded: {why:?}")))?;
    }
    download.finish().map_err(|_| Error::Failed("the file changed while it was read; nothing was kept".into()))
}

/// Uploads a save's bytes; the ready upload's ID.
async fn upload(session: &mut Session, save: &LightSave) -> Result<Id> {
    let max = usize::try_from(session.initialized().limits.binary_payload_bytes).unwrap_or(usize::MAX);
    let opened: UploadOpened = ask(session, "upload.open", json!(save.upload_open())).await?;
    let stream = opened.stream.stream;
    let (mut sent, mut through, mut finished) = (0, opened.through.0, false);
    let total = u64::try_from(save.bytes.len()).expect("usize fits u64");
    loop {
        if !finished && (sent < through.min(total) || total == 0) {
            for frame in save.frames(stream, sent, through, max) {
                session.send_frame(frame).await.map_err(|lost| Error::Failed(describe(&lost)))?;
            }
            sent = through.min(total);
            finished = sent == total;
        }
        while let Some(event) = session.events.pop_front() {
            match event {
                DaemonEvent::StreamCredit(credit) if credit.stream == stream => through = credit.through.0,
                DaemonEvent::StreamComplete(complete) if complete.stream == stream => return Ok(opened.upload_id),
                DaemonEvent::StreamFailed(failed) if failed.stream == stream => {
                    return Err(Error::Failed(format!("the upload failed: {}", failed.error.message)));
                }
                _ => {}
            }
        }
        // Credit that came with the events is spent before waiting for more.
        if !finished && sent < through.min(total) {
            continue;
        }
        pump(session).await?;
    }
}

/// What a light save's pending record keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Record {
    /// The submitted bytes, kept for the user if the outcome stays open.
    Bytes,
    /// No bytes: they can be read again where they came from.
    Unkept,
}

/// A light save: recorded, uploaded, saved and judged. A lost reply is an
/// unknown outcome; the record makes the next connection look it up.
/// `notice` hears when the record could not be stored.
pub(crate) async fn light_save<S: PendingStore>(
    session: &mut Session,
    pending: &mut S,
    workspace_id: &Id,
    save: &LightSave,
    record: Record,
    notice: &mut (dyn FnMut(String) + Send),
) -> Result<Outcome> {
    let refused = match record {
        Record::Bytes => save.prepare(pending, workspace_id, wall_ms()),
        Record::Unkept => save.prepare_unkept(pending, workspace_id, wall_ms()),
    };
    if let Some(refused) = refused {
        notice(refused);
    }
    let upload = match upload(session, save).await {
        Ok(upload) => upload,
        Err(error) => {
            let _ = pending.remove(workspace_id, &save.operation_id);
            return Err(error);
        }
    };
    let params = serde_json::to_value(save.save_params(upload, DEADLINE_MS)).expect("params serialize");
    let operation = match session.call("file.save", params).await {
        Err(lost) => {
            return Err(Error::Unknown { operation_id: save.operation_id.clone(), message: describe(&lost) });
        }
        Ok(Err(error)) if scryne_client::pending::may_have_run(&error) => {
            return Err(Error::Unknown { operation_id: save.operation_id.clone(), message: error.message });
        }
        Ok(Err(error)) => {
            let _ = pending.remove(workspace_id, &save.operation_id);
            return Err(Error::Failed(error.message));
        }
        Ok(Ok(value)) => serde_json::from_value::<Accepted>(value).map_err(|e| Error::Failed(e.to_string()))?.operation,
    };
    let outcome = save.settle(pending, workspace_id, &operation);
    if outcome == Outcome::Running {
        return Err(Error::Unknown {
            operation_id: save.operation_id.clone(),
            message: "the save is still running".into(),
        });
    }
    Ok(outcome)
}

fn version_line(version: &FileVersion) -> String {
    let value = serde_json::to_value(version).unwrap_or_default();
    let text = |key: &str| value[key].as_str().unwrap_or("-").to_string();
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}",
        version.revision.as_str(),
        version.length.0,
        version.sha256.hex(),
        text("kind"),
        text("mediaType"),
        text("encodingHint"),
        text("lineEndings")
    )
}

/// `scry locate <path>`: its location, registering its directory as a
/// root when none contains it.
pub async fn locate_path(context: &Context, path: &str) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let absolute = connected.native_path(path)?;
    let located: Located = connected.query("file.locate", json!({"nativePath": absolute})).await?;
    connected.session.close().await;
    if located.root_added {
        eprintln!("scry: registered {} as a root", absolute.parent().unwrap_or(&absolute).display());
    }
    let revision = located.version.map_or_else(|| "absent".to_string(), |version| version.revision.as_str().into());
    println!("{}\t{revision}", display(&located.file));
    Ok(())
}

/// `scry stat <path>`: revision, length, SHA-256, kind, media type,
/// encoding, line endings; with `--sha256`, whether the bytes match.
pub async fn stat(context: &Context, path: &str, known: Option<&str>) -> Result<()> {
    let known = known
        .map(|hex| Digest::parse(hex).ok_or_else(|| Error::Usage(format!("{hex} is not a SHA-256"))))
        .transpose()?;
    let mut connected = connect_to(context).await?;
    let file = connected.location(path).await?;
    let mut params = json!({"file": file});
    if let Some(known) = known {
        params["knownSha256"] = json!(known);
    }
    let stat: Stat = connected.query("file.stat", params).await?;
    connected.session.close().await;
    println!("{}", version_line(&stat.version));
    match stat.hash_matches {
        Some(true) => println!("matches"),
        Some(false) => println!("differs"),
        None => {}
    }
    Ok(())
}

pub(crate) fn kind_name(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::File => "file",
        EntryKind::Directory => "directory",
        EntryKind::Symlink => "symlink",
        EntryKind::Other => "other",
    }
}

/// `scry ls-files <dir>`: kind and name of each entry, in name order.
pub async fn ls_files(context: &Context, path: &str) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let location = connected.location(path).await?;
    let mut cursor: Option<Id> = None;
    loop {
        let mut params = json!({"location": location, "limit": 500});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page: Page<FileEntry> = connected.query("file.list", params).await?;
        for entry in page.items {
            let hidden = if entry.hidden { "\thidden" } else { "" };
            println!("{}\t{}{hidden}", kind_name(entry.kind), entry.name.value);
        }
        match page.next_cursor {
            None => break,
            next => cursor = next,
        }
    }
    connected.session.close().await;
    Ok(())
}

/// The file's version: the one the user names, or a fresh stat.
async fn version_at(connected: &mut Connected, file: &Location, revision: Option<&str>) -> Result<FileVersion> {
    let version = connected.stat_of(file).await?;
    match revision {
        Some(revision) if revision != version.revision.as_str() => {
            Err(Error::Failed(format!("the file is at {}, not {revision}", version.revision.as_str())))
        }
        _ => Ok(version),
    }
}

/// `scry cat <path>`: the bytes, checked whole, on standard output.
pub async fn cat(context: &Context, path: &str, revision: Option<&str>) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let file = connected.location(path).await?;
    let version = version_at(&mut connected, &file, revision).await?;
    let bytes = connected.download(&file, version).await?;
    connected.session.close().await;
    io::stdout().write_all(&bytes).map_err(|error| Error::Failed(error.to_string()))
}

/// `scry get <path> <out>`: the bytes into `out`; prints the revision.
pub async fn get(context: &Context, path: &str, out: &str, revision: Option<&str>) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let file = connected.location(path).await?;
    let version = version_at(&mut connected, &file, revision).await?;
    let revision = version.revision.clone();
    let bytes = connected.download(&file, version).await?;
    connected.session.close().await;
    std::fs::write(out, bytes).map_err(|error| Error::Failed(format!("{out}: {error}")))?;
    println!("{}", revision.as_str());
    Ok(())
}

fn read_input(from: Option<&str>) -> Result<Vec<u8>> {
    if let Some(path) = from {
        return std::fs::read(path).map_err(|error| Error::Failed(format!("{path}: {error}")));
    }
    let mut bytes = Vec::new();
    io::stdin().read_to_end(&mut bytes).map_err(|error| Error::Failed(error.to_string()))?;
    Ok(bytes)
}

/// What a finished save prints, or the failure it is.
fn report(outcome: Outcome) -> Result<FileVersion> {
    match outcome {
        Outcome::Saved { version, effect } => {
            let effect = serde_json::to_value(effect).unwrap_or_default();
            println!("{}\t{}", version.revision.as_str(), effect.as_str().unwrap_or_default());
            Ok(*version)
        }
        Outcome::Conflict { current } => {
            let current = current.map_or_else(|| "unknown".to_string(), |revision| revision.as_str().to_string());
            Err(Error::Failed(format!("conflict: the file changed; it is now at {current}")))
        }
        Outcome::Failed(error) => Err(Error::Failed(error.message)),
        Outcome::Unknown(operation) => {
            let message = operation.error.map_or_else(|| "the outcome is unknown".to_string(), |error| error.message);
            Err(Error::Unknown { operation_id: operation.operation_id, message })
        }
        Outcome::Running => unreachable!("a running save is reported unknown"),
    }
}

/// `scry put <path> --rev R | --create`: saves standard input, or
/// `--from`, conditionally on the revision the user observed.
pub async fn put(context: &Context, path: &str, revision: Option<&str>, from: Option<&str>) -> Result<()> {
    let expected =
        revision.map(|revision| Id::new(revision).map_err(|_| Error::Usage(format!("{revision} is not a revision"))));
    let expected = expected.transpose()?;
    let bytes = read_input(from)?;
    let mut connected = connect_to(context).await?;
    let target = connected.location(path).await?;
    let save = LightSave::new(scryned::server::new_id(), target, expected, bytes);
    let outcome = connected.light_save(&save).await?;
    connected.session.close().await;
    report(outcome).map(|_| ())
}

fn change_line(change: &scryne_protocol::events::FileChange) -> String {
    let kind = serde_json::to_value(change.kind).unwrap_or_default();
    let mut line = format!("{}\t{}", kind.as_str().unwrap_or_default(), display(&change.location));
    if let Some(to) = &change.to {
        line.push('\t');
        line.push_str(&display(to));
    }
    line
}

/// `scry watch <path>...`: `watching` and the subscription, then one line
/// per change. Changes are hints. It stops after `count` events, or when
/// the daemon ends the watch (exit 1).
pub async fn watch(context: &Context, paths: &[String], count: Option<u64>) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let mut locations = Vec::new();
    for path in paths {
        locations.push(connected.location(path).await?);
    }
    let watching: Watching = connected.query("file.watch", json!({"locations": locations})).await?;
    println!("watching\t{}", watching.subscription_id.as_str());
    let _ = io::stdout().flush();
    let mut seen = 0;
    while count.is_none_or(|count| seen < count) {
        while let Some(event) = connected.session.events.pop_front() {
            match event {
                DaemonEvent::File(event) if event.subscription_id == watching.subscription_id => {
                    for change in &event.changes {
                        println!("{}", change_line(change));
                    }
                    let _ = io::stdout().flush();
                    seen += 1;
                }
                DaemonEvent::ResyncRequired(resync) if resync.subscription_id == watching.subscription_id => {
                    return Err(Error::Failed(format!("the watch ended ({}); watch again", resync.reason)));
                }
                _ => {}
            }
        }
        if count.is_some_and(|count| seen >= count) {
            break;
        }
        connected.pump().await?;
    }
    connected.session.close().await;
    Ok(())
}

/// The editor in `$VISUAL`, else `$EDITOR`.
struct Editor(OsString);

fn editor() -> Result<Editor> {
    ["VISUAL", "EDITOR"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())
        .map(Editor)
        .ok_or_else(|| Error::Usage("set $VISUAL or $EDITOR".into()))
}

impl Editor {
    /// The editor run on `file`. A value naming an existing file is the
    /// program, spaces and all. Otherwise, as Git does, a Unix shell runs
    /// the value with the file as its last argument, so it may carry
    /// arguments and quotes; on Windows it is split on whitespace outside
    /// double quotes.
    fn command(&self, file: &Path) -> std::process::Command {
        let mut command = if Path::new(&self.0).is_file() {
            std::process::Command::new(&self.0)
        } else if cfg!(windows) {
            let words = split_quoted(&self.0.to_string_lossy());
            let mut command = std::process::Command::new(words.first().map_or("", String::as_str));
            command.args(words.iter().skip(1));
            command
        } else {
            let mut script = self.0.clone();
            script.push(r#" "$@""#);
            let mut command = std::process::Command::new("sh");
            command.arg("-c").arg(script).arg(&self.0);
            command
        };
        command.arg(file);
        command
    }
}

impl std::fmt::Display for Editor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.to_string_lossy().fmt(formatter)
    }
}

/// Words separated by whitespace outside double quotes, with the quotes
/// removed: how a Windows editor setting names a program and its
/// arguments.
fn split_quoted(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_with(String::new);
            }
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    words
}

/// A copy `scry edit` keeps until it is saved, in its own private folder
/// under the client state's `edits`, named after the file so the editor
/// sees its extension. Beside the folder, `<ID>.json` records what a later
/// `scry edit --resume` needs. Kept copies are not the TUI's drafts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    workspace_id: Id,
    location: Location,
    /// The file as the user named it, on the daemon's host.
    path: String,
    /// The revision the copy was downloaded at.
    revision: Revision,
    /// When it was downloaded, in milliseconds since the Unix epoch.
    downloaded_ms: u64,
    /// The copy's name in its folder.
    name: String,
}

fn edits(context: &Context) -> PathBuf {
    context.client.state.join("edits")
}

impl Kept {
    fn copy(&self, context: &Context, id: &Id) -> PathBuf {
        edits(context).join(id.as_str()).join(&self.name)
    }

    fn record(context: &Context, id: &Id) -> PathBuf {
        edits(context).join(format!("{}.json", id.as_str()))
    }

    /// Keeps `bytes` as a new copy and records it; its ID.
    fn keep(&self, context: &Context, bytes: &[u8]) -> Result<Id> {
        let id = scryned::server::new_id();
        let fail = |error: std::io::Error| Error::Failed(format!("cannot keep the copy: {error}"));
        scryned::platform::private_dir(&edits(context).join(id.as_str())).map_err(fail)?;
        std::fs::write(self.copy(context, &id), bytes).map_err(fail)?;
        let record = serde_json::to_vec(self).expect("a kept copy serializes");
        scryned::platform::write_private(&Self::record(context, &id), &record).map_err(fail)?;
        Ok(id)
    }

    fn load(context: &Context, id: &Id) -> Option<Self> {
        let bytes = scryned::platform::read_private(&Self::record(context, id)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Forgets a copy once it is saved.
    fn release(context: &Context, id: &Id) {
        let _ = std::fs::remove_dir_all(edits(context).join(id.as_str()));
        let _ = std::fs::remove_file(Self::record(context, id));
    }
}

/// How long ago, roughly: seconds, minutes, hours or days.
fn age(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

/// `scry edit` with no path: each kept copy's ID, file and age, oldest
/// first.
pub fn kept(context: &Context) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(edits(context)) else { return Ok(()) };
    let mut kept: Vec<(Id, Kept)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let id = Id::new(name.to_str()?.strip_suffix(".json")?).ok()?;
            Some((id.clone(), Kept::load(context, &id)?))
        })
        .collect();
    kept.sort_by(|a, b| (a.1.downloaded_ms, a.0.as_str()).cmp(&(b.1.downloaded_ms, b.0.as_str())));
    let now = wall_ms();
    for (id, copy) in kept {
        println!("{}\t{}\t{}", id.as_str(), copy.path, age(now.saturating_sub(copy.downloaded_ms)));
    }
    Ok(())
}

/// `scry edit <path>`: downloads the file, keeps a copy, runs the editor on
/// it with no connection open, and saves the copy over a new connection at
/// the downloaded revision. On conflict or any failure the copy is kept and
/// both revisions are printed.
pub async fn edit(context: &Context, path: &str) -> Result<()> {
    let command = editor()?;
    let mut connected = connect_to(context).await?;
    let file = connected.location(path).await?;
    let shown = connected.native_path(path)?.display().to_string();
    let version = connected.stat_of(&file).await?;
    let revision = version.revision.clone();
    let bytes = connected.download(&file, version).await?;
    let name = file.segments.last().map_or_else(|| "file".to_string(), |name| name.value.replace(['/', '\\'], "_"));
    let kept = Kept {
        workspace_id: connected.workspace_id.clone(),
        location: file,
        path: shown,
        revision,
        downloaded_ms: wall_ms(),
        name,
    };
    let id = kept.keep(context, &bytes)?;
    let copy = kept.copy(context, &id);
    // Nothing answers the daemon's pings while the editor runs, and it
    // closes a connection without them after 30 seconds; a route's helper
    // would also share the editor's console. So the connection closes now
    // and a new one saves. The save is conditional on the revision read, so
    // a change made in between is never overwritten.
    connected.session.close().await;
    let status = command.command(&copy).status();
    let keep = |why: String| {
        Error::Failed(format!(
            "{why}; `scry edit --resume {}` saves it; your copy is kept at {}",
            id.as_str(),
            copy.display()
        ))
    };
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => return Err(keep(format!("the editor exited with {status}; nothing was saved"))),
        Err(error) => return Err(keep(format!("cannot run {command}: {error}"))),
    }
    Box::pin(save_kept(context, &id, &kept)).await
}

/// `scry edit --resume <ID>`: saves a kept copy at its recorded revision.
pub async fn resume(context: &Context, id: &str) -> Result<()> {
    let id = Id::new(id).map_err(|_| Error::Usage(format!("{id} is not a kept copy's ID")))?;
    let kept = Kept::load(context, &id)
        .ok_or_else(|| Error::Failed(format!("no kept copy {}; `scry edit` lists them", id.as_str())))?;
    Box::pin(save_kept(context, &id, &kept)).await
}

/// Saves a kept copy at its recorded revision over a new connection, and
/// forgets it once saved. On conflict or any failure it stays.
async fn save_kept(context: &Context, id: &Id, kept: &Kept) -> Result<()> {
    let copy = kept.copy(context, id);
    let keep = |why: String| {
        Error::Failed(format!(
            "{why}; `scry edit --resume {}` saves it; your copy is kept at {}",
            id.as_str(),
            copy.display()
        ))
    };
    let kept_unknown = |operation_id: Id, message: String| Error::Unknown {
        operation_id,
        message: format!("{message}; your copy is kept at {}", copy.display()),
    };
    let edited = std::fs::read(&copy).map_err(|error| keep(error.to_string()))?;
    let mut connected = match connect_to(context).await {
        Ok(connected) => connected,
        Err(Error::Failed(why) | Error::Usage(why)) => return Err(keep(why)),
        Err(Error::Unknown { message, .. }) => return Err(keep(message)),
    };
    if connected.workspace_id != kept.workspace_id {
        let here = connected.workspace_id.as_str().to_string();
        connected.session.close().await;
        return Err(keep(format!(
            "the copy is of workspace {}, not {here}; name a profile of it with --connection",
            kept.workspace_id.as_str()
        )));
    }
    let (file, revision) = (&kept.location, &kept.revision);
    let save = LightSave::new(scryned::server::new_id(), file.clone(), Some(revision.clone()), edited);
    // A lost connection is an unknown outcome; the copy stays.
    let outcome = match connected.light_save(&save).await {
        Ok(outcome) => outcome,
        Err(Error::Unknown { operation_id, message }) => return Err(kept_unknown(operation_id, message)),
        Err(Error::Failed(why) | Error::Usage(why)) => return Err(keep(why)),
    };
    match outcome {
        Outcome::Conflict { current } => {
            let now = current.map_or_else(|| "unknown".to_string(), |revision| revision.as_str().to_string());
            eprintln!("scry: conflict: you edited {}, the file is now at {now}", revision.as_str());
            if let Some(current) = current_text(&mut connected, file).await
                && let Ok(mine) = std::str::from_utf8(&save.bytes)
            {
                eprint!("{}", side_by_side(mine, &current, 38));
            }
            connected.session.close().await;
            println!("{}\t{now}", revision.as_str());
            Err(Error::Failed(format!(
                "keep yours with `scry put {} --rev {now} --from {}`; your copy is kept at {}",
                kept.path,
                copy.display(),
                copy.display()
            )))
        }
        Outcome::Saved { .. } => {
            connected.session.close().await;
            Kept::release(context, id);
            report(outcome).map(|_| ())
        }
        other => {
            connected.session.close().await;
            match report(other) {
                Err(Error::Failed(why)) => Err(keep(why)),
                Err(Error::Unknown { operation_id, message }) => Err(kept_unknown(operation_id, message)),
                result => result.map(|_| ()),
            }
        }
    }
}

/// The file's current text, when it is small UTF-8, for the side-by-side.
async fn current_text(connected: &mut Connected, file: &Location) -> Option<String> {
    let version = connected.stat_of(file).await.ok()?;
    if version.length.0 > 65_536 {
        return None;
    }
    String::from_utf8(connected.download(file, version).await.ok()?).ok()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use scryne_protocol::types::{Id, Name, Row};
    use serde_json::json;

    use super::{locate, split_quoted};

    #[test]
    fn a_path_resolves_to_its_closest_root() {
        let root = |id: &str, path: &str| Row {
            kind: "root".into(),
            id: Id::new(id).unwrap(),
            revision: Id::new("r").unwrap(),
            value: json!({"displayPath": path}).as_object().unwrap().clone(),
        };
        let rows = [root("outer", "/w"), root("inner", "/w/app"), root("other", "/x")];
        let workspace = Id::new("w").unwrap();
        let found = locate(&rows, &workspace, Path::new("/w/app/src/bin"), false).unwrap();
        assert_eq!((found.root_id.as_str(), found.segments), ("inner", vec![Name::utf8("src"), Name::utf8("bin")]));
        assert!(locate(&rows, &workspace, Path::new("/y"), false).is_none());
    }

    #[test]
    fn a_windows_editor_setting_splits_outside_double_quotes() {
        let words = split_quoted(r#""C:\Program Files\Microsoft VS Code\bin\code.cmd" --wait  -n"#);
        assert_eq!(words, [r"C:\Program Files\Microsoft VS Code\bin\code.cmd", "--wait", "-n"]);
        assert_eq!(split_quoted(r#"notepad.exe "" x"y z""#), ["notepad.exe", "", "xy z"]);
        assert_eq!(split_quoted("  "), Vec::<String>::new());
    }
}
