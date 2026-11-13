//! `preview-probe [--auto] FIXTURES`: spec 009's native engine probe.
//!
//! FIXTURES is the folder `scripts/preview-fixtures.sh` writes. The probe opens
//! one X11 window (`XWayland` in a Wayland session) holding a `gpui-webview`
//! page, with buttons to hide/show it and to simulate an overlapping overlay
//! (the page hides beneath it). The page runs JavaScript, draws WebGL and shows
//! each media fixture, paused, in the engine's own `<video>` and `<audio>`
//! elements with their controls.
//!
//! `--auto` also plays, seeks and pauses each fixture (muted), runs every
//! check unattended, prints one `PASS`/`FAIL` line each,
//! and exits 0 only if all pass. The page reports its own results in its
//! title, so they show it ran in this window's engine. Whether it looked right
//! is still a human check: a blue triangle, and the test pattern in the videos.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use gpui_kit::{
    App, AppContext, AsyncWindowContext, Bounds, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, Stateful, StatefulInteractiveElement, Styled, WeakEntity, Window, WindowBounds,
    WindowOptions, div, prelude::FluentBuilder as _, px, rgb, size,
};
use gpui_webview::WebView;
use url::Url;

const PAGE_TIMEOUT: Duration = Duration::from_secs(60);

/// Fixtures that must fail to decode here: the corrupt file everywhere, and
/// Matroska on macOS, whose engine does not play it (spec 009 R1.3).
fn must_fail(name: &str) -> bool {
    name == "corrupt.mp4"
        || (cfg!(target_os = "macos")
            && std::path::Path::new(name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mkv")))
}

struct Check {
    ok: bool,
}

impl Check {
    fn new(name: &str, ok: bool, detail: &str) -> Self {
        println!("{}\t{name}\t{detail}", if ok { "PASS" } else { "FAIL" });
        Self { ok }
    }
}

struct Probe {
    page: Option<Entity<WebView>>,
    page_error: Option<String>,
    page_reports: Vec<String>,
    overlay: bool,
}

impl Probe {
    fn new(
        fixtures: &std::path::Path,
        auto: bool,
        reports: async_channel::Sender<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut url = Url::from_file_path(fixtures.join("probe.html")).expect("fixture paths are absolute");
        // Only the unattended run plays the media; otherwise it waits, paused.
        if auto {
            url.set_query(Some("auto"));
        }
        // The page reports in its title. Not IPC: Wry's Linux IPC handler
        // panics on a file:// page's URI.
        let builder =
            wry::WebViewBuilder::new().with_url(url.as_str()).with_document_title_changed_handler(move |title| {
                if let Some(list) = title.strip_prefix("probe ") {
                    _ = reports.try_send(list.to_string());
                }
            });
        let (page, page_error) = match WebView::build(builder, window, cx) {
            Ok(page) => (Some(cx.new(|_| page)), None),
            Err(err) => (None, Some(format!("{err}"))),
        };
        Self { page, page_error, page_reports: Vec::new(), overlay: false }
    }

    fn set_page_visible(&self, visible: bool, cx: &mut Context<Self>) -> bool {
        let Some(page) = &self.page else { return false };
        page.update(cx, |page, _| page.set_visible(visible).is_ok() && page.visible() == visible)
    }

    fn page_visible(&self, cx: &App) -> bool {
        self.page.as_ref().is_some_and(|page| page.read(cx).visible())
    }

    fn toggle_overlay(&mut self, cx: &mut Context<Self>) {
        self.overlay = !self.overlay;
        // The native page covers GPUI content on gpui-pre: hide it under overlays.
        self.set_page_visible(!self.overlay, cx);
        cx.notify();
    }
}

fn button(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded(px(4.))
        .bg(rgb(0x2f3747))
        .hover(|style| style.bg(rgb(0x3d4659)))
        .cursor_pointer()
        .child(label.into())
}

impl Render for Probe {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page_visible = self.page_visible(cx);
        let controls = div()
            .flex()
            .gap_2()
            .p_2()
            .child(button("page", if page_visible { "Hide page" } else { "Show page" }).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.set_page_visible(!page_visible, cx);
                    cx.notify();
                },
            )))
            .child(button("overlay", "Overlay").on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(cx))));
        let page = div().relative().flex_1().min_h_0().children(self.page.clone()).children(
            self.page_error
                .as_ref()
                .map(|err| div().p_2().text_color(rgb(0xff8080)).child(format!("WebView failed: {err}"))),
        );

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x1e2430))
            .text_color(rgb(0xe6e9ef))
            .child(controls)
            .child(div().px_2().child(format!("page reports: {}", self.page_reports.join(" | "))))
            .child(page)
            .when(self.overlay, |this| {
                this.child(
                    div()
                        .absolute()
                        .top(px(120.))
                        .left(px(80.))
                        .w(px(360.))
                        .p_4()
                        .rounded(px(6.))
                        .bg(rgb(0x5a3d8a))
                        .child("Overlay: the page must be hidden while this is shown. Click Overlay again."),
                )
            })
    }
}

/// The unattended run: the page's own reports, then hide/show and overlay
/// suppression. Exits the process with the result.
async fn run_auto(probe: WeakEntity<Probe>, reports: async_channel::Receiver<String>, cx: &mut AsyncWindowContext) {
    let mut checks = Vec::new();
    let page_error = probe.update(cx, |probe, _| probe.page_error.clone()).ok().flatten();
    checks.push(Check::new("page.build", page_error.is_none(), page_error.as_deref().unwrap_or("WebKit child view")));

    // Each title holds every report so far; titles may be coalesced.
    let deadline = Instant::now() + PAGE_TIMEOUT;
    let mut got: Vec<String> = Vec::new();
    while !got.iter().any(|r| r == "media:done") && Instant::now() < deadline {
        match reports.try_recv() {
            Ok(list) => got = list.split(" | ").map(str::to_string).collect(),
            Err(_) => cx.background_executor().timer(Duration::from_millis(50)).await,
        }
    }
    let _ = probe.update(cx, |probe, cx| {
        probe.page_reports.clone_from(&got);
        cx.notify();
    });
    let find = |prefix: &str| got.iter().find(|r| r.starts_with(prefix)).cloned();
    checks.push(Check::new("page.javascript", find("js:ok").is_some(), "script ran"));
    checks.push(Check::new(
        "page.webgl",
        find("webgl:ok").is_some(),
        &find("webgl:").unwrap_or_else(|| "no report".into()),
    ));
    for name in ["h264-aac.mp4", "vp9-opus.mkv", "pcm.wav", "corrupt.mp4"] {
        let report = find(&format!("media {name} ")).unwrap_or_else(|| format!("media {name} missing"));
        let outcome = report.split(' ').nth(2).unwrap_or("");
        let ok = if must_fail(name) { outcome == "error" } else { outcome == "ok" };
        checks.push(Check::new(&format!("media.{name}"), ok, &report));
    }

    let hidden = probe.update(cx, |probe, cx| probe.set_page_visible(false, cx)).unwrap_or(false);
    cx.background_executor().timer(Duration::from_millis(300)).await;
    let shown = probe.update(cx, |probe, cx| probe.set_page_visible(true, cx)).unwrap_or(false);
    checks.push(Check::new("page.hide-show", hidden && shown, "set_visible(false) then (true)"));

    let suppressed = probe
        .update(cx, |probe, cx| {
            probe.toggle_overlay(cx);
            probe.overlay && !probe.page_visible(cx)
        })
        .unwrap_or(false);
    cx.background_executor().timer(Duration::from_millis(300)).await;
    let restored = probe
        .update(cx, |probe, cx| {
            probe.toggle_overlay(cx);
            !probe.overlay && probe.page_visible(cx)
        })
        .unwrap_or(false);
    checks.push(Check::new("page.overlay-suppression", suppressed && restored, "hidden under overlay, shown after"));

    let failed = checks.iter().filter(|check| !check.ok).count();
    println!("{} checks, {failed} failed", checks.len());
    std::process::exit(i32::from(failed != 0));
}

fn main() {
    let mut auto = false;
    let mut fixtures = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--auto" => auto = true,
            _ => fixtures = Some(PathBuf::from(arg)),
        }
    }
    let Some(fixtures) = fixtures.and_then(|path| path.canonicalize().ok()) else {
        eprintln!("usage: preview-probe [--auto] FIXTURES   (see scripts/preview-fixtures.sh)");
        std::process::exit(2);
    };
    if let Some(message) = scryne::platform::x11_startup_check() {
        eprintln!("{message}");
        std::process::exit(2);
    }
    println!("platform\t{}\t{}", std::env::consts::OS, std::env::var("XDG_SESSION_TYPE").unwrap_or_default());

    scryne::platform::application().run(move |cx| {
        gpui_kit::init(cx);
        let (sender, receiver) = async_channel::unbounded();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(900.), px(800.)), cx))),
            app_id: Some("scryne-preview-probe".into()),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title("Scryne preview probe");
            let probe = cx.new(|cx| Probe::new(&fixtures, auto, sender, window, cx));
            if auto {
                let weak = probe.downgrade();
                window.spawn(cx, async move |cx| run_auto(weak, receiver, cx).await).detach();
            }
            probe
        });
        if let Err(err) = opened {
            eprintln!("preview-probe: cannot open a window: {err:#}");
            std::process::exit(2);
        }
        cx.activate(true);
    });
}
