# Phase 09 Review - third final-review fixes

## Scope compliance
- Took I22, I23 and C23–C28 of the [final review](011-scryned-final-review.md) only. T1–T15 are untouched; the owner checks (T9) remain.
- No spec change.

## Validation evidence
| Item | Fix | Regression test |
|---|---|---|
| I22 | `kill_hung_up` skips an entry hung up `KILL_AFTER` or longer ago, whose own kill has run (`crates/scryned/src/daemon.rs`) | `an_exit_spares_a_group_hung_up_longer_ago_than_the_kill` (a live `sleep` group the test owns, entered with an old timestamp), red first |
| I23 | A welcomed client's name and version go through `brief()` where `Peer` is built (`daemon.rs`) | `a_welcomed_client_with_a_huge_name_leaves_listings_whole`, red first (`session.list` answered `too-large`) |
| C23 | `create_with` takes `fits`, a check of the session's description, and runs it before `register`; a reply that would not fit abandons the process and frees the ID. `Daemon::unregister` is gone | `a_create_whose_reply_does_not_fit_is_never_registered` (new API, so red only as a build failure); `a_create_whose_reply_is_too_large_leaves_no_session` still passes |
| C24 | `scry`'s `terminal_size` goes through `session_size`, which clamps to `Size::MAX`; `scry new` and `scry attach`'s resizes both use it (`crates/scryned/src/scry/attach.rs`) | `a_terminal_over_the_largest_session_gives_the_largest`, red first |
| C25 | A caller's `session.attach` removes the session from `reattaching`, so a session forgotten or detached during the listing and attached again attaches once (`crates/scryne-client/src/lib.rs`) | `a_session_forgotten_and_attached_again_while_the_reconnect_lists_attaches_once`, red first (two attaches) |
| C26 | Trial `scryned.retire` drops `offered_again`, which could not fail; its text says the probe runs once. `Launch`'s comment names that as the mechanism | trial `scryned.retire` |
| C27 | The C20 test states its `ARG_MAX` need; the lifecycle test's SAFETY comment names the PID as the session's child | none needed |
| C28 | `TODO.md`: final-review fixes are Phases 06–09; the spec 011 debt entry names T10–T15's proposed owners | none needed |

Verified on Linux, 2026-11-17: `cargo fmt --check` clean; `cargo clippy --workspace --all-targets --features trial -- -D warnings` clean; `cargo test --workspace --features trial` all pass, with five new tests (`scryned` unit 15, `daemon` 24, `scry` 4, client 44; the 60 s slow-client run is `--ignored`, not rerun); `cargo audit` exits 0. Full trial: 216/219 in both runs, identical outcomes; the 3 failures are the declared ones; every `scryned.*` check passes, including the reworked `scryned.retire`; no trial daemon left running.

## Acceptance criteria review
- A test fails before and passes after each item a test can show: met. C23's new test could fail only by not building; its behaviour is also covered by the C20 test. C26–C28 need none.
- Workspace fmt, clippy, tests and audit: met.
- Full trial the same in two runs: met.

## Must-fix issues
- None.

## Should-fix issues
- None.

## Optional improvements
- None new. The older `#[allow]` attributes listed in the [Phase 08 review](011-scryned-phase-08-review.md) stay with their owners.

## Deviations
- C25 removes the session from `reattaching` at the caller's attach, not in `forget` as the review proposed: that also covers a detach, or a removal, followed by a new attach.
- C23's test is new API rather than red first: `create_with` gained the `fits` step it tests.

## Lessons
- A test that a kill happened must wait for it: `try_wait` straight after `SIGKILL` sees the process still running, and the I22 test first passed on the broken code for that reason.
- Bound a client-supplied value where it enters the daemon, not where one message quotes it: I19 bounded the refusal and missed the stored copy (I23).

## Approval recommendation
- approve

## User gate
- Review this artifact, the plan's Phase 09 and the final review's Resolution; commit Phase 09 if you accept it.
- Choose owners for T10–T15; then run the owner checks (R10 `kill -9`, Remote, Logout) and record them in the plan.
