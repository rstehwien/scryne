//! Documents: one per file per workspace, whichever views show it. A
//! document holds the file's bytes as last read or saved with their
//! revision (the base), the shared edit [`Buffer`] that Source and Preview
//! both change, a local generation that every published change bumps, its
//! state (Following file or Editing draft), the server's text when it moved
//! under a draft, a save in flight, and what renders it: the Preview
//! layout, highlighted Source and Diff lines, and pictures for its images
//! and diagrams, each stamped with what it was made from so a late result
//! never paints over newer text.
//!
//! The first change enters Editing draft; only a confirmed save of the
//! current generation returns to Following file, and undoing back to the
//! base does not. While editing, a read of the server's text becomes a
//! candidate for review, never the buffer.
//!
//! Presentation (Source, Preview, Diff) and tab lifetime (Temporary, Kept)
//! belong to views, not here. Following file refreshes follow [`Refresh`]:
//! a quiet period after the latest change, a minimum interval between
//! automatic refreshes, and a maximum wait counted from the first change
//! not yet applied.
//!
//! Preview rows map back to source bytes through the Markdown layout's
//! blocks; a [`Target`] names a block by generation and range, and
//! [`Document::check`] refuses one the text has moved past, so a rendered
//! edit can never land on another block.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::text::Line;
use scryne_protocol::types::{FileVersion, Id, Location};
use serde::{Deserialize, Serialize};

use super::buffer::Buffer;
use super::change;
use super::docview::live::Kept;
use super::markdown::{Embed, Kind, Piece, Rendered};
use super::render::{Cancel, Done, For, Job, Limits, Output, Picture, Work};
use super::style::Styles;
use super::wrap::Rows;

/// A document's identity: the workspace's connection name and the file's
/// path on that workspace's host. Equal paths in two workspaces are two
/// documents.
pub type DocKey = (String, String);

/// How a view presents its document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Presentation {
    Source,
    #[default]
    Preview,
    Diff,
}

impl Presentation {
    /// The switch's segments for the file at a path, in order: a Markdown
    /// file's Edit first, as it opens in it.
    pub fn segments(path: &str) -> [Self; 3] {
        if format_of(path) == Format::Markdown {
            [Self::Preview, Self::Source, Self::Diff]
        } else {
            [Self::Source, Self::Preview, Self::Diff]
        }
    }

    /// Its name for the file at a path: a Markdown file's Preview is Edit.
    pub fn label(self, path: &str) -> &'static str {
        match self {
            Self::Source => "Source",
            Self::Preview if format_of(path) == Format::Markdown => "Edit",
            Self::Preview => "Preview",
            Self::Diff => "Diff",
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Source => 0,
            Self::Preview => 1,
            Self::Diff => 2,
        }
    }
}

/// What a view of a file shows, which its presentation and its format say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    /// The text as written: also the Preview of a file it does not draw.
    Source,
    /// A Markdown file laid out, the cursor's line as source. It is the
    /// file's Preview wherever a presentation is kept.
    Edit,
    /// Another file as Preview draws it, read only.
    Preview,
    Diff,
}

impl Showing {
    /// What a presentation of the file at a path shows. A binary file's
    /// Source draws the fallback, and its document has no text to edit.
    pub fn of(presentation: Presentation, path: &str) -> Self {
        match (presentation, format_of(path)) {
            (Presentation::Diff, _) => Self::Diff,
            (Presentation::Preview, Format::Markdown) => Self::Edit,
            (Presentation::Preview, format) if format.previews() => Self::Preview,
            _ => Self::Source,
        }
    }

    /// The presentation whose place in the document it scrolls.
    pub fn presentation(self) -> Presentation {
        match self {
            Self::Source => Presentation::Source,
            Self::Edit | Self::Preview => Presentation::Preview,
            Self::Diff => Presentation::Diff,
        }
    }

    /// Whether the file's text is typed in there.
    pub fn typed(self) -> bool {
        matches!(self, Self::Source | Self::Edit)
    }
}

/// What Diff compares, as `git.diff` names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiffTarget {
    /// The saved working tree against HEAD: every change.
    #[default]
    Head,
    /// Staged changes: the index against HEAD.
    Index,
    /// Unstaged changes: the saved working tree against the index.
    Worktree,
}

impl DiffTarget {
    pub const ALL: [Self; 3] = [Self::Head, Self::Index, Self::Worktree];

    pub fn param(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Index => "index",
            Self::Worktree => "worktree",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Head => "Saved working tree vs HEAD",
            Self::Index => "Staged changes (index vs HEAD)",
            Self::Worktree => "Unstaged changes (working tree vs index)",
        }
    }
}

/// What a file renders as in Preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Image {
        svg: bool,
    },
    /// JSON, YAML and TOML.
    Data,
    /// CSV and TSV.
    Table,
    /// `.zip`, `.tar`, `.tar.gz`, `.tgz`, `.tar.xz` and `.tar.zst`.
    Archive,
    Pdf,
    Video,
    Audio,
    /// Anything else: Preview shows Source.
    Text,
}

impl Format {
    /// Whether Preview draws the format itself: otherwise Preview shows
    /// Source for a text file and the fallback for a binary one.
    pub fn previews(self) -> bool {
        !matches!(self, Self::Text)
    }

    /// Whether Preview lays the file out read only as lines: a data file
    /// formatted, a CSV or TSV table (spec 023, Data files 4), or an
    /// archive's entries. Its Preview has a caret, Copy and Find, and no
    /// edits.
    pub fn formatted(self) -> bool {
        matches!(self, Self::Data | Self::Table | Self::Archive)
    }

    /// Whether Preview folds the file's lines: a data file's objects and
    /// arrays, an archive's folders.
    pub fn folds(self) -> bool {
        matches!(self, Self::Data | Self::Archive)
    }

    /// Whether Preview shows what the daemon makes of the file, never its
    /// bytes: an archive's listing, or a PDF's, video's or audio file's
    /// preview (spec 023, Archives and PDF and media). Such a file has no
    /// Source, as a binary file has none.
    pub fn remote(self) -> bool {
        matches!(self, Self::Archive | Self::Pdf | Self::Video | Self::Audio)
    }

    /// Whether a file opens in Preview when no presentation was chosen:
    /// Markdown, images, archives, PDFs and media. A data file or table is
    /// edited as text, so it opens in Source, with its formatted Preview a
    /// switch away.
    pub fn opens_in_preview(self) -> bool {
        matches!(self, Self::Markdown | Self::Image { .. }) || self.remote()
    }
}

fn extension(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default()
}

/// The format a path's extension names.
pub fn format_of(path: &str) -> Format {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase();
    if [".tar.gz", ".tar.xz", ".tar.zst"].iter().any(|tarred| name.ends_with(tarred)) {
        return Format::Archive;
    }
    match extension(path).as_str() {
        "md" | "markdown" | "mdown" | "mkd" => Format::Markdown,
        "png" | "jpg" | "jpeg" | "gif" | "webp" => Format::Image { svg: false },
        "svg" => Format::Image { svg: true },
        "json" | "yaml" | "yml" | "toml" => Format::Data,
        "csv" | "tsv" => Format::Table,
        "zip" | "tar" | "tgz" => Format::Archive,
        "pdf" => Format::Pdf,
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" => Format::Video,
        "mp3" | "wav" | "flac" | "ogg" | "oga" | "opus" | "m4a" | "aac" => Format::Audio,
        _ => Format::Text,
    }
}

/// The syntax hint for a path: its extension, or its name for files such
/// as `Makefile`.
pub fn hint_of(path: &str) -> String {
    let extension = extension(path);
    if extension.is_empty() { path.rsplit(['/', '\\']).next().unwrap_or(path).to_string() } else { extension }
}

/// The three Following file refresh timings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timings {
    /// Quiet after the latest change before refreshing.
    pub quiet: Duration,
    /// Between automatic refreshes during repeated bursts.
    pub min_interval: Duration,
    /// From the first unapplied change to an attempt, however busy the file.
    pub max_wait: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self { quiet: Duration::from_secs(2), min_interval: Duration::from_secs(15), max_wait: Duration::from_secs(30) }
    }
}

impl Timings {
    /// Finite positive values, quiet and minimum interval no greater than
    /// the maximum wait.
    pub fn validate(&self) -> Result<(), String> {
        if self.quiet.is_zero() || self.min_interval.is_zero() || self.max_wait.is_zero() {
            return Err("refresh timings must be positive".into());
        }
        if self.quiet > self.max_wait || self.min_interval > self.max_wait {
            return Err("the quiet period and the minimum interval must not exceed the maximum wait".into());
        }
        Ok(())
    }
}

/// When a Following file document refreshes after change notifications.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refresh {
    /// The first change not applied yet; later ones never move it.
    first: Option<Instant>,
    /// The latest change.
    latest: Option<Instant>,
    /// The last automatic attempt.
    attempted: Option<Instant>,
}

impl Refresh {
    /// A change notification at `now`.
    pub fn changed(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.latest = Some(now);
    }

    /// Changes wait to be applied.
    pub fn pending(&self) -> bool {
        self.first.is_some()
    }

    /// When to attempt a refresh: after the quiet period and the minimum
    /// interval, but no later than the maximum wait from the first change.
    pub fn due(&self, timings: &Timings) -> Option<Instant> {
        let first = self.first?;
        let quiet = self.latest.unwrap_or(first) + timings.quiet;
        let interval = self.attempted.map_or(quiet, |at| at + timings.min_interval);
        Some(quiet.max(interval).min(first + timings.max_wait))
    }

    /// An attempt starts now: changes from here on wait for the next one.
    pub fn attempt(&mut self, now: Instant) {
        self.attempted = Some(now);
        self.first = None;
        self.latest = None;
    }
}

/// The document's edit state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// The text is the file's, refreshed as it changes.
    #[default]
    Following,
    /// A local draft: kept until a confirmed save of its current text, or
    /// an explicit discard; never replaced by the server's text.
    Editing,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Following => "Following file",
            Self::Editing => "Editing draft",
        }
    }
}

/// A save sent, or one whose outcome is not known yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saving {
    pub operation: Id,
    /// The generation whose text was submitted.
    pub generation: u64,
    pub bytes: Arc<Vec<u8>>,
    /// When it was sent, in milliseconds since the Unix epoch.
    pub sent_ms: u64,
    /// Why the outcome is unknown: it is looked up after reconnecting.
    pub unknown: Option<String>,
    /// A lookup is under way on this connection.
    pub looking: bool,
    /// The tab to close once the current text is confirmed saved.
    pub close: Option<u64>,
    /// Save as: the file it goes to, which the document becomes once the
    /// save is confirmed. Its workspace's connection sends it.
    pub to: Option<Box<super::saveas::Target>>,
}

impl Saving {
    /// The workspace whose connection sent it: Save as's destination's, or
    /// the document's own, `own`.
    pub fn workspace<'a>(&'a self, own: &'a str) -> &'a str {
        self.to.as_ref().map_or(own, |to| to.workspace.as_str())
    }
}

/// A Save asked for while the base's revision came from an earlier
/// connection: it is sent once the file has been read again and still has
/// the base's bytes. `close`: the tab to close once it is confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Queued {
    pub close: Option<u64>,
}

/// The file's bytes as read, with the version they were read at.
#[derive(Clone, Debug)]
pub struct Content {
    pub version: FileVersion,
    pub bytes: Arc<Vec<u8>>,
    /// The bytes as text; `lossy` when they were not valid UTF-8.
    pub text: Arc<str>,
    pub lossy: bool,
    /// The revision came from an earlier connection. A revision belongs to
    /// the daemon incarnation that minted it, so one from before a restart
    /// never matches again: a save is checked against it only once the file
    /// has been read again on this connection.
    pub outdated: bool,
    /// A NUL in the first 8000 bytes (spec 023, Binary files 1), found once.
    binary: bool,
}

impl Content {
    pub fn new(version: FileVersion, bytes: Vec<u8>) -> Self {
        let (text, lossy) = match String::from_utf8(bytes.clone()) {
            Ok(text) => (text, false),
            Err(error) => (String::from_utf8_lossy(error.as_bytes()).into_owned(), true),
        };
        let binary = bytes.iter().take(8000).any(|byte| *byte == 0);
        Self { version, bytes: Arc::new(bytes), text: text.into(), lossy, outdated: false, binary }
    }

    /// The file was read again and still has these bytes: `version` is the
    /// revision a save is checked against now.
    pub fn confirmed(&mut self, version: FileVersion) {
        self.version = version;
        self.outdated = false;
    }

    /// Bytes that look binary: a NUL in the first 8000.
    pub fn binary(&self) -> bool {
        self.binary
    }
}

/// What the daemon made of a file whose format is [`Format::remote`]: its
/// listing, or its preview's details and image with the pixel size it was
/// made at. The file itself is never read.
#[derive(Clone, Debug)]
pub enum Remote {
    Archive(Arc<scryne_client::files::Listing>),
    Preview(Box<Previewed>),
}

/// A PDF's, video's or audio file's preview as the daemon made it.
#[derive(Clone, Debug)]
pub struct Previewed {
    pub version: FileVersion,
    pub details: scryne_protocol::methods::PreviewDetails,
    /// A PDF's first page or a video's frame, a PNG.
    pub image: Option<Arc<Vec<u8>>>,
}

impl Remote {
    pub fn version(&self) -> &FileVersion {
        match self {
            Self::Archive(listing) => &listing.version,
            Self::Preview(preview) => &preview.version,
        }
    }

    pub fn set_version(&mut self, to: FileVersion) {
        match self {
            Self::Archive(listing) => Arc::make_mut(listing).version = to,
            Self::Preview(preview) => preview.version = to,
        }
    }
}

/// A Git diff as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    pub text: Arc<str>,
    pub binary: bool,
    pub untracked: bool,
}

/// An image a Markdown document embeds, as read from its workspace.
#[derive(Clone, Debug)]
pub enum Asset {
    Reading(u64),
    Ready(Arc<Vec<u8>>),
    Failed(String),
}

/// A picture for a visual: in the works, ready, or why not.
#[derive(Debug)]
pub enum Slot {
    Rendering,
    Ready(Picture),
    Failed(String),
}

/// A job's result, kept with the stamp it was made for.
#[derive(Debug)]
pub struct Made<T> {
    pub stamp: String,
    pub value: Result<T, String>,
}

/// What is worked out once from a layout and its pictures, and read many
/// times for each key and draw.
#[derive(Debug, Default)]
struct Laid {
    rows: Vec<Row>,
    /// The blocks wider than the view, each with its widest line.
    wide: BTreeMap<usize, usize>,
    open: Kept,
}

/// One row of a Preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A laid-out line, by piece.
    Line(usize),
    /// A row of a visual's picture.
    Picture { piece: usize, row: u16 },
    /// Why a visual shows text instead, or that it is rendering.
    Note { piece: usize, text: String },
    /// A line standing in for a visual.
    Fallback { piece: usize, line: usize },
    /// The bar under a code block or table wider than the view: the
    /// block's last line, by piece, and the block.
    Bar { piece: usize, block: usize },
}

impl Row {
    pub fn piece(&self) -> usize {
        match self {
            Self::Line(piece)
            | Self::Picture { piece, .. }
            | Self::Note { piece, .. }
            | Self::Fallback { piece, .. }
            | Self::Bar { piece, .. } => *piece,
        }
    }
}

/// A block a rendered edit would act on, as of one generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub generation: u64,
    pub block: usize,
    pub source: Range<usize>,
    pub kind: Kind,
}

/// The key a visual's picture is kept under: what it shows, not where.
pub fn visual_key(embed: &Embed) -> String {
    match embed {
        Embed::Image { dest, .. } => format!("image {dest}"),
        Embed::Mermaid { source } => {
            let mut hasher = DefaultHasher::new();
            source.hash(&mut hasher);
            format!("mermaid {:016x}", hasher.finish())
        }
    }
}

/// An image destination that is not a file in the workspace: a URL with a
/// scheme. Such images are never fetched by themselves.
pub fn external(dest: &str) -> bool {
    let scheme = dest.split_once(':').map(|(scheme, _)| scheme);
    scheme.is_some_and(|scheme| {
        scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// A relative image destination resolved against the document's folder on
/// its host: `.` and `..` applied, the URL fragment and query dropped.
/// `None` when it climbs above the host's root.
pub fn resolve(document: &str, dest: &str, separator: char) -> Option<String> {
    let dest = dest.split(['#', '?']).next().unwrap_or(dest);
    let decoded = dest.replace("%20", " ");
    let absolute = decoded.starts_with('/') || (separator == '\\' && decoded.get(1..3) == Some(":\\"));
    let base: Vec<&str> = if absolute {
        Vec::new()
    } else {
        let folder = document.rsplit_once(['/', '\\']).map_or("", |(folder, _)| folder);
        folder.split(['/', '\\']).collect()
    };
    let mut parts: Vec<&str> = base;
    for part in decoded.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() <= 1 {
                    return None;
                }
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let joined = parts.join(&separator.to_string());
    Some(if absolute && separator == '/' { format!("/{}", joined.trim_start_matches('/')) } else { joined })
}

/// One file's document.
#[derive(Debug, Default)]
pub struct Document {
    /// Where the file is, once the workspace's roots say.
    pub location: Option<Location>,
    /// The repository holding it, for Diff.
    pub repository: Option<Id>,
    pub separator: char,
    pub state: State,
    /// A draft of a file that does not exist yet (New file here): no base,
    /// no watch; its first save creates the file only if nothing has its
    /// name, and from then on it is the file's document like any other.
    pub new_file: bool,
    /// A new file's folder that is not there yet: its first save makes it,
    /// with any missing above it, before creating the file.
    pub folder: Option<Location>,
    /// The file was deleted on its host, as a watch or this client's Move
    /// to Trash said. The document keeps its text; Save restores the file,
    /// creating it only if nothing has its name.
    pub deleted: bool,
    /// The base: the file's bytes as last read or saved, with their version.
    pub content: Option<Content>,
    /// What the daemon made of an archive, PDF or media file, which is
    /// never read into `content`.
    pub remote: Option<Remote>,
    /// The pixel size a PDF's or video's preview was last asked for: a
    /// view of another size asks again.
    pub asked: Option<(u32, u32)>,
    /// The text Source and Edit show and edit; none for bytes that are not
    /// UTF-8 text.
    pub buffer: Option<Buffer>,
    /// The text of a file that is not UTF-8, for the cursor and selection
    /// Edit has in it; it is never changed.
    pub viewed: Option<Buffer>,
    /// A key or a click has placed the cursor, so Edit opens its line.
    pub placed: bool,
    /// The last place a click put Edit's cursor, which a second and third
    /// click there act on: opening its line may have moved the text.
    pub pressed: Option<usize>,
    /// Edit's top row, when it is further down than the rows alone would
    /// scroll, as it is to keep the cursor's row where it was.
    pub over: usize,
    /// The server's text, read while editing, when it is not the base.
    pub server: Option<Content>,
    /// The file changed on the server under the draft.
    pub changed: bool,
    pub saving: Option<Saving>,
    /// A Save waiting for the file to be read again on this connection.
    pub queued: Option<Queued>,
    /// Bumped by every change published to the text.
    pub generation: u64,
    /// Why there is no content.
    pub problem: Option<String>,
    /// With `problem`, the fallback's reason when the file was read and
    /// cannot be shown: too large, or a read error.
    pub unshown: Option<super::fallback::Reason>,
    /// Why the content shown may not be current.
    pub stale: Option<String>,
    /// A read in flight, by request.
    pub reading: Option<u64>,
    /// Read now, past the timings: opened, reconnected, Refresh now.
    pub recheck: bool,
    pub watched: bool,
    pub refresh: Refresh,
    pub diff_target: DiffTarget,
    /// A diff read in flight: request and stamp.
    pub diffing: Option<(u64, String)>,
    pub patch: Option<Made<Patch>>,
    /// The layout of Edit or Preview, changed only through
    /// [`Document::lay`] and [`Document::follow`]: `laid` is made from it.
    preview: Option<Made<Rendered>>,
    laid: OnceCell<Laid>,
    pub source: Option<Made<Vec<Line<'static>>>>,
    pub diff: Option<Made<Vec<Line<'static>>>>,
    pub assets: BTreeMap<String, Asset>,
    /// The pictures shown, by [`visual_key`], with their stamps.
    pictures: BTreeMap<String, (String, Slot)>,
    /// The images and diagrams typed in, by [`visual_key`], and the key of
    /// the picture each shows until it is drawn again, if it had one.
    typed: BTreeMap<String, Option<String>>,
    /// Jobs running, by what they are for: stamp and cancellation.
    pub jobs: BTreeMap<For, (String, Cancel)>,
    /// Top row of each presentation.
    pub scroll: [usize; 3],
    /// A source position for Edit or Preview to have at the top once it is
    /// laid out again.
    pub anchor: Option<usize>,
    /// Preview's cursor and selection through the text it shows, as
    /// made from the layout of that stamp; rendered edits act on the
    /// cursor's block.
    pub preview_caret: Option<(String, Buffer)>,
    /// Diff's cursor and selection through the patch of that stamp.
    pub diff_caret: Option<(String, Buffer)>,
    /// A source position for Preview's cursor to go to once laid out
    /// again, scrolled into view.
    pub pick: Option<usize>,
    /// Source positions for Preview's cursor and selection anchor to stay
    /// at once laid out again, as when the layout changes under them.
    pub recaret: Option<(usize, Option<usize>)>,
    /// Source's first column shown, in cells.
    pub hscroll: usize,
    /// Diff's first column shown, in cells.
    pub diff_hscroll: usize,
    /// Preview's first column shown in each code block and table wider
    /// than the view, by block; a new layout starts them again.
    pub block_hscroll: BTreeMap<usize, usize>,
    /// Source wraps long lines, or not, whatever the setting says.
    pub wrap: Option<bool>,
    /// Source's rows as last laid out with word wrap; Source then scrolls by
    /// them. None while it shows one row a line.
    pub wrapped: Option<Rows>,
    /// Source's widest line in cells, and the generation it was measured at.
    pub widest: Option<(u64, usize)>,
    /// Source scrolls to show the cursor at the next draw.
    pub reveal: bool,
    /// The draft's record in the recovery store, once it has one.
    pub recovery: Option<String>,
    /// Restored from the recovery store at launch.
    pub restored: bool,
    /// Explicitly discarded: its record is released and none is made again.
    pub discarded: bool,
    /// Why the text cannot be changed in this instance at all: another
    /// `scry tui` on this machine holds the drafts.
    pub read_only: Option<String>,
    /// A draft with no location: a name in a project and no base.
    pub scratch: Option<Scratch>,
    /// The view's find bar, while it is open.
    pub find: Option<super::find::Find>,
    /// A data file's folded objects and arrays, or an archive's folded
    /// folders, in Preview, by path; kept through refreshes, so a fold
    /// stays wherever its path still is.
    pub folded: std::collections::BTreeSet<String>,
    /// Why the daemon refused the last save of its settings file, with the
    /// line and column; cleared by the next save.
    pub refused: Option<String>,
}

/// A draft with no location yet, as a scratch is: a name in a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scratch {
    pub name: String,
    /// The project's ID in the document's workspace.
    pub project: String,
}

/// What a scratch's path in its [`DocKey`] starts with. No host path does:
/// an absolute POSIX path starts with `/`, a Windows one with a drive's
/// one letter and `:`, or `\\`; so a scratch's key never meets a file's.
const SCRATCH: &str = "scratch:";

impl Scratch {
    /// Its path in its [`DocKey`]: [`SCRATCH`], its project, then its name,
    /// which [`super::editing::name_of`] gives back.
    pub fn path(&self) -> String {
        scratch_path(&self.project, &self.name)
    }
}

/// The path in a scratch's [`DocKey`], by its project and name.
pub fn scratch_path(project: &str, name: &str) -> String {
    format!("{SCRATCH}{project}/{name}")
}

/// Whether a [`DocKey`]'s path is a scratch's: its project and name.
pub fn scratch_of(path: &str) -> Option<(&str, &str)> {
    path.strip_prefix(SCRATCH)?.split_once('/')
}

/// Whether a [`DocKey`]'s path is a scratch's rather than a file's.
pub fn is_scratch(path: &str) -> bool {
    scratch_of(path).is_some()
}

/// The path in the [`DocKey`] of a workspace daemon's settings file: one
/// per workspace. No host path starts with `settings:`, so it never meets
/// a file's, and [`super::editing::name_of`] gives `settings.toml`. The
/// file is outside every root and reached only through
/// `daemon.settingsFile` and `daemon.saveSettings`.
pub const SETTINGS: &str = "settings:/settings.toml";

/// Whether a [`DocKey`]'s path is a daemon settings file's.
pub fn is_settings(path: &str) -> bool {
    path == SETTINGS
}

/// The revision a settings document's version holds when the file is
/// missing: `daemon.settingsFile` gave its commented example and a null
/// revision, so a save creates the file only where there is none. The
/// daemon's revisions are `sf` and a digest, never this.
const NO_FILE: &str = "no-file";

/// A daemon settings file's text as a version a document's base can hold:
/// its revision (`None` when the file is missing), its length and digest,
/// in the workspace `workspace_id` under no root.
pub fn settings_version(workspace_id: &Id, revision: Option<&Id>, bytes: &[u8]) -> FileVersion {
    use scryne_protocol::types::{Consistency, Digest, EncodingHint, FileKind, U64};
    FileVersion {
        file: Location {
            workspace_id: workspace_id.clone(),
            root_id: Id::new("settings").expect("an ID"),
            segments: Vec::new(),
        },
        revision: revision.cloned().unwrap_or_else(|| Id::new(NO_FILE).expect("an ID")),
        length: U64(u64::try_from(bytes.len()).unwrap_or(u64::MAX)),
        sha256: Digest::of(bytes),
        modified_at: None,
        media_type: "application/toml".into(),
        kind: FileKind::Text,
        encoding_hint: EncodingHint::Utf8,
        line_endings: None,
        native_id: None,
        consistency: Consistency::Checked,
    }
}

/// The revision a save of a settings document is checked against: the
/// one its base was read or saved at, `None` when the file was missing.
pub fn settings_revision(version: &FileVersion) -> Option<Id> {
    (version.revision.as_str() != NO_FILE).then(|| version.revision.clone())
}

impl Document {
    pub fn new(separator: char) -> Self {
        Self { separator, recheck: true, ..Self::default() }
    }

    pub fn scroll(&self, presentation: Presentation) -> usize {
        self.scroll[presentation.index()]
    }

    pub fn set_scroll(&mut self, presentation: Presentation, top: usize) {
        self.scroll[presentation.index()] = top;
    }

    /// Scrolls Source or Diff sideways to start `left` cells in; Preview
    /// scrolls sideways by block instead.
    pub fn set_sideways(&mut self, presentation: Presentation, left: usize) {
        match presentation {
            Presentation::Source => self.hscroll = left,
            Presentation::Diff => self.diff_hscroll = left,
            Presentation::Preview => {}
        }
    }

    /// The first line Source shows, whether it scrolls by lines or, with
    /// word wrap, by rows.
    pub fn source_line(&self) -> usize {
        let top = self.scroll(Presentation::Source);
        self.wrapped.as_ref().map_or(top, |rows| rows.row(top).line)
    }

    /// The byte of the text at Source's top.
    pub fn source_offset(&self) -> Option<usize> {
        let top = self.scroll(Presentation::Source);
        let (line, byte) = self.wrapped.as_ref().map_or((top, 0), |rows| {
            let row = rows.row(top);
            (row.line, row.bytes.start)
        });
        let start = match &self.buffer {
            Some(buffer) => buffer.line_start(line),
            None => self.text()?.split_inclusive('\n').take(line).map(str::len).sum(),
        };
        Some(start + byte)
    }

    /// Scrolls Source to start with the row a byte of the text is on.
    pub fn show_source_offset(&mut self, offset: usize) {
        self.wrapped_now();
        let Some(text) = self.text() else { return };
        let before = text.get(..offset).unwrap_or(text);
        let line = before.matches('\n').count();
        let byte = before.len() - before.rfind('\n').map_or(0, |at| at + 1);
        let top = self.wrapped.as_ref().map_or(line, |rows| rows.row_of(line, byte));
        self.set_scroll(Presentation::Source, top);
    }

    /// Scrolls Source to start with a line.
    pub fn show_source_line(&mut self, line: usize) {
        let top = self.wrapped.as_ref().map_or(line, |rows| rows.row_of(line, 0));
        self.set_scroll(Presentation::Source, top);
    }

    /// Lays Source's rows out at a width, or one to a line without one,
    /// when the text or the width changed; what was at the top stays there.
    pub fn wrap_to(&mut self, width: Option<usize>) {
        let made = width.map(|width| (self.generation, width));
        if self.wrapped.as_ref().map(|rows| rows.made) == made {
            return;
        }
        let top = self.scroll(Presentation::Source);
        let (line, byte) = self.wrapped.as_ref().map_or((top, 0), |rows| {
            let row = rows.row(top);
            (row.line, row.bytes.start)
        });
        self.wrapped = made.map(|made| match (&self.buffer, self.text()) {
            (Some(buffer), _) => Rows::new((0..buffer.lines()).map(|line| buffer.line(line)), made),
            (None, text) => Rows::new(text.map_or("", |text| text).lines().map(str::to_string), made),
        });
        let top = self.wrapped.as_ref().map_or(line, |rows| rows.row_of(line, byte));
        self.set_scroll(Presentation::Source, top);
    }

    /// Source's rows for the text as it is now, where it wraps.
    pub fn wrapped_now(&mut self) -> Option<&Rows> {
        let width = self.wrapped.as_ref()?.made.1;
        self.wrap_to(Some(width));
        self.wrapped.as_ref()
    }

    /// Whether Source wraps the long lines of the document at `path`: as
    /// chosen for it, else a Markdown file's when the setting is on.
    pub fn wraps(&self, path: &str, setting: bool) -> bool {
        self.wrap.unwrap_or(setting && format_of(path) == Format::Markdown)
    }

    /// The widest line of the text shown, in cells, measured once per
    /// generation.
    pub fn widest(&mut self) -> usize {
        if let Some((generation, widest)) = self.widest
            && generation == self.generation
        {
            return widest;
        }
        let widest = self.text().map_or(0, |text| text.lines().map(super::buffer::columns).max().unwrap_or(0));
        self.widest = Some((self.generation, widest));
        widest
    }

    /// Whether the document is binary as `path` names it: its bytes look
    /// binary, or its format is one Preview shows from the daemon
    /// ([`Format::remote`]), whose bytes are never read. A binary document
    /// has no Source.
    pub fn binary(&self, path: &str) -> bool {
        self.content.as_ref().is_some_and(Content::binary) || format_of(path).remote()
    }

    /// The version last read or made: the content's, or the daemon's
    /// listing's or preview's.
    pub fn version(&self) -> Option<&FileVersion> {
        self.content.as_ref().map(|content| &content.version).or_else(|| self.remote.as_ref().map(Remote::version))
    }

    /// The text shown: the buffer's, or the bytes as read when they are
    /// not editable text.
    pub fn text(&self) -> Option<&Arc<str>> {
        match &self.buffer {
            Some(buffer) => Some(buffer.text()),
            None => self.content.as_ref().map(|content| &content.text),
        }
    }

    /// Whether Edit shows the cursor's line as source.
    pub fn opens(&self) -> bool {
        self.placed && self.editable().is_ok()
    }

    /// Why the text cannot be edited, if it cannot.
    pub fn editable(&self) -> Result<(), String> {
        if let Some(reason) = &self.read_only {
            return Err(reason.clone());
        }
        if self.new_file || self.scratch.is_some() {
            return self.buffer.as_ref().map(|_| ()).ok_or_else(|| "the document has no text yet".into());
        }
        let content = self.content.as_ref().ok_or("the document has no text yet")?;
        if content.binary() {
            return Err("a binary file is not edited here".into());
        }
        if content.lossy {
            return Err("the file is not UTF-8; editing it here would change its bytes".into());
        }
        if self.buffer.is_none() {
            return Err("the document has no text yet".into());
        }
        Ok(())
    }

    /// Changes the buffer with `change`, which says whether the text
    /// changed. A change bumps the generation and enters Editing draft;
    /// true when it did.
    pub fn edit(&mut self, change: impl FnOnce(&mut Buffer) -> bool) -> Result<bool, String> {
        self.editable()?;
        let Some(buffer) = self.buffer.as_mut() else { return Err("the document has no text yet".into()) };
        if !change(buffer) {
            return Ok(false);
        }
        self.generation += 1;
        self.state = State::Editing;
        self.reveal = true;
        Ok(true)
    }

    /// A confirmed save of the text of `generation`: it becomes the base,
    /// and when no edits came after it the document follows the file again.
    pub fn saved(&mut self, version: FileVersion, bytes: &[u8], generation: u64) {
        self.content = Some(Content::new(version, bytes.to_vec()));
        // Whatever was restored from the last run is saved now.
        self.restored = false;
        self.new_file = false;
        self.folder = None;
        self.deleted = false;
        if generation == self.generation {
            self.state = State::Following;
            self.server = None;
            self.changed = false;
        }
        self.stale = None;
    }

    /// Review's Take server text: the server's text replaces the draft as
    /// one undoable change, becomes the base, and the document follows the
    /// file again. False when there is no server text.
    pub fn take_server(&mut self) -> bool {
        let Some(server) = self.server.take() else { return false };
        if let Some(buffer) = self.buffer.as_mut() {
            buffer.replace_all(&server.text);
        } else {
            self.buffer = Some(Buffer::new(&server.text));
        }
        self.content = Some(server);
        self.new_file = false;
        self.generation += 1;
        self.state = State::Following;
        self.changed = false;
        true
    }

    /// Review's Keep draft: the draft stays, and its save is checked
    /// against the server's revision reviewed, not the old base. A new
    /// file's draft so becomes a draft over the file that took its name:
    /// Save replaces that file, checked against the revision reviewed.
    /// False when there is no server text.
    pub fn keep_draft(&mut self) -> bool {
        let Some(server) = self.server.take() else { return false };
        self.content = Some(server);
        self.new_file = false;
        self.changed = false;
        true
    }

    /// The layout as last made, or why there is none.
    pub fn preview(&self) -> Option<&Made<Rendered>> {
        self.preview.as_ref()
    }

    /// Shows a new layout, or none.
    pub fn lay(&mut self, made: Option<Made<Rendered>>) {
        self.preview = made;
        self.laid = OnceCell::new();
    }

    /// Makes a Markdown layout that of the text as it is now, at the same
    /// width, by laying out only the blocks around what changed where that
    /// can be told. `partial` is then its stamp, so that a job lays out the
    /// whole. The blocks that did not change, or all when as many are there,
    /// keep their places sideways.
    pub fn follow(&mut self, styles: &Styles, partial: &str) {
        let Some(text) = self.text().cloned() else { return };
        let Some(Made { value: Ok(rendered), .. }) = &mut self.preview else { return };
        if text.len() > Limits::default().text_bytes {
            // Its job says why it is not laid out.
            return self.lay(None);
        }
        let mut wide = self.laid.take().map(|laid| laid.wide);
        let made = rendered.follow(&text, styles);
        if let Some(wide) = &mut wide {
            let new = rendered.wide_in(made.pieces.clone());
            let kept = std::mem::take(wide).into_iter().filter(|(block, _)| !made.was.contains(block));
            *wide = kept.filter_map(|(block, widest)| Some((made.block(block)?, widest))).chain(new).collect();
        }
        let lefts = std::mem::take(&mut self.block_hscroll).into_iter();
        self.block_hscroll = lefts.filter_map(|(block, left)| Some((made.block(block)?, left))).collect();
        if let Some(made) = &mut self.preview {
            made.stamp = partial.to_string();
        }
        // Not when the file changed on its host: those are drawn at once.
        if self.state == State::Editing
            && let Some(rendered) = self.rendered()
        {
            let is = rendered.pieces[made.pieces].iter().filter_map(|piece| match piece {
                Piece::Visual(visual) => Some(visual_key(&visual.embed)),
                Piece::Line(_) => None,
            });
            let is: Vec<String> = is.collect();
            self.stand_in(&made.pictured.iter().map(visual_key).collect::<Vec<_>>(), &is);
        }
        if let Some(wide) = wide
            && let Some(rendered) = self.rendered()
        {
            let _ = self.laid.set(Laid { rows: self.rows_with(rendered, &wide), wide, open: Kept::default() });
        }
    }

    /// Highlights the code blocks that were edited, but the one `open`.
    pub fn highlight(&mut self, open: Option<usize>, styles: &Styles) {
        if let Some(Made { value: Ok(rendered), .. }) = &mut self.preview {
            rendered.highlight(open, styles);
        }
    }

    /// Notes, for the images and diagrams an edit changed, by their keys
    /// before and now, which pictures they keep showing.
    fn stand_in(&mut self, was: &[String], is: &[String]) {
        let start = was.iter().zip(is).take_while(|(was, is)| was == is).count();
        let (was, is) = (&was[start..], &is[start..]);
        let end = was.iter().rev().zip(is.iter().rev()).take_while(|(was, is)| was == is).count();
        let (was, is) = (&was[..was.len() - end], &is[..is.len() - end]);
        let shown: Vec<Option<String>> = was
            .iter()
            .map(|key| match self.typed.remove(key) {
                Some(shown) if !self.pictures.contains_key(key) => shown,
                _ => Some(key.clone()),
            })
            .collect();
        for (at, key) in is.iter().enumerate() {
            if !self.pictures.contains_key(key) {
                self.typed.insert(key.clone(), shown.get(at).filter(|_| was.len() == is.len()).cloned().flatten());
            }
        }
    }

    /// Whether an image or diagram, by its [`visual_key`], was typed in and
    /// not drawn since.
    pub fn typed(&self, visual: &str) -> bool {
        self.typed.contains_key(visual)
    }

    /// The picture to show for an image or diagram: its own, or the one it
    /// had before it was typed in.
    pub fn picture_for(&self, embed: &Embed) -> Option<&Slot> {
        let key = visual_key(embed);
        let slot = |key: &String| self.pictures.get(key).map(|(_, slot)| slot);
        slot(&key).or_else(|| {
            let before = self.typed.get(&key)?.as_ref()?;
            slot(before).filter(|slot| matches!(slot, Slot::Ready(_)))
        })
    }

    /// The picture of an image or diagram typed in is being made. One with
    /// none to show meanwhile says so.
    pub fn redrawing(&mut self, embed: &Embed) {
        if self.picture_for(embed).is_none() && self.typed.remove(&visual_key(embed)).is_some() {
            self.laid = OnceCell::new();
        }
    }

    /// A picture by its [`visual_key`], with its stamp.
    pub fn picture(&self, visual: &str) -> Option<&(String, Slot)> {
        self.pictures.get(visual)
    }

    /// Shows a picture, or why there is none.
    pub fn set_picture(&mut self, visual: String, stamp: String, slot: Slot) {
        if let (Some((had, Slot::Failed(shown))), Slot::Failed(reason)) = (self.pictures.get(&visual), &slot)
            && *had == stamp
            && shown == reason
        {
            return;
        }
        self.typed.remove(&visual);
        self.pictures.insert(visual, (stamp, slot));
        self.laid = OnceCell::new();
    }

    /// Drops every picture.
    pub fn clear_pictures(&mut self) {
        self.pictures.clear();
        self.laid = OnceCell::new();
    }

    fn laid(&self) -> Option<&Laid> {
        let rendered = self.rendered()?;
        Some(self.laid.get_or_init(|| {
            let wide = rendered.wide();
            Laid { rows: self.rows_with(rendered, &wide), wide, open: Kept::default() }
        }))
    }

    /// The rows of the layout shown, as [`Document::rows`].
    pub fn laid_rows(&self) -> &[Row] {
        self.laid().map_or(&[], |laid| &laid.rows)
    }

    /// The blocks of the layout shown that are wider than it, as
    /// [`Rendered::wide`].
    pub fn wide(&self) -> &BTreeMap<usize, usize> {
        static NONE: BTreeMap<usize, usize> = BTreeMap::new();
        self.laid().map_or(&NONE, |laid| &laid.wide)
    }

    /// What was last open of the layout shown.
    pub fn kept(&self) -> Option<&Kept> {
        self.laid().map(|laid| &laid.open)
    }

    /// Generation of the Preview layout, from its stamp.
    pub fn layout_generation(&self) -> Option<u64> {
        let made = self.preview.as_ref()?;
        made.stamp.split(' ').next()?.parse().ok()
    }

    /// Publishes newly read bytes: a new generation, the Preview position
    /// kept by source offset, stale renderings dropped when their jobs
    /// come back. `top` is Preview's top source offset before. The buffer
    /// starts again from the new text. The cursor, Preview's top and
    /// Source's stay at the text they were at, where that is still there.
    pub fn publish(&mut self, content: Content, top: Option<usize>) {
        let was = self.text().cloned().unwrap_or_default();
        let still = |offset: usize| change::follow(&was, &content.text, offset);
        let cursor = still(self.buffer.as_ref().map_or(0, Buffer::cursor));
        let top = top.map(still);
        let scrolled = self.scroll(Presentation::Source) > 0
            && self.wrapped.as_ref().is_none_or(|rows| rows.made.0 == self.generation);
        let source = if scrolled { self.source_offset().map(still) } else { None };
        self.buffer = (!content.lossy && !content.binary()).then(|| {
            let mut buffer = Buffer::new(&content.text);
            buffer.set_cursor(cursor);
            buffer
        });
        self.viewed = (content.lossy && !content.binary()).then(|| Buffer::new(&content.text));
        self.pressed = None;
        self.content = Some(content);
        self.server = None;
        self.changed = false;
        self.generation += 1;
        self.problem = None;
        self.unshown = None;
        self.stale = None;
        self.anchor = top.or(self.anchor);
        // Pictures stay until their replacements are ready; assets are
        // read again in case they changed with the document.
        self.assets.clear();
        if let Some(offset) = source {
            self.show_source_offset(offset);
        }
    }

    /// Cancels every job, as when the document closes.
    pub fn cancel_all(&mut self) {
        for (_, cancel) in std::mem::take(&mut self.jobs).into_values() {
            cancel.cancel();
        }
    }

    /// A job for `what` at `stamp`, unless one is running for it or its
    /// result is already here. A job for an older stamp is cancelled.
    pub fn job(
        &mut self,
        key: &DocKey,
        what: For,
        stamp: &str,
        made: Option<&str>,
        work: impl FnOnce() -> Work,
    ) -> Option<Job> {
        if made == Some(stamp) || self.jobs.get(&what).is_some_and(|(running, _)| running == stamp) {
            return None;
        }
        if let Some((_, old)) = self.jobs.remove(&what) {
            old.cancel();
        }
        let cancel = Cancel::default();
        self.jobs.insert(what.clone(), (stamp.to_string(), cancel.clone()));
        Some(Job { doc: key.clone(), what, stamp: stamp.to_string(), cancel, work: work() })
    }

    /// Takes a finished job's result if it is still wanted. Returns true
    /// when the Preview layout changed.
    pub fn finished(&mut self, done: Done) -> bool {
        let wanted = self.jobs.get(&done.what).is_some_and(|(stamp, _)| *stamp == done.stamp);
        if !wanted {
            return false;
        }
        self.jobs.remove(&done.what);
        let stamp = done.stamp;
        match (done.what, done.outcome) {
            (For::Preview, Ok(Output::Preview(rendered))) => {
                // The cursor stays at the source bytes it was on.
                if self.pick.is_none()
                    && let Some(Made { stamp: old, value: Ok(before) }) = &self.preview
                    && let Some((made, caret)) = &self.preview_caret
                    && made == old
                {
                    let at = |offset| super::docview::text::source_at(before, caret, offset);
                    let anchor = caret.selection().and_then(|_| caret.anchor()).and_then(at);
                    self.recaret = at(caret.cursor()).map(|cursor| (cursor, anchor));
                }
                // The whole of a layout that followed the text: what was
                // scrolled sideways stays so.
                let same = self.rendered().is_some_and(|shown| {
                    !shown.text.is_empty()
                        && shown.text == rendered.text
                        && shown.width == rendered.width
                        && shown.blocks.len() == rendered.blocks.len()
                });
                self.lay(Some(Made { stamp, value: Ok(rendered) }));
                if !same {
                    self.block_hscroll.clear();
                }
                return true;
            }
            (For::Preview, Err(reason)) => self.lay(Some(Made { stamp, value: Err(reason) })),
            (For::Source, outcome) => self.source = Some(Made { stamp, value: lines(outcome) }),
            (For::Diff, outcome) => self.diff = Some(Made { stamp, value: lines(outcome) }),
            (For::Visual(key), Ok(Output::Picture(picture))) => {
                self.set_picture(key, stamp, Slot::Ready(picture));
            }
            (For::Visual(key), Err(reason)) => {
                self.set_picture(key, stamp, Slot::Failed(reason));
            }
            (what, Ok(output)) => {
                let _ = (what, output);
            }
        }
        false
    }

    /// The laid-out Preview, if it is ready and still describes this text.
    pub fn rendered(&self) -> Option<&Rendered> {
        self.preview.as_ref().and_then(|made| made.value.as_ref().ok())
    }

    /// The rows of a Preview: lines, picture rows, and for a visual with no
    /// picture, a note and the lines standing in for it.
    pub fn rows(&self, rendered: &Rendered) -> Vec<Row> {
        self.rows_with(rendered, &rendered.wide())
    }

    /// The rows, with the blocks of [`Rendered::wide`].
    fn rows_with(&self, rendered: &Rendered, wide: &BTreeMap<usize, usize>) -> Vec<Row> {
        let mut rows = Vec::with_capacity(rendered.pieces.len());
        for (index, piece) in rendered.pieces.iter().enumerate() {
            match piece {
                Piece::Line(line) => {
                    rows.push(Row::Line(index));
                    // A block wider than the layout has its bar under its
                    // last line, unless it is pinned to the view's bottom row.
                    if let Some(block) =
                        line.block.filter(|block| wide.contains_key(block) && rendered.pinned != Some(*block))
                        && rendered.pieces.get(index + 1).and_then(Piece::block) != Some(block)
                    {
                        rows.push(Row::Bar { piece: index, block });
                    }
                }
                Piece::Visual(visual) => match self.picture_for(&visual.embed) {
                    Some(Slot::Ready(picture)) => {
                        rows.extend((0..picture.rows).map(|row| Row::Picture { piece: index, row }));
                    }
                    other => {
                        let text = match other {
                            Some(Slot::Failed(reason)) => reason.clone(),
                            None if self.typed(&visual_key(&visual.embed)) => {
                                "drawn once the cursor leaves it".to_string()
                            }
                            _ => "rendering…".to_string(),
                        };
                        rows.push(Row::Note { piece: index, text });
                        rows.extend((0..visual.fallback.len()).map(|line| Row::Fallback { piece: index, line }));
                    }
                },
            }
        }
        rows
    }

    /// The first source byte a Preview row shows.
    pub fn row_offset(rendered: &Rendered, rows: &[Row], row: usize) -> Option<usize> {
        let row = rows.get(row)?;
        if let Row::Fallback { piece, line } = row
            && let Some(Piece::Visual(visual)) = rendered.pieces.get(*piece)
            && let Some(source) = visual.fallback.get(*line).and_then(super::markdown::Line::source)
        {
            return Some(source.start);
        }
        rendered.offset_of(row.piece())
    }

    /// The first Preview row showing a source byte at or after `offset`.
    pub fn row_at(rendered: &Rendered, rows: &[Row], offset: usize) -> usize {
        let Some(piece) = rendered.piece_at(offset) else { return rows.len().saturating_sub(1) };
        rows.iter().position(|row| row.piece() >= piece).unwrap_or(0)
    }

    /// The block a Preview row shows, as a target for a rendered edit, as
    /// of the generation the layout was made from.
    pub fn target_at(&self, rendered: &Rendered, rows: &[Row], row: usize) -> Option<Target> {
        let piece = rendered.pieces.get(rows.get(row)?.piece())?;
        let block = piece.block()?;
        target_of(rendered, block, self.layout_generation().unwrap_or(self.generation))
    }

    /// The bytes a target acts on, if the text is still the one it was
    /// taken from: same generation, in bounds and, for a task, its marker
    /// still there. Otherwise why not; nothing is applied elsewhere.
    pub fn check(&self, target: &Target) -> Result<Range<usize>, String> {
        let text = self.text().ok_or("the document has no text")?;
        if target.generation != self.generation {
            return Err("the document changed since this was shown; it was refreshed, try again".into());
        }
        text.get(target.source.clone()).ok_or("the block is no longer in the document")?;
        if let Kind::Task { checked, marker } = &target.kind {
            let mark = text.get(marker.clone()).ok_or("the checkbox is no longer in the document")?;
            let expected: &[&str] = if *checked { &["[x]", "[X]"] } else { &["[ ]"] };
            if !expected.contains(&mark) {
                return Err("the checkbox is not where it was; try again".into());
            }
            return Ok(marker.clone());
        }
        Ok(target.source.clone())
    }
}

/// A block of a layout as a target, as of `generation`.
pub fn target_of(rendered: &Rendered, block: usize, generation: u64) -> Option<Target> {
    let found = rendered.blocks.get(block)?;
    Some(Target { generation, block, source: found.source.clone(), kind: found.kind.clone() })
}

fn lines(outcome: Result<Output, String>) -> Result<Vec<Line<'static>>, String> {
    match outcome {
        Ok(Output::Lines(lines)) => Ok(lines),
        Ok(_) => Err("an unexpected rendering".into()),
        Err(reason) => Err(reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::markdown;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn an_isolated_change_refreshes_after_the_quiet_period() {
        let timings = Timings::default();
        let start = Instant::now();
        let mut refresh = Refresh::default();
        assert_eq!(refresh.due(&timings), None);
        refresh.changed(start);
        assert_eq!(refresh.due(&timings), Some(start + ms(2000)));
        // Another change moves the quiet period, not the first change.
        refresh.changed(start + ms(1500));
        assert_eq!(refresh.due(&timings), Some(start + ms(3500)));
        refresh.attempt(start + ms(3500));
        assert!(!refresh.pending());
        assert_eq!(refresh.due(&timings), None);
    }

    #[test]
    fn bursts_wait_out_the_minimum_interval_and_never_past_the_maximum_wait() {
        let timings = Timings::default();
        let start = Instant::now();
        let mut refresh = Refresh::default();
        refresh.changed(start);
        refresh.attempt(start + ms(2000));
        // A change right after a refresh waits for the 15-second interval.
        refresh.changed(start + ms(2500));
        assert_eq!(refresh.due(&timings), Some(start + ms(17_000)));
        refresh.attempt(start + ms(17_000));
        // Continuous changes every second: quiet never comes, so the
        // 30-second bound from the first unapplied change decides.
        let first = start + ms(18_000);
        for second in 0..40 {
            refresh.changed(first + ms(second * 1000));
        }
        assert_eq!(refresh.due(&timings), Some(first + ms(30_000)), "later notifications do not restart it");
    }

    #[test]
    fn formats_are_known_by_extension_and_a_tar_by_its_compression() {
        let cases = [
            ("README.md", Format::Markdown),
            ("a/b.PNG", Format::Image { svg: false }),
            ("logo.svg", Format::Image { svg: true }),
            ("config.json", Format::Data),
            ("ci.yml", Format::Data),
            ("Cargo.toml", Format::Data),
            ("rows.csv", Format::Table),
            ("rows.TSV", Format::Table),
            ("site.zip", Format::Archive),
            ("site.tar", Format::Archive),
            ("site.tgz", Format::Archive),
            (r"C:\w\site.tar.gz", Format::Archive),
            ("site.tar.xz", Format::Archive),
            ("site.tar.zst", Format::Archive),
            ("notes.gz", Format::Text),
            ("manual.pdf", Format::Pdf),
            ("clip.mp4", Format::Video),
            ("clip.webm", Format::Video),
            ("song.flac", Format::Audio),
            ("song.mp3", Format::Audio),
            ("main.rs", Format::Text),
            ("Makefile", Format::Text),
        ];
        for (path, format) in cases {
            assert_eq!(format_of(path), format, "{path}");
        }
        // Every format but plain text draws in Preview; data files and
        // tables open in Source, archives, PDFs and media in Preview, from
        // what the daemon makes of them.
        let drawn: Vec<&str> = cases.iter().filter(|(_, format)| !format.previews()).map(|(path, _)| *path).collect();
        assert_eq!(drawn, ["notes.gz", "main.rs", "Makefile"]);
        let formatted: Vec<&str> =
            cases.iter().filter(|(_, format)| format.formatted()).map(|(path, _)| *path).collect();
        assert_eq!(formatted[..5], ["config.json", "ci.yml", "Cargo.toml", "rows.csv", "rows.TSV"]);
        assert!(formatted[5..].iter().all(|path| format_of(path) == Format::Archive), "{formatted:?}");
        let remote: Vec<&str> = cases.iter().filter(|(_, format)| format.remote()).map(|(path, _)| *path).collect();
        assert_eq!(remote.len(), 11, "six archives, a PDF, two videos and two audio files: {remote:?}");
        let opened: Vec<&str> =
            cases.iter().filter(|(_, format)| format.opens_in_preview()).map(|(path, _)| *path).collect();
        assert_eq!(opened[..3], ["README.md", "a/b.PNG", "logo.svg"]);
        assert_eq!(opened[3..], remote[..]);
        assert!(Format::Data.folds() && Format::Archive.folds() && !Format::Table.folds());
    }

    #[test]
    fn timings_validate() {
        assert!(Timings::default().validate().is_ok());
        let zero = Timings { quiet: Duration::ZERO, ..Timings::default() };
        assert!(zero.validate().is_err());
        let backwards = Timings { min_interval: ms(40_000), ..Timings::default() };
        assert!(backwards.validate().unwrap_err().contains("must not exceed"));
    }

    #[test]
    fn image_destinations_resolve_inside_the_host_and_urls_stay_external() {
        assert_eq!(
            resolve("/s/atlas/README.md", "images/checker.png", '/').as_deref(),
            Some("/s/atlas/images/checker.png")
        );
        assert_eq!(
            resolve("/s/atlas/docs/a.md", "../images/x.svg#frag", '/').as_deref(),
            Some("/s/atlas/images/x.svg")
        );
        assert_eq!(resolve("/s/a.md", "./my%20pic.png", '/').as_deref(), Some("/s/my pic.png"));
        assert_eq!(resolve("/a.md", "../../etc/passwd", '/'), None);
        assert_eq!(resolve(r"C:\w\a.md", "img/x.png", '\\').as_deref(), Some(r"C:\w\img\x.png"));
        assert!(external("https://example.com/badge.png") && external("data:image/png;base64,AAAA"));
        assert!(!external("images/checker.png") && !external(r"C:\w\x.png"));
    }

    fn version(sha: &[u8]) -> FileVersion {
        serde_json::from_value(serde_json::json!({
            "file": {"workspaceId": "w1", "rootId": "r1", "segments": [{"encoding": "utf8", "value": "a.md"}]},
            "revision": "rev1", "length": "3", "sha256": scryne_protocol::types::Digest::of(sha).hex(),
            "modifiedAt": null, "mediaType": "text/markdown", "kind": "text", "encodingHint": "utf8",
            "lineEndings": "lf", "nativeId": null, "consistency": "checked"
        }))
        .unwrap()
    }

    #[test]
    fn preview_rows_map_to_source_and_stale_targets_are_refused() {
        let text = "# Notes\n\n- [ ] first\n- [x] second\n\n![pic](p.png)\n\nlast line\n";
        let mut doc = Document::new('/');
        doc.publish(Content::new(version(text.as_bytes()), text.as_bytes().to_vec()), None);
        let rendered = markdown::render(text, 40, &crate::tui::style::Styles::terminal(false));
        let rows = doc.rows(&rendered);
        // The image has no picture yet: a note, then its alt text.
        assert!(rows.iter().any(|row| matches!(row, Row::Note { text, .. } if text == "rendering…")));
        let first = text.find("first").unwrap();
        let row = Document::row_at(&rendered, &rows, first);
        let target = doc.target_at(&rendered, &rows, row).unwrap();
        assert!(matches!(target.kind, Kind::Task { checked: false, .. }));
        assert_eq!(doc.check(&target), Ok(text.find("[ ]").unwrap()..text.find("[ ]").unwrap() + 3));
        assert!(Document::row_offset(&rendered, &rows, row).unwrap() <= first);
        // The file changes: the old target is refused, not moved.
        let moved = format!("# Notes\n\nnew paragraph\n\n{}", &text[9..]);
        doc.publish(Content::new(version(moved.as_bytes()), moved.into_bytes()), None);
        assert!(doc.check(&target).unwrap_err().contains("changed since"));
        // A failed picture shows its reason and keeps its fallback.
        let key = visual_key(&Embed::Image { dest: "p.png".into(), alt: "pic".into() });
        doc.pictures.insert(key, ("s".into(), Slot::Failed("no such file".into())));
        let rows = doc.rows(&rendered);
        let note = rows.iter().position(|row| matches!(row, Row::Note { text, .. } if text == "no such file")).unwrap();
        assert!(matches!(rows[note + 1], Row::Fallback { line: 0, .. }));
    }

    #[test]
    fn a_code_block_or_table_wider_than_the_layout_has_a_bar_row_under_it_and_a_new_layout_resets_it() {
        let wide = "x".repeat(60);
        let text = format!(
            "A paragraph long enough to wrap at twenty cells.\n\n| a | b |\n| - | - |\n| 1 | {wide} |\n\n```\n{wide}\nnext\n```\n\n```\nshort\n```\n"
        );
        let styles = crate::tui::style::Styles::terminal(false);
        let rendered = markdown::render(&text, 20, &styles);
        assert_eq!(rendered.width, 20);
        let wide_blocks = rendered.wide();
        assert_eq!(wide_blocks.len(), 2, "the table and the wide code block; prose wraps: {wide_blocks:?}");
        let mut doc = Document::new('/');
        let rows = doc.rows(&rendered);
        let bars: Vec<usize> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Bar { block, .. } => Some(*block),
                _ => None,
            })
            .collect();
        assert_eq!(bars, wide_blocks.keys().copied().collect::<Vec<_>>(), "one bar per wide block");
        for (at, row) in rows.iter().enumerate() {
            if let Row::Bar { piece, block } = row {
                assert_eq!(rows[at - 1], Row::Line(*piece), "right under the block's last line");
                assert_eq!(rendered.pieces[*piece].block(), Some(*block));
            }
        }
        // A new layout starts every block at its left again.
        doc.block_hscroll.insert(bars[0], 9);
        let key: DocKey = ("alpha".into(), "/s/a.md".into());
        let job = doc.job(&key, For::Preview, "1 20", None, || Work::Highlight {
            text: "".into(),
            hint: String::new(),
            styles: styles.clone(),
        });
        assert!(job.is_some());
        let done =
            Done { doc: key, what: For::Preview, stamp: "1 20".into(), outcome: Ok(Output::Preview(rendered.clone())) };
        assert!(doc.finished(done));
        assert!(doc.block_hscroll.is_empty());
    }

    #[test]
    fn jobs_are_stamped_and_late_results_dropped() {
        let key: DocKey = ("alpha".into(), "/s/a.md".into());
        let mut doc = Document::new('/');
        let work = || Work::Highlight {
            text: "a".into(),
            hint: "md".into(),
            styles: crate::tui::style::Styles::terminal(true),
        };
        let first = doc.job(&key, For::Source, "g1", None, work).unwrap();
        assert!(doc.job(&key, For::Source, "g1", None, work).is_none(), "one job per stamp");
        let second = doc.job(&key, For::Source, "g2", None, work).unwrap();
        assert!(first.cancel.cancelled(), "the older job is cancelled");
        let late =
            Done { doc: key.clone(), what: For::Source, stamp: "g1".into(), outcome: Ok(Output::Lines(Vec::new())) };
        doc.finished(late);
        assert!(doc.source.is_none(), "a late result never paints");
        let done = Done { doc: key, what: For::Source, stamp: "g2".into(), outcome: Ok(Output::Lines(Vec::new())) };
        doc.finished(done);
        assert_eq!(doc.source.as_ref().map(|made| made.stamp.as_str()), Some("g2"));
        assert!(doc.job(&second.doc, For::Source, "g2", Some("g2"), work).is_none(), "already made");
    }
}
