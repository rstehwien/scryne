# Spec 015-groundwork: one integration-test suite and the TUI model split by concern

## Goal

Scryne's integration tests live in one clearly named crate, run with
`cargo test --workspace` on Linux, macOS and Windows, and drive the real
`scry`, `scry tui` and `scryned` programs. The platform scripts keep only the
steps that need a person or a particular host. The TUI's model is split by
concern. Nothing a user sees changes.

## Scope

| Part | Delivers |
| --- | --- |
| Integration-test crate | `app/integration-tests/`: the one harness and every test that runs a built program |
| TUI end-to-end | The real `scry tui` driven in a terminal hosted by a temporary `scryned` |
| Platform scripts | Their automatable checks as tests; one script per OS family for the rest |
| Node clients | The A04 comparison and the WebAssembly host as tests |
| Review captures | Named capture scripts rendered as HTML into one review page |
| TUI model | `App` split by concern; no environment reads in the model |
| 014 observations | Each one a test, or on a short manual list with its reason |

## Integration-test crate

1. `app/integration-tests/` is the workspace member `scryne-integration-tests`,
   never published. Its library is the one harness: temporary worlds (client
   and daemon directories and environment), daemons in process and as child
   processes, the built programs' location, a cuttable TCP forwarder, an
   unprivileged `sshd`, container engines, Node, and a terminal driver.
2. Its `tests/` hold every test that starts a built program or more than one
   Scryne program, in files grouped by area: `cli`, `routes`, `lifecycle`,
   `tui`, `captures`, `conformance` and `platform`.
3. A crate's `tests/` keep only tests of that crate through its own API, and
   may use the harness as a dev-dependency.
4. A test that needs a program the host lacks (`sshd`, Podman, Docker, Node
   24) prints why and returns. When `SCRYNE_TEST_REQUIRE` names that program,
   the test fails instead.
5. `SCRYNE_TEST_BIN` names a directory whose `scry` and `scryned` the suite
   runs instead of the build's.
6. The TUI fixtures (repository, projects, fixture agent) live in
   `app/integration-tests/fixtures/`; the tests and `scripts/tui-sandbox.sh`
   and `.ps1` use the same files.

## TUI end-to-end

1. The harness starts the built `scry tui` as a terminal session of a
   temporary `scryned` at a given size, against temporary workspaces, and
   reads its screen as the daemon's screen rows with their attributes.
2. A test types keys, pastes text, sends SGR mouse sequences (click, right
   click, wheel, drag, motion), resizes, and waits for text at a position or
   anywhere on screen, with a timeout that names what it waited for.
3. End-to-end tests cover: the first screen against two workspaces; Ctrl+P and
   the palette; the Ctrl+K menu; a right-click menu; opening, editing and
   saving a file; starting a shell in a panel and typing into it; resizing;
   and quitting, after which the session's screen is the shell's again with
   mouse reporting and kitty keyboard flags off.
4. They pass on the Linux, macOS and Windows CI runners.

## Platform scripts

1. Every check `scripts/smoke.sh`, `smoke.ps1`, `macos-rows.sh` and
   `windows-rows.ps1` make without a person, on one machine, is an integration
   test.
2. `app/integration-tests/platform/rows.sh` (macOS and Linux) and `rows.ps1`
   (Windows) hold the rest: full-screen programs and an agent CLI in an
   interactive attach, sleep and wake, reboot, sign-out, service managers,
   routes to another machine, and Podman on a Mac. They keep the row IDs of
   `docs/platform-testing.md` and the PASS, FAIL or SKIP log, and start by
   running the suite against the same binaries.
3. CI uploads, beside each OS's binaries, the integration-test executables
   and fixtures with a runner script, so a machine without a Rust toolchain
   runs the suite and the rows script against CI's build.
4. No smoke or rows script remains under `scripts/`.
5. `docs/platform-testing.md` describes the suite, the rows scripts and the
   manual steps.

## Node clients

1. The A04 comparison of the TypeScript light client with `scry`, and the
   WebAssembly host's connect, synchronize, attach, type and conflict
   scenario, are conformance tests that run when Node 24 is on `PATH`.
   `app/scripts/node-clients.py` no longer exists.

## CI

| Runner | Installs, and names in `SCRYNE_TEST_REQUIRE` |
| --- | --- |
| Ubuntu | Node 24, `sshd`, Podman, Docker |
| macOS | Node 24 |
| Windows | Node 24 |

## Review captures

1. A capture script is a named file in `app/integration-tests/captures/`
   listing steps (keys, clicks, right clicks, hovers, drags, waits for text, a
   size) and the captures to take between them.
2. A capture is the end-to-end harness's screen rows rendered as an HTML fragment with their
   colours, bold, italic, underline and reverse, at the terminal's cell grid.
3. `cargo test -p scryne-integration-tests --test captures` runs every script
   as a test; with `SCRYNE_CAPTURES` naming a directory, it also writes every
   capture there and an `index.html` showing them in script order with their
   names.
4. Capture scripts exist for the first screen, each overlay (palette, Ctrl+K
   menu, a context menu, About), a document in Source, Preview and Diff, a
   terminal panel, hover over a control and a tab drag in progress.

## TUI model

1. `App` coordinates; connection updates, key dispatch and overlays, mouse
   handling, and focus and layout each live in their own module, holding the
   state only they use.
2. No field of `App` is `pub`. `tui/app.rs`, excluding tests, is at most 700
   lines.
3. `App::new` takes the `NO_COLOR` setting with the other settings. The model
   reads no environment variable.

## 014 observations

1. Each observation in 014 Phase 08's list is a test in this suite, a test
   assigned to 016 or 017 when that spec changes the behavior it observes, or
   a row in the "By hand" section of `docs/platform-testing.md` naming the
   terminal or platform and the reason no test reaches it.

## Acceptance

1. `cargo test --workspace` on the three CI runners runs every integration
   test, none of them skipped.
2. No test outside `app/integration-tests/` starts a built program.
3. Every test in the files this spec moves still exists and passes.
4. Every check of the four scripts maps to a test or a rows-script step.
5. The TUI end-to-end and capture tests pass on all three runners, and one
   command writes the review page.
6. The CI test bundle runs on a machine without Rust.
7. `scry` and `scryned` behave as before; the walkthrough's snapshots are
   unchanged.
