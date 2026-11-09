//! File panel: one panel per file, with Source / Preview (Markdown) / Diff
//! modes over the same [`Document`].
//!
//! The panel owns only view state (mode, preview, diff). The text, undo
//! history and cursor live in the document's editor buffer, so dropping and
//! rebuilding the panel (a move, a layout reload) loses nothing.

mod git;
mod preview;

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
    button::{Button, ButtonVariants as _},
    diff::{Diff, DiffFile, DiffHoverHighlight, DiffMode, DiffState},
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex,
    input::Editor,
    switch::Switch,
    tab::{Tab, TabBar},
    text::{TextView, TextViewState},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};
use serde::{Deserialize, Serialize};

use super::{FILE_PANEL, PanelKind, ProjectsPanel, ScrynePanel, tab::{self, TabFlags}};
use crate::{
    actions::StepFile,
    documents::{Document, DocumentEvent, Documents, SaveConflict},
    platform::{self, primary},
    workspace::{
        folders::{display_path, folder_of},
        projects::Projects,
    },
};
use git::GitDiff;

/// Quiet period after the last keystroke before the preview re-renders.
const PREVIEW_DEBOUNCE: Duration = Duration::from_millis(150);
/// Comfortable reading measure for the preview column.
const PREVIEW_MAX_WIDTH: f32 = 760.;
const PREVIEW_MIN_GUTTER: f32 = 28.;
/// Unchanged lines shown either side of a change in the Diff.
const DIFF_CONTEXT: usize = 3;
/// Lines a fold row's up or down disclosure opens.
const DIFF_EXPANSION: usize = 20;
/// Shortest unchanged run that folds: 2 lines or fewer always show.
const DIFF_MIN_FOLD: usize = 3;

gpui_kit::actions!(
    file_panel,
    [
        /// Show the source editor.
        ShowSource,
        /// Show the rendered Markdown preview.
        ShowPreview,
        /// Show `git diff` for the file.
        ShowDiff,
        /// Write the buffer to disk.
        Save,
        /// The project's previous changed file, in Diff (spec 007 R4).
        PreviousFile,
        /// The project's next changed file, in Diff (spec 007 R4).
        NextFile,
    ]
);

const CONTEXT: &str = "FilePanel";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(primary!("1"), ShowSource, Some(CONTEXT)),
        KeyBinding::new(primary!("2"), ShowPreview, Some(CONTEXT)),
        KeyBinding::new(primary!("3"), ShowDiff, Some(CONTEXT)),
        KeyBinding::new(primary!("s"), Save, Some(CONTEXT)),
        KeyBinding::new("alt-up", PreviousFile, Some(CONTEXT)),
        KeyBinding::new("alt-down", NextFile, Some(CONTEXT)),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileMode {
    Source,
    Preview,
    Diff,
}

enum DiffView {
    /// Not computed yet, or stale after a save / reload.
    Idle,
    Loading,
    NotRepo,
    Ignored,
    NoChanges,
    Error(SharedString),
    Ready {
        state: Entity<DiffState>,
        untracked: bool,
        additions: usize,
        deletions: usize,
    },
}

pub struct FilePanel {
    focus: FocusHandle,
    path: PathBuf,
    /// `None` for a Diff-only panel: a deleted file, not on disk (spec 007
    /// R3.2).
    document: Option<Entity<Document>>,
    mode: FileMode,
    /// Markdown only.
    preview: Option<Entity<TextViewState>>,
    /// Document revision the preview shows.
    preview_revision: Option<u64>,
    preview_task: Option<Task<()>>,
    /// Width of the preview area, measured during paint, for centring the column.
    preview_width: Rc<Cell<Pixels>>,
    diff: DiffView,
    diff_stale: bool,
    /// A `git diff` run is in flight (the shown counts may be stale).
    diff_running: bool,
    diff_task: Option<Task<()>>,
    /// Observes the current `DiffState`; replaced on each refresh.
    _diff_subscription: Option<Subscription>,
    /// The shown `DiffState` held focus at the last frame, so a refresh,
    /// which drops it, hands focus to the new one.
    diff_focused: bool,
    refocus_diff: bool,
    /// The Diff header's Whole file switch: every unchanged line, no folds.
    diff_whole_file: bool,
    /// The Diff header's Side by side switch.
    diff_side_by_side: bool,
    save_error: Option<SharedString>,
    /// `repo-033/README.md`-style label derived from the git root, if any.
    repo_relative: Option<SharedString>,
    flags: TabFlags,
    _subscriptions: Vec<Subscription>,
}

impl FilePanel {
    /// Open `path` (absolute) in a new panel. The workspace guarantees there is
    /// no other panel for the same path unless a second view was asked for.
    pub fn open(path: PathBuf, window: &mut Window, cx: &mut App) -> anyhow::Result<Entity<Self>> {
        Self::open_with_mode(path, None, window, cx)
    }

    /// Like [`Self::open`], starting in `mode` (Preview falls back to Source
    /// for non-Markdown files). `None` picks the default for the file type.
    pub fn open_with_mode(
        path: PathBuf,
        mode: Option<FileMode>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<Self>> {
        let document = Documents::open(&path, window, cx)?;
        let path = document.read(cx).path().clone();
        let markdown = document.read(cx).is_markdown();
        let mode = match mode {
            Some(FileMode::Preview) if !markdown => FileMode::Source,
            Some(mode) => mode,
            None if markdown => FileMode::Preview,
            None => FileMode::Source,
        };
        Ok(Self::new(path, Some(document), mode, window, cx))
    }

    /// A Diff-only panel for `path`, a deleted file (spec 007 R3.2): every
    /// line removed, no Source or Preview.
    pub fn open_deleted(path: PathBuf, window: &mut Window, cx: &mut App) -> Entity<Self> {
        Self::new(path, None, FileMode::Diff, window, cx)
    }

    fn new(path: PathBuf, document: Option<Entity<Document>>, mode: FileMode, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let markdown = document.as_ref().is_some_and(|doc| doc.read(cx).is_markdown());
        let repo_relative = repo_relative(&path);
        cx.new(|cx| {
            let focus = cx.focus_handle();
            let preview = document.as_ref().filter(|_| markdown).map(|document| {
                let text = document.read(cx).text(cx);
                cx.new(|cx| TextViewState::markdown(&text, cx))
            });
            let preview_revision = preview.as_ref().zip(document.as_ref()).map(|(_, doc)| doc.read(cx).revision());
            let mut subscriptions = vec![cx.on_focus(&focus, window, |this: &mut Self, window, cx| this.focus_mode_target(window, cx))];
            if let Some(document) = &document {
                subscriptions.push(cx.subscribe(document, Self::on_document_event));
            }
            let mut this = Self {
                focus,
                path,
                document,
                mode,
                preview,
                preview_revision,
                preview_task: None,
                preview_width: Rc::new(Cell::new(px(0.))),
                diff: DiffView::Idle,
                diff_stale: true,
                diff_running: false,
                diff_task: None,
                _diff_subscription: None,
                diff_focused: false,
                refocus_diff: false,
                diff_whole_file: false,
                diff_side_by_side: false,
                save_error: None,
                repo_relative,
                flags: TabFlags::default(),
                _subscriptions: subscriptions,
            };
            // Run even outside Diff mode: the result decides whether the Diff
            // tab is offered at all.
            this.refresh_diff(cx);
            this
        })
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn flags(&self) -> TabFlags {
        self.flags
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

    /// The open document; `None` for a Diff-only panel.
    pub fn document(&self) -> Option<&Entity<Document>> {
        self.document.as_ref()
    }

    /// A deleted file's panel: Diff only (spec 007 R3.2).
    pub fn is_diff_only(&self) -> bool {
        self.document.is_none()
    }

    pub fn mode(&self) -> FileMode {
        self.mode
    }

    /// Rebuild from the JSON written by `dump`.
    pub fn restore(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let path = PathBuf::from(info.get("path")?.as_str()?);
        let mode = info.get("mode").and_then(|m| serde_json::from_value(m.clone()).ok());
        match Self::open_with_mode(path, mode, window, cx) {
            Ok(panel) => {
                let flags = TabFlags::from_layout(info);
                panel.update(cx, |panel, _| panel.flags = flags);
                Some(panel)
            }
            Err(err) => {
                eprintln!("file panel: cannot restore: {err:#}");
                None
            }
        }
    }

    /// Switch mode. Preview is ignored for non-Markdown files, and Diff once
    /// `git diff` has found nothing to show (outside a repository, ignored,
    /// unchanged, or failed). While the first diff is still running Diff is
    /// accepted, and falls back if the result has nothing to show.
    pub fn set_mode(&mut self, mode: FileMode, window: &mut Window, cx: &mut Context<Self>) {
        if mode == FileMode::Preview && self.preview.is_none() || mode != FileMode::Diff && self.is_diff_only() {
            return;
        }
        if mode == FileMode::Diff && !self.diff_available() && !self.diff_pending() {
            return;
        }
        self.mode = mode;
        match mode {
            FileMode::Preview => self.sync_preview(cx),
            FileMode::Diff if self.diff_stale => self.refresh_diff(cx),
            _ => {}
        }
        self.focus_mode_target(window, cx);
        cx.notify();
    }

    /// Open or focus the project's next (or previous) changed file in Diff,
    /// in this panel's tab group (spec 007 R4). Nothing at either end, or
    /// with no Projects panel.
    fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = ProjectsPanel::changed_neighbour(&self.path, forward, cx) {
            window.dispatch_action(Box::new(StepFile { from: self.path.clone(), to }), cx);
        }
    }

    /// Save the document; a failure is shown in the panel. A disk change
    /// found by the save shows as the conflict banner instead.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else { return };
        let result = document.update(cx, |doc, cx| doc.save(cx));
        self.save_error = result
            .err()
            .filter(|err| !err.is::<SaveConflict>())
            .map(|err| format!("{err:#}").into());
        cx.notify();
    }

    /// Save over whatever is on disk (the conflict banner's "Save mine").
    pub fn force_save(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else { return };
        let result = document.update(cx, |doc, cx| doc.force_save(cx));
        self.save_error = result.err().map(|err| format!("{err:#}").into());
        cx.notify();
    }

    /// `(additions, deletions)` of the last finished `git diff` (`(0, 0)` when
    /// the file matches HEAD). `None` before a diff ran, while one is running,
    /// and outside a repository or on error.
    pub fn diff_stats(&self) -> Option<(usize, usize)> {
        if self.diff_running {
            return None;
        }
        match &self.diff {
            DiffView::Ready {
                additions, deletions, ..
            } => Some((*additions, *deletions)),
            DiffView::NoChanges => Some((0, 0)),
            _ => None,
        }
    }

    /// Whether the last `git diff` found changes, so Diff mode has something
    /// to show.
    pub fn diff_available(&self) -> bool {
        matches!(self.diff, DiffView::Ready { .. })
    }

    /// The view of the last `git diff` with changes, if any.
    pub fn diff_state(&self) -> Option<&Entity<DiffState>> {
        match &self.diff {
            DiffView::Ready { state, .. } => Some(state),
            _ => None,
        }
    }

    /// The Diff header's (Whole file, Side by side) switches.
    pub fn diff_switches(&self) -> (bool, bool) {
        (self.diff_whole_file, self.diff_side_by_side)
    }

    /// Show every unchanged line, or fold the unchanged runs again (closing
    /// any opened by hand).
    pub fn set_diff_whole_file(&mut self, on: bool, cx: &mut Context<Self>) {
        self.diff_whole_file = on;
        if let Some(state) = self.diff_state().cloned() {
            state.update(cx, |state, cx| {
                if on { state.expand_unchanged(cx) } else { state.collapse_unchanged(cx) }
            });
        }
        cx.notify();
    }

    /// Show the old and new versions in two columns, or one.
    pub fn set_diff_side_by_side(&mut self, on: bool, cx: &mut Context<Self>) {
        self.diff_side_by_side = on;
        if let Some(state) = self.diff_state().cloned() {
            state.update(cx, |state, cx| state.set_mode(diff_mode(on), cx));
        }
        cx.notify();
    }

    /// No `git diff` result yet.
    fn diff_pending(&self) -> bool {
        matches!(self.diff, DiffView::Idle | DiffView::Loading)
    }

    /// The mode a file opens in when none is asked for.
    fn default_mode(&self) -> FileMode {
        if self.preview.is_some() { FileMode::Preview } else { FileMode::Source }
    }

    /// Whether the preview has caught up with the buffer (for tests).
    pub fn preview_is_current(&self, cx: &App) -> bool {
        self.document.as_ref().is_some_and(|doc| self.preview_revision == Some(doc.read(cx).revision()))
    }

    fn focus_mode_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.mode {
            FileMode::Source => {
                if let Some(document) = &self.document {
                    let editor = document.read(cx).editor().clone();
                    editor.update(cx, |editor, cx| editor.focus(window, cx));
                }
            }
            FileMode::Diff => {
                if let DiffView::Ready { state, .. } = &self.diff {
                    window.focus(&state.focus_handle(cx), cx);
                } else if !self.focus.is_focused(window) {
                    window.focus(&self.focus, cx);
                }
            }
            FileMode::Preview => {
                if let Some(preview) = &self.preview {
                    window.focus(&preview.read(cx).focus_handle().clone(), cx);
                }
            }
        }
    }

    fn on_document_event(&mut self, _: Entity<Document>, event: &DocumentEvent, cx: &mut Context<Self>) {
        match event {
            DocumentEvent::Edited => self.schedule_preview(cx),
            DocumentEvent::Reloaded => {
                self.sync_preview(cx);
                self.invalidate_diff(cx);
            }
            DocumentEvent::Saved => {
                self.save_error = None;
                self.invalidate_diff(cx);
            }
            // Editing a preview keeps it, so a preview is never dirty
            // (spec 008 R1.5).
            DocumentEvent::DirtyChanged => {
                if self.document.as_ref().is_some_and(|doc| doc.read(cx).is_dirty()) {
                    self.set_preview(false, cx);
                }
            }
            DocumentEvent::ConflictChanged => {}
        }
        cx.notify();
    }

    /// Re-render the preview after a quiet period, and only while it shows.
    fn schedule_preview(&mut self, cx: &mut Context<Self>) {
        if self.preview.is_none() || self.mode != FileMode::Preview {
            return;
        }
        self.preview_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PREVIEW_DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| this.sync_preview(cx));
        }));
    }

    fn sync_preview(&mut self, cx: &mut Context<Self>) {
        let (Some(preview), Some(document)) = (self.preview.clone(), self.document.clone()) else { return };
        self.preview_task = None;
        let revision = document.read(cx).revision();
        if self.preview_revision == Some(revision) {
            return;
        }
        let text = document.read(cx).text(cx);
        preview.update(cx, |state, cx| state.set_text(&text, cx));
        self.preview_revision = Some(revision);
        cx.notify();
    }

    fn invalidate_diff(&mut self, cx: &mut Context<Self>) {
        self.diff_stale = true;
        self.refresh_diff(cx);
    }

    /// Run `git diff` for the file on the background executor.
    pub fn refresh_diff(&mut self, cx: &mut Context<Self>) {
        self.diff_stale = false;
        self.diff_running = true;
        if !matches!(self.diff, DiffView::Ready { .. }) {
            self.diff = DiffView::Loading;
        }
        let path = self.path.clone();
        let job = cx.background_spawn(async move { git::diff_file(&path) });
        self.diff_task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.diff_running = false;
                this._diff_subscription = None;
                this.refocus_diff = this.diff_focused;
                this.diff = match result {
                    Ok(GitDiff::NotRepo) => DiffView::NotRepo,
                    Ok(GitDiff::Ignored) => DiffView::Ignored,
                    Ok(GitDiff::NoChanges) => DiffView::NoChanges,
                    Ok(GitDiff::Patch { patch, untracked, .. }) => match DiffFile::parse(&patch) {
                        Ok(files) => {
                            let (additions, deletions) = files
                                .iter()
                                .fold((0, 0), |(a, d), f| (a + f.additions(), d + f.deletions()));
                            // A new state each time: `set_files` would reset
                            // the folds and scroll anyway. The switches carry over.
                            let (whole_file, side_by_side) = this.diff_switches();
                            let state = cx.new(|cx| {
                                let mut state = DiffState::new(files, cx)
                                    .with_context_lines(Some(DIFF_CONTEXT))
                                    .with_expansion_lines(DIFF_EXPANSION)
                                    .with_min_collapsed_lines(DIFF_MIN_FOLD)
                                    .with_mode(diff_mode(side_by_side));
                                if whole_file {
                                    state.expand_unchanged(cx);
                                }
                                state
                            });
                            this._diff_subscription = Some(cx.observe(&state, |_, _, cx| cx.notify()));
                            DiffView::Ready {
                                state,
                                untracked,
                                additions,
                                deletions,
                            }
                        }
                        Err(err) => DiffView::Error(format!("cannot parse git diff: {err:?}").into()),
                    },
                    Err(err) => DiffView::Error(format!("{err:#}").into()),
                };
                // Nothing to diff any more (committed, reverted, or never in a
                // repository): leave Diff mode rather than show an empty view.
                // A Diff-only panel has no other mode and says so instead.
                if this.mode == FileMode::Diff && !this.diff_available() && !this.is_diff_only() {
                    this.mode = this.default_mode();
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// An HTML page's Preview (spec 009 R2.1): its saved page in the
    /// Browser Preview, beside this source.
    pub fn show_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document.is_none() || !super::route::is_html(&self.path) {
            return;
        }
        let path = self.path.clone();
        window.defer(cx, move |window, cx| {
            crate::workspace::update_workspace(window, cx, |ws, window, cx| drop(ws.open_page_or_say(&path, window, cx)));
        });
    }

    /// Preview (the shortcut): Markdown's mode, or an HTML page in the
    /// browser.
    fn on_show_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.preview.is_some() {
            true => self.set_mode(FileMode::Preview, window, cx),
            false => self.show_page(window, cx),
        }
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let page = doc_is_page(self);
        let doc = self.document.as_ref().map(|doc| doc.read(cx));
        let markdown = self.preview.is_some();
        let mut modes = if doc.is_some() { vec![FileMode::Source] } else { Vec::new() };
        if markdown {
            modes.push(FileMode::Preview);
        }
        if self.diff_available() || self.mode == FileMode::Diff {
            modes.push(FileMode::Diff);
        }
        let selected = modes.iter().position(|m| *m == self.mode).unwrap_or(0);
        let facts = doc.map(|doc| doc.format().labels()).unwrap_or_default();
        let dirty = doc.is_some_and(|doc| doc.is_dirty());
        let panel = cx.entity().downgrade();
        let tabs = TabBar::new("file-mode")
            .segmented()
            .xsmall()
            .selected_index(selected)
            .children(modes.iter().map(|mode| {
                let (label, icon) = match mode {
                    FileMode::Source => ("Source", IconName::FileText),
                    FileMode::Preview => ("Preview", IconName::Eye),
                    FileMode::Diff => ("Diff", IconName::Replace),
                };
                Tab::new().px_2().prefix(Icon::new(icon).xsmall()).label(label)
            }))
            .on_click({
                let modes = modes.clone();
                move |ix: &usize, window, cx| {
                    let Some(mode) = modes.get(*ix).copied() else { return };
                    let _ = panel.update(cx, |this, cx| this.set_mode(mode, window, cx));
                }
            });

        h_flex()
            .flex_none()
            .h(px(36.))
            .px_3()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(self.detail(cx)),
                    )
                    .children(facts.into_iter().map(|fact| {
                        div()
                            .flex_none()
                            .px_1p5()
                            .rounded(theme.radius)
                            .bg(theme.muted)
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(fact)
                    })),
            )
            .when(dirty, |this| {
                this.child(
                    Button::new("save")
                        .xsmall()
                        .ghost()
                        .label("Save")
                        .tooltip(format!("Save ({})", platform::shortcut_label("S")))
                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                )
            })
            .when(page, |this| {
                this.child(
                    Button::new("file-show-page")
                        .xsmall()
                        .ghost()
                        .icon(IconName::Globe)
                        .label("Preview")
                        .tooltip(format!("Preview the saved page ({})", platform::shortcut_label("2")))
                        .on_click(cx.listener(|this, _, window, cx| this.show_page(window, cx))),
                )
            })
            // A lone "Source" switch is noise; show the switcher only with a choice.
            .when(modes.len() > 1, |this| this.child(div().flex_none().child(tabs)))
    }

    fn render_banners(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let conflict = self.document.as_ref().and_then(|doc| doc.read(cx).conflict().cloned());
        let dirty = self.document.as_ref().is_some_and(|doc| doc.read(cx).is_dirty());
        let banner = |id: &'static str, color: Hsla, icon: IconName, message: SharedString| {
            h_flex()
                .id(id)
                .flex_none()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .bg(color.opacity(0.10))
                .border_b_1()
                .border_color(color.opacity(0.35))
                .text_sm()
                .child(Icon::new(icon).small().text_color(color))
                .child(div().flex_1().min_w_0().child(message))
        };
        v_flex()
            .flex_none()
            .when_some(conflict, |this, conflict| {
                let message: SharedString = if conflict.disk_text.is_some() {
                    if dirty {
                        "This file changed on disk while you have unsaved edits.".into()
                    } else {
                        "This file changed on disk before it could be saved.".into()
                    }
                } else {
                    "This file was deleted on disk. Saving will recreate it.".into()
                };
                let can_reload = conflict.disk_text.is_some();
                this.child(
                    banner("conflict", theme.warning, IconName::TriangleAlert, message)
                        .when(can_reload, |this| {
                            this.child(
                                Button::new("reload")
                                    .xsmall()
                                    .outline()
                                    .label("Reload from disk")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let Some(document) = this.document.clone() else { return };
                                        let result = document.update(cx, |doc, cx| doc.reload_from_disk(window, cx));
                                        if let Err(err) = result {
                                            this.save_error = Some(format!("{err:#}").into());
                                        }
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            Button::new("save-mine")
                                .xsmall()
                                .outline()
                                .label("Save mine")
                                .tooltip("Overwrite the file on disk with this buffer")
                                .on_click(cx.listener(|this, _, _, cx| this.force_save(cx))),
                        )
                        .child(
                            Button::new("keep")
                                .xsmall()
                                .ghost()
                                .label("Keep my version")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(document) = &this.document {
                                        document.update(cx, |doc, cx| doc.dismiss_conflict(cx));
                                    }
                                })),
                        ),
                )
            })
            .when_some(self.save_error.clone(), |this, err| {
                this.child(banner("save-error", theme.danger, IconName::CircleAlert, err))
            })
    }

    fn render_source(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(document) = &self.document else { return self.render_diff(cx) };
        let theme = cx.theme();
        let editor = document.read(cx).editor().clone();
        div()
            .id("source")
            .size_full()
            .font_family(theme.mono_font_family.clone())
            .text_size(theme.mono_font_size)
            .child(Editor::new(&editor).h(relative(1.)).bordered(false).p_0().border_0())
            .into_any_element()
    }

    fn render_preview(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(state) = self.preview.clone() else {
            return div().into_any_element();
        };
        let base_dir = self.path.parent().map(Path::to_path_buf).unwrap_or_default();
        // Centre a reading column, but keep the scrollbar at the panel edge by
        // padding the scrollable view instead of narrowing it.
        let width = self.preview_width.get();
        let gutter = ((width - px(PREVIEW_MAX_WIDTH)) / 2.).max(px(PREVIEW_MIN_GUTTER));
        let measured = self.preview_width.clone();
        let view_id = cx.entity_id();
        div()
            .id("preview")
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        if measured.get() != bounds.size.width {
                            measured.set(bounds.size.width);
                            cx.notify(view_id);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                TextView::new(&state)
                    .scrollable(true)
                    .selectable(true)
                    .image_source(preview::image_resolver(base_dir.clone()))
                    .on_link_click(preview::link_handler(base_dir))
                    .blockquote_style(blockquote_style(cx.theme()))
                    .size_full()
                    // A small top inset only: bottom padding on the scroll
                    // viewport would clip content short of the panel edge.
                    .px(gutter)
                    .pt_4(),
            )
            .into_any_element()
    }

    fn render_diff(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let message = |title: &str, detail: Option<SharedString>| {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_1()
                .child(div().text_sm().font_medium().child(title.to_string()))
                .when_some(detail, |this, detail| {
                    this.child(
                        div()
                            .max_w(px(520.))
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(detail),
                    )
                })
                .into_any_element()
        };
        let dirty_note = self
            .document
            .as_ref()
            .is_some_and(|doc| doc.read(cx).is_dirty())
            .then(|| SharedString::from("Unsaved edits are not included until you save."));
        match &self.diff {
            DiffView::Idle | DiffView::Loading => message("Running git diff…", None),
            DiffView::NotRepo => message(
                "Not in a git repository",
                Some("Diff compares the file with its git HEAD.".into()),
            ),
            DiffView::Ignored => message(
                "Ignored by git",
                Some("A .gitignore rule matches this file, so git does not track it.".into()),
            ),
            DiffView::NoChanges => message(
                "No changes",
                Some(dirty_note.unwrap_or_else(|| "The file matches HEAD.".into())),
            ),
            DiffView::Error(err) => message("git diff failed", Some(err.clone())),
            DiffView::Ready {
                state,
                untracked,
                additions,
                deletions,
            } => v_flex()
                .size_full()
                .child(
                    h_flex()
                        .flex_none()
                        .px_3()
                        .py_1()
                        .gap_3()
                        .items_center()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .border_b_1()
                        .border_color(theme.border)
                        .child(div().text_color(theme.success).child(format!("+{additions}")))
                        .child(div().text_color(theme.danger).child(format!("−{deletions}")))
                        .when(*untracked, |this| this.child("Untracked: shown as all added"))
                        .child(
                            Switch::new("diff-whole-file")
                                .xsmall()
                                .label("Whole file")
                                .checked(self.diff_whole_file)
                                .tooltip("Show every unchanged line")
                                .on_click(cx.listener(|this, on: &bool, _, cx| this.set_diff_whole_file(*on, cx))),
                        )
                        .child(
                            Switch::new("diff-side-by-side")
                                .xsmall()
                                .label("Side by side")
                                .checked(self.diff_side_by_side)
                                .tooltip("Show the old and new versions in two columns")
                                .on_click(cx.listener(|this, on: &bool, _, cx| this.set_diff_side_by_side(*on, cx))),
                        )
                        .when_some(dirty_note, |this, note| this.child(note))
                        .child(div().flex_1())
                        .map(|this| {
                            let (previous, next) = ProjectsPanel::changed_neighbours(&self.path, cx);
                            this.child(
                                Button::new("previous-file")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::ArrowUp)
                                    .disabled(previous.is_none())
                                    .tooltip(format!("Previous file ({})", platform::shortcut_label_alt("↑")))
                                    .on_click(cx.listener(|this, _, window, cx| this.step(false, window, cx))),
                            )
                            .child(
                                Button::new("next-file")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::ArrowDown)
                                    .disabled(next.is_none())
                                    .tooltip(format!("Next file ({})", platform::shortcut_label_alt("↓")))
                                    .on_click(cx.listener(|this, _, window, cx| this.step(true, window, cx))),
                            )
                        })
                        .child(
                            Button::new("refresh-diff")
                                .xsmall()
                                .ghost()
                                .icon(IconName::RefreshCw)
                                .tooltip("Run git diff again")
                                .on_click(cx.listener(|this, _, _, cx| this.refresh_diff(cx))),
                        ),
                )
                .child(
                    Diff::new(state)
                        .flex_1()
                        .w_full()
                        .hover_highlight(DiffHoverHighlight::Line)
                        .header_visible(false),
                )
                .into_any_element(),
        }
    }
}

/// Whether the panel holds an HTML page's editable source.
fn doc_is_page(panel: &FilePanel) -> bool {
    panel.document.is_some() && super::route::is_html(&panel.path)
}

fn diff_mode(side_by_side: bool) -> DiffMode {
    if side_by_side { DiffMode::Split } else { DiffMode::Unified }
}

/// Blockquotes carry the owner's `> Decision:` notes, so they read as callouts:
/// a tinted card with an accent rule rather than gpui-kit's muted grey quote.
fn blockquote_style(theme: &gpui_kit::component::Theme) -> StyleRefinement {
    StyleRefinement::default()
        .bg(theme.primary.opacity(0.07))
        .border_l_4()
        .border_color(theme.primary.opacity(0.55))
        .rounded_r(theme.radius)
        .py_2()
        .pr_4()
        .pl_4()
        .text_color(theme.foreground.opacity(0.9))
}

/// `<repo dir>/<path in repo>` when the file is inside a git work tree.
pub(super) fn repo_relative(path: &Path) -> Option<SharedString> {
    let root = path.ancestors().skip(1).find(|dir| dir.join(".git").exists())?;
    let inner = path.strip_prefix(root).ok()?;
    let name = root.file_name()?;
    Some(Path::new(name).join(inner).display().to_string().into())
}

impl ScrynePanel for FilePanel {
    fn key(&self) -> SharedString {
        format!("file:{}", self.path.display()).into()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::File
    }
    fn label(&self, _cx: &App) -> SharedString {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
            .into()
    }
    fn detail(&self, cx: &App) -> SharedString {
        let folders = Projects::paths(cx);
        if folder_of(&self.path, &folders).is_some() {
            return display_path(&self.path, &folders).into();
        }
        self.repo_relative
            .clone()
            .unwrap_or_else(|| self.path.display().to_string().into())
    }
}

impl EventEmitter<PanelEvent> for FilePanel {}

impl Focusable for FilePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for FilePanel {
    fn panel_name(&self) -> &'static str {
        FILE_PANEL
    }

    /// Scryne closes it (see [`super::tab`]).
    fn closable(&self, _: &App) -> bool {
        false
    }

    /// Focus mode may hide it (see [`super::tab::TabFilter`]).
    fn visible(&self, cx: &App) -> bool {
        tab::TabFilter::visible(&self.key(), cx)
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        if active {
            // A commit or checkout elsewhere changes the diff without touching
            // the file, so check again whenever the tab is shown.
            if !self.diff_running {
                self.refresh_diff(cx);
            }
        }
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self.panel_name());
        let mut info = serde_json::json!({ "path": self.path, "mode": self.mode });
        self.flags.to_layout(&mut info);
        state.info = PanelInfo::panel(info);
        state
    }
}

impl Panel for FilePanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let dirty = self.document.as_ref().is_some_and(|doc| doc.read(cx).is_dirty());
        // Another open document with the same file name: show the parent
        // folder too, so duplicate `README.md` tabs can be told apart.
        let label = self.label(cx);
        let duplicate = Documents::global(cx).read(cx).all().any(|doc| {
            let path = doc.read(cx).path();
            path != &self.path && path.file_name() == self.path.file_name()
        });
        let parent = duplicate
            .then(|| self.path.parent()?.file_name().map(|n| n.to_string_lossy().to_string()))
            .flatten();
        let tooltip: SharedString = self.path.display().to_string().into();
        let title = h_flex()
            .id(SharedString::from(format!("tab-{}", self.key())))
            .gap_1p5()
            .items_center()
            .child(label)
            .when_some(parent, |this, parent| {
                this.child(div().text_xs().text_color(theme.muted_foreground).child(parent))
            })
            .when(dirty, |this| {
                this.child(div().text_xs().text_color(theme.muted_foreground).child("●"))
            })
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx));
        let path = self.path.clone();
        let deleted = self.document.is_none();
        let items = move |menu: gpui_kit::component::menu::PopupMenu, _: &mut Window, _: &mut App| {
            if deleted { menu } else { menu.item(super::asset::open_externally_item(path.clone())) }
        };
        tab::chrome(self.key(), title, self.flags, true, items, cx)
    }

    // No `tab_name`: Kit's tab bar prefers it over `title`, which would hide
    // the dirty and attention dots.

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl Render for FilePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.diff_focused = self.diff_state().is_some_and(|state| state.focus_handle(cx).is_focused(window));
        // The dock focuses the panel itself; hand focus to the mode's content.
        // (`on_focus` alone misses a focus set before the first frame.)
        if self.focus.is_focused(window) || std::mem::take(&mut self.refocus_diff) {
            let this = cx.entity();
            window.defer(cx, move |window, cx| {
                this.update(cx, |this, cx| this.focus_mode_target(window, cx));
            });
        }
        let body = match self.mode {
            FileMode::Source => self.render_source(cx),
            FileMode::Preview => self.render_preview(cx),
            FileMode::Diff => self.render_diff(cx),
        };
        v_flex()
            .id("file-panel")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .bg(cx.theme().background)
            .on_action(cx.listener(|this, _: &ShowSource, window, cx| this.set_mode(FileMode::Source, window, cx)))
            .on_action(cx.listener(|this, _: &ShowPreview, window, cx| this.on_show_preview(window, cx)))
            .on_action(cx.listener(|this, _: &ShowDiff, window, cx| this.set_mode(FileMode::Diff, window, cx)))
            .on_action(cx.listener(|this, _: &Save, _, cx| this.save(cx)))
            .on_action(cx.listener(|this, _: &PreviousFile, window, cx| this.step(false, window, cx)))
            .on_action(cx.listener(|this, _: &NextFile, window, cx| this.step(true, window, cx)))
            .child(self.render_toolbar(cx))
            .child(self.render_banners(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}
