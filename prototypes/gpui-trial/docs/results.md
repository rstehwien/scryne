# GPUI integration trial: results

A record of the GPUI trial, kept with the prototype. The current plan is [docs/design.md](../../../docs/design.md).

Trial date: 2026-10-30. Prototype: [prototypes/gpui-trial](../README.md).

This is the second runnable component trial. It repeats the
[FlexLayout trial](../../flexlayout-trial/docs/results.md) in Rust with GPUI to see whether a native
GPU-rendered stack is a realistic alternative: faster and lighter, possibly better
looking, and without WYSIWYG Markdown, which the owner has relaxed to source
editing plus a rendered preview. It does not select GPUI or any component. The
owner has not yet judged how it feels or looks in a real window.

## Evidence labels

| Label | Meaning |
| --- | --- |
| **Observed** | Passed or failed an automated check in `cargo run --features trial --bin trial` (64 checks, two runs per invocation, identical outcomes across four runs). |
| **Dev check** | Asserted by a per-module headless example (`examples/dev_*.rs`). |
| **Measured** | Measured on the real windowed release build with `/proc` sampling (three runs per display server). |
| **Package** | Read from crate sources, metadata, or `cargo tree`. |
| **Docs** | Library documentation claim. Not verified here. |
| **Not tested** | Out of scope or not exercised. |

## Environment and versions

- **Machine:** Ubuntu 26.04.1 LTS, kernel 7.0, rustc 1.99.0. AMD Ryzen AI Max+ 395 with integrated Radeon graphics (amdgpu, Vulkan). GNOME 50 on Wayland; X11 was tested through XWayland.
- **Automated trial:** a debug build on GPUI's *test platform*, with a real text system (cosmic-text and system fonts) and wgpu's headless renderer. Views, layout, text shaping and GPU rendering are real. Window management, input methods, the clipboard and frame pacing are simulated. No display server is involved.
- **Real window:** release builds ran on Wayland and X11. Process, memory, CPU and GPU behavior was measured, but nobody looked at the window. The machine has no screenshot tools, and GNOME blocks window capture for scripts.

| Package | Version | License |
| --- | --- | --- |
| gpui-kit (includes gpui-component, gpui-base) | 0.8.1 | Apache-2.0 |
| gpui-pre (Zed GPUI snapshot of zed@08cbb88, 2026-10-25) | 0.3.10 | Apache-2.0 |
| alacritty_terminal | 0.26.0 | Apache-2.0 |
| notify, regex, async-channel, polling, data-url, signal-hook | pinned in `Cargo.toml` | MIT / Apache-2.0 |

## Choosing the GPUI base

Research was done before building, from crate metadata, repositories and the
crates.io API (**Package**):

- **Upstream GPUI.** The `gpui` 0.2.2 on crates.io is from 2025-10-22, predates the 2026 platform split, and still uses blade on Linux. Current Zed `main` cannot be published as-is, because it depends on git crates. Depending on Zed by git works, but comes with no component library and frequent breakage.
- **gpui-ce** (community fork):
  - It is usable. It has the nicer styling primitives: squircles, backdrop blur, gradient borders.
  - Its component fork is git-only for 0.3 and about 245 commits behind Longbridge. Its upstream sync is about 8 weeks stale.
  - No terminal crate targets it.
  - It requires vouching and bans LLM-authored commits, which would block contributing fixes back from this kind of session.
- **GPUI Kit** (gpui-kit.com) is Longbridge's **gpui-component**, renamed: the same repository and the same crates. It pins `gpui-pre`, a weekly crates.io snapshot of Zed's GPUI published by the same maintainer, not gpui-ce. That is why GPUI Kit and gpui-ce are incompatible.
  - It has the most activity: 18.8k stars, weekly releases, and about 250 commits in 30 days.
  - It provides a dock, editor, Markdown `TextView`, `Diff`, tree, command palette, and themes.
  - **This trial uses it.**
- **Zed's GPL crates are not usable as code here.** Zed's `terminal`, `terminal_view`, `editor`, `workspace`, `ui` and `markdown` crates are GPL-3.0-or-later; only the `gpui*` crates are Apache-2.0. They served as design reading only.

## Design under test

The ownership model is the same as the Electron trial's:

- Terminal sessions (PTY, `alacritty_terminal::Term`, reader thread) live in a `Sessions` global.
- Documents (one buffer per path, holding the editor state, undo and cursor) live in a `Documents` global.
- Dock panels only hold handles to them.

**Area.** A Scryne area is a GPUI Kit edge dock: the bottom "Utilities" dock holds a horizontal split of two tab groups, and can be collapsed and revealed.

**Pieces built for the trial:**
- the terminal element;
- the explorer;
- the picker;
- attention badges;
- a tab overflow menu;
- layout persistence factories;
- a custom theme.

## Layout results

| Behavior | Evidence | Result |
| --- | --- | --- |
| Move a terminal tab to another group; split it into a new group | Observed | Same session id and pid; output kept; **same panel entity** (no rebuild). |
| Move a dirty Markdown document into the bottom area's group | Observed | Content, dirty flag, undo and cursor kept; 0 panels rebuilt. |
| Collapse, reveal, collapse the Utilities area | Observed | State kept. |
| Zoom a group and restore | Observed | State kept. |
| Pointer drag of a tab onto another group (simulated mouse events) | Observed | Moved; drag preview active mid-gesture; same pid and entity. |
| Rebuild the dock from its own JSON | Observed | All 6 panel entities recreated. Terminals reattached to the **same live PTYs**; the document reattached to the **same buffer**, still dirty, with cursor and undo. |
| Simulated restart: a new app instance loads the saved JSON | Observed | Structure identical (53 panels). Terminals are **new processes**. |
| Unsaved document after restart | Observed (fails, expected) | Lost: scratch persistence was not implemented, the same as in the Electron trial. |
| 40 extra `README.md` tabs from different repositories | Observed | Tabs show `README.md repo-033` when names collide. The overflow menu lists all 42 tabs with their paths, and selecting one works. |
| Searchable picker | Observed | `readme repo-033` focused that tab; `tunnel` revealed a tab inside the collapsed area. Opens with Ctrl+K from editors and with Ctrl+Shift+K from terminals. |
| Attention in a hidden area | Observed | A watch-pattern match in a collapsed terminal raised the status-bar and title-bar badges within ~40 ms. Ctrl+Shift+A opened the area and selected the tab, with the same pid. |
| Watch pattern on a prompt without a newline (`Password: `) | Observed | Raised in ~60 ms. |
| Open an already-open file from the tree or an action | Observed | The existing panel was focused, with no duplicate. |

**Kit behavior differences from FlexLayout** (Package, Observed):

- **Overflow:** GPUI Kit's dock tab bar only scrolls when crowded. The overflow dropdown was added in the trial's own dock skin, about 250 lines. Kit's `TabBar` has a `menu` option, but the dock doesn't enable it.
- **Docks:** edge docks exist only at left, bottom and right; there is no top dock. Each edge dock holds a full split tree, so an area can contain several groups. That is more flexible than a FlexLayout border, which shows one tab at a time.
- **Moving into a collapsed area:** this opens it. In FlexLayout the panel moved in while the area stayed hidden.
- **Collapsed area:** a collapsed bottom area keeps a strip of tab titles.
- **Single-panel group:** a group holding one panel shows a panel header instead of a tab bar.
- **Not provided:** floating panels and pop-out windows. Neither was tested in either trial.
- **Docs out of date:** `Tree::update_item_children` is described in the docs but does not exist in 0.8.1.

## Terminal results

The terminal is the largest custom part: about 2,700 lines across the session and the element.

**What it renders:** a custom GPUI element covering 16, 256 and truecolor; bold, italic, dim, underline (including curly), strikethrough, inverse; wide characters and emoji; and box-drawing glyphs drawn as rectangles.

**Input and interaction:**
- IME input and selection (word and line); copy and paste with bracketed paste.
- Scrollback, with alternate-scroll mode, and SGR and X10 mouse reporting.
- Attention: the bell, process exit, and watch patterns.

**Checked by hand (Dev check):** `vi`, `top` and `less` rendered correctly. Ctrl+C reached bash, and Tab completion worked.

| Check | Evidence | Result |
| --- | --- | --- |
| Ctrl+W, Ctrl+K, Ctrl+B reach a focused terminal inside the workspace | Observed | Bytes arrived (`echo aaa bbb` + Ctrl+W printed `aaa`). Workspace shortcuts use Ctrl+Shift alternates inside terminals. |
| `seq 1 300000` in a hidden terminal while typing 200 characters into the editor | Observed | Flood done in ~0.3 s; 200/200 characters in order; longest UI-loop gap 111 ms (debug build; coarse; not frame timing). |
| `seq 1 2000000` (~16 MB) | Dev check | ~1.1 s; UI loop never stalled more than ~50 ms; scrollback capped at 10k lines. |
| Resize with a short prompt (`bash --norc`, 9 characters) | Observed | 30/30 marker lines kept. |
| Resize with the owner's normal login shell (70-character prompt, 40↔112 columns) | Observed (fails) | The last two output lines were overwritten. |
| Same with `bash --norc` and a 70-character prompt | Observed (fails) | Same loss. |
| Restore after layout rebuild | Observed | Same live PTY. No byte-log replay is involved, because sessions persist in-process. |

**Resize redraw is shell behavior, as in the Electron trial.** Narrowing a
terminal below the width of its prompt makes readline repaint the wrapped prompt
over the last output lines. Alacritty reflowed correctly, and the repaint came from
the shell. The trial added a `--norc` long-prompt case to show that the user's rc
file is not involved. The terminal ignores degenerate sizes (fewer than 8 columns
or 2 rows) and unchanged sizes, so hidden or collapsing panels do not trigger
redraws.

## Paste results

| Case | Evidence | Result |
| --- | --- | --- |
| 50 rapid pastes of a short clone path into bash | Observed | 50/50 arrived. |
| 50 short pastes into the editor, 16 ms apart | Observed | 50/50. |
| 50 pastes into the editor back-to-back | Observed | **50/50.** Monaco landed 1/20 at ~1 ms spacing in the Electron trial. |
| 2000-line paste into the editor; into `wc -l` | Observed | Editor 185 ms; `wc` printed 2000. |

As in the Electron trial, nothing reproduced the owner's VS Code hang on a short
clone-path paste. The clipboard and a physical Ctrl+V are **Not tested** in a real
window: the headless platform simulates the clipboard.

## Tree results

The explorer does not use GPUI Kit's `Tree`. That `Tree` takes the whole item set
up front, treats "has children" as "is a folder", resets the selection on
`set_items`, and has no lazy-loading API. The trial's explorer is a lazy model
flattened into `uniform_list` (about 1,800 lines with the watcher and git marks).

Fixture: 200 repositories with five files each, plus a 5000-file directory.

| Check | Evidence | Result |
| --- | --- | --- |
| First display | Observed | 1 listing (root, 202 rows). |
| Expand a repo, then the 5000-file directory | Observed | 2 listings, ~140 ms. |
| Rows rendered with 5207 items | Observed | **33** (the viewport). |
| Scroll ~4950 rows to a target | Observed | Rendered. |
| Reveal unloaded `repo-150/src/main/java/App.java` | Observed | Exactly 4 ancestor listings, ~140 ms; selected. |
| External add, rename, delete | Observed | ~115–170 ms (60 ms debounce); selection follows a rename; expansion and scroll kept. |
| Keyboard Home, ↓↓, → | Observed | Correct. |
| Hide and show the explorer | Observed | Expansion kept; 0 relistings. |
| `git status` marks (M/U/A/D) per listed repository | Dev check | Shown; refreshed on file writes and on `.git/index` and `HEAD` changes. |

The explorer has no ARIA equivalent check. GPUI exposes an accessibility tree
through AccessKit, but screen-reader behavior is **Not tested** in either trial.

## Markdown and file results

Each file panel has three modes over one document:

- **Source:** GPUI Kit `Editor` with tree-sitter highlighting.
- **Preview:** GPUI Kit `TextView` rendering the *unsaved* buffer, with a 150 ms debounce.
- **Diff:** `git diff` rendered with GPUI Kit's `Diff`.

Markdown files open in Preview; other files open in Source.

| Check | Evidence | Result |
| --- | --- | --- |
| CRLF file and file without a final newline: save unedited, then edited | Observed | Byte-identical unedited; line endings, BOM and final newline preserved when edited. |
| Pasted CRLF text into a CRLF document | Dev check | No `\r\r\n` (unit test). |
| Preview of the unsaved buffer | Observed | Matches. |
| Diff of `repo-001/README.md` | Observed | +5 −1, equal to `git diff --numstat`; word-level highlights. |
| Open a 2000-line Markdown document | Observed | ~0.6 s to first frame (debug build, includes the first Markdown parse). |
| Clean file deleted on disk, then saved | Observed | Recreated with the original bytes. |
| External change, then an immediate save | Observed | A conflict is raised and the external bytes are kept; "Save mine" forces the save. |
| Tables, images relative to the file, `> Decision:` blockquotes, code blocks | Dev check | Rendered, with blockquotes styled as tinted cards. |

Limitations:

- Preview is not editable; this is the relaxed WYSIWYG requirement.
- No scroll sync between Source and Preview.
- Diff mode shows the saved file against HEAD, not unsaved edits.
- `#anchor` links do nothing.
- No Mermaid.
- Non-UTF-8 files are refused.

Visible output depends on fonts: GPUI 0.3.10 on Linux draws a variable font's bold
as regular. With Ubuntu Sans, `**bold**` and headings were not bold; Noto Sans,
which has a separate bold file, fixed it.

## Footprint and speed

The Electron numbers were measured the same way on the same machine, using the
existing FlexLayout prototype build. **Measured**, release builds, means of three
runs; Wayland unless noted.

| Metric | GPUI trial | Electron trial |
| --- | --- | --- |
| Processes | app + 4 shells | 11 (main, zygotes, utility, renderer, GPU, …) + 1 shell |
| Whole-tree PSS | **113 MiB** (with 4 shells) | **370 MiB** (with 1 shell) |
| Whole-tree RSS | 154 MiB | 777 MiB |
| Idle CPU over 5 s | **0.0–0.2 %** | 1.4–1.8 % |
| GPU work while idle | none | none |
| RSS settled after launch | 0.16–0.18 s | 0.44–0.47 s |
| First GPU work after launch (proxy for first frame) | 0.13–0.16 s | n/a |
| Distribution | one 47 MiB stripped binary (17 MiB gzipped) | 274 MB Electron + 15 MB app |
| Clean release build | 57 s, 535 crates | n/a |

On X11 the numbers were within a few percent. The window mapped in 0.11 s, focused,
with the expected title and class. Neither display server logged an error, and no
orphan shells remained after SIGTERM. SIGTERM, SIGINT and SIGHUP save the layout
and quit.

The headless trial's 313–381 ms "first frame" is a debug build on the test platform
and is not comparable to the table.

## Styling

**What the trial adds over GPUI Kit's defaults:**
- **Themes:** "Scryne Dark" (default) and "Scryne Light", original palettes in GPUI Kit's theme format: calm neutrals, one indigo accent, and low-contrast borders.
- **Title bar:** client-side, with a picker field showing its key hint, an attention bell and a theme toggle.
- **Status bar:** area toggles with attention counts, and the active panel's path.
- **Explorer:** compact rows with indent guides and git colors.
- **Terminal:** a palette derived from the theme.
- **Markdown preview:** a centered reading column.

The headless screenshots look clearly more finished than the FlexLayout trial's
default look. That is this trial's reading, not the owner's verdict, and a real
window at real scale may differ.

Screenshots from the last run are in `prototypes/gpui-trial/trial-output/`
(git-ignored; `cargo run --features trial --bin trial` regenerates them). Good
starting points:

- `dev/shell-dark-default.png` and `dev/shell-light-default.png`
- `dev/file-md-preview.png`
- `files-diff-repo-001-readme.png`
- `tabs-overflow-menu.png`
- `picker-readme-repo-033.png`
- `attn-hidden-area.png`
- `dev/terminal-colors.png`

## Integration effort and API observations

The prototype is about 10,000 lines of Rust in `src/` plus about 4,500 lines of
trial harness and dev checks. The Electron trial was a few thousand lines of
TypeScript, with xterm.js and Monaco doing the terminal and editor work. Most of the
extra Rust is the terminal (about 2,700 lines) and the explorer (about 1,800).

API observations (**Package**/**Observed** while building):

- **API drift:** GPUI and GPUI Kit APIs move weekly. Docs and READMEs lag or lead the code, so the exact crate sources had to be read for every API: `Tree::update_item_children`, `InputState::code_editor`, and `gpui_platform` on crates.io do not exist.
- **Shortcut syntax:** `KeyBinding::new("secondary-…")` panics at startup. Use `cmd-`/`ctrl-` per OS.
- **Key binding precedence:** bindings are ranked by context depth, deepest first. A binding with no context ranks deepest, so global shortcuts beat a focused terminal until they are scoped to a "Workspace" context and the terminal overrides them with `NoAction`. GPUI Kit's `Root` also binds Tab, Shift+Tab and Ctrl+C.
- **Tab titles:** the dock tab bar prefers `Panel::tab_name()` over `title()`, which hides any badge drawn in the title.
- **Fonts:** GPUI panics on a font family that isn't installed, so fonts are chosen at runtime. Variable fonts lose bold, as noted under Markdown.
- **Testing:** with the `test-support` feature, `use gpui_kit::*` brings a `test` macro into scope, so test modules must import explicitly.
- **Lockfile:** Cargo resolves the optional `gpui-fast` crates into the lockfile even when they are not compiled. Its exact pins (for example `taffy =0.15.0`) constrain resolution. Commit `Cargo.lock`.
- **Headless rendering:** `HeadlessAppContext` with `current_headless_renderer()` made an automated, screenshot-producing trial possible without a display. This is a real advantage for CI-style checks.

## Packaging and license observations (Package)

- 436 crates are linked into the binary, all permissively licensed:
  - 262 are MIT OR Apache-2.0, 91 MIT, and 22 Apache-2.0 only.
  - The rest are BSD, ISC, Zlib, Unicode-3.0 and CC0.
  - `option-ext` (via `dirs`) is MPL-2.0 only. Unlike Electron's `dompurify`, there is no alternative license to elect.
  - Elect Apache-2.0 for `self_cell` (Apache-2.0 OR GPL-2.0) and `ryu` (Apache-2.0 OR BSL-1.0).
- 31 linked crates ship no LICENSE file, including gpui-kit itself and the tree-sitter grammars; notices must come from their repositories.
- Nothing bundles notices automatically. A cargo-about style third-party-license step would be required, plus the Lucide (ISC) and Feather (MIT) notices for icons, and a FreeType credit if a build ever bundles FreeType (this machine linked the system library).
- **No GPL code from Zed was found** by token-shingle comparison against Zed's terminal, terminal_view, editor and markdown crates. Matches were GPUI trait boilerplate that also appears in Apache-2.0 GPUI sources. Zed's `workspace` and `picker` crates were only searched for distinctive identifiers, since they were not on disk.
- The audit covered Linux only. About 239 macOS, Windows and wasm crates in the lockfile need a per-target recheck before any release.

## Not covered by this trial

- The owner's assessment of feel and appearance in a real window.
- Real input:
  - physical keyboard and IME;
  - the real clipboard and middle-click paste;
  - HiDPI and fractional scaling;
  - client-side decorations;
  - drag and drop in a real compositor.
- Other platforms: macOS and Windows. The Windows terminal path is only cfg-correct by reading alacritty's sources; it was never compiled.
- Real agent CLIs and sandbox launch profiles. `vi`, `top` and `less` were exercised, but no agent TUI was.
- Scratch or dirty-buffer recovery across restarts.
- Editable rendered Markdown, scroll sync, Mermaid.
- Floating or pop-out panels, keyboard-only layout operation, screen readers.
- Kitty keyboard protocol, links (including OSC 8) and search in the terminal.
- Accessibility of custom elements (terminal grid, explorer rows).

## Reading so far

What the trial established:

- **GPUI Kit's dock met the layout lifecycle checks.** Moves, splits, zoom, collapsing areas and rebuilding from JSON all passed, with state kept and fewer rebuilds than FlexLayout. A pointer drag worked headlessly.
- **The parts that needed custom work have working first versions.** Crowded-tab overflow, attention roll-up and the picker were application code, as they were for FlexLayout. So were a usable terminal and a lazy explorer, which GPUI does not provide (xterm.js and the tree libraries did in Electron).
- **Measured cost is much lower than Electron's:** about a third of the memory, near-zero idle CPU, faster startup, and a single binary.
- **The risks shift.** They are no longer component availability but maintenance:
  - a fast-moving, single-vendor snapshot dependency (gpui-pre and gpui-kit);
  - a hand-built terminal that must keep up with agent CLIs;
  - Markdown limited to source plus preview;
  - more code that Scryne owns.
- The shared terminal finding stands: resize redraw over output is shell behavior, in both stacks.

No selection follows from this trial alone.

## Suggested next checks

1. The owner runs `cargo run --release -- .fixture` and judges feel, styling, moving, overflow, area collapse, and the picker by hand. Compare with `npm start` in the Electron trial.
2. Run real agent CLIs (Claude Code, Codex, and others) and their full-screen TUIs in the GPUI terminal: input modes, bracketed paste, mouse, colors, redraw on resize.
3. Build and run on macOS, and on Windows if available. The Windows ConPTY path needs a first compile.
4. Decide whether source plus preview Markdown is acceptable day to day, or whether editable rendered Markdown is still needed. That requirement favored the web stack.
5. If GPUI stays in contention, evaluate the dependency risk: pin-and-upgrade cadence for gpui-kit/gpui-pre, and a fallback to Zed git if the snapshot stops.
