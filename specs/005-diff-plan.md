# Plan 005-diff

## Phase 01 - Diff in context

Goal: the file panel's Diff shows changes inside the whole file, with fold rows and the Whole file and Side by side switches (spec R1–R3).

### Tasks
- [ ] Write a failing test first: `git::diff_file` on a fixture repository with a 500-line file and a one-line change returns one hunk covering all 500 lines; the same for a repository with no commits.
- [ ] `src/panels/file/git.rs`: ask Git for whole-file context on the HEAD and index diffs (R1.1).
- [ ] `src/panels/file.rs`: build `DiffState` with 3 context lines, 20 expansion lines and a 2-line minimum fold (R2), and keep the panel's Whole file and Side by side flags.
- [ ] The two switches in the Diff header beside the counts; Whole file calls `expand_unchanged` / `collapse_unchanged`, Side by side calls `set_mode` (R3.1, R3.4).
- [ ] On refresh, reapply both flags to the new `DiffState` (R3.3).
- [ ] Headless trial checks: fold rows on a one-line change, Whole file, Side by side, and both switches kept after a save.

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

### Notes
- gpui-component 0.8.1 `diff/state.rs` already folds runs (`context_lines`, `expand_fold`) and has `expand_unchanged` and `DiffMode::Split`; Scryne only supplies the full-context patch and the switches.
