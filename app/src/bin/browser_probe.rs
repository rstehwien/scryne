//! `browser-probe BASE_URL CLOSED_URL SHOTS`: spec 009 Phase 03's native
//! check of the Browser Preview. It opens the real workspace in one X11
//! window (use a scratch `SCRYNE_CONFIG`, `SCRYNE_STATE_DIR` and
//! `SCRYNE_OPENER`), opens `BASE_URL` (a local development server) in the
//! browser, and checks what the platform engine itself reports: the page
//! loads and shows, hides under the picker, a dialog, a collapsed dock and
//! another project, stays shown beside a notification, comes back without
//! reloading, does not follow links to other applications or `file:`,
//! reports a refused connection at `CLOSED_URL`, and is parked (Linux) or
//! released on close. (`WebKit` blocks
//! `window.open` without a user gesture, so new windows are only reported.)
//!
//! The pages under `BASE_URL` are `index.html` (it posts to Wry's IPC bridge,
//! which must reach nothing, and reports in its title), `mailto.html`,
//! `popup.html` and `file.html`. With `$PROBE_SHOT` set (a command taking OUT
//! and the window title), each step saves a screenshot to SHOTS. Prints one
//! `PASS`/`FAIL` line per check and exits 0 only if all pass and the app then
//! quits cleanly with a page open. Whether it looked right is a human check.

use std::{
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::component::{WindowExt as _, dock::DockPlacement};
use gpui_kit::{
    AnyWeakView, App, AppContext, AsyncWindowContext, Bounds, Context, Entity, Result, WeakEntity, Window,
    WindowBounds, WindowOptions, px, size,
};
use scryne::{
    Workspace,
    panels::{
        BROWSER_KEY, BrowserPanel,
        browser::{LoadState, Notice},
    },
};

const TITLE: &str = "Scryne browser probe";

struct Probe {
    ws: WeakEntity<Workspace>,
    shots: PathBuf,
    failed: usize,
    total: usize,
}

impl Probe {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Display) {
        println!("{}\t{name}\t{detail}", if ok { "PASS" } else { "FAIL" });
        self.total += 1;
        self.failed += usize::from(!ok);
    }

    async fn wait(&self, ms: u64, cx: &mut AsyncWindowContext) {
        cx.background_executor().timer(Duration::from_millis(ms)).await;
    }

    async fn shot(&self, name: &str, cx: &mut AsyncWindowContext) {
        let Some(command) = std::env::var_os("PROBE_SHOT") else { return };
        let out = self.shots.join(format!("{name}.png"));
        // Let the compositor catch up with the last frame.
        self.wait(400, cx).await;
        let done = cx
            .background_executor()
            .spawn(async move { Command::new("python3").arg(command).arg(&out).arg(TITLE).output() })
            .await;
        match done {
            Ok(out) if out.status.success() => {}
            Ok(out) => eprintln!("browser-probe: screenshot {name}: {}", String::from_utf8_lossy(&out.stderr).trim()),
            Err(err) => eprintln!("browser-probe: screenshot {name}: {err}"),
        }
    }

    fn ws<R>(
        &self,
        cx: &mut AsyncWindowContext,
        f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> Option<R> {
        self.ws.update_in(cx, f).ok()
    }

    fn browser(&self, cx: &mut AsyncWindowContext) -> Option<Entity<BrowserPanel>> {
        self.ws(cx, |ws, _, cx| ws.browser(cx)).flatten()
    }

    fn read<R>(&self, cx: &mut AsyncWindowContext, f: impl FnOnce(&BrowserPanel, &App) -> R) -> Option<R> {
        let browser = self.browser(cx)?;
        cx.update(|_, cx| f(browser.read(cx), cx)).ok()
    }

    fn shown(&self, cx: &mut AsyncWindowContext) -> bool {
        self.read(cx, |b, cx| b.native_visible(cx)).unwrap_or(false)
    }

    /// Whether the engine reports the page `shown` within two seconds.
    async fn shown_within(&self, shown: bool, cx: &mut AsyncWindowContext) -> bool {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if self.shown(cx) == shown {
                return true;
            }
            if Instant::now() > deadline {
                return false;
            }
            self.wait(50, cx).await;
        }
    }

    async fn until(&self, secs: u64, cx: &mut AsyncWindowContext, mut f: impl FnMut(&BrowserPanel) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            if self.read(cx, |b, _| f(b)).unwrap_or(false) {
                return true;
            }
            if Instant::now() > deadline {
                return false;
            }
            self.wait(100, cx).await;
        }
    }

    fn open(&self, url: &str, cx: &mut AsyncWindowContext) -> Result<(), String> {
        self.ws(cx, |ws, window, cx| ws.open_url(url, window, cx).map(drop))
            .unwrap_or_else(|| Err("no workspace".into()))
    }

    fn title(&self, cx: &mut AsyncWindowContext) -> String {
        self.read(cx, |b, _| b.page_title().map(|t| t.to_string()).unwrap_or_default()).unwrap_or_default()
    }

    fn loads(&self, cx: &mut AsyncWindowContext) -> usize {
        self.read(cx, |b, _| b.loads()).unwrap_or(0)
    }

    fn opened() -> String {
        std::fs::read_to_string(std::env::var("PROBE_OPENED").unwrap_or_default()).unwrap_or_default()
    }
}

async fn run(mut p: Probe, base: String, closed: String, cx: &mut AsyncWindowContext) {
    p.wait(1500, cx).await;

    // A local development server page, from the address.
    let opened = p.open(&base, cx);
    let loaded = p
        .until(20, cx, |b| *b.state() == LoadState::Loaded && b.page_title().is_some_and(|t| t.contains("posted=")))
        .await;
    let title = p.title(cx);
    let shown = p.shown_within(true, cx).await;
    p.shot("01-open", cx).await;
    p.check(
        "open.dev-server",
        opened.is_ok() && loaded && shown,
        format!("open={opened:?} loaded={loaded} shown={shown} title={title:?}"),
    );
    // The page posts to Wry's `ipc` bridge, which reaches no handler.
    p.check("page.ipc-inert", title.contains("posted=ok"), format!("the page posted twice and went on: {title:?}"));
    let loads = p.loads(cx);

    // The picker.
    p.ws(cx, |ws, window, cx| ws.open_picker(window, cx));
    let hidden = p.shown_within(false, cx).await;
    p.shot("02-picker", cx).await;
    p.ws(cx, |ws, window, cx| ws.picker().clone().update(cx, |picker, cx| picker.close(window, cx)));
    let back = p.shown_within(true, cx).await;
    p.check("overlay.picker", hidden && back, format!("hidden={hidden} back={back}"));

    // A dialog.
    p.ws(cx, |ws, window, cx| drop(ws.open_new_project(window, cx)));
    let hidden = p.shown_within(false, cx).await;
    p.shot("03-dialog", cx).await;
    _ = cx.update(|window, cx| window.close_all_dialogs(cx));
    let back = p.shown_within(true, cx).await;
    p.check("overlay.dialog", hidden && back, format!("hidden={hidden} back={back}"));

    // A notification: it stacks clear of the right dock, so the page stays.
    _ = cx.update(|window, cx| window.push_notification("A notification beside the right dock".to_string(), cx));
    let mut stayed = true;
    for _ in 0..20 {
        p.wait(50, cx).await;
        stayed &= p.shown(cx);
    }
    p.shot("04-notification", cx).await;
    _ = cx.update(|window, cx| window.clear_notifications(cx));
    let back = p.shown_within(true, cx).await;
    p.check("overlay.notification", stayed && back, format!("shown_throughout={stayed} shown_after={back}"));

    // Collapse and reveal the right dock, then resize it.
    p.ws(cx, |ws, window, cx| ws.toggle_dock(DockPlacement::Right, window, cx));
    let hidden = p.shown_within(false, cx).await;
    p.shot("05-collapsed", cx).await;
    p.ws(cx, |ws, window, cx| ws.toggle_dock(DockPlacement::Right, window, cx));
    let back = p.shown_within(true, cx).await;
    p.check("dock.collapse", hidden && back, format!("hidden={hidden} back={back}"));
    p.ws(cx, |ws, window, cx| {
        ws.dock_area().clone().update(cx, |area, cx| area.set_dock_size(DockPlacement::Right, px(520.), window, cx));
    });
    let shown = p.shown_within(true, cx).await;
    p.shot("06-resized", cx).await;
    p.check("dock.resize", shown, "dock set to 520 px; the page follows (see 06-resized.png)");

    // Focus mode: another project hides it, its own shows it, no reload.
    let owner = p.read(cx, |b, _| b.owner()).flatten();
    let other = p.ws(cx, |ws, window, cx| ws.create_project("probe-other", Vec::new(), None, window, cx));
    let was_on = p.ws(cx, |ws, _, _| ws.focus_state().on).unwrap_or(false);
    if !was_on {
        p.ws(cx, |ws, _, cx| ws.toggle_focus_mode(cx));
    }
    p.ws(cx, |ws, _, cx| ws.set_current_project(other, cx));
    let hidden = p.shown_within(false, cx).await;
    p.shot("07-other-project", cx).await;
    p.ws(cx, |ws, _, cx| ws.set_current_project(owner, cx));
    let back = p.shown_within(true, cx).await;
    if !was_on {
        p.ws(cx, |ws, _, cx| ws.toggle_focus_mode(cx));
    }
    if let Some(other) = other {
        p.ws(cx, |ws, window, cx| ws.remove_project(other, window, cx));
    }
    p.wait(500, cx).await;
    let reloaded = p.loads(cx) != loads;
    p.check(
        "project.switch",
        owner.is_some() && hidden && back && !reloaded,
        format!("owner={owner:?} hidden={hidden} back={back} reloaded={reloaded}"),
    );

    // Links to other applications and file: are not followed or launched.
    let before = Probe::opened();
    _ = p.open(&format!("{base}mailto.html"), cx);
    let offered =
        p.until(10, cx, |b| matches!(b.notice(), Some(Notice::External(url)) if url.starts_with("mailto:"))).await;
    p.wait(500, cx).await;
    let launched = Probe::opened() != before;
    p.shot("08-mailto-offered", cx).await;
    p.check("link.other-application", offered && !launched, format!("offered={offered} launched_by_itself={launched}"));

    _ = p.open(&format!("{base}file.html"), cx);
    // WebKit itself refuses a web page's file: link before the rules see it.
    let notice = p.until(5, cx, |b| matches!(b.notice(), Some(Notice::Blocked(_)))).await;
    let url = p.read(cx, |b, _| b.url().map(str::to_string)).flatten();
    p.check(
        "link.file-not-followed",
        url.as_deref().is_some_and(|u| u.starts_with("http") && u.ends_with("file.html")),
        format!("url={url:?} blocked_notice={notice}"),
    );

    _ = p.open(&format!("{base}popup.html"), cx);
    let popup = p.until(10, cx, |b| b.page_title().is_some_and(|t| t.starts_with("probe-popup opened="))).await;
    p.wait(1500, cx).await;
    let routed = Probe::opened().contains("https://example.com/from-popup");
    let title = p.title(cx);
    // WebKit's popup blocker stops window.open without a user gesture, which
    // this probe cannot make: reported, not checked.
    println!("INFO\tlink.new-window\tpage ran={popup} title={title:?}; the fake opener got the web URL: {routed}");

    // A refused connection: an error, focus kept, still usable.
    _ = p.open(&closed, cx);
    let failed = p.until(15, cx, |b| matches!(b.state(), LoadState::Failed(_))).await;
    let state = p.read(cx, |b, _| format!("{:?}", b.state())).unwrap_or_default();
    let shows = p.read(cx, |b, cx| (b.url().map(str::to_string), b.address().read(cx).value().to_string()));
    let names_it =
        shows.as_ref().is_some_and(|(url, address)| url.as_deref() == Some(closed.as_str()) && *address == closed);
    let focus_kept = cx.update(|window, cx| window.focused(cx).is_some()).unwrap_or(false);
    p.shot("09-load-failed", cx).await;
    _ = p.open(&base, cx);
    let recovered = p.until(15, cx, |b| *b.state() == LoadState::Loaded).await;
    p.check(
        "load.error",
        failed && names_it && focus_kept && recovered,
        format!("{state}; url/address={shows:?} focus_kept={focus_kept} recovered={recovered}"),
    );

    // Close: the browser goes; its native page is parked hidden and blank
    // for the next one (Linux), or released.
    let view = p.read(cx, |b, _| b.engine_view().map(|v| v.downgrade())).flatten();
    let page_id = p.read(cx, |b, _| b.engine_view().map(|v| v.entity_id())).flatten();
    p.ws(cx, |ws, window, cx| ws.close_tabs(vec![BROWSER_KEY.into()], window, cx));
    p.wait(800, cx).await;
    let gone = p.browser(cx).is_none();
    let (released, parked) = closed_page(view.as_ref());
    p.shot("10-closed", cx).await;
    // A released page is torn down in the background; the app must live through it.
    p.wait(3000, cx).await;
    p.check(
        "close.release",
        gone && (released || parked.is_some()),
        format!("panel_gone={gone} page_released={released} parked={parked:?}"),
    );

    // Opened again: the parked page (or a new one), and closed again.
    _ = p.open(&base, cx);
    let again = p.until(20, cx, |b| *b.state() == LoadState::Loaded).await;
    let shown = p.shown_within(true, cx).await;
    let reused = p.read(cx, |b, _| b.engine_view().map(|v| v.entity_id())).flatten() == page_id;
    p.shot("11-reopened", cx).await;
    p.ws(cx, |ws, window, cx| ws.close_tabs(vec![BROWSER_KEY.into()], window, cx));
    p.wait(3500, cx).await;
    p.check(
        "close.reopen",
        again && shown && p.browser(cx).is_none() && (reused || parked.is_none()),
        format!("loaded={again} shown={shown} same_page={reused}"),
    );

    // Quit the usual way with a page open: the process must end cleanly.
    _ = p.open(&base, cx);
    let open = p.until(20, cx, |b| *b.state() == LoadState::Loaded).await;
    p.check("quit.with-page", open, "quitting with the page open (exit status checked by the caller)");
    println!("{} checks, {} failed", p.total, p.failed);
    FAILED.store(p.failed, std::sync::atomic::Ordering::SeqCst);
    _ = cx.update(|_, cx| cx.quit());
}

static FAILED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(base), Some(closed), Some(shots)) = (args.next(), args.next(), args.next()) else {
        eprintln!("usage: browser-probe BASE_URL CLOSED_URL SHOTS");
        std::process::exit(2);
    };
    for name in ["SCRYNE_CONFIG", "SCRYNE_STATE_DIR", "SCRYNE_OPENER"] {
        if std::env::var_os(name).is_none() {
            eprintln!("browser-probe: set {name} (scratch state only)");
            std::process::exit(2);
        }
    }
    if let Some(message) = scryne::platform::x11_startup_check() {
        eprintln!("{message}");
        std::process::exit(2);
    }
    let config = scryne::config::startup();
    let shots = PathBuf::from(shots);
    scryne::platform::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        cx.set_global(config);
        scryne::init(cx);
        let options = scryne::platform::window_options(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1400.), px(860.)), cx))),
            app_id: Some("scryne-browser-probe".into()),
            ..gpui_kit::component::TitleBar::window_options()
        });
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title(TITLE);
            let ws = cx.new(|cx| Workspace::new(None, window, cx));
            let probe = Probe { ws: ws.downgrade(), shots, failed: 0, total: 0 };
            window.spawn(cx, async move |cx| run(probe, base, closed, cx).await).detach();
            ws
        });
        if let Err(err) = opened {
            eprintln!("browser-probe: cannot open a window: {err:#}");
            std::process::exit(2);
        }
        cx.activate(true);
    });
    let failed = FAILED.load(std::sync::atomic::Ordering::SeqCst);
    println!(
        "quit: the app returned ({})",
        if failed == usize::MAX { "before the checks ended".to_string() } else { format!("{failed} failed") }
    );
    std::process::exit(i32::from(failed != 0));
}

/// After a close: whether the page's view is gone, and else whether it is
/// the parked page, hidden and blank (no address, its web process ended,
/// or `about:blank`).
fn closed_page(view: Option<&AnyWeakView>) -> (bool, Option<String>) {
    let released = view.is_some_and(|view| view.upgrade().is_none());
    if let Some((_, shown, url)) = scryne::panels::browser::parked_page() {
        println!("INFO\tclose.parked\tshown={shown} url={url:?}");
    }
    let parked = scryne::panels::browser::parked_page()
        .filter(|(parked, shown, url)| {
            !shown
                && (url.is_empty() || url == "about:blank")
                && view.and_then(AnyWeakView::upgrade).is_some_and(|view| view.entity_id() == parked.entity_id())
        })
        .map(|(_, _, url)| url);
    (released, parked)
}
