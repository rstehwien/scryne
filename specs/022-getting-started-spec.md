# Spec 022-getting-started: installing, starting and first use on real projects

## Goal

A developer installs `scry` and `scryned` on Linux, macOS or Windows from
one command, starts the daemon on demand or at login, runs `scry` in a
recommended terminal, and is told once, at startup, what their terminal
cannot do. A getting-started guide takes them from nothing to agents working
on their own projects, local and remote. Nothing calls `scry tui` a
prototype.

## Versions

| What | Version | Defined in |
| --- | --- | --- |
| Protocol | `MAJOR.MINOR` | `VERSION` in `app/crates/scryne-protocol/src/types.rs` |
| `scryned` | The protocol's `MAJOR.MINOR`, then its own `PATCH`; 0.3.0 for protocol 0.3 | `app/crates/scryned/Cargo.toml` |
| `scry` | Its own semver from 0.1.0, independent of the protocol and `scryned` | `app/crates/scry/Cargo.toml` |
| Library crates | `0.0.0` | Their own `Cargo.toml` |

1. `scry --version`, `scry version` and `scryned version` print the
   program's version with the protocol version it speaks. `scry version`
   also shows the daemon's version and protocol version, and says when the
   protocol versions differ. It compares the `scryned` in its own directory
   with the daemon only when it connected through a profile with the local
   route. With no profile it reads only this machine's daemon descriptor,
   so it names a protocol mismatch but not an older `scryned` of the same
   protocol; through a remote route it reads nothing on this machine.

## Install

1. `scripts/install.sh` (Linux, macOS) and `scripts/install.ps1` (Windows)
   build both programs, or the one `--only` names, in release mode from the
   checkout and install them into a prefix, `~/.local/bin` by default, `--prefix` otherwise.
   They print the installed versions and protocol version, and say when the
   prefix is not on `PATH`. An install replaces the previous `scry` and
   `scryned` and keeps no older copies, except that `install.ps1` renames a
   running `scry.exe` or `scryned.exe` to `*.old` beside it, installs the
   new one and says so; the next install deletes each `*.old` file once
   nothing runs it.
2. A running daemon older than the installed `scryned` keeps running with
   its sessions. The scripts run the newly installed `scry version` and
   repeat its notes. When both speak the same protocol version, `scry
   version` says a newer `scryned` is installed and names `scry daemon
   retire`, which lets the daemon exit once its sessions end.
3. When the running daemon's protocol version differs from the new
   `scry`'s, `scry version` says that the new `scry` cannot reach it and
   names `scry daemon retire` and `scry daemon stop`, which ends its
   sessions now.

## Starting the daemon

1. `scryned service install` sets up a per-user start of `scryned` at
   login: a systemd user unit on Linux and a launchd agent on macOS, each
   running `scryned serve` in the foreground and restarting it on failure.
   The definition carries `SCRYNED_STATE_DIR`, `SCRYNED_CONFIG` and
   `SCRYNED_RUNTIME_DIR` when they are set at install. `install` starts the
   service now unless a daemon already answers, and then says the service
   takes over at the next login. `scryned service uninstall` removes it and
   `scryned service status` reports it. On Linux, when linger is off,
   `install` suggests `loginctl enable-linger` and does not run it.
2. On Windows, `install` registers a Task Scheduler task for the current
   user, triggered at their logon, running `scryned start` at normal rights
   only while they are logged on. When registering it needs administrator
   rights, `install` writes a `scryned start` value under
   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` instead. `install`
   runs `scryned start` once. Neither restarts a failed daemon.
3. When the local connection profile's daemon does not answer at a
   `scry tui` run's first connection attempt or at Reconnect, `scry tui`
   starts it as `scry login` does, says so in the status line, and
   connects. Retries after a lost connection never start it, and it never
   starts a daemon for a remote route.
4. With no connection profile, the empty state offers Connect to this
   machine beside Add workspace… when a daemon on this machine answers or
   `scryned` is installed beside `scry`.
5. When standard input and output are both terminals, `scry` with no
   command runs `scry tui`, `--connection` included; otherwise it prints the
   help and exits 2. `scry --help` and `scry help` print the help.

## Terminal checks

1. The startup query has one 1 s deadline for both of its questions. The
   graphics query runs first; right after it, `scry` writes `CSI ? u` and
   `CSI c` together and reads to the Device Attributes reply within what is
   left of the deadline. A `CSI ? flags u` reply before it means the kitty
   keyboard protocol is present. With images off, the keyboard query has
   the whole second. On Windows, `scry` sends no keyboard query, pushes no
   flags and shows no keyboard notice, and Keyboard shortcuts says
   Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter arrive.
2. When the protocol is missing, the status line shows, once per terminal
   program, keyed by `TERM_PROGRAM` or by `TERM` when that is unset, the
   notice "This terminal cannot send Ctrl+Shift+P/Z/F or Shift+Enter · see
   About". About and Keyboard shortcuts list those keys with their
   alternatives and the recommended terminals. Scry runs either way.
3. With the protocol, Scry pushes `REPORT_ALTERNATE_KEYS` with
   `DISAMBIGUATE_ESCAPE_CODES`, so Alt+Shift with punctuation reaches
   programs in terminal views shifted, and pops both on exit.
   `[keyboard] disambiguate = false` turns off both flags.
4. Without the protocol, Ctrl+Shift+Z undoes as Ctrl+Z does and Ctrl+Y
   redoes; Keyboard shortcuts says which keys a terminal such as Ghostty
   keeps for itself (Ctrl+Shift+P, Ctrl+Shift+F, Shift+PageUp and PageDown)
   and the alternative for each.
5. The first-start check draws, beside the glyph samples, a small image with
   the detected graphics protocol and asks whether it shows. No sets
   `[documents] inline-graphics = false`, which About and the setting can undo.

## Documentation

1. The README says `scry` to start. It and `scry tui --help` name the
   recommended setup: Ghostty,
   kitty, WezTerm or iTerm2, a Nerd Font such as `JetBrainsMono Nerd Font
   Mono`, and the tmux settings `extended-keys on`, `set-clipboard on` and
   `allow-passthrough on`.
2. `docs/getting-started.md`, linked from the README, covers in order:

   | Section | Covers |
   | --- | --- |
   | Install | `install.sh` and `install.ps1`; updating both programs together |
   | The daemon | Starting it on demand, or at login with `scryned service` |
   | First start | The first `scry` and its keyboard and image checks |
   | Agents and shells | The detected built-in catalog; pinning a profile or adding one in the daemon's `settings.toml` with Edit workspace settings… |
   | Watch rules | A `tunnel` profile whose `command` runs a tunnel script, with rules raising Needs auth on a password or passcode prompt and Needs input on a sign-in URL; `scry report` and OSC 7501 for a script that reports attention itself |
   | Projects | Adding local projects |
   | Remote workspaces | `scry login --ssh`, `--podman`, `--docker` and `--url`, and Add workspace… |
   | Windows | Installing with `install.ps1`; the logon task; `scry` connecting to a daemon on this machine or over SSH |
   | Files | Where settings, client state and drafts live on each platform |
   | Recovery | What happens to agents, shells and drafts on a crash, a quit, a daemon restart and a lost connection |

3. The guide stays short by pointing at the empty states for anything the
   UI explains itself. The sandbox walkthrough stays a separate document.

## Acceptance

1. A test runs each install script into a temporary prefix and runs the
   installed `scry version` and `scryned version`. A test fails when
   `scryned`'s `MAJOR.MINOR` differs from the protocol `VERSION`.
2. Service tests write and remove the unit, agent or task definition under
   a temporary home through a seam. A test that loads the real service runs
   only when `SCRYNE_TEST_REAL_SERVICE=1`, which CI sets on its Linux, macOS
   and Windows runners; on Windows it registers the task, starts it with
   `schtasks /Run`, sees the daemon answer and removes it. A test checks the
   linger suggestion with linger on and off.
3. End-to-end tests: `scry tui` with a stopped local daemon starts it and
   connects; with a stopped remote one it does not; `scry` with no command
   opens the TUI on a terminal and otherwise prints the help and exits 2;
   `scry version` against an older daemon of the same protocol version
   names `scry daemon retire`; the keyboard notice
   shows once and not on the next start; the image check's No turns images
   off; the push and pop bytes include `REPORT_ALTERNATE_KEYS`, and with
   `disambiguate = false` neither flag is pushed.
4. A test parses every `scry` and `scryned` command line in the guide and
   the README against the programs' argument parsers, so the guide cannot
   name a command or option that does not exist.
