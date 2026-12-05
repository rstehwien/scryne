//! The host boundary: this machine's clipboard, OSC 52 copies through the
//! terminal, Open in default app and Show in file manager. The model asks
//! with an [`Action`]; only [`Host::perform`] touches the clipboard, the
//! terminal's output or a desktop opener. Tests check what would be sent:
//! [`command`] for each platform and [`osc52`] for the bytes.

use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};

use crossterm::Command as _;
use crossterm::clipboard::CopyToClipboard;

/// What the model asks of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Copy text. `local`: the workspace is on this machine, so the text
    /// goes to its clipboard; otherwise through the terminal (OSC 52).
    /// `what` names it in the notice, such as "the path".
    Copy { text: String, local: bool, what: String },
    /// Open a file of a workspace on this machine in its default application.
    Open(PathBuf),
    /// Show a file or folder of a workspace on this machine in the file
    /// manager, selected.
    Reveal(PathBuf),
}

/// A desktop family, by how it opens and reveals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Windows,
    /// Linux and the BSDs: `xdg-open` and the freedesktop file-manager
    /// interface.
    Freedesktop,
}

impl Platform {
    /// The platform this build runs on.
    pub const THIS: Self = if cfg!(target_os = "macos") {
        Self::MacOs
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Freedesktop
    };

    /// Show in file manager, named as the platform names its file manager.
    pub fn reveal_label(self) -> &'static str {
        match self {
            Self::MacOs => "Show in Finder",
            Self::Windows => "Show in Explorer",
            Self::Freedesktop => "Show in file manager",
        }
    }
}

/// A `file://` URI for an absolute path, as the freedesktop interface takes it.
fn file_uri(path: &str) -> String {
    let mut uri = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// The program and arguments that open or reveal `path` on a platform, as
/// the `opener` crate carries them out: `open`, `start` or `xdg-open` to
/// open; `open -R`, `explorer /select,` or the freedesktop `ShowItems` call
/// to reveal, which falls back to opening the parent folder when no file
/// manager answers. On Windows `opener` calls the shell functions these
/// commands stand for. `None` for a copy.
pub fn command(platform: Platform, action: &Action) -> Option<Vec<String>> {
    let words = |words: &[&str]| words.iter().map(|word| (*word).to_string()).collect();
    match action {
        Action::Copy { .. } => None,
        Action::Open(path) => {
            let path = path.to_string_lossy();
            Some(match platform {
                Platform::MacOs => words(&["open", &path]),
                Platform::Windows => words(&["cmd", "/c", "start", "", &path]),
                Platform::Freedesktop => words(&["xdg-open", &path]),
            })
        }
        Action::Reveal(path) => {
            let path = path.to_string_lossy();
            Some(match platform {
                Platform::MacOs => words(&["open", "-R", &path]),
                Platform::Windows => words(&["explorer", &format!("/select,{path}")]),
                Platform::Freedesktop => words(&[
                    "dbus-send",
                    "--session",
                    "--dest=org.freedesktop.FileManager1",
                    "--type=method_call",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1.ShowItems",
                    &format!("array:string:{}", file_uri(&path)),
                    "string:",
                ]),
            })
        }
    }
}

/// The OSC 52 sequence that asks the terminal to put `text` on the
/// clipboard: `ESC ] 52 ; c ; base64 ESC \`.
pub fn osc52(text: &str) -> String {
    let mut out = String::new();
    // Writing into a String cannot fail.
    let _ = CopyToClipboard::to_clipboard_from(text).write_ansi(&mut out);
    out
}

/// What the terminal Scry runs in does with OSC 52, as far as it can be told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Terminal {
    /// `TERM`.
    pub term: String,
    /// Inside tmux: its `set-clipboard` option.
    pub tmux: Option<String>,
    /// Inside GNU screen.
    pub screen: bool,
}

impl Terminal {
    /// Reads the environment, and asks tmux for its option when inside it.
    pub fn detect() -> Self {
        let tmux = std::env::var_os("TMUX").filter(|value| !value.is_empty()).map(|_| {
            std::process::Command::new("tmux")
                .args(["show-options", "-gv", "set-clipboard"])
                .stderr(std::process::Stdio::null())
                .output()
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
                .unwrap_or_default()
        });
        Self {
            term: std::env::var("TERM").unwrap_or_default(),
            tmux,
            screen: std::env::var_os("STY").is_some_and(|value| !value.is_empty()),
        }
    }

    /// Why an OSC 52 copy would not reach a clipboard, if it would not.
    pub fn refuses_osc52(&self) -> Option<String> {
        if let Some(option) = &self.tmux
            && option != "on"
        {
            return Some(format!(
                "tmux passes OSC 52 copies on only with `set -g set-clipboard on` (it is {})",
                if option.is_empty() { "unknown" } else { option }
            ));
        }
        if self.screen {
            return Some("GNU screen does not pass OSC 52 copies on".into());
        }
        if self.term == "linux" {
            return Some("the Linux console has no clipboard".into());
        }
        None
    }
}

/// How a copy goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// This machine's clipboard; OSC 52 if it is unavailable.
    Clipboard,
    /// The terminal's OSC 52 sequence.
    Osc52,
    /// Neither: the copy dialog shows the text selected, with the reason.
    Dialog(String),
}

/// The route for a copy: the system clipboard for a workspace on this
/// machine, the terminal's OSC 52 otherwise, the copy dialog when the
/// terminal refuses OSC 52.
pub fn route(local: bool, terminal: &Terminal) -> Route {
    if local {
        return Route::Clipboard;
    }
    match terminal.refuses_osc52() {
        Some(reason) => Route::Dialog(reason),
        None => Route::Osc52,
    }
}

/// File types the host would run rather than open: Open asks first.
pub fn runs_program(path: &str) -> Option<String> {
    const PROGRAMS: [&str; 17] = [
        "sh", "bash", "zsh", "fish", "command", "tool", "app", "exe", "bat", "cmd", "com", "ps1", "msi", "jar",
        "desktop", "appimage", "run",
    ];
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let (_, extension) = name.rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    PROGRAMS.contains(&extension.as_str()).then(|| format!(".{extension} files are programs"))
}

/// What became of an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Done; the notice says how.
    Done(String),
    /// The copy dialog: the text to select, and why it is shown.
    Dialog {
        text: String,
        reason: String,
    },
    Failed(String),
}

/// The real host: it keeps this machine's clipboard open, because on X11
/// the copied text lives as long as the process that holds it.
#[derive(Default)]
pub struct Host {
    clipboard: Option<arboard::Clipboard>,
    terminal: Option<Terminal>,
}

impl Host {
    /// Carries out an action; OSC 52 goes to `out`, the terminal Scry draws on.
    pub fn perform(&mut self, action: &Action, out: &mut impl Write) -> Outcome {
        match action {
            Action::Copy { text, local, what } => {
                let terminal = self.terminal.get_or_insert_with(Terminal::detect).clone();
                let mut route = route(*local, &terminal);
                if route == Route::Clipboard {
                    let copied = match &mut self.clipboard {
                        Some(clipboard) => clipboard.set_text(text.as_str()),
                        None => arboard::Clipboard::new().and_then(|mut clipboard| {
                            let copied = clipboard.set_text(text.as_str());
                            self.clipboard = Some(clipboard);
                            copied
                        }),
                    };
                    match copied {
                        Ok(()) => return Outcome::Done(format!("Copied {what} to the clipboard")),
                        Err(_) => {
                            route = terminal.refuses_osc52().map_or(Route::Osc52, Route::Dialog);
                        }
                    }
                }
                match route {
                    Route::Osc52 => {
                        let written = out.write_all(osc52(text).as_bytes()).and_then(|()| out.flush());
                        match written {
                            Ok(()) => Outcome::Done(format!("Copied {what} through the terminal (OSC 52)")),
                            Err(error) => Outcome::Dialog { text: text.clone(), reason: error.to_string() },
                        }
                    }
                    Route::Dialog(reason) => Outcome::Dialog { text: text.clone(), reason },
                    Route::Clipboard => Outcome::Failed("the clipboard is unavailable".into()),
                }
            }
            Action::Open(path) => match opener::open(path) {
                Ok(()) => Outcome::Done(format!("Opened {}", name(path))),
                Err(error) => Outcome::Failed(format!("Opening {} failed: {error}", name(path))),
            },
            Action::Reveal(path) => match opener::reveal(path) {
                Ok(()) => Outcome::Done(format!("Showed {} in the file manager", name(path))),
                Err(error) => Outcome::Failed(format!("Showing {} failed: {error}", name(path))),
            },
        }
    }
}

fn name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// What an action would do, for `--snapshot`, which never performs one.
pub fn describe(action: &Action) -> String {
    match action {
        Action::Copy { text, local, what } => {
            let how = match route(*local, &Terminal::default()) {
                Route::Clipboard => "this machine's clipboard".to_string(),
                Route::Osc52 => format!("OSC 52 {:?}", osc52(text)),
                Route::Dialog(reason) => format!("the copy dialog ({reason})"),
            };
            format!("copy {what} {text:?} to {how}")
        }
        other => command(Platform::THIS, other).map(|words| format!("run {words:?}")).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_platform_opens_and_reveals_with_its_own_command() {
        let open = Action::Open(PathBuf::from("/w/atlas/README.md"));
        let reveal = Action::Reveal(PathBuf::from("/w/atlas/my notes.md"));
        assert_eq!(command(Platform::MacOs, &open).unwrap(), ["open", "/w/atlas/README.md"]);
        assert_eq!(command(Platform::MacOs, &reveal).unwrap(), ["open", "-R", "/w/atlas/my notes.md"]);
        assert_eq!(command(Platform::Freedesktop, &open).unwrap(), ["xdg-open", "/w/atlas/README.md"]);
        assert_eq!(
            command(Platform::Freedesktop, &reveal).unwrap(),
            [
                "dbus-send",
                "--session",
                "--dest=org.freedesktop.FileManager1",
                "--type=method_call",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
                "array:string:file:///w/atlas/my%20notes.md",
                "string:"
            ]
        );
        let windows = Action::Reveal(PathBuf::from(r"C:\w\atlas\README.md"));
        assert_eq!(command(Platform::Windows, &windows).unwrap(), ["explorer", r"/select,C:\w\atlas\README.md"]);
        let windows = Action::Open(PathBuf::from(r"C:\w\atlas\README.md"));
        assert_eq!(command(Platform::Windows, &windows).unwrap(), ["cmd", "/c", "start", "", r"C:\w\atlas\README.md"]);
        assert_eq!(Platform::MacOs.reveal_label(), "Show in Finder");
        assert_eq!(Platform::Windows.reveal_label(), "Show in Explorer");
        assert_eq!(Platform::Freedesktop.reveal_label(), "Show in file manager");
    }

    #[test]
    fn osc_52_sends_the_base64_text_to_the_clipboard_selection() {
        assert_eq!(osc52("/w/atlas/README.md"), "\x1b]52;c;L3cvYXRsYXMvUkVBRE1FLm1k\x1b\\");
        assert_eq!(osc52(""), "\x1b]52;c;\x1b\\");
    }

    #[test]
    fn copies_go_to_the_clipboard_locally_and_through_the_terminal_otherwise() {
        let plain = Terminal { term: "xterm-256color".into(), ..Terminal::default() };
        assert_eq!(route(true, &plain), Route::Clipboard);
        assert_eq!(route(false, &plain), Route::Osc52);
        let tmux = Terminal { tmux: Some("external".into()), ..plain.clone() };
        assert!(matches!(route(false, &tmux), Route::Dialog(reason) if reason.contains("set-clipboard on")));
        let tmux_on = Terminal { tmux: Some("on".into()), ..plain.clone() };
        assert_eq!(route(false, &tmux_on), Route::Osc52);
        let screen = Terminal { screen: true, ..plain.clone() };
        assert!(matches!(route(false, &screen), Route::Dialog(_)));
        let console = Terminal { term: "linux".into(), ..plain };
        assert!(matches!(route(false, &console), Route::Dialog(_)));
    }

    #[test]
    fn programs_are_told_apart_by_their_extension() {
        assert!(runs_program("/w/build.sh").is_some());
        assert!(runs_program(r"C:\w\setup.EXE").is_some());
        assert_eq!(runs_program("/w/README.md"), None);
        assert_eq!(runs_program("/w/Makefile"), None);
    }

    #[test]
    fn a_snapshot_describes_instead_of_acting() {
        let copy = Action::Copy { text: "a".into(), local: false, what: "the path".into() };
        assert_eq!(describe(&copy), "copy the path \"a\" to OSC 52 \"\\u{1b}]52;c;YQ==\\u{1b}\\\\\"");
    }
}
