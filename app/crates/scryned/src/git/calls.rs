//! The Git methods: `git.discover` as a job, `git.refresh`, and the reads
//! `git.status`, `git.diff`, `git.log` and `git.worktrees`.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use scryne_protocol::methods::{
    DiffBase, DiffResult, DiffTarget, GitDiff, GitDiscover, GitLog, GitStatus, GitStatusItem, PageParams, Queued,
    RepositoryRef, StatusFilter, Worktree, Worktrees,
};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{
    Digest, Direction, Hasher, Id, Location, Operation, Page, StreamDescriptor, StreamKind, Time, U64,
};
use serde::Serialize;
use serde_json::Value;
use tokio::time::Instant;

use super::discover;
use super::parse::{self, Fields, LOG_FORMAT, WorktreeParser};
use crate::files::{Files, limit, within};
use crate::platform;
use crate::server::dispatch::{Context, page_of};
use crate::server::{Shared, new_id, pump};

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("results serialize")
}

/// `git.discover`: the walk and observations as a job.
pub async fn discover_job(shared: &Arc<Shared>, operation: Operation, params: GitDiscover) -> Operation {
    let deadline = Instant::now() + std::time::Duration::from_millis(u64::from(params.deadline_ms));
    shared
        .ops
        .run(operation, |control| async move {
            discover(shared, &params.root_id, Some(control), deadline).await.map(|found| to_value(&found))
        })
        .await
}

/// `git.refresh`: `unsupported` once a resolution found no Git.
pub fn refresh(shared: &Shared, repository: Option<&Id>) -> Result<Value, RpcError> {
    if let Some(searched) = shared.git.missing() {
        return Err(RpcError::app(ErrorKind::Unsupported, searched));
    }
    Ok(to_value(&Queued { queued: shared.git.refresh(repository)? }))
}

fn wanted(filter: Option<StatusFilter>, item: &GitStatusItem) -> bool {
    use scryne_protocol::methods::ChangeStatus;
    let conflict = item.status == ChangeStatus::Conflict;
    match filter.unwrap_or(StatusFilter::All) {
        StatusFilter::All => true,
        StatusFilter::Staged => item.staged && !conflict,
        StatusFilter::Unstaged => item.unstaged && !conflict,
        StatusFilter::Untracked => item.status == ChangeStatus::Untracked,
        StatusFilter::Conflicts => conflict,
    }
}

/// `git.status`: a fresh observation for the first page; later pages
/// come from the same observation, or `historyLost` once a newer one
/// replaced it.
pub async fn status(shared: &Arc<Shared>, params: GitStatus, deadline: Instant) -> Result<Value, RpcError> {
    let program = super::program(shared).await?;
    let items = match params.cursor {
        None => super::observe(shared, &params.repository_id, &program.path, deadline).await?,
        Some(_) => shared.git.items(&params.repository_id)?,
    };
    let filtered: Vec<GitStatusItem> = items.iter().filter(|item| wanted(params.filter, item)).cloned().collect();
    page_of(shared, &filtered, &PageParams { cursor: params.cursor, limit: params.limit })
}

/// A location inside a repository as the path Git takes, `/`-separated
/// from the top; `None` for the top itself.
fn relative(
    shared: &Shared,
    top: &Path,
    case_sensitive: bool,
    location: &Location,
) -> Result<Option<OsString>, RpcError> {
    let place = shared.files.place(shared, location)?;
    if !within(&place.entry, top, case_sensitive) {
        return Err(RpcError::invalid_params("The path is not in this repository"));
    }
    let mut path = OsString::new();
    for part in place.entry.components().skip(top.components().count()) {
        if !path.is_empty() {
            path.push("/");
        }
        path.push(part.as_os_str());
    }
    Ok((!path.is_empty()).then_some(path))
}

/// A revision argument: never an option, never empty or long.
fn revision(text: &str) -> Result<OsString, RpcError> {
    if text.is_empty() || text.len() > 1024 || text.starts_with('-') || text.contains(['\0', ' ', '\n']) {
        return Err(RpcError::invalid_params(format!("{text:?} is not a revision")));
    }
    Ok(OsString::from(text))
}

/// A `git.log` range: revisions, and the few options that select refs.
fn range(text: Option<&str>) -> Result<Vec<OsString>, RpcError> {
    let Some(text) = text else { return Ok(vec![OsString::from("HEAD")]) };
    if text.len() > 1024 {
        return Err(RpcError::invalid_params("range exceeds 1024 bytes"));
    }
    let selects = |token: &str| {
        matches!(token, "--not" | "--all" | "--branches" | "--tags" | "--remotes")
            || ["--branches=", "--tags=", "--remotes="].iter().any(|prefix| token.starts_with(prefix))
    };
    let tokens: Vec<OsString> = text
        .split_whitespace()
        .map(|token| if selects(token) && !token.contains('\0') { Ok(OsString::from(token)) } else { revision(token) })
        .collect::<Result<_, _>>()?;
    if tokens.is_empty() {
        return Err(RpcError::invalid_params("range is empty"));
    }
    Ok(tokens)
}

/// Whether the index tracks `path`, and whether it is ignored.
async fn tracking(
    shared: &Shared,
    git: &Path,
    top: &Path,
    path: &OsStr,
    deadline: Instant,
) -> Result<(bool, bool), RpcError> {
    let runner = &shared.git.runner;
    let listing = [OsStr::new("--literal-pathspecs"), OsStr::new("ls-files"), OsStr::new("-z"), OsStr::new("--"), path];
    let tracked = !runner.text(git, top, &listing, deadline, 1 << 20).await?.is_empty();
    if tracked {
        return Ok((true, false));
    }
    let args: Vec<OsString> =
        ["check-ignore", "-q", "--"].into_iter().map(OsString::from).chain([path.into()]).collect();
    let ran = runner.run(git, top, &args, deadline, |_| Ok(ControlFlow::Continue(()))).await?;
    Ok((false, ran.code == Some(0)))
}

/// A patch spooled to protected daemon storage while it is hashed.
struct Spool {
    path: PathBuf,
    length: u64,
    digest: Digest,
}

impl Drop for Spool {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

async fn spool(
    shared: &Shared,
    git: &Path,
    top: &Path,
    args: &[OsString],
    deadline: Instant,
    no_index: bool,
) -> Result<Spool, RpcError> {
    let dir = shared.workspace.state_dir().join("git");
    platform::private_dir(&dir).map_err(|error| RpcError::app(ErrorKind::Io, format!("The spool: {error}")))?;
    let path = dir.join(format!("{}.patch", new_id().as_str()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| RpcError::app(ErrorKind::Io, format!("The spool: {error}")))?;
    let mut spooled = Spool { path, length: 0, digest: Digest::of(b"") };
    let (mut hasher, mut length) = (Hasher::default(), 0_u64);
    let max = u64::from(shared.limits.file_observation_bytes);
    let ran = shared
        .git
        .runner
        .run(git, top, args, deadline, |chunk| {
            length += u64::try_from(chunk.len()).expect("usize fits u64");
            if length > max {
                return Err(limit("fileObservationBytes", shared.limits.file_observation_bytes));
            }
            hasher.update(chunk);
            file.write_all(chunk).map_err(|error| RpcError::app(ErrorKind::Io, format!("The spool: {error}")))?;
            Ok(ControlFlow::Continue(()))
        })
        .await?;
    match ran.code {
        // `--no-index` exits 1 when the files differ.
        Some(1) if no_index => {}
        _ => ran.check("git diff")?,
    }
    spooled.length = length;
    spooled.digest = hasher.finish();
    Ok(spooled)
}

/// Whether a patch's header says the file is binary.
fn binary(spool: &Path) -> bool {
    let mut head = Vec::new();
    let _ = std::fs::File::open(spool).and_then(|file| file.take(65_536).read_to_end(&mut head));
    head.split(|&b| b == b'\n').any(|line| line.starts_with(b"Binary files ") && line.ends_with(b" differ"))
}

/// `git.diff`: the patch, spooled and hashed, then sent as a finite
/// download within the client's credit.
pub async fn diff(
    shared: &Arc<Shared>,
    context: &Context,
    params: GitDiff,
    deadline: Instant,
) -> Result<Value, RpcError> {
    let credit = params.credit.map_or(0, |credit| credit.0);
    if credit > u64::from(shared.limits.stream_window_bytes) {
        return Err(RpcError::invalid_params("credit is beyond the stream window"));
    }
    let program = super::program(shared).await?;
    let (top, _, case_sensitive) = shared.git.place(&params.repository_id)?;
    let path = relative(shared, &top, case_sensitive, &params.path)?
        .ok_or_else(|| RpcError::invalid_params("A diff names a file, not the repository"))?;
    let unified = params.context.map_or_else(|| "-U2147483647".to_string(), |lines| format!("-U{lines}"));
    let mut args: Vec<OsString> = [
        "--literal-pathspecs",
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "-M",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        &unified,
    ]
    .map(OsString::from)
    .to_vec();
    let worktree_side = matches!(params.target, DiffTarget::Named(DiffBase::Head | DiffBase::Worktree));
    let (tracked, ignored) = tracking(shared, &program.path, &top, &path, deadline).await?;
    let on_disk = shared.files.place(shared, &params.path).is_ok_and(|place| place.entry.is_file());
    let untracked = !tracked && on_disk;
    let no_index = untracked && worktree_side;
    if no_index {
        args.extend(["--no-index", "--", "/dev/null"].map(OsString::from));
        args.push(path);
    } else {
        match &params.target {
            DiffTarget::Named(DiffBase::Head) => args.push("HEAD".into()),
            DiffTarget::Named(DiffBase::Index) => args.push("--cached".into()),
            DiffTarget::Named(DiffBase::Worktree) => {}
            DiffTarget::Range { range } => {
                args.push(revision(&range.from)?);
                args.push(revision(&range.to)?);
            }
        }
        args.push("--".into());
        // A rename's patch needs both of its paths.
        let from =
            shared.git.items(&params.repository_id).ok().and_then(|items| {
                items.iter().find(|item| item.path == params.path).and_then(|item| item.from.clone())
            });
        args.push(path);
        if let Some(from) = from
            && let Ok(Some(from)) = relative(shared, &top, case_sensitive, &from)
        {
            args.push(from);
        }
    }
    let spooled = spool(shared, &program.path, &top, &args, deadline, no_index).await?;
    let is_binary = binary(&spooled.path);
    let owner = Id::new(format!("df{}", new_id().as_str())).expect("an Id");
    let stream = {
        let mut streams = context.conn.streams.lock().expect("streams lock");
        let stream = streams.reserve(1, shared.limits.streams_per_connection, shared.limits.streams_global)?[0];
        streams.open_file(stream, &owner, credit, spooled.digest);
        stream
    };
    let descriptor = StreamDescriptor {
        stream,
        direction: Direction::Download,
        kind: StreamKind::File,
        length: Some(U64(spooled.length)),
        sha256: Some(spooled.digest),
        owner,
    };
    let conn = context.conn.clone();
    tokio::spawn(async move {
        let Ok(mut file) = std::fs::File::open(&spooled.path) else {
            conn.streams.lock().expect("streams lock").close(stream);
            return;
        };
        let mut buffer = vec![0; 65_536];
        loop {
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) if pump::feed(&conn, stream, &buffer[..read], &|| false).await => {}
                // The stream went away, or the spool failed: the client
                // sees no final frame and the stream is closed.
                _ => {
                    conn.streams.lock().expect("streams lock").close(stream);
                    return;
                }
            }
        }
        pump::finish(&conn, stream);
        drop(spooled);
    });
    Ok(to_value(&DiffResult { patch: descriptor, binary: is_binary, ignored, untracked }))
}

/// `git.log`: commits of `range` (HEAD by default), newest first. Pages
/// bind the newest commit the first page saw.
pub async fn log(shared: &Arc<Shared>, params: GitLog, deadline: Instant) -> Result<Value, RpcError> {
    let program = super::program(shared).await?;
    let (top, _, case_sensitive) = shared.git.place(&params.repository_id)?;
    let revisions = range(params.range.as_deref())?;
    let path = match &params.path {
        Some(location) => relative(shared, &top, case_sensitive, location)?,
        None => None,
    };
    let max = usize::try_from(shared.limits.page_items).unwrap_or(usize::MAX);
    let limit = params.limit.map_or(max, |limit| usize::try_from(limit).unwrap_or(max)).clamp(1, max);
    let (bound, offset) = match &params.cursor {
        None => (None, 0),
        Some(cursor) => {
            let (bound, offset) = cursor.as_str().rsplit_once('-').ok_or_else(lost)?;
            (Some(bound.to_string()), offset.parse::<usize>().map_err(|_| lost())?)
        }
    };
    // One past the page tells whether another follows. Git counts in an int.
    let count = offset.checked_add(limit + 1).filter(|count| i32::try_from(*count).is_ok()).ok_or_else(lost)?;
    let mut args: Vec<OsString> = vec!["--literal-pathspecs".into(), "log".into(), LOG_FORMAT.into(), "-z".into()];
    args.push(format!("--max-count={count}").into());
    args.extend(revisions);
    args.push("--".into());
    args.extend(path.clone());
    // Of the commits before the page, only the newest is kept.
    let (mut newest, mut seen, mut entries) = (None, 0, Vec::new());
    let mut keep = |record: &[u8]| {
        if let Some(entry) = parse::log_entry(record) {
            newest.get_or_insert_with(|| entry.oid.clone());
            if seen >= offset {
                entries.push(entry);
            }
            seen += 1;
        }
        ControlFlow::Continue(())
    };
    let mut fields = Fields::default();
    let ran = shared
        .git
        .runner
        .run(&program.path, &top, &args, deadline, |chunk| {
            fields.feed(chunk, &mut keep).map_err(|error| RpcError::app(ErrorKind::Io, error))
        })
        .await?;
    ran.check("git log")?;
    fields.finish(&mut keep);
    let newest = newest.unwrap_or_default();
    let basis = serde_json::json!({"incarnation": shared.incarnation, "repository": params.repository_id,
        "range": params.range, "path": path.map(|path| path.to_string_lossy().into_owned()), "newest": newest});
    let snapshot = Id::new(format!("l{}", &Digest::of(basis.to_string().as_bytes()).hex()[..16])).expect("an Id");
    if bound.is_some_and(|bound| bound != snapshot.as_str()) || offset > seen {
        return Err(lost());
    }
    let more = entries.len() > limit;
    entries.truncate(limit);
    let end = offset + entries.len();
    let items: Vec<scryne_protocol::methods::Commit> = entries
        .iter()
        .map(|entry| scryne_protocol::methods::Commit {
            oid: entry.oid.clone(),
            parents: entry.parents.clone(),
            author: entry.author.clone(),
            date: Time::from_unix_millis(u64::try_from(entry.seconds).unwrap_or(0).saturating_mul(1000)),
            subject: entry.subject.clone(),
        })
        .collect();
    let next_cursor = more.then(|| Id::new(format!("{}-{end}", snapshot.as_str())).expect("a cursor is an Id"));
    Ok(to_value(&Page { items, next_cursor, snapshot_id: snapshot, total: None }))
}

fn lost() -> RpcError {
    RpcError::app(ErrorKind::HistoryLost, "The log changed; page it again")
}

/// `git.worktrees`: every worktree of the repository a root contains.
pub async fn worktrees(shared: &Arc<Shared>, params: &RepositoryRef, deadline: Instant) -> Result<Value, RpcError> {
    let program = super::program(shared).await?;
    let (top, ..) = shared.git.place(&params.repository_id)?;
    let args = ["worktree", "list", "--porcelain", "-z"].map(OsString::from);
    let mut parser = WorktreeParser::default();
    let mut fields = Fields::default();
    let ran = shared
        .git
        .runner
        .run(&program.path, &top, &args, deadline, |chunk| {
            fields
                .feed(chunk, &mut |field| {
                    parser.field(field);
                    ControlFlow::Continue(())
                })
                .map_err(|error| RpcError::app(ErrorKind::Io, error))
        })
        .await?;
    ran.check("git worktree list")?;
    let worktrees = parser
        .finish()
        .into_iter()
        .filter_map(|entry| {
            let path = platform::resolve(Path::new(&parse::native(&entry.path))).ok()?;
            Some(Worktree {
                location: Files::location_of(shared, &path)?,
                head: entry.head,
                branch: entry.branch,
                bare: entry.bare,
            })
        })
        .collect();
    Ok(to_value(&Worktrees { worktrees }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_take_revisions_and_ref_selectors_but_no_other_option() {
        assert_eq!(range(None).unwrap(), [OsString::from("HEAD")]);
        let unpushed = range(Some("HEAD --not --remotes")).unwrap();
        assert_eq!(unpushed, ["HEAD", "--not", "--remotes"].map(OsString::from));
        assert!(range(Some("main..topic --branches=feat/*")).is_ok());
        for bad in ["--output=/tmp/x", "-p", "HEAD --exec=x", "", "   "] {
            assert!(range(Some(bad)).is_err(), "{bad:?}");
        }
        assert!(revision("-x").is_err());
        assert!(revision("a b").is_err());
    }

    #[test]
    fn command_failures_carry_the_first_line_of_git_s_message() {
        let error = crate::git::command::failed("git log", 128, "\nfatal: bad revision 'nope'\nmore");
        assert_eq!(error.message, "git log: fatal: bad revision 'nope'");
        assert_eq!(error.kind(), Some(ErrorKind::Io));
    }
}
