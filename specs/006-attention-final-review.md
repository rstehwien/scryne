# Final Review - 006 attention

## Executive summary
- Phases 01 to 04 are implemented and committed (`76e2412`): every session scans its output for OSC 7501, 3008 and 7, answers `7501;?` first, and keeps a live cwd; a pure status model turns reports, patterns, typing, bells, command boundaries and exits into a status; hand-typed agents count as agents; unread, Next attention, badges and the title-bar counts follow it.
- One review: mine, from the spec, the plan and the code, with the one suspected crash confirmed by a throwaway test (removed). It was not independent: the same session wrote the code.
- One critical finding: a shell directory whose name is not UTF-8 panics the layout save. Nothing else breaks the spec.
- `cargo build` clean. `cargo test --lib` 266 passed. `cargo clippy --all-targets --features trial` gives the 9 library and 3 trial warnings that were there before, none in files this spec added. The trial passes 125 of 128, identical across both runs; the 3 failures are the expected ones.
- Not run: the owner checks in `scripts/linux-check.sh` and `mac-check.sh`. The `7501;?` reply is proved ahead of DA1 only for a fake agent; a real `claude` is the first check.

## Spec compliance
| Requirement | Verdict | Evidence |
|---|---|---|
| R1.1 | met | `osc::Scanner`, `osc::tests` (split reads, 4 KiB); always fed from `WatchReader::read` |
| R1.2 | met | `OscTee::feed` queues the reply inside the read; trial `reports.reply-first` (fake agent) |
| R1.3, R1.4 | met | `parse_report`; `osc::tests` for each key, bad values, control characters, the 200-character cut |
| R1.5 | met | `Model::report`, `status::tests` (ids, precedence, `clear`, 256 cap) |
| R1.6 | met | `Scanner::osc_3008`; `osc::tests` |
| R1.7 | met | 3008 over OSC 7, remote host ignored; `ShellSpec::current_dir`, `session_target`; trial `reports.live-cwd`. Crashes on a non-UTF-8 path (C1) |
| R1.8 | met | nothing writes to the PTY but the reply; the banner's line is typed by the owner's click |
| R2.1 to R2.7 | met | `status::tests` per row; trial `reports.status`, `monitor-error`, `until` |
| R2.8 | met | `config::tests` for `state` and `monitor` with `program` |
| R3.1 | met, one use unchanged | quit prompt, Projects order use `status().is_agent()`; where a new agent's tab opens still reads the profile (`new_session::placement`), since no session exists yet |
| R3.2, R3.3 | met | `identity::tests`; trial `reports.hand-typed-agent`, `reports.quit-prompt-status` |
| R3.4 | met | `restore::tests`; trial `reports.relaunch-banner` (report-only case); the agent-profile case is unit-tested only |
| R4.1, R4.2 | met | `status::tests` (focus, 30 s, 1 s); trial `reports.unread-and-focus` |
| R4.3 | met | `attention::tests`; trial `reports.next-attention` |
| R5.1 | met | `badges::tests`; trial `reports.badges`, `badges-dot-and-exit` (tab and Projects row) |
| R5.2 | met, tooltip unread by the trial | `status::describe` tested; no check reads the drawn tooltip |
| R5.3 | met | `Counts`; trial `reports.counts`, `counts-shown`, `count-click` |
| R5.4 | met | the Inbox is untouched |
| Acceptance (tests, trial) | met | as above |
| Acceptance (owner checks) | not run | listed in both check scripts |

## Architecture assessment
- Separation is sound. `osc.rs`, `status.rs`, `attention.rs` (`next`, `Counts`) and `badges.rs` (`badge`, `title_style`) are pure and unit-tested without GPUI; `terminal.rs` wires them. The status model takes time as an argument, so every rule is tested without sleeping.
- The per-session design removed the old keyed-by-panel store, and focus no longer mutates anything: the one place that decides unread is `Model::mark_unread`.
- `terminal.rs` is now 1,566 lines holding the registry, the session, `LineWatcher` and `OscTee` (debt 1).
- Reports, titles and directories come from raw output and can be forged (R1.8 settles that nothing acts on them); the directory is the one forged value that is restored and used (debt 2).

## Critical issues
- [x] C1. Fixed in phase 05 (C1 row of `006-attention-phase-05-review.md`). Was: A non-UTF-8 live directory panics the layout save. `ShellSpec::to_layout` builds its JSON with `json!`, which unwraps serialization, and `Path` refuses non-UTF-8. `live_cwd` comes from OSC 3008 or 7 bytes through `path_from_bytes`, so the path can be non-UTF-8. Example: in a login shell, `mkdir $'/tmp/caf\xe9' && cd $'/tmp/caf\xe9'`; the next layout save (the debounced one, or quit) panics, and every later save would. Confirmed by a throwaway test that panicked with `path contains invalid UTF-8 characters`. Fix: accept only UTF-8 directories in `Scanner` (drop the event otherwise), and add a test that a non-UTF-8 `cwd` is ignored.

## Important improvements
- None.

## Cleanup opportunities
- [x] D1. Fixed in phase 05 (D1 row). Was: `WatchHit::Match` still carries the matched line, which only tests read; the session ignores it (`handle_hit`). Drop the field and its `trim`/allocation per match, or show it in the tooltip.
- [x] D2. Fixed in phase 05 (D2 row). Was: Dead or test-only code: `Model::is_focused` (added while debugging), `AttentionEntry.source`, `identity::icon` (the product uses `icon_for`), and `Workspace::reachable_attention` (only `dev_shell` calls it).
- [x] D3. Fixed in phase 05 (D3 row). Was: `TerminalSession::shown()` clones `app` and `title` twice per event batch, which includes every output wakeup; compare without cloning, or only when a report or status event is in the batch.
- [-] D4. `TODO.md` fixed in phase 05 (D4 row); the `docs/design.md` boxes are deferred, owner: after the owner has run the checks. Was: docs say spec 006 is unwritten: `TODO.md` ("Written, not yet reviewed") and the unchecked Phase 1a acceptance boxes in `docs/design.md`. Update them when the owner has run the checks.

## Technical debt register
- [-] T1. Deferred, owner: the next spec that touches sessions. Was: `terminal.rs` at 1,566 lines. Owner: the next spec that touches sessions; split `LineWatcher` and `OscTee` into `sessions/watch.rs` and the registry into its own file.
- [-] T2. Deferred; owner as stated. Was: The OSC and watch queues keep the first 1,024 events and drop the newest. Dropping a `CommandEnd` or `clear` would leave an agent's status stale. Not reachable by a normal agent; a flood of reports could do it. Owner: Phase 1e, when command boundaries become the readiness signal.
- [-] T3. Deferred; owner as stated. Was: A restored session's directory, title and agent state come from forged-able output (R1.8 covers the display, not this). The `{cwd}` is shell-quoted, so no injection; a hostile `cat` can still choose where a relaunch starts. Owner: decide with Phase 1e's shell integration.
- [-] T4. Deferred; owner as stated. Was: `dev_terminal` and `dev_shell` lost their checks on prompt-line raising, raise counts and attention detail when the store went. The unit tests cover `LineWatcher` and `OscTee`. Owner: none, unless those examples are kept.
- [-] T5. Deferred; owner as stated. Was: A panel rebuilt by a layout load tells its session it lost focus (`on_release`) and learns of regaining it only on the next focus event, so unread can be set under a focused rebuilt panel until then. Not seen in a run. Owner: Phase 1e's focus reports.

## Resolution
- Phase 05 (`006-attention-plan.md`, `006-attention-phase-05-review.md`) fixed C1 and D1 to D3 and the `TODO.md` half of D4. Commit: the one after `34e948f`, "Fix spec 006's final review findings".
- Deferred with owners: the `docs/design.md` boxes (D4) and T1 to T5.
- After the phase: `cargo test --lib` 268 passed; trial 125 of 128, the three expected failures; clippy unchanged from before the spec.
