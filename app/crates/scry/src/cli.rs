//! `scry`'s command line: the arguments `clap` parses, and the command
//! each runs. A library module, so a test can parse every command line the
//! documentation names.

use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::LazyLock;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser, Subcommand};
use scryne_protocol::types::VERSION;

use crate::attention::{self, Report, Target};
use crate::git::{self as repos, Scope, Text};
use crate::run::{self, Context, Error};
use crate::terminal::{self, New};
use crate::workspace::{self, ProjectChange, Sessions};
use crate::{entries, files};

/// What `scry --version` prints after the program's name: its version,
/// the protocol version it speaks and its build.
static VERSION_TEXT: LazyLock<String> = LazyLock::new(|| {
    let build = option_env!("SCRYNE_BUILD").unwrap_or("dev");
    format!("{} (protocol {VERSION}, build {build})", env!("CARGO_PKG_VERSION"))
});

/// The recommended setup, which `scry tui --help` and the README name
/// (spec 022, Documentation 1). Each name stays on one line, so the help
/// and a search find it whole.
pub const RECOMMENDED_SETUP: &str = "\
Recommended setup:
  A terminal with the kitty keyboard protocol and inline images: Ghostty,
  kitty, WezTerm or iTerm2. In another, Scry says once at startup which
  keys will not arrive.
  A Nerd Font, such as JetBrainsMono Nerd Font Mono, for its icons. The
  first start asks which glyphs show.
  In tmux, set these in ~/.tmux.conf with set -g:
    extended-keys on
    set-clipboard on
    allow-passthrough on";

/// The scryned command-line client. With no command on a terminal, `scry
/// tui`.
///
/// Exit status: 0 success, 1 failure with no effect, 2 usage, 3 unknown
/// outcome (the operation ID is printed on standard output).
#[derive(Parser)]
// `bin_name`: the usage says `scry` however it was started, never the
// file name, `scry.exe` on Windows.
#[command(name = "scry", bin_name = "scry", version = VERSION_TEXT.as_str())]
pub struct Cli {
    /// The connection profile to use instead of the current one. `--profile`
    /// on `new` is a launch profile.
    #[arg(long, global = true, value_name = "NAME")]
    connection: Option<String>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Make a connection profile and store its token. With no route, the
    /// local daemon, started if none runs, and a secret read from the
    /// terminal or stdin. --ssh, --podman and --docker read the daemon's
    /// descriptor and mint a token with one `ssh` or `exec`; --url is a
    /// private WSS listener, with a secret read as for the local daemon.
    Login {
        /// `local` for the local daemon; else from the destination,
        /// container or host.
        name: Option<String>,
        #[command(flatten)]
        route: LoginRoute,
    },
    /// Make a profile current.
    Use { name: String },
    /// This program's version, and the daemon's when one answers.
    Version,
    /// Tokens of this daemon.
    #[command(subcommand)]
    Token(Token),
    /// Operation outcomes.
    #[command(subcommand)]
    Op(Op),
    /// The daemon itself.
    #[command(subcommand)]
    Daemon(Daemon),
    /// Registered directories.
    #[command(subcommand)]
    Root(Root),
    /// Projects: named lists of roots and files.
    #[command(subcommand)]
    Project(Project),
    /// A file's location on the daemon, registering its directory as a root
    /// when none contains it: location and revision, or `absent`.
    Locate { path: String },
    /// A file: revision, length, SHA-256, kind, media type, encoding, line
    /// endings; with --sha256, `matches` or `differs`.
    Stat {
        path: String,
        /// The SHA-256 of bytes you hold.
        #[arg(long)]
        sha256: Option<String>,
    },
    /// A directory's entries: kind and name.
    LsFiles { path: String },
    /// A file's bytes, checked whole, on standard output.
    Cat {
        path: String,
        /// Only if the file is still at this revision.
        #[arg(long, allow_hyphen_values = true)]
        rev: Option<String>,
    },
    /// Download a file; prints the revision it was read at.
    Get {
        path: String,
        out: String,
        #[arg(long, allow_hyphen_values = true)]
        rev: Option<String>,
    },
    /// Save standard input (or --from) as a file: over the revision you
    /// observed with --rev, or only if absent with --create.
    Put {
        path: String,
        #[arg(long, allow_hyphen_values = true, required_unless_present = "create", conflicts_with = "create")]
        rev: Option<String>,
        #[arg(long)]
        create: bool,
        #[arg(long)]
        from: Option<String>,
    },
    /// Watch files and directories: `watching` and its ID, then one line
    /// per change. Changes are hints, not history.
    Watch {
        #[arg(required = true)]
        paths: Vec<String>,
        /// Stop after this many events.
        #[arg(long)]
        count: Option<u64>,
    },
    /// Git repositories under roots: read-only.
    #[command(subcommand)]
    Git(Git),
    /// Find files by name, or lines by text.
    #[command(subcommand)]
    Search(Search),
    /// Create a folder and any missing parents: its location and
    /// `created` or `unchanged`.
    Mkdir { path: String },
    /// Move or rename a file or folder: its new location and `renamed`. TO
    /// an existing folder moves it inside; a TO ending in `/` must be one.
    /// With --to-connection, between workspaces: each file is read, created
    /// and checked there, then the source is deleted permanently; an
    /// interrupted move prints each `arrived` file and keeps the source.
    Mv {
        from: String,
        to: String,
        #[command(flatten)]
        options: Change,
    },
    /// Copy a file or a folder and what it holds: its location and
    /// `copied`, then each `skipped` entry that is neither a file, a
    /// folder nor (within one workspace) a link. TO as for `mv`.
    Cp {
        from: String,
        to: String,
        /// Accepted for habit's sake: folders are always copied whole.
        #[arg(short = 'r', short_alias = 'R', long = "recursive")]
        recursive: bool,
        #[command(flatten)]
        options: Change,
    },
    /// Move a file or folder to Trash, or delete it permanently: its
    /// location and `trashed` or `deleted`.
    Rm {
        path: String,
        /// The file's revision you observed; observed now otherwise.
        #[arg(long, allow_hyphen_values = true)]
        rev: Option<String>,
        /// Delete permanently instead of to Trash.
        #[arg(long)]
        permanent: bool,
    },
    /// Edit a file with $VISUAL or $EDITOR and save it at the revision it
    /// was read at; on conflict or failure the edited copy is kept. With no
    /// path, the kept copies: ID, file, age.
    Edit {
        path: Option<String>,
        /// Save the kept copy with this ID at the revision it was read at.
        #[arg(long, value_name = "ID", conflicts_with = "path", allow_hyphen_values = true)]
        resume: Option<String>,
    },
    /// Terminal sessions: ID, revision, state, control, name, project.
    Ls,
    /// Launch profiles: ID, name, kind, origin (`settings` or `detected`)
    /// and the program a detected one resolved to.
    Profiles {
        /// First ask the daemon to look on its login PATH again for agents
        /// and shells, and print each profile that appeared (`added`) or
        /// went (`removed`).
        #[arg(long)]
        detect: bool,
    },
    /// Start a terminal session in a registered root and print its ID.
    New {
        /// The project the session belongs to.
        #[arg(long, allow_hyphen_values = true)]
        project: Option<String>,
        /// A launch profile, instead of a command.
        #[arg(long, allow_hyphen_values = true)]
        profile: Option<String>,
        /// The working directory; the current one by default.
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long)]
        label: Option<String>,
        /// The program and its arguments, after `--`.
        #[arg(last = true)]
        argv: Vec<String>,
    },
    /// Show a session here and type into it; `Ctrl+]` detaches.
    Attach {
        #[arg(allow_hyphen_values = true)]
        session_id: String,
        /// Take control from another client first.
        #[arg(long)]
        take: bool,
    },
    /// Start a new session from an exited or lost one and print its ID.
    Resume {
        #[arg(allow_hyphen_values = true)]
        session_id: String,
        /// auto, restart, shell or resume.
        #[arg(long, default_value = "auto")]
        mode: String,
    },
    /// Set or clear a session's label.
    Rename {
        #[arg(allow_hyphen_values = true)]
        session_id: String,
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
        /// The new label; none clears it.
        label: Option<String>,
    },
    /// End a session's processes and wait for them to exit.
    End {
        #[arg(allow_hyphen_values = true)]
        session_id: String,
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
        /// Kill at once instead of hanging up.
        #[arg(long)]
        force: bool,
    },
    /// Remove an exited or lost session and its kept screen.
    Remove {
        #[arg(allow_hyphen_values = true)]
        session_id: String,
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
    },
    /// Sessions that need you: a `sequence` line for `--all` actions, then
    /// ID, revision, status, read or unread, source, app, message.
    Inbox {
        /// Every session, not only those that need you.
        #[arg(long)]
        all: bool,
    },
    /// Mark a session's attention read; its status stays.
    Read {
        #[arg(allow_hyphen_values = true)]
        session_id: String,
        /// The revision you observed.
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
    },
    /// Set a done or exited session idle, or with --all every one.
    Dismiss(Act),
    /// Set a session that needs you or failed idle, or with --all every one.
    Clear(Act),
    /// What `scry login --ssh`, `--podman` and `--docker` run on the
    /// daemon's side.
    #[command(subcommand, hide = true)]
    Remote(Remote),
    /// Report a session's state for a hook, as OSC 7501 does.
    Report {
        /// idle, working, blocked, done, error or clear.
        state: String,
        /// The session; `SCRYNE_SESSION_ID` inside one.
        #[arg(long, allow_hyphen_values = true)]
        session: Option<String>,
        /// What a blocked session waits for: permission, question or auth.
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        app: Option<String>,
        /// Tells apart the parts of one agent that report separately.
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        message: Option<String>,
        #[arg(long)]
        title: Option<String>,
    },
    /// The terminal UI: every connection profile's workspace in one
    /// Projects navigator, with attention across them. It starts the local
    /// daemon when none answers, never a remote one.
    #[command(after_help = RECOMMENDED_SETUP)]
    Tui {
        /// Print one screen of this size, such as 100x30, as text and exit
        /// once the workspaces settle, instead of running interactively.
        #[arg(long, value_name = "WxH")]
        snapshot: Option<String>,
        /// With --snapshot: keys pressed first, comma-separated (down,
        /// enter, tab, a ...).
        #[arg(long, requires = "snapshot")]
        keys: Option<String>,
        /// With --snapshot: the longest to wait for the workspaces, in seconds.
        #[arg(long, default_value_t = SNAPSHOT_WAIT, requires = "snapshot")]
        wait: u64,
        /// Draw with this glyph set (nerd, unicode or ascii) this run only.
        #[arg(long, value_name = "SET")]
        glyphs: Option<String>,
    },
}

/// The route of `scry login`.
#[derive(clap::Args)]
struct LoginRoute {
    /// A daemon on another host, `[user@]host` or a Host from your ssh
    /// config, reached with `ssh -T` (`SCRY_SSH` names another program).
    #[arg(long, conflicts_with_all = ["podman", "docker", "url"])]
    ssh: Option<String>,
    /// A daemon in this existing Podman container.
    #[arg(long, conflicts_with_all = ["docker", "url"])]
    podman: Option<String>,
    /// A daemon in this existing Docker container.
    #[arg(long, conflicts_with = "url")]
    docker: Option<String>,
    /// A daemon's private WSS listener, `wss://host:port/rpc`.
    #[arg(long)]
    url: Option<String>,
    /// With --url: the workspace ID the daemon must serve.
    #[arg(long, allow_hyphen_values = true)]
    workspace: Option<String>,
    /// With --url: trust only this public key, as the SHA-256 of its DER
    /// in hex, instead of a certificate chain.
    #[arg(long, conflicts_with = "ca")]
    pin: Option<String>,
    /// With --url: trust certificates issued by these PEM certificates
    /// instead of the system's.
    #[arg(long)]
    ca: Option<std::path::PathBuf>,
    /// With --podman or --docker: run `exec` as this user.
    #[arg(long)]
    user: Option<String>,
    /// With --podman or --docker: connect to the container's published WSS
    /// port, `host:port`, instead of through `exec`.
    #[arg(long)]
    published: Option<String>,
    /// `scry` on the daemon's host or in its container; `scry` by default.
    #[arg(long)]
    remote_scry: Option<String>,
    /// The minted token's label; `scry <name>` by default.
    #[arg(long)]
    label: Option<String>,
}

impl LoginRoute {
    fn login(self) -> run::Login {
        run::Login {
            ssh: self.ssh,
            podman: self.podman,
            docker: self.docker,
            url: self.url,
            workspace: self.workspace,
            pin: self.pin,
            ca: self.ca,
            user: self.user,
            published: self.published,
            remote_scry: self.remote_scry,
            label: self.label,
        }
    }
}

/// What a route runs on the daemon's side.
#[derive(Subcommand)]
enum Remote {
    /// The descriptor and a new token, as one JSON line.
    Login {
        #[arg(long)]
        label: String,
        /// Start the daemon if none answers.
        #[arg(long)]
        start: bool,
    },
    /// One connection's bytes between standard input and output and the
    /// daemon's loopback listener.
    Bridge {
        #[arg(long)]
        start: bool,
    },
}

/// What `mv` and `cp` share.
#[derive(clap::Args)]
struct Change {
    /// The connection profile whose workspace TO is in.
    #[arg(long, value_name = "PROFILE")]
    to_connection: Option<String>,
    /// The source file's revision you observed; observed now otherwise.
    #[arg(long, allow_hyphen_values = true)]
    rev: Option<String>,
    /// Send an existing destination to Trash first.
    #[arg(long)]
    replace: bool,
}

impl Change {
    fn of<'a>(&'a self, from: &'a str, to: &'a str) -> crate::entries::Change<'a> {
        crate::entries::Change {
            from,
            to,
            to_connection: self.to_connection.as_deref(),
            rev: self.rev.as_deref(),
            replace: self.replace,
        }
    }
}

/// One session at the revision observed, or every one at the sequence
/// `scry inbox` printed.
#[derive(clap::Args)]
struct Act {
    #[arg(allow_hyphen_values = true)]
    session_id: Option<String>,
    /// The revision you observed.
    #[arg(long, allow_hyphen_values = true)]
    rev: Option<String>,
    /// Every session with such a status.
    #[arg(long)]
    all: bool,
    /// With --all: the sequence `scry inbox` printed.
    #[arg(long)]
    seq: Option<String>,
    /// With --all: only this project's sessions.
    #[arg(long, allow_hyphen_values = true)]
    project: Option<String>,
}

impl Act {
    fn target(&self) -> run::Result<Target<'_>> {
        Target::of(
            self.session_id.as_deref(),
            self.rev.as_deref(),
            self.all,
            self.seq.as_deref(),
            self.project.as_deref(),
        )
    }
}

#[derive(Subcommand)]
enum Git {
    /// Repositories: ID, revision, path, head, ahead/behind, staged,
    /// unstaged, untracked and conflicted counts, operation, flags.
    Repos,
    /// Walk a root for repositories: how many, and where a budget stopped.
    Discover {
        #[arg(allow_hyphen_values = true)]
        root_id: String,
    },
    /// Observe one repository again soon, or every one.
    Refresh {
        #[arg(allow_hyphen_values = true)]
        repository_id: Option<String>,
    },
    /// Changed paths: status, staged/unstaged, path, original path.
    Status {
        #[arg(allow_hyphen_values = true)]
        repository_id: String,
        /// staged, unstaged, untracked or conflicts.
        #[arg(long)]
        filter: Option<String>,
    },
    /// A file's patch on standard output.
    Diff {
        #[arg(allow_hyphen_values = true)]
        repository_id: String,
        path: String,
        /// head (HEAD to work tree), index (HEAD to index) or worktree
        /// (index to work tree).
        #[arg(long, default_value = "head")]
        target: String,
        /// Between two revisions instead: FROM..TO.
        #[arg(long, conflicts_with = "target")]
        range: Option<String>,
        /// Lines of context; the whole file by default.
        #[arg(long)]
        context: Option<u32>,
    },
    /// Commits, newest first: oid, date, author, subject.
    Log {
        #[arg(allow_hyphen_values = true)]
        repository_id: String,
        /// Revisions, e.g. `HEAD --not --remotes` for unpushed commits.
        #[arg(long, allow_hyphen_values = true)]
        range: Option<String>,
        /// Only commits that touch this path.
        #[arg(long)]
        path: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Worktrees under roots: path, branch, head.
    Worktrees {
        #[arg(allow_hyphen_values = true)]
        repository_id: String,
    },
}

/// Which roots a search covers: every root by default.
#[derive(clap::Args)]
struct Within {
    /// A root to search; repeat for several.
    #[arg(long = "root", allow_hyphen_values = true)]
    roots: Vec<String>,
    /// A project's roots.
    #[arg(long, allow_hyphen_values = true)]
    project: Option<String>,
}

impl Within {
    fn scope(&self) -> Scope<'_> {
        Scope { roots: &self.roots, project: self.project.as_deref() }
    }
}

#[derive(Subcommand)]
enum Search {
    /// Files whose path holds the query's characters in order: score, path.
    Names {
        query: String,
        #[command(flatten)]
        within: Within,
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Lines that match, as path:line:column:text. The operation ID goes to
    /// standard error first; `Ctrl+C` cancels.
    Text {
        query: String,
        #[command(flatten)]
        within: Within,
        /// The query is a regular expression.
        #[arg(long)]
        regex: bool,
        /// Match case exactly.
        #[arg(long)]
        case_sensitive: bool,
        /// Only files matching this glob; repeat for several.
        #[arg(long = "include")]
        include: Vec<String>,
        /// Not files matching this glob; repeat for several.
        #[arg(long = "exclude")]
        exclude: Vec<String>,
        /// Stop after this many results.
        #[arg(long)]
        max: Option<u32>,
    },
}

#[derive(Subcommand)]
enum Daemon {
    /// State, revision, session and operation counts.
    Inspect,
    /// End the confirmed sessions, then stop the daemon. Takes the
    /// revision `inspect` showed and every running session, by ID.
    Stop {
        /// The revision you observed.
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
        /// A running session you confirm ending; one per session.
        #[arg(long = "session", allow_hyphen_values = true)]
        sessions: Vec<String>,
    },
    /// Refuse new work and exit once every session and operation has
    /// ended; sessions keep running until then.
    Retire {
        /// The revision you observed.
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
    },
}

#[derive(Subcommand)]
enum Root {
    /// Roots: ID, revision, path, present or missing.
    List,
    /// Register a directory on the daemon's host.
    Add { path: String },
    /// Unregister a root no project uses; nothing on disk changes.
    Remove {
        #[arg(allow_hyphen_values = true)]
        root_id: String,
        /// The revision you observed.
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
    },
}

#[derive(Subcommand)]
enum Project {
    /// Projects: ID, revision, name, items.
    List,
    /// Create a project.
    Add {
        name: String,
        /// A root to include; repeat for several.
        #[arg(long = "root", allow_hyphen_values = true)]
        roots: Vec<String>,
    },
    /// Rename a project or replace its roots.
    Set {
        #[arg(allow_hyphen_values = true)]
        project_id: String,
        /// The revision you observed.
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
        #[arg(long)]
        name: Option<String>,
        /// The roots it lists from now on; repeat for several.
        #[arg(long = "root", allow_hyphen_values = true)]
        roots: Option<Vec<String>>,
    },
    /// Remove a project. Refused while sessions belong to it unless they are
    /// orphaned or ended.
    Remove {
        #[arg(allow_hyphen_values = true)]
        project_id: String,
        /// The revision you observed.
        #[arg(long, allow_hyphen_values = true)]
        rev: String,
        /// Keep its sessions, without a project.
        #[arg(long, conflicts_with = "end")]
        orphan: bool,
        /// End these sessions, exactly the project's; repeat for several.
        #[arg(long, allow_hyphen_values = true)]
        end: Vec<String>,
    },
}

#[derive(Subcommand)]
enum Token {
    /// Issue a token; prints its ID, then its secret, once.
    Issue {
        #[arg(long)]
        label: String,
    },
    /// List tokens, never their secrets.
    List,
    /// Revoke one token; its connections close.
    Revoke {
        #[arg(allow_hyphen_values = true)]
        credential_id: String,
    },
}

#[derive(Subcommand)]
enum Op {
    /// Look up an operation's outcome.
    Get {
        #[arg(allow_hyphen_values = true)]
        operation_id: String,
    },
    /// Ask a running operation to stop.
    Cancel {
        #[arg(allow_hyphen_values = true)]
        operation_id: String,
    },
    /// Release an operation's retained recovery data.
    Ack {
        #[arg(allow_hyphen_values = true)]
        operation_id: String,
    },
}

/// `--wait`'s default, in seconds.
const SNAPSHOT_WAIT: u64 = 10;

async fn dispatch(connection: Option<String>, command: Command) -> run::Result<()> {
    // The daemon's side of a route needs only the daemon's directories.
    if let Command::Remote(remote) = &command {
        let paths = scryned::paths::Paths::from_env().map_err(|error| Error::Failed(error.to_string()))?;
        return match remote {
            Remote::Login { label, start } => crate::route::remote_login(&paths, label, *start),
            Remote::Bridge { start } => crate::route::remote_bridge(&paths, *start),
        };
    }
    let context = Context::from_env(connection)?;
    match command {
        Command::Remote(_) => unreachable!("handled above"),
        Command::Login { name, route } => run::login(&context, name.as_deref(), &route.login()).await,
        Command::Use { name } => run::use_profile(&context, &name),
        Command::Version => run::version(&context).await,
        Command::Token(Token::Issue { label }) => run::token_issue(&context, &label).await,
        Command::Token(Token::List) => run::token_list(&context).await,
        Command::Token(Token::Revoke { credential_id }) => run::token_revoke(&context, &credential_id).await,
        Command::Op(Op::Get { operation_id }) => run::op_get(&context, &operation_id).await,
        Command::Op(Op::Cancel { operation_id }) => run::op_cancel(&context, &operation_id).await,
        Command::Op(Op::Ack { operation_id }) => run::op_ack(&context, &operation_id).await,
        Command::Daemon(Daemon::Inspect) => workspace::inspect(&context).await,
        Command::Daemon(Daemon::Stop { rev, sessions }) => workspace::stop(&context, &rev, &sessions).await,
        Command::Daemon(Daemon::Retire { rev }) => workspace::retire(&context, &rev).await,
        Command::Root(Root::List) => workspace::root_list(&context).await,
        Command::Root(Root::Add { path }) => workspace::root_add(&context, &path).await,
        Command::Root(Root::Remove { root_id, rev }) => workspace::root_remove(&context, &root_id, &rev).await,
        Command::Project(Project::List) => workspace::project_list(&context).await,
        Command::Project(Project::Add { name, roots }) => workspace::project_add(&context, &name, &roots).await,
        Command::Project(Project::Set { project_id, rev, name, roots }) => {
            let change = ProjectChange { name: name.as_deref(), roots: roots.as_deref() };
            workspace::project_set(&context, &project_id, &rev, change).await
        }
        Command::Project(Project::Remove { project_id, rev, orphan, end }) => {
            let sessions = match (orphan, end.is_empty()) {
                (true, _) => Sessions::Orphan,
                (false, true) => Sessions::Refuse,
                (false, false) => Sessions::End(end),
            };
            workspace::project_remove(&context, &project_id, &rev, sessions).await
        }
        Command::Locate { path } => files::locate_path(&context, &path).await,
        Command::Stat { path, sha256 } => files::stat(&context, &path, sha256.as_deref()).await,
        Command::LsFiles { path } => files::ls_files(&context, &path).await,
        Command::Cat { path, rev } => files::cat(&context, &path, rev.as_deref()).await,
        Command::Get { path, out, rev } => files::get(&context, &path, &out, rev.as_deref()).await,
        Command::Put { path, rev, create: _, from } => {
            files::put(&context, &path, rev.as_deref(), from.as_deref()).await
        }
        Command::Watch { paths, count } => files::watch(&context, &paths, count).await,
        Command::Mkdir { path } => entries::mkdir(&context, &path).await,
        Command::Mv { from, to, options } => entries::mv(&context, &options.of(&from, &to)).await,
        Command::Cp { from, to, recursive: _, options } => entries::cp(&context, &options.of(&from, &to)).await,
        Command::Rm { path, rev, permanent } => entries::rm(&context, &path, rev.as_deref(), permanent).await,
        Command::Edit { path: Some(path), resume: _ } => files::edit(&context, &path).await,
        Command::Edit { path: None, resume: Some(id) } => files::resume(&context, &id).await,
        Command::Edit { path: None, resume: None } => files::kept(&context),
        Command::Git(Git::Repos) => repos::repos(&context).await,
        Command::Git(Git::Discover { root_id }) => repos::discover(&context, &root_id).await,
        Command::Git(Git::Refresh { repository_id }) => repos::refresh(&context, repository_id.as_deref()).await,
        Command::Git(Git::Status { repository_id, filter }) => {
            repos::status(&context, &repository_id, filter.as_deref()).await
        }
        Command::Git(Git::Diff { repository_id, path, target, range, context: lines }) => {
            repos::diff(&context, &repository_id, &path, &target, range.as_deref(), lines).await
        }
        Command::Git(Git::Log { repository_id, range, path, limit }) => {
            repos::log(&context, &repository_id, range.as_deref(), path.as_deref(), limit).await
        }
        Command::Git(Git::Worktrees { repository_id }) => repos::worktrees(&context, &repository_id).await,
        Command::Search(Search::Names { query, within, limit }) => {
            repos::names(&context, &query, &within.scope(), limit).await
        }
        Command::Search(Search::Text { query, within, regex, case_sensitive, include, exclude, max }) => {
            let search = Text { query: &query, regex, case_sensitive, include: &include, exclude: &exclude, max };
            repos::text(&context, &search, &within.scope()).await
        }
        Command::Ls => terminal::ls(&context).await,
        Command::Profiles { detect } => terminal::profiles(&context, detect).await,
        Command::New { project, profile, cwd, label, argv } => {
            let new = New {
                project: project.as_deref(),
                profile: profile.as_deref(),
                cwd: cwd.as_deref(),
                label: label.as_deref(),
                argv: &argv,
            };
            terminal::new(&context, new).await
        }
        Command::Attach { session_id, take } => terminal::attach(&context, &session_id, take).await,
        Command::Resume { session_id, mode } => terminal::resume(&context, &session_id, &mode).await,
        Command::Rename { session_id, rev, label } => {
            terminal::rename(&context, &session_id, &rev, label.as_deref()).await
        }
        Command::End { session_id, rev, force } => terminal::end(&context, &session_id, &rev, force).await,
        Command::Remove { session_id, rev } => terminal::remove(&context, &session_id, &rev).await,
        Command::Inbox { all } => attention::inbox(&context, all).await,
        Command::Read { session_id, rev } => attention::read(&context, &session_id, &rev).await,
        Command::Dismiss(act) => attention::dismiss(&context, act.target()?).await,
        Command::Clear(act) => attention::clear(&context, act.target()?).await,
        Command::Report { state, session, kind, app, id, message, title } => {
            let report = Report {
                session: session.as_deref(),
                state: &state,
                kind: kind.as_deref(),
                app: app.as_deref(),
                id: id.as_deref(),
                message: message.as_deref(),
                title: title.as_deref(),
            };
            attention::report(&context, report).await
        }
        Command::Tui { snapshot, keys, wait, glyphs } => {
            let usage = Error::Usage;
            let options = crate::tui::Options {
                snapshot: snapshot.as_deref().map(crate::tui::parse_size).transpose().map_err(usage)?,
                keys: crate::tui::parse_keys(keys.as_deref().unwrap_or_default()).map_err(usage)?,
                wait: std::time::Duration::from_secs(wait),
                glyphs: match glyphs.as_deref() {
                    None => None,
                    Some(name) => Some(
                        crate::tui::glyphs::GlyphSet::parse(name)
                            .ok_or_else(|| usage(format!("{name} is not nerd, unicode or ascii")))?,
                    ),
                },
            };
            // On the heap: the TUI's state makes its future large.
            Box::pin(crate::tui::run(&context, options)).await
        }
    }
}

/// Whether `scry` takes the command line `args`, its own name left out,
/// so a test can check every command line the documentation names. A
/// request for the help or the version is taken; the error is what `scry`
/// would print.
pub fn parses(args: &[&str]) -> Result<(), String> {
    match Cli::try_parse_from(std::iter::once("scry").chain(args.iter().copied())) {
        Ok(_) => Ok(()),
        Err(error) if matches!(error.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// The command `scry` with none runs: `scry tui` with its defaults when
/// standard input and output are both terminals (spec 022, Starting the
/// daemon 4); otherwise none, and the help is printed.
fn bare(terminals: bool) -> Option<Command> {
    terminals.then_some(Command::Tui { snapshot: None, keys: None, wait: SNAPSHOT_WAIT, glyphs: None })
}

/// Runs the command `cli` names, on a runtime of its own. With none, see
/// [`bare`]: the help goes to standard error, and the exit status is 2.
pub fn run(cli: Cli) -> ExitCode {
    let terminals = || std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let Some(command) = cli.command.or_else(|| bare(terminals())) else {
        let _ = Cli::command().write_long_help(&mut std::io::stderr());
        return ExitCode::from(2);
    };
    // The TUI's connection workers run beside its event loop.
    let mut builder = if matches!(command, Command::Tui { .. }) {
        tokio::runtime::Builder::new_multi_thread()
    } else {
        tokio::runtime::Builder::new_current_thread()
    };
    let runtime = match builder.enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => return Error::Failed(error.to_string()).exit(),
    };
    match runtime.block_on(dispatch(cli.connection, command)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => error.exit(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_are_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn version_names_the_protocol() {
        let shown = Cli::try_parse_from(["scry", "--version"]).err().expect("--version stops parsing");
        assert_eq!(shown.kind(), clap::error::ErrorKind::DisplayVersion);
        let build = option_env!("SCRYNE_BUILD").unwrap_or("dev");
        assert_eq!(
            shown.to_string(),
            format!("scry {} (protocol {VERSION}, build {build})\n", env!("CARGO_PKG_VERSION"))
        );
    }

    /// Spec 022, Starting the daemon 4: `scry` alone on a terminal is
    /// `scry tui` with its defaults; elsewhere it runs nothing.
    #[test]
    fn no_command_on_a_terminal_is_tui() {
        let tui = Cli::try_parse_from(["scry", "tui"]).unwrap().command;
        let (Some(Command::Tui { snapshot, keys, wait, glyphs }), Some(Command::Tui { wait: default, .. })) =
            (bare(true), tui)
        else {
            panic!("scry tui");
        };
        assert!(snapshot.is_none() && keys.is_none() && glyphs.is_none());
        assert_eq!(wait, default);
        assert!(bare(false).is_none());
    }

    #[test]
    fn command_lines_parse_and_unknown_ones_do_not() {
        for line in
            [&["scry", "version"][..], &["scry", "--connection", "laptop", "tui"], &["scry", "login", "--ssh", "host"]]
        {
            assert!(Cli::try_parse_from(line).is_ok(), "{line:?}");
        }
        assert!(Cli::try_parse_from(["scry", "frobnicate"]).is_err());
        assert!(Cli::try_parse_from(["scry"]).is_ok_and(|cli| cli.command.is_none()), "no command");
        assert!(Cli::try_parse_from(["scry", "login", "--ssh", "a", "--podman", "b"]).is_err());
    }

    #[test]
    fn parses_takes_help_and_version_and_refuses_the_rest() {
        for line in [&["version"][..], &[], &["tui", "--help"], &["--version"], &["login", "--podman", "dev"]] {
            assert_eq!(parses(line), Ok(()), "{line:?}");
        }
        for wrong in [&["frobnicate"][..], &["login", "--ssh"], &["daemon", "retire"]] {
            assert!(parses(wrong).is_err(), "{wrong:?}");
        }
    }

    /// Spec 022, Documentation 1: `scry tui --help` names the recommended
    /// setup, and calls nothing a prototype.
    #[test]
    fn tui_help_names_the_recommended_setup() {
        let mut command = Cli::command();
        let help = command.find_subcommand_mut("tui").expect("tui").render_long_help().to_string();
        assert!(help.contains(RECOMMENDED_SETUP), "{help}");
        assert!(!help.to_lowercase().contains("prototype"), "{help}");
    }

    #[test]
    fn profiles_detects_first_only_when_asked() {
        let detect = |line: &[&str]| match Cli::try_parse_from(line).map(|cli| cli.command) {
            Ok(Some(Command::Profiles { detect })) => detect,
            other => panic!("{line:?}: {:?}", other.map(|_| ())),
        };
        assert!(!detect(&["scry", "profiles"]));
        assert!(detect(&["scry", "profiles", "--detect"]));
    }
}
