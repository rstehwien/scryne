# Phase 05 Review - Final review fixes

## Scope compliance
- Takes final review items C1, D1, D2, D3 and the `TODO.md` half of D4. T1 to T5 stay in the debt register with their owners; D4's `docs/design.md` boxes wait for the owner's checks.
- The spec is unchanged. New dependencies: none.

## Validation evidence
- `cargo build`: no warnings. `cargo test --lib`: 268 passed (266 before).
- `cargo clippy --all-targets --features trial`: the 9 library and 3 trial warnings that were there before. One new warning, a collapsible `if` in `osc.rs`, was fixed.
- The trial: 125 passed and 3 failed (the expected three) of 128, the same in both runs. It ran before the collapsible-`if` fix, a pure restructure covered by the `osc` tests, which pass; the trial was not run again after it.
- `dev_shell`: no check failed.
- Not run: the owner checks in `scripts/linux-check.sh` and `mac-check.sh`.

## Items
| Item | Fix | Regression test |
|---|---|---|
| C1 non-UTF-8 live directory panics the layout save | `Scanner` drops a 3008 or OSC 7 directory that is not UTF-8, through one `directory` check | `a_directory_that_is_not_utf8_is_ignored` (raw, escaped and percent-encoded; the next valid one still reads); failed before the fix |
| D1 unused matched line | `WatchHit::Match` carries the rule only; consecutive repeats from one rule merge | the `LineWatcher` tests now assert rules (anchored patterns keep proving the line was assembled right); `a_flood_of_...` and `floods_coalesce_into_one_event` still hold |
| D2 dead code | removed `Model::is_focused`, `AttentionEntry.source`, `identity::icon` and `Workspace::reachable_attention`; `dev_shell` reads `session_entries` | the build, clippy and `dev_shell` |
| D3 clones per event batch | the model counts changes of `app` and `title`; `shown` compares the count | `the_identity_revision_changes_only_with_the_app_or_the_title`; failed against a stub |
| D4 `TODO.md` entry | says spec 006 is built and reviewed, and open until the owner's checks | none: documentation |

## Must-fix issues
- None.

## Should-fix issues
- None.

## Optional improvements
- None.

## Deviations
- D1 changes what a failed watcher test says: it shows a rule number, not the line text.

## Lessons
- A directory read from output is untrusted for more than injection: it must also be representable in the layout's JSON.
