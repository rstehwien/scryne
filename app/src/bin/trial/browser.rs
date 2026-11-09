//! Spec 009 R3 (Phase 03): the Browser Preview in the right dock, with a
//! stand-in engine. The stand-in records what Scryne asks of the page
//! (loads, shows, hides, focus) and lets a check send the page's own
//! events (a failed load, a link to another application, a new window).
//! Whether the platform engine really draws, hides and takes keys is the
//! native probe's (`browser-probe`) and the owner's to see.

use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

use gpui_kit::component::{WindowExt as _, dock::DockPlacement};
use gpui_kit::*;
use scryne::{
    panels::{
        BROWSER_KEY, BrowserPanel,
        browser::{
            LoadState, Notice,
            engine::{self, PageEngine, PageEvent, PageSetup},
        },
    },
    workspace::{MoveTarget, PanelEntity},
};
use serde_json::json;

use crate::harness::*;

const AREA: &str = "browser";

/// What the stand-in engine was asked, and the page's event channel.
#[derive(Default)]
struct PageLog {
    built: usize,
    alive: usize,
    loads: Vec<String>,
    reloads: usize,
    visible: bool,
    /// Every visibility change, in order.
    shows: Vec<bool>,
    focused: usize,
    released: usize,
    events: Option<async_channel::Sender<PageEvent>>,
}

type Log = Rc<RefCell<PageLog>>;

struct FakePage;

impl Render for FakePage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().id("fake-page").size_full().bg(rgb(0x2a6df0)).child("stand-in page")
    }
}

struct FakeEngine {
    log: Log,
    view: Entity<FakePage>,
}

impl FakeEngine {
    fn load_events(&self, url: &str) {
        if let Some(events) = &self.log.borrow().events {
            _ = events.try_send(PageEvent::Started(url.to_string()));
            _ = events.try_send(PageEvent::Finished(url.to_string()));
        }
    }
}

impl PageEngine for FakeEngine {
    fn load(&mut self, url: &str) {
        self.log.borrow_mut().loads.push(url.to_string());
        self.load_events(url);
    }
    fn reload(&mut self) {
        self.log.borrow_mut().reloads += 1;
    }
    fn back(&mut self) {}
    fn forward(&mut self) {}
    fn set_visible(&mut self, visible: bool, _: &mut App) {
        let mut log = self.log.borrow_mut();
        log.visible = visible;
        log.shows.push(visible);
    }
    fn visible(&self, _: &App) -> bool {
        self.log.borrow().visible
    }
    fn focus_page(&mut self, _: &mut App) {
        self.log.borrow_mut().focused += 1;
    }
    fn release_focus(&mut self, _: &mut App) {
        self.log.borrow_mut().released += 1;
    }
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }
}

impl Drop for FakeEngine {
    fn drop(&mut self) {
        self.log.borrow_mut().alive -= 1;
    }
}

fn install(t: &mut Trial) -> Log {
    let log: Log = Rc::default();
    let shared = log.clone();
    t.app(|_, cx| {
        engine::set_engine(
            Rc::new(move |setup: PageSetup, _: &mut Window, cx: &mut App| {
                let engine = FakeEngine { log: shared.clone(), view: cx.new(|_| FakePage) };
                {
                    let mut log = shared.borrow_mut();
                    log.built += 1;
                    log.alive += 1;
                    log.loads.push(setup.url.clone());
                    log.events = Some(setup.events);
                }
                engine.load_events(&setup.url);
                Ok(Box::new(engine) as Box<dyn PageEngine>)
            }),
            cx,
        )
    });
    log
}

fn send(log: &Log, event: PageEvent) {
    if let Some(events) = &log.borrow().events {
        _ = events.try_send(event);
    }
}

fn browser(t: &mut Trial) -> Option<Entity<BrowserPanel>> {
    t.read(|ws, cx| ws.browser(cx))
}

fn shown(log: &Log) -> bool {
    log.borrow().visible
}

/// Whether the page is shown after settling (an overlay's focus reaches
/// the browser a frame later).
fn shown_now(t: &mut Trial, log: &Log) -> bool {
    t.settle(80);
    shown(log)
}

/// Whether the page is shown again within two seconds (a closing
/// notification or menu stays drawn until its exit animation ends).
fn shown_again(t: &mut Trial, log: &Log) -> bool {
    let log = log.clone();
    t.wait_until(Duration::from_secs(2), move |_| shown(&log)).is_some()
}

fn opener_log(log_file: &Path) -> String {
    std::fs::read_to_string(log_file).unwrap_or_default()
}

pub fn browser_section(t: &mut Trial) -> anyhow::Result<()> {
    let log = install(t);
    let dir = t.out.join("scratch/browser");
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let opened = dir.join("opened");
    let opener = fake_opener(&dir, &opened)?;
    t.app(|window, cx| {
        scryne::external::set_opener(opener.clone(), cx);
        window.clear_notifications(cx);
    });
    // Run alone (TRIAL_ONLY=browser), the baseline has not named these.
    if t.shared.agent_key.is_empty() {
        t.shared.agent_key = t.panel_by_label("agent").map(|p| p.key.to_string()).unwrap_or_default();
    }
    if t.shared.doc_key.is_empty() {
        let (key, _) = t.open_file(&t.root.join("docs/decisions.md"))?;
        t.shared.doc_key = key;
        t.shared.doc_path = t.root.join("docs/decisions.md").canonicalize()?;
    }
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    // A live project (earlier sections may leave a removed one current).
    let project = t.read(|ws, cx| {
        let projects = ws.projects().read(cx);
        ws.focus_state().current.filter(|id| projects.get(*id).is_some()).or_else(|| projects.projects().first().map(|p| p.id))
    });
    t.with_ws(|ws, _, cx| ws.set_current_project(project, cx));

    // Open a local development server address from the picker.
    t.with_ws(|ws, window, cx| ws.open_picker(window, cx));
    t.settle(100);
    let picker = t.read(|ws, _| ws.picker().clone());
    t.app(|window, cx| picker.update(cx, |p, cx| p.set_query("localhost:5173", window, cx)));
    t.settle(60);
    let offered = t.app(|_, cx| picker.read(cx).entries().first().map(|e| e.label.to_string()));
    t.app(|window, cx| picker.update(cx, |p, cx| p.confirm(0, window, cx)));
    t.settle(200);
    let first = browser(t);
    let info = t.panel(BROWSER_KEY);
    let (url, owner, state) = match &first {
        Some(b) => t.app(|_, cx| (b.read(cx).url().map(str::to_string), b.read(cx).owner(), b.read(cx).state().clone())),
        None => (None, None, LoadState::Blank),
    };
    let visible = shown_now(t, &log);
    let focused = t.focused_key();
    let shot = t.shot("browser-open");
    t.check_shot(
        "browser.open-url",
        AREA,
        "Typing localhost:5173 in the picker offers Open http://localhost:5173/; choosing it opens the Browser Preview in the right dock, owned by the current project, builds one page, loads it once and shows it, focused",
        Some(
            offered.as_deref() == Some("Open http://localhost:5173/")
                && info.as_ref().is_some_and(|i| i.placement == DockPlacement::Right)
                && url.as_deref() == Some("http://localhost:5173/")
                && owner == project
                && state == LoadState::Loaded
                && log.borrow().built == 1
                && log.borrow().loads == ["http://localhost:5173/"]
                && visible
                && focused.as_deref() == Some(BROWSER_KEY),
        ),
        json!({"picker_offered": offered, "placement": info.map(|i| format!("{:?}", i.placement)), "url": url, "owner": owner,
               "current_project": project, "state": format!("{state:?}"), "built": log.borrow().built, "loads": log.borrow().loads,
               "native_visible": visible, "focused": focused}),
        shot,
    );
    let Some(first) = first else { return Ok(()) };

    // Another address replaces the page in the same panel and engine;
    // files still open in the center, not in the browser's group.
    let second = t.with_ws(|ws, window, cx| ws.open_url("https://example.com/docs", window, cx).ok());
    t.settle(100);
    let same = second.as_ref().map(|b| b.entity_id()) == Some(first.entity_id());
    let browsers = t.panels().iter().filter(|p| matches!(p.entity, PanelEntity::Browser(_))).count();
    let doc = t.shared.doc_path.clone();
    t.with_ws(|ws, window, cx| ws.open_any_file(&doc, window, cx));
    t.settle(100);
    let doc_key = t.shared.doc_key.clone();
    let doc_area = t.panel(&doc_key).map(|p| p.placement);
    let browser_selected = t.panel(BROWSER_KEY).is_some_and(|p| p.selected);
    let still_shown = shown_now(t, &log);
    t.check(
        "browser.reuse",
        AREA,
        "Opening a second address replaces the page in the one Browser Preview (same panel, same engine, one more load); a file opened next goes to its own area (Main, or where it is already open), never the browser's dock, and the page stays shown beside it",
        Some(
            same && browsers == 1
                && log.borrow().built == 1
                && log.borrow().loads == ["http://localhost:5173/", "https://example.com/docs"]
                && doc_area.is_some_and(|area| area != DockPlacement::Right)
                && browser_selected
                && still_shown,
        ),
        json!({"same_panel": same, "browser_panels": browsers, "built": log.borrow().built, "loads": log.borrow().loads,
               "doc_area": doc_area.map(|p| format!("{p:?}")), "browser_selected": browser_selected, "native_visible": still_shown}),
    );

    overlays(t, &log)?;
    dock_and_zoom(t, &log)?;
    projects(t, &log, &first)?;
    keys(t, &log, &first)?;
    errors_and_links(t, &log, &first, &opened)?;
    restore_and_close(t, &log)?;
    Ok(())
}

/// R3.7: hidden under the picker, a tab menu, a dialog and a notification;
/// back when they close, with no reload.
fn overlays(t: &mut Trial, log: &Log) -> anyhow::Result<()> {
    let loads = log.borrow().loads.len();
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    let before = shown_now(t, log);

    t.with_ws(|ws, window, cx| ws.open_picker(window, cx));
    let picker = !shown_now(t, log);
    let shot = t.shot("browser-under-picker");
    let picker_ws = t.read(|ws, _| ws.picker().clone());
    t.app(|window, cx| picker_ws.update(cx, |p, cx| p.close(window, cx)));
    let after_picker = shown_now(t, log);

    // The agent's tab menu, by a right click on its title.
    let tab = crate::layout::terminal_tab(t, &agent);
    let menu = match tab {
        Some(tab) => {
            let at = center(tab.bounds());
            let m = Modifiers::default();
            t.mouse(PlatformInput::MouseMove(MouseMoveEvent { position: at, pressed_button: None, modifiers: m }));
            t.mouse(PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Right, position: at, modifiers: m, click_count: 1, first_mouse: false }));
            t.mouse(PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Right, position: at, modifiers: m, click_count: 1 }));
            let open = t.app(|window, _| window.context_stack().iter().any(|c| c.contains("PopupMenu")));
            Some((open && !shown_now(t, log), t.shot("browser-under-menu")))
        }
        None => None,
    };
    t.key("escape")?;
    let after_menu = shown_again(t, log);

    let dialog = t.with_ws(|ws, window, cx| ws.open_new_project(window, cx));
    let under_dialog = !shown_now(t, log);
    t.app(|window, cx| window.close_all_dialogs(cx));
    let after_dialog = shown_again(t, log);
    drop(dialog);

    t.app(|window, cx| window.push_notification("A notification over the right dock".to_string(), cx));
    let under_note = !shown_now(t, log);
    t.app(|window, cx| window.clear_notifications(cx));
    let after_note = shown_again(t, log);
    let reloads = log.borrow().loads.len() - loads + log.borrow().reloads;

    let (menu_hidden, menu_shot) = menu.unwrap_or((false, None));
    t.check_shot(
        "browser.overlays",
        AREA,
        "The page hides while the picker, a tab menu, a dialog (New project) or a notification is open, and shows again when each closes, without reloading",
        Some(before && picker && after_picker && menu_hidden && after_menu && under_dialog && after_dialog && under_note && after_note && reloads == 0),
        json!({"shown_before": before, "hidden_under_picker": picker, "shown_after_picker": after_picker, "hidden_under_tab_menu": menu_hidden,
               "shown_after_menu": after_menu, "hidden_under_dialog": under_dialog, "shown_after_dialog": after_dialog,
               "hidden_under_notification": under_note, "shown_after_notification": after_note, "reloads": reloads,
               "menu_screenshot": menu_shot}),
        shot,
    );
    Ok(())
}

/// R3.7: hidden while its dock is collapsed or another group is zoomed,
/// and while it is not the selected tab of its group.
fn dock_and_zoom(t: &mut Trial, log: &Log) -> anyhow::Result<()> {
    let (loads, built) = (log.borrow().loads.len(), log.borrow().built);
    t.set_dock(DockPlacement::Right, false);
    let collapsed = !shown_now(t, log);
    t.set_dock(DockPlacement::Right, true);
    let revealed = shown_now(t, log);

    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);
    t.key("shift-escape")?;
    let zoomed = t.read(|ws, cx| ws.dock_area().read(cx).zoomed_group()).is_some();
    let under_zoom = !shown_now(t, log);
    t.key("shift-escape")?;
    let unzoomed = shown_now(t, log);

    // Another tab in front of it in its group: the document, moved in.
    let doc = t.shared.doc_key.clone();
    let browser_group = t.panel(BROWSER_KEY).map(|p| p.group);
    let moved = t.with_ws(|ws, window, cx| ws.move_panel_to(&doc, MoveTarget::Region(DockPlacement::Right), window, cx));
    t.settle(100);
    let behind = t.panel(BROWSER_KEY).is_some_and(|p| !p.selected) && !shown_now(t, log);
    t.focus_key(BROWSER_KEY);
    let in_front = shown_now(t, log);
    t.with_ws(|ws, window, cx| ws.move_panel_to(&doc, MoveTarget::Region(DockPlacement::Center), window, cx));
    t.settle(100);
    let same_group = t.panel(BROWSER_KEY).map(|p| p.group) == browser_group;

    t.check(
        "browser.dock-visibility",
        AREA,
        "The page hides while the right dock is collapsed, while another group is zoomed and while another tab (a file moved into its group) is in front of it, and shows again each time with the same page and no reload",
        Some(
            collapsed && revealed && zoomed && under_zoom && unzoomed && moved && behind && in_front && same_group
                && log.borrow().loads.len() == loads
                && log.borrow().built == built,
        ),
        json!({"hidden_collapsed": collapsed, "shown_revealed": revealed, "zoomed": zoomed, "hidden_zoomed": under_zoom, "shown_unzoomed": unzoomed,
               "file_moved_in": moved, "hidden_behind_tab": behind, "shown_in_front": in_front, "browser_kept_group": same_group,
               "loads": log.borrow().loads.len() - loads, "engines_built": log.borrow().built - built}),
    );

    // Dragged (moved) to Main, it goes back to the right dock with its page.
    t.with_ws(|ws, window, cx| ws.move_panel_to(BROWSER_KEY, MoveTarget::Region(DockPlacement::Center), window, cx));
    t.settle(150);
    let placement = t.panel(BROWSER_KEY).map(|p| p.placement);
    let page_kept = log.borrow().built == built && log.borrow().alive == 1;
    t.check(
        "browser.stays-docked",
        AREA,
        "Moved into Main, the Browser Preview goes back to the right dock, keeping its page (no new engine, no reload)",
        Some(placement == Some(DockPlacement::Right) && page_kept && log.borrow().loads.len() == loads),
        json!({"placement": placement.map(|p| format!("{p:?}")), "engines_built": log.borrow().built - built, "alive": log.borrow().alive,
               "loads": log.borrow().loads.len() - loads}),
    );
    Ok(())
}

/// R3.12, R2.4: in focus mode the page follows its project; switching away
/// hides it without navigation or reload, and switching back shows it.
fn projects(t: &mut Trial, log: &Log, browser: &Entity<BrowserPanel>) -> anyhow::Result<()> {
    let (loads, built) = (log.borrow().loads.len(), log.borrow().built);
    let owner = t.app(|_, cx| browser.read(cx).owner());
    let other = t.with_ws(|ws, window, cx| ws.create_project("browser-other", Vec::new(), None, window, cx));
    let was_on = t.read(|ws, _| ws.focus_state().on);
    if !was_on {
        t.with_ws(|ws, _, cx| ws.toggle_focus_mode(cx));
    }
    t.with_ws(|ws, _, cx| ws.set_current_project(owner, cx));
    let owned = shown_now(t, log);
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(other), cx));
    let away = !shown_now(t, log);
    let placeholder = t.elements().iter().any(|e| last_id(e).contains("browser-show-owner"));
    let shot = t.shot("browser-other-project");
    t.with_ws(|ws, _, cx| ws.set_current_project(owner, cx));
    let back = shown_now(t, log);
    let same_url = t.app(|_, cx| browser.read(cx).url().map(str::to_string));

    // Going to the browser from the picker makes its project current.
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(other), cx));
    t.settle(60);
    t.focus_key(BROWSER_KEY);
    let current = t.read(|ws, _| ws.focus_state().current);
    let revealed = shown_now(t, log);

    if !was_on {
        t.with_ws(|ws, _, cx| ws.toggle_focus_mode(cx));
    }
    t.with_ws(|ws, window, cx| ws.remove_project(other, window, cx));
    t.settle(60);
    t.check_shot(
        "browser.project-switch",
        AREA,
        "In focus mode the page shows for its own project; switching to another project hides it (the panel says whose it is) without navigating or reloading; switching back shows the same page; going to the browser makes its project current",
        Some(owned && away && placeholder && back && current == owner && revealed && log.borrow().loads.len() == loads && log.borrow().built == built),
        json!({"owner": owner, "shown_for_owner": owned, "hidden_for_other": away, "placeholder": placeholder, "shown_back": back,
               "url": same_url, "current_after_focus": current, "shown_after_focus": revealed,
               "loads": log.borrow().loads.len() - loads, "engines_built": log.borrow().built - built}),
        shot,
    );
    Ok(())
}

/// R3.8: keys typed with the page focused do not reach a terminal; focus
/// moves between page, file and terminal; workspace shortcuts still work.
fn keys(t: &mut Trial, log: &Log, browser: &Entity<BrowserPanel>) -> anyhow::Result<()> {
    let agent = t.shared.agent_key.clone();
    let session = t.terminal_session(&agent)?;
    let (focused, released) = (log.borrow().focused, log.borrow().released);
    t.focus_key(BROWSER_KEY);
    let page_focus = t.app(|window, cx| browser.read(cx).page_focus().is_focused(window));
    let gave_page = log.borrow().focused > focused;
    t.type_text("zqzqbrowser")?;
    t.settle(150);
    let leaked = t.text(&session).contains("zqzqbrowser");
    // The workspace shortcut still opens the picker.
    t.key("ctrl-shift-k")?;
    t.settle(100);
    let picker = t.read(|ws, _| ws.picker().clone());
    let picker_open = t.app(|_, cx| picker.read(cx).is_open());
    t.app(|window, cx| picker.update(cx, |p, cx| p.close(window, cx)));
    t.settle(60);
    let doc_key = t.shared.doc_key.clone();
    t.focus_key(&doc_key);
    let to_file = t.focused_key().as_deref() == Some(doc_key.as_str()) && log.borrow().released > released;
    t.focus_key(&agent);
    t.type_text("echo zqterm")?;
    let reached = t.wait_text(&session, Duration::from_secs(3), |text| text.contains("zqterm")).is_some();
    t.key("ctrl-u")?;
    t.check(
        "browser.keys",
        AREA,
        "Focusing the browser focuses its page (the engine is asked to take keys); typing there reaches no terminal; the picker shortcut still works; focus then moves to a file (the page lets go of the keys) and to the terminal, which gets typing again (GPUI focus only: native key routing is checked in a real window)",
        Some(page_focus && gave_page && !leaked && picker_open && to_file && reached),
        json!({"page_focused": page_focus, "engine_focus_calls": log.borrow().focused - focused, "typed_text_in_terminal": leaked,
               "picker_from_browser": picker_open, "focus_to_file_released_page": to_file, "terminal_gets_typing": reached}),
    );
    Ok(())
}

/// R3.5, R2.3: load errors, refused addresses, other applications' links,
/// new windows and downloads.
fn errors_and_links(t: &mut Trial, log: &Log, browser: &Entity<BrowserPanel>, opened: &Path) -> anyhow::Result<()> {
    let loads = log.borrow().loads.len();
    _ = std::fs::remove_file(opened);
    send(log, PageEvent::Failed { url: "https://example.com/docs".into(), message: "Could not connect: Connection refused".into() });
    // The engine then loads its own error page for the same address.
    send(log, PageEvent::Started("https://example.com/docs".into()));
    send(log, PageEvent::Finished("https://example.com/docs".into()));
    // WebKit ends the failed load at the page it stayed on.
    send(log, PageEvent::Finished("http://localhost:5173/".into()));
    t.settle(100);
    let failed_url = t.app(|_, cx| browser.read(cx).url().map(str::to_string));
    let state = t.app(|_, cx| browser.read(cx).state().clone());
    let retry = t.elements().iter().any(|e| last_id(e).contains("browser-retry"));
    let shot = t.shot("browser-load-failed");
    let still_shown = shown(log);
    t.app(|_, cx| browser.update(cx, |b, cx| b.reload(cx)));
    t.settle(60);
    let retried = log.borrow().reloads >= 1;

    // A refused address changes nothing but the notice.
    let address = t.app(|_, cx| browser.read(cx).address().clone());
    t.app(|window, cx| address.update(cx, |a, cx| a.set_value("javascript:alert(1)", window, cx)));
    t.app(|window, cx| address.read(cx).focus_handle(cx).focus(window, cx));
    t.settle(30);
    t.key("enter")?;
    t.settle(100);
    let invalid = t.app(|_, cx| matches!(browser.read(cx).notice(), Some(Notice::Invalid(_))));
    let url_kept = t.app(|_, cx| browser.read(cx).url().map(str::to_string));

    // A link to another application is offered, never opened on its own.
    send(log, PageEvent::Navigation("mailto:someone@example.com".into()));
    t.settle(150);
    let offered = t.app(|_, cx| browser.read(cx).notice().cloned());
    let opened_by_itself = opened.exists();
    t.app(|window, cx| browser.update(cx, |b, cx| b.open_offered(window, cx)));
    let launched = t.wait_until(Duration::from_secs(3), |_| opened.exists()).is_some();
    let offered_args = opener_log(opened);

    // A file URL from a page is not followed and not offered.
    _ = std::fs::remove_file(opened);
    send(log, PageEvent::Navigation("file:///etc/passwd".into()));
    t.settle(150);
    let blocked = t.app(|_, cx| matches!(browser.read(cx).notice(), Some(Notice::Blocked(_))));

    // A new window on a web page opens in the default browser.
    send(log, PageEvent::NewWindow("https://example.com/new?a=1&b=$(x)".into()));
    let new_window = t.wait_until(Duration::from_secs(3), |_| opened.exists()).is_some();
    let new_window_args = opener_log(opened);
    _ = std::fs::remove_file(opened);
    send(log, PageEvent::NewWindow("vscode://file/etc/hosts".into()));
    t.settle(300);
    let app_window_offered = t.app(|_, cx| matches!(browser.read(cx).notice(), Some(Notice::External(_)))) && !opened.exists();
    t.app(|_, cx| browser.update(cx, |b, cx| b.dismiss_notice(cx)));

    let focus_ok = t.focused_key().is_some();
    t.check_shot(
        "browser.errors-links",
        AREA,
        "A failed load names its address and shows the error with Retry, which reloads (the engine's own error page does not clear it), and keeps the panel usable; a refused address (javascript:) only shows why; a page's link to another application is offered and opens only when chosen, with the URL as one argument; a file: link is blocked; a new window on a web page opens in the default browser; one on an application link is only offered",
        Some(
            matches!(state, LoadState::Failed(_)) && failed_url.as_deref() == Some("https://example.com/docs") && retry && still_shown && retried && invalid
                && url_kept.as_deref() == Some("https://example.com/docs")
                && offered == Some(Notice::External("mailto:someone@example.com".into()))
                && !opened_by_itself && launched && offered_args == "1\nmailto:someone@example.com\n"
                && blocked && new_window && new_window_args == "1\nhttps://example.com/new?a=1&b=$(x)\n"
                && app_window_offered && focus_ok
                && log.borrow().loads.len() == loads,
        ),
        json!({"state": format!("{state:?}"), "failed_url": failed_url, "retry_button": retry, "page_still_shown": still_shown, "retry_reloaded": retried,
               "invalid_notice": invalid, "url_kept": url_kept, "offered": format!("{offered:?}"), "opened_without_asking": opened_by_itself,
               "opened_when_chosen": launched, "opener_args": offered_args, "file_link_blocked": blocked,
               "new_window_opened": new_window, "new_window_args": new_window_args, "app_link_window_only_offered": app_window_offered,
               "focus_in_workspace": focus_ok}),
        shot,
    );
    Ok(())
}

/// R2.4, R1.4: the layout keeps the address and project; closing releases
/// the page and leaves sessions running.
fn restore_and_close(t: &mut Trial, log: &Log) -> anyhow::Result<()> {
    let json = t.read(|ws, cx| ws.layout_json(cx));
    let saved = json.contains("scryne.browser") && json.contains("https://example.com/docs");
    let owner = browser(t).map(|b| t.app(|_, cx| b.read(cx).owner()));
    let built = log.borrow().built;
    t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx))?;
    t.settle(300);
    t.focus_key(BROWSER_KEY);
    t.settle(100);
    let restored = browser(t);
    let (url, restored_owner) = match &restored {
        Some(b) => t.app(|_, cx| (b.read(cx).url().map(str::to_string), Some(b.read(cx).owner()))),
        None => (None, None),
    };
    let rebuilt = log.borrow().built == built + 1 && log.borrow().alive == 1;
    let in_right = t.panel(BROWSER_KEY).is_some_and(|p| p.placement == DockPlacement::Right);
    t.check(
        "browser.restore",
        AREA,
        "The layout saves the browser's address and project; reloading the layout brings the Browser Preview back in the right dock with both, on one new page (the old one released)",
        Some(saved && url.as_deref() == Some("https://example.com/docs") && restored_owner == owner && rebuilt && in_right),
        json!({"saved": saved, "url": url, "owner": restored_owner, "engines_built": log.borrow().built - built, "alive": log.borrow().alive}),
    );

    let agent = t.shared.agent_key.clone();
    let session = t.terminal_session(&agent)?;
    t.with_ws(|ws, window, cx| ws.close_tabs(vec![BROWSER_KEY.into()], window, cx));
    t.settle(200);
    let gone = t.panel(BROWSER_KEY).is_none();
    let released = log.borrow().alive == 0 && !log.borrow().visible;
    let alive = t.sess_info(&session).2;
    // Leave the right dock as the later sections expect: none.
    let empty = t.panels().iter().all(|p| p.placement != DockPlacement::Right);
    if empty {
        let ws = t.ws.clone();
        t.app(|window, cx| {
            let area = ws.read(cx).dock_area().clone();
            area.update(cx, |area, cx| area.remove_dock(DockPlacement::Right, window, cx));
        });
        t.settle(100);
    }
    t.check(
        "browser.close",
        AREA,
        "Closing the Browser Preview removes it and releases its page (hidden first); terminal sessions keep running",
        Some(gone && released && alive),
        json!({"closed": gone, "page_released": released, "agent_alive": alive}),
    );
    Ok(())
}

/// A fake opener in `dir` that writes its argument count and arguments,
/// one per line, to `log`.
fn fake_opener(dir: &Path, log: &Path) -> anyhow::Result<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt as _;
    let program = dir.join("opener");
    std::fs::write(&program, format!("#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" > '{}.tmp' && mv '{}.tmp' '{}'\n", log.display(), log.display(), log.display()))?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    Ok(program)
}
