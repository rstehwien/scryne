//! Open in default app (spec 009 R4.3–R4.4): hand a local file to the
//! platform opener with its path as a plain argument. The file on disk is
//! what opens; an unsaved buffer is neither saved nor discarded, and the
//! person is told it is not included.

use std::{ffi::OsString, path::PathBuf};

use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, Global, Result, SharedString, Task, Window};

use crate::{documents::Documents, platform};

/// The opener in place of [`platform::default_opener`], set by the
/// headless trial to a fake one.
struct Opener(OsString);
impl Global for Opener {}

/// Use `program` as the opener from now on.
pub fn set_opener(program: impl Into<OsString>, cx: &mut App) {
    cx.set_global(Opener(program.into()));
}

fn opener(cx: &App) -> OsString {
    cx.try_global::<Opener>().map_or_else(platform::default_opener, |opener| opener.0.clone())
}

/// Whether `path` has an open document with unsaved edits.
pub fn has_unsaved_edits(path: &std::path::Path, cx: &App) -> bool {
    Documents::global(cx).read(cx).get(path).is_some_and(|doc| doc.read(cx).is_dirty())
}

/// Open `path` (absolute) in its default application. With unsaved edits a
/// notification says the saved file opens. A failure is a notification
/// too, and the task's error.
pub fn open(path: PathBuf, window: &mut Window, cx: &mut App) -> Task<Result<(), SharedString>> {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().to_string());
    if has_unsaved_edits(&path, cx) {
        window.push_notification(
            format!("Opening the saved {name}: its unsaved edits in Scryne are not included and stay unsaved."),
            cx,
        );
    }
    let program = opener(cx);
    launch(name, move || platform::run_opener(&program, &path), window, cx)
}

/// Open the web page or application link `url` (absolute, with its scheme)
/// in its default application: the owner asked for it (spec 009 R3.5). A
/// failure is a notification, and the task's error.
pub fn open_url(url: String, window: &mut Window, cx: &mut App) -> Task<Result<(), SharedString>> {
    let program = opener(cx);
    launch(url.clone(), move || platform::run_opener_url(&program, &url), window, cx)
}

/// Run `opener` off the UI thread; a failure names `name`.
fn launch(
    name: String,
    opener: impl FnOnce() -> Result<(), String> + Send + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Task<Result<(), SharedString>> {
    let (tx, rx) = async_channel::bounded(1);
    // Its own thread: an opener may wait for the application it starts.
    let spawned =
        std::thread::Builder::new().name("scryne-opener".into()).spawn(move || _ = tx.send_blocking(opener()));
    window.spawn(cx, async move |cx| {
        let result = match spawned {
            Ok(_) => rx.recv().await.unwrap_or_else(|_| Err("the opener stopped without a result".into())),
            Err(err) => Err(format!("cannot start the opener: {err}")),
        };
        if let Err(err) = &result {
            let message = format!("Cannot open {name} in its default app: {err}");
            _ = cx.update(|window, cx| window.push_notification(message, cx));
        }
        result.map_err(SharedString::from)
    })
}
