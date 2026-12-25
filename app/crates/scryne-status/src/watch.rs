//! Watch rules (spec 006): output patterns that mark a session as needing
//! attention, and the [`LineWatcher`] that matches them against the lines a
//! session prints.

use serde::{Deserialize, Serialize};

use crate::status::Status;

/// An output pattern that marks the session as needing attention.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchRule {
    /// A regular expression matched against each output line.
    pub pattern: String,
    /// The status a match sets; `needs-input` when absent.
    pub state: Option<WatchState>,
    /// A regular expression that ends the status when a line matches it,
    /// as Enter does.
    pub until: Option<String>,
}

impl WatchRule {
    /// A rule with just a pattern.
    pub fn new(pattern: impl Into<String>) -> Self {
        Self { pattern: pattern.into(), state: None, until: None }
    }

    /// The status a match sets.
    pub fn status(&self) -> Status {
        self.state.unwrap_or(WatchState::NeedsInput).status()
    }
}

/// What a watch rule's match says the session needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WatchState {
    NeedsPermission,
    NeedsInput,
    NeedsAuth,
}

impl WatchState {
    pub fn status(self) -> Status {
        match self {
            Self::NeedsPermission => Status::NeedsPermission,
            Self::NeedsInput => Status::NeedsInput,
            Self::NeedsAuth => Status::NeedsAuth,
        }
    }
}

/// What a watch rule saw in a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchHit {
    /// The rule's pattern matched this line.
    Match { rule: usize },
    /// The rule's `until` pattern matched.
    Until { rule: usize },
}

/// Assembles lines from raw PTY output (escape sequences dropped, `\r`
/// without `\n` treated as an overwrite) and matches watch patterns.
///
/// A line is tested when its `\n` arrives and also, while still partial,
/// whenever output pauses (the reader drained the PTY), because real prompts
/// end without a newline: `user@host's password: `, `Proceed? (y/n) `. Each
/// line raises at most once, and ends each rule it matches once, until the
/// next newline.
///
/// Lines the person typed on are not tested: `typed` counts the writes to
/// the session, and once it has changed since a line started, that line is
/// the shell's echo of a command (or the person answering a prompt that
/// already raised), and the person is evidently present. This is a
/// heuristic: typing ahead while a program is still printing also marks the
/// line being printed as typed.
pub struct LineWatcher {
    /// Each rule's pattern, in rule order.
    patterns: regex::RegexSet,
    /// The `until` patterns of the rules that have one, and which rule each
    /// belongs to.
    untils: regex::RegexSet,
    until_rules: Vec<usize>,
    line: Vec<u8>,
    pending_cr: bool,
    state: EscState,
    /// The write count when the current line started.
    typed_at_start: u64,
    /// The current line already matched a pattern.
    fired: bool,
    /// The rules whose `until` the current line already matched.
    until_fired: Vec<usize>,
    /// Output arrived since the partial line was last tested.
    dirty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EscState {
    Ground,
    Esc,
    /// ESC followed by intermediates (0x20-0x2F), as in `ESC ( B`; ends at
    /// the final byte (0x30-0x7E).
    EscIntermediate,
    Csi,
    /// OSC/DCS/APC/PM/SOS string, ended by BEL or ST.
    Str,
}

const MAX_WATCH_LINE: usize = 4096;

impl LineWatcher {
    /// A watcher for `rules`, with `typed` writes made so far. Fails on a
    /// pattern that is not a regular expression.
    pub fn new(rules: &[WatchRule], typed: u64) -> Result<Self, regex::Error> {
        Self::with_limit(rules, typed, usize::MAX)
    }

    /// As [`Self::new`], with the patterns and the `until` patterns each
    /// compiled within `bytes / 2`, so that together they fit `bytes`.
    pub fn with_limit(rules: &[WatchRule], typed: u64, bytes: usize) -> Result<Self, regex::Error> {
        let untils: Vec<(usize, &str)> =
            rules.iter().enumerate().filter_map(|(rule, r)| Some((rule, r.until.as_deref()?))).collect();
        let set = |patterns: Vec<&str>| regex::RegexSetBuilder::new(patterns).size_limit(bytes / 2).build();
        Ok(Self {
            patterns: set(rules.iter().map(|rule| rule.pattern.as_str()).collect())?,
            untils: set(untils.iter().map(|(_, until)| *until).collect())?,
            until_rules: untils.iter().map(|(rule, _)| *rule).collect(),
            line: Vec::new(),
            pending_cr: false,
            state: EscState::Ground,
            typed_at_start: typed,
            fired: false,
            until_fired: Vec::new(),
            dirty: false,
        })
    }

    /// Output bytes, with the write count now. Hits go to `hits`.
    pub fn feed(&mut self, bytes: &[u8], typed: u64, hits: &mut Vec<WatchHit>) {
        for &b in bytes {
            self.state = match self.state {
                EscState::Ground => match b {
                    0x1b => EscState::Esc,
                    b'\n' => {
                        self.finish_line(typed, hits);
                        EscState::Ground
                    }
                    b'\r' => {
                        self.pending_cr = true;
                        EscState::Ground
                    }
                    0x08 => {
                        self.line.pop();
                        self.dirty = true;
                        EscState::Ground
                    }
                    0x00..=0x1f | 0x7f => EscState::Ground,
                    _ => {
                        if self.pending_cr {
                            self.line.clear();
                            self.pending_cr = false;
                        }
                        if self.line.len() < MAX_WATCH_LINE {
                            self.line.push(b);
                            self.dirty = true;
                        }
                        EscState::Ground
                    }
                },
                // In a string, ESC ends it: `ESC \` is ST, and anything else
                // starts another sequence.
                EscState::Esc => match b {
                    b'[' => EscState::Csi,
                    b']' | b'P' | b'_' | b'^' | b'X' => EscState::Str,
                    0x20..=0x2f => EscState::EscIntermediate,
                    0x1b => EscState::Esc,
                    _ => EscState::Ground,
                },
                EscState::EscIntermediate => match b {
                    0x1b => EscState::Esc,
                    // A final byte ends the sequence; CAN and SUB abort it.
                    0x30..=0x7e | 0x18 | 0x1a => EscState::Ground,
                    _ => EscState::EscIntermediate,
                },
                EscState::Csi => match b {
                    0x40..=0x7e | 0x18 | 0x1a => EscState::Ground,
                    0x1b => EscState::Esc,
                    _ => EscState::Csi,
                },
                EscState::Str => match b {
                    0x07 | 0x18 | 0x1a => EscState::Ground,
                    0x1b => EscState::Esc,
                    _ => EscState::Str,
                },
            };
        }
    }

    /// Output paused: test the partial line (a prompt waiting for input).
    pub fn idle(&mut self, typed: u64, hits: &mut Vec<WatchHit>) {
        if std::mem::take(&mut self.dirty) && !self.pending_cr {
            self.test_line(typed, hits);
        }
    }

    fn finish_line(&mut self, typed: u64, hits: &mut Vec<WatchHit>) {
        self.test_line(typed, hits);
        self.pending_cr = false;
        self.line.clear();
        self.fired = false;
        self.until_fired.clear();
        self.dirty = false;
        self.typed_at_start = typed;
    }

    fn test_line(&mut self, typed: u64, hits: &mut Vec<WatchHit>) {
        if self.line.is_empty() || typed != self.typed_at_start {
            return;
        }
        let text = String::from_utf8_lossy(&self.line);
        if !self.fired
            && let Some(rule) = self.patterns.matches(&text).iter().next()
        {
            self.fired = true;
            hits.push(WatchHit::Match { rule });
        }
        for ix in &self.untils.matches(&text) {
            let rule = self.until_rules[ix];
            if !self.until_fired.contains(&rule) {
                self.until_fired.push(rule);
                hits.push(WatchHit::Until { rule });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LineWatcher, WatchHit, WatchRule};

    struct Probe {
        watcher: LineWatcher,
        typed: u64,
        hits: Vec<WatchHit>,
    }

    impl Probe {
        fn new(patterns: &[&str]) -> Self {
            let rules: Vec<WatchRule> = patterns.iter().map(|pattern| WatchRule::new(*pattern)).collect();
            Self::with(&rules)
        }

        fn with(rules: &[WatchRule]) -> Self {
            Self { watcher: LineWatcher::new(rules, 0).unwrap(), typed: 0, hits: Vec::new() }
        }

        fn feed(&mut self, bytes: &[u8]) {
            self.watcher.feed(bytes, self.typed, &mut self.hits);
        }

        fn idle(&mut self) {
            self.watcher.idle(self.typed, &mut self.hits);
        }

        fn hits(&mut self) -> Vec<WatchHit> {
            std::mem::take(&mut self.hits)
        }

        /// The rules of the matches raised so far.
        fn take(&mut self) -> Vec<usize> {
            self.hits()
                .into_iter()
                .filter_map(|hit| match hit {
                    WatchHit::Match { rule } => Some(rule),
                    WatchHit::Until { .. } => None,
                })
                .collect()
        }

        fn typed(&mut self) {
            self.typed += 1;
        }
    }

    #[test]
    fn complete_lines_match() {
        let mut p = Probe::new(&["NEEDS_INPUT"]);
        p.feed(b"hello\r\nagent NEEDS_INPUT now\r\nbye\n");
        assert_eq!(p.take(), vec![0]);
    }

    #[test]
    fn partial_prompt_matches_when_output_pauses_once_per_line() {
        let mut p = Probe::new(&["[Pp]assword:"]);
        p.feed(b"user@host's pass");
        p.idle();
        assert_eq!(p.take(), [] as [usize; 0]);
        p.feed(b"word: ");
        p.idle();
        assert_eq!(p.take(), vec![0]);
        // Further pauses and the eventual newline do not raise it again.
        p.idle();
        p.feed(b"\x1b[0m");
        p.idle();
        p.feed(b"\r\n");
        assert_eq!(p.take(), [] as [usize; 0]);
        // The next line can raise again.
        p.feed(b"Password: ");
        p.idle();
        assert_eq!(p.take(), vec![0]);
    }

    #[test]
    fn typed_lines_are_not_tested() {
        let mut p = Probe::new(&["[Pp]assword:"]);
        // Prompt, then the person types a command containing the pattern.
        p.feed(b"$ ");
        p.idle();
        p.typed();
        p.feed(b"echo Password:");
        p.idle();
        p.feed(b"\r\n");
        assert!(p.take().is_empty(), "the shell's echo does not raise");
        // Program output on the next line does.
        p.feed(b"Password:\r\n");
        assert_eq!(p.take(), vec![0]);
    }

    #[test]
    fn escape_intermediates_are_skipped() {
        let mut p = Probe::new(&["^ready$"]);
        // `tput sgr0` emits ESC ( B; a charset designation must not leave a `B`.
        p.feed(b"\x1b(Bready\x1b(B\x1b[m\n");
        assert_eq!(p.take(), vec![0]);
        p.feed(b"\x1b)0\x1b#8ready\x1b%G\n");
        assert_eq!(p.take(), vec![0]);
    }

    #[test]
    fn an_interrupted_title_leaks_nothing_into_the_line() {
        let mut p = Probe::new(&["NEEDS_INPUT"]);
        // A title cut short by another: ESC ends the string and starts the
        // next sequence, whose text is a title too.
        p.feed(b"\x1b]0;one\x1b]0;NEEDS_INPUT\x07plain\n");
        assert_eq!(p.take(), [] as [usize; 0]);
        p.feed(b"\x1b]0;one\x1b[1mNEEDS_INPUT\n");
        assert_eq!(p.take(), vec![0], "text after a real sequence is the line's");
        let mut p = Probe::new(&["^ready$"]);
        // CAN and SUB abort a string or a sequence; what follows is text.
        p.feed(b"\x1b]0;one\x18ready\n\x1b[1\x1aready\n");
        assert_eq!(p.take(), vec![0, 0]);
    }

    #[test]
    fn a_line_that_ends_several_rules_ends_each() {
        let rule = |until: &str| WatchRule { pattern: "never".into(), state: None, until: Some(until.into()) };
        let mut p = Probe::with(&[rule("Welcome"), rule("back$")]);
        p.feed(b"Welcome back\n");
        assert_eq!(p.hits(), [WatchHit::Until { rule: 0 }, WatchHit::Until { rule: 1 }]);
        // Each ends once a line, though a partial line is tested again.
        p.feed(b"Welcome");
        p.idle();
        p.feed(b" back");
        p.idle();
        p.feed(b"\n");
        assert_eq!(p.hits(), [WatchHit::Until { rule: 0 }, WatchHit::Until { rule: 1 }]);
    }

    #[test]
    fn carriage_return_overwrites() {
        let mut p = Probe::new(&["^done$"]);
        p.feed(b"50%\r");
        p.idle();
        p.feed(b"done\n");
        assert_eq!(p.take(), vec![0]);
    }

    #[test]
    fn a_match_names_its_rule_and_an_until_line_is_its_own_hit() {
        let rules = [
            WatchRule::new("never"),
            WatchRule { pattern: "Password:".into(), state: None, until: Some("^Welcome".into()) },
            WatchRule { pattern: "other".into(), state: None, until: Some("^Bye".into()) },
        ];
        let mut p = Probe::with(&rules);
        p.feed(b"Password:\r\nWelcome back\r\nBye now\r\n");
        assert_eq!(p.hits(), [WatchHit::Match { rule: 1 }, WatchHit::Until { rule: 1 }, WatchHit::Until { rule: 2 }]);
        // A rule with `until` and no pattern match still ends on its line.
        p.feed(b"Welcome\n");
        assert_eq!(p.hits(), [WatchHit::Until { rule: 1 }]);
    }

    #[test]
    fn an_until_on_a_typed_line_does_not_count_and_one_line_ends_once() {
        let rules = [WatchRule { pattern: "x".into(), state: None, until: Some("done".into()) }];
        let mut p = Probe::with(&rules);
        p.feed(b"$ ");
        p.idle();
        p.typed();
        p.feed(b"echo done");
        p.idle();
        p.feed(b"\r\n");
        assert_eq!(p.hits(), [], "the shell's echo does not end it");
        p.feed(b"all done");
        p.idle();
        p.idle();
        p.feed(b"\r\n");
        assert_eq!(p.hits(), [WatchHit::Until { rule: 0 }], "a partial line ends it once");
    }

    #[test]
    fn patterns_over_the_compiled_size_limit_fail() {
        let rules = [WatchRule::new(r"\w{1000}")];
        assert!(LineWatcher::with_limit(&rules, 0, 1 << 20).is_err());
        assert!(LineWatcher::with_limit(&[WatchRule::new("Password:")], 0, 1 << 20).is_ok());
        let until = [WatchRule { pattern: "x".into(), state: None, until: Some(r"\w{1000}".into()) }];
        assert!(LineWatcher::with_limit(&until, 0, 1 << 20).is_err());
    }

    #[test]
    fn a_pattern_that_is_not_a_regex_fails_before_anything_starts() {
        assert!(LineWatcher::new(&[WatchRule::new("(")], 0).is_err());
        let bad = [WatchRule { pattern: "x".into(), state: None, until: Some("(".into()) }];
        assert!(LineWatcher::new(&bad, 0).is_err());
    }
}
