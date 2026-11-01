# Phase 05 Review - Quit and resume

## Scope compliance
- Stays inside the phase: the restore decision, the persisted focus counter, the quit prompt listing agents, the typed resume line, and the banner with Resume or Restart.
- The native quit prompt became a Kit dialog, so it can show each agent's icon.
- New dependencies: none.
- Three lenses reviewed the work (spec, correctness, tests), and two refuting reviewers checked each finding.

## Validation evidence
- `cargo build` clean; `cargo test --lib` 118 passed; `cargo clippy` adds no warnings in the changed files.
- `dev_shell` and `dev_explorer` pass.
- The trial: 84 passed, 3 failed (the expected three), 0 blocked of 87, the same in both runs.

## Acceptance criteria review
- "A trial check quits with fake agent profiles, restarts, and verifies the typed resume lines and the banners": met by `sessions.quit-prompt`, `restore.resume-typed`, `restore.resume-banners` and `restore.resume-banner-button`.

## Must-fix issues
- [x] 1. Fixed: an agent profile run as `program` got its resume line typed into the agent itself, or a "not running" banner over a running agent. A `program` session now restarts on its own.
- [x] 2. Fixed: the focus Scryne gives at startup or after Reset layout counted as the owner's focus, so an untouched `resume_latest` tab could take `--last` from the one last used.

## Should-fix issues
- [x] 3. Fixed: the latest session was chosen by the saved cwd, but a gone cwd restores in the first folder, so two sessions could both resume `--last` there.
- [x] 4. Fixed: a quit prompt closed by the picker's Escape left Quit doing nothing while the picker stayed open. Asking again now replaces the open dialogs.
- [x] 5. Fixed: the trial focused the `latest` sessions in start order, so it could not tell the focus counter from start or save order. It now focuses them in reverse.
- [x] 6. Fixed: the unit test for the latest session gave the higher count to the session saved later, and did not test ties.

## Optional improvements
- [x] 7. Fixed: the banner check called the panel's method; it now clicks the rendered button.
- [-] 8. Refuted: banner sessions counting as running agents in the quit prompt. R5.1 defines running as "started from an agent profile and has not exited".
- [-] 9. Refuted: the quit-prompt check using the prompt's own label function.

## Approval recommendation
- approve.

## User gate
- Review this artifact, the Phase 05 Notes and the Phase 05 commit. `scripts/mac-check.sh` asks for quit and resume with Claude, devbox Claude and Codex on the Mac.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to final-review 002-workspace-spec.md`

