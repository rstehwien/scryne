//! `file.preview` (protocol 0.4): a PDF's first page with its page count,
//! a video's frame with its duration, resolution and codec, and an audio
//! file's duration, codec and tags, made on the daemon with the tools on
//! its host ([`tools`]) and kept in a per-workspace cache ([`cache`]).
//! A file is a PDF by its name or first bytes ([`pdf`]); anything else is
//! asked of `ffprobe` ([`media`]). A tool the host lacks is `unsupported`
//! naming it; the daemon never installs one.

pub mod cache;
pub mod media;
pub mod pdf;
pub mod tools;

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use scryne_protocol::methods::{FilePreview, Preview, PreviewDetails};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{FileVersion, Id, Location, Revision};
use serde_json::Value;
use tokio::sync::Semaphore;

use crate::environment::Variables;
use crate::files::calls::{blocking, credit, download};
use crate::files::{Place, fs_error, limit};
use crate::platform::{self, Stamp};
use crate::server::dispatch::Context;
use crate::server::{Shared, new_id};
use cache::{Cache, Cached, Key};
use media::Kind;
use tools::{Finder, TIMEOUT, Tool, missing, run};

/// Previews made at once; later requests wait for one to finish.
const CONCURRENT: usize = 2;

/// The most bytes of `ffprobe` or `pdfinfo` output read.
const TEXT_BYTES: usize = 1024 * 1024;

/// The daemon's previews: the cache, the tools' finder, and the permits
/// that bound how many are made at once.
pub struct Previews {
    pub cache: Cache,
    finder: Finder,
    permits: Semaphore,
}

impl Previews {
    /// Previews cached in `dir`, with tools found as [`Finder::new`] finds
    /// them.
    pub fn new(dir: PathBuf, hidden: Vec<String>, own_path: Option<OsString>) -> Self {
        Self {
            cache: Cache::new(dir, cache::BUDGET),
            finder: Finder::new(hidden, own_path),
            permits: Semaphore::new(CONCURRENT),
        }
    }
}

/// The file a preview is made from, observed.
struct Subject {
    place: Place,
    version: FileVersion,
    stamp: Stamp,
    /// The file the location reaches, its links followed.
    target: PathBuf,
    pdf: bool,
}

fn unstable() -> RpcError {
    RpcError::app(ErrorKind::Unstable, "The file changed while its preview was made")
}

/// Observes `file`, checked against `expected` as `file.read` checks it.
fn subject(shared: &Shared, file: &Location, expected: Option<&Revision>) -> Result<Subject, RpcError> {
    let files = &shared.files;
    let place = files.place(shared, file)?;
    let (version, stamp) = files.current(&place, expected)?;
    let (target, mut handle) = files.opened(&place, None)?;
    if platform::stamp(&handle).ok().as_ref() != Some(&stamp) {
        return Err(unstable());
    }
    let mut head = Vec::with_capacity(8);
    (&mut handle).take(8).read_to_end(&mut head).map_err(|error| fs_error(&error, "The file"))?;
    let name = place.entry.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let pdf = pdf::is_pdf(name, &head);
    Ok(Subject { place, version, stamp, target, pdf })
}

/// Whether the file is still what [`subject`] observed: the same target at
/// the same stamp.
fn unchanged(shared: &Shared, place: &Place, target: &Path, stamp: &Stamp) -> Result<(), RpcError> {
    let (now, handle) = shared.files.opened(place, None)?;
    if now != target || platform::stamp(&handle).ok().as_ref() != Some(stamp) {
        return Err(unstable());
    }
    Ok(())
}

/// The largest image a preview sends: one `file.read` range.
fn image_bytes(shared: &Shared) -> usize {
    usize::try_from(shared.limits.file_chunk_bytes).expect("a u32 fits usize")
}

fn too_large(shared: &Shared) -> RpcError {
    limit("fileChunkBytes", shared.limits.file_chunk_bytes)
}

/// The tool's program, or `unsupported` naming it.
fn find(shared: &Shared, tool: Tool, login: &Variables) -> Result<PathBuf, RpcError> {
    shared.previews.finder.find(tool, login).ok_or_else(|| missing(tool))
}

/// A PDF's first page and its page count: from `pdfinfo` when the host
/// has it, else from the document's page tree.
async fn make_pdf(
    shared: &Arc<Shared>,
    login: &Variables,
    subject: &Subject,
    width: u32,
    height: u32,
) -> Result<Cached, RpcError> {
    let pdftoppm = find(shared, Tool::Pdftoppm, login)?;
    let path = tools::plain(&subject.target);
    let mut info = pdf::Info::default();
    if let Some(pdfinfo) = shared.previews.finder.find(Tool::Pdfinfo, login) {
        let ran = run(Tool::Pdfinfo, &pdfinfo, &[path.clone().into_os_string()], TIMEOUT, TEXT_BYTES).await?;
        if ran.code == Some(0) {
            info = pdf::info(&String::from_utf8_lossy(&ran.stdout));
        }
    }
    let mut pages = info.pages;
    if pages.is_none() {
        let place = subject.place.clone();
        pages = blocking(shared, move |shared| {
            let (_, file) = shared.files.opened(&place, None)?;
            pdf::count_pages(std::io::BufReader::new(file)).map_err(|error| fs_error(&error, "The file"))
        })
        .await?;
    }
    let args = pdf::render_args(&path, width, height, info.size);
    let ran = run(Tool::Pdftoppm, &pdftoppm, &args, TIMEOUT, image_bytes(shared)).await?;
    if ran.overflowed {
        return Err(too_large(shared));
    }
    ran.check(Tool::Pdftoppm)?;
    if ran.stdout.is_empty() {
        return Err(tools::failed(Tool::Pdftoppm, ran.code, "no page was drawn"));
    }
    Ok(Cached { details: PreviewDetails { pages, ..PreviewDetails::default() }, image: Some(ran.stdout) })
}

/// A video's frame and details, or an audio file's details.
async fn make_media(
    shared: &Arc<Shared>,
    login: &Variables,
    subject: &Subject,
    width: u32,
    height: u32,
) -> Result<Cached, RpcError> {
    let ffprobe = find(shared, Tool::Ffprobe, login)?;
    let path = tools::plain(&subject.target);
    let ran = run(Tool::Ffprobe, &ffprobe, &media::probe_args(&path), TIMEOUT, TEXT_BYTES).await?;
    let probe: Option<Value> =
        (ran.code == Some(0) && !ran.overflowed).then(|| serde_json::from_slice(&ran.stdout).ok()).flatten();
    let (kind, details) = probe
        .as_ref()
        .and_then(media::details)
        .ok_or_else(|| RpcError::app(ErrorKind::Unsupported, "Not a PDF, or a video or audio file ffprobe reads"))?;
    if kind == Kind::Audio {
        return Ok(Cached { details, image: None });
    }
    let ffmpeg = find(shared, Tool::Ffmpeg, login)?;
    let at = details.duration_ms.map_or(0, |duration| duration.0 / 10);
    let max = image_bytes(shared);
    let mut ran = run(Tool::Ffmpeg, &ffmpeg, &media::frame_args(&path, at, width, height), TIMEOUT, max).await?;
    if !ran.overflowed && (ran.code != Some(0) || ran.stdout.is_empty()) && at > 0 {
        // A duration the container overstates: the first frame instead.
        ran = run(Tool::Ffmpeg, &ffmpeg, &media::frame_args(&path, 0, width, height), TIMEOUT, max).await?;
    }
    if ran.overflowed {
        return Err(too_large(shared));
    }
    ran.check(Tool::Ffmpeg)?;
    if ran.stdout.is_empty() {
        return Err(tools::failed(Tool::Ffmpeg, ran.code, "no frame was decoded"));
    }
    Ok(Cached { details, image: Some(ran.stdout) })
}

/// Makes the preview of `subject`, at most [`CONCURRENT`] at once.
async fn make(shared: &Arc<Shared>, subject: &Subject, width: u32, height: u32) -> Result<Cached, RpcError> {
    let _permit =
        shared.previews.permits.acquire().await.map_err(|_| RpcError::app(ErrorKind::Io, "Previews are closed"))?;
    // The login environment may still be captured: wait off the async threads.
    let login = {
        let shared = Arc::clone(shared);
        tokio::task::spawn_blocking(move || shared.workspace.environment())
            .await
            .map_err(|_| RpcError::app(ErrorKind::Io, "Capturing the environment failed"))?
    };
    if subject.pdf {
        make_pdf(shared, &login, subject, width, height).await
    } else {
        make_media(shared, &login, subject, width, height).await
    }
}

/// `file.preview`: the file's version and its preview's details, with its
/// image as a download stream when it has one; from the cache when the
/// same content was previewed at the same size.
pub async fn preview(shared: &Arc<Shared>, context: &Context, params: FilePreview) -> Result<Value, RpcError> {
    let credit = credit(shared, params.credit)?;
    let (file, expected) = (params.file, params.expected_revision);
    let subject = blocking(shared, move |shared| subject(shared, &file, expected.as_ref())).await?;
    let key = Key { content: subject.version.sha256, width: params.width, height: params.height };
    let cached = blocking(shared, move |shared| Ok(shared.previews.cache.get(&key))).await?;
    let cached = if let Some(cached) = cached {
        cached
    } else {
        let made = make(shared, &subject, params.width, params.height).await?;
        let (place, target, stamp) = (subject.place.clone(), subject.target.clone(), subject.stamp.clone());
        let kept = made.clone();
        blocking(shared, move |shared| {
            unchanged(shared, &place, &target, &stamp)?;
            if let Err(error) = shared.previews.cache.put(&key, &kept) {
                crate::log!("A preview was not cached: {error}");
            }
            Ok(())
        })
        .await?;
        made
    };
    let image = match &cached.image {
        Some(bytes) if bytes.len() > image_bytes(shared) => return Err(too_large(shared)),
        Some(bytes) => {
            let charge = shared.memory.admit(u64::try_from(bytes.len()).expect("usize fits u64"))?;
            let owner = Id::new(format!("pv{}", new_id().as_str())).expect("an Id");
            Some(download(context, shared, &owner, bytes, (credit, charge))?)
        }
        None => None,
    };
    let preview = Preview { version: subject.version, details: cached.details, image };
    Ok(serde_json::to_value(&preview).expect("results serialize"))
}
