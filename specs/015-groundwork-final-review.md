# Final Review 015-groundwork

Reviewed 2026-12-07 on `015-groundwork` (`5b2e80d`) against
[the spec](015-groundwork-spec.md), [the plan](015-groundwork-plan.md),
questions 01 and `AGENTS.md`.

## Executive summary

- The spec is met, apart from three partial items: the bundle against CI's
  release binaries (I1), Node lookup outside the harness library (C8), and
  the kitty-flag check, which is recorded as a deviation. CI is green on all
  six jobs (run 47949303437). Every `AGENTS.md` check passes locally. No
  critical issues.
- Before closing, a short improvement phase should take on:
  - I1: the bundle fails against CI's binaries.
  - I2: the Windows host name drops OSC 7 reports on long machine names.
  - I3: the harness leaks processes when a test panics.
  - I4: sshd test sessions see the developer's HOME.
  - I5: plan Evidence calls failed runs green.
  - I6: a `rows.ps1 -Restart start` that fails never cleans up.
- The main debt is test-harness duplication (C1) and the `pub(super)` state
  left on `App` (T1). Neither blocks.

## Verification

Run from `app/` on Linux at `5b2e80d`.

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass, 618 tests, 0 ignored |
| `cargo build -p scryne-protocol --target wasm32-unknown-unknown` | pass |
| `cargo build -p scryne-client --target wasm32-unknown-unknown` | pass |
| `cargo clippy … --target x86_64-pc-windows-gnu -- -D warnings` | pass |
| `cargo build --workspace --all-targets --target x86_64-pc-windows-gnu` | pass |
| `cargo audit` | pass, 8 allowed warnings |
| `cargo deny check licenses` | pass |
| CI run 47949303437 | all three verify jobs and all three bundle jobs green |

## Spec compliance

| Area | Result |
| --- | --- |
| Crate 1–2 | Met: the harness is in `integration-tests/src/`; the tests are in `tests/{cli,routes,lifecycle,tui,captures,conformance,platform}.rs`. Node lookup sits in `tests/conformance.rs`, not the library (C8). |
| Crate 3, Acceptance 2 | Met. No `CARGO_BIN_EXE` remains, `scry/tests/` is gone, and scryned's tests are in-process. |
| Crate 4–5 | Met. Every skip goes through `require::skip` except `cli.rs:1329` (C4). |
| Crate 6 | Met. The fixtures are shared with both sandbox scripts, and `platform::the_tui_sandbox_script_…` runs those scripts. |
| TUI end-to-end 1–4 | Met, except kitty flags. The daemon lists `kitty-keyboard` as a limitation, so the quit test asserts that limitation instead (a recorded deviation; T8). |
| Platform 1, Acceptance 4 | Met. Phase 05 maps all 125 checks; a spot-check against the deleted scripts found no gap. |
| Platform 2 | Met. `--launchd`, the SSH routes, real sign-out and reboot, and every part of `rows.ps1` beyond parsing have never run (T8). |
| Platform 3, Acceptance 6 | Partly: the bundle job is green, but the bundle fails against CI's `scryne-<os>` binaries (I1). |
| Platform 4–5 | Met. Some lines in `docs/platform-testing.md` are stale (C3). |
| Node clients | Met. `node-clients.py` is gone. A04 runs on macOS and Linux only, which the owner accepted. |
| CI table | Met. Each runner requires more programs than the table lists, which the owner accepted. |
| Review captures 1–4 | Met: 13 scripts, and `SCRYNE_CAPTURES` writes `index.html`. |
| TUI model 1–3 | Met. `app.rs` is 325 lines with no `pub` field on `App` (the owner accepted `pub(super)`), and `NO_COLOR` is read only in `tui/mod.rs`. A method-by-method diff against `4a0b464` shows the moved bodies unchanged. |
| 014 observations | Met. All 39 have exactly one destination (plan Phase 08). |
| Acceptance 1, 3, 5, 7 | Met. Nothing is skipped on CI, the moved-test counts match, and the 14 snapshots are byte-identical. |

The `AGENTS.md` rules hold: no `#[allow]` or `#[expect]`, no `as` or
float-to-int casts, and no new dependency. The `gethostname` unsafe block
carries a SAFETY comment.

## Architecture assessment

- **The `App` split is clean where it went.**
  - `Focusing`, `Pointing` and `Syncing` are private to their modules and
    read through narrow getters.
  - The remaining shared state is `pub(super)`, and seven modules write it
    directly (T1).
  - Ten `pub` accessors exist only for the integration tests (I7).
- **The harness is well separated from product code** and needs no product
  hooks. Its own terminal client duplicates the attach logic (T4).
  Duplication inside the harness and the tests is the main cohesion cost
  (C1).
- **The product fixes are sound:**
  - `liveCwd` from OSC 7, with the host-name check;
  - `private_dir` for `serve --detached`;
  - CR, LF and CR LF pastes;
  - the `Infallible` matches on Rust 1.100.

## Critical issues

None.

## Important improvements

- [x] **I1 The bundle fails against CI's binaries without Rust.**
  - What happens: `programs::wasm()` (`programs.rs:57`) builds
    `scryne_client.wasm` with cargo unless `SCRYNE_TEST_BIN` holds one. The
    `scryne-<os>` artifact has no wasm, so `rows.sh --suite …/run-suite.sh
    <bin>`, the documented use, fails the WebAssembly conformance test with
    "cannot run cargo".
  - Fix: add the wasm to the `scryne-<os>` artifact, or let `run-suite` point
    a separate variable at `bin/`. Make the error name the missing file, not
    `SCRYNE_TEST_BIN`.
- [x] **I2 The Windows host name is the NetBIOS name.**
  - What happens: `platform/windows/mod.rs:26` reads `COMPUTERNAME`, which is
    uppercase, capped at 15 characters, and overridable. Shells report the DNS
    name. On a machine whose name is longer than 15 characters, every local
    OSC 7 report is dropped and `liveCwd` stays null. The test can't catch
    this, because it builds its URL from `host_name()` itself.
  - Fix: `GetComputerNameExW(ComputerNameDnsHostname)`.
- [x] **I3 The harness leaks processes when a test panics.**
  - `World::scry` (`world.rs:101`) waits with no limit, so a hung `scry`
    stalls the whole binary.
  - Spawned `scry attach` children and the scripted editor loop
    (`cli.rs:556`) are never killed.
  - `Detached::drop` (`daemons.rs:150`) can leave a daemon running on Unix.
  - `ChildDaemon` sends stderr to null (`daemons.rs:72`), so a daemon that
    fails to start loses its reason.
  - Fix: one kill-on-drop `Spawned` guard, a time limit on `scry`, a
    `stop_detached` fallback, and stderr in a log the panic shows.
- [x] **I4 sshd test sessions are only partly isolated.**
  - What happens: `sshd.rs:45` sets only `SCRYNED_STATE_DIR` and
    `SCRYNED_CONFIG`. The remote side runs with the developer's real HOME and
    `~/.bashrc`, against the rule that tests never touch the user's own
    directories. This was carried over from the old `routes.rs`.
  - Fix: also set `SCRYNED_RUNTIME_DIR` and `SCRYNE_CLIENT_DIR`, and point
    HOME at the world.
- [x] **I5 Plan Evidence calls failed runs green.** Eight lines say "run
  47879165343, green". That run, and 47891217094, concluded `failure`; their
  verify jobs were green. Commit 4c05ad4 (the render-runner timing fix) is in
  no Evidence block. Fix: say "verify jobs green", and name 47949303437 as the
  all-green run.
- [x] **I6 A failed `rows.ps1 -Restart start` cleans up nothing.**
  - What happens: `rows.ps1:515-538` has no try/finally, unlike `rows.sh`'s
    `abandon_start`. A failed start leaves a daemon and
    `$HOME\scryne-rows-restart` behind, and the next start then fails.
- [x] **I7 `App` has `pub` accessors used only by tests.**
  - What happens: `app.rs:183-230` adds `workspaces()`, `nav_mut()` and eight
    more. Production code still sets `app.documents` and `app.now` directly
    (`tui/mod.rs:261,402…`), so there are two ways to do the same thing.
    `nav_mut()` returns `&mut Navigator`, which is a `pub` mutable field in
    effect.
  - Fix: route production through the setters, and replace `nav_mut` with
    intent methods.

## Cleanup opportunities

- [ ] **C1 Harness duplication:**
  - about ten copies of "poll until a deadline";
  - `\\?\` stripping written out 17 times;
  - the test CA, identical in `routes.rs:120` and `conformance.rs:50`;
  - `listed`, in both `cli.rs` and `lifecycle.rs`;
  - `World::work` rebuilt by hand (`cli.rs:548…`);
  - `config` and `project` copied into `tui.rs`;
  - `capture::settled` against `Tty::settled`.

  Fix: one `eventually`, one path helper, and the CA in the harness.
- [ ] **C2 Timing:**
  - fixed sleeps used to synchronise (`cli.rs:970-1031`, `lifecycle.rs:191`);
  - `free_port()` releases the port before using it, with no retry;
  - `BETWEEN_KEYS` is 30 ms, so on a loaded runner Esc and the next key can
    arrive together and read as Alt+key.
- [ ] **C3 Stale lines in `docs/platform-testing.md`:**
  - M1 says the container tests skip on macOS; they are now compiled out
    there;
  - line 972 cites `app/crates/scry/tests/routes.rs`.
- [ ] **C4 Skip reporting:**
  - On Windows, `tests/platform.rs:140` reports a missing `powershell` under
    the name `bash`.
  - `cli.rs:1329` skips with a bare `println`, outside `require::skip`.
- [ ] **C5 Duplication in `ci.yml`:** the `require` lists and install steps
  are repeated between `verify` and `bundle` and will drift. Use YAML anchors
  or a composite action.
- [ ] **C6 Small product-code points:**
  - the "(481 / 480)" comment at `render.rs:554` reads as if those were the
    limits; they are the diagram's own counts;
  - the doc comment on `App`'s fields at `app.rs:72` is wrong for `reads` and
    `probes`;
  - `App::new` takes two `bool`s side by side, which a settings struct would
    keep from being swapped.
- [ ] **C7 `rows.sh` details:**
  - `cleanup_restart` has no fallback that kills its own daemon;
  - line 691 prints Apple-menu sleep directions on Linux;
  - `pgrep -f "$B/scryned serve"` treats the path as a regex.
- [ ] **C8 Node lookup is outside the library:** spec Crate 1 puts Node in the
  harness; `node()` lives in `tests/conformance.rs`.
- [ ] **C9 Missing tests:**
  - `liveCwd` becoming null when the shell leaves every root;
  - a CR-only paste into the comment overlay.

## Technical debt register

- [x] **T1** `App`'s shared state is still `pub(super)`, and seven modules
  write it directly (the owner accepted this). Owner: 017, before it grows
  the TUI. Done in 017 Phase 01: every `App` field is private, each
  concern's state is a struct with private fields in its module, and
  `app_and_each_concerns_state_keep_their_fields_private` in
  `app/crates/scry/src/tui/app/tests.rs` fails on a wider field (see the
  Phase 01 Evidence in `017-visual-design-plan.md`).
- [x] **T2** `live_cwd` runs a blocking `canonicalize` on the session task at
  every prompt, so a stale network mount could stall that session's output
  (`terminals/session.rs:735`). Fix: skip a report that repeats the last one.
  Owner: 016. Done in 016 Phase 01: `Session::live_cwd` skips a repeated
  report; test `a_repeated_directory_report_is_resolved_once` in
  `app/crates/scryned/tests/terminals.rs` (see the Phase 01 Evidence in
  `016-file-operations-plan.md`).
- [x] **T3** `docs/scryned-protocol.md:611` doesn't say that `liveCwd` is null
  outside every root, or that a report from another host leaves the old value,
  which the TUI's "here" then acts on. Owner: 016. Done in 016 Phase 01: the
  `session` row in `docs/scryned-protocol.md` (Rows) now says both.
- [ ] **T4** The harness's terminal client (`terminal.rs`, about 400 lines)
  duplicates the attach protocol, so every protocol change needs a second
  edit. Keep it: being independent of the code under test is the point.
- [ ] **T5** Capture scripts 02, 03, 04 and 08 replay TUI tests, and each of
  the 13 scripts builds a full sandbox. Owner: revisit if the suite's runtime
  hurts.
- [ ] **T6** `scry tui` sessions inherit the host daemon's environment,
  including `DISPLAY` and `WAYLAND_DISPLAY`. The first test that copies or
  opens would reach the real clipboard or opener. Fix: clear them in
  `Sandbox::tui_with`. Owner: 017, which reworks copy.
- [ ] **T7** `protocol 0.2` is hard-coded in `rows.sh:561` and `rows.ps1:652`.
  Owner: the next protocol bump.
- [ ] **T8** Never run:
  - `rows.sh --launchd`;
  - the SSH routes;
  - real sign-out and reboot;
  - every part of `rows.ps1` beyond parsing;
  - the CI bundle on the owner's Mac and Windows;
  - the kitty-flag pop on quit.

  Owner: the hand-testing pass, `TODO.md` item 5.
- [ ] **T9** Small harness and code points:
  - `Forwarder` has no `Drop`, so its thread and listener live for the whole
    test process;
  - `daemons.remove(1)` at `tui.rs:1300` is a magic index;
  - `save.rs:107` drops file-store errors silently, which predates this
    branch.
- [ ] **T10** The plan is 1,153 lines. The per-phase CI fix narratives could
  shrink to commit lists.

## Go / no-go recommendation

- Go, after one improvement phase (Phase 10) that takes I1–I6. I7 and C1–C9
  can come along if cheap; the T items stay with the owners above. Phase 09's
  by-hand review is deferred to `TODO.md` item 5, at the owner's request.

## User gate

- Review this artifact, and choose which items the improvement phase takes.
- If approved as is, treat 015 as complete and merge.
- Otherwise, run the improvement phase:
  `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 015-groundwork-plan.md`
  after Phase 10 is added from this review.
