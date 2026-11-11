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
- [ ] Failing tests first for each rule below.
- [ ] `status.rs`: keep each record's `msg`; expose the shown record's. Add `Source::Manual`, with `dismiss` (a `done` or exit-0 session to `idle`) and `clear` (needs-* or `error` to `idle`). `describe` says "cleared by you".
- [ ] `inbox/model.rs`: from each session's status, unread, agent flag, project and `since`, build the rows (R1.1), groups, per-project order (R2.3), header order (R2.4) and counts (R2.1).
- [ ] The frozen order (R2.5): while frozen, existing rows and headers keep their positions, new rows append to their group, removed rows go; unfreezing applies the computed order.
- [ ] `projects/indicator.rs`: one rank over session badges and Git dots (R6.2), the winner of a project, and its tooltip words (R6.4).

### Acceptance criteria
- Unit tests cover every R1.1 and R1.2 row, R2.3 and R2.4 ordering with ties, R2.5 freezing, `dismiss` and `clear`, and every adjacent pair in R6.2.
- `cargo build`, `cargo test --lib` and `cargo clippy` pass with no new warnings.

### Out of scope
- Any rendering, layout or key binding.

### Risks / blockers
- Spec 006's tests assume `Source` has no `Manual`; matches over `Source` need the new arm.

## Phase 02 - The Inbox panel

Goal: the Inbox shows its tree and rows, and every action and key works (R2, R3, R4).

### Tasks
- [ ] Failing tests first: R3.1's time format and R3.2's truncation order.
- [ ] Render the tree from the phase 01 model, observing `Sessions` and each session as the Projects panel does: headers with counts and the collapsed badge, rows with icon and badge, label, detail and time, refreshed every 30 s. Freeze while hovered.
- [ ] Collapsed headers are saved by `dump` and read by `restore`.
- [ ] Click and Enter go where the Projects panel row goes (R4.1); Space, Dismiss, Dismiss all done, Clear status, Go to and Mark read (R4.2–R4.5).
- [ ] Keys (R4.6). Ctrl+Shift+I (`primary-shift-i`) focuses or returns, with the empty-Inbox status bar message (R4.7).
- [ ] Trial checks in a new `trial/inbox.rs`, using `reports.rs`'s fake agents in two projects: blocked row with its `msg`, leaves on `working`; Done stays after focus, leaves on typing and Dismiss; Dismiss all done; header order and the hidden single header; Enter in focus mode.

### Acceptance criteria
- Those trial checks and phase 01's tests pass; the full trial passes, the same in two runs.

### Out of scope
- Height, hiding and minimizing (phase 03); project indicators (phase 04).

### Risks / blockers
- Freezing while the pointer is over the list needs hover tracking on the whole panel. A mouse-leave that never arrives must not freeze it for good, so unfreeze on the next window deactivation as well.

## Phase 03 - Hide, size and minimize

Goal: an empty Inbox is hidden, its height follows its rows, and minimizing leaves a strip (R5).

### Tasks
- [ ] Failing tests first: the height for a row count, the cap at half the group, the dragged maximum, and when a change waits for the pointer.
- [ ] `Panel::visible` is false with no rows or while minimized; check that Kit collapses the slot and the Projects panel takes it.
- [ ] Set the split sizes when the row count changes (`DockArea::set_split_sizes`), unless the pointer is over the Inbox or its neighbors; keep a dragged height as the maximum and save it in the layout.
- [ ] The minimize button and `inbox.minimize`; the strip at the top of the Projects panel while minimized with rows; a click restores. Hiding the Projects panel while minimized restores the Inbox first (R5.4).
- [ ] Trial checks: hidden with no rows, height follows rows, minimize shows the strip with counts, and the R5.4 order.

### Acceptance criteria
- Those trial checks pass with the earlier ones; the full trial passes in two runs.

### Out of scope
- An Inbox moved alone into an area of its own: it hides, and the area shows as Kit draws an area with no visible panel.

### Risks / blockers
- If Kit does not collapse a hidden panel's split slot, the Inbox needs a zero-height size instead. Check first, before the other tasks.
- A split size set by Scryne must not be read back as the owner dragging it.

## Phase 04 - Project indicators

Goal: every project header shows its most important indicator, expanded or collapsed (R6).

### Tasks
- [ ] Draw the phase 01 winner at the right edge of each project header: a session badge through `badges.rs`, a Git dot as the folder rows draw it. Tooltip from R6.4.
- [ ] Recompute on session, Git and project changes, within one render (R6.5).
- [ ] Trial checks: each R6.2 rank on a header, expanded and collapsed, including a blocked agent beating a changed folder.
- [ ] List the owner checks from the spec's Acceptance in the evidence, with their results once run.

### Acceptance criteria
- Those trial checks pass with all earlier ones; `cargo test --lib`, `cargo clippy` and the full trial pass, the same in two runs.
- The owner checks are run on Linux and recorded.

### Out of scope
- Counts on the project header; the Inbox already shows them.

### Risks / blockers
- The header's right edge already holds the focus-mode icon; the indicator sits before it, and the project name truncates first.
