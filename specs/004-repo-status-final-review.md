# Final Review - 004 repo status

## Executive summary
- Phases 01 to 04 are implemented: repositories are found by a bounded search and from listings, their status is read off the UI thread in R2.7's order, and rows show branch, counts, operation and dot, collapsed or expanded.
- Two reviews: the implementer's, and an independent one given only the spec, the plan and the diff. Every finding below was checked against the code.
- Phase 05 fixed I1-I5, C1-C3 and D2 (Resolution, below). The review found five important findings, none critical. One breaks acceptance 7 in a case the owner is likely to hit: excluding a repository that sits directly in a project folder.
- `cargo build` clean. `cargo test --lib` 172 passed. `cargo clippy --all-targets --features trial` gives 14 warnings, none on lines this spec wrote: the 4 in `fixture.rs` are on lines from before it. The trial passes 109 of 112, identical across both runs; the 3 failures are the expected ones.
- Not run: the by-hand checks in `scripts/linux-check.sh` and `mac-check.sh`, which cover stalls (acceptance 8), the tooltip (R3.4) and how the row looks.

## Spec compliance
| Requirement | Verdict | Evidence |
|---|---|---|
| R1.1 | met | root repositories, `child_repos` and the search (`mod.rs` `sync_with`); trial `repos.found`, `repos.nested` |
| R1.2, R1.3 | met | `discover.rs` walk and `HEAVY`; `discover::tests` |
| R1.4 | met, thinly tested | budget and deadline in `discover.rs`; the notice row; `repos.budget` (phase review item 5) |
| R1.5 | met after phase 05 | settings parsing tested; I1 fixed; `repos.exclude` |
| R1.6 | met after phase 05 | `Discovered::retain`; I2 fixed |
| R2.1 | met after phase 05 | `StatusQueue` tests; I3 fixed, each status on its own thread |
| R2.2 | met after phase 05 | 2 s poll; `each_command_that_changes_a_status_changes_a_polled_file`, `repos.stage-commit`, `repos.ahead`; I4 fixed |
| R2.3 | met in code | `apply_changes` queues the containing repository |
| R2.4 | met, untested | `tick_loop`, `observe_window_activation` (`mod.rs:270`); no test of the 60 s, 5 min or focus timings |
| R2.5 | met | `git_dirs()` holds watched repositories only; `repos.sweep`, `repos.nested` |
| R2.6 | met | `StatusQueue` `overdue`/`finish` test; drawing `slow` checked by hand only |
| R2.7 | met | `rank`, `statuses_start_on_screen_then_listed_then_most_recently_active`, `repos.many` |
| R3.1, R3.2 | met after phase 05 | `badges`; I5 fixed |
| R3.3, R3.4 | met | `row::tests`; the tooltip by hand only |
| R3.5 | met | `ignored_files_never_count` |
| R3.6 | met | `below`; `a_directory_shows_the_strongest_repository_below_it` |
| Row values table | met | colours in `git.rs`; order in `render_badges` |
| Acceptance 1-6, 8 | met | trial `repos.*`; acceptance 8's stalls by hand, not yet run |
| Acceptance 7 | met after phase 05 | `repos.exclude`, now with `sandbox` |

## Architecture assessment
- Separation is sound. `discover.rs` is a pure walk. `git.rs` holds reading, parsing, the queue and the tracked set. `row.rs` is a pure fit. `mod.rs` wires them to the panel. Each piece is unit-tested without GPUI.
- `GitState` is now the largest unit (queue, stamps, focus, `below`, slow, runs). It holds together, but most of the costs that grow with repository count live there (debt below).
- Three tests for "is this a repository" disagree (cleanup 2). This duplication already produces wrong behaviour.
- Trial-only state ships in the product build (debt 2).

## Critical issues
- None.

## Important improvements
- [x] I1. Fixed in phase 05 (see the I1 row in `004-repo-status-phase-05-review.md`). Was: `exclude` does not hold for a repository directly inside a listed directory. `sync_with` adds `model.child_repos()` without the exclude filter, and a project folder's root is always listed. Example: a project holding `~/src` with `"exclude": ["~/src/huge"]`, where `huge` is a repository: it stays tracked and its row shows a branch and counts. `repos.exclude` misses this because it excludes `work/`, which is not a repository. Fix: drop every found path under an exclude entry in `sync_with`, and add a trial case that excludes `sandbox`.
- [x] I2. Fixed in phase 05 (I2 row). Was: During every sweep, repositories stop being tracked while their folder is searched again. `Discovered::start` clears the folder's `found`, and `repos()` skips folders with no result. Any `sync` during the walk (up to 2 s) drops every repository only that folder found: another folder's walk finishing, a listing, or a watcher re-list. Dropping clears their statuses, so their rows and the dots above them blank until statuses run again. With two project folders this happens every 60 s. The trial checks only end states. Fix: keep the last `found` until the new one arrives, with a separate walking flag.
- [x] I3. Fixed in phase 05 (I3 row). Was: Statuses can take every background thread on Linux. gpui-pre-linux sizes its pool at `max(cores, 2)`, and the queue runs `min(8, cores)` statuses, each blocking in `Command::output()`. Example: on a 4-core machine, four statuses over 10 s (which R2.6 allows for) leave listings, walks and polls waiting. A directory expand shows Loading, and R2.3's 1 s is missed. Fix: run `read_status` on its own threads, or cap the queue below the pool size.
- [x] I4. Fixed in phase 05 (I4 row). Was: A change soon after a repository is first tracked can be missed until the next sweep. `take_stamps` only records a repository's first stamp, and repositories tracked from a listing or a root are not stamped when tracked. Example: expanding a directory tracks a nested repository, its status reads, and `git add` runs there within the next 2 s. The first poll only records the stamp, so the row stays stale for up to 60 s (5 min unfocused). This is also the cause of phase review item 7. Fix: stamp every newly tracked repository in `sync`, before its status is queued.
- [x] I5. Fixed in phase 05 (I5 row). Was: A repository with no remote can show ahead (R3.2). `branch.ab` is believed whenever an upstream is set. Example: in `repo-001`, `git checkout -b x --track main`, then a commit; the row shows `↑1` and the info dot. Fix: with no remote, `ahead` is none whatever the upstream.

## Cleanup opportunities
- [x] C1. Fixed in phase 05 (C1 row). Was: `StatusQueue::finish` and `overdue` add a repository to `slow` after `forget` has dropped it, when its status was still running. The entry is never removed, so the repository shows `slow` as soon as it is tracked again. Fix: `finish` and `overdue` skip repositories no longer tracked.
- [x] C2. Fixed in phase 05 (C2 row): listings use `is_git_entry`. A stale `gitdir:` target still counts as a repository, as R1.2 says (that review's optional item 1). Was: `list_dir` treats any `.git` entry as a repository (`model.rs:62`). `is_git_entry` applies the spec's test, and `git_dir` also needs a `gitdir:` target to exist. Results: a `.git` with no `HEAD` inside a repository is tracked and shows the outer repository's values. A stale worktree `.git` file is tracked and logs a `git status` error every sweep. Fix: use `is_git_entry` everywhere, and a stale `gitdir:` target counts as no repository.
- [x] C3. Fixed in phase 05 (C3 row). Was: `model.rs:336`: `repo_dirs`'s doc comment now sits above `child_repos`, so `repo_dirs` has none. The finding 3 fix introduced this.
- [x] C4. Resolved by the owner on 2026-11-06: the spec's `~N` row now names a conflicted file, matching the code; `conflict_then` (behind `a_conflict_shows_over_the_operation_it_happens_in`) now asserts it. Was: A conflicted file counts in `~N` as well as raising `CONFLICT` (a phase 01 deviation). The row values table doesn't say so. Owner's call: add it to the table, or stop counting conflicted files there.

## Technical debt register
- [-] D1. Deferred, owner: the next spec that changes the row's layout. Was: `available` in `mod.rs` rebuilds the row's width from hard-coded insets. A change to the row's styling silently skews the fit, and no test ties the two together. Owner: the next spec that changes the row's layout.
- [x] D2. Fixed in phase 05 (D2 row); building `DrawnRow` itself is not gated (that review's optional item 2). Was: Trial-only state ships in the product: `drawn` (a map rebuilt every frame, with a path cloned per row), `GitState::runs`, `status_run` and `first_repos`. Owner: the improvement phase, behind `cfg(feature = "trial")`.
- [-] D3. Deferred, owner: before the owner opens a project of a few thousand repositories. Was: Costs that grow with repository count, all on the UI thread during a fill:
  - `rebuild_below` recomputes every repository's ancestors on each dot change;
  - `StatusQueue::request` scans `waiting`, so `request_all` is quadratic;
  - `start` scans `waiting` once per status started.

  Fine at 200 repositories. Owner: before the owner opens a project of a few thousand.

## Go / no-go recommendation
- go, after phase 05. Before it this was no-go, because of I1 to I3: acceptance 7 failed for the owner's likely layout, rows blanked every sweep, and the panel could stall on a 4-core machine. The by-hand checks are still to run.

## Resolution
- Phase 05 of `004-repo-status-plan.md` took I1-I5, C1-C3 and D2; its review is `004-repo-status-phase-05-review.md`, with one row per item giving the fix and its regression test.
- Marked above: I1-I5, C1-C3 and D2 fixed; D1 and D3 deferred with owners; C4 resolved by a spec edit at the owner's request.
- After phase 05: `cargo test --lib` 176 passed; clippy 14 warnings, none on this spec's lines; the trial 109 of 112 in both runs.
- Commits: none yet. Phase 05 is uncommitted in the working tree on `phase-0`, with phase 04 and the finding 3 fix.

## User gate
- Review this artifact and `004-repo-status-phase-05-review.md`, and run the by-hand checks.
- If you approve: treat spec 004 as complete and commit.
- For another look after changes: `Use the human-gated-spec-driven-ai-development skill to final-review 004-repo-status-spec.md`
