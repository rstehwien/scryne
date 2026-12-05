#!/usr/bin/env python3
"""Shows what a terminal sends to a full-screen app, as scry sees it.

Enters the alternate screen with SGR mouse reporting and bracketed paste on,
as scry does, and names each key, click and paste it receives next to the
raw bytes. A key that prints nothing was kept by the terminal (or the
multiplexer). Press q alone to quit; the transcript is printed again on the
normal screen so it stays. See docs/tui-design.md, "Terminal emulator
collisions".

  python3 -I scripts/keyprobe.py            legacy keys (scry today)
  python3 -I scripts/keyprobe.py --kitty    also push kitty keyboard flag 1
  python3 -I scripts/keyprobe.py --nomouse  no mouse reporting

Unix only (termios). On Windows, run it inside WSL or over SSH.
"""

import os
import re
import sys
import termios
import tty

TILDE = {
    2: "Insert", 3: "Delete", 5: "PageUp", 6: "PageDown", 13: "F3",
    15: "F5", 17: "F6", 18: "F7", 19: "F8", 20: "F9", 21: "F10", 23: "F11", 24: "F12",
    200: "paste start", 201: "paste end",
}
LETTER = {
    "A": "Up", "B": "Down", "C": "Right", "D": "Left", "H": "Home", "F": "End",
    "P": "F1", "Q": "F2", "R": "F3", "S": "F4", "Z": "Shift+Tab",
}
KITTY_NAMES = {9: "Tab", 13: "Enter", 27: "Esc", 127: "Backspace", 32: "Space"}
CONTROL_NAMES = {0x09: "Tab (= Ctrl+I)", 0x0D: "Enter (= Ctrl+M)", 0x1B: "Esc", 0x7F: "Backspace", 0x0A: "Ctrl+J (line feed)", 0x08: "Ctrl+H or Ctrl+Backspace", 0x00: "Ctrl+Space or Ctrl+@"}

TOKEN = re.compile(
    rb"\x1b\[<\d+;\d+;\d+[Mm]"  # SGR mouse
    rb"|\x1b\[[?>]?[\d;:]*[ -/]*[@-~]"  # CSI
    rb"|\x1bO[ -~]"  # SS3
    rb"|\x1b[\x00-\x7f]"  # Alt+key
    rb"|[\x00-\x1f\x7f]"  # control byte
    rb"|[^\x00-\x1f\x7f\x1b]+",  # text
    re.S,
)


def mods(param):
    """xterm and kitty modifier parameter (1 + bits) as a prefix."""
    bits = int(param.split(":")[0] or 1) - 1
    names = ["Shift", "Alt", "Ctrl", "Super", "Hyper", "Meta"]
    return "".join(f"{name}+" for i, name in enumerate(names) if bits & (1 << i))


def mouse(button, x, y, final):
    b = int(button)
    prefix = "".join(n for bit, n in ((16, "Ctrl+"), (8, "Alt+"), (4, "Shift+")) if b & bit)
    base = b & ~(4 | 8 | 16 | 32)
    if base >= 64:
        what = {64: "wheel up", 65: "wheel down", 66: "wheel left", 67: "wheel right"}.get(base, f"button {base}")
    else:
        what = ["left", "middle", "right", "no button"][base & 3]
        what += " drag" if b & 32 else (" press" if final == "M" else " release")
    return f"mouse {prefix}{what} at {x},{y}"


def describe(tok):
    s = tok.decode("latin-1")
    if m := re.fullmatch(r"\x1b\[<(\d+);(\d+);(\d+)([Mm])", s):
        return mouse(*m.groups())
    if m := re.fullmatch(r"\x1b\[\?(\d+)u", s):
        return f"kitty keyboard supported (reply to query, flags {m[1]})"
    if m := re.fullmatch(r"\x1b\[(\d+)(?::\d*)*(?:;([\d:]*))?(?:;[\d:]*)?u", s):
        code = int(m[1])
        key = KITTY_NAMES.get(code) or (chr(code) if 32 < code < 0x110000 else f"key {code}")
        event = ""
        if m[2] and ":" in m[2]:
            event = {"2": " (repeat)", "3": " (release)"}.get(m[2].split(":")[1], "")
        return f"{mods(m[2] or '1')}{key}{event} (kitty)"
    if m := re.fullmatch(r"\x1b\[(\d+)(?:;([\d:]+))?~", s):
        return mods(m[2] or "1") + TILDE.get(int(m[1]), f"CSI {m[1]} ~")
    if m := re.fullmatch(r"\x1b\[(?:1;)?([\d:]+)?([A-DHFPQRSZ])", s):
        return mods(m[1] or "1") + LETTER[m[2]]
    if m := re.fullmatch(r"\x1bO([A-DHFPQRS])", s):
        return LETTER[m[1]] + (" (application cursor mode)" if m[1] in "ABCDHF" else "")
    if s.startswith("\x1b[") or s.startswith("\x1bO"):
        return "unrecognised sequence"
    if len(s) == 2 and s[0] == "\x1b":
        inner = s[1] if " " < s[1] < "\x7f" else describe(s[1].encode("latin-1"))
        return f"Alt+{inner}"
    if len(s) == 1 and ord(s) < 0x20 or s == "\x7f":
        c = ord(s)
        if c in CONTROL_NAMES:
            return CONTROL_NAMES[c]
        return f"Ctrl+{chr(c + 0x60)}" if c <= 0x1A else f"Ctrl+{chr(c + 0x40)}"
    return f"text {s!r}"


def main():
    kitty = "--kitty" in sys.argv
    mouse_on = "--nomouse" not in sys.argv
    fd = sys.stdin.fileno()
    saved = termios.tcgetattr(fd)
    transcript = []

    def w(s):
        sys.stdout.write(s)
        sys.stdout.flush()

    try:
        tty.setraw(fd)
        w("\x1b[?1049h\x1b[2J\x1b[H\x1b[?2004h")
        if mouse_on:
            w("\x1b[?1000h\x1b[?1002h\x1b[?1006h")
        if kitty:
            w("\x1b[>1u")
        w("\x1b[?u")  # kitty keyboard query; no reply means unsupported
        w(f"keyprobe  kitty={kitty} mouse={mouse_on}  (q alone quits)\r\n\r\n")
        while True:
            data = os.read(fd, 4096)
            if data == b"q":
                break
            for tok in TOKEN.findall(data):
                line = f"{describe(tok):<48} {tok!r}"
                transcript.append(line)
                w(line + "\r\n")
    finally:
        if kitty:
            w("\x1b[<u")
        w("\x1b[?1006l\x1b[?1002l\x1b[?1000l\x1b[?2004l\x1b[?1049l")
        termios.tcsetattr(fd, termios.TCSADRAIN, saved)
    print(f"keyprobe  kitty={kitty} mouse={mouse_on}")
    print("\n".join(transcript) or "(nothing received)")


if __name__ == "__main__":
    main()
