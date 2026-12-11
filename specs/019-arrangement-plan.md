# Plan 019-arrangement

Spec: [019-arrangement-spec.md](019-arrangement-spec.md).
Status: approved for implementation by the developer's run-through instruction (2026-12-10).
Open drafts: [019-arrangement-questions-03.md](019-arrangement-questions-03.md).

Findings from 016, 017 and 018 taken in: Phases 01, 03, 04 and 06 (each marked "Finding").
Not this spec (to 020–022): New folder's stale "Making folder …", the restored-draft notice after a save, SSH BatchMode for the bridge, late messages after Remove, Review changes setting the Changed filter, the glyph override notice overwritten, Attention's `done` for a read exit, and ratatui's `unstable-rendered-line-info`.

## Run rules

Phases 01–10 run one at a time, each in a fresh subagent, with a commit at
each phase's end; Phase 11 is the developer's.

- Pass all nine checks in `AGENTS.md`, the Windows cross-build and
  `cargo audit` included, before marking a phase complete.
- No new crate and no daemon or protocol change: 019 is client-side. Stop
  and report if either seems needed.
- Tests never touch the user's daemon, client directories, secrets,
  `~/.ssh`, clipboard or Trash: temporary worlds, the sandbox,
  `SCRYNE_CREDENTIAL_STORE=file`.
- Model tests sit beside their module (`tui/layout.rs`, `tui/menus.rs`,
  `tui/commands.rs`, `tui/app/tests.rs`, …); end-to-end tests go in a new
  `app/integration-tests/tests/arrangement.rs` with `Sandbox` and `Tty`.
  Each new widget state gets review captures in the three themes of
  `tests/captures.rs`.
- Changing an existing test's expected text is allowed only where the row,
  menu or status line itself changed; Evidence lists each such test.
- Each phase ends with an Evidence block: modules changed, tests added,
  test count, check results, deviations, drafts used, developer
  observations added to Phase 11.
- A developer observation is never marked passed by an agent and never
  stops the run.

## Gaps

- `app/crates/scry/src/tui/layout.rs:738`: `remove_split` removes only split groups; Join on a layout's own group follows questions 03, 1.
- `specs/019-arrangement-spec.md:81`: Layout 1 puts six layout commands in a tab's menu, whose table row (line 36) is already eight; questions 03, 2.
- `specs/020-editing-spec.md:52`: Cut, Copy, Paste and Copy as Markdown act on a selection 020 adds; questions 03, 3.
- `app/crates/scry/src/tui/persist.rs:64`: hidden areas, layout and splits are one per client, not per project; questions 03, 4.
- `specs/019-arrangement-spec.md:30`: Open to the side and a file's Show changes are not in the registry; questions 03, 5.

## Phase 01 - Layout model: Join, Maximize, Close area

Goal: the live layout joins, maximizes, closes areas per project and resets, as model operations with tests, before any of it is drawn.

### Tasks
- [ ] `layout.rs` `Live::join(group) -> Option<String>`: removes any group
      but the navigator's, returning the neighbour; destinations and
      placements move to it; boxes collapse as `remove_split` does
      (questions 03, 1).
- [ ] `app/focus.rs` `join`: tabs go in order after the neighbour's; focus
      moves to it. `tidy` joins any emptied group away, so dragging out a
      last tab joins (questions 01, 5).
- [ ] Maximize: `App` keeps the maximized group; `Live::arrange` gives it
      everything but the navigation area. Choosing Maximize again or
      focusing another group restores. No `Command::Resize` is sent.
- [ ] Close area per project (questions 03, 4): hidden areas keyed by
      workspace and project in `persist::State`; today's `hidden_areas`
      loads as the client-wide set. `set_focus` and routing a panel to a
      hidden area show it again.
- [ ] Reset layout: `switch_layout` to the current name, the active
      project's closed areas cleared.
- [ ] Finding (018 Phase 10): the navigation node's `size` is 34 in the
      three built-in layouts (`layouts.toml`), as the mockup draws.
- [ ] Finding (016 Phase 06): a document moved to another workspace takes
      the project of its new place, so Focus mode keeps its tab shown.

### Acceptance criteria
- Layout tests: join of a split, a layout group and a nested box; the
  neighbour rule; the navigator refused; maximize geometry at two sizes;
  per-project closed areas and their return on routing; old state loads.
- App tests: tab order after Join; Maximize's exits; no resize effect;
  navigator 34 columns at 172; the moved document's tab shown.

### Out of scope
- Buttons, menus and commands (02).

### Risks / blockers
- The width change moves columns in `tests/tui.rs`, `tests/navigator.rs`
  and captures; update them here.

### Notes
- Compact collapse's own `maximized` stays separate from the user's.

## Phase 02 - Layout button and arrangement commands

Goal: Join, Maximize, Reset layout, Close area and the Layout menu are commands, reached from a `⊞ Layout` button in the status line.

### Tasks
- [ ] `commands.rs`: `view.join`, `view.maximize`, `view.reset-layout`,
      `view.layout` (Layout…); Hide area's label becomes Close area, ID
      kept. Join disabled on the navigator with its reason.
- [ ] Layout menu: Switch layout…, Split right, Split down, Join,
      Maximize, Reset layout, a raised menu over the button; the
      `ContextMenu` machinery with a fixed command list.
- [ ] `screen.rs` `draw_status`: `⊞ Layout` (`button`, `button.hover`,
      `Hit::Layout`) before the keycaps, placed as the v3.1 mockup does;
      it goes first when space is short. `glyphs.rs` gains `layout`.
- [ ] A maximized group's strip draws a restore mark in `text.accent`
      (`glyphs.rs` `restore`); clicking it runs Maximize.
- [ ] `tests/arrangement.rs`: Join from the Layout button; dragging a
      group's last tab out joins it; Maximize and both exits; Close area
      and its return when a file routes there.

### Acceptance criteria
- Spec acceptance 2's Join, Maximize and Close area parts, end to end.
- App tests: status line order at 172 and 80 columns; the mark's hit.

### Out of scope
- Status-line descriptions (04); the tab's menu (06).

### Risks / blockers
- The status line at 80 columns may not fit the button, keycaps and
  indicators; test the drop order.

### Notes
- The ascii set's `layout` and `restore` glyphs are single-width ASCII.

## Phase 03 - Tabs, Go to tab and Go to attention

Goal: one Close, middle-click close, the new tab and file commands, Go to tab and Go to attention behave as the spec says.

### Tasks
- [ ] One close command: `view.close` labelled Close (Ctrl+W, `×`);
      `view.close-tab` removed, its ID read as `view.close` from recent.
      Closing a terminal's tab never ends it.
- [ ] `app/mouse.rs`: a middle press on a tab closes it, drafts asking.
- [ ] New commands: Close others (the group's other tabs, drafts asking),
      Open to the side and a file's Show changes (questions 03, 5), Reveal
      in Files (selects the file in its project's Files, folders expanded).
- [ ] Open panel picker becomes Go to tab: every tab with its group and
      project; choosing switches to it.
- [ ] Go to attention selects the first item needing input, else the
      first (`attention.rs`).
- [ ] Tests that Quit is Ctrl+K f q and Ctrl+Q reaches a focused shell.
- [ ] `tests/arrangement.rs`: overflow caps scroll and the active tab
      stays in view; Go to tab switches across groups; a middle click
      closes; Go to attention selects the input item.

### Acceptance criteria
- Spec acceptance 2's overflow, Go to tab, middle-click and Go to
  attention parts, end to end; model tests for each command.

### Out of scope
- Menus listing these commands (06).

### Risks / blockers
- Terminals that send no middle button: the test sends SGR button 1.

### Notes
- Overflow caps exist (017 Phase 09); this phase adds the end-to-end test.

## Phase 04 - Menu and palette rows; the status line names them

Goal: rows in the Ctrl+K menus, context menus and the palette show the label and its key only, and the status line carries descriptions, reasons and key hints.

### Tasks
- [ ] `menus.rs`, `palette.rs`: each row is the label, its key at the right
      in `text.muted`; disabled in `text.disabled` with no reason; menus as
      wide as the longest label and key. Palette rows drop the category.
- [ ] Ctrl+K rows show their letter at the right; context and palette
      rows `Cmd::keys`.
- [ ] Key-hint footers and the pending Ctrl+K line move to the status line
      while a menu or the palette is open.
- [ ] `screen.rs`: the hovered row, else the selected one, puts its `about`
      or its reason in the status line after the whole label when it ends
      in `…`.
- [ ] Finding (017 Phase 14): after `Ctrl+K z is not a command` the menu
      closes, the notice shown.
- [ ] Finding (018 Phase 13): in `ascii`, menus, labels and cut rows draw
      `...` for `…` (`chrome::fit_end`, row labels).

### Acceptance criteria
- Spec acceptance 4 as app tests over a Ctrl+K category, a context menu
  and the palette; one in `tests/arrangement.rs`.
- Model tests: row text and width; ascii rows hold no `…`.

### Out of scope
- Clicking and wheeling (05).

### Risks / blockers
- Many `tests/tui.rs` and capture waits read today's ` f  Files` and
  reasons beside rows; update them here.

### Notes
- Status-line fitting reuses `chrome::fit_end_text`.

## Phase 05 - The mouse in menus and the palette

Goal: a mouse user opens the Ctrl+K menu from its keycap, clicks and wheels every list, and nothing behind a list moves.

### Tasks
- [ ] `Ctrl+K Commands` opens the root as a menu; a category click opens
      it; a command click runs it; a disabled click leaves the list open
      with its reason in the status line.
- [ ] `app/mouse.rs` `scroll`: the wheel over the Ctrl+K menu, the palette
      or a context menu scrolls that list (`Menu::scroll_to`,
      `ContextMenu::scroll_to`); while one is open no view behind scrolls.
- [ ] A click outside any list closes it.
- [ ] `tests/arrangement.rs`, at 100 × 14: mouse alone, keycap → category
      → wheel to its last command → click runs it; palette wheel and
      click; context menu wheel and click; the document behind unmoved.

### Acceptance criteria
- Spec acceptance 3, end to end.

### Out of scope
- Context menu contents (06).

### Risks / blockers
- None known.

### Notes
- The palette already steps on wheel; it scrolls the list instead.

## Phase 06 - Context menus

Goal: every right-click opens at most eight entries for its target, grouped by separators, then More… with that target's commands.

### Tasks
- [ ] `commands.rs` `context` returns groups per target kind: File,
      Folder, Project folder, Project, Workspace, Agent or shell, Tab,
      Source, Preview and Diff text, Empty panel area; the spec's table,
      less Cut, Copy, Paste and Copy as Markdown (questions 03, 3).
- [ ] `context_more(target)`: every command that applies; More… opens the
      palette on that list. The tab's has the layout commands (questions
      03, 2).
- [ ] `check` splits into applies (left out) and runnable now (disabled).
- [ ] `ContextMenu::render`: `text.muted` separator rows; More… last.
- [ ] Right-click selects and focuses its panel first, in every panel.
- [ ] Empty panel area's Layout… opens the Layout menu.
- [ ] Finding (017 Phase 14): a file or session tab's More… lists Rename,
      which runs.

### Acceptance criteria
- Spec acceptance 1: a test opens every target's menu, at most eight
  entries plus More…, More… only that target's commands.
- `tests/arrangement.rs`: a right-click in an unfocused panel focuses it.

### Out of scope
- New file, agent and shell from text targets (07).

### Risks / blockers
- Telling Source, Preview and Diff text apart needs the tab's
  presentation in `Target`.

### Notes
- None.

## Phase 07 - New file, agent and shell from any panel

Goal: New file, New agent and New shell act in the clicked item's project and folder, or the active project, and explain a missing launch profile.

### Tasks
- [ ] Places: a document's, session's or text target's project and folder;
      an empty area's the active project's first folder.
- [ ] No profile of a kind: a dialog with `sessions::settings_file` for
      the workspace's host platform and an example entry to copy.
- [ ] `tests/arrangement.rs`: New agent here from a document's right-click
      starts in its folder; New shell with no shell profile (a sandbox
      whose settings have none) shows the dialog.

### Acceptance criteria
- Spec acceptance 2's New agent here and how-to parts, end to end.

### Out of scope
- Opening the settings file (021).

### Risks / blockers
- The sandbox needs a settings variant without a shell profile.

### Notes
- The path is the default one; `SCRYNED_CONFIG` on the host is unknown.

## Phase 08 - Review captures

Goal: captures show a context menu, the status line buttons, tab overflow and a maximized group in three themes, and the coverage test lists 019's rows.

### Tasks
- [ ] Scripts `28-context-menus` (file, tab, empty area, More…, a
      disabled row hovered), `29-layout` (status line buttons, the Layout
      menu, a maximized group), `30-tab-overflow`; each in
      `tests/captures.rs`.
- [ ] `WIDGETS` gains 019's five Values rows; the coverage test reads 019's
      table too.
- [ ] `16-documents-focused` draws the Layout button; fix differences
      from the mockup in 019's elements.

### Acceptance criteria
- Spec acceptance 5 as the coverage test.

### Out of scope
- Visual judgment (Phase 11).

### Risks / blockers
- None known.

### Notes
- `SCRYNE_CAPTURES` per `captures/README.md`.

## Phase 09 - Walkthrough and docs

Goal: `docs/tui-walkthrough.md` covers 019 with scenarios that run against a scratch sandbox, and the docs match what shipped.

### Tasks
- [ ] Scenarios: context menus and More…; the status line's descriptions;
      the mouse alone through Ctrl+K and the palette; Layout button, Join,
      Maximize, Close area; tabs (overflow, Go to tab, middle click, one
      Close); New agent here from a document; Go to attention. Rewrite 3.2
      and 3.4.
- [ ] Update `docs/tui-design.md` (context actions, Arrangement, menus) and
      `tui/mod.rs`'s module table.
- [ ] Run every scenario against a scratch sandbox through the terminal
      driver, never the developer's own; list findings.

### Acceptance criteria
- Every scenario runs as written.

### Out of scope
- Getting-started guide (022).

### Risks / blockers
- None known.

### Notes
- Follow 018 Phase 11's way of running scenarios.

## Phase 10 - Findings from Phase 09

Runs before Phase 11, which stays deferred. Takes the Phase 09 findings
that are 019's own; tasks are filled in when Phase 09 reports.

Goal: arrangement, menus and tabs behave as the walkthrough describes.

### Tasks
- [ ] (filled in from Phase 09's findings)

### Acceptance criteria
- One test per task, red before the fix.

### Out of scope
- Findings outside 019's work (routed to a later spec).

### Risks / blockers
- None known.

### Notes
- None.

## Phase 11 - Developer testing

Deferred by the developer (2026-12-10) until the daily driver (017–022) is
ready; integration tests stay current meanwhile.

Goal: the developer records the observations no test can make.

### Tasks
- [ ] Middle click, right-click and the wheel over menus in Ghostty,
      Windows Terminal and the macOS terminals. Not automated: the
      emulator's mouse reporting is outside the test PTY.
- [ ] The `⊞` and restore glyphs with the Nerd font. Not automated: glyph
      rendering depends on the emulator and font.
- [ ] The 019 captures against the mockup per theme. Not automated:
      visual judgment.
- [ ] Chosen fixes go to the next daily-use spec not yet planned.

### Acceptance criteria
- Every observation is marked passed, failed or deferred by the developer.

### Out of scope
- Fixes (routed to later specs).

### Risks / blockers
- None.

### Notes
- Review captures: `SCRYNE_CAPTURES` per `captures/README.md`.
