# Phase 04 Review - The row

## Scope compliance
- Stays inside the phase: repository rows, narrowing and hover, collapsed-directory dots, the budget notice, the status order, and the trial and by-hand checks.
- The spec gained R2.7 (the status order), and acceptance 8 lost "within 2 s warm". The owner asked for both in chat on 2026-11-05, after the headless trial proved unable to time loading.
- New dependencies: none.
- Two reviews: the implementer's, and an independent one given the spec, the plan and the diff only. Each finding below was checked against the code.

## Validation evidence
- `cargo build` clean; `cargo test --lib` 170 passed; `cargo clippy --all-targets --features trial` 14 warnings, none in the changed files.
- The trial: 108 passed and 3 failed (the expected three) of 111, the same in both runs.
- After fixing 1, 2, 4 and 8: `cargo test --lib` 171 passed, clippy unchanged, the trial again 108 of 111 in both runs.
- After fixing 3: `cargo test --lib` 172 passed, clippy unchanged, the trial 109 of 112 in both runs (`repos.nested` added).
- Not run: the by-hand checks in `scripts/linux-check.sh` and `scripts/mac-check.sh`.

## Acceptance criteria review
| Spec acceptance | Evidence |
|---|---|
| 1 fixture | `repos.found` (phase 03) |
| 2 rows with nothing expanded | `repos.rows`, checking what each row drew; `repos.nested` for a repository inside one |
| 3 stage and commit | `repos.stage-commit` |
| 4 ahead and `local` | `repos.ahead` |
| 5 shell edit, no new watches | `repos.sweep` |
| 6 `CONFLICT` in danger | `repos.conflict`, checking the drawn label's colour |
| 7 `exclude` | `repos.exclude` |
| 8 200 repositories, order, no stalls | `repos.many` for found, filled and order; stalls by hand only, not yet run |
| R3.3 narrowing, R3.4 hover | `row::tests` for the fitting; the drawn row and the tooltip by hand only |

## Must-fix issues
- None.

## Should-fix issues
- [x] 1. Fixed: `take_stamps` returns every changed repository and `apply_stamps` queues them with one `request_many`; test `changed_stamps_are_returned_together_and_first_stamps_only_record`. Was: a poll that sees several repositories change starts the first eight in map order, not R2.7's. `git.rs:500` `apply_stamps` calls `self.request(repo, cx)`, which pumps the queue, once per repository. Example: `git fetch` across 200 repositories puts eight random off-screen ones ahead of those on screen. Fix: collect the changed repositories and call `request_many` once.
- [x] 2. Fixed: each directory's strongest repository below it is kept in `below`, rebuilt only when a repository's dot changes or a repository with one is untracked; status and repository lookups walk the path's ancestors instead of every repository; a row looks up its status once. Test `a_directory_shows_the_strongest_repository_below_it` now covers a repository going clean and one untracked. The queue's pick remains a scan of what waits, once per status started. Was: UI-thread work per frame grows with the number of tracked repositories:
  - `strongest_below` scans every repository for each collapsed directory row on screen;
  - `render_row` and `badges` each look up the same row's status, and each lookup scans every repository again;
  - while scrolling, `refocus` matches every row on screen against every tracked repository, on every frame.

  This is fine at 200 repositories. At the owner's whole `~/src`, with several hundred or more, it is where stalls would start. Fix: keep each directory's strongest repository below it, updated as status results arrive, and look up a row's status once.
- [x] 3. Fixed: a listing names the entries that are repositories themselves (not symlinks), and those are tracked as the search's are, without file watches; test `a_listing_names_the_repositories_directly_inside_it`, trial `repos.nested` (a repository renamed into the expanded sandbox draws `main` and `?1` collapsed, and the Git watches stay at 2). A `git init` inside an already-listed child shows only when its parent lists again. Was: a repository inside a listed directory is not tracked until its own directory is listed, so a collapsed submodule or nested repository row shows no branch or counts (R1.1, R3.1). Searches do not enter repositories, and `list_dir` (`model.rs:59`) notices only the listed directory's own `.git`. This comes from phase 02/03's tracking. Recommendation: have `list_dir` mark child directories that hold a `.git`, and track them as the search's are, without file watches.
- [x] 4. Fixed: each directory row records what it drew (`DrawnRow`: branch and whether shortened, counts shown, operation label and colour, dot colour), and both checks read it after revealing the row; the tautology is gone. Was: `repos.rows` and `repos.conflict` check `row_badges()`, not what `render_badges` draws: the fitting could drop the counts at the trial's width and both would still pass. `repos.conflict` also asserts the tautology `Operation::Conflict.label() == "CONFLICT"` (`trial/repos.rs:234`), and checks the dot's colour rather than the label's. Fix: drop the tautology, and record what each row last drew (its fit) for the trial to check.

## Optional improvements
- [ ] 5. Thin tests:
  - `badges()` has no unit test of its cases: a repository with only `slow`, a directory's own dot against the one below, and an expanded directory dropping the one below;
  - `repos.budget` checks that the named child exists, not that it is the heaviest;
  - `repos.many` checks only the first repository after those on screen.
- [ ] 6. The rows on screen are noted only when the panel draws, so with the panel hidden its last rows keep the first tier. Fix: clear them when the panel stops drawing.
- [ ] 7. Repositories tracked because they are listed, or hold a root, are not stamped when first tracked. They rank last in their tier until the next 2 s poll, although the plan says every newly tracked repository is stamped.
- [x] 8. Fixed: `stamp`'s comment is back on `stamp`. Was: `repo_stamp` sits between `stamp`'s doc comment and `stamp` (`git.rs:634`), so `repo_stamp` carries both comments and `stamp` has none.
- [!] 9. Once the counts go, the branch stays at its 28 px minimum even when the full branch would fit. Will not fix unless the owner prefers otherwise: as the row narrows, nothing on it grows again (`narrowing_never_widens_anything`).
- [!] 10. "The spec was edited inside the phase": the owner asked for that edit, so this is not a defect.

## Approval recommendation
- approve: 1, 2, 3, 4 and 8 are fixed at the owner's request; the optional 5, 6 and 7 stay open.

## User gate
- Review this artifact and the Phase 04 section of the plan, and run the by-hand checks.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to final-review 004-repo-status-spec.md`
