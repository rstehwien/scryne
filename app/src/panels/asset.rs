//! Asset panel: a file Scryne shows no contents of (spec 009 R2.2–R2.3,
//! R4.3) — binary data such as a `.blend` file, video or audio asked for
//! as a diff, a file that is missing or cannot be read. It names the file
//! and why, and offers Open in default app, Copy path, Play for media and,
//! where the file may come back, Retry. It shares the `file:` key with [`super::FilePanel`],
//! so the workspace, picker and layout treat it as one more file tab.

use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex,
    menu::PopupMenuItem,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{
    App, AppContext, ClipboardItem, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Task, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::{
    ASSET_PANEL, PanelKind, ScrynePanel,
    route::{AssetReason, Media},
    tab::{self, TabFlags},
};
use crate::workspace::{
    self,
    folders::{display_path, folder_of},
    projects::Projects,
};

/// What the last Open in default app did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    Idle,
    Opening,
    Opened,
    Failed(SharedString),
}

pub struct AssetPanel {
    focus: FocusHandle,
    path: PathBuf,
    /// Asked for in Diff: Retry routes it the same way.
    diff: bool,
    reason: AssetReason,
    /// Retry found it still unavailable.
    rechecked: bool,
    launch: Launch,
    _launch_task: Option<Task<()>>,
    repo_relative: Option<SharedString>,
    flags: TabFlags,
}

impl AssetPanel {
    /// Show `path` (absolute) for `reason`.
    pub fn open(path: PathBuf, reason: AssetReason, diff: bool, cx: &mut App) -> Entity<Self> {
        let repo_relative = super::file::repo_relative(&path);
        cx.new(|cx| Self {
            focus: cx.focus_handle(),
            path,
            diff,
            reason,
            rechecked: false,
            launch: Launch::Idle,
            _launch_task: None,
            repo_relative,
            flags: TabFlags::default(),
        })
    }

    /// Rebuild from the JSON written by `dump`, with the reason found again.
    pub fn restore(info: &serde_json::Value, reason: AssetReason, cx: &mut App) -> Option<Entity<Self>> {
        let path = PathBuf::from(info.get("path")?.as_str()?);
        let diff = info.get("diff").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let panel = Self::open(path, reason, diff, cx);
        let flags = TabFlags::from_layout(info);
        panel.update(cx, |panel, _| panel.flags = flags);
        Some(panel)
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn reason(&self) -> &AssetReason {
        &self.reason
    }

    pub fn launch(&self) -> &Launch {
        &self.launch
    }

    pub fn flags(&self) -> TabFlags {
        self.flags
    }

    /// Whether Retry is offered: the file may come back or become readable.
    pub fn can_retry(&self) -> bool {
        matches!(self.reason, AssetReason::Missing | AssetReason::Unreadable(_))
    }

    /// Make the tab the preview, or an ordinary tab (spec 008 R1).
    pub fn set_preview(&mut self, preview: bool, cx: &mut Context<Self>) {
        if self.flags.preview != preview {
            self.flags.preview = preview;
            tab::flags_changed(cx);
            cx.notify();
        }
    }

    /// Pin the tab, or unpin it (spec 008 R4.4).
    pub fn set_pinned(&mut self, pinned: bool, cx: &mut Context<Self>) {
        if self.flags.pinned != pinned {
            self.flags.pinned = pinned;
            tab::flags_changed(cx);
            cx.notify();
        }
    }

    /// Open the file in its default application; the outcome shows in the
    /// panel (and a failure as a notification too).
    pub fn open_externally(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.launch = Launch::Opening;
        let task = crate::external::open(self.path.clone(), window, cx);
        self._launch_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            _ = this.update(cx, |this, cx| {
                this.launch = match result {
                    Ok(()) => Launch::Opened,
                    Err(err) => Launch::Failed(err),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Look at the file again: when it now has another surface, the
    /// workspace puts that in this tab's place; else this panel says it is
    /// still unavailable ([`Self::still_unavailable`]).
    pub fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (path, diff) = (self.path.clone(), self.diff);
        window.defer(cx, move |window, cx| {
            workspace::update_workspace(window, cx, |ws, window, cx| ws.reroute_file(&path, diff, window, cx));
        });
    }

    /// Play a video or audio file in the Browser Preview (spec 009 R4.1).
    pub fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.path.clone();
        window.defer(cx, move |window, cx| {
            workspace::update_workspace(window, cx, |ws, window, cx| drop(ws.open_page_or_say(&path, window, cx)));
        });
    }

    /// Retry found the file still unavailable, now for `reason`.
    pub fn still_unavailable(&mut self, reason: AssetReason, cx: &mut Context<Self>) {
        self.reason = reason;
        self.rechecked = true;
        cx.notify();
    }

    fn copy_path(&self, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.path.display().to_string()));
    }

    fn message(&self) -> SharedString {
        match &self.reason {
            AssetReason::Binary => "Scryne has no viewer for this kind of file.".into(),
            AssetReason::Media(Media::Video) => "A video file. Play shows it in the Browser Preview.".into(),
            AssetReason::Media(Media::Audio) => "An audio file. Play shows it in the Browser Preview.".into(),
            AssetReason::Missing => "This file is not on disk: it may have been moved or deleted.".into(),
            AssetReason::Unreadable(err) => format!("Cannot read this file: {err}").into(),
        }
    }

    /// `BLEND file · 1.2 MB`-style facts, from what is on disk.
    fn facts(&self) -> Option<String> {
        let size = std::fs::metadata(&self.path).ok()?.len();
        let kind = self
            .path
            .extension()
            .map_or_else(|| "File".into(), |ext| format!("{} file", ext.to_string_lossy().to_uppercase()));
        Some(format!("{kind} · {}", super::image::byte_size(usize::try_from(size).unwrap_or(usize::MAX))))
    }
}

/// The tab menu's own items for a file at `path`: Open in default app.
pub fn open_externally_item(path: PathBuf) -> PopupMenuItem {
    PopupMenuItem::new("Open in default app").on_click(move |_, window, cx| {
        crate::external::open(path.clone(), window, cx).detach();
    })
}

impl ScrynePanel for AssetPanel {
    fn key(&self) -> SharedString {
        format!("file:{}", self.path.display()).into()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::File
    }
    fn label(&self, _cx: &App) -> SharedString {
        self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default().into()
    }
    fn detail(&self, cx: &App) -> SharedString {
        let folders = Projects::paths(cx);
        if folder_of(&self.path, &folders).is_some() {
            return display_path(&self.path, &folders).into();
        }
        self.repo_relative.clone().unwrap_or_else(|| self.path.display().to_string().into())
    }
}

impl EventEmitter<PanelEvent> for AssetPanel {}

impl Focusable for AssetPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for AssetPanel {
    fn panel_name(&self) -> &'static str {
        ASSET_PANEL
    }

    /// Scryne closes it (see [`super::tab`]).
    fn closable(&self, _: &App) -> bool {
        false
    }

    /// Focus mode may hide it (see [`super::tab::TabFilter`]).
    fn visible(&self, cx: &App) -> bool {
        tab::TabFilter::visible(&self.key(), cx)
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self.panel_name());
        let mut info = serde_json::json!({ "path": self.path });
        if self.diff {
            info["diff"] = true.into();
        }
        self.flags.to_layout(&mut info);
        state.info = PanelInfo::panel(info);
        state
    }
}

impl Panel for AssetPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tooltip: SharedString = self.path.display().to_string().into();
        let title = h_flex()
            .id(SharedString::from(format!("tab-{}", self.key())))
            .gap_1p5()
            .items_center()
            .child(self.label(cx))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        let path = self.path.clone();
        let items = move |menu: gpui_kit::component::menu::PopupMenu, _: &mut Window, _: &mut App| {
            menu.item(open_externally_item(path.clone()))
        };
        tab::chrome(self.key(), title, self.flags, true, items, cx)
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for AssetPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let missing = self.reason == AssetReason::Missing;
        let icon = match self.reason {
            AssetReason::Missing | AssetReason::Unreadable(_) => IconName::TriangleAlert,
            _ => IconName::File,
        };
        let launch = match &self.launch {
            Launch::Idle => None,
            Launch::Opening => Some(("Opening…".to_string(), theme.muted_foreground)),
            Launch::Opened => Some(("Opened in its default app.".to_string(), theme.muted_foreground)),
            Launch::Failed(err) => Some((format!("Could not open it: {err}"), theme.danger)),
        };
        let rechecked = self.rechecked.then_some("Checked again: still unavailable.");
        v_flex()
            .id("asset-panel")
            .track_focus(&self.focus)
            .size_full()
            .bg(theme.background)
            .items_center()
            .justify_center()
            .p_6()
            .child(
                v_flex()
                    .max_w(px(560.))
                    .gap_3()
                    .items_center()
                    .child(Icon::new(icon).large().text_color(theme.muted_foreground))
                    .child(div().text_lg().child(self.label(cx)))
                    .child(
                        div()
                            .id("asset-path")
                            .max_w_full()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .text_center()
                            .child(self.path.display().to_string()),
                    )
                    .child(div().text_sm().text_center().child(self.message()))
                    .when_some(self.facts(), |this, facts| {
                        this.child(div().text_xs().text_color(theme.muted_foreground).child(facts))
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .pt_1()
                            .when(matches!(self.reason, AssetReason::Media(_)), |this| {
                                this.child(
                                    Button::new("asset-play")
                                        .small()
                                        .primary()
                                        .label("Play")
                                        .on_click(cx.listener(|this, _, window, cx| this.play(window, cx))),
                                )
                            })
                            .when(!missing, |this| {
                                this.child(
                                    Button::new("open-externally")
                                        .small()
                                        .outline()
                                        .label("Open in default app")
                                        .disabled(self.launch == Launch::Opening)
                                        .on_click(cx.listener(|this, _, window, cx| this.open_externally(window, cx))),
                                )
                            })
                            .child(
                                Button::new("copy-path")
                                    .small()
                                    .ghost()
                                    .label("Copy path")
                                    .on_click(cx.listener(|this, _, _, cx| this.copy_path(cx))),
                            )
                            .when(self.can_retry(), |this| {
                                this.child(
                                    Button::new("retry")
                                        .small()
                                        .ghost()
                                        .label("Retry")
                                        .on_click(cx.listener(|this, _, window, cx| this.retry(window, cx))),
                                )
                            }),
                    )
                    .when_some(launch, |this, (text, color)| {
                        this.child(div().text_xs().text_center().text_color(color).child(text))
                    })
                    .when_some(rechecked, |this, text| {
                        this.child(div().text_xs().text_color(theme.muted_foreground).child(text))
                    }),
            )
    }
}
