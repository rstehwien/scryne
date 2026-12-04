# Plan 014-tui-prototype

Spec: [014-tui-prototype-spec.md](014-tui-prototype-spec.md).
Status: draft for human review; no phase started. Library choices come from
[questions 01](014-tui-prototype-questions-01.md); fold them into the spec before Phase 01.

## Run rules

Phases 01–06 and 08 run one at a time, each in a fresh subagent; Phase 07 is the
developer's. Every agent phase follows these rules.

- Pass every check in `AGENTS.md`, including the Windows cross-build and
  `cargo audit`, before marking a phase complete.
- Add only dependencies the spec names. Stop and report if one fails a check.
- Tests never launch a desktop opener, write the system clipboard or touch the
  user's own daemon or client directories. Opener and clipboard calls sit behind
  one boundary; tests check the command or bytes they would send.
- Rendering tests use Ratatui's `TestBackend`; daemon-backed tests reuse the
  temporary-daemon harness in `app/crates/scry/tests/cli.rs`.
- Each phase ends with an Evidence block under its heading: modules added, how to
  run it, tests added, check results, deviations and any developer observations
  added to Phase 07. Phase 01's block also gives the TUI module map.
- A developer observation is never marked passed by an agent and never stops the run.

## Phase 01 - Sandbox, connection and navigator

Goal: `scry tui` connects to two sandbox workspaces and shows them in the Projects navigator.

### Tasks
- [ ] `scripts/tui-sandbox.sh` and `.ps1`: two daemons, fixture repository and
      projects, shell and fixture-agent profiles, isolated client directory, `--reset`.
- [ ] `scry tui` subcommand with a Ratatui/Crossterm event loop that keeps
      connection work off the render path.
- [ ] Connect every Scry connection profile; show connecting, connected, refused
      and disconnected states, and reconnect.
- [ ] Projects navigator: workspaces, projects, Sessions/Changes/Files sections,
      Focus mode, global attention panel.
- [ ] Glyph table with `nerd`, `unicode` and `ascii` sets, overrides and first-start
      check; adaptive summaries in the chosen set.
- [ ] About shows client and per-workspace daemon versions.

### Acceptance criteria
- `scripts/tui-sandbox.sh` and `--reset` work on Linux.
- Stopping one sandbox daemon marks its workspace stale without disturbing the other.
- Tests cover summary counts, stale state and one-cell glyph widths.

### Developer observations (Phase 07)
- The sandbox on macOS and `tui-sandbox.ps1` on Windows.
- Each glyph set in each terminal used.

### Out of scope
- Layout editing, terminals, documents.

### Risks / blockers
- State sync must stay responsive with two workspaces; measure the loop.

### Notes
- `scripts/smoke.sh:39` already isolates daemon and client directories this way.
- `app/crates/scry/src/native.rs:20` is the connection the TUI reuses.

## Phase 02 - Layout, commands and input

Goal: layouts, routing, focus and the command system work over live resources.

### Tasks
- [ ] Load the three named TOML layouts; route by type with remembered placement.
- [ ] Focus movement, group cycling, focus picker and visible command targets.
- [ ] Command registry driving palette, Ctrl+K menus, context menus and shortcut
      help; target capture and revalidation.
- [ ] Mouse: tabs, splits, panel moves, context menus; keyboard equivalents for each drag.
- [ ] Compact collapse and restoration; terminal-too-small state.
- [ ] Persist layout, placement, open/closed tabs and disclosure in the client directory.

### Acceptance criteria
- Closing a view or switching layouts never ends or creates a session.
- Restart restores manual placement and explicitly closed tabs.
- Tests cover routing, focus, target resolution, palette matching and collapse/restore.

### Developer observations (Phase 07)
- Key and mouse delivery, including Ctrl+K and right-click, in each terminal used.

### Out of scope
- Terminal and document rendering.

### Risks / blockers
- Terminals differ in which keys reach the application.

## Phase 03 - Live terminals and file actions

Goal: agent and shell sessions run in TUI panels, and file actions work.

### Tasks
- [ ] Terminal panel from screen rows: attach, input, take control, scrollback.
- [ ] Ctrl+K Ctrl+K pass-through; Ctrl+] forwarded; bracketed paste.
- [ ] Resize only on deliberate resize or fit; passive padding and scrolling.
- [ ] One view per session per instance; a second instance observes.
- [ ] Opener and clipboard boundary; Copy path and Copy relative path with the
      copy-dialog fallback; Open and Show for local routes, disabled with the
      reason for remote ones.
- [ ] New shell here and New agent here through `terminal.create` by profile.

### Acceptance criteria
- The fixture agent's input request and completion appear as attention and clear.
- Tests show focus changes and automatic collapse send no resize.
- Tests show the opener command for each platform and the OSC 52 bytes.

### Developer observations (Phase 07)
- Show in file manager selects the item, and Open uses the default app, per platform.
- Copy reaches the system clipboard locally and over SSH.
- A real agent CLI works in a panel, including the prefix pass-through.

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
- [ ] Markdown, image, diagram and highlighting with the spec's libraries; source
      ranges carried through rendering.
- [ ] Bounded, cancellable render jobs; fallbacks with reasons; clipping and scrolling.
- [ ] Following file refresh from file watch with the design's three timings.
- [ ] Temporary and Kept tabs.

### Acceptance criteria
- Tests render fixture images and diagrams through the halfblock path and show
  fallbacks with reasons.
- Tests cover source mapping and refresh timing with a controllable clock.
- An agent rewriting a file refreshes Following file without stealing focus.

### Developer observations (Phase 07)
- Images and diagrams are readable in a Kitty-protocol, a Sixel and a plain terminal.

### Out of scope
- Broad Mermaid compatibility, WYSIWYG, browser embedding.

### Risks / blockers
- Terminal graphics detection must finish before the event loop starts.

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
- The light save replaces whole files; measure large-file behavior.

### Notes
- `app/crates/scry/src/files.rs:12` already drives the light save and pending store.

## Phase 06 - Walkthrough guide

Goal: the developer can test every spec area from one guide.

### Tasks
- [ ] Write `docs/tui-walkthrough.md`: sandbox launch and reset, then one numbered
      scenario per spec area with steps and expected results.
- [ ] Gather every phase's developer observations into Phase 07's checklist.
- [ ] Run the full repository checks; record results.

### Acceptance criteria
- Each scenario starts from `--reset` and names its expected result.

### Out of scope
- Fixing behavior found while writing the guide; record it for Phase 08.

## Phase 07 - Developer testing

Goal: the developer runs the walkthrough on real terminals and platforms.

### Tasks
- [ ] Run the walkthrough on Linux, macOS and Windows in the terminals of choice.
- [ ] Record each observation as passed, failed or not observed, with the terminal.
- [ ] Record usability findings, including layout, glyph and readability judgments.
- [ ] Decide which findings Phase 08 takes on and whether any change the spec.

### Acceptance criteria
- Every observation has a result; nothing unobserved is marked passed.

### Notes
- A finding that changes the spec goes through a new questions file before Phase 08.

## Phase 08 - Adjustments and handoff

Goal: fix the findings the developer chose and hand off to the production TUI spec.

### Tasks
- [ ] One task per chosen Phase 07 finding, written at the end of Phase 07.
- [ ] Record chosen libraries, limitations and the protocol-next items the TUI needs.

### Acceptance criteria
- Each chosen finding is fixed with a test, or recorded as deferred with its owner.
