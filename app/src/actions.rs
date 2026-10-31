//! Actions shared across modules. Panel-local actions live with their panel.

use std::path::PathBuf;

use gpui_kit::*;
use serde::Deserialize;

/// Open a file, or focus the panel that already shows it. Dispatched by the
/// explorer and the picker; handled by the workspace.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne, no_json)]
pub struct OpenFile {
    pub path: PathBuf,
}

gpui_kit::actions!(
    scryne,
    [
        /// Searchable list of every panel (Ctrl/Cmd+K; Ctrl+Shift+K anywhere,
        /// terminals included).
        OpenPicker,
        /// Collapse or reveal the bottom "Utilities" area.
        ToggleUtilities,
        /// Collapse or reveal the left explorer area (Ctrl/Cmd+B;
        /// Ctrl+Shift+B anywhere).
        ToggleExplorer,
        /// Reveal and focus the next panel that needs attention.
        NextAttention,
        /// Start a host shell in the Utilities area.
        NewTerminal,
        /// Write the current layout to disk now.
        SaveLayout,
        /// Discard the saved layout and rebuild the default one.
        ResetLayout,
        /// Switch between the Scryne dark and light themes.
        ToggleTheme,
        /// Quit, asking first about unsaved documents (Ctrl/Cmd+Q;
        /// Ctrl+Shift+Q anywhere).
        Quit,
    ]
);
