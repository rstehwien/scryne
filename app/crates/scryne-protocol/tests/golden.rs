//! Every wire example in `docs/scryned-protocol.md`, and every named
//! conformance fixture, decodes into the protocol types and encodes back to
//! equal JSON.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use scryne_protocol::events::DaemonEvent;
use scryne_protocol::frame::Frame;
use scryne_protocol::json;
use scryne_protocol::methods::{Call, round_trip_result, round_trip_value};
use scryne_protocol::rows::RowValue;
use scryne_protocol::rpc::{Request, RpcError};
use scryne_protocol::screen::{Screen, Update};
use scryne_protocol::types::{Digest, Id, Operation, Row};
use serde_json::Value;

const DOC: &str = include_str!("../../../../docs/scryned-protocol.md");

/// Requests the document shows failing, with the code each gets.
const INVALID: &[(&str, i64)] = &[("r2", -32601), ("r3", -32602)];

/// Request IDs to methods, so responses can be decoded by method.
#[derive(Default)]
struct Exchange {
    /// Requests expected to fail decoding, with their codes.
    invalid: &'static [(&'static str, i64)],
    methods: HashMap<String, String>,
    checked: usize,
}

impl Exchange {
    fn message(&mut self, value: &Value, context: &str) {
        match value {
            Value::Array(members) => {
                for member in members {
                    self.message(member, context);
                }
            }
            Value::Object(object) => {
                let id = object.get("id").and_then(Value::as_str);
                match (object.get("method").and_then(Value::as_str), id) {
                    (Some(method), Some(id)) => self.request(value, method, id, context),
                    (Some(method), None) if method.starts_with("event.") => event(value, method, context),
                    (Some(_), None) => {} // A client notification: no reply, no effect.
                    (None, _) => self.response(value, context),
                }
                self.checked += 1;
            }
            other => panic!("{context}: {other} is not a message"),
        }
    }

    fn request(&mut self, value: &Value, method: &str, id: &str, context: &str) {
        self.methods.insert(id.to_string(), method.to_string());
        let params = value["params"].as_object().cloned().unwrap_or_default();
        match (Call::decode(method, params), self.invalid.iter().find(|(bad, _)| *bad == id)) {
            (Ok(call), None) => {
                let again = Request { id: Id::new(id).unwrap(), method: call.method().into(), params: call.params() };
                assert_eq!(&again.to_value(), value, "{context}: request {id} re-encodes differently");
            }
            (Err(error), Some((_, code))) => assert_eq!(error.code, *code, "{context}: {id}"),
            (Ok(_), Some(_)) => panic!("{context}: {id} should have been refused"),
            (Err(error), None) => panic!("{context}: request {id} ({method}): {error}"),
        }
    }

    fn response(&self, value: &Value, context: &str) {
        if let Some(error) = value.get("error") {
            let decoded: RpcError =
                serde_json::from_value(error.clone()).unwrap_or_else(|e| panic!("{context}: error {error}: {e}"));
            assert_eq!(&serde_json::to_value(decoded).unwrap(), error, "{context}: error re-encodes differently");
            return;
        }
        let id = value["id"].as_str().unwrap_or_else(|| panic!("{context}: result without an id"));
        let method = self.methods.get(id).unwrap_or_else(|| panic!("{context}: no request {id}"));
        let result = &value["result"];
        let again =
            round_trip_result(method, result.clone()).unwrap_or_else(|e| panic!("{context}: {method} result: {e}"));
        assert_eq!(&again, result, "{context}: {method} result re-encodes differently");
        rows(result, context);
    }
}

fn event(value: &Value, method: &str, context: &str) {
    let params = value["params"].as_object().cloned().unwrap();
    let decoded = DaemonEvent::decode(method, params).unwrap_or_else(|e| panic!("{context}: {method}: {e}"));
    assert_eq!(&decoded.to_value(), value, "{context}: {method} re-encodes differently");
    if let DaemonEvent::Operation(event) = &decoded {
        operation_value(&event.operation, context);
    }
    rows(&value["params"], context);
}

/// A succeeded operation's value decodes as its method's value.
fn operation_value(operation: &Operation, context: &str) {
    if let Some(value) = &operation.value {
        let again = round_trip_value(&operation.method, value.clone())
            .unwrap_or_else(|e| panic!("{context}: {} value: {e}", operation.method));
        assert_eq!(&again, value, "{context}: {} value re-encodes differently", operation.method);
    }
}

/// Every row inside `value` decodes as its kind's value.
fn rows(value: &Value, context: &str) {
    match value {
        Value::Object(object) => {
            if ["kind", "id", "revision", "value"].iter().all(|key| object.contains_key(*key)) {
                let row: Row = serde_json::from_value(value.clone()).unwrap();
                let decoded = RowValue::decode(&row).unwrap_or_else(|e| panic!("{context}: {e}"));
                assert_eq!(decoded.encode(), row.value, "{context}: {} row re-encodes differently", row.kind);
            }
            object.values().for_each(|inner| rows(inner, context));
        }
        Value::Array(items) => items.iter().for_each(|inner| rows(inner, context)),
        _ => {}
    }
}

fn json_blocks(doc: &str) -> Vec<(usize, String)> {
    let mut blocks = Vec::new();
    let mut current: Option<(usize, String)> = None;
    for (n, line) in doc.lines().enumerate() {
        match (&mut current, line.trim_start()) {
            (None, "```json") => current = Some((n + 2, String::new())),
            (Some(_), "```") => blocks.push(current.take().unwrap()),
            (Some((_, text)), _) => {
                text.push_str(line);
                text.push('\n');
            }
            _ => {}
        }
    }
    blocks
}

#[test]
fn every_documented_example_round_trips() {
    let mut exchange = Exchange { invalid: INVALID, ..Exchange::default() };
    let mut screens = 0;
    for (start, block) in json_blocks(DOC) {
        for (i, line) in block.lines().filter(|line| !line.trim().is_empty()).enumerate() {
            let context = format!("docs/scryned-protocol.md block at line {start}, message {i}");
            if line.starts_with(r#"{"format":"screen-v1""#) {
                checkpoint(line);
                screens += 1;
                continue;
            }
            let value = json::parse(line, 32).unwrap_or_else(|e| panic!("{context}: {e}"));
            exchange.message(&value, &context);
        }
    }
    assert_eq!(screens, 1, "the checkpoint fixture");
    assert!(exchange.checked >= 40, "only {} messages found", exchange.checked);
}

/// The 1×1 checkpoint: its length and digest match the attach descriptor,
/// and the daemon's encoding of the decoded screen is the same bytes.
fn checkpoint(line: &str) {
    assert_eq!(line.len(), 3037);
    assert_eq!(Digest::of(line.as_bytes()).hex(), "833330f23f6382014317e1d46cc7975eaa57dccbfe949449eacb71c0bbb9c4c0");
    let screen: Screen = serde_json::from_str(line).unwrap();
    screen.validate().unwrap();
    assert_eq!(serde_json::to_string(&screen).unwrap(), line);
}

#[test]
fn the_documented_output_record() {
    let body = r#"{"sequence":"41","changes":[{"type":"state","title":"shell"}]}"#;
    let update: Update = serde_json::from_str(body).unwrap();
    assert_eq!(serde_json::to_string(&update).unwrap(), body);
    let record = scryne_protocol::screen::encode_record(&update);
    assert_eq!(&record[..4], &u32::try_from(body.len()).unwrap().to_be_bytes());
}

/// The named fixtures: message sequences, one JSON object per line with
/// `dir` and a `message`, `frame` or `close`; a `settings` object; or a
/// `note`.
#[test]
fn every_named_fixture_round_trips() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let named: Vec<&str> = DOC
        .split("## Conformance fixtures")
        .nth(1)
        .unwrap()
        .split("## Contract index")
        .next()
        .unwrap()
        .lines()
        .filter(|line| line.starts_with("| `"))
        .flat_map(|line| line.split('|').nth(1).unwrap().split(',').map(|name| name.trim().trim_matches('`')))
        .collect();
    assert!(named.len() >= 20, "{named:?}");
    for name in named {
        let path = dir.join(format!("{name}.jsonl"));
        let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut exchange = Exchange::default();
        for (n, line) in text.lines().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
            let context = format!("{name}.jsonl line {}", n + 1);
            let entry = json::parse(line, 40).unwrap_or_else(|e| panic!("{context}: {e}"));
            if let Some(message) = entry.get("message") {
                exchange.message(message, &context);
            } else if let Some(frame) = entry.get("frame") {
                fixture_frame(frame, &context);
            } else if let Some(settings) = entry.get("settings") {
                scryne_protocol::Limits::with_overrides(
                    settings.get("limits").and_then(Value::as_object).unwrap_or(&serde_json::Map::new()),
                )
                .unwrap_or_else(|e| panic!("{context}: {e}"));
            } else if let Some(code) = entry.get("close") {
                assert!(
                    matches!(code.as_u64(), Some(1000 | 1002 | 1007 | 1008 | 1009 | 1011)),
                    "{context}: close {code}"
                );
            } else {
                assert!(entry.get("note").is_some(), "{context}: no message, frame, settings, close or note");
            }
        }
    }
}

fn fixture_frame(frame: &Value, context: &str) {
    let hex = frame["hex"].as_str().unwrap_or_else(|| panic!("{context}: frame without hex"));
    let bytes: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
    let decoded = Frame::decode(&bytes, 65536).unwrap_or_else(|e| panic!("{context}: {e}"));
    assert_eq!(decoded.encode(), bytes, "{context}");
    assert_eq!(u64::from(decoded.stream), frame["stream"].as_u64().unwrap(), "{context}: stream");
    assert_eq!(decoded.offset.to_string(), frame["offset"].as_str().unwrap(), "{context}: offset");
}
