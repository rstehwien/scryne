//! The daemon settings file: JSON with comments and trailing commas.

use std::io;
use std::path::{Path, PathBuf};

use scryne_protocol::json;
use scryne_protocol::limits::Limits;
use scryne_protocol::rows::{NAME_BYTES, ProfileValue};
use scryne_protocol::types::{Id, Object};
use serde_json::{Value, json};

/// One listen address, optionally with its own certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub address: String,
    pub certificate: Option<(PathBuf, PathBuf)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub listeners: Vec<Listener>,
    pub allowed_origins: Vec<String>,
    pub limits: Limits,
    /// Launch profiles in the file's order.
    pub profiles: Vec<(Id, ProfileValue)>,
    /// Variables applied to the captured login environment, in order.
    pub env: Vec<(String, String)>,
    /// Variables removed from it.
    pub scrub_env: Vec<String>,
    /// The whole file, for the services that read their own keys.
    pub raw: Object,
}

impl Default for Settings {
    fn default() -> Self {
        Self::parse("{}").expect("empty settings parse")
    }
}

const KEYS: &[&str] = &["listeners", "allowedOrigins", "limits", "discovery", "profiles", "env", "scrubEnv"];

impl Settings {
    /// Reads `path`; a missing file is the defaults.
    pub fn load(path: &Path) -> io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, format!("{}: {error}", path.display()))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let Value::Object(raw) = json::parse(&strip_jsonc(text), 32).map_err(|error| error.to_string())? else {
            return Err("settings are not an object".into());
        };
        if let Some(key) = raw.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return Err(format!("unknown setting {key:?}"));
        }
        let listeners = match raw.get("listeners") {
            None => vec![Listener { address: "127.0.0.1:0".into(), certificate: None }],
            Some(Value::Array(items)) if !items.is_empty() => items.iter().map(listener).collect::<Result<_, _>>()?,
            Some(_) => return Err("listeners must be a nonempty array".into()),
        };
        let allowed_origins = match raw.get("allowedOrigins") {
            None => Vec::new(),
            Some(Value::Array(items)) => items.iter().map(origin).collect::<Result<_, _>>()?,
            Some(_) => return Err("allowedOrigins must be an array".into()),
        };
        let limits = match raw.get("limits") {
            None => Limits::default(),
            Some(Value::Object(overrides)) => Limits::with_overrides(overrides)?,
            Some(_) => return Err("limits must be an object".into()),
        };
        crate::git::Discovery::parse(raw.get("discovery"), &limits)?;
        let profiles = match raw.get("profiles") {
            None => vec![(Id::new("shell").expect("an Id"), profile(&json!({"name": "Shell", "kind": "shell"}))?)],
            Some(Value::Object(entries)) => entries
                .iter()
                .map(|(id, value)| {
                    let id = Id::new(id.as_str()).map_err(|_| format!("profile ID {id:?} is not an Id"))?;
                    let value = profile(value).map_err(|error| format!("profile {}: {error}", id.as_str()))?;
                    Ok((id, value))
                })
                .collect::<Result<_, String>>()?,
            Some(_) => return Err("profiles must be an object".into()),
        };
        let env = match raw.get("env") {
            None => Vec::new(),
            Some(Value::Object(entries)) => entries
                .iter()
                .map(|(name, value)| match value {
                    Value::String(value) if variable(name) && !value.contains('\0') => {
                        Ok((name.clone(), value.clone()))
                    }
                    _ => Err(format!("env {name:?} must name a variable with a string value")),
                })
                .collect::<Result<_, String>>()?,
            Some(_) => return Err("env must be an object".into()),
        };
        let scrub_env = match raw.get("scrubEnv") {
            None => vec!["CLAUDECODE".to_string()],
            Some(Value::Array(names)) => names
                .iter()
                .map(|name| match name {
                    Value::String(name) if variable(name) => Ok(name.clone()),
                    _ => Err(format!("scrubEnv entry {name} is not a variable name")),
                })
                .collect::<Result<_, String>>()?,
            Some(_) => return Err("scrubEnv must be an array".into()),
        };
        Ok(Self { listeners, allowed_origins, limits, profiles, env, scrub_env, raw })
    }
}

fn variable(name: &str) -> bool {
    !name.is_empty() && !name.contains(['=', '\0'])
}

/// A profile entry: the row value, with the fields it leaves out taking
/// their defaults.
fn profile(value: &Value) -> Result<ProfileValue, String> {
    let Value::Object(fields) = value else { return Err("a profile is an object".into()) };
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
    filled.entry("watch").or_insert(json!([]));
    let profile: ProfileValue = serde_json::from_value(Value::Object(filled)).map_err(|error| error.to_string())?;
    if profile.name.is_empty() || profile.name.len() > NAME_BYTES {
        return Err(format!("a name is 1 to {NAME_BYTES} bytes"));
    }
    // Bounds, and every pattern compiles, as for `terminal.create`.
    crate::attention::compile(&profile.watch)?;
    Ok(profile)
}

fn listener(value: &Value) -> Result<Listener, String> {
    let Value::Object(fields) = value else { return Err("a listener is an object".into()) };
    if let Some(key) = fields.keys().find(|key| !["address", "certificateFile", "keyFile"].contains(&key.as_str())) {
        return Err(format!("unknown listener field {key:?}"));
    }
    let text = |key: &str| match fields.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("listener {key} must be a string")),
    };
    let address = text("address")?.ok_or("a listener needs an address")?;
    let certificate = match (text("certificateFile")?, text("keyFile")?) {
        (Some(certificate), Some(key)) => Some((PathBuf::from(certificate), PathBuf::from(key))),
        (None, None) => None,
        _ => return Err(format!("listener {address} needs both certificateFile and keyFile, or neither")),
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

/// JSON with `//` and `/* */` comments and trailing commas, as plain JSON.
/// Comments become spaces, so error positions stay where they were.
pub fn strip_jsonc(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
                out.extend_from_slice(&bytes[start..i]);
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    out.push(b' ');
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                out.extend_from_slice(b"  ");
                i += 2;
                while i < bytes.len() && !(bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/')) {
                    out.push(if bytes[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
                out.extend_from_slice(b"  ");
                i += 2;
            }
            b',' => {
                let next = bytes[i + 1..].iter().position(|b| !b.is_ascii_whitespace()).map(|n| bytes[i + 1 + n]);
                out.push(if matches!(next, Some(b'}' | b']')) { b' ' } else { b',' });
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    out.truncate(out.len().min(bytes.len()));
    String::from_utf8(out).expect("only ASCII bytes outside strings were replaced")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_trailing_commas_and_strings_that_look_like_them() {
        let text = r#"{
            // the loopback listener and a private one
            "listeners": [{"address": "127.0.0.1:0"}, {"address": "100.1.2.3:7701",
              "certificateFile": "/c//x.crt", "keyFile": "/k.key",},],
            /* browsers */ "allowedOrigins": ["https://desk.example:8443"],
            "limits": {"sessions": 64,},
        }"#;
        let settings = Settings::parse(text).unwrap();
        assert_eq!(settings.listeners.len(), 2);
        assert_eq!(settings.listeners[1].certificate, Some(("/c//x.crt".into(), "/k.key".into())));
        assert_eq!(settings.limits.sessions, 64);
        assert_eq!(settings.allowed_origins, ["https://desk.example:8443"]);
    }

    #[test]
    fn defaults_and_refusals() {
        let settings = Settings::default();
        assert_eq!(settings.listeners[0].address, "127.0.0.1:0");
        assert_eq!(settings.profiles.len(), 1);
        assert_eq!(settings.profiles[0].0.as_str(), "shell");
        assert_eq!(settings.scrub_env, ["CLAUDECODE"]);
        let custom = Settings::parse(
            r#"{"profiles": {"zsh": {"name": "Zsh", "kind": "shell", "shell": "/bin/zsh"},
                "claude": {"name": "Claude", "kind": "agent", "command": "claude", "agent": true}},
                "env": {"EDITOR": "vi"}, "scrubEnv": []}"#,
        )
        .unwrap();
        let ids: Vec<&str> = custom.profiles.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["zsh", "claude"], "the file's order");
        assert_eq!(custom.profiles[1].1.command.as_deref(), Some("claude"));
        assert_eq!(custom.env, [("EDITOR".to_string(), "vi".to_string())]);
        assert_eq!(custom.scrub_env, Vec::<String>::new());
        for bad in [
            r#"{"listners": []}"#,
            r#"{"allowedOrigins": ["null"]}"#,
            r#"{"allowedOrigins": ["https://*.example"]}"#,
            r#"{"listeners": [{"address": "x", "keyFile": "k"}]}"#,
            r#"{"limits": {"operationRetentionMs": 1}}"#,
            r#"{"profiles": {"x": {"name": "X"}}}"#,
            r#"{"profiles": {"x": {"name": "X", "kind": "shell", "colour": "red"}}}"#,
            r#"{"env": {"A=B": "c"}}"#,
            r#"{"scrubEnv": [""]}"#,
        ] {
            assert!(Settings::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_profile_watch_rule_that_does_not_compile_refuses_the_settings() {
        let rule = |pattern: &str| {
            format!(
                r#"{{"profiles": {{"d": {{"name": "D", "kind": "shell", "watch": [{{"label": null,
                "pattern": "{pattern}", "status": "needsAuth", "until": null}}]}}}}}}"#
            )
        };
        assert!(Settings::parse(&rule("[Pp]assword:")).is_ok());
        let error = Settings::parse(&rule("(unclosed")).err().unwrap();
        assert!(error.contains("watch pattern (unclosed does not compile"), "{error}");
    }
}
