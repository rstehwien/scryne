//! What a terminal sends for keys, pastes and the mouse: the bytes an
//! xterm-compatible terminal writes to the program, with SGR mouse
//! reporting (`CSI < b ; x ; y M`).

use scryne_protocol::screen::Modes;

/// A key as a terminal sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    /// A letter or one of `@[\]^_` with Ctrl; Ctrl+Space is NUL.
    Ctrl(char),
    /// Esc, then the character.
    Alt(char),
    Enter,
    Esc,
    Tab,
    BackTab,
    Backspace,
    Delete,
    Up,
    Down,
    Right,
    Left,
    Home,
    End,
    PageUp,
    PageDown,
    /// F1 to F12.
    F(u8),
}

impl Key {
    /// The bytes for this key, with arrows and Home and End in application
    /// mode when the program asked for it.
    pub fn bytes(self, modes: &Modes) -> Vec<u8> {
        let cursor = |last: char| {
            if modes.application_cursor { format!("\x1bO{last}") } else { format!("\x1b[{last}") }.into_bytes()
        };
        match self {
            Self::Char(c) => c.to_string().into_bytes(),
            Self::Ctrl(c) => vec![control(c)],
            Self::Alt(c) => format!("\x1b{c}").into_bytes(),
            Self::Enter => b"\r".to_vec(),
            Self::Esc => b"\x1b".to_vec(),
            Self::Tab => b"\t".to_vec(),
            Self::BackTab => b"\x1b[Z".to_vec(),
            Self::Backspace => b"\x7f".to_vec(),
            Self::Delete => b"\x1b[3~".to_vec(),
            Self::Up => cursor('A'),
            Self::Down => cursor('B'),
            Self::Right => cursor('C'),
            Self::Left => cursor('D'),
            Self::Home => cursor('H'),
            Self::End => cursor('F'),
            Self::PageUp => b"\x1b[5~".to_vec(),
            Self::PageDown => b"\x1b[6~".to_vec(),
            Self::F(n) => function(n),
        }
    }
}

/// The control byte for Ctrl and `c`.
fn control(c: char) -> u8 {
    let byte = u8::try_from(c.to_ascii_uppercase()).unwrap_or_else(|_| panic!("Ctrl+{c} has no control byte"));
    match byte {
        b' ' => 0,
        b'@'..=b'_' => byte & 0x1f,
        _ => panic!("Ctrl+{c} has no control byte"),
    }
}

fn function(n: u8) -> Vec<u8> {
    let code = match n {
        1..=4 => return format!("\x1bO{}", ['P', 'Q', 'R', 'S'][usize::from(n - 1)]).into_bytes(),
        5 => 15,
        6..=10 => n + 11,
        11 | 12 => n + 12,
        _ => panic!("F{n} is not a function key"),
    };
    format!("\x1b[{code}~").into_bytes()
}

/// Pasted text as a terminal sends it: each line break a CR, as xterm, VTE
/// and Windows Terminal send one, and bracketed when the program turned
/// bracketed paste on.
pub fn paste(text: &str, modes: &Modes) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if modes.bracketed_paste { format!("\x1b[200~{text}\x1b[201~").into_bytes() } else { text.into_bytes() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    fn code(self) -> u16 {
        match self {
            Self::Left => 0,
            Self::Middle => 1,
            Self::Right => 2,
        }
    }
}

/// One mouse report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Press(Button),
    Release(Button),
    /// Motion with the button held.
    Drag(Button),
    /// Motion with no button held.
    Move,
    WheelUp,
    WheelDown,
}

/// The SGR report of `pointer` at the 0-based cell `col`, `row`.
pub fn sgr(pointer: Pointer, col: u16, row: u16) -> Vec<u8> {
    let (code, end) = match pointer {
        Pointer::Press(button) => (button.code(), 'M'),
        Pointer::Release(button) => (button.code(), 'm'),
        Pointer::Drag(button) => (32 + button.code(), 'M'),
        Pointer::Move => (35, 'M'),
        Pointer::WheelUp => (64, 'M'),
        Pointer::WheelDown => (65, 'M'),
    };
    format!("\x1b[<{code};{};{}{end}", u32::from(col) + 1, u32::from(row) + 1).into_bytes()
}

#[cfg(test)]
mod tests {
    use scryne_protocol::screen::{Mouse, MouseEncoding};

    use super::*;

    fn modes(application_cursor: bool, bracketed_paste: bool) -> Modes {
        Modes {
            application_cursor,
            application_keypad: false,
            bracketed_paste,
            focus_events: false,
            mouse: Mouse::Off,
            mouse_encoding: MouseEncoding::Legacy,
        }
    }

    #[test]
    fn keys_send_what_an_xterm_sends() {
        let normal = modes(false, false);
        let bytes = |key: Key| key.bytes(&normal);
        assert_eq!(bytes(Key::Ctrl('p')), b"\x10");
        assert_eq!(bytes(Key::Ctrl('K')), b"\x0b");
        assert_eq!(bytes(Key::Ctrl(']')), b"\x1d");
        assert_eq!(bytes(Key::Ctrl(' ')), b"\0");
        assert_eq!(bytes(Key::Alt('x')), b"\x1bx");
        assert_eq!(bytes(Key::Char('é')), "é".as_bytes());
        assert_eq!(bytes(Key::Enter), b"\r");
        assert_eq!(bytes(Key::BackTab), b"\x1b[Z");
        assert_eq!(bytes(Key::Up), b"\x1b[A");
        assert_eq!(Key::Up.bytes(&modes(true, false)), b"\x1bOA");
        assert_eq!(bytes(Key::F(1)), b"\x1bOP");
        assert_eq!(bytes(Key::F(5)), b"\x1b[15~");
        assert_eq!(bytes(Key::F(6)), b"\x1b[17~");
        assert_eq!(bytes(Key::F(10)), b"\x1b[21~");
        assert_eq!(bytes(Key::F(12)), b"\x1b[24~");
        assert_eq!(bytes(Key::PageDown), b"\x1b[6~");
    }

    #[test]
    fn a_paste_is_bracketed_only_when_the_program_asked() {
        assert_eq!(paste("a\nb", &modes(false, true)), b"\x1b[200~a\rb\x1b[201~");
        assert_eq!(paste("a\nb\r\n", &modes(false, false)), b"a\rb\r", "line breaks as CR");
    }

    #[test]
    fn mouse_reports_are_sgr_at_one_based_cells() {
        assert_eq!(sgr(Pointer::Press(Button::Left), 0, 0), b"\x1b[<0;1;1M");
        assert_eq!(sgr(Pointer::Release(Button::Right), 9, 4), b"\x1b[<2;10;5m");
        assert_eq!(sgr(Pointer::Drag(Button::Left), 3, 2), b"\x1b[<32;4;3M");
        assert_eq!(sgr(Pointer::Move, 3, 2), b"\x1b[<35;4;3M");
        assert_eq!(sgr(Pointer::WheelUp, 0, 1), b"\x1b[<64;1;2M");
        assert_eq!(sgr(Pointer::WheelDown, 0, 1), b"\x1b[<65;1;2M");
    }
}
