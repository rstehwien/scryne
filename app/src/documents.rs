//! Open documents, owned by the app, not by panels.
//!
//! [`Documents`] maps an absolute path to one [`Document`] entity. A document
//! owns the editor buffer ([`EditorState`]: text, undo history, cursor), so a
//! file panel that is moved, closed, or rebuilt from a saved layout reattaches
//! to the same buffer instead of reloading the file.
//!
//! Saving is byte-exact: the editor works on LF text without a BOM, and the
//! document remembers the facts needed to write the original encoding back
//! (BOM, CRLF, final newline). An unedited buffer writes the bytes it was
//! last loaded from or saved as, so even mixed line endings round-trip
//! untouched.
//!
//! External changes are polled once a second ([`Documents::check_disk`] runs
//! the same check on demand): a clean buffer reloads silently, a dirty one keeps
//! the person's text and records a [`DiskConflict`] for the panel to show.
//! Saving re-checks the file first, so a change the poll has not seen yet
//! raises a conflict instead of being overwritten.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use anyhow::Context as _;
use gpui_kit::component::input::{EditorState, InputEvent, RopeExt as _};
use gpui_kit::*;

/// How often open documents are compared with the disk.
const POLL_INTERVAL: Duration = Duration::from_secs(1);

const BOM: &[u8] = b"\xEF\xBB\xBF";

pub fn init(cx: &mut App) {
    let documents = cx.new(|_| Documents::default());
    cx.set_global(GlobalDocuments(documents));
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(POLL_INTERVAL).await;
            let task = cx.update(Documents::check_disk);
            task.await;
        }
    })
    .detach();
}

struct GlobalDocuments(Entity<Documents>);
impl Global for GlobalDocuments {}

/// Every open document, keyed by absolute path.
#[derive(Default)]
pub struct Documents {
    docs: HashMap<PathBuf, Entity<Document>>,
}

/// Whether `path` is the `settings.jsonc` in force.
fn is_settings_file(path: &Path, cx: &App) -> bool {
    let Some(config) = cx.try_global::<crate::config::Config>() else {
        return false;
    };
    match (config.file().canonicalize(), path.canonicalize()) {
        (Ok(file), Ok(path)) => file == path,
        _ => false,
    }
}

impl Documents {
    pub fn global(cx: &App) -> Entity<Documents> {
        cx.global::<GlobalDocuments>().0.clone()
    }

    /// The open document for `path`, or load it. The editor buffer is created
    /// in `window` the first time, and reused by every later panel.
    pub fn open(path: impl AsRef<Path>, window: &mut Window, cx: &mut App) -> anyhow::Result<Entity<Document>> {
        let path = absolute(path.as_ref());
        let store = Self::global(cx);
        if let Some(doc) = store.read(cx).docs.get(&path) {
            return Ok(doc.clone());
        }
        let doc = Document::load(path.clone(), window, cx)?;
        if is_settings_file(&path, cx) {
            // Saving the settings from a panel reloads them. The subscription
            // ends with the document.
            window
                .subscribe(&doc, cx, |_, event: &DocumentEvent, window, cx| {
                    if let DocumentEvent::Saved = event {
                        crate::workspace::reload_settings(window, cx);
                    }
                })
                .detach();
        }
        store.update(cx, |store, cx| {
            store.docs.insert(path, doc.clone());
            cx.notify();
        });
        Ok(doc)
    }

    /// The open document for `path`, if any.
    pub fn get(&self, path: &Path) -> Option<Entity<Document>> {
        self.docs.get(&absolute(path)).cloned()
    }

    pub fn all(&self) -> impl Iterator<Item = &Entity<Document>> {
        self.docs.values()
    }

    /// Paths of the documents with unsaved edits, sorted (for a quit prompt).
    pub fn dirty_paths(&self, cx: &App) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self
            .docs
            .iter()
            .filter(|(_, doc)| doc.read(cx).is_dirty())
            .map(|(path, _)| path.clone())
            .collect();
        paths.sort();
        paths
    }

    /// Forget a document (its buffer and undo history). Panels that still hold
    /// it keep working; the next `open` loads the file again.
    pub fn close(&mut self, path: &Path, cx: &mut Context<Self>) -> Option<Entity<Document>> {
        let doc = self.docs.remove(&absolute(path));
        cx.notify();
        doc
    }

    /// Compare every open document with its file now. File I/O runs on the
    /// background executor; the returned task finishes once changes are applied.
    pub fn check_disk(cx: &mut App) -> Task<()> {
        let docs: Vec<(Entity<Document>, u64, PathBuf, DiskStamp)> = Self::global(cx)
            .read(cx)
            .docs
            .values()
            .map(|doc| {
                let d = doc.read(cx);
                (doc.clone(), d.disk_generation, d.path.clone(), d.disk.clone())
            })
            .collect();
        if docs.is_empty() {
            return Task::ready(());
        }
        let probes: Vec<(PathBuf, DiskStamp)> = docs.iter().map(|(_, _, p, s)| (p.clone(), s.clone())).collect();
        let probe = cx.background_spawn(async move {
            probes
                .into_iter()
                .map(|(path, stamp)| probe_disk(&path, &stamp))
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |cx| {
            let results = probe.await;
            for ((doc, generation, _, _), change) in docs.into_iter().zip(results) {
                let Some(change) = change else { continue };
                let window = cx.update(|cx| doc.read(cx).window);
                let applied = window.update(cx, |_, window, cx| {
                    doc.update(cx, |doc, cx| {
                        // A save or reload replaced the stamp while the probe
                        // ran: the probe compared against stale bytes (often
                        // Scryne's own write). Drop it; the next poll re-checks.
                        if doc.disk_generation == generation {
                            doc.apply_disk_change(change, window, cx);
                        }
                    })
                });
                if let Err(err) = applied {
                    eprintln!("documents: cannot apply disk change: {err:#}");
                }
            }
        })
    }
}

/// Make `path` absolute without resolving symlinks, so the key matches what
/// the explorer and the layout file use.
fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
    /// Mixed endings or lone `\r`: the text goes to the editor unchanged and
    /// new lines the person types are LF.
    Mixed,
}

/// Encoding facts recorded at load time, needed to write the file back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextFormat {
    pub bom: bool,
    pub line_ending: LineEnding,
    /// Whether the file ended with a newline when loaded. Informational: the
    /// buffer text keeps or omits it as the file did.
    pub final_newline: bool,
}

impl TextFormat {
    /// Decode file bytes into editor text (LF, no BOM) and the facts to undo that.
    pub fn decode(bytes: &[u8]) -> anyhow::Result<(String, TextFormat)> {
        let (bom, body) = match bytes.strip_prefix(BOM) {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        let text = std::str::from_utf8(body).context("not UTF-8 text")?;
        let crlf = text.matches("\r\n").count();
        let cr = text.matches('\r').count();
        let lf = text.matches('\n').count();
        let line_ending = if cr == 0 {
            LineEnding::Lf
        } else if crlf == cr && crlf == lf {
            LineEnding::Crlf
        } else {
            LineEnding::Mixed
        };
        let text = match line_ending {
            LineEnding::Crlf => text.replace("\r\n", "\n"),
            _ => text.to_string(),
        };
        let final_newline = text.ends_with('\n');
        Ok((
            text,
            TextFormat {
                bom,
                line_ending,
                final_newline,
            },
        ))
    }

    /// Encode editor text back into file bytes.
    pub fn encode(&self, text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() + text.len() / 32 + 3);
        if self.bom {
            out.extend_from_slice(BOM);
        }
        match self.line_ending {
            LineEnding::Crlf => {
                // Only lone `\n` gets a `\r`: the multi-line editor keeps the
                // `\r\n` of pasted text, which must not become `\r\r\n`.
                let mut prev = 0u8;
                for &byte in text.as_bytes() {
                    if byte == b'\n' && prev != b'\r' {
                        out.push(b'\r');
                    }
                    out.push(byte);
                    prev = byte;
                }
            }
            _ => out.extend_from_slice(text.as_bytes()),
        }
        out
    }

    /// Short labels for the panel status (`CRLF`, `BOM`, `No final newline`).
    pub fn labels(&self) -> Vec<&'static str> {
        let mut labels = Vec::new();
        match self.line_ending {
            LineEnding::Lf => {}
            LineEnding::Crlf => labels.push("CRLF"),
            LineEnding::Mixed => labels.push("Mixed EOL"),
        }
        if self.bom {
            labels.push("BOM");
        }
        if !self.final_newline {
            labels.push("No final newline");
        }
        labels
    }
}

/// What is known to be on disk: the last load, save, reload or polled change.
#[derive(Clone, Debug)]
struct DiskStamp {
    bytes: Arc<Vec<u8>>,
    modified: Option<SystemTime>,
    len: u64,
    /// The file did not exist (deleted or moved away). Any file that appears
    /// at the path is then a change, even an empty one.
    missing: bool,
}

impl DiskStamp {
    fn read(path: &Path) -> anyhow::Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        let meta = std::fs::metadata(path).ok();
        Ok(Self {
            len: bytes.len() as u64,
            modified: meta.and_then(|m| m.modified().ok()),
            bytes: Arc::new(bytes),
            missing: false,
        })
    }

    fn missing() -> Self {
        Self {
            bytes: Arc::new(Vec::new()),
            modified: None,
            len: 0,
            missing: true,
        }
    }
}

/// A change found on disk by [`probe_disk`].
#[derive(Debug)]
enum DiskChange {
    /// Same bytes, new timestamp (for example `touch`): only refresh the stamp.
    Touched(Option<SystemTime>),
    Modified(DiskStamp),
    Deleted,
}

/// Background half of the disk check: stat, and read only when the stamp moved.
fn probe_disk(path: &Path, known: &DiskStamp) -> Option<DiskChange> {
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return (!known.missing).then_some(DiskChange::Deleted);
        }
        Err(_) => return None,
    };
    let modified = meta.modified().ok();
    if !known.missing && modified == known.modified && meta.len() == known.len {
        return None;
    }
    let stamp = DiskStamp::read(path).ok()?;
    if known.missing {
        return Some(DiskChange::Modified(stamp));
    }
    if stamp.bytes == known.bytes {
        Some(DiskChange::Touched(stamp.modified))
    } else {
        Some(DiskChange::Modified(stamp))
    }
}

/// The file changed on disk while the buffer had unsaved edits (or before a
/// save could write it).
#[derive(Clone, Debug)]
pub struct DiskConflict {
    /// The newer disk text, decoded, or `None` if the file was deleted.
    pub disk_text: Option<String>,
    pub detected_at: Instant,
}

/// [`Document::save`] found a disk change the poll had not reported yet and
/// raised a [`DiskConflict`] instead of overwriting it. Nothing was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveConflict;

impl std::fmt::Display for SaveConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not saved: the file changed on disk since it was last read")
    }
}

impl std::error::Error for SaveConflict {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentEvent {
    /// The buffer text changed (typing, undo, paste...).
    Edited,
    /// Unsaved state flipped (an edit, an undo back to the saved text, a save).
    DirtyChanged,
    /// The buffer was replaced with newer text from disk.
    Reloaded,
    Saved,
    /// A disk change arrived while dirty, or the conflict was resolved.
    ConflictChanged,
}

/// One file's buffer and what is known about its file on disk.
pub struct Document {
    path: PathBuf,
    editor: Entity<EditorState>,
    /// Window that owns `editor`; reloads from disk run in it.
    window: AnyWindowHandle,
    format: TextFormat,
    /// Editor-form (decoded) text of the last load, save or reload.
    saved_text: String,
    /// File bytes `saved_text` came from (or was written as). An unedited
    /// buffer saves exactly these; `disk` may differ after a conflict or a
    /// deletion.
    saved_bytes: Arc<Vec<u8>>,
    /// Latest known disk state, compared by the poll and by `save`.
    disk: DiskStamp,
    /// Bumped whenever `disk` is replaced, so a poll that started earlier
    /// does not apply a result computed against the old stamp.
    disk_generation: u64,
    dirty: bool,
    conflict: Option<DiskConflict>,
    deleted: bool,
    /// Bumped on every buffer change; lets views skip redundant work.
    revision: u64,
    load_time: Duration,
    _subscription: Subscription,
}

impl EventEmitter<DocumentEvent> for Document {}

impl Document {
    fn load(path: PathBuf, window: &mut Window, cx: &mut App) -> anyhow::Result<Entity<Document>> {
        let started = Instant::now();
        let disk = DiskStamp::read(&path)?;
        let (text, format) = TextFormat::decode(&disk.bytes).with_context(|| format!("open {}", path.display()))?;
        let language = language_for(&path);
        let soft_wrap = language == "markdown" || language == "text";
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language)
                .line_number(true)
                .soft_wrap(soft_wrap)
                .default_value(text.clone())
        });
        let window_handle = window.window_handle();
        let doc = cx.new(|cx| {
            let subscription = cx.subscribe(&editor, |doc: &mut Document, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    doc.buffer_changed(cx);
                }
            });
            Document {
                path,
                editor,
                window: window_handle,
                format,
                saved_text: text,
                saved_bytes: disk.bytes.clone(),
                disk,
                disk_generation: 0,
                dirty: false,
                conflict: None,
                deleted: false,
                revision: 0,
                load_time: started.elapsed(),
                _subscription: subscription,
            }
        });
        Ok(doc)
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    /// The editor buffer. Panels render it with `Editor::new(&doc.editor())`.
    pub fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    /// Current buffer text (editor form: LF line endings, no BOM).
    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_string()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn format(&self) -> TextFormat {
        self.format
    }

    pub fn conflict(&self) -> Option<&DiskConflict> {
        self.conflict.as_ref()
    }

    /// The file was deleted (or moved away) on disk.
    pub fn is_deleted(&self) -> bool {
        self.deleted
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Time spent reading, decoding and building the editor state.
    pub fn load_time(&self) -> Duration {
        self.load_time
    }

    /// Highlighter language name chosen from the extension.
    pub fn language(&self) -> &'static str {
        language_for(&self.path)
    }

    pub fn is_markdown(&self) -> bool {
        self.language() == "markdown"
    }

    /// The bytes `save` would write now.
    pub fn encoded(&self, cx: &App) -> Vec<u8> {
        let editor = self.editor.read(cx);
        if *editor.text() == self.saved_text.as_str() {
            // Unedited: write back exactly what was loaded or last saved,
            // never the latest disk bytes (those may be a deletion or a
            // conflicting external version).
            return self.saved_bytes.as_ref().clone();
        }
        self.format.encode(&editor.text().to_string())
    }

    /// Write the buffer to disk, preserving BOM, line endings and the
    /// presence or absence of a final newline.
    ///
    /// The file is checked first. A change the poll has not reported yet
    /// raises a conflict and returns [`SaveConflict`] without writing. A
    /// conflict that is already shown (or a known deletion) is overwritten:
    /// the person chose their buffer by saving.
    pub fn save(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        match probe_disk(&self.path, &self.disk) {
            None | Some(DiskChange::Touched(_)) => {}
            Some(DiskChange::Deleted) => {
                self.mark_deleted(true, cx);
                return Err(SaveConflict.into());
            }
            Some(DiskChange::Modified(stamp)) => {
                // Someone else already wrote what we would write: no conflict.
                if *stamp.bytes != self.encoded(cx) {
                    self.raise_conflict(stamp, cx);
                    return Err(SaveConflict.into());
                }
            }
        }
        self.write(cx)
    }

    /// Write the buffer without checking the disk first, overwriting whatever
    /// is there (the conflict banner's explicit choice).
    pub fn force_save(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        self.write(cx)
    }

    fn write(&mut self, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let bytes = Arc::new(self.encoded(cx));
        std::fs::write(&self.path, bytes.as_slice()).with_context(|| format!("write {}", self.path.display()))?;
        let modified = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
        self.saved_text = self.text(cx);
        self.saved_bytes = bytes.clone();
        self.set_disk(DiskStamp {
            len: bytes.len() as u64,
            modified,
            bytes,
            missing: false,
        });
        self.deleted = false;
        let had_conflict = self.conflict.take().is_some();
        self.set_dirty(false, cx);
        if had_conflict {
            cx.emit(DocumentEvent::ConflictChanged);
        }
        cx.emit(DocumentEvent::Saved);
        Ok(())
    }

    /// Resolve a conflict by taking the disk version (unsaved edits are lost,
    /// but stay reachable with undo).
    pub fn reload_from_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) -> anyhow::Result<()> {
        let disk = DiskStamp::read(&self.path)?;
        let (text, format) = TextFormat::decode(&disk.bytes)?;
        self.format = format;
        self.saved_bytes = disk.bytes.clone();
        self.set_disk(disk);
        self.deleted = false;
        self.replace_buffer(text, window, cx);
        if self.conflict.take().is_some() {
            cx.emit(DocumentEvent::ConflictChanged);
        }
        Ok(())
    }

    /// Resolve a conflict by keeping the buffer; the next save overwrites disk.
    pub fn dismiss_conflict(&mut self, cx: &mut Context<Self>) {
        if self.conflict.take().is_some() {
            cx.emit(DocumentEvent::ConflictChanged);
            cx.notify();
        }
    }

    fn buffer_changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        let dirty = *self.editor.read(cx).text() != self.saved_text.as_str();
        self.set_dirty(dirty, cx);
        cx.emit(DocumentEvent::Edited);
        cx.notify();
    }

    fn set_dirty(&mut self, dirty: bool, cx: &mut Context<Self>) {
        if self.dirty != dirty {
            self.dirty = dirty;
            cx.emit(DocumentEvent::DirtyChanged);
            cx.notify();
        }
    }

    fn set_disk(&mut self, stamp: DiskStamp) {
        self.disk = stamp;
        self.disk_generation += 1;
    }

    /// Replace the buffer with `text` as the new saved state, keeping the
    /// cursor near where it was and the undo history (so a reload can be undone).
    fn replace_buffer(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.saved_text = text.clone();
        self.editor.update(cx, |editor, cx| {
            let cursor = editor.cursor_position();
            let scroll = editor.scroll_offset();
            editor.replace_all(text, window, cx);
            // Not set_cursor_position: that also focuses the editor.
            let offset = editor.text().position_to_offset(&cursor);
            editor.set_selected_range(offset..offset, cx);
            editor.set_scroll_offset(scroll, cx);
        });
        self.revision += 1;
        let dirty = *self.editor.read(cx).text() != self.saved_text.as_str();
        self.set_dirty(dirty, cx);
        cx.emit(DocumentEvent::Reloaded);
        cx.notify();
    }

    /// The file is gone. Raise the "deleted" conflict when there is something
    /// to lose (or always, for a save that found the deletion).
    fn mark_deleted(&mut self, always_conflict: bool, cx: &mut Context<Self>) {
        if self.deleted {
            return;
        }
        self.deleted = true;
        self.set_disk(DiskStamp::missing());
        if always_conflict || self.dirty || !self.saved_text.is_empty() {
            self.conflict = Some(DiskConflict {
                disk_text: None,
                detected_at: Instant::now(),
            });
            cx.emit(DocumentEvent::ConflictChanged);
        }
        cx.notify();
    }

    /// Record `stamp` as the disk state and show it as a conflict, keeping
    /// the buffer and its saved state.
    fn raise_conflict(&mut self, stamp: DiskStamp, cx: &mut Context<Self>) {
        let disk_text = match TextFormat::decode(&stamp.bytes) {
            Ok((text, _)) => text,
            Err(_) => String::from_utf8_lossy(&stamp.bytes).into_owned(),
        };
        self.set_disk(stamp);
        self.deleted = false;
        self.conflict = Some(DiskConflict {
            disk_text: Some(disk_text),
            detected_at: Instant::now(),
        });
        cx.emit(DocumentEvent::ConflictChanged);
        cx.notify();
    }

    fn apply_disk_change(&mut self, change: DiskChange, window: &mut Window, cx: &mut Context<Self>) {
        match change {
            DiskChange::Touched(modified) => self.disk.modified = modified,
            DiskChange::Deleted => self.mark_deleted(false, cx),
            DiskChange::Modified(stamp) => match TextFormat::decode(&stamp.bytes) {
                Ok((text, format)) if !self.dirty => {
                    self.format = format;
                    self.saved_bytes = stamp.bytes.clone();
                    self.set_disk(stamp);
                    self.deleted = false;
                    self.replace_buffer(text, window, cx);
                    if self.conflict.take().is_some() {
                        cx.emit(DocumentEvent::ConflictChanged);
                    }
                }
                // Keep the person's buffer; the panel offers reload / keep.
                Ok(_) => self.raise_conflict(stamp, cx),
                Err(err) => {
                    // Not reloadable, but a later save must not overwrite it
                    // unannounced either.
                    eprintln!(
                        "documents: {} changed on disk but cannot be decoded: {err:#}",
                        self.path.display()
                    );
                    self.raise_conflict(stamp, cx);
                }
            },
        }
    }
}

/// Highlighter language for a path, limited to the grammars this build enables.
pub fn language_for(path: &Path) -> &'static str {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "md" | "markdown" | "mdx" => "markdown",
        "rs" => "rust",
        "toml" => "toml",
        "sh" | "bash" | "zsh" => "bash",
        "diff" | "patch" => "diff",
        "json" | "jsonc" => "json",
        "java" => "java",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "py" | "pyi" => "python",
        "yaml" | "yml" => "yaml",
        "go" => "go",
        "html" | "htm" => "html",
        "css" | "scss" => "css",
        "kt" | "kts" => "kotlin",
        _ if matches!(name.as_str(), ".bashrc" | ".profile" | ".zshrc" | "cargo.lock") => {
            if name == "cargo.lock" {
                "toml"
            } else {
                "bash"
            }
        }
        _ => "text",
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the gpui_kit glob brings GPUI's own `test` attribute.
    use std::path::Path;

    use super::{DiskChange, DiskStamp, LineEnding, TextFormat, language_for, probe_disk};

    #[test]
    fn languages_follow_the_extension() {
        let cases = [
            ("Main.java", "java"),
            ("app.ts", "typescript"),
            ("app.mts", "typescript"),
            ("view.tsx", "tsx"),
            ("app.js", "javascript"),
            ("app.mjs", "javascript"),
            ("view.jsx", "javascript"),
            ("tool.py", "python"),
            ("ci.yml", "yaml"),
            ("compose.yaml", "yaml"),
            ("main.go", "go"),
            ("index.html", "html"),
            ("page.htm", "html"),
            ("site.css", "css"),
            ("Build.kt", "kotlin"),
            ("build.gradle.kts", "kotlin"),
            ("lib.rs", "rust"),
            ("README.md", "markdown"),
            ("Cargo.lock", "toml"),
            ("settings.jsonc", "json"),
            ("theme.scss", "css"),
            ("notes.txt", "text"),
        ];
        let grammars = gpui_kit::component::highlighter::LanguageRegistry::singleton();
        for (name, language) in cases {
            assert_eq!(language_for(Path::new(name)), language, "{name}");
            // Every name but plain text has its grammar compiled in.
            assert!(language == "text" || grammars.language(language).is_some(), "{language} grammar");
        }
    }

    fn round_trip(bytes: &[u8]) -> Vec<u8> {
        let (text, format) = TextFormat::decode(bytes).unwrap();
        format.encode(&text)
    }

    #[test]
    fn encodings_round_trip() {
        for case in [
            &b"a\nb\n"[..],
            b"a\r\nb\r\nc",
            b"\xEF\xBB\xBFbom\r\nfile\r\n",
            b"no newline",
            b"",
            b"\r\n",
        ] {
            assert_eq!(round_trip(case), case, "{:?}", String::from_utf8_lossy(case));
        }
    }

    #[test]
    fn crlf_is_normalized_for_the_editor() {
        let (text, format) = TextFormat::decode(b"a\r\nb").unwrap();
        assert_eq!(text, "a\nb");
        assert_eq!(format.line_ending, LineEnding::Crlf);
        assert!(!format.final_newline);
        assert_eq!(format.encode("a\nb\nc"), b"a\r\nb\r\nc");
    }

    #[test]
    fn crlf_paste_is_not_doubled() {
        // The multi-line editor keeps `\r\n` from pasted text.
        let (_, format) = TextFormat::decode(b"a\r\nb\r\n").unwrap();
        assert_eq!(format.encode("a\npasted\r\nline\r\nb\n"), b"a\r\npasted\r\nline\r\nb\r\n");
        assert_eq!(format.encode("\r\n\n"), b"\r\n\r\n");
    }

    #[test]
    fn recreated_empty_file_is_a_change() {
        let dir = std::env::temp_dir().join(format!("scryne-documents-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gone.txt");
        std::fs::write(&path, b"content\n").unwrap();
        let loaded = DiskStamp::read(&path).unwrap();
        assert!(probe_disk(&path, &loaded).is_none());

        std::fs::remove_file(&path).unwrap();
        assert!(matches!(probe_disk(&path, &loaded), Some(DiskChange::Deleted)));
        // Already known to be missing: no repeated Deleted, no reads.
        let missing = DiskStamp::missing();
        assert!(probe_disk(&path, &missing).is_none());

        // An empty file appearing is a change, not a `Touched` of "nothing".
        std::fs::write(&path, b"").unwrap();
        match probe_disk(&path, &missing) {
            Some(DiskChange::Modified(stamp)) => assert!(stamp.bytes.is_empty() && !stamp.missing),
            other => panic!("expected Modified, got {other:?}"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mixed_endings_are_left_alone() {
        let (text, format) = TextFormat::decode(b"a\r\nb\nc\r").unwrap();
        assert_eq!(format.line_ending, LineEnding::Mixed);
        assert_eq!(text, "a\r\nb\nc\r");
    }
}
