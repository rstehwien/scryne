use std::process::ExitCode;

use clap::{Parser, Subcommand};
use scry::run::{self, Context, Error};
use scry::terminal::{self, New};
use scry::workspace::{self, ProjectChange, Sessions};

/// The scryned command-line client.
///
/// Exit status: 0 success, 1 failure with no effect, 2 usage, 3 unknown
/// outcome (the operation ID is printed on standard output).
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// The connection profile to use instead of the current one.
    #[arg(long, global = true)]
    profile: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Store a token for the local daemon under a profile, starting the
    /// daemon if none runs. The secret is read from the terminal or stdin.
    Login {
        #[arg(default_value = "local")]
        name: String,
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
    /// Terminal sessions: ID, revision, state, control, name, project.
    Ls,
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
}

#[derive(Subcommand)]
enum Daemon {
    /// State, revision, session and operation counts.
    Inspect,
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

async fn dispatch(cli: Cli) -> run::Result<()> {
    let context = Context::from_env(cli.profile)?;
    match cli.command {
        Command::Login { name } => run::login(&context, &name).await,
        Command::Use { name } => run::use_profile(&context, &name),
        Command::Version => run::version(&context).await,
        Command::Token(Token::Issue { label }) => run::token_issue(&context, &label).await,
        Command::Token(Token::List) => run::token_list(&context).await,
        Command::Token(Token::Revoke { credential_id }) => run::token_revoke(&context, &credential_id).await,
        Command::Op(Op::Get { operation_id }) => run::op_get(&context, &operation_id).await,
        Command::Op(Op::Cancel { operation_id }) => run::op_cancel(&context, &operation_id).await,
        Command::Op(Op::Ack { operation_id }) => run::op_ack(&context, &operation_id).await,
        Command::Daemon(Daemon::Inspect) => workspace::inspect(&context).await,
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
        Command::Ls => terminal::ls(&context).await,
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
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => return Error::Failed(error.to_string()).exit(),
    };
    match runtime.block_on(dispatch(cli)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => error.exit(),
    }
}
