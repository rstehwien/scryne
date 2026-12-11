//! About: this client's build and platform, and for each workspace the
//! daemon that serves it. A daemon reached earlier but not now is shown as
//! stale; one never reached is unavailable. It also shows the keyboard
//! protocol the startup query found, the notices raised at startup and the
//! event loop's measurements.

use std::time::Duration;

use ratatui::style::Modifier;
use ratatui::text::Line;
use scryne_protocol::types::VERSION;

use super::glyphs::Glyphs;
use super::model::{Link, Workspace};
use super::probe::Keyboard;
use super::style::{Role, Styles};

/// The event loop's measurements: how long drawing and applying updates take.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub frames: u64,
    pub last_render: Duration,
    pub max_render: Duration,
    pub updates: u64,
    pub last_batch: Duration,
    pub max_batch: Duration,
}

impl Stats {
    pub fn rendered(&mut self, took: Duration) {
        self.frames += 1;
        self.last_render = took;
        self.max_render = self.max_render.max(took);
    }

    pub fn applied(&mut self, updates: u64, took: Duration) {
        self.updates += updates;
        self.last_batch = took;
        self.max_batch = self.max_batch.max(took);
    }
}

pub const SITE: &str = "https://scryne.com/";

fn micros(duration: Duration) -> u128 {
    duration.as_micros()
}

/// What About shows of this terminal and this start: the keyboard
/// protocol the startup query found, and the notices raised before the
/// first frame.
#[derive(Clone, Copy, Debug)]
pub struct Start<'a> {
    pub keyboard: Keyboard,
    pub notices: &'a [String],
}

/// The About text.
pub fn lines(
    workspaces: &[Workspace],
    glyphs: &Glyphs,
    start: Start<'_>,
    stats: &Stats,
    styles: &Styles,
) -> Vec<Line<'static>> {
    let dim = styles.of(Role::TextMuted);
    let build = option_env!("SCRYNE_BUILD").unwrap_or("dev");
    let mut lines = vec![
        Line::from(format!("Scry {} (build {build})", env!("CARGO_PKG_VERSION"))).style(styles.of(Role::Title)),
        Line::from(format!(
            "{}/{} · protocol {}.{} · build date unavailable",
            std::env::consts::OS,
            std::env::consts::ARCH,
            VERSION.major,
            VERSION.minor
        )),
        Line::styled(SITE, styles.of(Role::TextAccent).add_modifier(Modifier::UNDERLINED)),
        Line::from(""),
        Line::from("Workspaces").style(styles.of(Role::Title)),
    ];
    let shown: Vec<&Workspace> = workspaces.iter().filter(|workspace| !workspace.hidden).collect();
    if shown.is_empty() {
        lines.push(Line::styled("  none: add one with `scry login`", dim));
    }
    for workspace in shown {
        let state = match &workspace.link {
            Link::Connected => "live",
            Link::Connecting => "connecting",
            Link::Refused(_) => "refused",
            Link::Incompatible { .. } => "incompatible",
            Link::Asks(_) => "ssh needs an answer",
            Link::Disconnected { .. } => "disconnected",
        };
        let daemon = match &workspace.daemon {
            Some(daemon) => {
                let stale = if workspace.link == Link::Connected { "" } else { " (stale)" };
                format!(
                    "scryned {} · protocol {}.{} · {}{stale}",
                    daemon.version, daemon.protocol.major, daemon.protocol.minor, daemon.platform
                )
            }
            None => "scryned version unavailable".into(),
        };
        let route = if workspace.local { "local" } else { "remote" };
        lines.push(Line::from(format!("  {}  {daemon}", workspace.name)));
        lines.push(Line::styled(format!("    {} · {route} route · {state}", workspace.workspace_id.as_str()), dim));
        if let Some(daemon) = &workspace.daemon {
            let git = match &daemon.git {
                Some(git) if git.version.is_empty() => format!("    Git {}", git.path),
                Some(git) => format!("    Git {} · {}", git.path, git.version),
                None => "    no Git found".to_string(),
            };
            lines.push(Line::styled(git, dim));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(format!(
        "Glyphs: {}{}",
        glyphs.set().name(),
        if glyphs.overridden().next().is_some() { " with overrides" } else { "" }
    )));
    lines.extend(super::keyboard::about_lines(start.keyboard, cfg!(windows)).into_iter().map(Line::from));
    // The keyboard notice is the Keyboard line's already.
    let keyboard = super::keyboard::notice();
    let notices: Vec<&String> = start.notices.iter().filter(|notice| **notice != keyboard).collect();
    if !notices.is_empty() {
        lines.push(Line::from("At startup:"));
        lines.extend(notices.into_iter().map(|notice| Line::styled(format!("  {notice}"), dim)));
    }
    lines.push(Line::from(format!(
        "Event loop: {} frames, last {} µs, slowest {} µs; {} updates, last batch {} µs, slowest {} µs",
        stats.frames,
        micros(stats.last_render),
        micros(stats.max_render),
        stats.updates,
        micros(stats.last_batch),
        micros(stats.max_batch)
    )));
    lines
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Instant;

    use scryne_protocol::methods::GitProgram;
    use scryne_protocol::types::Version;

    use super::super::glyphs::GlyphSet;
    use super::super::model::fixtures::id;
    use super::super::model::{DaemonInfo, Update};
    use super::super::summary::plain;
    use super::*;

    #[test]
    fn about_names_each_workspace_daemon_and_marks_stale_and_unavailable_ones() {
        let now = Instant::now();
        let info = |version: &str| DaemonInfo {
            version: version.into(),
            protocol: Version { major: 0, minor: 2 },
            platform: "linux".into(),
            workspace_id: id("w1"),
            connection_id: id("c1"),
            credential_id: id("k1"),
            git: Some(GitProgram { path: "/usr/bin/git".into(), version: "git version 2.43.0".into() }),
        };
        let mut alpha = Workspace::new("alpha", id("w1"), true);
        alpha.apply(Update::Daemon(info("0.0.1")), now);
        alpha.apply(Update::Link(Link::Connected), now);
        let mut beta = Workspace::new("beta", id("w2"), false);
        beta.apply(Update::Daemon(info("0.0.2")), now);
        beta.apply(Update::Link(Link::Disconnected { reason: "gone".into(), retry: None }), now);
        beta.apply(Update::Settings(Box::default()), now);
        let gamma = Workspace::new("gamma", id("w3"), false);
        let glyphs = Glyphs::new(GlyphSet::Ascii, &BTreeMap::new()).0;
        let start = Start { keyboard: Keyboard::NotAsked, notices: &[] };
        let text: Vec<String> =
            lines(&[alpha, beta, gamma], &glyphs, start, &Stats::default(), &Styles::terminal(false))
                .iter()
                .map(plain)
                .collect();
        assert!(text[0].starts_with("Scry "), "{text:?}");
        assert!(text.contains(&SITE.to_string()));
        assert!(text.contains(&"  alpha  scryned 0.0.1 · protocol 0.2 · linux".to_string()), "{text:?}");
        assert!(text.contains(&"  beta  scryned 0.0.2 · protocol 0.2 · linux (stale)".to_string()), "{text:?}");
        assert!(text.contains(&"  gamma  scryned version unavailable".to_string()), "{text:?}");
        assert!(text.contains(&"    w2 · remote route · disconnected".to_string()), "{text:?}");
        assert!(text.contains(&"    Git /usr/bin/git · git version 2.43.0".to_string()), "{text:?}");
        assert!(text.contains(&"    no Git found".to_string()), "a reread found none: {text:?}");
        assert_eq!(text.iter().filter(|line| line.contains("Git")).count(), 2, "none for gamma: {text:?}");
        assert!(!text.iter().any(|line| line.starts_with("At startup")), "no notice raised: {text:?}");
    }

    fn about(keyboard: Keyboard, notices: &[String]) -> Vec<String> {
        let glyphs = Glyphs::new(GlyphSet::Ascii, &BTreeMap::new()).0;
        let start = Start { keyboard, notices };
        lines(&[], &glyphs, start, &Stats::default(), &Styles::terminal(false)).iter().map(plain).collect()
    }

    /// Spec 022, Terminal checks 2: About keeps the keyboard notice in its
    /// Keyboard line, whatever the startup query found.
    #[test]
    fn the_keyboard_line_says_what_the_startup_query_found() {
        let keyboard = |text: &[String]| {
            let at = text.iter().position(|line| line.starts_with("Keyboard: ")).unwrap();
            text[at..].iter().take_while(|line| !line.starts_with("Event loop")).cloned().collect::<Vec<_>>()
        };
        assert_eq!(keyboard(&about(Keyboard::Present, &[])), ["Keyboard: kitty keyboard protocol; every key arrives"]);
        let missing = keyboard(&about(Keyboard::Missing, &[]));
        assert_eq!(missing[0], "Keyboard: no kitty keyboard protocol. Keys this terminal cannot send:");
        assert!(missing.contains(&"  Ctrl+Shift+Z (Redo: Ctrl+Y)".to_string()), "{missing:?}");
        assert_eq!(missing.last().unwrap(), "  Ghostty, kitty, WezTerm and iTerm2 send them.");
        assert_eq!(
            keyboard(&about(Keyboard::NotAsked, &[])),
            [if cfg!(windows) {
                "Keyboard: the Windows console; Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter arrive"
            } else {
                "Keyboard: not asked"
            }]
        );
    }

    /// The notices raised before the first frame are listed, the keyboard
    /// notice only in the Keyboard line (022, from 018 Phase 11).
    #[test]
    fn about_lists_the_startup_notices() {
        let notices = [
            "glyph override \"x\" names no glyph".to_string(),
            super::super::keyboard::notice(),
            "settings ignored: bad".to_string(),
        ];
        let text = about(Keyboard::Missing, &notices);
        let at = text.iter().position(|line| line == "At startup:").expect("listed");
        assert_eq!(text[at + 1], "  glyph override \"x\" names no glyph");
        assert_eq!(text[at + 2], "  settings ignored: bad");
        assert!(text[at + 3].starts_with("Event loop"), "{text:?}");
        assert_eq!(text.iter().filter(|line| line.contains("Keys this terminal cannot send")).count(), 1, "{text:?}");
    }
}
