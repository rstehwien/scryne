# Phase 05 Retrospective - Probe

## What changed
- `app/scripts/ptyprobe.py`: runs a command in a PTY, answers the 7501 query before DA1, DSR and the colour queries, and prints each OSC report with base64 fields decoded. Interactive by default; scripted with `--step 'REGEX=>TEXT'`.
- `config::DEFAULT_SCRUB`: 30 names a Claude Code session or its host app exports to children, up from 3.
- Design section 3's coverage list now records what Claude 2.1.314 and Codex 0.166.0 actually send.

## Checklist updates
- completed: all four Phase 05 tasks; review findings 1–12.
- blocked: none. Codex's `blocked` report was not observed; that is recorded, not blocking.

## Known issues
- Codex's `blocked` state is unverified: a running Codex app-server daemon ran commands without asking.
- `devbox claude` under the probe is still an owner check on the work Mac.

## Risks discovered
- Claude is a TUI that places words with cursor moves (CSI G), not spaces. Any Scryne watch pattern matched against screen text has the same problem the probe had.
- Codex reports `working` then `idle` at startup with no prompt. Phase 1a's "inferred done" (`idle` right after `working`) would light a false green unless it ignores that.
- A desktop-hosted Claude Code exports its login and session identity to every child. Inherited, `CLAUDE_CODE_CHILD_SESSION` silently turns off transcript saving.

## Recommended next step
- Commit Phase 05, then start 002-workspace Phase 01.

## Approval state
- draft pending user review
