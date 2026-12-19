//! The preview cache: what a preview made, kept on the daemon's disk under
//! `state/previews/<workspace>/`, one file per entry, keyed by the file's
//! content (its SHA-256, which its revision binds) and the requested size.
//! The cache holds at most its budget, 256 MiB per workspace; storing past
//! it evicts the least recently used entries first. Each entry's
//! modification time records its last use, so the order survives a
//! restart.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use scryne_protocol::methods::PreviewDetails;
use scryne_protocol::types::Digest;

/// A workspace's cache budget, in bytes.
pub const BUDGET: u64 = 256 * 1024 * 1024;

/// The extension of an entry's file.
const EXTENSION: &str = "preview";

/// The layout of an entry; another layout is a different key.
const LAYOUT: &str = "1";

/// What one preview is kept under: the content and the requested size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub content: Digest,
    pub width: u32,
    pub height: u32,
}

impl Key {
    /// The entry's file name.
    fn name(&self) -> String {
        let basis = format!("{LAYOUT}|{}|{}x{}", self.content.hex(), self.width, self.height);
        format!("{}.{EXTENSION}", Digest::of(basis.as_bytes()).hex())
    }
}

/// A kept preview: its details, and its PNG image when it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cached {
    pub details: PreviewDetails,
    pub image: Option<Vec<u8>>,
}

impl Cached {
    /// The entry's bytes: the details as one line of JSON, then the image.
    fn encode(&self) -> Vec<u8> {
        let mut bytes = serde_json::to_vec(&self.details).expect("details serialize");
        bytes.push(b'\n');
        bytes.extend_from_slice(self.image.as_deref().unwrap_or_default());
        bytes
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let split = bytes.iter().position(|&byte| byte == b'\n')?;
        let details = serde_json::from_slice(&bytes[..split]).ok()?;
        let image = &bytes[split + 1..];
        Some(Self { details, image: (!image.is_empty()).then(|| image.to_vec()) })
    }
}

/// One entry: its size on disk and its last use.
struct Entry {
    size: u64,
    used: u64,
}

#[derive(Default)]
struct Index {
    entries: HashMap<String, Entry>,
    total: u64,
    clock: u64,
}

impl Index {
    fn touch(&mut self, name: &str) {
        self.clock += 1;
        if let Some(entry) = self.entries.get_mut(name) {
            entry.used = self.clock;
        }
    }

    fn remove(&mut self, dir: &Path, name: &str) {
        if let Some(entry) = self.entries.remove(name) {
            self.total -= entry.size;
        }
        let _ = fs::remove_file(dir.join(name));
    }
}

/// A workspace's preview cache.
pub struct Cache {
    dir: PathBuf,
    budget: u64,
    /// Read from the folder on first use.
    index: Mutex<Option<Index>>,
}

/// A file's size in bytes, as `u64`.
fn length(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).expect("usize fits u64")
}

impl Cache {
    /// The cache in `dir`, holding at most `budget` bytes. Nothing is read
    /// or made until it is used.
    pub fn new(dir: PathBuf, budget: u64) -> Self {
        Self { dir, budget, index: Mutex::new(None) }
    }

    /// The folder's entries, oldest use first; files left by an interrupted
    /// store are removed.
    fn load(&self) -> Index {
        let mut found = Vec::new();
        for entry in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(metadata) = entry.metadata() else { continue };
            if !metadata.is_file() {
                continue;
            }
            if !name.ends_with(&format!(".{EXTENSION}")) {
                let _ = fs::remove_file(entry.path());
                continue;
            }
            found.push((metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH), name, metadata.len()));
        }
        found.sort();
        let mut index = Index::default();
        for (_, name, size) in found {
            index.clock += 1;
            index.total += size;
            index.entries.insert(name, Entry { size, used: index.clock });
        }
        index
    }

    fn with_index<T>(&self, work: impl FnOnce(&mut Index) -> T) -> T {
        let mut index = self.index.lock().expect("preview cache lock");
        work(index.get_or_insert_with(|| self.load()))
    }

    /// The preview kept under `key`, now the most recently used.
    pub fn get(&self, key: &Key) -> Option<Cached> {
        let name = key.name();
        self.with_index(|index| {
            index.entries.get(&name)?;
            let path = self.dir.join(&name);
            let Some(cached) = fs::read(&path).ok().and_then(|bytes| Cached::decode(&bytes)) else {
                index.remove(&self.dir, &name);
                return None;
            };
            index.touch(&name);
            // The last use, for the order after a restart.
            let _ = fs::File::options().write(true).open(&path).and_then(|file| file.set_modified(SystemTime::now()));
            Some(cached)
        })
    }

    /// Keeps `cached` under `key`, then evicts the least recently used
    /// entries until the cache is within its budget. An entry larger than
    /// the whole budget is not kept.
    pub fn put(&self, key: &Key, cached: &Cached) -> io::Result<()> {
        let bytes = cached.encode();
        let size = length(&bytes);
        if size > self.budget {
            return Ok(());
        }
        let name = key.name();
        self.with_index(|index| {
            crate::platform::private_dir(&self.dir)?;
            let staged = self.dir.join(format!("{name}.tmp"));
            let mut file = fs::File::create(&staged)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            if let Err(error) = fs::rename(&staged, self.dir.join(&name)) {
                let _ = fs::remove_file(&staged);
                return Err(error);
            }
            if let Some(old) = index.entries.insert(name.clone(), Entry { size, used: 0 }) {
                index.total -= old.size;
            }
            index.total += size;
            index.touch(&name);
            while index.total > self.budget {
                let oldest = index
                    .entries
                    .iter()
                    .filter(|(kept, _)| **kept != name)
                    .min_by_key(|(_, entry)| entry.used)
                    .map(|(kept, _)| kept.clone());
                let Some(oldest) = oldest else { break };
                index.remove(&self.dir, &oldest);
            }
            Ok(())
        })
    }

    /// Whether an entry is kept under `key`, without using it.
    pub fn holds(&self, key: &Key) -> bool {
        let name = key.name();
        self.with_index(|index| index.entries.contains_key(&name))
    }

    /// The bytes the cache holds.
    pub fn total(&self) -> u64 {
        self.with_index(|index| index.total)
    }
}
