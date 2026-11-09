//! The platform web engine behind [`super::engine::PageEngine`]:
//! `gpui-webview` (WebKitGTK on Linux, WKWebView on macOS).
//!
//! Pages get no IPC handler, so nothing in a page can reach Scryne (spec
//! 009 R3.5): Wry still defines `window.ipc`, and a post to it goes
//! nowhere. (Wry's Linux IPC handler would also abort the process on a
//! `file://` page.) The one custom protocol is [`local`]'s, which only
//! reads files under a root Scryne opened, off the UI thread, and refuses
//! web pages. Navigation, new windows and downloads go through
//! [`super::policy`] and come back as events.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gpui_kit::*;
use gpui_webview::{WebView, WebViewHandle};

use super::{
    engine::{PageEngine, PageEvent, PageSetup},
    local,
    policy::{self, Navigation},
};

struct Native {
    view: Entity<WebView>,
    /// The same page, for calls that need no `App`. Taken when dropped.
    page: Option<WebViewHandle>,
    /// The page's id, by which its `scryne:` requests reach it.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    id: String,
    local: LocalLoads,
    cx: AsyncApp,
}

/// Which local pages a navigation may reach, and which requests get local
/// files: a web page reaches none (R3.5). A local page may go to another,
/// and Scryne itself may go to one (an opened file, Back, Forward).
#[derive(Clone, Default)]
struct LocalLoads {
    /// A local page Scryne itself loads next.
    pending: Rc<RefCell<Option<String>>>,
    /// The next local navigation is Scryne's Back or Forward.
    history: Rc<Cell<bool>>,
    /// Where the main frame is.
    current: Rc<RefCell<Option<String>>>,
    /// The local page the last allowed navigation goes to, before the main
    /// frame is there.
    approved: Rc<RefCell<Option<String>>>,
}

/// `url` without its fragment.
fn page(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

impl LocalLoads {
    /// Whether a navigation to the local page `url` is followed.
    fn allows(&self, url: &str) -> bool {
        let ours = self.pending.borrow_mut().take_if(|pending| pending == url).is_some() || self.history.replace(false);
        let allowed = ours || policy::may_open_local(self.current.borrow().as_deref());
        if allowed {
            *self.approved.borrow_mut() = Some(page(url).to_string());
        }
        allowed
    }

    /// Whether a request for the local file `url` is served: while a local
    /// page is shown, or for the page a navigation was allowed to.
    fn serves(&self, url: &str) -> bool {
        policy::may_open_local(self.current.borrow().as_deref()) || self.approved.borrow().as_deref() == Some(page(url))
    }

    fn started(&self, url: &str) {
        self.history.set(false);
        *self.current.borrow_mut() = Some(url.to_string());
    }
}

impl Native {
    fn page(&self) -> &wry::WebView {
        self.page.as_ref().expect("a live engine has its page").raw()
    }
}

/// Serves one page's `scryne:` requests.
type Serve = Rc<dyn Fn(wry::http::Request<Vec<u8>>, wry::RequestAsyncResponder)>;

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

/// A page in a new native view, hidden until the workspace shows it.
pub(super) fn build(setup: PageSetup, window: &mut Window, cx: &mut App) -> Result<Box<dyn PageEngine>, String> {
    let PageSetup { url, events } = setup;
    let sender = |events: &async_channel::Sender<PageEvent>| {
        let events = events.clone();
        move |event: PageEvent| _ = events.try_send(event)
    };
    let (navigation, new_window, load, title, download) =
        (sender(&events), sender(&events), sender(&events), sender(&events), sender(&events));
    let loads = LocalLoads::default();
    let (allowed, started, serves) = (loads.clone(), loads.clone(), loads.clone());
    let files = events.clone();
    let executor = cx.background_executor().clone();
    let serve: Serve = Rc::new(move |request, responder| {
        let header = |name: wry::http::header::HeaderName| request.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
        let url = request.uri().to_string();
        let range = header(wry::http::header::RANGE);
        // WebKit names no origin for some loads (an image): a web page
        // in the main frame gets no local file at all.
        let from = match serves.serves(&url) {
            true => header(wry::http::header::ORIGIN).or_else(|| header(wry::http::header::REFERER)),
            false => Some(serves.current.borrow().clone().unwrap_or_else(|| "about:blank".into())),
        };
        let files = files.clone();
        executor
            .spawn(async move {
                let reply = local::serve(&url, range.as_deref(), from.as_deref());
                if let Some(denied) = &reply.denied {
                    _ = files.try_send(PageEvent::NotLoaded { url: url.clone(), message: denied.message() });
                }
                let mut response = wry::http::Response::builder().status(reply.status);
                for (name, value) in reply.headers {
                    response = response.header(name, value);
                }
                match response.body(reply.body) {
                    Ok(response) => responder.respond(response),
                    Err(err) => responder.respond(wry::http::Response::builder().status(500).body(err.to_string().into_bytes()).unwrap_or_default()),
                }
            })
            .detach();
    });
    let callbacks = Callbacks {
        navigation: Box::new(move |url| match policy::navigation(&url) {
            Navigation::Allow if !local::is_local(&url) || allowed.allows(&url) => true,
            Navigation::Allow | Navigation::External | Navigation::Block => {
                navigation(PageEvent::Navigation(url));
                false
            }
        }),
        new_window: Box::new(move |url, _| {
            new_window(PageEvent::NewWindow(url));
            wry::NewWindowResponse::Deny
        }),
        load: Box::new(move |event, url| {
            load(match event {
                wry::PageLoadEvent::Started => {
                    started.started(&url);
                    PageEvent::Started(url)
                }
                wry::PageLoadEvent::Finished => PageEvent::Finished(url),
            })
        }),
        title: Box::new(move |text| title(PageEvent::Title(text))),
        download: Box::new(move |url, _| {
            download(PageEvent::Download(url));
            false
        }),
    };
    let id = uuid::Uuid::new_v4().simple().to_string();
    // The first page loads once the rules are in place.
    #[cfg(target_os = "linux")]
    let page = shared::build(&id, serve, callbacks, window, cx);
    #[cfg(not(target_os = "linux"))]
    let page = {
        let builder = wry::WebViewBuilder::new().with_asynchronous_custom_protocol(local::SCHEME.into(), move |_, request, responder| serve(request, responder));
        WebView::build(configure(builder, &id, callbacks), window, cx)
    };
    let page = page.map_err(|err| format!("Cannot start the web engine: {err}"))?;
    #[cfg(target_os = "linux")]
    report_load_failures(&page, events);
    #[cfg(not(target_os = "linux"))]
    drop(events);
    page.set_visible(false).map_err(|err| format!("Cannot hide the new page: {err}"))?;
    let handle = page.handle();
    let mut native = Native { view: cx.new(|_| page), page: Some(handle), id, local: loads, cx: cx.to_async() };
    native.load(&url);
    Ok(Box::new(native))
}

/// One WebKit context for every page (Linux). WebKitGTK gives each
/// context its own network process, which outlives every page made with
/// it: one per page would pile up as pages close (R1.4). The context is
/// made with the first page and kept for the process, so the one network
/// process is too; each page's own web process ends when the page closes.
///
/// A context has one handler per scheme, so the `scryne:` handler hands
/// each request to the page that made it, by the page's id.
#[cfg(target_os = "linux")]
mod shared {
    use std::{cell::RefCell, collections::HashMap, mem::ManuallyDrop, rc::Rc};

    use gpui_kit::*;
    use gpui_webview::WebView;

    use super::{Callbacks, Serve, configure, local};

    struct Shared {
        context: wry::WebContext,
        pages: Rc<RefCell<HashMap<String, Serve>>>,
        registered: bool,
    }

    thread_local! {
        // Never dropped: GTK objects may not outlive GTK at exit.
        static SHARED: RefCell<Option<ManuallyDrop<Shared>>> = const { RefCell::new(None) };
    }

    pub(super) fn build(id: &str, serve: Serve, callbacks: Callbacks, window: &mut Window, cx: &mut App) -> wry::Result<WebView> {
        SHARED.with(|shared| {
            let mut shared = shared.borrow_mut();
            if shared.is_none() && !gtk::is_initialized_main_thread() {
                // As gpui-webview starts it, which then only drives it.
                gdk::set_allowed_backends("x11");
                gtk::init().map_err(|err| wry::Error::Io(std::io::Error::other(err)))?;
            }
            let shared: &mut Shared = shared.get_or_insert_with(|| {
                ManuallyDrop::new(Shared { context: wry::WebContext::new(None), pages: Rc::default(), registered: false })
            });
            shared.pages.borrow_mut().insert(id.to_string(), serve);
            let mut builder = configure(wry::WebViewBuilder::new_with_web_context(&mut shared.context), id, callbacks);
            if !shared.registered {
                let pages = shared.pages.clone();
                builder = builder.with_asynchronous_custom_protocol(local::SCHEME.into(), move |page, request, responder| {
                    let serve = pages.borrow().get(page).cloned();
                    match serve {
                        Some(serve) => serve(request, responder),
                        None => responder.respond(wry::http::Response::builder().status(404).body(Vec::new()).unwrap_or_default()),
                    }
                });
            }
            let page = WebView::build(builder, window, cx);
            match &page {
                Ok(_) => shared.registered = true,
                Err(_) => drop(shared.pages.borrow_mut().remove(id)),
            }
            page
        })
    }

    /// The page `id` is gone: its requests are no longer served.
    pub(super) fn forget(id: &str) {
        SHARED.with(|shared| {
            if let Some(shared) = shared.borrow().as_ref() {
                shared.pages.borrow_mut().remove(id);
            }
        });
    }
}

/// WebKitGTK's `load-failed`, which Wry does not report. Cancelled loads
/// (another load replaced it, or the rules stopped it) are not failures.
#[cfg(target_os = "linux")]
fn report_load_failures(page: &WebView, events: async_channel::Sender<PageEvent>) {
    use webkit2gtk::{NetworkError, PolicyError, WebViewExt as _};
    use wry::WebViewExtUnix as _;
    page.raw().webview().connect_load_failed(move |_, _, url, error| {
        let cancelled = error.matches(NetworkError::Cancelled) || error.matches(PolicyError::FrameLoadInterruptedByPolicyChange);
        if !cancelled {
            _ = events.try_send(PageEvent::Failed { url: url.to_string(), message: error.message().to_string() });
        }
        // WebKit still shows its own error page.
        false
    });
}

impl PageEngine for Native {
    fn load(&mut self, url: &str) {
        if local::is_local(url) {
            *self.local.pending.borrow_mut() = Some(url.to_string());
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
        self.local.history.set(true);
        _ = self.page().evaluate_script("history.back();");
    }

    fn forward(&mut self) {
        self.local.history.set(true);
        _ = self.page().evaluate_script("history.forward();");
    }

    fn set_visible(&mut self, visible: bool, cx: &mut App) {
        if let Err(err) = self.view.read(cx).set_visible(visible) {
            eprintln!("scryne: cannot {} the browser page: {err}", if visible { "show" } else { "hide" });
        }
    }

    fn visible(&self, cx: &App) -> bool {
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::glib::object::ObjectExt as _;
            use wry::WebViewExtUnix as _;
            let _ = cx;
            self.page().webview().property::<bool>("visible")
        }
        #[cfg(not(target_os = "linux"))]
        self.view.read(cx).visible()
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
        self.view.clone().into()
    }
}

impl Drop for Native {
    /// Hide the page and stop it at once; tear it down once nothing draws
    /// it any more.
    fn drop(&mut self) {
        let Some(page) = self.page.take() else { return };
        #[cfg(target_os = "linux")]
        shared::forget(&self.id);
        _ = page.raw().set_visible(false);
        _ = page.raw().load_url("about:blank");
        let view = self.view.downgrade();
        self.cx
            .spawn(async move |cx| {
                for _ in 0..100 {
                    if view.upgrade().is_none() {
                        return release(page, cx).await;
                    }
                    cx.background_executor().timer(Duration::from_millis(100)).await;
                }
                // Still drawn somewhere: keep the (hidden, blank) page
                // rather than tear it down under the view.
                std::mem::forget(page);
            })
            .detach();
    }
}

/// Drop the last handle on a page. On Linux Wry destroys the page's X11
/// window and then closes the GTK window on it from an idle callback; GDK's
/// default handler ends the process on the resulting `BadWindow`, so X
/// errors are ignored until that has run. Two descriptors of WebKit render
/// buffers (a dmabuf, shared memory) still stay behind per closed page;
/// destroying that GTK window here first fails a GTK assertion on Wry's
/// foreign window.
async fn release(page: WebViewHandle, cx: &mut AsyncApp) {
    #[cfg(target_os = "linux")]
    gdk::error_trap_push();
    drop(page);
    cx.background_executor().timer(Duration::from_secs(2)).await;
    #[cfg(target_os = "linux")]
    gdk::error_trap_pop_ignored();
}
