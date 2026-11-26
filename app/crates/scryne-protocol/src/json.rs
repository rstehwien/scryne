//! The protocol's JSON profile: RFC 8259 text without a byte order mark,
//! with duplicate object keys and nesting deeper than `jsonDepth` rejected
//! while parsing, before anything is dispatched.

use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

/// A JSON object.
pub type Object = Map<String, Value>;

/// Why text is not protocol JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Not JSON, or a byte order mark before it.
    Syntax(String),
    /// An object names this key twice.
    DuplicateKey(String),
    /// Arrays and objects nest deeper than the limit.
    TooDeep(usize),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "invalid JSON: {error}"),
            Self::DuplicateKey(key) => write!(f, "duplicate key {key:?}"),
            Self::TooDeep(limit) => write!(f, "JSON nests deeper than {limit}"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parses `text` as one JSON value whose arrays and objects nest at most
/// `max_depth` deep, rejecting duplicate keys.
pub fn parse(text: &str, max_depth: usize) -> Result<Value, ParseError> {
    if text.starts_with('\u{feff}') {
        return Err(ParseError::Syntax("byte order mark".into()));
    }
    let mut de = serde_json::Deserializer::from_str(text);
    let seed = Seed { depth: 0, max: max_depth };
    let value = seed.deserialize(&mut de).map_err(|error| classify(&error.to_string(), max_depth))?;
    de.end().map_err(|error| ParseError::Syntax(error.to_string()))?;
    Ok(value)
}

/// The two errors the visitor raises travel through `serde_json`'s error as
/// text; this recovers them.
fn classify(message: &str, max_depth: usize) -> ParseError {
    if let Some(rest) = message.strip_prefix(DUPLICATE) {
        let key = rest.split(TAIL).next().unwrap_or_default();
        return ParseError::DuplicateKey(key.to_string());
    }
    if message.starts_with(TOO_DEEP) {
        return ParseError::TooDeep(max_depth);
    }
    ParseError::Syntax(message.to_string())
}

const DUPLICATE: &str = "scryne duplicate key: ";
const TOO_DEEP: &str = "scryne nesting too deep";
/// Ends the key in a duplicate-key message; `serde_json` appends a position.
const TAIL: &str = "\u{1}";

#[derive(Clone, Copy)]
struct Seed {
    depth: usize,
    max: usize,
}

impl Seed {
    fn inner<E: serde::de::Error>(self) -> Result<Self, E> {
        if self.depth >= self.max {
            return Err(E::custom(TOO_DEEP));
        }
        Ok(Self { depth: self.depth + 1, max: self.max })
    }
}

impl<'de> DeserializeSeed<'de> for Seed {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Seed {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(Value::String(v.to_string()))
    }

    fn visit_string<E>(self, v: String) -> Result<Value, E> {
        Ok(Value::String(v))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let inner = self.inner()?;
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(inner)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let inner = self.inner()?;
        let mut object = Object::new();
        while let Some(key) = map.next_key::<String>()? {
            if object.contains_key(&key) {
                return Err(serde::de::Error::custom(format!("{DUPLICATE}{key}{TAIL}")));
            }
            let value = map.next_value_seed(inner)?;
            object.insert(key, value);
        }
        Ok(Value::Object(object))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_keys_are_rejected_at_any_depth() {
        assert_eq!(parse(r#"{"a":1,"a":2}"#, 32), Err(ParseError::DuplicateKey("a".into())));
        assert_eq!(parse(r#"{"x":[{"b":1,"b":1}]}"#, 32), Err(ParseError::DuplicateKey("b".into())));
        assert!(parse(r#"{"a":{"a":1}}"#, 32).is_ok(), "the same key in different objects is fine");
    }

    #[test]
    fn nesting_is_bounded() {
        let deep = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(parse(&deep(32), 32).is_ok());
        assert_eq!(parse(&deep(33), 32), Err(ParseError::TooDeep(32)));
        assert!(parse("1", 0).is_ok(), "a scalar has no nesting");
    }

    #[test]
    fn syntax_errors_trailing_text_and_bom() {
        assert!(matches!(parse("{", 32), Err(ParseError::Syntax(_))));
        assert!(matches!(parse("{} {}", 32), Err(ParseError::Syntax(_))));
        assert!(matches!(parse("\u{feff}{}", 32), Err(ParseError::Syntax(_))));
        assert!(matches!(parse(r#""\ud800""#, 32), Err(ParseError::Syntax(_))), "unpaired surrogate");
    }
}
