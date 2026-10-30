//! Scryne GPUI trial: an isolated, throwaway component trial. Not the start of
//! the application and not a proposed architecture.
//!
//! Ownership mirrors the Electron trial: terminal sessions and documents live
//! in app-level stores ([`sessions`], [`documents`]); dock panels only borrow
//! them, so moving, closing, or rebuilding a panel never owns process or
//! buffer lifetime.

pub mod actions;
pub mod attention;
pub mod documents;
pub mod fixture;
#[cfg(feature = "trial")]
pub mod headless;
pub mod panels;
pub mod picker;
pub mod sessions;
pub mod theme;
pub mod workspace;

pub use workspace::Workspace;

use gpui_kit::App;

/// Initialize GPUI Kit and every trial module. Call once, before opening a window.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::init(cx);
    attention::init(cx);
    sessions::init(cx);
    documents::init(cx);
    panels::init(cx);
    picker::init(cx);
    workspace::init(cx);
}
