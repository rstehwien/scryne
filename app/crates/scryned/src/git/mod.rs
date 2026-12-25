//! Git (protocol "Git"): read-only. The daemon resolves its Git program at
//! start and on every settings reload; with none, Git requests are
//! `unsupported` and discovery waits. Repositories are found under roots by
//! a bounded walk and observed with `git status --porcelain=v2`; each has a
//! `repository` row the daemon keeps current by polling its Git directory
//! and sweeping. Reads (`git.status/diff/log/worktrees`) run `git` itself,
//! at most `gitConcurrency` at once.

pub mod calls;
mod command;
pub mod parse;

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use globset::{Glob, GlobSet, GlobSetBuilder};
use scryne_protocol::Limits;
use scryne_protocol::methods::{Discovered, GitProgram, GitStatusItem};
use scryne_protocol::rows::{GitCounts, GitOperation, RepositoryValue};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Digest, Id, Location, Row};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::Instant;

pub use command::{Runner, Search, resolve};
use parse::{Fields, StatusParser};

use crate::environment::Variables;
use crate::files::{Files, within};
use crate::names;
use crate::ops::{Control, Failure, Stop};
use crate::server::Shared;
use crate::state::{put, remove};

/// How often Git directories are looked at for changes.
pub const POLL: Duration = Duration::from_secs(2);
/// How often every repository is observed while a subscription includes
/// `repository`, and otherwise.
pub const SWEEP_WATCHED: Duration = Duration::from_secs(60);
pub const SWEEP_IDLE: Duration = Duration::from_secs(300);

/// Files in a Git directory whose change means the repository changed.
const STAMPED: &[&str] = &[
    "HEAD",
    "index",
    "logs/HEAD",
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
    "rebase-merge",
    "rebase-apply",
    "FETCH_HEAD",
];
/// The same, in the common directory a linked worktree shares.
const COMMON_STAMPED: &[&str] = &["packed-refs", "refs/heads"];

/// The repository walk's bounds, from the `discovery` setting over the
/// limit-table defaults.
#[derive(Clone, Debug)]
pub struct Discovery {
    pub depth: u32,
    pub directories: u32,
    pub ms: u32,
    pub excludes: GlobSet,
}

impl Discovery {
    /// The `discovery` setting: `{depth?, directories?, ms?, excludes?}`;
    /// excludes are globs matched against directory names.
    pub fn parse(value: Option<&Value>, limits: &Limits) -> Result<Self, String> {
        let empty = serde_json::Map::new();
        let fields = match value {
            None => &empty,
            Some(Value::Object(fields)) => fields,
            Some(_) => return Err("discovery must be an object".into()),
        };
        if let Some(key) = fields.keys().find(|key| !["depth", "directories", "ms", "excludes"].contains(&key.as_str()))
        {
            return Err(format!("unknown discovery field {key:?}"));
        }
        let count = |key: &str, default: u32| match fields.get(key) {
            None => Ok(default),
            Some(value) => value
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| format!("discovery.{key} must be a Count")),
        };
        let mut excludes = GlobSetBuilder::new();
        match fields.get("excludes") {
            None => {}
            Some(Value::Array(globs)) => {
                for glob in globs {
                    let glob = glob.as_str().ok_or("discovery.excludes holds strings")?;
                    excludes.add(Glob::new(glob).map_err(|error| format!("discovery.excludes: {error}"))?);
                }
            }
            Some(_) => return Err("discovery.excludes must be an array".into()),
        }
        Ok(Self {
            depth: count("depth", limits.discovery_depth)?,
            directories: count("directories", limits.discovery_directories)?,
            ms: count("ms", limits.discovery_ms)?,
            excludes: excludes.build().map_err(|error| error.to_string())?,
        })
    }
}

/// A repository the daemon observes.
#[derive(Clone)]
struct Repo {
    location: Location,
    top: PathBuf,
    git_dir: PathBuf,
    common_dir: PathBuf,
    case_sensitive: bool,
    stamp: Vec<Option<(u64, u128)>>,
    /// The last observation's entries and their digest.
    items: Arc<Vec<GitStatusItem>>,
    digest: Option<Digest>,
    due: bool,
}

/// The Git program the daemon runs: its absolute path, and the first line
/// `git --version` printed.
#[derive(Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    pub version: String,
}

impl Program {
    pub fn info(&self) -> GitProgram {
        GitProgram { path: self.path.display().to_string(), version: self.version.clone() }
    }
}

/// A resolution's outcome: the program, or the places searched.
pub type Resolved = Result<Arc<Program>, String>;

/// One resolution of the Git program, made on first use.
struct Resolving {
    done: OnceLock<Resolved>,
    /// The outcome of the resolution this one replaced, reported until
    /// this one is done.
    before: Option<Resolved>,
}

pub struct Git {
    pub runner: Runner,
    repos: Mutex<HashMap<Id, Repo>>,
    wake: Arc<Notify>,
    limits: Limits,
    /// The daemon's own environment, where Git is looked for last.
    own: Variables,
    resolving: Mutex<Arc<Resolving>>,
}

/// A repository's ID: the same directory under the same root is the same
/// repository across restarts.
pub fn repository_id(location: &Location) -> Id {
    let basis = json!({"root": location.root_id, "segments": location.segments}).to_string();
    Id::new(format!("g{}", &Digest::of(basis.as_bytes()).hex()[..24])).expect("hex is an Id")
}

fn modified(meta: &std::fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos())
}

fn stamp_of(git_dir: &Path, common_dir: &Path) -> Vec<Option<(u64, u128)>> {
    let look = |path: PathBuf| std::fs::symlink_metadata(path).ok().map(|meta| (meta.len(), modified(&meta)));
    STAMPED
        .iter()
        .map(|name| look(git_dir.join(name)))
        .chain(COMMON_STAMPED.iter().map(|name| look(common_dir.join(name))))
        .collect()
}

fn operation_of(git_dir: &Path, conflicts: usize) -> GitOperation {
    let has = |name: &str| git_dir.join(name).exists();
    if has("rebase-merge") || has("rebase-apply") {
        GitOperation::Rebase
    } else if has("MERGE_HEAD") {
        GitOperation::Merge
    } else if has("CHERRY_PICK_HEAD") {
        GitOperation::CherryPick
    } else if has("REVERT_HEAD") {
        GitOperation::Revert
    } else if has("BISECT_LOG") {
        GitOperation::Bisect
    } else if conflicts > 0 {
        GitOperation::Conflict
    } else {
        GitOperation::None
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn not_found() -> RpcError {
    RpcError::app(ErrorKind::NotFound, "No such repository")
}

/// The result of walking a root for repositories.
struct Walk {
    found: Vec<PathBuf>,
    stopped_in: Option<PathBuf>,
}

/// A breadth-first walk of `root` that never follows a link and stops at
/// a repository, within the directory and time budgets.
fn walk(root: &Path, bounds: &Discovery, stop: &dyn Fn() -> Option<Stop>) -> Result<Walk, Stop> {
    let started = std::time::Instant::now();
    let budget = Duration::from_millis(u64::from(bounds.ms));
    let mut queue = VecDeque::from([(root.to_path_buf(), 0)]);
    let (mut found, mut visited) = (Vec::new(), 0);
    while let Some((dir, depth)) = queue.pop_front() {
        if let Some(stop) = stop() {
            return Err(stop);
        }
        if visited >= bounds.directories || started.elapsed() >= budget {
            return Ok(Walk { found, stopped_in: Some(dir) });
        }
        visited += 1;
        if std::fs::symlink_metadata(dir.join(".git")).is_ok() {
            found.push(dir);
            continue;
        }
        if depth >= bounds.depth {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut children: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter(|entry| !bounds.excludes.is_match(entry.file_name()))
            .map(|entry| entry.path())
            .collect();
        children.sort();
        queue.extend(children.into_iter().map(|child| (child, depth + 1)));
    }
    Ok(Walk { found, stopped_in: None })
}

impl Git {
    /// The Git service, looking for Git last on `own_path`: the daemon's
    /// own `PATH`, or a test's.
    pub fn new(limits: &Limits, own_path: Option<OsString>) -> Self {
        let is_path =
            |name: &OsStr| if cfg!(windows) { name.eq_ignore_ascii_case("PATH") } else { name == OsStr::new("PATH") };
        let mut own: Variables = std::env::vars_os().filter(|(name, _)| !is_path(name)).collect();
        own.extend(own_path.map(|path| (OsString::from("PATH"), path)));
        Self {
            runner: Runner::new(limits.git_concurrency),
            repos: Mutex::new(HashMap::new()),
            wake: Arc::new(Notify::new()),
            limits: limits.clone(),
            own,
            resolving: Mutex::new(Arc::new(Resolving { done: OnceLock::new(), before: None })),
        }
    }

    fn resolving(&self) -> Arc<Resolving> {
        Arc::clone(&self.resolving.lock().expect("resolution lock"))
    }

    /// The program the last finished resolution found, without waiting
    /// for one under way.
    pub fn known(&self) -> Option<GitProgram> {
        let resolving = self.resolving();
        let outcome = resolving.done.get().or(resolving.before.as_ref());
        outcome.and_then(|outcome| outcome.as_ref().ok()).map(|program| program.info())
    }

    /// Why Git requests fail now: the places searched, once a resolution
    /// found nothing.
    pub fn missing(&self) -> Option<String> {
        self.resolving().done.get().and_then(|outcome| outcome.as_ref().err().cloned())
    }

    /// Starts a new resolution, as a settings reload does: the next Git
    /// request, or the service's next round, makes it. Returns the
    /// resolution it replaced, for [`changed`].
    pub fn renew(&self) -> Replaced {
        let mut slot = self.resolving.lock().expect("resolution lock");
        let before = slot.done.get().cloned().or_else(|| slot.before.clone());
        let replaced = std::mem::replace(&mut *slot, Arc::new(Resolving { done: OnceLock::new(), before }));
        drop(slot);
        self.wake.notify_one();
        Replaced(replaced)
    }

    fn repos(&self) -> std::sync::MutexGuard<'_, HashMap<Id, Repo>> {
        self.repos.lock().expect("repositories lock")
    }

    /// A repository's top directory and location.
    pub fn place(&self, id: &Id) -> Result<(PathBuf, Location, bool), RpcError> {
        let repos = self.repos();
        let repo = repos.get(id).ok_or_else(not_found)?;
        Ok((repo.top.clone(), repo.location.clone(), repo.case_sensitive))
    }

    /// The entries of the last observation.
    pub fn items(&self, id: &Id) -> Result<Arc<Vec<GitStatusItem>>, RpcError> {
        self.repos().get(id).map(|repo| Arc::clone(&repo.items)).ok_or_else(not_found)
    }

    /// Queues one repository, or every one, to be observed again.
    pub fn refresh(&self, id: Option<&Id>) -> Result<u32, RpcError> {
        let mut repos = self.repos();
        let queued = if let Some(id) = id {
            repos.get_mut(id).ok_or_else(not_found)?.due = true;
            1
        } else {
            repos.values_mut().for_each(|repo| repo.due = true);
            repos.len()
        };
        drop(repos);
        self.wake.notify_one();
        Ok(count(queued))
    }

    /// A file the daemon changed: repositories containing it are observed
    /// again soon.
    pub fn touched(&self, path: &Path) {
        let mut touched = false;
        for repo in self.repos().values_mut() {
            if within(path, &repo.top, repo.case_sensitive) {
                repo.due = true;
                touched = true;
            }
        }
        if touched {
            self.wake.notify_one();
        }
    }

    /// Repositories to observe now: due, changed in their Git directory,
    /// or every one at a sweep.
    fn due(&self, sweep: bool) -> Vec<Id> {
        let snapshot: Vec<(Id, Repo)> = self.repos().iter().map(|(id, repo)| (id.clone(), repo.clone())).collect();
        snapshot
            .into_iter()
            .filter(|(_, repo)| sweep || repo.due || stamp_of(&repo.git_dir, &repo.common_dir) != repo.stamp)
            .map(|(id, _)| id)
            .collect()
    }

    /// Forgets the repositories of a removed root.
    pub fn forget_root(&self, root: &Id) {
        self.repos().retain(|_, repo| &repo.location.root_id != root);
    }
}

/// Resolves the Git program for `shared`: blocking, as the login
/// environment may still be being captured.
fn resolve_for(shared: &Shared) -> Resolved {
    let setting = shared.workspace.git_setting();
    let login = || shared.workspace.environment();
    let tools: &dyn Fn() -> bool = &command::tools_installed;
    let shim = cfg!(target_os = "macos").then_some((Path::new("/usr/bin/git"), tools));
    let search = Search { setting: setting.as_deref(), login: &login, own: &shared.git.own, shim };
    match resolve(&search) {
        Ok(path) => {
            let version = command::version_of(&path);
            crate::log!("Git: {} ({version})", path.display());
            Ok(Arc::new(Program { path, version }))
        }
        Err(searched) => {
            crate::log!("{searched}");
            Err(searched)
        }
    }
}

/// A resolution a reload replaced.
pub struct Replaced(Arc<Resolving>);

/// `resolving`'s outcome, made now if no one has made it, off the async
/// threads; one under way is waited for.
async fn finish(shared: &Arc<Shared>, resolving: Arc<Resolving>) -> Resolved {
    if let Some(done) = resolving.done.get() {
        return done.clone();
    }
    let shared = Arc::clone(shared);
    tokio::task::spawn_blocking(move || resolving.done.get_or_init(|| resolve_for(&shared)).clone())
        .await
        .unwrap_or_else(|_| Err("Resolving Git stopped".into()))
}

/// The current resolution's outcome, made now if no one has made it.
pub async fn resolved(shared: &Arc<Shared>) -> Resolved {
    finish(shared, shared.git.resolving()).await
}

/// Whether the current resolution found another program than `replaced`
/// did, once both are done.
pub async fn changed(shared: &Arc<Shared>, replaced: Replaced) -> bool {
    let info = |outcome: Resolved| outcome.ok().map(|program| program.info());
    let before = info(finish(shared, replaced.0).await);
    before != info(resolved(shared).await)
}

/// The program Git requests run, or `unsupported` naming the places
/// searched.
pub async fn program(shared: &Arc<Shared>) -> Result<Arc<Program>, RpcError> {
    resolved(shared).await.map_err(|searched| RpcError::app(ErrorKind::Unsupported, searched))
}

/// Observes a repository with one `status` run of `git` and publishes its
/// row when it changed. The entries are kept for `git.status` pages.
pub async fn observe(
    shared: &Arc<Shared>,
    id: &Id,
    program: &Path,
    deadline: Instant,
) -> Result<Arc<Vec<GitStatusItem>>, RpcError> {
    // No longer due from here on: a change reported while `git` runs, which
    // it may not see, makes it due again.
    let repo = {
        let mut repos = shared.git.repos();
        let repo = repos.get_mut(id).ok_or_else(not_found)?;
        repo.due = false;
        repo.clone()
    };
    let observed = run_status(shared, id, repo, program, deadline).await;
    if observed.is_err()
        && let Some(repo) = shared.git.repos().get_mut(id)
    {
        repo.due = true;
    }
    observed
}

/// [`observe`]'s run of `git`, on the repository as it was when it began.
async fn run_status(
    shared: &Arc<Shared>,
    id: &Id,
    repo: Repo,
    program: &Path,
    deadline: Instant,
) -> Result<Arc<Vec<GitStatusItem>>, RpcError> {
    let git = &shared.git;
    let stamp = stamp_of(&repo.git_dir, &repo.common_dir);
    let mut parser = StatusParser::new(usize::try_from(git.limits.git_status_entries).unwrap_or(usize::MAX));
    let mut fields = Fields::default();
    // Explicit so a user's `status.*` settings cannot change what is
    // reported.
    let args = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=normal", "--renames", "--ignored=no"]
        .map(Into::into);
    let ran = git
        .runner
        .run(program, &repo.top, &args, deadline, |chunk| {
            fields.feed(chunk, &mut |field| parser.field(field)).map_err(|error| RpcError::app(ErrorKind::Io, error))
        })
        .await;
    let ran = match ran {
        Ok(ran) => ran,
        Err(error) => {
            if !repo.top.join(".git").exists() {
                forget(shared, id);
            } else if error.kind() == Some(ErrorKind::Deadline) {
                crate::log!("git status in {} was killed at its deadline", repo.top.display());
                mark_slow(shared, id);
            }
            return Err(error);
        }
    };
    ran.check("git status")?;
    fields.finish(&mut |field| parser.field(field));
    let status = parser.finish();
    let remotes =
        git.runner.text(program, &repo.top, &[OsStr::new("remote")], deadline, 65_536).await.unwrap_or_default();
    let mut items = Vec::with_capacity(status.changes.len());
    let location = |path: &[u8]| {
        let mut location = repo.location.clone();
        location.segments.extend(parse::components(path).iter().map(|part| names::name(part)));
        location
    };
    for change in &status.changes {
        items.push(GitStatusItem {
            path: location(&change.path),
            status: change.status,
            staged: change.staged,
            unstaged: change.unstaged,
            from: change.from.as_deref().map(location),
        });
    }
    let slow = ran.elapsed > Duration::from_millis(u64::from(git.limits.git_slow_ms));
    let value = RepositoryValue {
        root_id: repo.location.root_id.clone(),
        location: repo.location.clone(),
        detached: status.branch.is_none() && status.oid.is_some(),
        head: status.branch.clone().or(status.oid.clone()),
        upstream: status.upstream.clone(),
        ahead: status.ahead,
        behind: status.behind,
        local_only: remotes.iter().all(u8::is_ascii_whitespace),
        operation: operation_of(&repo.git_dir, status.conflicts()),
        counts: GitCounts {
            staged: count(status.staged()),
            unstaged: count(status.unstaged()),
            untracked: count(status.untracked()),
            conflicts: count(status.conflicts()),
        },
        truncated: status.truncated,
        observed_at: shared.now(),
        slow,
    };
    let items = Arc::new(items);
    let digest = Digest::of(serde_json::to_string(&*items).expect("items serialize").as_bytes());
    let changed_items = repo.digest != Some(digest);
    if !publish(shared, id, &value, changed_items)? {
        // The root went while `git` ran: its repositories went with it.
        git.repos().remove(id);
        return Err(not_found());
    }
    if let Some(kept) = git.repos().get_mut(id) {
        kept.stamp = stamp;
        kept.items = Arc::clone(&items);
        kept.digest = Some(digest);
    }
    Ok(items)
}

/// Puts a repository row unless only its observation time changed, and
/// only while its root is there: an observation that ran across
/// `root.remove` must not bring the row back. False when the root is gone.
fn publish(shared: &Shared, id: &Id, value: &RepositoryValue, changed_items: bool) -> Result<bool, RpcError> {
    let Value::Object(object) = serde_json::to_value(value).expect("rows serialize") else {
        unreachable!("row values are objects")
    };
    shared.state.commit(shared.ops.now_ms(), |rows| {
        if !rows.contains_key(&("root".to_string(), value.root_id.clone())) {
            return Ok((Vec::new(), false));
        }
        if let Some(row) = rows.get(&("repository".to_string(), id.clone()))
            && !changed_items
        {
            let mut same = object.clone();
            same.insert("observedAt".into(), row.value.get("observedAt").cloned().unwrap_or(Value::Null));
            if same == row.value {
                return Ok((Vec::new(), true));
            }
        }
        let row = Row { kind: "repository".into(), id: id.clone(), revision: crate::server::new_id(), value: object };
        Ok((vec![put(row)], true))
    })
}

fn mark_slow(shared: &Shared, id: &Id) {
    let _ = shared.state.commit(shared.ops.now_ms(), |rows| {
        let Some(row) = rows.get(&("repository".to_string(), id.clone())) else { return Ok((Vec::new(), ())) };
        if row.value.get("slow") == Some(&json!(true)) {
            return Ok((Vec::new(), ()));
        }
        let mut value = row.value.clone();
        value.insert("slow".into(), json!(true));
        let row = Row { kind: row.kind.clone(), id: id.clone(), revision: crate::server::new_id(), value };
        Ok((vec![put(row)], ()))
    });
}

/// Drops a repository whose directory is gone, and its row.
fn forget(shared: &Shared, id: &Id) {
    shared.git.repos().remove(id);
    let _ = shared.workspace.commit_rows(&shared.state, shared.ops.now_ms(), |rows| {
        let mut changes = Vec::new();
        if rows.contains_key(&("repository".to_string(), id.clone())) {
            changes.push(remove("repository", id));
        }
        for root in rows.values().filter(|row| row.kind == "root" && row.value.get("repositoryId") == Some(&json!(id)))
        {
            let mut value = root.value.clone();
            value.insert("repositoryId".into(), Value::Null);
            changes.push(put(Row { revision: crate::server::new_id(), value, ..root.clone() }));
        }
        Ok(changes)
    });
}

/// `git rev-parse` of a directory: its work tree's top, Git directory and
/// common directory, or `None` outside a repository.
async fn locate(shared: &Shared, git: &Path, dir: &Path, deadline: Instant) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let args = ["rev-parse", "--path-format=absolute", "--show-toplevel", "--absolute-git-dir", "--git-common-dir"]
        .map(OsStr::new);
    let output = shared.git.runner.text(git, dir, &args, deadline, 3 * 65_536).await.ok()?;
    let text = String::from_utf8_lossy(&output).into_owned();
    let mut lines = text.lines();
    let mut next = || lines.next().and_then(|line| crate::platform::resolve(Path::new(line)).ok());
    Some((next()?, next()?, next()?))
}

/// Walks a root for repositories, registers and observes each, sets the
/// root's own repository, and drops rows of repositories no longer found
/// when the walk was complete. Without `control` it runs for the daemon,
/// as `root.add` and a start do. It runs the Git resolved when it began,
/// whatever a reload resolves meanwhile.
pub async fn discover(
    shared: &Arc<Shared>,
    root_id: &Id,
    control: Option<Arc<Control>>,
    deadline: Instant,
) -> Result<Discovered, Failure> {
    let root = shared.workspace.root_path(root_id).ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such root"))?;
    let program = program(shared).await?;
    let stop = {
        let control = control.clone();
        move || control.as_ref().and_then(|control| control.stop())
    };
    let walked = {
        let (root, bounds, stop) = (root.clone(), shared.workspace.discovery(), stop.clone());
        tokio::task::spawn_blocking(move || walk(&root, &bounds, &stop))
            .await
            .map_err(|_| RpcError::app(ErrorKind::Io, "The walk stopped"))?
            .map_err(Failure::Stopped)?
    };
    let mut candidates = walked.found.clone();
    if !candidates.contains(&root) {
        // A root inside a repository belongs to it.
        candidates.insert(0, root.clone());
    }
    let case_sensitive = shared.files.disk.case_sensitive(&root).unwrap_or(true);
    let (mut found, mut own) = (HashSet::new(), None);
    for dir in candidates {
        if let Some(stop) = stop() {
            return Err(Failure::Stopped(stop));
        }
        let Some((top, git_dir, common_dir)) = locate(shared, &program.path, &dir, deadline).await else { continue };
        if top != dir && dir != root {
            continue;
        }
        // A repository above every root has no location to report.
        let Some(location) = Files::location_of(shared, &top) else { continue };
        let id = repository_id(&location);
        if within(&root, &top, case_sensitive) {
            own = Some(id.clone());
        }
        if found.insert(id.clone()) {
            shared.git.repos().entry(id.clone()).or_insert_with(|| Repo {
                location: location.clone(),
                top: top.clone(),
                git_dir: git_dir.clone(),
                common_dir: common_dir.clone(),
                case_sensitive: shared.files.disk.case_sensitive(&top).unwrap_or(true),
                stamp: Vec::new(),
                items: Arc::new(Vec::new()),
                digest: None,
                due: true,
            });
            if observe(shared, &id, &program.path, deadline).await.is_ok()
                && let Some(control) = &control
            {
                control.effects(scryne_protocol::types::Disposition::Partial);
            }
        }
    }
    let complete = walked.stopped_in.is_none();
    if complete {
        shared.git.repos().retain(|id, repo| &repo.location.root_id != root_id || found.contains(id));
    }
    shared.workspace.commit_rows(&shared.state, shared.ops.now_ms(), |rows| {
        let mut changes = Vec::new();
        if complete {
            for row in rows.values().filter(|row| row.kind == "repository") {
                if row.value.get("rootId") == Some(&json!(root_id)) && !found.contains(&row.id) {
                    changes.push(remove("repository", &row.id));
                }
            }
        }
        if let Some(row) = rows.get(&("root".to_string(), root_id.clone())) {
            let wanted = json!(own);
            if row.value.get("repositoryId") != Some(&wanted) {
                let mut value = row.value.clone();
                value.insert("repositoryId".into(), wanted);
                changes.push(put(Row { revision: crate::server::new_id(), value, ..row.clone() }));
            }
        }
        Ok(changes)
    })?;
    let stopped_in = walked.stopped_in.and_then(|dir| Files::location_of(shared, &dir));
    Ok(Discovered { found: count(found.len()), stopped_in })
}

/// Discovers a root for the daemon in the background, as `root.add` asks.
pub fn discover_soon(shared: &Arc<Shared>, root_id: Id) {
    let shared = Arc::clone(shared);
    tokio::spawn(async move {
        let deadline = Instant::now() + Duration::from_millis(u64::from(shared.limits.job_deadline_max_ms));
        if let Err(Failure::Error(error) | Failure::Unknown(error)) = discover(&shared, &root_id, None, deadline).await
        {
            crate::log!("discovering repositories under root {}: {}", root_id.as_str(), error.message);
        }
    });
}

/// Starts the Git service: resolves Git, discovers every root once there
/// is a Git, then observes changed repositories every two seconds and
/// sweeps all of them every minute while a subscription includes
/// `repository`, every five otherwise. Without a Git it waits, looking
/// again after each reload.
pub fn start(shared: &Arc<Shared>) -> tokio::task::JoinHandle<()> {
    let weak: Weak<Shared> = Arc::downgrade(shared);
    let wake = Arc::clone(&shared.git.wake);
    tokio::spawn(async move {
        let mut discovered = false;
        let mut swept = Instant::now();
        loop {
            {
                let Some(shared) = weak.upgrade() else { return };
                let Ok(program) = resolved(&shared).await else {
                    drop(shared);
                    let _ = tokio::time::timeout(POLL, wake.notified()).await;
                    continue;
                };
                if !discovered {
                    discovered = true;
                    let deadline = Instant::now() + Duration::from_millis(u64::from(shared.limits.job_deadline_max_ms));
                    for root in shared.state.rows("root") {
                        let _ = discover(&shared, &root.id, None, deadline).await;
                    }
                    swept = Instant::now();
                }
                let every = if shared.state.watching("repository") { SWEEP_WATCHED } else { SWEEP_IDLE };
                let sweep = swept.elapsed() >= every;
                if sweep {
                    swept = Instant::now();
                }
                let deadline = Instant::now() + Duration::from_millis(u64::from(shared.limits.deadline_max_ms));
                let due = shared.git.due(sweep);
                let runs = due.iter().map(|id| observe(&shared, id, &program.path, deadline));
                for result in futures_util::future::join_all(runs).await {
                    if let Err(error) = result
                        && error.kind() != Some(ErrorKind::NotFound)
                    {
                        crate::log!("observing a repository: {}", error.message);
                    }
                }
            }
            let _ = tokio::time::timeout(POLL, wake.notified()).await;
        }
    })
}
