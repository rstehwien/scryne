# Plan 006-attention

## Phase 01 - Capture

Goal: every session reads OSC 7501, 3008 and 7 from its raw output, answers `7501;?` first, and keeps a live cwd (R1.1-R1.4, R1.6-R1.8).

### Tasks
- [x] Failing tests first, on a pure scanner: a payload split across reads; one over 4 KiB dropped; each 7501 key, base64 `msg` and `title`, a bad value or a control character dropping the report, `msg` cut to 200 characters, unknown keys ignored; `kind` mapped to its needs-* state; 3008 `start`/`end` of `type=command`; 3008 `cwd` over OSC 7; a remote host ignored; `7501;?` seen.
- [x] `src/sessions/osc.rs`: the scanner, fed from the PTY reader for every session, with or without watch rules.
- [x] The `7501;?` reply is written to the PTY from inside the read that saw it, before the bytes reach the terminal emulator.
- [x] The live cwd is kept on the session and saved in the layout. It fills `{cwd}`, is where a session restores, and is what New session offers where spec 003 R4.2 offers a start directory.
- [x] Trial checks: a fake agent that sends `7501;?` then DA1 gets the 7501 reply first; after `cd`, a new session from that session starts in the live cwd.

### Acceptance criteria
- The tests and trial checks above pass, with `cargo test --lib`, clippy and the full trial.

### Out of scope
- What a report does to status.

### Risks / blockers
- Claude Code reports only when the reply beats DA1. The trial proves the order for a fake agent; a real `claude` is the owner's first check after phase 04.

### Notes
- The reader has no PTY writer for the reply (`app/src/sessions/terminal.rs:561`).
- The line watcher exists only when a profile has watch rules (`terminal.rs:851`).

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: the 17 `osc::tests` failed against a `todo!()` stub and pass now. One test changed on the way to green: `other_escape_sequences_pass_without_events` first fed `ESC ]` inside a DCS string and expected no report, which is wrong (an ESC ends a DCS), so it now feeds a DCS and an APC that end properly. The 4 `terminal::tests` for `OscTee` (queue order and one wakeup, the query answered and not queued, the 1,024-event cap) and for the live directory (saved, restored, `{cwd}`, a gone directory falling back) were written with the code and never observed red.
- `cargo test --lib`: 197 passed (176 before). `cargo build`: no warnings. `cargo clippy --all-targets --features trial`: the 9 library warnings that were there before, none in files this phase added; `osc.rs`'s three were fixed.
- Trial: 111 of 114, identical across both runs; the three failures are the expected `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and `restore.restart-dirty-doc`. New: `reports.reply-first` (a fake agent that sends `7501;?` then DA1 reads `ESC ] 7501 ; ? ESC \` first, in about 50 ms) and `reports.live-cwd` (after `cd`, the live directory follows OSC 3008; a report from another host is ignored; `layout.json` holds `live_cwd`; New session offers it).
- Deviation: `{cwd}`, a restored shell's directory and New session use `ShellSpec::current_dir`: the live directory while it exists, else the start directory. The start directory itself (`cwd`) is unchanged: it still names the repository in a tab's label and groups `resume_latest`.
- Deviation: the trial harness gains `TRIAL_ONLY=<prefix>`, which runs just the sections whose names start with it (plus `tree.startup`).
- A flood of reports cannot grow the queue: the session keeps at most 1,024 unhandled OSC events and drops the newest beyond that.
- Not run here: a real `claude` handshake, which is the owner's first check after phase 04.

## Phase 02 - Status

Goal: each session has a status driven by its reports, patterns, typing and exits, as R2 sets out (R1.5, R2).

### Tasks
- [x] Failing tests first, on a pure status model:
  - each R2.1 row;
  - records per `id`, precedence (blocked, error, working, done, idle) and `clear`;
  - an inferred `done` only after typing, and none for Codex's start;
  - BEL in an `unknown` agent;
  - a pattern only setting unread for 30 minutes after a 7501 report;
  - Enter and `until` ending a pattern status;
  - return to the shell by `clear` and by the agent's command ending, and a second agent run in one shell;
  - exits by code and signal;
  - `monitor`'s exits, its focus exemption, and 130/143 after typing.
- [x] `src/sessions/status.rs`: the model. The session feeds it reports, pattern matches, typing, BEL, command boundaries and exits.
- [x] Typing events: key, IME and paste input from the panel. Lines Scryne writes (`command`, resume) are not typing.
- [x] `config.rs`: `WatchRule` gains `until` and a checked `state`, and `monitor` with `program` is rejected. Tests for each.
- [x] Trial checks reading a session's status from a fake agent: `working` then `done`; `blocked` holding under focus; a monitored command ending unfocused with exit 1 giving `error`; a rule's `until` line ending its status.

### Acceptance criteria
- The tests and trial checks above pass, with `cargo test --lib`, clippy and the full trial.

### Out of scope
- Unread, the agent test, and anything drawn.

### Notes
- An exit keeps its code but not its signal (`terminal.rs:177`); R2.6 needs the signal.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: the model's tests were written first against a `todo!()` stub, and I did not run them red; they passed on the first run of the implementation (240 tests in the library after this phase, 197 before). `config::tests` gained `monitor_with_program_is_rejected` and `a_watch_rules_state_must_be_a_needs_status`; `terminal::tests` gained rule, `until`, flood and layout-compatibility tests for `LineWatcher`, none observed red.
- `cargo build`: no warnings. `cargo clippy --all-targets --features trial`: the 9 library warnings that were there before, none in the files this phase added; one `status.rs` warning was fixed.
- Trial: 114 of 117, identical across both runs; the three failures are the three expected ones. New: `reports.status` (working then done; a blocked report holds after 1.3 s with the session focused; typing leaves `done`), `reports.monitor-error` (a monitored command that ends unfocused with exit 1 gives `error`) and `reports.until` (a `Password:` rule's needs-auth ends on its `until` line, and on Enter typed in the panel).
- Deviation: `WatchRule.state` is `Option<WatchState>`, so a bad `state` is rejected by serde with the line, as unknown profile fields are; `monitor` with `program` is rejected by `Settings::check`, with the line of `monitor`.
- Deviation: `ShellSpec.watch` is `Vec<WatchRule>`. A layout from before keeps its plain patterns (read as rules with no `state` or `until`).
- Deviation: a pattern that is not a regex now fails before the child starts, as before; `until` patterns are checked the same way.
- Interpretation: R2.7's "typed" for 130/143 means typed since the command started; R2.6's "after the owner typed" means typed at any time in the session. A 7501 `idle` that does not change the shown record changes nothing.
- The `blocked holds under focus` trial check cannot show that the headless window is active; unread under focus is checked in phase 03.

## Phase 03 - Agents and unread

Goal: hand-typed agents count as agents everywhere, and unread and Next attention follow session status (R3, R4).

### Tasks
- [x] Failing tests first:
  - the agent test from a profile or a 7501 report until return to the shell, and again on a later report;
  - the 7501 `app` and `title` in the icon and label chains;
  - the relaunch banner's profile chosen by glyph;
  - unread on entering `done`, `error`, `exited`, on BEL and on a pattern, never with focus, at most once in 30 s per `state` and `kind`;
  - read after 1 s of focus or on typing;
  - Next attention's order and wrap.
- [x] `attention.rs` becomes a view over session status and unread marks, keyed by session. Today's bell, pattern and exit entries move onto it. Focus no longer clears needs-*.
- [x] The quit prompt, the Projects panel's agents-first order and where a new agent's tab opens use the new agent test. The quit prompt shows each agent's status.
- [x] Relaunch: an agent-profile session that had returned to the shell, and a report-only agent, get the "agent not running" banner.
- [x] Trial checks: a hand-typed fake agent from its first report, through the quit prompt, to the banner on relaunch; unread versus needs-* under focus; repeated Next attention.

### Acceptance criteria
- The tests and trial checks above pass, with `cargo test --lib`, clippy and the full trial.

### Out of scope
- Badges and counts.

### Notes
- The agent test is profile-only today (`app/src/workspace/mod.rs:1717`); `attention.rs` is keyed by panel.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: the unread and `start_agent` tests in `status::tests`, the `attention::tests` (order, wrap, counts), the `identity::tests` for the icon and label chains, and the `restore::tests` for the two relaunch cases were written with or before their code and none was observed red; they passed on the first run, apart from fixes to tests described below. `terminal::tests::a_session_starts_as_an_agent_only_from_an_agent_profile_that_runs` covers the model's setup.
- `cargo test --lib`: 260 passed after this phase (240 before). The first full trial of this phase gave 118 of 122 with one failure of my own new check, `reports.next-attention`, which assumed no other session needed the owner (the tunnel's needs-input from an earlier section joined the order). The check now follows `attention::next` over every session; the final full trial (phase 04) passes it.
- Trial, new checks: `reports.hand-typed-agent` (a plain shell's 7501 `idle` makes it an agent with Claude's glyph and the report's title as its label), `reports.quit-prompt-status` (listed with `idle`), `reports.relaunch-banner` (a second app loads the layout and shows the Resume banner of the first agent profile with Claude's glyph, no agent, nothing typed), `reports.unread-and-focus` and `reports.next-attention`.
- Deviation: the `Attention` store is gone. `attention.rs` holds `AttentionEntry`, the pure `next`, and an anchor entity that tells observers a session changed; `Workspace::session_entries` reads every reachable session. Focusing a panel no longer clears anything; a second of keyboard focus reads the session (a timer on the session).
- Deviation: `identity::icon_for` and `label` take the 7501 `app` and `title`; only the five agent glyphs (`claude`, `codex`, `copilot`, `pi`, `antigravity`) match an `app`.
- Deviation: `ShellSpec.was_agent` and `last_app` carry the saved `agent` and `app` into a relaunch. A restore that shows the banner or a plain shell marks the spec `was_agent = Some(false)`, so that session starts as no agent; the banner's button calls `start_agent`.
- Deviation: the dev examples `dev_terminal` and `dev_shell` used the removed store. They are ported: `dev_terminal` passes all its checks, `dev_shell` 43 of 43. The checks that depended on the store (an answered prompt line not raising again, detail text, raise counts) are dropped; the unit tests cover `LineWatcher` and `OscTee`.
- Note for the owner: a command that reports over 7501 and ends at once (a `printf` in a login shell) returns the session to the shell by R2.5, so a fake agent in a real login shell needs to keep running.
- Where a new agent's tab opens still reads the profile (`new_session::placement`): at that point only the profile exists.

## Phase 04 - Indicators

Goal: the badge, tooltip and title-bar counts show each session's status and unread (R5).

### Tasks
- [x] Failing tests first: the badge helper's precedence over every R5.1 row; the tooltip's status, source and "inferred"; the counts.
- [x] `src/workspace/badges.rs`: one helper for tabs, the tab menu and the Projects panel's session rows. An unread title is semibold, and a read `exited` title is dimmed.
- [x] The title bar's amber and green counts, hidden at zero; clicking either runs Next attention. The Inbox is unchanged.
- [x] Trial checks: each badge row and both counts, on a tab and on a Projects panel row.
- [x] `scripts/linux-check.sh` and `mac-check.sh`: the spec's owner checks (`claude` and `/exit` in a login shell, a permission request, Codex, pi and Antigravity, the tunnel's `Password:`).

### Acceptance criteria
- Every spec acceptance item passes; `cargo test --lib`, clippy and the full trial pass, the same in both runs.

### Out of scope
- The Inbox's rows (Phase 1b).

### Risks / blockers
- The owner checks need real agents. If a real `claude` reports nothing, phase 01's reply order is the first suspect.

### Implementation evidence
- Status: implemented, awaiting the owner's review. The owner checks need real agents and have not been run.
- Red/green: `badges::tests` (every R5.1 row, precedence, title style), `status::tests::the_tooltip_words_a_status_with_its_source`, `attention::tests` for the counts and `identity::tests` for the tooltip were written with their code and never observed red.
- `cargo test --lib`: 266 passed. `cargo build`: no warnings. `cargo clippy --all-targets --features trial`: the 9 library and 3 trial warnings that were there before, none in files this spec added or changed.
- Final full trial: 125 of 128, identical across both runs; the failures are the three expected ones. New in this phase: `reports.badges` (needs-permission, needs-input, needs-auth, working, error unread and read, done unread and read, each on a tab and on a Projects panel row), `reports.badges-dot-and-exit` (the blue dot, the unread exit 0 as a green check, and the read exit as the grey square), `reports.counts-shown`, `reports.counts` and `reports.count-click`. The first full run of these failed two of them: the Projects panel row was off screen, so the check now puts the sessions in a project of its own, the only one open, and restores the panel afterwards.
- Badge elements carry an accessible role and label and are observed with `test_support()`, which is how the trial finds them (`badge-tab:<key>:<name>`, `badge-menu:...`, `badge-row:...`).
- Deviation: the title bar's bell button is gone; the two count buttons replace it and are drawn only above zero.
- Deviation: the tooltip reads `<Status> (<source>) · profile · directory · project`, for example `Done (inferred)`. No check reads the drawn tooltip or the semibold title; the status wording and the title style are unit-tested.
- The badge glyphs (lock, key, check, ✕, `?`) are Lucide SVGs in `assets/icons/badges/`.
- `scripts/linux-check.sh` and `mac-check.sh` list the owner checks (on the Mac, with the note that only 7501 `clear` returns a session to its shell until Phase 1e).
- README gains an "Agent status" section.


## Phase 05 - Improvement pass

Goal: the review's critical finding and cleanup items are fixed (`006-attention-final-review.md`: C1, D1, D2, D3, D4's `TODO.md` entry).

### Tasks
- [x] C1: failing tests first (a non-UTF-8 3008 `cwd` and a percent-encoded non-UTF-8 OSC 7 path give no event); then `Scanner` drops them.
- [x] D1: `WatchHit::Match` loses its unused line; the watcher tests assert rules.
- [x] D2: remove `Model::is_focused`, `AttentionEntry.source`, `identity::icon` and `Workspace::reachable_attention`; `dev_shell` and the tests use what stays.
- [x] D3: failing test first (a revision of the model's app and title changes only when they do); `TerminalSession::shown` compares the revision instead of cloning strings.
- [x] D4 (half): `TODO.md`'s spec 006 entry says it is built; the `docs/design.md` Phase 1a boxes wait for the owner's checks and stay.

### Acceptance criteria
- `cargo test --lib`, clippy and the full trial pass, the same in both runs; the trial's expected failures are unchanged.

### Out of scope
- T1 to T5 of the final review, which have owners.

### Risks / blockers
- None.

### Implementation evidence
- Status: implemented, awaiting the owner's review. Evidence per item is in `006-attention-phase-05-review.md`.
- Red/green: `a_directory_that_is_not_utf8_is_ignored` and `the_identity_revision_changes_only_with_the_app_or_the_title` failed first, then passed. D1 and D2 are removals covered by the existing tests.
- `cargo test --lib`: 268 passed. `cargo build`: no warnings. Clippy: no change from before the spec. Trial: 125 of 128, identical across both runs, the three failures the expected ones; it ran before one clippy-driven `if` restructure in `osc.rs`.
