//! Scryne themes: "Scryne Dark" (default) and "Scryne Light".
//!
//! The palettes live in `assets/themes/scryne.json` in GPUI Kit's theme format
//! and are embedded at build time. Fonts are not in the file: they are picked
//! at startup from what this machine has installed, because GPUI panics on the
//! first line it lays out in a family it cannot find.

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode, ThemeRegistry, ThemeSet, scroll::ScrollbarMode};
use gpui_kit::*;

const THEMES: &str = include_str!("../assets/themes/scryne.json");

pub const DARK: &str = "Scryne Dark";
pub const LIGHT: &str = "Scryne Light";

/// UI families in order of preference. Machine-dependent: the first installed
/// one wins, and GPUI's system font is the last resort.
///
/// Families shipped as static files (a separate Bold face) come before
/// variable-font families: GPUI 0.3.10 on Linux resolves a variable font's
/// bold to its default instance, so `**bold**` and headings rendered regular
/// in Ubuntu Sans. Ubuntu Sans and Ubuntu Sans Mono stay as fallbacks.
const UI_FONTS: &[&str] = &["Inter", "Noto Sans", "Lato", "Cantarell", "Ubuntu Sans", "Inter Variable"];
/// Monospace families for terminals and editors, in order of preference.
const MONO_FONTS: &[&str] = &[
    "JetBrains Mono",
    "Fira Code",
    "Cascadia Mono",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
    "Liberation Mono",
    "Ubuntu Sans Mono",
    "Ubuntu Mono",
];

/// Register both Scryne themes and switch to Scryne Dark.
pub fn init(cx: &mut App) {
    let set: ThemeSet = match serde_json::from_str(THEMES) {
        Ok(set) => set,
        Err(err) => {
            eprintln!("scryne: embedded theme file is invalid, keeping the Kit default: {err}");
            return;
        }
    };

    let installed = cx.text_system().all_font_names();
    let ui_font = first_installed(UI_FONTS, &installed);
    let mono_font = first_installed(MONO_FONTS, &installed);

    let (mut light, mut dark) = (None, None);
    for mut config in set.themes {
        if let Some(font) = &ui_font {
            config.font_family = Some(font.clone());
        }
        if let Some(font) = &mono_font {
            config.mono_font_family = Some(font.clone());
        }
        let config = Rc::new(config);
        match config.mode {
            ThemeMode::Dark => dark = Some(config),
            ThemeMode::Light => light = Some(config),
        }
    }
    let (Some(light), Some(dark)) = (light, dark) else {
        eprintln!("scryne: theme file must define one light and one dark theme");
        return;
    };

    // Registered so the registry's reload observer (which re-resolves the
    // active themes by name) keeps finding ours.
    {
        let registry = ThemeRegistry::global_mut(cx);
        for config in [&light, &dark] {
            let json = serde_json::json!({ "name": "Scryne", "themes": [config.as_ref()] });
            if let Err(err) = registry.load_themes_from_str(&json.to_string()) {
                eprintln!("scryne: could not register {}: {err}", config.name);
            }
        }
    }
    set_themes(light, dark, cx);
    Theme::change(ThemeMode::Dark, None, cx);
    // The Kit default fades scrollbars out when idle, which hides how long a
    // file or tree is. The mode is not part of the theme, so it survives toggles.
    Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
}

fn set_themes(light: Rc<ThemeConfig>, dark: Rc<ThemeConfig>, cx: &mut App) {
    let theme = Theme::global_mut(cx);
    theme.light_theme = light;
    theme.dark_theme = dark;
}

fn first_installed(preferred: &[&str], installed: &[String]) -> Option<SharedString> {
    preferred
        .iter()
        .find(|name| installed.iter().any(|font| font == *name))
        .map(|name| SharedString::from(*name))
}

/// Switch between Scryne Dark and Scryne Light.
pub fn toggle(cx: &mut App) {
    let mode = if Theme::global(cx).is_dark() { ThemeMode::Light } else { ThemeMode::Dark };
    Theme::change(mode, None, cx);
}

/// Whether the dark theme is active.
pub fn is_dark(cx: &App) -> bool {
    Theme::global(cx).is_dark()
}
