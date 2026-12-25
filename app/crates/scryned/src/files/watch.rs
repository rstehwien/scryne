//! File watches. Each subscription polls its locations: a file's identity
//! and stamp, a directory's children. Watches are hints: a permission
//! failure is `unknown`, never `deleted`, and a directory too large to
//! follow, or a client too slow to take events, ends the subscription
//! with `event.resyncRequired`. A location whose entry the daemon renamed
//! is reported `renamed` with where it went, once its identity is found
//! there.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use scryne_protocol::events::{FileChange, FileChangeKind, FileEvent, ResyncRequired};
use scryne_protocol::rpc::ErrorKind;
use scryne_protocol::types::{Id, Location, U64};

use crate::names;
use crate::server::Shared;
use crate::state::{Outlet, event};

/// How often watched locations are looked at.
pub const POLL: Duration = Duration::from_millis(250);
/// A watched directory with more children than this overflows.
pub const CHILDREN: usize = 10_000;

/// What a location looked like.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
    File { id: String, length: u64, modified: Option<std::time::SystemTime>, changed: String },
    Directory { id: String, children: BTreeMap<OsString, String> },
    Absent,
    Unreadable,
    Overflow,
}

fn child_id(entry: &std::fs::DirEntry) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirEntryExt;
        format!("{:x}", entry.ino())
    }
    #[cfg(not(unix))]
    {
        let meta = entry.metadata().ok();
        let created = meta.as_ref().and_then(|meta| meta.created().ok());
        format!("{created:?}:{:?}", meta.map(|meta| meta.is_dir()))
    }
}

fn look(shared: &Shared, location: &Location) -> Seen {
    let Ok(place) = shared.files.place(shared, location) else { return Seen::Unreadable };
    let entry = place.entry;
    match std::fs::symlink_metadata(&entry) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Seen::Absent,
        Err(_) => return Seen::Unreadable,
        Ok(_) => {}
    }
    let Ok(id) = crate::platform::entry_id(&entry) else { return Seen::Unreadable };
    let meta = match std::fs::metadata(&entry) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Seen::Absent,
        Err(_) => return Seen::Unreadable,
    };
    if meta.is_dir() {
        let Ok(entries) = std::fs::read_dir(&entry) else { return Seen::Unreadable };
        let mut children = BTreeMap::new();
        for child in entries {
            let Ok(child) = child else { return Seen::Unreadable };
            if children.len() == CHILDREN {
                return Seen::Overflow;
            }
            children.insert(child.file_name(), child_id(&child));
        }
        return Seen::Directory { id, children };
    }
    // Opening the target gives its change time and file identity.
    let stamp = std::fs::File::open(&entry).and_then(|file| crate::platform::stamp(&file));
    match stamp {
        Ok(stamp) => Seen::File {
            id,
            length: stamp.length,
            modified: meta.modified().ok(),
            changed: format!("{}:{}:{}", stamp.modified, stamp.changed, stamp.native_id),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Seen::Absent,
        Err(_) => Seen::Unreadable,
    }
}

fn change(location: &Location, kind: FileChangeKind, native_id: Option<String>) -> FileChange {
    FileChange { location: location.clone(), kind, to: None, native_id }
}

fn child(location: &Location, name: &OsString) -> Location {
    let mut child = location.clone();
    child.segments.push(names::name(name));
    child
}

/// The identity of what a location held.
fn identity(seen: &Seen) -> Option<&str> {
    match seen {
        Seen::File { id, .. } | Seen::Directory { id, .. } => Some(id),
        _ => None,
    }
}

/// Where the entry with identity `id` that `location` named went, when the
/// daemon renamed it or a folder holding it: the same identity found at the
/// renamed path, as a location under the same root where it can be.
fn follow(shared: &Shared, location: &Location, id: &str) -> Option<Location> {
    let moves = shared.files.watches.moves.recent();
    if moves.is_empty() {
        return None;
    }
    let entry = shared.files.place(shared, location).ok()?.entry;
    moves.iter().rev().find_map(|record| {
        let rest = entry.strip_prefix(&record.from).ok()?;
        let moved = if rest.as_os_str().is_empty() { record.to.clone() } else { record.to.join(rest) };
        // A copy across filesystems has a new identity; it is found by name.
        let found = crate::platform::entry_id(&moved).ok()?;
        if !record.copied && found != id {
            return None;
        }
        let root = shared.workspace.root_path(&location.root_id);
        match root.as_deref().and_then(|root| moved.strip_prefix(root).ok()) {
            Some(rest) => {
                let segments = rest.components().map(|part| names::name(part.as_os_str())).collect();
                Some(Location { segments, ..location.clone() })
            }
            None => super::Files::location_of(shared, &moved),
        }
    })
}

/// The changes from `before` to `now` at `location`; `followed` is where a
/// renamed entry went.
fn diff(location: &Location, before: &Seen, now: &Seen, followed: Option<Location>) -> Vec<FileChange> {
    use FileChangeKind as K;
    match (before, now) {
        _ if before == now => Vec::new(),
        (Seen::File { id: a, .. }, Seen::File { id: b, .. }) if a == b => {
            vec![change(location, K::Changed, Some(b.clone()))]
        }
        (Seen::Directory { id: a, children: old }, Seen::Directory { id: b, children: new }) if a == b => {
            let mut changes = Vec::new();
            let removed: Vec<(&OsString, &String)> = old.iter().filter(|(name, _)| !new.contains_key(*name)).collect();
            let added: Vec<(&OsString, &String)> = new.iter().filter(|(name, _)| !old.contains_key(*name)).collect();
            let mut renamed_to = Vec::new();
            for (name, id) in &removed {
                match added.iter().find(|(_, other)| other == id) {
                    Some((to, _)) => {
                        renamed_to.push(*to);
                        let mut renamed = change(&child(location, name), K::ChildRenamed, Some((*id).clone()));
                        renamed.to = Some(child(location, to));
                        changes.push(renamed);
                    }
                    None => changes.push(change(&child(location, name), K::ChildRemoved, Some((*id).clone()))),
                }
            }
            for (name, id) in added {
                if !renamed_to.contains(&name) {
                    changes.push(change(&child(location, name), K::ChildAdded, Some(id.clone())));
                }
            }
            changes
        }
        (_, Seen::File { id, .. } | Seen::Directory { id, .. }) => {
            vec![change(location, K::Replaced, Some(id.clone()))]
        }
        (_, Seen::Absent) => match followed {
            Some(to) => {
                let mut renamed = change(location, K::Renamed, identity(before).map(str::to_string));
                renamed.to = Some(to);
                vec![renamed]
            }
            None => vec![change(location, K::Deleted, None)],
        },
        (_, Seen::Unreadable) => vec![change(location, K::Unknown, None)],
        (_, Seen::Overflow) => Vec::new(),
    }
}

struct Watch {
    connection: Id,
    task: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
pub struct Watches {
    table: Mutex<HashMap<Id, Watch>>,
    /// Renames the daemon made, for following.
    pub moves: super::entries::Moves,
}

impl Watches {
    pub fn close(&self, connection: &Id, id: &Id) -> bool {
        let mut table = self.table.lock().expect("watches lock");
        if table.get(id).is_some_and(|watch| &watch.connection == connection) {
            table.remove(id).expect("found").task.abort();
            return true;
        }
        false
    }

    pub fn disconnect(&self, connection: &Id) {
        self.table.lock().expect("watches lock").retain(|_, watch| {
            let mine = &watch.connection == connection;
            if mine {
                watch.task.abort();
            }
            !mine
        });
    }
}

/// `file.watch`: looks at every location now, then polls them.
pub async fn watch(
    shared: &Arc<Shared>,
    connection: &Id,
    outlet: Outlet,
    locations: Vec<Location>,
) -> Result<Id, scryne_protocol::rpc::RpcError> {
    for location in &locations {
        shared.files.place(shared, location)?;
    }
    let subscription = shared.state.hold(connection)?;
    let first = {
        let (shared, locations) = (Arc::clone(shared), locations.clone());
        tokio::task::spawn_blocking(move || {
            locations.iter().map(|location| look(&shared, location)).collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default()
    };
    let task = {
        let (shared, subscription, connection) = (Arc::clone(shared), subscription.clone(), connection.clone());
        tokio::spawn(async move { poll(shared, subscription, connection, outlet, locations, first).await })
    };
    // A connection that closed while the first look ran has released what it
    // held already. One closing from here on waits for the table, then finds
    // the watch in it.
    let mut table = shared.files.watches.table.lock().expect("watches lock");
    if !shared.registered(connection) {
        drop(table);
        task.abort();
        shared.state.release_held(connection, &subscription);
        return Err(scryne_protocol::rpc::RpcError::app(ErrorKind::NotFound, "The connection closed"));
    }
    table.insert(subscription.clone(), Watch { connection: connection.clone(), task });
    Ok(subscription)
}

async fn poll(
    shared: Arc<Shared>,
    subscription: Id,
    connection: Id,
    outlet: Outlet,
    locations: Vec<Location>,
    mut seen: Vec<Seen>,
) {
    let mut sequence = 0u64;
    let stop = |reason: &str| {
        let resync = ResyncRequired { subscription_id: subscription.clone(), reason: reason.into() };
        outlet.force(event("event.resyncRequired", &resync));
        shared.state.release_held(&connection, &subscription);
        shared.files.watches.table.lock().expect("watches lock").remove(&subscription);
    };
    loop {
        tokio::time::sleep(POLL).await;
        let now = {
            let (shared, locations) = (Arc::clone(&shared), locations.clone());
            match tokio::task::spawn_blocking(move || {
                locations.iter().map(|location| look(&shared, location)).collect::<Vec<_>>()
            })
            .await
            {
                Ok(now) => now,
                Err(_) => return,
            }
        };
        if now.contains(&Seen::Overflow) {
            return stop("overflow");
        }
        // Entries gone since the last look, which a rename may explain.
        let gone: Vec<(usize, Location, String)> = seen
            .iter()
            .zip(&now)
            .enumerate()
            .filter(|(_, (_, now))| **now == Seen::Absent)
            .filter_map(|(at, (before, _))| Some((at, locations[at].clone(), identity(before)?.to_string())))
            .collect();
        let mut followed: Vec<Option<Location>> = vec![None; locations.len()];
        if !gone.is_empty() {
            let shared = Arc::clone(&shared);
            let found = tokio::task::spawn_blocking(move || {
                gone.into_iter().map(|(at, location, id)| (at, follow(&shared, &location, &id))).collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            for (at, to) in found {
                followed[at] = to;
            }
        }
        let changes: Vec<FileChange> = locations
            .iter()
            .zip(seen.iter().zip(&now))
            .zip(followed)
            .flat_map(|((location, (before, now)), followed)| diff(location, before, now, followed))
            .collect();
        seen = now;
        if changes.is_empty() {
            continue;
        }
        sequence += 1;
        let file = FileEvent { subscription_id: subscription.clone(), sequence: U64(sequence), changes };
        if !outlet.offer(event("event.file", &file)) {
            return stop("overflow");
        }
    }
}

#[cfg(test)]
mod tests {
    use scryne_protocol::types::Name;

    use super::*;

    fn location() -> Location {
        Location {
            workspace_id: Id::new("w").unwrap(),
            root_id: Id::new("r").unwrap(),
            segments: vec![Name::utf8("d")],
        }
    }

    fn file(id: &str, length: u64) -> Seen {
        Seen::File { id: id.into(), length, modified: None, changed: length.to_string() }
    }

    fn kinds(changes: &[FileChange]) -> Vec<FileChangeKind> {
        changes.iter().map(|change| change.kind).collect()
    }

    #[test]
    fn changes_between_looks() {
        use FileChangeKind as K;
        let at = location();
        assert_eq!(kinds(&diff(&at, &file("1", 1), &file("1", 2), None)), [K::Changed]);
        assert_eq!(kinds(&diff(&at, &file("1", 1), &file("2", 1), None)), [K::Replaced], "equal bytes, a new file");
        assert_eq!(kinds(&diff(&at, &file("1", 1), &Seen::Absent, None)), [K::Deleted]);
        assert_eq!(kinds(&diff(&at, &file("1", 1), &Seen::Unreadable, None)), [K::Unknown], "never deleted");
        let dir = |children: &[(&str, &str)]| Seen::Directory {
            id: "d".into(),
            children: children.iter().map(|(name, id)| (OsString::from(name), (*id).to_string())).collect(),
        };
        let changes = diff(&at, &dir(&[("a", "1"), ("b", "2")]), &dir(&[("c", "1"), ("d", "3")]), None);
        assert_eq!(kinds(&changes), [K::ChildRenamed, K::ChildRemoved, K::ChildAdded]);
        assert_eq!(changes[0].to.as_ref().unwrap().segments.last().unwrap(), &Name::utf8("c"));
        let mut moved = location();
        moved.segments = vec![Name::utf8("e")];
        let renamed = diff(&at, &file("1", 1), &Seen::Absent, Some(moved.clone()));
        assert_eq!((kinds(&renamed), renamed[0].to.as_ref()), (vec![K::Renamed], Some(&moved)));
        assert_eq!(renamed[0].native_id.as_deref(), Some("1"), "the identity that moved");
    }
}
