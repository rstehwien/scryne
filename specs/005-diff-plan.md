# Plan 005-diff

## Phase 01 - Diff in context

Goal: the file panel's Diff shows changes inside the whole file, with fold rows and the Whole file and Side by side switches (spec R1–R3).

### Tasks
- [x] Write a failing test first: `git::diff_file` on a fixture repository with a 500-line file and a one-line change returns one hunk covering all 500 lines; the same for a repository with no commits.
- [x] `src/panels/file/git.rs`: ask Git for whole-file context on the HEAD and index diffs (R1.1).
- [x] `src/panels/file.rs`: build `DiffState` with 3 context lines, 20 expansion lines and `min_collapsed_lines` 3, so runs of 2 lines or fewer never fold (R2), and keep the panel's Whole file and Side by side flags.
- [x] The two switches in the Diff header beside the counts; Whole file calls `expand_unchanged` / `collapse_unchanged`, Side by side calls `set_mode` (R3.1, R3.4).
- [x] On refresh, reapply both flags to the new `DiffState` (R3.3).
- [x] Headless trial checks: fold rows on a one-line change, Whole file, Side by side, and both switches kept after a save.

### Acceptance criteria
- The spec's three acceptance checks pass, the first two as trial checks.
- `cargo test --lib` passes; the trial keeps its three expected failures and no others; a Linux build; the owner uses it on real work.

### Out of scope
- Staged, unstaged and range diff targets (Phase 2).
- A diff-only view for a file deleted on disk (Phase 2).
- Remembering the switches across panels or restarts.
- Keeping the scroll position across a refresh: gpui-kit's `DiffState` has `scroll_to_line` but no public way to read the top visible line, so a refresh starts at the top, as it does today.

### Risks / blockers
- `DiffState::set_files` resets expansion and scroll too, so refresh builds a new state and reapplies the flags rather than updating in place.

### Implementation evidence
- Status: implemented, awaiting the owner's review and use on real work.
- Red/green: `git::tests::head_diff_covers_the_whole_file` and `index_diff_before_the_first_commit_covers_the_whole_file` failed with `@@ -247,7 +247,7 @@`, then passed with `--unified=100000000`; `an_untracked_file_is_all_added` covers R1.2.
- `cargo test --lib`: 136 passed. `cargo build` and `cargo build --release` clean on Linux.
- Trial: 99 of 102 passed, identical across both runs; the failures are the three expected ones (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`).
- New trial checks, all passing: `diff.context-folds` (+1 −1, fold rows at pairs 0 and 253), `diff.whole-file` (no fold rows), `diff.side-by-side` (`Split`), `diff.switches-kept` (new `DiffState` after a save, both switches on, `Split`, no fold rows). `files.diff` still matches `git diff --numstat` with whole-file context (R1.3).
- Deviation: the task said a "2-line minimum fold"; gpui-kit folds runs of at least `min_collapsed_lines`, so the spec's R2.2 needs 3.
- Open: the owner uses it on real work.

### Notes
- gpui-component 0.8.1 `diff/state.rs` already folds runs (`context_lines`, `expand_fold`) and has `expand_unchanged` and `DiffMode::Split`; Scryne only supplies the full-context patch and the switches.
