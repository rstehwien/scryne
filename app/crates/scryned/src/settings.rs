//! The daemon settings file, `settings.toml`: TOML whose keys and values
//! are the settings JSON objects `daemon.settings` reports. A refusal names
//! the line and column of the key it concerns, or of the parser's error.

use std::fmt::Write as _;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use scryne_protocol::limits::Limits;
use scryne_protocol::methods::SettingsError;
use scryne_protocol::rows::{NAME_BYTES, ProfileValue};
use scryne_protocol::types::{Count, Id, Object};
use serde_json::{Number, Value, json};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

/// One listen address, optionally with its own certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub address: String,
    pub certificate: Option<(PathBuf, PathBuf)>,
}

/// `profileDetection`: whether the daemon lists the catalog's agents and
/// shells it finds, and the IDs it leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detection {
    pub enabled: bool,
    pub exclude: Vec<Id>,
}

impl Default for Detection {
    fn default() -> Self {
        Self { enabled: true, exclude: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub listeners: Vec<Listener>,
    pub allowed_origins: Vec<String>,
    pub limits: Limits,
    /// Launch profiles in the file's order.
    pub profiles: Vec<(Id, ProfileValue)>,
    pub detection: Detection,
    /// Variables applied to the captured login environment, in order.
    pub env: Vec<(String, String)>,
    /// Variables removed from it.
    pub scrub_env: Vec<String>,
    /// `git.path`: the Git program to run, ahead of any on a `PATH`.
    pub git: Option<PathBuf>,
    /// The whole file as JSON, for the services that read their own keys.
    pub raw: Object,
}

impl Default for Settings {
    fn default() -> Self {
        Self::parse("").expect("empty settings parse")
    }
}

const KEYS: &[&str] =
    &["listeners", "allowedOrigins", "limits", "discovery", "profiles", "profileDetection", "env", "scrubEnv", "git"];

impl Settings {
    /// Reads `path`; a missing file is the defaults. A refused file's error
    /// reads `path:line:column: message`.
    pub fn load(path: &Path) -> io::Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => Self::parse_bytes(&bytes).map_err(|error| {
                let SettingsError { message, line, column } = error;
                io::Error::new(io::ErrorKind::InvalidData, format!("{}:{line}:{column}: {message}", path.display()))
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Parses and validates a settings file's bytes: text that is not
    /// UTF-8 is refused where its first invalid byte is.
    pub fn parse_bytes(bytes: &[u8]) -> Result<Self, SettingsError> {
        match std::str::from_utf8(bytes) {
            Ok(text) => Self::parse(text),
            Err(error) => {
                let valid = std::str::from_utf8(&bytes[..error.valid_up_to()]).expect("the prefix is valid");
                Err(placed(valid, valid.len(), "the file is not UTF-8 text"))
            }
        }
    }

    /// Parses and validates settings text. A parse error is placed where
    /// the parser stopped; a refused value at its key.
    pub fn parse(text: &str) -> Result<Self, SettingsError> {
        let document = DeTable::parse(text)
            .map_err(|error| placed(text, error.span().map_or(0, |span| span.start), error.message()))?;
        let raw = table_json(document.get_ref()).map_err(|(span, message)| placed(text, span.start, &message))?;
        Self::validate(raw)
            .map_err(|refused| placed(text, span_of(document.get_ref(), &refused.at).start, &refused.message))
    }

    fn validate(raw: Object) -> Result<Self, Refused> {
        if let Some(key) = raw.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return Err(Refused::new(format!("unknown setting {key:?}")).under(key.as_str()));
        }
        let listeners = match raw.get("listeners") {
            None => vec![Listener { address: "127.0.0.1:0".into(), certificate: None }],
            Some(Value::Array(items)) if !items.is_empty() => items
                .iter()
                .enumerate()
                .map(|(n, item)| listener(item).map_err(|refused| refused.under(n).under("listeners")))
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(Refused::new("listeners must be a nonempty array").under("listeners")),
        };
        let allowed_origins = match raw.get("allowedOrigins") {
            None => Vec::new(),
            Some(Value::Array(items)) => items
                .iter()
                .enumerate()
                .map(|(n, item)| origin(item).map_err(|message| Refused::new(message).under(n).under("allowedOrigins")))
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(Refused::new("allowedOrigins must be an array").under("allowedOrigins")),
        };
        let limits = match raw.get("limits") {
            None => Limits::default(),
            Some(Value::Object(overrides)) => Limits::with_overrides(overrides).map_err(|message| {
                Refused::at_culprit(message, overrides, |one| Limits::with_overrides(one).is_err()).under("limits")
            })?,
            Some(_) => return Err(Refused::new("limits must be a table").under("limits")),
        };
        if let Err(message) = crate::git::Discovery::parse(raw.get("discovery"), &limits) {
            let refused = match raw.get("discovery") {
                Some(Value::Object(fields)) => Refused::at_culprit(message, fields, |one| {
                    crate::git::Discovery::parse(Some(&Value::Object(one.clone())), &limits).is_err()
                }),
                _ => Refused::new(message),
            };
            return Err(refused.under("discovery"));
        }
        let profiles = match raw.get("profiles") {
            None => Vec::new(),
            Some(Value::Object(entries)) => entries
                .iter()
                .map(|(id, value)| {
                    let refused = |refused: Refused| refused.under(id.as_str()).under("profiles");
                    let checked = Id::new(id.as_str())
                        .map_err(|_| refused(Refused::new(format!("profile ID {id:?} is not an Id"))))?;
                    let value = profile(value).map_err(|error| {
                        refused(Refused { message: format!("profile {id}: {}", error.message), ..error })
                    })?;
                    Ok((checked, value))
                })
                .collect::<Result<_, Refused>>()?,
            Some(_) => return Err(Refused::new("profiles must be a table").under("profiles")),
        };
        let detection = match raw.get("profileDetection") {
            None => Detection::default(),
            Some(value) => detection(value).map_err(|refused| refused.under("profileDetection"))?,
        };
        let env = match raw.get("env") {
            None => Vec::new(),
            Some(Value::Object(entries)) => entries
                .iter()
                .map(|(name, value)| match value {
                    Value::String(value) if variable(name) && !value.contains('\0') => {
                        Ok((name.clone(), value.clone()))
                    }
                    _ => Err(Refused::new(format!("env {name:?} must name a variable with a string value"))
                        .under(name.as_str())
                        .under("env")),
                })
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(Refused::new("env must be a table").under("env")),
        };
        let scrub_env = match raw.get("scrubEnv") {
            None => vec!["CLAUDECODE".to_string()],
            Some(Value::Array(names)) => names
                .iter()
                .enumerate()
                .map(|(n, name)| match name {
                    Value::String(name) if variable(name) => Ok(name.clone()),
                    _ => Err(Refused::new(format!("scrubEnv entry {name} is not a variable name"))
                        .under(n)
                        .under("scrubEnv")),
                })
                .collect::<Result<_, _>>()?,
            Some(_) => return Err(Refused::new("scrubEnv must be an array").under("scrubEnv")),
        };
        let git = match raw.get("git") {
            None => None,
            Some(value) => git(value).map_err(|refused| refused.under("git"))?,
        };
        Ok(Self { listeners, allowed_origins, limits, profiles, detection, env, scrub_env, git, raw })
    }
}

/// What `daemon.settingsFile` gives for a missing file: every key, each
/// commented out, so the file as given means the defaults.
pub const EXAMPLE: &str = r##"# The settings of this workspace's daemon, scryned. Every key is optional:
# remove the "# " before a line to use it. A saved change applies at once,
# except listeners, allowedOrigins and limits, which wait for the next start.

# Browser origins that may connect, each exactly scheme://host[:port].
# allowedOrigins = ["https://desk.example.ts.net:8443"]

# Variables removed from the environment sessions start with.
# scrubEnv = ["CLAUDECODE"]

# Where the daemon listens; the first loopback address is the local one.
# [[listeners]]
# address = "127.0.0.1:0"

# A listener with its own certificate and key, as tailscale cert writes them.
# [[listeners]]
# address = "100.64.0.7:7701"
# certificateFile = "/home/me/tls/desk.crt"
# keyFile = "/home/me/tls/desk.key"

# Resource limits; each one left out keeps its default.
# [limits]
# sessions = 64

# How deep and how long the daemon looks for Git repositories in a root.
# [discovery]
# depth = 3
# excludes = ["node_modules"]

# The agents and shells of the daemon's catalog found on the login PATH are
# listed as detected profiles. A profile below with one's ID replaces it.
# [profileDetection]
# enabled = true
# exclude = ["goose"]

# A launch profile, which New agent or New shell lists.
# [profiles.claude]
# name = "Claude"
# kind = "agent"
# command = "claude"
# agent = true
# restore = "resume"
# resumeLatest = "claude --continue"

# A watch rule: output that matches marks the session as needing input.
# [[profiles.claude.watch]]
# pattern = "Do you want to proceed\\?"
# status = "needsInput"

# Variables set in the environment sessions start with.
# [env]
# EDITOR = "vi"

# The Git program to run; without it, git on the login PATH, then on the
# daemon's own PATH.
# [git]
# path = "/usr/local/bin/git"
"##;

/// A step from a table to one of its keys, or from an array to an item.
#[derive(Clone, Debug)]
enum Step {
    Key(String),
    Item(usize),
}

impl From<&str> for Step {
    fn from(key: &str) -> Self {
        Self::Key(key.to_string())
    }
}

impl From<usize> for Step {
    fn from(n: usize) -> Self {
        Self::Item(n)
    }
}

/// A refused value: why, and the steps from the file's top to its key.
#[derive(Debug)]
struct Refused {
    at: Vec<Step>,
    message: String,
}

impl Refused {
    fn new(message: impl Into<String>) -> Self {
        Self { at: Vec::new(), message: message.into() }
    }

    /// The same refusal seen from one level out, where it is under `step`.
    fn under(mut self, step: impl Into<Step>) -> Self {
        self.at.insert(0, step.into());
        self
    }

    /// `message` about `fields` as a whole, placed at the first field that
    /// `fails` alone; at the table when none does.
    fn at_culprit(message: String, fields: &Object, fails: impl Fn(&Object) -> bool) -> Self {
        let culprit =
            fields.iter().find(|(key, value)| fails(&Object::from_iter([((*key).clone(), (*value).clone())])));
        match culprit {
            Some((key, _)) => Self::new(message).under(key.as_str()),
            None => Self::new(message),
        }
    }
}

/// A [`SettingsError`] at byte `offset` of `text`.
fn placed(text: &str, offset: usize, message: &str) -> SettingsError {
    let before = text.get(..offset.min(text.len())).unwrap_or(text);
    let line_start = before.rfind('\n').map_or(0, |n| n + 1);
    // A file over four billion lines or characters wide saturates.
    let count = |n: usize| Count::try_from(n).unwrap_or(Count::MAX);
    SettingsError {
        message: message.to_string(),
        line: count(before.matches('\n').count() + 1),
        column: count(before[line_start..].chars().count() + 1),
    }
}

/// The span of the key, or array item, that `at` leads to: as deep as the
/// file goes, and the file's start for an empty path.
fn span_of(table: &DeTable<'_>, at: &[Step]) -> Range<usize> {
    let mut span = 0..0;
    let mut here: Option<&DeValue<'_>> = None;
    for step in at {
        let next = match (here, step) {
            (None, Step::Key(key)) => entry(table, key),
            (Some(DeValue::Table(table)), Step::Key(key)) => entry(table, key),
            (Some(DeValue::Array(items)), Step::Item(n)) => items.get(*n).map(|item| (item.span(), item.get_ref())),
            _ => None,
        };
        let Some((found, value)) = next else { break };
        span = found;
        here = Some(value);
    }
    span
}

/// `key`'s own span in `table`, and its value.
fn entry<'a, 'i>(table: &'a DeTable<'i>, key: &str) -> Option<(Range<usize>, &'a DeValue<'i>)> {
    table.iter().find(|(name, _)| name.get_ref() == key).map(|(name, value)| (name.span(), value.get_ref()))
}

/// A TOML table as a JSON object, its keys in the file's order.
fn table_json(table: &DeTable<'_>) -> Result<Object, (Range<usize>, String)> {
    let mut entries: Vec<_> = table.iter().collect();
    entries.sort_by_key(|(key, _)| key.span().start);
    entries.into_iter().map(|(key, value)| Ok((key.get_ref().to_string(), value_json(value)?))).collect()
}

fn value_json(value: &Spanned<DeValue<'_>>) -> Result<Value, (Range<usize>, String)> {
    let refused = |message: &str| (value.span(), message.to_string());
    Ok(match value.get_ref() {
        DeValue::String(text) => Value::String(text.to_string()),
        DeValue::Integer(integer) => i64::from_str_radix(integer.as_str(), integer.radix())
            .map(Value::from)
            .map_err(|_| refused("an integer out of range"))?,
        DeValue::Float(float) => float
            .as_str()
            .parse()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number)
            .ok_or_else(|| refused("settings take finite numbers"))?,
        DeValue::Boolean(flag) => Value::Bool(*flag),
        DeValue::Datetime(_) => return Err(refused("settings take no dates or times")),
        DeValue::Array(items) => Value::Array(items.iter().map(value_json).collect::<Result<_, _>>()?),
        DeValue::Table(table) => Value::Object(table_json(table)?),
    })
}

/// Settings, given as their JSON object, as the text of a `settings.toml`:
/// a null is left out, as an absent key, and a table follows its table's
/// other keys. Tests and tools that write a settings file use it.
///
/// # Panics
///
/// If `settings` is not an object, or an array holds a null.
pub fn to_toml(settings: &Value) -> String {
    let Value::Object(top) = settings else { panic!("settings are an object") };
    let mut text = String::new();
    write_table(&mut text, &[], top);
    text
}

fn write_table(text: &mut String, path: &[String], table: &Object) {
    let nested = |value: &Value| match value {
        Value::Object(fields) => !fields.is_empty(),
        Value::Array(items) => !items.is_empty() && items.iter().all(Value::is_object),
        _ => false,
    };
    for (key, value) in table.iter().filter(|(_, value)| !value.is_null() && !nested(value)) {
        writeln!(text, "{} = {}", toml_key(key), inline(value)).expect("a String takes any text");
    }
    for (key, value) in table.iter().filter(|(_, value)| nested(value)) {
        // A table that holds only tables needs no header of its own.
        let only_tables = |fields: &Object| fields.values().all(|value| nested(value) || value.is_null());
        let mut inner = path.to_vec();
        inner.push(toml_key(key));
        let header = inner.join(".");
        match value {
            Value::Object(fields) => {
                if !only_tables(fields) {
                    write!(text, "\n[{header}]\n").expect("a String takes any text");
                }
                write_table(text, &inner, fields);
            }
            Value::Array(items) => {
                for item in items.iter().filter_map(Value::as_object) {
                    write!(text, "\n[[{header}]]\n").expect("a String takes any text");
                    write_table(text, &inner, item);
                }
            }
            _ => unreachable!("only tables and arrays of tables nest"),
        }
    }
}

/// A bare key where TOML allows one, else a quoted key.
fn toml_key(key: &str) -> String {
    if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        key.to_string()
    } else {
        Value::String(key.to_string()).to_string()
    }
}

/// A value on one line. A JSON string's escapes are all TOML's too.
fn inline(value: &Value) -> String {
    match value {
        Value::Null => panic!("TOML has no null to write in an array"),
        Value::Bool(_) | Value::Number(_) | Value::String(_) => value.to_string(),
        Value::Array(items) => format!("[{}]", items.iter().map(inline).collect::<Vec<_>>().join(", ")),
        Value::Object(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(key, value)| format!("{} = {}", toml_key(key), inline(value)))
                .collect();
            if fields.is_empty() { "{}".into() } else { format!("{{ {} }}", fields.join(", ")) }
        }
    }
}

fn variable(name: &str) -> bool {
    !name.is_empty() && !name.contains(['=', '\0'])
}

/// `profileDetection`: `enabled` and `exclude`, each optional.
fn detection(value: &Value) -> Result<Detection, Refused> {
    let Value::Object(fields) = value else { return Err(Refused::new("profileDetection must be a table")) };
    if let Some(key) = fields.keys().find(|key| !["enabled", "exclude"].contains(&key.as_str())) {
        return Err(Refused::new(format!("unknown profileDetection field {key:?}")).under(key.as_str()));
    }
    let enabled = match fields.get("enabled") {
        None => true,
        Some(Value::Bool(enabled)) => *enabled,
        Some(_) => return Err(Refused::new("profileDetection enabled must be true or false").under("enabled")),
    };
    let exclude = match fields.get("exclude") {
        None => Vec::new(),
        Some(Value::Array(ids)) => ids
            .iter()
            .enumerate()
            .map(|(n, id)| {
                id.as_str().and_then(|id| Id::new(id).ok()).ok_or_else(|| {
                    Refused::new(format!("profileDetection exclude entry {id} is not a profile ID"))
                        .under(n)
                        .under("exclude")
                })
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(Refused::new("profileDetection exclude must be an array").under("exclude")),
    };
    Ok(Detection { enabled, exclude })
}

/// `git`: `path`, an absolute path to an executable file, optional.
fn git(value: &Value) -> Result<Option<PathBuf>, Refused> {
    let Value::Object(fields) = value else { return Err(Refused::new("git must be a table")) };
    if let Some(key) = fields.keys().find(|key| key.as_str() != "path") {
        return Err(Refused::new(format!("unknown git field {key:?}")).under(key.as_str()));
    }
    match fields.get("path") {
        None => Ok(None),
        Some(Value::String(text)) => {
            let path = PathBuf::from(text);
            if path.is_absolute() && crate::detect::runnable(&path) {
                Ok(Some(path))
            } else {
                Err(Refused::new(format!("git path {text:?} is not an executable file")).under("path"))
            }
        }
        Some(_) => Err(Refused::new("git path must be a string").under("path")),
    }
}

/// The settings error of a `settings.jsonc` left beside a missing
/// `settings.toml`: the daemon reads no other format, so its profiles would
/// otherwise vanish without a word.
pub fn leftover(path: &Path) -> Option<SettingsError> {
    let old = path.with_file_name("settings.jsonc");
    (!path.exists() && old.is_file()).then(|| SettingsError {
        message: format!("{} is no longer read; move its settings to settings.toml", old.display()),
        line: 1,
        column: 1,
    })
}

/// A profile entry: the row value, with the fields it leaves out taking
/// their defaults. A refusal serde gives has no key and is placed at the
/// profile's own. `origin` and `path` are the daemon's to set.
fn profile(value: &Value) -> Result<ProfileValue, Refused> {
    let Value::Object(fields) = value else { return Err(Refused::new("a profile is a table")) };
    if let Some(key) = fields.keys().find(|key| ["origin", "path"].contains(&key.as_str())) {
        return Err(Refused::new(format!("unknown field `{key}`; the daemon sets it")).under(key.as_str()));
    }
    let mut filled = fields.clone();
    for key in ["command", "program", "shell", "resume", "resumeFallback", "resumePick", "resumeLatest"] {
        filled.entry(key).or_insert(Value::Null);
    }
    for key in ["icon", "label", "color", "area"] {
        filled.entry(key).or_insert(Value::Null);
    }
    for key in ["agent", "monitor", "shiftEnter"] {
        filled.entry(key).or_insert(Value::Bool(false));
    }
    filled.entry("restore").or_insert(json!("ask"));
    filled.insert("origin".into(), json!("settings"));
    filled.insert("path".into(), Value::Null);
    let watch = filled.entry("watch").or_insert(json!([]));
    for rule in watch.as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        for key in ["label", "until"] {
            rule.entry(key).or_insert(Value::Null);
        }
    }
    let profile: ProfileValue =
        serde_json::from_value(Value::Object(filled)).map_err(|error| Refused::new(error.to_string()))?;
    if profile.name.is_empty() || profile.name.len() > NAME_BYTES {
        return Err(Refused::new(format!("a name is 1 to {NAME_BYTES} bytes")).under("name"));
    }
    // Bounds, and every pattern compiles, as for `terminal.create`.
    crate::attention::compile(&profile.watch).map_err(|message| Refused::new(message).under("watch"))?;
    Ok(profile)
}

fn listener(value: &Value) -> Result<Listener, Refused> {
    let Value::Object(fields) = value else { return Err(Refused::new("a listener is a table")) };
    if let Some(key) = fields.keys().find(|key| !["address", "certificateFile", "keyFile"].contains(&key.as_str())) {
        return Err(Refused::new(format!("unknown listener field {key:?}")).under(key.as_str()));
    }
    let text = |key: &str| match fields.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(Refused::new(format!("listener {key} must be a string")).under(key)),
    };
    let address = text("address")?.ok_or_else(|| Refused::new("a listener needs an address"))?;
    let certificate = match (text("certificateFile")?, text("keyFile")?) {
        (Some(certificate), Some(key)) => Some((PathBuf::from(certificate), PathBuf::from(key))),
        (None, None) => None,
        (given, _) => {
            let needs = format!("listener {address} needs both certificateFile and keyFile, or neither");
            return Err(Refused::new(needs).under(if given.is_some() { "certificateFile" } else { "keyFile" }));
        }
    };
    Ok(Listener { address, certificate })
}

/// An exact `scheme://host[:port]` origin; `null` and wildcards are refused.
fn origin(value: &Value) -> Result<String, String> {
    let Value::String(origin) = value else { return Err("an origin is a string".into()) };
    let host = origin.strip_prefix("https://").or_else(|| origin.strip_prefix("http://"));
    match host {
        Some(host) if !host.is_empty() && !host.contains(['/', '*', '?', '#']) => Ok(origin.clone()),
        _ => Err(format!("origin {origin:?} is not an exact scheme://host[:port]")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where `text` is refused, as (line, column).
    fn refused_at(text: &str) -> (Count, Count, String) {
        let error = Settings::parse(text).expect_err(text);
        (error.line, error.column, error.message)
    }

    #[test]
    fn comments_listeners_origins_and_limits() {
        let text = r#"
            # the loopback listener and a private one
            allowedOrigins = ["https://desk.example:8443"] # browsers

            [[listeners]]
            address = "127.0.0.1:0"

            [[listeners]]
            address = "100.1.2.3:7701"
            certificateFile = '/c//x.crt'
            keyFile = "/k.key"

            [limits]
            sessions = 64
        "#;
        let settings = Settings::parse(text).unwrap();
        assert_eq!(settings.listeners.len(), 2);
        assert_eq!(settings.listeners[1].certificate, Some(("/c//x.crt".into(), "/k.key".into())));
        assert_eq!(settings.limits.sessions, 64);
        assert_eq!(settings.allowed_origins, ["https://desk.example:8443"]);
        let inline = Settings::parse("listeners = [{ address = \"127.0.0.1:0\" }]\nlimits.sessions = 1_024\n").unwrap();
        assert_eq!(inline.listeners.len(), 1);
        assert_eq!(inline.limits.sessions, 1024);
    }

    #[test]
    fn defaults_and_refusals() {
        let settings = Settings::default();
        assert_eq!(settings.listeners[0].address, "127.0.0.1:0");
        assert!(settings.profiles.is_empty(), "the defaults define no profiles");
        assert_eq!(settings.detection, Detection { enabled: true, exclude: Vec::new() });
        assert_eq!(settings.scrub_env, ["CLAUDECODE"]);
        let custom = Settings::parse(
            r#"scrubEnv = []

               [profiles.zsh]
               name = "Zsh"
               kind = "shell"
               shell = "/bin/zsh"

               [profiles.claude]
               name = "Claude"
               kind = "agent"
               command = "claude"
               agent = true

               [profiles.aider]
               name = "Aider"
               kind = "agent"
               command = "aider"

               [env]
               EDITOR = "vi"
               ABC = "first"
            "#,
        )
        .unwrap();
        let ids: Vec<&str> = custom.profiles.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["zsh", "claude", "aider"], "the file's order");
        assert_eq!(custom.profiles[1].1.command.as_deref(), Some("claude"));
        assert_eq!(custom.profiles[0].1.command, None, "an absent field is null");
        assert_eq!(
            custom.env,
            [("EDITOR".to_string(), "vi".to_string()), ("ABC".to_string(), "first".to_string())],
            "the file's order"
        );
        assert_eq!(custom.scrub_env, Vec::<String>::new());
        let raw: Vec<&str> = custom.raw.keys().map(String::as_str).collect();
        assert_eq!(raw, ["scrubEnv", "profiles", "env"]);
    }

    /// Each refusal names the line and column of the key it concerns.
    #[test]
    fn every_refusal_names_its_keys_line_and_column() {
        for (text, line, column, says) in [
            ("listners = []", 1, 1, "unknown setting \"listners\""),
            ("listeners = []", 1, 1, "listeners must be a nonempty array"),
            ("\nallowedOrigins = [\"https://a.example\", \"null\"]", 2, 40, "is not an exact"),
            ("allowedOrigins = [\"https://*.example\"]", 1, 19, "is not an exact"),
            ("[[listeners]]\naddress = \"x\"\nkeyFile = \"k\"", 3, 1, "needs both certificateFile and keyFile"),
            ("[[listeners]]\naddress = \"x\"\nport = 1", 3, 1, "unknown listener field \"port\""),
            ("[[listeners]]\naddress = 7", 2, 1, "listener address must be a string"),
            ("[limits]\nsessions = 8\noperationRetentionMs = 1", 3, 1, "operationRetentionMs"),
            ("[limits]\nnope = 1", 2, 1, "nope is not a limit"),
            ("limits = 3", 1, 1, "limits must be a table"),
            ("[discovery]\ndepth = 2\nexcludes = 3", 3, 1, "discovery.excludes must be an array"),
            ("[profiles.x]\nname = \"X\"", 1, 11, "profile x: missing field `kind`"),
            ("\n\n[profiles.x]\nname = \"X\"\nkind = \"shell\"\ncolour = \"red\"", 3, 11, "unknown field `colour`"),
            ("[profiles.x]\nname = \"\"\nkind = \"shell\"", 2, 1, "a name is 1 to"),
            ("[profiles.\"a b\"]\nname = \"X\"\nkind = \"shell\"", 1, 11, "is not an Id"),
            ("[env]\nOK = \"1\"\n\"A=B\" = \"c\"", 3, 1, "env \"A=B\" must name a variable"),
            ("[profiles.x]\nname = \"X\"\nkind = \"shell\"\npath = \"/bin/x\"", 4, 1, "unknown field `path`"),
            ("profileDetection = true", 1, 1, "profileDetection must be a table"),
            ("[profileDetection]\nenabled = 1", 2, 1, "enabled must be true or false"),
            ("[profileDetection]\nexclude = [\"a\", \"b c\"]", 2, 17, "\"b c\" is not a profile ID"),
            ("[profileDetection]\nskip = []", 2, 1, "unknown profileDetection field \"skip\""),
            ("scrubEnv = [\"X\", \"\"]", 1, 18, "scrubEnv entry \"\" is not a variable name"),
        ] {
            let (at_line, at_column, message) = refused_at(text);
            assert_eq!((at_line, at_column), (line, column), "{text:?}: {message}");
            assert!(message.contains(says), "{text:?}: {message}");
        }
    }

    #[test]
    fn profile_detection_is_on_by_default_and_can_exclude_or_turn_off() {
        let settings = Settings::parse("[profileDetection]\nexclude = [\"goose\", \"pi\"]\n").unwrap();
        let excluded: Vec<&str> = settings.detection.exclude.iter().map(Id::as_str).collect();
        assert_eq!((settings.detection.enabled, excluded), (true, vec!["goose", "pi"]));
        assert!(!Settings::parse("profileDetection.enabled = false\n").unwrap().detection.enabled);
        let shell = Settings::parse("[profiles.shell]\nname = \"Shell\"\nkind = \"shell\"\n").unwrap();
        let value = &shell.profiles[0].1;
        assert_eq!((value.origin, value.path.as_deref()), (scryne_protocol::rows::ProfileOrigin::Settings, None));
    }

    /// `git.path` names an executable file by its absolute path; anything
    /// else is refused at the key, with its line and column.
    #[test]
    fn git_path_must_name_an_executable_file() {
        let dir = std::env::temp_dir().join(format!("scryned-settings-git-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join(if cfg!(windows) { "git.exe" } else { "git" });
        std::fs::write(&program, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let quoted = |path: &Path| Value::String(path.display().to_string()).to_string();
        let given = Settings::parse(&format!("[git]\npath = {}\n", quoted(&program))).unwrap();
        assert_eq!(given.git.as_deref(), Some(program.as_path()));
        assert_eq!(Settings::default().git, None, "unset by default");
        let missing = dir.join("missing");
        let mut refusals = vec![
            (format!("\n[git]\npath = {}", quoted(&missing)), 3, 1, "is not an executable file".to_string()),
            (format!("[git]\npath = {}", quoted(&dir)), 2, 1, "is not an executable file".to_string()),
            ("[git]\npath = \"git\"".to_string(), 2, 1, "\"git\" is not an executable file".to_string()),
            ("[git]\npath = 1".to_string(), 2, 1, "git path must be a string".to_string()),
            ("[git]\nprogram = \"x\"".to_string(), 2, 1, "unknown git field \"program\"".to_string()),
            ("git = \"x\"".to_string(), 1, 1, "git must be a table".to_string()),
        ];
        // A file without an execute bit; Windows runs any file by its name.
        if cfg!(unix) {
            let plain = dir.join("plain");
            std::fs::write(&plain, "").unwrap();
            refusals.push((format!("[git]\npath = {}", quoted(&plain)), 2, 1, "is not an executable file".into()));
        }
        for (text, line, column, says) in refusals {
            let (at_line, at_column, message) = refused_at(&text);
            assert_eq!((at_line, at_column), (line, column), "{text:?}: {message}");
            assert!(message.contains(&says), "{text:?}: {message}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A `settings.jsonc` beside a missing `settings.toml` is named, never
    /// read; once `settings.toml` exists it no longer matters.
    #[test]
    fn a_leftover_settings_jsonc_is_named_and_never_read() {
        let dir = std::env::temp_dir().join(format!("scryned-settings-leftover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        assert_eq!(leftover(&path), None, "nothing is left over");
        let old = dir.join("settings.jsonc");
        std::fs::write(&old, "{\"profiles\": {}}").unwrap();
        let error = leftover(&path).expect("the old file is named");
        assert_eq!((error.line, error.column), (1, 1));
        let expected = format!("{} is no longer read; move its settings to settings.toml", old.display());
        assert_eq!(error.message, expected, "the old file named by its full path");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default(), "the defaults, the old file unread");
        std::fs::write(&path, "").unwrap();
        assert_eq!(leftover(&path), None, "settings.toml exists");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_parse_error_is_placed_where_the_parser_stopped() {
        let (line, column, message) = refused_at("[limits]\nsessions = 8\nsessions = 9\n");
        assert_eq!((line, column), (3, 1), "{message}");
        let (line, column, _) = refused_at("{ not toml");
        assert_eq!((line, column), (1, 1));
        let (line, column, _) = refused_at("env.A = \"é\" x");
        assert_eq!((line, column), (1, 13), "columns count characters");
        let (line, _, message) = refused_at("\nwhen = 1979-05-27");
        assert_eq!(line, 2);
        assert!(message.contains("no dates"), "{message}");
    }

    #[test]
    fn a_file_refused_at_start_names_its_path_line_and_column() {
        let dir = std::env::temp_dir().join(format!("scryned-settings-load-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default(), "a missing file is the defaults");
        std::fs::write(&path, "[limits]\nsessions = 0\n").unwrap();
        let error = Settings::load(&path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let expected = format!("{}:2:1: limit sessions must be positive", path.display());
        assert_eq!(error.to_string(), expected);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The example of a missing file means the defaults as it is, and
    /// names every key once its settings lines are uncommented.
    #[test]
    fn the_example_is_the_defaults_and_names_every_key() {
        assert_eq!(Settings::parse(EXAMPLE).unwrap(), Settings::default());
        let setting =
            |line: &str| line.starts_with('[') || line.split_once(" = ").is_some_and(|(key, _)| !key.contains(' '));
        let uncommented: String = EXAMPLE
            .lines()
            .map(|line| match line.strip_prefix("# ") {
                Some(rest) if setting(rest) => rest,
                _ => line,
            })
            .fold(String::new(), |text, line| text + line + "\n");
        // `git.path` must name an executable file here: this test's own.
        let program = Value::String(std::env::current_exe().unwrap().display().to_string()).to_string();
        assert!(uncommented.contains("path = \"/usr/local/bin/git\""), "the example shows git.path");
        let uncommented = uncommented.replace("\"/usr/local/bin/git\"", &program);
        let settings = Settings::parse(&uncommented).unwrap_or_else(|error| panic!("{error}\n{uncommented}"));
        let keys: Vec<&str> = settings.raw.keys().map(String::as_str).collect();
        for key in KEYS {
            assert!(keys.contains(key), "the example shows {key}: {keys:?}");
        }
        assert_eq!(settings.profiles[0].1.watch.len(), 1);
    }

    #[test]
    fn text_that_is_not_utf8_is_refused_where_it_stops_being_text() {
        let error = Settings::parse_bytes(b"[limits]\nsessions = 8 # caf\xe9\n").unwrap_err();
        assert_eq!((error.line, error.column), (2, 19), "{error}");
        assert!(error.message.contains("UTF-8"), "{error}");
    }

    #[test]
    fn a_profile_watch_rule_that_does_not_compile_refuses_the_settings() {
        let rule = |pattern: &str| {
            format!(
                "[profiles.d]\nname = \"D\"\nkind = \"shell\"\n\n[[profiles.d.watch]]\npattern = '{pattern}'\nstatus = \"needsAuth\"\n"
            )
        };
        assert!(Settings::parse(&rule("[Pp]assword:")).is_ok());
        let error = Settings::parse(&rule("(unclosed")).err().unwrap();
        assert!(error.message.contains("watch pattern (unclosed does not compile"), "{error}");
        assert_eq!((error.line, error.column), (5, 14), "{error}");
    }

    /// Every settings example `docs/scryned-protocol.md` shows is TOML the
    /// daemon takes.
    #[test]
    fn every_settings_example_in_the_protocol_document_parses() {
        let doc = include_str!("../../../../docs/scryned-protocol.md");
        let mut examples = 0;
        let mut lines = doc.lines();
        while lines.by_ref().any(|line| line == "```toml") {
            let block: Vec<&str> = lines.by_ref().take_while(|line| *line != "```").collect();
            let text = block.join("\n");
            let settings = Settings::parse(&text).unwrap_or_else(|error| panic!("{error}\n{text}"));
            assert!(!settings.raw.is_empty(), "{text}");
            examples += 1;
        }
        assert!(examples > 0, "the document shows a settings example");
    }

    /// The test helper writes TOML that reads back as the same settings,
    /// nulls left out, profiles in order.
    #[test]
    fn settings_written_as_toml_read_back_the_same() {
        let settings = json!({
            "listeners": [{"address": "127.0.0.1:0"}, {"address": "127.0.0.1:7701", "certificateFile": "C:\\tls\\a.pem",
                "keyFile": "/k"}],
            "limits": {"sessions": 3},
            "profiles": {
                "zsh": {"name": "Zsh", "kind": "shell", "shell": null},
                "odd": {"name": "Odd \"one\"", "kind": "program", "program": ["/bin/sh", "-c", "echo\ttab"],
                    "watch": [{"label": null, "pattern": "[Pp]assword:", "status": "needsAuth", "until": null}]},
            },
            "env": {"EDITOR": "vi", "A B": "c"},
            "scrubEnv": [],
            "discovery": {},
        });
        let text = to_toml(&settings);
        let parsed = Settings::parse(&text).unwrap_or_else(|error| panic!("{error}\n{text}"));
        let ids: Vec<&str> = parsed.profiles.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["zsh", "odd"], "{text}");
        assert_eq!(parsed.env[1], ("A B".to_string(), "c".to_string()));
        assert_eq!(parsed.listeners[1].certificate, Some((r"C:\tls\a.pem".into(), "/k".into())));
        assert_eq!(parsed.profiles[1].1.name, "Odd \"one\"");
        assert_eq!(parsed.profiles[1].1.watch.len(), 1);
        assert_eq!(parsed.limits.sessions, 3);
        assert!(text.contains("[profiles.zsh]") && !text.contains("null"), "{text}");
    }
}
