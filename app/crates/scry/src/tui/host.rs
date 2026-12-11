//! The host boundary: this machine's clipboard and OSC 52 copies through
//! the terminal, and Open in default app and Show in file manager, which
//! the workspace's daemon carries out on its own host (`host.open`). The
//! model asks for a copy or paste with an [`Action`]; only
//! [`Host::perform`] touches the clipboard or the terminal's output. Tests
//! check what would be sent: [`osc52`] for the bytes, and [`Open::params`]
//! and [`opened`] for `host.open`. `scry tui` opens nothing itself.
//!
//! Where `scry tui` runs decides the clipboard, not the workspace a text
//! comes from (020 questions 04, 1): it has a clipboard of its own unless
//! it runs over SSH or the clipboard will not open, as on Linux with no
//! display. A copy goes there, else through OSC 52, else to the copy
//! dialog; Paste reads it, else says to use the terminal's own paste.

use std::ffi::OsString;
use std::io::Write;

use crossterm::Command as _;
use crossterm::clipboard::CopyToClipboard;
use scryne_protocol::methods::{Accepted, OpenMode};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::{Location, OperationState};
use serde_json::{Value, json};

/// What the model asks of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Copy text to this machine's clipboard, or through the terminal
    /// (OSC 52) when `scry tui` has none. `what` names it in the notice,
    /// such as "the path".
    Copy { text: String, what: String },
    /// Read this machine's clipboard, to paste where the model asked.
    Paste,
}

/// A desktop family, by how it names its file manager.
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

/// The route for a copy: this machine's clipboard when `scry tui` has one
/// of its own, the terminal's OSC 52 otherwise, the copy dialog when the
/// terminal refuses OSC 52.
pub fn route(clipboard: bool, terminal: &Terminal) -> Route {
    if clipboard {
        return Route::Clipboard;
    }
    match terminal.refuses_osc52() {
        Some(reason) => Route::Dialog(reason),
        None => Route::Osc52,
    }
}

/// Whether `scry tui` runs over SSH, by the variables `sshd` sets; there
/// it has no clipboard of its own, whatever display it can reach.
pub fn over_ssh(var: impl Fn(&'static str) -> Option<OsString>) -> bool {
    ["SSH_CONNECTION", "SSH_TTY"].into_iter().any(|name| var(name).is_some_and(|value| !value.is_empty()))
}

/// What Paste says with no clipboard to read: to use the terminal's own
/// paste, which arrives as a bracketed paste, first, where a narrow status
/// line still shows it; then why.
pub fn paste_hint(why: &str) -> String {
    format!("Paste: use the terminal's own paste (Ctrl+Shift+V or Cmd+V); {why}")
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
    /// The clipboard's text, for the model to paste where it asked.
    Pasted(String),
    Failed(String),
}

/// This machine's clipboard, as far as `scry tui` has one.
enum Clipboard {
    /// Not opened yet: it opens when first used.
    Unopened,
    Open(arboard::Clipboard),
    /// None, and why: over SSH, or it would not open.
    Missing(String),
}

/// The real host. It keeps this machine's clipboard open once opened,
/// because on X11 the copied text lives as long as the process that holds
/// it.
pub struct Host {
    clipboard: Clipboard,
    terminal: Option<Terminal>,
}

impl Host {
    /// As `scry tui` runs: no clipboard of its own over SSH, otherwise
    /// this machine's, opened when first used. The terminal is read when a
    /// copy first needs it.
    pub fn detect() -> Self {
        let clipboard = if over_ssh(std::env::var_os) {
            Clipboard::Missing("over SSH scry tui has no clipboard of its own".into())
        } else {
            Clipboard::Unopened
        };
        Self { clipboard, terminal: None }
    }

    /// No clipboard, drawing on `terminal`: a host no test's copy or paste
    /// gets past, its OSC 52 bytes written where [`Self::perform`] is told.
    pub fn without_clipboard(terminal: Terminal) -> Self {
        Self { clipboard: Clipboard::Missing("there is no clipboard here".into()), terminal: Some(terminal) }
    }

    /// This machine's clipboard, opened if it was not yet; why not, when
    /// `scry tui` has none.
    fn clipboard(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if matches!(self.clipboard, Clipboard::Unopened) {
            self.clipboard = arboard::Clipboard::new().map_or_else(
                |error| Clipboard::Missing(format!("this machine's clipboard did not open ({error})")),
                Clipboard::Open,
            );
        }
        match &mut self.clipboard {
            Clipboard::Open(clipboard) => Ok(clipboard),
            Clipboard::Missing(why) => Err(why.clone()),
            Clipboard::Unopened => Err("the clipboard was not opened".into()),
        }
    }

    /// Carries out an action; OSC 52 goes to `out`, the terminal Scry draws on.
    pub fn perform(&mut self, action: &Action, out: &mut impl Write) -> Outcome {
        match action {
            Action::Copy { text, what } => {
                let terminal = self.terminal.get_or_insert_with(Terminal::detect).clone();
                let mut way = route(self.clipboard().is_ok(), &terminal);
                if way == Route::Clipboard {
                    if let Ok(clipboard) = self.clipboard()
                        && clipboard.set_text(text.as_str()).is_ok()
                    {
                        return Outcome::Done(format!("Copied {what} to the clipboard"));
                    }
                    way = route(false, &terminal);
                }
                match way {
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
            Action::Paste => match self.clipboard() {
                Ok(clipboard) => match clipboard.get_text() {
                    Ok(text) => Outcome::Pasted(text),
                    Err(arboard::Error::ContentNotAvailable) => {
                        Outcome::Failed("Paste: the clipboard holds no text".into())
                    }
                    Err(error) => Outcome::Failed(format!("Paste: the clipboard was not read ({error})")),
                },
                Err(why) => Outcome::Failed(paste_hint(&why)),
            },
        }
    }
}

/// Open in default app or Show in file manager, asked of the workspace's
/// daemon as `host.open`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// The item, as the daemon locates it.
    pub location: Location,
    /// The item's path on the daemon's host, for what the notice says.
    pub path: String,
    pub mode: OpenMode,
    /// Set once the user confirmed opening an executable item.
    pub allow_executable: bool,
}

impl Open {
    /// `host.open`'s parameters, without the mutation fields.
    pub fn params(&self) -> Value {
        json!({"location": self.location, "mode": self.mode, "allowExecutable": self.allow_executable})
    }

    /// The item's name: the path's last component.
    pub fn name(&self) -> &str {
        self.path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(&self.path)
    }

    /// What the notice says once the host's opener took it.
    pub fn done(&self) -> String {
        match self.mode {
            OpenMode::Default => format!("Opened {}", self.name()),
            OpenMode::Show => format!("Showed {} in the file manager", self.name()),
        }
    }

    /// What the notice says when it failed.
    pub fn failed(&self, why: &str) -> String {
        match self.mode {
            OpenMode::Default => format!("Opening {} failed: {why}", self.name()),
            OpenMode::Show => format!("Showing {} failed: {why}", self.name()),
        }
    }
}

/// How a `host.open` ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    Done,
    /// The item is a program: the daemon asks for confirmation first.
    Executable(String),
    /// The daemon's host has no desktop session for its user.
    NoDesktop(String),
    Failed(String),
}

/// A `host.open` reply read: `conflict` with reason `executable` asks,
/// `unsupported` with reason `no-desktop` disables opening.
pub fn opened(reply: Result<Value, RpcError>) -> Opened {
    let error = match reply {
        Err(error) => error,
        Ok(value) => match serde_json::from_value::<Accepted>(value) {
            Err(error) => return Opened::Failed(format!("an unreadable reply: {error}")),
            Ok(Accepted { operation }) => match operation.state {
                OperationState::Succeeded => return Opened::Done,
                OperationState::Failed | OperationState::Cancelled => match operation.error {
                    Some(error) => error,
                    None => return Opened::Failed("it failed".into()),
                },
                OperationState::Accepted | OperationState::Running | OperationState::Unknown => {
                    return Opened::Failed("the outcome is unknown".into());
                }
            },
        },
    };
    let data = error.data.as_deref();
    let reason = data.and_then(|data| data.details.as_ref()).and_then(|details| details.get("reason"));
    match (data.map(|data| data.kind), reason.and_then(Value::as_str)) {
        (Some(ErrorKind::Conflict), Some("executable")) => Opened::Executable(error.message),
        (Some(ErrorKind::Unsupported), Some("no-desktop")) => Opened::NoDesktop(error.message),
        _ => Opened::Failed(error.message),
    }
}

/// What an action would do, for `--snapshot`, which never performs one.
pub fn describe(action: &Action) -> String {
    match action {
        Action::Copy { text, what } => {
            format!("copy {what} {text:?} to this machine's clipboard, or OSC 52 {:?}", osc52(text))
        }
        Action::Paste => "paste from this machine's clipboard".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_platform_names_its_file_manager() {
        assert_eq!(Platform::MacOs.reveal_label(), "Show in Finder");
        assert_eq!(Platform::Windows.reveal_label(), "Show in Explorer");
        assert_eq!(Platform::Freedesktop.reveal_label(), "Show in file manager");
    }

    fn open(mode: OpenMode, path: &str) -> Open {
        let location = serde_json::from_value(json!({"workspaceId": "w1", "rootId": "r1",
            "segments": [{"encoding": "utf8", "value": "run.sh"}]}))
        .unwrap();
        Open { location, path: path.into(), mode, allow_executable: false }
    }

    /// `host.open`'s parameters, and its replies: done, an executable to
    /// confirm, no desktop, another failure.
    #[test]
    fn host_open_is_asked_of_the_daemon_and_its_replies_read() {
        let show = open(OpenMode::Show, "/w/atlas/run.sh");
        assert_eq!(
            show.params(),
            json!({"location": {"workspaceId": "w1", "rootId": "r1",
                "segments": [{"encoding": "utf8", "value": "run.sh"}]}, "mode": "show", "allowExecutable": false})
        );
        assert_eq!(show.done(), "Showed run.sh in the file manager");
        assert_eq!(open(OpenMode::Default, r"C:\w\run.bat").done(), "Opened run.bat");
        let operation = |state: &str, error: Value| {
            let mut operation = json!({"operationId": "o", "method": "host.open", "state": state,
                "disposition": "none", "acceptedAt": "2026-12-09T00:00:00.000Z", "retainUntil": null});
            if state == "succeeded" {
                operation["value"] = json!({});
            } else {
                operation["error"] = error;
            }
            Ok(json!({"operation": operation}))
        };
        assert_eq!(opened(operation("succeeded", Value::Null)), Opened::Done);
        let executable = json!({"code": -32005, "message": "run.sh: it is marked executable, so opening it may run it",
            "data": {"kind": "conflict", "retry": "never", "details": {"reason": "executable"}}});
        assert_eq!(
            opened(operation("failed", executable)),
            Opened::Executable("run.sh: it is marked executable, so opening it may run it".into())
        );
        let no_desktop = json!({"code": -32012, "message": "no desktop session",
            "data": {"kind": "unsupported", "retry": "never", "details": {"reason": "no-desktop"}}});
        assert_eq!(opened(operation("failed", no_desktop)), Opened::NoDesktop("no desktop session".into()));
        let io = json!({"code": -32014, "message": "xdg-open: no handler",
            "data": {"kind": "io", "retry": "never", "details": {"reason": "io"}}});
        assert_eq!(opened(operation("failed", io)), Opened::Failed("xdg-open: no handler".into()));
        assert_eq!(opened(Err(RpcError::method_not_found())), Opened::Failed(RpcError::method_not_found().message));
    }

    #[test]
    fn osc_52_sends_the_base64_text_to_the_clipboard_selection() {
        assert_eq!(osc52("/w/atlas/README.md"), "\x1b]52;c;L3cvYXRsYXMvUkVBRE1FLm1k\x1b\\");
        assert_eq!(osc52(""), "\x1b]52;c;\x1b\\");
    }

    /// 020 questions 04, 1: where `scry tui` runs decides, not the
    /// workspace. Its own clipboard first; without one, OSC 52 unless the
    /// terminal would drop it, then the copy dialog.
    #[test]
    fn copies_go_to_scrys_own_clipboard_and_through_the_terminal_without_one() {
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

    /// Over SSH `scry tui` has no clipboard of its own: either variable
    /// `sshd` sets says so; an empty one, as the sandbox clears them, does
    /// not.
    #[test]
    fn ssh_variables_mean_no_clipboard_of_its_own() {
        let env = |set: &'static [(&'static str, &'static str)]| {
            move |name: &str| set.iter().find(|(key, _)| *key == name).map(|(_, value)| OsString::from(value))
        };
        assert!(!over_ssh(env(&[])));
        assert!(!over_ssh(env(&[("DISPLAY", ":0")])));
        assert!(over_ssh(env(&[("SSH_CONNECTION", "10.0.0.2 50000 10.0.0.1 22")])));
        assert!(over_ssh(env(&[("SSH_TTY", "/dev/pts/3")])));
        assert!(!over_ssh(env(&[("SSH_CONNECTION", ""), ("SSH_TTY", "")])));
    }

    /// With no clipboard, a copy writes OSC 52 to the terminal, or opens
    /// the copy dialog where the terminal drops it; Paste says to use the
    /// terminal's own paste.
    #[test]
    fn a_host_without_a_clipboard_copies_through_the_terminal_and_paste_says_to_use_its_paste() {
        let plain = Terminal { term: "xterm-256color".into(), ..Terminal::default() };
        let copy = Action::Copy { text: "/w/a.md".into(), what: "the path".into() };
        let mut out = Vec::new();
        let mut host = Host::without_clipboard(plain);
        assert_eq!(
            host.perform(&copy, &mut out),
            Outcome::Done("Copied the path through the terminal (OSC 52)".into())
        );
        assert_eq!(String::from_utf8(out).unwrap(), osc52("/w/a.md"));
        assert_eq!(
            host.perform(&Action::Paste, &mut Vec::new()),
            Outcome::Failed(
                "Paste: use the terminal's own paste (Ctrl+Shift+V or Cmd+V); there is no clipboard here".into()
            )
        );
        let mut out = Vec::new();
        let mut screen = Host::without_clipboard(Terminal { screen: true, ..Terminal::default() });
        assert!(matches!(screen.perform(&copy, &mut out), Outcome::Dialog { text, .. } if text == "/w/a.md"));
        assert!(out.is_empty(), "nothing written for a terminal that drops it");
    }

    /// This machine's real clipboard takes a copy and gives it back to
    /// Paste. It runs only with `SCRYNE_TEST_REAL_CLIPBOARD=1`, which CI's
    /// disposable runners set (Linux under Xvfb); a developer's own
    /// clipboard is never touched otherwise.
    #[test]
    fn the_real_clipboard_takes_a_copy_and_gives_it_back_to_paste() {
        if std::env::var_os("SCRYNE_TEST_REAL_CLIPBOARD").is_none_or(|value| value != "1") {
            return;
        }
        assert!(!over_ssh(std::env::var_os), "the real clipboard test runs where scry has a clipboard");
        let text = format!("scryne clipboard test {}", std::process::id());
        let copy = Action::Copy { text: text.clone(), what: "the test text".into() };
        let mut out = Vec::new();
        let mut host = Host::detect();
        assert_eq!(host.perform(&copy, &mut out), Outcome::Done("Copied the test text to the clipboard".into()));
        assert!(out.is_empty(), "no OSC 52 with a clipboard");
        assert_eq!(host.perform(&Action::Paste, &mut Vec::new()), Outcome::Pasted(text));
    }

    #[test]
    fn a_snapshot_describes_instead_of_acting() {
        let copy = Action::Copy { text: "a".into(), what: "the path".into() };
        assert_eq!(
            describe(&copy),
            "copy the path \"a\" to this machine's clipboard, or OSC 52 \"\\u{1b}]52;c;YQ==\\u{1b}\\\\\""
        );
        assert_eq!(describe(&Action::Paste), "paste from this machine's clipboard");
    }
}
