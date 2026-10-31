# Phase 02 Review - Paths and configuration

## Scope compliance
- The phase stays inside its tasks: `src/paths.rs`, `src/config.rs`, `src/config/starter.rs`, `assets/starter-settings.jsonc`, the startup load in `main`, the `Config` global, the Reload settings action and its prompt, and the README. No session, picker or launch code changed; nothing consumes the profiles yet (Phase 03).
- The one behaviour change outside config is the default layout file, now `layout.json` in the state directory (`app/src/workspace/layout.rs:31`), which the spec's Paths table requires. The trial passes explicit layout paths (`app/src/bin/trial/harness.rs:88`, `app/src/bin/trial/restart.rs:42`), so it never touches the owner's state directory, and `save_layout` creates the directory (`app/src/workspace/mod.rs:1017`).
- Save-to-reload (spec R2.4) is left to 002 Phase 04, which has the task (`specs/002-workspace-plan.md:61`).
- New dependencies: `serde_json_lenient = "=0.2.4"` and `indexmap = "=2.14.2"`, both pinned and from the local registry. gpui-kit stays `=0.8.1`; no Zed crates.
- macOS by inspection: no key binding or `cfg` gate changed. The only platform switch is `const MACOS: bool = cfg!(target_os = "macos")` (`app/src/paths.rs:17`), with both branches unit tested on Linux. The starter tests use `std::os::unix` and `/bin/sh`, both present on macOS. No `primary!` binding was added or removed.
- R2.8 and the spec's acceptance line: outside tests, `src/` names no profile and contains no `--session-id`, `--resume` or `--conversation`; the agent names and command lines live only in `assets/starter-settings.jsonc`. The default scrub list (`app/src/config.rs:55`) names environment variables, which the spec sets as the default.

## Validation evidence
Rerun independently by this review, from `app/`:
- `cargo build` (after touching `src/lib.rs`): passed, 0 warnings.
- `cargo test --lib`: 61 passed, 0 failed. The 36 new tests match the plan's count: 8 in `paths`, 20 in `config`, 8 in `config::starter`.
- Headless trial (`cargo run --features trial --bin trial`), rerun because `scryne::init` and `Workspace` construction changed: 61 passed, 3 failed, 0 blocked of 64 in both runs, identical outcomes, exit 0, 4 min 20 s with the build. The failures are the expected `term.resize-redraw-login`, `term.resize-redraw-norc-longprompt` and `restore.restart-dirty-doc`.
- The plan's detection claim: `$SHELL -l -i -c` (bash here) printed absolute paths for `claude`, `codex`, `pi` and `agy` in 0.17 s, four of five.
- Not independently verifiable: that each test was first seen failing.

## Acceptance criteria review
- Unit tests cover parsing: met (`every_profile_field_parses`, `accepts_schema_comments_and_trailing_commas`, `empty_object_gives_the_defaults`).
- File order: met (`profiles_keep_file_order`, `found_agents_follow_the_template_order`).
- Every validation rule (R3.1): met. Each of the four rules has a test that also checks the reported line; unknown keys, a bad `area` and an empty `shell` are covered too.
- Expansion (R2.6): met (`paths_are_expanded`, `expansion_rules`).
- The starter file built from a fake PATH (R2.7): met (`login_shell_finds_programs_on_a_fake_path` runs a real `/bin/sh` on a temporary PATH; `writes_once` uses the trait fake; `a_slow_shell_finds_nothing` covers the timeout).
- Spec R2.1, R2.2, R2.3, R2.5, R2.7, R2.8, R3.1: met.
- Spec R2.4: partial. Startup load is met; save-to-reload belongs to 002 Phase 04; Reload settings exists as an action but nothing can dispatch it (should-fix 1).

## Must-fix issues
- None.

## Should-fix issues
- [x] 1. Fixed: the picker lists Reload settings and Reset layout as commands (`PickerCommand` in `app/src/picker.rs`; unit tests `commands_follow_the_panels`, `commands_are_found_by_name`, `choosing_a_command_runs_it`), and the trial check `settings.reload-from-picker` reloads a good and a bad file and sees the prompt. Reload settings cannot be triggered. `ReloadSettings` (`app/src/actions.rs:37`) is handled (`app/src/workspace/mod.rs:1099`) but has no key binding (`app/src/workspace/mod.rs:84-101`), the picker lists only panels (`app/src/picker.rs:36-45`), and there is no menu. Neither plan adds a trigger: 002 Phase 04 covers only save-to-reload. Yet the starter file tells the owner to "run Reload settings" (`app/assets/starter-settings.jsonc:5`), and R2.4 and R2.5's reload path are reachable only from code. Reset layout has the same gap, inherited from the prototype. Recommend adding a trigger for both, either a plan task in 002 Phase 04 (the New session picker, beside Edit profiles…) or a binding now, and a trial check that dispatches `ReloadSettings` against a bad file and sees the prompt. Owner: the plan, before 002 Phase 04.

## Optional improvements
- [-] 2. Deferred to spec 001: R3.1 needs a line rejecting repeated names before the code can. A repeated profile name is silently merged. `IndexMap`'s deserializer calls `insert` (`indexmap-2.14.2/src/serde.rs:66`), so a second `"claude": {…}` replaces the first's fields in the first one's position with no error (`app/src/config.rs:39`). This is at odds with `deny_unknown_fields`, but R3.1 lists the rejections exhaustively, so rejecting it needs a spec line first.
- [x] 3. Fixed: serde's byte column is converted to characters (`char_position` in `app/src/config.rs`; test `columns_count_characters`). Columns mix units. Serde errors report byte columns (`serde_json_lenient` `read.rs:635`, used at `app/src/config.rs:224`), while `locate` counts characters (`app/src/config.rs:411`). On a line with non-ASCII text before the error, such as an accented label, the two kinds of error point at different columns. Counting bytes in `locate` too, or converting the serde column, would make them agree.
- [-] 4. Deferred to the owner's first Mac pull (Owner verification in `specs/001-foundation-plan.md`), where the behaviour can be seen. The detection shell is not isolated from the terminal. `run_into` spawns `$SHELL -l -i -c` in Scryne's own session and kills only the shell on timeout (`app/src/config/starter.rs:68-84`). This is unverified: when Scryne is started from a terminal, an interactive zsh (the macOS default) opens `/dev/tty` and may take the terminal's foreground process group, and a SIGKILL at 5 s leaves anything the rc files started still running. Running the shell with `setsid` would avoid both. Owner: the Mac check in the owner's checklist.
- [x] 5. Fixed: `null` leaves `shell` unset (test `null_shell_is_unset`). `"shell": null` is rejected with serde's internal message "data did not match any variant of untagged enum OneOrMany" (`app/src/config.rs:165-175`), although `"command": null` is accepted. Accept `null` as unset, or give a message that names `shell`.
- [x] 6. Fixed: one HOME lookup, `paths::home`, which `config` uses. The two `Vars` aliases stay: paths keep non-UTF-8 values, settings text is UTF-8. Two small duplications: a `Vars` type alias in each of `app/src/paths.rs:35` and `app/src/config.rs:212` (one over `OsString`, one over `String`), and two `HOME`-with-`home_dir` fallbacks (`app/src/paths.rs:68-70`, `app/src/config.rs:315-320`). One lookup in `paths` would serve both.
- [x] 7. Fixed: the comment now says `--` is $0 and the script $1 (`app/src/config/starter.rs`). The comment in `a_slow_shell_finds_nothing` says the script "becomes $0" (`app/src/config/starter.rs:264`); with `sh -c 'sleep 10' -- SCRIPT`, `$0` is `--` and the script is `$1`. The test is still correct.
- [x] 8. Fixed: the Phase 02 Notes were cut (`specs/001-foundation-plan.md`). Phase 02 of the plan is 413 words, over the 300-word budget but under the 500 ceiling (`specs/001-foundation-plan.md:33`). The Notes could be cut, for example the `watch` entry shape and the dash detail, which the code already documents.

## Approval recommendation
- approve. The code meets every acceptance criterion and the tests and trial pass. Should-fix 1 is a missing trigger that needs a plan task, not a revision of this phase's code.

## User gate
- Review this artifact, the Phase 02 Notes in `specs/001-foundation-plan.md`, and the diff under `app/`.
- If approved, commit Phase 02 on `phase-0` (Q3), decide where should-fix 1's trigger goes, and continue with Phase 03.
- Example prompt: `Use the human-gated-spec-driven-ai-development skill to implement-next-phase for 001-foundation-plan.md`
