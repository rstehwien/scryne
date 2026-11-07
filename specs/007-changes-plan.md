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
- [ ] Failing tests first, on hand-built statuses: modified, added, deleted, renamed, conflicted and untracked files all count; an untracked directory is one entry; a deleted file has an entry; a file in a nested repository appears once, under the innermost repository; directories sort as the normal tree does (`compare_entries`); a folder with no changes is empty; the project list runs folder by folder, in panel order, through each tree depth-first.
- [ ] `git.rs`: keep each renamed file's source path beside its status, and a test that `git mv` plus a one-line edit reports both paths.
- [ ] `src/panels/projects/changes.rs`: build the changed tree for one folder from `GitState`, and the project's ordered list from its folders' trees. The panel exposes the list for a path's first project in panel order.

### Acceptance criteria
- The tests above pass; `cargo test --lib` and the trial's `repos.*` checks pass unchanged.

### Out of scope
- Drawing anything, opening anything.

### Risks / blockers
- An outer repository reports a nested repository it does not track as an untracked directory (`deep/`). The tree must show the nested repository's own changes there, not one untracked row.
- Statuses keep at most 10,000 entries per repository; past that the changed list is cut short, silently.

## Phase 02 - The Changed only view

Goal: the Projects panel header toggles a view of only the changed files, kept current within 5 s (R1.3, R2).

### Tasks
- [ ] Failing tests first where the logic is pure: collapsing in the changed view leaves the normal expansion untouched; turning the toggle on again expands everything; the saved view state carries the toggle and no changed-view collapses.
- [ ] Header toggle **Changed only**, kept in `view_state` and read back by `restore`, off for a new panel.
- [ ] `rebuild_rows` builds the changed view from phase 01's trees: sessions as usual, hidden empty folders and projects, the "No changes" line, the normal tree's status letter and colour on each row. A deleted file's row is `D`.
- [ ] Expanding an untracked directory lists it from disk with the normal listing.
- [ ] While the view is on and the window focused, re-read every tracked repository's status every 5 s through the existing queue.
- [ ] Trial checks (`repos.rs` or a new `changes.rs`): acceptance 2, 4 (the row), 7 and 8.

### Acceptance criteria
- Those trial checks pass; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in both runs.

### Out of scope
- What activating a row opens; that stays Source or Preview until phase 03.

### Risks / blockers
- A 5 s full re-read of 200 repositories must stay off the UI thread and not starve the 2 s poll; the queue's cap and ranking already apply.

## Phase 03 - Opening in Diff

Goal: a changed file opens in Diff from the changed view, a deleted file opens as a Diff-only panel, and a renamed file diffs against its old path (R3).

### Tasks
- [ ] Failing tests first in `file/git.rs`: a staged deletion and an unstaged one each give every line removed; a staged rename with one edited line gives one line removed and one added; a deleted file restored or committed gives no changes.
- [ ] `diff_file`: tell untracked from deleted by HEAD, not only the index; find a staged rename's source and diff the two paths with rename detection.
- [ ] `OpenFile` carries an optional mode. The changed view asks for Diff, and an open panel switches to Diff; the normal tree opens as today.
- [ ] A Diff-only file panel for a path not on disk: no document, no Source or Preview, stays in Diff and says "No changes" when Git reports none, refreshing like any Diff.
- [ ] Trial checks: acceptance 3, 4 (the Diff) and 5.

### Acceptance criteria
- Those trial checks pass, with the earlier ones; `cargo test --lib`, `cargo clippy` and the full trial pass.

### Out of scope
- Restoring a Diff-only panel after a relaunch; it is dropped like any file that is gone.
- An unstaged rename, which Git reports as a deletion and an untracked file.

### Risks / blockers
- A file panel without a document touches every caller of `document()`: dirty checks, save, the quit prompt and the layout. An optional document, or a separate panel kind, are both fine; pick the one that touches less.

## Phase 04 - Next and previous file

Goal: from a Diff, step through the project's changed files in the changed view's order, closing the panels the stepping opened (R4).

### Tasks
- [ ] Failing tests first on the pure parts: the neighbour of a file in the project list, none at either end; which panels close behind (opened by stepping, no unsaved edits).
- [ ] Diff header: Previous file and Next file buttons, disabled at the ends. Alt+↑ and Alt+↓ in the file panel's key context.
- [ ] The workspace handles the step: asks the Explorer for the list, opens or focuses the neighbour in Diff in the current panel's tab group, and closes the panel left when stepping opened it and it is clean.
- [ ] Trial check: acceptance 6, from `repo-001` into the deep repository, stopping at the last, with one dirty panel left open.
- [ ] `scripts/mac-check.sh` and `linux-check.sh`: the toggle's look, the Diff header buttons, and Option+↑/↓ on the Mac, by hand.

### Acceptance criteria
- Every spec acceptance item passes; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in both runs.

### Out of scope
- Preview tabs, which later replace closing behind.

### Risks / blockers
- With no Explorer open there is no tracked set; the buttons are then disabled, as at the ends.
