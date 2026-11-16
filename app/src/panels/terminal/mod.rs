//! Terminal panel: borrows a [`TerminalSession`] and renders its grid.
//!
//! The panel owns only view state (focus, selection drag, scroll remainder,
//! IME composition). The process, the grid, and the scrollback belong to the
//! session in [`Sessions`], so closing, moving, or rebuilding this panel never
//! touches the shell.

mod boxdraw;
mod element;
mod keys;
mod palette;
mod rename;

use std::{ops::Range, sync::Arc};

use alacritty_terminal::{
    grid::{Dimensions as _, Scroll},
    selection::{Selection, SelectionType},
    term::TermMode,
};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable,
    button::{Button, ButtonVariants as _},
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex,
    menu::{PopupMenu, PopupMenuItem},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext, Bounds, ClipboardItem, Context, CursorStyle, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, Modifiers,
    MouseButton, MouseDownEvent, MouseUpEvent, NoAction, ParentElement, Pixels, Point, Render, ScrollEvent,
    SharedString, StatefulInteractiveElement, Styled, Subscription, UTF16Selection, Window, div, point, px,
};

use super::{PanelKind, ScrynePanel, TERMINAL_PANEL, tab};
use crate::convert;
use crate::platform::{self, primary};
use crate::sessions::status;
use crate::sessions::{Sessions, ShellSpec, TerminalSession, identity, launch, restore};
use crate::workspace::badges;
use crate::workspace::projects::Projects;
use element::{GridLayout, ScrollTrack, TerminalElement};
pub use palette::Palette as TerminalPalette;

/// Key context for terminal bindings.
const CONTEXT: &str = "ScryneTerminal";

/// What a session's tab shows while the connection to its daemon is lost.
pub const DISCONNECTED: &str = "Disconnected: reconnecting";

gpui_kit::actions!(
    scryne_terminal,
    [
        /// Copy the selection to the clipboard.
        Copy,
        /// Paste the clipboard into the terminal (bracketed when enabled).
        Paste,
        /// Name the session.
        Rename,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-c", Copy, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-v", Paste, Some(CONTEXT)),
        KeyBinding::new("shift-insert", Paste, Some(CONTEXT)),
        KeyBinding::new("f2", Rename, Some(CONTEXT)),
        // Kit's Root binds these for focus traversal and copy; inside a
        // terminal they belong to the shell (completion, SIGINT).
        KeyBinding::new("tab", NoAction {}, Some(CONTEXT)),
        KeyBinding::new("shift-tab", NoAction {}, Some(CONTEXT)),
        KeyBinding::new("ctrl-c", NoAction {}, Some(CONTEXT)),
        // Workspace shortcuts on Linux and Windows (scoped to "Workspace",
        // which is shallower than this context, so these win whatever the
        // registration order). In a shell they are delete-word, kill-line,
        // back-char and XON / quoted-insert; actions run before
        // `on_key_down`, so without these the PTY would never see them.
        KeyBinding::new("ctrl-w", NoAction {}, Some(CONTEXT)),
        KeyBinding::new("ctrl-k", NoAction {}, Some(CONTEXT)),
        KeyBinding::new("ctrl-b", NoAction {}, Some(CONTEXT)),
        KeyBinding::new("ctrl-q", NoAction {}, Some(CONTEXT)),
    ]);
    // Cmd never reaches the shell, so the primary copy and paste work here.
    if platform::MACOS {
        cx.bind_keys([
            KeyBinding::new(primary!("c"), Copy, Some(CONTEXT)),
            KeyBinding::new(primary!("v"), Paste, Some(CONTEXT)),
        ]);
    }
}

pub struct TerminalPanel {
    focus: FocusHandle,
    session: Entity<TerminalSession>,
    key: SharedString,
    /// Grid placement from the last prepaint, for mouse hit testing.
    layout: Option<GridLayout>,
    /// Palette last handed to the session (for OSC color queries).
    palette: Option<palette::Palette>,
    selecting: bool,
    /// The scrollbar from the last prepaint, for presses on it.
    track: Option<ScrollTrack>,
    /// While the scrollbar thumb is dragged: where it was grabbed, from
    /// the thumb's top (spec 009 R5.3).
    scroll_drag: Option<Pixels>,
    /// Sub-line wheel remainder, in pixels.
    scroll_remainder: f32,
    /// IME composition in progress, drawn at the cursor.
    marked_text: Option<String>,
    icon: IconCache,
    flags: tab::TabFlags,
    _subscriptions: Vec<Subscription>,
}

/// The tab icon's SVG, read again only when its source changes: an SVG file
/// is not read on every frame.
#[derive(Default)]
struct IconCache(Option<(identity::IconSource, Arc<[u8]>)>);

impl IconCache {
    fn svg(&mut self, source: identity::IconSource) -> Arc<[u8]> {
        match &self.0 {
            Some((cached, svg)) if *cached == source => svg.clone(),
            _ => {
                let svg: Arc<[u8]> = source.svg().into();
                self.0 = Some((source, svg.clone()));
                svg
            }
        }
    }
}

/// What tells this session's tab from others with the same label (see
/// [`identity::suffixes`]).
pub fn label_suffix(session: &Entity<TerminalSession>, label: &SharedString, cx: &App) -> Option<String> {
    let all = Sessions::global(cx).read(cx).all();
    let entries: Vec<_> = all
        .iter()
        .map(|other| {
            let other = other.read(cx);
            (other.label(), other.repo().map(str::to_string))
        })
        .collect();
    let ix = all.iter().position(|other| other == session)?;
    debug_assert_eq!(entries[ix].0, *label);
    identity::suffixes(&entries).swap_remove(ix)
}

impl TerminalPanel {
    pub fn new(session: Entity<TerminalSession>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            let key = session.read(cx).key();
            let subscriptions = vec![
                cx.observe(&session, |_, _, cx| cx.notify()),
                cx.on_focus(&focus, window, |this: &mut Self, window, cx| this.sync_focus(window, cx)),
                cx.on_blur(&focus, window, |this: &mut Self, window, cx| this.sync_focus(window, cx)),
                // Coming back to the window with this terminal focused is
                // seeing it.
                cx.observe_window_activation(window, |this: &mut Self, window, cx| this.sync_focus(window, cx)),
                // A panel that goes away no longer has the focus.
                cx.on_release({
                    let session = session.clone();
                    move |_: &mut Self, cx: &mut App| session.update(cx, |session, cx| session.set_focused(false, cx))
                }),
            ];
            Self {
                focus,
                session,
                key,
                layout: None,
                palette: None,
                selecting: false,
                track: None,
                scroll_drag: None,
                scroll_remainder: 0.,
                marked_text: None,
                icon: IconCache::default(),
                flags: tab::TabFlags::default(),
                _subscriptions: subscriptions,
            }
        })
    }

    /// Open the Rename dialog for this session.
    pub fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        rename::open(self.session.clone(), window, cx);
    }

    pub fn session(&self) -> &Entity<TerminalSession> {
        &self.session
    }

    pub fn flags(&self) -> tab::TabFlags {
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

    /// Rebuild from the JSON written by `dump`: reattach to the live session
    /// with that id, or (after an app restart) start a new one from the
    /// stored spec under the same id so the panel key is unchanged.
    pub fn restore(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let panel = Self::restore_session(info, window, cx)?;
        let flags = tab::TabFlags::from_layout(info);
        panel.update(cx, |panel, _| panel.flags = flags);
        Some(panel)
    }

    fn restore_session(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let id = info.get("session")?.as_u64()?;
        if let Some(session) = Sessions::global(cx).read(cx).get(id) {
            return Some(Self::new(session, window, cx));
        }
        let mut spec = ShellSpec::from_layout(info);
        // A session the daemon still runs reattaches as it is (spec 011
        // R9.2); the rest relaunch.
        let banner = if Sessions::is_held(&spec.session_id, cx) {
            None
        } else {
            let latest = Sessions::global(cx).read(cx).is_latest(&spec.session_id);
            restore::apply(&mut spec, latest, &crate::config::settings(cx).profiles)
        };
        match Sessions::spawn_as(id, spec, cx) {
            Ok(session) => {
                session.update(cx, |session, cx| session.set_banner(banner, cx));
                Some(Self::new(session, window, cx))
            }
            Err(err) => {
                eprintln!("scryne: cannot restore terminal {id}: {err:#}");
                None
            }
        }
    }

    /// Window position of the center of a viewport cell, from the last layout.
    pub fn cell_center(&self, row: usize, col: usize) -> Option<Point<Pixels>> {
        let l = self.layout?;
        Some(point(l.origin.x + l.cell.width * (col as f32 + 0.5), l.origin.y + l.cell.height * (row as f32 + 0.5)))
    }

    /// The current selection as text, if any.
    pub fn selected_text(&self, cx: &App) -> Option<String> {
        self.session.read(cx).term().lock().selection_to_string()
    }

    /// Focused in the active window. Focus alone is not enough: the
    /// default-focused agent terminal keeps focus while the person is in
    /// another app, which is exactly when its attention must stay.
    fn person_is_here(&self, window: &Window) -> bool {
        window.is_window_active() && self.focus.is_focused(window)
    }

    /// Tell the session whether it has keyboard focus in the active window.
    fn sync_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
        let here = self.person_is_here(window);
        if !here {
            // A drag whose release goes elsewhere ends with the focus.
            self.release_scrollbar(cx);
        }
        self.session.update(cx, |session, cx| session.set_focused(here, cx));
    }

    /// Press the relaunch banner's button: type its line and drop the banner.
    pub fn press_banner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.session.read(cx).banner().and_then(|banner| banner.line.clone());
        match line {
            Some(line) => {
                self.session.update(cx, |session, cx| session.start_agent(cx));
                self.write(format!("{line}\r").as_bytes(), cx);
            }
            None => self.session.update(cx, |session, cx| session.set_banner(None, cx)),
        }
        window.focus(&self.focus, cx);
    }

    /// The banner at the top of a relaunched agent session that is not
    /// running: its icon, "agent not running", and Resume or Restart.
    fn render_banner(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session.read(cx);
        let banner = session.banner()?.clone();
        let tint = identity::tint(&session.spec);
        let icon = self.icon.svg(session.icon_source());
        let theme = cx.theme();
        Some(
            h_flex()
                .flex_none()
                .h(px(30.))
                .px(element::PAD_X)
                .gap_2()
                .items_center()
                .border_b_1()
                .border_color(theme.border)
                .bg(theme.muted)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(Icon::default().data(&icon).xsmall().when_some(tint, |icon, tint| icon.text_color(tint)))
                .child("agent not running")
                .when(banner.line.is_some(), |this| {
                    this.child(
                        Button::new(SharedString::from(format!("banner-{}", self.key)))
                            .xsmall()
                            .primary()
                            .label(banner.button.label())
                            .tooltip(banner.line.clone().unwrap_or_default())
                            .on_click(cx.listener(|this, _, window, cx| this.press_banner(window, cx))),
                    )
                })
                .into_any_element(),
        )
    }

    /// Typing returns the view to the live screen and drops the selection.
    fn before_input(&mut self, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.set_banner(None, cx));
        let session = self.session.read(cx);
        let mut term = session.term().lock();
        term.scroll_display(Scroll::Bottom);
        term.selection = None;
        drop(term);
        cx.notify();
    }

    /// Send a line Scryne types itself (the banner's button): not typing.
    fn write(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        self.before_input(cx);
        self.session.read(cx).write(bytes);
    }

    /// Send what the owner typed, by key or by IME.
    fn type_input(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        // Typing in a preview keeps it (spec 008 R1.5).
        self.set_preview(false, cx);
        self.before_input(cx);
        self.session.update(cx, |session, cx| session.type_input(bytes, cx));
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let mode = session.mode();
        let settings = crate::config::settings(cx);
        let shift_enter = launch::shift_enter(session.spec.profile.as_ref(), &settings.terminal.shift_enter);
        if let Some(bytes) = keys::to_esc(&event.keystroke, mode, shift_enter.as_bytes()) {
            cx.stop_propagation();
            self.type_input(&bytes, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.session.read(cx).term().lock().selection_to_string();
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.set_preview(false, cx);
            self.before_input(cx);
            self.session.update(cx, |session, cx| session.paste(&text, cx));
        }
    }

    fn display_offset(&self, cx: &App) -> usize {
        self.session.read(cx).term().lock().grid().display_offset()
    }

    fn mouse_mode(&self, modifiers: Modifiers, cx: &App) -> Option<TermMode> {
        // Shift forces local selection even when the program grabbed the mouse.
        let mode = self.session.read(cx).mode();
        (mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift).then_some(mode)
    }

    /// Clear Terminal (spec 009 R5.4): the session's screen, scrollback
    /// and selection, and this view's drag state.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        self.scroll_drag = None;
        self.scroll_remainder = 0.;
        self.session.update(cx, |session, cx| session.clear(cx));
    }

    /// Whether the scrollbar thumb is being dragged.
    pub fn dragging_scrollbar(&self) -> bool {
        self.scroll_drag.is_some()
    }

    /// The scrollbar from the last frame, while there is scrollback.
    pub fn scroll_track(&self) -> Option<ScrollTrack> {
        self.track
    }

    /// A press on the scrollbar strip grabs the thumb, or brings the thumb's
    /// middle under the pointer. It is never a selection or a click for
    /// the program. Returns whether the press was the scrollbar's.
    fn press_scrollbar(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(track) = self.track.filter(|track| track.hit().contains(&position)) else { return false };
        let (history, offset) = {
            let term = self.session.read(cx).term().lock();
            (term.grid().history_size(), term.grid().display_offset())
        };
        if history == 0 {
            return false;
        }
        let thumb = track.thumb(history, offset);
        if position.y >= thumb.top() && position.y <= thumb.bottom() {
            self.scroll_drag = Some(position.y - thumb.top());
            cx.notify();
        } else {
            self.scroll_drag = Some(thumb.size.height / 2.);
            self.drag_scrollbar(position.y, cx);
        }
        true
    }

    /// Scroll so the dragged thumb sits under the pointer at `y`, against
    /// the history as it is now (output may have added lines).
    fn drag_scrollbar(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let (Some(track), Some(grab)) = (self.track, self.scroll_drag) else { return };
        let session = self.session.read(cx);
        let mut term = session.term().lock();
        let target = track.offset_at(term.grid().history_size(), y - grab);
        let current = term.grid().display_offset();
        term.scroll_display(Scroll::Delta(convert::line(target) - convert::line(current)));
        drop(term);
        cx.notify();
    }

    /// End a thumb drag. Returns whether one was in progress.
    fn release_scrollbar(&mut self, cx: &mut Context<Self>) -> bool {
        let dragging = self.scroll_drag.take().is_some();
        if dragging {
            cx.notify();
        }
        dragging
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.press_scrollbar(event.position, cx) {
            return;
        }
        let Some(layout) = self.layout else { return };
        let (row, col, side) = layout.cell_at(event.position);
        if let Some(mode) = self.mouse_mode(event.modifiers, cx) {
            self.report_mouse(mode, 0, true, row, col, event.modifiers, cx);
            return;
        }
        let point = GridLayout::grid_point(row, col, self.display_offset(cx));
        let ty = match event.click_count {
            2 => SelectionType::Semantic,
            n if n >= 3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        let session = self.session.read(cx);
        let mut term = session.term().lock();
        match (&mut term.selection, event.modifiers.shift) {
            (Some(selection), true) => selection.update(point, side),
            _ => term.selection = Some(Selection::new(ty, point, side)),
        }
        drop(term);
        self.selecting = true;
        cx.notify();
    }

    fn drag_to(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.scroll_drag.is_some() {
            // Focus gone elsewhere ends the drag, whether or not a blur
            // was heard.
            if self.focus.is_focused(window) {
                self.drag_scrollbar(position.y, cx);
            } else {
                self.release_scrollbar(cx);
            }
            return;
        }
        if !self.selecting {
            return;
        }
        let Some(layout) = self.layout else { return };
        let (row, col, side) = layout.cell_at(position);
        // Dragging past the top or bottom edge scrolls through history.
        if position.y < layout.origin.y {
            self.session.read(cx).scroll(Scroll::Delta(1));
        } else if position.y > layout.origin.y + layout.cell.height * layout.rows as f32 {
            self.session.read(cx).scroll(Scroll::Delta(-1));
        }
        let point = GridLayout::grid_point(row, col, self.display_offset(cx));
        if let Some(selection) = self.session.read(cx).term().lock().selection.as_mut() {
            selection.update(point, side);
        }
        cx.notify();
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A thumb drag's release is not the program's either.
        if event.button == MouseButton::Left && self.release_scrollbar(cx) {
            return;
        }
        if event.button == MouseButton::Left
            && let Some(layout) = self.layout
            && let Some(mode) = self.mouse_mode(event.modifiers, cx)
            && self.focus.is_focused(window)
        {
            let (row, col, _) = layout.cell_at(event.position);
            if layout_contains(&layout, event.position) {
                self.report_mouse(mode, 0, false, row, col, event.modifiers, cx);
            }
        }
        if !self.selecting {
            return;
        }
        self.selecting = false;
        let session = self.session.read(cx);
        let mut term = session.term().lock();
        if term.selection.as_ref().is_some_and(|s| s.is_empty()) {
            term.selection = None;
        }
        drop(term);
        cx.notify();
    }

    fn handle_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(layout) = self.layout else { return };
        let line_height = layout.cell.height;
        self.scroll_remainder += f32::from(event.delta.pixel_delta(line_height).y);
        let lines = convert::to_i32(self.scroll_remainder / f32::from(line_height));
        if lines == 0 {
            return;
        }
        self.scroll_remainder -= lines as f32 * f32::from(line_height);
        cx.stop_propagation();

        let mode = self.session.read(cx).mode();
        if let Some(mode) = self.mouse_mode(event.modifiers, cx) {
            let (row, col, _) = layout.cell_at(event.position);
            let button = if lines > 0 { 64 } else { 65 };
            for _ in 0..lines.unsigned_abs().min(10) {
                self.report_mouse(mode, button, true, row, col, event.modifiers, cx);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            // Full-screen programs without mouse support get arrow keys.
            let app = mode.contains(TermMode::APP_CURSOR);
            let key: &[u8] = match (lines > 0, app) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            let bytes = key.repeat(lines.unsigned_abs() as usize);
            self.session.read(cx).write(&bytes);
        } else {
            self.session.read(cx).scroll(Scroll::Delta(lines));
            cx.notify();
        }
    }

    /// SGR (1006) mouse report, or the legacy X10 encoding when the program
    /// did not ask for SGR.
    #[allow(clippy::too_many_arguments)]
    fn report_mouse(
        &self,
        mode: TermMode,
        button: u8,
        pressed: bool,
        row: usize,
        col: usize,
        modifiers: Modifiers,
        cx: &App,
    ) {
        let mut code = button;
        if modifiers.shift {
            code += 4;
        }
        if modifiers.alt {
            code += 8;
        }
        if modifiers.control {
            code += 16;
        }
        let (x, y) = (col + 1, row + 1);
        let bytes = if mode.contains(TermMode::SGR_MOUSE) {
            format!("\x1b[<{code};{x};{y}{}", if pressed { 'M' } else { 'm' }).into_bytes()
        } else {
            // X10 encoding puts each coordinate in one byte, after 32.
            let (Ok(x @ ..=223), Ok(y @ ..=223)) = (u8::try_from(x), u8::try_from(y)) else {
                return;
            };
            let code = if pressed { code } else { 3 + (code & !3) };
            vec![0x1b, b'[', b'M', 32 + code, 32 + x, 32 + y]
        };
        self.session.read(cx).write(&bytes);
    }
}

fn layout_contains(layout: &GridLayout, pos: Point<Pixels>) -> bool {
    pos.x >= layout.origin.x
        && pos.y >= layout.origin.y
        && pos.x < layout.origin.x + layout.cell.width * layout.cols as f32
        && pos.y < layout.origin.y + layout.cell.height * layout.rows as f32
}

impl ScrynePanel for TerminalPanel {
    fn key(&self) -> SharedString {
        self.key.clone()
    }
    fn kind(&self) -> PanelKind {
        PanelKind::Terminal
    }
    fn label(&self, cx: &App) -> SharedString {
        self.session.read(cx).label()
    }
    fn detail(&self, cx: &App) -> SharedString {
        let session = self.session.read(cx);
        if let Some(title) = session.program_title().filter(|title| *title != session.label()) {
            return title;
        }
        let program = session.spec.resolved_program();
        match &session.spec.cwd {
            Some(cwd) => format!("{} — {}", cwd.display(), program).into(),
            None => program.into(),
        }
    }
}

impl EventEmitter<PanelEvent> for TerminalPanel {}

impl Focusable for TerminalPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for TerminalPanel {
    fn panel_name(&self) -> &'static str {
        TERMINAL_PANEL
    }

    /// Scryne closes it (see [`super::tab`]).
    fn closable(&self, _: &App) -> bool {
        false
    }

    /// Focus mode may hide it (see [`super::tab::TabFilter`]).
    fn visible(&self, cx: &App) -> bool {
        tab::TabFilter::visible(&self.key(), cx)
    }

    fn set_active(&mut self, _: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A tab shown or hidden changes whether its terminal has the focus.
        self.sync_focus(window, cx);
    }

    fn dump(&self, cx: &App) -> PanelState {
        let session = self.session.read(cx);
        let mut info = session.spec.to_layout();
        if let Some(object) = info.as_object_mut() {
            object.insert("session".into(), session.id.into());
            // What a relaunch needs to know of the agent (spec 006 R3.4).
            object.insert("agent".into(), session.status().is_agent().into());
            object.insert("app".into(), session.status().app().into());
        }
        self.flags.to_layout(&mut info);
        let mut state = PanelState::new(self.panel_name());
        state.info = PanelInfo::panel(info);
        state
    }
}

impl Panel for TerminalPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.session.read(cx);
        let label = session.label();
        let suffix = label_suffix(&self.session, &label, cx);
        let (status, source, unread) =
            (session.status().status(), session.status().source(), session.status().unread());
        let described = status::describe(status, source);
        let tooltip: SharedString =
            identity::tooltip(&session.spec, Projects::name(session.spec.project, cx).as_deref(), described.as_deref())
                .into();
        let tint = identity::tint(&session.spec);
        let icon = self.icon.svg(session.icon_source());
        let muted = cx.theme().muted_foreground;
        let style = badges::title_style(status, unread);
        let session = self.session.clone();
        let preview = self.flags.preview;
        let title = h_flex()
            .id(SharedString::from(format!("tab-{}", self.key)))
            .gap_1p5()
            .items_center()
            .child(badges::icon_with_badge("tab", &self.key, &icon, tint, badges::badge(status, unread), cx))
            .child(
                div()
                    .max_w(px(220.))
                    .truncate()
                    .when(style.semibold, |this| this.font_weight(FontWeight::SEMIBOLD))
                    .when(style.dimmed, |this| this.text_color(muted))
                    .child(label),
            )
            .when_some(suffix, |this, suffix| this.child(div().text_color(muted).child(suffix)))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            .on_mouse_down(MouseButton::Left, {
                let session = session.clone();
                move |event, window, cx| {
                    // On a preview, a double click keeps it instead.
                    if event.click_count == 2 && !preview {
                        rename::open(session.clone(), window, cx);
                    }
                }
            });
        tab::chrome(
            self.key.clone(),
            title,
            self.flags,
            true,
            move |menu: PopupMenu, _, _| {
                let session = session.clone();
                // Deferred until the menu has closed and given focus back, so
                // the dialog returns focus to the terminal, not the menu.
                menu.item(PopupMenuItem::new("Rename…").on_click(move |_, window, cx| {
                    let session = session.clone();
                    window.defer(cx, move |window, cx| rename::open(session, window, cx));
                }))
            },
            cx,
        )
    }

    // No `tab_name`: Kit's tab bar prefers it over `title`, which would hide
    // the status badge.

    /// The tab group's menu (spec 009 R5.4).
    fn dropdown_menu(&mut self, menu: PopupMenu, _: &mut Window, cx: &mut Context<Self>) -> PopupMenu {
        let panel = cx.entity().downgrade();
        menu.item(PopupMenuItem::new("Clear Terminal").on_click(move |_, _, cx| {
            _ = panel.update(cx, |panel, cx| panel.clear(cx));
        }))
    }

    fn inner_padding(&self, _: &App) -> bool {
        false
    }
}

impl EntityInputHandler for TerminalPanel {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        // The only "document" is the IME composition buffer.
        let marked: Vec<u16> = self.marked_text.as_deref().unwrap_or_default().encode_utf16().collect();
        let start = range.start.min(marked.len());
        let end = range.end.min(marked.len()).max(start);
        *adjusted = Some(start..end);
        Some(String::from_utf16_lossy(&marked[start..end]))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let len = self.marked_text.as_deref().map_or(0, |m| m.encode_utf16().count());
        Some(UTF16Selection { range: len..len, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked_text.as_deref().map(|m| 0..m.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.marked_text.take().is_some() {
            cx.notify();
        }
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.marked_text = None;
        if !text.is_empty() {
            // Committed text: typed characters and finished IME compositions.
            let text = text.replace('\n', "\r");
            self.type_input(text.as_bytes(), cx);
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked_text = (!text.is_empty()).then(|| text.to_string());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // Place the IME candidate window at the terminal cursor.
        let layout = self.layout?;
        let term = self.session.read(cx).term().clone();
        let term = term.lock();
        let cursor = term.grid().cursor.point;
        let row = cursor.line.0 + convert::line(term.grid().display_offset());
        let origin = point(
            layout.origin.x + layout.cell.width * cursor.column.0 as f32,
            layout.origin.y + layout.cell.height * row.max(0) as f32,
        );
        Some(Bounds::new(origin, layout.cell))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

impl Render for TerminalPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let relaunch = self.render_banner(cx);
        let theme = cx.theme();
        let session = self.session.read(cx);
        let exit = session.exit_info();
        // The last screen stays while the connection is lost (spec 011 R9.3).
        let disconnected = session.is_disconnected().then(|| (DISCONNECTED.to_string(), theme.warning));
        let banner = disconnected.or_else(|| {
            exit.map(|exit| match exit.code {
                Some(0) => ("Process exited".to_string(), theme.muted_foreground),
                Some(code) => (format!("Process exited with status {code}"), theme.danger),
                None => ("Process terminated".to_string(), theme.muted_foreground),
            })
        });
        let banner = banner.map(|(text, color)| {
            h_flex()
                .flex_none()
                .h(px(26.))
                .px(element::PAD_X)
                .gap_2()
                .items_center()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.muted)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(div().size(px(6.)).rounded_full().bg(color))
                .child(text)
        });
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(|this, _: &Rename, window, cx| this.rename(window, cx)))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_scroll(cx.listener(Self::handle_scroll))
            .cursor(CursorStyle::IBeam)
            .children(relaunch)
            .child(div().flex_1().min_h_0().size_full().child(TerminalElement::new(cx.entity())))
            .children(banner)
    }
}
