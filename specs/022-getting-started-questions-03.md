# 022-getting-started questions 03

Raised while planning. Implementation goes ahead with each recommendation as
a draft. None is folded into the spec until you answer.

## The startup query

Checked: `specs/022-getting-started-spec.md` Terminal checks 1 (one round
trip, one timeout); `app/crates/scry/src/tui/mod.rs` line 611
(`detect_graphics` calls ratatui-image's
`Picker::from_query_stdio_with_options`, 1 s); ratatui-image 12
`picker.rs` (`query_with_timeout` writes its own query, reads standard
input until the Device Status Report and drops every reply it has no
`Response` for; a `Picker` is made only by that query, `halfblocks()` or
the deprecated `from_fontsize`, which `-D warnings` refuses).

1. How does the keyboard protocol query share the graphics query's round
   trip?

   ratatui-image takes no extra query and would swallow the `CSI ? flags u`
   reply, and its `Picker` cannot be rebuilt from replies read elsewhere.

   **Recommendation:** one deadline, two writes. The graphics query runs as
   today; right after it, `scry` writes `CSI ? u` and `CSI c` together and
   reads to the Device Attributes reply within what is left of the same
   1 s. A `CSI ? flags u` before it means the protocol is there. With
   images off, the keyboard query runs alone with the whole second. A
   terminal that answers nothing waits once, not twice. If wrong: a change
   to ratatui-image that passes extra queries through and returns the
   replies it does not know, and 022 waits for its release.

   **Draft in use:** Phase 02.

   > Decision: accept recommendation

2. What happens on Windows?

   Checked: `tui/mod.rs` line 399 (`disambiguates` never pushes on Windows:
   its console reports Ctrl+Shift+letter apart, and crossterm reads the
   console API, not escape sequences); `tests/tui.rs` `bytes` (ConPTY sends
   these keys as win32-input-mode records).

   **Recommendation:** on Windows `scry` sends no keyboard query, pushes no
   flags and shows no keyboard notice, since the keys the notice names
   arrive; Keyboard shortcuts says so. If wrong: Windows users get a notice
   for keys that reach Scry.

   **Draft in use:** Phase 02 and Phase 03.

   > Decision: accept recommendation

## Starting the local daemon

Checked: spec Starting the daemon 3; `app/crates/scry/src/tui/link.rs`
lines 7 and 170 (every attempt of a local worker, the backoff's retries
after a loss included, reads the descriptor with `start` false);
`scry daemon stop` and `retire`; [questions 02](022-getting-started-questions-02.md)
2 (a crashed daemon on Windows is covered by `scry tui` starting it).

3. Which attempts start the local daemon?

   **Recommendation:** the first attempt of each `scry tui` run and
   Reconnect start it; the backoff's retries after a loss do not. A
   `scry daemon stop` or `retire` is then never undone by an open
   `scry tui`, and a crashed daemon comes back at the next `scry` or with
   Reconnect. If wrong: every retry starts it, and `scry daemon stop` with
   a TUI open brings the daemon back within one backoff.

   **Draft in use:** Phase 08.

   > Decision: accept recommendation

## The running daemon's version

Checked: spec Versions 1 and Install 2; `scryne-protocol`
`descriptor.rs` line 10 (workspace, incarnation, protocol `version`, URL,
pin: no program version); `scryned` `server/dispatch.rs` line 104
(`daemonVersion` only in `connection.initialize`, which needs a token);
`scry/src/run.rs` `version` (connects with the current connection
profile, which may be remote).

4. How do `scry version` and the install scripts learn the running
   daemon's version?

   **Recommendation:** `scry version` compares the `scryned` beside it
   with the daemon only when the profile it connected through has the
   local route. The install scripts run the newly installed `scry version`
   and repeat its notes. Without a local profile only the descriptor is
   read: a protocol mismatch is named, an older `scryned` of the same
   protocol is not. The descriptor does not change. If wrong: the
   descriptor gains `daemonVersion`, a change to the 0.3 contract, so the
   scripts need no token.

   **Draft in use:** Phase 01 and Phase 07.

   > Decision: accept recommendation

## First start on a new machine

Checked: `app/crates/scry/src/tui/navigator.rs` line 738 (the empty state
offers Connect to this machine only when a daemon here answers);
`tui/workspaces.rs` `connect_this_machine` (it starts the daemon anyway);
spec Starting the daemon 3 (a local connection profile only); spec
Documentation 2, First start.

5. What does the first `scry` after an install offer?

   After an install no daemon runs and no profile exists, so the empty
   state offers only Add workspace….

   **Recommendation:** the empty state also offers Connect to this machine
   when `scryned` is installed beside `scry` (`run::scryned_exe` finds
   it), so the first `scry` reaches a local workspace in one step. If
   wrong: the guide says `scry login` before the first `scry`.

   **Draft in use:** Phase 08.

   > Decision: accept recommendation

## Services

Checked: spec Starting the daemon 1 and 2; `scryned/src/launch.rs`
(`start`, `linger`); `scryned/src/daemon.rs` line 82 (`serve` fails when
another daemon serves the workspace); `integration-tests/platform/rows.sh`
(its launchd row runs `scryned serve` with `RunAtLoad`).

6. Does `scryned service install` also start the daemon now, and what does
   the definition run?

   **Recommendation:** the systemd unit and the launchd agent run
   `scryned serve` in the foreground, so the service manager sees it and
   restarts it on failure, and carry `SCRYNED_STATE_DIR`, `SCRYNED_CONFIG`
   and `SCRYNED_RUNTIME_DIR` when they are set at install. `install` starts
   it now unless a daemon already answers, and then says it takes over at
   the next login. The Windows task runs `scryned start`, as the spec says,
   and `install` runs it once. If wrong: `install` only arranges the next
   login's start.

   **Draft in use:** Phase 05 and Phase 06.

   > Decision: accept recommendation

## Version numbers

Checked: every crate's `Cargo.toml` (`0.0.0`); spec Versions.

7. What numbers do the programs start at?

   **Recommendation:** `scryned` 0.3.0, for protocol 0.3, and `scry`
   0.1.0. If wrong: `scry` starts at 0.3.0 beside `scryned` and moves on
   its own from there.

   **Draft in use:** Phase 01.

   > Decision: accept recommendation

## Replacing a running program on Windows

Checked: spec Install 1 and 2 (the running daemon keeps running; no older
copies kept); Windows refuses to overwrite a running `.exe` but lets it be
renamed.

8. How does `install.ps1` replace `scryned.exe` while the old daemon runs?

   **Recommendation:** it renames a running `scryned.exe` or `scry.exe` to
   `*.old` beside it, installs the new one, says so, and deletes `*.old`
   files at the next install once nothing runs them. If wrong:
   `install.ps1` refuses while the daemon runs and names
   `scry daemon retire` and `scry daemon stop` first.

   **Draft in use:** Phase 07.

   > Decision: accept recommendation

## The keyboard notice on a narrow status line

Checked: spec Keyboard 2; capture `41-first-start` at 120 columns, where
the status line cuts the notice after "Ctrl+Shift+P (Command palette: F1
or C…" and loses the other keys, the terminals and "About keeps this".

9. How does the keyboard notice fit the status line?

   **Recommendation:** the status line shows the short form "Keys this
   terminal cannot send: Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F,
   Shift+Enter · About lists their alternatives", which fits 120
   columns. About and Keyboard shortcuts keep the full text with
   alternatives and the recommended terminals. If wrong: the notice opens
   as a small dialog the first time instead of a status line.

   **Draft in use:** Phase 13, shortened to "This terminal cannot send
   Ctrl+Shift+P/Z/F or Shift+Enter · see About": at 120 columns the status
   line's text has 71 cells beside the Layout button and the keycaps, too
   few for the text above (118).

   > Decision: accept recommendation (folded with the Phase 13 wording; the
   > recommended text is 118 cells and does not fit the 71 the status line has
   > at 120 columns)
