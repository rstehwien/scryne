# Plan 014-tui-prototype

Spec: [014-tui-prototype-spec.md](014-tui-prototype-spec.md).
Status: draft for human review; no phase started.

## Phase 01 - Sandbox, connection and navigator

Goal: `scry tui` connects to two sandbox workspaces and shows them in the Projects navigator.

### Tasks
- [ ] Add `scripts/tui-sandbox.sh` and `.ps1`: two daemons, fixture repository and
      projects, shell and fixture-agent profiles, isolated client directory, `--reset`.
- [ ] Add the `scry tui` subcommand with a Ratatui/Crossterm event loop that keeps
      connection work off the render path.
- [ ] Connect every Scry connection profile; show connecting, connected, refused
      and disconnected states, and reconnect.
- [ ] Projects navigator: workspaces, projects, Sessions/Changes/Files sections,
      Focus mode, global attention panel.
- [ ] Glyph table with `nerd`, `unicode` and `ascii` sets, overrides, first-start
      glyph check; adaptive summaries in the chosen set.
- [ ] About shows client and per-workspace daemon versions.

### Acceptance criteria
- The sandbox starts on Linux and macOS from one command; `--reset` restores it.
- Stopping one sandbox daemon marks its workspace stale without disturbing the other.
- Model tests cover summary counts, stale state and one-cell glyph widths.

### Out of scope
- Layout editing, terminals, documents.

### Risks / blockers
- State sync must stay responsive with two workspaces; measure the loop before Phase 02.

### Notes
- `scripts/smoke.sh:39` already isolates daemon and client directories this way.
- `app/crates/scry/src/native.rs:20` is the connection the TUI reuses.

## Phase 02 - Layout, commands and input

Goal: the layouts, routing, focus and command system work over live resources.

### Tasks
- [ ] Load the three named TOML layouts; route by type with remembered placement.
- [ ] Focus movement, group cycling, focus picker and visible command targets.
- [ ] Command registry driving palette, progressive Ctrl+K menus, context menus and
      shortcut help; target capture and revalidation.
- [ ] Mouse: tabs, splits, panel moves, context menus; keyboard equivalents for each drag.
- [ ] Compact collapse and restoration; terminal-too-small state.
- [ ] Persist layout, placement, open/closed tabs and disclosure in the client directory.

### Acceptance criteria
- Closing a view or switching layouts never ends or creates a session.
- Restart restores manual placement and explicitly closed tabs.
- Model tests cover routing, focus, target resolution and collapse/restore.

### Out of scope
- Terminal rendering, document rendering.

### Risks / blockers
- Key and mouse delivery vary by terminal; record what each tested terminal sends.

## Phase 03 - Live terminals and file actions

Goal: agent and shell sessions run in TUI panels, and file actions work.

### Tasks
- [ ] Terminal panel from screen rows: attach, input, take control, scrollback.
- [ ] Ctrl+K prefix with Ctrl+K Ctrl+K pass-through; Ctrl+] forwarded; bracketed paste.
- [ ] Resize only on deliberate resize or fit; passive padding and scrolling.
- [ ] One view per session per instance; a second instance observes.
- [ ] Copy path and relative path via local clipboard or OSC 52, with copy-dialog fallback.
- [ ] Open in default app and Show in file manager for local routes; disabled with
      the reason for remote routes.
- [ ] New shell here and New agent here through `terminal.create` by profile.

### Acceptance criteria
- The fixture agent's input and completion appear as attention and clear correctly.
- Focus changes and automatic collapse send no resize; tests cover the policy.
- Show in file manager selects the item on each observed platform.

### Out of scope
- Host open for remote workspaces; detected profiles.

### Risks / blockers
- Screen-row rendering cost at large sizes; measure with a busy session.

### Notes
- `app/crates/scry/src/terminal.rs:1` is standalone attach; reuse its input encoding, not its screen loop.

## Phase 04 - Documents and visual rendering

Goal: documents render with images and diagrams and follow file changes.

### Tasks
- [ ] Source, Preview and Diff over one document identity; Diff from Git reads.
- [ ] Evaluate Markdown, image and Mermaid candidates; integrate one end to end and
      record versions, licenses, supported output and limits for the others.
- [ ] Bounded, cancellable render jobs; fallbacks with reasons; clipping and scrolling.
- [ ] Following file refresh from file watch with the design's three timings.
- [ ] Temporary and Kept tabs.

### Acceptance criteria
- Fixture images and diagrams are viewable, not highlighted source.
- An agent rewriting a file refreshes Following file without stealing focus.
- Source offsets survive rendering; tests cover mapping and refresh timing.

### Out of scope
- Broad Mermaid compatibility, WYSIWYG, browser embedding.

### Risks / blockers
- A standalone viewer may not embed; a fallback renderer is required.

## Phase 05 - Editing and saving

Goal: edits made in Source or Preview save to the workspace safely.

### Tasks
- [ ] Shared buffer and undo; comments, replies and checkbox edits from Preview.
- [ ] Light save with the draft's starting revision; Editing draft notice on change.
- [ ] Review with base, local and server texts; keep draft, take server, copy draft.
- [ ] Unknown save outcomes stay pending and resolve after reconnect.
- [ ] Scripted dialogs: Save as, collisions, Trash, configuration reset, backup failure.
- [ ] Optional: hybrid active-line experiment, or record it as deferred.

### Acceptance criteria
- Source and Preview show the same edits and undo; stale targets never edit another block.
- A save against a changed file never overwrites it; the draft survives.
- Scripted dialogs write no destination or configuration file.

### Out of scope
- Merge computation, Save as identity migration, durable scratch recovery.

### Risks / blockers
- The light save replaces whole files; large-file behavior needs measuring.

### Notes
- `app/crates/scry/src/files.rs:12` already drives the light save and pending store.

## Phase 06 - Evaluation and handoff

Goal: another session can run and judge the prototype without this chat.

### Tasks
- [ ] Document sandbox launch, reset and the replayable scenarios.
- [ ] Capture desktop and laptop layouts in each observed terminal and glyph set.
- [ ] Run the repository checks; record platform results, including Windows.
- [ ] Record usability findings, chosen and rejected libraries, and limitations.
- [ ] List the protocol-next items the TUI is waiting on as findings.

### Acceptance criteria
- Each phase has a repeatable walkthrough with observed results.
- Unobserved platforms and terminals are recorded as not observed.

### Out of scope
- Implementing protocol-next items.

### Risks / blockers
- Windows evidence needs a run on the Windows machine.
