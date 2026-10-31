# Plan 001-foundation

## Gaps
- `ptyprobe.py` was a scratch script and is not in the repository; Phase 05 writes it.
- `LayoutFile` stores one `root` (`prototypes/gpui-trial/src/workspace/layout.rs:41`); spec 002 removes it, so Phase 03 adds session fields without touching root keying.

## Phase 01 - The app crate

Goal: `app/` builds as the `scryne` crate, and its tests and headless trial pass.

### Tasks
- [ ] Tag `gpui-trial-final` locally. Branch `phase-0` from `main`.
- [ ] Copy the prototype into `app/`, without `target/`, `trial-output/`, `layout.json` or `docs/`.
- [ ] Rename the package, library and binary to `scryne`, `app_id` to `scryne` and the window title to "Scryne". Rewrite the "throwaway trial" wording in the README, `lib.rs` and the `Cargo.toml` description.
- [ ] Add `app/target`, `app/trial-output` and `app/layout.json` to `.gitignore`.
- [ ] Run `cargo test --lib` and the trial. Record the baseline counts.

### Acceptance criteria
- `cargo build`, `cargo test --lib` and the trial pass with the prototype's counts.
- `git diff main -- prototypes/` is empty.

### Out of scope
- Behaviour changes.

## Phase 02 - Paths and configuration

Goal: the config is loaded, validated and seeded as user data (spec R2, R3.1).

### Tasks
- [ ] Write a failing test first for each item.
- [ ] `src/paths.rs`: config and state paths per OS, with the overrides.
- [ ] `src/config.rs`: the typed structs, `IndexMap` profiles, `serde_json_lenient`, validation, errors with line and column, path expansion.
- [ ] `assets/starter-settings.jsonc` and the first-run writer, with PATH detection behind a trait so it can be tested.
- [ ] Load at startup, keeping the last good config in a global. Add a Reload settings action and its error prompt.

### Acceptance criteria
- Unit tests cover parsing, file order, every validation rule, expansion and the starter file built from a fake PATH.

### Risks / blockers
- `serde_json_lenient` errors may not carry columns. If so, report the line only and note it.

## Phase 03 - Profiles launch sessions

Goal: sessions start from resolved profiles, with ids, environment and the typed command (spec R3.2–R3.5, R4).

### Tasks
- [ ] `ShellSpec` gains the resolved profile, the session UUID and the agent session id.
- [ ] `ShellSpec` persists them in the layout.
- [ ] Type the command after the shell goes quiet. Test the timing logic without a PTY.
- [ ] Placeholder substitution with shell quoting.
- [ ] Environment variables and the scrub list at the top of `main`.
- [ ] Per-profile `shift_enter` in `keys.rs`.

### Acceptance criteria
- Unit tests cover substitution, quoting, the scrub list and a session id surviving a layout round trip.
- A trial check starts a Program-kind profile and sees its output.

### Out of scope
- The picker and the labels (spec 002).

## Phase 04 - macOS readiness and languages

Goal: the owner can build and check the app on a Mac (spec R5.1–R5.3, R5.5).

### Tasks
- [ ] Audit the key bindings for `primary!`.
- [ ] Move the `cfg(target_os)` code into per-OS modules.
- [ ] Write `scripts/bundle-mac.sh` and `scripts/mac-check.sh`, and check them with `shellcheck` if it is installed.
- [ ] Enable the grammars and record clean build times before and after.

### Acceptance criteria
- The Linux build and the tests pass, and the scripts pass `bash -n`.

### Risks / blockers
- Nothing for the Mac can be compiled here (gpui-pre-apple `build.rs`).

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
