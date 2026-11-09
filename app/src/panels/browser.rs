//! Browser Preview (spec 009 R3): the one reusable web panel. It lives in
//! the right dock (the workspace keeps it there), shows one page at a time
//! and replaces it when another address opens. Its page belongs to the
//! project it was opened from (R2.4).
//!
//! The page itself is a native view drawn over the window, which GPUI
//! cannot clip or draw over. The workspace decides every frame whether it
//! may be on screen ([`BrowserPanel::present`]); the panel only builds the
//! engine lazily, the first time a page must be drawn, and drops it on
//! close (R1.4).

pub mod engine;
#[cfg(feature = "previews")]
mod native;
pub mod policy;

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
use gpui_kit::{prelude::FluentBuilder as _, *};

use self::{
    engine::{PageEngine, PageEvent, PageSetup},
    policy::{Navigation, NewWindow, Visibility},
};
use super::{
    BROWSER_KEY, BROWSER_PANEL, PanelKind, ScrynePanel,
    tab::{self, TabFlags},
};
use crate::workspace::{self, projects::ProjectId};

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
}

pub struct BrowserPanel {
    focus: FocusHandle,
    /// The page area. Focusing it gives the native page keyboard focus.
    page_focus: FocusHandle,
    address: Entity<InputState>,
    /// The page shown: the address opened, then wherever the page went.
    url: Option<String>,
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
                    Some(url) => input.default_value(url.clone()),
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
            ];
            let state = if url.is_some() { LoadState::Loading } else { LoadState::Blank };
            Self {
                focus,
                page_focus,
                address,
                url,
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
                _events: None,
                _subscriptions: subscriptions,
            }
        })
    }

    /// Rebuild from the JSON written by `dump`: the same address and owner,
    /// loaded again once drawn.
    pub fn restore(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let url = info.get("url").and_then(|url| url.as_str()).and_then(|url| policy::normalize_url(url).ok());
        let owner = info.get("owner").and_then(serde_json::Value::as_u64);
        Self::new(url, owner, window, cx)
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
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

    /// Open `url` (an http or https address) for `owner`, replacing the
    /// page (R3.1).
    pub fn navigate(&mut self, url: String, owner: Option<ProjectId>, window: &mut Window, cx: &mut Context<Self>) {
        self.owner = owner;
        self.url = Some(url.clone());
        self.state = LoadState::Loading;
        self.failed_url = None;
        self.title = None;
        self.notice = None;
        self.address.update(cx, |input, cx| input.set_value(url.clone(), window, cx));
        match self.engine.as_mut() {
            Some(engine) => engine.load(&url),
            // A failed engine gets another try; else it is built when drawn.
            None => self.engine_error = None,
        }
        tab::flags_changed(cx);
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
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

    /// Open the page in the default browser (R2.2's Open externally).
    pub fn open_externally(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(url) = self.url.clone() {
            crate::external::open_url(url, window, cx).detach();
        }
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
    pub fn present(&mut self, view: Visibility, owner_name: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        let view = Visibility { has_page: self.url.is_some(), ..view };
        let native = view.native();
        if let Some(engine) = self.engine.as_mut()
            && engine.visible(cx) != native
        {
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
        match self.url.is_some() {
            true => self.page_focus.focus(window, cx),
            false => self.address.read(cx).focus_handle(cx).focus(window, cx),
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
            match focused {
                true => engine.focus_page(cx),
                false => engine.release_focus(cx),
            }
        }
    }

    /// The address bar's Enter: open what it holds through the workspace,
    /// which also records the project it is opened from.
    fn submit_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.address.read(cx).value().to_string();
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
            PageEvent::Title(title) => self.title = (!title.trim().is_empty()).then(|| title.into()),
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
            self.address.update(cx, |input, cx| input.set_value(url, window, cx));
        }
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
                .child(button("browser-open-offered", "Open externally").on_click(cx.listener(|this, _, window, cx| this.open_offered(window, cx))))
                .child(button("browser-dismiss", "Dismiss").on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx)))),
            (Some(Notice::Download(url)), _) => row
                .child(line(format!("The preview does not save downloads: {url}"), theme.foreground))
                .child(button("browser-open-offered", "Open externally").on_click(cx.listener(|this, _, window, cx| this.open_offered(window, cx))))
                .child(button("browser-dismiss", "Dismiss").on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx)))),
            (Some(Notice::OpenedExternally(url)), _) => row
                .child(line(format!("The page opened a new window: {url} opened in your browser."), theme.muted_foreground))
                .child(button("browser-dismiss", "Dismiss").on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx)))),
            (Some(Notice::Blocked(url)), _) => row
                .child(line(format!("Not followed: {url}"), theme.muted_foreground))
                .child(button("browser-dismiss", "Dismiss").on_click(cx.listener(|this, _, _, cx| this.dismiss_notice(cx)))),
            (None, LoadState::Loading) => row.child(line(format!("Loading {}…", self.url.as_deref().unwrap_or_default()), theme.muted_foreground)),
            (None, LoadState::Failed(err)) => row
                .child(line(format!("Could not load {}: {err}", self.url.as_deref().unwrap_or("the page")), theme.danger))
                .child(button("browser-retry", "Retry").on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
                .child(button("browser-open-failed", "Open externally").on_click(cx.listener(|this, _, window, cx| this.open_externally(window, cx)))),
            (None, LoadState::Loaded | LoadState::Blank) => return None,
        };
        Some(element.into_any_element())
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
            let element = message(format!("Browser preview of {project}"), "Its page stays open while another project is current.")
                .child(Button::new("browser-show-owner").small().outline().label(format!("Show {project}")).on_click(move |_, window, cx| {
                    workspace::update_workspace(window, cx, |ws, _, cx| ws.set_current_project(owner, cx));
                }));
            return Some(element.into_any_element());
        }
        if self.url.is_none() {
            let element = message(
                "Browser preview".into(),
                "Type an http or https address above, or a running development server such as localhost:5173.",
            );
            return Some(element.into_any_element());
        }
        let err = self.engine_error.as_ref()?;
        let element = message("No web engine".into(), err)
            .child(Button::new("browser-open-no-engine").small().outline().label("Open in browser").on_click(cx.listener(|this, _, window, cx| this.open_externally(window, cx))));
        Some(element.into_any_element())
    }
}

/// The tab menu's own items: Reload and Open externally.
fn menu_items(url: Option<String>) -> impl Fn(gpui_kit::component::menu::PopupMenu, &mut Window, &mut App) -> gpui_kit::component::menu::PopupMenu + 'static {
    move |menu, _, _| match url.clone() {
        Some(url) => menu.item(PopupMenuItem::new("Open in browser").on_click(move |_, window, cx| {
            crate::external::open_url(url.clone(), window, cx).detach();
        })),
        None => menu,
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
        self.url.clone().map(SharedString::from).unwrap_or_else(|| "no page".into())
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
        if let Some(url) = &self.url {
            info["url"] = url.clone().into();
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
        let tooltip: SharedString = self.url.clone().unwrap_or_else(|| "Browser preview".into()).into();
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
        let has_url = self.url.is_some();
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
            .child(icon_button("browser-back", IconName::ArrowLeft, "Back").disabled(!has_page).on_click(cx.listener(|this, _, _, cx| this.back(cx))))
            .child(icon_button("browser-forward", IconName::ArrowRight, "Forward").disabled(!has_page).on_click(cx.listener(|this, _, _, cx| this.forward(cx))))
            .child(icon_button("browser-reload", IconName::RotateCw, "Reload").disabled(!has_url).on_click(cx.listener(|this, _, _, cx| this.reload(cx))))
            .child(div().flex_1().min_w_0().child(Input::new(&self.address).small()))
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
            .children(self.status(cx))
            .child(page)
    }
}
