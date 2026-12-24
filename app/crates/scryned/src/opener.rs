//! `host.open`: a file or folder of a root opened with the host's default
//! application, or shown selected in its file manager, by the daemon's user
//! in the desktop session on the daemon's host.
//!
//! The [`Opener`] adapter carries a request out: [`NativeOpener`] runs
//! `open`/`open -R` on macOS, `ShellExecuteW` or `explorer /select,` on
//! Windows, and `xdg-open` or the freedesktop `FileManager1.ShowItems` call
//! elsewhere; [`Recorder`] (`SCRYNED_TEST_OPENER`) writes each request as a
//! JSON line and opens nothing. Item paths reach every program as single
//! arguments, never through a shell.
//!
//! Whether there is a desktop session: on macOS the daemon's user owns the
//! console (`/dev/console`), so a GUI login is on the screen; on Windows the
//! daemon runs on a visible window station, as an interactive logon's
//! processes do and a service's or an SSH session's do not; elsewhere a
//! display is named (`WAYLAND_DISPLAY` or `DISPLAY`) by the daemon's own
//! environment, its captured login environment, or the systemd user
//! manager's environment, into which desktop sessions import theirs. The
//! last is read again for each request, so a daemon started before the
//! user logged in finds the session that came later.

use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use scryne_protocol::methods::{HostOpen, OpenMode, Opened};
use scryne_protocol::rpc::{ErrorKind, RpcError};
use scryne_protocol::types::Operation;
use serde_json::{Value, json};

use crate::environment::Variables;
use crate::files::{Files, fs_error};
use crate::names;
use crate::ops::Failure;
use crate::server::Shared;

/// A desktop family, by how it opens, shows and runs items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    MacOs,
    Windows,
    /// Linux and the BSDs: `xdg-open` and the freedesktop file-manager
    /// interface.
    Freedesktop,
}

impl Host {
    /// The family this build runs on.
    pub const THIS: Self = if cfg!(target_os = "macos") {
        Self::MacOs
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Freedesktop
    };
}

/// What an opener is asked: an item by its native path, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub path: PathBuf,
    pub mode: OpenMode,
}

/// Carries out `host.open` requests on the daemon's host.
pub trait Opener: Send + Sync {
    /// The environment an opener program runs with: `login`, the captured
    /// login environment, with the desktop session's display variables;
    /// why there is none when the daemon's user has no desktop session.
    fn session(&self, login: &Variables) -> Result<Variables, String>;

    /// Opens or shows the item with `env`, [`Self::session`]'s answer;
    /// why it failed.
    fn open(&self, request: &Request, env: &Variables) -> Result<(), String>;
}

/// How a program carries out a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invocation {
    /// A program and its arguments.
    Run(Vec<OsString>),
    /// `ShellExecuteW` with the `open` verb.
    ShellExecute(PathBuf),
    /// `explorer /select,"path"`, the path quoted as Explorer reads it.
    ExplorerSelect(PathBuf),
}

impl Invocation {
    /// The command words, as a person would type them.
    pub fn words(&self) -> Vec<String> {
        match self {
            Self::Run(words) => words.iter().map(|word| word.to_string_lossy().into_owned()).collect(),
            Self::ShellExecute(path) => vec!["ShellExecuteW".into(), "open".into(), path.display().to_string()],
            Self::ExplorerSelect(path) => vec!["explorer".into(), format!("/select,{}", path.display())],
        }
    }
}

/// A `file://` URI for an absolute path, as the freedesktop interface takes
/// it: every byte but unreserved ones and `/` percent-encoded.
pub fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// How `host` opens or shows `path`.
pub fn invocation(host: Host, mode: OpenMode, path: &Path) -> Invocation {
    let run = |words: &[&OsStr]| Invocation::Run(words.iter().map(|word| word.to_os_string()).collect());
    let path_word = path.as_os_str();
    match (host, mode) {
        (Host::MacOs, OpenMode::Default) => run(&["open".as_ref(), path_word]),
        (Host::MacOs, OpenMode::Show) => run(&["open".as_ref(), "-R".as_ref(), path_word]),
        (Host::Windows, OpenMode::Default) => Invocation::ShellExecute(path.to_path_buf()),
        (Host::Windows, OpenMode::Show) => Invocation::ExplorerSelect(path.to_path_buf()),
        (Host::Freedesktop, OpenMode::Default) => run(&["xdg-open".as_ref(), path_word]),
        (Host::Freedesktop, OpenMode::Show) => {
            let items = format!("array:string:{}", file_uri(path));
            run(&[
                "dbus-send".as_ref(),
                "--session".as_ref(),
                "--print-reply".as_ref(),
                "--dest=org.freedesktop.FileManager1".as_ref(),
                "--type=method_call".as_ref(),
                "/org/freedesktop/FileManager1".as_ref(),
                "org.freedesktop.FileManager1.ShowItems".as_ref(),
                items.as_ref(),
                "string:".as_ref(),
            ])
        }
    }
}

/// What the executable rules look at: the item's name and, when it is a
/// link, its target's, whether it is a folder, and on Unix whether a
/// regular file has an execute bit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub names: Vec<String>,
    pub folder: bool,
    pub execute_bit: bool,
}

/// `PATHEXT` when the environment does not set it.
const PATHEXT: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC";
/// Windows shortcuts, which may start a program.
const SHORTCUTS: [&str; 2] = [".lnk", ".url"];
/// Windows installers.
/// Windows types outside `PATHEXT` whose default program runs what they hold
/// or, for `.reg`, changes the registry.
const RUN_BY_WINDOWS: [&str; 10] =
    [".appref-ms", ".application", ".cpl", ".hta", ".jar", ".msc", ".pif", ".reg", ".scr", ".settingcontent-ms"];

/// macOS programs, and the types Terminal, Automator, Installer or Java run.
const RUN_BY_MACOS: [&str; 9] =
    [".action", ".app", ".command", ".jar", ".mpkg", ".pkg", ".terminal", ".tool", ".workflow"];

const INSTALLERS: [&str; 6] = [".msi", ".msp", ".msix", ".msixbundle", ".appx", ".appxbundle"];

/// A name's extension with its dot, lowercase.
fn extension(name: &str) -> Option<String> {
    let (_, extension) = name.rsplit_once('.')?;
    (!extension.is_empty()).then(|| format!(".{}", extension.to_ascii_lowercase()))
}

/// Why opening `item` on `host` would run it, if it would: an execute bit,
/// a type macOS runs, a freedesktop `.desktop` entry, a Windows `PATHEXT`
/// extension (`pathext`, else the default list), other type Windows runs,
/// shortcut or installer.
pub fn executable(host: Host, item: &Item, pathext: Option<&str>) -> Option<String> {
    let extensions: Vec<String> = item.names.iter().filter_map(|name| extension(name)).collect();
    let found = |list: &[&str]| extensions.iter().find(|extension| list.contains(&extension.as_str())).cloned();
    match host {
        Host::MacOs | Host::Freedesktop => {
            let programs: &[&str] = if host == Host::MacOs { &RUN_BY_MACOS } else { &[".desktop"] };
            if let Some(extension) = found(programs) {
                return Some(format!("{extension} files are programs"));
            }
            (!item.folder && item.execute_bit).then(|| "it is marked executable".to_string())
        }
        Host::Windows => {
            if item.folder {
                return None;
            }
            let pathext: Vec<String> = pathext
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(PATHEXT)
                .split(';')
                .map(|extension| extension.trim().to_ascii_lowercase())
                .filter(|extension| extension.starts_with('.') && extension.len() > 1)
                .collect();
            let pathext: Vec<&str> = pathext.iter().map(String::as_str).collect();
            if let Some(extension) = found(&pathext).or_else(|| found(&RUN_BY_WINDOWS)) {
                Some(format!("{extension} files are programs"))
            } else if let Some(extension) = found(&SHORTCUTS) {
                Some(format!("{extension} files are shortcuts, which may start a program"))
            } else {
                found(&INSTALLERS).map(|extension| format!("{extension} files are installers"))
            }
        }
    }
}

/// The variables a desktop session gives programs that draw on it.
const DISPLAY_VARIABLES: [&str; 9] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_SESSION_DESKTOP",
    "DESKTOP_SESSION",
];

/// The display variables of the first of `sources` that names a display
/// (`WAYLAND_DISPLAY` or `DISPLAY`, not empty); none names one when there is
/// no desktop session.
pub fn display_variables(sources: &[Variables]) -> Option<Variables> {
    let names_display = |variables: &Variables| {
        variables.iter().any(|(name, value)| (name == "DISPLAY" || name == "WAYLAND_DISPLAY") && !value.is_empty())
    };
    let source = sources.iter().find(|variables| names_display(variables))?;
    Some(
        source
            .iter()
            .filter(|(name, value)| DISPLAY_VARIABLES.iter().any(|wanted| name == wanted) && !value.is_empty())
            .cloned()
            .collect(),
    )
}

/// `login` with `display` set over it.
fn with_display(login: &Variables, display: Variables) -> Variables {
    let mut env: Variables =
        login.iter().filter(|(name, _)| !display.iter().any(|(set, _)| set == name)).cloned().collect();
    env.extend(display);
    env.sort();
    env
}

/// `NAME=value` lines, as `systemctl --user show-environment` prints them.
pub fn parse_lines(text: &str) -> Variables {
    text.lines()
        .filter_map(|line| {
            let (name, value) = line.split_once('=').filter(|(name, _)| !name.is_empty())?;
            Some((OsString::from(name), OsString::from(value)))
        })
        .collect()
}

/// How long an opener program may take to report a failure; one still
/// running then has accepted the request.
const SETTLE: Duration = Duration::from_secs(5);

/// Runs `words` with `env` alone and waits up to [`SETTLE`]: an exit with a
/// failure is the program's error output, and a program still running is
/// left to finish on its own.
fn run(words: &[OsString], env: &Variables) -> Result<(), String> {
    let (program, args) = words.split_first().ok_or("no program")?;
    let mut command = Command::new(program);
    command.args(args);
    spawn_and_settle(command, env, true)
}

fn spawn_and_settle(mut command: Command, env: &Variables, check_status: bool) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    command
        .env_clear()
        .envs(env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| format!("{program} did not start: {error}"))?;
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(stderr) = stderr.as_mut() {
            let _ = std::io::Read::read_to_string(stderr, &mut text);
        }
        text
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() || !check_status => return Ok(()),
            Ok(Some(status)) => {
                let said = reader.join().unwrap_or_default();
                let said = said.trim();
                return Err(if said.is_empty() { format!("{program} {status}") } else { format!("{program}: {said}") });
            }
            Err(error) => return Err(format!("{program}: {error}")),
            Ok(None) if started.elapsed() >= SETTLE => {
                // Accepted: the program goes on, and is reaped when it ends.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// The host's own opener.
pub struct NativeOpener;

impl Opener for NativeOpener {
    fn session(&self, login: &Variables) -> Result<Variables, String> {
        match Host::THIS {
            Host::MacOs | Host::Windows => {
                if crate::platform::desktop_session() {
                    Ok(login.clone())
                } else if Host::THIS == Host::MacOs {
                    Err("the daemon's user is not logged in at this Mac's screen".into())
                } else {
                    Err("the daemon runs without an interactive desktop, as a service or over SSH".into())
                }
            }
            Host::Freedesktop => {
                let own: Variables = std::env::vars_os().collect();
                let mut sources = vec![own, login.clone()];
                if let Some(manager) = systemd_environment(login) {
                    sources.push(manager);
                }
                display_variables(&sources).map(|display| with_display(login, display)).ok_or_else(|| {
                    "the daemon's user has no desktop session on this host: no DISPLAY or WAYLAND_DISPLAY in the \
                     daemon's environment, its login environment or the systemd user manager's"
                        .into()
                })
            }
        }
    }

    fn open(&self, request: &Request, env: &Variables) -> Result<(), String> {
        match invocation(Host::THIS, request.mode, &request.path) {
            Invocation::Run(words) => match run(&words, env) {
                // No file manager answered ShowItems: its folder opens instead.
                Err(_) if Host::THIS == Host::Freedesktop && request.mode == OpenMode::Show => {
                    let folder = request.path.parent().unwrap_or(&request.path);
                    run(&["xdg-open".into(), folder.as_os_str().to_os_string()], env)
                }
                other => other,
            },
            Invocation::ShellExecute(path) => crate::platform::shell_open(&path).map_err(|error| error.to_string()),
            Invocation::ExplorerSelect(path) => {
                let mut command = Command::new("explorer");
                select_argument(&mut command, &path);
                // Explorer's exit status says nothing about success.
                spawn_and_settle(command, env, false)
            }
        }
    }
}

/// `/select,"path"` as one raw argument: Explorer reads the quotes itself,
/// and a Windows path holds none.
#[cfg(windows)]
fn select_argument(command: &mut Command, path: &Path) {
    use std::os::windows::process::CommandExt;
    let mut argument = OsString::from("/select,\"");
    argument.push(path.as_os_str());
    argument.push("\"");
    command.raw_arg(argument);
}

#[cfg(not(windows))]
fn select_argument(command: &mut Command, path: &Path) {
    let mut argument = OsString::from("/select,");
    argument.push(path.as_os_str());
    command.arg(argument);
}

/// The systemd user manager's environment, where graphical sessions
/// import their display variables; none without a user manager.
fn systemd_environment(login: &Variables) -> Option<Variables> {
    let mut command = Command::new("systemctl");
    command.args(["--user", "show-environment"]).env_clear().envs(login.iter().map(|(name, value)| (name, value)));
    let bytes = crate::environment::output(command)?;
    Some(parse_lines(&String::from_utf8_lossy(&bytes)))
}

/// The test seam (`SCRYNED_TEST_OPENER`): each request is appended to
/// `file` as a JSON line, `{"mode", "path"}`, and nothing opens. With
/// `desktop: false` it reports no desktop session.
pub struct Recorder {
    pub file: PathBuf,
    pub desktop: bool,
}

impl Opener for Recorder {
    fn session(&self, login: &Variables) -> Result<Variables, String> {
        if self.desktop { Ok(login.clone()) } else { Err("the test opener has no desktop session".into()) }
    }

    fn open(&self, request: &Request, _: &Variables) -> Result<(), String> {
        let line = json!({"mode": request.mode, "path": request.path.display().to_string()});
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
            .map_err(|error| format!("the test opener's record: {error}"))?;
        file.write_all(format!("{line}\n").as_bytes()).map_err(|error| format!("the test opener's record: {error}"))
    }
}

/// The item's executable facts, its final link followed for the target.
fn item(entry: &Path, resolved: &Path) -> Result<Item, RpcError> {
    let meta = std::fs::metadata(resolved).map_err(|error| fs_error(&error, "The item"))?;
    let mut names = Vec::new();
    for path in [entry, resolved] {
        if let Some(name) = path.file_name().map(|name| name.to_string_lossy().into_owned())
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    Ok(Item { names, folder: meta.is_dir(), execute_bit: execute_bit(&meta) })
}

#[cfg(unix)]
fn execute_bit(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.is_file() && meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn execute_bit(_: &std::fs::Metadata) -> bool {
    false
}

/// A variable of `env`, its name compared as the platform compares names.
fn variable<'a>(env: &'a Variables, wanted: &str) -> Option<&'a OsStr> {
    env.iter()
        .find(|(name, _)| if cfg!(windows) { name.eq_ignore_ascii_case(wanted) } else { name == wanted })
        .map(|(_, value)| value.as_os_str())
}

/// The work of `host.open`, on a blocking thread.
fn open_now(shared: &Shared, params: &HostOpen) -> Result<Value, Failure> {
    let files = &shared.files;
    let place = files.place(shared, &params.location)?;
    let resolved = files.disk.resolve(&place.entry).map_err(|error| fs_error(&error, "The item"))?;
    if !Files::roots(shared).allows(&resolved) {
        return Err(RpcError::app(ErrorKind::Unsupported, "The location is outside every registered root").into());
    }
    let login = shared.workspace.environment();
    let env = shared
        .opener
        .session(&login)
        .map_err(|why| RpcError::app(ErrorKind::Unsupported, why).with_details(json!({"reason": "no-desktop"})))?;
    let path = PathBuf::from(names::display(&place.entry));
    if params.mode == OpenMode::Default && !params.allow_executable {
        let pathext = variable(&login, "PATHEXT").map(|value| value.to_string_lossy().into_owned());
        if let Some(why) = executable(Host::THIS, &item(&place.entry, &resolved)?, pathext.as_deref()) {
            let name = place
                .entry
                .file_name()
                .map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
            return Err(RpcError::app(ErrorKind::Conflict, format!("{name}: {why}, so opening it may run it"))
                .with_details(json!({"reason": "executable"}))
                .into());
        }
    }
    let request = Request { path, mode: params.mode };
    shared.opener.open(&request, &env).map_err(|why| {
        RpcError::app(ErrorKind::Io, format!("The host's opener failed: {why}"))
            .with_details(json!({"reason": "io", "native": why}))
    })?;
    Ok(serde_json::to_value(Opened {}).expect("results serialize"))
}

/// `host.open`, admitted as `operation`: a repeated operation ID returns
/// the stored outcome and opens nothing again.
pub async fn open(shared: &Arc<Shared>, operation: Operation, params: HostOpen) -> Operation {
    shared
        .ops
        .run(operation, |_| {
            let shared = Arc::clone(shared);
            async move {
                tokio::task::spawn_blocking(move || open_now(&shared, &params)).await.unwrap_or_else(|_| {
                    Err(Failure::Unknown(RpcError::app(ErrorKind::UnknownOutcome, "The opener stopped unexpectedly")))
                })
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(host: Host, mode: OpenMode, path: &str) -> Vec<String> {
        invocation(host, mode, Path::new(path)).words()
    }

    #[test]
    fn each_platform_opens_and_shows_with_its_own_command() {
        assert_eq!(words(Host::MacOs, OpenMode::Default, "/w/atlas/README.md"), ["open", "/w/atlas/README.md"]);
        assert_eq!(words(Host::MacOs, OpenMode::Show, "/w/atlas/my notes.md"), ["open", "-R", "/w/atlas/my notes.md"]);
        assert_eq!(
            words(Host::Freedesktop, OpenMode::Default, "/w/atlas/README.md"),
            ["xdg-open", "/w/atlas/README.md"]
        );
        assert_eq!(
            words(Host::Freedesktop, OpenMode::Show, "/w/atlas/my notes.md"),
            [
                "dbus-send",
                "--session",
                "--print-reply",
                "--dest=org.freedesktop.FileManager1",
                "--type=method_call",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
                "array:string:file:///w/atlas/my%20notes.md",
                "string:"
            ]
        );
        assert_eq!(
            invocation(Host::Windows, OpenMode::Default, Path::new(r"C:\w\atlas\README.md")),
            Invocation::ShellExecute(PathBuf::from(r"C:\w\atlas\README.md"))
        );
        assert_eq!(
            words(Host::Windows, OpenMode::Show, r"C:\w\atlas\README.md"),
            ["explorer", r"/select,C:\w\atlas\README.md"]
        );
    }

    #[test]
    fn a_file_uri_encodes_every_byte_but_unreserved_ones_and_slashes() {
        assert_eq!(file_uri(Path::new("/w/a b/ü#%.md")), "file:///w/a%20b/%C3%BC%23%25.md");
    }

    fn named(name: &str) -> Item {
        Item { names: vec![name.into()], ..Item::default() }
    }

    #[test]
    fn unix_hosts_count_an_execute_bit_and_their_launchers() {
        for host in [Host::MacOs, Host::Freedesktop] {
            let marked = Item { execute_bit: true, ..named("build") };
            assert_eq!(executable(host, &marked, None).as_deref(), Some("it is marked executable"));
            assert_eq!(executable(host, &named("notes.txt"), None), None);
            assert_eq!(executable(host, &named("run.sh"), None), None, "a script without its bit opens as text");
            let folder = Item { folder: true, execute_bit: true, ..named("docs") };
            assert_eq!(executable(host, &folder, None), None, "a folder's search bit is not an execute bit");
        }
        let app = Item { folder: true, ..named("Calculator.app") };
        assert_eq!(executable(Host::MacOs, &app, None).as_deref(), Some(".app files are programs"));
        assert!(executable(Host::MacOs, &named("Deploy.COMMAND"), None).is_some());
        assert_eq!(executable(Host::MacOs, &named("editor.desktop"), None), None);
        assert!(executable(Host::Freedesktop, &named("editor.desktop"), None).is_some());
        assert_eq!(executable(Host::Freedesktop, &named("Calculator.app"), None), None);
        let link = Item { names: vec!["latest".into(), "tool.desktop".into()], ..Item::default() };
        assert!(executable(Host::Freedesktop, &link, None).is_some(), "a link's target counts");
    }

    #[test]
    fn windows_counts_pathext_shortcuts_and_installers() {
        assert_eq!(executable(Host::Windows, &named("setup.EXE"), None).as_deref(), Some(".exe files are programs"));
        assert!(executable(Host::Windows, &named("build.bat"), None).is_some());
        assert_eq!(executable(Host::Windows, &named("tool.py"), None), None);
        assert!(executable(Host::Windows, &named("tool.py"), Some(".COM;.EXE;.PY")).is_some(), "PATHEXT decides");
        assert_eq!(executable(Host::Windows, &named("build.bat"), Some(".EXE")), None);
        assert!(executable(Host::Windows, &named("Editor.lnk"), None).unwrap().contains("shortcuts"));
        assert!(executable(Host::Windows, &named("app.msi"), None).unwrap().contains("installers"));
        let folder = Item { folder: true, ..named("tools.exe") };
        assert_eq!(executable(Host::Windows, &folder, None), None);
        let marked = Item { execute_bit: true, ..named("notes.txt") };
        assert_eq!(executable(Host::Windows, &marked, None), None, "Windows has no execute bit");
    }

    fn vars(pairs: &[(&str, &str)]) -> Variables {
        pairs.iter().map(|(name, value)| (OsString::from(name), OsString::from(value))).collect()
    }

    #[test]
    fn display_variables_come_from_the_first_source_naming_a_display() {
        let own = vars(&[("PATH", "/bin"), ("DISPLAY", "")]);
        let login = vars(&[("PATH", "/usr/bin"), ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1/bus")]);
        let manager = vars(&[
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("XDG_RUNTIME_DIR", "/run/user/1"),
            ("XDG_CURRENT_DESKTOP", "GNOME"),
            ("HOME", "/h"),
        ]);
        assert_eq!(display_variables(&[own.clone(), login.clone()]), None, "no desktop session");
        let found = display_variables(&[own, login.clone(), manager]).unwrap();
        assert_eq!(
            found,
            vars(&[
                ("WAYLAND_DISPLAY", "wayland-0"),
                ("XDG_RUNTIME_DIR", "/run/user/1"),
                ("XDG_CURRENT_DESKTOP", "GNOME")
            ])
        );
        let env = with_display(&login, found);
        assert!(env.contains(&(OsString::from("PATH"), OsString::from("/usr/bin"))), "{env:?}");
        assert!(env.contains(&(OsString::from("WAYLAND_DISPLAY"), OsString::from("wayland-0"))), "{env:?}");
        let x11 = vars(&[("DISPLAY", ":0"), ("XAUTHORITY", "/h/.Xauthority")]);
        assert_eq!(display_variables(std::slice::from_ref(&x11)), Some(x11));
    }

    #[test]
    fn the_user_managers_environment_is_read_line_by_line() {
        let parsed = parse_lines("DISPLAY=:0\nLANG=C.UTF-8\nnot a variable\n=x\nEMPTY=\n");
        assert_eq!(parsed, vars(&[("DISPLAY", ":0"), ("LANG", "C.UTF-8"), ("EMPTY", "")]));
    }

    #[test]
    fn the_recorder_writes_a_json_line_per_request_and_can_have_no_desktop() {
        let file = std::env::temp_dir().join(format!("scryned-recorder-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let recorder = Recorder { file: file.clone(), desktop: true };
        let env = recorder.session(&Vec::new()).unwrap();
        recorder.open(&Request { path: "/w/a.txt".into(), mode: OpenMode::Show }, &env).unwrap();
        recorder.open(&Request { path: "/w/b.txt".into(), mode: OpenMode::Default }, &env).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<Value> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(lines, [json!({"mode":"show","path":"/w/a.txt"}), json!({"mode":"default","path":"/w/b.txt"})]);
        let _ = std::fs::remove_file(&file);
        assert!(Recorder { file, desktop: false }.session(&Vec::new()).unwrap_err().contains("no desktop"));
    }

    #[test]
    fn files_that_run_code_when_opened_count_beside_the_programs() {
        for name in ["page.hta", "saver.SCR", "old.pif", "panel.cpl", "console.msc", "app.jar", "keys.reg"] {
            assert!(executable(Host::Windows, &named(name), None).is_some(), "{name}");
            assert!(executable(Host::Windows, &named(name), Some(".EXE")).is_some(), "{name} whatever PATHEXT says");
        }
        for name in ["Setup.terminal", "build.tool", "app.jar", "Install.pkg", "Suite.mpkg"] {
            assert!(executable(Host::MacOs, &named(name), None).is_some(), "{name}");
        }
        for name in ["Resize.workflow", "Resize.action"] {
            let bundle = Item { folder: true, ..named(name) };
            assert!(executable(Host::MacOs, &bundle, None).is_some(), "{name}");
        }
        assert_eq!(executable(Host::Freedesktop, &named("Setup.terminal"), None), None);
        assert_eq!(executable(Host::Windows, &named("notes.txt"), None), None);
    }
}
