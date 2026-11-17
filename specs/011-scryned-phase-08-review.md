# Phase 08 Review - second final-review fixes

## Scope compliance
- Took I16–I21 and C11–C22 of the [final review](011-scryned-final-review.md) only. T1–T11 are untouched; `sessions/daemon.rs` is not split (T7).
- One spec change: R4.2's `session.create` and `session.resize` rows bound the size (I21). It sits in the table, so the spec's prose stays at about 1,500 words.
- One new crate, `crates/scryned-test-support` (C11), used only as a dev-dependency of `scryned`.

## Validation evidence
| Item | Fix | Regression test |
|---|---|---|
| I16 | `Connection::reattaching` records the attachments held at the loss; only they reattach after the listing (`crates/scryne-client/src/lib.rs`) | `an_attach_made_while_the_reconnect_lists_is_not_sent_again`, red first (a third, `view` attach was sent) |
| I17 | `Daemon::input` appends to held input whenever a screen holds some, before asking the client (`app/src/sessions/daemon.rs`) | `input_typed_while_held_input_waits_for_the_checkpoint_follows_it`, red first (`cab`) |
| I18 | `Daemon::end` tracks the request; a `disconnected` failure queues the session, ended again on `Connected`; `TerminalSession::shutdown` uses it | `an_end_lost_with_the_connection_is_sent_again_once_reconnected`, red first |
| I19 | The refusal quotes the client's name and version through `brief()`; a refusal that still cannot be sent closes the connection (`crates/scryned/src/daemon.rs`) | `a_refusal_quotes_a_huge_client_name_briefly`, red first (the daemon thread panicked at the old `expect`) |
| I20 | `Daemon::end` records each hung-up group; `serve` kills any with a member left once its 3 s are up, before exiting | `a_stopped_daemon_kills_a_group_member_that_outlives_its_leader` (real `scryned` process), red first |
| I21 | `Size::MAX` (2,000 × 1,000) and `Size::is_valid` in the protocol; create and resize answer `invalid` outside it; the UI clamps its wanted size | `a_size_without_cells_or_over_the_largest_is_invalid`, red first; `a_size_is_valid_with_cells_up_to_the_largest_and_clamps_to_it` |
| C11 | `tests/support/mod.rs` became the `scryned-test-support` crate; no `#![allow(dead_code)]` | the four test binaries build under clippy `-D warnings` |
| C12 | `Client::is_rebuilding` and `Client::agreed` removed | their test now checks the events a split checkpoint gives |
| C13 | The envelope's header and limits kept equal by a test | `the_limits_in_both_types_agree`; fails with `HEADER = 6` |
| C14 | `MAX_META`'s comment says it bounds `meta` only | none needed |
| C15 | `Launch.retired` removed; the trial's `scryned.retire` now probes again through `probe_scryned_once`, the app's own path | trial `scryned.retire` |
| C16 | `scryne_client::DISCONNECTED`, used by the UI | existing tests |
| C17 | `Notice::ControlLost` removed | none needed |
| C18 | One `handshake` for `refusals`, `retire` and `stop_link` | existing `stop_*` and trial `scryned.*` checks |
| C19 | `Daemon::create_with` takes the spawn step; the test checks the lock from inside it | `a_create_holds_no_lock_while_its_process_starts`; fails when `create_with` holds the lock across the spawn |
| C20 | A create whose reply does not fit is unregistered and its process killed; the reply is `too-large` | `a_create_whose_reply_is_too_large_leaves_no_session`, red first |
| C21 | `CSI 1;m R` goes on only for `m` 2–16 | `answers_to_queries_the_daemon_models_are_dropped` (row-1 cases), red first |
| C22 | README trial count 219 | none needed |

Verified on Linux, 2026-11-16: `cargo fmt --check` clean; `cargo clippy --workspace --all-targets --features trial -- -D warnings` clean; `cargo test --workspace --features trial`: 317 app, 82 status, 38 protocol, 47 client, 11 transport, 13 + 3 + 23 + 3 + 16 + 4 + 1 `scryned` (the 60 s slow-client run is `--ignored`, not rerun), all pass; `cargo audit` exits 0. Full trial: 216/219 in both runs, identical outcomes; the 3 failures are the declared ones; every `scryned.*` check passes, including the reworked `scryned.retire`.

## Acceptance criteria review
- A test fails before and passes after each item a test can show: met (C14, C17 and C22 need none; C12, C16, C18 are covered by existing tests).
- Workspace fmt, clippy, tests and audit: met.
- Full trial the same in two runs: met.

## Must-fix issues
- None.

## Should-fix issues
- None.

## Optional improvements
- [ ] Older `#[allow]` attributes outside this spec, against AGENTS.md: `src/workspace/inbox.rs:224` and `src/panels/terminal/mod.rs:580` (`too_many_arguments`), `src/panels/browser/native.rs:67`, `:308` (`dead_code` per platform). From specs 010, 009 and the app's creation; owner: the next spec that touches each file.

## Deviations
- C11 became a crate rather than an edit: a module included by each test binary warns about whatever that binary leaves unused, and a library does not.
- I18 sends a lost end again on reconnect instead of reporting it: the person asked for the end, so the session ends whichever tab state follows, including a closed tab.
- C19 needed `Daemon::create_with`, so a test can check the lock while the process starts.

## Lessons
- A test that holds a lock to check a lock deadlocks under the regression instead of failing; use `try_lock` only.
- A daemon test that relies on a thread outliving `serve` passes in-process and fails as a real process: test exit paths with the binary.

## Approval recommendation
- approve

## User gate
- Review this artifact, the plan's Phase 08 and the final review's Resolution; commit Phase 08 if you accept it.
- Remaining for spec 011: the owner checks (R10 `kill -9`, Remote, Logout), recorded in the plan.
