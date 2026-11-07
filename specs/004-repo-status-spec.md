# Spec 004-repo-status: status on repository rows

## Goal

Every Git repository under a project's folders shows on its Projects panel row whether it has anything to review, with its branch and counts, whether or not its row is expanded or even listed.

## Row values

| Element | Shows | Colour token |
|---|---|---|
| Status dot | the strongest status of the repository's files, as directory rows show it; with no changed files, an operation in progress, else commits ahead | that status's colour; `danger` for an operation; `info` for ahead |
| Branch | the branch name, or `detached @` and 7 characters of the commit | `muted_foreground` |
| `↑N` | commits ahead of the upstream | `info` |
| `↑N local` | with no upstream, commits on no remote | `info` |
| `+N` | files with staged changes | `success` |
| `~N` | files with unstaged changes: modified, deleted or type-changed, a dirty submodule, or a conflicted file | `warning` |
| `?N` | untracked entries; an untracked directory counts as one | `muted_foreground` |
| Operation | `CONFLICT`, `MERGING`, `REBASING`, `CHERRY-PICKING`, `REVERTING` or `BISECTING` | `danger` |

Order on the row: name, branch, `↑`, counts, operation, dot.

## Requirements

### R1 Finding repositories

1. Every Git repository found under a project's folder is tracked, whether or not its directory is expanded or listed. A repository holding a project's folder, or inside a listed directory, is tracked as well.
2. The search goes 6 levels deep, follows no symlinks, skips dot-directories and the heavy names below, and does not enter a repository: a directory holding a `.git` directory with `HEAD`, or a `.git` file starting `gitdir:`. A project's folder is always entered unless it is itself a repository.
3. Heavy names: `node_modules target build dist out vendor venv .venv __pycache__ .gradle .m2 .cache .idea bazel-out Pods DerivedData`.
4. The search stops after 20,000 directories or 2 s per project folder. A line under that folder's row then names the folder's direct child whose subtree took the most directories.
5. `settings.jsonc` has `"discovery": { "max_depth": 6, "exclude": [], "dir_budget": 20000 }`. `exclude` takes absolute or `~/` paths that the search never enters.
6. The search runs at startup, when a folder joins a project, and on every full sweep. Removing a folder or project stops tracking the repositories only it found.

### R2 Keeping status current

1. Status runs off the UI thread, at most `min(8, cores)` at once and one per repository. Rows fill in as each finishes; the panel stays responsive throughout.
2. A stage, commit, checkout, stash, fetch, merge or rebase in a tracked repository shows on its row within 5 s.
3. An edit in a listed directory shows within 1 s. A push, and an edit anywhere else, show within one full sweep.
4. A full sweep re-runs the search and every tracked repository's status. It runs at startup, every 60 s while the window is focused, every 5 min unfocused, and on regaining focus when the last one is over 60 s old.
5. A repository found only by the search gets no file watches.
6. A status is never stopped. One still running after 10 s puts `slow` on the row until a status finishes in under 10 s.
7. Statuses start in this order: repositories whose row, or a row inside them, is on screen, or that hold a session's directory; then those with a listed directory; then the rest. Within each, the most recently active goes first: the latest change to its `HEAD`, `index` or `logs/HEAD`.

### R3 The row

1. Every repository row shows the values above, collapsed or expanded. A row with nothing to show shows nothing: no dot, branch or counts.
2. A repository has something to show when it has a change, an untracked entry, an operation in progress, or commits ahead. A repository with no remote never counts as ahead.
3. When the row is too narrow, the branch shortens first, then the counts go, and the name shortens last.
4. Hovering the counts shows them in words, for example "1 staged, 3 unstaged, 1 untracked, 2 ahead of origin/main".
5. Ignored files never count.
6. A collapsed directory that is not a repository shows the dot of the strongest repository below it, and no counts.

## Acceptance

- The fixture holds, besides `repo-001`, a clean repository and a dirty one three levels down under collapsed directories, and a clone of a bare repository.
- With a project holding the fixture root and nothing expanded, `repo-001`'s row shows `main`, `~2 ?1` and the warning dot; the deep repository's top collapsed ancestor shows its dot; the clean repository's row shows nothing.
- `git add README.md` in `repo-001` changes its row to `+1 ~1 ?1` within 5 s. A commit in `repo-001`, which has no remote, shows no `↑`.
- A commit in the clone shows `↑1` and the info dot within 5 s; with its upstream unset, `↑1 local`.
- A file written into the deep repository by a shell shows on its row within one full sweep, and the number of file watches does not grow when the repository is found.
- A merge conflict shows `CONFLICT` in the danger colour.
- An `exclude` entry, after Reload settings, keeps its repository off every row from the next sweep.
- In a folder of 200 Git repositories made by the trial, every one is found and its row filled. A full sweep starts the repositories with rows on screen first, and of the rest the most recently active first. The panel scrolls and moves its selection without stalls while they load.
