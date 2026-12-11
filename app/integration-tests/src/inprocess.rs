//! The in-process driver: `scry tui`'s model against daemons in this
//! process, its effects carried out as the event loop would. Link commands
//! go to the connection workers, render jobs run inline, file operations
//! start on the test's [`Jobs`], and copies and pastes go through a
//! [`Host`] with no clipboard on a plain xterm: its OSC 52 bytes collect in
//! the driver's buffer, where [`Driver::take_copies`] reads them back. The
//! PTY driver never sees them (`scry tui` writes them to its own terminal,
//! which the daemon's screen drops), so copies are read here. Open and
//! Reveal never run.

use std::path::Path;
use std::process::Output;
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use scry::tui::app::{App, Effect, text};
use scry::tui::host::{self, Action, Host};
use scry::tui::jobs::Jobs;
use scry::tui::link::Command as LinkCommand;
use scry::tui::model::Message;
use scry::tui::render::{Done, Limits, run};
use scryne_client::connection::Config;
use scryne_protocol::methods::{ClientInfo, ClientKind, ClientProfile};
use scryne_protocol::types::Id;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::World;

/// The first tab-separated field of a command's output, trimmed.
pub fn first_field(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).split('\t').next().unwrap().trim().to_string()
}

/// Logs in, registers `dir` as a root and makes a project of it.
pub fn project(world: &World, secret: &str, name: &str, dir: &Path) {
    world.scry_ok(&["login"], &format!("{secret}\n"));
    // Without the `\\?\` prefix Windows canonical paths carry.
    let root = first_field(&world.scry_ok(&["root", "add", dir.to_str().unwrap().trim_start_matches(r"\\?\")], ""));
    world.scry_ok(&["git", "discover", &root], "");
    world.scry_ok(&["project", "add", name, "--root", &root], "");
}

/// A connection configuration for the workspace, as `scry tui` makes one.
pub fn config(workspace_id: Id, secret: String) -> Config {
    Config {
        workspace_id,
        client: ClientInfo {
            installation_id: scryned::server::new_id(),
            instance_id: scryned::server::new_id(),
            name: "scry tui test".into(),
            version: "0".into(),
            kind: ClientKind::Native,
            profile: ClientProfile::Light,
        },
        secret,
        required_capabilities: Vec::new(),
        optional_capabilities: Vec::new(),
    }
}

/// Applies updates until `done` holds; panics after 30 seconds.
pub async fn until(app: &mut App, updates: &mut UnboundedReceiver<Message>, what: &str, done: impl Fn(&App) -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while !done(app) {
        match tokio::time::timeout_at(deadline, updates.recv()).await {
            Ok(Some(message)) => app.apply(message),
            Ok(None) => panic!("the workers ended before {what}"),
            Err(elapsed) => panic!(
                "no {what} within 30 s ({elapsed}): {:?}",
                app.workspaces().iter().map(|w| &w.link).collect::<Vec<_>>()
            ),
        }
    }
}

/// The TUI drawn at 110 by 20, as text.
pub fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(110, 20)).unwrap();
    app.set_now(std::time::Instant::now());
    terminal.draw(|frame| app.render(frame)).unwrap();
    text(terminal.backend().buffer()).join("\n")
}

/// Carries out what the TUI asks, as the event loop would.
pub struct Driver<'a> {
    commands: &'a [UnboundedSender<LinkCommand>],
    jobs: Option<&'a Jobs>,
    host: Host,
    /// What the host wrote to the terminal: OSC 52 copies.
    written: Vec<u8>,
}

impl<'a> Driver<'a> {
    /// Sending to `commands`; starting a file operation panics.
    pub fn new(commands: &'a [UnboundedSender<LinkCommand>]) -> Self {
        let terminal = host::Terminal { term: "xterm-256color".into(), ..host::Terminal::default() };
        Self { commands, jobs: None, host: Host::without_clipboard(terminal), written: Vec::new() }
    }

    /// Starting file operations with `jobs`.
    #[must_use]
    pub fn with_jobs(self, jobs: Option<&'a Jobs>) -> Self {
        Self { jobs, ..self }
    }

    /// Carries out `effects`: link commands sent, render jobs run inline,
    /// file operations started, copies and pastes through the host with
    /// no clipboard.
    pub fn perform(&mut self, app: &mut App, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Link(index, command) => self.commands[index].send(command).unwrap(),
                Effect::File(job) => self.jobs.expect("this test starts no file operations").start(*job),
                Effect::Render(job) => {
                    let job = *job;
                    let outcome = run(job.work, &job.cancel, &Limits::default());
                    app.rendered(Done { doc: job.doc, what: job.what, stamp: job.stamp, outcome });
                }
                Effect::Host(action @ (Action::Copy { .. } | Action::Paste)) => {
                    let outcome = self.host.perform(&action, &mut self.written);
                    app.hosted(outcome);
                }
                Effect::Host(action) => panic!("a test never performs {action:?}"),
                _ => {}
            }
        }
    }

    /// Draws, carries out what the TUI asks, and applies updates until
    /// `done` holds; the clock is real, so refresh timings come due as they
    /// would. Panics after 30 seconds.
    pub async fn drive(
        &mut self,
        app: &mut App,
        updates: &mut UnboundedReceiver<Message>,
        what: &str,
        mut done: impl FnMut(&mut App) -> bool,
    ) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let shown = screen(app);
            let effects = app.reconcile();
            self.perform(app, effects);
            if done(app) {
                return;
            }
            assert!(tokio::time::Instant::now() < deadline, "no {what} within 30 s:\n{shown}");
            if let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(100), updates.recv()).await {
                app.apply(message);
            }
        }
    }

    /// The texts the OSC 52 copies written so far carried, oldest first;
    /// they are not returned again.
    pub fn take_copies(&mut self) -> Vec<String> {
        let written = String::from_utf8(std::mem::take(&mut self.written)).expect("OSC 52 is ASCII");
        osc52_texts(&written)
    }
}

/// Sends what the TUI asks and runs render jobs inline, as the runner
/// would.
pub fn perform(app: &mut App, commands: &[UnboundedSender<LinkCommand>], effects: Vec<Effect>) {
    Driver::new(commands).perform(app, effects);
}

/// As [`perform`], starting file operations with `jobs`.
pub fn perform_with(
    app: &mut App,
    commands: &[UnboundedSender<LinkCommand>],
    jobs: Option<&Jobs>,
    effects: Vec<Effect>,
) {
    Driver::new(commands).with_jobs(jobs).perform(app, effects);
}

/// [`Driver::drive`] with a driver of its own.
pub async fn drive(
    app: &mut App,
    updates: &mut UnboundedReceiver<Message>,
    commands: &[UnboundedSender<LinkCommand>],
    what: &str,
    done: impl FnMut(&mut App) -> bool,
) {
    Driver::new(commands).drive(app, updates, what, done).await;
}

/// As [`drive`], starting file operations with `jobs`.
pub async fn drive_with(
    app: &mut App,
    updates: &mut UnboundedReceiver<Message>,
    (commands, jobs): (&[UnboundedSender<LinkCommand>], Option<&Jobs>),
    what: &str,
    done: impl FnMut(&mut App) -> bool,
) {
    Driver::new(commands).with_jobs(jobs).drive(app, updates, what, done).await;
}

/// The texts of the OSC 52 clipboard sequences in `written`
/// (`ESC ] 52 ; c ; base64`, ended by `ESC \` or BEL), decoded.
pub fn osc52_texts(written: &str) -> Vec<String> {
    written
        .split("\x1b]52;")
        .skip(1)
        .map(|sequence| {
            let (_, rest) = sequence.split_once(';').expect("OSC 52 names its selection");
            let end = rest.find(['\x1b', '\x07']).expect("an OSC 52 sequence ends");
            String::from_utf8(base64(&rest[..end])).expect("the copied text is UTF-8")
        })
        .collect()
}

/// Standard base64, padded or not, decoded.
fn base64(text: &str) -> Vec<u8> {
    let value = |c: u8| -> u32 {
        let index = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            other => panic!("{:?} is not base64", char::from(other)),
        };
        u32::from(index)
    };
    let mut out = Vec::new();
    let (mut bits, mut held) = (0u32, 0u32);
    for c in text.bytes().filter(|c| *c != b'=') {
        // Only the bits not yet taken matter: fewer than 14.
        bits = ((bits << 6) | value(c)) & 0x3fff;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push(u8::try_from((bits >> held) & 0xff).expect("masked to a byte"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc_52_sequences_decode_to_their_texts() {
        let written = format!("{}drawn{}", host::osc52("# Notes"), host::osc52("a\nb ✓"));
        assert_eq!(osc52_texts(&written), ["# Notes", "a\nb ✓"]);
        assert_eq!(osc52_texts("\x1b]52;c;YQ==\x07"), ["a"]);
        assert_eq!(osc52_texts("no copies"), Vec::<String>::new());
    }
}
