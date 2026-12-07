# Plan 015-groundwork

Spec: [015-groundwork-spec.md](015-groundwork-spec.md).
Status: not started; awaiting approval.

## Run rules

Phases 01–08 run one at a time, each in a fresh subagent; Phase 09 is the
developer's. Each phase ends with a commit.

- Pass every check in `AGENTS.md` before marking a phase complete.
- No new dependency. Stop and report if a phase seems to need one.
- Moving a test keeps its name and assertions; only its harness calls change.
  Each phase that moves tests records the test count before and after.
- Tests never touch the user's own daemon, client directories, Trash,
  clipboard or opener.
- Each phase ends with an Evidence block under its heading: modules added or
  changed, tests added or moved, check results and deviations.

## Gaps

- `cargo test` gives `CARGO_BIN_EXE_*` only to a package's own tests
  (`app/crates/scry/tests/routes.rs:119`); the new crate must build `scry` and
  `scryned` itself.
- `scryned` lists `kitty-keyboard` as a limitation
  (`app/crates/scryned/src/terminals/session.rs:859`), so the quit check can't
  read kitty flags from the screen.
- `tests/tui.rs` drives `scry::tui::app::App` in process
  (`app/crates/scry/tests/tui.rs:171`), so the crate depends on `scry`'s library.
- The 016 plan's run rules name the old test files
  (`specs/016-file-operations-plan.md:26`).

## Phase 01 - The crate and its harness

Goal: `app/integration-tests/` holds the one harness and every test that starts a built program.

### Tasks
- [ ] Workspace member `scryne-integration-tests`, `publish = false`.
- [ ] Harness library: worlds, in-process and child daemons, forwarder,
      `sshd`, container engines, output watching, program lookup. It builds
      `scry` and `scryned` once per test run with the `cargo` that runs the
      tests, unless `SCRYNE_TEST_BIN` names a directory.
- [ ] `SCRYNE_TEST_REQUIRE`: a missing program fails a test it names.
- [ ] Move `scry/tests/{cli,routes,started,availability,tui}.rs` and
      `scryned/tests/launch.rs` into `tests/{cli,routes,lifecycle,tui}.rs`.
- [ ] Move `scripts/tui-fixtures/` to `fixtures/`; update both sandbox scripts.

### Acceptance criteria
- The same tests pass on all three CI runners; the counts match.
- `cargo test -p scryne-integration-tests` alone builds what it needs.
- No test outside the crate starts a built program.

### Risks / blockers
- Nested `cargo build` inside `cargo test` can contend for the build lock;
  build into the same target directory before any test starts.

## Phase 02 - `scry tui` end to end

Goal: tests drive the real `scry tui` in a terminal hosted by a temporary `scryned`.

### Tasks
- [ ] Terminal driver: start `scry tui` as a session at a size, read screen
      rows with attributes, type keys, paste, send SGR mouse, resize, wait for
      text with a timeout that names what it waited for.
- [ ] The end-to-end tests the spec lists, in `tests/tui.rs`.

### Acceptance criteria
- They pass on all three CI runners.

### Risks / blockers
- ConPTY may not pass SGR mouse sequences to `crossterm` on Windows. If so,
  stop and report before working around it.
- Kitty flags (Gaps): if no test can see the pop, record that and check the
  rest of quit.

## Phase 03 - Split `App`

Goal: `App` coordinates and each concern owns its state, with Phase 02's tests as the safety net.

### Tasks
- [ ] Connection updates, key dispatch and overlays, mouse, and focus and
      layout in their own modules with their own state.
- [ ] No `pub` field on `App`; `tui/app.rs` at most 700 lines without tests.
- [ ] `NO_COLOR` passed into `App::new`.

### Acceptance criteria
- Every existing test passes unchanged; walkthrough snapshots are unchanged.

### Out of scope
- Splitting other modules.

## Phase 04 - Review captures

Goal: capture scripts render to one HTML review page.

### Tasks
- [ ] Capture-script format and parser; HTML rendering of screen rows.
- [ ] `tests/captures.rs`: each script a test; `SCRYNE_CAPTURES` writes the
      captures and `index.html`.
- [ ] The capture scripts the spec lists.

### Acceptance criteria
- Captures pass on all three runners; the page opens offline in a browser.

## Phase 05 - The scripts' checks as tests

Goal: every check the four platform scripts make without a person is a test.

### Tasks
- [ ] A table of every check in `smoke.sh`, `smoke.ps1`, `macos-rows.sh` and
      `windows-rows.ps1`: the test that covers it, or why it needs a person or
      a particular host.
- [ ] Write the tests the table lacks, in `cli`, `routes` or `lifecycle`.

### Acceptance criteria
- The table is complete and in Evidence; the new tests pass on all three runners.

### Out of scope
- Changing or removing the scripts.

## Phase 06 - Rows scripts and platform docs

Goal: one rows script per OS family holds only the manual and host-specific steps.

### Tasks
- [ ] `platform/rows.sh` and `rows.ps1` from Phase 05's table, with the same
      row IDs and log; each first runs the suite against its binaries.
- [ ] Delete the four old scripts.
- [ ] Rewrite `docs/platform-testing.md` for the suite and the rows scripts.

### Acceptance criteria
- `rows.sh` passes `bash -n` and `shellcheck` and its local route runs on
  Linux; `rows.ps1` parses in CI's PowerShell.

### Risks / blockers
- No PowerShell on the Linux host; the Windows runner checks `rows.ps1`.

## Phase 07 - Node conformance, CI and the bundle

Goal: CI runs everything with nothing skipped, and a machine without Rust runs the suite.

### Tasks
- [ ] `tests/conformance.rs`: the A04 comparison and the WebAssembly host,
      with `rcgen` for the CA; delete `app/scripts/node-clients.py`.
- [ ] CI: install the spec's programs per runner; set `SCRYNE_TEST_REQUIRE`.
- [ ] Per-OS bundle: test executables, fixtures and a runner script, uploaded
      beside the binaries; a CI job runs it with no `cargo` on `PATH`.

### Acceptance criteria
- CI is green on all three runners with every required program present.

### Risks / blockers
- Podman or `sshd` behaving differently on CI's Ubuntu; fix the harness, not
  by dropping the requirement.

## Phase 08 - 014 observations

Goal: every 014 Phase 08 observation is a test, assigned to 016 or 017, or a by-hand row.

### Tasks
- [ ] Classify the 39 observations; write the tests that today's behavior allows.
- [ ] Add assigned ones as tasks in the 016 plan or the 017 entry of `TODO.md`.
- [ ] The "By hand" section of `docs/platform-testing.md`.
- [ ] Point the 016 plan's run rules at the new crate.

### Acceptance criteria
- Each observation has one destination, listed in Evidence.

## Phase 09 - Developer review

Goal: the developer checks what tests cannot.

### Tasks
- [ ] Open the review page from `SCRYNE_CAPTURES` and judge it against a real
      terminal.
- [ ] When convenient, not blocking: run the CI bundle on the Mac and Windows.

### Acceptance criteria
- Each item marked passed, failed or deferred by the developer.
