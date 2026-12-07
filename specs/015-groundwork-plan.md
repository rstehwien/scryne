# Plan 015-groundwork

Spec: [015-groundwork-spec.md](015-groundwork-spec.md).
Status: Phase 01 complete (pending CI on macOS and Windows); Phase 02 next.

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
- [x] Workspace member `scryne-integration-tests`, `publish = false`.
- [x] Harness library: worlds, in-process and child daemons, forwarder,
      `sshd`, container engines, output watching, program lookup. It builds
      `scry` and `scryned` once per test run with the `cargo` that runs the
      tests, unless `SCRYNE_TEST_BIN` names a directory.
- [x] `SCRYNE_TEST_REQUIRE`: a missing program fails a test it names.
- [x] Move `scry/tests/{cli,routes,started,availability,tui}.rs` and
      `scryned/tests/launch.rs` into `tests/{cli,routes,lifecycle,tui}.rs`.
- [x] Move `scripts/tui-fixtures/` to `fixtures/`; update both sandbox scripts.

### Acceptance criteria
- The same tests pass on all three CI runners; the counts match.
- `cargo test -p scryne-integration-tests` alone builds what it needs.
- No test outside the crate starts a built program.

### Risks / blockers
- Nested `cargo build` inside `cargo test` can contend for the build lock;
  build into the same target directory before any test starts.

### Evidence

Modules added (`app/integration-tests/`, workspace member
`scryne-integration-tests`, `publish = false`, GPL-3.0-or-later):

- `src/programs.rs`: `bin_dir`, `scry`, `scryned`. Without `SCRYNE_TEST_BIN`,
  the first program a test process needs runs `cargo build --quiet --bins -p
  scry -p scryned --message-format=json-render-diagnostics` with `$CARGO`
  (compile-time `CARGO` as fallback), in the workspace, with the test
  executable's profile (`debug`, `--release` or `--profile`), behind a
  `OnceLock`; the directory comes from the `scry` artifact message. With
  `SCRYNE_TEST_BIN`, the directory (made absolute against the test's working
  directory, which under `cargo test` is the crate) must hold both programs.
  Also `find` (on `PATH`, `.exe` too), `repo_root`, `fixtures`.
- `src/require.rs`: `SCRYNE_TEST_REQUIRE` (names separated by commas or
  whitespace) and `skip(test, program, why)`, which prints why, or panics
  when the program is required.
- `src/world.rs`: `World` (temp root, daemon `Paths`, client dir, canonical
  `work`, extra `env`); `env`, `command`, `command_with`, `scry`, `scry_with`,
  `scry_ok`, `mint`, `login`, `descriptor`, `write_descriptor`, `profiles`,
  `inspect`, `revision`, `state_of`, `stop`.
- `src/daemons.rs`: `serve` / `InProcess` (with listener addresses),
  `until_answering`, `ChildDaemon` (`scryned serve`; dropped with SIGTERM on
  Unix, then kill), `Detached` (`scryned start`, stopped with `scry daemon
  stop` when dropped; Windows kills the starter's children if that fails),
  `stop_children` (Windows), `stop_detached` (Linux, via `/proc`).
- `src/forward.rs` `Forwarder`; `src/watch.rs` `Watched` (`wait_for` with
  escape sequences and whitespace dropped, `wait_for_raw`; 20 s);
  `src/sshd.rs` `Sshd` (Unix); `src/containers.rs` `container`/`Container`;
  `src/process.rs` `code`, `out`, `err`, `fields`, `free_port`, `appears`,
  `gone`, `exit_within`, `alive`/`ends`/`reap`/`kill_helper` (Unix), `git`.
- Unit tests (8, written with the code they test, not red first):
  `require` list parsing and skip/fail verdict; `programs` given-directory
  check, profile arguments, artifact directory; `watch` bare text and wrapped
  waits; `forward` cut and reconnect.

Modules changed:

- `app/Cargo.toml`: member `integration-tests`; `crossterm` and `ratatui`
  became workspace dependencies (same versions and features) so the TUI tests
  use them; no new crate in `Cargo.lock`. `crates/scry/Cargo.toml` uses them
  and drops its dev-dependencies (`rcgen`, `tokio`), whose only users moved.
- Fixtures: `scripts/tui-fixtures/` moved to `app/integration-tests/fixtures/`;
  `include_str!`/`include_bytes!` paths updated in `scry`'s `highlight.rs`,
  `markdown.rs`, `render.rs` and `docview/tests.rs`; `scripts/tui-sandbox.sh`
  and `.ps1` copy from `$fixtures`. `shellcheck` passes on the `.sh`;
  `tui-sandbox.sh --reset --no-tui --dir <scratch> --bin app/target/debug`
  set up both daemons from the new fixtures, then `--stop` stopped them. The
  `.ps1` is not run here (no PowerShell on this host).

Tests moved (names unchanged, `--list` before and after identical; bodies
changed only in harness calls):

| From | To | Defined | Run on Linux before | Run on Linux after |
| --- | --- | --- | --- | --- |
| `scry/tests/cli.rs` | `tests/cli.rs` | 14 | 14 | 14 |
| `scry/tests/routes.rs` | `tests/routes.rs` | 6 | 6 | 6 |
| `scry/tests/tui.rs` | `tests/tui.rs` | 7 | 7 | 7 |
| `scry/tests/availability.rs` | `tests/lifecycle.rs` | 5 | 5 | 5 |
| `scry/tests/started.rs` | `tests/lifecycle.rs` | 2 | 1 | 1 |
| `scryned/tests/launch.rs` | `tests/lifecycle.rs` | 1 | 0 | 0 |
| Total | | 35 | 33 | 33 |

`cargo test --workspace` on Linux: 542 passed before, 550 after (the 8 new
harness unit tests); nothing failed or was ignored. On this host every route
test ran: `sshd`, Podman and Docker are present, and `--nocapture` printed no
skip.

Checks (Linux host):

- `cargo fmt --all -- --check`: pass.
- `cargo clippy --workspace --all-targets -- -D warnings`: pass.
- `cargo test --workspace`: pass (550).
- `cargo build -p scryne-protocol --target wasm32-unknown-unknown`: pass.
- `cargo build -p scryne-client --target wasm32-unknown-unknown`: pass.
- `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`: pass.
- `cargo build --workspace --all-targets --target x86_64-pc-windows-gnu`: pass.
- `cargo audit`: pass (8 allowed warnings, as before).
- `cargo deny check licenses`: pass.
- No `CARGO_BIN_EXE_` remains in any crate; `scry/tests/` is gone and
  `scryned/tests/` keeps only in-process tests.
- `cargo test -p scryne-integration-tests` alone: with `target/debug/scry`
  and `scryned` deleted and `scry`'s `main.rs` touched, `--test lifecycle`
  rebuilt both and passed (6). The nested build did not contend for the
  build lock.
- `SCRYNE_TEST_REQUIRE`: with `PATH` lacking Podman, the Podman route test
  printed `skipped the podman route: no podman or pgrep on this host` and
  passed; with `SCRYNE_TEST_REQUIRE=sshd,podman` it failed with `the podman
  route needs podman, which SCRYNE_TEST_REQUIRE requires: ...`.
- `SCRYNE_TEST_BIN`: an absolute `app/target/debug` ran `lifecycle` (6
  passed); a directory without the programs failed naming the variable and
  the missing `scry`.

Pending CI (not run here; nothing pushed): the macOS and Windows runners,
including the Windows-only `ctrl_c_stops_a_program_in_a_session_of_a_started_daemon`
and `a_piped_start_closes_its_output_when_it_exits`, and `tui-sandbox.ps1`
with the moved fixtures. Both Windows tests compile and pass clippy for
`x86_64-pc-windows-gnu`.

Deviations:

- One environment for every program a world starts: `HOME` is the world's
  root, `SCRYNED_BIN` names no program, and `SCRYNE_SESSION_ID`, `SCRY_SSH`,
  `VISUAL`, `EDITOR` and `SCRYNED_RUNTIME_DIR` are removed. Before, `started`
  set neither `HOME` nor `SCRYNED_BIN`, `launch` set only the daemon
  directories, and `cli`'s launcher test kept `SCRYNED_RUNTIME_DIR`. The
  launcher test sets `SCRYNED_BIN` to the built `scryned` on top.
- Child daemons in `availability` were killed when dropped and the SSH
  route's remote got SIGTERM; `ChildDaemon` sends SIGTERM on Unix and kills
  after ten seconds.
- Waits were unified: `Watched::wait_for` drops escape sequences and
  whitespace (before, `started` and `availability` matched raw text, a
  stricter test of the same output) and waits 20 s; `until_answering` waits
  10 s; the launcher test waits up to 10 s, not 5 s, for the descriptor to go.
- `World::state_of` no longer asserts that `scry ls` succeeded (only
  `availability`'s did); each caller's assertion on the state still fails
  if it did not. The four `scryned.exists()` asserts became the harness's
  check that the bin directory holds both programs.
- The availability helpers became free functions in `lifecycle.rs`
  (`login`, `start_session`, `pid_of`): `session` and `pid` would have been
  shadowed by the tests' locals of those names.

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
