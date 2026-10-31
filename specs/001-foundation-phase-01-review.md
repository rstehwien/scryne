# Phase 01 Review - The app crate

## Scope compliance
- The phase stays inside its tasks: a copy of the prototype's 47 tracked files into `app/` (the file lists match exactly; no `target/`, `trial-output/`, `.fixture/`, `layout.json` or `docs/`), the renames, the rewritten wording and the trial header. No behaviour changes.
- Every code difference from `prototypes/gpui-trial` is the crate path `scryne_gpui_trial` -> `scryne`, the package and binary name, `app_id`, the window title, the fixture marker text and comments. `app/Cargo.lock` differs from the prototype's only in the package name.
- `git diff main -- prototypes/` is empty, and the working tree has no changes under `prototypes/` or `docs/`.
- The tag `gpui-trial-final` is a lightweight tag on `5ae9a4e`, the last commit that touches `prototypes/gpui-trial` and the tip of `main`. `phase-0` descends from `main`.
- macOS by inspection: no `cfg` gate or key binding changed. `app_id` was already ungated and the Linux-only window fields keep their `cfg(target_os = "linux")` gates (`app/src/main.rs:44-47`). `signal-hook` stays a `cfg(unix)` dependency.

## Validation evidence
Rerun independently by this review, from `app/`:
- `cargo build`: passed, no warnings.
- `cargo test --lib`: 25 passed, 0 failed. Both trees carry 27 test attributes.
- `cargo build --features trial --bins --examples`: passed.
- Headless trial, rerun after the header comment was added: 61 passed, 3 failed, 0 blocked of 64 in both runs (127.0 s and 126.3 s), identical outcomes, exit 0. The failures are `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and `restore.restart-dirty-doc`, which match the header and `prototypes/gpui-trial/docs/results.md`.

## Acceptance criteria review
- `cargo build`, `cargo test --lib` and the trial pass with the prototype's counts: met.
- `git diff main -- prototypes/` is empty: met.
- Spec R1.1 (crate and binary `scryne`, prototype unchanged, tag): met.
- Spec R1.2 (gpui-kit `=0.8.1`, no new Zed crates, new dependencies pinned): met. The phase adds no dependencies.
- Spec R1.3: partial. The tests and the trial pass, and the header lists the expected failures and states that no checks were removed. The clause "trial checks that depend on a layout build their own panels" has no plan task yet (should-fix 1).

## Must-fix issues
- None.

## Should-fix issues
- [x] 1. Spec R1.3's "trial checks that depend on a layout build their own panels" (`specs/001-foundation-spec.md:21`) has no task in either plan. The trial still looks up the fixture layout's panels by label: `agent` (`app/src/bin/trial.rs:161`, `app/src/bin/trial/layout.rs:23`), `tunnel` (`app/src/bin/trial/workspace.rs:19`, `:187`) and `logs` (`app/src/bin/trial/layout.rs:269`). Spec 002 Phase 02 replaces the default layout (`specs/002-workspace-plan.md:32`), and these checks would then fail with "agent panel" or "tunnel panel" errors rather than test anything. Recommend adding a task to 002 Phase 02: build these panels explicitly in the trial harness before the default layout changes. Owner: the plan, before 002 Phase 02 starts.
  - Fixed in the plan: the first task of 002 Phase 02 now builds the trial's own `agent`, `tunnel` and `logs` panels (`specs/002-workspace-plan.md`, Phase 02 Tasks), and the 001 plan's Gaps point to it (`specs/001-foundation-plan.md`). The harness change itself is owned by 002 Phase 02.

## Optional improvements
- [x] 2. Prototype wording is left in two places outside the README, `lib.rs` and `Cargo.toml`, which the task named: the trial's `results.json` title `"Scryne GPUI component trial (headless, automated)"` (`app/src/bin/trial.rs:121`) and the theme `"author": "Scryne GPUI trial"` (`app/assets/themes/scryne.json:4`). Both are cosmetic. The fake prompt path in `app/src/bin/trial/terminal.rs:205` must stay, since its 71-character length is what that check measures.
  - Fixed: the `results.json` title is now `"Scryne headless trial (automated)"` (`app/src/bin/trial.rs:121`) and the theme author is `"Scryne"` (`app/assets/themes/scryne.json:4`). The rerun recorded in the Phase 01 Notes of `specs/001-foundation-plan.md` used both.
- [x] 3. `anyhow`, `serde`, `serde_json` and `image` keep caret ranges (`app/Cargo.toml:40-43`). R1.2 asks only that new dependencies be pinned, and `Cargo.lock` pins these, so this is compliant. Phase 02 adds `serde_json_lenient` and `indexmap` and must pin them with `=`.
  - Deferred: owner 001 Phase 02, which adds those dependencies. Nothing to change in Phase 01.
  - Fixed in 001 Phase 02: `serde_json_lenient = "=0.2.4"` and `indexmap = "=2.14.2"` (`app/Cargo.toml`); evidence in the Phase 02 Notes of `specs/001-foundation-plan.md`.

## Approval recommendation
- approve. Should-fix 1 is a gap in the plan, not in this phase's code. It needs a plan edit before 002 Phase 02, not a revision of this phase.

## User gate
- Review this artifact, the Phase 01 notes in `specs/001-foundation-plan.md`, and the `app/` tree.
- If approved, commit Phase 01 on `phase-0` (Q3) and continue with Phase 02.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 001-foundation-plan.md`
