# Phase 06 Review - final review cleanup

## Scope compliance
- Took D1–D3 of the [final review](010-inbox-final-review.md) only. T1–T3 and the Phase 05 review's optional item are untouched.
- No behavior change: one comment moved, one spec sentence amended, and one function now builds a single tree instead of three.

## Validation evidence
| Item | Fix | Regression check |
|---|---|---|
| D1 | `row_is`'s doc comment moved back above it; `git_dot` keeps only its own (`app/src/panels/projects/mod.rs`) | none needed; clippy and docs unchanged |
| D2 | Spec R5.2: the height follows the lines the Inbox draws (its rows, and project headers when they show), and changes only when that count does | trial `inbox.height`, `inbox.collapse` (unchanged, pass) |
| D3 | `Tree::row_count` and `Tree::lines(collapsed)` (`app/src/panels/inbox/model.rs`); `sync_inbox` builds one `Tree` and reads rows, lines and the strip's counts from it; `InboxPanel::line_count` takes that tree | unit test `the_lines_drawn_are_the_rows_and_the_shown_headers_less_collapsed_rows`, red first; trial `inbox.height`, `inbox.minimize` |

Verified on Linux, 2026-11-10: `cargo build` ok; `cargo test --features trial --lib` 387 passed (386 before, plus 1); `cargo clippy --all-targets --features trial` 12 warnings, the baseline. Full trial: 206 of 209 in each run, identical, no flakes; the 3 expected failures (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`).

## Acceptance criteria review
- No behavior change; build, unit tests, clippy at baseline, full trial in two runs: met.

## Must-fix issues
- None.

## Should-fix issues
- None.

## Optional improvements
- None.

## Deviations
- None.

## Lessons

## Approval recommendation
- approve

## User gate
- Review this artifact, the plan's Phase 06 evidence and the final review's Resolution; commit Phases 05 and 06 if you accept them.
- Remaining for spec 010: the owner checks in the plan's Phase 04 evidence.
- Then the next cycle: `Use the human-gated-spec-driven-ai-development skill to review-spec for specs/011-<label>-spec.md`
