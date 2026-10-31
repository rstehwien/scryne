# Phase 03 Review - Profiles launch sessions

## Scope compliance
- The phase stays inside its tasks: `src/sessions/launch.rs` (new), `ShellSpec` and the PTY reader in `src/sessions/terminal.rs`, the terminal panel's dump and restore, the layout fallback, the env scrub in `main`, Shift+Enter in `keys.rs`, the trial's `profiles` section and a session-id check in `restart.rs`. No picker, label or resume code (spec 002).
- New dependency: `uuid = "=1.29.0"` (`v4`, `serde`), pinned. gpui-kit stays `=0.8.1`; no Zed crates.
- R2.8 and the spec's acceptance line: `--session-id`, `--resume` and `--conversation` appear under `src/` only in tests (`launch.rs` tests use `--session-id` in a made-up `agent` profile). No profile name appears outside the starter template and tests.
- Reviewed by four independent lenses (spec, correctness, platform, tests), each finding checked by a separate refuting reviewer; 2 of 21 findings were refuted.

## Validation evidence
- After the follow-up fixes, from `app/`: `cargo build` and `cargo build --features trial --examples --bins` clean; `cargo test --lib` 83 passed, 0 failed.
- The trial: see the Phase 03 Notes in `specs/001-foundation-plan.md` for the rerun after the fixes.
- The new quoting was checked by hand in `sh`, `bash` and `dash` (`'/tmp/odd'\\''`, `'a'\\''\\'b c'`, `'it'\''s'` read back exactly). zsh and fish are not installed here.

## Acceptance criteria review
- Unit tests cover substitution (`placeholders_are_filled_and_quoted`, `a_command_is_filled_for_typing`), quoting (`quoting`), the scrub list (`the_scrub_list_applies_only_inside_claude_code`, `names_that_cannot_be_variables_are_not_scrubbed`) and a session id surviving a layout round trip (`session_ids_survive_a_layout_round_trip`): met.
- A trial check starts a Program-kind profile and sees its output (`profile.program-output`): met.
- R3.2, R3.3, R3.4, R3.5, R4.1, R4.2, R4.3, R4.4: met.

## Must-fix issues
- None.

## Should-fix issues
- [x] 1. Fixed: `to_scrub` skips names that are empty or hold `=` or NUL, and names that are not set (`app/src/sessions/launch.rs:119`; test `names_that_cannot_be_variables_are_not_scrubbed`). A bad name in `scrub_parent_agent_env` made `remove_var` panic at startup.
- [x] 2. Fixed: `shell_quote` writes `'` and `\` outside the quotes, which sh, bash, zsh and fish all read the same way (`app/src/sessions/launch.rs:83`; new cases in `quoting`). A `{cwd}` ending in `\` left fish at a continuation prompt.
- [x] 3. Fixed: `profile.command-typed` requires the line before 5 s after launch, which a line typed by the 5 s cap cannot meet (`app/src/bin/trial/profiles.rs:86`). It accepted up to 7 s, so it could not tell the quiet second from the cap.

## Optional improvements
- [x] 4. Fixed: the session's own variables are set after `spec.env`, so they cannot be overridden (`app/src/sessions/terminal.rs:828`; documented on `ShellSpec::env`).
- [x] 5. Fixed: the last-output time is an `AtomicU64` (`Shared::note_output`), not a mutex taken on every PTY read.
- [x] 6. Fixed: the layout fallback is a plain login shell that keeps the session id, title and directory but drops `profile` and `agent_session`, since it no longer runs them (`app/src/workspace/layout.rs:120`). It is written as `..saved`, so new fields carry through.
- [x] 7. Fixed: the `from_layout` fallback test moved next to `from_layout` (`app/src/sessions/terminal.rs`, `a_layout_without_session_ids_still_restores`).
- [x] 8. Fixed: the Shift+Enter test drops its echo assertion and pins `ctrl-shift-enter` (`app/src/panels/terminal/keys.rs`).
- [x] 9. Fixed: `profile.shift-enter` waits for `READY` from the shell instead of a fixed 300 ms before pressing the key.
- [x] 10. Fixed: `config::startup` documents that it must start no thread, which the scrub in `main` relies on.
- [-] 11. Deferred to Phase 1a (shell readiness from OSC 133/3008): keys the owner types before the command is sent end up in front of it (`app/src/sessions/terminal.rs:887`). Skipping or clearing the line would each lose something; a real prompt signal removes the race.
- [!] 12. Will not fix: `shell_quote` is POSIX/fish quoting, and PowerShell on Windows quotes differently. Windows is not a Phase 0 target; the doc comment says so.
- [!] 13. Will not fix: the trial imports `std::os::unix` unconditionally. The trial is Linux-only already (it reads `/proc` and runs bash), and `mac-check.sh` runs only `cargo test --lib`.
- [!] 14. Will not fix: the `o - p >= 900` lower bound depends on when the harness sees the prompt. The simulated clock only makes the gap larger (about 2.8 s), so it does not flake.

## Approval recommendation
- approve.

## User gate
- Review this artifact, the Phase 03 Notes in `specs/001-foundation-plan.md` and the Phase 03 commit on `phase-0`.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 001-foundation-plan.md`
