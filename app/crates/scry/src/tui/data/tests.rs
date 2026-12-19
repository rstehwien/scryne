//! Model tests for data files in Preview (spec 023, Acceptance 1): JSON,
//! YAML and TOML formatted with their key order kept, folded and unfolded
//! by path, and a parse error's line and column before the source.

use std::collections::BTreeSet;

use super::*;

/// The formatted text, one line each, with its gutter mark: `▾` open,
/// `▸` folded, a space for a line that does not fold.
fn shown(text: &str, syntax: Syntax, folded: &[&str]) -> String {
    let folded: BTreeSet<String> = folded.iter().map(|path| (*path).to_string()).collect();
    let lines = format(text, syntax, &folded, false).expect("it parses");
    lines
        .iter()
        .map(|line| {
            let mark = match &line.fold {
                Some((_, true)) => '▾',
                Some((_, false)) => '▸',
                None => ' ',
            };
            format!("{mark} {}", line.text).trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn paths(text: &str, syntax: Syntax) -> Vec<String> {
    let lines = format(text, syntax, &BTreeSet::new(), false).expect("it parses");
    lines.into_iter().filter_map(|line| line.fold.map(|(path, _)| path)).collect()
}

const JSON: &str = r#"{"zeta": 1, "alpha": {"b": [1, 2.50], "a": true}, "empty": {}, "list": [], "s/l": "x"}"#;

#[test]
fn json_is_formatted_in_its_own_key_order_and_folds_by_path() {
    let open = "\
▾ {
    \"zeta\": 1,
▾   \"alpha\": {
▾     \"b\": [
        1,
        2.50
      ],
      \"a\": true
    },
    \"empty\": {},
    \"list\": [],
    \"s/l\": \"x\"
  }";
    assert_eq!(shown(JSON, Syntax::Json, &[]), open);
    assert_eq!(paths(JSON, Syntax::Json), ["", "/alpha", "/alpha/b"]);
    let folded = "\
▾ {
    \"zeta\": 1,
▸   \"alpha\": { … },
    \"empty\": {},
    \"list\": [],
    \"s/l\": \"x\"
  }";
    assert_eq!(shown(JSON, Syntax::Json, &["/alpha"]), folded);
    // A fold inside a folded one stays folded once its parent opens.
    assert_eq!(shown(JSON, Syntax::Json, &["/alpha", "/alpha/b"]), folded);
    assert!(shown(JSON, Syntax::Json, &["/alpha/b"]).contains("▸     \"b\": [ … ],\n      \"a\": true"));
    assert_eq!(shown(JSON, Syntax::Json, &[""]), "▸ { … }");
    // Each line keeps the bytes it shows.
    let lines = format(JSON, Syntax::Json, &BTreeSet::new(), false).unwrap();
    let source = |index: usize| &JSON[lines[index].source.clone().unwrap()];
    assert_eq!(source(1), "\"zeta\": 1");
    assert_eq!(source(2), "\"alpha\": {");
    assert_eq!(source(5), "2.50");
    assert_eq!(source(7), "\"a\": true");
    assert_eq!(source(8), "}");
}

const YAML: &str = "\
name: scry  # the client
servers:
  - host: a
    ports: [80, 443]
  - host: \"b\"
empty: {}
none:
note: |
  two
  lines
---
second: &a doc
again: *a
";

#[test]
fn yaml_is_formatted_in_its_own_key_order_and_folds_by_path() {
    let open = "  name: scry
▾ servers:
▾   -
      host: a
▾     ports:
        - 80
        - 443
▾   -
      host: \"b\"
  empty: {}
  none:
  note: \"two\\nlines\\n\"
  ---
  second: &a doc
  again: *a";
    assert_eq!(shown(YAML, Syntax::Yaml, &[]), open);
    assert_eq!(paths(YAML, Syntax::Yaml), ["0/servers", "0/servers/0", "0/servers/0/ports", "0/servers/1"]);
    let folded = "  name: scry
▾ servers:
▸   - { … }
▾   -
      host: \"b\"";
    assert!(shown(YAML, Syntax::Yaml, &["0/servers/0"]).starts_with(folded));
    assert!(shown(YAML, Syntax::Yaml, &["0/servers"]).starts_with("  name: scry\n▸ servers: [ … ]\n  empty: {}"));
    let lines = format(YAML, Syntax::Yaml, &BTreeSet::new(), false).unwrap();
    assert_eq!(&YAML[lines[1].source.clone().unwrap()], "servers");
    assert_eq!(&YAML[lines[3].source.clone().unwrap()], "host: a");
}

const TOML: &str = "\
title = \"x\"
owner.name = \"r\"

[server]
host = 'h'
ports = [8080, 8081]
point = { x = 1, y = 2 }

[server.tls]
cert = \"c\"

[[p]]
n = 1

[[p]]
n = 2
";

#[test]
fn toml_is_formatted_in_its_own_key_order_and_folds_by_path() {
    let open = "  title = \"x\"
  owner.name = \"r\"
▾ [server]
    host = 'h'
▾   ports = [
      8080,
      8081
    ]
▾   point = {
      x = 1,
      y = 2
    }
▾   [server.tls]
      cert = \"c\"
▾ [[p]]
    n = 1
▾ [[p]]
    n = 2";
    assert_eq!(shown(TOML, Syntax::Toml, &[]), open);
    assert_eq!(paths(TOML, Syntax::Toml), ["/server", "/server/ports", "/server/point", "/server/tls", "/p/0", "/p/1"]);
    let folded = "  title = \"x\"
  owner.name = \"r\"
▸ [server] …
▾ [[p]]
    n = 1
▸ [[p]] …";
    assert_eq!(shown(TOML, Syntax::Toml, &["/server", "/p/1"]), folded);
    assert!(shown(TOML, Syntax::Toml, &["/server/ports"]).contains("▸   ports = [ … ]\n▾   point = {"));
    let lines = format(TOML, Syntax::Toml, &BTreeSet::new(), false).unwrap();
    assert_eq!(&TOML[lines[2].source.clone().unwrap()], "[server]");
    assert_eq!(&TOML[lines[3].source.clone().unwrap()], "host = 'h'");
}

#[test]
fn a_file_that_does_not_parse_names_its_first_error_where_it_is() {
    let error = |text: &str, syntax| format(text, syntax, &BTreeSet::new(), false).unwrap_err();
    let json = error("{\"a\": 1,\n  \"b\" 2}", Syntax::Json);
    assert_eq!((json.line, json.column, json.message.as_str()), (2, 7, "expected `:`"));
    let yaml = error("a: 1\n b: 2\n", Syntax::Yaml);
    assert_eq!((yaml.line, yaml.column), (2, 3), "{yaml:?}");
    let toml = error("a = 1\nb = \n", Syntax::Toml);
    assert_eq!((toml.line, toml.column), (2, 5), "{toml:?}");
    assert!(error("", Syntax::Json).message.contains("EOF"));
    // Nesting past the bound is an error, not a stack overflow.
    let deep = format!("{}1{}", "[".repeat(200), "]".repeat(200));
    assert_eq!(error(&deep, Syntax::Yaml).message, "nested deeper than 128 levels");
}

#[test]
fn the_layout_has_the_gutter_and_an_error_then_the_source() {
    let styles = Styles::terminal(false);
    let rendered = render(JSON, Syntax::Json, &BTreeSet::new(), false, 80, &styles);
    let texts: Vec<String> = rendered
        .pieces
        .iter()
        .map(|piece| match piece {
            Piece::Line(line) => line.text(),
            Piece::Visual(_) => String::new(),
        })
        .collect();
    assert_eq!(texts[0], "▾ {");
    assert_eq!(texts[1], "    \"zeta\": 1,");
    assert_eq!(rendered.folds.get(&2).map(String::as_str), Some("/alpha"));
    assert_eq!(fold_at(&rendered, 1), None);
    // The source bytes each line shows, from its first span.
    let Piece::Line(line) = &rendered.pieces[1] else { panic!() };
    assert_eq!(line.source().map(|range| &JSON[range]), Some("\"zeta\": 1"));
    let ascii = render(JSON, Syntax::Json, &BTreeSet::from(["/alpha".to_string()]), true, 80, &styles);
    let Piece::Line(line) = &ascii.pieces[2] else { panic!() };
    assert_eq!(line.text(), ">   \"alpha\": { ... },");

    let broken = "{\n  \"a\": 1,\n  \"b\" 2\n}\n";
    let rendered = render(broken, Syntax::Json, &BTreeSet::new(), false, 80, &styles);
    let texts: Vec<String> = rendered
        .pieces
        .iter()
        .map(|piece| match piece {
            Piece::Line(line) => line.text(),
            Piece::Visual(_) => String::new(),
        })
        .collect();
    assert_eq!(texts, ["Not valid JSON at line 3, column 7: expected `:`", "", "{", "  \"a\": 1,", "  \"b\" 2", "}"]);
    assert!(rendered.folds.is_empty());
    let Piece::Line(line) = &rendered.pieces[4] else { panic!() };
    assert_eq!(line.source().map(|range| &broken[range]), Some("  \"b\" 2"));
}

#[test]
fn folding_toggles_a_path_and_the_stamp_follows_the_folds() {
    let mut folded = BTreeSet::new();
    let before = stamp(&folded);
    assert!(toggle(&mut folded, "/alpha"));
    assert_ne!(stamp(&folded), before);
    assert!(!toggle(&mut folded, "/alpha"));
    assert_eq!(stamp(&folded), before);
    assert_eq!(Syntax::of("/a/b.JSON"), Some(Syntax::Json));
    assert_eq!(Syntax::of("ci.yml"), Some(Syntax::Yaml));
    assert_eq!(Syntax::of(r"C:\w\Cargo.toml"), Some(Syntax::Toml));
    assert_eq!(Syntax::of("notes.md"), None);
}
