//! File-system watching for the directories the explorer has listed.
//!
//! Each loaded directory is watched non-recursively (inotify on Linux), so a
//! 200-repository workspace costs one watch per directory the person opened,
//! not one per file. Events are reduced to "re-list these directories" (plus
//! rename pairs, so a renamed selection can follow its file) and "these
//! paths changed" (for Git status, which content edits also affect).

use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
};

use notify::{
    EventKind, RecommendedWatcher, RecursiveMode, Watcher as _,
    event::{AccessKind, AccessMode, ModifyKind, RenameMode},
};

pub struct DirWatcher {
    watcher: RecommendedWatcher,
    watched: HashSet<PathBuf>,
}

impl DirWatcher {
    /// A watcher whose raw events arrive on the returned channel.
    pub fn new() -> notify::Result<(Self, async_channel::Receiver<notify::Event>)> {
        let (tx, rx) = async_channel::unbounded();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
            Ok(event) => {
                let _ = tx.try_send(event);
            }
            Err(err) => eprintln!("explorer: watch error: {err}"),
        })?;
        Ok((Self { watcher, watched: HashSet::new() }, rx))
    }

    /// Watch exactly `wanted`: each directory once, however many places
    /// list it.
    pub fn sync(&mut self, wanted: &HashSet<PathBuf>) {
        let stale: Vec<PathBuf> = self.watched.difference(wanted).cloned().collect();
        for dir in stale {
            self.unwatch(&dir);
        }
        for dir in wanted {
            self.watch(dir);
        }
    }

    fn watch(&mut self, dir: &Path) {
        if self.watched.contains(dir) {
            return;
        }
        match self.watcher.watch(dir, RecursiveMode::NonRecursive) {
            Ok(()) => {
                self.watched.insert(dir.to_path_buf());
            }
            Err(err) => eprintln!("explorer: cannot watch {}: {err}", dir.display()),
        }
    }

    fn unwatch(&mut self, dir: &Path) {
        if self.watched.remove(dir) {
            // Fails harmlessly when the directory is already gone.
            let _ = self.watcher.unwatch(dir);
        }
    }

    pub fn watched_count(&self) -> usize {
        self.watched.len()
    }
}

/// What a batch of events asks the explorer to do.
#[derive(Debug, Default)]
pub struct Changes {
    /// Directories whose listing may have changed.
    pub dirs: BTreeSet<PathBuf>,
    /// `(from, to)` pairs from rename events that carried both paths.
    pub renames: Vec<(PathBuf, PathBuf)>,
    /// Paths created, removed, renamed, or written (not merely opened or
    /// read, which `git status` itself does).
    pub paths: BTreeSet<PathBuf>,
    /// Events were lost (inotify queue overflow): everything may be stale.
    pub rescan: bool,
}

impl Changes {
    pub fn from_events(events: impl IntoIterator<Item = notify::Event>) -> Self {
        let mut changes = Self::default();
        for event in events {
            if event.need_rescan() {
                changes.rescan = true;
            }
            match event.kind {
                // Content edits do not change a listing, but may change Git status.
                EventKind::Access(AccessKind::Close(AccessMode::Write)) | EventKind::Modify(ModifyKind::Data(_)) => {
                    changes.paths.extend(event.paths);
                    continue;
                }
                // Opens, reads and metadata changes affect neither.
                EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_)) => continue,
                EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if event.paths.len() == 2 => {
                    changes.renames.push((event.paths[0].clone(), event.paths[1].clone()));
                }
                _ => {}
            }
            changes.paths.extend(event.paths.iter().cloned());
            for path in &event.paths {
                if let Some(parent) = path.parent() {
                    changes.dirs.insert(parent.to_path_buf());
                }
            }
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use notify::{
        Event, EventKind,
        event::{AccessKind, AccessMode, CreateKind, DataChange, Flag, ModifyKind},
    };

    use super::Changes;

    fn event(kind: EventKind, path: &str) -> Event {
        Event::new(kind).add_path(PathBuf::from(path))
    }

    #[test]
    fn content_edits_change_paths_but_not_listings() {
        let changes = Changes::from_events([
            event(EventKind::Modify(ModifyKind::Data(DataChange::Any)), "/r/a.txt"),
            event(EventKind::Access(AccessKind::Close(AccessMode::Write)), "/r/b.txt"),
            event(EventKind::Access(AccessKind::Open(AccessMode::Any)), "/r/c.txt"),
            event(EventKind::Create(CreateKind::File), "/r/d/e.txt"),
        ]);
        let paths: Vec<_> = changes.paths.iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(paths, ["/r/a.txt", "/r/b.txt", "/r/d/e.txt"]);
        assert_eq!(changes.dirs.into_iter().collect::<Vec<_>>(), [PathBuf::from("/r/d")]);
        assert!(!changes.rescan);
    }

    #[test]
    fn overflow_asks_for_a_rescan() {
        let changes = Changes::from_events([Event::new(EventKind::Other).set_flag(Flag::Rescan)]);
        assert!(changes.rescan && changes.dirs.is_empty());
    }
}
