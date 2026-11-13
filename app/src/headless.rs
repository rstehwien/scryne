//! Headless rendering helpers for the automated trial and dev examples.
//!
//! Uses GPUI's test platform with a real text system and the wgpu headless
//! renderer, so screenshots show real fonts and real GPU output without a
//! visible window. Real I/O (PTY threads, file reads) runs on real time, so
//! [`Headless::settle`] interleaves the deterministic scheduler with short
//! real sleeps, and keeps the simulated clock level with real time: the app
//! measures some waits with `Instant::now()` and sleeps on timers.

use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::component::Root;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Entity, HeadlessAppContext, Keystroke, Pixels, Render, Size, Window, WindowHandle,
};

pub struct Headless {
    pub cx: HeadlessAppContext,
    /// When the simulated clock was last brought level with real time.
    clock: Instant,
}

impl Headless {
    /// A headless app with every trial module initialized.
    pub fn new() -> Self {
        let text_system = gpui_kit::platform::current_platform(true).text_system();
        let mut cx = HeadlessAppContext::with_platform(
            text_system,
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.allow_parking();
        cx.update(crate::init);
        Self { cx, clock: Instant::now() }
    }

    /// Open a window whose root view is built by `build`, wrapped in a Kit `Root`
    /// (needed for dialogs, popovers, and notifications).
    pub fn open<V: Render + 'static>(
        &mut self,
        size: Size<Pixels>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> anyhow::Result<WindowHandle<Root>> {
        self.cx.open_window(size, |window, cx| {
            let view = build(window, cx);
            cx.new(|cx| Root::new(view, window, cx))
        })
    }

    /// Advance the simulated clock by the real time since it was last
    /// advanced. A fixed step per settle would let it fall behind whenever
    /// drawing is slow, as on a busy machine, and timers would fire late.
    pub fn catch_up(&mut self) {
        let now = Instant::now();
        self.cx.advance_clock(now - self.clock);
        self.clock = now;
    }

    /// Run scheduled work for about `real` wall-clock time, advancing the
    /// simulated clock alongside so timers fire, then redraw.
    pub fn settle(&mut self, window: AnyWindowHandle, real: Duration) {
        let deadline = Instant::now() + real;
        loop {
            self.cx.run_until_parked();
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            self.catch_up();
        }
        let _ = self.cx.update_window(window, |_, window, _| window.refresh());
        self.cx.run_until_parked();
    }

    /// Update the window (and its views) with `f`, then let effects run.
    pub fn update<R>(
        &mut self,
        window: AnyWindowHandle,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> anyhow::Result<R> {
        let r = self.cx.update_window(window, |_, window, cx| f(window, cx))?;
        self.cx.run_until_parked();
        Ok(r)
    }

    /// Simulate a keystroke such as `"ctrl-k"`, `"enter"`, or `"a"` in the window.
    pub fn key(&mut self, window: AnyWindowHandle, keystroke: &'static str) -> anyhow::Result<()> {
        let ks = Keystroke::parse(keystroke)
            .map_err(|e| anyhow::Error::msg(format!("bad keystroke {keystroke:?}: {e:?}")))?;
        self.update(window, |window, cx| {
            window.dispatch_keystroke(ks, cx);
        })
    }

    /// Render the last frame to a PNG.
    pub fn screenshot(&mut self, window: AnyWindowHandle, path: impl AsRef<Path>) -> anyhow::Result<()> {
        let _ = self.cx.update_window(window, |_, window, _| window.refresh());
        self.cx.run_until_parked();
        let img = self.cx.capture_screenshot(window)?;
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent)?;
        }
        img.save(path.as_ref())?;
        Ok(())
    }
}

impl Default for Headless {
    fn default() -> Self {
        Self::new()
    }
}
