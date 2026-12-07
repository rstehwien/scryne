# Final Review 014-tui-prototype

Reviewed 2026-12-06 on `014-tui-prototype` (`c72a63c`) against
[the spec](014-tui-prototype-spec.md), [the plan](014-tui-prototype-plan.md),
questions 01–03 and `AGENTS.md`.

## Executive summary

- The prototype meets the spec. Every requirement is either implemented and
  tested or recorded as deferred with an owner in the plan's Handoff and
  `TODO.md`. Every `AGENTS.md` check passes. No critical issues.
- Before closing: fix the design doc and `TODO.md` lines that still describe
  the pre-Phase 09 behavior (I1), and decide where Phase 08's open observations
  live (I2).
- The main debt is the `App` god object (T1) and leftover multi-view tab
  plumbing from Phase 09's removal of split tabs (C1, C2). Neither blocks a
  prototype. The daily-use spec should take them on before it grows the TUI.

## Verification

Run from `app/` on Linux, 2026-12-06.

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass, 542 tests |
| `cargo build -p scryne-protocol --target wasm32-unknown-unknown` | pass |
| `cargo build -p scryne-client --target wasm32-unknown-unknown` | pass |
| `cargo clippy … --target x86_64-pc-windows-gnu -- -D warnings` | pass |
| `cargo build --workspace --all-targets --target x86_64-pc-windows-gnu` | pass |
| `cargo audit` | pass: no advisories. 8 allowed warnings: 6 unmaintained (`bincode`, `ttf-parser`, `yaml-rust`, `zbus_names`, `zvariant`, `zvariant_derive`) and 2 yanked (`pin-project-lite`, `sha2`) |
| `cargo deny check licenses` | pass |

Windows tests run only in CI. `scripts/tui-sandbox.ps1` was never run, because
there is no PowerShell on the Linux host (plan Phase 08).

## Spec compliance

| Area | Result |
| --- | --- |
| Scope, live vs scripted | Met. Remote Open/Show and protocol-next items are disabled with the reason (`host.rs`, plan Handoff). |
| Libraries | Met, with one gap. Only the crates the spec names were added (`scry/Cargo.toml`). `crossterm`'s `bracketed-paste` comes from its default features. `insta` was not added (plan:1203); Phase 10 dropped it from the spec table (C4). Licenses are enforced by `deny.toml`. |
| Sandbox 1–4 | Met on Linux. Both scripts isolate the client and daemon directories (`tui-sandbox.sh:90-93`) and refuse a non-sandbox `--dir`. PowerShell is not observed. |
| Layout and discovery 1–7 | Met. Ctrl+P with `>`, the Command palette row, Ctrl+K Ctrl+K (`menus.rs:432`), Ctrl+] (`app/tests.rs:318`), kitty push/pop without probing (`mod.rs`, skipped on Windows and recorded), one view per tab, and tab titles. |
| Agent/Shell wording | Met. There are no user-visible "Session" strings. `no_visible_label_says_session` (`app/tests.rs:1131`) guards labels, menus, help and notices. `session.*` IDs and a search alias remain, as Phase 09 recorded. |
| Terminals and file actions 1–6 | Met. The history view, the resize policy (`tests/tui.rs` "a second client never resizes"), one-profile create, name search and create-if-absent New file are in place. |
| Documents 1–4 | Met. The segmented control has hover and click. Render limits, timeout, concurrency and cancel are in `render.rs:36,537`. The hybrid experiment is deferred (plan:543) to the Markdown spec. |
| Editing and saving 1–4 | Met. Scripted dialogs write nothing (`mod.rs` `scripted_dialogs_write_no_destination_or_configuration_file`). |
| Acceptance 1 | Met on Linux. Windows is not observed. |
| Acceptance 2 | Met. Model tests cover routing, focus, target identity, glyph widths, source mapping, buffer and resize policy. Daemon tests use temp-dir worlds. |
| Acceptance 3 | Met. The Handoff records library results, limitations and "macOS and Windows not observed". Captures are recorded as `--snapshot` commands. |
| Acceptance 4 | Met. `scryned` and `scryne-protocol` differ from `main` only in the Cargo `license` field. `scry`'s existing subcommands change only in a recorded bug fix (`files.rs:185`, upload credit stall, test `a_save_past_the_credit_window_does_not_stall`) and `run::config` becoming `pub(crate)`. |
| Acceptance 5 | Pending: depends on Phase 08, whose observations move to the daily-use spec's hand testing (I2, Phase 10). |

AGENTS.md rules:

| Rule | Result |
| --- | --- |
| No `#[allow]`/`#[expect]` to pass checks | Met. The only `#![expect]` is `tui/pixels.rs:3`, the designated float-to-int module, and it states its reason. |
| No integer `as` casts; float-to-int confined | Met. Every `as` numeric cast is in `pixels.rs`, and each value is checked and clamped. |
| Licenses, adapted-code notices | Met. No Fresh or Zed code was copied (plan Phase 09 B). `deny.toml` comments each license. |
| Tests never touch user dirs, clipboard or opener | Met. `tests/tui.rs` sets `SCRYNE_CLIENT_DIR`, `SCRYNED_*` and `HOME` to a temp world. Its `perform` panics on any `Effect::Host` (`tests/tui.rs:198`). Unit tests use `temp_dir`. Only `mod.rs` `event_loop` builds a real `Host`. |

## Architecture assessment

- The I/O boundaries are good. The model returns `Effect`s; `host.rs` alone
  touches the clipboard and openers; workers own the daemon I/O. This is what
  makes 542 tests possible without a desktop.
- `App` is a god object (T1). It has 39 fields (22 `pub`), and `impl App`
  blocks are spread across 9 modules. `app.rs` (2092 lines) mixes four
  concerns: connection updates (`app.rs:512-697`), focus and layout
  (`698-1090`), key dispatch and overlays (`1122-1569`), and mouse handling
  (`1612-1935`). Every feature touches it.
- Phase 09 changed the rule to one view per tab, but the multi-view data model
  and its call paths are still there (C1, C2). YAGNI until the split-tabs spec.
- Panicking calls in non-test code are all invariant `expect`s, such as
  built-in layouts and layout tree nodes. Acceptable.

## Critical issues

- None.

## Important improvements

- [x] I1. Stale docs contradict the shipped behavior. Fixed in Phase 10
  (`docs/tui-design.md` Terminal emulator collisions, `TODO.md`; plan Phase 10
  Evidence, row I1).
  - `docs/tui-design.md:323-331` still says Scry pushes no keyboard flags,
    that Ctrl+Shift+P "opens the file finder", and that the fix is "planned in
    014 Phase 09".
  - `docs/tui-design.md:317` says to keep file-finder behavior on Ctrl+P when
    Ctrl+Shift+P cannot be told apart.
  - `TODO.md:11-12` and `TODO.md:275-278` say Phases 01–07 are complete and
    Phase 09 is still to come.
  - `TODO.md:328-332` lists keyboard disambiguation and the history view as
    open, although Phase 09 did both.
  - `TODO.md:13` says 015 is "in clarification", but its plan awaits approval.
- [x] I2. Phase 08 is open by design: 39 observations and 3 tasks
  (plan:866-1131), with only Ghostty on Linux observed. Phase 08's acceptance
  is "Every observation has a result", so 014 cannot formally close until
  they run. Many will be invalidated by the daily-use rework. Owner decision:
  either keep 014 open until the post-rework run, or record in the plan
  Status and `TODO.md:284` that the observations move to the daily-use
  spec's testing phase.
  - Resolved in Phase 10: the observations and tasks move to the daily-use
    spec's hand testing, none passed. Phase 08 keeps the list and says so,
    as does the plan's Status line; `TODO.md`'s daily-use entry links to it
    (plan Phase 10 Evidence, row I2).

## Cleanup opportunities

- [x] C1. Naming and comments left over from split tabs. Fixed in Phase 10:
  `Needs::ResourceTab`, and the module map says "Tabs of one view each"
  (plan Phase 10 Evidence, row C1).
  - `commands.rs:172` `Needs::Composite` now means "a resource tab".
  - `actions.rs:268-272` matches on it.
  - `mod.rs:23` module map still says "composite views".
- [x] C2. The multi-view plumbing is dead under one view per tab: `Tab.views:
  Vec` and `Tab.focused` (`panels.rs:76,82`), `Point.view` (`app.rs:172,707`),
  `Panels::close_view(id, view)` (`panels.rs:214`), `App::close_view(.., whole)`
  (`app.rs:1002`), and `guard_close` counting views across the closing set
  (`editing.rs:1005-1019`). Recommendation: keep read compatibility for saved
  `views` and `stacked`, collapse the in-memory model to one `Resource`.
  - Fixed in Phase 10: `Tab.view`, and saved `views`, `stacked` and
    `focused` load through `SavedPanels` in `panels.rs`. Tests
    `panels::tests::a_saved_split_tab_opens_as_one_tab_per_view` and
    `app::tests::a_tab_holds_one_view_and_a_saved_split_tab_restores_as_tabs`
    pass (plan Phase 10 Evidence, row C2).
- [-] C3. Close tab duplicates Close view (`commands.rs:633-639`,
  `actions.rs:375`). Owner: daily-use spec (plan Phase 09 Evidence A, Handoff).
- [x] C4. The spec's Libraries table lists `insta` 1.49 (spec:43), which was
  not added (plan:512, :1203). Drop the row so the spec states the target.
  Fixed in Phase 10: the row is gone (plan Phase 10 Evidence, row C4).
- [x] C5. The plan quotes the old reason "select a session first"
  (plan:732, :932). The code now says "select an agent or shell first"
  (`actions.rs:161`). Fixed in Phase 10 (plan Phase 10 Evidence, row C5).
- [-] C6. The status-line button still reads `F1 Palette` (`screen.rs:35`)
  although Ctrl+P is primary. Hover redraws on every pointer event. Owner:
  daily-use spec (plan Phase 09 Evidence A).
- [-] C7. `App::new` reads `NO_COLOR` from the process environment
  (`app.rs:343`). It should be passed in with the other settings from `mod.rs`,
  so the model has no environment reads. Owner: daily-use spec, with T1
  (`TODO.md` daily-use entry).

## Technical debt register

- [-] T1. Split `App` by concern (connection updates, input dispatch, mouse,
  focus/layout) and narrow its `pub` fields, before the daily-use spec adds
  features. Owner: daily-use spec, as an early phase (`TODO.md` daily-use
  entry).
- [-] T2. `tests/tui.rs:35` is the fifth per-file `World` harness, after
  `cli.rs:29`, `routes.rs:36`, `started.rs:32` and `availability.rs:23`. This
  is a pre-existing convention. Recommendation: a shared `tests/common`.
  Owner: daily-use spec, in the same early phase as the `App` split (T1)
  (`TODO.md` daily-use entry).

Owned deferrals:

| Status | Debt | Owner |
| --- | --- | --- |
| [-] | Scrollbars, document selection/copy, themes, tabs/drop marks, Agents/Shells groups, one Files tree, workspace/project/root management, ending/naming sessions, scratch-first New file, context-menu breadth, startup image check | Daily-use spec (`TODO.md:284`) |
| [-] | `REPORT_ALTERNATE_KEYS`, hover-change-only redraw | Daily-use spec (plan Phase 09 Evidence B/A, Handoff; `TODO.md` key-collisions entry) |
| [-] | Phase 08's open observations and tasks | Daily-use spec's hand testing (I2) |
| [-] | Hybrid Markdown editing; Mermaid theming | Markdown spec (`TODO.md:304`) |
| [-] | Split tabs | Split-tabs spec (`TODO.md:317`) |
| [-] | Scratch, Save as, Trash (scripted today) | Scratch spec (`TODO.md`), 016 file operations (was 015) |
| [-] | Three-way merge in Review | Merge spec (`TODO.md:333`) |
| [-] | `host.open`, detected profiles, Git program, resize admission | Protocol-next (`TODO.md:339`) |
| [-] | 8 `cargo audit` warnings from `resvg`/`syntect`/`opener` trees | Allowed by `AGENTS.md`; watch upstream |

## Go / no-go recommendation

- Implementation: go. There are no critical issues, and every check passes
  after Phase 10.
- Closing 014: go. Every item above is `[x]` or `[-]` with an owner. Phase 08's
  observations move to the daily-use spec's hand testing, none passed.

## User gate

- Review Phase 10's Evidence in the plan and this artifact's markers, then
  close 014.
- Next: write and review the daily-use spec. Its early phase takes T1, T2 and
  C7; its hand testing takes the Phase 08 list. Example prompt: `Use the
  human-gated-spec-driven-ai-development skill to review-spec for
  specs/016-<label>-spec.md`.

## Resolution

Plan Phase 10 (Final review fixes) took I1, I2, C1, C2, C4 and C5, in the
Phase 10 commit ("014: Phase 10 final review fixes"). Its Evidence block in
[the plan](014-tui-prototype-plan.md) has one row per item, with the change
and the tests or checks. C3, C6, C7, T1 and T2 are deferred to the daily-use
spec. Every `AGENTS.md` check passes after it, with 542 tests.

The owner closed 014 on 2026-12-06. T1, T2 and C7 moved to 015 (TUI
groundwork); file operations became 016 and daily use 017.
