//! The platform web engine behind [`super::engine::PageEngine`]:
//! `gpui-webview` (`WebKitGTK` on Linux, `WKWebView` on macOS).
//!
//! Pages get no IPC handler and no custom scheme, so nothing in a page can
//! reach Scryne (spec 009 R3.5): Wry still defines `window.ipc`, and a post
//! to it goes nowhere. (Wry's Linux IPC handler would also abort the
//! process on a `file://` page.) Local pages come from [`stream`]'s
//! loopback server, which serves only while a local page is shown (see
//! [`local::showing`]). Navigation, new windows and downloads go through
//! [`super::policy`] and come back as events.
//!
//! On Linux the native page is kept for the session (R1.4): closing the
//! browser parks it hidden and blank, its web process ended, and the next
//! browser reuses it. Tearing a page down leaks `WebKit` render
//! buffers there (see [`release`]).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::{AnyView, AnyWindowHandle, App, AppContext, AsyncApp, Entity, Result, Window};
use gpui_webview::{WebView, WebViewHandle};

use super::{
    engine::{PageEngine, PageEvent, PageSetup},
    local, player,
    policy::{self, Navigation},
    stream,
};

/// Where a page's callbacks send their events: the browser that uses the
/// page now, or nowhere while it is parked. Wry may call the new-window
/// callback from any thread.
#[derive(Clone, Default)]
struct Route(Arc<Mutex<Option<async_channel::Sender<PageEvent>>>>);

impl Route {
    fn send(&self, event: PageEvent) {
        if let Some(events) = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_ref() {
            _ = events.try_send(event);
        }
    }

    fn set(&self, events: Option<async_channel::Sender<PageEvent>>) {
        *self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = events;
    }
}

/// One native page and what its callbacks share.
struct Page {
    view: Entity<WebView>,
    /// The same page, for calls that need no `App`.
    handle: WebViewHandle,
    local: LocalLoads,
    route: Route,
    /// The window the page is a child of.
    window: AnyWindowHandle,
}

struct Native {
    /// Taken when dropped.
    page: Option<Page>,
    /// Whether the page is silenced (macOS: its media was paused).
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    silenced: bool,
    cx: AsyncApp,
}

/// Which local pages a navigation may reach: a web page reaches none
/// (R3.5). A local page may go to another, and Scryne itself may go to one
/// (an opened file, Back, Forward). What the browser's current page
/// decides also tells the server what to serve (see [`local::showing`]); a
/// closing page, still loading its blank page, does not.
#[derive(Clone)]
struct LocalLoads {
    /// Which page this is: the one in use when it is [`ACTIVE`].
    id: u64,
    /// A local page Scryne itself loads next.
    pending: Rc<RefCell<Option<String>>>,
    /// When Scryne's Back or Forward was asked, until a load starts: it
    /// approves the local navigation it starts (see
    /// [`policy::history_approves`]).
    history: Rc<Cell<Option<Instant>>>,
    /// Where the main frame is.
    current: Rc<RefCell<Option<String>>>,
}

thread_local! {
    /// The [`LocalLoads::id`] of the page a browser uses now.
    static ACTIVE: Cell<u64> = const { Cell::new(0) };
}

impl LocalLoads {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            pending: Rc::default(),
            history: Rc::default(),
            current: Rc::default(),
        }
    }

    fn active(&self) -> bool {
        ACTIVE.get() == self.id
    }

    /// Whether a navigation to the local page `url` is followed.
    fn allows(&self, url: &str) -> bool {
        let ours = self.pending.borrow_mut().take_if(|pending| pending == url).is_some()
            || policy::history_approves(self.history.take(), Instant::now());
        let allowed = ours || policy::may_open_local(self.current.borrow().as_deref());
        if allowed && self.active() {
            local::approve(url);
        }
        allowed
    }

    fn started(&self, url: &str) {
        self.history.set(None);
        *self.current.borrow_mut() = Some(url.to_string());
        if self.active() {
            local::showing(Some(url));
        }
    }

    /// A browser uses this page now, from no page.
    fn claim(&self) {
        self.pending.take();
        self.history.set(None);
        self.current.take();
        ACTIVE.set(self.id);
        local::showing(None);
    }

    /// The page closes: if it was in use, nothing local is served and no
    /// refusal reported any more.
    fn release(&self) {
        self.pending.take();
        self.current.take();
        if self.active() {
            ACTIVE.set(0);
            local::showing(None);
            stream::report_to(None);
        }
    }
}

impl Native {
    fn page(&self) -> &wry::WebView {
        self.page.as_ref().expect("a live engine has its page").handle.raw()
    }
}

/// A page's own callbacks, for whichever builder makes it.
struct Callbacks {
    navigation: Box<dyn Fn(String) -> bool>,
    new_window: NewWindow,
    load: Box<dyn Fn(wry::PageLoadEvent, String)>,
    title: Box<dyn Fn(String)>,
    download: Download,
}

/// Wry's download callback: whether to save to the path it may change.
type Download = Box<dyn FnMut(String, &mut std::path::PathBuf) -> bool>;

/// Wry's new-window callback, which it may call from any thread.
type NewWindow = Box<dyn Fn(String, wry::NewWindowFeatures) -> wry::NewWindowResponse + Send + Sync>;

fn configure<'a>(builder: wry::WebViewBuilder<'a>, id: &'a str, callbacks: Callbacks) -> wry::WebViewBuilder<'a> {
    let Callbacks { navigation, new_window, load, title, download } = callbacks;
    builder
        .with_id(id)
        .with_autoplay(false)
        .with_navigation_handler(navigation)
        .with_new_window_req_handler(new_window)
        .with_on_page_load_handler(load)
        .with_document_title_changed_handler(title)
        .with_download_started_handler(download)
}

/// A page shown in `setup`'s browser, hidden until the workspace shows it:
/// the parked one when there is one for this window, else a new one.
pub(super) fn build(setup: PageSetup, window: &mut Window, cx: &mut App) -> Result<Box<dyn PageEngine>, String> {
    let PageSetup { url, events } = setup;
    let page = match parking::take(window.window_handle()) {
        Some(page) => page,
        None => new_page(window, cx)?,
    };
    page.view.read(cx).set_visible(false).map_err(|err| format!("Cannot hide the new page: {err}"))?;
    page.local.claim();
    page.route.set(Some(events.clone()));
    stream::report_to(Some(events));
    let mut native = Native { page: Some(page), silenced: false, cx: cx.to_async() };
    native.load(&url);
    Ok(Box::new(native))
}

/// A new native page, its callbacks sending to an empty [`Route`].
fn new_page(window: &mut Window, cx: &mut App) -> Result<Page, String> {
    let route = Route::default();
    let loads = LocalLoads::new();
    let (allowed, started) = (loads.clone(), loads.clone());
    let (navigation, new_window, load, title, download) =
        (route.clone(), route.clone(), route.clone(), route.clone(), route.clone());
    let callbacks = Callbacks {
        navigation: Box::new(move |url| match policy::navigation(&url) {
            Navigation::Allow if !local::is_local(&url) || allowed.allows(&url) => true,
            Navigation::Allow | Navigation::External | Navigation::Block => {
                navigation.send(PageEvent::Navigation(url));
                false
            }
        }),
        new_window: Box::new(move |url, _| {
            new_window.send(PageEvent::NewWindow(url));
            wry::NewWindowResponse::Deny
        }),
        load: Box::new(move |event, url| {
            load.send(match event {
                wry::PageLoadEvent::Started => {
                    started.started(&url);
                    PageEvent::Started(url)
                }
                wry::PageLoadEvent::Finished => PageEvent::Finished(url),
            });
        }),
        title: Box::new(move |text| title.send(PageEvent::Title(text))),
        download: Box::new(move |url, _| {
            download.send(PageEvent::Download(url));
            false
        }),
    };
    let id = uuid::Uuid::new_v4().simple().to_string();
    #[cfg(target_os = "linux")]
    let view = shared::build(&id, callbacks, window, cx);
    #[cfg(not(target_os = "linux"))]
    let view = WebView::build(configure(wry::WebViewBuilder::new(), &id, callbacks), window, cx);
    let view = view.map_err(|err| format!("Cannot start the web engine: {err}"))?;
    #[cfg(target_os = "linux")]
    report_load_failures(&view, route.clone());
    let handle = view.handle();
    Ok(Page { view: cx.new(|_| view), handle, local: loads, route, window: window.window_handle() })
}

/// One `WebKit` context for every page (Linux). `WebKitGTK` gives each
/// context its own network process, which outlives every page made with
/// it: one per page would pile up (R1.4). The context is made with the
/// first page and kept for the process, so the one network process is too.
#[cfg(target_os = "linux")]
mod shared {
    use std::{cell::RefCell, mem::ManuallyDrop};

    use gpui_kit::{App, Window};
    use gpui_webview::WebView;

    use super::{Callbacks, configure};

    thread_local! {
        // Never dropped: GTK objects may not outlive GTK at exit.
        static CONTEXT: RefCell<Option<ManuallyDrop<wry::WebContext>>> = const { RefCell::new(None) };
    }

    pub(super) fn build(id: &str, callbacks: Callbacks, window: &mut Window, cx: &mut App) -> wry::Result<WebView> {
        CONTEXT.with(|context| {
            let mut context = context.borrow_mut();
            if context.is_none() && !gtk::is_initialized_main_thread() {
                // As gpui-webview starts it, which then only drives it.
                gdk::set_allowed_backends("x11");
                gtk::init().map_err(|err| wry::Error::Io(std::io::Error::other(err)))?;
            }
            let context: &mut wry::WebContext =
                context.get_or_insert_with(|| ManuallyDrop::new(wry::WebContext::new(None)));
            WebView::build(configure(wry::WebViewBuilder::new_with_web_context(context), id, callbacks), window, cx)
        })
    }
}

/// The page closed browsers leave for the next one (Linux; see the module
/// docs). Elsewhere a closed page is released.
mod parking {
    use std::{cell::RefCell, mem::ManuallyDrop};

    use gpui_kit::{AnyView, AnyWindowHandle};

    use super::Page;

    thread_local! {
        // Never dropped: a page may not outlive GTK at exit.
        static PARKED: RefCell<Option<ManuallyDrop<Page>>> = const { RefCell::new(None) };
    }

    /// The parked page, if it is a child of `window`.
    pub(super) fn take(window: AnyWindowHandle) -> Option<Page> {
        PARKED.with(|parked| {
            let mut parked = parked.borrow_mut();
            match parked.as_ref() {
                Some(page) if page.window == window => parked.take().map(ManuallyDrop::into_inner),
                _ => None,
            }
        })
    }

    /// Keep `page` for the next browser, or hand it back when one is kept
    /// already.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) fn park(page: Page) -> Option<Page> {
        PARKED.with(|parked| {
            let mut parked = parked.borrow_mut();
            if parked.is_some() {
                return Some(page);
            }
            *parked = Some(ManuallyDrop::new(page));
            None
        })
    }

    /// The parked page's view, whether it is shown, and its address.
    pub(super) fn parked() -> Option<(AnyView, bool, String)> {
        PARKED.with(|parked| {
            let parked = parked.borrow();
            let page = parked.as_ref()?;
            let shown = super::shown(page.handle.raw());
            Some((page.view.clone().into(), shown, page.handle.raw().url().unwrap_or_default()))
        })
    }
}

/// The page a closed browser left for the next one: its view, whether it
/// is on screen, and its address (for the native probes).
pub fn parked_page() -> Option<(AnyView, bool, String)> {
    parking::parked()
}

/// `WebKitGTK`'s `load-failed`, which Wry does not report. Cancelled loads
/// (another load replaced it, or the rules stopped it) are not failures.
#[cfg(target_os = "linux")]
fn report_load_failures(page: &WebView, route: Route) {
    use webkit2gtk::{NetworkError, PolicyError, WebViewExt as _};
    use wry::WebViewExtUnix as _;
    page.raw().webview().connect_load_failed(move |_, _, url, error| {
        let cancelled =
            error.matches(NetworkError::Cancelled) || error.matches(PolicyError::FrameLoadInterruptedByPolicyChange);
        if !cancelled {
            route.send(PageEvent::Failed { url: url.to_string(), message: error.message().to_string() });
        }
        // WebKit still shows its own error page.
        false
    });
}

/// Whether the native view of `page` is on screen, as the engine says.
fn shown(page: &wry::WebView) -> bool {
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::glib::object::ObjectExt as _;
        use wry::WebViewExtUnix as _;
        page.webview().property::<bool>("visible")
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = page;
        true
    }
}

impl PageEngine for Native {
    fn load(&mut self, url: &str) {
        if local::is_local(url) {
            *self.page.as_ref().expect("a live engine has its page").local.pending.borrow_mut() = Some(url.to_string());
        }
        _ = self.page().load_url(url);
    }

    /// Without the cache, so a page's linked files are read again (R3.11).
    fn reload(&mut self) {
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::WebViewExt as _;
            use wry::WebViewExtUnix as _;
            self.page().webview().reload_bypass_cache();
        }
        #[cfg(not(target_os = "linux"))]
        {
            _ = self.page().reload();
        }
    }

    fn back(&mut self) {
        self.page.as_ref().expect("a live engine has its page").local.history.set(Some(Instant::now()));
        _ = self.page().evaluate_script("history.back();");
    }

    fn forward(&mut self) {
        self.page.as_ref().expect("a live engine has its page").local.history.set(Some(Instant::now()));
        _ = self.page().evaluate_script("history.forward();");
    }

    fn set_visible(&mut self, visible: bool, cx: &mut App) {
        let Some(page) = &self.page else { return };
        if let Err(err) = page.view.read(cx).set_visible(visible) {
            eprintln!("scryne: cannot {} the browser page: {err}", if visible { "show" } else { "hide" });
        }
    }

    fn visible(&self, cx: &App) -> bool {
        #[cfg(target_os = "linux")]
        {
            let _ = cx;
            shown(self.page())
        }
        #[cfg(not(target_os = "linux"))]
        self.page.as_ref().is_some_and(|page| page.view.read(cx).visible())
    }

    fn set_silenced(&mut self, silenced: bool) {
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::WebViewExt as _;
            use wry::WebViewExtUnix as _;
            self.page().webview().set_is_muted(silenced);
        }
        #[cfg(target_os = "macos")]
        if silenced && !self.silenced {
            use wry::WebViewExtMacOS as _;
            // Paused, Web Audio included, until the page or the owner plays
            // it again: nothing resumes on its own (R4.5).
            unsafe { self.page().webview().pauseAllMediaPlaybackWithCompletionHandler(None) };
        }
        self.silenced = silenced;
    }

    fn silenced(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::WebViewExt as _;
            use wry::WebViewExtUnix as _;
            self.page().webview().is_muted()
        }
        #[cfg(not(target_os = "linux"))]
        self.silenced
    }

    fn focus_page(&mut self, _: &mut App) {
        _ = self.page().focus();
    }

    fn release_focus(&mut self, _: &mut App) {
        _ = self.page().focus_parent();
    }

    fn evaluate(&mut self, script: &str, reply: Option<async_channel::Sender<String>>) {
        let result = match reply {
            Some(reply) => self.page().evaluate_script_with_callback(script, move |result| _ = reply.try_send(result)),
            None => self.page().evaluate_script(script),
        };
        if let Err(err) = result {
            eprintln!("scryne: cannot run a script in the browser page: {err}");
        }
    }

    fn view(&self) -> AnyView {
        self.page.as_ref().expect("a live engine has its page").view.clone().into()
    }
}

impl Drop for Native {
    /// Hide the page and stop it at once: no input, nothing covered, no
    /// sound. On Linux its web process ends and it is parked for the next
    /// browser; elsewhere it goes blank and is torn down once nothing
    /// draws it.
    fn drop(&mut self) {
        let Some(page) = self.page.take() else { return };
        page.route.set(None);
        page.local.release();
        let raw = page.handle.raw();
        _ = raw.evaluate_script(player::PAUSE_SCRIPT);
        _ = raw.set_visible(false);
        _ = raw.focus_parent();
        #[cfg(target_os = "linux")]
        let page = {
            use webkit2gtk::WebViewExt as _;
            use wry::WebViewExtUnix as _;
            // Ends the page outright: scripts, sound and its memory. (Not a
            // load of `about:blank` first: its events would reach the next
            // browser.) A new process starts with the next page loaded.
            raw.webview().terminate_web_process();
            match parking::park(page) {
                None => return,
                Some(page) => page,
            }
        };
        _ = page.handle.raw().load_url("about:blank");
        let Page { view, handle, .. } = page;
        let view = view.downgrade();
        self.cx
            .spawn(async move |cx| {
                for _ in 0..100 {
                    if view.upgrade().is_none() {
                        return release(handle, cx).await;
                    }
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                }
                // Still drawn somewhere: keep the (hidden, blank) page
                // rather than tear it down under the view.
                std::mem::forget(handle);
            })
            .detach();
    }
}

/// Drop the last handle on a page. On Linux Wry destroys the page's X11
/// window and then closes the GTK window on it from an idle callback; GDK's
/// default handler ends the process on the resulting `BadWindow`, so X
/// errors are ignored until that has run. Two descriptors of `WebKit` render
/// buffers (a dmabuf, shared memory) still stay behind per torn-down page,
/// which is why Linux parks closed pages instead; destroying that GTK
/// window here first fails a GTK assertion on Wry's foreign window.
async fn release(page: WebViewHandle, cx: &mut AsyncApp) {
    #[cfg(target_os = "linux")]
    gdk::error_trap_push();
    drop(page);
    cx.background_executor().timer(Duration::from_secs(2)).await;
    #[cfg(target_os = "linux")]
    gdk::error_trap_pop_ignored();
}
