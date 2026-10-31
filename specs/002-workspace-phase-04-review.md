# Phase 04 Review - Starting sessions

## Scope compliance
- Stays inside the phase: New session (profiles, then a directory), New terminal through `default_profile`, Edit profiles…, save-to-reload, and `area` placement with the last-focused agent group.
- The New session picker is the Ctrl+K picker in two more modes rather than a second dialog.
- New dependencies: none.
- Four lenses reviewed the work (correctness, spec, UI, tests), and two refuting reviewers checked each finding.

## Validation evidence
- `cargo build` clean; `cargo test --lib` 108 passed; `cargo clippy` adds no warnings in the changed files.
- `dev_shell` and `dev_explorer` pass.
- The trial: 80 passed, 3 failed (the expected three), 0 blocked of 83, the same in both runs.

## Acceptance criteria review
- "Trial checks cover the picker in file order and the empty-profiles case": met by `sessions.new-session-order` and `sessions.no-profiles`. `sessions.new-session-directory`, `sessions.areas` and `sessions.edit-profiles` cover the rest of R2.

## Must-fix issues
- [x] 1. Fixed: the directory step kept the profile list's highlighted row, so Enter could start in a workspace folder instead of the default. The picker now highlights the first row whenever it shows a new list.

## Should-fix issues
- [x] 2. Fixed: a typed directory with a space in its path got no "Start in" entry.
- [x] 3. Fixed: the trial drove the steps by index, compared the default directory with the function under test, used an order a byte sort would also give, and could not tell the agent group from the first center group. It now uses Enter and Down, sets the Explorer selection itself, uses an order no sort gives, checks icons and tints, splits the center first, and types a directory with a space.

## Optional improvements
- [x] 4. Fixed: picker rows read a profile's SVG file on every render; the entry now holds the bytes.
- [x] 5. Fixed: `reload_settings` carried `show_settings_error`'s doc comment.
- [x] 6. Fixed (one refuter): the section left sessions in the right dock, which changed what `restore.restart` exercises. It now closes what it opened.
- [-] 7. Refuted: a selected file counting as its folder, and the workspace folders in the directory list not being asserted.

## Approval recommendation
- approve.

## User gate
- Review this artifact, the Phase 04 Notes and the Phase 04 commit. `scripts/mac-check.sh` asks for New session and Edit profiles on the Mac.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 002-workspace-plan.md`
