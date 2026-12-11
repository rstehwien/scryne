//! `host.listFolders`: the folders in a folder anywhere on the daemon's
//! host, for completing a typed path. A leading `~` is the daemon user's
//! home, as `root.add` takes it. Only subfolders the daemon user can read
//! are listed, a link to a folder among them; files never are, and nothing
//! is registered.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use scryne_protocol::methods::{ListFolders, Subfolder};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use serde_json::json;

use super::fs_error;
use crate::names;
use crate::server::Shared;

/// The folder `typed` names on this host: absolute, or `~`-led with
/// `home` for the `~`.
pub fn folder(typed: &str, home: Option<&Path>) -> Result<PathBuf, RpcError> {
    let path = names::home_expanded(typed, home);
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(RpcError::invalid_params("nativePath must be absolute, or start with ~ for the home"))
    }
}

/// `host.listFolders`: the subfolders of `params.native_path` in name
/// order, listed on a blocking thread.
pub async fn list(shared: &Arc<Shared>, params: &ListFolders) -> Result<Vec<Subfolder>, RpcError> {
    let dir = folder(&params.native_path, shared.home.as_deref())?;
    tokio::task::spawn_blocking(move || subfolders(&dir))
        .await
        .map_err(|_| RpcError::app(ErrorKind::Io, "Listing the folders stopped"))?
}

fn not_found(dir: &Path, reason: &str, says: &str) -> RpcError {
    RpcError::app(ErrorKind::NotFound, format!("{} {says}", names::display(dir)))
        .with_details(json!({"reason": reason}))
}

/// The folders in `dir` the daemon user can read, by name: `notFound` with
/// `missing` or `notAFolder` when `dir` is not a folder, and
/// `permissionDenied` when it cannot be read.
pub fn subfolders(dir: &Path) -> Result<Vec<Subfolder>, RpcError> {
    let what = names::display(dir);
    match std::fs::metadata(dir) {
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            return Err(not_found(dir, "missing", "does not exist"));
        }
        Err(error) => return Err(fs_error(&error, &what)),
        Ok(meta) if !meta.is_dir() => return Err(not_found(dir, "notAFolder", "is not a folder")),
        Ok(_) => {}
    }
    let children = std::fs::read_dir(dir).map_err(|error| fs_error(&error, &what))?;
    let mut found = Vec::new();
    for child in children {
        let child = child.map_err(|error| fs_error(&error, &what))?;
        let path = child.path();
        // A link counts as what it names; a folder that cannot be read
        // completes to nothing, so it is left out.
        if !path.is_dir() || std::fs::read_dir(&path).is_err() {
            continue;
        }
        let name = child.file_name();
        let hidden = name.to_string_lossy().starts_with('.') || super::calls::hidden_attribute(&child);
        found.push((name.clone(), Subfolder { name: names::name(&name), hidden }));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found.into_iter().map(|(_, subfolder)| subfolder).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_absolute_or_starts_at_the_home() {
        let home = std::env::temp_dir().join("scryned-folders-home");
        assert_eq!(folder("~", Some(&home)).unwrap(), home);
        assert_eq!(folder("~/src", Some(&home)).unwrap(), home.join("src"));
        assert_eq!(folder("~/src", None).unwrap_err().code, -32602, "no home, no ~");
        assert_eq!(folder("src/x", Some(&home)).unwrap_err().code, -32602, "relative");
        assert_eq!(folder("~bob/src", Some(&home)).unwrap_err().code, -32602, "another user's home");
    }
}
