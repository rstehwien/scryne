# Phase 02 Retrospective - Paths and configuration

## What changed
- `src/paths.rs`: the settings file, state directory and layout file per OS, with `$SCRYNE_CONFIG`, `$SCRYNE_STATE_DIR` and `$SCRYNE_LAYOUT`. The default layout moved from `./layout.json` to the state directory.
- `src/config.rs`: `settings.jsonc` parsed by `serde_json_lenient` into `deny_unknown_fields` structs with defaults, `IndexMap` profiles in file order, the R3.1 rules, errors with file, line and column (a small JSONC key scanner places the errors that serde cannot), and `~`/`$VAR` expansion.
- `assets/starter-settings.jsonc` and `src/config/starter.rs`: the first-run file, whose agent blocks are kept when `$SHELL -l -i -c 'command -v NAME'` prints an absolute path within 5 s. Detection is behind the `FindPrograms` trait.
- `main` writes the starter file and loads the config before the app starts. The `Config` global keeps the last good settings. The Reload settings action and the "Settings not loaded" prompt cover reload and startup failures.
- Dependencies: `serde_json_lenient =0.2.4`, `indexmap =2.14.2`. Phase 01 review optional 3 is closed.
- Review follow-up: the picker lists Reload settings and Reset layout as commands after the panels, and the trial check `settings.reload-from-picker` covers a good and a bad reload. Error columns count characters, `"shell": null` is unset, and `paths::home` is the one HOME lookup.

## Checklist updates
- completed: all five Phase 02 tasks and the review follow-up task.
- blocked: none.

## Review follow-up
- Should-fix 1 `[x]`: both commands are in the picker, with unit tests and a trial check.
- Optional 3, 5, 6, 7, 8 `[x]`: column units, `"shell": null`, the HOME lookup, the test comment, the plan's word count.
- Optional 2 `[-]`: rejecting a repeated profile name needs a spec 001 R3.1 line first.
- Optional 4 `[-]`: isolating the detection shell waits for the owner's first Mac pull.
- Verification after the follow-up: `cargo build` clean; `cargo test --lib` 66 passed; the trial 62 passed, 3 expected failures, 0 blocked of 65, identical in both runs.

## Known issues
- R2.4's save-to-reload is not implemented yet; 002 Phase 04 owns it. Until it lands, the starter file's header comment, written once into the owner's file, describes a reload on save that does not happen.
- The trial sees the reload prompt through a recording prompt builder, not the rendered prompt. Reset layout from the picker is listed but not run in the trial, since it would rebuild the layout later sections use.

## Risks discovered
- Phase 03 must scrub the environment (R4.3) "before any thread starts", using the list in the settings. `main` loads the settings before the app starts and without threads, so the scrub can follow the load. Phase 03 should keep it that way rather than moving the load later.
- First-run detection blocks startup for up to 5 s before the window opens. That is within the spec, but it shows as a slow first launch.
- On macOS, an interactive zsh started from a terminal launch might take the terminal's foreground process group (review optional 4). The owner's Mac check is the first place this could show.

## Recommended next step
- Commit Phase 02 on `phase-0` (Q3), then run `implement-next-phase` for 001 Phase 03.

## Approval state
- draft pending user review
