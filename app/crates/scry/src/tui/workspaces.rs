//! Add workspace… and Connect to this machine: one dialog asks for a route
//! (this machine, an SSH host, a Podman or Docker container, or a private
//! WSS URL) and a name, then logs in from inside `scry tui`. This machine
//! starts the local daemon when none answers and mints its token with
//! `scryned token new`, asking nothing; a container's token is minted over
//! `exec`; a WSS route takes its token secret in a masked field. An SSH
//! host's is minted over `ssh` in `BatchMode`; only when that run fails for
//! want of an answer (a host key, a password, a passphrase) does the event
//! loop suspend `scry tui` and run it again in the terminal ([`ask`]).
//!
//! The login is an [`Effect::AddWorkspace`] the event loop runs as a job
//! ([`log_in`], the only I/O here): the core of `scry login`
//! ([`run::sign_in`]), then the profile and secret stored ([`run::keep`]).
//! Its [`News`] comes back to the model: the new workspace, whose
//! connection worker the event loop starts, or the failure, which the
//! dialog shows with the values kept. A route that reaches a workspace
//! removed from the navigator shows it again instead, with no login.
//!
//! [`manage`] holds a workspace's own commands: Rename, Remove and Forget
//! and revoke….

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use scryne_protocol::types::Id;
use scryned::paths::Paths;

use super::app::{App, Effect, Hit, Overlay};
use super::editing::choice_dialog;
use super::glyphs::width;
use super::model::Workspace;
use super::navigator::Key;
use super::style::Role;
use crate::dirs::ClientDirs;
use crate::profiles::{Profile, Profiles, Route, Trust, valid_name};
use crate::run::{self, Attempt, Secret};
use crate::{native, route};

mod manage;

pub use self::manage::{Renaming, same_route};

/// How the new workspace is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    ThisMachine,
    Ssh,
    Podman,
    Docker,
    Wss,
}

impl Way {
    pub const ALL: [Self; 5] = [Self::ThisMachine, Self::Ssh, Self::Podman, Self::Docker, Self::Wss];

    pub fn label(self) -> &'static str {
        match self {
            Self::ThisMachine => "This machine",
            Self::Ssh => "SSH host",
            Self::Podman => "Podman",
            Self::Docker => "Docker",
            Self::Wss => "WSS URL",
        }
    }

    /// What the dialog says the route does.
    fn about(self) -> &'static str {
        match self {
            Self::ThisMachine => "Starts this machine's daemon if none runs and mints a token for it; asks nothing.",
            Self::Ssh => {
                "Runs `scry remote login` on the host over ssh, which mints a token there; asks in this terminal only \
                 when ssh needs a host key, password or passphrase answered."
            }
            Self::Podman | Self::Docker => {
                "Runs `scry remote login` in the container over exec, which mints a token there; asks nothing."
            }
            Self::Wss => "A daemon's private WSS listener; mint the token on its host with `scryned token new`.",
        }
    }
}

/// A row of the dialog that takes the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Route,
    Destination,
    Container,
    Scry,
    Url,
    Workspace,
    Trust,
    Secret,
    Name,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Self::Route => "Route",
            Self::Destination => "SSH host",
            Self::Container => "Container",
            Self::Scry => "Remote scry",
            Self::Url => "URL",
            Self::Workspace => "Workspace ID",
            Self::Trust => "Pin or CA",
            Self::Secret => "Token secret",
            Self::Name => "Name",
        }
    }

    /// What an empty field means, shown in it.
    fn hint(self) -> &'static str {
        match self {
            Self::Destination => "user@host",
            Self::Container => "the container's name",
            Self::Url => "wss://host:port/rpc",
            Self::Workspace => "the workspace ID the daemon serves",
            Self::Trust => "sha256:… pin, or a CA's PEM file; empty trusts the system's",
            Self::Secret => "from `scryned token new` on its host",
            Self::Route | Self::Scry | Self::Name => "",
        }
    }
}

/// The Add workspace… dialog: the route, what it needs, the name, and the
/// login under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub way: Way,
    pub destination: String,
    pub container: String,
    /// The `scry` program on the host or in the container.
    pub scry: String,
    pub url: String,
    pub workspace: String,
    pub trust: String,
    pub secret: String,
    pub name: String,
    /// The name was edited, so it no longer follows the route, even when
    /// erased.
    pub named: bool,
    pub focus: Field,
    /// Why the last attempt failed.
    pub reason: Option<String>,
    /// The login under way, by request number.
    pub running: Option<u64>,
}

impl Default for Dialog {
    fn default() -> Self {
        Self {
            way: Way::ThisMachine,
            destination: String::new(),
            container: String::new(),
            scry: "scry".into(),
            url: String::new(),
            workspace: String::new(),
            trust: String::new(),
            secret: String::new(),
            name: "local".into(),
            named: false,
            focus: Field::Route,
            reason: None,
            running: None,
        }
    }
}

impl Dialog {
    /// The rows that take the keys, top to bottom.
    pub fn fields(&self) -> Vec<Field> {
        let middle: &[Field] = match self.way {
            Way::ThisMachine => &[],
            Way::Ssh => &[Field::Destination, Field::Scry],
            Way::Podman | Way::Docker => &[Field::Container, Field::Scry],
            Way::Wss => &[Field::Url, Field::Workspace, Field::Trust, Field::Secret],
        };
        [&[Field::Route][..], middle, &[Field::Name]].concat()
    }

    fn text(&self, field: Field) -> &str {
        match field {
            Field::Route => self.way.label(),
            Field::Destination => &self.destination,
            Field::Container => &self.container,
            Field::Scry => &self.scry,
            Field::Url => &self.url,
            Field::Workspace => &self.workspace,
            Field::Trust => &self.trust,
            Field::Secret => &self.secret,
            Field::Name => &self.name,
        }
    }

    fn text_mut(&mut self, field: Field) -> Option<&mut String> {
        Some(match field {
            Field::Route => return None,
            Field::Destination => &mut self.destination,
            Field::Container => &mut self.container,
            Field::Scry => &mut self.scry,
            Field::Url => &mut self.url,
            Field::Workspace => &mut self.workspace,
            Field::Trust => &mut self.trust,
            Field::Secret => &mut self.secret,
            Field::Name => &mut self.name,
        })
    }

    /// The name the route gives, as `scry login` gives it.
    fn default_name(&self) -> String {
        match self.way {
            Way::ThisMachine => "local".into(),
            Way::Ssh if !self.destination.trim().is_empty() => route::default_name(self.destination.trim()),
            Way::Podman | Way::Docker if !self.container.trim().is_empty() => {
                route::default_name(self.container.trim())
            }
            Way::Wss => match native::host_port(self.url.trim()) {
                Some((host, _)) => route::default_name(&host),
                None => String::new(),
            },
            Way::Ssh | Way::Podman | Way::Docker => String::new(),
        }
    }

    /// The name follows the route until the user edits it.
    fn follow(&mut self) {
        if !self.named {
            self.name = self.default_name();
        }
    }

    /// Typed text goes into the focused field.
    fn type_text(&mut self, text: &str) {
        let field = self.focus;
        let Some(value) = self.text_mut(field) else { return };
        value.extend(text.chars().filter(|c| !c.is_control()));
        if field == Field::Name {
            self.named = true;
        }
        self.reason = None;
        self.follow();
    }

    fn backspace(&mut self) {
        let field = self.focus;
        let Some(value) = self.text_mut(field) else { return };
        value.pop();
        if field == Field::Name {
            self.named = true;
        }
        self.reason = None;
        self.follow();
    }

    /// The next or previous route, keeping every field's text.
    fn turn(&mut self, step: isize) {
        let at = Way::ALL.iter().position(|way| *way == self.way).unwrap_or(0);
        let count = Way::ALL.len();
        let next = (at + count).saturating_add_signed(step) % count;
        self.choose(Way::ALL[next]);
    }

    fn choose(&mut self, way: Way) {
        self.way = way;
        self.reason = None;
        self.follow();
    }

    fn step(&mut self, step: isize) {
        let fields = self.fields();
        let at = fields.iter().position(|field| *field == self.focus).unwrap_or(0);
        let count = fields.len();
        self.focus = fields[(at + count).saturating_add_signed(step) % count];
    }

    /// Pasted text goes into the focused field.
    pub fn paste(&mut self, text: &str) {
        self.type_text(text);
    }

    /// The route the values name, as far as typed: what a removed
    /// workspace is matched by, before anything else is checked.
    pub fn route(&self) -> Option<Route> {
        let scry = self.scry.trim().to_string();
        match self.way {
            Way::ThisMachine => Some(Route::Local),
            Way::Ssh => {
                let destination = self.destination.trim().to_string();
                (!destination.is_empty()).then_some(Route::Ssh { destination, scry })
            }
            Way::Podman | Way::Docker => {
                let container = self.container.trim().to_string();
                (!container.is_empty()).then(|| Route::Container {
                    engine: route::engine(self.way == Way::Podman),
                    container,
                    user: None,
                    scry,
                    published: None,
                })
            }
            Way::Wss => {
                let url = self.url.trim().to_string();
                (!url.is_empty()).then_some(Route::Wss { url })
            }
        }
    }

    /// The login the values ask for, or why they cannot: the name, and the
    /// attempt with any CA file left to read.
    pub fn login(&self, request: u64) -> Result<Login, String> {
        let name = self.name.trim().to_string();
        if !valid_name(&name) {
            return Err(format!("{name:?} is not a name: 1 to 64 letters, digits, `.`, `_` or `-`"));
        }
        let scry = self.scry.trim().to_string();
        let mut ca = None;
        let (route, workspace, trust, secret) = match self.way {
            Way::ThisMachine => (Route::Local, None, None, Secret::Mint),
            Way::Ssh => {
                let destination = self.destination.trim().to_string();
                route::operand("destination", &destination).map_err(|error| error.to_string())?;
                if scry.is_empty() {
                    return Err("give the path of scry on the host".into());
                }
                (Route::Ssh { destination, scry }, None, None, Secret::Mint)
            }
            Way::Podman | Way::Docker => {
                let container = self.container.trim().to_string();
                route::operand("container", &container).map_err(|error| error.to_string())?;
                if scry.is_empty() {
                    return Err("give the path of scry in the container".into());
                }
                let route = Route::Container {
                    engine: route::engine(self.way == Way::Podman),
                    container,
                    user: None,
                    scry,
                    published: None,
                };
                (route, None, None, Secret::Mint)
            }
            Way::Wss => {
                let url = self.url.trim().to_string();
                if native::host_port(&url).is_none() {
                    return Err("the URL is a daemon's wss://host:port/rpc".into());
                }
                let workspace = Id::new(self.workspace.trim())
                    .map_err(|_| "give the workspace ID the daemon serves".to_string())?;
                let typed = self.trust.trim();
                let pin = typed.strip_prefix("sha256:").unwrap_or(typed);
                let trust = if typed.is_empty() {
                    Trust::System
                } else if pin.len() == 64 && pin.bytes().all(|b| b.is_ascii_hexdigit()) {
                    run::trust(Some(typed), None).map_err(|error| error.to_string())?
                } else {
                    ca = Some(PathBuf::from(typed));
                    Trust::System
                };
                let secret = self.secret.trim();
                if secret.is_empty() {
                    return Err("give the token secret minted on the daemon's host".into());
                }
                (Route::Wss { url }, Some(workspace), Some(trust), Secret::Given(secret.to_string()))
            }
        };
        let label = format!("scry {name}");
        let attempt = Attempt { route, workspace, trust, label, secret, quiet: true };
        Ok(Login { request, name, attempt, ca, fetched: None })
    }
}

/// A login for the event loop to run: its request number, the new
/// workspace's name, the attempt, the CA file a WSS route trusts, read
/// when the login runs, and an SSH route's bootstrap once a run in the
/// terminal fetched it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login {
    pub request: u64,
    pub name: String,
    pub attempt: Attempt,
    pub ca: Option<PathBuf>,
    pub fetched: Option<route::Bootstrap>,
}

/// What a login job, or the local daemon's check, reports.
pub enum News {
    /// Logged in and stored: the profile, and its secret for the worker.
    Added {
        request: u64,
        name: String,
        profile: Profile,
        secret: String,
    },
    Failed {
        request: u64,
        message: String,
    },
    /// `ssh` in `BatchMode` failed where it would have asked: the event
    /// loop suspends `scry tui` and runs it in the terminal ([`ask`]).
    Asks {
        login: Box<Login>,
        /// Why the `BatchMode` run failed.
        message: String,
    },
    /// Whether a daemon on this machine answers, for the empty state.
    Local(bool),
}

/// How a login job ended short of a stored workspace.
enum Short {
    Failed(String),
    Asks(String),
}

/// Runs a login: a name no profile has, the core of `scry login`, then the
/// profile and secret stored. The profile becomes the current one only
/// when none is. An SSH route's bootstrap runs first in `BatchMode`; when
/// it fails for want of an answer, the news says so and nothing is stored.
pub async fn log_in(client: ClientDirs, daemon: Paths, login: Login) -> News {
    let Login { request, name, mut attempt, ca, fetched } = login.clone();
    let result = async {
        let profiles = Profiles::load(&client.config).map_err(|error| Short::Failed(format!("profiles: {error}")))?;
        if profiles.profiles.contains_key(&name) {
            return Err(Short::Failed(format!(
                "a connection profile named {name} exists already; choose another name"
            )));
        }
        if let Some(ca) = ca {
            attempt.trust = Some(run::trust(None, Some(&ca)).map_err(|error| Short::Failed(error.to_string()))?);
        }
        let fetched = match (fetched, &attempt.route) {
            (None, Route::Ssh { .. }) => {
                match route::bootstrap(&attempt.route, &attempt.label, true, route::Asking::Never).await {
                    Ok(bootstrap) => Some(bootstrap),
                    Err(refused) if refused.asks => return Err(Short::Asks(refused.message)),
                    Err(refused) => return Err(Short::Failed(refused.message)),
                }
            }
            (fetched, _) => fetched,
        };
        let failed = |error: run::Error| Short::Failed(error.to_string());
        let installation = run::installation(&client).map_err(failed)?;
        let signed = run::sign_in(&daemon, &installation, attempt, fetched).await.map_err(failed)?;
        run::keep(&client, &name, &signed, &installation, false).map_err(failed)?;
        Ok(signed)
    }
    .await;
    match result {
        Ok(signed) => News::Added { request, name, profile: signed.profile, secret: signed.secret },
        Err(Short::Failed(message)) => News::Failed { request, message },
        Err(Short::Asks(message)) => News::Asks { login: Box::new(login), message },
    }
}

/// What `scry tui` prints on the terminal it hands to `ssh`, before `ssh`
/// asks.
pub fn handing_over(login: &Login) -> String {
    let destination = match &login.attempt.route {
        Route::Ssh { destination, .. } => destination.as_str(),
        _ => "the host",
    };
    format!(
        "scry tui: ssh to {destination} asks before workspace {name} is added; answer it here.\n\
         scry tui returns when ssh ends.\n",
        name = login.name,
    )
}

/// What `scry tui` prints on the terminal it hands to `ssh` when Reconnect
/// of workspace `name`, over `route`, needs an answer.
pub fn reconnecting(name: &str, route: &Route) -> String {
    let destination = match route {
        Route::Ssh { destination, .. } => destination.as_str(),
        _ => "the host",
    };
    format!(
        "scry tui: ssh to {destination} asks before workspace {name} reconnects; answer it here.\n\
         scry tui returns when ssh has connected or ended.\n"
    )
}

/// Runs an SSH route's bootstrap again with the terminal as `ssh`'s, for
/// the event loop to call while `scry tui` is suspended: the login with
/// its bootstrap fetched, for [`log_in`] to finish, or why it failed.
pub async fn ask(login: Login) -> Result<Login, String> {
    let attempt = &login.attempt;
    let fetched = route::bootstrap(&attempt.route, &attempt.label, true, route::Asking::Suspended)
        .await
        .map_err(|refused| refused.message)?;
    Ok(Login { fetched: Some(fetched), ..login })
}

impl App {
    /// Add workspace…: the dialog, on this machine.
    pub(super) fn add_workspace_dialog(&mut self) {
        let dialog = Dialog { name: self.free_name("local"), ..Dialog::default() };
        self.open_overlay(Overlay::Workspace(Box::new(dialog)));
    }

    /// Connect to this machine: Add workspace… for this machine at once,
    /// with no dialog.
    pub(super) fn connect_this_machine(&mut self) -> Vec<Effect> {
        if let Some(index) = self.hidden_reached_by(&Route::Local) {
            return self.show_workspace(index);
        }
        if let Some(workspace) = self.workspaces().iter().find(|workspace| workspace.local && !workspace.hidden) {
            let name = workspace.name.clone();
            self.notify(format!("This machine is already the workspace {name}"));
            return Vec::new();
        }
        let dialog = Dialog { name: self.free_name("local"), ..Dialog::default() };
        let request = self.new_request();
        match dialog.login(request) {
            Ok(login) => {
                self.notify(format!("Connecting to this machine as {}…", login.name));
                vec![Effect::AddWorkspace(Box::new(login))]
            }
            Err(reason) => {
                self.notify(format!("Connect to this machine: {reason}"));
                Vec::new()
            }
        }
    }

    /// `base`, or `base-2` and on when a workspace has it: one of the
    /// first workspaces-and-one names is free.
    fn free_name(&self, base: &str) -> String {
        let taken = |name: &str| self.workspace(name).is_some();
        if !taken(base) {
            return base.to_string();
        }
        let count = self.workspaces().len();
        (2..=count + 1).map(|n| format!("{base}-{n}")).find(|name| !taken(name)).unwrap_or_default()
    }

    fn keep_workspace_dialog(&mut self, dialog: Dialog) -> Vec<Effect> {
        self.open_overlay(Overlay::Workspace(Box::new(dialog)));
        Vec::new()
    }

    pub(super) fn workspace_key(&mut self, mut dialog: Dialog, key: KeyEvent) -> Vec<Effect> {
        let typing = !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            // The login under way carries on; its outcome is told.
            KeyCode::Esc => return Vec::new(),
            KeyCode::Enter => return self.submit_workspace(dialog),
            KeyCode::Tab | KeyCode::Down => dialog.step(1),
            KeyCode::BackTab | KeyCode::Up => dialog.step(-1),
            KeyCode::Left if dialog.focus == Field::Route => dialog.turn(-1),
            KeyCode::Right if dialog.focus == Field::Route => dialog.turn(1),
            KeyCode::Backspace => dialog.backspace(),
            KeyCode::Char(c) if typing => dialog.type_text(&c.to_string()),
            _ => {}
        }
        self.keep_workspace_dialog(dialog)
    }

    /// A click on a route chooses it; on a field, focuses it.
    pub(super) fn workspace_click(&mut self, mut dialog: Dialog, n: usize) -> Vec<Effect> {
        if let Some(way) = Way::ALL.get(n) {
            dialog.choose(*way);
            dialog.focus = Field::Route;
        } else if let Some(field) = dialog.fields().get(n - Way::ALL.len()) {
            dialog.focus = *field;
        }
        self.keep_workspace_dialog(dialog)
    }

    fn submit_workspace(&mut self, mut dialog: Dialog) -> Vec<Effect> {
        if dialog.running.is_some() {
            return self.keep_workspace_dialog(dialog);
        }
        // A removed workspace's route shows it again, with its stored token.
        if let Some(index) = dialog.route().and_then(|route| self.hidden_reached_by(&route)) {
            return self.show_workspace(index);
        }
        if let Some(workspace) = self.workspace(dialog.name.trim()) {
            dialog.reason = Some(if workspace.hidden {
                format!(
                    "{} names a workspace removed from the navigator by another route; choose another name",
                    dialog.name
                )
            } else {
                format!("a workspace named {} is here already; choose another name", dialog.name)
            });
            return self.keep_workspace_dialog(dialog);
        }
        let request = self.new_request();
        match dialog.login(request) {
            Ok(login) => {
                dialog.reason = None;
                dialog.running = Some(request);
                self.keep_workspace_dialog(dialog);
                vec![Effect::AddWorkspace(Box::new(login))]
            }
            Err(reason) => {
                dialog.reason = Some(reason);
                self.keep_workspace_dialog(dialog)
            }
        }
    }

    /// A login ended with its workspace stored: it joins the navigator,
    /// selected, and its dialog closes.
    pub fn workspace_added(&mut self, request: u64, workspace: Workspace) {
        if matches!(self.overlay(), Some(Overlay::Workspace(dialog)) if dialog.running == Some(request)) {
            self.close_overlay();
        }
        let name = workspace.name.clone();
        self.add_workspace(workspace);
        self.select_row(Key::Workspace(name.clone()));
        self.notify(format!("Added workspace {name}"));
    }

    /// A login failed: its dialog says why, its values kept; with the
    /// dialog closed, the status line does.
    pub fn login_failed(&mut self, request: u64, message: String) {
        if let Some(Overlay::Workspace(dialog)) = self.overlay_mut()
            && dialog.running == Some(request)
        {
            dialog.running = None;
            dialog.reason = Some(message);
            return;
        }
        self.notify(format!("The workspace was not added: {message}"));
    }

    pub(super) fn draw_workspace(&mut self, dialog: &Dialog, area: Rect, buf: &mut Buffer) {
        let styles = self.styles();
        let (dim, input, selected) =
            (styles.of(Role::TextMuted), styles.of(Role::Input), styles.of(Role::SurfaceSelected));
        let accent = styles.of(Role::TextAccent);
        let fields = dialog.fields();
        let label_width = fields.iter().map(|field| width(field.label())).max().unwrap_or(0);
        let mut lines = Vec::new();
        // Where each route's name is on the route row, from the line's start.
        let mut ways = Vec::new();
        for field in &fields {
            let focused = dialog.focus == *field;
            let lead = format!("{} {:<label_width$}  ", if focused { '›' } else { ' ' }, field.label());
            let mut spans = vec![Span::styled(lead.clone(), if focused { accent } else { dim })];
            if *field == Field::Route {
                let mut at = width(&lead);
                for (index, way) in Way::ALL.iter().enumerate() {
                    if index > 0 {
                        spans.push(Span::styled(" · ", dim));
                        at += 3;
                    }
                    let style = if *way == dialog.way { selected.patch(accent) } else { styles.of(Role::Text) };
                    spans.push(Span::styled(way.label(), style));
                    ways.push((at, width(way.label())));
                    at += width(way.label());
                }
            } else {
                let text = dialog.text(*field);
                let shown = if *field == Field::Secret { "•".repeat(text.chars().count()) } else { text.to_string() };
                let caret = if focused { "▏" } else { "" };
                spans.push(Span::styled(format!("{shown}{caret}"), input));
                if text.is_empty() && !field.hint().is_empty() {
                    spans.push(Span::styled(format!(" {}", field.hint()), dim));
                }
            }
            lines.push(Line::from(spans));
        }
        lines.push(Line::styled(dialog.way.about(), dim));
        if dialog.focus == Field::Route {
            lines.push(Line::styled("←→ choose the route · Tab or ↓ next field · Enter adds", dim));
        }
        if let Some(name) = dialog.running.map(|_| dialog.name.trim()) {
            lines.push(Line::from(format!("Logging in to {name}…")));
        } else if let Some(reason) = &dialog.reason {
            lines.push(Line::from(format!("Not added: {reason}")));
        }
        let count = fields.len();
        let fits = lines.iter().all(|line| line.width() + 4 <= usize::from(area.width.saturating_sub(4).min(100)));
        let choices = [('\n', "Add workspace".to_string()), ('\u{1b}', "Cancel".to_string())];
        let pointer = self.overlay_pointer();
        let (rect, buttons) =
            choice_dialog(area, buf, "Add workspace", lines, &choices, (self.styles(), self.glyphs().set()), pointer);
        self.record([(rect, Hit::Overlay)]);
        // Rows are clickable when none wraps: a route chooses it, a field
        // takes the keys.
        if fits {
            let (x, y) = (rect.x + 1, rect.y + 1);
            let cell = |at: usize| u16::try_from(at).unwrap_or(u16::MAX);
            for (index, (at, cells)) in ways.into_iter().enumerate() {
                let hit = Rect { x: x.saturating_add(cell(at)), y, width: cell(cells), height: 1 };
                self.record([(hit, Hit::Picker(index))]);
            }
            for row in 1..count {
                let hit = Rect { x, y: y.saturating_add(cell(row)), width: rect.width.saturating_sub(2), height: 1 };
                self.record([(hit, Hit::Picker(Way::ALL.len() + row))]);
            }
        }
        self.record_buttons(buttons);
    }
}

#[cfg(test)]
mod tests;
