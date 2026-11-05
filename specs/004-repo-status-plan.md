# Plan 004-repo-status

## Gaps
- `read_status` asks for `--porcelain=v1`, which has no branch or ahead count, and keeps one `Status` per file, so staged and unstaged cannot be told apart (`app/src/panels/projects/git.rs:226`).
- `GitState::refresh` starts a background task per request, with no cap and nothing stopping two at once for one repository (`git.rs:175`).
- `sync` watches the Git directory of every tracked repository (`app/src/panels/projects/mod.rs:708`); R2.5 needs only listed repositories watched.
- `Settings` has no `discovery` and denies unknown fields (`app/src/config.rs:29`).
- `repo-001` is the fixture's only Git repository (`app/src/fixture.rs:90`).

## Phase 01 - What a repository's status says

Goal: one status read per repository gives its file statuses and its row values: branch, ahead, counts and operation (row values table, R3.2, R3.5).

### Tasks
- [x] Failing tests first, against real repositories in a temp directory: staged plus unstaged on one file counts in both; an untracked directory counts as one; a dirty submodule counts as unstaged; ignored files never count; detached HEAD gives `detached @` and 7 characters; ahead of an upstream; `local` with a remote and no upstream; no remote, never ahead; each operation, with `CONFLICT` over the operation it happens in.
- [x] `git.rs`: `read_status` runs `--porcelain=v2 --branch -z`; the parser keeps today's per-file `Status` and adds a summary. `↑N local` comes from a count of commits on no remote, run only when there is a remote and no upstream. Operations come from the Git directory's state files.
- [x] The summary's dot (row values table): the strongest file status, else `danger` for an operation, else `info` when ahead, else none.

### Acceptance criteria
- The tests above pass; the existing `git.rs` tests and the trial's `files.*` and `projects.*` checks pass unchanged.

### Out of scope
- Showing any of this on a row.

### Risks / blockers
- A linked worktree keeps `HEAD`, `index` and its operation files in its own Git directory and the refs in the common one; one test covers a worktree.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: 12 new tests in `git::tests` failed against the v1 parser and pass now: `staged_and_unstaged_changes_to_one_file_count_in_both`, `an_untracked_directory_counts_as_one`, `a_dirty_submodule_counts_as_unstaged`, `ignored_files_never_count`, `a_detached_head_shows_seven_characters_of_the_commit`, `a_new_repository_shows_its_branch`, `commits_ahead_of_the_upstream`, `with_a_remote_and_no_upstream_commits_on_no_remote_are_local`, `with_no_remote_a_repository_is_never_ahead`, `a_conflict_shows_over_the_operation_it_happens_in` (merge, cherry-pick, revert, rebase), `an_operation_with_a_clean_tree_shows_the_danger_dot` (rebase, bisect), `a_linked_worktree_reads_its_own_operation_and_branch`.
- `cargo test --lib`: 148 passed. `cargo build`: no warnings. `cargo clippy --all-targets --features trial`: 14 warnings, all in files this phase did not touch.
- Trial: 99 of 102, identical across both runs; the three failures are the expected `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and `restore.restart-dirty-doc`. Every `files.*` and `projects.*` check passes.
- Deviation: `parses_porcelain_z` and `keeps_non_utf8_paths` keep their assertions but now feed v2 bytes, since the parser no longer reads v1.
- Deviation: an unmerged file counts in `~N` as well as raising `CONFLICT`; the row values table does not name unmerged files.
- `RepoSummary::dot`, `Operation::label` and `Dot::color` carry `expect(dead_code)` until phase 04 reads them.

## Phase 02 - Finding repositories

Goal: a bounded walk finds every repository under a project's folder, configured by `discovery` (R1.2–R1.5).

### Tasks
- [x] Failing tests first, on temp trees: depth 6 found and 7 not; symlinks, dot-directories, heavy names and `exclude` entries not entered; a repository not entered, and a project folder that is a repository not walked; a `gitdir:` file counts; the directory budget stops the walk and names the direct child whose subtree took the most directories.
- [x] `src/panels/projects/discover.rs`: a pure walk taking a folder and the settings, returning repositories and, when a budget ran out, that child. The 2 s budget is a deadline passed in, so tests can use a short one.
- [x] `config.rs`: `discovery` with `max_depth`, `exclude` (absolute or `~/`) and `dir_budget`, its defaults, and a test that an unknown key inside it is rejected.

### Acceptance criteria
- The tests above pass; `cargo test --lib` and `cargo clippy` pass.

### Out of scope
- Running the walk from the panel.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: 7 tests in `discover::tests` failed against a stub walk and pass now: `finds_repositories_six_levels_deep_and_not_seven`, `skips_symlinks_dot_directories_and_heavy_names`, `does_not_enter_excluded_paths`, `does_not_enter_a_repository`, `a_gitdir_file_counts_and_a_git_directory_without_head_does_not`, `the_directory_budget_names_the_heaviest_child`, `the_deadline_stops_the_walk`. The 2 `config::tests` (`discovery_has_defaults_and_rejects_unknown_keys`, `discovery_exclude_takes_absolute_or_home_paths`) were written with the settings and never observed red.
- `cargo test --lib`: 157 passed. `cargo clippy --all-targets --features trial`: 14 warnings, none in files this phase touched.
- The budget counts directories listed, repository roots included; the folder's own listing always runs. A walk that stops before any child is listed names the first child in path order.
- Deviation: `exclude` rejects an entry that is neither absolute nor `~`-rooted, with its line, rather than ignoring it.
- `discover` carries `expect(dead_code)` until phase 03 runs it.

## Phase 03 - Tracking and keeping status current

Goal: found repositories are tracked and their status kept current within the spec's times, without file watches (R1.1, R1.6, R2).

### Tasks
- [x] Failing tests first: the status queue runs at most `min(8, cores)` at once and one per repository, re-running a repository asked for while it ran; `slow` is set at 10 s and cleared only by a status finishing under 10 s; removing a folder drops only the repositories it alone found; each R2.2 command (stage, commit, checkout, stash, fetch, merge, rebase) changes a polled file.
- [x] `git.rs`: the queue and `slow`; the tracked set is the walk's results plus today's listed and enclosing repositories; only listed and enclosing ones have their Git directories watched.
- [x] A metadata poll every 2 s over the tracked repositories that are not watched: the modification times of `HEAD`, `index`, `FETCH_HEAD`, `ORIG_HEAD`, `MERGE_HEAD`, `logs/HEAD` and `refs/stash`, and the operation files; a change queues a status (R2.2).
- [x] `mod.rs`: full sweeps (walk plus every status) at startup, on a folder joining, every 60 s focused and 5 min unfocused, and on regaining focus when the last is over 60 s old, using `observe_window_activation` as the terminal panel does. The walk runs off the UI thread; Reload settings applies at the next sweep.
- [x] Fixture: a clean repository, a dirty one three levels down, and a clone of a bare repository with its upstream set. Update the `tree.*` and `projects.*` counts it moves.
- [x] Trial checks reading the panel's summary for a path: acceptance 3, 4 and 5 (5 within one forced sweep), and `exclude` after Reload settings.

### Acceptance criteria
- The tests and trial checks above pass; the watch count is unchanged when the deep repository is found.

### Out of scope
- Rendering; the budget notice line.

### Risks / blockers
- A Git command that changes none of the polled files shows only at the next sweep, missing R2.2's 5 s.

### Implementation evidence
- Status: implemented, awaiting the owner's review.
- Red/green: `the_queue_runs_a_few_at_once_and_one_per_repository`, `slow_shows_from_ten_seconds_until_a_status_finishes_in_under_ten`, `a_repository_found_only_by_the_search_is_tracked_but_not_watched` and `each_command_that_changes_a_status_changes_a_polled_file` were written first and failed to compile against the old `GitState`; they pass now. `removing_a_folder_drops_only_the_repositories_it_alone_found` was written with `Discovered` and never observed red.
- `cargo test --lib`: 162 passed. `cargo build`: no warnings. `cargo clippy --all-targets --features trial`: 14 warnings, none from this phase.
- Trial: 104 of 107, identical across both runs; the three failures are the expected `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and `restore.restart-dirty-doc`. New: `repos.found`, `repos.stage-commit` (add 144 ms, commit 2.1 s), `repos.ahead` (2.1 s each), `repos.sweep` (10 watches before and after the sweep finds a new repository), `repos.exclude`.
- Deviation: the poll covers every tracked repository, watched ones too, since a watch sees only `index` and `HEAD`.
- Deviation: `config` is polled as well, so unsetting an upstream shows within 5 s.
- Deviation: a folder joining is searched on its own, as R1.6 says, rather than starting a full sweep; at startup the folders' first searches, and the statuses read as repositories are tracked, are the sweep.
- `repos.*` waits advance the headless clock by the real time that passes; `Trial::wait_until` lets it fall about three times behind, which put the 2 s poll past 5 s.
- `RepoSummary`, `Ahead`, `Dot` and `Operation` are re-exported from the panel, with `repo_summary`, `is_repo_slow`, `tracked_repos`, `sweep` and `is_git_busy`. `Discovered::stopped_in` carries `expect(dead_code)` until phase 04's notice line reads it.

## Phase 04 - The row

Goal: repository rows, collapsed folders and the budget notice show it all, and 200 repositories load without stalls (R1.4, R3, acceptance 2, 6 and 8).

### Tasks
- [ ] Repository rows show branch, `↑`, counts, operation, `slow` and dot in the table's order and colours, collapsed or expanded; nothing for a repository with nothing to show.
- [ ] Narrowing: branch shortens, then counts go, then the name shortens. Hovering the counts shows them in words with the upstream's name.
- [ ] A collapsed plain directory shows the strongest dot of the tracked repositories below it.
- [ ] The budget notice line under a project folder's row.
- [ ] Trial checks: acceptance 2 and 6; the 200-repository folder found and filled within 2 s warm, while the check scrolls and moves the selection and measures frame gaps.
- [ ] `scripts/mac-check.sh` and `linux-check.sh`: the row's look, narrowing and hover by hand.

### Acceptance criteria
- Every spec acceptance item passes; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in both runs.

### Risks / blockers
- Making 200 repositories in the trial takes several seconds; build them once per run, before the timed part.

### Notes
- Spec 007's Changed only toggle reads this phase's tracked set and summaries; keep them reachable from the panel.
