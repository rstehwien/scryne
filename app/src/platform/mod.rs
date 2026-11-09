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

/// The windowed application. On Linux it connects only to X11 (XWayland in a
/// Wayland session), which native web and media views require; elsewhere it
/// is the platform's own.
pub fn application() -> gpui_kit::Application {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    return gpui_kit::platform::linux(gpui_kit::WindowingModes::X11);
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    return gpui_kit::application();
}

/// Why the windowed application cannot start, given the `DISPLAY` variable,
/// or `None` when it names an X11 display. Linux only: other platforms need
/// no display variable.
pub fn x11_startup_error(display: Option<&std::ffi::OsStr>) -> Option<String> {
    if !cfg!(any(target_os = "linux", target_os = "freebsd")) || display.is_some_and(|display| !display.is_empty()) {
        return None;
    }
    Some(
        "scryne: no X11 display (DISPLAY is not set). On Linux Scryne runs through X11; in a \
         Wayland session that is XWayland. Log in to a desktop session, or install and enable \
         XWayland (Ubuntu: sudo apt install xwayland), then start Scryne again."
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::{shortcut_label_alt_on, shortcut_label_on, x11_startup_error};

    #[test]
    fn linux_startup_needs_an_x11_display() {
        let linux = cfg!(any(target_os = "linux", target_os = "freebsd"));
        let missing = x11_startup_error(None);
        assert_eq!(missing.is_some(), linux);
        if let Some(message) = missing {
            assert!(message.contains("DISPLAY"), "{message}");
            assert!(message.contains("XWayland"), "{message}");
        }
        assert_eq!(x11_startup_error(Some("".as_ref())).is_some(), linux);
        assert_eq!(x11_startup_error(Some(":0".as_ref())), None);
    }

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
