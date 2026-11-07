# Plan 006-attention

## Phase 01 - Capture

Goal: every session reads OSC 7501, 3008 and 7 from its raw output, answers `7501;?` first, and keeps a live cwd (R1.1-R1.4, R1.6-R1.8).

### Tasks
- [ ] Failing tests first, on a pure scanner: a payload split across reads; one over 4 KiB dropped; each 7501 key, base64 `msg` and `title`, a bad value or a control character dropping the report, `msg` cut to 200 characters, unknown keys ignored; `kind` mapped to its needs-* state; 3008 `start`/`end` of `type=command`; 3008 `cwd` over OSC 7; a remote host ignored; `7501;?` seen.
- [ ] `src/sessions/osc.rs`: the scanner, fed from the PTY reader for every session, with or without watch rules.
- [ ] The `7501;?` reply is written to the PTY from inside the read that saw it, before the bytes reach the terminal emulator.
- [ ] The live cwd is kept on the session and saved in the layout. It fills `{cwd}`, is where a session restores, and is what New session offers where spec 003 R4.2 offers a start directory.
- [ ] Trial checks: a fake agent that sends `7501;?` then DA1 gets the 7501 reply first; after `cd`, a new session from that session starts in the live cwd.

### Acceptance criteria
- The tests and trial checks above pass, with `cargo test --lib`, clippy and the full trial.

### Out of scope
- What a report does to status.

### Risks / blockers
- Claude Code reports only when the reply beats DA1. The trial proves the order for a fake agent; a real `claude` is the owner's first check after phase 04.

### Notes
- The reader has no PTY writer for the reply (`app/src/sessions/terminal.rs:561`).
- The line watcher exists only when a profile has watch rules (`terminal.rs:851`).

## Phase 02 - Status

Goal: each session has a status driven by its reports, patterns, typing and exits, as R2 sets out (R1.5, R2).

### Tasks
- [ ] Failing tests first, on a pure status model:
  - each R2.1 row;
  - records per `id`, precedence (blocked, error, working, done, idle) and `clear`;
  - an inferred `done` only after typing, and none for Codex's start;
  - BEL in an `unknown` agent;
  - a pattern only setting unread for 30 minutes after a 7501 report;
  - Enter and `until` ending a pattern status;
  - return to the shell by `clear` and by the agent's command ending, and a second agent run in one shell;
  - exits by code and signal;
  - `monitor`'s exits, its focus exemption, and 130/143 after typing.
- [ ] `src/sessions/status.rs`: the model. The session feeds it reports, pattern matches, typing, BEL, command boundaries and exits.
- [ ] Typing events: key, IME and paste input from the panel. Lines Scryne writes (`command`, resume) are not typing.
- [ ] `config.rs`: `WatchRule` gains `until` and a checked `state`, and `monitor` with `program` is rejected. Tests for each.
- [ ] Trial checks reading a session's status from a fake agent: `working` then `done`; `blocked` holding under focus; a monitored command ending unfocused with exit 1 giving `error`; a rule's `until` line ending its status.

### Acceptance criteria
- The tests and trial checks above pass, with `cargo test --lib`, clippy and the full trial.

### Out of scope
- Unread, the agent test, and anything drawn.

### Notes
- An exit keeps its code but not its signal (`terminal.rs:177`); R2.6 needs the signal.

## Phase 03 - Agents and unread

Goal: hand-typed agents count as agents everywhere, and unread and Next attention follow session status (R3, R4).

### Tasks
- [ ] Failing tests first:
  - the agent test from a profile or a 7501 report until return to the shell, and again on a later report;
  - the 7501 `app` and `title` in the icon and label chains;
  - the relaunch banner's profile chosen by glyph;
  - unread on entering `done`, `error`, `exited`, on BEL and on a pattern, never with focus, at most once in 30 s per `state` and `kind`;
  - read after 1 s of focus or on typing;
  - Next attention's order and wrap.
- [ ] `attention.rs` becomes a view over session status and unread marks, keyed by session. Today's bell, pattern and exit entries move onto it. Focus no longer clears needs-*.
- [ ] The quit prompt, the Projects panel's agents-first order and where a new agent's tab opens use the new agent test. The quit prompt shows each agent's status.
- [ ] Relaunch: an agent-profile session that had returned to the shell, and a report-only agent, get the "agent not running" banner.
- [ ] Trial checks: a hand-typed fake agent from its first report, through the quit prompt, to the banner on relaunch; unread versus needs-* under focus; repeated Next attention.

### Acceptance criteria
- The tests and trial checks above pass, with `cargo test --lib`, clippy and the full trial.

### Out of scope
- Badges and counts.

### Notes
- The agent test is profile-only today (`app/src/workspace/mod.rs:1717`); `attention.rs` is keyed by panel.

## Phase 04 - Indicators

Goal: the badge, tooltip and title-bar counts show each session's status and unread (R5).

### Tasks
- [ ] Failing tests first: the badge helper's precedence over every R5.1 row; the tooltip's status, source and "inferred"; the counts.
- [ ] `src/workspace/badges.rs`: one helper for tabs, the tab menu and the Projects panel's session rows. An unread title is semibold, and a read `exited` title is dimmed.
- [ ] The title bar's amber and green counts, hidden at zero; clicking either runs Next attention. The Inbox is unchanged.
- [ ] Trial checks: each badge row and both counts, on a tab and on a Projects panel row.
- [ ] `scripts/linux-check.sh` and `mac-check.sh`: the spec's owner checks (`claude` and `/exit` in a login shell, a permission request, Codex, pi and Antigravity, the tunnel's `Password:`).

### Acceptance criteria
- Every spec acceptance item passes; `cargo test --lib`, clippy and the full trial pass, the same in both runs.

### Out of scope
- The Inbox's rows (Phase 1b).

### Risks / blockers
- The owner checks need real agents. If a real `claude` reports nothing, phase 01's reply order is the first suspect.
