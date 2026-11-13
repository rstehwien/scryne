//! The window's size, place and state across relaunches, kept in
//! `layout.json` beside the dock. Wayland gives no window a place of its
//! own, so there the compositor places it and only the size and state
//! come back.

use std::path::Path;

use gpui_kit::{Bounds, Pixels, Size, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowMode {
    Windowed,
    Maximized,
    Fullscreen,
}

/// The window as saved: its bounds when windowed (for a maximized or full
/// screen window, the bounds it returns to) and its mode.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub mode: WindowMode,
}

impl SavedWindow {
    pub fn from_bounds(bounds: WindowBounds) -> Self {
        let (b, mode) = match bounds {
            WindowBounds::Windowed(b) => (b, WindowMode::Windowed),
            WindowBounds::Maximized(b) => (b, WindowMode::Maximized),
            WindowBounds::Fullscreen(b) => (b, WindowMode::Fullscreen),
        };
        Self {
            x: b.origin.x.into(),
            y: b.origin.y.into(),
            width: b.size.width.into(),
            height: b.size.height.into(),
            mode,
        }
    }

    /// The bounds to open with, given the displays (the primary first) and
    /// the window's minimum size. A window that would sit on no display, or
    /// is bigger than its display, is moved and shrunk to fit the display
    /// holding its centre, else the first.
    pub fn to_bounds(self, displays: &[Bounds<Pixels>], min: Size<Pixels>) -> WindowBounds {
        let mut b = Bounds::new(point(px(self.x), px(self.y)), size(px(self.width), px(self.height)));
        b.size = b.size.max(&min);
        let centre = b.center();
        if let Some(display) = displays.iter().find(|d| d.contains(&centre)).or(displays.first()) {
            b.size = b.size.min(&display.size);
            b.origin.x = b.origin.x.clamp(display.left(), display.right() - b.size.width);
            b.origin.y = b.origin.y.clamp(display.top(), display.bottom() - b.size.height);
        }
        match self.mode {
            WindowMode::Windowed => WindowBounds::Windowed(b),
            WindowMode::Maximized => WindowBounds::Maximized(b),
            WindowMode::Fullscreen => WindowBounds::Fullscreen(b),
        }
    }
}

/// The window saved in the layout file at `path`, whatever the layout's
/// version.
pub fn read(path: &Path) -> Option<SavedWindow> {
    #[derive(Deserialize)]
    struct WindowOnly {
        window: Option<SavedWindow>,
    }
    let json = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<WindowOnly>(&json).ok()?.window
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use super::{SavedWindow, WindowMode, read};
    use gpui_kit::{Bounds, Pixels, Size, WindowBounds, point, px, size};

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    const MIN: Size<Pixels> = size(px(760.), px(480.));

    #[test]
    fn bounds_round_trip_in_each_mode() {
        let b = rect(100., 50., 1200., 800.);
        for bounds in [WindowBounds::Windowed(b), WindowBounds::Maximized(b), WindowBounds::Fullscreen(b)] {
            let saved = SavedWindow::from_bounds(bounds);
            assert_eq!(saved.to_bounds(&[rect(0., 0., 2560., 1440.)], MIN), bounds);
        }
        let saved = SavedWindow::from_bounds(WindowBounds::Maximized(b));
        assert_eq!((saved.mode, saved.width, saved.height), (WindowMode::Maximized, 1200., 800.));
    }

    #[test]
    fn a_window_off_every_display_moves_onto_the_first() {
        let saved = SavedWindow::from_bounds(WindowBounds::Windowed(rect(3000., 200., 1200., 800.)));
        let displays = [rect(0., 0., 1920., 1080.), rect(-1920., 0., 1920., 1080.)];
        assert_eq!(saved.to_bounds(&displays, MIN), WindowBounds::Windowed(rect(720., 200., 1200., 800.)));
    }

    #[test]
    fn a_window_stays_on_the_display_holding_its_centre() {
        let saved = SavedWindow::from_bounds(WindowBounds::Windowed(rect(-1800., 100., 1000., 700.)));
        let displays = [rect(0., 0., 1920., 1080.), rect(-1920., 0., 1920., 1080.)];
        assert_eq!(saved.to_bounds(&displays, MIN), WindowBounds::Windowed(rect(-1800., 100., 1000., 700.)));
    }

    #[test]
    fn a_window_shrinks_to_its_display_and_grows_to_the_minimum() {
        let big = SavedWindow::from_bounds(WindowBounds::Windowed(rect(0., 0., 3000., 2000.)));
        assert_eq!(
            big.to_bounds(&[rect(0., 0., 1920., 1080.)], MIN),
            WindowBounds::Windowed(rect(0., 0., 1920., 1080.))
        );
        let small = SavedWindow::from_bounds(WindowBounds::Windowed(rect(10., 10., 100., 100.)));
        assert_eq!(
            small.to_bounds(&[rect(0., 0., 1920., 1080.)], MIN),
            WindowBounds::Windowed(rect(10., 10., 760., 480.))
        );
        // No display known: kept, at least the minimum.
        assert_eq!(small.to_bounds(&[], MIN), WindowBounds::Windowed(rect(10., 10., 760., 480.)));
    }

    #[test]
    fn read_takes_the_window_from_any_layout_version_and_ignores_a_bad_one() {
        let dir = std::env::temp_dir().join(format!("scryne-window-state-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("layout.json");
        assert_eq!(read(&path), None);
        std::fs::write(&path, r#"{"version": 99, "dock": {}, "window": {"x": 1, "y": 2, "width": 900, "height": 700, "mode": "maximized"}}"#).unwrap();
        assert_eq!(
            read(&path),
            Some(SavedWindow { x: 1., y: 2., width: 900., height: 700., mode: WindowMode::Maximized })
        );
        std::fs::write(&path, r#"{"version": 2, "dock": {}}"#).unwrap();
        assert_eq!(read(&path), None);
        std::fs::write(&path, r#"{"window": {"x": "no"}}"#).unwrap();
        assert_eq!(read(&path), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
