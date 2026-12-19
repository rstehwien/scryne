# Plan 022-getting-started

Status: Phases 01–13 complete (2026-12-11); Phase 14 deferred by the developer until the daily driver is ready. Approved for implementation by the developer's run-through instruction (2026-12-10). `022-getting-started-questions-03.md` folded (2026-12-19), every recommendation accepted. Phase 15 (2026-12-19) checks its decisions against code and tests and adds the missing checks.
Spec: [022-getting-started-spec.md](022-getting-started-spec.md).

Findings from earlier specs taken in: 018 Phase 11's startup notice overwritten (Phase 03) and 021 Phase 14's Detect profiles (Phase 09).
Not this spec (to the follow-up spec after hand testing): Review changes setting the Changed filter, ratatui's `unstable-rendered-line-info`, two agents' tabs named alike, the palette's target line at 100 columns, Focus mode's hidden New shell here tab, and Enter on the End question.

## Run rules

Phases 01–13 run one at a time, each in a fresh subagent, with a commit at
each phase's end; Phase 14 is the developer's.

- Pass all nine checks in `AGENTS.md` before marking a phase complete,
  the wasm32 builds, the Windows cross-build and `cargo audit` included.
- No protocol change: 022 sends only 0.3 messages. Version numbers change
  in Phase 01 only (questions 03, 7).
- No new crate and no new `windows-sys` feature: services run `systemctl`,
  `loginctl`, `launchctl`, `schtasks` and `reg` as programs. Stop and
  report if anything more seems needed.
- Tests never touch the developer's daemon, home, `PATH`, services or
  installed programs. Install tests use a temporary prefix and HOME.
  Service tests write definitions under a temporary home and record the
  service commands through the runner seam. The real service runs only
  with `SCRYNE_TEST_REAL_SERVICE=1`, under a test name, which CI sets.
- New test seams, each documented where its variable is read:
  `SCRYNED_TEST_VERSION` (Phase 01), `SCRYNED_TEST_SERVICE` and
  `SCRYNED_TEST_SERVICE_NAME` (Phase 05), and `SCRY_TEST_KEYBOARD` and
  `SCRY_TEST_TERMINAL_LOG` (Phase 02).
- Daemon behaviour is tested in process in `app/crates/scryned/tests/`
  (new `service.rs`; extend `daemon.rs`). Client and TUI
  tests go end to end in `app/integration-tests/tests/` (new
  `install.rs`, `getting_started.rs` and `docs.rs`); model tests sit
  beside their module. Visible states get review captures in the three
  themes of `tests/captures.rs`.
- A daemon terminal answers no keyboard query, so `scry tui` in a `Tty`
  sees no keyboard protocol. From Phase 03 the harness's client state
  marks `scryne` as already told, so earlier tests' screens stay as they
  are; the notice's own tests clear it.
- Change an existing test's expected text only where the output itself
  changed; Evidence lists each.
- Questions 03's recommendations are accepted and folded into the spec.
- Each phase ends with an Evidence block: modules changed, tests added,
  test count, check results, deviations, drafts used, and developer
  observations added to Phase 14.
- An agent never marks a developer observation passed, and an observation
  never stops the run.

## Gaps

- `app/crates/scry/src/tui/mod.rs:611`: ratatui-image owns the graphics query and drops replies it does not know; questions 03, 1.
- `app/crates/scry/src/tui/mod.rs:399`: Windows never pushes keyboard flags and needs no notice; questions 03, 2.
- `app/crates/scry/src/tui/link.rs:170`: every local attempt, the retries included, reads the descriptor without starting a daemon; questions 03, 3.
- `app/crates/scryne-protocol/src/descriptor.rs:10`: no program version without a token; questions 03, 4.
- `app/crates/scry/src/tui/navigator.rs:738`: Connect to this machine is offered only when a daemon answers; questions 03, 5.

## Phase 01 - Versions

Goal: `scry`, `scryned` and the protocol carry their own numbers, each version command prints the protocol, and `scry version` names `scry daemon retire` when a newer `scryned` is installed.

### Tasks
- [x] `scryned/Cargo.toml` 0.3.0 and `scry/Cargo.toml` 0.1.0 (questions
      03, 7); library crates stay 0.0.0.
- [x] `scryned`: the argument parser leaves `main.rs` for a library
      module `cli.rs` (`parse(&[&str]) -> Result<Command, Usage>`), so
      Phase 10's test can parse command lines. `scryned version` prints
      its version, protocol and build.
- [x] `scry`: `Cli` moves from `main.rs` to a library module `cli.rs`
      for the same reason. `scry --version` adds the protocol.
- [x] Seam `SCRYNED_TEST_VERSION` (`paths.rs`, beside
      `SCRYNED_TEST_PROTOCOL_VERSION`): the version `scryned version`
      prints and `daemonVersion` (`server/dispatch.rs:104`) gives.
- [x] `run::version`: through a local-route profile, run the `scryned`
      beside `scry` (`scryned_exe`). When it is newer than the daemon and
      speaks the same protocol, a `note` line names `scry daemon retire`.
      A protocol mismatch names `retire` and `scry daemon stop`
      (questions 03, 4). Compare `MAJOR.MINOR.PATCH` with a small parser
      in `scry`.
- [x] Update readers of the changed output: `platform/rows.sh:561`,
      `rows.ps1`, `tests/cli.rs`, `tests/conformance.rs:481`.

### Acceptance criteria
- A `scryned` unit test: `CARGO_PKG_VERSION`'s `MAJOR.MINOR` equals
  `scryne_protocol::types::VERSION` (spec Acceptance 1).
- `scryned/tests/daemon.rs`: `daemonVersion` follows the seam.
- `tests/cli.rs`: the three version commands print the protocol. Against
  a 0.3.0 daemon, with `SCRYNED_BIN` the built `scryned` claiming 0.3.9,
  `scry version` names `scry daemon retire`. Against a daemon speaking
  0.2 it names `retire` and `stop`. Through a remote route it compares
  nothing.
- Unit tests of the version comparison.

### Out of scope
- The install scripts (Phase 07).

### Risks / blockers
- The seam reaches only the process that reads it. The test sets it on
  `scry`'s side, so the daemon keeps 0.3.0.

### Notes
- 023 bumps `scryned` to 0.4.0 with the protocol.

### Evidence

- Modules added: `scryned/src/cli.rs` (`parse`, `Command`, `Token`,
  `Usage`, `USAGE`, `version_line`) and `scry/src/cli.rs` (`Cli` with its
  subcommands and `run`, moved from `main.rs`; `--version` adds the
  protocol and build). Both `main.rs` files now only parse and run.
- Modules changed: `scryned/Cargo.toml` 0.3.0, `scry/Cargo.toml` 0.1.0;
  `scryned/src/paths.rs` (`test_program_version`, `program_version`,
  seam `SCRYNED_TEST_VERSION`, `MAJOR.MINOR.PATCH`); `server/mod.rs`
  (`Adapters::daemon_version`, `Shared::daemon_version`);
  `server/dispatch.rs` (`daemonVersion` from it); `daemon.rs` (passes and
  logs the seam); `scry/src/run.rs` (`version`: `scry` line with its
  protocol, `note` lines; `remote_route`, `installed_scryned`,
  `parse_scryned_version`, `release`, `newer_installed`,
  `other_protocol`). Readers: `platform/rows.sh` and `rows.ps1` check
  `scry`'s and the daemon's lines by field; `tests/conformance.rs` reads
  the protocol from the `scryned` line; `docs/tui-walkthrough.md`
  Scenario 16's versions. `Paths` and `Adapters` literals in
  `scryned/tests/*` and `integration-tests/src/world.rs` gained the new
  fields.
- Output now: `scry --version` is `scry 0.1.0 (protocol 0.3, build dev)`;
  `scryned version` is `scryned 0.3.0 (protocol 0.3, build dev)`;
  `scry version` starts `scry 0.1.0 protocol 0.3` (tab-separated), then
  the daemon and `git` lines as before, then any `note` lines.
- Tests added: `scryned` `cli::tests::the_programs_major_and_minor_are_the_protocol_version`,
  `cli::tests::every_command_parses_and_anything_else_is_usage`,
  `cli::tests::the_version_line_names_the_protocol`;
  `scryned/tests/daemon.rs` `daemon_version_is_this_builds_unless_the_seam_names_another`;
  `scry` `cli::tests::the_arguments_are_consistent`,
  `cli::tests::version_names_the_protocol`,
  `cli::tests::command_lines_parse_and_unknown_ones_do_not`,
  `run::tests::releases_compare_by_number`,
  `run::tests::a_newer_scryned_of_the_same_protocol_names_retire`,
  `run::tests::scryned_version_lines_parse`; `tests/cli.rs`
  `the_version_commands_print_the_protocol`,
  `version_names_retire_when_a_newer_scryned_is_installed` (local note,
  same version none, remote route none),
  `version_names_retire_and_stop_when_the_daemon_speaks_another_protocol`.
  `paths::tests::overrides_win_empty_ones_are_ignored_and_relative_ones_fail`
  extended for the seam.
- Expected text changed in existing tests: none; `conformance.rs`'s
  reader and the rows scripts' check labels and matches changed (the
  `version: protocol` labels kept for `the_rows_scripts_expect_the_protocol_version_scry_prints`).
- Test count: 1202 before, 1215 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (allowed warnings
  only); `cargo deny check licenses` pass.
- Drafts used: questions 03, 4 (`scry version` compares the `scryned`
  beside it only through the local route; with no profile only the
  descriptor is read, so only a protocol mismatch is named) and 7
  (`scryned` 0.3.0, `scry` 0.1.0).
- Deviations: `scryned token` with wrong arguments (such as an empty or
  over-long label) now exits 2 with the usage, as other unknown command
  lines did, instead of 1; the parser decides it. An older `scryned`
  whose `version` names no protocol is not compared.
- Developer observations added to Phase 14: none.

## Phase 02 - The startup query and keyboard flags

Goal: one deadline covers the graphics and keyboard protocol queries, and with the protocol Scry pushes and pops `DISAMBIGUATE_ESCAPE_CODES` with `REPORT_ALTERNATE_KEYS`.

### Tasks
- [x] New `tui/probe.rs` (questions 03, 1). The graphics query runs as
      today. Then `CSI ? u` and `CSI c` are written together and read
      in raw mode to the Device Attributes reply, within what is left of
      the 1 s. With images off, the keyboard query runs alone. Parse the
      replies in a pure function over bytes.
- [x] `App` keeps the result: the picker and `Keyboard::{Present,
      Missing, NotAsked}`.
- [x] `KeyboardFlags::push` writes both flags. Push only when the
      protocol is present and `[keyboard] disambiguate` is true; pop as
      before.
- [x] Windows: no query and no push; `NotAsked` (questions 03, 2).
- [x] `tui/terminal.rs`: Alt+Shift with punctuation, reported with its
      shifted key, reaches the session shifted (Alt+Shift+/ as `ESC ?`).
- [x] Seams: `SCRY_TEST_KEYBOARD=present` stands in for the reply, and
      `SCRY_TEST_TERMINAL_LOG` names a file each push and pop is also
      written to.

### Acceptance criteria
- `probe` unit tests: a reply with `CSI ? 1 u`, one without, a reply
  split across reads, other replies before DA1, and a deadline that runs
  out (`Missing`).
- `KeyboardFlags` unit tests: push is `ESC [ > 5 u`, pop `ESC [ < 1 u`.
- `tests/getting_started.rs` (spec Acceptance 3): `scry tui` in a `Tty`
  with both seams logs that push and its pop at quit. With
  `disambiguate = false`, or with no seam (`Missing`), it logs nothing.
- A `terminal` unit test for Alt+Shift+/.

### Out of scope
- The notice and Keyboard shortcuts (Phase 03); the image check (04).

### Risks / blockers
- Reading standard input before the input thread starts must leave no
  bytes behind. A key typed during the query is dropped; say so in the
  module doc.

### Notes
- Ghostty, kitty, WezTerm and iTerm2 answer `CSI ? u`; Phase 14 watches
  them.

### Evidence

- Module added: `scry/src/tui/probe.rs` (`probe`, `Probed`, `Keyboard`,
  `DEADLINE`, `QUERY`, `replies`, `keyboard_in`; the graphics query moved
  here from `mod.rs`; seam `SCRY_TEST_KEYBOARD`, `present` or `missing`,
  documented where it is read; Unix reads standard input one byte at a
  time through `libc::poll` and `read`, so nothing past the Device
  Attributes reply is taken; a key typed during the query is dropped, as
  the module doc says).
- Modules changed: `tui/mod.rs` (`interactive` runs the probe, keeps its
  result in `App`, pushes only on `Present` with the setting;
  `disambiguates(setting, keyboard)`; `KeyboardFlags::push` writes
  `DISAMBIGUATE_ESCAPE_CODES | REPORT_ALTERNATE_KEYS`; push and pop are
  also appended to the file `SCRY_TEST_TERMINAL_LOG` names (`logged`);
  `write_ansi` returns the bytes; module doc and table row for `probe`);
  `tui/app.rs` (`keyboard`, `set_keyboard`, `NotAsked` until asked);
  `tui/suspend.rs` (`shift_restored`, applied in `terminal_event`);
  `tui/terminal.rs` (test only); `tui/config.rs` (`disambiguate`'s doc).
- Tests added: `scry` `tui::probe::tests::a_flags_reply_before_device_attributes_is_the_protocol`,
  `device_attributes_alone_is_no_protocol`,
  `a_reply_split_across_reads_is_put_together`,
  `other_replies_before_device_attributes_are_skipped`,
  `a_deadline_that_runs_out_is_no_protocol`,
  `the_query_asks_for_the_flags_then_device_attributes`;
  `tui::suspend::tests::an_upper_case_letter_reported_with_its_shifted_key_keeps_shift`;
  `tui::terminal::tests::alt_shift_punctuation_reaches_the_session_shifted`;
  `tests/getting_started.rs`
  `the_keyboard_flags_are_pushed_only_with_the_protocol_and_the_setting`
  (both seams log `ESC [ > 5 u` then `ESC [ < 1 u` at quit; no keyboard
  seam, the daemon's terminal answering Device Attributes alone, logs
  nothing; `disambiguate = false` logs nothing; on Windows nothing in
  every case).
- Expected text changed in existing tests:
  `tui::tests::the_keyboard_push_and_pop_bracket_the_session` (push
  `>1u` became `>5u`; `disambiguates` now takes the probe's answer
  instead of the platform).
- Test count: 1215 before, 1224 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (allowed warnings
  only); `cargo deny check licenses` pass.
- Drafts used: questions 03, 1 (one deadline, the graphics query then
  `CSI ? u` with `CSI c` in what is left of 1 s; images off, the keyboard
  query has the whole second) and 2 (Windows: no query, no push,
  `NotAsked`, the seam ignored).
- Deviations: `SCRY_TEST_KEYBOARD` also takes `missing`. Added
  `suspend::shift_restored`: with `REPORT_ALTERNATE_KEYS`, crossterm reads
  Ctrl+Shift+Z (`CSI 122:90;6u`) as Ctrl with `Z` and no Shift, which the
  bindings would take for Ctrl+Z; an upper-case letter now gets its Shift
  back, as crossterm gives it without the protocol. Alt+Shift+/ needed no
  change in `encode_key`: crossterm already reports Alt with `?`. The
  push is no longer sent blind; `docs/tui-design.md`'s keyboard notes
  (only `DISAMBIGUATE_ESCAPE_CODES`, pushed unasked) are left for Phase 12.
- Developer observations added to Phase 14: none (its keyboard row
  already covers Alt+Shift with punctuation in each terminal).

## Phase 03 - The keyboard notice and Keyboard shortcuts

Goal: a terminal without the keyboard protocol gets one notice per terminal program, About keeps it, and Keyboard shortcuts gives each missing key's alternative.

### Tasks
- [x] Client state (`persist.rs`): the terminal programs already told,
      keyed by `TERM_PROGRAM`, else `TERM`.
- [x] On `Missing`, for a program not yet told: a notice naming
      Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter with their
      alternatives, and the recommended terminals. Record it once shown.
- [x] About (`about.rs`): a Keyboard line, with the notice's text on
      `Missing`.
- [x] Keyboard shortcuts (`screen.rs`): without the protocol,
      Ctrl+Shift+Z undoes as Ctrl+Z does and Ctrl+Y redoes. It names the
      keys a terminal such as Ghostty keeps (Ctrl+Shift+P, Ctrl+Shift+F,
      Shift+PageUp and PageDown) with their alternatives, and on Windows
      says these keys arrive (questions 03, 2).
- [x] Finding (018 Phase 11): notices raised before the first frame (a
      glyph override's fallback, settings ignored, the keyboard notice)
      show one after another, the next at the next key, instead of the
      last replacing the rest. About lists them.
- [x] Harness: `World` and `Sandbox` mark `scryne` as told.

### Acceptance criteria
- `tests/getting_started.rs` (spec Acceptance 3): `scry tui` in a `Tty`
  with a fresh client state shows the notice. A second start with the
  same state does not. A different `TERM_PROGRAM` shows it again.
- `about` and `screen` unit tests: the Keyboard line, and Keyboard
  shortcuts' text on `Missing`, `Present` and `NotAsked`.
- An `editing` test: Ctrl+Z (Ctrl+Shift+Z without the protocol) undoes
  and Ctrl+Y redoes.
- An `app` test for the finding: two startup notices are each shown.

### Out of scope
- Changing any binding.

### Risks / blockers
- Earlier tests read the first screen's status line; the harness mark
  keeps it as it was.

### Notes
- Alternatives come from `commands.rs`'s bindings, so the text follows
  them.

### Evidence

- Module added: `scry/src/tui/keyboard.rs` (`terminal_program`:
  `TERM_PROGRAM`, else `TERM`; `notice`; `about_lines`; `help`;
  `RECOMMENDED`; each key's alternative read from `commands.rs`'s
  bindings, else its Ctrl+K sequence).
- Modules changed: `tui/persist.rs` (`State::told_terminals`, written
  only when not empty); `tui/app.rs` (`Startup`: every notice raised
  before the first frame, those waiting, the programs told;
  `startup_notice`, `tell_keyboard`, `startup_notices`, `told_terminals`;
  glyph override warnings each a startup notice); `tui/app/keys.rs` (after
  a key that said nothing of its own, or cleared the notice with Esc, the
  next startup notice shows); `tui/app/focus.rs` (`configure` loads the
  told programs and raises "the saved arrangement was reset" as a startup
  notice; `state` saves them); `tui/mod.rs` (`run` raises each settings,
  layouts, client state and theme notice on its own instead of joining
  them; `interactive` calls `tell_keyboard` after the probe; module table
  rows); `tui/about.rs` (`Start`: the keyboard and the startup notices; a
  Keyboard line, and an "At startup:" list without the keyboard notice);
  `tui/screen.rs` (`help_lines` takes the keyboard: a "Keys and this
  terminal" part); harness `integration-tests/src/world.rs` (`World::new`
  writes `told_terminals = ["scryne"]` into a private client directory;
  `World::fresh_client_state`).
- Tests added: `scry` `tui::keyboard::tests::the_program_is_term_program_else_term`,
  `the_notice_names_each_key_with_its_alternative_from_the_bindings`,
  `about_says_what_the_startup_query_found`;
  `tui::about::tests::the_keyboard_line_says_what_the_startup_query_found`,
  `about_lists_the_startup_notices`;
  `tui::screen::tests::keyboard_shortcuts_say_what_the_terminal_sends`
  (`Missing`, `Present`, `NotAsked` on and off Windows);
  `tui::app::tests::two_startup_notices_are_each_shown`,
  `the_keyboard_notice_is_raised_once_per_terminal_program`;
  `tui::editing::tests::without_the_protocol_ctrl_shift_z_undoes_as_ctrl_z_and_ctrl_y_redoes`;
  `tests/getting_started.rs` `the_keyboard_notice_shows_once_per_terminal_program`
  (fresh client state: shown, `scryne` recorded; next start: not shown;
  `TERM_PROGRAM=another-terminal`: shown again; Windows: never).
  `persist::tests::state_round_trips_through_a_file` extended.
- Expected text changed in existing tests: none.
  `the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  scrolls Keyboard shortcuts past the new part's lines (counted from
  `keyboard::help`) before looking for Close; `no_visible_label_says_session`
  passes `Missing` to `help_lines`.
- Test count: 1224 before, 1234 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (allowed warnings
  only); `cargo deny check licenses` pass.
- Drafts used: questions 03, 2 (Windows: `NotAsked`, no notice; About
  and Keyboard shortcuts say the keys arrive).
- Deviations: the notice is recorded once shown, so one waiting behind
  another startup notice when Scry quits is shown again next time. About
  gives the notice's keys a line each under the Keyboard line rather
  than its one long line: `dialog` sizes by lines, not wrapped rows, and
  the wrapped line pushed `Graphics:` off About in `captures::about`.
  Ctrl+Shift+F has no binding, so its alternative is Find in files'
  Ctrl+K s p; Shift+Enter's is the find bar's back arrow (not a command).
  `set_glyphs` (choosing a set later) still joins its warnings; it is not
  a startup notice. Captures of the notice and the help are Phase 11's
  (`41-first-start`, `43-help`).
- Developer observations added to Phase 14: none (its keyboard row
  already covers the notice once in a terminal without the protocol).

## Phase 04 - The image check

Goal: the first-start check shows a small image with the detected graphics protocol, and No turns inline images off until About or the setting turns them on.

### Tasks
- [x] The glyph check (`screen.rs` `glyph_check`, `app/keys.rs`): beside
      the samples, a small built-in image drawn through the graphics
      layer (`pixels.rs`) and the protocol's name. Ask whether it shows:
      Shows (default) or Does not show. Show no image row when
      `inline-graphics` is already false.
- [x] Does not show writes `[documents] inline-graphics = false` through
      `config::save` (a new `save_inline_graphics`, changing that key
      only) and turns images off now.
- [x] About: `Images: <protocol>` or `Images: off`, with Turn on, which
      writes `true` and detects again at the next start.
- [x] Help › Glyph check reopens both questions.

### Acceptance criteria
- `config` unit test: `save_inline_graphics` changes only that key.
- `app` tests: the image row's answers; no row when images are off;
  Turn on in About writes `true`.
- `tests/getting_started.rs` (spec Acceptance 3): `scry tui` with no
  `glyphs` set, answering Does not show, leaves `inline-graphics = false`
  in `tui.toml`. The next start draws no image.

### Out of scope
- Other graphics settings.

### Risks / blockers
- Images over an overlay must be cleared when it closes (`pixels.rs`
  clipping). If the dialog cannot carry one cleanly, stop and report.

### Notes
- A `Tty` gets half blocks. The protocol line names what was detected.

### Evidence

- Modules changed: `tui/config.rs` (`save_inline_graphics`: sets
  `[documents] inline-graphics` in a table, an inline table or a new
  `[documents]`, nothing else; `put` takes any TOML value; module doc);
  `tui/render.rs` (`SAMPLE`, 10×3 cells; `sample`: the built-in picture,
  made in code to the font's pixel size and encoded through `picture` as
  Preview's are); `tui/style.rs` (`sample_pixel`: the picture's colour
  bands, kept in the one module that names colours); `tui/app.rs`
  (`Effect::SaveInlineGraphics`; `sample`, made on first draw and dropped by
  `set_graphics`; the first-start overlay's `shows`); `tui/app/keys.rs`
  (`Overlay::GlyphCheck { shows }`; ←→ answer, Enter on Does not show turns
  images off now and saves `false`; About's `t` when off: `turn_images_on`
  saves `true`); `tui/actions.rs` (Glyph check reopens both questions);
  `tui/docview.rs` (`App::pictures_drawn`); `tui/screen.rs`
  (`glyph_check` returns its lines and the picture's line; `draw_sample`
  draws it only where it fits whole and unwrapped; `dialog_body`;
  `protocol_name`; About's `Images: <protocol> · cells W×H px`, or
  `Images: off` with Turn on images and Close buttons); `tui/mod.rs`
  (applies `SaveInlineGraphics`).
- Tests added: `scry` `tui::config::tests::saving_inline_graphics_changes_only_that_key`,
  `tui::render::tests::the_image_checks_picture_fills_its_cells`,
  `tui::style::tests::the_image_checks_picture_runs_through_its_colours_and_darkens_downwards`,
  `tui::app::tests::the_image_check_asks_whether_the_picture_shows`,
  `the_glyph_check_has_no_image_row_when_images_are_off`,
  `the_image_checks_picture_is_drawn_whole_or_not_at_all`,
  `about_turns_images_back_on` (key and button); `tests/getting_started.rs`
  `the_image_checks_no_turns_images_off_until_about_turns_them_on`
  (Does not show writes `inline-graphics = false`; the next start's Glyph
  check has no picture or question; About's Turn on writes `true`).
- Expected text changed in existing tests: `captures/05-about.capture`
  waits for `Images:` instead of `Graphics:` (About's line changed).
- Test count: 1234 before, 1242 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (allowed warnings
  only); `cargo deny check licenses` pass.
- Drafts used: none of questions 03.
- Deviations: the image question is asked only where Preview draws
  pictures (`pictures_off`): not with images off, and not in half blocks
  without truecolor (`COLORTERM`), where an RGB picture would break the
  16-colour rule the captures check and Preview shows text anyway. The
  end-to-end test sets `COLORTERM=truecolor`; Phase 11's `41-first-start`
  needs `env COLORTERM truecolor` for the picture. The picture is drawn
  only when it fits whole in the dialog, else the question stands alone.
  Turn on also turns images on for this run (with the graphics detected at
  this start, half blocks if images were off then). Esc on the first check
  keeps images on. `pixels.rs` is unchanged: the picture goes through
  `render::picture`, which uses it no more than before.
- Developer observations added to Phase 14: none (its image-check row
  covers the picture in each terminal). Risk: whether a Sixel or iTerm2
  picture clears when the dialog closes is that row's to see; Kitty's
  placeholders and half blocks are cells, redrawn like any other.

## Phase 05 - scryned service on Linux and macOS

Goal: `scryned service install`, `uninstall` and `status` manage a systemd user unit or a launchd agent that restarts the daemon on failure, and suggest `loginctl enable-linger` when linger is off.

### Tasks
- [x] New `scryned/src/service/` (`mod.rs`, `systemd.rs`, `launchd.rs`)
      with a `Runner` seam for the service programs and a home to write
      under. `cli.rs` gains `service install|uninstall|status`.
- [x] Linux: `scryned.service` in `$XDG_CONFIG_HOME/systemd/user`
      running `scryned serve`, `Restart=on-failure`; then `systemctl
      --user daemon-reload` and `enable`. The linger suggestion uses
      `launch::linger` and never runs `loginctl enable-linger`.
- [x] macOS: `~/Library/LaunchAgents/com.scryne.scryned.plist`,
      `KeepAlive` on failure; `launchctl bootstrap|bootout|print`.
- [x] Definitions carry the `SCRYNED_*` directory variables set at
      install. `install` starts it now unless a daemon answers, and says
      so (questions 03, 6).
- [x] `SCRYNED_TEST_SERVICE` names a file the binary records service
      commands in instead of running them. `SCRYNED_TEST_SERVICE_NAME`
      names the unit or agent.
- [x] CI (`.github/workflows/ci.yml`): `SCRYNE_TEST_REAL_SERVICE: "1"`
      on all three runners.

### Acceptance criteria
- `scryned/tests/service.rs` (spec Acceptance 2): under a temporary home,
  `install` writes the unit or plist with its exact text and runs the
  expected commands; `uninstall` removes both; `status` reports
  installed, running and neither. The linger suggestion appears with
  linger off and not with it on.
- With `SCRYNE_TEST_REAL_SERVICE=1` on Linux and macOS, a test installs
  under a test name and temporary daemon directories, sees the daemon
  answer, uninstalls it and finds it gone.

### Out of scope
- Windows (Phase 06).

### Risks / blockers
- `serve` fails when another daemon serves (`daemon.rs:82`). Give that
  exit its own status and keep the unit and agent from restarting on it.
- A CI runner without a user manager fails the real test. Report it; do
  not skip.

### Notes
- `ExecStart` names `current_exe`, the installed path.

### Evidence

- Modules added: `scryned/src/service/mod.rs` (`Service` with
  `from_env`, `definition`, `text`, `install`, `uninstall`, `status`,
  `unit_name`; `Manager::{Systemd, Launchd}` with `native` and
  `default_name`; the `Runner` seam with `Kind::{Query, Change}`, `Ran`,
  `Native`, and `Recorder` for `SCRYNED_TEST_SERVICE`, which appends each
  command line as a JSON array and answers queries as on a system where
  nothing is loaded and linger is off; `recorder`; `current_uid`;
  `SERVICE_VARIABLE`; `SCRYNED_TEST_SERVICE_NAME` read and checked in
  `from_env`), `service/systemd.rs` (the unit, its quoting, `install`:
  write, `daemon-reload`, `enable`, `start` unless a daemon answers, then
  the linger suggestion; `uninstall`: `disable --now`, remove,
  `daemon-reload`; `state` from `is-active`) and `service/launchd.rs`
  (the plist with `RunAtLoad`, `KeepAlive` `SuccessfulExit` false and
  `StandardErrorPath` on the daemon's log; `install`: `print`, `bootout`
  when loaded, `bootstrap gui/<uid>` unless a daemon answers; `uninstall`:
  `bootout` when loaded, remove; `state` from `print`).
- Modules changed: `cli.rs` (`service install|uninstall|status`,
  `Command::Service`, `ANOTHER_SERVES` = 3, usage); `main.rs` (runs
  `service` on Unix through `Native` or the recorder; Windows says it is
  not available yet, for Phase 06; `serve` exits 3 when another daemon
  serves, 0 with `SCRYNED_SERVICE` set); `daemon.rs` (`AnotherServes`,
  the writer lock's refusal); `launch.rs` (`linger_of(uid, loginctl)`,
  which `linger` and the service's suggestion share); `lib.rs`;
  `.github/workflows/ci.yml` (`SCRYNE_TEST_REAL_SERVICE: "1"` on the
  three runners).
- Tests added: `scryned/tests/service.rs`
  `systemd_install_writes_the_unit_enables_and_starts_it`,
  `the_linger_suggestion_appears_only_with_linger_off`,
  `launchd_install_writes_the_agent_and_bootstraps_it`,
  `install_starts_nothing_when_a_daemon_answers`,
  `uninstall_stops_the_service_and_removes_its_definition`,
  `status_reports_installed_running_and_neither`,
  `definitions_carry_the_directories_set_at_install`,
  `definitions_quote_and_escape_paths` (these eight on every platform,
  both managers, a scripted runner, a temporary home);
  `the_binary_records_its_service_commands_through_the_seam` and
  `the_binary_runs_the_service_programs_on_its_path` (Unix: the built
  `scryned` with a cleared environment, a temporary HOME and
  `XDG_CONFIG_HOME`, and a `PATH` holding only fake `systemctl`,
  `launchctl` and `loginctl` that record their arguments; with the seam
  they never run); `serve_exits_with_its_own_status_when_another_daemon_serves`;
  `the_real_service_serves_until_it_is_uninstalled` (Linux and macOS,
  only with `SCRYNE_TEST_REAL_SERVICE=1`, under `scryned-test-<pid>` and
  temporary daemon directories; never run locally); `service::systemd::tests::words_are_quoted_and_escaped_as_systemd_reads_them`.
  `cli::tests::every_command_parses_and_anything_else_is_usage` extended.
- Expected text changed in existing tests: none.
- Test count: 1242 before, 1255 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (allowed warnings
  only); `cargo deny check licenses` pass.
- Drafts used: questions 03, 6 (the unit and agent run `scryned serve`
  in the foreground with the `SCRYNED_*` directories set at install;
  `install` starts the service now unless a daemon answers, and then says
  it starts at the next login).
- Deviations: the definitions also set `SCRYNED_SERVICE` to their name.
  `scryned serve` exits 3 when another daemon serves; with
  `SCRYNED_SERVICE` set it exits 0 instead, because launchd's `KeepAlive`
  cannot exclude one exit status, so neither manager restarts it into the
  same refusal (systemd needs no `RestartPreventExitStatus`). The unit
  sets `WorkingDirectory=~` and the agent the home, as a detached daemon
  uses. `uninstall` stops the service's daemon (`disable --now`,
  `bootout`), ending its sessions; a daemon `scryned start` started is
  not touched. On macOS, when a daemon already answers, the plist is
  written but not loaded; launchd loads it at the next login.
  `SCRYNED_TEST_SERVICE_NAME` replaces the whole name (`<name>.service`,
  or the label). The linger query goes through the runner
  (`launch::linger_of`) instead of `launch::linger`, so tests answer it.
  The real test sets `XDG_RUNTIME_DIR=/run/user/<uid>` when a CI step
  lacks it. Windows' real-service test is Phase 06's, though CI now sets
  the variable there too.
- Developer observations added to Phase 14: none (its row after a reboot
  and login covers systemd with and without linger and launchd).
- Risk: whether the GitHub Ubuntu runner has a reachable user manager
  (`systemctl --user`) and the macOS runner a `gui/<uid>` domain is seen
  only in CI; a failure there is to be reported, not skipped.

## Phase 06 - scryned service on Windows

Goal: on Windows, `scryned service install` registers a logon task running `scryned start`, falls back to the `Run` value when the task needs administrator rights, and `uninstall` and `status` cover both.

### Tasks
- [x] `service/windows.rs`: a Task Scheduler XML for the current user,
      with a logon trigger for that user, `InteractiveToken`,
      `LeastPrivilege`, no restart and no time limit, running
      `scryned.exe start`. Register it with `schtasks /Create /XML /F`.
- [x] When `schtasks` is refused for want of rights, write
      `scryned start` to the `Run` key with `reg add`, and say which was
      done.
- [x] `install` runs `scryned start` once (questions 03, 6).
      `uninstall` removes the task and the value. `status` reports
      which is installed and whether a daemon answers.
- [x] `docs/platform-testing.md`: the Windows rows name the task.

### Acceptance criteria
- `scryned/tests/service.rs`, on every platform through the seam: the
  task XML's exact text and the `schtasks` arguments. A refused
  `schtasks` leads to `reg add` with the quoted path. `uninstall` and
  `status` cover both.
- With `SCRYNE_TEST_REAL_SERVICE=1` on Windows (spec Acceptance 2): a
  test registers the task under a test name and starts it with
  `schtasks /Run`. It sees the daemon answer, stops it, removes the task
  and finds it gone.

### Out of scope
- A Windows service in session 0 (questions 02, 2).

### Risks / blockers
- A task's action takes no environment, so the real test's daemon uses
  the runner's default directories. Stop it with `scry daemon stop`.
- The runner's account is an administrator, so the `Run` fallback is
  covered by the seam only; Phase 14 checks a standard user.

### Notes
- The definitions are built as text, so Linux tests check them too.

### Evidence

- Modules added: `scryned/src/service/windows.rs` (`RUN_KEY`, `path`:
  `<name>-task.xml` in the daemon's state directory, `account`
  (`USERDOMAIN\USERNAME`), `task` (the XML: a `LogonTrigger` and an
  `InteractiveToken`/`LeastPrivilege` principal for that account,
  `IgnoreNew`, battery limits off, `ExecutionTimeLimit` `PT0S`, no
  `RestartOnFailure`, `Exec` of `scryned.exe start`), `encoded` (UTF-16LE
  with a BOM, as Task Scheduler writes), `run_command`, `install`,
  `uninstall`, `status`).
- Modules changed: `service/mod.rs` (`Manager::TaskScheduler`, native on
  Windows, default name `scryned`; `Service.user`; `from_env` takes
  `USERPROFILE` when `HOME` is unset and reads the account for the task;
  `status` per manager; the shared `said`; module and recorder docs);
  `service/launchd.rs` (`escaped` shared with the task); `main.rs`
  (`service` on every platform, with `uid` 0 on Windows); `cli.rs` (usage
  names the Windows logon task, and says only Linux and macOS
  `uninstall` stop the daemon); `docs/platform-testing.md` (W18 names the
  task `scryned` and the `Run` value, and says to uninstall them before
  that row).
- Tests added: `scryned/tests/service.rs`
  `the_logon_task_is_registered_from_its_xml_and_scryned_starts`,
  `a_refused_task_falls_back_to_the_run_value`,
  `the_logon_task_and_run_value_are_uninstalled_and_reported`,
  `the_task_names_its_user_and_what_it_cannot_carry` (every platform,
  through the scripted runner and a temporary home);
  `the_binary_records_the_logon_task_through_the_seam` (Windows: the
  built `scryned` with `SCRYNED_TEST_SERVICE` and temporary
  directories); `integration-tests/tests/lifecycle.rs`
  `the_logon_task_starts_a_daemon_until_it_is_uninstalled` (Windows, only
  with `SCRYNE_TEST_REAL_SERVICE=1`; never run locally). Extended:
  `install_starts_nothing_when_a_daemon_answers` (the task too),
  `definitions_quote_and_escape_paths` (the task's `Command`).
- Expected text changed in existing tests: none.
- Test count: 1255 before, 1259 after (`cargo test --workspace`, Linux;
  the two Windows tests are not built here).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass (they compile the Windows-only tests);
  `cargo audit` pass (8 allowed warnings); `cargo deny check licenses`
  pass.
- Drafts used: questions 03, 6 (the task runs `scryned start`, and
  `install` runs it once unless a daemon answers).
- Deviations: `install` falls back to the `Run` value whenever
  `schtasks /Create` runs and fails, quoting what it said. It does not
  check for an access-denied message, because `schtasks` gives the same
  exit status for every error and words its messages in the system's
  language. When the task is registered, `install` deletes a `Run` value
  left from an earlier fallback. When the task is refused, the XML file is
  removed. A task or value passes no environment, so when `SCRYNED_*`
  directories are set at install, `install` names them and says they
  reach a logon start only from the Windows user environment.
  `uninstall` leaves a running daemon alone, because it is not the
  task's, and says that `scry daemon stop` stops it. The real Windows test
  is in `integration-tests/tests/lifecycle.rs`, not `scryned/tests/`,
  because it stops the daemon with `scry daemon stop`. It uses the
  account's default daemon directories, as the plan's risk says.
- Developer observations added to Phase 14: none. Its reboot-and-login
  row already covers the logon task and the `Run` value as a standard
  user. That row should also note whether a console window flashes at
  logon: `scryned.exe` is a console program, and the task and the value
  both run it directly.
- Risk: the real test needs CI's Windows account logged on
  interactively, since an `InteractiveToken` task runs only then. If the
  runner has no interactive session, `schtasks /Run` will not start the
  daemon; per the run rules that is to be reported, not skipped.

## Phase 07 - Install scripts

Goal: `scripts/install.sh` and `scripts/install.ps1` build and install both programs into a prefix, print their versions, and say when the prefix is off `PATH` or the running daemon is older or of another protocol.

### Tasks
- [x] `install.sh`: `cargo build --release -p scry -p scryned` in
      `app/`, then copy both into `--prefix` (default `~/.local/bin`),
      replacing the old ones and keeping no copies. `--bin DIR` takes
      built programs instead, as `tui-sandbox.sh` does.
- [x] `install.ps1`: the same in PowerShell. A running `.exe` is
      renamed to `*.old`, and old `*.old` files are deleted at the next
      install (questions 03, 8). Not run on this host (no PowerShell);
      CI's Windows runner runs it through `tests/install.rs`.
- [x] Both print `scry --version` and `scryned version` from the prefix
      and say when the prefix is not on `PATH`. They repeat the installed
      `scry version`'s `note` lines (Phase 01).
- [x] `integration-tests/bundle/make.sh`: include both scripts.

### Acceptance criteria
- `tests/install.rs` (spec Acceptance 1), with `install.sh` on Linux and
  macOS and `install.ps1` on Windows. Each runs with `--bin` and the
  built programs into a temporary prefix, with a temporary HOME and a
  `PATH` without the prefix. Then:
  - the output names both versions, the protocol, and the prefix
    missing from `PATH`;
  - the installed `scry version` and `scryned version` run;
  - a second install leaves only the two programs (and, on Windows, at
    most the `*.old` of a running one);
  - with a running daemon and an installed `scryned` claiming 0.3.9,
    the output names `scry daemon retire`. With a daemon speaking 0.2,
    it names `retire` and `stop`.
- On Windows, a reinstall while the installed `scryned` runs succeeds,
  and the daemon keeps answering.

### Out of scope
- `curl | sh` and packages (`TODO.md`).

### Risks / blockers
- A release build takes minutes, so tests use `--bin`. The walkthrough
  runs a real build.

### Notes
- Run `install.ps1` with `-NoProfile -ExecutionPolicy Bypass`.

### Evidence

- Added: `scripts/install.sh` (`--prefix`, default `~/.local/bin`;
  `--bin DIR`, otherwise `cargo build --release -p scry -p scryned` in
  `app/`, taking `CARGO_TARGET_DIR` into account; each program copied to
  `.<name>.installing.<pid>` in the prefix and renamed over the old one,
  so a running `scryned` keeps its file and nothing is left half-written;
  prints `scry --version` and `scryned version` from the prefix; says
  `<prefix> is not on PATH` comparing each `PATH` entry's physical path;
  runs the installed `scry version` with `SCRYNED_BIN` the installed
  `scryned` and repeats its `note` lines as `install: ...`).
  `scripts/install.ps1` (`-Prefix`, default `%USERPROFILE%\.local\bin`;
  `-Bin`; deletes `*.exe.old` first and says when one still runs; a
  program it cannot delete is renamed to `*.exe.old` and named; when
  `*.exe.old` also runs it stops and names `scry daemon retire` and
  `stop`; the same versions, `PATH` check and notes).
  `app/integration-tests/tests/install.rs`.
- Changed: `integration-tests/src/daemons.rs`
  (`ChildDaemon::spawn_program`, `serve_program`: `scryned serve` from
  another program, the installed one); `bundle/make.sh` (bundles both
  scripts); `tests/platform.rs` (the scripts parse);
  `docs/platform-testing.md` (the test table names `tests/install.rs` and
  the install scripts' parse checks).
- Tests added: `tests/install.rs`
  `an_install_prints_the_versions_and_a_prefix_off_path` (versions,
  protocol, prefix off `PATH`, the installed `scry version` and `scryned
  version` run, a second install leaves only the two programs and, with
  the prefix on `PATH`, says nothing about it),
  `an_install_names_retire_when_the_running_daemon_is_older`
  (`SCRYNED_TEST_VERSION=0.3.9`; the same version names nothing),
  `an_install_names_retire_and_stop_when_the_daemon_speaks_another_protocol`,
  `a_reinstall_while_the_installed_scryned_runs_keeps_the_daemon` (every
  platform, not only Windows: the installed `scryned serve` keeps
  answering; on Windows `scryned.exe.old` is left and the next install,
  after the daemon ends, deletes it). `tests/platform.rs`
  `the_install_script_parses_and_passes_shellcheck`,
  `install_ps1_parses_in_powershell` (skipped here: no `pwsh`; CI's
  three runners have it).
- Expected text changed in existing tests: none.
- Test count: 1259 before, 1265 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (8 allowed warnings);
  `cargo deny check licenses` pass.
- Drafts used: questions 03, 4 (the scripts run the installed `scry
  version` and repeat its notes) and 8 (a running `.exe` renamed to
  `*.old`, deleted at the next install once nothing runs it).
- Deviations: the scripts set `SCRYNED_BIN` to the installed `scryned`
  for the `scry version` they run, so a `SCRYNED_BIN` in the user's
  environment does not change what is compared. `install.ps1` has not run
  on any host yet; its first run is CI's Windows runner.
- Developer observations added to Phase 14: none.

## Phase 08 - Starting Scry

Goal: `scry` alone opens the TUI on a terminal, `scry tui` starts a stopped local daemon and says so, and a new machine's empty state offers Connect to this machine.

### Tasks
- [x] `scry::cli`: `command` becomes optional. With none, when standard
      input and output are terminals (`IsTerminal`), run `scry tui` with
      its defaults and `--connection`. Otherwise print the help and exit
      2. `scry help` and `--help` print the help.
- [x] `tui/link.rs` `endpoint`: a local route's first attempt and
      Reconnect start the daemon as `scry login` does (`local_daemon(..,
      true)`), but no backoff retry does (questions 03, 3). An update
      tells the model, and the status line says `Started scryned on this
      machine`. A remote route never starts one. Update the module doc.
- [x] `navigator.rs` empty state: Connect to this machine also when
      `scryned_exe` exists (questions 03, 5).
- [x] The `Tui` help text: drop "never starts a daemon" and
      "prototype".

### Acceptance criteria
- `tests/getting_started.rs` (spec Acceptance 3):
  - in the sandbox with both daemons stopped and `SCRYNED_BIN` the
    built `scryned`, `scry tui` starts alpha, shows the status line and
    connects; beta's daemon stays stopped;
  - after `scry daemon stop` with the TUI open, alpha stays stopped
    until Reconnect;
  - `scry` in a `Tty` opens the TUI; `scry` with piped streams prints the
    help and exits 2; `scry help` exits 0.
- A navigator test: with no profiles and `scryned` beside `scry`, the
  empty state offers Connect to this machine.

### Out of scope
- Starting remote daemons.

### Risks / blockers
- Started daemons outlive the test. Stop them with `scry daemon stop`,
  which works on every platform; `stop_detached` is Linux-only.

### Notes
- `World` keeps `SCRYNED_BIN` pointing at no program, so other tests
  start nothing.

### Evidence

- Modules changed: `scry/src/cli.rs` (`Cli::command` optional; `bare`:
  with none, `scry tui` with its defaults when standard input and output
  are terminals, else the long help on standard error and exit 2;
  `SNAPSHOT_WAIT`; `dispatch` takes the connection and the command; the
  `Tui` help drops "prototype" and "never starts a daemon"; the top help
  says `scry` alone is `scry tui` on a terminal); `run.rs`
  (`local_started`: `local_daemon` and whether `launch::start` started
  the daemon); `tui/link.rs` (`Dialer::starts`; `work` passes `start` to
  the first attempt and after `Reconnect`/`ReconnectAsking`, never after
  the backoff; `endpoint` returns whether it started one and a remote
  route never does; `open`, for jobs, never starts; `session`; module
  doc); `tui/model.rs` (`Update::Started`); `tui/app.rs` (`STARTED`,
  `daemon_started`); `tui/app/connection.rs`; `tui/mod.rs`
  (`this_machine_serves`: a daemon answers or `scryned_exe` is a file,
  for the probe and `--snapshot`; dialers `starts: true`; module table);
  `tui/navigator.rs` (docs). Harness: `daemons.rs` (`ChildDaemon::stop`,
  which `Drop` calls), `sandbox.rs` (`Sandbox::stop_daemon`,
  `Sandbox::scry_in_tty`, which `tui_with` now uses);
  `captures/24-empty-states.capture` (its comment).
- Tests added: `scry` `cli::tests::no_command_on_a_terminal_is_tui`,
  `tui::app::tests::the_status_line_says_when_the_local_daemon_was_started`;
  `tests/getting_started.rs`
  `scry_tui_starts_the_local_daemon_but_no_retry_and_never_a_remote_one`
  (both daemons stopped: alpha started, `Started scryned on this
  machine`, connected, beta stays stopped; after `scry daemon stop` a
  retry shows `no local daemon is running` and alpha stays stopped for
  4 s more; Reconnect all starts alpha only),
  `scry_alone_opens_the_tui_on_a_terminal_and_otherwise_prints_the_help`;
  `tests/navigator.rs`
  `connect_to_this_machine_is_offered_when_scryned_is_beside_scry`
  (`SCRYNED_BIN` empty, so the `scryned` beside `scry`; it connects).
  `cli::tests::command_lines_parse_and_unknown_ones_do_not` extended.
- Expected text changed in existing tests: `navigator.rs`
  `add_workspace_for_this_machine_asks_nothing_and_connects` now finds
  Connect to this machine in the empty state (`scryned` is there to
  start); `connect_to_this_machine_once_a_daemon_answers` checks the
  offer in a TUI whose `SCRYNED_BIN` names no program, then connects
  from a second one with the built `scryned`, which the login needs to
  mint the token.
- Test count: 1265 before, 1270 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (8 allowed
  warnings); `cargo deny check licenses` pass.
- Drafts used: questions 03, 3 (the first attempt and Reconnect start
  the local daemon, the backoff's retries do not) and 5 (Connect to this
  machine also when `scryned` is installed beside `scry`).
- Deviations: `Dialer` gained `starts`, true for `scry tui`'s dialers.
  The in-process tests (`tests/tui.rs`, `tests/editing.rs`) set it false:
  with it, a local dialer whose daemon is gone launched whatever
  `scryned` sat beside the test binary, so those tests would start
  daemons from the test process. The started line waits behind a startup
  notice still showing or waiting and replaces any other notice; it is
  not listed in About's startup notices. A dialer with no token stored
  is refused before any start. `scry` with no command and no terminal
  writes the help to standard error, as clap does for a missing
  command; `scry help` and `--help` write it to standard output.
- Developer observations added to Phase 14: none.
- Risk: on Windows `Sandbox::stop_daemon` kills beta's and alpha's
  `scryned serve`, leaving their descriptors as a crash does; whether
  `scry tui` starts alpha over the stale descriptor there is seen first
  on CI's Windows runner.

## Phase 09 - Detect profiles

Goal: `scry tui` and `scry profiles --detect` ask the daemon to detect its profiles again, so an agent installed after the daemon started is listed without a restart.

### Tasks
- [x] Finding (021 Phase 14): `Cmd::DetectProfiles` (Detect profiles,
      Agents, needs a workspace) sends `profile.detect` through the
      link. The status line says what appeared and went, or that nothing
      changed.
- [x] The no-profile dialog (`sessions.rs` `how_to_add_profile`) offers
      Detect profiles beside Edit workspace settings….
- [x] `scry profiles --detect`: detect, print what appeared and went,
      then list as today.

### Acceptance criteria
- `tests/arrangement.rs`: with detection on and a fixture agent put on
  the daemon's `PATH` after it starts, New agent lists it only after
  Detect profiles.
- `tests/cli.rs`: `scry profiles --detect` prints the new profile as
  `added`.
- A `commands` unit test: Detect profiles is in the palette and the
  dialog.

### Out of scope
- Detecting on a timer.

### Risks / blockers
- None known.

### Notes
- `profile.detect` exists (`methods.rs:1910`); only the clients are new.

### Evidence

- Modules changed: `scry/src/tui/commands.rs` (`Cmd::DetectProfiles`,
  `profile.detect`, Agents, Ctrl+K a d, `Needs::Workspace`; `ALL` 108);
  `tui/workspaces/manage.rs` (`check_workspace`: refused when the
  workspace is not connected); `tui/actions.rs` (runs it);
  `tui/sessions.rs` (`Found`, `detected_text`, `App::detect_profiles`,
  `App::detected`; the no-profile dialog offers `d` Detect profiles after
  Edit workspace settings… and a line saying what it does; module doc);
  `tui/editing.rs` (`Answer::DetectProfiles`); `tui/attachments.rs`
  (`Command::DetectProfiles`); `tui/link.rs` (`detect`, `Detecting`,
  `profile_name`: the worker calls `profile.detect`, names the rows that
  went from its view at once and those that appeared once the journal
  events are applied, then sends `Update::Detected`; a pending one after
  a resync is sent after the snapshot; module doc); `tui/model.rs`
  (`Update::Detected`); `tui/app/connection.rs`; `tui/mod.rs` (module
  table); `scry/src/cli.rs` (`Profiles { detect }`); `terminal.rs`
  (`profiles(.., detect)`: `added`/`removed` and the ID, tab-separated,
  then the list). Harness: `sandbox.rs` (`Sandbox::install_detected`;
  `detecting` sets `env.SHELL` to a missing name in its `bin`, so no
  login shell of the developer's is detected).
- Tests added: `scry` `cli::tests::profiles_detects_first_only_when_asked`,
  `tui::commands::tests::detect_profiles_is_an_agents_command_on_a_workspace`,
  `tui::sessions::tests::detect_profiles_is_in_the_palette_and_the_no_profile_dialog`
  (palette row enabled; the link command and `Detect profiles on alpha…`;
  status lines for appeared and went, nothing changed and a refusal;
  beta not connected refused; the dialog's choices and `d`);
  `tests/cli.rs` `profiles_detect_prints_what_appeared_and_went_then_lists`
  (`added\tclaude`, then `removed\tcodex`, then nothing);
  `tests/arrangement.rs`
  `an_agent_installed_after_the_daemon_started_is_listed_after_detect_profiles`
  (Codex absent from New agent here, Detect profiles from the palette,
  `Detect profiles on alpha: Codex appeared`, then listed).
- Expected text changed in existing tests: `app::tests::the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  scrolls 59 lines, not 58, past Keyboard shortcuts' Agents commands
  (one more row).
- Test count: 1270 before, 1275 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (8 allowed
  warnings); `cargo deny check licenses` pass.
- Drafts used: none of questions 03.
- Deviations: the status line names profiles by their rows' names
  (`Codex`), falling back to the ID; `scry profiles --detect` prints IDs.
  The dialog's new line reads "Detect profiles looks again for agents
  (or shells) installed since the daemon started." Detect profiles is
  not added to any context menu (the plan names the palette and the
  dialog). The 37 and 38 captures are unchanged as scripts; 38's
  no-profile capture now shows the new button (Phase 11 adds
  `44-detect`).
- Developer observations added to Phase 14: none.

## Phase 10 - README, the guide and help

Goal: the README says `scry` to start and names the recommended setup, `docs/getting-started.md` covers its ten sections in order, and a test parses every command line in both.

### Tasks
- [x] `README.md`: `scry` to start; install with `scripts/install.sh`
      or `install.ps1`; the recommended setup; a link to the guide.
      Replace the stale protocol 0.2 text.
- [x] `scry tui --help` names the same setup. One constant in `scry`
      holds the text.
- [x] `docs/getting-started.md`, with the spec's ten sections in order.
      It points at the empty states rather than repeating them. Files
      come from `scry/src/dirs.rs` and `scryned/src/paths.rs`.
- [x] `app/README.md`: protocol 0.3, the install scripts and
      `scryned service`.
- [x] `integration-tests/bundle/make.sh`: include `README.md` and the
      guide.

### Acceptance criteria
- `tests/docs.rs` (spec Acceptance 4): every `scry` and `scryned`
  command line in `README.md` and the guide, in fenced blocks and inline
  code, parses with `scry::cli` or `scryned::cli`. The guide's `##`
  headings are the ten sections in order. The README and
  `scry tui --help` each name Ghostty, kitty, WezTerm, iTerm2,
  `JetBrainsMono Nerd Font Mono`, `extended-keys on`, `set-clipboard on`
  and `allow-passthrough on`. Neither calls `scry tui` a prototype.

### Out of scope
- The walkthrough (Phase 12).

### Risks / blockers
- Placeholders such as `<name>` do not parse. The guide uses real
  examples, or the test skips lines marked as templates.

### Notes
- The sandbox walkthrough stays separate (spec Documentation 3).

### Evidence

- Modules changed: `scry/src/cli.rs` (`RECOMMENDED_SETUP`, the one
  constant holding the setup text, shown by `scry tui --help` and `-h`
  through `after_help`; `parses(&[&str])`, which takes a command line
  without the program's name and counts a help or version request as
  taken, so the test needs no `clap` of its own).
- Documents: `README.md` rewritten: what Scryne is, Install and start
  (`scripts/install.sh`, `install.ps1`, then `scry`; `scryned service
  install`), Recommended setup, a link to the guide; the stale "rebuilt to
  serve protocol 0.2" text gone. New `docs/getting-started.md`, the ten
  sections in order, pointing at the empty states and dialogs; Files from
  `dirs.rs`, `paths.rs`, `persist.rs`, `config.rs`, `layout.rs`,
  `recovery.rs`, `files.rs` and `log.rs`. `app/README.md`: protocol 0.3,
  Versions, Install (both scripts, `scryned service`), the crates table.
  `integration-tests/bundle/make.sh` bundles `README.md` and
  `docs/getting-started.md` at their paths. `docs/platform-testing.md`:
  a `tests/docs.rs` row.
- Tests added: `scry` `cli::tests::parses_takes_help_and_version_and_refuses_the_rest`,
  `cli::tests::tui_help_names_the_recommended_setup`; `tests/docs.rs`
  `the_extractor_finds_fenced_and_inline_command_lines`,
  `every_command_line_in_the_readme_and_the_guide_parses` (and that the
  README has `scry` and the guide `scryned service`, `scry login`,
  `scry report` and `scry version`),
  `the_guide_has_its_ten_sections_in_order_and_the_readme_links_it`,
  `the_guides_settings_examples_are_settings_the_daemon_takes` (each
  `toml` block parses with `scryned::settings::Settings::parse`, watch
  patterns compiled),
  `the_readme_and_tui_help_name_the_recommended_setup` (the built
  `scry tui --help`; neither says "prototype", the `prototypes/` folder
  aside).
- Expected text changed in existing tests: none.
- Test count: 1275 before, 1282 after (`cargo test --workspace`, Linux:
  1281 in the full run, then the settings-examples test, run alone).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (8 allowed
  warnings); `cargo deny check licenses` pass.
- Drafts used: none built here; the guide describes questions 03, 3
  (Reconnect starts the local daemon), 5 (Connect to this machine on a
  new machine), 6 (`install` starts the daemon now) and 8 (`*.exe.old`) as
  implemented.
- Deviations: the test reads a fenced line of `scry` alone as a command,
  but an inline span of a program's name alone (`scryned`) as prose. No
  template marker was needed: the guide uses real examples (a 22-character
  ID, a 64-digit pin). So that every inline command parses, the guide
  names retiring in prose and shows `scry daemon retire --rev` whole in a
  block. `scry --connection` is documented for the command line only.
  The guide's watch-rule example (`kind = "command"`, a password prompt
  and a sign-in URL with `until`) and `[profiles.claude-plan]` are parsed
  as settings but not run; Phase 12's walkthrough follows the guide in
  the sandbox.
- Developer observations added to Phase 14: none (its cross-machine row
  already follows the guide).

## Phase 11 - Review captures

Goal: captures show 022's visible states in the three themes.

### Tasks
- [x] New scripts, each in `tests/captures.rs`:
  - `41-first-start`: the glyph check with its image row, the keyboard
    notice, and a second startup notice after a key;
  - `42-starting`: `Started scryned on this machine`, and the empty
    state with Connect to this machine;
  - `43-help`: About with the Keyboard and Images lines, and Keyboard
    shortcuts without the protocol;
  - `44-detect`: the no-profile dialog with Detect profiles, and the
    status line after a detection.
- [x] Fix differences from the mockup in 022's elements.

### Acceptance criteria
- Each capture renders in tokyo-night, catppuccin-latte and terminal,
  with RGB checked under 16 colours and `NO_COLOR`.

### Out of scope
- Visual judgment (Phase 14).

### Risks / blockers
- The notice needs a client state without the harness mark. Document
  the capture step in `captures/README.md`.

### Notes
- `SCRYNE_CAPTURES` per `captures/README.md`.

### Evidence

- Scripts added: `captures/41-first-start.capture` (captures
  `first-start`, `next-notice`), `42-starting.capture` (`started`,
  `connect`), `43-help.capture` (`about`, `shortcuts`),
  `44-detect.capture` (`no-profile`, `detected`), each under tokyo-night,
  catppuccin-latte and terminal.
- Modules changed (harness): `integration-tests/src/capture.rs` (leading
  steps `first-start`: no `--glyphs` and the client state removed, the
  start waiting for the Glyph check, which covers the navigator; `stopped
  alpha`: alpha's daemon stopped, `SCRYNED_BIN` the built `scryned`, the
  daemon `scry tui` starts stopped at the end as `empty`'s is; `setting`
  before every other step is leading, written after the theme and read at
  the first start; `Setup::settings`, `first_start`, `stopped`; refusals
  beside `empty`, `glyphs`, `restart` and `daemon-env alpha`; the `terminal` theme's
  RGB check runs with `COLORTERM` empty); `src/sandbox.rs`
  (`started_showing` takes `scry tui`'s arguments, not a glyph set);
  `captures/README.md` (the harness's keyboard mark and how
  `first-start` removes it, the new steps, the checks);
  `tests/captures.rs` (four scripts listed; `GETTING_STARTED`).
- Tests added: `tests/captures.rs`
  `first_start_glyph_and_image_check_and_startup_notices`,
  `starting_the_local_daemon_and_connect_to_this_machine`,
  `about_and_keyboard_shortcuts_without_the_keyboard_protocol`,
  `detect_profiles_in_the_no_profile_dialog_and_its_status_line`,
  `first_start_starting_help_and_detect_profiles_have_review_captures`.
  `capture::tests` extended: leading `setting`, `first-start` and
  `stopped alpha`, and their refusals.
- Expected text changed in existing tests: `capture::tests`
  `a_setting_is_appended_for_a_later_restart_to_read` (a `setting` with
  no restart after it is refused only after another step; before every
  step it now leads); `a_script_runs_once_or_once_per_theme_and_is_checked_without_rgb`
  (a truecolor script's `terminal` check runs with `COLORTERM` empty);
  `EMPTY_ALONE`'s text.
- Test count: 1282 before, 1287 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (8 allowed
  warnings); `cargo deny check licenses` pass.
- Drafts used: questions 03, 2 (the scripts say Windows shows no keyboard
  notice and About and Keyboard shortcuts say the keys arrive) and 5
  (`42-starting`'s Connect to this machine).
- Deviations: the `terminal` theme passes content's RGB through (a
  session's, and the image check's half-block picture, drawn only with
  truecolor), so its RGB check now runs with `COLORTERM` empty; the 16
  colour and `NO_COLOR` checks are unchanged (crossterm writes no colour
  under `NO_COLOR`). `41-first-start`'s second notice is a glyph override
  warning (`glyph-overrides = { no-such-glyph = 'x' }`), raised before the
  keyboard query, so it shows first and the keyboard notice after the key
  (Down); on Windows the second capture has no notice. `42-starting`'s
  empty state comes from removing alpha and beta from the navigator while
  alpha's daemon answers; `24-empty-states`' `no-workspaces` already shows
  it with only `scryned` beside `scry`. `44-detect` detects on alpha with
  detection off, so the status line says `nothing changed`.
- Mockup: the v3.1 mockup draws none of 022's states; the captures were
  read against it for what it does draw (status line, dialogs, the
  navigator) and no difference was found to fix.
- Finding for Phase 12's list: at 120 columns the status line shows the
  keyboard notice to `Ctrl+Shift+P (Command palette: F1 or C…`; the other
  keys, the terminals and "About keeps this" are cut off (About shows it
  whole). Not changed here: the spec names what the notice holds.
- Developer observations added to Phase 14: none (its row comparing the
  022 captures with the mockup covers these).

## Phase 12 - Walkthrough and docs

Goal: `docs/tui-walkthrough.md` covers 022 with scenarios that run against a scratch sandbox, and the docs describe 022 as shipped.

### Tasks
- [x] Walkthrough Scenario 17 covers:
  - `install.sh` into a scratch prefix, once with a real release build;
  - the versions, and an update over a running daemon;
  - `scryned service install` and `status` with `SCRYNED_TEST_SERVICE`,
    never the real service;
  - bare `scry`, and `scry tui` starting alpha;
  - the keyboard notice once, the image check's No, and About's Turn
    on;
  - Detect profiles;
  - following `docs/getting-started.md` from Projects on, in the
    sandbox.
- [x] Drop "prototype" from the walkthrough's opening, and update
      `docs/handoff.md`, `docs/tui-design.md` (keyboard flags, the
      notice), `docs/platform-testing.md` (By hand rows for 022),
      `TODO.md` (022's state, item 10) and `tui/mod.rs`'s module table.
- [x] Run every scenario against a scratch sandbox and HOME through the
      terminal driver, never the developer's own, and list findings.

### Acceptance criteria
- Every scenario runs as written.

### Out of scope
- Real login services and other machines (Phase 14).

### Risks / blockers
- None known.

### Notes
- Run the scenarios the way 021 Phase 14 did.

### Evidence

Phase 12 subagent, 2026-12-11. Drafts used: questions 03, 1 and 2 (17.4,
17.5: the keyboard notice, Windows named as showing none), 3 (17.5: a stop
is not undone until Reconnect), 4 (17.2: the notes repeated from the
installed `scry version`), 5 (17.7: Connect to this machine), 6 (17.3:
`install` starts nothing while a daemon answers), 7 (the versions printed)
and 9 (17.4 says Phase 13 shortens the notice). Question 8 (`*.exe.old`)
was not run: Windows is out of the scenarios.

- Walkthrough (`docs/tui-walkthrough.md`): the opening no longer calls
  `scry tui` a prototype, points at the getting-started guide and names
  Scenario 17; 2.1 points at 17.4 for the picture and the keyboard notice.
  New Scenario 17: 17.1 installing with a real release build and the
  versions; 17.2 updating over a running daemon, older and of another
  protocol; 17.3 `scryned service` status, install and uninstall through
  `SCRYNED_TEST_SERVICE` with a home of its own; 17.4 `scry` alone with
  piped streams and on a terminal, starting alpha, the image check's Does
  not show and About's Turn on images; 17.5 the next start, the notice for
  another terminal program, `scry daemon stop` with the TUI open and
  Reconnect; 17.6 Detect profiles in the TUI and `scry profiles --detect`;
  17.7 the getting-started guide from Projects to Recovery in an `--empty`
  sandbox (Connect to this machine, New project… and Add folder…, a shell
  and a draft across a quit, `scry login --url` to beta, a lost and
  regained connection, a stopped daemon, Reconnect and Resume, the client
  directory).
- Docs: `docs/handoff.md` (protocol 0.3, `scry` alone, the install scripts
  and `scryned service`, the guide; 016–021 implemented and 022 but for
  Phase 13); `docs/tui-design.md` (Keyboard flags: the startup query, both
  flags, Windows, the Shift restored; a new paragraph on the keyboard
  notice; the Glyph check's picture; the local daemon started at the first
  attempt and Reconnect; Connect to this machine when `scryned` is
  installed; the daily-use rows marked shipped; the collisions heading no
  longer says prototype); `docs/platform-testing.md` (a
  `tests/getting_started.rs` row naming `scryned/tests/service.rs`; By hand
  rows H21–H26 for 022; H19's start-up delay and push and pop tests);
  `TODO.md` (item 9: questions 03 open, Phases 01–12 done, Phase 13 next,
  Phase 14 waits; item 10 names H21–H26); `tui/mod.rs` (its first line no
  longer says prototype; module table rows for 022/02, 022/03, 022/04 and
  022/09 on `mod`, `link`, `model`, `config`, `app`, `screen`, `actions`,
  `terminal`, `docview`, `render`, `editing`, `style`, `workspaces` and
  `suspend`; `scripted`'s row).
- How run: a temporary ignored integration test drove `bash` through the
  harness's `Tty` at 172 × 48 from a command file, with `HOME`,
  `XDG_RUNTIME_DIR`, `TMPDIR` and every world under the scratchpad,
  `DISPLAY`, `WAYLAND_DISPLAY` and `DBUS_SESSION_BUS_ADDRESS` empty,
  `SSH_CONNECTION` set and the host world's `SCRYNED_TEST_OPENER` and
  Trash; `scripts/tui-sandbox.sh --dir` a scratch directory with `--bin`
  copies of the debug programs; `scripts/install.sh` only with `--prefix`
  in the scratchpad (one real release build with a scratch `HOME`, then
  `--bin app/target/release`); `scryned service` only with
  `SCRYNED_TEST_SERVICE` and a scratch home. Two passes: an exploring one
  (17.7 was first run with the installed programs and a fresh scratch
  home, then in the `--empty` sandbox as written), then 17.1–17.6 as
  written. Every daemon started was stopped by its own PID or `scry daemon
  stop`; the developer's two default-sandbox daemons were left alone. The
  test and the scratch directory are gone. Not run: Windows, the real
  service and `systemctl --user status` (17.3's last check), and Add
  workspace… (Scenario 13.5 covers it).
- Expected lines corrected to what ran: 17.5 step 4 (the started line
  waits behind the keyboard notice until a key); 17.7 step 4 (Ctrl+K /,
  as the focused shell takes Ctrl+P).
- Findings, 022's own (added to Phase 13): the started line lost behind
  the image check's answer; Reconnect's started line replaced at once by a
  lost session's tab; `tui-sandbox.sh` and a daemon `scry tui` started;
  the notice cut at 172 columns too (added to Phase 11's task); `scry
  daemon retire` named without `--rev`; the guide on `scry login` and a
  running `scry`; "prototype" in the Scripted scenarios' text.
- Tests added: none. Test count: 1287 before, 1287 after.
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass (1287 passed, 0 failed); wasm32 `scryne-protocol` and
  `scryne-client` pass; Windows clippy and build pass; `cargo audit` pass
  (8 allowed warnings); `cargo deny check licenses` pass.
- Developer observations added to Phase 14: none (its rows already cover
  H21–H26; `docs/platform-testing.md` lists them as By hand rows).

## Phase 13 - Findings from Phase 12

Runs before Phase 14, which stays deferred. Takes the Phase 12 findings
that are 022's own; its tasks are filled in when Phase 12 reports.

Goal: install, services, starting, the terminal checks and the guide behave as the walkthrough describes.

### Tasks
- [x] Phase 11 finding: at 120 columns the status line cuts the keyboard
      notice after Ctrl+Shift+P's alternative (Phase 12: at 172 columns
      too, after `Ctrl+Shift+F (F…`). Show the short form
      (draft answer to `022-getting-started-questions-03.md` question 9);
      About and Keyboard shortcuts keep the full text. Test at 120 columns;
      update `41-first-start` and walkthrough 17.4's expected line.
- [x] The started line lost behind the image check (walkthrough 17.4 step
      4). On a first start with the local daemon stopped and the image
      question asked (`COLORTERM=truecolor`), answering Does not show
      shows `Inline images off: About's Turn on brings them back`, and no
      later key ever shows `Started scryned on this machine`. Without the
      image question the line shows once the Glyph check closes. Test in
      `tests/getting_started.rs`: a sandbox with alpha stopped,
      `SCRYNED_BIN` the built `scryned`, `World::fresh_client_state`,
      `COLORTERM=truecolor`; answer Does not show, press ↓, expect the
      started line. Drop 17.4's note.
- [x] Reconnect's started line replaced at once (walkthrough 17.7 step 8;
      the guide's Recovery). With a terminal tab of an alpha session open,
      `scripts/tui-sandbox.sh --stop alpha`, then Reconnect: alpha starts,
      and `Shell · atlas: No such session` (the tab's attachment to the
      lost session) replaces `Started scryned on this machine` before it
      is drawn. Phase 08 says the started line replaces other notices; a
      lost session's attachment failure should not take its place. Test
      in `tests/getting_started.rs`: a shell started and shown in atlas,
      alpha stopped, Reconnect; the status line shows the started line.
      Drop 17.7's note.
- [x] `scripts/tui-sandbox.sh` and a daemon `scry tui` started
      (walkthrough 17.4 step 1 onwards, 17.5 step 5, 17.7 step 10). The
      script knows a daemon only by its PID file, which a daemon `scry
      tui` (or Reconnect) started has not got: `--stop alpha` prints
      nothing and leaves it running; the next `--no-tui` (or a run without
      `--reset`) deletes the running daemon's `endpoint.json`, fails with
      `alpha did not start` (its log: `another scryned already serves this
      workspace`) and leaves it running without a descriptor; `--reset`
      removes its directory under it. Find a running sandbox daemon by its
      descriptor or log (`scryned[PID]`) as well, stop it, and never delete
      a live daemon's descriptor; the same in `tui-sandbox.ps1`. Test in
      `tests/platform.rs`: build the sandbox `--no-tui`, `--stop alpha`,
      start alpha with `scryned start` in alpha's environment, then
      `--stop alpha` stops it and `--no-tui` starts alpha again. Then
      17.4, 17.5 and 17.7 stop alpha with `--stop` instead of `scry daemon
      stop`.
- [x] `scry daemon retire` named without `--rev` (walkthrough 17.2). The
      notes of `install.sh`, `install.ps1` and `scry version` say
      `` `scry daemon retire` lets the daemon exit… ``, but that command
      line exits 2 (`--rev <REV>` is required); the other-protocol note
      names `scry daemon stop` the same way. Name the commands as they run
      (`scry daemon inspect`, then `scry daemon retire --rev …`), or point
      at the guide's Install section. Test in `tests/cli.rs`: every
      backquoted `scry` command in a `note` line parses with
      `scry::cli::parses`, for the older and the other-protocol daemon.
- [x] The guide on `scry login` and a running `scry` (walkthrough 17.7
      step 6). `docs/getting-started.md`'s Remote workspaces says only that
      `scry use` makes a profile current, but `scry login NAME …` makes the
      new profile current too (`run::keep`), so the next `scry daemon …`
      goes to the remote daemon; and "Its workspace joins the navigator"
      holds for Add workspace…, while a profile made on the command line
      shows in a running `scry` only at its next start. Say both. Test in
      `tests/docs.rs`: the Remote workspaces section names `scry use` after
      `scry login` and says a running `scry` shows the profile at its next
      start.
- [x] "Prototype" in the Scripted scenarios (spec Goal: nothing calls
      `scry tui` a prototype). The scripted dialogs start `Scripted: this
      protocol and prototype do not do this yet` (`tui/scripted.rs`), and
      the Scripted scenarios command's description reads `Labeled dialogs
      for what this prototype does not do` (`tui/commands.rs`); walkthrough
      Scenario 7 quotes the first. Test: a `scry` unit test that no
      command's label or description and no scripted dialog's text contains
      "prototype"; update `editing/tests.rs`'s expected text and Scenario
      7.

- [x] Walkthrough extras taken in here: `tui-sandbox.sh --no-tui` prints
      its `--stop` hints with the `--dir` it was given; `docs/handoff.md`
      no longer says client editing is unimplemented, and `TODO.md`'s
      "Where things stand" rows for 016–022 match the plans' Status lines.

### Acceptance criteria
- One test per task, red before the fix.

### Out of scope
- Findings outside 022, routed to the follow-up spec.

### Risks / blockers
- None known.

### Notes
- A finding that needs a protocol change is routed, not fixed here.

### Evidence

Phase 13 subagent, 2026-12-11. Drafts used: questions 03, 9 (the notice's
short form, shortened; see Deviations) and 3 (Reconnect starts the daemon).

- Modules changed: `tui/keyboard.rs` (`notice` is the short form);
  `tui/app.rs` (`daemon_started` waits while the first-start Glyph check is
  open and `next_startup` keeps the started line until it closes;
  `notify_after_started`); `tui/app/connection.rs` (a terminal's attach
  failure waits behind the started line); `tui/scripted.rs` (`BANNER`, no
  "prototype"); `tui/commands.rs` (Scripted scenarios' description);
  `run.rs` (`scry version`'s notes name `scry daemon inspect`, then
  `retire --rev REV` and `stop --rev REV --session ID`); `tui/mod.rs`
  (module table). Scripts: `tui-sandbox.sh` and `.ps1` find a daemon by its
  PID file, else by the process IDs its `scryned.log` names, taking only a
  running `scryned` that holds the workspace's `scryned.lock` (`/proc`,
  else `lsof`; on Windows the lock tested with `FileStream.Lock`), stop it,
  write its PID file instead of deleting its descriptor, and print the
  `--stop` hints with the `--dir` given; `install.ps1`'s message names
  `--rev`.
- Docs: walkthrough 7, 17.2, 17.4, 17.5, 17.7 (notes dropped, `--stop`
  in place of `scry daemon stop`); `getting-started.md` (First start's
  notice; Remote workspaces on `scry login` and a running `scry`);
  `tui-design.md`; `handoff.md` (client editing implemented); `TODO.md`
  (rows 016–023 from the plans' Status lines; items 3, 7, 9);
  `platform-testing.md` rows; this plan's Status; questions 03, 9's note.
- Tests added: `app::tests::the_keyboard_notice_fits_the_status_line_at_120_columns`,
  `getting_started::the_started_line_waits_behind_the_image_checks_answer`,
  `getting_started::reconnect_says_it_started_the_daemon_over_a_lost_sessions_tab`,
  `platform::the_tui_sandbox_script_stops_a_daemon_it_did_not_start` (with
  the `--dir` hint), `cli::the_commands_version_notes_name_parse_as_written`,
  `docs::remote_workspaces_says_login_makes_the_profile_current_and_when_scry_shows_it`,
  `scripted::tests::no_command_or_scripted_dialog_calls_scry_a_prototype`.
  Each was red before its fix.
- Expected text changed in existing tests: `keyboard::tests` (renamed
  `the_notice_names_the_keys_and_about_their_alternatives_from_the_bindings`;
  the alternatives now checked in About's lines);
  `getting_started::the_keyboard_notice_shows_once_per_terminal_program`
  (the short form, at 120 columns); `editing::tests` (Scripted banner);
  `run::tests::a_newer_scryned_of_the_same_protocol_names_retire`,
  `cli::version_names_retire_*`, `install::*` (the notes' `--rev REV`).
- Test count: 1287 before, 1294 after (`cargo test --workspace`, Linux).
- Checks: `cargo fmt --check` pass; clippy (Linux) pass; `cargo test
  --workspace` pass; wasm32 `scryne-protocol` and `scryne-client` pass;
  Windows clippy and build pass; `cargo audit` pass (8 allowed warnings);
  `cargo deny check licenses` pass.
- Deviations: question 9's text (118 characters) does not fit: at 120
  columns the status line's text has 71 cells beside the Layout button
  and keycaps. The notice reads `This terminal cannot send
  Ctrl+Shift+P/Z/F or Shift+Enter · see About` (69); noted under question
  9. `41-first-start` needed no change: its script waits on no notice text.
  `tui-sandbox.ps1` is not run here (no PowerShell); Windows CI runs the
  new platform test.
- Developer observations added to Phase 14: none.

## Phase 14 - Developer testing

Deferred by the developer (2026-12-10) until the daily driver (017–022) is
ready; integration tests stay current meanwhile.

Goal: the developer records the observations no test can make.

### Tasks
- [ ] Cross-machine run-through: follow `docs/getting-started.md` from a
      fresh checkout on the Strix Halo (Ubuntu and Windows), the M4 Mac
      mini and the MacBook Air. Install, start, run agents on your own
      projects, and reach a remote workspace over SSH between machines.
      Not automated: real hosts, keys, networks and your own projects.
- [ ] In Ghostty, kitty, WezTerm and iTerm2: no keyboard notice;
      Ctrl+Shift+P, Ctrl+Shift+Z, Ctrl+Shift+F and Shift+Enter arrive;
      Alt+Shift with punctuation reaches an agent shifted. In a terminal
      without the protocol, the notice once. Not automated: a particular
      terminal's key delivery.
- [ ] tmux with `extended-keys on`, `set-clipboard on` and
      `allow-passthrough on`: the same keys, copying, and images. Not
      automated: a real tmux inside a real terminal.
- [ ] The image check's picture shows, or its absence is told right, in
      each terminal. Not automated: visual judgment.
- [ ] After a reboot and login: systemd with and without linger, launchd,
      and the Windows logon task (and the `Run` value as a standard
      user). The daemon runs and `scry` connects. Not automated: CI
      never logs in again, and its Windows account is an administrator.
- [ ] Updating with agents running: `install.sh` and `install.ps1` with a
      real release build, then `scry daemon retire`. Not automated: a
      release build and your own sessions.
- [ ] Compare the 022 captures with the mockup in each theme. Not
      automated: visual judgment.
- [ ] Chosen fixes go to the follow-up spec.

### Acceptance criteria
- The developer marks every observation passed, failed or deferred.

### Out of scope
- Fixes (routed to the follow-up spec).

### Risks / blockers
- None.

### Notes
- Review captures: `SCRYNE_CAPTURES` per `captures/README.md`.

## Phase 15 - Questions 03 decisions

Runs after Phase 13; Phase 14 stays deferred.

Goal: every decision of questions 03 is in the code and checked by a test.

### Tasks
- [x] Terminal checks 1 (question 1): a `probe` unit test checks that the
      keyboard query gets the deadline set before the graphics query ran,
      and with images off the whole second.
- [x] Versions 1 (question 4): with no profile, `scry version` names a
      daemon of another protocol and not an older `scryned` of the same
      protocol; through an unreachable remote route it names nothing about
      a daemon on this machine.
- [x] Starting the daemon 1 (question 6): a definition carries
      `SCRYNED_RUNTIME_DIR` when it is set at install.
- [x] Install 1 (question 8): a running `scry.exe` is renamed to
      `scry.exe.old` too, and an install while an `*.old` still runs keeps
      it, says so and succeeds; the next install once nothing runs it
      deletes it.

### Acceptance criteria
- `scry` `tui::probe::tests` checks the shared deadline.
- `tests/cli.rs` has the no-profile and remote-route `scry version` cases.
- `scryned/tests/service.rs`
  `definitions_carry_the_directories_set_at_install` checks the runtime
  directory in the unit and the agent.
- `tests/install.rs` runs the installed `scry` during reinstalls; its
  Windows half runs on CI's Windows runner only.

### Out of scope
- Questions 2, 3, 5, 7 and 9: code and tests already match.
- Loading a real service: `SCRYNE_TEST_REAL_SERVICE` stays unset here.

### Risks / blockers
- The Windows half of the install test is first run by CI.

### Notes
- Question 9's notice is Phase 13's wording, which the spec now states.

### Evidence
- **Audit.** Question 1 (Terminal checks 1): `tui/probe.rs:52` `probe`,
  `asked`; tests `tui::probe::tests::*`; gap: the shared deadline was
  unchecked. Question 2 (Terminal checks 1, Windows): `probe.rs:94`,
  `tui/mod.rs:404` `disambiguates`, `tui/keyboard.rs:77,93`; tests
  `screen::tests::keyboard_shortcuts_say_what_the_terminal_sends`,
  `keyboard::tests::about_says_what_the_startup_query_found`,
  `getting_started::the_keyboard_flags_are_pushed_only_with_the_protocol_and_the_setting`,
  `the_keyboard_notice_shows_once_per_terminal_program` (their Windows
  halves). Question 3 (Starting the daemon 3): `tui/link.rs:125,156,188`;
  test `scry_tui_starts_the_local_daemon_but_no_retry_and_never_a_remote_one`.
  Question 4 (Versions 1, Install 2): `run.rs:819` `version`,
  `remote_route`; tests `cli::version_names_*`, `install::an_install_names_*`;
  gaps: no profile, and an unreachable remote route, unchecked. Question 5
  (Starting the daemon 4): `tui/mod.rs:632` `this_machine_serves`; tests
  `navigator::connect_to_this_machine_*` (two). Question 6 (Starting the
  daemon 1–2): `service/mod.rs:231`, `systemd.rs:31`, `launchd.rs:39`,
  `windows.rs:140`; tests in `scryned/tests/service.rs`; gap: a set
  `SCRYNED_RUNTIME_DIR` unchecked. Question 7 (Versions): both
  `Cargo.toml`s; tests `cli::tests::the_programs_major_and_minor_are_the_protocol_version`,
  `cli::the_version_commands_print_the_protocol`. Question 8 (Install 1):
  `scripts/install.ps1` (the `*.exe.old` loops); test
  `a_reinstall_while_the_installed_scryned_runs_keeps_the_daemon`; gap: a
  running `scry.exe` and a still-running `*.old` unchecked. Question 9
  (Terminal checks 2): `keyboard.rs:60` `notice`; tests
  `app::tests::the_keyboard_notice_fits_the_status_line_at_120_columns`,
  `keyboard::tests::the_notice_names_the_keys_and_about_their_alternatives_from_the_bindings`.
  Nothing superseded.
- **Modules changed.** `tui/probe.rs` (`probe` through `asked`, which takes
  the start and both questions, so a test can time them); tests
  `tests/cli.rs`, `tests/install.rs`, `scryned/tests/service.rs`.
- **Tests added.** `tui::probe::tests::both_questions_share_one_deadline`
  (red: `asked` missing); `cli::version_with_no_profile_names_only_a_daemon_of_another_protocol`,
  `cli::version_through_a_remote_route_reads_nothing_on_this_machine`,
  `install::a_reinstall_while_the_installed_scry_runs_keeps_it_running`
  (its Windows half runs on CI only); `definitions_carry_the_directories_set_at_install`
  extended. The probe, version and service checks each failed against a
  mutation (deadline set after the graphics query; the remote-route check
  dropped; the descriptor note dropped; the runtime directory not carried).
- **Test count.** 1304 before, 1308 after, all pass on the first full run.
  No expected text changed.
- **Checks.** All nine pass: fmt, clippy, test, both wasm builds, Windows
  clippy and build, `cargo audit` (8 allowed warnings), `cargo deny check
  licenses`.
- **Docs.** None stale; behaviour is unchanged.
- **Deviations.** None. `SCRYNE_TEST_REAL_SERVICE` stayed unset.
- **Developer observations.** None added.
