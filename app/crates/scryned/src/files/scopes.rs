//! Confined read scopes: the roots content-originated reads may reach, and
//! the resolution of a document's references against its daemon location.
//! Every read through a scope is checked on the opened handle, so a link or
//! a race cannot lead it outside.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use scryne_protocol::Limits;
use scryne_protocol::methods::{Resolved, ScopeOpen, ScopeOpened, ScopeResolve};
use scryne_protocol::rows::ProjectItem;
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Id, Location, Name};

use super::{Confine, Files, fs_error, limit};
use crate::names;
use crate::server::{Shared, new_id};

/// A scope unused this long is gone.
pub const IDLE: Duration = Duration::from_secs(600);

struct Scope {
    connection: Id,
    confine: Confine,
    used: Instant,
}

#[derive(Default)]
pub struct Scopes {
    table: Mutex<HashMap<Id, Scope>>,
}

fn denied(message: &str) -> RpcError {
    RpcError::app(ErrorKind::PermissionDenied, message.to_string())
}

fn unsupported(message: &str) -> RpcError {
    RpcError::app(ErrorKind::Unsupported, message.to_string())
}

impl Scopes {
    /// The scope's confinement, refreshed for another ten minutes.
    pub fn confine(&self, connection: &Id, scope: &Id) -> Result<Confine, RpcError> {
        let mut table = self.table.lock().expect("scopes lock");
        let now = Instant::now();
        table.retain(|_, scope| now.duration_since(scope.used) < IDLE);
        let scope = table
            .get_mut(scope)
            .filter(|scope| &scope.connection == connection)
            .ok_or_else(|| RpcError::app(ErrorKind::NotFound, "No such scope on this connection"))?;
        scope.used = now;
        Ok(scope.confine.clone())
    }

    fn insert(&self, connection: &Id, confine: Confine, limits: &Limits) -> Result<Id, RpcError> {
        let mut table = self.table.lock().expect("scopes lock");
        let now = Instant::now();
        table.retain(|_, scope| now.duration_since(scope.used) < IDLE);
        if table.values().filter(|scope| &scope.connection == connection).count()
            >= usize::try_from(limits.scopes_per_connection).unwrap_or(usize::MAX)
        {
            return Err(limit("scopesPerConnection", limits.scopes_per_connection));
        }
        if table.len() >= usize::try_from(limits.scopes_global).unwrap_or(usize::MAX) {
            return Err(limit("scopesGlobal", limits.scopes_global));
        }
        let id = new_id();
        table.insert(id.clone(), Scope { connection: connection.clone(), confine, used: now });
        Ok(id)
    }

    pub fn close(&self, connection: &Id, scope: &Id) -> bool {
        let mut table = self.table.lock().expect("scopes lock");
        if table.get(scope).is_some_and(|scope| &scope.connection == connection) {
            table.remove(scope);
            return true;
        }
        false
    }

    pub fn disconnect(&self, connection: &Id) {
        self.table.lock().expect("scopes lock").retain(|_, scope| &scope.connection != connection);
    }
}

/// Percent-decodes one path segment, once. Encoded separators, NUL and
/// malformed escapes or UTF-8 are refused.
pub fn decode_segment(segment: &str) -> Result<String, RpcError> {
    let bad = |why: &str| RpcError::invalid_params(format!("The reference {why}"));
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3).and_then(|hex| std::str::from_utf8(hex).ok());
            let byte =
                hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()).ok_or_else(|| bad("has a malformed escape"))?;
            if matches!(byte, b'/' | b'\\') {
                return Err(bad("encodes a separator"));
            }
            if byte == 0 {
                return Err(bad("encodes NUL"));
            }
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| bad("does not decode to UTF-8"))
}

/// A URI scheme at the start of `reference`, lowercased.
fn scheme(reference: &str) -> Option<String> {
    let end = reference.find(':')?;
    let candidate = &reference[..end];
    let mut chars = candidate.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic() && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
        .then(|| candidate.to_ascii_lowercase())
}

impl Files {
    /// The source's target, which must be inside `confine`.
    fn source_in(&self, shared: &Shared, source: &Location, confine: &Confine) -> Result<(), RpcError> {
        if source.workspace_id != shared.workspace_id {
            return Err(denied("The source is in another workspace"));
        }
        let place = self.place(shared, source)?;
        let target = self.disk.resolve(&place.entry).map_err(|error| fs_error(&error, "The source"))?;
        if confine.allows(&target) { Ok(()) } else { Err(denied("The source is outside the scope")) }
    }

    /// `scope.open`: a project's roots, or one directory.
    pub fn scope_open(&self, shared: &Shared, connection: &Id, params: &ScopeOpen) -> Result<ScopeOpened, RpcError> {
        let mut locations = Vec::new();
        if let Some(project) = &params.project_id {
            let row = shared.state.get("project", project).ok_or_else(|| super::not_found("project"))?;
            let items: Vec<ProjectItem> =
                serde_json::from_value(row.value.get("items").cloned().unwrap_or_default()).unwrap_or_default();
            for item in items {
                locations.push(match item {
                    ProjectItem::Root { root_id } => {
                        Location { workspace_id: shared.workspace_id.clone(), root_id, segments: Vec::new() }
                    }
                    ProjectItem::File { mut file } => {
                        file.segments.pop();
                        file
                    }
                });
            }
        }
        if let Some(directory) = &params.directory {
            locations.push(directory.clone());
        }
        let mut roots = Vec::new();
        let mut canonical = Vec::new();
        for location in locations {
            let place = self.place(shared, &location)?;
            let path: PathBuf = self.disk.resolve(&place.entry).map_err(|error| fs_error(&error, "The directory"))?;
            if !path.is_dir() {
                return Err(RpcError::invalid_params("A scope root must be a directory"));
            }
            let case = self.disk.case_sensitive(&path).unwrap_or(true);
            roots.push((path, case));
            canonical.push(place.location);
        }
        let confine = Confine { roots };
        self.source_in(shared, &params.source, &confine)?;
        let scope_id = self.scopes.insert(connection, confine, &self.limits)?;
        let expires = u32::try_from(IDLE.as_millis()).expect("ten minutes fit");
        Ok(ScopeOpened { scope_id, roots: canonical, expires_in_ms: expires })
    }

    /// `scope.resolve`: a reference in `source` to a workspace file, an
    /// external URL or a fragment. It never fetches.
    pub fn scope_resolve(&self, shared: &Shared, connection: &Id, params: &ScopeResolve) -> Result<Resolved, RpcError> {
        let confine = self.scopes.confine(connection, &params.scope_id)?;
        self.source_in(shared, &params.source, &confine)?;
        let reference = params.reference.as_str();
        let (path, fragment) = match reference.split_once('#') {
            Some((path, fragment)) => (path, Some(decode_segment(fragment).unwrap_or_else(|_| fragment.to_string()))),
            None => (reference, None),
        };
        if path.is_empty() {
            return Ok(match fragment {
                Some(fragment) if !reference.is_empty() => Resolved::Fragment { fragment },
                _ => Resolved::Workspace { file: self.place(shared, &params.source)?.location, fragment: None },
            });
        }
        if let Some(scheme) = scheme(path) {
            return match scheme.as_str() {
                "http" | "https" => Ok(Resolved::External { url: reference.to_string() }),
                _ => Err(unsupported(&format!("{scheme}: references are not supported"))),
            };
        }
        if path.starts_with("//") {
            return Err(unsupported("Network-path references are not supported"));
        }
        if path.contains('?') {
            return Err(unsupported("Query strings on workspace file references are not supported"));
        }
        if path.contains('\\') {
            return Err(RpcError::invalid_params("The reference contains a backslash"));
        }
        // Relative to the source's directory; root-absolute paths start at
        // the source's root, as a document root.
        let mut segments: Vec<Name> = if path.starts_with('/') {
            Vec::new()
        } else {
            params.source.segments[..params.source.segments.len().saturating_sub(1)].to_vec()
        };
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if segments.pop().is_none() {
                        return Err(denied("The reference escapes its root"));
                    }
                }
                part => {
                    let name = Name::utf8(decode_segment(part)?);
                    names::join(std::path::Path::new(""), std::slice::from_ref(&name))
                        .map_err(RpcError::invalid_params)?;
                    segments.push(name);
                }
            }
        }
        if segments.is_empty() || path.ends_with('/') {
            return Err(RpcError::invalid_params("The reference names a directory"));
        }
        let location = Location { segments, ..params.source.clone() };
        let place = self.place(shared, &location)?;
        let target = self.disk.resolve(&place.entry).map_err(|error| fs_error(&error, "The reference"))?;
        if !confine.allows(&target) {
            return Err(denied("The reference leads outside the scope"));
        }
        let fragment = fragment.filter(|fragment| !fragment.is_empty());
        Ok(Resolved::Workspace { file: place.location, fragment })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_decode_once_and_refuse_what_could_escape() {
        assert_eq!(decode_segment("my%20file.md").unwrap(), "my file.md");
        assert_eq!(decode_segment("%2541").unwrap(), "%41", "decoded once");
        for bad in ["a%2Fb", "a%5cb", "a%00", "%zz", "%e9", "%4"] {
            assert!(decode_segment(bad).is_err(), "{bad}");
        }
        assert_eq!(scheme("https://x"), Some("https".into()));
        assert_eq!(scheme("Mailto:me"), Some("mailto".into()));
        assert_eq!(scheme("images/a:b.png"), None);
        assert_eq!(scheme("1x:y"), None);
    }
}
