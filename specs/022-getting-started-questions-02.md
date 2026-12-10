# 022-getting-started questions 02

Answer with `> Decision:` under each question (`accept recommendation`, or your
own answer), then run `fold-questions` for this file.

Questions 01 are folded. These three come from your notes on its questions
3, 4 and 5.

## Versions

Checked: `app/crates/*/Cargo.toml` (every crate is `0.0.0`, set per crate;
the workspace sets no version); `scryne-protocol/src/types.rs` (`VERSION`
is protocol 0.2, a constant apart from any crate version); `scry/src/run.rs`
(`scry version` prints `scry`'s Cargo version, then the daemon's
`daemonVersion` and protocol); `scry --version` (clap's, Cargo version
only); `scryned/src/main.rs` (`scryned version` prints its Cargo version and
build); `docs/scryned-protocol-next.md` ("Product build versions may differ
if the protocol version matches"); [021](021-protocol-next-spec.md) Exact
version 1 (the programs' own versions are not compared).

1. How are `scry`, `scryned` and the protocol numbered?

   Today one number, the protocol's, means anything; both programs say
   `0.0.0`. 021 already makes the protocol the only thing that must match,
   so `scry` and `scryned` can be fixed and released apart. You want a
   daemon fix to reach people, and a client fix not to force a daemon
   update.

   **Recommendation:** three numbers. The protocol keeps its own
   `MAJOR.MINOR` (`0.3` after 021). `scryned` is `MAJOR.MINOR.PATCH` where
   `MAJOR.MINOR` is the protocol it speaks and `PATCH` counts its fixes, so
   `scryned 0.3.2` speaks protocol 0.3; a test fails the build when they
   disagree. `scry` has its own semver, independent of both. `scry
   --version`, `scry version` and `scryned version` print the program's
   version with the protocol it speaks. When the `scryned` installed beside
   `scry` is newer than the running daemon with the same protocol, `scry
   version` and the install script say so and name `scry daemon retire`.
   Version numbers live in each program's `Cargo.toml`; the library crates
   stay `0.0.0`. If wrong: `scryned` cannot mark a feature that needs no
   protocol change except as a patch, and changing the scheme later means
   renumbering both programs once.

   > Decision: accept recommendation

## Windows service

Checked: `scryned/src/platform/windows/launch.rs` (`scryned start` spawns
`serve --detached` with `DETACHED_PROCESS`, in the user's own logon session,
which ConPTY needs for the shells and agents it starts);
`docs/platform-testing.md` (`rows.ps1 -Restart` is the only Windows start
check; no autostart exists); `.github/workflows/ci.yml` (no
`SCRYNE_TEST_REAL_*` variable yet; 021 adds `SCRYNE_TEST_REAL_OPENER`).

2. Does `scryned service install` set up a logon task on Windows?

   A Windows service is the wrong tool: it runs in session 0, usually as
   another account, so the terminals it starts would not be the user's. The
   analogue of a systemd user unit or launchd agent is a per-user Task
   Scheduler task triggered at the user's logon, running only while they
   are logged on, at normal rights. It would run `scryned start`, which
   detaches as it does today, so no console window stays open; that also
   means Task Scheduler sees the task end and cannot restart a crashed
   daemon, which `scry tui` starting the local daemon covers. I could not
   confirm from Linux that a standard user may register a logon trigger
   limited to themselves (`schtasks /Create /XML`); if not, a value under
   `HKCU\...\CurrentVersion\Run` does the same job without rights.

   **Recommendation:** yes, as the same three commands: `install` registers
   the task (or the `Run` value if the task needs administrator rights),
   `uninstall` removes it, `status` reports it, all without restart on
   failure. A seam test checks the task definition; with
   `SCRYNE_TEST_REAL_SERVICE=1`, set on the Windows runner too, a test
   registers it, starts it with `schtasks /Run`, sees the daemon answer and
   removes it. The guide's Windows section then covers it. About the size
   of the launchd agent. If wrong: Windows stays on demand and a TODO entry
   holds the logon task.

   > Decision: accept recommendation.  yes a startup task seems more like what scryned would be on windows.

## Bare `scry`

Checked: `scry/src/main.rs` (`Cli.command` is a required clap subcommand,
so bare `scry` prints a usage error and exits 2); `scry tui` (already
starts the local daemon, per questions 01, 5).

3. What does `scry` alone do?

   **Recommendation:** when standard input and output are both terminals,
   bare `scry` runs `scry tui`, `--connection` included; otherwise it prints
   the help and exits 2 as today. `scry --help` and `scry help` print the
   help. The README and guide then say `scry` to start. If wrong: people
   type `scry`, get a usage error, and learn `scry tui` from it.

   > Decision: accept recommendation
