#!/usr/bin/env python3
"""Run a command in a PTY, answer the OSC 7501 query, and print each OSC
report with a timestamp.

Scryne's Phase 0 probe of what an agent reports over OSC 7501 before Scryne
parses it (design section 3). The PTY answers like Scryne will: the 7501
query is answered before anything else in the same read, then the usual
terminal queries (DA1, cursor position, colours), so the agent sees a
terminal that speaks 7501.

  scripts/ptyprobe.py [options] -- COMMAND [ARGS...]

Without --step the probe is interactive: your keystrokes go to the command
and its screen is shown. With --step it is scripted: each step waits for a
regular expression in the output (escape sequences removed) and then types
its text. Escapes in TEXT: \\r, \\n, \\e, \\t.

  --step 'REGEX=>TEXT'  type TEXT once REGEX appears (in order)
  --quiet SECONDS       a step whose REGEX is empty waits for this much quiet
  --timeout SECONDS     stop the command after this long (default 120)
  --scrub NAME          remove NAME from the command's environment (repeat)
  --log FILE            also write the raw output there
  --size COLSxROWS      the terminal size (default 120x40)

Each report prints as `+12.345s OSC 7501 state=blocked:kind=permission ...`
on stderr in interactive mode, stdout in scripted mode, with base64 fields
(`msg`, `title`) decoded.
"""

import argparse
import base64
import codecs
import fcntl
import os
import pty
import re
import select
import signal
import struct
import sys
import termios
import time
import tty

# One escape sequence, anchored at an ESC: CSI; OSC or another string
# sequence ending in BEL or ST; or ESC, intermediates and a final byte (the
# charset selects and DECSC/DECRC that TUIs use). An ESC that matches none
# of these yet is the start of a sequence split across reads.
SEQUENCE = re.compile(
    rb"\x1b\[[0-?]*[ -/]*[@-~]"
    rb"|\x1b\](?P<osc>[^\x07\x1b]*)(?:\x07|\x1b\\)"
    rb"|\x1b[PX^_][^\x1b]*\x1b\\"
    rb"|\x1b[ -/]*(?![\[\]PX^_])[0-~]",
    re.DOTALL,
)
CURSOR_MOVE = re.compile(rb"\x1b\[[\d;]*[CGHfd]")
# Longer than any sequence a TUI sends: a stream this broken is shown as text.
MAX_TAIL = 65536

QUERY_7501 = b"7501;?"
REPLY_7501 = b"\x1b]7501;?\x1b\\"
DA1 = re.compile(rb"\x1b\[0?c")
REPLY_DA1 = b"\x1b[?62;22c"
DSR_CURSOR = b"\x1b[6n"
COLORS = {b"10;?": b"rgb:d8d8/dede/e9e9", b"11;?": b"rgb:1e1e/2222/2a2a"}


def unescape(text):
    return (text.replace("\\e", "\x1b").replace("\\r", "\r").replace("\\n", "\n").replace("\\t", "\t")).encode()


def describe(code, payload):
    """One OSC report as a line, with 7501's base64 fields decoded."""
    text = payload.decode("utf-8", "replace")
    if code == b"7501":
        fields = []
        for pair in text.split(":"):
            key, _, value = pair.partition("=")
            if key in ("msg", "title") and value:
                try:
                    value = repr(base64.b64decode(value, validate=True).decode("utf-8", "replace"))
                except ValueError:
                    value += " (not base64)"
            fields.append(f"{key}={value}" if _ else key)
        text = " ".join(fields)
    return f"OSC {code.decode(errors='replace')} {text}"


class Probe:
    def __init__(self, args):
        self.args = args
        self.started = time.monotonic()
        self.tail = b""
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.plain = ""
        self.matched = 0
        self.last_output = self.started
        self.steps = list(args.step or [])
        self.log = None
        self.report = sys.stdout if self.steps else sys.stderr
        self.reports = 0

    def stamp(self):
        return f"+{time.monotonic() - self.started:7.3f}s"

    def scan(self, fd, data):
        """Answer the terminal queries in `data`, the 7501 one first; print
        each OSC report; add the text to `plain`. A sequence split across
        reads waits in `tail` for the rest."""
        buf = self.tail + data
        self.tail = b""
        text, replies, answered_7501 = [], [], False
        pos = 0
        while pos < len(buf):
            esc = buf.find(b"\x1b", pos)
            if esc < 0:
                text.append(buf[pos:])
                break
            text.append(buf[pos:esc])
            match = SEQUENCE.match(buf, esc)
            if match is None:
                if len(buf) - esc <= MAX_TAIL:
                    self.tail = buf[esc:]
                else:
                    text.append(buf[esc:])
                break
            seq, osc = match.group(0), match.group("osc")
            if osc == QUERY_7501:
                answered_7501 = True
            elif osc in COLORS:
                replies.append(b"\x1b]" + osc[:2] + b";" + COLORS[osc] + b"\x1b\\")
            elif osc is not None:
                code, _, payload = osc.partition(b";")
                print(f"{self.stamp()} {describe(code, payload)}", file=self.report, flush=True)
                self.reports += 1
            elif DA1.fullmatch(seq):
                replies.append(REPLY_DA1)
            elif seq == DSR_CURSOR:
                replies.append(b"\x1b[1;1R")
            elif CURSOR_MOVE.fullmatch(seq):
                # TUIs move the cursor instead of printing spaces between words.
                text.append(b" ")
            pos = match.end()
        if answered_7501:
            replies.insert(0, REPLY_7501)
            print(f"{self.stamp()} answered the 7501 query", file=self.report, flush=True)
        if replies:
            os.write(fd, b"".join(replies))
        self.plain += self.decoder.decode(b"".join(text))

    def next_step(self, fd):
        if not self.steps:
            return
        pattern, _, text = self.steps[0].partition("=>")
        now = time.monotonic()
        if pattern:
            ready = re.search(pattern, self.plain[self.matched:]) is not None
        else:
            ready = now - self.last_output >= self.args.quiet
        if ready:
            self.steps.pop(0)
            self.matched = len(self.plain)
            print(f"{self.stamp()} step: typed {text!r}", file=self.report, flush=True)
            # One write, so a key's escape sequence arrives whole; a lone Esc
            # key is a step of its own.
            os.write(fd, unescape(text))

    def run(self):
        if not self.args.log:
            return self.drive()
        with open(self.args.log, "wb") as self.log:
            return self.drive()

    def drive(self):
        cols, rows = (int(n) for n in self.args.size.split("x"))
        env = dict(os.environ)
        for name in self.args.scrub or []:
            env.pop(name, None)
        env.update(TERM="xterm-256color", COLORTERM="truecolor", TERM_PROGRAM="scryne-ptyprobe")
        pid, fd = pty.fork()
        if pid == 0:
            os.execvpe(self.args.command[0], self.args.command, env)
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        interactive = not self.steps and sys.stdin.isatty()
        saved = termios.tcgetattr(0) if interactive else None
        if interactive:
            tty.setraw(0)
        deadline = self.started + self.args.timeout
        status = None
        try:
            while time.monotonic() < deadline:
                inputs = [fd, 0] if interactive else [fd]
                ready, _, _ = select.select(inputs, [], [], 0.05)
                if fd in ready:
                    try:
                        data = os.read(fd, 65536)
                    except OSError:
                        break
                    if not data:
                        break
                    self.last_output = time.monotonic()
                    self.scan(fd, data)
                    if self.log:
                        self.log.write(data)
                    if interactive:
                        os.write(1, data)
                if 0 in ready:
                    os.write(fd, os.read(0, 1024))
                self.next_step(fd)
                if status is None:
                    done, code = os.waitpid(pid, os.WNOHANG)
                    if done:
                        # Keep reading what it wrote before exiting, to EOF.
                        status = code
                        deadline = min(deadline, time.monotonic() + 2)
            else:
                print(f"{self.stamp()} timeout; stopping the command", file=self.report, flush=True)
        finally:
            if saved is not None:
                termios.tcsetattr(0, termios.TCSADRAIN, saved)
            if status is None:
                try:
                    os.kill(pid, signal.SIGHUP)
                    time.sleep(0.5)
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                os.waitpid(pid, 0)
        if not interactive:
            tail = [line.rstrip() for line in self.plain.replace("\r", "\n").split("\n") if line.strip()]
            print(f"{self.stamp()} last screen lines:", *("  | " + line for line in tail[-8:]),
                  sep="\n", file=self.report, flush=True)
        print(f"{self.stamp()} done: {self.reports} OSC reports; unfinished steps: {len(self.steps)}",
              file=self.report, flush=True)
        return 0 if not self.steps else 1


def main():
    parser = argparse.ArgumentParser(description="Run a command in a PTY and print its OSC reports.")
    parser.add_argument("--step", action="append", metavar="REGEX=>TEXT")
    parser.add_argument("--quiet", type=float, default=2.0)
    parser.add_argument("--timeout", type=float, default=120.0)
    parser.add_argument("--scrub", action="append", metavar="NAME")
    parser.add_argument("--log")
    parser.add_argument("--size", default="120x40")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.command[:1] == ["--"]:
        args.command = args.command[1:]
    if not args.command:
        parser.error("no command given")
    for step in args.step or []:
        try:
            re.compile(step.partition("=>")[0])
        except re.error as err:
            parser.error(f"--step {step!r}: {err}")
    return Probe(args).run()


if __name__ == "__main__":
    sys.exit(main())
