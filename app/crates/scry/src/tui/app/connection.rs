//! Connection updates: what the workspaces' connection workers report
//! changes the model, and after each draw the model brings the connections
//! in line with the views: attaching, detaching, focus, fitting and history.

use std::collections::BTreeSet;

use scryne_protocol::types::Id;

use super::{App, Effect, Overlay};
use crate::tui::host::{Open, Opened};
use crate::tui::layout::Role;
use crate::tui::link::Command;
use crate::tui::model::{Link, Message, Term as TermEvent, Update, Workspace};
use crate::tui::panels::{ProjectRef, Resource};
use crate::tui::sessions;
use crate::tui::terminal::Attach;

/// What a resize another client's control refused says. It is not
/// retried: Take control, then Fit, sizes the terminal here.
pub const REFUSED_RESIZE: &str = "Sized by another client · Take control";

/// What only connection updates use.
#[derive(Default)]
pub(super) struct Syncing {
    /// The terminal whose focus the daemon was told of.
    reported_focus: Option<(String, String)>,
    /// A deliberate resize happened: fit visible terminals after drawing.
    fit_pending: bool,
}

impl App {
    /// Applies one connection update.
    pub fn apply(&mut self, message: Message) {
        let Some(name) = self.workspaces.get(message.workspace).map(|workspace| workspace.name.clone()) else {
            return;
        };
        // A removed workspace's worker has stopped, and one shown again has
        // a new worker: what an older one said last is dropped.
        let workspace = &self.workspaces[message.workspace];
        if workspace.hidden || message.generation != workspace.generation {
            return;
        }
        match message.update {
            Update::Revoked(outcome) => self.revoked(message.workspace, outcome),
            Update::Terminal { session, event } => self.terminal_event(&name, session.as_str(), event),
            Update::Created { request, outcome } => self.created(request, outcome),
            Update::Project { request, work, outcome } => self.project_done(message.workspace, request, &work, outcome),
            Update::Session { request, work, outcome } => self.session_done(message.workspace, request, &work, outcome),
            Update::Detected(outcome) => self.detected(&name, &outcome),
            Update::Notice(text) => self.notice = Some(format!("{name}: {text}")),
            Update::Started => self.daemon_started(),
            Update::Read { request, outcome } => self.read_done(request, outcome),
            Update::Viewed { request, outcome } => self.viewed(request, outcome),
            Update::Diff { request, outcome } => self.diff_done(request, outcome),
            Update::File { file, news } => self.file_news(&name, &file, &news),
            Update::Saved { operation, outcome } => self.save_done(&name, &operation, outcome),
            Update::Earlier { operation, outcome, kept } => self.earlier(&name, &operation, outcome, kept),
            Update::Names { request, outcome } => self.names_done(request, outcome),
            Update::Probed { request, outcome } => self.probed(request, outcome),
            Update::Folders { request, first, outcome } => self.folders_done(request, first, outcome),
            Update::Job { id, news } => self.job_news(id, news),
            Update::Opened { open, outcome } => self.opened(message.workspace, *open, outcome),
            update => {
                let link = matches!(update, Update::Link(_));
                let settings = matches!(update, Update::Settings(_));
                let profiles = self.workspaces[message.workspace].profiles_seen;
                self.workspaces[message.workspace].apply(update, self.now);
                if link && self.workspaces[message.workspace].link != Link::Connected {
                    self.connection_lost(&name);
                }
                if self.workspaces[message.workspace].profiles_seen != profiles {
                    self.profiles_changed(&name);
                }
                if settings {
                    self.settings_changed(&name);
                }
            }
        }
    }

    /// How an Open in default app or Show in file manager ended on the
    /// workspace at `index`: a notice; for an executable item, a question
    /// whose Enter asks again with `allowExecutable`; with no desktop on
    /// the host, both disabled with the reason until the connection changes.
    fn opened(&mut self, index: usize, open: Open, outcome: Opened) {
        let name = self.workspaces[index].name.clone();
        match outcome {
            Opened::Done => self.notify(open.done()),
            Opened::Executable(why) => {
                let again = Open { allow_executable: true, ..open };
                let effect = Box::new(Effect::Link(index, Command::Open(Box::new(again))));
                self.open_overlay(Overlay::Confirm {
                    message: format!("{why}. Enter opens it · Esc cancels"), effect
                });
            }
            Opened::NoDesktop(why) => {
                self.notify(format!("{name}: {}", open.failed(&why)));
                self.workspaces[index].no_desktop = Some(why);
            }
            Opened::Failed(why) => self.notify(format!("{name}: {}", open.failed(&why))),
        }
    }

    /// The workspace `from` is called `to` now: its terminals, the sessions
    /// starting in it and the focus the daemon was told of follow.
    pub(in crate::tui) fn rename_keys(&mut self, from: &str, to: &str) {
        self.terms = std::mem::take(&mut self.terms)
            .into_iter()
            .map(|((workspace, session), term)| {
                ((if workspace == from { to.to_string() } else { workspace }, session), term)
            })
            .collect();
        if let Some((workspace, _)) = &mut self.syncing.reported_focus
            && workspace == from
        {
            to.clone_into(workspace);
        }
        for (workspace, ..) in self.creating.values_mut() {
            if workspace == from {
                to.clone_into(workspace);
            }
        }
    }

    /// Forgets the sessions asked for in a workspace that leaves the
    /// navigator: they open no view.
    pub(in crate::tui) fn forget_creating(&mut self, name: &str) {
        self.creating.retain(|_, (workspace, ..)| workspace != name);
    }

    /// A workspace's connection went: its attachments went with it.
    fn connection_lost(&mut self, name: &str) {
        for ((workspace, _), term) in &mut self.terms {
            if workspace == name && !matches!(term.attach, Attach::Ended) {
                term.attach = Attach::None;
                term.asked = None;
                term.fetching = None;
                if term.replica.is_some() {
                    term.stale = Some("the workspace is not connected".into());
                }
            }
        }
        if self.syncing.reported_focus.as_ref().is_some_and(|(workspace, _)| workspace == name) {
            self.syncing.reported_focus = None;
        }
        self.documents_lost(name);
        self.resumes_lost(name);
        self.saves_lost(name);
        self.folders_lost(name);
        let lost: Vec<u64> = self
            .creating
            .iter()
            .filter(|(_, (workspace, ..))| workspace == name)
            .map(|(request, _)| *request)
            .collect();
        for request in lost {
            self.creating.remove(&request);
            self.notice = Some(format!(
                "{name} went away while an agent or shell was starting; look in Projects before starting another"
            ));
        }
    }

    fn terminal_event(&mut self, workspace: &str, session: &str, event: TermEvent) {
        let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) else { return };
        match event {
            TermEvent::Attached { limitations, .. } => {
                term.limitations = limitations;
                if term.attach == Attach::None {
                    term.attach = Attach::Requested;
                }
            }
            TermEvent::Checkpoint(replica) => {
                term.replica = Some(*replica);
                term.attach = Attach::Ready;
                term.stale = None;
                term.renewed();
            }
            TermEvent::Output(updates) => {
                if let Some(replica) = &mut term.replica {
                    for update in &updates {
                        if let Err(broken) = replica.apply(update) {
                            // The worker attaches again for a new checkpoint.
                            term.stale = Some(broken.to_string());
                            term.attach = Attach::None;
                            break;
                        }
                    }
                }
            }
            TermEvent::Reset(reason) => {
                term.stale = Some(reason);
                term.attach = Attach::Requested;
            }
            TermEvent::Ended => {
                term.attach = Attach::Ended;
                term.stale = None;
            }
            TermEvent::Failed(reason) => {
                let label = self
                    .view_label(&Resource::Session { workspace: workspace.to_string(), session: session.to_string() });
                self.notify_after_started(format!("{label}: {reason}"));
                if let Some(term) = self.terms.get_mut(&(workspace.to_string(), session.to_string())) {
                    term.attach = Attach::Failed(reason);
                }
            }
            TermEvent::Notice(text) => self.notice = Some(text),
            TermEvent::History { from, rows, base } => {
                term.fetching = None;
                for (index, row) in (from..).zip(rows) {
                    term.older.insert(index, row);
                }
                term.floor = term.floor.max(base);
            }
            TermEvent::Occupied(_) => {
                term.asked = None;
                self.notice = Some(REFUSED_RESIZE.into());
            }
            TermEvent::ResizeFailed(reason) => {
                term.asked = None;
                self.notice = Some(reason);
            }
        }
    }

    /// A session asked for started, or did not.
    pub(in crate::tui) fn created(&mut self, request: u64, outcome: Result<scryne_protocol::types::Id, String>) {
        let Some((workspace, role, home)) = self.creating.remove(&request) else { return };
        match outcome {
            Ok(session) => {
                let resource = Resource::Session { workspace, session: session.as_str().to_string() };
                self.open_resource(resource, role, home, None);
                self.notice = Some("Started".into());
            }
            Err(reason) => {
                let kind = if role == Role::Agent { "agent" } else { "shell" };
                self.notice = Some(format!("Starting the {kind} failed: {reason}"));
            }
        }
    }

    /// A session asked for by request number: its view opens where `role`
    /// routes once the workspace starts it.
    pub(in crate::tui) fn expect_session(
        &mut self,
        request: u64,
        workspace: String,
        role: Role,
        home: Option<ProjectRef>,
    ) {
        self.creating.insert(request, (workspace, role, home));
    }

    /// The terminal window was resized: a deliberate resize, so the
    /// terminals shown fit their views after the next draw.
    pub fn resized(&mut self) {
        self.fit_after_draw();
    }

    /// A deliberate resize: the terminals shown fit their views after the
    /// next draw.
    pub(super) fn fit_after_draw(&mut self) {
        self.syncing.fit_pending = true;
    }

    /// A resize of a shown terminal to its view, when its screen is another
    /// size and no resize to that size is in flight.
    pub fn fit(&mut self, workspace: &str, session: &str) -> Option<Effect> {
        let resource = Resource::Session { workspace: workspace.to_string(), session: session.to_string() };
        let size = self.pane_size(&resource)?;
        let index = self.workspaces.iter().position(|space| space.name == workspace)?;
        let id = Id::new(session).ok()?;
        let term = self.terms.get_mut(&(workspace.to_string(), session.to_string()))?;
        if term.attach != Attach::Ready || term.size() == Some(size) || term.asked == Some(size) {
            return None;
        }
        term.asked = Some(size);
        Some(Effect::Link(index, Command::Resize { session: id, size }))
    }

    /// Brings connections in line with the views, after a draw: attaches
    /// session views of live workspaces, detaches closed ones, reports
    /// which terminal has focus, fits terminals after a deliberate resize
    /// and fetches history scrolled into. Nothing else resizes: focus,
    /// attaching, reconnecting, server sizes and automatic collapse never do.
    pub fn reconcile(&mut self) -> Vec<Effect> {
        let mut effects = std::mem::take(&mut self.queued);
        let wanted: BTreeSet<(String, String)> = self
            .panels
            .tabs
            .iter()
            .filter_map(|tab| match &tab.view {
                Resource::Session { workspace, session } => Some((workspace.clone(), session.clone())),
                _ => None,
            })
            .collect();
        let index_of = |workspaces: &[Workspace], name: &str| workspaces.iter().position(|space| space.name == name);
        let gone: Vec<(String, String)> = self.terms.keys().filter(|key| !wanted.contains(*key)).cloned().collect();
        for key in gone {
            let Some(term) = self.terms.remove(&key) else { continue };
            if self.syncing.reported_focus.as_ref() == Some(&key) {
                self.syncing.reported_focus = None;
            }
            if matches!(term.attach, Attach::Requested | Attach::Ready)
                && let Some(index) = index_of(&self.workspaces, &key.0)
                && let Ok(id) = Id::new(&key.1)
            {
                effects.push(Effect::Link(index, Command::Detach(id)));
            }
        }
        for key in wanted {
            let Some(index) = index_of(&self.workspaces, &key.0) else { continue };
            let Ok(id) = Id::new(&key.1) else { continue };
            let space = &self.workspaces[index];
            let Some(row) = space.row("session", &id).filter(|_| space.live()) else { continue };
            let gone = sessions::gone(row);
            let term = self.terms.entry(key).or_default();
            if gone {
                // Nothing to attach to; a screen shown before stays.
                term.attach = Attach::Ended;
                term.stale = None;
                continue;
            }
            if term.attach == Attach::None {
                term.attach = Attach::Requested;
                effects.push(Effect::Link(index, Command::Attach(id)));
            }
        }
        let focused = match self.focused_resource() {
            Some(Resource::Session { workspace, session }) => Some((workspace.clone(), session.clone())),
            _ => None,
        }
        .filter(|key| self.terms.get(key).is_some_and(|term| term.attach == Attach::Ready));
        if focused != self.syncing.reported_focus {
            for (key, now) in [(self.syncing.reported_focus.clone(), false), (focused.clone(), true)] {
                if let Some((workspace, session)) = key
                    && let Some(index) = index_of(&self.workspaces, &workspace)
                    && let Ok(id) = Id::new(&session)
                {
                    effects.push(Effect::Link(index, Command::Focus { session: id, focused: now }));
                }
            }
            self.syncing.reported_focus = focused;
        }
        let shown = self.shown_terminals();
        if std::mem::take(&mut self.syncing.fit_pending) {
            for (resource, _) in &shown {
                if let Resource::Session { workspace, session } = resource
                    && let Some(effect) = self.fit(workspace, session)
                {
                    effects.push(effect);
                }
            }
        }
        for (resource, body) in &shown {
            let Resource::Session { workspace, session } = resource else { continue };
            let Some(index) = index_of(&self.workspaces, workspace) else { continue };
            let Ok(id) = Id::new(session) else { continue };
            let Some(term) = self.terms.get_mut(&(workspace.clone(), session.clone())) else { continue };
            if term.attach != Attach::Ready {
                continue;
            }
            if let Some((from, limit)) = term.wanted(body.height) {
                term.fetching = Some(from);
                effects.push(Effect::Link(index, Command::Scrollback { session: id, from, limit }));
            }
        }
        self.reconcile_documents(&mut effects);
        self.reconcile_saves(&mut effects);
        self.reconcile_files(&mut effects);
        effects
    }
}
