//! `scry git` and `scry search`: repository rows, discovery, status, diff,
//! log and worktrees; the name index and the text search job. Paths are
//! native paths on the daemon's host, printed and taken as the files
//! commands do.

use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Duration;

use scryne_protocol::frame::Frame;
use scryne_protocol::methods::{
    Accepted, Commit, DiffResult, Discovered, GitStatusItem, NameHits, OperationResult, Queued, RowsPage, Subscribed,
    Worktrees,
};
use scryne_protocol::types::{Digest, Id, Location, NameEncoding, Operation, OperationState, Page, Row, U64};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::native::{Woke, describe};
use crate::run::{Connected, Context, Error, Result, connect_to};

/// The longest a text search runs unless told otherwise.
pub const SEARCH_DEADLINE_MS: u32 = 600_000;
const DISCOVER_DEADLINE_MS: u32 = 120_000;

fn id(text: &str) -> Result<Id> {
    Id::new(text).map_err(|_| Error::Usage(format!("{text} is not an ID")))
}

/// Rows of one kind as they are now.
async fn rows(connected: &mut Connected, kind: &str) -> Result<Vec<Row>> {
    let subscribed: Subscribed = connected.query("state.subscribe", json!({"kinds": [kind]})).await?;
    let mut rows = Vec::new();
    let mut cursor: Option<Id> = None;
    loop {
        let mut params = json!({"snapshotId": subscribed.snapshot_id, "limit": 200});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page: RowsPage = connected.query("state.page", params).await?;
        rows.extend(page.rows);
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    let _: Value = connected.query("state.close", json!({"subscriptionId": subscribed.subscription_id})).await?;
    Ok(rows)
}

/// A location as a native path under its root's display path.
fn native(roots: &[Row], location: &Location) -> String {
    let base = roots
        .iter()
        .find(|row| row.id == location.root_id)
        .and_then(|row| row.value.get("displayPath").and_then(Value::as_str))
        .map_or_else(|| PathBuf::from(format!("{}:", location.root_id.as_str())), PathBuf::from);
    let mut path = base;
    for name in &location.segments {
        match name.encoding {
            NameEncoding::Utf8 => path.push(&name.value),
            _ => path.push(format!("<{}>", name.value)),
        }
    }
    path.display().to_string()
}

fn count(value: Option<u32>) -> String {
    value.map_or_else(|| "-".to_string(), |n| n.to_string())
}

/// `scry git repos`: ID, revision, path, head, ahead/behind, counts
/// (staged, unstaged, untracked, conflicts), operation and flags.
pub async fn repos(context: &Context) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let roots = rows(&mut connected, "root").await?;
    let repositories = rows(&mut connected, "repository").await?;
    connected.session.close().await;
    for row in repositories {
        let value: scryne_protocol::rows::RepositoryValue = serde_json::from_value(Value::Object(row.value.clone()))
            .map_err(|error| Error::Failed(format!("an unreadable repository row: {error}")))?;
        let counts = &value.counts;
        let mut flags = Vec::new();
        for (on, flag) in [
            (value.detached, "detached"),
            (value.local_only, "local"),
            (value.truncated, "truncated"),
            (value.slow, "slow"),
        ] {
            if on {
                flags.push(flag);
            }
        }
        println!(
            "{}\t{}\t{}\t{}\t+{} -{}\t{} {} {} {}\t{}\t{}",
            row.id.as_str(),
            row.revision.as_str(),
            native(&roots, &value.location),
            value.head.as_deref().unwrap_or("-"),
            count(value.ahead),
            count(value.behind),
            counts.staged,
            counts.unstaged,
            counts.untracked,
            counts.conflicts,
            serde_json::to_value(value.operation).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
            if flags.is_empty() { "-".to_string() } else { flags.join(",") },
        );
    }
    Ok(())
}

/// `scry git discover <root>`: walks a root for repositories.
pub async fn discover(context: &Context, root: &str) -> Result<()> {
    let root = id(root)?;
    let mut connected = connect_to(context).await?;
    let roots = rows(&mut connected, "root").await?;
    let operation = connected.mutate_within("git.discover", json!({"rootId": root}), DISCOVER_DEADLINE_MS).await?;
    connected.session.close().await;
    let found: Discovered = serde_json::from_value(operation.value.unwrap_or_default())
        .map_err(|error| Error::Failed(format!("an unreadable result: {error}")))?;
    println!("found\t{}", found.found);
    if let Some(stopped) = found.stopped_in {
        println!("stopped\t{}", native(&roots, &stopped));
    }
    Ok(())
}

/// `scry git refresh [repo]`: observe again soon.
pub async fn refresh(context: &Context, repository: Option<&str>) -> Result<()> {
    let repository = repository.map(id).transpose()?;
    let mut connected = connect_to(context).await?;
    let params = repository.map_or_else(|| json!({}), |repository| json!({"repositoryId": repository}));
    let queued: Queued = connected.query("git.refresh", params).await?;
    connected.session.close().await;
    println!("queued\t{}", queued.queued);
    Ok(())
}

/// Every item of a paged query.
async fn paged<T: serde::de::DeserializeOwned>(
    connected: &mut Connected,
    method: &str,
    params: Value,
    most: usize,
) -> Result<Vec<T>> {
    let mut items = Vec::new();
    let mut cursor: Option<Id> = None;
    loop {
        let mut params = params.clone();
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        let page: Page<T> = connected.query(method, params).await?;
        items.extend(page.items);
        match page.next_cursor {
            Some(next) if items.len() < most => cursor = Some(next),
            _ => break,
        }
    }
    items.truncate(most);
    Ok(items)
}

/// `scry git status <repo>`: status, staged and unstaged flags (`S`, `U`
/// or `.`), path, and the original path of a rename.
pub async fn status(context: &Context, repository: &str, filter: Option<&str>) -> Result<()> {
    let repository = id(repository)?;
    let mut params = json!({"repositoryId": repository, "limit": 200});
    if let Some(filter) = filter {
        params["filter"] = json!(filter);
    }
    let mut connected = connect_to(context).await?;
    let roots = rows(&mut connected, "root").await?;
    let items: Vec<GitStatusItem> = paged(&mut connected, "git.status", params, usize::MAX).await?;
    connected.session.close().await;
    for item in items {
        let flags = format!("{}{}", if item.staged { "S" } else { "." }, if item.unstaged { "U" } else { "." });
        let status =
            serde_json::to_value(item.status).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        let mut line = format!("{status}\t{flags}\t{}", native(&roots, &item.path));
        if let Some(from) = &item.from {
            line.push('\t');
            line.push_str(&native(&roots, from));
        }
        println!("{line}");
    }
    Ok(())
}

impl Connected {
    /// A finite download's bytes, credited as they arrive, checked against
    /// the descriptor and finished.
    async fn take(&mut self, descriptor: &scryne_protocol::types::StreamDescriptor) -> Result<Vec<u8>> {
        let limits = &self.session.initialized().limits;
        let (window, max) = (u64::from(limits.stream_window_bytes), limits.binary_payload_bytes);
        let max = usize::try_from(max).unwrap_or(usize::MAX);
        let stream = descriptor.stream;
        let (mut bytes, mut credited, mut done) = (Vec::new(), 0_u64, false);
        while !done {
            while let Some(raw) = self.session.frames.pop_front() {
                let frame =
                    Frame::decode(&raw, max).map_err(|error| Error::Failed(format!("a bad frame: {error:?}")))?;
                if frame.stream == stream {
                    bytes.extend_from_slice(frame.payload);
                    done = frame.last;
                }
            }
            if done {
                break;
            }
            let have = u64::try_from(bytes.len()).expect("usize fits u64");
            if have + window / 2 >= credited {
                credited = have + window;
                let _: Value = self.query("stream.credit", json!({"stream": stream, "through": U64(credited)})).await?;
                continue;
            }
            self.pump().await?;
        }
        let digest = Digest::of(&bytes);
        if Some(digest) != descriptor.sha256
            || descriptor.length.is_some_and(|length| u64::try_from(bytes.len()).ok() != Some(length.0))
        {
            return Err(Error::Failed("the patch did not match its digest".into()));
        }
        let _: Value = self.query("stream.finish", json!({"stream": stream, "sha256": digest})).await?;
        Ok(bytes)
    }
}

/// `scry git diff <repo> <path>`: the unified patch on standard output.
pub async fn diff(
    context: &Context,
    repository: &str,
    path: &str,
    target: &str,
    range: Option<&str>,
    lines: Option<u32>,
) -> Result<()> {
    let repository = id(repository)?;
    let target = match range {
        Some(range) => {
            let (from, to) = range.split_once("..").ok_or_else(|| Error::Usage("--range is FROM..TO".into()))?;
            json!({"range": {"from": from, "to": to}})
        }
        None => json!(target),
    };
    let mut connected = connect_to(context).await?;
    let location = connected.location(path).await?;
    let mut params = json!({"repositoryId": repository, "path": location, "target": target});
    if let Some(lines) = lines {
        params["context"] = json!(lines);
    }
    let result: DiffResult = connected.query("git.diff", params).await?;
    let bytes = connected.take(&result.patch).await?;
    connected.session.close().await;
    for (on, note) in [(result.binary, "binary"), (result.untracked, "untracked"), (result.ignored, "ignored")] {
        if on {
            eprintln!("scry: {path} is {note}");
        }
    }
    io::stdout().write_all(&bytes).map_err(|error| Error::Failed(error.to_string()))
}

/// `scry git log <repo>`: oid, date, author and subject, newest first.
pub async fn log(
    context: &Context,
    repository: &str,
    range: Option<&str>,
    path: Option<&str>,
    limit: usize,
) -> Result<()> {
    let repository = id(repository)?;
    let mut connected = connect_to(context).await?;
    let mut params = json!({"repositoryId": repository, "limit": limit.clamp(1, 200)});
    if let Some(range) = range {
        params["range"] = json!(range);
    }
    if let Some(path) = path {
        params["path"] = json!(connected.location(path).await?);
    }
    let commits: Vec<Commit> = paged(&mut connected, "git.log", params, limit).await?;
    connected.session.close().await;
    for commit in commits {
        println!("{}\t{}\t{}\t{}", commit.oid, commit.date.as_str(), commit.author, commit.subject);
    }
    Ok(())
}

/// `scry git worktrees <repo>`: path, branch, head, and `bare`.
pub async fn worktrees(context: &Context, repository: &str) -> Result<()> {
    let repository = id(repository)?;
    let mut connected = connect_to(context).await?;
    let roots = rows(&mut connected, "root").await?;
    let worktrees: Worktrees = connected.query("git.worktrees", json!({"repositoryId": repository})).await?;
    connected.session.close().await;
    for worktree in worktrees.worktrees {
        println!(
            "{}\t{}\t{}{}",
            native(&roots, &worktree.location),
            worktree.branch.as_deref().unwrap_or("-"),
            worktree.head.as_deref().unwrap_or("-"),
            if worktree.bare { "\tbare" } else { "" }
        );
    }
    Ok(())
}

/// Where a search looks.
pub struct Scope<'a> {
    pub roots: &'a [String],
    pub project: Option<&'a str>,
}

impl Scope<'_> {
    fn apply(&self, params: &mut Value) -> Result<()> {
        if !self.roots.is_empty() {
            params["rootIds"] = json!(self.roots.iter().map(|root| id(root)).collect::<Result<Vec<Id>>>()?);
        }
        if let Some(project) = self.project {
            params["projectId"] = json!(id(project)?);
        }
        Ok(())
    }
}

/// `scry search names <query>`: score and path, best first.
pub async fn names(context: &Context, query: &str, scope: &Scope<'_>, limit: Option<u32>) -> Result<()> {
    let mut params = json!({"query": query});
    scope.apply(&mut params)?;
    if let Some(limit) = limit {
        params["limit"] = json!(limit);
    }
    let mut connected = connect_to(context).await?;
    let roots = rows(&mut connected, "root").await?;
    let hits: NameHits = connected.query("search.names", params).await?;
    connected.session.close().await;
    for hit in &hits.items {
        println!("{}\t{}", hit.score, native(&roots, &hit.file));
    }
    if hits.truncated {
        eprintln!("scry: more files match; raise --limit");
    }
    Ok(())
}

/// What `scry search text` looks for.
pub struct Text<'a> {
    pub query: &'a str,
    pub regex: bool,
    pub case_sensitive: bool,
    pub include: &'a [String],
    pub exclude: &'a [String],
    pub max: Option<u32>,
}

/// Prints the complete lines of `pending` as `path:line:column:text`.
fn print_hits(pending: &mut Vec<u8>, roots: &[Row], shown: &mut u64) -> Result<()> {
    let mut out = io::stdout().lock();
    while let Some(end) = pending.iter().position(|&b| b == b'\n') {
        let line: Vec<u8> = pending.drain(..=end).collect();
        let hit: scryne_protocol::methods::TextHit =
            serde_json::from_slice(&line).map_err(|error| Error::Failed(format!("an unreadable hit: {error}")))?;
        let _ = writeln!(out, "{}:{}:{}:{}", native(roots, &hit.file), hit.line, hit.column, hit.text);
        *shown += 1;
    }
    let _ = out.flush();
    Ok(())
}

/// `scry search text <query>`: a job. Its operation ID goes to standard
/// error first; hits print as they arrive; `Ctrl+C` cancels it. A search
/// stopped at `--max` succeeds with a note; a cancelled or failed one
/// fails; a lost connection is an unknown outcome.
pub async fn text(context: &Context, search: &Text<'_>, scope: &Scope<'_>) -> Result<()> {
    let mut params = json!({"query": search.query, "regex": search.regex, "caseSensitive": search.case_sensitive});
    if !search.include.is_empty() {
        params["includeGlobs"] = json!(search.include);
    }
    if !search.exclude.is_empty() {
        params["excludeGlobs"] = json!(search.exclude);
    }
    if let Some(max) = search.max {
        params["maxResults"] = json!(max);
    }
    scope.apply(&mut params)?;
    let operation_id = scryned::server::new_id();
    params["operationId"] = json!(operation_id);
    params["deadlineMs"] = json!(SEARCH_DEADLINE_MS);
    let mut connected = connect_to(context).await?;
    let roots = rows(&mut connected, "root").await?;
    let lost = |lost: &scryne_client::connection::Lost| Error::Unknown {
        operation_id: operation_id.clone(),
        message: describe(lost),
    };
    let accepted: Accepted = match connected.session.call("search.text", params).await {
        Ok(Ok(value)) => serde_json::from_value(value).map_err(|error| Error::Failed(error.to_string()))?,
        Ok(Err(error)) => return Err(Error::Failed(error.message)),
        Err(error) => return Err(lost(&error)),
    };
    eprintln!("operation\t{}", operation_id.as_str());
    let Some(output) = accepted.operation.output.clone() else {
        return finish(&accepted.operation, 0);
    };
    let limits = &connected.session.initialized().limits;
    let (window, max) = (u64::from(limits.stream_window_bytes), limits.binary_payload_bytes);
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    let (interrupts, mut interrupted) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while tokio::signal::ctrl_c().await.is_ok() {
            if interrupts.send(()).is_err() {
                return;
            }
        }
    });
    let (mut received, mut credited, mut shown, mut done, mut cancelled) = (0_u64, 0_u64, 0_u64, false, false);
    let mut pending = Vec::new();
    while !done {
        while let Some(raw) = connected.session.frames.pop_front() {
            let frame = Frame::decode(&raw, max).map_err(|error| Error::Failed(format!("a bad frame: {error:?}")))?;
            if frame.stream == output.stream {
                received += u64::try_from(frame.payload.len()).expect("usize fits u64");
                pending.extend_from_slice(frame.payload);
                done = frame.last;
            }
        }
        print_hits(&mut pending, &roots, &mut shown)?;
        if done {
            break;
        }
        if received + window / 2 >= credited {
            credited = received + window;
            match connected
                .session
                .call("stream.credit", json!({"stream": output.stream, "through": U64(credited)}))
                .await
            {
                Ok(_) => {}
                Err(error) => return Err(lost(&error)),
            }
            continue;
        }
        match connected.session.wait(&mut interrupted, Duration::from_secs(30)).await {
            Ok(Woke::Other(Some(()))) if !cancelled => {
                cancelled = true;
                eprintln!("scry: cancelling");
                let _ = connected.session.call("operation.cancel", json!({"operationId": operation_id})).await;
            }
            Ok(_) => {}
            Err(error) => return Err(lost(&error)),
        }
    }
    let outcome: OperationResult =
        match connected.session.call("operation.get", json!({"operationId": operation_id})).await {
            Ok(Ok(value)) => serde_json::from_value(value).map_err(|error| Error::Failed(error.to_string()))?,
            Ok(Err(error)) => return Err(Error::Failed(error.message)),
            Err(error) => return Err(lost(&error)),
        };
    connected.session.close().await;
    match outcome.operation {
        Some(operation) => finish(&operation, shown),
        None => Err(Error::Unknown { operation_id, message: "the daemon holds no record of the search".into() }),
    }
}

/// The exit a finished search calls for.
fn finish(operation: &Operation, shown: u64) -> Result<()> {
    match operation.state {
        OperationState::Succeeded => {
            if operation.disposition == scryne_protocol::types::Disposition::Partial {
                eprintln!("scry: stopped at {shown} results; raise --max to see more");
            }
            Ok(())
        }
        OperationState::Unknown | OperationState::Accepted | OperationState::Running => Err(Error::Unknown {
            operation_id: operation.operation_id.clone(),
            message: "the search did not report an end".into(),
        }),
        _ => {
            let why = operation.error.as_ref().map_or("it stopped", |error| error.message.as_str());
            Err(Error::Failed(format!("the search ended after {shown} results: {why}")))
        }
    }
}
