//! What Scry says about the kitty keyboard protocol (spec 022, Terminal
//! checks 2 and 4): the startup notice for a terminal without it, About's
//! Keyboard line and Keyboard shortcuts' part on it. Each key a terminal
//! may not send or may keep for itself comes with its alternative, read
//! from the command registry, so the text follows the bindings.

use super::commands::Cmd;
use super::probe::Keyboard;

/// The terminals recommended for Scry: each sends every key it binds.
pub const RECOMMENDED: &str = "Ghostty, kitty, WezTerm and iTerm2";

/// The keys a terminal without the protocol does not send, as the notice
/// names them.
const NAMED: &str = "Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter";

/// The terminal program a notice is shown once for: `TERM_PROGRAM`, else
/// `TERM`; empty when neither is set. `var` reads the environment.
pub fn terminal_program(var: impl Fn(&str) -> Option<String>) -> String {
    ["TERM_PROGRAM", "TERM"]
        .into_iter()
        .find_map(|name| var(name).filter(|value| !value.is_empty()))
        .unwrap_or_default()
}

/// Another way to run `cmd` than `key`: its other direct bindings, or its
/// Ctrl+K sequence when it has none.
fn instead_of(cmd: Cmd, key: &str) -> String {
    let meta = cmd.meta();
    let others: Vec<&str> = meta.bindings.iter().map(|binding| binding.label).filter(|label| *label != key).collect();
    let ways = match others.as_slice() {
        [] => format!("Ctrl+K {} {}", meta.category.key(), meta.key),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    };
    format!("{}: {ways}", meta.label)
}

/// A key and what to press instead.
fn with_alternative(key: &str, cmd: Cmd) -> String {
    format!("{key} ({})", instead_of(cmd, key))
}

/// The keys a terminal without the protocol does not send, each with its
/// alternative.
fn unsent() -> [String; 4] {
    [
        with_alternative("Ctrl+Shift+P", Cmd::Palette),
        with_alternative("Ctrl+Shift+Z", Cmd::Redo),
        with_alternative("Ctrl+Shift+F", Cmd::FindInFiles),
        "Shift+Enter (previous match: the find bar's back arrow)".to_string(),
    ]
}

/// The notice for a terminal without the protocol, shown once per terminal
/// program: the keys alone, so it fits the status line's text at 120
/// columns, 71 cells beside the Layout button and the keycaps (022
/// questions 03, 9). About and Keyboard shortcuts keep each key's
/// alternative and the recommended terminals.
pub fn notice() -> String {
    "This terminal cannot send Ctrl+Shift+P/Z/F or Shift+Enter · see About".to_string()
}

/// About's Keyboard line; on `Missing`, the notice's text below it, a
/// line to each key, so the dialog's height counts every row it takes.
/// `windows`: this client runs on Windows, which asks nothing and reads
/// every key from the console.
pub fn about_lines(keyboard: Keyboard, windows: bool) -> Vec<String> {
    match keyboard {
        Keyboard::Present => vec!["Keyboard: kitty keyboard protocol; every key arrives".into()],
        Keyboard::Missing => {
            let mut lines = vec!["Keyboard: no kitty keyboard protocol. Keys this terminal cannot send:".to_string()];
            lines.extend(unsent().into_iter().map(|key| format!("  {key}")));
            lines.push(format!("  {RECOMMENDED} send them."));
            lines
        }
        Keyboard::NotAsked if windows => vec![format!("Keyboard: the Windows console; {NAMED} arrive")],
        Keyboard::NotAsked => vec!["Keyboard: not asked".into()],
    }
}

/// Keyboard shortcuts' part on the protocol and the keys a terminal keeps
/// for itself.
pub fn help(keyboard: Keyboard, windows: bool) -> Vec<String> {
    let mut lines = match keyboard {
        Keyboard::Present => vec![format!("This terminal has the kitty keyboard protocol: {NAMED} arrive.")],
        Keyboard::Missing => vec![
            "This terminal has no kitty keyboard protocol: Ctrl+Shift+Z arrives as Ctrl+Z and undoes, as Ctrl+Z does; \
             Ctrl+Y redoes."
                .into(),
            format!("Keys it cannot send: {}. {RECOMMENDED} send them.", unsent().join(", ")),
        ],
        Keyboard::NotAsked if windows => vec![format!("On Windows {NAMED} arrive.")],
        Keyboard::NotAsked => Vec::new(),
    };
    lines.push(format!(
        "A terminal such as Ghostty keeps some keys for itself: {}, {}, Shift+PageUp and PageDown ({}, or the wheel).",
        with_alternative("Ctrl+Shift+P", Cmd::Palette),
        with_alternative("Ctrl+Shift+F", Cmd::FindInFiles),
        instead_of(Cmd::ScrollHistory, "Shift+PageUp"),
    ));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_term_program_else_term() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_string())
        };
        assert_eq!(terminal_program(env(&[("TERM_PROGRAM", "ghostty"), ("TERM", "xterm-ghostty")])), "ghostty");
        assert_eq!(terminal_program(env(&[("TERM_PROGRAM", ""), ("TERM", "xterm-256color")])), "xterm-256color");
        assert_eq!(terminal_program(env(&[])), "");
    }

    #[test]
    fn the_notice_names_the_keys_and_about_their_alternatives_from_the_bindings() {
        assert_eq!(notice(), "This terminal cannot send Ctrl+Shift+P/Z/F or Shift+Enter · see About");
        let about = about_lines(Keyboard::Missing, false).join("\n");
        for named in [
            "Ctrl+Shift+P (Command palette: F1 or Ctrl+P)",
            "Ctrl+Shift+Z (Redo: Ctrl+Y)",
            "Ctrl+Shift+F (Find in files: Ctrl+K s p)",
            "Shift+Enter (previous match: the find bar's back arrow)",
            "Ghostty, kitty, WezTerm and iTerm2",
        ] {
            assert!(about.contains(named), "{named}: {about}");
        }
    }

    #[test]
    fn about_says_what_the_startup_query_found() {
        assert_eq!(about_lines(Keyboard::Present, false), ["Keyboard: kitty keyboard protocol; every key arrives"]);
        assert_eq!(
            about_lines(Keyboard::Missing, false),
            [
                "Keyboard: no kitty keyboard protocol. Keys this terminal cannot send:",
                "  Ctrl+Shift+P (Command palette: F1 or Ctrl+P)",
                "  Ctrl+Shift+Z (Redo: Ctrl+Y)",
                "  Ctrl+Shift+F (Find in files: Ctrl+K s p)",
                "  Shift+Enter (previous match: the find bar's back arrow)",
                "  Ghostty, kitty, WezTerm and iTerm2 send them.",
            ]
        );
        assert_eq!(
            about_lines(Keyboard::NotAsked, true),
            ["Keyboard: the Windows console; Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter arrive"]
        );
        assert_eq!(about_lines(Keyboard::NotAsked, false), ["Keyboard: not asked"]);
    }
}
