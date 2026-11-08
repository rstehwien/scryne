//! What differs between operating systems, kept here so that the rest of
//! Scryne is platform neutral and a Windows build stays possible: the login
//! shell, process ids, signals, raw paths, key chords and window options.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

use gpui_kit::WindowOptions;

/// Built for macOS: Cmd chords, its own state directory, Option composing text.
pub const MACOS: bool = cfg!(target_os = "macos");

/// `cmd-` on macOS, `ctrl-` elsewhere. `KeyBinding::new` does not resolve
/// GPUI's `secondary-` modifier (only `KeyBinding::load` with an OS does).
#[cfg(target_os = "macos")]
macro_rules! primary {
    ($keys:literal) => {
        concat!("cmd-", $keys)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! primary {
    ($keys:literal) => {
        concat!("ctrl-", $keys)
    };
}
pub(crate) use primary;

/// A primary-modifier shortcut as a tooltip writes it: `⌘S` on macOS,
/// `Ctrl+S` elsewhere.
pub fn shortcut_label(key: &str) -> String {
    shortcut_label_on(key, MACOS)
}

fn shortcut_label_on(key: &str, macos: bool) -> String {
    if macos { format!("⌘{key}") } else { format!("Ctrl+{key}") }
}

/// How `alt-<key>` is written on this platform: Option on macOS.
pub fn shortcut_label_alt(key: &str) -> String {
    shortcut_label_alt_on(key, MACOS)
}

fn shortcut_label_alt_on(key: &str, macos: bool) -> String {
    if macos { format!("⌥{key}") } else { format!("Alt+{key}") }
}

/// The main window's options on this platform. On Linux Scryne draws its own
/// decorations over a transparent background (rounded corners); elsewhere
/// the system's are used.
pub fn window_options(options: WindowOptions) -> WindowOptions {
    #[cfg(target_os = "linux")]
    let options = WindowOptions {
        window_background: gpui_kit::WindowBackgroundAppearance::Transparent,
        window_decorations: Some(gpui_kit::WindowDecorations::Client),
        ..options
    };
    options
}

#[cfg(test)]
mod tests {
    use super::{shortcut_label_alt_on, shortcut_label_on};

    #[test]
    fn shortcut_labels_follow_the_platform() {
        assert_eq!(shortcut_label_on("S", true), "⌘S");
        assert_eq!(shortcut_label_on("S", false), "Ctrl+S");
        assert_eq!(shortcut_label_alt_on("↓", true), "⌥↓");
        assert_eq!(shortcut_label_alt_on("↓", false), "Alt+↓");
    }

    #[test]
    fn primary_is_cmd_only_on_macos() {
        let key = super::primary!("k");
        assert_eq!(key, if super::MACOS { "cmd-k" } else { "ctrl-k" });
    }
}
