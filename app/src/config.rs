//! The user's settings: `settings.jsonc` (see [`crate::paths::config_file`]),
//! parsed leniently (comments and trailing commas) into typed structs that
//! reject unknown keys. A load error names the file, line and column.
//!
//! Profiles are the user's data. No profile is named in this code: the
//! first-run file comes from `assets/starter-settings.jsonc` ([`starter`]).
//!
//! [`Config`] is the app-wide global: the settings in force, which a failed
//! reload leaves in place.

pub mod starter;

use std::{
    fmt,
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui_kit::{App, Global};
use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize};

/// The placeholders a profile's command templates may use.
pub const PLACEHOLDERS: [&str; 3] = ["agent_session", "cwd", "session"];

/// `settings.jsonc`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// For editors; Scryne ignores it.
    #[serde(rename = "$schema")]
    pub schema: Option<String>,
    pub version: u32,
    /// Folders to open on the first run.
    pub folders: Vec<PathBuf>,
    /// The profile New terminal starts.
    pub default_profile: Option<String>,
    /// Launch profiles, in file order.
    pub profiles: IndexMap<String, Profile>,
    pub terminal: TerminalSettings,
    /// How the Projects panel finds repositories under a project's folders.
    pub discovery: Discovery,
    /// Removed from Scryne's own environment at startup when it was started
    /// from inside an agent (`CLAUDECODE` is set).
    pub scrub_parent_agent_env: Vec<String>,
}

/// What a Claude Code session or its host app exports to its children: the
/// session's identity, the host's login and its SDK switches. Inherited,
/// `CLAUDE_CODE_CHILD_SESSION` turns off transcript saving, so `--resume`
/// finds nothing, and `CLAUDE_CODE_DISABLE_TERMINAL_TITLE` turns off OSC 7501.
/// Settings an owner may set themselves stay: `CLAUDE_EFFORT`, `ANTHROPIC_*`
/// and `MCP_*`.
pub const DEFAULT_SCRUB: [&str; 30] = [
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_DISABLE_TERMINAL_TITLE",
    "CLAUDE_CODE_CHILD_SESSION",
    // The parent session and its host.
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_HOST_SESSION_ID",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_PID",
    "CLAUDE_CODE_DESKTOP_APP_VERSION",
    "CLAUDE_AGENT_SDK_VERSION",
    // The host's login.
    "CLAUDE_CODE_ACCOUNT_UUID",
    "CLAUDE_CODE_ORGANIZATION_UUID",
    "CLAUDE_CODE_USER_EMAIL",
    "CLAUDE_CODE_OAUTH_SCOPES",
    "CLAUDE_CODE_SDK_HAS_HOST_AUTH_REFRESH",
    // The host's SDK switches.
    "CLAUDE_AGENT_SDK_MCP_NO_PREFIX",
    "CLAUDE_CODE_TERMINAL_MCP_TOOLS",
    "CLAUDE_CODE_REPORT_FINDINGS",
    "CLAUDE_CODE_DISABLE_CRON",
    "CLAUDE_CODE_SIMPLE",
    "CLAUDE_CODE_EAGER_FLUSH",
    "CLAUDE_CODE_EMIT_STARTUP_TIMING",
    "CLAUDE_CODE_EMIT_TOOL_USE_SUMMARIES",
    "CLAUDE_CODE_ENABLE_ASK_USER_QUESTION_TOOL",
    "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING",
    "CLAUDE_CODE_STARTUP_FAILURE_RESULTS",
    "CLAUDE_PREVIEW_CLASSIFIER_FLOOR",
];

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: None,
            version: 1,
            folders: Vec::new(),
            default_profile: None,
            profiles: IndexMap::new(),
            terminal: TerminalSettings::default(),
            discovery: Discovery::default(),
            scrub_parent_agent_env: DEFAULT_SCRUB.map(String::from).to_vec(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TerminalSettings {
    /// What Shift+Enter sends when the profile sets nothing.
    pub shift_enter: String,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self { shift_enter: "\x1b\r".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Discovery {
    /// Levels below a project's folder the search looks for repositories.
    pub max_depth: usize,
    /// Directories the search never enters: absolute or `~/` paths.
    pub exclude: Vec<PathBuf>,
    /// Directories listed per project folder before the search stops.
    pub dir_budget: usize,
}

impl Default for Discovery {
    fn default() -> Self {
        Self { max_depth: 6, exclude: Vec::new(), dir_budget: 20_000 }
    }
}

/// How a session starts: a named entry under `profiles`. Serialized only
/// into the layout, with the session that started from it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Profile {
    /// Typed into the shell once it is ready.
    pub command: Option<String>,
    /// Run instead of a shell.
    pub program: Option<String>,
    /// The shell and its arguments; `$SHELL -l` when absent.
    #[serde(deserialize_with = "program_and_args")]
    pub shell: Option<Vec<String>>,
    pub agent: bool,
    pub resume: Option<String>,
    pub resume_fallback: Option<String>,
    pub resume_latest: bool,
    pub resume_pick: Option<String>,
    pub restore: Option<Restore>,
    pub monitor: bool,
    pub watch: Vec<WatchRule>,
    /// An icon name, or a path to an SVG.
    pub icon: Option<String>,
    pub label: Option<String>,
    pub color: Option<String>,
    pub area: Option<Area>,
    /// What Shift+Enter sends; overrides `terminal.shift_enter`.
    pub shift_enter: Option<String>,
}

/// What a profile runs, from which fields it sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileKind {
    /// Just a shell.
    Terminal,
    /// A command typed into the shell and watched as an agent.
    Agent,
    /// A command typed into the shell, or a program in its place.
    Program,
}

impl Profile {
    pub fn kind(&self) -> ProfileKind {
        match (self.command.is_some() || self.program.is_some(), self.agent) {
            (false, _) => ProfileKind::Terminal,
            (true, true) => ProfileKind::Agent,
            (true, false) => ProfileKind::Program,
        }
    }

    /// The command templates that are set, with their keys.
    pub fn templates(&self) -> impl Iterator<Item = (&'static str, &str)> {
        [
            ("command", &self.command),
            ("resume", &self.resume),
            ("resume_fallback", &self.resume_fallback),
            ("resume_pick", &self.resume_pick),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some((key, value.as_deref()?)))
    }
}

/// What a relaunch does with an agent session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Restore {
    Resume,
    Ask,
    Shell,
}

/// Where a new session's panel opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    Center,
    Bottom,
    Left,
    Right,
}

/// An output pattern that marks the session as needing attention.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchRule {
    /// A regular expression matched against each output line.
    pub pattern: String,
    /// The status a match sets; `needs-input` when absent.
    pub state: Option<WatchState>,
    /// A regular expression that ends the status when a line matches it,
    /// as Enter does.
    pub until: Option<String>,
}

impl WatchRule {
    /// A rule with just a pattern.
    pub fn new(pattern: impl Into<String>) -> Self {
        Self { pattern: pattern.into(), state: None, until: None }
    }

    /// The status a match sets.
    pub fn status(&self) -> crate::sessions::status::Status {
        self.state.unwrap_or(WatchState::NeedsInput).status()
    }
}

/// What a watch rule's match says the session needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WatchState {
    NeedsPermission,
    NeedsInput,
    NeedsAuth,
}

impl WatchState {
    pub fn status(self) -> crate::sessions::status::Status {
        use crate::sessions::status::Status;
        match self {
            Self::NeedsPermission => Status::NeedsPermission,
            Self::NeedsInput => Status::NeedsInput,
            Self::NeedsAuth => Status::NeedsAuth,
        }
    }
}

/// `"fish"` or `["fish", "-l"]`; `null` leaves it unset.
fn program_and_args<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<String>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    let args = match Option::<OneOrMany>::deserialize(deserializer)? {
        None => return Ok(None),
        Some(OneOrMany::One(program)) => vec![program],
        Some(OneOrMany::Many(args)) => args,
    };
    if args.first().is_none_or(|program| program.is_empty()) {
        return Err(serde::de::Error::custom("`shell` needs a program"));
    }
    Ok(Some(args))
}

/// A line and column in the settings file, both from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// Why the settings file did not load.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigError {
    pub file: PathBuf,
    /// `None` when the file could not be read at all.
    pub position: Option<Position>,
    pub message: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.position {
            Some(Position { line, column }) => {
                write!(f, "{}:{line}:{column}: {}", self.file.display(), self.message)
            }
            None => write!(f, "{}: {}", self.file.display(), self.message),
        }
    }
}

impl std::error::Error for ConfigError {}

/// An environment lookup for path expansion, so tests can supply their own.
pub type Vars<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Parse and check settings text that came from `file`, expanding paths
/// with `vars`.
pub fn parse(text: &str, file: &Path, vars: Vars) -> Result<Settings, ConfigError> {
    let error = |position, message| ConfigError { file: file.to_path_buf(), position, message };
    let mut settings: Settings = serde_json_lenient::from_str(text).map_err(|err| {
        let message = err.to_string();
        if err.line() == 0 {
            return error(None, message);
        }
        // The message ends with the position, which is reported separately.
        let message = message
            .strip_suffix(&format!(" at line {} column {}", err.line(), err.column()))
            .map(str::to_string)
            .unwrap_or(message);
        error(Some(char_position(text, err.line(), err.column())), message)
    })?;
    if let Err(Invalid { path, message }) = settings.check() {
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        return Err(error(locate(text, &path), message));
    }
    settings.expand_paths(vars);
    Ok(settings)
}

/// Serde counts columns in bytes; convert one to characters, as
/// [`locate`] counts them.
fn char_position(text: &str, line: usize, byte_column: usize) -> Position {
    let line_text = text.split('\n').nth(line - 1).unwrap_or_default().as_bytes();
    let bytes = &line_text[..byte_column.min(line_text.len())];
    // Count the bytes that start a character.
    let column = bytes.iter().filter(|&&b| b & 0xC0 != 0x80).count();
    Position { line, column }
}

/// A rule the settings break, and the key path where they break it.
struct Invalid {
    path: Vec<String>,
    message: String,
}

impl Settings {
    /// The rules serde cannot check by itself.
    fn check(&self) -> Result<(), Invalid> {
        for (name, profile) in &self.profiles {
            let invalid = |key: &str, message: String| Invalid {
                path: vec!["profiles".into(), name.clone(), key.into()],
                message,
            };
            if profile.program.is_some() {
                if profile.command.is_some() {
                    return Err(invalid(
                        "program",
                        format!("profile \"{name}\" sets both `command` and `program`; use one"),
                    ));
                }
                if profile.shell.is_some() {
                    return Err(invalid(
                        "shell",
                        format!("profile \"{name}\" sets `shell`, but `program` runs without one"),
                    ));
                }
            }
            if profile.monitor && profile.program.is_some() {
                return Err(invalid(
                    "monitor",
                    format!("profile \"{name}\" sets `monitor`, but `program` runs without a shell prompt to watch"),
                ));
            }
            for (key, template) in profile.templates() {
                if let Some(unknown) = placeholders(template).into_iter().find(|name| !PLACEHOLDERS.contains(name)) {
                    return Err(invalid(
                        key,
                        format!(
                            "profile \"{name}\" uses `{{{unknown}}}` in `{key}`; \
                             the placeholders are {{agent_session}}, {{cwd}} and {{session}}"
                        ),
                    ));
                }
            }
        }
        if let Some(relative) =
            self.discovery.exclude.iter().find(|path| !path.is_absolute() && !path.starts_with("~"))
        {
            return Err(Invalid {
                path: vec!["discovery".into(), "exclude".into()],
                message: format!(
                    "discovery.exclude has \"{}\"; give an absolute path or one starting with ~/",
                    relative.display()
                ),
            });
        }
        if let Some(default) = &self.default_profile
            && !self.profiles.contains_key(default)
        {
            return Err(Invalid {
                path: vec!["default_profile".into()],
                message: format!("default_profile \"{default}\" is not one of the profiles"),
            });
        }
        Ok(())
    }

    /// Expand `~` and `$VAR` where the value is a path: `folders`,
    /// `discovery.exclude`, and each profile's `program`, `shell` and `icon`.
    /// Commands are left to the shell.
    fn expand_paths(&mut self, vars: Vars) {
        for folder in self.folders.iter_mut().chain(&mut self.discovery.exclude) {
            *folder = expand(&folder.to_string_lossy(), vars).into();
        }
        for profile in self.profiles.values_mut() {
            let values = [&mut profile.program, &mut profile.icon].into_iter().flatten();
            for value in values.chain(profile.shell.iter_mut().flatten()) {
                *value = expand(value, vars);
            }
        }
    }
}

/// Read and parse `file`, expanding paths from the process environment.
pub fn load(file: &Path) -> Result<Settings, ConfigError> {
    let text = std::fs::read_to_string(file).map_err(|err| ConfigError {
        file: file.to_path_buf(),
        position: None,
        message: err.to_string(),
    })?;
    parse(&text, file, &process_var)
}

fn process_var(name: &str) -> Option<String> {
    match name {
        "HOME" => Some(crate::paths::home().to_string_lossy().into_owned()).filter(|home| !home.is_empty()),
        _ => std::env::var(name).ok(),
    }
}

/// The `{name}` placeholders in a template, in order. A brace right after
/// `$` is the shell's `${VAR}`, and braces around anything but a name (such
/// as awk's `{print $1}`) are left alone.
pub fn placeholders(template: &str) -> Vec<&str> {
    placeholder_spans(template).into_iter().map(|(_, name)| name).collect()
}

/// [`placeholders`] with the byte range each one takes, braces included.
pub fn placeholder_spans(template: &str) -> Vec<(Range<usize>, &str)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(offset) = template[from..].find('{') {
        let open = from + offset;
        from = open + 1;
        if template[..open].ends_with('$') {
            continue;
        }
        let rest = &template[open + 1..];
        let name = &rest[..name_len(rest)];
        if !name.is_empty() && rest[name.len()..].starts_with('}') {
            from += name.len() + 1;
            found.push((open..from, name));
        }
    }
    found
}

/// The length of the name `text` starts with: a letter or `_`, then letters,
/// digits and `_`.
fn name_len(text: &str) -> usize {
    if text.starts_with(|c: char| c.is_ascii_digit()) {
        return 0;
    }
    text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(text.len())
}

/// `~` (alone or before `/`) becomes `$HOME`, and `$VAR` or `${VAR}` the
/// variable's value. A variable that is not set is left as written.
pub fn expand(text: &str, vars: Vars) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    if let Some(after) = text.strip_prefix('~')
        && (after.is_empty() || after.starts_with('/'))
        && let Some(home) = vars("HOME")
    {
        out.push_str(&home);
        rest = after;
    }
    while let Some(dollar) = rest.find('$') {
        out.push_str(&rest[..dollar]);
        let after = &rest[dollar + 1..];
        // `${NAME}` or `$NAME`, and how much of `after` it takes.
        let (name, taken) = match after.strip_prefix('{') {
            Some(braced) => match braced.find('}') {
                Some(end) if name_len(braced) == end => (&braced[..end], end + 2),
                _ => ("", 0),
            },
            None => {
                let len = name_len(after);
                (&after[..len], len)
            }
        };
        match Some(name).filter(|name| !name.is_empty()).and_then(vars) {
            Some(value) => {
                out.push_str(&value);
                rest = &after[taken..];
            }
            None => {
                out.push('$');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The position of the key at `path` (object keys from the root) in JSONC
/// `text`, or of the deepest part of it that exists.
fn locate(text: &str, path: &[&str]) -> Option<Position> {
    let mut scanner = Scanner { text: text.as_bytes(), pos: 0 };
    let mut found = None;
    for key in path {
        scanner.skip_blank();
        if scanner.peek() != Some(b'{') {
            break;
        }
        match scanner.find_key(key) {
            Some(offset) => found = Some(offset),
            None => break,
        }
    }
    let before = &text[..found?];
    let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
    Some(Position { line: before.matches('\n').count() + 1, column: before[line_start..].chars().count() + 1 })
}

/// Just enough of a JSONC reader to find a key: strings, comments and
/// nesting. The text has already parsed, so it is well formed.
struct Scanner<'a> {
    text: &'a [u8],
    pos: usize,
}

impl Scanner<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn rest(&self) -> &[u8] {
        &self.text[self.pos.min(self.text.len())..]
    }

    /// Skip whitespace and comments.
    fn skip_blank(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_ascii_whitespace() => self.pos += 1,
                Some(b'/') if self.rest().starts_with(b"//") => {
                    self.pos += self.rest().iter().position(|&c| c == b'\n').unwrap_or(self.rest().len());
                }
                Some(b'/') if self.rest().starts_with(b"/*") => {
                    let end = self.rest()[2..].windows(2).position(|w| w == b"*/");
                    self.pos += end.map_or(self.rest().len(), |end| end + 4);
                }
                _ => return,
            }
        }
    }

    /// With the scanner on a `{`, find `key` among that object's own keys
    /// and stop on its value. Returns the key's offset.
    fn find_key(&mut self, key: &str) -> Option<usize> {
        self.pos += 1;
        loop {
            self.skip_blank();
            if self.peek() != Some(b'"') {
                return None;
            }
            let start = self.pos;
            let name = self.string();
            self.skip_blank();
            if self.peek() == Some(b':') {
                self.pos += 1;
            }
            self.skip_blank();
            if name == key.as_bytes() {
                return Some(start);
            }
            self.skip_value();
            self.skip_blank();
            if self.peek() == Some(b',') {
                self.pos += 1;
            }
        }
    }

    /// Read the string the scanner is on, unescaping only `\"` and `\\`
    /// (enough to compare keys).
    fn string(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        self.pos += 1;
        while let Some(c) = self.peek() {
            self.pos += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    out.extend(self.peek());
                    self.pos += 1;
                }
                c => out.push(c),
            }
        }
        out
    }

    /// Skip the value the scanner is on.
    fn skip_value(&mut self) {
        match self.peek() {
            Some(b'"') => {
                self.string();
            }
            Some(b'{' | b'[') => {
                let mut depth = 0usize;
                loop {
                    self.skip_blank();
                    match self.peek() {
                        None => return,
                        Some(b'"') => {
                            self.string();
                        }
                        Some(b'{' | b'[') => {
                            depth += 1;
                            self.pos += 1;
                        }
                        Some(b'}' | b']') => {
                            depth -= 1;
                            self.pos += 1;
                            if depth == 0 {
                                return;
                            }
                        }
                        Some(_) => self.pos += 1,
                    }
                }
            }
            // A number, `true`, `false` or `null`.
            _ => {
                while let Some(c) = self.peek()
                    && !(c.is_ascii_whitespace() || matches!(c, b',' | b'}' | b']' | b'/'))
                {
                    self.pos += 1;
                }
            }
        }
    }
}

/// The settings in force, the file they came from, and a load error not yet
/// shown to the owner.
pub struct Config {
    file: PathBuf,
    settings: Arc<Settings>,
    unshown_error: Option<ConfigError>,
}

impl Global for Config {}

impl Config {
    /// Settings with no profiles, for `file`.
    pub fn empty(file: PathBuf) -> Self {
        Self { file, settings: Arc::new(Settings::default()), unshown_error: None }
    }

    /// Load `file`. When that fails, run with no profiles and keep the error
    /// for [`Self::take_error`].
    pub fn load(file: PathBuf) -> Self {
        match load(&file) {
            Ok(settings) => Self { file, settings: Arc::new(settings), unshown_error: None },
            Err(err) => Self { unshown_error: Some(err), ..Self::empty(file) },
        }
    }

    /// Load the file again. On failure the settings in force stay.
    pub fn reload(&mut self) -> Result<(), ConfigError> {
        self.settings = Arc::new(load(&self.file)?);
        Ok(())
    }

    pub fn settings(&self) -> &Arc<Settings> {
        &self.settings
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The startup load's error, once.
    pub fn take_error(&mut self) -> Option<ConfigError> {
        self.unshown_error.take()
    }
}

/// What `main` does before the app starts: write the starter file when there
/// is no settings file, then load the settings. Starts no thread: `main`
/// changes the environment after it, which is safe only single-threaded.
pub fn startup() -> Config {
    let file = crate::paths::config_file();
    match starter::write_starter(&file, &starter::LoginShell::from_env()) {
        Ok(true) => eprintln!("scryne: wrote starter settings to {}", file.display()),
        Ok(false) => {}
        Err(err) => eprintln!("scryne: cannot write starter settings to {}: {err}", file.display()),
    }
    Config::load(file)
}

/// Install settings with no profiles unless `main` already installed the
/// loaded ones (the headless trial never reads the owner's file).
pub fn init(cx: &mut App) {
    if !cx.has_global::<Config>() {
        cx.set_global(Config::empty(crate::paths::config_file()));
    }
}

/// The settings in force.
pub fn settings(cx: &App) -> Arc<Settings> {
    cx.global::<Config>().settings.clone()
}

/// The startup load's error, once, for the first window to show.
pub fn take_startup_error(cx: &mut App) -> Option<ConfigError> {
    if !cx.has_global::<Config>() {
        return None;
    }
    cx.global_mut::<Config>().take_error()
}

/// Reload settings from the file; a failure keeps the settings in force.
pub fn reload(cx: &mut App) -> Result<(), ConfigError> {
    cx.global_mut::<Config>().reload()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{
        Area, Config, ConfigError, DEFAULT_SCRUB, Position, ProfileKind, Restore, Settings, WatchState, expand, locate, parse, placeholders,
    };

    fn vars(name: &str) -> Option<String> {
        match name {
            "HOME" => Some("/home/u".into()),
            "WORK" => Some("/work".into()),
            "A_B" => Some("ab".into()),
            _ => None,
        }
    }

    fn ok(text: &str) -> Settings {
        parse(text, Path::new("settings.jsonc"), &vars).unwrap_or_else(|err| panic!("{err}"))
    }

    fn err(text: &str) -> ConfigError {
        match parse(text, Path::new("settings.jsonc"), &vars) {
            Ok(settings) => panic!("expected an error, got {settings:?}"),
            Err(err) => err,
        }
    }

    /// The line an error points at.
    fn line(err: &ConfigError) -> usize {
        err.position.unwrap_or_else(|| panic!("no position in {err}")).line
    }

    #[test]
    fn profiles_keep_file_order() {
        let s = ok(r#"{ "profiles": { "zeta": {}, "alpha": {}, "mid": { "command": "x" } } }"#);
        assert_eq!(s.profiles.keys().collect::<Vec<_>>(), ["zeta", "alpha", "mid"]);
    }

    #[test]
    fn empty_object_gives_the_defaults() {
        let s = ok("{}");
        assert_eq!(s, Settings::default());
        assert_eq!(s.version, 1);
        assert!(s.profiles.is_empty());
        assert_eq!(s.terminal.shift_enter, "\x1b\r");
        assert_eq!(s.scrub_parent_agent_env, DEFAULT_SCRUB);
    }

    #[test]
    fn the_default_scrub_list_keeps_the_owners_own_settings() {
        for name in ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "CLAUDE_CODE_CHILD_SESSION"] {
            assert!(DEFAULT_SCRUB.contains(&name), "{name}");
        }
        for name in ["CLAUDE_EFFORT", "ANTHROPIC_BASE_URL", "ANTHROPIC_API_KEY", "CLAUDE_CONFIG_DIR", "MCP_TIMEOUT"] {
            assert!(!DEFAULT_SCRUB.contains(&name), "{name}");
        }
    }

    #[test]
    fn accepts_schema_comments_and_trailing_commas() {
        let s = ok(r#"
            // A comment.
            {
              "$schema": "./settings.schema.json", /* another */
              "version": 1,
              "default_profile": "t",
              "profiles": { "t": { "area": "bottom", }, },
              "terminal": { "shift_enter": "\n" },
              "scrub_parent_agent_env": ["X"],
            }
        "#);
        assert_eq!(s.schema.as_deref(), Some("./settings.schema.json"));
        assert_eq!(s.default_profile.as_deref(), Some("t"));
        assert_eq!(s.profiles["t"].area, Some(Area::Bottom));
        assert_eq!(s.terminal.shift_enter, "\n");
        assert_eq!(s.scrub_parent_agent_env, ["X"]);
    }

    #[test]
    fn every_profile_field_parses() {
        let s = ok(r#"{ "profiles": {
            "a": { "command": "run {agent_session} in {cwd} as {session}", "agent": true,
                   "shell": ["fish", "-l"], "resume": "r {agent_session}", "resume_fallback": "f",
                   "resume_latest": true, "resume_pick": "p", "restore": "ask",
                   "icon": "robot", "label": "A", "color": "orange", "area": "center", "shift_enter": "\n" },
            "p": { "program": "/bin/tail",
                   "watch": [ { "pattern": "[Pp]assword:", "state": "needs-auth", "until": "ok" }, { "pattern": "x" } ] },
            "m": { "monitor": true },
            "s": { "shell": "nu" },
        } }"#);
        let a = &s.profiles["a"];
        assert_eq!(a.shell.as_deref(), Some(&["fish".to_string(), "-l".to_string()][..]));
        assert_eq!(a.restore, Some(Restore::Ask));
        assert!(a.resume_latest);
        assert_eq!(
            a.templates().map(|(key, _)| key).collect::<Vec<_>>(),
            ["command", "resume", "resume_fallback", "resume_pick"]
        );
        let p = &s.profiles["p"];
        assert!(s.profiles["m"].monitor);
        assert_eq!(p.watch[0].until.as_deref(), Some("ok"));
        assert_eq!(p.watch.len(), 2);
        assert_eq!(p.watch[0].state, Some(WatchState::NeedsAuth));
        assert_eq!(p.watch[1].status(), crate::sessions::status::Status::NeedsInput);
        assert_eq!(s.profiles["s"].shell.as_deref(), Some(&["nu".to_string()][..]));
    }

    #[test]
    fn kinds() {
        let s = ok(r#"{ "profiles": {
            "t": {}, "ts": { "shell": "fish" }, "a": { "command": "x", "agent": true },
            "c": { "command": "x" }, "p": { "program": "x" } } }"#);
        let kind = |name: &str| s.profiles[name].kind();
        assert_eq!(kind("t"), ProfileKind::Terminal);
        assert_eq!(kind("ts"), ProfileKind::Terminal);
        assert_eq!(kind("a"), ProfileKind::Agent);
        assert_eq!(kind("c"), ProfileKind::Program);
        assert_eq!(kind("p"), ProfileKind::Program);
    }

    #[test]
    fn syntax_errors_have_line_and_column() {
        let e = err("{\n  \"version\": 1\n  \"profiles\": {}\n}");
        assert_eq!(e.position, Some(Position { line: 3, column: 3 }));
        assert_eq!(e.message, "expected `,` or `}`");
        assert_eq!(e.to_string(), "settings.jsonc:3:3: expected `,` or `}`");
    }

    #[test]
    fn unknown_keys_are_rejected_with_their_line() {
        let e = err("{\n  \"version\": 1,\n  \"bogus\": 1\n}");
        assert_eq!(line(&e), 3);
        assert!(e.message.contains("unknown field `bogus`"), "{e}");

        let e = err("{\n  \"profiles\": {\n    \"t\": { \"comand\": \"x\" }\n  }\n}");
        assert_eq!(line(&e), 3);
        assert!(e.message.contains("unknown field `comand`"), "{e}");

        let e = err("{\n  \"terminal\": { \"shell_integration\": true }\n}");
        assert_eq!(line(&e), 2);
    }

    #[test]
    fn discovery_has_defaults_and_rejects_unknown_keys() {
        let d = ok("{}").discovery;
        assert_eq!((d.max_depth, d.dir_budget), (6, 20_000));
        assert!(d.exclude.is_empty());

        let d = ok(r#"{ "discovery": { "max_depth": 2, "exclude": ["~/big", "/abs/x"], "dir_budget": 50 } }"#).discovery;
        assert_eq!((d.max_depth, d.dir_budget), (2, 50));
        assert_eq!(d.exclude, [PathBuf::from("/home/u/big"), PathBuf::from("/abs/x")]);
        // A key left out keeps its default.
        assert_eq!(ok(r#"{ "discovery": { "max_depth": 3 } }"#).discovery.dir_budget, 20_000);

        let e = err("{\n  \"discovery\": {\n    \"depth\": 3\n  }\n}");
        assert_eq!(line(&e), 3);
        assert!(e.message.contains("unknown field `depth`"), "{e}");
    }

    #[test]
    fn discovery_exclude_takes_absolute_or_home_paths() {
        let e = err("{\n  \"discovery\": {\n    \"exclude\": [\"/ok\", \"src/big\"]\n  }\n}");
        assert_eq!(line(&e), 3);
        assert!(e.message.contains("\"src/big\""), "{e}");
        err(r#"{ "discovery": { "exclude": ["$WORK/x"] } }"#);
    }

    #[test]
    fn command_with_program_is_rejected() {
        let e = err(
            "{ \"profiles\": {\n  \"ok\": {},\n  \"both\": {\n    \"command\": \"a\",\n    \"program\": \"b\"\n  }\n} }",
        );
        assert_eq!(line(&e), 5);
        assert!(e.message.contains("\"both\""), "{e}");
        assert!(e.message.contains("`command` and `program`"), "{e}");
    }

    #[test]
    fn shell_with_program_is_rejected() {
        let e = err("{ \"profiles\": {\n  \"x\": { \"program\": \"b\",\n    \"shell\": \"fish\" }\n} }");
        assert_eq!(line(&e), 3);
        assert!(e.message.contains("`shell`"), "{e}");
    }

    #[test]
    fn monitor_with_program_is_rejected() {
        let e = err("{ \"profiles\": {\n  \"t\": { \"program\": \"tail\",\n    \"monitor\": true }\n} }");
        assert_eq!(line(&e), 3);
        assert!(e.message.contains("`monitor`") && e.message.contains("\"t\""), "{e}");
        // On a shell, with or without a command, it is fine.
        ok(r#"{ "profiles": { "a": { "monitor": true }, "b": { "command": "make", "monitor": true } } }"#);
    }

    #[test]
    fn a_watch_rules_state_must_be_a_needs_status() {
        for state in ["needs-permission", "needs-input", "needs-auth"] {
            ok(&format!(r#"{{ "profiles": {{ "a": {{ "watch": [{{ "pattern": "x", "state": "{state}" }}] }} }} }}"#));
        }
        for bad in ["done", "idle", "needs_input", ""] {
            let e = err(&format!("{{ \"profiles\": {{ \"a\": {{ \"watch\": [\n{{ \"pattern\": \"x\",\n \"state\": \"{bad}\" }}] }} }} }}"));
            assert_eq!(line(&e), 3, "{bad}: {e}");
            assert!(e.message.contains("unknown variant"), "{e}");
        }
    }

    #[test]
    fn restore_must_be_resume_ask_or_shell() {
        for value in ["resume", "ask", "shell"] {
            ok(&format!(r#"{{ "profiles": {{ "a": {{ "command": "x", "agent": true, "restore": "{value}" }} }} }}"#));
        }
        let e = err("{ \"profiles\": {\n  \"a\": {\n    \"restore\": \"later\"\n  }\n} }");
        assert_eq!(line(&e), 3);
        assert!(e.message.contains("unknown variant `later`"), "{e}");
    }

    #[test]
    fn area_must_be_known() {
        let e = err("{ \"profiles\": {\n  \"a\": { \"area\": \"top\" }\n} }");
        assert_eq!(line(&e), 2);
    }

    #[test]
    fn empty_shell_is_rejected() {
        let e = err("{ \"profiles\": {\n  \"a\": { \"shell\": [] }\n} }");
        assert_eq!(line(&e), 2);
    }

    #[test]
    fn null_shell_is_unset() {
        let s = ok(r#"{ "profiles": { "a": { "shell": null, "command": null } } }"#);
        assert_eq!(s.profiles["a"], Default::default());
    }

    #[test]
    fn columns_count_characters() {
        // Serde's error and a scanner-placed error, each after an accented
        // character on the same line: both count it as one column.
        for text in [
            "{ \"profiles\": { \"é\": { \"command\": 5 } } }",
            "{ \"profiles\": { \"é\": { \"command\": \"{x}\" } } }",
        ] {
            let plain = err(&text.replace('é', "e"));
            assert_eq!(err(text).position, plain.position, "{text}");
        }
    }

    #[test]
    fn unknown_placeholders_are_rejected_in_every_template() {
        for key in ["command", "resume", "resume_fallback", "resume_pick"] {
            let text = format!(
                "{{ \"profiles\": {{\n  \"a\": {{\n    \"agent\": true,\n    \"{key}\": \"go {{agent_session}} {{sesion}}\"\n  }}\n}} }}"
            );
            let e = err(&text);
            assert_eq!(line(&e), 4, "{key}: {e}");
            assert!(e.message.contains("{sesion}"), "{e}");
            assert!(e.message.contains(&format!("`{key}`")), "{e}");
        }
        // Shell syntax that only looks like a placeholder is fine.
        ok(r#"{ "profiles": { "a": { "command": "echo ${HOME} {cwd} {session} | awk '{print $1}'" } } }"#);
    }

    #[test]
    fn default_profile_must_exist() {
        ok(r#"{ "default_profile": "t", "profiles": { "t": {} } }"#);
        let e = err("{\n  \"profiles\": { \"t\": {} },\n  \"default_profile\": \"nope\"\n}");
        assert_eq!(line(&e), 3);
        assert!(e.message.contains("\"nope\""), "{e}");
    }

    #[test]
    fn paths_are_expanded() {
        let s = ok(r#"{
            "folders": ["~/src", "${WORK}/repos", "$UNSET/x", "/abs"],
            "profiles": {
                "p": { "program": "~/bin/tunnel.sh", "icon": "~/icons/t.svg", "command": null },
                "s": { "shell": ["$HOME/bin/fish", "-l", "~"], "command": "ls ~ $HOME", "icon": "terminal" },
            }
        }"#);
        let folders: Vec<PathBuf> = ["/home/u/src", "/work/repos", "$UNSET/x", "/abs"].map(PathBuf::from).to_vec();
        assert_eq!(s.folders, folders);
        assert_eq!(s.profiles["p"].program.as_deref(), Some("/home/u/bin/tunnel.sh"));
        assert_eq!(s.profiles["p"].icon.as_deref(), Some("/home/u/icons/t.svg"));
        assert_eq!(
            s.profiles["s"].shell.as_deref(),
            Some(&["/home/u/bin/fish".to_string(), "-l".into(), "/home/u".into()][..])
        );
        // The shell expands a command itself.
        assert_eq!(s.profiles["s"].command.as_deref(), Some("ls ~ $HOME"));
        assert_eq!(s.profiles["s"].icon.as_deref(), Some("terminal"));
    }

    #[test]
    fn expansion_rules() {
        let cases = [
            ("~", "/home/u"),
            ("~/a", "/home/u/a"),
            ("~other/a", "~other/a"),
            ("a/~/b", "a/~/b"),
            ("$HOME", "/home/u"),
            ("${WORK}x", "/workx"),
            ("$WORKx", "$WORKx"),
            ("$A_B/c", "ab/c"),
            ("a$", "a$"),
            ("${WORK", "${WORK"),
            ("$UNSET and ${UNSET}", "$UNSET and ${UNSET}"),
            ("$1", "$1"),
        ];
        for (input, want) in cases {
            assert_eq!(expand(input, &vars), want, "{input}");
        }
    }

    #[test]
    fn placeholder_names_in_order() {
        assert_eq!(placeholders("a {cwd} b {agent_session}{session}"), ["cwd", "agent_session", "session"]);
        assert_eq!(placeholders("${HOME} {print $1} {} {a-b} {x"), Vec::<&str>::new());
        assert_eq!(placeholders("{{cwd}}"), ["cwd"]);
    }

    #[test]
    fn locate_skips_comments_strings_and_other_objects() {
        let text = r#"{
  // "profiles": { "a": { "command": 1 } }
  "default_profile": "a", "x": { "profiles": "{" },
  "profiles": {
    "b": { "command": "}" },
    "a": {
      /* "command" */ "command": "x"
    }
  }
}"#;
        assert_eq!(locate(text, &["profiles", "a", "command"]), Some(Position { line: 7, column: 23 }));
        assert_eq!(locate(text, &["default_profile"]), Some(Position { line: 3, column: 3 }));
        // A missing key points at the deepest part that exists.
        assert_eq!(locate(text, &["profiles", "a", "program"]), Some(Position { line: 6, column: 5 }));
    }

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scryne-config-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        _ = std::fs::remove_file(&file);
        file
    }

    #[test]
    fn startup_failure_runs_with_no_profiles_and_reports_once() {
        let file = temp_file("missing.jsonc");
        let mut config = Config::load(file.clone());
        assert!(config.settings().profiles.is_empty());
        let e = config.take_error().expect("an error");
        assert_eq!(e.file, file);
        assert!(config.take_error().is_none());
    }

    #[test]
    fn failed_reload_keeps_the_last_good_settings() {
        let file = temp_file("reload.jsonc");
        std::fs::write(&file, r#"{ "profiles": { "one": {} } }"#).unwrap();
        let mut config = Config::load(file.clone());
        assert!(config.take_error().is_none());
        assert_eq!(config.settings().profiles.keys().collect::<Vec<_>>(), ["one"]);

        std::fs::write(&file, "{ \"profiles\": { \"two\": {\n\"bad\": 1 } } }").unwrap();
        let e = config.reload().expect_err("a bad file");
        assert_eq!(e.position.map(|p| p.line), Some(2));
        assert_eq!(config.settings().profiles.keys().collect::<Vec<_>>(), ["one"]);
        // A reload's error goes to its caller, not to the startup slot.
        assert!(config.take_error().is_none());

        std::fs::write(&file, r#"{ "profiles": { "two": {}, "three": {} } }"#).unwrap();
        config.reload().unwrap();
        assert_eq!(config.settings().profiles.keys().collect::<Vec<_>>(), ["two", "three"]);
        std::fs::remove_file(&file).unwrap();
    }
}
