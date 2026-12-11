//! Adaptive summaries: what a project or workspace needs, counted the
//! design's way, and laid out to fit a width.
//!
//! Each category counts distinct resources. Needs input counts sessions
//! waiting for permission, authentication or an answer; Errors, sessions
//! with an unresolved failure; Finished, sessions with a retained
//! completion, unread ones apart; Changed files, unique files with staged,
//! unstaged or untracked changes; Review, repositories with commits not on
//! any upstream. A workspace counts each session and repository once, across
//! all of its projects. Anything not known, or not live, makes the summary
//! stale, never a clean zero.

use std::collections::BTreeSet;

use ratatui::text::{Line, Span};
use scryne_protocol::types::{Id, Row};
use serde_json::Value;

use super::glyphs::{Glyph, Glyphs, width};
use super::model::{Workspace, field};
use super::style::{Role, Styles};

/// Counts for one project or workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub input: usize,
    pub error: usize,
    pub finished_unread: usize,
    pub finished_read: usize,
    pub changed: usize,
    pub review: usize,
    pub running: usize,
    /// Some of it is unknown or not live.
    pub stale: bool,
    /// Nothing about it was ever known.
    pub unavailable: bool,
}

/// What an attention status counts as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    Input,
    Error,
    FinishedUnread,
    FinishedRead,
}

/// The need an attention row shows, if it shows one.
pub fn need(attention: &Row) -> Option<Need> {
    let unread = attention.value.get("unread").and_then(Value::as_bool) == Some(true);
    match field(attention, "status")? {
        "needsPermission" | "needsInput" | "needsAuth" => Some(Need::Input),
        "error" => Some(Need::Error),
        "done" | "exited" if unread => Some(Need::FinishedUnread),
        "done" | "exited" => Some(Need::FinishedRead),
        _ => None,
    }
}

/// The session ended because the owner asked (End, or Remove project's End
/// them), not by itself.
pub fn ended(session: &Row) -> bool {
    field(session, "state") == Some("exited")
        && session.value.get("exit").and_then(|exit| exit.get("reason")).and_then(Value::as_str) == Some("ended")
}

/// The glyph of a need.
pub fn need_glyph(need: Need) -> Glyph {
    match need {
        Need::Input => Glyph::Input,
        Need::Error => Glyph::Error,
        Need::FinishedUnread => Glyph::Finished,
        Need::FinishedRead => Glyph::FinishedRead,
    }
}

/// The word for what a session needs, as its row and the Attention panel
/// both say it: a completion of a session ended on purpose is `ended`.
pub fn word(need: Need, session: Option<&Row>) -> &'static str {
    match need {
        Need::Input => "input",
        Need::Error => "error",
        Need::FinishedUnread | Need::FinishedRead if session.is_some_and(ended) => "ended",
        Need::FinishedUnread | Need::FinishedRead => "done",
    }
}

fn tally<'a>(workspace: &Workspace, sessions: impl Iterator<Item = &'a Row>, repositories: &BTreeSet<Id>) -> Summary {
    let mut summary = Summary { stale: !workspace.live(), unavailable: !workspace.known(), ..Summary::default() };
    let mut seen = BTreeSet::new();
    for session in sessions {
        if !seen.insert(session.id.clone()) {
            continue;
        }
        if field(session, "state") == Some("running") {
            summary.running += 1;
        }
        match workspace.attention(&session.id).and_then(need) {
            Some(Need::Input) => summary.input += 1,
            Some(Need::Error) => summary.error += 1,
            Some(Need::FinishedUnread) => summary.finished_unread += 1,
            Some(Need::FinishedRead) => summary.finished_read += 1,
            None => {}
        }
    }
    for repository in repositories {
        match workspace.changes(repository) {
            Some(changes) => {
                summary.changed += changes.files.len();
                summary.stale |= changes.truncated;
            }
            None => summary.stale = true,
        }
        let ahead = workspace
            .row("repository", repository)
            .and_then(|row| row.value.get("ahead"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if ahead > 0 {
            summary.review += 1;
        }
    }
    summary
}

/// One project's summary.
pub fn for_project(workspace: &Workspace, project: &Id) -> Summary {
    let sessions = workspace.sessions_of(Some(project));
    tally(workspace, sessions.into_iter(), &workspace.repositories_of(project))
}

/// A workspace's summary: every session, and every repository its projects
/// use, each counted once.
pub fn for_workspace(workspace: &Workspace) -> Summary {
    let repositories: BTreeSet<Id> =
        workspace.projects().iter().flat_map(|project| workspace.repositories_of(&project.id)).collect();
    tally(workspace, workspace.rows_of("session"), &repositories)
}

/// One category of a summary, in its three forms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub glyph: Glyph,
    /// "4 changed files"
    pub wide: String,
    /// "4 files"
    pub short: String,
    /// The count beside the glyph: "4"; empty for a glyph alone.
    pub count: String,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn token(glyph: Glyph, n: usize, wide: String, short: String) -> Token {
    Token { glyph, wide, short, count: n.to_string() }
}

/// The tokens of a summary, input and errors first. Zero counts are left
/// out; staleness is a token of its own.
pub fn tokens(summary: &Summary) -> Vec<Token> {
    let mut tokens = Vec::new();
    let n = summary.input;
    if n > 0 {
        tokens.push(token(Glyph::Input, n, format!("{n} needs input"), format!("{n} input")));
    }
    let n = summary.error;
    if n > 0 {
        tokens.push(token(Glyph::Error, n, plural(n, "error", "errors"), format!("{n} error")));
    }
    let n = summary.changed;
    if n > 0 {
        tokens.push(token(Glyph::Changed, n, plural(n, "changed file", "changed files"), plural(n, "file", "files")));
    }
    let n = summary.finished_unread;
    if n > 0 {
        tokens.push(token(Glyph::Finished, n, format!("{n} finished, unread"), format!("{n} done*")));
    }
    let n = summary.finished_read;
    if n > 0 {
        tokens.push(token(Glyph::FinishedRead, n, format!("{n} finished"), format!("{n} done")));
    }
    let n = summary.review;
    if n > 0 {
        tokens.push(token(Glyph::Review, n, format!("{n} to review"), format!("{n} review")));
    }
    // Staleness keeps a word beside its glyph, so it never reads as a count.
    if summary.unavailable {
        tokens.push(Token {
            glyph: Glyph::Stale,
            wide: "State unavailable".into(),
            short: "unknown".into(),
            count: " unknown".into(),
        });
    } else if summary.stale {
        tokens.push(Token { glyph: Glyph::Stale, wide: "stale".into(), short: "stale".into(), count: " stale".into() });
    }
    tokens
}

/// How a token is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Wide,
    Short,
    Glyph,
}

/// The role reinforcing a glyph's shape.
pub fn role(glyph: Glyph) -> Role {
    match glyph {
        Glyph::Input => Role::AttentionInput,
        Glyph::Error => Role::AttentionError,
        Glyph::Finished => Role::AttentionFinished,
        Glyph::Running => Role::AttentionRunning,
        Glyph::Changed => Role::GitModified,
        Glyph::Review => Role::AttentionReview,
        Glyph::Stale => Role::AttentionStale,
        Glyph::Disconnected => Role::WorkspaceDisconnected,
        Glyph::FinishedRead => Role::TextMuted,
        _ => Role::Text,
    }
}

fn text(token: &Token, form: Form, glyphs: &Glyphs) -> String {
    match form {
        Form::Wide => token.wide.clone(),
        Form::Short => token.short.clone(),
        Form::Glyph => format!("{}{}", glyphs.get(token.glyph), token.count),
    }
}

fn separator(form: Form) -> &'static str {
    if form == Form::Glyph { " " } else { " · " }
}

fn spans(tokens: &[Token], form: Form, glyphs: &Glyphs, styles: &Styles) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(separator(form)));
        }
        spans.push(Span::styled(text(token, form, glyphs), styles.of(role(token.glyph))));
    }
    spans
}

fn joined_width(tokens: &[Token], form: Form, glyphs: &Glyphs) -> usize {
    let separators = tokens.len().saturating_sub(1) * width(separator(form));
    tokens.iter().map(|token| width(&text(token, form, glyphs))).sum::<usize>() + separators
}

/// The gap between a title and its tokens.
const GAP: &str = "   ";
/// The indent of a wrapped row, under the title.
const INDENT: &str = "  ";

/// A title and its tokens in `width` cells: on the title's row in the
/// widest form that fits, else wrapped onto further rows in the most compact
/// form the set has. Widths are measured in cells.
pub fn layout(
    title: Line<'static>,
    tokens: &[Token],
    glyphs: &Glyphs,
    width: usize,
    styles: &Styles,
) -> Vec<Line<'static>> {
    if tokens.is_empty() {
        return vec![title];
    }
    let forms: &[Form] =
        if glyphs.is_ascii() { &[Form::Wide, Form::Short] } else { &[Form::Wide, Form::Short, Form::Glyph] };
    let room = width.saturating_sub(title.width() + super::glyphs::width(GAP));
    for &form in forms {
        if joined_width(tokens, form, glyphs) <= room {
            let mut line = title;
            line.spans.push(Span::raw(GAP));
            line.spans.extend(spans(tokens, form, glyphs, styles));
            return vec![line];
        }
    }
    let form = *forms.last().expect("a set has forms");
    // Wrapped rows sit under the title's text, past its own indent.
    let lead = plain(&title).chars().take_while(|c| *c == ' ').count();
    let indent = format!("{}{INDENT}", " ".repeat(lead));
    let room = width.saturating_sub(super::glyphs::width(&indent));
    let mut lines = vec![title];
    let mut row: Vec<Token> = Vec::new();
    for token in tokens {
        let mut next = row.clone();
        next.push(token.clone());
        if !row.is_empty() && joined_width(&next, form, glyphs) > room {
            lines.push(wrapped(&indent, &row, form, glyphs, styles));
            row = vec![token.clone()];
        } else {
            row = next;
        }
    }
    lines.push(wrapped(&indent, &row, form, glyphs, styles));
    lines
}

fn wrapped(indent: &str, row: &[Token], form: Form, glyphs: &Glyphs, styles: &Styles) -> Line<'static> {
    let mut spans = vec![Span::raw(indent.to_string())];
    spans.extend(self::spans(row, form, glyphs, styles));
    Line::from(spans)
}

/// A line's text without styles, for tests and snapshots.
pub fn plain(line: &Line<'_>) -> String {
    line.spans.iter().map(|span| span.content.as_ref()).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Instant;

    use super::super::glyphs::GlyphSet;
    use super::super::model::fixtures::*;
    use super::super::model::{ChangedFile, Changes, Link, Update};
    use super::*;

    fn glyphs(set: GlyphSet) -> Glyphs {
        Glyphs::new(set, &BTreeMap::new()).0
    }

    fn file(path: &str, staged: bool, unstaged: bool) -> ChangedFile {
        ChangedFile { path: path.into(), status: "modified".into(), staged, unstaged }
    }

    /// Two projects sharing a repository, sessions in each and one in none.
    fn sample() -> Workspace {
        let now = Instant::now();
        let mut workspace = Workspace::new("alpha", id("w1"), true);
        workspace.apply(
            Update::Snapshot(vec![
                project("p1", "payments", &["r1"]),
                project("p2", "ledger", &["r1", "r2"]),
                root("r1", "/w/pay", Some("g1")),
                root("r2", "/w/ledger", Some("g2")),
                repository("g1", "r1", [2, 2, 1, 0], 1),
                repository("g2", "r2", [0; 4], 0),
                session("s1", Some("p1"), "running", "impl"),
                session("s22", Some("p1"), "running", "review"),
                session("s333", Some("p2"), "exited", "tests"),
                session("s4444", None, "running", "loose"),
                attention("s1", "needsPermission", true, true),
                attention("s22", "done", true, true),
                attention("s333", "exited", false, false),
                attention("s4444", "error", true, false),
            ]),
            now,
        );
        workspace.apply(Update::Link(Link::Connected), now);
        // One file staged and unstaged counts once.
        let changes = Changes {
            files: vec![
                file("a.md", true, true),
                file("b.md", true, false),
                file("c.md", false, true),
                file("new.md", false, false),
            ],
            truncated: false,
        };
        workspace.apply(Update::Repository { id: id("g1"), changes: Some(changes) }, now);
        workspace
    }

    #[test]
    fn projects_count_their_own_sessions_and_repositories() {
        let workspace = sample();
        let payments = for_project(&workspace, &id("p1"));
        assert_eq!(
            payments,
            Summary { input: 1, finished_unread: 1, changed: 4, review: 1, running: 2, ..Summary::default() }
        );
        let ledger = for_project(&workspace, &id("p2"));
        assert_eq!(ledger, Summary { finished_read: 1, changed: 4, review: 1, ..Summary::default() });
    }

    #[test]
    fn a_workspace_counts_shared_repositories_once_and_includes_loose_sessions() {
        let summary = for_workspace(&sample());
        assert_eq!(
            summary,
            Summary {
                input: 1,
                error: 1,
                finished_unread: 1,
                finished_read: 1,
                changed: 4,
                review: 1,
                running: 3,
                ..Summary::default()
            }
        );
    }

    #[test]
    fn unknown_or_disconnected_state_is_stale_never_zero() {
        let now = Instant::now();
        let mut fresh = Workspace::new("beta", id("w2"), false);
        let summary = for_workspace(&fresh);
        assert!(summary.stale && summary.unavailable);
        assert_eq!(plain_tokens(&summary), ["State unavailable"]);

        fresh.apply(
            Update::Snapshot(vec![
                project("p1", "x", &["r1"]),
                root("r1", "/x", Some("g1")),
                repository("g1", "r1", [1, 0, 0, 0], 0),
            ]),
            now,
        );
        fresh.apply(Update::Link(Link::Connected), now);
        let unread = for_project(&fresh, &id("p1"));
        assert!(unread.stale, "changed files not yet read");
        assert_eq!(plain_tokens(&unread), ["stale"]);

        let mut lost = sample();
        lost.apply(Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }), now);
        let summary = for_workspace(&lost);
        assert!(summary.stale && !summary.unavailable);
        assert_eq!(summary.input, 1, "the last known counts stay, marked stale");
        assert_eq!(plain_tokens(&summary).last().map(String::as_str), Some("stale"));
    }

    fn plain_tokens(summary: &Summary) -> Vec<String> {
        tokens(summary).into_iter().map(|token| token.wide).collect()
    }

    fn texts(title: &str, summary: &Summary, set: GlyphSet, width: usize) -> Vec<String> {
        let lines =
            layout(Line::from(title.to_string()), &tokens(summary), &glyphs(set), width, &Styles::terminal(false));
        lines.iter().map(plain).collect()
    }

    #[test]
    fn each_token_is_drawn_in_its_glyphs_role() {
        let summary = Summary { input: 1, error: 1, changed: 4, ..Summary::default() };
        let styles = Styles::terminal(true);
        let lines = layout(Line::from("p"), &tokens(&summary), &glyphs(GlyphSet::Unicode), 80, &styles);
        let style_of =
            |text: &str| lines[0].spans.iter().find(|span| span.content.contains(text)).map(|span| span.style);
        assert_eq!(style_of("needs input"), Some(styles.of(Role::AttentionInput)));
        assert_eq!(style_of("error"), Some(styles.of(Role::AttentionError)));
        assert_eq!(style_of("changed files"), Some(styles.of(Role::GitModified)));
        assert_eq!(role(Glyph::Disconnected), Role::WorkspaceDisconnected);
        assert_eq!(role(Glyph::Stale), Role::AttentionStale);
    }

    #[test]
    fn summaries_fall_back_from_words_to_glyphs_then_wrap() {
        let summary = Summary { input: 1, changed: 4, finished_unread: 2, ..Summary::default() };
        assert_eq!(
            texts("▸ payments", &summary, GlyphSet::Unicode, 80),
            ["▸ payments   1 needs input · 4 changed files · 2 finished, unread"]
        );
        assert_eq!(texts("▸ payments", &summary, GlyphSet::Unicode, 40), ["▸ payments   1 input · 4 files · 2 done*"]);
        assert_eq!(texts("▸ payments", &summary, GlyphSet::Unicode, 24), ["▸ payments   ?1 ±4 ●2"]);
        assert_eq!(texts("▸ payments", &summary, GlyphSet::Unicode, 12), ["▸ payments", "  ?1 ±4 ●2"]);
        assert_eq!(texts("▸ payments", &summary, GlyphSet::Unicode, 7), ["▸ payments", "  ?1 ±4", "  ●2"]);
        assert_eq!(
            texts("▸ payments", &summary, GlyphSet::Ascii, 24),
            ["▸ payments", "  1 input · 4 files", "  2 done*"]
        );
        assert_eq!(texts("    ▸ payments", &summary, GlyphSet::Unicode, 16), ["    ▸ payments", "      ?1 ±4 ●2"]);
    }

    #[test]
    fn layouts_measure_cells_not_characters() {
        let summary = Summary { input: 1, ..Summary::default() };
        // Five characters, ten cells.
        let title = "▸ 東京大阪";
        assert_eq!(width(title), 10);
        assert_eq!(texts(title, &summary, GlyphSet::Unicode, 15), ["▸ 東京大阪   ?1"]);
        assert_eq!(texts(title, &summary, GlyphSet::Unicode, 14), ["▸ 東京大阪", "  ?1"]);
        let nerd = texts("▸ p", &summary, GlyphSet::Nerd, 8);
        assert_eq!(nerd, ["▸ p   \u{f0b59}1"]);
        assert_eq!(width(&nerd[0]), 8);
    }
}
