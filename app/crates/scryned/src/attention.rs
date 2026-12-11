//! A session's attention (protocol "Attention"): the `scryne-status` model
//! fed by the session's output (OSC 7501 reports, desktop notifications,
//! progress, command boundaries, bells and watch rules), its input, its
//! clients' focus and its exit, and the `attention` row it produces.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use scryne_protocol::methods::{ReportKind, ReportState, SessionReport};
use scryne_protocol::rows::{AttentionSource, AttentionStatus, AttentionValue, WatchRule, WatchStatus, watch_bounds};
use scryne_protocol::types::{Exit, Id, Time};
use scryne_status::osc::{self, Blocked, Event, Scanner};
use scryne_status::status::{Model, Setup, Source, Status};
use scryne_status::watch::{self, LineWatcher, WatchHit, WatchState};

/// Reports' messages are cut to this many characters, as OSC 7501's are.
const MESSAGE_CHARS: usize = 200;

/// What a client does to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    MarkRead,
    /// `done` or `exited` becomes `idle`, by the owner.
    Dismiss,
    /// A `needs*` or `error` becomes `idle`, by the owner.
    Clear,
}

impl Action {
    /// Whether the action applies to a row with `status`.
    pub fn allows(self, status: AttentionStatus) -> bool {
        use AttentionStatus::{Done, Error, Exited, NeedsAuth, NeedsInput, NeedsPermission};
        match self {
            Self::MarkRead => true,
            Self::Dismiss => matches!(status, Done | Exited),
            Self::Clear => matches!(status, NeedsPermission | NeedsInput | NeedsAuth | Error),
        }
    }

    /// The action `attention.dismissAll` takes on a row with `status`.
    pub fn for_status(status: AttentionStatus) -> Option<Self> {
        [Self::Dismiss, Self::Clear].into_iter().find(|action| action.allows(status))
    }
}

/// Applies `action` to a stored row, for a session with no live model.
/// False when the row's status does not allow it.
pub fn act_on(value: &mut AttentionValue, action: Action, now_ms: u64) -> bool {
    if !action.allows(value.status) {
        return false;
    }
    value.unread = false;
    if action != Action::MarkRead {
        if value.status != AttentionStatus::Idle {
            value.since = Time::from_unix_millis(now_ms);
        }
        value.status = AttentionStatus::Idle;
        value.source = AttentionSource::Manual;
        value.message = None;
    }
    true
}

fn watch_state(status: WatchStatus) -> WatchState {
    match status {
        WatchStatus::NeedsPermission => WatchState::NeedsPermission,
        WatchStatus::NeedsInput => WatchState::NeedsInput,
        WatchStatus::NeedsAuth => WatchState::NeedsAuth,
    }
}

/// A session's rules as the matcher takes them, compiled within the
/// protocol's bounds. The error is the `-32602` message: it names the
/// pattern that does not compile.
pub fn compile(rules: &[WatchRule]) -> Result<Option<LineWatcher>, String> {
    if rules.len() > watch_bounds::RULES {
        return Err(format!("a session has at most {} watch rules", watch_bounds::RULES));
    }
    for rule in rules {
        let long = rule.label.as_ref().is_some_and(|label| label.len() > watch_bounds::LABEL_BYTES)
            || rule.pattern.len() > watch_bounds::PATTERN_BYTES
            || rule.until.as_ref().is_some_and(|until| until.len() > watch_bounds::PATTERN_BYTES);
        if long {
            return Err("a watch rule is over its byte bounds".into());
        }
    }
    if rules.is_empty() {
        return Ok(None);
    }
    let converted: Vec<watch::WatchRule> = rules
        .iter()
        .map(|rule| watch::WatchRule {
            pattern: rule.pattern.clone(),
            state: Some(watch_state(rule.status)),
            until: rule.until.clone(),
        })
        .collect();
    let limit = watch_bounds::COMPILED_BYTES;
    LineWatcher::with_limit(&converted, 0, limit).map(Some).map_err(|_| {
        let alone = |pattern: &String| watch::WatchRule { pattern: pattern.clone(), state: None, until: None };
        let failed = rules
            .iter()
            .flat_map(|rule| std::iter::once(&rule.pattern).chain(rule.until.as_ref()))
            .find(|pattern| LineWatcher::with_limit(&[alone(pattern)], 0, limit).is_err());
        match failed {
            Some(pattern) => format!("watch pattern {pattern} does not compile"),
            None => "watch patterns exceed 1 MiB compiled".into(),
        }
    })
}

/// A `session.report` as the OSC 7501 report it stands for. The protocol
/// crate already refused control characters and a long `app`.
pub fn report_of(params: &SessionReport) -> osc::Report {
    let state = match params.state {
        ReportState::Idle => osc::ReportState::Idle,
        ReportState::Working => osc::ReportState::Working,
        ReportState::Blocked => osc::ReportState::Blocked(match params.kind {
            Some(ReportKind::Permission) => Blocked::Permission,
            Some(ReportKind::Auth) => Blocked::Auth,
            Some(ReportKind::Question) | None => Blocked::Input,
        }),
        ReportState::Done => osc::ReportState::Done,
        ReportState::Error => osc::ReportState::Error,
        ReportState::Clear => osc::ReportState::Clear,
    };
    let text = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    osc::Report {
        state,
        app: text(&params.app),
        id: params.id.clone().unwrap_or_default(),
        msg: text(&params.message).map(|message| message.chars().take(MESSAGE_CHARS).collect()),
        title: text(&params.title),
    }
}

fn status(status: Status) -> AttentionStatus {
    match status {
        Status::Unknown => AttentionStatus::Unknown,
        Status::Working => AttentionStatus::Working,
        Status::NeedsPermission => AttentionStatus::NeedsPermission,
        Status::NeedsInput => AttentionStatus::NeedsInput,
        Status::NeedsAuth => AttentionStatus::NeedsAuth,
        Status::Done => AttentionStatus::Done,
        Status::Error => AttentionStatus::Error,
        Status::Idle => AttentionStatus::Idle,
        Status::Exited => AttentionStatus::Exited,
    }
}

fn source(source: Source) -> AttentionSource {
    match source {
        Source::Shell => AttentionSource::Shell,
        Source::Report => AttentionSource::Report,
        Source::Inferred => AttentionSource::Inferred,
        Source::Pattern => AttentionSource::Pattern,
        Source::Bell => AttentionSource::Bell,
        Source::Command => AttentionSource::Command,
        Source::Typing => AttentionSource::Typing,
        Source::Exit => AttentionSource::Exit,
        Source::Manual => AttentionSource::Manual,
    }
}

/// A signal's number from its name, for the model's exit rule: a hang-up,
/// interrupt or termination after typing is how a session is meant to end.
fn signal_number(name: &str) -> i32 {
    match name.trim_start_matches("SIG") {
        "HUP" => 1,
        "INT" => 2,
        "TERM" => 15,
        _ => 9,
    }
}

pub struct Attention {
    model: Model,
    scanner: Scanner,
    watcher: Option<LineWatcher>,
    /// The status each rule sets.
    statuses: Vec<Status>,
    /// Input writes so far: a line typed on is not tested.
    typed: u64,
    /// Attachments whose last report said focused.
    focused: HashSet<Id>,
    /// When the model last entered a status, and that time on the clock.
    since: (Instant, u64),
    /// The directory the program reported (OSC 7, or OSC 3008 once seen)
    /// since it was last taken.
    cwd: Option<PathBuf>,
}

impl Attention {
    pub fn new(setup: Setup, rules: &[WatchRule], now: Instant, now_ms: u64) -> Result<Self, String> {
        Ok(Self {
            model: Model::new(setup, now),
            scanner: Scanner::new(&crate::platform::host_name()),
            watcher: compile(rules)?,
            statuses: rules.iter().map(|rule| watch_state(rule.status).status()).collect(),
            typed: 0,
            focused: HashSet::new(),
            since: (now, now_ms),
            cwd: None,
        })
    }

    /// Output read from the PTY; returns what to answer it with.
    pub fn output(&mut self, bytes: &[u8], now: Instant) -> Vec<u8> {
        let mut events = Vec::new();
        self.scanner.feed(bytes, &mut events);
        let mut reply = Vec::new();
        for event in events {
            match event {
                Event::Query => reply.extend_from_slice(osc::QUERY_REPLY),
                Event::Report(report) => self.model.report(&report, now),
                Event::CommandStart { id } => self.model.command_start(&id, now),
                Event::CommandEnd { id, exit } => self.model.command_end(&id, exit.code, now),
                Event::Notification(text) => self.model.notify(text.as_deref(), now),
                Event::Progress => self.model.progress(now),
                Event::Cwd(path) => self.cwd = Some(path),
            }
        }
        let mut hits = Vec::new();
        if let Some(watcher) = &mut self.watcher {
            watcher.feed(bytes, self.typed, &mut hits);
        }
        self.hits(hits, now);
        reply
    }

    /// The directory the program last reported, once.
    pub fn take_cwd(&mut self) -> Option<PathBuf> {
        self.cwd.take()
    }

    /// The PTY has nothing more to read for now: a partial line is tested.
    pub fn idle(&mut self, now: Instant) {
        let mut hits = Vec::new();
        if let Some(watcher) = &mut self.watcher {
            watcher.idle(self.typed, &mut hits);
        }
        self.hits(hits, now);
    }

    fn hits(&mut self, hits: Vec<WatchHit>, now: Instant) {
        for hit in hits {
            match hit {
                WatchHit::Match { rule } => self.model.pattern(rule, self.statuses[rule], now),
                WatchHit::Until { rule } => self.model.until(rule, now),
            }
        }
    }

    /// Input from a client went to the terminal; `enter` when it held a
    /// line break.
    pub fn typed(&mut self, enter: bool, now: Instant) {
        self.typed += 1;
        self.model.typed(enter, now);
    }

    pub fn bell(&mut self, now: Instant) {
        self.model.bell(now);
    }

    /// The process exited; `requested` when a client ended it on purpose
    /// (`terminal.end`), which is never an error.
    pub fn exited(&mut self, code: Option<i32>, signal: Option<&str>, requested: bool, now: Instant) {
        if requested {
            self.model.ended(now);
        } else {
            self.model.exited(code, signal.map(signal_number), now);
        }
    }

    /// One attachment's focus report. False when it changes nothing for
    /// that attachment, and is ignored.
    pub fn focus(&mut self, attachment: &Id, focused: bool, now: Instant) -> bool {
        let changed = if focused { self.focused.insert(attachment.clone()) } else { self.focused.remove(attachment) };
        if changed {
            self.model.set_focused(!self.focused.is_empty(), now);
        }
        changed
    }

    /// An attachment went: its focus report goes with it.
    pub fn forget(&mut self, attachment: &Id, now: Instant) {
        self.focus(attachment, false, now);
    }

    pub fn is_focused(&self, attachment: &Id) -> bool {
        self.focused.contains(attachment)
    }

    /// How long until continuous focus reads the session.
    pub fn read_due(&self, now: Instant) -> Option<Duration> {
        self.model.read_due(now)
    }

    pub fn tick(&mut self, now: Instant) {
        self.model.tick(now);
    }

    pub fn report(&mut self, report: &osc::Report, now: Instant) {
        self.model.report(report, now);
    }

    /// A client's action; false when the status does not allow it.
    pub fn act(&mut self, action: Action, now: Instant) -> bool {
        if !action.allows(status(self.model.status())) {
            return false;
        }
        match action {
            Action::MarkRead => self.model.mark_read(),
            Action::Dismiss => self.model.dismiss(now),
            Action::Clear => self.model.clear(now),
        }
        true
    }

    /// The row value now.
    pub fn value(&mut self, session: &Id, exit: Option<&Exit>, now_ms: u64) -> AttentionValue {
        if self.model.since() != self.since.0 {
            self.since = (self.model.since(), now_ms);
        }
        AttentionValue {
            session_id: session.clone(),
            status: status(self.model.status()),
            source: source(self.model.source()),
            unread: self.model.unread(),
            is_agent: self.model.is_agent(),
            app: self.model.app().map(str::to_string),
            message: self.model.msg().map(str::to_string),
            since: Time::from_unix_millis(self.since.1),
            exit: exit.cloned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(pattern: &str, until: Option<&str>) -> WatchRule {
        WatchRule {
            label: None,
            pattern: pattern.into(),
            status: WatchStatus::NeedsInput,
            until: until.map(str::to_string),
        }
    }

    #[test]
    fn rules_are_bounded_and_the_failing_pattern_is_named() {
        assert!(compile(&[]).unwrap().is_none());
        assert!(compile(&[rule("Password:", Some("^ok$"))]).unwrap().is_some());
        assert_eq!(compile(&[rule("(unclosed", None)]).err().unwrap(), "watch pattern (unclosed does not compile");
        assert_eq!(compile(&[rule("x", Some("[z-a]"))]).err().unwrap(), "watch pattern [z-a] does not compile");
        let many: Vec<WatchRule> = (0..=watch_bounds::RULES).map(|_| rule("x", None)).collect();
        assert!(compile(&many).is_err());
        assert!(compile(&[rule(&"x".repeat(watch_bounds::PATTERN_BYTES + 1), None)]).is_err());
        // Each compiles alone; together they do not fit 1 MiB.
        let big: Vec<WatchRule> = (0..8).map(|n| rule(&format!(r"\w{{8}}{n}"), None)).collect();
        assert!(compile(&big[..1]).is_ok());
        assert_eq!(compile(&big).err().as_deref(), Some("watch patterns exceed 1 MiB compiled"));
    }

    #[test]
    fn stored_rows_are_dismissed_or_cleared_only_from_their_statuses() {
        let mut value = AttentionValue {
            session_id: Id::new("s").unwrap(),
            status: AttentionStatus::Exited,
            source: AttentionSource::Exit,
            unread: true,
            is_agent: false,
            app: None,
            message: None,
            since: Time::from_unix_millis(1),
            exit: None,
        };
        assert!(!act_on(&mut value, Action::Clear, 5));
        assert!(act_on(&mut value, Action::MarkRead, 5));
        assert_eq!((value.unread, value.status), (false, AttentionStatus::Exited));
        assert!(act_on(&mut value, Action::Dismiss, 5));
        assert_eq!(
            (value.status, value.source, value.since.unix_millis()),
            (AttentionStatus::Idle, AttentionSource::Manual, 5)
        );
        assert!(!act_on(&mut value, Action::Dismiss, 6));
    }

    #[test]
    fn focus_is_one_report_per_attachment_and_any_focuses_the_session() {
        let now = Instant::now();
        let mut attention = Attention::new(Setup::default(), &[], now, 0).unwrap();
        let (a, b) = (Id::new("a").unwrap(), Id::new("b").unwrap());
        assert!(attention.focus(&a, true, now));
        assert!(!attention.focus(&a, true, now), "a repeat changes nothing");
        assert!(attention.focus(&b, true, now));
        attention.forget(&a, now);
        assert!(attention.is_focused(&b) && !attention.is_focused(&a));
        attention.report(
            &osc::Report { state: osc::ReportState::Done, app: None, id: String::new(), msg: None, title: None },
            now,
        );
        assert!(!attention.value(&a, None, 0).unread, "b still focuses the session");
        assert!(!attention.focus(&a, false, now), "a has no report to clear");
    }
}
