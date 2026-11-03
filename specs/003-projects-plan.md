# Plan 003-projects

## Gaps
- The tree keeps one node per path, with expansion on the node (`app/src/panels/explorer/model.rs:117`), so a directory cannot show in two places yet.
- `DirWatcher::unwatch` and `GitState::forget` drop a watch or repository outright, with no count of places using it (`watch.rs:49`, `git.rs:105`).
- `FolderList::parse` rejects any version but 1 (`app/src/workspace/folders.rs:31`), so R1.7 needs an explicit read of the old format.
- `default_dir` puts the Explorer's selection before the focused session, focused or not (`app/src/workspace/new_session.rs:393`).
- Saved layouts hold the panel under key `explorer` (`app/src/panels/mod.rs:28`); the Projects panel keeps that key.

## Phase 01 - One listing per directory

Goal: a directory shown in several places is listed, watched and checked by Git once, with expansion per place (R1.3–R1.5).

### Tasks
- [ ] Failing tests first: roots `/w` and `/w/a` list `/w/a` once; expanding it under one root leaves the other collapsed; dropping one root keeps the other's watches and Git state.
- [ ] `model.rs`: a listing cache keyed by directory, with a count of places, and rows per place; a place is one root, a folder or a file. Selection is a row.
- [ ] `watch.rs`, `git.rs`: counted watches and repository tracking.
- [ ] R1.5: walk up from each root to the nearest valid `.git` (a `HEAD`, or a `gitdir:` file) and track that repository.
- [ ] A file root lists nothing and opens on click.
- [ ] The Explorer shows its folders through this, still without nesting.

### Acceptance criteria
- Unit tests above pass; the inotify watch count equals the distinct directories listed plus one Git directory per tracked repository.
- The trial's `tree.*` and `folders.*` checks pass unchanged.

### Out of scope
- Projects, and nesting in the Explorer's folder list.

### Risks / blockers
- Rename and re-list keep selection by path today (`relist`); with rows per place, a renamed directory must keep the selected place.

## Phase 02 - Projects in `workspace.json`

Goal: the project model and its persistence replace the folder list (R1.1–R1.2, R1.6–R1.9).

### Tasks
- [ ] Failing tests first: order, add and remove items (duplicates add nothing), rename refuses empty, removal with no item and no session, version 1 read as one project, the config seed likewise, the closed-folder list kept, `scryne FOLDER` found or added.
- [ ] `src/workspace/projects.rs`: projects with an internal id, a global entity; `workspace.json` version 2. Delete `folders.rs` except `display_path` and `folder_of`, now fed by every project's items.
- [ ] `ShellSpec` gets `project` (the id, serde default), so a session's project rides in the layout; a restored session with none or a gone one follows R1.7 and R1.8.
- [ ] A session counts until `Sessions` forgets it (R1.2); the model observes `Sessions`.
- [ ] Remove Open folder…, Close folder, Open recent and the close-folder prompt from the panel, the palette and `actions.rs`.

### Acceptance criteria
- Unit tests above pass; spec acceptance 1 and 5 (the `scryne FOLDER` cases) pass as trial checks.

### Out of scope
- The panel's project rows and menus.

### Risks / blockers
- Between this phase and the next, the Explorer shows every project's items flat; acceptable mid-spec only.

## Phase 03 - The Projects panel

Goal: project rows with their sessions and item trees, and their menus (R2.1–R2.7, R2.9).

### Tasks
- [ ] Rename `src/panels/explorer/` to `src/panels/projects/`, key `explorer` kept.
- [ ] Rows: project header, its sessions (agents first, exited marker), then its item trees; header PROJECTS with New project…, Collapse All, Refresh; the empty state.
- [ ] A session row focuses its tab or reattaches it (`reattach_session`).
- [ ] Project menu: New session…, New terminal, Add folder…, Add file…, inline Rename, Remove project (enabled only with no running session; closes exited sessions' tabs). Item menu: Remove from project.
- [ ] R2.9: reveal in the focused session's project, else the first holding the path, under the deepest item.
- [ ] Trial checks for each; update `dev_explorer` and the `tree.*` row counts for project rows.

### Acceptance criteria
- Spec acceptance 4, 6 and 7 pass as trial checks; the tunnel case in acceptance 2 shows an exited row until its tab closes.

### Out of scope
- The New project dialog (phase 04 wires the header button to it).

## Phase 04 - Sessions join projects; New project

Goal: new sessions join the right project, and New project… makes one (R3, R4, R2.8).

### Tasks
- [ ] Failing tests first: R4.1's table and R4.2's directory as one pure function in `new_session.rs`, replacing `default_dir`'s order.
- [ ] The picker names the project; `identity::tooltip` adds it after the profile and directory.
- [ ] The New project dialog: name, Add folders or files… (native picker), the chosen items, profiles with None; Create's enable rule; Escape and Cancel.
- [ ] Palette: New project… and Add folder… (to R4.1's project).
- [ ] `scripts/mac-check.sh`: the dialog's native picker by hand.

### Acceptance criteria
- Spec acceptance 2 and 3 pass as trial checks; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in both runs.

### Risks / blockers
- The native picker cannot run headless, so the trial fills the dialog's model directly.
