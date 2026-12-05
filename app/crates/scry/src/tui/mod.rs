//! `scry tui`: the Ratatui prototype of the [TUI design](../../../../docs/tui-design.md)
//! on live workspaces (spec 014).
//!
//! Module map. Each phase of plan 014 adds modules beside these; none of
//! them does I/O except `link` and this one.
//!
//! | Module | Holds | Phase |
//! | --- | --- | --- |
//! | `mod` (here) | Settings, profiles and dialers; the terminal; the event loop; `--snapshot` | 01 |
//! | [`link`] | One connection worker per profile: connect, sync, follow, reconnect | 01 |
//! | [`model`] | Per-workspace state: link, daemon, last rows, changed files | 01 |
//! | [`summary`] | Counts and adaptive summary layout | 01 |
//! | [`glyphs`] | The glyph table, sets, overrides, widths | 01 |
//! | [`config`] | `tui.toml`: the glyph set and overrides | 01 |
//! | [`navigator`] | The Projects navigator: disclosure, Focus mode, selection, drawing | 01 |
//! | [`attention`] | The global attention panel | 01 |
//! | [`about`] | About and the event loop's measurements | 01 |
//! | [`app`] | The model: focus, keys, mouse, opening, moving and splitting panels | 01, 02 |
//! | [`screen`] | Drawing groups, tabs, views, the status line, overlays; mouse hits | 02 |
//! | [`layout`] | Named TOML layouts: validation, geometry, compact collapse, resizing, routing | 02 |
//! | [`panels`] | Tabs, composite views, remembered placement, Focus-mode visibility | 02 |
//! | [`commands`] | The command registry: IDs, labels, keys, bindings, targets | 02 |
//! | [`actions`] | Target capture and revalidation, breadcrumbs, command handlers, pickers | 02 |
//! | [`palette`], [`menus`] | Fuzzy pickers; the Ctrl+K menu and context menus | 02 |
//! | [`persist`] | Client state in `tui-state.toml` | 02 |
//! | [`terminal`], [`attachments`] | Terminal panels from screen rows; a worker's attachments, input and control | 03 |
//! | [`host`], [`places`] | The opener and clipboard boundary; files and folders, relative paths, profiles | 03 |
//! | `document`, `render` | Source, Preview and Diff; Markdown, image and diagram jobs | 04 |
//! | `buffer`, `save` | The shared edit buffer, undo, the light save and its review | 05 |
//!
//! Connection workers run as tasks and send [`model::Update`]s over a
//! channel; key input arrives from its own thread. The loop applies what
//! arrived, then draws, so drawing never waits on a daemon. After each draw
//! [`app::App::reconcile`] brings terminal attachments in line with the
//! views; workers carry terminal I/O, and [`host::Host`] alone touches the
//! clipboard and the desktop.

pub mod about;
pub mod actions;
pub mod app;
pub mod attachments;
pub mod attention;
pub mod commands;
pub mod config;
pub mod glyphs;
pub mod host;
pub mod layout;
pub mod link;
pub mod menus;
pub mod model;
pub mod navigator;
pub mod palette;
pub mod panels;
pub mod persist;
pub mod places;
pub mod screen;
pub mod summary;
pub mod terminal;

use std::io::stdout;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyCode, KeyEvent,
    KeyModifiers,
};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_client::connection::Config;
use scryne_protocol::methods::ClientKind;
use scryne_protocol::types::Id;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use self::app::{App, Effect};
use self::config::Settings;
use self::glyphs::GlyphSet;
use self::host::Host;
use self::layout::Layouts;
use self::link::{Command, Dialer};
use self::model::{Link, Message, Workspace};
use crate::profiles::{Profiles, Route};
use crate::run::{self, Context, failed};
use crate::secrets;

/// How `scry tui` runs.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Print one screen of this size as text and exit, instead of running.
    pub snapshot: Option<(u16, u16)>,
    /// Keys pressed before the snapshot is taken.
    pub keys: Vec<KeyEvent>,
    /// The longest a snapshot waits for the workspaces to settle.
    pub wait: Duration,
    /// A glyph set for this run only.
    pub glyphs: Option<GlyphSet>,
}

/// `WIDTHxHEIGHT`, as `--snapshot` takes it.
pub fn parse_size(text: &str) -> Result<(u16, u16), String> {
    let invalid = || format!("{text} is not WIDTHxHEIGHT, such as 100x30");
    let (width, height) = text.split_once('x').ok_or_else(invalid)?;
    let width: u16 = width.parse().map_err(|_| invalid())?;
    let height: u16 = height.parse().map_err(|_| invalid())?;
    if width == 0 || height == 0 {
        return Err(invalid());
    }
    Ok((width, height))
}

/// Comma-separated key names, as `--keys` takes them: `up`, `down`, `left`,
/// `right`, `enter`, `tab`, `backtab`, `esc`, `backspace`, `space`,
/// `comma`, `pageup`, `pagedown`, `home`, `end`, `f1` to `f12`, or one
/// character, each after any of `ctrl+`, `shift+` and `alt+`, such as
/// `ctrl+k,w,r`.
pub fn parse_keys(text: &str) -> Result<Vec<KeyEvent>, String> {
    text.split(',')
        .filter(|name| !name.is_empty())
        .map(|whole| {
            let mut modifiers = KeyModifiers::NONE;
            let mut name = whole;
            loop {
                if let Some(rest) = name.strip_prefix("ctrl+") {
                    modifiers |= KeyModifiers::CONTROL;
                    name = rest;
                } else if let Some(rest) = name.strip_prefix("shift+") {
                    modifiers |= KeyModifiers::SHIFT;
                    name = rest;
                } else if let Some(rest) = name.strip_prefix("alt+") {
                    modifiers |= KeyModifiers::ALT;
                    name = rest;
                } else {
                    break;
                }
            }
            let code = match name {
                "up" => KeyCode::Up,
                "down" => KeyCode::Down,
                "left" => KeyCode::Left,
                "right" => KeyCode::Right,
                "enter" => KeyCode::Enter,
                "tab" if modifiers.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
                "tab" => KeyCode::Tab,
                "backtab" => KeyCode::BackTab,
                "esc" => KeyCode::Esc,
                "backspace" => KeyCode::Backspace,
                "space" => KeyCode::Char(' '),
                "comma" => KeyCode::Char(','),
                "pageup" => KeyCode::PageUp,
                "pagedown" => KeyCode::PageDown,
                "home" => KeyCode::Home,
                "end" => KeyCode::End,
                _ => {
                    let function =
                        name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n));
                    let mut chars = name.chars();
                    match (function, chars.next(), chars.next()) {
                        (Some(n), ..) => KeyCode::F(n),
                        (None, Some(c), None) => KeyCode::Char(c),
                        _ => return Err(format!("{whole} is not a key name")),
                    }
                }
            };
            Ok(KeyEvent::new(code, modifiers))
        })
        .collect()
}

/// The session configuration the TUI connects with: the profile's token,
/// this installation, and a native client.
fn session_config(profiles: &mut Profiles, workspace_id: Id, secret: String) -> Config {
    let mut config = run::config(profiles, workspace_id, secret);
    config.client.kind = ClientKind::Native;
    config.client.name = "scry tui".into();
    config
}

/// A workspace and a dialer for every connection profile, by name.
pub fn dialers(context: &Context, profiles: &mut Profiles) -> run::Result<(Vec<Workspace>, Vec<Dialer>)> {
    let installation = profiles.installation_id.is_none();
    let store = secrets::open(&context.client.state);
    let mut workspaces = Vec::new();
    let mut dialers = Vec::new();
    let all: Vec<_> = profiles.profiles.iter().map(|(name, profile)| (name.clone(), profile.clone())).collect();
    for (name, profile) in all {
        let config = match store.get(&name) {
            Ok(Some(secret)) => Ok(session_config(profiles, profile.workspace_id.clone(), secret)),
            Ok(None) => Err(format!("no token stored for {name}; run `scry login {name}`")),
            Err(error) => Err(format!("the credential store: {error}")),
        };
        workspaces.push(Workspace::new(&name, profile.workspace_id.clone(), profile.route == Route::Local));
        dialers.push(Dialer { name, profile, config, daemon: context.daemon.clone() });
    }
    if installation && profiles.installation_id.is_some() {
        profiles.save(&context.client.config).map_err(failed)?;
    }
    Ok((workspaces, dialers))
}

/// Starts a worker per dialer; returns their command senders and the
/// channel their updates arrive on.
pub fn connect(dialers: Vec<Dialer>) -> (Vec<UnboundedSender<Command>>, UnboundedReceiver<Message>) {
    let (updates, received) = unbounded_channel();
    let commands =
        dialers.into_iter().enumerate().map(|(index, dialer)| link::spawn(index, dialer, updates.clone())).collect();
    (commands, received)
}

/// `scry tui`.
pub async fn run(context: &Context, options: Options) -> run::Result<()> {
    let path = Settings::path(&context.client.config);
    let (settings, mut notices) = match Settings::load(&path) {
        Ok(settings) => (settings, Vec::new()),
        Err(error) => (Settings::default(), vec![format!("settings ignored: {error}")]),
    };
    let (layouts, notice) = Layouts::load(&context.client.config);
    notices.extend(notice);
    let state_path = persist::path(&context.client.state);
    let state = match persist::load(&state_path) {
        Ok(state) => state,
        Err(error) => {
            notices.push(format!("client state ignored: {error}"));
            None
        }
    };
    let mut profiles = Profiles::load(&context.client.config).map_err(|error| failed(format!("profiles: {error}")))?;
    let (workspaces, dialers) = dialers(context, &mut profiles)?;
    let set = options.glyphs.unwrap_or_else(|| settings.glyph_set());
    let check = settings.glyph_check_due() && options.glyphs.is_none() && options.snapshot.is_none();
    let mut app = App::new(workspaces, set, settings.glyph_overrides.clone(), check);
    app.configure(layouts, state);
    if !notices.is_empty() {
        app.notice = Some(notices.join("; "));
    }
    let (commands, updates) = connect(dialers);
    if let Some((width, height)) = options.snapshot {
        return snapshot(app, updates, &commands, &options, width, height).await;
    }
    let paths = Paths { settings: path, state: state_path };
    interactive(app, updates, &commands, &paths).await
}

/// Every workspace has connected and synchronized, or failed.
fn settled(app: &App) -> bool {
    app.workspaces.iter().all(|workspace| match workspace.link {
        Link::Connecting => false,
        Link::Connected => workspace.live(),
        Link::Refused(_) | Link::Disconnected { .. } => true,
    })
}

/// `--snapshot`: waits for the workspaces to settle and their updates to
/// go quiet, presses the keys, and prints one screen as text.
async fn snapshot(
    mut app: App,
    mut updates: UnboundedReceiver<Message>,
    commands: &[UnboundedSender<Command>],
    options: &Options,
    width: u16,
    height: u16,
) -> run::Result<()> {
    let deadline = tokio::time::Instant::now() + options.wait;
    while !settled(&app) {
        match tokio::time::timeout_at(deadline, updates.recv()).await {
            Ok(Some(message)) => app.apply(message),
            _ => break,
        }
    }
    // Changed-file reads follow a snapshot; wait for a quiet moment.
    while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(500), updates.recv()).await {
        app.apply(message);
        if tokio::time::Instant::now() > deadline {
            break;
        }
    }
    let mut terminal = Terminal::new(TestBackend::new(width, height)).map_err(failed)?;
    app.now = Instant::now();
    // The first draw lays the navigator out at this width for the keys.
    terminal.draw(|frame| app.render(frame)).map_err(failed)?;
    let mut effects = app.reconcile();
    for key in &options.keys {
        let pressed = app.key(*key);
        if pressed.contains(&Effect::Quit) {
            break;
        }
        effects.extend(pressed);
        terminal.draw(|frame| app.render(frame)).map_err(failed)?;
        effects.extend(app.reconcile());
    }
    // Sessions start and screens arrive after the keys: keep attaching as
    // the event loop does until every one has a screen or failed, then
    // until output goes quiet.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let waiting = |app: &App| {
        !app.creating.is_empty()
            || app.terms.values().any(|term| term.replica.is_none() && term.attach == terminal::Attach::Requested)
    };
    let mut asked = false;
    loop {
        for effect in std::mem::take(&mut effects) {
            match effect {
                Effect::Link(index, command) => {
                    asked = true;
                    if let Some(sender) = commands.get(index) {
                        let _ = sender.send(command);
                    }
                }
                // A snapshot never touches the clipboard or the desktop.
                Effect::Host(action) => eprintln!("scry: a snapshot does not {}", host::describe(&action)),
                _ => {}
            }
        }
        if !asked {
            break;
        }
        let quiet = if waiting(&app) { deadline } else { tokio::time::Instant::now() + Duration::from_millis(300) };
        match tokio::time::timeout_at(quiet.min(deadline), updates.recv()).await {
            Ok(Some(message)) => app.apply(message),
            _ => break,
        }
        app.now = Instant::now();
        terminal.draw(|frame| app.render(frame)).map_err(failed)?;
        effects = app.reconcile();
    }
    terminal.draw(|frame| app.render(frame)).map_err(failed)?;
    for line in app::text(terminal.backend().buffer()) {
        println!("{line}");
    }
    Ok(())
}

/// Where the interactive TUI writes: the settings file and the client state.
struct Paths {
    settings: PathBuf,
    state: PathBuf,
}

async fn interactive(
    app: App,
    updates: UnboundedReceiver<Message>,
    commands: &[UnboundedSender<Command>],
    paths: &Paths,
) -> run::Result<()> {
    let terminal = ratatui::try_init().map_err(|error| failed(format!("the terminal: {error}")))?;
    let _ = crossterm::execute!(stdout(), EnableBracketedPaste, EnableMouseCapture);
    let (keys, input) = unbounded_channel();
    // Reading blocks, so it has a thread of its own; it ends with the process.
    let reader = std::thread::Builder::new().name("scry-tui-input".into()).spawn(move || {
        while let Ok(event) = crossterm::event::read() {
            if keys.send(event).is_err() {
                break;
            }
        }
    });
    let result = match reader {
        Ok(_) => event_loop(app, terminal, input, updates, commands, paths).await,
        Err(error) => Err(failed(error)),
    };
    let _ = crossterm::execute!(stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    result
}

/// Carries out effects; true when the TUI should quit.
fn perform(
    app: &mut App,
    effects: Vec<Effect>,
    commands: &[UnboundedSender<Command>],
    paths: &Paths,
    host: &mut Host,
) -> bool {
    for effect in effects {
        match effect {
            Effect::Link(index, command) => {
                if let Some(sender) = commands.get(index) {
                    let _ = sender.send(command);
                }
            }
            Effect::Host(action) => {
                let outcome = host.perform(&action, &mut stdout());
                app.hosted(outcome);
            }
            Effect::Quit => {
                save_state(app, paths);
                return true;
            }
            Effect::Reconnect(Some(index)) => {
                if let Some(sender) = commands.get(index) {
                    let _ = sender.send(Command::Reconnect);
                }
            }
            Effect::Reconnect(None) => {
                for sender in commands {
                    let _ = sender.send(Command::Reconnect);
                }
            }
            Effect::SaveGlyphs(set) => {
                if let Err(error) = config::save_glyphs(&paths.settings, set) {
                    app.notice = Some(format!("the glyph set was not saved: {error}"));
                }
            }
            Effect::Persist => save_state(app, paths),
        }
    }
    false
}

fn save_state(app: &mut App, paths: &Paths) {
    if let Err(error) = persist::save(&paths.state, &app.state()) {
        app.notice = Some(format!("the client state was not saved: {error}"));
    }
}

async fn event_loop(
    mut app: App,
    mut terminal: ratatui::DefaultTerminal,
    mut input: UnboundedReceiver<Event>,
    mut updates: UnboundedReceiver<Message>,
    commands: &[UnboundedSender<Command>],
    paths: &Paths,
) -> run::Result<()> {
    // Every wake redraws: an input event, a batch of updates, the clock that
    // counts down a retry, or the Ctrl+K hints coming due.
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut host = Host::default();
    let mut mouse = true;
    loop {
        app.now = Instant::now();
        let started = Instant::now();
        terminal.draw(|frame| app.render(frame)).map_err(failed)?;
        app.stats.rendered(started.elapsed());
        let effects = app.reconcile();
        if perform(&mut app, effects, commands, paths, &mut host) {
            return Ok(());
        }
        // The copy dialog's text is selected with the terminal's own mouse.
        let wanted = !matches!(app.overlay, Some(app::Overlay::Copy { .. }));
        if wanted != mouse {
            let _ = if wanted {
                crossterm::execute!(stdout(), EnableMouseCapture)
            } else {
                crossterm::execute!(stdout(), DisableMouseCapture)
            };
            mouse = wanted;
        }
        let hints = app.wake_at().map(tokio::time::Instant::from_std);
        tokio::select! {
            event = input.recv() => {
                let Some(event) = event else { return Ok(()) };
                app.now = Instant::now();
                let effects = match event {
                    Event::Key(key) => app.key(key),
                    Event::Mouse(mouse) => app.mouse(mouse),
                    Event::Paste(text) => app.paste(&text),
                    Event::Resize(..) => {
                        app.resized();
                        Vec::new()
                    }
                    _ => Vec::new(),
                };
                if perform(&mut app, effects, commands, paths, &mut host) {
                    return Ok(());
                }
            }
            () = async { if let Some(at) = hints { tokio::time::sleep_until(at).await } else { std::future::pending().await } } => {}
            Some(message) = updates.recv() => {
                let started = Instant::now();
                app.now = started;
                app.apply(message);
                let mut count = 1;
                while let Ok(message) = updates.try_recv() {
                    app.apply(message);
                    count += 1;
                }
                app.stats.applied(count, started.elapsed());
            }
            _ = tick.tick() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_keys_parse() {
        assert_eq!(parse_size("100x30"), Ok((100, 30)));
        assert!(parse_size("100").is_err() && parse_size("0x3").is_err());
        let keys = parse_keys("down,enter,a,ctrl+k,shift+tab,f6,comma").unwrap();
        assert_eq!(
            keys.iter().map(|key| key.code).collect::<Vec<_>>(),
            [
                KeyCode::Down,
                KeyCode::Enter,
                KeyCode::Char('a'),
                KeyCode::Char('k'),
                KeyCode::BackTab,
                KeyCode::F(6),
                KeyCode::Char(',')
            ]
        );
        assert_eq!(keys[3].modifiers, KeyModifiers::CONTROL);
        assert!(parse_keys("hyper").is_err() && parse_keys("ctrl+").is_err());
    }
}
