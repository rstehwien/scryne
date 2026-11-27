//! `scry daemon inspect|stop|retire`, `scry root` and `scry project`. Shared mutations
//! synchronize first, and take the revision the user observed (`--rev`);
//! they never look one up silently.

use scryne_client::sync::View;
use scryne_protocol::methods::{Inspect, Ready, RowsPage, Subscribed};
use scryne_protocol::rows::CORE_KINDS;
use scryne_protocol::types::{Id, Row, U64};
use serde_json::{Value, json};

use crate::run::{Connected, Context, Error, Result, connect_to};

impl Connected {
    /// Synchronizes the core kinds: a snapshot, every page, ready.
    pub async fn sync(&mut self) -> Result<View> {
        let incarnation = self.session.initialized().incarnation.clone();
        let mut view = View::new(CORE_KINDS);
        let subscribed: Subscribed = self.query("state.subscribe", view.subscribe_params(&incarnation)).await?;
        let resumed = view.subscribed(&incarnation, &subscribed);
        let sequence = if let Some(sequence) = resumed {
            sequence
        } else {
            let snapshot = subscribed.snapshot_id.clone();
            let mut cursor: Option<Id> = None;
            loop {
                let mut params = json!({"snapshotId": snapshot, "limit": 200});
                if let Some(cursor) = &cursor {
                    params["cursor"] = json!(cursor);
                }
                let page: RowsPage = self.query("state.page", params).await?;
                match view.page(page) {
                    Ok(Some(next)) => cursor = Some(next),
                    Ok(None) => return Err(Error::Failed("a snapshot page without a cursor".into())),
                    Err(sequence) => break sequence,
                }
            }
        };
        let params = json!({"subscriptionId": subscribed.subscription_id, "sequence": U64(sequence)});
        let _: Ready = self.query("state.ready", params).await?;
        view.ready(sequence);
        Ok(view)
    }
}

fn id(text: &str) -> Result<Id> {
    Id::new(text).map_err(|_| Error::Usage(format!("{text} is not an ID")))
}

fn text(row: &Row, key: &str) -> String {
    row.value.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn root_line(row: &Row) -> String {
    let exists = if row.value.get("exists") == Some(&json!(true)) { "present" } else { "missing" };
    format!("{}\t{}\t{}\t{exists}", row.id.as_str(), row.revision.as_str(), text(row, "displayPath"))
}

fn project_line(row: &Row) -> String {
    let items: Vec<String> = row
        .value
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| match item.get("rootId").and_then(Value::as_str) {
            Some(root) => format!("root:{root}"),
            None => format!("file:{}", item["file"]["rootId"].as_str().unwrap_or_default()),
        })
        .collect();
    format!("{}\t{}\t{}\t{}", row.id.as_str(), row.revision.as_str(), text(row, "name"), items.join(","))
}

fn row_of(value: &Value) -> Result<Row> {
    serde_json::from_value(value["row"].clone()).map_err(|error| Error::Failed(format!("an unreadable row: {error}")))
}

pub async fn inspect(context: &Context) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let inspect: Inspect = connected.query("daemon.inspect", json!({})).await?;
    connected.session.close().await;
    let state = serde_json::to_value(inspect.state).unwrap_or_default();
    println!("state\t{}", state.as_str().unwrap_or_default());
    println!("revision\t{}", inspect.revision.as_str());
    println!("sessions\t{}", inspect.sessions);
    println!("operations\t{}", inspect.operations);
    Ok(())
}

/// `scry daemon stop`: the confirmed sessions end, then the daemon exits.
/// Prints the operation ID, which the next daemon still answers for.
pub async fn stop(context: &Context, revision: &str, sessions: &[String]) -> Result<()> {
    let revision = id(revision)?;
    let sessions = sessions.iter().map(|session| id(session)).collect::<Result<Vec<Id>>>()?;
    let mut connected = connect_to(context).await?;
    let params = json!({"expectedRevision": revision, "sessionIds": sessions});
    let operation = connected.mutate_within("daemon.stop", params, 30_000).await?;
    connected.session.close().await;
    println!("stopped\t{}", operation.operation_id.as_str());
    Ok(())
}

/// `scry daemon retire`: the daemon drains, then exits.
pub async fn retire(context: &Context, revision: &str) -> Result<()> {
    let revision = id(revision)?;
    let mut connected = connect_to(context).await?;
    connected.mutate("daemon.retire", json!({"expectedRevision": revision})).await?;
    connected.session.close().await;
    println!("draining");
    Ok(())
}

pub async fn root_list(context: &Context) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let view = connected.sync().await?;
    connected.session.close().await;
    for row in view.rows().filter(|row| row.kind == "root") {
        println!("{}", root_line(row));
    }
    Ok(())
}

pub async fn root_add(context: &Context, path: &str) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let path = connected.native_path(path)?;
    connected.sync().await?;
    let operation = connected.mutate("root.add", json!({"nativePath": path})).await?;
    connected.session.close().await;
    println!("{}", root_line(&row_of(&operation.value.unwrap_or_default())?));
    Ok(())
}

pub async fn root_remove(context: &Context, root: &str, revision: &str) -> Result<()> {
    let (root, revision) = (id(root)?, id(revision)?);
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    connected.mutate("root.remove", json!({"rootId": root, "expectedRevision": revision})).await?;
    connected.session.close().await;
    println!("{}", root.as_str());
    Ok(())
}

pub async fn project_list(context: &Context) -> Result<()> {
    let mut connected = connect_to(context).await?;
    let view = connected.sync().await?;
    connected.session.close().await;
    for row in view.rows().filter(|row| row.kind == "project") {
        println!("{}", project_line(row));
    }
    Ok(())
}

fn root_items(roots: &[String]) -> Result<Vec<Value>> {
    roots.iter().map(|root| Ok(json!({"kind": "root", "rootId": id(root)?}))).collect()
}

pub async fn project_add(context: &Context, name: &str, roots: &[String]) -> Result<()> {
    let items = root_items(roots)?;
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    // The daemon sets `createdAt` when it creates the project.
    let value = json!({"name": name, "items": items, "meta": {}, "createdAt": "1970-01-01T00:00:00.000Z"});
    let params = json!({"projectId": scryned::server::new_id(), "expectedRevision": null, "value": value});
    let operation = connected.mutate("project.put", params).await?;
    connected.session.close().await;
    println!("{}", project_line(&row_of(&operation.value.unwrap_or_default())?));
    Ok(())
}

/// What `scry project set` changes; the rest is kept from the synchronized row.
pub struct ProjectChange<'a> {
    pub name: Option<&'a str>,
    pub roots: Option<&'a [String]>,
}

pub async fn project_set(context: &Context, project: &str, revision: &str, change: ProjectChange<'_>) -> Result<()> {
    let (project, revision) = (id(project)?, id(revision)?);
    let mut connected = connect_to(context).await?;
    let view = connected.sync().await?;
    let row = view.get("project", &project).ok_or_else(|| Error::Failed(format!("no project {}", project.as_str())))?;
    let mut value = Value::Object(row.value.clone());
    if let Some(name) = change.name {
        value["name"] = json!(name);
    }
    if let Some(roots) = change.roots {
        value["items"] = json!(root_items(roots)?);
    }
    let params = json!({"projectId": project, "expectedRevision": revision, "value": value});
    let operation = connected.mutate("project.put", params).await?;
    connected.session.close().await;
    println!("{}", project_line(&row_of(&operation.value.unwrap_or_default())?));
    Ok(())
}

/// What happens to a removed project's sessions.
pub enum Sessions {
    Refuse,
    Orphan,
    End(Vec<String>),
}

pub async fn project_remove(context: &Context, project: &str, revision: &str, sessions: Sessions) -> Result<()> {
    let (project, revision) = (id(project)?, id(revision)?);
    let mut params = json!({"projectId": project, "expectedRevision": revision});
    match sessions {
        Sessions::Refuse => params["sessions"] = json!("refuse"),
        Sessions::Orphan => params["sessions"] = json!("orphan"),
        Sessions::End(ids) => {
            params["sessions"] = json!("end");
            params["sessionIds"] = json!(ids.iter().map(|text| id(text)).collect::<Result<Vec<_>>>()?);
        }
    }
    let mut connected = connect_to(context).await?;
    connected.sync().await?;
    connected.mutate("project.remove", params).await?;
    connected.session.close().await;
    println!("{}", project.as_str());
    Ok(())
}
