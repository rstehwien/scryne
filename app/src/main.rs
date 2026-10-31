//! `scryne [ROOT]`: the Scryne app. ROOT (default: the current directory,
//! or home when that is `/`, as from the Dock) is shown in the explorer and
//! is where shells start.

use std::path::PathBuf;

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use scryne::Workspace;

fn main() {
    let root = match std::env::args_os().nth(1) {
        Some(root) => PathBuf::from(root),
        None => match std::env::current_dir() {
            Ok(dir) => scryne::paths::default_root(dir),
            Err(err) => {
                eprintln!("scryne: cannot read the current directory: {err}");
                std::process::exit(2);
            }
        },
    };
    if !root.is_dir() {
        eprintln!("scryne: {} is not a directory", root.display());
        std::process::exit(2);
    }
    let root = root.canonicalize().unwrap_or(root);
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

    gpui_kit::application()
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
            let options = scryne::platform::window_options(WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, window_size, cx))),
                window_min_size: Some(size(px(760.), px(480.))),
                app_id: Some("scryne".into()),
                kind: WindowKind::Normal,
                ..TitleBar::window_options()
            });

            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                window.set_window_title("Scryne");
                cx.new(|cx| Workspace::new(root, window, cx))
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
