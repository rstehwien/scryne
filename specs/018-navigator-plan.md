# Plan 018-navigator

Spec: [018-navigator-spec.md](018-navigator-spec.md).
Status: Phases 01–11 and 13 complete (2026-12-10); Phase 12 deferred by the developer until the daily driver is ready. `018-navigator-questions-03.md` folded (2026-12-19), every recommendation accepted. Phase 14 (2026-12-19) checked its decisions against code and tests and added the one missing test.
Open drafts: [018-navigator-questions-03.md](018-navigator-questions-03.md).

Findings from 016 and 017 taken in: Phases 01, 02 and 06 (each marked "Finding").
Not this spec (to 019–022): a tab's context menu Rename, Ctrl+K pending after an unknown key, New folder's stale "Making folder …", the restored-draft notice after a save, and a moved document's tab staying with its old project.

## Run rules

Phases 01–11 run one at a time, each in a fresh subagent, with a commit at
each phase's end; Phase 12 is the developer's. Every agent phase follows
these rules.

- Pass all nine checks in `AGENTS.md`, the Windows cross-build and
  `cargo audit` included, before marking a phase complete.
- No new crate. File locks use `std::fs::File::lock`, as `recovery` does.
  Daemon changes are the additive ones questions 03 drafts and the name
  index fix in Phase 06, each documented in `docs/scryned-protocol.md`;
  the protocol version does not change. Stop and report if a crate or a
  breaking protocol change seems needed.
- Tests never touch the user's daemon, client directories, secrets,
  `~/.ssh` or Trash: they use temporary worlds, the sandbox,
  `SCRYNE_CREDENTIAL_STORE=file`, and SSH only through the harness's
  `sshd` with `SCRY_SSH`. A daemon a test starts through Add workspace… is
  stopped by that test.
- A check a test can make is a test, run by `cargo test --workspace` on
  Linux, macOS and Windows. Model tests sit beside their module
  (`tui/navigator.rs`, `tui/app/tests.rs`, …); 018's end-to-end tests go in
  a new `app/integration-tests/tests/navigator.rs` with `Sandbox` and
  `Tty`; a test that needs `sshd`, `podman` or `docker` skips through
  `require::skip`. Each new widget state gets review captures in the three
  themes of `tests/captures.rs`.
- Changing an existing test's expected navigator text is allowed only
  where the row itself changed; Evidence lists each such test.
- Each phase ends with an Evidence block under its heading: modules added
  or changed, tests added, test count, check results, deviations, drafts
  used, and any developer observations added to Phase 12.
- A developer observation is never marked passed by an agent and never
  stops the run.

## Gaps

- `docs/scryned-protocol.md:651`: `file.list` entries say nothing of ignore rules and its pages give no count; Phase 05 adds `ignored` and `total` (questions 03, 1–2).
- `docs/scryned-protocol.md:645`: `root.add` takes `nativePath` as typed, and no client knows a remote host's `~`; Phase 07 drafts daemon-side expansion (questions 03, 3).
- `specs/018-navigator-spec.md:82`: Edit workspace settings… needs `daemon.settingsFile`, which 021 adds; Phase 04 lists it unavailable (questions 03, 4).
- `docs/scryned-protocol.md:763`: `search.names` matches characters in order and returns at most 200 hits; Phase 06 keeps the hits whose file name contains the text and says when hits were cut.

## Phase 01 - Rows and groups

Goal: the navigator draws the mockup's title row, workspace bands, project sub-headers, Agents and Shells groups and `No project`, telling agents from shells by launch profile alone.

### Tasks
- [x] `tui/navigator.rs`: replace `Section` and its Sessions and Changes
      sections with group keys (Agents, Shells, Files), `No project` and
      the Values rows: title with a clickable `Focus mode ◉`; band with
      route icon, name, route word and connection mark; project sub-header
      with badges; labels with `+`; session rows with icon, name, last
      folder when it fits and state at the right; `›` selection; the area
      on `surface.navigation`. Files keeps today's root rows under its
      label until Phase 05.
- [x] Structure 4: empty groups not drawn; a one-row Agents or Shells group
      draws its row in the label's place, each group on its own;
      `No project` under the workspace only when it has sessions.
- [x] `tui/model.rs` `is_agent` (line 411): the profile's `agent` flag only;
      `attention.isAgent` never moves a row. `Workspace` carries its
      profile's route kind from `dialers` (`tui/mod.rs:224`).
- [x] Structure 5: two rows of one name in a list add their parent folder;
      the selected or hovered row's full path shows in the status line.
- [x] A label's `+` (click or Enter) runs New agent here or New shell here
      in that project; `FILES`'s `+` runs New file in its first folder
      (`newfile`). Both commands join the project's context menu.
- [x] `persist::Disclosure` still loads `collapsed_sections` and ignores it.
- [x] Finding (017 Phase 13): `attention::line` puts the state word
      (`input`, `error`, `done`) at the right and ends cut text in `…`
      through `chrome::fit_end`.

### Acceptance criteria
- Model tests: each row's text and roles at 34 columns; the one-row rule
  per group; `No project` only when it has rows; duplicate names.
- Spec acceptance 4 in `tests/navigator.rs`: the fixture agent and a shell
  profile running the same program each sit in their group's place with
  no label; after a second of each, under `AGENTS` and `SHELLS`.
- An Attention row at 34 columns ends in `…` with `input` at the right.

### Out of scope
- Files tree content and filters (05, 06); management commands.

### Risks / blockers
- Many `tests/tui.rs` waits and capture scripts name today's rows
  (`▸ atlas   3 files · 1 review`); update them in this phase.

### Notes
- Characters: columns 1–34 of the mockup's
  `scry-v3-documents-focused-unicode.txt` and `-nerd.txt`. Its joined
  folder chain (`crates/scry/src/tui`) is not in the spec; not built.

### Evidence

- **Modules changed.** `tui/navigator.rs` (rewritten: `Group`, keys
  `NoProject`, `Group`, `Session` with an optional project; `Entry` with
  gap, ground, accented name and whole text; band, sub-header, label,
  session and `No project` rows; `plus_column`); `tui/model.rs`
  (`RouteKind`, `Workspace::with_route`, `is_agent` by profile flag only,
  `session_path`); `tui/mod.rs` (dialers pass the route kind);
  `tui/screen.rs` (title row's `Focus mode ◉` with its hit, `+` hits,
  rows area always beside the scrollbar column, Attention width);
  `tui/attention.rs` (`line` takes a width: text cut with `fit_end`,
  state word at the right); `tui/app.rs`, `app/keys.rs`, `app/mouse.rs`
  (`nav_plus`, `Hit::NavPlus`, `Hit::FocusMode`, row names in the status
  line); `tui/places.rs` (`item_path`); `tui/actions.rs` (Show changes
  selects the project's FILES label until Phase 06); `app/focus.rs`,
  `tui/persist.rs` (`collapsed_sections` read, ignored, never written);
  `integration-tests/src/sandbox.rs` (`Sandbox::with_agent_and_its_twin`).
- **Tests added.** navigator: `rows_draw_as_the_mockup_does_at_34_columns`,
  `a_group_of_one_takes_its_labels_place_each_group_on_its_own`,
  `no_project_is_drawn_only_when_it_has_sessions`,
  `two_rows_of_one_name_add_their_folder_and_others_name_it_when_it_fits`,
  `a_shell_running_an_agent_cli_stays_a_shell`; app:
  `a_labels_plus_and_enter_run_its_command_in_the_project`,
  `the_focus_mode_toggle_answers_a_click`,
  `a_selected_or_hovered_session_row_names_where_it_runs`;
  `tests/navigator.rs`: `agents_and_shells_are_told_apart_by_launch_profile_alone`.
  attention's line test gained the 34-column case.
- **Test count.** 818 before, 827 after.
- **Checks.** All nine pass: fmt, clippy, test (827 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Existing tests whose navigator text changed.** `tests/tui.rs`: the
  live-workspace, refused-token, first-screen, Show changes, resize,
  hover, layouts, stale-and-reconnect, glyph check, copy dialog, go to
  Attention (`Input → shell asker`: a shell stays a shell), checkbox,
  Ctrl+K p a, many-entries and long-path tests; `tests/platform.rs`
  sandbox snapshot; app tests for the default layout, one profile,
  groups, hover and no visible label; attention's line test; persist's
  round trip. Captures 01, 05, 06, 08, 09, 11, 12, 13, 14, 15, 17, 18, 20
  and 21 reach files through the root under FILES.
- **Deviations.** `+` is a literal `+` in every glyph set. Bands have no
  `▸`/`▾`; a refused or unreachable band keeps its reason note under it
  and its route word; Refused marks `✗`, unreachable `⊘`, connecting `◌`.
  Project badges count needs (input, error, unread done) and changed
  files; a stale project adds `◌`. `No project` neither collapses nor
  offers `+`. A project with nothing shows `No folders, agents or
  shells`; FILES is not drawn without roots. The status line's selection
  path names where a session runs, for terminal tabs too. Root rows
  still show their path (Phase 05).
- **Drafts used.** None of questions 03.
- **Developer observations.** None added.

## Phase 02 - Add workspace… for this machine, containers and WSS

Goal: Add workspace… and Connect to this machine log in from inside `scry tui`, and the new workspace connects without a restart.

### Tasks
- [x] `run.rs` `login`: split a core that returns the profile, secret and
      minted credential, printing and prompting nothing; `scry login`
      keeps its output. `route::bootstrap` gains a mode that captures
      standard error for the dialog.
- [x] This machine: start the local daemon when none answers
      (`run::local`), mint with `scryned token new` as
      `route::remote_login` does, store profile and secret; nothing asked.
- [x] `tui/mod.rs`, `tui/link.rs`, `tui/app.rs`: add a workspace and spawn
      its worker while running (`dialers` and `start` build them once now).
- [x] New `tui/workspaces.rs`: the Add workspace… dialog (route: this
      machine, SSH host, Podman, Docker, WSS URL; name from
      `route::default_name`; WSS: URL, workspace ID, pin or CA, masked
      secret) run as a job off the event loop. A failure shows its message
      and keeps the values.
- [x] Empty state 1: with no profiles, the explanation and Add workspace…,
      plus Connect to this machine when a local daemon answers.
- [x] Finding (016): `profiles.rs` `Profiles` and `PendingFile`, and
      `secrets.rs` `FileSecrets`, read-modify-write under an exclusive lock
      on a sibling lock file.
- [x] `integration-tests/src/sandbox.rs`: `Sandbox::empty()`: no profiles,
      projects or roots, and alpha's daemon not started.

### Acceptance criteria
- From `Sandbox::empty()`, Add workspace… for this machine asks nothing
  and the band shows `local ●`; Connect to this machine does the same once
  a daemon answers (spec acceptance 3, first part).
- WSS with beta's URL, ID, pin and a minted secret connects; a wrong
  secret returns to the dialog with the message and values kept.
- Podman and Docker add when present (`containers.rs`).
- Threads putting distinct pending records, profiles and secrets
  concurrently lose none.

### Out of scope
- SSH (Phase 03); removing and renaming (Phase 04).

### Risks / blockers
- Workers are addressed by index (`Message.workspace`); adding is safe,
  removing in Phase 04 must not renumber live workers.

### Notes
- `route::bootstrap` inherits standard error today; in `scry tui` that
  would draw over the screen.

### Evidence

- **Modules added or changed.** `run.rs` (`login` split: `sign_in`, the
  core, takes an `Attempt` with a `Secret` — read, given or minted — and
  prints nothing; `keep` stores secret then profile; `installation`;
  `trust` shared by `--pin`/`--ca` and the dialog; `mint` runs `scryned
  token new` with its standard error captured; `use_profile` and the
  installation ID write through `Profiles::update`); `route.rs`
  (`bootstrap` takes `quiet`, capturing standard error into the failure;
  `remote_login` mints through `run::mint`); `profiles.rs` (`locked`, an
  exclusive `File::lock` on a sibling `.lock` file; `Profiles::update`;
  `PendingFile` put and remove locked); `secrets.rs` (`FileSecrets` set
  and delete locked); new `tui/workspaces.rs` (the dialog, `Login`,
  `News`, the `log_in` job); `tui/mod.rs` (`dial` per profile; `Loops`
  owns the worker senders and `Jobs`, adds a worker at the next index on
  `News::Added`; the logins' channel; the local daemon checked each second
  while there are no workspaces; module map row); `tui/jobs.rs`
  (`Jobs::add`); `tui/app.rs` (`Effect::AddWorkspace`, `add_workspace`
  for real, `set_local_daemon`, `wants_local_daemon`); `tui/app/keys.rs`,
  `tui/app/mouse.rs`, `tui/screen.rs` (`Overlay::Workspace`, keys, paste,
  clicks; an offer row runs on one click or Enter); `tui/actions.rs`,
  `tui/commands.rs` (`Cmd::AddWorkspace` `Ctrl+K p n`,
  `Cmd::ConnectThisMachine` `Ctrl+K p l`, both `Needs::Nothing`);
  `tui/navigator.rs` (`Key::Offer`, `local_daemon`, the empty state's
  explanation and offers); `integration-tests/src/sandbox.rs`
  (`Sandbox::empty`, `Sandbox::started_empty`).
- **Tests added.** profiles:
  `concurrent_changes_lose_no_record_or_profile`; secrets:
  `concurrent_sets_lose_no_secret` (both fail with the lock taken out);
  workspaces: `the_empty_state_explains_a_workspace_and_offers_to_add_one`,
  `add_workspace_for_this_machine_asks_nothing`,
  `a_failed_wss_login_says_why_and_keeps_the_values`,
  `a_wss_trust_is_a_pin_a_ca_file_or_the_systems`,
  `values_are_checked_before_a_login`,
  `a_containers_name_follows_until_one_is_typed`,
  `routes_and_fields_answer_clicks`, `connect_to_this_machine_asks_nothing`;
  `tests/navigator.rs`:
  `add_workspace_for_this_machine_asks_nothing_and_connects` (stops the
  daemon it starts with a `Detached` guard),
  `connect_to_this_machine_once_a_daemon_answers`,
  `add_workspace_over_wss_says_why_a_wrong_secret_fails_and_keeps_the_values`,
  `add_workspace_for_a_podman_container`,
  `add_workspace_for_a_docker_container` (Linux; skip through
  `require::skip` without the engine; both ran here).
- **Test count.** 827 before, 842 after.
- **Checks.** All nine pass: fmt, clippy, test (842 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Existing tests changed.** `tui/app/tests.rs`
  `the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  scrolls help 23 rows, not 21, past the two new Projects commands. No
  navigator text changed.
- **Deviations.** SSH host is a route in the dialog, but submitting it
  refuses with "run `scry login --ssh …` in a shell" until Phase 03
  (a run without BatchMode could prompt over the screen). Containers take
  a Remote scry field (default `scry`), since the test container's `scry`
  is `/opt/scryne/scry`; no user or published-port field. Pin or CA is
  one field: 64 hex digits (with or without `sha256:`) is a pin, other
  text a CA PEM file read when the login runs, empty the system's roots.
  A name a workspace or stored profile already has is refused (re-adding a
  hidden profile is Phase 04). The added profile becomes current only when
  none is. Esc during a login closes the dialog; the login carries on and
  its outcome goes to the status line. Review captures of the dialog and
  empty state are left to Phase 10's `24-empty-states` and
  `25-workspace-dialogs`.
- **Drafts used.** None of questions 03.
- **Developer observations.** None added.

## Phase 03 - SSH login inside the TUI

Goal: Add workspace… over SSH runs `ssh` in BatchMode and, only when `ssh` needs an answer, suspends `scry tui` to rerun it in the same terminal.

### Tasks
- [x] `route.rs`: a BatchMode run first (`-o BatchMode=yes` in
      `ssh_args`); tell a failure that needs a prompt (host key, password,
      passphrase) from any other.
- [x] `tui/mod.rs`: suspend: pause the input thread (line 537) so it reads
      nothing, leave the alternate screen, raw mode, mouse capture and
      keyboard flags; run `ssh` with the terminal as its standard input and
      error and its output captured for the bootstrap; restore and redraw
      however it ends, Ctrl+C included.
- [x] A failed login returns to the dialog with the message and values.
- [x] `integration-tests/src/sshd.rs`: an `ssh` wrapper that knows no host
      key, so `ssh` asks, beside `trusting` and `mistrusting`.

### Acceptance criteria
- Spec acceptance 3, SSH part, in `tests/navigator.rs` (skips without
  `sshd`): `trusting` connects with no suspend; the asking wrapper
  suspends, the test answers `yes`, the TUI returns and the band shows
  `ssh ●`; `mistrusting` returns to the dialog with the message.
- Unit tests classify `ssh`'s messages.

### Out of scope
- Real keys, passwords and Windows SSH (Phase 12).

### Risks / blockers
- If the input thread cannot stop reading reliably on every platform,
  stop and report before working around it.

### Notes
- The harness's `sshd` is Unix-only; the Windows runner covers this
  phase's unit tests.

### Evidence

- **Modules added or changed.** `route.rs` (`ssh_args` takes `batch`,
  adding `-o BatchMode=yes` before the destination; `Asking`: `Terminal`
  for `scry login`, `Never` for the TUI's first run, `Suspended` for its
  run in the terminal; `bootstrap` returns `Refused { message, asks }`;
  `asks` tells a failure an answer would avoid from any other;
  `Bootstrap` is `Clone`); `run.rs` (`sign_in` takes an already fetched
  bootstrap; `quiet` means `Asking::Never`); `tui/workspaces.rs` (the SSH
  route builds a login; `Login.fetched`; `News::Asks`; `log_in` runs an
  SSH bootstrap in `BatchMode` first; `ask`, `handing_over`); new
  `tui/suspend.rs` (`Gate`, `read_input`, `terminal_event`, `leave`,
  `enter`); `tui/mod.rs` (the input thread reads through the gate;
  `suspended` hands `ssh` the terminal, ignores Ctrl+C's signal meanwhile,
  takes the terminal back and clears the screen; `KeyboardFlags::pop`
  says whether it popped; module map); `integration-tests/src/sshd.rs`
  (`asking` wrapper, every wrapper notes its arguments, `Sshd::calls`).
- **Tests added.** route:
  `a_batch_mode_failure_that_an_answer_would_avoid_asks` (OpenSSH 10.2's
  messages, taken from a scratch `sshd`); suspend:
  `a_closed_gate_reads_nothing_until_it_opens`,
  `a_failed_read_ends_the_input_thread`; workspaces:
  `an_ssh_login_names_the_host_and_asks_nothing_at_first`;
  `tests/navigator.rs` (Unix; skip through `require::skip` without
  `sshd`, `ssh` or `ssh-keygen`):
  `add_workspace_over_ssh_asks_nothing_when_ssh_needs_no_answer`,
  `add_workspace_over_ssh_to_a_mistrusted_host_says_why`,
  `add_workspace_over_ssh_suspends_while_ssh_asks` (`no`, back to the
  dialog with `ssh`'s reason, then `yes` and `ssh ●`; the wrapper's
  notes show BatchMode, terminal, BatchMode, terminal),
  `ctrl_c_at_ssh_s_question_returns_to_the_dialog` (fails with the
  signal handling removed). The route test's quoting case also checks
  `BatchMode`.
- **Test count.** 842 before, 850 after.
- **Checks.** All nine pass: fmt, clippy, test (850 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Existing tests changed.** workspaces
  `values_are_checked_before_a_login`: SSH now checks the destination and
  the remote `scry` instead of refusing the route. No navigator text
  changed.
- **Deviations.** In the run in the terminal, `ssh`'s standard error is
  piped through `scry tui` to the terminal and kept, so the dialog shows
  why it failed (`ssh` asks on `/dev/tty`, or the console on Windows, not
  on standard error). A `Permission denied` counts as asking: `BatchMode`
  skips a passphrase-protected key, so a wrong key also reruns in the
  terminal and then fails with the same message. Only the login's
  bootstrap runs in `BatchMode`; the workspace's connection
  (`scry remote bridge` over `ssh`, as `scry` commands use it) does not,
  so a password-only host would ask over the TUI's screen on every
  connect: not this phase's, left for the next daily-use spec. On Unix,
  Ctrl+C's handler stays installed after the first suspend; raw mode
  reads Ctrl+C as a key anyway. The screen before `ssh` asks says
  "scry tui: ssh to <host> asks before workspace <name> is added; answer
  it here."
- **Drafts used.** None of questions 03.
- **Developer observations.** None added; Phase 12's real-host SSH item
  covers passphrases, passwords and Windows.

## Phase 04 - Workspace commands

Goal: Rename, Remove, re-adding by route, Forget and revoke…, Reconnect and Edit workspace settings… run from the band's context menu and the palette.

### Tasks
- [x] `commands.rs`: Add workspace…, Rename, Remove, Forget and revoke…,
      Edit workspace settings… with `Needs::Workspace`, beside Reconnect;
      in the band's context menu and the palette.
- [x] Rename: the profile's name in `profiles.json`, its secret's key, and
      `tui-state.toml`'s keys for that workspace change together.
- [x] Remove: the confirmation says the daemon, projects, sessions,
      profile and token stay; `persist::State` gains hidden workspaces; the
      worker stops.
- [x] Add workspace… naming a hidden profile's route (local, SSH
      destination, engine and container, URL) shows it again with its
      stored token, no login.
- [x] Forget and revoke…: `model::DaemonInfo` keeps initialize's
      `credentialId`; connected, `credential.revoke` of it then local
      deletion; not connected, local deletion with the spec's warning.
- [x] Edit workspace settings…: unavailable with the reason
      (questions 03, 4).

### Acceptance criteria
- Remove a workspace with a running shell; the daemon still lists the
  session; Add workspace… with the same route shows it, no login.
- Forget and revoke… connected: a client with a copy of the secret is
  refused. Not connected: profile and secret gone, the daemon still
  accepts the token.
- Rename survives a restart with its expansion.
- Unit tests match routes.

### Out of scope
- Starting the daemon at startup (022).

### Risks / blockers
- Revoking its own credential closes the connection 1008: stop the
  worker's reconnecting first.

### Notes
- Hidden workspaces live in client state; `scry` CLI commands still see
  the profile.

### Evidence

- **Modules added or changed.** New `tui/workspaces/manage.rs` (Rename
  workspace…'s prompt `Renaming`, Remove's question, `hide`/`show` by
  index, Forget and revoke…'s question, `forget`, `revoked`,
  `check_workspace`, `same_route`) and its `tests.rs`; `tui/commands.rs`
  (`RenameWorkspace` `Ctrl+K p m`, `RemoveWorkspace` `p x`,
  `ForgetWorkspace` `p v`, `WorkspaceSettings` `p s` as `Needs::Later`; the
  band's menu: Add workspace…, Rename, Remove, Forget and revoke…,
  Reconnect, Reconnect all, Edit workspace settings…); `tui/model.rs`
  (`DaemonInfo.credential_id`, `Workspace.address` and `hidden`,
  `with_address`, `reset`, `Update::Revoked`); `tui/attachments.rs`
  (`Command::Revoke`); `tui/link.rs` (`revoke`: `credential.revoke`, then
  the worker stops; a Revoke met while disconnected says so); `tui/app.rs`
  (effects `RenameWorkspace`, `HideWorkspace`, `ShowWorkspace`,
  `ForgetWorkspace`; `wants_local_daemon` counts shown workspaces);
  `tui/app/connection.rs` (a hidden workspace's messages dropped;
  `rename_keys`, `forget_creating`); `tui/app/focus.rs` (hidden workspaces
  saved and restored); `tui/app/keys.rs`, `tui/screen.rs`
  (`Overlay::RenameWorkspace`); `tui/editing.rs` (`Answer::RemoveWorkspace`,
  `Answer::Forget`); `tui/actions.rs` (checks; Go to workspace skips hidden);
  `tui/navigator.rs` (hidden bands not drawn; `rename_workspace`,
  `forget_workspace`, `Key::rename_workspace`); `tui/panels.rs`
  (`rename_workspace`: tabs, homes, placement, presentation, selection
  keys); `tui/persist.rs` (`hidden_workspaces`); `tui/workspaces.rs`
  (`Dialog::route`; a hidden workspace's route shows it again);
  `tui/mod.rs` (`Loops.dialers`, `stop`, `resume`, `rename`, `forget`; a
  hidden workspace gets no worker at start; `settled` skips it);
  `tui/jobs.rs` (`Jobs::rename`); `tui/about.rs`, `tui/location.rs` (skip
  hidden); `run.rs` (`rename_profile`, `forget_profile`).
- **Tests added.** manage: `routes_match_by_where_they_reach`,
  `a_band_offers_the_workspace_commands_and_settings_waits_for_021`,
  `remove_hides_a_workspace_whose_sessions_run_on_and_its_route_shows_it_again`,
  `connect_to_this_machine_and_a_wss_url_show_their_removed_workspaces`,
  `removed_workspaces_stay_removed_after_a_restart`,
  `rename_carries_the_name_through_the_model_and_the_client_state`,
  `forget_and_revoke_revokes_when_connected_and_deletes_here_when_not`,
  `rename_waits_for_open_documents_and_remove_and_forget_for_drafts`; run:
  `renaming_and_forgetting_a_profile_carry_its_token`; `tests/navigator.rs`:
  `a_removed_workspace_keeps_its_sessions_and_add_workspace_shows_it_again_without_a_login`
  (no token minted, the shell still running),
  `forget_and_revoke_revokes_the_token_so_a_copy_of_it_is_refused`,
  `forget_while_disconnected_deletes_here_and_the_daemon_still_accepts_the_token`,
  `a_renamed_workspace_keeps_its_name_and_expansion_after_a_restart`.
  persist's round trip gained `hidden_workspaces`.
- **Test count.** 850 before, 863 after.
- **Checks.** All nine pass: fmt, clippy, test (863 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Existing tests changed.** `tui/app/tests.rs`
  `the_first_start_glyph_check_is_recorded_even_when_kept_and_help_lists_commands`
  scrolls help 30 rows, not 23, past the four new Projects commands;
  about's and the app's `DaemonInfo` values gained `credential_id`. No
  navigator text changed.
- **Deviations.** The palette labels are "Rename workspace…" and "Remove
  workspace…" (the spec's Rename and Remove), apart from the file
  commands'. Rename is refused while the workspace has documents open
  (documents, drafts and recovery records are keyed by its name);
  Remove and Forget and revoke… are refused while it has unsaved drafts.
  Remove and Forget close the workspace's views (sessions keep running). A
  removed workspace keeps its index, hidden; a forgotten one keeps it,
  nameless. A removed workspace shown again keeps its own name, whatever
  the dialog's name field says. Route matching: this machine; SSH
  destination; container engine and name; WSS URL ignoring case and a
  trailing `/`. Questions answer with their letter keys (`r`, `f`, `c`) as
  other questions do. Review captures of Rename, Remove and Forget are left
  to Phase 10's `25-workspace-dialogs`, as Phase 02's were.
- **Drafts used.** Questions 03, 4 (Edit workspace settings… unavailable
  with its reason).
- **Developer observations.** None added.

## Phase 05 - One Files tree with Git status

Goal: each project shows one Files tree, folders first by name ignoring case, with status letters, change marks, hidden and ignored entries, the 2000-entry row and project folder rows with branches.

### Tasks
- [x] `tui/navigator.rs`: a one-folder project's contents at the top of
      Files, its branch on the project row; with several, a project folder
      row each (last folder name, parent on a clash, `main ↑1 ↓2` from the
      repository row's `head`, `ahead`, `behind`).
- [x] `tui/browse.rs`: folders then files, each by name ignoring case.
- [x] Status letters A, M, D, R, ?, ! in their `git.*` roles from
      `Workspace::changes`, matched by root and segments; a change mark on
      folders holding one; hidden entries in `text.muted`.
- [x] Questions 03, 1–2: `scryned` `files/calls.rs` `list` reports
      `ignored` per entry and `total`; `scryne-protocol` `FileEntry` and
      the page gain the optional fields; the row reads "N more entries;
      Find file reaches them".
- [x] Selecting a file opens it, changed or not.
- [x] `persist::Disclosure` keeps each folder's expansion by workspace,
      project, root and segments.

### Acceptance criteria
- Model tests: case-insensitive order; each letter's role; change marks;
  hidden and ignored roles; one folder against several; branch text.
- Spec acceptance 1, tree part: open a changed and an unchanged file;
  folders first with `▸`/`▾`; the row in a 2005-file folder; expansion
  restored after a restart.
- A conformance test: `file.list` reports `ignored` and `total`.

### Out of scope
- Filters (Phase 06); Add folder… (Phase 07).

### Risks / blockers
- A project folder inside a repository, or holding one: map `git.status`
  locations through roots and test both.

### Notes
- Deleted files are not listed in All; they show in Changed (Phase 06).

### Evidence

- **Modules changed.** `scryne-protocol` `methods.rs` (`FileEntry.ignored`,
  `#[serde(default)]`) and `types.rs` (`Page.total: Option<Count>`,
  omitted when none); `scryned` `search/mod.rs` (`walked_names`: the
  names of a folder the name index's walk keeps, `None` when the folder or
  one above it within the root is left out), `files/calls.rs` (`list`
  sets `ignored`; `.git` never; a folder reached through a link is walked
  on its own), `server/dispatch.rs` (`file.list` pages carry `total`),
  `git/calls.rs`; `docs/scryned-protocol.md` (Page fields' `total?`,
  `file.list`'s `ignored?` and `total`, what `ignored` means; no version
  change); `tui/fetch.rs` (`Listed.total`); `tui/browse.rs` (`Entry`
  `hidden`, `ignored`; `Listing` `total`, `received`, `more`; folders then
  files by name ignoring case; `reconcile_files` lists
  `Navigator::shown_folders`); `tui/model.rs` (`changes_under`: every
  repository's changed files mapped to a root's names through the roots'
  host paths; `branch`, `Branch`); `tui/navigator.rs` (`shown_folders`
  replaces `folder_shown`; one folder's entries at the top of Files and
  its branch on the project row when it fits; project folder rows by last
  folder name, the parent added on a clash, branch or `◌ missing` at the
  right; file rows with their letter, `!` when ignored; folder rows with
  `±` when holding a change; names in `git.ignored` or `text.muted`;
  `N more entries; Find file reaches them`; `status_letter`,
  `branch_text`); `tui/app/keys.rs` (Enter or → on a one-folder project
  lists its folder again); `tui/persist.rs`, `tui/app/focus.rs`
  (`expanded_folders` saved and restored).
- **Tests added.** scryned `tests/git.rs`:
  `file_list_says_which_entries_are_ignored_and_how_many_a_folder_holds`
  (the conformance test); navigator:
  `one_folder_shows_its_entries_at_the_top_and_several_show_a_row_each_with_its_branch`,
  `status_letters_change_marks_and_hidden_and_ignored_entries_draw_in_their_roles`,
  `a_folder_past_2000_entries_says_how_many_more_find_file_reaches`;
  model: `changed_files_map_to_a_folder_inside_a_repository_and_one_holding_it`;
  `tests/navigator.rs`:
  `the_files_tree_opens_changed_and_unchanged_files_and_keeps_expansion_after_a_restart`,
  `a_folder_of_2005_files_lists_2000_and_says_how_many_more_find_file_reaches`.
  browse's listing test gained case order, hidden, ignored and `more`;
  persist's round trip gained `expanded_folders`.
- **Test count.** 863 before, 870 after.
- **Checks.** All nine pass: fmt, clippy, test (870 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Existing tests whose navigator text changed.** navigator: the Focus
  mode, mockup (its tab-strip now has two folders, `scryne main ↑1` and
  `fresh`, drawn 17 rows high), group-of-one, `No project` and stopped
  daemon tests (atlas's row shows `main ↑1`; a root's path row is gone);
  browse: `files_browses_each_roots_folders_on_expansion_and_any_file_opens`
  and `files_tabs_and_find_file_carry_file_type_icons` (no root row; the
  open-folder icon checked on a folder); `tests/tui.rs`: `project_files`
  (no root row to expand), the 2000-entry and long-path tests (no root
  row; `500 more entries;`). Captures 05, 06, 08, 09, 11, 13, 14, 15, 20
  and 21 no longer expand a root row; 14 opens New folder from `FILES`;
  01 and 17 wait for `atlas  main ↑1` and `beacon  main ↑1`; 16 clicks
  `atlas  main`.
- **Deviations.** A conflict shows `U` in `git.conflict`, as `git status`
  prints it; the spec's list has no conflict letter. `!` marks ignored
  files only; an ignored folder draws its name in `git.ignored`. The
  folder change mark is the `changed` glyph (`±`) in `git.modified`'s
  role. Changes come from every repository of the workspace, not only the
  project's, so a repository registered as a root of its own inside a
  project folder still marks that folder's tree. The project row's branch
  drops first when the row is too narrow. `total` is on every page of
  `file.list`, not only the first. A one-folder project's top listing has
  no row of its own: → or Enter on the project lists it again; ← on a
  top-level entry selects `FILES`.
- **Drafts used.** Questions 03, 1 (`ignored`) and 2 (`total`).
- **Developer observations.** None added.

## Phase 06 - Filter bar and name search

Goal: All, Changed and the name filter, Show hidden files, and Show changes and Review changes setting Changed, each remembered per project.

### Tasks
- [x] The filter bar row under `FILES`: `All │ Changed` and the name field,
      by mouse and keys, roles per Values.
- [x] Changed: changed files and the folders above them, expanded,
      deleted ones with `D` opening their last committed text in Diff.
- [x] Name filter: `search.names` for the project, keeping files whose
      name contains the text, folders above them expanded; a row when hits
      were cut (Gaps 4). All clears both.
- [x] Show hidden files in the filter bar's menu, on by default.
- [x] `actions.rs`: Show changes and Review changes set Changed.
- [x] `persist::Disclosure`: each project's mode, text and Show hidden
      files.
- [x] Finding (017 Phase 14): `scryned` drops a root's name index when its
      own file mutations change that root (`search/mod.rs:25`); Find file
      and the name filter ask again for the same query when reopened or
      after the project's files changed (`browse.rs` `find_typed`).

### Acceptance criteria
- Spec acceptance 1, filter part: Changed and back; the name filter finds
  a file in a collapsed folder; a deleted file shows `D` and opens in
  Diff; mode, text and Show hidden files restored after a restart.
- New file, then Find file at once finds it; the same query again
  searches again.
- Model tests for each filter.

### Out of scope
- Find file's own layout; Find in files (020).

### Risks / blockers
- An agent's files written outside the daemon still wait out
  `INDEX_AGE`; that stays as specified.

### Notes
- The name index skips what `.gitignore` excludes, so the name filter
  never shows ignored files.

### Evidence

- **Modules changed.** `scryned` `search/mod.rs` (`Search::touched`: drops
  the name index of every root holding the changed entry or held by it),
  `server/mod.rs` (`Shared::touched`: Git and the name index together),
  `files/entries.rs` (mkdir, rename, copy and delete through it),
  `files/calls.rs` (a creating `file.save` through it);
  `docs/scryned-protocol.md` (Search: when an index is walked again and
  which of the daemon's own changes drop it; no version change).
  `tui/navigator.rs` (`FilesFilter`, `FilterPart`, `filter_parts`,
  `Key::Filter`, `Navigator.filters`, `files_filter`, `change_filter`,
  `choose_filter`, `name_searches`; `Look.focused`; the filter bar row;
  `filtered_entries`, `filtered_files` and `tree_entries` draw Changed and
  the name filter from changes and name hits, folders expanded; hidden
  entries left out of All when Show hidden files is off; `root_row`;
  filtered folders do not toggle and leave All's expansion alone);
  `tui/browse.rs` (`NameSearch`; name filter searches asked and answered;
  `files_changed`; the finder's answer carries the workspace's
  `files_seen` and is asked again once it moves); `tui/model.rs`
  (`Workspace.names`, `files_seen`, bumped by new Git status);
  `tui/commands.rs` (`ShowAllFiles` `Ctrl+K f u`, `ShowHiddenFiles`
  `Ctrl+K f i`, `Item::Files` and its menu); `tui/actions.rs` (Show
  changes sets Changed and selects the bar, Show all files, Show hidden
  files, Review changes sets its project's Changed); `tui/app/keys.rs`
  (`filter_key`; a deleted file opens in Diff); `tui/app/mouse.rs`,
  `tui/screen.rs` (`Hit::NavFilter` for All, Changed and the field);
  `tui/docview.rs` (Diff draws without the file's text); `tui/persist.rs`,
  `tui/app/focus.rs` (`files_filters`, `SavedFilter`); `tui/app.rs`,
  `tui/places.rs`, `tui/entries.rs`, `tui/editing.rs`.
- **Tests added.** scryned `tests/git.rs`:
  `name_search_sees_the_daemons_own_file_changes_at_once` (fails with
  `Search::touched` taken out); navigator:
  `the_filter_bar_marks_its_segment_by_focus_and_changed_shows_folders_holding_changes`,
  `show_hidden_files_off_leaves_hidden_entries_out`; browse:
  `changed_shows_changed_files_and_the_folders_above_them_and_a_deleted_file_opens_in_diff`,
  `the_name_filter_keeps_name_index_hits_whose_name_holds_the_text`,
  `the_filter_bars_segments_answer_clicks_and_show_changes_sets_changed`,
  `find_file_asks_again_for_the_same_query_after_files_change_and_when_reopened`;
  `tests/navigator.rs`:
  `the_filter_bar_shows_changes_and_names_and_keeps_them_after_a_restart`,
  `a_new_file_is_found_by_find_file_at_once_with_the_same_query` (fails
  with `Search::touched` taken out). persist's round trip gained
  `files_filters`; browse's create-conflict test checks Review changes
  sets Changed.
- **Test count.** 870 before, 879 after.
- **Checks.** All nine pass: fmt, clippy, test (879 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Existing tests whose navigator text changed** (the filter bar row is
  new under `FILES`): navigator: Focus mode, mockup (18 rows high, the
  bar's roles checked), group-of-one, one folder against several, status
  letters (rows a line lower), 2000 entries (one row more);
  `tests/navigator.rs`
  `the_files_tree_opens_changed_and_unchanged_files_and_keeps_expansion_after_a_restart`
  (the tree starts a row lower); `tests/tui.rs`
  `a_right_click_selects_the_row_and_opens_its_context_menu` (Show changes
  selects the bar on Changed, not `FILES`). `tui/app/tests.rs` help
  scrolls 32 rows, not 30, past the two new Files commands.
- **Deviations.** The name field's icon is the `search` glyph (`⌕`, as the
  Unicode mockup draws it; Nerd draws magnify, not the Nerd mockup's
  filter). Keys while the bar is selected: typing goes into the name
  field, Backspace takes one back, Esc clears it, Enter switches Changed
  and All (All clearing the text); new commands Show all files and Show
  hidden files; the bar's menu holds Show all files, Show changes, Show
  hidden files, New file here and New folder. Changed with text narrows
  the changes by name and asks the name index nothing. In a filtered tree
  a hidden entry is one with a dot name on its path; folders stay
  expanded, → and Enter change nothing and ← goes up; a project of several
  folders shows only the folders with a file kept. Notes: "Searching
  names…", "Names not searched: …", "Only the first 200 matches came; type
  more to narrow", "No changed files", "No file's name contains “x”". Show
  changes selects the filter bar. Review changes is the document's draft
  review; it sets the Changed filter of its document's project. Diff draws
  when the file cannot be read, so a deleted file shows its last committed
  text. The daemon drops a name index on a creating `file.save`, not on
  one that replaces a file. The client asks a shown search again when its
  workspace's Git status changes or this client changes files there. Review
  captures of the filter modes are left to Phase 10's `23-files-filter`.
- **Drafts used.** None of questions 03.
- **Developer observations.** None added; Phase 12 already lists clicking
  the filter segments in the owner's terminals.

## Phase 07 - Projects and folders

Goal: New project…, Add folder…, Rename, Remove, Remove from project and Activate run from menus and the palette, with empty states 2 and 3.

### Tasks
- [x] A path field shared by both dialogs: a host path with `~`, completing
      registered roots by prefix and folders inside a root through
      `file.list` (`location.rs`'s listings); `scryned` `root.add`
      expands `~` (questions 03, 3).
- [x] New project…: name and first folder, then `root.add` and
      `project.put`, as a job; errors stay in the dialog.
- [x] Add folder… (project menu, palette, `+ Add folder…` row): `root.add`
      then `project.put` with the item appended.
- [x] Rename: `project.put` with the name and revision.
- [x] Remove: the spec's confirmation; with sessions, lists them with Keep
      running (default, `orphan`) and End them (`end` with their IDs).
- [x] Remove from project on a project folder row: `project.put` without
      it; refused with the reason for the last folder; the root stays.
- [x] Activate in the project's menu.
- [x] Empty states 2 and 3.

### Acceptance criteria
- In `tests/navigator.rs`: New project… with a `~/` path; Add folder…
  gives two folder rows; Rename; Remove with Keep running leaves its
  sessions running under `No project`; End them ends them; the last
  folder's removal is refused with its reason.
- Unit tests for completion candidates and `~` expansion.

### Out of scope
- Completion outside roots (021); root management.

### Risks / blockers
- Windows paths typed for a Unix host and the reverse: follow
  `run::native_path`.

### Notes
- New project… then New shell here is Phase 09's from-empty path.

### Evidence

- **Modules added or changed.** `scryned` `names.rs` (`home`: `HOME`,
  else `USERPROFILE`, else the system's; `home_expanded`), `workspace.rs`
  (`root.add`'s `nativePath` expands a leading `~`, `~/` or, on Windows,
  `~\`); `docs/scryned-protocol.md` (`root.add`: `~` is the daemon
  user's home, no version change). New `tui/projects.rs` (the `Dialog` of
  New project…, Add folder… and Rename project…; the path field's `Host`:
  `complete`, `candidates`, `completed`; `folder_path`; the Remove
  project… question; `Work`, `Call`, `Done`, `Sessions`; `carry`, the
  worker's `root.add`, `project.put` and `project.remove`; `ended`) and its
  `tests.rs`; `tui/commands.rs` (`NewProject` `Ctrl+K p p`, `AddFolder`
  `p d`, `RenameProject` `p e`, `RemoveProject` `p o`,
  `RemoveFromProject` `p u`; `Needs::ProjectFolder`; the project's menu
  gains Add folder…, Rename project…, Remove project…, a project folder
  row's Remove from project, the band's New project…); `tui/actions.rs`
  (checks and dispatch); `tui/navigator.rs` (`Key::Action`, `offer_entry`,
  `+ Add folder…` as Files' last row, empty states 2 and 3);
  `tui/app.rs` (`home`, `set_home`; `nav_item` of an action row);
  `tui/app/keys.rs`, `tui/app/mouse.rs`, `tui/screen.rs`
  (`Overlay::Project`; Enter or a click on an action row runs it in its
  workspace or project); `tui/editing.rs` (`Answer::RemoveProject`; Enter
  answers a question's default choice); `tui/model.rs`
  (`Update::Project`); `tui/attachments.rs` (`Command::Project`; a
  `project.remove` still ending sessions ends on its `event.operation`);
  `tui/app/connection.rs`; `tui/browse.rs` (the reconcile lists the
  folder the path field is in); `tui/mod.rs` (`this_home`, module map).
- **Tests added.** scryned names: `a_leading_tilde_is_the_home`;
  projects: `the_path_field_completes_roots_then_folders_inside_a_root`,
  `a_windows_hosts_paths_complete_ignoring_case_and_either_separator`,
  `a_folder_is_absolute_or_starts_at_the_home`,
  `new_project_from_the_empty_state_asks_a_name_and_a_folder`,
  `new_project_needs_a_connected_workspace`,
  `add_folder_lists_where_the_path_is_and_appends_the_folder`,
  `rename_puts_the_project_with_its_new_name_at_the_revision_seen`,
  `remove_project_lists_its_sessions_and_keeps_them_running_by_default`,
  `remove_from_project_drops_a_folder_and_refuses_the_last_one`,
  `an_empty_project_offers_a_folder_an_agent_and_a_shell`;
  `tests/navigator.rs`:
  `new_project_with_a_home_path_then_add_remove_and_rename_its_folders`
  (`~/work/fresh` registered under the daemon's home; two project folder
  rows; Remove from project; the last folder refused; Rename),
  `remove_project_keeps_its_shells_running_or_ends_them`.
- **Test count.** 879 before, 892 after.
- **Checks.** All nine pass: fmt, clippy, test (892 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Existing tests whose navigator text changed** (`+ Add folder…` ends
  every project's Files): navigator: Focus mode, mockup (19 rows high,
  the rows below Files a line lower, Add folder…'s role checked), one
  folder against several, Show hidden files, 2000 entries. Not navigator
  text: manage's band menu ends with New project…; `tui/app/tests.rs`
  help scrolls 41 rows, not 32, past the five new Projects commands.
- **Deviations.** `~` completes only for a workspace on this machine,
  whose home `scry tui` knows (`HOME`, else `USERPROFILE`, resolved); the
  protocol gives no other host's home, so elsewhere completion takes
  absolute paths from the roots and a typed `~` path is still expanded by
  the daemon. `~user` is refused in the dialog and not expanded by the
  daemon. The changes run on the workspace's connection worker, not a
  job session of their own: the daemon refuses shared mutations from a
  connection that has not synchronized; a lost connection tells the
  dialog. New project… goes to the target's workspace, else the active
  project's, else the only one shown; it is also on the band's menu.
  Remove from project asks nothing (it deletes nothing) and also takes a
  one-folder project's row, where the refusal shows; the refusal is the
  command's check, so menus list it unavailable with the reason. Remove
  project…: Keep running is the Enter button, End them `e`, Cancel `c`;
  with no sessions, Remove `r` sends `refuse`. The empty states keep their
  notes (`No projects`, `No folders, agents or shells`) with the offers
  under them. A project name is checked for 1 to 256 bytes. Activate
  project was already in the project's menu. Review captures of the
  dialogs and empty states are left to Phase 10, as earlier phases' were.
- **Drafts used.** Questions 03, 3 (`root.add` expands `~`; completion
  from roots, then folders inside a root).
- **Developer observations.** None added.

## Phase 08 - Agents and shells

Goal: Rename, Move to project…, End, Resume and Remove run on agent and shell rows, `No project` included, and New agent lists every agent profile with how to add one.

### Tasks
- [x] `commands.rs` with `Needs::Session`: Rename (`terminal.rename`; empty
      restores the automatic name), Move to project… (a picker of the
      workspace's other projects, `session.move`), End (confirms while
      running, `terminal.end`; `EndSession` is `Later` at line 688),
      Resume (`terminal.resume`, `auto`; exited or lost), Remove
      (`terminal.remove`; exited or lost).
- [x] Each in the row's context menu and the palette; the palette also
      targets a focused terminal.
- [x] New agent's last row says to add a profile with `agent: true` to
      `scryned`'s settings file on the workspace's host.
- [x] A renamed session's name shows in its row and tab.

### Acceptance criteria
- In `tests/navigator.rs`: Rename in row and tab; Move to project… from
  `No project` (a `scry new` with no project); End after its
  confirmation; Resume of the exited fixture agent starts a new session
  with its resume rule; Remove clears the row.
- Unit tests: which commands each session state offers.

### Out of scope
- Past conversations (Agent conversations spec); short menus (019).

### Risks / blockers
- The fixture agent needs a resume rule; add it to
  `fixtures/fixture-agent.*` if missing.

### Notes
- Moving between workspaces is not offered.

### Evidence

- **Modules added or changed.** New `tui/sessions.rs` (`Renaming`, the
  prompt; `Work`, `Call`, `carry`, the worker's `terminal.rename`,
  `session.move`, `terminal.end`, `terminal.resume` with `auto` and
  `terminal.remove`; `check_session`, what each state offers;
  `session_command`, the Move to project… picker, End's question,
  `resume`, `session_done`; `settings_file`, `add_agent_choice`) and its
  `tests.rs`; `tui/commands.rs` (`RenameSession` `Ctrl+K a r`,
  `MoveSession` `a m`, `EndSession` `a e` now `Needs::Session`,
  `ResumeSession` `a u`, `RemoveSession` `a x`; all five in a session's
  context menu); `tui/actions.rs` (checks, dispatch, `Pick::MoveSession`;
  New agent here always lists its profiles, the how-to row last, and is
  no longer refused without an agent profile); `tui/attachments.rs`
  (`Command::Session`); `tui/model.rs` (`Update::Session`);
  `tui/app/connection.rs` (`created` shared, `Update::Session`);
  `tui/app/keys.rs` (`Overlay::RenameSession`, `Pick::MoveSession`, keys,
  paste); `tui/editing.rs` (`Answer::EndSession`); `tui/screen.rs`;
  `tui/mod.rs` (module map). Fixture agent profile in
  `integration-tests/src/sandbox.rs`, `scripts/tui-sandbox.sh` and
  `.ps1`: `restore: "resume"`, `resumeFallback: "resumed"` (the
  restarted script takes it as its answer); both fixture scripts' header
  comments say so.
- **Tests added.** sessions: `each_session_state_offers_its_commands`,
  `move_to_project_needs_another_project_of_the_workspace`,
  `rename_sends_the_name_typed_and_empty_restores_the_automatic_one`,
  `a_renamed_session_shows_its_name_in_its_row_and_tab`,
  `move_to_project_lists_the_other_projects_and_moves_one_from_no_project`,
  `end_asks_while_it_runs_then_ends_it_at_the_revision_seen`,
  `resume_opens_the_new_session_where_its_kind_opens_and_remove_closes_its_views`,
  `the_rows_context_menu_and_a_focused_terminal_offer_the_session_commands`,
  `new_agent_lists_every_agent_profile_and_last_how_to_add_one`,
  `a_selected_session_row_runs_the_commands_from_its_row`;
  `tests/navigator.rs`:
  `rename_a_shell_in_its_row_and_tab_then_move_it_from_no_project` (a
  `scry new` with no project; the daemon's label and project checked),
  `end_resume_and_remove_the_fixture_agent` (End after its question;
  Resume types `resumed` in a new session of atlas; Remove clears the
  exited row and the daemon's session).
- **Test count.** 892 before, 904 after.
- **Checks.** All nine pass: fmt, clippy, test (904 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Existing tests changed** (no navigator text changed):
  `tui/app/tests.rs` right-click test (the session menu's first eight
  entries; its refused example is now Resume on a running agent), help
  scrolls 45 rows, not 41, past the four new Agents commands,
  `with_one_profile_of_the_kind_new_here_starts_it_without_asking`
  renamed `one_shell_profile_starts_without_asking_and_new_agent_lists_its_one_profile`,
  `a_labels_plus_and_enter_run_its_command_in_the_project` (AGENTS's `+`
  opens the picker; Enter starts); `tests/tui.rs`
  `an_agent_started_here_…` (Enter in the picker); capture
  `16-documents-focused` waits for `Add an agent`, then Enter.
- **Deviations.** Labels "Rename agent or shell…", "End agent or
  shell…" (was without `…`), "Resume agent or shell", "Remove agent or
  shell" beside the file commands' Rename and Remove. New agent here
  always opens its picker, even for one agent profile, so its last row
  shows; with none it opens with only that row. The row names the default
  settings file by the daemon's platform (`~/.config/scryned/settings.jsonc`,
  `%APPDATA%\scryned\settings.jsonc`); a daemon given another path is
  not known to the client. End asks (End `e`, Cancel `c`) and ends
  gracefully (`force: false`, 10 s deadline); an ending session refuses
  End. Remove asks nothing, as the spec confirms only End, and closes the
  session's views here once the daemon removed it. Rename's prompt starts
  with the shown name; unchanged sends nothing, empty sends `null`, more
  than 256 bytes is refused in the prompt. Move to project… lists the
  workspace's projects but the session's own; `No project` is not a
  destination. A resumed session's view opens where a new one of its kind
  routes. The changes run on the workspace's connection worker, as
  Phase 07's do; outcomes go to the status line. `docs/tui-walkthrough.md`
  4.1 step 2 still says one agent profile starts without a picker: Phase
  11's. Review captures of the Rename prompt and End's question are left
  to Phase 10, as earlier phases' dialogs were.
- **Drafts used.** Questions 03, 4 (New agent's last row names the
  settings file and the `agent: true` key).
- **Developer observations.** None added.

## Phase 09 - Empty sandbox and first run from nothing

Goal: `--empty` sandboxes start with no profiles, projects or roots, and a test reaches a running shell through the empty states alone.

### Tasks
- [x] `scripts/tui-sandbox.sh --empty` and `scripts/tui-sandbox.ps1 -Empty`.
- [x] `tests/platform.rs`: `--empty` leaves no profiles, projects or roots.
- [x] Spec acceptance 5: from `Sandbox::empty()`, Add workspace… for this
      machine, New project…, New shell here, and the shell runs a command,
      using only the empty states' rows.
- [x] Any project without sessions offers New agent here and New shell
      here, each starting in its first folder; New project…'s first folder
      stays required (draft answer to `018-navigator-questions-03.md`
      question 5).

### Acceptance criteria
- Both tests pass on the three runners.

### Out of scope
- Daemon start at login (022).

### Risks / blockers
- The `.ps1` path has only CI's Windows runner.

### Notes
- Follow the scripts' existing guard against clearing a directory they
  did not make.

### Evidence

- **Modules changed.** `scripts/tui-sandbox.sh` (`--empty`; `setup`
  stops after both daemons start and beta's port is fixed, writing
  `empty` to `ready`; a sandbox of the other kind is rebuilt, saying so,
  inside the existing guard against clearing a directory the script did
  not make; `--no-tui` with `--empty` also prints beta's URL, workspace ID
  and pin, and how to mint its token, for Add workspace…'s WSS route);
  `scripts/tui-sandbox.ps1` (`-Empty`, the same); `tui/navigator.rs`
  (a project with folders and no sessions draws `+ New agent here` and
  `+ New shell here` where Agents and Shells would be, before Files; a
  project with neither keeps empty state 3); `tests/platform.rs`
  (`TuiSandbox::open`, `outside`, `log_in_from_outside`; the existing
  sandbox test uses `open`).
- **Tests added.** `tests/platform.rs`:
  `the_tui_sandbox_script_starts_empty_with_no_profiles_projects_or_roots`
  (no `profiles.json`; both daemons list no roots or projects to a client
  directory of the test's own; the snapshot shows `No workspaces.`, Add
  workspace… and Connect to this machine; both daemons stop; a run
  without `--empty` rebuilds it with both profiles); `tests/navigator.rs`:
  `from_nothing_to_a_running_shell_through_the_empty_states_alone` (Add
  workspace… for this machine, `+ New project…`, `+ New shell here`, the
  shell echoes, then the offers go); projects:
  `a_project_without_sessions_offers_an_agent_and_a_shell_in_its_first_folder`
  (the shell's `cwd` is the first folder; a project with a session
  offers neither).
- **Test count.** 904 before, 907 after.
- **Checks.** All nine pass: fmt, clippy, test (907 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`. `shellcheck` passes on the `.sh`.
- **Existing tests whose navigator text changed** (the two offer rows
  under a project without sessions): navigator
  `a_group_of_one_takes_its_labels_place_each_group_on_its_own` (its
  no-sessions case),
  `one_folder_shows_its_entries_at_the_top_and_several_show_a_row_each_with_its_branch`,
  `status_letters_change_marks_and_hidden_and_ignored_entries_draw_in_their_roles`
  (rows and cell rows two lower, drawn 19 rows high, not 17),
  `show_hidden_files_off_leaves_hidden_entries_out`,
  `a_folder_past_2000_entries_says_how_many_more_find_file_reaches`. No
  end-to-end test or capture script needed a change; captures 04, 05,
  06, 08, 09, 11, 12, 13, 14, 15, 18, 19, 20 and 21 now draw the offers
  under atlas, notes or beacon (Phase 10's review).
- **Deviations.** `--empty` keeps both daemons' launch profiles (Shell,
  Fixture agent) and the fixture folders under `work/`, which a project
  needs; only connection profiles, projects and roots are left out. The
  `.ps1` is parsed and run only on CI's Windows runner (no `pwsh` here).
  Questions 03, 5's first draft (an optional first folder) was tried and
  reverted: a project with no folders has no `cwd` for
  `terminal.create`. The offers show only when a project has no
  sessions at all; one agent still draws no `+ New shell here` row (the
  project's menu and the palette have it).
- **Drafts used.** Questions 03, 5 (New project…'s folder stays
  required; a project without sessions offers New agent here and New
  shell here in its first folder).
- **Developer observations.** None added.

## Phase 10 - Review captures

Goal: captures show the navigator with several workspaces, the filter modes, each empty state and the new dialogs in three themes, and the coverage test lists 018's rows.

### Tasks
- [x] Scripts `22-navigator` (alpha, beta and a stale workspace; one-row
      groups, labelled groups, `No project`), `23-files-filter` (All,
      Changed, name filter, hidden off, the 2000 row), `24-empty-states`,
      `25-workspace-dialogs` (Add workspace…, Remove, Remove project with
      sessions); each in `tests/captures.rs`.
- [x] `WIDGETS` gains the Values rows with their states in `THEMES`.
- [x] `16-documents-focused` draws the new navigator; fix differences
      from the mockup in 018's rows.

### Acceptance criteria
- Spec acceptance 6 as the coverage test.

### Out of scope
- The Layout button (019).

### Risks / blockers
- The comparison is a visual judgment (Phase 12).

### Notes
- `SCRYNE_CAPTURES` per `captures/README.md`.

### Evidence

- **Modules changed.** `integration-tests/src/capture.rs` (leading steps
  `empty`, a run from `Sandbox::empty` whose daemon Add workspace… starts
  is stopped by a `Detached` guard, refused with `agent`, `stop beta` or
  `restart`; `file "PATH" "TEXT"` and `files "FOLDER" COUNT`, written
  into alpha's work folder before `scry tui` starts; `Setup.empty`,
  `Setup.writes`, `Write`); `integration-tests/src/sandbox.rs`
  (`Sandbox::started_empty_with`, a glyph set); `captures/README.md` (the
  three steps); `tests/captures.rs` (`WIDGETS` gains 018's eleven Values
  rows, the test reading both specs' tables; `NAVIGATOR`, spec acceptance
  6 and 018's dialogs; `uncovered` shared); `fixtures/fixture-agent.sh`
  and `.ps1` (answered `n`, the agent reports `error` and waits in error
  until ended; `y` and the resume rule's `resumed` are unchanged);
  `tui/glyphs.rs` (`plus`, `nf-md-plus` / `+` / `+`, a chrome icon;
  `filter`'s unicode form is `⌕`); `tui/navigator.rs` (a label's `+`, Add
  folder… and the empty states' offers draw `plus`; the filter bar's field
  draws `filter`, not `search`; in the nerd set a branch follows
  `nf-dev-git_branch`); `docs/tui-design.md` glyph table and
  `docs/tui-walkthrough.md`'s glyph check sample (`plus`, `filter` as
  `⌕`).
- **Captures added.** `22-navigator` (workspaces, one-row-groups,
  labelled-groups, no-project, focus-mode-off, stale), `23-files-filter`
  (all, changed, name-filter, hidden-off, unfocused, several-folders,
  many), `24-empty-states` (no-workspaces, no-projects,
  project-without-sessions, daemon-answers), `25-workspace-dialogs`
  (add-this-machine, add-ssh, add-container, add-wss-failed,
  workspace-menu, rename-workspace, remove-workspace, forget-and-revoke,
  new-project, add-folder, rename-project, remove-project-with-sessions,
  last-folder), `26-session-dialogs` (new-agent, rename-session,
  move-to-project, end-session, session-menu); each in tokyo-night,
  catppuccin-latte and terminal, and checked for no RGB colour under
  16 colours and `NO_COLOR`.
- **Tests added.** captures: `navigator_workspaces_projects_and_groups`,
  `files_filter_modes`, `navigator_empty_states`,
  `workspace_and_project_dialogs`, `session_dialogs`,
  `the_navigators_workspaces_filters_empty_states_and_dialogs_have_review_captures`
  (spec acceptance 6); navigator:
  `the_nerd_set_draws_the_mockups_plus_filter_and_branch_icons` (fails
  with the literal `+`, the `search` icon or no branch icon). capture's
  parser tests gained `empty`, `file` and `files` and their refusals;
  `every_widget_state_has_review_captures_in_three_themes` now also maps
  018's rows.
- **Test count.** 907 before, 914 after.
- **Checks.** All nine pass: fmt, clippy, test (914 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`. `shellcheck` passes on the fixture agent.
- **Existing tests changed.** No navigator text changed in the unicode
  or ascii sets apart from the ascii filter field's icon (`/` to `=`),
  which no test names. `16-documents-focused` clicks `"atlas  "`, not
  `"atlas  main"`: in the nerd set the branch icon now comes between.
  glyphs' sample and icon tests count the `plus` icon (31 cells).
- **Mockup differences fixed** (`16-documents-focused` against
  `scry-v3-documents-focused-nerd.txt`): a label's `+` and `+ Add folder…`
  draw `nf-md-plus`, the filter field `nf-md-filter`, and a branch leads
  with `nf-dev-git_branch`, as the nerd screens draw them; the unicode
  screens are unchanged (`+`, `⌕`, no branch mark). These reverse Phase
  01's literal `+` and Phase 06's `search` icon. Left: the navigator is 38
  columns, the mockup's 34 (the layout's, 019); a group of one draws at
  its label's place with its last folder, as the spec says, where the
  mockup draws two labelled groups.
- **Deviations.** A fifth script, `26-session-dialogs`, holds the
  agent and shell dialogs Phase 08 left to this phase, so
  `25-workspace-dialogs` stays the workspace and project dialogs. A
  "stale workspace" is beta once its daemon stops (the sandbox has two).
  The error state comes from the fixture agent answered `n`, which works
  the same with `sh` and PowerShell. A project with no folders or sessions
  ("No folders, agents or shells") cannot be reached from `scry tui`, as
  New project… needs a folder (questions 03, 5), so no capture shows it;
  navigator tests cover it. The refusal of a last folder shows as the
  Ctrl+K p menu's reason. Captures with a temporary path in the status
  line vary between runs.
- **Drafts used.** Questions 03, 5 (empty state 3 is a project without
  sessions).
- **Developer observations.** None added; Phase 12 already compares the
  018 captures with the mockup per theme.

## Phase 11 - Walkthrough and docs

Goal: `docs/tui-walkthrough.md` covers 018 with scenarios that run against a scratch sandbox, and the docs match what shipped.

### Tasks
- [x] Scenarios: rows and groups; Files and its filters; Add workspace…
      for each route; workspace, project, folder and session commands;
      the `--empty` start. Rewrite 3.1 and 6.4.
- [x] Update `docs/tui-design.md`'s navigator, `docs/scryned-protocol.md`
      (`ignored`, `total`, `~`), `tui/mod.rs`'s module table.
- [x] Run every scenario against a scratch sandbox through the terminal
      driver, never the developer's own.

### Acceptance criteria
- Every scenario runs as written.

### Out of scope
- Getting-started guide (022).

### Risks / blockers
- None known.

### Notes
- Follow 017 Phase 14's way of running scenarios.

### Evidence
- **Files changed.** `docs/tui-walkthrough.md`: new Scenario 13 (13.1
  bands, projects and groups; 13.2 the Files tree; 13.3 the filter bar;
  13.4 from `--empty` to a running shell; 13.5 Add workspace… on each
  route; 13.6 workspace commands; 13.7 projects and folders; 13.8 agents
  and shells), the intro, an `--empty` / `-Empty` row in the launch table
  and its note under what the sandbox holds; 3.1 and 6.4 rewritten; every
  Changes, root and "Agents and shells list" step moved to Files and rows
  (1, 2.1, 2.2, 3.2, 3.3, 4.1 step 2's picker, 4.3, 4.4, 5.1–5.5, 6.1,
  6.3, 8's band, 9 intro, 9.1–9.7, 10.1, 11.2, 12.4, 12.6, 12.7).
  `docs/tui-design.md`: Add workspace… and New project… (routes, this
  machine, a required first folder, no roots), workspace commands, running
  sessions as rows, the context actions table, the filter bar widget, the
  icons now drawn, empty states and `--empty`, Edit workspace settings…
  unavailable until 021. `tui/mod.rs`: the `model`, `navigator`, `browse`
  and `persist` rows name their 018 phases. `docs/scryned-protocol.md`
  already documents `ignored`, `total` and `root.add`'s `~`: unchanged.
- **How scenarios ran.** As in 017 Phase 14: a throwaway integration test
  (deleted) ran `scripts/tui-sandbox.sh --dir <scratch> --bin
  app/target/debug` in a `Tty` of a temporary host daemon, one scratch
  sandbox per scenario, each stopped with `--stop --dir`. All of 13, and
  1, 2.1, 2.2, 3.1–3.3, 4.1, 4.4, 5.4, 6.4 (steps 2–7), 8, 9.1, 9.2, 9.3's
  dialog, 9.5, 9.7, 12.6 and 12.7's icons ran as written; the text was
  corrected to what they drew. The remaining edited steps (4.3, 5.1–5.3,
  5.5, 6.1, 6.3, 9.4, 9.6, 10.1, 11.2, 12.4) changed only "expand `atlas`
  and open X from its Files", which those runs exercise.
- **Findings (not fixed here).**
  1. An untracked folder (`bulk/` from Git) shows no `±` or `?` in All, its
     files no `?`, and Changed draws it as a file row (`· bulk  ?`).
     Walkthrough 9.4 and 9.7 note it.
  2. Add workspace…'s Name field: erasing a name that follows the route
     fills it in again, so typing appends (`127.0.0.1beta`); a followed name
     cannot be replaced (`workspaces.rs`, `follow`). 13.5 notes it.
  3. Add workspace…: when a reason wraps over two or more rows (a long pin
     field), it draws over the buttons row.
  4. Ending an agent or shell on purpose (End agent or shell…, or Remove
     project… › End them) shows `✗ error` on the row, `✗ 1` on the project
     and an Attention error.
  5. The `ascii` set still draws `▸`/`▾` (`navigator.rs`, `marker`) and the
     `›` selection mark, East Asian ambiguous-width characters that set
     exists to avoid.
  6. In Focus mode, ← on the active project selects its band rather than
     collapsing it; 6.4 no longer asks for it. The spec does not say.
  7. 2.2's override `ΔΔ` fell back to `±` as written, but no notice was
     seen: a later status (`No such session`) replaced it.
- **Test count.** 914 before, 914 after; no test added or changed.
- **Checks.** All nine pass: fmt, clippy, test (914 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only),
  `cargo deny check licenses`.
- **Deviations.** 13.5's SSH success path against a real host and the
  Podman and Docker logins were not run (no container runtime or reachable
  host here); the failure paths were. The PowerShell sandbox (`-Empty`)
  was not run on Windows.
- **Drafts used.** Questions 03, 3 (`~`), 4 (Edit workspace settings…
  unavailable) and 5 (a first folder is required; empty state 3 is a
  project without sessions).
- **Developer observations.** None added; Phase 12 already covers SSH to a
  real host, real terminals' mouse and the captures against the mockup.

## Phase 12 - Developer testing

Deferred by the developer (2026-12-10) until the daily driver (017–022) is
ready; integration tests stay current meanwhile.

Goal: the developer records the observations no test can make.

### Tasks
- [ ] Add workspace… over SSH to a real host with a passphrase key, a
      password and a new host key, in Ghostty and Windows Terminal. Not
      automated: the harness's `sshd` uses an unprotected key and is
      Unix-only.
- [ ] Clicking `+`, Focus mode and the filter segments in the owner's
      terminals. Not automated: the emulator's mouse reporting is outside
      the test PTY.
- [ ] Route, project and group icons with the Nerd font. Not automated:
      glyph rendering depends on the emulator and font.
- [ ] The 018 captures against the mockup per theme. Not automated:
      visual judgment.
- [ ] Chosen fixes go to the next daily-use spec not yet planned.

### Acceptance criteria
- Every observation is marked passed, failed or deferred by the developer.

### Out of scope
- Fixes (routed to later specs).

### Risks / blockers
- None.

### Notes
- Review captures: `SCRYNE_CAPTURES` per `captures/README.md`.

## Phase 13 - Findings from Phase 11

Runs before Phase 12, which stays deferred. Takes the Phase 11 findings
that are 018's own.

Goal: the navigator and its dialogs behave as the walkthrough describes.

### Tasks
- [x] An untracked folder shows `±` in All, and Changed draws it as a
      folder.
- [x] In Add workspace…, a name the user edits stops following the route.
- [x] A wrapped failure reason grows the dialog and never draws over its
      buttons.
- [x] Ending an agent or shell on purpose shows it as ended, with no
      error mark on the project and no Attention error.
- [x] The `ascii` glyph set draws no ambiguous-width characters in the
      navigator (`▸`, `▾`, `›`).

### Acceptance criteria
- One test per task, red before the fix.

### Out of scope
- Focus mode's ← on the active project (questions-03 question 6).
- A two-cell glyph override's notice being overwritten (routed to a later
  spec).

### Evidence
- **Untracked folder.** `tui/navigator.rs`: `untracked_above` marks a
  folder Git names untracked, and every folder in it, `±` in All, and its
  files `?` (an ignored one keeps `!`). Changed draws such a folder as a
  folder: `Filtered::changed` tells it from a file by its parent's
  listing and brings in the files its listings hold, untracked; a folder
  of it not listed yet draws `Listing…`. `shown_folders` lists, under
  Changed, each untracked path's parent and each untracked folder and
  folder in it, so the tree fills in. `filtered_files` returns a
  `Filtered` and `tree_entries` takes it.
- **Add workspace… name.** `tui/workspaces.rs`: any edit of Name (typing,
  Backspace, paste) sets `named`; erased, it stays empty and stops
  following the route.
- **Wrapped reason.** `tui/editing.rs`, `choice_dialog`: the height comes
  from `Paragraph::line_count` at the dialog's inner width rather than
  cells over width, and the text draws above the buttons' row, never on
  it. Every dialog built on `choice_dialog` gains this.
- **Ended on purpose.** `scryne-status` `Model::ended`: an exit the owner
  asked for is `exited`, source `exit`, and read. `scryned`
  `Attention::exited` takes `requested`, which `terminals/session.rs`
  passes from `ended_by_request` (`terminal.end`). `tui/navigator.rs`
  `state`: an exited session whose `exit.reason` is `ended` reads
  `○ ended`. Documented in `docs/scryned-protocol.md` (Attention) and
  `docs/tui-design.md`; no protocol shape changes.
- **`ascii` glyphs.** `tui/navigator.rs`: `marker` draws `>`/`v` and
  `caret` `>` in `ascii` (`▸`/`▾`/`›` otherwise); `render` takes the glyph
  set beside the styles (`tui/screen.rs` passes it).
- **Tests added.** `scryne-status`
  `an_end_the_owner_asked_for_is_an_exit_and_unread_by_nobody`; `scryned`
  `tests/attention.rs` `ending_a_session_on_purpose_is_an_exit_not_an_error`;
  `tui/navigator.rs` `an_untracked_folder_is_a_changed_folder_in_all_and_in_changed`,
  `a_session_ended_on_purpose_reads_ended_with_no_error_mark`,
  `the_ascii_set_draws_no_triangles_or_chevron`; `tui/workspaces/tests.rs`
  `an_edited_name_stops_following_the_route`,
  `a_wrapped_reason_grows_the_dialog_and_leaves_the_buttons_alone`; captures
  test `ascii_navigator` (new script `27-ascii-navigator`). Each unit test
  failed before its fix (the daemon test with `error`/unread, the dialog
  test with the reason on the buttons' row). Extended:
  `tests/navigator.rs` `end_resume_and_remove_the_fixture_agent` waits for
  `○ ended` and finds no `✗`; `23-files-filter` adds an untracked
  `drafts/` to `all` and `changed`; `26-session-dialogs` adds `ended`;
  `tests/captures.rs` lists the new states.
- **Test count.** 914 before, 922 after. No existing test's expected text
  changed.
- **Checks.** All nine pass: fmt, clippy, test (922 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (warnings only), `cargo
  deny check licenses`.
- **Docs.** `docs/tui-walkthrough.md` 9.4, 9.7, 13.5, 13.7 and 13.8 now
  describe the fixed behaviour; `docs/tui-design.md` (glyph sets, Agents
  and shells, V5 Git status); `docs/scryned-protocol.md` (Attention).
- **Deviations.** `ratatui` gains its `unstable-rendered-line-info` feature
  (`app/Cargo.toml`, commented) for `Paragraph::line_count`; no new crate.
  The daemon's attention model changes behaviour (a requested end is never
  an error), which the task needs; the protocol shape and version are
  unchanged. In `ascii` the navigator still draws `…` (`+ Add folder…`,
  `Listing…`, a cut row), also East Asian ambiguous width; the task named
  `▸`, `▾` and `›`, and `…` is shared by every menu and label, so it is
  left for a later spec. The Attention panel words a read exit `done`,
  as before.
- **Drafts used.** None.
- **Developer observations.** None added.

## Phase 14 - Questions 03 decisions

Runs after Phase 13; Phase 12 stays deferred.

Goal: every decision of questions 03 is in the code and checked by a test.

### Tasks
- [x] Structure 7: a test that ← on the active project in Focus mode
      selects its workspace band and leaves the project expanded.

### Acceptance criteria
- The test drives ← through the app's key handling and fails when the
  Focus mode guard in `Navigator::collapse` is removed.

### Out of scope
- Files tree 3–4 (`ignored`, `total`) and Empty states 3: code and tests
  already match.
- Management 4's completion and `~` on this machine, and Management 9's
  unavailable Edit workspace settings…: superseded by 021 Folder
  completion 1–3 and Settings file 6.

### Risks / blockers
- None.

### Notes
- The behaviour exists (`tui/navigator.rs` `collapse`); only its test is
  missing.

### Evidence
- **Audit.** Files tree 3 (`ignored`): `scryned/src/files/calls.rs`
  `list`, drawn in `tui/navigator.rs`; tests `scryned/tests/git.rs`
  `file_list_says_which_entries_are_ignored_and_how_many_a_folder_holds`,
  `status_letters_change_marks_and_hidden_and_ignored_entries_draw_in_their_roles`.
  Files tree 4 (`total`): `server/dispatch.rs` sends it on every page,
  the first included; tests the same daemon test and
  `a_folder_past_2000_entries_says_how_many_more_find_file_reaches`.
  Management 4: `root.add` expands `~` (`workspace.rs` `native_path`),
  tested end to end by `tests/navigator.rs`
  `new_project_with_a_home_path_then_add_remove_and_rename_its_folders`;
  completion and `~` on this machine are superseded by 021 Folder
  completion 1–3, which completes anywhere on every host through
  `host.listFolders` (roots show by their path, not with `~`). Empty
  states 3 and the required first folder: `tui/navigator.rs` project
  entries, `tui/projects.rs` `folder_path`; tests
  `a_project_without_sessions_offers_an_agent_and_a_shell_in_its_first_folder`,
  `a_folder_is_absolute_or_starts_at_the_home`. Management 9 and
  Structure 3: superseded by 021 Settings file 6–7 (available; New
  agent's last row runs it and names the file and `agent = true`).
  Structure 7: code matched; no test.
- **Modules changed.** `tui/app/tests.rs` only.
- **Tests added.** `tui::app::tests::left_on_the_active_project_in_focus_mode_selects_its_band`;
  it failed with the Focus mode guard in `Navigator::collapse` removed.
- **Test count.** 1301 before, 1302 after. No expected text changed.
- **Checks.** All nine pass: fmt, clippy, test (1302 passed), both wasm
  builds, Windows clippy and build, `cargo audit` (8 allowed warnings),
  `cargo deny check licenses`.
- **Docs.** None stale; no doc describes ← in Focus mode.
- **Deviations.** None.
- **Developer observations.** None added.
