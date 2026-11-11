# Phase 05 Review - final review fixes

## Scope compliance
- Took I1 of the [final review](010-inbox-final-review.md) only. D1–D3 and T1–T3 are untouched.
- No production code changed. One trial check added (`app/src/bin/trial/inbox.rs`, `leave_missed`).

## Validation evidence
| Item | Outcome | Evidence | Regression check |
|---|---|---|---|
| I1 | will not fix: GPUI already ends the stale hover | On every focus change GPUI re-reads the pointer (`Window::bounds_changed`, gpui-pre 0.3.10 `window.rs:2806`; QueryPointer on X11) and re-checks each `on_hover` at the next paint, so `splits::set_hovered(false)` runs and the Inbox is laid out again. X11 skips only grab-mode leaves (gpui-pre-linux `x11/client.rs:1403`); those end at the next pointer motion in the window or the next focus change, which the proposed fix would not improve. | trial `inbox.leave-missed`: over the split, not hovered while another window has focus, not hovered once active again, and a row leaving resizes the Inbox |

Verified on Linux, 2026-11-10: `cargo build` ok; `cargo test --features trial --lib` 386 passed; `cargo clippy --all-targets --features trial` 12 warnings, the baseline. Full trial: 206 of 209 in each run (205 before, plus `inbox.leave-missed`), identical, no flakes; the 3 expected failures (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`).

## Acceptance criteria review
- New trial check passes: met.
- Build, unit tests, clippy at baseline, full trial in two runs: met.

## Must-fix issues
- None.

## Should-fix issues
- None.

## Optional improvements
- [ ] The Inbox's own window-deactivation fallback (`app/src/panels/inbox/mod.rs:286`) is redundant for the same reason: GPUI's re-check also ends the Inbox's hover. Harmless; remove it only if the panel is being simplified anyway.

## Deviations
- The plan's task was to write the fix if the check failed first. It passed with no change, so no fix was written; the check stays as the regression guard.
- The headless platform reports the pointer at (0, 0) after a focus change, so the check proves the Inbox follows the end of the hover, not where X11 puts the pointer.

## Lessons
- A review finding that rests on framework behavior (here, when GPUI ends a hover) should cite the framework's code before it is raised. I1 would have been a debt note, not an important finding.

## Approval recommendation
- approve

## User gate
- Review this artifact, the plan's Phase 05 evidence and the final review's Resolution.
- Remaining for spec 010: the owner checks in the plan's Phase 04 evidence.
- D1–D3 were taken in Phase 06 ([review](010-inbox-phase-06-review.md)).
