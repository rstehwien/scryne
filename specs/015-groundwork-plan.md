# Plan 015-groundwork

Spec: [015-groundwork-spec.md](015-groundwork-spec.md).
Status: Phases 01–08 and 10 complete. CI is green on all three verify jobs and all three bundle jobs (run 47998270951, after Phase 10); each phase's CI lines below record the fixes it took. Phase 09: the review page was looked at by the developer; the by-hand review is deferred to `TODO.md` item 5. Final review: [015-groundwork-final-review.md](015-groundwork-final-review.md).

## Run rules

Phases 01–08 and 10 run one at a time, each in a fresh subagent; Phase 09 is the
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

CI (run 47879165343, verify jobs green; run 47949303437 green on all six jobs):

- macOS and Windows runners: pass.
- `ctrl_c_stops_a_program_in_a_session_of_a_started_daemon` and
  `a_piped_start_closes_its_output_when_it_exits` (Windows): passed as written.
- `tui-sandbox.ps1`: failed on Windows until it left the state and client
  directories to scryned and scry, and `scryned serve --detached` made a
  missing state directory with `private_dir`, not `create_dir_all`, which
  under the runner's elevated token made it the Administrators' and the
  daemon refused it (product fix; regression test
  `lifecycle::a_detached_serve_makes_its_missing_state_directory_and_answers`; 692563e).
- The sandbox's Git remote was a `\\?\` path, which Git read as a UNC host;
  it drops the prefix, as roots did (3de460c).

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

CI (run 47879165343, verify jobs green; run 47949303437 green on all six jobs):

- ConPTY passes the TUI's SGR mouse reports, alternate screen, mouse modes
  and bracketed paste through; the first-screen, mouse and quit tests pass.
- Pasting: the harness sent a pasted line break as LF, which ConPTY never
  makes Enter; it now sends CR, as xterm, VTE and Windows Terminal do, and
  Source took a lone CR as no line break (product fix; regression test
  `editing::tests::a_pasted_cr_lf_or_cr_lf_breaks_a_line_in_source`; 692563e).
  The test expects the file's own line breaks: a Windows checkout's fixture
  has CR LF (edff8be).
- Ctrl+Shift+P and Ctrl+Shift+Z: ConPTY reads no kitty CSI u; on Windows the
  tests send win32-input-mode key records, and Esc as one after them, since
  ConPTY then holds a lone ESC byte (692563e, edff8be).
- Waits return a whole frame: ConPTY passes one on in pieces, and the Ctrl+K
  menu test read half a menu (edff8be).
- Windows paths: the copy dialog's path in the host's separator, the
  saves test's pending store made with `private_dir`, Find file's paths
  in the host's separator (3de460c, 692563e).
- Find file typed `ideas`, which macOS's and Windows's long temporary root
  paths also fuzzy-match, and the picker keeps a selection as results
  arrive; it types `ideas.md` and waits for the match selected (692563e).
- macOS's `/bin/sh` prompts `sh-3.2$`; the focused-terminal test waits for
  any prompt before the command (692563e).
- Ubuntu: the Preview task test scrolled while pictures still rendered, and
  a late picture moved the task; it scrolls a notch at a time once nothing
  renders (3de460c).
- The stale-workspace test reads the retry countdown across wrapped rows:
  Windows's refusal reason is long (692563e). The copy-dialog test waits for
  both workspaces' projects before it clicks, so no row moves (edff8be).
- The Windows launch, `cmd.exe /d /k <scry> tui`, still assumes no space in
  the `scry` path.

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

CI (run 47879165343, verify jobs green; run 47949303437 green on all six jobs): the macOS and Windows runners pass; no fix was needed.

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

CI (run 47879165343, verify jobs green; run 47949303437 green on all six jobs):

- The captures pass on macOS and Windows. On Windows all thirteen failed at
  first, at the sandbox's `git push` to a `\\?\` remote (3de460c).
- `07-terminal-panel`'s `echo scryne` runs in `cmd.exe` and `/bin/sh` as
  expected.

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
- [x] A table of every check in `smoke.sh`, `smoke.ps1`, `macos-rows.sh` and
      `windows-rows.ps1`: the test that covers it, or why it needs a person or
      a particular host.
- [x] Write the tests the table lacks, in `cli`, `routes` or `lifecycle`.

### Acceptance criteria
- The table is complete and in Evidence; the new tests pass on all three runners.

### Out of scope
- Changing or removing the scripts.

### Evidence

The table: every check the four scripts make, by script and section (row
IDs as `docs/platform-testing.md` gives them). **New** is a test this phase
added (or, marked +, an assertion added to an existing test); **Existing**
was there before; **Person/host** goes to Phase 06's rows scripts, with why.
`cli::`, `lifecycle::` and `routes::` are files in
`app/integration-tests/tests/`. Short names: *shell* is
`cli::a_shell_attached_through_pipes_runs_what_is_typed_and_keeps_running_while_away`;
*links* is `cli::saves_through_links_case_aliases_and_places_this_user_cannot_write`;
*start* is `lifecycle::scryned_start_starts_a_daemon_once_and_a_second_start_finds_it_running`;
*killed attach* is `lifecycle::a_killed_attach_leaves_its_session_running_and_control_free_within_five_seconds`;
*crash* is `lifecycle::a_command_after_a_crash_starts_a_daemon_over_the_stale_descriptor`;
*stop/retire* is `lifecycle::stop_and_retire_act_only_on_what_the_user_confirmed`;
*token* is `cli::a_token_from_scryned_token_new_logs_in_and_a_revoked_token_is_listed_revoked`;
*notification* is `cli::a_notification_sent_with_nobody_attached_waits_in_the_inbox`;
*descriptor* is `cli::the_descriptor_and_its_directories_are_this_users_alone`;
*session_flow* is `routes::session_flow`, run by the local, private WSS, SSH,
Podman and Docker route tests.

| Script | Section (rows) | Check | Covered by | Test, or why a person or host |
| --- | --- | --- | --- | --- |
| smoke.sh | 1 Start | a pipe passed to `scryned start` closes once it returns | Existing | `lifecycle::the_daemon_keeps_no_pipe_its_launcher_was_given` |
| smoke.sh | 1 Start | daemon starts (`scryned started`) | New | *start* |
| smoke.sh | 1 Start | a second start finds it running | New | *start* |
| smoke.sh | 2 Connect | login with `scryned token new` piped to `scry login` | New | *token* |
| smoke.sh | 3 Launch | root add reports `present` | Existing | `cli::roots_projects_and_inspect` |
| smoke.sh | 3 Launch | new session; `ls` shows it running and free | Existing | `cli::terminal_sessions_from_new_to_remove`; also *shell* |
| smoke.sh | 4 Type | attach shows the screen | New | *shell* (also `cli::terminal_sessions_from_new_to_remove`) |
| smoke.sh | 4 Type | typed input runs (`smoke-42`) | New | *shell* |
| smoke.sh | 4 Type | the shell runs in the chosen directory | New | *shell* (also `terminal_sessions_from_new_to_remove`'s `pwd`) |
| smoke.sh | 4 Type | Ctrl+C stops `ping` or a loop; the next command runs | New | *shell* (Unix); `lifecycle::ctrl_c_stops_a_program_in_a_session_of_a_started_daemon` (Windows) |
| smoke.sh | 4 Type | Ctrl+] detaches with exit 0 | New | *shell* |
| smoke.sh | 4 Type | still running, control released | New | *shell* |
| smoke.sh | 5 Come back | running while nobody is attached | New | *shell* |
| smoke.sh | 5 Come back | reattach shows output made while away (`back-2`) | New | *shell* |
| smoke.sh | 5a Client gone | a killed client leaves the session running, free within 5 s | New | *killed attach* (running only: `lifecycle::a_killed_client_leaves_its_session_running_and_attachable`) |
| smoke.sh | 6 Manual | colour (`ls --color`), full screen (`vim`), resize | Person/host | A real terminal's drawing. The SGR bytes are checked by *shell*, a resize on attach by `cli::attaching_on_a_terminal_resizes_the_session_to_the_window` |
| smoke.sh | 7 End | end returns once the shell is gone; `ls` shows exited; remove; `ls` no longer lists it | New | *shell* (Unix also `terminal_sessions_from_new_to_remove`) |
| smoke.sh | 7 End | inspect: running with no sessions | New | *shell* |
| smoke.sh | 8 Clean up | daemon stopped | Existing | Housekeeping; SIGTERM ends a daemon in `lifecycle::sigterm_ends_the_daemon_and_its_sessions_are_lost_at_the_next_start` |
| smoke.ps1 | -Prereqs (W01) | Windows 11, Windows PowerShell 5.1, Windows Terminal, binaries' SHA-256, Git, Microsoft Edit, Claude Code, OpenSSH Client, an SSH key; each `-SshHost`: key accepted, host key known, `scry`, `scryned` and OpenSSL there | Person/host | The owner's machines and SSH hosts being ready for the manual rows; nothing Scryne does |
| smoke.ps1 | 1 Start (W03) | daemon starts (`scryned started`) | Existing | `lifecycle::a_piped_start_closes_its_output_when_it_exits`; also *start* |
| smoke.ps1 | 2 Connect (W04) | login | New | *token* |
| smoke.ps1 | 2 Connect (W04) | the token is stored in Credential Manager | Person/host | The user's real credential store, which tests never touch (worlds use the file store) |
| smoke.ps1 | 3 Launch (W06) | root add `present`; new PowerShell session; `ls` running and free | New | *shell* (Windows); `cli::roots_projects_and_inspect` |
| smoke.ps1 | 4 Type (W07) | attach shows the PowerShell prompt; `smoke-42`; the directory; Ctrl+] exit 0; still running, control released | New | *shell* (Windows) |
| smoke.ps1 | 5 Come back (W09) | running while nobody is attached; reattach shows `back-2` | New | *shell* (Windows) |
| smoke.ps1 | 6 Manual (W02) | colour, full screen (`edit`), resize | Person/host | A real terminal's drawing |
| smoke.ps1 | 7 End (W17) | end; exited; remove; not listed; inspect running with no sessions | New | *shell* (Windows) |
| smoke.ps1 | 8 Clean up | daemon stopped | Existing | Housekeeping; `Detached` stops what a test started |
| macos-rows.sh | Host | the client and the daemon's host | Person/host | Log lines, not checks |
| macos-rows.sh | 1 (A03) | a pipe passed to `scryned start` closes | Existing | `lifecycle::the_daemon_keeps_no_pipe_its_launcher_was_given` |
| macos-rows.sh | 1 (A03) | daemon starts; a second start finds it running and returns | New | *start* |
| macos-rows.sh | 1 (A03) | login: local (`scryned token new`) | New | *token* |
| macos-rows.sh | 1 (A03) | login: `--ssh` | Existing | `routes::ssh_route_to_this_machine` |
| macos-rows.sh | 1 (A03) | login: `--podman`, with and without `--published` | Existing | `routes::podman_route_through_exec_and_the_published_port` (Linux runner) |
| macos-rows.sh | 1 (M rows) | the same through Podman on a Mac | Person/host | Podman's machine VM on macOS; CI's macOS runner has no Podman |
| macos-rows.sh | 1 (A03) | version: protocol 0.2, the same workspace | Existing | `cli::login_tokens_and_operations` |
| macos-rows.sh | 2 (A03, A07) | token issue prints an ID and a secret once; list shows it live, never its secret; revoke | Existing | `cli::login_tokens_and_operations` |
| macos-rows.sh | 2 (A03, A07) | the revoked token is listed revoked; this run's own token still works | New | *token* |
| macos-rows.sh | 3 (A05) | state 700, run 700, descriptor 600, all this user's | New | *descriptor* (on another host: Person/host, routes to another machine) |
| macos-rows.sh | 3 (A05) | a group- or world-readable descriptor is refused and starts nothing | Existing | `cli::untrusted_descriptors_fail_before_any_secret_is_sent` |
| macos-rows.sh | 3 (A05) | another workspace: refused, nothing sent; another key: refused at TLS; restored works | Existing | `cli::untrusted_descriptors_fail_before_any_secret_is_sent` |
| macos-rows.sh | 4 (A03) | root add `present` | Existing | `cli::roots_projects_and_inspect` |
| macos-rows.sh | 4 (A03) | new session; `ls` running and free | New | *shell* |
| macos-rows.sh | 5 (A03, A19) | attach shows the screen; `rows-42`; the directory | New | *shell* |
| macos-rows.sh | 5 (A19) | colour reaches the screen as SGR red | New | *shell* |
| macos-rows.sh | 5 (A19) | Unicode output: accented letter, check mark, CJK | New | *shell* |
| macos-rows.sh | 5 (A19) | Unicode input reaches the shell intact | New | *shell* (typed to `head`; see Deviations) |
| macos-rows.sh | 5 (A19) | Up arrow recalls the last command, which runs again | New | *shell* (bash) |
| macos-rows.sh | 5 (A03) | `ping` or a loop runs; Ctrl+C stops it and the shell takes the next command | New | *shell* |
| macos-rows.sh | 5 (A03) | Ctrl+] exit 0; running while nobody is attached; reattach shows output made while away | New | *shell* |
| macos-rows.sh | 6 (A21) | a killed client leaves the session running, free within 5 s | New | *killed attach* |
| macos-rows.sh | 6 (A10) | the attach ends with exit 1 when its route helper is killed; the session keeps running | Existing | *session_flow* (`kill_helper` on SSH, Podman, Docker; a cut forwarder on local and WSS) |
| macos-rows.sh | 6 (A10) | a new attach through a new helper works | New + | *session_flow* |
| macos-rows.sh | 7 (A20, A22) | an OSC 9 notification with nobody attached is in the inbox, unread, with its text | New | *notification* |
| macos-rows.sh | 7 (A20) | read marks it read; a revision no longer current is refused | New | *notification* (also `cli::attention_inbox_read_dismiss_clear_and_report`) |
| macos-rows.sh | 7 (A20) | report done marks it done and unread; dismiss sets it idle; the inbox no longer lists it | Existing | `cli::attention_inbox_read_dismiss_clear_and_report` |
| macos-rows.sh | 7 | Ctrl+C ends the notifier | New | Clean-up of the step; Ctrl+C reaching a program is *shell* |
| macos-rows.sh | 8 (A23) | stat: 10 bytes, CRLF, the exact SHA-256 matches; ls-files lists it; cat and get give the exact bytes | Existing | `cli::files_stat_list_read_put_watch_and_edit` |
| macos-rows.sh | 8 (A25) | watch reports a change by another program | Existing | `cli::files_stat_list_read_put_watch_and_edit` |
| macos-rows.sh | 8 (A24, A26) | a save over a replaced revision conflicts (`it is now at`) and leaves the other writer's bytes; a save over the current revision is written; create over an existing file refused; create of an absent file | Existing | `cli::files_stat_list_read_put_watch_and_edit` |
| macos-rows.sh | 8 (A26) | edit saves at the revision it read; a change made while the editor is open: refused, copy kept, the other program's line stays | Existing | `cli::files_stat_list_read_put_watch_and_edit` |
| macos-rows.sh | 8 | an edit open longer than the daemon's 30 s ping deadline saves | Existing | `cli::an_edit_saves_over_a_new_connection_once_the_editor_quits` (a cut connection stands in for the deadline) |
| macos-rows.sh | 8 (A35) | a save through a link inside the root writes its target and keeps the link | New | *links* (Unix) |
| macos-rows.sh | 8 (A35) | a save through a link out of every root is refused; the outside file is untouched | New | *links* (Unix) |
| macos-rows.sh | 8 (A35) | create never follows a dangling link and makes nothing at its target | New | *links* (Unix) |
| macos-rows.sh | 8 (case aliases) | ignoring case: an alias locates the volume's spelling at the same revision; a save through it is written, to the one file, keeping its spelling; create through an alias refused | New | *links* (macOS and Windows runners) |
| macos-rows.sh | 8 (case aliases) | case-sensitive: another spelling is another, absent file | New | *links* (Linux runner) |
| macos-rows.sh | 8 (A30) | a save into a directory without write permission fails and leaves nothing | New | *links* (skipped, printed, when the user writes anywhere, as root does) |
| macos-rows.sh | 9 (A46) | git discover, repos, status, log, diff; name and text search | Existing | `cli::git_repos_status_diff_log_worktrees_and_search` |
| macos-rows.sh | 10 Manual (A19) | colour, `vim`, `less`, an agent CLI, resize in `vim`, Unicode drawn | Person/host | Full-screen programs and an agent in a real terminal |
| macos-rows.sh | 11 Manual (A10) | after sleep and wake: the attach shows output or ends within 25 s; the session survives; a new attach shows it; typing works | Person/host | Sleeping the machine |
| macos-rows.sh | 12 (A03, A20) | end; `ls` exited; remove; not listed | New | *shell* (also `cli::terminal_sessions_from_new_to_remove`) |
| macos-rows.sh | 13 (A21) | the killed daemon leaves its descriptor | Existing | `lifecycle::a_killed_daemon_leaves_a_stale_descriptor_and_the_next_start_recovers`; *crash* |
| macos-rows.sh | 13 (A21) | the next command starts a daemon over the stale descriptor; the session is lost; one daemon runs; resume starts a new session from the lost one | New | *crash* ("one daemon": one incarnation in the descriptor) |
| macos-rows.sh | 13 (A21) | stop at a revision not observed is refused | Existing | `lifecycle::daemon_stop_needs_the_current_revision_and_its_outcome_survives_the_exit`; *stop/retire* |
| macos-rows.sh | 13 (A21) | stop without confirming the running session is refused, and the session still runs | New | *stop/retire* |
| macos-rows.sh | 13 (A21) | stop with the session confirmed; the daemon exits and removes its descriptor | Existing | `lifecycle::daemon_stop_needs_the_current_revision_and_its_outcome_survives_the_exit`; *stop/retire* |
| macos-rows.sh | 13 (A21) | the next command starts a new daemon | Existing | `cli::launcher::login_starts_a_missing_daemon` (Linux); *crash* |
| macos-rows.sh | 13 (A21) | retire; a retiring daemon refuses new sessions, keeps the running one and runs while it does; end works; it exits once nothing runs | Existing | `lifecycle::a_retiring_daemon_keeps_the_lock_until_its_sessions_end` (Unix); *stop/retire* (all) |
| macos-rows.sh | Clean up | on a remote route, this run's token is revoked, as the daemon's host lists it | Existing | `cli::login_tokens_and_operations` (revoking the token in use); `scryned token list` in *token* |
| windows-rows.ps1 | -Restart (W18) | before: daemon starts, a session runs `ping -t`; after: nothing started a daemon by itself; after a restart the daemon is gone and the session lost; after a sign-out lost or running; resume | Person/host | Signing out and restarting Windows |
| windows-rows.ps1 | 1 (W03) | `scryned start` prints `scryned started`; one daemon runs | New | *start*; `lifecycle::a_piped_start_closes_its_output_when_it_exits` |
| windows-rows.ps1 | 1 (W04) | login, local | New | *token* |
| windows-rows.ps1 | 1 (W19) | login `--ssh` from Windows to another machine | Person/host | A route to another machine (the Windows runner has no `sshd`); the client code is `routes::ssh_route_to_this_machine`'s |
| windows-rows.ps1 | 1 (W04) | the token is in Credential Manager | Person/host | The user's real credential store |
| windows-rows.ps1 | 1 (W04) | version: protocol 0.2, the same workspace | Existing | `cli::login_tokens_and_operations` |
| windows-rows.ps1 | 2 (A03, A07) | issue, list live and never the secret, revoke | Existing | `cli::login_tokens_and_operations` |
| windows-rows.ps1 | 2 (A07) | listed revoked; own token still works | New | *token* |
| windows-rows.ps1 | 3 (W05, A05) | the descriptor's ACL is only this user, (F), not inherited | New | *descriptor* (Windows) |
| windows-rows.ps1 | 3 (W05) | a descriptor Everyone can read is refused and starts no daemon; with the grant removed it works | New | *descriptor* (Windows) |
| windows-rows.ps1 | 3 (A05) | another workspace, another key, restored | Existing | `cli::untrusted_descriptors_fail_before_any_secret_is_sent` |
| windows-rows.ps1 | 4 (W19) | a relative root is refused with exit 2 on a remote route | New + | `routes::private_wss_trusts_a_local_ca_or_a_provisioned_pin` |
| windows-rows.ps1 | 4 (W06) | root add `present`, without `\\?\` | Existing | `cli::roots_projects_and_inspect` |
| windows-rows.ps1 | 4 (W06) | new session; `ls` running and free | New | *shell* (Windows) |
| windows-rows.ps1 | 5 (W07, A19) | prompt; `rows-42`; the directory; colour as SGR red; Unicode output; Unicode input; Up arrow | New | *shell* (Windows) |
| windows-rows.ps1 | 5 (W19) | `uname -s` names the host system | Person/host | A route to another machine |
| windows-rows.ps1 | 5 (W07) | `ping -t` runs; Ctrl+C stops it and the shell takes the next command | Existing | `lifecycle::ctrl_c_stops_a_program_in_a_session_of_a_started_daemon` (ping ends; see Deviations) |
| windows-rows.ps1 | 5 (W07) | Ctrl+] exit 0; still running, control released | New | *shell* (Windows) |
| windows-rows.ps1 | 6 (W09) | running while nobody is attached; reattach shows `back-2` | New | *shell* (Windows) |
| windows-rows.ps1 | 7 (W08) | `cmd.exe` prompts in the chosen directory; runs typed commands; no UNC path error; ends | New | `cli::cmd_exe_prompts_in_its_directory_and_runs_typed_commands` |
| windows-rows.ps1 | 8 (W16) | `scry.exe` ended as Task Manager would: the session runs, free within 5 s; a new attach works | New | *killed attach* |
| windows-rows.ps1 | 8 (W19) | the route helper `ssh.exe` ended: the attach exits 1, the session runs | Person/host | A route to another machine from Windows; Unix routes in *session_flow* |
| windows-rows.ps1 | 9 (W14, A20, A22) | OSC 9 with nobody attached: unread, with its text; read; a stale revision refused; `clear` sets it idle; the inbox no longer lists it | New | *notification* |
| windows-rows.ps1 | 9 | Ctrl+C ends the notifier | Existing | Clean-up of the step; `lifecycle::ctrl_c_stops_a_program_in_a_session_of_a_started_daemon` |
| windows-rows.ps1 | 10 (W11, A23–A26) | stat, ls-files, cat and get exact bytes, watch, conflicts, the other writer's bytes, current revision written, the same save again refused, create refused and created, edit | Existing | `cli::files_stat_list_read_put_watch_and_edit` (runs on Windows) |
| windows-rows.ps1 | 10 (W12, A24) | NTFS case aliases: locate, save through an alias, one file keeping its spelling, create refused | New | *links* (Windows runner) |
| windows-rows.ps1 | 10 (W19) | on a case-sensitive host: another spelling is created, ls-files lists both | New | *links* (Linux runner) |
| windows-rows.ps1 | 10 (A35) | a junction inside the root: the save writes its target and keeps the junction | New | *links* (Windows) |
| windows-rows.ps1 | 10 (A35) | a junction out of every root: save refused, outside untouched; create through it refused | New | *links* (Windows) |
| windows-rows.ps1 | 10 (A30) | a directory this user may not write: save fails, leaves nothing | New | *links* (Windows) |
| windows-rows.ps1 | 10 (A30) | a file held open without sharing: save fails, bytes kept | New | *links* (Windows) |
| windows-rows.ps1 | 11 (W15, A46) | git discover, repos, status, log, diff; name and text search | Existing | `cli::git_repos_status_diff_log_worktrees_and_search` |
| windows-rows.ps1 | 12 Manual (W07, W10, W19) | colour, `edit` (or `vim`, `less`), resize | Person/host | Full-screen programs in a real terminal |
| windows-rows.ps1 | 12a Manual (W13) | the agent CLI: inbox lists the session while it waits; whole window while resized; screen back on reattach; answers; quits to the prompt | Person/host | A signed-in agent CLI and a person to approve |
| windows-rows.ps1 | 12b Manual (W11) | `scry edit` in Edit left open 35 s saves | Existing | `cli::an_edit_saves_over_a_new_connection_once_the_editor_quits` (the deadline as a cut connection) |
| windows-rows.ps1 | 12b Manual (W11) | Edit drew cleanly; it printed both revisions, the texts and kept at | Person/host | Edit's drawing; what `scry edit` prints is asserted in `cli::files_stat_list_read_put_watch_and_edit` |
| windows-rows.ps1 | 12b Manual (W11) | an agent writes while Edit is open: exit 1, the file ends with its line | Existing | `cli::files_stat_list_read_put_watch_and_edit` (the race editor) |
| windows-rows.ps1 | 12c Manual (W16) | closing a Windows Terminal tab: the session runs, free within 5 s | Person/host | Windows Terminal; *killed attach* is the same for the client |
| windows-rows.ps1 | 13 (W17) | end; exited; remove; not listed | New | *shell* (Windows) |
| windows-rows.ps1 | 14 (W17, W22 A21) | crash, stale descriptor, next command, lost, one daemon, resume | New | *crash* |
| windows-rows.ps1 | 14 (W17) | stop refused at a stale revision and without confirming the session; confirmed stop; exits; descriptor removed | New | *stop/retire* |
| windows-rows.ps1 | 14 (W17) | closing the window that ran `scryned start` leaves the daemon running | Person/host | A real console window |
| windows-rows.ps1 | 14 (A21) | retire; refuses new sessions; keeps the running one; runs while it does; end works; exits | New | *stop/retire* |
| windows-rows.ps1 | Clean up | on the SSH route, this run's token is revoked on the host | Existing | `cli::login_tokens_and_operations`; *token* |

Counts, by row (125): Existing 39, New 68 (2 of them assertions added to
existing tests), Person/host 18.

Tests added: 10 (9 run on Linux), and two additions to existing route tests.
The behaviour existed, so each was made red by inverting its assertions: each
failed, then passed when restored.

- `cli.rs`: *shell* (bash on Unix, which `SCRYNE_TEST_REQUIRE` can name;
  Windows PowerShell), `cmd_exe_prompts_in_its_directory_and_runs_typed_commands`
  (Windows), *token*, *notification*, *descriptor*, *links*.
- `lifecycle.rs`: *start*, *killed attach*, *crash*, *stop/retire*, all
  systems.
- `routes.rs` (names unchanged): *session_flow* attaches again after the
  cut, in the five tests that run it; the private WSS test refuses a
  relative root with exit 2.
- Harness: `ChildDaemon::kill`.

Inverted to see them fail: Unicode input bytes, the Up arrow's second value,
red as green (*shell*); `revoked` as `live`, `live` as `revoked` (*token*);
`unread`, the stale read (*notification*); mode 600 as 644 (*descriptor*);
the escape refused, `absent`, the unwritable directory (*links*); the second
start's text, `free`, `lost`, the unconfirmed stop (lifecycle); exit 2 and
the new attach's exit (routes).

Flakiness: `--test cli --test lifecycle --test routes` five times in a row,
then three rounds of three concurrent runs: all passed after one fix (a Ctrl+C
lost by an interactive bash loop under load, below). Nothing left running.

Checks (Linux host): `cargo fmt --all -- --check` pass; `cargo clippy
--workspace --all-targets -- -D warnings` pass; `cargo test --workspace` pass
(588, was 579; no skips: bash, `sshd`, Podman and Docker present); both
wasm32 builds pass; Windows clippy and build pass; `cargo audit` pass (8
allowed warnings); `cargo deny check licenses` pass. No new dependency.

CI (run 47879165343, verify jobs green; run 47949303437 green on all six jobs):

- *shell* in PowerShell: PSReadLine dropped a typed U+2713 coming through
  ConPTY, so the typed line is read by the console's own line input
  (`$Host.UI.ReadLine()`), as on Unix it is read by the line discipline
  (3de460c). Its assertion is unchanged.
- The `cmd.exe` test, *notification* (OSC 9 through ConPTY), *descriptor*
  with `icacls`, *links* with junctions, NTFS case, the denied directory,
  the held file and the four lifecycle tests: passed as written.
- macOS: bash 3.2 and APFS's case branch passed as written.

Deviations:

- Unicode input (Unix) is typed to `head`, read in the terminal's line
  discipline, not to bash's line editor, whose handling of 8-bit input
  depends on the host's locale.
- Ctrl+C (Unix) stops `sh -c 'while …'`: a loop in interactive bash itself
  once missed a Ctrl+C under load (bash's race between forks).
- On Windows the shell test types no Ctrl+C; the existing test of a started
  daemon covers it, as an in-process daemon's sessions may not get it.
- "One daemon runs" is one incarnation in the descriptor, not a count of
  processes.

## Phase 06 - Rows scripts and platform docs

Goal: one rows script per OS family holds only the manual and host-specific steps.

### Tasks
- [x] `platform/rows.sh` and `rows.ps1` from Phase 05's table, with the same
      row IDs and log; each first runs the suite against its binaries.
- [x] Delete the four old scripts.
- [x] Rewrite `docs/platform-testing.md` for the suite and the rows scripts.

### Acceptance criteria
- `rows.sh` passes `bash -n` and `shellcheck` and its local route runs on
  Linux; `rows.ps1` parses in CI's PowerShell.

### Risks / blockers
- No PowerShell on the Linux host; the Windows runner checks `rows.ps1`.

### Evidence

Files added (`app/integration-tests/`): `platform/rows.sh` (macOS and
Linux), `platform/rows.ps1` (Windows), `tests/platform.rs`. Deleted:
`scripts/smoke.sh`, `smoke.ps1`, `macos-rows.sh`, `windows-rows.ps1`; no
smoke or rows script remains under `scripts/`.

Both scripts keep the old log (`PASS`, `FAIL`, `SKIP`, `RESULT`, the
`Host` block with SHA-256, Ctrl+C clean-up) and run the suite first
(section 1) with `SCRYNE_TEST_BIN` set to `<bin>`: `cargo test -p
scryne-integration-tests --no-fail-fast` from a checkout, or the program
`--suite` (`-Suite`) names, run with no arguments: Phase 07's bundle
runner plugs in there. `--skip-suite` (`-SkipSuite`) logs a `SKIP`.

Phase 05's 18 person/host rows, and the spec's list, by step:

| Phase 05 row, or spec item | Now |
| --- | --- |
| smoke.sh 6, macos-rows.sh 10 (A19): colour, full screen, `vim`, `less`, agent, resize, Unicode | `rows.sh` 7 (M5, M8, L5) |
| macos-rows.sh 11 (A10): sleep and wake | `rows.sh` 8 (M6, M8, A3–A5) |
| macos-rows.sh 1 (M rows): Podman on a Mac | `rows.sh --podman [--published]` 2–6 (M9, L3–L5) |
| macos-rows.sh 3 (A05) on another host | `rows.sh` 3, SSH and Podman |
| Routes to another machine: login, a session naming the host's `uname -s`, helper loss (A10), the host volume's case (A24, M13) | `rows.sh` 2, 4, 5, 6 (M7, M13 with `--dir`) |
| macos-rows.sh Host; smoke.ps1, windows-rows.ps1 Host | Both scripts' `Host` blocks |
| Reboot, sign-out, service managers (M10–M12, U1–U3; by hand before) | `rows.sh --restart start\|check [--launchd]` |
| smoke.ps1 -Prereqs (W01) | `rows.ps1 -Prereqs` |
| smoke.ps1 2, windows-rows.ps1 1 (W04): Credential Manager | `rows.ps1` 2 |
| windows-rows.ps1 1, 5, 8 (W19): `--ssh` login, `uname -s`, `ssh.exe` ended | `rows.ps1 -SshHost` 2, 3, 4; the host's case (W19, W20) in 5 |
| smoke.ps1 6, windows-rows.ps1 12 (W02, W07, W10, W19) | `rows.ps1` 6 |
| windows-rows.ps1 12a (W13), 12b (W11, Edit's drawing), 12c (W16) | `rows.ps1` 6a, 6b, 6c |
| windows-rows.ps1 14 (W17): the window that ran `scryned start` closed | `rows.ps1` 8 |
| windows-rows.ps1 -Restart (W18) | `rows.ps1 -Restart` |

Each script also does the setup those steps need (start or login, root,
session, end and remove), logged as checks.

References fixed: `docs/platform-testing.md` (rewritten: the suite and its
files, `SCRYNE_TEST_BIN`, `SCRYNE_TEST_REQUIRE`, the review-captures
command, routes, both rows scripts with section tables, and M1–M13, A1–A5,
L1–L7, U1–U3 and W01–W22 by the new scripts; the Phase 14 results kept as
recorded, with a note on the old script names, and the open A2 row
relabelled); `TODO.md`; `docs/handoff.md`; the open 013 plan's Status line
and environment table (`windows-rows.ps1` to `rows.ps1`). Closed specs
(012, 014, 013's Evidence blocks) and 015's own spec, questions and
Phase 05 table are history and unchanged. Nothing in CI, `README.md` or
`AGENTS.md` named the scripts.

Script checks (Linux host):

- `bash -n` and `shellcheck` 0.11.0 on `rows.sh`: pass, here and as
  `platform::rows_sh_parses_and_passes_shellcheck`, which a script
  ending in an open `if`, and one `shellcheck` warns about, each failed.
- Every run used copies of the built `scry` and `scryned` in a scratch
  directory and `ROWS_SCRATCH` there, so the owner's daemons and
  `app/target/tui-sandbox` were untouched (`pgrep` before and after); each
  left nothing running and no directory behind.
- Local route with the suite: `RESULT PASSED (14 checks, 0 skipped)`; the
  suite passed against the copies (79 tests, before
  `tests/platform.rs`).
- Local `--dir` (section 6): `PASSED (14 checks, 1 skipped)`,
  `case-sensitive`.
- `--podman` against `scripts/scryned-container.sh` in an `ubuntu:26.04`
  container: `PASSED (20 checks, 1 skipped)`: modes `root 700/700/600`,
  `uname -s`, the killed `podman` helper (exit 1, a new attach works),
  `case-sensitive`, the token revoked on the host. Container and volume
  removed.
- `--restart start`, then `check` in the same boot (the sign-out path):
  `PASSED (4 checks)` and `PASSED (2 checks)`; a second `start` refused
  while one is saved.
- `--suite` with a runner exiting 3: it saw `SCRYNE_TEST_BIN`, and the
  suite check failed.
- `rows.ps1`: no PowerShell here, so not parsed (a bracket and quote
  balance check passed). `platform::rows_ps1_parses_in_powershell` parses
  it with Windows PowerShell's parser on the Windows runner and with `pwsh`
  where a runner has it; here it printed that no `pwsh` is present.

Checks (Linux host): `cargo fmt --all -- --check` pass (after formatting
`tests/platform.rs`); `cargo clippy --workspace --all-targets -- -D
warnings` pass; `cargo test --workspace` pass (590, was 588); both wasm32
builds pass; Windows clippy and build pass; `cargo audit` pass (8 allowed
warnings); `cargo deny check licenses` pass. No new dependency.

CI (run 47879165343, verify jobs green; run 47949303437 green on all six jobs): `rows.ps1` and `run-suite.ps1` parse on the Windows
runner. Pending a person, unchanged: every `--manual`/`-Manual` step, the
SSH routes, `--restart` across a real sign-out or reboot, `--launchd`
(never run), and all of `rows.ps1`.

Deviations:

- `tests/platform.rs` (2 tests) was added so CI checks the acceptance
  criterion that `rows.ps1` parses, as `AGENTS.md` asks.
- `rows.sh --restart [--launchd]` turns the by-hand reboot, sign-out,
  launchd and systemd steps (M10–M12, U1–U3) into script steps, since the
  spec puts them in the rows scripts; U2's scope check runs when linger is
  on.
- Over SSH and Podman the scripts no longer repeat typing details,
  attention, files, Git or crash and retire: Phase 05 mapped those to
  tests. A remote route keeps what is the host's own: modes, `uname`,
  helper loss, the volume's case.
- `rows.sh`'s local route logs in through the platform's store and, on
  macOS, checks the Keychain entry (as `smoke.sh` did); routes keep the
  file store. `ROWS_SCRATCH` (default `$HOME`) places the scratch
  directories.
- `rows.ps1` drops the relative-root refusal over SSH (Phase 05: a routes
  test) and moves "closing the window that ran `scryned start`" after
  end and remove, stopping the daemon first.
- The "By hand" section is left to Phase 08.

## Phase 07 - Node conformance, CI and the bundle

Goal: CI runs everything with nothing skipped, and a machine without Rust runs the suite.

### Tasks
- [x] `tests/conformance.rs`: the A04 comparison and the WebAssembly host,
      with `rcgen` for the CA; delete `app/scripts/node-clients.py`.
- [x] CI: install the spec's programs per runner; set `SCRYNE_TEST_REQUIRE`.
- [x] Per-OS bundle: test executables, fixtures and a runner script, uploaded
      beside the binaries; a CI job runs it with no `cargo` on `PATH`.

### Acceptance criteria
- CI is green on all three runners with every required program present.

### Risks / blockers
- Podman or `sshd` behaving differently on CI's Ubuntu; fix the harness, not
  by dropping the requirement.

### Evidence

Tests added (`app/integration-tests/`):

- `tests/conformance.rs` (3): what `app/scripts/node-clients.py` did, now
  deleted. Each test starts `scryned serve` (the built program) with a
  private WSS listener whose certificate (`localhost`, `127.0.0.1`,
  `serverAuth`) a throwaway `rcgen` CA issued, logs `scry` in over that
  route as profile `nodes`, and gives Node a token from `scryned token new`
  and the CA through `NODE_EXTRA_CA_CERTS`. Node is `node` on `PATH`, 24 or
  newer; otherwise `skip(..., "node", ...)`.
  - `a04::a04_the_typescript_light_client_observes_what_scry_does` (Unix):
    `node/light-client/a04.ts` runs its scenario; `scry` runs the same steps
    (version, root list, `new` of the fixture, attach through pipes and the
    last drawn screen, stat, cat, put, a stale put, a missing file,
    reattach, end); the 19 comparisons of the script must all be `same`,
    and no TypeScript step may record `failed`. The report, with the
    TypeScript-only observations, is printed.
  - `the_webassembly_core_connects_synchronizes_attaches_types_and_resolves_a_conflict`
    (all systems): `node/wasm-host.mjs` against a session showing `ready`
    (`/bin/sh -c 'echo ready; exec cat'`; on Windows a Windows PowerShell
    `[Console]::ReadLine()` loop); every `ok` step must print and the file
    must hold the core's text.
  - `a04::scry_screens_parse_into_rows_runs_and_the_cursor`: the port of the
    script's screen and SGR parsing.
  - Red: the rows comparison and the saved text, each inverted, failed
    (`DIFFERS screen …: rows`, the file assertion), then passed restored.
    `PATH` without `node` skipped both and printed why; with
    `SCRYNE_TEST_REQUIRE=node` both failed naming the variable.
- `tests/platform.rs` (+2): `the_bundle_scripts_parse_and_pass_shellcheck`
  (Unix) and `the_bundle_runner_parses_in_powershell`; the existing two now
  skip through `require::skip` with the names `shellcheck` and `pwsh`
  (they printed and passed before).
- Harness unit tests (+2): the core's `.wasm` from `cargo build`'s messages;
  `SCRYNE_TEST_ROOT` and the checkout fallback.

Harness changes:

- `programs.rs`: `SCRYNE_TEST_ROOT` names a directory laid out like the
  repository (made absolute); `repo_root()`, the new `crate_dir()`, and
  through them `fixtures()`, `capture::directory()`, the platform scripts,
  the Node clients and `scripts/scryned-container.sh` read from it, with the
  compile-time checkout as the fallback. `wasm()`: `scryne_client.wasm` in
  `SCRYNE_TEST_BIN` when it holds one, else built once with the tests'
  `cargo` and profile (`cargo_build` now shared with the programs' build).
- `routes.rs`: the Podman and Docker routes are `cfg(target_os = "linux")`
  (the container runs this build's binaries; on macOS and Windows they
  always skipped).

CI (`.github/workflows/ci.yml`), job `verify`, per runner:

| Runner | Installs | `SCRYNE_TEST_REQUIRE` |
| --- | --- | --- |
| Ubuntu | `actions/setup-node@v7` Node 24; `apt-get install openssh-server podman shellcheck` (Podman, ShellCheck, Docker, `pwsh` are on the image; the step prints Docker's and PowerShell's versions) | `node sshd podman docker bash shellcheck pwsh` |
| macOS | Node 24; `brew install shellcheck`; `brew install --cask powershell` if `pwsh` is missing | `node sshd bash shellcheck pwsh` |
| Windows | Node 24 | `node` |

The skip names in the harness and tests: `bash` (cli, Unix), `sshd` (routes,
Unix), `podman`, `docker` (routes, now Linux only), `node` (conformance),
`shellcheck` (platform, Unix), `pwsh` (platform, not Windows, where
Windows PowerShell is expected). Each runner names every one its tests can
reach. The only other early exit, `links`' unwritable directory for a user
who writes anywhere, is root only; no runner runs as root.

After the release build, each runner runs
`integration-tests/bundle/make.sh target/bundle/scryne-tests target/release`
(bash; Git Bash on Windows) and uploads the tarball as `scryne-tests-<os>`
beside `scryne-<os>`. Job `bundle` (needs `verify`, same matrix and
requirements, no checkout): installs the same programs, downloads the
tarball, moves `~/.cargo` and `~/.rustup` away and fails if `cargo`,
`rustc` or `rustup` is still on `PATH`, unpacks, and runs `run-suite.sh`
(or `powershell -File run-suite.ps1` on Windows).

Bundle (`app/integration-tests/bundle/`):

- `make.sh <out> [<bin>]`: `bin/` (release `scry`, `scryned`, and the
  release `scryne_client.wasm`), `tests/` (`cargo test --release --no-run
  -p scryne-integration-tests --message-format=json`, through `jq`, each
  executable by target name: `captures`, `cli`, `conformance`, `lifecycle`,
  `platform`, `routes`, `tui` and the harness's `scryne_integration_tests`),
  `repo/` (`app/integration-tests/{fixtures,captures,platform,bundle}`,
  `app/node`, `scripts/scryned-container.sh`), and `run-suite.sh` or, on
  Windows, `run-suite.ps1`. CI tars it, as an artifact's zip loses the
  executable bits.
- The runners set `SCRYNE_TEST_BIN` to `bin/` unless set (as the rows
  scripts' `--suite`/`-Suite` sets it) and `SCRYNE_TEST_ROOT` to `repo/`,
  run each executable from `repo/app/integration-tests/` with the runner's
  arguments, and exit 1 naming the failures.
- `docs/platform-testing.md`: the conformance file, the variables
  (`SCRYNE_TEST_ROOT`, `shellcheck`, `pwsh`), the per-runner table, and a
  "The test bundle" section (layout, download, run, the rows hook, making
  one).

Local runs (Linux; `node --version` v24.16.0):

- `cargo test -p scryne-integration-tests --test conformance`: 3 passed,
  all 19 A04 comparisons `same`.
- Bundle: made from `target/release` (48 MB tarball; with debug test
  executables it was 715 MB, so they are release builds), unpacked into a
  scratch directory, run with `env -i … PATH=/usr/bin:/bin:<node's dir>
  CARGO=/nonexistent/cargo SCRYNE_TEST_REQUIRE="node sshd podman docker
  bash shellcheck"` (no `cargo` or `rustc` on `PATH`; a `cargo` the harness
  tried would have failed): all 8 executables passed (88 tests) in 39 s.
- `rows.sh --suite <bundle>/run-suite.sh <bundle>/bin` (local route, the
  bundle's own copy, same `PATH`): `RESULT PASSED (14 checks, 0 skipped)`,
  the suite inside it all passed. A runner given a directory without the
  programs exited 1 with `FAILED: lifecycle`.
- The owner's daemons were the same before and after every run.
- The workflow parses as YAML; actionlint is not installed and running it
  in a container was refused here. `shellcheck` passes on `make.sh`,
  `run-suite.sh` and `rows.sh`. No PowerShell here, so `run-suite.ps1` is
  unparsed locally (`platform.rs` parses it on the Windows runner and with
  `pwsh` on Ubuntu and macOS).

Checks (Linux host): `cargo fmt --all -- --check` pass; `cargo clippy
--workspace --all-targets -- -D warnings` pass; `cargo test --workspace`
pass (597, was 590; with `SCRYNE_TEST_REQUIRE="node sshd podman docker bash
shellcheck"`); both wasm32 builds pass; Windows clippy and build pass;
`cargo audit` pass (8 allowed warnings); `cargo deny check licenses` pass.
No new dependency (`rcgen` was already the crate's dev-dependency).

References fixed: `app/README.md` (the script's row replaced by a note on
`node/` and the conformance tests), `app/node/wasm-host.mjs`'s header, and
the open 013 plan's A04 row. Phase 15's Evidence in 013 and closed specs
are history and unchanged.

CI (run 47879165343, verify jobs green; run 47949303437 green on all six jobs):

- Every runner green with these requirements; nothing skips.
- The WebAssembly test on Windows: its Node token was written in a
  directory the elevated runner made the Administrators', which
  `write_private` refuses; it goes in one made with `private_dir` (3de460c).
  Windows PowerShell's `ReadLine` echo then passed.
- `make.sh` in Git Bash, `run-suite.ps1`, macOS's A04 and `sshd`, Podman and
  `sshd` on Ubuntu: pass as written.
- The `bundle` job passes on Ubuntu and Windows with the toolchain removed
  (runs 47879165343 and 47891217094), and on macOS from run 47949303437. On
  macOS the job guards the `~/.cargo` move (the image has none) and
  uninstalls Homebrew's `rustup`, which was still on `PATH`.
- Every run after the first green one failed at the Test bundle step: the
  cache restores `target/`, with the last run's bundle, which `make.sh`
  refuses to overwrite; the step clears `target/bundle` first (2cec9bf).
- Ubuntu ran out of disk in the Windows cross-build; CI first removes the
  image's unused Android SDK, GHC and CodeQL (692563e).
- Windows: the render runner's slow-diagram test could have its 601-node
  diagram refused by the node limit before the 1 ms timeout fired; the
  diagram now stays inside the limits (4c05ad4).
- macOS: `routes.rs` imported `scryned::daemon` on every Unix while only
  Linux uses it, an unused import under `-D warnings` (3de460c).

Deviations:

- `SCRYNE_TEST_REQUIRE` names more than the spec's table, so nothing
  skips: Ubuntu adds `bash`, `shellcheck`, `pwsh`; macOS adds `sshd`
  (macOS ships it, so the SSH route already ran there), `bash`,
  `shellcheck`, `pwsh`. Ubuntu installs OpenSSH server; macOS installs
  ShellCheck and, if missing, PowerShell.
- A04 runs on macOS and Linux only: `a04.ts`, which is kept as its author
  wrote it from the protocol reference, starts `/bin/sh`. The WebAssembly
  test runs on all three.
- The daemon is `scryned serve` (the script used `scryned start`); the URL
  is `wss://127.0.0.1:<port>` with an IP name in the certificate (the
  script used `localhost`).
- The Podman and Docker route tests are compiled on Linux only.
- `tests/platform.rs` also checks the bundle scripts.
- The bundle's test executables are release builds; its `scryne_client.wasm`
  too, while `cargo test` builds the core in the tests' profile.

## Phase 08 - 014 observations

Goal: every 014 Phase 08 observation is a test, assigned to 016 or 017, or a by-hand row.

### Tasks
- [x] Classify the 39 observations; write the tests that today's behavior allows.
- [x] Add assigned ones as tasks in the 016 plan or the 017 entry of `TODO.md`.
- [x] The "By hand" section of `docs/platform-testing.md`.
- [x] Point the 016 plan's run rules at the new crate.

### Acceptance criteria
- Each observation has one destination, listed in Evidence.

### Evidence

014 Phase 08's list has 39 observations, as the plan says. **T**: a test
here, new or cited; **016**, **017**: a test task there, since that spec
changes the behavior; **H**: a [By hand](../docs/platform-testing.md#by-hand) row.
`tui::` and `platform::` are files in `app/integration-tests/tests/`;
"`scry`" names unit tests in `app/crates/scry/src/tui/`. A test named
under an H row covers the part a test can reach; the row keeps the rest.

| # | 014 observation (scenario) | Dest. | Where |
| --- | --- | --- | --- |
| 1 | P01: `tui-sandbox.sh` on macOS (1) | T | New `platform::the_tui_sandbox_script_sets_up_both_workspaces_and_passes_scry_tui_options_on` (macOS and Linux runners) |
| 2 | P01: `tui-sandbox.ps1` on Windows, trailing `scry tui` options, the PowerShell fixture agent (1, 4.1) | T | The same test on the Windows runner |
| 3 | P01: glyph sets, the first-start check, an override (2.1, 2.2) | T | New `tui::the_first_start_glyph_check_is_recorded_and_glyphs_overrides_it_for_one_run`; `scry` `glyphs.rs` |
| 4 | P01: `--stop beta` marks beta stale, never zero, alpha live; Ctrl+K p r reconnects (8) | T | New `tui::a_stopped_workspace_goes_stale_alone_and_ctrl_k_p_r_reconnects_it`; `tui::two_workspaces_connect_and_a_stopped_daemon_goes_stale_alone_then_reconnects` |
| 5 | P02: key and mouse delivery in each terminal (3.2, 3.4) | H1 | `tui::the_named_keys_reach_their_commands` (new) |
| 6 | P02: a restart restores layout, placement, closed tabs; compact collapse (3.5) | T | New `tui::a_restart_restores_the_layout_a_moved_tab_and_keeps_a_closed_tab_closed`; `tui::a_resize_redraws_at_each_size_collapsing_when_narrow` |
| 7 | P03: Show in file manager, Open in default app, per platform (4.4) | H2 | `scry` `host.rs` |
| 8 | P03: Copy reaches the clipboard locally and over SSH (4.4) | H3 | `scry` `host.rs` |
| 9 | P03: a real agent CLI in a panel, Ctrl+K Ctrl+K (4.2) | H4 | New `tui::a_focused_terminal_takes_ctrl_c_f1_and_ctrl_q_and_ctrl_k_twice_sends_one_ctrl_k` |
| 10 | P03: Ctrl+Q, Ctrl+C, F1 reach a focused terminal; Ctrl+K f q quits (4.2) | T | The same new test (Unix: it reads the bytes with `cat -v`) |
| 11 | P03: the copy dialog's text selected with the terminal's mouse in tmux, screen, the console (4.4) | H5 | New `tui::the_copy_dialog_lets_go_of_the_mouse_while_it_is_open` |
| 12 | P03: a terminal keeps its size until a deliberate resize; a second instance never resizes (4.3) | T | `tui::terminals::an_agent_started_here_is_answered_in_its_terminal_and_a_second_client_never_resizes`; `scry` `app/tests.rs` (`attaching_focus_and_automatic_collapse_never_resize_only_deliberate_resizes_do`, `fit_and_a_refused_resize_kept_until_typing_here`) |
| 13 | P03: Shift+PageUp and the wheel scroll history from the daemon; typing goes live (4.2) | T | New `tui::history_scrolls_back_to_the_first_rows_and_typing_or_esc_goes_live` |
| 14 | P04: images and diagrams in Kitty, Sixel and plain terminals; About's protocol (5.1) | H6 | Capture `05-about` |
| 15 | P04: graphics detection neither delays nor leaks, under tmux too (1, 5.1) | H7 | `tui::the_first_screen_shows_both_workspaces_and_their_projects` |
| 16 | P04: a rewritten open file refreshes without moving focus (5.3) | T | `tui::a_rewritten_file_refreshes_its_document_without_taking_focus`; `scry` `docview/tests.rs` (the "Newer version available" wait) |
| 17 | P04: fallback reasons cut at a narrow column (5.1) | H8 | New capture `13-narrow-column` |
| 18 | P05: typing feel; Ctrl+S, Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z delivery (6.1) | H9 | New `tui::undo_and_redo_keys_reach_source` |
| 19 | P05: the comment surface and Review's columns, narrow too (6.1, 6.2) | H10 | New captures `11-comment-and-review`, `13-narrow-column` |
| 20 | P05: a save's own write shows "Newer version available" briefly (6.1) | H11 | `scry` `docview/tests.rs` |
| 21 | P05: typing in a several-MiB Markdown document stays responsive (6.3) | H12 | `scry` `render.rs` |
| 22 | P06: saving while disconnected and an unknown outcome explain and resolve (6.3) | T | `tui::saves_check_the_revision_and_unknown_outcomes_resolve_after_a_daemon_restart`; `scry` `editing/tests.rs` |
| 23 | P06: every scripted dialog reads as scripted and writes nothing (7) | 016 | Phase 04 task: Trash and collision replace their scenarios, the rest stay labelled; today `scry` `scripted.rs`, `editing/tests.rs`, `mod.rs` |
| 24 | P06: Go to attention focuses the panel with nothing selected (4.1) | T | New `tui::go_to_attention_focuses_the_panel_with_nothing_selected_until_down` |
| 25 | P06: does any needed file still not open? (5.4, 6.4) | 017 | `TODO.md` 017: a file opens from the one Files tree; today `tui::unchanged_files_open_from_files_and_find_file_and_new_file_here_creates_once` |
| 26 | P06: compact summaries without a glyph legend (2.1) | H13 | Capture `01-first-screen` |
| 27 | P06: long reasons and key lists in the palette and Keyboard shortcuts (3.2) | H14 | Captures `02-palette`, new `10-keyboard-shortcuts` |
| 28 | P06: side-by-side work in each layout with Focus mode (3.1, 3.3, 5.3) | H15 | `scry` `layout.rs`, `app/tests.rs` |
| 29 | P07: a large tree stays responsive; `Listing…`, `searching names…` (6.4) | T | New `tui::a_large_folder_lists_its_first_2000_entries_and_find_file_reaches_the_rest`; `scry` `browse/tests.rs` |
| 30 | P07: the Files tree reads well; remember expansion? (6.4) | 017 | `TODO.md` 017: folders first, ▸/▾, the 2000-entry note in the one tree, and the question |
| 31 | P07: New file here's prompt, refusals, conflict and Review; nothing written before Save (6.4) | 016 | Phase 04 task: new folders, `..`, the conflict and its Review end to end; today `tui::unchanged_files_open_from_files_and_find_file_and_new_file_here_creates_once` |
| 32 | P07: a spec drafted with New file here, handed to New agent here (6.4) | 017 | `TODO.md` 017: the scratch New file saved by name, then New agent here reads it |
| 33 | P09: Ctrl+P in each terminal, Ghostty included; Backspace past `>` (3.2, 6.4) | H16 | New `tui::backspace_past_the_palettes_prompt_finds_files_and_a_typed_prompt_returns_to_commands` |
| 34 | P09: `[ Source │ Preview │ Diff ]` reads as a control; hover in tmux and remote desktop (5.1) | H17 | Captures `06-document`, `08-hover` |
| 35 | P09: right-click selects the block and focuses its panel; Toggle checkbox acts on it (3.2, 6.1) | T | New `tui::a_right_click_on_a_preview_task_focuses_documents_and_toggles_that_task` |
| 36 | P09: a shell's tab reads `Shell · atlas`, follows `cd` only with OSC 7 (3.3) | T | New `tui::a_shells_tab_names_its_folder_and_an_unreported_cd_leaves_it`; its OSC 7 half added with the B1 fix |
| 37 | P09: Rust and Python highlighting in each terminal's colours (5.5) | H18 | New capture `12-highlighting` |
| 38 | P09: keyboard disambiguation by hand in five terminals (3.2, 6.1) | H19 | The new named-keys and undo tests send the disambiguated bytes |
| 39 | P09: the history view's feel in Ghostty (4.2) | H20 | The new history test |

Counts: T 14 (11 with new tests, 3 with existing ones), 016 2, 017 3, H 20.

Tests added: 13 in `tests/tui.rs` (two Unix only: the focused-terminal
and shell-tab tests), 1 in `tests/platform.rs`, and capture scripts
`10-keyboard-shortcuts`, `11-comment-and-review`, `12-highlighting`,
`13-narrow-column` (4 tests in `tests/captures.rs`). Harness:
`Sandbox::tui_with` sets variables on top (`STY` for the copy dialog).
The bundle's `make.sh` copies `scripts/tui-sandbox.sh` and `.ps1`.

Files changed besides: `docs/platform-testing.md` (By hand, H1–H20 and the
open questions; the `tui.rs` and `platform.rs` rows); the 016 plan (run
rules name the crate, two Phase 04 tasks, Phase 05's kill-test risk);
`TODO.md` (017's test bullet; item 5 links By hand).

Red: each new test failed with one assertion inverted or one step broken
(F10 for Shift+F10, `entry-2500` for `entry-2499`, a capture without its
Ctrl+K f v), then passed restored. Flakiness: `--test tui` 6 runs, 28
passed each; `--test captures` and `--test platform` 3 runs each, all
passed; no daemon or temporary directory left.

Findings:

- **B1 (bug):** `scryned` never fills a session row's `liveCwd`
  (`terminals/calls.rs:124` writes `null`; OSC 7 is scanned only for
  checkpoints), though `docs/scryned-protocol.md` says it is the OSC 7
  report. A shell reporting OSC 7 keeps `Shell · atlas`. Fixed after
  Phase 08: `terminals::a_programs_osc_7_report_is_the_sessions_live_cwd`,
  and the OSC 7 half of `tui::a_shells_tab_names_its_folder_and_an_unreported_cd_leaves_it`.
- Enter in Attention with nothing selected does nothing and says nothing;
  only Dismiss attention says "select an agent or shell first". The test
  pins that; the By-hand questions ask whether it is acceptable.

Checks (Linux host): `cargo fmt --all -- --check` pass; `cargo clippy
--workspace --all-targets -- -D warnings` pass; `cargo test --workspace`
pass (615, was 597; with `SCRYNE_TEST_REQUIRE="node sshd podman docker
bash shellcheck"`); both wasm32 builds pass; Windows clippy and build pass;
`cargo audit` pass (8 allowed warnings); `cargo deny check licenses` pass.
No new dependency. The sandbox-script test also passed with
`SCRYNE_TEST_ROOT` laid out as the bundle's `repo/`.

CI (run 47879165343, verify jobs green; run 47949303437 green on all six jobs):

- `tui-sandbox.ps1` with trailing options and its fixture agent passes on
  Windows after the state-directory fixes in Phase 01's CI lines (692563e);
  the script prints the daemon log's tail when a daemon does not start.
- The history test's `for /L` loop in `cmd.exe` passes as written.
- The other new tests' fixes on macOS and Windows are in Phase 02's CI
  lines.

Deviations:

- Rows 1 and 2 share one test, which runs the script of the host's OS.
- The By-hand section ends with five questions that observations now tested
  also asked; they need the developer's answer, not a test.
- AGENTS.md allows a test of the real clipboard where CI sets a variable;
  none is written (H3): it cannot run here without touching the
  developer's clipboard.

## Phase 09 - Developer review

Goal: the developer checks what tests cannot.

### Tasks
- [x] Open the review page from `SCRYNE_CAPTURES` and judge it against a real
      terminal. The developer looked at the page on 2026-12-07; the full
      by-hand comparison is deferred to the hand-testing pass (`TODO.md` item 5).
- [-] When convenient, not blocking: run the CI bundle on the Mac and Windows.
      Deferred to the hand-testing pass (`TODO.md` item 5).

### Acceptance criteria
- Each item marked passed, failed or deferred by the developer.

## Phase 10 - Final-review improvements

Goal: fix the important items I1–I7 from
[the final review](015-groundwork-final-review.md).

### Tasks
- [x] I1: the `scryne-<os>` CI artifact carries a release
      `scryne_client.wasm` beside `scry` and `scryned`, so the bundle passes
      against it with no Rust. When the core is missing and cargo cannot run,
      the error names `scryne_client.wasm` and where it was looked for.
- [x] I2: Windows `host_name()` returns the DNS host name
      (`GetComputerNameExW(ComputerNameDnsHostname)`), not `COMPUTERNAME`.
- [x] I3: the harness kills what it spawns when a test panics: one
      kill-on-drop guard for spawned children (attach clients, the scripted
      editor loop), a time limit on `World::scry`, a `stop_detached` fallback
      in `Detached::drop`, and a child daemon's stderr kept in a log that a
      failed start shows.
- [x] I4: the test `sshd` also sets `SCRYNED_RUNTIME_DIR`,
      `SCRYNE_CLIENT_DIR` and HOME inside the world.
- [x] I5: Evidence says "verify jobs green" for runs 47879165343 and
      47891217094, names 47949303437 as the all-green run, and records 4c05ad4.
- [x] I6: `rows.ps1 -Restart start` stops its daemon and removes its folder
      when the start fails, as `rows.sh`'s `abandon_start` does.
- [x] I7: production code sets `App` state through the same methods the tests
      use, and `nav_mut()` is replaced by methods that say what they do.
- [x] Mark I1–I7 `[x]` in the final review; run every `AGENTS.md` check;
      push and get CI green on all six jobs.

### Acceptance criteria
- A test covers each of I1 (the error text), I3 and I4 where a test can reach
  it; I2 compiles and lints for Windows and passes on the Windows runner.
- Test count does not drop; every `AGENTS.md` check passes; CI is green.

### Out of scope
- C1–C9 and T1–T10, unless an I fix touches the same lines.

### Risks / blockers
- I2 may need a `windows-sys` feature flag; that is not a new dependency.
- I3's time limit must stay above the slowest legitimate `scry` call on CI.

### Evidence

Modules changed:

- I1: `.github/workflows/ci.yml` builds the release `scryne_client.wasm`
  and copies it into `app/target/release`, so the `scryne-<os>` artifact
  holds it beside `scry` and `scryned` (one flat directory).
  `programs::wasm()`: when cargo cannot run, the panic names
  `scryne_client.wasm` and the `SCRYNE_TEST_BIN` directory searched.
  `docs/platform-testing.md` names the wasm in the artifact.
- I2: `scryned/src/platform/windows/mod.rs` `host_name()` calls
  `GetComputerNameExW(ComputerNameDnsHostname)` (size, then name), with
  `COMPUTERNAME` as the fallback; `windows-sys` gains the
  `Win32_System_SystemInformation` feature.
- I3: `process::Spawned`, a kill-on-drop guard; `World::spawn` and
  `spawn_with` return one, and every `scry attach`, `edit` and `watch` the
  tests spawn uses them (`lifecycle.rs`'s own `Attached` is gone).
  `World::scry` runs through `process::output_within` with
  `SCRY_LIMIT` = 120 s; `World::stop` never panics. `Detached::drop` falls
  back on Unix to `stop_logged` (the PID in the daemon's `scryned.log`),
  then a starter that is still `scryned`. `ChildDaemon` keeps stderr in
  `scryned-serve.log` in the world; `serve` panics with it when the daemon
  exits or never answers. The scripted editor gives up after two minutes.
- I4: `sshd::session_env` sets HOME, `SCRYNED_STATE_DIR`,
  `SCRYNED_CONFIG`, `SCRYNED_RUNTIME_DIR` and `SCRYNE_CLIENT_DIR` inside the
  world through `SetEnv`, which does override HOME (the test below reads it
  back over SSH); `PermitUserRC no` skips `~/.ssh/rc`.
- I5: the eight CI lines read "verify jobs green" with 47949303437 as the
  all-green run; Phase 07's CI block records 4c05ad4.
- I6: `rows.ps1 -Restart start` runs in `try`/`finally`; unfinished, it
  stops its daemons, deletes the credential, and removes its folder and
  saved state.
- I7: `App::nav_mut` is replaced by `activate_project` and `select_row`;
  `tui/mod.rs` sets `documents` and `now` through `set_documents` and
  `set_now`, and the mouse and `activate` go through the new methods.

Tests added (618 before, 628 after; the Windows one runs on Windows only):
`programs::without_cargo_the_missing_core_and_where_it_was_looked_for_are_named`;
`process::{a_spawned_child_is_killed_when_dropped,
a_child_that_exited_is_only_reaped,
output_past_its_limit_is_an_error_and_the_child_is_killed,
output_within_its_limit_is_the_programs_output}`;
`daemons::a_log_line_gives_the_daemons_process_id`;
`sshd::a_session_gets_home_and_every_scryne_directory_inside_the_world`;
`lifecycle::{a_started_daemon_that_refuses_to_stop_ends_with_its_guard,
a_child_daemon_that_cannot_start_shows_its_stderr}` (the first failed with
the fallback removed); `routes::ssh_sessions_run_with_the_worlds_home_and_directories`
(ran against the local `sshd`, not skipped); Windows
`platform::windows::tests::the_host_name_is_the_one_hostname_prints`.

Checks: all nine `AGENTS.md` checks pass (`cargo test --workspace`: 628
passed, 0 failed, 0 ignored; `cargo audit`: warnings only). `rows.ps1` was
not parsed locally (no `pwsh`); CI parses it.

CI:

- Run 47996199543: macOS and Windows verify green (the Windows host-name
  test passed there). Ubuntu failed in `scryned`'s own
  `git::discovery_walks_a_root_within_its_bounds_and_roots_know_their_repository`
  (a repository row still listed after `root.remove`), a test this phase
  does not touch; the bundle jobs did not run. The two runs before this
  phase failed in other untouched tests, once each:
  `lifecycle::a_retiring_daemon_keeps_the_lock_until_its_sessions_end`
  (Ubuntu, 47951940900) and
  `tui::saves_check_the_revision_and_unknown_outcomes_resolve_after_a_daemon_restart`
  (macOS bundle, 47974959683). All three are fixed in the follow-up below.
- Run 47998270951 (the next push, no code change): green on all six jobs.
  Its `scryne-ubuntu-latest` artifact holds `scry`, `scryned` and
  `scryne_client.wasm` in one directory.

Deviations: `nav_mut`'s callers keep their names and assertions; only
their calls change. The editor script's two-minute bound is new test code:
`Spawned` ends `scry`, not the editor it started.

Flaky-test follow-up (all nine `AGENTS.md` checks pass; 629 tests):

| Test | Cause | Fix |
| --- | --- | --- |
| `git::discovery_walks_a_root_…` | An observation in flight across `root.remove` put its `repository` row back. | `publish` checks the root in the same commit; `observe` forgets the repo. New test `an_observation_running_across_root_removal_does_not_bring_its_row_back`. Under load: 9/1300 failed before, 0/2000 after. |
| `lifecycle::a_retiring_daemon_keeps_the_lock_…` | A replacement waited only ~1 s for the lock, not for retirement as the protocol says. | Retire writes `scryned.leaving` (named `scryned.retiring` until the follow-up below); a replacement keeps waiting while it is there; the next lock holder removes it. The test waits for the replacement's "waiting" log instead of sleeping. Pinned to one CPU: 5/110 failed before, 0/120 after. |
| `tui::saves_check_the_revision_…` | The test pressed Save after the lookups but before alpha reconnected and the document was re-read, so Save refused. | The test also waits for `live()` (and for `stale.is_none()` until the follow-up below). Reproduced only with injected delays (4/6 before, 0/9 after); 200/200 under load after. |

Two follow-ups found while fixing these (all nine checks pass; 632 tests):

- A replacement started during `daemon stop`'s closing window refused after
  1 s. A successful stop now writes `scryned.leaving` before it replies, as
  retire does. New test `lifecycle::a_replacement_waits_for_a_stopped_daemon_to_exit`
  (red before, 30/30 under load after).
- Save pressed after a restart but before the re-read reported a false
  conflict. A revision from an earlier connection is never sent: the save
  waits, the file is read hash-first, and it goes only if the hash equals the
  base; otherwise the conflict is reported and nothing is written. New tests
  `tui::a_save_pressed_before_a_restarted_daemons_read_…` (red before) and
  `editing::tests::a_save_after_reconnecting_reads_the_file_again_…`.
  `docs/client-editing.md` and `docs/tui-walkthrough.md` updated.
