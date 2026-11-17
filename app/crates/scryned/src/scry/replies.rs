//! What `scry attach` passes on from its terminal (spec 011 R5.9). The
//! program's queries reach this terminal as well as the daemon's emulator,
//! which has already answered the ones it models, so this terminal's
//! answers are dropped. Only colour (OSC 4, 10, 11), clipboard (OSC 52) and
//! pixel-size (`CSI 4 ; h ; w t`, `CSI 6 ; h ; w t`) answers go on, as the
//! controller's. Keys, mouse, paste and focus reports go on unchanged.

/// `bytes` read from the terminal, less its answers to queries. Each read is
/// filtered alone: a sequence cut off at the end of a read goes on as it is,
/// so a key such as `Alt+]` is never held back waiting for more.
pub fn keep_input(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != 0x1b {
            out.push(bytes[at]);
            at += 1;
            continue;
        }
        let (end, keep) = match bytes.get(at + 1) {
            Some(b'[') => csi(bytes, at + 2),
            Some(b']') => osc(bytes, at + 2),
            // DCS, SOS, PM and APC: only answers come this way.
            Some(b'P' | b'X' | b'^' | b'_') => string(bytes, at + 2).map_or((None, true), |end| (Some(end), false)),
            _ => (None, true),
        };
        if let Some(end) = end {
            if keep {
                out.extend_from_slice(&bytes[at..end]);
            }
            at = end;
        } else {
            out.push(0x1b);
            at += 1;
        }
    }
    out
}

/// A CSI sequence whose parameters start at `start`: where it ends, and
/// whether it goes on. `None` when the bytes are no whole CSI sequence.
fn csi(bytes: &[u8], start: usize) -> (Option<usize>, bool) {
    let mut at = start;
    while bytes.get(at).is_some_and(|b| (0x30..=0x3f).contains(b)) {
        at += 1;
    }
    let params = &bytes[start..at];
    let inter_start = at;
    while bytes.get(at).is_some_and(|b| (0x20..=0x2f).contains(b)) {
        at += 1;
    }
    let inter = &bytes[inter_start..at];
    let Some(&last) = bytes.get(at).filter(|b| (0x40..=0x7e).contains(*b)) else { return (None, true) };
    let first = params.first().copied();
    let numbers: Vec<&[u8]> = params.split(|b| *b == b';').collect();
    let answer = match last {
        // Device attributes.
        b'c' => matches!(first, Some(b'?' | b'>' | b'=')),
        // Mode reports.
        b'y' => inter == b"$",
        // Status reports.
        b'n' => true,
        // Kitty keyboard flags.
        b'u' => first == Some(b'?'),
        // Cursor position; `CSI 1 ; m R`, with `m` 2 to 16, is F3 with a
        // modifier (a report of row 1 at those columns goes on too).
        b'R' => !(numbers.len() == 2 && numbers[0] == b"1" && is_modifier(numbers[1])),
        // Window reports; 4 and 6 are pixel sizes, the controller's.
        b't' => !matches!(numbers[0], b"4" | b"6"),
        _ => false,
    };
    (Some(at + 1), !answer)
}

/// A key modifier parameter: 2 to 16.
fn is_modifier(number: &[u8]) -> bool {
    std::str::from_utf8(number).ok().and_then(|text| text.parse::<u8>().ok()).is_some_and(|m| (2..=16).contains(&m))
}

/// An OSC string whose number starts at `start`: where it ends, and whether
/// it goes on.
fn osc(bytes: &[u8], start: usize) -> (Option<usize>, bool) {
    let Some(end) = string(bytes, start) else { return (None, true) };
    let number = bytes[start..].split(|b| !b.is_ascii_digit()).next().unwrap_or_default();
    (Some(end), matches!(number, b"4" | b"10" | b"11" | b"52"))
}

/// Where a string from `start`, ended by BEL or `ESC \`, ends.
fn string(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    while at < bytes.len() {
        match bytes[at] {
            0x07 => return Some(at + 1),
            0x1b if bytes.get(at + 1) == Some(&b'\\') => return Some(at + 2),
            _ => at += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_to_queries_the_daemon_models_are_dropped() {
        for answer in [
            &b"\x1b[?64;1;22c"[..],
            b"\x1b[>41;380;0c",
            b"\x1b[?1;2$y",
            b"\x1b[2004;1$y",
            b"\x1b[0n",
            b"\x1b[?1u",
            b"\x1b[12;40R",
            // On row 1, as on a fresh screen; F3 has a modifier of 2 to 16.
            b"\x1b[1;1R",
            b"\x1b[1;80R",
            b"\x1b[8;24;80t",
            b"\x1bP>|xterm(380)\x1b\\",
            b"\x1bP1$r0m\x1b\\",
            b"\x1b_Gi=1;OK\x1b\\",
            b"\x1b]12;rgb:ffff/ffff/ffff\x07",
        ] {
            assert_eq!(keep_input(&[b"a", answer, b"b"].concat()), b"ab", "{}", String::from_utf8_lossy(answer));
        }
    }

    #[test]
    fn colour_clipboard_and_pixel_size_answers_go_on() {
        for answer in [
            &b"\x1b]11;rgb:0000/0000/0000\x1b\\"[..],
            b"\x1b]10;rgb:ffff/ffff/ffff\x07",
            b"\x1b]4;1;rgb:cdcd/0000/0000\x07",
            b"\x1b]52;c;aGVsbG8=\x07",
            b"\x1b[4;480;640t",
            b"\x1b[6;16;8t",
        ] {
            assert_eq!(keep_input(answer), answer, "{}", String::from_utf8_lossy(answer));
        }
    }

    #[test]
    fn keys_mouse_paste_and_focus_go_on() {
        for input in [
            &b"plain text\r"[..],
            b"\x1b",
            b"\x1b[A",
            b"\x1bOP",
            b"\x1b[1;2R",
            b"\x1b[15;5~",
            b"\x1b[97;5u",
            b"\x1b[<0;10;5M",
            b"\x1b[200~pasted\x1b[201~",
            b"\x1b[I",
            b"\x1bx",
            b"\x1b]",
            b"\x1b[",
            "é".as_bytes(),
        ] {
            assert_eq!(keep_input(input), input, "{}", String::from_utf8_lossy(input));
        }
    }
}
