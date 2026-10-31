# Phase 03 Review - Icons and labels

## Scope compliance
- Stays inside the phase: the bundled glyphs and their licence, `sessions::identity` (icon, tint, label, tooltip, suffixes), the persisted `ShellSpec::icon`, the tab title, and the Rename dialog.
- The built-in fallback session now has an empty title, so R1.5's automatic label applies to it; `default_spec`'s test changed with it.
- New dependencies: none.
- Four lenses reviewed the work (correctness, spec, UI events, tests), and two refuting reviewers checked each finding.

## Validation evidence
- `cargo build` clean; `cargo test --lib` 106 passed; `cargo clippy` adds no warnings in the changed files.
- `dev_shell` and `dev_explorer` pass.
- The trial: 75 passed, 3 failed (the expected three), 0 blocked of 78, the same in both runs.

## Acceptance criteria review
- "A trial check renames a tab, simulates a restart, and the name is still there": met by `sessions.rename` (double-click, empty name, F2) and `sessions.rename-restart`. `sessions.rename-saved` checks that the restarted app writes a rename to its layout file.

## Must-fix issues
- None.

## Should-fix issues
- [x] 1. Fixed: a rename reached `layout.json` only with the next layout change or a clean quit. Renaming now notifies the session registry, which the workspace observes to schedule a save.
- [x] 2. Fixed: Rename from the tab menu returned focus to the closed menu. The menu now opens the dialog after it has closed.

## Optional improvements
- [x] 3. Fixed: `mac-check.sh` expected the profile's label on a Claude tab, which shows Claude's own title.
- [-] 4. Will not fix: double-click, the menu and the tooltip cover the tab's icon and label, not the Kit tab's padding. The Kit tab has no hooks for them.
- [-] 5. Will not fix (one refuter): a layout saved by an earlier phase-0 build keeps the old automatic title "shell" as a typed name. Rename with an empty name clears it.
- [-] 6. Refuted: five test-coverage findings, including the trial's dialog keystrokes and the `repo_name` test's temp directory.

## Approval recommendation
- approve.

## User gate
- Review this artifact, the Phase 03 Notes and the Phase 03 commit. `scripts/mac-check.sh` asks for the icons and Rename on the Mac.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 002-workspace-plan.md`
