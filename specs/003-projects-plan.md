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
- [x] Failing tests first: roots `/w` and `/w/a` list `/w/a` once; expanding it under one root leaves the other collapsed; dropping one root keeps the other's watches and Git state.
- [x] `model.rs`: a listing cache keyed by directory, with a count of places, and rows per place; a place is one root, a folder or a file. Selection is a row.
- [x] `watch.rs`, `git.rs`: counted watches and repository tracking.
- [x] R1.5: walk up from each root to the nearest valid `.git` (a `HEAD`, or a `gitdir:` file) and track that repository.
- [x] A file root lists nothing and opens on click.
- [x] The Explorer shows its folders through this, still without nesting.

### Acceptance criteria
- Unit tests above pass; the inotify watch count equals the distinct directories listed plus one Git directory per tracked repository.
- The trial's `tree.*` and `folders.*` checks pass unchanged.

### Out of scope
- Projects, and nesting in the Explorer's folder list.

### Risks / blockers
- Rename and re-list keep selection by path today (`relist`); with rows per place, a renamed directory must keep the selected place.

### Evidence
- Red: the new model tests failed to compile against the old one-node-per-path model (54 errors); green after the rewrite.
- Tests: `model.rs` `a_directory_in_two_places_is_listed_once_and_expands_per_place`, `a_listing_keeps_expansion_and_drops_deleted_directories`, `a_file_root_lists_nothing`, `places_match_by_owner_and_path`; `git.rs` `an_item_inside_a_repository_finds_it`, `a_repository_stays_tracked_while_any_place_wants_it`.
- Watches and repositories are reconciled against the set the places need (`DirWatcher::sync`, `GitState::sync`), so each is held once whatever the number of places.
- `cargo build` ok; `cargo test --lib` 122 passed; `cargo clippy` 7 warnings, the same 7 as before the phase, none in changed files.
- Trial (two runs, identical outcomes): 85 passed, 3 failed (the expected `term.resize-redraw-*` pair and `restore.restart-dirty-doc`), 88 total. Every `tree.*` and `folders.*` check passes; new `tree.watch-count`: 2 watches = 1 listed directory + 1 Git directory.

## Phase 02 - Projects in `workspace.json`

Goal: the project model and its persistence replace the folder list (R1.1–R1.2, R1.6–R1.9).

### Tasks
- [x] Failing tests first: order, add and remove items (duplicates add nothing), rename refuses empty, removal with no item and no session, version 1 read as one project, the config seed likewise, the closed-folder list kept, `scryne FOLDER` found or added.
- [x] `src/workspace/projects.rs`: projects with an internal id, a global entity; `workspace.json` version 2. Delete `folders.rs` except `display_path` and `folder_of`, now fed by every project's items.
- [x] `ShellSpec` gets `project` (the id, serde default), so a session's project rides in the layout; a restored session with none or a gone one follows R1.7 and R1.8.
- [x] A session counts until `Sessions` forgets it (R1.2); the model observes `Sessions`.
- [x] Remove Open folder…, Close folder, Open recent and the close-folder prompt from the panel, the palette and `actions.rs`.

### Acceptance criteria
- Unit tests above pass; spec acceptance 1 and 5 (the `scryne FOLDER` cases) pass as trial checks.

### Out of scope
- The panel's project rows and menus.

### Risks / blockers
- Between this phase and the next, the Explorer shows every project's items flat; acceptable mid-spec only.

### Evidence
- Red: the project tests failed to compile before `projects.rs` existed; a mutation check (item-first order and the session test in prune broken) failed 2 of them, green once restored. The trial's first run caught a migrated file left at version 1; `ProjectsFile::is_current` (red, then green) and a save at open fixed it.
- Tests: `projects.rs` (9), including `a_folder_list_is_read_as_one_project`, `a_project_with_no_item_and_no_session_is_removed`, `a_first_run_makes_one_project_of_the_seed`; `layout.rs` round-trips a session's `project`.
- R1.9 reads "as an item or inside one" as a priority: the first project holding the path as an item, else the first holding it inside an item (acceptance 5's B before A).
- `cargo build` ok; `cargo test --lib` 123 passed; `cargo clippy` the same 7 warnings as before the spec, none in changed files.
- Trial (two runs, identical outcomes): 84 passed, 3 failed (the expected three), 87 total. `folders.*` (4 checks) removed with the folder list; new `projects.migrate`, `projects.relaunch`, `projects.cli-path` pass.

## Phase 03 - The Projects panel

Goal: project rows with their sessions and item trees, and their menus (R2.1–R2.7, R2.9).

### Tasks
- [x] Rename `src/panels/explorer/` to `src/panels/projects/`, key `explorer` kept.
- [x] Rows: project header, its sessions (agents first, exited marker), then its item trees; header PROJECTS with New project…, Collapse All, Refresh; the empty state.
- [x] A session row focuses its tab or reattaches it (`reattach_session`).
- [x] Project menu: New session…, New terminal, Add folder…, Add file…, inline Rename, Remove project (enabled only with no running session; closes exited sessions' tabs). Item menu: Remove from project.
- [x] R2.9: reveal in the focused session's project, else the first holding the path, under the deepest item.
- [x] Trial checks for each; update `dev_explorer` and the `tree.*` row counts for project rows.

### Acceptance criteria
- Spec acceptance 4, 6 and 7 pass as trial checks; the tunnel case in acceptance 2 shows an exited row until its tab closes.

### Out of scope
- The New project dialog (phase 04 wires the header button to it).

### Evidence
- Red: `rows_under_a_project_start_one_level_in` (model) and `taking_the_last_item_keeps_a_project_with_a_session` (projects) failed to compile before `Row::Project`/`Row::Session`, `RowKey` and `Projects::take_item`; green after.
- The panel is `ProjectsPanel` in `src/panels/projects/`; key `explorer` and panel name `scryne.explorer` kept. Selection is a `RowKey` (project, session or node). The header's New project… dispatches `NewProject`, handled in phase 04.
- `cargo build` ok; `cargo test --lib` 125 passed; `cargo clippy` the same 7 warnings. `cargo run --features trial --example dev_explorer` passes with the project row.
- Trial (two runs, identical outcomes): 90 passed, 3 failed (the expected three), 93 total. New and passing: `projects.shared-tree` (acceptance 4: 3 rows per changed file, `M` status, 15 watches = 13 directories + 2 Git directories), `projects.session-rows` (agents first, click focuses or reattaches, exited row until its tab closes, the tunnel case), `projects.remove` (acceptance 6), `projects.file-item` (acceptance 7), `projects.rename`, `projects.reveal` (R2.9). `tree.startup` and `tree.keyboard` now count the project and session rows.
- After the trial started, one no-op line in `start_rename` was removed; build, tests and clippy above are on the final source.

## Phase 04 - Sessions join projects; New project

Goal: new sessions join the right project, and New project… makes one (R3, R4, R2.8).

### Tasks
- [x] Failing tests first: R4.1's table and R4.2's directory as one pure function in `new_session.rs`, replacing `default_dir`'s order.
- [x] The picker names the project; `identity::tooltip` adds it after the profile and directory.
- [x] The New project dialog: name, Add folders or files… (native picker), the chosen items, profiles with None; Create's enable rule; Escape and Cancel.
- [x] Palette: New project… and Add folder… (to R4.1's project).
- [x] `scripts/mac-check.sh`: the dialog's native picker by hand.

### Acceptance criteria
- Spec acceptance 2 and 3 pass as trial checks; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in both runs.

### Risks / blockers
- The native picker cannot run headless, so the trial fills the dialog's model directly.

### Evidence
- Red: `the_project_and_directory_follow_the_panel_then_the_session_then_the_selection` (`new_session::target`, replacing `default_dir`), `the_tooltip_is_the_profile_the_directory_and_the_project`, and the palette's `commands_follow_the_panels` / `commands_are_found_by_name` failed first; green after.
- `cargo build` ok; `cargo test --lib` 125 passed; `cargo clippy` the same 7 warnings; the trial target builds with no warning.
- Two trial attempts failed on the new checks themselves: one dispatched New terminal inside an update of the panel, and `projects.new-project` held its own handle to the dialog and had no `workspace.json` to read. The check now asks the window whether a dialog is open and gives the projects a file of its own (`Projects::set_path`).
- Trial (two runs, identical): 92 passed, 3 failed of 95, the expected three. `projects.new-project` (acceptance 2): Escape makes nothing and closes; Create disabled empty and name-only, enabled with a profile; Create closes, selects `tunnels`, starts a terminal in the home directory, New terminal from its row adds a second; both in the layout and the project in `workspace.json`. `projects.session-project` (acceptance 3) and every phase 01–03 check pass.
- The trial header now reads "Expected failures (3 of 95)".
