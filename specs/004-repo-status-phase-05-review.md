# Phase 05 Review - Final review fixes

## Scope compliance
- Takes final review items I1-I5, C1-C3 and D2, and nothing else. C4 was settled afterwards by a spec edit; D1 and D3 stay in the final review's debt register.
- The spec is unchanged. New dependencies: none (`async-channel` was already one).

## Validation evidence
- `cargo build` with and without `trial`: no warnings. `cargo test --lib`: 176 passed.
- `cargo clippy --all-targets --features trial`: 14 warnings, none on this spec's lines. `cargo clippy --lib` without `trial`: none in the projects panel.
- `cargo clippy --all-targets` without `trial` fails, as it did before this phase: the examples import `scryne::headless`, which only exists with the feature.
- The trial: 109 passed and 3 failed (the expected three) of 112, the same in both runs.
- Not run: the by-hand checks in `scripts/linux-check.sh` and `mac-check.sh`.

## Items
| Item | Fix | Regression test |
|---|---|---|
| I1 exclude bypassed by listings | `sync_with` leaves every watched or found repository under an `exclude` entry out of the tracked set; `discover::excluded` is the one test, used by the walk too | `an_exclude_entry_covers_the_paths_under_it`; trial `repos.exclude` now also excludes `sandbox`, a repository directly in the project folder |
| I2 rows blank during a sweep | `Discovered` keeps a folder's last result while its next walk runs; a `walking` flag answers `is_walking` | `a_folder_searched_again_keeps_its_last_repositories_until_the_walk_arrives` |
| I3 statuses hold executor threads | each status runs on a `git-status` thread of its own and sends its result over a channel; a thread that cannot start sends its error | none: it changes where a status runs, not what it reads; every `repos.*` check passes |
| I4 change after first tracking missed | a repository's first stamp queues a status, as a changed one does | `changed_and_first_stamps_are_returned_together` |
| I5 ahead with no remote | with an ahead count and no remote, `ahead` is none whatever the upstream | `a_local_branch_as_upstream_with_no_remote_is_never_ahead` |
| C1 `slow` after `forget` | the queue marks a running repository it forgets; its finish or overdue timer then leaves `slow` alone, unless it is asked for again | `a_status_finishing_after_forget_leaves_no_slow` |
| C2 repository tests disagree | `list_dir` uses `is_git_entry` for the listed directory itself, as it already did for its children | `is_repo` assertions added to `a_listing_names_the_repositories_directly_inside_it` |
| C3 misplaced doc comment | `repo_dirs` has its doc comment back, and `child_repos` has only its own | none needed |
| D2 trial-only state in the product | `drawn` and `drawn_row`, `GitState::runs`, `status_run` and `first_repos` exist only with the `trial` feature | the build and `cargo clippy --lib` without `trial`, clean |

## Must-fix issues
- None.

## Should-fix issues
- None.

## Optional improvements
- [ ] 1. A stale worktree `.git` file (its `gitdir:` target gone) is still a repository, as R1.2 defines one. So it is tracked and logs a `git status` error on every sweep. Not fixed: making it not a repository would change R1.2. If the logs bother you, quieten repeated errors instead.
- [ ] 2. Without `trial`, `render_badges` still builds a `DrawnRow` per row and drops it. This costs a few short strings per row per frame. Gating it would split `render_badges` in two.
- [ ] 3. I2 has no panel-level test. The trial cannot observe the walk's window, because its scheduler runs walks inline.

## Deviations
- The exclude filter applies at the next sync (a listing, a walk, a watcher change), which can come before the next sweep. Acceptance 7 asks for the next sweep at the latest.

## Approval recommendation
- approve: every item the phase took is fixed with a regression test, except I3 (structural) and C3 (a comment).

## User gate
- Review this artifact, the Phase 05 section of the plan, and the updated final review. Run the by-hand checks.
- If you approve: commit, and treat spec 004 as complete. Otherwise: `Use the human-gated-spec-driven-ai-development skill to final-review 004-repo-status-spec.md`
