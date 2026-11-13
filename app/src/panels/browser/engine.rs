//! The narrow adapter between the Browser Preview and a web engine. The
//! panel only loads, navigates, shows, hides and focuses a page through
//! [`PageEngine`], and hears back through [`PageEvent`]s; it never sees the
//! engine's own callbacks.
//!
//! With the `previews` feature the engine is the platform's own (see
//! `native.rs`). The headless trial installs a stand-in with
//! [`set_engine`]. Without either, the panel says previews are not built in.

use std::rc::Rc;

use gpui_kit::{AnyView, App, Global, Result, Window};

/// What a page reports, in the order it happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageEvent {
    /// The main frame started loading `url`: an address, a link, a redirect.
    Started(String),
    /// The main frame finished loading `url`.
    Finished(String),
    /// Loading `url` failed: no server, no network, a TLS error.
    Failed {
        url: String,
        message: String,
    },
    Title(String),
    /// A navigation the page asked for and the rules stopped (see
    /// [`super::policy::navigation`]).
    Navigation(String),
    /// The page asked for a new window on `url`.
    NewWindow(String),
    /// The page started a download, which the preview does not save.
    Download(String),
    /// A local page, or a file it links to, was not served: why (see
    /// [`super::local::Denied`]).
    NotLoaded {
        url: String,
        message: String,
    },
}

/// One page in one native view.
pub trait PageEngine {
    /// Load `url`: an http or https address, or a local page's.
    fn load(&mut self, url: &str);
    /// Load the page again, rereading what it links to (no stale cache).
    fn reload(&mut self);
    fn back(&mut self);
    fn forward(&mut self);
    /// Show or hide the native view. Hiding keeps the page as it is.
    fn set_visible(&mut self, visible: bool, cx: &mut App);
    /// Whether the native view is shown, as the engine itself reports it.
    fn visible(&self, cx: &App) -> bool;
    /// Silence the page while it is hidden (R4.5), including sound no
    /// script pause reaches (Web Audio, media outside the document, frames):
    /// muted on Linux; on macOS all its media is paused and stays paused.
    fn set_silenced(&mut self, silenced: bool);
    /// Whether the page is silenced.
    fn silenced(&self) -> bool;
    /// Give the page keyboard focus.
    fn focus_page(&mut self, cx: &mut App);
    /// Hand keyboard focus back to the application window.
    fn release_focus(&mut self, cx: &mut App);
    /// Run `script` in the page (from Scryne: pages cannot call back).
    /// Its result, as JSON, goes to `reply` when there is one.
    fn evaluate(&mut self, script: &str, reply: Option<async_channel::Sender<String>>);
    /// The view that places the page in the panel's layout.
    fn view(&self) -> AnyView;
}

/// What an engine is built with.
pub struct PageSetup {
    /// The first page.
    pub url: String,
    /// Where it sends [`PageEvent`]s.
    pub events: async_channel::Sender<PageEvent>,
}

/// Builds an engine for a page in a window.
pub type BuildEngine = Rc<dyn Fn(PageSetup, &mut Window, &mut App) -> Result<Box<dyn PageEngine>, String>>;

struct EngineFactory(BuildEngine);
impl Global for EngineFactory {}

/// Build every later page with `build` (the headless trial's stand-in).
pub fn set_engine(build: BuildEngine, cx: &mut App) {
    cx.set_global(EngineFactory(build));
}

/// An engine for `setup`'s page: the one [`set_engine`] installed, else
/// the platform's, else an error saying previews are not built in.
pub fn build(setup: PageSetup, window: &mut Window, cx: &mut App) -> Result<Box<dyn PageEngine>, String> {
    if let Some(factory) = cx.try_global::<EngineFactory>() {
        let build = factory.0.clone();
        return build(setup, window, cx);
    }
    native(setup, window, cx)
}

#[cfg(feature = "previews")]
fn native(setup: PageSetup, window: &mut Window, cx: &mut App) -> Result<Box<dyn PageEngine>, String> {
    super::native::build(setup, window, cx)
}

#[cfg(not(feature = "previews"))]
fn native(_: PageSetup, _: &mut Window, _: &mut App) -> Result<Box<dyn PageEngine>, String> {
    Err("This Scryne is built without web previews (the `previews` feature). Open the page in your browser instead."
        .into())
}
