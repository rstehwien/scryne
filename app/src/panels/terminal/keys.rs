//! Keystroke to PTY byte encoding (xterm conventions).
//!
//! Plain printable text is deliberately *not* encoded here: it reaches the
//! terminal through the platform input handler (so IME composition and
//! keyboard layouts work), and encoding it here too would send it twice.

use alacritty_terminal::term::TermMode;
use gpui_kit::Keystroke;

/// Bytes for a keystroke the terminal handles itself, or `None` to let it
/// fall through (printable text to the input handler, platform-modifier
/// shortcuts to the app). Shift+Enter sends `shift_enter`.
pub fn to_esc(ks: &Keystroke, mode: TermMode, shift_enter: &[u8]) -> Option<Vec<u8>> {
    let m = &ks.modifiers;
    if m.platform || composes_text(ks) {
        return None;
    }
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    // xterm modifier parameter: 1 + shift + 2*alt + 4*ctrl.
    let modifier = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    let modified = modifier > 1;

    let csi_letter = |letter: char| -> Vec<u8> {
        if modified {
            format!("\x1b[1;{modifier}{letter}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{letter}").into_bytes()
        } else {
            format!("\x1b[{letter}").into_bytes()
        }
    };
    let tilde = |code: u8| -> Vec<u8> {
        if modified { format!("\x1b[{code};{modifier}~").into_bytes() } else { format!("\x1b[{code}~").into_bytes() }
    };
    let ss3 = |letter: char| -> Vec<u8> {
        if modified { format!("\x1b[1;{modifier}{letter}").into_bytes() } else { format!("\x1bO{letter}").into_bytes() }
    };
    let alt_prefix = |bytes: &[u8]| -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        if m.alt {
            out.push(0x1b);
        }
        out.extend_from_slice(bytes);
        out
    };

    let bytes = match ks.key.as_str() {
        "up" => csi_letter('A'),
        "down" => csi_letter('B'),
        "right" => csi_letter('C'),
        "left" => csi_letter('D'),
        "home" => csi_letter('H'),
        "end" => csi_letter('F'),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "f1" => ss3('P'),
        "f2" => ss3('Q'),
        "f3" => ss3('R'),
        "f4" => ss3('S'),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        "enter" if m.shift && !m.alt && !m.control => shift_enter.to_vec(),
        "enter" => alt_prefix(b"\r"),
        "escape" => alt_prefix(b"\x1b"),
        "tab" if m.shift => b"\x1b[Z".to_vec(),
        "tab" => alt_prefix(b"\t"),
        "backspace" if m.control => alt_prefix(b"\x08"),
        "backspace" => alt_prefix(b"\x7f"),
        "space" if m.control => alt_prefix(b"\0"),
        "space" if m.alt => b"\x1b ".to_vec(),
        key if m.control => alt_prefix(&[control_code(key)?]),
        key if m.alt => {
            // Alt as an ESC prefix (meta sends escape). With shift, the
            // shifted character is in `key_char` (`!` for alt-shift-1); the
            // platforms usually fold shift into `key` already.
            let shifted = ks.key_char.as_deref().filter(|c| c.chars().count() == 1 && !c.starts_with(char::is_control));
            let text = match (m.shift, shifted) {
                (true, Some(c)) => c.to_string(),
                (true, None) => key.to_uppercase(),
                (false, _) => key.to_string(),
            };
            if text.chars().count() != 1 {
                return None;
            }
            alt_prefix(text.as_bytes())
        }
        _ => return None,
    };
    Some(bytes)
}

/// Whether the keystroke's modifiers compose a character the person means to
/// type, which then reaches the PTY through the input handler like any other
/// text (the platform delivers `key_char` when the key event propagates):
/// - macOS: Option is Meta only when it does not change the character
///   (`key_char` is `None` or the unmodified key). Option+L is `@` on German
///   layouts, Option+5 is `[`, Option+7 is `|`. On US layouts this means
///   Option+letter types the symbol (as Terminal.app does by default), so
///   Meta needs a future "Option as Meta" setting.
/// - Linux and Windows: `AltGr` arrives as ctrl+alt with a `key_char` that
///   differs from the key (AltGr+Q is `@` on German layouts). Ctrl+alt+letter
///   without a layout mapping has no `key_char` and stays ESC + C0.
fn composes_text(ks: &Keystroke) -> bool {
    composes_text_on(ks, crate::platform::MACOS)
}

fn composes_text_on(ks: &Keystroke, macos: bool) -> bool {
    let m = &ks.modifiers;
    let Some(typed) = ks.key_char.as_deref() else { return false };
    // Named keys (space, enter, arrows) keep their encodings.
    if ks.key.chars().count() != 1 || typed.is_empty() || typed.starts_with(char::is_control) {
        return false;
    }
    let plain = if m.shift { ks.key.to_uppercase() } else { ks.key.clone() };
    let changed = typed != plain && typed != ks.key;
    if macos { m.alt && !m.control && changed } else { m.alt && m.control && changed }
}

/// The C0 control code for Ctrl+`key`, if the key has one.
fn control_code(key: &str) -> Option<u8> {
    let mut chars = key.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => c as u8 - b'a' + 1,
        '@' | '2' => 0x00,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' | '~' | '`' => 0x1e,
        '_' | '-' | '/' | '7' => 0x1f,
        '8' | '?' => 0x7f,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esc(s: &'static str, mode: TermMode) -> Option<Vec<u8>> {
        to_esc(&Keystroke::parse(s).unwrap(), mode, b"\x1b\r")
    }

    #[test]
    fn shift_enter_sends_what_it_is_given() {
        let shift_enter = |sends: &[u8]| to_esc(&Keystroke::parse("shift-enter").unwrap(), TermMode::empty(), sends);
        assert_eq!(shift_enter(b"\n"), Some(b"\n".to_vec()));
        // Enter, and Shift+Enter with other modifiers, keep their encodings.
        let plain = |s: &'static str| to_esc(&Keystroke::parse(s).unwrap(), TermMode::empty(), b"\n");
        assert_eq!(plain("enter"), Some(b"\r".to_vec()));
        assert_eq!(plain("alt-enter"), Some(b"\x1b\r".to_vec()));
        assert_eq!(plain("alt-shift-enter"), Some(b"\x1b\r".to_vec()));
        assert_eq!(plain("ctrl-shift-enter"), Some(b"\r".to_vec()));
    }

    #[test]
    fn printable_text_falls_through() {
        assert_eq!(esc("a", TermMode::empty()), None);
        assert_eq!(esc("shift-a", TermMode::empty()), None);
        assert_eq!(esc("space", TermMode::empty()), None);
    }

    #[test]
    fn control_and_special_keys() {
        assert_eq!(esc("ctrl-c", TermMode::empty()), Some(vec![3]));
        assert_eq!(esc("enter", TermMode::empty()), Some(b"\r".to_vec()));
        assert_eq!(esc("backspace", TermMode::empty()), Some(vec![0x7f]));
        assert_eq!(esc("up", TermMode::empty()), Some(b"\x1b[A".to_vec()));
        assert_eq!(esc("up", TermMode::APP_CURSOR), Some(b"\x1bOA".to_vec()));
        assert_eq!(esc("ctrl-right", TermMode::empty()), Some(b"\x1b[1;5C".to_vec()));
        assert_eq!(esc("alt-b", TermMode::empty()), Some(b"\x1bb".to_vec()));
        assert_eq!(esc("shift-tab", TermMode::empty()), Some(b"\x1b[Z".to_vec()));
        assert_eq!(esc("f5", TermMode::empty()), Some(b"\x1b[15~".to_vec()));
    }

    #[test]
    fn alt_shift_uses_the_shifted_character() {
        // On macOS a key_char other than the key could be Option's own
        // character (German Option+Shift+7 is `\`), so `!` is typed, not Meta.
        let alt_shift_1 = if crate::platform::MACOS { None } else { Some(b"\x1b!".to_vec()) };
        assert_eq!(esc("alt-shift-1->!", TermMode::empty()), alt_shift_1);
        assert_eq!(esc("alt-shift-a->A", TermMode::empty()), Some(b"\x1bA".to_vec()));
        assert_eq!(esc("alt-shift-a", TermMode::empty()), Some(b"\x1bA".to_vec()));
        assert_eq!(esc("alt-!", TermMode::empty()), Some(b"\x1b!".to_vec()));
    }

    #[test]
    fn composed_characters_are_typed_not_meta() {
        let ks = |s: &'static str| Keystroke::parse(s).unwrap();
        // macOS Option: German Option+L is `@`; US Option+B is `∫`.
        assert!(composes_text_on(&ks("alt-l->@"), true));
        assert!(composes_text_on(&ks("alt-b->∫"), true));
        assert!(composes_text_on(&ks("alt-shift-a->Å"), true));
        // Option that changes nothing (or no key_char) stays Meta.
        assert!(!composes_text_on(&ks("alt-b->b"), true));
        assert!(!composes_text_on(&ks("alt-b"), true));
        assert!(!composes_text_on(&ks("alt-shift-a->A"), true));
        assert!(!composes_text_on(&ks("alt-space-> "), true));
        assert!(!composes_text_on(&ks("ctrl-alt-l->@"), true));
        // Linux / Windows: plain Alt is always Meta; AltGr (ctrl+alt) types.
        assert!(!composes_text_on(&ks("alt-l->@"), false));
        assert!(composes_text_on(&ks("ctrl-alt-q->@"), false));
        assert!(composes_text_on(&ks("ctrl-alt-8->["), false));
        assert!(!composes_text_on(&ks("ctrl-alt-a"), false));
        assert!(!composes_text_on(&ks("ctrl-alt-1->1"), false));
        // Through to_esc on this platform: AltGr / Option text falls through.
        let altgr = if crate::platform::MACOS { "alt-l->@" } else { "ctrl-alt-q->@" };
        assert_eq!(esc(altgr, TermMode::empty()), None);
        assert_eq!(esc("ctrl-alt-a", TermMode::empty()), Some(vec![0x1b, 0x01]));
    }
}
