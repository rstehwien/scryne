//! `search.names`: files under roots whose path matches a query's
//! characters in order, best first. Each root's index is a walk kept for
//! [`INDEX_AGE`]; the indexes together hold at most
//! `searchNamesIndexEntries` files, and a root that does not fit is refused
//! with that limit rather than searched in part.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use scryne_protocol::methods::{NameHit, NameHits, SearchNames};
use scryne_protocol::rpc::RpcError;
use scryne_protocol::types::Id;
use serde_json::json;

use super::{INDEX_AGE, Index, location, relative, roots, walker};
use crate::files::limit;
use crate::server::Shared;

/// Hits returned when the query names no limit.
pub const DEFAULT_LIMIT: usize = 50;

/// How well `query` (lowercase, no spaces) matches `path`: `None` unless
/// every character appears in order. Runs of adjacent characters, word
/// starts and the file name score higher; long paths score lower.
pub fn score(query: &[char], path: &str) -> Option<u32> {
    if query.is_empty() {
        return None;
    }
    let name_start = path.rfind('/').map_or(0, |at| at + 1);
    let lower: Vec<(usize, char)> =
        path.char_indices().flat_map(|(at, c)| c.to_lowercase().map(move |l| (at, l))).collect();
    let (mut matched, mut total, mut previous): (usize, i64, Option<usize>) = (0, 0, None);
    for (index, &(at, c)) in lower.iter().enumerate() {
        if matched == query.len() {
            break;
        }
        if c != query[matched] {
            continue;
        }
        total += 10;
        if previous.is_some_and(|before| before + 1 == index) {
            total += 15;
        }
        let starts_word = index == 0 || matches!(lower[index - 1].1, '/' | '_' | '-' | '.' | ' ');
        if starts_word {
            total += 10;
        }
        if at >= name_start {
            total += 5;
        }
        previous = Some(index);
        matched += 1;
    }
    if matched < query.len() {
        return None;
    }
    let whole: String = query.iter().collect();
    if path[name_start..].to_lowercase().contains(&whole) {
        total += 100;
    }
    let length = i64::try_from(path.chars().count()).unwrap_or(i64::MAX);
    Some(u32::try_from((1000 + total - length).max(1)).unwrap_or(u32::MAX))
}

/// The path a client sees in a hit, `/`-separated.
fn display(path: &Path) -> String {
    let parts: Vec<String> = path.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    parts.join("/")
}

/// A root's files, walked again when the index is older than
/// [`INDEX_AGE`]; `None` when they do not fit in `budget`.
fn build(root: &Path, budget: usize) -> Option<Files> {
    let mut files = Vec::new();
    for entry in walker(root).build().filter_map(Result::ok) {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        if files.len() >= budget {
            return None;
        }
        files.extend(relative(root, entry.path()));
    }
    files.sort();
    Some(Arc::new(files))
}

/// The indexes of `wanted`, built or rebuilt as needed. A root that does
/// not fit is reported, never searched in part.
type Files = Arc<Vec<PathBuf>>;

fn indexes(shared: &Shared, wanted: &[(Id, PathBuf)]) -> Result<Vec<(Id, Files)>, RpcError> {
    let max = usize::try_from(shared.limits.search_names_index_entries).unwrap_or(usize::MAX);
    let mut indexed = Vec::new();
    let mut unindexed = Vec::new();
    for (id, path) in wanted {
        let fresh = {
            let index = shared.search.index.lock().expect("index lock");
            index.get(id).filter(|kept| kept.built.elapsed() < INDEX_AGE).map(|kept| kept.files.clone())
        };
        let files = if let Some(files) = fresh {
            files
        } else {
            let used: usize = {
                let index = shared.search.index.lock().expect("index lock");
                index
                    .iter()
                    .filter(|(other, _)| *other != id)
                    .filter_map(|(_, kept)| kept.files.as_ref().map(|files| files.len()))
                    .sum()
            };
            let files = build(path, max.saturating_sub(used));
            let mut index = shared.search.index.lock().expect("index lock");
            // Looked up under the lock: a root removed while it was walked
            // was forgotten before this, or will be after.
            if shared.workspace.root_path(id).is_some() {
                index.insert(id.clone(), Index { built: Instant::now(), files: files.clone() });
            }
            files
        };
        match files {
            Some(files) => indexed.push((id.clone(), files)),
            None => unindexed.push(id.clone()),
        }
    }
    if !unindexed.is_empty() {
        let error = limit("searchNamesIndexEntries", shared.limits.search_names_index_entries);
        let details = json!({"resource": "searchNamesIndexEntries", "limit": shared.limits.search_names_index_entries,
            "rootIds": unindexed});
        return Err(error.with_details(details));
    }
    Ok(indexed)
}

/// `search.names`. Blocking: it may walk roots.
pub fn names(shared: &Shared, params: &SearchNames) -> Result<NameHits, RpcError> {
    let query: Vec<char> = params.query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if query.is_empty() {
        return Err(RpcError::invalid_params("query has no characters to match"));
    }
    let limit = params.limit.map_or(DEFAULT_LIMIT, |limit| usize::try_from(limit).unwrap_or(DEFAULT_LIMIT)).max(1);
    let wanted = roots(shared, params.project_id.as_ref(), params.root_ids.as_deref())?;
    let mut hits: Vec<(u32, String, Id, &PathBuf)> = Vec::new();
    let indexed = indexes(shared, &wanted)?;
    for (root, files) in &indexed {
        for file in files.iter() {
            let shown = display(file);
            if let Some(score) = score(&query, &shown) {
                hits.push((score, shown, root.clone(), file));
            }
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    let truncated = hits.len() > limit;
    let items = hits
        .into_iter()
        .take(limit)
        .map(|(score, _, root, file)| NameHit { file: location(shared, &root, file), score })
        .collect();
    Ok(NameHits { items, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn characters_must_appear_in_order_and_names_beat_directories() {
        assert_eq!(score(&chars("xyz"), "src/main.rs"), None);
        assert_eq!(score(&chars(""), "src/main.rs"), None);
        let name = score(&chars("main"), "src/main.rs").unwrap();
        let scattered = score(&chars("main"), "m/a/i/n.rs").unwrap();
        assert!(name > scattered, "{name} > {scattered}");
        let short = score(&chars("lib"), "lib.rs").unwrap();
        let deep = score(&chars("lib"), "crates/far/away/lib.rs").unwrap();
        assert!(short > deep);
        assert!(score(&chars("readme"), "README.md").is_some(), "case is ignored");
    }
}
