use scryne_protocol::rpc::RpcError;
use scryne_protocol::types::{Disposition, Name, Time};
use serde_json::json;

use super::*;

fn hit(path: &str, line: u32) -> TextHit {
    TextHit {
        file: Location {
            workspace_id: Id::new("w1").unwrap(),
            root_id: Id::new("r1").unwrap(),
            segments: path.split('/').map(Name::utf8).collect(),
        },
        line,
        column: 3,
        text: format!("a line {line}"),
    }
}

fn record(hit: &TextHit) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(hit).unwrap();
    bytes.push(b'\n');
    bytes
}

/// The output stream's hits come out in batches as their lines end: a hit
/// split across frames waits for the rest, and a bad line fails the
/// search.
#[test]
fn hits_stream_in_batches_of_whole_lines() {
    let (first, second, third) = (hit("a.md", 1), hit("a.md", 9), hit("docs/b.md", 4));
    let bytes = [record(&first), record(&second), record(&third)].concat();
    let cut = record(&first).len() + 5;
    let mut pending = bytes[..cut].to_vec();
    assert_eq!(take_hits(&mut pending), Ok(vec![first]));
    assert_eq!(pending.len(), 5, "the second hit's start waits");
    pending.extend_from_slice(&bytes[cut..]);
    assert_eq!(take_hits(&mut pending), Ok(vec![second, third]));
    assert_eq!(pending, Vec::<u8>::new());
    assert_eq!(take_hits(&mut pending), Ok(Vec::new()), "nothing new, no batch");
    let mut bad = b"{\"file\": 1}\n".to_vec();
    assert!(take_hits(&mut bad).unwrap_err().starts_with("the daemon sent an unreadable hit"));
}

fn operation(state: OperationState, disposition: Disposition, error: Option<&str>) -> Operation {
    Operation {
        operation_id: Id::new("o1").unwrap(),
        method: "search.text".into(),
        state,
        disposition,
        accepted_at: Time::parse("2026-12-10T00:00:00.000Z").unwrap(),
        retain_until: None,
        progress: None,
        output: None,
        value: Some(json!({"results": 3})),
        error: error.map(RpcError::invalid_params),
    }
}

/// A search's end as its operation records it: complete, stopped at its
/// limit (partial), cancelled, or failed with the daemon's reason; a stop
/// the user asked for is Cancelled whatever the daemon reached.
#[test]
fn a_search_ends_complete_at_its_limit_cancelled_or_failed() {
    let ended = |state, disposition, error, cancelled| searched(&operation(state, disposition, error), cancelled);
    assert_eq!(ended(OperationState::Succeeded, Disposition::Committed, None, false), Searched::Complete);
    assert_eq!(ended(OperationState::Succeeded, Disposition::Partial, None, false), Searched::Limit);
    assert_eq!(ended(OperationState::Cancelled, Disposition::Partial, None, false), Searched::Cancelled);
    assert_eq!(ended(OperationState::Succeeded, Disposition::Committed, None, true), Searched::Cancelled);
    assert_eq!(
        ended(OperationState::Failed, Disposition::None, Some("query: bad"), false),
        Searched::Failed("query: bad".into())
    );
    assert!(matches!(ended(OperationState::Running, Disposition::None, None, false), Searched::Failed(_)));
}

#[test]
fn a_search_reports_for_its_workspace() {
    let search = Search {
        project: None,
        query: "x".into(),
        regex: false,
        case_sensitive: false,
        include: Vec::new(),
        exclude: Vec::new(),
        max: 10,
    };
    assert_eq!(Work::Search { workspace: 2, search }.workspace(), 2);
}
