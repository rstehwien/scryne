# Phase 02 Review - Default layout and Toggle Explorer

## Scope compliance
- Stays inside the phase: the default layout, the Inbox placeholder (`panels/inbox.rs`, `PanelKind::Inbox`), Toggle Explorer, positional area names, the status bar's Explorer button, `launch::default_spec`, and the trial's own fixture layout (`fixture::layout`).
- `launch::default_spec` holds spec R2.2's rule early, because R4.2's center session needs it. Phase 04's New terminal will use it.
- New dependencies: none.
- Three independent lenses reviewed the work (spec, toggle, persistence), and two refuting reviewers checked each finding.

## Validation evidence
- `cargo build` clean; `cargo test --lib` 100 passed; `cargo clippy` adds no warnings in the changed files.
- `dev_shell` and `dev_explorer` pass.
- The trial: 72 passed, 3 failed (the expected three), 0 blocked of 75, the same in both runs. An earlier run went wrong because review agents regenerated the fixture while it ran; it was rerun with nothing else running.

## Acceptance criteria review
- "A trial check moves the Explorer to the right dock, toggles it, restarts, and resets the layout": met by `layout.explorer-toggle` and `layout.explorer-reset`.

## Must-fix issues
- None.

## Should-fix issues
- [x] 1. Fixed: `dev_shell` lost focus after the fixture layout, and it expected Reset layout to bring back the fixture panels. The fixture layout now focuses the agent. The example checks the new default layout, then lays out the fixture again.
- [x] 2. Fixed: Reset layout reused the old default session after `default_profile` changed, because sessions were matched by an empty title. It now reuses the session only while its profile and directory are unchanged.

## Optional improvements
- [x] 3. Fixed: Toggle Explorer collapsed a dock hidden by a zoom. It now reveals the Explorer, and the trial checks this.
- [x] 4. Fixed, though refuted: the trial header says 3 of 75.
- [-] 5. Will not fix (refuted): the plan was not yet ticked when the review ran.
- [-] 6. Will not fix (refuted): the status bar's Explorer button state when the Explorer is in Main or closed.

## Approval recommendation
- approve.

## User gate
- Review this artifact, the Phase 02 Notes and the Phase 02 commit. `scripts/mac-check.sh` asks for the drag to the right dock on the Mac.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 002-workspace-plan.md`
