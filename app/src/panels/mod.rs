//! Dock panels. Each panel is a thin view that borrows state owned elsewhere.
//!
//! Contract every panel follows (the workspace, picker, persistence, and the
//! headless trial rely on it):
//! - implements [`ScrynePanel`] with a stable [`ScrynePanel::key`];
//! - its `BasePanel::panel_name` is one of the `*_PANEL` constants below;
//! - its `BasePanel::dump` stores enough JSON in `PanelInfo::panel(..)` for its
//!   `restore` constructor to rebuild it (same key) after a layout load;
//! - it shows an attention indicator in its tab title when
//!   [`crate::attention::Attention`] has an entry for its key.

pub mod asset;
pub mod browser;
pub mod file;
pub mod image;
pub mod inbox;
pub mod projects;
pub mod route;
pub mod tab;
pub mod terminal;

use gpui_kit::{App, SharedString};

pub use asset::AssetPanel;
pub use browser::BrowserPanel;
pub use file::FilePanel;
pub use image::ImagePanel;
pub use inbox::InboxPanel;
pub use projects::ProjectsPanel;
pub use terminal::TerminalPanel;

pub const TERMINAL_PANEL: &str = "scryne.terminal";
pub const FILE_PANEL: &str = "scryne.file";
pub const IMAGE_PANEL: &str = "scryne.image";
pub const ASSET_PANEL: &str = "scryne.asset";
pub const BROWSER_PANEL: &str = "scryne.browser";
/// The Browser Preview's key: there is one (spec 009 R3.1).
pub const BROWSER_KEY: &str = "browser";
pub const EXPLORER_PANEL: &str = "scryne.explorer";
/// The explorer's key: there is one, over every workspace folder.
pub const EXPLORER_KEY: &str = "explorer";
pub const INBOX_PANEL: &str = "scryne.inbox";
/// The Inbox's key: there is one.
pub const INBOX_KEY: &str = "inbox";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelKind {
    Terminal,
    File,
    Explorer,
    Inbox,
    Browser,
}

pub trait ScrynePanel {
    /// Stable identity: `terminal:<session id>`, `file:<absolute path>`,
    /// `explorer`, `inbox`, `browser`. Also the attention key.
    fn key(&self) -> SharedString;
    fn kind(&self) -> PanelKind;
    /// Short label, as in the tab (for example `README.md`).
    fn label(&self, cx: &App) -> SharedString;
    /// Disambiguating detail for the picker (for example `repo-033/README.md`).
    fn detail(&self, cx: &App) -> SharedString;
}

pub fn init(cx: &mut App) {
    terminal::init(cx);
    file::init(cx);
    projects::init(cx);
    inbox::init(cx);
}
