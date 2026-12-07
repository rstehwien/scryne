# 015-groundwork questions 01

Questions on the first draft of [the spec](015-groundwork-spec.md). The
draft already states each recommendation below as a requirement, so an
accepted recommendation folds in as written and an override rewrites that
requirement. Folded into the spec 2026-12-06; every recommendation was
accepted.

## Repo Context Checked

- `app/crates/scry/tests/` (`cli`, `routes`, `started`, `availability`,
  `tui`) and `app/crates/scryned/tests/launch.rs` start built programs, each
  with its own `World` harness (014 final review T2). `routes.rs` skips when
  `sshd` or a container engine is missing.
- `app/crates/scryned/tests/` (other than `launch.rs`) test the daemon over the
  wire, in process.
- `.github/workflows/ci.yml` runs `cargo test` on Ubuntu, macOS and Windows,
  and runs no script.
- `scripts/smoke.sh` and `smoke.ps1` (sections 1–8) are subsets of
  `macos-rows.sh` and `windows-rows.ps1` (sections 1–13, with row IDs and
  `--manual` steps): about 2,700 lines of bash and PowerShell that duplicate
  each other.
- `app/scripts/node-clients.py` runs the A04 comparison and the WebAssembly
  host by hand; it needs Node 24 and OpenSSL.
- `scryned` hosts terminals with a Unix PTY or ConPTY and reports screen rows
  with colours and attributes (013 Phase 15 A04 evidence).
- `scry tui --snapshot` renders text only, through `TestBackend`, and takes
  `--keys` but no mouse input (`app/crates/scry/src/tui/mod.rs:374`).
- `tui/app.rs` is 2,060 lines; `actions`, `navigator`, `layout`, `editing` and
  `docview` are each about 1,000–1,200.

## Must Answer

### Topic: where the tests live

#### Q1 - Is `app/integration-tests/`, the crate `scryne-integration-tests`, the folder?

**Recommend:** yes. Its name says what it holds, and as a workspace member it
runs under `cargo test --workspace` with no new tooling. Its library replaces
the five `World` harnesses.
**If wrong:** another name or place, such as `app/crates/integration-tests` or
a top-level `tests/`. Only paths change.

> Decision: accept recommendation

#### Q2 - Which tests move into it?

**Recommend:** every test that starts a built program or more than one Scryne
program. The daemon's in-process wire tests stay in `scryned/tests/`, since
they test one crate through its own API.
**If wrong:** if every test outside unit tests should move, `scryned/tests/`
moves too, and the harness grows an in-process daemon API it would otherwise
not need.

> Decision: accept recommendation

### Topic: the platform scripts

#### Q3 - Do the scripts shrink to what needs a person or a particular host?

**Recommend:** yes. `smoke.sh` and `smoke.ps1` go: every check they make
becomes a test. `macos-rows.sh` and `windows-rows.ps1` become
`app/integration-tests/platform/rows.sh` and `rows.ps1`, keep only the
manual and host-specific steps with their row IDs, and start by running the
suite. The paused 013 Phase 14 rows then run with these.
**If wrong:** the scripts stay as they are beside the suite, and each check
lives twice, in bash or PowerShell and in Rust.

> Decision: accept recommendation

#### Q4 - How does a machine without a Rust toolchain run the suite?

**Recommend:** CI uploads a test bundle per OS (the integration-test
executables, fixtures and a runner script) beside the binaries, and
`SCRYNE_TEST_BIN` points the suite at any `scry` and `scryned`. The Windows
manual test already works from CI's build without Rust.
**If wrong:** each test machine installs Rust and runs `cargo test` (on
Windows, with the MSVC build tools), and the bundle and `SCRYNE_TEST_BIN` are
dropped.

> Decision: accept recommendation

### Topic: the TUI end to end

#### Q5 - Does a temporary `scryned` host `scry tui` for end-to-end tests?

**Recommend:** yes. The daemon already runs a PTY or ConPTY on all three
systems and reports the screen with attributes, so the tests add no
dependency and read what a user would see. Risk: if the daemon's screen model
does not report mouse-reporting or kitty keyboard state, the quit check reads
it from the bytes `scry tui` wrote.
**If wrong:** the harness uses a PTY crate (`portable-pty`, MIT) and a screen
parser (`vt100`, MIT), two dependencies whose Windows ConPTY behaviour must
be checked separately.

> Decision: accept recommendation

#### Q6 - Do review captures come from the end-to-end harness as HTML, in 015?

**Recommend:** yes. Captures are the harness's screen rows rendered as HTML,
so clicks, hovers and drags come for free, and `--snapshot` stays text. They
are test infrastructure, and 017's visual work is reviewed from them. This
replaces the `TODO.md` wording "`scry tui --snapshot` renders SVG or HTML".
**If wrong:** `--snapshot` gains SVG and HTML output and mouse steps of its
own, and captures stay in 017 before its visual work.

> Decision: accept recommendation

#### Q7 - Is the `App` split measured by `app.rs` at most 700 lines and no `pub` fields?

**Recommend:** yes, for `app.rs` only. The other modules near 1,000 lines
change in 016 or 017 and are split there if they need it.
**If wrong:** a ceiling for every TUI module (say 1,000 lines) adds splitting
`actions`, `navigator`, `layout`, `editing` and `docview` to this spec.

> Decision: accept recommendation

### Topic: CI

#### Q8 - What does CI install and require?

**Recommend:** Node 24 on all three runners; `sshd`, Podman and Docker on
Ubuntu. `SCRYNE_TEST_REQUIRE` names exactly those per runner, so a test that
skips in CI fails the run.
**If wrong:** route and conformance tests can stop running in CI without
anyone noticing, as `routes.rs`'s skips can today.

> Decision: accept recommendation

#### Q9 - Do the Node clients become conformance tests?

**Recommend:** yes, run when Node 24 is on `PATH`, required in CI.
`node-clients.py` goes.
**If wrong:** the script stays a by-hand run and the A04 comparison can fall
behind the protocol unnoticed.

> Decision: accept recommendation

## Useful Clarifications

### Topic: observations and fixtures

#### Q10 - Where does the manual list from 014 Phase 08 live?

**Recommend:** a "By hand" section of `docs/platform-testing.md`, one row per
observation no test reaches, with the terminal or platform and the reason.
Observations of behavior that 016 or 017 changes go to those plans as tests.
**If wrong:** it stays in the closed 014 plan, where it was not maintained.

> Decision: accept recommendation

#### Q11 - Do the TUI fixtures move to `app/integration-tests/fixtures/`?

**Recommend:** yes; the tests and the sandbox scripts share them there.
`scripts/` keeps the tools that are not tests: `tui-sandbox`, `keyprobe`,
`linux-in-container`, `scryned-container`.
**If wrong:** fixtures stay in `scripts/tui-fixtures/` and the tests reach out
of their crate for them.

> Decision: accept recommendation

## How to Answer

Put a decision under each question:

> Decision: accept recommendation

> Decision: [your answer]

> Question: [what you need first]

Every question needs an answer; an unanswered one stays open and blocks the
fold.

## User gate

- Answer this file, then run `fold-questions`.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to fold-questions from 015-groundwork-questions-01.md into 015-groundwork-spec.md`
