# Plan 014-tui-prototype

Spec: [014-tui-prototype-spec.md](014-tui-prototype-spec.md).
Status: closed by the owner on 2026-12-06. Phases 01–07, 09 and 10 complete; Phase 08's open observations and tasks move to the daily-use spec (017), which automates what it can and hand-tests the rest (none passed).

## Run rules

Phases 01–07, 09 and 10 run one at a time, each in a fresh subagent; Phase 08 is the
developer's. Every agent phase follows these rules.

- Pass every check in `AGENTS.md`, including the Windows cross-build and
  `cargo audit`, before marking a phase complete.
- Add only dependencies the spec names. Stop and report if one, or a crate it
  pulls in, fails a check or carries a license the spec does not allow.
- Tests never launch a desktop opener, write the system clipboard or touch the
  user's own daemon or client directories. Opener and clipboard calls sit behind
  one boundary; tests check the command or bytes they would send.
- Rendering tests use Ratatui's `TestBackend`; daemon-backed tests reuse the
  temporary-daemon harness in `app/crates/scry/tests/cli.rs`.
- Each phase ends with an Evidence block under its heading: modules added, how to
  run it, tests added, check results, deviations and any developer observations
  added to Phase 08. Phase 01's block also gives the TUI module map.
- A developer observation is never marked passed by an agent and never stops the run.

## Phase 01 - Sandbox, connection and navigator

Goal: `scry tui` connects to two sandbox workspaces and shows them in the Projects navigator.

### Tasks
- [x] `scripts/tui-sandbox.sh` and `.ps1`: two daemons, fixture repository and
      projects, shell and fixture-agent profiles, isolated client directory, `--reset`.
- [x] `scry tui` subcommand with a Ratatui/Crossterm event loop that keeps
      connection work off the render path.
- [x] Connect every Scry connection profile; show connecting, connected, refused
      and disconnected states, and reconnect.
- [x] Projects navigator: workspaces, projects, Sessions/Changes/Files sections,
      Focus mode, global attention panel.
- [x] Glyph table with `nerd`, `unicode` and `ascii` sets, overrides and first-start
      check; adaptive summaries in the chosen set.
- [x] About shows client and per-workspace daemon versions.

### Acceptance criteria
- `scripts/tui-sandbox.sh` and `--reset` work on Linux.
- Stopping one sandbox daemon marks its workspace stale without disturbing the other.
- Tests cover summary counts, stale state and one-cell glyph widths.

### Developer observations (Phase 08)
- The sandbox on macOS and `tui-sandbox.ps1` on Windows.
- Each glyph set in each terminal used.

### Out of scope
- Layout editing, terminals, documents.

### Risks / blockers
- State sync must stay responsive with two workspaces; measure the loop.

### Notes
- `scripts/smoke.sh:39` already isolates daemon and client directories this way.
- `app/crates/scry/src/native.rs:20` is the connection the TUI reuses.

### Evidence

- Modules added: `app/crates/scry/src/tui/` (`mod`, `link`, `model`, `summary`,
  `glyphs`, `config`, `navigator`, `attention`, `about`, `app`); `scry tui` in
  `main.rs`; `run::config` made `pub(crate)`. Scripts: `scripts/tui-sandbox.sh`,
  `scripts/tui-sandbox.ps1`, fixtures in `scripts/tui-fixtures/`.
- TUI module map (also in `tui/mod.rs`); only `mod` and `link` do I/O:

  | Module | Holds | Phase |
  | --- | --- | --- |
  | `mod` | Settings, profiles, dialers, terminal, event loop, `--snapshot` | 01 |
  | `link` | One connection worker per profile: connect, sync, follow, reconnect | 01 |
  | `model` | Per-workspace link, daemon, last rows, changed files | 01 |
  | `summary` | Counts and adaptive summary layout | 01 |
  | `glyphs`, `config` | Glyph table, sets, overrides; `tui.toml` | 01 |
  | `navigator`, `attention`, `about` | Projects navigator, attention panel, About | 01 |
  | `app` | Model, keys, screen: panels, status line, overlays | 01 |
  | `layout`, `commands`, `palette`, `menus`, `persist` | Layouts, routing, command registry, client state | 02 |
  | `terminal`, `attachments`, `host`, `places` | Terminal panels, worker attachments; opener and clipboard boundary; paths and profiles | 03 |
  | `document`, `render` | Source, Preview, Diff; render jobs | 04 |
  | `buffer`, `editing` | Shared buffer and undo; Source and Preview edits, comments, Review, close guards | 05 |
  | `save` | A worker's light saves, pending-operation store, lookups after reconnecting | 05 |
  | `scripted` | Labeled scripted dialogs; never any effect | 05 |

- Run: `scripts/tui-sandbox.sh` (builds, sets up `app/target/tui-sandbox`, runs
  `scry tui`, stops the daemons on exit); `--reset`; `--no-tui` (prints the
  environment for `scry tui` and leaves the daemons up); `--stop [alpha|beta]`;
  `--keep`. Non-interactive check: `scry tui --snapshot 110x26 [--keys down,enter]
  [--glyphs unicode]` prints one screen. Phase 01 keys: arrows or `hjkl`, Enter,
  Tab, `f` Focus mode, `r` reconnect, `a` About, `g` glyph check, `q` quit.
- Tests added: 30 unit tests in `tui::*` (glyph one-cell widths, emoji and
  selector refusal, overrides; summary counts with shared-repository and
  staged+unstaged deduplication; stale and unavailable never zero; word to glyph
  to wrap fallback measured in cells; Focus mode, selection by identity,
  stale workspace rendering, scroll anchor; attention order and reveal; About
  stale and unavailable daemons; first-start glyph check; `TestBackend`
  screens). `tests/tui.rs` (2): two in-process daemons on the local and a pinned
  WSS route, changed files counted from `git.status`, stopping beta marks it
  Disconnected and stale while alpha stays live, Reconnect restores it; refused
  token, missing daemon and missing token told apart.
- Sandbox verified on Linux: `--no-tui`, `--snapshot` against both daemons,
  fixture agent raised needs input, `--stop beta`, `--reset` restored fixtures;
  interactive run driven through a pty (glyph check, About, `q`), daemons
  stopped on exit; no processes left.
- Loop measurement: a full redraw at 200×60 with two workspaces of 20 projects ×
  25 sessions and 2,000 changed files takes 2.7 ms median, 3.0 ms max (release),
  19.6/27 ms (debug). About shows live frame and update-batch timings.
- Checks: fmt, pedantic clippy, `cargo test --workspace`, both wasm builds,
  Windows clippy and build, `cargo audit` (2 allowed yanked warnings,
  unchanged) all pass.
- Dependencies: `ratatui` 0.30.2 (MIT; features `crossterm_0_29`,
  `layout-cache`, `underline-color`), `crossterm` 0.29.0 (MIT; default
  features, including `bracketed-paste`), `toml` 1.2.3 (MIT OR Apache-2.0).
  New transitive crates are MIT, MIT OR Apache-2.0, or Apache-2.0 OR BSL-1.0.
- Deviations:
  - Sandbox alpha uses the local route; beta uses a pinned WSS route on
    loopback, since the local route reads one daemon's descriptor per process.
    Beta therefore stands in for a remote workspace (Open/Show disabled in
    Phase 03).
  - Files lists project roots only; folder browsing comes with Phase 03's file
    actions. Sessions in no project count in the workspace summary but are not
    listed.
  - Review counts repositories ahead of their upstream; there are no review
    markers yet. A project counts the whole repository its root is in.
  - `crossterm`'s `osc52` feature and `insta` wait for the phases that use
    them; rendering tests compare `TestBackend` text.
  - The TUI skips the CLI's pending-operation settle at connect because it
    sends no mutations yet; Phase 05 adds it for saves.
  - Rows of a lost workspace are kept in memory only; a fresh `scry tui` whose
    daemon is down shows the workspace as unknown, never zero.
- Developer observations added to Phase 08: below.

## Phase 02 - Layout, commands and input

Goal: layouts, routing, focus and the command system work over live resources.

### Tasks
- [x] Load the three named TOML layouts; route by type with remembered placement.
- [x] Focus movement, group cycling, focus picker and visible command targets.
- [x] Command registry driving palette, Ctrl+K menus, context menus and shortcut
      help; target capture and revalidation.
- [x] Mouse: tabs, splits, panel moves, context menus; keyboard equivalents for each drag.
- [x] Compact collapse and restoration; terminal-too-small state.
- [x] Persist layout, placement, open/closed tabs and disclosure in the client directory.

### Acceptance criteria
- Closing a view or switching layouts never ends or creates a session.
- Restart restores manual placement and explicitly closed tabs.
- Tests cover routing, focus, target resolution, palette matching and collapse/restore.

### Developer observations (Phase 08)
- Key and mouse delivery, including Ctrl+K and right-click, in each terminal used.

### Out of scope
- Terminal and document rendering.

### Risks / blockers
- Terminals differ in which keys reach the application.

### Evidence
- Modules added under `app/crates/scry/src/tui/`: `layout` (schema,
  validation, routing, geometry, compact collapse, resize, splits),
  `layouts.toml` (the three built-ins), `panels` (tabs, composite views, Focus
  mode filter, remembered placement), `commands` (the registry: 49 commands,
  categories, bindings, targets, context actions), `actions` (target capture,
  revalidation, running commands, pickers), `palette` (frizbee matching and
  the picker), `menus` (Ctrl+K state machine, context menu), `persist`
  (client state), `screen` (drawing, status line, overlays, mouse hits);
  `app` keeps the model, focus, input and mouse, with tests in `app/tests.rs`.
- Run: `scripts/tui-sandbox.sh`, then Ctrl+K (wait for hints), F1 or
  Ctrl+Shift+P for the palette, right-click a row, drag a tab or a border.
  Snapshots: `scry tui --snapshot 150x30 --keys ctrl+k,w,l,d,o,c,enter`.
- Files: user layouts in `layouts.toml` in the client config directory
  (replaces same-named built-ins); state in `tui-state.toml` in the client
  state directory, written atomically on each layout or panel change.
- Tests added (48): layout 10 (built-ins, routing precedence, validation,
  user override, geometry, collapse priority and focus protection, hysteresis,
  manual hiding, resize minimums, split and removal); panels 3; commands 3;
  palette 3; menus 4; persist 1 (round trip in a temporary directory); app 24
  (`TestBackend`: routing by type, attention open, layout switch with only
  `Persist` effects, directional focus, group cycling, composite views, focus
  picker, palette ranking and captured target, unavailable commands, vanished
  target with no fallback, Ctrl+K leaks and Ctrl+] never quitting, hint delay,
  right-click context menu, tab drag move and split, border drag, keyboard
  equivalents, split removal, Focus mode, compact collapse and restore, too
  small, manual hide, restart restoring placement and closed tabs, gone
  session, glyph check and help, reconnect); `tests/tui.rs` 1 daemon-backed
  (a live `scry new` session opens in Terminals, follows a switch to Shared
  work, closes; the daemon still lists exactly that one session, running).
- Sandbox: snapshots of the default layout, project expansion and the Ctrl+K w
  menu; an interactive pty run switched layouts, opened a context menu by
  right-click, quit with Ctrl+Q, enabled and disabled mouse capture, wrote
  `tui-state.toml`; the next start restored Shared work. Daemons stopped,
  sandbox removed, no processes left.
- Checks: fmt, pedantic clippy, `cargo test --workspace`, both wasm builds,
  Windows clippy and build, `cargo audit` (2 allowed yanked warnings,
  unchanged) all pass.
- Dependencies: `frizbee` 0.13.0 (MIT; its one dependency, `serde`, was
  already in the tree).
- Deviations:
  - `panels`, `actions` and `screen` are modules beyond the planned list, to
    keep `app` readable.
  - A workspace is identified by its connection-profile name in tabs, state
    and placement keys.
  - Phase 01's letter keys (`f`, `r`, `a`, `g`, `q`, hjkl, Tab) give way to the
    registry: Ctrl+K p r reconnects, Ctrl+K ? g checks glyphs, Ctrl+Q quits.
    Arrows still move in the navigator and Attention.
  - The mouse wheel moves the selection; scrolling arrives with Phase 03/04
    views.
  - Splitting a tab internally is by picker and context menu, not by drag.
  - Ctrl+K Ctrl+K shows a notice and Ctrl+] is ignored until Phase 03 has a
    terminal to send them to.
  - Session and file views are placeholders naming the resource and route.
  - Projects and Attention cannot be closed; their area can be hidden.
  - Snapshot mode reads client state but never writes it.
- Developer observations added to Phase 08: below.


## Phase 03 - Live terminals and file actions

Goal: agent and shell sessions run in TUI panels, and file actions work.

### Tasks
- [x] Terminal panel from screen rows: attach, input, take control, scrollback.
- [x] Ctrl+K Ctrl+K pass-through; Ctrl+] forwarded; bracketed paste.
- [x] Resize only on deliberate resize or fit; passive padding and scrolling.
- [x] One view per session per instance; a second instance observes.
- [x] Opener and clipboard boundary; Copy path and Copy relative path with the
      copy-dialog fallback; Open and Show for local routes, disabled with the
      reason for remote ones.
- [x] New shell here and New agent here through `terminal.create` by profile.

### Acceptance criteria
- The fixture agent's input request and completion appear as attention and clear.
- Tests show focus changes and automatic collapse send no resize.
- Tests show the opener command for each platform and the OSC 52 bytes.

### Developer observations (Phase 08)
- Show in file manager selects the item, and Open uses the default app, per platform.
- Copy reaches the system clipboard locally and over SSH.
- A real agent CLI works in a panel, including the prefix pass-through.
- Ctrl+Q, Ctrl+C and F1 reach the program in a focused terminal; quitting is
  Ctrl+K f q there. Is that discoverable enough?
- The copy dialog's text can be selected with the terminal's own mouse (Scry
  releases mouse capture while it is open), inside tmux without
  `set-clipboard on`, in GNU screen and on the Linux console.
- A terminal opened in a small view stays its size, padded or clipped, until a
  window resize, a border drag, Resize split or Ctrl+K a f; with another
  client in control, the size applies on the next keys typed here.
- Shift+PageUp/PageDown and the wheel scroll history, and older rows load from
  the daemon as you scroll; typing returns to the live screen.

### Out of scope
- Host open for remote workspaces; detected profiles.

### Risks / blockers
- Screen-row rendering cost at large sizes; measure with a busy session.

### Notes
- `app/crates/scry/src/terminal.rs:1` is standalone attach; reuse its input encoding, not its screen loop.

### Evidence
- Modules added under `app/crates/scry/src/tui/`: `terminal` (a terminal
  view from screen rows: padding and clipping at the upper left, history by
  absolute row with older rows fetched in pages, status, key and paste
  encoding by the screen's modes), `attachments` (a connection worker's
  attachments: attach and checkpoint verification, output credit, input
  stream, reattach on reset, take control, resize, scrollback, focus,
  `terminal.create` by profile, attention mutations), `host` (the one boundary
  for the clipboard and the desktop: arboard locally, OSC 52 otherwise, a copy
  dialog when the terminal drops OSC 52; `opener` open and reveal; per-platform
  command descriptions; programs asked about first), `places` (an item's host
  path, root and components, project, relative paths, launch profiles).
  `link` now runs its terminals through `attachments`; `app::reconcile`, run
  after each draw, attaches open session views, detaches closed ones, reports
  focus, fits after a deliberate resize and fetches history.
- Commands: Copy path, Copy relative path, Open in default app and Show in
  Finder / Explorer / file manager are live; New agent here and New shell here
  pick a profile and open the started session where its role routes; added
  Take control (Ctrl+K a c), Fit terminal to panel (Ctrl+K a f) and Dismiss
  attention (Ctrl+K i d). Folders in Projects and the file finder open their
  context actions. 52 commands.
- Run: `scripts/tui-sandbox.sh`, select atlas, Ctrl+K a n, Enter starts the
  fixture agent; answer `y` in its panel. Snapshots drive attaching too:
  `scry tui --snapshot 150x34 --keys down,ctrl+k,a,n,enter`; host actions are
  printed to stderr, never performed.
- Tests added (25): terminal 5 (key encoding by mode, Ctrl+C, Alt, SS3 in
  application cursor mode; bracketed paste that cannot end early; pad, clip,
  scroll and pan; history from the replica then fetched pages; wide cells and
  attributes); host 5 (open and reveal command per platform, OSC 52 bytes,
  copy routes for local, remote, tmux, screen and the Linux console, program
  extensions, snapshot descriptions); places 2; app 12 (`TestBackend`: screen,
  status and cursor; attach, focus and automatic collapse send no resize while
  a window resize fits once; Fit, a refused size kept until typing here, Take
  control; every key but Ctrl+K to the terminal, Ctrl+K Ctrl+K, Ctrl+], paste,
  history scrolling; lost connection marks stale and sends nothing; close
  detaches; Copy path and relative path, Open and Show effects, copy dialog;
  a program asks first; a remote workspace disables Open and Show with the
  reason; New shell here picker, create size and opening; dismissal revision;
  control holder). `tests/tui.rs` 1 daemon-backed (Unix): the fixture agent
  started by New agent here asks, a second client attaches at another size
  and sends no resize while the first fits deliberately and the second
  follows, `y` typed in the panel clears the request, the agent finishes, and
  Dismiss returns attention to idle.
- Measured: drawing a busy screen (every cell its own run with RGB
  foreground, indexed background and attributes), release build: 160×48
  0.08 ms, 300×100 0.31 ms, 400×120 0.50 ms per draw. Not a risk at these
  sizes.
- Sandbox: New agent here started the fixture agent and showed its live
  screen; the question raised attention; `y` typed through a snapshot reached
  it, attention cleared, the agent finished and the panel showed it exited.
  The panel kept the size it was created at (48×31) on later attaches.
  Daemons stopped, sandbox removed, no processes left.
- Checks: fmt, pedantic clippy, `cargo test --workspace` (472 passed), both
  wasm builds, Windows clippy and build, `cargo audit` (5 allowed warnings:
  the 2 yanked ones as before, and `zbus_names`, `zvariant` and
  `zvariant_derive` unmaintained, RUSTSEC-2026-0370/0371/0372, through
  `opener`'s `reveal` on Linux) all pass.
- Dependencies: `arboard` 3.7.0 without default features (MIT OR Apache-2.0),
  `opener` 0.9.0 with `reveal` (MIT OR Apache-2.0; `zbus` 5 on Linux, MIT),
  crossterm's `osc52` feature. New transitive licenses are within the spec's
  list (MIT, Apache-2.0, Zlib, Unicode-3.0, BSL-1.0 for `clipboard-win` and
  `error-code`).
- Deviations:
  - The per-platform opener commands the tests check are descriptions of
    what `opener` does (`open`/`open -R`, `cmd /c start`/`explorer /select,`,
    `xdg-open`/`FileManager1.ShowItems`); the real calls go through `opener`,
    which on Linux reveals over D-Bus directly.
  - Mouse events are not forwarded to programs that ask for them; the wheel
    scrolls history and Scry keeps clicks.
  - Quitting from a focused terminal is Ctrl+K f q: Ctrl+Q is the program's.
  - Keys typed while a terminal is attaching are queued behind the attach.
  - A connection loss marks the screen stale and reattaches when live again;
    a pending New shell/agent tells the user to look in Projects rather than
    retry.
  - The fixture-agent test is Unix only (`/bin/sh`); Windows runs the rest.
  - Beyond `mod` and `link`, I/O now happens in `attachments` (inside the
    link worker) and `host` (called only from the event loop).
- Developer observations added to Phase 08: above.


## Phase 04 - Documents and visual rendering

Goal: documents render with images and diagrams and follow file changes.

### Tasks
- [x] Source, Preview and Diff over one document identity; Diff from Git reads.
- [x] Markdown, image, diagram and highlighting with the spec's libraries; source
      ranges carried through rendering.
- [x] Bounded, cancellable render jobs; fallbacks with reasons; clipping and scrolling.
- [x] Following file refresh from file watch with the design's three timings.
- [x] Temporary and Kept tabs.

### Acceptance criteria
- Tests render fixture images and diagrams through the halfblock path and show
  fallbacks with reasons.
- Tests cover source mapping and refresh timing with a controllable clock.
- An agent rewriting a file refreshes Following file without stealing focus.

### Developer observations (Phase 08)
- Images and diagrams are readable in a Kitty-protocol, a Sixel and a plain terminal.

### Out of scope
- Broad Mermaid compatibility, WYSIWYG, browser embedding.

### Risks / blockers
- Terminal graphics detection must finish before the event loop starts.

### Evidence
- Modules added under `app/crates/scry/src/tui/`:
  - `document`: one document per file per workspace, with:
    - Source, Preview and Diff (`Presentation`) and the Diff targets: HEAD,
      index and worktree.
    - `Refresh`, the timing state machine: due at the latest of quiet after
      the last change and the minimum interval after the last attempt, but no
      later than the maximum wait from the first unapplied change.
    - Content and read state.
    - Render results, stamped so a stale one is dropped.
    - Preview rows mapped to source offsets, and `check` refusing a target from
      an older generation. Phase 05's edits go through `check`.
  - `markdown`: Scry's renderer over `pulldown-cmark`'s offset iterator.
    - Every span keeps its source byte range through word wrap.
    - Blocks keep their source and parent; task markers keep theirs.
    - Images and Mermaid fences become visuals with text fallbacks.
    - Preprocessing never rewrites the authoritative text.
  - `highlight`: `syntect` with `two-face`'s syntaxes and its ANSI theme, through
    Scry's own span adapter.
    - Code blocks, Source, and Diff with each side highlighted separately.
    - Bounded by line and text size; a stop flag ends it early.
  - `render`: bounded, cancellable jobs on a tokio runner, off the input path.
    - Markdown layout, highlighting, image decode with `image` limits, SVG
      through `resvg` with external resources never loaded, and Mermaid through
      `mermaid-rs-renderer`.
    - Limits: concurrency, sizes, timeouts.
    - Pictures through `ratatui-image`'s sliced protocol, so a partly scrolled
      picture is drawn clipped.
  - `pixels`: the crate's one float-to-int module, with an `#![expect]` giving
    the reason.
  - `fetch`: a connection worker's file reads, watches and Git diffs.
    - Hash-first: a read with a known digest fetches nothing.
    - Ranges are bound to one revision and checked whole; other streams' frames
      are kept in order.
    - Size limits apply; a resync ends a watch and reports it.
  - `docview`: the App side.
    - Temporary and Kept tabs; switching between Source, Preview and Diff,
      keeping the position by source offset.
    - `reconcile_documents` after each draw: watch, read when opened, rechecked
      or due, ask for renders and image reads.
    - Results applied without moving focus; scrolling, drawing, the header and
      the fallback notes.
- Changed:
  - `config`: a `[documents]` table with `temporary-tabs`, `inline-graphics`
    and `refresh-quiet-ms`, `refresh-min-interval-ms` and
    `refresh-max-wait-ms` (2000, 15000, 30000), validated.
  - `panels`: `Tab.temporary` and the presentation chosen per resource,
    persisted.
  - `link` and `attachments` route file commands and events.
  - `mod`:
    - Interactive runs detect graphics with `Picker::from_query_stdio` after
      the terminal enters raw mode and before the input thread starts.
    - Snapshots use half blocks and wait for reads and renders.
    - The event loop takes render results.
  - `screen`:
    - Document views, an italic `~` marking Temporary tabs, and the status
      line.
    - About shows the graphics protocol.
  - Commands: Source (Ctrl+K e s), Preview (e p), Diff (g d), Diff against…
    (g t), Keep open (f k), Refresh now (f f), Toggle inline graphics (w i).
    59 commands.
- Run: `scripts/tui-sandbox.sh`, then in atlas › Changes select README.md and
  press Enter.
  - The Preview shows the checker PNG, the SVG and the Mermaid flowchart. An
    external image shows its reason.
  - Ctrl+K g d shows the diff and Ctrl+K e s the Source.
  - Rewriting the file in another terminal refreshes it after the quiet period.
  - The same through a snapshot:
    `scry tui --snapshot 150x48 --keys down,right,down,down,down,right,down,down,enter`.
- Tests added (26):
  - markdown 4:
    - The fixture README's layout.
    - Every span maps to the bytes it shows, wrapped lines included, and a
      word made of several spans breaks only at spaces.
    - Tasks and blocks carry their source and parent.
    - Fences are found by the parser.
  - highlight 3.
  - render 5:
    - The fixture PNG, SVG and a Mermaid flowchart drawn through the halfblock
      path, scrolled and clipped.
    - Failures as reasons: undecodable bytes, a broken or unknown diagram, and
      input, node and edge limits.
    - Fit.
    - The runner's timeout, cancel and skipped cancelled jobs.
  - pixels 1.
  - document 6, on a controllable clock:
    - An isolated change, bursts and the maximum wait, and validation of the
      timings.
    - Destination resolution.
    - Preview rows to source, with a stale target refused.
    - Job stamps.
  - docview 6, on `TestBackend` with the halfblock path and the App's clock:
    - Temporary replacement per project, Keep open, keeping on move and from a
      second project, and with the setting off.
    - Following file refresh at 2 s quiet, a moved quiet period, the 15 s
      minimum interval and the 30 s maximum wait, never taking focus.
    - Pictures and fallbacks with reasons:
      - an external image never fetched;
      - a missing file;
      - a path outside a registered root;
      - graphics off;
      - a broken diagram.
    - An image file in Preview, and Source calling it binary.
    - Switching between Source, Preview and Diff keeps the position; Diff
      requests change with the target.
    - A lost connection marks the document stale; reconnecting rechecks after
      the resync.
  - config: the `[documents]` settings parse and are validated.
  - `tests/tui.rs` 1, daemon-backed, against a real repository:
    - A file opens as a Temporary tab, is read with its embedded image and
      watched.
    - Rewriting it on disk while the navigator has focus refreshes it by the
      timings, and focus stays.
    - Diff reads its patch against HEAD from Git.
- Sandbox: through the real daemons:
  - The README's PNG, SVG and Mermaid diagram are drawn as half blocks.
  - The external image shows its reason.
  - Diff shows the patch against HEAD.
  - Paging down reaches the diagram.
  - Daemons stopped, `app/target/tui-sandbox` removed, no processes left.
- Checks: fmt, pedantic clippy, both wasm builds, Windows clippy and build, and
  `cargo audit` pass.
  - `cargo audit`: 8 allowed warnings. Three are new unmaintained warnings,
    all from the libraries the spec names:
    - `bincode` 1 (RUSTSEC-2025-0141) and `yaml-rust` (RUSTSEC-2024-0320)
      through `syntect`;
    - `ttf-parser` (RUSTSEC-2026-0192) through `resvg`'s text.
  - `cargo test --workspace`: pass, after the route tests' default image moved
    from `debian:stable-slim` to `ubuntu:26.04` (developer's decision). The
    SVG stack (`tiny-skia`, `usvg`, `kurbo`) links glibc 2.43's `atan2f` and
    `acosf` into a `scry` built on a 2.43 host, which Debian's older glibc
    cannot load. CI builds on an older glibc and is unaffected.
- Dependencies, each at the spec's version and features:
  - `pulldown-cmark` 0.13.6 without defaults (MIT).
  - `ratatui-image` 12.0.0 with `crossterm` only (MIT).
  - `image` 0.25.10 with png, jpeg, gif and webp (MIT OR Apache-2.0).
  - `resvg` 0.50.0 with text and system fonts (Apache-2.0 OR MIT).
  - `mermaid-rs-renderer` 0.3.1 without defaults (MIT).
  - `syntect` 5.3.0 with `default-fancy` only (MIT); no Oniguruma.
  - `two-face` 0.5.3 (MIT OR Apache-2.0).
  - 112 new transitive crates. Each license has an allowed option, for example
    `tiny-skia` BSD-3-Clause, `arrayref` BSD-2-Clause, `self_cell` Apache-2.0
    OR GPL-2.0-only, and `moxcms` and `pxfm` BSD-3-Clause OR Apache-2.0.
  - `insta` was not needed: tests check `TestBackend` text directly.
- Deviations:
  - Document glue lives in `docview.rs` as `impl App`, beside `app.rs`, to keep
    that file in bounds.
  - Beyond `mod` and `link`, I/O now also happens in `fetch` (inside the link
    worker) and `render`'s runner.
  - The read that opens or rechecks a document does not start the 15 s
    minimum interval. Only a refresh, or a read that takes in waiting changes,
    does.
  - Hidden documents wait to refresh until shown.
  - Fallback notes take one row and are cut at the view's width rather than
    wrapped.
  - Image reads are capped at 16 MiB, decoded images at 64 MiB, and documents
    at 16 MiB. Past the document cap, the view says to Open in default app.
  - Mermaid: 64 KiB of input, 500 nodes, 1000 edges, 2 s and 2 at a time;
    other jobs: 5 s and 4 at a time.
  - Diffs are capped at 16 MiB and cancelled past it.
  - Graphics detection waits up to 1 s for the terminal's answer, then uses
    half blocks. Turning inline graphics off in settings skips detection.
- Developer observations added to Phase 08: below.

## Phase 05 - Editing and saving

Goal: edits made in Source or Preview save to the workspace safely.

### Tasks
- [x] Shared buffer and undo; comments, replies and checkbox edits from Preview.
- [x] Light save with the draft's starting revision; Editing draft notice on change.
- [x] Review with base, local and server texts; keep draft, take server, copy draft.
- [x] Unknown save outcomes stay pending and resolve after reconnect.
- [x] Scripted dialogs: Save as, collisions, Trash, configuration reset, backup failure.
- [x] Optional: hybrid active-line experiment, or record it as deferred. Deferred:
      Source and Preview editing had to land first and the phase stays in
      bounds; the experiment needs Preview rows that re-flow around a
      Source-styled line, which Phase 09 or the production TUI can take on.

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

### Developer observations (Phase 08)
- Typing feel in Source, and Ctrl+S, Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z delivery,
  in each terminal used (tmux and terminals with XON/XOFF may take Ctrl+S).
- The comment surface and Review's three columns are readable, including in a
  narrow Documents column.

### Evidence
- Modules added under `app/crates/scry/src/tui/`:
  - `buffer`: a `ropey` rope with byte-offset positions, grouped undo and
    redo (typing and deletes coalesce), CRLF as one character, cursor
    motions in cells with tabs as 4.
  - `editing` (`impl App`): Source typing, Preview selection, checkbox, comment
    and reply edits, Undo and Redo, Save, Review changes, the questions asked
    before closing or quitting with a draft, and the status-line hints.
  - `save`, in the connection worker:
    - The light save with the draft's starting revision, recorded first in
      the client directory's `pending.json`.
    - Lookups by operation after reconnecting, and at connect every earlier
      `file.save` record. An earlier save that stays unknown has its bytes
      kept in `<state>/saves/<op>.submitted`.
  - `scripted`: Save as, collision, Trash, configuration reset with a draft and
    backup failure, each labeled scripted and returning no effect.
  - Changed:
    - `document`: Following file and Editing draft, the buffer, server
      candidate and save state.
    - `docview`: draws from the buffer with the cursor; a read while editing
      only sets the candidate.
    - `link`: runs saves and lookups.
    - `commands`: Save, Undo and Redo enabled; new Toggle checkbox, Add comment
      here, Reply, Review changes and Scripted scenarios.
- Run: `scripts/tui-sandbox.sh`, open atlas › Changes › README.md:
  - In Preview, ↑↓ selects a row, Space toggles a task, and Enter adds a
    comment, or a reply inside a quote. Tab picks the comment's label.
  - Ctrl+K e s shows Source, where typing edits. Ctrl+Z and Ctrl+Y work in
    either view; Ctrl+S saves.
  - Rewriting the file in another terminal shows "File changed on server ·
    Review changes"; Ctrl+K f v opens Review.
  - Ctrl+K ? s lists the scripted scenarios.
- Tests added (16):
  - buffer 4: coalescing, undo and redo; CRLF and wide text; replacement
    bounds; motions.
  - editing 9 (`TestBackend`):
    - Source and Preview share one buffer and one undo history.
    - A stale Preview target, or a comment whose text moved, edits nothing.
    - Comments and replies are typed as quotes.
    - Save sends the starting revision, and only a matching generation goes
      back to Following file.
    - Conflict and Review: keep the draft, take the server text (undoable),
      copy the draft.
    - An unknown outcome is looked up after reconnecting; a save that never
      ran can be saved again.
    - Close and quit with a draft ask first; Save and close waits for the
      confirmed save.
    - Scripted dialogs produce no effect.
    - Following file refreshes as before.
  - scripted 1: every path ends saying nothing was written; Escape cancels.
  - mod 1: every scripted path's effects are run through `perform` against a
    temporary client directory, and nothing is written there.
  - `tests/tui.rs` 1, against a real daemon and a client directory under the
    temporary directory:
    - A Source edit saves.
    - A file rewritten under a draft conflicts, is not overwritten, and the
      draft survives; Review's Keep draft then saves.
    - A save sent as the daemon stops stays pending. After the daemon
      restarts, the lookup finds it never ran, and it is saved again.
    - A seeded record of an earlier save is settled from the daemon's journal
      at connect as saved.
    - No pending record is left.
  - Two Phase 02 tests now use New scratch as the unavailable command, since
    Save is available.
- Sandbox, on Linux through the real daemons, driving `scry tui` in a pty:
  - A Source edit and Ctrl+S wrote the fixture README, and the document went
    back to Following file.
  - Daemons stopped, `app/target/tui-sandbox` removed, no processes left.
- Measurements, release build, local route. A save is Ctrl+S until the
  saved outcome arrives; the record is the pending record, written
  synchronously in the worker and then removed:

  | Size | Open and lay out | Typing per key | Save | Record (size) |
  | --- | --- | --- | --- | --- |
  | 1 MiB | 53 ms | 0.05 ms | 9 ms | 2 ms (2 MiB) |
  | 4 MiB | 230 ms | 0.17 ms | 37 ms | 9 ms (8 MiB) |
  | 15 MiB | 870 ms | 1.3 ms | 128 ms | 34 ms (30 MiB) |

  - Each edit also starts a new Preview layout, cancelling the last one,
    which takes as long as the open does.
  - Before a fix, saves past the 1 MiB credit window stalled 5 s, because the
    last credit was not spent until the wait timed out. `scry`'s own
    `files.rs` upload has the same loop with a 30 s wait; fixed with a
    regression test in c82a8b6.
- Checks: fmt, pedantic clippy, `cargo test --workspace`, both wasm builds,
  Windows clippy and build, and `cargo audit` pass. `cargo audit` shows the
  same 8 allowed warnings as before.
- Dependencies: `ropey` 1.6.1 (MIT), with one new transitive crate,
  `str_indices` 0.4.4 (MIT OR Apache-2.0). `smallvec` was already in the tree.
- Deviations:
  - Editing glue lives in `editing.rs` as `impl App`, as Phase 04 did with
    `docview.rs`.
  - `save` does I/O inside the worker, as `fetch` does.
  - A Dialer gains `pending`, the client state directory; tests pass `None`
    for an in-memory store or a temporary directory.
  - A comment is typed straight into the buffer from its first character,
    after checking its target. It is not composed first. Escape leaves it,
    and Ctrl+Z undoes it.
  - Taking the server text is one undoable replacement: Ctrl+Z brings the
    draft back.
  - Save and close closes only once the save is confirmed. A failed,
    conflicting or unknown save keeps the tab open.
  - Saving while a save is under way, or while one's outcome is unknown, is
    refused with the reason. Typing goes on meanwhile.
  - New scratch stays unavailable and points to the scripted scenarios.
- Developer observations added to Phase 08: below, and under this phase.

## Phase 06 - Walkthrough guide

Goal: the developer can test every spec area from one guide.

### Tasks
- [x] Write `docs/tui-walkthrough.md`: sandbox launch and reset, then one numbered
      scenario per spec area with steps and expected results.
- [x] Gather every phase's developer observations into Phase 08's checklist.
- [x] Run the full repository checks; record results.

### Acceptance criteria
- Each scenario starts from `--reset` and names its expected result.

### Out of scope
- Fixing behavior found while writing the guide; record it for Phase 09.

### Evidence
- Files: `docs/tui-walkthrough.md` (new); this plan (Phase 06, the Phase 08
  checklist, Status). No code changed; no tests added.
- How to use: open the walkthrough and run `scripts/tui-sandbox.sh --reset`
  (Windows: `tui-sandbox.ps1 -Reset`). Each scenario starts from a reset, gives
  numbered steps through the palette, menus and mouse with the keys as
  alternatives, and names its expected result. The scenarios:
  1 Sandbox; 2 Glyph sets (2.1 first-start check and sets, 2.2 overrides and
  narrow widths); 3 Layout and discovery (3.1 navigator and Focus mode,
  3.2 palette, menus, context menus and help, 3.3 named layouts and routing,
  3.4 moving, splitting and resizing, 3.5 compact collapse, too small and
  restart); 4 Terminals and file actions (4.1 agent attention, 4.2 shell input,
  pass-through, history and quitting, 4.3 resize policy and a second instance,
  4.4 file and folder actions); 5 Documents and visual rendering (5.1 Preview,
  Source and Diff, 5.2 Temporary and Kept tabs, 5.3 Following file refresh,
  5.4 an image file); 6 Editing and saving (6.1 Preview and Source edits with
  shared undo, 6.2 changed server file and Review, 6.3 saving across a lost
  connection); 7 Scripted scenarios, labeled scripted; 8 Connection loss and
  reconnect. An appendix gives `--snapshot` checks.
- Verified against the program on Linux, through the real sandbox daemons:
  - `--reset --no-tui`, `--stop beta`, `--no-tui` restarting it and `--stop`.
  - An interactive `--reset` run in a pty: the first-start Glyph check showed,
    Enter saved `glyphs = "nerd"`, Ctrl+Q quit, and both daemons stopped.
  - Snapshots matched the guide's names and expected screens: the start
    screen and summaries; `atlas`'s Sessions, Changes and Files; the palette
    (`layout`) and the Ctrl+K root, Help and Scripted menus; the Switch layout
    picker and Shared work tabs; Focus mode hiding another project's tab;
    `Compact: Agents hidden` at 70 columns and `Terminal too small` below
    20×6; New agent here, its input attention, `y` answered, then completion
    and dismissal; New shell here opening in Terminals; Copy path and Show in
    file manager printed as host actions; beta's Open and Show disabled with
    the reason; README Preview with half-block pictures, Diff and Diff
    against…; Temporary replacement and Keep open; Split tab; a refused glyph
    override's notice; beta `Disconnected  unknown` and About.
  - Every daemon was stopped, `app/target/tui-sandbox` removed, and no
    process was left.
- Checks: fmt, pedantic clippy, `cargo test --workspace` (514 passed), both
  wasm builds, Windows clippy and build, and `cargo audit` pass. `cargo audit`
  shows the same 8 allowed warnings as before.
- Findings for Phase 09, not fixed here:
  - Go to attention focuses Attention with no item selected. Enter does
    nothing, and Dismiss attention says "select an agent or shell first",
    until ↓ or a click selects one (`attention.rs` starts `selected` as
    `None`).
  - Taken on by Phase 07. Only changed files and folders can be opened. Files lists project roots,
    and Find file lists changes and folders, so unchanged files such as
    `CHANGELOG.md`, `images/*` and `notes/ideas.md` cannot be opened. Phase
    01 deferred folder browsing to Phase 03, which gave folders context
    actions only. Spec Layout and discovery 2 says the navigator shows files.
  - There is no glyph legend and no hover naming a glyph, which the design's
    Glyph sets section describes. `Glyph::meaning` has no caller.
  - In the palette and Keyboard shortcuts, long reasons and key lists run into
    the next column with no gap. Examples: `Close view  Projects and
    Attention stay open; hide their area insteCtrl+K w c · Ctrl+W` and
    `Ctrl+K e r · Ctrl+Y · Ctrl+Shift+Z Redo`.
  - Files shows the root's absolute path, cut at the column's width
    (`/home/…/app/ta`).
  - `--snapshot --keys` presses keys before documents load, so edits cannot be
    scripted in a snapshot: typing into Source is dropped. This is a testing
    limitation; the guide says so.
- Developer observations added to Phase 08: the last seven items marked
  Phase 06. Phase 08 now holds every phase's observations, 28 in all.

## Phase 07 - Browse, find and create files

Goal: any file under a root opens, and New file here starts a file without an outside editor.

### Tasks
- [x] Files browses each root's folders on expansion through paged `file.list`,
      off the render path; every file opens.
- [x] Find file matches every file under the project's roots through
      `search.names`, alongside changes.
- [x] New file here on folders, roots and the palette: name prompt, empty draft
      in a Kept Source tab, first save in create mode.
- [x] A create against an existing entry conflicts, overwrites nothing and keeps
      the draft; a name in a missing folder is refused with the reason.
- [x] Unknown create outcomes go through the pending-operation store.
- [x] Walkthrough scenario for browsing, finding and creating; its observations
      added to Phase 08.

### Acceptance criteria
- An unchanged fixture file, such as `notes/ideas.md`, opens from the navigator
  and from Find file.
- A daemon-backed test creates a file with New file here, edits and saves it
  again, and shows a second create of that name conflicts with the file unchanged.

### Out of scope
- Creating folders (`file.mkdir` is not implemented), rename, delete, scratch documents.

### Risks / blockers
- Large folders and name indexes: page results and keep listing off the render path.

### Evidence
- Modules added: `tui/browse.rs` (folder listings kept per workspace, paged
  up to 2000 entries a folder; Find file's name search, one request in flight
  and the latest query waiting; host paths of entries) with
  `tui/browse/tests.rs`, and `tui/newfile.rs` (the New file here prompt, name
  checks, the folder check and the draft).
- Modules changed: `fetch.rs` (worker commands `List`, `Names` and `Probe`);
  `model.rs` (their updates; listings in `Workspace`, marked stale when the
  connection goes); `navigator.rs` (Files rows for folders, files and one
  dim listing note under each expanded root and folder; Enter, → and ←
  expand and collapse them); `commands.rs` (`New file here`, `Item::Entry`,
  `Needs::Folder`, context menus); `actions.rs`, `places.rs`, `app.rs`
  (the prompt overlay, finder and probe state, opening an entry);
  `document.rs`, `docview.rs` and `editing.rs` (a `new_file` draft with no
  content or watch; its first save sends `expectedRevision: null`, later
  saves replace); `palette.rs` (`replace_from`); `screen.rs`; `mod.rs`
  (module map; snapshots wait for listings, name searches and folder checks).
- How to run: `scripts/tui-sandbox.sh --reset`, then Scenario 6.4 of the
  walkthrough. Snapshots wait for listings, so
  `scry tui --snapshot 110x24 --glyphs unicode --keys down,down,ctrl+k,p,a,down,down,down,down,down,down,right`
  shows `notes`'s root listed.
- How a user reaches it:
  - Files: select a root or folder under a project's Files and press → or
    Enter (or double-click) to expand it, ← to collapse it. Enter on a file
    opens it Temporary; double-click opens it Kept.
  - Find file (Ctrl+P, Ctrl+K f o, palette `Find file`): changes and roots
    first, then name matches from `search.names` as you type.
  - New file here (Ctrl+K f h, palette `New file here`, context menu on a
    project, root or folder row): on a file or document it uses the file's
    folder; with no item, the active project's first root.
- Tests added: `browse/tests.rs` (7: paging, cap, `.git` and non-UTF-8 names,
  stale relisting; browsing and opening `/s/notes/ideas.md` from Files;
  Find file's searches, dedupe against changes and opening a match; New
  file here's refusals, missing folder, Kept Source draft, create then
  replace; a create conflict kept with Review and Keep draft; an unknown
  create looked up after reconnecting; a restored tab whose file is gone);
  `newfile.rs` (name checks); and, in `tests/tui.rs`,
  `unchanged_files_open_from_files_and_find_file_and_new_file_here_creates_once`
  against a real daemon: `notes/ideas.md` opens from Files and from Find file,
  a name in a missing folder is refused with no folder made, New file here
  creates `spec.md`, an edit replaces it, and a second create of `spec.md`
  conflicts with the file unchanged and the draft kept.
- Sandbox: a pty run drove the TUI against `--reset` fixtures: `notes`'s root
  listed, `ideas.md` opened from Files and from Find file, `drafts/spec.md`
  and `../x.md` were refused, `spec.md` was created then replaced on disk, the
  fixture agent started from the same folder, and a create of an existing
  `taken.md` said nothing was written, with the file unchanged. Quitting
  asked about the kept draft. Every daemon was stopped,
  `app/target/tui-sandbox` removed, and no process was left.
- Checks: fmt, pedantic clippy, `cargo test --workspace` (524 passed), both
  wasm builds, Windows clippy and build, and `cargo audit` pass. `cargo audit`
  shows the same 8 allowed warnings as before.
- Dependencies: none added.
- Deviations and decisions:
  - Before the draft opens, a worker checks the folder (`file.list`, limit 1)
    and the name (`file.stat`). A missing folder reopens the prompt with the
    reason; a taken name still opens the draft, saying its save will
    conflict, so the create itself is what refuses.
  - After a create conflict the draft stays a new file, and the existing file
    is read for Review (`Base · none: a new file`). Keep draft there makes
    the next Save a revision-checked replace of the reviewed file: the only
    way a new file's draft overwrites anything, and only on request.
  - Enter on a root no longer opens its context menu; it expands or collapses
    it, like a folder. Shift+F10 and right-click still give the menu.
  - Expanded folders are not saved in `tui-state.toml`; every expansion lists
    the folder again. Reconnecting and creating a file in a folder list it
    again too.
  - A folder lists at most 2000 entries, saying Find file reaches the rest;
    `.git` is not shown and names that are not UTF-8 are counted, not shown.
  - Find file's name matches come from the daemon's index, which it rebuilds
    when it is over 10 s old, so a file just created may take up to 10 s to
    match.
  - New file here on an open tab whose file cannot be read (a restored tab
    whose file was deleted) gives that tab a new file's draft. On a readable
    open file it reveals the tab instead.
  - New file here and New agent here have no folder for a session target, as
    before: they need a project, root, folder, file or document.
- Developer observations added to Phase 08: the four items marked Phase 07;
  the Phase 06 item for Scenario 5.4 now asks whether Phase 07 resolves it.

## Phase 08 - Developer testing

Goal: the developer runs the walkthrough on real terminals and platforms.

The open observations and tasks below move to the daily-use spec's hand
testing (Phase 10, from the [final review](014-tui-prototype-final-review.md)
I2). This list stays here as the one the developer works from. None is
marked passed; the daily-use spec records each result and drops those its
rework makes moot.

### Developer observations

Every phase's observations and open questions, each with the
[walkthrough](../docs/tui-walkthrough.md) scenario that exercises it. Record
each as passed, failed or not observed, with the terminal and platform.

- [ ] Phase 01 (Scenario 1): `scripts/tui-sandbox.sh` on macOS.
- [ ] Phase 01 (Scenario 1): `scripts/tui-sandbox.ps1` on Windows, including
      trailing `scry tui` options and the PowerShell fixture agent (Scenario
      4.1). Not run by an agent: no PowerShell on the Linux host.
- [ ] Phase 01 (Scenarios 2.1, 2.2): each glyph set, the first-start glyph
      check and an override, in each terminal used.
- [ ] Phase 01 (Scenario 8): `--stop beta` during a run marks beta stale,
      never zero, and leaves alpha live. Ctrl+K p r reconnects once `--no-tui`
      from another terminal restarts it.
- [ ] Phase 02 (Scenarios 3.2, 3.4): key and mouse delivery, including Ctrl+K,
      F1, Ctrl+Shift+P, Shift+F10, F6 and right-click, in each terminal used.
- [ ] Phase 02 (Scenario 3.5): a restart restores the layout, manual placement
      and explicitly closed tabs; compact collapse and restoration read well.
- [ ] Phase 03 (Scenario 4.4): Show in file manager selects the item, and Open
      uses the default app, per platform.
- [ ] Phase 03 (Scenario 4.4): Copy reaches the system clipboard locally and
      over SSH.
- [ ] Phase 03 (Scenario 4.2): a real agent CLI works in a panel, including the
      Ctrl+K Ctrl+K pass-through.
- [ ] Phase 03 (Scenario 4.2): Ctrl+Q, Ctrl+C and F1 reach the program in a
      focused terminal, so quitting from there is Ctrl+K f q (or the menu).
      Is that discoverable enough?
- [ ] Phase 03 (Scenario 4.4): the copy dialog's text can be selected with the
      terminal's own mouse (Scry releases mouse capture while it is open),
      inside tmux without `set-clipboard on`, in GNU screen and on the Linux
      console.
- [ ] Phase 03 (Scenario 4.3): a terminal opened in a small view stays its
      size, padded or clipped, until a window resize, a border drag, Resize
      split or Ctrl+K a f; with another client in control, the size applies on
      the next keys typed here. A second instance observes without resizing.
- [ ] Phase 03 (Scenario 4.2): Shift+PageUp/PageDown and the wheel scroll
      history, older rows load from the daemon as you scroll, and typing returns
      to the live screen.
- [ ] Phase 04 (Scenario 5.1): images and diagrams are readable in a
      Kitty-protocol, a Sixel and a plain terminal; About names the protocol
      detected.
- [ ] Phase 04 (Scenarios 1, 5.1): startup graphics detection neither delays
      the first screen noticeably nor leaks its replies as typed input,
      including under tmux.
- [ ] Phase 04 (Scenario 5.3): an agent or shell rewriting an open file
      refreshes it without moving focus, "Newer version available" showing
      while it waits.
- [ ] Phase 04 (Scenario 5.1): fallback reasons are readable in a narrow
      Documents column. They are cut at its width, not wrapped: is that
      acceptable?
- [ ] Phase 05 (Scenario 6.1): typing feel in Source, and Ctrl+S, Ctrl+Z,
      Ctrl+Y and Ctrl+Shift+Z delivery, in each terminal used (tmux and
      XON/XOFF may take Ctrl+S).
- [ ] Phase 05 (Scenarios 6.1, 6.2): the comment surface and Review's three
      columns are readable, including in a narrow Documents column.
- [ ] Phase 05 (Scenario 6.1): after a save, the document's own write shows
      "Newer version available" briefly until the hash-first read finds it the
      same. Is that noise?
- [ ] Phase 05 (Scenario 6.3): typing in a large (several MiB) Markdown
      document stays responsive while Preview lays it out again after each edit.
- [ ] Phase 06 (Scenario 6.3): saving while disconnected, and a save whose
      outcome is unknown, explain themselves and resolve after reconnecting.
- [ ] Phase 06 (Scenario 7): every scripted dialog reads as scripted and
      writes nothing.
- [ ] Phase 06 (Scenario 4.1): Go to attention focuses the panel with no item
      selected, so Enter and Dismiss attention say "select an agent or shell
      first" until ↓ or a click. Is that acceptable?
- [ ] Phase 06 (Scenarios 5.4, 6.4): only changed files could be opened;
      Phase 07 added browsing, name search and New file here. Does any file
      you need still not open?
- [ ] Phase 06 (Scenario 2.1): there is no glyph legend or hover naming a
      glyph. Are compact summaries understandable without one?
- [ ] Phase 06 (Scenario 3.2): long reasons and key lists in the palette and
      Keyboard shortcuts run into the next column; judge readability.
- [ ] Phase 06 (Scenarios 3.1, 3.3, 5.3): side-by-side file and agent work in
      each layout, with Focus mode, is readable and discoverable against real
      sessions (spec Acceptance 5).
- [ ] Phase 07 (Scenario 6.4): expanding roots and folders, and Find file's
      name matches, stay responsive in a large tree (thousands of files);
      `Listing…` and `searching names…` are noticed.
- [ ] Phase 07 (Scenario 6.4): the Files tree reads well: folders first, the
      ▸/▾ marks, indentation in a narrow Projects column, and the 2000-entry
      note. Should expansion be remembered across restarts?
- [ ] Phase 07 (Scenario 6.4): New file here's prompt, the missing-folder and
      `..` refusals, and the create-conflict notice and Review explain
      themselves; nothing is written before Save.
- [ ] Phase 07 (Scenario 6.4): drafting a spec with New file here and handing
      it to New agent here in the same folder works without an outside editor.
- [ ] Phase 09 (Scenarios 3.2, 6.4): Ctrl+P reaches the palette in each
      terminal used, Ghostty included, and Backspace past `>` into Find file
      and `>` back read clearly.
- [ ] Phase 09 (Scenario 5.1): `[ Source │ Preview │ Diff ]` reads as a
      control, not as text or tabs. Hover underlines a segment only where the
      terminal reports pointer motion (check tmux and remote desktop).
- [ ] Phase 09 (Scenarios 3.2, 6.1): right-click selects the row or Preview
      block and focuses its panel before the menu opens; Toggle checkbox, Add
      comment and Reply act on the clicked block. Does moving focus feel right?
- [ ] Phase 09 (Scenario 3.3): a shell's tab reads `Shell · atlas`; after `cd`
      it follows the folder only where the shell reports it (OSC 7).
- [ ] Phase 09 (Scenario 5.5): Rust and Python highlighting in Source reads
      well in each terminal's colours.
- [ ] Phase 09 (Scenarios 3.2, 6.1): keyboard disambiguation, by hand:
      `python3 -I scripts/keyprobe.py --kitty`, then scry, in Ghostty, kitty,
      foot, GNOME Terminal and under tmux (`extended-keys` on). Ctrl+Shift+Z
      redoes and Ctrl+Shift+P opens the palette where delivered; GNOME
      Terminal starts with no delay; after quitting, the shell's keys are
      normal again. `[keyboard] disambiguate = false` in `tui.toml` turns it off.
- [ ] Phase 09 (Scenario 4.2): the terminal history view's feel in Ghostty:
      Ctrl+K a h, the wheel (Ghostty keeps Shift+PageUp), PageUp/PageDown, the
      arrows and Ctrl+Home/End; Esc and typing return. Is the status-line
      `History view` mark noticed?

### Findings

2026-12-05, Ghostty 1.3.0-dev on Linux, through remote desktop from a Mac.

- Keys: Ghostty keeps Ctrl+Shift+P, Ctrl+Shift+F, Shift+PageUp/PageDown and
  Shift+Home/End; see [tui-design](../docs/tui-design.md#terminal-emulator-collisions).
  Phase 09 has the keyboard-disambiguation and history-view tasks.
- Palette: with Ctrl+Shift+P taken, the palette is hard to reach. The Ctrl+K
  root lists only categories; the palette is "/ search" in its hint line and
  Ctrl+K ? p. Wanted: Ctrl+P opens the palette, as in Fresh (its Ctrl+P
  palette opens with `>` typed for commands; deleting it gives the file
  finder), and a visible palette row in the Ctrl+K menu. Changes the spec
  (Ctrl+P is Find file).
- Liked: the focused panel's highlight and arrow.
- Documents have no scrollbars.
- Nothing can be selected in a document: no mouse or Shift selection, and no
  copy from Source or Preview.
- Switching Source, Preview and Diff was not clear; mouse clicking should
  work. The clickable strip on the document's first row (active reversed,
  others dim and underlined) did not read as controls.
- Tabs and drag and drop: tabs do not look like tabs; while dragging a tab
  only the status line names the drop target, nothing on screen; dividers
  give no sign they can be dragged or are being dragged. Fresh does all
  three better (its `view/shell/tabs.rs`, `app/tab_drag.rs`,
  `view/shell/splits.rs`; Fresh is GPL-3.0-or-later, so code may be adapted
  with its notice).
- Changes and Files are separate sections. The GPUI client (spec 007) shows
  Git status in the one Files tree with a Changed only filter, so there is
  one place to look, as Source, Preview and Diff share one panel. Separate
  sections also cost a lot of vertical space. Developer's direction: one Files
  tree with status, filtered to changed files (and possibly other filters or a
  search). Changes the spec and docs/tui-design.md (Sessions, Changes, Files
  sections).
- No overall visual design yet: the UI elements, their states and a theme
  were not chosen up front, as a framework and theme would be in a web or
  native app. Candidates: semantic style roles modelled on Fresh's theme keys,
  palettes from `ratatui-themes` (MIT), and Fresh's own themes. Draft: [Visual design](../docs/tui-design.md#visual-design),
  with open questions V1–V10 (now in questions 03).

2026-12-06, the developer's first pass through the UI, not every scenario.
"Now:" notes what the prototype does today, from the code.

Overall
- Needed throughout: horizontal and vertical scrollbars, tabs that look like
  tabs, and a mark where a dragged tab will land.
- Context menus could group their commands with separator lines.
- How do you change the panel arrangement? Now: Views and layout has Switch
  layout, Split group right and down, and Move panel to group, and a tab can
  be dragged. None of it is visible from the panels themselves.
- How do you unsplit? Now: a group left with no tabs is removed, so moving or
  closing its last tab joins it back, and Close view removes a Split tab view.
  Nothing says so.
- Tabs that do not fit the strip: no arrows or overflow. Candidates: scroll
  arrows on the strip, or a Go to tab picker (the Projects list partly does
  this).
- Split tab views have no line between them and size poorly (`ls` output
  scrolled off). Low priority for the developer; could move to a later spec.
- Right-click, Ctrl+K and the palette must act on whatever has focus: panel,
  tab, tree row. Not fully tested.
- Some right-click menus are busy and confusing. New shell here shows a
  blank line marked `>` above the shell row, also marked `>`. Now: it opens
  a profile picker even with one profile; the empty filter prompt and the
  selected row both use `>`.
- New file did not behave as expected: it should be a scratch draft until
  saved, then appear in Projects. Now: it asks for a name first and opens an
  empty draft at that path, created on the first save.
- Naming: Shell and Session are used for the same thing ("Sessions" section,
  "Agents and sessions", "End session"). Developer: use Shell, so the UI has
  Agents and Shells.
- The first-start check covers glyphs (Nerd, Unicode, ASCII). Also check that
  an image actually shows, as remote desktop or tmux may hide one even when
  detection finds a protocol. Now: graphics are detected at startup and About
  names the protocol, but the user is never asked.
- State terminal support plainly in the README, as edamame does. Preferred:
  Ghostty, iTerm2, kitty or WezTerm with `JetBrainsMono Nerd Font Mono`.
- Target setup: Nerd Font with images is the expected experience (the
  developer is the audience, and `scryned` means the client never has to run
  on a minimal host). Unicode and ASCII fallbacks are nice to have.

Projects
- Full paths take the width, and the useful part (the last folder) scrolls
  off.
- Workspaces and projects should look different, not like one explorer tree
  (Visual design, Icons).
- No way to get rid of an agent or shell for good: the exited fixture agent
  stays. Now: End session is marked "later"; closing a view leaves sessions
  running.
- Workspace and project management: right-click entries and commands to add,
  remove and rename workspaces and projects, with confirmation for removal,
  above all of a project, which affects every client. Now: the TUI has only
  Go to workspace, Reconnect, Activate project and Focus mode.
- A project with several folders, such as `~/src/cybergyre` with
  `~/src/runegrain`, or a related DTO, service and client at work. The daemon
  already holds several roots per project; the TUI cannot add one.
- Liked: double-click to open files, which avoids opening a big file by
  accident.
- One Files tree with a Changed filter, as above.

Documents
- Source, Preview and Diff are not clickable (above); right-click switches
  them, which is good.

Markdown
- Wanted: hybrid editing as in [edamame](https://github.com/mijowi/edamame)
  and [markdown-reader](https://github.com/leboiko/markdown-reader). Block
  edits (checkbox, comment, reply) cover many of the developer's uses; is
  block editing throwaway work if hybrid editing comes?
- Right-click Toggle checkbox, Add comment and Reply to comment seemed to do
  nothing. Now: they act on the block selected in Preview (arrows select one);
  right-click does not select the block under the pointer, and a refusal shows
  only as a status-line notice.
- Mermaid diagrams are large, and their white background jars against a dark
  theme. Background from the theme, or transparent; also an option to draw
  diagrams as text (markdown-reader) rather than images (edamame), which
  styles more easily.
- Markdown is one of the developer's main ways of working with agents: a
  candidate Markdown-focused spec.

Code
- The sandbox fixtures have no source code, so highlighted code was never
  seen. An ADE leaves most code editing to agents but still needs a good
  editor for small (or large) changes; completion is out of the MVP. A
  candidate code-focused spec.

Git
- A later Git-focused spec. Worktrees matter and span every folder of a
  project (`git worktree add -b <new-branch> <path> <base-branch>` per
  repository); how to show a worktree's relation to its original project is
  open; Finish merges back and removes the worktree and its project. TODO.md's
  `git.write-v1` item already describes this flow.

Agents and shells
- Fresh lists a tool's past conversations and starts a new agent from one.
  The GPUI client always reopens an agent's original conversation, not the
  most recent one, since it does not know the conversation was switched.
- Right-click on an agent should offer adding agents.
- Shell tab titles show the full path, which makes tabs unusable.
- Agents and shells need names the user can set.

Daily use as soon as possible: the developer wants to work in the TUI soon,
which needs decent UI; arrangements; workspace and project management;
attention; basic editing with syntax highlighting; agents and shells;
Markdown preview (editing in Source is enough at first); easy previews of
other formats; focus mode; file preview and follow mode; scratch files (nice
to have); and at least two styles, to prove theming.

### Tasks
- [ ] Run the walkthrough on Linux, macOS and Windows in the terminals of choice.
- [ ] Record each observation as passed, failed or not observed, with the terminal.
- [ ] Record usability findings, including layout, glyph and readability judgments.
- [x] Decide which findings Phase 09 takes on and whether any change the spec:
      [questions 03](014-tui-prototype-questions-03.md), folded 2026-12-06.

### Acceptance criteria
- Every observation has a result; nothing unobserved is marked passed.

### Notes
- A finding that changes the spec goes through a new questions file before Phase 09.

## Phase 09 - Adjustments and handoff

Goal: fix the findings the developer chose and hand off to the daily-use spec.

### Tasks
- [x] Ctrl+P opens the palette with `>` typed; deleting `>` gives Find file
      (Fresh `docs/features/command-palette.md`). Ctrl+K's root gets a Command
      palette row. Tests: Ctrl+P, the `>` toggle, the root row.
- [x] Source, Preview and Diff as a one-row segmented control, distinct from
      text and from tabs, with mouse hover and click. Test: a click switches.
- [x] Right-click selects the row or block under the pointer before the menu
      opens, so Toggle checkbox, Add comment and Reply act on it. Test.
- [x] New shell here and New agent here create directly with one profile; the
      picker's filter prompt no longer uses the selection's `>`. Tests.
- [x] Tab titles: the item's name; a terminal's adds its last folder, never
      the full path. Test.
- [x] Labels say Agent or Shell, never Session (commands, menus, navigator,
      status). Test: no visible label contains "Session".
- [x] Remove Split tab and Treat tab as: a tab holds one view; saved state
      with internal splits restores each view as its own tab. Tests.
- [x] Add a Rust and a Python file to `scripts/tui-fixtures/repo`; update the
      walkthrough.
- [x] Keyboard disambiguation ([tui-design](../docs/tui-design.md#terminal-emulator-collisions)):
      push kitty `DISAMBIGUATE_ESCAPE_CODES` after `ratatui::try_init()` and
      pop it before `ratatui::restore()` (`tui/mod.rs`), without probing, as
      Fresh's `services/terminal_modes.rs` does; a setting turns it off.
      Ctrl+Shift+Z then redoes and Ctrl+Shift+P opens the palette wherever the
      terminal delivers them. Embedded terminals still get legacy bytes
      (`terminal.rs`). Tests: CSI u Ctrl+Shift+Z resolves to Redo, legacy
      0x1A to Undo; the push and pop bytes bracket the session. By hand:
      `scripts/keyprobe.py --kitty` and scry in Ghostty, kitty, foot,
      GNOME Terminal (no delay at startup) and under tmux.
- [x] Terminal history view ([tui-design](../docs/tui-design.md#terminal-emulator-collisions)):
      a Scroll history command (Prefix and palette) puts the focused terminal
      view into a history view, marked in its status line, where
      PageUp/PageDown, the arrows and Ctrl+Home/End scroll; typing returns to
      the live screen and goes to the program; Escape returns without sending
      anything. Wheel-up and Shift+PageUp enter the same view. Per view, as in
      Fresh's scrollback mode. Tests: the command enters it, keys scroll it,
      typing and Escape leave it as described, another view keeps following.
- [x] Record chosen libraries, limitations and the protocol-next items the TUI
      needs: [Handoff](#handoff).

### Handoff

Deferred findings (Phase 08 Findings, the deferrals in both Phase 09 Evidence
blocks and the limitations below) belong to the daily-use spec, the next spec,
not yet authored. Markdown-, code- and Git-focused specs may follow it.

Libraries, as the spec chose them:

| Crate | Version | Result and caveats |
| --- | --- | --- |
| `ratatui` | 0.30.2 | Worked; navigator, menus, palette, tabs and splits are Scry's own. No scrollbars drawn yet. |
| `crossterm` | 0.29.0, `osc52` | Worked: keys, mouse, paste, OSC 52, kitty keyboard push. Its support query can wait 2 s, so the push is unprobed; skipped on Windows. |
| `toml` | 1.2.3 | Worked: `tui.toml`, layouts, client state. |
| `pulldown-cmark` | 0.13.6 | Worked; every span keeps its source range through wrapping. |
| `ratatui-image` | 12.0.0 | Worked (Kitty, Sixel, iTerm2, half blocks); detection waits up to 1 s; a picture hidden by remote desktop or tmux goes unnoticed. |
| `image` | 0.25.10 | Worked; 16 MiB read and 64 MiB decode caps. |
| `resvg` | 0.50.0 | Worked; `ttf-parser` unmaintained warning; newer glibc math symbols moved the route tests to `ubuntu:26.04`. |
| `mermaid-rs-renderer` | 0.3.1 | Worked within its limits; diagrams are large with a white background. |
| `syntect`, `two-face` | 5.3.0, 0.5.3 | Worked on the pure-Rust regex engine; `bincode` 1 and `yaml-rust` unmaintained warnings. |
| `ropey` | 1.6.1 | Worked: shared buffer and undo. |
| `frizbee` | 0.13.0 | Worked: palette and Find file. |
| `arboard`, `opener` | 3.7.0, 0.9.0 | Worked behind `host`; `opener`'s reveal pulls `zbus` (unmaintained `zvariant` warnings). |
| `insta` | — | Not added; tests compare `TestBackend` text. |

Limitations of the prototype:

- No scrollbars, no text selection or copy in documents, no hybrid Markdown
  editing; Preview edits are block edits.
- Programs that ask for the mouse do not get it; the wheel scrolls history.
- Changes and Files are separate sections. No workspace or project management,
  no adding roots, no ending or renaming agents and shells, although the
  implemented protocol has `project.put`, `root.add`, `terminal.end` and
  `terminal.rename`.
- New file asks for a name first. Scratches, Save as and Trash are scripted.
- One style, no themes, no glyph legend.
- Disambiguated Alt+Shift+punctuation reaches programs unshifted (no
  `REPORT_ALTERNATE_KEYS`).
- Find file's index can lag 10 s; a folder lists at most 2000 entries.
- Observed only in Ghostty on Linux; macOS and Windows are not observed yet.

Protocol-next items the TUI needs ([next contract](../docs/scryned-protocol-next.md)):

| Item | The TUI today | With it |
| --- | --- | --- |
| `host.open` | Open and Show disabled for remote workspaces, with the reason | Open and Show on the host, confirming executables |
| Detected launch profiles | New agent and New shell list settings profiles only | Detected agents and shells, their resume values, a copyable settings entry |
| Git program | Git reads depend on the daemon's own `PATH`; About has no Git line | About shows the resolved Git and its version |
| Deliberate resize admission | A refused resize is kept and sent with the next keys typed here | Resize takes free control in one step; passive views never resize back |
| Exact-version initialization | A mismatch is a refusal with the daemon's reason | Both versions and an update instruction |

### Acceptance criteria
- Each chosen finding is fixed with a test, or recorded as deferred with its owner.

### Evidence (part A)

Tasks 1–8 above, 2026-12-06. Tasks 9–11 are part B.

Modules changed (`app/crates/scry/src/tui/`): `commands.rs` (Ctrl+P on
Command palette, Split tab and Treat tab as removed, Agent and shell labels,
`Category::index`), `palette.rs` (mode prefix, hint note, `Search:` prompt),
`menus.rs` (Command palette row at the Ctrl+K root), `actions.rs` (palette
`>` switch, one-profile create, Preview unavailable for plain text, removed
picks), `app.rs` (pointer for hover, right-click selection, refused context
entry keeps the menu, saved split tabs normalized, wheel over document hits),
`docview.rs` (the segmented control and its unavailable reasons),
`screen.rs` (one view per tab, view hit drawn first, tab titles, hover name in
the status line, help text), `panels.rs` (`one_view_per_tab`, `stacked` read
but never written), `model.rs` (`session_name`, `session_folder`),
`navigator.rs`, `glyphs.rs`, `scripted.rs`, `attachments.rs` (labels),
`highlight.rs` (fixture test). Also `tests/tui.rs`, `docs/tui-walkthrough.md`
(new 5.5 Highlighted code; palette, right-click, one-profile and label
updates) and `scripts/tui-fixtures/repo` (`src/routes.rs`, `tools/tasks.py`,
README line); both sandbox scripts copy and commit the whole folder, so the
staged, unstaged, untracked and unpushed setup is unchanged.

Tests added or changed:
- Ctrl+P: `app::tests::ctrl_p_opens_the_palette_with_its_prompt_and_deleting_it_finds_files`,
  `without_an_active_project_the_palette_keeps_its_prompt`,
  `the_ctrl_k_root_has_a_command_palette_row`;
  `menus::tests::the_root_offers_the_command_palette_first`;
  `palette::tests::a_mode_prefix_is_ignored_when_matching`;
  `commands::tests::direct_bindings_resolve_without_clashing` and
  `menus::tests::root_arrows_move_focus_and_enter_browses_whatever_the_delay` updated.
- Segmented control: `docview::tests::the_presentation_switch_is_a_control_that_hovers_and_switches_on_click`.
- Right-click: `app::tests::right_click_selects_the_row_under_the_pointer_then_opens_its_context_actions`
  (replaces `right_click_opens_context_actions_for_the_row_without_moving_focus`),
  `editing::tests::right_click_selects_the_preview_block_so_its_menu_acts_on_it`.
- One profile and the prompt: `app::tests::with_one_profile_of_the_kind_new_here_starts_it_without_asking`,
  `new_shell_here_picks_a_profile_and_opens_the_started_shell` (three profiles; no `›` on the prompt),
  `palette::tests::the_filter_prompt_is_labeled_unlike_the_selected_row`;
  `tests/tui.rs` `an_agent_started_here_…` starts its one agent profile without a picker.
- Tab titles: `app::tests::a_terminal_tab_is_named_by_its_profile_and_last_folder_never_its_path`.
- Labels: `app::tests::no_visible_label_says_session` (registry labels, abouts and
  reasons, categories, sections, glyph meanings, help, the drawn navigator,
  a context menu, the Agents menu and notices).
- One view per tab: `panels::tests::a_saved_split_tab_opens_as_one_tab_per_view`
  (replaces `a_composite_keeps_its_views_until_the_last_closes`),
  `app::tests::a_tab_holds_one_view_and_a_saved_split_tab_restores_as_tabs`
  (replaces `composite_views_take_directional_focus_and_group_cycling_restores_the_last_view`);
  `switching_layouts_routes_whole_tabs_and_closing_never_ends_a_session` and
  `persist::tests::state_round_trips_through_a_file` updated.
- Fixtures: `highlight::tests::the_sandbox_fixtures_rust_and_python_files_highlight`.

Checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, `cargo test --workspace`, both `wasm32-unknown-unknown`
builds, the `x86_64-pc-windows-gnu` clippy and build, `cargo audit` (8
allowed warnings, no advisories) and `cargo deny check licenses` pass.

Deviations:
- A bug behind the "not clickable" finding: each view recorded its own hit
  after its contents, so it shadowed the Source, Preview and Diff segments and
  the document rows. The view's hit now goes first. Clicking a Preview row now
  selects it and clicking Source places the cursor, as Phase 05 intended; the
  wheel over those rows still scrolls.
- Right-click also focuses the clicked panel, as a click would. A refused
  context-menu entry, clicked, keeps the menu open with its reason
  (questions 03, 1: the refusal shows in the menu's place).
- Preview is unavailable for plain-text files, so the control dims it and the
  palette gives the reason; before, Preview of a text file showed Source.
- Every picker's filter is labeled `Search:`; only the selected row has `›`.
- Tab titles use the pinned label, else the profile name, else the program,
  never the reported title; the navigator rows still show the reported title
  (names, not paths, in the tree is the daily-use spec's).
- The Sessions section is renamed Agents and shells (separate Agents and Shells
  groups are the daily-use spec's); a saved `Sessions` disclosure still reads.
  The input destination says `shell` for a non-agent. Command IDs keep
  `session.*`, and `session` stays a search alias.
- Close tab stays; with one view per tab it does what Close view does
  (a candidate to drop in the daily-use spec). Saved state keeps `views` as a
  one-entry list and reads, but never writes, `stacked`.
- The status-line button still reads `F1 Palette`. The walkthrough's
  New agent here snapshot example is replaced by Ctrl+P, since with one
  profile the keys would now start an agent.
- Hover redraws with every pointer event, as every event already did; drawing
  only when the hovered target changes is left to the daily-use spec.

### Evidence (part B)

Tasks 9–11 above, 2026-12-06.

Modules changed (`app/crates/scry/src/tui/`):
- `mod.rs`: `KeyboardFlags` pushes kitty `DISAMBIGUATE_ESCAPE_CODES` after
  `ratatui::try_init()` and graphics detection, and pops it before
  `ratatui::restore()`. It writes the escape sequence itself, so tests can
  check the bytes. It pops at most once: on normal or error exit, or from a
  panic hook installed after Ratatui's, so the pop comes before Ratatui leaves
  the alternate screen. There is no support query. `disambiguates` skips it
  when the setting is off and on Windows.
- `config.rs`: `[keyboard] disambiguate = true`, the default.
- `terminal.rs`: `encode_key` keeps legacy bytes for disambiguated keys. Shift
  now uppercases a letter (Alt+Shift+A was `ESC a`), and the keypad's 5 sends
  `ESC [ E`. `Term.history` marks the history view; `follow` leaves it; the
  status line reads `History view −N: PgUp/PgDn ↑↓ Ctrl+Home/End scroll, Esc
  or typing goes live`.
- `app.rs`: `history_key` replaces `scroll_key`, for running and exited
  terminals. `enter_history` focuses the view. Wheel-up enters the history
  view, and wheel-down past its end leaves it.
- `commands.rs`, `actions.rs`: Scroll history (`session.scroll-history`,
  Ctrl+K a h, the palette, and a session's context menu). It needs the
  session's screen in a view on screen, so an exited program's history can be
  read too. 64 commands.
- `docs/tui-walkthrough.md`: Scenario 4.2 step 2 and its expectations; Scenario
  6.1's Ctrl+Shift+Z note and the setting.

Tests added or changed:
- `tui::tests::the_keyboard_push_and_pop_bracket_the_session`
- `config::tests::keyboard_disambiguation_is_on_unless_turned_off`
- `editing::tests::a_disambiguated_ctrl_shift_z_redoes_and_legacy_ctrl_z_undoes`
  (also checks that CSI u Ctrl+Shift+P opens the palette)
- `terminal::tests::disambiguated_keys_still_send_legacy_bytes`
- `app::tests::scroll_history_enters_a_history_view_that_keys_scroll_and_typing_or_escape_leave`
- `app::tests::wheel_up_puts_only_that_view_in_its_history_view_and_another_keeps_following`
- `app::tests::right_click_selects_the_row_under_the_pointer_then_opens_its_context_actions`
  is updated for Scroll history in the session menu.

Checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, `cargo test --workspace` (542 passed), both
`wasm32-unknown-unknown` builds, the `x86_64-pc-windows-gnu` clippy and build,
`cargo audit` (8 allowed warnings, no advisories) and `cargo deny check
licenses` pass.

Deviations:
- A CSI u event is built in tests as the event crossterm returns for
  `ESC [ 122 ; 6 u`, because crossterm's parser is private.
- The history view is kept on the session's `Term`. The spec allows one view
  per session per TUI instance, so this is the view's own state.
- Scroll history enters at the live screen, as Fresh's Ctrl+Space does; it
  scrolls nothing itself. In the history view, Ctrl+End reaches the live
  screen and stays in the view; Esc or a typed key leaves it.
- Outside the history view, PageUp and the arrows go to the program.
  Shift+PageDown still scrolls down.
- Ctrl+Shift+P in a focused terminal goes to the program as Ctrl+P, as every
  key but Ctrl+K does.
- Only `DISAMBIGUATE_ESCAPE_CODES` is pushed, so disambiguated
  Alt+Shift+punctuation reaches programs unshifted. Fresh also pushes
  `REPORT_ALTERNATE_KEYS`, which would fix this; that is left to the daily-use
  spec.
- No Fresh code was copied. Only its approach (push after the alternate
  screen, no probe) is followed, and the doc comment names it.

Developer observations added to Phase 08: keyboard disambiguation by hand
(keyprobe `--kitty` and scry in Ghostty, kitty, foot, GNOME Terminal, tmux),
and the history view's feel in Ghostty.

## Phase 10 - Final review fixes

Goal: close the [final review](014-tui-prototype-final-review.md) items 014
keeps, so 014 can close and hand off to the daily-use spec.

### Tasks
- [x] I1: bring `docs/tui-design.md` (key collisions, Ctrl+P and
      Ctrl+Shift+P, the "planned in Phase 09" wording) and `TODO.md` (014
      status, the key-collision entry, 015's state) in line with what shipped.
- [x] I2: move Phase 08's open observations and tasks to the daily-use spec's
      hand testing. Phase 08 and the Status line say so; `TODO.md`'s
      daily-use entry points to the list. None is marked passed.
- [x] C1: rename `Needs::Composite` (`commands.rs:172`, `actions.rs:268`) for
      what it now means, and fix the module map's "composite views"
      (`mod.rs:23`).
- [x] C2: collapse a tab to one view in memory: drop `Tab.views` and
      `Tab.focused`, `Point.view`, the per-view `close_view` arguments and the
      view counting in `guard_close`. Saved `views` and `stacked` still load,
      each view becoming its own tab. Tests: the existing restore tests pass.
- [x] C4: drop `insta` from the spec's Libraries table.
- [x] C5: the plan quotes "select an agent or shell first" (Phase 06 notes,
      Phase 08 observations).
- [x] Update the final review's markers and add its Resolution section.

### Acceptance criteria
- Every final-review item is `[x]`, `[-]` with an owner, or `[!]` with a reason.
- Every check in `AGENTS.md` passes.

### Out of scope
- T1 (split `App`), C7 (`NO_COLOR` read in `App::new`): daily-use spec.
- Any behaviour change.

### Risks / blockers
- C2 touches tab persistence; a saved state with split tabs must still load.

### Evidence

2026-12-06. One row per [final review](014-tui-prototype-final-review.md)
item this phase takes on.

| Item | Change | Test or check |
| --- | --- | --- |
| I1 | `docs/tui-design.md`: the Terminal emulator collisions section states the pushed `DISAMBIGUATE_ESCAPE_CODES`, `[keyboard] disambiguate`, never on Windows, and `REPORT_ALTERNATE_KEYS` left to the daily-use spec; Ctrl+P opens the palette with `>`, deleting `>` gives Find file, Ctrl+Shift+P is an alias; the history view is described as shipped; no "planned in Phase 09" wording. `TODO.md`: 014 status (01–07, 09, 10 done), the key-collision entry rewritten to what remains, for the daily-use spec, and 015's plan awaiting approval. | Docs only |
| I2 | Phase 08 and the Status line say its open observations and tasks move to the daily-use spec's hand testing; `TODO.md`'s daily-use entry links to [Phase 08](#phase-08---developer-testing). None is marked passed. | Docs only |
| C1 | `Needs::Composite` is `Needs::ResourceTab` (`commands.rs`, `actions.rs`); the module map row for `panels` reads "Tabs of one view each" (`mod.rs`). | `cargo test --workspace` |
| C2 | `Tab` holds one `view: Resource`; `Tab.views`, `Tab.focused`, `Tab::focused_view`, `Point.view`, the `view` of `Hit::View`, `Hit::Doc`, `Hit::Presentation` and `Shown`, `Panels::close_view` and `Panels::one_view_per_tab` are gone. `Panels::find` returns the tab. `App::close_view(tab, whole)` is `App::close_tab(tab)`; `guard_close`, `Answer::Discard`/`SaveClose` and a pending save's `close` take only the tab, and `guard_close` checks the tab's one view. `present` and `tab_target` lose their view argument. `panels.rs` reads saved tabs through a private `SavedPanels`/`SavedTab` (`#[serde(from)]`, `#[serde(into)]`): `views`, `stacked` and `focused` still load, each extra view becoming its own tab as before; a tab is written with its one view in `views`, without `focused`. | `panels::tests::a_saved_split_tab_opens_as_one_tab_per_view` (now also checks the written form reloads the same), `app::tests::a_tab_holds_one_view_and_a_saved_split_tab_restores_as_tabs` (now builds the saved split in TOML, since memory cannot hold one), `persist::tests::state_round_trips_through_a_file`, `panels::tests::closing_keeps_placement_and_moving_records_it` |
| C4 | The spec's Libraries table drops the `insta` row; no other spec text named it. | Docs only |
| C5 | Phase 06 Evidence and the Phase 08 observation quote "select an agent or shell first", as `actions.rs:161` says. | Docs only |

Checks, from `app/`: `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace` (542 passed, as
before), both `wasm32-unknown-unknown` builds, the `x86_64-pc-windows-gnu`
clippy and build, `cargo audit` (no advisories; the same 8 allowed warnings)
and `cargo deny check licenses` pass.

Deviations:
- A saved tab with an empty `views` list is now dropped on load; before, it
  loaded as a tab showing nothing.
- `guard_close` no longer counts other tabs showing the same file. Opening
  reveals an existing tab, so a file has one tab unless a hand-edited or
  split-era state put it in two; closing one of those now asks about the
  draft.
- The saved form no longer writes `focused = 0`. Earlier versions read it
  as 0 by default, so they still load the file.
- No test was added: the two restore tests and the round trip already cover
  loading `views`, `stacked` and `focused`.
