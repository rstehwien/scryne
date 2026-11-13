//! Spec 009 R3 (Phases 03–04): the Browser Preview in the right dock, with
//! a stand-in engine, for web addresses and saved local HTML. The stand-in records what Scryne asks of the page
//! (loads, shows, hides, focus) and lets a check send the page's own
//! events (a failed load, a link to another application, a new window).
//! Whether the platform engine really draws, hides and takes keys is the
//! native probe's (`browser-probe`) and the owner's to see.

use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

use gpui_kit::component::{ActiveTheme as _, WindowExt as _, dock::DockPlacement};
use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PlatformInput, Render, Styled, Window,
    div, px, rgb, size,
};
use scryne::{
    actions::OpenFile,
    documents::Documents,
    panels::{
        BROWSER_KEY, BrowserPanel,
        browser::{
            LoadState, Notice,
            engine::{self, PageEngine, PageEvent, PageSetup},
            local, player, policy,
        },
        file::FileMode,
        route::{AssetReason, Media},
    },
    workspace::{MoveTarget, PanelEntity},
};
use serde_json::json;

use crate::harness::{Trial, WINDOW, center, last_id};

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
    /// Whether Scryne has the page silenced.
    silenced: bool,
    focused: usize,
    released: usize,
    /// Every script Scryne ran in the page, in order.
    scripts: Vec<String>,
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
    fn set_silenced(&mut self, silenced: bool) {
        self.log.borrow_mut().silenced = silenced;
    }
    fn silenced(&self) -> bool {
        self.log.borrow().silenced
    }
    fn focus_page(&mut self, _: &mut App) {
        self.log.borrow_mut().focused += 1;
    }
    fn release_focus(&mut self, _: &mut App) {
        self.log.borrow_mut().released += 1;
    }
    fn evaluate(&mut self, script: &str, reply: Option<async_channel::Sender<String>>) {
        self.log.borrow_mut().scripts.push(script.to_string());
        if let Some(reply) = reply {
            _ = reply.try_send("null".into());
        }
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
        );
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
        ws.focus_state()
            .current
            .filter(|id| projects.get(*id).is_some())
            .or_else(|| projects.projects().first().map(|p| p.id))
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
        Some(b) => {
            t.app(|_, cx| (b.read(cx).url().map(str::to_string), b.read(cx).owner(), b.read(cx).state().clone()))
        }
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
    local_pages(t, &log, &dir)?;
    media(t, &log, &dir)?;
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
            t.mouse(PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Right,
                position: at,
                modifiers: m,
                click_count: 1,
                first_mouse: false,
            }));
            t.mouse(PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Right,
                position: at,
                modifiers: m,
                click_count: 1,
            }));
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

    // A notification stacks top left while the page shows, clear of the
    // right dock: the page stays. Zoomed to the whole window, the page
    // reaches the notification and hides under it.
    t.app(|window, cx| window.push_notification("A notification beside the right dock".to_string(), cx));
    let beside_note = shown_now(t, log);
    let panel = browser(t);
    let (placement, column, page) = t.app(|window, cx| {
        let settings = &cx.theme().notification;
        let column = policy::notification_column(
            settings.placement,
            (f32::from(settings.margins.left), f32::from(settings.margins.right)),
            f32::from(settings.width),
            f32::from(window.viewport_size().width),
        );
        let page = panel.map(|b| b.read(cx).page_bounds()).unwrap_or_default();
        (settings.placement, column, (f32::from(page.left()), f32::from(page.right())))
    });
    let clear_of_page = placement == policy::PAGE_NOTIFICATIONS && !policy::notifications_cover(column, page);
    let note_shot = t.shot("browser-beside-notification");
    t.focus_key(BROWSER_KEY);
    t.key("shift-escape")?;
    let zoomed = t.read(|ws, cx| ws.dock_area().read(cx).zoomed_group()).is_some();
    let under_note_zoomed = zoomed && !shown_now(t, log);
    t.key("shift-escape")?;
    let unzoomed = shown_now(t, log);
    t.app(|window, cx| window.clear_notifications(cx));
    let after_note = shown_again(t, log);
    t.focus_key(&agent);
    let reloads = log.borrow().loads.len() - loads + log.borrow().reloads;

    let (menu_hidden, menu_shot) = menu.unwrap_or((false, None));
    t.check_shot(
        "browser.overlays",
        AREA,
        "The page hides while the picker, a tab menu or a dialog (New project) is open, and shows again when each closes, without reloading. A notification stacks top left, clear of the right dock, and the page stays shown; zoomed to reach the notification, the page hides",
        Some(
            before && picker && after_picker && menu_hidden && after_menu && under_dialog && after_dialog
                && beside_note && clear_of_page && under_note_zoomed && unzoomed && after_note && reloads == 0,
        ),
        json!({"shown_before": before, "hidden_under_picker": picker, "shown_after_picker": after_picker, "hidden_under_tab_menu": menu_hidden,
               "shown_after_menu": after_menu, "hidden_under_dialog": under_dialog, "shown_after_dialog": after_dialog,
               "shown_beside_notification": beside_note, "notification_placement": format!("{placement:?}"), "notification_column": column,
               "page_span": page, "hidden_zoomed_under_notification": under_note_zoomed, "shown_unzoomed": unzoomed,
               "shown_after_notification": after_note, "reloads": reloads, "menu_screenshot": menu_shot, "notification_screenshot": note_shot}),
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
    let moved =
        t.with_ws(|ws, window, cx| ws.move_panel_to(&doc, MoveTarget::Region(DockPlacement::Right), window, cx));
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
    send(
        log,
        PageEvent::Failed {
            url: "https://example.com/docs".into(),
            message: "Could not connect: Connection refused".into(),
        },
    );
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
    let app_window_offered =
        t.app(|_, cx| matches!(browser.read(cx).notice(), Some(Notice::External(_)))) && !opened.exists();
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
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" > '{}.tmp' && mv '{}.tmp' '{}'\n",
            log.display(),
            log.display(),
            log.display()
        ),
    )?;
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    Ok(program)
}

/// Spec 009 Phase 04: saved HTML in the browser. A page opens from its
/// file under its project folder's root; its source opens beside it as
/// one document; unsaved edits show the saved-file notice; saving reloads,
/// an external write does not; changed-only Diff stays a text diff; a
/// Markdown link routes through the same opener; the layout keeps the file.
fn local_pages(t: &mut Trial, log: &Log, dir: &Path) -> anyhow::Result<()> {
    let project_dir = dir.join("html-project");
    let site = project_dir.join("site");
    std::fs::create_dir_all(site.join("pages"))?;
    std::fs::write(
        site.join("index.html"),
        "<!doctype html><meta charset=utf-8><title>t</title><link rel=stylesheet href=style.css><p>rev 1\n",
    )?;
    std::fs::write(site.join("style.css"), "p{color:red}\n")?;
    std::fs::write(site.join("pages/linked.html"), "<!doctype html><p>linked\n")?;
    std::fs::write(site.join("notes.md"), "# Notes\n\n[the page](pages/linked.html)\n")?;
    let project_dir = project_dir.canonicalize()?;
    let index = project_dir.join("site/index.html");
    let linked = project_dir.join("site/pages/linked.html");
    let project =
        t.with_ws(|ws, window, cx| ws.create_project("html-pages", vec![project_dir.clone()], None, window, cx));
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(project), cx));
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);

    // Open as the Projects panel does: the browser, not the editor.
    let (built, loads) = (log.borrow().built, log.borrow().loads.len());
    let opened = t.with_ws(|ws, window, cx| ws.open_any_file(&index, window, cx));
    t.settle(200);
    let browser_opened = matches!(opened, Some(PanelEntity::Browser(_)));
    let Some(browser) = browser(t) else {
        t.check(
            "browser.html-open",
            AREA,
            "An .html file opens in the Browser Preview",
            Some(false),
            json!({"opened": format!("{opened:?}")}),
        );
        return Ok(());
    };
    let (url, file, owner, address) = t.app(|_, cx| {
        let b = browser.read(cx);
        (b.url().map(str::to_string), b.local_file(), b.owner(), b.address().read(cx).value().to_string())
    });
    let root = url.as_deref().and_then(local::page_file).map(|(root, _)| root);
    let loaded = log.borrow().loads.get(loads).cloned();
    let no_editor = t.panel(&format!("file:{}", index.display())).is_none();
    let shot = t.shot("browser-html-open");
    t.check_shot(
        "browser.html-open",
        AREA,
        "Opening an .html file (as from Projects) shows its saved page in the Browser Preview, not the editor: a local scryne: URL under its project folder (the access root, not the file's own folder), owned by that project, with the file path in the address bar",
        Some(
            browser_opened && no_editor && url.as_deref().is_some_and(local::is_local) && file.as_ref() == Some(&index)
                && root.as_ref() == Some(&project_dir) && owner == Some(project) && address == index.display().to_string()
                && loaded == url && log.borrow().built <= built + 1,
        ),
        json!({"opened": format!("{opened:?}"), "url": url, "file": file, "root": root, "owner": owner, "project": project,
               "address": address, "engine_load": loaded, "editor_tab": !no_editor}),
        shot,
    );

    // Source in the center, one document; Preview and opening again only
    // focus; changed-only Diff stays a text diff; a Markdown link routes
    // through the opener.
    let (loads, reloads) = (log.borrow().loads.len(), log.borrow().reloads);
    let source = t.with_ws(|ws, window, cx| ws.open_source(&index, window, cx));
    t.settle(150);
    let source_key = format!("file:{}", index.display());
    let source_center = t.panel(&source_key).is_some_and(|p| p.placement == DockPlacement::Center);
    let again = t.with_ws(|ws, window, cx| ws.open_source(&index, window, cx));
    let same_source = again.as_ref().map(|p| p.entity_id()) == source.as_ref().map(|p| p.entity_id());
    let documents =
        t.app(|_, cx| Documents::global(cx).read(cx).all().filter(|doc| *doc.read(cx).path() == index).count());
    if let Some(source) = &source {
        t.app(|window, cx| source.update(cx, |s, cx| s.show_page(window, cx)));
    }
    t.settle(150);
    let preview_focus = t.focused_key();
    t.with_ws(|ws, window, cx| ws.open_any_file(&index, window, cx));
    t.settle(100);
    let no_reload = log.borrow().loads.len() == loads && log.borrow().reloads == reloads;
    t.with_ws(|ws, window, cx| ws.open_diff(&index, window, cx));
    t.settle(150);
    let diff = source.as_ref().map(|s| t.h.cx.read_entity(s, |s, _| s.mode())) == Some(FileMode::Diff)
        || t.panel(&source_key).is_some_and(|p| matches!(p.entity, PanelEntity::File(_)));
    let url_kept = t.app(|_, cx| browser.read(cx).local_file()) == Some(index.clone());
    let notes = project_dir.join("site/notes.md");
    t.app(|window, cx| {
        window.dispatch_action(Box::new(OpenFile { path: linked.clone(), diff: false, preview: false }), cx);
    });
    t.settle(150);
    let link_routed = t.app(|_, cx| browser.read(cx).local_file()) == Some(linked.clone());
    let md_tabs = t.panels().iter().filter(|p| p.key.as_ref() == format!("file:{}", linked.display())).count();
    t.check(
        "browser.html-source",
        AREA,
        "Source opens the page's editable source in Main (once: asking again focuses it), one document; Preview from the source and opening the file again focus the browser without reloading; changed-only Diff opens the text diff, not the browser; a link to linked HTML (as a Markdown preview's click dispatches) opens it in the browser through the same router",
        Some(source_center && same_source && documents == 1 && preview_focus.as_deref() == Some(BROWSER_KEY) && no_reload && diff && url_kept && link_routed && md_tabs == 0),
        json!({"source_in_main": source_center, "same_source_panel": same_source, "documents": documents, "focus_after_preview": preview_focus,
               "no_reload": no_reload, "diff_is_text": diff, "page_kept_through_diff": url_kept, "markdown_link_in_browser": link_routed,
               "linked_editor_tabs": md_tabs, "notes": notes}),
    );

    // Unsaved edits: the notice, no reload. Saving reloads; an external
    // write does not; Reload does.
    t.with_ws(|ws, window, cx| ws.open_any_file(&index, window, cx));
    t.settle(150);
    let (loads, reloads) = (log.borrow().loads.len(), log.borrow().reloads);
    let document = t.app(|_, cx| Documents::global(cx).read(cx).get(&index));
    if let Some(doc) = &document {
        let editor = t.app(|_, cx| doc.read(cx).editor().clone());
        let text = t.app(|_, cx| doc.read(cx).text(cx)).replace("rev 1", "rev 2");
        t.app(|window, cx| editor.update(cx, |e, cx| e.replace_all(text, window, cx)));
    }
    t.settle(150);
    let notice = t.app(|_, cx| browser.read(cx).previewing_saved(cx));
    let notice_drawn = t.elements().iter().any(|e| last_id(e).contains("browser-saved-source"));
    let shot = t.shot("browser-html-unsaved");
    let quiet = log.borrow().reloads == reloads && log.borrow().loads.len() == loads;
    if let Some(doc) = &document {
        t.app(|_, cx| doc.update(cx, |d, cx| d.save(cx)))?;
    }
    t.settle(150);
    let saved_reload = log.borrow().reloads == reloads + 1;
    let cleared = !t.app(|_, cx| browser.read(cx).previewing_saved(cx));
    std::fs::write(&index, "<!doctype html><p>rev 3 from outside\n")?;
    let followed = {
        let doc = document.clone();
        t.wait_until(Duration::from_secs(4), move |t| {
            doc.as_ref().is_some_and(|d| t.app(|_, cx| d.read(cx).text(cx).contains("rev 3")))
        })
        .is_some()
    };
    t.settle(300);
    let external_quiet = log.borrow().reloads == reloads + 1;
    t.app(|_, cx| browser.update(cx, |b, cx| b.reload(cx)));
    let explicit = log.borrow().reloads == reloads + 2;
    t.check_shot(
        "browser.html-saved",
        AREA,
        "With unsaved edits in its source the page shows 'Previewing saved file' and does not reload; saving the source in Scryne reloads it once and clears the notice; an external write reaches the clean buffer but not the page; Reload reloads",
        Some(notice && notice_drawn && quiet && saved_reload && cleared && followed && external_quiet && explicit),
        json!({"notice": notice, "notice_drawn": notice_drawn, "no_reload_while_dirty": quiet, "reload_on_save": saved_reload, "notice_cleared": cleared,
               "buffer_followed_disk": followed, "no_reload_on_external_write": external_quiet, "explicit_reload": explicit}),
        shot,
    );

    // A file the page links to was not served: reported, counted.
    let page = t.app(|_, cx| browser.read(cx).url().map(str::to_string)).unwrap_or_default();
    send(
        log,
        PageEvent::NotLoaded { url: page.clone(), message: "Not loaded: /x is outside the preview's folder /p".into() },
    );
    send(log, PageEvent::NotLoaded { url: page.clone(), message: "Missing: /p/gone.png".into() });
    t.settle(100);
    let reported = t.app(|_, cx| browser.read(cx).notice().cloned());
    let shot = t.shot("browser-html-not-loaded");

    // The layout keeps the file and its root, not this run's URL.
    let json = t.read(|ws, cx| ws.layout_json(cx));
    let kept = json.contains(&index.display().to_string())
        && !json.contains(&scryne::panels::browser::stream::origin().unwrap_or_default());
    t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx))?;
    t.settle(300);
    t.focus_key(BROWSER_KEY);
    t.settle(100);
    let restored = browser_file(t);
    t.check_shot(
        "browser.html-restore",
        AREA,
        "A linked file that was not served is reported in the panel (the first reason, and how many more); the layout saves the page's file and access root rather than its run-specific URL, and reloading the layout shows the same file again",
        Some(
            matches!(&reported, Some(Notice::NotLoaded { message, more: 1 }) if message.contains("outside the preview's folder"))
                && kept && restored.as_ref() == Some(&index),
        ),
        json!({"notice": format!("{reported:?}"), "layout_keeps_file": kept, "restored_file": restored}),
        shot,
    );

    // Relaunch with the page in the saved layout: a new app builds the
    // workspace from the file and draws its first frame with the browser in
    // it, before any frame has a focus path to read overlays from.
    let saved = t.out.join("layout-browser.json");
    std::fs::write(&saved, &json)?;
    let relaunched = relaunch_browser_file(t, &saved)?;
    t.check(
        "browser.html-relaunch",
        AREA,
        "A new app started from a layout holding the Browser Preview draws its first frames and shows the same page file",
        Some(relaunched.as_ref() == Some(&index)),
        json!({"restored_file": relaunched}),
    );

    // Restored while its file is gone: the path stays, with the error and
    // Retry, and in the layout; Retry once it exists shows it.
    let gone = project_dir.join("site/gone.html");
    let missing_json = json.replace(&index.display().to_string(), &gone.display().to_string());
    t.with_ws(|ws, window, cx| ws.load_layout_json(&missing_json, window, cx))?;
    t.settle(300);
    t.focus_key(BROWSER_KEY);
    t.settle(100);
    let restored = t.read(|ws, cx| ws.browser(cx)).map(|b| {
        t.app(|_, cx| {
            let b = b.read(cx);
            (b.local_file(), b.state().clone(), b.address().read(cx).value().to_string())
        })
    });
    let shot = t.shot("browser-html-restore-missing");
    let kept_gone = t.read(|ws, cx| ws.layout_json(cx)).contains(&gone.display().to_string());
    std::fs::write(&gone, "<!doctype html><p>back\n")?;
    if let Some(b) = t.read(|ws, cx| ws.browser(cx)) {
        t.app(|_, cx| b.update(cx, |b, cx| b.reload(cx)));
        t.settle(200);
    }
    let retried = t
        .read(|ws, cx| ws.browser(cx))
        .map(|b| t.app(|_, cx| (b.read(cx).url().is_some_and(local::is_local), b.read(cx).state().clone())));
    let failed = matches!(&restored, Some((Some(file), LoadState::Failed(_), address)) if *file == gone && *address == gone.display().to_string());
    t.check_shot(
        "browser.html-restore-missing",
        AREA,
        "A layout restoring the browser on a page file that no longer exists keeps its path in the address bar with the error, Retry and Open externally, and keeps the file in the layout; once the file exists, Retry shows it",
        Some(failed && kept_gone && matches!(retried, Some((true, LoadState::Loading | LoadState::Loaded)))),
        json!({"restored": format!("{restored:?}"), "layout_keeps_file": kept_gone, "retried": format!("{retried:?}")}),
        shot,
    );
    std::fs::remove_file(&gone)?;

    // A missing page: the asset tab; Retry once it exists opens the browser.
    let later = project_dir.join("site/later.html");
    t.focus_key(&agent);
    t.with_ws(|ws, window, cx| ws.open_any_file(&later, window, cx));
    t.settle(100);
    let later_key = format!("file:{}", later.display());
    let asset = matches!(t.panel(&later_key).map(|p| p.entity), Some(PanelEntity::Asset(_)));
    std::fs::write(&later, "<!doctype html><p>later\n")?;
    if let Some(PanelEntity::Asset(panel)) = t.panel(&later_key).map(|p| p.entity) {
        t.app(|window, cx| panel.update(cx, |p, cx| p.retry(window, cx)));
        t.settle(200);
    }
    let retried = browser_file(t) == Some(later.clone()) && t.panel(&later_key).is_none();
    t.check(
        "browser.html-missing-retry",
        AREA,
        "A missing .html file opens the asset tab with Retry; once the file exists, Retry closes that tab and shows the page in the browser",
        Some(asset && retried),
        json!({"asset_tab": asset, "retry_shows_page": retried}),
    );

    // Another project holding the folder above: the page's root is still
    // its own project's folder, not the outermost of every project.
    let outer_dir = dir.canonicalize()?;
    let outer = t.with_ws(|ws, window, cx| ws.create_project("html-outer", vec![outer_dir], None, window, cx));
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(project), cx));
    t.with_ws(|ws, window, cx| ws.open_any_file(&linked, window, cx));
    t.settle(200);
    let root = t
        .read(|ws, cx| ws.browser(cx))
        .and_then(|b| t.app(|_, cx| b.read(cx).url().and_then(local::page_file)))
        .map(|(root, _)| root);
    t.check(
        "browser.html-root-owner",
        AREA,
        "With another project holding a folder above the page's project, the page's access root is its own project's folder (the project it opens for), not the outermost folder of every project",
        Some(root.as_ref() == Some(&project_dir)),
        json!({"root": root, "project_folder": project_dir, "outer_folder": dir}),
    );
    t.with_ws(|ws, window, cx| ws.remove_project(outer, window, cx));

    // The tab menu's Show changes: only for a file with Git changes.
    let readme = t.root.join("repo-001/README.md");
    let offers = t.app(|_, cx| {
        (
            scryne::panels::ProjectsPanel::has_changes(&index, cx),
            scryne::panels::ProjectsPanel::has_changes(&readme, cx),
        )
    });
    t.check(
        "browser.html-diff-offer",
        AREA,
        "The browser's tab menu offers Show changes for a page with Git changes (repo-001/README.md, modified) and not for one without (a page outside any repository)",
        Some(offers == (false, true)),
        json!({"page_outside_repo": offers.0, "modified_readme": offers.1}),
    );

    // Leave things as later sections expect: no browser, no right dock, no
    // extra project or tabs.
    t.with_ws(|ws, window, cx| ws.close_tabs(vec![BROWSER_KEY.into(), source_key.clone().into()], window, cx));
    t.settle(200);
    if t.panels().iter().all(|p| p.placement != DockPlacement::Right) {
        let ws = t.ws.clone();
        t.app(|window, cx| {
            let area = ws.read(cx).dock_area().clone();
            area.update(cx, |area, cx| area.remove_dock(DockPlacement::Right, window, cx));
        });
    }
    t.with_ws(|ws, window, cx| ws.remove_project(project, window, cx));
    t.settle(100);
    Ok(())
}

/// Starts a second app from `layout` as `Workspace::new` does at launch,
/// draws it for a while, and returns its browser's page file.
fn relaunch_browser_file(t: &mut Trial, layout: &Path) -> anyhow::Result<Option<std::path::PathBuf>> {
    let mut h = scryne::headless::Headless::new();
    let cell: Rc<RefCell<Option<Entity<scryne::Workspace>>>> = Rc::default();
    let root = t.root.clone();
    let handle = h.open(size(px(WINDOW.0), px(WINDOW.1)), {
        let cell = cell.clone();
        let layout = layout.to_path_buf();
        move |window, cx| {
            let ws = cx.new(|cx| scryne::Workspace::with_layout_path(root, Some(layout), window, cx));
            *cell.borrow_mut() = Some(ws.clone());
            ws
        }
    })?;
    let w: AnyWindowHandle = handle.into();
    h.settle(w, Duration::from_millis(500));
    let Some(ws) = cell.borrow().clone() else { return Ok(None) };
    let file = h.update(w, |_, cx| {
        ws.read(cx).panels(cx).into_iter().find_map(|p| match p.entity {
            PanelEntity::Browser(b) => b.read(cx).local_file(),
            _ => None,
        })
    })?;
    h.update(w, |window, _| window.remove_window())?;
    Ok(file)
}

fn browser_file(t: &mut Trial) -> Option<std::path::PathBuf> {
    let browser = browser(t)?;
    t.app(|_, cx| browser.read(cx).local_file())
}

/// How many times Scryne paused the page's media, and whether it ever
/// asked a page to play.
fn pauses(log: &Log) -> (usize, bool) {
    let log = log.borrow();
    (log.scripts.iter().filter(|s| *s == player::PAUSE_SCRIPT).count(), log.scripts.iter().any(|s| s.contains("play(")))
}

/// Spec 009 Phase 05: video and audio in the Browser Preview's player.
/// They open there paused (the player page itself is the loader's unit
/// tests'), pause whenever the page hides and never resume, report media
/// errors with Retry and Open externally, restore paused and are released
/// on close or replacement. Decoding is the native probe's.
fn media(t: &mut Trial, log: &Log, dir: &Path) -> anyhow::Result<()> {
    let project_dir = dir.join("media-project");
    std::fs::create_dir_all(project_dir.join("clips"))?;
    std::fs::write(project_dir.join("clips/clip one.mp4"), b"\0\0\0\x18ftypmp42 stand-in")?;
    std::fs::write(project_dir.join("clips/tone.wav"), b"RIFF\0\0\0\0WAVE stand-in")?;
    std::fs::write(project_dir.join("page.html"), "<!doctype html><p>page\n")?;
    let project_dir = project_dir.canonicalize()?;
    let (video, audio, page) =
        (project_dir.join("clips/clip one.mp4"), project_dir.join("clips/tone.wav"), project_dir.join("page.html"));
    let project = t.with_ws(|ws, window, cx| ws.create_project("media", vec![project_dir.clone()], None, window, cx));
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(project), cx));
    let agent = t.shared.agent_key.clone();
    t.focus_key(&agent);

    // Open as the Projects panel does: the player, not the asset tab.
    let (built, loads) = (log.borrow().built, log.borrow().loads.len());
    let opened = t.with_ws(|ws, window, cx| ws.open_any_file(&video, window, cx));
    t.settle(200);
    let in_browser = matches!(opened, Some(PanelEntity::Browser(_)));
    let Some(browser) = browser(t) else {
        t.check(
            "browser.media-open",
            AREA,
            "A video opens in the Browser Preview",
            Some(false),
            json!({"opened": format!("{opened:?}")}),
        );
        return Ok(());
    };
    let read = |t: &mut Trial| {
        t.app(|_, cx| {
            let b = browser.read(cx);
            (b.url().map(str::to_string), b.media(), b.local_file(), b.owner())
        })
    };
    let (url, kind, file, owner) = read(t);
    let player_url = url.as_deref().and_then(local::player_file);
    let loaded = log.borrow().loads.get(loads).cloned();
    let video_key = format!("file:{}", video.display());
    let no_tab = t.panel(&video_key).is_none();
    let shown_video = shown_now(t, log);
    let no_source = !t.elements().iter().any(|e| last_id(e).contains("browser-source"));
    let shot = t.shot("browser-media-video");
    // Audio replaces it in the same panel and page.
    t.with_ws(|ws, window, cx| ws.open_any_file(&audio, window, cx));
    t.settle(150);
    let (audio_url, audio_kind, ..) = read(t);
    let replaced =
        log.borrow().loads.last() == audio_url.as_ref() && audio_url.as_deref().and_then(local::player_file).is_some();
    let one_page = log.borrow().built <= built + 1 && log.borrow().alive == 1;
    // Asked for as a diff (changed-only navigation): the asset tab, no text.
    t.with_ws(|ws, window, cx| ws.open_diff(&video, window, cx));
    t.settle(150);
    let diff_asset = match t.panel(&video_key).map(|p| p.entity) {
        Some(PanelEntity::Asset(p)) => t.app(|_, cx| p.read(cx).reason().clone()) == AssetReason::Media(Media::Video),
        _ => false,
    };
    t.focus_key(&video_key);
    let play_offered = t.elements().iter().any(|e| last_id(e).contains("asset-play"));
    let documents =
        t.app(|_, cx| Documents::global(cx).read(cx).all().filter(|doc| *doc.read(cx).path() == video).count());
    close_tab(t, &video_key);
    t.check_shot(
        "browser.media-open",
        AREA,
        "Opening a video (as from Projects) shows its player page in the Browser Preview, owned by its project, with no Source button and no asset or editor tab; opening an audio file replaces it in the same panel and page; asked for as a diff the video gets the asset tab with Play, never a text document",
        Some(
            in_browser && no_tab && kind == Some(Media::Video) && file.as_ref() == Some(&video) && owner == Some(project)
                && player_url.as_ref().is_some_and(|(_, f, m)| *f == video && *m == Media::Video) && loaded == url
                && shown_video && no_source && audio_kind == Some(Media::Audio) && replaced && one_page && diff_asset && play_offered && documents == 0,
        ),
        json!({"opened": format!("{opened:?}"), "url": url, "media": format!("{kind:?}"), "file": file, "owner": owner, "engine_load": loaded,
               "asset_or_editor_tab": !no_tab, "shown": shown_video, "source_button": !no_source, "audio_url": audio_url,
               "audio_media": format!("{audio_kind:?}"), "audio_replaced_page": replaced, "one_page": one_page,
               "diff_is_asset": diff_asset, "play_offered": play_offered, "documents": documents}),
        shot,
    );

    // Hiding pauses (collapsed dock, the picker, another project in focus
    // mode); showing again never plays and never reloads.
    t.with_ws(|ws, window, cx| ws.open_any_file(&video, window, cx));
    t.settle(150);
    t.focus_key(&agent);
    let shown_before = shown_now(t, log);
    let (loads, reloads) = (log.borrow().loads.len(), log.borrow().reloads);
    let (p0, _) = pauses(log);
    t.set_dock(DockPlacement::Right, false);
    let collapsed = !shown_now(t, log) && pauses(log).0 == p0 + 1;
    t.set_dock(DockPlacement::Right, true);
    let revealed = shown_now(t, log) && pauses(log).0 == p0 + 1;
    t.with_ws(|ws, window, cx| ws.open_picker(window, cx));
    let picker = !shown_now(t, log) && pauses(log).0 == p0 + 2;
    let picker_ws = t.read(|ws, _| ws.picker().clone());
    t.app(|window, cx| picker_ws.update(cx, |p, cx| p.close(window, cx)));
    let after_picker = shown_now(t, log);
    let other = t.with_ws(|ws, window, cx| ws.create_project("media-other", Vec::new(), None, window, cx));
    let was_on = t.read(|ws, _| ws.focus_state().on);
    if !was_on {
        t.with_ws(|ws, _, cx| ws.toggle_focus_mode(cx));
    }
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(other), cx));
    let away = !shown_now(t, log) && pauses(log).0 == p0 + 3;
    let silenced_away = log.borrow().silenced;
    t.with_ws(|ws, _, cx| ws.set_current_project(Some(project), cx));
    let back = shown_now(t, log);
    let sound_back = !log.borrow().silenced;
    if !was_on {
        t.with_ws(|ws, _, cx| ws.toggle_focus_mode(cx));
    }
    t.with_ws(|ws, window, cx| ws.remove_project(other, window, cx));
    t.settle(60);
    let (total, played) = pauses(log);
    let quiet = log.borrow().loads.len() == loads && log.borrow().reloads == reloads;
    t.check(
        "browser.media-pause-on-hide",
        AREA,
        "With media shown, collapsing the right dock, opening the picker and switching to another project in focus mode each pause it (one pause script per hide) and silence the page (sound the pause script cannot reach: Web Audio, media outside the document); showing it again lifts the silence, runs nothing (no play) and reloads nothing",
        Some(shown_before && collapsed && revealed && picker && after_picker && away && silenced_away && back && sound_back && total == p0 + 3 && !played && quiet),
        json!({"shown_before": shown_before, "paused_on_collapse": collapsed, "shown_without_script": revealed, "paused_under_picker": picker,
               "silenced_for_other_project": silenced_away, "silence_lifted_back": sound_back,
               "shown_after_picker": after_picker, "paused_for_other_project": away, "shown_back": back, "pauses": total - p0,
               "ever_played": played, "loads": log.borrow().loads.len() - loads, "reloads": log.borrow().reloads - reloads}),
    );

    // A media error from the page's title: the error with Retry and Open
    // externally, which opens the file but leaves the error showing.
    let opened_log = dir.join("opened");
    _ = std::fs::remove_file(&opened_log);
    let reloads = log.borrow().reloads;
    send(log, PageEvent::Title(format!("{}4 ", player::ERROR_TITLE)));
    t.settle(100);
    let state = t.app(|_, cx| browser.read(cx).state().clone());
    let title = t.app(|_, cx| browser.read(cx).page_title().map(|t| t.to_string()));
    let buttons = t
        .elements()
        .iter()
        .filter(|e| ["browser-retry", "browser-open-failed"].iter().any(|id| last_id(e).contains(id)))
        .count();
    let shot = t.shot("browser-media-error");
    t.app(|window, cx| browser.update(cx, |b, cx| b.open_externally(window, cx)));
    let launched = t.wait_until(Duration::from_secs(3), |_| opened_log.exists()).is_some();
    let opener_args = opener_log(&opened_log);
    let still_failed = t.app(|_, cx| matches!(browser.read(cx).state(), LoadState::Failed(_)));
    t.app(|_, cx| browser.update(cx, |b, cx| b.reload(cx)));
    let retried = log.borrow().reloads == reloads + 1 && t.app(|_, cx| *browser.read(cx).state() == LoadState::Loading);
    // The file went missing: the loader's reason, as the error.
    let src = url.clone().unwrap_or_default().replace("?player", "");
    send(log, PageEvent::NotLoaded { url: src, message: format!("Missing: {}", video.display()) });
    send(log, PageEvent::Title(format!("{}2 ", player::ERROR_TITLE)));
    t.settle(100);
    let (missing, notice) = t.app(|_, cx| (browser.read(cx).state().clone(), browser.read(cx).notice().cloned()));
    t.check_shot(
        "browser.media-errors",
        AREA,
        "A media error the page reports (unsupported format) shows as the panel's error naming the file, with Retry and Open externally; Open externally passes the file as one argument and the error stays (not shown as playing); Retry reloads; a missing media file shows the loader's reason as the error, not a dismissable notice",
        Some(
            matches!(&state, LoadState::Failed(m) if m.contains("not supported")) && title.as_deref().is_none_or(|t| !t.starts_with(player::ERROR_TITLE))
                && buttons == 2 && launched && opener_args == format!("1\n{}\n", video.display()) && still_failed && retried
                && matches!(&missing, LoadState::Failed(m) if m.starts_with("Missing:")) && notice.is_none(),
        ),
        json!({"state": format!("{state:?}"), "title": title, "error_buttons": buttons, "opened_externally": launched, "opener_args": opener_args,
               "still_failed_after_open": still_failed, "retry_reloaded": retried, "missing_state": format!("{missing:?}"), "notice": format!("{notice:?}")}),
        shot,
    );

    // The layout keeps the file; restored, it is the player again (paused:
    // no play is ever asked). Replacing and closing release the page.
    let json = t.read(|ws, cx| ws.layout_json(cx));
    let kept = json.contains(&video.display().to_string())
        && !json.contains(&scryne::panels::browser::stream::origin().unwrap_or_default());
    t.with_ws(|ws, window, cx| ws.load_layout_json(&json, window, cx))?;
    t.settle(300);
    t.focus_key(BROWSER_KEY);
    t.settle(100);
    let restored = self::browser(t)
        .map(|b| t.app(|_, cx| (b.read(cx).media(), b.read(cx).local_file(), b.read(cx).url().map(str::to_string))));
    let restored_ok = restored.as_ref().is_some_and(|(m, f, u)| {
        *m == Some(Media::Video) && f.as_ref() == Some(&video) && u.as_deref().and_then(local::player_file).is_some()
    });
    t.with_ws(|ws, window, cx| ws.open_any_file(&page, window, cx));
    t.settle(150);
    let page_url = self::browser(t).and_then(|b| t.app(|_, cx| b.read(cx).url().map(str::to_string)));
    let replaced = page_url.is_some()
        && log.borrow().loads.last() == page_url.as_ref()
        && self::browser(t).is_some_and(|b| t.app(|_, cx| b.read(cx).media().is_none()));
    let session = t.terminal_session(&agent)?;
    t.with_ws(|ws, window, cx| ws.close_tabs(vec![BROWSER_KEY.into()], window, cx));
    t.settle(200);
    let released = log.borrow().alive == 0 && !log.borrow().visible;
    let alive = t.sess_info(&session).2;
    let played = pauses(log).1;
    t.check(
        "browser.media-restore-close",
        AREA,
        "The layout keeps the media file, not this run's URL; reloading it brings back the same file's player (Scryne never asks a page to play); opening a page replaces the player; closing releases the page while sessions keep running",
        Some(kept && restored_ok && replaced && released && alive && !played),
        json!({"layout_keeps_file": kept, "restored": format!("{restored:?}"), "page_replaced_player": replaced, "released": released,
               "agent_alive": alive, "ever_played": played}),
    );

    if t.panels().iter().all(|p| p.placement != DockPlacement::Right) {
        let ws = t.ws.clone();
        t.app(|window, cx| {
            let area = ws.read(cx).dock_area().clone();
            area.update(cx, |area, cx| area.remove_dock(DockPlacement::Right, window, cx));
        });
    }
    t.with_ws(|ws, window, cx| ws.remove_project(project, window, cx));
    t.settle(100);
    Ok(())
}

fn close_tab(t: &mut Trial, key: &str) {
    let key = key.to_string();
    t.with_ws(|ws, window, cx| ws.close_tabs(vec![key.into()], window, cx));
    t.settle(100);
}
