//! `scry inbox`, `read`, `dismiss`, `clear` and `report`. Each action takes
//! what the user observed: a row's revision, or for `--all` the journal
//! sequence `scry inbox` printed. Nothing is looked up silently.

use scryne_protocol::types::{Id, Row, U64};
use serde_json::{Value, json};

use crate::run::{Context, Error, Result, connect_to};

fn id(text: &str) -> Result<Id> {
    Id::new(text).map_err(|_| Error::Usage(format!("{text} is not an ID")))
}

fn text<'a>(row: &'a Row, key: &str) -> &'a str {
    row.value.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// One line per session: ID, revision, status, read or unread, source,
/// app, message.
fn line(row: &Row) -> String {
    let read = if row.value.get("unread") == Some(&json!(true)) { "unread" } else { "read" };
    format!(
        "{}\t{}\t{}\t{read}\t{}\t{}\t{}",
        row.id.as_str(),
        row.revision.as_str(),
        text(row, "status"),
        text(row, "source"),
        text(row, "app"),
        text(row, "message")
    )
}

fn row_of(value: Option<Value>) -> Result<Row> {
    let value = value.unwrap_or_default();
    serde_json::from_value(value["row"].clone()).map_err(|error| Error::Failed(format!("an unreadable row: {error}")))
}

/// Whether a row asks for the user: unread, finished or blocked.
fn needs_you(row: &Row) -> bool {
    let status = text(row, "status");
    row.value.get("unread") == Some(&json!(true))
        || matches!(status, "done" | "exited" | "needsPermission" | "needsInput" | "needsAuth" | "error")
}

/// `scry inbox`: a `sequence` line, then the sessions that need the user,
/// or with `all` every session, oldest status first.
pub async fn inbox(context: &Context, all: bool) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let view = connected.sync().await?;
    connected.session.close().await;
    let sequence = view.sequence().ok_or_else(|| Error::Failed("the view is not ready".into()))?;
    let mut rows: Vec<&Row> = view.rows().filter(|row| row.kind == "attention" && (all || needs_you(row))).collect();
    rows.sort_by(|a, b| text(a, "since").cmp(text(b, "since")).then_with(|| a.id.cmp(&b.id)));
    println!("sequence\t{sequence}");
    for row in rows {
        println!("{}", line(row));
    }
    Ok(())
}

/// What `read`, `dismiss` and `clear` act on.
pub enum Target<'a> {
    /// One session at the revision observed.
    One { session: &'a str, revision: &'a str },
    /// Every session `scry inbox` showed at `sequence`, in `project` if given.
    All { sequence: &'a str, project: Option<&'a str> },
}

impl<'a> Target<'a> {
    /// The target the arguments name, or a usage error.
    pub fn of(
        session: Option<&'a str>,
        revision: Option<&'a str>,
        all: bool,
        sequence: Option<&'a str>,
        project: Option<&'a str>,
    ) -> Result<Self> {
        match (session, revision, all, sequence) {
            (Some(session), Some(revision), false, None) if project.is_none() => Ok(Self::One { session, revision }),
            (None, None, true, Some(sequence)) => Ok(Self::All { sequence, project }),
            _ => Err(Error::Usage("give a session ID and --rev, or --all and the --seq `scry inbox` printed".into())),
        }
    }
}

/// `scry read`: marks one session read.
pub async fn read(context: &Context, session: &str, revision: &str) -> Result<()> {
    one(context, "attention.markRead", session, revision).await
}

/// `scry dismiss`: `done` and `exited` become `idle`.
pub async fn dismiss(context: &Context, target: Target<'_>) -> Result<()> {
    match target {
        Target::One { session, revision } => one(context, "attention.dismiss", session, revision).await,
        Target::All { sequence, project } => all(context, &["done", "exited"], sequence, project).await,
    }
}

/// `scry clear`: a `needs*` or `error` becomes `idle`.
pub async fn clear(context: &Context, target: Target<'_>) -> Result<()> {
    match target {
        Target::One { session, revision } => one(context, "attention.clear", session, revision).await,
        Target::All { sequence, project } => {
            all(context, &["needsPermission", "needsInput", "needsAuth", "error"], sequence, project).await
        }
    }
}

async fn one(context: &Context, method: &str, session: &str, revision: &str) -> Result<()> {
    let (session, revision) = (id(session)?, id(revision)?);
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    let operation = connected.mutate(method, json!({"sessionId": session, "expectedRevision": revision})).await?;
    connected.session.close().await;
    println!("{}", line(&row_of(operation.value)?));
    Ok(())
}

async fn all(context: &Context, statuses: &[&str], sequence: &str, project: Option<&str>) -> Result<()> {
    let sequence: u64 = sequence.parse().map_err(|_| Error::Usage(format!("{sequence} is not a sequence")))?;
    let mut params = json!({"statuses": statuses, "expectedSequence": U64(sequence)});
    if let Some(project) = project {
        params["projectId"] = json!(id(project)?);
    }
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    let operation = connected.mutate("attention.dismissAll", params).await?;
    connected.session.close().await;
    println!("{}", operation.value.unwrap_or_default()["rows"]);
    Ok(())
}

/// What `scry report` says, as an OSC 7501 report does.
pub struct Report<'a> {
    pub session: Option<&'a str>,
    pub state: &'a str,
    pub kind: Option<&'a str>,
    pub app: Option<&'a str>,
    pub id: Option<&'a str>,
    pub message: Option<&'a str>,
    pub title: Option<&'a str>,
}

/// `scry report`: for hooks. The session is `--session`, or the
/// `SCRYNE_SESSION_ID` the daemon gave the hook's terminal.
pub async fn report(context: &Context, report: Report<'_>) -> Result<()> {
    let from_env = std::env::var("SCRYNE_SESSION_ID").ok().filter(|session| !session.is_empty());
    let session =
        report.session.map(str::to_string).or(from_env).ok_or_else(|| {
            Error::Usage("give --session, or run inside a session, which sets SCRYNE_SESSION_ID".into())
        })?;
    if !["idle", "working", "blocked", "done", "error", "clear"].contains(&report.state) {
        return Err(Error::Usage(format!("{} is not idle, working, blocked, done, error or clear", report.state)));
    }
    if report.kind.is_some_and(|kind| !["permission", "question", "auth"].contains(&kind)) {
        return Err(Error::Usage("--kind is permission, question or auth".into()));
    }
    let mut params = json!({"sessionId": id(&session)?, "state": report.state});
    for (key, value) in [
        ("kind", report.kind),
        ("app", report.app),
        ("id", report.id),
        ("message", report.message),
        ("title", report.title),
    ] {
        if let Some(value) = value {
            params[key] = json!(value);
        }
    }
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    let operation = connected.mutate("session.report", params).await?;
    connected.session.close().await;
    println!("{}", line(&row_of(operation.value)?));
    Ok(())
}
