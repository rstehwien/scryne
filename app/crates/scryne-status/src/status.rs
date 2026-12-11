//! A session's status (spec 006 R2): what its agent's reports, watch
//! patterns, typing, command boundaries and exit say it is doing. A pure
//! model: the session feeds it events with the time they happened, and
//! reads the status back.

use std::{
    collections::{BTreeMap, HashMap},
    time::{Duration, Instant},
};

use crate::osc::{Blocked, Report, ReportState};

/// How long after a 7501 report a watch pattern only sets unread.
pub const PATTERN_QUIET: Duration = Duration::from_mins(30);
/// The most 7501 records a session keeps.
pub const MAX_RECORDS: usize = 256;
/// A session becomes unread for one state and kind at most this often.
pub const UNREAD_ONCE_IN: Duration = Duration::from_secs(30);
/// Keyboard focus for this long reads a session.
pub const READ_AFTER: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    /// Nothing is known: a shell, or an agent that has not reported.
    Unknown,
    Working,
    NeedsPermission,
    NeedsInput,
    NeedsAuth,
    Done,
    Error,
    Idle,
    Exited,
}

impl Status {
    pub fn is_needs(self) -> bool {
        matches!(self, Self::NeedsPermission | Self::NeedsInput | Self::NeedsAuth)
    }

    pub fn needs(kind: Blocked) -> Self {
        match kind {
            Blocked::Permission => Self::NeedsPermission,
            Blocked::Input => Self::NeedsInput,
            Blocked::Auth => Self::NeedsAuth,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Working => "working",
            Self::NeedsPermission => "needs permission",
            Self::NeedsInput => "needs input",
            Self::NeedsAuth => "needs auth",
            Self::Done => "done",
            Self::Error => "error",
            Self::Idle => "idle",
            Self::Exited => "exited",
        }
    }
}

/// A status and where it came from, as the tab's tooltip words them:
/// `Needs permission (OSC 7501)`, `Done (inferred)`. `None` while nothing
/// is known.
pub fn describe(status: Status, source: Source) -> Option<String> {
    if status == Status::Unknown {
        return None;
    }
    let from = match source {
        Source::Shell => return Some(capitalized(status.label())),
        Source::Report => "OSC 7501",
        Source::Inferred => "inferred",
        Source::Pattern => "pattern",
        Source::Bell => "bell",
        Source::Command => "command",
        Source::Typing => "typing",
        Source::Exit => "exit",
        Source::Manual => "cleared by you",
    };
    Some(format!("{} ({from})", capitalized(status.label())))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Where a status came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The session's start, or its return to the shell.
    Shell,
    /// An OSC 7501 report.
    Report,
    /// `idle` right after `working`, with the owner having typed.
    Inferred,
    Pattern,
    Bell,
    /// A monitored command's end.
    Command,
    Typing,
    Exit,
    /// The owner dismissed or cleared it in the Inbox.
    Manual,
}

/// What made a session unread besides entering a status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Trigger {
    /// The status entered a needs-* status, `done`, `error` or `exited`.
    Entered,
    Bell,
    Pattern,
    Notification,
}

/// What the session was started as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    /// Started from an agent profile.
    pub agent: bool,
    /// The profile types a command into the shell.
    pub command: bool,
    /// The profile sets `monitor`.
    pub monitor: bool,
}

/// The state of one 7501 id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Record {
    Idle,
    Done,
    Working,
    Error,
    Blocked(Blocked),
}

impl Record {
    fn urgency(self) -> u8 {
        match self {
            Self::Idle => 0,
            Self::Done => 1,
            Self::Working => 2,
            Self::Error => 3,
            Self::Blocked(_) => 4,
        }
    }

    fn status(self) -> Status {
        match self {
            Self::Idle => Status::Idle,
            Self::Done => Status::Done,
            Self::Working => Status::Working,
            Self::Error => Status::Error,
            Self::Blocked(kind) => Status::needs(kind),
        }
    }
}

/// A status a watch pattern set, which Enter or its rule's `until` ends.
#[derive(Clone, Copy, Debug)]
struct Held {
    rule: usize,
    /// The status it replaced, and where that came from.
    replaced: Status,
    source: Source,
}

pub struct Model {
    setup: Setup,
    status: Status,
    source: Source,
    since: Instant,
    /// 7501 records by id, with a sequence number for their order and the
    /// report's `msg`.
    records: BTreeMap<String, (Record, u64, Option<String>)>,
    seq: u64,
    agent: bool,
    app: Option<String>,
    title: Option<String>,
    /// Counts the changes of `app` and `title`.
    identity_rev: u64,
    last_report: Option<Instant>,
    held: Option<Held>,
    /// The owner typed since the last 7501 `idle`.
    typed_since_idle: bool,
    typed_ever: bool,
    typed_in_command: bool,
    /// The command running now (OSC 3008 id).
    running: Option<String>,
    /// The command that made the session an agent.
    agent_command: Option<String>,
    /// An agent profile's `command` has not started yet.
    awaiting_command: bool,
    focused: bool,
    /// Since when it has had keyboard focus, while it has.
    focused_since: Option<Instant>,
    unread: bool,
    /// When each state and kind last made the session unread.
    last_unread: HashMap<(Status, Trigger), Instant>,
    exited: bool,
}

impl Model {
    pub fn new(setup: Setup, now: Instant) -> Self {
        Self {
            setup,
            status: Status::Unknown,
            source: Source::Shell,
            since: now,
            records: BTreeMap::new(),
            seq: 0,
            agent: setup.agent,
            app: None,
            title: None,
            identity_rev: 0,
            last_report: None,
            held: None,
            typed_since_idle: false,
            typed_ever: false,
            typed_in_command: false,
            running: None,
            agent_command: None,
            awaiting_command: setup.agent && setup.command,
            focused: false,
            focused_since: None,
            unread: false,
            last_unread: HashMap::new(),
            exited: false,
        }
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn source(&self) -> Source {
        self.source
    }

    /// A number that changes whenever `app` or `title` does, so that a caller
    /// can tell without comparing the strings.
    pub fn identity_revision(&self) -> u64 {
        self.identity_rev
    }

    /// When the status was entered.
    pub fn since(&self) -> Instant {
        self.since
    }

    /// Whether the session is an agent (R3.1).
    pub fn is_agent(&self) -> bool {
        self.agent
    }

    /// The `app` of the latest report that named one.
    pub fn app(&self) -> Option<&str> {
        self.app.as_deref()
    }

    /// The `title` of the latest report that gave one.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    fn enter(&mut self, status: Status, source: Source, now: Instant) {
        let entered = self.status != status;
        if entered {
            self.since = now;
        }
        self.status = status;
        self.source = source;
        if entered && (status.is_needs() || matches!(status, Status::Done | Status::Error | Status::Exited)) {
            self.mark_unread(Trigger::Entered, now);
        }
    }

    /// Whether something happened since the owner last looked.
    pub fn unread(&self) -> bool {
        self.unread
    }

    /// The session becomes unread, unless it has keyboard focus or this
    /// state and kind did so in the last 30 seconds.
    fn mark_unread(&mut self, trigger: Trigger, now: Instant) {
        let key = (self.status, trigger);
        let recent = self.last_unread.get(&key).is_some_and(|at| now.saturating_duration_since(*at) < UNREAD_ONCE_IN);
        if self.focused || recent {
            return;
        }
        self.last_unread.insert(key, now);
        self.unread = true;
    }

    /// How long until keyboard focus reads the session, if it is unread and
    /// has focus.
    pub fn read_due(&self, now: Instant) -> Option<Duration> {
        let since = self.focused_since.filter(|_| self.unread)?;
        Some((since + READ_AFTER).saturating_duration_since(now))
    }

    /// Reads the session when it has had keyboard focus for long enough.
    pub fn tick(&mut self, now: Instant) {
        if self.read_due(now) == Some(Duration::ZERO) {
            self.unread = false;
        }
    }

    /// The `msg` of the record shown, while a report set the status.
    pub fn msg(&self) -> Option<&str> {
        if !matches!(self.source, Source::Report | Source::Inferred) {
            return None;
        }
        self.shown_id().and_then(|id| self.records[&id].2.as_deref())
    }

    /// The owner looked (the Inbox's Mark read).
    pub fn mark_read(&mut self) {
        self.unread = false;
    }

    /// The owner dismissed a `done` or exit-0 session (spec 010 R4.3).
    pub fn dismiss(&mut self, now: Instant) {
        if matches!(self.status, Status::Done | Status::Exited) {
            self.set_by_owner(now);
        }
    }

    /// The owner cleared a needs-* or `error` session (spec 010 R4.4).
    pub fn clear(&mut self, now: Instant) {
        if self.status.is_needs() || self.status == Status::Error {
            self.set_by_owner(now);
        }
    }

    /// `idle`, as the owner set it: read, and no pattern holds it.
    fn set_by_owner(&mut self, now: Instant) {
        self.held = None;
        self.unread = false;
        self.enter(Status::Idle, Source::Manual, now);
    }

    /// The id of the record that shows: the most urgent, the latest of equals.
    fn shown_id(&self) -> Option<String> {
        self.records.iter().max_by_key(|(_, (record, seq, _))| (record.urgency(), *seq)).map(|(id, _)| id.clone())
    }

    pub fn report(&mut self, report: &Report, now: Instant) {
        if self.exited {
            return;
        }
        self.last_report = Some(now);
        self.agent = true;
        if self.agent_command.is_none() && !self.awaiting_command {
            self.agent_command = self.running.clone();
        }
        let before = self.shown_id();
        let record = match report.state {
            ReportState::Clear => {
                if report.id.is_empty() {
                    self.records.clear();
                } else {
                    self.records.remove(&report.id);
                }
                if self.records.is_empty() {
                    self.return_to_shell(now);
                } else if let Some(shown) = self.shown_id().filter(|shown| Some(shown) != before.as_ref()) {
                    self.show(self.records[&shown].0, now);
                }
                return;
            }
            ReportState::Idle => Record::Idle,
            ReportState::Working => Record::Working,
            ReportState::Done => Record::Done,
            ReportState::Error => Record::Error,
            ReportState::Blocked(kind) => Record::Blocked(kind),
        };
        if report.app.is_some() && report.app != self.app {
            self.app.clone_from(&report.app);
            self.identity_rev += 1;
        }
        if report.title.is_some() && report.title != self.title {
            self.title.clone_from(&report.title);
            self.identity_rev += 1;
        }
        if !self.records.contains_key(&report.id) && self.records.len() >= MAX_RECORDS {
            let least = self
                .records
                .iter()
                .min_by_key(|(_, (record, seq, _))| (record.urgency(), *seq))
                .map(|(id, _)| id.clone());
            if let Some(least) = least {
                self.records.remove(&least);
            }
        }
        self.seq += 1;
        self.records.insert(report.id.clone(), (record, self.seq, report.msg.clone()));
        let after = self.shown_id();
        // Any report ends a status a pattern set.
        let held = self.held.take().is_some();
        if (held || after.as_deref() == Some(report.id.as_str()) || after != before)
            && let Some(shown) = after
        {
            self.show(self.records[&shown].0, now);
        }
    }

    /// A desktop notification (OSC 9, 777 or 99): a report that the session
    /// needs input, with the notification's text, which also makes the
    /// session unread as a bell does.
    pub fn notify(&mut self, text: Option<&str>, now: Instant) {
        if self.exited {
            return;
        }
        let report = Report {
            state: ReportState::Blocked(Blocked::Input),
            app: None,
            id: String::new(),
            msg: text.map(str::to_string),
            title: None,
        };
        self.report(&report, now);
        self.mark_unread(Trigger::Notification, now);
    }

    /// OSC 9;4 progress: a report that the session is working.
    pub fn progress(&mut self, now: Instant) {
        let report = Report { state: ReportState::Working, app: None, id: String::new(), msg: None, title: None };
        self.report(&report, now);
    }

    /// The shown record's state becomes the session's status, as R2.1 allows.
    fn show(&mut self, shown: Record, now: Instant) {
        let next = shown.status();
        let current = self.status;
        let typed = next == Status::Idle && std::mem::take(&mut self.typed_since_idle);
        // Done and error are left only by typing, working or blocked.
        if matches!(current, Status::Done | Status::Error)
            && matches!(next, Status::Idle | Status::Done | Status::Error)
        {
            return;
        }
        if current == Status::Working && typed {
            self.enter(Status::Done, Source::Inferred, now);
        } else {
            self.enter(next, Source::Report, now);
        }
    }

    /// A watch rule's pattern matched a line, setting `state` (a needs-*).
    pub fn pattern(&mut self, rule: usize, state: Status, now: Instant) {
        if !self.exited {
            self.mark_unread(Trigger::Pattern, now);
        }
        let recent = self.last_report.is_some_and(|at| now.saturating_duration_since(at) < PATTERN_QUIET);
        if self.exited || recent || self.held.is_some() || !matches!(self.status, Status::Unknown | Status::Idle) {
            return;
        }
        self.held = Some(Held { rule, replaced: self.status, source: self.source });
        self.enter(state, Source::Pattern, now);
    }

    /// A watch rule's `until` pattern matched a line.
    pub fn until(&mut self, rule: usize, now: Instant) {
        if self.held.is_some_and(|held| held.rule == rule) {
            self.release(now);
        }
    }

    /// A pattern's status gives way to the one it replaced.
    fn release(&mut self, now: Instant) {
        if let Some(held) = self.held.take() {
            self.enter(held.replaced, held.source, now);
        }
    }

    /// The owner typed (key, IME or paste input); `enter` when it held a
    /// line break.
    pub fn typed(&mut self, enter: bool, now: Instant) {
        if self.exited {
            return;
        }
        self.typed_ever = true;
        self.typed_since_idle = true;
        self.typed_in_command = true;
        self.unread = false;
        if matches!(self.status, Status::Done | Status::Error) {
            self.enter(Status::Idle, Source::Typing, now);
        }
        if enter {
            self.release(now);
        }
    }

    pub fn bell(&mut self, now: Instant) {
        if self.exited {
            return;
        }
        if self.agent && self.status == Status::Unknown {
            self.enter(Status::Done, Source::Bell, now);
        }
        self.mark_unread(Trigger::Bell, now);
    }

    pub fn command_start(&mut self, id: &str, _now: Instant) {
        if self.exited {
            return;
        }
        self.running = Some(id.to_string());
        self.typed_in_command = false;
        if std::mem::take(&mut self.awaiting_command) {
            self.agent_command = Some(id.to_string());
        }
    }

    pub fn command_end(&mut self, id: &str, code: Option<i32>, now: Instant) {
        if self.exited {
            return;
        }
        let was_running = self.running.as_deref() == Some(id);
        if was_running {
            self.running = None;
        }
        if self.agent_command.as_deref() == Some(id) {
            self.return_to_shell(now);
        } else if was_running && self.setup.monitor && !self.focused {
            // Ctrl+C or a kill the owner sent is how a long command is
            // meant to end.
            let code = match code {
                Some(130 | 143) if self.typed_in_command => Some(0),
                other => other,
            };
            let status = if code == Some(0) { Status::Done } else { Status::Error };
            self.enter(status, Source::Command, now);
        }
    }

    /// The agent is back at the shell: nothing it reported holds any more.
    fn return_to_shell(&mut self, now: Instant) {
        self.records.clear();
        self.agent = false;
        self.agent_command = None;
        self.awaiting_command = false;
        self.held = None;
        if self.app.take().is_some() | self.title.take().is_some() {
            self.identity_rev += 1;
        }
        self.last_report = None;
        self.typed_since_idle = false;
        self.unread = false;
        self.enter(Status::Unknown, Source::Shell, now);
    }

    /// The PTY child exited with `code`, or was ended by `signal`.
    pub fn exited(&mut self, code: Option<i32>, signal: Option<i32>, now: Instant) {
        const SIGHUP: i32 = 1;
        const SIGINT: i32 = 2;
        const SIGTERM: i32 = 15;
        if self.exited {
            return;
        }
        self.exited = true;
        self.held = None;
        let failed = match (code, signal) {
            (_, Some(signal)) => !(matches!(signal, SIGHUP | SIGINT | SIGTERM) && self.typed_ever),
            (Some(code), None) => code != 0,
            (None, None) => false,
        };
        self.enter(if failed { Status::Error } else { Status::Exited }, Source::Exit, now);
    }

    /// The PTY child ended because the owner asked (End): an exit, never an
    /// error whatever its code or signal, and nothing unread, since the
    /// owner did it.
    pub fn ended(&mut self, now: Instant) {
        if self.exited {
            return;
        }
        self.exited = true;
        self.held = None;
        self.since = now;
        self.status = Status::Exited;
        self.source = Source::Exit;
        self.unread = false;
    }

    /// A line that starts an agent was typed (the relaunch banner's button):
    /// the session is an agent, and the next command it runs is the agent's.
    pub fn start_agent(&mut self) {
        if !self.exited {
            self.agent = true;
            self.agent_command = None;
            self.awaiting_command = true;
        }
    }

    /// Whether the session has keyboard focus in the active window.
    pub fn set_focused(&mut self, focused: bool, now: Instant) {
        if focused && !self.focused {
            self.focused_since = Some(now);
        } else if !focused {
            self.focused_since = None;
        }
        self.focused = focused;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct T {
        m: Model,
        now: Instant,
    }

    fn rep(state: ReportState, id: &str) -> Report {
        Report { state, app: None, id: id.into(), msg: None, title: None }
    }

    const WORKING: ReportState = ReportState::Working;
    const DONE: ReportState = ReportState::Done;
    const IDLE: ReportState = ReportState::Idle;
    const ERROR: ReportState = ReportState::Error;
    const CLEAR: ReportState = ReportState::Clear;
    const ASK: ReportState = ReportState::Blocked(Blocked::Input);

    impl T {
        fn new() -> Self {
            Self::with(Setup::default())
        }

        fn with(setup: Setup) -> Self {
            let now = Instant::now();
            Self { m: Model::new(setup, now), now }
        }

        fn agent() -> Self {
            Self::with(Setup { agent: true, ..Setup::default() })
        }

        fn monitor() -> Self {
            Self::with(Setup { monitor: true, ..Setup::default() })
        }

        fn wait(&mut self, secs: u64) -> &mut Self {
            self.now += Duration::from_secs(secs);
            self
        }

        fn report(&mut self, state: ReportState) -> &mut Self {
            self.report_id(state, "")
        }

        fn report_id(&mut self, state: ReportState, id: &str) -> &mut Self {
            self.m.report(&rep(state, id), self.now);
            self
        }

        fn type_text(&mut self) -> &mut Self {
            self.m.typed(false, self.now);
            self
        }

        fn enter(&mut self) -> &mut Self {
            self.m.typed(true, self.now);
            self
        }

        fn status(&self) -> Status {
            self.m.status()
        }
    }

    #[test]
    fn the_tooltip_words_a_status_with_its_source() {
        assert_eq!(describe(Status::NeedsPermission, Source::Report).as_deref(), Some("Needs permission (OSC 7501)"));
        assert_eq!(describe(Status::Done, Source::Inferred).as_deref(), Some("Done (inferred)"));
        assert_eq!(describe(Status::Done, Source::Report).as_deref(), Some("Done (OSC 7501)"));
        assert_eq!(describe(Status::NeedsAuth, Source::Pattern).as_deref(), Some("Needs auth (pattern)"));
        assert_eq!(describe(Status::Done, Source::Bell).as_deref(), Some("Done (bell)"));
        assert_eq!(describe(Status::Error, Source::Command).as_deref(), Some("Error (command)"));
        assert_eq!(describe(Status::Idle, Source::Typing).as_deref(), Some("Idle (typing)"));
        assert_eq!(describe(Status::Exited, Source::Exit).as_deref(), Some("Exited (exit)"));
        assert_eq!(describe(Status::Idle, Source::Shell).as_deref(), Some("Idle"));
        assert_eq!(describe(Status::Unknown, Source::Shell), None);
        assert_eq!(describe(Status::Idle, Source::Manual).as_deref(), Some("Idle (cleared by you)"));
    }

    #[test]
    fn a_session_starts_unknown_and_exited_is_final() {
        let mut t = T::new();
        assert_eq!((t.status(), t.m.source(), t.m.is_agent()), (Status::Unknown, Source::Shell, false));
        assert!(T::agent().m.is_agent());
        t.m.exited(Some(0), None, t.now);
        assert_eq!((t.status(), t.m.source()), (Status::Exited, Source::Exit));
        // Nothing after the exit changes it.
        t.report(WORKING).type_text();
        t.m.bell(t.now);
        assert_eq!(t.status(), Status::Exited);
    }

    #[test]
    fn each_report_enters_its_status_and_the_session_becomes_an_agent() {
        for (state, want) in [
            (WORKING, Status::Working),
            (ReportState::Blocked(Blocked::Permission), Status::NeedsPermission),
            (ASK, Status::NeedsInput),
            (ReportState::Blocked(Blocked::Auth), Status::NeedsAuth),
            (DONE, Status::Done),
            (ERROR, Status::Error),
            (IDLE, Status::Idle),
        ] {
            let mut t = T::new();
            t.report(state);
            assert_eq!((t.status(), t.m.source(), t.m.is_agent()), (want, Source::Report, true), "{state:?}");
        }
    }

    #[test]
    fn working_and_needs_are_left_by_any_report() {
        for left in [WORKING, ASK] {
            for next in [IDLE, DONE, ERROR, WORKING, ASK] {
                let mut t = T::new();
                t.report(left).report(next);
                let want = match next {
                    IDLE => Status::Idle,
                    DONE => Status::Done,
                    ERROR => Status::Error,
                    WORKING => Status::Working,
                    _ => Status::NeedsInput,
                };
                assert_eq!(t.status(), want, "{left:?} then {next:?}");
            }
        }
    }

    #[test]
    fn done_and_error_are_left_by_typing_or_working_or_blocked_only() {
        for held in [DONE, ERROR] {
            let was = if held == DONE { Status::Done } else { Status::Error };
            let mut t = T::new();
            t.report(held).report(IDLE).report(DONE).report(ERROR);
            assert_eq!(t.status(), was, "{held:?} stays through idle, done and error reports");
            t.type_text();
            assert_eq!((t.status(), t.m.source()), (Status::Idle, Source::Typing));
            let mut t = T::new();
            t.report(held).report(WORKING);
            assert_eq!(t.status(), Status::Working);
            let mut t = T::new();
            t.report(held).report(ASK);
            assert_eq!(t.status(), Status::NeedsInput);
        }
    }

    #[test]
    fn typing_changes_no_other_status() {
        for state in [WORKING, ASK, IDLE] {
            let mut t = T::new();
            t.report(state);
            let before = t.status();
            t.type_text().enter();
            assert_eq!(t.status(), before, "{state:?}");
        }
        let mut t = T::new();
        t.type_text().enter();
        assert_eq!(t.status(), Status::Unknown);
    }

    #[test]
    fn a_status_remembers_when_it_was_entered() {
        let mut t = T::new();
        let start = t.now;
        t.wait(5).report(WORKING);
        assert_eq!(t.m.since(), start + Duration::from_secs(5));
        t.wait(5).report(WORKING);
        assert_eq!(t.m.since(), start + Duration::from_secs(5), "the same status keeps its time");
        t.wait(5).report(DONE);
        assert_eq!(t.m.since(), start + Duration::from_secs(15));
    }

    #[test]
    fn records_are_per_id_and_the_most_urgent_shows() {
        let mut t = T::new();
        t.report_id(DONE, "a").report_id(WORKING, "b");
        assert_eq!(t.status(), Status::Working, "working outranks done");
        t.report_id(DONE, "b");
        assert_eq!(t.status(), Status::Done, "both done");
    }

    #[test]
    fn working_outranks_done_across_ids() {
        let mut t = T::new();
        t.report_id(WORKING, "main");
        t.report_id(DONE, "sub");
        assert_eq!(t.status(), Status::Working, "a finished subtask does not finish the session");
        t.report_id(DONE, "main");
        assert_eq!(t.status(), Status::Done);
        let mut t = T::new();
        t.report_id(WORKING, "main").report_id(ASK, "sub");
        assert_eq!(t.status(), Status::NeedsInput, "blocked outranks working");
        t.report_id(ERROR, "other");
        assert_eq!(t.status(), Status::NeedsInput, "and error");
        t.report_id(IDLE, "sub");
        assert_eq!(t.status(), Status::Error, "error outranks working once nothing is blocked");
    }

    #[test]
    fn a_clear_with_an_id_drops_that_record_and_without_one_all() {
        let mut t = T::new();
        t.report_id(WORKING, "a").report_id(ASK, "b");
        t.report_id(CLEAR, "b");
        assert_eq!(t.status(), Status::Working, "the next record shows");
        assert!(t.m.is_agent());
        t.report_id(CLEAR, "a");
        assert_eq!((t.status(), t.m.is_agent()), (Status::Unknown, false), "a clear leaving none returns to the shell");
        let mut t = T::new();
        t.report_id(WORKING, "a").report_id(DONE, "b").report(CLEAR);
        assert_eq!((t.status(), t.m.is_agent()), (Status::Unknown, false), "no id drops every record");
    }

    #[test]
    fn a_report_with_no_id_uses_the_empty_id() {
        let mut t = T::new();
        t.report(WORKING).report_id(WORKING, "x");
        t.report(DONE);
        assert_eq!(t.status(), Status::Working, "x still works");
        t.report_id(CLEAR, "x");
        assert_eq!(t.status(), Status::Done, "the empty id's done shows");
    }

    #[test]
    fn at_most_256_records_are_kept() {
        let mut t = T::new();
        for i in 0..MAX_RECORDS + 10 {
            t.report_id(IDLE, &i.to_string());
        }
        assert_eq!(t.m.records.len(), MAX_RECORDS);
        // A blocked record is kept over idle ones.
        t.report_id(ASK, "blocked");
        assert_eq!(t.m.records.len(), MAX_RECORDS);
        assert_eq!(t.status(), Status::NeedsInput);
    }

    #[test]
    fn the_identity_revision_changes_only_with_the_app_or_the_title() {
        let mut t = T::new();
        let start = t.m.identity_revision();
        t.report(WORKING).report(DONE);
        assert_eq!(t.m.identity_revision(), start, "reports that name nothing");
        let named = Report { app: Some("claude".into()), title: Some("A".into()), ..rep(IDLE, "") };
        t.m.report(&named, t.now);
        let after_name = t.m.identity_revision();
        assert_ne!(after_name, start);
        t.m.report(&named, t.now);
        assert_eq!(t.m.identity_revision(), after_name, "the same app and title again");
        t.m.report(&Report { title: Some("B".into()), ..named.clone() }, t.now);
        let after_title = t.m.identity_revision();
        assert_ne!(after_title, after_name);
        t.report(CLEAR);
        assert_ne!(t.m.identity_revision(), after_title, "returning to the shell drops them");
        let back = t.m.identity_revision();
        t.report(CLEAR);
        assert_eq!(t.m.identity_revision(), back, "nothing left to drop");
    }

    #[test]
    fn app_and_title_follow_the_reports() {
        let mut t = T::new();
        t.m.report(&Report { app: Some("claude".into()), title: Some("Fix the build".into()), ..rep(IDLE, "") }, t.now);
        assert_eq!((t.m.app(), t.m.title()), (Some("claude"), Some("Fix the build")));
        t.report(WORKING);
        assert_eq!((t.m.app(), t.m.title()), (Some("claude"), Some("Fix the build")), "a report with none keeps them");
        t.report(CLEAR);
        assert_eq!((t.m.app(), t.m.title()), (None, None), "returning to the shell drops them");
    }

    #[test]
    fn idle_after_working_is_done_when_the_owner_typed() {
        let mut t = T::new();
        t.report(IDLE).type_text().report(WORKING).report(IDLE);
        assert_eq!((t.status(), t.m.source()), (Status::Done, Source::Inferred));
    }

    #[test]
    fn typing_the_next_prompt_makes_the_next_idle_a_done_again() {
        let mut t = T::new();
        t.report(IDLE).type_text().report(WORKING).report(IDLE);
        t.type_text();
        assert_eq!(t.status(), Status::Idle, "typing leaves a done");
        t.report(WORKING).report(IDLE);
        assert_eq!((t.status(), t.m.source()), (Status::Done, Source::Inferred));
    }

    #[test]
    fn working_then_idle_with_no_typing_since_the_last_idle_stays_idle() {
        let mut t = T::new();
        t.report(IDLE).type_text().report(WORKING).report(IDLE);
        t.report(WORKING).report(IDLE);
        assert_eq!((t.status(), t.m.source()), (Status::Idle, Source::Report));
    }

    #[test]
    fn codex_at_start_gives_no_done() {
        // The owner typed `codex` and Enter, then Codex reports idle,
        // working, idle with no typing in between.
        let mut t = T::new();
        t.type_text().enter();
        t.report(IDLE).report(WORKING).report(IDLE);
        assert_eq!(t.status(), Status::Idle);
        assert_eq!(t.m.source(), Source::Report);
    }

    #[test]
    fn working_straight_to_idle_without_typing_stays_idle() {
        let mut t = T::new();
        t.report(WORKING).report(IDLE);
        assert_eq!(t.status(), Status::Idle);
    }

    #[test]
    fn the_inferred_done_is_the_sessions_not_a_records() {
        let mut t = T::new();
        t.report_id(IDLE, "main").type_text();
        t.report_id(WORKING, "main").report_id(WORKING, "sub");
        t.report_id(IDLE, "sub");
        assert_eq!(t.status(), Status::Working, "main still works, so the session does");
        t.report_id(IDLE, "main");
        assert_eq!((t.status(), t.m.source()), (Status::Done, Source::Inferred));
    }

    #[test]
    fn a_bell_in_an_unknown_agent_is_done() {
        let mut t = T::agent();
        t.m.bell(t.now);
        assert_eq!((t.status(), t.m.source()), (Status::Done, Source::Bell));
        let mut t = T::new();
        t.m.bell(t.now);
        assert_eq!(t.status(), Status::Unknown, "a shell's bell is not a status");
        let mut t = T::agent();
        t.report(WORKING);
        t.m.bell(t.now);
        assert_eq!(t.status(), Status::Working);
    }

    #[test]
    fn a_pattern_sets_a_status_from_unknown_or_idle() {
        let mut t = T::new();
        t.m.pattern(0, Status::NeedsAuth, t.now);
        assert_eq!((t.status(), t.m.source()), (Status::NeedsAuth, Source::Pattern));
        let mut t = T::new();
        t.report(IDLE);
        t.wait(31 * 60);
        t.m.pattern(0, Status::NeedsInput, t.now);
        assert_eq!(t.status(), Status::NeedsInput);
        // Not over working, done or an exit.
        for state in [WORKING, DONE, ERROR] {
            let mut t = T::new();
            t.report(state).wait(31 * 60);
            let before = t.status();
            t.m.pattern(0, Status::NeedsInput, t.now);
            assert_eq!(t.status(), before, "{state:?}");
        }
    }

    #[test]
    fn for_30_minutes_after_a_report_a_pattern_sets_no_status() {
        let mut t = T::new();
        t.report(IDLE).wait(29 * 60);
        t.m.pattern(0, Status::NeedsInput, t.now);
        assert_eq!(t.status(), Status::Idle);
        t.wait(2 * 60);
        t.m.pattern(0, Status::NeedsInput, t.now);
        assert_eq!(t.status(), Status::NeedsInput);
    }

    #[test]
    fn a_pattern_status_gives_way_on_enter_or_until_to_what_it_replaced() {
        let mut t = T::new();
        t.m.pattern(0, Status::NeedsAuth, t.now);
        t.type_text();
        assert_eq!(t.status(), Status::NeedsAuth, "only Enter ends it");
        t.enter();
        assert_eq!((t.status(), t.m.source()), (Status::Unknown, Source::Shell));

        let mut t = T::new();
        t.report(IDLE).wait(31 * 60);
        t.m.pattern(2, Status::NeedsInput, t.now);
        t.m.until(1, t.now);
        assert_eq!(t.status(), Status::NeedsInput, "another rule's until does not end it");
        t.m.until(2, t.now);
        assert_eq!(t.status(), Status::Idle);

        // `until` with no pattern status changes nothing.
        t.m.until(2, t.now);
        assert_eq!(t.status(), Status::Idle);
    }

    #[test]
    fn a_second_pattern_leaves_the_first_and_a_report_ends_it() {
        let mut t = T::new();
        t.m.pattern(0, Status::NeedsAuth, t.now);
        t.m.pattern(1, Status::NeedsInput, t.now);
        assert_eq!(t.status(), Status::NeedsAuth);
        t.m.until(1, t.now);
        assert_eq!(t.status(), Status::NeedsAuth);
        t.report(WORKING);
        assert_eq!(t.status(), Status::Working);
        t.report(IDLE).enter();
        assert_eq!(t.status(), Status::Idle, "Enter no longer has a pattern to end");
    }

    #[test]
    fn a_line_that_starts_an_agent_makes_the_next_command_its_own() {
        let mut t = T::new();
        t.m.start_agent();
        assert!(t.m.is_agent());
        t.m.command_start("resumed", t.now);
        t.report(IDLE);
        t.m.command_start("other", t.now);
        t.m.command_end("other", Some(0), t.now);
        assert!(t.m.is_agent());
        t.m.command_end("resumed", Some(0), t.now);
        assert!(!t.m.is_agent());
        // Not once it has exited.
        t.m.exited(Some(0), None, t.now);
        t.m.start_agent();
        assert!(!t.m.is_agent());
    }

    #[test]
    fn a_clear_leaving_none_returns_the_agent_to_the_shell() {
        let mut t = T::agent();
        t.report(WORKING).report(CLEAR);
        assert_eq!((t.status(), t.m.source(), t.m.is_agent()), (Status::Unknown, Source::Shell, false));
        // A later report makes it an agent again.
        t.report(IDLE);
        assert_eq!((t.status(), t.m.is_agent()), (Status::Idle, true));
    }

    #[test]
    fn the_command_that_made_it_an_agent_ending_returns_it_to_the_shell() {
        let mut t = T::new();
        t.m.command_start("c1", t.now);
        t.report(WORKING);
        t.m.command_end("c1", Some(0), t.now);
        assert_eq!((t.status(), t.m.is_agent()), (Status::Unknown, false));
        // A second agent run in the same shell.
        t.m.command_start("c2", t.now);
        t.report(IDLE);
        assert!(t.m.is_agent());
        t.m.command_end("c2", Some(0), t.now);
        assert_eq!((t.status(), t.m.is_agent()), (Status::Unknown, false));
    }

    #[test]
    fn another_commands_end_does_not_return_an_agent_to_the_shell() {
        let mut t = T::new();
        t.m.command_start("c1", t.now);
        t.report(WORKING);
        t.m.command_end("other", Some(0), t.now);
        assert_eq!((t.status(), t.m.is_agent()), (Status::Working, true));
    }

    #[test]
    fn a_profiles_command_is_the_agents_even_before_it_reports() {
        let mut t = T::with(Setup { agent: true, command: true, monitor: false });
        t.m.command_start("first", t.now);
        t.report(IDLE);
        t.m.command_start("second", t.now);
        t.m.command_end("second", Some(0), t.now);
        assert!(t.m.is_agent(), "only the first command is the profile's");
        t.m.command_end("first", Some(0), t.now);
        assert_eq!((t.status(), t.m.is_agent()), (Status::Unknown, false));

        // An agent profile that exits without ever reporting also returns.
        let mut t = T::with(Setup { agent: true, command: true, monitor: false });
        t.m.command_start("first", t.now);
        t.m.command_end("first", Some(1), t.now);
        assert_eq!((t.status(), t.m.is_agent()), (Status::Unknown, false));
    }

    #[test]
    fn the_thirty_minutes_start_again_after_a_return_to_the_shell() {
        let mut t = T::new();
        t.m.command_start("c", t.now);
        t.report(WORKING);
        t.m.command_end("c", Some(0), t.now);
        t.wait(60);
        t.m.pattern(0, Status::NeedsAuth, t.now);
        assert_eq!(t.status(), Status::NeedsAuth);
    }

    #[test]
    fn exits_by_code_and_signal() {
        let after = |code: Option<i32>, signal: Option<i32>, typed: bool| {
            let mut t = T::new();
            if typed {
                t.type_text();
            }
            t.m.exited(code, signal, t.now);
            t.status()
        };
        assert_eq!(after(Some(0), None, false), Status::Exited);
        assert_eq!(after(Some(1), None, false), Status::Error);
        assert_eq!(after(None, Some(9), true), Status::Error, "SIGKILL");
        assert_eq!(after(None, Some(11), true), Status::Error, "SIGSEGV");
        for signal in [1, 2, 15] {
            assert_eq!(after(None, Some(signal), false), Status::Error, "signal {signal} before the owner typed");
            assert_eq!(after(None, Some(signal), true), Status::Exited, "signal {signal} after");
        }
        assert_eq!(after(None, None, false), Status::Exited, "unknown is not an error");
        assert_eq!(after(Some(2), None, true), Status::Error, "a code is not excused by typing");
    }

    #[test]
    fn an_end_the_owner_asked_for_is_an_exit_and_unread_by_nobody() {
        for signal in [Some(1), Some(9), Some(15), None] {
            let mut t = T::new();
            t.report(DONE);
            assert!(t.m.unread());
            t.m.ended(t.now);
            t.m.exited(Some(1), signal, t.now);
            assert_eq!((t.status(), t.m.source(), t.m.unread()), (Status::Exited, Source::Exit, false), "{signal:?}");
        }
    }

    #[test]
    fn an_exit_ends_a_pattern_status_and_every_other() {
        for state in [WORKING, ASK, DONE, IDLE] {
            let mut t = T::new();
            t.report(state);
            t.m.exited(Some(0), None, t.now);
            assert_eq!(t.status(), Status::Exited, "{state:?}");
        }
        let mut t = T::new();
        t.m.pattern(0, Status::NeedsAuth, t.now);
        t.m.exited(Some(1), None, t.now);
        assert_eq!(t.status(), Status::Error);
    }

    fn run_command(t: &mut T, id: &str, code: Option<i32>) {
        t.m.command_start(id, t.now);
        t.m.command_end(id, code, t.now);
    }

    #[test]
    fn a_monitored_commands_end_gives_done_or_error() {
        let mut t = T::monitor();
        run_command(&mut t, "c1", Some(0));
        assert_eq!((t.status(), t.m.source()), (Status::Done, Source::Command));
        t.type_text();
        assert_eq!(t.status(), Status::Idle);
        run_command(&mut t, "c2", Some(1));
        assert_eq!((t.status(), t.m.source()), (Status::Error, Source::Command));
        run_command(&mut t, "c3", None);
        assert_eq!(t.status(), Status::Error, "no code is a failure");
        assert!(!t.m.is_agent(), "a monitored command is not an agent");
    }

    #[test]
    fn a_running_command_gives_no_status() {
        let mut t = T::monitor();
        t.m.command_start("c1", t.now);
        assert_eq!(t.status(), Status::Unknown);
    }

    #[test]
    fn monitor_gives_nothing_while_the_session_has_keyboard_focus() {
        let mut t = T::monitor();
        t.m.set_focused(true, t.now);
        run_command(&mut t, "c1", Some(0));
        assert_eq!(t.status(), Status::Unknown);
        t.m.set_focused(false, t.now);
        run_command(&mut t, "c2", Some(1));
        assert_eq!(t.status(), Status::Error);
    }

    #[test]
    fn without_monitor_a_commands_end_gives_nothing() {
        let mut t = T::new();
        run_command(&mut t, "c1", Some(1));
        assert_eq!(t.status(), Status::Unknown);
    }

    #[test]
    fn a_monitored_end_with_130_or_143_after_typing_counts_as_exit_0() {
        for code in [130, 143] {
            let mut t = T::monitor();
            t.m.command_start("c", t.now);
            t.type_text();
            t.m.command_end("c", Some(code), t.now);
            assert_eq!(t.status(), Status::Done, "{code} after typing");
            let mut t = T::monitor();
            t.type_text();
            t.m.command_start("c", t.now);
            t.m.command_end("c", Some(code), t.now);
            assert_eq!(t.status(), Status::Error, "{code}, with typing only before the command started");
        }
        let mut t = T::monitor();
        t.m.command_start("c", t.now);
        t.type_text();
        t.m.command_end("c", Some(2), t.now);
        assert_eq!(t.status(), Status::Error, "other codes are failures after typing too");
    }

    #[test]
    fn an_agents_command_is_not_monitored() {
        let mut t = T::with(Setup { agent: true, command: true, monitor: true });
        t.m.command_start("agent", t.now);
        t.report(WORKING);
        t.m.command_end("agent", Some(0), t.now);
        assert_eq!(t.status(), Status::Unknown, "the return to the shell, not a done");
        // A hand-typed agent in a monitored terminal.
        let mut t = T::monitor();
        t.m.command_start("c", t.now);
        t.report(WORKING);
        t.m.command_end("c", Some(0), t.now);
        assert_eq!(t.status(), Status::Unknown);
    }

    fn unread_after(setup: impl FnOnce(&mut T)) -> bool {
        let mut t = T::new();
        setup(&mut t);
        t.m.unread()
    }

    #[test]
    fn entering_a_needs_status_done_error_or_exited_makes_a_session_unread() {
        for kind in [Blocked::Permission, Blocked::Input, Blocked::Auth] {
            let unread = unread_after(|t| {
                t.report(ReportState::Blocked(kind));
            });
            assert!(unread, "{kind:?}");
        }
        assert!(unread_after(|t| {
            t.report(DONE);
        }));
        assert!(unread_after(|t| {
            t.report(ERROR);
        }));
        assert!(unread_after(|t| t.m.exited(Some(0), None, t.now)), "an exit 0");
        assert!(unread_after(|t| t.m.exited(Some(2), None, t.now)), "an abnormal exit");
        assert!(
            unread_after(|t| {
                t.report(WORKING).report(IDLE).type_text().report(WORKING).report(IDLE);
            }),
            "an inferred done"
        );
        for state in [WORKING, IDLE] {
            let read = unread_after(|t| {
                t.report(state);
            });
            assert!(!read, "{state:?}");
        }
        assert!(!unread_after(|_| {}));
        assert!(
            !unread_after(|t| {
                t.report_id(ASK, "a").type_text().report_id(ASK, "b");
            }),
            "staying in needs input enters nothing"
        );
    }

    #[test]
    fn a_needs_status_is_unread_once_in_30_seconds_and_never_while_focused() {
        let mut t = T::new();
        t.m.set_focused(true, t.now);
        t.report(ASK);
        assert!(!t.m.unread(), "focused");
        t.m.set_focused(false, t.now);
        t.report(WORKING).report(ASK);
        assert!(t.m.unread(), "focus gone");
        t.type_text().report(WORKING).wait(10).report(ASK);
        assert!(!t.m.unread(), "needs input again within 30 s");
        t.type_text().report(WORKING).wait(31).report(ASK);
        assert!(t.m.unread(), "30 s later it counts again");
    }

    #[test]
    fn a_notification_needs_input_with_its_text_and_makes_the_session_unread() {
        let mut t = T::new();
        t.m.notify(Some("Build finished"), t.now);
        assert_eq!(
            (t.status(), t.m.source(), t.m.msg(), t.m.unread()),
            (Status::NeedsInput, Source::Report, Some("Build finished"), true)
        );
        // Like a report, the next one replaces it.
        t.report(WORKING);
        assert_eq!((t.status(), t.m.msg()), (Status::Working, None));
        // A focused session does not become unread, and an exit is final.
        let mut t = T::new();
        t.m.set_focused(true, t.now);
        t.m.notify(None, t.now);
        assert_eq!((t.status(), t.m.unread()), (Status::NeedsInput, false));
        t.m.exited(Some(0), None, t.now);
        t.m.notify(Some("late"), t.now);
        assert_eq!(t.status(), Status::Exited);
    }

    #[test]
    fn progress_is_working_from_a_report() {
        let mut t = T::new();
        t.m.progress(t.now);
        assert_eq!((t.status(), t.m.source(), t.m.unread()), (Status::Working, Source::Report, false));
        t.m.notify(Some("Done?"), t.now);
        t.m.progress(t.now);
        assert_eq!(t.status(), Status::Working, "progress leaves a notification's status");
    }

    #[test]
    fn a_monitored_commands_end_makes_a_session_unread() {
        let mut t = T::monitor();
        run_command(&mut t, "c1", Some(0));
        assert!(t.m.unread());
    }

    #[test]
    fn a_session_with_keyboard_focus_never_becomes_unread() {
        let mut t = T::new();
        t.m.set_focused(true, t.now);
        t.report(DONE);
        t.m.bell(t.now);
        t.m.pattern(0, Status::NeedsInput, t.now);
        t.m.exited(Some(0), None, t.now);
        assert!(!t.m.unread());
        // Focus changed no status, and leaving it changes none.
        assert_eq!(t.status(), Status::Exited);
    }

    #[test]
    fn a_bell_or_pattern_makes_a_session_unread_whatever_its_status() {
        let mut t = T::new();
        t.m.bell(t.now);
        assert_eq!((t.m.unread(), t.status()), (true, Status::Unknown), "a shell's bell is unread, with no status");
        let mut t = T::new();
        t.report(WORKING).wait(1);
        t.m.pattern(0, Status::NeedsInput, t.now);
        assert_eq!(
            (t.m.unread(), t.status()),
            (true, Status::Working),
            "a pattern during a report's quiet time is unread only"
        );
        let mut t = T::new();
        t.m.pattern(0, Status::NeedsAuth, t.now);
        assert_eq!((t.m.unread(), t.status()), (true, Status::NeedsAuth));
        let mut t = T::agent();
        t.m.bell(t.now);
        assert_eq!((t.m.unread(), t.status()), (true, Status::Done));
    }

    #[test]
    fn a_state_and_kind_make_a_session_unread_once_in_30_seconds() {
        let mut t = T::new();
        t.report(DONE);
        assert!(t.m.unread());
        t.type_text();
        assert!(!t.m.unread(), "typing reads it");
        t.report(WORKING).wait(10).report(DONE);
        assert!(!t.m.unread(), "done again within 30 s");
        t.type_text().report(WORKING).report(ERROR);
        assert!(t.m.unread(), "another state counts on its own");
        t.type_text().report(WORKING).wait(31).report(DONE);
        assert!(t.m.unread(), "30 s later done counts again");

        let mut t = T::new();
        t.m.bell(t.now);
        t.type_text();
        t.wait(5);
        t.m.bell(t.now);
        assert!(!t.m.unread(), "a second bell within 30 s");
        t.m.pattern(0, Status::NeedsInput, t.now);
        assert!(t.m.unread(), "a pattern is its own kind");
        t.type_text().wait(31);
        t.m.bell(t.now);
        assert!(t.m.unread());
    }

    #[test]
    fn a_blocked_focus_does_not_use_up_the_30_seconds() {
        let mut t = T::new();
        t.m.set_focused(true, t.now);
        t.report(DONE);
        t.m.set_focused(false, t.now);
        t.type_text().report(WORKING).wait(2).report(DONE);
        assert!(t.m.unread(), "the first done was never unread");
    }

    #[test]
    fn keyboard_focus_reads_a_session_after_one_second() {
        let mut t = T::new();
        t.report(DONE);
        assert_eq!(t.m.read_due(t.now), None, "no focus, nothing due");
        t.m.set_focused(true, t.now);
        assert_eq!(t.m.read_due(t.now), Some(READ_AFTER));
        t.m.tick(t.now + Duration::from_millis(900));
        assert!(t.m.unread());
        assert_eq!(t.m.read_due(t.now + Duration::from_millis(900)), Some(Duration::from_millis(100)));
        t.m.tick(t.now + READ_AFTER);
        assert!(!t.m.unread());
        assert_eq!(t.status(), Status::Done, "reading changes no status");
        assert_eq!(t.m.read_due(t.now + READ_AFTER), None);
    }

    #[test]
    fn losing_focus_before_one_second_leaves_it_unread() {
        let mut t = T::new();
        t.report(DONE);
        t.m.set_focused(true, t.now);
        t.m.set_focused(false, t.now + Duration::from_millis(500));
        t.m.tick(t.now + Duration::from_secs(5));
        assert!(t.m.unread());
        // Focus again starts the second over.
        t.m.set_focused(true, t.now + Duration::from_secs(5));
        t.m.tick(t.now + Duration::from_millis(5500));
        assert!(t.m.unread());
        t.m.tick(t.now + Duration::from_secs(6));
        assert!(!t.m.unread());
    }

    #[test]
    fn focus_changes_no_status_and_needs_stays_through_focus() {
        let mut t = T::new();
        t.report(ReportState::Blocked(Blocked::Permission));
        t.m.set_focused(true, t.now);
        t.m.tick(t.now + Duration::from_secs(10));
        assert_eq!(t.status(), Status::NeedsPermission);
    }

    #[test]
    fn returning_to_the_shell_reads_a_session() {
        let mut t = T::new();
        t.report(DONE);
        t.report(CLEAR);
        assert!(!t.m.unread());
    }

    fn said(t: &mut T, state: ReportState, id: &str, msg: Option<&str>) {
        let report = Report { msg: msg.map(Into::into), ..rep(state, id) };
        t.m.report(&report, t.now);
    }

    #[test]
    fn the_shown_records_msg_is_kept() {
        let mut t = T::new();
        assert_eq!(t.m.msg(), None);
        said(&mut t, WORKING, "a", Some("Building"));
        said(&mut t, ASK, "b", Some("Allow rm?"));
        assert_eq!(t.m.msg(), Some("Allow rm?"), "the blocked record shows");
        said(&mut t, IDLE, "b", None);
        assert_eq!(t.m.msg(), Some("Building"), "a's record shows again, with its own msg");
        said(&mut t, WORKING, "a", None);
        assert_eq!(t.m.msg(), None, "a report with no msg replaces the record's");
    }

    #[test]
    fn a_msg_shows_only_while_a_report_set_the_status() {
        let mut t = T::agent();
        said(&mut t, ASK, "", Some("Allow rm?"));
        t.m.exited(Some(1), None, t.now);
        assert_eq!((t.status(), t.m.msg()), (Status::Error, None), "the exit set it");
        let mut t = T::agent();
        said(&mut t, WORKING, "", Some("Thinking"));
        t.type_text();
        said(&mut t, IDLE, "", Some("All tests pass"));
        assert_eq!((t.status(), t.m.source(), t.m.msg()), (Status::Done, Source::Inferred, Some("All tests pass")));
        t.type_text();
        assert_eq!((t.status(), t.m.msg()), (Status::Idle, None), "typing set it");
    }

    #[test]
    fn dismiss_sets_a_done_or_exit_0_session_idle_by_the_owner() {
        let mut t = T::agent();
        t.report(DONE);
        assert!(t.m.unread());
        t.m.dismiss(t.now);
        assert_eq!((t.status(), t.m.source(), t.m.unread()), (Status::Idle, Source::Manual, false));
        let mut t = T::new();
        t.m.exited(Some(0), None, t.now);
        t.m.dismiss(t.now);
        assert_eq!((t.status(), t.m.source(), t.m.unread()), (Status::Idle, Source::Manual, false));
        // Anything else stays as it is.
        for state in [WORKING, ASK, ERROR, IDLE] {
            let mut t = T::new();
            t.report(state);
            let before = (t.status(), t.m.source());
            t.m.dismiss(t.now);
            assert_eq!((t.status(), t.m.source()), before, "{state:?}");
        }
    }

    #[test]
    fn clear_sets_a_needs_or_error_session_idle_by_the_owner() {
        for state in [ReportState::Blocked(Blocked::Permission), ASK, ReportState::Blocked(Blocked::Auth), ERROR] {
            let mut t = T::new();
            t.report(state);
            t.m.clear(t.now);
            assert_eq!((t.status(), t.m.source(), t.m.unread()), (Status::Idle, Source::Manual, false), "{state:?}");
        }
        // An abnormal exit too.
        let mut t = T::new();
        t.m.exited(Some(2), None, t.now);
        t.m.clear(t.now);
        assert_eq!((t.status(), t.m.source()), (Status::Idle, Source::Manual));
        // Anything else stays as it is.
        for state in [WORKING, DONE, IDLE] {
            let mut t = T::new();
            t.report(state);
            let before = (t.status(), t.m.source());
            t.m.clear(t.now);
            assert_eq!((t.status(), t.m.source()), before, "{state:?}");
        }
    }

    #[test]
    fn a_cleared_pattern_status_does_not_come_back_on_enter() {
        let mut t = T::new();
        t.report(IDLE).wait(31 * 60);
        t.m.pattern(0, Status::NeedsAuth, t.now);
        t.m.clear(t.now);
        t.enter();
        assert_eq!((t.status(), t.m.source()), (Status::Idle, Source::Manual));
    }

    #[test]
    fn after_a_clear_the_next_report_sets_the_status_again() {
        let mut t = T::new();
        t.report(ASK);
        t.m.clear(t.now);
        t.report(ASK);
        assert_eq!((t.status(), t.m.source()), (Status::NeedsInput, Source::Report));
        t.m.clear(t.now);
        t.report(WORKING);
        assert_eq!(t.status(), Status::Working);
    }

    #[test]
    fn mark_read_reads_a_session_and_changes_no_status() {
        let mut t = T::new();
        t.report(DONE);
        t.m.mark_read();
        assert_eq!((t.status(), t.m.unread()), (Status::Done, false));
    }
}
