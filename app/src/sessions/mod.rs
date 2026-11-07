//! Long-lived sessions owned by the app, not by panels.

pub mod identity;
pub mod launch;
pub mod osc;
pub mod restore;
pub mod status;
pub mod terminal;

pub use launch::SessionProfile;
pub use terminal::{Sessions, ShellSpec, TerminalSession};

pub fn init(cx: &mut gpui_kit::App) {
    terminal::init(cx);
}
