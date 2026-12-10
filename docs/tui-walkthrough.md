# Scry TUI walkthrough

A hands-on guide to the `scry tui` prototype of spec 014
([spec](../specs/014-tui-prototype-spec.md), [plan](../specs/014-tui-prototype-plan.md)).
Each scenario below covers one spec area against two throwaway sandbox
workspaces. Phase 08 of the plan lists the observations to record and points
back to these scenario numbers. Scenarios 9 and 10 cover spec 016's file and
folder operations and draft recovery
([spec](../specs/016-file-operations-spec.md), [plan](../specs/016-file-operations-plan.md)).
Terms follow [the TUI design](tui-design.md).

Every scenario starts from `--reset`, so it begins with known fixtures. A part
that continues from an earlier one, or restarts without `--reset`, says so and
runs on in the same sandbox.

## How to find commands

You never need to memorize a key. Every command can be reached three ways:

- **Palette:** press Ctrl+P (or F1, or Ctrl+Shift+P), or click **F1 Palette**
  at the right end of the status line. It opens with `>` typed, listing
  commands. Type part of a name, such as `layout` or `shell`, and press Enter.
  Commands that cannot run show the reason next to their name. Backspace past
  the `>` and it becomes Find file; type `>` there to return to commands.
- **Menu:** press Ctrl+K, or click **Ctrl+K Commands**. Hints appear after a
  moment. Press a category letter, then a command letter. Ctrl+K then Enter
  opens the menu for browsing with the arrow keys; its first row is
  **Command palette** (`/`).
- **Context menu:** right-click a row, tab, view or Preview block, or press
  Ctrl+K then `.` (or Shift+F10). Right-click selects the row or block under
  the pointer first, so the menu acts on what you clicked.

**Help › Keyboard shortcuts** (Ctrl+K ? k) lists every command and its keys.

The steps below name the command and give its keys in parentheses. "Ctrl+K a n"
means press Ctrl+K, then `a`, then `n`. The status line always shows where
typing goes (`Input → …`). Palettes and menus show what a command will act on
(`Target: …`).

A focused terminal receives every key except Ctrl+K, including Ctrl+Q, Ctrl+C
and F1. With a terminal focused, use Ctrl+K or the mouse.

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
- Both daemons offer two launch profiles: **Shell**, and **Fixture agent**. The
  fixture agent prints, asks `Continue? [y/n]`, waits for an answer and then
  finishes, reporting each state as an agent's hooks would.

## 1. Sandbox

Spec area: Sandbox; Acceptance 1.

1. Run `scripts/tui-sandbox.sh --reset` (Windows: `-Reset`).
2. Answer the Glyph check with Enter.
3. Projects lists `alpha` with `atlas` and `notes`, and `beta` with `beacon`.
   Expand `atlas` (select it and press →, or double-click it).
4. Quit (Ctrl+Q). The script prints `stopped alpha` and `stopped beta`.
5. Run `scripts/tui-sandbox.sh --reset --no-tui`, then `scripts/tui-sandbox.sh --stop`.

**Expected:**
- Step 3: `atlas` and `beacon` show `3 files · 1 review`. `atlas` shows Agents
  and shells (No agents or shells), Changes (`atlas on main  1 ahead`, `README.md`,
  `TODO.md  untracked`, `docs/design.md`) and Files (the project root, which
  → expands to browse its folders).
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
- Once several kinds of state compete for the row, `atlas`'s summary switches
  from words to glyphs with counts, such as `󰭙1 󰷈3 󰜘1` in nerd.
- The choice is saved in `app/target/tui-sandbox/client/tui.toml` and the check
  does not return on the next start without `--reset`.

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
- Summaries draw `Δ` for changed files.
- When narrow, summaries fall back from words to glyphs and then wrap.
  Selection stays put, and inactive projects stay collapsed.
- An override that does not fit the set (for example two cells wide) is
  refused with a notice. The set's own glyph is used instead.

## 3. Layout and discovery

Spec area: Layout and discovery 1–5.

### 3.1 Navigator and Focus mode

1. `scripts/tui-sandbox.sh --reset`.
2. Expand `atlas` and open `README.md` from its Changes (select it and press Enter).
3. Select `beacon` and activate it: right-click › Activate project (Ctrl+K p a).
4. Toggle Focus mode (Ctrl+K p f), then toggle it again.

**Expected:**
- Focus mode is on at start: the Projects title shows `Focus mode`.
- Step 3: the README tab is hidden and `atlas` collapses. Only `beacon`'s
  work shows.
- Step 4: with Focus mode off, the README tab returns. With it back on, it
  hides again.
- The focused view has a heavy border and `▶` in its title, and the status line
  names it after `Input →`. The command target appears as `Target: …` in every
  palette and menu.

### 3.2 Palette, menus, context menus and help

1. `scripts/tui-sandbox.sh --reset`.
2. Click **F1 Palette**, type `layout`, and look at the list. Press Esc.
3. Click **Ctrl+K Commands**, browse with ↑↓ and Enter into a category, then
   Esc. Press Ctrl+K and wait: the hints appear after about 300 ms. Press `w`.
4. Right-click `atlas`, then right-click `README.md` in its Changes.
5. Open Help › Keyboard shortcuts (Ctrl+K ? k) and scroll it.
6. Press Ctrl+K then `z` (a key with no command).

**Expected:**
- The palette's filter reads `Search: >layout` and ranks `Switch layout` first.
  Commands that cannot run say why, such as `Save  select an open document
  first`. Only the selected row is marked `›`.
- The menu shows **Command palette** (`/`), then categories `f e s p a g w i ?`. Ctrl+K w shows the Views and
  layout commands with their letters.
- Right-click selects the row first. Context menus offer the item's own
  commands. For `README.md` these are Open,
  Copy path, Copy relative path, Open in default app, Show in file manager,
  New shell here and New agent here.
- Step 6 reports `Ctrl+K z is not a command` and nothing else happens.

### 3.3 Named layouts and routing

1. `scripts/tui-sandbox.sh --reset`.
2. Open `README.md` from `atlas` › Changes, and start a shell: select `atlas`,
   Agents › New shell here (Ctrl+K a t). The sandbox has one shell profile, so
   the shell starts without a picker.
3. Views › Switch layout (Ctrl+K w l): choose **Agents centered**, then
   **Shared work tabs**, then **Documents centered**.

**Expected:**
- Documents centered: Attention above Projects on the left, Documents above
  Terminals in the middle, and Agents on the right. The README opens in
  Documents and the shell in Terminals.
- Shared work tabs: Agents and **Work** groups. Documents and terminals route
  to Work as tabs.
- Each switch moves whole tabs to the new layout's groups. No agent or shell
  is started or ended: the Agents and shells list in Projects stays the same.
- The shell's tab is titled `Shell · atlas`: its profile and last folder,
  never a whole path.

### 3.4 Moving, splitting and resizing by mouse and keyboard

1. Continue from 3.3 (Documents centered).
2. Drag the README tab onto the Agents group. Drag it back onto the right edge
   of Documents.
3. Drag the border between Documents and Agents. Then use Views › Resize split
   (Ctrl+K w s): arrows move the borders, Enter keeps and Esc undoes.
4. With the README focused, use Views › Move panel to group (Ctrl+K w m) and
   Split group right (w r).
5. Move focus: Ctrl+K then an arrow, Ctrl+K Tab or F6 to cycle groups, and
   Views › Focus view (Ctrl+K w f) to pick by name.
6. Views › Hide area (Ctrl+K w h), then Show hidden areas (w e).

**Expected:**
- While dragging, the status line says `Drop: move to …` or `Drop: split …`.
- Each drag has a command that does the same.
- Moving or splitting a Temporary tab (italic `~` in its title) makes it Kept.
- A tab holds one view: there is no Split tab or Treat tab as. A state saved
  by an earlier version with a split tab restores each view as its own tab.
- A palette or menu captures its target when it opens. Background updates
  never change the target.

### 3.5 Compact collapse, too small, and restart

1. Continue from 3.4. Narrow the window step by step to about 70 columns, then
   to about 40, then widen it again.
2. Shrink the window below 20×6.
3. Move a tab, close another (Close view, Ctrl+W), switch to Agents centered,
   then quit.
4. Run `scripts/tui-sandbox.sh` (no reset).
5. Press Ctrl+] in the Projects panel.

**Expected:**
- Step 1: areas hide in priority order and the status line says
  `Compact: Agents hidden`. The focused group never hides, and hidden areas come
  back as the window widens.
- Step 2: `Terminal too small: W×H; Scry needs 20×6`.
- Step 4: the TUI restores Agents centered, your manual placement and the
  closed tab's absence (`client/tui-state.toml`).
- Step 5: nothing happens. Ctrl+] never exits the TUI.

## 4. Terminals and file actions

Spec area: Terminals and file actions 1–4.

### 4.1 Agent attention, from request to dismissal

1. `scripts/tui-sandbox.sh --reset`.
2. Select `atlas`; Agents › New agent here (Ctrl+K a n). With one agent
   profile, **Fixture agent** starts without a picker.
3. Wait about 2 seconds. Then Attention › Next item needing input (Ctrl+K i n),
   or click the item in the Attention panel.
4. Type `y` and Enter in the agent's panel.
5. When it reports done, focus Attention (Ctrl+K i a), select the item (↓ or
   click), and Attention › Dismiss attention (Ctrl+K i d).

**Expected:**
- Step 2: the agent's panel opens in Agents, showing
  `fixture agent: reading the fixtures...`. Its footer reads
  `control free · W×H · Ctrl+K commands`.
- Step 3: Attention shows 1 with the input glyph and `alpha · atlas · Fixture
  agent`. `atlas`'s summary counts it.
- Step 4: the request clears, then a completion appears (`done*`).
- Step 5: Attention returns to `Nothing needs you`.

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
  its history view, whose status line reads `History view` with how far back
  it is. There PageUp, PageDown and the arrows scroll instead of reaching the
  shell. Esc returns to the live screen and sends nothing. A typed key returns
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
2. Note the size in the shell's footer (`W×H`). Move focus around, hide and
   show areas (Ctrl+K w h / w e) and collapse by narrowing.
3. Resize the window. Then drag a border, finish Resize split (Ctrl+K w s,
   Enter), and run Agents › Fit terminal to panel (Ctrl+K a f).
4. In a second terminal, run `scripts/tui-sandbox.sh --no-tui` and the command
   it prints, at a different window size. Open the same shell from `atlas` ›
   Agents and shells.
5. In the second TUI, type into the shell, then take control (Ctrl+K a c).
   Then Fit (Ctrl+K a f) in the first TUI.

**Expected:**
- Step 2 never changes the size. The view pads or clips the screen at the
  upper left.
- Step 3: each deliberate resize fits the shell once.
- Step 4: the second TUI observes the same screen at the shell's size,
  padded or scrolled, and sends no resize on attach.
- Step 5: the footer shows who holds control. Fit never takes another client's
  control. A refused size applies when you next type in that TUI.
- Afterwards, run `scripts/tui-sandbox.sh --stop`.

### 4.4 File and folder actions

1. `scripts/tui-sandbox.sh --reset`.
2. Right-click `alpha` › `atlas` › Changes › `README.md` and run, in turn: Copy
   path, Copy relative path, Open in default app, Show in file manager (the
   label is Show in Finder on macOS, Show in Explorer on Windows).
3. Right-click the `atlas` root under Files, and New shell here.
4. Right-click `beta` › `beacon` › Changes › `README.md`.
5. Repeat Copy path in a session without a system clipboard, such as SSH, tmux
   without `set-clipboard on`, GNU screen or the Linux console.

**Expected:**
- Step 2: the absolute host path and `README.md` reach the clipboard. The file
  opens in the default app. The file manager opens with the file selected.
  A program file is asked about before it is opened.
- Step 3: a shell starts in the atlas folder, in the `atlas` project, and opens
  in Terminals.
- Step 4: Open in default app and Show in file manager are disabled with
  `beta is not on this machine; opening on its host needs the daemon's host
  open request, which the next protocol adds`. Copy still works.
- Step 5: Copy uses OSC 52, or opens a copy dialog whose text you can select
  with the terminal's own mouse. Scry releases mouse capture while it is open.

## 5. Documents and visual rendering

Spec area: Documents and visual rendering 1–4.

### 5.1 Preview, Source and Diff

1. `scripts/tui-sandbox.sh --reset`.
2. Open `atlas` › Changes › `README.md` (select and press Enter).
3. Scroll down with PageDown or the wheel to the diagram, then back up.
4. Switch with the header's `[ Source │ Preview │ Diff ]` control (point at a
   segment, then click), or Edit › Source (Ctrl+K e s), Edit › Preview (e p)
   and Git › Diff (Ctrl+K g d).
5. Git › Diff against… (Ctrl+K g t): choose Staged changes, then Unstaged.
   Repeat on `docs/design.md`.
6. Views › Toggle inline graphics (Ctrl+K w i), twice.
7. Help › About (Ctrl+K ? a).

**Expected:**
- The tab is titled `~README.md` (italic `~`: Temporary), with the header
  `[ Source │ Preview │ Diff ] Following file`. The control reads as a button
  group, not as tabs: the active segment is reversed, the one under the
  pointer is underlined and named in the status line (`Click: show Diff`), and
  an unavailable one is dim and says why when clicked.
- Preview draws the checkerboard PNG, the SVG and the Mermaid flowchart as
  pictures: Kitty or Sixel graphics where the terminal supports them, half
  blocks otherwise. The external image shows its alt text and a reason, and is
  never fetched. Code blocks are highlighted.
- Source shows numbered lines. Switching views keeps your place.
- Diff reads `Diff · Saved working tree vs HEAD · read only`, with the patch
  from the daemon's Git. Staged and unstaged targets change it, and
  `docs/design.md` has a staged change.
- With graphics off, pictures become their text and a reason.
- About names the graphics protocol detected.
- In a narrow Documents column, fallback reasons are cut at the column's width.
  They are not wrapped.

### 5.2 Temporary and Kept tabs

1. `scripts/tui-sandbox.sh --reset`.
2. Open `README.md`, then `TODO.md`, from `atlas` › Changes with Enter.
3. Files › Keep open (Ctrl+K f k). Open `docs/design.md`.
4. Double-click `README.md` in the navigator.

**Expected:**
- Step 2: `TODO.md` replaces the Temporary `README.md` tab.
- Step 3: `TODO.md` stays, and `docs/design.md` opens as a new Temporary tab.
- Step 4: README opens Kept (no `~`).

### 5.3 Following file refresh

1. `scripts/tui-sandbox.sh --reset`. Open `atlas` › Changes › `README.md`.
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

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`, then its root under
   Files (select it and press →), then `images`.
2. Select `checker.png` and press Enter. Switch to Source.

**Expected:** Preview shows the picture. Source says the file is binary. The
file is unchanged, so it is not in Changes: Files and Find file open any file.

### 5.5 Highlighted code

1. `scripts/tui-sandbox.sh --reset`. Activate `atlas`.
2. Find file (Ctrl+P, Backspace), type `routes`, and open `src/routes.rs`.
3. Open `tools/tasks.py` the same way, or from Files under the `atlas` root.
4. Point at Preview in each header.

**Expected:** each opens in Source with numbered lines and Rust or Python
syntax colours (keywords, strings, comments). Preview is dim: it renders
Markdown and images, and the status line says so. Diff is available, though
the files are unchanged. Typing edits them as in 6.1.

## 6. Editing and saving

Spec area: Editing and saving 1–3.

### 6.1 Preview edits, Source edits and shared undo

1. `scripts/tui-sandbox.sh --reset`. Open `atlas` › Changes › `README.md`.
2. In Preview, select the task `Open this file in Preview` (↑↓ or click) and
   press Space (or Edit › Toggle checkbox, Ctrl+K e x). Then right-click the
   task `Toggle this checkbox from Preview` › Toggle checkbox.
3. Select the paragraph under `# Atlas` and press Enter (or Edit › Add comment
   here, Ctrl+K e c). Press Tab to cycle the label (Note, Question, Decision,
   Reply), type a line, and press Esc.
4. Select the `Question` quote and press Enter (Edit › Reply to comment,
   Ctrl+K e a). Type a reply.
5. Switch to Source (Ctrl+K e s) and type a few characters. Undo (Ctrl+Z, or
   Edit › Undo) back through every change, from Source and from Preview. Redo
   (Ctrl+Y or Ctrl+Shift+Z). Ctrl+Shift+Z redoes only where the terminal
   delivers it apart from Ctrl+Z. Scry asks for that through the kitty keyboard
   protocol (kitty, Ghostty, foot, WezTerm, recent Alacritty); `[keyboard]
   disambiguate = false` in `tui.toml` turns the request off.
6. Save (Ctrl+S, or Files › Save).

**Expected:**
- Right-click selects the task under the pointer, so Toggle checkbox (and Add
  comment and Reply) act on it, whatever was selected before.
- Each change shows in both Source and Preview. The header changes to
  `Editing draft`, and a Temporary tab becomes Kept.
- Comments and replies are typed straight into the text as quotes, from the
  first character.
- Undo and redo walk one shared history across both views.
- After Save the header returns to `Following file`, the tab stays Kept, and
  the file on disk has the edits (see Git › Diff).
- Right after the save, `Newer version available` may show briefly, until the
  hash-first read finds the same text.

### 6.2 A changed server file and Review

1. `scripts/tui-sandbox.sh --reset`. Open `README.md` and type in Source
   without saving.
2. From a shell, append to the file:
   `printf '\nServer line.\n' >> README.md`.
3. Save (Ctrl+S).
4. Files › Review changes (Ctrl+K f v). Try `k` Keep my draft, `t` Take server
   text (then Ctrl+Z), `c` Copy draft, and Esc.
5. Close the tab with Close view (Ctrl+W) while it has a draft.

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
   `big.md` from Changes, switch to Source, type a character, and Save. Immediately run `scripts/tui-sandbox.sh --stop alpha`.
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
- Typing in `big.md` stays responsive while Preview lays it out again after
  each edit.

### 6.4 Browse, find and create a file

Spec area: Layout and discovery 2; Editing and saving 1 and 3. This is the
draft-a-spec-then-hand-it-to-an-agent flow, with no outside editor.

1. `scripts/tui-sandbox.sh --reset`.
2. Select `notes` and activate it (Ctrl+K p a). Under its Files, select the
   root and press → (or Enter, or double-click). Select `ideas.md` and press
   Enter. Press ← on the root to collapse it, and → to expand it again.
3. Activate `atlas`. Find file (Ctrl+P then Backspace, or Ctrl+K f o): look at the list, then
   type `check`. Clear the query with Backspace, type `changelog`, and open
   `CHANGELOG.md` with Enter.
4. Right-click the `atlas` root under Files › New file here (or select it and
   press Ctrl+K f h). Type `drafts/spec.md` and press Enter. Then try `../x.md`
   and an empty name.
5. Change the name to `docs/spec.md` and press Enter. Type a few lines, such as
   `# Spec` and a sentence, and Save (Ctrl+S). Type another line and Save again.
6. Expand `docs` under the `atlas` root. Right-click `docs` › New agent here
   (Ctrl+K a n); answer `y` when it asks. Then
   right-click `docs` › New shell here (Ctrl+K a t) and run `pwd; ls`.
7. Focus the `docs/spec.md` tab and Close view (Ctrl+W). Run New file here on
   the `atlas` root again with `docs/spec.md`, type a different line, and Save.
8. Files › Review changes (Ctrl+K f v), then Esc. Close view (Ctrl+W) and
   choose Discard and close. In a shell in `atlas`, run `cat docs/spec.md`.

**Expected:**
- Step 2: the root shows `Listing…` briefly, then folders first and then
  files, with `.git` left out. `ideas.md` opens in a Temporary tab with
  `Following file`. Expanding again lists the folder afresh.
- Step 3: before typing, Find file lists `atlas`'s changes and roots. Typing
  adds matching file names from the daemon, such as `images/checker.png`, after
  a moment (`searching names…` shows meanwhile). A changed file is listed once,
  as its change. `CHANGELOG.md` opens.
- Step 4: the prompt shows the folder (`In …/atlas · alpha › atlas`). `drafts`
  does not exist, so the draft opens saying Save makes `drafts` and creates
  the file; nothing is on disk until Save. `../x.md` and an empty name are
  refused with the reason before anything is sent.
- Step 5: a Kept tab opens in Source with `Editing draft · new file` and an
  empty text. Nothing is on disk until the first Save, which says `Created
  docs/spec.md`. The header returns to `Following file`, and `spec.md` appears
  under `docs` in Files and as untracked in Changes. The second Save replaces
  the file.
- Step 6: the agent starts in the `atlas` project (its Agents and shells list
  shows it),
  in the `docs` folder. The shell's `pwd` ends in `atlas/docs`, and `ls` lists
  `spec.md` beside `design.md`: the spec is there for an agent to read.
- Step 7: the draft opens with a notice that `docs/spec.md` already exists and
  that saving conflicts. Save says it already exists, nothing was written and
  the draft is kept. The document stays in `Editing draft`.
- Step 8: Review shows `Base · none: a new file`, your draft and the file on
  disk. `cat` shows the text from step 5, unchanged.

## 7. Scripted scenarios

Spec area: Editing and saving 4. **Scripted: these are not live.** The
protocol and prototype do not do these yet, so each is a labeled walk-through
that writes nothing.

1. `scripts/tui-sandbox.sh --reset`.
2. Open Help › Scripted scenarios (Ctrl+K ? s, or type `scripted` in the
   palette). Run each:
   - Save as: a scratch to a new file
   - Restore defaults with an affected draft
   - Restore defaults when the backup fails
3. Follow every branch, including Cancel and Esc.
4. Try Files › New scratch (Ctrl+N).

**Expected:**
- Each dialog is titled `Scripted scenario · …` and starts with `Scripted: this
  protocol and prototype do not do this yet. Nothing here writes a file.`
- Each path ends by saying nothing was written. `git status` in
  `work/alpha/atlas` and the files in `client/` are unchanged.
- New scratch is unavailable and points to the scripted scenarios.

## 8. Connection loss and reconnect

Spec area: Scope (connection loss, reconnect and refusals), Layout and
discovery 2.

1. `scripts/tui-sandbox.sh --reset`. Open `beacon` › Changes › `README.md` and
   expand `atlas`.
2. In another terminal: `scripts/tui-sandbox.sh --stop beta` (Windows:
   `-Stop -Only beta`).
3. Look at Projects, the README tab and Help › About (Ctrl+K ? a).
4. Restart beta: `scripts/tui-sandbox.sh --no-tui`. Wait, or run Projects ›
   Reconnect workspace (Ctrl+K p r) with `beta` selected, or Reconnect all
   workspaces (Ctrl+K p c).

**Expected:**
- Step 3: `beta` shows `Disconnected  unknown`, the error and a retry
  countdown. Its counts show as unknown or stale, never zero. Its document is
  marked stale. `alpha` stays live and usable. About lists beta as `remote
  route · disconnected`.
- Step 4: beta reconnects on its own or on Reconnect. Its rows and the
  document recheck after the resync, and focus does not move.

## 9. File and folder operations

Spec area: 016 TUI 1–6, Between workspaces, CLI.

The commands are in Files: New folder (Ctrl+K f w), Rename (f e), Move to…
(f x), Copy to… (f y), Duplicate (f d), Move to Trash (f t) and File
operations in progress (f j). A file's or folder's context menu, in Changes or
Files, offers the same; a root offers New file here and New folder. New file
here with new folders in its name is Scenario 6.4, steps 4 and 5.

Dialogs and notices show whole host paths. Below, `…/atlas` stands for
`app/target/tui-sandbox/work/alpha/atlas` and `…/beacon` for
`app/target/tui-sandbox/work/beta/beacon`, under the repository root. A
notice too long for the status line is cut at its end, and a dialog wraps a
long path.

### 9.1 New folder

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`.
2. Right-click the `atlas` root under Files › New folder (or select it and
   press Ctrl+K f w). Type `drafts/june` and press Enter.
3. Select the root and press → to expand it, then expand `drafts`.
4. New folder on the root again with `drafts/june`. Then once more with
   `README.md`, and press Esc.

**Expected:**
- Step 2: the dialog reads `In …/atlas · alpha › atlas` and `Name:
  drafts/june`, and says that missing folders are made. The status line says
  `Made folder …/atlas/drafts/june`.
- Step 3: `drafts` is listed under the root, with `june` inside it.
- Step 4: `…/atlas/drafts/june is a folder already`. With `README.md` the
  dialog stays open with `Not done: a file is in the way at
  …/atlas/README.md; type another name`, and nothing is made.

### 9.2 Rename, with an open document following it

1. `scripts/tui-sandbox.sh --reset`. Open `atlas` › Changes › `README.md`
   (select it and press Enter).
2. Right-click `README.md` in Changes › Rename (Ctrl+K f e). Erase the name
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
  `~GUIDE.md`, still `Following file` with the same text, and Changes lists
  `GUIDE.md  untracked`.
- Step 4: refused with `Not done: a name only, no folders; Move to… moves it to
  another folder`.

### 9.3 Copy to…, Move to… and Replace

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`, then its root under Files
   (select it and press →).
2. Right-click `CHANGELOG.md` under the root › Copy to… (Ctrl+K f y). The
   location browser opens at the file's folder with `✓ Copy here: …/atlas`
   selected. Press ↓ to `▸ docs` and → (or Enter) to open it. `✓ Copy here:
   …/atlas/docs` is selected: press Enter.
3. Open the root's `CHANGELOG.md` (select it and press Enter). Right-click it
   under the root › Move to… (Ctrl+K f x), and choose `docs` as in step 2.
4. Press `r` (Replace). Then, in another terminal, run
   `printf 'Moved line.\n' >> app/target/tui-sandbox/work/alpha/atlas/docs/CHANGELOG.md`.
5. Right-click `README.md` › Move to…, press ← three times, then Esc.

**Expected:**
- Step 2: the dialog reads `Copy …/atlas/CHANGELOG.md · alpha › atlas`, then
  `To: alpha › atlas › …/atlas/docs` above the folder rows, `Name:
  CHANGELOG.md`, and `↑↓ select · → or Enter opens · ← up · Enter on ✓
  chooses`. Then `Copied CHANGELOG.md to …/atlas/docs/CHANGELOG.md`, and
  Changes lists `docs/CHANGELOG.md`.
- Step 3: **Name in use** says `A file is already at
  …/atlas/docs/CHANGELOG.md.` and `Replace sends that file to Trash first,
  then moves this here; or type another name.`
- Step 4: `Moved CHANGELOG.md to …/atlas/docs/CHANGELOG.md; what was there went
  to Trash`. The copy from step 2 is now
  `app/target/tui-sandbox/alpha/trash/CHANGELOG.md`, and `CHANGELOG.md` is gone
  from the root. The open `CHANGELOG.md` tab followed the move: the line
  appended to `docs/CHANGELOG.md` appears in it within a few seconds.
- Step 5: ← steps up to `To: alpha › atlas › choose a folder` (the project's
  roots), then `To: alpha › choose a project`, then `To: choose a workspace`,
  which lists `alpha` and `beta`. Esc moves nothing.

### 9.4 Duplicate

1. `scripts/tui-sandbox.sh --reset`. Expand `atlas`, then its root under Files.
2. Right-click `docs` under the root › Duplicate (Ctrl+K f d), and press Enter.
3. Right-click `README.md` under the root › Duplicate, and press Enter. Do it
   once more, then press Esc.

**Expected:**
- Step 2: the dialog reads `Duplicate …/atlas/docs · alpha › atlas`, `Name:
  docs copy` and `The copy goes beside it.` Then `Duplicated docs as
  …/atlas/docs copy`: `docs copy`, holding `design.md`, is listed under the
  root and as untracked in Changes.
- Step 3: the name offered is `README copy.md`. The second time, **Name in
  use** names `…/atlas/README copy.md`.

### 9.5 Move to Trash, Deleted on host and restore

1. `scripts/tui-sandbox.sh --reset`. Open `atlas` › Changes › `TODO.md`.
2. Right-click `TODO.md` in Changes › Move to Trash. Read the question, then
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
2. Expand `atlas`, then its root under Files. Right-click `bulk` › Copy to….
   Press ← three times to `To: choose a workspace`, ↓ to `beta`, then Enter
   three times (beta, `beacon`, its root), and Enter on `✓ Copy here:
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

1. `scripts/tui-sandbox.sh --reset`. Open `atlas` › Changes ›
   `docs/design.md`, then expand atlas's root under Files.
2. Right-click `docs` under the root › Move to…. Press ← three times, ↓ to
   `beta` and Enter, Enter on `beacon`, Enter on its root, then Enter on
   `✓ Move here: …/beacon`.
3. Press `n` (Another name). Erase `docs`, type `atlas-docs` and press Enter.
4. In another terminal, run
   `printf 'Moved line.\n' >> app/target/tui-sandbox/work/beta/beacon/atlas-docs/design.md`.
   Click the `design.md` tab's text and scroll to its end (PageDown).
5. Select `beta` › `beacon` and press → to expand it.

**Expected:**
- Step 2: the browser reads `To: choose a workspace`, then `To: beta ›
  choose a project`, `To: beta › beacon › choose a folder`, and the root's
  folders. beacon has a `docs` folder, so **Name in use** says `A folder is
  already at …/beacon/docs.` Nothing has changed.
- Step 3: `Moved docs to …/beacon/atlas-docs`. Scry read each file from alpha,
  created it in beta and checked its SHA-256, and only then deleted atlas's
  `docs` permanently: it is not in `app/target/tui-sandbox/alpha/trash`.
  `docs` is gone from atlas's Files.
- Step 4: the `design.md` tab followed the file to beta: the appended line
  is at its end, after `A staged task`.
- Step 5: beacon's Changes lists `atlas-docs  untracked`. In Focus mode the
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
     SCRYNED_CONFIG="$PWD/app/target/tui-sandbox/alpha/settings.jsonc" \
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

1. `scripts/tui-sandbox.sh --reset`. Open `atlas` › Changes › `README.md`,
   switch to Source (Ctrl+K e s) and type `Kept across a crash. `. Wait two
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
4. Type another line and wait two seconds. Close view (Ctrl+W) and press `d`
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
