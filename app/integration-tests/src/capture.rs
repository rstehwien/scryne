//! Review captures: named scripts in `captures/` that drive `scry tui` in
//! the [`Sandbox`] and capture its screen between steps, rendered as HTML
//! into one review page. Each script also runs under the `terminal` theme,
//! with 16 colours and with `NO_COLOR`, and fails if any capture there draws
//! an RGB colour. `captures/README.md` describes the format.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::Detached;
use crate::html::{self, Entry};
use crate::keys::{Button, Key, Pointer};
use crate::sandbox::Sandbox;
use crate::shot::Shot;
use crate::terminal::Tty;

/// The workspaces whose daemons a script may set up: alpha's and beta's.
const WORKSPACES: [&str; 2] = ["alpha", "beta"];

/// The terminal's size when a script names none.
pub const SIZE: (u16, u16) = (120, 32);

/// The glyph set `scry tui` starts with when a script names none.
pub const GLYPHS: &str = "unicode";

/// A parsed capture script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    /// The file's name without `.capture`.
    pub name: String,
    /// What its leading steps set before `scry tui` starts.
    pub setup: Setup,
    pub steps: Vec<Step>,
}

/// What a script's leading steps set: they come before every step that
/// drives `scry tui`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The size `scry tui` starts at.
    pub size: (u16, u16),
    /// `theme` in the sandbox client's `tui.toml`.
    pub theme: Option<String>,
    /// The themes the script runs under, once each, its captures named
    /// `<capture>.<theme>`; none runs it once.
    pub themes: Vec<String>,
    /// Variables set over the sandbox's own.
    pub env: BTreeMap<String, String>,
    /// The glyph set `scry tui` starts with; [`GLYPHS`] when none is named.
    pub glyphs: Option<String>,
    /// Whether alpha's daemon offers the fixture agent's launch profile.
    pub agent: bool,
    /// Whether alpha's daemon detects agents and shells, finding Claude
    /// Code alone on its login `PATH`.
    pub detect: bool,
    /// Variables a workspace's daemon is started again with, once the
    /// sandbox is built: `(workspace, name, value)`.
    pub daemon_env: Vec<(String, String, String)>,
    /// Whether the run starts from [`Sandbox::empty`]: no connection
    /// profiles, projects or roots.
    pub empty: bool,
    /// Files written into alpha's work folder before `scry tui` starts.
    pub writes: Vec<Write>,
    /// Lines appended to the sandbox client's `tui.toml` before `scry tui`
    /// starts, after the theme.
    pub settings: Vec<String>,
    /// Whether `scry tui` starts as on a first start: with no `--glyphs`,
    /// so the Glyph check opens, and a client state that has not told the
    /// daemon's terminal about the keyboard, so the keyboard notice shows.
    pub first_start: bool,
    /// Whether alpha's daemon is stopped before `scry tui` starts, which
    /// starts it again and says so.
    pub stopped: bool,
    /// Programs the daemons need on this host, such as the preview tools:
    /// without one, the script's test says why and runs nothing, unless
    /// `SCRYNE_TEST_REQUIRE` names it.
    pub needs: Vec<String>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            size: SIZE,
            theme: None,
            themes: Vec::new(),
            env: BTreeMap::new(),
            glyphs: None,
            agent: false,
            detect: false,
            daemon_env: Vec::new(),
            empty: false,
            writes: Vec::new(),
            settings: Vec::new(),
            first_start: false,
            stopped: false,
            needs: Vec::new(),
        }
    }
}

/// What a leading `file` or `files` step writes into alpha's work folder,
/// at a relative path whose folders are separated by `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    /// `file "PATH" "TEXT"`: the text, at PATH.
    File(String, String),
    /// `files "FOLDER" COUNT`: COUNT empty files, `entry-0000.md` on, in
    /// FOLDER.
    Entries(String, u16),
    /// `program "PATH" "TEXT"`: the text at PATH, marked executable on
    /// Unix.
    Program(String, String),
}

impl Write {
    /// Writes it under `work`, making the folders it needs.
    fn apply(&self, work: &Path) {
        let under = |path: &str| path.split('/').fold(work.to_path_buf(), |at, part| at.join(part));
        let made =
            |dir: &Path| std::fs::create_dir_all(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        let write = |path: &Path, text: &str| {
            std::fs::write(path, text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        };
        match self {
            Self::File(path, text) => {
                let path = under(path);
                made(path.parent().expect("a file's folder"));
                write(&path, text);
            }
            Self::Program(path, text) => {
                let path = under(path);
                made(path.parent().expect("a file's folder"));
                write(&path, text);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                }
            }
            Self::Entries(folder, count) => {
                let folder = under(folder);
                made(&folder);
                for n in 0..*count {
                    write(&folder.join(format!("entry-{n:04}.md")), "");
                }
            }
        }
    }
}

/// The variables the sandbox pins for `scry tui`, empty unless a script
/// sets them: colour on, and no truecolor claimed.
const PINNED: [&str; 2] = ["COLORTERM", "NO_COLOR"];

/// One way of running a script: the theme written to `tui.toml` and the
/// environment over the sandbox's. Two runs with equal variants draw the
/// same screens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    pub theme: Option<String>,
    /// Every variable set, the pinned ones included.
    pub env: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// A resize; a leading `size` is [`Setup::size`].
    Size(u16, u16),
    Keys(Vec<Key>),
    Type(String),
    Click(Target),
    RightClick(Target),
    Hover(Target),
    /// The left button pressed at the first target and moved to the second,
    /// still held.
    Drag(Target, Target),
    /// The held button released where the drag ended.
    Drop,
    Wait(String),
    /// Waits for the text to leave the screen.
    Gone(String),
    /// Once a draft holding the text is in the recovery store, `scry tui`
    /// is killed as a crash would and started again at the size it had.
    Restart(String),
    /// A line appended to the sandbox client's `tui.toml`, which `scry tui`
    /// reads at its next start, after a later [`Step::Restart`].
    Setting(String),
    /// Beta's daemon stops, so what `scry tui` shows of it goes stale.
    StopBeta,
    /// A line appended to a workspace's daemon settings file, which its
    /// watch reloads: `(workspace, line)`.
    DaemonSetting(String, String),
    /// Another client takes control of alpha's newest session at
    /// `(cols, rows)` and keeps it until the run ends.
    Hold(u16, u16),
    Capture(String),
}

/// A cell on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// `(col, row)`, 0-based.
    Cell(u16, u16),
    /// Where the text first starts, moved by `(cols, rows)`.
    Text(String, (i32, i32)),
}

impl Script {
    /// The names of the captures it takes, in order.
    pub fn captures(&self) -> impl Iterator<Item = &str> {
        self.steps.iter().filter_map(|step| match step {
            Step::Capture(name) => Some(name.as_str()),
            _ => None,
        })
    }

    /// The glyph set `scry tui` starts with.
    pub fn glyphs(&self) -> &str {
        self.setup.glyphs.as_deref().unwrap_or(GLYPHS)
    }

    /// The environment its runs share: the pinned variables, then its own.
    fn env(&self) -> BTreeMap<String, String> {
        let mut env: BTreeMap<String, String> = PINNED.map(|name| (name.to_string(), String::new())).into();
        env.extend(self.setup.env.clone());
        env
    }

    /// The runs whose captures the review page shows, each with the theme
    /// it groups them under: one per theme of `themes`, or one run.
    pub fn runs(&self) -> Vec<(Option<String>, Variant)> {
        if self.setup.themes.is_empty() {
            return vec![(None, Variant { theme: self.setup.theme.clone(), env: self.env() })];
        }
        let themed = |theme: &String| (Some(theme.clone()), Variant { theme: Some(theme.clone()), env: self.env() });
        self.setup.themes.iter().map(themed).collect()
    }

    /// The runs that must draw no RGB colour, each with what it checks:
    /// the `terminal` theme with no truecolor, no theme and no truecolor
    /// (16 colours), and `NO_COLOR` over the script's (first) theme. The
    /// `terminal` theme passes content's RGB colours through, a session's
    /// and a picture's, and with truecolor (`COLORTERM`) a picture is drawn,
    /// so its check claims none.
    pub fn checks(&self) -> [(&'static str, Variant); 3] {
        let with = |name: &str, value: &str| {
            let mut env = self.env();
            env.insert(name.to_string(), value.to_string());
            env
        };
        let theme = self.setup.themes.first().or(self.setup.theme.as_ref()).cloned();
        [
            ("the terminal theme", Variant { theme: Some("terminal".into()), env: with("COLORTERM", "") }),
            ("16 colours", Variant { theme: None, env: with("COLORTERM", "") }),
            ("NO_COLOR", Variant { theme, env: with("NO_COLOR", "1") }),
        ]
    }
}

/// Whether `name` may name a script or a capture, and so a file.
fn named(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The steps that may only lead a script, before `scry tui` starts.
const LEADING: [&str; 14] = [
    "theme",
    "themes",
    "env",
    "glyphs",
    "agent",
    "detect",
    "daemon-env",
    "empty",
    "file",
    "files",
    "program",
    "first-start",
    "stopped",
    "needs",
];

/// Parses the script `name`; an error names the line.
pub fn parse(name: &str, source: &str) -> Result<Script, String> {
    if !named(name) {
        return Err(format!("a script's name is lowercase letters, digits and hyphens: {name}"));
    }
    let mut script = Script { name: name.to_string(), setup: Setup::default(), steps: Vec::new() };
    let mut held = false;
    let mut sized = false;
    for (index, line) in source.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |why: String| format!("{name} line {}: {why}", index + 1);
        let (word, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(word, rest)| (word, rest.trim()));
        // A first `size` and any `setting` before every other step lead too;
        // later, `size` resizes and `setting` waits for a `restart`.
        let leading =
            script.steps.is_empty() && (LEADING.contains(&word) || (word == "size" && !sized) || word == "setting");
        if leading {
            lead(word, rest, &mut script.setup).map_err(at)?;
            sized |= word == "size";
            continue;
        }
        if LEADING.contains(&word) {
            return Err(at(format!("{word} comes before every other step")));
        }
        let step = step(word, rest, &mut held, &script).map_err(at)?;
        script.steps.push(step);
    }
    if script.captures().next().is_none() {
        return Err(format!("{name}: no capture"));
    }
    let last_setting = script.steps.iter().rposition(|step| matches!(step, Step::Setting(_)));
    let last_restart = script.steps.iter().rposition(|step| matches!(step, Step::Restart(_)));
    if last_setting.is_some_and(|setting| last_restart.is_none_or(|restart| restart < setting)) {
        return Err(format!("{name}: a setting is read at the next restart, and none follows it"));
    }
    if script.setup.empty {
        let alone = |step: &Step| matches!(step, Step::StopBeta | Step::Restart(_) | Step::Hold(..));
        let set_up = script.setup.agent
            || script.setup.detect
            || !script.setup.daemon_env.is_empty()
            || script.setup.first_start
            || script.setup.stopped;
        if set_up || script.steps.iter().any(alone) {
            return Err(format!(
                "{name}: empty starts with no alpha to offer an agent, detect, hold in, set a daemon's \
                 variables for, stop, start as on a first start, stop beta in or restart"
            ));
        }
    }
    if script.setup.first_start && script.setup.glyphs.is_some() {
        return Err(format!("{name}: first-start names no glyph set, so the Glyph check asks for one"));
    }
    if script.setup.first_start && script.steps.iter().any(|step| matches!(step, Step::Restart(_))) {
        return Err(format!("{name}: first-start is the first start only, and no restart follows it"));
    }
    if script.setup.stopped && script.setup.daemon_env.iter().any(|(workspace, ..)| workspace == "alpha") {
        return Err(format!("{name}: stopped alpha leaves alpha's daemon for scry tui to start, with no variables"));
    }
    Ok(script)
}

/// A leading step, into `setup`.
fn lead(word: &str, rest: &str, setup: &mut Setup) -> Result<(), String> {
    match word {
        "size" => setup.size = size(rest)?,
        "theme" if setup.theme.is_some() => return Err("a second theme".into()),
        "themes" if !setup.themes.is_empty() => return Err("a second themes".into()),
        "theme" | "themes" if setup.theme.is_some() || !setup.themes.is_empty() => {
            return Err("theme and themes together".into());
        }
        "theme" => setup.theme = Some(theme(rest)?),
        "themes" => {
            for name in rest.split_whitespace() {
                let name = theme(name)?;
                if setup.themes.contains(&name) {
                    return Err(format!("themes names {name} twice"));
                }
                setup.themes.push(name);
            }
            if setup.themes.is_empty() {
                return Err("themes needs at least one theme".into());
            }
        }
        "glyphs" if setup.glyphs.is_some() => return Err("a second glyphs".into()),
        "glyphs" if ["nerd", "unicode", "ascii"].contains(&rest) => setup.glyphs = Some(rest.to_string()),
        "glyphs" => return Err(format!("glyphs is nerd, unicode or ascii, not {rest:?}")),
        "agent" if setup.agent => return Err("a second agent".into()),
        "agent" if !rest.is_empty() => return Err(format!("nothing may follow agent: {rest}")),
        "agent" => setup.agent = true,
        "detect" if setup.detect => return Err("a second detect".into()),
        "detect" if !rest.is_empty() => return Err(format!("nothing may follow detect: {rest}")),
        "detect" => setup.detect = true,
        "daemon-env" => {
            let (workspace, rest) = rest.split_once(char::is_whitespace).ok_or("daemon-env WORKSPACE NAME VALUE")?;
            let workspace = workspace_of(workspace)?;
            let (name, value) = variable(rest.trim())?;
            if setup.daemon_env.iter().any(|(at, set, _)| *at == workspace && *set == name) {
                return Err(format!("a second daemon-env {workspace} {name}"));
            }
            setup.daemon_env.push((workspace, name, value));
        }
        "empty" if setup.empty => return Err("a second empty".into()),
        "empty" if !rest.is_empty() => return Err(format!("nothing may follow empty: {rest}")),
        "empty" => setup.empty = true,
        "first-start" if setup.first_start => return Err("a second first-start".into()),
        "first-start" if !rest.is_empty() => return Err(format!("nothing may follow first-start: {rest}")),
        "first-start" => setup.first_start = true,
        "stopped" if rest != "alpha" => {
            return Err(format!("stopped alpha: only the local route's daemon is started, not {rest:?}"));
        }
        "stopped" if setup.stopped => return Err("a second stopped alpha".into()),
        "stopped" => setup.stopped = true,
        "setting" => setup.settings.push(only_text(rest)?),
        "needs" if !setup.needs.is_empty() => return Err("a second needs".into()),
        "needs" => {
            for program in rest.split_whitespace() {
                let fine = program.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
                if !fine {
                    return Err(format!("a program's name is letters, digits, hyphens and underscores: {program}"));
                }
                setup.needs.push(program.to_string());
            }
            if setup.needs.is_empty() {
                return Err("needs names at least one program".into());
            }
        }
        "file" => {
            let (path, text) = quoted(rest)?;
            setup.writes.push(Write::File(relative(&path)?, only_text(text)?));
        }
        "program" => {
            let (path, text) = quoted(rest)?;
            setup.writes.push(Write::Program(relative(&path)?, only_text(text)?));
        }
        "files" => {
            let (folder, count) = quoted(rest)?;
            let count = count.parse().ok().filter(|&n| n > 0).ok_or("files \"FOLDER\" COUNT, COUNT 1 to 65535")?;
            setup.writes.push(Write::Entries(relative(&folder)?, count));
        }
        "env" => {
            let (name, value) = variable(rest)?;
            if setup.env.contains_key(&name) {
                return Err(format!("a second env {name}"));
            }
            setup.env.insert(name, value);
        }
        _ => unreachable!("{word} is not a leading step"),
    }
    Ok(())
}

/// A path inside alpha's work folder: names separated by `/`, none empty,
/// `.` or `..`.
fn relative(path: &str) -> Result<String, String> {
    let fine = |part: &str| !part.is_empty() && part != "." && part != ".." && !part.contains(['\\', ':']);
    if path.split('/').all(fine) {
        Ok(path.to_string())
    } else {
        Err(format!("a path inside the work folder is names separated by /: {path:?}"))
    }
}

/// A workspace whose daemon a script sets up: `alpha` or `beta`.
fn workspace_of(word: &str) -> Result<String, String> {
    if WORKSPACES.contains(&word) {
        Ok(word.to_string())
    } else {
        Err(format!("a daemon's workspace is alpha or beta, not {word:?}"))
    }
}

/// A theme's name: it names files, as a capture's does.
fn theme(rest: &str) -> Result<String, String> {
    if named(rest) {
        Ok(rest.to_string())
    } else {
        Err(format!("a theme's name is lowercase letters, digits and hyphens: {rest}"))
    }
}

/// `NAME VALUE`: a variable's name, and one word or text in double quotes.
fn variable(rest: &str) -> Result<(String, String), String> {
    let (name, value) = rest.split_once(char::is_whitespace).ok_or("env NAME VALUE")?;
    let well_formed =
        name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && !name.starts_with(|c: char| c.is_ascii_digit());
    if !well_formed {
        return Err(format!("a variable's name is letters, digits and underscores: {name}"));
    }
    let value = value.trim();
    let value = if value.starts_with('"') {
        only_text(value)?
    } else if value.contains(char::is_whitespace) {
        return Err(format!("a value with spaces goes in double quotes: {value}"));
    } else {
        value.to_string()
    };
    Ok((name.to_string(), value))
}

/// One line's step, after the leading ones; `held` says whether a drag
/// holds the button.
fn step(word: &str, rest: &str, held: &mut bool, script: &Script) -> Result<Step, String> {
    match word {
        "size" => size(rest).map(|(cols, rows)| Step::Size(cols, rows)),
        "key" => {
            let keys = rest.split_whitespace().map(key).collect::<Result<Vec<_>, _>>()?;
            if keys.is_empty() { Err("key needs at least one key".into()) } else { Ok(Step::Keys(keys)) }
        }
        "type" => Ok(Step::Type(only_text(rest)?)),
        "wait" => Ok(Step::Wait(only_text(rest)?)),
        "gone" => Ok(Step::Gone(only_text(rest)?)),
        "restart" => Ok(Step::Restart(only_text(rest)?)),
        "setting" => Ok(Step::Setting(only_text(rest)?)),
        "stop" if rest != "beta" => Err(format!("stop beta: only beta's daemon stops, not {rest:?}")),
        "stop" if script.steps.contains(&Step::StopBeta) => Err("beta is already stopped".into()),
        "stop" => Ok(Step::StopBeta),
        "daemon-setting" => {
            let (workspace, line) = rest.split_once(char::is_whitespace).ok_or("daemon-setting WORKSPACE \"LINE\"")?;
            Ok(Step::DaemonSetting(workspace_of(workspace)?, only_text(line.trim())?))
        }
        "hold" if script.steps.iter().any(|step| matches!(step, Step::Hold(..))) => {
            Err("alpha's session is already held".into())
        }
        "hold" => size(rest).map(|(cols, rows)| Step::Hold(cols, rows)),
        "click" => Ok(Step::Click(only_target(rest)?)),
        "right-click" => Ok(Step::RightClick(only_target(rest)?)),
        "hover" => Ok(Step::Hover(only_target(rest)?)),
        "drag" => {
            if *held {
                return Err("a drag is already held".into());
            }
            let (from, rest) = target(rest)?;
            let to = rest
                .strip_prefix("to")
                .filter(|rest| rest.starts_with(char::is_whitespace))
                .ok_or("drag FROM to TO")?;
            let to = only_target(to.trim())?;
            *held = true;
            Ok(Step::Drag(from, to))
        }
        "drop" if !rest.is_empty() => Err("drop takes nothing".into()),
        "drop" if !*held => Err("drop with no drag held".into()),
        "drop" => {
            *held = false;
            Ok(Step::Drop)
        }
        "capture" if !named(rest) => Err(format!("a capture's name is lowercase letters, digits and hyphens: {rest}")),
        "capture" if script.captures().any(|taken| taken == rest) => Err(format!("a second capture named {rest}")),
        "capture" => Ok(Step::Capture(rest.to_string())),
        _ => Err(format!("unknown step {word:?}")),
    }
}

fn size(rest: &str) -> Result<(u16, u16), String> {
    let sizes: Vec<u16> = rest.split_whitespace().filter_map(|n| n.parse().ok()).filter(|&n| n > 0).collect();
    match (rest.split_whitespace().count(), sizes.as_slice()) {
        (2, &[cols, rows]) => Ok((cols, rows)),
        _ => Err("size COLS ROWS, each 1 to 65535".into()),
    }
}

/// A key's name: one character, a named key, `F1` to `F12`, `Ctrl+` a
/// letter or one of `@[\]^_`, or `Alt+` a character.
fn key(token: &str) -> Result<Key, String> {
    let one = |text: &str| {
        let mut chars = text.chars();
        chars.next().filter(|_| chars.next().is_none())
    };
    let key = if let Some(rest) = token.strip_prefix("Ctrl+") {
        one(rest)
            .filter(|c| c.is_ascii_alphabetic() || "@[\\]^_".contains(*c))
            .map(|c| Key::Ctrl(c.to_ascii_lowercase()))
    } else if let Some(rest) = token.strip_prefix("Alt+") {
        one(rest).map(Key::Alt)
    } else {
        match token {
            "Space" => Some(Key::Char(' ')),
            "Enter" => Some(Key::Enter),
            "Esc" => Some(Key::Esc),
            "Tab" => Some(Key::Tab),
            "BackTab" => Some(Key::BackTab),
            "Backspace" => Some(Key::Backspace),
            "Delete" => Some(Key::Delete),
            "Up" => Some(Key::Up),
            "Down" => Some(Key::Down),
            "Left" => Some(Key::Left),
            "Right" => Some(Key::Right),
            "Home" => Some(Key::Home),
            "End" => Some(Key::End),
            "PageUp" => Some(Key::PageUp),
            "PageDown" => Some(Key::PageDown),
            _ => token
                .strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .filter(|n| (1..=12).contains(n))
                .map(Key::F)
                .or_else(|| one(token).map(Key::Char)),
        }
    };
    key.ok_or_else(|| format!("no key {token:?}"))
}

/// Text in double quotes at the start of `rest`, and what follows it.
fn quoted(rest: &str) -> Result<(String, &str), String> {
    rest.strip_prefix('"')
        .and_then(|inner| inner.split_once('"'))
        .map(|(text, after)| (text.to_string(), after.trim()))
        .ok_or_else(|| format!("text goes in double quotes: {rest}"))
}

fn only_text(rest: &str) -> Result<String, String> {
    match quoted(rest)? {
        (text, "") => Ok(text),
        (_, after) => Err(format!("nothing may follow the text: {after}")),
    }
}

/// `col,row`, either signed.
fn pair(token: &str) -> Option<(i32, i32)> {
    let (col, row) = token.split_once(',')?;
    Some((col.parse().ok()?, row.parse().ok()?))
}

/// The first word of `rest`.
fn first(rest: &str) -> &str {
    rest.split_whitespace().next().unwrap_or_default()
}

/// The target at the start of `rest`, and what follows it.
fn target(rest: &str) -> Result<(Target, &str), String> {
    if rest.is_empty() {
        return Err("no target".into());
    }
    if rest.starts_with('"') {
        let (text, after) = quoted(rest)?;
        let token = first(after);
        if token.is_empty() || token == "to" {
            return Ok((Target::Text(text, (0, 0)), after));
        }
        let offset = pair(token).ok_or_else(|| format!("no offset {token:?}"))?;
        return Ok((Target::Text(text, offset), after[token.len()..].trim()));
    }
    let token = first(rest);
    let cell = |n: i32| u16::try_from(n).ok();
    let (col, row) = pair(token)
        .and_then(|(col, row)| Some((cell(col)?, cell(row)?)))
        .ok_or_else(|| format!("no target {token:?}"))?;
    Ok((Target::Cell(col, row), rest[token.len()..].trim()))
}

fn only_target(rest: &str) -> Result<Target, String> {
    match target(rest)? {
        (target, "") => Ok(target),
        (_, after) => Err(format!("nothing may follow the target: {after}")),
    }
}

/// The directory of capture scripts.
pub fn directory() -> PathBuf {
    crate::programs::crate_dir().join("captures")
}

/// The scripts' names, in the order the review page shows them: by name.
pub fn names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(directory())
        .expect("the capture scripts' directory")
        .map(|entry| entry.expect("a capture script").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "capture"))
        .map(|path| path.file_stem().expect("a script's name").to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The script `name`, parsed; panics when it is missing or wrong.
pub fn load(name: &str) -> Script {
    let path = directory().join(format!("{name}.capture"));
    let source = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    parse(name, &source).unwrap_or_else(|why| panic!("{why}"))
}

/// A capture a run took.
pub struct Taken {
    pub name: String,
    pub shot: Shot,
}

/// How long the screen must stay the same before a capture, and the most a
/// capture waits for that.
const QUIET: Duration = Duration::from_millis(300);
const SETTLE: Duration = Duration::from_secs(5);

/// Runs `script` as `variant` against a new sandbox: `scry tui` with the
/// script's glyph set, once its first screen shows both workspaces. Each
/// run has its own sandbox, since a script may change files, drafts and
/// sessions a second run would start from.
pub fn run(script: &Script, variant: &Variant) -> Vec<Taken> {
    let mut sandbox = match (script.setup.empty, script.setup.agent, script.setup.detect) {
        (true, ..) => Sandbox::empty(),
        (false, true, true) => Sandbox::with_agent_and_detection(),
        (false, true, false) => Sandbox::with_agent(),
        (false, false, true) => Sandbox::with_detected_agent(),
        (false, false, false) => Sandbox::new(),
    };
    for write in &script.setup.writes {
        write.apply(&sandbox.alpha.work);
    }
    for workspace in WORKSPACES {
        let env: Vec<(&str, &str)> = script
            .setup
            .daemon_env
            .iter()
            .filter(|(at, ..)| at == workspace)
            .map(|(_, name, value)| (name.as_str(), value.as_str()))
            .collect();
        if !env.is_empty() {
            sandbox.restart_with(workspace, &env);
        }
    }
    if let Some(theme) = &variant.theme {
        sandbox.write_theme(theme);
    }
    for line in &script.setup.settings {
        sandbox.append_setting(line);
    }
    if script.setup.first_start {
        sandbox.alpha.fresh_client_state();
    }
    if script.setup.stopped {
        sandbox.stop_daemon("alpha");
    }
    // Stops the daemon Add workspace… starts in an empty sandbox, or the
    // one `scry tui` starts for a stopped alpha, after `scry tui` and
    // before the sandbox's own.
    let _started = (script.setup.empty || script.setup.stopped).then(|| Detached::started_by(&sandbox.alpha, None));
    let scryned = crate::programs::scryned().to_string_lossy().into_owned();
    let mut env: Vec<(&str, &str)> = variant.env.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    if script.setup.stopped {
        env.push(("SCRYNED_BIN", &scryned));
    }
    let glyphs = ["--glyphs", script.glyphs()];
    let args: &[&str] = if script.setup.first_start { &[] } else { &glyphs };
    // A beta started again with variables of its own may not be usable,
    // so only its band is waited for.
    let restarted_beta = script.setup.daemon_env.iter().any(|(workspace, ..)| workspace == "beta");
    // The first start's Glyph check covers the navigator.
    let shown: &[&str] = if script.setup.first_start {
        &["Glyph check"]
    } else if restarted_beta {
        &["atlas", "notes", "beta"]
    } else {
        &["atlas", "notes", "beacon"]
    };
    let start = |sandbox: &Sandbox, (cols, rows): (u16, u16)| {
        if script.setup.empty {
            sandbox.started_empty_with(cols, rows, script.glyphs(), &env)
        } else {
            sandbox.started_showing(cols, rows, args, &env, shown)
        }
    };
    let mut size = script.setup.size;
    let mut tty = start(&sandbox, size);
    let mut held = None;
    // Dropped before the sandbox, so it lets go while alpha's daemon runs.
    let mut holder = None;
    let mut taken = Vec::new();
    // The screen a right-click was given, until the next pointer step,
    // whose text target is an entry of the menu it opens.
    let mut menu = None;
    for step in &script.steps {
        let opened = menu.take();
        match step {
            Step::Size(cols, rows) => {
                size = (*cols, *rows);
                tty.resize(*cols, *rows);
            }
            Step::Keys(keys) => tty.keys(keys),
            Step::Type(text) => tty.type_text(text),
            Step::Click(target) => tty.click(at(&tty, target, opened.as_ref())),
            Step::RightClick(target) => {
                let cell = at(&tty, target, opened.as_ref());
                menu = Some(tty.shot());
                tty.right_click(cell);
            }
            Step::Hover(target) => tty.hover(at(&tty, target, opened.as_ref())),
            Step::Drag(from, to) => {
                let (from, to) = (at(&tty, from, opened.as_ref()), at(&tty, to, None));
                tty.pointer(Pointer::Press(Button::Left), from);
                tty.pointer(Pointer::Drag(Button::Left), midway(from, to));
                tty.pointer(Pointer::Drag(Button::Left), to);
                held = Some(to);
            }
            Step::Drop => {
                tty.pointer(Pointer::Release(Button::Left), held.take().expect("the parser checks a drag is held"));
            }
            Step::Wait(text) => {
                drop(tty.wait_for(text));
                menu = opened;
            }
            Step::Gone(text) => {
                drop(tty.wait_gone(text));
                menu = opened;
            }
            Step::Setting(line) => sandbox.append_setting(line),
            Step::Restart(text) => {
                sandbox.wait_for_draft(text);
                sandbox.crash(&tty);
                tty = start(&sandbox, size);
            }
            // Alpha's, beta's and the host's, in that order.
            Step::StopBeta => drop(sandbox.daemons.remove(1)),
            Step::DaemonSetting(workspace, line) => sandbox.append_daemon_setting(workspace, line),
            Step::Hold(cols, rows) => {
                // `scry ls` lists alpha's sessions oldest first.
                let listed = crate::out(&sandbox.alpha.scry_ok(&["ls"], ""));
                let newest = listed.lines().last().and_then(|line| line.split('\t').next());
                let session = newest.expect("alpha has a session to hold").trim().to_string();
                holder = Some(Tty::hold(&sandbox.alpha, &session, *cols, *rows));
            }
            Step::Capture(name) => {
                taken.push(Taken { name: name.clone(), shot: settled(&tty) });
                menu = opened;
            }
        }
    }
    drop(holder);
    taken
}

/// The cell `target` names now, waiting for its text; after a right-click
/// on `menu`, the screen then, its text is an entry of the menu opened, not
/// the same words in the status line or on `menu`'s rows.
fn at(tty: &Tty, target: &Target, menu: Option<&Shot>) -> (u16, u16) {
    match target {
        Target::Cell(col, row) => (*col, *row),
        Target::Text(text, (cols, rows)) => {
            let (col, row) = match menu {
                Some(before) => tty.menu_entry(before, text),
                None => tty.wait_for(text).locate(text),
            };
            let moved = |at: u16, by: i32| {
                u16::try_from(i32::from(at) + by)
                    .unwrap_or_else(|_| panic!("{text:?} moved by {cols},{rows} is off the screen"))
            };
            (moved(col, *cols), moved(row, *rows))
        }
    }
}

/// The cell halfway from `from` to `to`.
fn midway(from: (u16, u16), to: (u16, u16)) -> (u16, u16) {
    (u16::midpoint(from.0, to.0), u16::midpoint(from.1, to.1))
}

/// The screen once it has stayed the same for [`QUIET`], or after
/// [`SETTLE`] if it keeps changing.
fn settled(tty: &Tty) -> Shot {
    let deadline = Instant::now() + SETTLE;
    let mut last = tty.shot();
    let mut since = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let now = tty.shot();
        if now != last {
            last = now;
            since = Instant::now();
        }
        if since.elapsed() >= QUIET || Instant::now() >= deadline {
            return last;
        }
    }
}

/// Where `SCRYNE_CAPTURES` says to write captures: an absolute path, or
/// one relative to this crate's directory, where `cargo test` runs tests.
pub fn output() -> Option<PathBuf> {
    let dir = std::env::var_os("SCRYNE_CAPTURES").filter(|dir| !dir.is_empty())?;
    Some(std::env::current_dir().expect("the test's working directory").join(dir))
}

/// A capture's file in the output directory: `<script>.<capture>.html`,
/// or `<script>.<capture>.<theme>.html` for a run of `themes`.
fn file(script: &str, theme: Option<&str>, capture: &str) -> String {
    match theme {
        Some(theme) => format!("{script}.{capture}.{theme}.html"),
        None => format!("{script}.{capture}.html"),
    }
}

/// Tests write in turn, so each index sees every capture written before it.
static WRITING: Mutex<()> = Mutex::new(());

/// Writes the captures `runs` took of `script` to `dir`, each as its HTML
/// fragment, and `index.html` again: every script's captures in order,
/// grouped by theme, those this directory has.
pub fn write(dir: &Path, script: &Script, runs: &[(Option<String>, Vec<Taken>)]) {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    std::fs::create_dir_all(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
    for (theme, taken) in runs {
        for Taken { name, shot } in taken {
            let path = dir.join(file(&script.name, theme.as_deref(), name));
            std::fs::write(&path, html::fragment(shot)).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        }
    }
    let scripts: Vec<Script> = names().iter().map(|name| load(name)).collect();
    let shown: Vec<(&str, Option<String>, &str, Option<String>)> = scripts
        .iter()
        .flat_map(|script| {
            script.runs().into_iter().flat_map(move |(theme, _)| {
                script.captures().map(move |capture| (script.name.as_str(), theme.clone(), capture))
            })
        })
        .map(|(script, theme, capture)| {
            let fragment = std::fs::read_to_string(dir.join(file(script, theme.as_deref(), capture))).ok();
            (script, theme, capture, fragment)
        })
        .collect();
    let entries: Vec<Entry> = shown
        .iter()
        .map(|(script, theme, capture, fragment)| Entry {
            script,
            theme: theme.as_deref(),
            capture,
            fragment: fragment.as_deref(),
        })
        .collect();
    let index = dir.join("index.html");
    std::fs::write(&index, html::page(&entries)).unwrap_or_else(|error| panic!("{}: {error}", index.display()));
}

/// The test of the script `name`: it parses, and every step and capture
/// runs, once per theme it names; under the `terminal` theme, with 16
/// colours and with `NO_COLOR` no capture draws an RGB colour; and with
/// `SCRYNE_CAPTURES` set its captures are written. A check whose variant
/// a review run already is reuses that run. A script that `needs` a
/// program this host lacks skips, unless `SCRYNE_TEST_REQUIRE` names it.
pub fn check(name: &str) {
    let script = load(name);
    for program in &script.setup.needs {
        if crate::find(program, &[]).is_none() {
            crate::require::skip(&format!("captures {name}"), program, &format!("no {program} on this host"));
            return;
        }
    }
    let runs = script.runs();
    let mut ran: Vec<(Variant, Vec<Taken>)> =
        runs.iter().map(|(_, variant)| (variant.clone(), run(&script, variant))).collect();
    let mut coloured = Vec::new();
    let mut screen = None;
    for (what, variant) in script.checks() {
        if !ran.iter().any(|(done, _)| *done == variant) {
            let taken = run(&script, &variant);
            ran.push((variant.clone(), taken));
        }
        let (_, taken) = ran.iter().find(|(done, _)| *done == variant).expect("the check's run");
        for Taken { name: capture, shot } in taken {
            if let Some((col, row)) = shot.rgb() {
                let cell = shot.text_from(col, row).chars().next().unwrap_or(' ');
                coloured.push(format!("{name} › {capture} under {what}: an RGB colour at {col},{row} ({cell:?})"));
                screen.get_or_insert_with(|| shot.text());
            }
        }
    }
    if let Some(dir) = output() {
        let shown: Vec<(Option<String>, Vec<Taken>)> =
            runs.into_iter().zip(ran).map(|((theme, _), (_, taken))| (theme, taken)).collect();
        write(&dir, &script, &shown);
    }
    if let Some(screen) = screen {
        panic!("{}\nThe first:\n{screen}", coloured.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str, offset: (i32, i32)) -> Target {
        Target::Text(text.into(), offset)
    }

    #[test]
    fn a_script_lists_its_steps_and_captures() {
        let source = r#"
# The palette over the first screen.
size 100 30
wait "▸ atlas   3 files"
key Ctrl+P Down Enter Esc ? Space F5 Alt+x BackTab
type "layout "
click "F1 Palette"
right-click "atlas" +2,-1
hover 4,7
restart "Typed"
stop beta
daemon-setting alpha "[limits]"
hold 60 12
drag "README.md" to "Agents is empty." +4,6
capture tab-drag
drop
size 70 20
capture after-the-drop
"#;
        let script = parse("09-tab-drag", source).unwrap();
        assert_eq!(script.name, "09-tab-drag");
        assert_eq!(script.setup, Setup { size: (100, 30), ..Setup::default() });
        assert_eq!(
            script.steps,
            [
                Step::Wait("▸ atlas   3 files".into()),
                Step::Keys(vec![
                    Key::Ctrl('p'),
                    Key::Down,
                    Key::Enter,
                    Key::Esc,
                    Key::Char('?'),
                    Key::Char(' '),
                    Key::F(5),
                    Key::Alt('x'),
                    Key::BackTab,
                ]),
                Step::Type("layout ".into()),
                Step::Click(text("F1 Palette", (0, 0))),
                Step::RightClick(text("atlas", (2, -1))),
                Step::Hover(Target::Cell(4, 7)),
                Step::Restart("Typed".into()),
                Step::StopBeta,
                Step::DaemonSetting("alpha".into(), "[limits]".into()),
                Step::Hold(60, 12),
                Step::Drag(text("README.md", (0, 0)), text("Agents is empty.", (4, 6))),
                Step::Capture("tab-drag".into()),
                Step::Drop,
                Step::Size(70, 20),
                Step::Capture("after-the-drop".into()),
            ]
        );
    }

    #[test]
    fn leading_steps_set_up_the_run_before_scry_tui_starts() {
        let source = r#"
# Leading steps, in any order, then the script.
theme tokyo-night
env COLORTERM truecolor
env LABEL "two words"
env EMPTY ""
glyphs ascii
agent
detect
needs pdftoppm ffmpeg
daemon-env beta SCRYNED_TEST_PROTOCOL_VERSION 0.4
daemon-env alpha LABEL "two words"
program "atlas/build.cmd" "echo built"
file "atlas/.env" "SECRET=1"
files "notes/many" 2005
file "first/plan.md" ""
setting "[documents]"
size 172 48
setting "line-numbers = false"
size 100 30
key Enter
size 80 24
capture start
"#;
        let script = parse("16-documents", source).unwrap();
        let env = [("COLORTERM", "truecolor"), ("EMPTY", ""), ("LABEL", "two words")];
        assert_eq!(
            script.setup,
            Setup {
                size: (172, 48),
                theme: Some("tokyo-night".into()),
                themes: Vec::new(),
                env: env.map(|(name, value)| (name.to_string(), value.to_string())).into(),
                glyphs: Some("ascii".into()),
                agent: true,
                detect: true,
                daemon_env: vec![
                    ("beta".into(), "SCRYNED_TEST_PROTOCOL_VERSION".into(), "0.4".into()),
                    ("alpha".into(), "LABEL".into(), "two words".into()),
                ],
                empty: false,
                writes: vec![
                    Write::Program("atlas/build.cmd".into(), "echo built".into()),
                    Write::File("atlas/.env".into(), "SECRET=1".into()),
                    Write::Entries("notes/many".into(), 2005),
                    Write::File("first/plan.md".into(), String::new()),
                ],
                settings: vec!["[documents]".into(), "line-numbers = false".into()],
                first_start: false,
                stopped: false,
                needs: vec!["pdftoppm".into(), "ffmpeg".into()],
            }
        );
        let first = parse("41-first", "first-start\nstopped alpha\nkey Enter\ncapture start").unwrap();
        assert!(first.setup.first_start && first.setup.stopped);
        let empty = parse("24-empty", "empty\nfile \"first/plan.md\" \"# Plan\"\nkey Enter\ncapture start").unwrap();
        assert!(empty.setup.empty);
        assert_eq!(script.glyphs(), "ascii");
        // A second leading size is a resize, and ends the leading steps.
        assert_eq!(
            script.steps,
            [Step::Size(100, 30), Step::Keys(vec![Key::Enter]), Step::Size(80, 24), Step::Capture("start".into())]
        );
        let plain = parse("plain", "capture start").unwrap();
        assert_eq!((&plain.setup, plain.glyphs()), (&Setup::default(), GLYPHS));
    }

    #[test]
    fn a_setting_is_appended_for_a_later_restart_to_read() {
        let source = "key Enter\nsetting \"[documents]\"\nsetting \"line-numbers = false\"\nrestart \"x\"\ncapture off";
        let script = parse("32-find", source).unwrap();
        assert_eq!(
            script.steps,
            [
                Step::Keys(vec![Key::Enter]),
                Step::Setting("[documents]".into()),
                Step::Setting("line-numbers = false".into()),
                Step::Restart("x".into()),
                Step::Capture("off".into()),
            ]
        );
        let unread = "bad: a setting is read at the next restart, and none follows it";
        assert_eq!(parse("bad", "key Enter\nsetting \"a = 1\"\ncapture start").unwrap_err(), unread);
        // Before every other step, it is read at the first start.
        let leading = parse("41-first", "setting \"a = 1\"\ncapture start").unwrap();
        assert_eq!(
            (leading.setup.settings, leading.steps),
            (vec!["a = 1".to_string()], vec![Step::Capture("start".into())])
        );
        assert_eq!(parse("bad", "restart \"x\"\nsetting \"a = 1\"\ncapture start").unwrap_err(), unread);
        assert_eq!(parse("bad", "setting a\ncapture start").unwrap_err(), "bad line 1: text goes in double quotes: a");
        // After `write_theme`'s file, which may not end its last line.
        let written = crate::sandbox::appended("theme = \"terminal\"\n[documents]", "line-numbers = false");
        assert_eq!(written, "theme = \"terminal\"\n[documents]\nline-numbers = false\n");
        assert_eq!(crate::sandbox::appended("", "[documents]"), "[documents]\n");
    }

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())).collect()
    }

    #[test]
    fn a_script_runs_once_or_once_per_theme_and_is_checked_without_rgb() {
        let plain = parse("plain", "capture start").unwrap();
        let pinned = env(&[("COLORTERM", ""), ("NO_COLOR", "")]);
        assert_eq!(plain.runs(), [(None, Variant { theme: None, env: pinned.clone() })]);
        let [terminal, sixteen, no_color] = plain.checks();
        assert_eq!(terminal, ("the terminal theme", Variant { theme: Some("terminal".into()), env: pinned.clone() }));
        // With no theme and no truecolor, a plain script's run is the
        // 16-colour check, which so needs no run of its own.
        assert_eq!(sixteen, ("16 colours", plain.runs()[0].1.clone()));
        let no_color_env = env(&[("COLORTERM", ""), ("NO_COLOR", "1")]);
        assert_eq!(no_color, ("NO_COLOR", Variant { theme: None, env: no_color_env }));

        let themed = parse("themed", "themes tokyo-night terminal\nenv COLORTERM truecolor\ncapture start").unwrap();
        let truecolor = env(&[("COLORTERM", "truecolor"), ("NO_COLOR", "")]);
        let variant = |theme: &str| Variant { theme: Some(theme.into()), env: truecolor.clone() };
        assert_eq!(
            themed.runs(),
            [(Some("tokyo-night".into()), variant("tokyo-night")), (Some("terminal".into()), variant("terminal"))]
        );
        let [terminal, sixteen, no_color] = themed.checks();
        assert_eq!(terminal.1, Variant { theme: Some("terminal".into()), env: pinned.clone() });
        assert_eq!(sixteen.1, Variant { theme: None, env: pinned });
        let no_color_env = env(&[("COLORTERM", "truecolor"), ("NO_COLOR", "1")]);
        assert_eq!(no_color.1, Variant { theme: Some("tokyo-night".into()), env: no_color_env });
    }

    /// What `empty` refuses beside it.
    const EMPTY_ALONE: &str = "bad: empty starts with no alpha to offer an agent, detect, hold in, set a daemon's \
                               variables for, stop, start as on a first start, stop beta in or restart";

    #[test]
    fn leading_steps_are_refused_naming_the_line() {
        let refused = |source: &str| parse("bad", &format!("{source}\ncapture start")).unwrap_err();
        for (source, said) in [
            ("theme Tokyo", "bad line 1: a theme's name is lowercase letters, digits and hyphens: Tokyo"),
            ("theme", "bad line 1: a theme's name is lowercase letters, digits and hyphens: "),
            ("theme a\ntheme b", "bad line 2: a second theme"),
            ("themes a\nthemes b", "bad line 2: a second themes"),
            ("theme a\nthemes b", "bad line 2: theme and themes together"),
            ("themes a\ntheme b", "bad line 2: theme and themes together"),
            ("themes", "bad line 1: themes needs at least one theme"),
            ("themes a b a", "bad line 1: themes names a twice"),
            ("themes a B", "bad line 1: a theme's name is lowercase letters, digits and hyphens: B"),
            ("glyphs emoji", "bad line 1: glyphs is nerd, unicode or ascii, not \"emoji\""),
            ("glyphs ascii\nglyphs nerd", "bad line 2: a second glyphs"),
            ("agent\nagent", "bad line 2: a second agent"),
            ("needs", "bad line 1: needs names at least one program"),
            ("needs ffmpeg\nneeds pdftoppm", "bad line 2: a second needs"),
            ("needs ./ffmpeg", "bad line 1: a program's name is letters, digits, hyphens and underscores: ./ffmpeg"),
            ("key Enter\nneeds ffmpeg", "bad line 2: needs comes before every other step"),
            ("agent fixture", "bad line 1: nothing may follow agent: fixture"),
            ("key Enter\nagent", "bad line 2: agent comes before every other step"),
            ("env NO_COLOR", "bad line 1: env NAME VALUE"),
            ("env 1X y", "bad line 1: a variable's name is letters, digits and underscores: 1X"),
            ("env A-B y", "bad line 1: a variable's name is letters, digits and underscores: A-B"),
            ("env X two words", "bad line 1: a value with spaces goes in double quotes: two words"),
            ("env X \"open", "bad line 1: text goes in double quotes: \"open"),
            ("env X 1\nenv X 2", "bad line 2: a second env X"),
            ("key Enter\ntheme a", "bad line 2: theme comes before every other step"),
            ("size 80 24\nsize 90 30\nenv X 1", "bad line 3: env comes before every other step"),
            ("capture first\nglyphs nerd", "bad line 2: glyphs comes before every other step"),
            ("key Enter\nthemes a", "bad line 2: themes comes before every other step"),
            ("empty\nempty", "bad line 2: a second empty"),
            ("empty now", "bad line 1: nothing may follow empty: now"),
            ("key Enter\nempty", "bad line 2: empty comes before every other step"),
            ("empty\nagent", EMPTY_ALONE),
            ("empty\ndetect", EMPTY_ALONE),
            ("empty\ndaemon-env beta X 1", EMPTY_ALONE),
            ("empty\nkey Enter\nstop beta", EMPTY_ALONE),
            ("empty\nkey Enter\nhold 60 12", EMPTY_ALONE),
            ("empty\nfirst-start", EMPTY_ALONE),
            ("empty\nstopped alpha", EMPTY_ALONE),
            ("first-start\nfirst-start", "bad line 2: a second first-start"),
            ("first-start now", "bad line 1: nothing may follow first-start: now"),
            ("key Enter\nfirst-start", "bad line 2: first-start comes before every other step"),
            ("first-start\nglyphs nerd", "bad: first-start names no glyph set, so the Glyph check asks for one"),
            (
                "first-start\nkey Enter\nrestart \"x\"",
                "bad: first-start is the first start only, and no restart follows it",
            ),
            ("stopped beta", "bad line 1: stopped alpha: only the local route's daemon is started, not \"beta\""),
            ("stopped alpha\nstopped alpha", "bad line 2: a second stopped alpha"),
            ("key Enter\nstopped alpha", "bad line 2: stopped comes before every other step"),
            (
                "stopped alpha\ndaemon-env alpha X 1",
                "bad: stopped alpha leaves alpha's daemon for scry tui to start, with no variables",
            ),
            ("setting a", "bad line 1: text goes in double quotes: a"),
            ("detect\ndetect", "bad line 2: a second detect"),
            ("detect now", "bad line 1: nothing may follow detect: now"),
            ("key Enter\ndetect", "bad line 2: detect comes before every other step"),
            ("daemon-env beta", "bad line 1: daemon-env WORKSPACE NAME VALUE"),
            ("daemon-env gamma X 1", "bad line 1: a daemon's workspace is alpha or beta, not \"gamma\""),
            ("daemon-env beta X", "bad line 1: env NAME VALUE"),
            ("daemon-env beta X 1\ndaemon-env beta X 2", "bad line 2: a second daemon-env beta X"),
            ("key Enter\ndaemon-env beta X 1", "bad line 2: daemon-env comes before every other step"),
            ("program \"../x\" \"\"", "bad line 1: a path inside the work folder is names separated by /: \"../x\""),
            ("key Enter\nprogram \"x\" \"\"", "bad line 2: program comes before every other step"),
            ("file atlas \"x\"", "bad line 1: text goes in double quotes: atlas \"x\""),
            ("file \"atlas/x\"", "bad line 1: text goes in double quotes: "),
            ("file \"../x\" \"\"", "bad line 1: a path inside the work folder is names separated by /: \"../x\""),
            ("file \"/x\" \"\"", "bad line 1: a path inside the work folder is names separated by /: \"/x\""),
            ("files \"notes/many\" 0", "bad line 1: files \"FOLDER\" COUNT, COUNT 1 to 65535"),
            ("files \"notes/many\"", "bad line 1: files \"FOLDER\" COUNT, COUNT 1 to 65535"),
        ] {
            assert_eq!(refused(source), said, "{source}");
        }
    }

    #[test]
    fn mistakes_are_refused_naming_the_line() {
        let refused = |source: &str| parse("bad", &format!("capture start\n{source}")).unwrap_err();
        for (source, said) in [
            ("jump 1,2", "bad line 2: unknown step \"jump\""),
            ("key Ctrl+", "bad line 2: no key \"Ctrl+\""),
            ("key Shift+x", "bad line 2: no key \"Shift+x\""),
            ("key F13", "bad line 2: no key \"F13\""),
            ("key", "bad line 2: key needs at least one key"),
            ("wait atlas", "bad line 2: text goes in double quotes: atlas"),
            ("wait \"atlas", "bad line 2: text goes in double quotes: \"atlas"),
            ("type \"a\" b", "bad line 2: nothing may follow the text: b"),
            ("click", "bad line 2: no target"),
            ("click 3", "bad line 2: no target \"3\""),
            ("click \"a\" +1", "bad line 2: no offset \"+1\""),
            ("click 1,2 3,4", "bad line 2: nothing may follow the target: 3,4"),
            ("drag 1,2 3,4", "bad line 2: drag FROM to TO"),
            ("drop", "bad line 2: drop with no drag held"),
            ("drag 1,2 to 3,4\ndrag 1,2 to 3,4", "bad line 3: a drag is already held"),
            ("size 0 5", "bad line 2: size COLS ROWS, each 1 to 65535"),
            ("size 80", "bad line 2: size COLS ROWS, each 1 to 65535"),
            ("drop now", "bad line 2: drop takes nothing"),
            ("restart", "bad line 2: text goes in double quotes: "),
            ("stop alpha", "bad line 2: stop beta: only beta's daemon stops, not \"alpha\""),
            ("stop beta\nstop beta", "bad line 3: beta is already stopped"),
            ("daemon-setting alpha", "bad line 2: daemon-setting WORKSPACE \"LINE\""),
            ("daemon-setting gamma \"x\"", "bad line 2: a daemon's workspace is alpha or beta, not \"gamma\""),
            ("daemon-setting beta x", "bad line 2: text goes in double quotes: x"),
            ("hold 60", "bad line 2: size COLS ROWS, each 1 to 65535"),
            ("hold 60 12\nhold 60 12", "bad line 3: alpha's session is already held"),
            ("capture Start", "bad line 2: a capture's name is lowercase letters, digits and hyphens: Start"),
            ("capture start", "bad line 2: a second capture named start"),
        ] {
            assert_eq!(refused(source), said, "{source}");
        }
        assert_eq!(parse("bad", "key Enter\n").unwrap_err(), "bad: no capture");
        assert_eq!(
            parse("Bad name", "capture x").unwrap_err(),
            "a script's name is lowercase letters, digits and hyphens: Bad name"
        );
    }
}
