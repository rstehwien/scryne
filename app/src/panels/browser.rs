//! Browser Preview (spec 009 R3): the one reusable web panel. It lives in
//! the right dock (the workspace keeps it there), shows one page at a time
//! and replaces it when another address opens. Its page belongs to the
//! project it was opened from (R2.4).
//!
//! A local HTML file is served from its saved contents by Scryne's
//! loopback server ([`local`], [`stream`]; R3.3–R3.6): the panel shows its path, offers its
//! source, says when that source has unsaved edits, and reloads when the
//! source is saved in Scryne (R3.11).
//!
//! A local video or audio file plays in a generated [`player`] page
//! (R4.1): it opens, reloads and restores paused, pauses whenever the page
//! hides and never resumes on its own (R4.5), and its media errors show
//! as the panel's error with Retry and Open externally (R2.3, R4.2).
//!
//! The page itself is a native view drawn over the window, which GPUI
//! cannot clip or draw over. The workspace decides every frame whether it
//! may be on screen ([`BrowserPanel::present`]); the panel only builds the
//! engine lazily, the first time a page must be drawn, and drops it on
//! close (R1.4; on Linux the engine parks the native page for reuse).

pub mod engine;
pub mod local;
#[cfg(feature = "previews")]
mod native;
#[cfg(feature = "previews")]
pub use native::parked_page;
pub mod player;
pub mod policy;
pub mod stream;

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::PopupMenuItem,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{
    AnyElement, AnyView, App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, canvas, div, prelude::FluentBuilder as _,
};

use self::{
    engine::{PageEngine, PageEvent, PageSetup},
    policy::{Navigation, NewWindow, Visibility},
};
use super::{
    BROWSER_KEY, BROWSER_PANEL, PanelKind, ScrynePanel,
    route::Media,
    tab::{self, TabFlags},
};
use crate::{
    documents::{Document, DocumentEvent, Documents},
    workspace::{self, projects::ProjectId},
};
use std::{cell::Cell, path::PathBuf, rc::Rc};

/// Where the page is in loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadState {
    /// No address yet.
    Blank,
    Loading,
    Loaded,
    Failed(String),
}

/// Something the page did that the owner should know about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The address bar held something that is not a web address.
    Invalid(String),
    /// The page asked to open another application's link: offered with
    /// Open externally, never opened on its own.
    External(String),
    /// A new window on a web page opened in the default browser.
    OpenedExternally(String),
    /// A local file or script URL the page asked for was not followed.
    Blocked(String),
    /// A download the preview did not save.
    Download(String),
    /// A local page or a file it links to was not served: missing, or
    /// outside the preview's folder (R3.4). `more` counts the later ones.
    NotLoaded { message: String, more: usize },
}

pub struct BrowserPanel {
    focus: FocusHandle,
    /// The page area. Focusing it gives the native page keyboard focus.
    page_focus: FocusHandle,
    address: Entity<InputState>,
    /// The page shown: the address opened, then wherever the page went.
    url: Option<String>,
    /// A local page restored without a URL, its file or access root gone:
    /// `(root, file)`, kept for the address bar, the layout and Retry (R2.3).
    unserved: Option<(PathBuf, PathBuf)>,
    owner: Option<ProjectId>,
    state: LoadState,
    title: Option<SharedString>,
    notice: Option<Notice>,
    engine: Option<Box<dyn PageEngine>>,
    /// Why the engine could not be built.
    engine_error: Option<String>,
    /// Main-frame loads started since the panel was made.
    loads: usize,
    /// Whether the native page was last given the keyboard.
    page_focused: bool,
    /// The address that last failed to load, until the owner loads again:
    /// the engine's own error page for it is not a new load.
    failed_url: Option<String>,
    /// What the workspace last decided (see [`Self::present`]).
    view: Visibility,
    /// The name of the owning project, while it is not shown.
    owner_name: Option<SharedString>,
    /// The open document of the local page shown, and its subscription:
    /// its unsaved edits are noted, its saves reload the page.
    page_document: Option<(Entity<Document>, Subscription)>,
    /// See [`Self::page_bounds`].
    page_bounds: Rc<Cell<Bounds<Pixels>>>,
    _events: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl BrowserPanel {
    /// An empty browser, or one that opens `url` (an http or https address)
    /// once it is drawn.
    pub fn new(url: Option<String>, owner: Option<ProjectId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let address = cx.new(|cx| {
                let input = InputState::new(window, cx).placeholder("Address: https://… or localhost:5173");
                match &url {
                    Some(url) => input.default_value(shown_address(url)),
                    None => input,
                }
            });
            let focus = cx.focus_handle();
            let page_focus = cx.focus_handle();
            let subscriptions = vec![
                cx.subscribe_in(&address, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.submit_address(window, cx);
                    }
                }),
                // Focusing the panel focuses the page, or the address bar while
                // there is none.
                cx.on_focus(&focus, window, |this: &mut Self, window, cx| this.focus_content(window, cx)),
                // A document opened or closed: maybe the local page's.
                cx.observe(&Documents::global(cx), |this: &mut Self, _, cx| this.sync_document(cx)),
            ];
            let state = if url.is_some() { LoadState::Loading } else { LoadState::Blank };
            let mut this = Self {
                focus,
                page_focus,
                address,
                url,
                unserved: None,
                owner,
                state,
                title: None,
                notice: None,
                engine: None,
                engine_error: None,
                loads: 0,
                page_focused: false,
                failed_url: None,
                view: Visibility::default(),
                owner_name: None,
                page_document: None,
                page_bounds: Rc::default(),
                _events: None,
                _subscriptions: subscriptions,
            };
            this.sync_document(cx);
            this
        })
    }

    /// Rebuild from the JSON written by `dump`: the same address (or local
    /// file and its access root) and owner, loaded again once drawn. A
    /// local file that cannot be served now keeps its path, with the reason
    /// and Retry (R2.3).
    pub fn restore(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let path = |key: &str| info.get(key).and_then(|path| path.as_str()).map(PathBuf::from);
        let owner = info.get("owner").and_then(serde_json::Value::as_u64);
        let (file, root) = if let (Some(file), Some(root)) = (path("file"), path("root")) {
            (file, root)
        } else {
            let url = info.get("url").and_then(|url| url.as_str()).and_then(|url| policy::normalize_url(url).ok());
            return Self::new(url, owner, window, cx);
        };
        match local::view_url(&file, &root) {
            Ok(url) => Self::new(Some(url), owner, window, cx),
            Err(err) => {
                let err = unserved_reason(&root, &file, err);
                let browser = Self::new(None, owner, window, cx);
                browser.update(cx, |browser, cx| {
                    browser.address.update(cx, |input, cx| input.set_value(file.display().to_string(), window, cx));
                    browser.unserved = Some((root, file));
                    browser.state = LoadState::Failed(err);
                });
                browser
            }
        }
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// The local file shown, if the page is one (see [`local`]), or the
    /// one that could not be served.
    pub fn local_file(&self) -> Option<PathBuf> {
        self.local_page().map(|(_, file)| file)
    }

    /// The access root and file of the local page.
    fn local_page(&self) -> Option<(PathBuf, PathBuf)> {
        match self.url.as_deref() {
            Some(url) => local::page_file(url),
            None => self.unserved.clone(),
        }
    }

    /// The kind of media the page plays, when it is a player page.
    pub fn media(&self) -> Option<Media> {
        self.url.as_deref().and_then(local::player_file).map(|(_, _, media)| media)
    }

    /// Whether the local page shown has unsaved edits in Scryne, so the
    /// page is its saved file (R3.6).
    pub fn previewing_saved(&self, cx: &App) -> bool {
        self.page_document.as_ref().is_some_and(|(doc, _)| doc.read(cx).is_dirty())
    }

    pub fn owner(&self) -> Option<ProjectId> {
        self.owner
    }

    pub fn state(&self) -> &LoadState {
        &self.state
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    pub fn page_title(&self) -> Option<&SharedString> {
        self.title.as_ref()
    }

    /// Main-frame loads started since the panel was made: a reveal that
    /// reloads would add one.
    pub fn loads(&self) -> usize {
        self.loads
    }

    /// Whether a native page exists.
    pub fn has_engine(&self) -> bool {
        self.engine.is_some()
    }

    /// The native page view, while there is one.
    pub fn engine_view(&self) -> Option<AnyView> {
        self.engine.as_ref().map(|engine| engine.view())
    }

    /// Where the page area was last laid out, in window coordinates: empty
    /// until it is drawn.
    pub fn page_bounds(&self) -> Bounds<Pixels> {
        self.page_bounds.get()
    }

    /// Whether the page is silenced, as it is while hidden.
    pub fn page_silenced(&self) -> bool {
        self.engine.as_ref().is_some_and(|engine| engine.silenced())
    }

    /// Whether the native view is on screen, as the engine reports it.
    pub fn native_visible(&self, cx: &App) -> bool {
        self.engine.as_ref().is_some_and(|engine| engine.visible(cx))
    }

    pub fn page_focus(&self) -> &FocusHandle {
        &self.page_focus
    }

    pub fn address(&self) -> &Entity<InputState> {
        &self.address
    }

    /// Open `url` (an http or https address, or a local page's) for
    /// `owner`, replacing the page (R3.1).
    pub fn navigate(&mut self, url: String, owner: Option<ProjectId>, window: &mut Window, cx: &mut Context<Self>) {
        self.owner = owner;
        self.unserved = None;
        self.url = Some(url.clone());
        self.state = LoadState::Loading;
        self.failed_url = None;
        self.title = None;
        self.notice = None;
        self.address.update(cx, |input, cx| input.set_value(shown_address(&url), window, cx));
        match self.engine.as_mut() {
            Some(engine) => engine.load(&url),
            // A failed engine gets another try; else it is built when drawn.
            None => self.engine_error = None,
        }
        self.sync_document(cx);
        tab::flags_changed(cx);
        cx.notify();
    }

    /// Load the page again; a local page that could not be served is
    /// tried again.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        if let Some((root, file)) = &self.unserved {
            match local::view_url(file, root) {
                Ok(url) => {
                    // The page is built for it when drawn.
                    self.unserved = None;
                    self.url = Some(url);
                    self.state = LoadState::Loading;
                    self.sync_document(cx);
                    tab::flags_changed(cx);
                }
                Err(err) => {
                    self.state = LoadState::Failed(unserved_reason(root, file, err));
                    cx.notify();
                    return;
                }
            }
        }
        match self.engine.as_mut() {
            Some(engine) => {
                self.state = LoadState::Loading;
                self.failed_url = None;
                engine.reload();
            }
            None => self.engine_error = None,
        }
        cx.notify();
    }

    /// Run `script` in the page, if there is one; its JSON result goes to
    /// `reply`. Scryne to the page only: the page cannot call back (R3.5).
    pub fn evaluate(&mut self, script: &str, reply: Option<async_channel::Sender<String>>) -> bool {
        let Some(engine) = self.engine.as_mut() else { return false };
        engine.evaluate(script, reply);
        true
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(engine) = self.engine.as_mut() {
            engine.back();
        }
        cx.notify();
    }

    pub fn forward(&mut self, cx: &mut Context<Self>) {
        if let Some(engine) = self.engine.as_mut() {
            engine.forward();
        }
        cx.notify();
    }

    /// Open the page in the default browser (R2.2's Open externally); a
    /// local page as its saved file (R4.4).
    pub fn open_externally(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.local_file() {
            crate::external::open(file, window, cx).detach();
        } else if let Some(url) = self.url.clone() {
            crate::external::open_url(url, window, cx).detach();
        }
    }

    /// Show the local page's source in the center (R2.1).
    pub fn show_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.local_file() else { return };
        window.defer(cx, move |window, cx| {
            workspace::update_workspace(window, cx, |ws, window, cx| drop(ws.open_source(&file, window, cx)));
        });
    }

    /// Show the local page's changes in the center (R2.2's text diff).
    pub fn show_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.local_file() else { return };
        window.defer(cx, move |window, cx| {
            workspace::update_workspace(window, cx, |ws, window, cx| drop(ws.open_diff(&file, window, cx)));
        });
    }

    /// Follow the open document of the local page shown, if it has one.
    fn sync_document(&mut self, cx: &mut Context<Self>) {
        let document = self.local_file().and_then(|file| Documents::global(cx).read(cx).get(&file));
        if document.as_ref().map(Entity::entity_id) == self.page_document.as_ref().map(|(doc, _)| doc.entity_id()) {
            return;
        }
        self.page_document = document.map(|doc| {
            let subscription = cx.subscribe(&doc, |this: &mut Self, _, event: &DocumentEvent, cx| match event {
                // Saved in Scryne: the preview shows it (R3.11). A change on
                // disk waits for Reload.
                DocumentEvent::Saved => this.reload(cx),
                DocumentEvent::DirtyChanged => cx.notify(),
                _ => {}
            });
            (doc, subscription)
        });
        cx.notify();
    }

    /// Open the link the page offered (see [`Notice::External`]), on the
    /// owner's action.
    pub fn open_offered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Notice::External(url) | Notice::Download(url)) = self.notice.take() {
            crate::external::open_url(url, window, cx).detach();
        }
        cx.notify();
    }

    pub fn dismiss_notice(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        cx.notify();
    }

    /// Where the workspace says the panel stands this frame (R3.7, R3.12):
    /// the native view shows only when [`Visibility::native`]. `owner_name`
    /// names the owning project while it is not shown.
    pub fn present(
        &mut self,
        view: Visibility,
        owner_name: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = Visibility { has_page: self.url.is_some(), ..view };
        let native = view.native();
        if let Some(engine) = self.engine.as_mut()
            && engine.visible(cx) != native
        {
            // Hidden media stops and the page goes silent; shown again its
            // media stays paused (R4.5).
            if !native {
                engine.evaluate(player::PAUSE_SCRIPT, None);
            }
            engine.set_silenced(!native);
            engine.set_visible(native, cx);
            // Drawn again, so the page is placed where the panel is now.
            cx.notify();
        }
        if self.view.owner_shows != view.owner_shows || self.owner_name != owner_name {
            self.owner_name = owner_name;
            cx.notify();
        }
        self.view = view;
        self.sync_page_focus(native, window, cx);
    }

    /// The panel itself was focused (by the dock, a shortcut, the picker):
    /// focus the page, or the address bar while there is none.
    fn focus_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.url.is_some() {
            self.page_focus.focus(window, cx)
        } else {
            self.address.read(cx).focus_handle(cx).focus(window, cx)
        }
    }

    /// Keyboard focus follows the page area into and out of the native
    /// page (R3.8), and only while the page is on screen. Checked every
    /// frame from [`Self::present`]: focus listeners need an active window,
    /// and a cached panel is not drawn on every focus change.
    fn sync_page_focus(&mut self, native: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window) {
            let this = cx.entity();
            window.defer(cx, move |window, cx| this.update(cx, |this, cx| this.focus_content(window, cx)));
        }
        let focused = native && self.engine.is_some() && self.page_focus.is_focused(window);
        if focused == self.page_focused {
            return;
        }
        self.page_focused = focused;
        if let Some(engine) = self.engine.as_mut() {
            if focused { engine.focus_page(cx) } else { engine.release_focus(cx) }
        }
    }

    /// The address bar's Enter: open what it holds through the workspace,
    /// which also records the project it is opened from.
    fn submit_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.address.read(cx).value().to_string();
        // A local file, as the address bar shows a local page: opened as
        // any file is, so a page comes back here.
        let path = PathBuf::from(typed.trim());
        if path.is_absolute() {
            window.defer(cx, move |window, cx| {
                workspace::update_workspace(window, cx, |ws, window, cx| drop(ws.open_any_file(&path, window, cx)));
            });
            return;
        }
        match policy::normalize_url(&typed) {
            Ok(url) => {
                window.defer(cx, move |window, cx| {
                    workspace::update_workspace(window, cx, |ws, window, cx| ws.open_url(&url, window, cx));
                });
            }
            Err(err) => {
                self.notice = Some(Notice::Invalid(err));
                cx.notify();
            }
        }
    }

    /// Build the engine for the current page when it is to be drawn.
    fn ensure_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.url.clone() else { return };
        if self.engine.is_some() || self.engine_error.is_some() {
            return;
        }
        let (events, receiver) = async_channel::unbounded();
        match engine::build(PageSetup { url, events }, window, cx) {
            Ok(engine) => {
                self.engine = Some(engine);
                // The workspace shows it on the next frame.
                window.request_animation_frame();
                self._events = Some(cx.spawn_in(window, async move |this, cx| {
                    while let Ok(event) = receiver.recv().await {
                        if this.update_in(cx, |this, window, cx| this.on_event(event, window, cx)).is_err() {
                            break;
                        }
                    }
                }));
            }
            Err(err) => {
                self.state = LoadState::Failed(err.clone());
                self.engine_error = Some(err);
            }
        }
    }

    fn on_event(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // The engine's error page for the failed address, and the end of
            // the failed load (reported at the page it stayed on).
            PageEvent::Started(url) if self.failed_url.as_ref() == Some(&url) => {}
            PageEvent::Finished(_) if self.failed_url.is_some() => {}
            PageEvent::Started(url) => {
                self.failed_url = None;
                self.loads += 1;
                self.state = LoadState::Loading;
                self.show_url(url, window, cx);
            }
            PageEvent::Finished(url) => {
                if self.state == LoadState::Loading {
                    self.state = LoadState::Loaded;
                }
                self.show_url(url, window, cx);
            }
            PageEvent::Failed { url, message } => {
                self.failed_url = Some(url.clone());
                self.state = LoadState::Failed(message);
                self.show_url(url, window, cx);
            }
            // A player page's media error (R4.2), never shown as playing.
            PageEvent::Title(title) if self.media().is_some() && player::error_message(&title).is_some() => {
                if !matches!(self.state, LoadState::Failed(_)) {
                    self.state = LoadState::Failed(player::error_message(&title).unwrap_or_default());
                }
            }
            PageEvent::Title(title) => self.title = (!title.trim().is_empty()).then(|| title.into()),
            // A player's page or media not served (missing, moved out of
            // its folder): nothing plays, so it is the page's error.
            PageEvent::NotLoaded { message, .. } if self.media().is_some() => self.state = LoadState::Failed(message),
            PageEvent::Navigation(url) => {
                self.notice = Some(match policy::navigation(&url) {
                    Navigation::External => Notice::External(url),
                    _ => Notice::Blocked(url),
                });
            }
            PageEvent::NewWindow(url) => match policy::new_window(&url) {
                NewWindow::OpenExternally => {
                    crate::external::open_url(url.clone(), window, cx).detach();
                    self.notice = Some(Notice::OpenedExternally(url));
                }
                NewWindow::Offer => self.notice = Some(Notice::External(url)),
                NewWindow::Block => self.notice = Some(Notice::Blocked(url)),
            },
            PageEvent::Download(url) => self.notice = Some(Notice::Download(url)),
            PageEvent::NotLoaded { message, .. } => {
                self.notice = Some(match self.notice.take() {
                    Some(Notice::NotLoaded { message: first, more }) => {
                        Notice::NotLoaded { message: first, more: more + 1 }
                    }
                    _ => Notice::NotLoaded { message, more: 0 },
                });
            }
        }
        cx.notify();
    }

    /// The page is at `url` now: the address bar follows unless the owner
    /// is typing in it.
    fn show_url(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if url.is_empty() || self.url.as_deref() == Some(url.as_str()) {
            return;
        }
        self.url = Some(url.clone());
        if !self.address.read(cx).focus_handle(cx).is_focused(window) {
            self.address.update(cx, |input, cx| input.set_value(shown_address(&url), window, cx));
        }
        self.sync_document(cx);
        tab::flags_changed(cx);
    }

    fn drop_engine(&mut self, cx: &mut App) {
        if let Some(mut engine) = self.engine.take() {
            engine.set_visible(false, cx);
        }
        self.page_focused = false;
        self._events = None;
    }

    fn status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let line = |text: String, color: Hsla| div().text_xs().text_color(color).truncate().child(text);
        let button = |id: &'static str, label: &'static str| Button::new(id).xsmall().ghost().label(label);
        let row = h_flex().w_full().gap_2().px_2().py_1().items_center().border_b_1().border_color(theme.border);
        let element = match (&self.notice, &self.state) {
            (Some(Notice::Invalid(err)), _) => row.child(line(err.clone(), theme.danger)),
            (Some(Notice::External(url)), _) => row
                .child(line(format!("The page wants to open {url} in another application."), theme.foreground))
                .child(
                    button("browser-open-offered", "Open externally")
                        .on_click(cx.listener(|this, _, window, cx| this.open_offered(window, cx))),
                )
                .child(
                    button("browser-dismiss", "Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx))),
                ),
            (Some(Notice::Download(url)), _) => row
                .child(line(format!("The preview does not save downloads: {url}"), theme.foreground))
                .child(
                    button("browser-open-offered", "Open externally")
                        .on_click(cx.listener(|this, _, window, cx| this.open_offered(window, cx))),
                )
                .child(
                    button("browser-dismiss", "Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx))),
                ),
            (Some(Notice::OpenedExternally(url)), _) => row
                .child(line(
                    format!("The page opened a new window: {url} opened in your browser."),
                    theme.muted_foreground,
                ))
                .child(
                    button("browser-dismiss", "Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx))),
                ),
            (Some(Notice::NotLoaded { message, more }), _) => row
                .child(line(
                    match more {
                        0 => message.clone(),
                        more => format!("{message} (and {more} more)"),
                    },
                    theme.warning,
                ))
                .child(
                    button("browser-dismiss", "Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx))),
                ),
            (Some(Notice::Blocked(url)), _) => {
                row.child(line(format!("Not followed: {url}"), theme.muted_foreground)).child(
                    button("browser-dismiss", "Dismiss")
                        .on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx))),
                )
            }
            (None, LoadState::Loading) => {
                row.child(line(format!("Loading {}…", self.shown_url()), theme.muted_foreground))
            }
            (None, LoadState::Failed(err)) => row
                .child(line(
                    // The address bar has the path; the reason must fit.
                    match (self.media(), self.local_file()) {
                        (Some(_), Some(file)) => {
                            format!("Cannot play {}: {err}", file.file_name().unwrap_or_default().to_string_lossy())
                        }
                        (None, Some(file)) if self.unserved.is_some() => {
                            format!("Could not load {}: {err}", file.file_name().unwrap_or_default().to_string_lossy())
                        }
                        _ => format!("Could not load {}: {err}", self.shown_url()),
                    },
                    theme.danger,
                ))
                .child(button("browser-retry", "Retry").on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
                .child(
                    button("browser-open-failed", "Open externally")
                        .on_click(cx.listener(|this, _, window, cx| this.open_externally(window, cx))),
                ),
            (None, LoadState::Loaded | LoadState::Blank) => return None,
        };
        Some(element.into_any_element())
    }

    /// The page's address as the panel shows it: a local page's path.
    fn shown_url(&self) -> String {
        match (&self.url, &self.unserved) {
            (Some(url), _) => shown_address(url),
            (None, Some((_, file))) => file.display().to_string(),
            (None, None) => "the page".into(),
        }
    }

    /// The note that a local page is its saved file while its source has
    /// unsaved edits (R3.6).
    fn saved_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.previewing_saved(cx) {
            return None;
        }
        let theme = cx.theme();
        let name = self
            .local_file()
            .and_then(|file| file.file_name().map(|name| name.to_string_lossy().to_string()))
            .unwrap_or_default();
        let row = h_flex()
            .id("browser-saved-notice")
            .w_full()
            .gap_2()
            .px_2()
            .py_1()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.warning)
                    .truncate()
                    .child(format!("Previewing saved file: {name} has unsaved edits")),
            )
            .child(
                Button::new("browser-saved-source")
                    .xsmall()
                    .ghost()
                    .label("Show source")
                    .on_click(cx.listener(|this, _, window, cx| this.show_source(window, cx))),
            );
        Some(row.into_any_element())
    }

    /// What the page area shows instead of the page, if anything.
    fn placeholder(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let message = |title: String, detail: &str| {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .p_6()
                .child(Icon::new(IconName::Globe).large().text_color(theme.muted_foreground))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_center().child(title))
                .child(div().text_sm().text_center().text_color(theme.muted_foreground).child(detail.to_string()))
        };
        if !self.view.owner_shows && self.url.is_some() {
            let project = self.owner_name.clone().unwrap_or_else(|| "another project".into());
            let owner = self.owner;
            let element = message(
                format!("Browser preview of {project}"),
                "Its page stays open while another project is current.",
            )
            .child(
                Button::new("browser-show-owner").small().outline().label(format!("Show {project}")).on_click(
                    move |_, window, cx| {
                        workspace::update_workspace(window, cx, |ws, _, cx| ws.set_current_project(owner, cx));
                    },
                ),
            );
            return Some(element.into_any_element());
        }
        if self.url.is_none() && self.unserved.is_none() {
            let element = message(
                "Browser preview".into(),
                "Type an http or https address above, or a running development server such as localhost:5173.",
            );
            return Some(element.into_any_element());
        }
        let err = self.engine_error.as_ref()?;
        let element = message("No web engine".into(), err).child(
            Button::new("browser-open-no-engine")
                .small()
                .outline()
                .label("Open in browser")
                .on_click(cx.listener(|this, _, window, cx| this.open_externally(window, cx))),
        );
        Some(element.into_any_element())
    }
}

/// The tab menu's own items: Open in browser, or for a local page Show
/// source, Show changes (when it has Git changes) and Open in default app.
fn menu_items(
    url: Option<String>,
) -> impl Fn(gpui_kit::component::menu::PopupMenu, &mut Window, &mut App) -> gpui_kit::component::menu::PopupMenu + 'static
{
    move |menu, _, cx| match (url.as_deref().and_then(local::page_file), url.clone()) {
        // A player: the media file has no source.
        (Some((_, file)), Some(url)) if local::player_file(&url).is_some() => {
            menu.item(super::asset::open_externally_item(file))
        }
        (Some((_, file)), _) => {
            let (source, diff) = (file.clone(), file.clone());
            menu.item(PopupMenuItem::new("Show source").on_click(move |_, window, cx| {
                let file = source.clone();
                workspace::update_workspace(window, cx, |ws, window, cx| drop(ws.open_source(&file, window, cx)));
            }))
            .when(super::ProjectsPanel::has_changes(&file, cx), |menu| {
                menu.item(PopupMenuItem::new("Show changes").on_click(move |_, window, cx| {
                    let file = diff.clone();
                    workspace::update_workspace(window, cx, |ws, window, cx| drop(ws.open_diff(&file, window, cx)));
                }))
            })
            .item(super::asset::open_externally_item(file))
        }
        (None, Some(url)) => menu.item(PopupMenuItem::new("Open in browser").on_click(move |_, window, cx| {
            crate::external::open_url(url.clone(), window, cx).detach();
        })),
        (None, None) => menu,
    }
}

/// Why a local page restored from the layout cannot be served: short,
/// as the address bar already shows its path.
fn unserved_reason(root: &std::path::Path, file: &std::path::Path, err: String) -> String {
    if !root.is_dir() {
        format!("its folder {} is gone", root.display())
    } else if !file.exists() {
        "the file is gone".into()
    } else {
        err
    }
}

/// What the address bar shows for `url`: a local page's file path, else
/// the address itself.
fn shown_address(url: &str) -> String {
    match local::page_file(url) {
        Some((_, file)) => file.display().to_string(),
        None => url.to_string(),
    }
}

impl ScrynePanel for BrowserPanel {
    fn key(&self) -> SharedString {
        BROWSER_KEY.into()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::Browser
    }
    fn label(&self, _cx: &App) -> SharedString {
        "Browser".into()
    }
    fn detail(&self, _cx: &App) -> SharedString {
        if self.url.is_some() || self.unserved.is_some() { self.shown_url().into() } else { "no page".into() }
    }
}

impl EventEmitter<PanelEvent> for BrowserPanel {}

impl Focusable for BrowserPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for BrowserPanel {
    fn panel_name(&self) -> &'static str {
        BROWSER_PANEL
    }

    /// Scryne closes it (see [`super::tab`]).
    fn closable(&self, _: &App) -> bool {
        false
    }

    /// Closed: the native page goes with it (R1.4).
    fn on_removed(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.drop_engine(cx);
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self.panel_name());
        let mut info = serde_json::json!({});
        // A local page's URL names a root for this run only: its file and
        // root are kept instead.
        match (self.local_page(), self.url.as_deref()) {
            (Some((root, file)), _) => {
                info["file"] = file.display().to_string().into();
                info["root"] = root.display().to_string().into();
            }
            (None, Some(url)) => info["url"] = url.into(),
            (None, None) => {}
        }
        if let Some(owner) = self.owner {
            info["owner"] = owner.into();
        }
        state.info = PanelInfo::panel(info);
        state
    }
}

impl Panel for BrowserPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tooltip: SharedString = self.url.as_deref().map_or_else(|| "Browser preview".into(), shown_address).into();
        let title = h_flex()
            .id(SharedString::from(format!("tab-{}", self.key())))
            .gap_1p5()
            .items_center()
            .child(Icon::new(IconName::Globe).xsmall().text_color(cx.theme().muted_foreground))
            .child(self.label(cx))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        tab::chrome(self.key(), title, TabFlags::default(), true, menu_items(self.url.clone()), cx)
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for BrowserPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.view.owner_shows {
            self.ensure_engine(window, cx);
        }
        let has_page = self.engine.is_some();
        let has_url = self.url.is_some() || self.unserved.is_some();
        // A page with a source: local, served, and not a player.
        let local = self.url.is_some() && self.local_file().is_some() && self.media().is_none();
        let icon_button = |id: &'static str, icon: IconName, tip: &'static str| {
            Button::new(id).icon(icon).xsmall().ghost().tab_stop(false).tooltip(tip)
        };
        let toolbar = h_flex()
            .w_full()
            .flex_none()
            .gap_1()
            .px_1()
            .py_1()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                icon_button("browser-back", IconName::ArrowLeft, "Back")
                    .disabled(!has_page)
                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            )
            .child(
                icon_button("browser-forward", IconName::ArrowRight, "Forward")
                    .disabled(!has_page)
                    .on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
            )
            .child(
                icon_button("browser-reload", IconName::RotateCw, "Reload")
                    .disabled(!has_url)
                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
            )
            .child(div().flex_1().min_w_0().child(Input::new(&self.address).small()))
            .when(local, |this| {
                this.child(
                    Button::new("browser-source")
                        .xsmall()
                        .ghost()
                        .tab_stop(false)
                        .label("Source")
                        .tooltip("Show the page's source")
                        .on_click(cx.listener(|this, _, window, cx| this.show_source(window, cx))),
                )
            })
            .child(
                icon_button("browser-open-externally", IconName::ExternalLink, "Open in browser")
                    .disabled(!has_url)
                    .on_click(cx.listener(|this, _, window, cx| this.open_externally(window, cx))),
            );
        let placeholder = self.placeholder(cx);
        let page = div()
            .id("browser-page")
            .track_focus(&self.page_focus)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            // A click on the native page reaches GPUI as this press: the page
            // then holds focus here too, not in the panel focused before.
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.page_focus.focus(window, cx)))
            // Where the page is, for the workspace to tell which notifications
            // reach it: drawn again when it moves.
            .child({
                let bounds = self.page_bounds.clone();
                canvas(
                    move |area, window, _| {
                        if bounds.replace(area) != area {
                            window.request_animation_frame();
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full()
            })
            .map(|this| match placeholder {
                Some(placeholder) => this.child(placeholder),
                None => this.children(self.engine.as_ref().map(|engine| engine.view())),
            });
        v_flex()
            .id("browser-panel")
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.theme().background)
            .child(toolbar)
            .children(self.saved_notice(cx))
            .children(self.status(cx))
            .child(page)
    }
}
