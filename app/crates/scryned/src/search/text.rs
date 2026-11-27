//! `search.text`: a job whose output stream carries one JSON line per
//! matching line, `{file, line, column, text}`. The walk runs on a blocking
//! thread and hands hits over a bounded channel; the stream holds at most
//! its window, so a slow client slows the search instead of growing a
//! buffer. Cancelling the operation, cancelling the stream or closing the
//! connection stops it, with what was sent recorded; reaching `maxResults`
//! ends it `partial`.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ignore::overrides::OverrideBuilder;
use regex::bytes::{Regex, RegexBuilder};
use scryne_protocol::events::OperationEvent;
use scryne_protocol::methods::{Call, SearchText, TextHit};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Count, Direction, Id, Operation, StreamDescriptor, StreamKind};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{location, relative, roots, walker};
use crate::files::limit;
use crate::ops::{Begun, Control, Failure, Stop};
use crate::server::dispatch::Context;
use crate::server::{Shared, pump};
use crate::state::event;
use crate::terminals::Conn;

/// The longest line searched; a file with a longer one is skipped and
/// counted in `skipped`.
pub const LINE_BYTES: usize = 1 << 20;
/// Bytes looked at for a NUL that marks a binary file, which is not searched.
const SNIFF: usize = 8192;
/// Hits waiting between the walk and the stream.
const QUEUED: usize = 64;
const QUERY_BYTES: usize = 1024;
const GLOBS: usize = 64;

/// What a search is asked to do, checked before admission.
struct Plan {
    roots: Vec<(Id, PathBuf)>,
    pattern: Regex,
    include: Vec<String>,
    exclude: Vec<String>,
    cap: u64,
}

#[derive(Default)]
struct Tally {
    results: u64,
    files: u64,
    skipped: u64,
    capped: bool,
}

impl Tally {
    fn value(&self, sent: u64) -> Value {
        json!({"results": sent, "files": self.files, "skipped": self.skipped})
    }
}

fn plan(shared: &Shared, params: &SearchText) -> Result<Plan, RpcError> {
    if params.query.is_empty() || params.query.len() > QUERY_BYTES {
        return Err(RpcError::invalid_params(format!("query is 1 to {QUERY_BYTES} bytes")));
    }
    let max = shared.limits.search_results;
    if params.max_results.is_some_and(|wanted| wanted > max) {
        return Err(limit("searchResults", max));
    }
    let source = if params.regex { params.query.clone() } else { regex::escape(&params.query) };
    let pattern = RegexBuilder::new(&source)
        .case_insensitive(!params.case_sensitive)
        .size_limit(1 << 20)
        .build()
        .map_err(|error| RpcError::invalid_params(format!("query: {error}")))?;
    let include = params.include_globs.clone().unwrap_or_default();
    let exclude = params.exclude_globs.clone().unwrap_or_default();
    if include.len() + exclude.len() > GLOBS {
        return Err(RpcError::invalid_params(format!("at most {GLOBS} globs")));
    }
    for glob in include.iter().chain(&exclude) {
        if glob.is_empty() || glob.starts_with('!') {
            return Err(RpcError::invalid_params(format!("glob {glob:?} is empty or negated")));
        }
        globset::Glob::new(glob).map_err(|error| RpcError::invalid_params(format!("glob {glob:?}: {error}")))?;
    }
    let roots = roots(shared, params.project_id.as_ref(), params.root_ids.as_deref())?;
    Ok(Plan { roots, pattern, include, exclude, cap: u64::from(params.max_results.unwrap_or(max)) })
}

/// One file's matching lines, sent as they are found. `false` when the
/// search must stop: the cap was passed, or nobody takes hits any more.
fn search_file(
    path: &Path,
    file: &scryne_protocol::types::Location,
    plan: &Plan,
    tally: &mut Tally,
    send: &mut dyn FnMut(Vec<u8>) -> bool,
) -> bool {
    let Ok(opened) = std::fs::File::open(path) else {
        tally.skipped += 1;
        return true;
    };
    let mut reader = BufReader::with_capacity(65_536, opened);
    match reader.fill_buf() {
        Ok(head) if head[..head.len().min(SNIFF)].contains(&0) => return true,
        Ok(_) => {}
        Err(_) => {
            tally.skipped += 1;
            return true;
        }
    }
    tally.files += 1;
    let (mut line, mut number) = (Vec::new(), 0_u32);
    loop {
        line.clear();
        let limit = u64::try_from(LINE_BYTES).expect("usize fits u64") + 1;
        match (&mut reader).take(limit).read_until(b'\n', &mut line) {
            Ok(0) => return true,
            Ok(_) if line.len() > LINE_BYTES && !line.ends_with(b"\n") => {
                tally.skipped += 1;
                return true;
            }
            Ok(_) => {}
            Err(_) => {
                tally.skipped += 1;
                return true;
            }
        }
        number = number.saturating_add(1);
        let text = line.strip_suffix(b"\n").unwrap_or(&line);
        let text = text.strip_suffix(b"\r").unwrap_or(text);
        let Some(found) = plan.pattern.find(text) else { continue };
        if tally.results >= plan.cap {
            tally.capped = true;
            return false;
        }
        let column = Count::try_from(found.start() + 1).unwrap_or(Count::MAX);
        let hit =
            TextHit { file: file.clone(), line: number, column, text: String::from_utf8_lossy(text).into_owned() };
        let mut record = serde_json::to_vec(&hit).expect("hits serialize");
        record.push(b'\n');
        if !send(record) {
            return false;
        }
        tally.results += 1;
    }
}

/// The walk: every file of every root, until it ends, stops, or passes
/// the cap.
fn scan(
    shared: &Shared,
    plan: &Plan,
    control: &Control,
    halt: &AtomicBool,
    send: &mut dyn FnMut(Vec<u8>) -> bool,
) -> Result<Tally, (Stop, Tally)> {
    let mut tally = Tally::default();
    for (root_id, root) in &plan.roots {
        let mut builder = walker(root);
        let mut overrides = OverrideBuilder::new(root);
        for glob in &plan.include {
            let _ = overrides.add(glob);
        }
        for glob in &plan.exclude {
            let _ = overrides.add(&format!("!{glob}"));
        }
        if let Ok(overrides) = overrides.build() {
            builder.overrides(overrides);
        }
        for entry in builder.build().filter_map(Result::ok) {
            if let Some(stop) = control.stop() {
                return Err((stop, tally));
            }
            if halt.load(Ordering::SeqCst) {
                return Err((Stop::Cancelled, tally));
            }
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let Some(rest) = relative(root, entry.path()) else { continue };
            let file = location(shared, root_id, &rest);
            if !search_file(entry.path(), &file, plan, &mut tally, send) {
                if tally.capped {
                    return Ok(tally);
                }
                return Err((Stop::Cancelled, tally));
            }
        }
    }
    Ok(tally)
}

/// Runs the search, feeding `stream`; the operation's outcome.
async fn run(
    shared: Arc<Shared>,
    conn: Conn,
    stream: u32,
    plan: Plan,
    control: Arc<Control>,
) -> Result<Value, Failure> {
    let (hits, mut taken) = tokio::sync::mpsc::channel::<Vec<u8>>(QUEUED);
    let halt = Arc::new(AtomicBool::new(false));
    let walk = {
        let (shared, control, halt) = (Arc::clone(&shared), Arc::clone(&control), Arc::clone(&halt));
        tokio::task::spawn_blocking(move || {
            let mut send = |record: Vec<u8>| hits.blocking_send(record).is_ok();
            scan(&shared, &plan, &control, &halt, &mut send)
        })
    };
    let (mut sent, mut gone) = (0_u64, false);
    while let Some(record) = taken.recv().await {
        if !pump::feed(&conn, stream, &record, &|| control.stop().is_some()).await {
            halt.store(true, Ordering::SeqCst);
            gone = true;
            break;
        }
        sent += 1;
        control.effects(scryne_protocol::types::Disposition::Partial);
    }
    drop(taken);
    let outcome = walk.await.map_err(|_| RpcError::app(ErrorKind::Io, "The search stopped unexpectedly"))?;
    match outcome {
        // Nobody takes the output any more: the search stopped as if
        // cancelled, with what was sent.
        Ok(tally) | Err((_, tally)) if gone => {
            control.evidence(tally.value(sent));
            Err(Failure::Stopped(Stop::Cancelled))
        }
        Ok(tally) => {
            if tally.capped {
                control.partial();
            }
            Ok(tally.value(sent))
        }
        Err((stop, tally)) => {
            control.evidence(tally.value(sent));
            Err(Failure::Stopped(stop))
        }
    }
}

/// `search.text`: checks, deduplication, a stream, admission, then the
/// search in the background. The reply is the running operation with its
/// `output` stream; the outcome follows as `event.operation`, before the
/// stream's final frame.
pub async fn text(
    shared: &Arc<Shared>,
    context: &Context,
    params: SearchText,
    received: Instant,
) -> Result<Operation, RpcError> {
    let args = Call::SearchText(params.clone()).params();
    if let Some(existing) = shared.ops.retained(&params.operation_id, "search.text", &args)? {
        return Ok(existing);
    }
    if shared.draining.load(Ordering::SeqCst) {
        return Err(RpcError::app(ErrorKind::Draining, "The daemon is draining"));
    }
    let plan = {
        let (shared, params) = (Arc::clone(shared), params.clone());
        tokio::task::spawn_blocking(move || plan(&shared, &params))
            .await
            .map_err(|_| RpcError::app(ErrorKind::Io, "Checking the search stopped"))??
    };
    let conn = context.conn.clone();
    let stream = conn.streams.lock().expect("streams lock").reserve(
        1,
        shared.limits.streams_per_connection,
        shared.limits.streams_global,
    )?[0];
    let operation = match shared.ops.begin(&params.operation_id, "search.text", &args, received, params.deadline_ms) {
        Ok(Begun::Run(operation)) => operation,
        Ok(Begun::Existing(operation)) => {
            conn.streams.lock().expect("streams lock").unreserve(1);
            return Ok(operation);
        }
        Err(error) => {
            conn.streams.lock().expect("streams lock").unreserve(1);
            return Err(error);
        }
    };
    let owner = operation.operation_id.clone();
    conn.streams.lock().expect("streams lock").open_out(stream, StreamKind::Job, (&owner, &owner), 0, None);
    let mut announced = operation;
    announced.output = Some(StreamDescriptor {
        stream,
        direction: Direction::Download,
        kind: StreamKind::Job,
        length: None,
        sha256: None,
        owner,
    });
    let running = shared.ops.running(&announced);
    let (shared, outlet) = (Arc::clone(shared), context.outlet.clone());
    tokio::spawn(async move {
        let done =
            shared.ops.run(announced, |control| run(Arc::clone(&shared), conn.clone(), stream, plan, control)).await;
        outlet.force(event("event.operation", &OperationEvent { operation: done }));
        pump::finish(&conn, stream);
    });
    Ok(running)
}
