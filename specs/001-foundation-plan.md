# Plan 001-foundation

## Gaps
- `ptyprobe.py` was a scratch script and is not in the repository; Phase 05 writes it.
- `LayoutFile` stores one `root` (`prototypes/gpui-trial/src/workspace/layout.rs:41`); spec 002 removes it, so Phase 03 adds session fields without touching root keying.
- The trial finds its `agent`, `tunnel` and `logs` panels by label in the default layout (`app/src/bin/trial/layout.rs:23`). R1.3's trial-built panels are the first task of 002 Phase 02, before that layout changes.

## Phase 01 - The app crate

Goal: `app/` builds as the `scryne` crate, and its tests and headless trial pass.

### Tasks
- [x] Tag `gpui-trial-final` locally. Branch `phase-0` from `main`.
- [x] Copy the prototype into `app/`, without `target/`, `trial-output/`, `layout.json` or `docs/`. Keep its `.gitignore`.
- [x] Rename the package, library and binary to `scryne`, `app_id` to `scryne` and the window title to "Scryne". Rewrite the "throwaway trial" wording in the README, `lib.rs` and the `Cargo.toml` description.
- [x] Run `cargo test --lib` and the trial. Record the baseline counts.

### Acceptance criteria
- `cargo build`, `cargo test --lib` and the trial pass with the prototype's counts.
- `git diff main -- prototypes/` is empty.

### Out of scope
- Behaviour changes.

### Notes
- Copied the prototype's tracked files only, so the generated `.fixture/` stayed behind. `Cargo.lock` differs from the prototype's only in the package name.
- The trial's header now lists its three expected failures and no removed checks (spec R1.3).
- Evidence, from `app/`: `cargo build` passed with no warnings. `cargo test --lib`: 25 passed, 0 failed, as in the prototype. `cargo build --features trial --examples --bins` passed. The trial: 61 passed, 3 failed, 0 blocked of 64, identical across both runs (127 s each). It failed `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and `restore.restart-dirty-doc`, the prototype's three. The trial header comment was added after that run; the build and unit tests were rerun after it.
- `git diff main -- prototypes/` is empty.
- Review follow-up (`specs/001-foundation-phase-01-review.md`): should-fix 1 is now the first task of 002 Phase 02 and a Gaps line above; optional 2 renamed the trial's `results.json` title and the theme author; optional 3 is deferred to Phase 02.
- Rerun after the follow-up, from `app/`: `cargo build` passed with no warnings. `cargo test --lib`: 25 passed, 0 failed. The trial: 61 passed, 3 failed, 0 blocked of 64 in both runs (127.7 s and 127.5 s), identical outcomes, exit 0, with the same three expected failures.

## Phase 02 - Paths and configuration

Goal: the config is loaded, validated and seeded as user data (spec R2, R3.1).

### Tasks
- [x] Write a failing test first for each item.
- [x] `src/paths.rs`: config and state paths per OS, with the overrides.
- [x] `src/config.rs`: the typed structs, `IndexMap` profiles, `serde_json_lenient`, validation, errors with line and column, path expansion.
- [x] `assets/starter-settings.jsonc` and the first-run writer, with PATH detection behind a trait so it can be tested.
- [x] Load at startup, keeping the last good config in a global. Add a Reload settings action and its error prompt.
- [x] Review follow-up: the picker runs Reload settings and Reset layout, with a trial check.

### Acceptance criteria
- Unit tests cover parsing, file order, every validation rule, expansion and the starter file built from a fake PATH.

### Notes
- Errors carry line and character column; a small JSONC key scanner (`locate` in `src/config.rs`) places the ones serde cannot.
- The template brackets each agent with `//@agent NAME` and `//@end`, so probed names come from the template. Here `$SHELL -l -i -c` found four of five agents in 0.2 s.
- `main` writes the starter file and loads the config before the app starts; the trial never reads the owner's file. The default layout moved to the state directory.
- Save-to-reload is 002 Phase 04.
- Evidence, from `app/`, after the review follow-up: `cargo build` passed with no warnings. `cargo test --lib`: 66 passed, 0 failed. The trial: 62 passed, 3 failed, 0 blocked of 65 in both runs, identical outcomes, exit 0 (4 min 21 s with the build); the failures are the expected `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and `restore.restart-dirty-doc`.

## Phase 03 - Profiles launch sessions

Goal: sessions start from resolved profiles, with ids, environment and the typed command (spec R3.2–R3.5, R4).

### Tasks
- [x] `ShellSpec` gains the resolved profile, the session UUID and the agent session id.
- [x] `ShellSpec` persists them in the layout.
- [x] Type the command after the shell goes quiet. Test the timing logic without a PTY.
- [x] Placeholder substitution with shell quoting.
- [x] Environment variables and the scrub list at the top of `main`.
- [x] Per-profile `shift_enter` in `keys.rs`.

### Acceptance criteria
- Unit tests cover substitution, quoting, the scrub list and a session id surviving a layout round trip.
- A trial check starts a Program-kind profile and sees its output.

### Out of scope
- The picker and the labels (spec 002).

### Notes
- `src/sessions/launch.rs` holds the profile-to-`ShellSpec` mapping, `fill` and `shell_quote`, `wait_before_typing`, `session_env` and `to_scrub`. The PTY reader stamps each read in `Shared::output_at`; a task on the session types the command when `wait_before_typing` says so.
- `ShellSpec::to_layout` and `from_layout` are the one layout format for a terminal; a layout without `session_id` restores with a fresh one. The typed `command` is not persisted: what a restored agent types is 002 Phase 05.
- New dependency: `uuid =1.29.0` (`v4`, `serde`).
- Review (`specs/001-foundation-phase-03-review.md`): should-fix 1–3 and optional 4–10 fixed, 11 deferred to Phase 1a, 12–14 will not fix.
- Evidence after the review fixes, from `app/`: `cargo build` and the trial build clean; `cargo test --lib` 83 passed, 0 failed. The trial: 66 passed, 3 failed, 0 blocked of 69 in both runs, identical outcomes, exit 0; the failures are the expected three. New checks `profile.program-output`, `profile.command-typed`, `profile.shift-enter` and `restore.restart-session-ids` pass. In the trial the typed line shows at about 2.8 s: the test platform's clock gains 10 ms per settle step, so the 1 s timer fires late; the app uses real time.

## Phase 04 - macOS readiness and languages

Goal: the owner can build and check the app on a Mac (spec R5.1–R5.3, R5.5).

### Tasks
- [x] Audit the key bindings for `primary!`.
- [x] Move the `cfg(target_os)` code into per-OS modules.
- [x] Write `scripts/bundle-mac.sh` and `scripts/mac-check.sh`, and check them with `shellcheck` if it is installed.
- [x] Enable the grammars and record clean build times before and after.

### Acceptance criteria
- The Linux build and the tests pass, and the scripts pass `bash -n`.

### Risks / blockers
- Nothing for the Mac can be compiled here (gpui-pre-apple `build.rs`).

### Notes
- Audit: every workspace and file-panel chord uses `primary!`; terminal Copy and Paste add Cmd+C/V on macOS. Ctrl+\` and Shift+Esc stay the same on every OS.
- `src/platform/` (`mod.rs`, `unix.rs`, `windows.rs`) holds the login shell, probe arguments, PTY options, child pid, raw paths, signals, `primary!`, `MACOS` and window options. Outside it only two Unix-only tests are gated.
- No folder named and a cwd of `/` (a Dock start) opens home (`paths::default_root`).
- Grammars: Java, TypeScript and TSX, JavaScript, Python, YAML, Go, HTML, CSS and Kotlin, mapped in `language_for`; a test checks each resolves to a compiled grammar. Clean builds before and after: debug 39.7 s and 41.2 s, release 56.6 s and 57.5 s; the release binary 67.7 and 76.7 MB.
- Review (`specs/001-foundation-phase-04-review.md`): all 15 findings fixed.
- Evidence after the review fixes, from `app/`: `cargo build` and the trial build clean; `cargo test --lib` 87 passed, 0 failed; both scripts pass `bash -n` and `shellcheck`. The trial: 66 passed, 3 failed, 0 blocked of 69 in both runs, identical outcomes, exit 0; the failures are the expected three.

## Phase 05 - Probe

Goal: record what Claude reports over OSC 7501 on Linux (spec R5.4).

### Tasks
- [ ] Write `scripts/ptyprobe.py`.
- [ ] Run one Claude prompt that triggers a permission request.
- [ ] Record the reports in Notes.

### Acceptance criteria
- Notes list the observed states, or explain why the probe was blocked.

### Notes

## Owner verification (not AI gates)
- [ ] An hour of real work with Claude and Codex: paste, multi-line paste, Shift+Enter (`ESC CR` against LF), Ctrl+C, the mouse and resizing.
- [ ] Starting Scryne from the GNOME launcher finds `claude` on PATH.
- [ ] The first Mac pull: `scripts/mac-check.sh`, starting from the Dock, the Cmd chords.
- [ ] On the work Mac: `--help` output for Codex, Copilot, pi, `agy` and devbox.
- [ ] On the work Mac: `ptyprobe.py` run under `devbox claude`.
