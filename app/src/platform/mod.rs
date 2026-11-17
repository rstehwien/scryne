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

/// A signal sent to a session's process group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    HangUp,
    Kill,
}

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

/// The windowed application. On Linux it connects only to X11 (`XWayland` in a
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

/// Why the windowed application cannot start on Linux, read from the
/// environment: no `DISPLAY` (see [`x11_startup_error`]), or an X11 display
/// that refuses the connection, such as one Scryne is not authorized for
/// (see [`x11_connection_error`]). Checked before GPUI starts, which would
/// otherwise panic.
pub fn x11_startup_check() -> Option<String> {
    let display = std::env::var_os("DISPLAY");
    if let Some(message) = x11_startup_error(display.as_deref()) {
        return Some(message);
    }
    #[cfg(target_os = "linux")]
    {
        let display = display.as_deref().map(|display| display.to_string_lossy().to_string());
        x11_connection_error(display.as_deref(), std::env::var_os("XAUTHORITY").as_deref())
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// Why the X11 display `display` cannot be used, after trying to connect
/// as GPUI will (libxcb, which reads `XAUTHORITY` itself); `xauthority`
/// is that variable, named in the message. `None` when it connects.
#[cfg(target_os = "linux")]
pub fn x11_connection_error(display: Option<&str>, xauthority: Option<&std::ffi::OsStr>) -> Option<String> {
    let name = match display.map(std::ffi::CString::new) {
        Some(Ok(name)) => Some(name),
        Some(Err(_)) => return Some(format!("scryne: DISPLAY={display:?} is not a display name.")),
        None => None,
    };
    let Err(error) = x11rb::xcb_ffi::XCBConnection::connect(name.as_deref()) else { return None };
    let display = display.unwrap_or_default();
    let xauthority = match xauthority.filter(|value| !value.is_empty()) {
        Some(value) => format!("XAUTHORITY={}", value.to_string_lossy()),
        None => "XAUTHORITY is not set, so ~/.Xauthority is used".into(),
    };
    Some(format!(
        "scryne: cannot connect to the X11 display (DISPLAY={display}; {xauthority}): {error}. On Linux \
         Scryne runs through X11; in a Wayland session that is XWayland. The display may be gone, or \
         Scryne may not be authorized for it: start Scryne from the desktop session itself, or set \
         DISPLAY and XAUTHORITY to that session's values (run `echo $DISPLAY $XAUTHORITY` in one of \
         its terminals), then start Scryne again."
    ))
}

/// The program that opens a file in its default application:
/// `$SCRYNE_OPENER` when set, else `open` on macOS, `explorer` on Windows,
/// `xdg-open` elsewhere.
pub fn default_opener() -> std::ffi::OsString {
    if let Some(program) = std::env::var_os("SCRYNE_OPENER").filter(|program| !program.is_empty()) {
        return program;
    }
    if MACOS {
        "open".into()
    } else if cfg!(windows) {
        "explorer".into()
    } else {
        "xdg-open".into()
    }
}

/// Run `program` with `path` as its one argument, never through a shell,
/// and wait for it to exit. The error says why it failed: it could not
/// start, or it exited unsuccessfully (with what it wrote to stderr).
pub fn run_opener(program: &std::ffi::OsStr, path: &std::path::Path) -> Result<(), String> {
    // An absolute path never starts with `-`, which the opener would read
    // as an option.
    let path = if path.is_absolute() { path.to_path_buf() } else { std::path::Path::new(".").join(path) };
    run_opener_arg(program, path.as_os_str())
}

/// [`run_opener`] for a URL, which must start with its scheme.
pub fn run_opener_url(program: &std::ffi::OsStr, url: &str) -> Result<(), String> {
    if !url.starts_with(|c: char| c.is_ascii_alphabetic()) || !url.contains(':') {
        return Err(format!("{url} is not an absolute URL"));
    }
    run_opener_arg(program, std::ffi::OsStr::new(url))
}

fn run_opener_arg(program: &std::ffi::OsStr, arg: &std::ffi::OsStr) -> Result<(), String> {
    let mut child = std::process::Command::new(program)
        .arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot run {}: {err}", std::path::Path::new(program).display()))?;
    let program = std::path::Path::new(program).display();
    let status = child.wait().map_err(|err| format!("{program}: {err}"))?;
    if status.success() {
        // Not reading stderr: an application the opener started in the
        // background may hold it open for as long as it runs.
        return Ok(());
    }
    let stderr = child.stderr.take().map(read_briefly).unwrap_or_default();
    match stderr.trim() {
        "" => Err(format!("{program} failed ({status})")),
        stderr => Err(format!("{program} failed ({status}): {stderr}")),
    }
}

/// What a failed opener wrote to stderr: read for at most half a second,
/// as a program it started in the background may hold the pipe open for as
/// long as it runs. The reading thread ends when that program does.
fn read_briefly(mut pipe: std::process::ChildStderr) -> String {
    use std::sync::{Arc, Mutex};
    let read = Arc::new(Mutex::new(Vec::new()));
    let (done, finished) = std::sync::mpsc::channel();
    let shared = read.clone();
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(n @ 1..) = std::io::Read::read(&mut pipe, &mut chunk) {
            let mut read = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if read.len() < 64 * 1024 {
                read.extend_from_slice(&chunk[..n]);
            }
        }
        _ = done.send(());
    });
    _ = finished.recv_timeout(std::time::Duration::from_millis(500));
    let read = read.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    String::from_utf8_lossy(&read).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{run_opener, run_opener_url, shortcut_label_alt_on, shortcut_label_on, x11_startup_error};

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

    #[cfg(target_os = "linux")]
    #[test]
    fn an_unusable_x11_display_is_explained_not_a_panic() {
        // No server answers on display 4242 here.
        let message = super::x11_connection_error(Some(":4242"), Some("/nonexistent/xauth".as_ref()))
            .expect("no X server on :4242");
        for part in ["DISPLAY=:4242", "XAUTHORITY=/nonexistent/xauth", "XWayland"] {
            assert!(message.contains(part), "{part}: {message}");
        }
        let unset = super::x11_connection_error(Some(":4242"), None).unwrap();
        assert!(unset.contains("XAUTHORITY is not set"), "{unset}");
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

    /// A fake opener that records each argument it receives, one per line
    /// after a count, so a path reaching it whole can be told apart from one
    /// split or interpreted by a shell.
    #[cfg(unix)]
    fn fake_opener(dir: &std::path::Path, script: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let program = dir.join("opener");
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    /// [`run_opener`], retried while another test thread's fork still
    /// holds the just-written script open for writing (ETXTBSY).
    #[cfg(unix)]
    fn run_fake(program: &std::path::Path, path: &std::path::Path) -> Result<(), String> {
        for _ in 0..50 {
            match run_opener(program.as_os_str(), path) {
                Err(err) if err.contains("os error 26") => std::thread::sleep(std::time::Duration::from_millis(20)),
                result => return result,
            }
        }
        run_opener(program.as_os_str(), path)
    }

    #[cfg(unix)]
    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("scryne-opener-test-{}-{name}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn the_opener_gets_the_literal_path_as_one_argument() {
        let dir = temp_dir("literal");
        let log = dir.join("args");
        let script = format!("#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" > '{}'\n", log.display());
        let program = fake_opener(&dir, &script);
        let names = [
            "with space.blend",
            "it's \"quoted\".mp4",
            "$(touch pwned); rm -rf x && `id` | cat > y.html",
            "*.txt",
            "-starts-with-dash.wav",
        ];
        for name in names {
            let path = dir.join(name);
            std::fs::write(&path, "x").unwrap();
            assert_eq!(run_fake(&program, &path), Ok(()), "{name}");
            let args = std::fs::read_to_string(&log).unwrap();
            assert_eq!(args, format!("1\n{}\n", path.display()), "{name}");
        }
        assert!(!dir.join("pwned").exists());
        assert!(!std::path::Path::new("pwned").exists());
        _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_opener_gets_a_url_as_one_literal_argument_and_never_an_option() {
        let dir = temp_dir("url");
        let log = dir.join("args");
        let script = format!("#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" > '{}'\n", log.display());
        let program = fake_opener(&dir, &script);
        for url in ["https://example.com/a?b=1&c=$(touch pwned)#`id`", "mailto:someone@example.com?subject=a b;c"] {
            let mut result = run_opener_url(program.as_os_str(), url);
            for _ in 0..50 {
                match result {
                    Err(ref err) if err.contains("os error 26") => {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    _ => break,
                }
                result = run_opener_url(program.as_os_str(), url);
            }
            assert_eq!(result, Ok(()), "{url}");
            assert_eq!(std::fs::read_to_string(&log).unwrap(), format!("1\n{url}\n"), "{url}");
        }
        assert!(!dir.join("pwned").exists());
        assert!(run_opener_url(program.as_os_str(), "--help").is_err());
        assert!(run_opener_url(program.as_os_str(), "example.com").is_err());
        _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn opener_failures_are_reported() {
        let dir = temp_dir("failures");
        let program = fake_opener(&dir, "#!/bin/sh\necho 'no application for this type' >&2\nexit 4\n");
        let path = dir.join("scene.blend");
        let err = run_fake(&program, &path).unwrap_err();
        assert!(err.contains("no application for this type"), "{err}");
        assert!(err.contains('4'), "{err}");
        let err = run_opener(dir.join("missing-opener").as_os_str(), &path).unwrap_err();
        assert!(err.contains("missing-opener"), "{err}");
        _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_opener_is_reported_while_its_background_program_runs() {
        let dir = temp_dir("background");
        // The program it started keeps the opener's stderr open.
        let program = fake_opener(
            &dir,
            "#!/bin/sh
echo 'cannot open it' >&2
sleep 5 &
exit 3
",
        );
        let started = std::time::Instant::now();
        let err = run_fake(&program, &dir.join("scene.blend")).unwrap_err();
        assert!(started.elapsed() < std::time::Duration::from_secs(3), "waited {:?}", started.elapsed());
        assert!(err.contains("cannot open it") && err.contains('3'), "{err}");
        _ = std::fs::remove_dir_all(&dir);
    }
}
