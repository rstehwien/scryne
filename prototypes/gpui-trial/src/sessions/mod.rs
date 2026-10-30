//! Long-lived sessions owned by the app, not by panels.

pub mod terminal;

pub use terminal::{Sessions, ShellSpec, TerminalSession};

pub fn init(cx: &mut gpui_kit::App) {
    terminal::init(cx);
}
