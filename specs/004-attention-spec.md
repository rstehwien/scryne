# Spec 004-attention: agent status on every session

## Goal

Every session shows, from its agent's reports, whether it needs the owner, is working, finished or failed, including an agent typed by hand into a plain terminal.

## Requirements

### R1 Capture

1. Every session scans its raw PTY output for OSC 7501, 3008 and 7. A payload may span reads; one over 4 KiB is dropped.
2. On `7501;?` the session replies `ESC ] 7501 ; ? ESC \`, ahead of any reply the terminal makes to bytes later in the same read.
3. A 7501 report is `:`-separated `key=value` pairs. `state` is required: `idle`, `working`, `blocked`, `done`, `error` or `clear`. `kind` is `permission`, `question` (the default with `blocked`) or `auth`; `app` is at most 32 bytes; `msg` and `title` are base64. Unknown keys are ignored.
4. A bad value for a known key, or a control character in decoded text, drops the report. `msg` is cut to 200 characters.
5. A session keeps one 7501 record per `id`, up to 256; a report with no `id` uses the empty id. It shows its most urgent record: blocked, error, done, working, idle. `clear` with an `id` drops that record; without one, all records.
6. OSC 3008 `start` and `end` of `type=command` mark command boundaries.
7. OSC 3008 `cwd`, else OSC 7, is the live cwd when its host is this machine. It persists, fills `{cwd}`, and is where a session restores. New session defaults to it, else to the start directory.
8. A report never makes Scryne write to a PTY, apart from the R1.2 reply, and no button acts on a report.

### R2 Status

1. A session's status is one of:

   | State | Entered by | Left by |
   | --- | --- | --- |
   | `unknown` | spawn; return to the shell | any report |
   | `working` | 7501 `working` | another 7501 report; exit |
   | `needs-permission`, `needs-input`, `needs-auth` | 7501 `blocked` with that `kind`; a watch pattern's `state` (default `needs-input`) | another 7501 report; exit; R2.4 |
   | `done` | 7501 `done`; 7501 `idle` straight after `working` when the owner typed since the previous `idle`; BEL in an agent whose status is `unknown` | typing (to `idle`); 7501 `working` or `blocked` |
   | `error` | 7501 `error` | as `done` |
   | `idle` | 7501 `idle` | any report |
   | `exited` | the PTY child exited | restart; close |

2. **Typing** is key, IME or paste input from the panel, not lines Scryne types or mouse reports.
3. A 7501 status changes only as R2.1 lists; for 30 minutes after the last 7501 report, a watch pattern only sets unread.
4. When Enter is typed, a pattern status gives way to the status it replaced, or `unknown`.
5. The agent returns to the shell, and its 7501 records are dropped, when a `clear` leaves none or when the command that made it an agent ends. That command is the profile's `command`, else the one running when the first 7501 report since spawn or the last return arrived.
6. An exit shows as `error` when its code is non-zero or a signal ended it, except SIGINT, SIGTERM or SIGHUP after the owner typed.

### R3 Agents

1. A session is an agent from its spawn from an agent profile, or from its first 7501 report, until it returns to the shell; a later report makes it one again. The quit prompt, Close folder's warning and where a new agent's tab opens use this test.
2. While a session is an agent, its 7501 `app` glyph follows the profile's `icon` in the icon chain, and its 7501 `title` follows the OSC 0/2 title in the label chain.
3. The quit prompt shows each agent's status beside its label.
4. On relaunch, an agent-profile session whose agent had returned to the shell before quit shows the "agent not running" banner instead of resuming. A session that was an agent only through 7501 reports restores as a shell with that banner from the first agent profile whose `icon` glyph matches its last `app`.

### R4 Unread

1. A session becomes unread when its status enters `done`, `error` or `exited`, on BEL and on a pattern match, unless it has keyboard focus. This happens at most once in 30 s per `state` and `kind`.
2. Unread clears after 1 s of keyboard focus, and on typing. Focus in R4 means keyboard focus in the active window. Focus never changes a status.
3. **Next attention** (Ctrl+Shift+A) focuses the next session after the focused one, wrapping, in this order: needs-*, `error`, `done` (unread first) or unread exit 0, each oldest first by when it entered its state. It reveals the area and changes no status.

### R5 Indicators

1. One helper draws the badge on the tab icon, for tabs and the tab menu. The first matching row wins:

   | Condition | Badge |
   | --- | --- |
   | needs-* | amber circle: lock, `?` or key |
   | `error` | red ✕ circle while unread, red outline once read |
   | unread `done` or exit 0 | green check |
   | other unread (BEL, pattern) | blue dot |
   | `done`, read | outlined green check |
   | `working` | small grey ring, no animation |
   | `exited`, read | grey square, title dimmed |

   An unread session's title is semibold.
2. The tab tooltip shows the status and its source, with "inferred" for an inferred `done`.
3. The title bar shows an amber count of needs-* and `error` sessions and a green count of unread `done` and exit 0, each hidden at zero; clicking either runs Next attention.

## Acceptance criteria

- `cargo build`, `cargo test --lib` and the headless trial pass in `app/` on Linux.
- Unit tests cover each rule in R1 to R4, including split reads, a remote host, a second agent run in one shell, and Codex's start (`idle`, `working`, `idle` with no typing) giving no `done`.
- Headless trial checks, with fake agents printing OSC from `bash --norc`, cover the `7501;?` reply, each badge row and count, unread versus needs-* under focus, repeated Next attention, a hand-typed agent from report to relaunch, and the live cwd.
- Owner checks on Linux: `claude` typed in a plain terminal shows its icon and `idle` within 2 s, and after `/exit` the terminal icon, off the quit prompt. A permission request shows needs-permission until approved, whatever the focus. Codex, pi and Antigravity reach `idle` through 7501 with no configuration, and Codex shows no `done` before a prompt. A tunnel's `Password:` pattern holds needs-auth until Enter.
