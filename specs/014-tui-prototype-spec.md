# Spec 014-tui-prototype: Scry TUI prototype on live workspaces

## Goal

`scry tui` is a runnable Ratatui prototype of the [TUI design](../docs/tui-design.md)
that works against real `scryned` workspaces through Scry's existing client
connection. It demonstrates layout, navigation, attention, live terminals,
documents, Git review and file actions with the libraries below. Behavior the
implemented protocol does not provide runs as labeled scripted scenarios. The
deliverable is prototype code, a reproducible sandbox, scenarios and evaluation
evidence.

## Scope

The TUI lives in the `scry` crate behind the `scry tui` subcommand and uses the
light client profile of the implemented protocol. Existing `scry` subcommands,
the daemon and the protocol behave as before. Features that need the
[next protocol contract](../docs/scryned-protocol-next.md) (host open, detected
profiles, the Git program setting) appear disabled with that reason.

| Live on the daemon | Scripted scenario, visibly labeled |
| --- | --- |
| Workspaces from Scry connection profiles, connection loss, reconnect and refusals as they occur | Scratch recovery, Save as and destination collisions |
| Projects, roots, sessions, attention and Git status/diff/log reads through state sync | Trash and configuration-reset outcomes |
| Terminal attach, input, control, scrollback and `terminal.create` by profile | |
| File list/read/stat/watch, file-name search, the light save with its observed revision, and create-if-absent saves | |
| Layout, routing, focus, commands, mouse, glyph sets and client-state persistence | |
| Markdown, images, diagrams, the shared edit buffer and undo | |

## Libraries

| Purpose | Crate | Use |
| --- | --- | --- |
| Terminal UI | `ratatui` 0.30, `crossterm` 0.29 with `osc52` and `bracketed-paste` | Rendering, input events, OSC 52 copy |
| Layout files | `toml` 1 | Named layouts and client state |
| Markdown | `pulldown-cmark` 0.13 | Parsing with byte ranges; Scry's own renderer keeps each span's source range |
| Images | `ratatui-image` 12, `image` 0.25, `resvg` | Kitty, Sixel and iTerm2 graphics with half-block fallback; SVG rasterized |
| Diagrams | `mermaid-rs-renderer` 0.3 without default features | Mermaid to SVG, shown as an image; without graphics, the source and the reason |
| Highlighting | `syntect` 5.3 with `default-fancy` only, `two-face` 0.5 | Code blocks, Source and Diff through Scry's own span adapter |
| Text | `ropey` 1.6 | Scry's document buffer, undo history and generations, shown by Scry's own Source view |
| Matching | `frizbee` 0.13 | Palette and file finder |
| Host | `arboard` 3.7, `opener` 0.9 with `reveal` | Local clipboard; Open in default app and Show in file manager |
| Tests | `insta` 1.49, dev-dependency only | Snapshots of `TestBackend` buffers |

The navigator, menus, palette, tabs and splits are Scry's own, built on Ratatui's
`List`, `Scrollbar` and `Clear` and driven by Scry's own model, update and view
loop; no widget or framework crate holds their state. The TUI adds no other crate.
Each crate in the table is licensed MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause,
ISC, Zlib or Unlicense. Crates they pull in may also carry Unicode-3.0,
Unicode-DFS-2016 or BSL-1.0. A choice of licenses qualifies when one alternative
is allowed; nothing whose only option is MPL-2.0 or another license is added.

## Sandbox

1. `scripts/tui-sandbox.sh` and `scripts/tui-sandbox.ps1` create a throwaway
   directory, start two daemons in it with their own state, settings and runtime
   directories, add a fixture repository and project to each, create Scry
   connection profiles for both in an isolated client directory, and launch
   `scry tui`. Rerunning with `--reset` restores the fixtures.
2. The fixture repository holds Markdown with images, Mermaid diagrams, comments
   and checkboxes, Rust and Python source files, plus staged, unstaged and
   untracked changes and an unpushed commit.
3. The sandbox never reads or changes the user's own daemon settings, workspaces,
   connection profiles or credentials.
4. The fixture daemons' settings define a shell profile and an agent profile whose
   program is a fixture script that prints, waits for input and exits, so attention
   states arise without a real agent.

## Layout and discovery

1. Named TOML layouts demonstrate documents-centered and agents-centered work.
   A tab holds one view. Type routing, remembered placement, manual moves,
   resizing, compact collapse and restoration work independently of keyboard focus.
2. Focus mode starts enabled. The Projects navigator shows both sandbox workspaces,
   their projects, agents, shells, changes, and each root's folders and files,
   browsed on expansion, with adaptive summaries in the
   configured glyph set. Summaries wrap without changing selection or expanding
   inactive projects; unknown or disconnected state shows as stale, never zero.
3. A common command registry drives the searchable palette, progressive menus,
   context menus and shortcut help. Focus and command targets are visibly distinct.
   Right-click selects the row or block under the pointer before its menu opens.
   The UI names sessions Agent or Shell, never Session.
4. Ctrl+K invokes commands everywhere; its root offers Command palette. Ctrl+P
   opens the palette with `>` typed for commands; deleting `>` finds files by
   name. Root arrows move focus; Enter enables menu browsing. Ctrl+K Ctrl+K
   sends one literal Ctrl+K to the focused terminal. Ctrl+] does not exit the
   TUI. Mouse and keyboard can move, split and resize groups.
5. While running, Scry requests the kitty keyboard protocol's disambiguated
   keys without probing and restores the terminal on exit; embedded terminals
   receive legacy key bytes.
6. Outer geometry is shared across projects. Layout switches route tabs to the
   new defaults; ordinary restart preserves manual placement and explicitly
   closed tabs. A tab's title is its item's name; a terminal's adds its last
   folder, never the full path.
7. The glyph sets, first-start glyph check and per-entry overrides follow the
   design's glyph table.

## Terminals and file actions

1. Agent and terminal panels render the daemon's screen rows, send input, take
   control and scroll history. A per-view history view, entered by command,
   wheel or Shift+PageUp, scrolls with PageUp/PageDown, arrows and
   Ctrl+Home/End; typing returns to the live screen. One view per session per TUI instance; a second TUI
   instance observes the same session, padding and scrolling the canonical screen.
2. The TUI sends a resize only for a deliberate user resize or fit. Focus, attach,
   reconnect, server-size changes and automatic collapse send none.
3. Files and folders offer Copy path, Copy relative path, Open in default app,
   Show in file manager, New shell here and New agent here as the design describes.
   Open and Show act on the real file when the workspace's route is local; for a
   remote workspace they are disabled with the reason.
4. New shell here and New agent here list the workspace's profiles of that kind and
   create the session in the item's folder and project; with one profile of
   that kind it is created without asking.
5. Any file under a root opens. Find file matches every file under the project's
   roots by name through the daemon's name index.
6. Folders, roots and the palette offer New file here. It asks for a name and opens
   an empty draft at that location in a Kept Source tab. The first save creates the
   file only if absent: an existing entry conflicts and is never overwritten, and
   the draft survives. A name whose folders do not exist is refused with the reason.

## Documents and visual rendering

1. Source, Preview and Diff present one document identity, switched by a
   one-row segmented control that reads as a control, not as text or tabs.
   Diff uses the daemon's Git diff for the file. Git is read-only.
2. Preview displays representative images and Mermaid diagrams visually where the
   terminal supports it. Unsupported content shows source or alt text and the reason.
   External assets never fetch automatically. Render jobs enforce input/output,
   timeout and concurrency limits and can be cancelled.
3. Hybrid source-on-active-line editing is an optional isolated experiment.
   Rendering preprocessing never rewrites authoritative text.
4. Following file documents refresh from file-watch notifications using the design's
   quiet period, minimum interval and maximum pending wait, preserving reading
   position and never stealing focus.

## Editing and saving

1. Source and Preview edit one buffer with shared undo. Comments, replies and
   checkbox changes are source edits; rendered edits validate generation and source
   mapping so a stale target never edits another block. Temporary tabs become Kept
   on editing or moving and stay Kept after saving.
2. Save sends the light save with the revision the draft started from. A changed
   server file puts the draft in Editing draft with File changed on server · Review
   changes. Review shows the base, local and server texts and offers keeping the
   draft, taking the server text, or copying the draft; it computes no merge.
3. A save whose outcome is unknown stays pending through Scry's pending-operation
   store and resolves by operation lookup after reconnect.
4. Scripted dialogs demonstrate scratch Save as, destination collisions, Trash,
   configuration reset with an affected draft, backup failure and cancellation. They
   never write a destination or configuration file.

## Acceptance

1. One documented command starts the sandbox and the TUI; `--reset` returns it to
   known fixtures. The same works on Windows with the PowerShell script.
2. Replayable scenarios exercise the behaviors above by mouse and keyboard. Model
   tests cover routing, focus, target identity, glyph widths, source mapping, shared
   buffer changes and resize policy. Tests that need a daemon start one in a
   temporary directory.
3. The plan records library results, terminal and platform observations, captures
   and limitations. Platforms not observed are recorded as not observed.
4. Existing `scry` subcommands, daemon behavior and the protocol are unchanged.
5. Human evaluation can assess readability, file/agent side-by-side work,
   discoverability and resize behavior against real sessions.
