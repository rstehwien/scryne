//! Actions shared across modules. Panel-local actions live with their panel.

use std::path::PathBuf;

use gpui_kit::Action;
use serde::Deserialize;

/// Open a file, or focus the panel that already shows it. Dispatched by the
/// explorer and the picker; handled by the workspace.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne, no_json)]
pub struct OpenFile {
    pub path: PathBuf,
    /// Show it in Diff, a deleted file as a Diff-only panel.
    #[serde(default)]
    pub diff: bool,
    /// Show it in the preview tab (spec 008 R1); else in an ordinary tab,
    /// keeping a preview that already shows it.
    #[serde(default)]
    pub preview: bool,
}

/// Next or Previous file (spec 007 R4, spec 008 R1.4): show `to` in Diff in
/// the preview tab of `from`'s group, or focus it where it is open.
/// Dispatched by a file panel; handled by the workspace.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne, no_json)]
pub struct StepFile {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Focus a session's tab, or show the session again when no tab does.
/// Dispatched by the Projects panel; handled by the workspace.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne, no_json)]
pub struct ShowSession {
    pub id: u64,
    /// Show it in the preview tab when no tab shows it (spec 008 R1);
    /// else in an ordinary tab, keeping a preview that already shows it.
    #[serde(default)]
    pub preview: bool,
}

/// Remove a project none of whose sessions runs, closing its exited
/// sessions' tabs. Dispatched by the Projects panel; handled by the
/// workspace.
#[derive(Action, Clone, Debug, PartialEq, Eq, Deserialize)]
#[action(namespace = scryne, no_json)]
pub struct RemoveProject {
    pub project: u64,
}

gpui_kit::actions!(
    scryne,
    [
        /// Searchable list of every panel and the workspace commands
        /// (Ctrl/Cmd+K; Ctrl+Shift+K anywhere, terminals included).
        OpenPicker,
        /// Collapse or reveal the bottom "Utilities" area.
        ToggleUtilities,
        /// Collapse or reveal the left explorer area (Ctrl/Cmd+B;
        /// Ctrl+Shift+B anywhere).
        ToggleExplorer,
        /// Reveal and focus the next panel that needs attention.
        NextAttention,
        /// Start a session from `default_profile` (Ctrl+Shift+T).
        NewTerminal,
        /// Choose a launch profile, then a directory, and start a session
        /// (Ctrl/Cmd+Shift+N).
        NewSession,
        /// Make a project: a name, its items and a first session.
        NewProject,
        /// Open `settings.jsonc` in a file panel. In the New session picker.
        EditProfiles,
        /// Write the current layout to disk now.
        SaveLayout,
        /// Discard the saved layout and rebuild the default one. Also in the
        /// picker.
        ResetLayout,
        /// Read `settings.jsonc` again. A failure keeps the settings in use
        /// and says why. Also in the picker.
        ReloadSettings,
        /// Switch between the Scryne dark and light themes.
        ToggleTheme,
        /// Quit, asking first about unsaved documents (Ctrl/Cmd+Q;
        /// Ctrl+Shift+Q anywhere).
        Quit,
        /// Close the focused tab, asking first about an unsaved file
        /// (Ctrl/Cmd+W; Ctrl+Shift+W anywhere).
        CloseTab,
        /// Focus mode on or off: the center and bottom areas show only the
        /// current project's tabs and pinned ones (Ctrl/Cmd+Shift+O).
        ToggleFocusMode,
        /// Focus the Inbox, revealing its area; pressed in the Inbox, return
        /// to the panel focused before. With no rows, a status bar message
        /// (spec 010 R4.7; Ctrl/Cmd+Shift+I).
        FocusInbox,
        /// Minimize the Inbox to a strip at the top of the Projects panel:
        /// the command `inbox.minimize`, with no default key (spec 010
        /// R5.3). Also in the picker.
        MinimizeInbox,
    ]
);
