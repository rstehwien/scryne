# FlexLayout integration trial: results

A record of the Electron FlexLayout trial, kept with the prototype. The current plan is [docs/design.md](../../../docs/design.md).

Trial date: 2026-10-30. Prototype: [prototypes/flexlayout-trial](../README.md).

This is the first runnable component trial. It does not select FlexLayout, either
tree library, or any other component; it records what was observed so far. The
owner's assessment of how the prototype feels in daily use has not happened yet.

## Evidence labels

| Label | Meaning |
| --- | --- |
| **Observed** | Passed or failed an automated check in `npm run trial` (two consecutive runs, identical outcomes). |
| **Experiment** | Reproduced with `node scripts/experiments.mjs`, outside the main trial. |
| **Package** | Read from the installed package's type definitions, metadata, or files. |
| **Docs** | Library documentation claim. Not verified here. |
| **Not tested** | Out of scope for this trial or not exercised. |

## Environment and versions

Ubuntu Linux (kernel 7.0), Node 24.16. Electron run under Chromium's **headless
Ozone backend** (`--ozone-platform=headless`), driven by Playwright 1.64.1. No
visible window, real GPU path, input method, or native menu accelerator was
exercised. macOS and Windows were not tested.

| Package | Version | Declared license |
| --- | --- | --- |
| electron | 45.2.0 | MIT |
| flexlayout-react | 0.11.1 | MIT |
| react / react-dom | 19.3.1 | MIT |
| @xterm/xterm, @xterm/addon-fit | 6.0.0, 0.11.0 | MIT |
| node-pty | 1.1.0 | MIT |
| monaco-editor | 0.57.0 | MIT |
| react-arborist (+ react-dnd 16 peers) | 4.0.1 | MIT |
| @headless-tree/core, @headless-tree/react | 1.8.0 | MIT |
| @tanstack/react-virtual | 3.14.24 | MIT |

## Design under test

The prototype keeps ownership outside the layout, as the design notes propose:
PTYs live in the Electron main process (with a bounded output replay), xterm
instances and Monaco models live in renderer registries, and panels only borrow
them. A "probe" panel deliberately keeps state inside React to reveal whether
FlexLayout remounted it.

A Scryne **area** was built as a FlexLayout border tab whose content is a
**sublayout** (`subLayoutId` in the model JSON) holding two tabsets. Collapsing
the area deselects that border tab. The area concept, reveal logic, attention
roll-up, and picker are a few hundred lines of application code (mainly
`src/layout/model.ts`, `src/App.tsx`, and `src/panels/PanelPicker.tsx`). FlexLayout
supplies the border and sublayout mechanics.

## Layout results

| Behavior | Evidence | Result |
| --- | --- | --- |
| Move a terminal tab to another tabset; split it into a new tabset | Observed | Same PTY pid, output intact, **0 React remounts**, probe state kept |
| Move a dirty Monaco document from the main layout into the hidden area's sublayout | Observed | Accepted by the model; content, dirty flag, undo, cursor kept; 0 remounts |
| Collapse, reveal, collapse again the multi-group area | Observed | 0 remounts; all session/document state kept |
| Move a terminal into the left border and back | Observed | 0 remounts; state kept |
| Maximize and restore a tabset | Observed | 0 remounts; state kept |
| Pointer drag of a tab button onto another tabset | Observed | Moved; same PTY. One gesture only, headless |
| Hidden tabs (render on demand, the default) | Observed | Not mounted until first shown; once shown, stay mounted while hidden |
| Recreate the model from its own JSON (new `<Layout>`) | Observed | Visible panels remounted (5); hidden ones mounted when shown. Probe state **lost**, as expected; terminals reattached to the same PTYs; documents and cursor restored from registries |
| Renderer reload with saved layout JSON | Observed | Structure restored (51 tabs incl. sublayout); terminal reattached to the **same live PTY** and replayed output |
| Application restart | Observed | Structure restored; terminals are **new processes**. Persisted tabs are not persisted processes |
| Unsaved document after renderer reload | Observed (fails) | Lost. Scratch/dirty-buffer persistence was not implemented in this trial |
| 40 extra tabs with duplicate `README.md` names | Observed | Overflow menu listed 42 hidden tabs and selected one; tab and menu labels show the repository |
| Searchable picker | Observed | `readme repo-033` focused that tab; `tunnel` revealed a tab inside the collapsed area |
| Attention in a hidden area | Observed | Watcher match raised a badge on the area's border button; "next attention" opened the area and showed the tab without restarting it. Whether focus moves when an event arrives was not checked |
| Open an already-open file from tree or API | Observed | Existing panel focused; no duplicate tab |

FlexLayout's README claims "preservation of component state when tabs are
moved" (**Docs**). For the moves above, the trial **observed** it, including
moves across a sublayout boundary and into a border. Recreating the `Layout`
from JSON remounts content, so restore-from-disk still depends on externally
owned state.

Constraints of the border-hosted area approach:

- **Package:** borders exist only at top, bottom, left, and right. Each border
  shows one selected tab at a time, so two areas in the same border are
  mutually exclusive.
- **Package:** the installed 0.11.1 types have no "collapsed" or "minimized"
  attribute for a tabset or row in the main layout. Collapsing a region in the
  main layout would need another mechanism, such as weights, maximize, or moving it
  to a border.
- **Not tested:** pointer-dragging tabs into or out of the sublayout area,
  floating panels, popout windows, keyboard-only layout operation.

## Terminal findings

**Resize redraw can erase visible output (Observed in the first trial runs;
Experiment `redraw`).** Each layout change that resizes a visible terminal sends
SIGWINCH. With the owner's normal bash prompt (long enough to wrap in a ~40
column split), readline's redraw emits cursor-up/erase-line sequences. After
xterm reflows the wrapped lines, those sequences erased the command output
*above* the prompt. The bytes were still in the main-process log. xterm.js did
not lose state; the shell repainted over it. Replaying that byte log into a
fresh terminal of a different width reproduced the erasure, which made the
first reload check fail.

Implications for later design, not decisions:

- A byte-log replay is not a faithful screen restore. A headless terminal
  emulator in the owning process with serialization is a candidate to evaluate.
- Avoid unnecessary resizes of visible terminals during layout transitions, and
  test full-screen agent TUIs, which redraw on every SIGWINCH.

The automated trial now uses `bash --norc` with a short prompt, so its lifecycle
checks measure state preservation instead of this shell behavior.

**Output flood (Observed).** While a hidden terminal printed 300,000 lines,
typing 200 characters into Monaco succeeded, and the longest gap between animation
frames was 17 ms. This is a coarse jank signal in headless mode, not a latency
benchmark.

## Paste findings

The owner reported VS Code hangs when pasting a short clone path. This trial did
**not** reproduce a hang, and it is not evidence about VS Code's cause.

| Case | Evidence | Result |
| --- | --- | --- |
| 50 rapid paste commands of a short clone path into the bash prompt | Observed | 50/50 arrived; max frame gap 17 ms |
| 50 short pastes into Monaco, 16 ms apart | Observed | 50/50 arrived |
| 2000-line paste into Monaco; into `wc -l` in the terminal | Observed | Both complete (`wc` printed 2000) |
| Paste commands issued back-to-back (about 1 ms apart) into Monaco | Experiment `paste` | **1/20** landed; 4 ms: 18/20; 8 ms: 19/20; 16 ms and 50 ms: 20/20. Same with Monaco's default EditContext input path and its textarea path. No error, no hang |

Pastes ~1 ms apart are faster than human repeats, so the drops are a stress
artifact worth knowing about rather than a reproduction of the reported problem.

How paste was triggered matters. Playwright's injected Ctrl+V did not reach
Electron's native Edit-menu accelerator in this setup. The trial calls
`webContents.paste()`, the command that menu role performs. A physical Ctrl+V or
Cmd+V and middle-click paste are **Not tested**. Monaco 0.57 defaults to the
EditContext API on Chromium (**Package**); the prototype can switch to the
textarea path with `SCRYNE_TRIAL_EDIT_CONTEXT=0`.

## Tree comparison: Arborist and Headless Tree

Same fixture for both: 200 repositories, each with five small files, plus one
5000-file directory. Both trees use the same lazy IPC listing, which counts
requests in the main process. Timings are single headless runs, not benchmarks.

| Check | React Arborist 4.0.1 | Headless Tree 1.8.0 + TanStack Virtual |
| --- | --- | --- |
| First display: directory listings | 1 (root, 200 entries) | 1 (root) |
| Expand repo, then 5000-file directory | 2 listings, ~38 ms | 2 listings, ~52–59 ms |
| DOM rows with 5205 visible items | 26 | 37 |
| Scroll ~5000 rows down to a target | Rendered, ~24 ms | Rendered, ~28 ms (after fix below) |
| Reveal unloaded `repo-150/src/main/java/App.java` | Exactly 4 ancestor listings; selected | Exactly 4; selected |
| External add, rename, delete in a loaded directory | ~62 ms each (50 ms watcher debounce); selection kept | Same |
| Home, ↓↓, → | Focus on repo-002, expanded | Same |
| ARIA | `tree`/`treeitem`, `aria-level`, `aria-expanded` present | Same |
| Activate an open file | Focused the existing panel | Same |
| Hide the panel and show it again | Expansion kept; 0 relistings | Same |

All of these passed for both libraries. The meaningful differences were in
integration work (**Observed while building**, not measured):

- **Arborist** renders a supplied in-memory tree. Lazy loading is an adapter:
  unloaded folders get an empty `children` array, and every directory load
  rebuilds the nested `data` for all loaded nodes. That cost was not measured
  beyond about 5,200 nodes. `reveal` initially failed to select its target
  because Arborist only knows nodes after React commits the new data. The
  adapter now waits for each node. Its fixed-height react-window rows were
  unaffected by hidden tabs. Version 4 needs `react-dnd` peers. Per its README,
  several trees need one shared `DndProvider`; that is **Not tested**.
- **Headless Tree's** async loader cached children and handled external changes
  with `invalidateChildrenIds`, about three lines of code. Reveal used
  `loadChildrenIds` directly. The application owns row rendering and
  virtualization. One integration bug appeared: measuring rows with TanStack's
  `measureElement` while FlexLayout hid the tab recorded 0 px heights. The
  rendered range then drifted away from the scroll position, about 50 rows
  ahead. Fixed-height rows without measurement fixed it. This came from
  combining virtualizer, hidden tab, and measurement; it is not a Headless Tree
  defect.
- Neither tree was given drag and drop, rename, multi-explorer use, or
  screen-reader testing. Arborist's built-in filter and Headless Tree's
  type-to-search both act only on loaded entries; that was visible but not
  checked.

Current reading: both candidates met the lazy-loading and virtualization
requirements on this fixture. Arborist needed less UI code; Headless Tree's data
model fit on-demand file system enumeration and invalidation more naturally.
No selection follows from this trial alone.

## Packaging and license observations (Package)

- 36 production packages installed: 34 MIT. `dompurify@3.4.15` (MPL-2.0 OR
  Apache-2.0) comes through monaco-editor. `hoist-non-react-statics@3.3.2`
  (BSD-3-Clause) comes through react-dnd, which Arborist 4 needs. Both require
  the explicit notice and compatibility check in the
  [selection criteria](component-selection.md).
- The `react-arborist@4.0.1`, `@headless-tree/core@1.8.0`, and
  `@headless-tree/react@1.8.0` npm tarballs declare MIT but ship no LICENSE
  file. Notices would come from their repositories.
- `npm audit` reports critical advisories for that `dompurify` version, via
  monaco-editor 0.57.0. The suggested fix downgrades Monaco to 0.56.0. Recheck
  before any adoption.
- `node-pty` 1.1.0 ships prebuilds for macOS and Windows only. On Linux,
  `npm install` compiled it with node-gyp, and that Node-API module loaded in
  Electron 45 without an Electron-specific rebuild.

## Not covered by this trial

Visible-window behavior and the owner's assessment of feel; macOS and Windows;
physical keyboard and IME paste paths; real agent CLIs, full-screen TUIs, and
sandbox launch profiles; Vditor and Markdown modes; diff mode; Dashfoo; floating
and popout panels; screen readers; tree drag and drop, including against layout
dragging; layout schema versioning; dirty-buffer recovery.

## Suggested next checks

1. The owner runs `npm start` and judges moving, overflow, area collapse, and the picker by hand.
2. Run `TRIAL_VISIBLE=1 npm run trial` on macOS, and on Windows if available.
3. Try a real agent CLI and a full-screen TUI through layout changes, and evaluate
   a serialized headless-terminal restore against the byte-log replay.
4. Add Vditor to the same lifecycle checks before choosing the Markdown editor.
5. If Dashfoo remains of interest, port the same lifecycle script to it for a like-for-like comparison.
