# Final Review - 010 inbox

## Executive summary
- Phases 01 to 04 are implemented and committed (`7d350b5`..`b268ad9`): the status model keeps `msg` and gains `manual`, a pure Inbox model, the Inbox panel with its keys and actions, hiding, sizing and minimizing, and project indicators. About 3,800 lines added outside `specs/`, about 950 of them trial code.
- One review: mine, from the spec, the plan, both questions files and the code (`git diff 9527946 b268ad9`). It is not independent: the same model family wrote the code.
- No critical findings. One important finding, a missed mouse-leave holding the Inbox's size (I1), turned out in Phase 05 not to occur: GPUI already ends the hover on every focus change (see Resolution).
- Verified now on Linux: `cargo build` ok; `cargo test --features trial --lib` 386 passed; `cargo clippy --all-targets --features trial` at the 12 baseline warnings (9 library, 3 trial); full trial 205/208 in both runs, outcomes identical, no flakes; the 3 failures are the declared ones (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`).
- Not run: the owner checks in the spec's Acceptance (plan, Phase 04 evidence). Acceptance is therefore not met.

## Spec compliance
| Requirement | Verdict | Evidence |
|---|---|---|
| R1.1, R1.3 | met | `inbox::model::group`, `Tree::build`; tests `each_status_and_unread_mark_has_its_group`, `only_sessions_in_a_group_have_rows_and_rows_are_never_merged` |
| R1.2 | met | leaving rules through the real `status::Model` in `model.rs` tests; trial `inbox.blocked`, `inbox.done` |
| R1.4 | met | `inbox::entries` reads every project; trial `inbox.enter-focus-mode` |
| R2.1, R2.2 | met | `Header::counts`, `shows_headers`, `render_counts`; trial `inbox.order` |
| R2.3, R2.4 | met | `Row::section`, `urgency`; tests with ties; trial `inbox.order` |
| R2.5 | met | `Tree::kept`, `InboxPanel::set_hovered`, window-deactivation fallback; four freezing tests |
| R2.6 | met | collapsed badge through `badges::badge_alone`; `dump`/`restore`; trial `inbox.collapse` |
| R3.1 | met | `row::elapsed`, 30 s `tick_loop`, `detail`; `Model::msg` only while a report set the status |
| R3.2 | met | `row::fit`; tooltip in `render_line` |
| R4.1 | met | shared `projects::go_to_session`; trial `inbox.blocked`, `inbox.enter-focus-mode` |
| R4.2–R4.5 | met | `on_read_selected`, `dismiss_all_done`, row and header menus; `Model::{dismiss, clear, mark_read}` tests; trial `inbox.done`, `inbox.dismiss-all-done`, `inbox.focus-key` |
| R4.6, R4.7 | met on Linux | `inbox::init` keys, `focus_inbox`, `return_from_inbox`, `show_message`; Linux rebinds Kit's inspector key; trial `inbox.focus-key`; macOS not built |
| R4.8 | met | `describe(_, Source::Manual)` |
| R5.1 | met | `Panel::visible` false with no lines; Kit collapses the slot (Phase 03 check); trial `inbox.height` |
| R5.2 | met, wider than written | the height follows lines drawn, so a header's collapse resizes too (D2); drag kept by `size::Slot`; I1 |
| R5.3, R5.4 | met | `minimize_inbox`, `render_inbox_strip`, `on_inbox_layout`; trial `inbox.minimize` |
| R6.1–R6.4 | met | `indicator::rank`, `strongest`, `of_project`, `GitState::item_dots`; every adjacent pair tested; trial `indicator.rank-1`..`rank-9`, `indicator.blocked-beats-git` |
| R6.5 | met | computed in the header's render (`project_indicator`) |
| Acceptance, automated | met | above |
| Acceptance, owner checks | not run | plan, Phase 04 evidence |

## Architecture assessment
- The rules are pure and separate from GPUI: `inbox/model.rs` (membership, order, freezing), `inbox/row.rs` (time, truncation), `inbox/size.rs` (height, split shares, drag detection) and `projects/indicator.rs` (ranking, words). That is why all 46 new unit tests run without a window, and why the R1.2 tests can drive the real status model instead of a stand-in.
- The panel follows sessions the way the Projects panel does (`observe` per session with a change `Mark`), and the click path is now shared as `projects::go_to_session` rather than copied, so R4.1 cannot drift from spec 008.
- The sizing reaches past the dock's public surface: `workspace/splits.rs` measures hover, extent and tab bar height through the skin because Kit keeps them private, and `size::Slot` infers the owner's drag from size changes. It works, and the trial covers it, but it is the most fragile part of the cycle (I1, T1).
- The Inbox's strip and the measurements are process globals (`inbox::Strip`, `splits::Measured`), keyed by Kit `NodeId`. Correct for one window, like spec 009's T1.
- `sync_inbox` runs on every Inbox notify (each session change, each selection move, the 30 s tick) and builds the session list two or three times per call (D3). Cheap at today's session counts.

## Critical issues
- None.

## Important improvements
- [!] I1. Will not fix: GPUI already ends a stale hover on every focus change by re-reading the pointer and re-checking hover at the next paint ([Phase 05 review](010-inbox-phase-05-review.md), row I1; trial `inbox.leave-missed`). A stale split hover can hold the Inbox's size. `splits::set_hovered` (`app/src/workspace/splits.rs:50`) keeps a set of hovered splits that only a mouse-leave clears. `InboxPanel` clears its own `hovered` when the window deactivates (`app/src/panels/inbox/mod.rs:286`), as Phase 02's risk asked, but nothing clears `Measured::hovered`; `sync_inbox` only ignores it while the window is inactive (`app/src/workspace/inbox.rs:201`). If the leave never arrives (pointer leaves through a window switch or an overlay), then once the window is active again `pointer_over` stays true and the Inbox neither appears, hides nor resizes until the pointer crosses the dock and leaves. Not reproduced: it depends on whether GPUI on X11 delivers the leave. Fix: on window deactivation, clear `Measured::hovered` and call `sync_inbox`, beside the Inbox's own fallback; unit-test the clear.

## Cleanup opportunities
- [x] D1. Fixed in Phase 06 ([Phase 06 review](010-inbox-phase-06-review.md), row D1). A doc comment was split from its function: `/// Whether \`row\` is the one \`key\` names.` now sits above `git_dot` (`app/src/panels/projects/mod.rs:2408`), so `git_dot` carries two summaries and `row_is` none. Move the line back above `row_is`.
- [x] D2. Fixed in Phase 06 by amending R5.2 to the lines drawn (row D2). R5.2 said the height follows the row count; the code follows the lines drawn, so collapsing a header resizes the Inbox (Phase 03 deviation). The behavior is the better one; amend R5.2 to "the lines it draws (its rows, and project headers when they show)" so the spec and code agree.
- [x] D3. Fixed in Phase 06 (row D3; test `the_lines_drawn_are_the_rows_and_the_shown_headers_less_collapsed_rows`). `sync_inbox` called `inbox::row_count` and `line_count`, each building `entries(cx)`, and the strip builds a third `Tree`. Build the tree once per call and derive rows, lines and counts from it.

## Technical debt register
- [ ] T1. `size::Slot` tells the owner's drag from Scryne's own size by comparing heights. Kit rescales split sizes silently on window resize and writes all of a split's measured sizes back on any finished drag (`dock_area.rs:1150`, gpui-base 0.8.1), so in a split of three or more slots, a window resize followed by a drag on another handle can record the Inbox's rescaled height as a dragged maximum. The default layout has two slots, so it does not arise there. Owner: the next spec that touches the dock, or a Kit event that says which handle moved.
- [ ] T2. Process-global `inbox::Strip` and `splits::Measured`, the latter never pruned of removed nodes. Same owner as spec 009's T1 (the daemon-architecture cycle).
- [ ] T3. `panels/projects/mod.rs` is 2,563 lines and `workspace/mod.rs` 2,046. Owner: the next spec that touches either (spec 009's T4 continues).

## Resolution
- Phase 05 of the plan took I1: the new trial check `inbox.leave-missed` passed with no code change, and the cause is in GPUI (`window.rs:2806`; `x11/client.rs:1403` for the grab-mode leaves X11 skips). I1 is `[!]`; no production code changed. Evidence: [Phase 05 review](010-inbox-phase-05-review.md). Not yet committed.
- Verified after Phase 05: `cargo build` ok; `cargo test --features trial --lib` 386 passed; `cargo clippy --all-targets --features trial` 12 warnings, the baseline. Full trial: 206 of 209 in each run (205 before, plus `inbox.leave-missed`), identical, no flakes; the 3 expected failures (`term.resize-redraw-login`, `term.resize-redraw-norc-longprompt`, `restore.restart-dirty-doc`).
- Phase 06 fixed D1–D3; its review has one row per item. D2 changed the spec: R5.2 now follows the lines drawn. Not yet committed.
- Verified after Phase 06: 387 unit tests; clippy at the 12 baseline warnings; full trial 206/209 in both runs, identical, only the 3 declared failures.
- T1–T3 stay open with the owners named in the register.

## Go / no-go recommendation
- Go for merging on Linux once the owner checks pass.
- No-go for declaring spec 010 complete until the four owner checks in the plan's Phase 04 evidence are run and recorded.

## User gate
- Run the owner checks (plan, Phase 04 evidence) and record their results there.
- Review Phases 05 and 06 (plan evidence, phase reviews, Resolution above), then commit if you accept them.
- If you accept the work as it stands, commit this review and start the next cycle: `Use the human-gated-spec-driven-ai-development skill to review-spec for specs/011-<label>-spec.md`
