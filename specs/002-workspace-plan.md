# Plan 002-workspace

## Gaps
- The Explorer has one root and is keyed `explorer:<root>` (`prototypes/gpui-trial/src/panels/explorer/mod.rs`). Phase 01 turns it into a multi-root tree.
- `on_toggle_explorer` always toggles the left dock (`src/workspace/mod.rs`).

## Phase 01 - Workspace folders

Goal: the owner opens, closes and reopens folders, and the list persists (spec R3, R4.1).

### Tasks
- [x] Write a failing test first: the `workspace.json` model, the recent cap, the seed, and the command-line folder placed first.
- [x] `src/workspace/folders.rs`: the model, plus load and save in the state directory.
- [x] The Explorer has several roots and is keyed `explorer`, with one top-level node per folder. Closing a folder drops its watchers.
- [x] Open folder… with the native picker, plus the empty-state button.
- [x] Close folder from the header, the node menu and the picker, with the two-choice prompt.
- [x] Open recent.
- [x] `LayoutFile` version 2 with no root.
- [x] `scripts/mac-check.sh` asks for Open folder… with the native picker and several folders.

### Acceptance criteria
- Trial checks cover opening two folders and closing one while its terminal keeps running, and Open recent.

### Risks / blockers
- gpui-kit's native picker cannot run headless, so the trial calls the model directly.

### Notes
- Open folders never nest (spec R3.8). The Explorer looks nodes up by path, so nesting broke it. A loaded or seeded list keeps the earlier of two nested folders; only the command-line folder can hide a saved one, for that run.
- The command-line folder is hidden from Open recent while open but stays in the saved list.
- `start_dir` skips open folders that no longer exist; the default layout opens the README only from an open folder.
- The Explorer's folder row is now a row: `tree.startup` expects 203 rows and `tree.keyboard` presses Down three times. `dev_explorer` shifts its row clicks by one.
- Evidence: `cargo build` clean; `cargo test --lib` 99 passed; `cargo clippy` adds no warnings in changed files; `dev_explorer` ok; the trial 70 passed, 3 failed (the expected three), 0 blocked of 73, the same in both runs; the four `folders.*` checks pass.

## Phase 02 - Default layout and Toggle Explorer

Goal: the default layout from spec R4.2, with a Toggle Explorer that follows the Explorer.

### Tasks
- [x] First, the trial builds its own `agent`, `tunnel` and `logs` panels instead of finding them in the default layout (spec 001 R1.3), and the trial counts stay the same.
- [x] The Inbox placeholder panel, registered for layout restore.
- [x] `build_default_layout`: a 340 px left dock with the Inbox above the Explorer, a `default_profile` session in the center, and a bottom Utilities area.
- [x] Toggle Explorer finds the area that holds the Explorer; area names are positional.

### Acceptance criteria
- A trial check moves the Explorer to the right dock, toggles it, restarts, and resets the layout.

### Notes
- `fixture::layout` lays out the trial's and `dev_shell`'s `agent`, `shell`, `tunnel` and `logs` terminals in place of the default layout; the checks and their counts are unchanged.
- The bottom Utilities area is an empty tab group, collapsed.
- Toggle Explorer collapses the Explorer's area only when the Explorer is on screen (selected, its dock open, no other group zoomed); otherwise it reveals and focuses it. A closed Explorer opens again on the left. The status bar's Explorer button follows it.
- `launch::default_spec` holds R2.2's rule (`default_profile`, else the first Terminal profile, else `$SHELL`). Reset layout reuses the default session while its profile and directory are unchanged.
- Evidence: `cargo build` clean; `cargo test --lib` 100 passed; `dev_shell` and `dev_explorer` ok; the trial 72 passed, 3 failed (the expected three), 0 blocked of 75, the same in both runs.

## Phase 03 - Icons and labels

Goal: every session shows an icon and a label, and the owner can rename it (spec R1).

### Tasks
- [x] Bundle the Lucide SVGs and their licence under `assets/icons/agents/`.
- [x] Icon resolution, including an SVG path, and the color tint.
- [x] The label chain and duplicate-label suffixes, unit tested first.
- [x] Tabs draw the icon and the label; the tooltip.
- [x] The Rename dialog from double-click, F2 and the tab menu, persisted.

### Acceptance criteria
- A trial check renames a tab, simulates a restart, and the name is still there.

### Notes
- `sessions::identity` holds the icon, tint, label, tooltip and suffix rules as pure functions. The session's own icon is a new persisted `ShellSpec::icon`; nothing sets it yet.
- The typed name is `ShellSpec::title`, already persisted. The no-profile fallback session now has an empty title, so its label is the program's title or the shell's name rather than "shell".
- A shell's prompt usually sets its OSC title, so an unnamed shell's tab reads `user@host: cwd`, as R1.5 orders.
- An SVG file icon is read when its source changes, not on every frame. The repository for suffixes is found once, when the session starts.
- F2 is bound in the terminal's key context, so a TUI no longer receives F2.
- Renaming notifies the session registry; the workspace observes it and saves the layout.
- Evidence: `cargo build` clean; `cargo test --lib` 106 passed; `dev_shell` and `dev_explorer` ok; the trial 75 passed, 3 failed (the expected three), 0 blocked of 78, the same in both runs; `sessions.rename`, `sessions.rename-restart` and `sessions.rename-saved` pass.

## Phase 04 - Starting sessions

Goal: New session, New terminal and Edit profiles (spec R2).

### Tasks
- [x] Unit test the default-directory rule first.
- [x] The New session picker: profiles in file order, Edit profiles…, then the directory step.
- [x] New terminal through `default_profile`, with the built-in fallback.
- [x] Saving `settings.jsonc` from a Scryne panel reloads the config.
- [x] `area` placement and the last-focused agent group.

### Acceptance criteria
- Trial checks cover the picker in file order and the empty-profiles case.

### Notes
- `workspace::new_session` holds the default-directory and placement rules. A selected file counts as its folder; directories that no longer exist are skipped.
- The New session picker is the Ctrl+K picker in two more modes. Choosing a profile switches to the directory step in the same dialog.
- New terminal starts in the New session default directory. Its sessions no longer get "shell N" names; the automatic label applies.
- An agent placed in the center, with or without `area`, joins the last focused agent's center group while it exists.
- Edit profiles… writes the starter file without probing the PATH when `settings.jsonc` is missing. The document for the settings file reloads the settings on every save.
- Evidence: `cargo build` clean; `cargo test --lib` 108 passed; `dev_shell` and `dev_explorer` ok; the trial 80 passed, 3 failed (the expected three), 0 blocked of 83, the same in both runs; the five `sessions.*` checks for New session pass.

## Phase 05 - Quit and resume

Goal: quitting lists agents, and relaunching resumes them (spec R5).

### Tasks
- [x] Unit test the restore decision first: `resume`, `ask`, `shell`, `resume_latest`, an unknown `{agent_session}`, and no fallback.
- [x] Persist the last-focused counter.
- [x] The quit prompt lists agent sessions.
- [x] On relaunch, type the resume line, falling back by shell.
- [x] The banner with Resume or Restart.

### Acceptance criteria
- A trial check quits with fake agent profiles, restarts, and verifies the typed resume lines and the banners.

### Notes
- Fake agents are `echo` commands in `bash --norc`, so no real agent is launched.
- `sessions::restore` holds the decision and the scan for the latest session per cwd and profile. The workspace notes the whole layout before restoring it.
- A line that starts the agent afresh from `command` (Restart, or Resume with nothing to resume) gets a new `{agent_session}`, so Claude's `--session-id` is not reused.
- An agent profile without `resume` always gets the Restart banner, whatever its `restore`.
- An agent run as `program` restarts on its own, with no line typed and no banner.
- The focus counter is taken in the workspace's render when a terminal newly holds focus; focus Scryne gives on its own does not count. A gone cwd counts as the folder the session restores in.
- The quit prompt is a Kit dialog instead of the native one, with the tabs' label suffixes. Asking again replaces it.
- Evidence: `cargo build` clean; `cargo test --lib` 118 passed; `cargo clippy` adds no warnings in changed files; `dev_shell` and `dev_explorer` ok; the trial 84 passed, 3 failed (the expected three), 0 blocked of 87, the same in both runs; `sessions.quit-prompt` and the three `restore.resume-*` checks pass.
