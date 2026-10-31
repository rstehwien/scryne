# Phase 01 Review - Workspace folders

## Scope compliance
- Stays inside the phase: `workspace/folders.rs` (new), the multi-root Explorer, Open folder… / Close folder / Open recent in the workspace and the picker, `LayoutFile` version 2, the title and status bars, `scripts/mac-check.sh`, the README, and the trial's `folders` section.
- Spec R3.8 is new. Open folders never nest, which the review showed the Explorer needs.
- New dependencies: none.
- Four independent lenses reviewed the work (spec, model, workspace, persistence), and two refuting reviewers checked each finding. A second pass checked the fixes the same way.

## Validation evidence
- `cargo build` clean; `cargo test --lib` 99 passed; `cargo clippy` adds no warnings in the changed files.
- `cargo run --features trial --example dev_explorer`: ok (14 listings, 15 watched dirs, a non-UTF-8 folder opens as a top-level node).
- The trial: 70 passed, 3 failed (the expected three), 0 blocked of 73, the same in both runs; the four `folders.*` checks pass.

## Acceptance criteria review
- "Trial checks cover opening two folders and closing one while its terminal keeps running, and Open recent": met by `folders.open-two`, `folders.close-keeps-terminal` and `folders.open-recent`. `folders.no-nesting` checks R3.8.
- The native picker is not driven headless. The trial calls `add_folders`, which Open folder… calls with the picker's answer. `mac-check.sh` asks the owner to try the picker.

## Must-fix issues
- [x] 1. Fixed: nested open folders shared one Explorer node per path. The inner folder could hang on Loading, and closing the outer one unwatched it. Open folders now never nest.
- [x] 2. Fixed: a nested pair in a loaded or seeded list stayed in the saved list, hidden. It came back when the outer folder closed, and could not be closed by itself. The list now keeps the earlier folder of the pair.
- [x] 3. Fixed: opening a folder that holds a hidden one left the hidden one ahead of it, or saved the folder twice.

## Should-fix issues
- [x] 4. Fixed: the command-line folder was deleted from the saved recent list. It is now only hidden while open.
- [x] 5. Fixed: `start_dir` could return an open folder that no longer exists. It now skips those.
- [x] 6. Fixed: the default layout opened `~/README.md` when no open folder existed.
- [x] 7. Fixed: Open recent on a folder inside an open one did nothing. It now reveals the folder, as Open folder… does.
- [x] 8. Fixed: a reveal could wait forever when its folder closed or its ancestor was removed during a listing.
- [x] 9. Fixed: the trial's folders section left a dead terminal tab that the restart section brought back.

## Optional improvements
- [x] 10. Fixed: a reveal from Open folder… ran against the Explorer's old folder set and could be lost.
- [-] 11. Will not fix (refuted): an unreadable `workspace.json` is treated as a first run and overwritten, as `layout.json` is.
- [-] 12. Will not fix (refuted): no picker command is literally named "Open recent". Recent folders are listed in the picker's Recent area.
- [-] 13. Will not fix (refuted): the close prompt counts tabs only. Every session has a tab.
- [-] 14. Will not fix (refuted): the first-run seed is saved even when a seed folder is missing.
- [-] 15. Will not fix (refuted): while open, the command-line folder takes one of the 20 recent slots.
- [-] 16. Will not fix (refuted): `ExplorerPanel::reveal` joins a relative path onto the first folder. Every caller passes an absolute path.

## Approval recommendation
- approve.

## User gate
- Review this artifact, the Phase 01 Notes and the Phase 01 commit. On the Mac, `scripts/mac-check.sh` covers Open folder… with the native picker.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 002-workspace-plan.md`
