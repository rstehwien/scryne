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

use std::ops::Range;

use alacritty_terminal::{
    grid::Scroll,
    selection::{Selection, SelectionType},
    term::TermMode,
};
use gpui_kit::component::{
    ActiveTheme, IconName, Sizable,
    dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState},
    h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{PanelKind, ScrynePanel, TERMINAL_PANEL};
use crate::attention::{Attention, AttentionKind};
use crate::sessions::{Sessions, ShellSpec, TerminalSession};
use element::{GridLayout, TerminalElement};
pub use palette::Palette as TerminalPalette;

/// Key context for terminal bindings.
const CONTEXT: &str = "ScryneTerminal";

gpui_kit::actions!(
    scryne_terminal,
    [
        /// Copy the selection to the clipboard.
        Copy,
        /// Paste the clipboard into the terminal (bracketed when enabled).
        Paste,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-c", Copy, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-v", Paste, Some(CONTEXT)),
        KeyBinding::new("shift-insert", Paste, Some(CONTEXT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-c", Copy, Some(CONTEXT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-v", Paste, Some(CONTEXT)),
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
    /// Sub-line wheel remainder, in pixels.
    scroll_remainder: f32,
    /// IME composition in progress, drawn at the cursor.
    marked_text: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl TerminalPanel {
    pub fn new(session: Entity<TerminalSession>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            let key = session.read(cx).key();
            let attention = Attention::global(cx);
            let subscriptions = vec![
                cx.observe(&session, |_, _, cx| cx.notify()),
                cx.observe_in(&attention, window, |this: &mut Self, _, window, cx| {
                    // Attention raised while the person is already typing here is moot.
                    if this.person_is_here(window) {
                        this.clear_attention(cx);
                    }
                    cx.notify();
                }),
                cx.on_focus(&focus, window, |this: &mut Self, window, cx| {
                    if window.is_window_active() {
                        this.clear_attention(cx);
                    }
                }),
                // Coming back to the window with this terminal focused is
                // seeing it; attention raised while away waited for this.
                cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                    if this.person_is_here(window) {
                        this.clear_attention(cx);
                    }
                }),
            ];
            Self {
                focus,
                session,
                key,
                layout: None,
                palette: None,
                selecting: false,
                scroll_remainder: 0.,
                marked_text: None,
                _subscriptions: subscriptions,
            }
        })
    }

    pub fn session(&self) -> &Entity<TerminalSession> {
        &self.session
    }

    /// Rebuild from the JSON written by `dump`: reattach to the live session
    /// with that id, or (after an app restart) start a new one from the
    /// stored spec under the same id so the panel key is unchanged.
    pub fn restore(info: &serde_json::Value, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let id = info.get("session")?.as_u64()?;
        if let Some(session) = Sessions::global(cx).read(cx).get(id) {
            return Some(Self::new(session, window, cx));
        }
        let str_field = |name: &str| info.get(name).and_then(|v| v.as_str()).map(str::to_string);
        let list = |name: &str| -> Vec<String> {
            info.get(name)
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
                .unwrap_or_default()
        };
        let spec = ShellSpec {
            title: str_field("title").unwrap_or_default().into(),
            program: str_field("program"),
            args: list("args"),
            cwd: str_field("cwd").map(Into::into),
            env: Vec::new(),
            watch: list("watch"),
        };
        match Sessions::spawn_as(id, spec, cx) {
            Ok(session) => Some(Self::new(session, window, cx)),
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

    fn clear_attention(&self, cx: &mut App) {
        let key = self.key.clone();
        let attention = Attention::global(cx);
        if attention.read(cx).get(&key).is_some() {
            attention.update(cx, |a, cx| a.clear(&key, cx));
        }
    }

    /// Typing returns the view to the live screen and drops the selection.
    fn before_input(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let mut term = session.term().lock();
        term.scroll_display(Scroll::Bottom);
        term.selection = None;
        drop(term);
        cx.notify();
    }

    fn write(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        self.before_input(cx);
        self.session.read(cx).write(bytes);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let mode = self.session.read(cx).mode();
        if let Some(bytes) = keys::to_esc(&event.keystroke, mode) {
            cx.stop_propagation();
            self.write(&bytes, cx);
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
            self.before_input(cx);
            self.session.read(cx).paste(&text);
        }
    }

    fn display_offset(&self, cx: &App) -> usize {
        self.session.read(cx).term().lock().grid().display_offset()
    }

    fn mouse_mode(&self, modifiers: &Modifiers, cx: &App) -> Option<TermMode> {
        // Shift forces local selection even when the program grabbed the mouse.
        let mode = self.session.read(cx).mode();
        (mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift).then_some(mode)
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some(layout) = self.layout else { return };
        let (row, col, side) = layout.cell_at(event.position);
        if let Some(mode) = self.mouse_mode(&event.modifiers, cx) {
            self.report_mouse(mode, 0, true, row, col, &event.modifiers, cx);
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

    fn drag_to(&mut self, position: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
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
        if event.button == MouseButton::Left
            && let Some(layout) = self.layout
            && let Some(mode) = self.mouse_mode(&event.modifiers, cx)
            && self.focus.is_focused(window)
        {
            let (row, col, _) = layout.cell_at(event.position);
            if layout_contains(&layout, event.position) {
                self.report_mouse(mode, 0, false, row, col, &event.modifiers, cx);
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
        let lines = (self.scroll_remainder / f32::from(line_height)).trunc() as i32;
        if lines == 0 {
            return;
        }
        self.scroll_remainder -= lines as f32 * f32::from(line_height);
        cx.stop_propagation();

        let mode = self.session.read(cx).mode();
        if let Some(mode) = self.mouse_mode(&event.modifiers, cx) {
            let (row, col, _) = layout.cell_at(event.position);
            let button = if lines > 0 { 64 } else { 65 };
            for _ in 0..lines.unsigned_abs().min(10) {
                self.report_mouse(mode, button, true, row, col, &event.modifiers, cx);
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
        modifiers: &Modifiers,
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
            if x > 223 || y > 223 {
                return;
            }
            let code = if pressed { code } else { 3 + (code & !3) };
            vec![0x1b, b'[', b'M', 32 + code, 32 + x as u8, 32 + y as u8]
        };
        self.session.read(cx).write(&bytes);
    }

    fn attention_color(&self, cx: &App) -> Option<Hsla> {
        let theme = cx.theme();
        Attention::global(cx).read(cx).get(&self.key).map(|entry| match entry.kind {
            AttentionKind::Exited => theme.danger,
            AttentionKind::NeedsInput | AttentionKind::Bell => theme.warning,
        })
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
    // The label is the name Scryne gave the session ("agent", "tunnel"):
    // shells rewrite their OSC title on every prompt, which made every tab
    // read `user@host: cwd`. The program's title is shown as detail instead.
    fn label(&self, cx: &App) -> SharedString {
        self.session.read(cx).name()
    }
    fn detail(&self, cx: &App) -> SharedString {
        let session = self.session.read(cx);
        if let Some(title) = session.program_title() {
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

    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A tab shown while the window is in the background is not seen yet.
        if active && window.is_window_active() {
            self.clear_attention(cx);
        }
    }

    fn dump(&self, cx: &App) -> PanelState {
        let session = self.session.read(cx);
        let spec = &session.spec;
        let mut state = PanelState::new(self.panel_name());
        state.info = PanelInfo::panel(serde_json::json!({
            "session": session.id,
            "title": spec.title,
            "program": spec.program,
            "args": spec.args,
            "cwd": spec.cwd,
            "watch": spec.watch,
        }));
        state
    }
}

impl Panel for TerminalPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dot = self.attention_color(cx);
        h_flex()
            .gap_1p5()
            .items_center()
            .child(gpui_kit::component::Icon::new(IconName::SquareTerminal).xsmall())
            .child(self.label(cx))
            .when_some(dot, |this, color| this.child(div().size(px(7.)).rounded_full().bg(color)))
    }

    // No `tab_name`: Kit's tab bar prefers it over `title`, which would hide
    // the attention dot.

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
            self.write(text.as_bytes(), cx);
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
        let row = cursor.line.0 + term.grid().display_offset() as i32;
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
        let theme = cx.theme();
        let exit = self.session.read(cx).exit_info();
        let banner = exit.map(|exit| {
            let (text, color) = match exit.code {
                Some(0) => ("Process exited".to_string(), theme.muted_foreground),
                Some(code) => (format!("Process exited with status {code}"), theme.danger),
                None => ("Process terminated".to_string(), theme.muted_foreground),
            };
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
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_scroll(cx.listener(Self::handle_scroll))
            .cursor(CursorStyle::IBeam)
            .child(div().flex_1().min_h_0().size_full().child(TerminalElement::new(cx.entity())))
            .children(banner)
    }
}
