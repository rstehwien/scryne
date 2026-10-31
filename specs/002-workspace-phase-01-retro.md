# Phase 01 Retrospective - Workspace folders

## What changed
- `workspace.json` in the state directory holds the open folders and up to 20 recent ones. The command-line folder comes first for one run.
- The Explorer has several roots: one top-level node per folder, with Close folder in its header and node menu, and Open folder… in its empty state.
- The picker can close a folder and reopen a recent one. `layout.json` is version 2 and names no folder.
- Open folders never nest (spec R3.8).

## Checklist updates
- completed: all eight Phase 01 tasks; review findings 1–10.
- blocked: none.

## Known issues
- The native picker is checked only on the owner's Mac (`mac-check.sh`).

## Risks discovered
- The Explorer finds nodes by path. Any later feature that shows one path twice (a worktree inside its repository, say) needs node ids instead.
- The folder row is now a row. Anything counting rows or using row indexes (trial checks, `dev_explorer`) had to shift by one.
- A Python patch run hit the session's temp-directory quota, filled by a cargo target dir. Scratch builds now go under `app/target/`.

## Recommended next step
- Commit Phase 01, then start Phase 02 (default layout and Toggle Explorer).

## Approval state
- draft pending user review
