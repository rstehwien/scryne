//! The terminal state `alacritty_terminal` keeps private, mirrored by a
//! [`Handler`] that passes every call on to the `Term` and records what the
//! call changed. The rules are `Term`'s own (0.26); a checkpoint restores
//! them, so they must stay in step with that version. `Term` leaves
//! `set_mouse_cursor_icon` at the trait's default, which is not passed on.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;

use super::screen::{Model, TITLE_BYTES};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{
    Attr, CharsetIndex, ClearMode, CursorShape, CursorStyle, Handler, Hyperlink, KeyboardModes,
    KeyboardModesApplyBehavior, LineClearMode, Mode, ModifyOtherKeys, NamedPrivateMode, PrivateMode, Rgb, ScpCharPath,
    ScpUpdateMode, StandardCharset, TabulationClearMode,
};

/// `Term`'s default tab interval.
const TAB_INTERVAL: usize = 8;
/// The deepest title stack. `Term` allows 4096, which a program could fill
/// with long titles; none nests nearly this deep.
const TITLE_STACK_MAX: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mirror {
    /// The scrolling region as screen lines, `top..bottom`.
    pub region: (usize, usize),
    pub tabs: Vec<bool>,
    /// G0 or G1 (SI and SO).
    pub active_charset: CharsetIndex,
    pub title: Option<String>,
    pub title_stack: Vec<Option<String>>,
    rows: usize,
}

impl Mirror {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            region: (0, rows),
            tabs: default_tabs(cols),
            active_charset: CharsetIndex::G0,
            title: None,
            title_stack: Vec::new(),
            rows,
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.rows = rows;
        self.region = (0, rows);
        if cols != self.tabs.len() {
            let old = self.tabs.len();
            self.tabs.resize(cols, false);
            for (col, tab) in self.tabs.iter_mut().enumerate().skip(old) {
                *tab = col % TAB_INTERVAL == 0;
            }
        }
    }

    pub fn default_tabs(&self) -> bool {
        self.tabs == default_tabs(self.tabs.len())
    }
}

fn default_tabs(cols: usize) -> Vec<bool> {
    (0..cols).map(|col| col % TAB_INTERVAL == 0).collect()
}

/// A `Term`, its mirror and its `screen-v1` model, borrowed for one parse.
pub struct Tracked<'a, T> {
    pub term: &'a mut Term<T>,
    pub mirror: &'a mut Mirror,
    pub model: &'a mut Model,
}

impl<T: EventListener> Tracked<'_, T> {
    fn cursor_col(&self) -> usize {
        self.term.grid().cursor.point.column.0
    }

    fn alt(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    /// Runs a call that may move primary lines into history, and counts
    /// them. The alternate screen keeps no history.
    fn scrolling(&mut self, call: impl FnOnce(&mut Term<T>)) {
        let alt = self.alt();
        let before = self.term.grid().history_size();
        call(self.term);
        if !alt && !self.alt() {
            self.model.moved(self.term, before);
        }
    }
}

impl<T: EventListener> Handler for Tracked<'_, T> {
    fn set_title(&mut self, mut title: Option<String>) {
        if let Some(title) = &mut title {
            title.truncate(title.floor_char_boundary(TITLE_BYTES));
        }
        self.mirror.title.clone_from(&title);
        self.term.set_title(title);
    }

    fn set_cursor_style(&mut self, style: Option<CursorStyle>) {
        self.term.set_cursor_style(style);
    }

    fn set_cursor_shape(&mut self, shape: CursorShape) {
        self.term.set_cursor_shape(shape);
    }

    fn input(&mut self, c: char) {
        self.scrolling(|term| term.input(c));
    }

    fn goto(&mut self, line: i32, col: usize) {
        self.term.goto(line, col);
    }

    fn goto_line(&mut self, line: i32) {
        self.term.goto_line(line);
    }

    fn goto_col(&mut self, col: usize) {
        self.term.goto_col(col);
    }

    fn insert_blank(&mut self, count: usize) {
        self.term.insert_blank(count);
    }

    fn move_up(&mut self, lines: usize) {
        self.term.move_up(lines);
    }

    fn move_down(&mut self, lines: usize) {
        self.term.move_down(lines);
    }

    fn identify_terminal(&mut self, intermediate: Option<char>) {
        self.term.identify_terminal(intermediate);
    }

    fn device_status(&mut self, arg: usize) {
        self.term.device_status(arg);
    }

    fn move_forward(&mut self, cols: usize) {
        self.term.move_forward(cols);
    }

    fn move_backward(&mut self, cols: usize) {
        self.term.move_backward(cols);
    }

    fn move_down_and_cr(&mut self, lines: usize) {
        self.term.move_down_and_cr(lines);
    }

    fn move_up_and_cr(&mut self, lines: usize) {
        self.term.move_up_and_cr(lines);
    }

    fn put_tab(&mut self, count: u16) {
        self.term.put_tab(count);
    }

    fn backspace(&mut self) {
        self.term.backspace();
    }

    fn carriage_return(&mut self) {
        self.term.carriage_return();
    }

    fn linefeed(&mut self) {
        self.scrolling(Term::linefeed);
    }

    fn bell(&mut self) {
        self.term.bell();
    }

    fn substitute(&mut self) {
        self.term.substitute();
    }

    fn newline(&mut self) {
        self.scrolling(Term::newline);
    }

    fn set_horizontal_tabstop(&mut self) {
        let col = self.cursor_col();
        self.mirror.tabs[col] = true;
        self.term.set_horizontal_tabstop();
    }

    fn scroll_up(&mut self, lines: usize) {
        self.scrolling(|term| term.scroll_up(lines));
    }

    fn scroll_down(&mut self, lines: usize) {
        self.term.scroll_down(lines);
    }

    fn insert_blank_lines(&mut self, lines: usize) {
        self.term.insert_blank_lines(lines);
    }

    fn delete_lines(&mut self, lines: usize) {
        self.scrolling(|term| term.delete_lines(lines));
    }

    fn erase_chars(&mut self, count: usize) {
        self.term.erase_chars(count);
    }

    fn delete_chars(&mut self, count: usize) {
        self.term.delete_chars(count);
    }

    fn move_backward_tabs(&mut self, count: u16) {
        self.term.move_backward_tabs(count);
    }

    fn move_forward_tabs(&mut self, count: u16) {
        self.term.move_forward_tabs(count);
    }

    fn save_cursor_position(&mut self) {
        self.term.save_cursor_position();
    }

    fn restore_cursor_position(&mut self) {
        self.term.restore_cursor_position();
    }

    fn clear_line(&mut self, mode: LineClearMode) {
        self.term.clear_line(mode);
    }

    fn clear_screen(&mut self, mode: ClearMode) {
        if matches!(mode, ClearMode::Saved) {
            let primary = !self.alt();
            self.term.clear_screen(mode);
            if primary {
                self.model.cleared();
            }
        } else {
            self.scrolling(|term| term.clear_screen(mode));
        }
    }

    fn clear_tabs(&mut self, mode: TabulationClearMode) {
        match mode {
            TabulationClearMode::Current => {
                let col = self.cursor_col();
                self.mirror.tabs[col] = false;
            }
            TabulationClearMode::All => self.mirror.tabs.fill(false),
        }
        self.term.clear_tabs(mode);
    }

    fn set_tabs(&mut self, interval: u16) {
        self.term.set_tabs(interval);
    }

    fn reset_state(&mut self) {
        let rows = self.mirror.rows;
        *self.mirror = Mirror::new(self.mirror.tabs.len(), rows);
        self.term.reset_state();
        self.model.cleared();
    }

    fn reverse_index(&mut self) {
        self.term.reverse_index();
    }

    fn terminal_attribute(&mut self, attr: Attr) {
        self.term.terminal_attribute(attr);
    }

    fn set_mode(&mut self, mode: Mode) {
        self.term.set_mode(mode);
    }

    fn unset_mode(&mut self, mode: Mode) {
        self.term.unset_mode(mode);
    }

    fn report_mode(&mut self, mode: Mode) {
        self.term.report_mode(mode);
    }

    fn set_private_mode(&mut self, mode: PrivateMode) {
        if mode == PrivateMode::Named(NamedPrivateMode::ColumnMode) {
            self.mirror.region = (0, self.mirror.rows);
        }
        if mode == PrivateMode::Named(NamedPrivateMode::SwapScreenAndSetRestoreCursor) && !self.alt() {
            // The primary screen is about to be hidden: publish it as it is.
            self.model.sync_primary(self.term);
        }
        self.term.set_private_mode(mode);
    }

    fn unset_private_mode(&mut self, mode: PrivateMode) {
        if mode == PrivateMode::Named(NamedPrivateMode::ColumnMode) {
            self.mirror.region = (0, self.mirror.rows);
        }
        self.term.unset_private_mode(mode);
    }

    fn report_private_mode(&mut self, mode: PrivateMode) {
        self.term.report_private_mode(mode);
    }

    fn set_scrolling_region(&mut self, top: usize, bottom: Option<usize>) {
        // `Term`'s rule: an empty region is ignored; the rest is clamped.
        let rows = self.mirror.rows;
        let bottom = bottom.unwrap_or(rows);
        if top < bottom {
            self.mirror.region = (top.saturating_sub(1).min(rows), bottom.min(rows));
        }
        self.term.set_scrolling_region(top, Some(bottom));
    }

    fn set_keypad_application_mode(&mut self) {
        self.term.set_keypad_application_mode();
    }

    fn unset_keypad_application_mode(&mut self) {
        self.term.unset_keypad_application_mode();
    }

    fn set_active_charset(&mut self, index: CharsetIndex) {
        self.mirror.active_charset = index;
        self.term.set_active_charset(index);
    }

    fn configure_charset(&mut self, index: CharsetIndex, charset: StandardCharset) {
        self.term.configure_charset(index, charset);
    }

    fn set_color(&mut self, index: usize, color: Rgb) {
        self.term.set_color(index, color);
    }

    fn dynamic_color_sequence(&mut self, prefix: String, index: usize, terminator: &str) {
        self.term.dynamic_color_sequence(prefix, index, terminator);
    }

    fn reset_color(&mut self, index: usize) {
        self.term.reset_color(index);
    }

    fn clipboard_store(&mut self, clipboard: u8, base64: &[u8]) {
        self.term.clipboard_store(clipboard, base64);
    }

    fn clipboard_load(&mut self, clipboard: u8, terminator: &str) {
        self.term.clipboard_load(clipboard, terminator);
    }

    fn decaln(&mut self) {
        self.term.decaln();
    }

    fn push_title(&mut self) {
        if self.mirror.title_stack.len() >= TITLE_STACK_MAX {
            self.mirror.title_stack.remove(0);
        }
        // Kept here alone: `Term`'s own stack is private and deeper.
        self.mirror.title_stack.push(self.mirror.title.clone());
    }

    fn pop_title(&mut self) {
        if let Some(title) = self.mirror.title_stack.pop() {
            self.set_title(title);
        }
    }

    fn text_area_size_pixels(&mut self) {
        self.term.text_area_size_pixels();
    }

    fn text_area_size_chars(&mut self) {
        self.term.text_area_size_chars();
    }

    fn set_hyperlink(&mut self, link: Option<Hyperlink>) {
        self.term.set_hyperlink(link);
    }

    fn report_keyboard_mode(&mut self) {
        self.term.report_keyboard_mode();
    }

    fn push_keyboard_mode(&mut self, mode: KeyboardModes) {
        self.term.push_keyboard_mode(mode);
    }

    fn pop_keyboard_modes(&mut self, to_pop: u16) {
        self.term.pop_keyboard_modes(to_pop);
    }

    fn set_keyboard_mode(&mut self, mode: KeyboardModes, behavior: KeyboardModesApplyBehavior) {
        self.term.set_keyboard_mode(mode, behavior);
    }

    fn set_modify_other_keys(&mut self, mode: ModifyOtherKeys) {
        self.term.set_modify_other_keys(mode);
    }

    fn report_modify_other_keys(&mut self) {
        self.term.report_modify_other_keys();
    }

    fn set_scp(&mut self, char_path: ScpCharPath, update_mode: ScpUpdateMode) {
        self.term.set_scp(char_path, update_mode);
    }
}
