# Phase 04 Retrospective - macOS readiness and languages

## What changed
- `src/platform/`: the per-OS code (login shell, probe arguments, PTY options, child pid, raw paths, signals) in `unix.rs` and `windows.rs`, and `primary!`, `MACOS`, `shortcut_label` and `window_options` in `mod.rs`.
- Every workspace and file-panel chord uses `primary!`; the Linux Ctrl+Shift alternates are bound before the plain chords, so hints still show the plain one.
- `scripts/bundle-mac.sh` builds `Scryne.app` (`io.github.rstehwien.scryne`, ad-hoc signed); `scripts/mac-check.sh` builds, tests, launches and prints the owner's checklist.
- Ten more grammars (Java, TypeScript, TSX, JavaScript, Python, YAML, Go, HTML, CSS, Kotlin) and their extensions; `.jsonc` and `.scss` too.
- A Dock start opens the home folder instead of `/`.

## Checklist updates
- completed: all four Phase 04 tasks; review findings 1–15.
- blocked: none.

## Known issues
- The Mac build has not been compiled; the first `mac-check.sh` run on the Mac is the check.
- Windows is kept compiling in principle only: its first-run probe finds no agents (PowerShell has no `command -v`).

## Risks discovered
- On macOS, `$SHELL` for an app started from the Dock is set by launchd; if it were missing, sessions would start `/bin/sh`. The checklist's `command -v claude` line catches it.
- 002 Phase 01 replaces the single root; `paths::default_root` then decides only which folder a Dock start adds.

## Recommended next step
- Commit Phase 04, then Phase 05 (the probe).

## Approval state
- draft pending user review
