//! `html-probe PROJECT WEB_URL SHOTS`: spec 009 Phase 04's native check of
//! saved HTML in the Browser Preview. It opens the real workspace in one
//! X11 window (use a scratch `SCRYNE_CONFIG`, `SCRYNE_STATE_DIR` and
//! `SCRYNE_OPENER`), makes a project of PROJECT (a copy of
//! `fixtures/previews/site` in PROJECT/site, with `escape.txt` a symlink
//! out of PROJECT) and checks what the pages themselves report in their
//! titles: linked CSS, scripts, an ES module, images, JSON, a refused
//! symlink escape and a missing file; Reload rereads changed linked files
//! while nothing reloads on its own; unsaved source edits show the
//! saved-file notice, saving refreshes the page, an external write waits
//! for Reload; opening again only focuses; a followed link, WebGL, a
//! self-contained page, an unreachable CDN, three.js from its CDN (needs
//! the network: reported, not checked), a web page at `WEB_URL` that tries
//! the local page's URL, the layout and close.
//!
//! `$PROBE_EXTRA` names more HTML files (colon-separated) to open and
//! report, read only, such as real mockups.
//!
//! With `$PROBE_SHOT` set (a command taking OUT and the window title),
//! steps save screenshots to SHOTS. Prints one `PASS`/`FAIL` line per
//! check and exits 0 only if all pass. Whether it looked right is a human
//! check.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{
    AnyWeakView, App, AppContext, AsyncWindowContext, Bounds, Context, Entity, WeakEntity, Window, WindowBounds,
    WindowOptions, px, size,
};
use scryne::{
    Workspace,
    documents::Documents,
    panels::{
        BROWSER_KEY, BrowserPanel,
        browser::{LoadState, Notice, local},
    },
};

const TITLE: &str = "Scryne html probe";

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
        self.wait(400, cx).await;
        let done = cx
            .background_executor()
            .spawn(async move { Command::new("python3").arg(command).arg(&out).arg(TITLE).output() })
            .await;
        match done {
            Ok(out) if out.status.success() => {}
            Ok(out) => eprintln!("html-probe: screenshot {name}: {}", String::from_utf8_lossy(&out.stderr).trim()),
            Err(err) => eprintln!("html-probe: screenshot {name}: {err}"),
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

    fn title(&self, cx: &mut AsyncWindowContext) -> String {
        self.read(cx, |b, _| b.page_title().map(|t| t.to_string()).unwrap_or_default()).unwrap_or_default()
    }

    fn loads(&self, cx: &mut AsyncWindowContext) -> usize {
        self.read(cx, |b, _| b.loads()).unwrap_or(0)
    }

    /// Wait up to `secs` for the page title to start with `prefix`.
    async fn titled(&self, prefix: &str, secs: u64, cx: &mut AsyncWindowContext) -> String {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let title = self.title(cx);
            if title.starts_with(prefix) && !title.ends_with("loading") || Instant::now() > deadline {
                return title;
            }
            self.wait(100, cx).await;
        }
    }

    fn open(&self, path: &Path, cx: &mut AsyncWindowContext) -> bool {
        self.ws(cx, |ws, window, cx| ws.open_any_file(path, window, cx).is_some()).unwrap_or(false)
    }

    /// Wait up to `secs` for a load after the first `loads`.
    async fn until_loads(&self, loads: usize, secs: u64, cx: &mut AsyncWindowContext) -> bool {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while self.loads(cx) <= loads {
            if Instant::now() > deadline {
                return false;
            }
            self.wait(100, cx).await;
        }
        true
    }

    fn shown(&self, cx: &mut AsyncWindowContext) -> bool {
        self.read(cx, |b, cx| b.native_visible(cx)).unwrap_or(false)
    }
}

const SITE_OK: &str =
    "site rev=1 css=ok img=ok svg=ok js=ok module=ok json=ok marker=v1 escape=blocked missing=404 storage=ok";

async fn run(mut p: Probe, project: PathBuf, web: String, cx: &mut AsyncWindowContext) {
    p.wait(1500, cx).await;
    let site = project.join("site");
    let index = site.join("index.html");
    p.ws(cx, |ws, window, cx| ws.create_project("html-probe", vec![project.clone()], None, window, cx));

    // Open the page as the Projects panel does.
    let opened = p.open(&index, cx);
    let title = p.titled("site rev=", 20, cx).await;
    let (url, address, file, notice) = p
        .read(cx, |b, cx| {
            (b.url().map(str::to_string), b.address().read(cx).value().to_string(), b.local_file(), b.notice().cloned())
        })
        .unwrap_or_default();
    let shown = p.shown(cx);
    p.shot("01-site", cx).await;
    p.check(
        "html.open-linked-assets",
        opened
            && title == SITE_OK
            && url.as_deref().is_some_and(local::is_local)
            && address == index.display().to_string()
            && file.as_ref() == Some(&index)
            && shown,
        format!("title={title:?} url={url:?} address={address:?} shown={shown}"),
    );
    p.check(
        "html.not-loaded-reported",
        matches!(&notice, Some(Notice::NotLoaded { message, more }) if (message.contains("outside the preview's folder") || message.contains("Missing")) && *more >= 1),
        format!("{notice:?}"),
    );

    // A linked file changed on disk: nothing reloads by itself; Reload rereads it.
    let loads = p.loads(cx);
    _ = std::fs::write(site.join("js/marker.js"), "window.MARKER = 'v2';\n");
    p.wait(2500, cx).await;
    let unchanged = p.title(cx) == SITE_OK && p.loads(cx) == loads;
    if let Some(browser) = p.browser(cx) {
        _ = cx.update(|_, cx| browser.update(cx, |b, cx| b.reload(cx)));
    }
    let reloaded = p.titled("site rev=1 css=ok img=ok svg=ok js=ok module=ok json=ok marker=v2", 15, cx).await;
    p.check(
        "html.reload-linked",
        unchanged && reloaded.contains("marker=v2"),
        format!("no_auto_reload={unchanged} after_reload={reloaded:?}"),
    );

    // Unsaved source: the notice, no reload; saving refreshes.
    let source = p.ws(cx, |ws, window, cx| ws.open_source(&index, window, cx)).flatten();
    p.wait(500, cx).await;
    let document = cx.update(|_, cx| Documents::global(cx).read(cx).get(&index)).ok().flatten();
    let docs = cx
        .update(|_, cx| Documents::global(cx).read(cx).all().filter(|doc| *doc.read(cx).path() == index).count())
        .unwrap_or(0);
    let loads = p.loads(cx);
    if let Some(doc) = &document {
        let text = cx.update(|_, cx| doc.read(cx).text(cx)).unwrap_or_default();
        let editor = cx.update(|_, cx| doc.read(cx).editor().clone()).ok();
        if let Some(editor) = editor {
            let edited = text.replace("content=\"1\"", "content=\"2\"");
            // As typing would: an edit the document sees.
            _ = cx.update(|window, cx| editor.update(cx, |e, cx| e.replace_all(edited, window, cx)));
        }
    }
    p.wait(800, cx).await;
    let notice = p.read(cx, |b, cx| b.previewing_saved(cx)).unwrap_or(false);
    // Show the notice while the page is unobstructed.
    p.ws(cx, |ws, window, cx| ws.focus_key(BROWSER_KEY, window, cx));
    p.shot("02-unsaved-notice", cx).await;
    let still = p.title(cx).starts_with("site rev=1") && p.loads(cx) == loads;
    if let Some(doc) = &document {
        _ = cx.update(|_, cx| doc.update(cx, |d, cx| d.save(cx)));
    }
    let saved = p.titled("site rev=2", 15, cx).await;
    let cleared = !p.read(cx, |b, cx| b.previewing_saved(cx)).unwrap_or(true);
    p.check(
        "html.unsaved-then-saved",
        source.is_some() && docs == 1 && notice && still && saved.starts_with("site rev=2") && cleared && p.loads(cx) == loads + 1,
        format!("source={} documents={docs} notice={notice} unchanged_while_dirty={still} after_save={saved:?} notice_cleared={cleared}", source.is_some()),
    );

    // An external write to the page: the clean buffer follows the disk, the
    // page waits for Reload.
    let loads = p.loads(cx);
    let on_disk = std::fs::read_to_string(&index).unwrap_or_default().replace("content=\"2\"", "content=\"3\"");
    _ = std::fs::write(&index, on_disk);
    p.wait(3000, cx).await;
    let buffer = document
        .as_ref()
        .is_some_and(|doc| cx.update(|_, cx| doc.read(cx).text(cx).contains("content=\"3\"")).unwrap_or(false));
    let waited = p.title(cx).starts_with("site rev=2") && p.loads(cx) == loads;
    if let Some(browser) = p.browser(cx) {
        _ = cx.update(|_, cx| browser.update(cx, |b, cx| b.reload(cx)));
    }
    let after = p.titled("site rev=3", 15, cx).await;
    p.check(
        "html.external-waits-for-reload",
        buffer && waited && after.starts_with("site rev=3"),
        format!("buffer_followed={buffer} page_waited={waited} after_reload={after:?}"),
    );

    // Opening the page again, or Preview from its source, only focuses.
    let loads = p.loads(cx);
    p.open(&index, cx);
    if let Some(source) = &source {
        _ = cx.update(|window, cx| source.update(cx, |s, cx| s.show_page(window, cx)));
    }
    p.wait(1500, cx).await;
    let focused = p.ws(cx, |ws, window, cx| ws.focused_panel(window, cx).map(|info| info.key.to_string())).flatten();
    p.check(
        "html.same-page-focuses",
        p.loads(cx) == loads && focused.as_deref() == Some(BROWSER_KEY),
        format!("loads_added={} focused={focused:?}", p.loads(cx) - loads),
    );

    // A followed relative link to HTML in a subfolder.
    p.open(&site.join("follow.html"), cx);
    let linked = p.titled("linked", 15, cx).await;
    let (file, address) =
        p.read(cx, |b, cx| (b.local_file(), b.address().read(cx).value().to_string())).unwrap_or_default();
    p.shot("03-linked", cx).await;
    let linked_path = site.join("pages/linked.html");
    p.check(
        "html.linked-page",
        linked == "linked css=ok"
            && file.as_ref() == Some(&linked_path)
            && address == linked_path.display().to_string(),
        format!("title={linked:?} file={file:?} address={address:?}"),
    );

    for (page, prefix, name, shot) in [
        ("webgl.html", "webgl=ok", "html.webgl", "04-webgl"),
        ("self-contained.html", "self-contained js=ok", "html.self-contained", "05-self-contained"),
    ] {
        p.open(&site.join(page), cx);
        let title = p.titled(prefix, 15, cx).await;
        p.shot(shot, cx).await;
        p.check(name, title.starts_with(prefix), format!("title={title:?}"));
    }

    // An unreachable CDN: the page runs and the browser stays usable.
    p.open(&site.join("cdn-offline.html"), cx);
    let title = p.titled("cdn=", 20, cx).await;
    let state = p.read(cx, |b, _| b.state().clone());
    let loads = p.loads(cx);
    if let Some(browser) = p.browser(cx) {
        _ = cx.update(|_, cx| browser.update(cx, |b, cx| b.reload(cx)));
    }
    let reloaded = p.until_loads(loads, 20, cx).await;
    let again = p.titled("cdn=", 20, cx).await;
    p.check(
        "html.cdn-unavailable",
        title == "cdn=unavailable page=ok" && state == Some(LoadState::Loaded) && again == title && reloaded,
        format!("title={title:?} state={state:?} reload_works={reloaded}"),
    );

    // three.js from its CDN: needs the network, so reported only.
    p.open(&site.join("three.html"), cx);
    let title = p.titled("three=", 25, cx).await;
    p.shot("06-three", cx).await;
    println!("INFO\thtml.three-cdn\ttitle={title:?} (three=ok needs the network)");

    // A web page given the local page's URL reads, shows and reaches nothing.
    let local_url = p.read(cx, |b, _| b.url().map(str::to_string)).flatten().unwrap_or_default();
    let target = local_url.replace("three.html", "index.html");
    let attack = format!("{web}attack.html?u={}", percent(&target));
    _ = p.ws(cx, |ws, window, cx| ws.open_url(&attack, window, cx).map(drop));
    let title = p.titled("web fetch=", 20, cx).await;
    p.wait(1500, cx).await;
    let (url, notice) = p.read(cx, |b, _| (b.url().map(str::to_string), b.notice().cloned())).unwrap_or_default();
    p.shot("07-web-page", cx).await;
    p.check(
        "html.web-page-gets-nothing",
        title == "web fetch=blocked img=blocked" && url.as_deref().is_some_and(|u| u.starts_with("http")),
        format!("title={title:?} url_after_navigation_attempt={url:?} notice={notice:?}"),
    );

    // The layout keeps the file, not this run's URL; restoring loads it again.
    p.open(&index, cx);
    p.titled("site rev=3", 15, cx).await;
    let json = p.ws(cx, |ws, _, cx| ws.layout_json(cx)).unwrap_or_default();
    let kept = json.contains("scryne.browser")
        && json.contains(&index.display().to_string())
        && !json.contains(&scryne::panels::browser::stream::origin().unwrap_or_default());
    _ = p.ws(cx, |ws, window, cx| ws.load_layout_json(&json, window, cx));
    p.wait(500, cx).await;
    p.ws(cx, |ws, window, cx| ws.focus_key(BROWSER_KEY, window, cx));
    let restored = p.titled("site rev=3", 20, cx).await;
    let file = p.read(cx, |b, _| b.local_file()).flatten();
    p.check(
        "html.restore",
        kept && restored.starts_with("site rev=3") && file.as_ref() == Some(&index),
        format!("layout_keeps_file={kept} title={restored:?} file={file:?}"),
    );

    // Extra samples (`$PROBE_EXTRA`, colon-separated HTML files, read
    // only): reported with a screenshot each, not checked.
    for (ix, extra) in
        std::env::var("PROBE_EXTRA").unwrap_or_default().split(':').filter(|path| !path.is_empty()).enumerate()
    {
        let path = PathBuf::from(extra);
        let loads = p.loads(cx);
        let opened = p.open(&path, cx);
        p.until_loads(loads, 10, cx).await;
        let deadline = Instant::now() + Duration::from_secs(20);
        while p.read(cx, |b, _| *b.state() == LoadState::Loading).unwrap_or(false) && Instant::now() < deadline {
            p.wait(200, cx).await;
        }
        p.wait(2500, cx).await;
        let (title, state, notice) = p
            .read(cx, |b, _| (b.page_title().map(|t| t.to_string()), b.state().clone(), b.notice().cloned()))
            .unwrap_or((None, LoadState::Blank, None));
        p.shot(&format!("extra-{ix}"), cx).await;
        println!(
            "INFO\thtml.extra\t{} opened={opened} state={state:?} title={title:?} notice={notice:?}",
            path.display()
        );
    }

    // Close: the page is parked hidden and blank (Linux) or released, the
    // server serves nothing more, and the app lives on.
    let view = p.read(cx, |b, _| b.engine_view().map(|v| v.downgrade())).flatten();
    let page_url = local::page_url(&index, &project).unwrap_or_default();
    p.ws(cx, |ws, window, cx| ws.close_tabs(vec![BROWSER_KEY.into()], window, cx));
    p.wait(3500, cx).await;
    let released = view.as_ref().is_some_and(|view| view.upgrade().is_none());
    let parked = scryne::panels::browser::parked_page().filter(|(parked, shown, url)| {
        !shown
            && (url.is_empty() || url == "about:blank")
            && view.as_ref().and_then(AnyWeakView::upgrade).is_some_and(|view| view.entity_id() == parked.entity_id())
    });
    let served = local::serve(&page_url, None, None).status;
    p.check(
        "html.close",
        p.browser(cx).is_none() && (released || parked.is_some()) && served == 403,
        format!("released={released} parked={} served_after_close={served}", parked.is_some()),
    );

    println!("{} checks, {} failed", p.total, p.failed);
    FAILED.store(p.failed, std::sync::atomic::Ordering::SeqCst);
    _ = cx.update(|_, cx| cx.quit());
}

/// `text` as one query value.
fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

static FAILED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(project), Some(web), Some(shots)) = (args.next(), args.next(), args.next()) else {
        eprintln!("usage: html-probe PROJECT WEB_URL SHOTS");
        std::process::exit(2);
    };
    for name in ["SCRYNE_CONFIG", "SCRYNE_STATE_DIR", "SCRYNE_OPENER"] {
        if std::env::var_os(name).is_none() {
            eprintln!("html-probe: set {name} (scratch state only)");
            std::process::exit(2);
        }
    }
    if let Some(message) = scryne::platform::x11_startup_check() {
        eprintln!("{message}");
        std::process::exit(2);
    }
    let project = PathBuf::from(project).canonicalize().expect("PROJECT exists");
    let config = scryne::config::startup();
    let shots = PathBuf::from(shots);
    scryne::platform::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        cx.set_global(config);
        scryne::init(cx);
        let options = scryne::platform::window_options(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1400.), px(860.)), cx))),
            app_id: Some("scryne-html-probe".into()),
            ..gpui_kit::component::TitleBar::window_options()
        });
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title(TITLE);
            let ws = cx.new(|cx| Workspace::new(None, window, cx));
            let probe = Probe { ws: ws.downgrade(), shots, failed: 0, total: 0 };
            window.spawn(cx, async move |cx| run(probe, project, web, cx).await).detach();
            ws
        });
        if let Err(err) = opened {
            eprintln!("html-probe: cannot open a window: {err:#}");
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
