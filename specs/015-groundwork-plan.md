# Plan 015-groundwork

Spec: [015-groundwork-spec.md](015-groundwork-spec.md).
Status: Phases 01–04 complete (pending CI on macOS and Windows); Phase 05 next.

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
- [x] Terminal driver: start `scry tui` as a session at a size, read screen
      rows with attributes, type keys, paste, send SGR mouse, resize, wait for
      text with a timeout that names what it waited for.
- [x] The end-to-end tests the spec lists, in `tests/tui.rs`.

### Acceptance criteria
- They pass on all three CI runners.

### Risks / blockers
- ConPTY may not pass SGR mouse sequences to `crossterm` on Windows. If so,
  stop and report before working around it.
- Kitty flags (Gaps): if no test can see the pop, record that and check the
  rest of quit.

### Evidence

Modules added (`app/integration-tests/src/`):

- `terminal.rs`: `Tty`, the terminal driver. `Tty::start(host, Launch)`
  connects to the host daemon with a minted token, synchronizes state,
  registers the working directory as a root, `terminal.create`s the session
  at the given size with `argv` and `env`, and returns once its first screen
  is in. A thread keeps a `Replica` from the checkpoint and output updates,
  credits the streams, and attaches again after `event.terminalReset`.
  Typing acquires a free terminal (the connection is synchronized); `resize`
  is `terminal.takeControl` with a size, then waits for the screen at it.
  API: `shot`, `write`, `type_text`, `key(s)`, `paste` (bracketed when the
  program asked), `pointer`, `click`, `right_click`, `wheel`, `hover`,
  `drag`, `resize`, `wait_until`, `wait_for`, `wait_for_at`, `wait_gone`
  (30 s; the failure names what it waited for and prints the screen),
  `limitations`, `exited`, `screens`. A refused input fails the next wait.
- `shot.rs`: `Shot`, one screen: the protocol `Screen` whole (both screens,
  runs with text, colours and flags, cursor, modes, palette, default
  colours), so Phase 04 renders it as is; read by cell as text (`lines`,
  `line`, `text_from`, `has_at`, `find`, `locate`) and attributes (`run_at`).
- `keys.rs`: `Key` bytes (application cursor mode honoured), `paste`, SGR
  mouse reports (`Pointer`: press, release, drag, move, wheel; `Button`).
- `sandbox.rs`: `Sandbox`, the TUI sandbox from `fixtures/` as
  `tui-sandbox.sh` builds it: `alpha` (local; `atlas`, `notes`) and `beta`
  (pinned WSS; `beacon`) as `scryned serve` children with a Shell profile,
  both client profiles in alpha's client directory, and a host daemon.
  `tui(cols, rows, args)` runs `scry tui` in a shell's session of the host
  with alpha's variables and `NO_COLOR`, `TMUX`, `STY` empty; `started`
  adds `--glyphs unicode` and waits for the navigator.

Modules changed: `world.rs` (`World::variables`, which `env` uses);
`lib.rs`; `Cargo.toml` (`scry` and `scryne-client` moved from
dev-dependencies to dependencies; `Cargo.lock` unchanged).

Tests added (12): unit tests for key bytes, pastes, SGR reports and reading
rows by cell (it caught text read from a wide cell's second column, fixed);
in `tests/tui.rs`: `the_first_screen_shows_both_workspaces_and_their_projects`,
`ctrl_p_opens_the_palette_which_filters_and_runs_a_command`,
`ctrl_k_opens_the_command_menu_whose_letters_reach_commands`,
`a_right_click_selects_the_row_and_opens_its_context_menu`,
`a_file_opens_and_typed_and_pasted_edits_save_to_disk` (also wheel, hover
and a tab drag), `a_shell_starts_in_a_panel_and_takes_what_is_typed`,
`a_resize_redraws_at_each_size_collapsing_when_narrow`,
`quitting_gives_the_shell_its_screen_back_with_mouse_reporting_off`. The
seven existing `tui.rs` tests are unchanged. The end-to-end tests were
written against screens the driver showed; the TUI's behaviour already
existed, so their red step was the missing driver.

Flakiness: `--test tui` ran 8 times in a row and twice as two concurrent
runs: 15 passed each time, about 10 s. No test process or directory was
left behind.

Checks (Linux host): `cargo fmt --all -- --check` pass; `cargo clippy
--workspace --all-targets -- -D warnings` pass; `cargo test --workspace`
pass (562, was 550); both wasm32 builds pass; Windows clippy and build
pass; `cargo audit` pass (8 allowed warnings); `cargo deny check licenses`
pass.

Pending CI (not run here; nothing pushed): the macOS and Windows runners.
On Windows nothing shows yet whether ConPTY passes the TUI's SGR mouse
reports, alternate screen and mouse modes through; the first-screen, mouse
and quit tests will tell. The Windows launch is `cmd.exe /d /k <scry> tui`,
which assumes no space in the `scry` path.

Deviations:

- Kitty flags: the daemon keeps none (`kitty-keyboard` is a limitation), so
  the pop is not observable; the quit test asserts that limitation, and the
  primary screen, mouse reporting off with legacy encoding, bracketed paste
  off, a visible cursor and a shell that takes input.
- The sandbox's daemons run with `SHELL=/bin/sh` on Unix, so the Shell
  profile reads no startup file and asks nothing (zsh's new-user prompt);
  they have no fixture agent profile, which no Phase 02 test uses.
- `scry tui` runs as `/bin/sh -c '"$0" tui "$@"; exec /bin/sh'` so quitting
  leaves a shell, as the spec's quit check needs.

## Phase 03 - Split `App`

Goal: `App` coordinates and each concern owns its state, with Phase 02's tests as the safety net.

### Tasks
- [x] Connection updates, key dispatch and overlays, mouse, and focus and
      layout in their own modules with their own state.
- [x] No `pub` field on `App`; `tui/app.rs` at most 700 lines without tests.
- [x] `NO_COLOR` passed into `App::new`.

### Acceptance criteria
- Every existing test passes unchanged; walkthrough snapshots are unchanged.

### Out of scope
- Splitting other modules.

### Evidence

Modules added under `app/crates/scry/src/tui/app/`, each an `impl App`
part with the state only it changes in a private struct that `App` holds
in a private field:

- `connection.rs`: `apply` and the terminal, created and connection-lost
  updates; `reconcile`, `fit`, `resized`. Owns `Syncing`
  (`reported_focus`, `fit_pending`); keys and mouse ask for a fit through
  `fit_after_draw`.
- `keys.rs`: `Overlay`, `Pick`, `Creation`; `key` and its dispatch, the
  menu, overlay, navigator, attention and terminal keys, history keys,
  `paste`, `send_input`, `invoke`. Owns no state: the overlay, the menu
  and the recent commands are opened or read by `actions`, `screen`,
  `editing`, `docview`, `newfile`, `scripted` and the mouse, so they stay
  on `App`.
- `mouse.rs`: `Hit`, `Drag`, `Drop`; `mouse`, clicks, right clicks, drags,
  the wheel, `hit_at`, `drop_at`, `tab_target`. Owns `Pointing` (`click`,
  `drag`, `drop`, `pointer`); `screen` and `docview` read them through
  `dragging`, `dropping` and `pointer`.
- `focus.rs`: focus movement, routing and opening, moving, splitting and
  closing tabs, layouts, boundaries, `configure`/`state`, shown terminals
  and panes. Owns `Focusing` (`previous`, `auto`, `area`); `actions` and
  `screen` use `previous`, `panels_area` and `arrange_in`.

`app.rs` keeps `App`, `Point`, `Effect`, `new`, `nav_item`, `plain` and
small coordinating methods, and re-exports the moved types, so their paths
are unchanged. Its fields are `pub(super)` (read across `tui`) or private;
none is `pub`. `integration-tests/tests/tui.rs` reads through new `pub`
accessors: `workspaces`, `nav_mut`, `panels`, `focus`, `overlay`,
`notice`, `terms`, `docs`, `set_documents`, `set_now`.

`App::new` takes `color` after `glyph_check`; `tui::run` reads `NO_COLOR`
and passes it. No environment variable is read under `tui/app`.

Line counts (`wc -l`, minus the two `#[cfg(test)] mod tests;` lines; the
tests are in `app/tests.rs`): `app.rs` 2058 before, 323 after;
`connection.rs` 284, `focus.rs` 603, `keys.rs` 621, `mouse.rs` 422.

Tests changed (names and assertions unchanged):

- `App::new` gains the `color` argument at its 13 test call sites: `false`
  where the test then set `color = false` (that line removed), `true`
  elsewhere, the value an unset `NO_COLOR` gave.
- `app/tests.rs` imports `Target`, `Row` and `Resource`, which it took
  from `app.rs`'s imports through `use super::*`.
- `integration-tests/tests/tui.rs`: field reads became the accessors
  above (`app.workspaces[0]` to `app.workspaces()[0]`, `app.nav.select`
  to `app.nav_mut().select`, `app.now = t` to `app.set_now(t)`, and so on).

Snapshots: `scry tui --snapshot` for 14 screens (the walkthrough's three,
menus, palette, F1, navigation, opening a file, Tab, narrow sizes) against
a scratch sandbox from `tui-sandbox.sh --dir`, with the binary built before
and after: identical.

Checks (Linux host): `cargo fmt --all -- --check` pass; `cargo clippy
--workspace --all-targets -- -D warnings` pass; `cargo test --workspace`
pass (562, as before); both wasm32 builds pass; Windows clippy and build
pass; `cargo audit` pass (8 allowed warnings); `cargo deny check licenses`
pass. `--test tui` ran three times: 15 passed each time.

Pending CI (not run here; nothing pushed): the macOS and Windows runners.

Deviations: none from the plan. "No field is `pub`" is read as no field
with bare `pub`; the sibling modules that draw and act (`screen`,
`actions`, `docview` and others) still reach the shared fields through
`pub(super)`, since splitting them is out of scope.

## Phase 04 - Review captures

Goal: capture scripts render to one HTML review page.

### Tasks
- [x] Capture-script format and parser; HTML rendering of screen rows.
- [x] `tests/captures.rs`: each script a test; `SCRYNE_CAPTURES` writes the
      captures and `index.html`.
- [x] The capture scripts the spec lists.

### Acceptance criteria
- Captures pass on all three runners; the page opens offline in a browser.

### Evidence

The review page, from `app/`:

```
SCRYNE_CAPTURES="$PWD/target/captures" cargo test -p scryne-integration-tests --test captures
```

then open `app/target/captures/index.html`. A relative `SCRYNE_CAPTURES` is
taken from `app/integration-tests/`, where `cargo test` runs the tests.

Modules added (`app/integration-tests/src/`):

- `capture.rs`: `Script`, `Step`, `Target`, `parse` (errors name the
  script and line), `names` (the `*.capture` files, by name), `load`,
  `run` (a new `Sandbox`, `scry tui` started at the first `size` or
  120×32, each step on the `Tty`; a capture waits until the screen has
  not changed for 0.3 s, at most 5 s), `output` (`SCRYNE_CAPTURES`),
  `write` (each capture as `<script>.<capture>.html`, then `index.html`
  again from every script's captures in order, those the directory has;
  tests write in turn behind a mutex), `check` (one script's test).
- `html.rs`: `escape`; `fragment`, a shot's rows at the cell grid: every
  span an inline block `N` `ch` wide and one row tall, narrow ASCII cells
  of one look sharing a span and any other cell (wide, non-ASCII, under
  the cursor) alone, so glyphs a font draws at another width keep to the
  grid; colours from the palette, the run or the defaults; bold, italic,
  underline (double too), strike, reverse, dim (halfway to the
  background) and hidden; a visible cursor outlined. The fragment carries
  its own `<style>`. `page`: the list of captures, then each under
  `script › capture`, with nothing loaded from outside the page.
- `shot.rs`: `texts(run)`, each of a run's cells' text, which `cells` and
  the renderer share; the unit tests' shot builder became
  `#[cfg(test)] sample` for both modules' tests.

Scripts added (`app/integration-tests/captures/`; `README.md` there is the
format's one description): `01-first-screen`; `02-palette` (`palette`,
`filtered`); `03-ctrl-k-menu` (`menu`, `views-and-layout`);
`04-context-menu`; `05-about`; `06-document` (`preview`, `source`,
`diff` of `atlas/README.md`); `07-terminal-panel`; `08-hover` (the
pointer over a document's Diff control); `09-tab-drag` (`dragging`, with
the button held over Agents, and `dropped`). 14 captures.

Tests added (17): unit, red first: `html` (escaping; rows covering the
grid with wide and non-ASCII cells alone; palette, run and attribute
styles; the cursor cell; the page's order, names, missing captures and no
outside reference) and `capture` (a script's steps; 22 mistakes refused,
naming the line). `tests/captures.rs`: one test per script (9), made by a
`scripts!` list, and `every_script_in_captures_is_a_test`.

Sample page: generated into a scratch directory and checked: 14 captures
in order; every row of every fragment sums to the terminal's 120 columns;
no `src=`, `<script>`, `<link>`, `<img>`, `url(` or `@import`, and the only
`href`s are the page's own anchors (`https://` appears only as screen
text, in About and the README's Source). Headless Chrome screenshots of
the index, the palette and the hover capture showed the grid, colours,
reverse, underline and the cursor as the TUI draws them.

Flakiness: `--test captures` ran 8 times in a row (7 writing pages) and
once as two concurrent runs: 10 passed each time, about 7 s. No test
process or temporary directory was left behind.

Checks (Linux host): `cargo fmt --all -- --check` pass; `cargo clippy
--workspace --all-targets -- -D warnings` pass; `cargo test --workspace`
pass (579, was 562); both wasm32 builds pass; Windows clippy and build
pass; `cargo audit` pass (8 allowed warnings); `cargo deny check licenses`
pass. No new dependency; `Cargo.lock` unchanged.

Pending CI (not run here; nothing pushed): the captures on the macOS and
Windows runners. `07-terminal-panel` types `echo scryne`, which `cmd.exe`
and `/bin/sh` both take; its prompt differs by OS, which no step waits for.

Deviations:

- The format adds `type "TEXT"` (text typed in one write) and `drop`
  (releasing a held drag) to the spec's step list: the palette's filter
  and the shell need typed text, and a drag in progress is captured
  between `drag` and `drop`.
- Each script runs against its own sandbox, so the document scripts
  (`06`, `08`, `09`) each open `README.md` again rather than share steps.
- A fragment file is kept until a later run overwrites it, so the index
  shows what the directory has; a capture never written there shows as
  missing.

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
