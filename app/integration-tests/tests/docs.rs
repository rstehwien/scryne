//! Spec 022's Documentation and Acceptance 4: every `scry` and `scryned`
//! command line in `README.md` and `docs/getting-started.md`, in fenced
//! blocks and in inline code, parses with the programs' own argument
//! parsers ([`scry::cli::parses`], [`scryned::cli::parse`]), so neither can
//! name a command or option that does not exist. Nothing is run but
//! `scry tui --help`: the documents' commands are only parsed.

use std::process::Command;
use std::time::Duration;

use scryne_integration_tests::{code, out, output_within, repo_root, scry};

/// The guide's sections, in order (spec 022, Documentation 2).
const SECTIONS: [&str; 10] = [
    "Install",
    "The daemon",
    "First start",
    "Agents and shells",
    "Watch rules",
    "Projects",
    "Remote workspaces",
    "Windows",
    "Files",
    "Recovery",
];

/// What the README and `scry tui --help` each name (spec 022,
/// Documentation 1).
const SETUP: [&str; 8] = [
    "Ghostty",
    "kitty",
    "WezTerm",
    "iTerm2",
    "JetBrainsMono Nerd Font Mono",
    "extended-keys on",
    "set-clipboard on",
    "allow-passthrough on",
];

/// A command line found in a document: its line number and its words.
#[derive(Debug, PartialEq, Eq)]
struct Found {
    line: usize,
    words: Vec<String>,
}

/// A document of the repository.
fn read(path: &str) -> String {
    let file = repo_root().join(path);
    let text = std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
    // A Windows checkout may give the files CRLF.
    text.replace("\r\n", "\n")
}

/// Whether `line` opens or closes a fenced block.
fn fence(line: &str) -> bool {
    line.trim_start().starts_with("```")
}

/// The words of one shell line, quotes taken off, up to a comment.
fn words(text: &str) -> Vec<String> {
    let (mut words, mut word, mut quote, mut started) = (Vec::new(), String::new(), None, false);
    for c in text.chars() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => (quote, started) = (Some(c), true),
            (None, '#') if !started => break,
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, c) => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// The `scry` and `scryned` commands in one shell line: each command of a
/// pipeline or list, after any `NAME=value` assignments, whose program is
/// one of them.
fn commands(text: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    let all = words(text);
    for command in all.split(|word| matches!(word.as_str(), "|" | "||" | "&&" | ";")) {
        let rest: Vec<String> = command.iter().skip_while(|word| assignment(word)).cloned().collect();
        let program = rest.first().map(|word| word.strip_suffix(".exe").unwrap_or(word));
        if matches!(program, Some("scry" | "scryned")) {
            found.push(rest);
        }
    }
    found
}

/// `NAME=value`, a variable set for the command that follows.
fn assignment(word: &str) -> bool {
    word.split_once('=')
        .is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric()))
}

/// Every `scry` and `scryned` command line in `markdown`: each line of a
/// fenced block, and each inline code span outside them, a paragraph's
/// lines joined so a span may wrap. A span of the program's name alone
/// names the program; a fenced line of it alone runs it.
fn command_lines(markdown: &str) -> Vec<Found> {
    let mut found = Vec::new();
    let mut fenced = false;
    let mut paragraph: Vec<(usize, &str)> = Vec::new();
    for (n, line) in markdown.lines().enumerate() {
        let number = n + 1;
        if fence(line) {
            spans(&mut paragraph, &mut found);
            fenced = !fenced;
        } else if fenced {
            found.extend(commands(line).into_iter().map(|words| Found { line: number, words }));
        } else if line.trim().is_empty() {
            spans(&mut paragraph, &mut found);
        } else {
            paragraph.push((number, line));
        }
    }
    spans(&mut paragraph, &mut found);
    found
}

/// The commands in the inline code spans of `paragraph`, its lines joined,
/// each found at the paragraph's first line, but not a program's name
/// alone; it empties `paragraph`.
fn spans(paragraph: &mut Vec<(usize, &str)>, found: &mut Vec<Found>) {
    let Some(&(first, _)) = paragraph.first() else { return };
    let joined = paragraph.iter().map(|(_, text)| *text).collect::<Vec<_>>().join(" ");
    for (n, span) in joined.split('`').enumerate() {
        if n % 2 == 1 {
            let named = commands(span).into_iter().filter(|words| words.len() > 1);
            found.extend(named.map(|words| Found { line: first, words }));
        }
    }
    paragraph.clear();
}

/// Why `found` does not parse, or `None` when it does.
fn refused(found: &Found) -> Option<String> {
    let args: Vec<&str> = found.words.iter().skip(1).map(String::as_str).collect();
    let program = found.words[0].strip_suffix(".exe").unwrap_or(&found.words[0]);
    let result = match program {
        "scry" => scry::cli::parses(&args),
        _ => scryned::cli::parse(&args).map(|_| ()).map_err(|usage| usage.to_string()),
    };
    result.err()
}

/// Every command line in the document at `path` parses; it returns them.
fn every_command_parses(path: &str) -> Vec<Found> {
    let found = command_lines(&read(path));
    let wrong: Vec<String> = found
        .iter()
        .filter_map(|found| {
            refused(found).map(|why| format!("{path}:{}: {}\n{why}", found.line, found.words.join(" ")))
        })
        .collect();
    assert!(wrong.is_empty(), "command lines that do not parse:\n\n{}", wrong.join("\n\n"));
    found
}

/// Whether `text` calls something a prototype; the `prototypes/` folder
/// of trials is only named.
fn says_prototype(text: &str) -> bool {
    text.to_lowercase().replace("prototypes/", "").contains("prototype")
}

/// The extractor finds commands in fenced blocks and in inline code, a
/// wrapped span and a list included, and nothing else: not a program's
/// name in prose. A parser refuses a command that does not exist.
#[test]
fn the_extractor_finds_fenced_and_inline_command_lines() {
    let markdown = "\
Install `scry` and `scryned`, or `scry login
--ssh me@box`, and not `scripts/install.sh`.

```sh
scripts/install.sh --prefix ~/bin   # scry version here is a comment
SCRY_SSH=ssh scry --connection box tui && scryned version
scry frobnicate
scry
```

`scryned service frob` | `cargo test`
";
    let found = command_lines(markdown);
    let lines: Vec<(usize, String)> = found.iter().map(|found| (found.line, found.words.join(" "))).collect();
    assert_eq!(
        lines,
        [
            (1, "scry login --ssh me@box".to_string()),
            (6, "scry --connection box tui".to_string()),
            (6, "scryned version".to_string()),
            (7, "scry frobnicate".to_string()),
            (8, "scry".to_string()),
            (11, "scryned service frob".to_string()),
        ]
    );
    let refusals: Vec<bool> = found.iter().map(|found| refused(found).is_some()).collect();
    assert_eq!(refusals, [false, false, false, true, false, true]);
}

/// Spec acceptance 4: every command line in the README and the guide
/// parses, and each names enough of them that the check is not empty.
#[test]
fn every_command_line_in_the_readme_and_the_guide_parses() {
    let readme = every_command_parses("README.md");
    assert!(readme.iter().any(|found| found.words == ["scry"]), "the README says `scry` to start: {readme:?}");
    let guide = every_command_parses("docs/getting-started.md");
    let named = |program: &str, command: &str| {
        guide.iter().any(|found| found.words[0] == program && found.words.get(1).map(String::as_str) == Some(command))
    };
    for (program, command) in [("scryned", "service"), ("scry", "login"), ("scry", "report"), ("scry", "version")] {
        assert!(named(program, command), "the guide names `{program} {command}`");
    }
}

/// The guide's `toml` blocks, each a piece of the daemon's `settings.toml`
/// (Agents and shells, Watch rules), are settings the daemon takes: their
/// watch patterns compile, and the profiles have the fields they need.
#[test]
fn the_guides_settings_examples_are_settings_the_daemon_takes() {
    let guide = read("docs/getting-started.md");
    let (mut blocks, mut block): (Vec<String>, Option<String>) = (Vec::new(), None);
    for line in guide.lines() {
        match (&mut block, line.trim_start()) {
            (None, fenced) if fenced.starts_with("```toml") => block = Some(String::new()),
            (Some(_), "```") => blocks.extend(block.take()),
            (Some(text), _) => {
                text.push_str(line);
                text.push('\n');
            }
            (None, _) => {}
        }
    }
    assert_eq!(blocks.len(), 2, "a profile of your own and the tunnel");
    for text in blocks {
        let settings = scryned::settings::Settings::parse(&text).unwrap_or_else(|error| panic!("{error}\n{text}"));
        assert_eq!(settings.profiles.len(), 1, "{text}");
    }
}

/// Spec 022, Documentation 2: the guide's `##` sections are the ten, in
/// order, and the README links to it.
#[test]
fn the_guide_has_its_ten_sections_in_order_and_the_readme_links_it() {
    let guide = read("docs/getting-started.md");
    let mut fenced = false;
    let mut headings = Vec::new();
    for line in guide.lines() {
        if fence(line) {
            fenced = !fenced;
        } else if let Some(heading) = line.strip_prefix("## ").filter(|_| !fenced) {
            headings.push(heading.trim());
        }
    }
    assert_eq!(headings, SECTIONS);
    assert!(read("README.md").contains("](docs/getting-started.md)"), "the README links the guide");
    assert!(!says_prototype(&guide), "the guide calls nothing a prototype");
}

/// Spec 022, Documentation 1: the README and `scry tui --help` each name
/// the recommended setup, and neither calls `scry tui` a prototype.
#[test]
fn the_readme_and_tui_help_name_the_recommended_setup() {
    let help = output_within(Command::new(scry()).args(["tui", "--help"]), b"", Duration::from_secs(30))
        .unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(code(&help), 0, "scry tui --help");
    for (name, text) in [("README.md", read("README.md")), ("scry tui --help", out(&help))] {
        for named in SETUP {
            assert!(text.contains(named), "{name} names {named}:\n{text}");
        }
        assert!(!says_prototype(&text), "{name} calls nothing a prototype:\n{text}");
    }
}

/// 022 Phase 13, from walkthrough 17.7 step 6: the guide's Remote
/// workspaces says that `scry login` makes the new profile the current one
/// and names `scry use` after it to go back, and that a profile made on the
/// command line shows in a running `scry` only at its next start.
#[test]
fn remote_workspaces_says_login_makes_the_profile_current_and_when_scry_shows_it() {
    let guide = read("docs/getting-started.md");
    let section = guide.split("\n## Remote workspaces\n").nth(1).expect("the section");
    let section = section.split("\n## ").next().unwrap();
    let mut fenced = false;
    let mut prose = Vec::new();
    for line in section.lines() {
        if fence(line) {
            fenced = !fenced;
        } else if !fenced {
            prose.push(line.trim());
        }
    }
    let prose = prose.join(" ");
    let login = prose.find("`scry login` makes the new profile the current one").unwrap_or_else(|| panic!("{prose}"));
    assert!(prose[login..].contains("`scry use"), "`scry use` after it: {prose}");
    assert!(prose.contains("shows in a running `scry` only at its next start"), "{prose}");
}
