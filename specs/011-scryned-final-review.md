# Final Review - 011 scryned

## Executive summary
- Third final review, after the improvement Phase 08 (`aa64b01`). Every phase is committed and the tree is clean. The earlier reviews' items are kept below one line each: I1–I15, C1–C10, T1–T9 (full text in `git show 087ed9a:specs/011-scryned-final-review.md`) and I16–I21, C11–C22, T10–T11 (full text in `git show aa64b01:specs/011-scryned-final-review.md`). New items start at I22, C23 and T12; the Resolution says what became of each.
- Method: my own reading of the Phase 08 diff against the spec, plus two parallel read-only reviewers who got the diff, not my conclusions (client and UI; daemon). I re-read the code behind every finding kept here. CONFIRMED means traced in the code; PLAUSIBLE means the mechanism is real but depends on timing or outside behaviour. The same model family wrote the code, so the review is not independent.
- Verified now on Linux: `cargo fmt --check` clean; `cargo clippy --workspace --all-targets --features trial -- -D warnings` clean; `cargo test --workspace --features trial` all pass (317 app, 82 status, 38 protocol, 47 client, 11 transport, 63 `scryned`; the 60 s slow-client run is `--ignored` and was not rerun); `cargo audit` exits 0 (13 allowed warnings, one yanked crate `async-executor` 1.14.0). Full trial: 216/219 in both runs, identical outcomes; the 3 failures are the declared ones (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`); every `scryned.*` check passes; no trial daemon left running.
- Every Phase 08 fix holds on its main path, and each new regression test fails on the old code. No critical findings. Two new important ones: I22, where the I20 fix can SIGKILL an unrelated process group of the same user, and I23, the I19 sibling for a welcomed client, which takes status and listings away from every client.
- The owner checks are still not run: R10's `kill -9`, Remote and Logout rows (T9). Acceptance is therefore not met.

## Spec compliance
| Requirement | Verdict | Evidence / finding |
|---|---|---|
| R1.1, R1.3, R1.4 | met | GPUI-free crates; `daemon.stop` for other levels; `scryne-client/tests/wasm.rs` |
| R1.2 | met on Linux x86-64 | arm64 built, not run; macOS not built (T8) |
| R2, R3.1–R3.5 | met | the refusal quotes the client briefly (I19); a welcomed client's name is not, I23 |
| R4.1, R4.3 | met | `too-large`, `meta` ≤ 4 KiB; a listing too large is unhandled by the client, T12 |
| R4.2 sizes | met | `Size::MAX`; the UI clamps, `scry` does not, C24 |
| R4.2 `session.end`, `daemon.stop` | met | I3 and I20 tests; the exit's kill can reach a reused group ID, I22 |
| R5.1–R5.4, R5.6–R5.8 | met | held input keeps its order (I17); T10 |
| R5.5 | met | I16 holds; a forgotten-then-reattached session can attach twice, C25 |
| R5.9 | met | `scry attach` forwards row-1 reports only for columns 2–16 |
| R6, R7.1–R7.4 | met on Linux | logind detection and `systemd-run` path untested (T9) |
| R8 | met | C24 |
| R9.1–R9.5 | met on Linux | a lost end is sent again (I18); a lost create is not, T13; R9.2 and R9.4 depend on I23 |
| R10 fidelity, versions, unknown request, two starters, slow client | met | `fidelity.rs`, `lifecycle.rs`, `daemon.rs`, `slow_client.rs` |
| R10 `kill -9`, Remote, Logout | not run | owner checks, T9 |
| Spec budget | at the ceiling | 1,497 prose words; all requirements. The next amendment must cut first |

## Architecture assessment
- The layering still holds: `scryne-client` stays sans-I/O, and I16's fix is a socket-free change with a socket-free test. The new `scryned-test-support` crate removed the last `allow` in this cycle's code.
- Lock order (sessions → connections → a connection's queue) holds in the new paths: `unregister`, `Daemon::end` and `hung_up` each take one lock.
- Both new important defects are at the edge of a Phase 08 fix again. I20 added state that outlives its window (I22); I19 bounded one copy of a client-supplied string and missed the other (I23). The pattern across three reviews: a fix bounds the case the finding named, not the input class. A fix to a client-supplied size should be applied where the value enters the daemon (`hello`, `session.create`), not where one message happens to quote it.
- `sessions/daemon.rs` is 1,422 lines and `scryned`'s `daemon.rs` 936; T7 stands.

## Critical issues
- None.

## Important improvements
First review (I1–I12, I14, I15 fixed in Phases 06 and 07):
- [x] I1–I12, I14, I15. Fixed; see the first review's text.
- [-] I13 UI does not build for Windows. Deferred: Windows entries under "Toward daily use of scryned" in `TODO.md`.

Second review (fixed in Phase 08, [review](011-scryned-phase-08-review.md) rows):
- [x] I16 Reconnect re-sent attaches made during its listing: `an_attach_made_while_the_reconnect_lists_is_not_sent_again`. See C25.
- [x] I17 Held input overtaken by later keys: `input_typed_while_held_input_waits_for_the_checkpoint_follows_it`.
- [x] I18 Lost `session.end` silent: `an_end_lost_with_the_connection_is_sent_again_once_reconnected`.
- [x] I19 Refusal panicked on a huge `hello`: `a_refusal_quotes_a_huge_client_name_briefly`. See I23.
- [x] I20 `daemon.stop` exited before the 3 s kill: `a_stopped_daemon_kills_a_group_member_that_outlives_its_leader`. See I22.
- [x] I21 Session size unbounded: `a_size_without_cells_or_over_the_largest_is_invalid`. See C24.

This review:
- [x] I22. Fixed in plan Phase 09 ([review](011-scryned-phase-09-review.md) row I22): `an_exit_spares_a_group_hung_up_longer_ago_than_the_kill`. CONFIRMED path; PID reuse is outside behaviour. An exit can SIGKILL an unrelated process group. `hung_up` is pruned only inside `Daemon::end` (`crates/scryned/src/daemon.rs:382`), and `kill_hung_up` (`:393`) never checks age: an entry older than `KILL_AFTER` gets signal 0 and, if that succeeds, a zero-length sleep and `SIGKILL`. Scenario: `session.end` on a session with leader PID P; later the daemon idles out after 10 minutes, or `scryned stop --yes` runs with no sessions left, so `end` never runs to prune `(P, t0)`. If P now names another group of the same user (a shell job, another level's session), that group is killed. The group's own kill thread already ran at t0 + 3 s, so the entry has no purpose. Fix: skip entries with `at.elapsed() >= KILL_AFTER`. Test: an entry with an old timestamp for a live group the test owns survives `kill_hung_up`.
- [x] I23. Fixed in plan Phase 09 ([review](011-scryned-phase-09-review.md) row I23): `a_welcomed_client_with_a_huge_name_leaves_listings_whole`. CONFIRMED. A welcomed client's name and version are stored whole. `Peer` copies `hello.client` as sent (`daemon.rs:594`) and `Session::attach` copies it into `Controller` (`session.rs:369`), which `session.changed`, `session.list` and `session.created` carry. A client at the same level with a name near 1 MiB that attaches as controller makes every `session.changed` of that session too large: `broadcast` drops it for every connection. `session.list` then answers `too-large` to every client. The UI then treats saved sessions as missing at launch (R9.2), and every controller reconnects as a viewer (R5.5, T12). Fix: `brief()` both fields where `Peer` is built. Test: welcomed `hello` with a 1 MiB name attaches as controller; another client's `session.list` succeeds and it receives `session.changed`.

## Cleanup opportunities
First and second reviews (all closed): [x] C1–C10 (Phases 06, 07); [x] C11–C22 (Phase 08, rows in its [review](011-scryned-phase-08-review.md)).

This review:
- [x] C23. Fixed in plan Phase 09 ([review](011-scryned-phase-09-review.md) row C23): `a_create_whose_reply_does_not_fit_is_never_registered`. PLAUSIBLE. C20's check runs after `register`, so the session is in `live` while a reply of up to 1 MiB is encoded (`daemon.rs:674`). An attach, `session.end` or confirmed `daemon.stop` from another connection in that window acts on a session that is then unregistered without `session.removed`, leaving that connection's stream open. Fix: check the reply's size before `register`.
- [x] C24. Fixed in plan Phase 09 ([review](011-scryned-phase-09-review.md) row C24): `a_terminal_over_the_largest_session_gives_the_largest`. CONFIRMED. `scry new` and `scry attach` send the terminal's size unclamped (`crates/scryned/src/scry/main.rs:135`, `scry/attach.rs:34`): over 2,000 columns `new` fails `invalid` and `attach`'s resizes fail silently. Use `Size::clamped()`, as the UI does.
- [x] C25. Fixed in plan Phase 09 ([review](011-scryned-phase-09-review.md) row C25): `a_session_forgotten_and_attached_again_while_the_reconnect_lists_attaches_once`. PLAUSIBLE. `reattaching` keeps a session forgotten during the reconnect's listing (`crates/scryne-client/src/lib.rs:257`); attached again in that window, it gets two attaches, and the first stream's output fills the 4 MiB queue unread. Remove the ID from `reattaching` in `forget` (`:455`).
- [x] C26. Fixed in plan Phase 09 ([review](011-scryned-phase-09-review.md) row C26): trial `scryned.retire`. CONFIRMED. Trial `scryned.retire`'s `offered_again` cannot fail: `probe_scryned_once` returns at once, the launch having probed (`app/src/bin/trial/scryned.rs:298`), so it repeats `probed_again`. Drop it and say in the check's text that a launch probes once; reword `Launch`'s doc comment, which names a side effect as the mechanism.
- [x] C27. Fixed in plan Phase 09 ([review](011-scryned-phase-09-review.md) row C27): comments. CONFIRMED. Test hygiene from Phase 08: `a_create_whose_reply_is_too_large_leaves_no_session` needs `ARG_MAX` ≥ about 1 MiB (`ulimit -s` ≥ 4 MiB) or the create fails `spawn`; say so in the test. The SAFETY comment in `tests/lifecycle.rs:189` calls the PID the test's own child; it is the daemon's grandchild.
- [x] C28. Fixed in plan Phase 09 ([review](011-scryned-phase-09-review.md) row C28): `TODO.md`. CONFIRMED. `TODO.md`'s "Current cycle" says the final-review fixes are Phases 06 and 07; Phase 08 is missing, and "Spec 011 debt" lacks T10–T15 once owned.

## Technical debt register
From the first review:
- [-] T1 No dead-connection detection. Owner: spec 012 ("Remote sessions in the UI" in `TODO.md`).
- [-] T2 `drop_data` can discard a half-sent checkpoint on a slow link. Owner: spec 012.
- [-] T3 Unknown enum values end the connection; `Request::minor()` always 1. Owner: the cycle that declares protocol 1.0.
- [-] T4 `Daemon::launch` blocks the UI thread at init. Owner: the next cycle that touches startup.
- [-] T5 Daemon panics on thread or fd exhaustion; no SIGTERM handling. Owner: next daemon cycle.
- [-] T6 Missing tests: ping and handshake timeouts (spec 012); idle timer reset by a short probe (next daemon cycle).
- [-] T7 Large files: `sessions/daemon.rs` 1,422, `sessions/terminal.rs`, `workspace/mod.rs`, `panels/projects/mod.rs`. Owner: the next spec that touches each.
- [-] T8 Nothing in this cycle has run on macOS. Owner: the macOS entry in `TODO.md`.
- [ ] T9 Owner checks: R10 `kill -9`, Remote, Logout; arm64 binaries not run; `systemd-run --scope` and logind detection untested. Owner: the developer, before spec 011 is complete.

From the second review, awaiting the developer's choice of owner:
- [ ] T10 Per-session input channel unbounded (`session.rs:65`). Proposed: next daemon cycle, with T5.
- [ ] T11 A second loss mid-checkpoint leaves a partial screen (R9.3). Proposed: spec 012.

This review:
- [ ] T12. PLAUSIBLE. A `session.list` answered `too-large` is not handled by the client: on reconnect `holders` is `None`, so every controller reattaches as viewer (R5.5); at launch `held` stays empty, so saved sessions are created again and fail `exists` (R9.2). It needs very large argv or cwd, thousands of sessions, or I23. Proposed: spec 012, with T1.
- [ ] T13. PLAUSIBLE, before Phase 08. A `session.create` lost with the connection is never sent again; the tab then ends with "scryned no longer has this session" (`app/src/sessions/daemon.rs:748`). I18's counterpart. Proposed: spec 012, where loss is common.
- [ ] T14. PLAUSIBLE, before Phase 08. Input held for the first checkpoint is dropped silently when another client takes control during the checkpoint (`sessions/daemon.rs:814`); I17 makes the window hold more input. Proposed: spec 012.
- [ ] T15. CONFIRMED path, not a realistic risk. `serve_stream` (`daemon.rs:239`) has no guard, so any handler panic leaks the open count and the daemon never idles out; `next_stream` wraps after 2³² attaches into `conn.rs:192`'s `expect`. Proposed: next daemon cycle, with T5.

## Go / no-go recommendation
- No-go for declaring spec 011 complete until the owner checks (T9) are run. With Phase 09, no important or cleanup item from any of the three reviews is open.
- T10–T15 to their proposed owners unless the developer wants any of them now.

## User gate
- Review plan Phase 09, its [phase review](011-scryned-phase-09-review.md) and the Resolution below; commit Phase 09 if you accept it.
- Choose owners for T10–T15 (proposed on each item).
- Then run the owner checks (R10 `kill -9`, Remote, Logout) and record them in the plan; after that, spec 011 can be declared complete.

## Resolution
- First review: Phase 06 (`3b0a17b`) and Phase 07 (`087ed9a`) fixed I1–I12, I14, I15, C1–C10; I13 and T1–T8 deferred to the owners named on them.
- Second review: Phase 08 (`aa64b01`) fixed I16–I21 and C11–C22; its [phase review](011-scryned-phase-08-review.md) holds one row per item.
- This review: plan Phase 09 (uncommitted) fixed I22, I23 and C23–C28; its [phase review](011-scryned-phase-09-review.md) holds one row per item with the fix and its test. T10–T15 await the developer's choice of owner; proposals are on each item and in `TODO.md`.
- Phase 09 verification: fmt, clippy `-D warnings`, workspace tests and `cargo audit` pass; full trial 216/219 in both runs, identical outcomes; the 3 failures are the declared ones.
- Still open before spec 011 is complete: the owner checks (R10 `kill -9`, Remote, Logout; T9).
