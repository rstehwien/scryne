# Platform testing

How Scryne's `scry` and `scryned` are checked on Linux, macOS and Windows.
Three parts:

- [The integration suite](#the-integration-suite) runs every check a
  program can make on one machine. CI runs it on Ubuntu, macOS and Windows
  at each push, and anyone can run it against a given set of binaries.
- [The rows scripts](#the-rows-scripts) hold what needs a person or a
  particular host: full-screen programs and an agent CLI in an interactive
  attach, sleep and wake, reboot, sign-out, service managers, routes to
  another machine, and Podman on a Mac. Each starts by running the suite
  against the binaries it tests.
- [By hand](#by-hand) lists what a person checks in `scry tui` in a
  particular terminal or on a particular platform, and why no test can.
- [Phase 14](#phase-14-platform-acceptance) lists the rows each host runs,
  and the steps a person takes, by row ID; [Phase 14
  results](#phase-14-results) records them.

WSL is Linux, not Windows: run the Windows steps in PowerShell or Windows
Terminal.

## Get the binaries

### From CI

Each push runs `.github/workflows/ci.yml` on Ubuntu, macOS and Windows, and
keeps that runner's release `scry`, `scryned` and `scryne_client.wasm` (the
WebAssembly client core the suite runs) as an artifact: `scryne-macos-latest`
(arm64), `scryne-windows-latest` (x86-64) and `scryne-ubuntu-latest` (Linux
x86-64). Beside each is `scryne-tests-<os>`, [the test
bundle](#the-test-bundle) for the same build. CI builds no Linux arm64
binaries; see [Linux arm64 rows](#linux-arm64-rows).

```sh
gh run list --workflow ci --limit 5
gh run download <run-id> --name scryne-macos-latest --dir scryne-bin
```

| OS | After download |
| --- | --- |
| macOS | `chmod +x scryne-bin/scry scryne-bin/scryned` and `xattr -d com.apple.quarantine scryne-bin/*` (artifacts are unsigned and lose the executable bit) |
| Windows | `scry.exe` and `scryned.exe` run as downloaded; SmartScreen may ask once |
| Linux | `chmod +x scryne-bin/scry scryne-bin/scryned` |

Keep `scry` and `scryned` in the same directory: `scry` starts the `scryned`
beside it.

### From source

| OS | Prerequisites | Build |
| --- | --- | --- |
| macOS | Xcode Command Line Tools (`xcode-select --install`), Rust stable 1.96 or newer from rustup | `cd app && cargo build --release --bins` |
| Windows | Rust stable 1.96 or newer from rustup with the MSVC toolchain, Visual Studio Build Tools with "Desktop development with C++" | `cd app; cargo build --release --bins` |

The binaries are in `app/target/release`.

## The integration suite

`app/integration-tests/` is the workspace member `scryne-integration-tests`.
Its tests start the built `scry`, `scry tui` and `scryned` in temporary
worlds (their own daemon, settings and client directories), so a daemon,
profile or credential already on the machine is never touched, nor the
Trash, the clipboard or the opener. A world's daemons, in the test process
or not, get `SCRYNED_TEST_TRASH_DIR`, a folder in the world, as their Trash,
and `SCRYNED_TEST_OPENER`, a file in the world where each `host.open` is
recorded and nothing opens; their settings turn profile detection off
unless a test detects fixture programs on a `PATH` of its own.

| File | Covers |
| --- | --- |
| `tests/cli.rs` | `scry` against a daemon: login and tokens, roots and projects, sessions through `scry attach` over pipes (typing, colour, Unicode both ways, Up arrow, Ctrl+C, detach and reattach), attention, files (conditional saves, links and junctions, case aliases, permissions; `mkdir`, `mv`, `cp` and `rm`, kept `scry edit` copies, and copies and moves between two daemons), Git and search, the descriptor's protection |
| `tests/routes.rs` | Each route end to end: local, private WSS, SSH (an unprivileged `sshd` on a free port), Podman and Docker, with a cut route and a new attach after it |
| `tests/lifecycle.rs` | `scryned start` and a second start, a killed client or attach, a crash and the next command, `daemon stop` and `retire`, SIGTERM, pipes a launcher passes |
| `tests/tui.rs` | `scry tui` end to end in a terminal session of a temporary daemon: the first screen, the palette, menus, mouse, editing and saving, a shell panel, resizing, quitting; and what spec 014's developer observations could check: the glyph check, a stopped workspace, restoring the layout, named keys, keys in a focused terminal, the copy dialog, terminal history, undo and redo, attention, Edit's context menu, Find file, a large folder |
| `tests/captures.rs` | The review captures, below |
| `tests/navigator.rs`, `tests/arrangement.rs`, `tests/editing.rs` | `scry tui`'s navigator, context menus and layout, and editing (specs 018–020, and 024's Edit), end to end as `tests/tui.rs` runs it |
| `tests/protocol.rs` | Protocol 0.3 end to end (spec 021): a daemon of another version named on its band and by the CLI, Edit workspace settings… saving and refusing, a settings error on the band, Show in file manager and an executable's confirmation through another daemon's opener seam |
| `tests/previews.rs` | Spec 023's previews: `file.preview` of a PDF fixture (its first page and page count, with and without `pdfinfo`), a video and audio made with `ffmpeg` in the test, and the cache serving them to a daemon started again with every tool hidden (`SCRYNED_TEST_HIDE_TOOLS`); `scry tui` opening each of the sandbox's preview fixtures (notes' `samples`) in Preview, and beta's remote `release.zip` listed while beta's record of `file.read`s (`SCRYNED_TEST_READS`, a file where each read is a JSON line) names no read of it. Each test skips without its tools unless `SCRYNE_TEST_REQUIRE` names them |
| `tests/conformance.rs` | The Node clients in `app/node/` against `scryned` over private WSS with a throwaway CA: A04 (macOS and Linux), where the independent TypeScript light client and `scry` run the same scenario and their observations must agree, and the WebAssembly core's Node host connecting, synchronizing, attaching, typing and resolving a save conflict. They need Node 24 |
| `tests/getting_started.rs` | Spec 022's starting and terminal checks: `scry tui` starting a stopped local daemon but never a remote one, nor on a retry after `scry daemon stop`; `scry` alone on a terminal and with piped streams; the keyboard notice once per terminal program, whole at 120 columns; the image check's Does not show and About's Turn on; the started line after the Glyph check and over a lost tab's failure after Reconnect; the keyboard flags pushed and popped only with the protocol and the setting (`SCRY_TEST_KEYBOARD`, `SCRY_TEST_TERMINAL_LOG`). `scryned`'s own `tests/service.rs` covers `scryned service` through its runner seam, and the real service only where `SCRYNE_TEST_REAL_SERVICE=1`, which CI sets |
| `tests/install.rs` | `scripts/install.sh` (macOS, Linux) or `install.ps1` (Windows) with `--bin` into a temporary prefix: the versions and a prefix off `PATH`, the installed programs running, a reinstall keeping no older copies and a running daemon answering, and the notes for an older daemon or one of another protocol |
| `tests/docs.rs` | Spec 022's documentation: every `scry` and `scryned` command line in `README.md` and `docs/getting-started.md` parses with the programs' own parsers, the guide's ten sections in order, its Remote workspaces on `scry login` making a profile current, and the recommended setup in the README and `scry tui --help` |
| `tests/platform.rs` | The scripts parse: `rows.sh`, `scripts/install.sh` and the bundle's `make.sh` and `run-suite.sh` in `bash` and `shellcheck`, `rows.ps1`, `install.ps1` and `run-suite.ps1` in PowerShell. `scripts/tui-sandbox.sh` (macOS, Linux) or `tui-sandbox.ps1` (Windows) builds the TUI sandbox, its fixture agent asks its question, and options after the script's own reach `scry tui`; `--stop` finds a daemon `scry tui` started by its log and lock, and its hints carry `--dir` |

From `app/`:

```sh
cargo test -p scryne-integration-tests            # builds scry and scryned first
SCRYNE_TEST_BIN=/path/to/scryne-bin cargo test -p scryne-integration-tests
```

| Variable | Effect |
| --- | --- |
| `SCRYNE_TEST_BIN` | A directory whose `scry` and `scryned` the suite runs instead of building its own, such as a CI artifact; the WebAssembly core too, when it holds `scryne_client.wasm` |
| `SCRYNE_TEST_REQUIRE` | Programs that must be present, separated by commas or spaces: `sshd`, `podman`, `docker`, `node`, `bash`, `shellcheck`, `pwsh`, `pdftoppm`, `pdfinfo`, `ffmpeg`, `ffprobe`. A test whose program is missing prints why and passes; when this names the program, it fails instead |
| `SCRYNE_TEST_ROOT` | A directory laid out like the repository whose fixtures, capture scripts, platform scripts and Node clients the tests read, as in the test bundle; by default, the checkout the suite was built in |

CI runs every test on each runner, none skipped: each installs what its
tests need and names it in `SCRYNE_TEST_REQUIRE`.

| Runner | Installs | `SCRYNE_TEST_REQUIRE` |
| --- | --- | --- |
| Ubuntu | Node 24, OpenSSH server, Podman, ShellCheck, poppler-utils, FFmpeg (Docker, PowerShell and `bash` come with the image) | `node sshd podman docker bash shellcheck pwsh pdftoppm pdfinfo ffmpeg ffprobe` |
| macOS | Node 24, ShellCheck, PowerShell where the image lacks it (`sshd` and `bash` come with macOS) | `node sshd bash shellcheck pwsh` |
| Windows | Node 24 (Windows PowerShell comes with Windows) | `node` |

The Podman and Docker routes run on Linux only: the container runs this
build's binaries.

### The test bundle

CI's `scryne-tests-<os>` artifact runs the suite on a machine without a
Rust toolchain, against CI's build. It holds one tarball, which keeps the
executable bits a zip loses:

| Path | Holds |
| --- | --- |
| `bin/` | The release `scry`, `scryned` and `scryne_client.wasm` |
| `tests/` | The suite's test executables, by name (`cli`, `routes`, `lifecycle`, `tui`, `captures`, `conformance`, `platform`, and the harness's own) |
| `repo/` | The repository files the tests read, at their own paths |
| `run-suite.sh`, or `run-suite.ps1` on Windows | The runner |

```sh
gh run download <run-id> --name scryne-tests-macos-latest --dir scryne-tests-dl
mkdir scryne-tests && tar -xzf scryne-tests-dl/scryne-tests-macos-latest.tar.gz -C scryne-tests
scryne-tests/run-suite.sh                 # every test, against scryne-tests/bin
scryne-tests/run-suite.sh --nocapture     # arguments go to each test executable
```

```powershell
mkdir scryne-tests; tar -xzf scryne-tests-dl\scryne-tests-windows-latest.tar.gz -C scryne-tests
powershell -ExecutionPolicy Bypass -File scryne-tests\run-suite.ps1
```

The runner runs each executable in `tests/` from the bundle's copy of
`app/integration-tests/`, with `SCRYNE_TEST_BIN` set to `bin/` unless it is
already set, `SCRYNE_TEST_ROOT` to `repo/`, and `SCRYNE_TEST_REQUIRE`
passed through, and exits 0 when every one passed. A rows script runs it
through its suite hook: `rows.sh --suite scryne-tests/run-suite.sh <bin>`,
or `rows.ps1 -Suite scryne-tests\run-suite.ps1 <bin>`. The bundle's own
`repo/app/integration-tests/platform/` holds both rows scripts. On macOS,
remove the quarantine attribute from a bundle a browser downloaded
(`xattr -dr com.apple.quarantine scryne-tests`).

CI's `bundle` job runs each OS's bundle with no checkout and the runner's
Rust toolchain moved away. To make one from a checkout (Git Bash on
Windows; needs `jq` and the `wasm32-unknown-unknown` target), from `app/`:

```sh
cargo build --release --bins
integration-tests/bundle/make.sh ../scryne-tests target/release
```

### Review captures

Capture scripts in `app/integration-tests/captures/` (its `README.md`
gives the format) drive `scry tui` and capture its screen between steps.
Each script is a test. To write the review page, from `app/`:

```sh
SCRYNE_CAPTURES="$PWD/target/captures" cargo test -p scryne-integration-tests --test captures
```

then open `app/target/captures/index.html`: every capture in script order,
at the terminal's cell grid, with nothing loaded from outside the page. A
relative `SCRYNE_CAPTURES` is taken from `app/integration-tests/`.

## Routes

`scry login` makes a profile for a route; every other command then works
the same over it. `tests/routes.rs` runs each route against a local
daemon: SSH where the host has `sshd`, the containers where it has Podman
or Docker, and the local route and private WSS everywhere.

| Route | On the daemon's side | Login |
| --- | --- | --- |
| SSH | `scry` and `scryned` in one directory; the host in `known_hosts` | `scry login box --ssh dev@box --remote-scry ~/bin/scry` |
| Podman, Docker | `scripts/scryned-container.sh --bin <dir> --publish 127.0.0.1:7701 scryned`, with Linux binaries of the container's architecture in `<dir>` | `scry login box --podman scryned --remote-scry /opt/scryne/scry`, and `--published 127.0.0.1:7701` to skip `exec` |
| Private WSS | A listener with `certificateFile` and `keyFile` (`tailscale cert`); `scryned token new --label <device>` | `scry login node --url wss://<node>:<port>/rpc --workspace <id>`, the secret on stdin; `--ca <pem>` or `--pin <hex>` instead of the system's roots |

SSH and container logins run `scry remote login` once, which reads the
descriptor and mints a token. Later connections run `scry remote bridge`
through `ssh -T` or `exec -i`, unless the profile names a published port.
TLS is checked end to end against the pin read at login. `SCRY_SSH` names
another `ssh` program, as `GIT_SSH` does. `scry login` prints the
workspace ID that `--workspace` asks for.

## The rows scripts

`app/integration-tests/platform/rows.sh` (macOS and Linux) and `rows.ps1`
(Windows) write everything to a log in the current directory: host and
build details with the binaries' SHA-256, each command and its output, a
`PASS`, `FAIL` or `SKIP` per check, and a `RESULT` line. They clean up
however they end, Ctrl+C included: they stop only the daemons they started
(a daemon already running from the same binaries keeps running), remove
the credential entry and the scratch directories, and an interrupted run
ends with `RESULT  INTERRUPTED`. `--keep` (`-Keep`) leaves the scratch
directories, with each attach's raw screen output.

Section 1 runs the integration suite against the same binaries, with
`SCRYNE_TEST_BIN` set to them and `SCRYNE_TEST_REQUIRE` passed through. In a
checkout with `cargo` on the path it runs `cargo test -p
scryne-integration-tests --no-fail-fast`; `--suite <program>` (`-Suite`)
names another runner, such as [the test bundle's](#the-test-bundle), run
with no arguments.
`--skip-suite` (`-SkipSuite`) leaves it out, as a `SKIP`, for a second run
with the same binaries.

### `rows.sh`

```sh
app/integration-tests/platform/rows.sh [--manual] [--keep] [--agent <cmd>] [--dir <dir>] [--suite <program> | --skip-suite] [route] <bin>
app/integration-tests/platform/rows.sh --restart start|check [--launchd] <bin>
```

The log is `scryne-rows-<route>-<time>.log`.

| Route | Daemon | Options |
| --- | --- | --- |
| local | An isolated daemon from `<bin>`, stopped at the end; its token in the platform's store (the Keychain on macOS, which may ask once), removed at the end | none |
| SSH | Your daemon on the host, started if none runs | `--ssh dev@ubuntu --remote-scry /home/dev/scryne-bin/scry` |
| Podman | `scryned` in an existing container | `--podman scryne-arm64 [--remote-scry <path>] [--published 127.0.0.1:7701]` |

On the SSH and Podman routes the daemon is yours: the run touches only
what it makes (one directory under your home there, or `--dir`, a root,
its sessions and its token, kept in a file in the scratch directory, never
the Keychain) and removes them at the end, checking on the daemon's host
that its token ends revoked. It runs the host-side steps with `ssh -T -o
BatchMode=yes` (`SCRY_SSH` names another program) or `podman exec`, and
never changes `~/.ssh`.

| Section | Rows | Checks | Routes |
| --- | --- | --- | --- |
| 1 | M1, A1 | The integration suite against `<bin>` | all, with `scryned` in `<bin>` |
| 2 | A03; M7, M9, L3, L4 | `scryned start` (local) or login through the route; on macOS's local route, the token is in the Keychain; `version` at protocol 0.4 with the same workspace | all |
| 3 | A05 | The daemon host's state and run directories `0700` and its descriptor `0600`, all the daemon user's | SSH, Podman |
| 4 | A03, A19 | `root add`, `new` with the host's shell, `ls` running and free; through `scry attach`, the screen and typed input; on a route, `uname -s` in the session names the daemon's system; `Ctrl+]` exits 0 | all |
| 5 | A10 | The route helper (`ssh`, `podman`) killed under an attach: exit 1, the session keeps running, a new attach works | SSH, Podman exec |
| 6 | A24 aliases; M13 | On a volume that ignores case, an alias locates the volume's own spelling at the same revision and a create through it is refused; on a case-sensitive one, another spelling is absent | SSH, Podman, `--dir` |
| 7 (`--manual`) | A19; M5, M8, L5 | In an interactive attach: colour, `vim`, `less`, the agent CLI (`--agent`, `claude` by default), resizing, Unicode; you answer each | all |
| 8 (`--manual`) | A10; M6, M8, A3–A5 | A clock runs in the session while you put the machine to sleep for at least 60 seconds; within 25 seconds of waking, the attach shows new output or has ended, never hangs; the session still runs and takes typing. It asks first; answer `n` to leave it out | all |
| 9 | A03 | `end` returns once the shell is gone, `ls` shows it exited, `remove` | all |

The local route's shell is `$SHELL` (`ROWS_SHELL` picks another); on a
route it is the host's `bash`. Scratch directories are made under
`ROWS_SCRATCH` (`$HOME` by default). The script needs `bash` (macOS's 3.2
does), `perl`, `mkfifo` and `pgrep`.

`--restart` is A21 across a sign-out or a reboot, on an isolated daemon in
`$ROWS_SCRATCH/scryne-rows-restart`. `start` starts the daemon (`scryned
start`, or with `--launchd` a launchd user agent,
`~/Library/LaunchAgents/dev.scryne.rows-restart.plist`), a session running
a clock, and saves what it started. On Linux it records linger and
logind's `KillUserProcesses`, and with linger on checks that the daemon
runs in a systemd scope under `user@`. Then sign out and in, or reboot,
and run `--restart check`: it records whether the daemon survived and the
session's state; checks that nothing started a daemon for that state by
itself (with `--launchd`, it records whether launchd did), that after a
reboot the daemon is gone and the session `lost`, and after a sign-out
`lost` or `running`; resumes a lost session; and removes everything,
the launchd agent included. The logs are
`scryne-rows-restart-<start|check>-<time>.log`.

### `rows.ps1`

In Windows Terminal, in Windows PowerShell 5.1:

```powershell
powershell -ExecutionPolicy Bypass -File app\integration-tests\platform\rows.ps1 [-Manual] [-Keep] [-Suite <program> | -SkipSuite] [<bin>]
powershell -ExecutionPolicy Bypass -File app\integration-tests\platform\rows.ps1 -SshHost <user@host> -RemoteScry <path> [-Manual] [<bin>]
powershell -ExecutionPolicy Bypass -File app\integration-tests\platform\rows.ps1 -Restart start|check [<bin>]
powershell -ExecutionPolicy Bypass -File app\integration-tests\platform\rows.ps1 -Prereqs [-SshHost dev@ubuntu,dev@mac] [<bin>]
```

`<bin>` is `$HOME\scryne-bin` by default. The log is
`scryne-rows-windows-<route>-<time>.log`. The login token goes to
Credential Manager as `rows-<id>.scryne`, and the run deletes it. On
Windows a running `scryned.exe` cannot be replaced, so stop any daemon
started from `app\target\release` before rebuilding.

With `-Manual` the script stops before each step a person has to do, says
in this window what to do (in the session, or in another tab or window it
opens), waits for Enter, then checks what it can and asks `y`, `n` or `s`
(skipped) for the rest. Run it in a window you can resize, with `edit` and
`claude` installed. `-Agent` names another agent CLI; over SSH the agent
runs on the host, so it is skipped unless `-Agent` is given.

| Section | Steps | Checks | Routes |
| --- | --- | --- | --- |
| 1 | | The integration suite against `<bin>` | both |
| 2 | W03, W04, W19 | `scryned start` returns and one daemon runs (local); login; the token in Credential Manager; `version` at protocol 0.4 | both |
| 3 | W06, W07, W19 | `root add`, `new` (Windows PowerShell; `bash -l` over SSH), `ls` running and free; through pipes, the prompt and typed input; `uname -s` over SSH names the host's system; Ctrl+] exits 0 | both |
| 4 | W19 | The route's `ssh.exe` ended: exit 1, the session keeps running, a new attach works | SSH |
| 5 | W19, W20 | The host's volume: on ext4 another spelling is another file, and `ls-files` lists both; on APFS a create through an alias is refused | SSH |
| 6 (`-Manual`) | W02, W07, W10, W19 | In an interactive attach: colour, `edit` (`vim` and `less` over SSH), resizing | both |
| 6a (`-Manual`) | W13 | The agent CLI: `inbox --all` lists the session while it waits for approval, its screen comes back on reattach, it answers, it quits to the prompt | both; over SSH with `-Agent` |
| 6b (`-Manual`) | W11 | `scry edit` in Edit left open 40 seconds saves; again, with a line the script appends while Edit is open, the save is refused and your copy kept; you judge Edit's drawing and what `scry edit` printed | both |
| 6c (`-Manual`) | W16 | A tab attached to the session, closed: the session is `free` within 5 seconds | both |
| 7 | W17 | `end` returns once the shell is gone, `ls` shows it exited, `remove` | both |
| 8 (`-Manual`) | W16, W17 | The daemon started by `scryned start` in a new window; closing that window leaves it running | local |

`-Restart start` (W18) starts an isolated daemon with a session running
`ping -t`, records it in `$HOME\scryne-rows-restart.json`, and says what to
do next. `-Restart check`, after a sign-out or a restart, records whether
the daemon survived and the session's state, checks that nothing started
a daemon by itself, requires `lost` after a restart, resumes a lost
session, and removes everything.

`-Prereqs` (W01) starts no daemon. It checks Windows 11, Windows PowerShell
5.1, Windows Terminal, the binaries' SHA-256, Git, Microsoft Edit, Claude
Code, the OpenSSH Client and an SSH key, and with `-SshHost` each host's
side (the key accepted, the host key known, `~/scryne-bin/scry`,
`~/scryne-bin/scryned` and OpenSSL there). It says how to install anything
missing and writes `scryne-prereqs-<time>.log`. It cannot check that
`claude` is signed in.

## By hand

What spec 014's developer observations, H21–H26 spec 022's and H27–H28 spec 023's, ask that no test reaches: a
particular terminal emulator's keys, mouse or graphics, the desktop, a real
agent, or a judgment by eye. The rest of that list are tests (`tests/tui.rs`,
`tests/platform.rs`) or tasks of specs 016, 018 and 020; [plan
015](../specs/015-groundwork-plan.md) Phase 08 maps all 39. Judge the
visual rows on [the review page](#review-captures) first, then in a real
terminal. Record each as passed, failed or deferred, with the terminal and
platform, in the daily-use hand testing.

| Row | Check | Where | Why no test reaches it | Tests and captures |
| --- | --- | --- | --- | --- |
| H1 | Ctrl+K, F1, Ctrl+Shift+P, Shift+F10, F6 and right-click reach `scry tui` (walkthrough 3.2, 3.4) | Each terminal used, and tmux | What a terminal sends for a key or a click is its own; the suite sends xterm's bytes | `tui::the_named_keys_reach_their_commands`, `tui::a_right_click_selects_the_row_and_opens_its_context_menu` |
| H2 | Show in file manager selects the item; Open uses the default app (4.4) | macOS Finder, Windows Explorer, a Linux desktop | It needs a desktop session and the user's own opener, which tests never touch | Each platform's command and executable rules: `opener.rs` in `scryned`; the seam: `scryned/tests/host.rs`; the real opener on CI's macOS and Windows runners (`SCRYNE_TEST_REAL_OPENER`) |
| H3 | Copy reaches the clipboard, locally and over SSH (4.4) | Each OS; over SSH, each terminal | The system clipboard is the user's own; over SSH the terminal decides what OSC 52 does | The route chosen: `host.rs` in `scry` |
| H4 | A real agent CLI works in a panel, Ctrl+K Ctrl+K included (4.2) | Any terminal, with Claude Code or Codex signed in | It needs the developer's account | `tui::a_focused_terminal_takes_ctrl_c_f1_and_ctrl_q_and_ctrl_k_twice_sends_one_ctrl_k` |
| H5 | The copy dialog's text is selected with the terminal's own mouse (4.4) | tmux without `set-clipboard on`, GNU screen, the Linux console | The selection is the multiplexer's or the console's | `tui::the_copy_dialog_lets_go_of_the_mouse_while_it_is_open` |
| H6 | Images and diagrams are readable; About names the protocol detected (5.1) | A Kitty-protocol terminal (kitty, Ghostty), a Sixel one (foot, WezTerm), a plain one | The daemon's terminal draws no pictures, so tests see half blocks (with truecolor) or text only | Capture `05-about`; `docview/tests.rs` in `scry` |
| H7 | Graphics detection neither delays the first screen noticeably nor leaks its replies as typed input (1, 5.1) | Each terminal, and under tmux | The replies are the terminal emulator's | `tui::the_first_screen_shows_both_workspaces_and_their_projects`, against the daemon's terminal |
| H8 | Fallback reasons cut, not wrapped, at a narrow column: acceptable? (5.1) | The review page | A visual judgment | Capture `13-narrow-column` |
| H9 | Typing feel in Source; Ctrl+S, Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z arrive (6.1) | Each terminal; tmux and XON/XOFF may take Ctrl+S | Key delivery and feel are the terminal's | `tui::undo_and_redo_keys_reach_source`, `tui::a_file_opens_and_typed_and_pasted_edits_save_to_disk` |
| H10 | A comment typed in Edit, what is open there and Review's three columns read well, narrow too (6.1, 6.2) | The review page | A visual judgment | Captures `11-comment-and-review`, `13-narrow-column`, `46-edit` |
| H11 | After a save, the document's own write shows "Newer version available" briefly: noise? (6.1) | Any terminal | A judgment of a moment no still capture holds | `docview/tests.rs` in `scry` |
| H12 | Typing in a Markdown document of several MiB stays responsive in Edit (6.3) | Each machine used | A feel; a CI runner's timing is not the user's | `docview::tests::speed::a_typed_character_in_a_document_of_5000_lines_is_drawn_within_30_ms`; render jobs' bounds: `render.rs`, both in `scry` |
| H13 | Compact summaries are understandable without a glyph legend (2.1) | The review page, then the sandbox | A visual judgment | Capture `01-first-screen` |
| H14 | Long reasons and key lists in the palette and Keyboard shortcuts are readable (3.2) | The review page | A visual judgment | Captures `02-palette`, `10-keyboard-shortcuts` |
| H15 | Side-by-side file and agent work in each layout, with Focus mode, is readable and discoverable (3.1, 3.3, 5.3) | Any terminal, real sessions | A judgment against real agents | `tui::a_restart_restores_the_layout_a_moved_tab_and_keeps_a_closed_tab_closed`; layout tests in `scry` |
| H16 | Ctrl+P reaches the palette; Backspace past `>` into Find file and `>` back read clearly (3.2, 6.4) | Each terminal, Ghostty included | Delivery is the terminal's; reading is a judgment | `tui::backspace_past_the_palettes_prompt_finds_files_and_a_typed_prompt_returns_to_commands`; capture `02-palette` |
| H17 | The presentation row's `Edit │ Source │ Diff` reads as a control; a segment lights under the pointer only where pointer motion is reported (5.1, 12.3) | tmux, a remote desktop | Pointer motion is the terminal's or the remote desktop's | Captures `06-document`, `08-hover`, `18-tab-strip` |
| H18 | Rust and Python highlighting reads well in each theme, and in `terminal` in the terminal's own colours (5.5, 11) | Each terminal's palette | Under `terminal` the captures record colour indices, not the terminal's colours | Capture `12-highlighting` (four themes); `highlight.rs` in `scry` |
| H19 | Keyboard disambiguation: `python3 -I scripts/keyprobe.py --kitty`, then `scry tui`; Ctrl+Shift+Z redoes and Ctrl+Shift+P opens the palette where delivered; no start-up delay beyond the one query's deadline; the shell's keys are normal after quitting; `[keyboard] disambiguate = false` turns it off (3.2, 6.1) | Ghostty, kitty, foot, GNOME Terminal, tmux with `extended-keys` on | The daemon's terminal keeps no kitty keyboard flags; each emulator answers the push its own way | The disambiguated bytes: `tui::the_named_keys_reach_their_commands`, `tui::undo_and_redo_keys_reach_source`; push and pop: `scry`'s `tui` tests, `getting_started::the_keyboard_flags_are_pushed_only_with_the_protocol_and_the_setting` |
| H20 | The terminal history view's feel: Ctrl+K a h, the wheel, PageUp/PageDown, arrows, Ctrl+Home/End; Esc and typing return; the `History view` mark is noticed (4.2) | Ghostty, which keeps Shift+PageUp | Ghostty's own keys and a feel | `tui::history_scrolls_back_to_the_first_rows_and_typing_or_esc_goes_live` |
| H21 | Install and update with a real release build: `scripts/install.sh` (macOS, Linux) and `install.ps1` (Windows) into the default `~/.local/bin`, then again with agents running; `scry daemon retire` after a note (walkthrough 17.1, 17.2) | Each owner machine | A release build takes minutes, and the default prefix and running sessions are the developer's own | `tests/install.rs` with `--bin`; the release build in walkthrough 17.1 |
| H22 | After a reboot and a login, the daemon `scryned service install` set up runs and `scry` connects: systemd with and without linger, launchd, the Windows logon task, and the `Run` value as a standard user (17.3) | Ubuntu, both Macs, Windows | CI never logs in again, and its Windows account is an administrator | `scryned/tests/service.rs`; the real service on CI's runners (`SCRYNE_TEST_REAL_SERVICE`) |
| H23 | No keyboard notice in a terminal with the protocol; the notice once in one without; Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter arrive; Alt+Shift with punctuation reaches an agent shifted (17.4, 17.5) | Ghostty, kitty, WezTerm, iTerm2; GNOME Terminal or Terminal.app; tmux with `extended-keys on` | The daemon's terminal answers no keyboard query; each emulator answers its own way | `getting_started::the_keyboard_notice_shows_once_per_terminal_program`, `getting_started::the_keyboard_flags_are_pushed_only_with_the_protocol_and_the_setting`; captures `41-first-start`, `43-help` |
| H24 | The image check's picture shows, or its absence is told right, and it clears when the dialog closes (17.4) | Each terminal above; tmux with `allow-passthrough on` | Whether a picture shows is a visual judgment of the terminal's graphics | `getting_started::the_image_checks_no_turns_images_off_until_about_turns_them_on`; capture `41-first-start` |
| H25 | The 022 captures read well against the mockup in each theme | The review page | A visual judgment | Captures `41-first-start`, `42-starting`, `43-help`, `44-detect` |
| H26 | Follow [getting started](getting-started.md) from a fresh checkout to agents on your own projects, local and over SSH between machines (17.7) | Each owner machine | Real hosts, keys, networks and projects | `tests/docs.rs`; walkthrough 17.7 in the sandbox |
| H27 | A PDF's first page and a video's frame show in Preview, fitted above their details (walkthrough 18.4) | Kitty, iTerm2, WezTerm, Windows Terminal | Graphics protocols are drawn by the terminal emulator | `previews::a_pdf_a_video_and_audio_open_in_preview_on_a_temporary_daemon` (half blocks); capture `45-previews` |
| H28 | The 023 captures match the Values table of [spec 023](../specs/023-previews-spec.md) in each theme | The review page | A visual judgment | Capture `45-previews` |
| H29 | Moving through a real questions file is not distracting as lines open and close (6.1) | Any terminal, a real document | A visual judgment of movement no still capture holds | `docview::tests::edit::opening_and_closing_keep_the_cursors_row_and_the_text_above_it` in `scry`; capture `46-edit` |

Some observations that are tests now also asked a question; they wait here
for the developer's answer:

- Quitting from a focused terminal is Ctrl+K f q: is that discoverable
  enough? (`tui::a_focused_terminal_takes_ctrl_c_f1_and_ctrl_q_and_ctrl_k_twice_sends_one_ctrl_k`)
- Go to attention focuses the panel with nothing selected: Enter opens
  nothing and says nothing, Dismiss attention says "select an agent or
  shell first", until ↓ or a click. Acceptable?
  (`tui::go_to_attention_focuses_the_panel_with_nothing_selected_until_down`)
- Right-click moves focus to the clicked panel before its menu opens: does
  that feel right? (`tui::a_right_click_on_a_task_in_edit_focuses_documents_and_toggles_that_task`)
- Are `Listing…` and `searching names…` noticed in a large tree?
  (`tui::a_large_folder_lists_its_first_2000_entries_and_find_file_reaches_the_rest`)
- Do compact collapse and its restoration read well?
  (`tui::a_resize_redraws_at_each_size_collapsing_when_narrow`)

## Phase 14: platform acceptance

Spec 013 R5.1 needs every 012 matrix row owned by the daemon, a route
adapter or the CLI to pass on Linux x86-64 and arm64 and on macOS; R5.2
needs a written manual test on native Windows. CI runs the integration
suite on `ubuntu-latest`, `macos-latest` and `windows-latest`. What is
left runs on the owner's machines:

| Host | Automated cells | Rows script | By hand |
| --- | --- | --- | --- |
| Mac mini | `cargo test --workspace` on the Mac; `rows.sh` section 1 | `rows.sh`: local, `--ssh` to Ubuntu, `--podman`, `--restart` (with `--launchd`) | Live programs and sleep, as the script prompts |
| MacBook Air (optional) | `cargo test --workspace` on the laptop | `rows.sh`: local, `--ssh` to Ubuntu | [Laptop sleep](#macbook-air-optional): lid closed, on battery |
| Linux arm64 (Podman on the Mac mini) | `scripts/linux-in-container.sh --test` | `rows.sh --podman` | Container recreation |
| Windows | CI; `rows.ps1` section 1 | `rows.ps1`: local, `-SshHost` to Ubuntu and the Mac, `-Restart`, `-Prereqs` | [The manual test](#windows-manual-test): what the script prompts for, and W21 |
| Ubuntu x86-64 | CI and this machine | `rows.sh --restart` | [Reboot, sign-out and systemd](#ubuntu-reboot-sign-out-and-systemd) |

Write down the commit and the binaries' `sha256` lines (the logs print
them) for every run. A row you do not run is an evidence gap: mark it so in
[the results](#phase-14-results); never leave it blank.

### macOS rows

On the Mac mini, with the Mac binaries in `scryne-bin` ([Get the
binaries](#get-the-binaries)) and the repository checked out. First install
the agent CLI if it is not there: Claude Code, `curl -fsSL
https://claude.ai/install.sh | bash`, then `claude` once in a normal
terminal to sign in. `vim` and `less` come with macOS. Below, `rows.sh` is
`app/integration-tests/platform/rows.sh`.

**M1. Automated cells on APFS.** `cd app && cargo test --workspace
--no-fail-fast 2>&1 | tee ../scryne-tests-$(date +%Y%m%d-%H%M%S).log`.
Expect every suite `ok`; the SSH route test runs against a throwaway
`sshd`, and the container tests say they are skipped. `rows.sh` section 1
runs the integration suite again against `scryne-bin`.

**M2. Smoke.** Its checks are integration tests, which M1 runs; its
manual checks (colour, a full-screen program, resizing) are `rows.sh`
section 7, in M5.

**M3–M6. Local rows.** `rows.sh --manual scryne-bin`. Expect `RESULT
PASSED`. M3 is sections 1, 2, 4 and 9; M4 (crash, stop and retire) is in
the suite (`tests/lifecycle.rs`), so section 1; M5 is section 7 and M6
section 8. For M6, check that the Mac really slept: `pmset -g log | grep
-E 'Entering Sleep|Wake from' | tail -3` shows a sleep between the start of
section 8 and the `awake at` time in the log.

**M7, M8. Mac → Ubuntu over SSH.** On Ubuntu, put Linux `scry` and
`scryned` together in `~/scryne-bin` (the `scryne-ubuntu-latest` CI
artifact, or `cargo build --release --bins` there). By hand, once: give
the Mac a key Ubuntu accepts (an agent, or a key without a passphrase,
since the 10 s connect bound includes SSH authentication) and accept
Ubuntu's host key with `ssh dev@ubuntu true`. Then `rows.sh --manual
--skip-suite --ssh dev@ubuntu --remote-scry /home/dev/scryne-bin/scry
scryne-bin`. Expect `RESULT PASSED`, with section 6 saying
`case-sensitive`. M8 is sections 7 and 8: `vim` and `less` on Ubuntu,
and sleep against a daemon that stays awake, which closes the silent
connection after 30 seconds, so the attach has ended with exit 1 and a new
attach works.

**M9. Mac → Podman on the Mac.** [Linux arm64](#linux-arm64-rows) L3 and
L4 are this row.

**M10. Reboot.** `rows.sh --restart start scryne-bin`, then Apple menu >
Restart, log in, and `rows.sh --restart check scryne-bin`. Expect `RESULT
PASSED`: nothing started a daemon by itself, the daemon from before is
gone, the session `lost` and resumed.

**M11. Sign-out.** `rows.sh --restart start scryne-bin` from Terminal,
Apple menu > Log Out, log in, and `rows.sh --restart check scryne-bin`.
Nothing promises survival here: `lost` with a new daemon, or `running`
with the old one, are results to record, not failures; anything else
fails.

**M12. launchd user agent.** `rows.sh --restart start --launchd
scryne-bin`: launchd starts the daemon (`launchctl print` shows `state =
running`) and the session runs on it. Log out and in, and `rows.sh
--restart check scryne-bin`; record whether launchd started the daemon
again at login and the session's state (the agent belongs to the login
session, so `lost` is expected). Then the same pair around a reboot. Each
check removes the agent.

**M13. Case-sensitive APFS (optional).** `hdiutil create -size 200m -fs
"Case-sensitive APFS" -volname scryne-cs ~/scryne-cs.dmg && hdiutil attach
~/scryne-cs.dmg`, then `rows.sh --skip-suite --dir /Volumes/scryne-cs
scryne-bin`. Expect section 6 to say `case-sensitive`. Afterwards
`hdiutil detach /Volumes/scryne-cs && rm ~/scryne-cs.dmg`.

### MacBook Air (optional)

The Air runs the same macOS on the same architecture as the Mac mini, so
most rows would repeat the mini's results. It is worth running for what a
laptop does differently, and 013 does not wait for it: a step not run here
is recorded as an evidence gap.

- **Sleep.** Closing the lid is its own path into sleep. On battery a
  laptop drops into standby after a while, which the mini (`standby 0`)
  never does, and Wi-Fi is off while it sleeps.
- **Slower hardware.** Fewer cores and thermal throttling show up timing
  bounds that the mini meets easily (the 10 s connect, the 25 s wake).
- **A work-managed machine.** Device management, security software or
  Gatekeeper rules may block unsigned binaries, a listening `scryned` or
  Keychain access. Check your employer's rules before running unsigned
  code, and record whatever is blocked as the result.

Set up as for the Mac mini: binaries from the same commit, built there
with `cd app && cargo build --release --bins`, Claude Code installed and
signed in, and an SSH key Ubuntu accepts, as for M7.

**A1. Automated cells.** As M1.

**A2. Smoke.** As M2.

**A3. Local rows, Sleep.** `rows.sh --manual <bin>`, on AC power, with
section 8 put to sleep from Apple menu > Sleep. This covers M3–M6 on the
laptop. Expect `RESULT PASSED`.

**A4. Local rows, lid closed.** Run the rows again on battery, with
`--skip-suite`. Answer `s` to each section 7 check, and in section 8 close
the lid for at least 30 minutes instead of Sleep. Check with `pmset -g log
| grep -E 'Entering Sleep|Wake from|Standby' | tail -5` that the laptop
slept, and record whether it reached standby.

**A5. Rows to Ubuntu over SSH, lid closed.** As M7 and M8, with section 8
done by closing the lid on battery for at least 30 minutes. Expect the
attach to have ended with exit 1 and a new attach to work. Record whether
it woke on the same Wi-Fi network.

M9–M13 (Podman, reboot, sign-out, launchd, case-sensitive APFS) are not
repeated on the Air: they are recorded as `not run: gap`, covered on the
Mac mini.

### Linux arm64 rows

CI builds no Linux arm64 binaries. On the Mac mini, Podman's machine is
Linux arm64, so the binaries are built, and the tests run, in a container
there. First Podman: `brew install podman`, then `podman machine init
--cpus 6 --memory 8192 --disk-size 60 && podman machine start` (for an
existing machine: `podman machine stop`, `podman machine set --cpus 6
--memory 8192`, start). `podman info --format '{{.Host.Arch}}'` prints
`arm64`.

**L1. Automated cells.** `scripts/linux-in-container.sh --test linux-arm64
2>&1 | tee scryne-arm64-tests-$(date +%Y%m%d-%H%M%S).log`. It copies
`app/` and `docs/` into a `rust:1` container, runs `cargo test --workspace`
and `cargo build --release --bins` as an ordinary user, and puts `scry` and
`scryned` in `linux-arm64/`. Expect `host: Linux ... aarch64` at the top
and every suite `ok`. The image has no `sshd` and no container engine, so
those route tests skip; L3 and L4 cover the routes.

**L2. The daemon.** `scripts/scryned-container.sh --bin linux-arm64
--publish 127.0.0.1:7701 scryne-arm64`, then, for the live programs and
Git, `podman exec scryne-arm64 sh -c 'apt-get update && apt-get install -y
--no-install-recommends git vim less'`. Expect `podman exec scryne-arm64
uname -m` to print `aarch64` and `podman exec scryne-arm64
/opt/scryne/scryned version` its version.

**L3, L5. Rows through the exec bridge.** `rows.sh --manual --skip-suite
--podman scryne-arm64 scryne-bin`. Expect `RESULT PASSED`, section 3's
modes the container user's (`root`) and section 6 `case-sensitive`. L5 is
section 7: `vim` and `less` run in the container; answer `s` for the agent
unless you installed one there (`apt-get install -y nodejs npm && npm
install -g @anthropic-ai/claude-code`, which then needs signing in).
Answer `n` to the sleep check, which M8 covers.

**L4. Rows through the published port.** `rows.sh --skip-suite --podman
scryne-arm64 --published 127.0.0.1:7701 scryne-bin`. Expect `RESULT
PASSED`; section 5 does not run (no helper).

**L6. Container recreation**, with a throwaway client directory:

```sh
export SCRYNE_CLIENT_DIR=$(mktemp -d) SCRYNE_CREDENTIAL_STORE=file
scry login arm64 --podman scryne-arm64 --remote-scry /opt/scryne/scry
podman exec scryne-arm64 mkdir -p /root/recreate
scry root add /root/recreate
scry new --cwd /root/recreate -- /bin/sh -c 'while :; do date; sleep 5; done'
podman rm -f scryne-arm64
scripts/scryned-container.sh --bin linux-arm64 --publish 127.0.0.1:7701 scryne-arm64
scry ls
scry root list
```

Expect `scry ls` to answer without logging in again (workspace, token and
key live in the `scryne-arm64-state` volume), the session `lost` (the
container's processes went with it), nothing restarted, and the root
`missing` (the container's own files were not in the volume). Remove the
session and root, then `podman rm -f scryne-arm64 && podman volume rm
scryne-arm64-state`, and remove the `SCRYNE_CLIENT_DIR` directory.

**L7.** Reboot, sign-out and systemd do not apply to a container. Without
a native arm64 Linux host they are evidence gaps for arm64.

If a Linux x86-64 machine has to make the arm64 binaries instead, a cross
build works (`rustup target add aarch64-unknown-linux-gnu`, `sudo apt
install gcc-aarch64-linux-gnu`, then
`CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc cargo
build --release --bins --target aarch64-unknown-linux-gnu`), but it runs
no tests, and the binaries need a C library no newer than the container's
Debian. The in-container build has neither problem.

### Ubuntu: reboot, sign-out and systemd

A21 on Ubuntu x86-64, with `rows.sh --restart` (`rows.sh` is
`app/integration-tests/platform/rows.sh`) and the binaries in
`scryne-bin`. `--restart start` records linger and logind's
`KillUserProcesses` (Ubuntu's default is `b false`). `scryned start` warns
about logout only when linger is off and `KillUserProcesses` is on.

**U1. Sign-out without linger.** `rows.sh --restart start scryne-bin` from
a desktop terminal, log out of the desktop and back in, then `rows.sh
--restart check scryne-bin`. Expect the session `running` with
`KillUserProcesses` off; record it either way.

**U2. systemd scope with linger**, which you turn on by hand (`loginctl
enable-linger`): `rows.sh --restart start scryne-bin` checks that the
daemon runs in a `run-*.scope` under `user@`. Log out and in, and
`rows.sh --restart check scryne-bin`; expect the session `running`. Turn
linger off again if it was off.

**U3. Reboot.** `rows.sh --restart start scryne-bin`, reboot, `rows.sh
--restart check scryne-bin`. Expect the session `lost`, the daemon from
before gone, and nothing restarted by itself.

### Windows manual test

Spec R5.2, on native Windows (WSL does not count), in Windows Terminal with
Windows PowerShell 5.1 unless a step says otherwise. Each step lists what to
expect; anything else is a failure to record with what was seen. Use the
same commit as the other hosts.

[`rows.ps1`](#rowsps1) runs these: W01 (`-Prereqs`); the suite, which
checks what W03–W09, W11, W12, W14–W17 and W22 can check without a person,
in section 1; what needs a person in W02, W07, W10, W11, W13 and W16 with
`-Manual`; W19 and W20 with `-SshHost`; and W18 with `-Restart`. Record its
logs in the results. The steps below say what each one checks, and are how
to run one by hand.

**W01. Install the prerequisites.**

- Windows 11; record `winver`'s version and build.
- `scry.exe` and `scryned.exe` in `$HOME\scryne-bin`: the
  `scryne-windows-latest` CI artifact, or a source build ([Get the
  binaries](#get-the-binaries)). Then, in each new window:
  `$env:Path = "$HOME\scryne-bin;$env:Path"; $T = "$HOME\scryne-manual"`.
- Git for Windows: `winget install --id Git.Git -e`. The agent CLI and the
  Git steps need it.
- Microsoft Edit, a terminal editor that waits until it is closed:
  `winget install --id Microsoft.Edit -e`. Check `edit --version`.
- The agent CLI, Claude Code: `irm https://claude.ai/install.ps1 | iex`,
  then a new window, `claude --version`, and `claude` once to sign in.
- OpenSSH Client: `Get-WindowsCapability -Online -Name OpenSSH.Client*`
  shows `Installed` (otherwise Settings > System > Optional features). By
  hand, for the SSH steps: a key the Ubuntu and Mac hosts accept, loaded in
  `ssh-agent` or without a passphrase, and each host key accepted once with
  `ssh dev@ubuntu exit` and `ssh dev@mac exit`. On the Mac, turn on Remote
  Login (System Settings > General > Sharing).
- On Ubuntu and the Mac: their own `scry` and `scryned` together in
  `~/scryne-bin`, and OpenSSL for the private WSS certificate (both have
  it).

Then, from the repository in Windows Terminal, check them:
`powershell -ExecutionPolicy Bypass -File
app\integration-tests\platform\rows.ps1 -Prereqs -SshHost
dev@ubuntu,dev@mac`. Expect `RESULT PASSED`. Without `-SshHost` it checks
only this machine.

**W02. Smoke.** Its checks are integration tests, which section 1 of
`rows.ps1` runs; its manual checks (colour, a full-screen program,
resizing) are section 6: `powershell -ExecutionPolicy Bypass -File
app\integration-tests\platform\rows.ps1 -Manual $HOME\scryne-bin`. Expect
`RESULT PASSED`.

**W03. Start the daemon.** `scryned version` prints its version.
`scryned start` prints `scryned started` and returns at once.
`Get-Process scryned` shows one process.

**W04. Connect.** `scryned token new --label windows-manual` prints an ID
and a secret. `scry login win`, and paste the secret at the prompt: it
prints `win`, a tab and the workspace ID. `cmdkey /list:win.scryne` shows
one entry. `scry version` shows `protocol 0.4` and the same workspace,
and the line `git` with the Git the daemon resolved and its version.

**W05. Descriptor protection (A05).** `icacls
"$env:LOCALAPPDATA\scryned\run\endpoint.json"` lists only your user, with
`(F)` and no `(I)`. After `icacls <that file> /grant "*S-1-1-0:(R)"`,
`scry ls` fails with exit 1 and `not trusted`; after `icacls <that file>
/remove "*S-1-1-0"`, `scry ls` works again.

**W06. Launch.** `New-Item -ItemType Directory -Force $T\work`. `scry root
add $T\work` prints the path without a `\\?\` prefix and `present`. `$S =
scry new --cwd $T\work '--' powershell.exe -NoLogo` (quote `'--'` so
PowerShell passes it) prints an ID; `scry ls` shows it `running` and `free`.

**W07. Type.** `scry attach $S`. Expect the prompt `PS
C:\Users\<you>\scryne-manual\work>`, and:

- `echo "scryne-$(6*7)"` prints `scryne-42`.
- `Write-Host red -ForegroundColor Red` prints red; Up arrow recalls the
  last command.
- `"héllo ✓ 日本"` prints those characters.
- `ping -t 127.0.0.1`, then Ctrl+C, stops it.
- Resizing the window redraws; `$Host.UI.RawUI.WindowSize` reports the new
  size.
- Ctrl+] returns to your prompt, `$LASTEXITCODE` is 0, and `scry ls` shows
  the session `running` and `free`.

**W08. cmd.exe.** `$C = scry new --cwd $T\work '--' cmd.exe`, `scry
attach $C`: `cd` prints `C:\Users\<you>\scryne-manual\work`, with no UNC
error. Ctrl+], then `scry end $C --rev <revision from scry ls>`.

**W09. Leave and come back.** In `scry attach $S`, type `Start-Sleep 5;
"back-$(1+1)"` and press Ctrl+] at once. After 10 seconds, `scry attach $S`
shows `back-2`.

**W10. Edit and save a file in the session.** In `scry attach $S`: `edit
notes.md` fills the window; type two lines, Ctrl+S saves, resizing the
window redraws, Ctrl+Q quits and the prompt returns intact. `Get-Content
notes.md` prints the two lines.

**W11. `scry edit` and conditional saves.** In your own window:

- `$env:EDITOR = "edit"`; `scry stat $T\work\notes.md` prints the revision,
  length, SHA-256, `text`, media type, encoding and line endings.
- `scry edit $T\work\notes.md` opens Edit on a copy; add a line, Ctrl+S,
  Ctrl+Q. Expect `<revision>` and `written`; `scry cat $T\work\notes.md`
  shows the line.
- `scry edit $T\work\notes.md` again; while Edit is open, in a second
  window `Add-Content $T\work\notes.md agent`; save and quit. Expect exit 1,
  both revisions, the two texts and `kept at <copy>`; the file still ends
  with `agent`.
- `Set-Content -Path $T\three.txt -Value three -NoNewline`; `scry put
  $T\work\notes.md --rev <revision from scry stat> --from $T\three.txt`
  prints `written`; the same command again fails with exit 1 and `it is
  now at`. Use `--from`: Windows PowerShell pipes text to a program with a
  byte-order mark and CRLF, and `put` saves what it is given.
- `scry watch $T\work\notes.md --count 1` prints `watching` and its ID;
  `Add-Content $T\work\notes.md more` in a second window makes it print a
  `changed` or `replaced` line and exit 0.

**W12. NTFS case aliases.** `Set-Content -Path $T\work\ReadMe.md -Value one
-NoNewline` (name the parameters: Windows PowerShell 5.1 binds positional
ones after `-NoNewline` the wrong way round and writes a file named `one`).
`scry stat $T\work\ReadMe.md` gives revision R. `scry locate
$T\work\README.MD` prints `<root>:/ReadMe.md` and R. `scry put
$T\work\readme.md --rev R --from $T\three.txt` prints `written`, and
`Get-ChildItem $T\work -Name` lists only `ReadMe.md` of the three
spellings. `scry put $T\work\README.md --create --from $T\three.txt` fails
with exit 1.

**W13. Run an agent CLI.** In `scry attach $S`: `claude` (if it is not
found, the daemon started before Claude Code was installed: stop it as in
W17 and start it again from a new window). Its interface
draws in the whole window and stays legible while you resize. Ask it to
list the files here; approve the command it asks to run; it answers. While
it waits for your approval, `scry inbox --all` in another window lists the
session; record its status and read columns. Ctrl+] while it is working,
then `scry attach $S`: its screen comes back. `/exit` returns to the
PowerShell prompt.

**W14. Attention.** In `scry attach $S`: `Start-Sleep 2; Write-Host
-NoNewline "$([char]27)]9;win-note$([char]7)"`, then Ctrl+] at once. After
3 seconds `scry inbox` lists `$S` `unread` with message `win-note`. `scry
read $S --rev <revision>` shows it `read`; `scry clear $S --rev <new
revision>` sets it `idle`, and `scry inbox` no longer lists it.

**W15. Git and search (A46).** In `$T\work`: `git init`, `git add
notes.md`, `git -c user.name=w -c user.email=w@example.invalid commit -m
win-commit`, `Add-Content notes.md change`. With the root ID from `scry
root list`: `scry git discover <root>` prints `found 1`; `scry git repos`
lists `$T\work`; with its ID, `scry git status <repo>` shows `notes.md`
modified, `scry git log <repo>` shows `win-commit`, and `scry git diff
<repo> $T\work\notes.md` shows `+change`. `scry search names notes --root
<root>` and `scry search text change --root <root>` find `notes.md`.

**W16. Clients and terminals that go away.** Attach to `$S` in a Windows
Terminal tab and close the tab. From another window, `scry ls` shows `$S`
`running`, and `free` within 5 seconds. Close the window that ran `scryned
start`: `Get-Process scryned` still shows the daemon. End `scry.exe` in Task
Manager during an attach: the session keeps running.

**W17. End and stop.** `scry end $S --rev <revision>` returns; `scry ls`
shows it `exited:<code>`; `scry remove $S --rev <revision>`. `scry daemon
inspect` gives the revision; `scry daemon stop --rev <revision> --session
<id>` for each running session prints `stopped`, and `Get-Process scryned`
finds none.

**W18. Sign-out and restart (A21).** `scryned start`, a session running
`ping -t 127.0.0.1`. Sign out and in: record `Get-Process scryned` and the
session's state in `scry ls` (`lost` with a new daemon is the expected
result for a daemon started from the signed-in session; record either
way). Restart Windows: the session is `lost`, no daemon runs until `scry`
starts one, and nothing restarted by itself. `scry resume <id>` starts a
new session; end and remove both. This row assumes no logon start:
`scryned service status` must say `scryned: not installed`, or else
`scryned service uninstall` first. With `scryned service install` a
daemon starts at each logon, from the Task Scheduler task `scryned`, or,
when Task Scheduler refuses a standard user, from the `scryned` value
under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`; spec 022's
developer testing checks those after a sign-in.

**W19. Windows → Ubuntu over SSH.** `ssh dev@ubuntu mkdir -p scryne-win`,
then:

- `scry login ubuntu --ssh dev@ubuntu --remote-scry
  /home/dev/scryne-bin/scry` prints `ubuntu` and the workspace; it is now
  the current profile.
- `scry root add scryne-win` fails with exit 2 (`relative`); `scry root add
  /home/dev/scryne-win` prints `present`. Paths are the daemon's, as typed.
- `$U = scry new --cwd /home/dev/scryne-win '--' /bin/bash -l`; `scry
  attach $U`: `uname -a` says Linux, `vim` draws the whole window and
  resizes, `less /etc/services` scrolls; Ctrl+].
- Route loss: during `scry attach $U`, from another window
  `Get-CimInstance Win32_Process -Filter "Name='ssh.exe'" | Where-Object
  CommandLine -like '*remote bridge*' | ForEach-Object { Stop-Process -Id
  $_.ProcessId }`. The attach ends with exit 1 (`the connection was
  lost`); `scry ls` shows `$U` running; a new attach works.
- Files: `scry put /home/dev/scryne-win/win.txt --create --from
  $T\three.txt` prints `created`; `scry put /home/dev/scryne-win/Win.txt
  --create --from $T\three.txt` prints `created` too (ext4 keeps case);
  `scry ls-files /home/dev/scryne-win` lists both; `scry edit
  /home/dev/scryne-win/win.txt` with Edit saves `written`.
- Clean up: end and remove `$U`, `scry root remove`, `scry token revoke`
  the token labelled `scry ubuntu` in `scry token list`, and `cmdkey
  /delete:ubuntu.scryne`.

**W20. Windows → Mac over SSH.** As W19 with `dev@mac`,
`/Users/dev/scryne-bin/scry`, `/Users/dev/scryne-win` and `/bin/zsh -l`.
`uname -a` says Darwin. The second `--create` (`Win.txt`) fails with exit
1, since APFS ignores case.

**W21. Windows → Ubuntu and Mac over private WSS.** On each host, a
separate daemon with a WSS listener, so your own is not restarted. On
Ubuntu (on the Mac the same, with its name):

```sh
mkdir -m 700 -p ~/scryne-wss/tls && cd ~/scryne-wss/tls
# A Tailscale certificate:  tailscale cert --cert-file node.pem --key-file node.key <node>.<tailnet>.ts.net
# or a throwaway CA, with the name or IP:<address> Windows reaches the host by:
openssl req -x509 -newkey rsa:2048 -nodes -days 7 -subj /CN=scryne-test-ca -keyout ca.key -out ca.pem
openssl req -newkey rsa:2048 -nodes -subj /CN=ubuntu.local -keyout node.key -out node.csr
printf 'subjectAltName=DNS:ubuntu.local\nextendedKeyUsage=serverAuth\n' > node.ext
openssl x509 -req -in node.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 7 -extfile node.ext -out node.pem
chmod 600 node.key ca.key
export PATH=~/scryne-bin:$PATH SCRYNED_STATE_DIR=~/scryne-wss/state SCRYNED_CONFIG=~/scryne-wss/settings.toml \
  SCRYNE_CLIENT_DIR=~/scryne-wss/client SCRYNE_CREDENTIAL_STORE=file
printf '[[listeners]]\naddress = "127.0.0.1:0"\n\n[[listeners]]\naddress = "0.0.0.0:7443"\ncertificateFile = '"'%s'"'\nkeyFile = '"'%s'"'\n' \
  ~/scryne-wss/tls/node.pem ~/scryne-wss/tls/node.key > ~/scryne-wss/settings.toml
scryned start
scryned token new --label host | tail -1 | scry login host   # prints host and the workspace ID
scryned token new --label windows                            # an ID, then the secret for Windows
mkdir -p ~/scryne-wss/work
openssl x509 -in node.pem -noout -pubkey | openssl pkey -pubin -outform DER | openssl dgst -sha256 | awk '{print $NF}'   # the pin
```

Let port 7443 in if a firewall is on (`sudo ufw allow 7443/tcp` by hand;
on the Mac, allow `scryned` when asked). On Windows, copy the CA (`scp
dev@ubuntu:scryne-wss/tls/ca.pem $T\ubuntu-ca.pem`), then:

- `scry login ubuntu-wss --url wss://ubuntu.local:7443/rpc --workspace <id>
  --ca $T\ubuntu-ca.pem` (no `--ca` for a Tailscale certificate), and paste
  the secret: it prints `ubuntu-wss` and the workspace.
- Refused, each with exit 1 and no profile made: `--workspace
  wsElsewhere` (`serves workspace <id>`); the throwaway CA's certificate
  without `--ca` (`UnknownIssuer`); the host's IP address in the URL when
  the certificate names only the DNS name (`not valid for name`).
- `scry login ubuntu-pin --url wss://<address>:7443/rpc --workspace <id>
  --pin <hex>` works by address: a pin checks the key, not the name.
- With `scry use ubuntu-wss`: `scry root add /home/dev/scryne-wss/work`,
  `$P = scry new --cwd /home/dev/scryne-wss/work '--' /bin/bash -l`, `scry
  attach $P`, `uname -a`, Ctrl+].
- Route loss: during an attach, turn the network off for 40 seconds. The
  attach ends with exit 1; with the network back, `scry ls` shows `$P`
  running and a new attach works.
- Clean up: end and remove `$P`; `cmdkey /delete:ubuntu-wss.scryne` and
  `cmdkey /delete:ubuntu-pin.scryne`. On the host, with the exports above:
  `scry daemon inspect`, `scry daemon stop --rev <revision>` (with
  `--session` for any running), and `rm -rf ~/scryne-wss`.

Then the same against the Mac (`mac-wss`, `/Users/dev/scryne-wss/work`,
`/bin/zsh -l`).

**W22. Not covered above.** The suite tests on CI's Windows runner what
W01–W21 leave out: saves through junctions (A35), permission and sharing
failures (A30), and ending the daemon as Task Manager does, `daemon stop`
and `daemon retire` (A21). Still evidence gaps on Windows: sleep and wake
(A10), and a Linux client of a Windows daemon (the 012 platform table). Run
either by hand if you can and add a row.

## Recording a run

Fill in [Phase 14 results](#phase-14-results) below, one table per host,
with the result (`pass`, `fail`, or `not run: gap`) and the evidence (the
log's name and `RESULT` line, or what you saw), and put a one-line summary
per host in Phase 14's Evidence in the plan. Keep failing logs whole.

## Phase 14 results

Every row not run on a host is an evidence gap (spec R5.2); write `not
run: gap` and list it under the table, never leave it blank.

Runs recorded before spec 015 used `scripts/smoke.sh`, `smoke.ps1`,
`macos-rows.sh` and `windows-rows.ps1`, whose section numbers their
evidence gives. Their checks that need no person are now integration
tests, and the rest the rows scripts.

### Mac mini

Commit: `97d8430` · `scryned` sha256:
`86d261b437121f94a8e94134408be94598f91b48811b7be19b7ccd56ff9f4940` · `scry`
sha256: `8ac8989ad84075fca02a8d82fbb296e394ca2fe2428a2b9fc7de573710a31243`
· macOS: 27.0.1 (26A434), Mac16,10, arm64 · rustc 1.100.0 · local
`cargo build --release --bins`

| Step | Rows | Result | Evidence |
| --- | --- | --- | --- |
| M1 `cargo test --workspace` | Automated cells on APFS | pass | `scryne-tests-20261127-200503.log`: 351 passed, 0 failed. Podman was installed, so the Podman route test ran and passed rather than skipping |
| M2 `smoke.sh --manual` | A03, A19 shell | pass | `scryne-smoke-20261127-200605.log`: `RESULT PASSED (21 checks)` |
| M3 rows local, sections 1–9, 12 | A03, A05, A07, A19, A20, A22–A26, A30, A35, A46 | pass | `scryne-rows-local-20261127-200807.log`: `RESULT PASSED (92 checks, 1 skipped)`; the skip is route loss (no helper locally); section 8 `ignores-case` |
| M4 rows local, section 13 | A21 crash, stop, retire | pass | Same log, every section 13 check passed |
| M5 rows local, section 10 | A19 vim, less, agent, resize | pass | Same log: colour, vim, less, Claude Code, resize, Unicode; `ls /etc` aligned before and after a resize |
| M6 rows local, section 11 | A10 sleep and wake | pass | Same log; `pmset -g log`: Apple menu > Sleep at 20:12:07, power-button wake at 20:28:44, Enter at 20:29:11; all four checks passed |
| M7 rows `--ssh` Ubuntu | A03 Mac → Ubuntu SSH, A10 helper loss, ext4 files, A46 | pass | `scryne-rows-ssh-20261127-212821.log` against `res@archology` (Ubuntu 26.04.1 LTS, Linux 7.0.0-44, x86-64; `scryned` sha256 `edefa43b916e7ee8dd776dd09e7564c5f8a296d31200aad32ef7159954ed298c`, `scry` `665fefb883001180f1e6d8a1faa40e6f11832c60830e2a57ceae8df110e906fc`, built there at `fef8e25`): `RESULT PASSED (69 checks, 2 skipped)`; skips are unsafe descriptors and section 13 (local only); killing `ssh` ended the attach with `the connection was lost` and a new attach worked; section 8 `case-sensitive` |
| M8 rows `--ssh` Ubuntu, sections 10, 11 | A19 over SSH, A10 sleep against an awake daemon | pass | Same log: colour, vim, less, Claude Code, resize, Unicode on archology; `pmset -g log`: Sleep at 21:32:10, power-button wake at 22:13:33, Enter at 22:13:54; the attach had ended with exit 1 (`Ping unanswered`), the session survived and a new attach took typing |
| M9 rows `--podman` (arm64 L3, L4) | A03 Mac → Podman on the Mac | pass | [Linux arm64](#linux-arm64-podman-on-the-mac-mini) L3 and L4 |
| M10 Reboot | A21 | pending | |
| M11 Sign-out | A21 | pending | |
| M12 launchd user agent | A21 | pending | |
| M13 Case-sensitive APFS (optional) | A24 aliases | pending | |

Gaps: none yet; M10–M13 are still to run.

Earlier runs at `e02c20e`, before the tab fix, are kept as evidence:
`scryne-smoke-20261127-115653.log` passed (21 checks);
`scryne-tests-20261127-150311.log` failed one test,
`ending_reaches_every_process_the_session_started` (`killpg` returned
`EPERM`; 25 reruns passed; fixed since, see the plan).
`scryne-rows-local-20261127-120023.log` and
`scryne-rows-local-20261127-121159.log` passed, but the first run's sleep
check had no sleep in `pmset -g log`, and `ls` columns in sessions were
garbled by the tab bug fixed in `97d8430` (seen in the Linux arm64 rows).

### MacBook Air (optional)

Commit: — · `scryned` sha256: — · `scry` sha256: — · macOS: — · managed: —

| Step | Rows | Result | Evidence |
| --- | --- | --- | --- |
| A1 `cargo test --workspace` | Automated cells on slower hardware | | |
| A2 Smoke: the suite and `rows.sh` section 7 | A03, A19 shell | | |
| A3 rows local, Sleep on AC | A03, A05, A07, A10, A19–A26, A30, A35, A46, A21 crash | | |
| A4 rows local, lid closed on battery | A10 laptop sleep, standby | | |
| A5 rows `--ssh` Ubuntu, lid closed on battery | A03, A10 sleep against an awake daemon | | |
| M9–M13 Podman, reboot, sign-out, launchd, case-sensitive APFS | A03, A21, A24 aliases | not run: gap | Covered on the Mac mini; same macOS |

Gaps: M9–M13 by design. A1–A5 are gaps for as long as the Air is not run;
013 can close without them.

### Linux arm64 (Podman on the Mac mini)

Commit: `97d8430` · `scryned` sha256:
`5f4588cf17cd8005000ab41beebdab26e17f80c0294ef9b73e9afd90f3d5dcc8` · `scry`
sha256: `ddad5219c5751aab22250485bef9d8ec2c870549d1c2d7162476787272e8f515`
· image: `rust:1` (rustc 1.100.0), `debian:stable-slim` (Debian 13 trixie) ·
host kernel `Linux 7.2.11-300.fc45.aarch64` (Podman 6.2 machine, rootless)

| Step | Rows | Result | Evidence |
| --- | --- | --- | --- |
| L1 `linux-in-container.sh --test` | Automated cells on Linux arm64 | pass | `scryne-arm64-tests-20261127-182211.log`: `host: Linux ... aarch64`, 354 passed, 0 failed. Its final copy failed because the old daemon container held `scryned` open; `scryne-arm64-build-20261127-182812.log` rebuilt the binaries above |
| L2 Daemon container: `uname -m`, `scryned version` | Native arm64 execution | pass | `aarch64`, `scryned 0.0.0 (build dev)`; `/opt/scryne/scryned` in the container has the sha256 above |
| L3 rows `--podman` | A03, A05 modes, A07, A10 helper loss, A19, A20, A22–A26, A35, A46 | pass | `scryne-rows-podman-20261127-195414.log`: `RESULT PASSED (67 checks, 3 skipped)`; skips: unsafe descriptors and section 13 (local only), read-only directory (root); section 8 `case-sensitive` |
| L4 rows `--podman --published` | A03 published port | pass | `scryne-rows-podman-20261127-200131.log`: `RESULT PASSED (54 checks, 4 skipped)`; L3's skips plus route loss (no helper). Cleanup's revoke of its own token gave exit 3; the host listed it revoked |
| L5 rows `--podman`, section 10 | A19 vim, less; agent optional | pass | L3's log: colour, vim, less (`/var/lib/dpkg/status`: the slim image has no `/etc/services`), Claude Code installed in the container, resize, Unicode; `ls /etc` aligned. Its sleep check passed but slept only about 7 s, so it is not A10 evidence |
| L6 Container recreation | Container row of the 012 platform table | pass | No new login; both sessions `lost`; only `scryned serve` and its init running in the new container; root `missing` |
| L7 Reboot, sign-out, systemd | A21 | not run: gap | No native arm64 Linux host |

Gaps: L7, no native arm64 Linux host.

At `e02c20e`, L1 (`scryne-arm64-tests-20261127-150435.log`) passed 353
tests, and L3 (`scryne-rows-podman-20261127-150940.log`, 67 checks, 3
skipped) found the tab bug: `ls /etc` in section 10 shifted its columns and
kept stale characters. Fixed in `97d8430`.

### Windows

Commit: `c3543d3` · `scryned.exe` sha256:
`eaf08ae5d7569b3f51a031740022d1087772014605ddee2362157b3d0cd315d9` ·
`scry.exe` sha256:
`b1b8fb99e3a84b87a4ecaabef42a13b6e37536e540160cb854e65614229a6886` ·
Windows: 11 Pro 10.0.26200 (build 26200), x86-64, Windows PowerShell
5.1.26100.9444 · rustc 1.100.0 · local `cargo build --release --bins`

Fixed build, for the reruns: `c3543d3` with the Ctrl+C and `scry edit`
fixes (the commit that follows it) · `scryned.exe` sha256:
`0741286b44cc1f4f298b9e5045269c6c9861be0ad7b9b54d9a948c8f539d767b` ·
`scry.exe` sha256:
`4bbeec9bd5d06e1d13f26f7bf4d8fc33988a88bd0d4d2a035e83eaf2f05f8da5`. Its
automated smoke checks pass (`scryne-smoke-20261201-192024.log`: `RESULT
PASSED (18 checks)`); the rows below say which steps ran on it.

| Step | Covers | Result | Evidence |
| --- | --- | --- | --- |
| W01 Prerequisites installed | R5.2 | pass | `scryne-prereqs-20261201-183410.log`: `RESULT PASSED (12 checks)`, in Windows Terminal; Git 2.56.1, Edit 1.2.1, Claude Code 2.1.334, OpenSSH for Windows 9.5p2, a key in `ssh-agent`. Ubuntu host `res@tardis` (Ubuntu 26.04.1 LTS, Linux 7.0.0-44, x86-64) with CI's `scryne-ubuntu-latest` from `c3543d3` (run 46688120888): `scryned` sha256 `377019a4839b8034c6348a4bfd5db0ce0156c861684afa6e2fe270a510fddac2`, `scry` `9de9dfa950fb9bfc0e5c9da6f6b9ce073760b1ef35841e213cf65a2e1042f683`. Claude Code sign-in is not checked by the script |
| W02 `smoke.ps1 -Manual` | Start, connect, launch, type, resize, reattach, end | pass | `scryne-smoke-20261201-125119.log`: `RESULT PASSED (21 checks)`, colour, full screen (`edit`) and resize among them. On the fixed build: `scryne-smoke-20261201-193354.log`, `RESULT PASSED (21 checks)`, the same three manual checks passed |
| W03 Start the daemon | R5.2 | not run: gap | Covered by W02 (`scryne-smoke-20261201-125119.log`) section 1: `scryned version`; `scryned start` returned with `scryned started` |
| W04 Connect | A03, Credential Manager | not run: gap | Covered by W02 section 2: `scry login` stored the token in Credential Manager, `scry version` showed `protocol 0.2` and the workspace, and cleanup removed the entry |
| W05 Descriptor DACL | A05 | pass | `icacls` on `endpoint.json`: only `ARCHOLOGY-W\rsteh:(F)`, no `(I)`. After `/grant "*S-1-1-0:(R)"`, `scry ls` exit 1: `the daemon's descriptor is not trusted: ... is not safe storage: other users can use it`. After `/remove "*S-1-1-0"`, `scry ls` exit 0, session listed |
| W06 Launch | R5.2, A03 | not run: gap | Covered by W02 section 3: `root add` printed the path with no `\\?\` prefix and `present`; `new --cwd`; `ls` showed it `running` and `free` |
| W07 Type | R5.2, A19 shell | fail, then pass on the fixed build | `scryne-42`, Up arrow, `"héllo ✓ 日本"`, colour and resize as expected. Ctrl+C did not stop `ping -t 127.0.0.1`: `scryned start` launches the daemon with `CREATE_NEW_PROCESS_GROUP`, which disables Ctrl+C in it, and session processes inherit that. Fixed (see the plan); on the fixed build Ctrl+C typed in Windows Terminal stopped `ping -t` and the prompt returned |
| W08 cmd.exe | A19 | | |
| W09 Leave and come back | A03 | not run: gap | Covered by W02 section 5: output made while detached (`back-2`) shown on reattach |
| W10 Edit and save in the session | R5.2, A19 | not run: gap | Mostly covered by W02 section 6: `edit` drew full screen and quit, and resizing redrew. Saving from `edit` in a session was not checked; W11 saves with Edit through `scry edit` |
| W11 `scry edit`, `put --rev`, `watch` | R5.2, A24, A25, A26 | | |
| W12 NTFS case aliases | A24, A35 | | |
| W13 Agent CLI (Claude Code) | R5.2, A19 | | |
| W14 Attention | A20, A22 | | |
| W15 Git and search | A46 | | |
| W16 Clients and terminals that go away | A21 UI kill, Windows platform row | | |
| W17 End and stop | A03, A21 stop | not run: gap | Covered by W02 sections 7 and 8: `end` returned once the shell was gone, `ls` showed `exited`, `remove`, `daemon inspect` with no sessions, daemon stopped |
| W18 Sign-out and restart | A21 | | |
| W19 Windows → Ubuntu SSH | R5.2, A03, A10 helper loss | pass; its `scry edit` bug fixed and rerun | Against `res@tardis` (see W01), paths `/home/res/...`. Login printed `ubuntu` and the workspace; `root add scryne-win` exit 2 (`is relative; give a remote daemon absolute paths`), `/home/res/scryne-win` `present`; session `bash -l`: `uname`, `vim`, `less`. Killing the `remote bridge` `ssh.exe` ended the attach with exit 1 (`the connection was lost`); `ls` showed it `running` and a new attach worked. `put --create` of `win.txt` then `Win.txt` both `created`, `ls-files` listed both. A short `scry edit` with Edit saved `written`. Bug: an edit left open more than 30 seconds lost the connection (`scry edit` blocks its runtime, so no pings; the daemon closes after 30 s) and the copy was kept; `ssh.exe` exiting then reset the console to code page 437, so Edit's box drawing turned to `ΓöÇ`; fixed (see the plan). On the fixed build, `scry edit` of `win.txt` left open more than 45 seconds kept clean box drawing and saved `written`, and a local `scry edit` of `$T\work\notes.md` left open as long also saved `written`. End, remove, `root remove`, `token revoke` of the in-use `scry ubuntu` token (exit 0) and `cmdkey /delete` done |
| W20 Windows → Mac SSH | R5.2, A03 | not run: gap | The same Windows client code as W19; the Mac side passed from the Mac mini (M3–M8), APFS case behaviour included |
| W21 Windows → Ubuntu and Mac private WSS | R5.2, A03 | not run: gap | `private_wss_trusts_a_local_ca_or_a_provisioned_pin` (`app/crates/scry/tests/routes.rs`) runs on CI's `windows-latest` against a local daemon: trust by CA file and by pin; another CA, a name the certificate does not cover, the wrong workspace and another key refused; a cut connection followed by a working one. Not covered on Windows: attaching over WSS (that part of the test is Unix-only), WSS across a real network, and losing the network |
| W22 Links, failures, sleep, kill and retire, Linux → Windows | A35, A30, A10, A21, cross-platform row | not run: gap | Unless run by hand |

Gaps: W03, W04, W06, W09 and W17, covered by W02; W10, covered by W02
except saving from `edit` in a session; W20, the same client code as W19;
W21, CA and pin trust covered by Windows CI but not WSS across a network;
W22, see that step.

### Ubuntu x86-64

Commit: — · Ubuntu: — · Linger: — · KillUserProcesses: —

| Step | Rows | Result | Evidence |
| --- | --- | --- | --- |
| U1 Sign-out without linger | A21 | | |
| U2 systemd scope with linger, sign-out | A21 | | |
| U3 Reboot | A21 | | |

Gaps: —
