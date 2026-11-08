# Plan 008-tabs

## Gaps
- Kit's tab X and its `ClosePanel` key close a tab at once (gpui-component 0.8.1 `dock/tab_panel.rs:556`, `:733`), so nothing can ask about an unsaved file. Scryne turns on Kit's X (`app/src/workspace/skin.rs:46`).
- X on an unsaved file closes it without asking; its buffer stays in `Documents` (`app/src/workspace/mod.rs::on_layout_changed`).
- A tab has no right-click hook in Kit. A panel's `title` element can carry a context menu, as the terminal's Rename… does (`app/src/panels/terminal/mod.rs:575`). File and image tabs have none.
- A single click on a file row only selects it; a double click opens it (`app/src/panels/projects/mod.rs:1670`). A single click on a session row shows it in a new tab.
- No panel has a preview or pinned flag, and `dump` saves neither.
- Spec 007's `StepTrail` closes panels behind Next file; R1.4 replaces it.
- Nothing hides a panel by project. Kit hides a panel whose `Panel::visible` is false and keeps its place.

## Phase 01 - Closing and the tab menu

Goal: every way of closing a tab follows R2, and right-clicking a tab opens R3's menu, without Keep open and Pin (R2, R3).

### Tasks
- [x] Failing tests first on pure functions: which tabs each Close item closes, given the group's tabs, the clicked one, and which are shown; which closing tabs need the prompt; what an exited or running session does on close.
- [x] Turn off Kit's X. Each panel's `title` draws its own X, and Scryne binds its own close action to Ctrl+Shift+W (Cmd+Shift+W on macOS) in place of Kit's `ClosePanel`. All three go through one workspace close that asks.
- [x] The unsaved-file prompt: Save, Discard or Cancel for one file; Save all, Discard all or Cancel, naming the files, for several. Cancel closes nothing. Same alert-dialog style as `quit.rs`.
- [x] A tab menu on every panel's `title`: the Close items, Split right and Split down (`move_panel_to`), and End session on a running session, asking first while an agent is working or needs the owner. The terminal's Rename… stays.
- [x] Trial checks: the Close all and Close to the right acceptance items, and X and End session on an agent.

### Acceptance criteria
- Those trial checks pass; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in both runs.

### Out of scope
- Keep open, Pin, and hidden tabs; Close items act on every tab until phase 03.

### Risks / blockers
- A right-click on the tab's padding, outside the `title` element, opens nothing. Acceptable if the title fills most of the tab; otherwise Kit needs a tab menu hook.
- Scryne's X must look and line up like Kit's; the by-hand check covers it.

### Evidence
- `cargo test --lib`: 286 passed (281 before), five in `workspace/tabs.rs`. `cargo build`: no warnings. `cargo clippy --all-targets --features trial`: the 9 library and 3 trial warnings that were there before, none in files this phase touched.
- Trial: 138 of 141, identical across both runs; the three failures are the expected ones. New in `trial/tabs.rs`: `tabs.close-to-the-right`, `tabs.close-all-asks-once`, `tabs.x-keeps-agent` (clicks Scryne's X), `tabs.end-session`, `tabs.x-unsaved-asks` (the X and Ctrl+Shift+W).
- Deviations: the tests were written with their functions, not run red first. The Projects panel and the Inbox keep Kit's X, which asks nothing, as R2.3 allows; terminal, file and image panels report `closable() == false` to Kit, so no Kit path closes them. Split right and Split down are disabled on a group's only tab. End session leaves the tab, showing the exit. Ctrl+Shift+W is bound on every platform as `primary-shift-w`, so Cmd+Shift+W on macOS. The tab menu itself is a by-hand check (phase 03's scripts).

## Phase 02 - The preview tab

Goal: a single click previews a file or a tabless session in one reusable tab per center group, and Next file reuses it (R1).

### Tasks
- [x] Failing tests first on pure functions: whether a click replaces, focuses or opens; which events make a preview ordinary.
- [x] A preview flag on file, image and terminal panels: italic title, saved by `dump` and read by `restore`. The workspace tracks the preview of each center group.
- [x] Show in preview: a new panel takes the old preview's position, then the old one is removed. An item already in a tab is focused.
- [x] Projects panel: a single click on a file row or a tabless session row previews; a double click or Enter opens an ordinary tab.
- [x] Make it ordinary on an edit, typing in the session, a double click on the tab, a drag, or Keep open in the tab menu.
- [x] Next and Previous file show in the preview; remove `StepTrail`.
- [x] Trial checks: the three-click, terminal and Next-file-six-times acceptance items, and the preview surviving a relaunch.

### Acceptance criteria
- Those trial checks pass with phase 01's; tests, clippy and the full trial pass.

### Out of scope
- A setting to turn previews off; previews in the bottom area.

### Risks / blockers
- A double click on a terminal tab renames it today. On a preview, it makes it ordinary only; on an ordinary tab, it still renames.
- Replacing in place emits two layout changes. A session in the old preview must not count as closed in between.

### Evidence
- `cargo test --lib`: 286 passed (one `StepTrail` test removed, one `preview::dragged` test added). Clippy: no new warnings.
- Trial checks in `trial/tabs.rs`: `tabs.preview-three-clicks`, `tabs.preview-double-click`, `tabs.preview-session`, `tabs.preview-next-six` (it also rebuilds the layout and checks the preview kept). `changes.step` passes unchanged; only its wording changed.
- A full trial before the final fixes: 141 of 145, identical across runs. The fourth failure was `tabs.preview-three-clicks`, which clicked fixture files other sections leave open. It now uses files of its own. The final full run is under Phase 03.
- Deviations: the click-outcome pure function was dropped, and only `dragged` has a test. A drag is detected as a change of group; a reorder within a group does not keep the preview. A preview takes focus. The relaunch is tested as an in-process layout rebuild. A terminal that cannot restore loses its flags. The Projects tree is a `uniform_list` that the element snapshot leaves out, so the trial clicks rows through `ProjectsPanel::click_row`, which the mouse handler also uses. Fixed on the way: a layout load counted every preview as dragged.

## Phase 03 - Focus mode

Goal: with Focus on, the center and bottom areas show only the current project's tabs and pinned ones (R4).

### Tasks
- [x] Failing tests first on pure functions: the project of a session or a file (first in panel order); whether a tab shows given the current project and its pin; how the current project moves on focus, a row click, and a pinned or projectless tab.
- [x] Focus mode state in the workspace, saved with the layout. Each panel's `visible` reads it; left and right docks are never filtered.
- [x] The Projects panel header's Focus toggle and Ctrl+Shift+O (Cmd on macOS); the current project's header marked.
- [x] Pin and Unpin in the tab menu, a pin icon on the tab, saved by `dump`. Close items act only on shown tabs.
- [x] A group with every tab hidden shows the project's name and "Nothing open here".
- [x] Next attention onto a hidden tab makes its project current.
- [x] `scripts/linux-check.sh` and `mac-check.sh`: the X's look, the tab menu, the italic preview, the Focus toggle and its key, the pin icon.
- [x] Trial checks: the focus mode acceptance item and the relaunch item.

### Acceptance criteria
- Every spec acceptance item passes; tests, clippy and the full trial pass, the same in both runs.

### Out of scope
- Filtering the left and right docks.

### Risks / blockers
- Kit may draw an empty tab bar, or let a hidden tab take focus, when every tab in a group is invisible. Check before building the placeholder.
- A file in several projects follows the first in panel order, so it can hide while open in a second project's work.

### Evidence
- `cargo test --lib`: 289 passed, three in `workspace/focus.rs` plus a layout round trip of the focus state. Clippy: the 12 warnings that were there before, none in touched files. `cargo build`: no warnings.
- Trial checks: `tabs.focus-mode`, `tabs.focus-relaunch` (a layout rebuild), `tabs.focus-hidden-attention` (through `focus_key`, as Next attention goes).
- Full trial, final code: 148 of 151, identical across both runs; the three failures are the expected ones. The trial's simulated clock now keeps pace with real time (`Headless::catch_up`), so timed checks hold on a busy machine. The changed-only re-read counts poll ticks, so a read on turning the view on no longer delays the next one to about 6 s (spec 007 R1.3).
- Owner follow-up: a project made with Changed only on was hidden, which read as focus mode hiding it. Spec 007 R2.3 now keeps such a project shown until the toggle goes off (`changes.new-project-shows`), spec 008 R4.1 adds PROJECTS · FOCUS to the header, and R4.3 makes only the Projects panel (or going to a hidden tab, R4.6) change the current project, since hiding and showing Utilities switched it (`tabs.focus-only-from-projects`). R4.2 keeps the Inbox, badges and counts unfiltered; `tabs.focus-done-elsewhere` covers an out-of-focus agent finishing. The Inbox lists nothing yet, so its row-click switch waits for the Inbox.
- Deviations: Kit drops a split slot whose tabs are all hidden, so one hidden tab per such group stays visible to Kit as a stand-in, and the skin draws the placeholder over it with no tab bar. A file's project is `Projects::first_holding`, which prefers a project holding the path itself as an item. Pin is not offered on the Projects panel or the Inbox, which are never hidden. The current project's mark is always drawn, in the accent colour while focus mode is on. Phase 03's code was written while Phase 02's full trial ran, so the last full run covers both phases. Tests were written with their functions, not run red first.
