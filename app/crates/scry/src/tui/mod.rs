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
//! | [`app`] | The model, key handling and the screen: panels, status line, overlays | 01 |
//! | `layout`, `commands`, `palette`, `menus`, `persist` | Named layouts and routing, the command registry, palette and menus, client state | 02 |
//! | `terminal`, `host` | Terminal panels from screen rows; the opener and clipboard boundary | 03 |
//! | `document`, `render` | Source, Preview and Diff; Markdown, image and diagram jobs | 04 |
//! | `buffer`, `save` | The shared edit buffer, undo, the light save and its review | 05 |
//!
//! Connection workers run as tasks and send [`model::Update`]s over a
//! channel; key input arrives from its own thread. The loop applies what
//! arrived, then draws, so drawing never waits on a daemon.

pub mod about;
pub mod app;
pub mod attention;
pub mod config;
pub mod glyphs;
pub mod link;
pub mod model;
pub mod navigator;
pub mod summary;

use std::io::stdout;
use std::path::Path;
use std::time::{Duration, Instant};

use crossterm::event::{DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scryne_client::connection::Config;
use scryne_protocol::methods::ClientKind;
use scryne_protocol::types::Id;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use self::app::{App, Effect};
use self::config::Settings;
use self::glyphs::GlyphSet;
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
/// `right`, `enter`, `tab`, `esc`, `pageup`, `pagedown`, `home`, `end`, or
/// one character.
pub fn parse_keys(text: &str) -> Result<Vec<KeyEvent>, String> {
    text.split(',')
        .filter(|name| !name.is_empty())
        .map(|name| {
            let code = match name {
                "up" => KeyCode::Up,
                "down" => KeyCode::Down,
                "left" => KeyCode::Left,
                "right" => KeyCode::Right,
                "enter" => KeyCode::Enter,
                "tab" => KeyCode::Tab,
                "esc" => KeyCode::Esc,
                "pageup" => KeyCode::PageUp,
                "pagedown" => KeyCode::PageDown,
                "home" => KeyCode::Home,
                "end" => KeyCode::End,
                _ => {
                    let mut chars = name.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) => KeyCode::Char(c),
                        _ => return Err(format!("{name} is not a key name")),
                    }
                }
            };
            Ok(KeyEvent::new(code, KeyModifiers::NONE))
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
    let (settings, notice) = match Settings::load(&path) {
        Ok(settings) => (settings, None),
        Err(error) => (Settings::default(), Some(format!("settings ignored: {error}"))),
    };
    let mut profiles = Profiles::load(&context.client.config).map_err(|error| failed(format!("profiles: {error}")))?;
    let (workspaces, dialers) = dialers(context, &mut profiles)?;
    let set = options.glyphs.unwrap_or_else(|| settings.glyph_set());
    let check = settings.glyph_check_due() && options.glyphs.is_none() && options.snapshot.is_none();
    let mut app = App::new(workspaces, set, settings.glyph_overrides.clone(), check);
    if notice.is_some() {
        app.notice = notice;
    }
    let (commands, updates) = connect(dialers);
    match options.snapshot {
        Some((width, height)) => snapshot(app, updates, &options, width, height).await,
        None => interactive(app, updates, &commands, &path).await,
    }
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
    for key in &options.keys {
        if app.key(*key).contains(&Effect::Quit) {
            break;
        }
    }
    terminal.draw(|frame| app.render(frame)).map_err(failed)?;
    for line in app::text(terminal.backend().buffer()) {
        println!("{line}");
    }
    Ok(())
}

async fn interactive(
    app: App,
    updates: UnboundedReceiver<Message>,
    commands: &[UnboundedSender<Command>],
    settings: &Path,
) -> run::Result<()> {
    let terminal = ratatui::try_init().map_err(|error| failed(format!("the terminal: {error}")))?;
    let _ = crossterm::execute!(stdout(), EnableBracketedPaste);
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
        Ok(_) => event_loop(app, terminal, input, updates, commands, settings).await,
        Err(error) => Err(failed(error)),
    };
    let _ = crossterm::execute!(stdout(), DisableBracketedPaste);
    ratatui::restore();
    result
}

async fn event_loop(
    mut app: App,
    mut terminal: ratatui::DefaultTerminal,
    mut input: UnboundedReceiver<Event>,
    mut updates: UnboundedReceiver<Message>,
    commands: &[UnboundedSender<Command>],
    settings: &Path,
) -> run::Result<()> {
    // Every wake redraws: a key, a batch of updates, or the clock that
    // counts down a retry.
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        app.now = Instant::now();
        let started = Instant::now();
        terminal.draw(|frame| app.render(frame)).map_err(failed)?;
        app.stats.rendered(started.elapsed());
        tokio::select! {
            event = input.recv() => {
                let Some(event) = event else { return Ok(()) };
                if let Event::Key(key) = event {
                    for effect in app.key(key) {
                        match effect {
                            Effect::Quit => return Ok(()),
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
                                if let Err(error) = config::save_glyphs(settings, set) {
                                    app.notice = Some(format!("the glyph set was not saved: {error}"));
                                }
                            }
                        }
                    }
                }
            }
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
        let keys = parse_keys("down,enter,a").unwrap();
        assert_eq!(
            keys.iter().map(|key| key.code).collect::<Vec<_>>(),
            [KeyCode::Down, KeyCode::Enter, KeyCode::Char('a')]
        );
        assert!(parse_keys("hyper").is_err());
    }
}
