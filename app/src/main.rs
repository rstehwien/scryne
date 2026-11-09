//! `scryne [FOLDER]`: the Scryne app. It opens the projects saved in
//! `workspace.json`, and selects FOLDER in the first project holding it, else
//! in a new project of its own.

use std::path::PathBuf;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use scryne::{Workspace, workspace::window_state};

fn main() {
    let folder = std::env::args_os().nth(1).map(PathBuf::from);
    if let Some(folder) = &folder
        && !folder.is_dir()
    {
        eprintln!("scryne: {} is not a directory", folder.display());
        std::process::exit(2);
    }
    let folder = folder.map(|folder| folder.canonicalize().unwrap_or(folder));
    if let Some(message) = scryne::platform::x11_startup_error(std::env::var_os("DISPLAY").as_deref()) {
        eprintln!("{message}");
        std::process::exit(2);
    }
    // Before the app starts: on the first run this asks the login shell
    // which agents are installed, which can take a few seconds.
    let config = scryne::config::startup();
    // Started from inside Claude Code: drop the variables that would make
    // the agents Scryne starts behave as if nested in it. No thread has
    // started yet (the starter's login shell is a child process).
    let scrub = &config.settings().scrub_parent_agent_env;
    for name in scryne::sessions::launch::to_scrub(scrub, |name| std::env::var_os(name).is_some()) {
        // SAFETY: the process is single-threaded here, so nothing reads the
        // environment while it changes.
        unsafe { std::env::remove_var(name) };
    }

    scryne::platform::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            cx.set_global(config);
            scryne::init(cx);

            let window_size = size(px(1440.), px(900.));
            let window_size = match cx.primary_display() {
                Some(display) => {
                    let screen = display.bounds().size;
                    size(window_size.width.min(screen.width * 0.92), window_size.height.min(screen.height * 0.92))
                }
                None => window_size,
            };
            let min_size = size(px(760.), px(480.));
            // As the window was last left, else centred on the primary display.
            let primary = cx.primary_display().map(|display| display.id());
            let mut displays: Vec<_> = cx.displays().iter().map(|display| (display.id(), display.bounds())).collect();
            displays.sort_by_key(|(id, _)| Some(*id) != primary);
            let displays: Vec<_> = displays.into_iter().map(|(_, bounds)| bounds).collect();
            let window_bounds = window_state::read(&scryne::workspace::default_layout_path())
                .map(|saved| saved.to_bounds(&displays, min_size))
                .unwrap_or_else(|| WindowBounds::Windowed(Bounds::centered(None, window_size, cx)));
            let options = scryne::platform::window_options(WindowOptions {
                window_bounds: Some(window_bounds),
                window_min_size: Some(min_size),
                app_id: Some("scryne".into()),
                kind: WindowKind::Normal,
                ..TitleBar::window_options()
            });

            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                window.set_window_title("Scryne");
                cx.new(|cx| Workspace::new(folder, window, cx))
            });
            match opened {
                Ok(_) => {
                    // Quit with the window: the app has no other window and
                    // no background role. (The workspace asks about unsaved
                    // documents before the window may close.)
                    cx.on_window_closed(|cx, _| {
                        if cx.windows().is_empty() {
                            cx.quit();
                        }
                    })
                    .detach();
                    scryne::platform::quit_on_signals(cx, scryne::workspace::quit_without_prompt);
                    cx.activate(true);
                }
                Err(err) => {
                    eprintln!("scryne: cannot open a window: {err:#}");
                    cx.quit();
                }
            }
        });
}
