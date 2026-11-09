//! The platform web engine behind [`super::engine::PageEngine`]:
//! `gpui-webview` (WebKitGTK on Linux, WKWebView on macOS).
//!
//! Pages get no IPC handler and no custom protocol, so nothing in a page
//! can reach Scryne (spec 009 R3.5): Wry still defines `window.ipc`, and
//! a post to it goes nowhere. (Wry's Linux IPC handler would also abort the
//! process on a `file://` page.) Navigation, new windows and
//! downloads go through [`super::policy`] and come back as events.

use std::time::Duration;

use gpui_kit::*;
use gpui_webview::{WebView, WebViewHandle};

use super::{
    engine::{PageEngine, PageEvent, PageSetup},
    policy::{self, Navigation},
};

struct Native {
    view: Entity<WebView>,
    /// The same page, for calls that need no `App`. Taken when dropped.
    page: Option<WebViewHandle>,
    cx: AsyncApp,
}

impl Native {
    fn page(&self) -> &wry::WebView {
        self.page.as_ref().expect("a live engine has its page").raw()
    }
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
    let builder = wry::WebViewBuilder::new()
        .with_url(&url)
        .with_autoplay(false)
        .with_navigation_handler(move |url| match policy::navigation(&url) {
            Navigation::Allow => true,
            Navigation::External | Navigation::Block => {
                navigation(PageEvent::Navigation(url));
                false
            }
        })
        .with_new_window_req_handler(move |url, _| {
            new_window(PageEvent::NewWindow(url));
            wry::NewWindowResponse::Deny
        })
        .with_on_page_load_handler(move |event, url| {
            load(match event {
                wry::PageLoadEvent::Started => PageEvent::Started(url),
                wry::PageLoadEvent::Finished => PageEvent::Finished(url),
            })
        })
        .with_document_title_changed_handler(move |text| title(PageEvent::Title(text)))
        .with_download_started_handler(move |url, _| {
            download(PageEvent::Download(url));
            false
        });
    let page = WebView::build(builder, window, cx).map_err(|err| format!("Cannot start the web engine: {err}"))?;
    #[cfg(target_os = "linux")]
    report_load_failures(&page, events);
    #[cfg(not(target_os = "linux"))]
    drop(events);
    page.set_visible(false).map_err(|err| format!("Cannot hide the new page: {err}"))?;
    let handle = page.handle();
    Ok(Box::new(Native { view: cx.new(|_| page), page: Some(handle), cx: cx.to_async() }))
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
        _ = self.page().load_url(url);
    }

    fn reload(&mut self) {
        _ = self.page().reload();
    }

    fn back(&mut self) {
        _ = self.page().evaluate_script("history.back();");
    }

    fn forward(&mut self) {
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

    fn view(&self) -> AnyView {
        self.view.clone().into()
    }
}

impl Drop for Native {
    /// Hide the page and stop it at once; tear it down once nothing draws
    /// it any more.
    fn drop(&mut self) {
        let Some(page) = self.page.take() else { return };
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
/// errors are ignored until that has run.
async fn release(page: WebViewHandle, cx: &mut AsyncApp) {
    #[cfg(target_os = "linux")]
    gdk::error_trap_push();
    drop(page);
    cx.background_executor().timer(Duration::from_secs(2)).await;
    #[cfg(target_os = "linux")]
    gdk::error_trap_pop_ignored();
}
