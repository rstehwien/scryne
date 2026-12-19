# Plan 021-protocol-next

Spec: [021-protocol-next-spec.md](021-protocol-next-spec.md).
Status: Phases 01–15 complete (2026-12-11); Phase 16 deferred by the developer until the daily driver is ready. `021-protocol-next-questions-04.md` folded (2026-12-19), every recommendation accepted. Phase 17 (2026-12-19) checked its decisions against code and tests and added the missing checks.
Open drafts: [021-protocol-next-questions-04.md](021-protocol-next-questions-04.md).

Findings from earlier specs taken in: Phases 09, 11 and 12 (each marked "Finding").
Not this spec (to 022 or later): Review changes setting the Changed filter, the glyph override notice overwritten, ratatui's `unstable-rendered-line-info`, two agents' tabs named alike, and the palette's target line at 100 columns.

## Run rules

Phases 01–15 run one at a time, each in a fresh subagent, with a commit at
each phase's end; Phase 16 is the developer's.

- Pass all nine checks in `AGENTS.md` before marking a phase complete,
  the wasm32 builds of `scryne-protocol` and `scryne-client`, the Windows
  cross-build and `cargo audit` included.
- Phase 01 sets protocol 0.3. Later phases change the 0.3 contract without
  another bump. Each phase updates `docs/scryned-protocol.md` for its own
  change, so `scryne-protocol/tests/golden.rs` decodes every example, and
  deletes that section from `docs/scryned-protocol-next.md`.
- Dependencies: `toml` joins `scryned` (Phase 02; already in the tree at
  1.x through `scry`); `opener` leaves `scry` (Phase 06); `windows-sys`
  gains `Win32_UI_Shell` (Phase 06). No new crate. Stop and report if
  anything more seems needed.
- Tests never touch the user's daemon, client directories, secrets,
  `~/.ssh`, clipboard, Trash or desktop. Use temporary worlds, the
  sandbox and `SCRYNE_CREDENTIAL_STORE=file`. From Phase 06, `World` sets
  `SCRYNED_TEST_OPENER` for every test daemon; the real opener runs only
  with `SCRYNE_TEST_REAL_OPENER=1`.
- Test daemons' settings turn detection off. A detection test turns it on
  and sets `env.PATH` to a temporary folder of fixture programs, so no
  program of the developer's is ever detected.
- Daemon behaviour is tested in-process in `app/crates/scryned/tests/`.
  New files: `settings.rs`, `profiles.rs` and `host.rs`. Extend
  `connection.rs`, `terminals.rs`, `git.rs`, `files.rs` and
  `attention.rs`. Client and TUI tests go end to end in
  `app/integration-tests/tests/`, with a new `protocol.rs`; model tests
  sit beside their module. Visible states get review captures in the three
  themes of `tests/captures.rs`.
- Change an existing test's expected text only where the behaviour, row,
  menu or status line itself changed; Evidence lists each. Settings
  fixtures rewritten as TOML are a format change.
- Questions 04's recommendations are drafts. Build them, name them in
  Evidence, and do not fold them into the spec.
- Each phase ends with an Evidence block: modules changed, tests added,
  test count, check results, deviations, drafts used, and developer
  observations added to Phase 16.
- An agent never marks a developer observation passed, and an observation
  never stops the run.

## Gaps

- `app/crates/scryned/src/server/dispatch.rs:63`: initialize is decoded strictly before its version is compared, so a different shape gives `-32602`, not both versions; questions 04, 1.
- `app/crates/scryned/src/server/mod.rs:193`: every service copies `limits` at start, and initialize hands them to clients once; questions 04, 2.
- `specs/021-protocol-next-spec.md:158`: `host.listFolders` has no contract text in either protocol document; questions 04, 3.
- `app/crates/scryne-protocol/src/methods.rs:1794`: the next contract says detection uses `profile.probe`'s lookup, but no daemon answers `profile.probe`. Phase 04 builds the lookup and leaves `profile.probe` as it is.

## Phase 01 - Protocol 0.3: one exact version, agents only by profile

Goal: `scryned` and every client speak 0.3, refuse any other version with both versions shown, and mark a session as an agent only by its profile.

### Tasks
- [x] `scryne-protocol`: `VERSION` 0.3 (`types.rs`), and
      `Version::compatible` requires an exact major and minor.
      `Descriptor.version` replaces `versions`. `InitializeParams.version`
      replaces `versions` and both capability lists, and
      `InitializeResult` drops `capabilities`.
- [x] `TerminalCreate` loses `agent`, and `terminal.startAgent` leaves
      the method table. `scryned` `terminals/calls.rs` takes `agent` from
      the profile alone. `scryne-status` drops `start_agent` and its test.
- [x] `scryned` `server/dispatch.rs`: authenticate, then compare
      `version` before decoding the rest strictly. A mismatch is `-32002`
      with `clientVersion` and `serverVersion`, then close 1008 (questions
      04, 1). `SCRYNED_TEST_PROTOCOL_VERSION` makes a test daemon claim
      another version, as `SCRYNED_TEST_TRASH_DIR` gives it a Trash.
- [x] `scryne-client` `connection.rs`: `Config` loses its capability
      lists, and a new `Lost::Incompatible { client, server }`. A
      descriptor with `versions`, or a `-32602` to initialize, reads as
      0.2 (questions 04, 1).
- [x] `scry` (`native.rs` `describe`) prints both versions and says to
      install a `scry` and `scryned` that speak the same protocol version.
      `scry tui` (`link.rs`, `model.rs` `Link`) shows the same on the band.
- [x] Node `light-client/scryne.ts`, `a04.ts`, `wasm-host.mjs` and
      `scryne-client` `wasm.rs`: the 0.3 initialize.
- [x] Docs: `docs/scryned-protocol.md` Status, Types and evolution, the
      descriptor, initialize, the error table and the initialize
      exchanges; `scryned-protocol-next.md` loses Exact-version
      initialization and Agent sessions.

### Acceptance criteria
- `scryned/tests/connection.rs`: a 0.4 client gets `-32002` with both
  versions, then close 1008. A bad token is refused as before, revealing
  no versions.
- `scryned/tests/terminals.rs`: `terminal.create` with `agent` gets
  `-32602`, and `terminal.startAgent` gets `-32601`. An agent profile makes
  an agent, and an `argv` launch makes a shell.
- `scryne-client` unit tests: a 0.2 descriptor and a `-32602` initialize
  read as 0.2.
- `tests/protocol.rs`: a CLI command against a daemon with the seam
  prints both versions. In `scry tui`, beta's band shows both while
  alpha's project opens and a draft edits.
- `tests/conformance.rs`: the Node clients and the WebAssembly host pass
  against 0.3.

### Out of scope
- The other 0.3 methods (later phases); updating either program.

### Risks / blockers
- The descriptor shape changes every route at once; `tests/platform.rs`
  and `routes.rs` catch a route left on `versions`.

### Notes
- 0.3 ships whole with Phase 14; there are no intermediate releases.

### Evidence

Modules changed:
- `scryne-protocol`: `types.rs` (`VERSION` 0.3, exact `compatible`,
  `Display` for `Version`), `descriptor.rs` (`version`), `methods.rs`
  (`InitializeParams.version`, no capabilities in params or result,
  `TerminalCreate` without `agent`, no `terminal.startAgent`), module docs
  `lib.rs`, `rows.rs`.
- `scryned`: `server/dispatch.rs` (authenticate, compare `version`, then
  decode strictly; `-32002` with `clientVersion`/`serverVersion`; a
  `versions` initialize reads as client 0.2), `server/mod.rs`
  (`Adapters.version`, `Shared.version`), `paths.rs`
  (`SCRYNED_TEST_PROTOCOL_VERSION` as `Paths.test_version`), `daemon.rs`
  (claimed version in the descriptor and initialize),
  `terminals/calls.rs` (agent from the profile alone).
- `scryne-status`: `start_agent` and its test removed.
- `scryne-client`: `connection.rs` (`Config` without capability lists,
  `Lost::Incompatible { client, server }`, `descriptor_version`, `LEGACY`;
  `-32602` or `-32002` to initialize and a mismatched result read as
  incompatible), `light.rs`, `pool.rs`, `wasm.rs`.
- `scry`: `native.rs` (`incompatible` message, `describe`), `run.rs`
  (`local_daemon`; a descriptor of another version, `versions` included,
  refused with both versions), `route.rs` (a host's 0.2 bootstrap reads as
  0.2), `tui/model.rs` (`Link::Incompatible`), `tui/attachments.rs`
  (`Ended::Incompatible`), `tui/link.rs`, `tui/navigator.rs` (band note),
  `tui/about.rs` (`incompatible`), `tui/jobs.rs`, `tui/mod.rs`.
- Node: `light-client/scryne.ts` (`PROTOCOL` 0.3 initialize), `a04.ts`,
  `wasm-host.mjs` (a non-retryable loss ends the run with its reason).
- `integration-tests`: `sandbox.rs` (`Sandbox::with_beta_speaking`),
  `world.rs`, `inprocess.rs`, `terminal.rs`; new `tests/protocol.rs`.
- Docs: `scryned-protocol.md` (Status, Types and evolution, descriptor,
  initialize, error table, `terminal.create` and agent rule, initialize
  exchanges, 0.3 in the Git and clipboard notes);
  `scryned-protocol-next.md` loses Exact-version initialization, Agent
  sessions and their two acceptance bullets, and its intro names 0.3.

Tests added:
- `scryne-client` `connection::tests::a_mismatch_names_both_versions_and_needs_intervention`,
  `connection::tests::a_descriptor_declares_its_version_and_one_listing_versions_is_0_2`.
- `scryned/tests/connection.rs` `a_version_mismatch_names_both_versions_after_authentication`.
- `scryned/tests/terminals.rs` `a_session_is_an_agent_only_by_its_profile`.
- `scry` `tui::navigator::tests::a_daemon_of_another_protocol_version_names_both_on_its_band_and_leaves_the_other_alone`.
- `tests/protocol.rs` `a_cli_command_against_a_daemon_of_another_version_prints_both_versions`,
  `a_mismatched_workspace_shows_both_versions_on_its_band_while_another_works`.
- `tests/conformance.rs` unchanged; its Node and WebAssembly cases pass
  against 0.3.

Test count: 1086 before, 1092 after (`cargo test --workspace`, Linux).

Expected text changed, each because the behaviour changed:
- `scryne-protocol` `every_method_has_a_class`: 72 methods to 71
  (`terminal.startAgent` gone); `versions_are_compatible_by_level` became
  `versions_are_compatible_only_when_exactly_equal`.
- `scryned/tests/connection.rs` `initialize_reports_identity_and_every_limit`:
  version 0.3 and no `capabilities`;
  `unauthenticated_connections_may_only_initialize` lost its 0.1
  `versions` case, now in the new mismatch test.
- Initialize fixtures in `scryned/tests` (`attention`, `availability`,
  `files`, `git`, `shared_state`, `terminals`) and `scryne-client` unit
  tests send or answer the 0.3 shape.
- `tests/cli.rs`: `scry version` prints `protocol 0.3`; the fake daemon's
  descriptor and initialize use the 0.3 shape.
- `scryne-status` `a_line_that_starts_an_agent_makes_the_next_command_its_own`
  removed with `start_agent`.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1092); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (11 allowed warnings); `cargo deny check licenses` pass.

Drafts used: questions 04, 1 (version read before strict decoding; a
`versions` descriptor or a `-32602` initialize reads as 0.2).

Deviations:
- The daemon also reads a 0.2-shaped initialize (`versions`) as client 0.2
  and answers `-32002` with both versions, the mirror of the client rule,
  so a 0.2 `scry` sees both versions in the error's message.
- The test seam makes the daemon claim the version in its descriptor as
  well as at initialize, so the local route refuses from the descriptor
  and a pinned WSS route from `-32002`; `tests/protocol.rs` covers both.
- `Link::Incompatible` and `Ended::Incompatible` are new states rather
  than `Refused` text; About names the state `incompatible`.
- Left for Phase 14: `docs/scryned-design.html` still lists
  `terminal.startAgent`, and `scryned-protocol.md`'s consistency note
  still speaks of a negotiated snapshot capability (the next document's
  Deferred features section, not this phase's).

Developer observations added to Phase 16: none.


## Phase 02 - Daemon settings in TOML

Goal: `scryned` reads `settings.toml`, places every refusal at a line and column, and every test, script and document writes TOML.

### Tasks
- [x] `scryned` gains `toml`. `settings.rs` parses TOML into today's
      keys, with `[profiles.ID]` tables, in the file's order, and an
      absent field where JSON had `null`. `strip_jsonc` goes.
- [x] `SettingsError {message, line, column}` (one-based) in
      `scryne-protocol` `methods.rs`. A parse error takes the parser's
      span, and a validation error takes its key's span.
- [x] `paths.rs`: `settings.toml` on every platform, with
      `SCRYNED_CONFIG` unchanged. A `settings.jsonc` is never read
      (questions 01, 9).
- [x] One test helper turns a `serde_json` value into TOML text. Settings
      writers use it: `integration-tests` `world.rs` and `sandbox.rs`
      (`SETTINGS`, `with_agent`); `tests/platform.rs`, `tui.rs` and
      `editing.rs`; and `scryned/tests/*`.
- [x] `scry tui` `sessions.rs` `settings_file` and `example_profile`:
      the TOML path and a `[profiles.ID]` example.
- [x] `scripts/tui-sandbox.sh`, `tui-sandbox.ps1` and
      `scryned-container.sh` write TOML.
- [x] Docs: `docs/scryned-protocol.md` has the paths table and shows
      every settings example in TOML (spec Settings file 2), and
      `docs/platform-testing.md` gives the TOML path.

### Acceptance criteria
- `settings.rs` tests: every current case, in TOML. Each refusal names
  its key's line and column, and profile order follows the file.
- `scryned/tests/daemon.rs`: a daemon starts from `settings.toml`. An
  invalid file stops the start and names its line and column.
- The suites pass unchanged apart from the path and example text, which
  Evidence lists.

### Out of scope
- Reload, `profileDetection` and `git` (Phases 03–05).

### Risks / blockers
- Profile order: `toml`'s map has to keep insertion order
  (`preserve_order`), or the parse takes keys from spans. Check the
  features `scry` already enables.
- Errors that `serde` raises from a profile carry no span; find the
  table's span with `toml::Spanned` and report that.

### Notes
- Keys and values stay the same; only the format changes.

### Evidence

Modules changed:
- `scryne-protocol` `methods.rs`: `SettingsError {message, line, column}`
  (one-based, the column in characters) with `Display`.
- `scryned`: `Cargo.toml` (`toml` 1, `std` and `parse` only; no new crate in
  the lock, one dependency line); `settings.rs` (TOML through
  `toml::de::DeTable`, which keeps every key's and value's span; tables
  converted to the same JSON object in the file's order, taken from the key
  spans rather than `preserve_order`; validation errors carry the path to
  their key, placed at that key's span; a serde error from a profile at the
  profile's key; a `limits` or `discovery` error at the first key that fails
  alone; absent watch-rule `label`/`until` filled as null; `strip_jsonc`
  gone; new `to_toml`, the one helper that writes a JSON settings value as
  TOML); `paths.rs` (`settings.toml`); `daemon.rs` (`start_from_file`, which
  `serve` uses).
- `scry` `tui/sessions.rs`: `settings_file` gives the `.toml` path,
  `example_profile` a `[profiles.ID]` table shown line by line, the
  disabled Add an agent row says `agent = true`.
- Settings writers use `to_toml`: `integration-tests` `sandbox.rs`
  (`settings()`, `with_agent`), `world.rs` (path); `tests/tui.rs`,
  `editing.rs`, `routes.rs`, `conformance.rs`, `platform.rs` (path);
  `scryned/tests/` `attention`, `availability`, `daemon`, `files`, `git`,
  `shared_state`, `terminals` (helpers take a `serde_json::Value`).
- Scripts: `tui-sandbox.sh`, `tui-sandbox.ps1` (paths as TOML literal
  strings), `scryned-container.sh`, `integration-tests/platform/rows.sh`
  and `rows.ps1` (path).
- Docs: `scryned-protocol.md` (paths table, the settings file is TOML,
  key table wording, a TOML example, start refusals with line and column);
  `platform-testing.md` (TOML path and file); `tui-walkthrough.md` step 5
  (the example table); `scryned-protocol-next.md` loses the Daemon settings
  file paragraph this phase implements (the rest stays for Phase 03).

Tests added:
- `scryned` `settings::tests::every_refusal_names_its_keys_line_and_column`,
  `a_parse_error_is_placed_where_the_parser_stopped`,
  `a_file_refused_at_start_names_its_path_line_and_column`,
  `every_settings_example_in_the_protocol_document_parses`,
  `settings_written_as_toml_read_back_the_same`.
- `scryned/tests/daemon.rs`
  `a_daemon_starts_from_settings_toml_and_an_invalid_one_stops_the_start`.

Test count: 1092 before, 1098 after (`cargo test --workspace`, Linux).

Expected text changed, each because the format or path changed:
- `settings.rs` tests rewritten in TOML;
  `comments_trailing_commas_and_strings_that_look_like_them` became
  `comments_listeners_origins_and_limits`; `defaults_and_refusals` keeps
  its cases, its refusals moved to the line-and-column test.
- `paths.rs` `overrides_win_empty_ones_are_ignored_and_relative_ones_fail`:
  `settings.toml`.
- `tests/lifecycle.rs` `a_child_daemon_that_cannot_start_shows_its_stderr`:
  writes an invalid TOML limit and expects `settings.toml:2:1: limit
  sessions` in place of `invalid JSON`.
- `scry` `sessions/tests.rs` (two tests), `tests/tui.rs`
  (`settings.toml`) and `tests/arrangement.rs`
  `new_shell_with_no_shell_profile_says_how_to_add_one`: the TOML path and
  the `[profiles.shell]` example.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1098); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (11 allowed warnings); `cargo deny check licenses` pass.
`shellcheck` passes on the changed shell scripts; `tui-sandbox.ps1` was not
parsed locally (no PowerShell here; CI's Windows runner runs it).

Drafts used: none.

Deviations:
- `SettingsError` is defined in `scryne-protocol` now; no method returns it
  until Phase 03, so `scryned-protocol.md` does not list it yet.
- The default `shell` profile stays until Phase 04; the how-to dialog's
  note about it stays with it.
- Left for Phase 14: `docs/scryned-design.html` still names
  `settings.jsonc` in its paths table.

Developer observations added to Phase 16: none.

## Phase 03 - Reload, the settings file and saving it

Goal: the daemon applies a changed settings file within five seconds, reports an invalid one, and serves and saves its own file.

### Tasks
- [x] `workspace.rs`: the settings view, profiles, `env`, `scrubEnv` and
      discovery live behind one lock, so a reload replaces them. Profile
      rows change through the hub's journal. A change to `env` or
      `scrubEnv` captures the launch environment again, off the async
      threads.
- [x] `server/mod.rs`: `watch_settings` sits beside `watch_credentials`.
      It polls once a second by size, modification time and digest.
      Parse and validate the whole file before applying any of it: a
      valid file is applied, then `event.settingsChanged`. An invalid file
      sets `error` and changes nothing. Listener certificate files are
      read again into their acceptors.
- [x] `daemon.settings` gains `error` and `pendingRestart`: `listeners`,
      `allowedOrigins` and `limits` (questions 04, 2).
- [x] `daemon.settingsFile` (V) returns the path, the text and a revision
      (the bytes' digest). For a missing file it returns a commented
      example of every key, with a null revision.
- [x] `daemon.saveSettings` (mutation) deduplicates by operation ID.
      Invalid text gets `-32602` with a `SettingsError` in
      `data.details`. A stale revision gets `conflict` with the current
      one. Valid text is written atomically (temporary file and rename),
      then applied as a reload is.
- [x] `scryne-client`: typed calls for both methods.
- [x] Docs: Daemon settings and environment; `scryned-protocol-next.md`
      loses Daemon settings file.

### Acceptance criteria
- `scryned/tests/settings.rs`:
  - A valid change on disk is applied within five seconds, then
    `event.settingsChanged` and new profile rows follow.
  - An invalid change keeps the running profiles, and `error` gives its
    line and column. A later valid file clears it.
  - A changed listener, and changed limits, show in `pendingRestart`.
  - On a missing file, `daemon.settingsFile` returns the example, which
    parses, with a null revision.
  - `daemon.saveSettings` with invalid text, or with a stale revision,
    leaves the file and the running settings unchanged. Valid text is
    written, applied and announced. A repeated operation ID returns its
    stored outcome.

### Out of scope
- Detection and Git on reload (they hook in at 04 and 05); the client
  side (09, 10).

### Risks / blockers
- `Workspace` was built once and is read without locks. Keep the lock
  narrow, so a terminal launch never waits on a reload.
- An editor that writes in two steps can be read half-written. That
  error clears on the next poll.

### Notes
- An invalid file at start still stops the start, as it does today.

### Evidence

Modules changed:
- `scryne-protocol`: `methods.rs` (`Settings` gains `error` and
  `pendingRestart`; new `SettingsFile`, `SaveSettings`, `SettingsSaved`;
  `daemon.settingsFile` (query) and `daemon.saveSettings` (mutation) in the
  method table); `rpc.rs` (`ErrorKind::Invalid`, code -32602, retry never:
  the one -32602 that carries `data`).
- `scryned`: `workspace.rs` (profiles, the settings view, discovery, the
  launch environment's `env`/`scrubEnv` capture, `error` and
  `pendingRestart` behind one `Live` lock; `apply` commits profile row
  changes through the hub's journal and starts a new capture when `env` or
  `scrubEnv` changed; `refuse`; `settings()`, `discovery()`,
  `environment() -> Arc<Variables>`; the start settings kept for
  `pendingRestart`); new `server/reload.rs` (`SettingsFile`: the file's
  stamp and digest, `check` (one poll), `contents`
  (`daemon.settingsFile`), `admissible` and `save`
  (`daemon.saveSettings`), listener `Certified` acceptors read again on
  every applied reload); `server/mod.rs` (`watch_settings`, polling once a
  second; `Shared.settings_file`; `Shared::announce` to every ready
  connection; registered connections keep their outlet; `accept` takes a
  swappable acceptor); `server/connection.rs` (outlet registered);
  `server/dispatch.rs` (both methods; invalid text refused before
  admission); `daemon.rs` (acceptors per listener, the settings file set
  once listeners start, the watcher task); `git/mod.rs` (discovery read
  from the workspace; `Git::new` takes limits only); `settings.rs`
  (`EXAMPLE`, every key commented out; `parse_bytes`, which `load` uses).
- `scryne-client`: new `settings.rs` (`READ`, `file`, `SaveCall` with
  `params`, `record`, `refused`, `judge` → `SaveOutcome`).
- Docs: `scryned-protocol.md` Daemon settings and environment (reload rules,
  the three methods, `SettingsError`, an exchange the golden test decodes)
  and the error table (`invalid`); `scryned-protocol-next.md` loses Daemon
  settings file and its two acceptance bullets.

Tests added:
- `scryned/tests/settings.rs`: `a_valid_change_on_disk_is_applied_then_announced`,
  `a_changed_environment_is_captured_again`,
  `an_invalid_change_keeps_the_running_settings_and_says_where`,
  `listeners_origins_and_limits_wait_for_the_next_start`,
  `a_missing_file_reads_as_the_commented_example`,
  `saving_refuses_invalid_text_and_a_stale_revision_and_applies_valid_text`
  (including a repeated operation ID and no second reload of the saved
  file), `saving_a_missing_file_creates_it`,
  `a_reload_reads_listener_certificates_again`.
- `scryned` `settings::tests::the_example_is_the_defaults_and_names_every_key`,
  `text_that_is_not_utf8_is_refused_where_it_stops_being_text`.
- `scryne-client` `settings::tests::a_save_is_recorded_whole_and_judged_by_its_outcome`,
  `invalid_text_is_refused_with_its_line_and_column`,
  `the_file_decodes_with_or_without_a_revision`.

Test count: 1098 before, 1111 after (`cargo test --workspace`, Linux).

Expected text changed: `scryne-protocol` `every_method_has_a_class`, 71
methods to 73 (the two new methods). No other existing test changed.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1111); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (11 allowed warnings); `cargo deny check licenses` pass.

Drafts used: questions 04, 2 (`limits` waits for the next start and is
named in `pendingRestart`; the effective view keeps the running limits).

Deviations:
- `event.settingsChanged` also follows a refused file, as the contract's
  "either way" says, so a client learns of the new `error`; the revision of
  `daemon.settings` covers `error` and `pendingRestart`.
- Invalid save text is refused before admission (no operation record), as
  an uncompilable watch rule is; a conflict or a success is recorded and
  deduplicated. The error needed a new `ErrorKind::Invalid`.
- A save writes through a link to its target, keeps the file's
  permissions, and creates a missing configuration folder.
- Only `daemon::start` gives a daemon its settings file; a `Shared` built
  directly in a test answers `unsupported` to both methods.
- `discovery` moved from `Git` to the workspace's settings lock.
- For Phase 04: reload's hook is `Workspace::apply`, called by
  `server::reload` for every applied file and save.

Developer observations added to Phase 16: none.

## Phase 04 - Detected launch profiles

Goal: the daemon lists the catalog's agents and shells found on the login `PATH` as detected profiles, and `scry profiles` shows every profile.

### Tasks
- [x] New `scryned/src/catalog.rs`: the spec's 19 agents and 7 shells.
      Each entry has an ID (its command), any command it also needs
      (Cursor CLI's `cursor-agent`), a kind, `agent` and an icon. Its
      `resume*` and `restore` come from that CLI's own documentation,
      cited in a comment; an entry whose resume flags cannot be confirmed
      gets none.
- [x] New `scryned/src/detect.rs` looks up names on the captured login
      environment's `PATH`, with `PATHEXT` on Windows, and never runs a
      program. The login shell (`$SHELL`, PowerShell on Windows) is listed
      once, with ID `shell`.
- [x] `settings.rs`: `profileDetection {enabled, exclude}`. The default
      `shell` profile goes, so the defaults define no profiles.
- [x] `scryne-protocol` `rows.rs`: profile rows gain `origin` and `path`.
      A settings profile with a catalog ID replaces that entry whole, and
      the settings file is never written.
- [x] Detection runs at start once the environment is captured, on
      reload (Phase 03's hook), and on `profile.detect`, which returns
      `{added, removed}`.
- [x] `scry profiles` lists each profile's ID, name, kind, origin and
      resolved path.
- [x] Docs: the Launch profiles section; `scryned-protocol-next.md` loses
      Detected launch profiles.

- [x] A leftover `settings.jsonc` with no `settings.toml` sets the settings
      `error` naming it (draft answer to `021-protocol-next-questions-04.md`
      question 4), with a test.

### Acceptance criteria
- `scryned/tests/profiles.rs`, with fixtures (empty executable files) in
  a temporary `bin` on `env.PATH`:
  - Detection is by command. Cursor CLI is detected only with both of
    its commands.
  - A settings profile is listed while its program is missing.
  - An override replaces a catalog entry whole, with no merged field.
  - An excluded ID is not listed, and detection can be turned off.
  - After a fixture is added, `profile.detect` reports it as added.
  - The login shell is listed as `shell`, and the settings file is
    unchanged.
  - On Windows, a `.cmd` or `.exe` fixture is found through `PATHEXT`.
- `tests/cli.rs`: `scry profiles` prints each profile's origin and path.

### Out of scope
- `profile.probe`; the TUI's lists (09).

### Risks / blockers
- The login environment can take seconds to capture. Until then
  `profile.list` holds only settings profiles; the rows that follow come
  through the journal.
- A CLI that is not installed cannot be checked with `--help`; the
  catalog cites each CLI's documentation instead.

### Notes
- The catalog ships with the daemon build; nothing downloads it.

### Evidence

Modules changed:
- `scryne-protocol`: `rows.rs` (`ProfileOrigin`; `ProfileValue` gains
  `origin` and nullable `path`), `methods.rs` (`Detected`; `profile.detect`
  (query) in the method table), `fixtures/watch-rule.jsonl` (the profile
  row's two new fields).
- `scryned`: new `catalog.rs` (19 agents, 7 shells; each agent's resume
  commands cite its own documentation, read 2026-12-11); new `detect.rs`
  (`lookup` on the environment's `PATH`, absolute folders only, an execute
  bit on Unix, `PATHEXT` on Windows; the login shell as `shell`, its catalog
  name skipped; never runs a program); `settings.rs` (`profileDetection`
  as `Detection`, no default profiles, `origin`/`path` refused in a settings
  profile, the example shows `profileDetection`, `leftover`);
  `workspace.rs` (settings rows, the last detection's rows and the listed
  profiles behind the settings lock; `listed` applies overrides,
  exclusions and `enabled`; `detect` commits through the journal and
  returns `{added, removed}`; the settings view shows `profileDetection`);
  `server/reload.rs` (`detect` after every applied reload or save, waiting
  for the environment's capture; a missing file beside a `settings.jsonc`
  sets the error); `server/dispatch.rs` (`profile.detect` off the async
  threads); `daemon.rs` (detection at start once the environment is
  captured; the leftover check).
- `scry`: `main.rs`, `terminal.rs` (`scry profiles`: ID, name, kind,
  origin, path or `-`); `tui/sessions.rs` (the how-to dialog loses its note
  about the default Shell).
- Test daemons keep detection off: `integration-tests` `world.rs`
  (`SETTINGS`, written by `World::new`: detection off and the Shell profile
  the defaults used to give), `daemons.rs` (`settings()`), `sandbox.rs`;
  in-process daemons in `tests/cli.rs`, `lifecycle.rs`, `routes.rs`,
  `tui.rs`, `editing.rs` take `settings()` in place of
  `Settings::default()`; `conformance.rs`, `routes.rs`, `tui.rs`,
  `editing.rs` settings add `profileDetection` (and the Shell profile where
  the defaults gave it); `scryned/tests` `daemon.rs`, `availability.rs`,
  `settings.rs` (`QUIET` after every file; a missing file runs with
  detection off). `scripts/tui-sandbox.sh` and `.ps1` turn detection off.
- Docs: `scryned-protocol.md` (settings keys `profiles` and
  `profileDetection`, the TOML example, the `profile` row, detection and
  listing rules in Launch profiles and sessions, `profile.detect` with an
  exchange the golden test decodes, the settings view, the leftover
  `settings.jsonc`); `scryned-protocol-next.md` loses Detected launch
  profiles and its acceptance bullet.

Tests added:
- `scryned` `catalog::tests::the_spec_s_nineteen_agents_and_seven_shells`,
  `every_entry_is_a_profile_a_restore_can_resume`;
  `detect::tests::programs_are_found_by_name_in_path_order_and_never_in_relative_folders`,
  `an_entry_that_needs_a_second_command_is_found_only_with_both`,
  `a_file_without_an_execute_bit_is_not_a_program` (Unix),
  `the_login_shell_is_listed_once_as_shell` (Unix),
  `windows_finds_a_name_through_pathext` and `the_login_shell_is_powershell`
  (Windows); `settings::tests::profile_detection_is_on_by_default_and_can_exclude_or_turn_off`,
  `a_leftover_settings_jsonc_is_named_and_never_read`.
- `scryned/tests/profiles.rs` (new):
  `detection_is_by_command_and_cursor_cli_needs_both_commands`,
  `a_settings_profile_is_listed_while_its_program_is_missing`,
  `an_override_replaces_a_catalog_entry_whole`,
  `an_excluded_id_is_not_listed_and_detection_can_be_turned_off`,
  `profile_detect_reports_programs_added_and_removed`,
  `the_login_shell_is_listed_as_shell_and_the_settings_file_is_unchanged`,
  `windows_finds_cmd_and_exe_fixtures_through_pathext` (Windows).
- `scryned/tests/settings.rs`
  `a_leftover_settings_jsonc_is_reported_until_settings_toml_exists`.
- `tests/cli.rs` `profiles_prints_each_profiles_origin_and_path`.

Test count: 1111 before, 1127 after (`cargo test --workspace`, Linux; three
more run on Windows only).

Expected text changed, each because the behaviour changed:
- `scryne-protocol` `every_method_has_a_class`: 73 methods to 74.
- `settings::tests::defaults_and_refusals`: the defaults define no
  profiles; `every_refusal_names_its_keys_line_and_column` gains the new
  refusals.
- `scry` `sessions/tests.rs`: the agent how-to dialog no longer says a
  file starts with the default Shell.
- `scryned/tests/settings.rs`: file text compared with detection off
  appended (`quiet`).

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1127); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (11 allowed warnings); `cargo deny check licenses` pass.
`shellcheck` passes on `tui-sandbox.sh`; `tui-sandbox.ps1` was not parsed
locally (no PowerShell here).

Drafts used: questions 04, 4 (a `settings.jsonc` with no `settings.toml`:
the defaults, and `error` "…settings.jsonc is no longer read; move its
settings to settings.toml" at line 1, column 1, until a `settings.toml`
is written; nothing converted).

Deviations:
- Resume commands come from each CLI's own documentation, not `--help`.
  Claude Code, Copilot CLI and pi document starting a conversation with a
  chosen ID, so their launch command passes `{agent_session}` and `resume`
  resumes it; the others continue the latest. Cursor CLI's pages now
  redirect to another product's, Amp, DeepSeek Harness and Cline document
  resuming only by an ID a launch cannot choose: those four have none.
- A detected agent is typed into the login shell by its catalog command;
  a detected shell's `shell` is the program found.
- On Unix the login shell is the captured environment's `SHELL`, else the
  daemon's own, so a daemon whose login shell sets none still lists
  `shell`.
- `profile.detect`'s `added`/`removed` name detected rows that became
  listed or stopped being listed.
- Detection's exclusions and overrides apply at once on reload; the new
  lookups follow when the environment is captured.
- Test daemons need the Shell profile the defaults used to give, so
  `World` writes `SETTINGS` and in-process daemons take `settings()`.
- The sandbox scripts turn detection off, so a manual sandbox lists only
  its own profiles, as the tests' sandbox does.
- Left for Phase 14: `docs/scryned-design.html`'s default profile text.

Developer observations added to Phase 16: none.

## Phase 05 - Git program

Goal: Git requests run the Git the daemon resolved, and `scry version` and About show which.

### Tasks
- [x] `settings.rs`: `git = { path }`. A path that is not an executable
      file is a settings error, with its line and column.
- [x] `git/command.rs`: a pure `resolve` that tries the setting, then
      `git` (`git.exe`) on the login `PATH`, then on the daemon's own
      `PATH`. On macOS, `/usr/bin/git` counts only when `xcode-select -p`
      succeeds. Every run uses the resolved absolute path in place of
      `Command::new("git")`.
- [x] Git is resolved at start and on reload. With none resolved, every
      Git request gets `unsupported` naming the places searched, and
      discovery waits.
- [x] `daemon.settings` gains `git: {path, version}|null`; `git
      --version` runs once per resolution.
- [x] `scry version` prints the daemon's Git path and version, and About
      (`tui/about.rs`) shows them for each workspace.
- [x] Docs: Git; `scryned-protocol-next.md` loses Git program.

### Acceptance criteria
- Unit tests of `resolve`: each source in turn, macOS's rule with the
  `xcode-select` check stubbed, and none.
- `scryned/tests/git.rs`:
  - With Git only on the login `PATH` (a fixture folder linking the real
    `git`), reads succeed and `daemon.settings` names that path and
    version.
  - `git.path` takes precedence.
  - With no Git, a request gets `unsupported` naming the places.
  - A reload changes the program used.
- `tests/cli.rs`: `scry version` prints the Git path. An `about.rs` model
  test shows it.

### Out of scope
- Git writes.

### Risks / blockers
- Fixture links to `git` need symbolic links on Windows. Use a `git.cmd`
  that forwards to the real one.

### Notes
- Discovery started before a reload keeps the Git it started with.

### Evidence

Modules changed:
- `scryne-protocol` `methods.rs`: `Settings` gains `git`
  (`GitProgram {path, version}`, nullable, required).
- `scryned`: `settings.rs` (`git = {path}`, an absolute path to an
  executable file, refused at the key with its line and column; the example
  shows `[git]`); `git/command.rs` (pure `resolve` over a `Search`: the
  setting, the login `PATH`, the daemon's own `PATH`, macOS's
  `/usr/bin/git` only when `xcode-select -p` succeeds, asked only when that
  program is found; `version_of`; every run takes the program's path);
  `git/mod.rs` (`Program`, a resolution per start and reload made once on
  first use in a `OnceLock`; `resolved`, `program` (`unsupported` naming the
  places), `changed`; `Git::new` takes the daemon's own `PATH`; the service
  resolves first and discovers every root once there is a Git, looking again
  after a reload; a discovery keeps the program it began with);
  `git/calls.rs` (every read takes the program first; `git.refresh` is
  `unsupported` once a resolution found none); `detect.rs` (`runnable`
  public, `lookup_where`, `path_of`); `environment.rs` (`output` public);
  `workspace.rs` (`git.path` in the live settings and the view;
  `settings(git)` puts it in the revision); `server/mod.rs`
  (`Adapters.own_path`); `server/dispatch.rs` (`daemon.settings` waits for
  the current resolution); `server/reload.rs` (each applied reload renews
  the resolution and announces again when the program changed);
  `daemon.rs`.
- `scry`: `run.rs` (`scry version` prints `git<TAB>path<TAB>version`, or
  `none found`); `tui/model.rs` (`DaemonInfo.git`, `Update::Git`);
  `tui/link.rs` (`daemon.settings` read at connect and after
  `event.settingsChanged`); `tui/about.rs` (a Git line under each reached
  workspace).
- Docs: `scryned-protocol.md` (the `git` settings key, resolution rules in
  Git, `daemon.settings`'s `git` and its exchange, the reload paragraph,
  `event.settingsChanged` after a changed resolution);
  `scryned-protocol-next.md` loses Git program and its acceptance bullet.

Tests added:
- `scryned` `git::command::tests::the_setting_then_the_login_path_then_the_daemons_own`,
  `with_no_git_the_places_searched_are_named`,
  `the_macos_shim_counts_only_with_the_command_line_tools` (the check
  stubbed); `settings::tests::git_path_must_name_an_executable_file`.
- `scryned/tests/git.rs` (fixture `git` wrappers that log each run and
  forward to the `git` the tests already need; `git.cmd` on Windows):
  `git_only_on_the_login_path_is_run_and_named`,
  `the_git_path_setting_comes_before_any_path`,
  `with_no_git_requests_name_the_places_searched_and_discovery_waits_for_one`,
  `a_reload_changes_the_program_used`.
- `tests/cli.rs` `version_prints_the_daemons_git_path_and_version`.

Test count: 1127 before, 1136 after (`cargo test --workspace`, Linux).

Expected text changed, each because the behaviour or an API changed:
- `scry` `about::tests::about_names_each_workspace_daemon_and_marks_stale_and_unavailable_ones`
  gains the Git lines; `DaemonInfo` fixtures in `app/tests.rs`,
  `projects/tests.rs`, `sessions/tests.rs`, `workspaces/manage/tests.rs`
  gain `git: None`.
- `settings::tests::the_example_is_the_defaults_and_names_every_key`: the
  uncommented example's `git.path` is replaced by the test's own
  executable, since the path must exist.
- `scryned/tests/git.rs`
  `an_observation_running_across_root_removal_does_not_bring_its_row_back`
  passes the resolved program to `observe`; test `Adapters` in
  `availability.rs`, `files.rs`, `terminals.rs`, `git.rs` gain `own_path`.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1136); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (11 allowed warnings); `cargo deny check licenses` pass.

Drafts used: none.

Deviations:
- Fixture `git` programs are logging wrappers rather than links, so a test
  sees which program ran; Windows uses `git.cmd` as the plan says.
- `daemon.settings` waits for the current resolution (the first may wait
  for the login environment's capture); `event.settingsChanged` right
  after a reload carries the last finished resolution, and a second one
  follows when the reload's resolution finds another program.
- A `git.path` whose file is gone by resolution time is passed over and
  named among the places searched; at parse time it is a settings error.
- `git.refresh` also answers `unsupported` once a resolution found no Git.
- The daemon's own `PATH` is an `Adapters` field so in-process tests can
  have no Git; `scry version` prints `git<TAB>none found` with none.

Developer observations added to Phase 16: none (the macOS launchd row
already covers Homebrew's Git and the tools dialog).

## Phase 06 - Host open

Goal: Open in default app and Show in file manager go through `host.open` on every workspace, this machine's included.

### Tasks
- [x] `scryne-protocol`: `host.open` (mutation; `location`, `mode`, `allowExecutable`).
- [x] `scryned`: an `Opener` adapter in `server::Adapters`, beside
      `spawner` and `disk`.
  - macOS runs `open` and `open -R`.
  - Windows calls `ShellExecuteW` and `explorer /select,`.
  - Elsewhere it runs `xdg-open` and the `FileManager1.ShowItems` call.
    These are the commands `tui/host.rs` `command` builds today, moved.
  - It runs with the captured login environment plus the desktop
    session's display variables. With no desktop session it returns
    `unsupported`, reason `no-desktop`.
- [x] In `default` mode an executable item (an execute bit, `.app`,
      `.command`, `.desktop`, a `PATHEXT` extension, a shortcut or an
      installer) gets `conflict`, reason `executable`, unless
      `allowExecutable` is set. `show` never executes. Locations resolve
      inside roots, as other file requests do, and requests deduplicate by
      operation ID.
- [x] `SCRYNED_TEST_OPENER=<file>` records each request as a JSON line
      and opens nothing. `World` sets it for every test daemon.
- [x] `scry tui` `tui/host.rs`: `Open` and `Reveal` become `host.open`
      calls on the workspace's connection. An `executable` conflict asks,
      then repeats with `allowExecutable`. A `no-desktop` reply disables
      both for that workspace, with its reason, until it reconnects.
      `opener` and `runs_program` leave `scry`.
- [x] `.github/workflows/ci.yml`: `SCRYNE_TEST_REAL_OPENER: "1"` on the
      macOS and Windows runners.
- [x] Docs: Files gains `host.open`; `scryned-protocol-next.md` loses
      Host open.

### Acceptance criteria
- `scryned/tests/host.rs`:
  - `default` and `show` reach the seam with the native path.
  - An executable without `allowExecutable` gets `conflict` and opens
    nothing; with it, it opens. `show` on an executable shows it.
  - `no-desktop` is reported through a seam setting.
  - A repeated operation opens once, and a location outside the roots is
    refused.
- Unit tests: each platform's command and executable rules.
- `tests/protocol.rs`: Show in file manager on beta reaches beta's seam
  file, and Open on an executable asks first.
- With `SCRYNE_TEST_REAL_OPENER=1`, a real daemon runs Show in file
  manager and Open of a `.txt` file.

### Out of scope
- The Linux desktop check (By hand, Phase 16).

### Risks / blockers
- The desktop session's variables for a daemon started before login,
  and how the daemon detects a session on macOS and Windows. Document
  the rule chosen in Evidence.
- The real test leaves windows open on disposable runners.

### Notes
- Item paths reach `xdg-open` and `explorer` as single arguments, never
  through a shell.

### Evidence

Modules changed:
- `scryne-protocol` `methods.rs`: `host.open` (`HostOpen`, `OpenMode`,
  `Opened`), a mutation; 75 methods.
- `scryned`: new `opener.rs` (the `Opener` trait; `NativeOpener`;
  `Recorder`, the seam; pure `invocation`, `executable`,
  `display_variables`, `file_uri`; the `host.open` handler: the location
  resolved inside a root, then no desktop, then the executable rule, then
  the opener, on a blocking thread through the operation store); new
  `platform/windows/desktop.rs` (visible window station, `ShellExecuteW`);
  `platform/mod.rs` and `platform/unix/mod.rs` (`desktop_session`, macOS's
  console owner; `shell_open`); `paths.rs` (`test_opener` from
  `SCRYNED_TEST_OPENER`); `daemon.rs` (the recorder when it is set);
  `server/mod.rs` (`Adapters.opener`, `Shared.opener`; `Shared::new` and
  `with_spawner` take a no-desktop recorder in the state directory);
  `server/dispatch.rs`; `Cargo.toml` (`windows-sys` features).
- `scry`: `tui/host.rs` (`Action::Open`/`Reveal`, `command`,
  `runs_program` and `opener` gone; `Open`, `Opened`, `opened`);
  `tui/attachments.rs` (`Command::Open` sends `host.open`);
  `tui/model.rs` (`Update::Opened`, `Workspace.no_desktop`, cleared by any
  link change); `tui/app/connection.rs` (the notice, the confirmation, the
  disabling); `tui/actions.rs` (`host_open` for every workspace; Open and
  Show need a live workspace with a desktop); `tui/app/keys.rs`
  (`Overlay::Confirm` carries an `Effect`); `tui/commands.rs` (details
  say "Its host's"); `Cargo.toml` (`opener` removed).
- Tests' harness: `integration-tests` `world.rs` (`SCRYNED_TEST_OPENER`
  for every world daemon, `opener_record`, `opened`), `sshd.rs`,
  `inprocess.rs`; `.github/workflows/ci.yml` (`SCRYNE_TEST_REAL_OPENER`
  on macOS and Windows).
- Docs: `scryned-protocol.md` gains Opening on the host (method, rules,
  desktop rule, executable rule, an exchange the golden test decodes);
  `scryned-protocol-next.md` loses Host open and its acceptance bullet;
  `tui-design.md` links the new section; `platform-testing.md` H2 points
  at the new tests.

Desktop session rule chosen (Risks): macOS, the daemon's user owns
`/dev/console`; Windows, the daemon's window station is visible
(`WSF_VISIBLE`), so a service or an SSH session has none; elsewhere
`WAYLAND_DISPLAY` or `DISPLAY` in the daemon's own environment, then the
captured login environment, then `systemctl --user show-environment`, read
per request so a daemon started before login finds the later session.

Tests added:
- `scryne-protocol` `host_open_takes_a_location_a_mode_and_the_executable_flag`.
- `scryned` `opener::tests::each_platform_opens_and_shows_with_its_own_command`,
  `a_file_uri_encodes_every_byte_but_unreserved_ones_and_slashes`,
  `unix_hosts_count_an_execute_bit_and_their_launchers`,
  `windows_counts_pathext_shortcuts_and_installers`,
  `display_variables_come_from_the_first_source_naming_a_display`,
  `the_user_managers_environment_is_read_line_by_line`,
  `the_recorder_writes_a_json_line_per_request_and_can_have_no_desktop`;
  `paths::tests` extended for `SCRYNED_TEST_OPENER`.
- `scryned/tests/host.rs`: `default_and_show_reach_the_opener_with_the_native_path`,
  `an_executable_opens_only_when_allowed_and_show_never_asks`,
  `without_a_desktop_session_nothing_opens_and_no_desktop_is_the_reason`,
  `a_repeated_operation_opens_once_and_a_location_outside_the_roots_is_refused`,
  `the_real_opener_shows_and_opens_a_text_file` (only with
  `SCRYNE_TEST_REAL_OPENER=1`).
- `scry` `host::tests::host_open_is_asked_of_the_daemon_and_its_replies_read`,
  `each_platform_names_its_file_manager`;
  `app::tests::a_host_with_no_desktop_disables_open_and_show_until_it_reconnects`.
- `tests/protocol.rs`
  `show_in_file_manager_on_beta_reaches_betas_opener_and_open_on_a_program_asks_first`.

Test count: 1136 before, 1151 after (`cargo test --workspace`, Linux).

Expected text changed, each because the behaviour changed:
- `app::tests::file_actions_copy_open_and_reveal_through_the_host_boundary`
  renamed `file_actions_copy_through_the_host_boundary_and_open_and_show_through_the_daemon`:
  Open and Show are `host.open` link commands.
- `app::tests::opening_a_program_asks_first`: the daemon's `executable`
  conflict asks, and Enter sends `allowExecutable`.
- `app::tests::a_remote_workspace_disables_open_and_show_with_the_reason`
  replaced by `a_remote_workspace_opens_and_shows_on_its_own_host`.
- `host::tests::each_platform_opens_and_reveals_with_its_own_command` and
  `programs_are_told_apart_by_their_extension` moved to `scryned`'s
  `opener` tests; `sshd::tests` lists `SCRYNED_TEST_OPENER`; test
  `Adapters` and `Paths` gain `opener` and `test_opener`.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D warnings`)
pass; `cargo test --workspace` pass (1151); wasm32 `scryne-protocol` pass;
wasm32 `scryne-client` pass; Windows clippy pass; Windows build pass;
`cargo audit` pass (8 allowed warnings, 11 before: `opener`'s tree left);
`cargo deny check licenses` pass.

Drafts used: none.

Deviations:
- `windows-sys` also gains `Win32_UI_WindowsAndMessaging` (`ShellExecuteW`
  is gated on it in 0.61) and `Win32_System_StationsAndDesktops` (the
  window station check); no new crate.
- The `ShowItems` call adds `--print-reply`, so a missing file manager is
  seen and the item's folder opens with `xdg-open` instead.
- A program still running after five seconds counts as accepted; Explorer's
  exit status is not read.
- With no desktop and an executable item, `no-desktop` answers first.
- `no-desktop` clears on any link change of the workspace, not only on
  reconnect.
- The Show label stays this machine's (`Show in Finder` and so on), as
  before.
- The real-opener test runs in-process with `NativeOpener` in
  `scryned/tests/host.rs`.

Developer observations added to Phase 16: none (its rows already cover the
Linux desktop, the file manager's selection and a daemon started at login).

## Phase 07 - Resize admission

Goal: a resize is admitted only from a free terminal or the current holder, and `scry tui` resizes only for deliberate acts.

### Tasks
- [x] `scryne-protocol`: `Resize.expected_generation` becomes
      `Option<U64>` (required, nullable), and `SizeResult` gains
      `control`.
- [x] `terminals/session.rs` `resize` works on the daemon's clock:
  - Expire the lease first. Validate readiness and dimensions before
    acquiring.
  - `null` acquires only a free terminal: generation plus one, this
    connection the holder.
  - A generation must match, with this connection the holder.
  - Anything else gets `conflict` with the current control, and the size
    is unchanged.
  - An accepted resize renews the five-second lease. A repeated
    operation returns its stored outcome without renewing it.
- [x] `tui/attachments.rs` `Command::Resize` sends `null` when not
      holding, and takes the returned control.
- [x] `scry tui` `terminal.rs` drops `desired`, and `app/keys.rs` stops
      sending a refused resize with the next keys. A refusal shows `Sized
      by another client · Take control` in the status line and is not
      retried. Attach, reconnect, focus, server size events and hidden
      layout send no resize.
- [x] Docs: Input, control and leases; `scryned-protocol-next.md` loses
      Deliberate resize admission; `docs/tui-design.md` gets the refused
      resize rule.

### Acceptance criteria
- `scryned/tests/terminals.rs`, on a paused clock:
  - `null` on a free terminal acquires and resizes.
  - `null` on an occupied one is refused, size unchanged.
  - The holder with a matching generation renews the lease.
  - An old generation after takeover is refused.
  - After expiry, `null` acquires.
  - A repeated operation does not renew the lease.
  - A session that is not ready is refused before anything is acquired.
- `tui/app/tests.rs`: `fit_and_a_refused_resize_kept_until_typing_here`
  becomes a test that a refusal shows the note and typing sends no
  resize.
- `tests/tui.rs`
  `an_agent_started_here_is_answered_in_its_terminal_and_a_second_client_never_resizes`
  extended: across attach, reconnect, focus and the first client's
  resize, the passive client leaves the daemon's size and control row
  unchanged.

### Out of scope
- Pixel-size queries beyond carrying `pixels`.

### Risks / blockers
- Expiry racing a user's resize: refresh control, and acquire only
  while that resize is in progress.

### Notes
- Passive views already pad and scroll the canonical screen.

### Evidence

Modules changed:
- `scryne-protocol` `methods.rs`: `Resize.expected_generation` is
  `Option<U64>` (required, nullable); `SizeResult` gains `control`.
- `scryned` `terminals/session.rs`: `resize` expires the lease, checks
  the attachment is ready, the session live, a `null` caller
  synchronized, and the size within `terminalStateBytes`, then admits
  `null` only on a free terminal and a generation only from its holder;
  anything else is `conflict` with `details.control`. The size is applied
  before the lease changes, so a failed apply acquires nothing; an
  accepted resize sets the lease to five seconds after admission and
  replies `{size, control}`. `terminals/calls.rs` returns that reply.
  Deduplication is the operation store's, so a repeat renews nothing.
- `scry` `tui/attachments.rs`: `Command::Input` loses `fit`, `Attached`
  loses `fit`, `flush` only sends input; `resize` sends `null` unless the
  row says this connection holds control, reads the refusal's control
  (`resized`, `Resized`), and while the same resize is in progress tries
  once more with `null` when that control is free (or with its
  generation when it is this connection's); another holder gives
  `Term::Occupied`. `tui/link.rs` (the `flush` call).
- `scry` `tui/terminal.rs`: `Term.desired` and its panel status text
  gone. `tui/app/keys.rs` `send_input` sends keys only.
  `tui/app/connection.rs`: `REFUSED_RESIZE`, `Sized by another client ·
  Take control`, is the notice for `Occupied`; `fit` no longer clears a
  kept size. `tui/screen.rs` help text; `terminal.rs` (`scry attach`) a
  comment.
- Docs: `scryned-protocol.md` `terminal.resize` row, Input, control and
  leases, a new Resize admission and passive views section, the
  takeover exchange's refusal shown as the failed operation the daemon
  returns (with `details.control`), and a `null` resize exchange the
  golden test decodes; `scryned-protocol-next.md` loses Deliberate
  resize admission and its four acceptance bullets; `tui-design.md` the
  refused resize rule.

Tests added:
- `scryne-protocol`
  `resize_takes_a_required_nullable_generation_and_returns_size_and_control`.
- `scryned/tests/terminals.rs` (paused clock):
  `a_null_resize_acquires_a_free_terminal_and_is_refused_on_an_occupied_one`,
  `the_holder_renews_its_lease_by_resizing_and_an_old_generation_is_refused_after_takeover`,
  `after_expiry_a_null_resize_acquires_and_a_repeated_operation_does_not_renew`,
  `a_resize_before_the_attachment_is_ready_acquires_nothing`.
- `tui/app/tests.rs`: `fit_and_a_refused_resize_kept_until_typing_here`
  replaced by `a_refused_resize_shows_the_note_and_typing_sends_no_resize`.
- `tests/tui.rs`
  `an_agent_started_here_is_answered_in_its_terminal_and_a_second_client_never_resizes`
  extended: the watcher attaches, reports focus, reconnects on a new
  connection (focus reported again) and follows the first client's
  fit; it sends no resize, the daemon's size and control row stay as
  before each step, and after the fit control is still the first
  client's (or lapsed by one generation).

Test count: 1151 before, 1156 after (`cargo test --workspace`, Linux).

Expected text changed, each because the behaviour changed:
- `tui/app/tests.rs` `input` returns the bytes only (`Command::Input`
  has no `fit`), so its 14 `[(bytes, None)]` expectations became
  `[bytes]` and the empty ones `NO_INPUT`.
- The refused-resize notice: `Sized by another client · Take control`.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
warnings`) pass; `cargo test --workspace` pass (1156); wasm32
`scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy
pass; Windows build pass; `cargo audit` pass (8 allowed warnings);
`cargo deny check licenses` pass.

Drafts used: none.

Deviations:
- A `null` resize from a connection that has not synchronized its state
  is refused `invalidState`, as input from one is refused `notReady`.
- `scry attach` still takes a free terminal with `terminal.takeControl`
  and a size; only `scry tui` changed.
- The capture of the note is Phase 13's `40-resize`.

Developer observations added to Phase 16: none.

## Phase 08 - Folder completion anywhere on the host

Goal: Add folder… and New project… complete typed paths anywhere on the workspace's host.

### Tasks
- [x] `host.listFolders`, shaped as questions 04, 3 drafts:
      `scryne-protocol` types and a `scryned` handler in a new
      `files/folders.rs`. A leading `~` expands through
      `names::home_expanded`. It lists only folders the daemon user can
      read, a page at a time with `total`, and registers nothing.
- [x] `scry tui` `tui/projects.rs` path field (`Host::complete`,
      `candidates`): ask `host.listFolders` for the typed path's folder
      on that workspace's connection, for any workspace, in place of
      completing only inside roots. `~` now completes on remote
      workspaces as well (018 Phase 07's deviation).
- [x] An answer for an older typed path is dropped.
- [x] Docs: Roots and projects gains `host.listFolders`.

### Acceptance criteria
- `scryned/tests/files.rs`:
  - Only subfolder names are listed; files never are, and hidden folders
    are flagged.
  - Paging works with a cursor and `total`.
  - A file path, and a missing path, are refused with their reasons.
  - On Unix, an unreadable folder gets `permissionDenied`.
  - `~` expands, and no root row is added.
- `projects` tests: completion outside the roots, `~` on a remote
  workspace, and a stale answer ignored.
- `tests/navigator.rs`: New project… on beta completes a folder outside
  its roots.

### Out of scope
- Completing file names; browsing outside the roots in the Files tree.

### Risks / blockers
- A folder with thousands of subfolders: the field shows the first page
  and narrows as the user types.

### Notes
- `root.add` keeps its own `~` expansion.

### Evidence

Modules changed:
- `scryne-protocol` `methods.rs`: `host.listFolders` (`ListFolders`:
  `nativePath` bounded at 32768 bytes plus Page fields; `Subfolder`
  `{name, hidden}`), a query returning `Page<Subfolder>`; 76 methods.
  `types.rs` (the `Page.total` comment).
- `scryned`: new `files/folders.rs` (`folder`: `~` through
  `names::home_expanded`, else absolute or `-32602`; `subfolders`: missing
  or `notAFolder` as `notFound` with `details.reason`, an unreadable
  folder `permissionDenied`; readable subfolders and links to folders by
  name, hidden by a `.` or the Windows attribute; `list` on a blocking
  thread); `files/mod.rs`, `files/calls.rs` (`hidden_attribute` shared);
  `server/dispatch.rs` (paged as `file.list`, with `total`);
  `server/mod.rs` (`Adapters.home`, `Shared.home`, `names::home()` by
  default) and `daemon.rs`.
- `scry`: `tui/projects.rs` (`Completion::Roots` before a separator, else
  `Completion::In {folder, prefix}`; `Subfolders` on the `Dialog`, asked a
  page at a time up to `LIST_MOST`, taking only the latest request's
  answer; `reconcile_folders`, `folders_done`, `folders_lost`,
  `waiting_on_folders`; `Host::of` loses the home and `candidates` reads
  the dialog's `Subfolders`); `tui/fetch.rs` (`FileCommand::Folders`,
  `Folders`); `tui/model.rs` (`Update::Folders`); `tui/app/connection.rs`;
  `tui/browse.rs` (the reconcile and `waiting_on_files`); `tui/app.rs` and
  `tui/mod.rs` (the client's own home, `set_home` and `this_home` gone).
- Tests' harness: every test `Adapters` gains `home` (`files.rs` a `home`
  folder in its own directory, the rest `None`).
- Docs: `scryned-protocol.md` Roots and projects gains the
  `host.listFolders` row, its rules and an exchange the golden test
  decodes; `scryned-protocol-next.md` had no section for it;
  `tui-walkthrough.md` 13.7 step 2 types the path folder by folder.
- Captures: `25-workspace-dialogs` waits for the listed folders before
  `new-project` and before Tab in `add-folder`.

Tests added:
- `scryne-protocol` `host_list_folders_takes_a_native_path_and_pages_names`.
- `scryned` `files::folders::tests::a_folder_is_absolute_or_starts_at_the_home`.
- `scryned/tests/files.rs`:
  `host_list_folders_pages_subfolders_outside_the_roots_and_registers_nothing`,
  `host_list_folders_refuses_a_file_and_a_missing_path`,
  `host_list_folders_refuses_an_unreadable_folder_and_leaves_out_unreadable_ones`
  (Unix; skipped for a user whose reads ignore modes),
  `host_list_folders_expands_a_leading_tilde_to_the_home`.
- `tui/projects/tests.rs`:
  `the_path_field_completes_roots_then_any_folder_on_the_host` (replaces
  `the_path_field_completes_roots_then_folders_inside_a_root`),
  `tilde_completes_on_a_remote_workspace_from_its_daemon`,
  `an_answer_for_an_older_typed_path_is_dropped`.
- `tests/navigator.rs` `new_project_on_beta_completes_a_folder_outside_its_roots`.

Test count: 1156 before, 1165 after (`cargo test --workspace`, Linux).

Expected text changed, each because the behaviour changed:
- `tests/navigator.rs`
  `new_project_with_a_home_path_then_add_remove_and_rename_its_folders`:
  `~/work/` now lists alpha's folders as `atlas/` and `notes/` (the
  host's separator), not the roots' paths `~/work/atlas`.
- `tui/projects/tests.rs`
  `a_windows_hosts_paths_complete_ignoring_case_and_either_separator`
  and `add_folder_lists_where_the_path_is_and_appends_the_folder` answer
  `host.listFolders` pages in place of `file.list` listings.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
warnings`) pass; `cargo test --workspace` pass (1165); wasm32
`scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy
pass; Windows build pass; `cargo audit` pass (8 allowed warnings);
`cargo deny check licenses` pass.

Drafts used: questions 04, 3 (the shape of `host.listFolders`), marked
(V) in the reference.

Deviations:
- The daemon's home is an adapter (`Adapters.home`), so the `~` test
  lists a temporary folder, never the developer's home; `root.add` keeps
  its own expansion.
- A subfolder the daemon user cannot read is left out of the listing
  and of `total`.
- The path field offers the registered roots until a separator is typed;
  `~` alone lists the home. A hidden folder is offered once a prefix is
  typed. The client pages a folder up to `LIST_MOST` (2000) folders; a
  later page lost to a changed folder keeps the pages already in.
- The client no longer knows this machine's home: every workspace's
  `~` goes to its daemon.

Developer observations added to Phase 16: none.

## Phase 09 - Profiles in scry tui

Goal: New agent and New shell list settings and detected profiles with their paths, and Copy settings entry copies a profile's TOML.

### Tasks
- [x] `tui/sessions.rs` `profile_picker`: settings profiles first, then
      detected ones, each detected row with its resolved path.
- [x] A profile's context menu (`commands.rs`, `menus.rs`) offers Copy
      settings entry: the full `[profiles.ID]` entry as TOML, without
      nulls, with a comment naming the resolved path. It copies by the
      host route (020).
- [x] Changed profile rows update an open picker (`model.rs`).
- [x] Finding (019 Phase 09): a session whose profile is no longer
      listed keeps the name it started with; a lost shell no longer reads
      `❯ sh`.

### Acceptance criteria
- `sessions` tests: the order, the path shown, and Copy settings entry's
  text, which `Settings::parse` reads back into the same profile.
- `tests/arrangement.rs`: alpha with no settings profiles and a fixture
  agent on its `PATH`, detection on, lists that agent under New agent.
- A navigator test for the finding: the row keeps its name after its
  profile leaves the settings.

### Out of scope
- Edit workspace settings… and the no-profile dialog's offer (10).

### Risks / blockers
- Pickers that key rows by position break when detection reorders them;
  key them by profile ID.

### Notes
- An agent profile's group follows its `agent` mark, whatever its origin.

### Evidence

Modules changed:
- `scry` `tui/commands.rs`: `Cmd::CopySettingsEntry` (`profile.copy-settings-entry`,
  Agents, `Ctrl+K a y`, 107 commands), `Needs::Profile`,
  `Item::Profile {workspace, profile}`, `Kind::Profile` ("Launch
  profile"), whose menu and More… hold Copy settings entry.
- `tui/places.rs` `profiles`: grouped by the `agent` mark alone; the
  settings file's profiles by name, then the detected ones by name; a
  detected row's detail is `detected · PATH`, a settings row's as before.
- `tui/sessions.rs`: `NEW_AGENT`, `NEW_SHELL`, `PROFILE_MENU`;
  `profile_choices` (the rows, out of `actions.rs`); `settings_entry`
  (the row less `origin` and `path`, through `scryned::settings::to_toml`,
  nulls left out, a detected entry after `# Detected at PATH; in
  settings.toml this entry replaces the detected one`); `profile_item`;
  `profiles_changed`; `picker_profile_menu`; `copy_settings_entry`
  (`Effect::Host(Action::Copy)`, the host route).
- `tui/actions.rs`: `profile_picker` builds from `profile_choices` with the
  `PROFILE_MENU` hint; the breadcrumb and check of `Item::Profile`;
  `create` passes the profile's name.
- `tui/app/keys.rs` (Shift+F10 in a picker opens the selected profile's
  menu), `tui/app/mouse.rs` (a right-click on a picker row selects it and
  opens its profile's menu), `tui/app/connection.rs` (a moved
  `profiles_seen` refreshes an open New agent or New shell),
  `tui/palette.rs` (`Picker::replace_all`, keeping the query and the
  selected choice by a comparison, here the profile ID).
- `tui/model.rs`: `PROFILE_NAME`; `Workspace.profiles_seen`; session
  names fall back to the profile's name kept in the session's `meta`
  (`started_as`). `tui/attachments.rs`: `Create.name`, sent as
  `meta: {profileName}` at `terminal.create`.
- `integration-tests` `sandbox.rs`: `Sandbox::with_detected_agent` (alpha:
  no settings profile, detection on, `env.PATH` a `bin` holding an empty
  executable `claude`), `detected_agent`.

Tests added:
- `tui/sessions/tests.rs`:
  `new_agent_and_new_shell_list_settings_profiles_then_detected_ones_with_their_paths`,
  `a_profiles_group_follows_its_agent_mark`,
  `copy_settings_entry_copies_the_whole_entry_the_settings_read_back`
  (`Settings::parse` gives the same profile, `origin` settings and no
  `path`), `copy_settings_entry_needs_a_profile`,
  `changed_profile_rows_update_an_open_picker_keeping_the_selected_profile`,
  `a_session_keeps_its_profiles_name_once_the_profile_leaves`.
- `tests/arrangement.rs`
  `new_agent_lists_an_agent_detected_on_the_login_path_and_copies_its_entry`
  (the row's path, its right-click menu, the copy through OSC 52).
- `tests/navigator.rs`
  `a_shell_keeps_its_name_after_its_profile_leaves_the_settings` (fails
  without the fix: the row read `❯ sh`).

Test count: 1165 before, 1173 after (`cargo test --workspace`, Linux).

Expected text changed, each because the behaviour changed:
- `app/tests.rs`
  `the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`:
  Shortcut help scrolls 58 rows, not 57, past the new Agents row.
- `commands.rs` `targets()` gains the profile target.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
warnings`) pass; `cargo test --workspace` pass (1173); wasm32
`scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy
pass; Windows build pass; `cargo audit` pass (8 allowed warnings);
`cargo deny check licenses` pass.

Drafts used: none.

Deviations:
- A profile's menu opens from its row in New agent here or New shell
  here, by right-click or Shift+F10 (Context actions' key); the picker's
  hint line says so. Ctrl+K `.` closes an open picker, so it does not
  reach the row. In the palette, Copy settings entry is disabled with
  "choose a profile first: right-click it in New agent here or New shell
  here".
- The finding is fixed by the client: `scry tui` writes the profile's
  name into the session's `meta` (`profileName`) at `terminal.create`,
  and a row whose profile is no longer listed shows it. Sessions started
  before this build, or by `scry new`, still fall back to the program.
- A settings row's detail stays `kind · command`; only detected rows
  show `detected · PATH`.
- Captures of the picker and the profile menu are Phase 13's
  (`37-profiles`); `docs/tui-design.md` on the `meta` key is left for
  Phase 14.

Developer observations added to Phase 16: none.

## Phase 10 - Edit workspace settings…

Goal: a workspace daemon's settings open, edit and save from `scry tui` with the draft protection of any file, and their errors show on the band.

### Tasks
- [x] `tui/recovery.rs` gains `Place::Settings` (the record names its workspace). The
      document (`document.rs`, `docview.rs`) reads through
      `daemon.settingsFile` and its revision, in Source. On
      `event.settingsChanged` it reads again, and a draft meets the change
      as a file's draft does.
- [x] Save (`save.rs`) sends `daemon.saveSettings` with the revision
      read. A `conflict` opens Review, as for a file. An invalid save
      keeps the draft and shows its reason with line and column.
- [x] `workspaces/manage.rs`, `commands.rs` and the palette: Edit
      workspace settings… becomes available, where it was unavailable
      since 018. Open configuration stays the client's own files.
- [x] Copy settings entry and the no-profile dialog
      (`sessions.rs` `how_to_add_profile`) offer Edit workspace
      settings…. The dialog shows the path `daemon.settingsFile` returns
      and no longer says to restart `scryned`.
- [x] The band (`workspaces.rs`, `navigator.rs`) shows
      `daemon.settings.error` with line and column, and names the
      `pendingRestart` keys.

### Acceptance criteria
- Model tests:
  - Opening reads the file, and Save sends its revision.
  - An invalid save keeps the draft and shows line and column.
  - A conflict opens Review.
  - The draft's record is restored at launch.
- `manage/tests.rs`
  `a_band_offers_the_workspace_commands_and_settings_waits_for_021`:
  Edit workspace settings… is available. The test is renamed.
- `tests/protocol.rs`, on beta:
  - Saving a new settings profile from Edit workspace settings… makes
    New agent list it.
  - An invalid save keeps the draft and shows line and column.
  - An invalid file written outside `scry tui` shows its error on beta's
    band within five seconds.

### Out of scope
- Editing the client's own files (Open configuration, as now).

### Risks / blockers
- Recovery records gain a variant. A record from an older build still
  loads; check its round-trip test.

### Notes
- The settings file stays outside every root and is reached only
  through these methods.

### Evidence

Modules changed:
- `scry` `tui/model.rs`: `DaemonSettings` (Git, `error`, `pendingRestart`,
  the file's path); `Update::Settings` replaces `Update::Git`;
  `Workspace.settings`.
- `tui/link.rs`: `settings_of` reads `daemon.settings` at connect and on
  `event.settingsChanged`, and `daemon.settingsFile`'s path at connect;
  `read_settings` answers a document read as `Update::Read`;
  `Command::ReadSettings` and `Command::SaveSettings` reach the worker.
- `tui/attachments.rs`: `Command::ReadSettings`, `Command::SaveSettings`,
  `Command::Lookup.settings`.
- `tui/save.rs`: `SettingsRequest`, `SaveOutcome::Invalid`,
  `Saves::save_settings` (recorded in the pending store, judged by
  `SaveCall`), lookups and connect-time settling of `daemon.saveSettings`
  records with their text.
- `tui/document.rs`: `SETTINGS` (`settings:/settings.toml`, the key's
  path), `is_settings`, `settings_version` and `settings_revision` (the
  base's version holds the settings revision; a missing file's is
  `no-file`, saved with a null revision), `Document.refused`.
- `tui/docview.rs`: settings documents read through `ReadSettings`, again
  on each connection and on `settings_changed`; the state line names
  `WORKSPACE's daemon settings: PATH` last and `not saved: line L, column
  C: …` after an invalid save.
- `tui/editing.rs`: Save of a settings document sends
  `daemon.saveSettings` with its revision; `Invalid` keeps the draft;
  Save as refused; `Answer::EditSettings`; lookups say which method.
- `tui/recovery.rs`: `Place::Settings`.
- `tui/commands.rs`, `tui/actions.rs`, `tui/workspaces/manage.rs`
  (`edit_settings`): Edit workspace settings… needs a workspace and opens
  the document; a profile's menu offers it beside Copy settings entry; a
  settings document's menus leave out path, New … here, Save as and Show
  changes, and path commands refuse it; its breadcrumb is
  `WORKSPACE › settings.toml`.
- `tui/sessions.rs`: the no-profile dialog names `daemon.settingsFile`'s
  path, says nothing of a restart, and offers Edit workspace settings…
  (Enter), Copy example (Y) and Close; New agent's Add an agent row runs
  Edit workspace settings….
- `tui/navigator.rs`: `settings_notes` on a connected band.
- `tui/saveas.rs`, `tui/app/connection.rs`, `tui/about.rs`, `tui/mod.rs`.
- `integration-tests`: `tests/protocol.rs`, `tests/arrangement.rs`,
  `captures/25-workspace-dialogs.capture`.

Tests added:
- `editing/tests.rs`:
  `edit_workspace_settings_reads_the_file_and_save_sends_its_revision`,
  `an_invalid_settings_save_keeps_the_draft_and_shows_line_and_column`,
  `a_settings_conflict_offers_review_as_for_a_file`.
- `recovery/tests.rs` `a_settings_draft_is_recorded_and_restored_at_launch`
  (the record's round trip with its base, and restore at launch).
- `navigator.rs`
  `a_band_shows_the_settings_error_and_what_waits_for_a_restart`.
- `tests/protocol.rs`:
  `edit_workspace_settings_on_beta_saves_a_profile_that_new_agent_then_lists`,
  `an_invalid_save_of_betas_settings_keeps_the_draft_and_shows_line_and_column`,
  `an_invalid_settings_file_written_outside_shows_its_error_on_betas_band`
  (shown within five seconds, cleared by a valid file).

Test count: 1173 before, 1181 after (`cargo test --workspace`, Linux).

Expected text changed, each because the behaviour changed:
- `manage/tests.rs`: renamed
  `a_band_offers_the_workspace_commands_and_edit_workspace_settings`;
  the command is available.
- `sessions/tests.rs`: renamed
  `new_agent_lists_every_agent_profile_and_last_edit_workspace_settings`
  (the last row runs the command);
  `with_no_profile_of_a_kind_new_shell_or_new_agent_says_how_to_add_one`
  (Y copies, Enter edits, the read path shown);
  `copy_settings_entry_copies_the_whole_entry_the_settings_read_back`
  gains the profile menu's Edit workspace settings….
- `app/tests.rs`
  `unavailable_commands_are_found_with_their_reason_and_never_run`: its
  unavailable command is Copy settings entry, as no command is listed for
  later any more.
- `tests/arrangement.rs` `new_shell_with_no_shell_profile_says_how_to_add_one`:
  the sandbox's settings path, the three offers, no restart.
- `captures/25-workspace-dialogs.capture`: hovering Edit workspace
  settings… shows its description, not a reason.
- `about.rs` test: `Update::Settings` for `Update::Git`.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
warnings`) pass; `cargo test --workspace` pass (1181); wasm32
`scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy
pass; Windows build pass; `cargo audit` pass (8 allowed warnings);
`cargo deny check licenses` pass.

Drafts used: questions 04, 2 as built in Phase 03 (`limits` among the
`pendingRestart` keys the band names); nothing new.

Deviations:
- `Place::Settings` carries nothing: the record's own `workspace` names
  whose settings file it is.
- A conflict does not raise the Review overlay by itself: as for a file,
  the draft is kept, marked changed, the server's text read, and Review
  changes offered.
- The no-profile dialog's Enter is now Edit workspace settings…; Copy
  example moved to Y.
- Earlier `daemon.saveSettings` records are looked up at connect, as
  `file.save` ones are.
- `Needs::Later` is kept in the registry with no command using it.

Developer observations added to Phase 16: none.

## Phase 11 - Routes and connection workers

Goal: a workspace's SSH connection never prompts over the screen, and a workspace shown again takes no late messages from its old worker.

### Tasks
- [x] Finding (018 Phase 03): the worker's `scry remote bridge` over SSH
      runs `ssh` in BatchMode (`route.rs`). When it fails for want of an
      answer, the band says so, and Reconnect hands the terminal to `ssh`,
      suspending `scry tui` as Add workspace… does.
- [x] Finding (018 Phase 04): each worker's messages carry its
      generation, and `model.rs` drops those from a worker already
      replaced, so a workspace shown again moments after Remove applies
      none of the old worker's.

### Acceptance criteria
- `route.rs` unit test: the bridge's `ssh` arguments include
  `BatchMode=yes`.
- `tests/routes.rs`, where `sshd` is required as in its other tests: a
  password-only host's band says it needs an answer, and nothing is drawn
  over the screen.
- `workspaces/tests.rs`: after Show again, an update from the removed
  worker is dropped.

### Out of scope
- Other route kinds; managing SSH keys.

### Risks / blockers
- Telling "needs an answer" from other SSH failures: reuse `route.rs`'s
  existing rule for BatchMode failures.

### Notes
- Add workspace… itself already runs in BatchMode first (018 Phase 03).

### Evidence

Modules changed:
- `scry` `route.rs`: `endpoint` takes `batch`; the SSH bridge's `ssh`
  gets `-o BatchMode=yes` with it. `scry` commands pass `false` and ask
  in their terminal as before (`run.rs`).
- `native.rs`: `OpenError::Helper` (the account, the helper's exit code
  and its standard error) when TLS over a route helper fails;
  `Session::open_within` for a longer connect bound.
- `tui/link.rs`: `link::open` opens a session for the worker and for
  file jobs: `ssh` in `BatchMode` unless asking, and a failure `asks`
  (`route.rs`'s rule, reused) accepts becomes `Ended::Asks` with what
  `ssh` said. Not retried by itself; `Command::ReconnectAsking` retries
  with `ssh` free to ask, bounded by five minutes. `spawn` takes the
  worker's generation, which every `Message` carries.
- `tui/attachments.rs`: `Ended::Asks`, `Command::ReconnectAsking`,
  `Reporter.generation`.
- `tui/jobs.rs`: jobs open through `link::open` (`BatchMode`), say that
  `ssh` needs an answer, and report with their workspace's generation
  (`Jobs::shown`).
- `tui/model.rs`: `Link::Asks`, `Message.generation`,
  `Workspace.generation` (kept by `reset`).
- `tui/app/connection.rs`: a message of another generation is dropped.
- `tui/workspaces/manage.rs`: Show again takes the next generation.
- `tui/app.rs`, `tui/actions.rs`: `Effect::ReconnectAsking`, which
  Reconnect of a workspace in `Link::Asks` gives; Reconnect all only
  tries again.
- `tui/mod.rs`: `reconnect_asking` suspends `scry tui` as Add
  workspace… does, prints what asks, sends `ReconnectAsking`, applies
  updates until the worker has connected or failed, then takes the
  terminal back and redraws; `resume` spawns the next generation.
- `tui/navigator.rs` (`asks`: the band's two notes and `✗`),
  `tui/about.rs`, `tui/workspaces.rs` (`reconnecting`).
- `integration-tests/src/sshd.rs`: a second port where `sshd` also takes
  passwords (`Match LocalPort`), and the `password_only` wrapper, which
  trusts the host key and offers no user key.

Tests added:
- `route.rs` `the_bridge_runs_ssh_in_batch_mode_when_asked_to`.
- `workspaces/tests.rs`
  `after_show_again_an_update_from_the_removed_worker_is_dropped` (red
  without the generation),
  `a_workspace_whose_ssh_needs_an_answer_says_so_and_reconnect_hands_ssh_the_terminal`.
- `tests/routes.rs` (Unix; skip without `sshd`, `ssh` or `ssh-keygen`):
  `a_password_only_hosts_band_says_it_needs_an_answer_and_nothing_is_drawn_over_the_screen`
  (red without `BatchMode`: `ssh`'s prompt sat over the screen),
  `reconnect_hands_ssh_the_terminal_when_the_connection_needs_an_answer`
  (an unknown host key: `BatchMode`, then the terminal, answered `yes`,
  `ssh ●`),
  `ctrl_c_at_a_reconnects_password_prompt_returns_to_scry_tui`.

Test count: 1181 before, 1187 after (`cargo test --workspace`, Linux).

Expected text changed: none. Every `Message` literal in the model tests
gains `generation: 0`, a constructor change.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
warnings`) pass; `cargo test --workspace` pass (1187); wasm32
`scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy
pass; Windows build pass; `cargo audit` pass (8 allowed warnings);
`cargo deny check licenses` pass.

Drafts used: none of questions 04.

Deviations:
- The model test sits in `workspaces/tests.rs` as planned, calling
  `remove_workspace` and `show_workspace` directly.
- During Reconnect's run in the terminal, `ssh`'s standard error stays
  captured, not passed through as Add workspace…'s is: the bridge's
  `ssh` lives on after `scry tui` takes the terminal back, and anything
  it said later would draw over the screen. Its prompts reach the
  terminal (`/dev/tty`), and a failure's message reaches the band.
- Reconnect suspends `scry tui` only for a workspace whose band says
  `ssh` needs an answer; Reconnect all tries each again in `BatchMode`.
- File jobs over SSH run `BatchMode` too and fail with "ssh needs an
  answer … Reconnect the workspace to answer it".
- Not changed: Add workspace…'s own check of the new token
  (`run::sign_in`'s session after the bootstrap) still dials without
  `BatchMode`, so a password-only host asks a second time over the
  screen while a login finishes. Only the bootstrap was in scope (018
  Phase 03); left for routing to a later phase or spec.
- No review capture of the band: it needs the harness's `sshd`, which
  `tests/captures.rs` does not start; Phase 13's list does not name it.

Developer observations added to Phase 16: Reconnect over SSH with a
passphrase-protected key and no agent, and to a password host, on a
real host and on Windows' OpenSSH.

## Phase 12 - Attention and the Files tree

Goal: Attention's words and counts match their sessions, and an expanded Files tree notices outside changes.

### Tasks
- [x] Finding (018 Phase 13): the Attention panel words a read exit as
      the session's row does, not `done` (`tui/attention.rs`).
- [x] Finding (019 Phase 09): a project row's `?` count includes only
      sessions that need input. Atlas read `? 2` with one agent needing
      input and one done.
- [x] Finding (019 Phase 09): a lost session's Attention no longer reads
      `? input`. Fix it where the stale state is kept: the daemon's
      `attention.rs` or `workspace.rs` `restarted`, or the client.
- [x] Finding (020 Phase 12): the Files tree watches its expanded folders
      through `file.watch`, which takes folders (`browse.rs`,
      `fetch.rs`), and lists a folder again on its event. A collapsed
      folder is unwatched, within the subscription limits.

### Acceptance criteria
- One test per task, red before the fix:
  - the Attention line's word for a read exit;
  - the project row's count;
  - a lost session's Attention, tested in `scryned/tests/attention.rs`
    if the daemon keeps it, otherwise beside the client module;
  - `tests/navigator.rs`: a folder a shell makes in an expanded atlas
    folder appears with no user action.

### Out of scope
- New Attention states; OSC 26.

### Risks / blockers
- Many expanded folders: one watch holds up to 200 locations, and
  subscriptions are limited per connection. Batch the folders into
  watches, and say in the tree when some go unwatched.

### Notes
- These findings were routed here because they concern the Attention
  model and file watching.

### Evidence

Modules changed:
- `scry` `tui/summary.rs`: `ended`, `need_glyph` and `word`, shared by a
  session's row and the Attention panel, so a read exit of a session
  ended on purpose reads `ended` in both, `done` otherwise.
- `tui/attention.rs`: the line's glyph and word come from `summary`.
- `tui/navigator.rs`: `state` uses the shared word; `badges` gives each
  need its own badge and count (`? 1 ✗ 1 ● 1`), the most pressing first;
  `UNWATCHED`, the note under an expanded folder no watch holds.
- `scryned` `workspace.rs`: `Workspace::open` passes a lost session's
  stored attention row through `lost`: `working` and `needs*` become
  `unknown`, read, source `exit`, no message, new revision, `since`
  kept; `done`, `error`, `exited` and `idle` are kept.
- `tui/fetch.rs`: `FileCommand::WatchFolders` (the whole set); `Files`
  watches the tree's folders in batches of up to `FOLDER_BATCH` (200) in
  at most `FOLDER_WATCHES` (4) subscriptions, watching still-wanted
  folders again before ending a batch that held a collapsed one;
  `relisted` maps an event's changes to the wanted folders they touch; a
  resynced batch is listed again and watched again in halves, so a folder
  too large to watch ends only its own watch and is left unwatched;
  `Update::Unwatched` reports the wanted folders no watch holds, and one
  watched again is listed again.
- `tui/link.rs`: `Files::resync` is async and takes the session.
- `tui/model.rs`: `Update::Relist` (marks listings stale),
  `Update::Unwatched`; `Workspace.watched_folders` and
  `unwatched_folders`, cleared when the connection goes.
- `tui/browse.rs`: `folder_of`; `reconcile_folder_watches` sends each
  live workspace's expanded folders when the set moves, before the
  listings, so no change falls between watch and list.
- `docs/scryned-protocol.md` (Attention): a lost session's attention.

Tests added:
- `attention::tests::a_read_exit_is_worded_as_its_sessions_row_words_it`
  (red: `done` for the ended session).
- `navigator::tests::a_project_rows_input_count_holds_only_the_sessions_that_need_input`
  (red: `? 3`).
- `scryned/tests/attention.rs` `a_lost_sessions_attention_no_longer_needs_input`
  (red: `needsInput`, unread, after the restart).
- `browse::tests::expanded_folders_are_watched_and_a_change_made_elsewhere_lists_one_again`,
  `fetch::tests::a_watch_event_lists_again_the_wanted_folders_it_touches`.
- `tests/navigator.rs`
  `a_folder_a_shell_makes_in_an_expanded_folder_appears_with_no_user_action`
  (red with the watches turned off: the folder never appeared).

Test count: 1187 before, 1193 after (`cargo test --workspace`, Linux).

Expected text changed: none.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
warnings`) pass; `cargo test --workspace` pass (1193); wasm32
`scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy
pass; Windows build pass; `cargo audit` pass (8 allowed warnings);
`cargo deny check licenses` pass.

Drafts used: questions 04, 5 (a project row's badges, one per need) and
6 (a lost session's attention), both drafted in this phase.

Deviations:
- The project row's other needs keep their own badges rather than
  disappearing (question 5's draft).
- The tree's location browser in dialogs is not watched; only the
  navigator's expanded folders.
- No review capture: the badges already show in existing captures, and
  the unwatched note needs more than 800 expanded folders or a refused
  watch, which no capture script sets up.
- A session marked lost while the daemon runs (a panicked session task)
  keeps its attention row; only a restart's lost sessions change.

Developer observations added to Phase 16: none.

## Phase 13 - Review captures

Goal: captures show 021's visible states in the three themes.

### Tasks
- [x] New scripts, each in `tests/captures.rs`:
  - `36-protocol`: a band with both versions, a band with a settings
    error and its line and column, and `pendingRestart`;
  - `37-profiles`: New agent with settings and detected rows and their
    paths, and a profile's menu with Copy settings entry;
  - `38-settings`: the settings document, the invalid-save notice, and
    the no-profile dialog's offer;
  - `39-host-open`: the executable confirmation, and Open and Show
    disabled for `no-desktop`;
  - `40-resize`: `Sized by another client · Take control`.
- [x] Fix differences from the mockup in 021's elements.

### Acceptance criteria
- Each capture renders in tokyo-night, catppuccin-latte and terminal,
  with RGB checked under 16 colours and `NO_COLOR`.

### Out of scope
- Visual judgment (Phase 16).

### Risks / blockers
- A band showing a mismatch or a settings error needs beta's daemon in
  that state. A capture step may be needed to set a daemon's
  environment or write its settings; document it in `captures/README.md`.

### Notes
- `SCRYNE_CAPTURES` per `captures/README.md`.

### Evidence

Modules changed:
- `integration-tests/captures/`: new scripts `36-protocol` (beta's band
  with both versions; alpha's band waiting for the next start on
  `limits`, then with a settings error at line 11, column 10 beside it),
  `37-profiles` (New agent here: Fixture agent from the settings, then
  Claude Code `detected · …/bin/claude`; the profile's menu with Copy
  settings entry hovered), `38-settings` (beta's `settings.toml` in
  Source, `= broken` saved and refused at line 1, column 1 with the
  draft kept, alpha's no-profile dialog with its path and Edit workspace
  settings…), `39-host-open` (beta with no desktop: the Files menu with
  Show in file manager hovered for its reason; Open on atlas's
  `build.cmd` asking first), `40-resize` (another client holding a shell
  at 40×10: the footer's `view only: another client has control · 40×10
  padded`, then a window resize refused with `Sized by another client ·
  Take control`). Each runs under tokyo-night, catppuccin-latte and
  terminal. `README.md` documents the new steps.
- `integration-tests/src/capture.rs`: leading steps `detect`,
  `daemon-env WORKSPACE NAME VALUE` and `program "PATH" "TEXT"`; steps
  `daemon-setting WORKSPACE "LINE"` and `hold COLS ROWS`. With beta's
  daemon started again, `scry tui` starts once beta's band shows rather
  than beacon.
- `integration-tests/src/sandbox.rs`: `with_agent_and_detection`,
  `restart_with` (what `with_beta_speaking` now uses), `daemon_settings`,
  `append_daemon_setting` (the file replaced by a rename, so the watch
  never reads it half written), `started_showing`.
- `integration-tests/src/terminal.rs`: `Tty::hold` attaches to a running
  session as another client, takes control at a size, and renews the
  lease every second by a same-size `terminal.resize` with its
  generation, which resets nobody's attachment.
- `scryned` `paths.rs`, `daemon.rs`: `SCRYNED_TEST_NO_DESKTOP`, with
  `SCRYNED_TEST_OPENER`, makes the recorder report no desktop session
  (`Paths.test_no_desktop`); `world.rs` and the daemon tests' `Paths`
  literals gain the field.
- `tests/captures.rs`: the five scripts; a `PROTOCOL` table of 021's
  states and their captures; the Session footer's `held elsewhere` is
  now captured (`40-resize`) and leaves `NOT_DRAWN`.

Tests added:
- `tests/captures.rs`: `protocol_mismatch_settings_error_and_pending_restart`,
  `detected_profiles_and_copy_settings_entry`,
  `edit_workspace_settings_and_the_no_profile_dialog`,
  `host_open_executable_and_no_desktop`,
  `resize_refused_while_another_client_holds_control`,
  `protocol_settings_profiles_host_open_and_resize_have_review_captures`.
- Extended: `capture::tests` (the new steps parsed and refused, naming
  the line), `paths::tests::overrides_win_empty_ones_are_ignored_and_relative_ones_fail`
  (`SCRYNED_TEST_NO_DESKTOP`).

Test count: 1193 before, 1199 after (`cargo test --workspace`, Linux).

Expected text changed: `capture::tests` `empty`'s refusal names the new
steps it refuses beside it (`detect`, `hold`, `daemon-env`).

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
warnings`) pass; `cargo test --workspace` pass (1199); wasm32
`scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy
pass; Windows build pass; `cargo audit` pass (8 allowed warnings);
`cargo deny check licenses` pass.

Drafts used: none new.

Deviations:
- A daemon test seam, `SCRYNED_TEST_NO_DESKTOP`, was added: no child
  daemon could report `no-desktop`, which `39-host-open` needs.
- `38-settings`'s no-profile dialog is New agent here's (alpha has no
  agent profile), as `19-overlays`' `add-a-profile` also shows it.
- Mockup: the v3.1 mockup draws none of 021's states; the captures'
  text was read against it for the elements it does draw (band, notes in
  `text.muted`, menus, dialogs, footer, status line) and no difference was
  found to fix. Visual judgment stays Phase 16's.

Developer observations added to Phase 16: none.

## Phase 14 - Walkthrough and docs

Goal: `docs/tui-walkthrough.md` covers 021 with scenarios that run against a scratch sandbox, and the docs describe protocol 0.3 as shipped.

### Tasks
- [x] Walkthrough Scenario 16 covers:
  - a mismatched workspace;
  - detected profiles and `scry profiles`;
  - Copy settings entry;
  - Edit workspace settings…, both a save and an invalid save;
  - a hand edit reloaded;
  - Git shown in About;
  - Show in file manager, and an executable's confirmation;
  - a passive second client;
  - folder completion outside the roots;
  - the Phase 11–12 fixes.
- [x] Fix stale text in earlier scenarios: `settings.jsonc`, the
      refused-resize rule, and local opening.
- [x] `docs/scryned-protocol.md` holds all of 0.3. Check it section by
      section against the code. `docs/scryned-protocol-next.md` keeps
      nothing implemented and says so.
- [x] Update `docs/scryned-design.html` (the HTML walkthrough),
      `docs/tui-design.md`, `docs/platform-testing.md`, `TODO.md`
      (Protocol-next; OSC 26 stays a watch item) and `tui/mod.rs`'s
      module table.
- [x] Run every scenario against a scratch sandbox through the terminal
      driver, never the developer's own, and list findings.

### Acceptance criteria
- Every scenario runs as written.

### Out of scope
- The getting-started guide (022).

### Risks / blockers
- None known.

### Notes
- Run the scenarios the way 019 Phase 09 and 020 Phase 11 did. The real
  opener is not run: record what is shown, not what opens.

### Evidence

Implemented 2026-12-11 (implement-spec, Phase 14 subagent). Drafts used:
questions 04, 1 (16.1: a daemon of another version named with both
versions), 2 (16.3: `limits` waits for the next start), 3 (16.6:
`host.listFolders` completes outside the roots), 4 (the protocol reference's
leftover `settings.jsonc`), 5 and 6 (16.7: a badge per need; a lost
session's attention).

- Walkthrough: new Scenario 16 (16.1 a workspace of another protocol
  version, CLI and band and About; 16.2 detected profiles, Edit workspace
  settings… with a save and an invalid save, Copy settings entry and `scry
  profiles`; 16.3 a hand edit reloaded, an invalid one on the band and a
  limit waiting for the next start; 16.4 Show in file manager, an
  executable's confirmation, beta's opening and a host with no desktop;
  16.5 a passive second client and the refused resize; 16.6 folder
  completion outside the roots; 16.7 Phase 12's fixes: counts per need,
  `ended` in Attention, a lost session, the Files tree's watch; 16.8 Phase
  11's SSH answer, not run: the sandbox has no SSH route). Stale text
  fixed: the opening (Scenario 16, spec 021); What the sandbox holds
  (detection off); 4.3 step 5 (the refused resize is dropped, not applied
  on typing); 4.4 steps 2 and 4 (Open and Show through the daemon, beta's
  too); 9.8 (`settings.toml`); 13.1 step 3 (Add an agent runs Edit
  workspace settings…); 13.6 step 2 (the command is available); 14.2 step
  4 (Copy settings entry's reason, as no Projects command is greyed now);
  14.6 steps 4–6 (`sed` on `settings.toml`, the dialog's three offers, no
  restart).
- Docs: `scryned-protocol.md` checked section by section against
  `scryne-protocol` and `scryned` (header names 0.3; the deferred features
  moved in from the next document; state machine "compare protocol
  versions"; jobs name `git.discover`; `host.listFolders` among the Page and
  `total` methods; `profile.probe` answers `unsupported`; the consistency
  note no longer speaks of a negotiated snapshot capability; Contract index
  rows for profiles, settings, resize admission and host open). All 76
  methods and every event were already documented. `scryned-protocol-next.md`
  says 0.3 implemented everything it held and it holds nothing.
  `scryned-design.html`: 0.3 throughout (title and chips, `settings.toml`
  paths, the one-`version` descriptor and initialize, `-32002` with both
  versions, detected profiles and no defaults, no `terminal.startAgent`,
  the five new methods, settings reload, Git resolution, resize admission,
  opening on the host; the mockup's initialize, `scry version` and resize).
  `tui-design.md`: Edit workspace settings… available, the no-profile
  dialog's offers, the profile pickers and Copy settings entry, the band's
  settings notes, host open as shipped (same labels, `no-desktop`
  disabling, the executable rule), protocol 0.3 in Client state, and the
  `profileName` meta key. `platform-testing.md`: protocol 0.3 in the rows
  scripts' tables and W04, the test opener and detection off in the suite's
  worlds, `tests/protocol.rs` and the 018–020 test files in its table.
  `TODO.md`: 021's entry (questions 04 open, Phases 01–14 done), and
  Protocol-next says the next document holds nothing; OSC 26 stays.
  `tui/mod.rs`: 021's phases in the module table; `host` touches only the
  clipboard.
- How run: a temporary ignored integration test drove a shell through the
  harness's `Tty` at 172 × 48 (a second `Tty` for the second client), with
  `SSH_CONNECTION` set, `DISPLAY` and `WAYLAND_DISPLAY` empty, `HOME` and
  every world under the scratchpad, and `SCRYNED_TEST_OPENER` set for the
  sandbox's daemons, so nothing opened on the desktop; it ran
  `scripts/tui-sandbox.sh --dir` a scratch directory with `--bin`. The
  developer's own daemons, including the default sandbox's, were left
  alone. The test, the scratch sandbox and every daemon it started are
  gone. Two passes: an exploring one, then the scenarios as written.
  Every new or changed scenario ran, except 16.8 (no SSH route); 16.5 and
  16.7 ran only in the first pass, 16.7 with its restart before the
  shell's End and the new folder. Two expected lines were corrected to what
  ran (4.3 step 5: Fit is refused only at another size; 14.2 step 4: where
  the reason is cut). OSC 52's copied text is not readable through the
  driver; 16.2's pasted entry follows `sessions/tests.rs`.
- Tests added: none. Test count: 1199 before, 1199 after.
- Findings, 021's own (added to Phase 15): beta's band once read `Waiting
  for scryned's next start: listeners` right after `--reset`; the
  `rows.sh` and `rows.ps1` version checks still expect `protocol 0.2`.
- Outside 021 (not routed here): no client sends `profile.detect`, so an
  agent installed after the daemon started is listed only after a restart
  or a settings change; in Focus mode, New shell here on a selected
  project that is not active starts the shell but leaves its tab hidden
  (Terminals reads empty, `Started`) until the project is activated; Enter
  on End agent or shell…'s question did nothing twice (`e` ends it).
- Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
  warnings`) pass after one repair (a `doc_markdown` lint on `BatchMode`
  in the new module table); `cargo test --workspace` pass (1199); wasm32
  `scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy pass
  (after the same repair); Windows build pass; `cargo audit` pass (8
  allowed warnings); `cargo deny check licenses` pass.
- Deviations: Scenario 16 uses two test seams on one sandbox daemon
  (`SCRYNED_TEST_PROTOCOL_VERSION`, and `SCRYNED_TEST_NO_DESKTOP` with
  `SCRYNED_TEST_OPENER`), as no sandbox daemon can otherwise speak another
  version or lack a desktop; the walkthrough says so. 14.2 step 4 now
  points at Copy settings entry, since Edit workspace settings… is no
  longer greyed.
- Developer observations added to Phase 16: none (its rows already cover
  the desktop opener, SSH answers and detection on owner machines).

## Phase 15 - Findings from Phase 14

Runs before Phase 16, which stays deferred. Takes the Phase 14 findings
that are 021's own; its tasks are filled in when Phase 14 reports.

Goal: protocol 0.3, settings, profiles, host open and resize behave as the walkthrough describes.

### Tasks
- [x] Phase 14 finding: right after `scripts/tui-sandbox.sh --reset`,
      beta's band once read `Waiting for scryned's next start: listeners`.
      The script pins beta's bound port in `settings.toml` after the first
      start (`127.0.0.1:0` becomes `127.0.0.1:PORT`), and when the
      settings watcher sees that rewrite the reload counts the listener as
      changed, though it names the address already bound (seen once in
      several resets; it depends on when the watcher takes its first
      stamp). A listener whose address names the port the daemon bound for
      it is unchanged. Test in `scryned/tests/settings.rs`: a daemon
      started on `127.0.0.1:0`, its file rewritten with the bound port,
      reloads and reports no `pendingRestart`; a different port is still
      named.
- [x] Phase 14 finding: `integration-tests/platform/rows.sh` (line 561)
      and `rows.ps1` (line 668) check `version: protocol 0.2`, but `scry
      version` prints `protocol 0.3`, so section 2 fails against a 021
      build. Check the protocol `scryne_protocol::types::VERSION` names.
      Test in `tests/platform.rs`: each script's expected protocol is
      that version.
- [x] Phase 11 finding: Add workspace…'s check of the new token after the
      bootstrap (`run::sign_in`) dials without BatchMode, so a password-only
      host asks a second time over the screen; dial it in BatchMode.

### Acceptance criteria
- One test per task, red before the fix.

### Out of scope
- Findings outside 021, routed to 022 or later.

### Risks / blockers
- None known.

### Notes
- A finding that needs a protocol change stays within 0.3.

### Evidence

Implemented 2026-12-11 (implement-spec, Phase 15 subagent). Drafts used:
none of questions 04.

Modules changed:
- `scryned` `workspace.rs`: `Workspace::set_bound` records the address
  each started listener bound; `waiting` compares listeners through
  `same_listeners`, where a listener started on port 0 whose file address
  names, on the same host, the port it bound (`pinned`) is unchanged.
- `scryned` `daemon.rs`: `start` hands the bound addresses, in the
  listeners' order (`None` for one that did not start), to the workspace
  before the settings watcher starts.
- `scry` `run.rs`: `sign_in`'s check of the new token dials with
  `BatchMode` when `quiet` (`scry tui`); a `Helper` failure that
  `route::asks` accepts on an SSH route keeps the token the bootstrap
  minted, and the workspace's band then says `ssh` needs an answer.
  `scry login` dials as before.
- `integration-tests/platform/rows.sh` (line 561), `rows.ps1` (line 668):
  `protocol 0.3`.
- `integration-tests/src/sshd.rs`: the `password_after_login` wrapper,
  `scry remote login` through `trusting` and every other run through
  `password_only`.
- Docs: `scryned-protocol.md` (settings reload: a listener pinned to its
  bound port is unchanged); `tui-design.md` (Add workspace…'s check in
  batch mode); `tui-walkthrough.md` 16.8 step 1's expected text; `TODO.md`
  (Phases 01–15 done).

Tests added (each red before its fix):
- `scryned/tests/settings.rs`
  `a_listener_pinned_to_the_port_it_was_bound_to_is_unchanged`
  (red: `pendingRestart` was `["listeners"]`); another port is still
  named.
- `tests/platform.rs`
  `the_rows_scripts_expect_the_protocol_version_scry_prints` (red:
  `rows.sh expects protocol 0.3`).
- `tests/navigator.rs` (Unix; skips without `sshd`, `ssh` or
  `ssh-keygen`) `add_workspace_over_ssh_checks_the_new_token_in_batch_mode`
  (red: the check's `ssh` asked on the terminal and the dialog said `Not
  added: Connect timed out; token … was minted but not stored`).

Test count: 1199 before, 1202 after (`cargo test --workspace`, Linux).

Expected text changed: none.

Checks: `cargo fmt --check` pass; `cargo clippy` (pedantic, `-D
warnings`) pass; `cargo test --workspace` pass (1202); wasm32
`scryne-protocol` pass; wasm32 `scryne-client` pass; Windows clippy pass;
Windows build pass; `cargo audit` pass (8 allowed warnings); `cargo deny
check licenses` pass.

Deviations:
- The finding said only "dial it in BatchMode". In `BatchMode` a host
  that asks again fails the check, which would have refused the login
  ("minted but not stored") and left a password-only host impossible to
  add from `scry tui`. Such a failure keeps the token instead, as the
  bootstrap's own authenticated `ssh` minted it, and the workspace's
  connection says `ssh` needs an answer (Phase 11's band and Reconnect).
- The password scenario uses a new harness wrapper, since the harness's
  `sshd` checks no password and so no login over `password_only` can
  finish.
- No walkthrough rerun and no capture: the band's states are unchanged,
  and 16.8 needs an SSH host of the developer's.

Developer observations added to Phase 16: none; Phase 16 was left
untouched as instructed. Its SSH row covers Reconnect with a password or
passphrase; Add workspace… to a real password host (the check asking
nothing over the screen) is not in it, and is reported for the developer
to add.

## Phase 16 - Developer testing

Deferred by the developer (2026-12-10) until the daily driver (017–022) is
ready; integration tests stay current meanwhile.

Goal: the developer records the observations no test can make.

### Tasks
- [ ] Open in default app and Show in file manager on the Linux desktop,
      for a local workspace and for an SSH workspace whose daemon runs
      in the desktop session. Not automated: CI's Linux runners have no
      desktop session (spec Acceptance 4).
- [ ] Show in Finder, Explorer and the Linux file manager selects the
      item. Not automated: a test sees the opener run, not what the file
      manager selected.
- [ ] A daemon started at login (launchd, the Windows logon task, a
      systemd user service) opens on the desktop or reports
      `no-desktop`. Not automated: CI's daemons start in the runner's
      session, not from a login service.
- [ ] Detection on each owner machine lists the expected agents and no
      unrelated program (`goose`, `hermes`, `pi`, `amp`, `kilo`, `dsh`).
      Not automated: which programs are on those `PATH`s is outside any
      test.
- [ ] On macOS, a daemon started by launchd finds Homebrew's Git through
      the login `PATH`, and raises no command-line tools dialog. Not
      automated: CI's daemon inherits the runner's `PATH`, not launchd's
      short one.
- [ ] Compare the 021 captures with the mockup in each theme. Not
      automated: visual judgment.
- [ ] Reconnect of an SSH workspace whose band says `ssh` needs an
      answer, with a passphrase-protected key and no agent and to a
      password host, asks in the terminal and returns to `scry tui`, on
      Linux or macOS and on Windows' OpenSSH. Not automated: the
      harness's `sshd` is Unix-only and checks no password, and a real
      passphrase or password is a secret no test holds.
- [ ] Add workspace… to a real password-only SSH host asks for the
      password once, during the login; the workspace is added and its
      band says `ssh` needs an answer until Reconnect. Not automated: a
      real password is a secret no test holds.
- [ ] Chosen fixes go to the next daily-use spec not yet planned.

### Acceptance criteria
- The developer marks every observation passed, failed or deferred.

### Out of scope
- Fixes (routed to later specs).

### Risks / blockers
- None.

### Notes
- Review captures: `SCRYNE_CAPTURES` per `captures/README.md`.

## Phase 17 - Questions 04 decisions

Runs after Phase 15; Phase 16 stays deferred.

Goal: every decision of questions 04 is in the code and checked by a test.

### Tasks
- [x] Settings file 1 (question 4): the leftover-file tests check the
      whole message, the `settings.jsonc` file's full path first.
- [x] Attention 2 (question 6), daemon: the lost-session test checks that
      a `needsInput` row keeps its `since`, and that `error` and `idle`
      rows of lost sessions are kept as they were.
- [x] Attention 2 (question 6), client: a lost session whose attention
      row is `unknown` and read reads `○ lost` in the navigator, and the
      Attention panel lists nothing for it.

### Acceptance criteria
- `scryned` `settings::tests` and `tests/settings.rs` compare the message
  with the full path.
- `scryned/tests/attention.rs`
  `a_lost_sessions_attention_no_longer_needs_input` checks `since`, the
  kept `error` and the kept `idle`.
- A `scry` navigator unit test checks the lost row's text and an empty
  `attention::items`.

### Out of scope
- Exact version 1–2 (question 1), Settings file 4 (question 2), Folder
  completion 1–2 (question 3) and Attention 1 (question 5): code and tests
  already match.

### Risks / blockers
- None.

### Notes
- The daemon authenticates before it reads `version`
  (`server/dispatch.rs:63`), as `docs/scryned-protocol.md:338` and Phase
  01 require; Exact version 1's "before any other field" is read as before
  the strict decoding of the rest.

### Evidence
- **Audit.** Question 1 (Exact version 1–2): `scryned`
  `server/dispatch.rs:82` and `client_version` (line 115); `scryne-client`
  `connection.rs` `descriptor_version`, `refused_version` (lines 338, 348);
  tests `scryned/tests/connection.rs`
  `a_version_mismatch_names_both_versions_after_authentication`,
  `connection::tests::{a_mismatch_names_both_versions_and_needs_intervention,
  a_descriptor_declares_its_version_and_one_listing_versions_is_0_2}`.
  Question 2 (Settings file 4): `workspace.rs:477` `waiting`; test
  `tests/settings.rs` `listeners_origins_and_limits_wait_for_the_next_start`.
  Question 3 (Folder completion 1–2): `files/folders.rs`, `dispatch.rs:193`;
  tests `tests/files.rs` `host_list_folders_*` (four) and `scryne-protocol`
  `host_list_folders_takes_a_native_path_and_pages_names`. Question 4
  (Settings file 1): `settings.rs:501` `leftover`, `daemon.rs:221`; gap:
  the tests checked the message's tail only. Question 5 (Attention 1):
  `tui/navigator.rs:1752` `badges`, `tui/summary.rs` `tally`; tests
  `a_project_rows_input_count_holds_only_the_sessions_that_need_input`,
  `tests/tui.rs` (`± 3 ◌`). Question 6 (Attention 2): `workspace.rs:330`
  `lost`; gaps: `since`, `error` and `idle` unchecked, and no client test.
  Nothing superseded by 022.
- **Modules changed.** Tests only: `scryned` `settings.rs` (unit test),
  `tests/settings.rs`, `tests/attention.rs`; `scry` `tui/navigator.rs`.
- **Tests added.**
  `tui::navigator::tests::a_lost_sessions_unknown_attention_reads_lost_and_is_listed_nowhere`;
  `a_leftover_settings_jsonc_is_named_and_never_read`,
  `a_leftover_settings_jsonc_is_reported_until_settings_toml_exists` and
  `a_lost_sessions_attention_no_longer_needs_input` extended. Each failed
  against a mutation (bare file name; `since` reset; `error` and `idle`
  converted; no `lost` word) and passes on the code as it is.
- **Test count.** 1303 before, 1304 after, all pass. The first full run
  failed `tests/navigator.rs` `add_workspace_for_a_podman_container`
  (`pasta failed with exit code 1: Listen failed for HOST TCP port
  127.0.0.1/36615: Address already in use`), a port taken on the host; the
  rerun passed. No expected text changed.
- **Checks.** All nine pass: fmt, clippy, test, both wasm builds, Windows
  clippy and build, `cargo audit` (8 allowed warnings), `cargo deny check
  licenses`.
- **Docs.** None stale; behaviour is unchanged.
- **Deviations.** None.
- **Developer observations.** None added.
