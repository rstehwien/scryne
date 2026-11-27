//! Search (protocol "Search"): a name index for Quick open and a text
//! search job. Both walk roots as Git would see them: `.gitignore` and
//! `.ignore` rules apply, `.git` is skipped, and links are never followed,
//! so nothing outside a root is read.

mod names;
mod text;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ignore::WalkBuilder;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Id, Location};
use serde_json::Value;

pub use names::{names, score};
pub use text::text;

use crate::server::Shared;

/// How long a root's name index serves before it is walked again.
pub const INDEX_AGE: Duration = Duration::from_secs(10);

/// One root's indexed files, relative to the root; `None` when the root
/// did not fit in `searchNamesIndexEntries`.
struct Index {
    built: Instant,
    files: Option<Arc<Vec<PathBuf>>>,
}

#[derive(Default)]
pub struct Search {
    index: Mutex<HashMap<Id, Index>>,
}

/// A walker over `root` with the ignore rules every search uses.
fn walker(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder.hidden(false).follow_links(false).filter_entry(|entry| entry.file_name() != ".git");
    builder
}

/// The roots a search covers: `rootIds`, else the project's roots, else
/// every root; with both, those of `rootIds` the project lists.
fn roots(shared: &Shared, project: Option<&Id>, ids: Option<&[Id]>) -> Result<Vec<(Id, PathBuf)>, RpcError> {
    let project_roots: Option<Vec<Id>> = match project {
        None => None,
        Some(project) => {
            let row = shared
                .state
                .get("project", project)
                .ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such project"))?;
            let items = row.value.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
            Some(
                items
                    .iter()
                    .filter_map(|item| item.get("rootId").and_then(Value::as_str))
                    .filter_map(|id| Id::new(id).ok())
                    .collect(),
            )
        }
    };
    let chosen: Vec<Id> = match (ids, project_roots) {
        (Some(ids), Some(listed)) => ids.iter().filter(|id| listed.contains(id)).cloned().collect(),
        (Some(ids), None) => ids.to_vec(),
        (None, Some(listed)) => listed,
        (None, None) => shared.state.rows("root").into_iter().map(|row| row.id).collect(),
    };
    chosen
        .into_iter()
        .map(|id| {
            let path = shared.workspace.root_path(&id).ok_or_else(|| {
                RpcError::app(ErrorKind::NotFound, "No such root").with_details(serde_json::json!({"rootId": id}))
            })?;
            Ok((id, path))
        })
        .collect()
}

/// The location of a file `relative` to a root.
fn location(shared: &Shared, root: &Id, relative: &Path) -> Location {
    Location {
        workspace_id: shared.workspace_id.clone(),
        root_id: root.clone(),
        segments: relative.components().map(|part| crate::names::name(part.as_os_str())).collect(),
    }
}

/// A walked path relative to its root.
fn relative(root: &Path, path: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(root).ok()?;
    (!rest.as_os_str().is_empty()).then(|| rest.to_path_buf())
}
