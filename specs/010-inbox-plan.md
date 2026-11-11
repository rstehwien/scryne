# Plan 010-inbox

Spec: [010-inbox-spec.md](010-inbox-spec.md). Clarification:
[questions 01](010-inbox-questions-01.md), [questions 02](010-inbox-questions-02.md).

## Gaps
- The Inbox is a placeholder with no state (`app/src/panels/inbox.rs:13`); the default layout already puts it above the Projects panel in a left-dock split (`app/src/workspace/mod.rs:1341`).
- A 7501 record keeps its state but not its `msg` (`app/src/sessions/status.rs:173`), and `Source` has no `manual` (`status.rs:91`).
- `git.strongest_below(path)` already ranks a collapsed directory's dots (`app/src/panels/projects/mod.rs:945`); R6 reuses it per project folder.
- Kit hides a panel whose `Panel::visible` is false and collapses its split slot, as focus mode relies on (`app/src/panels/terminal/mod.rs:650`). R5 relies on the same behavior.

## Phase 01 - Status and Inbox model

Goal: the pure rules behind every requirement exist and are tested, with no UI change (R1, R2.3–R2.5, R4.3, R4.4, R6.2).

### Tasks
- [x] Failing tests first for each rule below.
- [x] `status.rs`: keep each record's `msg`; expose the shown record's. Add `Source::Manual`, with `dismiss` (a `done` or exit-0 session to `idle`) and `clear` (needs-* or `error` to `idle`). `describe` says "cleared by you".
- [x] `inbox/model.rs`: from each session's status, unread, agent flag, project and `since`, build the rows (R1.1), groups, per-project order (R2.3), header order (R2.4) and counts (R2.1).
- [x] The frozen order (R2.5): while frozen, existing rows and headers keep their positions, new rows append to their group, removed rows go; unfreezing applies the computed order.
- [x] `projects/indicator.rs`: one rank over session badges and Git dots (R6.2), the winner of a project, and its tooltip words (R6.4).

### Acceptance criteria
- Unit tests cover every R1.1 and R1.2 row, R2.3 and R2.4 ordering with ties, R2.5 freezing, `dismiss` and `clear`, and every adjacent pair in R6.2.
- `cargo build`, `cargo test --lib` and `cargo clippy` pass with no new warnings.

### Out of scope
- Any rendering, layout or key binding.

### Risks / blockers
- Spec 006's tests assume `Source` has no `Manual`; matches over `Source` need the new arm.

### Evidence

Complete on Linux, 2026-11-10.

- Tests: 30 new (lib 340 to 370). `status.rs` 7 (msg kept and shown, `dismiss`, `clear`, a cleared pattern status, a report after a clear, `mark_read`) plus "cleared by you" in the `describe` test; `inbox/model.rs` 16 (every R1.1 status and unread mark, R1.2 leaving through the status model, R1.3, R2.1 counts, R2.2, R2.3 and R2.4 with ties, R2.5 freezing in 4 cases); `projects/indicator.rs` 7 (every adjacent R6.2 pair in both orders, Git dot order within a rank, R6.3, R6.4 counts and words).
- `cargo build`: ok. `cargo test --lib`: 370 passed. `cargo clippy`: 7 baseline warnings; `cargo clippy --all-targets --features trial`: 12 baseline warnings, none in changed files.
- APIs for phases 02 and 04: `status::Model::{msg, dismiss, clear, mark_read}`, `Source::Manual`; `inbox::model::{group, Entry, Row, Header, Tree, Counts}` with `Tree::build`, `shows_headers`, `counts`, `kept`, `Header::{counts, most_urgent}`; `projects::indicator::{Indicator, strongest, Counts::of, Counts::words}`.

Deviations:
- `msg()` gives the shown record's `msg` only while a report set the status (source `Report` or `Inferred`), so an exit, typing or pattern status shows no stale `msg`.
- `dismiss` and `clear` also read the session; `mark_read` added for R4.2 and R4.5.
- Ties keep the order the entries come in; phase 02 passes them in the Projects panel's order.
- While frozen, a new row goes to the end of its section (agents or others, then Needs you or Done) in its project.
- The status model does not yet tell observers when only `msg` changes (`TerminalSession::shown` in `sessions/terminal.rs`); phase 02 must add it.

## Phase 02 - The Inbox panel

Goal: the Inbox shows its tree and rows, and every action and key works (R2, R3, R4).

### Tasks
- [x] Failing tests first: R3.1's time format and R3.2's truncation order.
- [x] Render the tree from the phase 01 model, observing `Sessions` and each session as the Projects panel does: headers with counts and the collapsed badge, rows with icon and badge, label, detail and time, refreshed every 30 s. Freeze while hovered.
- [x] Collapsed headers are saved by `dump` and read by `restore`.
- [x] Click and Enter go where the Projects panel row goes (R4.1); Space, Dismiss, Dismiss all done, Clear status, Go to and Mark read (R4.2–R4.5).
- [x] Keys (R4.6). Ctrl+Shift+I (`primary-shift-i`) focuses or returns, with the empty-Inbox status bar message (R4.7).
- [x] Trial checks in a new `trial/inbox.rs`, using `reports.rs`'s fake agents in two projects: blocked row with its `msg`, leaves on `working`; Done stays after focus, leaves on typing and Dismiss; Dismiss all done; header order and the hidden single header; Enter in focus mode.

### Acceptance criteria
- Those trial checks and phase 01's tests pass; the full trial passes, the same in two runs.

### Out of scope
- Height, hiding and minimizing (phase 03); project indicators (phase 04).

### Risks / blockers
- Freezing while the pointer is over the list needs hover tracking on the whole panel. A mouse-leave that never arrives must not freeze it for good, so unfreeze on the next window deactivation as well.

### Evidence

Complete on Linux, 2026-11-10.

- Tests: 6 new (lib 370 to 376), red first: `inbox/row.rs` 5 (R3.1's boundaries; R3.2: detail shortens, then goes, then the label; never widens), `inbox/mod.rs` 1 (detail is `msg`, else the status).
- Trial: 8 new checks in `trial/inbox.rs`, after `reports`: `inbox.blocked` (row, badge, `msg`; a click focuses its tab), `inbox.done` (Dismiss gives "Idle (cleared by you)"), `inbox.dismiss-all-done`, `inbox.order` (R2.3, R2.4, single header hidden), `inbox.collapse` (keys, badge, layout), `inbox.enter-focus-mode`, `inbox.focus-key` (in, back, Esc, Space, Clear status, the empty message), `inbox.shot`.
- `cargo build` ok; `cargo test --lib` 376 passed; `cargo clippy --all-targets --features trial` 12 warnings, the baseline.
- Full trial, two runs: 190 of 193 passed in each (185 before, plus 8), identical outcomes; the 3 failures are `trial.rs`'s expected ones (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`).

Deviations:
- Kit's debug inspector binds `ctrl-shift-i` with no context; Linux rebinds it, later, to `FocusInbox`.
- Click and Enter both take the preview path, shared with the Projects panel as `projects::go_to_session`.
- An `INBOX` header line shows the totals; its menu has Dismiss all done. An empty Inbox reads "Nothing needs you" until phase 03.
- The trial first clears rows earlier sections left, through the Inbox's actions.

## Phase 03 - Hide, size and minimize

Goal: an empty Inbox is hidden, its height follows its rows, and minimizing leaves a strip (R5).

### Tasks
- [x] Failing tests first: the height for a row count, the cap at half the group, the dragged maximum, and when a change waits for the pointer.
- [x] `Panel::visible` is false with no rows or while minimized; check that Kit collapses the slot and the Projects panel takes it.
- [x] Set the split sizes when the row count changes (`DockArea::set_split_sizes`), unless the pointer is over the Inbox or its neighbors; keep a dragged height as the maximum and save it in the layout.
- [x] The minimize button and `inbox.minimize`; the strip at the top of the Projects panel while minimized with rows; a click restores. Hiding the Projects panel while minimized restores the Inbox first (R5.4).
- [x] Trial checks: hidden with no rows, height follows rows, minimize shows the strip with counts, and the R5.4 order.

### Acceptance criteria
- Those trial checks pass with the earlier ones; the full trial passes in two runs.

### Out of scope
- An Inbox moved alone into an area of its own: it hides, and the area shows as Kit draws an area with no visible panel.

### Risks / blockers
- If Kit does not collapse a hidden panel's split slot, the Inbox needs a zero-height size instead. Check first, before the other tasks.
- A split size set by Scryne must not be read back as the owner dragging it.

### Evidence

Complete on Linux, 2026-11-10.

- Kit check first: `DockArea::render_node` (gpui-base 0.8.1) hides a slot with no visible panel and grows the last shown one, so the Projects panel takes the slot; no zero-height size.
- Tests: 6 new in `inbox/size.rs` (lib 376 to 382), red first: height per line count, half-group cap, dragged maximum, the slot floor, the other slots' shares, waiting for the pointer, the owner's drag versus Scryne's size.
- Trial: 3 new checks. `inbox.height`: hidden with no rows; one row pushes the Projects panel down; a second row waits while the pointer is over the Projects panel; a dragged height caps a third row and is saved. `inbox.minimize`: button, strip with totals drawn and saved, a click restores and focuses, closing the Projects panel while minimized restores, hidden again with no rows. `inbox.strip-shot`.
- `cargo build` ok; `cargo test --lib` 382 passed; `cargo clippy --all-targets --features trial` 12 warnings, the baseline. Full trial: 193 of 196 in each run, identical; the 3 expected failures.

Deviations:
- The height counts lines drawn (rows, plus shown headers), so collapsing a header resizes too. Kit floors a slot at 100 px.
- The skin measures what the dock keeps private (`workspace/splits.rs`): hover and extent per split, the tab bar per group.
- A drag is a changed slot height in the same split with the same children while the Inbox shows; Scryne records each size it sets.
- `inbox.minimize` is `scryne::MinimizeInbox` (no key) and the picker's Minimize Inbox. With the Projects panel hidden it does nothing. The strip's click is Ctrl+Shift+I, which lays out at once.
- The empty-panel text is gone; the Inbox's own `LayoutChanged` now saves the layout.

## Phase 04 - Project indicators

Goal: every project header shows its most important indicator, expanded or collapsed (R6).

### Tasks
- [x] Draw the phase 01 winner at the right edge of each project header: a session badge through `badges.rs`, a Git dot as the folder rows draw it. Tooltip from R6.4.
- [x] Recompute on session, Git and project changes, within one render (R6.5).
- [x] Trial checks: each R6.2 rank on a header, expanded and collapsed, including a blocked agent beating a changed folder.
- [x] List the owner checks from the spec's Acceptance in the evidence, with their results once run. (Listed; not yet run.)

### Acceptance criteria
- Those trial checks pass with all earlier ones; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in two runs.
- The owner checks are run on Linux and recorded.

### Out of scope
- Counts on the project header; the Inbox already shows them.

### Risks / blockers
- The header's right edge already holds the focus-mode icon; the indicator sits before it, and the project name truncates first.

### Evidence

Built on Linux, 2026-11-10. Open: the owner checks are not yet run.

- Tests: 4 new (lib 382 to 386), red first: `RepoSummary::dots`, `GitState::item_dots` (`git.rs`); `of_project` and `tooltip` (`indicator.rs`).
- `ProjectsPanel::project_indicator` computes winner and tooltip as the header renders; session, Git and project changes already redraw the panel (R6.5). Ids: `project-indicator:<id>` holding `badge-project:<id>:<name>` or `dot-project:<id>`.
- Trial: 12 new checks in `trial/indicators.rs` (section `inbox.indicators`): three fake agents in a project whose folder is a Git repository and whose long name is cut short. `indicator.none`, then `rank-9` up to `rank-1`, weakest first, so each beats those before: working, read done, modified file, read error, bell (blue), unread done, merge conflict, unread error, blocked. Each in the render after the change, at the right edge, and collapsed. `indicator.blocked-beats-git`: amber with a conflicted, modified repository; tooltip "3 need you, 1 repository changed". `indicator.shot`.
- `cargo build` ok; `cargo test --lib` 386 passed; `cargo clippy --all-targets --features trial` 12 warnings, the baseline.
- Full trial: 205 of 208 in each run (193 before, plus 12), identical; the 3 expected failures.

Deviations:
- A repository mid-operation adds the rank-3 operation dot even when a file's dot shows on its row.
- A folder inside a repository weighs its own status and the repository's operation.
- With nothing counted (a bell in a plain shell), the tooltip is the badge's label, "Unread".
- Trial helpers in `inbox.rs` and `repos.rs` are now `pub`.

Owner checks on Linux (not yet run, owner to run):
1. A Claude permission request appears in the Inbox under the right project.
2. Ctrl+Shift+I, then Enter, go to it.
3. Approving it removes the row.
4. A project header shows amber while any of its agents is blocked, even with its folders changed.

## Phase 05 - Final review fixes

Goal: the Inbox's size never waits on a mouse-leave that did not arrive ([final review](010-inbox-final-review.md) I1).

### Tasks
- [x] I1: trial check first: the pointer over the Inbox's split, the window deactivated and reactivated with no mouse-leave, then a new row resizes the Inbox.
- [x] I1: find what ends the split's hover when the leave is missed, and add the fix only if nothing does. Nothing to add (see Evidence).

### Acceptance criteria
- The new trial check passes; `cargo build`, `cargo test --lib`, `cargo clippy` at the baseline, and the full trial passes in two runs.

### Out of scope
- D1–D3 and T1–T3 of the final review.

### Risks / blockers
- The headless platform cannot place the pointer for GPUI's re-read, so the trial proves the Inbox follows the hover's end, not X11's pointer query.

### Evidence

Complete on Linux, 2026-11-10.

- `cargo build` ok; `cargo test --features trial --lib` 386 passed; `cargo clippy --all-targets --features trial` 12 warnings, the baseline. Full trial: 206 of 209 in each run (205 before, plus `inbox.leave-missed`), identical, no flakes; the 3 expected failures (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`).

- The check went green with no code change, so the fix was not written. GPUI ends a stale hover itself: on every focus change it re-reads the pointer (`Window::bounds_changed`, gpui-pre 0.3.10 `window.rs:2806`, via QueryPointer on X11) and re-checks every `on_hover` at the next paint (`div.rs`), so the split's `set_hovered(false)` runs and lays the Inbox out. X11 skips the leave only for grab-mode leaves (gpui-pre-linux `x11/client.rs:1403`); that hover then ends at the pointer's next motion in the window or the next focus change, which clearing on deactivation would not improve.
- New trial check `inbox.leave-missed` (section `inbox`, after `inbox.height`): over the split before, not hovered while another window has the focus, active again and not hovered, and a row leaving resizes the Inbox to two lines.

Deviations:
- I1 is recorded as will not fix in the final review; no production code changed.

## Phase 06 - Final review cleanup

Goal: the cleanup items of the [final review](010-inbox-final-review.md) are done (D1–D3).

### Tasks
- [x] D1: move `row_is`'s doc comment back above it, off `git_dot` (`app/src/panels/projects/mod.rs`).
- [x] D2: R5.2 says the height follows the lines the Inbox draws, as the code does.
- [x] D3: `sync_inbox` builds the Inbox's tree once per call and reads its rows, lines and strip counts from it.

### Acceptance criteria
- No behavior changes: `cargo build`, `cargo test --lib`, `cargo clippy` at the baseline, and the full trial passes in two runs.

### Out of scope
- T1–T3 of the final review; the optional item of the Phase 05 review.

### Risks / blockers
- D3 moves the line count out of `InboxPanel`; the trial's `inbox.height` and `inbox.collapse` checks cover it.

### Evidence

Complete on Linux, 2026-11-10.

- D1: `row_is`'s doc comment is back above it; `git_dot` has its own only.
- D2: R5.2 now says the height follows the lines the Inbox draws (its rows, and project headers when they show), and changes only when that count does.
- D3: `Tree::row_count` and `Tree::lines(collapsed)` in `inbox/model.rs`; `sync_inbox` builds one tree and reads rows, lines and the strip's counts from it; `InboxPanel::line_count` takes that tree.
- Tests: 1 new, red first (lib 386 to 387): `the_lines_drawn_are_the_rows_and_the_shown_headers_less_collapsed_rows`.
- `cargo build` ok; `cargo test --features trial --lib` 387 passed; `cargo clippy --all-targets --features trial` 12 warnings, the baseline.
- Full trial: 206 of 209 in each run, identical, no flakes; the 3 expected failures.

Deviations:
- None.
