//! Long-lived sessions owned by the app, not by panels.

pub mod daemon;
pub mod identity;
pub mod launch;
pub mod restore;
pub mod status_view;
pub mod terminal;

pub use scryne_status::{osc, status};

pub use launch::SessionProfile;
pub use terminal::{Sessions, ShellSpec, TerminalSession};

pub fn init(cx: &mut gpui_kit::App) {
    terminal::init(cx);
}
