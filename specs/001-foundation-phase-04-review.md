# Phase 04 Review - macOS readiness and languages

## Scope compliance
- The phase stays inside its tasks: `src/platform/` (new), the bindings in `src/workspace/mod.rs`, `src/panels/file.rs` and `src/panels/terminal/mod.rs`, `src/main.rs`, `src/paths.rs`, the starter's shell, `language_for`, `Cargo.toml` grammar features, `scripts/bundle-mac.sh`, `scripts/mac-check.sh` and the README.
- One addition beyond the task list, from this review: with no folder named and a cwd of `/` (a Dock or Finder start), Scryne opens the home folder (`paths::default_root`). 002 Phase 01 replaces the single root with workspace folders.
- New dependencies: none. The grammar crates come in through gpui-kit `=0.8.1` features.
- Reviewed by three independent lenses (macOS build, scripts, languages and docs); every finding was checked by a refuting reviewer, and none was refuted.

## Validation evidence
- From `app/`: `cargo build` clean (no warnings); `cargo test --lib` 87 passed, 0 failed; `cargo build --features trial --examples --bins` clean. The trial rerun is in the Phase 04 Notes of `specs/001-foundation-plan.md`.
- `bash -n` and `shellcheck` pass on both scripts. They cannot run here: `bundle-mac.sh` stops on anything but Darwin.
- Not verifiable here: that the Mac build compiles. gpui-pre-apple's build script works only on a macOS host.

## Acceptance criteria review
- The Linux build and the tests pass, and the scripts pass `bash -n`: met.
- R5.1: met. Every workspace and file-panel chord uses `primary!`, and platform code lives in `src/platform/`.
- R5.2, R5.3: met by inspection (bundle id `io.github.rstehwien.scryne`; mac-check builds, tests, launches and prints the checklist).
- R5.5: met. All nine grammars are enabled, plus TSX, and `languages_follow_the_extension` checks that each mapped name has a compiled grammar.

## Must-fix issues
- None.

## Should-fix issues
- [x] 1. Fixed: `platform/mod.rs` imports `WindowOptions` alone and names the Linux-only types in full, so macOS and Windows get no unused-import warning.
- [x] 2. Fixed: the first-run probe takes its shell from `platform::login_shell()` and its arguments from `platform::PROBE_ARGS` (`app/src/config/starter.rs:42`).
- [x] 3. Fixed: a Dock start no longer makes `/` the workspace root, which also overwrote the saved layout (`paths::default_root`, test `a_launcher_start_opens_home`).
- [x] 5. Fixed: `mac-check.sh` keeps going after failing unit tests, launches the app, prints the checklist, then exits 1.

## Optional improvements
- [x] 4. Fixed: the two starter tests that need `/bin/sh` and `std::os::unix` are `#[cfg(unix)]`.
- [x] 6. Fixed: `mac-check.sh` refuses to run while Scryne is running, since `open` would only bring the old build forward.
- [x] 7. Fixed: the checklist asks for the chords with a terminal focused and with a file focused, including Ctrl+\` and Shift+Esc.
- [x] 8. Fixed: the checklist names notifications as not in this build; 002 Phase 01 gained a task to add the folder picker to it.
- [x] 9. Fixed: `bundle-mac.sh` honours `CARGO_TARGET_DIR`.
- [x] 10. Fixed: `bundle-mac.sh` stops when Cargo.toml has no version.
- [x] 11. Fixed: codesign's own error is shown, and the comment marks the permission claim [unverified].
- [x] 12. Fixed: the language test checks each name against gpui-kit's `LanguageRegistry`.
- [x] 13. Fixed: `.jsonc` (Scryne's own settings) maps to JSON and `.scss` to CSS.
- [x] 14. Fixed: the README says Ctrl+\` and Shift+Esc are the same on every OS, and lists JSON and file-name matches.
- [x] 15. Fixed: the clean build times and binary sizes are in the Phase 04 Notes, and the README quotes them.

## Approval recommendation
- approve.

## User gate
- Review this artifact, the Phase 04 Notes in `specs/001-foundation-plan.md` and the Phase 04 commit. The real check is the owner's first `scripts/mac-check.sh` on the Mac.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 001-foundation-plan.md`
