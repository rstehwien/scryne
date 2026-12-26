# Scry TUI walkthrough

A hands-on guide to `scry tui`, first built in spec 014
([spec](../specs/014-tui-prototype-spec.md), [plan](../specs/014-tui-prototype-plan.md)).
To install Scryne and start on your own projects, follow
[getting started](getting-started.md) instead; this guide runs against a
sandbox. Each scenario below covers one spec area against two throwaway sandbox
workspaces. Phase 08 of the plan lists the observations to record and points
back to these scenario numbers. Scenarios 9 and 10 cover spec 016's file and
folder operations and draft recovery
([spec](../specs/016-file-operations-spec.md), [plan](../specs/016-file-operations-plan.md)),
Scenarios 11 and 12 spec 017's themes and chrome
([spec](../specs/017-visual-design-spec.md), [plan](../specs/017-visual-design-plan.md)),
Scenario 13 spec 018's navigator
([spec](../specs/018-navigator-spec.md), [plan](../specs/018-navigator-plan.md)),
Scenario 14 spec 019's context menus, Layout button and tabs
([spec](../specs/019-arrangement-spec.md), [plan](../specs/019-arrangement-plan.md)),
Scenario 15 spec 020's editing: selection, the clipboard, find, Find in
files and scratches
([spec](../specs/020-editing-spec.md), [plan](../specs/020-editing-plan.md)),
and Scenario 16 spec 021's protocol 0.3: daemon settings, detected launch
profiles, the Git program, opening on the host, resize admission and folder
completion
([spec](../specs/021-protocol-next-spec.md), [plan](../specs/021-protocol-next-plan.md)),
Scenario 17 spec 022's getting started: the install script, versions,
`scryned service`, starting Scry and its daemon, the keyboard and image
checks, Detect profiles, and the getting-started guide followed in the
sandbox
([spec](../specs/022-getting-started-spec.md), [plan](../specs/022-getting-started-plan.md)),
and Scenario 18 spec 023's previews: data files, tables, archives, PDF and
media, binary files and the fallback
([spec](../specs/023-previews-spec.md), [plan](../specs/023-previews-plan.md)).
Terms follow [the TUI design](tui-design.md).

Every scenario starts from `--reset`, so it begins with known fixtures. A part
that continues from an earlier one, or restarts without `--reset`, says so and
runs on in the same sandbox.

## How to find commands

You never need to memorize a key. Every command can be reached these ways:

- **Palette:** press Ctrl+P (or F1, or Ctrl+Shift+P), or click the
  **Ctrl+P Palette** keycap at the right end of the status line. It opens
  with `>` typed, listing commands. Type part of a name, such as `layout` or
  `shell`, and press Enter. Backspace past the `>` and it becomes Find file;
  type `>` there to return to commands.
- **Menu:** press Ctrl+K, or click the **Ctrl+K Commands** keycap. Hints
  appear after a moment. Press a category letter, then a command letter, or
  click a category, then a command. Ctrl+K then Enter opens the menu for
  browsing with the arrow keys; its first row is **Command palette** (`/`).
- **Context menu:** right-click a row, tab, document or empty panel, or
  press Ctrl+K then `.` (or Shift+F10). Right-click focuses the panel and
  selects the row or block under the pointer first, so the menu acts on what
  you clicked. It lists at most eight commands for that item; its last row,
  **More…**, opens the palette on every command for it.
- **Layout button:** `⊞ Layout`, left of the keycaps, opens the Layout menu:
  Switch layout…, Split right, Split down, Join, Maximize and Reset layout.

Rows in menus and the palette show a command's name and its keys. The status
line says the rest: the description of the row under the pointer, or of the
selected row, and for a command that cannot run now, greyed, why. While a
menu or the palette is open, its key hints are in the status line too. The
wheel scrolls the list under the pointer, and a click runs a row or opens a
category; a click outside the list closes it.

**Help › Keyboard shortcuts** (Ctrl+K ? k) lists every command and its keys.

The steps below name the command and give its keys in parentheses. "Ctrl+K a n"
means press Ctrl+K, then `a`, then `n`. The status line always shows where
typing goes (`Input → …`). Palettes and menus show what a command will act on
(`Target: …`, or a context menu's title).

A focused terminal receives every key except Ctrl+K, including Ctrl+Q, Ctrl+C
and F1. The one exception is a selection in its view: then Ctrl+C copies it
and the program gets nothing (Scenario 15.3). With a terminal focused, use
Ctrl+K or the mouse.

## Launch the sandbox

The sandbox builds `scry` and `scryned` (debug), and sets everything up under
`app/target/tui-sandbox`. It starts two daemons there, runs `scry tui`, and
stops the daemons when the TUI exits. It never reads or changes your own
daemon, settings, workspaces, connection profiles, credentials or Trash: each
sandbox daemon's Trash is a plain folder, `alpha/trash` or `beta/trash`.

**Linux and macOS** (needs the Rust toolchain and `git`), from the repository root:

```
scripts/tui-sandbox.sh --reset
```

**Windows** (PowerShell; needs the Rust toolchain and `git`):

```
powershell -ExecutionPolicy Bypass -File scripts\tui-sandbox.ps1 -Reset
```

| `tui-sandbox.sh` | `tui-sandbox.ps1` | Effect |
| --- | --- | --- |
| `--reset` | `-Reset` | Stop the daemons and rebuild the sandbox from the fixtures |
| `--empty` | `-Empty` | The daemons, their launch profiles and the fixture folders, but no connection profiles, projects or roots (Scenarios 13.4 and 13.5); a sandbox of the other kind is rebuilt |
| `--no-tui` | `-NoTui` | Start the daemons and print the command that runs `scry tui` against them; leave them running |
| `--keep` | `-Keep` | Leave the daemons (and their agents and shells) running after the TUI exits |
| `--stop [alpha\|beta]` | `-Stop [-Only alpha\|beta]` | Stop both daemons, or one; works from another terminal while the TUI runs |
| `--dir DIR`, `--bin DIR` | `-Dir`, `-Bin` | Another sandbox directory; prebuilt binaries |
| `-- <options>` | trailing arguments | Passed to `scry tui`, such as `--glyphs unicode` |

Without `--reset`, the script reuses the sandbox as you left it. The fixtures
and client state, including `tui.toml`, `tui-state.toml` and `layouts.toml`,
stay as they were. Without `--keep`, every agent and shell ends when the TUI exits,
because its daemon stops.

**After `--reset`** the TUI opens with the first-start **Glyph check**. Pick a
row and press Enter (Scenario 2 covers it). To skip the check for one run, add
`-- --glyphs unicode`.

**Colours** follow the terminal the sandbox runs in: with no `theme` in
`tui.toml`, the TUI draws in `tokyo-night` when `COLORTERM` is `truecolor` or
`24bit` (Ghostty, kitty, WezTerm and iTerm2 set it), and otherwise in
`terminal`, the terminal's own 16 colours. Scenario 11 covers themes.

**A second TUI or a shell in the sandbox:** in another terminal, run
`scripts/tui-sandbox.sh --no-tui`. It leaves running daemons alone and prints
the environment and the `scry tui` command. The paths in this guide are under
`app/target/tui-sandbox`.

**On Windows**, use the `.ps1` switch from the table wherever a scenario gives
a `tui-sandbox.sh` option. The shell commands in the scenarios are POSIX; use
the PowerShell equivalent, such as `Add-Content README.md 'Appended line.'`.

**When you are done:** quit the TUI (Quit, Ctrl+Q, or Ctrl+K f q from a
terminal). If you used `--keep` or `--no-tui`, run `scripts/tui-sandbox.sh --stop`.

### What the sandbox holds

| Workspace | Route | Projects |
| --- | --- | --- |
| `alpha` | local | `atlas` (Git fixture repository), `notes` (a plain folder, no repository) |
| `beta` | pinned WSS on loopback, standing in for a remote workspace | `beacon` (Git fixture repository) |

- Each fixture repository (`work/<ws>/atlas`, `work/<ws>/beacon`) has:
  - `README.md` with a PNG, an SVG, an external image, a Mermaid flowchart,
    tasks, a quoted Question with a Reply, and a Rust code block;
  - `docs/design.md` with two Mermaid diagrams, a Decision and tasks;
  - an unpushed commit (`CHANGELOG.md`), a staged change (`docs/design.md`),
    an unstaged change (`README.md`) and an untracked `TODO.md`.
- `beacon` also holds `release.zip`, committed with it. `notes` holds a
  `samples` folder with one file of each kind Preview shows (Scenario 18).
- Both daemons offer two launch profiles from their `settings.toml`:
  **Shell**, and **Fixture agent**, marked as an agent. Profile detection is
  off, so no agent or shell on this machine's `PATH` is listed; Scenario
  16.2 turns it on. The fixture agent prints, asks `Continue? [y/n]`, waits
  for an answer and then finishes, reporting each state as an agent's hooks
  would; answered `n`, it reports an error and waits until ended. Resumed, its
  resume rule answers `resumed`.
- With `--empty`, the same daemons and `work/` folders, but `scry tui` starts
  with no workspaces: Scenario 13.4 adds them from the navigator's empty
  states.

## 1. Sandbox

Spec area: Sandbox; Acceptance 1.

1. Run `scripts/tui-sandbox.sh --reset` (Windows: `-Reset`).
2. Answer the Glyph check with Enter.
3. Projects lists `alpha` with `atlas` and `notes`, and `beta` with `beacon`.
   Expand `atlas` (select it and press →, or double-click it).
4. Quit (Ctrl+Q). The script prints `stopped alpha` and `stopped beta`.
5. Run `scripts/tui-sandbox.sh --reset --no-tui`, then `scripts/tui-sandbox.sh --stop`.

**Expected:**
- Step 3: `alpha` and `beta` are bands, with their route (`local`, `wss`)
  and a connected mark at the right. `atlas` and `beacon` show their branch,
  `main`, one commit ahead, and 3 changed files. Expanded, `atlas` offers New
  agent here and New shell here, then `FILES` with its filter bar and its
  folder's entries: folders first (`docs`, holding a change, `images`, `src`,
  `tools`), then `CHANGELOG.md`, `README.md  M` and `TODO.md  ?`. Scenario 13
  covers the navigator.
- Step 4: the TUI exits cleanly and the terminal is restored.
- Step 5: prints the ready message and the `scry tui` command; `--stop` stops both.
- Your own `scry` connection profiles and daemon are untouched (`scry` outside
  the sandbox shows what it showed before).
- On Windows, the same with `tui-sandbox.ps1`. Not run by the agent.

## 2. Glyph sets

Spec area: Layout and discovery 2 and 6.

### 2.1 First-start check and the three sets

1. `scripts/tui-sandbox.sh --reset`.
2. The Glyph check shows three rows: `nerd`, `unicode` and `ascii`. Choose the
   row whose marks each fill one cell with the bars lined up (↑↓ or 1–3, or
   click), then press Enter.
3. Help › Glyph check (Ctrl+K ? g) reopens it. Try each set in turn.
4. Start the fixture agent so summaries carry glyphs: select `atlas`, then
   Agents › New agent here (Ctrl+K a n), Enter.

**Expected:**
- Every mark occupies exactly one cell in each set your terminal and font can
  draw. `nerd` needs a Nerd Font Mono font. `ascii` uses words.
- Once the agent asks, `atlas`'s row counts it beside its changed files: `󰭙 1
  󰷈 3` in nerd, `? 1 ± 3` in unicode, and in words in ascii, `input 1 files
  3`, where the branch drops first to make room.
- In ascii the status line reads `Input -> …`, and breadcrumbs such as a
  context menu's title separate with `>` (`alpha > atlas`).
- The choice is saved in `app/target/tui-sandbox/client/tui.toml` and the check
  does not return on the next start without `--reset`.
- With a graphics protocol, or half blocks under truecolor, the check also
  draws a picture and asks whether it shows. In a terminal without the
  kitty keyboard protocol, the status line names the keys it cannot send.
  Scenario 17.4 covers both.

### 2.2 Overrides and narrow widths

1. Quit. Edit `app/target/tui-sandbox/client/tui.toml` to read:
   ```
   glyphs = "unicode"
   [glyph-overrides]
   changed = "Δ"
   ```
2. Run `scripts/tui-sandbox.sh` (no reset) and start the fixture agent in
   `atlas` as in 2.1.
3. Make the window narrow (about 60 columns), then wide again.

**Expected:**
- Project rows draw `Δ` for changed files (`Δ 3`).
- At about 60 columns Projects hides (`Compact: navigation hidden`) and
  comes back as the window widens, its selection where it was and inactive
  projects still collapsed.
- An override that does not fit the set (for example two cells wide) is
  refused with a notice. The set's own glyph is used instead.

## 3. Layout and discovery

Spec area: Layout and discovery 1–5.

### 3.1 Navigator and Focus mode

1. `scripts/tui-sandbox.sh --reset`.
2. Select `atlas` and expand it (→). Select `README.md` in its Files and
   press Enter.
3. Select `beacon` and activate it: right-click › Activate project (Ctrl+K p a).
4. Toggle Focus mode (Ctrl+K p f, or click `Focus mode` in the Projects
   title), then toggle it again.

**Expected:**
- Focus mode is on at start: the Projects title shows `Focus mode ◉`.
- Step 2: atlas's agents and shells (none yet: New agent here and New shell
  here), `FILES` and its tree show under it. README opens in Documents.
- Step 3: the README tab is hidden and `atlas` collapses. Only `beacon`'s
  work shows.
- Step 4: with Focus mode off (`Focus mode ○`), the README tab returns. With
  it back on, it hides again.
- The focused group's edges are heavy (`┃` `━`) and in the accent colour,
  and the status line names it after `Input →`. The command target appears
  as `Target: …` in every palette and menu.

### 3.2 Palette, menus, context menus and help

1. `scripts/tui-sandbox.sh --reset`.
2. Click **Ctrl+P Palette**, type `layout`, and look at the list. Point at
   `Close others`, then click it. Press Esc.
3. Click **Ctrl+K Commands**, then click `Views and layout`. Press Esc.
   Press Ctrl+K and wait: the hints appear after about 300 ms. Press `w`,
   then ↓.
4. Press Esc. Select `atlas` and expand it (→). Right-click `atlas` and press Esc, then
   right-click `README.md` in its Files and click **More…**.
5. Press Esc. Open Help › Keyboard shortcuts (Ctrl+K ? k) and scroll it.
6. Press Esc, then Ctrl+K then `z` (a key with no command).

**Expected:**
- Step 2: the palette's filter reads `Search: >layout` and lists Layout…
  first, then the other Views and layout commands. Each row is a command's
  name with its keys at the right (`Layout…  Ctrl+K w y`); only the
  selected row is marked `›`. The status line describes the selected row
  (`The Layout button's menu: switch, split, join, maximize or reset`) and
  then the palette's key hints. Close others is greyed; pointed at, the
  status line says why (`Projects has no other tab to close`). The click
  leaves the palette open, its reason in the status line (`Close others:
  Projects has no other tab to close`).
- Step 3: the menu shows **Command palette** (`/`), then the categories
  with their letters at the right, `f e s p a g w i ?`. The click lists
  Views and layout's commands with their letters, and pointing at one
  describes it in the status line. While Ctrl+K waits, the status line
  shows `Ctrl+K …`; `w` opens the same list, and ↓ moves its selection,
  whose description the status line shows.
- Step 4: right-click selects the row first. `atlas`'s menu, titled
  `alpha › atlas`, lists New agent here, New shell here and New file here,
  a line, New project…, Add folder…, Rename project… and Activate project,
  a line, Remove project…, a line, and More…. `README.md`'s lists Open,
  Open to the side, New file here, Rename, Copy path and Show changes, then
  Move to… and Move to Trash, then More…. More… opens the palette scoped
  `Commands › File` on README.md, listing every command on a file: Copy
  to…, Duplicate, Copy relative path and Open in default app among them.
- Step 6 reports `Ctrl+K z is not a command`, the menu closes, and nothing
  else happens.

### 3.3 Named layouts and routing

1. `scripts/tui-sandbox.sh --reset`.
2. Expand `atlas` and open `README.md` from its Files, and start a shell:
   select `atlas`, Agents › New shell here (Ctrl+K a t). The sandbox has one
   shell profile, so the shell starts without a picker.
3. Views › Switch layout… (Ctrl+K w l): choose **Agents centered**, then
   **Shared work tabs**, then **Documents centered**.

**Expected:**
- Documents centered: Attention above Projects on the left, Documents above
  Terminals in the middle, and Agents on the right. The README opens in
  Documents and the shell in Terminals.
- Shared work tabs: Agents and **Work** groups. Documents and terminals route
  to Work as tabs.
- Each switch moves whole tabs to the new layout's groups. No agent or shell
  is started or ended: atlas's shell row in Projects stays the same.
- The shell's tab is titled `Shell · atlas`: its profile and last folder,
  never a whole path.

### 3.4 Moving, splitting and resizing by mouse and keyboard

1. Continue from 3.3 (Documents centered).
2. Drag the README tab onto the Agents group. Then click **⊞ Layout** at
   the right of the status line, and Reset layout.
3. Drag the shell's tab near the right edge of Documents and release.
4. Drag the divider between Documents and Agents. Then use Views › Resize
   split (Ctrl+K w s): arrows move the dividers, Enter keeps and Esc undoes.
5. With the shell focused, use Views › Move panel to group (Ctrl+K w m) and
   choose Move to Agents.
6. Move focus: Ctrl+K then an arrow, Ctrl+K Tab (or F6 where Scry has the
   keys) to cycle groups, and Views › Focus view (Ctrl+K w f) to pick by
   name.
7. Views › Close area (Ctrl+K w h) and choose `agents`, then Show hidden
   areas (w e).

**Expected:**
- While dragging a tab, the status line says `Drop: move to …` or `Drop: split
  …`, and the zone it would land in is drawn over the group (Scenario 12.2).
- Step 2: README moves to Agents, and Documents, left empty, joins away:
  Terminals takes its column. Reset layout says `Layout reset: Documents
  centered`, brings Documents back and routes README there.
- Step 3: Documents splits, and the shell opens in a new group, `Split 1`,
  on its right; Terminals, left empty, joins away.
- Step 5: the shell moves to Agents, and `Split 1` joins away.
- Step 7: Agents closes in `atlas` (Scenario 14.4 shows it per project) and
  comes back with Show hidden areas.
- Each drag has a command that does the same: Move panel to group, Split
  right or down, Resize split.
- Moving or splitting a Temporary tab (its name in italic) makes it Kept.
- A tab holds one view: there is no Split tab or Treat tab as. A state saved
  by an earlier version with a split tab restores each view as its own tab.
- A palette or menu captures its target when it opens. Background updates
  never change the target.

### 3.5 Compact collapse, too small, and restart

1. Continue from 3.4. Narrow the window step by step to about 60 columns, then
   to about 40, then widen it again.
2. Shrink the window below 20×6.
3. Switch to Agents centered (Ctrl+K w l). Move the README tab to Agents
   (Views › Move panel to group, Ctrl+K w m), close the shell's tab with
   its `×`, then quit.
4. Run `scripts/tui-sandbox.sh` (no reset).
5. Press Ctrl+] in the Projects panel.

**Expected:**
- Step 1: areas hide in priority order and the status line names them:
  the navigator first, at about 100 columns (`Compact: navigation
  hidden`), then Agents (`Compact: navigation, Agents hidden`). The `⊞
  Layout` button gives up its place first, then the keycaps. The focused
  group never hides, and hidden areas come back as the window widens.
- Step 2: `Terminal too small: W×H; Scry needs 20×6`.
- Step 3: README moves to Agents, and the Documents group, left empty,
  joins Terminals.
- Step 4: the TUI restores Agents centered, README in Agents, the joined
  group and the closed tab's absence (`client/tui-state.toml`); the shell's
  row reads `lost`, since its daemon stopped.
- Step 5: nothing happens. Ctrl+] never exits the TUI.

## 4. Terminals and file actions

Spec area: Terminals and file actions 1–4.

### 4.1 Agent attention, from request to dismissal

1. `scripts/tui-sandbox.sh --reset`.
2. Select `atlas`; Agents › New agent here (Ctrl+K a n). The picker lists
   **Fixture agent** and, last, how to add an agent profile; press Enter.
3. Wait about 2 seconds. Then Attention › Next item needing input (Ctrl+K i n),
   or click the item in the Attention panel.
4. Type `y` and Enter in the agent's panel.
5. When it reports done, focus Attention (Ctrl+K i a), select the item (↓ or
   click), and Attention › Dismiss attention (Ctrl+K i d).

**Expected:**
- Step 2: the agent's row appears under `atlas`, and its panel opens in
  Agents, showing
  `fixture agent: reading the fixtures...`. Its footer reads
  `control free · W×H · Ctrl+K commands`.
- Step 3: Attention shows 1 with the input glyph and `alpha · atlas · Fixture
  agent`. `atlas`'s row counts it, and the agent's row ends in its input
  mark.
- Step 4: the request clears, then a completion appears (`done*`).
- Step 5: Attention displays “You’re all caught up.”

### 4.2 Shell input, pass-through, history and quitting

1. `scripts/tui-sandbox.sh --reset`. Start a shell in `atlas` (Ctrl+K a t).
2. In the shell, run `seq 1 2000`, then scroll back with Shift+PageUp and the
   mouse wheel. Type any key. Then use Agents and shells › Scroll history
   (Ctrl+K a h, or `scroll history` in the palette) and scroll with PageUp,
   PageDown, ↑↓, Ctrl+Home and Ctrl+End. Press Esc. Enter it again and type a
   key.
3. Run `stty -ixon; cat -v`. Press Ctrl+K Ctrl+K, then Ctrl+] and Ctrl+Q,
   then Enter. Press Ctrl+C.
4. Paste a multi-line text with the terminal's paste.
5. Optional: run a real agent CLI in the shell, use it, and press Ctrl+K Ctrl+K
   where it expects Ctrl+K.
6. Quit with Files › Quit from the menu (Ctrl+K f q).

**Expected:**
- Step 2: older rows load from the daemon as you scroll, and typing returns to
  the live screen. Wheel-up, Shift+PageUp and Scroll history put the view in
  its history view, whose footer reads `History view` with how far back
  it is (`History view −9`). There a cursor, one cell on the `cursor` role,
  starts on the bottom line shown, at its first column. The arrows, PageUp,
  PageDown, Ctrl+Home and Ctrl+End move it, and the view scrolls to keep it
  shown, instead of reaching the shell; Shift with them selects (Scenario
  15.3). Esc returns to the live screen and sends nothing. A typed key returns
  too and reaches the shell. Wheel-down past the end also returns. Use the
  history view where the terminal keeps Shift+PageUp for itself (Ghostty,
  GNOME Terminal, foot, WezTerm). Another terminal view keeps following its
  output.
- Step 3: `cat -v` shows `^K^]^Q`. Ctrl+C ends `cat`. The TUI does not quit,
  and no menu opens.
- Step 4: the paste arrives as one bracketed paste.
- Step 5: the agent works as in a plain terminal and receives the literal Ctrl+K.
- Step 6: the TUI quits, and the shell keeps running in the daemon until the
  sandbox stops it.

### 4.3 Resize only when you ask, and a second instance

1. `scripts/tui-sandbox.sh --reset --keep`. Start a shell in `atlas`.
2. Note the size in the shell's footer (`W×H`). Move focus around, close
   and show areas (Close area, Ctrl+K w h; Show hidden areas, w e), Maximize
   the shell's group and restore it (Ctrl+K w a, twice), and collapse by
   narrowing.
3. Resize the window. Then drag a divider, finish Resize split (Ctrl+K w s,
   Enter), and, with the shell focused, run Agents › Fit terminal to panel
   (Ctrl+K a f).
4. In a second terminal, run `scripts/tui-sandbox.sh --no-tui` and the command
   it prints, at a different window size. Open the same shell from its row
   under `atlas` (select it and press Enter).
5. In the second TUI, type into the shell, then take control (Ctrl+K a c)
   and Fit (Ctrl+K a f). Then Fit (Ctrl+K a f) in the first TUI.

**Expected:**
- Step 2 never changes the size. The view pads or clips the screen at the
  upper left.
- Step 3: each deliberate resize fits the shell once.
- Step 4: the second TUI observes the same screen at the shell's size,
  padded or scrolled, and sends no resize on attach.
- Step 5: typing in the second TUI takes control while it is free (`control
  yours`), and Take control takes it when not; its Fit sizes the shell to
  its panel. The first TUI's footer then reads `view only: another client
  has control · W×H padded` (or `clipped`). Fit there never takes the other
  client's control: it is refused, the status line says `Sized by another
  client · Take control`, and the size stays the second TUI's. A refused
  size is dropped: it is not applied when the other client lets go, and
  typing in that TUI sends no resize with the keys.
- Afterwards, run `scripts/tui-sandbox.sh --stop`.

### 4.4 File and folder actions

1. `scripts/tui-sandbox.sh --reset`.
2. Expand `atlas`. Right-click `README.md` in its Files › Copy path. Then
   right-click it › More…, and run, in turn: Copy relative path, Open in
   default app, Show in file manager (the label is Show in Finder on macOS,
   Show in Explorer on Windows).
3. Right-click `FILES` under `atlas`, and New shell here.
4. Expand `beacon`, right-click `README.md` in its Files › More…, and run
   Show in file manager.
5. Repeat Copy path in a session without a system clipboard, such as SSH, tmux
   without `set-clipboard on`, GNU screen or the Linux console.

**Expected:**
- Step 2: the absolute host path and `README.md` reach the clipboard. Open
  in default app and Show in file manager are asked of alpha's daemon,
  which opens on its host's desktop, here this machine's: the file opens in
  the default app (`Opened README.md`), and the file manager opens with the
  file selected (`Showed README.md in the file manager`). A program file is
  asked about before it is opened (Scenario 16.4).
- Step 3: a shell starts in the atlas folder, in the `atlas` project, and opens
  in Terminals.
- Step 4: beta's daemon shows the file on its own host, which for the
  sandbox is this machine: the file manager opens with beacon's
  `README.md` selected. A workspace on another machine opens there, on that
  machine's desktop; a host with no desktop session says so (Scenario
  16.4).
- Step 5: with no clipboard of its own (over SSH, or with no display), Scry
  copies through the terminal: `Copied the path through the terminal (OSC
  52)`. Where the terminal would drop OSC 52 (tmux without `set-clipboard
  on`, GNU screen, the Linux console), a copy dialog opens instead, with the
  reason (`No clipboard took the copy: GNU screen does not pass OSC 52
  copies on.`) and the text to select with the terminal's own mouse; Scry
  releases mouse capture while it is open.

## 5. Documents and visual rendering

Spec area: Documents and visual rendering 1–4.

### 5.1 Edit, Source and Diff

1. `scripts/tui-sandbox.sh --reset`.
2. Expand `atlas` and open `README.md` from its Files (select it and press
   Enter).
3. Scroll down with PageDown or the wheel to the diagram, then back up.
4. Switch with the presentation row's `Edit │ Source │ Diff` control (point
   at a segment, then click), or Edit › Source (Ctrl+K e s), Edit › Edit
   (e e) and Git › Diff (Ctrl+K g d).
5. Git › Diff against… (Ctrl+K g t): choose Staged changes, then Unstaged.
   Repeat on `docs/design.md`.
6. Views › Toggle inline graphics (Ctrl+K w i), twice.
7. Help › About (Ctrl+K ? a).

**Expected:**
- The tab reads `README.md` in italic (Temporary). Under it, the presentation
  row reads `Edit │ Source │ Diff   Following file`, with `Markdown` at its
  right when the group is wide enough. The control reads as a button group,
  not as tabs: the active segment is filled in the accent colour, the one
  under the pointer is lit and named in the status line (`Click: show Diff`),
  and an unavailable one is greyed and says why when pointed at or clicked.
- Edit shows the file formatted, with nothing open until a click or a key
  places the cursor. It draws the checkerboard PNG, the SVG and the Mermaid flowchart as
  pictures: Kitty or Sixel graphics where the terminal supports them, half
  blocks otherwise when `COLORTERM` reports truecolor. Without either, each
  shows its text and a reason (`the terminal has no graphics protocol and
  does not report truecolor`). The external image shows its alt text and a
  reason, and is never fetched. Code blocks are highlighted.
- Source shows numbered lines. Switching views keeps the cursor on its
  character and the line at the top.
- An image file or a data file has `Source │ Preview │ Diff` instead (5.4,
  Scenario 18).
- Diff reads `Diff · Saved working tree vs HEAD · read only`, with the patch
  from the daemon's Git. Staged and unstaged targets change it, and
  `docs/design.md` has a staged change.
- With graphics off, pictures become their text and a reason.
- About names the graphics protocol detected.
- In a narrow Documents column, fallback reasons are cut at the column's width.
  They are not wrapped.

### 5.2 Temporary and Kept tabs

1. `scripts/tui-sandbox.sh --reset`.
2. Expand `atlas`. Open `README.md`, then `TODO.md`, from its Files with
   Enter.
3. Files › Keep open (Ctrl+K f k). Open `docs/design.md`.
4. Double-click `README.md` in the navigator.

**Expected:**
- Step 2: `TODO.md` replaces the Temporary `README.md` tab.
- Step 3: `TODO.md` stays, and `docs/design.md` opens as a new Temporary tab.
- Step 4: README opens Kept (its name no longer italic).

### 5.3 Following file refresh

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas` and open `README.md`
   from its Files.
2. Start a shell in `atlas` and focus it. Run
   `printf '\nAppended line.\n' >> README.md`.
3. Watch the README header, then run the command again several times within a
   few seconds.
4. Run Files › Refresh now (Ctrl+K f f) on the README.

**Expected:**
- The header shows `Newer version available` while it waits. The document
  refreshes about 2 s after the last change, at most once every 15 s, and never
  later than 30 s after the first unapplied change.
- Your reading position stays. Focus stays in the shell.
- Refresh now reads at once.

### 5.4 An image file

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`, then `images` in its
   Files (select it and press →).
2. Select `checker.png` and press Enter. Point at Source in the
   presentation row, then click it.
3. Git › Diff (Ctrl+K g d).

**Expected:** Preview shows the picture. Source is unavailable: it is dim,
and pointing at it or clicking it says `Source: binary file`. Diff reads
`binary: no text to compare`. The file is unchanged, so it has no status
letter: Files and Find file open any file.

### 5.5 Highlighted code

1. `scripts/tui-sandbox.sh --reset`. Activate `atlas`.
2. Find file (Ctrl+P, Backspace), type `routes`, and open `src/routes.rs`.
3. Open `tools/tasks.py` the same way, or from `tools` in atlas's Files.
4. Point at Preview in each header.

**Expected:** each opens in Source with numbered lines and Rust or Python
syntax colours (keywords, strings, comments). Preview is dim: it renders
images and data files, and the status line says so. Diff is available, though
the files are unchanged. Typing edits them as in 6.1.

## 6. Editing and saving

Spec area: Editing and saving 1–3.

### 6.1 Editing in Edit and in Source, and shared undo

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas` and open `README.md`
   from its Files.
2. In Edit, click in the paragraph under `# Atlas`. Press ↓ until the cursor
   is past it, then ↑ back. Type a few words.
3. Scroll to Tasks. Click the box `[ ]` of `Open this file in Edit`. Click in
   the text of `Toggle this checkbox from Edit`, press Home, then → twice, and
   Space. Then right-click `Start two sandbox daemons` › Toggle checkbox
   (Ctrl+K e x).
4. Press End, then Enter, and type `One more`. Press Enter, Tab, Shift+Tab,
   then Enter again.
5. Click in the paragraph under `# Atlas` and choose Edit › Add comment here
   (Ctrl+K e c). Press Tab to change the label (Note, Question, Decision,
   Reply, none), then type a line.
6. Right-click in the `Question` quote and choose Reply to comment
   (Ctrl+K e a, or the Edit menu). Type a reply.
7. Make a questions file with New file here, `docs/plan-questions.md`, type
   `1. Which one?` and choose Add comment here. Paste several lines, a blank
   one among them, with the terminal's paste.
8. Open `docs/design.md`. In the Routes table click a cell, type, and press
   Tab, Shift+Tab and Enter.
9. Back in `README.md`, switch to Source (Ctrl+K e s) and type a few
   characters. Undo (Ctrl+Z, or Edit › Undo) back through every change, from
   Source and from Edit. Redo
   (Ctrl+Y or Ctrl+Shift+Z). Ctrl+Shift+Z redoes only where the terminal
   delivers it apart from Ctrl+Z. Scry asks for that through the kitty keyboard
   protocol (kitty, Ghostty, foot, WezTerm, recent Alacritty); `[keyboard]
   disambiguate = false` in `tui.toml` turns the request off.
10. Save (Ctrl+S, or Files › Save).

**Expected:**
- Step 2: until the click, everything is formatted. The click opens the
  paragraph: its source lines as written, the cursor's line on
  `line.current`, the cursor on the character clicked. ↓ and ↑ move by the
  rows drawn, keeping the column; what the cursor leaves is formatted again.
  Typing goes into the source, and a heading, list item, quote or blank line
  opens alone; a code block opens whole, with its fences.
- Step 3: a click on a box toggles it and leaves the cursor where it was;
  Space toggles it with the cursor on the box and types a space elsewhere.
  Right-click moves the cursor to the block under the pointer, so the menu's
  commands act on it.
- Step 4: Enter starts the next item, unchecked; Tab puts an item under the
  one above and Shift+Tab takes it out again (a numbered item becomes 1 there,
  and gets the next number back out); Enter on an empty item ends the list. In a quote Enter goes on with its `>`.
- Step 5: a quote with the cursor in it is added below the paragraph, with no
  dialog, its label selected. The status line says `Tab changes the label`
  until text is typed. The comment with its label is one undo step.
- Step 6: in a quote the menu has Reply to comment in place of Add comment
  here. The reply is a quote inside the comment's, starting `Reply: `.
- Step 7: in a file whose name contains `questions` a comment starts with
  `Decision: `; in any other it has no label. Every line pasted is in the
  quote, and one undo takes them all out. The file fits in the view, so its
  first row stays at the top throughout.
- Step 8: the cell shows its text as written, in place, and the rest of the
  table stays drawn. Tab and Shift+Tab go to the next and previous cell, and
  Enter to the row below. A typed `|` is written `\|`. Tab in the last cell
  and Enter in the last row say that rows are added in Source.
- Each change shows in both Source and Edit. The header changes to
  `Editing draft`, and a Temporary tab becomes Kept.
- Undo and redo walk one shared history across both views.
- After Save the header returns to `Following file`, the tab stays Kept, and
  the file on disk has the edits and no other change (see Git › Diff).
- Right after the save, `Newer version available` may show briefly, until the
  hash-first read finds the same text.
- Capture `46-edit` shows a paragraph, a list item, a table cell, a code
  block, an image and a comment open.

### 6.2 A changed server file and Review

1. `scripts/tui-sandbox.sh --reset`. Open `README.md` and type in Source
   without saving.
2. From a shell, append to the file:
   `printf '\nServer line.\n' >> README.md`.
3. Save (Ctrl+S).
4. Files › Review changes (Ctrl+K f v). Try `k` Keep my draft, `t` Take server
   text (then Ctrl+Z), `c` Copy draft, and Esc.
5. Close the tab with Close (Ctrl+W) while it has a draft.

**Expected:**
- Step 2: the header shows `File changed on server · Review changes`.
- Step 3: the save never overwrites the server's text. The draft stays in
  Editing draft.
- Step 4: Review shows the base, your draft and the server text side by side.
  Keep my draft makes the next save go against the server's revision. Take server
  text replaces the draft, and Ctrl+Z brings the draft back. Copy draft copies
  it. No merge is computed.
- Step 5: asks Save and close, Discard and close or Cancel. Save and close
  closes only after a confirmed save.

### 6.3 Saving across a lost connection

1. `scripts/tui-sandbox.sh --reset --keep`. Open `README.md` and type in Source.
2. In another terminal, run `scripts/tui-sandbox.sh --stop alpha`, then Save in
   the TUI.
3. Run `scripts/tui-sandbox.sh --no-tui` to restart alpha, then Projects ›
   Reconnect workspace on `alpha` (Ctrl+K p r), and Save again.
4. For an unknown outcome, make the save slow. In a shell in `atlas`, run
   `yes 'A line of text for a large file.' | head -c 12000000 > big.md`. Open
   `big.md` from atlas's Files (`?`, untracked), switch to Source, type a character, and Save. Immediately run `scripts/tui-sandbox.sh --stop alpha`.
   Then restart alpha and reconnect as in step 3.
5. Afterwards, run `scripts/tui-sandbox.sh --stop`.

**Expected:**
- Step 2: `alpha is not connected; Save when it is. The draft is kept.`
- Step 3: the save succeeds, even when Save is pressed the moment alpha is
  connected again. A revision belongs to the daemon that minted it, so the
  TUI first reads the file again from the restarted alpha (the header says
  `Save waits for the file to be read again`) and saves only if the file
  still has the bytes the draft started from. Had the file changed while
  alpha was down, the save would report the change and write nothing.
- Step 4 (timing-dependent; repeat if the save finishes first): the status
  says the connection went during the save and that it is looked up on
  reconnecting. After the reconnect, the lookup settles it: either saved, or
  it never ran and Save works again. The draft is never lost, and typing goes
  on meanwhile.
- Typing in `big.md` stays responsive in Edit too: only the blocks around
  an edit are laid out before it is drawn.

### 6.4 Browse, find and create a file

Spec area: Layout and discovery 2; Editing and saving 1 and 3. This is the
draft-a-spec-then-hand-it-to-an-agent flow, with no outside editor.

1. `scripts/tui-sandbox.sh --reset`.
2. Select `notes` and expand it (→): it has one folder, so its Files lists
   that folder's entries. Select `ideas.md` and press Enter.
3. Activate `atlas`. Find file (Ctrl+P then Backspace, or Ctrl+K f o): look at the list, then
   type `check`. Clear the query with Backspace, type `changelog`, and open
   `CHANGELOG.md` with Enter.
4. Right-click `FILES` under `atlas` › New file here (or click the `+` at the
   right of `FILES`). Type `drafts/spec.md` and press Enter. Then try
   `../x.md` and an empty name.
5. Change the name to `docs/spec.md` and press Enter. Type a few lines, such as
   `# Spec` and a sentence, and Save (Ctrl+S). Type another line and Save again.
6. Expand `docs` in atlas's Files. Right-click `docs` › New agent here
   (Ctrl+K a n), press Enter in the picker, and answer `y` when it asks. Then
   right-click `docs` › New shell here (Ctrl+K a t) and run `pwd; ls`.
7. Focus the `docs/spec.md` tab and Close (Ctrl+W). Run New file here
   from `FILES` under `atlas` again with `docs/spec.md`, type a different
   line, and Save.
8. Press Esc (Cancel). Close (Ctrl+W) and choose Discard and close. In a
   shell in `atlas`, run `cat docs/spec.md`.

**Expected:**
- Step 2: the folder's entries show folders first and then files, with
  `.git` left out. `ideas.md` opens in a Temporary tab with `Following
  file`, and `notes` becomes the active project.
- Step 3: before typing, Find file lists `atlas`'s changes and roots. Typing
  adds matching file names from the daemon, such as `images/checker.png`, after
  a moment (`searching names…` shows meanwhile). A changed file is listed once,
  as its change. `CHANGELOG.md` opens.
- Step 4: the prompt shows the folder (`In …/atlas · alpha › atlas`). `drafts`
  does not exist, so the draft opens saying Save makes `drafts` and creates
  the file; nothing is on disk until Save. `../x.md` and an empty name are
  refused with the reason before anything is sent.
- Step 5: a Kept tab opens in Edit, as the file is Markdown, with `Editing draft · new file` and an
  empty text. Nothing is on disk until the first Save, which says `Created
  spec.md`. The header returns to `Following file`, and `spec.md` appears
  under `docs` in Files with `?`, untracked. The second Save replaces the
  file.
- Step 6: the agent starts in the `atlas` project (its row shows under
  `atlas`), in the `docs` folder. The shell's `pwd` ends in `atlas/docs`, and `ls` lists
  `spec.md` beside `design.md`: the spec is there for an agent to read.
- Step 7: the draft opens with a notice that `docs/spec.md` already exists: Save
  writes nothing and offers Replace or another name. Save opens **Name in
  use** with `[ Replace ]  [ Another name… ]  [ Cancel ]` (Scenario 15.8
  follows both).
- Step 8: Cancel keeps the draft in `Editing draft`. `cat` shows the text
  from step 5, unchanged.

## 7. Scripted scenarios

Spec area: Editing and saving 4. **Scripted: these are not live.** Scry
and its protocol do not do these yet, so each is a labeled walk-through
that writes nothing. (Save as and scratches are live since spec 020:
Scenarios 15.7 and 15.8.)

1. `scripts/tui-sandbox.sh --reset`.
2. Open Help › Scripted scenarios (Ctrl+K ? s, or type `scripted` in the
   palette). Run each:
   - Restore defaults with an affected draft
   - Restore defaults when the backup fails
3. Follow every branch, including Cancel and Esc.

**Expected:**
- Each dialog is titled `Scripted scenario · …` and starts with `Scripted:
  Scry and its protocol do not do this yet. Nothing here writes a file.`
- Each path ends by saying nothing was written. `git status` in
  `work/alpha/atlas` and the files in `client/` are unchanged.

## 8. Connection loss and reconnect

Spec area: Scope (connection loss, reconnect and refusals), Layout and
discovery 2.

1. `scripts/tui-sandbox.sh --reset`. Expand `beacon` and open `README.md`
   from its Files.
2. In another terminal: `scripts/tui-sandbox.sh --stop beta` (Windows:
   `-Stop -Only beta`).
3. Look at Projects, the README tab and Help › About (Ctrl+K ? a).
4. Restart beta: `scripts/tui-sandbox.sh --no-tui`. Wait, or run Projects ›
   Reconnect workspace (Ctrl+K p r) with `beta` selected, or Reconnect all
   workspaces (Ctrl+K p c).

**Expected:**
- Step 3: `beta`'s band shows its route and connection mark as stale or
  unreachable (`wss ◌ stale ⊘` in unicode), and under it the error
  (`cannot reach wss://…: Connection refused`) and a retry countdown.
  `beacon` keeps its last counts, marked stale (`◌`), never zero. Its
  document is marked stale. `alpha` stays live and usable. About lists beta
  as `(stale)` and `remote route · disconnected`.
- Step 4: beta reconnects on its own or on Reconnect, its band back to
  `wss ●`. Its rows and the document recheck after the resync, and focus
  does not move.

## 9. File and folder operations

Spec area: 016 TUI 1–6, Between workspaces, CLI.

The commands are in Files: New folder (Ctrl+K f w), Rename (f e), Move to…
(f x), Copy to… (f y), Duplicate (f d), Move to Trash (f t) and File
operations in progress (f j). A file's or folder's context menu in Files, in
either filter, offers Rename and Move to Trash, a file's also Move to…; its
More… lists them all. The filter bar offers New file here and New folder in
the project's first folder; `FILES` stands for the project, whose menu offers
New file here and whose More… has New folder. New file here with new folders in its
name is Scenario 6.4, steps 4 and 5.

Dialogs and notices show whole host paths. Below, `…/atlas` stands for
`app/target/tui-sandbox/work/alpha/atlas` and `…/beacon` for
`app/target/tui-sandbox/work/beta/beacon`, under the repository root. A
notice too long for the status line is cut at its end, and a dialog wraps a
long path.

### 9.1 New folder

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`.
2. Right-click `FILES` under `atlas` › More… › New folder (or select it
   and press Ctrl+K f w). Type `drafts/june` and press Enter.
3. Select `drafts` in atlas's Files and press → to expand it.
4. New folder on `FILES` again with `drafts/june`. Then once more with
   `README.md`, and press Esc.

**Expected:**
- Step 2: the dialog reads `In …/atlas · alpha › atlas` and `Name:
  drafts/june`, and says that missing folders are made. The status line says
  `Made folder …/atlas/drafts/june`.
- Step 3: `drafts` is listed among atlas's folders, with `june` inside it.
- Step 4: `…/atlas/drafts/june is a folder already`. With `README.md` the
  dialog stays open with `Not done: a file is in the way at
  …/atlas/README.md; type another name`, and nothing is made.

### 9.2 Rename, with an open document following it

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas` and open `README.md`
   from its Files (select it and press Enter).
2. Right-click `README.md` in Files › Rename (Ctrl+K f e). Erase the name
   with Backspace, type `docs` and press Enter.
3. Press `n` (Another name). Erase `docs`, type `GUIDE.md` and press Enter.
4. Rename the document again (focus its tab, then Ctrl+K f e) to
   `docs/GUIDE.md`. Press Esc.

**Expected:**
- Step 2: the dialog reads `Rename …/atlas/README.md · alpha › atlas`,
  `Name: README.md` and `Open documents follow it.` `docs` is a folder, so
  **Name in use** says `A folder is already at …/atlas/docs.` and offers
  `r Replace`, `n Another name` and `Esc Cancel`. Nothing has changed yet.
- Step 3: the name dialog returns with `Not done: …/atlas/docs is taken; type
  another name`. Then `Renamed README.md to GUIDE.md`. The tab is now
  `GUIDE.md` (italic: still Temporary), still `Following file` with the same
  text, and Files lists `GUIDE.md  ?` (untracked).
- Step 4: refused with `Not done: a name only, no folders; Move to… moves it to
  another folder`.

### 9.3 Copy to…, Move to… and Replace

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas` (select it and press →).
2. Right-click `CHANGELOG.md` in its Files › More… › Copy to… (Ctrl+K f y). The
   location browser opens at the file's folder with `✓ Copy here: …/atlas`
   selected. Press ↓ to `▸ docs` and → (or Enter) to open it. `✓ Copy here:
   …/atlas/docs` is selected: press Enter.
3. Open `CHANGELOG.md` (select it and press Enter). Right-click it in Files ›
   Move to… (Ctrl+K f x), and choose `docs` as in step 2.
4. Press `r` (Replace). Then, in another terminal, run
   `printf 'Moved line.\n' >> app/target/tui-sandbox/work/alpha/atlas/docs/CHANGELOG.md`.
5. Right-click `README.md` › Move to…, press ← three times, then Esc.

**Expected:**
- Step 2: the dialog reads `Copy …/atlas/CHANGELOG.md · alpha › atlas`, then
  `To: alpha › atlas › …/atlas/docs` above the folder rows, `Name:
  CHANGELOG.md`, and `↑↓ select · → or Enter opens · ← up · Enter on ✓
  chooses`. Then `Copied CHANGELOG.md to …/atlas/docs/CHANGELOG.md`, and
  `docs` lists `CHANGELOG.md  ?`.
- Step 3: **Name in use** says `A file is already at
  …/atlas/docs/CHANGELOG.md.` and `Replace sends that file to Trash first,
  then moves this here; or type another name.`
- Step 4: `Moved CHANGELOG.md to …/atlas/docs/CHANGELOG.md; what was there went
  to Trash`. The copy from step 2 is now
  `app/target/tui-sandbox/alpha/trash/CHANGELOG.md`, and `CHANGELOG.md` is gone
  from atlas's top level. The open `CHANGELOG.md` tab followed the move: the line
  appended to `docs/CHANGELOG.md` appears in it within a few seconds.
- Step 5: ← steps up to `To: alpha › atlas › choose a folder` (the project's
  roots), then `To: alpha › choose a project`, then `To: choose a workspace`,
  which lists `alpha` and `beta`. Esc moves nothing.

### 9.4 Duplicate

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`.
2. Right-click `docs` in its Files › More… › Duplicate (Ctrl+K f d), and
   press Enter.
3. Right-click `README.md` in its Files › More… › Duplicate, and press
   Enter. Do it once more, then press Esc.

**Expected:**
- Step 2: the dialog reads `Duplicate …/atlas/docs · alpha › atlas`, `Name:
  docs copy` and `The copy goes beside it.` Then `Duplicated docs as
  …/atlas/docs copy`: `docs copy`, holding `design.md`, is listed in atlas's
  Files with `±`. Git names an untracked folder, not its files, so expanded
  it shows `design.md  ?`, and Changed draws `docs copy` as a folder with
  `design.md` under it.
- Step 3: the name offered is `README copy.md`. The second time, **Name in
  use** names `…/atlas/README copy.md`.

### 9.5 Move to Trash, Deleted on host and restore

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas` and open `TODO.md` from
   its Files.
2. Right-click `TODO.md` in Files › Move to Trash. Read the question, then
   press Esc.
3. Run Move to Trash again (Ctrl+K f t, with `TODO.md` still selected) and
   press Enter.
4. Click the TODO.md document's text and Save (Ctrl+S).

**Expected:**
- Step 2: the dialog asks `Move file TODO.md to Trash?`, names
  `…/atlas/TODO.md · alpha › atlas`, says `The host's Trash keeps it; Scry
  does not restore from Trash.` and offers `Enter Move to Trash` and `Esc
  Cancel`. Esc leaves the file.
- Step 3: `Moved file TODO.md to Trash`. The file is in
  `app/target/tui-sandbox/alpha/trash`. The tab keeps its text, and its
  header says `Deleted on host · Save (Ctrl+S) restores it`.
- Step 4: `Restored TODO.md`: the file is back in `atlas` with its text.
- The sandbox's Trash always takes what it is given, so the dialogs for a host
  with no Trash (**No Trash**, then **Delete permanently** asked again naming
  the item) cannot be reached here; the TUI's model tests draw and check them.

### 9.6 Progress and cancel

1. `scripts/tui-sandbox.sh --reset`. In another terminal, make a large folder
   in atlas:
   ```
   cd app/target/tui-sandbox/work/alpha/atlas
   mkdir bulk && for i in $(seq 1 500); do head -c 1000000 /dev/urandom > bulk/f$i.bin; done
   ```
   (PowerShell: `mkdir bulk; 1..500 | % { [IO.File]::WriteAllBytes("$PWD\bulk\f$_.bin", [byte[]]::new(1000000)) }`.)
2. Expand `atlas`. Right-click `bulk` in its Files › More… › Copy to….
   Press ← three times to `To: choose a workspace`, ↓ to `beta`, then Enter
   three times (beta, `beacon`, its folder), and Enter on `✓ Copy here:
   …/beacon`.
3. While it runs, press Esc. Then Files › File operations in progress
   (Ctrl+K f j), and press `c` (Cancel).
4. Run File operations in progress again.

**Expected:**
- Step 2: the **File operations** dialog shows `Copying bulk to …/beacon/bulk
  in another workspace` with `N of 501 · fN.bin` counting up, and offers `c
  Cancel` and `Esc Hide`.
- Step 3: Esc hides the dialog and the copy goes on; Ctrl+K f j shows it
  again. Cancel stops it before the next file: `Copying bulk to …/beacon/bulk
  in another workspace: stopped; the source is untouched, and N of its files
  arrived and stay at the destination`. atlas's `bulk` still holds all 500
  files.
- Step 4: `No file operations are running`.
- A copy or move within one workspace runs in its daemon and shows progress
  in KiB, but the fixtures copy too quickly to catch; tests cover its cancel.

### 9.7 Moving a folder to another workspace

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`, then `docs` in its
   Files, and open `design.md`.
2. Right-click `docs` in atlas's Files › More… › Move to…. Press ← three times, ↓ to
   `beta` and Enter, Enter on `beacon`, Enter on its folder, then Enter on
   `✓ Move here: …/beacon`.
3. Press `n` (Another name). Erase `docs`, type `atlas-docs` and press Enter.
4. In another terminal, run
   `printf 'Moved line.\n' >> app/target/tui-sandbox/work/beta/beacon/atlas-docs/design.md`.
   Click the `design.md` tab's text and scroll to its end (PageDown).
5. Select `beta` › `beacon` and press → to expand it.

**Expected:**
- Step 2: the browser reads `To: choose a workspace`, then `To: beta ›
  choose a project`, `To: beta › beacon › choose a folder`, and then
  beacon's folders under `‹ The project's folders`. beacon has a `docs` folder, so **Name in use** says `A folder is
  already at …/beacon/docs.` Nothing has changed.
- Step 3: `Moved docs to …/beacon/atlas-docs`. Scry read each file from alpha,
  created it in beta and checked its SHA-256, and only then deleted atlas's
  `docs` permanently: it is not in `app/target/tui-sandbox/alpha/trash`.
  `docs` is gone from atlas's Files.
- Step 4: the `design.md` tab followed the file to beta: the appended line
  is at its end, after `A staged task`.
- Step 5: beacon's Files lists `atlas-docs` with `±`, an untracked folder
  whose files show `?`. In Focus mode the
  `design.md` tab stays with atlas, the project it was opened from, so it is
  hidden while beacon is active (finding 3 in Phase 06 of the 016 plan).
- Replace instead of Another name would first send beacon's `docs` to
  `app/target/tui-sandbox/beta/trash`.

### 9.8 The same from the command line

1. `scripts/tui-sandbox.sh --reset --no-tui`. In the same terminal, from the
   repository root:
   ```
   export SCRYNE_CLIENT_DIR="$PWD/app/target/tui-sandbox/client" SCRYNE_CREDENTIAL_STORE=file \
     SCRYNED_STATE_DIR="$PWD/app/target/tui-sandbox/alpha/state" \
     SCRYNED_CONFIG="$PWD/app/target/tui-sandbox/alpha/settings.toml" \
     SCRYNED_TEST_TRASH_DIR="$PWD/app/target/tui-sandbox/alpha/trash" \
     PATH="$PWD/app/target/debug:$PATH"
   beacon="$PWD/app/target/tui-sandbox/work/beta/beacon"
   cd app/target/tui-sandbox/work/alpha/atlas
   ```
2. Within alpha:
   ```
   scry mkdir drafts/june
   scry mkdir drafts/june
   scry mv TODO.md drafts/
   scry mv drafts/TODO.md drafts/todo.md
   scry mv README.md nowhere/
   scry cp docs drafts
   scry cp -r docs drafts
   scry cp --replace docs drafts
   scry rm drafts/todo.md
   scry rm --permanent drafts/june
   ```
3. Between alpha and beta (beta's paths are absolute):
   ```
   scry cp docs "$beacon" --to-connection beta
   scry cp docs "$beacon" --to-connection beta --replace
   scry mv drafts "$beacon/" --to-connection beta
   scry mv images atlas-images --to-connection beta
   ```
4. A kept `scry edit` copy. The editor here appends a line and fails, as
   quitting vi with `:cq` after `:w` does:
   ```
   VISUAL='f() { printf "Kept edit.\n" >> "$1"; exit 1; }; f' scry edit CHANGELOG.md
   scry edit
   scry edit --resume ID
   scry edit
   ```
   with `ID` from the listing.
5. `cd` back to the repository root and run `scripts/tui-sandbox.sh --stop`.

**Expected:** each change prints the location, as `ROOT:/path` with the root's
ID, then its effect, separated by tabs, and exits 0 unless said otherwise.
- Step 2:
  - `mkdir`: `…:/drafts/june  created`, then `unchanged`.
  - `mv`: `…:/drafts/TODO.md  renamed` (into the existing folder, keeping its
    name), then `…:/drafts/todo.md  renamed`.
  - `nowhere/` is refused: `scry: nowhere/ is not an existing folder`, exit 1.
  - `cp`: `…:/drafts/docs  copied`. Again, with or without `-r`: `scry:
    drafts/docs exists (directory); --replace sends it to Trash first`, exit
    1. With `--replace`: `…:/drafts/docs  copied  replaced`, the old copy in
    `app/target/tui-sandbox/alpha/trash`.
  - `rm`: `…:/drafts/todo.md  trashed`, into alpha's Trash folder; with
    `--permanent`, `…:/drafts/june  deleted`, in no Trash.
- Step 3: the first `cp` names `…/beacon/docs` as existing and exits 1. With
  `--replace`: `…:/docs  copied  replaced`, beacon's old `docs` in
  `app/target/tui-sandbox/beta/trash`. `mv` prints `…:/drafts  moved`:
  beacon has `drafts/docs`, and atlas's `drafts` is gone and not in alpha's
  Trash. The last is refused before anything is sent: `scry: atlas-images is
  relative; give a remote daemon absolute paths`, exit 2.
- Step 4: `scry edit` says the editor exited with status 1, that nothing was
  saved, that `scry edit --resume ID` saves it and where the copy is kept, and
  exits 1. `scry edit` lists `ID`, the file's path and its age, such as `0s`.
  `--resume` prints the new revision and `written`; `CHANGELOG.md` ends with
  `Kept edit.` and the list is empty.
- An outcome the daemon cannot prove exits 3 and prints the operation ID; the
  CLI tests cover it, since the sandbox cannot make one on demand.

## 10. Draft recovery

Spec area: 016 Draft recovery 1–6; Acceptance 4.

### 10.1 A crash mid-edit, and a second instance

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`, open `README.md` from
   its Files, switch to Source (Ctrl+K e s) and type `Kept across a crash. `. Wait two
   seconds.
2. In another terminal, run `scripts/tui-sandbox.sh --no-tui` and the
   `scry tui` command it prints. Look at README.md there, then quit that TUI.
3. Kill the first `scry tui` as a crash would. In the other terminal:
   `pkill -KILL -f 'target/debug/scry tui'` (Windows:
   `Stop-Process -Name scry -Force`). This ends every `scry tui` built here.
4. In the first terminal, run `reset` (the killed TUI left the terminal as it
   had set it). Run `head -1 app/target/tui-sandbox/work/alpha/atlas/README.md`,
   then `scripts/tui-sandbox.sh` (no reset).
5. Save (Ctrl+S). Then list `app/target/tui-sandbox/client/recovery/records`.

**Expected:**
- Step 1: a record holding the draft appears in
  `client/recovery/records` within about a second of typing.
- Step 2: the second TUI's status line says `Read only here: another scry tui
  on this machine holds the drafts`, and its README.md header says
  `Following file · read only: another scry tui on this machine holds the
  drafts`, without your line.
- Step 3: the script reports `scry tui` killed and stops both daemons.
- Step 4: `head` shows `# Atlas`: nothing was saved by itself. The TUI opens
  with `Restored a draft from the last run: README.md · checked against the
  file once connected`, and the README.md tab shows your line in `Editing
  draft · restored from the last run`.
- Step 5: `Saved README.md`. The file has your line, and the records folder is
  empty.

### 10.2 A file changed while the TUI was down, and Discard

1. Do 10.1 steps 1, 3 and the `reset` of 4.
2. Change the file, then run `scripts/tui-sandbox.sh` (no reset):
   ```
   printf '\nServer line.\n' >> app/target/tui-sandbox/work/alpha/atlas/README.md
   ```
3. Save (Ctrl+S). Then Files › Review changes (Ctrl+K f v), press `k` (Keep my
   draft), and Save again.
4. Type another line and wait two seconds. Close (Ctrl+W) and press `d`
   (Discard and close). Quit (Ctrl+Q) and run `scripts/tui-sandbox.sh` again.

**Expected:**
- Step 2: the draft is restored, and the header adds `File changed on server ·
  Review changes`.
- Step 3: the first Save writes nothing: `README.md changed on the server, so
  nothing was written; your draft is kept · Review changes`. Review shows the
  base, your draft and the server text side by side, and merges nothing. After
  Keep my draft, Save says `Saved README.md`: the file has your line and not
  `Server line.`
- Step 4: Discard releases the record (`client/recovery/records` is empty),
  and the next launch restores nothing.

## 11. Themes

Spec area: 017 Themes 1–8; Acceptance 3, 4 and 6.

Themes change colours only: no scenario here moves or rewords anything on
the screen. The built-in themes are `terminal`, `tokyo-night`,
`catppuccin-latte` (light) and `high-contrast`.

### 11.1 Theme…: preview, Escape and Enter

1. From a terminal that sets `COLORTERM=truecolor` (Ghostty, kitty, WezTerm,
   iTerm2): `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Views › Theme… (Ctrl+K w t, or `theme` in the palette).
3. Press ↑ to `terminal`, then ↓ one theme at a time to `high-contrast`, then
   Esc.
4. Open Theme… again, type `latte` and press Enter.
5. Quit (Ctrl+Q). Run `cat app/target/tui-sandbox/client/tui.toml`, then
   `scripts/tui-sandbox.sh -- --glyphs unicode` (no reset).

**Expected:**
- Step 1: the TUI draws in `tokyo-night`: a dark navy background, a darker
  navigator column and strips, and blue for what is focused.
- Step 2: the **Theme** picker reads `Built-in and your themes` and lists
  `terminal`, `tokyo-night`, `catppuccin-latte` and `high-contrast`, each
  `built-in`, with `tokyo-night` selected and marked `built-in · current`.
  The status line says `the selection previews; Esc restores` before the
  picker's other key hints. The screen behind it is dimmed.
- Step 3: the whole screen redraws in each theme as the selection reaches
  it: `terminal` in your terminal's own colours, `catppuccin-latte` light,
  `high-contrast` black with orange for what is focused. No text or layout
  changes. Esc restores `tokyo-night`.
- Step 4: the screen stays in `catppuccin-latte`.
- Step 5: `tui.toml` reads `theme = "catppuccin-latte"`, and the TUI starts
  in it.

### 11.2 A user theme, an override and a broken file

1. `scripts/tui-sandbox.sh --reset --no-tui`. Then write two theme files:
   ```
   mkdir -p app/target/tui-sandbox/client/themes
   cat > app/target/tui-sandbox/client/themes/dusk.toml <<'TOML'
   extends = "tokyo-night"

   [roles]
   "border.focused" = { fg = "#ff9e64" }
   "title.focused" = { fg = "#ff9e64" }
   TOML
   printf '[roles]\n"surface" = { bg = "#000000" }\n"text.loud" = { fg = "red" }\n' \
     > app/target/tui-sandbox/client/themes/broken.toml
   ```
2. `scripts/tui-sandbox.sh -- --glyphs unicode` (no reset).
3. Open Theme… (Ctrl+K w t). Press ↓ three times, to `broken`. Then type
   `dusk` and press Enter.
4. Quit. Give the theme a role override:
   ```
   cat > app/target/tui-sandbox/client/tui.toml <<'TOML'
   [theme]
   name = "dusk"

   [theme.roles]
   "tab.active" = { fg = "#1a1b26", bg = "#9ece6a", bold = true }
   TOML
   ```
   Run `scripts/tui-sandbox.sh -- --glyphs unicode`, expand `atlas`, and
   open `README.md` from its Files.
5. Open Theme…, choose `tokyo-night` with Enter, quit, and run
   `cat app/target/tui-sandbox/client/tui.toml`.
6. Change the override's colour to one that does not exist:
   `sed -i.bak 's/#9ece6a/nope/' app/target/tui-sandbox/client/tui.toml`.
   Run `scripts/tui-sandbox.sh -- --glyphs unicode` again.

**Expected:**
- Step 2: the status line says `theme "broken" not applied:
  themes/broken.toml line 3: "text.loud" is not a role` (ending in `…`
  if the line is short). Nothing else changes.
- Step 3: after the built-in themes the picker lists `broken
  themes/broken.toml`, greyed, and `dusk  themes/dusk.toml`. With `broken`
  selected, the status line names its problem (`themes/broken.toml line 3:
  "text.loud" is not a role`, cut where it does not fit) and the screen
  keeps the theme in use. `dusk` draws as `tokyo-night` with orange focused
  edges and titles, and is kept.
- Step 4: the active tab in the focused group is green; the rest is `dusk`.
- Step 5: `[theme]` now reads `name = "tokyo-night"`; every other line,
  the override's included, is as you wrote it. The override applies to
  whichever theme is active.
- Step 6: the status line says `[theme.roles] not applied: tui.toml line 5:
  tab.active: "nope" is not a colour: …`, and the TUI draws `tokyo-night`
  without the override. The other settings still apply.

### 11.3 `COLORTERM`, `NO_COLOR` and a session's colours

1. `COLORTERM=truecolor scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
   Start a shell in `atlas` (select `atlas`, then Ctrl+K a t) and run
   `printf '\033[31mred\033[0m \033[38;5;208morange\033[0m\n'`.
2. Quit (Ctrl+K f q: the focused shell takes Ctrl+Q).
   `COLORTERM= scripts/tui-sandbox.sh -- --glyphs unicode`, and do the same.
3. Quit (Ctrl+K f q). `NO_COLOR=1 scripts/tui-sandbox.sh -- --glyphs
   unicode`. Select `atlas` and expand it (→).
4. Quit. Name a theme:
   `printf 'theme = "catppuccin-latte"\n' > app/target/tui-sandbox/client/tui.toml`.
   Run `COLORTERM= scripts/tui-sandbox.sh -- --glyphs unicode`, quit, and run
   `NO_COLOR=1 scripts/tui-sandbox.sh -- --glyphs unicode`.

**Expected:**
- Step 1: `tokyo-night`. The shell's `red` is Tokyo Night's red (`#f7768e`,
  a soft pink-red), since a session's 16 colours draw in the theme's
  terminal palette; `orange` (colour 208) passes through as it is.
- Step 2: `terminal`: chrome in your terminal's own 16 colours (the
  selected navigator row reversed in blue, the focused edges blue), and the
  shell's `red` is your terminal's own red.
- Step 3: no colour at all: the focused edges are heavy and bold, the
  selected row reversed, muted text (`Focus mode`) dim. Every mark and word
  is still there.
- Step 4: the `theme` setting wins over `COLORTERM`: `catppuccin-latte`
  draws although the terminal does not report truecolor. `NO_COLOR` wins
  over the setting: no colour again.

## 12. Chrome: panels, tabs, scrollbars and icons

Spec area: 017 Values, Chrome 1–11, Icons 1–3; Acceptance 4.

Each step that points means moving the mouse over something without
pressing a button; the terminal must report pointer motion (Phase 15 of the
017 plan lists where it does not). Make the window about 172 columns by 48
rows for 12.2 and 12.3; any size does elsewhere.

### 12.1 Panels, dividers, hover and the status line

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Look at the screen, then point at `atlas`, at the **Ctrl+K Commands**
   keycap, and at the divider right of Projects.
3. Drag that divider a few cells to the right, watching the groups before
   you release.
4. Click Documents' empty text.

**Expected:**
- Step 2: no panel has a box. Attention and Projects each have a title row
  on a strip (Attention with its count, Projects with `Focus mode`);
  Documents, Agents and Terminals name themselves at the right of their
  strips. Groups are one
  divider cell apart. The focused group, Projects, has heavy edges in the
  accent colour, joined to the light dividers with `┪` and `┠`. The
  status line reads ` Input → Projects navigator`, with the `⊞ Layout`
  button and the keycaps `Ctrl+K Commands` and `Ctrl+P Palette` at its
  right.
- Pointing lights what is under the pointer and names it in the status
  line: `atlas`'s row and its path, `Click: the commands menu, as Ctrl+K
  opens it`, and `Divider: drag left or right to resize` with the divider
  lit.
- Step 3: the groups resize as the divider moves, and the status line says
  `Resizing: release to keep the new sizes` until you release.
- Step 4: focus moves to Documents: its edges turn heavy and Projects' turn
  light. Projects' content keeps its colours: only menus, the palette and
  dialogs dim what is behind them.

### 12.2 Tabs: hover, close, drag, drop zones and overflow

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. Select `atlas` and
   activate it (Ctrl+K p a).
2. Find file (Ctrl+P, Backspace), type `README.md` and press Enter; Files ›
   Keep open (Ctrl+K f k). Do the same for `routes.rs`. Then open `TODO.md`
   with Find file, without Keep open.
3. Point at the `README.md` tab, then at its `×`.
4. Click the `routes.rs` tab, then its text, and type `x`. Point at its `●`.
5. Drag the `TODO.md` tab onto the `routes.rs` tab and release.
6. Drag the `README.md` tab over Agents: to its middle, near its right edge,
   near its bottom edge, then down onto the status line, and release there.
7. Narrow the window to about 80 columns. Click the `›` at the right end of
   Documents' strip, then the `‹` at its left.
8. Widen the window again, and click the `×` on the `TODO.md` tab.

**Expected:**
- Step 2: each tab reads `· name ×`: the file's icon, its name and a close
  button, one cell apart, on the strip. The active tab in the focused group
  is filled in the accent colour; `TODO.md`'s name is italic (Temporary).
- Step 3: the `README.md` tab lights and the status line says `README.md:
  click to show, drag to move`; its `×` gets a pill and says `Click: close
  README.md`.
- Step 4: the tab shows `●` in place of `×`: unsaved changes. Pointed at,
  the `×` returns and says `Click: close routes.rs, which has unsaved
  changes: Save, Discard or Cancel first`.
- Step 5: the strip shows an insert mark and the status line says `Drop:
  insert in Documents before routes.rs`. `TODO.md` lands there and is Kept.
- Step 6: nothing moves until the pointer is 3 cells from where you
  pressed. Over Agents a washed box shows where the tab would land: the whole
  group (`Drop: move to Agents`), its right half (`Drop: split Agents
  right`) or its bottom half (`Drop: split Agents down`). Off every group the
  status line says `Drag onto a group to move the tab there…`, and the
  release leaves the tab where it was.
- Step 7: the navigator hides (`Compact: navigation hidden`) and the tabs no
  longer fit: `‹` and `›` caps take the strip's ends, with the active tab
  shown. Pointed at, `›` says `Click: scroll the tabs right`. Each click
  scrolls one tab, and may scroll the active tab out of view; selecting a
  tab scrolls it back. A cap with nothing more that way is greyed.
- Step 8: `TODO.md` closes.

### 12.3 The presentation row and the gutter

1. `scripts/tui-sandbox.sh --reset --no-tui`. Make a file with CRLF line
   endings:
   `printf 'one\r\ntwo\r\n' > app/target/tui-sandbox/work/alpha/atlas/crlf.txt`.
2. `scripts/tui-sandbox.sh -- --glyphs unicode`, about 172 columns wide.
   Activate `atlas`. Find file (Ctrl+P, Backspace) `routes.rs`, open it, and
   press ↓ twice.
3. Point at `Preview`, then at `Diff`, then at the language chip `Rust` and
   the position `3:1`.
4. Open `crlf.txt` with Find file (`crlf`). Drag the divider between
   Documents and Agents about 20 cells to the right.
5. Narrow the window step by step to about 100 columns.

**Expected:**
- Step 2: under the tabs, the presentation row reads `≡ Source │ ◉ Preview
  │ ± Diff`, then the state (`Following file`), and at its right the
  language chip `Rust` and the cursor's `3:1`. Source's line numbers sit in
  a gutter; the cursor's line has its own shade in the RGB themes, and its
  number is brighter.
- Step 3: `Preview` is greyed; pointed at, the status line gives the reason
  (`Preview: …`). `Diff` lights and says `Click: show Diff`. The chip and the
  position are buttons too: `Click: Set language…, to highlight it as
  another syntax` and `Click: Go to line…` (Scenario 15.5 clicks them).
- Step 4: at first the row's right end shows only `Plain Text`: what does
  not fit goes, the cursor's position first. Once Documents is wider it
  reads `Plain Text   UTF-8 · CRLF   1:1`: the encoding and line ending show
  only when they are not UTF-8 and LF.
- Step 5: as Documents narrows, the row gives up, in order, the cursor's
  position, the encoding and line ending, then the chip, so that the state
  still fits. Narrower still, the navigator hides (`Compact: navigation
  hidden`) and Documents gets room back. A group too narrow for the
  segments' icons drops them too, as the default layout at 120 columns does
  (5.1).

### 12.4 Scrollbars and sideways scrolling

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. Expand `atlas`,
   open `README.md` from its Files and switch to Source (Ctrl+K e s).
2. Point at the bar in Documents' last column, below its thumb, and click
   there. Then drag the thumb back to the top.
3. A line is wider than the view, so it wraps at words. Turn that off with
   Views › Toggle word wrap (Ctrl+K w w): the bottom row holds a bar too.
   Drag its thumb to the right, then use the horizontal wheel (or a sideways swipe on
   a trackpad) over the text.
4. Click `Diff` in the presentation row and drag its bottom bar.
5. Find file `design.md`, open it, and scroll down to `Routes`.
   Drag the bar right under the table.
6. Start a shell in `atlas` (Ctrl+K a t), run `seq 1 2000`, and turn the
   wheel up over it. Then press Esc.
7. Click the **Ctrl+P Palette** keycap (the focused shell takes Ctrl+P), and
   point at the bar in the palette's right margin.

**Expected:**
- Step 1: the bar is drawn in background colours only, its thumb in the
  accent colour while Documents is focused; it shows only because the text
  is longer than the view.
- Step 2: pointed at, the track says `Scrollbar: click to page toward the
  click, drag the thumb to scroll`; the click pages down a view, and the
  thumb follows. Dragging the thumb scrolls in proportion and the status
  line says `Scrolling: drag along the bar, release to stop`.
- Step 3: wrapped, only a line's first row has its number, and ↑ and ↓ move
  by the rows shown. Unwrapped, the text scrolls sideways and the line
  numbers stay; the bar sideways is half a row tall.
- Step 4: the patch scrolls sideways under its `Diff · …` header line, which
  stays.
- Step 5: the table has its own bar on the row right under it, and scrolls
  sideways alone; the prose around it wraps and does not move.
- Step 6: the history view shows a bar over the view's last column; Esc
  returns to the live screen, which has none.
- Step 7: the palette's list is longer than it, so a bar shows in its right
  margin; its thumb says `Scrollbar: drag to scroll`. The navigator, menus,
  the palette and pickers never scroll sideways.

### 12.5 A live terminal larger than its view

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`, about 160 columns
   by 40 rows. Start a shell in `atlas` (Ctrl+K a t).
2. Drag the shell's tab into Documents' middle and release, then run Agents
   › Fit terminal to panel (Ctrl+K a f).
3. Drag the tab near the right edge of Terminals and release, splitting
   Terminals (the new group is `Split 1`).
4. Drag the bar on the view's last row to the right, and the bar in its last
   column down.
5. Fit again (Ctrl+K a f).

**Expected:**
- Step 3: the screen is larger than its new view both ways. Its footer
  reads `control free · W×H clipped: scroll, or Fit`, cut at the view's
  edge, and a bar is drawn on each axis it clips, over the view's last row
  and last column.
- Step 4: the screen scrolls sideways, then down.
- Step 5: the footer's size becomes the view's whole size, the bars' cells
  included, and no bar shows.

### 12.6 Long rows and paths

1. `scripts/tui-sandbox.sh --reset --no-tui`. Make a deep folder in notes:
   ```
   mkdir -p app/target/tui-sandbox/work/alpha/notes/a-folder-whose-name-runs-far-past-the-projects-navigator/second-level/third-level-of-nesting
   printf '# Target\n' > app/target/tui-sandbox/work/alpha/notes/a-folder-whose-name-runs-far-past-the-projects-navigator/second-level/third-level-of-nesting/a-target-file.md
   ```
2. `scripts/tui-sandbox.sh -- --glyphs unicode`, as wide as your screen
   allows. Select `notes` and expand it (→). Point at the long folder's row
   in its Files.
3. Find file (Ctrl+P, Backspace), type `a-target-file`, and point at the row.
   Then widen the window as far as it goes and point at the row again.

**Expected:**
- Step 2: the row ends in `…` at the navigator's edge. Pointed at, the
  status line names it whole (`▸ a-folder-whose-name-runs-far-past-the-projects-navigator`).
- Step 3: the row's path is cut at its start and keeps its end:
  `· …/second-level/third-level-of-nesting/a-target-file.md`. Selected or
  pointed at, the status line names the path after the finder's target, cut
  at its start there too while it does not fit (about 250 columns are not
  enough beside the sandbox's long target); at about 300 columns it names
  the whole path.

### 12.7 Icons and Glyph check

Needs a Nerd Font Mono font, such as `JetBrainsMono Nerd Font Mono`.

1. `scripts/tui-sandbox.sh --reset`. Glyph check opens.
2. Press `1` and Enter (nerd).
3. Expand `atlas` and open `README.md` from its Files.
4. Find file (Ctrl+P, Backspace) and type `routes`.
5. Help › Glyph check (Ctrl+K ? g), choose `unicode`, and look again.

**Expected:**
- Step 1: under each set's status marks is a second row of chrome icons:
  the workspace by route (local, remote, container), project, branch, open
  folder, Source, Preview, Diff, close, modified, filter, search, history
  and plus (`|▣|▣|▣|◇|⎇|▾|≡|◉|±|×|●|⌕|⌕|↺|+|` in unicode, `# # # * @ v {} o
  +- x + = / << +` in ascii). Below, `File types in nerd` shows three rows of file-type
  icons. Every icon fills one cell and the bars line up.
- Step 3: in nerd, Files rows carry their file type's icon (the Markdown
  mark on `README.md`), folders a folder and an expanded folder an open
  folder; the band its route's icon, `atlas` the project icon and its branch
  the branch icon; the tab carries its icon and a nerd close mark, and the
  presentation row its segments' icons.
- Step 4: Find file's rows carry the same icons.
- Step 5: in unicode every file carries the generic mark `·`, as in
  `· README.md`.

## 13. Navigator: workspaces, projects, agents, shells and files

Spec area: 018 Structure, Files tree, Management, Empty states; Acceptance
1–5 ([spec](../specs/018-navigator-spec.md), [plan](../specs/018-navigator-plan.md)).

The navigator is an accordion: a workspace is a band, a project a
sub-header, and under a project its Agents, Shells and Files groups. Only
Files is an indented tree. Each scenario starts past the Glyph check with
`-- --glyphs unicode`, so the marks below are the `unicode` set's. Rows name
files, folders and sessions, never paths; the status line names the
selected or pointed-at row's whole path, cut at its start while it does not
fit.

### 13.1 Bands, projects and groups

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and expand it (→).
3. Select `+ New agent here` and press Enter. Press Enter again.
4. Click `atlas`'s row, then Agents › New shell here (Ctrl+K a t).
5. Click `atlas`'s row, then New agent here (Ctrl+K a n) and Enter. Click
   `atlas`'s row again and New shell here (Ctrl+K a t).
6. Click the `+` at the right end of the `SHELLS` row.
7. Click a `❯ Shell` row.
8. Click `Focus mode ◉`, then select `beacon` and expand it (→). Click
   `Focus mode ○`.

**Expected:**
- Step 1: the title row reads `Projects` with `Focus mode ◉` at its right.
  Each workspace is a band across the panel: `▣ alpha` with `local ●` at its
  right, and `▣ beta` with `wss ●` (the route, then `●` connected). Under
  each, its projects are sub-headers, collapsed: `▸ ◇ atlas  main ↑1` with
  `± 3` at the right (the branch, one commit ahead, and three changed
  files), `▸ ◇ notes` (a folder with no repository, so no branch), and
  `▸ ◇ beacon  main ↑1  ± 3`.
- Step 2: `atlas` shows `▾`. It has no agents or shells yet, so it offers
  `+ New agent here` and `+ New shell here`. (A project with scratches has a
  `SCRATCH` group next, Scenario 15.7; the sandbox starts with none.) Then
  `FILES` with a `+` at its
  right, the filter bar `All │ Changed   ⌕ filter`, atlas's folder's
  entries (Scenario 13.2) and `+ Add folder…` last.
- Step 3: the picker lists `Fixture agent` and, last, `Add an agent`, whose
  detail reads `Edit workspace settings…: a profile with agent = true in`
  alpha's settings file, whose path keeps its end where it does not fit;
  Enter on it would open that file (Scenario 16.2). Enter starts the fixture agent: its row,
  `◆ Fixture agent  atlas  ↻`, stands where the `AGENTS` label would, one
  step under the project, with no label above it: it is the group's only
  row. The two offers are gone. Soon the row ends in `? input`, and `atlas`
  counts it: `? 1 ± 3`.
- Step 4: the shell starts without a picker (the sandbox has one shell
  profile) and its row, `❯ Shell  atlas  ↻`, likewise stands in the
  `SHELLS` label's place, below the agent's.
- Step 5: with two rows each, the groups draw their labels, `AGENTS` and
  `SHELLS`, each with a `+` at its right, and the rows indent one step
  under them. Each row shows the last folder it runs in, `atlas`, after
  its name when it fits.
- Step 6: pointing at the `+` says `Click: New shell here in atlas` in the
  status line; the click starts a third shell.
- Step 7: the status line names where the selected shell runs, its whole
  path cut at its start (`…/work/alpha/atlas`).
- Step 8: the toggle reads `Focus mode ○` and the status line `Focus mode
  off`; `beacon` expands while `atlas` stays expanded. Turned on again
  (`Focus mode ◉`), only the active project, `beacon`, stays expanded, and
  atlas's agent and shell tabs hide.

### 13.2 The Files tree

1. `scripts/tui-sandbox.sh --reset --no-tui`. Add a hidden file, an ignored
   file, a deleted file and a folder of 2005 files to atlas:
   ```
   cd app/target/tui-sandbox/work/alpha/atlas
   printf 'KEY=1\n' > .env && printf '*.log\n' > .gitignore && printf 'built\n' > build.log
   rm tools/tasks.py
   mkdir many && for i in $(seq -w 1 2005); do : > many/f$i.md; done
   git add many && git commit -q -m 'Many files' -- many
   cd -
   ```
2. `scripts/tui-sandbox.sh -- --glyphs unicode`. Select `atlas` and activate
   it (Ctrl+K p a).
3. Select `docs` and expand it (→). Open `design.md` (Enter), then
   `CHANGELOG.md`.
4. Select `many` and expand it (→). Press End.
5. Quit (Ctrl+Q). Run `scripts/tui-sandbox.sh -- --glyphs unicode` (no
   reset).
6. Find file (Ctrl+P, Backspace), type `f2005` and press Enter.

**Expected:**
- Step 2: atlas's one folder lists its entries at the top of Files, with no
  row of its own: folders first, then files, each by name ignoring case:
  `▸ docs  ±`, `▸ images`, `▸ many`, `▸ src`, `▸ tools  ±`, then
  `· .env  ?`, `· .gitignore  ?`, `· build.log  !`, `· CHANGELOG.md`,
  `· README.md  M`, `· TODO.md  ?`. A folder holding a change shows `±`;
  `tools` holds the deleted `tasks.py`, which only Changed lists (13.3).
  `.env` and `.gitignore` are hidden, drawn in muted text, and `build.log`
  is ignored, its name in the ignored colour with `!` at the right.
  `atlas` reads `main ↑2` and `± 6`.
- Step 3: `▾ docs` lists `· design.md  M`. Both files open, changed or not.
- Step 4: `many` lists `f0001.md` to `f2000.md`, then `5 more entries; Find
  file reaches them` (cut at the navigator's edge; pointing at it names it
  whole).
- Step 5: `atlas` is expanded, with `docs` and `many` still expanded.
- Step 6: `many/f2005.md` opens.

### 13.3 The filter bar

1. Do 13.2 steps 1 and 2.
2. Click `Changed` in the filter bar.
3. Select `tasks.py` and press Enter.
4. Click `All`. Click `⌕ filter` and type `route`.
5. Press Esc. Files › Show hidden files (Ctrl+K f i), then look at the
   files.
6. Select `beacon` and Git › Show changes (Ctrl+K g c).
7. Activate `atlas` (Ctrl+K p a), click `⌕ filter` and type `read`. Quit
   (Ctrl+Q) and run `scripts/tui-sandbox.sh -- --glyphs unicode` (no
   reset). Click `⌕ read` and press Esc.

**Expected:**
- Step 2: Changed shows only changed files and the folders above them,
  expanded: `▾ docs` with `design.md  M`, `▾ tools` with `tasks.py  D`,
  then `.env`, `.gitignore`, `README.md` and `TODO.md`. The `Changed`
  segment is the active one.
- Step 3: the deleted file opens in Diff, as its last committed text
  removed (`deleted file mode 100644`).
- Step 4: All lists the tree again. The name filter shows the files whose
  name holds `route`, and the folders above them, expanded: `▾ images` with
  `routes.svg` and `▾ src` with `routes.rs`.
- Step 5: Esc clears the filter. Show hidden files is on by default; turned
  off, the status line says `Hidden files not shown in atlas's Files` and
  `.env` and `.gitignore` are no longer drawn. The filter bar's right-click
  menu holds the same toggle beside Show all files, Show changes, New file
  here and New folder.
- Step 6: beacon activates and expands, its filter bar selected on
  Changed: `▾ docs` with `design.md  M`, `README.md  M` and `TODO.md  ?`.
- Step 7: after the restart, atlas's filter bar still reads `⌕ read` with
  only `README.md  M` under it. Esc clears it, and `.env` and `.gitignore`
  stay hidden.

### 13.4 From an empty sandbox to a running shell

1. `scripts/tui-sandbox.sh --reset --empty -- --glyphs unicode`.
2. Click `Connect to this machine`.
3. Click `+ New project…`. Type `atlas`, press Tab, and type the full path
   of the sandbox's `work/alpha/atlas` (from the repository root,
   `$PWD/app/target/tui-sandbox/work/alpha/atlas`). Press Enter.
4. Click `+ New shell here`, and in the shell run `pwd`.

**Expected:**
- Step 1: the Glyph check is skipped and Projects reads `No workspaces.`,
  explains that a workspace is a `scryned` daemon on this machine, in a
  container or on a remote host, and offers `+ Add workspace…` and, since
  the sandbox's alpha daemon answers, `+ Connect to this machine`.
- Step 2: asks nothing: `Added workspace local`. Its band, `▣ local` with
  `local ●`, shows `No projects` and `+ New project…`.
- Step 3: the dialog says `In workspace local, for every client`, and the
  folder field `a folder on local's host; ~ is its home`. Enter registers
  the folder and makes the project (`Created project atlas in local with
  …`): `▾ ◇ atlas  main ↑1` with `+ New agent here`, `+ New shell here` and
  its Files.
- Step 4: the shell starts in atlas's folder: `pwd` prints it. The offers
  give way to the shell's row.

### 13.5 Add workspace… on each route

1. `scripts/tui-sandbox.sh --reset --empty --no-tui`. Besides the `scry
   tui` command it prints beta's URL, workspace ID and pin, and the command
   that mints beta's token. Run that command and keep the secret it prints.
2. `scripts/tui-sandbox.sh --empty -- --glyphs unicode` (no reset). Click
   `+ Add workspace…`.
3. Press → to step through the routes: SSH host, Podman, Docker, WSS URL.
   On WSS URL press Tab and type the URL, Tab and the workspace ID, Tab and
   the pin (with its `sha256:`), Tab and `wrong` as the token secret. Press
   Enter.
4. The token secret keeps the focus: erase `wrong` with Backspace, type or
   paste the secret from step 1, and press Enter.
5. Add workspace… (Ctrl+K p n). Press → to SSH host, then Tab, type
   `nobody@nosuch.invalid` and press Enter. Press Esc.
6. Add workspace… (Ctrl+K p n) again, stay on This machine, and press Enter.

**Expected:**
- Step 2: the dialog opens on `This machine`, its name `local`, saying it
  `Starts this machine's daemon if none runs and mints a token for it; asks
  nothing.`
- Step 3: each route shows its own fields: SSH host a destination
  (`user@host`), the remote `scry` and a name; Podman and Docker the
  container's name, the remote `scry` and a name; WSS URL the URL, workspace
  ID, `Pin or CA`, a masked `Token secret` and a name, which follows the
  URL's host (`127.0.0.1`) until the name is edited: erased with Backspace,
  it stays empty, and what is typed replaces it. The wrong secret returns to
  the dialog with `Not added: Authentication failed`, every field kept.
- Step 4: `▣ 127.0.0.1` appears with `wss ●`, `No projects` and `+ New
  project…`; the status line says `Added workspace 127.0.0.1`.
- Step 5: `ssh` runs in BatchMode first. The host does not resolve, which
  no answer would fix, so `scry tui` keeps the terminal: the dialog says
  `Not added: ssh could not read the daemon's descriptor (exit status:
  255); no token was received:` and `ssh`'s own message, `Could not resolve
  hostname nosuch.invalid`, and keeps the destination. When `ssh` needs a
  password, a passphrase or a new host key answered, `scry tui` instead
  hands it the terminal until it exits; Phase 12 of the plan observes that
  on a real host.
- Step 6: this machine asks nothing: `▣ local` with `local ●` joins, with
  `No projects` and `+ New project…`.

### 13.6 Workspace commands

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Right-click `beta`'s band, and point at Edit workspace settings….
3. Press Esc. With `beta` selected, Rename workspace… (Ctrl+K p m): type
   `-2` and press Enter.
4. Select `atlas` and click `+ New shell here`. Select `alpha`'s band and
   Remove workspace… (Ctrl+K p x). Read the question and press `r`.
5. Connect to this machine (Ctrl+K p l).
6. Select `beta-2`, Forget and revoke… (Ctrl+K p v), and press `f`. Then run
   `cat app/target/tui-sandbox/client/profiles.json`.
7. Quit and run `scripts/tui-sandbox.sh -- --glyphs unicode` (no reset).

**Expected:**
- Step 2: the band's menu, titled `beta`, lists Add workspace… and New
  project…; Reconnect workspace, Rename workspace… and Edit workspace
  settings…; Remove workspace… and Forget and revoke…; then More…, which
  adds Reconnect all workspaces. Pointed at, Edit workspace settings… says
  in the status line `Open the daemon's settings file: launch profiles,
  agents, environment` (Scenario 16.2 uses it).
- Step 3: the prompt reads `Name: beta` and says it renames the connection
  profile on this machine, which `scry --connection` takes; the daemon and
  other clients are unchanged. The band reads `▣ beta-2`.
- Step 4: `Remove workspace alpha?` says alpha leaves this navigator and
  its views here close; its daemon, projects, agents and shells are
  untouched and keep running, and its connection profile and token stay on
  this machine. `r` removes the band, and the status line says its daemon
  and sessions run on.
- Step 5: asks nothing and mints no token: `alpha is shown again with its
  stored token; no login was needed`, and atlas's shell is still running.
- Step 6: `Forget and revoke beta-2?` says it revokes this connection's
  token (its credential ID) on beta-2's daemon, then deletes the profile
  and token here, and that adding it again needs a new login. `f` removes
  the band, and `profiles.json` names only `alpha`.
- Step 7: alpha comes back as it was, atlas expanded; its shell shows `○
  lost`, since the sandbox stopped alpha's daemon when the TUI quit.
  `beta-2` stays gone.

### 13.7 Projects and folders

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas`, then Add folder… (Ctrl+K p d). Type the absolute path
   of `app/target/tui-sandbox/work/alpha/` (Tab completes each folder),
   then type `n` and press Tab. Press Enter. Expand `atlas` (→).
3. Right-click the `notes` folder row under atlas's Files › Remove from
   project. Press Esc to clear the notice. Then, with `atlas` selected,
   open the Projects menu (Ctrl+K p) and point at Remove from project.
4. Press Esc twice. Rename project… (Ctrl+K p e): type `-2` and press Enter.
5. Select `notes` and expand it (→). Click `+ New shell here`, then
   right-click `notes` › Remove project…. Press Enter (Keep running).
6. Select the shell under `No project` and Move to project… (Ctrl+K a m);
   press Enter on `atlas-2`.
7. New project… (Ctrl+K p p): type `drafts`, press Tab, then complete the
   notes folder's path as in step 2 and press Enter. Click `+ New shell
   here`. Then right-click `drafts` › Remove project… and press `e` (End
   them).

**Expected:**
- Step 2: the dialog reads `Project atlas in workspace alpha`. Under the
  field are the folders in the folder typed so far, anywhere on the host,
  each ending in `/`: after `…/work/alpha/`, `atlas/` and `notes/`; `n`
  then Tab completes notes's (`…/work/alpha/notes/`). Enter says `Added
  …/notes to atlas`. atlas's
  sub-header loses its branch, and its Files lists a row per folder: `▸
  atlas` with `main ↑1` at its right, and `▸ notes`.
- Step 3: the folder row's menu lists New file here, New folder, New
  agent here and New shell here; Copy path; Remove from project. Remove
  from project asks nothing, since it deletes nothing: `Removed from
  atlas; no file was deleted, … registered: …/notes`, and atlas lists its
  one folder's entries again. Remove from project is then greyed for
  atlas's last folder; pointed at, the status line says `this is atlas's
  last folder, …: …/atlas`.
- Step 4: the dialog reads `Name  atlas` and `Enter renames it for every
  client`; the sub-header reads `◇ atlas-2  main ↑1`.
- Step 5: `Remove project notes?` says notes leaves every client of alpha,
  no file is deleted and its folders stay registered, lists `Shell
  (running)`, and offers Keep running, End them and Cancel. Keep running
  moves the shell under `No project`, still running (`↻`).
- Step 6: the picker reads `Projects of alpha · Shell is in No project` and
  lists `atlas-2`. `Moved Shell to atlas-2`, and `No project` goes.
- Step 7: `drafts` appears with notes's folder. After End them the status
  line says `Removed project drafts for every client; its agents and
  shells were ended`; the ended shell stays under `No project`, exited,
  until Remove agent or shell clears it. It shows `○ ended`, with no error
  on the project or in Attention.

### 13.8 Agents and shells

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and expand it (→). New agent here (Ctrl+K a n) and Enter.
   Click the agent's row, then Rename agent or shell… (Ctrl+K a r): erase
   the name with Backspace, type `reviewer` and press Enter.
3. Agents › End agent or shell… (Ctrl+K a e), and press `e`.
4. Resume agent or shell (Ctrl+K a u).
5. Select the first `reviewer` row, the ended one, and Remove agent or
   shell (Ctrl+K a x).

**Expected:**
- Step 2: the prompt reads `Name: Fixture agent` and says rows and tabs in
  every client of the workspace show the name, and that an empty name
  restores the automatic one. `Renamed Fixture agent to reviewer`: the row
  reads `◆ reviewer  atlas` and the tab `◆ reviewer · atlas`.
- Step 3: `End reviewer?` says its process in alpha is ended, its last
  screen stays, and Resume or Remove follow; `e` ends it: `Ended reviewer;
  Resume agent or shell starts it again`. Its footer reads `exited`, and
  its row shows `○ ended`, with no error mark on atlas and none in
  Attention.
- Step 4: `Resumed reviewer`: a new session of the fixture agent starts in
  atlas with the profile's resume rule, which answers its question with
  `resumed`; it then reports done. With two rows, `AGENTS` draws its label.
- Step 5: `Removed reviewer and its kept screen`: the ended row goes, and
  the resumed one takes the label's place again. While a session runs, the
  Agents menu (Ctrl+K a) shows Resume and Remove greyed; pointed at, each
  says in the status line `it is still running; End agent or shell…
  first`.

## 14. Arrangement: context menus, the Layout button and tabs

Spec area: 019 Context menus 1–4, Menus and buttons 1–5, Tabs 1–3, Layout
1–5, Attention and quitting 1–2; Acceptance 1–4
([spec](../specs/019-arrangement-spec.md), [plan](../specs/019-arrangement-plan.md)).

Each scenario starts past the Glyph check with `-- --glyphs unicode`, in a
window about 172 columns by 48 rows unless a step says otherwise. Every key
below has a mouse path too: the keycaps and the Layout button at the right of
the status line, and right-click.

### 14.1 Context menus and More…

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and expand it (→). Right-click `README.md` in its Files.
   Press ↓, then click More….
3. Press Esc. Right-click `CHANGELOG.md`, point at Show changes, and click
   it. Press Esc.
4. Right-click, in turn, `docs`, `atlas`, the `FILES` label under it, and
   `alpha`'s band, pressing Esc after each.
5. Open `README.md` (select it and press Enter), then click `alpha`'s band.
   Right-click the README text in Documents. Press Esc.
6. Right-click the `README.md` tab, and click More…. Press Esc.
7. Right-click `Agents is empty.`, and click Layout…. Press Esc.

**Expected:**
- Step 2: the menu, titled `alpha › atlas › README.md`, lists Open, Open to
  the side, New file here, Rename, Copy path and Show changes; a line; Move
  to… and Move to Trash; a line; More…. Each row is a name with its keys at
  the right (`Open  Ctrl+K f r`). The status line names the target and
  describes the selected row (`Open or reveal the target's panel`), then
  the menu's key hints (`↑↓ choose · Enter run · …`). ↓ moves the
  selection, and the description follows it (`In the group right of where
  it opens, …`). More… opens the palette scoped `Commands › File` with
  README.md as its target, listing every command on a file, the menu's own
  among them: New folder, New agent here, Copy to…, Duplicate, Copy
  relative path, Open in default app and the rest.
- Step 3: `CHANGELOG.md` has no change, so Show changes is greyed. Pointed
  at, the status line says why (`no changes: Git reports none for it`); the
  click leaves the menu open with `Show changes: no changes: …` in the
  status line.
- Step 4: `docs` (a folder): New file here, New folder, New agent here and
  New shell here; Rename and Copy path; Move to Trash. `atlas`: as in
  Scenario 3.2. `FILES` stands for its project, so it opens atlas's menu
  too; a project with several folders lists each as a row, whose menu is
  the project folder's (Scenario 13.7). `alpha`'s band: Add workspace… and
  New project…; Reconnect workspace, Rename workspace… and Edit workspace
  settings…, greyed; Remove workspace… and Forget and revoke…. Each ends in
  More….
- Step 5: the right-click focuses Documents first: its edges turn heavy and
  the menu acts on the README, its title naming the file under its project
  (`alpha › atlas › README.md`), so the menu is as narrow as its rows. Edit's text
  offers Cut, Copy, Copy as text and Paste, then Toggle checkbox and Add
  comment here (in a quote, Reply to comment in its place), then New agent
  here and New shell here; New file here is under More…. Source text
  offers Cut, Copy and Paste, and Diff text Copy, each before New file here,
  New agent here and New shell here. With nothing selected, Copy, Cut and Copy as text are greyed:
  pointed at, they say `select text first` (Scenario 15.1 selects).
- Step 6: titled `alpha › atlas › README.md`, as in step 5: Close, Close
  others and Keep open; Split right, Split down and
  Move panel to group; Copy path and Reveal in Files. Its More… adds Switch
  layout…, Join, Maximize, Reset layout, Rename and the rest of the file's
  and the tab's commands.
- Step 7: an empty area offers New file here, New agent here and New shell
  here, acting in the active project, then Layout…, which opens the Layout
  menu above the Layout button (Scenario 14.4).

### 14.2 What the status line says

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Press Ctrl+K, then `f`. Press ↓ twice, then point at Save, and click it.
3. Press Esc. Click **Ctrl+P Palette** and type `term`. Point at `Fit
   terminal to panel`, then move the pointer off the palette.
4. Press Esc. Make the window about 100 columns wide, press Ctrl+K,
   then `a`, and point at `Copy settings entry`.

**Expected:**
- Step 2: no row holds more than its name and its letter. The status line
  shows `Input → Ctrl+K menu`, the selected row's description (`Every file
  under the active project's roots, by name, …` for Find file, then each
  row ↓ reaches), and the menu's key hints, never a line at the menu's
  foot. Save is greyed: pointed at, the status line gives its reason
  (`select an open document first`), and the click leaves the menu open,
  `Save: select an open document first` leading the status line. Pointed
  at another row, that row's description takes the notice's place.
- Step 3: the Esc that closes the Ctrl+K menu takes Save's notice with
  it. The palette's rows show names and keys (`Fit terminal to panel
  Ctrl+K a f`), no category and no reason. Pointed at, Fit says why it
  cannot run (`select a terminal first`); with the pointer off the list,
  the status line names the selected row again: New shell here, and why it
  cannot run here (`select a project, a folder or a file first`).
- Step 4: Esc closes the palette. The reason (`choose a profile first:
  right-click it in New agent here or New shell here`) follows `Input →
  Ctrl+K menu`, no notice before it, and is cut with `…` before the button
  and keycaps (`choose a profile first: righ…` at 100 columns); nothing is
  drawn over them.

### 14.3 The mouse alone

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode` in a window about
   100 columns by 14 rows.
2. Expand `atlas` (→), select `README.md` in its Files (↓) and press
   Enter. From here on, use only the mouse.
3. Click **Ctrl+K Commands**, then `Views and layout`. Turn the wheel down
   over the list until `Theme…` shows, and click it. Click outside the
   Theme picker.
4. Click **Ctrl+P Palette**. Turn the wheel down over its list until
   `About` shows, and click it. Click outside it.
5. Right-click the `README.md` tab. Turn the wheel down over the menu
   until More… shows, and click `Split right`.

**Expected:**
- Each list is longer than the window. The wheel scrolls the list under the
  pointer and never what is behind it: the README text stays where it was
  throughout. A click on a category opens it, a click on a row runs it, and
  a click outside a list closes it.
- Step 3: Theme… opens the Theme picker; the click outside closes it,
  keeping the theme.
- Step 4: About opens; the click outside closes it.
- Step 5: README moves to a new group, `Split 1`, right of Documents,
  which stays: a group the layout names stays when Split right takes its
  last tab, unlike when a drag does (Scenario 14.4). At this width the
  navigator then hides (`Compact: navigation hidden`).

### 14.4 The Layout button: Join, Maximize, Close area and Reset layout

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Expand `atlas` and open `README.md` from its Files. Point at **⊞
   Layout**, then click it.
3. Click Join.
4. Click **⊞ Layout**, then Reset layout. Click the README text, then
   **⊞ Layout** › Maximize.
5. Point at the `⊟` at the right end of the strip, and click it. Maximize
   again (Ctrl+K w a), then click `atlas` in Projects.
6. Click **⊞ Layout** and point at Join, then at Maximize. Press Esc.
7. Close area (Ctrl+K w h): type `documents` and press Enter. Select
   `beacon` and activate it (Ctrl+K p a). Then select `atlas` and activate
   it.
8. Open `README.md` from atlas's Files again.
9. Drag the `README.md` tab onto Agents and release.

**Expected:**
- Step 2: the status line ends in `⊞ Layout`, then the keycaps `Ctrl+K
  Commands` and `Ctrl+P Palette`. Pointed at, the button lights and says
  `Click: the Layout menu: switch, split, join, maximize or reset the
  layout`. The menu, raised above the button, lists Switch layout…, Split
  right, Split down, Join, Maximize and Reset layout with their keys.
- Step 3: Documents, focused, joins its neighbour: Terminals fills the
  column, with the README tab after its own (none here).
- Step 4: `Layout reset: Documents centered` brings Documents back with the
  README. Maximize makes Documents fill everything but the navigator, and
  its strip ends in the restore mark `⊟`, in the accent colour.
- Step 5: pointed at, `⊟` says `Click: restore the arrangement; Documents is
  maximized`; the click restores. Maximized again, focusing another group
  restores it too. Neither changes a terminal's size.
- Step 6: with Projects focused, Join and Maximize are greyed; pointed at,
  each says why: the navigator stays (Close area hides it).
- Step 7: Documents closes in `atlas`, and its README tab with it.
  Activated, `beacon` shows Documents (empty); `atlas` hides it again.
- Step 8: Documents returns, with README open in it.
- Step 9: README moves to Agents, and Documents, left with no tab, joins
  away.

### 14.5 Tabs: overflow, Go to tab, middle click and one Close

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode` in a window about
   120 columns by 32 rows.
2. Select `atlas` and activate it (Ctrl+K p a). With Find file (Ctrl+P,
   Backspace), open in turn `README.md`, `routes.rs`, `design.md` and
   `tasks.py` (type the whole name, then Enter), and keep each open (Ctrl+K
   f k) once it shows.
3. Click the `‹` at the left end of Documents' strip until `README.md`
   shows.
4. Go to tab (Ctrl+K w o): look at the list, type `tasks` and press Enter.
   Go to tab again and choose `Projects`.
5. Middle-click the `design.md` tab. Right-click the `tasks.py` tab ›
   Close others.
6. Click `atlas` in Projects and start a shell (Ctrl+K a t). Middle-click
   its tab.

**Expected:**
- Step 2: once the tabs no longer fit, `‹` and `›` caps take the strip's
  ends, and the active tab is in view.
- Step 3: each click scrolls the strip by one tab; the caps may scroll the
  active tab out of view, until it is selected again.
- Step 4: Go to tab lists every open tab with its group and project
  (`design.md  Documents · alpha › atlas`), Attention and Projects
  included; its target names the focused file under its project
  (`Target: alpha › atlas › …`), not by its path on the host. Choosing `tasks.py` scrolls the strip to it and focuses it;
  choosing Projects focuses the navigator.
- Step 5: the middle click closes `design.md` alone. Close others closes
  `README.md` and `routes.rs`, leaving `tasks.py`; a tab with unsaved
  changes would be asked about first. Close (Ctrl+W, or a tab's `×`) is
  the one command that closes a tab.
- Step 6: the tab closes, and the shell keeps running: its row under
  `atlas` still shows `↻`. Closing a terminal's tab never ends it.

### 14.6 New file, agent and shell from any panel

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and activate it (Ctrl+K p a). Find file (Ctrl+P,
   Backspace) `tasks.py` and open it. Right-click its text › New agent
   here, and press Enter.
3. Right-click `Terminals is empty.` › New shell here, and run `pwd`.
4. Quit with Files › Quit (Ctrl+K f q). Take the shell profile out of
   alpha's settings, then start again:
   ```
   sed -i.bak '/^\[profiles.shell\]/,/^$/d' app/target/tui-sandbox/alpha/settings.toml
   scripts/tui-sandbox.sh -- --glyphs unicode
   ```
5. Select `atlas` and New shell here (Ctrl+K a t). Read the dialog, then
   press Esc. Then New agent here (Ctrl+K a n), and press Esc.
6. New shell here (Ctrl+K a t) again, and press Enter.

**Expected:**
- Step 2: the agent starts in the document's folder and project: its row
  reads `◆ Fixture agent  tools` under `atlas`, and its tab `◆ Fixture
  agent · tools`.
- Step 3: an empty area acts in the active project: the shell's `pwd`
  prints atlas's folder.
- Step 4: the tabs of the agent and shell from steps 2 and 3 come back
  `lost`, each offering `[ Resume ]` and `[ Remove ]`: the sandbox stopped
  alpha's daemon when the TUI quit.
- Step 5: with no shell profile, New shell here opens **Add a shell
  profile**: `alpha has no shell launch profile, so New shell here has
  nothing to start.` It names the settings file alpha's daemon reads, here
  `…/tui-sandbox/alpha/settings.toml` (`~/.config/scryned/settings.toml` for
  a daemon of your own on Linux and macOS), and shows the table to add,
  `[profiles.shell]` with `name = "Shell"` and `kind = "shell"`, with
  **Edit workspace settings…** (Enter), **Copy example** (`y`) and
  **Close**, and says `Edit workspace settings… opens that file here; once
  saved, the daemon applies it.`: no restart is needed. New agent here
  still lists Fixture agent, then Add an agent.
- Step 6: Enter opens alpha's `settings.toml` in Documents, in Source
  (Scenario 16.2), to add the table and save.

### 14.7 Go to attention and quitting from a terminal

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas`; New agent here (Ctrl+K a n), Enter. When it asks, type
   `y` and Enter in its panel.
3. Click `atlas`'s row; New agent here (Ctrl+K a n), Enter, and wait for it
   to ask.
4. Click the `done` item in Attention. Go to attention (Ctrl+K i a), and
   press Enter.
5. Click the agent's text. Click **Ctrl+K Commands**, then `Files`, then
   `Quit`.

**Expected:**
- Step 4: Attention lists the agent that asks (`? … input`) above the one
  that finished (`● … done`). The click opens the agent that finished. Go
  to attention focuses the panel with the item that needs input selected,
  wherever the selection was, so Enter opens the agent that asks.
- Step 5: Ctrl+Q would reach the agent, which takes every key but Ctrl+K;
  the Files menu's Quit (Ctrl+K f q) quits the TUI, and the script prints
  `stopped alpha` and `stopped beta`.

## 15. Editing: selection, clipboard, find, Find in files and scratches

Spec area: 020 Selection 1–9, Clipboard 1–5, Find and replace 1–4,
Indentation 1–2, Go to line and language 1–4, Find in files 1–6, New file
and scratches 1–6; Acceptance 1–4
([spec](../specs/020-editing-spec.md), [plan](../specs/020-editing-plan.md)).

Each scenario starts past the Glyph check with `-- --glyphs unicode`, in a
window about 172 columns by 48 rows unless a step says otherwise.

**Where copies go.** When `scry tui` runs on the machine whose display it
uses, a copy goes to that machine's clipboard and Paste (Ctrl+V) reads it.
Over SSH (`SSH_CONNECTION` or `SSH_TTY` set), or with no display, Scry has no
clipboard of its own: a copy goes through the terminal (OSC 52), which most
terminals put on your desktop's clipboard, and Paste says to use the
terminal's own paste (Ctrl+Shift+V, or Cmd+V on macOS), which arrives as one
bracketed paste. Where the terminal would drop OSC 52 (tmux without
`set-clipboard on`, GNU screen, the Linux console), a copy opens the copy
dialog of Scenario 4.4 instead. The steps below say what each route shows. To check a copy,
paste it into a shell with the terminal's own paste.

**Keys with Shift.** Shift with the arrows, Home, End, PageUp and PageDown,
and Ctrl+Shift with ← and →, select. Some terminals keep one of them for
themselves (Ghostty keeps Shift+Home and End, Konsole Shift+← and →); the
mouse selects everywhere. Many terminals also keep Shift+click for their own
selection.

### 15.1 Selecting and copying in Source

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and activate it (Ctrl+K p a). Find file (Ctrl+P, then
   Backspace), type `tasks.py`, and press Enter.
3. Press ↓ twice. Press Shift+End, then Shift+↓. Copy (Ctrl+C).
4. Paste (Ctrl+V).
5. Copy `import os` from this page and paste it with the terminal's own
   paste. Then Undo (Ctrl+Z).
6. Double-click `pathlib` on line 5. Triple-click the same line. Then click
   `re` on line 3, and Shift+click `Path` on line 5.
7. Cut (Ctrl+X), then Undo (Ctrl+Z).
8. Select all (Ctrl+A), then press ←. Press Ctrl+→ three times, then
   Ctrl+Shift+→ twice.
9. Type ` items in` (with its leading space). Press Shift+← three times,
   then Backspace. Undo (Ctrl+Z) twice.
10. Right-click the selection.

**Expected:**
- Step 2: `tasks.py` opens in Source, its lines numbered in a gutter, the
  cursor at `1:1` at the right of the presentation row.
- Step 3: `import re` and the start of line 4, `import sy`, are on the
  selection's background, and the row reads `4:10`. Copy says `Copied the
  selection through the terminal (OSC 52)` over SSH, or that it copied to
  the clipboard.
- Step 4: over SSH, `Paste: use the terminal's own paste (Ctrl+Shift+V or
  Cmd+V); over SSH scry tui has no clipboard of its own`, and nothing
  changes. Locally, the clipboard's text, the selection itself, replaces the
  selection.
- Step 5: the paste replaces the selection: line 3 reads `import oss`, the
  header `Editing draft`, and the tab is Kept with `●`. Undo brings back both
  lines.
- Step 6: the double-click selects `pathlib`, the triple-click the whole
  line. Shift+click selects from `re` on line 3 up to `Path`.
- Step 7: Cut says it copied, as Copy does, and takes the selection out:
  line 3 reads `import Path`. One Undo puts it all back.
- Step 8: Select all selects the whole file; ←, with a selection, goes to
  its start, `1:1`. Ctrl+→ stops at the end of each word or run of
  punctuation: `1:4` after `"""`, then after `Count`, then after `the`
  (`1:13`). Ctrl+Shift+→ twice selects ` tasks in`.
- Step 9: typing replaces the selection: `"""Count the items in a
  Markdown file`. Shift+← three times selects ` in`, and Backspace removes
  it. The first Undo brings back ` in`, the second ` tasks in`, selected
  again.
- Step 10: the right-click keeps the selection and opens the Source text
  menu, titled `alpha › atlas › tools/tasks.py`: Cut, Copy and Paste with
  their keys (`Ctrl+K e t · Ctrl+X`), then New file here, New agent here and
  New shell here, and More….

### 15.2 Edit and Diff: the source, and the text shown

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Expand `atlas` and open `README.md` from its Files (select it and press
   Enter).
3. In Edit, drag from `fixture` to the end of `repository` in the first
   paragraph. Copy (Ctrl+C). Then right-click the selection › Copy as text.
4. Cut (Ctrl+X), then Undo (Ctrl+Z).
5. Press PageDown twice. Click `Toggle this checkbox from Edit` in the Tasks
   list. Press Shift+↓ twice, then Copy.
6. Find file (Ctrl+P, Backspace) `design.md`, and open it. Press PageDown
   until the Routes table shows. Drag from `the daemon` in its first row to
   `another` in its second, Copy, then right-click › Copy as text.
7. Click the `README.md` tab. Git › Diff (Ctrl+K g d), then Ctrl+End.
   Triple-click `+An unstaged line.`, Copy, and right-click it. Cut (Ctrl+X).

**Expected:**
- Step 3: the drag selects `fixture repository` on the selection's
  background; the paragraph opens as source, the cursor at the selection's
  end. Copy says `Copied the selection
  through the terminal (OSC 52)` (or to the clipboard) and takes the
  Markdown source. The menu, titled `alpha › atlas ›
  README.md`, lists Cut, Copy, Copy as text and Paste, then Toggle checkbox
  and Add comment here, then New agent here and New shell here; Copy as text
  says `Copied the selection as text` and copies the text as shown, without
  Markdown markers. The status line's
  keys read `type to edit · Ctrl+S saves · Ctrl+Z undoes`.
- Step 4: Cut takes the text out and the header reads `Editing draft`; Undo
  puts it back, and the document stays in Editing draft.
- Step 5: Shift+↓ twice selects from the cursor down into the Question quote
  below, as Source does. Only the line the selection's moving end is on is
  open.
- Step 6: Copy takes the table's source, pipes included; Copy as text the
  text of the cells, separated by tabs, a row on each line.
- Step 7: Diff's cursor goes to the patch's last line, and the status
  line's keys read `↑↓ move the cursor · Shift selects · Ctrl+C copies`, as
  for a read-only document. The triple-click
  selects the line; Copy copies it as shown, `+` included. Diff's menu
  starts with Copy alone, then New file here, New agent here and New shell
  here. Cut changes nothing: `Cut: Preview and Diff are not edited as text;
  use Source`.

### 15.3 A terminal view: select, copy, and the history view's cursor

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and New shell here (Ctrl+K a t). Run `seq 1 30`.
3. Drag from `17` down to `19`, and look at the shell's footer. Copy
   (Ctrl+C), then press Ctrl+C again.
4. Drag across `25`, then press Shift+→ twice. Press Esc.
5. Run `printf '\033[?1000h'; cat -v`, which asks for the mouse. Click in
   the shell, drag across `27`, and press Ctrl+C. Type `hello` and Enter,
   then press Ctrl+C. Run `printf '\033[?1000l'`.
6. Scroll history (Ctrl+K a h). Press ↑ three times, then Shift+↑ twice.
   Right-click the selection › Copy.
7. Scroll history again, press ↑, then Shift+↑. Press Esc, then Esc again.

**Expected:**
- Step 3: the drag selects from `17` to `19` on the selection's background,
  up to the cell under the pointer, not including it; each row it runs on
  from is highlighted up to its last character and one cell for its line
  break, never its blanks to the view's edge. Releasing the mouse copies
  nothing. The footer adds `selected: Ctrl+C copies`. Ctrl+C copies
  and clears the selection (`Copied the selection through the terminal (OSC
  52)`, or to the clipboard), and the shell gets nothing. The second Ctrl+C,
  with nothing selected, reaches the shell: `^C` and a new prompt.
- Step 4: Shift+→ grows the selection by a cell each time, and nothing
  reaches the shell; Esc goes to the shell and ends the selection.
- Step 5: the shell's program asked for the mouse, but the click and the
  drag never reach it (`cat -v` shows nothing for them), and the drag
  selects as before. Ctrl+C copies and `cat` keeps running: `hello` comes
  back. The last Ctrl+C, with nothing selected, ends `cat`.
- Step 6: the footer reads `History view at the end: ↑↓←→ PgUp/PgDn
  Home/End Ctrl+Home/End move, Shift selects, Esc or typing goes live`, cut
  at the view's width. A cursor, one cell on the `cursor` role, starts on the
  bottom line shown, at its first column, and ↑ moves it up. Shift+↑ selects
  from it up two lines. The shell's menu starts with Copy, which copies and
  clears the selection; with nothing selected it is greyed, and pointed at
  says why.
- Step 7: the first Esc clears the selection and stays in the history view;
  the second returns to the live screen and sends nothing to the shell.

### 15.4 Find and replace in a document

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and activate it (Ctrl+K p a). Find file (Ctrl+P,
   Backspace) `tasks.py`, and open it.
3. Find in document (Ctrl+F) and type `found`. Press Enter twice, then
   Shift+Enter. Press Esc.
4. Ctrl+F again. Press Backspace five times and type `task`. Click `Aa` (or
   press Alt+C).
5. Click `.*` (Alt+R). Type `s?\(`, then `(`. Press Backspace.
6. Press Backspace eight times, Alt+R and Alt+C, and type `found`. Replace
   in document (Ctrl+K s r, Ctrl+H where the terminal sends it apart from
   Backspace, or the `▸` at the bar's left). Type `items` and press Enter.
   Then Replace all (Alt+A, or click it). Undo (Ctrl+Z).
7. Press Esc. Open `README.md` with Find file. Ctrl+F, type `fixture`, and
   press Enter. Click the `▸` at the bar's left.
8. Press Esc. Toggle inline graphics (`graphics` in the palette) until the
   flowchart shows as text, then Ctrl+F and type `navigator`. Toggle
   graphics back on.

**Expected:**
- Step 3: a find bar opens at the top of the document: `▸ Find`, the
  query, `Aa`, `.*`, the count, `‹ ›` and `×`, and the status line says
  `find bar: Enter next · Shift+Enter previous · Tab next field · Esc
  closes`. Matches highlight as you type, the current one selected: `1 of
  7`. Enter moves to `2 of 7` and `3 of 7`, Shift+Enter back to `2 of 7`,
  scrolling to each. Esc closes the bar and leaves the cursor on that match,
  `16:18`.
- Step 4: the bar opens with the selection, `found`, as its query. `task`
  finds 6 ignoring case; with `Aa` on, 4.
- Step 5: `tasks?\(` is an expression: `2 of 2`. With `(` added it is
  invalid: the count gives way to `Invalid: unclosed group`, and nothing is
  highlighted. The query field keeps its width, so the bar's two rows stay
  lined up; an error too long for its room is cut short with `…`, and Enter
  says it whole. Backspace makes it valid again.
- Step 6: a `Replace` row opens under the query, with `[ Replace ]` and `[
  Replace all ]`, and `▸` turns to `▾`. Enter in the replacement replaces
  the current match, on line 16, and moves to the next: `2 of 6`. Replace
  all says `Replaced 6 matches`. One Undo puts all six back; line 16 keeps
  `items`.
- Step 7: in Edit the bar finds in the source: `1 of 2`, and Enter
  scrolls to the code block holding the second, which opens. `▸` opens the
  Replace row, as in Source. In Diff, and in the Preview of a data file, it
  is greyed; clicked, it says `Replace: Preview and Diff are not edited as
  text; Replace works in Source`.
- Step 8: the bar finds the flowchart's source whether it is drawn as text
  or as a picture: `1 of 3`, and the diagram opens as its source, a picture
  staying drawn below it.

### 15.5 Indentation, Go to line, Set language and line numbers

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and activate it (Ctrl+K p a). Find file (Ctrl+P,
   Backspace) `tasks.py`, and open it.
3. Press Ctrl+P and type `:21`, then Enter. Again with `:21:5`.
4. Press End, then Enter, and type `pass`.
5. Press Shift+↑ twice, then Tab. Press Shift+Tab twice. Undo (Ctrl+Z)
   three times.
6. Point at the cursor's position at the right of the presentation row
   (`20:9`), and click it. Type `5` and press Enter.
7. Point at the language chip, `Python`, and click it. Type `rust` and press
   Enter.
8. Quit (Ctrl+K f q). Run `scripts/tui-sandbox.sh -- --glyphs unicode` (no
   reset). Find file (Ctrl+P, Backspace), and look at the list. Press Esc,
   then Set language… (Ctrl+K e l). Type `auto` and press Enter.
9. Quit, turn line numbers off, and start again:
   ```
   printf '[documents]\nline-numbers = false\n' >> app/target/tui-sandbox/client/tui.toml
   scripts/tui-sandbox.sh -- --glyphs unicode
   ```

**Expected:**
- Step 3: typed after the palette's `>`, `:` turns it into **Go to line**,
  `Lines of tasks.py · 1 to 32`, with one row, `Line 21`. Enter moves the
  cursor there, `21:1`, then `21:5`.
- Step 4: the new line 22 starts with the four spaces of line 21, so `pass`
  lines up under `path`.
- Step 5: the selection runs over two line breaks, so Tab indents lines 20
  to 22 by four spaces, the file's own step; each Shift+Tab takes a level
  off each line, and `def main` at the margin stays there. Each is one undo
  step: the three Undos go back through them to the lines step 4 left, with
  the cursor at `20:9`.
- Step 6: pointed at, the position says `Click: Go to line…`; the click opens
  Go to line with `:` typed and `Type a line number, or line:column`. `5`
  goes to `5:1`.
- Step 7: pointed at, the chip says `Click: Set language…, to highlight it
  as another syntax`. The list starts with `Auto detect  Python, by its name
  · current`, then every syntax Scry knows. Choosing Rust highlights the file
  as Rust, says `tasks.py is highlighted as Rust`, and the chip reads
  `Rust`.
- Step 8: quitting with a draft asks nothing: the draft is kept and comes
  back as `Editing draft · restored from the last run`. With an empty query,
  Find file lists `tools/tasks.py  file · recent` first, before atlas's
  changed files. Set language… shows `Rust  current`: the choice was kept.
  Auto detect says `tasks.py is highlighted by its name again`.
- Step 9: Source has no gutter; the text starts at the view's left edge.

### 15.6 Find in files and Reveal in Files

1. Set up a second folder for atlas and a file of many matching lines:
   ```
   scripts/tui-sandbox.sh --reset --no-tui
   mkdir -p app/target/tui-sandbox/work/alpha/extra; printf 'Kept apart, never stale.\n' > app/target/tui-sandbox/work/alpha/extra/apart.md
   seq 1 1200 | sed 's/^/needle /' > app/target/tui-sandbox/work/alpha/atlas/many.txt
   scripts/tui-sandbox.sh -- --glyphs unicode
   ```
2. Select `atlas` and expand it (→). Select `+ Add folder…` and press
   Enter. Type the absolute path of `app/target/tui-sandbox/work/alpha/extra`
   (Tab completes each folder) and press Enter.
3. Select `atlas` and activate it (Ctrl+K p a). Find in files (Ctrl+K s p,
   or `find in files` in the palette): type `stale` and press Enter.
4. Press ↓, then Enter.
5. Click the `Find in files` tab, and Find in files again. Press Alt+W, then
   Enter.
6. Find in files again: press Backspace five times, type `needle`, and press
   Enter.
7. New shell here (Ctrl+K a t) and run `mkdir gen && seq 1 5000000 | split
   -l 100 - gen/f`. Click the `Find in files` tab, Find in files again,
   replace the query with `zzz-none`, press Enter and at once Esc.
8. Click `⌕ filter` in atlas's Files and type `tasks`. Run Find in files for
   `stale` again. Right-click the hit on line 31 › Reveal in Files.
9. Select `docs` in Files and press ← to collapse it. Right-click the
   `design.md` tab › Reveal in Files.

**Expected:**
- Step 2: atlas now has two folders, so its Files lists `atlas` (with its
  branch) and `extra` as rows, and the status line says `Added … to atlas`.
- Step 3: the dialog reads `Project atlas's folders, in workspace alpha`,
  with Find, Include and Exclude (globs separated by commas), `[ ] Aa Match
  case  Alt+C`, `[ ] .* Regular expression  Alt+R` and `Scope  [x] Project
  atlas  [ ] Workspace alpha  Alt+W`. Enter opens a `⌕ Find in files` tab
  that fills in as hits arrive: `3 results in 2 files for “stale” in
  atlas`, a header row per file with its folder and count (`docs/design.md
  atlas  2`, `apart.md  extra  1`), then each hit as `line: text`, the match
  on `search.match`, cut at the left when it is far along the line.
- Step 4: Enter opens `design.md` at the hit, keeping the results tab: in
  Edit, scrolled to the Routes table that holds line 31, the cursor on the
  match in its `wss` row, whose cell is open.
- Step 5: from its tab the dialog opens with the same query and toggles.
  Alt+W switches the scope to `[x] Workspace alpha`, and the tab's results
  are replaced: `4 results in 3 files for “stale” in every folder of alpha`,
  `ideas.md  notes` among them.
- Step 6: the search stops at 1000 hits: `Stopped at the result limit: 1000
  results in 1 file; refine the search to see the rest`, `many.txt  atlas
  1000`.
- Step 7 (timing-dependent; the search may finish first): Esc in the tab
  stops the search: `Cancelled after 0 results in 0 files`. Finished first,
  it reads `No results for “zzz-none” in every folder of alpha`.
- Step 8: the filter shows only `tools/tasks.py`, so `design.md` is hidden.
  The hit's menu, titled `alpha › atlas › docs/design.md`, lists Open, Open
  to the side, Copy path and Reveal in Files. Reveal in Files clears the
  name filter, expands `atlas` and `docs`, lists them again, and selects
  `design.md` in the navigator, scrolled into view and focused. Listed
  again, atlas's Files now shows `gen`, which the shell made in step 7.
- Step 9: the tab's menu has Reveal in Files too, which does the same from
  the tab.

### 15.7 Scratches, from New scratch to Save as

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and activate it (Ctrl+K p a). New scratch (Ctrl+N). Type
   `Meeting notes`, Enter, and `- ask about the release`.
3. New scratch again (Ctrl+K f n), and type `Throwaway`.
4. Click the `Scratch-1` tab and Close it (Ctrl+W). List
   `app/target/tui-sandbox/client/recovery/records` from another terminal.
5. Quit (Ctrl+K f q), and run `scripts/tui-sandbox.sh -- --glyphs unicode`
   (no reset).
6. Select `Scratch-1` in atlas's `SCRATCH` group and press Enter. Then Find
   file (Ctrl+P, Backspace) and type `scratch`. Press Esc.
7. Right-click `Scratch-2` in the group › Discard scratch…, and press `d`.
8. Click the `Scratch-1` tab. Save as… (Ctrl+K f S, Save with Ctrl+S, or the
   tab's More…). Press ← twice, select `beta` and press Enter, then Enter on
   `beacon`, on its folder and on `✓ Save here`. Erase the name, type
   `drafts/meeting.md`, and press Enter.
9. In beacon's Files, right-click `drafts` › New shell here, and run `pwd;
   cat meeting.md`.
10. Quit and run `scripts/tui-sandbox.sh -- --glyphs unicode` again. Select
    `atlas` and expand it.

**Expected:**
- Step 2: `Scratch-1` opens at once in Documents as a Kept tab, its name in
  italic, with `Editing draft · no file yet`; nothing is written on the
  host. The status line says `Scratch-1 in atlas: no file; kept until you
  discard it, closed or not`. Under `atlas`, after its agents and shells
  and before `FILES`, a `SCRATCH` group appears with a `+` at its right and
  the row `Scratch-1  Meeting notes`: its name, then its first line, muted.
- Step 3: `Scratch-2` opens beside it, and its row joins the group. The
  status line's input destination reads `document Scratch-2 · atlas ·
  alpha (type to edit…`.
- Step 4: the tab closes without asking; the group keeps both rows. Each
  scratch has a record in the folder from the moment it opened.
- Step 5: quitting asks nothing about the scratches. At launch `Scratch-2`
  opens again with `restored from the last run`, and the status line names
  no scratch among drafts `checked against the file`: a scratch has none.
  `Scratch-1`, closed, stays hidden and is still listed in the group.
- Step 6: Enter reopens `Scratch-1` with its two lines. Find file lists
  `Scratch-1  scratch` and `Scratch-2  scratch`, the active project's
  scratches, by name.
- Step 7: the menu of a Scratch row offers Open and Discard scratch…. The
  question: `Discard scratch?`, `Scratch-2 in atlas has 1 line.`,
  `Discarding deletes it for good: it has no file, and no copy is kept.`,
  `[ Discard ]  [ Cancel ]`. `d` closes its tab and its row, says
  `Discarded Scratch-2`, and deletes its record.
- Step 8: Save as… opens Scry's location browser, `Save Scratch-1 · alpha as
  a new file`, at `To: alpha › atlas › choose a folder`; ← steps up to
  `choose a workspace`. Each step lists the next (`beta › beacon`, then its
  folders), and the folder step starts with `✓ Save here: …/beacon`. Enter
  there goes on to the name, `Name: Scratch-1`, with `Use / for new
  folders; any that are missing are made. It is created only if nothing has
  its name.` Enter makes `drafts` and the file: `Saved Scratch-1 as
  …/beacon/drafts/meeting.md`. The tab becomes `meeting.md` in `Following
  file`, beacon becomes the active project with `drafts` in its Files, and
  the Scratch group goes with atlas's last scratch. The recovery folder is
  empty.
- Step 9: the shell starts in `…/work/beta/beacon/drafts`, and `cat` prints
  the two lines.
- Step 10: atlas has no `SCRATCH` group: the discarded scratch did not come
  back, and the saved one is the file.

### 15.8 New file's conflict, and Save as on a file

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `atlas` and expand it (→). Click the `+` at the right of `FILES`
   (New file here). Type `TODO.md` and press Enter.
3. Type `Replaced from a new file.` and Save (Ctrl+S). Click `[ Another
   name… ]`. Erase the name, type `TODO-2.md`, and press Enter.
4. Click the `+` at the right of `FILES` again: `TODO.md`, Enter, type
   `Replaced from a new file.`, Save, and press `r` (Replace).
5. Find file (Ctrl+P, Backspace) `README.md` and open it. Switch to Source
   (Ctrl+K e s), press End and type ` (draft)`.
6. Save as… (Ctrl+K f S). Press Enter on `✓ Save here`. Erase the name, type
   `README-copy.md`, and press Enter.
7. Open `README.md` with Find file again. In a shell (Ctrl+K a t), run
   `head -1 README.md README-copy.md TODO.md TODO-2.md`.

**Expected:**
- Step 2: the name is checked first: the draft opens with `Editing draft ·
  new file: Save creates it if not…`, and the status line says `TODO.md
  already exists: Save writes nothing and offers Replace or another name`.
- Step 3: Save writes nothing and opens **Name in use**: `TODO.md already
  exists at …/atlas/TODO.md.`, `Replace saves this text over it, as it is
  now; Another name… goes back to the name.`, with `[ Replace ]  [ Another
  name… ]  [ Cancel ]`; the status line says `TODO.md is taken, so nothing
  was written: Replace or Another name…`. Another name… opens Save as's
  name step at the folder, `Name: TODO.md`, with `Not saved: …/TODO.md is
  taken; type another name`. Enter creates `TODO-2.md` (`Saved TODO.md as
  …/TODO-2.md`), and the tab becomes `TODO-2.md` in Following file.
- Step 4: Replace saves over the file's current revision: `Saved TODO.md`.
- Step 6: Save as… starts at the document's folder with `✓ Save here`
  selected; Enter goes on to `Name: README.md`. Enter saves the draft as the
  new file: `Saved README.md as …/README-copy.md`. The tab, with its text
  and undo, is now `README-copy.md` in Following file; `README.md` is left as
  it was on the host, and its draft is gone with the tab.
- Step 7: `README.md` opens in Following file with its own text. `head`
  shows `# Atlas`, `# Atlas (draft)`, `Replaced from a new file.` and
  `Replaced from a new file.`

## 16. Protocol 0.3: daemon settings, profiles, opening on the host and resizing

Spec area: 021 Exact version 1–2, Settings file 1–7, Detected launch
profiles 1–7, Git program 2, Host open 2, Resize admission 2, Folder
completion 2; the fixes of plan Phases 11 and 12
([spec](../specs/021-protocol-next-spec.md), [plan](../specs/021-protocol-next-plan.md)).

Each scenario starts past the Glyph check with `-- --glyphs unicode`, in a
window about 172 columns by 48 rows. "Another terminal" means a shell at the
repository root; where it runs `scry`, give it the sandbox's environment as
Scenario 9.8 step 1 does. Two scenarios set a test variable on one sandbox
daemon, as the tests do: `SCRYNED_TEST_PROTOCOL_VERSION` makes it claim
another protocol version, and `SCRYNED_TEST_NO_DESKTOP` with
`SCRYNED_TEST_OPENER` makes it a host with no desktop session that records
each open request in a file instead of opening anything.

### 16.1 A workspace of another protocol version

1. `scripts/tui-sandbox.sh --reset --no-tui`. Then start beta again,
   claiming protocol 0.5:
   ```
   scripts/tui-sandbox.sh --stop beta
   SCRYNED_TEST_PROTOCOL_VERSION=0.5 scripts/tui-sandbox.sh --no-tui
   ```
2. From another terminal, with the sandbox's environment:
   `scry --connection beta ls`, then `scry --connection beta version`,
   then `scry version`.
3. `scripts/tui-sandbox.sh -- --glyphs unicode`. Expand `atlas` and open
   `README.md` from its Files.
4. About (Ctrl+K ? a). Press Esc, and quit (Ctrl+Q).

**Expected:**
- Step 2: `ls` exits 1 with `scry: this scry speaks protocol 0.4 and the
  daemon protocol 0.5: install a scry and scryned that speak the same
  protocol version`. `version` prints `scry 0.1.0  protocol 0.4` and then
  `scryned  unreachable:` with the same sentence. `scry version`, against
  alpha, prints `scryned 0.4.0  protocol 0.4  workspace …`, then `git`, the Git
  program alpha's daemon found and its version (`/usr/bin/git  git version
  …` on most Linux hosts).
- Step 3: beta's band reads `▣ beta  wss ✗`, with the same sentence under
  it and `Projects not yet known`. Alpha is untouched: atlas expands and
  `README.md` opens.
- Step 4: About lists alpha with `scryned 0.4.0 · protocol 0.4`, its route,
  `live`, and the line `Git /usr/bin/git · git version …`; beta with
  `scryned version unavailable` and `remote route · incompatible`.
- The next `--reset` starts beta at protocol 0.4 again.

### 16.2 Detected profiles, Edit workspace settings… and `scry profiles`

1. `scripts/tui-sandbox.sh --reset --no-tui`. From another terminal, make
   an empty program called `claude`, which stands in for Claude Code:
   ```
   mkdir -p app/target/tui-sandbox/bin
   printf '#!/bin/sh\n' > app/target/tui-sandbox/bin/claude
   chmod +x app/target/tui-sandbox/bin/claude
   ```
   Then `scripts/tui-sandbox.sh -- --glyphs unicode`.
2. Right-click `alpha`'s band › Edit workspace settings….
3. Click the end of line 4, `profileDetection.enabled = false`. Replace
   `false` with `true`, press Enter, and type the line below, with the
   repository's full path in place of `REPO`. Save (Ctrl+S).
   ```
   env.PATH = "REPO/app/target/tui-sandbox/bin:/usr/bin:/bin"
   ```
4. Select `atlas` and New agent here (Ctrl+K a n). Right-click `Claude
   Code` › Copy settings entry. Paste it into a shell with the terminal's
   own paste.
5. From another terminal: `scry profiles`.
6. In the settings document, click the end of the last line, `icon =
   "agent"`. Press Enter, type `[profiles.claude`, press Enter, type `name =
   Claude`, and Save.
7. Add the missing `]` and the quotes around `Claude`, then three lines
   after it: `kind = "agent"`, `command = "claude"` and `agent = true`.
   Save. Select `atlas` and New agent here (Ctrl+K a n); press Esc.

**Expected:**
- Step 2: `settings.toml` opens in Documents, in Source, its state line
  `Following file · alpha's daemon settings: …/tui-sandbox/alpha/settings.toml`.
  The status line reads `Input → document settings.toml · no project ·
  alpha`. It is the daemon's own file, read through alpha's daemon; Open
  configuration still opens only this client's files.
- Step 3: typing turns the header to `Editing draft`; Save says `Saved
  settings.toml` and the header returns to `Following file`. Alpha's
  daemon applies the file at once and looks for agents and shells on the
  new `PATH`.
- Step 4: the picker lists the settings file's profile first, `Fixture
  agent  program · /bin/sh …`, then the detected one, `Claude Code
  detected · …/tui-sandbox/bin/claude`, then Add an agent. The right-click
  replaces the picker with `alpha › Claude Code`: Copy settings entry, Edit
  workspace settings… and More…. Copy says `Copied the settings entry
  through the terminal (OSC 52)` over SSH, or that it copied to the
  clipboard. The pasted entry starts `# Detected at
  …/tui-sandbox/bin/claude; in settings.toml this entry replaces the
  detected one`, then `[profiles.claude]` with its `name`, `kind`,
  `command` and `agent = true` and the resume commands Claude Code
  documents.
- Step 5: one line per profile, by ID, name, kind, origin and path:
  `shell  Shell  shell  settings  -`, `fixture-agent  Fixture agent
  program  settings  -`, `claude  Claude Code  agent  detected
  …/tui-sandbox/bin/claude`, and a line for each catalog shell in
  `/usr/bin` or `/bin`, such as `bash  Bash  shell  detected  /usr/bin/bash`.
  Nothing on this machine was run to find them.
- Step 6: Save writes nothing. The status line says `settings.toml was not
  saved: line 23, column 17: unclosed table, expected `]`; your draft is
  kept`, and the state line `Editing draft · not saved: line 23, column
  17: …`. The tab keeps its `●`.
- Step 7: `Saved settings.toml`. New agent here lists `Claude  agent ·
  claude` first: a settings profile with a catalog entry's ID replaces the
  detected one whole. Then Fixture agent and Add an agent.

### 16.3 A hand edit, reloaded

Continues from 16.2, with `scry tui` running.

1. From another terminal:
   `printf 'oops\n' >> app/target/tui-sandbox/alpha/settings.toml`. Wait
   five seconds.
2. Take the line out again and change a limit:
   ```
   sed -i.bak '$d' app/target/tui-sandbox/alpha/settings.toml
   printf '\n[limits]\nsessions = 32\n' >> app/target/tui-sandbox/alpha/settings.toml
   ```
   Wait five seconds.
3. Quit (Ctrl+Q) and run `scripts/tui-sandbox.sh -- --glyphs unicode` (no
   reset).

**Expected:**
- Step 1: alpha's band reads `Settings not applied: line 28, column 5: key
  with no value, expected `=` · Edit workspace settings…`. The daemon keeps
  its running settings: New agent here still lists Claude. The settings
  document follows the file and shows `oops` on its last line.
- Step 2: the error goes, and the band reads `Waiting for scryned's next
  start: limits`: a limit, like a listener or an allowed origin, applies
  when the daemon starts again. Beta's band shows no note at any step.
- Step 3: alpha's band has no note: the daemon started with the new limit.

### 16.4 Opening on the host

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. From another
   terminal, put a program in atlas:
   ```
   printf 'echo built\n' > app/target/tui-sandbox/work/alpha/atlas/build.cmd
   chmod +x app/target/tui-sandbox/work/alpha/atlas/build.cmd
   ```
2. Expand `atlas`. Select `README.md` in its Files, and Show in file
   manager (Ctrl+K f m).
3. Select `build.cmd` and Open in default app (Ctrl+K f a). Press Esc. Do it
   again, and press Enter.
4. Collapse `atlas`, expand `beacon`, select its `README.md`, and Show in
   file manager (Ctrl+K f m).
5. From another terminal, start beta again as a host with no desktop
   session:
   ```
   scripts/tui-sandbox.sh --stop beta
   SCRYNED_TEST_OPENER="$PWD/app/target/tui-sandbox/beta/opened.jsonl" SCRYNED_TEST_NO_DESKTOP=1 \
     scripts/tui-sandbox.sh --no-tui
   ```
   When beta's band shows `●` again, select beacon's `README.md` and Show
   in file manager (Ctrl+K f m). Then press Ctrl+K, then `f`, and point at
   Show in file manager.

**Expected:**
- Step 2: alpha's daemon, asked through `host.open`, shows the file on its
  host's desktop, this machine's: the file manager opens with `README.md`
  selected, and the status line says `Showed README.md in the file
  manager`. `scry tui` opens nothing itself.
- Step 3: Open asks first, in **Confirm**: `build.cmd: it is marked
  executable, so opening it may run it. Enter opens it · Esc cancels`. Esc
  opens nothing. Enter opens it with the host's default application:
  `Opened build.cmd`. Show in file manager never asks.
- Step 4: beta's daemon shows beacon's `README.md` the same way, on its own
  host. For a workspace on another machine, that machine's desktop opens
  it.
- Step 5: nothing opens: `beta: Showing README.md failed: the test opener
  has no desktop session`. In the Files menu, Open in default app and Show
  in file manager are greyed for beta's items; pointed at, the status line
  says `beta opens nothing on its host: the test opener has no desktop
  session`. They work again for atlas's files. A daemon with no desktop of
  its own, run as a service or over SSH, gives its own reason, `no desktop
  session`.

### 16.5 A passive second client

1. `scripts/tui-sandbox.sh --reset --keep -- --glyphs unicode`. Select
   `atlas` and activate it (Ctrl+K p a). New shell here (Ctrl+K a t),
   Enter, and run `echo first`.
2. In a second terminal of a different size, run
   `scripts/tui-sandbox.sh --no-tui` and the command it prints, with
   `--glyphs unicode` after `tui`. If the shell's tab is not shown, open it
   from its row under `atlas`.
3. In the first TUI, run `echo again` in the shell. Within five seconds,
   resize the second TUI's window.
4. In the second TUI, Take control (Ctrl+K a c), then Fit terminal to
   panel (Ctrl+K a f).
5. Quit both, then `scripts/tui-sandbox.sh --stop`.

**Expected:**
- Step 2: the second TUI shows the shell's screen at the first one's size,
  padded or clipped (`clipped: scroll, or Fit`), and sends no resize: the
  first TUI's footer keeps its size.
- Step 3: typing gives the first TUI control (`control yours`). The second
  TUI's window resize is refused: its status line says `Sized by another
  client · Take control`, its footer `view only: another client has
  control · W×H`, and the shell keeps its size. The refused size is not
  tried again later.
- Step 4: `you have control`; Fit sizes the shell to the second TUI's
  panel, and the first TUI's footer reads `view only: another client has
  control · W×H padded`.

### 16.6 Folder completion anywhere on the host

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`.
2. Select `beta`'s band and New project… (Ctrl+K p p). Type
   `notes-on-beta` and press ↓. Type the repository's full path, then
   `/app/target/tui-sandbox/work/alpha/`.
3. Type `n`, press Tab, then Enter.

**Expected:**
- Step 2: the Folder field reads `a folder on beta's host; ~ is its home`.
  Once a `/` is typed, beta's daemon lists that folder's subfolders, though
  none is under beta's roots: `atlas/`, `atlas-remote.git/` and `notes/`.
  Typing `~/` lists the daemon user's home the same way.
- Step 3: Tab completes `…/work/alpha/notes/`. Enter makes the project:
  `Created project notes-on-beta in beta`, and its Files lists `ideas.md`.

### 16.7 Attention, a project's counts, a lost session and the Files tree

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. Select `atlas` and
   activate it (Ctrl+K p a).
2. New agent here (Ctrl+K a n), Enter, and let it ask. New agent here
   again; when it asks, type `n` and Enter. New agent here a third time;
   type `y` and Enter.
3. New shell here (Ctrl+K a t), Enter. End agent or shell… (Ctrl+K a e),
   and press `e`.
4. In atlas's Files, expand `docs`. From another terminal:
   `mkdir app/target/tui-sandbox/work/alpha/atlas/docs/drafts`.
5. Quit (Ctrl+K f q) and run `scripts/tui-sandbox.sh -- --glyphs unicode`
   (no reset).

**Expected:**
- Step 2: the agents' rows end in `? input`, `✗ error` and `○ done` (read,
  since its tab is in view). atlas's row reads `? 1 ✗ 1`: a badge for each
  need, counting only its own sessions, the most pressing first; a read
  completion counts for none, an unread one adds `● 1`. Attention lists
  the three in that order.
- Step 3: the shell's row reads `○ ended`, and its Attention line `○ alpha ·
  atlas · Shell  ended`: the row's word, not `done`.
- Step 4: `drafts` appears under `docs` within a few seconds, with no key
  pressed.
- Step 5: the agent that was asking reads `○ lost`, and Attention no
  longer lists it: what it waited for went with its process. The others
  keep `✗ error` and `○ done`, and atlas reads `✗ 1`.

### 16.8 An SSH workspace that needs an answer

This needs an SSH host of your own (Scenario 13.5's SSH route) where `ssh`
asks something: a key with a passphrase that no agent holds, or a password.
Not run by the agent: the sandbox has no SSH route; `tests/routes.rs`
covers it with the harness's `sshd`.

1. Add workspace… (Ctrl+K p n) on the SSH route, answering `ssh` in the
   terminal. Quit, and start `scry tui` again.
2. Reconnect workspace (Ctrl+K p r) on its band, and answer `ssh`.

**Expected:**
- Step 1: answered, `scry tui` takes the terminal back and checks the new
  token with `ssh` in BatchMode, so `ssh` asks nothing a second time over
  the screen: the workspace is added, and its band reads `ssh ✗` at once.
  After the restart too, nothing is drawn over the screen: the band reads
  `ssh ✗`, `ssh needs an answer: …` with what `ssh` said, and `Reconnect to
  answer it in this terminal`.
- Step 2: `scry tui` hands the terminal to `ssh`, which asks; answered, it
  takes the terminal back, and the band reads `ssh ●`.

## 17. Getting started: installing, the daemon, the first start and the guide

Spec area: 022 Versions 1, Install 1–3, Starting the daemon 1, 3 and 4,
Terminal checks 2–5, Documentation 2; plan Phase 09's Detect profiles
([spec](../specs/022-getting-started-spec.md), [plan](../specs/022-getting-started-plan.md)).

Run each in a window about 172 columns by 48 rows. "The sandbox's
environment" means the `export` of Scenario 9.8 step 1, run from the
repository root in that terminal, which puts the sandbox's `scry` and
`scryned` first on `PATH`. Nothing here installs into `~/.local/bin` or sets
up a login service: installs go to `app/target/install-try`, and
`scryned service` runs with a home of its own under the sandbox. Test
variables stand in for what a sandbox cannot be, as in the tests:

- `SCRYNED_TEST_VERSION` makes a `scryned` claim another version of its
  own, and `SCRYNED_TEST_PROTOCOL_VERSION` another protocol version.
- `SCRYNED_TEST_SERVICE` names a file where `scryned service` writes each
  `systemctl`, `launchctl` or `loginctl` command line it would run, and runs
  none. On a system with no unit loaded and linger off, as it answers its
  own queries.
- `SCRY_TEST_KEYBOARD=missing` makes `scry tui` act as in a terminal
  without the kitty keyboard protocol, whatever the terminal: the notice
  shows even in Ghostty or kitty. On Windows it is ignored, and no notice
  shows.

On Windows, `install.ps1` and the logon task are not covered here: the
[guide](getting-started.md#windows) and the platform tests cover them. Not
run by the agent.

### 17.1 Installing, and the versions

1. `scripts/tui-sandbox.sh --reset --no-tui`, and the sandbox's
   environment.
2. `scripts/install.sh --prefix app/target/install-try`. It takes a few
   minutes: a release build of both programs.
3. `ls app/target/install-try`, then `app/target/install-try/scry --version`
   and `app/target/install-try/scryned version`.
4. Run step 2 again, with `--bin app/target/release` this time, and `ls`
   again.

**Expected:**
- Step 2: `install: building scry and scryned (release)`, cargo's output,
  then `install: installed scry and scryned in …/app/target/install-try`,
  `scry 0.1.0 (protocol 0.4, build dev)`, `scryned 0.4.0 (protocol 0.4,
  build dev)`, and `install: …/app/target/install-try is not on PATH; add
  it in your shell's profile, for example: export PATH="…:$PATH"`. Nothing
  more: alpha's daemon is as new as the installed `scryned`.
- Step 3: `scry` and `scryned` only, and the same two version lines.
- Step 4: no build, the same lines, and still only the two programs. A
  directory that is on `PATH` is not mentioned.

### 17.2 Updating over a running daemon

Continues from 17.1, in the same terminal.

1. Install a `scryned` that claims to be newer than alpha's:
   ```
   SCRYNED_TEST_VERSION=0.4.9 scripts/install.sh --prefix app/target/install-try --bin app/target/release
   SCRYNED_TEST_VERSION=0.4.9 app/target/install-try/scry version
   ```
2. Start alpha again, speaking protocol 0.2, and install again:
   ```
   scripts/tui-sandbox.sh --stop alpha
   SCRYNED_TEST_PROTOCOL_VERSION=0.2 scripts/tui-sandbox.sh --no-tui
   scripts/install.sh --prefix app/target/install-try --bin app/target/release
   app/target/install-try/scry version
   ```

**Expected:**
- Step 1: the script prints `scryned 0.4.9 (protocol 0.4, build dev)` and
  ends with `install: scryned 0.4.9 is installed and the running daemon is
  0.4.0: `scry daemon inspect` shows its revision, then `scry daemon retire
  --rev REV` lets it exit once its sessions end, and the next start runs
  0.4.9`. Alpha keeps running. `scry version`
  prints `scry 0.1.0  protocol 0.4`, the `scryned` and `git` lines for
  alpha, and the same sentence after `note`.
- Step 2: the script ends with `install: the running scryned speaks
  protocol 0.2 and this scry 0.4, so this scry cannot reach it: with a scry
  of protocol 0.2, `scry daemon inspect` shows its revision, then `scry
  daemon retire --rev REV` lets it exit once its sessions end, or `scry
  daemon stop --rev REV --session ID`, a --session for each running session
  `scry ls` lists, ends them now`. `scry version` prints `scryned
  unreachable: this scry speaks protocol 0.4 and the daemon protocol 0.2: …`
  and the same `note`.
- The next `--reset` starts alpha at protocol 0.4 again.

### 17.3 `scryned service`, recorded

Linux and macOS.

1. `scripts/tui-sandbox.sh --reset --no-tui`, and the sandbox's
   environment. Then give `scryned service` a home of its own, and record
   its commands:
   ```
   try="$PWD/app/target/tui-sandbox/home"; mkdir -p "$try"
   export SCRYNED_TEST_SERVICE="$PWD/app/target/tui-sandbox/service.jsonl"
   HOME="$try" XDG_CONFIG_HOME= scryned service status
   HOME="$try" XDG_CONFIG_HOME= scryned service install
   HOME="$try" XDG_CONFIG_HOME= scryned service status
   ```
2. `cat app/target/tui-sandbox/service.jsonl`, and the definition: on Linux
   `cat "$try/.config/systemd/user/scryned.service"`, on macOS
   `cat "$try/Library/LaunchAgents/com.scryne.scryned.plist"`.
3. Stop alpha, and install again with no daemon answering; then uninstall:
   ```
   scripts/tui-sandbox.sh --stop alpha
   : > "$SCRYNED_TEST_SERVICE"
   HOME="$try" XDG_CONFIG_HOME= scryned service install
   HOME="$try" XDG_CONFIG_HOME= scryned service uninstall
   cat "$SCRYNED_TEST_SERVICE"; ls "$try/.config/systemd/user"
   unset SCRYNED_TEST_SERVICE
   ```

**Expected:**
- Step 1, on Linux: `status` says `scryned.service: not installed` and
  `daemon: running at wss://127.0.0.1:…/rpc`. `install` says `wrote
  …/home/.config/systemd/user/scryned.service`, `enabled scryned.service:
  systemd starts scryned at login and restarts it when it fails`, that a
  scryned already answers so it `starts at the next login instead of now`,
  then `linger is off: …` and `to start it at boot and keep it running, run
  `loginctl enable-linger` (scryned does not run it)`. The second `status`
  says `installed at …`, `systemd: unknown` (the recorder loads nothing)
  and the daemon's line. On macOS the same with the agent `com.scryne.scryned`
  and `launchctl`, and no linger lines.
- Step 2: the recorded commands, one JSON array per line: `systemctl --user
  daemon-reload`, `enable scryned.service`, the `loginctl show-user …
  Linger` query and `is-active`; no `start`, and never `enable-linger`. The
  unit runs `ExecStart=…/scryned serve` (the `scryned` that ran `install`),
  with `Environment=SCRYNED_SERVICE=scryned`, alpha's `SCRYNED_STATE_DIR`
  and `SCRYNED_CONFIG`, and `Restart=on-failure`.
- Step 3: `install` says `started scryned.service` (only recorded), and the
  file holds `systemctl --user start scryned.service`. `uninstall` says
  `stopped and disabled scryned.service` and `removed …`, recorded as
  `disable --now` then `daemon-reload`; the folder is empty. Nothing ran:
  `systemctl --user status scryned` knows no such unit.

### 17.4 `scry` alone, starting alpha, and the first-start checks

1. `scripts/tui-sandbox.sh --reset --no-tui`, then
   `scripts/tui-sandbox.sh --stop alpha`, and the sandbox's environment.
2. `scry </dev/null; echo $?`, then `scry help | head -1; echo $?`.
3. `COLORTERM=truecolor SCRY_TEST_KEYBOARD=missing scry`.
4. Choose `unicode` (2), press → to Does not show, and Enter. Press ↓.
5. About (Ctrl+K ? a). Turn on images (`t`, or click it). Quit (Ctrl+Q).
6. `cat app/target/tui-sandbox/client/tui.toml`.

**Expected:**
- Step 2: with no terminal, `scry` prints its help and exits 2; `scry help`
  starts `The scryned command-line client. With no command on a terminal,
  `scry tui`.` and exits 0.
- Step 3: `scry` alone is `scry tui`. It starts alpha's daemon, which was
  stopped, and both bands connect. (It never starts a daemon for a remote
  route such as beta's; `tests/getting_started.rs` checks that.)
  The Glyph check draws a picture of colour bands below the glyph rows
  (`Does a picture show at the left? Images use half blocks.`, `› Shows
  Does not show`). The status line reads, whole, `This terminal cannot
  send Ctrl+Shift+P/Z/F or Shift+Enter · see About`.
- Step 4: `Inline images off: About's Turn on brings them back`. After ↓,
  `Started scryned on this machine`, which waited behind the Glyph check.
  Without the image question it shows once the Glyph check closes.
- Step 5: About's `Keyboard: no kitty keyboard protocol. Keys this terminal
  cannot send:`, a line per key with its alternative, `Ghostty, kitty,
  WezTerm and iTerm2 send them.`, then `Images: off` and `[ Turn on images
  ]  [ Close ]`. Turn on says `Inline images on; the next start detects the
  terminal's graphics again`.
- Step 6: `glyphs = "unicode"` and `[documents]` `inline-graphics = true`.

### 17.5 The next start, another terminal, and Reconnect

Continues from 17.4, with alpha's daemon the one `scry` started.

1. `SCRY_TEST_KEYBOARD=missing scry`. Quit (Ctrl+Q).
2. `TERM_PROGRAM=Apple_Terminal SCRY_TEST_KEYBOARD=missing scry`.
3. From another terminal: `scripts/tui-sandbox.sh --stop alpha`. Wait ten
   seconds.
4. Reconnect workspace (Ctrl+K p r) on alpha's band, then press ↓. Quit
   (Ctrl+Q), and `grep told app/target/tui-sandbox/client/tui-state.toml`.
5. `scripts/tui-sandbox.sh --stop`.

**Expected:**
- Step 1: no Glyph check and no keyboard notice: both were answered for
  this terminal program. The status line says only where input goes.
- Step 2: the keyboard notice again: it is kept per terminal program,
  `TERM_PROGRAM`, or `TERM` where that is unset.
- Step 3: `tui-sandbox: stopped alpha (PID)`: the script finds the
  daemon `scry` started, which has no PID file of the script's, by its
  log. Alpha's band reads `local ◌ stale ⊘`, `no local
  daemon is running · retry in N s`, and stays so through every retry: only
  the first attempt and Reconnect start the daemon, so a stop is not undone.
- Step 4: the band connects. The keyboard notice stays until a key, then
  `Started scryned on this machine`, which waited behind it. The file lists the terminal programs told, the one 17.4 ran in and
  `Apple_Terminal`.
- Step 5: `stopped alpha` and `stopped beta`: alpha's daemon, which
  Reconnect started, found by its log.

### 17.6 Detect profiles

1. `scripts/tui-sandbox.sh --reset --no-tui`, and the sandbox's
   environment. Turn on profile detection on alpha with the sandbox's
   `bin` on its `PATH`, and wait five seconds:
   ```
   mkdir -p app/target/tui-sandbox/bin
   f=app/target/tui-sandbox/alpha/settings.toml
   { printf 'profileDetection.enabled = true\nenv.PATH = "%s/app/target/tui-sandbox/bin:/usr/bin:/bin"\n' "$PWD"
     grep -v '^profileDetection' "$f"; } > "$f.new" && mv "$f.new" "$f"
   ```
2. Make the stand-in for Claude Code of Scenario 16.2 step 1. Then `scry
   tui --glyphs unicode`, select `atlas`, and New agent here (Ctrl+K a n).
   Press Esc.
3. Detect profiles (Ctrl+K a d). New agent here again; press Esc. Quit.
4. ```
   rm app/target/tui-sandbox/bin/claude
   scry profiles --detect
   scry profiles --detect
   ```
5. `scripts/tui-sandbox.sh --stop`.

**Expected:**
- Step 2: the picker lists Fixture agent and Add an agent only: the daemon
  looked on its `PATH` when its settings changed, before `claude` was
  there.
- Step 3: `Detect profiles on alpha: Claude Code appeared`. The picker now
  lists `Claude Code  detected · …/tui-sandbox/bin/claude` after Fixture
  agent.
- Step 4: the first prints `removed  claude`, then the profiles: `shell`,
  `fixture-agent` and the shells detected, such as `bash  Bash  shell
  detected  /usr/bin/bash`. The second prints the list alone. With nothing
  changed, Detect profiles in the TUI says `Detect profiles on alpha:
  nothing changed`.

### 17.7 The getting-started guide, from Projects on

Follows [getting started](getting-started.md) from Projects to Recovery on
the sandbox's daemons: alpha as this machine's and beta as a remote one.

1. `scripts/tui-sandbox.sh --reset --empty --no-tui`; note beta's URL,
   workspace ID and pin it prints. The sandbox's environment.
2. `scry`. Answer the Glyph check with Enter. Connect to this machine.
3. New project… (Ctrl+K p p): name `atlas`, then ↓ and the repository's
   full path followed by `/app/target/tui-sandbox/work/alpha/at`. Press
   Tab, type `/`, and Enter. With `atlas` selected, Add folder… (Ctrl+K p
   d): `…/work/alpha/notes`, Enter.
4. New shell here (Ctrl+K a t), Enter, and run `echo before-quit`. Open
   README.md (Ctrl+K /, as the shell has the keys, then Backspace, `README`,
   Enter), click Source, and type
   ` (draft)` at the end of its first line. Quit (Ctrl+Q).
5. `scry` again.
6. From another terminal with the sandbox's environment, make a profile
   for beta as the guide's Remote workspaces does, with beta's values from
   step 1:
   ```
   secret=$(SCRYNED_STATE_DIR="$PWD/app/target/tui-sandbox/beta/state" \
     SCRYNED_CONFIG="$PWD/app/target/tui-sandbox/beta/settings.toml" scryned token new --label laptop | tail -1)
   printf '%s\n' "$secret" | scry login desk --url URL --workspace ID --pin sha256:PIN
   scry --connection desk ls
   scry use local
   ```
   Quit `scry` (Ctrl+K f q) and start it again.
7. From the other terminal: `scripts/tui-sandbox.sh --stop beta`. Then
   `scripts/tui-sandbox.sh --empty --no-tui`.
8. From the other terminal: `scripts/tui-sandbox.sh --stop alpha`. Reconnect
   workspace (Ctrl+K p r) on `local`. Select the shell's row and Resume
   agent or shell (Ctrl+K a u).
9. Quit (Ctrl+K f q). `ls app/target/tui-sandbox/client`.
10. `scripts/tui-sandbox.sh --stop`: it stops alpha, which Reconnect
    started, as well as beta.

**Expected:**
- Step 2: the navigator opens on `No workspaces.` with Add workspace… and
  Connect to this machine. Connect makes the profile `local` (`Added
  workspace local`) and connects at once: alpha's daemon was running.
- Step 3: the Folder field completes to the common part of `atlas/` and
  `atlas-remote.git/`; `/` then lists `atlas`'s folders. `Created project
  atlas in local with …`, then `Added …/notes to atlas`; atlas's Files
  lists both folders, `atlas` with its branch.
- Step 4: the shell starts in atlas's folder; the tab turns to `Editing
  draft` with `●`.
- Step 5: the shell is still running, `before-quit` on its screen, and
  README.md opens on its draft: `Editing draft · restored from the last
  run`, and the status line `Restored a draft from the last run: README.md
  · checked against the file once connected`.
- Step 6: `desk` and beta's workspace ID; `ls` prints nothing (beta runs no
  session). `scry login` makes the new profile current, so `scry use local`
  goes back, as the guide says. The running `scry` shows no `desk` band
  until it starts again, as the guide says too; then `desk` (`wss ●`) lists
  no project, beside `local`.
- Step 7: `desk` reads `wss ◌ stale ⊘`, `cannot reach wss://…: Connection
  refused … · retry in N s`; once beta runs again, `●` by itself, at the
  next retry. `local` is untouched.
- Step 8: `local` reads `no local daemon is running · retry in N s`.
  Reconnect starts alpha (`Started scryned on this machine`; the open
  tab says its process ended and offers `[ Resume ]` and `[ Remove ]`). The
  shell reads `○ lost` until the resumed one takes its place:
  `Resumed Shell`. The project, its folders and the draft are kept.
- Step 9: `profiles.json`, `tui.toml`, `tui-state.toml`, `recovery`,
  `secrets.json` and their locks: `SCRYNE_CLIENT_DIR` holds both of Scry's
  directories, as the guide's Files says.

## 18. Previews: data files, tables, archives, PDF and media

Spec area: 023 Data files 1–4, Binary files 1–2, Archives 1–2, PDF and
media 1, 2 and 4, Fallbacks 1–2
([spec](../specs/023-previews-spec.md), [plan](../specs/023-previews-plan.md)).

Each scenario starts past the Glyph check with `-- --glyphs unicode`, in a
window about 140 columns by 36 rows. The files are in notes' `samples`
folder: `settings.json`, `compose.yaml`, `config.toml`, `rows.csv` (a header
and 1001 rows), `columns.tsv`, `bundle.zip`, `backup.tar.gz`,
`two-pages.pdf`, `clip.mp4`, `tone.mp3`, and `blob.bin`, a binary file of no
known type. Open each with Find file (Ctrl+P, Backspace, part of its name,
Enter), or from notes' Files: expand `notes`, then `samples`. For room,
Maximize Documents (`⊞ Layout`, then Maximize).

The PDF page, the video frame and the media details are made by the
workspace's daemon with `pdftoppm`, `ffmpeg` and `ffprobe` on its host
(`poppler-utils` and `ffmpeg` on Ubuntu, `brew install poppler ffmpeg` on
macOS). Without them, 18.4 shows the fallback naming the missing tool, as
18.5 does on purpose. Capture `45-previews` shows 18.1–18.5's screens in
three themes. On Windows, the same with `tui-sandbox.ps1` and the tools on
`PATH`. Not run by the agent.

### 18.1 JSON, YAML and TOML

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. Open
   `settings.json`.
2. Edit › Preview (Ctrl+K e p).
3. Click the `▾` beside `"scripts": {`, then click it again. Click the
   text of the `"authors": [` line and press Enter, twice. Type a letter.
4. Open `compose.yaml` and `config.toml`, each with Edit › Preview.
5. Select `notes`, New shell here (Ctrl+K a t), Enter, and run
   `printf '{\n  "a": 1,\n  "b" 2\n}\n' > samples/broken.json`. Open
   `broken.json` (Ctrl+K /, as the shell has the keys, then Backspace) and
   choose Edit › Preview.
6. Edit › Source (Ctrl+K e s) on `settings.json`.

**Expected:**
- Step 1: the file opens in Source, one long line as written. Data files
  open in Source; Preview formats them.
- Step 2: the object over lines, in the file's own key order (`name`,
  `version`, `private`, `scripts`, …), highlighted, with `▾` in the gutter
  beside each object and array. The presentation row reads `Following file
  · formatted, read only · Source edits the file`, with `JSON` at its right;
  the status line says `Enter or a click on a marker folds`.
- Step 3: the click folds `scripts` to `▸   "scripts": { … },` and the
  second unfolds it. A click on the text only moves the cursor; Enter
  folds and unfolds `authors`. Typing changes
  nothing: the view is read only.
- Step 4: `compose.yaml` shows `▾ services:` with `web` before `api`, as
  written, and the ports' flow sequence over lines (`- "8080:80"`).
  `config.toml` shows `title = "Notes"` and `owner.name = "Ada"`, then
  `▾ [server]` and the two `[[mirrors]]`.
- Step 5: ``Not valid JSON at line 3, column 7: expected `:` ``, a blank
  line, then the file as written.
- Step 6: Source shows and edits the file as written.

### 18.2 CSV and TSV tables

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. Open `rows.csv`
   and choose Edit › Preview (Ctrl+K e p).
2. Go to line (Ctrl+K s l): `1003`, Enter. Or scroll to the end with the
   wheel.
3. Open `columns.tsv`, Edit › Preview.

**Expected:**
- Step 1: a table: the header
  `id  │city     │region │amount│updated   │note` on the strip's shade,
  rows under it, each column as wide as its
  widest shown cell; the long notes are cut at a third of the view with
  `…` (`restocked after the spring count,…`). The row reads `formatted,
  read only · Source edits the file`, and the status line `↑↓ move the
  cursor · Shift selects · Ctrl+C copies`.
- Step 2: the table ends at `1000│City 1000`, and under it the row
  `Showing 1,000 of 1,001 rows · Source shows all` in the muted colour,
  spanning every column.
- Step 3: `name  │kind   │size│owner` and its four rows, with no notice.

### 18.3 Archives, here and on beta

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. Open
   `bundle.zip`.
2. Click the `▾` beside `docs`, then again. Click `guide.md`'s row. Point
   at Source.
3. Open `backup.tar.gz`.
4. Expand `beacon` on beta and open `release.zip` from its Files.

**Expected:**
- Step 1: the archive opens in Preview, `Archive` at the row's right and
  `read only · entries do not open here` beside the state. A tree, folders
  first: `▾ docs` with `▾ images` (`· logo.png`) and `· guide.md`, then
  `▾ src` with `· main.rs`, then `· CHANGES.txt` and `· README.md`. Each
  file has its size (`689 B`) and date (`2026-03-14 09:30`, UTC) at the
  right in the muted colour; folders a date only.
- Step 2: `docs` folds and unfolds. The click moves the cursor and opens
  nothing. Source is dim: `Source: binary file`.
- Step 3: `▾ backup`, then `▾ 2026` with `· february.md` dated
  `2026-02-01`, before `· notes.md`.
- Step 4: `▾ beacon-1.0` with `▾ bin` first, and `· LICENSE` at `630 B`.
  Beta's daemon reads the listing; the archive never crosses the
  connection (`tests/previews.rs` checks beta's record of reads).

### 18.4 PDF, video and audio

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. Open
   `two-pages.pdf`.
2. Restore Documents (`⊞ Layout`, Maximize again), then maximize it
   again.
3. Views › Toggle inline graphics (Ctrl+K w i), twice.
4. Open `clip.mp4`, then `tone.mp3`.

**Expected:**
- Step 1: it opens in Preview, `PDF` at the row's right, `Rendering…`
  while alpha's daemon makes the page. Then the first page, fitted above
  `2 pages · 650 B` in the muted colour: Kitty or Sixel graphics where the
  terminal has them, half blocks with truecolor under the line `This
  terminal draws no images: shown in half blocks  [ Open in default app ]`.
- Step 2: each size asks the daemon again, and the page is redrawn to fit.
- Step 3: off, `The image is not shown: …`, then the details; on, the page
  again.
- Step 4: the video's frame, then `0:02 · 320×180 · mpeg4 · 7 KiB`. The
  audio file has no picture: `0:02 · mp3 · 4 KiB`, then `artist: Scryne`
  and `title: A tone`. Neither plays; Open in default app (Scenario 4.4)
  does.

### 18.5 Binary files and the fallback

1. `scripts/tui-sandbox.sh --reset -- --glyphs unicode`. Open `blob.bin`.
2. Point at the reason, then at `[ Open in default app ]` (clicking it
   opens the file on this machine), then at Source.
3. Restore Documents (`⊞ Layout`, Maximize), and drag the divider at
   Documents' left to the right as far as it goes. Point at the line. Quit
   (Ctrl+Q).
4. Start alpha's daemon without two of the tools, as the tests do with
   `SCRYNED_TEST_HIDE_TOOLS`, which makes the daemon treat the names it
   lists as missing:
   ```
   scripts/tui-sandbox.sh --reset --no-tui
   scripts/tui-sandbox.sh --stop alpha
   SCRYNED_TEST_HIDE_TOOLS=pdftoppm,ffprobe scripts/tui-sandbox.sh -- --glyphs unicode
   ```
   Open `two-pages.pdf`, then `clip.mp4`.

**Expected:**
- Step 1: it opens in Preview, `Binary` at the row's right, with one line:
  `A binary file of a type Preview does not show  [ Open in default app ]`.
  No `[ Source ]`: Source is unavailable for a binary file.
- Step 2: the status line names the whole reason, then `Click: Open in
  default app, the application its host opens it with; also in the
  palette`, then `Source: binary file`.
- Step 3: where the line does not fit, the reason is cut with `…`, and the
  button gives way before the reason does; pointing names the whole
  reason.
- Step 4: `Needs pdftoppm, which alpha's host does not have: install it
  there  [ Open in default app ]`, and for the video the same naming
  `ffprobe`. The next `--reset` starts alpha with every tool.

## Checking without an interactive terminal

`scry tui --snapshot WxH [--keys k1,k2,…] [--glyphs SET]` prints one screen as
text and exits. Get the environment from `scripts/tui-sandbox.sh --no-tui`.
Key names: `up`, `down`, `left`, `right`, `enter`, `esc`, `tab`, `space`,
`pageup`, `f1`, `ctrl+k`, `shift+tab`, and single characters. A snapshot never
copies, opens or writes client state: it prints any host action to stderr.
Keys are pressed before documents finish loading, so typed edits cannot be
checked this way.

```
scry tui --snapshot 150x34                          # the start screen
scry tui --snapshot 120x30 --keys ctrl+k,enter      # the Ctrl+K menu
scry tui --snapshot 120x30 --keys ctrl+p           # the command palette
```
