# Final Review - 011 scryned

## Executive summary
- Second final review, after the improvement Phases 06 (`3b0a17b`) and 07 (`087ed9a`). Every phase is committed and the tree is clean. The first review's items are kept below as I1–I15, C1–C10 and T1–T9, one line each; the full text is in `git show 087ed9a:specs/011-scryned-final-review.md`. New items start at I16, C11 and T10, all open.
- Method: my own reading of the spec and the plan, plus three parallel read-only reviewers (protocol and client; daemon, transport and `scry`; the UI). I re-read the code behind every finding kept here. CONFIRMED means I traced the failure in the code; PLAUSIBLE means the mechanism is real but depends on timing or outside behaviour. The same model family wrote the code, so the review is not independent.
- Verified now on Linux: `cargo fmt --check` clean; `cargo clippy --workspace --all-targets --features trial -- -D warnings` clean; `cargo test --workspace --features trial` all pass (315 app, 82 status, 36 protocol, 46 client, 11 transport, 61 `scryned`; the 60 s slow-client run is `--ignored` and was not rerun); `cargo audit` exits 0 (13 allowed warnings, one yanked crate `async-executor` 1.14.0). Full trial: 216/219 in both runs, identical outcomes; the 3 failures are the declared ones (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`); no trial daemon left running.
- Every first-review fix holds in the code, and each named regression test exercises its failure, with one weak test (C19). No critical findings. Six new important ones: two races at the edges of Phase 06 and 07's own fixes (I16, I17), a lost `session.end` (I18), and three daemon limits (I19–I21). I19 is the I2 panic again by a different route; I20 means `daemon.stop` does not do what R4.2 says once a leader exits on hang-up.
- The owner checks are still not run: R10's `kill -9`, Remote and Logout rows (T9). Acceptance is therefore not met.

## Spec compliance
| Requirement | Verdict | Evidence / finding |
|---|---|---|
| R1.1, R1.4 | met | GPUI-free crates under `app/crates/`; `scryne-client/tests/wasm.rs` |
| R1.2 | met on Linux x86-64 | `scripts/static-build.sh`; arm64 built, not run; macOS not built (T8) |
| R1.3 | met | Stop on another level is now `daemon.stop`; no process signals in the UI |
| R2 | met | `envelope.rs`; C13 |
| R3.1–R3.5 | met | `version.rs`, `client.rs`, `lifecycle.rs`, `refusal.rs`; refusal can panic on a huge `hello`, I19 |
| R4.1, R4.3 | met | `too-large`, `meta` ≤ 4 KiB; C14, C20 |
| R4.2 `session.end` | met | `end_kills_a_group_member_that_outlives_the_leader` |
| R4.2 `daemon.stop` | partly | ends sessions and exits, but exits before the 3 s kill, I20 |
| R5.1–R5.4 | met | the UI marks a screen rebuilt only once fed (I5); session size unbounded, I21 |
| R5.5 | met | I8's listing; a race in the reattach, I16 |
| R5.6 | met | held input dropped on loss (I7); held input can be reordered, I17 |
| R5.7 | met | `conn.rs` coalescing and cap tests; per-session input queue unbounded, T10 |
| R5.8 | met | `fidelity.rs` kitty APC |
| R5.9 | met | UI replies only while controller; `scry attach` passes row-1 cursor reports, C21 |
| R6 | met | `paths.rs` `<state dir>/run`; `route.rs`, `link.rs`, `writer.rs` |
| R7.1 | met on Linux | UI shows the logout warning; logind detection and `systemd-run` path untested (T9) |
| R7.2–R7.4 | met | idle exit; Stop scryned… on the status bar item and in a refusal |
| R8 | met | `scry.rs`, `route.rs`, `replies.rs`; C21 |
| R9.1–R9.5 | met on Linux | trial `scryned.*`, `restore.restart-*`, `inbox.daemon-status`; a lost `end` is silent, I18; R9.3's last screen, T11 |
| R10 fidelity, versions, unknown request, two starters, slow client | met | `fidelity.rs`, `lifecycle.rs`, `daemon.rs`, `slow_client.rs` |
| R10 `kill -9`, Remote, Logout | not run | owner checks, T9 |
| Spec budget | at the ceiling | about 1,500 prose words after Phases 06 and 07's amendments; all requirements, so acceptable, but the next amendment must cut first |

## Architecture assessment
- The layering holds up after two fix phases: `scryne-client` is still sans-I/O, every fix to it (I8, I10, C1–C3, C6, `forget`) came with a socket-free test, and the wasm build still guards it. `scryne-protocol` absorbed I9's coalescing in the `Writer` instead of in the daemon, which is the right home.
- The daemon's lock order (sessions → connections → a connection's queue) is followed everywhere the reviewers checked, including the new `reserve`/`register` split (C7, C8) and `push_after_data` (I11).
- The new defects cluster where two fixes meet a round trip: I8 added a `session.list` before the reattach, and I16 is an attach that lands inside it; I5 made "rebuilt" wait for the whole checkpoint, and I17 is input that overtakes the held bytes during that longer wait. Both fixes are correct; their windows were not tested.
- `app/src/sessions/daemon.rs` has grown to 1,335 lines (about 510 of them tests). It does three jobs: `Screen` and parsing, the long-lived connection and its driver thread, and one-off administrative calls (`refusals`, `retire`, `logout_warning`, `stop_plan`, `stop`) that share no state with the connection and repeat the handshake three times (C18). Splitting the administrative calls out is cheap and closes most of T7 for this file.
- Daemon limits trust the client for sizes it does not bound (I19's name, I21's grid). The peer is always the same user, so these are robustness defects, not security ones: one bad request takes down every session.

## Critical issues
- None.

## Important improvements
First review (all closed):
- [x] I1 Stop scryned on another level signalled stale PIDs. Fixed Phases 06 and 07: `daemon.stop` after `refuse`; `a_daemon_of_another_level_is_stopped_through_daemon_stop`.
- [x] I2 Oversized control frame panicked a daemon thread. Fixed Phase 06: `meta_over_4_kib_is_refused`, `a_reply_too_large_for_a_frame_is_an_error_…`. See I19 for a path it missed.
- [x] I3 `session.end` spared group members outliving the leader. Fixed Phase 06: `end_kills_a_group_member_that_outlives_the_leader`. See I20 for `daemon.stop`.
- [x] I4 Socket removed at logout. Fixed Phase 06: runtime directory `<state dir>/run`; the Logout row remains the owner's.
- [x] I5 Resize while a checkpoint was being fed. Fixed Phase 07: `a_screen_is_rebuilt_only_once_its_whole_checkpoint_is_fed`.
- [x] I6 Tab closed while disconnected left the session reattached. Fixed Phase 07: `Client::forget`, trial `scryned.end-while-disconnected`.
- [x] I7 Held input survived a lost connection. Fixed Phase 07: `input_held_for_the_first_checkpoint_is_dropped_…`.
- [x] I8 Reconnect took control from a newer controller. Fixed Phase 06: `a_reconnect_takes_control_back_only_when_no_other_client_holds_it`.
- [x] I9 Control frames uncapped. Fixed Phase 06: coalescing and the cap in `conn.rs`, `writer.rs` tests.
- [x] I10 Output offset overflow. Fixed Phase 06: `an_output_offset_that_overflows_is_a_protocol_error`.
- [x] I11 `session.removed` overtook output. Fixed Phase 06: `session_removed_follows_the_sessions_queued_output`.
- [x] I12 `scry attach` double replies and modes left on. Fixed Phase 06: `scry/replies.rs`; see C21.
- [-] I13 UI does not build for Windows. Deferred: Windows entries under "Toward daily use of scryned" in `TODO.md`.
- [x] I14 UI did not warn about logout. Fixed Phase 07: trial `scryned.logout-warning`.
- [x] I15 No Stop scryned for the UI's own daemon; R7.4 wording. Fixed Phase 07: status bar item, `stop_lists_afresh_…`, trial `scryned.stop-own-prompt`.

This review:
- [x] I16. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row I16): `an_attach_made_while_the_reconnect_lists_is_not_sent_again`. CONFIRMED path, timing-dependent. A reconnect's reattach also re-sends attaches the caller made during the listing round trip. `reattach` sends `session.list` when any attachment was controller (`crates/scryne-client/src/lib.rs:243`); while it is in flight the connection is `Connected`, so `request(SessionAttach)` inserts a new attachment (`lib.rs:439`). The listing reply then runs `reattach_as` over every attachment (`lib.rs:259`), sending a second attach. A session created after the listing is missing from it, so the second attach is `view`, a `ControlLost` fires for a new tab, and the reply sets `controller = false` (`lib.rs:675`) while the daemon still treats stream A as controller; stream A is never detached and its output is counted twice against the cap. Fix: reattach only the attachments present at the loss (record their keys in `reattach`). Test: attach between `welcome` and the listing reply.
- [x] I17. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row I17): `input_typed_while_held_input_waits_for_the_checkpoint_follows_it`. CONFIRMED, timing-dependent. Held input can be sent after later keys. `Daemon::input` (`app/src/sessions/daemon.rs:400`) tries `client.input` first and holds bytes only when it fails; once the attach reply arrives the client accepts input, but `screen.pending` is sent only in `attached_once_rebuilt` (`:777`), after the last checkpoint byte is fed. Typing `ab` while Attaching, then `c` after the reply, delivers `cab` when the checkpoint spans several reads; `take_control` (`:433`) has the same window. I5's fix widened it. Fix: while `pending` is `Some`, append to it regardless of what the client would accept.
- [x] I18. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row I18): a lost end is sent again on reconnect; `an_end_lost_with_the_connection_is_sent_again_once_reconnected`. PLAUSIBLE. A `session.end` lost with the connection fails silently. `shutdown` (`app/src/sessions/terminal.rs:581`) sets `shut_down` once `send` queues the request, and `send` (`sessions/daemon.rs:438`) records no pending id, so the client's `disconnected` failure is dropped at `:721`. The tab reads as ended while the session runs on, and reattaches on reconnect if the tab is still open. Fix: track the end's id and, on `disconnected`, clear `shut_down` and report it as I6 does for an unsendable end.
- [x] I19. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row I19): `a_refusal_quotes_a_huge_client_name_briefly`. CONFIRMED. A refusal can still panic a daemon thread. The refusal's `message` embeds `hello.client.name` and `.version` unbounded (`crates/scryned/src/daemon.rs:580`), so a `hello` at another level near 1 MiB makes even the session-less `refuse` too large, and `.expect("a refusal without sessions fits in a frame")` (`:598`) unwinds past `*lock(&self.open) -= 1` (`:246`): the daemon never idles out and its writer thread waits forever. Fix: pass both through `brief()`; replace the `expect` with a close. Test: refused `hello` with a 1 MiB name.
- [x] I20. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row I20): `a_stopped_daemon_kills_a_group_member_that_outlives_its_leader`. CONFIRMED. `daemon.stop` exits before the 3 s kill. `Session::end` hangs up and spawns a thread that kills the group after `KILL_AFTER` (`crates/scryned/src/session.rs:433`), but `serve` waits only until the session count is 0 (`daemon.rs:214`), then drains and returns, ending the process and that thread. A leader that exits on hang-up with a member that ignores it (the I3 test's script) leaves the member running after `stop` said it ended. Fix: before exiting, kill every group `end_all` hung up, or wait out `KILL_AFTER`. Test: the I3 script under `daemon.stop`.
- [x] I21. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row I21): `Size::MAX` 2,000 × 1,000, R4.2 amended; `a_size_without_cells_or_over_the_largest_is_invalid`. CONFIRMED by trace; the crash depends on memory. Session size is unbounded. `Session::create` (`session.rs:119`) and `session.resize` (`daemon.rs:666`) reject only zero, and the emulator allocates rows × cols, so `{cols: 65535, rows: 65535}` asks for about 4×10⁹ cells and an allocation failure takes the daemon and every session with it. Fix: an upper bound in both places, `invalid` above it, and the bound in R4.2.

## Cleanup opportunities
First review (all closed in Phases 06 and 07): [x] C1 refused connection retried; [x] C2 message before `welcome`; [x] C3 stale workspace IDs; [x] C4 blocking retire and stop on the UI thread; [x] C5 repeated refusal dialog; [x] C6 `session.removed` ignored by the UI; [x] C7 spawn under the session lock (see C19); [x] C8 create racing stop; [x] C9 integer `as` casts; [x] C10 duplicated writer and frame code.

This review:
- [x] C11. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C11): `crates/scryned-test-support`. `#![allow(dead_code)]` at `crates/scryned/tests/support/mod.rs:3` (from Phase 03), against AGENTS.md. Remove it and either use or delete what each test binary leaves unused.
- [x] C12. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C12): removed. `Client::is_rebuilding` (`crates/scryne-client/src/lib.rs:407`) has no caller since I5 moved the signal to `Screen`; it is the signal I5 showed to be wrong. `Client::agreed` (`:390`) has no caller; `Client::offset` only tests. Remove or make test-only.
- [x] C13. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C13): `the_limits_in_both_types_agree`. `crates/scryne-protocol/src/envelope.rs:13-18` repeats the header size and payload limit as separate literals (`HEADER_LENGTH`/`HEADER`, `MAX_PAYLOAD`/`MAX_LENGTH`) since C9. A test tying them together keeps the encoder's `expect` and the decoder's check in agreement.
- [x] C14. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C14): reworded. `MAX_META`'s comment (`message.rs:20`) says the limit makes a listing fit in a frame; argv, cwd and the session count are unbounded, and `too-large` covers the rest. Reword.
- [x] C15. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C15): `Launch.retired` removed; trial `scryned.retire` probes through `probe_scryned_once`. `Launch.retired` (`app/src/workspace/daemon.rs:117`) never filters anything in the app: the probe runs once per launch, before Retire can be offered. Only the trial reaches it by probing again (`bin/trial/scryned.rs:291`), so `scryned.retire`'s "not offered again" tests a path the app never takes. Drop the set and check `probed` instead.
- [x] C16. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C16): `scryne_client::DISCONNECTED`. `const DISCONNECTED: &str = "disconnected"` (`app/src/sessions/daemon.rs:44`) copies the client's literal (`scryne-client/src/lib.rs:755`); export it from the client.
- [x] C17. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C17): removed. `Notice::ControlLost` is sent and ignored (`app/src/sessions/terminal.rs:664`). Remove the variant or show the tab as viewed.
- [x] C18. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C18): one `handshake` in `sessions/daemon.rs`. The handshake is written three times: `retire` (`sessions/daemon.rs:497`), `handshake` (`:527`) and `Daemon::refusals`. Fold into one with the T7 split.
- [x] C19. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C19): `Daemon::create_with`; the test fails when the spawn holds the lock. `a_create_holds_no_lock_while_its_process_starts` (`crates/scryned/src/daemon.rs:837`) checks `reserve` only, never `create`, so spawning under the lock again would pass it. Drive it through `Handler::create`.
- [x] C20. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C20): `a_create_whose_reply_is_too_large_leaves_no_session`. A `session.create` within about 150 bytes of the frame limit registers and runs the session, then replies `too-large` (`daemon.rs:633`); the client sees an error for a running session and `session.created` is dropped. Check the reply size before `register`, or end the session on that error.
- [x] C21. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C21): row-1 cases in `answers_to_queries_the_daemon_models_are_dropped`. `scry attach` forwards every cursor-position report on row 1 (`crates/scryned/src/scry/replies.rs:66`), taking `CSI 1;m R` for F3; a program querying on a fresh screen gets two answers. Forward only when `m` is 2–16.
- [x] C22. Fixed in plan Phase 08 ([review](011-scryned-phase-08-review.md) row C22): 219. `app/README.md:386` says the trial runs "182 checks after spec 009"; it is 219 now.

## Technical debt register
From the first review, still deferred:
- [-] T1 No dead-connection detection (pings, handshake deadline). Owner: spec 012.
- [-] T2 `drop_data` can discard a half-sent checkpoint on a slow link. Owner: spec 012.
- [-] T3 Unknown enum values end the connection; `Request::minor()` is always 1. Owner: the cycle that declares protocol 1.0.
- [-] T4 `Daemon::launch` blocks the UI thread at init (up to 20 s). Owner: the next cycle that touches startup.
- [-] T5 Daemon panics on thread or fd exhaustion; no SIGTERM handling. Owner: next daemon cycle.
- [-] T6 Missing tests: ping and handshake timeouts (spec 012, with T1); idle timer reset by a short probe (next daemon cycle).
- [-] T7 Large files: `sessions/daemon.rs` 1,335, `sessions/terminal.rs` 1,225, `workspace/mod.rs`, `panels/projects/mod.rs`. Owner: the next spec that touches each; C18 is the first cut.
- [-] T8 Nothing in this cycle has run on macOS. Owner: the macOS entry under "Toward daily use of scryned" in `TODO.md`.
- [ ] T9 Owner checks: R10 `kill -9`, Remote, Logout; arm64 static binaries not run; `systemd-run --scope` (Linger=yes) and logind detection untested. Owner: the developer, before spec 011 is complete.

This review:
- [ ] T10. Each session's input goes through an unbounded `mpsc` channel (`crates/scryned/src/session.rs:65`, `:215`), including the emulator's own query answers: a program that floods `ESC[c` and never reads stdin grows it at its output rate. R5.7 bounds only the outgoing queue. Proposed owner: next daemon cycle (with T5).
- [ ] T11. PLAUSIBLE. `Screen::reset` (`app/src/sessions/daemon.rs:142`) swaps in a fresh `Term` when a reconnect's checkpoint starts; a second loss mid-checkpoint leaves a partial screen under "Disconnected", short of R9.3's "keeps its last screen". Rare on the local socket. Proposed owner: spec 012, where loss is common.

## Go / no-go recommendation
- No-go for declaring spec 011 complete: the owner checks (T9) are unrun, and I16–I21 are open.
- Go for one more bounded improvement phase, Phase 08, taking I16–I21 and the cheap cleanups C11–C17, C19–C22. C18 goes with it only if the T7 split of `sessions/daemon.rs` is wanted now. I21 adds a size bound to R4.2.
- T10 and T11 to their proposed owners unless the developer wants them in Phase 08.

## User gate
- Review plan Phase 08, its [phase review](011-scryned-phase-08-review.md) and the Resolution below; commit Phase 08 if you accept it.
- Choose owners for T10 and T11 (proposed: next daemon cycle; spec 012).
- Then run the owner checks (R10 `kill -9`, Remote, Logout) and record them in the plan; after that, spec 011 can be declared complete.

## Resolution
- First review: Phase 06 (`3b0a17b`) fixed I2–I4, I8–I12, C1–C3, C7–C10 and the daemon side of I1; Phase 07 (`087ed9a`) fixed I5–I7, I14, I15, C4–C6 and the UI side of I1. I13 and T1–T8 are deferred to the owners named on them.
- This review: plan Phase 08 (uncommitted) fixed I16–I21 and C11–C22; its [phase review](011-scryned-phase-08-review.md) holds one row per item with the fix and its test. T10 and T11 await the developer's choice of owner; T1–T8 stay deferred.
- Phase 08 verification: fmt, clippy `-D warnings`, workspace tests and `cargo audit` pass; full trial 216/219 in both runs, identical outcomes; the 3 failures are the declared ones; every `scryned.*` check passes, including the reworked `scryned.retire`.
- Still open before spec 011 is complete: the owner checks (R10 `kill -9`, Remote, Logout; T9).
