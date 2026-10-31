# Phase 03 Retrospective - Profiles launch sessions

## What changed
- `src/sessions/launch.rs`: a profile resolves to a `ShellSpec` (`program` replaces the shell, `shell` is used as given, else `$SHELL -l`); placeholders are filled and shell-quoted; `wait_before_typing` decides when the `command` is typed; `session_env` and `to_scrub`; the Shift+Enter choice.
- `ShellSpec` carries `session_id` (UUID v4), `profile`, `agent_session` and `command`, and `to_layout`/`from_layout` are the terminal's one layout format. The PTY reader stamps the last output; a session task types the command.
- `main` scrubs `scrub_parent_agent_env` when `CLAUDECODE` is set, after the config load and before the app starts.
- Trial: a `profiles` section (`profile.program-output`, `profile.command-typed`, `profile.shift-enter`) and `restore.restart-session-ids`: 69 checks.

## Checklist updates
- completed: all six Phase 03 tasks.
- blocked: none.

## Review follow-up
- Should-fix 1–3 and optional 4–10 `[x]`; optional 11 `[-]` to Phase 1a; 12–14 `[!]` with reasons.

## Known issues
- Keys typed before the command is sent end up in front of it (review 11).
- In the trial the 1 s typing timer fires at about 2.8 s real, because the test platform's clock gains 10 ms per settle step. The app uses real time.

## Risks discovered
- `shell_quote` is checked in sh, bash and dash only; zsh and fish are not installed here. The owner's Mac uses zsh.
- A restored session restarts its saved program or shell without typing its `command`; 002 Phase 05 decides what agents type on relaunch.

## Recommended next step
- Commit Phase 03 on `phase-0`, then 001 Phase 04.

## Approval state
- draft pending user review
