//! Scryne: a desktop workspace for terminals, agents and files, on GPUI Kit.
//!
//! Terminal sessions and documents live in app-level stores ([`sessions`],
//! [`documents`]); dock panels only borrow them, so moving, closing, or
//! rebuilding a panel never owns process or buffer lifetime.

pub mod actions;
pub mod attention;
pub mod config;
pub mod convert;
pub mod documents;
pub mod external;
pub mod fixture;
#[cfg(feature = "trial")]
pub mod headless;
pub mod panels;
pub mod paths;
pub mod picker;
pub mod platform;
pub mod sessions;
pub mod theme;
pub mod workspace;

pub use workspace::Workspace;

use gpui_kit::App;

/// Initialize GPUI Kit and every Scryne module. Call once, before opening a window.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    config::init(cx);
    theme::init(cx);
    attention::init(cx);
    sessions::init(cx);
    documents::init(cx);
    panels::init(cx);
    picker::init(cx);
    workspace::init(cx);
}
