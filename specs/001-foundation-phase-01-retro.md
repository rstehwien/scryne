# Phase 01 Retrospective - The app crate

## What changed
- `app/` is the `scryne` crate and binary, copied from the prototype's tracked files. The prototype is unchanged and tagged `gpui-trial-final`.
- The crate path, `app_id`, window title, fixture marker, README, `lib.rs` docs and `Cargo.toml` description no longer call it a throwaway trial.
- The trial's header comment lists its three expected failures and states that no checks were removed (spec R1.3).
- After the review: the trial's `results.json` title and the theme's `author` no longer say "GPUI trial" (optional 2), and the plan gained the harness task that should-fix 1 asked for.

## Checklist updates
- completed: all four Phase 01 tasks.
- blocked: none.

## Review follow-up
- Should-fix 1 `[x]`: 002 Phase 02's first task now builds the trial's own `agent`, `tunnel` and `logs` panels before the default layout changes, and the 001 plan's Gaps point to it.
- Optional 2 `[x]`: `app/src/bin/trial.rs:121`, `app/assets/themes/scryne.json:4`.
- Optional 3 `[-]`: owner 001 Phase 02, which pins `serde_json_lenient` and `indexmap` with `=`.

## Known issues
- Until 002 Phase 02 runs its first task, the trial still finds its panels by the fixture layout's labels. Spec R1.3's "build their own panels" clause is planned, not yet implemented.

## Risks discovered
- 002 Phase 02 would break five trial lookups if its tasks ran out of order. The resulting failures would be setup errors, not check failures, so the trial count would drop silently. The task is placed first in that phase for this reason.

## Recommended next step
- Commit Phase 01 on `phase-0` (Q3), then run `implement-next-phase` for 001 Phase 02.

## Approval state
- draft pending user review
