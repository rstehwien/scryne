# Spec 022-getting-started: installing, starting and first use on real projects

## Goal

A developer installs `scry` and `scryned` on Linux, macOS or Windows from
one command, starts the daemon on demand or as a user service, opens `scry tui`
in a recommended terminal, and is told once, at startup, what their terminal
cannot do. A getting-started guide takes them from nothing to agents working
on their own projects, local and remote. Nothing calls `scry tui` a
prototype.

## Install

1. `scripts/install.sh` (Linux, macOS) and `scripts/install.ps1` (Windows)
   build both programs in release mode from the checkout and install them
   together into a prefix, `~/.local/bin` by default, `--prefix` otherwise.
   They print the installed versions and protocol version, and say when the
   prefix is not on `PATH`. An install replaces the previous `scry` and
   `scryned`; the scripts keep no older copies.
2. A running daemon older than the installed one keeps running with its
   sessions; the script says so. When its protocol version differs from the
   new `scry`'s, the script says that the new `scry` cannot reach it and
   names `scry daemon retire`, which lets it exit once its sessions end, and
   `scry daemon stop`, which ends them now.
3. `scry version` shows `scry`'s and the daemon's build and protocol
   versions, and says when the protocol versions differ.

## Starting the daemon

1. `scryned service install` sets up a user service that starts `scryned`
   at login and restarts it on failure: a systemd user unit on Linux and a
   launchd agent on macOS. `scryned service uninstall` removes it and
   `scryned service status` reports it. On Linux, when linger is off,
   `install` suggests `loginctl enable-linger` and does not run it. On
   Windows these commands say that the daemon starts on demand.
2. When the local connection profile's daemon does not answer, `scry tui`
   starts it as `scry login` does, says so in the status line, and connects.
   It never starts a daemon for a remote route.

## Terminal checks

1. The startup query asks for kitty keyboard protocol support alongside the
   graphics query, in one round trip with one timeout.
2. When the protocol is missing, a notice shown once per terminal program,
   keyed by `TERM_PROGRAM` or by `TERM` when that is unset, names the keys
   that will not arrive (Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F,
   Shift+Enter) with their alternatives, and the recommended terminals. About keeps the line. Scry runs either way.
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

1. The README and `scry tui --help` name the recommended setup: Ghostty,
   kitty, WezTerm or iTerm2, a Nerd Font such as `JetBrainsMono Nerd Font
   Mono`, and the tmux settings `extended-keys on`, `set-clipboard on` and
   `allow-passthrough on`.
2. `docs/getting-started.md`, linked from the README, covers in order:

   | Section | Covers |
   | --- | --- |
   | Install | `install.sh` and `install.ps1`; updating both programs together |
   | The daemon | Starting it on demand, or with `scryned service` on Linux and macOS |
   | First start | The first `scry tui` and its keyboard and image checks |
   | Agents and shells | The detected built-in catalog; pinning a profile or adding one in the daemon's `settings.toml` |
   | Watch rules | A `tunnel` profile whose `command` runs a tunnel script, with rules raising Needs auth on a password or passcode prompt and Needs input on a sign-in URL; `scry report` and OSC 7501 for a script that reports attention itself |
   | Projects | Adding local projects |
   | Remote workspaces | `scry login --ssh`, `--podman`, `--docker` and `--url`, and Add workspace… |
   | Windows | Installing with `install.ps1`; `scry` connecting to a daemon on this machine or over SSH |
   | Files | Where settings, client state and drafts live on each platform |
   | Recovery | What happens to agents, shells and drafts on a crash, a quit, a daemon restart and a lost connection |

3. The guide stays short by pointing at the empty states for anything the
   UI explains itself. The sandbox walkthrough stays a separate document.

## Acceptance

1. A test runs each install script into a temporary prefix and runs the
   installed `scry version` and `scryned version`.
2. Service tests write and remove the unit or agent file under a temporary
   home through a seam; a test that loads the real service runs only when
   `SCRYNE_TEST_REAL_SERVICE=1`, which CI sets on its Linux and macOS
   runners. A test checks the linger suggestion with linger on and off.
3. End-to-end tests: `scry tui` with a stopped local daemon starts it and
   connects; with a stopped remote one it does not; the keyboard notice
   shows once and not on the next start; the image check's No turns images
   off; the push and pop bytes include `REPORT_ALTERNATE_KEYS`, and with
   `disambiguate = false` neither flag is pushed.
4. A test parses every `scry` and `scryned` command line in the guide and
   the README against the programs' argument parsers, so the guide cannot
   name a command or option that does not exist.
