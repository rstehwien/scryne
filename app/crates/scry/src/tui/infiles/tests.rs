use ratatui::style::Style;

use super::*;
use crate::tui::style::Styles;

fn found(line: usize, column: usize, text: &str) -> Found {
    Found { line, column, text: text.into() }
}

fn search_for(text: &str) -> Results {
    Results::new(Query { text: text.into(), ..Query::default() }, "atlas".into(), Cancel::default())
}

#[test]
fn globs_are_separated_by_commas_and_a_query_builds_as_search_text_does() {
    assert_eq!(globs(" *.md, docs/** ,,src/*.rs "), ["*.md", "docs/**", "src/*.rs"]);
    assert_eq!(globs("  "), Vec::<String>::new());
    let mut query = Query { text: "a.b".into(), ..Query::default() };
    let pattern = query.pattern().unwrap();
    assert!(pattern.is_match("A.B") && !pattern.is_match("axb"), "escaped, and any case");
    query.case = true;
    assert!(!query.pattern().unwrap().is_match("A.B"));
    query.regex = true;
    assert!(query.pattern().unwrap().is_match("axb"));
    query.text = "(".into();
    assert!(query.pattern().unwrap_err().contains("unclosed group"), "{:?}", query.pattern());
    query.text.clear();
    assert_eq!(query.pattern().unwrap_err(), "type what to find");
    let search = Query { text: "x".into(), include: "*.md".into(), workspace: true, ..Query::default() }
        .search(&Id::new("p1").unwrap(), 50);
    assert_eq!((search.project, search.include, search.max), (None, vec!["*.md".to_string()], 50));
}

/// Hits group under their file, a header row then a row per hit; a
/// header opens its first hit; the line over them counts.
#[test]
fn hits_group_by_file_and_the_status_line_counts_them() {
    let mut results = search_for("needle");
    assert_eq!(results.said(), "Searching atlas for “needle”… 0 results in 0 files · Esc cancels");
    results.add("/s/a.md".into(), "a.md".into(), "atlas".into(), found(3, 1, "needle"));
    results.add("/s/b/c.md".into(), "b/c.md".into(), "atlas".into(), found(1, 4, "a needle"));
    results.add("/s/b/c.md".into(), "b/c.md".into(), "atlas".into(), found(9, 1, "needle"));
    assert_eq!(results.rows(), [Row::File(0), Row::Hit(0, 0), Row::File(1), Row::Hit(1, 0), Row::Hit(1, 1)]);
    assert_eq!(results.at(2).map(|(file, hit)| (file.path.as_str(), hit.line)), Some(("/s/b/c.md", 1)));
    assert_eq!(results.at(4).map(|(_, hit)| hit.line), Some(9));
    assert_eq!(results.at(5), None);
    results.status = Status::Ended(Searched::Complete);
    assert_eq!(results.said(), "3 results in 2 files for “needle” in atlas");
    results.status = Status::Ended(Searched::Limit);
    assert_eq!(results.said(), "Stopped at the result limit: 3 results in 2 files; refine the search to see the rest");
    results.status = Status::Ended(Searched::Cancelled);
    assert_eq!(results.said(), "Cancelled after 3 results in 2 files");
    results.status = Status::Ended(Searched::Failed("no such root".into()));
    assert_eq!(results.said(), "Failed after 3 results in 2 files: no such root");
    let mut none = search_for("absent");
    none.status = Status::Ended(Searched::Complete);
    assert_eq!(none.said(), "No results for “absent” in atlas");
}

/// A hit's row: its number, its text without leading blanks, the match
/// on `search.match`; a match far along the line keeps it in view.
#[test]
fn a_hit_row_highlights_its_match() {
    let styles = Styles::terminal(true);
    let set = GlyphSet::Unicode;
    let pattern = Query { text: "needle".into(), ..Query::default() }.pattern().unwrap();
    let line = hit_line(&found(12, 7, "    a Needle\there"), Some(&pattern), 60, (&styles, set));
    let parts: Vec<(&str, Style)> = line.spans.iter().map(|span| (span.content.as_ref(), span.style)).collect();
    assert_eq!(parts[0].0, "   12: ");
    assert_eq!(parts[1].0, "a ");
    assert_eq!(parts[2], ("Needle", styles.of(Role::SearchMatch)));
    assert_eq!(parts[3].0, " here", "a tab shows as a blank");
    let long = format!("{}needle", "x".repeat(80));
    let line = hit_line(&found(1, 81, &long), Some(&pattern), 40, (&styles, set));
    let shown: String = line.spans.iter().map(|span| span.content.as_ref()).collect();
    assert!(shown.contains("…x") && shown.ends_with("needle"), "{shown}");
    // With no pattern the column marks where the match starts.
    let line = hit_line(&found(1, 3, "a needle"), None, 40, (&styles, set));
    assert_eq!(line.spans[1].content, "a ");
}

/// 017 Phase 18: a file's header drops its root before its path is cut,
/// and the path keeps its end.
#[test]
fn a_file_header_drops_its_root_then_keeps_its_paths_end() {
    let (title, dim) = (Style::new(), Style::new());
    let head = |room| {
        let line = file_head("docs/drafts/archive/meeting-notes.md", "atlas", room, (title, dim), GlyphSet::Unicode);
        line.spans.iter().map(|span| span.content.as_ref()).collect::<String>()
    };
    assert_eq!(head(60), "docs/drafts/archive/meeting-notes.md  atlas");
    assert_eq!(head(40), "docs/drafts/archive/meeting-notes.md  a…", "the root is cut first");
    assert_eq!(head(30), "…/archive/meeting-notes.md");
    assert_eq!(head(20), "…/meeting-notes.md");
}
