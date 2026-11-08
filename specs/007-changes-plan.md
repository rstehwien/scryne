# Plan 007-changes

## Gaps
- Status parsing skips a rename's source path (`app/src/panels/projects/git.rs:821`); R3.3 and the changed list need it.
- `diff_file` treats a file missing from the index as untracked, so a staged deletion (`git rm`) fails instead of showing every line removed (`app/src/panels/file/git.rs:43`).
- A file panel needs a document, and `Documents::open` fails for a file not on disk (`app/src/panels/file.rs:150`).
- A panel in Diff with no diff leaves Diff mode (`app/src/panels/file.rs:451`); a Diff-only panel has no other mode to fall back to.
- The 2 s poll reads only Git directory metadata (`app/src/panels/projects/mod.rs:112`), so an edit in a repository whose folder is not listed shows at the next 60 s sweep, not within R1.3's 5 s.

## Phase 01 - What changed, in order

Goal: a pure function turns the tracked repositories' statuses into each project folder's changed tree and the project's ordered list of changed files (R1.1, R1.2, R2.2 to R2.5, R4.2).

### Tasks
- [x] Failing tests first, on hand-built statuses: modified, added, deleted, renamed, conflicted and untracked files all count; an untracked directory is one entry; a deleted file has an entry; a file in a nested repository appears once, under the innermost repository; directories sort as the normal tree does (`compare_entries`); a folder with no changes is empty; the project list runs folder by folder, in panel order, through each tree depth-first.
- [x] `git.rs`: `GitState::changes_under`, with a test on real repositories: modified, staged deletion, `git mv`, an untracked directory, and a nested repository's changes in place of the outer one's `deep/`. The rename source is not kept here (see the evidence).
- [x] `src/panels/projects/changes.rs`: build the changed tree for one folder from `GitState`, and the project's ordered list from its folders' trees. The panel exposes the list for a path's first project in panel order.

### Acceptance criteria
- The tests above pass; `cargo test --lib` and the trial's `repos.*` checks pass unchanged.

### Out of scope
- Drawing anything, opening anything.

### Risks / blockers
- An outer repository reports a nested repository it does not track as an untracked directory (`deep/`). The tree must show the nested repository's own changes there, not one untracked row.
- Statuses keep at most 10,000 entries per repository; past that the changed list is cut short, silently.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: `changes_show_under_their_innermost_repository` (`git::tests`) failed against a stub returning nothing and passes now. The five `changes::tests` were written with the module, so they never ran red.
- `cargo test --lib`: 274 passed. `cargo build`: no warnings. `cargo clippy --all-targets --features trial`: the 9 library and 3 trial warnings that were there before, none in files this phase touched.
- Trial: 125 of 128, identical across both runs; the three failures are the expected `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and `restore.restart-dirty-doc`. Every `repos.*` check passes.
- Deviation: the rename source stays out of `GitState`. Phase 03's `diff_file` finds it from Git on each refresh, so keeping it here would be unused.
- Deviation: an untracked directory that holds a tracked repository (the outer repository's `work/` around `work/team/deep`) is left out, so the nested repository's own changes show there. Other untracked files in that directory do not show.
- Untracked directories are not in the Next and Previous order: they cannot open in a Diff.
- `model::compare_names` now does the comparison, and `compare_entries` calls it, so changed trees sort as listings do.

## Phase 02 - The Changed only view

Goal: the Projects panel header toggles a view of only the changed files, kept current within 5 s (R1.3, R2).

### Tasks
- [x] Failing tests first where the logic is pure: collapsing in the changed view leaves the normal expansion untouched; turning the toggle on again expands everything; the saved view state carries the toggle and no changed-view collapses.
- [x] Header toggle **Changed only**, kept in `view_state` and read back by `restore`, off for a new panel.
- [x] `rebuild_rows` builds the changed view from phase 01's trees: sessions as usual, hidden empty folders and projects, the "No changes" line, the normal tree's status letter and colour on each row. A deleted file's row is `D`.
- [x] Expanding an untracked directory lists it from disk with the normal listing.
- [x] While the view is on and the window focused, re-read every tracked repository's status every 5 s through the existing queue.
- [x] Trial checks (`repos.rs` or a new `changes.rs`): acceptance 2, 4 (the row), 7 and 8.

### Acceptance criteria
- Those trial checks pass; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in both runs.

### Out of scope
- What activating a row opens; that stays Source or Preview until phase 03.

### Risks / blockers
- A 5 s full re-read of 200 repositories must stay off the UI thread and not starve the 2 s poll; the queue's cap and ranking already apply.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: `changed_directories_start_open_and_untracked_ones_closed_until_reset` was written with `ChangedExpansion`, so it never ran red. The trial checks are the real proof: `changes.shell-edit` failed until the trial focused the window (R1.3 re-reads only while focused) and passes now.
- `cargo test --lib`: 275 passed. Clippy: no new warnings once `from_disk` was renamed `lists_from_disk`.
- Trial, first full run: 128 of 132. The expected three failed, plus `changes.list`: `repos.shell-edit` leaves `work/team/deep/from-shell.txt` behind, and the list showed it. The changes section now removes that file first and writes `changes-shell.txt` for its own check. Run 2 was stopped as stale; phase 03's full trial re-verifies phase 02.
- New trial checks: `changes.list` (acceptance 2, and the layout keeps the toggle), `changes.deleted-row` (acceptance 4, the row), `changes.shell-edit` (acceptance 7: 2.96 s in the deep repository, under collapsed directories) and `changes.toggle-off` (acceptance 8 and R2.6).
- The 5 s comes from re-reading every tracked repository's status every 4 s while the view is on and the window is focused, using the 2 s tick that already exists. A status whose files changed rebuilds the rows.
- In the changed view, Collapse All closes only the changed view's directories (R2.6).
- Row lookups (`node_is_dir`, `node_expanded`, `place_of`, `place_in`) read the rows shown, because a deleted file has a row and no listing.
- `TreeModel::push_listing` lists an untracked directory from disk, using the changed view's own expansion.

## Phase 03 - Opening in Diff

Goal: a changed file opens in Diff from the changed view, a deleted file opens as a Diff-only panel, and a renamed file diffs against its old path (R3).

### Tasks
- [x] Failing tests first in `file/git.rs`: a staged deletion and an unstaged one each give every line removed; a staged rename with one edited line gives one line removed and one added; a deleted file restored or committed gives no changes.
- [x] `diff_file`: tell untracked from deleted by HEAD, not only the index; find a staged rename's source and diff the two paths with rename detection.
- [x] `OpenFile` carries an optional mode. The changed view asks for Diff, and an open panel switches to Diff; the normal tree opens as today.
- [x] A Diff-only file panel for a path not on disk: no document, no Source or Preview, stays in Diff and says "No changes" when Git reports none, refreshing like any Diff.
- [x] Trial checks: acceptance 3, 4 (the Diff) and 5.

### Acceptance criteria
- Those trial checks pass, with the earlier ones; `cargo test --lib`, `cargo clippy` and the full trial pass.

### Out of scope
- Restoring a Diff-only panel after a relaunch; it is dropped like any file that is gone.
- An unstaged rename, which Git reports as a deletion and an untracked file.

### Risks / blockers
- A file panel without a document touches every caller of `document()`: dirty checks, save, the quit prompt and the layout. An optional document, or a separate panel kind, are both fine; pick the one that touches less.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: the four `file/git.rs` tests were written alongside the new `diff_file`, and no red run of them was recorded. `changes.deleted-diff` and `changes.rename` were also written against the finished code.
- `cargo test --lib`: 281 passed. Clippy: no new warnings.
- Trial: 132 of 135, identical across both runs; only the expected three failed. Every `changes.*` check passes, which re-verifies phase 02 after the leftover-file fix.
- New trial checks: `changes.open-diff` (acceptance 3, and an open panel switches to Diff), `changes.deleted-diff` (acceptance 4: every line removed, then no changes once restored) and `changes.rename` (acceptance 5: one line removed, one added).
- `OpenFile` carries `diff: bool` rather than a mode; Diff is the only mode a caller asks for.
- A Diff-only panel is a `FilePanel` whose document is `None`. Callers of `document()` handle the `None`; save, the dirty note and the quit prompt skip it.
- Acceptance 3 says README.md opens in Source from the normal tree; R3.1 and the code open it in Preview, as every Markdown file does. The check expects Preview.
- `diff_file` runs Git from the nearest directory that still exists, so a file inside a deleted directory diffs too.

## Phase 04 - Next and previous file

Goal: from a Diff, step through the project's changed files in the changed view's order, closing the panels the stepping opened (R4).

### Tasks
- [x] Failing tests first on the pure parts: the neighbour of a file in the project list, none at either end; which panels close behind (opened by stepping, no unsaved edits).
- [x] Diff header: Previous file and Next file buttons, disabled at the ends. Alt+↑ and Alt+↓ in the file panel's key context.
- [x] The workspace handles the step: asks the Explorer for the list, opens or focuses the neighbour in Diff in the current panel's tab group, and closes the panel left when stepping opened it and it is clean.
- [x] Trial check: acceptance 6, from `repo-001` into the deep repository, stopping at the last, with one dirty panel left open.
- [x] `scripts/mac-check.sh` and `linux-check.sh`: the toggle's look, the Diff header buttons, and Option+↑/↓ on the Mac, by hand.

### Acceptance criteria
- Every spec acceptance item passes; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in both runs.

### Out of scope
- Preview tabs, which later replace closing behind.

### Risks / blockers
- Several Projects panels can be open; the first one the workspace finds answers.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: the `neighbour` and `StepTrail` tests in `changes.rs` were written with that code, so no red run was recorded. `changes.step` was the real proof. It failed twice before passing:
  - Once a step closed the panel behind it, focus went nowhere, so the next Alt+↓ did nothing. The workspace now focuses the stepped-to panel after closing.
  - Each `git diff` refresh builds a new `DiffState`, and a focused one took the focus with it when dropped. The file panel now notes each frame whether its diff has focus and hands focus to the new state after a refresh. A Diff someone is reading kept losing keyboard focus the same way, whenever a refresh landed.
- The trial's `focused_file` reads focus through the workspace (`focused_key`).
- `cargo test --lib`: 281 passed. Clippy: the 12 warnings from before, none new.
- Trial: 133 of 136, identical across both runs; only the expected three failed.
- `changes.step` (acceptance 6): README.md, Alt+↑ twice to App.java, none past it, Alt+↓ through NOTES.md (left unsaved) and README.md to the deep repository's scratch.txt, none past it. App.java's panel closed behind; README.md (opened by hand) and NOTES.md (unsaved) stayed.
- Any file opened by hand, through the tree, the picker or Diff, leaves the step trail, so stepping away from it later never closes it.
- The neighbour comes from the first open Projects panel. With none open, both buttons are disabled and both keys do nothing (R4.4). A Projects panel hidden by collapsing its dock still counts as open.
- Untracked directories are not in the order (phase 01).
