//! What the TUI knows about each workspace: its connection, the daemon that
//! served it last, and the last rows it synchronized. Rows outlive the
//! connection, so a disconnected workspace keeps its projects and sessions,
//! shown as stale. Connection workers ([`super::link`]) produce the
//! [`Update`]s; nothing here does I/O.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use scryne_client::terminal::Replica;
use scryne_protocol::events::{Action, RowChange};
use scryne_protocol::methods::{GitProgram, SettingsError};
use scryne_protocol::screen::{RowData, Update as ScreenUpdate};
use scryne_protocol::types::{Id, Location, Row, Size, Version};
use serde_json::Value;

use super::glyphs::Glyph;
use crate::profiles::{Engine, Route};

/// The key of a session's `meta` that holds the name of the profile it
/// was started from, which this client writes at `terminal.create`: its
/// rows keep that name once the profile is no longer listed.
pub const PROFILE_NAME: &str = "profileName";

/// A workspace connection's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    /// Initialized and synchronized.
    Connected,
    /// The daemon, the route or the profile refused; retried only when asked.
    Refused(String),
    /// The daemon speaks another protocol version; retried only when asked.
    Incompatible {
        client: Version,
        server: Version,
    },
    /// `ssh` in `BatchMode` failed for want of an answer (a password, a
    /// key's passphrase or a host key), with what it said. Reconnect hands
    /// `ssh` the terminal to ask; nothing else retries it.
    Asks(String),
    /// Unreachable or lost; retried after `retry`.
    Disconnected {
        reason: String,
        retry: Option<Duration>,
    },
}

/// The daemon behind a workspace, as its initialize reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonInfo {
    pub version: String,
    pub protocol: Version,
    pub platform: String,
    pub workspace_id: Id,
    /// This client's connection, which a session's control names.
    pub connection_id: Id,
    /// The token this connection authenticated with, which Forget and
    /// revoke… revokes.
    pub credential_id: Id,
    /// The Git program the daemon runs; `None` when it found none.
    pub git: Option<GitProgram>,
}

/// What `daemon.settings` says of the daemon's settings file, read at
/// connect and again on `event.settingsChanged`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DaemonSettings {
    /// The Git program the daemon runs; `None` when it found none.
    pub git: Option<GitProgram>,
    /// Why the file on disk is not applied, with its line and column.
    pub error: Option<SettingsError>,
    /// The settings changed in the file that wait for the daemon's next
    /// start.
    pub pending_restart: Vec<String>,
    /// The file's native path on the daemon's host, as
    /// `daemon.settingsFile` says it; read at connect, `None` when the
    /// daemon serves no settings file or it was not read this time.
    pub file: Option<String>,
}

/// One changed file of a repository, as `git.status` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub status: String,
    pub staged: bool,
    pub unstaged: bool,
}

/// A repository's changed files; `truncated` when the list stopped short.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub files: Vec<ChangedFile>,
    pub truncated: bool,
}

/// What became of a terminal attachment, as a worker reports it.
#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    /// Attached; the checkpoint is on its way.
    Attached { limitations: Vec<String>, history_gap: bool },
    /// The checkpoint, verified; output follows from its sequence.
    Checkpoint(Box<Replica>),
    /// Output updates, in sequence.
    Output(Vec<ScreenUpdate>),
    /// The daemon replaced the attachment (a resize, a gap); the worker
    /// attaches again and the old screen stays, stale, until then.
    Reset(String),
    /// The output ended: the session exited.
    Ended,
    /// The daemon would not attach.
    Failed(String),
    /// Input, control or resize news for the user.
    Notice(String),
    /// History rows from `from`; rows before `base` are gone.
    History { from: u64, rows: Vec<RowData>, base: u64 },
    /// A deliberate resize met another client's control and was not made.
    Occupied(Size),
    /// A resize failed for another reason.
    ResizeFailed(String),
}

/// What a connection worker reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Link(Link),
    /// The worker started the local daemon, which did not answer, to
    /// connect: the status line says so.
    Started,
    Daemon(DaemonInfo),
    /// The daemon's settings as `daemon.settings` reports them, read at
    /// connect and again after they changed.
    Settings(Box<DaemonSettings>),
    /// A complete view replacing every row.
    Snapshot(Vec<Row>),
    /// One journal event's changes.
    Changes(Vec<RowChange>),
    /// The view stopped following the journal; a snapshot follows.
    Stale,
    /// A repository's changed files, or `None` when they could not be read.
    Repository {
        id: Id,
        changes: Option<Changes>,
    },
    /// A session's terminal.
    Terminal {
        session: Id,
        event: Term,
    },
    /// The outcome of a `terminal.create` the TUI asked for by number.
    Created {
        request: u64,
        outcome: Result<Id, String>,
    },
    /// How a project change the TUI asked for by number ended.
    Project {
        request: u64,
        work: Box<super::projects::Work>,
        outcome: Result<super::projects::Done, String>,
    },
    /// How a change to an agent or shell the TUI asked for by number
    /// ended: the session a resume started.
    Session {
        request: u64,
        work: Box<super::sessions::Work>,
        outcome: Result<Option<Id>, String>,
    },
    /// How a Detect profiles ended: the profiles that appeared and went,
    /// sent once the journal's rows for them are.
    Detected(Result<super::sessions::Found, String>),
    /// Something the user should read, such as a failed mutation.
    Notice(String),
    /// A file read the TUI asked for by number.
    Read {
        request: u64,
        outcome: Result<super::fetch::Fetched, String>,
    },
    /// News of a watched file.
    File {
        file: Location,
        news: super::fetch::FileNews,
    },
    /// A Git diff the TUI asked for by number.
    Diff {
        request: u64,
        outcome: Result<super::fetch::DiffText, String>,
    },
    /// How a save the TUI sent, or looked up, ended.
    Saved {
        operation: Id,
        outcome: super::save::SaveOutcome,
    },
    /// How an earlier save in the pending-operation store ended, looked
    /// up at connect; `kept` holds its submitted bytes when that is unknown.
    Earlier {
        operation: Id,
        outcome: super::save::SaveOutcome,
        kept: Option<std::path::PathBuf>,
    },
    /// A page of a folder's entries: the first page, or the next one.
    Listed {
        folder: Location,
        first: bool,
        outcome: Result<super::fetch::Listed, String>,
    },
    /// A file-name search the TUI asked for by number.
    Names {
        request: u64,
        outcome: Result<scryne_protocol::methods::NameHits, String>,
    },
    /// Folders of the Files tree that changed on the host, by anyone: they
    /// are listed again.
    Relist(Vec<Location>),
    /// The Files tree's folders that no watch holds, all of them each time:
    /// past the watches' limit, or refused by the daemon.
    Unwatched(Vec<Location>),
    /// A page of a host folder's subfolders, asked for by number: the
    /// first page, or the next one.
    Folders {
        request: u64,
        first: bool,
        outcome: Result<super::fetch::Folders, String>,
    },
    /// The check before a new file's draft, asked for by number.
    Probed {
        request: u64,
        outcome: super::fetch::Probed,
    },
    /// News of a file operation the TUI started, by number.
    Job {
        id: u64,
        news: super::jobs::News,
    },
    /// How revoking the connection's own token ended: on success the
    /// worker has stopped, as the daemon closes the connection.
    Revoked(Result<(), String>),
    /// How an Open in default app or Show in file manager the daemon was
    /// asked for (`host.open`) ended.
    Opened {
        open: Box<super::host::Open>,
        outcome: super::host::Opened,
    },
}

/// An update for the workspace at `workspace` in the TUI's list.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub workspace: usize,
    /// The generation of the worker that sent it: a workspace shown again
    /// gets a new worker of the next generation, and what an older one
    /// still says is dropped ([`Workspace::generation`]).
    pub generation: u64,
    pub update: Update,
}

/// How a workspace is reached, from its connection profile's route: the
/// word and icon its band draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    Local,
    Ssh,
    Podman,
    Docker,
    Wss,
}

impl RouteKind {
    pub fn of(route: &Route) -> Self {
        match route {
            Route::Local => Self::Local,
            Route::Ssh { .. } => Self::Ssh,
            Route::Container { engine: Engine::Podman, .. } => Self::Podman,
            Route::Container { engine: Engine::Docker, .. } => Self::Docker,
            Route::Wss { .. } => Self::Wss,
        }
    }

    /// The word at the band's right.
    pub fn word(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Ssh => "ssh",
            Self::Podman => "podman",
            Self::Docker => "docker",
            Self::Wss => "wss",
        }
    }

    /// The icon before the workspace's name.
    pub fn glyph(self) -> Glyph {
        match self {
            Self::Local => Glyph::WorkspaceLocal,
            Self::Ssh | Self::Wss => Glyph::WorkspaceRemote,
            Self::Podman | Self::Docker => Glyph::WorkspaceContainer,
        }
    }
}

/// One workspace: a connection profile and what it last showed.
#[derive(Clone, Debug)]
pub struct Workspace {
    /// The connection profile's name, which is also its label.
    pub name: String,
    pub workspace_id: Id,
    /// Reached through the local route, so it shares this machine's files.
    pub local: bool,
    /// How it is reached.
    pub route: RouteKind,
    /// Its connection profile's route, by which Add workspace… finds a
    /// removed workspace again.
    pub address: Option<Route>,
    /// Removed from the navigator: its worker is stopped and its rows are
    /// gone, while its profile and token stay on this machine. It keeps its
    /// place in the list, which its worker's index names.
    pub hidden: bool,
    /// The generation of the worker whose messages apply: 0 at first, one
    /// more each time the workspace is shown again.
    pub generation: u64,
    pub link: Link,
    /// When the next automatic attempt is due.
    pub retry_at: Option<Instant>,
    pub daemon: Option<DaemonInfo>,
    rows: BTreeMap<(String, Id), Row>,
    /// The rows are the daemon's current view, not a leftover one.
    synced: bool,
    changes: BTreeMap<Id, Option<Changes>>,
    /// Folders listed for the navigator, by root and the names under it.
    pub listings: BTreeMap<super::browse::Folder, super::browse::Listing>,
    /// The Files tree's folders its worker was last asked to watch; none
    /// once the connection goes, since its watches go with it.
    pub watched_folders: BTreeSet<super::browse::Folder>,
    /// Of those, the ones no watch holds: changes made elsewhere show only
    /// when they are listed again.
    pub unwatched_folders: BTreeSet<super::browse::Folder>,
    /// Each project's name filter search, by project.
    pub names: BTreeMap<Id, super::browse::NameSearch>,
    /// Counts changes to the workspace's files this client knows of: its
    /// own file changes and new Git status. A name search answered before
    /// the count moved is asked again.
    pub files_seen: u64,
    /// Why its host opens nothing: the daemon answered `host.open` with
    /// `no-desktop`. Open in default app and Show in file manager stay
    /// disabled with this reason until the connection changes.
    pub no_desktop: Option<String>,
    /// Counts changes to its launch profile rows: an open New agent here or
    /// New shell here lists them again when it moves.
    pub profiles_seen: u64,
    /// The daemon's settings file, its error and what waits for a restart.
    pub settings: DaemonSettings,
}

fn text<'a>(row: &'a Row, key: &str) -> Option<&'a str> {
    row.value.get(key).and_then(Value::as_str)
}

fn id_of(row: &Row, key: &str) -> Option<Id> {
    text(row, key).and_then(|text| Id::new(text).ok())
}

/// Where a session runs: the folder its program last reported on this
/// host, else the one it started in.
pub fn session_location(session: &Row) -> Option<Location> {
    ["liveCwd", "cwd"].iter().find_map(|key| serde_json::from_value::<Location>(session.value.get(*key)?.clone()).ok())
}

/// A location as a relative path for display.
pub fn display(location: &Location) -> String {
    location.segments.iter().map(|name| name.value.as_str()).collect::<Vec<_>>().join("/")
}

impl Workspace {
    /// A workspace reached locally or, until [`Self::with_route`] says
    /// otherwise, over SSH.
    pub fn new(name: &str, workspace_id: Id, local: bool) -> Self {
        Self {
            name: name.to_string(),
            workspace_id,
            local,
            route: if local { RouteKind::Local } else { RouteKind::Ssh },
            address: None,
            hidden: false,
            generation: 0,
            link: Link::Connecting,
            retry_at: None,
            daemon: None,
            rows: BTreeMap::new(),
            synced: false,
            changes: BTreeMap::new(),
            listings: BTreeMap::new(),
            watched_folders: BTreeSet::new(),
            unwatched_folders: BTreeSet::new(),
            names: BTreeMap::new(),
            files_seen: 0,
            no_desktop: None,
            profiles_seen: 0,
            settings: DaemonSettings::default(),
        }
    }

    /// The same workspace, reached by `route`.
    #[must_use]
    pub fn with_route(mut self, route: RouteKind) -> Self {
        self.route = route;
        self
    }

    /// The same workspace, reached by its connection profile's `route`.
    #[must_use]
    pub fn with_address(mut self, route: Route) -> Self {
        self.route = RouteKind::of(&route);
        self.address = Some(route);
        self
    }

    /// The same workspace as a fresh start would show it: not connected,
    /// no rows, nothing listed; its name, ID and route kept.
    #[must_use]
    pub fn reset(&self) -> Self {
        let mut fresh = Self::new(&self.name, self.workspace_id.clone(), self.local);
        fresh.route = self.route;
        fresh.address.clone_from(&self.address);
        fresh.hidden = self.hidden;
        fresh.generation = self.generation;
        fresh
    }

    /// Applies one update; `now` dates a retry.
    pub fn apply(&mut self, update: Update, now: Instant) {
        match update {
            Update::Link(link) => {
                // A new connection asks the host again.
                self.no_desktop = None;
                if link != Link::Connected {
                    self.synced = false;
                    // Listings in flight went with the connection; all are listed again.
                    for listing in self.listings.values_mut() {
                        listing.lost();
                    }
                    // So did the watches: the next connection watches afresh.
                    self.watched_folders.clear();
                    self.unwatched_folders.clear();
                    for search in self.names.values_mut() {
                        search.asked = None;
                    }
                }
                self.retry_at = match &link {
                    Link::Disconnected { retry: Some(retry), .. } => Some(now + *retry),
                    _ => None,
                };
                self.link = link;
            }
            Update::Daemon(info) => self.daemon = Some(info),
            Update::Settings(settings) => {
                if let Some(daemon) = &mut self.daemon {
                    daemon.git.clone_from(&settings.git);
                }
                let file = settings.file.clone().or_else(|| self.settings.file.take());
                self.settings = DaemonSettings { file, ..*settings };
            }
            Update::Snapshot(rows) => {
                self.profiles_seen += 1;
                self.rows = rows.into_iter().map(|row| ((row.kind.clone(), row.id.clone()), row)).collect();
                let repositories: BTreeSet<Id> = self.rows_of("repository").map(|row| row.id.clone()).collect();
                self.changes.retain(|id, _| repositories.contains(id));
                self.synced = true;
            }
            Update::Changes(changes) => {
                if changes.iter().any(|change| change.kind == "profile") {
                    self.profiles_seen += 1;
                }
                for change in changes {
                    let key = (change.kind.clone(), change.id.clone());
                    if let (Action::Put, Some(row)) = (change.action, change.row) {
                        self.rows.insert(key, row);
                    } else {
                        if change.kind == "repository" {
                            self.changes.remove(&change.id);
                        }
                        self.rows.remove(&key);
                    }
                }
            }
            Update::Stale => self.synced = false,
            Update::Repository { id, changes } => {
                self.changes.insert(id, changes);
                self.files_seen += 1;
            }
            Update::Listed { folder, first, outcome } => self.listed(&folder, first, outcome),
            Update::Relist(folders) => {
                for folder in &folders {
                    if let Some(listing) = self.listings.get_mut(&super::browse::folder_of(folder)) {
                        listing.stale = true;
                    }
                }
            }
            Update::Unwatched(folders) => {
                self.unwatched_folders = folders.iter().map(super::browse::folder_of).collect();
            }
            // The app keeps terminals, creations, notices and documents.
            Update::Terminal { .. }
            | Update::Created { .. }
            | Update::Project { .. }
            | Update::Session { .. }
            | Update::Detected(_)
            | Update::Notice(_)
            | Update::Started
            | Update::Read { .. }
            | Update::File { .. }
            | Update::Diff { .. }
            | Update::Saved { .. }
            | Update::Earlier { .. }
            | Update::Names { .. }
            | Update::Probed { .. }
            | Update::Folders { .. }
            | Update::Job { .. }
            | Update::Opened { .. }
            | Update::Revoked(_) => {}
        }
    }

    /// Connected, and the rows are the daemon's current view.
    pub fn live(&self) -> bool {
        self.link == Link::Connected && self.synced
    }

    /// Rows were synchronized at some point, live or not.
    pub fn known(&self) -> bool {
        !self.rows.is_empty() || self.synced
    }

    pub fn rows_of<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Row> + 'a {
        self.rows.values().filter(move |row| row.kind == kind)
    }

    pub fn row(&self, kind: &str, id: &Id) -> Option<&Row> {
        self.rows.get(&(kind.to_string(), id.clone()))
    }

    /// Projects by name, then ID.
    pub fn projects(&self) -> Vec<&Row> {
        let mut projects: Vec<&Row> = self.rows_of("project").collect();
        projects.sort_by(|a, b| text(a, "name").cmp(&text(b, "name")).then_with(|| a.id.cmp(&b.id)));
        projects
    }

    pub fn project_name(&self, project: &Id) -> String {
        self.row("project", project).and_then(|row| text(row, "name")).unwrap_or(project.as_str()).to_string()
    }

    /// The roots a project lists, in its order.
    pub fn roots_of(&self, project: &Id) -> Vec<&Row> {
        let Some(row) = self.row("project", project) else { return Vec::new() };
        let items = row.value.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        items
            .iter()
            .filter_map(|item| item.get("rootId").and_then(Value::as_str))
            .filter_map(|root| Id::new(root).ok())
            .filter_map(|root| self.row("root", &root))
            .collect()
    }

    /// The repositories a project's roots belong to or contain.
    pub fn repositories_of(&self, project: &Id) -> BTreeSet<Id> {
        let roots = self.roots_of(project);
        let mut repositories: BTreeSet<Id> = roots.iter().filter_map(|root| id_of(root, "repositoryId")).collect();
        let ids: BTreeSet<&Id> = roots.iter().map(|root| &root.id).collect();
        repositories.extend(
            self.rows_of("repository")
                .filter(|row| id_of(row, "rootId").is_some_and(|root| ids.contains(&root)))
                .map(|row| row.id.clone()),
        );
        repositories
    }

    /// Sessions of a project (`None`: sessions in no project), oldest first.
    pub fn sessions_of(&self, project: Option<&Id>) -> Vec<&Row> {
        let mut sessions: Vec<&Row> =
            self.rows_of("session").filter(|row| id_of(row, "projectId").as_ref() == project).collect();
        sessions.sort_by(|a, b| text(a, "startedAt").cmp(&text(b, "startedAt")).then_with(|| a.id.cmp(&b.id)));
        sessions
    }

    /// The project a session belongs to.
    pub fn project_of(&self, session: &Id) -> Option<Id> {
        self.row("session", session).and_then(|row| id_of(row, "projectId"))
    }

    /// The attention row of a session.
    pub fn attention(&self, session: &Id) -> Option<&Row> {
        self.row("attention", session)
            .or_else(|| self.rows_of("attention").find(|row| id_of(row, "sessionId").as_ref() == Some(session)))
    }

    /// A repository's changed files: `Some` when known. A repository whose
    /// row counts nothing has none, read or not.
    pub fn changes(&self, repository: &Id) -> Option<Changes> {
        if let Some(known) = self.changes.get(repository) {
            return known.clone();
        }
        let row = self.row("repository", repository)?;
        let counts = row.value.get("counts")?;
        let total: u64 = ["staged", "unstaged", "untracked", "conflicts"]
            .iter()
            .map(|key| counts.get(key).and_then(Value::as_u64).unwrap_or(0))
            .sum();
        (total == 0).then(Changes::default)
    }

    /// A session's label: the pinned label, the reported title, or what it
    /// [started as](Self::started_as).
    pub fn session_label(&self, session: &Row) -> String {
        if let Some(label) = text(session, "label").or_else(|| text(session, "title")).filter(|text| !text.is_empty()) {
            return label.to_string();
        }
        self.started_as(session)
    }

    /// A session's name for its tab: the pinned label, else what it
    /// [started as](Self::started_as). Never the title the program reports,
    /// which a shell often sets to a whole path.
    pub fn session_name(&self, session: &Row) -> String {
        if let Some(label) = text(session, "label").filter(|text| !text.is_empty()) {
            return label.to_string();
        }
        self.started_as(session)
    }

    /// What a session is called without a label: its profile's name; once
    /// the profile is no longer listed, the name it started with, kept in
    /// its `meta`; else its program.
    fn started_as(&self, session: &Row) -> String {
        let listed = id_of(session, "profileId").and_then(|id| self.row("profile", &id));
        let kept = session.value.get("meta").and_then(|meta| meta.get(PROFILE_NAME)).and_then(Value::as_str);
        if let Some(name) = listed.and_then(|profile| text(profile, "name")).or(kept).filter(|name| !name.is_empty()) {
            return name.to_string();
        }
        let argv = session.value.get("argv").and_then(Value::as_array);
        let program = argv.and_then(|argv| argv.first()).and_then(Value::as_str).unwrap_or("terminal");
        program.rsplit(['/', '\\']).next().unwrap_or(program).to_string()
    }

    /// The last folder of where a session runs: the folder its program
    /// reported, else the one it started in; a root's own last folder when
    /// it runs at the root.
    pub fn session_folder(&self, session: &Row) -> Option<String> {
        let location = session_location(session)?;
        if let Some(last) = location.segments.last() {
            return Some(last.value.clone());
        }
        let root = text(self.row("root", &location.root_id)?, "displayPath")?;
        let trimmed = root.trim_end_matches(['/', '\\']);
        trimmed.rsplit(['/', '\\']).next().filter(|name| !name.is_empty()).map(str::to_string)
    }

    /// Whether a session is an agent: launched from a launch profile marked
    /// as one. An agent CLI started in a shell leaves it a shell, so a row
    /// never moves between Agents and Shells.
    pub fn is_agent(&self, session: &Row) -> bool {
        id_of(session, "profileId")
            .and_then(|id| self.row("profile", &id))
            .is_some_and(|profile| profile.value.get("agent").and_then(Value::as_bool) == Some(true))
    }

    /// Where a session runs, as a path on its host: the folder its program
    /// reported, else the one it started in.
    pub fn session_path(&self, session: &Row) -> Option<String> {
        let location = session_location(session)?;
        let root = self.row("root", &location.root_id)?;
        let shown = text(root, "displayPath")?;
        if location.segments.is_empty() {
            return Some(shown.to_string());
        }
        let separator = super::places::separator(root);
        let mut path = shown.trim_end_matches(['/', '\\']).to_string();
        for name in &location.segments {
            path.push(separator);
            path.push_str(&name.value);
        }
        Some(path)
    }

    /// The `icon` a session's profile names, if any.
    pub fn profile_icon(&self, session: &Row) -> Option<&str> {
        let profile = id_of(session, "profileId").and_then(|id| self.row("profile", &id))?;
        text(profile, "icon")
    }

    /// The changed files under a root, by the names below it, with Git's
    /// status word: from every repository the root belongs to or holds,
    /// each path mapped from the root Git reports it under to this one
    /// through their host paths, so a root inside a repository and a
    /// repository inside a root, registered as a root of its own or not,
    /// both match.
    pub fn changes_under(&self, root: &Row) -> BTreeMap<Vec<String>, String> {
        let mut found = BTreeMap::new();
        let Some(here) = host_parts(root) else { return found };
        for repository in self.rows_of("repository") {
            let Some(changes) = self.changes(&repository.id) else { continue };
            let Some(base) = id_of(repository, "rootId").and_then(|base| self.row("root", &base)).and_then(host_parts)
            else {
                continue;
            };
            // Names to drop from, or put before, each path Git reports.
            let (drop, before): (&[String], &[String]) = if here.starts_with(&base) {
                (&here[base.len()..], &[])
            } else if base.starts_with(&here) {
                (&[], &base[here.len()..])
            } else {
                continue;
            };
            for file in changes.files {
                let names: Vec<String> = file.path.split('/').map(str::to_string).collect();
                let Some(rest) = names.strip_prefix(drop) else { continue };
                let segments: Vec<String> = before.iter().chain(rest).cloned().collect();
                if !segments.is_empty() {
                    found.insert(segments, file.status);
                }
            }
        }
        found
    }

    /// A root's branch, as its repository row says: the branch, or the
    /// commit a detached head is at, and how far ahead and behind.
    pub fn branch(&self, root: &Row) -> Option<Branch> {
        let repository = self.row("repository", &id_of(root, "repositoryId")?)?;
        let head = text(repository, "head")?;
        let detached = repository.value.get("detached").and_then(Value::as_bool) == Some(true);
        let count = |key: &str| repository.value.get(key).and_then(Value::as_u64).unwrap_or(0);
        Some(Branch {
            head: if detached { head.chars().take(7).collect() } else { head.to_string() },
            ahead: count("ahead"),
            behind: count("behind"),
        })
    }
}

/// A repository's branch as a folder row shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub head: String,
    pub ahead: u64,
    pub behind: u64,
}

/// The names of a root's host path, whichever separator it uses.
fn host_parts(root: &Row) -> Option<Vec<String>> {
    let path = text(root, "displayPath")?;
    Some(path.split(['/', '\\']).filter(|part| !part.is_empty()).map(str::to_string).collect())
}

/// The value of a string field of a row, for views.
pub fn field<'a>(row: &'a Row, key: &str) -> Option<&'a str> {
    text(row, key)
}

#[cfg(test)]
pub(crate) mod fixtures {
    //! Rows as a daemon sends them, for the TUI's model and view tests.

    use scryne_protocol::types::{Id, Row};
    use serde_json::{Value, json};

    pub fn id(text: &str) -> Id {
        Id::new(text).unwrap()
    }

    pub fn row(kind: &str, id: &str, value: Value) -> Row {
        let Value::Object(value) = value else { panic!("a row value is an object") };
        Row { kind: kind.into(), id: self::id(id), revision: self::id("r1"), value }
    }

    pub fn project(id: &str, name: &str, roots: &[&str]) -> Row {
        let items: Vec<Value> = roots.iter().map(|root| json!({"kind": "root", "rootId": root})).collect();
        row("project", id, json!({"name": name, "items": items, "meta": {}, "createdAt": "2026-12-01T00:00:00.000Z"}))
    }

    pub fn root(id: &str, path: &str, repository: Option<&str>) -> Row {
        row(
            "root",
            id,
            json!({"displayPath": path, "platform": "unix", "caseSensitive": true, "exists": true, "repositoryId": repository}),
        )
    }

    pub fn repository(id: &str, root: &str, counts: [u64; 4], ahead: u64) -> Row {
        let [staged, unstaged, untracked, conflicts] = counts;
        row(
            "repository",
            id,
            json!({"rootId": root, "head": "main", "detached": false, "upstream": "origin/main", "ahead": ahead,
                   "behind": 0, "localOnly": false, "operation": "none",
                   "counts": {"staged": staged, "unstaged": unstaged, "untracked": untracked, "conflicts": conflicts},
                   "truncated": false, "observedAt": "2026-12-01T00:00:00.000Z", "slow": false}),
        )
    }

    pub fn session(id: &str, project: Option<&str>, state: &str, label: &str) -> Row {
        row(
            "session",
            id,
            json!({"projectId": project, "profileId": null, "argv": ["/bin/sh"], "label": label, "title": null,
                   "state": state, "startedAt": format!("2026-12-01T00:00:0{}.000Z", id.len() % 10)}),
        )
    }

    /// A launch profile, an agent's when `agent`.
    pub fn profile(id: &str, name: &str, agent: bool) -> Row {
        row(
            "profile",
            id,
            json!({"name": name, "kind": "command", "command": name, "program": null, "shell": null, "agent": agent}),
        )
    }

    /// A session launched from a profile.
    pub fn launched(mut session: Row, profile: &str) -> Row {
        session.value.insert("profileId".into(), json!(profile));
        session
    }

    pub fn attention(session: &str, status: &str, unread: bool, agent: bool) -> Row {
        row(
            "attention",
            session,
            json!({"sessionId": session, "status": status, "source": "report", "unread": unread, "isAgent": agent,
                   "app": null, "message": format!("{status} message"), "since": "2026-12-01T00:00:00.000Z", "exit": null}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    #[test]
    fn rows_survive_a_lost_connection_but_are_no_longer_live() {
        let now = Instant::now();
        let mut workspace = Workspace::new("alpha", id("w1"), true);
        assert!(!workspace.live() && !workspace.known());
        workspace.apply(Update::Snapshot(vec![project("p1", "atlas", &[])]), now);
        workspace.apply(Update::Link(Link::Connected), now);
        assert!(workspace.live());
        let lost = Link::Disconnected { reason: "gone".into(), retry: Some(Duration::from_secs(2)) };
        workspace.apply(Update::Link(lost), now);
        assert!(!workspace.live() && workspace.known());
        assert_eq!(workspace.projects().len(), 1, "the last rows are kept");
        assert_eq!(workspace.retry_at, Some(now + Duration::from_secs(2)));
        workspace.apply(Update::Link(Link::Connected), now);
        assert!(!workspace.live(), "a reconnect is live only after its snapshot");
    }

    #[test]
    fn changes_put_and_remove_rows() {
        let now = Instant::now();
        let mut workspace = Workspace::new("alpha", id("w1"), true);
        workspace.apply(Update::Snapshot(vec![project("p1", "atlas", &[])]), now);
        let put = RowChange {
            action: Action::Put,
            kind: "project".into(),
            id: id("p2"),
            row: Some(project("p2", "beacon", &[])),
        };
        let remove = RowChange { action: Action::Remove, kind: "project".into(), id: id("p1"), row: None };
        workspace.apply(Update::Changes(vec![put, remove]), now);
        let names: Vec<String> = workspace.projects().iter().map(|row| workspace.project_name(&row.id)).collect();
        assert_eq!(names, ["beacon"]);
    }

    /// `git.status` reports paths under the repository's root; a project
    /// folder inside the repository, or holding it, finds them by name.
    #[test]
    fn changed_files_map_to_a_folder_inside_a_repository_and_one_holding_it() {
        let now = Instant::now();
        let mut workspace = Workspace::new("alpha", id("w1"), true);
        let mut nested = root("r2", "/s/scryne/app", Some("g1"));
        nested.value.insert("repositoryId".into(), serde_json::json!("g1"));
        let mut inner = repository("g2", "r3", [1, 0, 0, 0], 0);
        inner.value.insert("location".into(), serde_json::json!({"workspaceId": "w1", "rootId": "r3", "segments": []}));
        workspace.apply(
            Update::Snapshot(vec![
                project("p1", "inside", &["r2"]),
                project("p2", "holding", &["r4"]),
                root("r1", "/s/scryne", Some("g1")),
                nested,
                root("r3", "/s/src/fresh", Some("g2")),
                root("r4", "/s/src", None),
                repository("g1", "r1", [0, 2, 0, 0], 0),
                inner,
            ]),
            now,
        );
        let file = |path: &str, status: &str| ChangedFile {
            path: path.into(),
            status: status.into(),
            staged: false,
            unstaged: true,
        };
        let changes = |files: Vec<ChangedFile>| Some(Changes { files, truncated: false });
        workspace.apply(
            Update::Repository {
                id: id("g1"),
                changes: changes(vec![file("app/src/lib.rs", "modified"), file("docs/a.md", "added")]),
            },
            now,
        );
        workspace.apply(Update::Repository { id: id("g2"), changes: changes(vec![file("x.md", "untracked")]) }, now);
        let under = |root: &str| workspace.changes_under(workspace.row("root", &id(root)).unwrap());
        let inside = under("r2");
        assert_eq!(inside.len(), 1, "a change outside the folder is not in it: {inside:?}");
        assert_eq!(inside.get(&vec!["src".to_string(), "lib.rs".to_string()]).map(String::as_str), Some("modified"));
        // /s/src holds the repository of r3, a root of its own.
        let held = under("r4");
        assert_eq!(held.get(&vec!["fresh".to_string(), "x.md".to_string()]).map(String::as_str), Some("untracked"));
        assert_eq!(workspace.branch(workspace.row("root", &id("r2")).unwrap()).unwrap().head, "main");
    }

    #[test]
    fn a_clean_repository_has_no_changes_before_any_status_read() {
        let now = Instant::now();
        let mut workspace = Workspace::new("alpha", id("w1"), true);
        workspace.apply(
            Update::Snapshot(vec![repository("g1", "r1", [0; 4], 0), repository("g2", "r1", [1, 0, 0, 0], 0)]),
            now,
        );
        assert_eq!(workspace.changes(&id("g1")), Some(Changes::default()));
        assert_eq!(workspace.changes(&id("g2")), None, "unknown until read");
        workspace.apply(Update::Repository { id: id("g2"), changes: Some(Changes::default()) }, now);
        assert_eq!(workspace.changes(&id("g2")), Some(Changes::default()));
    }
}
