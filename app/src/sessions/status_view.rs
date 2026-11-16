//! A session's status as its daemon reports it in `session.changed` (spec
//! 011 R9.4). The daemon keeps the status model; the UI reads this copy,
//! and applies the owner's own actions to it at once so the Inbox does not
//! wait a round trip. The daemon's next report replaces it.

use std::time::{Duration, Instant};

use scryne_protocol as protocol;

use super::status::{Setup, Source, Status};

/// What the indicators, the Inbox and the layout read of a session's status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusView {
    status: Status,
    source: Source,
    msg: Option<String>,
    app: Option<String>,
    title: Option<String>,
    agent: bool,
    unread: bool,
    since: Instant,
    identity_rev: u64,
}

impl StatusView {
    /// A session the daemon has not reported on yet.
    pub fn new(setup: Setup, now: Instant) -> Self {
        Self {
            status: Status::Unknown,
            source: Source::Shell,
            msg: None,
            app: None,
            title: None,
            agent: setup.agent,
            unread: false,
            since: now,
            identity_rev: 0,
        }
    }

    /// Takes the daemon's latest report, received at `now`.
    pub fn apply(&mut self, snapshot: &protocol::StatusSnapshot, now: Instant) {
        let status = status_of(snapshot.state);
        if status != self.status {
            self.since = now.checked_sub(Duration::from_millis(snapshot.age_ms)).unwrap_or(now);
        }
        if snapshot.app != self.app || snapshot.title != self.title {
            self.identity_rev += 1;
        }
        self.status = status;
        self.source = source_of(snapshot.source);
        self.msg.clone_from(&snapshot.msg);
        self.app.clone_from(&snapshot.app);
        self.title.clone_from(&snapshot.title);
        self.agent = snapshot.agent;
        self.unread = snapshot.unread;
    }

    pub fn status(&self) -> Status {
        self.status
    }

    pub fn source(&self) -> Source {
        self.source
    }

    /// A number that changes whenever `app` or `title` does.
    pub fn identity_revision(&self) -> u64 {
        self.identity_rev
    }

    /// When the status was entered.
    pub fn since(&self) -> Instant {
        self.since
    }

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

    /// The agent's message with the report shown.
    pub fn msg(&self) -> Option<&str> {
        self.msg.as_deref()
    }

    /// Whether something happened since the owner last looked.
    pub fn unread(&self) -> bool {
        self.unread
    }

    /// The owner looked.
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

    /// The banner's button typed the line that starts the agent again.
    pub fn start_agent(&mut self) {
        if self.status != Status::Exited {
            self.agent = true;
        }
    }

    /// The session ended without the daemon reporting an exit: it could
    /// not start, or the daemon no longer has it.
    pub fn ended(&mut self, now: Instant) {
        if self.status != Status::Exited {
            self.status = Status::Exited;
            self.source = Source::Exit;
            self.msg = None;
            self.since = now;
        }
    }

    fn set_by_owner(&mut self, now: Instant) {
        self.unread = false;
        if self.status != Status::Idle {
            self.since = now;
        }
        self.status = Status::Idle;
        self.source = Source::Manual;
        self.msg = None;
    }
}

fn status_of(status: protocol::Status) -> Status {
    match status {
        protocol::Status::Unknown => Status::Unknown,
        protocol::Status::Working => Status::Working,
        protocol::Status::NeedsPermission => Status::NeedsPermission,
        protocol::Status::NeedsInput => Status::NeedsInput,
        protocol::Status::NeedsAuth => Status::NeedsAuth,
        protocol::Status::Done => Status::Done,
        protocol::Status::Error => Status::Error,
        protocol::Status::Idle => Status::Idle,
        protocol::Status::Exited => Status::Exited,
    }
}

fn source_of(source: protocol::Source) -> Source {
    match source {
        protocol::Source::Shell => Source::Shell,
        protocol::Source::Report => Source::Report,
        protocol::Source::Inferred => Source::Inferred,
        protocol::Source::Pattern => Source::Pattern,
        protocol::Source::Bell => Source::Bell,
        protocol::Source::Command => Source::Command,
        protocol::Source::Typing => Source::Typing,
        protocol::Source::Exit => Source::Exit,
        protocol::Source::Manual => Source::Manual,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(state: protocol::Status, age_ms: u64) -> protocol::StatusSnapshot {
        protocol::StatusSnapshot {
            state,
            source: protocol::Source::Report,
            msg: Some("waiting".into()),
            app: Some("claude".into()),
            agent: true,
            unread: true,
            title: Some("fix the build".into()),
            age_ms,
        }
    }

    #[test]
    fn a_report_replaces_every_field_and_dates_the_status_by_its_age() {
        let now = Instant::now() + Duration::from_secs(60);
        let mut view = StatusView::new(Setup::default(), now);
        view.apply(&snapshot(protocol::Status::NeedsInput, 5_000), now);
        assert_eq!((view.status(), view.source()), (Status::NeedsInput, Source::Report));
        assert_eq!((view.msg(), view.app(), view.title()), (Some("waiting"), Some("claude"), Some("fix the build")));
        assert!(view.is_agent() && view.unread());
        assert_eq!(Some(view.since()), now.checked_sub(Duration::from_secs(5)));
    }

    #[test]
    fn the_same_status_keeps_when_it_was_entered() {
        let now = Instant::now() + Duration::from_secs(60);
        let mut view = StatusView::new(Setup::default(), now);
        view.apply(&snapshot(protocol::Status::Working, 0), now);
        view.apply(&snapshot(protocol::Status::Working, 1_000), now + Duration::from_secs(3));
        assert_eq!(view.since(), now, "a later report of the same status does not move it");
    }

    #[test]
    fn the_identity_revision_counts_changes_of_app_and_title() {
        let now = Instant::now();
        let mut view = StatusView::new(Setup::default(), now);
        let mut report = snapshot(protocol::Status::Working, 0);
        view.apply(&report, now);
        let first = view.identity_revision();
        view.apply(&report, now);
        assert_eq!(view.identity_revision(), first, "unchanged");
        report.title = Some("another task".into());
        view.apply(&report, now);
        assert_eq!(view.identity_revision(), first + 1);
    }

    #[test]
    fn the_owners_actions_apply_at_once_and_only_where_the_model_takes_them() {
        let now = Instant::now();
        let mut view = StatusView::new(Setup { agent: true, ..Setup::default() }, now);
        assert!(view.is_agent(), "an agent profile starts as an agent");
        view.apply(&snapshot(protocol::Status::NeedsInput, 0), now);
        view.dismiss(now);
        assert_eq!(view.status(), Status::NeedsInput, "dismiss is for done and exits");
        view.clear(now);
        assert_eq!((view.status(), view.source(), view.unread()), (Status::Idle, Source::Manual, false));
        view.apply(&snapshot(protocol::Status::Done, 0), now);
        view.clear(now);
        assert_eq!(view.status(), Status::Done, "clear is for needs-* and errors");
        view.mark_read();
        assert_eq!((view.status(), view.unread()), (Status::Done, false));
        view.dismiss(now);
        assert_eq!(view.status(), Status::Idle);
    }

    #[test]
    fn an_ended_session_shows_as_exited() {
        let now = Instant::now();
        let mut view = StatusView::new(Setup::default(), now);
        view.ended(now);
        assert_eq!((view.status(), view.source()), (Status::Exited, Source::Exit));
        view.start_agent();
        assert!(!view.is_agent(), "an ended session starts no agent");
    }
}
